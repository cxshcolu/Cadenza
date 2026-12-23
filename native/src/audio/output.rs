// the speaker, the system calls this for every few milliseconds of sound and it hands over whatever's queued in the ring

use super::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::Consumer;
use std::sync::atomic::Ordering;
use std::sync::Arc;

// how many samples a pause or resume fades over, so the sound never stops or starts with a click
const FADE_FRAMES: f32 = 480.0;

pub(crate) struct Output {
    // never read, only held, since the sound stops the moment the stream is dropped
    pub _stream: cpal::Stream,
    pub rate: u32,
    pub channels: usize,
    // which device this plays on, so a change of default output can be followed
    pub device: Option<cpal::DeviceId>,
    pub device_name: Option<String>,
}

// a speaker someone can pick, its id as text so it keeps in the settings, and its name
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputChoice {
    pub id: String,
    pub name: String,
}

// the system's current default output, to compare against the one in use
pub(crate) fn default_device() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device().and_then(|d| d.id().ok())
}

// every speaker the system has right now, slow on some linux setups so it's never asked from a frame
pub fn devices() -> Vec<OutputChoice> {
    let Ok(found) = cpal::default_host().output_devices() else { return Vec::new() };
    found
        .filter_map(|d| {
            let id = d.id().ok()?.to_string();
            let name = d.description().ok().map(|n| n.name().to_string()).unwrap_or_else(|| id.clone());
            Some(OutputChoice { id, name })
        })
        .collect()
}

// the picked speaker when it's plugged in, otherwise the system's default one
fn pick(host: &cpal::Host, preferred: Option<&str>) -> Option<cpal::Device> {
    let chosen = preferred.and_then(|p| p.parse::<cpal::DeviceId>().ok()).and_then(|id| host.device_by_id(&id));
    chosen.or_else(|| host.default_output_device())
}

// true when the picked speaker is plugged in, so a player on the default one can move back to it
pub(crate) fn has_device(id: &str) -> bool {
    id.parse::<cpal::DeviceId>().ok().is_some_and(|id| cpal::default_host().device_by_id(&id).is_some())
}

// the picked or default output device at its own rate, so the system never switches the hardware's rate under other apps
pub(crate) fn open(shared: Arc<Shared>, preferred: Option<&str>, mut make_ring: impl FnMut(u32, usize) -> Consumer<f32>) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = pick(&host, preferred).ok_or("There's no sound output on this computer.")?;
    let first = match open_on(&device, shared.clone(), &mut make_ring) {
        Ok(output) => return Ok(output),
        Err(e) => e,
    };
    // windows' follow-the-default device can refuse while a bluetooth output is still settling, and the same endpoint opened directly often works
    match default_device().and_then(|id| host.device_by_id(&id)) {
        Some(direct) => open_on(&direct, shared, &mut make_ring).map_err(|_| first),
        None => Err(first),
    }
}

// what went wrong goes in the log with the device's name, the message people see stays plain
fn refused(device: &cpal::Device, step: &str, error: impl std::fmt::Display, message: &str) -> String {
    let name = device.description().ok().map(|d| d.name().to_string()).unwrap_or_else(|| "?".into());
    crate::diag::log(&format!("sound output {name}: {step} failed: {error}"));
    message.to_string()
}

fn open_on(device: &cpal::Device, shared: Arc<Shared>, make_ring: &mut impl FnMut(u32, usize) -> Consumer<f32>) -> Result<Output, String> {
    let supported = device
        .default_output_config()
        .map_err(|e| refused(device, "config", e, "Couldn't use the sound output. Check your speakers or headphones."))?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let mut ring = make_ring(rate, channels);
    let mut level = 0.0f32;
    let mut gain = 1.0f32;
    let mut equalizer = super::eq::Equalizer::new(rate, channels);
    let mut fx_chain = super::fx::FxChain::new(rate, channels);
    let mut meter_tap = super::meter::MeterTap::new(rate, channels);
    // frames taken out of the ring since it was made, played or dropped, matching the decoder's count of frames put in
    let mut consumed: u64 = 0;
    // varispeed linear interpolator state for Slowed / Slowed + Reverb / Nightcore / custom speed
    let mut prev_frame = vec![0.0f32; channels.max(1)];
    let mut cur_frame = vec![0.0f32; channels.max(1)];
    let mut has_frames = false;
    let mut phase = 0.0f64;

    let callback_shared = shared.clone();
    let callback = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
        let shared = &callback_shared;
        shared.beats.fetch_add(1, Ordering::Relaxed);
        let ch = channels.max(1);
        if shared.flush.load(Ordering::Acquire) {
            let queued = ring.slots();
            if let Ok(chunk) = ring.read_chunk(queued) {
                chunk.commit_all();
            }
            consumed += (queued / ch) as u64;
            shared.played.store(0, Ordering::Release);
            shared.flush.store(false, Ordering::Release);
            prev_frame.fill(0.0);
            cur_frame.fill(0.0);
            has_frames = false;
            phase = 0.0;
        }
        let frames = out.len() / ch;
        let paused = shared.paused.load(Ordering::Acquire);
        // a paused speaker that has already faded out takes nothing from the ring, so the song waits where it was
        if paused && level <= 0.0 {
            shared.meter.clear();
            out.fill(0.0);
            return;
        }
        let target_gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
        let speed = f32::from_bits(shared.speed.load(Ordering::Acquire)).clamp(0.50, 1.75);
        let step_level = if paused { -1.0 / FADE_FRAMES } else { 1.0 / FADE_FRAMES };
        let step_gain = (target_gain - gain) / frames.max(1) as f32;

        let (n, taken) = if (speed - 1.0).abs() < 0.002 {
            // 1.0x fast path: zero resampling overhead
            has_frames = false;
            phase = 0.0;
            let available = (ring.slots() / ch) * ch;
            let n = available.min(out.len());
            if let Ok(chunk) = ring.read_chunk(n) {
                let (a, b) = chunk.as_slices();
                for (i, sample) in a.iter().chain(b.iter()).enumerate() {
                    if i % ch == 0 {
                        level = (level + step_level).clamp(0.0, 1.0);
                        gain += step_gain;
                    }
                    out[i] = sample * level;
                }
                chunk.commit_all();
            }
            (n, (n / ch) as u64)
        } else {
            // real-time varispeed resampling (authentic vinyl/tape pitch+speed for Slowed, Slowed + Reverb, Nightcore)
            let mut written_frames = 0usize;
            let mut src_frames = 0u64;
            let pull_one = |ring: &mut Consumer<f32>, dst: &mut [f32]| -> bool {
                if ring.slots() < ch {
                    return false;
                }
                if let Ok(chunk) = ring.read_chunk(ch) {
                    let (a, b) = chunk.as_slices();
                    for (dst_s, &src_s) in dst.iter_mut().zip(a.iter().chain(b.iter())) {
                        *dst_s = src_s;
                    }
                    chunk.commit_all();
                    true
                } else {
                    false
                }
            };
            if !has_frames {
                if pull_one(&mut ring, &mut prev_frame) {
                    src_frames += 1;
                    if pull_one(&mut ring, &mut cur_frame) {
                        src_frames += 1;
                        has_frames = true;
                        phase = 0.0;
                    } else {
                        cur_frame.copy_from_slice(&prev_frame);
                        has_frames = true;
                        phase = 0.0;
                    }
                }
            }
            if has_frames {
                while written_frames < frames {
                    while phase >= 1.0 {
                        prev_frame.copy_from_slice(&cur_frame);
                        if !pull_one(&mut ring, &mut cur_frame) {
                            break;
                        }
                        src_frames += 1;
                        phase -= 1.0;
                    }
                    if phase >= 1.0 {
                        break;
                    }
                    level = (level + step_level).clamp(0.0, 1.0);
                    gain += step_gain;
                    let frac = phase as f32;
                    let base = written_frames * ch;
                    for c in 0..ch {
                        let s = prev_frame[c] + (cur_frame[c] - prev_frame[c]) * frac;
                        out[base + c] = s * level;
                    }
                    written_frames += 1;
                    phase += speed as f64;
                }
            }
            (written_frames * ch, src_frames)
        };

        equalizer.process(&shared.eq, &mut out[..n]);
        fx_chain.process_pre_gain(&shared.fx, &mut out[..n]);
        // apply smoothed user volume gain after eq/fx so reverb tails and 8d track smoothly with volume
        let mut g = gain - step_gain * (n / ch) as f32;
        for (i, s) in out[..n].iter_mut().enumerate() {
            if i % ch == 0 {
                g += step_gain;
            }
            *s *= g;
        }
        fx_chain.process_post_gain(&mut out[..n]);
        meter_tap.push(&shared.meter, &out[..n]);
        out[n..].fill(0.0);
        gain = target_gain;
        // the next song starts somewhere in these frames, and from there on the position counts it
        let switch_at = shared.switch_at.load(Ordering::Acquire);
        if switch_at != u64::MAX && consumed + taken >= switch_at {
            shared.switch_at.store(u64::MAX, Ordering::Release);
            shared.base_ms.store(0, Ordering::Release);
            shared.played.store(consumed + taken - switch_at, Ordering::Release);
            shared.switched.store(true, Ordering::Release);
        } else {
            shared.played.fetch_add(taken, Ordering::AcqRel);
        }
        consumed += taken;
        if n < out.len() && shared.decoded_all.load(Ordering::Acquire) && ring.is_empty() {
            shared.ended.store(true, Ordering::Release);
        }
    };
    // a device unplugged or switched off ends the stream, and the player rebuilds it on the next frame
    let lost = shared.clone();
    let errors = move |e: cpal::Error| {
        crate::diag::log(&format!("sound output stream error: {e}"));
        lost.lost.store(true, Ordering::Release);
    };
    let stream = device
        .build_output_stream::<f32, _, _>(supported.config(), callback, errors, None)
        .map_err(|e| refused(device, "open", e, "Couldn't open the sound output. Check your speakers or headphones."))?;
    stream.play().map_err(|e| refused(device, "start", e, "Couldn't start the sound output. Check your speakers or headphones."))?;
    let device_name = device.description().ok().map(|d| d.name().to_string());
    Ok(Output { _stream: stream, rate, channels, device: device.id().ok(), device_name })
}
