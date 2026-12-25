// discord rich presence through the discord app's local socket, no login, and discord shows listening to on the profile while it runs

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

// how long between tries to find the discord app when it isn't running
const RETRY: Duration = Duration::from_secs(15);

// one status as discord takes it, and images are links that discord fetches itself
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    // 2 means listening to and 0 means playing
    pub kind: u8,
    // 0 = app name ("Listening to Cadenza"), 1 = state ("Listening to <Artist>"), 2 = details ("Listening to <Song>")
    pub status_display_type: u8,
    pub details: Option<String>,
    pub details_url: Option<String>,
    pub state: Option<String>,
    pub state_url: Option<String>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub large_url: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub buttons: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscordStatus {
    Off,
    Looking,
    Connected,
}

enum Msg {
    Set(Option<Activity>),
    ClientId(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscordUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub banner_color: Option<u32>,
}

// the handle the app keeps, the socket lives on its own thread so a slow discord never holds up anything else
pub struct Discord {
    tx: Sender<Msg>,
    status: Arc<AtomicU8>,
    user: Arc<std::sync::Mutex<Option<DiscordUser>>>,
}

type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

impl Discord {
    pub fn start(client_id: String) -> Self {
        Self::start_with_log(client_id, Arc::new(|_| {}))
    }

    pub fn start_with_log(client_id: String, log: LogFn) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(AtomicU8::new(0));
        let user = Arc::new(std::sync::Mutex::new(None));
        let shared = status.clone();
        let shared_user = user.clone();
        let _ = std::thread::Builder::new()
            .name("cadenza-discord".into())
            .spawn(move || run(rx, client_id, shared, shared_user, log));
        Self { tx, status, user }
    }

    // none clears the status
    pub fn set(&self, activity: Option<Activity>) {
        let _ = self.tx.send(Msg::Set(activity));
    }

    pub fn set_client_id(&self, id: String) {
        let _ = self.tx.send(Msg::ClientId(id));
    }

    pub fn status(&self) -> DiscordStatus {
        match self.status.load(Ordering::Acquire) {
            2 => DiscordStatus::Connected,
            1 => DiscordStatus::Looking,
            _ => DiscordStatus::Off,
        }
    }

    pub fn user(&self) -> Option<DiscordUser> {
        self.user.lock().ok().and_then(|g| g.clone())
    }
}

fn run(rx: Receiver<Msg>, mut client_id: String, status: Arc<AtomicU8>, user_slot: Arc<std::sync::Mutex<Option<DiscordUser>>>, _log: LogFn) {
    let mut wanted: Option<Activity> = None;
    let mut sent: Option<Option<Activity>> = None;
    let mut pipe: Option<Pipe> = None;
    let mut tried: Option<Instant> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Msg::Set(a)) => wanted = a,
            Ok(Msg::ClientId(id)) => {
                if id != client_id {
                    client_id = id;
                    pipe = None;
                    sent = None;
                    tried = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // only the newest wish matters
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Set(a) => wanted = a,
                Msg::ClientId(id) => {
                    client_id = id;
                    pipe = None;
                    sent = None;
                }
            }
        }
        if client_id.trim().is_empty() || (wanted.is_none() && pipe.is_none()) {
            status.store(0, Ordering::Release);
            pipe = None;
            sent = None;
            continue;
        }
        if pipe.is_none() {
            if tried.is_some_and(|t| t.elapsed() < RETRY) {
                continue;
            }
            tried = Some(Instant::now());
            status.store(1, Ordering::Release);
            if let Some((p, u)) = connect(&client_id) {
                pipe = Some(p);
                if u.is_some() {
                    if let Ok(mut g) = user_slot.lock() {
                        *g = u;
                    }
                }
            }
            sent = None;
        }
        let Some(p) = pipe.as_mut() else { continue };
        status.store(2, Ordering::Release);
        if sent.as_ref() == Some(&wanted) {
            continue;
        }
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": wanted.as_ref().map(activity_json).unwrap_or(Value::Null) },
            "nonce": uuid::Uuid::new_v4().to_string(),
        });
        if p.send(1, &payload).is_ok() && p.receive().is_ok() {
            sent = Some(wanted.clone());
        } else {
            // discord went away, so the next pass looks for it again
            pipe = None;
            tried = None;
            status.store(1, Ordering::Release);
        }
    }
}

fn activity_json(a: &Activity) -> Value {
    let mut v = json!({
        "type": a.kind,
        "status_display_type": a.status_display_type,
        "instance": false,
    });
    if let Some(d) = &a.details {
        v["details"] = json!(d);
    }
    if let Some(u) = &a.details_url {
        v["details_url"] = json!(u);
    }
    if let Some(s) = &a.state {
        v["state"] = json!(s);
    }
    if let Some(u) = &a.state_url {
        v["state_url"] = json!(u);
    }
    if a.start_ms.is_some() || a.end_ms.is_some() {
        let mut t = json!({});
        if let Some(s) = a.start_ms {
            t["start"] = json!(s);
        }
        if let Some(e) = a.end_ms {
            t["end"] = json!(e);
        }
        v["timestamps"] = t;
    }
    if let Some(large) = &a.large_image {
        let mut assets = json!({ "large_image": large });
        if let Some(t) = &a.large_text {
            assets["large_text"] = json!(t);
        }
        if let Some(u) = &a.large_url {
            assets["large_url"] = json!(u);
        }
        // discord only shows the small picture next to a big one
        if let Some(small) = &a.small_image {
            assets["small_image"] = json!(small);
            if let Some(t) = &a.small_text {
                assets["small_text"] = json!(t);
            }
        }
        v["assets"] = assets;
    }
    if !a.buttons.is_empty() {
        v["buttons"] = Value::Array(a.buttons.iter().take(2).map(|(label, url)| json!({ "label": label, "url": url })).collect());
    }
    v
}

// discord's lines, empty ones are left off, one letter is padded since discord turns those down, and long ones are cut at its limit
pub fn line(text: &str, max: usize) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = text.chars().count();
    match count {
        0 => None,
        1 => Some(format!("{text}\u{2800}")),
        n if n > max => Some(format!("{}\u{2026}", text.chars().take(max - 1).collect::<String>().trim_end())),
        _ => Some(text),
    }
}

// fills the placeholders people can put in any line
pub fn fill(template: &str, title: &str, artist: &str, album: &str) -> String {
    template.replace("{name}", title).replace("{artist}", artist).replace("{album}", album).replace("{app}", "Cadenza")
}

#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;
#[cfg(windows)]
type Stream = std::fs::File;

struct Pipe {
    stream: Stream,
}

impl Pipe {
    fn send(&mut self, op: u32, payload: &Value) -> std::io::Result<()> {
        let body = payload.to_string().into_bytes();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    fn receive(&mut self) -> std::io::Result<Value> {
        let mut head = [0u8; 8];
        self.stream.read_exact(&mut head)?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len > 1 << 20 {
            return Err(std::io::Error::other("discord sent too much"));
        }
        let mut body = vec![0u8; len];
        self.stream.read_exact(&mut body)?;
        Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
    }
}

// the discord app listens on discord-ipc-0 to 9, in the temp folder on mac and linux and as a named pipe on windows
fn connect(client_id: &str) -> Option<(Pipe, Option<DiscordUser>)> {
    for path in socket_paths() {
        let Some(stream) = open(&path) else { continue };
        let mut pipe = Pipe { stream };
        if pipe.send(0, &json!({ "v": 1, "client_id": client_id })).is_err() {
            continue;
        }
        match pipe.receive() {
            Ok(v) if v.get("evt").and_then(Value::as_str) == Some("READY") => {
                let user = parse_ready_user(&v);
                return Some((pipe, user));
            }
            _ => continue,
        }
    }
    None
}

pub const OAUTH_PORT: u16 = 48271;
pub const OAUTH_REDIRECT: &str = "http://127.0.0.1:48271/callback";

pub enum DesktopAuthResult {
    Authorized(DiscordUser),
    Denied,
    NotAvailable,
}

/// Triggers Discord's native in-app Authorize dialog directly over local IPC (no browser).
/// Falls back cleanly to `NotAvailable` if the Discord desktop app isn't running or rejects IPC auth.
pub fn authorize_in_discord_app(client_id: &str) -> DesktopAuthResult {
    let cid = client_id.trim();
    if cid.is_empty() {
        return DesktopAuthResult::NotAvailable;
    }
    let Some((mut pipe, ready_user)) = connect(cid) else {
        return DesktopAuthResult::NotAvailable;
    };
    let Some(user) = ready_user else {
        return DesktopAuthResult::NotAvailable;
    };
    let nonce = uuid::Uuid::new_v4().to_string();
    let payload = json!({
        "cmd": "AUTHORIZE",
        "args": {
            "client_id": cid,
            "scopes": ["identify"],
        },
        "nonce": nonce,
    });
    if pipe.send(1, &payload).is_err() {
        return DesktopAuthResult::NotAvailable;
    }
    loop {
        let Ok(resp) = pipe.receive() else {
            return DesktopAuthResult::NotAvailable;
        };
        if resp.get("nonce").and_then(Value::as_str) != Some(nonce.as_str()) {
            continue;
        }
        if resp.get("evt").and_then(Value::as_str) == Some("ERROR") {
            let msg = resp
                .pointer("/data/message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_lowercase();
            let code = resp.pointer("/data/code").and_then(Value::as_i64).unwrap_or(0);
            if code == 5000 || msg.contains("denied") || msg.contains("cancel") {
                return DesktopAuthResult::Denied;
            }
            return DesktopAuthResult::NotAvailable;
        }
        if resp.pointer("/data/code").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
            return DesktopAuthResult::Authorized(user);
        }
        return DesktopAuthResult::NotAvailable;
    }
}

pub fn authorize_url(client_id: &str) -> String {
    format!(
        "https://discord.com/oauth2/authorize?client_id={}&response_type=token&redirect_uri=http%3A%2F%2F127.0.0.1%3A{}%2Fcallback&scope=identify&prompt=consent",
        client_id.trim(),
        OAUTH_PORT
    )
}

pub async fn fetch_me(http: &reqwest::Client, access_token: &str) -> Result<DiscordUser, String> {
    // Retry on transient network errors (Android suspends background sockets while Chrome is in foreground during OAuth)
    let mut resp = None;
    let mut last_err = String::new();
    for attempt in 0..6u64 {
        match http
            .get("https://discord.com/api/v10/users/@me")
            .header("Authorization", format!("Bearer {}", access_token.trim()))
            .header("User-Agent", "Cadenza")
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(r) => {
                resp = Some(r);
                break;
            }
            Err(e) => {
                last_err = e.to_string();
                tokio::time::sleep(Duration::from_millis(600 * (attempt + 1))).await;
            }
        }
    }
    let resp = resp.ok_or_else(|| format!("Couldn't reach Discord to fetch your profile ({last_err})."))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        return Err(format!("Discord rejected the authorization token (HTTP {code}). Try authorizing again."));
    }
    let u: Value = resp.json().await.map_err(|_| "Discord sent an unexpected profile reply.".to_string())?;
    parse_user_obj(&u).ok_or_else(|| "Couldn't read your Discord profile.".to_string())
}

fn parse_ready_user(v: &Value) -> Option<DiscordUser> {
    parse_user_obj(v.pointer("/data/user")?)
}

fn parse_user_obj(u: &Value) -> Option<DiscordUser> {
    let id = u.get("id").and_then(Value::as_str)?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let username = u.get("username").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let display_name = u
        .get("global_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| username.clone());
    let avatar_url = u
        .get("avatar")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|hash| format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=256"));
    let banner_url = u
        .get("banner")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|hash| format!("https://cdn.discordapp.com/banners/{id}/{hash}.png?size=600"));
    let banner_color = u
        .get("banner_color")
        .and_then(Value::as_str)
        .and_then(|hex| u32::from_str_radix(hex.trim_start_matches('#'), 16).ok())
        .or_else(|| u.get("accent_color").and_then(Value::as_u64).map(|n| n as u32));
    Some(DiscordUser { id, username, display_name, avatar_url, banner_url, banner_color })
}

#[cfg(unix)]
fn socket_paths() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(v) = std::env::var(var) {
            dirs.push(std::path::PathBuf::from(v));
        }
    }
    dirs.push("/tmp".into());
    // flatpak and snap builds of discord keep their socket one folder down
    let mut all = Vec::new();
    for d in dirs {
        for sub in ["", "app/com.discordapp.Discord", "snap.discord", ".flatpak/dev.vencord.Vesktop/xdg-run"] {
            for i in 0..10 {
                all.push(d.join(sub).join(format!("discord-ipc-{i}")));
            }
        }
    }
    all
}

#[cfg(windows)]
fn socket_paths() -> Vec<std::path::PathBuf> {
    (0..10).map(|i| std::path::PathBuf::from(format!(r"\\.\pipe\discord-ipc-{i}"))).collect()
}

#[cfg(unix)]
fn open(path: &std::path::Path) -> Option<Stream> {
    let s = std::os::unix::net::UnixStream::connect(path).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    Some(s)
}

#[cfg(windows)]
fn open(path: &std::path::Path) -> Option<Stream> {
    std::fs::OpenOptions::new().read(true).write(true).open(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_discords_rules() {
        assert_eq!(line("  ", 128), None);
        assert_eq!(line("a", 128).unwrap().chars().count(), 2);
        assert_eq!(line(&"x".repeat(200), 128).unwrap().chars().count(), 128);
        assert_eq!(fill("{artist} on {app}", "Song", "Someone", ""), "Someone on Cadenza");
    }
}
