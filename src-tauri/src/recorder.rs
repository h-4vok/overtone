#[cfg(test)]
use crate::fixture as engine;
use crate::naming;
#[cfg(not(test))]
use overtone_audio as engine;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn err(e: std::io::Error) -> String {
    e.to_string()
}
fn move_new(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(from), wide(to));
    // Both paths are NUL-terminated and live through the call. MoveFileW never replaces another recording.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(err(std::io::Error::last_os_error()));
    }
    Ok(())
}
fn ensure_space(bytes: u64) -> Result<()> {
    if bytes < 16 * 1024 * 1024 {
        return Err("Low disk space".into());
    }
    Ok(())
}
fn defaults() -> Value {
    let folder = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Music/Overtone");
    json!({"folder":folder,"source":"both","mic":"","system":"","bitrate":128,"theme":"system","sounds":false,
 "autostart":true,"hud":true,"expanded":false,"exclude":true,"shortcut":"Ctrl+Alt+R","pauseShortcut":"","micShortcut":"","systemShortcut":"","bothShortcut":"",
 "template":"Recording_{yyyyMMdd}_{HHmmss}[ - {title}][ - {participants}]",
 "fields":[{"key":"title","label":"Title","type":"text","required":true,"options":[]},{"key":"participants","label":"Participants","type":"list","required":false,"options":[]}]})
}
pub fn atomic(path: &Path, data: &Value) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data.to_string()).map_err(err)?;
    fs::rename(tmp, path).map_err(err)
}
fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}
fn render(item: &Value) -> Result<String> {
    let mut fields = item["fields"].clone();
    fields["counter"] = json!(item["counter"].to_string());
    naming::render(
        &item["settings"],
        &fields,
        text(&item["stamp"]),
        text(&item["source"]),
        item["seconds"].as_u64().unwrap_or(0),
    )
}
fn merge(fields: &mut Value, extra: &Value) -> Result<()> {
    if extra.is_null() {
        return Ok(());
    }
    for (k, v) in extra.as_object().ok_or("Expected field values")? {
        if !v.is_string() || text(v).len() > 1024 {
            return Err("Invalid field value".into());
        }
        fields[k] = v.clone();
    }
    Ok(())
}
pub struct Recorder {
    file: PathBuf,
    data: Value,
    pub state: Value,
    session: Option<engine::Session>,
}
impl Recorder {
    pub fn expand(&mut self) -> Result<()> {
        self.data["settings"]["expanded"] = json!(self.settings()["expanded"] != true);
        self.persist()
    }
    pub fn load(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).map_err(err)?;
        let file = dir.join("recordings.json");
        let data = if file.exists() {
            serde_json::from_slice(&fs::read(&file).map_err(err)?)
                .map_err(|e| format!("Cannot load settings: {e}"))?
        } else {
            json!({"settings":defaults(),"pending":[],"suggestions":{},"counter":0})
        };
        let mut r = Self {
            file,
            data,
            state: json!({"mode":"idle","fields":{},"seconds":0,"warning":"","path":"","bytes":0,"micLevel":0,"systemLevel":0}),
            session: None,
        };
        r.state["source"] = r.data["settings"]["source"].clone();
        if r.data["active"].is_object() {
            let path = PathBuf::from(text(&r.data["active"]["path"]));
            if path.metadata().is_ok_and(|m| m.len() > 0) || path.with_extension("mp3").exists() {
                r.queue()?;
                r.state["warning"] =
                    json!("Recovered an interrupted recording. Check it before finishing.");
            }
        }
        Ok(r)
    }
    pub fn file_dir(&self) -> &Path {
        self.file.parent().expect("settings path has a parent")
    }
    pub fn settings(&self) -> &Value {
        &self.data["settings"]
    }
    pub fn busy(&self) -> bool {
        self.session.is_some()
    }
    pub fn save(&mut self, settings: Value) -> Result<()> {
        if self.busy() {
            return Err("Stop the recording before changing settings".into());
        }
        naming::validate(&settings)?;
        if !Path::new(text(&settings["folder"])).is_absolute() {
            return Err("Choose an absolute output folder".into());
        }
        fs::create_dir_all(text(&settings["folder"])).map_err(err)?;
        let old = self.data["settings"].take();
        self.data["settings"] = settings;
        if let Err(e) = self.persist() {
            self.data["settings"] = old;
            return Err(e);
        }
        self.state["source"] = self.settings()["source"].clone();
        Ok(())
    }
    fn persist(&self) -> Result<()> {
        atomic(&self.file, &self.data)
    }
    pub fn status(&self) -> Value {
        let mut v = self.state.clone();
        for key in ["settings", "pending", "suggestions"] {
            v[key] = self.data[key].clone()
        }
        if let Some(s) = &self.session {
            for (k, val) in s.status().as_object().unwrap() {
                v[k] = val.clone()
            }
        }
        v
    }
    fn start(&mut self, q: &Value) -> Result<()> {
        if self.busy() {
            return Err("Already recording".into());
        }
        let mut fields = self.state["fields"].clone();
        merge(&mut fields, &q["fields"])?;
        let source = q["source"]
            .as_str()
            .unwrap_or(text(&self.state["source"]))
            .to_owned();
        let cfg = self.settings().clone();
        let dir = Path::new(text(&cfg["folder"]));
        fs::create_dir_all(dir).map_err(err)?;
        ensure_space(fs2::available_space(dir).map_err(err)?)?;
        let id = Uuid::new_v4().to_string();
        let path = dir.join(format!("Overtone-{id}.part"));
        let count = self.data["counter"].as_u64().unwrap_or(0) + 1;
        self.data["active"] = json!({"id":id,"stamp":stamp(),"source":source,"fields":fields,"path":path,"settings":cfg,"counter":count,"seconds":0});
        self.data["counter"] = json!(count);
        self.persist()?;
        let session = engine::start(
            path,
            source.clone(),
            text(&cfg["mic"]).into(),
            text(&cfg["system"]).into(),
            cfg["bitrate"].as_u64().unwrap_or(128) as u32,
        )?;
        self.session = Some(session);
        self.state = json!({"mode":"recording","fields":fields,"source":source,"seconds":0,"micLevel":0,"systemLevel":0,"path":"","bytes":0,"warning":""});
        Ok(())
    }
    fn queue(&mut self) -> Result<()> {
        let mut item = self.data["active"].clone();
        let from = PathBuf::from(text(&item["path"]));
        let to = from.with_extension("mp3");
        if from.try_exists().map_err(err)? {
            if from.metadata().map_err(err)?.len() == 0 {
                return Err("No audio was captured".into());
            }
            move_new(&from, &to)?;
        }
        self.data["active"] = Value::Null;
        item["path"] = json!(to);
        self.state["path"] = json!(to);
        self.state["bytes"] = json!(to.metadata().map_err(err)?.len());
        self.data["pending"].as_array_mut().unwrap().push(item);
        self.persist()
    }
    fn finish(&mut self, id: &str, fields: &Value) -> Result<()> {
        let i = self.data["pending"]
            .as_array()
            .unwrap()
            .iter()
            .position(|p| p["id"] == id)
            .ok_or("Unknown pending recording")?;
        let mut item = self.data["pending"][i].clone();
        merge(&mut item["fields"], fields)?;
        let file = render(&item)?;
        let from = Path::new(text(&item["path"]));
        let to = from.with_file_name(file);
        if to != from {
            if to.exists() {
                return Err("File already exists. Change the title.".into());
            }
            move_new(from, &to)?;
        }
        self.state["path"] = json!(to);
        self.state["bytes"] = json!(to.metadata().map_err(err)?.len());
        self.state["warning"] = json!("");
        for (k, v) in item["fields"].as_object().unwrap() {
            let mut list = self.data["suggestions"][k]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let split = item["settings"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["key"] == *k && f["type"] == "list");
            for s in text(v)
                .splitn(if split { usize::MAX } else { 1 }, ',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                list.retain(|v| v != s);
                list.insert(0, json!(s));
                list.truncate(50);
            }
            self.data["suggestions"][k] = json!(list);
        }
        self.data["pending"].as_array_mut().unwrap().remove(i);
        self.persist()
    }
    fn stop(&mut self) -> Result<()> {
        let s = self.session.take().ok_or("No recording")?;
        let seconds = s.status()["seconds"].as_f64().unwrap_or(0.) as u64;
        self.data["active"]["seconds"] = json!(seconds);
        let id = text(&self.data["active"]["id"]).to_owned();
        self.state = json!({"mode":"idle","seconds":seconds,"fields":{},"source":self.settings()["source"],"path":"","bytes":0,"warning":"","micLevel":0,"systemLevel":0});
        let result = s.stop();
        self.queue()?;
        if let Err(e) = result.and_then(|_| self.finish(&id, &Value::Null)) {
            self.state["warning"] = json!(e)
        }
        Ok(())
    }
    pub fn command(&mut self, q: &Value) -> Result<Value> {
        match text(&q["action"]) {
            "start" => self.start(q)?,
            "update" => {
                if !self.busy() && q["source"].is_string() {
                    self.state["source"] = q["source"].clone();
                }
                merge(&mut self.state["fields"], &q["fields"])?;
                if self.busy() {
                    self.data["active"]["fields"] = self.state["fields"].clone();
                    self.persist()?;
                }
            }
            "stop" => self.stop()?,
            "pause" | "resume" => {
                let pause = q["action"] == "pause";
                self.session.as_ref().ok_or("No recording")?.pause(pause);
                self.state["mode"] = json!(if pause { "paused" } else { "recording" });
            }
            "finish" => self.finish(text(&q["id"]), &q["fields"])?,
            "preview" => {
                let example = json!({
                    "stamp": stamp(),
                    "seconds": 1800,
                    "counter": self.data["counter"].as_u64().unwrap_or(0) + 1,
                    "source": q["settings"]["source"],
                    "settings": q["settings"],
                    "fields": q["fields"]
                });
                return render(&example).map(Value::String);
            }
            "status" => {}
            _ => return Err("Unknown command".into()),
        }
        Ok(self.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_space_and_empty_recordings_are_not_published() {
        assert!(ensure_space(0).is_err());
        let dir = tempfile::tempdir().unwrap();
        let mut r = Recorder::load(dir.path()).unwrap();
        let file = dir.path().join("failed.part");
        fs::write(&file, b"").unwrap();
        r.data["active"] = json!({"path":file});
        r.persist().unwrap();
        assert!(r.queue().is_err());
        assert!(!file.with_extension("mp3").exists());
        let recovered = Recorder::load(dir.path()).unwrap();
        assert_eq!(recovered.status()["pending"], json!([]));
    }
    #[test]
    fn cannot_replace_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("test.part");
        let target = dir.path().join("important.mp3");
        fs::write(&source, b"new").unwrap();
        fs::write(&target, b"prior").unwrap();
        assert!(move_new(&source, &target).is_err());
        assert_eq!(fs::read(target).unwrap(), b"prior");
        assert!(source.exists());
    }

    #[test]
    fn bad_config_and_failed_save_do_not_reset_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Recorder::load(dir.path()).unwrap();
        fs::write(&r.file, b"broken").unwrap();
        assert!(Recorder::load(dir.path()).is_err());
        fs::create_dir(r.file.with_extension("tmp")).unwrap();
        let old = r.settings().clone();
        let mut update = old.clone();
        update["folder"] = json!(dir.path());
        assert!(r.save(update).is_err());
        assert_eq!(&old, r.settings());
    }

    #[test]
    fn recovery_resumes_a_rename_interrupted_before_journal_commit() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Recorder::load(dir.path()).unwrap();
        let mut cfg = r.settings().clone();
        cfg["folder"] = json!(dir.path());
        r.save(cfg).unwrap();
        r.command(&json!({"action":"start"})).unwrap();
        let part = PathBuf::from(text(&r.data["active"]["path"]));
        fs::rename(&part, part.with_extension("mp3")).unwrap();
        drop(r);
        let mut r = Recorder::load(dir.path()).unwrap();
        assert_eq!(r.data["pending"].as_array().unwrap().len(), 1);
        let item = &r.data["pending"][0];
        let id = item["id"].clone();
        let title = format!("Recording_{} - Review.mp3", text(&item["stamp"]));
        fs::rename(part.with_extension("mp3"), dir.path().join(title)).unwrap();
        assert!(r.finish(text(&id), &json!({"title":"Review"})).is_err());
    }
}
