// typed access to AppSettings and its shared prefs json, so saved settings keep the same shape they always had

use crate::audio::eq::{Band, BandKind, EqSettings};
use crate::audio::fx::{EightDSettings, FxSettings, LimiterSettings, ReverbPreset, ReverbSettings};
use crate::gfx::BlurQuality;
use cadenza_core::library::AppSettings;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Category {
    AudioLab,
    Playback,
    NowPlaying,
    Behavior,
    Appearance,
    Storage,
    Devices,
    Integrations,
    Modules,
    Stats,
    Profiles,
    Local,
    Telemetry,
    Advanced,
    Experimental,
}

impl Category {
    pub(crate) const ALL: [Category; 13] = [
        Category::AudioLab,
        Category::Playback,
        Category::NowPlaying,
        Category::Behavior,
        Category::Appearance,
        Category::Integrations,
        Category::Stats,
        Category::Storage,
        Category::Profiles,
        Category::Local,
        Category::Telemetry,
        Category::Advanced,
        Category::Experimental,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::AudioLab => "Sound Deck",
            Self::Playback => "Playback",
            Self::NowPlaying => "Now playing",
            Self::Behavior => "App behaviour",
            Self::Appearance => "Customisation",
            Self::Storage => "Storage",
            Self::Devices => "Device integration",
            Self::Integrations => "Integrations",
            Self::Modules => "Modules",
            Self::Stats => "Stats",
            Self::Profiles => "Account",
            Self::Local => "Local music",
            Self::Telemetry => "Telemetry",
            Self::Advanced => "Advanced",
            Self::Experimental => "Experimental",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::AudioLab => "volume",
            Self::Playback => "play",
            Self::NowPlaying => "lyrics",
            Self::Behavior => "pointer",
            Self::Appearance => "sparkles",
            Self::Storage => "download",
            Self::Devices => "swap",
            Self::Integrations => "share",
            Self::Modules => "flask",
            Self::Stats => "chart",
            Self::Profiles => "artist",
            Self::Local => "music",
            Self::Telemetry => "chart",
            Self::Advanced => "settings",
            Self::Experimental => "flask",
        }
    }

    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "audiolab" | "audio" => Some(Self::AudioLab),
            "playback" => Some(Self::Playback),
            "nowplaying" | "lyrics" => Some(Self::NowPlaying),
            "behavior" | "behaviour" => Some(Self::Behavior),
            "appearance" | "customisation" => Some(Self::Appearance),
            "storage" => Some(Self::Storage),
            "devices" | "link" => Some(Self::Devices),
            "integrations" | "discord" | "scrobble" | "lastfm" => Some(Self::Integrations),
            "modules" | "module" => Some(Self::Modules),
            "stats" | "recap" | "history" => Some(Self::Stats),
            "profiles" | "profile" | "account" | "bindings" => Some(Self::Profiles),
            "local" => Some(Self::Local),
            "telemetry" | "privacy" | "analytics" => Some(Self::Telemetry),
            "advanced" => Some(Self::Advanced),
            "experimental" | "exp" | "labs" => Some(Self::Experimental),
            _ => None,
        }
    }
}

pub(crate) struct SearchEntry {
    pub title: &'static str,
    pub keywords: &'static str,
    pub cat: Category,
    pub sub: Option<&'static str>,
}

pub(crate) const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry { title: "Keyboard shortcuts", keywords: "hotkeys keybinds spacebar fullscreen seek volume mute shortcuts", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Speed & Vibe", keywords: "slowed reverb nightcore daycore sped up pitch tempo speed sound deck audio lab", cat: Category::AudioLab, sub: Some("speed") },
    SearchEntry { title: "Equalizer", keywords: "eq bands presets preamp", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Reverb", keywords: "echo room hall cathedral plate space fx sound deck audio lab", cat: Category::AudioLab, sub: Some("reverb") },
    SearchEntry { title: "8D Audio", keywords: "panning spatial rotate surround headphones fx sound deck audio lab", cat: Category::AudioLab, sub: Some("8d") },
    SearchEntry { title: "Peak Limiter", keywords: "limiter ceiling clip protection meters spectrum sound deck audio lab", cat: Category::AudioLab, sub: Some("limiter") },
    SearchEntry { title: "Audio Quality", keywords: "bitrate auto high low stream", cat: Category::AudioLab, sub: Some("quality") },
    SearchEntry { title: "Even out songs", keywords: "normalize loudness volume", cat: Category::Playback, sub: None },
    SearchEntry { title: "Pause when muted", keywords: "mute pause", cat: Category::Playback, sub: None },
    SearchEntry { title: "Save last state", keywords: "remember queue restart", cat: Category::Playback, sub: None },
    SearchEntry { title: "Keep shuffle on", keywords: "persistent shuffle", cat: Category::Playback, sub: None },
    SearchEntry { title: "Skip silence", keywords: "trim quiet", cat: Category::Playback, sub: None },
    SearchEntry { title: "Autoplay", keywords: "endless radio infinite continue", cat: Category::Playback, sub: None },
    SearchEntry { title: "SoundCloud fallback", keywords: "soundcloud fallback backup stream rate limit", cat: Category::Playback, sub: None },
    SearchEntry { title: "Crossfade", keywords: "transition gapless fade blend mix sound deck audio lab", cat: Category::AudioLab, sub: Some("transition") },
    SearchEntry { title: "Lyrics source", keywords: "provider auto apple musixmatch lrclib", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Player style", keywords: "full card vinyl minimal square cover edge player look", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Pure Black OLED mode", keywords: "oled black dark theme battery amoled", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Match cover color", keywords: "dynamic cover color accent tint theme", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Theme presets", keywords: "studio slate oled vinyl midnight glass minimal preset", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Zen lyrics & floating lyrics", keywords: "zen focus floating mini lyrics font style", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Discord", keywords: "rich presence status rpc", cat: Category::Integrations, sub: Some("discord") },
    SearchEntry { title: "Spotify", keywords: "spotify import playlist liked songs sync link url", cat: Category::Integrations, sub: Some("spotify") },
    SearchEntry { title: "Last.fm", keywords: "scrobble lastfm audioscrobbler", cat: Category::Integrations, sub: Some("lastfm") },
    SearchEntry { title: "ListenBrainz", keywords: "scrobble listenbrainz", cat: Category::Integrations, sub: Some("listenbrainz") },
    SearchEntry { title: "Listening Stats", keywords: "stats recap top artists tracks plays time history", cat: Category::Stats, sub: None },
    SearchEntry { title: "AutoEq Headphones", keywords: "autoeq sennheiser sony airpods beyerdynamic sundara eq", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Modules", keywords: "addon plugin extension source lyrics", cat: Category::Modules, sub: None },
    SearchEntry { title: "Profiles", keywords: "account people passcode password lock switch listener cadenza", cat: Category::Profiles, sub: None },
    SearchEntry { title: "Updates", keywords: "update version github release", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Lyrics text size", keywords: "scale size font", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Romanise lyrics", keywords: "romaji korean hangul pinyin", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Lyrics translation", keywords: "translate deepl openai gemini claude ollama groq deepseek mistral google", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Lyrics sub-line display", keywords: "lyrics subline sub-line auto translation romanize off mode", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Readings in Hangul (Japanese, Chinese)", keywords: "korean hangul pronunciation japanese chinese 한글 발음", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Apple Music animated covers", keywords: "animated covers apple music tidal motion canvas moving background mirror", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality animated covers", keywords: "sharpest best quality hd animated covers motion canvas", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "YouTube video background", keywords: "youtube video music video cover mv", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Distance blur", keywords: "lyrics blur", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality bloom", keywords: "glow bloom lyrics", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Data saver", keywords: "bandwidth low", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Language", keywords: "language korean english 한국어 언어", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Background restriction", keywords: "background ram memory battery sleep light low power", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Hide explicit songs", keywords: "explicit filter home", cat: Category::Behavior, sub: None },
    #[cfg(any(target_os = "linux", windows))]
    SearchEntry { title: "When closing Cadenza", keywords: "tray close background minimize quit exit indicator", cat: Category::Behavior, sub: None },
    #[cfg(windows)]
    SearchEntry { title: "Start with Windows", keywords: "startup boot login launch windows autostart", cat: Category::Behavior, sub: None },
    #[cfg(any(target_os = "linux", windows))]
    SearchEntry { title: "Start Minimized", keywords: "startup minimized background tray launch hidden", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Show playback buttons in top bar", keywords: "tray panel gnome top bar pill buttons controls", cat: Category::Behavior, sub: None },
    //some olaceholder for corner sadius
    SearchEntry { title: "Cover rounding", keywords: "corner radius artwork", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Auto-advance Home hero", keywords: "hero carousel", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animated ambient backdrop", keywords: "background colors", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur", keywords: "glass frosted", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur quality", keywords: "blur ultra low high gpu smooth blocky", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animations", keywords: "motion springs", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Storage & backups", keywords: "cache export import json", cat: Category::Storage, sub: None },
    // Device integration (mobile app pairing) hidden until Cadenza has a mobile app
    SearchEntry { title: "Local music folders", keywords: "flac mp3 m4a local", cat: Category::Local, sub: None },
    SearchEntry { title: "Use my source order", keywords: "lyrics provider order priority custom sort override", cat: Category::Advanced, sub: None },
    SearchEntry { title: "First-user onboarding", keywords: "welcome setup intro wizard", cat: Category::Experimental, sub: None },
    SearchEntry { title: "Liquid Glass theme", keywords: "ios liquid glass frosted translucent blur theme", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Music video captions", keywords: "cc subtitles lyrics music video captions", cat: Category::NowPlaying, sub: None },
];

#[derive(Clone, Copy)]
pub(crate) struct EqPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub gains: [f32; 6],
}

// the default 6 band equalizer layout
pub(crate) const EQ_FREQS: [f32; 6] = [60.0, 230.0, 910.0, 3600.0, 7500.0, 14000.0];
pub(crate) const EQ_LABELS: [&str; 6] = ["60", "230", "910", "3.6k", "7.5k", "14k"];
pub(crate) const EQ_TYPES: [&str; 6] = ["LSC", "PK", "PK", "PK", "PK", "HSC"];

pub(crate) const EQ_PRESETS: &[EqPreset] = &[
    EqPreset { id: "flat", name: "Flat", gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    EqPreset { id: "bass_boost", name: "Bass Boost", gains: [5.5, 3.5, 0.0, -0.5, 0.5, 1.0] },
    EqPreset { id: "deep_sub", name: "Deep Sub", gains: [7.0, 2.5, -1.0, 0.0, 1.0, 1.5] },
    EqPreset { id: "vocal", name: "Vocal", gains: [-1.5, 0.5, 3.5, 4.0, 1.5, -0.5] },
    EqPreset { id: "warm", name: "Warm", gains: [3.0, 2.5, 0.5, -1.5, -2.0, -2.5] },
    EqPreset { id: "bright", name: "Bright", gains: [-1.0, 0.0, 1.0, 2.5, 4.0, 4.5] },
    EqPreset { id: "vshape", name: "V-Shape", gains: [4.5, 1.5, -2.5, -1.0, 2.5, 4.5] },
    EqPreset { id: "hiphop", name: "Hip-Hop", gains: [5.0, 3.0, -0.5, 1.5, 2.0, 3.0] },
    EqPreset { id: "electronic", name: "Electronic", gains: [5.5, 2.0, -1.5, 1.0, 3.5, 4.5] },
    EqPreset { id: "rock", name: "Rock", gains: [4.0, 1.5, -1.5, 2.0, 3.5, 3.0] },
    EqPreset { id: "acoustic", name: "Acoustic", gains: [1.5, 2.0, 1.5, 2.5, 2.0, 1.0] },
    EqPreset { id: "jazz", name: "Jazz", gains: [2.5, 1.5, 2.0, 1.5, 2.0, 2.5] },
    EqPreset { id: "classical", name: "Classical", gains: [2.0, 0.5, -0.5, 1.0, 2.5, 3.5] },
    EqPreset { id: "lofi", name: "Lo-Fi", gains: [2.5, 3.0, 1.0, -2.0, -4.0, -5.5] },
    EqPreset { id: "late", name: "Late Night", gains: [-3.5, 1.0, 2.0, 1.5, -1.0, -3.0] },
];

pub(crate) fn pref_bool(settings: &AppSettings, path: &[&str], default: bool) -> bool {
    dig(&settings.prefs, path).and_then(Value::as_bool).unwrap_or(default)
}

pub(crate) fn pref_f32(settings: &AppSettings, path: &[&str], default: f32) -> f32 {
    dig(&settings.prefs, path).and_then(Value::as_f64).map(|v| v as f32).unwrap_or(default)
}

pub(crate) fn pref_str<'a>(settings: &'a AppSettings, path: &[&str], default: &'a str) -> &'a str {
    dig(&settings.prefs, path).and_then(Value::as_str).unwrap_or(default)
}

pub(crate) fn set_pref(settings: &mut AppSettings, path: &[&str], val: Value) {
    if !settings.prefs.is_object() {
        settings.prefs = json!({});
    }
    let mut cur = &mut settings.prefs;
    for &key in &path[..path.len().saturating_sub(1)] {
        if !cur.get(key).is_some_and(Value::is_object) {
            cur[key] = json!({});
        }
        cur = &mut cur[key];
    }
    if let Some(&last) = path.last() {
        cur[last] = val;
    }
}

fn dig<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = root;
    for &key in path {
        cur = cur.get(key)?;
    }
    Some(cur)
}

// reads the 6-band EQ gains from settings.prefs.audioLab.eq.nodes (falling back to flat)
pub(crate) fn eq_gains(settings: &AppSettings) -> [f32; 6] {
    let mut gains = [0.0f32; 6];
    if let Some(arr) = dig(&settings.prefs, &["audioLab", "eq", "nodes"]).and_then(Value::as_array) {
        for (i, slot) in gains.iter_mut().enumerate() {
            if let Some(g) = arr.get(i).and_then(|n| n.get("gain")).and_then(Value::as_f64) {
                *slot = (g as f32).clamp(-12.0, 12.0);
            }
        }
    }
    gains
}

pub(crate) fn set_eq_gains(settings: &mut AppSettings, gains: [f32; 6], preset_id: &str) {
    let nodes: Vec<Value> = (0..6)
        .map(|i| {
            json!({
                "id": format!("b{i}"),
                "type": EQ_TYPES[i],
                "freq": EQ_FREQS[i],
                "gain": (gains[i] * 10.0).round() / 10.0,
                "q": if i == 0 || i == 5 { 0.71 } else { 1.41 },
                "enabled": true,
            })
        })
        .collect();
    set_pref(settings, &["audioLab", "eq", "nodes"], Value::Array(nodes));
    set_pref(settings, &["audioLab", "eq", "presetId"], Value::String(preset_id.to_string()));
}

// builds the live biquad EqSettings sent straight to the audio player
pub(crate) fn playback_speed(settings: &AppSettings) -> f32 {
    pref_f32(settings, &["audioLab", "speed", "rate"], 1.0).clamp(0.50, 1.75)
}

pub(crate) fn build_eq_settings(settings: &AppSettings) -> EqSettings {
    let enabled = pref_bool(settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(settings, &["audioLab", "eq", "autoPreamp"], true);
    let user_preamp = pref_f32(settings, &["audioLab", "eq", "preamp"], 0.0).clamp(-12.0, 12.0);
    let gains = eq_gains(settings);
    let bands: Vec<Band> = (0..6)
        .map(|i| Band {
            kind: BandKind::parse(EQ_TYPES[i]),
            freq: EQ_FREQS[i],
            gain_db: gains[i],
            q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
            enabled: true,
        })
        .collect();
    let mut eq = EqSettings { enabled, preamp_db: user_preamp, bands };
    if auto_preamp {
        // drop headroom by peak boost across audible frequencies so loud boosts never clip
        let mut max_boost = 0.0f32;
        for step in 0..32 {
            let f = 20.0 * (1000.0f32).powf(step as f32 / 31.0);
            let db = crate::audio::eq::curve_db(&EqSettings { preamp_db: 0.0, ..eq.clone() }, f, 48_000.0);
            max_boost = max_boost.max(db);
        }
        eq.preamp_db = (user_preamp - max_boost).clamp(-18.0, 12.0);
    }
    eq
}

pub(crate) fn apply_reverb_preset(settings: &mut AppSettings, preset: &ReverbPreset) {
    set_pref(settings, &["audioLab", "reverb", "presetId"], json!(preset.id));
    set_pref(settings, &["audioLab", "reverb", "mix"], json!(preset.mix));
    set_pref(settings, &["audioLab", "reverb", "roomSize"], json!(preset.room_size));
    set_pref(settings, &["audioLab", "reverb", "damping"], json!(preset.damping));
    set_pref(settings, &["audioLab", "reverb", "wet"], json!(preset.wet));
    set_pref(settings, &["audioLab", "reverb", "width"], json!(preset.width));
    set_pref(settings, &["audioLab", "reverb", "preDelayMs"], json!(preset.pre_delay_ms));
    set_pref(settings, &["audioLab", "reverb", "lowCutHz"], json!(preset.low_cut_hz));
}

pub(crate) fn build_fx_settings(settings: &AppSettings) -> FxSettings {
    let rev = ReverbSettings {
        enabled: pref_bool(settings, &["audioLab", "reverb", "enabled"], false),
        mix: pref_f32(settings, &["audioLab", "reverb", "mix"], 0.5).clamp(0.0, 1.0),
        room_size: pref_f32(settings, &["audioLab", "reverb", "roomSize"], 0.55).clamp(0.0, 1.0),
        damping: pref_f32(settings, &["audioLab", "reverb", "damping"], 0.45).clamp(0.0, 1.0),
        wet: pref_f32(settings, &["audioLab", "reverb", "wet"], 0.6).clamp(0.0, 1.5),
        dry: pref_f32(settings, &["audioLab", "reverb", "dry"], 1.0).clamp(0.0, 1.5),
        width: pref_f32(settings, &["audioLab", "reverb", "width"], 1.0).clamp(0.0, 1.0),
        pre_delay_ms: pref_f32(settings, &["audioLab", "reverb", "preDelayMs"], 12.0).clamp(0.0, 100.0),
        low_cut_hz: pref_f32(settings, &["audioLab", "reverb", "lowCutHz"], 180.0).clamp(20.0, 500.0),
        preset_id: pref_str(settings, &["audioLab", "reverb", "presetId"], "room").to_string(),
    };
    let eight_d = EightDSettings {
        enabled: pref_bool(settings, &["audioLab", "eightD", "enabled"], false),
        rotation_speed_hz: pref_f32(settings, &["audioLab", "eightD", "speed"], 0.15).clamp(0.05, 0.5),
        depth: pref_f32(settings, &["audioLab", "eightD", "depth"], 0.85).clamp(0.0, 1.0),
    };
    let limiter = LimiterSettings {
        enabled: pref_bool(settings, &["audioLab", "limiter", "enabled"], true),
        ceiling_db: pref_f32(settings, &["audioLab", "limiter", "ceilingDb"], -0.3).clamp(-6.0, 0.0),
    };
    FxSettings { reverb: rev, eight_d, limiter }
}

pub(crate) fn translate_config(settings: &AppSettings) -> cadenza_core::lyrics::translate::TranslateConfig {
    cadenza_core::lyrics::translate::TranslateConfig {
        provider: pref_str(settings, &["lyrics", "translate", "provider"], "Google").to_string(),
        target_lang: pref_str(settings, &["lyrics", "translate", "targetLang"], "en").to_string(),
        api_key: pref_str(settings, &["lyrics", "translate", "apiKey"], "").to_string(),
        base_url: pref_str(settings, &["lyrics", "translate", "baseUrl"], "").to_string(),
        model: pref_str(settings, &["lyrics", "translate", "model"], "").to_string(),
    }
}

// convenience getters for settings read every frame by Shell / Lyrics / Home
pub(crate) fn blur_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "blur"], true)
}

pub(crate) fn liquid_glass_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["experimental", "liquidGlass"], false)
}

pub(crate) fn element_blur_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "elementBlur"], true)
}

// ultra low stays the default since it's what the intel macs can afford every frame
pub(crate) fn blur_quality(s: &AppSettings) -> BlurQuality {
    match pref_str(s, &["appearance", "blurQuality"], "ultraLow") {
        "high" => BlurQuality::High,
        "low" => BlurQuality::Low,
        _ => BlurQuality::UltraLow,
    }
}

pub(crate) fn animations_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "animations"], true)
}

pub(crate) fn high_bloom_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "lyricsHighBloom"], s.lyrics_glow)
}

// japanese and chinese readings in hangul, on by default when the app speaks korean, the way the phone does it
pub(crate) fn hangul_readings(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "hangulReadings"], crate::i18n::korean())
}

// "system", "en" or "ko"
pub(crate) fn language(s: &AppSettings) -> &str {
    pref_str(s, &["behavior", "language"], "system")
}

pub(crate) fn romanize_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "romanizeLyrics"], true)
}

pub(crate) fn video_captions_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "videoCaptions"], true)
}

pub(crate) fn video_quality_pref(s: &AppSettings) -> u32 {
    dig(&s.prefs, &["nowPlaying", "videoQuality"])
        .and_then(Value::as_u64)
        .map(|v| (v as u32).clamp(240, 2160))
        .unwrap_or(720)
}

#[derive(Clone, Debug)]
pub(crate) struct CaptionPrefs {
    pub position: String,   // "top" | "center" | "bottom"
    pub size_scale: f32,    // 0.62 | 0.80 | 1.00 | 1.22 | 1.45
    pub color_hex: u32,     // 0xffffff | 0xf5a623 | 0x38bdf8 | 0xfb7185 | 0x4ade80
    pub backdrop: String,   // "pill" | "glass" | "none"
    pub bg_opacity: f32,    // 0.0..=1.0
    pub adlibs: bool,
}

pub(crate) const CAPTION_COLORS: &[(u32, &str)] = &[
    (0xffffff, "White"),
    (0xf5a623, "Amber"),
    (0x38bdf8, "Sky"),
    (0xfb7185, "Rose"),
    (0x4ade80, "Mint"),
];

pub(crate) const CAPTION_SIZES: &[(f32, &str)] = &[
    (0.62, "XS"),
    (0.80, "S"),
    (1.00, "M"),
    (1.22, "L"),
    (1.45, "XL"),
];

pub(crate) fn caption_prefs(s: &AppSettings) -> CaptionPrefs {
    let color_hex = dig(&s.prefs, &["nowPlaying", "captions", "colorHex"])
        .and_then(Value::as_u64)
        .map(|v| v as u32)
        .unwrap_or(0xffffff);
    CaptionPrefs {
        position: pref_str(s, &["nowPlaying", "captions", "position"], "bottom").to_string(),
        size_scale: pref_f32(s, &["nowPlaying", "captions", "sizeScale"], 1.0).clamp(0.55, 1.6),
        color_hex,
        backdrop: pref_str(s, &["nowPlaying", "captions", "backdrop"], "pill").to_string(),
        bg_opacity: pref_f32(s, &["nowPlaying", "captions", "bgOpacity"], 0.74).clamp(0.0, 1.0),
        adlibs: pref_bool(s, &["nowPlaying", "captions", "adlibs"], true),
    }
}

// the full player's cover style: "edge" | "square" | "vinyl" | "minimal"
pub(crate) fn player_style(s: &AppSettings) -> &str {
    match pref_str(s, &["nowPlaying", "playerStyle"], "edge") {
        "square" => "square",
        "vinyl" => "vinyl",
        "minimal" => "minimal",
        _ => "edge",
    }
}

// the seekbar / timestamp style: "wavelength" | "wavey" | "simple"
pub(crate) fn seekbar_style(s: &AppSettings) -> &str {
    match pref_str(s, &["nowPlaying", "seekbarStyle"], "wavelength") {
        "wavey" => "wavey",
        "simple" => "simple",
        _ => "wavelength",
    }
}

// true for card-based player layouts (square, vinyl, minimal) instead of edge-to-edge dissolve
pub(crate) fn square_player(s: &AppSettings) -> bool {
    matches!(player_style(s), "square" | "vinyl" | "minimal")
}

pub(crate) fn oled_mode_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "oledMode"], false)
}

pub(crate) fn cover_color_theming_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "coverColorTheming"], false)
}

pub(crate) fn apply_theme_preset(s: &mut AppSettings, preset: &str) {
    match preset {
        "oled" => {
            set_pref(s, &["appearance", "oledMode"], json!(true));
            set_pref(s, &["experimental", "liquidGlass"], json!(false));
            set_pref(s, &["appearance", "accentHex"], json!(0x38bdf8_u32));
            set_pref(s, &["nowPlaying", "playerStyle"], json!("edge"));
        }
        "vinyl" => {
            set_pref(s, &["appearance", "oledMode"], json!(false));
            set_pref(s, &["experimental", "liquidGlass"], json!(false));
            set_pref(s, &["appearance", "accentHex"], json!(0xf5a623_u32));
            set_pref(s, &["nowPlaying", "playerStyle"], json!("vinyl"));
        }
        "glass" => {
            set_pref(s, &["appearance", "oledMode"], json!(false));
            set_pref(s, &["experimental", "liquidGlass"], json!(true));
            set_pref(s, &["experimental", "liquidGlassIntensity"], json!(68.0));
            set_pref(s, &["appearance", "accentHex"], json!(0xa78bfa_u32));
            set_pref(s, &["nowPlaying", "playerStyle"], json!("edge"));
        }
        "minimal" => {
            set_pref(s, &["appearance", "oledMode"], json!(true));
            set_pref(s, &["experimental", "liquidGlass"], json!(false));
            set_pref(s, &["appearance", "accentHex"], json!(0xf8fafc_u32));
            set_pref(s, &["nowPlaying", "playerStyle"], json!("minimal"));
        }
        _ => {
            set_pref(s, &["appearance", "oledMode"], json!(false));
            set_pref(s, &["experimental", "liquidGlass"], json!(false));
            set_pref(s, &["appearance", "accentHex"], json!(0xf5a623_u32));
            set_pref(s, &["nowPlaying", "playerStyle"], json!("edge"));
        }
    }
}

// covers move unless they're switched off or data saver is on, the way the phone keeps them still to save data
pub(crate) fn animated_covers_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "animatedCovers"], true) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

// sharpest animated cover quality is on by default unless turned off or data saver is active
pub(crate) fn canvas_high_quality(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "canvasBestQuality"], true) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

// legacy preference helper kept for settings schema compatibility; music video is now on-demand per track
#[allow(dead_code)]
pub(crate) fn yt_video_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "ytVideoBackground"], false) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

pub(crate) fn onboarding_completed(s: &AppSettings) -> bool {
    pref_bool(s, &["onboarding", "completed"], false)
}

pub(crate) fn taste_genres(s: &AppSettings) -> Vec<String> {
    dig(&s.prefs, &["taste", "genres"])
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn taste_artists(s: &AppSettings) -> Vec<String> {
    dig(&s.prefs, &["taste", "artists"])
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn followed_artists(s: &AppSettings) -> Vec<String> {
    dig(&s.prefs, &["taste", "followedArtists"])
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn set_followed_artists(s: &mut AppSettings, list: Vec<String>) {
    set_pref(s, &["taste", "followedArtists"], json!(list));
}

pub(crate) fn unlocked_badges(s: &AppSettings) -> Vec<String> {
    dig(&s.prefs, &["badges", "unlocked"])
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn set_unlocked_badges(s: &mut AppSettings, list: Vec<String>) {
    set_pref(s, &["badges", "unlocked"], json!(list));
}

pub(crate) fn is_following_artist(s: &AppSettings, artist_name: &str) -> bool {
    let target = artist_name.trim();
    if target.is_empty() {
        return false;
    }
    followed_artists(s).iter().any(|a| a.eq_ignore_ascii_case(target))
}

pub(crate) fn toggle_follow_artist(s: &mut AppSettings, artist_name: &str) -> bool {
    let target = artist_name.trim();
    if target.is_empty() {
        return false;
    }
    let mut list = followed_artists(s);
    if let Some(pos) = list.iter().position(|a| a.eq_ignore_ascii_case(target)) {
        list.remove(pos);
        set_pref(s, &["taste", "followedArtists"], json!(list));
        false
    } else {
        list.insert(0, target.to_string());
        set_pref(s, &["taste", "followedArtists"], json!(list));
        true
    }
}

pub(crate) fn profile_name(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "name"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    whoami::realname()
        .ok()
        .and_then(|n| n.split_whitespace().next().map(str::to_string))
        .unwrap_or_default()
}

pub(crate) fn profile_avatar_path(s: &AppSettings) -> Option<String> {
    let p = pref_str(s, &["profile", "avatarPath"], "").trim();
    if p.is_empty() { None } else { Some(p.to_string()) }
}

pub(crate) fn profile_card_number(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "cardNumber"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    let seed_name = profile_name(s);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed_name.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let num = (hash % 89_999_999_999) + 10_000_000_000;
    format!("{num:011}")
}

fn format_date_from_unix_days(days: i64) -> String {
    // Howard Hinnant's Gregorian civil-from-days conversion
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mon = MONTHS.get((m - 1).clamp(0, 11) as usize).copied().unwrap_or("Jan");
    format!("{mon} {d}, {year}")
}

pub(crate) fn profile_joined_label(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "joinedLabel"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    format_date_from_unix_days(days)
}

pub(crate) fn ensure_profile_card_meta(s: &mut AppSettings) -> bool {
    let mut changed = false;
    if pref_str(s, &["profile", "cardNumber"], "").trim().is_empty() {
        let num = profile_card_number(s);
        set_pref(s, &["profile", "cardNumber"], json!(num));
        changed = true;
    }
    if pref_str(s, &["profile", "joinedLabel"], "").trim().is_empty() {
        let joined = profile_joined_label(s);
        set_pref(s, &["profile", "joinedLabel"], json!(joined));
        changed = true;
    }
    changed
}

pub(crate) fn high_quality_stream(s: &AppSettings) -> bool {
    if pref_bool(s, &["behavior", "dataSaver"], false) {
        return false;
    }
    s.audio_quality != "low" && s.high_quality_audio
}

pub(crate) fn autoplay_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["playback", "autoplay"], true)
}

// 0 means songs join with no gap and no fade
pub(crate) fn crossfade_secs(s: &AppSettings) -> f32 {
    match pref_str(s, &["playback", "transition"], "gapless") {
        "crossfade" => pref_f32(s, &["playback", "crossfadeSecs"], 0.0).clamp(0.0, 12.0),
        "quick" => 2.5,
        "smooth" => 8.0,
        "vinyl" => 0.8,
        _ => 0.0,
    }
}

// integer crossfade duration (0..=12s) stored at ["playback", "crossfadeSecs"]
pub(crate) fn crossfade_secs_u8(s: &AppSettings) -> u8 {
    if pref_str(s, &["playback", "transition"], "gapless") == "gapless" {
        return 0;
    }
    (crossfade_secs(s).round() as i32).clamp(0, 12) as u8
}

// synced lyrics sub-line display mode stored at ["lyrics", "subMode"]: "auto" | "translation" | "off"
pub(crate) fn lyrics_sub_mode(s: &AppSettings) -> String {
    match pref_str(s, &["lyrics", "subMode"], "auto") {
        "translation" => "translation".to_string(),
        "off" => "off".to_string(),
        _ => "auto".to_string(),
    }
}

// the canvas also moves behind the player as its background, not only in the cover's square
pub(crate) fn canvas_background_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "canvasBackground"], true)
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn close_to_tray_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "closeToTray"], true)
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn start_minimized_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "startMinimized"], false)
}

#[cfg(windows)]
pub(crate) fn windows_startup_enabled() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    let sub: Vec<u16> = OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let name: Vec<u16> = OsStr::new("Cadenza").encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let exists = RegQueryValueExW(hkey, PCWSTR(name.as_ptr()), None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

#[cfg(windows)]
pub(crate) fn set_windows_startup(enable: bool) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        REG_SZ,
    };

    let sub: Vec<u16> = OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let name: Vec<u16> = OsStr::new("Cadenza").encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), &mut hkey).is_err() {
            return false;
        }
        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let val_str = format!("\"{}\"", exe.to_string_lossy());
                let wide: Vec<u16> = OsStr::new(&val_str).encode_wide().chain(std::iter::once(0)).collect();
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes)).is_ok()
            } else {
                false
            }
        } else {
            RegDeleteValueW(hkey, PCWSTR(name.as_ptr())).is_ok()
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn top_bar_controls_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "topBarControls"], false)
}

pub(crate) fn auto_update_check(s: &AppSettings) -> bool {
    pref_bool(s, &["updates", "autoCheck"], true)
}

// frees gpu and memory while the window sits hidden or unfocused in the background
pub(crate) fn background_restriction_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "backgroundRestriction"], true)
}

// TD-SA-DR recommendation engine settings (Section 4.1 & FR-4)
pub(crate) fn td_sa_dr_config(s: &AppSettings) -> cadenza_core::recommend::td_sa_dr::TdSaDrConfig {
    cadenza_core::recommend::td_sa_dr::TdSaDrConfig {
        decay_window_days: pref_f32(s, &["recommendation", "decayWindowDays"], 14.0).clamp(1.0, 90.0) as f64,
        like_boost: pref_f32(s, &["recommendation", "likeBoost"], 1.5).clamp(0.5, 3.0) as f64,
        skip_artist_limit: (pref_f32(s, &["recommendation", "skipArtistLimit"], 3.0).round() as usize).clamp(1, 6),
        max_per_artist: (pref_f32(s, &["recommendation", "maxPerArtist"], 2.0).round() as usize).clamp(1, 5),
        diversity_alpha: 0.75,
    }
}

// Anonymized telemetry enabled by default (toggleable in Settings)
pub(crate) fn telemetry_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["telemetry", "enabled"], true)
}

pub(crate) fn telemetry_sync_plays(s: &AppSettings) -> bool {
    pref_bool(s, &["telemetry", "syncPlays"], true)
}

pub(crate) fn telemetry_sync_skips(s: &AppSettings) -> bool {
    pref_bool(s, &["telemetry", "syncSkips"], true)
}

pub(crate) fn telemetry_sync_metadata(s: &AppSettings) -> bool {
    pref_bool(s, &["telemetry", "syncMetadata"], true)
}

pub(crate) fn ensure_telemetry_install_id(s: &mut AppSettings) -> String {
    let existing = pref_str(s, &["telemetry", "installUuid"], "").trim().to_string();
    if !existing.is_empty() {
        return existing;
    }
    let fresh = cadenza_core::supabase::new_install_uuid();
    set_pref(s, &["telemetry", "installUuid"], json!(fresh));
    fresh
}

pub(crate) fn guest_id(s: &AppSettings) -> String {
    pref_str(s, &["profile", "guestId"], "").trim().to_string()
}

pub(crate) fn registered_id(s: &AppSettings) -> String {
    pref_str(s, &["profile", "registeredId"], "").trim().to_string()
}

pub(crate) fn google_connected(s: &AppSettings) -> bool {
    pref_str(s, &["profile", "authProvider"], "") == "google"
        || !pref_str(s, &["profile", "googleId"], "").trim().is_empty()
}

pub(crate) fn google_id(s: &AppSettings) -> Option<String> {
    let id = pref_str(s, &["profile", "googleId"], "").trim().to_string();
    if id.is_empty() { None } else { Some(id) }
}

pub(crate) fn discord_id(s: &AppSettings) -> Option<String> {
    super::settings_integrations::saved_discord_user(s).map(|u| u.id)
}

pub(crate) fn is_registered_account(s: &AppSettings) -> bool {
    discord_id(s).is_some() || google_connected(s)
}

/// Active telemetry/profile ID: returns `CD-N` when signed in with Discord or Google, otherwise `GCD-N`.
pub(crate) fn active_cadenza_id(s: &AppSettings) -> String {
    if is_registered_account(s) {
        let rid = registered_id(s);
        if !rid.is_empty() {
            return rid;
        }
    }
    guest_id(s)
}

pub(crate) fn google_display_name(s: &AppSettings) -> String {
    pref_str(s, &["profile", "googleName"], "").trim().to_string()
}

pub(crate) fn particle_style(s: &AppSettings) -> &str {
    pref_str(s, &["appearance", "particles"], "stardust")
}

pub(crate) fn visualizer_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "visualizer"], true)
}

pub(crate) fn soundcloud_fallback_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["playback", "soundcloudFallback"], true)
}

pub(crate) fn high_quality_covers(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "highQualityCovers"], true)
}

pub(crate) fn experimental_unlocked(s: &AppSettings) -> bool {
    pref_bool(s, &["experimental", "unlocked"], false)
}

pub(crate) fn supabase_url(s: &AppSettings) -> String {
    pref_str(s, &["supabase", "url"], "").trim().to_string()
}

pub(crate) fn supabase_anon_key(s: &AppSettings) -> String {
    pref_str(s, &["supabase", "anonKey"], "").trim().to_string()
}

pub(crate) fn supabase_config(s: &AppSettings) -> Option<cadenza_core::supabase::SupabaseConfig> {
    cadenza_core::supabase::SupabaseConfig::resolved(&supabase_url(s), &supabase_anon_key(s))
}

pub(crate) fn search_matches(query: &str) -> Vec<&'static SearchEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    SEARCH_INDEX
        .iter()
        .filter(|e| {
            let ko = |s: &str| crate::i18n::ko(s).is_some_and(|k| k.contains(&q));
            e.title.to_lowercase().contains(&q) || e.keywords.to_lowercase().contains(&q) || e.cat.label().to_lowercase().contains(&q) || ko(e.title) || ko(e.cat.label())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_settings_across_categories() {
        assert!(search_matches("equalizer").iter().any(|e| e.cat == Category::AudioLab));
        assert!(!search_matches("phone").iter().any(|e| e.cat == Category::Devices));
        assert!(search_matches("bloom").iter().any(|e| e.cat == Category::NowPlaying));
        assert!(search_matches("onboarding").iter().any(|e| e.cat == Category::Experimental));
        assert!(search_matches("descriptions").is_empty());
        assert!(search_matches("한글").iter().any(|e| e.cat == Category::NowPlaying));
    }

    #[test]
    fn eq_auto_preamp_prevents_clipping() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["audioLab", "eq", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "eq", "autoPreamp"], json!(true));
        set_eq_gains(&mut s, [6.0, 0.0, 0.0, 0.0, 0.0, 0.0], "custom");
        let built = build_eq_settings(&s);
        assert!(built.enabled);
        assert!(built.preamp_db <= -5.5, "expected negative preamp headroom, got {}", built.preamp_db);
    }

    #[test]
    fn profile_card_metadata_initializes_and_formats_dates() {
        assert_eq!(format_date_from_unix_days(0), "Jan 1, 1970");
        assert_eq!(format_date_from_unix_days(20_426), "Dec 4, 2025");
        let mut s = AppSettings::default();
        set_pref(&mut s, &["profile", "name"], json!("Kuldip"));
        assert!(ensure_profile_card_meta(&mut s));
        let num = profile_card_number(&s);
        assert_eq!(num.len(), 11);
        assert!(num.chars().all(|c| c.is_ascii_digit()));
        assert!(!ensure_profile_card_meta(&mut s));
    }
}
