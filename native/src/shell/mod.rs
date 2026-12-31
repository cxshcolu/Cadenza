// the app's frame, the corner nav, sidebar rail, the page, the floating pill and the right pane, or on an iphone the page under a mini player and tabs

mod alert;
mod cover_fade;
mod devices;
mod integrations;
mod jam;
mod lyrics;
mod lyrics_anim;
mod lyrics_menu;
mod mcp;
mod mini_player;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod mpris_bridge;
mod now_playing_bar;
mod onboarding;
mod pane;
mod phone;
mod phone_player;
mod play_on;
mod playback;
mod profiles;
mod player;
mod player_square;
mod queue;
mod remote;
pub(crate) mod hangul;
pub(crate) mod romanize;
mod settings;
#[cfg(target_os = "windows")]
mod smtc_bridge;
mod settings_integrations;
mod settings_modules;
pub(crate) mod settings_prefs;
mod playlist_form;
mod share_lyrics;
mod sheet;
mod sleep_timer;
mod song_details;
mod speed_menu;
mod splash;
pub(crate) mod stats;
mod steer;
mod sidebar;
mod toast;
mod transition_picture;
#[cfg(any(target_os = "linux", windows))]
mod tray_bridge;
mod update;
mod volume;
pub(crate) mod wallpaper;
mod window_controls;
pub use phone::Insets;
pub use window_controls::WindowRequest;

use crate::audio::Player;
use crate::backend::{Backend, CollectionId, LibraryReply, LinkReply, Pixels, PlaylistEdit, Reply, StorageStats, Wake};
use alert::Alert;
use integrations::Integrations;
use cadenza_core::lyrics::models::LyricsProvider;
use playback::PlayQueue;
use crate::gfx::{Color, Gpu, Rect, Renderer, RuntimeShader, Scene, TextSystem};
use crate::images::Images;
use crate::pages::collection::{Action, CollectionPage};
use crate::pages::hero::HeroAction;
use crate::pages::home::{Feed, Home};
use crate::pages::library::{LibraryAction, LibraryPage};
use crate::pages::local::{LocalAction, LocalPage};
use crate::pages::shelves::Frame;
use crate::pages::artist::{ArtistAction, ArtistView};
use crate::pages::search::{SearchAction, SearchPage};
use crate::pages::{Covers, Opened, Picks};
use crate::theme::{BG, CONTENT_X, CONTENT_X_RAIL_HIDDEN, GUTTER, RIGHT_PANE_W, SURFACE};
use crate::ui::{div, id, id_at, image, sub, Curve, Id, Ui};
use cadenza_core::library::AppSettings;
use cadenza_core::link::LinkStateView;
use cadenza_core::lyrics::models::Lyrics;
use cadenza_core::youtube::models::SongItem;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Library,
    Local,
    Stats,
    Search,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneTab {
    Queue,
    Lyrics,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum VideoPopover {
    #[default]
    None,
    Quality,
    Captions,
}

// a genre opened from a home row has no tile colour to carry over, so it gets the tiles' plain grey
const GENRE_GREY: Color = Color::hex(0x333333);

pub struct Shell {
    pub tab: Tab,
    last_tab: Tab,
    tab_changed_at: f32,
    pub sidebar_open: bool,
    pub pane: Option<PaneTab>,
    pub shuffle: bool,
    pub repeat: bool,
    pub mac: bool,
    // the iphone layout, the page full screen with a mini player and tabs at its foot, and the screen edges the system keeps
    pub phone: bool,
    pub insets: Insets,
    // what the custom window buttons asked the window to do, and whether it's maximised or fullscreen
    pub window_request: Option<WindowRequest>,
    pub maximized: bool,
    pub fullscreen: bool,
    pub mini_player: bool,
    pub mini_lyrics_mode: bool,
    pub zen_lyrics: bool,
    // the window is covered or minimised, so nothing on screen needs moving pictures
    hidden: bool,
    // background restriction is active so decorative animations and decoders rest until the window is back
    restricted: bool,
    // a track changed while hidden or restricted, so lyrics and animated covers load when the window comes back
    bg_media_pending: bool,
    // gpu texture ids retired while the renderer was not in scope
    retired_images: Vec<crate::gfx::ImageId>,
    // the pane's tab while it slides shut, so its content doesn't vanish halfway out
    shown_pane: PaneTab,
    // the song playing (or loading), what's queued around it, and where it sits in that queue
    current: Option<SongItem>,
    queue: Vec<SongItem>,
    index: usize,
    lyrics: LyricsState,
    pub player: Player,
    // the last playback error already shown, so the same one isn't raised every frame
    reported: Option<String>,
    // stream requests, the song queued for crossfade, and autoplay's radio
    pub(crate) play: PlayQueue,
    // a popup over everything (a song that couldn't play, an update), the copy it fades out with, and the song it's about
    pub(crate) alert: Option<Alert>,
    alert_shown: Option<Alert>,
    alert_song: Option<usize>,
    // discord and the scrobble sites
    pub(crate) integrations: Integrations,
    pub(crate) update: update::UpdateState,
    pub(crate) profiles: profiles::ProfilesUi,
    pub(crate) modules: settings_modules::ModulesUi,
    pub(crate) mcp_status: cadenza_core::mcp::McpStatus,
    pub(crate) mcp_advanced: bool,
    // the lyrics source people picked for this song (none is automatic), and which sources have lyrics for it
    pub(crate) lyrics_source: Option<LyricsProvider>,
    pub(crate) lyrics_found: Option<(String, Vec<(LyricsProvider, i32)>)>,
    lyrics_scanning: bool,
    // the lyrics source picker, the button it opened from, and that button kept while the picker fades out
    lyrics_menu: Option<Id>,
    lyrics_menu_shown: Id,
    // compact Speed & Vibe popover in the Full Music Player
    pub(crate) speed_menu: Option<Id>,
    pub(crate) speed_menu_shown: Id,
    // per-song lyrics timing offsets in milliseconds, mirrored from the library snapshot
    pub(crate) lyrics_offsets: HashMap<String, i32>,
    // automatic Wi-Fi / mobile data recovery timer when Home or Search failed offline
    net_retry_at: f32,
    // replies that need the gpu, kept until the window draws again
    deferred: Vec<Reply>,
    // a message or achievement badge for the toast, and when it first showed
    toast: Option<(toast::ToastKind, Option<f32>)>,
    badge_toast_queue: VecDeque<toast::ToastKind>,
    known_unlocked_badges: Option<HashSet<String>>,
    // the full player and the queue over it, and on a phone the lyrics that take the cover's place
    pub full_open: bool,
    pub queue_open: bool,
    pub lyrics_open: bool,
    // the sheet every menu opens in, what it's about and where it opened from
    pub sheet: sheet::SheetState,
    // desktop share lyrics studio modal
    pub(crate) share_lyrics: share_lyrics::ShareLyricsUi,
    // cached song about data for the shared song details menu pages
    pub song_about: song_details::SongAboutCache,
    // countdown state for the sleep timer inside the shared menu
    pub sleep_timer: sleep_timer::SleepTimer,
    // user volume remembered before the 15-second sleep timer fade-out begins
    sleep_pre_fade_vol: Option<f32>,
    play_on: play_on::PlayOnUi,
    pub(crate) jam: jam::JamState,
    jam_last_tick: f32,
    // container and provider metadata for the playing audio stream and the prefetched next one
    pub stream_meta: Option<crate::backend::StreamMeta>,
    pub queued_stream_meta: Option<crate::backend::StreamMeta>,
    // the phone's sheet for making a playlist or changing one of yours
    pub playlist_form: playlist_form::PlaylistForm,
    // this computer's own queue set aside while the player shows the phone it steers
    pub steer: Option<steer::Steer>,
    // the steered phone's own settings, shown at the top of the settings window
    // the playhead the lyrics follow, smoothed onto the frame clock, and when it was last worked out
    clock: f64,
    clock_at: f32,
    // pins the player's opening to one point, for snapshots of the animation
    pub full_progress: Option<f32>,
    // where the pill was last drawn, which is where the full player grows from
    pill_rect: Option<Rect>,
    // the queue as it was before shuffle, so turning shuffle off puts it back
    unshuffled: Option<Vec<SongItem>>,
    // an album or playlist page open over the tab, its closing copy while shrinking back, and the card rect it grew from
    pub route: Option<CollectionPage>,
    closing_route: Option<CollectionPage>,
    route_from: Option<Rect>,
    pub route_progress: Option<f32>,
    // compiled lazily when the full player or lyrics first open so startup doesn't pay for them
    warp: Option<Rc<RuntimeShader>>,
    pub(crate) lyrics_bloom: Option<Rc<RuntimeShader>>,
    // live animated cover streams (full player + open album/playlist page)
    canvas: Option<crate::canvas::CanvasPlayer>,
    pub(crate) canvas_image: Option<crate::gfx::ImageId>,
    // a small blurred copy of the canvas's newest frame, mirrored to the right of the cover behind the player
    pub(crate) canvas_bg: Option<crate::gfx::ImageId>,
    // live youtube music video synced to the audio playhead and its eased edge colors for the player backdrop
    yt_video: Option<crate::video::YoutubeVideoPlayer>,
    pub(crate) yt_video_image: Option<crate::gfx::ImageId>,
    yt_ambient: player::VideoAmbient,
    // on-demand music video toggle (persists across tracks once enabled), automatic MV intro sync offset, captions, quality list, and popover
    pub(crate) video_mode: bool,
    pub(crate) video_loading: bool,
    pub(crate) video_offset_secs: f64,
    pub(crate) video_captions: bool,
    pub(crate) video_quality: u32,
    pub(crate) video_actual_height: u32,
    pub(crate) video_qualities: Vec<u32>,
    pub(crate) video_ready_at: Option<f32>,
    pub(crate) video_popover: VideoPopover,
    col_canvas: Option<crate::canvas::CanvasPlayer>,
    col_canvas_image: Option<crate::gfx::ImageId>,
    wake: Wake,
    // the full player's controls hide after a while of no movement during playback and come back on hover or move
    pub(crate) fp_last_pointer: Option<(f32, f32)>,
    pub(crate) fp_controls_at: f32,
    // live scrub preview timestamp while dragging the full-player seek bar (committed on mouse release)
    pub(crate) fp_seek_scrub: Option<f64>,
    // the full player's volume speaker and whether it's open into a slider
    volume: volume::VolumeUi,
    // decoded covers waiting to upload to the gpu, dripped a few per frame so bursts never hitch
    pending_images: VecDeque<(String, Option<Pixels>)>,
    // shared settings, storage stats and mochy link state
    pub settings: AppSettings,
    pub(crate) local_recs: cadenza_core::recommend::td_sa_dr::RecommendationBatch,
    pub storage: StorageStats,
    pub link_state: Option<LinkStateView>,
    pub(crate) settings_ui: settings::SettingsUi,
    pub(crate) onboarding: onboarding::OnboardingUi,
    pub(crate) splash: splash::SplashState,
    pub(crate) wallpaper: wallpaper::WallpaperState,
    settings_loaded: bool,
    library_empty: Option<bool>,
    liked_ids: HashSet<String>,
    downloaded_ids: HashSet<String>,
    // Cadenza Connect (Spotify-style cloud output switcher & remote control)
    pub(crate) connect_devices: Vec<cadenza_core::supabase::OnlineDevice>,
    pub(crate) connect_session: Option<cadenza_core::supabase::LiveSession>,
    pub(crate) connect_cmd_counter: u64,
    pub(crate) connect_handled_cmds: HashSet<String>,
    pub(crate) connect_transfer_lock_until_ms: i64,
    pub(crate) connect_optimistic_until_ms: i64,
    pub(crate) connect_last_applied_at: i64,
    pub(crate) connect_clock_offset_ms: i64,
    pub(crate) connect_last_ws_local_ms: i64,
    pub(crate) connect_anchor_song: String,
    pub(crate) connect_anchor_playing: bool,
    pub(crate) connect_anchor_pos_ms: f64,
    pub(crate) connect_anchor_local_ms: i64,
    pub(crate) connect_pub_at: f32,
    pub(crate) connect_last_pub_song: String,
    pub(crate) connect_last_pub_playing: bool,
    pub(crate) connect_last_pub_pos_ms: i64,
    pub(crate) connect_hydrated_last_played: bool,
    mirror_pushed_at: f32,
    mirror_sig: u64,
    home: Home,
    library: LibraryPage,
    pub(crate) local: LocalPage,
    pub(crate) search: SearchPage,
    // the search field takes the keyboard the next time the search page draws
    focus_search: bool,
    // an artist's page over the tab (albums open over it), its closing copy, where it grew from, and its moving banner
    pub(crate) artist: Option<ArtistView>,
    pending_open_artist: Option<String>,
    closing_artist: Option<ArtistView>,
    artist_from: Option<Rect>,
    artist_canvas: Option<crate::canvas::CanvasPlayer>,
    artist_canvas_image: Option<crate::gfx::ImageId>,
    artist_banner_visible: bool,
    backend: Backend,
    images: Images,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mpris: mpris_bridge::MprisState,
    #[cfg(target_os = "windows")]
    smtc: smtc_bridge::SmtcState,
    #[cfg(any(target_os = "linux", windows))]
    tray: tray_bridge::TrayState,
}

pub(crate) enum LyricsState {
    Nothing,
    Finding,
    Found(Lyrics),
    Missing,
}

// the stylesheet's breakpoints, worked out for this window size
pub(crate) struct Metrics {
    pub width: f32,
    pub height: f32,
    pub pane_w: f32,
    // wide windows push the page over for the pane, and below 860 it slides over the page with a scrim
    pub pane_beside: bool,
    pub gutter: f32,
    pub np_text: f32,
    pub compact: bool,
    pub corner_top: f32,
    // below 560 the rail stays away whatever the toggle says
    pub rail_allowed: bool,
    // the iphone layout, and how much of the screen's top and foot the status bar and home bar keep
    pub phone: bool,
    pub safe_top: f32,
    pub safe_bottom: f32,
}

impl Metrics {
    fn new(width: f32, height: f32, mac: bool, phone: bool, insets: Insets) -> Self {
        if phone {
            return Self {
                width,
                height,
                pane_w: width,
                pane_beside: false,
                gutter: phone::GUTTER,
                np_text: 88.0,
                compact: true,
                corner_top: insets.top + 6.0,
                rail_allowed: false,
                phone: true,
                safe_top: insets.top,
                safe_bottom: insets.bottom,
            };
        }
        let pane_beside = width > 860.0;
        let pane_w = match width {
            w if w <= 860.0 => 360.0f32.min(w * 0.88),
            w if w <= 1120.0 => 356.0,
            _ => RIGHT_PANE_W,
        };
        Self {
            width,
            height,
            pane_w,
            pane_beside,
            gutter: if width <= 1120.0 { 24.0 } else { GUTTER },
            np_text: match width {
                w if w <= 760.0 => 88.0,
                w if w <= 1120.0 => 118.0,
                _ => 150.0,
            },
            compact: width <= 760.0,
            // on the mac the finder-style unified toolbar traffic lights sit in the corner, so nav starts cleanly under them
            corner_top: if mac { 52.0 } else { 12.0 },
            rail_allowed: width >= 560.0,
            phone: false,
            safe_top: 0.0,
            safe_bottom: 0.0,
        }
    }
}

impl Shell {
    pub fn new(gpu: &Gpu, renderer: &mut Renderer, wake: Wake) -> Result<Self, String> {
        let backend = Backend::start(wake.clone())?;
        backend.home();
        backend.library();
        backend.local_tracks();
        backend.downloaded_ids();
        Ok(Self {
            tab: Tab::Home,
            last_tab: Tab::Home,
            tab_changed_at: -10.0,
            sidebar_open: false,
            pane: None,
            shuffle: false,
            repeat: false,
            mac: cfg!(target_os = "macos"),
            phone: cfg!(any(target_os = "ios", target_os = "android")),
            insets: Insets::default(),
            window_request: None,
            maximized: false,
            fullscreen: false,
            mini_player: false,
            mini_lyrics_mode: false,
            zen_lyrics: false,
            hidden: false,
            restricted: false,
            bg_media_pending: false,
            net_retry_at: 0.0,
            retired_images: Vec::new(),
            shown_pane: PaneTab::Lyrics,
            current: None,
            queue: Vec::new(),
            index: 0,
            lyrics: LyricsState::Nothing,
            player: Player::new(),
            reported: None,
            play: PlayQueue::default(),
            alert: None,
            alert_shown: None,
            alert_song: None,
            integrations: Integrations::default(),
            update: update::UpdateState::default(),
            modules: settings_modules::ModulesUi::default(),
            mcp_status: cadenza_core::mcp::McpStatus::default(),
            mcp_advanced: false,
            profiles: {
                let mut p = profiles::ProfilesUi::default();
                p.load();
                p
            },
            lyrics_source: None,
            lyrics_found: None,
            lyrics_scanning: false,
            lyrics_menu: None,
            lyrics_menu_shown: id("fp-lyrics-src"),
            speed_menu: None,
            speed_menu_shown: id("fp-speed-vibe"),
            lyrics_offsets: HashMap::new(),
            deferred: Vec::new(),
            toast: None,
            badge_toast_queue: VecDeque::new(),
            known_unlocked_badges: None,
            full_open: false,
            queue_open: false,
            lyrics_open: false,
            sheet: sheet::SheetState::default(),
            song_about: song_details::SongAboutCache::default(),
            sleep_timer: sleep_timer::SleepTimer::default(),
            sleep_pre_fade_vol: None,
            play_on: play_on::PlayOnUi::default(),
            jam: jam::JamState::new(),
            jam_last_tick: -10.0,
            stream_meta: None,
            queued_stream_meta: None,
            playlist_form: playlist_form::PlaylistForm::default(),
            steer: None,
            clock: 0.0,
            clock_at: 0.0,
            full_progress: None,
            pill_rect: None,
            unshuffled: None,
            route: None,
            closing_route: None,
            route_from: None,
            route_progress: None,
            warp: None,
            lyrics_bloom: None,
            canvas: None,
            canvas_image: None,
            canvas_bg: None,
            yt_video: None,
            yt_video_image: None,
            yt_ambient: player::VideoAmbient::default(),
            video_mode: false,
            video_loading: false,
            video_offset_secs: 0.0,
            video_captions: true,
            video_quality: 720,
            video_actual_height: 720,
            video_qualities: Vec::new(),
            video_ready_at: None,
            video_popover: VideoPopover::None,
            col_canvas: None,
            col_canvas_image: None,
            wake: wake.clone(),
            fp_last_pointer: None,
            fp_controls_at: 0.0,
            fp_seek_scrub: None,
            volume: volume::VolumeUi::default(),
            pending_images: VecDeque::new(),
            settings: AppSettings::default(),
            local_recs: cadenza_core::recommend::td_sa_dr::RecommendationBatch::default(),
            storage: StorageStats::default(),
            link_state: None,
            settings_ui: settings::SettingsUi::default(),
            share_lyrics: share_lyrics::ShareLyricsUi::default(),
            onboarding: onboarding::OnboardingUi::default(),
            splash: splash::SplashState::new(),
            wallpaper: wallpaper::WallpaperState::default(),
            settings_loaded: false,
            library_empty: None,
            liked_ids: HashSet::new(),
            downloaded_ids: HashSet::new(),
            connect_devices: Vec::new(),
            connect_session: None,
            connect_cmd_counter: 0,
            connect_handled_cmds: HashSet::new(),
            connect_transfer_lock_until_ms: 0,
            connect_optimistic_until_ms: 0,
            connect_last_applied_at: 0,
            connect_clock_offset_ms: 0,
            connect_last_ws_local_ms: 0,
            connect_anchor_song: String::new(),
            connect_anchor_playing: false,
            connect_anchor_pos_ms: 0.0,
            connect_anchor_local_ms: 0,
            connect_pub_at: -10.0,
            connect_last_pub_song: String::new(),
            connect_last_pub_playing: false,
            connect_last_pub_pos_ms: 0,
            connect_hydrated_last_played: false,
            mirror_pushed_at: -10.0,
            mirror_sig: 0,
            home: Home::new(gpu, renderer)?,
            library: LibraryPage::new(),
            local: LocalPage::new(),
            search: SearchPage::default(),
            focus_search: false,
            artist: None,
            pending_open_artist: None,
            closing_artist: None,
            artist_from: None,
            artist_canvas: None,
            artist_canvas_image: None,
            artist_banner_visible: true,
            backend,
            images: Images::default(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            mpris: mpris_bridge::MprisState::default(),
            #[cfg(target_os = "windows")]
            smtc: smtc_bridge::SmtcState::default(),
            #[cfg(any(target_os = "linux", windows))]
            tray: tray_bridge::TrayState::default(),
        })
    }

    pub fn submit_lossless_token(&mut self, token: String) {
        self.backend.submit_lossless_token(token);
    }

    pub(crate) fn jam_host_now(&mut self) {
        let host_name = self.connect_device_name();
        let code = self.jam.start_hosting(host_name);
        let _ = crate::system::copy_text(code.clone());
        self.jam_last_tick = -10.0;
        self.backend.jam_connect(code.clone());
        self.push_jam_host_state();
        self.toast(format!("Hosting Jam · {code} (copied to clipboard)"));
    }

    pub(crate) fn jam_join_code(&mut self, raw_code: &str) {
        match self.jam.start_joining(raw_code) {
            Ok(code) => {
                self.jam_last_tick = -10.0;
                self.backend.jam_connect(code.clone());
                self.backend.jam_pull(code.clone());
                self.toast(format!("Joined Jam · {code}"));
            }
            Err(err) => {
                self.toast(err);
            }
        }
    }

    pub(crate) fn jam_leave(&mut self) {
        let was_host = self.jam.is_host();
        if let Some(code) = self.jam.room_code.clone() {
            if was_host {
                self.backend.jam_delete(code.clone());
                self.jam.leave();
                self.toast(format!("Ended Jam · {code}"));
            } else {
                let did = self.connect_device_id();
                self.backend.jam_signal(code.clone(), serde_json::json!({ "kind": "jam_bye", "device_id": did }));
                self.backend.jam_disconnect();
                self.jam.leave();
                self.toast(format!("Left Jam · {code}"));
            }
        } else {
            self.backend.jam_disconnect();
            self.jam.leave();
        }
    }

    fn push_jam_host_state(&mut self) {
        let Some(code) = self.jam.room_code.clone() else { return };
        let cur_id = self.current.as_ref().map(|s| s.id.clone()).unwrap_or_default();
        let cur_playing = self.playing();
        let cur_pos_ms = (self.position() * 1000.0) as i64;
        self.jam.last_pushed_song_id = cur_id;
        self.jam.last_pushed_playing = cur_playing;
        self.jam.last_pushed_pos_ms = cur_pos_ms;
        let listener_count = self.jam.prune_silent_guests();
        let session = self.jam.build_host_session(
            &self.connect_device_id(),
            self.current.clone(),
            &self.queue,
            self.index,
            cur_pos_ms,
            cur_playing,
            self.player.volume(),
            self.connect_now_ms(),
        );
        self.backend.jam_push(code, session, listener_count);
    }

    fn tick_jam(&mut self, now: f32) {
        if !self.jam.is_active() {
            return;
        }
        let interval = (jam::JAM_SYNC_INTERVAL_MS as f32) / 1000.0;
        let elapsed = (now - self.jam_last_tick).abs();
        if self.jam.is_host() {
            let cur_id = self.current.as_ref().map(|s| s.id.as_str()).unwrap_or("");
            let cur_playing = self.playing();
            let cur_pos_ms = (self.position() * 1000.0) as i64;
            let track_changed = cur_id != self.jam.last_pushed_song_id;
            let play_changed = cur_playing != self.jam.last_pushed_playing;
            let expected_pos = if cur_playing {
                self.jam.last_pushed_pos_ms + (elapsed * 1000.0) as i64
            } else {
                self.jam.last_pushed_pos_ms
            };
            let seek_jumped = !track_changed && (cur_pos_ms - expected_pos).abs() > 1_200;
            if track_changed || play_changed || seek_jumped || elapsed >= interval {
                self.jam_last_tick = now;
                self.push_jam_host_state();
            }
        } else if self.jam.is_guest() {
            // Apply pending post-load seek/pause immediately once the guest's track stream is ready
            if (self.jam.pending_seek_ms.is_some() || self.jam.pending_playing.is_some())
                && self.player.has_song()
                && !self.buffering()
            {
                if let Some(seek_ms) = self.jam.pending_seek_ms.take() {
                    self.seek_here((seek_ms.max(0) as f64) / 1000.0);
                }
                if let Some(should_play) = self.jam.pending_playing.take() {
                    if should_play && !self.playing() {
                        self.resume_or_retry();
                    } else if !should_play && self.playing() {
                        self.pause_playback();
                    }
                }
            }
            // Send lightweight presence heartbeat every 10s so host tracks live listener count
            if (now - self.jam.last_hello_at).abs() >= 10.0 {
                self.jam.last_hello_at = now;
                if let Some(code) = self.jam.room_code.clone() {
                    let did = self.connect_device_id();
                    self.backend.jam_signal(code, serde_json::json!({ "kind": "jam_hello", "device_id": did }));
                }
            }
            if elapsed >= interval {
                self.jam_last_tick = now;
                if let Some(code) = self.jam.room_code.clone() {
                    self.backend.jam_pull(code);
                }
            }
        }
    }

    pub(crate) fn clear_connect_state(&mut self) {
        self.connect_session = None;
        self.connect_devices.clear();
        self.connect_anchor_song.clear();
        self.connect_anchor_playing = false;
        self.connect_anchor_pos_ms = 0.0;
        self.connect_anchor_local_ms = 0;
        self.connect_last_applied_at = 0;
        self.connect_last_ws_local_ms = 0;
        self.connect_transfer_lock_until_ms = 0;
        self.connect_optimistic_until_ms = 0;
        self.connect_hydrated_last_played = false;
    }

    pub(crate) fn connect_device_id(&self) -> String {
        format!("pc_{}", settings_prefs::pref_str(&self.settings, &["telemetry", "installId"], "desktop"))
    }

    pub(crate) fn connect_device_name(&self) -> String {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Windows PC".to_string())
    }

    pub(crate) fn connect_other_devices(&self) -> Vec<cadenza_core::supabase::OnlineDevice> {
        let my_id = self.connect_device_id();
        self.connect_devices.iter().filter(|d| d.device_id != my_id).cloned().collect()
    }

    fn unix_now_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    pub(crate) fn connect_now_ms(&self) -> i64 {
        Self::unix_now_ms() + self.connect_clock_offset_ms
    }

    pub(crate) fn connect_is_remote(&self) -> bool {
        let my_id = self.connect_device_id();
        let now_ms = self.connect_now_ms();
        self.connect_session
            .as_ref()
            .is_some_and(|s| !s.active_device_id.is_empty() && s.active_device_id != my_id && (now_ms - s.updated_at).abs() < 35_000 && s.song_json.is_some())
    }

    pub(crate) fn connect_remote_name(&self) -> Option<String> {
        if !self.connect_is_remote() {
            return None;
        }
        self.connect_session.as_ref().map(|s| s.active_device_name.clone())
    }

    fn connect_absorb_remote_clock(&mut self, s: &cadenza_core::supabase::LiveSession, force_snap: bool, from_ws: bool) {
        let now_local = Self::unix_now_ms();
        let now_server = self.connect_now_ms();
        let song_id = s.song_json.as_ref().map(|x| x.id.as_str()).unwrap_or("");
        // Realtime WS arrives in ~70ms — use position_ms directly to be 100% immune to PC/Phone clock skew!
        let incoming_ms = if from_ws {
            (s.position_ms + if s.is_playing { 70 } else { 0 }) as f64
        } else {
            let elapsed = if s.is_playing {
                (now_server - s.updated_at).clamp(0, 25_000)
            } else {
                0
            };
            (s.position_ms + elapsed) as f64
        };
        let song_changed = song_id != self.connect_anchor_song;
        let play_changed = s.is_playing != self.connect_anchor_playing;

        if force_snap || self.connect_anchor_local_ms == 0 || song_changed || play_changed {
            self.connect_anchor_song = song_id.to_string();
            self.connect_anchor_playing = s.is_playing;
            self.connect_anchor_pos_ms = incoming_ms;
            self.connect_anchor_local_ms = now_local;
            return;
        }
        let cur_ms = if self.connect_anchor_playing {
            self.connect_anchor_pos_ms + (now_local - self.connect_anchor_local_ms).clamp(0, 30_000) as f64
        } else {
            self.connect_anchor_pos_ms
        };
        let drift = incoming_ms - cur_ms;
        if drift.abs() > 1400.0 {
            self.connect_anchor_pos_ms = incoming_ms;
            self.connect_anchor_local_ms = now_local;
        } else if drift.abs() > 180.0 {
            self.connect_anchor_pos_ms = cur_ms + drift * 0.30;
            self.connect_anchor_local_ms = now_local;
        }
    }

    pub(crate) fn connect_remote_position(&self) -> Option<f64> {
        if !self.connect_is_remote() {
            return None;
        }
        let s = self.connect_session.as_ref()?;
        let dur_ms = s.song_json.as_ref().and_then(|x| x.duration).map(|d| d as f64 * 1000.0).unwrap_or(99_999_999.0);
        let pos_ms = if self.connect_anchor_local_ms > 0 {
            if self.connect_anchor_playing {
                self.connect_anchor_pos_ms + (Self::unix_now_ms() - self.connect_anchor_local_ms).clamp(0, 30_000) as f64
            } else {
                self.connect_anchor_pos_ms
            }
        } else {
            let elapsed = if s.is_playing {
                (self.connect_now_ms() - s.updated_at).clamp(0, 25_000)
            } else {
                0
            };
            (s.position_ms + elapsed) as f64
        };
        Some((pos_ms.clamp(0.0, dur_ms)) / 1000.0)
    }

    pub(crate) fn connect_remote_duration(&self) -> Option<f64> {
        if !self.connect_is_remote() {
            return None;
        }
        let s = self.connect_session.as_ref()?;
        s.song_json.as_ref().and_then(|x| x.duration).map(|d| d as f64)
    }

    fn connect_new_cmd_id(&mut self, now_ms: i64) -> String {
        self.connect_cmd_counter = self.connect_cmd_counter.wrapping_add(1);
        format!("{}_{}_{}", self.connect_device_id(), self.connect_cmd_counter, now_ms)
    }

    fn connect_claim_cmd(&mut self, cmd: &serde_json::Value, fallback_seq: i64) -> bool {
        let action = cmd.get("action").and_then(|v| v.as_str()).unwrap_or("");
        let id = cmd
            .get("cmd_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("{fallback_seq}_{action}"));
        if self.connect_handled_cmds.contains(&id) {
            return false;
        }
        if self.connect_handled_cmds.len() > 80 {
            self.connect_handled_cmds.clear();
        }
        self.connect_handled_cmds.insert(id);
        true
    }

    pub(crate) fn connect_send_volume(&mut self, vol: f32) {
        let uid = settings_prefs::registered_id(&self.settings);
        let Some(remote) = self.connect_session.clone() else { return };
        if uid.is_empty() {
            return;
        }
        let v = vol.clamp(0.0, 1.0);
        let now_ms = self.connect_now_ms();
        let next_seq = now_ms;
        let cmd_id = self.connect_new_cmd_id(now_ms);
        self.connect_optimistic_until_ms = now_ms + 1800;
        let cmd = serde_json::json!({
            "kind": "cmd",
            "cmd_id": cmd_id,
            "target_device_id": remote.active_device_id,
            "command_seq": next_seq,
            "action": "volume",
            "volume": v,
        });
        self.backend.connect_broadcast(cmd.clone());
        let payload = serde_json::json!({
            "userid": uid,
            "active_device_id": remote.active_device_id,
            "active_device_name": remote.active_device_name,
            "active_platform": remote.active_platform,
            "song_json": remote.song_json,
            "queue_json": remote.queue_json,
            "queue_index": remote.queue_index,
            "position_ms": remote.position_ms,
            "is_playing": remote.is_playing,
            "volume": v,
            "updated_at": now_ms,
            "command_seq": next_seq,
            "pending_command": cmd,
        });
        self.backend.connect_publish(payload);
        if let Some(ref mut sess) = self.connect_session {
            sess.volume = v;
        }
    }

    pub(crate) fn connect_send_command(
        &mut self,
        action: &str,
        position_ms: Option<i64>,
        queue_index: Option<usize>,
        songs: Option<Vec<SongItem>>,
    ) {
        let uid = settings_prefs::registered_id(&self.settings);
        let Some(remote) = self.connect_session.clone() else { return };
        if uid.is_empty() {
            return;
        }
        let now_ms = self.connect_now_ms();
        let next_seq = now_ms;
        let cmd_id = self.connect_new_cmd_id(now_ms);
        self.connect_optimistic_until_ms = now_ms + 1800;

        let mut cmd = serde_json::json!({
            "kind": "cmd",
            "cmd_id": cmd_id,
            "target_device_id": remote.active_device_id,
            "command_seq": next_seq,
            "action": action,
        });
        if let Some(ms) = position_ms {
            cmd["position_ms"] = serde_json::json!(ms);
        }
        if let Some(idx) = queue_index {
            cmd["queue_index"] = serde_json::json!(idx);
        }
        let mut new_song = remote.song_json.clone();
        let mut new_queue = remote.queue_json.clone();
        let mut new_idx = remote.queue_index;
        let mut new_pos = position_ms.unwrap_or(remote.position_ms);
        if let Some(ref list) = songs {
            if !list.is_empty() {
                let safe_idx = queue_index.unwrap_or(0).min(list.len().saturating_sub(1));
                let slice: Vec<_> = list.iter().take(30).cloned().collect();
                new_song = Some(list[safe_idx].clone());
                new_queue = slice.clone();
                new_idx = safe_idx as i64;
                new_pos = 0;
                cmd["song_json"] = serde_json::to_value(&list[safe_idx]).unwrap_or(serde_json::Value::Null);
                cmd["queue_json"] = serde_json::to_value(&slice).unwrap_or(serde_json::Value::Null);
                cmd["queue_index"] = serde_json::json!(safe_idx);
                cmd["position_ms"] = serde_json::json!(0);
            }
        } else if let Some(idx) = queue_index {
            if idx < new_queue.len() {
                new_song = Some(new_queue[idx].clone());
                new_idx = idx as i64;
                new_pos = 0;
            }
        }
        let new_playing = match action {
            "pause" => false,
            "play" | "transfer" | "jump" => true,
            _ => remote.is_playing,
        };

        // Instant WebSocket delivery (<150ms) + REST persistence
        self.backend.connect_broadcast(cmd.clone());
        let payload = serde_json::json!({
            "userid": uid,
            "active_device_id": remote.active_device_id,
            "active_device_name": remote.active_device_name,
            "active_platform": remote.active_platform,
            "song_json": new_song,
            "queue_json": new_queue,
            "queue_index": new_idx,
            "position_ms": new_pos,
            "is_playing": new_playing,
            "volume": remote.volume,
            "updated_at": now_ms,
            "command_seq": next_seq,
            "pending_command": cmd,
        });
        self.backend.connect_publish(payload);

        // Optimistically mirror remote state on Desktop UI immediately
        if let Some(ref s) = new_song {
            let song_changed = self.current.as_ref().map(|c| c.id.as_str()) != Some(s.id.as_str());
            self.current = Some(s.clone());
            self.queue = new_queue.clone();
            self.index = (new_idx.max(0) as usize).min(self.queue.len().saturating_sub(1));
            if song_changed {
                self.lyrics = LyricsState::Finding;
                self.backend.lyrics(s.clone(), crate::backend::LyricsPick::Auto);
            }
        }
        if let Some(ref mut sess) = self.connect_session {
            sess.song_json = new_song;
            sess.queue_json = new_queue;
            sess.queue_index = new_idx;
            sess.position_ms = new_pos;
            sess.is_playing = new_playing;
            sess.updated_at = now_ms;
            sess.command_seq = next_seq;
            let snap = sess.clone();
            self.connect_absorb_remote_clock(&snap, true, true);
        }
    }

    pub(crate) fn connect_take_over_here(&mut self) {
        let uid = settings_prefs::registered_id(&self.settings);
        if uid.is_empty() {
            return;
        }
        let remote = self.connect_session.clone();
        let my_id = self.connect_device_id();
        let my_name = self.connect_device_name();
        let now_ms = self.connect_now_ms();
        let next_seq = now_ms;
        self.connect_transfer_lock_until_ms = 0;
        self.connect_optimistic_until_ms = now_ms + 1800;
        self.connect_last_applied_at = 0;
        let (song_opt, queue, idx, pos_ms) = if let Some(ref r) = remote {
            let elapsed = if r.is_playing {
                (now_ms - r.updated_at).clamp(0, 20_000)
            } else {
                0
            };
            (r.song_json.clone(), r.queue_json.clone(), r.queue_index.max(0) as usize, r.position_ms + elapsed)
        } else {
            (self.current.clone(), self.queue.clone(), self.index, (self.position() * 1000.0) as i64)
        };
        let queue_slice: Vec<_> = queue.iter().take(30).cloned().collect();
        let vol = self.player.volume();
        let payload = serde_json::json!({
            "userid": uid,
            "active_device_id": my_id,
            "active_device_name": my_name,
            "active_platform": "desktop",
            "song_json": song_opt,
            "queue_json": queue_slice,
            "queue_index": idx,
            "position_ms": pos_ms,
            "is_playing": true,
            "volume": vol,
            "updated_at": now_ms,
            "command_seq": next_seq,
            "pending_command": serde_json::Value::Null,
        });
        let mut ws_state = payload.clone();
        ws_state["kind"] = serde_json::json!("state");
        self.backend.connect_broadcast(ws_state);
        self.backend.connect_publish(payload);
        self.connect_session = None;
        let target_secs = (pos_ms.max(0) as f64) / 1000.0;
        let target_id = if !queue.is_empty() {
            queue[idx.min(queue.len().saturating_sub(1))].id.clone()
        } else {
            song_opt.as_ref().map(|s| s.id.clone()).unwrap_or_default()
        };
        if !target_id.is_empty() && self.current.as_ref().is_some_and(|c| c.id == target_id) && self.player.has_song() {
            // Same song is already loaded in Desktop's decoder: seek & unpause instantaneously without restarting!
            if !queue.is_empty() {
                self.queue = queue;
                self.index = idx.min(self.queue.len().saturating_sub(1));
            }
            if target_secs > 0.5 {
                self.player.seek(target_secs);
            }
            self.player.set_paused(false);
        } else if !queue.is_empty() {
            let safe_idx = idx.min(queue.len().saturating_sub(1));
            if target_secs > 0.5 {
                self.play.seek_on_load = Some((queue[safe_idx].id.clone(), target_secs));
                self.play.seek_on_load_at_ms = Some(Self::unix_now_ms());
            }
            self.play_list_local(queue, safe_idx);
        } else if let Some(s) = song_opt {
            if target_secs > 0.5 {
                self.play.seek_on_load = Some((s.id.clone(), target_secs));
                self.play.seek_on_load_at_ms = Some(Self::unix_now_ms());
            }
            self.play_list_local(vec![s], 0);
        }
    }

    pub(crate) fn connect_transfer_to(&mut self, target: &cadenza_core::supabase::OnlineDevice) {
        let uid = settings_prefs::registered_id(&self.settings);
        if uid.is_empty() {
            return;
        }
        let pos_ms = (self.position() * 1000.0) as i64;
        // Pause Desktop immediately so both devices never fight over playback state
        if self.player.has_song() && !self.player.paused() {
            self.player.set_paused(true);
        }
        let now_ms = self.connect_now_ms();
        let next_seq = now_ms;
        let cmd_id = self.connect_new_cmd_id(now_ms);
        self.connect_transfer_lock_until_ms = now_ms + 4500;
        self.connect_optimistic_until_ms = now_ms + 2200;
        self.connect_last_applied_at = 0;
        let queue_slice: Vec<_> = self.queue.iter().take(30).cloned().collect();
        let safe_idx = self.index.min(queue_slice.len().saturating_sub(1));
        let cmd = serde_json::json!({
            "kind": "cmd",
            "cmd_id": cmd_id,
            "target_device_id": target.device_id,
            "command_seq": next_seq,
            "action": "transfer",
            "song_json": self.current,
            "queue_json": queue_slice,
            "queue_index": safe_idx,
            "position_ms": pos_ms,
        });
        self.backend.connect_broadcast(cmd.clone());
        let payload = serde_json::json!({
            "userid": uid,
            "active_device_id": target.device_id,
            "active_device_name": target.device_name,
            "active_platform": target.platform,
            "song_json": self.current,
            "queue_json": queue_slice,
            "queue_index": safe_idx,
            "position_ms": pos_ms,
            "is_playing": true,
            "volume": 1.0,
            "updated_at": now_ms,
            "command_seq": next_seq,
            "pending_command": cmd,
        });
        self.backend.connect_publish(payload);

        // Keep optimistic is_playing=false until Mobile's live WS state confirms playback so lyrics don't race ahead while Mobile buffers
        let transferred = cadenza_core::supabase::LiveSession {
            active_device_id: target.device_id.clone(),
            active_device_name: target.device_name.clone(),
            active_platform: target.platform.clone(),
            song_json: self.current.clone(),
            queue_json: queue_slice,
            queue_index: safe_idx as i64,
            position_ms: pos_ms,
            is_playing: false,
            volume: 1.0,
            updated_at: now_ms,
            command_seq: next_seq,
            pending_command: None,
        };
        self.connect_absorb_remote_clock(&transferred, true, true);
        self.connect_session = Some(transferred);
    }

    pub(crate) fn connect_publish_if_due(&mut self, now: f32) {
        if self.connect_is_remote() {
            return;
        }
        let now_ms = self.connect_now_ms();
        if now_ms < self.connect_transfer_lock_until_ms {
            return;
        }
        let uid = settings_prefs::registered_id(&self.settings);
        if uid.is_empty() {
            return;
        }
        let Some(ref cur) = self.current else { return };
        let is_playing = self.playing();
        let am_active = self.connect_session.as_ref().is_some_and(|s| s.active_device_id == self.connect_device_id());
        if !is_playing && !(am_active && self.player.has_song()) {
            return;
        }
        let pos_ms = (self.position() * 1000.0) as i64;
        let state_changed = cur.id != self.connect_last_pub_song
            || is_playing != self.connect_last_pub_playing
            || (pos_ms - self.connect_last_pub_pos_ms).abs() > 3500;
        let min_gap = if state_changed { 0.25 } else { 2.5 };
        if now - self.connect_pub_at < min_gap {
            return;
        }
        self.connect_pub_at = now;
        self.connect_last_pub_song = cur.id.clone();
        self.connect_last_pub_playing = is_playing;
        self.connect_last_pub_pos_ms = pos_ms;
        let queue_slice: Vec<_> = self.queue.iter().take(30).cloned().collect();
        let safe_idx = self.index.min(queue_slice.len().saturating_sub(1));
        let payload = serde_json::json!({
            "userid": uid,
            "active_device_id": self.connect_device_id(),
            "active_device_name": self.connect_device_name(),
            "active_platform": "desktop",
            "song_json": cur,
            "queue_json": queue_slice,
            "queue_index": safe_idx,
            "position_ms": pos_ms,
            "is_playing": is_playing,
            "volume": self.player.volume(),
            "updated_at": now_ms,
        });
        let mut ws_state = payload.clone();
        ws_state["kind"] = serde_json::json!("state");
        self.backend.connect_broadcast(ws_state);
        self.backend.connect_publish(payload);
    }

    fn handle_connect_command(&mut self, cmd: serde_json::Value) {
        let action = cmd.get("action").and_then(|v| v.as_str()).unwrap_or("");
        match action {
            "play" => {
                self.resume_or_retry();
            }
            "pause" => {
                self.player.set_paused(true);
            }
            "next" => {
                if self.index + 1 < self.queue.len() {
                    self.play_index(self.index + 1);
                }
            }
            "prev" => {
                if self.player.position() > 3.0 || self.index == 0 {
                    self.seek_here(0.0);
                } else {
                    self.play_index(self.index - 1);
                }
            }
            "jump" => {
                if let Some(idx) = cmd.get("queue_index").and_then(|v| v.as_u64()) {
                    let i = idx as usize;
                    if i < self.queue.len() {
                        self.play_index(i);
                    }
                }
            }
            "seek" => {
                if let Some(ms) = cmd.get("position_ms").and_then(|v| v.as_i64()) {
                    let clamped_ms = ms.max(0);
                    self.seek_here((clamped_ms as f64) / 1000.0);
                    // Broadcast the exact target seek timestamp immediately so the audio thread's
                    // pre-seek position can never bounce back to the remote device!
                    let uid = settings_prefs::registered_id(&self.settings);
                    if !uid.is_empty() {
                        if let Some(ref cur) = self.current {
                            let now_ms = self.connect_now_ms();
                            let queue_slice: Vec<_> = self.queue.iter().take(30).cloned().collect();
                            let safe_idx = self.index.min(queue_slice.len().saturating_sub(1));
                            let payload = serde_json::json!({
                                "userid": uid,
                                "active_device_id": self.connect_device_id(),
                                "active_device_name": self.connect_device_name(),
                                "active_platform": "desktop",
                                "song_json": cur,
                                "queue_json": queue_slice,
                                "queue_index": safe_idx,
                                "position_ms": clamped_ms,
                                "is_playing": self.playing(),
                                "volume": self.player.volume(),
                                "updated_at": now_ms,
                            });
                            let mut ws_state = payload.clone();
                            ws_state["kind"] = serde_json::json!("state");
                            self.backend.connect_broadcast(ws_state);
                            self.backend.connect_publish(payload);
                            self.connect_pub_at = self.clock_at;
                            self.connect_last_pub_pos_ms = clamped_ms;
                        }
                    }
                }
            }
            "volume" => {
                if let Some(v) = cmd.get("volume").and_then(|v| v.as_f64()) {
                    self.player.set_volume((v as f32).clamp(0.0, 1.0));
                    self.save_volume();
                }
            }
            "play_song" => {
                if let Some(s) = cmd.get("song_json").and_then(|v| serde_json::from_value::<SongItem>(v.clone()).ok()) {
                    self.play_list_local(vec![s], 0);
                }
            }
            "play_next" => {
                if let Some(s) = cmd.get("song_json").and_then(|v| serde_json::from_value::<SongItem>(v.clone()).ok()) {
                    let at = (self.index + 1).min(self.queue.len());
                    self.queue.insert(at, s.clone());
                    if let Some(original) = self.unshuffled.as_mut() {
                        original.push(s);
                    }
                }
            }
            "add_to_queue" => {
                if let Some(s) = cmd.get("song_json").and_then(|v| serde_json::from_value::<SongItem>(v.clone()).ok()) {
                    self.queue.push(s.clone());
                    if let Some(original) = self.unshuffled.as_mut() {
                        original.push(s);
                    }
                }
            }
            "toggle_shuffle" => {
                let next = !self.shuffle;
                self.shuffle = next;
                if next {
                    self.unshuffled = Some(self.queue.clone());
                    self.shuffle_rest();
                } else if let Some(original) = self.unshuffled.take() {
                    let playing = self.current.as_ref().map(|s| s.id.clone());
                    self.index = original.iter().position(|s| Some(&s.id) == playing.as_ref()).unwrap_or(0);
                    self.queue = original;
                }
            }
            "cycle_repeat" => {
                self.repeat = !self.repeat;
            }
            "transfer" => {
                let pos_ms = cmd.get("position_ms").and_then(|v| v.as_i64()).unwrap_or(0);
                let target_secs = (pos_ms.max(0) as f64) / 1000.0;
                let idx = cmd.get("queue_index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let queue: Vec<SongItem> = cmd
                    .get("queue_json")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let target_song = if !queue.is_empty() {
                    Some(queue[idx.min(queue.len().saturating_sub(1))].clone())
                } else {
                    cmd.get("song_json").and_then(|v| serde_json::from_value::<SongItem>(v.clone()).ok())
                };
                self.connect_session = None;
                self.connect_transfer_lock_until_ms = 0;
                if let Some(ref ts) = target_song {
                    if self.current.as_ref().is_some_and(|c| c.id == ts.id) && self.player.has_song() {
                        // Same song already loaded in Desktop's decoder: seek & resume seamlessly without restarting!
                        if !queue.is_empty() {
                            self.queue = queue;
                            self.index = idx.min(self.queue.len().saturating_sub(1));
                        }
                        if target_secs > 0.5 {
                            self.player.seek(target_secs);
                        }
                        self.player.set_paused(false);
                    } else if !queue.is_empty() {
                        let safe_idx = idx.min(queue.len().saturating_sub(1));
                        if target_secs > 0.5 {
                            self.play.seek_on_load = Some((queue[safe_idx].id.clone(), target_secs));
                            self.play.seek_on_load_at_ms = Some(Self::unix_now_ms());
                        }
                        self.play_list_local(queue, safe_idx);
                    } else {
                        if target_secs > 0.5 {
                            self.play.seek_on_load = Some((ts.id.clone(), target_secs));
                            self.play.seek_on_load_at_ms = Some(Self::unix_now_ms());
                        }
                        self.play_list_local(vec![ts.clone()], 0);
                    }
                    // Immediately push live state so Mobile sees Desktop playing and pauses smoothly
                    self.connect_pub_at = -10.0;
                }
            }
            _ => {}
        }
    }

    pub fn open_lossless_check(&mut self) {
        self.window_request = Some(WindowRequest::OpenLosslessCheck);
    }

    pub fn open_settings(&mut self, cat: Option<&str>, sub: Option<&str>) {
        let target = cat.and_then(settings_prefs::Category::from_str).unwrap_or(self.settings_ui.category);
        self.settings_ui.open_at(target, &self.backend);
        if let Some(s) = sub {
            match (target, s) {
                (settings_prefs::Category::AudioLab, "speed") => self.settings_ui.audio_lab_sub = Some("speed"),
                (settings_prefs::Category::AudioLab, "eq") => self.settings_ui.audio_lab_sub = Some("eq"),
                (settings_prefs::Category::AudioLab, "quality") => self.settings_ui.audio_lab_sub = Some("quality"),
                (settings_prefs::Category::AudioLab, "transition") => self.settings_ui.audio_lab_sub = Some("transition"),
                (settings_prefs::Category::Devices, "add") => {
                    self.settings_ui.devices.sub = devices::DevicesSub::Add;
                    self.backend.link_open_pairing();
                }
                _ => {}
            }
        }
    }

    pub fn launch_onboarding(&mut self) {
        self.onboarding.launch(&self.settings);
    }

    pub fn open_onboarding(&mut self, step: Option<&str>, modal: Option<&str>) {
        let s = step.and_then(onboarding::Step::from_str).unwrap_or(onboarding::Step::Splash);
        let m = modal.and_then(onboarding::PhoneModal::from_str).unwrap_or(onboarding::PhoneModal::Closed);
        self.onboarding.launch_at(s, m, &self.settings);
    }

    fn maybe_auto_launch_onboarding(&mut self) {
        if self.onboarding.auto_checked || self.onboarding.open || !self.settings_loaded {
            return;
        }
        self.onboarding.auto_checked = true;
        if !settings_prefs::onboarding_completed(&self.settings) {
            // Skip the onboarding's internal splash on first-time launch since the boot splash already ran
            self.onboarding.launch_skip_splash(&self.settings);
        }
    }

    pub(crate) fn apply_settings(&mut self) {
        crate::i18n::set_choice(settings_prefs::language(&self.settings));
        romanize::HANGUL.store(settings_prefs::hangul_readings(&self.settings), std::sync::atomic::Ordering::Relaxed);
        crate::theme::LIQUID_GLASS.store(settings_prefs::liquid_glass_enabled(&self.settings), std::sync::atomic::Ordering::Relaxed);
        crate::theme::OLED_MODE.store(settings_prefs::oled_mode_enabled(&self.settings), std::sync::atomic::Ordering::Relaxed);
        let lg_int = settings_prefs::pref_f32(&self.settings, &["experimental", "liquidGlassIntensity"], 75.0).round().clamp(20.0, 100.0) as u32;
        crate::theme::LIQUID_INTENSITY.store(lg_int, std::sync::atomic::Ordering::Relaxed);
        crate::theme::LIQUID_RIM_ON.store(settings_prefs::pref_bool(&self.settings, &["experimental", "liquidGlassRim"], true), std::sync::atomic::Ordering::Relaxed);
        crate::theme::LIQUID_CARDS_ON.store(settings_prefs::pref_bool(&self.settings, &["experimental", "liquidGlassCards"], true), std::sync::atomic::Ordering::Relaxed);
        let acc_hex = self
            .settings
            .prefs
            .get("appearance")
            .and_then(|a| a.get("accentHex"))
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(0xf5a623);
        crate::theme::ACCENT_HEX.store(acc_hex, std::sync::atomic::Ordering::Relaxed);
        self.video_captions = settings_prefs::video_captions_enabled(&self.settings);
        self.video_quality = settings_prefs::video_quality_pref(&self.settings);
        self.player.set_eq(settings_prefs::build_eq_settings(&self.settings));
        self.player.set_fx(settings_prefs::build_fx_settings(&self.settings));
        self.player.set_speed(settings_prefs::playback_speed(&self.settings));
        self.player.set_crossfade(settings_prefs::crossfade_secs(&self.settings));
        self.player.set_output(play_on::picked_output(self));
        self.restore_volume();
    }

    pub(crate) fn current_liked(&self) -> bool {
        if let Some(remote) = self.steered() {
            return remote.liked;
        }
        self.current.as_ref().is_some_and(|s| self.liked_ids.contains(&s.id))
    }

    pub(crate) fn steering_remote_name(&self) -> Option<String> {
        self.link_state.as_ref().and_then(|s| s.remote.as_ref()).map(|r| r.name.clone())
    }

    pub(crate) fn push_player_mirror(&mut self, force: bool) {
        // while the player shows the steered phone, what it shows isn't this computer's to tell anyone
        if self.steer.is_some() {
            return;
        }
        let now = self.clock_at;
        let song_id = self.current.as_ref().map(|s| s.id.as_str()).unwrap_or("");
        let mut sig = (self.playing() as u64) ^ ((self.index as u64) << 2) ^ ((self.queue.len() as u64) << 16) ^ ((self.current_liked() as u64) << 1) ^ (((self.player.volume() * 100.0).round() as u64) << 40);
        for b in song_id.bytes() {
            sig = (sig ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        let changed = sig != self.mirror_sig;
        let interval = if changed { 0.25 } else if self.playing() { 5.0 } else { 30.0 };
        if force || (now - self.mirror_pushed_at) >= interval {
            self.mirror_sig = sig;
            self.mirror_pushed_at = now;
            self.backend.link_update_player(remote::build_mirror(self));
        }
        self.connect_publish_if_due(now);
    }

    // takes in whatever the backend finished since the last frame, capping gpu texture uploads per frame when max_uploads is above 0
    pub fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, 6);
    }

    pub fn pump_all(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, usize::MAX);
    }

    fn pump_budget(&mut self, gpu: &Gpu, renderer: &mut Renderer, max_uploads: usize) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        self.auto_reconnect();
        self.onboarding.sync_resources(gpu, renderer);
        let marquee_wanted = if self.onboarding.open && self.onboarding.step == onboarding::Step::Ready {
            let n = if self.onboarding.username.trim().is_empty() {
                settings_prefs::profile_name(&self.settings)
            } else {
                self.onboarding.username.trim().to_string()
            };
            Some((n, true))
        } else if self.settings_ui.open && self.settings_ui.category == settings_prefs::Category::Profiles {
            let n = {
                let s = settings_prefs::profile_name(&self.settings);
                if !s.is_empty() {
                    s
                } else {
                    self.profiles.active().map(|p| p.name.clone()).unwrap_or_default()
                }
            };
            Some((n, false))
        } else {
            None
        };
        self.profiles.sync_resources(gpu, renderer, &self.settings, marquee_wanted);
        let wp_visible = !self.hidden && !self.restricted && !self.full_open;
        self.wallpaper.sync_resources(gpu, renderer, &self.settings, &self.wake, wp_visible);
        if let Some(err) = self.wallpaper.pick_error.take() {
            self.toast(err);
        }
        if let Some(picked) = self.wallpaper.picked_path.take() {
            settings_prefs::set_pref(&mut self.settings, &["appearance", "wallpaperPath"], serde_json::json!(picked));
            self.backend.update_settings(self.settings.clone());
            self.toast("Wallpaper updated.".into());
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.poll_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.poll_tray();
        #[cfg(target_os = "windows")]
        self.poll_smtc();
        // compile the full player's warp and lyrics bloom shaders only once they're actually needed
        if self.warp.is_none() && (self.full_open || self.full_progress.is_some()) {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/warp.agsl")) {
                self.warp = Some(shader);
            }
        }
        if self.lyrics_bloom.is_none() && (self.full_open || self.full_progress.is_some() || self.pane == Some(PaneTab::Lyrics)) {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/lyrics_bloom.agsl")) {
                self.lyrics_bloom = Some(shader);
            }
        }
        let mut replies: Vec<Reply> = std::mem::take(&mut self.deferred);
        replies.extend(self.backend.replies());
        for reply in replies {
            match reply {
                Reply::Canvas { song_id, clip } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.canvas.take() {
                            old.dispose(renderer);
                            self.canvas_image = None;
                            self.canvas_bg = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.canvas = Some(crate::canvas::CanvasPlayer::start(song_id, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::CollectionCanvas { key, clip } => {
                    let matches_route = self.route.as_ref().is_some_and(|p| format!("{:?}", p.opened.id) == key);
                    if matches_route && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.col_canvas.take() {
                            old.dispose(renderer);
                            self.col_canvas_image = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.col_canvas = Some(crate::canvas::CanvasPlayer::start(key, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::ArtistClip { id, clip } => {
                    if self.artist.as_ref().is_some_and(|a| a.id == id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.artist_canvas.take() {
                            old.dispose(renderer);
                        }
                        self.artist_canvas_image = None;
                        if let Some(path) = clip {
                            let (bw, bh) = if settings_prefs::canvas_high_quality(&self.settings) { crate::canvas::BANNER_HQ } else { crate::canvas::BANNER_LQ };
                            self.artist_canvas = Some(crate::canvas::CanvasPlayer::start_sized(id, path, bw, bh, self.wake.clone()));
                        }
                    }
                }
                Reply::VideoStream { song_id, stream, intro_offset } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && self.video_mode {
                        let was_showing = self.yt_video_image.is_some();
                        if let Some(old) = self.yt_video.take() {
                            old.dispose(renderer);
                            self.yt_video_image = None;
                        }
                        self.yt_ambient.reset();
                        // if we were already showing video (e.g. switching quality), skip the 0.75s pre-buffer wait so the new quality appears immediately
                        self.video_ready_at = if was_showing { Some(self.clock_at - 1.0) } else { None };
                        if let Some(info) = stream {
                            self.video_offset_secs = intro_offset;
                            self.video_actual_height = info.height;
                            self.video_qualities = info.available_heights.clone();
                            let start_at = (if self.clock > 0.0 { self.clock } else { self.position() } + intro_offset).max(0.0);
                            self.yt_video = Some(crate::video::YoutubeVideoPlayer::start(
                                song_id,
                                info,
                                self.video_quality,
                                start_at,
                                self.wake.clone(),
                            ));
                        } else {
                            self.video_mode = false;
                            self.video_loading = false;
                            self.video_offset_secs = 0.0;
                            self.video_qualities.clear();
                            self.toast("Music Video Unavailable".into());
                        }
                    }
                }
                other => self.take_reply(other),
            }
        }
        // the artist's banner moves only while their page and hero are on screen
        let artist_showing = settings_prefs::animated_covers_enabled(&self.settings)
            && self.artist.as_ref().is_some_and(|a| self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == a.id));
        if !artist_showing {
            if let Some(old) = self.artist_canvas.take() {
                old.dispose(renderer);
                self.artist_canvas_image = None;
            }
        } else if let Some(c) = self.artist_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted && !self.full_open && self.route.is_none() && self.artist_banner_visible;
            c.set_visible(visible);
            if visible {
                self.artist_canvas_image = c.upload(gpu, renderer);
            }
        }
        let mut uploaded = 0;
        while uploaded < max_uploads {
            let Some((key, pixels)) = self.pending_images.pop_front() else { break };
            self.images.accept(gpu, renderer, key, pixels);
            uploaded += 1;
        }
        // lock music video to the exact same smooth frame clock as the karaoke lyrics (with automatic/saved MV intro offset)
        let base_pos = if self.clock > 0.0 { self.clock } else { self.position() };
        let yt_pos = (base_pos + self.video_offset_secs).max(0.0);
        let yt_paused = !self.playing();
        let yt_failed = self.yt_video.as_ref().is_some_and(|v| v.is_failed());
        if yt_failed {
            if let Some(old) = self.yt_video.take() {
                old.dispose(renderer);
            }
            self.yt_video_image = None;
            self.video_loading = false;
            self.video_ready_at = None;
            self.yt_ambient.reset();
            self.toast("Couldn't load that video quality. Try another.".into());
        }
        let want_yt = self.video_mode
            && self.current.as_ref().is_some_and(|s| self.yt_video.as_ref().is_some_and(|v| v.song_id() == s.id));
        if !want_yt {
            if let Some(old) = self.yt_video.take() {
                old.dispose(renderer);
                self.yt_video_image = None;
                self.yt_ambient.reset();
            }
        } else if let Some(yt) = self.yt_video.as_mut() {
            // decode video while full player is open OR while docked in the right-sidebar Lyrics pane
            let showing = !self.hidden && (self.full_open || self.full_progress.is_some() || self.pane == Some(PaneTab::Lyrics));
            yt.sync_clock(yt_pos, yt_paused, self.player.speed() as f64);
            yt.set_visible(showing);
            if showing {
                self.yt_video_image = yt.upload(gpu, renderer);
                if self.yt_video_image.is_some() {
                    let ready_at = *self.video_ready_at.get_or_insert(self.clock_at);
                    if self.clock_at - ready_at >= 0.12 {
                        self.video_loading = false;
                    }
                }
                if let Some(edges) = yt.take_edges() {
                    self.yt_ambient.follow(edges, self.clock_at);
                }
            }
        }
        // stop animated cover if disabled or song changed, otherwise upload its newest decoded frame in place
        let want_canvas = settings_prefs::animated_covers_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.canvas.as_ref().is_some_and(|c| c.song_id() == s.id));
        if !want_canvas {
            if let Some(old) = self.canvas.take() {
                old.dispose(renderer);
                self.canvas_image = None;
                self.canvas_bg = None;
            }
        } else if let Some(canvas) = self.canvas.as_mut() {
            // rest the animated cover while a youtube video is actively drawing frames over it
            let showing = (self.full_open || self.full_progress.is_some()) && !self.hidden && !self.restricted && self.yt_video_image.is_none();
            let behind = settings_prefs::canvas_background_enabled(&self.settings);
            canvas.set_visible(showing);
            canvas.set_background(showing && behind);
            if showing {
                self.canvas_image = canvas.upload(gpu, renderer);
                self.canvas_bg = if behind { canvas.upload_bg(gpu, renderer) } else { None };
            }
        }
        // manage the album/playlist page's animated canvas lifecycle (auto-stops when leaving the page)
        let want_col_canvas = settings_prefs::animated_covers_enabled(&self.settings)
            && !self.full_open
            && self.route.as_ref().is_some_and(|r| self.col_canvas.as_ref().is_some_and(|c| c.song_id() == format!("{:?}", r.opened.id)));
        if !want_col_canvas {
            if let Some(old) = self.col_canvas.take() {
                old.dispose(renderer);
                self.col_canvas_image = None;
            }
        } else if let Some(c) = self.col_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted;
            c.set_visible(visible);
            if visible {
                self.col_canvas_image = c.upload(gpu, renderer);
            }
        }
        self.take_side_replies();
        self.pump_mcp();
    }

    // one answer from the backend that doesn't need the gpu, the ones that do wait for the next drawn frame
    fn take_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Home(Ok(page)) => {
                self.home.set_feed(Feed::Ready(page));
                // asked for once the feed is in, so the settings are known by then
                self.backend.recommend(self.settings.hide_explicit);
            }
            Reply::Recommended(kind, rows) => self.home.set_recommended(kind, rows),
            Reply::ArtistVideos { live, music } => self.home.set_artist_videos(live, music),
            Reply::Home(Err(e)) => {
                eprintln!("home feed failed: {e}");
                self.home.set_feed(Feed::Failed);
            }
            Reply::Image { key, pixels } => {
                // Live cover-color accent extraction when "Match cover color" is enabled
                if settings_prefs::cover_color_theming_enabled(&self.settings) {
                    if let (Some(cur), Some(px)) = (self.current.as_ref(), pixels.as_ref()) {
                        if !cur.thumbnail.is_empty() && key.starts_with(cur.thumbnail.as_str()) {
                            if let Some(hex) = dominant_accent_hex(&px.rgba) {
                                crate::theme::ACCENT_HEX.store(hex, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                    }
                }
                // drop decoded bitmaps that land while hidden so pending images never pile up in ram
                if !self.hidden {
                    while self.pending_images.len() >= 64 {
                        self.pending_images.pop_front();
                    }
                    self.pending_images.push_back((key, pixels));
                }
            }
            Reply::Lyrics { song_id, lyrics, picked } => {
                if self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    self.lyrics = lyrics.map_or(LyricsState::Missing, LyricsState::Found);
                    self.lyrics_source = picked;
                }
            }
            Reply::LyricsScan { song_id, found } => {
                self.lyrics_scanning = false;
                self.lyrics_found = Some((song_id, found));
            }
            Reply::Stream { song_id, result } => self.accept_stream(song_id, result),
            Reply::LosslessUpgrade { song_id, stream } => self.accept_lossless_upgrade(song_id, stream),
            Reply::LosslessNeedsCheck => {
                self.toast("Verify Lossless in the check window to enable FLAC.".into());
                self.window_request = Some(WindowRequest::OpenLosslessCheck);
            }
            Reply::LosslessSessionSaved(res) => match res {
                Ok(_) => {
                    self.toast("Lossless verified — upgrading stream to FLAC.".into());
                    self.trigger_lossless_upgrade();
                }
                Err(e) => self.toast(format!("Lossless check failed: {e}")),
            },
            Reply::Next { song_id, result } => self.accept_next(song_id, result),
            Reply::More { seed, result } => self.accept_more(seed, result),
            Reply::Collection { id, result } => {
                sheet::collection_arrived(self, &id, result.as_ref().ok().map(|c| c.songs.clone()));
                if let Some(page) = self.route.as_mut().filter(|p| p.opened.id == id) {
                    if let Ok(col_data) = &result {
                        if settings_prefs::animated_covers_enabled(&self.settings) {
                            let key = format!("{:?}", id);
                            let is_album = matches!(id, CollectionId::Album(_));
                            let first = col_data.songs.first().cloned();
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, first, hq);
                        }
                    }
                    page.loaded = Some(result);
                }
            }
            Reply::Settings(s) => {
                let first_load = !self.settings_loaded;
                self.settings_loaded = true;
                let was_canvas = settings_prefs::animated_covers_enabled(&self.settings);
                let was_hq = settings_prefs::canvas_high_quality(&self.settings);
                self.settings = s.clone();
                self.settings_ui.devices.device_name_synced = false;
                self.onboarding.sync_profile_from_settings(&s);
                self.apply_settings();
                self.refresh_greeting();
                self.maybe_auto_launch_onboarding();
                // if cover quality changed, refresh animated cover (and active on-demand video) right away
                let now_canvas = settings_prefs::animated_covers_enabled(&self.settings);
                let now_hq = settings_prefs::canvas_high_quality(&self.settings);
                if let Some(song) = self.current.clone() {
                    if now_canvas && (!was_canvas || now_hq != was_hq) {
                        self.backend.canvas(song, now_hq);
                    }
                }
                #[cfg(target_os = "linux")]
                self.sync_top_bar_pref_once();
                self.maybe_check_update();
                let u = settings_prefs::supabase_url(&self.settings);
                let k = settings_prefs::supabase_anon_key(&self.settings);
                if settings_prefs::guest_id(&self.settings).is_empty() {
                    let install_uuid = settings_prefs::ensure_telemetry_install_id(&mut self.settings);
                    self.backend.resolve_guest_id(u.clone(), k.clone(), install_uuid);
                }
                let dc_id = settings_prefs::discord_id(&self.settings);
                let g_id = settings_prefs::google_id(&self.settings);
                let rid = settings_prefs::registered_id(&self.settings);
                if first_load && (dc_id.is_some() || g_id.is_some()) && rid.is_empty() {
                    if let Some(d) = dc_id {
                        self.backend.sign_in_provider(u, k, "discord", d);
                    } else if let Some(g) = g_id {
                        self.backend.sign_in_provider(u, k, "google", g);
                    }
                } else if first_load && !rid.is_empty() {
                    self.backend.sync_account_library(u, k, Some(rid.clone()), rid);
                }
            }
            Reply::Storage(stats) => self.storage = stats,
            Reply::DownloadedIds(ids) => {
                let is_dl_page = self.route.as_ref().is_some_and(|r| {
                    matches!(&r.opened.id, CollectionId::Playlist(p) if p == crate::backend::LOCAL_DOWNLOADS_ID)
                });
                self.downloaded_ids = ids;
                if is_dl_page {
                    self.backend.collection(CollectionId::Playlist(crate::backend::LOCAL_DOWNLOADS_ID.to_string()));
                }
            }
            Reply::Session(session) => self.restore_session(session),
            Reply::LocalTracks { tracks, scanning } => self.local.accept(tracks, scanning),
            Reply::Outputs(list) => self.accept_outputs(list),
            Reply::PickedPicture(path) => self.playlist_form.picked(path),
            Reply::Toast(msg) => {
                self.modules.adding = false;
                self.toast(msg);
            }
            Reply::Integration(news) => settings_integrations::accept(self, news),
            Reply::Update(news) => self.accept_update(news),
            Reply::Profiles(news) => self.accept_profiles(news),
            Reply::Modules(list) => {
                self.modules.adding = false;
                self.modules.list = list;
            }
            Reply::McpStatus(status) => {
                self.mcp_status = status;
            }
            Reply::Search { query, filter, result } => {
                if let Some(pending) = self.pending_open_artist.take() {
                    if query.eq_ignore_ascii_case(&pending) && filter.as_deref() == Some("artists") {
                        if let Ok(ref res) = result {
                            let found = res
                                .top
                                .iter()
                                .chain(res.sections.iter().flat_map(|s| s.items.iter()))
                                .find_map(|item| match item {
                                    cadenza_core::youtube::models::YTItem::Artist(a) if !a.id.is_empty() => {
                                        Some((a.id.clone(), a.title.clone()))
                                    }
                                    _ => None,
                                });
                            if let Some((aid, aname)) = found {
                                self.open_artist(aid, aname, None);
                                return;
                            }
                        }
                        self.toast(format!("Couldn't open artist profile for {pending}."));
                        return;
                    } else {
                        self.pending_open_artist = Some(pending);
                    }
                }
                self.search.accept(query, filter, result);
            }
            Reply::SearchMore { query, filter, result } => self.search.accept_more(query, filter, result),
            Reply::SearchSuggestions { query, suggestions } => self.search.accept_suggestions(query, suggestions),
            Reply::Moods(result) => self.search.moods = Some(result),
            Reply::Category { browse_id, result } => self.search.accept_category(browse_id, result),
            Reply::Artist { id, result } => {
                sheet::artist_arrived(self, &id, result.as_ref().ok().map(|d| crate::pages::artist::artist_songs(&d.page)));
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if let Ok(data) = &result {
                        view.name = data.page.artist.title.clone();
                    }
                    view.loaded = Some(result);
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::ArtistEditorial { id, apple } => {
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if apple.is_some() {
                        view.apple = apple;
                    }
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::SongAbout { song_id, about } => self.song_about.accept(&song_id, about),
            Reply::OnboardingArtists { query, artists } => self.onboarding.accept_artist_results(query, artists),
            Reply::ArtistAvatar { song_id, url } => self.integrations.set_artist_avatar(&song_id, url),
            Reply::TasteSeeded => self.onboarding.on_taste_seeded(),
            Reply::LocalRecommended(batch) => {
                self.local_recs = batch.clone();
                self.home.set_local_recommended(batch);
            }
            Reply::GoogleAuthorized(res) => {
                self.onboarding.awaiting_google = false;
                match res {
                    Ok(profile) => {
                        settings_prefs::set_pref(&mut self.settings, &["profile", "name"], serde_json::json!(profile.display_name));
                        settings_prefs::set_pref(&mut self.settings, &["profile", "authProvider"], serde_json::json!("google"));
                        settings_prefs::set_pref(&mut self.settings, &["profile", "googleId"], serde_json::json!(profile.id));
                        settings_prefs::set_pref(&mut self.settings, &["profile", "googleName"], serde_json::json!(profile.display_name));
                        if let Some(av) = profile.avatar_url {
                            settings_prefs::set_pref(&mut self.settings, &["profile", "googleAvatarUrl"], serde_json::json!(av));
                        }
                        settings_prefs::ensure_profile_card_meta(&mut self.settings);
                        let u = settings_prefs::supabase_url(&self.settings);
                        let k = settings_prefs::supabase_anon_key(&self.settings);
                        let rid = settings_prefs::registered_id(&self.settings);
                        if !rid.is_empty() {
                            self.backend.bind_provider(u, k, rid, "google", profile.id);
                        } else {
                            self.backend.sign_in_provider(u, k, "google", profile.id);
                        }
                        self.backend.update_settings(self.settings.clone());
                        self.refresh_greeting();
                        self.toast(format!("Signed in with Google as {}.", profile.display_name));
                    }
                    Err(msg) => self.toast(msg),
                }
            }
            Reply::GuestId(gid) => {
                if !gid.is_empty() && settings_prefs::guest_id(&self.settings) != gid {
                    settings_prefs::set_pref(&mut self.settings, &["profile", "guestId"], serde_json::json!(gid));
                    self.backend.update_settings(self.settings.clone());
                }
            }
            Reply::RegisteredId(rid) => {
                if !rid.is_empty() {
                    let prev = settings_prefs::registered_id(&self.settings);
                    let prev_opt = if prev.is_empty() { None } else { Some(prev.clone()) };
                    if prev != rid {
                        settings_prefs::set_pref(&mut self.settings, &["profile", "registeredId"], serde_json::json!(rid));
                        self.backend.update_settings(self.settings.clone());
                    }
                    let u = settings_prefs::supabase_url(&self.settings);
                    let k = settings_prefs::supabase_anon_key(&self.settings);
                    self.backend.sync_account_library(u, k, prev_opt, rid);
                }
            }
            Reply::AccountBindConflict { rejected_provider, primary_id } => {
                // Revert the rejected provider locally so a single Cadenza player can never hold two different Cadenza IDs
                let provider_label = if rejected_provider == "discord" {
                    settings_prefs::set_pref(&mut self.settings, &["integrations", "discord", "account"], serde_json::json!(null));
                    settings_prefs::set_pref(&mut self.settings, &["integrations", "discord", "unlinked"], serde_json::json!(true));
                    "Discord"
                } else {
                    settings_prefs::set_pref(&mut self.settings, &["profile", "googleId"], serde_json::json!(""));
                    settings_prefs::set_pref(&mut self.settings, &["profile", "googleName"], serde_json::json!(""));
                    settings_prefs::set_pref(&mut self.settings, &["profile", "googleAvatarUrl"], serde_json::json!(""));
                    if settings_prefs::pref_str(&self.settings, &["profile", "authProvider"], "") == "google" {
                        settings_prefs::set_pref(&mut self.settings, &["profile", "authProvider"], serde_json::json!(""));
                    }
                    "Google"
                };
                if let Some(uid) = primary_id.filter(|s| !s.is_empty()) {
                    let prev = settings_prefs::registered_id(&self.settings);
                    let prev_opt = if prev.is_empty() { None } else { Some(prev.clone()) };
                    if prev != uid {
                        settings_prefs::set_pref(&mut self.settings, &["profile", "registeredId"], serde_json::json!(uid));
                    }
                    let u = settings_prefs::supabase_url(&self.settings);
                    let k = settings_prefs::supabase_anon_key(&self.settings);
                    self.backend.sync_account_library(u, k, prev_opt, uid);
                }
                self.backend.update_settings(self.settings.clone());
                self.refresh_greeting();
                self.toast(format!(
                    "That {provider_label} account is already linked to another Cadenza ID. Sign out or unbind it there first."
                ));
            }
            Reply::ConnectState { devices, session, clock_offset_ms } => {
                if settings_prefs::registered_id(&self.settings).is_empty() {
                    self.clear_connect_state();
                    return;
                }
                self.connect_clock_offset_ms = clock_offset_ms;
                self.connect_devices = devices;
                let my_id = self.connect_device_id();
                let now_ms = self.connect_now_ms();
                if let Some(ref s) = session {
                    let is_me = s.active_device_id == my_id;
                    let fresh = (now_ms - s.updated_at).abs() < 25_000;
                    if !is_me && fresh {
                        // Strict single-output rule: Mobile is active -> pause Desktop local audio
                        if s.is_playing && self.player.has_song() && !self.player.paused() {
                            self.player.set_paused(true);
                        }
                        // Never let an older in-flight REST poll overwrite a newer Realtime WS update or optimistic command
                        let ws_fresh = (Self::unix_now_ms() - self.connect_last_ws_local_ms) < 6500;
                        let dev_switched = self
                            .connect_session
                            .as_ref()
                            .is_none_or(|prev| prev.active_device_id != s.active_device_id);
                        if now_ms >= self.connect_optimistic_until_ms && (dev_switched || s.updated_at >= self.connect_last_applied_at) {
                            self.connect_last_applied_at = s.updated_at;
                            let song_id = s.song_json.as_ref().map(|x| x.id.as_str()).unwrap_or("");
                            if !ws_fresh || dev_switched || song_id != self.connect_anchor_song || s.is_playing != self.connect_anchor_playing {
                                self.connect_absorb_remote_clock(s, dev_switched, false);
                            }
                            if let Some(ref remote_song) = s.song_json {
                                let song_changed = self.current.as_ref().map(|c| c.id.as_str()) != Some(remote_song.id.as_str());
                                self.current = Some(remote_song.clone());
                                if !s.queue_json.is_empty() {
                                    self.queue = s.queue_json.clone();
                                    self.index = (s.queue_index.max(0) as usize).min(self.queue.len().saturating_sub(1));
                                } else {
                                    self.queue = vec![remote_song.clone()];
                                    self.index = 0;
                                }
                                if settings_prefs::animated_covers_enabled(&self.settings)
                                    && self.canvas.as_ref().is_none_or(|c| c.song_id() != remote_song.id)
                                {
                                    let hq = settings_prefs::canvas_high_quality(&self.settings);
                                    self.backend.canvas(remote_song.clone(), hq);
                                }
                                if song_changed || matches!(self.lyrics, LyricsState::Nothing) {
                                    self.lyrics = LyricsState::Finding;
                                    self.backend.lyrics(remote_song.clone(), crate::backend::LyricsPick::Usual);
                                }
                            }
                            self.connect_session = session;
                        }
                        return;
                    }
                    if is_me && (now_ms - s.command_seq).abs() < 25_000 {
                        if let Some(cmd) = s.pending_command.clone() {
                            if self.connect_claim_cmd(&cmd, s.command_seq) {
                                let is_seek = cmd.get("action").and_then(|v| v.as_str()) == Some("seek");
                                self.handle_connect_command(cmd);
                                if !is_seek {
                                    self.connect_pub_at = -10.0;
                                }
                            }
                        }
                    }
                    // On cold startup (nothing playing locally yet), hydrate last-played song/queue from cloud
                    // so both Desktop and Mobile stay in sync on what was last played!
                    if !self.connect_hydrated_last_played && !self.playing() && !self.player.has_song() {
                        self.connect_hydrated_last_played = true;
                        if let Some(ref last_song) = s.song_json {
                            let changed = self.current.as_ref().map(|c| c.id.as_str()) != Some(last_song.id.as_str());
                            if changed {
                                self.current = Some(last_song.clone());
                                if !s.queue_json.is_empty() {
                                    self.queue = s.queue_json.clone();
                                    self.index = (s.queue_index.max(0) as usize).min(self.queue.len().saturating_sub(1));
                                } else {
                                    self.queue = vec![last_song.clone()];
                                    self.index = 0;
                                }
                                let pos_secs = (s.position_ms.max(0) as f64) / 1000.0;
                                if pos_secs > 1.0 {
                                    self.play.seek_on_load = Some((last_song.id.clone(), pos_secs));
                                }
                                if settings_prefs::animated_covers_enabled(&self.settings) {
                                    let hq = settings_prefs::canvas_high_quality(&self.settings);
                                    self.backend.canvas(last_song.clone(), hq);
                                }
                                self.lyrics = LyricsState::Finding;
                                self.backend.lyrics(last_song.clone(), crate::backend::LyricsPick::Usual);
                            }
                        }
                    }
                }
                if now_ms >= self.connect_optimistic_until_ms {
                    self.connect_session = session;
                }
            }
            Reply::JamSignal { code, kind, device_id } => {
                if !self.jam.is_host() || self.jam.room_code.as_deref() != Some(code.as_str()) {
                    return;
                }
                if kind == "jam_hello" {
                    self.jam.record_guest_hello(&device_id);
                    self.push_jam_host_state();
                } else if kind == "jam_bye" {
                    self.jam.record_guest_bye(&device_id);
                    self.push_jam_host_state();
                }
            }
            Reply::JamRoom { code, session, listener_count } => {
                if !self.jam.is_guest() || self.jam.room_code.as_deref() != Some(code.as_str()) {
                    return;
                }
                if let Some(lc) = listener_count {
                    self.jam.listener_count = lc.max(1);
                }
                if let Some(remote) = session {
                    let local_id = self.current.as_ref().map(|s| s.id.as_str());
                    let local_playing = self.playing();
                    let local_pos_ms = (self.position() * 1000.0) as i64;
                    let now_ms = self.connect_now_ms();
                    let action = self.jam.compute_guest_sync(
                        &remote,
                        local_id,
                        local_playing,
                        local_pos_ms,
                        now_ms,
                    );
                    let switching_track = action.play_song.is_some() && !action.queue.is_empty();
                    if switching_track {
                        self.jam.pending_seek_ms = action.seek_ms;
                        self.jam.pending_playing = action.set_playing;
                        self.play_list(action.queue, action.queue_index);
                        if action.set_playing == Some(false) {
                            self.pause_playback();
                        }
                    } else {
                        if let Some(should_play) = action.set_playing {
                            if should_play && !self.playing() {
                                self.resume_or_retry();
                            } else if !should_play && self.playing() {
                                self.pause_playback();
                            }
                        }
                        if let Some(seek_ms) = action.seek_ms {
                            self.seek_here((seek_ms.max(0) as f64) / 1000.0);
                        }
                    }
                } else {
                    let was_connected = self.jam.synced_song.is_some() || !self.jam.host_name.is_empty();
                    self.backend.jam_disconnect();
                    self.jam.leave();
                    if was_connected {
                        self.toast(format!("Host ended Jam · {code}."));
                    } else {
                        self.toast(format!("No active Jam room found for {code}."));
                    }
                }
            }
            Reply::ConnectRealtime { payload, clock_offset_ms } => {
                if settings_prefs::registered_id(&self.settings).is_empty() {
                    self.clear_connect_state();
                    return;
                }
                self.connect_clock_offset_ms = clock_offset_ms;
                let my_id = self.connect_device_id();
                let now_ms = self.connect_now_ms();
                let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                if kind == "cmd" {
                    let target = payload.get("target_device_id").and_then(|v| v.as_str()).unwrap_or("");
                    let seq = payload.get("command_seq").and_then(|v| v.as_i64()).unwrap_or(0);
                    if target == my_id && self.connect_claim_cmd(&payload, seq) {
                        let is_seek = payload.get("action").and_then(|v| v.as_str()) == Some("seek");
                        self.handle_connect_command(payload);
                        // Immediately push updated state back so the remote UI snaps in sync
                        if !is_seek {
                            self.connect_pub_at = -10.0;
                        }
                    }
                } else if kind == "state" {
                    if let Ok(s) = serde_json::from_value::<cadenza_core::supabase::LiveSession>(payload) {
                        if !s.active_device_id.is_empty() && s.active_device_id != my_id {
                            let same_song = s.song_json.as_ref().map(|x| x.id.as_str()) == Some(self.connect_anchor_song.as_str());
                            if now_ms < self.connect_optimistic_until_ms && same_song {
                                return;
                            }
                            // Realtime WebSocket state is always live — never drop it due to cross-device clock skew!
                            self.connect_last_applied_at = s.updated_at;
                            self.connect_last_ws_local_ms = Self::unix_now_ms();
                            self.connect_absorb_remote_clock(&s, false, true);
                            if s.is_playing && self.player.has_song() && !self.player.paused() {
                                self.player.set_paused(true);
                            }
                            if let Some(ref remote_song) = s.song_json {
                                let song_changed = self.current.as_ref().map(|c| c.id.as_str()) != Some(remote_song.id.as_str());
                                self.current = Some(remote_song.clone());
                                if !s.queue_json.is_empty() {
                                    self.queue = s.queue_json.clone();
                                    self.index = (s.queue_index.max(0) as usize).min(self.queue.len().saturating_sub(1));
                                } else {
                                    self.queue = vec![remote_song.clone()];
                                    self.index = 0;
                                }
                                if settings_prefs::animated_covers_enabled(&self.settings)
                                    && self.canvas.as_ref().is_none_or(|c| c.song_id() != remote_song.id)
                                {
                                    let hq = settings_prefs::canvas_high_quality(&self.settings);
                                    self.backend.canvas(remote_song.clone(), hq);
                                }
                                if song_changed || matches!(self.lyrics, LyricsState::Nothing) {
                                    self.lyrics = LyricsState::Finding;
                                    self.backend.lyrics(remote_song.clone(), crate::backend::LyricsPick::Usual);
                                }
                            }
                            self.connect_session = Some(s);
                        }
                    }
                }
            }
            gpu @ (Reply::Canvas { .. } | Reply::CollectionCanvas { .. } | Reply::ArtistClip { .. } | Reply::VideoStream { .. }) => {
                // keep only the newest pending gpu reply of each kind while hidden
                self.deferred.retain(|prev| std::mem::discriminant(prev) != std::mem::discriminant(&gpu));
                self.deferred.push(gpu);
            }
        }
    }

    // the library and mochy link come on channels of their own
    fn take_side_replies(&mut self) {
        let library: Vec<LibraryReply> = self.backend.library_replies().collect();
        for reply in library {
            match reply {
                LibraryReply::Snapshot(snapshot) => {
                    self.liked_ids = snapshot.liked_ids.iter().cloned().collect();
                    self.lyrics_offsets = snapshot.lyrics_offsets.clone();
                    // Live-refresh any currently opened user playlist when songs are added/removed/edited
                    let mut close_deleted = false;
                    if let Some(page) = self.route.as_mut() {
                        if let CollectionId::Playlist(pid) = page.opened.id.clone() {
                            if let Some(summary) = snapshot.playlists.iter().find(|p| p.id == pid) {
                                if let Some(Ok(col)) = page.loaded.as_mut() {
                                    let keep: HashSet<&str> = summary.song_ids.iter().map(String::as_str).collect();
                                    col.songs.retain(|s| keep.contains(s.id.as_str()));
                                    col.title = summary.name.clone();
                                }
                                self.backend.collection(CollectionId::Playlist(pid));
                            } else if page.editable {
                                close_deleted = true;
                            }
                        }
                    }
                    if close_deleted {
                        self.close_route();
                    }
                    self.check_new_badges(&snapshot);
                    self.home.set_library(snapshot.clone());
                    self.library.accept(snapshot);
                }
                LibraryReply::CoverError(message) => self.toast(message),
            }
        }
        let link_events: Vec<LinkReply> = self.backend.link_replies().collect();
        for ev in link_events {
            match ev {
                LinkReply::State(state) => {
                    self.link_state = Some(state);
                    steer::follow(self);
                }
                LinkReply::Command(cmd) => remote::handle_command(self, cmd),
                LinkReply::Toast(msg) | LinkReply::RemoteError(msg) => self.toast(msg),
                LinkReply::PairResult(Ok(dev)) => {
                    self.onboarding.on_paired(dev.id.clone(), &self.backend);
                    self.settings_ui.devices.on_paired(dev.name.clone());
                    self.toast(format!("Paired with {}.", dev.name));
                }
                LinkReply::PairResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err.clone(), true));
                    self.onboarding.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err.clone(), true));
                    self.onboarding.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Ok(_)) => {}
                LinkReply::Paired { id, name } => {
                    // the phone typed the code: leave the code screens, the same as when this computer started it
                    self.onboarding.on_paired(id, &self.backend);
                    if self.settings_ui.devices.is_pairing() {
                        self.backend.link_close_pairing();
                        self.settings_ui.devices.on_paired(if name.is_empty() { "your device".into() } else { name });
                    }
                }
                LinkReply::SyncResult { id, result } => {
                    self.onboarding.on_synced(&id);
                    match result {
                        Ok(msg) if msg.is_empty() => {}
                        // onboarding's first sync may already be running, and saying so there only confuses
                        Err(err) if err.contains("Already syncing") && self.onboarding.active() => {}
                        Ok(msg) | Err(msg) => self.toast(msg),
                    }
                }
            }
        }
    }

    // keeps the music going while the window is hidden, taking the backend's answers and the player's news with nothing drawn
    pub fn background(&mut self, time: f32) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.poll_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.poll_tray();
        #[cfg(target_os = "windows")]
        self.poll_smtc();
        let replies: Vec<Reply> = self.backend.replies().collect();
        for reply in replies {
            self.take_reply(reply);
        }
        self.take_side_replies();
        #[cfg(not(target_os = "android"))]
        self.pump_mcp();
        self.tick_playback(time);
        self.tick_clock(time);
        self.connect_publish_if_due(time);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    // automatically reconnects and reloads Home / Search / Moods once Wi-Fi or mobile data comes back
    fn auto_reconnect(&mut self) {
        if self.hidden {
            return;
        }
        let home_failed = matches!(self.home.feed, Feed::Failed);
        let search_failed = matches!(self.search.results, Some(Err(_))) && !self.search.query.trim().is_empty();
        let moods_failed = matches!(self.search.moods, Some(Err(_)));
        if !home_failed && !search_failed && !moods_failed {
            self.net_retry_at = 0.0;
            return;
        }
        if self.clock_at < self.net_retry_at {
            return;
        }
        self.net_retry_at = self.clock_at + 4.0;
        self.backend.recover();
        if home_failed {
            self.home.feed = Feed::Loading;
            self.backend.home();
        }
        if search_failed {
            let q = self.search.query.trim().to_string();
            let filter = crate::pages::search::FILTERS
                .get(self.search.filter)
                .and_then(|(_, f)| *f);
            self.search.loading = true;
            self.backend.search(&q, filter, self.settings.hide_explicit);
        }
        if moods_failed {
            self.search.moods = None;
            self.backend.moods();
        }
    }

    // the window was covered, minimised or shown again, and animated covers rest while nobody can see them
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        if hidden {
            self.player.set_meter_active(false);
            self.pause_decoders();
            if self.current.is_some() {
                self.bg_media_pending = true;
            }
        } else {
            // retry any failed offline views immediately when returning to the app (e.g. after turning Wi-Fi/data back on)
            self.net_retry_at = 0.0;
            if !self.restricted {
                self.resume_foreground_media();
            }
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn is_restricted(&self) -> bool {
        self.restricted
    }

    pub fn background_restriction(&self) -> bool {
        settings_prefs::background_restriction_enabled(&self.settings)
    }

    pub fn has_cached_images(&self) -> bool {
        self.images.has_ready() || !self.retired_images.is_empty()
    }

    // sweeps expired cover textures, retired video textures and the idle japanese dictionary
    pub fn sweep_idle(&mut self, renderer: &mut Renderer) -> bool {
        let mut freed = false;
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
            freed = true;
        }
        freed |= self.images.sweep(renderer);
        freed |= romanize::sweep_idle();
        freed
    }

    pub fn set_restricted(&mut self, restricted: bool) {
        self.restricted = restricted;
        if restricted {
            if self.video_mode && self.full_open && !self.hidden {
                for canvas in [self.canvas.as_ref(), self.col_canvas.as_ref(), self.artist_canvas.as_ref()].into_iter().flatten() {
                    canvas.set_visible(false);
                }
            } else {
                self.pause_decoders();
            }
        } else if !self.hidden {
            self.resume_foreground_media();
        }
    }

    // frees cover textures, video buffers and the japanese dictionary when hidden so background ram stays tiny
    pub fn enter_background(&mut self, renderer: &mut Renderer) {
        self.hidden = true;
        self.restricted = true;
        self.player.set_meter_active(false);
        self.release_video_gpu(renderer);
        self.pending_images.clear();
        self.pending_images.shrink_to_fit();
        self.images.trim_background(renderer);
        romanize::unload_dictionary();
    }

    // trims video decoders, offscreen covers and the dictionary while unfocused so the app stays light behind other windows
    pub fn trim_unfocused(&mut self, renderer: &mut Renderer) {
        self.restricted = true;
        if self.video_mode && self.full_open && !self.hidden {
            // keep an active music video playing smoothly while unfocused (e.g. second monitor or split screen); only rest decorative covers
            for canvas in [self.canvas.as_ref(), self.col_canvas.as_ref(), self.artist_canvas.as_ref()].into_iter().flatten() {
                canvas.set_visible(false);
            }
        } else {
            self.release_video_gpu(renderer);
        }
        self.images.trim_offscreen(renderer, Duration::from_secs(5));
        romanize::unload_dictionary();
    }

    fn pause_decoders(&self) {
        for canvas in [self.canvas.as_ref(), self.col_canvas.as_ref(), self.artist_canvas.as_ref()].into_iter().flatten() {
            canvas.set_visible(false);
        }
        if let Some(yt) = self.yt_video.as_ref() {
            yt.set_visible(false);
        }
    }

    fn release_video_gpu(&mut self, renderer: &mut Renderer) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        if let Some(c) = self.canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.col_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.artist_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(yt) = self.yt_video.as_mut() {
            yt.release_gpu(renderer);
        }
        self.canvas_image = None;
        self.canvas_bg = None;
        self.col_canvas_image = None;
        self.artist_canvas_image = None;
        self.yt_video_image = None;
    }

    // fetches lyrics and animated media skipped while a track changed in the background
    fn resume_foreground_media(&mut self) {
        if !std::mem::take(&mut self.bg_media_pending) {
            return;
        }
        let Some(song) = self.current.clone() else { return };
        if matches!(self.lyrics, LyricsState::Nothing) {
            self.lyrics = LyricsState::Finding;
            self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
        }
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        if settings_prefs::animated_covers_enabled(&self.settings) && self.canvas.as_ref().is_none_or(|c| c.song_id() != song.id) {
            self.backend.canvas(song.clone(), hq);
        }
        if self.video_mode && self.yt_video.as_ref().is_none_or(|v| v.song_id() != song.id) {
            let max_h = if self.phone { self.video_quality.min(480) } else { self.video_quality };
            self.backend.video_stream(song, max_h);
        }
    }

    // whether hidden window ticks are needed — keep lightweight background tick alive when signed in for Cadenza Connect
    pub fn needs_background(&self) -> bool {
        self.playing()
            || self.buffering()
            || self.play.want_now.is_some()
            || self.sleep_timer.is_running()
            || !settings_prefs::registered_id(&self.settings).is_empty()
    }

    // how long the event loop can sleep before the next frame, zero for live animations, a timer for slow ticks, none when idle
    pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {
        if self.restricted && !(self.video_mode && self.full_open && !self.hidden) {
            // while unfocused with background restriction on, skip decorative animations and tick slowly when playing or signed in for Cadenza Connect
            if self.playing()
                || self.jam.is_active()
                || self.sleep_timer.is_running()
                || self.toast.is_some()
                || !settings_prefs::registered_id(&self.settings).is_empty()
            {
                return Some(Duration::from_secs(1));
            }
            return None;
        }
        let closing_page = self.route_progress.is_none() && (self.closing_route.is_some() || (self.closing_artist.is_some() && self.route.is_none()));
        if self.onboarding.active() || !self.pending_images.is_empty() || self.full_progress.is_some() || closing_page {
            return Some(Duration::ZERO);
        }
        if self.buffering() {
            return Some(Duration::ZERO);
        }
        let mut soonest: Option<Duration> = None;
        let mut push = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        let synced_lyrics = matches!(&self.lyrics, LyricsState::Found(f) if f.is_synced);
        // the phone's player only moves its lyrics while they're the view showing
        let lyrics_shown = !self.queue_open && (!self.phone || self.lyrics_open);
        if self.full_open {
            if self.video_mode && self.yt_video_image.is_some() {
                // in music video mode, video frames wake the window at native 24-30fps; cap karaoke captions to ~35fps instead of uncapped 144Hz+
                if self.playing() && self.video_captions && lyrics_shown && synced_lyrics {
                    push(Duration::from_millis(28));
                }
            } else if (self.playing() && lyrics_shown && synced_lyrics) || self.yt_ambient.is_fading(time) {
                // cap full-player audio lyrics & warp to 60fps on desktop and 40fps on mobile to keep thermals cool
                push(Duration::from_millis(if self.phone { 25 } else { 16 }));
            }
        } else if self.playing() && self.pane == Some(PaneTab::Lyrics) && synced_lyrics {
            push(Duration::from_millis(16));
        }
        if self.full_open {
            // only animate the backdrop warp while actually playing so a paused player sits at 0% GPU
            if self.playing() && self.settings.animated_backgrounds && self.yt_video_image.is_none() {
                push(Duration::from_millis(if self.phone { 50 } else { 33 }));
            }
            if let Some(left) = player::controls_hide_in(self, time) {
                push(Duration::from_secs_f32(left.max(0.05)));
            }
            if let Some(left) = volume::fold_in(self, time) {
                push(Duration::from_secs_f32(left));
            }
        }
        if !self.full_open && self.tab == Tab::Home && self.route.is_none() {
            if matches!(self.home.feed, Feed::Loading) {
                return Some(Duration::ZERO);
            }
            let scroll_y = ui.scroll_offset(id("home"));
            if self.home.hero.is_animating(scroll_y, viewport_h) {
                return Some(Duration::ZERO);
            }
            if let Some(secs) = self.home.hero.next_auto_turn(scroll_y, viewport_h, time) {
                push(Duration::from_secs_f32(secs.max(0.05)));
            }
        }
        if !self.full_open && self.tab == Tab::Local && self.local.scanning {
            push(Duration::from_millis(60));
        }
        if self.playing() {
            // on mobile, only animate at ~24fps inside the full player (wavy seekbar) and drop to 2fps on static tabs so the GPU stays cool;
            // touches, scrolling, flings, and transitions still run at full 60fps via ui_moving
            if self.phone {
                if self.full_open && settings_prefs::animations_enabled(&self.settings) {
                    push(Duration::from_millis(42));
                } else {
                    push(Duration::from_millis(500));
                }
            } else if settings_prefs::animations_enabled(&self.settings) {
                push(Duration::from_millis(33));
            } else {
                push(Duration::from_millis(500));
            }
        }
        if self.splash.active() {
            return Some(Duration::from_millis(16));
        }
        if !self.full_open && self.wallpaper.is_animated() && settings_prefs::animations_enabled(&self.settings) {
            if let Some(delay) = self.wallpaper.next_frame_delay() {
                push(delay);
            }
        }
        if !self.full_open && ui.has_focus() {
            push(Duration::from_millis(500));
        }
        if self.jam.is_active() {
            push(Duration::from_secs(1));
        }
        if self.sleep_timer.is_running() {
            push(Duration::from_millis(500));
        }
        if matches!(self.home.feed, Feed::Failed)
            || (matches!(self.search.results, Some(Err(_))) && !self.search.query.trim().is_empty())
            || matches!(self.search.moods, Some(Err(_)))
        {
            push(Duration::from_secs(4));
        }
        if let Some((kind, shown)) = &self.toast {
            let dur = toast::shown_for(kind);
            match shown {
                Some(since) => {
                    let left = (dur + 0.05 - (time - *since)).max(0.0);
                    push(Duration::from_millis(16).min(Duration::from_secs_f32(left)));
                }
                None => return Some(Duration::ZERO),
            }
        }
        soonest
    }

    // true while something the screen needs is still on its way, like the feed or covers it asked for
    pub fn waiting(&self) -> bool {
        matches!(self.home.feed, Feed::Loading) || self.images.loading() > 0 || !self.pending_images.is_empty() || matches!(self.lyrics, LyricsState::Finding)
    }

    pub fn open_menu_for_current(&mut self) {
        if let Some(song) = self.current.clone() {
            sheet::open(self, sheet::Target::Song { song, playlist: None, queued: None }, id("fp-more"), None);
        }
    }

    pub fn fake_word_timing(&mut self) {
        lyrics::fake_word_timing(&mut self.lyrics);
    }

    pub fn feed_ready(&self) -> bool {
        matches!(self.home.feed, Feed::Ready(_))
    }

    pub fn set_hero(&mut self, index: usize, time: f32) {
        self.home.hero.go_to(index, time);
    }

    pub fn end_frame(&mut self, renderer: &mut Renderer) {
        self.images.end_frame(renderer);
        // picked up from the next frame, so a change in settings shows right away
        let q = settings_prefs::blur_quality(&self.settings);
        renderer.blur_quality = if cfg!(target_os = "android") && q == crate::gfx::BlurQuality::High {
            crate::gfx::BlurQuality::Low
        } else {
            q
        };
    }

    // what pill.rs and pane.rs ask for covers through
    pub(crate) fn covers(&mut self, scale: f32) -> Covers<'_> {
        Covers::new(&mut self.images, &self.backend, scale)
    }

    // opens an album or playlist page over the current tab, morphing smoothly out of the clicked card's rect
    pub fn open(&mut self, opened: Opened, from: Option<Rect>) {
        self.backend.collection(opened.id.clone());
        self.closing_route = None;
        self.route_from = from;
        self.route = Some(CollectionPage::new(opened));
    }

    // opens a Cadenza-curated Daily Mix immediately as a full playlist page
    pub fn open_mix(&mut self, mix: crate::pages::home::DailyMix, from: Option<Rect>) {
        let cover = (!mix.cover.is_empty()).then_some(mix.cover.clone());
        let opened = Opened {
            id: CollectionId::Playlist(format!("cadenza-mix-{}", mix.number)),
            title: mix.title.clone(),
            cover: cover.clone(),
        };
        let mut page = CollectionPage::new(opened);
        page.loaded = Some(Ok(crate::backend::Collection {
            title: mix.title,
            subtitle: format!("Made for you by Cadenza · {}", mix.artists_label),
            cover,
            songs: mix.songs,
        }));
        self.closing_route = None;
        self.route_from = from;
        self.route = Some(page);
    }

    // opens a Smart Auto-Playlist (Most Played or Recently Added) immediately as a full playlist page
    pub fn open_smart_playlist(&mut self, kind: crate::pages::library::SmartPlaylist, from: Option<Rect>) {
        let Some(snap) = self.library.snapshot().cloned() else {
            self.toast("Library is still loading.".into());
            return;
        };
        let (id_str, title, subtitle, songs) = match kind {
            crate::pages::library::SmartPlaylist::MostPlayed => {
                let list = if !snap.most_played_songs.is_empty() {
                    snap.most_played_songs
                } else {
                    snap.recap.top_songs.into_iter().map(|e| e.song).collect()
                };
                (
                    "cadenza-smart-most-played",
                    "Most Played".to_string(),
                    "Smart auto-playlist · Your highest-play tracks".to_string(),
                    list,
                )
            }
            crate::pages::library::SmartPlaylist::RecentlyAdded => {
                let list = if !snap.recently_added_songs.is_empty() {
                    snap.recently_added_songs
                } else {
                    snap.liked_songs.into_iter().take(50).collect()
                };
                (
                    "cadenza-smart-recently-added",
                    "Recently Added".to_string(),
                    "Smart auto-playlist · Your newest liked tracks".to_string(),
                    list,
                )
            }
        };
        let cover = songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
        let opened = Opened {
            id: CollectionId::Playlist(id_str.to_string()),
            title: title.clone(),
            cover: cover.clone(),
        };
        let mut page = CollectionPage::new(opened);
        page.loaded = Some(Ok(crate::backend::Collection {
            title,
            subtitle,
            cover,
            songs,
        }));
        self.closing_route = None;
        self.route_from = from;
        self.route = Some(page);
    }

    // an artist's page over whatever tab is showing, and an album page open on top of it goes away first
    pub(crate) fn open_artist(&mut self, id: String, name: String, from: Option<Rect>) {
        if id.trim().is_empty() {
            self.toast("This artist doesn't have a page on YouTube Music.".into());
            return;
        }
        self.close_route();
        self.full_open = false;
        self.backend.artist(&id);
        if !name.trim().is_empty() {
            self.backend.artist_editorial(&id, &name);
        }
        self.closing_artist = None;
        self.artist_from = from;
        self.artist = Some(ArtistView::new(id, name));
    }

    pub(crate) fn close_artist(&mut self) {
        if let Some(view) = self.artist.take() {
            self.closing_artist = Some(view);
        }
    }

    // what someone asked for on a page, a song to play, an album to open, an artist or a song's menu
    fn follow(&mut self, picks: Picks, ui: &Ui, from: Option<Rect>) {
        if let Some(song) = picks.picked {
            self.pick(song);
        }
        if let Some(opened) = picks.opened {
            self.open(opened, from);
        }
        if let Some((id, name)) = picks.artist {
            self.open_artist(id, name, from);
        }
        if let Some((browse_id, params, title)) = picks.category {
            self.open_category(browse_id, params, title);
        }
        if let Some(item) = picks.menu {
            sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer);
        }
    }

    pub fn close_route(&mut self) {
        if let Some(page) = self.route.take() {
            self.closing_route = Some(page);
        }
    }

    // the first album or playlist on the home page, for snapshots of that page
    pub fn open_first(&mut self) -> bool {
        let Feed::Ready(page) = &self.home.feed else { return false };
        let first = page.sections.iter().flat_map(|s| s.items.iter()).find_map(crate::pages::opens);
        match first {
            Some(opened) => {
                self.open(opened, None);
                true
            }
            None => false,
        }
    }

    // plays the open album or playlist from its first song, for snapshots when the home page has no songs of its own
    pub fn play_route(&mut self) -> bool {
        let songs = self.route.as_ref().map(|r| r.songs().to_vec()).unwrap_or_default();
        if songs.is_empty() {
            return false;
        }
        self.play_list(songs, 0);
        true
    }

    // a genre row's header on home opens that genre the way its tile in search does
    fn open_category(&mut self, browse_id: String, params: Option<String>, title: String) {
        self.tab = Tab::Search;
        self.close_route();
        self.close_artist();
        self.backend.category(&browse_id, params.as_deref());
        self.search.category = Some(crate::pages::search::Category { title, color: GENRE_GREY, browse_id, items: None });
    }

    pub fn route_waiting(&self) -> bool {
        self.route.as_ref().is_some_and(|r| r.loaded.is_none()) || self.artist.as_ref().is_some_and(|a| a.loaded.is_none()) || self.search.loading
    }

    // snapshots only, types a search so the results page can be looked at
    // one of the library's playlists opened on its page, for snapshots
    pub fn snapshot_open_playlist(&mut self, id: &str) {
        let title = self.library.snapshot().and_then(|s| s.playlists.iter().chain(&s.device_playlists).find(|p| p.id == id).map(|p| p.name.clone())).unwrap_or_default();
        self.open(crate::pages::Opened { id: CollectionId::Playlist(id.to_string()), title, cover: None }, None);
        self.route_progress = Some(1.0);
    }

    // the library on one of its tabs, for snapshots
    pub fn snapshot_library_filter(&mut self, filter: usize) {
        let _ = self.library.handle(LibraryAction::Filter(filter), &self.backend);
    }

    pub fn snapshot_search(&mut self, query: &str) {
        self.tab = Tab::Search;
        self.search.query = query.to_string();
        self.search.loading = true;
        self.backend.search(query, None, self.settings.hide_explicit);
    }

    // snapshots only, plays the first song the search found
    pub fn snapshot_play_result(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                cadenza_core::youtube::models::YTItem::Song(s) => Some(s.clone()),
                _ => None,
            }),
            _ => None,
        };
        found.map(|song| self.pick(song)).is_some()
    }

    // snapshots only, opens the first artist the search found
    pub fn snapshot_open_artist(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                cadenza_core::youtube::models::YTItem::Artist(a) => Some((a.id.clone(), a.title.clone())),
                _ => None,
            }),
            _ => None,
        };
        match found {
            Some((id, name)) => {
                self.open_artist(id, name, None);
                self.route_progress = Some(1.0);
                true
            }
            None => false,
        }
    }

    pub fn frame(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, time: f32) {
        let m = Metrics::new(scene.width(), scene.height(), self.mac, self.phone, self.insets);
        // run the 16-band spectrum analyzer while Audio Lab is open, Full-Screen Player visualizer is visible, or Home Cadenza logo visualizer is playing
        let meter_for_lab = self.settings_ui.open && self.settings_ui.category == settings_prefs::Category::AudioLab;
        let meter_for_fp = self.full_open
            && !self.hidden
            && !self.restricted
            && !self.video_mode
            && settings_prefs::visualizer_enabled(&self.settings);
        let meter_for_home = !self.phone
            && !self.full_open
            && !self.hidden
            && !self.restricted
            && self.tab == Tab::Home
            && self.route.is_none()
            && self.playing();
        self.player.set_meter_active(meter_for_lab || meter_for_fp || meter_for_home);
        self.tick_playback(time);
        self.tick_clock(time);
        self.connect_publish_if_due(time);
        if self.mini_player {
            mini_player::clicks(self, ui);
            scene.background = BG;
            mini_player::draw(self, ui, scene, text, m.width, m.height, time);
            toast::draw(self, ui, scene, text, Rect::new(0.0, 0.0, m.width, m.height), 12.0, time);
            return;
        }
        self.handle_clicks(ui);
        if let Some(action) = alert::clicked(self, ui) {
            self.alert_action(action);
        }
        let rail_on = self.sidebar_open && m.rail_allowed;
        // smooth carpet roll-down timing; ui.flag retargets from its current height when spammed
        let rail = ui.flag(id("rail"), rail_on, if rail_on { 0.36 } else { 0.28 });
        let pane = ui.flag(id("pane"), self.pane.is_some(), if self.pane.is_some() { 0.52 } else { 0.42 });
        if let Some(tab) = self.pane {
            self.shown_pane = tab;
        }
        // the page moves in closer to the edge with the rail away, which is the push people see when it opens
        let content_x = CONTENT_X_RAIL_HIDDEN + (CONTENT_X - CONTENT_X_RAIL_HIDDEN) * rail;
        let pane_space = if m.pane_beside { m.pane_w * pane } else { 0.0 };
        let main = Rect::new(0.0, 0.0, m.width - pane_space, m.height);
        let full = ui.flag(id("full-player"), self.full_open, if self.full_open { player::OPEN_SECS } else { player::CLOSE_SECS });
        let full = self.full_progress.unwrap_or(full);

        scene.background = BG;
        let reveal = self.splash.reveal_progress(time);
        let splash_zoom = self.splash.active() && reveal > 0.001 && reveal < 0.999;
        if splash_zoom {
            let s = 0.965 + 0.035 * reveal;
            scene.push_transform(s, (m.width * 0.5, m.height * 0.5), (0.0, 0.0));
        }
        if !self.onboarding.covers_app() {
            // once the player covers everything, nothing under it is drawn unless Liquid Glass lets the home page refract through;
            // when full_open is true, disable hit/scroll recording on phone_page so Home can NEVER be scrolled or tapped behind the player!
            if m.phone {
                // skip rendering the page behind the full player once it covers the screen to avoid 2x GPU fill & blur heat
                if full < 0.999 || phone_player::pulled(ui) > 0.0 {
                    let block_bg = (self.full_open && full > 0.05) || self.sheet.is_open();
                    if block_bg {
                        ui.set_hits_enabled(false);
                    }
                    self.phone_page(ui, scene, text, main, &m, time);
                    if block_bg {
                        ui.set_hits_enabled(true);
                    }
                }
            } else if full < 0.999 {
                let wp_op = settings_prefs::pref_f32(&self.settings, &["appearance", "wallpaperOpacity"], 0.42).clamp(0.05, 1.0);
                let wp_blur = settings_prefs::pref_f32(&self.settings, &["appearance", "wallpaperBlur"], 0.0).clamp(0.0, 40.0);
                self.wallpaper.draw(scene, Rect::new(0.0, 0.0, m.width, m.height), time, wp_op, wp_blur);
                scene.push_clip(main, 0.0);
                self.page(ui, scene, text, main, content_x, &m, time);
                scene.pop_clip();
                if rail > 0.001 {
                    sidebar::sidebar(self, ui, scene, text, &m, rail);
                }
                if m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, pane);
                }
                now_playing_bar::draw(self, ui, scene, text, main, &m);
                if let Some(r) = ui.rect(id("pill-body")) {
                    self.pill_rect = Some(r);
                }
                sidebar::corner_nav(self, ui, scene, text, &m);
                if !m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, pane);
                }
            }
            if full > 0.001 {
                let block_player = m.phone && self.sheet.is_open();
                if block_player {
                    ui.set_hits_enabled(false);
                }
                let from = self.pill_rect.unwrap_or(Rect::new(main.right() - 480.0, main.bottom() - 66.0, 460.0, 46.0));
                player::draw(self, ui, scene, text, m.width, m.height, full, from, time);
                if block_player {
                    ui.set_hits_enabled(true);
                }
            }
            sheet::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            playlist_form::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            lyrics_menu::draw(self, ui, scene, text, m.width, m.height);
            speed_menu::draw(self, ui, scene, text, m.width, m.height);
            remote::draw(self, ui, scene, text);
            if !m.phone {
                profiles::draw_popout(self, ui, scene, text, m.width, m.height);
                settings::draw(self, ui, scene, text, m.width, m.height);
                share_lyrics::draw(self, ui, scene, text, m.width, m.height, time);
            }
        }
        onboarding::draw(self, ui, scene, text, m.width, m.height, time);
        if splash_zoom {
            scene.pop_transform();
        }
        splash::draw(self, ui, scene, text, m.width, m.height, time);
        alert::draw(self, ui, scene, text, m.width, m.height);
        // on a phone the toast floats over the mini player, or under the status bar while the player covers everything
        let toast_at = match (m.phone, self.full_open) {
            (true, true) => m.safe_top + 120.0,
            (true, false) => phone::foot_top(self, &m) + 12.0,
            (false, _) => main.bottom(),
        };
        toast::draw(self, ui, scene, text, main, toast_at, time);
        profiles::draw_gate(self, ui, scene, text, m.width, m.height);
        window_controls::draw(self, ui, scene, text, m.width);
        self.push_player_mirror(false);
        self.tick_jam(time);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    // the iphone's page with settings over it when they're open, and the mini player and tabs floating over both
    fn phone_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, m: &Metrics, time: f32) {
        ui.set_floating_foot(Some(phone::foot_top(self, m)));
        if !self.settings_ui.phone_covers {
            scene.push_clip(main, 0.0);
            if self.settings_ui.open {
                ui.set_hits_enabled(false);
                self.page(ui, scene, text, main, phone::GUTTER, m, time);
                ui.set_hits_enabled(true);
            } else {
                self.page(ui, scene, text, main, phone::GUTTER, m, time);
            }
            scene.pop_clip();
        }
        settings::draw(self, ui, scene, text, m.width, m.height);
        ui.set_floating_foot(None);
        phone::draw(self, ui, scene, text, m);
    }

    // keyboard shortcuts, true when one was used
    pub fn shortcut(&mut self, key: &str, cmd: bool, alt: bool) -> bool {
        // nothing behind the who's listening screen answers the keyboard until someone's picked
        if self.profiles.gate {
            return false;
        }
        let modals_clear = !self.settings_ui.open && !self.playlist_form.is_open() && !self.onboarding.open && !self.share_lyrics.open;
        let fp_keys = self.full_open && modals_clear;
        match (key, cmd, alt) {
            // hardware media keys & escape always work
            ("media_play_pause", false, false) => self.toggle_play(),
            ("media_play", false, false) => self.resume_or_retry(),
            ("media_pause", false, false) => self.pause_playback(),
            ("media_stop", false, false) => self.stop_playback(),
            ("media_next", false, false) => self.next(),
            ("media_prev", false, false) => self.previous(),
            ("escape", false, false) => return self.step_back(),

            // Spacebar works anywhere (both minimized and inside Full Player) to play/pause
            (" ", false, false) if modals_clear => self.toggle_play(),

            // All other player keyboard shortcuts work ONLY inside the Full Music Player (not when minimized)
            ("k", false, false) if fp_keys => self.toggle_play(),
            ("left" | "j", false, false) if fp_keys => {
                let target = (self.position() - 5.0).max(0.0);
                self.seek(target);
            }
            ("right" | "l", false, false) if fp_keys => {
                let dur = self.duration();
                let target = if dur > 0.0 { (self.position() + 5.0).min(dur) } else { self.position() + 5.0 };
                self.seek(target);
            }
            ("n", false, false) | ("right", true, false) if fp_keys => self.next(),
            ("p", false, false) | ("left", true, false) if fp_keys => self.previous(),
            ("up", false, false) if fp_keys => {
                let v = (self.player.volume() + 0.05).clamp(0.0, 1.0);
                self.player.set_volume(v);
                self.save_volume();
            }
            ("down", false, false) if fp_keys => {
                let v = (self.player.volume() - 0.05).clamp(0.0, 1.0);
                self.player.set_volume(v);
                self.save_volume();
            }
            ("m", false, false) if fp_keys => {
                let cur = self.player.volume();
                if cur > 0.005 {
                    self.player.set_volume(0.0);
                } else {
                    self.player.set_volume(0.7);
                }
                self.save_volume();
            }
            ("f", false, false) if fp_keys => self.window_request = Some(WindowRequest::ToggleFullscreen),
            ("q", false, false) if fp_keys => self.queue_open = !self.queue_open,
            ("s", false, false) if fp_keys => self.set_shuffle(!self.shuffle),
            ("r", false, false) if fp_keys => self.toggle_repeat(),
            ("v", false, false) if fp_keys => self.toggle_video_mode(),
            ("c", false, false) if fp_keys && self.video_mode => self.toggle_video_captions(),
            _ => return false,
        }
        true
    }

    // escape, the mouse's back button and a two finger swipe right step back one layer at a time through settings, a menu, the remote, the queue, the player, then an open page
    fn step_back(&mut self) -> bool {
        if self.onboarding.open {
            if self.onboarding.phone_modal != onboarding::PhoneModal::Closed {
                if self.onboarding.phone_modal == onboarding::PhoneModal::Connect {
                    self.backend.link_close_pairing();
                }
                self.onboarding.phone_modal = onboarding::PhoneModal::Closed;
            } else {
                match self.onboarding.step {
                    onboarding::Step::Ready => self.onboarding.go(onboarding::Step::Profile, self.clock_at),
                    onboarding::Step::Profile => self.onboarding.go(onboarding::Step::Artists, self.clock_at),
                    onboarding::Step::Tuning => self.onboarding.go(onboarding::Step::Artists, self.clock_at),
                    onboarding::Step::Artists => self.onboarding.go(onboarding::Step::Genres, self.clock_at),
                    onboarding::Step::Genres => self.onboarding.go(onboarding::Step::Preferences, self.clock_at),
                    _ => self.onboarding.open = false,
                }
            }
        } else if self.share_lyrics.open {
            self.share_lyrics.close();
        } else if self.profiles.popout_open {
            self.profiles.popout_open = false;
        } else if self.settings_ui.open && self.settings_ui.audio_lab_sub.is_some() {
            self.settings_ui.audio_lab_sub = None;
        } else if self.settings_ui.open && self.phone && self.settings_ui.phone_page {
            self.settings_ui.phone_page = false;
        } else if self.settings_ui.open {
            self.settings_ui.close(&self.backend);
        } else if self.playlist_form.is_open() {
            self.playlist_form.close();
        } else if self.sheet.step_back() {
        } else if self.video_popover != VideoPopover::None {
            self.video_popover = VideoPopover::None;
        } else if self.full_open && self.phone && (self.lyrics_open || self.queue_open) {
            self.lyrics_open = false;
            self.queue_open = false;
        } else if self.lyrics_menu.is_some() {
            self.lyrics_menu = None;
        } else if self.speed_menu.is_some() {
            self.speed_menu = None;
        } else if self.queue_open {
            self.queue_open = false;
        } else if self.full_open && self.lyrics_open && self.phone {
            self.lyrics_open = false;
        } else if self.fullscreen {
            self.window_request = Some(WindowRequest::ExitFullscreen);
        } else if self.full_open {
            self.full_open = false;
            if self.video_mode {
                self.pane = Some(PaneTab::Lyrics);
            }
        } else if self.route.is_some() {
            self.close_route();
        } else if self.artist.is_some() {
            self.close_artist();
        } else if self.search.category.is_some() && self.tab == Tab::Search {
            self.search.category = None;
        } else if self.tab == Tab::Local && self.local.step_back() {
        } else if self.library.picker_open() {
            self.library.close_picker();
        } else {
            return false;
        }
        true
    }

    fn handle_clicks(&mut self, ui: &mut Ui) {
        if ui.went_back() {
            self.step_back();
        }
        if ui.clicked(id("nav-home")) || ui.clicked(id("corner-logo")) {
            self.tab = Tab::Home;
            self.close_route();
            self.close_artist();
        }
        if ui.clicked(id("nav-library")) {
            self.tab = Tab::Library;
            self.close_route();
            self.close_artist();
        }
        if ui.clicked(id("nav-stats")) {
            self.tab = Tab::Stats;
            self.close_route();
            self.close_artist();
        }
        if ui.clicked(id("nav-local")) {
            self.tab = Tab::Local;
            self.close_route();
            self.close_artist();
            self.backend.local_tracks();
        }
        let library_shortcut = if ui.clicked(id("rail-liked")) {
            Some((1, false))
        } else if ui.clicked(id("rail-new")) {
            Some((0, true))
        } else {
            None
        };
        if let Some((filter, focus_name)) = library_shortcut {
            self.tab = Tab::Library;
            self.close_route();
            self.close_artist();
            self.library.close_picker();
            let _ = self.library.handle(LibraryAction::Filter(filter), &self.backend);
            if focus_name {
                ui.focus(id("lib-new-name"));
            }
        }
        if ui.clicked(id("nav-search")) {
            self.tab = Tab::Search;
            self.focus_search = true;
            self.close_route();
            self.close_artist();
        }
        if let Some(mix) = self
            .home
            .daily_mixes()
            .into_iter()
            .enumerate()
            .find(|(i, _)| ui.clicked(id_at("td-pick", *i)))
            .map(|(_, m)| m)
        {
            if !mix.songs.is_empty() {
                self.open_mix(mix, ui.clicked_rect());
            }
        }
        // the song chip opens the full player, and with nothing playing it just starts playback
        if ui.clicked(id("pill-chip")) {
            if self.current.is_some() {
                self.full_open = true;
            } else {
                self.toggle_play();
            }
        }
        if ui.clicked(id("fp-close")) {
            self.full_open = false;
            self.queue_open = false;
            self.video_popover = VideoPopover::None;
            self.speed_menu = None;
            self.sheet.close();
            if self.video_mode {
                self.pane = Some(PaneTab::Lyrics);
            }
        }
        if ui.clicked(id("pane-video-close")) {
            self.toggle_video_mode();
        } else if ui.clicked(id("pane-video-expand")) && self.current.is_some() {
            self.full_open = true;
        }
        if ui.clicked(id("fp-fullscreen")) {
            self.window_request = Some(WindowRequest::ToggleFullscreen);
        }
        if ui.clicked(id("fp-viz-toggle")) {
            let next = !settings_prefs::visualizer_enabled(&self.settings);
            settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "visualizer"], serde_json::json!(next));
            self.backend.update_settings(self.settings.clone());
            self.toast(if next { "Audio visualizer enabled.".into() } else { "Audio visualizer hidden.".into() });
        }
        if ui.clicked(id("fp-audio-lab")) {
            self.open_settings(Some("audiolab"), None);
        }
        if ui.clicked(id("fp-codec-badge")) {
            let stats = self.player.stats();
            let decoded = stats.as_ref().map(|s| &s.decoded);
            let codec = decoded
                .and_then(|d| d.codec.clone())
                .or_else(|| self.stream_meta.as_ref().map(|m| m.codec.clone()))
                .unwrap_or_else(|| "Audio".into())
                .to_uppercase();
            let sr = decoded.and_then(|d| d.sample_rate).map(|r| format!("{:.1} kHz", r as f64 / 1000.0));
            let bd = decoded.and_then(|d| d.bit_depth).map(|b| format!("{b}-bit"));
            let mut parts = vec![codec];
            if let Some(b) = bd { parts.push(b); }
            if let Some(r) = sr { parts.push(r); }
            self.toast(format!("Signal chain: {}", parts.join(" · ")));
            self.open_settings(Some("audiolab"), None);
        }
        if ui.clicked(id("fp-mini-player")) {
            self.mini_player = !self.mini_player;
            self.window_request = Some(WindowRequest::MiniPlayer(self.mini_player));
        }
        if ui.clicked(id("fp-zen-lyrics")) {
            self.zen_lyrics = !self.zen_lyrics;
            if self.zen_lyrics {
                self.queue_open = false;
            }
        }
        if ui.clicked(id("fp-video-toggle")) {
            self.video_popover = VideoPopover::None;
            self.toggle_video_mode();
        }
        if ui.clicked(id("fp-video-cc")) {
            self.video_popover = if self.video_popover == VideoPopover::Captions { VideoPopover::None } else { VideoPopover::Captions };
        }
        if ui.clicked(id("fp-video-qual")) {
            self.video_popover = if self.video_popover == VideoPopover::Quality { VideoPopover::None } else { VideoPopover::Quality };
        }
        if self.video_popover != VideoPopover::None {
            if ui.clicked(id("fp-vpop-scrim")) {
                self.video_popover = VideoPopover::None;
            }
            if self.video_popover == VideoPopover::Quality {
                let heights = self.available_video_qualities();
                if let Some(&h) = heights.iter().enumerate().find(|(i, _)| ui.clicked(id_at("fp-vqual-opt", *i))).map(|(_, h)| h) {
                    self.video_popover = VideoPopover::None;
                    self.select_video_quality(h);
                }
            } else if self.video_popover == VideoPopover::Captions {
                if ui.clicked(id("fp-vcap-toggle")) {
                    self.toggle_video_captions();
                }
                if ui.clicked(id("fp-vcap-adlibs")) {
                    let cur = settings_prefs::caption_prefs(&self.settings).adlibs;
                    settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "captions", "adlibs"], serde_json::json!(!cur));
                    self.backend.update_settings(self.settings.clone());
                }
                for (pid, pos) in [("fp-vcap-pos-top", "top"), ("fp-vcap-pos-mid", "center"), ("fp-vcap-pos-bot", "bottom")] {
                    if ui.clicked(id(pid)) {
                        settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "captions", "position"], serde_json::json!(pos));
                        self.backend.update_settings(self.settings.clone());
                    }
                }
                for (i, &(sz, _)) in settings_prefs::CAPTION_SIZES.iter().enumerate() {
                    if ui.clicked(id_at("fp-vcap-sz", i)) {
                        settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "captions", "sizeScale"], serde_json::json!(sz));
                        self.backend.update_settings(self.settings.clone());
                    }
                }
                for (i, &(hex, _)) in settings_prefs::CAPTION_COLORS.iter().enumerate() {
                    if ui.clicked(id_at("fp-vcap-col", i)) {
                        settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "captions", "colorHex"], serde_json::json!(hex));
                        self.backend.update_settings(self.settings.clone());
                    }
                }
                for (bid, bg) in [("fp-vcap-bg-pill", "pill"), ("fp-vcap-bg-glass", "glass"), ("fp-vcap-bg-none", "none")] {
                    if ui.clicked(id(bid)) {
                        settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "captions", "backdrop"], serde_json::json!(bg));
                        self.backend.update_settings(self.settings.clone());
                    }
                }
            }
        }
        if ui.clicked(id("fp-like")) || ui.clicked(id("pill-like")) {
            if let Some(song) = self.current.clone() {
                self.backend.toggle_like(song);
            }
        }
        if ui.clicked(id("fp-play")) {
            self.toggle_play();
        }
        if ui.clicked(id("fp-prev")) {
            self.previous();
        }
        if ui.clicked(id("fp-next")) {
            self.next();
        }
        if ui.clicked(id("fp-shuffle")) {
            self.set_shuffle(!self.shuffle);
            self.push_player_mirror(true);
        }
        if ui.clicked(id("fp-repeat")) {
            self.toggle_repeat();
        }
        let player_pulling = self.phone && phone_player::pulled(ui) > 0.5;
        let seek_touch = !player_pulling
            && ui.input.touching
            && ui.input.raw_scroll_y().abs() < 1.5
            && ui.rect(id("fp-seek")).is_some_and(|r| ui.input.pointer.is_some_and(|(x, y)| r.outset(8.0).contains(x, y)));
        if ui.dragging(id("fp-seek")) || seek_touch {
            if let (Some(r), Some((x, _))) = (ui.rect(id("fp-seek")), ui.input.pointer) {
                let at = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                self.fp_seek_scrub = Some(at * self.duration());
            }
        } else if let Some(target) = self.fp_seek_scrub.take() {
            if !player_pulling {
                self.seek(target);
            }
        } else if !player_pulling && ui.clicked(id("fp-seek")) {
            if let (Some(r), Some((x, _))) = (ui.rect(id("fp-seek")), ui.input.pointer) {
                let at = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                self.seek(at * self.duration());
            }
        }
        if ui.clicked(id("fp-queue")) {
            self.queue_open = !self.queue_open;
        }
        sheet::clicks(self, ui);
        lyrics_menu::clicks(self, ui);
        speed_menu::clicks(self, ui);
        window_controls::clicks(self, ui);
        if self.phone {
            phone::clicks(self, ui);
            phone_player::clicks(self, ui);
        }
        if ui.clicked(id("fpq-shuffle")) {
            self.set_shuffle(!self.shuffle);
        }
        if ui.clicked(id("fpq-repeat")) {
            self.toggle_repeat();
        }
        if let Some(i) = (0..self.queue.len()).find(|i| ui.clicked(id_at("fpq-row", *i))) {
            self.play_queued(i);
        }
        if ui.clicked(id("corner-toggle")) {
            self.sidebar_open = !self.sidebar_open;
        }
        if ui.clicked(id("rail-discord")) {
            let url = "https://discord.gg/dWdNNYcFbX";
            #[cfg(target_os = "windows")]
            let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
            #[cfg(target_os = "macos")]
            let _ = std::process::Command::new("open").arg(url).spawn();
            #[cfg(target_os = "linux")]
            let _ = std::process::Command::new("xdg-open").arg(url).spawn();
        }
        if ui.clicked(id("rail-settings")) {
            self.open_settings(None, None);
        }
        if ui.clicked(id("rail-profile")) {
            self.profiles.popout_open = !self.profiles.popout_open;
        }
        if ui.clicked(id("pill-play")) {
            self.toggle_play();
        }
        if ui.clicked(id("pill-prev")) {
            self.previous();
        }
        if ui.clicked(id("pill-next")) {
            self.next();
        }
        // the progress line along the pill's foot, a click there jumps to that point in the song
        if ui.clicked(id("pill-seek")) {
            if let (Some(r), Some((x, _))) = (ui.rect(id("pill-seek")), ui.input.pointer) {
                let at = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                self.seek(at * self.duration());
            }
        }
        if let Some(i) = (0..self.queue.len()).find(|i| ui.clicked(id_at("queue-row", *i))) {
            self.play_queued(i);
        }
        if ui.clicked(id("pill-mini")) {
            self.mini_player = !self.mini_player;
            self.window_request = Some(WindowRequest::MiniPlayer(self.mini_player));
        }
        if ui.clicked(id("pill-shuffle")) {
            self.set_shuffle(!self.shuffle);
        }
        if ui.clicked(id("pill-repeat")) {
            self.toggle_repeat();
        }
        if ui.clicked(id("pill-queue")) {
            self.toggle_pane(PaneTab::Queue);
        }
        if ui.clicked(id("pill-lyrics")) {
            self.toggle_pane(PaneTab::Lyrics);
        }
        if ui.clicked(id("pane-tab-queue")) {
            self.pane = Some(PaneTab::Queue);
        }
        if ui.clicked(id("pane-tab-lyrics")) {
            self.pane = Some(PaneTab::Lyrics);
        }
        if ui.clicked(id("pane-close")) || ui.clicked(id("pane-scrim")) {
            self.pane = None;
        }
        if ui.clicked(id("home-retry")) {
            self.home.set_feed(Feed::Loading);
            self.backend.home();
        }
    }

    fn toggle_pane(&mut self, tab: PaneTab) {
        self.pane = if self.pane == Some(tab) { None } else { Some(tab) };
    }

    // switches between audio-only (default) and synced music video on demand for the current track
    pub(crate) fn toggle_video_mode(&mut self) {
        if self.video_mode {
            self.video_mode = false;
            self.video_loading = false;
            self.video_offset_secs = 0.0;
            self.video_ready_at = None;
            return;
        }
        let Some(song) = self.current.clone() else { return };
        if song.source.as_deref() == Some("local") {
            self.toast("Music videos aren't available for local files.".into());
            return;
        }
        self.video_mode = true;
        self.video_loading = true;
        self.video_offset_secs = 0.0;
        self.video_ready_at = None;
        self.backend.video_stream(song, self.video_quality);
    }

    // selects a specific video resolution (e.g. 1080, 720, 480, 360) and saves it so future launches remember it
    pub(crate) fn select_video_quality(&mut self, height: u32) {
        self.video_quality = height;
        settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "videoQuality"], serde_json::json!(height));
        self.backend.update_settings(self.settings.clone());
        if self.video_actual_height == height {
            return;
        }
        if self.video_mode {
            if let Some(song) = self.current.clone() {
                self.video_loading = true;
                self.backend.video_stream(song, self.video_quality);
            }
        }
        self.toast(format!("Switching video to {}p...", height));
    }

    pub(crate) fn available_video_qualities(&self) -> Vec<u32> {
        if self.video_qualities.is_empty() {
            let cur = if self.video_actual_height > 0 { self.video_actual_height } else { self.video_quality };
            vec![cur]
        } else {
            self.video_qualities.clone()
        }
    }

    // toggles synced lyric captions in music video mode and saves the preference
    pub(crate) fn toggle_video_captions(&mut self) {
        self.video_captions = !self.video_captions;
        settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "videoCaptions"], serde_json::json!(self.video_captions));
        self.backend.update_settings(self.settings.clone());
    }

    pub(crate) fn video_aspect(&self) -> f32 {
        self.yt_video.as_ref().map_or(16.0 / 9.0, |v| v.aspect())
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        // close on back click before reading the route or artist flags so the closing transition starts on this frame
        if self.route.is_some() && ui.clicked(id("collection-back")) {
            self.close_route();
        } else if self.closing_route.is_none() && self.route.is_none() && self.artist.is_some() && ui.clicked(id("artist-back")) {
            self.close_artist();
        }
        let page_state = (self.route.is_some(), self.artist.is_some(), self.search.category.is_some());

        let anim = settings_prefs::animations_enabled(&self.settings);
        let dur = if !anim {
            0.0
        } else if self.route.is_some() {
            0.54
        } else {
            0.40
        };
        let route_open = self.route_progress.unwrap_or_else(|| ui.flag(id("route-open"), self.route.is_some(), dur));
        if route_open <= 0.001 {
            self.closing_route = None;
        }
        let has_route_layer = route_open > 0.001 && (self.route.is_some() || self.closing_route.is_some());

        // draw the underlying tab whenever no collection page covers it (or while the card morph is mid-flight)
        if !has_route_layer || route_open < 0.999 {
            let under_moving = has_route_layer && route_open < 0.999;
            if under_moving {
                let s = 1.0 - 0.024 * route_open;
                scene.push_transform(s, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 0.0));
            }
            // smooth fade + micro-lift transition whenever switching sidebar tabs (Home / Library / Local / Search)
            if self.tab != self.last_tab {
                self.last_tab = self.tab;
                self.tab_changed_at = time;
            }
            let tab_dur = if anim { 0.26 } else { 0.0 };
            let tab_t = if tab_dur <= 0.0 { 1.0 } else { ((time - self.tab_changed_at) / tab_dur).clamp(0.0, 1.0) };
            let tab_e = crate::ui::Curve::Ease.at(tab_t);
            let tab_moving = tab_t < 0.999;
            if tab_moving {
                ui.keep_moving();
                let s = 0.988 + 0.012 * tab_e;
                scene.push_opacity(tab_e);
                scene.push_transform(s, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 14.0 * (1.0 - tab_e)));
            }
            self.base_page(ui, scene, text, main, content_x, m, time);
            if tab_moving {
                scene.pop_transform();
                scene.pop_opacity();
            }
            if under_moving {
                scene.pop_transform();
                scene.fill(main, 0.0, Color::BLACK.with_alpha(0.55 * route_open));
            }
        }

        if has_route_layer {
            let moving = route_open < 0.995;
            if moving {
                let page_alpha = ((route_open - 0.12) / 0.88).clamp(0.0, 1.0);
                let dy = (1.0 - route_open) * 18.0;
                scene.push_opacity(page_alpha);
                scene.push_transform(1.0, (0.0, 0.0), (0.0, dy));
            }
            self.collection_page(ui, scene, text, main, content_x, m, moving);
            if moving {
                scene.pop_transform();
                scene.pop_opacity();
                // Hero cover flight: glide the playlist/mix cover smoothly from the clicked card into the collection header!
                let active_page = self.route.as_ref().or(self.closing_route.as_ref());
                if let Some(p) = active_page {
                    let mobile = m.phone || main.w < 560.0;
                    let cover_sz = if mobile { 152.0 } else { 188.0 };
                    let raw_from = self.route_from.unwrap_or(Rect::new(
                        main.x + main.w * 0.5 - 88.0,
                        main.y + main.h * 0.5 - 88.0,
                        176.0,
                        176.0,
                    ));
                    // Square cover portion of the clicked card
                    let from_side = raw_from.w.min(raw_from.h).max(44.0);
                    let from_rect = Rect::new(raw_from.x, raw_from.y, from_side, from_side);
                    let col_top = m.corner_top + 4.0;
                    let left_pad = if mobile { 16.0 } else { CONTENT_X };
                    let top_pad = if mobile { col_top.max(38.0) + 6.0 } else { col_top.max(44.0) + 12.0 };
                    // Exact resting rect of collection-hero-art (below top_pad + 34px Back button + 18px gap)
                    let exact_to = Rect::new(
                        main.x + left_pad,
                        main.y + top_pad + 34.0 + 18.0,
                        cover_sz,
                        cover_sz,
                    );
                    let to_rect = ui.rect(id("collection-hero-art")).unwrap_or(exact_to);
                    let lerp = |a: f32, b: f32| a + (b - a) * route_open;
                    let cur = Rect::new(
                        lerp(from_rect.x, to_rect.x),
                        lerp(from_rect.y, to_rect.y),
                        lerp(from_rect.w, to_rect.w),
                        lerp(from_rect.h, to_rect.h),
                    );
                    let cur_sz = cur.w.max(cur.h);
                    let title = p.title().to_string();
                    let cover_url = p.cover().map(str::to_string);
                    let scale = scene.scale();
                    let tex = cover_url.as_deref().and_then(|u| self.images.get(&self.backend, u, cur_sz, cur_sz, scale));
                    let rad = 16.0;
                    let flying_el = if let Some(mix_num) = crate::pages::home::daily_mix_number(&title) {
                        crate::pages::home::daily_mix_cover(mix_num, tex, cur_sz, rad, 0.0)
                    } else {
                        div()
                            .size(cur_sz, cur_sz)
                            .radius(rad)
                            .bg(SURFACE)
                            .stroke(1.0, Color::WHITE.with_alpha(0.14))
                            .shadow(14.0, 36.0, Color::BLACK.with_alpha(0.45))
                            .clip()
                            .child_opt(tex.map(|img| image(img).size(cur_sz, cur_sz)))
                    };
                    ui.render(scene, text, flying_el, cur);
                }
            }
        }

        // subtle ambient floating particles across the workspace when enabled in Customisation
        let p_style = settings_prefs::particle_style(&self.settings);
        if anim && p_style != "off" && !self.hidden && !self.restricted && !self.full_open {
            draw_ambient_particles(scene, main, time, p_style);
            ui.keep_moving();
        }

        // keep redrawing if drawing a page opened or closed a layer after its flag was read
        if (self.route.is_some(), self.artist.is_some(), self.search.category.is_some()) != page_state {
            ui.keep_moving();
        }
    }

    // the tab, or an artist's page grown over it from the card that opened it
    #[allow(clippy::too_many_arguments)]
    fn base_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        let anim = settings_prefs::animations_enabled(&self.settings);
        let dur = if !anim { 0.0 } else if self.artist.is_some() { 0.54 } else { 0.40 };
        let open = self.route_progress.filter(|_| self.artist.is_some()).unwrap_or_else(|| ui.flag(id("artist-open"), self.artist.is_some(), dur));
        if open <= 0.001 {
            self.closing_artist = None;
        }
        let layer = open > 0.001 && (self.artist.is_some() || self.closing_artist.is_some());
        if !layer || open < 0.999 {
            let moving = layer;
            if moving {
                scene.push_transform(1.0 - 0.024 * open, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 0.0));
            }
            self.tab_page(ui, scene, text, main, content_x, m, time);
            if moving {
                scene.pop_transform();
                scene.fill(main, 0.0, Color::BLACK.with_alpha(0.55 * open));
            }
        }
        if !layer {
            return;
        }
        let moving = open < 0.999;
        if moving {
            let fallback = Rect::new(main.x + main.w * 0.5 - 90.0, main.y + main.h * 0.5 - 90.0, 180.0, 180.0);
            let from = self.artist_from.unwrap_or(fallback);
            let lerp = |a: f32, b: f32| a + (b - a) * open;
            let rect = Rect::new(lerp(from.x, main.x), lerp(from.y, main.y), lerp(from.w, main.w), lerp(from.h, main.h));
            let radius = from.w.min(from.h) * 0.5 * (1.0 - open) + 28.0 * (std::f32::consts::PI * open).sin();
            let scale = (rect.w / main.w.max(1.0)).max(rect.h / main.h.max(1.0));
            let offset = (rect.x + (rect.w - main.w * scale) * 0.5, rect.y + (rect.h - main.h * scale) * 0.5);
            scene.push_clip(rect, radius);
            scene.push_transform(scale, (0.0, 0.0), offset);
            scene.push_opacity((open * 2.8).min(1.0));
        }
        self.artist_page(ui, scene, text, main, content_x, m);
        if moving {
            scene.pop_opacity();
            scene.pop_transform();
            scene.pop_clip();
        }
    }

    fn artist_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let closing = self.artist.is_none();
        let Some(view) = (if closing { self.closing_artist.take() } else { self.artist.take() }) else { return };
        scene.fill(main, 0.0, Color::BLACK);
        let live = self.artist_canvas_image;
        self.artist_banner_visible = ui.scroll_offset(id("artist")) < ArtistView::hero_height(main.h);
        let fade_id = sub(id("artist-canvas-fade"), id(&view.id));
        let fade = ui.flag(fade_id, live.is_some(), if settings_prefs::animations_enabled(&self.settings) { 0.6 } else { 0.0 });
        let following = settings_prefs::is_following_artist(&self.settings, &view.name);
        let saved_playlists: HashSet<String> = self
            .library
            .snapshot()
            .map(|s| s.playlists.iter().map(|p| p.name.trim().to_lowercase()).collect())
            .unwrap_or_default();
        let clicked_rect = ui.clicked_rect();
        let (action, picks) = {
            let mut covers = Covers::new(&mut self.images, &self.backend, scale);
            let frame = Frame { content_x, gutter: m.gutter, width: main.w };
            let (el, action) = view.view(ui, &mut covers, &frame, main, m.corner_top + 4.0, live, fade, following, &saved_playlists);
            ui.render(scene, text, el, main);
            (action, covers.take())
        };
        let songs = view.songs();
        let reload = view.id.clone();
        if closing {
            self.closing_artist = Some(view);
            return;
        }
        self.artist = Some(view);
        match action {
            ArtistAction::None => {}
            ArtistAction::Back => self.close_artist(),
            ArtistAction::Retry => {
                if let Some(a) = self.artist.as_mut() {
                    a.loaded = None;
                }
                self.backend.artist(&reload);
            }
            ArtistAction::Play(list, shuffle) => {
                if list.is_empty() {
                    self.toast("There aren't any songs to play here yet.".into());
                } else {
                    self.play_list(list, 0);
                    if shuffle {
                        self.set_shuffle(true);
                    }
                }
            }
            ArtistAction::Radio => match songs.first().cloned() {
                Some(first) => self.pick(first),
                None => self.toast("There aren't any songs to start a radio from yet.".into()),
            },
            ArtistAction::ToggleFollow => {
                if let Some(a) = self.artist.as_ref() {
                    let artist_name = a.name.clone();
                    let now_following = settings_prefs::toggle_follow_artist(&mut self.settings, &artist_name);
                    self.backend.update_settings(self.settings.clone());
                    self.backend.recommend(self.settings.hide_explicit);
                    self.toast(if now_following {
                        format!("Following {artist_name}")
                    } else {
                        format!("Unfollowed {artist_name}")
                    });
                }
            }
            ArtistAction::Open(item) => {
                if let Some(opened) = crate::pages::opens(&item) {
                    self.open(opened, clicked_rect);
                }
            }
            ArtistAction::SaveAlbum { browse_id, title } => {
                self.backend.save_album_to_playlists(browse_id, title);
            }
        }
        self.follow(picks, ui, clicked_rect);
    }

    // a search made it to a result, so the words are worth keeping in the history
    fn remember_search(&mut self) {
        let q = self.search.query.trim().to_string();
        if q.is_empty() || cadenza_core::youtube::search::parse_youtube_url(&q).is_some() {
            return;
        }
        self.settings.recent_searches.retain(|s| !s.eq_ignore_ascii_case(&q));
        self.settings.recent_searches.insert(0, q);
        self.settings.recent_searches.truncate(20);
        self.backend.update_settings(self.settings.clone());
    }

    #[allow(clippy::too_many_arguments)]
    fn tab_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        let scale = scene.scale();
        let clicked_rect = ui.clicked_rect().or_else(|| ui.input.pointer.map(|(x, y)| Rect::new(x - 84.0, y - 84.0, 168.0, 168.0)));
        match self.tab {
            Tab::Home => {
                self.home.update_mood(ui);
                let playing = self.playing();
                match self.home.update_hero(ui, main.h, self.current.as_ref(), playing, time) {
                    HeroAction::Play(song) => self.pick(song),
                    HeroAction::StartFlow(songs, label) => {
                        self.play_list(songs, 0);
                        self.toast(label);
                    }
                    HeroAction::TogglePlay => self.toggle_play(),
                    HeroAction::Open(opened) => self.open(opened, clicked_rect),
                    HeroAction::None => {}
                }
                // Mobile Pull-to-Refresh at the top of Home with pure Cadenza vector mark whose outer circle pulls back
                let mut ptr_pull = 0.0_f32;
                let mut ptr_spin_t = 0.0_f32;
                if m.phone && self.route.is_none() && self.artist.is_none() && !self.settings_ui.open && !self.full_open {
                    let at_top = ui.scroll_offset(id("home")) <= 1.0;
                    let dy = ui.input.raw_scroll_y();
                    let touching = ui.input.touching;
                    let dt = ui.dt();
                    let (pull_val, spin_val, trigger) = {
                        let st: &mut (f32, f32) = ui.memory(id("home-ptr"));
                        let mut fired = false;
                        if touching && at_top && (dy < 0.0 || st.0 > 0.0) {
                            st.0 = (st.0 - dy * 0.65).clamp(0.0, 96.0);
                        } else if st.0 > 0.0 {
                            if st.0 >= 62.0 {
                                fired = true;
                                st.1 = 1.0;
                            }
                            st.0 *= (-dt * 12.0).exp();
                            if st.0 < 0.5 {
                                st.0 = 0.0;
                            }
                        }
                        if st.1 > 0.0 {
                            st.1 = (st.1 - dt * 1.1).max(0.0);
                        }
                        (st.0, st.1, fired)
                    };
                    if pull_val > 0.0 || spin_val > 0.0 {
                        ui.keep_moving();
                    }
                    if trigger {
                        self.backend.home();
                        self.backend.recommend(self.settings.hide_explicit);
                        self.toast("Refreshing Home...".into());
                    }
                    ptr_pull = pull_val;
                    ptr_spin_t = spin_val;
                }
                let cover = self.current.as_ref().map(|s| s.thumbnail.as_str()).or_else(|| self.home.first_cover());
                self.home.backdrop(scene, main, time, cover.and_then(|url| self.images.grid(url)));
                let playing = self.playing();
                let bands = self.player.meter_snapshot().bands;
                let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                let view = self.home.view(ui, &mut covers, &frame, main.h, self.current.as_ref(), playing, time, &bands);
                if ptr_pull > 0.5 {
                    scene.push_transform(1.0, (0.0, 0.0), (0.0, ptr_pull * 0.55));
                }
                ui.render(scene, text, view, main);
                if ptr_pull > 0.5 {
                    scene.pop_transform();
                }
                if ptr_pull > 4.0 || ptr_spin_t > 0.01 {
                    let frac = (ptr_pull / 68.0).clamp(0.0, 1.0);
                    let alpha = frac.max(ptr_spin_t).clamp(0.0, 1.0);
                    let cx = main.x + main.w * 0.5;
                    let cy = main.y + m.safe_top + 18.0 + ptr_pull * 0.28;
                    draw_cadenza_ptr_mark(scene, cx, cy, 16.0, frac, ptr_spin_t, time, alpha);
                }
                let picks = covers.take();
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Library => {
                let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                let followed_artists = settings_prefs::followed_artists(&self.settings);
                let (view, action) = self.library.view(ui, &mut covers, &frame, self.downloaded_ids.len(), &followed_artists);
                ui.render(scene, text, view, main);
                let picks = covers.take();
                match action {
                    LibraryAction::OpenFollowedArtist(name) => {
                        let lower = name.trim().to_lowercase();
                        let resolved_id = self.library.snapshot().and_then(|snap| {
                            snap.all_time_recap
                                .top_artists
                                .iter()
                                .chain(snap.recap.top_artists.iter())
                                .find(|a| a.name.trim().to_lowercase() == lower && a.id.as_deref().is_some_and(|s| !s.is_empty()))
                                .and_then(|a| a.id.clone())
                                .or_else(|| {
                                    snap.recent_songs
                                        .iter()
                                        .chain(snap.liked_songs.iter())
                                        .flat_map(|s| s.artists.iter())
                                        .find(|a| a.name.trim().to_lowercase() == lower && a.id.as_deref().is_some_and(|s| !s.is_empty()))
                                        .and_then(|a| a.id.clone())
                                })
                        });
                        if let Some(aid) = resolved_id {
                            self.open_artist(aid, name, None);
                        } else {
                            self.pending_open_artist = Some(name.clone());
                            self.backend.search(&name, Some("artists"), self.settings.hide_explicit);
                        }
                    }
                    LibraryAction::UnfollowArtist(name) => {
                        settings_prefs::toggle_follow_artist(&mut self.settings, &name);
                        self.backend.update_settings(self.settings.clone());
                        self.toast(format!("Unfollowed {name}."));
                    }
                    LibraryAction::Play(songs, i) => self.play_list(songs, i),
                    LibraryAction::Menu(item) => sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer),
                    LibraryAction::NewPlaylist => playlist_form::open_new(self, Vec::new()),
                    LibraryAction::EditPlaylist(pid) => {
                        self.library.close_picker();
                        playlist_form::open_edit(self, &pid);
                    }
                    LibraryAction::QueuePlaylist(pid) => {
                        self.library.close_picker();
                        if let Some(snap) = self.library.snapshot().cloned() {
                            if let Some(pl) = snap.playlists.iter().find(|p| p.id == pid) {
                                let mut by_id: HashMap<&str, &SongItem> = HashMap::new();
                                for s in &snap.recent_songs {
                                    by_id.insert(s.id.as_str(), s);
                                }
                                for s in &snap.liked_songs {
                                    by_id.insert(s.id.as_str(), s);
                                }
                                let found: Vec<SongItem> = pl.song_ids.iter().filter_map(|sid| by_id.get(sid.as_str()).map(|s| (*s).clone())).collect();
                                if found.is_empty() {
                                    self.toast("Open the playlist first or add songs to queue it.".into());
                                } else if self.queue.is_empty() {
                                    let n = found.len();
                                    self.play_list(found, 0);
                                    self.toast(format!("Playing {n} tracks from {}.", pl.name));
                                } else {
                                    let n = found.len();
                                    self.queue.extend(found);
                                    self.toast(format!("Added {n} tracks from {} to queue.", pl.name));
                                }
                            }
                        }
                    }
                    LibraryAction::OpenLocal => {
                        self.tab = Tab::Local;
                        self.backend.local_tracks();
                    }
                    LibraryAction::OpenSmartPlaylist(kind) => {
                        self.open_smart_playlist(kind, clicked_rect);
                    }
                    LibraryAction::ImportLink(url) => {
                        self.toast("Importing playlist…".into());
                        self.backend.import_playlist_link(url);
                    }
                    other => {
                        if let Some(opened) = self.library.handle(other, &self.backend) {
                            self.open(opened, clicked_rect);
                        }
                    }
                }
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Local => {
                let folders = self.settings.shared_folders.clone();
                let files = self.settings.local_files.clone();
                let playing_id = self.current.as_ref().map(|s| s.id.clone());
                let (action, picks) = {
                    let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                    let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                    let (view, action) = self.local.view(ui, &mut covers, &frame, &folders, &files, playing_id.as_deref());
                    ui.render(scene, text, view, main);
                    (action, covers.take())
                };
                match action {
                    LocalAction::None => {}
                    LocalAction::Play(songs, i) => self.play_list(songs, i),
                    LocalAction::Shuffle(songs) => {
                        self.play_list(songs, 0);
                        self.set_shuffle(true);
                    }
                    LocalAction::Menu(item) => sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer),
                    LocalAction::AddFolder => self.backend.pick_music_folder(),
                    LocalAction::ImportFiles => self.backend.pick_local_files(),
                    LocalAction::ScanOs => {
                        self.local.scanning = true;
                        self.backend.scan_os_local();
                    }
                    LocalAction::Rescan => {
                        self.local.scanning = true;
                        self.backend.rescan_local();
                    }
                    LocalAction::RemoveFolder(folder) => self.backend.remove_local_folder(folder),
                    LocalAction::RemoveFile(file) => self.backend.remove_local_file(file),
                }
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Stats => {
                let local_count = self.local.tracks.len();
                let snap = self.library.snapshot().cloned();
                let has_account = !settings_prefs::registered_id(&self.settings).is_empty();
                let has_discord = self
                    .settings
                    .prefs
                    .pointer("/integrations/discord/account")
                    .is_some_and(|v| !v.is_null())
                    || !self
                        .settings
                        .prefs
                        .pointer("/integrations/discord/accessToken")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .is_empty()
                    || self.connect_session.is_some();
                let uses_lossless = self.settings.audio_quality == "lossless";
                let (action, picks) = {
                    let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                    let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                    let followed_count = settings_prefs::followed_artists(&self.settings).len();
                    let synced_badges = settings_prefs::unlocked_badges(&self.settings);
                    let (view, action) = crate::pages::stats::view(
                        ui,
                        &mut covers,
                        &frame,
                        snap.as_ref(),
                        local_count,
                        has_account,
                        has_discord,
                        uses_lossless,
                        followed_count,
                        &synced_badges,
                    );
                    ui.render(scene, text, view, main);
                    (action, covers.take())
                };
                match action {
                    crate::pages::stats::StatsAction::None => {}
                    crate::pages::stats::StatsAction::Play(songs, i) => self.play_list(songs, i),
                    crate::pages::stats::StatsAction::Artist(aid, name) => self.open_artist(aid, name, clicked_rect),
                    crate::pages::stats::StatsAction::Menu(item) => sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer),
                }
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Search => {
                if std::mem::take(&mut self.focus_search) {
                    ui.focus(id(crate::pages::search::FIELD));
                }
                let history = self.settings.recent_searches.clone();
                let hide_explicit = self.settings.hide_explicit;
                let (actions, picks) = {
                    let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                    let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                    let search_top = if m.phone { m.safe_top + 6.0 } else { m.corner_top + 40.0 };
                    let (view, actions) = self.search.view(ui, &mut covers, &frame, &history, self.library.snapshot(), &self.local.tracks, hide_explicit, search_top);
                    ui.render(scene, text, view, main);
                    (actions, covers.take())
                };
                for action in actions {
                    match action {
                        SearchAction::Search { query, filter, submit } => {
                            if submit && cadenza_core::integrations::spotify::parse_spotify_link(&query).is_some() {
                                let cid = settings_integrations::spotify_client_id(&self.settings);
                                let (at, rt, exp) = settings_integrations::spotify_tokens(&self.settings);
                                self.settings_ui.integrations.spotify_import = Some(("Spotify link".into(), 0, 1));
                                self.backend.spotify_import_url(query, cid, at, rt, exp, true);
                                self.toast("Importing from Spotify link…".into());
                            } else {
                                if submit {
                                    self.remember_search();
                                }
                                self.backend.search(&query, filter, hide_explicit);
                            }
                        }
                        SearchAction::LoadMore { query, filter, token } => self.backend.search_more(&query, filter, &token, hide_explicit),
                        SearchAction::Suggest(q) => self.backend.search_suggestions(&q, hide_explicit),
                        SearchAction::Moods => self.backend.moods(),
                        SearchAction::OpenCategory { browse_id, params, title, color } => {
                            self.backend.category(&browse_id, params.as_deref());
                            self.search.category = Some(crate::pages::search::Category { title, color, browse_id, items: None });
                        }
                        SearchAction::CloseCategory => self.search.category = None,
                        SearchAction::Forget(i) => {
                            if i < self.settings.recent_searches.len() {
                                self.settings.recent_searches.remove(i);
                                self.backend.update_settings(self.settings.clone());
                            }
                        }
                    }
                }
                if picks.any() && self.search.category.is_none() {
                    self.remember_search();
                }
                self.follow(picks, ui, clicked_rect);
            }
        }
        let scroll_y = match self.tab {
            Tab::Home => ui.scroll_offset(id("home")),
            Tab::Library => ui.scroll_offset(id("library")),
            Tab::Local => ui.scroll_offset(id("local-page")),
            Tab::Stats => ui.scroll_offset(id("stats")),
            Tab::Search => ui.scroll_offset(id("search")),
        };
        self.home.top_bar(scene, main, scroll_y);
    }

    // an album or playlist page with the cover's own colour fading in behind it, the way the phone's detail pages tint
    #[allow(clippy::too_many_arguments)]
    fn collection_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, _content_x: f32, m: &Metrics, hide_hero_cover: bool) {
        let scale = scene.scale();
        let is_closing = self.route.is_none();
        let Some(mut page) = (if is_closing { self.closing_route.take() } else { self.route.take() }) else { return };
        let target = page.cover().and_then(|url| self.images.theme(url)).unwrap_or(SURFACE);
        let fade = |ui: &mut Ui, part: u64, v: f32| ui.anim(sub(id("collection-theme"), part), v, 0.6, Curve::Ease);
        let theme = Color::rgba(fade(ui, 0, target.r), fade(ui, 1, target.g), fade(ui, 2, target.b), 1.0);
        let playing_id = self.current.as_ref().map(|s| s.id.clone());
        let sounding = self.playing();
        let col_canvas = self.col_canvas_image;
        let col_key = format!("{:?}", page.opened.id);
        let col_canvas_fade = ui.flag(sub(id("col-canvas-fade"), id(&col_key)), col_canvas.is_some(), if settings_prefs::animations_enabled(&self.settings) { 0.45 } else { 0.0 });
        // your own playlist's songs can be dragged into a new order, and a drop is saved by song id
        page.editable = matches!(&page.opened.id, CollectionId::Playlist(pid) if sheet::is_yours(self, pid));
        let (drag, moved) = page.reorder(ui);
        if let (Some((song_id, onto)), CollectionId::Playlist(pid)) = (moved, &page.opened.id) {
            self.backend.playlist(PlaylistEdit::Move { playlist_id: pid.clone(), song_id, onto });
        }
        let snap_ref = self.library.snapshot().cloned();
        let local_tracks = self.local.tracks.clone();
        let has_wp = self.wallpaper.is_active();
        let action = {
            let mut covers = Covers::new(&mut self.images, &self.backend, scale);
            page.backdrop(scene, &mut covers, main, theme, col_canvas, col_canvas_fade, has_wp);
            let (view, action) = page.view(
                ui,
                &mut covers,
                main,
                m.corner_top + 4.0,
                playing_id.as_deref(),
                sounding,
                &drag,
                snap_ref.as_ref(),
                &local_tracks,
                &self.downloaded_ids,
                hide_hero_cover,
            );
            ui.render(scene, text, view, main);
            page.top_fade(scene, main, theme);
            action
        };
        let songs = page.songs().to_vec();
        let playlist_title = page.title().to_string();
        let reload = page.opened.id.clone();
        if is_closing {
            self.closing_route = Some(page);
            return;
        }
        self.route = Some(page);
        match action {
            Action::None => {}
            Action::Back => self.close_route(),
            Action::Retry => {
                if let Some(r) = self.route.as_mut() {
                    r.loaded = None;
                }
                self.backend.collection(reload);
            }
            Action::Play(i) => {
                if let CollectionId::Playlist(pid) = &reload {
                    self.library.mark_playlist_played(pid);
                }
                self.play_list(songs, i);
            }
            Action::Shuffle => {
                if let CollectionId::Playlist(pid) = &reload {
                    self.library.mark_playlist_played(pid);
                }
                self.play_list(songs, 0);
                self.set_shuffle(true);
            }
            Action::Menu(i, at_pointer) => {
                if let Some(song) = songs.get(i).cloned() {
                    sheet::open_listed(self, song, &reload, id_at("collection-more", i), if at_pointer { ui.input.pointer } else { None });
                }
            }
            Action::DownloadPlaylist => {
                let hq = settings_prefs::high_quality_stream(&self.settings);
                self.backend.download_playlist(songs, playlist_title, hq);
            }
            Action::RemovePlaylistDownloads => {
                self.backend.remove_playlist_downloads(songs, playlist_title);
            }
            Action::GripHint => {
                self.toast("Drag the 3-bar handle up or down to reorder tracks.".into());
            }
            Action::AddSong(song) => {
                if let CollectionId::Playlist(pid) = &reload {
                    let title = song.title.clone();
                    self.backend.playlist(PlaylistEdit::AddAll {
                        songs: vec![song],
                        playlist_id: pid.clone(),
                        name: playlist_title.clone(),
                    });
                    self.toast(format!("Added \"{title}\" to {playlist_title}."));
                }
            }
            Action::CleanDuplicates(removed) => {
                if let CollectionId::Playlist(pid) = &reload {
                    let n = removed.len();
                    let mut readd_once: Vec<SongItem> = Vec::new();
                    let mut seen_readd: HashSet<String> = HashSet::new();
                    for (song, id_still_kept) in removed {
                        self.backend.playlist(PlaylistEdit::Remove {
                            song_id: song.id.clone(),
                            playlist_id: pid.clone(),
                        });
                        if id_still_kept && seen_readd.insert(song.id.clone()) {
                            readd_once.push(song);
                        }
                    }
                    if !readd_once.is_empty() {
                        self.backend.playlist(PlaylistEdit::AddAll {
                            songs: readd_once,
                            playlist_id: pid.clone(),
                            name: playlist_title.clone(),
                        });
                    }
                    let plural = if n == 1 { "duplicate" } else { "duplicates" };
                    self.toast(format!("Removed {n} {plural} from {playlist_title}."));
                }
            }
            Action::EditDetails => {
                if let CollectionId::Playlist(pid) = &reload {
                    playlist_form::open_edit(self, pid);
                }
            }
            Action::AddAllToQueue => {
                if songs.is_empty() {
                    self.toast("This playlist has no songs yet.".into());
                } else if self.queue.is_empty() {
                    let n = songs.len();
                    self.play_list(songs, 0);
                    self.toast(format!("Playing {n} tracks from {playlist_title}."));
                } else {
                    let n = songs.len();
                    self.queue.extend(songs);
                    self.toast(format!("Added {n} tracks from {playlist_title} to queue."));
                }
            }
            Action::SaveToPlaylists => {
                if songs.is_empty() {
                    self.toast("No tracks to save yet.".into());
                } else {
                    let already = self
                        .library
                        .snapshot()
                        .is_some_and(|s| s.playlists.iter().any(|p| p.name.trim().eq_ignore_ascii_case(playlist_title.trim())));
                    if already {
                        self.toast(format!("\"{playlist_title}\" is already in your Playlists."));
                    } else {
                        let new_id = format!("pl-album-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
                        let count = songs.len();
                        self.backend.playlist(PlaylistEdit::Create {
                            id: new_id,
                            name: playlist_title.clone(),
                            description: Some("Saved from Artist Album".to_string()),
                            cover: None,
                            songs,
                        });
                        self.toast(format!("Saved \"{playlist_title}\" ({count} tracks) to Playlists."));
                    }
                }
            }
            Action::SharePlaylist => {
                if songs.is_empty() {
                    self.toast("Add some songs before sharing this playlist.".into());
                } else {
                    let encoded_name: String = playlist_title
                        .bytes()
                        .map(|b| match b {
                            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                            b' ' => "+".to_string(),
                            _ => format!("%{b:02X}"),
                        })
                        .collect();
                    let capped: Vec<&SongItem> = songs.iter().take(50).filter(|s| !s.id.is_empty()).collect();
                    let ids: Vec<&str> = capped.iter().map(|s| s.id.as_str()).collect();
                    let meta: Vec<serde_json::Value> = capped
                        .iter()
                        .map(|s| {
                            let mut obj = serde_json::json!({
                                "i": s.id,
                                "t": s.title,
                                "a": s.artist_names(),
                            });
                            if let Some(d) = s.duration.filter(|&d| d > 0) {
                                obj["d"] = serde_json::json!(d);
                            }
                            obj
                        })
                        .collect();
                    let mut link = format!("https://cxshcolu.me/cadenza?pl={encoded_name}&ids={}", ids.join(","));
                    if let Ok(json_bytes) = serde_json::to_vec(&meta) {
                        let b64 = encode_base64url(&json_bytes);
                        if b64.len() <= 3600 {
                            link.push_str("&d=");
                            link.push_str(&b64);
                        }
                    }
                    if crate::system::copy_text(link) {
                        self.toast(format!("Copied share link for \"{playlist_title}\" ({} tracks).", ids.len()));
                    } else {
                        self.toast("Could not copy share link to clipboard.".into());
                    }
                }
            }
            Action::PickPicture => {
                if let CollectionId::Playlist(pid) = &reload {
                    self.backend.pick_playlist_cover(pid.clone());
                }
            }
            Action::ResetBackdrop => {
                if let CollectionId::Playlist(pid) = &reload {
                    self.backend.set_playlist_cover(pid.clone(), None);
                    self.toast("Cover reset to default.".into());
                }
            }
            Action::TogglePin => {
                if let CollectionId::Playlist(pid) = &reload {
                    self.backend.playlist(PlaylistEdit::TogglePin(pid.clone()));
                }
            }
            Action::DeletePlaylist => {
                if let CollectionId::Playlist(pid) = &reload {
                    self.backend.playlist(PlaylistEdit::Delete(pid.clone()));
                    self.close_route();
                }
            }
        }
        self.home.top_bar(scene, main, ui.scroll_offset(id("collection-rows")));
    }

    // Compares newly unlocked Cadenza badges against the previous snapshot and triggers a glowing BADGE UNLOCKED toast
    fn check_new_badges(&mut self, snap: &cadenza_core::library::LibrarySnapshot) {
        let has_account = !settings_prefs::registered_id(&self.settings).is_empty();
        let has_discord = self
            .settings
            .prefs
            .pointer("/integrations/discord/account")
            .is_some_and(|v| !v.is_null())
            || !self
                .settings
                .prefs
                .pointer("/integrations/discord/accessToken")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .is_empty()
            || self.connect_session.is_some();
        let uses_lossless = self.settings.audio_quality == "lossless";
        let followed_count = settings_prefs::followed_artists(&self.settings).len();
        let offline_count = self.downloaded_ids.len();
        let mut synced = settings_prefs::unlocked_badges(&self.settings);
        let eval = stats::evaluate_badges(
            snap,
            has_account,
            has_discord,
            uses_lossless,
            followed_count,
            offline_count,
            &synced,
        );
        match self.known_unlocked_badges.as_mut() {
            None => {
                self.known_unlocked_badges = Some(eval.into_iter().filter(|b| b.unlocked).map(|b| b.id.to_string()).collect());
            }
            Some(known) => {
                let mut newly_unlocked = Vec::new();
                for b in eval {
                    if b.unlocked && known.insert(b.id.to_string()) {
                        if !synced.iter().any(|id| id == b.id) {
                            synced.push(b.id.to_string());
                        }
                        newly_unlocked.push((b.title.to_string(), b.desc.to_string(), b.icon, b.hex, b.tier.label()));
                    }
                }
                if !newly_unlocked.is_empty() {
                    settings_prefs::set_unlocked_badges(&mut self.settings, synced);
                    self.backend.update_settings(self.settings.clone());
                    for (title, desc, glyph, hex, tier) in newly_unlocked {
                        self.toast_badge(title, desc, glyph, hex, tier);
                    }
                }
            }
        }
    }
}

// Redesigned feathered ambient particles rendered across the workspace (Stardust / Embers / Aurora)
fn draw_ambient_particles(scene: &mut Scene, area: Rect, time: f32, style: &str) {
    let acc = crate::theme::accent();
    if style == "aurora" {
        // Sweeping organic silk-like aurora curtains across the upper canvas
        for i in 0..4 {
            let f = i as f32;
            let phase = time * (0.14 + f * 0.03) + f * 1.7;
            let cx = area.x + area.w * (0.20 + 0.22 * f + 0.12 * phase.sin());
            let cy = area.y + area.h * (0.16 + 0.08 * f + 0.05 * (phase * 0.8).cos());
            let rw = area.w * (0.46 + 0.08 * (phase * 0.6).sin());
            let rh = area.h * (0.16 + 0.04 * (phase * 0.7).cos());
            let col = match i % 3 {
                0 => acc,
                1 => Color::hex(0x38bdf8),
                _ => Color::hex(0xa78bfa),
            };
            scene.soft(
                Rect::new(cx - rw * 0.5, cy - rh * 0.5, rw, rh),
                rh * 0.5,
                rh * 0.95,
                col.with_alpha(0.085),
            );
            scene.soft(
                Rect::new(cx - rw * 0.30, cy - rh * 0.30, rw * 0.60, rh * 0.60),
                rh * 0.30,
                rh * 0.70,
                col.with_alpha(0.055),
            );
        }
        return;
    }

    let base_count = if style == "embers" { 24 } else { 30 };
    let count = if crate::system::MOBILE { (base_count / 2).max(10) } else { base_count };
    for i in 0..count {
        let f = i as f32;
        let h1 = ((f * 12.9898 + 0.7).sin() * 43758.5453).fract().abs();
        let h2 = ((f * 78.233 + 1.9).sin() * 29314.123).fract().abs();
        let h3 = ((f * 39.425 + 4.3).sin() * 19531.711).fract().abs();
        let h4 = ((f * 91.173 + 2.5).sin() * 14821.337).fract().abs();

        if style == "embers" {
            // Warm drifting micro-sparks with smooth feathered halo & delicate rising spark trail
            let depth = 0.45 + h3 * 0.55;
            let speed = (12.0 + h3 * 22.0) * depth;
            let py = area.bottom() - ((h2 * area.h + time * speed) % (area.h + 50.0)) + 25.0;
            let sway = (time * (0.65 + h4 * 0.9) + f * 2.3).sin() * (14.0 + h1 * 18.0);
            let px = area.x + ((h1 * area.w + sway).rem_euclid(area.w.max(1.0)));
            let life = ((py - area.y) / area.h.max(1.0)).clamp(0.0, 1.0);
            let fade = (life * std::f32::consts::PI).sin().clamp(0.0, 1.0);
            let flicker = 0.70 + 0.30 * (time * (2.6 + h4 * 3.0) + f * 3.1).sin();
            let alpha = fade * flicker;
            let col = if i % 3 == 0 { acc.lerp(Color::hex(0xfff1d6), 0.55) } else { acc };
            let glow_d = (10.0 + h3 * 14.0) * depth;
            scene.soft(
                Rect::new(px - glow_d * 0.5, py - glow_d * 0.5, glow_d, glow_d),
                glow_d * 0.5,
                glow_d * 0.80,
                col.with_alpha(0.24 * alpha),
            );
            let tail_h = (3.4 + h3 * 4.4) * depth;
            let tail_w = (1.3 + h3 * 0.8) * depth;
            scene.fill(
                Rect::new(px - tail_w * 0.5, py - tail_h * 0.35, tail_w, tail_h),
                tail_w * 0.5,
                col.lerp(Color::WHITE, 0.45).with_alpha(0.58 * alpha),
            );
        } else {
            // Stardust — crisp fine 4-point star glints with smooth atmospheric twinkle
            let px = area.x + ((h1 + time * (0.002 + h4 * 0.004)) % 1.0) * area.w;
            let py = area.y + ((h2 - time * (0.0015 + h3 * 0.0035)).rem_euclid(1.0)) * area.h;
            let tw = 0.5 + 0.5 * (time * (0.9 + h4 * 1.7) + f * 2.7).sin();
            let twinkle = tw * tw;
            let alpha = 0.14 + 0.68 * twinkle;
            let col = if i % 5 == 0 { acc.lerp(Color::WHITE, 0.55) } else { Color::WHITE };
            let arm = 2.0 + h3 * 3.6 * (0.5 + 0.5 * twinkle);
            let halo_d = arm * 4.0;
            scene.soft(
                Rect::new(px - halo_d * 0.5, py - halo_d * 0.5, halo_d, halo_d),
                halo_d * 0.5,
                halo_d * 0.75,
                col.with_alpha(0.28 * alpha),
            );
            if h3 > 0.45 {
                let thick = 1.0;
                scene.fill(Rect::new(px - arm, py - thick * 0.5, arm * 2.0, thick), 0.5, col.with_alpha(0.68 * alpha));
                scene.fill(Rect::new(px - thick * 0.5, py - arm, thick, arm * 2.0), 0.5, col.with_alpha(0.68 * alpha));
            } else {
                let sz = 1.6 + h3 * 1.2;
                scene.fill(Rect::new(px - sz * 0.5, py - sz * 0.5, sz, sz), sz * 0.5, col.with_alpha(0.55 * alpha));
            }
        }
    }
}

// Pure Cadenza vector pull-to-refresh emblem (no box/border): 3 vertical center bars + outer circle arc that pulls back as you drag down
fn draw_cadenza_ptr_mark(scene: &mut Scene, cx: f32, cy: f32, r: f32, pull_frac: f32, spin_t: f32, time: f32, alpha: f32) {
    let acc = crate::theme::accent();
    let fg = Color::WHITE.lerp(acc, 0.35 + 0.45 * pull_frac).with_alpha(alpha);
    // Outer circle arc: pulls back proportionally as pull_frac increases, spins smoothly while refreshing
    let arc_sweep = if spin_t > 0.01 {
        std::f32::consts::TAU * 0.72
    } else {
        std::f32::consts::TAU * (0.88 - 0.58 * pull_frac).clamp(0.24, 0.88)
    };
    let start_angle = if spin_t > 0.01 {
        time * 6.5
    } else {
        -std::f32::consts::FRAC_PI_2 - pull_frac * 2.2
    };
    let segs = 36;
    let stroke_w = 2.6;
    for i in 0..=segs {
        let a = start_angle + (i as f32 / segs as f32) * arc_sweep;
        let px = cx + a.cos() * r;
        let py = cy + a.sin() * r;
        scene.fill(Rect::new(px - stroke_w * 0.5, py - stroke_w * 0.5, stroke_w, stroke_w), stroke_w * 0.5, fg);
    }
    // 3 crisp vertical acoustic bars in the center (no box)
    let bars: [(f32, f32); 3] = [(-5.0, 7.0), (0.0, 12.5), (5.0, 8.5)];
    for (dx, h) in bars {
        let bh = h * (0.65 + 0.35 * pull_frac.max(spin_t));
        scene.fill(Rect::new(cx + dx - 1.3, cy - bh * 0.5, 2.6, bh), 1.3, fg);
    }
}

/// Samples a vibrant, readable accent color from decoded RGBA cover art bytes.
fn dominant_accent_hex(rgba: &[u8]) -> Option<u32> {
    if rgba.len() < 16 {
        return None;
    }
    let step = ((rgba.len() / 4) / 256).max(1) * 4;
    let (mut best_score, mut best_rgb) = (0.0_f32, [245u8, 166u8, 35u8]);
    let mut i = 0;
    while i + 3 < rgba.len() {
        let (r, g, b, a) = (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]);
        i += step;
        if a < 180 {
            continue;
        }
        let rf = r as f32 / 255.0;
        let gf = g as f32 / 255.0;
        let bf = b as f32 / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let lum = (max + min) * 0.5;
        let sat = if max > 0.01 { (max - min) / max } else { 0.0 };
        if lum < 0.22 || lum > 0.85 {
            continue;
        }
        let score = sat * (1.0 - (lum - 0.58).abs() * 1.4);
        if score > best_score {
            best_score = score;
            best_rgb = [r, g, b];
        }
    }
    if best_score < 0.12 {
        return None;
    }
    Some(((best_rgb[0] as u32) << 16) | ((best_rgb[1] as u32) << 8) | (best_rgb[2] as u32))
}

fn encode_base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

impl Drop for Shell {
    fn drop(&mut self) {
        if self.jam.is_host() {
            if let Some(code) = self.jam.room_code.clone() {
                if let Some(cfg) = settings_prefs::supabase_config(&self.settings) {
                    let _ = std::thread::spawn(move || {
                        if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                            if let Ok(client) = reqwest::Client::builder()
                                .timeout(std::time::Duration::from_secs(2))
                                .build()
                            {
                                let _ = rt.block_on(cadenza_core::supabase::jam_delete_room(&client, &cfg, &code));
                            }
                        }
                    })
                    .join();
                }
            }
        }
    }
}
