//! Fixed-time mixer. WASAPI can stop delivering loopback buffers when the
//! speakers are idle, so neither endpoint can be the recording clock.

use cpal::{FromSample, Sample};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub const RATE: usize = 48_000;
pub const BLOCK: usize = RATE / 50;
const CAPACITY: usize = RATE * 2;
const LOOKAHEAD: usize = RATE / 10;

pub fn frames(time: Duration) -> usize {
    (time.as_secs_f64() * RATE as f64).round() as usize
}

#[derive(Default)]
pub struct Track {
    queue: VecDeque<f32>,
    peak: f32,
    peak_at: usize,
    pub warning: String,
}

impl Track {
    // Meter time follows incoming samples, independently of the encoder's lookahead.
    pub fn level(&self, frame: usize) -> f32 {
        let age = frame.saturating_sub(self.peak_at) as f32 / RATE as f32;
        self.peak * (-9.0 * age).exp()
    }
}

pub struct Mixer {
    pub tracks: [Track; 2],
    pub warning: String,
    pub stopped: bool,
    pub silent_frames: usize,
    pub low_space: bool,
    running: Option<Instant>,
    previous: usize,
    written: usize,
    gain: f32,
}

impl Mixer {
    pub fn new(both: bool) -> Self {
        Self {
            tracks: std::array::from_fn(|_| Track {
                queue: VecDeque::with_capacity(CAPACITY),
                ..Track::default()
            }),
            warning: String::new(),
            stopped: false,
            silent_frames: 0,
            low_space: false,
            running: None,
            previous: 0,
            written: 0,
            gain: if both { 0.5 } else { 1.0 },
        }
    }

    pub fn elapsed(&self) -> usize {
        self.previous + self.running.map_or(0, |start| frames(start.elapsed()))
    }

    pub fn pause(&mut self, paused: bool) {
        if paused {
            self.previous = self.elapsed();
            self.running = None;
            for track in &mut self.tracks {
                track.peak = 0.0;
                track.queue.truncate(self.previous - self.written);
            }
        } else if !self.stopped {
            self.running.get_or_insert_with(Instant::now);
        }
    }

    pub fn input<T: Sample>(
        &mut self,
        id: usize,
        data: &[T],
        channels: usize,
        rate: u32,
        captured: Instant,
    ) where
        f32: FromSample<T>,
    {
        let Some(start) = self.running else { return };
        let count = (data.len() / channels * RATE + rate as usize / 2) / rate as usize;
        // Trim packets that straddle start or resume, including audio captured during pause.
        let skip = frames(start.saturating_duration_since(captured));
        if skip >= count {
            return;
        }
        let position = self.previous + frames(captured.saturating_duration_since(start));
        if position < self.written {
            self.warning = "Late audio packet dropped".into();
            return;
        }
        let track = &mut self.tracks[id];
        let queue = &mut track.queue;
        let offset = position - self.written;
        // Consecutive WASAPI buffers carry contiguous samples even when callbacks
        // arrive in bursts. Follow sample count inside half the 100 ms lookahead.
        // A larger discontinuity (e.g. idle loopback) needs wall-clock alignment.
        let offset = if !queue.is_empty() && queue.len().abs_diff(offset) < LOOKAHEAD / 2 {
            queue.len()
        } else {
            offset
        };
        if offset + count - skip > CAPACITY {
            self.warning = "Audio buffer full. Some samples were lost".into();
            return;
        }
        queue.resize(offset, 0.0);
        let mono = |i: usize| {
            let frame = &data[i * channels..(i + 1) * channels];
            frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32
        };
        let mut peak = 0.0_f32;
        for i in skip..count {
            let pos = i * rate as usize;
            let left = pos / RATE;
            let a = mono(left);
            let fraction = pos % RATE;
            let value = if fraction == 0 || left + 1 == data.len() / channels {
                a
            } else {
                a + (mono(left + 1) - a) * (fraction as f32 / RATE as f32)
            };
            peak = peak.max(value.abs());
            queue.push_back(value);
        }
        let end = self.written + queue.len();
        if peak >= track.level(end) {
            track.peak = peak.min(1.0);
            track.peak_at = end;
        }
    }

    pub fn render(&mut self, pcm: &mut [i16; BLOCK]) -> usize {
        let pending = self.elapsed() - self.written;
        let n = if self.running.is_some() {
            if pending < BLOCK + LOOKAHEAD {
                return 0;
            }
            BLOCK
        } else {
            pending.min(BLOCK)
        };
        let mut silent = true;
        for sample in &mut pcm[..n] {
            let mut mix = 0.0;
            for track in &mut self.tracks {
                let value = track.queue.pop_front().unwrap_or_default();
                silent &= value.abs() < 0.0001;
                mix += value;
            }
            *sample = (mix * self.gain * i16::MAX as f32) as i16;
        }
        self.written += n;
        if silent {
            self.silent_frames += n;
        } else {
            self.silent_frames = 0;
        }
        n
    }

    #[cfg(all(test, not(debug_assertions)))]
    pub fn feed_second(&mut self, data: &[f32]) -> bool {
        if self.written != self.previous {
            return false;
        }
        let time = Instant::now();
        self.running = Some(time);
        for id in 0..2 {
            self.input(id, data, 1, RATE as u32, time);
            assert_eq!(self.tracks[id].queue.capacity(), CAPACITY);
        }
        self.running = None;
        self.previous += RATE;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_aligns_capture_times_across_rates_and_inserts_silence_for_idle_loopback() {
        let mut mix = Mixer::new(true);
        let start = Instant::now() - Duration::from_millis(200);
        mix.running = Some(start);
        let mut pcm = [0; BLOCK];
        // Both packets begin 20 ms after start, while the first 20 ms are silent.
        let captured = start + Duration::from_millis(20);
        mix.input(0, &[16384_i16; 882 * 2], 2, 44100, captured);
        mix.input(1, &[0.75_f32; 960], 1, 48000, captured);
        assert_eq!(mix.render(&mut pcm), BLOCK);
        assert!(pcm.iter().all(|v| *v == 0));
        assert_eq!(mix.render(&mut pcm), BLOCK);
        assert!((pcm[480] - 20479).abs() < 2);
        assert_eq!(mix.tracks[0].level(mix.written), 0.5);
        assert_eq!(mix.tracks[1].level(mix.written), 0.75);
        mix.pause(true);
        assert_eq!(mix.tracks[0].level(mix.written), 0.);
        while mix.render(&mut pcm) > 0 {}
        assert_eq!(mix.written, mix.elapsed());
    }

    #[test]
    fn meters_respond_before_encoding_and_decay_when_callbacks_stop() {
        let mut mix = Mixer::new(true);
        let start = Instant::now();
        mix.running = Some(start);
        mix.input(0, &[0.25_f32; BLOCK], 1, 48000, start);
        assert_eq!(mix.written, 0);
        assert_eq!(mix.tracks[0].level(BLOCK), 0.25);
        assert_eq!(mix.tracks[1].level(BLOCK), 0.0);
        mix.input(
            0,
            &[0.01_f32; BLOCK],
            1,
            48000,
            start + Duration::from_millis(20),
        );
        assert!(mix.tracks[0].level(BLOCK * 2) > 0.15);
        assert!(mix.tracks[0].level(RATE) < 0.001);
        mix.pause(true);
        assert_eq!(mix.tracks[0].level(BLOCK), 0.0);
    }

    #[test]
    fn pause_discards_audio_and_clips_packets_that_overlap_resume() {
        let mut mix = Mixer::new(false);
        let now = Instant::now();
        mix.input(0, &[1.; BLOCK], 1, 48000, now);
        assert!(mix.tracks[0].queue.is_empty());
        mix.running = Some(now - Duration::from_millis(10));
        mix.input(0, &[1.; BLOCK], 1, 48000, now - Duration::from_secs(1));
        assert!(mix.tracks[0].queue.is_empty());
        let mut data = [0.25_f32; BLOCK];
        data[..400].fill(1.);
        mix.input(0, &data, 1, 48000, now - Duration::from_millis(20));
        mix.pause(true);
        let mut pcm = [0; BLOCK];
        let n = mix.render(&mut pcm);
        assert!(n >= 480);
        assert_eq!(pcm[200], 8191);
        assert_eq!(pcm[0], 8191);
        assert!(mix.tracks[0].queue.is_empty());
    }

    #[test]
    fn idle_loopback_keeps_real_silence_between_bursts() {
        let mut mix = Mixer::new(false);
        let start = Instant::now() - Duration::from_millis(400);
        mix.running = Some(start);
        mix.input(1, &[0.5_f32; BLOCK], 1, 48000, start);
        mix.input(
            1,
            &[0.5_f32; BLOCK],
            1,
            48000,
            start + Duration::from_millis(100),
        );
        let mut pcm = [0; BLOCK];
        for block in 0..6 {
            assert_eq!(mix.render(&mut pcm), BLOCK);
            let expected = if block == 0 || block == 5 { 16383 } else { 0 };
            assert!(pcm.iter().all(|&v| v == expected));
        }
    }

    #[test]
    fn late_audio_and_queue_overflow_do_not_grow_buffers() {
        let mut mix = Mixer::new(false);
        let now = Instant::now();
        mix.running = Some(now - Duration::from_secs(3));
        mix.input(1, &[1.; BLOCK], 1, 48000, now);
        assert!(mix.warning.contains("buffer full"));
        assert!(mix.tracks[1].queue.is_empty());
        mix.written = RATE * 2;
        mix.input(1, &[1.; BLOCK], 1, 48000, now - Duration::from_millis(2000));
        assert!(mix.warning.contains("Late"));
        mix.input(1, &[1.; BLOCK], 1, 48000, now - Duration::from_millis(40));
        let first = mix.tracks[1].queue.len();
        mix.input(1, &[1.; BLOCK], 1, 48000, now - Duration::from_millis(20));
        assert_eq!(mix.tracks[1].queue.len(), first + BLOCK);
    }
}
