// Persistent on-device LRU disk cache for fetched lyrics and translations (Desktop & Mobile).

use cadenza_core::lyrics::models::Lyrics;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[cfg(any(target_os = "android", target_os = "ios"))]
const MAX_CACHE_BYTES: u64 = 32 * 1024 * 1024; // 32 MB on mobile (~2,000+ songs)
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024; // 64 MB on desktop (~4,000+ songs)

#[cfg(any(target_os = "android", target_os = "ios"))]
const TRIM_TARGET_BYTES: u64 = 24 * 1024 * 1024;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const TRIM_TARGET_BYTES: u64 = 50 * 1024 * 1024;

pub fn cache_dir() -> PathBuf {
    cadenza_core::profiles::base_dir().join("lyrics_cache")
}

fn safe_part(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn lyrics_path(song_id: &str) -> PathBuf {
    cache_dir().join(format!("{}.lyrics.json", safe_part(song_id)))
}

fn translation_path(song_id: &str, target_lang: &str, provider: &str) -> PathBuf {
    cache_dir().join(format!(
        "{}.tr.{}.{}.json",
        safe_part(song_id),
        safe_part(target_lang),
        safe_part(provider)
    ))
}

/// Loads cached lyrics for `song_id` straight from disk and refreshes its LRU timestamp.
pub fn get(song_id: &str) -> Option<Lyrics> {
    if song_id.trim().is_empty() {
        return None;
    }
    let path = lyrics_path(song_id);
    let raw = fs::read(&path).ok()?;
    let parsed: Lyrics = match serde_json::from_slice(&raw) {
        Ok(l) => l,
        Err(_) => {
            let _ = fs::remove_file(&path);
            return None;
        }
    };
    if parsed.lines.is_empty() {
        let _ = fs::remove_file(&path);
        return None;
    }
    // Touch mtime so recently played songs stay warm in LRU
    let _ = fs::OpenOptions::new().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
    Some(parsed)
}

/// Persists fetched lyrics atomically to disk and trims oldest entries if over budget.
pub fn put(song_id: &str, lyrics: &Lyrics) {
    if song_id.trim().is_empty() || lyrics.lines.is_empty() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(lyrics) else {
        return;
    };
    let dir = cache_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let dest = lyrics_path(song_id);
    let tmp = dir.join(format!("{}.lyrics.tmp", safe_part(song_id)));
    if fs::write(&tmp, &bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, &dest).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    trim_if_needed();
}

/// Loads cached translated lyric lines from disk if available.
pub fn get_translation(song_id: &str, target_lang: &str, provider: &str) -> Option<Vec<String>> {
    if song_id.trim().is_empty() {
        return None;
    }
    let path = translation_path(song_id, target_lang, provider);
    let raw = fs::read(&path).ok()?;
    let lines: Vec<String> = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => {
            let _ = fs::remove_file(&path);
            return None;
        }
    };
    let _ = fs::OpenOptions::new().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
    Some(lines)
}

/// Persists translated lyric lines atomically to disk.
pub fn put_translation(song_id: &str, target_lang: &str, provider: &str, lines: &[String]) {
    if song_id.trim().is_empty() || lines.is_empty() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(lines) else {
        return;
    };
    let dir = cache_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let dest = translation_path(song_id, target_lang, provider);
    let tmp = dir.join(format!(
        "{}.tr.{}.{}.tmp",
        safe_part(song_id),
        safe_part(target_lang),
        safe_part(provider)
    ));
    if fs::write(&tmp, &bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, &dest).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    trim_if_needed();
}

/// Removes cached lyrics and any cached translations for `song_id`.
pub fn invalidate(song_id: &str) {
    if song_id.trim().is_empty() {
        return;
    }
    let _ = fs::remove_file(lyrics_path(song_id));
    let prefix = format!("{}.tr.", safe_part(song_id));
    if let Ok(entries) = fs::read_dir(cache_dir()) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with(&prefix) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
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
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn trim_if_needed() {
    let dir = cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else { return };
    let mut items: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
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
        total = total.saturating_sub(len);
    }
}
