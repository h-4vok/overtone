use std::{f32::consts::TAU, fs::File, path::Path};
pub const RATE: usize = 48_000;
use symphonia::core::{
    audio::{AudioBufferRef, Signal},
    io::MediaSourceStream,
};

pub fn decode(path: &Path, bitrate: usize) -> Vec<f32> {
    let source = MediaSourceStream::new(Box::new(File::open(path).unwrap()), Default::default());
    let mut reader = symphonia::default::get_probe()
        .format(
            &Default::default(),
            source,
            &Default::default(),
            &Default::default(),
        )
        .unwrap()
        .format;
    let mut decoder = symphonia::default::get_codecs()
        .make(
            &reader.default_track().unwrap().codec_params,
            &Default::default(),
        )
        .unwrap();
    let mut samples = Vec::new();
    while let Ok(packet) = reader.next_packet() {
        assert_eq!(packet.data.len(), bitrate * 3);
        let AudioBufferRef::F32(pcm) = decoder.decode(&packet).unwrap() else {
            panic!()
        };
        assert_eq!(pcm.spec().rate, RATE as u32);
        assert_eq!(pcm.spec().channels.count(), 1);
        samples.extend_from_slice(pcm.chan(0));
    }
    assert!(!samples.is_empty());
    samples
}

pub fn amplitude(data: &[f32], frequency: f32) -> f32 {
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    for (i, sample) in data.iter().enumerate() {
        let (sin, cos) = (TAU * i as f32 * frequency / RATE as f32).sin_cos();
        x += sample * sin;
        y += sample * cos;
    }
    2.0 * x.hypot(y) / data.len() as f32
}
