use std::time::Instant;

#[cfg(target_os = "linux")]
mod dbus;
#[cfg(target_os = "linux")]
pub use dbus::MprisService;
#[cfg(target_os = "macos")]
mod apple_events;
#[cfg(target_os = "macos")]
pub use apple_events::MprisService;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MprisPlayback {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MprisLoop {
    #[default]
    None,
    Track,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MprisTrack {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub art_url: String,
    pub duration_secs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MprisSnapshot {
    pub playback: MprisPlayback,
    pub clock_running: bool,
    pub track: Option<MprisTrack>,
    pub position_secs: f64,
    pub measured_at: Instant,
    pub seek_seq: u64,
    pub loop_mode: MprisLoop,
    pub shuffle: bool,
    pub volume: f64,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_seek: bool,
    pub can_control: bool,
}

impl Default for MprisSnapshot {
    fn default() -> Self {
        Self {
            playback: MprisPlayback::Stopped,
            clock_running: false,
            track: None,
            position_secs: 0.0,
            measured_at: Instant::now(),
            seek_seq: 0,
            loop_mode: MprisLoop::None,
            shuffle: false,
            volume: 1.0,
            can_next: false,
            can_prev: false,
            can_play: false,
            can_pause: false,
            can_seek: false,
            can_control: false,
        }
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum MprisCommand {
    #[cfg(target_os = "linux")]
    Raise,
    #[cfg(target_os = "linux")]
    Quit,
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekOffset(f64),
    SeekTo(f64),
    SetLoop(MprisLoop),
    SetShuffle(bool),
    SetVolume(f64),
}

pub fn estimated_position_secs(snapshot: &MprisSnapshot, now: Instant) -> f64 {
    let extra = if snapshot.clock_running {
        now.saturating_duration_since(snapshot.measured_at)
            .as_secs_f64()
    } else {
        0.0
    };
    (snapshot.position_secs + extra).max(0.0)
}
