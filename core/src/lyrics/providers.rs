use crate::lyrics::models::{LyricsQuery, Script};
use crate::lyrics::ttml::TTMLParser;
use crate::youtube::json::Json;
use base64::Engine;
use regex::Regex;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

pub const USER_AGENT: &str = "Cadenza (+https://github.com/CoLuMOR-DEV/Cadenza)";

pub struct LyricsHTTP {
    pub client: Client,
    deezer_token: RwLock<Option<(String, i64)>>,
}

impl LyricsHTTP {
    pub fn new() -> Arc<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent(USER_AGENT)
            .pool_max_idle_per_host(4)
            .build()
            .expect("Failed to build LyricsHTTP client");
        Self::with_client(client)
    }

    pub fn with_client(client: Client) -> Arc<Self> {
        Arc::new(Self {
            client,
            deezer_token: RwLock::new(None),
        })
    }

    pub fn encode_unreserved(text: &str) -> String {
        let mut out = String::new();
        for b in text.as_bytes() {
            let c = *b as char;
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~') {
                out.push(c);
            } else {
                out.push_str(&format!("%{:02X}", b));
            }
        }
        out
    }

    pub async fn get_json(
        &self,
        base: &str,
        query: &[(&str, Option<&str>)],
        headers: &[(&str, &str)],
        timeout_secs: u64,
    ) -> Result<Json, String> {
        let mut pairs: Vec<(&str, &str)> = query
            .iter()
            .filter_map(|(k, v)| v.map(|val| (*k, val)))
            .collect();
        pairs.sort_by_key(|(k, _)| *k);

        let url = if pairs.is_empty() {
            base.to_string()
        } else {
            let qs: String = pairs
                .into_iter()
                .map(|(k, v)| format!("{}={}", Self::encode_unreserved(k), Self::encode_unreserved(v)))
                .collect::<Vec<_>>()
                .join("&");
            if base.contains('?') {
                format!("{}&{}", base, qs)
            } else {
                format!("{}?{}", base, qs)
            }
        };

        let mut req = self
            .client
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/json, text/plain, */*")
            .timeout(Duration::from_secs(timeout_secs));
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        Json::from_slice(&bytes)
    }

    pub async fn post_json(
        &self,
        url: &str,
        body: &Value,
        headers: &[(&str, &str)],
    ) -> Result<Json, String> {
        let mut req = self
            .client
            .post(url)
            .header("User-Agent", USER_AGENT)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/plain, */*")
            .timeout(Duration::from_secs(10));
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.json(body).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        Json::from_slice(&bytes)
    }

    pub async fn deezer_jwt(&self) -> Result<String, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some((ref jwt, exp)) = *self.deezer_token.read().await {
            if now < exp {
                return Ok(jwt.clone());
            }
        }
        let json = self
            .get_json(
                "https://auth.deezer.com/login/anonymous",
                &[("jo", Some("p")), ("rto", Some("c"))],
                &[],
                10,
            )
            .await?;
        let jwt = json
            .get("jwt")
            .string()
            .ok_or_else(|| "Missing Deezer JWT".to_string())?;
        let exp = Self::jwt_expiry(&jwt).unwrap_or(now + 300) - 30;
        *self.deezer_token.write().await = Some((jwt.clone(), exp));
        Ok(jwt)
    }

    pub async fn forget_deezer_jwt(&self) {
        *self.deezer_token.write().await = None;
    }

    fn jwt_expiry(jwt: &str) -> Option<i64> {
        let part = jwt.split('.').nth(1)?;
        let mut payload = part.replace('-', "+").replace('_', "/");
        while payload.len() % 4 != 0 {
            payload.push('=');
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(&payload).ok()?;
        let json = Json::from_slice(&bytes).ok()?;
        json.get("exp").int()
    }
}

pub struct LyricsMatch;

impl LyricsMatch {
    pub fn has_version_tag(text: &str) -> bool {
        let re = Regex::new(
            r"(?i)\b(remix|acoustic|live|stripped|unplugged|sped\s*up|slowed|reverb|nightcore|version|edit|extended|pt\.?\s*\d|part\s*\d)\b",
        )
        .unwrap();
        re.is_match(text)
    }

    pub fn clean_title(title: &str) -> String {
        // Strip YouTube noise WITHOUT stripping meaningful version tags
        // (Remix, Slowed, Sped Up, Acoustic, Live, Stripped, Unplugged, Edit, Version).
        let noise_re = Regex::new(
            r"(?i)\b(official|video|mv|m/v|audio|lyrics?|visualizer|hd|hq|4k|remaster(?:ed)?|radio|clean|explicit|feat\.?|ft\.?|featuring)\b",
        )
        .unwrap();
        let paren_re = Regex::new(r"\s*([(\[])([^)\]]*)([)\]])").unwrap();
        let mut cleaned = paren_re
            .replace_all(title.trim(), |caps: &regex::Captures| {
                let inner = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if Self::has_version_tag(inner) {
                    caps.get(0).map(|m| m.as_str()).unwrap_or("").to_string()
                } else if noise_re.is_match(inner) {
                    String::new()
                } else {
                    caps.get(0).map(|m| m.as_str()).unwrap_or("").to_string()
                }
            })
            .to_string();

        let tail_patterns = [
            r"\s*【.*?】",
            r"\s*\|.*$",
            r"(?i)\s*-\s*(?:official(?:\s+(?:music|lyric))?\s*(?:video|audio|visualizer)?|lyric\s+video|lyrics|audio|visualizer|mv|m/v)\s*$",
            r"(?i)\s+(?:feat\.|ft\.|featuring)\s+.*$",
        ];
        for pat in tail_patterns {
            if let Ok(re) = Regex::new(pat) {
                cleaned = re.replace_all(&cleaned, "").to_string();
            }
        }
        cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn strip_version_tags(title: &str) -> String {
        let mut out = title.trim().to_string();
        let patterns = [
            r"(?i)\s*[(\[](?:[^)\]]*\b(?:remix|acoustic|live|stripped|unplugged|version|edit|extended|sped\s*up|slowed|reverb|nightcore|pt\.?\s*\d|part\s*\d)\b[^)\]]*)[)\]]",
            r"(?i)\s*-\s*(?:remix|acoustic|live|stripped|unplugged|sped\s*up|slowed|reverb|nightcore|edit|version).*$",
        ];
        for pat in patterns {
            if let Ok(re) = Regex::new(pat) {
                out = re.replace_all(&out, "").to_string();
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn strip_channel_suffixes(artist: &str) -> String {
        let mut out = artist.trim().to_string();
        let patterns = [
            r"(?i)\s*-\s*Topic$",
            r"(?i)\s*VEVO$",
            r"(?i)\s+Official\s+(?:Music|Channel|Audio|Video)$",
            r"(?i)\s+Official$",
            r"(?i)\s+Music$",
        ];
        for pat in patterns {
            if let Ok(re) = Regex::new(pat) {
                let stripped = re.replace(&out, "").trim().to_string();
                if stripped.chars().count() >= 2 {
                    out = stripped;
                }
            }
        }
        out
    }

    pub fn split_artists(artist: &str) -> Vec<String> {
        let stripped = Self::strip_channel_suffixes(artist);
        let delim = Regex::new(
            r"(?i)\s*(?:,|&|×|·|•|、|;|\band\b|\bwith\b|\bfeat\.?|\bft\.?|\bfeaturing\b|\bx\b)\s*",
        )
        .unwrap();
        let parts: Vec<String> = delim
            .split(&stripped)
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() && !stripped.is_empty() {
            vec![stripped]
        } else {
            parts
        }
    }

    pub fn clean_artist(artist: &str) -> String {
        Self::split_artists(artist)
            .into_iter()
            .next()
            .unwrap_or_else(|| Self::strip_channel_suffixes(artist))
    }

    pub fn all_artists_normalized(artist: &str) -> Vec<String> {
        Self::split_artists(artist)
            .into_iter()
            .map(|a| Self::normalize(&a))
            .filter(|a| !a.is_empty())
            .collect()
    }

    fn artist_tokens(raw: &str) -> Vec<String> {
        Self::strip_channel_suffixes(raw)
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.chars().count() >= 2)
            .map(|t| t.to_string())
            .collect()
    }

    pub fn artists_overlap(want_artist: &str, cand_artists: &[String]) -> bool {
        let want_list = Self::all_artists_normalized(want_artist);
        if want_list.is_empty() {
            return true;
        }
        let mut cand_list: Vec<String> = Vec::new();
        for ca in cand_artists {
            cand_list.extend(Self::all_artists_normalized(ca));
        }
        if cand_list.is_empty() {
            return false;
        }
        for wa in &want_list {
            for ca in &cand_list {
                if wa == ca {
                    return true;
                }
                let min_len = wa.chars().count().min(ca.chars().count());
                if min_len >= 4 && (wa.contains(ca.as_str()) || ca.contains(wa.as_str())) {
                    return true;
                }
            }
        }
        let want_tokens: std::collections::HashSet<String> =
            Self::artist_tokens(want_artist).into_iter().collect();
        if want_tokens.is_empty() {
            return false;
        }
        for ca in cand_artists {
            for tok in Self::artist_tokens(ca) {
                if want_tokens.contains(&tok) {
                    return true;
                }
            }
        }
        false
    }

    pub fn normalize(text: &str) -> String {
        let re = Regex::new(r"\s*[(（\[【「『《].*?[)）\]】」』》]").unwrap();
        let stripped = re.replace_all(text, "");
        stripped
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    }

    pub fn normalize_full(text: &str) -> String {
        text.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    }

    pub fn similarity(first: &str, second: &str) -> f64 {
        let a = first.trim().to_lowercase();
        let b = second.trim().to_lowercase();
        if a == b {
            return 1.0;
        }
        if a.is_empty() || b.is_empty() {
            return 0.0;
        }
        let contains: f64 = if a.contains(&b) || b.contains(&a) {
            0.8
        } else {
            0.0
        };
        let ac: Vec<char> = a.chars().collect();
        let bc: Vec<char> = b.chars().collect();
        let dist = Self::levenshtein(&ac, &bc);
        let max_len = ac.len().max(bc.len()) as f64;
        contains.max(1.0 - (dist as f64) / max_len)
    }

    fn levenshtein(a: &[char], b: &[char]) -> usize {
        if a.is_empty() {
            return b.len();
        }
        if b.is_empty() {
            return a.len();
        }
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut curr = vec![0; b.len() + 1];
            curr[0] = i;
            for j in 1..=b.len() {
                let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
                curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            }
            prev = curr;
        }
        prev[b.len()]
    }
}

pub struct TrackCandidate<Ref> {
    pub titles: Vec<String>,
    pub artists: Vec<String>,
    pub duration_sec: i64,
    pub r#ref: Ref,
}

pub fn best_match<Ref: Clone>(
    candidates: &[TrackCandidate<Ref>],
    title: &str,
    artist: &str,
    duration_sec: i64,
) -> Option<Ref> {
    best_match_with_strict(candidates, title, artist, duration_sec, false)
}

pub fn score_candidate(
    cand_titles: &[String],
    cand_artists: &[String],
    cand_duration_sec: i64,
    want_title: &str,
    want_artist: &str,
    want_duration_sec: i64,
    require_strict_duration: bool,
) -> i32 {
    if want_duration_sec > 0 {
        if cand_duration_sec > 0 {
            if (cand_duration_sec - want_duration_sec).abs() > 14 {
                return -100;
            }
        } else if require_strict_duration {
            return -100;
        }
    } else if require_strict_duration {
        return -100;
    }

    let want_full = LyricsMatch::normalize_full(want_title);
    let want_base = LyricsMatch::normalize(&LyricsMatch::strip_version_tags(want_title));
    if want_full.is_empty() {
        return -100;
    }

    let title_score = cand_titles
        .iter()
        .map(|t| {
            let cf = LyricsMatch::normalize_full(t);
            let cb = LyricsMatch::normalize(&LyricsMatch::strip_version_tags(t));
            if cf.is_empty() {
                0
            } else if cf == want_full {
                50
            } else if !want_base.is_empty() && cb == want_base && want_base.chars().count() >= 2 {
                38
            } else if want_full.chars().count() >= 4
                && (cf.contains(&want_full) || want_full.contains(&cf))
            {
                24
            } else {
                0
            }
        })
        .max()
        .unwrap_or(0);
    if title_score == 0 {
        return -100;
    }

    let artist_score = if !want_artist.trim().is_empty() {
        if !LyricsMatch::artists_overlap(want_artist, cand_artists) {
            return -100;
        }
        35
    } else {
        0
    };

    let wanted_is_remix = LyricsMatch::has_version_tag(want_title);
    let cand_is_remix = cand_titles.iter().any(|t| LyricsMatch::has_version_tag(t));
    let remix_score = if wanted_is_remix == cand_is_remix { 18 } else { -16 };

    let dur_bonus = if want_duration_sec > 0 && cand_duration_sec > 0 {
        let diff = (cand_duration_sec - want_duration_sec).abs();
        if diff <= 3 {
            16
        } else if diff <= 7 {
            10
        } else {
            4
        }
    } else {
        0
    };

    title_score + artist_score + remix_score + dur_bonus
}

pub fn best_match_with_strict<Ref: Clone>(
    candidates: &[TrackCandidate<Ref>],
    title: &str,
    artist: &str,
    duration_sec: i64,
    require_strict_duration: bool,
) -> Option<Ref> {
    let mut best: Option<(Ref, i32)> = None;
    for candidate in candidates {
        let score = score_candidate(
            &candidate.titles,
            &candidate.artists,
            candidate.duration_sec,
            title,
            artist,
            duration_sec,
            require_strict_duration,
        );
        if score < 45 {
            continue;
        }
        if best.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
            best = Some((candidate.r#ref.clone(), score));
        }
    }
    best.map(|(r, _)| r)
}

fn lrc_fits_duration_strict(lrc: &str, song_dur_secs: i64) -> bool {
    if song_dur_secs <= 30 {
        return true;
    }
    let lines = parse_lrc_lines(lrc);
    if lines.is_empty() {
        return true;
    }
    let first_sec = lines.first().map(|l| l.start_ms / 1000).unwrap_or(0);
    let last_sec = lines.last().map(|l| l.start_ms / 1000).unwrap_or(0);
    if first_sec >= song_dur_secs {
        return false;
    }
    if last_sec > song_dur_secs + 14 {
        return false;
    }
    if last_sec < (song_dur_secs as f64 * 0.35).round() as i64 {
        return false;
    }
    true
}

#[derive(Clone, Debug)]
pub struct TimedLine {
    pub start_ms: i64,
    pub text: String,
    pub words: Vec<(String, i64, i64)>,
}

impl TimedLine {
    pub fn stamp(ms: i64) -> String {
        format!(
            "[{:02}:{:02}.{:03}]",
            ms / 60_000,
            (ms / 1000) % 60,
            ms % 1000
        )
    }

    pub fn to_lrc(lines: &[TimedLine]) -> String {
        let mut out = String::new();
        for line in lines {
            out.push_str(&Self::stamp(line.start_ms));
            out.push_str(&line.text);
            out.push('\n');
            let mut words: Vec<(String, i64, i64)> = line
                .words
                .iter()
                .map(|(t, s, e)| {
                    let clean: String =
                        t.trim().chars().filter(|c| !":|<>".contains(*c)).collect();
                    (clean, (*s).max(0), (*e).max(0))
                })
                .filter(|(t, _, _)| !t.is_empty())
                .collect();
            // Normalize overlapping or out-of-order word-sync timestamps
            let mut prev_start = line.start_ms.max(0);
            for i in 0..words.len() {
                if i > 0 && words[i].1 < prev_start {
                    words[i].1 = prev_start;
                }
                if i > 0 && words[i].1 > words[i - 1].1 && words[i - 1].2 > words[i].1 {
                    words[i - 1].2 = words[i].1;
                }
                if words[i].2 < words[i].1 + 40 {
                    words[i].2 = words[i].1 + 40;
                }
                prev_start = words[i].1;
            }
            if !words.is_empty() {
                let joined: String = words
                    .into_iter()
                    .map(|(t, s, e)| format!("{}:{}:{}", t, (s as f64) / 1000.0, (e as f64) / 1000.0))
                    .collect::<Vec<_>>()
                    .join("|");
                out.push('<');
                out.push_str(&joined);
                out.push_str(">\n");
            }
        }
        out.trim().to_string()
    }

    pub fn without_credits(lines: &[TimedLine]) -> Vec<TimedLine> {
        let re = Regex::new(r"^[^:：]{1,32}[:：].+$").unwrap();
        let is_credit = |line: &TimedLine| -> bool {
            if !re.is_match(&line.text) {
                return false;
            }
            let label = line
                .text
                .split(|c| c == ':' || c == '：')
                .next()
                .unwrap_or("");
            label.split_whitespace().count() <= 4
        };
        let head_cut = lines
            .iter()
            .take(15)
            .rposition(is_credit)
            .map(|i| i + 1)
            .unwrap_or(0);
        let body = &lines[head_cut..];
        let tail_start = body.len().saturating_sub(6);
        if let Some(rel) = body[tail_start..].iter().position(is_credit) {
            return body[..tail_start + rel].to_vec();
        }
        body.to_vec()
    }

    pub fn has_lyrics(lines: &[TimedLine]) -> bool {
        let sung: Vec<&TimedLine> = lines.iter().filter(|l| !l.text.trim().is_empty()).collect();
        !sung.is_empty() && !sung.iter().any(|l| l.text.contains("纯音乐"))
    }
}

pub fn parse_lrc_lines(lrc: &str) -> Vec<TimedLine> {
    let re = Regex::new(r"^\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\](.*)$").unwrap();
    lrc.lines()
        .filter_map(|raw| {
            let row = raw.trim();
            let caps = re.captures(row)?;
            let minutes = caps.get(1)?.as_str().parse::<i64>().unwrap_or(0);
            let seconds = caps.get(2)?.as_str().parse::<i64>().unwrap_or(0);
            let frac = caps.get(3).map(|m| m.as_str()).unwrap_or("0");
            let padded = format!("{}000", frac);
            let millis = padded[..3].parse::<i64>().unwrap_or(0);
            let text = caps.get(4)?.as_str().trim().to_string();
            Some(TimedLine {
                start_ms: minutes * 60_000 + seconds * 1000 + millis,
                text,
                words: Vec::new(),
            })
        })
        .collect()
}

async fn better_lyrics_fetch(
    http: &LyricsHTTP,
    s: &str,
    a: &str,
    dur: Option<&str>,
    album: Option<&str>,
) -> Option<String> {
    let json = http
        .get_json(
            "https://lyrics-api.boidu.dev/getLyrics",
            &[("s", Some(s)), ("a", Some(a)), ("d", dur), ("al", album)],
            &[],
            15,
        )
        .await
        .ok()?;
    let ttml = json.get("ttml").string()?;
    TTMLParser::to_lrc(&ttml)
}

// 1. BetterLyrics (Apple Music TTML) — 2-pass: version-preserved title + lead artist, then base title with ±14s guard
pub async fn better_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let clean_title = LyricsMatch::clean_title(&query.title);
    let clean_artist = LyricsMatch::clean_artist(&query.artist);
    let base_title = LyricsMatch::strip_version_tags(&clean_title);
    let dur_str = if query.duration > 0 {
        Some(query.duration.to_string())
    } else {
        None
    };
    let album = query.album.as_deref().filter(|a| !a.is_empty());

    // Pass 1: version-preserved cleaned title + primary artist (then full artist if different)
    if let Some(lrc) = better_lyrics_fetch(http, &clean_title, &clean_artist, dur_str.as_deref(), album).await {
        return Some(lrc);
    }
    if clean_artist != query.artist && !query.artist.is_empty() {
        if let Some(lrc) = better_lyrics_fetch(http, &clean_title, &query.artist, dur_str.as_deref(), album).await {
            return Some(lrc);
        }
    }
    // Pass 2: base title + primary artist ONLY if duration fits strictly within ±14s
    if !base_title.is_empty() && base_title != clean_title && query.duration > 0 {
        if let Some(lrc) = better_lyrics_fetch(http, &base_title, &clean_artist, dur_str.as_deref(), album).await {
            if lrc_fits_duration_strict(&lrc, query.duration) {
                return Some(lrc);
            }
        }
    }
    None
}

async fn unison_fetch(http: &LyricsHTTP, params: &[(&str, Option<&str>)]) -> Option<String> {
    const BASE: &str = "https://unison.betterlyrics.org/lyrics";
    let json = http.get_json(BASE, params, &[], 10).await.ok()?;
    if json.get("success").bool() != Some(true) {
        return None;
    }
    let data = json.get("data");
    let lyrics = data
        .get("lyrics")
        .string()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())?;
    let ttml = data
        .get("format")
        .str()
        .is_some_and(|f| f.eq_ignore_ascii_case("ttml"))
        || lyrics.starts_with("<tt");
    if ttml {
        TTMLParser::to_lrc(&lyrics)
    } else {
        Some(lyrics)
    }
}

// unison, better lyrics' crowdsourced api (Unison.kt), found by the youtube video first, then by name, then with just the lead artist, then 2-pass base title
pub async fn unison_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let clean_title = LyricsMatch::clean_title(&query.title);
    let base_title = LyricsMatch::strip_version_tags(&clean_title);
    let lead = LyricsMatch::clean_artist(&query.artist);
    let duration = (query.duration > 0).then(|| query.duration.to_string());
    let album = query.album.as_deref().filter(|a| !a.is_empty());

    let mut pass1: Vec<Vec<(&str, Option<&str>)>> = Vec::new();
    if is_youtube_id(&query.video_id) {
        pass1.push(vec![("v", Some(query.video_id.as_str()))]);
    }
    if !clean_title.is_empty() && !lead.is_empty() {
        pass1.push(vec![
            ("song", Some(&clean_title)),
            ("artist", Some(&lead)),
            ("album", album),
            ("duration", duration.as_deref()),
        ]);
    }
    if !clean_title.is_empty() && !query.artist.is_empty() && lead != query.artist {
        pass1.push(vec![
            ("song", Some(&clean_title)),
            ("artist", Some(&query.artist)),
            ("duration", duration.as_deref()),
        ]);
    }

    for params in pass1 {
        if let Some(res) = unison_fetch(http, &params).await {
            return Some(res);
        }
    }
    if !base_title.is_empty() && base_title != clean_title && !lead.is_empty() && query.duration > 0 {
        if let Some(res) = unison_fetch(
            http,
            &[
                ("song", Some(&base_title)),
                ("artist", Some(&lead)),
                ("duration", duration.as_deref()),
            ],
        )
        .await
        {
            if lrc_fits_duration_strict(&res, query.duration) {
                return Some(res);
            }
        }
    }
    None
}

// lrc.red finds the song by name and hands back apple-style ttml, with 2-pass strict artist + ±14s duration verification
pub async fn lrcred_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    const BASE: &str = "https://lrc.red";
    let title = LyricsMatch::clean_title(&query.title);
    let artist = LyricsMatch::clean_artist(&query.artist);
    let base_title = LyricsMatch::strip_version_tags(&title);

    let mut passes: Vec<(String, String, bool)> = vec![
        (format!("{title} {artist}").trim().to_string(), title.clone(), false),
        (title.clone(), title.clone(), false),
    ];
    if !base_title.is_empty() && base_title != title {
        passes.push((
            format!("{base_title} {artist}").trim().to_string(),
            base_title,
            true,
        ));
    }

    for (search, want_title, strict_dur) in passes {
        let Ok(json) = http.get_json(&format!("{BASE}/search.json"), &[("q", Some(&search))], &[], 10).await else { continue };
        let candidates: Vec<TrackCandidate<String>> = json
            .get("hits")
            .array()
            .iter()
            .filter_map(|hit| {
                Some(TrackCandidate {
                    titles: vec![hit.get("title").string()?],
                    artists: vec![hit.get("artist").string().unwrap_or_default()],
                    duration_sec: hit.get("duration").double().unwrap_or(0.0).round() as i64,
                    r#ref: hit.get("isrc").string()?,
                })
            })
            .collect();
        let Some(isrc) = best_match_with_strict(&candidates, &want_title, &query.artist, query.duration, strict_dur)
            .filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric()))
        else {
            continue;
        };
        let response = http
            .client
            .get(format!("{BASE}/s/{isrc}.ttml"))
            .header("User-Agent", USER_AGENT)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        return TTMLParser::to_lrc(&response.text().await.ok()?);
    }
    None
}

fn is_youtube_id(id: &str) -> bool {
    id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// 2. YouLyPlus — 2-pass with ±14s duration guard
pub async fn youlyplus_lyrics(http: &Arc<LyricsHTTP>, query: &LyricsQuery) -> Option<String> {
    let servers = [
        "https://lyricsplus.binimum.org",
        "https://lyricsplus.prjktla.my.id",
    ];
    let clean_title = LyricsMatch::clean_title(&query.title);
    let clean_artist = LyricsMatch::clean_artist(&query.artist);
    let base_title = LyricsMatch::strip_version_tags(&clean_title);

    for server in servers {
        if let Some(res) = youlyplus_fetch(http, server, query, &clean_title, &clean_artist).await {
            if !res.is_empty() {
                return Some(res);
            }
        }
    }
    if !base_title.is_empty() && base_title != clean_title && query.duration > 0 {
        for server in servers {
            if let Some(res) = youlyplus_fetch(http, server, query, &base_title, &clean_artist).await {
                if !res.is_empty() && lrc_fits_duration_strict(&res, query.duration) {
                    return Some(res);
                }
            }
        }
    }
    None
}

async fn youlyplus_fetch(
    http: &LyricsHTTP,
    server: &str,
    query: &LyricsQuery,
    title: &str,
    artist: &str,
) -> Option<String> {
    let dur_str = if query.duration > 0 {
        Some(query.duration.to_string())
    } else {
        None
    };
    let json = http
        .get_json(
            &format!("{}/v2/lyrics/get", server),
            &[
                ("title", Some(title)),
                ("artist", Some(artist)),
                ("duration", dur_str.as_deref()),
                ("album", query.album.as_deref()),
                ("id", Some(&query.video_id)),
            ],
            &[],
            8,
        )
        .await
        .ok()?;
    if let Some(synced) = json.get("syncedLyrics").string() {
        if !synced.is_empty() {
            return Some(synced);
        }
    }
    if let Some(converted) = youlyplus_convert(&json.get("lyrics").array()) {
        if !converted.is_empty() {
            return Some(converted);
        }
    }
    if let Some(plain) = json.get("plainLyrics").string() {
        if !plain.is_empty() {
            return Some(plain);
        }
    }
    None
}

fn youlyplus_convert(items: &[Json]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let fmt = |ms: i64, syllable: bool| -> String {
        let body = format!("{:02}:{:02}.{:03}", ms / 60_000, (ms / 1000) % 60, ms % 1000);
        if syllable {
            format!("<{}>", body)
        } else {
            format!("[{}]", body)
        }
    };
    let lines: Vec<String> = items
        .iter()
        .map(|item| {
            let line_stamp = fmt(item.get("time").int().unwrap_or(0), false);
            let syllables = item.get("syllabus").array();
            let is_bg = syllables
                .iter()
                .any(|s| s.get("isBackground").bool() == Some(true));
            let singer = item.get("element").get("singer").string().unwrap_or_default();
            let marker = if is_bg {
                "{bg}".to_string()
            } else if singer.is_empty() {
                String::new()
            } else {
                format!("{{agent:{}}}", singer)
            };
            if syllables.is_empty() {
                return format!(
                    "{}{}{}",
                    line_stamp,
                    marker,
                    item.get("text").string().unwrap_or_default()
                );
            }
            let texts: Vec<String> = syllables
                .iter()
                .map(|s| s.get("text").string().unwrap_or_default())
                .collect();
            let spaced_by_api = texts
                .iter()
                .take(texts.len().saturating_sub(1))
                .any(|t| t.chars().next_back().map(|c| c.is_whitespace()).unwrap_or(false));
            let mut line = format!("{}{}", line_stamp, marker);
            let mut prev_ms = item.get("time").int().unwrap_or(0).max(0);
            for (idx, syl) in syllables.iter().enumerate() {
                let mut ms = syl.get("time").int().unwrap_or(prev_ms).max(0);
                if ms < prev_ms {
                    ms = prev_ms;
                }
                prev_ms = ms;
                line.push_str(&fmt(ms, true));
                line.push_str(&texts[idx]);
                if !spaced_by_api
                    && idx + 1 < syllables.len()
                    && !texts[idx]
                        .chars()
                        .next_back()
                        .map(|c| c.is_whitespace())
                        .unwrap_or(false)
                {
                    line.push(' ');
                }
            }
            line.trim().to_string()
        })
        .collect();
    Some(lines.join("\n"))
}

// 3. SimpMusic
pub async fn simpmusic_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let servers = [
        "https://api-lyrics.simpmusic.org/v1/",
        "https://musicfy-yt-music-server.onrender.com/v1/",
    ];
    for server in servers {
        let Ok(json) = http
            .get_json(
                &format!("{}{}", server, query.video_id),
                &[],
                &[("User-Agent", "SimpMusicLyrics/1.0")],
                10,
            )
            .await
        else {
            continue;
        };
        if json.get("type").str() != Some("success") {
            return None;
        }
        let mut tracks: Vec<&Json> = json.get("data").array().iter().collect();
        if query.duration > 0 {
            tracks.retain(|t| {
                (t.get("durationSeconds").int().unwrap_or(0) - query.duration).abs() <= 10
            });
            tracks.sort_by_key(|t| {
                (t.get("durationSeconds").int().unwrap_or(0) - query.duration).abs()
            });
        }
        let best = tracks.first()?;
        for key in ["richSyncLyrics", "syncedLyrics", "plainLyric"] {
            if let Some(text) = best.get(key).string() {
                if !text.trim().is_empty() {
                    return Some(text);
                }
            }
        }
        return None;
    }
    None
}

// 4. LrcLib — 2-pass strict artist + title + ±14s duration + remix verification (matches Mobile)
pub async fn lrclib_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let clean_title = LyricsMatch::clean_title(&query.title);
    let clean_artist = LyricsMatch::clean_artist(&query.artist);
    let base_title = LyricsMatch::strip_version_tags(&clean_title);

    // Direct /api/get first with strict artist + ±14s duration guard
    let dur_str = (query.duration > 0).then(|| query.duration.to_string());
    if let Ok(obj) = http
        .get_json(
            "https://lrclib.net/api/get",
            &[
                ("track_name", Some(&clean_title)),
                ("artist_name", Some(&clean_artist)),
                ("album_name", query.album.as_deref().filter(|a| !a.is_empty())),
                ("duration", dur_str.as_deref()),
            ],
            &[],
            10,
        )
        .await
    {
        let cand_artist = obj.get("artistName").string().unwrap_or_default();
        let cand_dur = obj.get("duration").double().unwrap_or(0.0).round() as i64;
        let artist_ok = cand_artist.is_empty()
            || LyricsMatch::artists_overlap(&query.artist, &[cand_artist]);
        let dur_ok = query.duration <= 0
            || cand_dur <= 0
            || (cand_dur - query.duration).abs() <= 14;
        if artist_ok && dur_ok {
            if let Some(s) = obj.get("syncedLyrics").string().filter(|s| !s.trim().is_empty()) {
                return Some(s);
            }
            if let Some(p) = obj.get("plainLyrics").string().filter(|s| !s.trim().is_empty()) {
                return Some(p);
            }
        }
    }

    // 2-pass search with strict artist + title + ±14s duration + remix parity scoring
    let q_pass1 = format!("{clean_title} {clean_artist}").trim().to_string();
    let mut passes: Vec<(String, String, bool)> = vec![(q_pass1, clean_title.clone(), false)];
    if !base_title.is_empty() && base_title != clean_title {
        let q_pass2 = format!("{base_title} {clean_artist}").trim().to_string();
        passes.push((q_pass2, base_title, true));
    }

    for (q, want_title, strict_dur) in passes {
        let Ok(json) = http
            .get_json("https://lrclib.net/api/search", &[("q", Some(&q))], &[], 10)
            .await
        else {
            continue;
        };
        let mut best: Option<(String, i32)> = None;
        for item in json.array() {
            let synced = item
                .get("syncedLyrics")
                .string()
                .filter(|s| !s.trim().is_empty());
            let plain = item
                .get("plainLyrics")
                .string()
                .filter(|s| !s.trim().is_empty());
            if synced.is_none() && plain.is_none() {
                continue;
            }
            let cand_title = item
                .get("trackName")
                .string()
                .or_else(|| item.get("name").string())
                .unwrap_or_default();
            let cand_artist = item.get("artistName").string().unwrap_or_default();
            let cand_dur = item.get("duration").double().unwrap_or(0.0).round() as i64;
            let mut score = score_candidate(
                &[cand_title],
                &[cand_artist],
                cand_dur,
                &want_title,
                &query.artist,
                query.duration,
                strict_dur,
            );
            if score < 45 {
                continue;
            }
            if synced.is_some() {
                score += 25;
            }
            if best.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
                if let Some(body) = synced.or(plain) {
                    best = Some((body, score));
                }
            }
        }
        if let Some((lyrics, _)) = best {
            return Some(lyrics);
        }
    }
    None
}

// 5. Deezer — 2-pass strict artist + ±14s duration matching
pub async fn deezer_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let clean_title = LyricsMatch::clean_title(&query.title);
    let clean_artist = LyricsMatch::clean_artist(&query.artist);
    let base_title = LyricsMatch::strip_version_tags(&clean_title);

    let mut passes: Vec<(String, String, bool)> = vec![(
        format!("{clean_title} {clean_artist}").trim().to_string(),
        clean_title.clone(),
        false,
    )];
    if !base_title.is_empty() && base_title != clean_title {
        passes.push((
            format!("{base_title} {clean_artist}").trim().to_string(),
            base_title,
            true,
        ));
    }

    let mut track_id: Option<i64> = None;
    for (q, want_title, strict_dur) in passes {
        let Ok(search) = http
            .get_json(
                "https://api.deezer.com/search",
                &[("q", Some(&q)), ("limit", Some("10"))],
                &[],
                10,
            )
            .await
        else {
            continue;
        };
        let candidates: Vec<TrackCandidate<i64>> = search
            .get("data")
            .array()
            .into_iter()
            .filter_map(|track| {
                let id = track.get("id").int()?;
                Some(TrackCandidate {
                    titles: vec![
                        track.get("title").string().unwrap_or_default(),
                        track.get("title_short").string().unwrap_or_default(),
                    ],
                    artists: vec![track.get("artist").get("name").string().unwrap_or_default()],
                    duration_sec: track.get("duration").int().unwrap_or(0),
                    r#ref: id,
                })
            })
            .collect();
        if let Some(id) = best_match_with_strict(&candidates, &want_title, &query.artist, query.duration, strict_dur) {
            track_id = Some(id);
            break;
        }
    }
    let track_id = track_id?;
    let graphql = format!(
        "query {{ track(trackId: \"{}\") {{ lyrics {{ text synchronizedLines {{ milliseconds line }} synchronizedWordByWordLines {{ start words {{ start end word }} }} }} }} }}",
        track_id
    );
    let token = http.deezer_jwt().await.ok()?;
    let auth = format!("Bearer {}", token);
    let response = match http
        .post_json(
            "https://pipe.deezer.com/api",
            &json!({ "query": graphql }),
            &[("Authorization", &auth)],
        )
        .await
    {
        Ok(r) => r,
        Err(_) => {
            http.forget_deezer_jwt().await;
            return None;
        }
    };

    let lyrics = response.get("data").get("track").get("lyrics");
    let mut lines: Vec<TimedLine> = lyrics
        .get("synchronizedWordByWordLines")
        .array()
        .into_iter()
        .map(|line| {
            let words: Vec<(String, i64, i64)> = line
                .get("words")
                .array()
                .into_iter()
                .map(|w| {
                    (
                        w.get("word").string().unwrap_or_default(),
                        w.get("start").int().unwrap_or(0),
                        w.get("end").int().unwrap_or(0),
                    )
                })
                .collect();
            let text = join_deezer_words(&words);
            TimedLine {
                start_ms: line.get("start").int().unwrap_or(0),
                text,
                words,
            }
        })
        .collect();

    if lines.is_empty() {
        lines = lyrics
            .get("synchronizedLines")
            .array()
            .into_iter()
            .map(|l| TimedLine {
                start_ms: l.get("milliseconds").int().unwrap_or(0),
                text: l.get("line").string().unwrap_or_default().trim().to_string(),
                words: Vec::new(),
            })
            .collect();
    }

    if TimedLine::has_lyrics(&lines) {
        return Some(TimedLine::to_lrc(&lines));
    }
    lyrics
        .get("text")
        .string()
        .map(|s| s.replace("\r\n", "\n"))
        .filter(|s| !s.trim().is_empty())
}

fn join_deezer_words(words: &[(String, i64, i64)]) -> String {
    let mut out = String::new();
    for (w, _, _) in words {
        let word = w.trim();
        let Some(first) = word.chars().next() else {
            continue;
        };
        let attached = ",.!?;:)]}…".contains(first)
            || (out
                .chars()
                .next_back()
                .map(Script::is_char_unspaced)
                .unwrap_or(false)
                && Script::is_char_unspaced(first));
        if !out.is_empty() && !attached {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

// 6. NetEase
pub async fn netease_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let clean_title = LyricsMatch::clean_title(&query.title);
    let clean_artist = LyricsMatch::clean_artist(&query.artist);
    let s = format!("{} {}", clean_title, clean_artist);
    let search = http
        .get_json(
            "https://music.163.com/api/search/get",
            &[
                ("s", Some(&s)),
                ("type", Some("1")),
                ("limit", Some("10")),
            ],
            &[],
            10,
        )
        .await
        .ok()?;
    let candidates: Vec<TrackCandidate<i64>> = search
        .get("result")
        .get("songs")
        .array()
        .into_iter()
        .filter_map(|song| {
            let id = song.get("id").int()?;
            let mut titles = vec![song.get("name").string().unwrap_or_default()];
            titles.extend(song.get("alias").array().into_iter().filter_map(|a| a.string()));
            let artists = song
                .get("artists")
                .array()
                .into_iter()
                .filter_map(|a| a.get("name").string())
                .collect();
            Some(TrackCandidate {
                titles,
                artists,
                duration_sec: song.get("duration").int().unwrap_or(0) / 1000,
                r#ref: id,
            })
        })
        .collect();
    let song_id = best_match(&candidates, &clean_title, &query.artist, query.duration)?;
    let id_str = song_id.to_string();
    let response = http
        .get_json(
            "https://music.163.com/api/song/lyric",
            &[
                ("id", Some(&id_str)),
                ("lv", Some("1")),
                ("yv", Some("1")),
            ],
            &[],
            10,
        )
        .await
        .ok()?;
    let mut lines = response
        .get("yrc")
        .get("lyric")
        .string()
        .map(|y| parse_yrc(&y))
        .unwrap_or_default();
    if lines.is_empty() {
        lines = response
            .get("lrc")
            .get("lyric")
            .string()
            .map(|l| parse_lrc_lines(&l))
            .unwrap_or_default();
    }
    let clean = TimedLine::without_credits(&lines);
    if TimedLine::has_lyrics(&clean) {
        Some(TimedLine::to_lrc(&clean))
    } else {
        None
    }
}

fn parse_yrc(yrc: &str) -> Vec<TimedLine> {
    let line_re = Regex::new(r"^\[(\d+),\d+\](.*)$").unwrap();
    let word_re = Regex::new(r"\((\d+),(\d+),-?\d+\)([^\(]*)").unwrap();
    yrc.lines()
        .filter_map(|raw| {
            let row = raw.trim();
            let caps = line_re.captures(row)?;
            let start = caps.get(1)?.as_str().parse::<i64>().unwrap_or(0);
            let body = caps.get(2)?.as_str();
            let words: Vec<(String, i64, i64)> = word_re
                .captures_iter(body)
                .filter_map(|wc| {
                    let ws = wc.get(1)?.as_str().parse::<i64>().unwrap_or(0);
                    let wl = wc.get(2)?.as_str().parse::<i64>().unwrap_or(0);
                    let wt = wc.get(3)?.as_str().to_string();
                    Some((wt, ws, ws + wl))
                })
                .collect();
            let text: String = words.iter().map(|(t, _, _)| t.as_str()).collect::<String>();
            Some(TimedLine {
                start_ms: start,
                text: text.trim().to_string(),
                words,
            })
        })
        .collect()
}

// 7. QQMusic
pub async fn qqmusic_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let clean_title = LyricsMatch::clean_title(&query.title);
    let clean_artist = LyricsMatch::clean_artist(&query.artist);
    let q = format!("{} {}", clean_title, clean_artist);
    let search = http
        .post_json(
            "https://u.y.qq.com/cgi-bin/musicu.fcg",
            &json!({
                "req": {
                    "module": "music.search.SearchCgiService",
                    "method": "DoSearchForQQMusicDesktop",
                    "param": {
                        "query": q,
                        "num_per_page": 10,
                        "page_num": 1,
                        "search_type": 0
                    }
                }
            }),
            &[],
        )
        .await
        .ok()?;
    let candidates: Vec<TrackCandidate<(i64, String)>> = search
        .get("req")
        .get("data")
        .get("body")
        .get("song")
        .get("list")
        .array()
        .into_iter()
        .filter_map(|song| {
            let id = song.get("id").int()?;
            let mid = song.get("mid").string()?;
            Some(TrackCandidate {
                titles: vec![song.get("name").string().unwrap_or_default()],
                artists: song
                    .get("singer")
                    .array()
                    .into_iter()
                    .filter_map(|s| s.get("name").string())
                    .collect(),
                duration_sec: song.get("interval").int().unwrap_or(0),
                r#ref: (id, mid),
            })
        })
        .collect();
    let (id, mid) = best_match(&candidates, &clean_title, &query.artist, query.duration)?;
    let response = http
        .post_json(
            "https://u.y.qq.com/cgi-bin/musicu.fcg",
            &json!({
                "req": {
                    "module": "music.musichallSong.PlayLyricInfo",
                    "method": "GetPlayLyricInfo",
                    "param": {
                        "songMID": mid,
                        "songID": id
                    }
                }
            }),
            &[],
        )
        .await
        .ok()?;
    let encoded = response.get("req").get("data").get("lyric").string()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .ok()?;
    let lrc = String::from_utf8(bytes).ok()?;
    let lines = TimedLine::without_credits(&parse_lrc_lines(&lrc));
    if TimedLine::has_lyrics(&lines) {
        Some(TimedLine::to_lrc(&lines))
    } else {
        None
    }
}

// 8. KuGou
pub async fn kugou_lyrics(http: &LyricsHTTP, query: &LyricsQuery) -> Option<String> {
    let title = LyricsMatch::clean_title(&query.title);
    let artist = query
        .artist
        .replace(", ", "、")
        .replace(" & ", "、")
        .replace('.', "");
    let mut keyword = format!("{} - {}", title, artist);
    if let Some(ref alb) = query.album {
        if !alb.is_empty() {
            keyword.push(' ');
            keyword.push_str(alb);
        }
    }

    if let Ok(songs) = http
        .get_json(
            "https://mobileservice.kugou.com/api/v3/search/song",
            &[
                ("version", Some("9108")),
                ("plat", Some("0")),
                ("pagesize", Some("8")),
                ("showtype", Some("0")),
                ("keyword", Some(&keyword)),
            ],
            &[],
            10,
        )
        .await
    {
        for song in songs.get("data").get("info").array() {
            let Some(hash) = song.get("hash").string() else {
                continue;
            };
            if query.duration > 0
                && (song.get("duration").int().unwrap_or(0) - query.duration).abs() > 8
            {
                continue;
            }
            if let Some((id, key)) = kugou_search_lyrics(http, &[("hash", Some(&hash))]).await {
                if let Some(lrc) = kugou_download(http, &id, &key).await {
                    return Some(lrc);
                }
            }
        }
    }

    let dur_ms = if query.duration > 0 {
        Some((query.duration * 1000).to_string())
    } else {
        None
    };
    let (id, key) = kugou_search_lyrics(
        http,
        &[
            ("keyword", Some(&keyword)),
            ("duration", dur_ms.as_deref()),
        ],
    )
    .await?;
    kugou_download(http, &id, &key).await
}

async fn kugou_search_lyrics(
    http: &LyricsHTTP,
    extra: &[(&str, Option<&str>)],
) -> Option<(String, String)> {
    let mut params = vec![
        ("ver", Some("1")),
        ("man", Some("yes")),
        ("client", Some("pc")),
    ];
    params.extend_from_slice(extra);
    let json = http
        .get_json("https://lyrics.kugou.com/search", &params, &[], 10)
        .await
        .ok()?;
    let cand = json.get("candidates").array().into_iter().next()?;
    let id = cand
        .get("id")
        .string()
        .or_else(|| cand.get("id").int().map(|v| v.to_string()))?;
    let key = cand.get("accesskey").string()?;
    Some((id, key))
}

async fn kugou_download(http: &LyricsHTTP, id: &str, key: &str) -> Option<String> {
    let json = http
        .get_json(
            "https://lyrics.kugou.com/download",
            &[
                ("fmt", Some("lrc")),
                ("charset", Some("utf8")),
                ("client", Some("pc")),
                ("ver", Some("1")),
                ("id", Some(id)),
                ("accesskey", Some(key)),
            ],
            &[],
            10,
        )
        .await
        .ok()?;
    let content = json.get("content").string()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content.trim())
        .ok()?;
    let lrc = String::from_utf8(bytes).ok()?;
    let lines = TimedLine::without_credits(&parse_lrc_lines(&lrc));
    if TimedLine::has_lyrics(&lines) {
        Some(TimedLine::to_lrc(&lines))
    } else {
        None
    }
}
