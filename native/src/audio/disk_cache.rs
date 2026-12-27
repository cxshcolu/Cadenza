// Persistent on-device LRU audio cache so replayed tracks play straight from disk with zero YouTube requests.

use crate::backend::{Playable, StreamMeta};
use crate::audio::stream::StreamBuffer;
use cadenza_core::youtube::models::SongItem;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[cfg(any(target_os = "android", target_os = "ios"))]
const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024; // 512 MB on mobile
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const MAX_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GB on desktop

#[cfg(any(target_os = "android", target_os = "ios"))]
const TRIM_TARGET_BYTES: u64 = 420 * 1024 * 1024; // trim down to ~420 MB on mobile
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const TRIM_TARGET_BYTES: u64 = 1800 * 1024 * 1024; // trim down to ~1.8 GB on desktop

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
    pub song: Option<SongItem>,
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
            "song": self.song.as_ref().and_then(|s| serde_json::to_value(s).ok()),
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
            song: v.get("song").and_then(|s| serde_json::from_value(s.clone()).ok()),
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

/// Returns the on-disk cached audio path if the song is already cached.
pub fn existing_audio_path(song_id: &str) -> Option<PathBuf> {
    let ap = audio_path(song_id);
    if fs::metadata(&ap).map(|m| m.len() >= 4096).unwrap_or(false) {
        Some(ap)
    } else {
        None
    }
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
    // Touch both the audio file and metadata file so LRU eviction keeps recently played songs warm
    let now = SystemTime::now();
    let _ = fs::OpenOptions::new().write(true).open(&ap).and_then(|f| f.set_modified(now));
    let _ = fs::OpenOptions::new().write(true).open(&mp).and_then(|f| f.set_modified(now));
    let buffer = StreamBuffer::from_file(ap)?;
    Some(Playable {
        buffer,
        duration: meta.duration,
        loudness_db: meta.loudness_db,
        meta: StreamMeta {
            provider: if meta.codec.to_uppercase().contains("FLAC") {
                "Lossless · FLAC (Cached)".into()
            } else {
                "YouTube Music · Cached".into()
            },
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

// Permanent offline downloads (never evicted by LRU cache trimming, works identically on Desktop & Mobile)

pub fn downloads_dir() -> PathBuf {
    cadenza_core::profiles::base_dir().join("downloads")
}

fn dl_audio_path(song_id: &str) -> PathBuf {
    downloads_dir().join(format!("{}.audio", safe_id(song_id)))
}

fn dl_meta_path(song_id: &str) -> PathBuf {
    downloads_dir().join(format!("{}.meta.json", safe_id(song_id)))
}

pub fn is_downloaded(song_id: &str) -> bool {
    if song_id.trim().is_empty() {
        return false;
    }
    fs::metadata(dl_audio_path(song_id)).is_ok_and(|m| m.len() >= 4096) && dl_meta_path(song_id).exists()
}

pub fn get_download(song_id: &str) -> Option<Playable> {
    let ap = dl_audio_path(song_id);
    let mp = dl_meta_path(song_id);
    let raw_meta = fs::read_to_string(&mp).ok()?;
    let val: Value = serde_json::from_str(&raw_meta).ok()?;
    let meta = CachedMeta::from_json(&val)?;
    let file_len = fs::metadata(&ap).ok()?.len();
    if file_len < 4096 || (meta.file_size > 0 && file_len != meta.file_size) {
        let _ = fs::remove_file(&ap);
        let _ = fs::remove_file(&mp);
        return None;
    }
    let buffer = StreamBuffer::from_file(ap)?;
    Some(Playable {
        buffer,
        duration: meta.duration,
        loudness_db: meta.loudness_db,
        meta: StreamMeta {
            provider: "Downloaded · Offline".into(),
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

/// Promotes an already-cached song from `audio_cache` into permanent `downloads/` in milliseconds.
pub fn promote_from_cache(song_id: &str, song: Option<&SongItem>) -> bool {
    let src_a = audio_path(song_id);
    let src_m = meta_path(song_id);
    if !src_a.exists() || !src_m.exists() {
        return false;
    }
    let dir = downloads_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let dst_a = dl_audio_path(song_id);
    let dst_m = dl_meta_path(song_id);
    if fs::copy(&src_a, &dst_a).is_err() {
        return false;
    }
    // Save full SongItem metadata alongside the audio so the Downloads playlist works 100% offline
    if let Ok(raw) = fs::read_to_string(&src_m) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(mut meta) = CachedMeta::from_json(&val) {
                if let Some(s) = song {
                    meta.song = Some(s.clone());
                }
                if let Ok(json) = serde_json::to_string(&meta.to_json()) {
                    return fs::write(&dst_m, json).is_ok();
                }
            }
        }
    }
    fs::copy(&src_m, &dst_m).is_ok()
}

/// Returns the set of all downloaded song IDs (used to show downloaded badges without touching disk per frame).
pub fn downloaded_ids() -> HashSet<String> {
    let mut ids = HashSet::new();
    let dir = downloads_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return ids };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some(stem) = name.strip_suffix(".meta.json") else { continue };
        let ap = dir.join(format!("{stem}.audio"));
        if fs::metadata(&ap).is_ok_and(|m| m.len() >= 4096) {
            if let Some(id) = fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .and_then(|v| CachedMeta::from_json(&v))
                .and_then(|m| m.song.map(|s| s.id))
            {
                ids.insert(id);
            } else {
                ids.insert(stem.to_string());
            }
        }
    }
    ids
}

/// Lists all permanently downloaded songs newest-first for the offline Downloads playlist.
pub fn list_downloaded_songs() -> Vec<SongItem> {
    let dir = downloads_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return Vec::new() };
    let mut found: Vec<(SystemTime, SongItem)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some(stem) = name.strip_suffix(".meta.json") else { continue };
        let ap = dir.join(format!("{stem}.audio"));
        if !fs::metadata(&ap).is_ok_and(|m| m.len() >= 4096) {
            continue;
        }
        let mtime = entry.metadata().ok().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
        let Ok(raw) = fs::read_to_string(&path) else { continue };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else { continue };
        let Some(meta) = CachedMeta::from_json(&val) else { continue };
        let song = meta.song.unwrap_or_else(|| SongItem {
            id: stem.to_string(),
            title: stem.to_string(),
            artists: Vec::new(),
            album: None,
            duration: meta.duration.map(|d| d.round() as i64),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        });
        found.push((mtime, song));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, s)| s).collect()
}

pub fn save_download(song_id: &str, bytes: &[u8], meta: &CachedMeta) -> bool {
    if bytes.len() < 4096 {
        return false;
    }
    let dir = downloads_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let ap = dl_audio_path(song_id);
    let tmp = dir.join(format!("{}.audio.tmp", safe_id(song_id)));
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, &ap).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    let mut stored = meta.clone();
    stored.file_size = bytes.len() as u64;
    if let Ok(json) = serde_json::to_string(&stored.to_json()) {
        let _ = fs::write(dl_meta_path(song_id), json);
    }
    true
}

pub fn remove_download(song_id: &str) -> bool {
    let a = fs::remove_file(dl_audio_path(song_id)).is_ok();
    let m = fs::remove_file(dl_meta_path(song_id)).is_ok();
    a || m
}

pub fn downloads_bytes() -> u64 {
    let dir = downloads_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}
