use super::*;
use std::f32::consts::TAU;
#[path = "../tests/common/mod.rs"]
mod common;
use common::{amplitude, decode};
#[path = "synthetic.rs"]
mod synthetic;
pub(crate) use synthetic::{default_host, switch_output};

#[test]
fn simulated_capture_routes_native_formats_and_rejects_unsupported_audio() {
    for name in ["Mic", "16-bit", "24-bit", "32-bit"] {
        let state = Arc::new(Mutex::new(Mixer::new(false)));
        state.lock().unwrap().pause(false);
        thread::sleep(Duration::from_millis(25));
        let _stream = Input::open(MIC, name.into(), &state).unwrap();
        let mut mix = state.lock().unwrap();
        mix.pause(true);
        let mut pcm = [0; BLOCK];
        let mut peak = 0;
        while mix.render(&mut pcm) > 0 {
            peak = peak.max(*pcm.iter().max().unwrap());
        }
        assert_eq!(peak, 8191, "{name} peak {peak}");
    }
    let mixer = Arc::new(Mutex::new(Mixer::new(false)));
    assert!(Input::open(MIC, "Unsupported".into(), &mixer).is_err());
}

#[test]
fn both_defaults_write_a_recording_without_overwriting_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.part");
    let open = || {
        start(
            path.clone(),
            "both".into(),
            String::new(),
            String::new(),
            128,
        )
    };
    let session = open().unwrap();
    thread::sleep(Duration::from_millis(250));
    session.stop().unwrap();
    let data = std::fs::read(&path).unwrap();
    assert!(!data.is_empty());
    assert!(open().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), data);
}

#[test]
fn synthetic_two_tone_mp3_streams_to_disk_and_excludes_pauses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.mp3.part");
    let mixer = Arc::new(Mutex::new(Mixer::new(true)));
    let session = Session::run(
        mixer.clone(),
        vec![],
        File::create_new(&path).unwrap(),
        path.clone(),
        Bitrate::Kbps192,
    )
    .unwrap();
    let start = Instant::now();
    for (id, frequency) in [440., 880.].into_iter().enumerate() {
        let data = (0..RATE)
            .map(|i| (TAU * i as f32 * frequency / RATE as f32).sin() * 0.5)
            .collect::<Vec<_>>();
        mixer
            .lock()
            .unwrap()
            .input(id, &data, 1, RATE as u32, start);
    }
    thread::sleep(Duration::from_millis(700));
    let state = session.status();
    assert_eq!(state["warning"], "");
    assert!(state["micLevel"].as_f64().unwrap() > 0.3);
    assert!(state["systemLevel"].as_f64().unwrap() > 0.3);
    assert!(path.metadata().unwrap().len() > 1000);
    session.pause(true);
    let paused = mixer.lock().unwrap().elapsed();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(paused, mixer.lock().unwrap().elapsed());
    assert_eq!(session.status()["micLevel"], 0.);
    session.pause(false);
    thread::sleep(Duration::from_millis(400));
    session.pause(true);
    let expected = mixer.lock().unwrap().elapsed();
    assert_eq!(session.status()["seconds"], expected / RATE);
    session.stop().unwrap();
    let audio = decode(&path, 192);
    assert!(audio.len().abs_diff(expected) < 2304);
    for frequency in [440., 880.] {
        assert!(amplitude(&audio[..RATE / 2], frequency) > 0.15);
    }
    assert!(audio[audio.len() - RATE / 5..]
        .iter()
        .all(|s| s.abs() < 0.01));
}

#[test]
fn warnings_clear_when_sound_and_space_return() {
    let mixer = Arc::new(Mutex::new(Mixer::new(false)));
    let session = Session {
        mixer: mixer.clone(),
        worker: None,
    };
    {
        let mut mix = mixer.lock().unwrap();
        mix.low_space = true;
        mix.silent_frames = 30 * RATE;
    }
    let status = session.status();
    let warning = status["warning"].as_str().unwrap();
    assert!(warning.contains("disk space"));
    assert!(warning.contains("No audio"));
    {
        let mut mix = mixer.lock().unwrap();
        mix.low_space = false;
        mix.pause(false);
        mix.input(0, &[0.5_f32; BLOCK], 1, RATE as u32, Instant::now());
        thread::sleep(Duration::from_millis(25));
        mix.pause(true);
        mix.render(&mut [0; BLOCK]);
    }
    assert_eq!(session.status()["warning"], "");
}

#[test]
fn io_failure_retains_partial_and_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("read-only.part");
    std::fs::write(&path, b"partial").unwrap();
    let mixer = Arc::new(Mutex::new(Mixer::new(false)));
    let session = Session::run(
        mixer,
        vec![],
        File::open(&path).unwrap(),
        path.clone(),
        Bitrate::Kbps64,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while session.status()["warning"] == "" {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
    }
    session.pause(false);
    assert!(session.mixer.lock().unwrap().stopped);
    assert!(session.stop().unwrap_err().contains("Recording stopped"));
    assert_eq!(std::fs::read(path).unwrap(), b"partial");
}

#[test]
fn invalid_selections_never_open_default_devices_or_create_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.part");
    for (source, bitrate) in [
        ("bad", 128),
        ("mic", 128),
        ("both", 128),
        ("system", 128),
        ("both", 65536 + 128),
    ] {
        assert!(start(
            path.clone(),
            source.into(),
            "missing".into(),
            "missing".into(),
            bitrate
        )
        .is_err());
    }
    assert!(!path.exists());
    let list = devices();
    assert!(list["system"].is_array());
    assert!(list["mic"].is_array());
}

#[cfg(not(debug_assertions))]
#[test]
#[ignore = "Accelerated 4h endurance run writing 230 MB"]
fn four_hour_mp3() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("endurance.part");
    let mixer = Arc::new(Mutex::new(Mixer::new(true)));
    let silence = vec![0.; RATE];
    let tone = (0..RATE)
        .map(|i| (TAU * i as f32 * 440. / RATE as f32).sin() * 0.4)
        .collect::<Vec<_>>();
    let start = Instant::now();
    let session = Session::run(
        mixer.clone(),
        vec![],
        File::create_new(&path).unwrap(),
        path.clone(),
        Bitrate::Kbps128,
    )
    .unwrap();
    let worker = session.worker.as_ref().unwrap();
    let mut bytes = 0;
    for second in 0..14_400 {
        let data = if second % 60 == 0 { &tone } else { &silence };
        while !mixer.lock().unwrap().feed_second(data) {
            assert!(!worker.is_finished());
            thread::sleep(Duration::from_micros(200));
        }
        worker.thread().unpark();
        if second % 600 == 599 {
            let size = path.metadata().unwrap().len();
            assert!(size > bytes);
            bytes = size;
            println!(
                "{}s audio, {bytes} bytes, {:.2?} wall",
                second + 1,
                start.elapsed()
            );
        }
    }
    assert_eq!(session.status()["seconds"], 14_400);
    let stopping = Instant::now();
    session.stop().unwrap();
    let latency = stopping.elapsed();
    let bytes = path.metadata().unwrap().len();
    println!(
        "14,400s audio, {bytes} bytes, {:.2?} wall, {latency:?} stop",
        start.elapsed()
    );
    assert!(bytes.abs_diff(14_400 * 16_000) < 1024);
    assert!(latency < Duration::from_secs(1));
}
#[test]
fn microphone_jitter_does_not_punch_periodic_holes_in_mp3() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mic.part");
    let mixer = Arc::new(Mutex::new(Mixer::new(false)));
    let session = Session::run(
        mixer.clone(),
        vec![],
        File::create_new(&path).unwrap(),
        path.clone(),
        Bitrate::Kbps128,
    )
    .unwrap();
    let start = Instant::now();
    // Consecutive 10 ms packets with alternating 5 ms callback delays.
    // The audio itself is continuous, including across packet boundaries.
    let wave = (0..RATE / 100)
        .map(|i| 0.03 * (TAU * 500. * i as f32 / RATE as f32).sin())
        .collect::<Vec<_>>();
    for i in 0..80 {
        let captured = start + Duration::from_millis(i * 10 + i % 2 * 5);
        mixer
            .lock()
            .unwrap()
            .input(MIC, &wave, 1, RATE as u32, captured);
    }
    thread::sleep(Duration::from_millis(600));
    session.stop().unwrap();
    let audio = decode(&path, 128);
    let middle = &audio[RATE / 10..RATE / 2];
    let levels = middle
        .as_chunks::<192>()
        .0
        .iter()
        .map(|chunk| amplitude(chunk, 500.))
        .collect::<Vec<_>>();
    let min = levels.iter().copied().fold(f32::INFINITY, f32::min);
    let max = levels.iter().copied().fold(0., f32::max);
    assert!(
        min > 0.8 * max && max > 0.005,
        "4 ms tone amplitudes {min} to {max}"
    );
}
