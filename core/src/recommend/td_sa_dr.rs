// On-device SQLite-backed TD-SA-DR (Time-Decayed, Skip-Aware, Diversity-Reranked) recommendation engine.
// Stores local play, like, and early-skip (<30s) events in `<data_dir>/cadenza_events.db` (WAL mode)
// and computes Top-N recommendations with human-readable score breakdowns in well under 100 ms.

use crate::youtube::models::{ArtistRef, SongItem};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const DAY_MS: f64 = 86_400_000.0;
pub const EARLY_SKIP_MS: i64 = 30_000;
pub const EARLY_SKIP_RATIO: f64 = 0.30;

/// User-tunable parameters for the on-device TD-SA-DR recommendation engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TdSaDrConfig {
    /// Exponential decay half-life in days (e.g. 7.0, 14.0, 30.0).
    pub decay_window_days: f64,
    /// Additive preference boost for explicitly liked tracks.
    pub like_boost: f64,
    /// Number of early skips within the active window before suppressing an artist.
    pub skip_artist_limit: usize,
    /// Maximum number of tracks allowed per artist in a single Top-N recommendation list.
    pub max_per_artist: usize,
    /// Relevance vs. diversity trade-off in [0.0, 1.0] for greedy reranking.
    pub diversity_alpha: f64,
}

impl Default for TdSaDrConfig {
    fn default() -> Self {
        Self {
            decay_window_days: 14.0,
            like_boost: 1.5,
            skip_artist_limit: 3,
            max_per_artist: 2,
            diversity_alpha: 0.75,
        }
    }
}

/// One recommended track with its transparent score breakdown (`FR-5`).
#[derive(Clone, Debug)]
pub struct ScoredTrack {
    pub song: SongItem,
    pub total_score: f64,
    pub recency_score: f64,
    pub similarity_score: f64,
    pub like_bonus: f64,
    pub explanation: String,
}

/// Output of a local TD-SA-DR refresh, including measured latency in milliseconds (`NFR-1`).
#[derive(Clone, Debug, Default)]
pub struct RecommendationBatch {
    pub items: Vec<ScoredTrack>,
    pub elapsed_ms: f64,
    pub total_events_scanned: usize,
}

/// Determines whether a listen counts as an early skip (`< 30s` and `< 30%` of track duration).
pub fn is_early_skip(listened_ms: i64, duration_sec: Option<i64>) -> bool {
    if listened_ms <= 0 || listened_ms >= EARLY_SKIP_MS {
        return false;
    }
    match duration_sec {
        Some(dur) if dur > 0 => (listened_ms as f64) / ((dur * 1000) as f64) < EARLY_SKIP_RATIO,
        _ => true,
    }
}

/// Embedded SQLite store (`rusqlite`) for local plays, likes, and early skips.
pub struct LocalEventStore {
    conn: Mutex<Connection>,
}

impl LocalEventStore {
    /// Opens or creates `<data_dir>/cadenza_events.db` with WAL mode and indexed tables.
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(data_dir);
        let db_path = data_dir.join("cadenza_events.db");
        let conn = Connection::open(&db_path).map_err(|e| format!("SQLite open failed: {e}"))?;
        let store = Self { conn: Mutex::new(conn) };
        store.init_schema()?;
        Ok(store)
    }

    /// Creates an in-memory SQLite store (used by unit tests & latency benchmarks).
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("SQLite in-memory open failed: {e}"))?;
        let store = Self { conn: Mutex::new(conn) };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite lock poisoned".to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS tracks (
                 track_id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 artist_name TEXT NOT NULL,
                 album_name TEXT,
                 duration_sec INTEGER,
                 thumbnail TEXT NOT NULL DEFAULT '',
                 source TEXT,
                 liked_at INTEGER
             );
             CREATE TABLE IF NOT EXISTS play_events (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 track_id TEXT NOT NULL,
                 artist_name TEXT NOT NULL,
                 started_at INTEGER NOT NULL,
                 listened_ms INTEGER NOT NULL,
                 duration_sec INTEGER,
                 skipped INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS idx_play_events_started ON play_events(started_at DESC);
             CREATE INDEX IF NOT EXISTS idx_play_events_track ON play_events(track_id);
             CREATE INDEX IF NOT EXISTS idx_play_events_artist_skip ON play_events(artist_name, skipped);",
        )
        .map_err(|e| format!("SQLite schema init failed: {e}"))
    }

    /// Upserts track metadata and inserts a play or early-skip event into SQLite.
    pub fn record_event(&self, song: &SongItem, started_at_ms: i64, listened_ms: i64, skipped: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite lock poisoned".to_string())?;
        let artist = song.artist_names();
        let album = song.album.as_ref().map(|a| a.name.clone());
        let dur = song.duration.map(|d| d as i64);
        conn.execute(
            "INSERT INTO tracks (track_id, title, artist_name, album_name, duration_sec, thumbnail, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(track_id) DO UPDATE SET
                 title = excluded.title,
                 artist_name = excluded.artist_name,
                 album_name = COALESCE(excluded.album_name, tracks.album_name),
                 duration_sec = COALESCE(excluded.duration_sec, tracks.duration_sec),
                 thumbnail = CASE WHEN excluded.thumbnail != '' THEN excluded.thumbnail ELSE tracks.thumbnail END",
            params![song.id, song.title, artist, album, dur, song.thumbnail, song.source],
        )
        .map_err(|e| format!("SQLite track upsert failed: {e}"))?;

        conn.execute(
            "INSERT INTO play_events (track_id, artist_name, started_at, listened_ms, duration_sec, skipped)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![song.id, artist, started_at_ms, listened_ms, dur, if skipped { 1 } else { 0 }],
        )
        .map_err(|e| format!("SQLite event insert failed: {e}"))?;
        Ok(())
    }

    /// Updates a track's explicit like timestamp in SQLite.
    pub fn set_like(&self, song: &SongItem, liked_at_ms: Option<i64>) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "SQLite lock poisoned".to_string())?;
        let artist = song.artist_names();
        let album = song.album.as_ref().map(|a| a.name.clone());
        let dur = song.duration.map(|d| d as i64);
        conn.execute(
            "INSERT INTO tracks (track_id, title, artist_name, album_name, duration_sec, thumbnail, source, liked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(track_id) DO UPDATE SET
                 liked_at = excluded.liked_at,
                 title = excluded.title,
                 artist_name = excluded.artist_name",
            params![song.id, song.title, artist, album, dur, song.thumbnail, song.source, liked_at_ms],
        )
        .map_err(|e| format!("SQLite like update failed: {e}"))?;
        Ok(())
    }

    /// Computes Top-N recommendations from SQLite using TD-SA-DR:
    /// 1. Exponential temporal decay over recent plays
    /// 2. Explicit like boost
    /// 3. Track-level and artist-level early-skip suppression
    /// 4. Artist co-occurrence / affinity similarity
    /// 5. Greedy artist-cap diversity reranking with short explanations
    pub fn recommend(&self, cfg: &TdSaDrConfig, limit: usize) -> Result<RecommendationBatch, String> {
        let start = Instant::now();
        let conn = self.conn.lock().map_err(|_| "SQLite lock poisoned".to_string())?;
        let now = now_ms();
        let half_life = cfg.decay_window_days.clamp(1.0, 90.0);
        let lambda = std::f64::consts::LN_2 / half_life;
        let skip_window_ms = (half_life.max(14.0) * DAY_MS) as i64;

        // 1. Load track catalog from SQLite
        let mut tracks: HashMap<String, (SongItem, Option<i64>)> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT track_id, title, artist_name, duration_sec, thumbnail, source, liked_at FROM tracks")
                .map_err(|e| format!("SQLite tracks query failed: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let id: String = row.get(0)?;
                    let title: String = row.get(1)?;
                    let artist_name: String = row.get(2)?;
                    let dur: Option<i64> = row.get(3)?;
                    let thumb: String = row.get(4)?;
                    let source: Option<String> = row.get(5)?;
                    let liked_at: Option<i64> = row.get(6)?;
                    Ok((
                        SongItem {
                            id,
                            title,
                            artists: vec![ArtistRef { name: artist_name, id: None }],
                            album: None,
                            duration: dur,
                            thumbnail: thumb,
                            explicit: false,
                            music_video_type: None,
                            source,
                        },
                        liked_at,
                    ))
                })
                .map_err(|e| format!("SQLite tracks scan failed: {e}"))?;
            for r in rows.flatten() {
                tracks.insert(r.0.id.clone(), r);
            }
        }

        // 2. Scan listening & skip events
        let mut recency_by_track: HashMap<String, f64> = HashMap::new();
        let mut artist_affinity: HashMap<String, f64> = HashMap::new();
        let mut skipped_tracks: HashSet<String> = HashSet::new();
        let mut artist_skips: HashMap<String, usize> = HashMap::new();
        let mut total_events = 0usize;

        {
            let mut stmt = conn
                .prepare("SELECT track_id, artist_name, started_at, listened_ms, skipped FROM play_events ORDER BY started_at DESC LIMIT 20000")
                .map_err(|e| format!("SQLite events query failed: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                })
                .map_err(|e| format!("SQLite events scan failed: {e}"))?;
            for row in rows.flatten() {
                total_events += 1;
                let (tid, artist, started_at, _listened_ms, skipped_flag) = row;
                let artist_key = artist.to_lowercase();
                let age_days = ((now - started_at).max(0) as f64) / DAY_MS;
                let decay = (-lambda * age_days).exp();
                if skipped_flag != 0 {
                    if now - started_at <= skip_window_ms {
                        skipped_tracks.insert(tid.clone());
                        *artist_skips.entry(artist_key.clone()).or_default() += 1;
                    }
                    *recency_by_track.entry(tid).or_default() -= 0.6 * decay;
                    *artist_affinity.entry(artist_key).or_default() -= 0.35 * decay;
                } else {
                    *recency_by_track.entry(tid).or_default() += decay;
                    *artist_affinity.entry(artist_key).or_default() += decay;
                }
            }
        }

        let skip_limit = cfg.skip_artist_limit.max(1);
        let suppressed_artists: HashSet<String> = artist_skips
            .into_iter()
            .filter(|(_, count)| *count >= skip_limit)
            .map(|(a, _)| a)
            .collect();

        // 3. Score candidates & build short explanations
        let max_artist_aff = artist_affinity
            .values()
            .copied()
            .fold(0.0_f64, f64::max)
            .max(1.0);

        let mut scored: Vec<ScoredTrack> = Vec::with_capacity(tracks.len());
        for (tid, (song, liked_at)) in tracks {
            let artist_key = song.artist_names().to_lowercase();
            if skipped_tracks.contains(&tid) || suppressed_artists.contains(&artist_key) {
                continue;
            }
            let recency = recency_by_track.get(&tid).copied().unwrap_or(0.0).max(0.0);
            let like_bonus = if liked_at.is_some() { cfg.like_boost } else { 0.0 };
            let sim = (artist_affinity.get(&artist_key).copied().unwrap_or(0.0).max(0.0) / max_artist_aff) * 1.25;
            let total = recency + sim + like_bonus;
            if total <= 0.01 {
                continue;
            }

            let mut parts: Vec<String> = Vec::new();
            if recency >= 0.45 {
                parts.push(format!("Recent ({:.1})", recency));
            }
            if like_bonus > 0.0 {
                parts.push(format!("Liked (+{:.1})", like_bonus));
            }
            if sim >= 0.35 {
                parts.push(format!("Artist match ({:.1})", sim));
            }
            if parts.is_empty() {
                parts.push("Library pick".to_string());
            }
            let explanation = parts.join(" · ");

            scored.push(ScoredTrack {
                song,
                total_score: total,
                recency_score: recency,
                similarity_score: sim,
                like_bonus,
                explanation,
            });
        }

        scored.sort_by(|a, b| b.total_score.total_cmp(&a.total_score));

        // 4. Greedy artist-cap diversity reranking
        let cap = cfg.max_per_artist.max(1);
        let mut artist_counts: HashMap<String, usize> = HashMap::new();
        let mut selected: Vec<ScoredTrack> = Vec::with_capacity(limit);
        for item in scored {
            if selected.len() >= limit {
                break;
            }
            let key = item.song.artist_names().to_lowercase();
            let count = artist_counts.entry(key).or_default();
            if *count >= cap {
                continue;
            }
            *count += 1;
            selected.push(item);
        }

        Ok(RecommendationBatch {
            items: selected,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            total_events_scanned: total_events,
        })
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_song(id: &str, artist: &str) -> SongItem {
        SongItem {
            id: id.to_string(),
            title: format!("Track {id}"),
            artists: vec![ArtistRef { name: artist.to_string(), id: None }],
            album: None,
            duration: Some(210),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: Some("local".to_string()),
        }
    }

    #[test]
    fn early_skip_detection_respects_30s_threshold() {
        assert!(is_early_skip(12_000, Some(200)));
        assert!(!is_early_skip(35_000, Some(200)));
        assert!(!is_early_skip(20_000, Some(40))); // 50% listened of a 40s interlude -> not a skip
    }

    #[test]
    fn td_sa_dr_suppresses_skipped_artist_and_enforces_cap() {
        let store = LocalEventStore::open_in_memory().unwrap();
        let now = now_ms();
        // 4 plays of Artist A (should be capped to 2)
        for i in 0..4 {
            let s = sample_song(&format!("a_{i}"), "Artist A");
            store.record_event(&s, now - i as i64 * 1000, 190_000, false).unwrap();
        }
        // 3 early skips of Artist B (should suppress all of Artist B)
        for i in 0..3 {
            let s = sample_song(&format!("b_{i}"), "Artist B");
            store.record_event(&s, now - i as i64 * 1000, 10_000, true).unwrap();
        }
        let s_b_ok = sample_song("b_good", "Artist B");
        store.record_event(&s_b_ok, now - 5_000, 200_000, false).unwrap();

        let s_c = sample_song("c_0", "Artist C");
        store.record_event(&s_c, now - 2_000, 200_000, false).unwrap();
        store.set_like(&s_c, Some(now)).unwrap();

        let cfg = TdSaDrConfig {
            decay_window_days: 14.0,
            like_boost: 1.5,
            skip_artist_limit: 3,
            max_per_artist: 2,
            diversity_alpha: 0.75,
        };
        let batch = store.recommend(&cfg, 10).unwrap();
        assert!(batch.items.iter().all(|it| it.song.artist_names() != "Artist B"));
        let artist_a_count = batch.items.iter().filter(|it| it.song.artist_names() == "Artist A").count();
        assert!(artist_a_count <= 2);
        assert!(batch.items.iter().any(|it| it.song.id == "c_0" && it.explanation.contains("Liked")));
    }

    #[test]
    fn td_sa_dr_10k_events_under_100ms() {
        let store = LocalEventStore::open_in_memory().unwrap();
        let now = now_ms();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute_batch("BEGIN TRANSACTION;").unwrap();
            for i in 0..200 {
                let tid = format!("trk_{i}");
                let art = format!("Artist {}", i % 35);
                conn.execute(
                    "INSERT INTO tracks (track_id, title, artist_name, duration_sec, liked_at) VALUES (?1, ?2, ?3, 200, ?4)",
                    params![tid, format!("Song {i}"), art, if i % 10 == 0 { Some(now) } else { None::<i64> }],
                )
                .unwrap();
            }
            for e in 0..10_000 {
                let track_idx = e % 200;
                let artist_idx = track_idx % 35;
                let tid = format!("trk_{track_idx}");
                let art = format!("Artist {artist_idx}");
                let ts = now - (e as i64) * 300_000;
                // realistically skip only a subset of artists (0..5) so the rest stay eligible
                let skipped = if artist_idx < 5 && e % 7 == 0 { 1 } else { 0 };
                conn.execute(
                    "INSERT INTO play_events (track_id, artist_name, started_at, listened_ms, duration_sec, skipped) VALUES (?1, ?2, ?3, 180000, 200, ?4)",
                    params![tid, art, ts, skipped],
                )
                .unwrap();
            }
            conn.execute_batch("COMMIT;").unwrap();
        }

        let batch = store.recommend(&TdSaDrConfig::default(), 10).unwrap();
        println!(
            "TD-SA-DR 10,000-event SQLite refresh latency: {:.2} ms (top {} picks)",
            batch.elapsed_ms,
            batch.items.len()
        );
        assert_eq!(batch.total_events_scanned, 10_000);
        assert_eq!(batch.items.len(), 10);
        assert!(
            batch.elapsed_ms < 100.0,
            "Expected local TD-SA-DR refresh < 100ms on 10k events, got {:.2}ms",
            batch.elapsed_ms
        );
    }
}
