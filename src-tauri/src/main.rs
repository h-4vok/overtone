#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(test)]
mod fixture;
mod naming;
mod paths;
mod recorder;
use recorder::{atomic, text, Recorder};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
type Store = Mutex<Recorder>;
fn window(app: &AppHandle, key: &str) -> tauri::WebviewWindow {
    app.get_webview_window(key).unwrap()
}
fn show(app: &AppHandle) {
    let _ = window(app, "hud").hide();
    let main = window(app, "main");
    let _ = main.unminimize();
    let _ = main.show();
    let _ = main.set_focus();
}
fn hud(app: &AppHandle, c: &Value) {
    let w = window(app, "hud");
    let (x, y) = if c["expanded"] == true {
        (440, 140)
    } else {
        (350, 44)
    };
    let _ = w.set_size(tauri::LogicalSize::new(x, y));
    let _ = w.set_content_protected(c["exclude"] == true);
}
fn shortcut_event(app: &AppHandle, action: &str, state: ShortcutState) {
    if state == ShortcutState::Pressed {
        queue(app, action)
    }
}
fn shortcuts(app: &AppHandle, c: &Value) -> Result<(), String> {
    let global = app.global_shortcut();
    global.unregister_all().map_err(|e| e.to_string())?;
    for (key, action) in [
        ("shortcut", "toggle"),
        ("pauseShortcut", "pauseToggle"),
        ("micShortcut", "mic"),
        ("systemShortcut", "system"),
        ("bothShortcut", "both"),
    ] {
        let s = text(&c[key]);
        if !s.is_empty() {
            global
                .on_shortcut(s, move |app, _, ev| shortcut_event(app, action, ev.state))
                .map_err(|e| format!("Shortcut {s}: {e}"))?;
        }
    }
    Ok(())
}
fn apply(app: &AppHandle, c: &Value) -> Result<(), String> {
    shortcuts(app, c)?;
    hud(app, c);
    {
        let launch = app.autolaunch();
        if c["autostart"] == true {
            launch.enable()
        } else {
            launch.disable()
        }
        .map_err(|e| e.to_string())
    }
}
// Native events also arrive on the UI thread. Only enqueue actionable events.
fn queue(app: &AppHandle, action: &str) {
    let app = app.clone();
    let action = action.to_owned();
    let _task = tauri::async_runtime::spawn_blocking(move || quick(&app, &action));
    // The fixture invokes callbacks from its worker and checks the result immediately.
    #[cfg(test)]
    tauri::async_runtime::block_on(_task).unwrap();
}
fn quick(app: &AppHandle, name: &str) {
    if name == "open" {
        show(app);
        return;
    }
    let current = app.state::<Store>();
    let r = current.lock().unwrap();
    let q = match name {
        "toggle" if r.busy() => json!({"action":"stop"}),
        "toggle" => json!({"action":"start"}),
        "pauseToggle" if r.state["mode"] == "paused" => json!({"action":"resume"}),
        "pauseToggle" => json!({"action":"pause"}),
        "quit" => json!({"action":"exit"}),
        _ => json!({"action":"start","source":name}),
    };
    drop(r);
    if let Err(e) = dispatch(app.clone(), q) {
        current.lock().unwrap().state["warning"] = json!(e);
        show(app)
    }
}
// WebView polling must never block the UI thread on a lock held by a
// command that is waiting for a Windows UI operation.
#[tauri::command(async)]
fn dispatch(app: AppHandle, request: Value) -> Result<Value, String> {
    let action = text(&request["action"]);
    if action == "devices" {
        return Ok(overtone_audio::devices());
    }
    if action == "folder" {
        #[cfg(test)]
        return Ok(json!(""));
        #[cfg(not(test))]
        return Ok(json!(rfd::FileDialog::new()
            .pick_folder()
            .unwrap_or_default()));
    }
    let current = app.state::<Store>();
    let mut r = current.lock().map_err(|_| "Recorder unavailable")?;
    if action == "start" && !r.busy() && r.settings()["sounds"] == true {
        window(&app, "main")
            .eval("window.dispatchEvent(new Event('overtone-before-capture'))")
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(60));
    }
    let mut changed = false;
    let mut failure = None;
    match action {
        "show" => show(&app),
        "hide" | "hud" => {
            if r.busy() && r.settings()["hud"] == true {
                let panel = window(&app, "hud");
                let _ = panel.show();
            }
            let _ = window(&app, "main").hide();
        }
        "openFolder" => {
            let dir = if request["last"] == true {
                std::path::Path::new(text(&r.state["path"]))
                    .parent()
                    .and_then(|p| p.to_str())
                    .ok_or("No saved recording")?
            } else {
                text(&r.settings()["folder"])
            };
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            #[cfg(not(test))]
            std::process::Command::new("explorer.exe")
                .arg(dir)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
        "save" => {
            let old = r.settings().clone();
            let c = request["settings"].clone();
            if let Err(e) = apply(&app, &c).and_then(|_| r.save(c)) {
                let _ = apply(&app, &old);
                return Err(e);
            }
        }
        "expand" => {
            r.expand()?;
            hud(&app, r.settings());
            let _ = restore_hud(&window(&app, "hud"), &r.file_dir().join("hud.json"));
        }
        "exit" => {
            if r.busy() {
                r.command(&json!({"action":"stop"}))?;
            }
            drop(r);
            app.exit(0);
            return Ok(Value::Null);
        }
        _ => {
            let result = r.command(&request);
            if !matches!(action, "start" | "stop" | "pause" | "resume") {
                return result;
            }
            changed = true;
            if let Err(e) = result {
                r.state["warning"] = json!(e);
                failure = Some(e)
            }
        }
    }
    let state = r.status();
    drop(r);
    if changed {
        let active = state["mode"] != "idle";
        let icon: &[u8] = if active {
            include_bytes!("../icons/active.png")
        } else {
            include_bytes!("../icons/icon.png")
        };
        if let Some(t) = app.tray_by_id("recorder") {
            let _ = t.set_icon(tauri::image::Image::from_bytes(icon).ok());
            let _ = t.set_tooltip(Some(format!("Overtone · {}", text(&state["mode"]))));
        }
        if (action == "start" || action == "stop") && request["remote"] != true {
            show(&app)
        } else if action == "stop" {
            let _ = window(&app, "hud").hide();
        }
        if let Some(e) = failure {
            return Err(e);
        }
    }
    Ok(state)
}
fn listen(app: AppHandle, dir: PathBuf) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let token = uuid::Uuid::new_v4().to_string();
    atomic(
        &dir.join("session.json"),
        &json!({"port":listener.local_addr()?.port(),"token":token}),
    )
    .map_err(std::io::Error::other)?;
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(&stream)
                .take(65536)
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let q = &v["request"];
            if v["token"] != token
                || !matches!(
                    text(&q["action"]),
                    "start"
                        | "stop"
                        | "pause"
                        | "resume"
                        | "status"
                        | "devices"
                        | "update"
                        | "finish"
                )
            {
                continue;
            }
            let mut cmd = q.clone();
            cmd["remote"] = json!(true);
            let reply = match dispatch(app.clone(), cmd) {
                Ok(mut result) => {
                    if let Some(obj) = result.as_object_mut() {
                        obj.remove("suggestions");
                        obj.remove("settings");
                    }
                    json!({"result":result})
                }
                Err(e) => json!({"error":e}),
            };
            let _ = writeln!(stream, "{reply}");
        }
    });
    Ok(())
}
fn relaunch(app: &AppHandle, args: Vec<String>, _cwd: String) {
    if !args.iter().any(|v| v == "--background") {
        show(app)
    }
}
fn tray_event(tray: &tauri::tray::TrayIcon, event: TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        queue(tray.app_handle(), "toggle")
    }
}
fn main() -> std::io::Result<()> {
    boot(paths::data_dir()?).run(|_, _| {});
    Ok(())
}

fn boot(dir: PathBuf) -> tauri::App {
    let context = tauri::generate_context!();
    #[cfg(test)]
    let context = {
        let mut context = context;
        context.config_mut().identifier = format!("io.overtone.test.{}", std::process::id());
        context
    };
    let recorder = Recorder::load(&dir).expect("Cannot open Overtone profile");
    #[cfg(test)]
    let recorder = {
        let mut r = recorder;
        let mut cfg = r.settings().clone();
        cfg["shortcut"] = json!("Invalid-Shortcut");
        cfg["autostart"] = json!(false);
        cfg["folder"] = json!(dir);
        r.save(cfg).unwrap();
        r
    };
    // The first WebView may send status before Tauri calls setup.
    desktop(dir)
        .manage(Mutex::new(recorder))
        .any_thread()
        .build(context)
        .expect("Overtone desktop could not start")
}
fn menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    queue(app, event.id.as_ref())
}

fn restore_hud(w: &tauri::WebviewWindow, pos: &std::path::Path) -> tauri::Result<()> {
    let Some(p) = std::fs::read(pos)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<tauri::PhysicalPosition<i32>>(&bytes).ok())
    else {
        return Ok(());
    };
    let size = w.outer_size()?;
    for monitor in w.available_monitors()? {
        let o = monitor.position();
        let s = monitor.size();
        if p.x >= o.x && p.y >= o.y && p.x < o.x + s.width as i32 && p.y < o.y + s.height as i32 {
            let x = p.x.min(o.x + s.width.saturating_sub(size.width) as i32);
            let y = p.y.min(o.y + s.height.saturating_sub(size.height) as i32);
            return w.set_position(tauri::PhysicalPosition::new(x, y));
        }
    }
    w.center()
}
fn desktop(dir: PathBuf) -> tauri::Builder<tauri::Wry> {
    let builder = tauri::Builder::default();
    let startup = tauri_plugin_autostart::Builder::new().arg("--background");
    #[cfg(test)]
    let startup = startup.app_name(format!("OvertoneTest-{}", std::process::id()));
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(relaunch))
        .plugin(startup.build());
    builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![dispatch])
        .setup(move |app| {
            let handle = app.handle();
            let menu = Menu::new(handle)?;
            for (id, label) in [
                ("toggle", "Start / Stop"),
                ("pauseToggle", "Pause / Resume"),
                ("mic", "Microphone"),
                ("system", "System"),
                ("both", "Both"),
                ("open", "Open Overtone"),
                ("quit", "Exit"),
            ] {
                menu.append(&MenuItem::with_id(handle, id, label, true, None::<&str>)?)?;
            }
            TrayIconBuilder::with_id("recorder")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Overtone")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(menu_event)
                .on_tray_icon_event(tray_event)
                .build(app)?;
            let store = handle.state::<Store>();
            let settings = store.lock().unwrap().settings().clone();
            if let Err(e) = apply(handle, &settings) {
                store.lock().unwrap().state["warning"] = json!(e)
            }
            let pos = dir.join("hud.json");
            let w = window(handle, "hud");
            restore_hud(&w, &pos)?;
            w.on_window_event(move |event| {
                if let tauri::WindowEvent::Moved(p) = event {
                    let _ = atomic(&pos, &json!(p));
                }
            });
            listen(handle.clone(), dir)?;
            relaunch(handle, std::env::args().collect(), String::new());
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
}
