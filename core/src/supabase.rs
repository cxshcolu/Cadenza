// Supabase Auth (Google / Discord OAuth) and Opt-In Anonymized Telemetry Sync (PostgreSQL REST).
// Privacy & RA 10173 guarantees:
// - Telemetry is strictly opt-in (off by default).
// - Only salted SHA-256 pseudonymous user/install IDs + track metadata + playback duration + skip flag are sent.
// - No email addresses, names, or OAuth credentials ever enter the telemetry table.
// - Users can delete all synced telemetry rows for their hashed ID at any time.

use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const SUPABASE_OAUTH_PORT: u16 = 48272;
pub const SUPABASE_OAUTH_REDIRECT: &str = "http://127.0.0.1:48272/callback";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupabaseConfig {
    pub url: String,
    pub anon_key: String,
}

impl SupabaseConfig {
    pub fn resolved(url_pref: &str, anon_pref: &str) -> Option<Self> {
        let url = if !url_pref.trim().is_empty() {
            url_pref.trim().trim_end_matches('/').to_string()
        } else {
            option_env!("SUPABASE_URL")
                .map(str::to_string)
                .or_else(|| std::env::var("SUPABASE_URL").ok())
                .unwrap_or_default()
                .trim()
                .trim_end_matches('/')
                .to_string()
        };
        let anon_key = if !anon_pref.trim().is_empty() {
            anon_pref.trim().to_string()
        } else {
            option_env!("SUPABASE_ANON_KEY")
                .map(str::to_string)
                .or_else(|| std::env::var("SUPABASE_ANON_KEY").ok())
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        if url.is_empty() || anon_key.is_empty() {
            None
        } else {
            Some(Self { url, anon_key })
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthProfile {
    pub provider: String,
    pub id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

/// Pseudonymous telemetry payload sent to Supabase `rest/v1/listening_events` (zero PII).
#[derive(Clone, Debug, Serialize)]
pub struct TelemetryEvent {
    pub userid: String,
    pub track_id: String,
    pub track_title: String,
    pub artist_name: String,
    pub played_at_unix: i64,
    pub listened_sec: i64,
    pub duration_sec: Option<i64>,
    pub skipped: bool,
}

/// Generates a fresh random install UUID v4 for pseudonymous telemetry.
pub fn new_install_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Computes a salted SHA-256 hex digest for pseudonymous analytics IDs (RA 10173).
pub fn hash_pseudonymous_id(raw_id: &str) -> String {
    let salted = format!("cadenza-ra10173-v1:{}", raw_id.trim());
    let d = digest::digest(&digest::SHA256, salted.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in d.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Builds the Supabase Auth OAuth URL for Google or Discord sign-in.
pub fn oauth_authorize_url(cfg: &SupabaseConfig, provider: &str) -> String {
    format!(
        "{}/auth/v1/authorize?provider={}&redirect_to=http%3A%2F%2F127.0.0.1%3A{}%2Fcallback",
        cfg.url,
        provider.trim(),
        SUPABASE_OAUTH_PORT
    )
}

/// Optional Google Desktop OAuth Client ID (when set, Google's sign-in screen says "to continue to Cadenza" instead of the Supabase URL).
pub fn google_desktop_client_id() -> Option<String> {
    option_env!("GOOGLE_DESKTOP_CLIENT_ID")
        .map(str::to_string)
        .or_else(|| std::env::var("GOOGLE_DESKTOP_CLIENT_ID").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn google_desktop_client_secret() -> Option<String> {
    option_env!("GOOGLE_DESKTOP_CLIENT_SECRET")
        .map(str::to_string)
        .or_else(|| std::env::var("GOOGLE_DESKTOP_CLIENT_SECRET").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Builds a direct Google Desktop OAuth URL (displays "to continue to Cadenza" on Google's account chooser).
pub fn google_desktop_authorize_url(client_id: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri=http%3A%2F%2F127.0.0.1%3A{}%2Fcallback&response_type=code&scope=openid%20profile%20email&prompt=select_account",
        client_id.trim(),
        SUPABASE_OAUTH_PORT
    )
}

/// Exchanges a direct Google Desktop OAuth authorization code for profile info and optionally registers the ID token with Supabase Auth.
pub async fn exchange_google_desktop_code(
    http: &reqwest::Client,
    cfg: Option<&SupabaseConfig>,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
) -> Result<OAuthProfile, String> {
    let mut form: Vec<(&str, &str)> = vec![
        ("code", code),
        ("client_id", client_id),
        ("redirect_uri", SUPABASE_OAUTH_REDIRECT),
        ("grant_type", "authorization_code"),
    ];
    if let Some(sec) = client_secret.filter(|s| !s.is_empty()) {
        form.push(("client_secret", sec));
    }
    let tok_resp = http
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Couldn't reach Google to complete sign-in.".to_string())?;
    if !tok_resp.status().is_success() {
        return Err("Google rejected the sign-in code. Try again.".into());
    }
    let tok_json: Value = tok_resp.json().await.map_err(|_| "Unexpected response from Google.".to_string())?;
    let access_token = tok_json
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // If Supabase is configured and Google returned an id_token, sync the session with Supabase Auth too
    if let (Some(sb), Some(id_token)) = (cfg, tok_json.get("id_token").and_then(Value::as_str)) {
        let mut req = http
            .post(format!("{}/auth/v1/token?grant_type=id_token", sb.url))
            .header("apikey", &sb.anon_key)
            .header("Content-Type", "application/json")
            .json(&serde_json::json!({ "provider": "google", "id_token": id_token }))
            .timeout(Duration::from_secs(10));
        if sb.anon_key.starts_with("eyJ") {
            req = req.header("Authorization", format!("Bearer {}", sb.anon_key));
        }
        let _ = req.send().await;
    }

    let info_resp = http
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .header("Authorization", format!("Bearer {access_token}"))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Couldn't fetch your Google profile.".to_string())?;
    let info: Value = info_resp.json().await.map_err(|_| "Unexpected Google profile reply.".to_string())?;
    let id = info.get("sub").and_then(Value::as_str).unwrap_or("google-user").to_string();
    let display_name = info
        .get("name")
        .or_else(|| info.get("given_name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Listener")
        .to_string();
    let avatar_url = info
        .get("picture")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Ok(OAuthProfile {
        provider: "google".to_string(),
        id,
        display_name,
        avatar_url,
    })
}

/// Fetches the authenticated user's display name and avatar from Supabase Auth (never stored in telemetry).
pub async fn fetch_supabase_user(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    access_token: &str,
    provider: &str,
) -> Result<OAuthProfile, String> {
    let resp = http
        .get(format!("{}/auth/v1/user", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Authorization", format!("Bearer {}", access_token.trim()))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Couldn't reach the sign-in service. Try again.".to_string())?;
    if !resp.status().is_success() {
        return Err("Sign-in session expired. Try again.".into());
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected sign-in response. Try again.".to_string())?;
    let id = val.get("id").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if id.is_empty() {
        return Err("Couldn't read user ID from sign-in response.".into());
    }
    let meta = val.get("user_metadata").unwrap_or(&Value::Null);
    let display_name = meta
        .get("full_name")
        .or_else(|| meta.get("name"))
        .or_else(|| meta.get("custom_claims").and_then(|c| c.get("global_name")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Listener")
        .to_string();
    let avatar_url = meta
        .get("avatar_url")
        .or_else(|| meta.get("picture"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(OAuthProfile {
        provider: provider.to_string(),
        id,
        display_name,
        avatar_url,
    })
}

/// Resolves or creates a persistent Guest ID (`GCD-1`, `GCD-2`, ...) for this device.
pub async fn resolve_guest_id(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    install_uuid: &str,
) -> Result<String, String> {
    let mut req = http
        .post(format!("{}/rest/v1/rpc/resolve_guest_id", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({ "p_install_uuid": install_uuid }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Guest ID lookup failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Guest ID RPC returned HTTP {code}: {body}"));
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected Guest ID reply".to_string())?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Empty Guest ID".to_string())
}

/// Atomic sign-in for a single provider (`"discord"` or `"google"`): returns existing `CD-N` or creates a new one (advisory-locked, zero duplicates).
pub async fn sign_in_provider(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    provider: &str,
    provider_user_id: &str,
) -> Result<String, String> {
    let pid = provider_user_id.trim();
    if pid.is_empty() {
        return Err("Empty provider user ID".to_string());
    }
    let mut req = http
        .post(format!("{}/rest/v1/rpc/sign_in_provider", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "p_provider": provider.trim(),
            "p_provider_user_id": pid
        }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Sign-in RPC failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("sign_in_provider returned HTTP {code}: {body}"));
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected sign-in reply".to_string())?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Empty Cadenza ID".to_string())
}

/// Atomically binds a second login provider (`"discord"` or `"google"`) to an existing `CD-N` account.
/// Returns `Err("CONFLICT: ...")` if that provider login already belongs to a different Cadenza ID.
pub async fn bind_provider(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    provider: &str,
    provider_user_id: &str,
) -> Result<String, String> {
    let uid = userid.trim();
    let pid = provider_user_id.trim();
    if uid.is_empty() || pid.is_empty() {
        return Err("Missing userid or provider user ID".to_string());
    }
    let mut req = http
        .post(format!("{}/rest/v1/rpc/bind_provider", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "p_userid": uid,
            "p_provider": provider.trim(),
            "p_provider_user_id": pid
        }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Bind RPC failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("bind_provider returned HTTP {code}: {body}"));
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected bind reply".to_string())?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Empty Cadenza ID".to_string())
}

/// Resolves, links, or creates a permanent Registered Cadenza ID (`CD-1`, `CD-2`, ...) shared across Discord & Google logins.
pub async fn resolve_account_id(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    discord_id: Option<&str>,
    google_id: Option<&str>,
) -> Result<String, String> {
    let dc = discord_id.map(str::trim).filter(|s| !s.is_empty());
    let gg = google_id.map(str::trim).filter(|s| !s.is_empty());
    if dc.is_none() && gg.is_none() {
        return Err("No provider ID supplied".to_string());
    }
    let mut req = http
        .post(format!("{}/rest/v1/rpc/resolve_account_id", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "p_discord_id": dc,
            "p_google_id": gg
        }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Account ID lookup failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        // If RPC function is missing (404 / PGRST202), fall back to direct REST lookup on cadenza_accounts
        if code == 404 || body.contains("PGRST202") {
            if let Ok(uid) = resolve_account_id_direct(http, cfg, dc, gg).await {
                return Ok(uid);
            }
        }
        return Err(format!("Account ID RPC returned HTTP {code}: {body}"));
    }
    let val: Value = resp.json().await.map_err(|_| "Unexpected Account ID reply".to_string())?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Empty Account ID".to_string())
}

// Direct table fallback if `resolve_account_id` RPC isn't installed in Supabase yet
async fn resolve_account_id_direct(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    discord_id: Option<&str>,
    google_id: Option<&str>,
) -> Result<String, String> {
    let mut query: Vec<(&str, String)> = vec![("select", "userid,discord_id,google_id".to_string()), ("limit", "2".to_string())];
    match (discord_id, google_id) {
        (Some(d), Some(g)) => query.push(("or", format!("(discord_id.eq.{d},google_id.eq.{g})"))),
        (Some(d), None) => query.push(("discord_id", format!("eq.{d}"))),
        (None, Some(g)) => query.push(("google_id", format!("eq.{g}"))),
        (None, None) => return Err("No provider ID".to_string()),
    }
    let mut req = http
        .get(format!("{}/rest/v1/cadenza_accounts", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&query)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Direct account lookup failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Direct account lookup HTTP {}", resp.status().as_u16()));
    }
    let rows: Vec<Value> = resp.json().await.map_err(|_| "Direct account decode failed".to_string())?;
    if rows.len() > 1 {
        return Err("CONFLICT: providers belong to different accounts".to_string());
    }
    if let Some(row) = rows.first() {
        if let Some(uid) = row.get("userid").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            // Link the second provider if missing on this row
            let mut patch = serde_json::Map::new();
            if let Some(d) = discord_id {
                if row.get("discord_id").and_then(Value::as_str).unwrap_or("").is_empty() {
                    patch.insert("discord_id".into(), Value::String(d.to_string()));
                }
            }
            if let Some(g) = google_id {
                if row.get("google_id").and_then(Value::as_str).unwrap_or("").is_empty() {
                    patch.insert("google_id".into(), Value::String(g.to_string()));
                }
            }
            if !patch.is_empty() {
                let mut preq = http
                    .patch(format!("{}/rest/v1/cadenza_accounts?userid=eq.{uid}", cfg.url))
                    .header("apikey", &cfg.anon_key)
                    .header("Content-Type", "application/json")
                    .json(&Value::Object(patch))
                    .timeout(Duration::from_secs(10));
                if cfg.anon_key.starts_with("eyJ") {
                    preq = preq.header("Authorization", format!("Bearer {}", cfg.anon_key));
                }
                let _ = preq.send().await;
            }
            return Ok(uid.to_string());
        }
    }
    Err("No matching account row".to_string())
}

/// Inserts a single pseudonymous play/skip event into Supabase PostgreSQL via PostgREST.
pub async fn send_telemetry_event(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    event: &TelemetryEvent,
) -> Result<(), String> {
    let mut req = http
        .post(format!("{}/rest/v1/listening_events", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "return=minimal")
        .json(event)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Supabase telemetry sync failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Supabase telemetry returned HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

/// Deletes all synced telemetry rows for a listener's userid (RA 10173 right to erasure).
pub async fn delete_telemetry_data(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<(), String> {
    let mut req = http
        .delete(format!(
            "{}/rest/v1/listening_events?userid=eq.{}",
            cfg.url, userid
        ))
        .header("apikey", &cfg.anon_key)
        .timeout(Duration::from_secs(15));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|_| "Couldn't reach the server to delete telemetry data.".to_string())?;
    if !resp.status().is_success() {
        return Err("Couldn't delete telemetry data right now. Try again.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pseudonymous_hash_is_deterministic_and_64_hex_chars() {
        let h1 = hash_pseudonymous_id("install-uuid-123");
        let h2 = hash_pseudonymous_id("install-uuid-123");
        let h3 = hash_pseudonymous_id("install-uuid-456");
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }
}

/// A cloud-synced playlist row stored in Supabase `user_playlists`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloudPlaylist {
    pub id: String,
    pub userid: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub songs_json: Vec<crate::youtube::models::SongItem>,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

/// A cloud-synced liked song row stored in Supabase `user_liked_songs`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloudLikedSong {
    pub userid: String,
    pub song_id: String,
    pub song_json: crate::youtube::models::SongItem,
    #[serde(default)]
    pub liked_at: i64,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

/// Unbinds a provider (`"discord"` or `"google"`) from a registered `CD-*` account in Supabase.
pub async fn unbind_account_provider(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    provider: &str,
) -> Result<(), String> {
    let mut req = http
        .post(format!("{}/rest/v1/rpc/unbind_provider", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({ "p_userid": userid, "p_provider": provider }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Unbind failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("unbind_provider returned HTTP {code}: {body}"));
    }
    Ok(())
}

/// Fetches all non-deleted cloud playlists for a registered `CD-*` account.
pub async fn fetch_cloud_playlists(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<Vec<CloudPlaylist>, String> {
    let mut req = http
        .get(format!("{}/rest/v1/user_playlists", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("deleted_at", "is.null".to_string()),
            ("select", "id,userid,name,description,is_pinned,cover,songs_json,deleted_at".to_string()),
        ])
        .timeout(Duration::from_secs(12));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Playlist sync failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Playlist sync returned HTTP {code}: {body}"));
    }
    resp.json::<Vec<CloudPlaylist>>().await.map_err(|e| format!("Playlist decode failed: {e}"))
}

/// Upserts a playlist into Supabase `user_playlists` for a `CD-*` account.
pub async fn upsert_cloud_playlist(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    pl: &CloudPlaylist,
) -> Result<(), String> {
    let mut req = http
        .post(format!("{}/rest/v1/user_playlists?on_conflict=id", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(pl)
        .timeout(Duration::from_secs(12));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Playlist push failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Playlist push returned HTTP {}: {}", status.as_u16(), body));
    }
    Ok(())
}

/// Soft-deletes a playlist in Supabase `user_playlists` so it stays deleted across devices.
pub async fn delete_cloud_playlist(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    playlist_id: &str,
) -> Result<(), String> {
    let now = chrono::Utc::now().to_rfc3339();
    let mut req = http
        .patch(format!("{}/rest/v1/user_playlists", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .query(&[("id", format!("eq.{playlist_id}")), ("userid", format!("eq.{userid}"))])
        .json(&serde_json::json!({ "deleted_at": now }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Playlist delete failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Playlist delete returned HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

/// Fetches all non-deleted cloud liked songs for a registered `CD-*` account.
pub async fn fetch_cloud_liked(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<Vec<CloudLikedSong>, String> {
    let mut req = http
        .get(format!("{}/rest/v1/user_liked_songs", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("deleted_at", "is.null".to_string()),
            ("select", "userid,song_id,song_json,liked_at,deleted_at".to_string()),
        ])
        .timeout(Duration::from_secs(12));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Liked sync failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Liked sync returned HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Vec<CloudLikedSong>>().await.map_err(|e| format!("Liked decode failed: {e}"))
}

/// Upserts or soft-deletes a liked song in Supabase `user_liked_songs`.
pub async fn sync_cloud_like(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    song: &crate::youtube::models::SongItem,
    liked: bool,
) -> Result<(), String> {
    let now_iso = chrono::Utc::now().to_rfc3339();
    let row = serde_json::json!({
        "userid": userid,
        "song_id": song.id,
        "song_json": song,
        "liked_at": chrono::Utc::now().timestamp_millis(),
        "deleted_at": if liked { serde_json::Value::Null } else { serde_json::Value::String(now_iso) },
    });
    let mut req = http
        .post(format!("{}/rest/v1/user_liked_songs?on_conflict=userid,song_id", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(&row)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Like sync failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Like sync returned HTTP {}: {}", status.as_u16(), body));
    }
    Ok(())
}
