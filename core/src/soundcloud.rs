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
    pub is_hls: bool,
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

/// Finds a matching full-length progressive MP3 or HLS stream on SoundCloud for `song`.
/// Automatically retries with title-only + relaxed fuzzy matching for meme/indie/UGC tracks.
pub async fn find_fallback_stream(http: &Client, song: &SongItem) -> Option<SoundCloudStream> {
    let raw_title = song.title.trim();
    if raw_title.is_empty() {
        return None;
    }
    let clean_title = strip_noise_tags(raw_title);
    let clean_artist = clean_artist_name(&song.artist_names());

    let mut queries: Vec<(String, bool)> = Vec::new();
    let mut push_query = |q: String, relaxed: bool| {
        let trimmed = q.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if !queries.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(&trimmed)) {
            queries.push((trimmed, relaxed));
        }
    };

    if !clean_artist.is_empty() {
        let t = if clean_title.is_empty() { raw_title } else { &clean_title };
        push_query(format!("{clean_artist} {t}"), false);
    }
    if !clean_title.is_empty() {
        push_query(clean_title.clone(), true);
    }
    push_query(raw_title.to_string(), true);

    for (query, relaxed) in queries {
        if let Some(stream) = search_and_resolve(http, &query, song, relaxed).await {
            return Some(stream);
        }
    }
    None
}

async fn search_and_resolve(
    http: &Client,
    query: &str,
    song: &SongItem,
    relaxed: bool,
) -> Option<SoundCloudStream> {
    for attempt in 0..2 {
        let cid = ensure_client_id(http, attempt > 0).await?;
        let encoded_q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        let search_url = format!(
            "https://api-v2.soundcloud.com/search/tracks?q={encoded_q}&client_id={cid}&limit=15&offset=0"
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
        let best = pick_best_candidate(collection, song, relaxed)?;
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
            codec: best.codec,
            is_hls: best.is_hls,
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
    codec: String,
    is_hls: bool,
    duration_secs: Option<f64>,
    title: String,
    artist: String,
}

fn pick_best_candidate(items: &[Value], song: &SongItem, relaxed: bool) -> Option<Candidate> {
    let want_title_raw = normalize(&song.title);
    let want_title_clean = normalize(&strip_noise_tags(&song.title));
    let want_title = if want_title_clean.is_empty() {
        want_title_raw.clone()
    } else {
        want_title_clean
    };
    let want_artist = normalize(&clean_artist_name(&song.artist_names()));
    let want_dur = song.duration.filter(|&d| d > 0).map(|d| d as f64);
    let min_score = if relaxed { 30 } else { 40 };

    let mut best: Option<Candidate> = None;

    for item in items {
        let Some(transcodings) = item.pointer("/media/transcodings").and_then(Value::as_array) else {
            continue;
        };
        // Prefer full-length progressive MP3; fall back to full-length HLS (MP4/AAC, MP3, or any non-snipped HLS)
        let chosen = transcodings
            .iter()
            .find(|t| {
                let proto = t.pointer("/format/protocol").and_then(Value::as_str).unwrap_or("");
                let snipped = t.get("snipped").and_then(Value::as_bool).unwrap_or(false);
                proto == "progressive" && !snipped
            })
            .or_else(|| {
                transcodings.iter().find(|t| {
                    let proto = t.pointer("/format/protocol").and_then(Value::as_str).unwrap_or("");
                    let mime = t.pointer("/format/mime_type").and_then(Value::as_str).unwrap_or("");
                    let snipped = t.get("snipped").and_then(Value::as_bool).unwrap_or(false);
                    proto == "hls" && !snipped && (mime.contains("mp4") || mime.contains("mpeg"))
                })
            })
            .or_else(|| {
                transcodings.iter().find(|t| {
                    let proto = t.pointer("/format/protocol").and_then(Value::as_str).unwrap_or("");
                    let snipped = t.get("snipped").and_then(Value::as_bool).unwrap_or(false);
                    proto == "hls" && !snipped
                })
            });
        let Some(tr) = chosen else { continue };
        let Some(t_url) = tr.get("url").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let tr_proto = tr.pointer("/format/protocol").and_then(Value::as_str).unwrap_or("");
        let tr_mime = tr.pointer("/format/mime_type").and_then(Value::as_str).unwrap_or("");
        let is_hls = tr_proto == "hls";
        let codec = if tr_mime.contains("mp4") || tr_mime.contains("mp4a") {
            "AAC".to_string()
        } else if tr_mime.contains("opus") || tr_mime.contains("ogg") {
            "Opus".to_string()
        } else {
            "MP3".to_string()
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
            // Reject wild duration mismatches (e.g. sped-up or slowed edits)
            if wd >= 60.0 && (cd - wd).abs() > 22.0 {
                continue;
            }
        }
        // Hard-reject sped-up, slowed, nightcore, remix, cover, karaoke, 8D uploads unless explicitly requested
        if has_unwanted_variant(&song.title, &cand_title) {
            continue;
        }

        let ct = normalize(&cand_title);
        let ca = normalize(&cand_artist);
        let combined = format!("{ca} {ct}");

        let mut score = 0i32;
        if ct == want_title || ct == want_title_raw {
            score += 90;
        } else if ct.contains(&want_title)
            || (want_title.len() >= 4 && want_title.contains(&ct))
            || (!want_title_raw.is_empty() && ct.contains(&want_title_raw))
        {
            score += 60;
        } else {
            // Word-overlap recall for loose meme/UGC title matching
            let words: Vec<&str> = want_title.split_whitespace().filter(|w| w.len() >= 2).collect();
            if words.is_empty() {
                continue;
            }
            let hits = words.iter().filter(|w| ct.contains(**w) || combined.contains(**w)).count();
            if hits * 4 >= words.len() * 3 {
                score += 50;
            } else if hits * 2 >= words.len() {
                score += 35;
            } else {
                continue;
            }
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
            if ct.contains(bad) && !want_title_raw.contains(bad) {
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

        if score < min_score {
            continue;
        }
        if best.as_ref().is_none_or(|b| score > b.score) {
            best = Some(Candidate {
                score,
                transcode_url: t_url.to_string(),
                codec,
                is_hls,
                duration_secs: dur_secs,
                title: cand_title,
                artist: cand_artist,
            });
        }
    }

    best
}

fn strip_noise_tags(raw: &str) -> String {
    let re = Regex::new(
        r"(?i)\s*[\(\[](?:official\s*(?:music\s*)?(?:video|audio|visualizer|lyric\s*video)?|lyrics?|audio|hd|hq|4k|meme|full\s*version|explicit|clean)[^\)\]]*[\)\]]",
    );
    let stripped = match re {
        Ok(r) => r.replace_all(raw, " ").into_owned(),
        Err(_) => raw.to_string(),
    };
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_artist_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    if let Some(idx) = lower.rfind(" - topic") {
        return trimmed[..idx].trim().to_string();
    }
    if lower.ends_with("vevo") && trimmed.len() > 4 {
        return trimmed[..trimmed.len() - 4].trim().to_string();
    }
    trimmed.to_string()
}

fn has_unwanted_variant(want_title: &str, cand_title: &str) -> bool {
    let w = want_title.to_lowercase();
    let c = cand_title.to_lowercase();
    const TAGS: &[&str] = &[
        "sped up", "speed up", "speedup", "nightcore", "slowed", "reverb",
        "8d", "pitched", "tiktok", "remix", "mashup", "cover", "karaoke",
        "instrumental", "chipmunk", "bass boosted", "lo-fi", "lofi",
    ];
    TAGS.iter().any(|tag| c.contains(tag) && !w.contains(tag))
}

fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        // Drop apostrophes/smart quotes so "It's" -> "its" matches "Its"
        if ch == '\'' || ch == '’' || ch == '`' {
            continue;
        }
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
