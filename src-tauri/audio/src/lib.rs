mod device;
mod mixer;

#[cfg(test)]
mod tests;

use audio2mp3_core::{Bitrate, EncoderConfig, Mp3Encoder};
pub use device::devices;
use device::{Input, MIC, SYSTEM};
use mixer::{Mixer, BLOCK, RATE};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Shared = Arc<Mutex<Mixer>>;

pub struct Session {
    mixer: Shared,
    worker: Option<JoinHandle<Result<(), String>>>,
}

/// Writes directly to a new partial file. Only the caller publishes it after stop succeeds.
pub fn start(
    path: PathBuf,
    source: String,
    mic: String,
    system: String,
    bitrate: u32,
) -> Result<Session, String> {
    let bitrate =
        Bitrate::from_kbps(bitrate.try_into().unwrap_or_default()).map_err(|e| e.to_string())?;
    let mixer = Arc::new(Mutex::new(Mixer::new(source == "both")));
    let inputs = match source.as_str() {
        "mic" => vec![Input::open(MIC, mic, &mixer)?],
        "system" => vec![Input::open(SYSTEM, system, &mixer)?],
        "both" => vec![
            Input::open(SYSTEM, system, &mixer)?,
            Input::open(MIC, mic, &mixer)?,
        ],
        _ => return Err("Expected mic, system or both".into()),
    };
    let file = File::create_new(&path).map_err(|e| e.to_string())?;
    Session::run(mixer, inputs, file, path, bitrate)
}

impl Session {
    fn run(
        mixer: Shared,
        inputs: Vec<Input>,
        file: File,
        path: PathBuf,
        bitrate: Bitrate,
    ) -> Result<Self, String> {
        let state = mixer.clone();
        mixer.lock().unwrap().pause(false);
        let worker = thread::Builder::new()
            .name("mp3".into())
            .spawn(move || {
                record(&state, inputs, file, path, bitrate).map_err(|e| {
                    let mut mix = state.lock().unwrap();
                    mix.pause(true);
                    mix.stopped = true;
                    mix.warning = format!("Recording stopped: {e}");
                    mix.warning.clone()
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            mixer,
            worker: Some(worker),
        })
    }

    pub fn pause(&self, paused: bool) {
        self.mixer.lock().unwrap().pause(paused);
    }

    pub fn status(&self) -> Value {
        let mix = self.mixer.lock().unwrap();
        let [mic, system] = &mix.tracks;
        let frame = mix.elapsed();
        let disk = if mix.low_space {
            "Low disk space. Less than 64 MiB remaining."
        } else {
            ""
        };
        let silence = if mix.silent_frames >= RATE * 30 {
            "No audio signal for 30 seconds."
        } else {
            ""
        };
        let warning = [
            mix.warning.as_str(),
            &mic.warning,
            &system.warning,
            disk,
            silence,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        json!({
            "micLevel": mic.level(frame),
            "systemLevel": system.level(frame),
            "warning": warning,
            "seconds": frame / RATE,
        })
    }

    pub fn stop(mut self) -> Result<(), String> {
        self.finish()
    }

    fn finish(&mut self) -> Result<(), String> {
        if let Some(worker) = self.worker.take() {
            {
                let mut mixer = self.mixer.lock().unwrap();
                mixer.pause(true);
                mixer.stopped = true;
            }
            worker.thread().unpark();
            worker.join().map_err(|_| "Audio worker failed")??;
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn record(
    state: &Shared,
    mut inputs: Vec<Input>,
    mut file: File,
    path: PathBuf,
    bitrate: Bitrate,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut encoder = Mp3Encoder::new(EncoderConfig {
        sample_rate: RATE as u32,
        channels: 1,
        bitrate,
    })?;
    let mut pcm = [0_i16; BLOCK];
    let mut bytes = Vec::new();
    let mut check_disk = Instant::now();
    loop {
        if Instant::now() >= check_disk {
            let space = fs2::available_space(path.parent().unwrap_or(&path));
            state.lock().unwrap().low_space = space.is_ok_and(|n| n < 64 * 1024 * 1024);
            check_disk = Instant::now() + Duration::from_secs(5);
        }
        let (n, stopped) = {
            let mut mix = state.lock().unwrap();
            (mix.render(&mut pcm), mix.stopped)
        };
        if n == 0 {
            if stopped {
                break;
            }
            for input in &mut inputs {
                input.recover(state);
            }
            thread::park_timeout(Duration::from_millis(15));
            continue;
        }
        bytes.clear();
        encoder.encode(&pcm[..n], &mut bytes)?;
        file.write_all(&bytes)?;
    }
    bytes.clear();
    encoder.flush(&mut bytes)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}
