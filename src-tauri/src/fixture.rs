//! Recorder tests use deterministic bytes. The audio crate separately decodes real MP3 frames.
use crate::recorder::Recorder;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
pub struct Session;
pub fn start(
    path: PathBuf,
    source: String,
    _: String,
    _: String,
    _: u32,
) -> Result<Session, String> {
    if !matches!(source.as_str(), "mic" | "system" | "both") {
        return Err("Invalid source".into());
    }
    fs::write(path, b"test audio").map_err(|e| e.to_string())?;
    Ok(Session)
}
impl Session {
    pub fn pause(&self, _: bool) {}
    pub fn status(&self) -> Value {
        json!({"seconds":57,"micLevel":0.4,"systemLevel":0.3,"warning":""})
    }
    pub fn stop(self) -> Result<(), String> {
        Ok(())
    }
}
fn setup() -> (tempfile::TempDir, Recorder) {
    let dir = tempfile::tempdir().unwrap();
    let mut r = Recorder::load(dir.path()).unwrap();
    let mut cfg = r.settings().clone();
    cfg["folder"] = json!(dir.path());
    r.save(cfg).unwrap();
    (dir, r)
}
#[test]
fn lifecycle() {
    let (dir, mut r) = setup();
    let mut cfg = r.settings().clone();
    cfg["folder"] = json!("relative");
    assert!(r.save(cfg).is_err());
    assert!(r
        .command(&json!({"action":"start","source":"unknown"}))
        .is_err());
    r.command(&json!({"action":"update","source":"mic","fields":{"title":"Review"}}))
        .unwrap();
    assert_eq!(
        r.command(&json!({"action":"start"})).unwrap()["source"],
        "mic"
    );
    assert!(r.command(&json!({"action":"start"})).is_err());
    assert!(r.save(r.settings().clone()).is_err());
    assert_eq!(
        r.command(&json!({"action":"pause"})).unwrap()["mode"],
        "paused"
    );
    assert_eq!(
        r.command(&json!({"action":"resume"})).unwrap()["mode"],
        "recording"
    );
    r.command(&json!({"action":"update","fields":{"participants":"Ana, Ben, "}}))
        .unwrap();
    r.expand().unwrap();
    let v = r.command(&json!({"action":"stop"})).unwrap();
    assert_eq!(v["fields"], json!({}));
    assert_eq!(v["seconds"], 57);
    assert_eq!(v["bytes"], 10);
    assert!(v["path"]
        .as_str()
        .unwrap()
        .ends_with(" - Review - Ana, Ben.mp3"));
    assert_eq!(v["suggestions"]["participants"], json!(["Ben", "Ana"]));
    assert!(r.command(&json!({"action":"stop"})).is_err());
    assert!(r.command(&json!({"action":"other"})).is_err());
    assert!(r
        .command(&json!({"action":"update","fields":{"title":false}}))
        .is_err());
    let reloaded = Recorder::load(dir.path()).unwrap();
    assert_eq!(reloaded.settings()["expanded"], true);
    assert_eq!(reloaded.status()["pending"], json!([]));
}
#[test]
fn pending_and_recovery() {
    let (dir, mut r) = setup();
    r.command(&json!({"action":"start"})).unwrap();
    let p = r.command(&json!({"action":"stop"})).unwrap();
    assert_eq!(p["pending"].as_array().unwrap().len(), 1);
    let first = &p["pending"][0];
    let mut finish = json!({"action":"finish","id":first["id"],"fields":{"title":"Sync"}});
    let filename = r
        .command(
            &json!({"action":"preview","settings":first["settings"],"fields":finish["fields"]}),
        )
        .unwrap();
    let target = dir.path().join(format!(
        "Recording_{} - Sync.mp3",
        first["stamp"].as_str().unwrap()
    ));
    assert!(filename.as_str().unwrap().ends_with(" - Sync.mp3"));
    fs::write(&target, b"prior").unwrap();
    assert!(r.command(&finish).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"prior");
    r.command(&json!({"action":"start","source":"system"}))
        .unwrap();
    drop(r);
    let mut r = Recorder::load(dir.path()).unwrap();
    let recovered = r.command(&json!({"action":"status"})).unwrap();
    assert_eq!(recovered["pending"].as_array().unwrap().len(), 2);
    finish["fields"]["title"] = json!("Sync 2");
    assert_eq!(
        r.command(&finish).unwrap()["pending"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(r.command(&finish).is_err());
}
#[test]
fn reject_ambiguous_names() {
    let (_, r) = setup();
    for fields in [
        json!({"title":"Daily - team"}),
        json!({"title":"Sync","participants":"A,,B"}),
        json!({"title":"Sync","participants":"A - B"}),
    ] {
        assert!(
            crate::naming::render(r.settings(), &fields, "20261222_130000", "both", 0).is_err()
        );
    }
    for name in ["NUL", "LPT2", "aux.txt", "COM2"] {
        assert!(crate::naming::render(
            &json!({"fields":[],"template":name}),
            &json!({}),
            "20261222_130000",
            "both",
            0
        )
        .is_err());
    }
}

#[test]
fn desktop_tray_and_authenticated_ipc() {
    use crate::{boot, dispatch, quick, window};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::sync::mpsc;
    let dir = tempfile::tempdir().unwrap();
    let production = crate::paths::data_dir().unwrap();
    let path = dir.path().join(production.file_name().unwrap());
    assert_ne!(production, path);
    assert!(path.ends_with("Overtone"));
    fs::create_dir(&path).unwrap();
    // run_return blocks even when the worker stops responding.
    let (finished, watchdog) = mpsc::channel();
    std::thread::spawn(move || {
        if watchdog.recv_timeout(std::time::Duration::from_secs(60))
            == Err(mpsc::RecvTimeoutError::Timeout)
        {
            eprintln!("Desktop test did not exit in 60 seconds");
            std::process::exit(1);
        }
    });
    let app = boot(path.clone());
    let (tx, rx) = mpsc::channel();
    app.run_return(move |a, event| {
        if !matches!(event, tauri::RunEvent::Ready) {
            return;
        }
        let a = a.clone();
        let tx = tx.clone();
        let path = path.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let call = |q| dispatch(a.clone(), q).unwrap();
                let info: Value =
                    serde_json::from_slice(&fs::read(path.join("session.json")).unwrap()).unwrap();
                let send = |token: &Value, action: &str| {
                    let mut s =
                        TcpStream::connect(("127.0.0.1", info["port"].as_u64().unwrap() as u16))
                            .unwrap();
                    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                        .unwrap();
                    writeln!(s, "{}", json!({"token":token,"request":{"action":action}})).unwrap();
                    let mut line = String::new();
                    BufReader::new(s).read_line(&mut line).unwrap();
                    line
                };
                let addr = ("127.0.0.1", info["port"].as_u64().unwrap() as u16);
                TcpStream::connect(addr)
                    .unwrap()
                    .write_all(b"bad json\n")
                    .unwrap();
                TcpStream::connect(addr)
                    .unwrap()
                    .write_all(&[255, b'\n'])
                    .unwrap();
                assert!(send(&Value::Null, "start").is_empty());
                assert!(send(&info["token"], "save").is_empty());
                assert!(send(&info["token"], "stop").contains("error"));
                assert!(send(&info["token"], "status").contains("idle"));
                assert!(send(&info["token"], "devices").contains("system"));
                let mut cfg = call(json!({"action":"status"}))["settings"].clone();
                cfg["shortcut"] = json!("Not-A-Shortcut");
                assert!(dispatch(a.clone(), json!({"action":"save","settings":cfg})).is_err());
                cfg["shortcut"] = json!("");
                cfg["sounds"] = json!(true);
                cfg["autostart"] = json!(true);
                call(json!({"action":"save","settings":cfg}));
                cfg["autostart"] = json!(false);
                call(json!({"action":"save","settings":cfg}));
                call(json!({"action":"devices"}));
                assert_eq!(call(json!({"action":"folder"})), "");
                call(json!({"action":"openFolder"}));
                quick(&a, "pauseToggle");
                crate::relaunch(&a, vec!["--background".into()], String::new());
                crate::relaunch(&a, vec![], String::new());
                crate::menu_event(&a, tauri::menu::MenuEvent { id: "open".into() });
                let hud = window(&a, "hud");
                let file = path.join("hud.json");
                fs::write(&file, b"corrupt").unwrap();
                crate::restore_hud(&hud, &file).unwrap();
                fs::write(&file, br#"{"x":-100000,"y":-100000}"#).unwrap();
                crate::restore_hud(&hud, &file).unwrap();
                fs::write(&file, br#"{"x":20,"y":20}"#).unwrap();
                crate::restore_hud(&hud, &file).unwrap();
                crate::shortcut_event(
                    &a,
                    "toggle",
                    tauri_plugin_global_shortcut::ShortcutState::Released,
                );
                assert_eq!(call(json!({"action":"status"}))["mode"], "idle");
                let tray = a.tray_by_id("recorder").unwrap();
                let click = |button| tauri::tray::TrayIconEvent::Click {
                    id: tray.id().clone(),
                    position: tauri::PhysicalPosition::new(0., 0.),
                    rect: tauri::Rect {
                        position: tauri::PhysicalPosition::new(0, 0).into(),
                        size: tauri::PhysicalSize::new(20, 20).into(),
                    },
                    button,
                    button_state: tauri::tray::MouseButtonState::Up,
                };
                crate::tray_event(&tray, click(tauri::tray::MouseButton::Right));
                assert_eq!(call(json!({"action":"status"}))["mode"], "idle");
                crate::tray_event(&tray, click(tauri::tray::MouseButton::Left));
                assert_eq!(call(json!({"action":"status"}))["mode"], "recording");
                // Race WebView status polling with authenticated IPC and HUD transitions.
                std::thread::scope(|scope| {
                    let poll = scope.spawn(|| {
                        for _ in 0..20 {
                            let response = send(&info["token"], "status");
                            let reply: Value = serde_json::from_str(&response).unwrap();
                            let status = &reply["result"];
                            assert_eq!(status["mode"], "recording");
                            assert!(status.get("settings").is_none());
                            assert!(status.get("suggestions").is_none());
                        }
                    });
                    for _ in 0..3 {
                        call(json!({"action":"hud"}));
                        assert_eq!(call(json!({"action":"status"}))["mode"], "recording");
                        call(json!({"action":"show"}));
                        assert!(window(&a, "main").is_visible().unwrap());
                        assert!(!window(&a, "hud").is_visible().unwrap());
                    }
                    poll.join().unwrap();
                });
                call(json!({"action":"update","fields":{"title":"Tray"}}));
                assert!(send(&info["token"], "stop").contains("Tray.mp3"));
                quick(&a, "system");
                crate::shortcut_event(
                    &a,
                    "pauseToggle",
                    tauri_plugin_global_shortcut::ShortcutState::Pressed,
                );
                assert_eq!(call(json!({"action":"status"}))["mode"], "paused");
                quick(&a, "pauseToggle");
                call(json!({"action":"hud"}));
                call(json!({"action":"expand"}));
                call(json!({"action":"show"}));
                quick(&a, "toggle");
                quick(&a, "toggle");
                quick(&a, "toggle");
                assert_eq!(
                    call(json!({"action":"status"}))["pending"]
                        .as_array()
                        .unwrap()
                        .len(),
                    2
                );
                call(json!({"action":"openFolder","last":true}));
                window(&a, "hud")
                    .set_position(tauri::PhysicalPosition::new(40, 40))
                    .unwrap();
                window(&a, "main").close().unwrap();
                call(json!({"action":"hide"}));
                assert!(!window(&a, "main").is_visible().unwrap());
            }));
            tx.send(result.is_ok()).unwrap();
            quick(&a, "mic");
            quick(&a, "quit");
        });
    });
    finished.send(()).unwrap();
    assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
}
