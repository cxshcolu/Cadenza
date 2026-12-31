// follows the song for discord and the scrobble sites, now playing once it starts, a scrobble once enough was heard, and discord's status kept in step

use super::settings_prefs::{pref_bool, pref_f32, pref_str};
use crate::backend::Backend;
use cadenza_core::integrations::discord::{fill, line, Activity};
use cadenza_core::integrations::scrobble::{Accounts, Listen, LASTFM_KEY, LASTFM_SECRET};
use cadenza_core::library::AppSettings;
use cadenza_core::youtube::models::SongItem;
use std::time::{SystemTime, UNIX_EPOCH};

// last.fm's own rule, a song must be longer than 30 seconds and counts once half of it (or four minutes) was heard
const SHORTEST: f64 = 30.0;
const LONGEST_WAIT: f64 = 240.0;

// discord is told at most this often, plus on every song, pause or seek
const PRESENCE_EVERY: f32 = 15.0;

// seconds heard between saves of the song playing now
const CHECKPOINT_EVERY: f64 = 30.0;

pub(crate) const GITHUB_URL: &str = "https://github.com/CoLuMOR-DEV/Cadenza";
const PAUSED_BADGE_URL: &str = "https://raw.githubusercontent.com/CoLuMOR-DEV/Cadenza/main/native/assets/app-icons/paused.png";

#[derive(Default)]
pub(crate) struct Integrations {
    song_id: Option<String>,
    // the song being listened to, kept so its real listening time can be saved when it ends
    song: Option<SongItem>,
    listened: f64,
    last_tick: f32,
    started_unix: i64,
    // the same start in milliseconds, which the play counted here and the listen sent to paired devices both carry
    started_ms: i64,
    // how much had been heard when the listen was last written down
    checkpointed: f64,
    now_sent: bool,
    scrobbled: bool,
    // artist portrait url for Discord's small corner badge while playing
    artist_avatar: Option<String>,
    avatar_requested_for: Option<String>,
    // what discord was last told (song_id, playing, anchor_sec, has_avatar), and when
    presence: Option<(String, bool, i64, bool)>,
    presence_at: f32,
    pub last_error: Option<String>,
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Integrations {
    // the song that just ended, when it was started and how long it was really heard
    pub fn take_listen(&mut self) -> Option<(SongItem, i64, i64)> {
        let song = self.song.take()?;
        Some((song, self.started_ms, (self.listened * 1000.0) as i64))
    }

    pub fn started_ms(&self) -> i64 {
        self.started_ms
    }

    pub fn song_started(&mut self, song: &SongItem, now: f32) {
        self.song_id = Some(song.id.clone());
        self.song = Some(song.clone());
        self.listened = 0.0;
        self.last_tick = now;
        self.started_ms = unix_ms();
        self.started_unix = self.started_ms / 1000;
        self.checkpointed = 0.0;
        self.now_sent = false;
        self.scrobbled = false;
        self.artist_avatar = None;
        self.avatar_requested_for = None;
        self.presence = None;
    }

    pub fn set_artist_avatar(&mut self, song_id: &str, url: String) {
        if self.song_id.as_deref() == Some(song_id) && !url.is_empty() {
            self.artist_avatar = discord_avatar_url(&url);
            // force an immediate Discord refresh so the artist badge appears right away
            self.presence = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, backend: &Backend, settings: &AppSettings, song: Option<&SongItem>, position: f64, duration: f64, playing: bool, now: f32) {
        let dt = (now - self.last_tick).clamp(0.0, 1.0) as f64;
        self.last_tick = now;
        if playing && song.is_some() {
            self.listened += dt;
        }
        // written down every half a minute heard, so closing the app mid song still counts it next time
        if self.listened - self.checkpointed >= CHECKPOINT_EVERY {
            if let Some(song) = &self.song {
                self.checkpointed = self.listened;
                backend.checkpoint_listen(song.clone(), self.started_ms, (self.listened * 1000.0) as i64);
            }
        }
        if let Some(song) = song.filter(|s| self.song_id.as_deref() == Some(s.id.as_str())) {
            self.scrobble(backend, settings, song, position, duration, playing);
        }
        self.presence(backend, settings, song, position, duration, playing, now);
    }

    fn scrobble(&mut self, backend: &Backend, settings: &AppSettings, song: &SongItem, position: f64, duration: f64, playing: bool) {
        let accounts = accounts(settings);
        if !scrobbling_on(settings) || (!accounts.lastfm_ready() && !accounts.listenbrainz_ready()) {
            return;
        }
        let length = if duration > 0.0 { duration } else { song.duration.unwrap_or(0) as f64 };
        if playing && !self.now_sent && position > 1.0 {
            self.now_sent = true;
            backend.now_playing(accounts.clone(), listen(song, length, self.started_unix));
        }
        let share = pref_f32(settings, &["integrations", "scrobbleAt"], 0.5).clamp(0.3, 1.0) as f64;
        let needed = (length * share).min(LONGEST_WAIT);
        if !self.scrobbled && length > SHORTEST && self.listened >= needed {
            self.scrobbled = true;
            backend.scrobble(accounts, listen(song, length, self.started_unix));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn presence(&mut self, backend: &Backend, settings: &AppSettings, song: Option<&SongItem>, position: f64, duration: f64, playing: bool, now: f32) {
        let on = pref_bool(settings, &["integrations", "discord", "enabled"], true);
        let clear_on_pause = pref_bool(settings, &["integrations", "discord", "clearOnPause"], false);
        let wanted = song.filter(|_| on && (playing || !clear_on_pause));
        let Some(song) = wanted else {
            if self.presence.take().is_some() || now - self.presence_at > PRESENCE_EVERY * 4.0 {
                self.presence_at = now;
                backend.presence(None);
            }
            return;
        };
        if self.avatar_requested_for.as_deref() != Some(song.id.as_str()) {
            self.avatar_requested_for = Some(song.id.clone());
            self.artist_avatar = None;
            let first_artist = song
                .artists
                .first()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| song.artist_names());
            if !first_artist.trim().is_empty() {
                backend.artist_avatar(song.id.clone(), first_artist);
            }
        }
        // while paused, anchor to the static position (not wall-clock unix_now) so we never spam Discord IPC and hit rate limits
        let anchor = if playing { unix_now() - position as i64 } else { position.round() as i64 };
        let has_avatar = self.artist_avatar.is_some();
        let state_changed = self.presence.as_ref().is_none_or(|(id, was_playing, _, had_av)| {
            *id != song.id || *was_playing != playing || *had_av != has_avatar
        });
        let seeked = self.presence.as_ref().is_some_and(|(_, was_playing, at, _)| {
            *was_playing == playing && (at - anchor).abs() > 2
        });
        if !state_changed && !seeked {
            // while paused, stay completely quiet after sending the initial Paused status; while playing, refresh at most every PRESENCE_EVERY
            if !playing || now - self.presence_at < PRESENCE_EVERY {
                return;
            }
        }
        self.presence = Some((song.id.clone(), playing, anchor, has_avatar));
        self.presence_at = now;
        let client = pref_str(settings, &["integrations", "discord", "clientId"], "").trim().to_string();
        if !client.is_empty() {
            backend.discord_client(client);
        }
        backend.presence(Some(activity_with_avatar(settings, song, position, duration, playing, self.artist_avatar.as_deref())));
    }
}

// upgrades tiny lh3.googleusercontent.com thumbnails to crisp 544x544 square art for Discord
fn discord_cover_url(raw: &str) -> Option<String> {
    let url = raw.trim();
    if !url.starts_with("https://") {
        return None;
    }
    if let Some((head, tail)) = url.rsplit_once('=') {
        if tail.contains('w') && tail.contains('h') {
            return Some(format!("{head}=w544-h544-l90-rj"));
        }
    }
    Some(url.to_string())
}

// crisp 256x256 artist profile photo for Discord's small corner badge
fn discord_avatar_url(raw: &str) -> Option<String> {
    let url = raw.trim();
    if !url.starts_with("https://") {
        return None;
    }
    if let Some((head, tail)) = url.rsplit_once('=') {
        if tail.contains('w') && tail.contains('h') {
            return Some(format!("{head}=w256-h256-l90-rj"));
        }
    }
    Some(url.to_string())
}

// discord's status for a song, the same one the settings page previews
pub(crate) fn activity(settings: &AppSettings, song: &SongItem, position: f64, duration: f64, playing: bool) -> Activity {
    activity_with_avatar(settings, song, position, duration, playing, None)
}

fn activity_with_avatar(settings: &AppSettings, song: &SongItem, position: f64, duration: f64, playing: bool, artist_avatar: Option<&str>) -> Activity {
    let artist = song.artist_names();
    let album = song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let text = |key: &str, default: &str, max: usize| line(&fill(pref_str(settings, &["integrations", "discord", key], default), &song.title, &artist, &album), max);
    let listening = pref_str(settings, &["integrations", "discord", "kind"], "listening") != "playing";
    let length = if duration > 0.0 { duration } else { song.duration.unwrap_or(0) as f64 };
    let (start_ms, end_ms) = if playing && length > 0.0 {
        let start = unix_ms() - (position * 1000.0) as i64;
        (Some(start), listening.then_some(start + (length * 1000.0) as i64))
    } else {
        (None, None)
    };
    let is_local = song.source.as_deref() == Some("local") || song.id.starts_with("local:");
    let song_url = (!is_local && !song.id.is_empty()).then(|| format!("https://music.youtube.com/watch?v={}", song.id));
    let artist_url = song
        .artists
        .first()
        .and_then(|a| a.id.as_deref())
        .filter(|id| !id.is_empty())
        .map(|id| format!("https://music.youtube.com/channel/{id}"));

    let mut buttons = Vec::new();
    if pref_bool(settings, &["integrations", "discord", "buttons"], true) {
        if let Some(ref url) = song_url {
            buttons.push(("Play on YouTube Music".to_string(), url.clone()));
        }
        buttons.push(("Get Cadenza".to_string(), GITHUB_URL.to_string()));
    }

    let state_line = if playing {
        text("state", "{artist}", 128)
    } else {
        line(&format!("Paused · {}", if artist.is_empty() { "Cadenza" } else { &artist }), 128)
    };
    let large_text = text("largeText", "{album}", 128).or_else(|| Some("Cadenza".to_string()));
    // when playing: show the artist's profile picture in the corner badge; when paused: switch to a clean Paused icon badge
    let (small_image, small_text) = if playing {
        (
            artist_avatar.map(str::to_string),
            line(if artist.is_empty() { "Cadenza" } else { &artist }, 128),
        )
    } else {
        (
            Some(PAUSED_BADGE_URL.to_string()),
            Some("Paused".to_string()),
        )
    };

    Activity {
        kind: if listening { 2 } else { 0 },
        // show "Listening to <Artist>" in Discord's member list when listening, just like Spotify
        status_display_type: if listening { 1 } else { 0 },
        details: text("details", "{name}", 128),
        details_url: song_url.clone(),
        state: state_line,
        state_url: artist_url,
        large_image: discord_cover_url(&song.thumbnail),
        large_text,
        large_url: song_url,
        small_image,
        small_text,
        start_ms,
        end_ms,
        buttons,
    }
}

pub(crate) fn scrobbling_on(settings: &AppSettings) -> bool {
    pref_bool(settings, &["integrations", "scrobble"], true)
}

// the accounts as settings keep them, with the build's own last.fm key when nobody added one
pub(crate) fn accounts(settings: &AppSettings) -> Accounts {
    let own = |k: &str| pref_str(settings, &["integrations", "lastfm", k], "").trim().to_string();
    let key = Some(own("key")).filter(|k| !k.is_empty()).or_else(|| LASTFM_KEY.map(str::to_string)).unwrap_or_default();
    let secret = Some(own("secret")).filter(|k| !k.is_empty()).or_else(|| LASTFM_SECRET.map(str::to_string)).unwrap_or_default();
    Accounts {
        lastfm_key: key,
        lastfm_secret: secret,
        lastfm_session: own("session"),
        listenbrainz_token: pref_str(settings, &["integrations", "listenbrainz", "token"], "").trim().to_string(),
    }
}

fn listen(song: &SongItem, length: f64, started: i64) -> Listen {
    Listen {
        title: song.title.clone(),
        artist: song.artists.first().map(|a| a.name.clone()).unwrap_or_else(|| song.artist_names()),
        album: song.album.as_ref().map(|a| a.name.clone()),
        duration_secs: (length > 0.0).then_some(length as i64),
        started_at: started,
        video_id: (song.source.is_none()).then(|| song.id.clone()),
    }
}
