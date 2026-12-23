// lock-free output meter and 16-band spectrum analyzer fed directly from the audio callback

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const BANDS: usize = 16;

// log-spaced centers from 40 Hz to 14 kHz for the compact Audio Lab visualizer
const BAND_FREQS: [f32; BANDS] = [
    40.0, 63.0, 95.0, 140.0, 210.0, 315.0, 470.0, 700.0,
    1050.0, 1550.0, 2300.0, 3400.0, 5000.0, 7400.0, 10500.0, 14000.0,
];

#[derive(Clone, Copy, Debug)]
pub struct MeterSnapshot {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms: f32,
    pub bands: [f32; BANDS],
}

impl Default for MeterSnapshot {
    fn default() -> Self {
        Self { peak_l: 0.0, peak_r: 0.0, rms: 0.0, bands: [0.0; BANDS] }
    }
}

pub struct Meter {
    active: AtomicBool,
    peak_l: AtomicU32,
    peak_r: AtomicU32,
    rms: AtomicU32,
    bands: [AtomicU32; BANDS],
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            peak_l: AtomicU32::new(0),
            peak_r: AtomicU32::new(0),
            rms: AtomicU32::new(0),
            bands: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl Meter {
    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Relaxed);
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> MeterSnapshot {
        let bands = std::array::from_fn(|i| f32::from_bits(self.bands[i].load(Ordering::Relaxed)).clamp(0.0, 1.0));
        MeterSnapshot {
            peak_l: f32::from_bits(self.peak_l.load(Ordering::Relaxed)).clamp(0.0, 1.5),
            peak_r: f32::from_bits(self.peak_r.load(Ordering::Relaxed)).clamp(0.0, 1.5),
            rms: f32::from_bits(self.rms.load(Ordering::Relaxed)).clamp(0.0, 1.5),
            bands,
        }
    }

    pub fn clear(&self) {
        self.peak_l.store(0, Ordering::Relaxed);
        self.peak_r.store(0, Ordering::Relaxed);
        self.rms.store(0, Ordering::Relaxed);
        for b in &self.bands {
            b.store(0, Ordering::Relaxed);
        }
    }
}

// lightweight bandpass envelope follower per band, kept inside the audio callback
struct BandFilter {
    b0: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
    env: f32,
}

impl BandFilter {
    fn new(freq: f32, rate: f32) -> Self {
        let fc = freq.clamp(20.0, rate * 0.45);
        let q = 2.6f32;
        let w0 = 2.0 * PI * fc / rate;
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: alpha / a0,
            a1: (-2.0 * w0.cos()) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
            env: 0.0,
        }
    }

    #[inline]
    fn step(&mut self, x: f32, decay: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.z2 - self.a1 * y;
        self.z2 = -self.b0 * x - self.a2 * y;
        let a = y.abs();
        self.env = if a > self.env { a } else { self.env * decay };
        self.env
    }
}

pub struct MeterTap {
    channels: usize,
    filters: Vec<BandFilter>,
    decay: f32,
    peak_l: f32,
    peak_r: f32,
}

impl MeterTap {
    pub fn new(rate: u32, channels: usize) -> Self {
        let r = rate as f32;
        let filters = BAND_FREQS.iter().map(|&f| BandFilter::new(f, r)).collect();
        let decay = (-1.0 / (0.045 * r).max(1.0)).exp();
        Self { channels: channels.max(1), filters, decay, peak_l: 0.0, peak_r: 0.0 }
    }

    pub fn push(&mut self, meter: &Meter, samples: &[f32]) {
        if samples.is_empty() || !meter.is_active() {
            return;
        }
        let ch = self.channels;
        let mut block_l = 0.0f32;
        let mut block_r = 0.0f32;
        let mut sq = 0.0f32;
        let frames = samples.len() / ch;
        for frame in samples.chunks_exact(ch) {
            let l = frame[0];
            let r = if ch >= 2 { frame[1] } else { l };
            block_l = block_l.max(l.abs());
            block_r = block_r.max(r.abs());
            let mono = (l + r) * 0.5;
            sq += mono * mono;
            for f in &mut self.filters {
                f.step(mono, self.decay);
            }
        }
        self.peak_l = block_l.max(self.peak_l * 0.85);
        self.peak_r = block_r.max(self.peak_r * 0.85);
        let rms = if frames > 0 { (sq / frames as f32).sqrt() } else { 0.0 };

        meter.peak_l.store(self.peak_l.to_bits(), Ordering::Relaxed);
        meter.peak_r.store(self.peak_r.to_bits(), Ordering::Relaxed);
        meter.rms.store(rms.to_bits(), Ordering::Relaxed);
        for (i, f) in self.filters.iter().enumerate() {
            // compress dynamic range mildly so quiet and loud bands both read cleanly
            let norm = (f.env * 2.8).sqrt().clamp(0.0, 1.0);
            meter.bands[i].store(norm.to_bits(), Ordering::Relaxed);
        }
    }
}
