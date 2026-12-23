// Pure-Rust SoundCloud public v2 fallback resolver.
// When YouTube is temporarily unavailable or rate-limiting an IP, resolves a matching progressive MP3
// stream from SoundCloud so Cadenza keeps playing with full native EQ, Reverb, Speed & Visualizer.

use crate::youtube::models::SongItem;
use regex::Regex;
use reqwest::Client;
use serde_json::Value;
use std::sync::OnceLock;
use tokio::sync::RwLock;

const SC_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

#[derive(Clone, Debug)]
pub struct SoundCloudStream {
    pub url: String,
    pub codec: String,
    pub duration_secs: Option<f64>,
    pub title: String,
    pub artist: String,
}

static CLIENT_ID: OnceLock<RwLock<Option<String>>> = OnceLock::new();

fn client_id_slot() -> &'static RwLock<Option<String>> {
    CLIENT_ID.get_or_init(|| RwLock::new(None))
}

async fn ensure_client_id(http: &Client, force_refresh: bool) -> Option<String> {
    if !force_refresh {
        if let Some(existing) = client_id_slot().read().await.clone() {
            return Some(existing);
        }
    }
    let html = http
        .get("https://soundcloud.com")
        .header("User-Agent", SC_UA)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;

    let script_re = Regex::new(r#"https://a-v2\.sndcdn\.com/assets/[0-9]+-[a-zA-Z0-9]+\.js"#).ok()?;
    let cid_re = Regex::new(r#"client_id\s*[:=]\s*["']?([a-zA-Z0-9]{20,40})["']?"#).ok()?;

    let mut scripts: Vec<&str> = script_re.find_iter(&html).map(|m| m.as_str()).collect();
    scripts.reverse(); // client_id lives near the end of SoundCloud's bundle list

    for url in scripts.into_iter().take(6) {
        let Ok(resp) = http
            .get(url)
            .header("User-Agent", SC_UA)
            .timeout(std::time::Duration::from_secs(8))
            .send()
            .await
        else {
            continue;
        };
        let Ok(js) = resp.text().await else { continue };
        if let Some(cap) = cid_re.captures(&js).and_then(|c| c.get(1)) {
            let cid = cap.as_str().to_string();
            *client_id_slot().write().await = Some(cid.clone());
            return Some(cid);
        }
    }
    None
}

/// Finds a matching full-length progressive MP3 stream on SoundCloud for `song`.
pub async fn find_fallback_stream(http: &Client, song: &SongItem) -> Option<SoundCloudStream> {
    let title = song.title.trim();
    let artist = song.artist_names();
    if title.is_empty() {
        return None;
    }
    let query = if artist.trim().is_empty() {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };

    for attempt in 0..2 {
        let cid = ensure_client_id(http, attempt > 0).await?;
        let encoded_q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        let search_url = format!(
            "https://api-v2.soundcloud.com/search/tracks?q={encoded_q}&client_id={cid}&limit=10&offset=0"
        );
        let resp = match http
            .get(&search_url)
            .header("User-Agent", SC_UA)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => return None,
        };
        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            continue; // refresh client_id once
        }
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let collection = body.get("collection")?.as_array()?;
        let best = pick_best_candidate(collection, song)?;
        let transcode_url = best.transcode_url;
        let sep = if transcode_url.contains('?') { '&' } else { '?' };
        let resolve_url = format!("{transcode_url}{sep}client_id={cid}");
        let resolved: Value = http
            .get(&resolve_url)
            .header("User-Agent", SC_UA)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        let stream_url = resolved.get("url").and_then(Value::as_str)?.to_string();
        if stream_url.is_empty() {
            return None;
        }
        return Some(SoundCloudStream {
            url: stream_url,
            codec: "MP3".to_string(),
            duration_secs: best.duration_secs,
            title: best.title,
            artist: best.artist,
        });
    }
    None
}

struct Candidate {
    score: i32,
    transcode_url: String,
    duration_secs: Option<f64>,
    title: String,
    artist: String,
}

fn pick_best_candidate(items: &[Value], song: &SongItem) -> Option<Candidate> {
    let want_title = normalize(&song.title);
    let want_artist = normalize(&song.artist_names());
    let want_dur = song.duration.filter(|&d| d > 0).map(|d| d as f64);

    let mut best: Option<Candidate> = None;

    for item in items {
        let Some(transcodings) = item.pointer("/media/transcodings").and_then(Value::as_array) else {
            continue;
        };
        // Prefer full-length progressive MP3 (direct HTTP range-streamable by symphonia)
        let progressive = transcodings.iter().find(|t| {
            let proto = t.pointer("/format/protocol").and_then(Value::as_str).unwrap_or("");
            let snipped = t.get("snipped").and_then(Value::as_bool).unwrap_or(false);
            proto == "progressive" && !snipped
        });
        let Some(tr) = progressive else { continue };
        let Some(t_url) = tr.get("url").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };

        let cand_title = item.get("title").and_then(Value::as_str).unwrap_or("").to_string();
        let cand_artist = item
            .pointer("/user/username")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let dur_ms = item
            .get("full_duration")
            .or_else(|| item.get("duration"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let dur_secs = (dur_ms > 0).then_some(dur_ms as f64 / 1000.0);

        // Skip 30-second Go+ previews when the real track is longer
        if let (Some(wd), Some(cd)) = (want_dur, dur_secs) {
            if wd >= 60.0 && cd <= 35.0 {
                continue;
            }
        }

        let ct = normalize(&cand_title);
        let ca = normalize(&cand_artist);
        let combined = format!("{ca} {ct}");

        let mut score = 0i32;
        if ct == want_title {
            score += 90;
        } else if ct.contains(&want_title) || (want_title.len() >= 5 && want_title.contains(&ct)) {
            score += 55;
        } else {
            // Require at least half the title words to match
            let words: Vec<&str> = want_title.split_whitespace().filter(|w| w.len() >= 2).collect();
            let hits = words.iter().filter(|w| combined.contains(**w)).count();
            if words.is_empty() || hits * 2 < words.len() {
                continue;
            }
            score += 25;
        }

        if !want_artist.is_empty() {
            let primary_artist = want_artist.split_whitespace().next().unwrap_or("");
            if ca.contains(&want_artist) || want_artist.contains(&ca) || combined.contains(&want_artist) {
                score += 45;
            } else if primary_artist.len() >= 3 && combined.contains(primary_artist) {
                score += 25;
            }
        }

        // Penalize remixes/slowed/nightcore/covers unless the requested title asked for them
        for bad in ["remix", "slowed", "reverb", "nightcore", "sped up", "instrumental", "karaoke", "cover", "live"] {
            if ct.contains(bad) && !want_title.contains(bad) {
                score -= 35;
            }
        }

        if let (Some(wd), Some(cd)) = (want_dur, dur_secs) {
            let diff = (wd - cd).abs();
            if diff <= 8.0 {
                score += 25;
            } else if diff <= 20.0 {
                score += 10;
            } else if diff > 60.0 {
                score -= 25;
            }
        }

        if score < 40 {
            continue;
        }
        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(Candidate {
                score,
                transcode_url: t_url.to_string(),
                duration_secs: dur_secs,
                title: cand_title,
                artist: cand_artist,
            });
        }
    }

    best
}

fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}
