mod common;
use common::{amplitude, decode};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use overtone_audio::start;
use std::{f32::consts::TAU, thread, time::Duration};
#[test]
#[ignore = "Requires an idle WASAPI output endpoint reserved for synthetic audio"]
fn loopback() {
    let name = std::env::var("OVERTONE_TEST_OUTPUT").unwrap();
    let output = cpal::default_host()
        .output_devices()
        .unwrap()
        .find(|d| d.description().unwrap().name() == name)
        .unwrap();
    let config = output.default_output_config().unwrap();
    let rate = config.sample_rate() as f32;
    let channels = config.channels() as usize;
    let mut i = 0;
    let tone = output
        .build_output_stream(
            config.into(),
            move |samples: &mut [f32], _| {
                for frame in samples.chunks_exact_mut(channels) {
                    frame.fill(0.01 * (TAU * i as f32 * 660. / rate).sin());
                    i += 1;
                }
            },
            |e| panic!("{e}"),
            None,
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loopback.part");
    assert!(start(
        path.clone(),
        "both".into(),
        "missing".into(),
        name.clone(),
        128
    )
    .is_err());
    assert!(!path.exists());
    let session = start(
        path.clone(),
        "system".into(),
        String::new(),
        name.clone(),
        128,
    )
    .unwrap();
    tone.play().unwrap();
    thread::sleep(Duration::from_millis(850));
    let status = session.status();
    session.stop().unwrap();
    drop(tone);
    let audio = decode(&path, 128);
    let size = path.metadata().unwrap().len();
    assert!(start(path.clone(), "system".into(), String::new(), name, 128).is_err());
    assert_eq!(path.metadata().unwrap().len(), size);
    let peak = amplitude(&audio, 660.);
    println!("Loopback status {status}, amplitude {peak}");
    assert_eq!(status["warning"], "");
    assert!(status["systemLevel"].as_f64().unwrap() > 0.);
    assert!(peak > 0.0001);
}
