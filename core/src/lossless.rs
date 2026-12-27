use crate::youtube::models::SongItem;
use reqwest::Client;
use serde_json::{json, Value};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_SERVER: &str = "https://conductor.monochrome.st";
pub const CHALLENGE_URL: &str = "https://monochrome.st/challenge";
pub const SESSION_URL: &str = "https://conductor.monochrome.st/session";
const UA: &str = "Cadenza/1.1 (+https://github.com/cxshcolu/Cadenza)";

#[derive(Clone, Debug)]
pub struct LosslessSession {
    pub value: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug)]
pub struct LosslessStream {
    pub url: String,
    pub mime: String,
    pub codec: String,
    pub sample_rate: i64,
    pub bits_per_sample: u8,
    pub hi_res: bool,
    pub duration_secs: Option<f64>,
}

#[derive(Clone, Debug)]
pub enum LosslessOutcome {
    Found(LosslessStream),
    NeedsVerification,
    Unavailable,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn with_session(url: &str, session: Option<&str>) -> String {
    match session.filter(|s| !s.trim().is_empty()) {
        Some(s) => {
            let sep = if url.contains('?') { '&' } else { '?' };
            format!("{url}{sep}s={}", enc(s.trim()))
        }
        None => url.to_string(),
    }
}

fn clean_title(raw: &str, studio_only: bool) -> String {
    let mut s = raw.to_string();
    for tag in [
        "(Official Video)", "(Official Audio)", "(Official Music Video)",
        "[Official Video]", "[Official Audio]", "(Lyrics)", "(Lyric Video)",
        "(HD)", "(4K)", "(Visualizer)", "(Explicit)", "(Clean)",
    ] {
        s = s.replace(tag, "");
    }
    if studio_only {
        for tag in ["(Live)", "[Live]", "(Acoustic)", "(Remix)", "[Remix]"] {
            s = s.replace(tag, "");
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_artist(raw: &str) -> String {
    raw.split([',', '&', '•'])
        .next()
        .unwrap_or(raw)
        .replace(" - Topic", "")
        .trim()
        .to_string()
}

pub async fn exchange_turnstile_token(http: &Client, token: &str) -> Result<LosslessSession, String> {
    let resp = http
        .post(SESSION_URL)
        .header("User-Agent", UA)
        .header("Accept", "application/json")
        .json(&json!({ "token": token.trim() }))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Verification rejected ({})", resp.status().as_u16()));
    }
    let root = resp.json::<Value>().await.map_err(|_| "Invalid session response".to_string())?;
    let value = root.get("session").and_then(Value::as_str).unwrap_or_default().to_string();
    let now = now_unix();
    let expires_at = root
        .get("expires")
        .and_then(Value::as_i64)
        .filter(|&e| !value.is_empty() && e > now)
        .unwrap_or(now + 40 * 60);
    Ok(LosslessSession { value, expires_at })
}

pub async fn resolve_flac(
    http: &Client,
    song: &SongItem,
    session: Option<&str>,
    timeout_secs: u64,
    studio_only: bool,
) -> LosslessOutcome {
    let title = clean_title(&song.title, studio_only);
    let artist = clean_artist(&song.artist_names());
    if title.is_empty() {
        return LosslessOutcome::Unavailable;
    }
    let query = format!("{artist} {title}").trim().to_string();
    let per_req = Duration::from_millis((timeout_secs.clamp(4, 15) * 1000 / 2).max(2000));

    let search_url = with_session(
        &format!("{DEFAULT_SERVER}/catalog/search/tracks?q={}&limit=8", enc(&query)),
        session,
    );
    let Ok(resp) = http
        .get(&search_url)
        .header("User-Agent", UA)
        .header("Accept", "application/json")
        .timeout(per_req)
        .send()
        .await
    else {
        return LosslessOutcome::Unavailable;
    };
    if resp.status().as_u16() == 401 {
        return LosslessOutcome::NeedsVerification;
    }
    if !resp.status().is_success() {
        return LosslessOutcome::Unavailable;
    }
    let Ok(json) = resp.json::<Value>().await else {
        return LosslessOutcome::Unavailable;
    };
    let Some(items) = json.get("tracks").and_then(Value::as_array) else {
        return LosslessOutcome::Unavailable;
    };
    let Some((track_id, matched_dur)) = pick_best_track(items, &title, &artist, song.duration, studio_only) else {
        return LosslessOutcome::Unavailable;
    };

    let mut failed_rid: Option<String> = None;
    for _ in 0..3 {
        let mut play_q = "q=lossless".to_string();
        if let Some(ref rid) = failed_rid {
            play_q.push_str("&failed=");
            play_q.push_str(&enc(rid));
        }
        let play_url = with_session(&format!("{DEFAULT_SERVER}/v2/play/{}?{play_q}", enc(&track_id)), session);
        let Ok(p_resp) = http
            .get(&play_url)
            .header("User-Agent", UA)
            .header("Accept", "application/json")
            .timeout(per_req)
            .send()
            .await
        else {
            return LosslessOutcome::Unavailable;
        };
        if p_resp.status().as_u16() == 401 {
            return LosslessOutcome::NeedsVerification;
        }
        if !p_resp.status().is_success() {
            return LosslessOutcome::Unavailable;
        }
        let Ok(p_json) = p_resp.json::<Value>().await else {
            return LosslessOutcome::Unavailable;
        };
        let Some(raw_url) = p_json.get("url").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            return LosslessOutcome::Unavailable;
        };
        let audio_url = if raw_url.starts_with("http") {
            raw_url.to_string()
        } else {
            format!("{DEFAULT_SERVER}/{}", raw_url.trim_start_matches('/'))
        };
        let rid = p_json.get("rid").and_then(Value::as_str).map(String::from);

        let t0 = Instant::now();
        let head = probe_flac_head(http, &audio_url).await;
        let elapsed_ms = t0.elapsed().as_millis() as u64;

        if let Some((bits, rate)) = head {
            if let Some(rid) = rid {
                spawn_report(http.clone(), rid, true, elapsed_ms, true);
            }
            let hi_res = bits > 16 || rate > 48_000;
            return LosslessOutcome::Found(LosslessStream {
                url: audio_url,
                mime: "audio/flac".to_string(),
                codec: if hi_res { "HI-RES FLAC".to_string() } else { "FLAC".to_string() },
                sample_rate: rate as i64,
                bits_per_sample: bits,
                hi_res,
                duration_secs: matched_dur,
            });
        }
        if let Some(rid) = rid {
            spawn_report(http.clone(), rid.clone(), false, elapsed_ms, false);
            failed_rid = Some(rid);
        } else {
            break;
        }
    }
    LosslessOutcome::Unavailable
}

fn spawn_report(http: Client, rid: String, ok: bool, ms: u64, lossless: bool) {
    tokio::spawn(async move {
        let url = format!("{DEFAULT_SERVER}/v2/report/{}", enc(&rid));
        let body = json!({ "ok": ok, "ms": ms, "lossless": lossless }).to_string();
        let _ = http
            .post(url)
            .header("User-Agent", UA)
            .header("Content-Type", "text/plain")
            .body(body)
            .timeout(Duration::from_secs(4))
            .send()
            .await;
    });
}

fn pick_best_track(
    items: &[Value],
    title: &str,
    artist: &str,
    dur_secs: Option<i64>,
    studio_only: bool,
) -> Option<(String, Option<f64>)> {
    let tl = title.to_lowercase();
    let al = artist.to_lowercase();
    let mut best: Option<(i32, String, Option<f64>)> = None;
    for item in items.iter().take(10) {
        if item.get("playable").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let id = item
            .get("trackId")
            .or_else(|| item.get("id"))
            .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string())))?;
        let it_title = item.get("title").and_then(Value::as_str).unwrap_or_default().to_lowercase();
        if studio_only && (it_title.contains("live") || it_title.contains("remix") || it_title.contains("karaoke")) {
            continue;
        }
        let it_artist = item
            .get("artistNames")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .filter(|s| !s.is_empty())
            .or_else(|| {
                item.get("artists")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| a.get("displayName").or_else(|| a.get("name")).and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
            })
            .unwrap_or_default()
            .to_lowercase();
        let raw_dur = item.get("duration").and_then(Value::as_i64);
        let item_dur_s = raw_dur.map(|d| if d > 10_000 { d as f64 / 1000.0 } else { d as f64 });

        let mut score = 0i32;
        if it_title == tl {
            score += 60;
        } else if it_title.contains(&tl) || tl.contains(&it_title) {
            score += 35;
        }
        if !al.is_empty() && (it_artist.contains(&al) || al.contains(&it_artist)) {
            score += 40;
        }
        if let (Some(want), Some(got)) = (dur_secs, item_dur_s) {
            let diff = (want as f64 - got).abs();
            if diff <= 5.0 {
                score += 20;
            } else if diff > 20.0 {
                score -= 35;
            }
        }
        if score >= 55 && best.as_ref().is_none_or(|(b, _, _)| score > *b) {
            best = Some((score, id, item_dur_s));
        }
    }
    best.map(|(_, id, dur)| (id, dur))
}

async fn probe_flac_head(http: &Client, url: &str) -> Option<(u8, u32)> {
    let resp = http
        .get(url)
        .header("User-Agent", UA)
        .header("Range", "bytes=0-41")
        .timeout(Duration::from_millis(3000))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    parse_flac_streaminfo(&bytes)
}

fn parse_flac_streaminfo(bytes: &[u8]) -> Option<(u8, u32)> {
    if bytes.len() < 4 || &bytes[0..4] != b"fLaC" {
        return None;
    }
    if bytes.len() < 26 {
        return Some((16, 44_100));
    }
    let b = &bytes[8..26];
    let sample_rate = ((b[10] as u32) << 12) | ((b[11] as u32) << 4) | ((b[12] as u32) >> 4);
    let bits = (((b[12] & 0x01) << 4) | (b[13] >> 4)) + 1;
    if (8_000..=768_000).contains(&sample_rate) && (8..=32).contains(&bits) {
        Some((bits, sample_rate))
    } else {
        Some((16, 44_100))
    }
}
