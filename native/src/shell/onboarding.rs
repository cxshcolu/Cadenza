// Cadenza Welcome Setup:
// 1. Splash ("Hey, how are you doing?" — studio waveform & orbital ring emblem)
// 2. Player Preferences (visual layout previews, transitions, video quality, starter toggles)
// 3. Preferred Genres (rich cards with real square artist covers, unlimited selection)
// 4. Preferred Artists (squared portrait cards + live YouTube Music search, unlimited selection)
// 5. Orbital Tuning Loader (user's selected genres & artists orbit smoothly around Cadenza)
// 6. Profile & Auth (Connect with Discord, Connect with Google, or Continue as Guest with optional avatar & banner)
// 7. Ready Finale (smooth profile badge reveal + "Welcome to Cadenza")

use super::profiles::load_avatar_file;
use super::settings_prefs::{
    animations_enabled, ensure_profile_card_meta, followed_artists, liquid_glass_enabled, pref_bool, pref_str,
    profile_avatar_path, profile_joined_label, profile_name, set_followed_artists, set_pref, square_player,
    taste_artists, taste_genres, video_captions_enabled, video_quality_pref,
};
use super::Shell;
use crate::backend::Backend;
use crate::gfx::{Align, Color, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::theme::{bold, font, BG, PANEL, SURFACE, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, Curve, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover, text_field, toggle_switch, TextFieldOpts};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;

const SPLASH_SECS: f32 = 2.9;
const TUNING_MIN_SECS: f32 = 3.2;
const TUNING_MAX_SECS: f32 = 6.5;

// (label, top gradient hex, bottom gradient hex)
const GENRES: &[(&str, u32, u32)] = &[
    ("Pop", 0xc03e7b, 0x4b1a3b),
    ("Hip-Hop", 0xc97b12, 0x4b2908),
    ("R&B", 0x6b46c1, 0x28174e),
    ("Rock", 0xb83232, 0x471212),
    ("Indie", 0x0f8a62, 0x073b2b),
    ("Electronic", 0x0b879d, 0x0b3442),
    ("Lo-Fi", 0x4f52b8, 0x202154),
    ("Jazz", 0xa85f10, 0x3b1e06),
    ("K-Pop", 0xc94f8a, 0x4f1735),
    ("J-Pop", 0x2487b8, 0x123254),
    ("OPM", 0xc26527, 0x4a210c),
    ("Classical", 0x5c6b7e, 0x222934),
    ("Acoustic", 0x5d8c18, 0x23380b),
    ("Metal", 0x475569, 0x19202b),
    ("Chill", 0x1b9687, 0x0d3a36),
];

const STARTER_ARTISTS: &[&str] = &[
    "The Weeknd", "Taylor Swift", "Drake", "SZA", "Billie Eilish", "Kendrick Lamar",
    "Bruno Mars", "Sabrina Carpenter", "Lil Tecca", "Frank Ocean", "NewJeans", "Coldplay",
];

const BANNER_SWATCHES: &[u32] = &[0xf5a623, 0x5865f2, 0x34d399, 0x38bdf8, 0xa78bfa, 0xf43f5e];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Splash,
    Preferences,
    Genres,
    Artists,
    Tuning,
    Profile,
    Ready,
}

impl Step {
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "splash" | "intro" | "0" => Some(Self::Splash),
            "preferences" | "prefs" | "setup" | "importer" | "first" | "1" => Some(Self::Preferences),
            "taste" | "genres" | "2" => Some(Self::Genres),
            "artists" | "3" => Some(Self::Artists),
            "tuning" | "loading" | "4" => Some(Self::Tuning),
            "profile" | "5" => Some(Self::Profile),
            "ready" | "welcome" | "done" | "6" => Some(Self::Ready),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PhoneModal {
    Closed,
    Connect,
    Syncing,
}

impl PhoneModal {
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "closed" | "none" | "" => Some(Self::Closed),
            "connect" => Some(Self::Connect),
            "syncing" => Some(Self::Syncing),
            _ => None,
        }
    }
}

pub(crate) struct OnboardingUi {
    pub open: bool,
    pub step: Step,
    pub phone_modal: PhoneModal,
    pub username: String,
    pub pair_note: Option<(String, bool)>,
    pub auto_checked: bool,

    // taste modeling state
    pub picked_genres: Vec<String>,
    pub picked_artists: Vec<String>,
    genre_thumbs: HashMap<String, String>,
    genres_requested: bool,
    artist_query: String,
    last_artist_query: String,
    artist_results: Vec<(String, String)>,
    starter_artists: Vec<(String, String)>,
    artist_thumbs: HashMap<String, String>,
    starters_requested: bool,
    taste_seeded: bool,

    // profile & guest customization
    guest_mode: bool,
    name_error: bool,
    pub(crate) awaiting_discord: bool,
    pub(crate) awaiting_google: bool,
    guest_banner_color: u32,
    banner_path: Option<String>,
    banner_tex: Option<ImageId>,
    banner_rx: Option<mpsc::Receiver<Option<PathBuf>>>,

    step_at: f32,
    avatar_path: Option<String>,
    avatar_tex: Option<ImageId>,
    avatar_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    pinned: bool,
}

impl Default for OnboardingUi {
    fn default() -> Self {
        Self {
            open: false,
            step: Step::Splash,
            phone_modal: PhoneModal::Closed,
            username: String::new(),
            pair_note: None,
            auto_checked: false,
            picked_genres: Vec::new(),
            picked_artists: Vec::new(),
            genre_thumbs: HashMap::new(),
            genres_requested: false,
            artist_query: String::new(),
            last_artist_query: String::new(),
            artist_results: Vec::new(),
            starter_artists: Vec::new(),
            artist_thumbs: HashMap::new(),
            starters_requested: false,
            taste_seeded: false,
            guest_mode: false,
            name_error: false,
            awaiting_discord: false,
            awaiting_google: false,
            guest_banner_color: 0xf5a623,
            banner_path: None,
            banner_tex: None,
            banner_rx: None,
            step_at: 0.0,
            avatar_path: None,
            avatar_tex: None,
            avatar_rx: None,
            pinned: false,
        }
    }
}

impl OnboardingUi {
    pub(crate) fn active(&self) -> bool {
        self.open
    }

    pub(crate) fn covers_app(&self) -> bool {
        self.open
    }

    pub(crate) fn launch(&mut self, settings: &cadenza_core::library::AppSettings) {
        self.open = true;
        self.step = Step::Splash;
        self.phone_modal = PhoneModal::Closed;
        self.step_at = 0.0;
        self.pinned = false;
        self.name_error = false;
        self.guest_mode = false;
        self.awaiting_discord = false;
        self.awaiting_google = false;
        self.taste_seeded = false;
        self.artist_query.clear();
        self.last_artist_query.clear();
        self.artist_results.clear();
        self.genres_requested = false;
        self.starters_requested = false;
        self.picked_genres = taste_genres(settings);
        self.picked_artists = taste_artists(settings);
        for fa in followed_artists(settings) {
            if !self.picked_artists.iter().any(|x| x.eq_ignore_ascii_case(&fa)) {
                self.picked_artists.push(fa);
            }
        }
        self.sync_profile_from_settings(settings);
    }

    pub(crate) fn launch_skip_splash(&mut self, settings: &cadenza_core::library::AppSettings) {
        self.launch(settings);
        self.step = Step::Preferences;
    }

    pub(crate) fn launch_at(&mut self, step: Step, modal: PhoneModal, settings: &cadenza_core::library::AppSettings) {
        self.launch(settings);
        self.step = step;
        self.phone_modal = modal;
        self.pinned = true;
    }

    pub(crate) fn go(&mut self, step: Step, now: f32) {
        self.step = step;
        self.step_at = now;
        self.name_error = false;
    }

    pub(crate) fn accept_artist_results(&mut self, query: String, artists: Vec<(String, String)>) {
        if query == "__genres__" {
            for (g, url) in artists {
                if !url.is_empty() {
                    self.genre_thumbs.insert(g.to_lowercase(), url);
                }
            }
        } else if query == "__starters__" {
            for (n, url) in &artists {
                if !url.is_empty() {
                    self.artist_thumbs.insert(n.to_lowercase(), url.clone());
                }
            }
            self.starter_artists = artists;
        } else if self.artist_query.trim().eq_ignore_ascii_case(query.trim()) {
            for (n, url) in &artists {
                if !url.is_empty() {
                    self.artist_thumbs.insert(n.to_lowercase(), url.clone());
                }
            }
            self.artist_results = artists;
        }
    }

    pub(crate) fn on_taste_seeded(&mut self) {
        self.taste_seeded = true;
    }

    pub(crate) fn sync_profile_from_settings(&mut self, settings: &cadenza_core::library::AppSettings) {
        if self.username.trim().is_empty() {
            let name = profile_name(settings);
            if !name.is_empty() {
                self.username = name;
            }
        }
        if self.avatar_path.is_none() {
            self.avatar_path = profile_avatar_path(settings);
        }
        if self.banner_path.is_none() {
            self.banner_path = settings
                .prefs
                .pointer("/profile/bannerPath")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
    }

    pub(crate) fn on_paired(&mut self, _device_id: String, _backend: &Backend) {
        self.phone_modal = PhoneModal::Closed;
    }

    pub(crate) fn on_synced(&mut self, _device_id: &str) {
        self.phone_modal = PhoneModal::Closed;
    }

    pub(crate) fn sync_resources(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        if let Some(rx) = &self.avatar_rx {
            if let Ok(picked) = rx.try_recv() {
                self.avatar_rx = None;
                if let Some(path) = picked {
                    let s = path.to_string_lossy().to_string();
                    self.avatar_path = Some(s);
                    if let Some(old) = self.avatar_tex.take() {
                        renderer.remove_image(old);
                    }
                }
            }
        }
        if let Some(rx) = &self.banner_rx {
            if let Ok(picked) = rx.try_recv() {
                self.banner_rx = None;
                if let Some(path) = picked {
                    let s = path.to_string_lossy().to_string();
                    self.banner_path = Some(s);
                    if let Some(old) = self.banner_tex.take() {
                        renderer.remove_image(old);
                    }
                }
            }
        }
        if self.open && self.avatar_tex.is_none() {
            if let Some(path) = self.avatar_path.as_deref() {
                self.avatar_tex = load_avatar_file(gpu, renderer, std::path::Path::new(path));
            }
        }
        if self.open && self.banner_tex.is_none() {
            if let Some(path) = self.banner_path.as_deref() {
                self.banner_tex = load_avatar_file(gpu, renderer, std::path::Path::new(path));
            }
        }
    }

    fn pick_avatar(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose a profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
        });
    }

    fn pick_banner(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.banner_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose a profile banner", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
        });
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    if !shell.onboarding.open {
        return;
    }
    if shell.onboarding.step_at <= 0.0 {
        shell.onboarding.step_at = time;
    }
    // pre-warm genre & starter artist artwork right away while the splash plays
    if !shell.onboarding.genres_requested {
        shell.onboarding.genres_requested = true;
        shell.backend.onboarding_artist_search("__genres__".to_string());
    }
    if !shell.onboarding.starters_requested {
        shell.onboarding.starters_requested = true;
        shell.backend.onboarding_artist_search("__starters__".to_string());
    }

    // if the user authorized Discord or Google on the Profile step, smoothly advance into Ready
    if shell.onboarding.step == Step::Profile && shell.onboarding.awaiting_discord {
        if let Some(dc) = super::settings_integrations::saved_discord_user(&shell.settings) {
            shell.onboarding.awaiting_discord = false;
            shell.onboarding.username = dc.display_name.clone();
            set_pref(&mut shell.settings, &["profile", "name"], json!(dc.display_name));
            ensure_profile_card_meta(&mut shell.settings);
            shell.backend.update_settings(shell.settings.clone());
            shell.refresh_greeting();
            shell.onboarding.go(Step::Ready, time);
        }
    }
    if shell.onboarding.step == Step::Profile
        && !shell.onboarding.awaiting_google
        && pref_str(&shell.settings, &["profile", "authProvider"], "") == "google"
        && !profile_name(&shell.settings).is_empty()
    {
        shell.onboarding.username = profile_name(&shell.settings);
        shell.onboarding.go(Step::Ready, time);
    }

    let elapsed = (time - shell.onboarding.step_at).max(0.0);

    // Stage 1 auto-advance (never skippable by click)
    if shell.onboarding.step == Step::Splash && !shell.onboarding.pinned && elapsed >= SPLASH_SECS {
        shell.onboarding.go(Step::Preferences, time);
    }

    // Stage 5 auto-advance once personalized feed is ready (after minimum 3.2s orbit showcase) or max 6.5s
    if shell.onboarding.step == Step::Tuning && !shell.onboarding.pinned {
        if (shell.onboarding.taste_seeded && elapsed >= TUNING_MIN_SECS) || elapsed >= TUNING_MAX_SECS {
            shell.onboarding.go(Step::Profile, time);
        }
    }

    let anim = animations_enabled(&shell.settings);
    let step_elapsed = (time - shell.onboarding.step_at).max(0.0);
    let enter_t = if anim { Curve::Ios.at((step_elapsed / 0.38).clamp(0.0, 1.0)) } else { 1.0 };

    if matches!(shell.onboarding.step, Step::Splash | Step::Tuning | Step::Ready) || enter_t < 0.999 {
        ui.keep_moving();
    }

    let full = Rect::new(0.0, 0.0, w, h);
    draw_studio_bg(scene, full);

    match shell.onboarding.step {
        Step::Splash => draw_splash(shell, ui, scene, text_system, full, step_elapsed, time),
        Step::Preferences => draw_preferences(shell, ui, scene, text_system, full, enter_t, time),
        Step::Genres => draw_genres(shell, ui, scene, text_system, full, enter_t, time),
        Step::Artists => draw_artists(shell, ui, scene, text_system, full, enter_t, time),
        Step::Tuning => draw_tuning(shell, ui, scene, text_system, full, step_elapsed, time),
        Step::Profile => draw_profile(shell, ui, scene, text_system, full, enter_t, time),
        Step::Ready => draw_ready(shell, ui, scene, text_system, full, step_elapsed, enter_t, time),
    }
}

fn draw_studio_bg(scene: &mut Scene, full: Rect) {
    scene.fill(full, 0.0, BG);
    let gap = 30.0;
    let dot = Color::WHITE.with_alpha(0.028);
    let mut y = 15.0;
    while y < full.h {
        let mut x = 15.0;
        while x < full.w {
            scene.fill(Rect::new(x, y, 2.0, 2.0), 1.0, dot);
            x += gap;
        }
        y += gap;
    }
}

fn header_bar<'a>(step_label: &'static str, step_num: usize, total: usize) -> El<'a> {
    let acc = crate::theme::accent();
    let mut dots = row().gap(6.0).align_center();
    for i in 1..=total {
        let active = i == step_num;
        let done = i < step_num;
        let w = if active { 24.0 } else { 7.0 };
        let col = if active {
            acc
        } else if done {
            acc.with_alpha(0.45)
        } else {
            Color::WHITE.with_alpha(0.14)
        };
        dots = dots.child(div().size(w, 6.0).radius(3.0).bg(col));
    }
    row()
        .w_full()
        .justify_between()
        .align_center()
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(icon("cadenza", 18.0, acc))
                .child(text("cadenza setup", font(13.0, TEXT_SECONDARY)))
                .child(text("/", font(12.0, TEXT_TERTIARY)))
                .child(text(step_label, bold(13.0, TEXT))),
        )
        .child(dots)
}

fn primary_cta<'a>(ui: &mut Ui, me: Id, label: &'static str, enabled: bool) -> El<'a> {
    let acc = crate::theme::accent();
    let h = if enabled { hover(ui, me) } else { 0.0 };
    let press = if enabled { bounce(ui, me, 1.02, 0.96) } else { 1.0 };
    let bg = if enabled { acc.lerp(Color::WHITE, 0.10 * h) } else { SURFACE_ELEVATED };
    let fg = if enabled { BG } else { TEXT_TERTIARY };
    row()
        .id(me)
        .h(44.0)
        .px(24.0)
        .gap(9.0)
        .radius(12.0)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(text(label, bold(13.0, fg).tracking(0.03)))
        .child(icon("arrowRight", 14.0, fg))
}

fn secondary_cta<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    row()
        .id(me)
        .h(44.0)
        .px(18.0)
        .radius(12.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.05 + 0.08 * h))
        .scale(press)
        .child(text(label, bold(13.0, TEXT_SECONDARY.lerp(TEXT, h))))
}

// ============================================================================
// 3D Orbital & Particle Projection Helpers (Shared by Splash & Feed Tuning)
// ============================================================================

fn project_orbit_3d(cx: f32, cy: f32, r: f32, theta: f32, pitch: f32, roll: f32) -> (f32, f32, f32, f32) {
    let x0 = theta.cos() * r;
    let y0 = theta.sin() * r;
    let y1 = y0 * pitch.cos();
    let z1 = y0 * pitch.sin();
    let x2 = x0 * roll.cos() - y1 * roll.sin();
    let y2 = x0 * roll.sin() + y1 * roll.cos();
    let focal = 560.0;
    let persp = (focal / (focal - z1)).clamp(0.65, 1.38);
    (cx + x2 * persp, cy + y2 * persp, z1, persp)
}

fn draw_orbit_ring_3d(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    r: f32,
    pitch: f32,
    roll: f32,
    color: Color,
    alpha: f32,
    front_half: bool,
) {
    let steps = 110;
    for i in 0..steps {
        let t = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let (sx, sy, z, persp) = project_orbit_3d(cx, cy, r, t, pitch, roll);
        if (z >= 0.0) != front_half {
            continue;
        }
        let depth_t = ((z / r.max(1.0)) * 0.5 + 0.5).clamp(0.0, 1.0);
        let dot = (1.35 + 1.05 * depth_t) * persp.clamp(0.8, 1.25);
        let a = alpha * (0.28 + 0.72 * depth_t);
        scene.fill(Rect::new(sx - dot * 0.5, sy - dot * 0.5, dot, dot), dot * 0.5, color.with_alpha(a));
    }
}

fn draw_particles_3d(
    scene: &mut Scene,
    cx: f32,
    cy: f32,
    min_r: f32,
    max_r: f32,
    count: usize,
    time: f32,
    acc: Color,
    alpha: f32,
    front_half: bool,
) {
    for i in 0..count {
        let f = i as f32;
        let h1 = ((f * 12.9898).sin() * 43758.5453).fract().abs();
        let h2 = ((f * 78.233 + 1.3).sin() * 29314.123).fract().abs();
        let h3 = ((f * 39.425 + 4.7).sin() * 19531.711).fract().abs();
        let h4 = ((f * 91.173 + 2.1).sin() * 14821.337).fract().abs();

        let r = min_r + h1 * (max_r - min_r);
        let pitch = 0.42 + h2 * 0.72;
        let roll = (h3 - 0.5) * 2.4;
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let speed = dir * (0.18 + h4 * 0.42);
        let theta = h1 * std::f32::consts::TAU + time * speed;

        let (sx, sy, z, persp) = project_orbit_3d(cx, cy, r, theta, pitch, roll);
        if (z >= 0.0) != front_half {
            continue;
        }
        let depth_t = ((z / max_r.max(1.0)) * 0.5 + 0.5).clamp(0.0, 1.0);
        let twinkle = 0.52 + 0.48 * (time * (1.8 + h2 * 3.0) + f * 1.7).sin();
        let is_spark = i % 3 == 0;
        let sz = (if is_spark { 2.4 + h3 * 2.2 } else { 1.4 + h3 * 1.5 }) * persp;
        let a = alpha * twinkle * (0.22 + 0.78 * depth_t);
        let col = if is_spark { acc } else { TEXT };

        if is_spark && depth_t > 0.45 {
            let halo = sz * 3.4;
            scene.soft(
                Rect::new(sx - halo * 0.5, sy - halo * 0.5, halo, halo),
                halo * 0.5,
                halo * 0.65,
                acc.with_alpha(a * 0.34),
            );
        }
        scene.fill(Rect::new(sx - sz * 0.5, sy - sz * 0.5, sz, sz), sz * 0.5, col.with_alpha(a));
    }
}

// ============================================================================
// Stage 1: Studio Splash ("Hey, how are you doing?" — 3D Gyroscopic Intro)
// ============================================================================

fn draw_splash(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, elapsed: f32, time: f32) {
    let acc = crate::theme::accent();
    let progress = (elapsed / SPLASH_SECS).clamp(0.0, 1.0);
    let fade_in = Curve::Ios.at((elapsed / 0.55).clamp(0.0, 1.0));
    let fade_out = if !shell.onboarding.pinned && elapsed > SPLASH_SECS - 0.35 {
        1.0 - ((elapsed - (SPLASH_SECS - 0.35)) / 0.35).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let alpha = fade_in * fade_out;

    // right-side 3D gyroscopic resonance emblem + stardust particles
    let cx = full.w * 0.69;
    let cy = full.h * 0.50;
    let glow_r = 235.0 + 16.0 * (time * 2.1).sin();
    scene.soft(Rect::new(cx - glow_r, cy - glow_r, glow_r * 2.0, glow_r * 2.0), glow_r, 110.0, acc.with_alpha(0.13 * alpha));

    let rings: [(f32, f32, f32, f32, Color); 3] = [
        (118.0, 0.96, -0.34 + (time * 0.14).sin() * 0.08, 0.92, acc),
        (158.0, 1.04, 0.42 + (time * 0.11).cos() * 0.08, -0.68, Color::WHITE),
        (198.0, 0.88, -0.78 + (time * 0.09).sin() * 0.06, 0.52, acc.lerp(Color::WHITE, 0.45)),
    ];

    // back-half 3D particles & orbital rings
    draw_particles_3d(scene, cx, cy, 80.0, 260.0, 42, time, acc, 0.82 * alpha, false);
    for &(r, pitch, roll, _, col) in &rings {
        draw_orbit_ring_3d(scene, cx, cy, r, pitch, roll, col, 0.24 * alpha, false);
    }

    // back-half orbiting energy beads
    for (i, &(r, pitch, roll, speed, col)) in rings.iter().enumerate() {
        for b in 0..2 {
            let theta = time * speed + i as f32 * 2.1 + b as f32 * std::f32::consts::PI;
            let (sx, sy, z, persp) = project_orbit_3d(cx, cy, r, theta, pitch, roll);
            if z < 0.0 {
                let d = (6.0 - i as f32 * 0.8) * persp;
                scene.fill(Rect::new(sx - d * 0.5, sy - d * 0.5, d, d), d * 0.5, col.with_alpha(0.45 * alpha));
            }
        }
    }

    // center rounded-square studio deck emblem
    let box_s = 124.0 + 3.0 * (time * 2.6).sin();
    let box_rect = Rect::new(cx - box_s * 0.5, cy - box_s * 0.5, box_s, box_s);
    scene.soft(box_rect.outset(18.0), 36.0, 32.0, acc.with_alpha(0.18 * alpha));
    scene.fill(box_rect, 30.0, PANEL);
    scene.stroke(box_rect, 30.0, 1.3, Color::WHITE.with_alpha(0.14 * alpha));

    let bar_w = 6.5;
    let bar_gap = 13.5;
    let base_h = [20.0f32, 38.0, 56.0, 38.0, 20.0];
    for i in 0..5 {
        let phase = time * 4.8 + i as f32 * 0.82;
        let bh = (base_h[i] * (0.60 + 0.40 * phase.sin().abs())).max(10.0);
        let bx = cx + (i as f32 - 2.0) * bar_gap - bar_w * 0.5;
        let by = cy - bh * 0.5;
        let col = if i == 2 { acc } else { TEXT };
        scene.fill(Rect::new(bx, by, bar_w, bh), bar_w * 0.5, col.with_alpha(alpha));
    }

    // front-half 3D orbital rings, glowing energy beads + comet tails, and foreground particles
    for (i, &(r, pitch, roll, speed, col)) in rings.iter().enumerate() {
        draw_orbit_ring_3d(scene, cx, cy, r, pitch, roll, col, 0.34 * alpha, true);
        for b in 0..2 {
            let theta = time * speed + i as f32 * 2.1 + b as f32 * std::f32::consts::PI;
            let (sx, sy, z, persp) = project_orbit_3d(cx, cy, r, theta, pitch, roll);
            if z >= 0.0 {
                // short luminous trail behind the bead
                for t_i in 1..=4 {
                    let ta = theta - speed.signum() * t_i as f32 * 0.09;
                    let (tx, ty, _, tp) = project_orbit_3d(cx, cy, r, ta, pitch, roll);
                    let td = (4.6 - t_i as f32 * 0.85) * tp;
                    scene.fill(Rect::new(tx - td * 0.5, ty - td * 0.5, td, td), td * 0.5, col.with_alpha((0.55 - t_i as f32 * 0.11) * alpha));
                }
                let d = (6.8 - i as f32 * 0.8) * persp;
                let halo = d * 3.2;
                scene.soft(Rect::new(sx - halo * 0.5, sy - halo * 0.5, halo, halo), halo * 0.5, halo * 0.6, col.with_alpha(0.35 * alpha));
                scene.fill(Rect::new(sx - d * 0.5, sy - d * 0.5, d, d), d * 0.5, col.with_alpha(0.95 * alpha));
            }
        }
    }
    draw_particles_3d(scene, cx, cy, 80.0, 260.0, 42, time, acc, 0.92 * alpha, true);

    let status_line = if progress < 0.34 {
        "Starting Cadenza audio engine..."
    } else if progress < 0.68 {
        "Tuning acoustics & visual workspace..."
    } else {
        "Ready to personalize..."
    };

    let left_col = col()
        .w_full()
        .h_full()
        .justify_center()
        .pad(0.0, full.w * 0.46, 0.0, (full.w * 0.09).clamp(48.0, 120.0))
        .opacity(alpha)
        .offset(0.0, 18.0 * (1.0 - fade_in))
        .child(
            row()
                .size(50.0, 50.0)
                .radius(14.0)
                .center()
                .bg(acc.with_alpha(0.14))
                .margin(0.0, 0.0, 20.0, 0.0)
                .child(icon("cadenza", 26.0, acc)),
        )
        .child(text("Hey, how are you doing?", bold(40.0, TEXT).tracking(-0.035)))
        .child(text(status_line, font(14.5, TEXT_SECONDARY)).margin(10.0, 0.0, 26.0, 0.0))
        .child(
            div()
                .w(240.0)
                .h(5.0)
                .radius(2.5)
                .bg(Color::WHITE.with_alpha(0.09))
                .clip()
                .child(div().w_pct(progress).h_full().radius(2.5).bg(acc)),
        );

    ui.render(scene, text_system, left_col, full);
}

// ============================================================================
// Stage 2: Player Preferences (Clean Studio Layout)
// ============================================================================

fn draw_preferences(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, enter_t: f32, time: f32) {
    let mut dirty = false;
    let acc = crate::theme::accent();

    let square = square_player(&shell.settings);
    let transition = pref_str(&shell.settings, &["playback", "transition"], "gapless").to_string();
    let vid_q = video_quality_pref(&shell.settings);
    let vid_cc = video_captions_enabled(&shell.settings);
    let norm = shell.settings.normalize_volume;
    let anim_cov = pref_bool(&shell.settings, &["nowPlaying", "animatedCovers"], true);
    let liquid = liquid_glass_enabled(&shell.settings);
    let telemetry = super::settings_prefs::telemetry_enabled(&shell.settings);

    if ui.clicked(id("ob-pref-edge")) && square {
        set_pref(&mut shell.settings, &["nowPlaying", "playerStyle"], json!("edge"));
        dirty = true;
    }
    if ui.clicked(id("ob-pref-square")) && !square {
        set_pref(&mut shell.settings, &["nowPlaying", "playerStyle"], json!("square"));
        dirty = true;
    }
    let trans_opts = [
        ("gapless", "Gapless"),
        ("crossfade", "Crossfade"),
        ("quick", "Quick Mix"),
        ("smooth", "Smooth Fade"),
        ("vinyl", "Vinyl Cut"),
    ];
    for (i, (key, _)) in trans_opts.iter().enumerate() {
        if ui.clicked(id_at("ob-pref-tr", i)) && transition != *key {
            set_pref(&mut shell.settings, &["playback", "transition"], json!(key));
            dirty = true;
        }
    }
    let qual_opts = [(480u32, "480p"), (720, "720p HD"), (1080, "1080p HD")];
    for (i, (qh, _)) in qual_opts.iter().enumerate() {
        if ui.clicked(id_at("ob-pref-vq", i)) && vid_q != *qh {
            set_pref(&mut shell.settings, &["nowPlaying", "videoQuality"], json!(*qh));
            shell.video_quality = *qh;
            dirty = true;
        }
    }
    if ui.clicked(id("ob-pref-cc")) {
        set_pref(&mut shell.settings, &["nowPlaying", "videoCaptions"], json!(!vid_cc));
        shell.video_captions = !vid_cc;
        dirty = true;
    }
    if ui.clicked(id("ob-pref-norm")) {
        shell.settings.normalize_volume = !norm;
        dirty = true;
    }
    if ui.clicked(id("ob-pref-cov")) {
        set_pref(&mut shell.settings, &["nowPlaying", "animatedCovers"], json!(!anim_cov));
        dirty = true;
    }
    if ui.clicked(id("ob-pref-glass")) {
        set_pref(&mut shell.settings, &["experimental", "liquidGlass"], json!(!liquid));
        crate::theme::LIQUID_GLASS.store(!liquid, std::sync::atomic::Ordering::Relaxed);
        dirty = true;
    }
    if ui.clicked(id("ob-pref-telemetry")) {
        let next = !telemetry;
        set_pref(&mut shell.settings, &["telemetry", "enabled"], json!(next));
        if next {
            super::settings_prefs::ensure_telemetry_install_id(&mut shell.settings);
        }
        dirty = true;
    }
    if dirty {
        shell.apply_settings();
        shell.backend.update_settings(shell.settings.clone());
    }

    if ui.clicked(id("ob-pref-next")) || ui.clicked(id("ob-pref-skip")) {
        shell.onboarding.go(Step::Genres, time);
        return;
    }

    let style_card = |ui: &mut Ui, me: Id, title: &'static str, sub: &'static str, is_square: bool, active: bool| {
        let h = hover(ui, me);
        let preview = paint(move |p: &mut Painter<'_>, r: Rect| {
            p.scene.fill(r, 8.0, BG);
            if is_square {
                let sq = r.h * 0.56;
                p.scene.fill(Rect::new(r.x + 12.0, r.y + 8.0, sq, sq), 4.0, if active { acc.with_alpha(0.85) } else { Color::WHITE.with_alpha(0.28) });
                p.scene.fill(Rect::new(r.x + 12.0, r.y + sq + 12.0, sq, 3.0), 1.5, Color::WHITE.with_alpha(0.35));
            } else {
                p.scene.fill(Rect::new(r.x, r.y, r.w * 0.48, r.h), 8.0, if active { acc.with_alpha(0.75) } else { Color::WHITE.with_alpha(0.22) });
            }
            for k in 0..3 {
                let lx = r.x + r.w * 0.56;
                let lw = (r.w * 0.34) * [1.0, 0.78, 0.62][k];
                p.scene.fill(Rect::new(lx, r.y + 12.0 + k as f32 * 9.0, lw, 4.0), 2.0, Color::WHITE.with_alpha(if k == 0 { 0.8 } else { 0.28 }));
            }
        })
        .size(84.0, 50.0)
        .no_shrink();

        row()
            .id(me)
            .grow(1.0)
            .min_w(0.0)
            .p(14.0)
            .gap(14.0)
            .radius(14.0)
            .align_center()
            .bg(if active { acc.with_alpha(0.14) } else { PANEL.lerp(SURFACE_ELEVATED, 0.4 + 0.6 * h) })
            .child(preview)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(text(title, bold(14.5, if active { acc } else { TEXT })))
                    .child(text(sub, font(12.0, TEXT_SECONDARY))),
            )
            .child_if(active, || {
                row().size(22.0, 22.0).radius(7.0).center().bg(acc).child(icon("check", 12.0, BG))
            })
    };

    let seg_btn = |ui: &mut Ui, me: Id, label: &'static str, active: bool| {
        let h = hover(ui, me);
        row()
            .id(me)
            .h(34.0)
            .px(14.0)
            .radius(9.0)
            .center()
            .no_shrink()
            .bg(if active { acc } else { Color::WHITE.with_alpha(0.06 * h) })
            .child(text(label, bold(12.5, if active { BG } else { TEXT_SECONDARY.lerp(TEXT, h) })))
    };

    let mobile_pref = shell.phone || full.w < 560.0;
    let toggle_card = |ui: &mut Ui, me: Id, glyph: &'static str, title: &'static str, sub: &'static str, on: bool| {
        let h = hover(ui, me);
        let mut r = row().id(me);
        r = if mobile_pref { r.w_full() } else { r.w(0.0).grow(1.0).min_w(0.0) };
        r.p(14.0)
            .gap(12.0)
            .radius(14.0)
            .align_center()
            .bg(PANEL.lerp(SURFACE_ELEVATED, 0.45 + 0.55 * h))
            .child(row().size(36.0, 36.0).radius(10.0).center().no_shrink().bg(acc.with_alpha(0.13)).child(icon(glyph, 16.0, acc)))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(title, bold(13.5, TEXT).lines(1)))
                    .child(text(sub, font(11.5, TEXT_SECONDARY).lines(1))),
            )
            .child(toggle_switch(ui, crate::ui::sub(me, 1), on))
    };

    let mut trans_bar = row().p(4.0).gap(4.0).radius(12.0).bg(PANEL).wrap();
    for (i, (key, label)) in trans_opts.iter().enumerate() {
        trans_bar = trans_bar.child(seg_btn(ui, id_at("ob-pref-tr", i), label, transition == *key));
    }

    let mut qual_bar = row().p(4.0).gap(4.0).radius(12.0).bg(PANEL);
    for (i, (qh, label)) in qual_opts.iter().enumerate() {
        qual_bar = qual_bar.child(seg_btn(ui, id_at("ob-pref-vq", i), label, vid_q == *qh));
    }

    let mobile = shell.phone || full.w < 560.0;
    let px = if mobile { 18.0 } else { (full.w * 0.08).clamp(36.0, 96.0) };
    let top_p = if mobile { shell.insets.top + 14.0 } else { 44.0 };
    let bot_p = if mobile { shell.insets.bottom + 18.0 } else { 34.0 };

    let mut content = col()
        .w_full()
        .max_w(880.0)
        .gap(if mobile { 14.0 } else { 16.0 })
        .child(
            col()
                .gap(4.0)
                .child(text("Set up your player", bold(if mobile { 25.0 } else { 32.0 }, TEXT).tracking(-0.03)))
                .child(text("Pick how Cadenza looks and transitions between tracks. Everything can be changed later in Settings.", font(if mobile { 13.0 } else { 14.0 }, TEXT_SECONDARY))),
        );

    if !mobile {
        content = content.child(
            col()
                .w_full()
                .gap(8.0)
                .child(text("FULL-SCREEN PLAYER", bold(11.0, TEXT_TERTIARY).tracking(0.08)))
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .child(style_card(ui, id("ob-pref-edge"), "Edge-to-Edge", "Full-bleed artwork melting into lyrics", false, !square))
                        .child(style_card(ui, id("ob-pref-square"), "Square Card", "Centered album cover with clean lyrics", true, square)),
                ),
        );
    }

    let trans_col = col()
        .gap(8.0)
        .child(text("TRACK TRANSITIONS", bold(11.0, TEXT_TERTIARY).tracking(0.08)))
        .child(trans_bar);
    let qual_col = col()
        .gap(8.0)
        .child(text("MUSIC VIDEO QUALITY", bold(11.0, TEXT_TERTIARY).tracking(0.08)))
        .child(qual_bar);
    content = if mobile {
        content.child(trans_col).child(qual_col)
    } else {
        content.child(row().w_full().gap(16.0).align_start().child(trans_col).child(qual_col))
    };

    let experience = if mobile {
        col()
            .w_full()
            .gap(8.0)
            .child(text("EXPERIENCE", bold(11.0, TEXT_TERTIARY).tracking(0.08)))
            .child(toggle_card(ui, id("ob-pref-cc"), "lyrics", "Karaoke Captions", "Synced subtitles on videos", vid_cc))
            .child(toggle_card(ui, id("ob-pref-norm"), "volume", "Even out songs", "Match track loudness", norm))
            .child(toggle_card(ui, id("ob-pref-cov"), "album", "Animated covers", "Motion artwork in player", anim_cov))
            .child(toggle_card(ui, id("ob-pref-glass"), "sparkles", "Liquid Glass", "Transparent glass surfaces", liquid))
            .child(toggle_card(
                ui,
                id("ob-pref-telemetry"),
                "chart",
                "Anonymized Telemetry (Opt-In)",
                "Helps improve music recommendations (off by default)",
                telemetry,
            ))
    } else {
        col()
            .w_full()
            .gap(8.0)
            .child(text("EXPERIENCE", bold(11.0, TEXT_TERTIARY).tracking(0.08)))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(toggle_card(ui, id("ob-pref-cc"), "lyrics", "Karaoke Captions", "Synced subtitles on videos", vid_cc))
                    .child(toggle_card(ui, id("ob-pref-norm"), "volume", "Even out songs", "Match track loudness", norm)),
            )
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(toggle_card(ui, id("ob-pref-cov"), "album", "Animated covers", "Motion artwork in player", anim_cov))
                    .child(toggle_card(ui, id("ob-pref-glass"), "sparkles", "Liquid Glass", "Transparent glass surfaces", liquid)),
            )
            .child(row().w_full().child(toggle_card(
                ui,
                id("ob-pref-telemetry"),
                "chart",
                "Anonymized Telemetry (Opt-In)",
                "Helps Cadenza deliver far better music recommendations (off by default)",
                telemetry,
            )))
    };
    content = content.child(experience);

    let footer = row()
        .w_full()
        .justify_between()
        .align_center()
        .margin(10.0, 0.0, 0.0, 0.0)
        .child(secondary_cta(ui, id("ob-pref-skip"), "Skip"))
        .child(primary_cta(ui, id("ob-pref-next"), "CONTINUE", true));

    let middle = if mobile {
        col().scroll_y(id("ob-pref-scroll")).w_full().grow(1.0).min_h(0.0).py(12.0).child(content)
    } else {
        col().w_full().grow(1.0).justify_center().child(content)
    };

    let page = col()
        .w_full()
        .h_full()
        .justify_between()
        .pad(top_p, px, bot_p, px)
        .opacity(enter_t)
        .offset(0.0, 14.0 * (1.0 - enter_t))
        .child(header_bar("Player Preferences", 1, 5))
        .child(middle)
        .child(footer);

    ui.render(scene, text_system, page, full);
}

// ============================================================================
// Stage 3: Preferred Genres (Square artist covers inside each genre card)
// ============================================================================

fn draw_genres(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, enter_t: f32, time: f32) {
    let acc = crate::theme::accent();
    if ui.clicked(id("ob-gen-back")) {
        shell.onboarding.go(Step::Preferences, time);
        return;
    }
    if ui.clicked(id("ob-gen-skip")) || ui.clicked(id("ob-gen-next")) {
        shell.onboarding.go(Step::Artists, time);
        return;
    }

    for (i, &(g, _, _)) in GENRES.iter().enumerate() {
        if ui.clicked(id_at("ob-genre", i)) {
            if let Some(pos) = shell.onboarding.picked_genres.iter().position(|x| x.eq_ignore_ascii_case(g)) {
                shell.onboarding.picked_genres.remove(pos);
            } else {
                shell.onboarding.picked_genres.push(g.to_string());
            }
        }
    }

    let mobile = shell.phone || full.w < 560.0;
    let px = if mobile { 18.0 } else { (full.w * 0.08).clamp(36.0, 96.0) };
    let top_p = if mobile { shell.insets.top + 14.0 } else { 44.0 };
    let bot_p = if mobile { shell.insets.bottom + 18.0 } else { 34.0 };
    let card_w = if mobile { ((full.w - px * 2.0 - 10.0) * 0.5).max(140.0) } else { 164.0 };
    let scale = scene.scale();
    let mut genre_grid = row().w_full().wrap().gap(10.0);
    for (i, &(g, top_hex, bot_hex)) in GENRES.iter().enumerate() {
        let me = id_at("ob-genre", i);
        let picked = shell.onboarding.picked_genres.iter().any(|x| x.eq_ignore_ascii_case(g));
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.025, 0.96);
        let c1 = Color::hex(top_hex);
        let c2 = Color::hex(bot_hex);
        let cover_tex = shell
            .onboarding
            .genre_thumbs
            .get(&g.to_lowercase())
            .and_then(|url| shell.images.get(&shell.backend, url, 72.0, 72.0, scale));

        let cover_el = match cover_tex {
            Some(tex) => image(tex).size(58.0, 58.0).radius(10.0).shadow(4.0, 12.0, Color::BLACK.with_alpha(0.38)),
            None => row()
                .size(58.0, 58.0)
                .radius(10.0)
                .center()
                .bg(Color::BLACK.with_alpha(0.22))
                .child(icon("music", 20.0, Color::WHITE.with_alpha(0.55))),
        };

        let card = row()
            .id(me)
            .size(card_w, if mobile { 74.0 } else { 84.0 })
            .px(12.0)
            .gap(10.0)
            .radius(14.0)
            .align_center()
            .justify_between()
            .no_shrink()
            .clip()
            .bg_vertical(
                c1.with_alpha(if picked { 0.92 } else { 0.56 + 0.18 * h }),
                c2.with_alpha(if picked { 0.96 } else { 0.74 + 0.14 * h }),
            )
            .stroke(if picked { 2.0 } else { 0.0 }, if picked { Color::WHITE } else { Color::TRANSPARENT })
            .scale(press)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .justify_between()
                    .py(11.0)
                    .child(
                        row()
                            .size(20.0, 20.0)
                            .radius(6.0)
                            .center()
                            .bg(if picked { Color::WHITE } else { Color::BLACK.with_alpha(0.20) })
                            .child(icon(if picked { "check" } else { "music" }, 11.0, if picked { BG } else { Color::WHITE.with_alpha(0.7) })),
                    )
                    .child(text(g, bold(14.5, Color::WHITE).tracking(-0.01).lines(1))),
            )
            .child(cover_el);
        genre_grid = genre_grid.child(card);
    }

    let content = col()
        .w_full()
        .max_w(880.0)
        .gap(16.0)
        .child(
            col()
                .gap(4.0)
                .child(text("Pick your favorite genres", bold(if mobile { 25.0 } else { 32.0 }, TEXT).tracking(-0.03)))
                .child(text("Select as many genres as you enjoy — Cadenza will tailor your Home feed around them.", font(if mobile { 13.0 } else { 14.0 }, TEXT_SECONDARY))),
        )
        .child(genre_grid);

    let footer = row()
        .w_full()
        .justify_between()
        .align_center()
        .margin(10.0, 0.0, 0.0, 0.0)
        .child(
            row()
                .gap(10.0)
                .child(secondary_cta(ui, id("ob-gen-back"), "Back"))
                .child(secondary_cta(ui, id("ob-gen-skip"), "Skip")),
        )
        .child(primary_cta(ui, id("ob-gen-next"), "CONTINUE", true));

    let middle = if mobile {
        col().scroll_y(id("ob-gen-scroll")).w_full().grow(1.0).min_h(0.0).py(12.0).child(content)
    } else {
        col().w_full().grow(1.0).justify_center().child(content)
    };

    let page = col()
        .w_full()
        .h_full()
        .justify_between()
        .pad(top_p, px, bot_p, px)
        .opacity(enter_t)
        .offset(0.0, 14.0 * (1.0 - enter_t))
        .child(header_bar("Preferred Genres", 2, 5))
        .child(middle)
        .child(footer);

    ui.render(scene, text_system, page, full);
    let _ = acc;
}

// ============================================================================
// Stage 4: Preferred Artists (Squared Portrait Cards + Live Search)
// ============================================================================

fn draw_artists(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, enter_t: f32, time: f32) {
    let acc = crate::theme::accent();
    if ui.clicked(id("ob-art-back")) {
        shell.onboarding.go(Step::Genres, time);
        return;
    }
    if ui.clicked(id("ob-art-skip")) {
        if !shell.onboarding.picked_genres.is_empty() {
            let genres = shell.onboarding.picked_genres.clone();
            set_pref(&mut shell.settings, &["taste", "genres"], json!(genres));
            shell.backend.update_settings(shell.settings.clone());
            shell.onboarding.taste_seeded = false;
            shell.backend.seed_taste(genres, Vec::new(), shell.settings.hide_explicit);
            shell.onboarding.go(Step::Tuning, time);
        } else {
            shell.onboarding.go(Step::Profile, time);
        }
        return;
    }

    for i in 0..shell.onboarding.picked_artists.len() {
        if ui.clicked(id_at("ob-art-rm", i)) {
            shell.onboarding.picked_artists.remove(i);
            break;
        }
    }

    let (search_field, edited, submitted) = text_field(
        ui,
        id("ob-artist-search"),
        &mut shell.onboarding.artist_query,
        TextFieldOpts {
            placeholder: "Search any artist...",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            radius: 11.0,
            ..TextFieldOpts::default()
        },
    );
    let q_trim = shell.onboarding.artist_query.trim().to_string();
    let can_add_typed = !q_trim.is_empty()
        && !shell
            .onboarding
            .picked_artists
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&q_trim));
    if (submitted || ui.clicked(id("ob-artist-add-typed"))) && can_add_typed {
        shell.onboarding.picked_artists.push(q_trim.clone());
        let mut followed = followed_artists(&shell.settings);
        if !followed.iter().any(|x| x.eq_ignore_ascii_case(&q_trim)) {
            followed.insert(0, q_trim.clone());
            set_followed_artists(&mut shell.settings, followed);
            shell.backend.update_settings(shell.settings.clone());
        }
        shell.onboarding.artist_query.clear();
        shell.onboarding.last_artist_query.clear();
        shell.onboarding.artist_results.clear();
    } else if (edited || submitted) && q_trim.len() >= 2 && q_trim != shell.onboarding.last_artist_query {
        shell.onboarding.last_artist_query = q_trim.clone();
        shell.backend.onboarding_artist_search(q_trim.clone());
    } else if q_trim.is_empty() {
        shell.onboarding.last_artist_query.clear();
        shell.onboarding.artist_results.clear();
    }

    let q_trim = shell.onboarding.artist_query.trim().to_string();
    let candidates: Vec<(String, String)> = if !q_trim.is_empty() && !shell.onboarding.artist_results.is_empty() {
        shell.onboarding.artist_results.clone()
    } else if !q_trim.is_empty() {
        let mut filtered: Vec<(String, String)> = shell
            .onboarding
            .starter_artists
            .iter()
            .filter(|(a, _)| a.to_lowercase().contains(&q_trim.to_lowercase()))
            .cloned()
            .collect();
        if filtered.is_empty() {
            filtered.push((q_trim.clone(), String::new()));
        }
        filtered
    } else if !shell.onboarding.starter_artists.is_empty() {
        shell.onboarding.starter_artists.clone()
    } else {
        STARTER_ARTISTS.iter().map(|s| ((*s).to_string(), String::new())).collect()
    };

    for (i, (name, thumb)) in candidates.iter().enumerate() {
        if ui.clicked(id_at("ob-artist-opt", i)) {
            if let Some(pos) = shell.onboarding.picked_artists.iter().position(|x| x.eq_ignore_ascii_case(name)) {
                shell.onboarding.picked_artists.remove(pos);
            } else {
                shell.onboarding.picked_artists.push(name.clone());
                if !thumb.is_empty() {
                    shell.onboarding.artist_thumbs.insert(name.to_lowercase(), thumb.clone());
                }
            }
        }
    }

    let has_any = !shell.onboarding.picked_genres.is_empty() || !shell.onboarding.picked_artists.is_empty();
    if ui.clicked(id("ob-art-next")) {
        if has_any {
            let genres = shell.onboarding.picked_genres.clone();
            let artists = shell.onboarding.picked_artists.clone();
            set_pref(&mut shell.settings, &["taste", "genres"], json!(genres));
            set_pref(&mut shell.settings, &["taste", "artists"], json!(artists));
            let mut merged_followed = followed_artists(&shell.settings);
            for a in &artists {
                if !merged_followed.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                    merged_followed.push(a.clone());
                }
            }
            set_followed_artists(&mut shell.settings, merged_followed);
            shell.backend.update_settings(shell.settings.clone());
            shell.onboarding.taste_seeded = false;
            shell.backend.seed_taste(genres, artists, shell.settings.hide_explicit);
            shell.onboarding.go(Step::Tuning, time);
        } else {
            shell.onboarding.go(Step::Profile, time);
        }
        return;
    }

    let scale = scene.scale();
    let mut artist_grid = row().w_full().wrap().gap(12.0);
    for (i, (name, thumb_url)) in candidates.iter().take(12).enumerate() {
        let me = id_at("ob-artist-opt", i);
        let picked = shell.onboarding.picked_artists.iter().any(|x| x.eq_ignore_ascii_case(name));
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.025, 0.96);
        let url_lookup = if !thumb_url.is_empty() {
            Some(thumb_url.as_str())
        } else {
            shell.onboarding.artist_thumbs.get(&name.to_lowercase()).map(String::as_str)
        };
        let img = url_lookup.and_then(|u| shell.images.get(&shell.backend, u, 108.0, 108.0, scale));
        let initial = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "A".into());
        let portrait = match img {
            Some(tex) => image(tex).size(92.0, 92.0).radius(14.0),
            None => row()
                .size(92.0, 92.0)
                .radius(14.0)
                .center()
                .bg(SURFACE_ELEVATED)
                .child(text(initial, bold(26.0, TEXT_SECONDARY))),
        };
        let card = col()
            .id(me)
            .w(134.0)
            .p(11.0)
            .gap(9.0)
            .radius(15.0)
            .align_center()
            .no_shrink()
            .bg(if picked { acc.with_alpha(0.16) } else { PANEL.lerp(SURFACE_ELEVATED, 0.45 + 0.55 * h) })
            .scale(press)
            .child(
                div()
                    .size(92.0, 92.0)
                    .radius(14.0)
                    .clip()
                    .child(portrait)
                    .child_if(picked, || {
                        row()
                            .size(22.0, 22.0)
                            .radius(7.0)
                            .center()
                            .bg(acc)
                            .child(icon("check", 12.0, BG))
                            .absolute(Some(6.0), Some(6.0), None, None)
                    }),
            )
            .child(text(name.clone(), bold(12.5, if picked { TEXT } else { TEXT_SECONDARY }).align(Align::Center).lines(1)));
        artist_grid = artist_grid.child(card);
    }

    let mut picked_strip = row().w_full().wrap().gap(6.0);
    for (i, name) in shell.onboarding.picked_artists.iter().enumerate() {
        let me = id_at("ob-art-rm", i);
        let h = hover(ui, me);
        picked_strip = picked_strip.child(
            row()
                .id(me)
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .radius(8.0)
                .align_center()
                .no_shrink()
                .bg(acc.with_alpha(0.16 + 0.08 * h))
                .child(text(name.clone(), bold(12.0, acc)))
                .child(icon("close", 10.0, acc)),
        );
    }

    let mobile = shell.phone || full.w < 560.0;
    let px = if mobile { 18.0 } else { (full.w * 0.08).clamp(36.0, 96.0) };
    let top_p = if mobile { shell.insets.top + 14.0 } else { 44.0 };
    let bot_p = if mobile { shell.insets.bottom + 18.0 } else { 34.0 };
    let add_typed_btn = (!q_trim.is_empty()
        && !shell
            .onboarding
            .picked_artists
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&q_trim)))
    .then(|| {
        let me = id("ob-artist-add-typed");
        let h = hover(ui, me);
        let p = bounce(ui, me, 1.03, 0.96);
        row()
            .id(me)
            .h(40.0)
            .px(14.0)
            .gap(6.0)
            .radius(11.0)
            .center()
            .no_shrink()
            .bg(acc.with_alpha(0.18 + 0.10 * h))
            .stroke(1.0, acc.with_alpha(0.55 + 0.25 * h))
            .scale(p)
            .child(icon("plus", 13.0, acc))
            .child(text(format!("Add \u{201c}{q_trim}\u{201d}"), bold(12.5, TEXT).lines(1)))
    });
    let search_bar = row()
        .w_full()
        .gap(10.0)
        .align_center()
        .child(div().w_full().max_w(400.0).child(search_field))
        .child_opt(add_typed_btn);
    let mut content = col()
        .w_full()
        .max_w(880.0)
        .gap(13.0)
        .child(
            col()
                .gap(4.0)
                .child(text("Choose artists you love", bold(if mobile { 25.0 } else { 32.0 }, TEXT).tracking(-0.03)))
                .child(text("Pick any artists you listen to — search for anyone and add them directly to your taste & followed artists.", font(if mobile { 13.0 } else { 14.0 }, TEXT_SECONDARY))),
        )
        .child(search_bar);
    if !shell.onboarding.picked_artists.is_empty() {
        content = content.child(picked_strip);
    }
    content = content.child(artist_grid);

    let footer = row()
        .w_full()
        .justify_between()
        .align_center()
        .margin(10.0, 0.0, 0.0, 0.0)
        .child(
            row()
                .gap(10.0)
                .child(secondary_cta(ui, id("ob-art-back"), "Back"))
                .child(secondary_cta(ui, id("ob-art-skip"), "Skip")),
        )
        .child(primary_cta(ui, id("ob-art-next"), if has_any { "BUILD MY FEED" } else { "CONTINUE" }, true));

    let middle = if mobile {
        col().scroll_y(id("ob-art-scroll")).w_full().grow(1.0).min_h(0.0).py(12.0).child(content)
    } else {
        col().w_full().grow(1.0).justify_center().child(content)
    };

    let page = col()
        .w_full()
        .h_full()
        .justify_between()
        .pad(top_p, px, bot_p, px)
        .opacity(enter_t)
        .offset(0.0, 14.0 * (1.0 - enter_t))
        .child(header_bar("Preferred Artists", 3, 5))
        .child(middle)
        .child(footer);

    ui.render(scene, text_system, page, full);
}

// ============================================================================
// Stage 5: 3D Orbital Feed Tuning (Tilted 3D Rings, Depth-Sorted Covers & Particles)
// ============================================================================

struct OrbitCard {
    x: f32,
    y: f32,
    z: f32,
    persp: f32,
    size: f32,
    radius: f32,
    ring_r: f32,
    theta: f32,
    pitch: f32,
    roll: f32,
    trail_dir: f32,
    tint: Color,
    border: Color,
    tex: Option<ImageId>,
}

fn draw_orbit_card(scene: &mut Scene, cx: f32, cy: f32, card: &OrbitCard, fade: f32) {
    let depth_t = ((card.z / card.ring_r.max(1.0)) * 0.5 + 0.5).clamp(0.0, 1.0);
    let node_alpha = fade * (0.50 + 0.50 * depth_t);

    // 3D curved comet trail behind the orbiting cover
    for t_i in 1..=5 {
        let ta = card.theta - card.trail_dir * t_i as f32 * 0.11;
        let (tx, ty, _, tp) = project_orbit_3d(cx, cy, card.ring_r, ta, card.pitch, card.roll);
        let td = (4.6 - t_i as f32 * 0.72) * tp;
        scene.fill(
            Rect::new(tx - td * 0.5, ty - td * 0.5, td, td),
            td * 0.5,
            card.border.with_alpha((0.46 - t_i as f32 * 0.08) * node_alpha),
        );
    }

    let sz = card.size * card.persp;
    let rad = card.radius * card.persp;
    let rect = Rect::new(card.x - sz * 0.5, card.y - sz * 0.5, sz, sz);
    if depth_t > 0.55 {
        scene.soft(rect.outset(8.0), rad + 6.0, 18.0, card.border.with_alpha(0.22 * node_alpha));
    }
    scene.fill(rect, rad, card.tint.with_alpha(0.92 * node_alpha));
    if let Some(img) = card.tex {
        scene.image(img, rect, rad, node_alpha);
    }
    scene.stroke(rect, rad, 1.4, card.border.with_alpha((0.35 + 0.45 * depth_t) * fade));
}

fn draw_tuning(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, elapsed: f32, time: f32) {
    let acc = crate::theme::accent();
    let fade = Curve::Ios.at((elapsed / 0.45).clamp(0.0, 1.0));
    let scale = scene.scale();

    let cx = full.w * 0.5;
    let cy = full.h * 0.43;

    // dual intersecting 3D orbital planes (tilted toward the viewer with subtle precession)
    let r_inner = 128.0_f32;
    let pitch_inner = 0.98_f32;
    let roll_inner = -0.24_f32 + (time * 0.16).sin() * 0.05;

    let r_outer = 212.0_f32;
    let pitch_outer = 0.92_f32;
    let roll_outer = 0.30_f32 + (time * 0.12).cos() * 0.05;

    // soft ambient studio glow
    let glow = 240.0 + 16.0 * (time * 2.0).sin();
    scene.soft(Rect::new(cx - glow, cy - glow, glow * 2.0, glow * 2.0), glow, 105.0, acc.with_alpha(0.13 * fade));

    // resolve textures for orbiting genres & artists before painting
    let mut cards: Vec<OrbitCard> = Vec::new();

    let genre_picks: Vec<(String, Color, Option<ImageId>)> = shell
        .onboarding
        .picked_genres
        .iter()
        .take(6)
        .map(|g| {
            let c = GENRES
                .iter()
                .find(|(name, _, _)| name.eq_ignore_ascii_case(g))
                .map(|(_, h, _)| Color::hex(*h))
                .unwrap_or(acc);
            let tex = shell
                .onboarding
                .genre_thumbs
                .get(&g.to_lowercase())
                .and_then(|u| shell.images.get(&shell.backend, u, 64.0, 64.0, scale));
            (g.clone(), c, tex)
        })
        .collect();

    let g_count = genre_picks.len().max(1);
    for (i, (_, col, tex)) in genre_picks.into_iter().enumerate() {
        let theta = time * 0.80 + (i as f32 / g_count as f32) * std::f32::consts::TAU;
        let (x, y, z, persp) = project_orbit_3d(cx, cy, r_inner, theta, pitch_inner, roll_inner);
        cards.push(OrbitCard {
            x,
            y,
            z,
            persp,
            size: 42.0,
            radius: 11.0,
            ring_r: r_inner,
            theta,
            pitch: pitch_inner,
            roll: roll_inner,
            trail_dir: 1.0,
            tint: col,
            border: col.lerp(Color::WHITE, 0.35),
            tex,
        });
    }

    let artist_picks: Vec<(String, Option<ImageId>)> = shell
        .onboarding
        .picked_artists
        .iter()
        .take(8)
        .map(|a| {
            let tex = shell
                .onboarding
                .artist_thumbs
                .get(&a.to_lowercase())
                .and_then(|u| shell.images.get(&shell.backend, u, 72.0, 72.0, scale));
            (a.clone(), tex)
        })
        .collect();

    let a_count = artist_picks.len().max(1);
    for (i, (_, tex)) in artist_picks.into_iter().enumerate() {
        let theta = -time * 0.56 + (i as f32 / a_count as f32) * std::f32::consts::TAU + 0.5;
        let (x, y, z, persp) = project_orbit_3d(cx, cy, r_outer, theta, pitch_outer, roll_outer);
        cards.push(OrbitCard {
            x,
            y,
            z,
            persp,
            size: 50.0,
            radius: 13.0,
            ring_r: r_outer,
            theta,
            pitch: pitch_outer,
            roll: roll_outer,
            trail_dir: -1.0,
            tint: SURFACE_ELEVATED,
            border: acc,
            tex,
        });
    }

    // sort all orbiting nodes far-to-near for true 3D depth occlusion
    cards.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));

    // 1. Back-half 3D stardust particles & tilted rings (behind hub)
    draw_particles_3d(scene, cx, cy, 70.0, 290.0, 54, time, acc, 0.85 * fade, false);
    draw_orbit_ring_3d(scene, cx, cy, r_outer, pitch_outer, roll_outer, Color::WHITE, 0.16 * fade, false);
    draw_orbit_ring_3d(scene, cx, cy, r_inner, pitch_inner, roll_inner, acc, 0.24 * fade, false);

    // 2. Back-half orbiting cards (behind hub)
    for card in cards.iter().filter(|c| c.z < 0.0) {
        draw_orbit_card(scene, cx, cy, card, fade);
    }

    // 3. Center Cadenza 3D hub (drawn between back & front halves!)
    let hub = 72.0 + 2.5 * (time * 2.8).sin();
    let hub_rect = Rect::new(cx - hub * 0.5, cy - hub * 0.5, hub, hub);
    scene.soft(hub_rect.outset(16.0), 26.0, 28.0, acc.with_alpha(0.24 * fade));
    scene.fill(hub_rect, 20.0, PANEL);
    scene.stroke(hub_rect, 20.0, 1.5, acc.with_alpha(0.70 * fade));
    // render the center Cadenza icon right on top of the hub BEFORE front-half covers pass across it
    ui.render(
        scene,
        text_system,
        row()
            .size(hub, hub)
            .center()
            .opacity(fade)
            .child(icon("cadenza", 34.0, acc)),
        hub_rect,
    );

    // 4. Front-half tilted rings, orbiting covers (sweeping IN FRONT of the hub), and foreground particles
    draw_orbit_ring_3d(scene, cx, cy, r_inner, pitch_inner, roll_inner, acc, 0.34 * fade, true);
    draw_orbit_ring_3d(scene, cx, cy, r_outer, pitch_outer, roll_outer, Color::WHITE, 0.24 * fade, true);
    for card in cards.iter().filter(|c| c.z >= 0.0) {
        draw_orbit_card(scene, cx, cy, card, fade);
    }
    draw_particles_3d(scene, cx, cy, 70.0, 290.0, 54, time, acc, 0.95 * fade, true);

    let mut summary_parts: Vec<String> = Vec::new();
    summary_parts.extend(shell.onboarding.picked_genres.iter().take(4).cloned());
    summary_parts.extend(shell.onboarding.picked_artists.iter().take(4).cloned());
    let detail = if summary_parts.is_empty() {
        "Curating recommendations for your Home feed...".to_string()
    } else {
        summary_parts.join(" · ")
    };

    let overlay = col()
        .w_full()
        .h_full()
        .opacity(fade)
        .justify_end()
        .align_center()
        .pad(0.0, 48.0, (full.h * 0.10).clamp(48.0, 110.0), 48.0)
        .gap(8.0)
        .child(text("Tuning your Cadenza feed...", bold(28.0, TEXT).tracking(-0.025).align(Align::Center)))
        .child(text(detail, font(13.5, TEXT_SECONDARY).align(Align::Center)).max_w(560.0));

    ui.render(scene, text_system, overlay, full);
}

// ============================================================================
// Stage 6: Profile & Authentication (Discord / Google / Guest with Avatar & Banner)
// ============================================================================

fn draw_profile(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, enter_t: f32, time: f32) {
    let acc = crate::theme::accent();

    if ui.clicked(id("ob-prof-back")) {
        super::settings_integrations::cancel_discord_auth(shell);
        if shell.onboarding.awaiting_google {
            shell.onboarding.awaiting_google = false;
            shell.backend.google_authorize_cancel();
        }
        if shell.onboarding.guest_mode {
            shell.onboarding.guest_mode = false;
        } else {
            shell.onboarding.go(Step::Artists, time);
        }
        return;
    }

    let px = (full.w * 0.08).clamp(36.0, 96.0);

    if !shell.onboarding.guest_mode {
        if ui.clicked(id("ob-auth-discord")) || ui.clicked(id("ob-auth-discord-retry")) {
            shell.onboarding.awaiting_discord = true;
            super::settings_integrations::start_discord_auth(shell);
        }
        if ui.clicked(id("ob-auth-discord-cancel")) {
            super::settings_integrations::cancel_discord_auth(shell);
            shell.toast("Discord login cancelled.".into());
        }
        if ui.clicked(id("ob-auth-google")) || ui.clicked(id("ob-auth-google-retry")) {
            let sb_url = super::settings_prefs::supabase_url(&shell.settings);
            let sb_key = super::settings_prefs::supabase_anon_key(&shell.settings);
            shell.onboarding.awaiting_google = true;
            shell.backend.google_authorize(sb_url, sb_key);
            shell.toast("Approve Cadenza in your browser to sign in with Google.".into());
        }
        if ui.clicked(id("ob-auth-google-cancel")) {
            shell.onboarding.awaiting_google = false;
            shell.backend.google_authorize_cancel();
            shell.toast("Google sign-in cancelled.".into());
        }
        if ui.clicked(id("ob-auth-guest")) {
            super::settings_integrations::cancel_discord_auth(shell);
            if shell.onboarding.awaiting_google {
                shell.onboarding.awaiting_google = false;
                shell.backend.google_authorize_cancel();
            }
            shell.onboarding.guest_mode = true;
            return;
        }

        let dc_waiting = shell.settings_ui.integrations.discord_waiting;
        let g_waiting = shell.onboarding.awaiting_google;
        let auth_btn = |ui: &mut Ui, me: Id, glyph: &'static str, title: &'static str, sub: &'static str, tint: Color| {
            let h = hover(ui, me);
            let s = bounce(ui, me, 1.015, 0.97);
            row()
                .id(me)
                .w_full()
                .p(16.0)
                .gap(14.0)
                .radius(14.0)
                .align_center()
                .bg(PANEL.lerp(SURFACE_ELEVATED, 0.45 + 0.55 * h))
                .scale(s)
                .child(row().size(42.0, 42.0).radius(11.0).center().no_shrink().bg(tint.with_alpha(0.16)).child(icon(glyph, 20.0, tint)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title, bold(15.0, TEXT)))
                        .child(text(sub, font(12.5, TEXT_SECONDARY))),
                )
                .child(icon("arrowRight", 15.0, TEXT_TERTIARY.lerp(TEXT, h)))
        };

        let mut content = col()
            .w_full()
            .max_w(520.0)
            .gap(14.0)
            .child(
                col()
                    .gap(5.0)
                    .margin(0.0, 0.0, 6.0, 0.0)
                    .child(text("Set up your profile", bold(32.0, TEXT).tracking(-0.03)))
                    .child(text("Connect an account to sync your avatar and banner, or continue locally as a guest.", font(14.0, TEXT_SECONDARY))),
            )
            .child(auth_btn(
                ui,
                id("ob-auth-discord"),
                "discord",
                if dc_waiting { "Waiting for Discord in browser..." } else { "Connect with Discord" },
                if dc_waiting {
                    "Closed the browser tab? Click here to reopen or cancel below."
                } else {
                    "Sync your Discord display name, avatar, banner, and Rich Presence"
                },
                Color::hex(0x5865f2),
            ));

        if dc_waiting {
            let retry_h = hover(ui, id("ob-auth-discord-retry"));
            let cancel_h = hover(ui, id("ob-auth-discord-cancel"));
            content = content.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .radius(12.0)
                    .align_center()
                    .justify_between()
                    .bg(Color::hex(0x5865f2).with_alpha(0.10))
                    .child(text("Waiting for browser confirmation...", font(12.5, TEXT_SECONDARY)).grow(1.0))
                    .child(
                        row()
                            .id(id("ob-auth-discord-retry"))
                            .h(30.0)
                            .px(12.0)
                            .radius(8.0)
                            .center()
                            .bg(Color::hex(0x5865f2).with_alpha(0.22 + 0.14 * retry_h))
                            .child(text("Reopen Browser", bold(12.0, TEXT))),
                    )
                    .child(
                        row()
                            .id(id("ob-auth-discord-cancel"))
                            .h(30.0)
                            .px(12.0)
                            .radius(8.0)
                            .center()
                            .bg(Color::WHITE.with_alpha(0.08 + 0.08 * cancel_h))
                            .child(text("Cancel", bold(12.0, TEXT_SECONDARY.lerp(TEXT, cancel_h)))),
                    ),
            );
        }

        let mut content = content.child(auth_btn(
            ui,
            id("ob-auth-google"),
            "google",
            if g_waiting { "Waiting for Google in browser..." } else { "Connect with Google" },
            if g_waiting {
                "Closed the browser tab? Click here to reopen or cancel below."
            } else {
                "Sign in with your Google account"
            },
            Color::hex(0xea4335),
        ));
        if g_waiting {
            let retry_h = hover(ui, id("ob-auth-google-retry"));
            let cancel_h = hover(ui, id("ob-auth-google-cancel"));
            content = content.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .radius(12.0)
                    .align_center()
                    .justify_between()
                    .bg(Color::hex(0xea4335).with_alpha(0.10))
                    .child(text("Waiting for Google confirmation...", font(12.5, TEXT_SECONDARY)).grow(1.0))
                    .child(
                        row()
                            .id(id("ob-auth-google-retry"))
                            .h(30.0)
                            .px(12.0)
                            .radius(8.0)
                            .center()
                            .bg(Color::hex(0xea4335).with_alpha(0.22 + 0.14 * retry_h))
                            .child(text("Reopen Browser", bold(12.0, TEXT))),
                    )
                    .child(
                        row()
                            .id(id("ob-auth-google-cancel"))
                            .h(30.0)
                            .px(12.0)
                            .radius(8.0)
                            .center()
                            .bg(Color::WHITE.with_alpha(0.08 + 0.08 * cancel_h))
                            .child(text("Cancel", bold(12.0, TEXT_SECONDARY.lerp(TEXT, cancel_h)))),
                    ),
            );
        }
        let content = content
            .child(div().w_full().h(1.0).margin(4.0, 0.0, 4.0, 0.0).bg(Color::WHITE.with_alpha(0.07)))
            .child(auth_btn(
                ui,
                id("ob-auth-guest"),
                "profile",
                "Continue as Guest",
                "Choose your own local username, optional avatar, and banner",
                acc,
            ));

        let mobile = shell.phone || full.w < 560.0;
        let px_p = if mobile { 18.0 } else { px };
        let top_p = if mobile { shell.insets.top + 14.0 } else { 44.0 };
        let bot_p = if mobile { shell.insets.bottom + 18.0 } else { 34.0 };
        let page = col()
            .w_full()
            .h_full()
            .justify_between()
            .pad(top_p, px_p, bot_p, px_p)
            .opacity(enter_t)
            .offset(0.0, 14.0 * (1.0 - enter_t))
            .child(header_bar("Profile", 4, 5))
            .child(col().scroll_y(id("ob-prof-scroll")).w_full().grow(1.0).min_h(0.0).py(12.0).align_center().child(content))
            .child(row().w_full().child(secondary_cta(ui, id("ob-prof-back"), "Back")));

        ui.render(scene, text_system, page, full);
        return;
    }

    // Guest Profile Customization (Username required; Avatar & Banner optional)
    if ui.clicked(id("ob-avatar-pick")) {
        shell.onboarding.pick_avatar();
    }
    if ui.clicked(id("ob-banner-pick")) {
        shell.onboarding.pick_banner();
    }
    for (i, &hex) in BANNER_SWATCHES.iter().enumerate() {
        if ui.clicked(id_at("ob-bsw", i)) {
            shell.onboarding.guest_banner_color = hex;
            shell.onboarding.banner_path = None;
            shell.onboarding.banner_tex = None;
        }
    }

    let (field, edited, submitted) = text_field(
        ui,
        id("ob-username"),
        &mut shell.onboarding.username,
        TextFieldOpts {
            placeholder: "Enter your username (required)",
            max_len: 32,
            radius: 11.0,
            ..TextFieldOpts::default()
        },
    );
    if edited && !shell.onboarding.username.trim().is_empty() {
        shell.onboarding.name_error = false;
    }

    let has_name = !shell.onboarding.username.trim().is_empty();
    if ui.clicked(id("ob-prof-next")) || submitted {
        if !has_name {
            shell.onboarding.name_error = true;
        } else {
            let trimmed = shell.onboarding.username.trim().to_string();
            set_pref(&mut shell.settings, &["profile", "name"], json!(trimmed));
            if let Some(ref p) = shell.onboarding.avatar_path {
                set_pref(&mut shell.settings, &["profile", "avatarPath"], json!(p));
            }
            if let Some(ref b) = shell.onboarding.banner_path {
                set_pref(&mut shell.settings, &["profile", "bannerPath"], json!(b));
            }
            set_pref(&mut shell.settings, &["profile", "bannerColor"], json!(shell.onboarding.guest_banner_color));
            ensure_profile_card_meta(&mut shell.settings);
            shell.backend.update_settings(shell.settings.clone());
            shell.refresh_greeting();
            shell.onboarding.go(Step::Ready, time);
            return;
        }
    }

    let display = if has_name { shell.onboarding.username.trim().to_string() } else { "Your Username".to_string() };
    let joined = profile_joined_label(&shell.settings);
    let preview_card = profile_banner_card(
        &display,
        None,
        &joined,
        shell.onboarding.avatar_tex,
        shell.onboarding.banner_tex,
        Color::hex(shell.onboarding.guest_banner_color),
        false,
    );

    let mut swatch_row = row().gap(8.0).align_center();
    for (i, &hex) in BANNER_SWATCHES.iter().enumerate() {
        let me = id_at("ob-bsw", i);
        let sel = shell.onboarding.banner_tex.is_none() && shell.onboarding.guest_banner_color == hex;
        swatch_row = swatch_row.child(
            div()
                .id(me)
                .size(26.0, 26.0)
                .radius(8.0)
                .bg(Color::hex(hex))
                .stroke(if sel { 2.0 } else { 0.0 }, Color::WHITE),
        );
    }

    let small_btn = |ui: &mut Ui, me: Id, glyph: &'static str, label: &'static str| {
        let h = hover(ui, me);
        row()
            .id(me)
            .h(36.0)
            .px(13.0)
            .gap(7.0)
            .radius(10.0)
            .align_center()
            .bg(SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * h))
            .child(icon(glyph, 14.0, TEXT))
            .child(text(label, bold(12.5, TEXT)))
    };

    let mobile = shell.phone || full.w < 560.0;
    let px_g = if mobile { 18.0 } else { px };
    let top_p = if mobile { shell.insets.top + 14.0 } else { 44.0 };
    let bot_p = if mobile { shell.insets.bottom + 18.0 } else { 34.0 };

    let mut left_col = col()
        .w_full()
        .min_w(0.0)
        .max_w(if mobile { full.w } else { 430.0 })
        .gap(12.0)
        .child(text("Create your guest profile", bold(if mobile { 24.0 } else { 30.0 }, TEXT).tracking(-0.03)))
        .child(text("Only a username is required. Avatar and banner are optional.", font(13.5, TEXT_SECONDARY)))
        .child(div().w_full().margin(4.0, 0.0, 0.0, 0.0).child(field));
    if shell.onboarding.name_error {
        left_col = left_col.child(text("Please enter a username before continuing.", bold(12.5, acc)));
    }
    left_col = left_col
        .child(
            row()
                .wrap()
                .gap(8.0)
                .margin(4.0, 0.0, 0.0, 0.0)
                .child(small_btn(ui, id("ob-avatar-pick"), "profile", "Upload photo"))
                .child(small_btn(ui, id("ob-banner-pick"), "album", "Upload banner")),
        )
        .child(
            col()
                .gap(6.0)
                .margin(4.0, 0.0, 0.0, 0.0)
                .child(text("BANNER COLOR", bold(10.5, TEXT_TERTIARY).tracking(0.08)))
                .child(swatch_row),
        );

    let middle = if mobile {
        let stacked = col()
            .w_full()
            .gap(20.0)
            .align_center()
            .child(preview_card)
            .child(left_col);
        col().scroll_y(id("ob-guest-scroll")).w_full().grow(1.0).min_h(0.0).py(12.0).child(stacked)
    } else {
        let split = row()
            .w_full()
            .max_w(880.0)
            .gap(36.0)
            .align_center()
            .child(left_col.grow(1.0))
            .child(preview_card);
        col().w_full().grow(1.0).justify_center().child(split)
    };

    let footer = row()
        .w_full()
        .justify_between()
        .align_center()
        .margin(10.0, 0.0, 0.0, 0.0)
        .child(secondary_cta(ui, id("ob-prof-back"), "Back"))
        .child(primary_cta(ui, id("ob-prof-next"), "CONTINUE", has_name));

    let page = col()
        .w_full()
        .h_full()
        .justify_between()
        .pad(top_p, px_g, bot_p, px_g)
        .opacity(enter_t)
        .offset(0.0, 14.0 * (1.0 - enter_t))
        .child(header_bar("Guest Profile", 4, 5))
        .child(middle)
        .child(footer);

    ui.render(scene, text_system, page, full);
}

// ============================================================================
// Stage 7: Smooth Profile Badge Reveal + Welcome to Cadenza
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn draw_ready(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, step_elapsed: f32, enter_t: f32, time: f32) {
    let acc = crate::theme::accent();
    if ui.clicked(id("ob-ready-back")) {
        shell.onboarding.go(Step::Profile, time);
        return;
    }
    if ui.clicked(id("ob-finish")) {
        finish_onboarding(shell);
        return;
    }

    // smooth staggered reveal: profile badge springs in first (0..0.55s), then headline & CTA (0.25..0.75s)
    let badge_t = Curve::Ios.at((step_elapsed / 0.55).clamp(0.0, 1.0));
    let cta_t = Curve::Ios.at(((step_elapsed - 0.22) / 0.50).clamp(0.0, 1.0));

    let scale = scene.scale();
    let dc_user = super::settings_integrations::active_discord_user(shell);
    let name = dc_user
        .as_ref()
        .map(|u| u.display_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let t = shell.onboarding.username.trim();
            if !t.is_empty() {
                t.to_string()
            } else {
                let saved = profile_name(&shell.settings);
                if saved.is_empty() { "Listener".to_string() } else { saved }
            }
        });
    let handle = dc_user.as_ref().map(|u| format!("@{}", u.username));
    let dc_av = dc_user
        .as_ref()
        .and_then(|u| u.avatar_url.as_deref())
        .and_then(|url| shell.images.get(&shell.backend, url, 96.0, 96.0, scale));
    let dc_ban = dc_user
        .as_ref()
        .and_then(|u| u.banner_url.as_deref())
        .and_then(|url| shell.images.get(&shell.backend, url, 440.0, 110.0, scale));
    let ban_col = dc_user
        .as_ref()
        .and_then(|u| u.banner_color)
        .map(Color::hex)
        .unwrap_or_else(|| Color::hex(shell.onboarding.guest_banner_color));

    let joined = profile_joined_label(&shell.settings);
    let badge_card = profile_banner_card(
        &name,
        handle.as_deref(),
        &joined,
        dc_av.or(shell.onboarding.avatar_tex),
        dc_ban.or(shell.onboarding.banner_tex),
        ban_col,
        dc_user.is_some(),
    )
    .opacity(badge_t)
    .scale(0.92 + 0.08 * badge_t)
    .offset(0.0, 18.0 * (1.0 - badge_t));

    let mut chips: Vec<String> = Vec::new();
    if !shell.onboarding.picked_genres.is_empty() {
        chips.push(shell.onboarding.picked_genres.iter().take(3).cloned().collect::<Vec<_>>().join(" · "));
    }
    if !shell.onboarding.picked_artists.is_empty() {
        chips.push(shell.onboarding.picked_artists.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
    }
    let has_chips = !chips.is_empty();
    let mut summary_row = row().w_full().wrap().justify_center().gap(8.0);
    for chip in chips {
        summary_row = summary_row.child(
            row()
                .h(30.0)
                .px(12.0)
                .radius(9.0)
                .center()
                .bg(PANEL)
                .child(text(chip, font(12.0, TEXT_SECONDARY))),
        );
    }

    let finish_id = id("ob-finish");
    let fh = hover(ui, finish_id);
    let fpress = bounce(ui, finish_id, 1.025, 0.96);
    let big_cta = row()
        .id(finish_id)
        .h(48.0)
        .px(30.0)
        .gap(10.0)
        .radius(13.0)
        .center()
        .no_shrink()
        .bg(acc.lerp(Color::WHITE, 0.10 * fh))
        .scale(fpress)
        .child(text("Continue to Cadenza", bold(14.5, BG).tracking(0.01)))
        .child(icon("arrowRight", 16.0, BG));

    let mobile = shell.phone || full.w < 560.0;
    let stage = col()
        .w_full()
        .max_w(520.0)
        .gap(if mobile { 16.0 } else { 20.0 })
        .align_center()
        .child(badge_card)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .align_center()
                .opacity(cta_t)
                .offset(0.0, 12.0 * (1.0 - cta_t))
                .child(text(format!("Welcome to Cadenza, {name}"), bold(if mobile { 24.0 } else { 32.0 }, TEXT).tracking(-0.03).align(Align::Center)))
                .child(text("Your player and personalized Home feed are ready.", font(if mobile { 13.0 } else { 14.0 }, TEXT_SECONDARY).align(Align::Center)))
                .child_if(has_chips, || summary_row.margin(6.0, 0.0, 6.0, 0.0))
                .child(big_cta.margin(if has_chips { 0.0 } else { 10.0 }, 0.0, 0.0, 0.0)),
        );

    let px = if mobile { 18.0 } else { (full.w * 0.08).clamp(36.0, 96.0) };
    let top_p = if mobile { shell.insets.top + 14.0 } else { 44.0 };
    let bot_p = if mobile { shell.insets.bottom + 18.0 } else { 34.0 };
    let middle = if mobile {
        col().scroll_y(id("ob-ready-scroll")).w_full().grow(1.0).min_h(0.0).py(12.0).align_center().child(stage)
    } else {
        col().w_full().grow(1.0).justify_center().align_center().child(stage)
    };
    let page = col()
        .w_full()
        .h_full()
        .justify_between()
        .pad(top_p, px, bot_p, px)
        .opacity(enter_t)
        .child(header_bar("Ready", 5, 5))
        .child(middle)
        .child(row().w_full().margin(8.0, 0.0, 0.0, 0.0).child(secondary_cta(ui, id("ob-ready-back"), "Back")));

    ui.render(scene, text_system, page, full);
}

fn profile_banner_card<'a>(
    display_name: &str,
    handle: Option<&str>,
    joined: &str,
    avatar_tex: Option<ImageId>,
    banner_tex: Option<ImageId>,
    banner_color: Color,
    _discord_synced: bool,
) -> El<'a> {
    let acc = crate::theme::accent();
    let initial = display_name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "C".into());
    let banner_h = 92.0;
    let banner = match banner_tex {
        Some(tex) => div().w_full().h(banner_h).clip().child(image(tex).w_full().h_full()),
        None => div().w_full().h(banner_h).bg_vertical(banner_color.with_alpha(0.76), banner_color.lerp(PANEL, 0.78)),
    };
    let av_face = match avatar_tex {
        Some(tex) => image(tex).size(64.0, 64.0).radius(16.0),
        None => row().size(64.0, 64.0).radius(16.0).center().bg(SURFACE_ELEVATED).child(text(initial, bold(24.0, acc))),
    };
    let av_wrap = div().size(72.0, 72.0).radius(19.0).p(4.0).bg(PANEL).child(av_face);

    div()
        .w_full()
        .max_w(380.0)
        .radius(18.0)
        .bg(PANEL)
        .clip()
        .shadow(14.0, 36.0, Color::BLACK.with_alpha(0.45))
        .child(
            col()
                .w_full()
                .child(banner)
                .child(
                    col()
                        .w_full()
                        .pad(44.0, 18.0, 18.0, 18.0)
                        .gap(4.0)
                        .child(text(display_name.to_string(), bold(19.0, TEXT).lines(1)))
                        .child_opt(handle.map(|h| text(h.to_string(), font(12.5, TEXT_SECONDARY).lines(1))))
                        .child(text(format!("Member since {joined}"), font(11.5, TEXT_TERTIARY))),
                ),
        )
        .child(av_wrap.absolute(Some(banner_h - 38.0), None, None, Some(18.0)))
}

fn finish_onboarding(shell: &mut Shell) {
    set_pref(&mut shell.settings, &["onboarding", "completed"], json!(true));
    ensure_profile_card_meta(&mut shell.settings);
    shell.backend.update_settings(shell.settings.clone());
    shell.refresh_greeting();
    shell.onboarding.open = false;
    shell.onboarding.phone_modal = PhoneModal::Closed;
}
