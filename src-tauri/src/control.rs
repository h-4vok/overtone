use clap::{Parser, Subcommand};
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Write};

#[derive(Parser)]
#[command(name = "overtone")]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Start {
        #[arg(long, value_parser = ["mic", "system", "both"])]
        source: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        participants: Option<String>,
        #[arg(long = "field")]
        fields: Vec<String>,
    },
    Stop,
    Status,
    Pause,
    Resume,
    Devices,
    Update {
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        participants: Option<String>,
        #[arg(long = "field")]
        fields: Vec<String>,
    },
    Finish {
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        participants: Option<String>,
        #[arg(long = "field")]
        fields: Vec<String>,
    },
    Mcp,
}
fn fields(
    title: Option<String>,
    participants: Option<String>,
    entries: Vec<String>,
) -> Result<Value, String> {
    let mut map = Map::new();
    for entry in entries {
        let (key, value) = entry
            .split_once('=')
            .ok_or_else(|| format!("Invalid field '{entry}': expected key=value"))?;
        if key.is_empty() {
            return Err("Field key cannot be empty".into());
        }
        map.insert(key.into(), json!(value));
    }
    if let Some(value) = title {
        map.insert("title".into(), json!(value));
    }
    if let Some(value) = participants {
        map.insert("participants".into(), json!(value));
    }
    Ok(Value::Object(map))
}
fn request(command: Command) -> Result<Value, String> {
    Ok(match command {
        Command::Start {
            source,
            title,
            participants,
            fields: entries,
        } => {
            let mut v = json!({"action":"start", "fields":fields(title, participants, entries)?});
            if let Some(source) = source {
                v["source"] = json!(source);
            }
            v
        }
        Command::Update {
            title,
            participants,
            fields: entries,
        } => json!({"action":"update", "fields":fields(title, participants, entries)?}),
        Command::Finish {
            id,
            title,
            participants,
            fields: entries,
        } => json!({"action":"finish", "id":id, "fields":fields(title, participants, entries)?}),
        Command::Stop => json!({"action":"stop"}),
        Command::Status => json!({"action":"status"}),
        Command::Pause => json!({"action":"pause"}),
        Command::Resume => json!({"action":"resume"}),
        Command::Devices => json!({"action":"devices"}),
        Command::Mcp => return Err("MCP is a transport, not an action".into()),
    })
}
fn tool_list() -> Value {
    let fields = json!({"type":"object", "description":"Recording metadata"});
    let mut tools = Vec::new();
    for name in [
        "start", "stop", "status", "pause", "resume", "devices", "update", "finish",
    ] {
        let mut properties = Map::new();
        let mut required = Vec::new();
        if name == "start" {
            properties.insert(
                "source".into(),
                json!({"type":"string","enum":["mic","system","both"]}),
            );
        }
        if ["start", "update", "finish"].contains(&name) {
            properties.insert("fields".into(), fields.clone());
        }
        if name == "finish" {
            properties.insert("id".into(), json!({"type":"string"}));
            required.push("id");
        }
        tools.push(json!({"name":name,"description":format!("{name} Overtone recording"),"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}));
    }
    json!(tools)
}
fn handle(message: Value, send: &dyn Fn(Value) -> Result<Value, String>) -> Option<Value> {
    let id = message.get("id")?.clone();
    let result = match message.get("method").and_then(Value::as_str).unwrap_or("") {
        "initialize" => {
            let requested = message
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = if ["2024-11-05", "2025-03-26", "2025-06-18"].contains(&requested) {
                requested
            } else {
                "2025-06-18"
            };
            Ok(
                json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"overtone","version":env!("CARGO_PKG_VERSION")}}),
            )
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools":tool_list()})),
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or(json!({}));
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if ![
                "start", "stop", "status", "pause", "resume", "devices", "update", "finish",
            ]
            .contains(&name)
            {
                Err((-32602, "Unknown tool".to_string()))
            } else if !params.get("arguments").is_none_or(Value::is_object) {
                Err((-32602, "Arguments must be an object".to_string()))
            } else {
                let mut args = params
                    .get("arguments")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                args.insert("action".into(), json!(name));
                let response = send(Value::Object(args));
                let (content, error) = match response {
                    Ok(mut value) => {
                        if let Some(obj) = value.as_object_mut() {
                            obj.remove("settings");
                            obj.remove("suggestions");
                            if let Some(pending) =
                                obj.get_mut("pending").and_then(Value::as_array_mut)
                            {
                                for item in pending {
                                    if let Some(id) = item.get("id").cloned() {
                                        *item = json!({"id":id});
                                    } else {
                                        *item = json!({});
                                    }
                                }
                            }
                        }
                        (value.to_string(), false)
                    }
                    Err(error) => (error, true),
                };
                Ok(json!({"content":[{"type":"text","text":content}],"isError":error}))
            }
        }
        _ => Err((-32601, "Method not found".into())),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err((code, message)) => {
            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        }
    })
}
pub fn run(send: &dyn Fn(Value) -> Result<Value, String>) -> Result<(), String> {
    execute(
        Cli::parse(),
        io::stdin().lock(),
        &mut io::stdout().lock(),
        send,
    )
}
fn execute(
    cli: Cli,
    input: impl BufRead,
    output: &mut impl Write,
    send: &dyn Fn(Value) -> Result<Value, String>,
) -> Result<(), String> {
    if matches!(cli.command, Command::Mcp) {
        for line in input.lines() {
            let line = line.map_err(|e| e.to_string())?;
            let response = match serde_json::from_str(&line) {
                Ok(message) => handle(message, send),
                Err(_) => Some(
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
                ),
            };
            if let Some(response) = response {
                writeln!(output, "{response}").map_err(|e| e.to_string())?;
                output.flush().map_err(|e| e.to_string())?;
            }
        }
    } else {
        let result = send(request(cli.command)?)?;
        let rendered = if cli.json {
            result.to_string()
        } else {
            serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
        };
        writeln!(output, "{rendered}").map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_contract() {
        assert_eq!(
            fields(
                Some("T".into()),
                Some("Ana, Ben".into()),
                vec!["place=home".into()]
            )
            .unwrap(),
            json!({"title":"T","participants":"Ana, Ben","place":"home"})
        );
        assert!(fields(None, None, vec!["bad".into()]).is_err());
        assert!(fields(None, None, vec!["=x".into()]).is_err());
    }
    #[test]
    fn cli_contract() {
        let cli = Cli::try_parse_from(["overtone", "start", "--source", "both", "--title", "Hi"])
            .unwrap();
        assert_eq!(
            request(cli.command).unwrap(),
            json!({"action":"start","source":"both","fields":{"title":"Hi"}})
        );
        assert!(Cli::try_parse_from(["overtone", "start", "--source", "invalid"]).is_err());
    }
    #[test]
    fn mcp_contract() {
        let send = Ok;
        assert_eq!(handle(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"finish","arguments":{"id":"x"}}}), &send).unwrap()["result"]["content"][0]["text"], "{\"action\":\"finish\",\"id\":\"x\"}");
        assert!(handle(json!({"method":"notifications/initialized"}), &send).is_none());
        assert_eq!(
            handle(json!({"id":2,"method":"tools/list"}), &send).unwrap()["result"]["tools"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
    }
    #[test]
    fn all_actions_and_transport() {
        for name in ["stop", "status", "pause", "resume", "devices", "update"] {
            let cli = Cli::try_parse_from(["overtone", name]).unwrap();
            assert_eq!(request(cli.command).unwrap()["action"], name);
        }
        let cli = Cli::try_parse_from(["overtone", "start"]).unwrap();
        assert_eq!(
            request(cli.command).unwrap(),
            json!({"action":"start","fields":{}})
        );
        let cli = Cli::try_parse_from(["overtone", "finish", "--id", "a"]).unwrap();
        assert_eq!(request(cli.command).unwrap()["id"], "a");
        assert!(request(Command::Mcp).is_err());
        for args in [
            vec!["overtone", "status"],
            vec!["overtone", "--json", "status"],
        ] {
            let mut out = Vec::new();
            execute(Cli::try_parse_from(args).unwrap(), &b""[..], &mut out, &Ok).unwrap();
            assert!(String::from_utf8(out).unwrap().contains("status"));
        }
        let mut out = Vec::new();
        execute(Cli::try_parse_from(["overtone", "mcp"]).unwrap(), &b"bad\n{\"id\":1,\"method\":\"ping\"}\n{\"method\":\"notifications/initialized\"}\n"[..], &mut out, &Ok).unwrap();
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 2);
        assert!(execute(
            Cli::try_parse_from(["overtone", "stop"]).unwrap(),
            &b""[..],
            &mut Vec::new(),
            &|_| Err("oops".into())
        )
        .is_err());
    }
    #[test]
    fn mcp_cases() {
        let send = Ok;
        for version in ["2024-11-05", "2025-03-26", "2025-06-18", "unknown"] {
            let response = handle(
                json!({"id":1,"method":"initialize","params":{"protocolVersion":version}}),
                &send,
            )
            .unwrap();
            assert_eq!(
                response["result"]["protocolVersion"],
                if version == "unknown" {
                    "2025-06-18"
                } else {
                    version
                }
            );
        }
        assert_eq!(
            handle(json!({"id":1,"method":"ping"}), &send).unwrap()["result"],
            json!({})
        );
        assert_eq!(
            handle(json!({"id":1,"method":"bad"}), &send).unwrap()["error"]["code"],
            -32601
        );
        assert_eq!(
            handle(
                json!({"id":1,"method":"tools/call","params":{"name":"bad"}}),
                &send
            )
            .unwrap()["error"]["code"],
            -32602
        );
        assert_eq!(
            handle(
                json!({"id":1,"method":"tools/call","params":{"name":"stop","arguments":3}}),
                &send
            )
            .unwrap()["error"]["code"],
            -32602
        );
        assert_eq!(
            handle(
                json!({"id":1,"method":"tools/call","params":{"name":"stop"}}),
                &|_| Err("failure".into())
            )
            .unwrap()["result"]["isError"],
            true
        );
    }
    #[test]
    fn scalar_mcp_results_are_preserved() {
        let response = handle(
            json!({"id":1,"method":"tools/call","params":{"name":"status"}}),
            &|_| Ok(json!(false)),
        )
        .unwrap();
        assert_eq!(response["result"]["content"][0]["text"], "false");
    }
    #[test]
    fn hides_pending_metadata() {
        let response = handle(json!({"id":1,"method":"tools/call","params":{"name":"status"}}), &|_| Ok(json!({"settings":{"secret":"x"},"suggestions":["secret"],"pending":[{"id":"abc","fields":{"title":"private"},"settings":{"secret":true}},{}]}))).unwrap();
        let value: Value =
            serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(value, json!({"pending":[{"id":"abc"},{}]}));
    }
}
