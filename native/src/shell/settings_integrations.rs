// the integrations page in settings, discord's status with a live preview of what friends see, plus last.fm and listenbrainz scrobbling

use super::integrations::{accounts, activity, scrobbling_on};
use super::settings::{action_pill, back_button, card_group, light_badge, page_title, row_divider, section_title, slider_row, toggle_row};
use super::settings_prefs::{pref_bool, pref_f32, pref_str, set_pref};
use super::Shell;
use crate::backend::Backend;
use crate::gfx::{Color, Rect};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, El, Painter, Ui};
use crate::widgets::{hover, text_field, TextFieldOpts};
use cadenza_core::integrations::discord::DiscordStatus;
use cadenza_core::youtube::models::{AlbumRef, ArtistRef, SongItem};
use serde_json::json;

const GREEN: Color = Color::hex(0x4ade80);
const HUB_BG: Color = Color::hex(0x1f1f1f);
// discord's own dark popout colours, so the preview reads like the real thing
const DC_CARD: Color = Color::hex(0x111214);
const DC_TEXT: Color = Color::hex(0xdbdee1);
const DC_MUTED: Color = Color::hex(0xb5bac1);
const DC_BUTTON: Color = Color::hex(0x4e5058);

// the text being typed on these pages, copied from settings when a page opens and written back as it changes
#[derive(Default)]
pub(crate) struct IntegrationsUi {
    pub sub: Option<&'static str>,
    loaded: bool,
    details: String,
    state: String,
    large_text: String,
    client_id: String,
    lb_token: String,
    lfm_key: String,
    lfm_secret: String,
    pub lastfm_waiting: bool,
    pub lb_checking: bool,
    pub discord_waiting: bool,
    pub spotify_url: String,
    pub spotify_client_id: String,
    pub spotify_waiting: bool,
    pub spotify_loading_lists: bool,
    pub spotify_playlists: Vec<cadenza_core::integrations::spotify::SpotifyPlaylist>,
    pub spotify_import: Option<(String, usize, usize)>,
    pub spotify_disconnect_confirm: bool,
}

impl IntegrationsUi {
    pub fn reset(&mut self) {
        self.sub = None;
        self.loaded = false;
    }
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if !shell.settings_ui.integrations.loaded {
        load_fields(shell);
    }
    if ui.clicked(id("int-back")) {
        shell.settings_ui.integrations.sub = None;
    }
    for (me, sub) in [
        ("int-open-discord", "discord"),
        ("int-open-spotify", "spotify"),
        ("int-open-lastfm", "lastfm"),
        ("int-open-lb", "listenbrainz"),
    ] {
        if ui.clicked(id(me)) {
            shell.settings_ui.integrations.sub = Some(sub);
            if sub == "spotify" {
                maybe_load_spotify_playlists(shell);
            }
        }
    }
    match shell.settings_ui.integrations.sub {
        Some("discord") => discord_page(shell, ui, dirty),
        Some("spotify") => spotify_page(shell, ui, dirty),
        Some("lastfm") => lastfm_page(shell, ui, dirty),
        Some("listenbrainz") => listenbrainz_page(shell, ui, dirty),
        _ => hub(shell, ui, dirty),
    }
}

fn load_fields(shell: &mut Shell) {
    let s = &shell.settings;
    let f = &mut shell.settings_ui.integrations;
    f.details = pref_str(s, &["integrations", "discord", "details"], "{name}").to_string();
    f.state = pref_str(s, &["integrations", "discord", "state"], "{artist}").to_string();
    f.large_text = pref_str(s, &["integrations", "discord", "largeText"], "{album}").to_string();
    f.client_id = pref_str(s, &["integrations", "discord", "clientId"], "").to_string();
    f.spotify_client_id = pref_str(s, &["integrations", "spotify", "clientId"], "").to_string();
    f.lb_token = pref_str(s, &["integrations", "listenbrainz", "token"], "").to_string();
    f.lfm_key = pref_str(s, &["integrations", "lastfm", "key"], "").to_string();
    f.lfm_secret = pref_str(s, &["integrations", "lastfm", "secret"], "").to_string();
    f.loaded = true;
}

fn hub<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let s = &shell.settings;
    let discord_on = pref_bool(s, &["integrations", "discord", "enabled"], true);
    let (discord_line, discord_live) = match (discord_on, shell.backend.discord_status()) {
        (false, _) => ("Off".to_string(), false),
        (true, DiscordStatus::Connected) => ("Showing on your profile".to_string(), true),
        (true, _) if discord_client_missing(shell) => ("Needs an application ID".to_string(), false),
        (true, _) => ("Waiting for the Discord app".to_string(), false),
    };
    let lfm_user = pref_str(s, &["integrations", "lastfm", "user"], "").to_string();
    let lb_user = pref_str(s, &["integrations", "listenbrainz", "user"], "").to_string();
    let sp_line = if let Some((ref lbl, done, total)) = shell.settings_ui.integrations.spotify_import {
        format!("Importing {lbl} ({done}/{total})…")
    } else {
        "Import playlists by link or Exportify (.csv / .json)".to_string()
    };
    let signed = |user: &str| if user.is_empty() { "Not connected".to_string() } else { format!("Signed in as {user}") };

    let scrobble = scrobbling_on(s);
    let at = pref_f32(s, &["integrations", "scrobbleAt"], 0.5).clamp(0.3, 1.0);
    let (r_scrob, f_scrob) = toggle_row(ui, id("int-scrobble"), Some("chart"), "Scrobble", scrobble);
    let (r_at, at_changed) = slider_row(ui, id("int-scrobble-at"), "Scrobble after", format!("{}%", (at * 100.0).round() as i32), at, 0.3, 1.0, 0.05);
    if f_scrob {
        set_pref(&mut shell.settings, &["integrations", "scrobble"], json!(!scrobble));
        *dirty = true;
    }
    if let Some(v) = at_changed {
        set_pref(&mut shell.settings, &["integrations", "scrobbleAt"], json!(v));
        *dirty = true;
    }
    let mut note = None;
    if let Some(err) = shell.integrations.last_error.clone() {
        note = Some(text(crate::i18n::tr(format!("{err} didn't take the last scrobble. It'll keep trying with the next song.").into()), font(12.5, TEXT_SECONDARY)).margin(10.0, 0.0, 0.0, 8.0));
    }

    col()
        .w_full()
        .gap(12.0)
        .child(page_title("Integrations"))
        .child(hub_card(ui, "int-open-discord", "share", "Discord", discord_line, discord_live))
        .child(hub_card(ui, "int-open-spotify", "spotify", "Spotify", sp_line, shell.settings_ui.integrations.spotify_import.is_some()))
        .child(hub_card(ui, "int-open-lastfm", "chart", "Last.fm", signed(&lfm_user), !lfm_user.is_empty()))
        .child(hub_card(ui, "int-open-lb", "music", "ListenBrainz", signed(&lb_user), !lb_user.is_empty()))
        .child(section_title("Scrobbling"))
        .child(card_group().child(r_scrob).child(row_divider()).child(r_at))
        .child_opt(note)
}

fn hub_card<'a>(ui: &mut Ui, me: &'static str, glyph: &'static str, title: &'static str, line: String, live: bool) -> El<'a> {
    let me = id(me);
    let h = hover(ui, me);
    row()
        .id(me)
        .w_full()
        .pad(16.0, 18.0, 16.0, 18.0)
        .gap(14.0)
        .radius(26.0)
        .bg(HUB_BG.lerp(Color::hex(0x2a2a2a), h))
        .child(light_badge(glyph))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(row().gap(7.0).align_center().child(text(title, bold(15.5, TEXT))).child_if(live, || div().size(7.0, 7.0).radius(3.5).bg(GREEN)))
                .child(text(line, font(12.5, TEXT_SECONDARY).lines(1))),
        )
        .child(icon("chevron", 15.0, TEXT_SECONDARY))
}

fn discord_client_missing(shell: &Shell) -> bool {
    option_env!("DISCORD_CLIENT_ID").is_none() && pref_str(&shell.settings, &["integrations", "discord", "clientId"], "").trim().is_empty()
}

fn discord_client_id(shell: &Shell) -> String {
    let custom = pref_str(&shell.settings, &["integrations", "discord", "clientId"], "").trim().to_string();
    if !custom.is_empty() {
        custom
    } else {
        option_env!("DISCORD_CLIENT_ID")
            .map(str::to_string)
            .or_else(|| std::env::var("DISCORD_CLIENT_ID").ok())
            .unwrap_or_default()
    }
}

pub(crate) fn saved_discord_user(settings: &cadenza_core::library::AppSettings) -> Option<cadenza_core::integrations::discord::DiscordUser> {
    let acc = settings.prefs.pointer("/integrations/discord/account")?;
    let id = acc.get("id").and_then(|v| v.as_str())?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let username = acc.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let display_name = acc.get("displayName").and_then(|v| v.as_str()).unwrap_or(&username).to_string();
    let avatar_url = acc.get("avatarUrl").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let banner_url = acc.get("bannerUrl").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let banner_color = acc.get("bannerColor").and_then(|v| v.as_u64()).map(|n| n as u32);
    Some(cadenza_core::integrations::discord::DiscordUser {
        id,
        username,
        display_name,
        avatar_url,
        banner_url,
        banner_color,
    })
}

pub(crate) fn active_discord_user(shell: &Shell) -> Option<cadenza_core::integrations::discord::DiscordUser> {
    if pref_bool(&shell.settings, &["integrations", "discord", "unlinked"], false) {
        return None;
    }
    saved_discord_user(&shell.settings).or_else(|| shell.backend.discord_user())
}

pub(crate) fn start_discord_auth(shell: &mut Shell) {
    let cid = discord_client_id(shell);
    shell.settings_ui.integrations.discord_waiting = true;
    shell.backend.discord_authorize(cid);
    shell.toast("Approve Cadenza in your browser to connect Discord.".into());
}

pub(crate) fn cancel_discord_auth(shell: &mut Shell) {
    if shell.settings_ui.integrations.discord_waiting || shell.onboarding.awaiting_discord {
        shell.settings_ui.integrations.discord_waiting = false;
        shell.onboarding.awaiting_discord = false;
        shell.backend.discord_authorize_cancel();
    }
}

pub(crate) fn unauthorize_discord(shell: &mut Shell) {
    cancel_discord_auth(shell);
    let prev_rid = super::settings_prefs::registered_id(&shell.settings);
    let u = super::settings_prefs::supabase_url(&shell.settings);
    let k = super::settings_prefs::supabase_anon_key(&shell.settings);
    let google_on = super::settings_prefs::google_connected(&shell.settings);
    set_pref(&mut shell.settings, &["integrations", "discord", "account"], json!(null));
    set_pref(&mut shell.settings, &["integrations", "discord", "unlinked"], json!(true));
    if google_on {
        if !prev_rid.is_empty() {
            shell.backend.unbind_provider(u, k, prev_rid, "discord".into());
        }
        shell.toast("Discord unbound from your Cadenza account.".into());
    } else {
        if !prev_rid.is_empty() {
            shell.backend.switch_to_guest_library(prev_rid);
        }
        set_pref(&mut shell.settings, &["profile", "registeredId"], json!(""));
        shell.toast("Signed out — switched back to your local Guest space.".into());
    }
    shell.backend.update_settings(shell.settings.clone());
    shell.refresh_greeting();
}

fn discord_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let s = &shell.settings;
    let on = pref_bool(s, &["integrations", "discord", "enabled"], true);
    let hide = pref_bool(s, &["integrations", "discord", "clearOnPause"], false);
    let buttons = pref_bool(s, &["integrations", "discord", "buttons"], true);
    let listening = pref_str(s, &["integrations", "discord", "kind"], "listening") != "playing";
    let (r_on, f_on) = toggle_row(ui, id("dc-on"), Some("share"), "Show on my profile", on);
    let (r_hide, f_hide) = toggle_row(ui, id("dc-hide"), Some("pause"), "Hide while paused", hide);
    let (r_btn, f_btn) = toggle_row(ui, id("dc-buttons"), Some("link"), "Buttons", buttons);
    for (flip, key, was) in [(f_on, "enabled", on), (f_hide, "clearOnPause", hide), (f_btn, "buttons", buttons)] {
        if flip {
            set_pref(&mut shell.settings, &["integrations", "discord", key], json!(!was));
            *dirty = true;
        }
    }
    for (i, kind) in ["listening", "playing"].iter().enumerate() {
        if ui.clicked(id_at("dc-kind", i)) {
            set_pref(&mut shell.settings, &["integrations", "discord", "kind"], json!(kind));
            *dirty = true;
        }
    }
    let kinds = ["Listening", "Playing"].iter().enumerate().fold(row().gap(7.0), |r, (i, label)| r.child(chip(ui, id_at("dc-kind", i), label, (i == 0) == listening)));

    let fields = [
        ("dc-details", "Top line", "details", 0usize),
        ("dc-state", "Second line", "state", 1),
        ("dc-large", "Cover hover text", "largeText", 2),
    ];
    let mut lines = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(12.0);
    for (me, label, key, slot) in fields {
        let value = match slot {
            0 => &mut shell.settings_ui.integrations.details,
            1 => &mut shell.settings_ui.integrations.state,
            _ => &mut shell.settings_ui.integrations.large_text,
        };
        let (field, changed, _) = text_field(ui, id(me), value, TextFieldOpts { placeholder: "Leave empty to hide this line", max_len: 120, ..TextFieldOpts::default() });
        if changed {
            let v = value.clone();
            set_pref(&mut shell.settings, &["integrations", "discord", key], json!(v));
            *dirty = true;
        }
        lines = lines.child(col().gap(6.0).child(text(label, bold(12.5, TEXT_SECONDARY)).margin(0.0, 0.0, 0.0, 4.0)).child(field));
    }
    let tokens = ["{name}", "{artist}", "{album}", "{app}"].iter().fold(row().gap(6.0).wrap(), |r, t| {
        r.child(row().px(9.0).py(4.0).radius(999.0).bg(Color::WHITE.with_alpha(0.08)).child(text(*t, font(11.5, TEXT_SECONDARY))))
    });
    lines = lines.child(tokens);

    let (id_field, id_changed, _) = text_field(
        ui,
        id("dc-client"),
        &mut shell.settings_ui.integrations.client_id,
        TextFieldOpts { placeholder: if option_env!("DISCORD_CLIENT_ID").is_some() { "Built in" } else { "Application ID" }, max_len: 24, digits_only: true, ..TextFieldOpts::default() },
    );
    if id_changed {
        let v = shell.settings_ui.integrations.client_id.clone();
        set_pref(&mut shell.settings, &["integrations", "discord", "clientId"], json!(v));
        *dirty = true;
    }

    let preview = discord_preview(shell, ui);
    col()
        .w_full()
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Discord Rich Presence"))
        .child(
            text(
                "Shows what you're listening to on Discord automatically whenever Discord Desktop is running — no sign-in required.",
                font(12.5, TEXT_SECONDARY),
            )
            .margin(0.0, 0.0, 12.0, 2.0),
        )
        .child(preview)
        .child(card_group().margin(14.0, 0.0, 0.0, 0.0).child(r_on).child(row_divider()).child(r_hide).child(row_divider()).child(r_btn))
        .child(section_title("Activity"))
        .child(kinds.margin(0.0, 0.0, 0.0, 4.0))
        .child(section_title("Lines"))
        .child(lines)
        .child(section_title("Discord app"))
        .child(card_group().pad(14.0, 14.0, 14.0, 14.0).child(id_field))
}

fn chip<'a>(ui: &mut Ui, me: crate::ui::Id, label: &'static str, active: bool) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .px(14.0)
        .py(8.0)
        .radius(999.0)
        .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
        .child(text(label, bold(13.0, if active { Color::BLACK } else { TEXT })))
}

// what friends see in discord, the playing song or a stand-in, built from the same activity discord is sent
fn discord_preview<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let sample = SongItem {
        id: "dQw4w9WgXcQ".into(),
        title: "Song name".into(),
        artists: vec![ArtistRef { name: "Artist".into(), id: None }],
        album: Some(AlbumRef { id: String::new(), name: "Album".into() }),
        duration: Some(214),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let playing = shell.playing();
    let song = shell.current.clone().unwrap_or(sample);
    let (position, duration) = if shell.current.is_some() { (shell.player.position(), shell.player.duration()) } else { (72.0, 214.0) };
    let a = activity(&shell.settings, &song, position, duration, playing || shell.current.is_none());
    let scale = 2.0;
    let cover = a.large_image.as_deref().and_then(|url| shell.images.get(&shell.backend, url, 80.0, 80.0, scale));
    let heading = if a.kind == 2 { "LISTENING TO CADENZA" } else { "PLAYING CADENZA" };
    let art = match cover {
        Some(img) => image(img).size(80.0, 80.0).radius(10.0).clip(),
        None => row().size(80.0, 80.0).radius(10.0).center().bg(Color::hex(0x2b2d31)).child(icon("music", 26.0, DC_MUTED)),
    };
    let mut words = col().grow(1.0).min_w(0.0).gap(3.0).justify_center();
    if let Some(d) = a.details.clone() {
        words = words.child(text(d, bold(14.0, DC_TEXT).lines(1)));
    }
    if let Some(s) = a.state.clone() {
        words = words.child(text(s, font(13.0, DC_MUTED).lines(1)));
    }
    if let Some(t) = a.large_text.clone() {
        words = words.child(text(t, font(12.0, DC_MUTED).lines(1)));
    }
    let progress = if a.end_ms.is_some() && duration > 0.0 { (position / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let bar = if a.end_ms.is_some() {
        Some(
            col()
                .w_full()
                .gap(4.0)
                .margin(10.0, 0.0, 0.0, 0.0)
                .child(paint(move |p: &mut Painter<'_>, r: Rect| {
                    p.scene.fill(Rect::new(r.x, r.y, r.w, 4.0), 2.0, DC_BUTTON);
                    p.scene.fill(Rect::new(r.x, r.y, r.w * progress, 4.0), 2.0, Color::WHITE);
                }).w_full().h(4.0))
                .child(row().justify_between().child(text(clock(position), font(11.0, DC_MUTED))).child(text(clock(duration), font(11.0, DC_MUTED)))),
        )
    } else if a.start_ms.is_some() {
        Some(text(crate::i18n::tr(format!("{} elapsed", clock(position)).into()), font(12.0, DC_MUTED)).margin(8.0, 0.0, 0.0, 0.0))
    } else {
        None
    };
    let mut card = col()
        .w_full()
        .max_w(420.0)
        .p(16.0)
        .radius(18.0)
        .bg(DC_CARD)
        .stroke(1.0, Color::WHITE.with_alpha(0.06))
        .child(text(heading, bold(11.5, DC_TEXT).tracking(0.04)).margin(0.0, 0.0, 10.0, 0.0))
        .child(row().w_full().gap(12.0).child(art).child(words))
        .child_opt(bar);
    for (i, (label, _)) in a.buttons.iter().enumerate() {
        let me = id_at("dc-preview-btn", i);
        let h = hover(ui, me);
        card = card.child(
            row().id(me).w_full().h(32.0).radius(6.0).center().margin(8.0, 0.0, 0.0, 0.0).bg(DC_BUTTON.lerp(Color::hex(0x6d6f78), h)).child(text(label.clone(), bold(13.0, Color::WHITE))),
        );
    }
    let caption = if shell.current.is_some() { "Live preview" } else { "Preview, with a stand-in song" };
    col().w_full().gap(8.0).child(card).child(text(caption, font(12.0, TEXT_TERTIARY)).margin(0.0, 0.0, 0.0, 6.0))
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn lastfm_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let user = pref_str(&shell.settings, &["integrations", "lastfm", "user"], "").to_string();
    if ui.clicked(id("lfm-connect")) && !shell.settings_ui.integrations.lastfm_waiting {
        let acc = accounts(&shell.settings);
        shell.settings_ui.integrations.lastfm_waiting = true;
        shell.backend.lastfm_connect(acc.lastfm_key, acc.lastfm_secret);
    }
    if ui.clicked(id("lfm-disconnect")) {
        set_pref(&mut shell.settings, &["integrations", "lastfm", "session"], json!(""));
        set_pref(&mut shell.settings, &["integrations", "lastfm", "user"], json!(""));
        *dirty = true;
    }
    let account = if user.is_empty() {
        let label = if shell.settings_ui.integrations.lastfm_waiting { "Waiting for you in the browser..." } else { "Connect Last.fm" };
        row().p(12.0).child(action_pill(ui, id("lfm-connect"), label, false, true))
    } else {
        row()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(12.0)
            .align_center()
            .child(light_badge("check"))
            .child(text(crate::i18n::tr(format!("Signed in as {user}").into()), bold(14.0, TEXT)).grow(1.0).min_w(0.0))
            .child(action_pill(ui, id("lfm-disconnect"), "Disconnect", true, false))
    };
    let mut keys = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0);
    let built_in = cadenza_core::integrations::scrobble::LASTFM_KEY.is_some();
    for (me, slot, key, hint) in [("lfm-key", 0, "key", "API key"), ("lfm-secret", 1, "secret", "Shared secret")] {
        let value = if slot == 0 { &mut shell.settings_ui.integrations.lfm_key } else { &mut shell.settings_ui.integrations.lfm_secret };
        let placeholder = if built_in { "Built in" } else { hint };
        let (field, changed, _) = text_field(ui, id(me), value, TextFieldOpts { placeholder, max_len: 64, ..TextFieldOpts::default() });
        if changed {
            let v = value.clone();
            set_pref(&mut shell.settings, &["integrations", "lastfm", key], json!(v));
            *dirty = true;
        }
        keys = keys.child(field);
    }
    col()
        .w_full()
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Last.fm"))
        .child(card_group().child(account))
        .child(section_title("Your own API key"))
        .child(keys)
}

fn listenbrainz_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let user = pref_str(&shell.settings, &["integrations", "listenbrainz", "user"], "").to_string();
    if ui.clicked(id("lb-connect")) && !shell.settings_ui.integrations.lb_checking {
        let token = shell.settings_ui.integrations.lb_token.trim().to_string();
        if token.is_empty() {
            shell.toast("Paste your ListenBrainz token first.".into());
        } else {
            shell.settings_ui.integrations.lb_checking = true;
            shell.backend.listenbrainz_check(token);
        }
    }
    if ui.clicked(id("lb-disconnect")) {
        set_pref(&mut shell.settings, &["integrations", "listenbrainz", "token"], json!(""));
        set_pref(&mut shell.settings, &["integrations", "listenbrainz", "user"], json!(""));
        shell.settings_ui.integrations.lb_token.clear();
        *dirty = true;
    }
    let body = if user.is_empty() {
        let (field, _, submitted) = text_field(ui, id("lb-token"), &mut shell.settings_ui.integrations.lb_token, TextFieldOpts { placeholder: "User token", max_len: 64, ..TextFieldOpts::default() });
        if submitted && !shell.settings_ui.integrations.lb_checking && !shell.settings_ui.integrations.lb_token.trim().is_empty() {
            shell.settings_ui.integrations.lb_checking = true;
            shell.backend.listenbrainz_check(shell.settings_ui.integrations.lb_token.trim().to_string());
        }
        let label = if shell.settings_ui.integrations.lb_checking { "Checking..." } else { "Connect" };
        card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(field).child(row().child(action_pill(ui, id("lb-connect"), label, false, true)))
    } else {
        card_group().child(
            row()
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(12.0)
                .align_center()
                .child(light_badge("check"))
                .child(text(crate::i18n::tr(format!("Signed in as {user}").into()), bold(14.0, TEXT)).grow(1.0).min_w(0.0))
                .child(action_pill(ui, id("lb-disconnect"), "Disconnect", true, false)),
        )
    };
    col().w_full().child(back_button(ui, id("int-back"), "Integrations")).child(page_title("ListenBrainz")).child(body)
}

#[allow(dead_code)]
fn mcp_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let on = pref_bool(&shell.settings, &["integrations", "mcp", "enabled"], false);
    let (r_on, flipped) = toggle_row(ui, id("mcp-on"), Some("link"), "Allow AI control", on);
    if flipped {
        set_pref(&mut shell.settings, &["integrations", "mcp", "enabled"], json!(!on));
        *dirty = true;
    }
    if ui.clicked(id("mcp-retry")) {
        shell.backend.mcp_restart();
    }
    if ui.clicked(id("mcp-advanced")) {
        shell.mcp_advanced = !shell.mcp_advanced;
    }

    let exe = std::env::current_exe().ok();
    if ui.clicked(id("mcp-prompt")) {
        if let Some(ref p) = exe {
            if crate::system::copy_text(cadenza_core::mcp::mcp_setup_prompt(p)) {
                shell.toast("Setup prompt copied.".into());
            }
        }
    }
    if ui.clicked(id("mcp-json")) {
        if let Some(ref p) = exe {
            if crate::system::copy_text(cadenza_core::mcp::mcp_config_json(p)) {
                shell.toast("JSON config copied.".into());
            }
        }
    }

    let mut page = col()
        .w_full()
        .gap(10.0)
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Local MCP server"))
        .child(
            text(
                "Expose a local Model Context Protocol (MCP) endpoint so AI assistants like Claude, Cursor, or Antigravity can search, manage your queue, and control playback.",
                font(13.0, TEXT_SECONDARY).line_height(1.45),
            )
            .margin(0.0, 0.0, 6.0, 4.0),
        )
        .child(card_group().child(r_on));

    if on {
        let st = &shell.mcp_status;
        let status_line = if !st.failure.is_empty() {
            format!("Could not listen for MCP clients: {}", st.failure)
        } else if st.listening {
            let noun = if st.clients == 1 { "client" } else { "clients" };
            format!("Listening \u{b7} {} connected {}", st.clients, noun)
        } else {
            "Starting local MCP listener...".to_string()
        };
        let mut status_card = card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(8.0)
            .child(text(status_line, bold(13.5, TEXT)));

        if !st.failure.is_empty() {
            status_card = status_card.child(row().child(action_pill(ui, id("mcp-retry"), "Retry", false, false)));
        }
        if !st.last_tool.is_empty() {
            let suffix = if st.last_failed { " (failed)" } else { "" };
            status_card = status_card.child(text(
                format!("Last agent action \u{b7} {}{} \u{b7} {}", st.last_tool, suffix, st.last_at_hms),
                font(12.5, TEXT_SECONDARY),
            ));
        }

        let adv_label = if shell.mcp_advanced { "Hide advanced" } else { "Advanced" };
        let buttons = row()
            .gap(8.0)
            .child(action_pill(ui, id("mcp-prompt"), "Copy setup prompt", false, true))
            .child(action_pill(ui, id("mcp-advanced"), adv_label, false, false));

        let mut setup_card = card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(10.0)
            .child(text(
                "All requests stay local on your machine. Paste the setup prompt into your AI assistant and keep Cadenza open while connected.",
                font(12.5, TEXT_SECONDARY).line_height(1.4),
            ))
            .child(buttons);

        if shell.mcp_advanced {
            let cfg = exe
                .as_deref()
                .map(cadenza_core::mcp::mcp_config_json)
                .unwrap_or_else(|| "Could not find Cadenza's executable path.".into());
            setup_card = setup_card
                .child(text(cfg, font(12.0, TEXT).line_height(1.35)))
                .child(row().child(action_pill(ui, id("mcp-json"), "Copy JSON config", false, false)));
        }

        page = page.child(status_card).child(setup_card);
    }

    page
}

// what the sign-ins answered, saved into settings
pub(super) fn accept(shell: &mut Shell, news: crate::backend::IntegrationNews) {
    use crate::backend::IntegrationNews;
    match news {
        IntegrationNews::LastfmSignedIn { user, session } => {
            shell.settings_ui.integrations.lastfm_waiting = false;
            set_pref(&mut shell.settings, &["integrations", "lastfm", "session"], json!(session));
            set_pref(&mut shell.settings, &["integrations", "lastfm", "user"], json!(user.clone()));
            shell.backend.update_settings(shell.settings.clone());
            shell.toast(format!("Last.fm connected as {user}."));
        }
        IntegrationNews::LastfmFailed(message) => {
            shell.settings_ui.integrations.lastfm_waiting = false;
            shell.toast(message);
        }
        IntegrationNews::ListenbrainzChecked(result) => {
            shell.settings_ui.integrations.lb_checking = false;
            match result {
                Ok(user) => {
                    let token = shell.settings_ui.integrations.lb_token.trim().to_string();
                    set_pref(&mut shell.settings, &["integrations", "listenbrainz", "token"], json!(token));
                    set_pref(&mut shell.settings, &["integrations", "listenbrainz", "user"], json!(user.clone()));
                    shell.backend.update_settings(shell.settings.clone());
                    shell.toast(format!("ListenBrainz connected as {user}."));
                }
                Err(message) => shell.toast(message),
            }
        }
        IntegrationNews::DiscordAuthorized(result) => {
            shell.settings_ui.integrations.discord_waiting = false;
            match result {
                Ok(user) => {
                    let shown = user.display_name.clone();
                    let dc_uid = user.id.clone();
                    set_pref(
                        &mut shell.settings,
                        &["integrations", "discord", "account"],
                        json!({
                            "id": user.id,
                            "username": user.username,
                            "displayName": user.display_name,
                            "avatarUrl": user.avatar_url,
                            "bannerUrl": user.banner_url,
                            "bannerColor": user.banner_color,
                        }),
                    );
                    set_pref(&mut shell.settings, &["integrations", "discord", "unlinked"], json!(false));
                    let u = super::settings_prefs::supabase_url(&shell.settings);
                    let k = super::settings_prefs::supabase_anon_key(&shell.settings);
                    let rid = super::settings_prefs::registered_id(&shell.settings);
                    if !rid.is_empty() {
                        shell.backend.bind_provider(u, k, rid, "discord", dc_uid);
                    } else {
                        shell.backend.sign_in_provider(u, k, "discord", dc_uid);
                    }
                    shell.backend.update_settings(shell.settings.clone());
                    shell.toast(format!("Discord authorized as {shown}."));
                }
                Err(message) => shell.toast(message),
            }
        }
        IntegrationNews::ScrobbleFailed(site) => shell.integrations.last_error = Some(site),
        IntegrationNews::SpotifyAuthorized(res) => {
            shell.settings_ui.integrations.spotify_waiting = false;
            match res {
                Ok((user, tokens)) => {
                    let name = user.display_name.clone();
                    set_pref(&mut shell.settings, &["integrations", "spotify", "id"], json!(user.id));
                    set_pref(&mut shell.settings, &["integrations", "spotify", "displayName"], json!(user.display_name));
                    set_pref(&mut shell.settings, &["integrations", "spotify", "avatarUrl"], json!(user.avatar_url));
                    set_pref(&mut shell.settings, &["integrations", "spotify", "accessToken"], json!(tokens.access_token));
                    if let Some(rt) = tokens.refresh_token {
                        set_pref(&mut shell.settings, &["integrations", "spotify", "refreshToken"], json!(rt));
                    }
                    set_pref(&mut shell.settings, &["integrations", "spotify", "expiresAt"], json!(tokens.expires_at_unix));
                    shell.backend.update_settings(shell.settings.clone());
                    shell.toast(format!("Spotify connected as {name}."));
                    maybe_load_spotify_playlists(shell);
                }
                Err(msg) => shell.toast(msg),
            }
        }
        IntegrationNews::SpotifyRefreshed(tokens) => {
            set_pref(&mut shell.settings, &["integrations", "spotify", "accessToken"], json!(tokens.access_token));
            if let Some(rt) = tokens.refresh_token {
                set_pref(&mut shell.settings, &["integrations", "spotify", "refreshToken"], json!(rt));
            }
            set_pref(&mut shell.settings, &["integrations", "spotify", "expiresAt"], json!(tokens.expires_at_unix));
            shell.backend.update_settings(shell.settings.clone());
        }
        IntegrationNews::SpotifyPlaylists(res) => {
            shell.settings_ui.integrations.spotify_loading_lists = false;
            match res {
                Ok(lists) => shell.settings_ui.integrations.spotify_playlists = lists,
                Err(msg) => shell.toast(msg),
            }
        }
        IntegrationNews::SpotifyImportProgress { label, done, total } => {
            shell.settings_ui.integrations.spotify_import = Some((label, done, total));
        }
        IntegrationNews::SpotifyImportDone { label, matched, total, songs, is_liked, play_single } => {
            shell.settings_ui.integrations.spotify_import = None;
            if play_single {
                if let Some(first) = songs.into_iter().next() {
                    let title = first.title.clone();
                    shell.pick(first);
                    shell.toast(format!("Playing \u{201c}{title}\u{201d} from Spotify link."));
                }
            } else if is_liked {
                shell.toast(format!("Imported {matched} of {total} Spotify Liked Songs."));
            } else {
                shell.toast(format!("Imported \u{201c}{label}\u{201d} ({matched}/{total} tracks matched)."));
            }
        }
        IntegrationNews::SpotifyImportFailed(msg) => {
            shell.settings_ui.integrations.spotify_import = None;
            shell.toast(msg);
        }
    }
}

pub(crate) fn spotify_client_id(settings: &cadenza_core::library::AppSettings) -> String {
    let custom = pref_str(settings, &["integrations", "spotify", "clientId"], "").trim().to_string();
    if !custom.is_empty() {
        custom
    } else {
        cadenza_core::integrations::spotify::default_client_id()
    }
}

pub(crate) fn spotify_tokens(settings: &cadenza_core::library::AppSettings) -> (Option<String>, Option<String>, i64) {
    let at = pref_str(settings, &["integrations", "spotify", "accessToken"], "").trim().to_string();
    let rt = pref_str(settings, &["integrations", "spotify", "refreshToken"], "").trim().to_string();
    let exp = settings
        .prefs
        .pointer("/integrations/spotify/expiresAt")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    (
        (!at.is_empty()).then_some(at),
        (!rt.is_empty()).then_some(rt),
        exp,
    )
}

fn maybe_load_spotify_playlists(shell: &mut Shell) {
    let (at, rt, exp) = spotify_tokens(&shell.settings);
    let Some(access) = at else { return };
    if shell.settings_ui.integrations.spotify_loading_lists {
        return;
    }
    let cid = spotify_client_id(&shell.settings);
    shell.settings_ui.integrations.spotify_loading_lists = true;
    shell.backend.spotify_fetch_playlists(cid, access, rt, exp);
}

fn spotify_page<'a>(shell: &mut Shell, ui: &mut Ui, _dirty: &mut bool) -> El<'a> {
    let acc = crate::theme::accent();
    let importing = shell.settings_ui.integrations.spotify_import.is_some();

    // 1. Instant URL Import (works with zero Spotify login!)
    let (url_field, _, url_submitted) = text_field(
        ui,
        id("sp-url-input"),
        &mut shell.settings_ui.integrations.spotify_url,
        TextFieldOpts {
            placeholder: "https://open.spotify.com/playlist/...",
            max_len: 260,
            icon: Some("link"),
            clearable: true,
            radius: 11.0,
            ..TextFieldOpts::default()
        },
    );
    let url_ready = !shell.settings_ui.integrations.spotify_url.trim().is_empty() && !importing;
    if url_ready && (ui.clicked(id("sp-url-import")) || url_submitted) {
        let url = shell.settings_ui.integrations.spotify_url.trim().to_string();
        let cid = spotify_client_id(&shell.settings);
        let (at, rt, exp) = spotify_tokens(&shell.settings);
        shell.settings_ui.integrations.spotify_import = Some(("Spotify link".into(), 0, 1));
        shell.backend.spotify_import_url(url, cid, at, rt, exp, false);
        shell.settings_ui.integrations.spotify_url.clear();
    }
    if importing && ui.clicked(id("sp-import-cancel")) {
        shell.backend.spotify_import_cancel();
    }

    let import_card = card_group()
        .pad(14.0, 14.0, 14.0, 14.0)
        .gap(10.0)
        .child(
            text(
                "Paste any public Spotify playlist, album, or track link to import it directly into Cadenza — no Spotify login required.",
                font(12.5, TEXT_SECONDARY).line_height(1.4),
            ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(div().grow(1.0).min_w(0.0).child(url_field))
                .child(action_pill(ui, id("sp-url-import"), "Import", false, url_ready)),
        );

    let progress_card = shell.settings_ui.integrations.spotify_import.as_ref().map(|(label, done, total)| {
        let pct = if *total > 0 { (*done as f32 / *total as f32).clamp(0.0, 1.0) } else { 0.0 };
        card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(10.0)
            .margin(10.0, 0.0, 0.0, 0.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(format!("Importing {label}…"), bold(13.5, TEXT).lines(1)))
                            .child(text(format!("Matched {done} of {total} tracks"), font(12.0, TEXT_SECONDARY))),
                    )
                    .child(action_pill(ui, id("sp-import-cancel"), "Cancel", true, false)),
            )
            .child(
                div()
                    .w_full()
                    .h(5.0)
                    .radius(3.0)
                    .bg(Color::WHITE.with_alpha(0.10))
                    .clip()
                    .child(div().w_pct(pct.max(0.04)).h_full().radius(3.0).bg(acc)),
            )
    });

    if !importing && ui.clicked(id("sp-open-exportify")) {
        let _ = cadenza_core::integrations::open_in_browser("https://exportify.net");
        shell.toast("Sign into Spotify on Exportify, export your playlists as .csv, then import them here.".into());
    }
    if !importing && ui.clicked(id("sp-import-file")) {
        shell.backend.spotify_import_file();
    }

    let exportify_card = card_group()
        .pad(14.0, 14.0, 14.0, 14.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .align_center()
                .child(light_badge("spotify"))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text("Exportify & Spotify Files", bold(14.5, TEXT)))
                        .child(text(
                            "Connect Spotify on Exportify to export private playlists or Liked Songs (.csv), or import Spotify's YourLibrary.json — no Spotify Premium required.",
                            font(12.0, TEXT_SECONDARY).line_height(1.4),
                        )),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(action_pill(ui, id("sp-open-exportify"), "Open Exportify", false, false))
                .child(action_pill(ui, id("sp-import-file"), "Import .csv / .json", false, !importing)),
        );

    col()
        .w_full()
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Spotify"))
        .child(section_title("Import by Link"))
        .child(import_card)
        .child_opt(progress_card)
        .child(section_title("Private Playlists & Liked Songs"))
        .child(exportify_card)
}

#[allow(dead_code)]
fn _uses(_: &Backend) {}
