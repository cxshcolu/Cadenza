// real-time audio fx chain running inside the speaker callback: reverb, 8d panning and peak limiter
// all buffers are allocated once when the audio output opens so process() never allocates or locks

use std::f32::consts::{PI, TAU};

static LIVE_EIGHT_D_PHASE: AtomicU32 = AtomicU32::new(0);

/// Live 8D panning phase (radians) directly from the audio DSP thread so UI orbit stays 100% in sync.
pub fn eight_d_phase() -> f32 {
    f32::from_bits(LIVE_EIGHT_D_PHASE.load(Ordering::Relaxed))
}
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq)]
pub struct ReverbSettings {
    pub enabled: bool,
    pub mix: f32,
    pub room_size: f32,
    pub damping: f32,
    pub wet: f32,
    pub dry: f32,
    pub width: f32,
    pub pre_delay_ms: f32,
    pub low_cut_hz: f32,
    pub preset_id: String,
}

impl Default for ReverbSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mix: 0.5,
            room_size: 0.55,
            damping: 0.45,
            wet: 0.6,
            dry: 1.0,
            width: 1.0,
            pre_delay_ms: 12.0,
            low_cut_hz: 180.0,
            preset_id: "room".into(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ReverbPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub mix: f32,
    pub room_size: f32,
    pub damping: f32,
    pub wet: f32,
    pub width: f32,
    pub pre_delay_ms: f32,
    pub low_cut_hz: f32,
}

pub const REVERB_PRESETS: &[ReverbPreset] = &[
    ReverbPreset { id: "room", name: "Room", mix: 0.5, room_size: 0.55, damping: 0.45, wet: 0.6, width: 1.0, pre_delay_ms: 12.0, low_cut_hz: 180.0 },
    ReverbPreset { id: "studio", name: "Studio", mix: 0.4, room_size: 0.3, damping: 0.65, wet: 0.45, width: 0.8, pre_delay_ms: 5.0, low_cut_hz: 250.0 },
    ReverbPreset { id: "bathroom", name: "Bathroom", mix: 0.5, room_size: 0.42, damping: 0.05, wet: 0.7, width: 0.6, pre_delay_ms: 2.0, low_cut_hz: 120.0 },
    ReverbPreset { id: "plate", name: "Plate", mix: 0.45, room_size: 0.65, damping: 0.1, wet: 0.55, width: 1.0, pre_delay_ms: 0.0, low_cut_hz: 300.0 },
    ReverbPreset { id: "hall", name: "Hall", mix: 0.5, room_size: 0.78, damping: 0.35, wet: 0.6, width: 1.0, pre_delay_ms: 25.0, low_cut_hz: 150.0 },
    ReverbPreset { id: "cathedral", name: "Cathedral", mix: 0.55, room_size: 0.95, damping: 0.2, wet: 0.7, width: 1.0, pre_delay_ms: 40.0, low_cut_hz: 120.0 },
    ReverbPreset { id: "stadium", name: "Stadium", mix: 0.6, room_size: 0.9, damping: 0.5, wet: 0.65, width: 1.0, pre_delay_ms: 60.0, low_cut_hz: 200.0 },
    ReverbPreset { id: "dream", name: "Dreamy", mix: 0.7, room_size: 0.93, damping: 0.6, wet: 0.85, width: 1.0, pre_delay_ms: 30.0, low_cut_hz: 300.0 },
];

#[derive(Clone, Debug, PartialEq)]
pub struct EightDSettings {
    pub enabled: bool,
    pub rotation_speed_hz: f32,
    pub depth: f32,
}

impl Default for EightDSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            rotation_speed_hz: 0.15,
            depth: 0.85,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimiterSettings {
    pub enabled: bool,
    pub ceiling_db: f32,
}

impl Default for LimiterSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            ceiling_db: -0.3,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxSettings {
    pub reverb: ReverbSettings,
    pub eight_d: EightDSettings,
    pub limiter: LimiterSettings,
}

// ui writes here, audio callback checks version atomically and copies when changed
#[derive(Default)]
pub struct FxControl {
    version: AtomicU32,
    settings: Mutex<FxSettings>,
}

impl FxControl {
    pub fn set(&self, settings: FxSettings) {
        if let Ok(mut s) = self.settings.lock() {
            *s = settings;
            self.version.fetch_add(1, Ordering::Release);
        }
    }
}

// classic freeverb comb and allpass delay lengths at 44.1 kHz
const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;
const MAX_PRE_DELAY_MS: usize = 120;
const EIGHT_D_BLOCK: usize = 16;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0, filter_store: 0.0 }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = out * damp2 + self.filter_store * damp1;
        // tiny denormal guard prevents cpu spikes during silence
        let next = input + self.filter_store * feedback;
        self.buf[self.idx] = if next.abs() < 1e-18 { 0.0 } else { next };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filter_store = 0.0;
        self.idx = 0;
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0 }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        let next = input + buf_out * 0.5;
        self.buf[self.idx] = if next.abs() < 1e-18 { 0.0 } else { next };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }
}

struct StereoReverb {
    rate: f32,
    comb_l: Vec<Comb>,
    comb_r: Vec<Comb>,
    allpass_l: Vec<Allpass>,
    allpass_r: Vec<Allpass>,
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_idx: usize,
    hp_l: (f32, f32),
    hp_r: (f32, f32),
    smoothed_mix: f32,
    active_tail: bool,
}

impl StereoReverb {
    fn new(rate: u32) -> Self {
        let scale = rate as f32 / 44100.0;
        let comb_l = COMB_TUNING.iter().map(|&n| Comb::new((n as f32 * scale).round() as usize)).collect();
        let comb_r = COMB_TUNING.iter().map(|&n| Comb::new(((n + STEREO_SPREAD) as f32 * scale).round() as usize)).collect();
        let allpass_l = ALLPASS_TUNING.iter().map(|&n| Allpass::new((n as f32 * scale).round() as usize)).collect();
        let allpass_r = ALLPASS_TUNING.iter().map(|&n| Allpass::new(((n + STEREO_SPREAD) as f32 * scale).round() as usize)).collect();
        let pre_len = ((MAX_PRE_DELAY_MS as f32 * 0.001) * rate as f32).ceil() as usize + 2;
        Self {
            rate: rate as f32,
            comb_l,
            comb_r,
            allpass_l,
            allpass_r,
            pre_l: vec![0.0; pre_len],
            pre_r: vec![0.0; pre_len],
            pre_idx: 0,
            hp_l: (0.0, 0.0),
            hp_r: (0.0, 0.0),
            smoothed_mix: 0.0,
            active_tail: false,
        }
    }

    fn clear(&mut self) {
        for c in &mut self.comb_l { c.clear(); }
        for c in &mut self.comb_r { c.clear(); }
        for a in &mut self.allpass_l { a.clear(); }
        for a in &mut self.allpass_r { a.clear(); }
        self.pre_l.fill(0.0);
        self.pre_r.fill(0.0);
        self.hp_l = (0.0, 0.0);
        self.hp_r = (0.0, 0.0);
        self.pre_idx = 0;
        self.active_tail = false;
    }

    fn process_stereo(&mut self, samples: &mut [f32], ch: usize, s: &ReverbSettings) {
        if ch < 2 {
            return;
        }
        let target_mix = if s.enabled { s.mix.clamp(0.0, 1.0) } else { 0.0 };
        if target_mix == 0.0 && self.smoothed_mix < 1e-4 {
            if self.active_tail {
                self.clear();
            }
            return;
        }
        self.active_tail = true;

        let feedback = 0.28 + s.room_size.clamp(0.0, 1.0) * 0.70;
        let damp1 = s.damping.clamp(0.0, 1.0) * 0.45;
        let damp2 = 1.0 - damp1;
        let wet_gain = s.wet.clamp(0.0, 1.5) * 0.35;
        let dry_gain = s.dry.clamp(0.0, 1.5);
        let width = s.width.clamp(0.0, 1.0);
        let wet1 = wet_gain * (width * 0.5 + 0.5);
        let wet2 = wet_gain * ((1.0 - width) * 0.5);

        let pre_len = self.pre_l.len();
        let pre_delay_frames = ((s.pre_delay_ms.clamp(0.0, MAX_PRE_DELAY_MS as f32) * 0.001) * self.rate)
            .round()
            .clamp(0.0, (pre_len - 1) as f32) as usize;

        // 1-pole highpass coefficient to keep low-end mud out of the reverb tank
        let fc = s.low_cut_hz.clamp(20.0, 600.0);
        let rc = 1.0 / (TAU * fc);
        let dt = 1.0 / self.rate;
        let hp_a = rc / (rc + dt);

        let smooth_step = 1.0 / (self.rate * 0.015).max(1.0);

        for frame in samples.chunks_exact_mut(ch) {
            if target_mix > self.smoothed_mix {
                self.smoothed_mix = (self.smoothed_mix + smooth_step).min(target_mix);
            } else {
                self.smoothed_mix = (self.smoothed_mix - smooth_step).max(target_mix);
            }

            let in_l = frame[0];
            let in_r = frame[1];

            // highpass filter before feeding the reverb tank
            let hl = hp_a * (self.hp_l.1 + in_l - self.hp_l.0);
            self.hp_l = (in_l, hl);
            let hr = hp_a * (self.hp_r.1 + in_r - self.hp_r.0);
            self.hp_r = (in_r, hr);

            let mono_in = (hl + hr) * 0.015;
            self.pre_l[self.pre_idx] = mono_in + hl * 0.01;
            self.pre_r[self.pre_idx] = mono_in + hr * 0.01;
            let read_idx = (self.pre_idx + pre_len - pre_delay_frames) % pre_len;
            let tank_l = self.pre_l[read_idx];
            let tank_r = self.pre_r[read_idx];
            self.pre_idx += 1;
            if self.pre_idx >= pre_len {
                self.pre_idx = 0;
            }

            let mut out_l = 0.0;
            let mut out_r = 0.0;
            for c in &mut self.comb_l {
                out_l += c.process(tank_l, feedback, damp1, damp2);
            }
            for c in &mut self.comb_r {
                out_r += c.process(tank_r, feedback, damp1, damp2);
            }
            for a in &mut self.allpass_l {
                out_l = a.process(out_l);
            }
            for a in &mut self.allpass_r {
                out_r = a.process(out_r);
            }

            let rev_l = out_l * wet1 + out_r * wet2;
            let rev_r = out_r * wet1 + out_l * wet2;
            let m = self.smoothed_mix;
            frame[0] = in_l * (1.0 - m + m * dry_gain * 0.85) + rev_l * m;
            frame[1] = in_r * (1.0 - m + m * dry_gain * 0.85) + rev_r * m;
        }
    }
}

struct EightD {
    rate: f32,
    phase: f32,
    smoothed_enabled: f32,
    smoothed_depth: f32,
}

impl EightD {
    fn new(rate: u32) -> Self {
        Self { rate: rate as f32, phase: 0.0, smoothed_enabled: 0.0, smoothed_depth: 0.0 }
    }

    fn process_stereo(&mut self, samples: &mut [f32], ch: usize, s: &EightDSettings) {
        if ch < 2 {
            return;
        }
        let target_en = if s.enabled { 1.0 } else { 0.0 };
        if target_en == 0.0 && self.smoothed_enabled < 1e-4 {
            return;
        }
        let target_depth = s.depth.clamp(0.0, 1.0);
        let speed = s.rotation_speed_hz.clamp(0.05, 0.5);
        let smooth_step = 1.0 / (self.rate * 0.01).max(1.0);
        let phase_step = TAU * speed / self.rate;

        let frames = samples.len() / ch;
        let mut f = 0;
        while f < frames {
            let block = EIGHT_D_BLOCK.min(frames - f);
            let pan = self.phase.sin() * self.smoothed_depth;
            let theta = (pan + 1.0) * PI * 0.25;
            let gain_l = theta.cos();
            let gain_r = theta.sin();
            for b in 0..block {
                self.smoothed_enabled = approach(self.smoothed_enabled, target_en, smooth_step);
                self.smoothed_depth = approach(self.smoothed_depth, target_depth, smooth_step);
                let base = (f + b) * ch;
                let l = samples[base];
                let r = samples[base + 1];
                samples[base] = l + (l * gain_l - l) * self.smoothed_enabled;
                samples[base + 1] = r + (r * gain_r - r) * self.smoothed_enabled;
            }
            self.phase = (self.phase + phase_step * block as f32) % TAU;
            f += block;
        }
        LIVE_EIGHT_D_PHASE.store(self.phase.to_bits(), Ordering::Relaxed);
    }
}

struct PeakLimiter {
    attack: f32,
    release: f32,
    env: f32,
}

impl PeakLimiter {
    fn new(rate: u32) -> Self {
        let rate = rate as f32;
        Self {
            attack: (-1.0 / (0.0005 * rate).max(1.0)).exp(),
            release: (-1.0 / (0.08 * rate).max(1.0)).exp(),
            env: 1.0,
        }
    }

    fn process(&mut self, samples: &mut [f32], ch: usize, s: &LimiterSettings) {
        if !s.enabled || ch == 0 {
            self.env = 1.0;
            return;
        }
        let ceiling = 10f32.powf(s.ceiling_db.clamp(-6.0, 0.0) / 20.0);
        for frame in samples.chunks_exact_mut(ch) {
            let mut peak = 0.0f32;
            for &x in frame.iter() {
                let a = x.abs();
                if a > peak {
                    peak = a;
                }
            }
            let target_gain = if peak > ceiling && peak > 1e-6 { ceiling / peak } else { 1.0 };
            let coeff = if target_gain < self.env { self.attack } else { self.release };
            self.env = coeff * self.env + (1.0 - coeff) * target_gain;
            for x in frame.iter_mut() {
                let v = *x * self.env;
                *x = v.clamp(-ceiling, ceiling);
            }
        }
    }
}

#[inline]
fn approach(current: f32, target: f32, step: f32) -> f32 {
    if current < target {
        (current + step).min(target)
    } else if current > target {
        (current - step).max(target)
    } else {
        current
    }
}

pub struct FxChain {
    channels: usize,
    seen: u32,
    settings: FxSettings,
    reverb: StereoReverb,
    eight_d: EightD,
    limiter: PeakLimiter,
}

impl FxChain {
    pub fn new(rate: u32, channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            seen: 0,
            settings: FxSettings::default(),
            reverb: StereoReverb::new(rate),
            eight_d: EightD::new(rate),
            limiter: PeakLimiter::new(rate),
        }
    }

    pub fn process_pre_gain(&mut self, control: &FxControl, samples: &mut [f32]) {
        self.sync(control);
        self.reverb.process_stereo(samples, self.channels, &self.settings.reverb);
        self.eight_d.process_stereo(samples, self.channels, &self.settings.eight_d);
    }

    pub fn process_post_gain(&mut self, samples: &mut [f32]) {
        self.limiter.process(samples, self.channels, &self.settings.limiter);
    }

    fn sync(&mut self, control: &FxControl) {
        let v = control.version.load(Ordering::Acquire);
        if v == self.seen {
            return;
        }
        if let Ok(s) = control.settings.try_lock() {
            self.settings = s.clone();
            self.seen = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_leaves_audio_untouched() {
        let ctrl = FxControl::default();
        let mut s = FxSettings::default();
        s.limiter.enabled = false;
        ctrl.set(s);
        let mut chain = FxChain::new(48000, 2);
        let mut buf = vec![0.25f32, -0.5, 0.1, -0.2, 0.4, -0.3];
        let orig = buf.clone();
        chain.process_pre_gain(&ctrl, &mut buf);
        chain.process_post_gain(&mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn limiter_enforces_ceiling() {
        let ctrl = FxControl::default();
        let mut s = FxSettings::default();
        s.limiter = LimiterSettings { enabled: true, ceiling_db: -3.0 };
        ctrl.set(s);
        let mut chain = FxChain::new(48000, 2);
        let ceiling = 10f32.powf(-3.0 / 20.0);
        let mut buf = vec![1.5f32; 256];
        chain.process_pre_gain(&ctrl, &mut buf);
        chain.process_post_gain(&mut buf);
        assert!(buf.iter().all(|v| v.abs() <= ceiling + 1e-5));
    }

    #[test]
    fn reverb_produces_decaying_tail() {
        let ctrl = FxControl::default();
        let mut s = FxSettings::default();
        s.reverb.enabled = true;
        s.reverb.mix = 0.8;
        s.reverb.room_size = 0.7;
        ctrl.set(s);
        let mut chain = FxChain::new(48000, 2);
        let mut buf = vec![0.0f32; 48000];
        buf[0] = 1.0;
        buf[1] = 1.0;
        chain.process_pre_gain(&ctrl, &mut buf);
        let tail_energy: f32 = buf[20000..30000].iter().map(|v| v.abs()).sum();
        assert!(tail_energy > 0.01, "expected audible reverb tail, got {tail_energy}");
    }

    #[test]
    fn eight_d_modulates_stereo_balance() {
        let ctrl = FxControl::default();
        let mut s = FxSettings::default();
        s.eight_d = EightDSettings { enabled: true, rotation_speed_hz: 0.5, depth: 1.0 };
        ctrl.set(s);
        let mut chain = FxChain::new(48000, 2);
        let mut buf = vec![0.5f32; 48000]; // 0.5s = quarter rotation
        chain.process_pre_gain(&ctrl, &mut buf);
        let last_l = buf[buf.len() - 2];
        let last_r = buf[buf.len() - 1];
        assert!((last_l - last_r).abs() > 0.1, "expected L/R difference after panning");
    }
}
