#[cfg(test)]
use crate::tests::default_host;
use crate::Shared;
#[cfg(not(test))]
use cpal::default_host;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, ErrorKind, SampleFormat, Stream,
};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub(crate) const MIC: usize = 0;
pub(crate) const SYSTEM: usize = 1;
const LABELS: [&str; 2] = ["Microphone", "System audio"];

fn endpoints(id: usize) -> impl Iterator<Item = (String, Device)> {
    default_host()
        .devices()
        .into_iter()
        .flatten()
        .filter(move |device| {
            if id == MIC {
                device.supports_input()
            } else {
                device.supports_output()
            }
        })
        .filter_map(|device| Some((device.description().ok()?.name().to_owned(), device)))
}

pub fn devices() -> Value {
    let names = |id| endpoints(id).map(|(name, _)| name).collect::<Vec<_>>();
    json!({ "mic": names(MIC), "system": names(SYSTEM) })
}

fn select(id: usize, name: &str) -> Option<Device> {
    if !name.is_empty() {
        endpoints(id).find(|(n, _)| n == name).map(|(_, d)| d)
    } else if id == MIC {
        default_host().default_input_device()
    } else {
        default_host().default_output_device()
    }
}

fn stream_error(failed: &AtomicBool, kind: ErrorKind) {
    if !matches!(kind, ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
        failed.store(true, Ordering::Release);
    }
}

fn native_config(id: usize, device: &Device) -> Result<cpal::SupportedStreamConfig, cpal::Error> {
    if id == MIC {
        device.default_input_config()
    } else {
        device.default_output_config()
    }
}

pub(crate) struct Input {
    id: usize,
    name: String,
    failed: Arc<AtomicBool>,
    stream: Option<Stream>,
    retry: Instant,
}

impl Input {
    pub fn open(id: usize, name: String, mixer: &Shared) -> Result<Self, String> {
        let mut input = Self {
            id,
            name,
            failed: Arc::default(),
            stream: None,
            retry: Instant::now(),
        };
        input.stream = Some(
            input
                .connect(mixer)
                .map_err(|err| format!("{}: {err}", LABELS[id]))?,
        );
        Ok(input)
    }

    fn connect(&self, mixer: &Shared) -> Result<Stream, Box<dyn std::error::Error>> {
        let id = self.id;
        let device = select(id, &self.name).ok_or("device unavailable")?;
        let config = native_config(id, &device)?;
        let failed = self.failed.clone();
        let on_error = move |e: cpal::Error| stream_error(&failed, e.kind());
        let mixer = mixer.clone();
        let channels = usize::from(config.channels());
        let rate = config.sample_rate();
        // Building an input stream on a render device selects WASAPI loopback.
        macro_rules! capture {
            ($t:ty) => {
                device.build_input_stream(
                    config.into(),
                    move |data: &[$t], info| {
                        let ts = info.timestamp();
                        let delay = ts.callback.duration_since(ts.capture);
                        let now = Instant::now();
                        let duration =
                            Duration::from_secs_f64((data.len() / channels) as f64 / rate as f64);
                        let captured = now
                            .checked_sub(delay.max(duration))
                            .unwrap_or(now - duration);
                        mixer
                            .lock()
                            .unwrap()
                            .input(id, data, channels, rate, captured);
                    },
                    on_error,
                    None,
                )?
            };
        }
        let stream = match config.sample_format() {
            SampleFormat::F32 => capture!(f32),
            SampleFormat::I16 => capture!(i16),
            SampleFormat::I24 => capture!(cpal::I24),
            SampleFormat::I32 => capture!(i32),
            other => return Err(format!("unsupported format {other}").into()),
        };
        stream.play()?;
        Ok(stream)
    }

    pub fn recover(&mut self, mixer: &Shared) {
        // Default endpoint changes also invalidate the original WASAPI stream.
        if self.failed.swap(false, Ordering::AcqRel) {
            self.stream = None;
        }
        if self.stream.is_some() || Instant::now() < self.retry {
            return;
        }
        let message = match self.connect(mixer) {
            Ok(stream) => {
                self.stream = Some(stream);
                String::new()
            }
            Err(error) => {
                self.retry = Instant::now() + Duration::from_secs(1);
                format!("{}: {error}. Reconnecting…", LABELS[self.id])
            }
        };
        mixer.lock().unwrap().tracks[self.id].warning = message;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mixer;
    use std::sync::Mutex;

    #[test]
    fn disconnected_endpoint_warns_and_retries_with_backoff() {
        let state = Arc::new(Mutex::new(Mixer::new(false)));
        let mut input = Input {
            id: SYSTEM,
            name: "missing".into(),
            failed: Arc::new(AtomicBool::new(true)),
            stream: None,
            retry: Instant::now(),
        };
        input.recover(&state);
        let retry = input.retry;
        assert!(retry > Instant::now());
        assert!(state.lock().unwrap().tracks[SYSTEM]
            .warning
            .contains("Reconnecting"));
        input.recover(&state);
        assert_eq!(input.retry, retry);
    }

    #[test]
    fn invalidated_endpoint_reconnects_and_clears_warning() {
        let state = Arc::new(Mutex::new(Mixer::new(false)));
        let mut input = Input::open(SYSTEM, String::new(), &state).unwrap();
        state.lock().unwrap().tracks[SYSTEM].warning = "Reconnecting".into();
        crate::tests::switch_output(true);
        assert!(select(SYSTEM, "Speakers").is_some());
        state.lock().unwrap().pause(false);
        std::thread::sleep(Duration::from_millis(20));
        stream_error(&input.failed, ErrorKind::StreamInvalidated);
        input.recover(&state);
        crate::tests::switch_output(false);
        assert!(input.stream.is_some());
        let mut mixer = state.lock().unwrap();
        assert!(mixer.tracks[SYSTEM].warning.is_empty());
        mixer.pause(true);
        let mut pcm = [0; crate::BLOCK];
        let mut peak = 0;
        while mixer.render(&mut pcm) > 0 {
            peak = peak.max(*pcm.iter().max().unwrap());
        }
        assert_eq!(peak, 16_383, "expected the replacement display's audio");
    }

    #[test]
    fn empty_selection_uses_system_defaults_without_starting_streams() {
        let host = default_host();
        for (id, default) in [
            (MIC, host.default_input_device()),
            (SYSTEM, host.default_output_device()),
        ] {
            if let Some(device) = &default {
                let config = native_config(id, device).unwrap();
                assert!(config.channels() > 0 && config.sample_rate() > 0);
            }
            assert_eq!(
                select(id, "").map(|d| d.id().unwrap()),
                default.map(|d| d.id().unwrap())
            );
        }
    }

    #[test]
    fn transient_underrun_does_not_force_a_reconnect() {
        let failed = AtomicBool::new(false);
        stream_error(&failed, ErrorKind::Xrun);
        assert!(!failed.load(Ordering::Acquire));
        stream_error(&failed, ErrorKind::DeviceNotAvailable);
        assert!(failed.load(Ordering::Acquire));
    }
}
