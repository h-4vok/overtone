use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Command, Stdio},
    thread,
};

fn server(reply: Value) -> (tempfile::TempDir, thread::JoinHandle<Value>) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Overtone");
    fs::create_dir(&folder).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    fs::write(
        folder.join("session.json"),
        json!({"port":listener.local_addr().unwrap().port(),"token":"test-token"}).to_string(),
    )
    .unwrap();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        let envelope: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(envelope["token"], "test-token");
        writeln!(stream, "{reply}").unwrap();
        envelope["request"].clone()
    });
    (dir, handle)
}
#[test]
fn cli_actions() {
    for (args, expected) in [
        (
            vec![
                "--json",
                "start",
                "--source",
                "both",
                "--title",
                "Meeting",
                "--participants",
                "Ana, Ben",
                "--field",
                "topic=Work",
            ],
            json!({"action":"start","source":"both","fields":{"title":"Meeting","participants":"Ana, Ben","topic":"Work"}}),
        ),
        (vec!["stop"], json!({"action":"stop"})),
        (vec!["status"], json!({"action":"status"})),
        (vec!["pause"], json!({"action":"pause"})),
        (vec!["resume"], json!({"action":"resume"})),
        (vec!["devices"], json!({"action":"devices"})),
        (
            vec!["update", "--field", "topic=Next"],
            json!({"action":"update","fields":{"topic":"Next"}}),
        ),
        (
            vec!["finish", "--id", "abc"],
            json!({"action":"finish","id":"abc","fields":{}}),
        ),
    ] {
        let (dir, handle) = server(json!({"result":{"ok":true}}));
        let output = Command::new(env!("CARGO_BIN_EXE_overtone"))
            .env("LOCALAPPDATA", dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"ok":true})
        );
        assert_eq!(handle.join().unwrap(), expected);
    }
}
#[test]
fn errors() {
    let output = Command::new(env!("CARGO_BIN_EXE_overtone"))
        .args(["start", "--field", "bad"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("expected key=value"));
    let (dir, handle) = server(json!({"error":"device unavailable"}));
    let output = Command::new(env!("CARGO_BIN_EXE_overtone"))
        .env("LOCALAPPDATA", dir.path())
        .arg("start")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("device unavailable"));
    assert_eq!(handle.join().unwrap()["action"], "start");
}
#[test]
fn mcp_stdio() {
    let (dir, handle) = server(json!({"result":{"recording":true}}));
    let mut child = Command::new(env!("CARGO_BIN_EXE_overtone"))
        .env("LOCALAPPDATA", dir.path())
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for message in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"start","arguments":{"source":"mic","fields":{"title":"Demo"}}}}),
    ] {
        writeln!(input, "{message}").unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let responses: Vec<Value> = BufReader::new(output.stdout.as_slice())
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(responses[1]["result"]["tools"].as_array().unwrap().len(), 8);
    assert_eq!(responses[2]["result"]["isError"], false);
    assert_eq!(
        handle.join().unwrap(),
        json!({"action":"start","source":"mic","fields":{"title":"Demo"}})
    );
}
#[test]
fn startup_retries_and_launch_errors() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("overtone.exe");
    fs::copy(env!("CARGO_BIN_EXE_overtone"), &exe).unwrap();
    let output = Command::new(&exe)
        .env("LOCALAPPDATA", dir.path())
        .arg("status")
        .output()
        .unwrap();
    assert!(!output.status.success());
    fs::copy(&exe, dir.path().join("overtone-desktop.exe")).unwrap();
    let folder = dir.path().join("Overtone");
    fs::create_dir(&folder).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let session = folder.join("session.json");
    fs::write(&session, json!({"port":0,"token":"old"}).to_string()).unwrap();
    let worker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        fs::write(session, json!({"port":port,"token":"token"}).to_string()).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        writeln!(stream, "{}", json!({"result":{"ready":true}})).unwrap();
    });
    let output = Command::new(&exe)
        .env("LOCALAPPDATA", dir.path())
        .arg("status")
        .output()
        .unwrap();
    worker.join().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["ready"],
        true
    );
}
#[test]
fn malformed_server_reply() {
    let (dir, handle) = server(json!("not an object"));
    let output = Command::new(env!("CARGO_BIN_EXE_overtone"))
        .env("LOCALAPPDATA", dir.path())
        .arg("status")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Invalid response"));
    assert_eq!(handle.join().unwrap()["action"], "status");
}

#[test]
fn startup_reports_missing_profile_and_failed_child() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("overtone.exe");
    fs::copy(env!("CARGO_BIN_EXE_overtone"), &exe).unwrap();
    let error = Command::new(&exe)
        .env_remove("LOCALAPPDATA")
        .arg("status")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&error.stderr).contains("LOCALAPPDATA missing"));
    fs::copy(&exe, dir.path().join("overtone-desktop.exe")).unwrap();
    let data = dir.path().join("Overtone");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("session.json"), "{}").unwrap();
    let error = Command::new(&exe)
        .env("LOCALAPPDATA", dir.path())
        .arg("status")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&error.stderr).contains("Desktop failed to start"));
}
