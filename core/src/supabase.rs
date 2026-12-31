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
pub const DEFAULT_SUPABASE_URL: &str = "https://thukoekyxdviyxwtwlvw.supabase.co";
pub const DEFAULT_SUPABASE_ANON_KEY: &str = "sb_publishable_iOItuLYUXSVo52GAS2XLUA_NCbTIJ_v";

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
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_SUPABASE_URL.to_string())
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
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_SUPABASE_ANON_KEY.to_string())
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

/// Identifies the platform this Cadenza build is running on: `"android"`, `"ios"`, or `"desktop"`.
pub fn current_platform() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "desktop"
    }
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

pub fn google_desktop_authorize_url(client_id: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri=http%3A%2F%2F127.0.0.1%3A{}%2Fcallback&response_type=code&scope=openid%20profile%20email&prompt=select_account",
        client_id.trim(),
        SUPABASE_OAUTH_PORT
    )
}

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
    // Retry on transient network errors (Android suspends background sockets while Chrome is in foreground during OAuth)
    let mut tok_resp = None;
    let mut last_err = String::new();
    for attempt in 0..6u64 {
        match http
            .post("https://oauth2.googleapis.com/token")
            .form(&form)
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(r) => {
                tok_resp = Some(r);
                break;
            }
            Err(e) => {
                last_err = e.to_string();
                tokio::time::sleep(Duration::from_millis(600 * (attempt + 1))).await;
            }
        }
    }
    let tok_resp = tok_resp.ok_or_else(|| format!("Couldn't reach Google to complete sign-in ({last_err})."))?;
    if !tok_resp.status().is_success() {
        let code = tok_resp.status().as_u16();
        return Err(format!("Google rejected the sign-in code (HTTP {code}). Try again."));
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

    let mut info_resp = None;
    for attempt in 0..5u64 {
        match http
            .get("https://openidconnect.googleapis.com/v1/userinfo")
            .header("Authorization", format!("Bearer {access_token}"))
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(r) => {
                info_resp = Some(r);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(600 * (attempt + 1))).await,
        }
    }
    let info_resp = info_resp.ok_or_else(|| "Couldn't fetch your Google profile.".to_string())?;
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
    let meta = val.get("user_metadata").unwrap_or(&Value::Null);
    // Prefer the canonical upstream provider ID (Google `sub` / Discord snowflake) so Desktop, Android, and iOS
    // always resolve to the same `CD-N` account regardless of whether direct OAuth or Supabase Auth was used.
    let identity_id = val
        .get("identities")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|it| it.get("provider").and_then(Value::as_str) == Some(provider))
                .and_then(|it| {
                    it.get("id")
                        .or_else(|| it.get("identity_data").and_then(|d| d.get("provider_id").or_else(|| d.get("sub"))))
                        .and_then(Value::as_str)
                })
        });
    let id = identity_id
        .or_else(|| meta.get("provider_id").and_then(Value::as_str))
        .or_else(|| meta.get("sub").and_then(Value::as_str))
        .or_else(|| val.get("id").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();
    if id.is_empty() {
        return Err("Couldn't read user ID from sign-in response.".into());
    }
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
    let url = format!("{}/rest/v1/rpc/resolve_guest_id", cfg.url);
    let body_with_plat = serde_json::json!({
        "p_install_uuid": install_uuid,
        "p_platform": current_platform()
    });
    let body_legacy = serde_json::json!({ "p_install_uuid": install_uuid });
    let resp = rpc_with_platform_fallback(http, cfg, &url, &body_with_plat, &body_legacy, "Guest ID").await?;
    let val: Value = resp.json().await.map_err(|_| "Unexpected Guest ID reply".to_string())?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Empty Guest ID".to_string())
}

fn format_postgrest_error(status: u16, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let code = v.get("code").and_then(Value::as_str).unwrap_or("");
        let msg = v.get("message").and_then(Value::as_str).unwrap_or("").trim();
        let details = v.get("details").and_then(Value::as_str).unwrap_or("").trim();
        if !msg.is_empty() {
            if !code.is_empty() && !details.is_empty() {
                return format!("HTTP {status} ({code}): {msg} — {details}");
            }
            if !code.is_empty() {
                return format!("HTTP {status} ({code}): {msg}");
            }
            return format!("HTTP {status}: {msg}");
        }
    }
    format!("HTTP {status}: {body}")
}

// Calls a Supabase RPC with `p_platform`, retrying transient network errors (e.g. Android waking from Chrome)
// and automatically falling back to the legacy signature without `p_platform` if the DB schema hasn't added it yet.
async fn rpc_with_platform_fallback(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    url: &str,
    with_platform: &Value,
    without_platform: &Value,
    label: &str,
) -> Result<reqwest::Response, String> {
    let send_once = |payload: &Value| {
        let mut req = http
            .post(url)
            .header("apikey", &cfg.anon_key)
            .header("Content-Type", "application/json")
            .json(payload)
            .timeout(Duration::from_secs(12));
        if cfg.anon_key.starts_with("eyJ") {
            req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
        }
        req.send()
    };

    let mut resp = None;
    let mut last_err = String::new();
    for attempt in 0..4u64 {
        match send_once(with_platform).await {
            Ok(r) => {
                resp = Some(r);
                break;
            }
            Err(e) => {
                last_err = e.to_string();
                tokio::time::sleep(Duration::from_millis(500 * (attempt + 1))).await;
            }
        }
    }
    let mut resp = resp.ok_or_else(|| format!("{label} RPC failed: {last_err}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        if body.contains("CONFLICT") {
            return Err(format!("{label}: {}", format_postgrest_error(code, &body)));
        }
        // Any non-conflict error (HTTP 300 overload ambiguity, 400/404 missing param, 500 missing column) -> retry legacy signature without p_platform
        resp = send_once(without_platform)
            .await
            .map_err(|e| format!("{label} fallback RPC failed: {e}"))?;
        if !resp.status().is_success() {
            let final_code = resp.status().as_u16();
            let final_body = resp.text().await.unwrap_or_default();
            return Err(format!("{label}: {}", format_postgrest_error(final_code, &final_body)));
        }
    }
    Ok(resp)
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
    let url = format!("{}/rest/v1/rpc/sign_in_provider", cfg.url);
    let with_plat = serde_json::json!({
        "p_provider": provider.trim(),
        "p_provider_user_id": pid,
        "p_platform": current_platform()
    });
    let legacy = serde_json::json!({
        "p_provider": provider.trim(),
        "p_provider_user_id": pid
    });
    let resp = rpc_with_platform_fallback(http, cfg, &url, &with_plat, &legacy, "sign_in_provider").await?;
    let val: Value = resp.json().await.map_err(|_| "Unexpected sign-in reply".to_string())?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Empty Cadenza ID".to_string())
}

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
    let url = format!("{}/rest/v1/rpc/bind_provider", cfg.url);
    let with_plat = serde_json::json!({
        "p_userid": uid,
        "p_provider": provider.trim(),
        "p_provider_user_id": pid,
        "p_platform": current_platform()
    });
    let legacy = serde_json::json!({
        "p_userid": uid,
        "p_provider": provider.trim(),
        "p_provider_user_id": pid
    });
    let resp = rpc_with_platform_fallback(http, cfg, &url, &with_plat, &legacy, "bind_provider").await?;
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
        if body.contains("CONFLICT") {
            return Err(format!("Account ID RPC: {}", format_postgrest_error(code, &body)));
        }
        // Fall back to direct REST lookup/insert on cadenza_accounts if RPC is missing or hits a constraint (e.g. 23502)
        match resolve_account_id_direct(http, cfg, dc, gg).await {
            Ok(uid) => return Ok(uid),
            Err(direct_err) if direct_err.contains("CONFLICT") => return Err(direct_err),
            Err(direct_err) => {
                return Err(format!(
                    "RPC ({}) / Direct ({})",
                    format_postgrest_error(code, &body),
                    direct_err
                ));
            }
        }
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
    // No existing row found: insert a new CD-N row directly via PostgREST
    let mut max_num: u64 = 0;
    let mut lreq = http
        .get(format!("{}/rest/v1/cadenza_accounts", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[("select", "userid")])
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        lreq = lreq.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    if let Ok(lresp) = lreq.send().await {
        if lresp.status().is_success() {
            if let Ok(all_rows) = lresp.json::<Vec<Value>>().await {
                for r in all_rows {
                    if let Some(n) = r
                        .get("userid")
                        .and_then(Value::as_str)
                        .and_then(|s| s.strip_prefix("CD-"))
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        max_num = max_num.max(n);
                    }
                }
            }
        }
    }
    let mut last_err = "Direct account insert failed".to_string();
    let mut include_platform = true;
    for offset in 1..=5u64 {
        let candidate = format!("CD-{}", max_num + offset);
        let mut row = serde_json::Map::new();
        row.insert("userid".into(), Value::String(candidate.clone()));
        if include_platform {
            row.insert("platform".into(), Value::String(current_platform().to_string()));
        }
        if let Some(d) = discord_id {
            row.insert("discord_id".into(), Value::String(d.to_string()));
        }
        if let Some(g) = google_id {
            row.insert("google_id".into(), Value::String(g.to_string()));
        }
        let mut ireq = http
            .post(format!("{}/rest/v1/cadenza_accounts", cfg.url))
            .header("apikey", &cfg.anon_key)
            .header("Content-Type", "application/json")
            .header("Prefer", "return=minimal")
            .json(&Value::Object(row))
            .timeout(Duration::from_secs(10));
        if cfg.anon_key.starts_with("eyJ") {
            ireq = ireq.header("Authorization", format!("Bearer {}", cfg.anon_key));
        }
        match ireq.send().await {
            Ok(iresp) if iresp.status().is_success() => return Ok(candidate),
            Ok(iresp) => {
                let code = iresp.status().as_u16();
                let body = iresp.text().await.unwrap_or_default();
                if include_platform && (body.contains("PGRST204") || body.contains("platform")) {
                    include_platform = false;
                    // retry same offset without `platform`
                    let mut row2 = serde_json::Map::new();
                    row2.insert("userid".into(), Value::String(candidate.clone()));
                    if let Some(d) = discord_id {
                        row2.insert("discord_id".into(), Value::String(d.to_string()));
                    }
                    if let Some(g) = google_id {
                        row2.insert("google_id".into(), Value::String(g.to_string()));
                    }
                    let mut ireq2 = http
                        .post(format!("{}/rest/v1/cadenza_accounts", cfg.url))
                        .header("apikey", &cfg.anon_key)
                        .header("Content-Type", "application/json")
                        .header("Prefer", "return=minimal")
                        .json(&Value::Object(row2))
                        .timeout(Duration::from_secs(10));
                    if cfg.anon_key.starts_with("eyJ") {
                        ireq2 = ireq2.header("Authorization", format!("Bearer {}", cfg.anon_key));
                    }
                    if let Ok(r2) = ireq2.send().await {
                        if r2.status().is_success() {
                            return Ok(candidate);
                        }
                        let c2 = r2.status().as_u16();
                        let b2 = r2.text().await.unwrap_or_default();
                        last_err = format_postgrest_error(c2, &b2);
                        if !b2.contains("23505") {
                            break;
                        }
                        continue;
                    }
                }
                last_err = format_postgrest_error(code, &body);
                if !body.contains("23505") {
                    break;
                }
            }
            Err(e) => {
                last_err = e.to_string();
                break;
            }
        }
    }
    Err(last_err)
}

/// Inserts a single pseudonymous play/skip event into Supabase PostgreSQL via PostgREST, tagged with platform (`android` / `ios` / `desktop`).
pub async fn send_telemetry_event(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    event: &TelemetryEvent,
) -> Result<(), String> {
    let mut payload = serde_json::to_value(event).unwrap_or(Value::Null);
    if let Value::Object(ref mut map) = payload {
        map.insert("platform".to_string(), Value::String(current_platform().to_string()));
    }
    let mut req = http
        .post(format!("{}/rest/v1/listening_events", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "return=minimal")
        .json(&payload)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Supabase telemetry sync failed: {e}"))?;
    if resp.status().is_success() {
        return Ok(());
    }
    let code = resp.status().as_u16();
    // If the `platform` column hasn't been added yet on older DBs, retry once without it so events still register
    if code == 400 {
        let mut retry = http
            .post(format!("{}/rest/v1/listening_events", cfg.url))
            .header("apikey", &cfg.anon_key)
            .header("Content-Type", "application/json")
            .header("Prefer", "return=minimal")
            .json(event)
            .timeout(Duration::from_secs(10));
        if cfg.anon_key.starts_with("eyJ") {
            retry = retry.header("Authorization", format!("Bearer {}", cfg.anon_key));
        }
        if let Ok(r2) = retry.send().await {
            if r2.status().is_success() {
                return Ok(());
            }
        }
    }
    let body = resp.text().await.unwrap_or_default();
    eprintln!("Supabase telemetry returned HTTP {code}: {body}");
    Err(format!("Supabase telemetry returned HTTP {code}"))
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
        .header("Prefer", "return=minimal")
        .query(&[("id", format!("eq.{playlist_id}")), ("userid", format!("eq.{userid}"))])
        .json(&serde_json::json!({ "deleted_at": now }))
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Playlist delete failed: {e}"))?;
    if !resp.status().is_success() {
        let mut del = http
            .delete(format!("{}/rest/v1/user_playlists", cfg.url))
            .header("apikey", &cfg.anon_key)
            .header("Prefer", "return=minimal")
            .query(&[("id", format!("eq.{playlist_id}")), ("userid", format!("eq.{userid}"))])
            .timeout(Duration::from_secs(10));
        if cfg.anon_key.starts_with("eyJ") {
            del = del.header("Authorization", format!("Bearer {}", cfg.anon_key));
        }
        let dresp = del.send().await.map_err(|e| format!("Playlist hard delete failed: {e}"))?;
        if !dresp.status().is_success() {
            return Err(format!("Playlist delete returned HTTP {}", dresp.status().as_u16()));
        }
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloudListenEvent {
    pub userid: String,
    pub song_id: String,
    pub song_json: crate::youtube::models::SongItem,
    pub duration_secs: i64,
    pub played_at: i64,
}

pub async fn fetch_cloud_history(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<Vec<CloudListenEvent>, String> {
    let mut req = http
        .get(format!("{}/rest/v1/user_listening_history", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("select", "userid,song_id,song_json,duration_secs,played_at".to_string()),
            ("order", "played_at.desc".to_string()),
            ("limit", "2000".to_string()),
        ])
        .timeout(Duration::from_secs(12));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("History sync failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("History sync returned HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Vec<CloudListenEvent>>().await.map_err(|e| format!("History decode failed: {e}"))
}

pub async fn push_cloud_play(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    song: &crate::youtube::models::SongItem,
    played_at_ms: i64,
) -> Result<(), String> {
    let row = serde_json::json!({
        "userid": userid,
        "song_id": song.id,
        "song_json": song,
        "duration_secs": song.duration.unwrap_or(180),
        "played_at": played_at_ms,
    });
    let mut req = http
        .post(format!("{}/rest/v1/user_listening_history?on_conflict=userid,song_id,played_at", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=ignore-duplicates,return=minimal")
        .json(&row)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("History push failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("History push HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

pub async fn push_cloud_plays_batch(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    events: &[CloudListenEvent],
) -> Result<(), String> {
    if events.is_empty() {
        return Ok(());
    }
    for chunk in events.chunks(80) {
        let mut req = http
            .post(format!("{}/rest/v1/user_listening_history?on_conflict=userid,song_id,played_at", cfg.url))
            .header("apikey", &cfg.anon_key)
            .header("Content-Type", "application/json")
            .header("Prefer", "resolution=ignore-duplicates,return=minimal")
            .json(chunk)
            .timeout(Duration::from_secs(15));
        if cfg.anon_key.starts_with("eyJ") {
            req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
        }
        let resp = req.send().await.map_err(|e| format!("History batch push failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("History batch push HTTP {}", resp.status().as_u16()));
        }
    }
    Ok(())
}

/// Fetches synced followed artists from `user_sync_state.prefs_json.followedArtists`.
pub async fn fetch_followed_artists(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<Option<Vec<String>>, String> {
    if !userid.starts_with("CD-") {
        return Ok(None);
    }
    let mut req = http
        .get(format!("{}/rest/v1/user_sync_state", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("select", "prefs_json".to_string()),
            ("limit", "1".to_string()),
        ])
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Sync state fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Sync state fetch HTTP {}", resp.status().as_u16()));
    }
    let rows: Vec<Value> = resp.json().await.unwrap_or_default();
    let Some(prefs) = rows.first().and_then(|r| r.get("prefs_json")) else {
        return Ok(None);
    };
    let Some(arr) = prefs.get("followedArtists").and_then(Value::as_array) else {
        return Ok(None);
    };
    let list: Vec<String> = arr
        .iter()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Ok(Some(list))
}

/// Upserts followed artists into `user_sync_state.prefs_json.followedArtists` without overwriting other keys.
pub async fn upsert_followed_artists(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    followed: &[String],
) -> Result<(), String> {
    if !userid.starts_with("CD-") {
        return Ok(());
    }
    // Preserve any existing prefs_json keys before upserting
    let mut prefs_obj = serde_json::Map::new();
    let mut get_req = http
        .get(format!("{}/rest/v1/user_sync_state", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("select", "prefs_json".to_string()),
            ("limit", "1".to_string()),
        ])
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        get_req = get_req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    if let Ok(resp) = get_req.send().await {
        if resp.status().is_success() {
            if let Ok(rows) = resp.json::<Vec<Value>>().await {
                if let Some(map) = rows.first().and_then(|r| r.get("prefs_json")).and_then(Value::as_object) {
                    prefs_obj = map.clone();
                }
            }
        }
    }
    prefs_obj.insert("followedArtists".to_string(), serde_json::json!(followed));
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let body = serde_json::json!({
        "userid": userid,
        "prefs_json": Value::Object(prefs_obj),
        "updated_at": now_ms,
    });
    let mut post_req = http
        .post(format!("{}/rest/v1/user_sync_state?on_conflict=userid", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(&body)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        post_req = post_req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = post_req.send().await.map_err(|e| format!("Followed artists push failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Followed artists push HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

/// Fetches synced permanently-unlocked badge IDs from `user_sync_state.prefs_json.unlockedBadges`.
pub async fn fetch_unlocked_badges(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<Vec<String>, String> {
    if !userid.starts_with("CD-") {
        return Ok(Vec::new());
    }
    let mut req = http
        .get(format!("{}/rest/v1/user_sync_state", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("select", "prefs_json".to_string()),
            ("limit", "1".to_string()),
        ])
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| format!("Badges fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Badges fetch HTTP {}", resp.status().as_u16()));
    }
    let rows: Vec<Value> = resp.json().await.unwrap_or_default();
    let list: Vec<String> = rows
        .first()
        .and_then(|r| r.get("prefs_json"))
        .and_then(|p| p.get("unlockedBadges"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(list)
}

/// Upserts permanently-unlocked badge IDs into `user_sync_state.prefs_json.unlockedBadges` (preserving other keys).
pub async fn upsert_unlocked_badges(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    badges: &[String],
) -> Result<(), String> {
    if !userid.starts_with("CD-") {
        return Ok(());
    }
    let mut prefs_obj = serde_json::Map::new();
    let mut get_req = http
        .get(format!("{}/rest/v1/user_sync_state", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("select", "prefs_json".to_string()),
            ("limit", "1".to_string()),
        ])
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        get_req = get_req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    if let Ok(resp) = get_req.send().await {
        if resp.status().is_success() {
            if let Ok(rows) = resp.json::<Vec<Value>>().await {
                if let Some(map) = rows.first().and_then(|r| r.get("prefs_json")).and_then(Value::as_object) {
                    prefs_obj = map.clone();
                }
            }
        }
    }
    prefs_obj.insert("unlockedBadges".to_string(), serde_json::json!(badges));
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let body = serde_json::json!({
        "userid": userid,
        "prefs_json": Value::Object(prefs_obj),
        "updated_at": now_ms,
    });
    let mut post_req = http
        .post(format!("{}/rest/v1/user_sync_state?on_conflict=userid", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(&body)
        .timeout(Duration::from_secs(10));
    if cfg.anon_key.starts_with("eyJ") {
        post_req = post_req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = post_req.send().await.map_err(|e| format!("Badges push failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Badges push HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

// --- Cadenza Connect (Spotify-Style Live Output Switcher & Remote Control) ---

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineDevice {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub last_seen_at: i64,
}

fn default_volume() -> f32 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LiveSession {
    pub active_device_id: String,
    pub active_device_name: String,
    pub active_platform: String,
    #[serde(default)]
    pub song_json: Option<crate::youtube::models::SongItem>,
    #[serde(default)]
    pub queue_json: Vec<crate::youtube::models::SongItem>,
    #[serde(default)]
    pub queue_index: i64,
    #[serde(default)]
    pub position_ms: i64,
    #[serde(default)]
    pub is_playing: bool,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub command_seq: i64,
    #[serde(default)]
    pub pending_command: Option<Value>,
}

pub async fn fetch_server_time_ms(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
) -> Result<i64, String> {
    let mut req = http
        .post(format!("{}/rest/v1/rpc/get_server_time_ms", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({}))
        .timeout(Duration::from_secs(6));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("server_time HTTP {}", resp.status().as_u16()));
    }
    let val = resp.json::<Value>().await.map_err(|e| e.to_string())?;
    val.as_i64()
        .or_else(|| val.as_str().and_then(|s| s.parse::<i64>().ok()))
        .ok_or_else(|| "invalid server time response".to_string())
}

pub async fn run_realtime_connect<F>(
    cfg: &SupabaseConfig,
    userid: &str,
    outbound_rx: &mut tokio::sync::mpsc::UnboundedReceiver<Value>,
    mut on_event: F,
) -> Result<(), String>
where
    F: FnMut(Value),
{
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let base = cfg
        .url
        .trim_end_matches('/')
        .replacen("https://", "wss://", 1)
        .replacen("http://", "ws://", 1);
    let ws_url = format!("{base}/realtime/v1/websocket?apikey={}&vsn=1.0.0", cfg.anon_key);
    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| format!("realtime connect: {e}"))?;
    let (mut sink, mut stream) = ws_stream.split();
    let topic = format!("realtime:cadenza-connect:{userid}");
    let mut ref_num: u64 = 1;

    let join = serde_json::json!({
        "topic": topic,
        "event": "phx_join",
        "payload": {
            "config": {
                "broadcast": { "self": false, "ack": false }
            }
        },
        "ref": ref_num.to_string(),
    });
    sink.send(Message::Text(join.to_string().into()))
        .await
        .map_err(|e| format!("realtime join: {e}"))?;

    let mut hb = tokio::time::interval(Duration::from_secs(25));
    hb.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    hb.tick().await;

    loop {
        tokio::select! {
            _ = hb.tick() => {
                ref_num = ref_num.wrapping_add(1);
                let ping = serde_json::json!({
                    "topic": "phoenix",
                    "event": "heartbeat",
                    "payload": {},
                    "ref": ref_num.to_string(),
                });
                sink.send(Message::Text(ping.to_string().into()))
                    .await
                    .map_err(|e| format!("realtime hb: {e}"))?;
            }
            maybe_out = outbound_rx.recv() => {
                let Some(msg) = maybe_out else {
                    return Ok(());
                };
                ref_num = ref_num.wrapping_add(1);
                let frame = serde_json::json!({
                    "topic": topic,
                    "event": "broadcast",
                    "payload": {
                        "type": "broadcast",
                        "event": "connect",
                        "payload": msg,
                    },
                    "ref": ref_num.to_string(),
                });
                sink.send(Message::Text(frame.to_string().into()))
                    .await
                    .map_err(|e| format!("realtime send: {e}"))?;
            }
            maybe_in = stream.next() => {
                match maybe_in {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                            if v.get("event").and_then(Value::as_str) == Some("broadcast") {
                                if let Some(inner) = v.get("payload").and_then(|p| p.get("payload")).cloned() {
                                    on_event(inner);
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        let _ = sink.send(Message::Pong(data)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        return Err("realtime closed".into());
                    }
                    Some(Err(e)) => {
                        return Err(format!("realtime recv: {e}"));
                    }
                    _ => {}
                }
            }
        }
    }
}

pub async fn heartbeat_device(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    device_id: &str,
    device_name: &str,
    now_ms: i64,
) -> Result<(), String> {
    let row = serde_json::json!({
        "device_id": device_id,
        "userid": userid,
        "device_name": device_name,
        "platform": current_platform(),
        "last_seen_at": now_ms,
    });
    let mut req = http
        .post(format!("{}/rest/v1/user_devices?on_conflict=device_id", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(&row)
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("heartbeat HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

pub async fn fetch_online_devices(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
    now_ms: i64,
) -> Result<Vec<OnlineDevice>, String> {
    let cutoff = now_ms - 30_000;
    let mut req = http
        .get(format!("{}/rest/v1/user_devices", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", format!("eq.{userid}")),
            ("last_seen_at", format!("gte.{cutoff}")),
            ("select", "device_id,device_name,platform,last_seen_at".to_string()),
            ("order", "last_seen_at.desc".to_string()),
        ])
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("devices HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Vec<OnlineDevice>>().await.map_err(|e| e.to_string())
}

pub async fn fetch_live_session(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    userid: &str,
) -> Result<Option<LiveSession>, String> {
    let full_cols = "active_device_id,active_device_name,active_platform,song_json,queue_json,queue_index,position_ms,is_playing,volume,updated_at,command_seq,pending_command";
    let base_cols = "active_device_id,active_device_name,active_platform,song_json,queue_json,queue_index,position_ms,is_playing,updated_at,command_seq,pending_command";
    for cols in [full_cols, base_cols] {
        let mut req = http
            .get(format!("{}/rest/v1/user_live_session", cfg.url))
            .header("apikey", &cfg.anon_key)
            .query(&[
                ("userid", format!("eq.{userid}")),
                ("select", cols.to_string()),
                ("limit", "1".to_string()),
            ])
            .timeout(Duration::from_secs(8));
        if cfg.anon_key.starts_with("eyJ") {
            req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
        }
        let resp = req.send().await.map_err(|e| e.to_string())?;
        if resp.status().is_success() {
            let mut rows = resp.json::<Vec<LiveSession>>().await.map_err(|e| e.to_string())?;
            return Ok(rows.pop());
        }
        if resp.status().as_u16() != 400 || cols == base_cols {
            return Err(format!("live_session HTTP {}", resp.status().as_u16()));
        }
    }
    Ok(None)
}

pub async fn upsert_live_session(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    payload: &Value,
) -> Result<(), String> {
    let mut req = http
        .post(format!("{}/rest/v1/user_live_session?on_conflict=userid", cfg.url))
        .header("apikey", &cfg.anon_key)
        .header("Content-Type", "application/json")
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(payload)
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if resp.status().is_success() {
        return Ok(());
    }
    // Graceful fallback if `volume` column hasn't been migrated in Supabase yet
    if resp.status().as_u16() == 400 {
        if let Some(obj) = payload.as_object() {
            if obj.contains_key("volume") {
                let mut trimmed = obj.clone();
                trimmed.remove("volume");
                let mut retry = http
                    .post(format!("{}/rest/v1/user_live_session?on_conflict=userid", cfg.url))
                    .header("apikey", &cfg.anon_key)
                    .header("Content-Type", "application/json")
                    .header("Prefer", "resolution=merge-duplicates,return=minimal")
                    .json(&Value::Object(trimmed))
                    .timeout(Duration::from_secs(8));
                if cfg.anon_key.starts_with("eyJ") {
                    retry = retry.header("Authorization", format!("Bearer {}", cfg.anon_key));
                }
                if let Ok(r2) = retry.send().await {
                    if r2.status().is_success() {
                        return Ok(());
                    }
                }
            }
        }
    }
    Err(format!("upsert_live_session HTTP {}", resp.status().as_u16()))
}

// --- Listen Together (Jam Mode) ---
// Reuses `user_live_session` with `userid = "JAM-<6-CHAR-CODE>"` so zero SQL migrations are needed.

fn normalize_jam_userid(code: &str) -> Result<String, String> {
    let upper = code.trim().to_ascii_uppercase();
    let stripped = upper.strip_prefix("JAM-").unwrap_or(&upper);
    let clean: String = stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(6)
        .collect();
    if clean.is_empty() {
        return Err("Empty Jam room code".to_string());
    }
    Ok(format!("JAM-{clean}"))
}

/// Upserts the host's current playback state for a Listen Together Jam room (`userid = "JAM-{code}"`).
pub async fn jam_upsert_room(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    code: &str,
    session: &LiveSession,
) -> Result<(), String> {
    let userid = normalize_jam_userid(code)?;
    let mut payload = serde_json::to_value(session).map_err(|e| format!("Jam serialize failed: {e}"))?;
    if let Value::Object(ref mut map) = payload {
        map.insert("userid".to_string(), Value::String(userid));
    }
    upsert_live_session(http, cfg, &payload).await
}

/// Max age (2 hours) before an abandoned Jam room is considered stale and auto-pruned.
pub const JAM_STALE_TIMEOUT_MS: i64 = 2 * 60 * 60 * 1000;

/// Fetches the latest playback state for a Listen Together Jam room (`userid = "JAM-{code}"`).
/// Automatically prunes rooms older than 2 hours so crashed/abandoned Jams never linger.
pub async fn jam_fetch_room(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    code: &str,
) -> Result<Option<LiveSession>, String> {
    let userid = normalize_jam_userid(code)?;
    let session = fetch_live_session(http, cfg, &userid).await?;
    if let Some(ref s) = session {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if s.updated_at > 0 && now_ms > s.updated_at && (now_ms - s.updated_at) > JAM_STALE_TIMEOUT_MS {
            let _ = jam_delete_room(http, cfg, code).await;
            return Ok(None);
        }
    }
    Ok(session)
}

/// Deletes any stale `JAM-*` rows in `user_live_session` whose `updated_at` is older than `cutoff_ms`.
pub async fn jam_prune_stale(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    cutoff_ms: i64,
) -> Result<(), String> {
    let mut req = http
        .delete(format!("{}/rest/v1/user_live_session", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[
            ("userid", "like.JAM-*".to_string()),
            ("updated_at", format!("lt.{cutoff_ms}")),
        ])
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let _ = req.send().await;
    Ok(())
}

/// Deletes a Listen Together Jam room row (`userid = "JAM-{code}"`) from `user_live_session`.
pub async fn jam_delete_room(
    http: &reqwest::Client,
    cfg: &SupabaseConfig,
    code: &str,
) -> Result<(), String> {
    let userid = normalize_jam_userid(code)?;
    let mut req = http
        .delete(format!("{}/rest/v1/user_live_session", cfg.url))
        .header("apikey", &cfg.anon_key)
        .query(&[("userid", format!("eq.{userid}"))])
        .timeout(Duration::from_secs(8));
    if cfg.anon_key.starts_with("eyJ") {
        req = req.header("Authorization", format!("Bearer {}", cfg.anon_key));
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(format!("jam_delete_room HTTP {}", resp.status().as_u16()))
    }
}

/// Runs a Supabase Realtime Broadcast WebSocket for a Listen Together Jam room
/// (`topic = "realtime:cadenza-jam:{CODE}"`, `event = "jam"`) for sub-150ms pause/play/seek sync.
pub async fn run_realtime_jam<F>(
    cfg: &SupabaseConfig,
    code: &str,
    outbound_rx: &mut tokio::sync::mpsc::UnboundedReceiver<Value>,
    mut on_event: F,
) -> Result<(), String>
where
    F: FnMut(Value),
{
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let clean = normalize_jam_userid(code)?
        .strip_prefix("JAM-")
        .unwrap_or(code)
        .to_string();
    let base = cfg
        .url
        .trim_end_matches('/')
        .replacen("https://", "wss://", 1)
        .replacen("http://", "ws://", 1);
    let ws_url = format!("{base}/realtime/v1/websocket?apikey={}&vsn=1.0.0", cfg.anon_key);
    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| format!("jam realtime connect: {e}"))?;
    let (mut sink, mut stream) = ws_stream.split();
    let topic = format!("realtime:cadenza-jam:{clean}");
    let mut ref_num: u64 = 1;

    let join = serde_json::json!({
        "topic": topic,
        "event": "phx_join",
        "payload": {
            "config": {
                "broadcast": { "self": false, "ack": false }
            }
        },
        "ref": ref_num.to_string(),
    });
    sink.send(Message::Text(join.to_string().into()))
        .await
        .map_err(|e| format!("jam realtime join: {e}"))?;

    let mut hb = tokio::time::interval(Duration::from_secs(25));
    hb.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    hb.tick().await;

    loop {
        tokio::select! {
            _ = hb.tick() => {
                ref_num = ref_num.wrapping_add(1);
                let ping = serde_json::json!({
                    "topic": "phoenix",
                    "event": "heartbeat",
                    "payload": {},
                    "ref": ref_num.to_string(),
                });
                sink.send(Message::Text(ping.to_string().into()))
                    .await
                    .map_err(|e| format!("jam realtime hb: {e}"))?;
            }
            maybe_out = outbound_rx.recv() => {
                let Some(msg) = maybe_out else {
                    return Ok(());
                };
                ref_num = ref_num.wrapping_add(1);
                let frame = serde_json::json!({
                    "topic": topic,
                    "event": "broadcast",
                    "payload": {
                        "type": "broadcast",
                        "event": "jam",
                        "payload": msg,
                    },
                    "ref": ref_num.to_string(),
                });
                sink.send(Message::Text(frame.to_string().into()))
                    .await
                    .map_err(|e| format!("jam realtime send: {e}"))?;
            }
            maybe_in = stream.next() => {
                match maybe_in {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                            if v.get("event").and_then(Value::as_str) == Some("broadcast") {
                                if let Some(inner) = v.get("payload").and_then(|p| p.get("payload")).cloned() {
                                    on_event(inner);
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        let _ = sink.send(Message::Pong(data)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        return Err("jam realtime closed".into());
                    }
                    Some(Err(e)) => {
                        return Err(format!("jam realtime recv: {e}"));
                    }
                    _ => {}
                }
            }
        }
    }
}
