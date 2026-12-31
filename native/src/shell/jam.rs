//! Listen Together (Jam Mode) state and helpers for Cadenza Desktop.
//!
//! Reuses Supabase `user_live_session` with `userid = "JAM-<6-CHAR-CODE>"` via
//! `cadenza_core::supabase::{jam_upsert_room, jam_fetch_room}`, requiring zero
//! SQL migrations.

use cadenza_core::supabase::LiveSession;
use cadenza_core::youtube::models::SongItem;
use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

const ROOM_CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Drift tolerance (in milliseconds) before a Jam guest seeks to match the host.
pub const JAM_DRIFT_TOLERANCE_MS: i64 = 1_200;

/// Polling / broadcast cadence (in milliseconds) for Jam Mode.
pub const JAM_SYNC_INTERVAL_MS: u64 = 2_000;

/// Whether this Desktop instance is hosting or listening to a Jam room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JamRole {
    Host,
    Guest,
}

/// High-level UI connection state for Jam Mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum JamStatus {
    #[default]
    Idle,
    Hosting,
    Joined,
    Error(String),
}

/// Snapshot of what the Jam sync engine wants the local Desktop player to apply.
#[derive(Clone, Debug, Default)]
pub struct JamSyncAction {
    pub play_song: Option<SongItem>,
    pub queue: Vec<SongItem>,
    pub queue_index: usize,
    pub set_playing: Option<bool>,
    pub seek_ms: Option<i64>,
}

/// Self-contained Jam Mode state ready for Desktop Shell UI & backend wiring.
#[derive(Clone, Debug, Default)]
pub struct JamState {
    pub room_code: Option<String>,
    pub role: Option<JamRole>,
    pub host_name: String,
    pub synced_song: Option<SongItem>,
    pub is_playing: bool,
    pub position_ms: i64,
    pub last_sync_ms: i64,
    pub last_pushed_song_id: String,
    pub last_pushed_playing: bool,
    pub last_pushed_pos_ms: i64,
    pub pending_seek_ms: Option<i64>,
    pub pending_playing: Option<bool>,
    pub listener_count: usize,
    pub guest_heartbeats: HashMap<String, i64>,
    pub last_hello_at: f32,
    pub join_input: String,
    pub status: JamStatus,
}

impl JamState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.room_code.as_deref().is_some_and(|c| !c.is_empty())
    }

    pub fn is_host(&self) -> bool {
        self.is_active() && self.role == Some(JamRole::Host)
    }

    pub fn is_guest(&self) -> bool {
        self.is_active() && self.role == Some(JamRole::Guest)
    }

    /// Returns the Supabase `userid` key (`"JAM-<6-CHAR-CODE>"`) for the active room.
    pub fn full_room_id(&self) -> Option<String> {
        self.room_code
            .as_deref()
            .filter(|c| !c.is_empty())
            .map(|c| format!("JAM-{c}"))
    }

    /// Starts hosting a new Jam room and returns the generated 6-character code.
    pub fn start_hosting(&mut self, host_name: impl Into<String>) -> String {
        let code = generate_room_code();
        self.room_code = Some(code.clone());
        self.role = Some(JamRole::Host);
        self.host_name = host_name.into();
        self.status = JamStatus::Hosting;
        self.listener_count = 1;
        self.guest_heartbeats.clear();
        self.pending_seek_ms = None;
        self.pending_playing = None;
        self.last_sync_ms = now_unix_ms();
        code
    }

    /// Transitions into guest mode for a normalized 6-character room code.
    pub fn start_joining(&mut self, raw_code: &str) -> Result<String, String> {
        let code = normalize_room_code(raw_code);
        if code.len() < 4 {
            let err = "Enter a valid 6-character Jam code.".to_string();
            self.status = JamStatus::Error(err.clone());
            return Err(err);
        }
        self.room_code = Some(code.clone());
        self.role = Some(JamRole::Guest);
        self.status = JamStatus::Joined;
        self.listener_count = 2;
        self.guest_heartbeats.clear();
        self.pending_seek_ms = None;
        self.pending_playing = None;
        self.last_hello_at = -100.0;
        self.last_sync_ms = now_unix_ms();
        Ok(code)
    }

    /// Leaves or ends the current Jam room and resets state.
    pub fn leave(&mut self) {
        self.room_code = None;
        self.role = None;
        self.host_name.clear();
        self.synced_song = None;
        self.is_playing = false;
        self.position_ms = 0;
        self.last_sync_ms = 0;
        self.last_pushed_song_id.clear();
        self.last_pushed_playing = false;
        self.last_pushed_pos_ms = 0;
        self.pending_seek_ms = None;
        self.pending_playing = None;
        self.listener_count = 0;
        self.guest_heartbeats.clear();
        self.last_hello_at = -100.0;
        self.status = JamStatus::Idle;
    }

    /// Records a guest presence heartbeat on the host and returns the updated live listener count.
    pub fn record_guest_hello(&mut self, device_id: &str) -> usize {
        if !device_id.is_empty() {
            self.guest_heartbeats.insert(device_id.to_string(), now_unix_ms());
        }
        self.prune_silent_guests()
    }

    /// Removes a guest who explicitly left and returns the updated live listener count.
    pub fn record_guest_bye(&mut self, device_id: &str) -> usize {
        if !device_id.is_empty() {
            self.guest_heartbeats.remove(device_id);
        }
        self.prune_silent_guests()
    }

    /// Drops guests silent for >25s and updates `self.listener_count` (host + active guests).
    pub fn prune_silent_guests(&mut self) -> usize {
        let cutoff = now_unix_ms() - 25_000;
        self.guest_heartbeats.retain(|_, ts| *ts >= cutoff);
        self.listener_count = 1 + self.guest_heartbeats.len();
        self.listener_count
    }

    /// Builds a `LiveSession` payload for the host to upsert via `supabase::jam_upsert_room`.
    pub fn build_host_session(
        &self,
        device_id: &str,
        current_song: Option<SongItem>,
        queue: &[SongItem],
        queue_index: usize,
        position_ms: i64,
        is_playing: bool,
        volume: f32,
        now_ms: i64,
    ) -> LiveSession {
        let capped_queue: Vec<SongItem> = queue.iter().take(20).cloned().collect();
        let safe_index = if capped_queue.is_empty() {
            0
        } else {
            queue_index.min(capped_queue.len() - 1) as i64
        };
        LiveSession {
            active_device_id: device_id.to_string(),
            active_device_name: if self.host_name.trim().is_empty() {
                "Cadenza Desktop".to_string()
            } else {
                self.host_name.clone()
            },
            active_platform: "desktop".to_string(),
            song_json: current_song,
            queue_json: capped_queue,
            queue_index: safe_index,
            position_ms: position_ms.max(0),
            is_playing,
            volume: volume.clamp(0.0, 1.0),
            updated_at: if now_ms > 0 { now_ms } else { now_unix_ms() },
            command_seq: 0,
            pending_command: None,
        }
    }

    /// Applies a polled `LiveSession` snapshot for a guest and returns any local playback changes needed.
    pub fn compute_guest_sync(
        &mut self,
        remote: &LiveSession,
        local_song_id: Option<&str>,
        local_is_playing: bool,
        local_position_ms: i64,
        now_ms: i64,
    ) -> JamSyncAction {
        let target_pos_ms = estimated_live_position_ms(remote, now_ms);
        self.host_name = remote.active_device_name.clone();
        self.synced_song = remote.song_json.clone();
        self.is_playing = remote.is_playing;
        self.position_ms = target_pos_ms;
        self.last_sync_ms = now_ms;
        self.status = JamStatus::Joined;

        let mut action = JamSyncAction::default();
        let Some(remote_song) = remote.song_json.clone() else {
            return action;
        };

        let same_song = local_song_id.is_some_and(|id| id == remote_song.id);
        if !same_song {
            let queue = if remote.queue_json.is_empty() {
                vec![remote_song.clone()]
            } else {
                remote.queue_json.clone()
            };
            let idx = queue
                .iter()
                .position(|s| s.id == remote_song.id)
                .unwrap_or(0);
            action.play_song = Some(remote_song);
            action.queue = queue;
            action.queue_index = idx;
            action.set_playing = Some(remote.is_playing);
            if target_pos_ms > 1_200 {
                action.seek_ms = Some(target_pos_ms);
            }
            return action;
        }

        if remote.is_playing != local_is_playing {
            action.set_playing = Some(remote.is_playing);
        }
        if should_seek_drift(local_position_ms, target_pos_ms) {
            action.seek_ms = Some(target_pos_ms);
        }
        action
    }
}

/// Generates a random 6-character uppercase alphanumeric Jam room code (e.g. `K7P9Q2`).
pub fn generate_room_code() -> String {
    let mut seed = now_unix_ms() as u64;
    let mut code = String::with_capacity(6);
    for i in 0..6u64 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(seed);
        hasher.write_u64(i.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let h = hasher.finish();
        seed = seed.wrapping_add(h).rotate_left(13);
        let idx = (h as usize) % ROOM_CODE_ALPHABET.len();
        code.push(ROOM_CODE_ALPHABET[idx] as char);
    }
    code
}

/// Normalizes user input (accepting `"k7p9q2"`, `"JAM-K7P9Q2"`, or an invite URL with `?jam=...`) into a clean 6-char code.
pub fn normalize_room_code(raw: &str) -> String {
    let trimmed = raw.trim();
    let extracted = if let Some(idx) = trimmed.to_ascii_lowercase().find("jam=") {
        let after = &trimmed[idx + 4..];
        after.split('&').next().unwrap_or(after)
    } else {
        trimmed
    };
    let upper = extracted.trim().to_ascii_uppercase();
    let stripped = upper.strip_prefix("JAM-").unwrap_or(&upper);
    stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(6)
        .collect()
}

/// Estimates the host's live playback timestamp in milliseconds, clamping for clock skew.
pub fn estimated_live_position_ms(session: &LiveSession, now_ms: i64) -> i64 {
    if !session.is_playing {
        return session.position_ms.max(0);
    }
    let elapsed = now_ms - session.updated_at;
    if !(0..=15_000).contains(&elapsed) {
        return session.position_ms.max(0);
    }
    (session.position_ms + elapsed).max(0)
}

/// Returns `true` when guest playback has drifted beyond `JAM_DRIFT_TOLERANCE_MS` (3.5s).
pub fn should_seek_drift(local_position_ms: i64, remote_position_ms: i64) -> bool {
    (remote_position_ms - local_position_ms).abs() > JAM_DRIFT_TOLERANCE_MS
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_six_char_alphanumeric_code() {
        let code = generate_room_code();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    }

    #[test]
    fn normalizes_prefixed_and_lowercase_codes() {
        assert_eq!(normalize_room_code(" jam-k7p9q2 "), "K7P9Q2");
        assert_eq!(normalize_room_code("a1b2c3"), "A1B2C3");
    }

    #[test]
    fn detects_drift_above_threshold() {
        assert!(!should_seek_drift(10_000, 11_000));
        assert!(should_seek_drift(10_000, 11_800));
    }
}
