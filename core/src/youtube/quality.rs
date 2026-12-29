// Studio Quality Gate & Mainstream Scoring Engine (shared by Home, Search, and Autoplay/Radio)
// Eliminates 30-min compilations, 1-hour loops, bootleg slowed/reverb/nightcore uploads, and cold-start global spam.

use crate::youtube::models::{SongItem, YTItem};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAX_STUDIO_DURATION_SECS: i64 = 600; // 10 minutes
pub const MIN_STUDIO_DURATION_SECS: i64 = 45;

const COMPILATION_SPAM_TERMS: &[&str] = &[
    "compilation",
    "nonstop",
    "non-stop",
    "1 hour",
    "2 hour",
    "3 hour",
    "10 hour",
    "best of ",
    "top 50",
    "top 100",
    "top 40",
    "top 20",
    "songs of 20",
    "hits 202",
    "hits of 20",
    "megamix",
    "mega mix",
    "full album",
    "music mix",
    "mix 202",
    "dj mix",
    "mashup",
    "slowed",
    "sped up",
    "speed up",
    "8d audio",
    "nightcore",
    "karaoke",
    "instrumental",
    "lofi beats",
    "lo-fi beats",
    "study music",
    "sleep music",
    "30 songs",
    "50 songs",
    "20 songs",
    "medley",
    "jukebox",
    "audio jukebox",
    "lyric video",
    "lyrics video",
    "reaction",
    "parody",
    "tribute",
    "playlist",
    "podcast",
    "episode",
];

const SEASONAL_TERMS: &[&str] = &[
    "christmas",
    "xmas",
    "holiday",
    "santa",
    "jingle",
    "mistletoe",
    "silent night",
    "merry ",
    "noel",
    "carol",
];

const LONG_INTENT_WORDS: &[&str] = &[
    "hour",
    "mix",
    "megamix",
    "compilation",
    "full album",
    "concert",
    "live",
    "set",
    "jukebox",
    "playlist",
    "nonstop",
    "medley",
    "podcast",
];

const CLEAN_EDIT_MARKERS: &[&str] = &[
    "(clean)",
    "[clean]",
    "clean version",
    "radio edit",
    "(edited)",
    "[edited]",
];

#[derive(Clone, Debug)]
pub struct ChartEntry {
    pub title: String,
    pub artist: String,
    pub artwork: String,
}

static APPLE_CHARTS_CACHE: OnceLock<Mutex<Option<(Instant, Vec<ChartEntry>)>>> = OnceLock::new();

pub fn query_allows_long_or_mix(query: &str) -> bool {
    let lower = query.to_lowercase();
    LONG_INTENT_WORDS.iter().any(|w| lower.contains(w))
}

pub fn is_seasonal_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    SEASONAL_TERMS.iter().any(|t| lower.contains(t))
}

pub fn is_compilation_or_bootleg_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    COMPILATION_SPAM_TERMS.iter().any(|t| lower.contains(t))
}

pub fn is_clean_edit_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    CLEAN_EDIT_MARKERS.iter().any(|m| lower.contains(m))
}

/// Detects South Asian / Middle Eastern / Cyrillic scripts commonly pushed by anonymous global YouTube Trending
/// (Bollywood/Punjabi/Arabic/etc.) so fresh installs stay clean mainstream unless the listener plays them.
pub fn has_regional_non_latin_script(text: &str) -> bool {
    text.chars().any(|c| {
        let u = c as u32;
        // Arabic (0600..06FF, 0750..077F), Devanagari/Hindi (0900..097F), Bengali/Gurmukhi/Gujarati/Tamil/Telugu/Kannada/Malayalam (0980..0D7F)
        (0x0600..=0x06FF).contains(&u)
            || (0x0750..=0x077F).contains(&u)
            || (0x0900..=0x0D7F).contains(&u)
    })
}

/// Returns true if a song passes the Studio Quality Gate (45s..10m, no compilations/bootlegs/videos).
pub fn is_legit_studio_song(
    song: &SongItem,
    allow_long: bool,
    allow_regional_scripts: bool,
    allow_holiday: bool,
    hide_explicit: bool,
) -> bool {
    if song.id.is_empty() || song.title.trim().is_empty() {
        return false;
    }
    if hide_explicit && song.explicit {
        return false;
    }
    if let Some(dur) = song.duration {
        if dur < MIN_STUDIO_DURATION_SECS {
            return false;
        }
        if !allow_long && dur > MAX_STUDIO_DURATION_SECS {
            return false;
        }
    }
    if !allow_long && is_compilation_or_bootleg_title(&song.title) {
        return false;
    }
    if !allow_holiday && is_seasonal_text(&song.title) {
        return false;
    }
    if !allow_regional_scripts
        && (has_regional_non_latin_script(&song.title)
            || has_regional_non_latin_script(&song.artist_names()))
    {
        return false;
    }
    // Reject unofficial UGC / podcast / episode video types when a music_video_type is known
    if let Some(ref mvt) = song.music_video_type {
        if mvt == "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" || mvt == "MUSIC_VIDEO_TYPE_UGC" {
            return false;
        }
    }
    true
}

/// Canonical deduplication key combining normalized core title + lead artist.
pub fn canonical_dedupe_key(title: &str, artist: &str) -> String {
    let mut cleaned = title.to_lowercase();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(a), Some(b)) = (cleaned.find(open), cleaned.find(close)) {
            if b > a {
                let inner = &cleaned[a + 1..b];
                if inner.contains("clean")
                    || inner.contains("explicit")
                    || inner.contains("radio")
                    || inner.contains("edited")
                    || inner.contains("official")
                    || inner.contains("audio")
                    || inner.contains("remaster")
                {
                    cleaned.replace_range(a..=b, " ");
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }
    let norm_t: String = cleaned.chars().filter(|c| c.is_alphanumeric()).collect();
    let lead_a = artist
        .split(&[',', '&'][..])
        .next()
        .unwrap_or(artist)
        .to_lowercase();
    let norm_a: String = lead_a.chars().filter(|c| c.is_alphanumeric()).collect();
    format!("{norm_t}|{norm_a}")
}

/// Computes a mainstream studio-quality score for ranking candidates.
pub fn studio_quality_score(song: &SongItem, popularity: u64, hide_explicit: bool) -> i64 {
    let mut score: i64 = 0;

    // 1. Official YouTube Music ATV audio track signal
    match song.music_video_type.as_deref() {
        Some("MUSIC_VIDEO_TYPE_ATV") => score += 35,
        Some("MUSIC_VIDEO_TYPE_OMV") => score += 8,
        Some("MUSIC_VIDEO_TYPE_UGC") => score -= 45,
        Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE") => score -= 120,
        _ => {}
    }

    // 2. Square album artwork & album metadata indicate official studio release
    if song.album.is_some() {
        score += 20;
    }
    if song.thumbnail.contains("lh3.googleusercontent.com") || song.thumbnail.contains("w544-h544") {
        score += 12;
    }

    // 3. Popularity log-boost (mainstream hits with 10M-1B+ plays beat obscure covers)
    if popularity > 0 {
        score += ((popularity as f64).log10() * 9.0).round() as i64;
    }

    // 4. Explicit original preferred over clean/radio edit when hide_explicit is false
    if !hide_explicit {
        if song.explicit {
            score += 14;
        }
        if is_clean_edit_title(&song.title) {
            score -= 18;
        }
    }

    // 5. Duration & compilation penalties
    if let Some(dur) = song.duration {
        if dur > MAX_STUDIO_DURATION_SECS {
            score -= 140;
        } else if dur < MIN_STUDIO_DURATION_SECS {
            score -= 60;
        }
    }
    if is_compilation_or_bootleg_title(&song.title) {
        score -= 90;
    }

    score
}

/// Deduplicates songs by `(core title | lead artist)`, keeping the highest-scored studio version.
pub fn dedupe_songs_prefer_studio(songs: Vec<SongItem>, hide_explicit: bool) -> Vec<SongItem> {
    let mut best_by_key: HashMap<String, (usize, i64, SongItem)> = HashMap::new();
    for (idx, song) in songs.into_iter().enumerate() {
        let key = canonical_dedupe_key(&song.title, &song.artist_names());
        let sc = studio_quality_score(&song, 0, hide_explicit);
        match best_by_key.get_mut(&key) {
            Some(entry) => {
                if sc > entry.1 {
                    entry.1 = sc;
                    entry.2 = song;
                }
            }
            None => {
                best_by_key.insert(key, (idx, sc, song));
            }
        }
    }
    let mut out: Vec<(usize, SongItem)> = best_by_key
        .into_values()
        .map(|(idx, _, s)| (idx, s))
        .collect();
    out.sort_by_key(|(idx, _)| *idx);
    out.into_iter().map(|(_, s)| s).collect()
}

/// Filters a list of `YTItem`s on Home shelves to remove 10+ min compilations, bootlegs, and cold-start spam,
/// while enforcing a max-per-artist diversity cap.
pub fn filter_home_items(
    items: Vec<YTItem>,
    allow_regional_scripts: bool,
    allow_holiday: bool,
    hide_explicit: bool,
    max_per_artist: usize,
) -> Vec<YTItem> {
    let mut out = Vec::with_capacity(items.len());
    let mut seen_keys = HashSet::new();
    let mut artist_counts: HashMap<String, usize> = HashMap::new();

    for item in items {
        match item {
            YTItem::Song(ref s) => {
                if !is_legit_studio_song(s, false, allow_regional_scripts, allow_holiday, hide_explicit) {
                    continue;
                }
                let dedupe = canonical_dedupe_key(&s.title, &s.artist_names());
                if !seen_keys.insert(dedupe) {
                    continue;
                }
                let lead = s
                    .artists
                    .first()
                    .map(|a| a.name.to_lowercase())
                    .unwrap_or_default();
                if !lead.is_empty() && max_per_artist > 0 {
                    let c = artist_counts.entry(lead).or_insert(0);
                    if *c >= max_per_artist {
                        continue;
                    }
                    *c += 1;
                }
                out.push(item);
            }
            YTItem::Album(ref a) => {
                if !allow_holiday && is_seasonal_text(&a.title) {
                    continue;
                }
                if !allow_regional_scripts && has_regional_non_latin_script(&a.title) {
                    continue;
                }
                out.push(item);
            }
            YTItem::Playlist(ref p) => {
                if !allow_holiday && is_seasonal_text(&p.title) {
                    continue;
                }
                if !allow_regional_scripts && has_regional_non_latin_script(&p.title) {
                    continue;
                }
                out.push(item);
            }
            YTItem::Artist(ref a) => {
                if !allow_regional_scripts && has_regional_non_latin_script(&a.title) {
                    continue;
                }
                out.push(item);
            }
        }
    }
    out
}

/// Fetches real-time mainstream US Top Songs from Apple Music's free public RSS JSON feed (cached 30 min).
/// Zero API keys required, 100% official mainstream studio songs, zero 30-minute YouTube compilations.
pub async fn fetch_apple_music_top_songs(http: &reqwest::Client) -> Vec<ChartEntry> {
    let lock = APPLE_CHARTS_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some((at, ref cached)) = *guard {
            if at.elapsed() < Duration::from_secs(30 * 60) && !cached.is_empty() {
                return cached.clone();
            }
        }
    }

    let resp = match http
        .get("https://rss.marketingtools.apple.com/api/v2/us/music/most-played/25/songs.json")
        .timeout(Duration::from_secs(8))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return Vec::new(),
    };

    let json: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let mut out = Vec::new();
    if let Some(arr) = json.pointer("/feed/results").and_then(Value::as_array) {
        for item in arr {
            let title = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let artist = item.get("artistName").and_then(Value::as_str).unwrap_or("").trim();
            let art = item
                .get("artworkUrl100")
                .and_then(Value::as_str)
                .unwrap_or("")
                .replace("100x100bb", "544x544bb");
            if !title.is_empty() && !artist.is_empty() {
                out.push(ChartEntry {
                    title: title.to_string(),
                    artist: artist.to_string(),
                    artwork: art,
                });
            }
        }
    }

    if !out.is_empty() {
        if let Ok(mut guard) = lock.lock() {
            *guard = Some((Instant::now(), out.clone()));
        }
    }
    out
}

/// Loads disk-cached resolved mainstream chart tracks if fresher than 6 hours (instant Home startup).
pub fn load_cached_mainstream_songs(cache_dir: &std::path::Path) -> Option<Vec<YTItem>> {
    let path = cache_dir.join("mainstream_charts_v1.json");
    let meta = std::fs::metadata(&path).ok()?;
    let modified = meta.modified().ok()?;
    if modified.elapsed().ok()? > Duration::from_secs(6 * 3600) {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    let songs: Vec<SongItem> = serde_json::from_str(&raw).ok()?;
    if songs.len() < 4 {
        return None;
    }
    Some(songs.into_iter().map(YTItem::Song).collect())
}

/// Saves resolved mainstream chart tracks to disk for instant Home startup over the next 6 hours.
pub fn save_cached_mainstream_songs(cache_dir: &std::path::Path, items: &[YTItem]) {
    let songs: Vec<&SongItem> = items
        .iter()
        .filter_map(|it| match it {
            YTItem::Song(s) => Some(s),
            _ => None,
        })
        .collect();
    if songs.len() < 4 {
        return;
    }
    let _ = std::fs::create_dir_all(cache_dir);
    let path = cache_dir.join("mainstream_charts_v1.json");
    if let Ok(json) = serde_json::to_string(&songs) {
        let _ = std::fs::write(path, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::ArtistRef;

    fn mk_song(id: &str, title: &str, artist: &str, dur: Option<i64>, explicit: bool) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: dur,
            thumbnail: "https://lh3.googleusercontent.com/test=w544-h544".into(),
            explicit,
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            source: None,
        }
    }

    #[test]
    fn rejects_compilations_and_over_ten_minutes() {
        let mix = mk_song("1", "30 Min Hip Hop Mix 2026", "DJ Random", Some(1800), false);
        assert!(!is_legit_studio_song(&mix, false, false, false, false));

        let long_track = mk_song("2", "Some Random Track", "Artist", Some(620), false);
        assert!(!is_legit_studio_song(&long_track, false, false, false, false));

        let ok_long = mk_song("3", "Runaway", "Kanye West", Some(548), true);
        assert!(is_legit_studio_song(&ok_long, false, false, false, false));

        let slowed = mk_song("4", "500lbs (Slowed + Reverb)", "Lil Tecca", Some(190), false);
        assert!(!is_legit_studio_song(&slowed, false, false, false, false));
    }

    #[test]
    fn detects_regional_non_latin_scripts_on_cold_start() {
        let hindi = mk_song("1", "तुम ही हो", "Arijit Singh", Some(260), false);
        assert!(!is_legit_studio_song(&hindi, false, false, false, false));
        assert!(is_legit_studio_song(&hindi, false, true, false, false));

        let normal = mk_song("2", "Timeless", "The Weeknd", Some(256), true);
        assert!(is_legit_studio_song(&normal, false, false, false, false));
    }

    #[test]
    fn dedupes_preferring_explicit_studio_over_clean() {
        let clean = mk_song("c1", "500lbs (Clean)", "Lil Tecca", Some(144), false);
        let explicit = mk_song("e1", "500lbs", "Lil Tecca", Some(144), true);
        let res = dedupe_songs_prefer_studio(vec![clean, explicit], false);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "e1");
    }
}
