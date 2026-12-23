// Persistent on-device LRU audio cache so replayed tracks play straight from disk with zero YouTube requests.

use crate::backend::{Playable, StreamMeta};
use crate::audio::stream::StreamBuffer;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

const MAX_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GB
const TRIM_TARGET_BYTES: u64 = 1800 * 1024 * 1024; // trim down to ~1.8 GB
const MAX_TRACK_BYTES: usize = 64 * 1024 * 1024; // skip caching > 64 MB tracks (e.g. multi-hour mixes)

#[derive(Clone, Debug)]
pub struct CachedMeta {
    pub codec: String,
    pub mime: Option<String>,
    pub sample_rate: Option<i64>,
    pub bitrate: Option<i64>,
    pub loudness_db: Option<f64>,
    pub duration: Option<f64>,
    pub file_size: u64,
}

impl CachedMeta {
    fn to_json(&self) -> Value {
        json!({
            "codec": self.codec,
            "mime": self.mime,
            "sample_rate": self.sample_rate,
            "bitrate": self.bitrate,
            "loudness_db": self.loudness_db,
            "duration": self.duration,
            "file_size": self.file_size,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            codec: v.get("codec")?.as_str()?.to_string(),
            mime: v.get("mime").and_then(Value::as_str).map(String::from),
            sample_rate: v.get("sample_rate").and_then(Value::as_i64),
            bitrate: v.get("bitrate").and_then(Value::as_i64),
            loudness_db: v.get("loudness_db").and_then(Value::as_f64),
            duration: v.get("duration").and_then(Value::as_f64),
            file_size: v.get("file_size").and_then(Value::as_u64).unwrap_or(0),
        })
    }
}

pub fn cache_dir() -> PathBuf {
    cadenza_core::profiles::base_dir().join("audio_cache")
}

fn safe_id(song_id: &str) -> String {
    song_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn audio_path(song_id: &str) -> PathBuf {
    cache_dir().join(format!("{}.audio", safe_id(song_id)))
}

fn meta_path(song_id: &str) -> PathBuf {
    cache_dir().join(format!("{}.meta.json", safe_id(song_id)))
}

/// Checks if a track is already cached on disk and opens it straight from disk.
pub fn get(song_id: &str) -> Option<Playable> {
    let ap = audio_path(song_id);
    let mp = meta_path(song_id);
    let raw_meta = fs::read_to_string(&mp).ok()?;
    let val: Value = serde_json::from_str(&raw_meta).ok()?;
    let meta = CachedMeta::from_json(&val)?;
    let file_len = fs::metadata(&ap).ok()?.len();
    if file_len < 4096 || (meta.file_size > 0 && file_len != meta.file_size) {
        let _ = fs::remove_file(&ap);
        let _ = fs::remove_file(&mp);
        return None;
    }
    // Touch metadata file so LRU keeps recently played songs warm
    let _ = fs::OpenOptions::new().write(true).open(&mp).and_then(|f| f.set_modified(SystemTime::now()));
    let buffer = StreamBuffer::from_file(ap)?;
    Some(Playable {
        buffer,
        duration: meta.duration,
        loudness_db: meta.loudness_db,
        meta: StreamMeta {
            provider: "YouTube Music · Cached".into(),
            codec: meta.codec,
            mime: meta.mime,
            sample_rate: meta.sample_rate,
            bitrate: meta.bitrate,
            loudness_db: meta.loudness_db,
            file_size: Some(file_len),
            media_id: song_id.to_string(),
            device: None,
        },
    })
}

/// Persists a completed audio download atomically to disk and enforces the 2 GB LRU cap.
pub fn put(song_id: &str, bytes: &[u8], meta: &CachedMeta) {
    if bytes.len() < 4096 || bytes.len() > MAX_TRACK_BYTES {
        return;
    }
    let dir = cache_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ap = audio_path(song_id);
    let tmp = dir.join(format!("{}.audio.tmp", safe_id(song_id)));
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, &ap).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    let mut stored = meta.clone();
    stored.file_size = bytes.len() as u64;
    if let Ok(json) = serde_json::to_string(&stored.to_json()) {
        let _ = fs::write(meta_path(song_id), json);
    }
    trim_if_needed();
}

pub fn invalidate(song_id: &str) {
    let _ = fs::remove_file(audio_path(song_id));
    let _ = fs::remove_file(meta_path(song_id));
}

pub fn clear() {
    let dir = cache_dir();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn total_bytes() -> u64 {
    let dir = cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

fn trim_if_needed() {
    let dir = cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return };
    let mut items: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("audio") {
            continue;
        }
        if let Ok(m) = entry.metadata() {
            let len = m.len();
            total += len;
            let mtime = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            items.push((path, len, mtime));
        }
    }
    if total <= MAX_CACHE_BYTES {
        return;
    }
    items.sort_by_key(|(_, _, t)| *t);
    for (path, len, _) in items {
        if total <= TRIM_TARGET_BYTES {
            break;
        }
        let _ = fs::remove_file(&path);
        let mp = path.with_extension("meta.json");
        let _ = fs::remove_file(mp);
        total = total.saturating_sub(len);
    }
}
