use serde_json::{json, Value};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::Command,
    time::Duration,
};
pub fn request(request: Value) -> Result<Value, String> {
    transport(request).map_err(|e| e.to_string())
}
// A redirected parent pipe may remain open for the entire tray session on Windows,
// even when Command specifies null standard streams for the child.
fn detach_stdio() {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetHandleInformation(
            handle: std::os::windows::io::RawHandle,
            mask: u32,
            flags: u32,
        ) -> i32;
    }
    for handle in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        // Only clear HANDLE_FLAG_INHERIT on our own standard handles, without closing them.
        unsafe {
            SetHandleInformation(handle, 1, 0);
        }
    }
}
fn transport(request: Value) -> Result<Value, Box<dyn std::error::Error>> {
    let file = crate::paths::data_dir()?.join("session.json");
    let mut child = None;
    for attempt in 0..100 {
        if let Some(info) = fs::read(&file)
            .ok()
            .and_then(|s| serde_json::from_slice::<Value>(&s).ok())
        {
            if let Some(port) = info["port"].as_u64().and_then(|p| u16::try_from(p).ok()) {
                if let Ok(mut stream) = TcpStream::connect_timeout(
                    &([127, 0, 0, 1], port).into(),
                    Duration::from_millis(100),
                ) {
                    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
                    writeln!(
                        stream,
                        "{}",
                        json!({"token":info["token"],"request":request})
                    )?;
                    let mut line = String::new();
                    BufReader::new(stream).take(4194304).read_line(&mut line)?;
                    let reply: Value = serde_json::from_str(&line)?;
                    return match (reply.get("error"), reply.get("result")) {
                        (Some(Value::String(e)), None) => Err(e.clone().into()),
                        (None, Some(result)) => Ok(result.clone()),
                        _ => Err("Invalid response from Overtone desktop".into()),
                    };
                }
            }
        }
        if attempt == 0 {
            let path = env::current_exe()?.with_file_name("overtone-desktop.exe");
            detach_stdio();
            child = Some(
                Command::new(path)
                    .arg("--background")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()?,
            );
        } else if let Some(status) = child.as_mut().unwrap().try_wait()? {
            if !status.success() && attempt >= 20 {
                return Err(format!("Desktop failed to start ({status})").into());
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Overtone desktop did not start".into())
}
