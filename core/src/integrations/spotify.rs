// Spotify integration for Cadenza:
// - Phase 1: Instant public Spotify link import (playlist / album / track) with zero login required.
// - Phase 2: OAuth 2.0 PKCE account connect to browse & import private playlists and Liked Songs.
// - Smart Track Matcher: scores YouTube Music candidates by title, artist, duration, and variant penalties.

use crate::youtube::innertube::InnerTube;
use crate::youtube::models::{SongItem, YTItem};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const OAUTH_PORT: u16 = 48273;
pub const OAUTH_REDIRECT: &str = "http://127.0.0.1:48273/callback";
pub const SCOPES: &str = "playlist-read-private playlist-read-collaborative user-library-read";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpotifyLink {
    Playlist(String),
    Album(String),
    Track(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpotifyTrack {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_sec: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyPlaylist {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub track_count: usize,
}

#[derive(Clone, Debug)]
pub struct SpotifyCollection {
    pub name: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub tracks: Vec<SpotifyTrack>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyUser {
    pub id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_unix: i64,
}

/// Build-time or env Spotify Client ID (PKCE public client — no secret required).
pub fn default_client_id() -> String {
    option_env!("SPOTIFY_CLIENT_ID")
        .map(str::to_string)
        .or_else(|| std::env::var("SPOTIFY_CLIENT_ID").ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Parses an `open.spotify.com` URL (including `/intl-xx/` prefixes) or `spotify:` URI.
pub fn parse_spotify_link(raw: &str) -> Option<SpotifyLink> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("spotify:") {
        let mut parts = rest.split(':');
        let kind = parts.next()?;
        let id = parts.next()?.trim();
        if id.is_empty() {
            return None;
        }
        return match kind {
            "playlist" => Some(SpotifyLink::Playlist(id.to_string())),
            "album" => Some(SpotifyLink::Album(id.to_string())),
            "track" => Some(SpotifyLink::Track(id.to_string())),
            _ => None,
        };
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    if !host.ends_with("spotify.com") {
        return None;
    }
    let segs: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    // Skip optional `/intl-xx` or `/embed` or `/user/<name>` prefixes
    let mut i = 0;
    while i + 1 < segs.len() {
        match segs[i] {
            "playlist" => return Some(SpotifyLink::Playlist(segs[i + 1].to_string())),
            "album" => return Some(SpotifyLink::Album(segs[i + 1].to_string())),
            "track" => return Some(SpotifyLink::Track(segs[i + 1].to_string())),
            _ => i += 1,
        }
    }
    None
}

/// Generates a PKCE `(code_verifier, code_challenge)` S256 pair.
pub fn generate_pkce() -> (String, String) {
    let verifier = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let hashed = digest::digest(&digest::SHA256, verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(hashed.as_ref());
    (verifier, challenge)
}

/// Builds the Spotify OAuth 2.0 PKCE authorize URL.
pub fn authorize_url(client_id: &str, challenge: &str) -> String {
    let mut u = url::Url::parse("https://accounts.spotify.com/authorize").expect("valid spotify url");
    u.query_pairs_mut()
        .append_pair("client_id", client_id.trim())
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", OAUTH_REDIRECT)
        .append_pair("scope", SCOPES)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", challenge)
        .append_pair("show_dialog", "true");
    u.into()
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Exchanges a PKCE authorization code for Spotify access + refresh tokens.
pub async fn exchange_code(
    http: &reqwest::Client,
    client_id: &str,
    code: &str,
    verifier: &str,
) -> Result<SpotifyTokens, String> {
    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", OAUTH_REDIRECT),
            ("client_id", client_id.trim()),
            ("code_verifier", verifier),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Spotify ({e})."))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Spotify rejected sign-in (HTTP {code}): {body}"));
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected response from Spotify.".to_string())?;
    let access_token = val
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Spotify returned an empty access token.".to_string())?
        .to_string();
    let refresh_token = val.get("refresh_token").and_then(Value::as_str).map(str::to_string);
    let expires_in = val.get("expires_in").and_then(Value::as_i64).unwrap_or(3600);
    Ok(SpotifyTokens {
        access_token,
        refresh_token,
        expires_at_unix: now_unix() + expires_in - 60,
    })
}

/// Refreshes an expired Spotify PKCE access token.
pub async fn refresh_access_token(
    http: &reqwest::Client,
    client_id: &str,
    refresh_token: &str,
) -> Result<SpotifyTokens, String> {
    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.trim()),
            ("client_id", client_id.trim()),
        ])
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Couldn't refresh Spotify session ({e})."))?;
    if !resp.status().is_success() {
        return Err("Spotify session expired. Please reconnect Spotify.".into());
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected Spotify refresh reply.".to_string())?;
    let access_token = val
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Spotify refresh returned empty token.".to_string())?
        .to_string();
    let next_refresh = val
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| Some(refresh_token.to_string()));
    let expires_in = val.get("expires_in").and_then(Value::as_i64).unwrap_or(3600);
    Ok(SpotifyTokens {
        access_token,
        refresh_token: next_refresh,
        expires_at_unix: now_unix() + expires_in - 60,
    })
}

/// Fetches the connected Spotify user's profile.
pub async fn fetch_me(http: &reqwest::Client, access_token: &str) -> Result<SpotifyUser, String> {
    let resp = http
        .get("https://api.spotify.com/v1/me")
        .header("Authorization", format!("Bearer {access_token}"))
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Spotify profile ({e})."))?;
    if !resp.status().is_success() {
        return Err(format!("Spotify profile returned HTTP {}.", resp.status().as_u16()));
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected Spotify profile response.".to_string())?;
    let id = val.get("id").and_then(Value::as_str).unwrap_or("spotify-user").to_string();
    let display_name = val
        .get("display_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_string();
    let avatar_url = val
        .get("images")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|img| img.get("url"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(SpotifyUser { id, display_name, avatar_url })
}

/// Lists the connected user's Spotify playlists (up to 100).
pub async fn fetch_user_playlists(http: &reqwest::Client, access_token: &str) -> Result<Vec<SpotifyPlaylist>, String> {
    let mut out = Vec::new();
    let mut next_url = Some("https://api.spotify.com/v1/me/playlists?limit=50".to_string());
    while let Some(url) = next_url {
        if out.len() >= 100 {
            break;
        }
        let resp = http
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("Couldn't load Spotify playlists ({e})."))?;
        if !resp.status().is_success() {
            return Err(format!("Spotify playlists returned HTTP {}.", resp.status().as_u16()));
        }
        let val: Value = resp.json().await.map_err(|_| "Unexpected Spotify playlists reply.".to_string())?;
        if let Some(items) = val.get("items").and_then(Value::as_array) {
            for item in items {
                let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
                let name = item.get("name").and_then(Value::as_str).unwrap_or("Untitled Playlist").to_string();
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let cover_url = item
                    .get("images")
                    .and_then(Value::as_array)
                    .and_then(|imgs| imgs.first())
                    .and_then(|img| img.get("url"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let track_count = item
                    .get("tracks")
                    .and_then(|t| t.get("total"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                out.push(SpotifyPlaylist { id: id.to_string(), name, description, cover_url, track_count });
            }
        }
        next_url = val.get("next").and_then(Value::as_str).map(str::to_string);
    }
    Ok(out)
}

/// Fetches a playlist's tracks via the Spotify Web API (supports private & collaborative playlists, up to 200 tracks).
pub async fn fetch_playlist_tracks(
    http: &reqwest::Client,
    access_token: &str,
    playlist_id: &str,
) -> Result<SpotifyCollection, String> {
    let meta_resp = http
        .get(format!("https://api.spotify.com/v1/playlists/{playlist_id}?fields=name,description,images"))
        .header("Authorization", format!("Bearer {access_token}"))
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Couldn't read Spotify playlist ({e})."))?;
    if !meta_resp.status().is_success() {
        return Err(format!("Spotify playlist returned HTTP {}.", meta_resp.status().as_u16()));
    }
    let meta: Value = meta_resp.json().await.map_err(|_| "Unexpected Spotify playlist metadata.".to_string())?;
    let name = meta.get("name").and_then(Value::as_str).unwrap_or("Spotify Playlist").to_string();
    let description = meta
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let cover_url = meta
        .get("images")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|img| img.get("url"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let mut tracks = Vec::new();
    let mut next_url = Some(format!(
        "https://api.spotify.com/v1/playlists/{playlist_id}/tracks?limit=100&fields=items(track(name,duration_ms,artists(name),album(name))),next"
    ));
    while let Some(url) = next_url {
        if tracks.len() >= 200 {
            break;
        }
        let resp = http
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("Couldn't fetch Spotify tracks ({e})."))?;
        if !resp.status().is_success() {
            return Err(format!("Spotify tracks returned HTTP {}.", resp.status().as_u16()));
        }
        let val: Value = resp.json().await.map_err(|_| "Unexpected Spotify tracks reply.".to_string())?;
        if let Some(items) = val.get("items").and_then(Value::as_array) {
            for item in items {
                if let Some(tr) = parse_api_track(item.get("track").unwrap_or(&Value::Null)) {
                    tracks.push(tr);
                }
            }
        }
        next_url = val.get("next").and_then(Value::as_str).map(str::to_string);
    }
    Ok(SpotifyCollection { name, description, cover_url, tracks })
}

/// Fetches the user's Spotify Liked Songs (up to 200 most recent).
pub async fn fetch_liked_tracks(http: &reqwest::Client, access_token: &str) -> Result<Vec<SpotifyTrack>, String> {
    let mut tracks = Vec::new();
    let mut next_url = Some("https://api.spotify.com/v1/me/tracks?limit=50".to_string());
    while let Some(url) = next_url {
        if tracks.len() >= 200 {
            break;
        }
        let resp = http
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("Couldn't fetch Spotify Liked Songs ({e})."))?;
        if !resp.status().is_success() {
            return Err(format!("Spotify Liked Songs returned HTTP {}.", resp.status().as_u16()));
        }
        let val: Value = resp.json().await.map_err(|_| "Unexpected Spotify Liked Songs reply.".to_string())?;
        if let Some(items) = val.get("items").and_then(Value::as_array) {
            for item in items {
                if let Some(tr) = parse_api_track(item.get("track").unwrap_or(&Value::Null)) {
                    tracks.push(tr);
                }
            }
        }
        next_url = val.get("next").and_then(Value::as_str).map(str::to_string);
    }
    Ok(tracks)
}

fn parse_api_track(track: &Value) -> Option<SpotifyTrack> {
    let title = track.get("name").and_then(Value::as_str)?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let artists: Vec<String> = track
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let album = track
        .get("album")
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let duration_sec = track.get("duration_ms").and_then(Value::as_i64).map(|ms| (ms + 500) / 1000);
    Some(SpotifyTrack { title, artists, album, duration_sec })
}

/// Phase 1: Fetches public Spotify playlist, album, or track metadata directly from Spotify's public embed page (zero login needed).
pub async fn fetch_public_link(http: &reqwest::Client, link: &SpotifyLink) -> Result<SpotifyCollection, String> {
    let (kind, id) = match link {
        SpotifyLink::Playlist(id) => ("playlist", id.as_str()),
        SpotifyLink::Album(id) => ("album", id.as_str()),
        SpotifyLink::Track(id) => ("track", id.as_str()),
    };
    let embed_url = format!("https://open.spotify.com/embed/{kind}/{id}");
    let html = http
        .get(&embed_url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Spotify ({e})."))?
        .error_for_status()
        .map_err(|_| "That Spotify link isn't publicly accessible (it may be private). Connect Spotify to import private playlists.".to_string())?
        .text()
        .await
        .map_err(|_| "Couldn't read the Spotify page.".to_string())?;

    let marker = r#"id="__NEXT_DATA__""#;
    let pos = html
        .find(marker)
        .ok_or_else(|| "Couldn't find track data in that Spotify link.".to_string())?;
    let after = &html[pos..];
    let gt = after.find('>').ok_or_else(|| "Malformed Spotify embed page.".to_string())?;
    let json_start = &after[gt + 1..];
    let end = json_start
        .find("</script>")
        .ok_or_else(|| "Malformed Spotify embed script.".to_string())?;
    let root: Value = serde_json::from_str(&json_start[..end])
        .map_err(|_| "Couldn't parse Spotify track list.".to_string())?;

    let entity = root
        .pointer("/props/pageProps/state/data/entity")
        .ok_or_else(|| "No playlist or track data found in that Spotify link.".to_string())?;

    let name = entity
        .get("name")
        .or_else(|| entity.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Spotify Import")
        .trim()
        .to_string();
    let cover_url = entity
        .pointer("/visualIdentity/image/0/url")
        .or_else(|| entity.pointer("/coverArt/sources/0/url"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let mut tracks = Vec::new();
    if matches!(link, SpotifyLink::Track(_)) {
        let artists: Vec<String> = entity
            .get("artists")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(Value::as_str))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let duration_sec = entity.get("duration").and_then(Value::as_i64).map(|ms| (ms + 500) / 1000);
        tracks.push(SpotifyTrack { title: name.clone(), artists, album: None, duration_sec });
    } else if let Some(list) = entity.get("trackList").and_then(Value::as_array) {
        for item in list {
            let Some(title) = item.get("title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let artists: Vec<String> = item
                .get("subtitle")
                .and_then(Value::as_str)
                .map(|sub| {
                    sub.split(',')
                        .map(|s| s.replace('\u{a0}', " ").trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let duration_sec = item.get("duration").and_then(Value::as_i64).map(|ms| (ms + 500) / 1000);
            tracks.push(SpotifyTrack { title: title.to_string(), artists, album: None, duration_sec });
        }
    }

    if tracks.is_empty() {
        return Err("No playable tracks were found in that Spotify link.".into());
    }
    Ok(SpotifyCollection { name, description: None, cover_url, tracks })
}

/// Matches a Spotify track to the best studio SongItem on YouTube Music using title, artist, duration, and variant scoring.
pub async fn match_track(innertube: &InnerTube, track: &SpotifyTrack) -> Option<SongItem> {
    let primary_artist = track.artists.first().map(String::as_str).unwrap_or("");
    let query = if primary_artist.is_empty() {
        track.title.clone()
    } else {
        format!("{} {}", track.title, primary_artist)
    };
    let page = innertube.search(&query, "songs").await.ok()?;
    let target_title = normalize_cmp(&track.title);
    let target_artists: Vec<String> = track.artists.iter().map(|a| normalize_cmp(a)).filter(|s| !s.is_empty()).collect();

    const UNWANTED: [&str; 9] = ["sped up", "slowed", "nightcore", "8d", "karaoke", "instrumental", "live", "remix", "cover"];

    let mut best: Option<(i32, SongItem)> = None;
    for item in page.items.into_iter().take(8) {
        let YTItem::Song(song) = item else { continue };
        if song.id.is_empty() {
            continue;
        }
        let cand_title = normalize_cmp(&song.title);
        let cand_artist = normalize_cmp(&song.artist_names());
        let mut score = 0i32;

        if cand_title == target_title {
            score += 45;
        } else if cand_title.contains(&target_title) || target_title.contains(&cand_title) {
            score += 28;
        }

        if target_artists.iter().any(|a| cand_artist.contains(a) || a.contains(&cand_artist)) {
            score += 38;
        }

        if let (Some(want), Some(got)) = (track.duration_sec, song.duration) {
            let diff = (want - got).abs();
            if diff <= 3 {
                score += 28;
            } else if diff <= 7 {
                score += 16;
            } else if diff <= 15 {
                score += 6;
            } else if diff > 35 {
                score -= 22;
            }
        }

        for kw in UNWANTED {
            if cand_title.contains(kw) && !target_title.contains(kw) {
                score -= 30;
            }
        }

        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, song));
        }
    }
    best.map(|(_, s)| s)
}

/// Parses an Exportify `.csv` export (RFC-4180 CSV with UTF-8 BOM & quoted commas) into a SpotifyCollection.
pub fn parse_exportify_csv(file_stem: &str, content: &str) -> Result<SpotifyCollection, String> {
    let text = content.strip_prefix('\u{feff}').unwrap_or(content);
    let rows = parse_csv_rows(text);
    if rows.len() < 2 {
        return Err("That CSV file has no tracks.".into());
    }
    let headers: Vec<String> = rows[0].iter().map(|h| h.trim().to_lowercase()).collect();
    let col = |candidates: &[&str]| -> Option<usize> {
        candidates.iter().find_map(|c| headers.iter().position(|h| h == c))
    };
    let title_idx = col(&["track name", "title", "name", "song"])
        .ok_or_else(|| "Couldn't find a 'Track Name' column in that CSV. Export it from exportify.net.".to_string())?;
    let artist_idx = col(&["artist name(s)", "artist name", "artists", "artist"]);
    let album_idx = col(&["album name", "album"]);
    let dur_idx = col(&["duration (ms)", "duration_ms", "duration"]);

    let mut tracks = Vec::new();
    for row in rows.iter().skip(1) {
        let Some(raw_title) = row.get(title_idx).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let artists: Vec<String> = artist_idx
            .and_then(|i| row.get(i))
            .map(|s| {
                s.split([',', ';'])
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let album = album_idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let duration_sec = dur_idx
            .and_then(|i| row.get(i))
            .and_then(|s| s.trim().parse::<i64>().ok())
            .map(|v| if v > 10_000 { (v + 500) / 1000 } else { v });
        tracks.push(SpotifyTrack { title: raw_title.to_string(), artists, album, duration_sec });
    }
    if tracks.is_empty() {
        return Err("No tracks were found in that CSV file.".into());
    }
    let clean_name = file_stem.replace(['_', '-'], " ").trim().to_string();
    let name = if clean_name.is_empty() { "Spotify Import".to_string() } else { clean_name };
    Ok(SpotifyCollection { name, description: None, cover_url: None, tracks })
}

/// Parses Spotify's official `YourLibrary.json` or `Playlist1.json` data export.
pub fn parse_spotify_json(file_stem: &str, content: &str) -> Result<Vec<SpotifyCollection>, String> {
    let val: Value = serde_json::from_str(content).map_err(|_| "Couldn't read that JSON file.".to_string())?;
    let mut out = Vec::new();

    // Format 1: Spotify `Playlist1.json` -> { "playlists": [ { "name": ..., "items": [ { "track": { "trackName", "artistName", "albumName" } } ] } ] }
    if let Some(playlists) = val.get("playlists").and_then(Value::as_array) {
        for pl in playlists {
            let name = pl.get("name").and_then(Value::as_str).unwrap_or("Spotify Playlist").trim().to_string();
            let description = pl.get("description").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
            let mut tracks = Vec::new();
            if let Some(items) = pl.get("items").and_then(Value::as_array) {
                for item in items {
                    let tr = item.get("track").unwrap_or(item);
                    let Some(title) = tr.get("trackName").or_else(|| tr.get("track")).or_else(|| tr.get("name")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                        continue;
                    };
                    let artists = tr
                        .get("artistName")
                        .or_else(|| tr.get("artist"))
                        .and_then(Value::as_str)
                        .map(|a| vec![a.trim().to_string()])
                        .unwrap_or_default();
                    let album = tr.get("albumName").or_else(|| tr.get("album")).and_then(Value::as_str).map(|s| s.trim().to_string());
                    tracks.push(SpotifyTrack { title: title.to_string(), artists, album, duration_sec: None });
                }
            }
            if !tracks.is_empty() {
                out.push(SpotifyCollection { name, description, cover_url: None, tracks });
            }
        }
    }

    // Format 2: Spotify `YourLibrary.json` -> { "tracks": [ { "artist": ..., "album": ..., "track": ... } ] }
    if out.is_empty() {
        if let Some(arr) = val.get("tracks").and_then(Value::as_array) {
            let mut tracks = Vec::new();
            for tr in arr {
                let Some(title) = tr.get("track").or_else(|| tr.get("trackName")).or_else(|| tr.get("name")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let artists = tr
                    .get("artist")
                    .or_else(|| tr.get("artistName"))
                    .and_then(Value::as_str)
                    .map(|a| vec![a.trim().to_string()])
                    .unwrap_or_default();
                let album = tr.get("album").or_else(|| tr.get("albumName")).and_then(Value::as_str).map(|s| s.trim().to_string());
                tracks.push(SpotifyTrack { title: title.to_string(), artists, album, duration_sec: None });
            }
            if !tracks.is_empty() {
                let name = if file_stem.to_lowercase().contains("library") {
                    "Spotify Liked Songs".to_string()
                } else {
                    file_stem.replace(['_', '-'], " ")
                };
                out.push(SpotifyCollection { name, description: None, cover_url: None, tracks });
            }
        }
    }

    if out.is_empty() {
        return Err("No playlists or tracks found in that JSON file.".into());
    }
    Ok(out)
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    if row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => field.push(ch),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|c| !c.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn normalize_cmp(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c.is_whitespace() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spotify_urls_and_uris() {
        assert_eq!(
            parse_spotify_link("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc"),
            Some(SpotifyLink::Playlist("37i9dQZF1DXcBWIGoYBM5M".into()))
        );
        assert_eq!(
            parse_spotify_link("https://open.spotify.com/intl-en/track/4cOdK2wGLETKBW3PvgPWqT"),
            Some(SpotifyLink::Track("4cOdK2wGLETKBW3PvgPWqT".into()))
        );
        assert_eq!(
            parse_spotify_link("spotify:album:1DFixLWuPkv3KT3TnV35m3"),
            Some(SpotifyLink::Album("1DFixLWuPkv3KT3TnV35m3".into()))
        );
    }
}
