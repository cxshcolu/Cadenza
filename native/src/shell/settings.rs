// the settings modal, a rounded card over a dim scrim with a category sidebar and live search on the left and card groups on the right, and on a phone a full screen page under the tabs

use super::devices;
use super::settings_integrations::{self, IntegrationsUi};
use super::settings_prefs::{
    animated_covers_enabled, animations_enabled, apply_reverb_preset, autoplay_enabled, background_restriction_enabled, blur_enabled,
    blur_quality, build_eq_settings, build_fx_settings, canvas_background_enabled, canvas_high_quality, element_blur_enabled, eq_gains,
    high_bloom_enabled, pref_bool, pref_f32, pref_str, romanize_enabled, search_matches, set_eq_gains, set_pref, square_player,
    Category, EQ_FREQS, EQ_LABELS, EQ_PRESETS,
};
use super::transition_picture;
use super::Shell;
use crate::audio::eq::curve_db;
use crate::audio::fx::REVERB_PRESETS;
use crate::audio::meter::MeterSnapshot;
use crate::backend::format_bytes;
use crate::gfx::{BlurQuality, Color, Fill, ImageId, Rect, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, paint, row, text, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover, slider, text_field, toggle_switch, TextFieldOpts};
use cadenza_core::library::AppSettings;
use serde_json::json;

// cadenza preferences palette — restrained desktop tonal split, zero fluff
const MODAL_BG: Color = Color::hex(0x161922);
const SIDEBAR_BG: Color = Color::hex(0x11141c);
const CARD_BG: Color = Color::hex(0x1c202b);
const BADGE_BG: Color = Color::hex(0x252a38);
const BADGE_INK: Color = Color::hex(0xf5a623);
const CLOSE_BG: Color = Color::hex(0x252a38);
const DANGER: Color = Color::hex(0xf87171);
const GREEN: Color = Color::hex(0x34d399);

pub(crate) struct SettingsUi {
    pub open: bool,
    pub category: Category,
    pub search: String,
    pub audio_lab_sub: Option<&'static str>,
    pub devices: devices::DevicesUi,
    pub integrations: IntegrationsUi,
    // typing saves a moment after the last key, so each letter isn't a write to disk
    save_at: Option<f32>,
    // tracks category/subpage changes so switching panels slides & fades smoothly
    last_view: (Category, Option<&'static str>),
    view_changed_at: f32,
    view_slide_dir: f32,
    // secret multi-tap unlock for hidden Experimental tab (tap Cadenza badge in Settings 5 times)
    exp_tap_count: u8,
    exp_tap_at: f32,
    // on a phone the list of categories shows first and a tap opens one, and once settings cover the screen the page under them rests
    pub phone_page: bool,
    pub phone_covers: bool,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            open: false,
            category: Category::AudioLab,
            search: String::new(),
            audio_lab_sub: None,
            devices: devices::DevicesUi::default(),
            integrations: IntegrationsUi::default(),
            save_at: None,
            last_view: (Category::AudioLab, None),
            view_changed_at: -10.0,
            view_slide_dir: 1.0,
            exp_tap_count: 0,
            exp_tap_at: -10.0,
            phone_page: false,
            phone_covers: false,
        }
    }
}

impl SettingsUi {
    pub(crate) fn open_at(&mut self, cat: Category, backend: &crate::backend::Backend) {
        self.open = true;
        self.category = cat;
        self.phone_page = true;
        self.audio_lab_sub = None;
        self.devices.reset_sub();
        self.integrations.reset();
        backend.storage_stats();
        backend.link_state();
    }

    pub(crate) fn close(&mut self, backend: &crate::backend::Backend) {
        if self.devices.is_pairing() {
            backend.link_close_pairing();
        }
        self.open = false;
        self.devices.reset_sub();
        self.integrations.reset();
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    // handle scrim / close clicks from previous frame before computing open animation
    if shell.settings_ui.open && (ui.clicked(id("sp-close")) || ui.clicked(id("sp-scrim"))) {
        shell.settings_ui.close(&shell.backend);
        ui.blur();
    }

    if ui.clicked(id("sp-phone-back")) {
        shell.settings_ui.phone_page = false;
    }
    save_if_due(shell, ui);

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.settings_ui.open {
        0.22
    } else {
        0.16
    };
    let open = ui.flag(id("settings-modal"), shell.settings_ui.open, dur);
    if open <= 0.001 {
        shell.settings_ui.phone_covers = false;
        return;
    }
    nav_clicks(shell, ui);
    if shell.phone {
        draw_phone(shell, ui, scene, text_system, w, h, open);
        return;
    }

    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let full = Rect::new(0.0, 0.0, w, h);
    // keep the scrim ultra-light in Liquid Glass mode so album covers and colors stay vivid behind the glass
    scene.fill(full, 0.0, Color::BLACK.with_alpha((if liquid { 0.18 } else { 0.60 }) * open));
    // scrim captures pointer clicks outside the card
    ui.render(scene, text_system, div().id(id("sp-scrim")).w_full().h_full(), full);

    let card_w = (w - 48.0).min(1020.0).max(600.0);
    let card_h = (h - 52.0).min(740.0).max(480.0);
    let card_rect = Rect::new((w - card_w) * 0.5, (h - card_h) * 0.5, card_w, card_h);

    // Secret 5-tap unlock/hide for the hidden Experimental tab on the Settings Cadenza logo
    if ui.clicked(id("sp-secret-exp")) {
        let now = ui.time();
        if now - shell.settings_ui.exp_tap_at > 2.5 {
            shell.settings_ui.exp_tap_count = 0;
        }
        shell.settings_ui.exp_tap_at = now;
        shell.settings_ui.exp_tap_count = shell.settings_ui.exp_tap_count.saturating_add(1);
        let unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
        let count = shell.settings_ui.exp_tap_count;
        if count >= 5 {
            shell.settings_ui.exp_tap_count = 0;
            let next = !unlocked;
            set_pref(&mut shell.settings, &["experimental", "unlocked"], json!(next));
            shell.backend.update_settings(shell.settings.clone());
            if next {
                shell.settings_ui.category = Category::Experimental;
                shell.toast("Experimental tab unlocked in Appearance!".into());
            } else {
                if shell.settings_ui.category == Category::Experimental {
                    shell.settings_ui.category = Category::Appearance;
                }
                shell.toast("Experimental tab hidden.".into());
            }
        } else if count >= 2 {
            let left = 5 - count;
            let verb = if unlocked { "hide" } else { "unlock" };
            let plural = if left == 1 { "tap" } else { "taps" };
            shell.toast(format!("{left} more {plural} to {verb} Experimental"));
        }
    }

    let exp_unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
    if !exp_unlocked && shell.settings_ui.category == Category::Experimental {
        shell.settings_ui.category = Category::Appearance;
    }

    // Handle top-level section tab clicks before building layout (Now Playing lives in Appearance; Experimental is hidden until unlocked)
    const APPEARANCE_BASE: &[Category] = &[Category::Appearance, Category::NowPlaying];
    const APPEARANCE_EXP: &[Category] = &[Category::Appearance, Category::NowPlaying, Category::Experimental];
    let sections: [(&str, &'static str, &[Category]); 4] = [
        ("Account & System", "settings", &[Category::Advanced, Category::Behavior, Category::Integrations, Category::Profiles]),
        ("Appearance", "sparkles", if exp_unlocked { APPEARANCE_EXP } else { APPEARANCE_BASE }),
        ("Audio", "volume", &[Category::AudioLab, Category::Playback]),
        ("Library & Data", "library", &[Category::Local, Category::Storage, Category::Telemetry]),
    ];
    let prev_sec = sections
        .iter()
        .position(|(_, _, cats)| cats.contains(&shell.settings_ui.category))
        .unwrap_or(0);
    for (si, (_, _, cats)) in sections.iter().enumerate() {
        if ui.clicked(id_at("sp-sec-tab", si)) {
            if !cats.contains(&shell.settings_ui.category) {
                shell.settings_ui.view_slide_dir = if si >= prev_sec { 1.0 } else { -1.0 };
                let next = cats[0];
                shell.settings_ui.category = next;
                shell.settings_ui.audio_lab_sub = None;
                shell.settings_ui.devices.reset_sub();
                shell.settings_ui.integrations.reset();
                if next == Category::Storage {
                    shell.backend.storage_stats();
                }
            }
        }
    }

    let mut dirty_settings = false;
    let mut reset_defaults = false;
    // Control Center Quick-Toggle clicks (Liquid Glass, Lossless FLAC, 8D Spatial, Animations)
    if ui.clicked(id("sp-cc-glass")) {
        let next = !super::settings_prefs::liquid_glass_enabled(&shell.settings);
        set_pref(&mut shell.settings, &["appearance", "liquidGlass"], json!(next));
        dirty_settings = true;
    }
    if ui.clicked(id("sp-cc-lossless")) {
        let is_lossless = shell.settings.audio_quality == "lossless";
        shell.settings.audio_quality = if is_lossless { "high".to_string() } else { "lossless".to_string() };
        dirty_settings = true;
    }
    if ui.clicked(id("sp-cc-8d")) {
        let cur = pref_bool(&shell.settings, &["audioLab", "spatial8d"], false);
        set_pref(&mut shell.settings, &["audioLab", "spatial8d"], json!(!cur));
        dirty_settings = true;
    }
    if ui.clicked(id("sp-cc-anim")) {
        let next = !animations_enabled(&shell.settings);
        set_pref(&mut shell.settings, &["appearance", "animations"], json!(next));
        dirty_settings = true;
    }
    if ui.clicked(id("sp-side-profile")) {
        shell.settings_ui.category = Category::Profiles;
        shell.settings_ui.audio_lab_sub = None;
        shell.settings_ui.devices.reset_sub();
        shell.settings_ui.integrations.reset();
    }

    let sidebar_el = build_desktop_sidebar(shell, ui, exp_unlocked);
    let control_center = build_control_center_strip(shell, ui);
    let right_body = build_right_pane(shell, ui, &mut dirty_settings, &mut reset_defaults, (18.0, 34.0, 36.0, 34.0), None);
    apply_changes(shell, ui, dirty_settings, reset_defaults);

    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let accent = crate::theme::accent();
    let close_h = hover(ui, id("sp-close"));
    let close_s = bounce(ui, id("sp-close"), 1.06, 0.92);
    let close_btn = row()
        .id(id("sp-close"))
        .size(32.0, 32.0)
        .radius(10.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.06 + 0.09 * close_h))
        .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * close_h))
        .scale(close_s)
        .child(icon("close", 13.5, Color::WHITE.with_alpha(0.75 + 0.25 * close_h)));

    let right_header = row()
        .w_full()
        .no_shrink()
        .pad(18.0, 26.0, 14.0, 34.0)
        .gap(12.0)
        .align_center()
        .child(
            row()
                .size(32.0, 32.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(accent.with_alpha(0.16))
                .stroke(1.0, accent.with_alpha(0.36))
                .child(icon(shell.settings_ui.category.icon(), 15.0, accent)),
        )
        .child(text(shell.settings_ui.category.label(), bold(18.5, TEXT).tracking(-0.02)))
        .child(div().grow(1.0))
        .child(close_btn);

    let right_pane = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(right_header)
        .child(div().w_full().h(1.0).no_shrink().bg(Color::WHITE.with_alpha(if liquid { 0.10 } else { 0.06 })))
        .child(control_center)
        .child(right_body);

    let mut card = row()
        .id(id("sp-card"))
        .w_full()
        .h_full()
        .radius(if liquid { 22.0 } else { 18.0 });
    if liquid {
        card = card
            .glass(crate::theme::liquid_blur(), crate::theme::liquid_sat())
            .bg(crate::theme::liquid_modal_tint())
            .stroke(1.25, crate::theme::liquid_rim())
            .child(
                div()
                    .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                    .h(84.0)
                    .bg_vertical(crate::theme::liquid_sheen(), Color::TRANSPARENT),
            );
    } else {
        card = card
            .bg(MODAL_BG)
            .stroke(1.0, Color::WHITE.with_alpha(0.08));
    }
    let card = card
        .shadow(22.0, 64.0, Color::BLACK.with_alpha(0.62 * open))
        .clip()
        .opacity(open)
        .scale(0.985 + 0.015 * open)
        .offset(0.0, 8.0 * (1.0 - open))
        .child(sidebar_el)
        .child(div().w(1.0).h_full().no_shrink().bg(Color::WHITE.with_alpha(if liquid { 0.12 } else { 0.06 })))
        .child(right_pane);

    ui.render(scene, text_system, card, card_rect);
}

// Brand-new Desktop Settings Split-Pane Sidebar: Profile chip, sticky search, grouped categories, and Cadenza 2.0 footer
fn build_desktop_sidebar<'a>(shell: &mut Shell, ui: &mut Ui, exp_unlocked: bool) -> El<'a> {
    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let accent = crate::theme::accent();

    // Brand header (5-tap secret unlock for the hidden Experimental tab)
    let brand = row()
        .id(id("sp-secret-exp"))
        .w_full()
        .gap(10.0)
        .align_center()
        .pad(4.0, 6.0, 12.0, 6.0)
        .child(
            row()
                .size(30.0, 30.0)
                .radius(9.0)
                .center()
                .no_shrink()
                .bg(accent.with_alpha(0.18))
                .stroke(1.0, accent.with_alpha(0.38))
                .child(icon("cadenza", 16.0, accent)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Settings", bold(16.5, TEXT).tracking(-0.02)))
                .child(text("Cadenza Studio", font(10.5, TEXT_SECONDARY))),
        );

    // Compact Profile Card inside Sidebar
    let rid = super::settings_prefs::registered_id(&shell.settings);
    let dc_user = super::settings_integrations::active_discord_user(shell);
    let profile_name = dc_user
        .as_ref()
        .map(|u| if !u.display_name.is_empty() { u.display_name.clone() } else { u.username.clone() })
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let g = pref_str(&shell.settings, &["profile", "googleName"], "").trim().to_string();
            (!g.is_empty()).then_some(g)
        })
        .unwrap_or_else(|| "Cadenza Profile".to_string());
    let profile_sub = if !rid.is_empty() {
        format!("Cadenza ID · {rid}")
    } else {
        "Guest Mode · Sign in".to_string()
    };
    let prof_on = shell.settings_ui.category == Category::Profiles;
    let prof_h = hover(ui, id("sp-side-profile"));
    let profile_pill = row()
        .id(id("sp-side-profile"))
        .w_full()
        .pad(8.0, 10.0, 8.0, 10.0)
        .margin(0.0, 0.0, 10.0, 0.0)
        .gap(10.0)
        .radius(12.0)
        .align_center()
        .bg(if prof_on {
            accent.with_alpha(0.18)
        } else {
            Color::WHITE.with_alpha(0.045 + 0.055 * prof_h)
        })
        .stroke(
            1.0,
            if prof_on {
                accent.with_alpha(0.55)
            } else {
                Color::WHITE.with_alpha(0.07 + 0.07 * prof_h)
            },
        )
        .child(
            row()
                .size(30.0, 30.0)
                .radius(15.0)
                .center()
                .no_shrink()
                .bg(accent.with_alpha(0.22))
                .child(icon("profile", 14.0, accent)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(profile_name, bold(12.5, TEXT).lines(1)))
                .child(text(profile_sub, font(10.5, if !rid.is_empty() { accent } else { TEXT_SECONDARY }).lines(1))),
        );

    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search settings…",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 34.0,
            radius: 10.0,
            px: 10.0,
            icon_size: 13.0,
            font_size: 12.0,
            bg: Some(Color::WHITE.with_alpha(0.06)),
            ..TextFieldOpts::default()
        },
    );

    let mut list = col()
        .scroll_y(id("sp-desktop-side-scroll"))
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(3.0)
        .pad(10.0, 0.0, 10.0, 0.0);

    let query = shell.settings_ui.search.trim();
    if !query.is_empty() {
        let hits: Vec<_> = search_matches(query)
            .into_iter()
            .filter(|h| exp_unlocked || h.cat != Category::Experimental)
            .collect();
        if hits.is_empty() {
            list = list.child(text("No matches found.", font(12.0, TEXT_SECONDARY)).margin(6.0, 0.0, 0.0, 6.0));
        } else {
            for (idx, hit) in hits.into_iter().take(12).enumerate() {
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                list = list.child(
                    col()
                        .id(me)
                        .w_full()
                        .pad(7.0, 10.0, 7.0, 10.0)
                        .radius(9.0)
                        .gap(1.0)
                        .bg(Color::WHITE.with_alpha(0.05 + 0.06 * h))
                        .child(text(hit.title, bold(12.5, TEXT).lines(1)))
                        .child(text(hit.cat.label(), font(10.5, accent).lines(1))),
                );
            }
        }
    } else {
        const AP_BASE: &[Category] = &[Category::Appearance, Category::NowPlaying];
        const AP_EXP: &[Category] = &[Category::Appearance, Category::NowPlaying, Category::Experimental];
        let groups: &[(&str, &[Category])] = &[
            ("PERSONALIZATION", if exp_unlocked { AP_EXP } else { AP_BASE }),
            ("AUDIO & PLAYBACK", &[Category::AudioLab, Category::Playback]),
            ("INTEGRATIONS & LIBRARY", &[Category::Integrations, Category::Local, Category::Storage]),
            ("SYSTEM & PRIVACY", &[Category::Behavior, Category::Telemetry, Category::Advanced]),
        ];
        for (gi, (glabel, cats)) in groups.iter().enumerate() {
            list = list.child(
                text(*glabel, bold(9.5, Color::WHITE.with_alpha(0.42)).tracking(0.10))
                    .margin(if gi == 0 { 2.0 } else { 10.0 }, 0.0, 4.0, 8.0),
            );
            for cat in *cats {
                let idx = Category::ALL.iter().position(|c| c == cat).unwrap_or(0);
                let me = id_at("sp-cat", idx);
                let on = shell.settings_ui.category == *cat;
                let h = hover(ui, me);
                let s = bounce(ui, me, 1.01, 0.97);
                list = list.child(
                    row()
                        .id(me)
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .gap(9.0)
                        .radius(9.0)
                        .align_center()
                        .bg(if on {
                            accent.with_alpha(0.18)
                        } else {
                            Color::WHITE.with_alpha(0.06 * h)
                        })
                        .stroke(
                            1.0,
                            if on {
                                accent.with_alpha(0.45)
                            } else {
                                Color::TRANSPARENT
                            },
                        )
                        .scale(s)
                        .child_if(on, || div().size(3.0, 14.0).radius(1.5).bg(accent))
                        .child(icon(cat.icon(), 13.5, if on { accent } else { TEXT_SECONDARY.lerp(TEXT, h) }))
                        .child(text(cat.label(), if on { bold(12.5, TEXT) } else { font(12.5, TEXT_SECONDARY.lerp(TEXT, h)) })),
                );
            }
        }
    }

    let footer = row()
        .w_full()
        .no_shrink()
        .pad(8.0, 8.0, 4.0, 8.0)
        .align_center()
        .child(text(format!("Cadenza v{}", env!("CARGO_PKG_VERSION")), font(10.5, Color::WHITE.with_alpha(0.38))));

    col()
        .w(246.0)
        .no_shrink()
        .h_full()
        .pad(14.0, 14.0, 12.0, 14.0)
        .bg(if liquid { Color::rgba(1.0, 1.0, 1.0, 0.03) } else { SIDEBAR_BG })
        .child(brand)
        .child(profile_pill)
        .child(search_el)
        .child(list)
        .child(footer)
}

// Brand-new Control Center Quick-Toggle Bento Strip at the top of Desktop Settings
fn build_control_center_strip<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    let accent = crate::theme::accent();
    let lg_on = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let flac_on = shell.settings.audio_quality == "lossless";
    let d8_on = pref_bool(&shell.settings, &["audioLab", "spatial8d"], false);
    let anim_on = animations_enabled(&shell.settings);

    let tiles: [(Id, &'static str, &'static str, &'static str, bool, Color); 4] = [
        (id("sp-cc-glass"), "sparkles", "Liquid Glass", if lg_on { "On" } else { "Off" }, lg_on, accent),
        (id("sp-cc-lossless"), "hq", "Lossless FLAC", if flac_on { "Active" } else { "High" }, flac_on, Color::hex(0x38bdf8)),
        (id("sp-cc-8d"), "radio", "8D Spatial", if d8_on { "Orbiting" } else { "Off" }, d8_on, Color::hex(0xa78bfa)),
        (id("sp-cc-anim"), "play", "Animations", if anim_on { "Smooth" } else { "Reduced" }, anim_on, Color::hex(0x34d399)),
    ];

    let mut strip = row()
        .w_full()
        .no_shrink()
        .pad(12.0, 34.0, 4.0, 34.0)
        .gap(10.0);
    for (me, glyph, title, sub_lbl, on, tint) in tiles {
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.96);
        strip = strip.child(
            row()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .h(52.0)
                .px(12.0)
                .gap(10.0)
                .radius(13.0)
                .align_center()
                .bg(if on {
                    tint.with_alpha(0.16 + 0.06 * h)
                } else {
                    Color::WHITE.with_alpha(0.04 + 0.05 * h)
                })
                .stroke(
                    1.0,
                    if on {
                        tint.with_alpha(0.52)
                    } else {
                        Color::WHITE.with_alpha(0.08 + 0.06 * h)
                    },
                )
                .scale(s)
                .child(
                    row()
                        .size(28.0, 28.0)
                        .radius(9.0)
                        .center()
                        .no_shrink()
                        .bg(if on { tint.with_alpha(0.24) } else { Color::WHITE.with_alpha(0.07) })
                        .child(icon(glyph, 13.5, if on { tint } else { TEXT_SECONDARY })),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(title, bold(12.0, TEXT).lines(1)))
                        .child(text(sub_lbl, font(10.5, if on { tint } else { TEXT_SECONDARY }).lines(1))),
                ),
        );
    }
    strip
}

// a change still waiting to be saved goes to disk once its moment has passed or the settings close, before anything can return early
fn save_if_due(shell: &mut Shell, ui: &mut Ui) {
    let now = ui.time();
    if shell.settings_ui.save_at.is_some_and(|at| now >= at || !shell.settings_ui.open) {
        shell.settings_ui.save_at = None;
        shell.backend.update_settings(shell.settings.clone());
    } else if shell.settings_ui.save_at.is_some() {
        ui.keep_moving();
    }
}

// a category or a search result picked in the sidebar, which on a phone also opens its page
fn nav_clicks(shell: &mut Shell, ui: &mut Ui) {
    if !shell.settings_ui.open {
        return;
    }
    let prev_cat = shell.settings_ui.category;
    let prev_idx = Category::ALL.iter().position(|c| *c == prev_cat).unwrap_or(0);
    for (idx, cat) in Category::ALL.iter().enumerate() {
        if ui.clicked(id_at("sp-cat", idx)) {
            if prev_cat == Category::Devices && *cat != Category::Devices && shell.settings_ui.devices.is_pairing() {
                shell.backend.link_close_pairing();
            }
            shell.settings_ui.view_slide_dir = if idx >= prev_idx { 1.0 } else { -1.0 };
            shell.settings_ui.category = *cat;
            shell.settings_ui.phone_page = true;
            shell.settings_ui.audio_lab_sub = None;
            shell.settings_ui.devices.reset_sub();
            shell.settings_ui.integrations.reset();
            if *cat == Category::Storage {
                shell.backend.storage_stats();
            } else if *cat == Category::Devices {
                shell.backend.link_state();
            }
        }
    }
    // search result clicks jump straight into the matching category/subpage (hiding Experimental unless unlocked)
    let exp_unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
    let hits: Vec<_> = search_matches(&shell.settings_ui.search)
        .into_iter()
        .filter(|h| exp_unlocked || h.cat != Category::Experimental)
        .collect();
    for (idx, hit) in hits.iter().enumerate() {
        if ui.clicked(id_at("sp-hit", idx)) {
            shell.settings_ui.category = hit.cat;
            shell.settings_ui.phone_page = true;
            shell.settings_ui.audio_lab_sub = hit.sub.filter(|_| hit.cat == Category::AudioLab);
            shell.settings_ui.integrations.reset();
            shell.settings_ui.integrations.sub = hit.sub.filter(|_| hit.cat == Category::Integrations);
            shell.settings_ui.search.clear();
            ui.blur();
        }
    }
}

// changes apply at once and reach the disk a moment after the last one, and a reset puts every setting back first
fn apply_changes(shell: &mut Shell, ui: &Ui, mut dirty: bool, reset: bool) {
    if reset {
        #[cfg(target_os = "linux")]
        let was_top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
        shell.settings = AppSettings::default();
        #[cfg(target_os = "linux")]
        if was_top_bar {
            shell.set_top_bar_controls(false);
        }
        dirty = true;
        shell.toast("All settings reset to default.".into());
    }
    if dirty {
        shell.apply_settings();
        shell.settings_ui.save_at = Some(ui.time() + 0.6);
    }
}

// on a phone settings fill the screen under the tabs, using Vitro Liquid Glass when enabled so the live page refracts behind it
fn draw_phone(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, open: f32) {
    // full-screen hit blocker behind Settings so swiping in Settings NEVER scrolls Home underneath
    ui.render(scene, text_system, div().id(id("sp-phone-blocker")).w_full().h_full(), Rect::new(0.0, 0.0, w, h));
    let (mut dirty, mut reset) = (false, false);
    let top = shell.insets.top + 8.0;
    let anim = animations_enabled(&shell.settings);

    // Unified phone settings navigation transition: animates EVERY push, pop, back-to-home, and sub-page change
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct NavKey {
        page: bool,
        cat: usize,
        audio_sub: Option<&'static str>,
        int_sub: Option<&'static str>,
    }
    impl Default for NavKey {
        fn default() -> Self {
            Self { page: false, cat: usize::MAX, audio_sub: None, int_sub: None }
        }
    }
    let cur_key = NavKey {
        page: shell.settings_ui.phone_page,
        cat: shell.settings_ui.category as usize,
        audio_sub: shell.settings_ui.audio_lab_sub,
        int_sub: shell.settings_ui.integrations.sub,
    };
    let now_t = ui.time();
    let (nav_e, nav_dir) = {
        let mem: &mut (NavKey, f32, f32, bool) = ui.memory(id("sp-phone-nav-anim")); // (last_key, changed_at, dir, initialized)
        if !mem.3 {
            mem.0 = cur_key;
            mem.1 = now_t - 10.0;
            mem.2 = 1.0;
            mem.3 = true;
        } else if mem.0 != cur_key {
            let dir = if !mem.0.page && cur_key.page {
                1.0 // entering category from Settings home
            } else if mem.0.page && !cur_key.page {
                -1.0 // returning to Settings home
            } else if (mem.0.audio_sub.is_none() && cur_key.audio_sub.is_some())
                || (mem.0.int_sub.is_none() && cur_key.int_sub.is_some())
            {
                1.0 // drilling into sub-page
            } else if (mem.0.audio_sub.is_some() && cur_key.audio_sub.is_none())
                || (mem.0.int_sub.is_some() && cur_key.int_sub.is_none())
            {
                -1.0 // going back from sub-page
            } else {
                shell.settings_ui.view_slide_dir
            };
            mem.0 = cur_key;
            mem.1 = now_t;
            mem.2 = dir;
        }
        let age = (now_t - mem.1).max(0.0);
        let dir = mem.2;
        let t = if anim { (age / 0.26).clamp(0.0, 1.0) } else { 1.0 };
        if t < 0.999 {
            ui.keep_moving();
        }
        (crate::ui::Curve::Ios.at(t), dir)
    };

    // set_floating_foot already clears the floating mini-player + bottom nav pill, so keep bottom pad clean (24px)
    let raw_body = if shell.settings_ui.phone_page {
        let back = back_button(ui, id("sp-phone-back"), "Settings");
        build_right_pane(shell, ui, &mut dirty, &mut reset, (top, 16.0, 24.0, 16.0), Some(back))
    } else {
        build_phone_settings_home(shell, ui, (top, 16.0, 24.0, 16.0))
    };
    let slide_x = 30.0 * nav_dir * (1.0 - nav_e);
    let body = div()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .opacity(0.12 + 0.88 * nav_e)
        .offset(slide_x, 0.0)
        .child(raw_body);
    apply_changes(shell, ui, dirty, reset);
    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let mut page = col().id(id("sp-card")).w_full().h_full();
    if liquid {
        page = page
            .glass(crate::theme::liquid_blur().min(16.0), crate::theme::liquid_sat())
            .bg(Color::hex(0x0b0e16).with_alpha(0.74));
    } else {
        page = page.bg(Color::hex(0x0b0d12));
    }
    let page = page.opacity(open).offset(0.0, 24.0 * (1.0 - open)).child(body);
    ui.render(scene, text_system, page, Rect::new(0.0, 0.0, w, h));
    shell.settings_ui.phone_covers = open >= 0.999 && !liquid;
}

// Reworked native mobile Settings home screen: large header + 5-tap Experimental unlock + Profile hero card + grouped Vitro Liquid Glass cards
fn build_phone_settings_home<'a>(shell: &mut Shell, ui: &mut Ui, pad: (f32, f32, f32, f32)) -> El<'a> {
    let accent = crate::theme::accent();

    // Secret 5-tap unlock on the Cadenza logo / "Settings" title to reveal the Experimental tab
    if ui.clicked(id("sp-phone-secret")) {
        let now = ui.time();
        if now - shell.settings_ui.exp_tap_at > 2.2 {
            shell.settings_ui.exp_tap_count = 0;
        }
        shell.settings_ui.exp_tap_count += 1;
        shell.settings_ui.exp_tap_at = now;
        if shell.settings_ui.exp_tap_count >= 5 {
            shell.settings_ui.exp_tap_count = 0;
            let was = super::settings_prefs::experimental_unlocked(&shell.settings);
            let next = !was;
            set_pref(&mut shell.settings, &["experimental", "unlocked"], json!(next));
            shell.backend.update_settings(shell.settings.clone());
            if next {
                shell.settings_ui.category = Category::Experimental;
                shell.settings_ui.phone_page = true;
                shell.toast("Experimental unlocked.".into());
            } else {
                shell.toast("Experimental hidden.".into());
            }
        }
    }

    if ui.clicked(id("sp-phone-profile-hero")) {
        shell.settings_ui.category = Category::Profiles;
        shell.settings_ui.phone_page = true;
    }

    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search settings…",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 40.0,
            radius: 12.0,
            px: 13.0,
            icon_size: 14.5,
            font_size: 13.5,
            bg: Some(Color::WHITE.with_alpha(0.07)),
            ..TextFieldOpts::default()
        },
    );

    let head = row()
        .id(id("sp-phone-secret"))
        .self_start()
        .no_shrink()
        .gap(10.0)
        .align_center()
        .pad(4.0, 10.0, 4.0, 2.0)
        .radius(12.0)
        .child(
            row()
                .size(32.0, 32.0)
                .radius(10.0)
                .center()
                .bg(accent.with_alpha(0.16))
                .child(icon("cadenza", 18.0, accent)),
        )
        .child(text("Settings", bold(26.0, TEXT).tracking(-0.03)));

    let mut scroll = col()
        .scroll_y(id("sp-phone-home-scroll"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pad(pad.0, pad.1, pad.2, pad.3)
        .gap(14.0)
        .child(head)
        .child(div().w_full().no_shrink().child(search_el));

    let query = shell.settings_ui.search.trim();
    if !query.is_empty() {
        let exp_unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
        let hits: Vec<_> = search_matches(query)
            .into_iter()
            .filter(|h| exp_unlocked || h.cat != Category::Experimental)
            .collect();
        if hits.is_empty() {
            scroll = scroll.child(text("No matching settings found.", font(13.5, TEXT_SECONDARY)).margin(8.0, 0.0, 0.0, 4.0));
        } else {
            let mut results_card = card_group();
            for (idx, hit) in hits.into_iter().enumerate() {
                if idx > 0 {
                    results_card = results_card.child(row_divider());
                }
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                results_card = results_card.child(
                    row()
                        .id(me)
                        .w_full()
                        .min_h(52.0)
                        .px(14.0)
                        .py(10.0)
                        .gap(12.0)
                        .align_center()
                        .bg(Color::WHITE.with_alpha(0.05 * h))
                        .child(light_badge(hit.cat.icon()))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(hit.title, bold(14.0, TEXT).lines(1)))
                                .child(text(hit.cat.label(), font(11.5, TEXT_SECONDARY).lines(1))),
                        )
                        .child(icon("chevron", 13.0, Color::WHITE.with_alpha(0.38))),
                );
            }
            scroll = scroll.child(results_card);
        }
        return scroll;
    }

    // Profile Hero Card at the top of mobile Settings
    let prof_name = {
        let n = super::settings_prefs::profile_name(&shell.settings);
        if n.is_empty() { "Listener".to_string() } else { n }
    };
    let initial = prof_name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "C".into());
    let cid = super::settings_prefs::active_cadenza_id(&shell.settings);
    let id_badge = if !cid.is_empty() {
        format!("Cadenza ID · {cid}")
    } else {
        "Guest profile · Tap to manage".to_string()
    };
    let hero_h = hover(ui, id("sp-phone-profile-hero"));
    let profile_hero = card_group().child(
        row()
            .id(id("sp-phone-profile-hero"))
            .w_full()
            .px(14.0)
            .py(14.0)
            .gap(13.0)
            .align_center()
            .bg(Color::WHITE.with_alpha(0.04 * hero_h))
            .child(
                row()
                    .size(46.0, 46.0)
                    .radius(14.0)
                    .center()
                    .no_shrink()
                    .bg(accent.with_alpha(0.20))
                    .stroke(1.0, accent.with_alpha(0.45))
                    .child(text(initial, bold(19.0, accent))),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(text(prof_name, bold(16.0, TEXT).lines(1)))
                    .child(text(id_badge, font(12.0, TEXT_SECONDARY).lines(1))),
            )
            .child(icon("chevron", 14.0, Color::WHITE.with_alpha(0.42))),
    );
    scroll = scroll.child(profile_hero);

    let exp_unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
    let lg_on = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let style_lbl = if square_player(&shell.settings) { "Studio Square" } else { "Edge to edge" };
    let t_mode = pref_str(&shell.settings, &["playback", "transition"], "gapless");
    let t_lbl = match t_mode {
        "crossfade" => "Crossfade",
        "quick" => "Quick Mix",
        "smooth" => "Smooth Fade",
        "vinyl" => "Vinyl Cut",
        _ => "Gapless",
    };

    let sub_for = |cat: Category| -> &'static str {
        match cat {
            Category::Appearance => if lg_on { "Theme, Liquid Glass & performance" } else { "Theme, accent & performance" },
            Category::NowPlaying => style_lbl,
            Category::Experimental => "Welcome setup & lab previews",
            Category::AudioLab => "Equalizer, Reverb, Speed & 8D",
            Category::Playback => t_lbl,
            Category::Behavior => "Language & content filters",
            Category::Integrations => "Spotify import & connected apps",
            Category::Advanced => "Updates, recommendations & lyrics",
            Category::Storage => "Cache & JSON library backups",
            Category::Telemetry => "Privacy & recommendation signals",
            _ => "",
        }
    };

    const AP_BASE: &[Category] = &[Category::Appearance, Category::NowPlaying];
    const AP_EXP: &[Category] = &[Category::Appearance, Category::NowPlaying, Category::Experimental];
    let groups: &[(&str, &[Category])] = &[
        ("APPEARANCE & PLAYER", if exp_unlocked { AP_EXP } else { AP_BASE }),
        ("AUDIO", &[Category::AudioLab, Category::Playback]),
        ("GENERAL & INTEGRATIONS", &[Category::Behavior, Category::Integrations, Category::Advanced]),
        ("DATA & PRIVACY", &[Category::Storage, Category::Telemetry]),
    ];

    for (title, cats) in groups {
        let mut grp = card_group();
        for (ci, cat) in cats.iter().enumerate() {
            if ci > 0 {
                grp = grp.child(row_divider());
            }
            let idx = Category::ALL.iter().position(|c| c == cat).unwrap_or(0);
            let me = id_at("sp-cat", idx);
            let h = hover(ui, me);
            let sub_txt = sub_for(*cat);
            grp = grp.child(
                row()
                    .id(me)
                    .w_full()
                    .min_h(56.0)
                    .px(14.0)
                    .py(10.0)
                    .gap(13.0)
                    .align_center()
                    .bg(Color::WHITE.with_alpha(0.05 * h))
                    .child(light_badge(cat.icon()))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(cat.label(), bold(14.5, TEXT).lines(1)))
                            .child_if(!sub_txt.is_empty(), || text(sub_txt, font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(icon("chevron", 13.5, Color::WHITE.with_alpha(0.38))),
            );
        }
        scroll = scroll.child(
            col()
                .w_full()
                .gap(6.0)
                .child(text(*title, bold(11.0, Color::WHITE.with_alpha(0.45)).tracking(0.08)).margin(2.0, 0.0, 0.0, 6.0))
                .child(grp),
        );
    }

    scroll
}

fn build_top_chrome<'a>(
    shell: &mut Shell,
    ui: &mut Ui,
    sections: &[(&'static str, &'static str, &[Category])],
) -> El<'a> {
    let accent = crate::theme::accent();
    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);

    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search settings…",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 34.0,
            radius: 10.0,
            px: 12.0,
            icon_size: 13.5,
            font_size: 12.5,
            bg: Some(Color::WHITE.with_alpha(0.06)),
            ..TextFieldOpts::default()
        },
    );

    let close_id = id("sp-close");
    let ch = hover(ui, close_id);
    let cs = bounce(ui, close_id, 1.04, 0.94);
    let close_btn = row()
        .id(close_id)
        .size(34.0, 34.0)
        .radius(10.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.07 + 0.08 * ch))
        .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * ch))
        .scale(cs)
        .child(icon("close", 12.5, Color::WHITE.with_alpha(0.75 + 0.25 * ch)));

    // Row 1: Brand title (5-tap secret button on the logo unlocks Experimental) + Search + Close
    let secret_id = id("sp-secret-exp");
    let sh = hover(ui, secret_id);
    let spress = bounce(ui, secret_id, 1.04, 0.92);
    let top_row = row()
        .w_full()
        .align_center()
        .gap(16.0)
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(
                    row()
                        .id(secret_id)
                        .size(32.0, 32.0)
                        .radius(9.0)
                        .center()
                        .bg(accent.with_alpha(0.16 + 0.08 * sh))
                        .stroke(1.0, accent.with_alpha(0.32 + 0.16 * sh))
                        .scale(spress)
                        .child(icon("cadenza", 18.0, accent)),
                )
                .child(text("Settings", bold(18.0, TEXT).tracking(-0.03))),
        )
        .child(div().grow(1.0))
        .child(div().w(260.0).child(search_el))
        .child(close_btn);

    let query = shell.settings_ui.search.trim();
    let exp_unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
    if !query.is_empty() {
        let hits: Vec<_> = search_matches(query)
            .into_iter()
            .filter(|h| exp_unlocked || h.cat != Category::Experimental)
            .collect();
        let mut results = row().w_full().wrap().gap(8.0).margin(12.0, 0.0, 0.0, 0.0);
        if hits.is_empty() {
            results = results.child(text("No matching settings found.", font(12.5, TEXT_SECONDARY)));
        } else {
            for (idx, hit) in hits.into_iter().take(8).enumerate() {
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                results = results.child(
                    row()
                        .id(me)
                        .gap(8.0)
                        .px(12.0)
                        .py(7.0)
                        .radius(9.0)
                        .align_center()
                        .bg(Color::WHITE.with_alpha(0.07 + 0.07 * h))
                        .stroke(1.0, Color::WHITE.with_alpha(0.09 + 0.08 * h))
                        .child(text(hit.title, bold(12.5, TEXT)))
                        .child(text(hit.cat.label(), font(11.0, accent))),
                );
            }
        }
        return col()
            .w_full()
            .no_shrink()
            .bg(if liquid { Color::rgba(1.0, 1.0, 1.0, 0.03) } else { SIDEBAR_BG })
            .pad(18.0, 22.0, 16.0, 22.0)
            .child(top_row)
            .child(results);
    }

    // Row 2: 4 Primary Section Tabs with smooth sliding active pill
    let active_sec = sections
        .iter()
        .position(|(_, _, cats)| cats.contains(&shell.settings_ui.category))
        .unwrap_or(0);
    let sec_track_id = id("sp-sec-track");
    let sec_indicator = ui
        .rect(sec_track_id)
        .zip(ui.rect(id_at("sp-sec-tab", active_sec)))
        .map(|(bar, tab)| {
            let x = ui.anim(id("sp-sec-pill-x"), (tab.x - bar.x).max(0.0), 0.26, crate::ui::Curve::Ios);
            let w = ui.anim(id("sp-sec-pill-w"), tab.w.max(24.0), 0.26, crate::ui::Curve::Ios);
            (x, w)
        });

    let mut sec_bar = row()
        .sensor(sec_track_id)
        .self_start()
        .p(4.0)
        .gap(4.0)
        .radius(12.0)
        .bg(if liquid { Color::WHITE.with_alpha(0.08) } else { Color::WHITE.with_alpha(0.05) })
        .stroke(1.0, if liquid { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.07) })
        .margin(14.0, 0.0, 0.0, 0.0);
    if liquid {
        sec_bar = sec_bar.glass(crate::theme::liquid_blur() * 0.55, crate::theme::liquid_sat());
    }
    if let Some((px, pw)) = sec_indicator {
        sec_bar = sec_bar.child(
            div()
                .absolute(Some(4.0), None, None, Some(px))
                .w(pw)
                .h(34.0)
                .radius(9.0)
                .bg(accent),
        );
    }
    for (si, (label, ic, _)) in sections.iter().enumerate() {
        let me = id_at("sp-sec-tab", si);
        let on = si == active_sec;
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.96);
        let fallback_bg = if on && sec_indicator.is_none() {
            accent
        } else if on {
            Color::TRANSPARENT
        } else {
            Color::WHITE.with_alpha(0.07 * h)
        };
        sec_bar = sec_bar.child(
            row()
                .id(me)
                .h(34.0)
                .px(14.0)
                .gap(7.0)
                .radius(9.0)
                .align_center()
                .bg(fallback_bg)
                .scale(s)
                .child(icon(ic, 13.5, if on { crate::theme::BG } else { TEXT_SECONDARY.lerp(TEXT, h) }))
                .child(text(*label, bold(12.5, if on { crate::theme::BG } else { TEXT_SECONDARY.lerp(TEXT, h) }))),
        );
    }

    // Row 3: Sub-category pills for the active section with smooth sliding pill
    let sub_track_id = id_at("sp-sub-track", active_sec);
    let active_cat_idx = Category::ALL.iter().position(|c| *c == shell.settings_ui.category).unwrap_or(0);
    let sub_indicator = ui
        .rect(sub_track_id)
        .zip(ui.rect(id_at("sp-cat", active_cat_idx)))
        .map(|(bar, tab)| {
            let x = ui.anim(id_at("sp-sub-pill-x", active_sec), (tab.x - bar.x).max(0.0), 0.24, crate::ui::Curve::Ios);
            let w = ui.anim(id_at("sp-sub-pill-w", active_sec), tab.w.max(24.0), 0.24, crate::ui::Curve::Ios);
            (x, w)
        });

    let mut sub_bar = row()
        .sensor(sub_track_id)
        .self_start()
        .p(3.0)
        .gap(4.0)
        .radius(10.0)
        .bg(if liquid { Color::WHITE.with_alpha(0.05) } else { Color::TRANSPARENT })
        .stroke(if liquid { 1.0 } else { 0.0 }, if liquid { crate::theme::liquid_rim().with_alpha(0.55) } else { Color::TRANSPARENT })
        .margin(10.0, 0.0, 0.0, 0.0);
    if let Some((px, pw)) = sub_indicator {
        sub_bar = sub_bar.child(
            div()
                .absolute(Some(3.0), None, None, Some(px))
                .w(pw)
                .h(32.0)
                .radius(8.0)
                .bg(accent.with_alpha(0.18))
                .stroke(1.0, accent.with_alpha(0.45)),
        );
    }
    for cat in sections[active_sec].2 {
        let idx = Category::ALL.iter().position(|c| c == cat).unwrap_or(0);
        let me = id_at("sp-cat", idx);
        let on = shell.settings_ui.category == *cat;
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.96);
        let fallback_bg = if on && sub_indicator.is_none() {
            accent.with_alpha(0.16)
        } else if on {
            Color::TRANSPARENT
        } else {
            Color::WHITE.with_alpha(0.05 * h)
        };
        let fallback_stroke = if on && sub_indicator.is_none() {
            accent.with_alpha(0.45)
        } else if on {
            Color::TRANSPARENT
        } else {
            Color::WHITE.with_alpha(0.07 * h)
        };
        sub_bar = sub_bar.child(
            row()
                .id(me)
                .h(32.0)
                .px(12.0)
                .gap(7.0)
                .radius(8.0)
                .align_center()
                .bg(fallback_bg)
                .stroke(1.0, fallback_stroke)
                .scale(s)
                .child(icon(cat.icon(), 13.0, if on { accent } else { TEXT_SECONDARY.lerp(TEXT, h) }))
                .child(text(cat.label(), if on { bold(12.5, TEXT) } else { font(12.5, TEXT_SECONDARY.lerp(TEXT, h)) })),
        );
    }

    col()
        .w_full()
        .no_shrink()
        .bg(if liquid { Color::rgba(1.0, 1.0, 1.0, 0.03) } else { SIDEBAR_BG })
        .pad(18.0, 22.0, 14.0, 22.0)
        .child(top_row)
        .child(sec_bar)
        .child(sub_bar)
}

fn build_sidebar<'a>(shell: &mut Shell, ui: &mut Ui, width: f32, pad: (f32, f32, f32, f32)) -> El<'a> {
    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search…",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 32.0,
            radius: 8.0,
            px: 10.0,
            icon_size: 13.0,
            font_size: 12.5,
            ..TextFieldOpts::default()
        },
    );

    let accent = crate::theme::accent();
    let mut list = col().scroll_y(id("sp-list-scroll")).grow(1.0).min_h(0.0).gap(2.0).pad(12.0, 0.0, 8.0, 0.0);
    let query = shell.settings_ui.search.trim();
    if !query.is_empty() {
        let hits = search_matches(query);
        if hits.is_empty() {
            list = list.child(text("No matches found.", font(12.5, TEXT_SECONDARY)).margin(8.0, 0.0, 0.0, 8.0));
        } else {
            for (idx, hit) in hits.into_iter().enumerate() {
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                list = list.child(
                    col()
                        .id(me)
                        .w_full()
                        .pad(8.0, 10.0, 8.0, 10.0)
                        .radius(8.0)
                        .gap(2.0)
                        .bg(Color::WHITE.with_alpha(0.05 + 0.06 * h))
                        .child(text(hit.title, bold(13.0, TEXT).lines(1)))
                        .child(text(hit.cat.label(), font(11.0, TEXT_SECONDARY).lines(1))),
                );
            }
        }
    } else {
        // organized preference groups (Local desktop folder picker hidden on phone; Experimental hidden until unlocked)
        let exp_unlocked = super::settings_prefs::experimental_unlocked(&shell.settings);
        const AP_BASE: &[Category] = &[Category::Appearance, Category::NowPlaying];
        const AP_EXP: &[Category] = &[Category::Appearance, Category::NowPlaying, Category::Experimental];
        let ap_cats = if exp_unlocked { AP_EXP } else { AP_BASE };
        const LIB_DESKTOP: &[Category] = &[Category::Local, Category::Storage, Category::Telemetry];
        const LIB_PHONE: &[Category] = &[Category::Storage, Category::Telemetry];
        let groups: &[(&str, &[Category])] = &[
            ("ACCOUNT & SYSTEM", &[Category::Advanced, Category::Behavior, Category::Integrations, Category::Profiles]),
            ("APPEARANCE", ap_cats),
            ("AUDIO", &[Category::AudioLab, Category::Playback]),
            ("LIBRARY & DATA", if shell.phone { LIB_PHONE } else { LIB_DESKTOP }),
        ];
        for (gi, (label, cats)) in groups.iter().enumerate() {
            list = list.child(
                text(*label, bold(10.0, Color::WHITE.with_alpha(0.36)).tracking(0.08))
                    .margin(if gi == 0 { 2.0 } else { 14.0 }, 0.0, 4.0, 10.0),
            );
            for cat in *cats {
                let idx = Category::ALL.iter().position(|c| c == cat).unwrap_or(0);
                let me = id_at("sp-cat", idx);
                let active = !shell.phone && shell.settings_ui.category == *cat;
                let h = hover(ui, me);
                let bg = if active {
                    accent.with_alpha(0.14)
                } else {
                    Color::WHITE.with_alpha(0.05 * h)
                };
                let icon_box = row()
                    .size(28.0, 28.0)
                    .radius(8.0)
                    .center()
                    .no_shrink()
                    .bg(if active { accent.with_alpha(0.20) } else { Color::WHITE.with_alpha(0.05) })
                    .child(icon(cat.icon(), 14.5, if active { accent } else { Color::WHITE.with_alpha(0.68) }));
                let item = row()
                    .id(me)
                    .w_full()
                    .h(40.0)
                    .px(8.0)
                    .gap(10.0)
                    .radius(10.0)
                    .align_center()
                    .bg(bg)
                    .child(icon_box)
                    .child(
                        text(
                            cat.label(),
                            if active { bold(13.0, TEXT).lines(1) } else { font(13.0, Color::WHITE.with_alpha(0.78)).lines(1) },
                        )
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child_if(shell.phone, || icon("chevron", 12.0, Color::WHITE.with_alpha(0.35)));
                list = list.child(item);
            }
        }
    }

    let head = row()
        .gap(8.0)
        .align_center()
        .margin(0.0, 0.0, 12.0, 6.0)
        .child(icon("cadenza", 18.0, accent))
        .child(text("Preferences", bold(15.5, TEXT).tracking(-0.02)));

    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    col()
        .w(width)
        .h_full()
        .no_shrink()
        .bg(if liquid { Color::rgba(1.0, 1.0, 1.0, 0.04) } else { SIDEBAR_BG })
        .pad(pad.0, pad.1, pad.2, pad.3)
        .child(head)
        .child(search_el)
        .child(list)
}

fn build_right_pane<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool, pad: (f32, f32, f32, f32), head: Option<El<'a>>) -> El<'a> {
    let view = (shell.settings_ui.category, shell.settings_ui.audio_lab_sub);
    let int_sub = shell.settings_ui.integrations.sub;
    let now_t = ui.time();
    let (e, slide_dir) = if shell.phone {
        // draw_phone owns the unified slide transition for every push/pop/back on mobile
        shell.settings_ui.last_view = view;
        (1.0, 1.0)
    } else {
        let anim = animations_enabled(&shell.settings);
        let mem: &mut ((usize, Option<&'static str>, Option<&'static str>), f32, f32, bool) = ui.memory(id("sp-desk-nav-anim"));
        let cur = (view.0 as usize, view.1, int_sub);
        if !mem.3 {
            mem.0 = cur;
            mem.1 = now_t - 10.0;
            mem.2 = 1.0;
            mem.3 = true;
        } else if mem.0 != cur {
            let dir = if (mem.0 .1.is_none() && cur.1.is_some()) || (mem.0 .2.is_none() && cur.2.is_some()) {
                1.0
            } else if (mem.0 .1.is_some() && cur.1.is_none()) || (mem.0 .2.is_some() && cur.2.is_none()) {
                -1.0
            } else {
                shell.settings_ui.view_slide_dir
            };
            mem.0 = cur;
            mem.1 = now_t;
            mem.2 = dir;
        }
        shell.settings_ui.last_view = view;
        let age = (now_t - mem.1).max(0.0);
        let dir = mem.2;
        let t = if anim { (age / 0.24).clamp(0.0, 1.0) } else { 1.0 };
        if t < 0.999 {
            ui.keep_moving();
        }
        (crate::ui::Curve::Ios.at(t), dir)
    };

    let scroll_id = id_at("sp-pane", shell.settings_ui.category as usize);
    let body = match shell.settings_ui.category {
        Category::AudioLab => render_audio_lab(shell, ui, dirty),
        Category::Playback => render_playback(shell, ui, dirty),
        Category::NowPlaying => render_now_playing(shell, ui, dirty),
        Category::Behavior => render_behavior(shell, ui, dirty),
        Category::Appearance => render_appearance(shell, ui, dirty),
        Category::Storage => render_storage(shell, ui),
        Category::Devices => devices::render(shell, ui, dirty),
        Category::Integrations => settings_integrations::render(shell, ui, dirty),
        Category::Modules => super::settings_modules::render(shell, ui),
        Category::Stats => super::stats::render(shell, ui),
        Category::Profiles => super::profiles::settings_page(shell, ui),
        Category::Local => render_local(shell, ui, dirty),
        Category::Telemetry => render_telemetry(shell, ui, dirty),
        Category::Advanced => render_advanced(shell, ui, dirty, reset_defaults),
        Category::Experimental => render_experimental(shell, ui, dirty),
    };
    let body = match shell.steering_remote_name().filter(|_| shell.steer.is_some()) {
        Some(phone) => col()
            .w_full()
            .child(text(crate::i18n::tr(format!("While you control {phone}, the settings you change here change there too.").into()), font(13.0, TEXT_SECONDARY).line_height(1.4)).margin(0.0, 0.0, 14.0, 6.0))
            .child(body),
        None => body,
    };
    let slide_x = 22.0 * slide_dir * (1.0 - e);
    let animated = div().w_full().opacity(0.15 + 0.85 * e).offset(slide_x, 0.0).child(body);
    col().scroll_y(scroll_id).grow(1.0).w_full().min_w(0.0).min_h(0.0).pad(pad.0, pad.1, pad.2, pad.3).child_opt(head).child(animated)
}

// shared helpers for section titles, card groups and rows
pub(super) fn section_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(11.0, Color::WHITE.with_alpha(0.45)).tracking(0.06)).margin(18.0, 0.0, 6.0, 4.0)
}

pub(super) fn page_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(22.0, TEXT).tracking(-0.02)).margin(0.0, 0.0, 14.0, 2.0)
}

pub(super) fn card_group<'a>() -> El<'a> {
    let liquid = crate::theme::is_liquid_glass();
    let mut c = col()
        .w_full()
        .radius(16.0)
        .bg(if liquid { Color::rgba(1.0, 1.0, 1.0, 0.065) } else { CARD_BG })
        .stroke(1.0, if liquid { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.065) })
        .pad(6.0, 6.0, 6.0, 6.0)
        .gap(2.0);
    if liquid {
        c = c
            .glass(crate::theme::liquid_blur() * 0.60, crate::theme::liquid_sat())
            .stroke(1.0, crate::theme::liquid_rim())
            .clip()
            .child(
                div()
                    .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                    .h(28.0)
                    .bg_vertical(crate::theme::liquid_sheen(), Color::TRANSPARENT),
            );
    }
    c
}

pub(super) fn row_divider<'a>() -> El<'a> {
    div().w_full().h(1.0).px(16.0).child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.05)))
}

pub(super) fn light_badge<'a>(icon_name: &'static str) -> El<'a> {
    let acc = crate::theme::accent();
    row()
        .size(34.0, 34.0)
        .radius(10.0)
        .center()
        .no_shrink()
        .bg(acc.with_alpha(0.13))
        .child(icon(icon_name, 16.0, acc))
}

pub(super) fn back_button<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .self_start()
        .gap(6.0)
        .px(12.0)
        .py(7.0)
        .radius(999.0)
        .bg(Color::WHITE.with_alpha(0.07 + 0.08 * h))
        .margin(0.0, 0.0, 14.0, 0.0)
        .child(icon("arrowLeft", 14.0, TEXT))
        .child(text(label, bold(13.0, TEXT)))
}

pub(super) fn toggle_row<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, None, on)
}

#[cfg(target_os = "linux")]
pub(super) fn toggle_row_note<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: (&'static str, Color),
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, Some(note), on)
}

fn toggle_row_inner<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: Option<(&'static str, Color)>,
    on: bool,
) -> (El<'a>, bool) {
    let flipped = ui.clicked(me);
    let h = hover(ui, me);
    let copy = match note {
        Some((msg, color)) => col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(title, bold(14.0, TEXT)))
            .child(text(msg, font(11.5, color).lines(2))),
        None => col().grow(1.0).min_w(0.0).child(text(title, bold(14.0, TEXT))),
    };
    let mut r = row()
        .id(me)
        .w_full()
        .min_h(50.0)
        .px(14.0)
        .py(9.0)
        .gap(13.0)
        .radius(10.0)
        .bg(Color::WHITE.with_alpha(0.04 * h));
    if let Some(ic) = icon_name {
        r = r.child(light_badge(ic));
    }
    r = r.child(copy).child(toggle_switch(ui, me, on));
    (r, flipped)
}

pub(super) fn action_pill<'a>(ui: &mut Ui, me: Id, label: impl crate::ui::IntoText<'a>, danger: bool, solid: bool) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.96);
    let liquid = crate::theme::is_liquid_glass();
    let acc = crate::theme::accent();
    let (bg, fg) = if solid {
        (acc.lerp(Color::WHITE, 0.12 * h), Color::hex(0x0d0f14))
    } else if danger {
        (Color::rgba(1.0, 0.35, 0.35, 0.16 + 0.10 * h), DANGER)
    } else if liquid {
        (Color::WHITE.with_alpha(0.11 + 0.10 * h), TEXT)
    } else {
        (Color::WHITE.with_alpha(0.09 + 0.08 * h), TEXT)
    };
    let mut pill = row()
        .id(me)
        .px(16.0)
        .py(10.0)
        .radius(11.0)
        .center()
        .bg(bg)
        .scale(s)
        .child(text(label, bold(13.0, fg)));
    if liquid && !solid {
        pill = pill.stroke(1.0, crate::theme::liquid_rim());
    }
    pill
}

pub(super) fn slider_row<'a>(
    ui: &mut Ui,
    me: Id,
    title: impl crate::ui::IntoText<'a>,
    val_label: String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> (El<'a>, Option<f32>) {
    let (sl, changed) = slider(ui, me, value, min, max, step);
    let head = row()
        .w_full()
        .justify_between()
        .align_center()
        .child(text(title, bold(14.0, TEXT)))
        .child(
            row()
                .px(10.0)
                .py(3.0)
                .radius(999.0)
                .bg(Color::WHITE.with_alpha(0.09))
                .child(text(val_label, bold(12.0, TEXT))),
        );
    let block = col().w_full().px(14.0).py(10.0).gap(6.0).child(head).child(sl);
    (block, changed)
}

// audio lab, with the hub, the equalizer and audio quality

fn render_audio_lab<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("alab-back")) {
        shell.settings_ui.audio_lab_sub = None;
    }
    if ui.clicked(id("alab-open-speed")) {
        shell.settings_ui.audio_lab_sub = Some("speed");
    }
    if ui.clicked(id("alab-open-eq")) {
        shell.settings_ui.audio_lab_sub = Some("eq");
    }
    if ui.clicked(id("alab-open-reverb")) {
        shell.settings_ui.audio_lab_sub = Some("reverb");
    }
    if ui.clicked(id("alab-open-8d")) {
        shell.settings_ui.audio_lab_sub = Some("8d");
    }
    if ui.clicked(id("alab-open-limiter")) {
        shell.settings_ui.audio_lab_sub = Some("limiter");
    }
    if ui.clicked(id("alab-open-quality")) {
        shell.settings_ui.audio_lab_sub = Some("quality");
    }
    if ui.clicked(id("alab-open-transition")) {
        shell.settings_ui.audio_lab_sub = Some("transition");
    }

    match shell.settings_ui.audio_lab_sub {
        Some("speed") => render_speed_vibe(shell, ui, dirty),
        Some("eq") => render_equalizer(shell, ui, dirty),
        Some("reverb") => render_reverb(shell, ui, dirty),
        Some("8d") => render_eight_d(shell, ui, dirty),
        Some("limiter") => render_limiter(shell, ui, dirty),
        Some("quality") => render_audio_quality(shell, ui, dirty),
        Some("transition") => render_transition_page(shell, ui, dirty),
        _ => {
            let eq = build_eq_settings(&shell.settings);
            let eq_on = eq.enabled;
            let fx = build_fx_settings(&shell.settings);
            let rev_on = fx.reverb.enabled;
            let rev_label = if rev_on {
                REVERB_PRESETS
                    .iter()
                    .find(|p| p.id == fx.reverb.preset_id)
                    .map(|p| format!("{} · {}%", p.name, (fx.reverb.mix * 100.0).round() as i32))
                    .unwrap_or_else(|| format!("Custom · {}%", (fx.reverb.mix * 100.0).round() as i32))
            } else {
                "Off".to_string()
            };
            let d8_on = fx.eight_d.enabled;
            let d8_label = if d8_on {
                format!("{:.2} Hz · {}%", fx.eight_d.rotation_speed_hz, (fx.eight_d.depth * 100.0).round() as i32)
            } else {
                "Off".to_string()
            };
            let lim_on = fx.limiter.enabled;
            let lim_label = if lim_on {
                format!("Ceiling {:.1} dB", fx.limiter.ceiling_db)
            } else {
                "Off".to_string()
            };
            let meter = shell.player.meter_snapshot();
            if !shell.player.paused() {
                ui.keep_moving();
            }
            let quality_label = match shell.settings.audio_quality.as_str() {
                "lossless" => "Lossless (FLAC)",
                "high" => "High",
                "low" => "Low",
                _ => "Auto",
            };
            let t_mode = pref_str(&shell.settings, &["playback", "transition"], "gapless");
            let t_secs = pref_f32(&shell.settings, &["playback", "crossfadeSecs"], 6.0).clamp(1.0, 12.0);
            let t_cross = t_mode == "crossfade";
            let t_label = if t_cross {
                format!("Crossfade · {}s", t_secs.round() as i32)
            } else {
                "Gapless".to_string()
            };
            let t_overlap = if t_cross { 0.18 + 0.62 * (t_secs - 1.0) / 11.0 } else { 0.04 };

            let trans_preview = transition_picture::picture(ui, id("alab-trans-pic"), t_overlap, t_cross).w(78.0).h(34.0).no_shrink();
            let rev_room = fx.reverb.room_size;
            let rev_damp = fx.reverb.damping;
            let rev_preview = paint(move |p: &mut Painter<'_>, r: Rect| draw_reverb_decay(p, r, rev_room, rev_damp, rev_on)).w(78.0).h(34.0).no_shrink();
            let spectrum_preview = paint(move |p: &mut Painter<'_>, r: Rect| draw_spectrum_bars(p, r, &meter)).w(78.0).h(34.0).no_shrink();
            let spd = super::settings_prefs::playback_speed(&shell.settings);
            let spd_active = (spd - 1.0).abs() > 0.005;
            let spd_label = if !spd_active && !rev_on {
                "Normal · 1.00×".to_string()
            } else if spd < 0.99 && rev_on {
                format!("Slowed + Reverb · {:.2}×", spd)
            } else if spd < 0.99 {
                format!("Slowed · {:.2}×", spd)
            } else if spd > 1.01 {
                format!("Sped Up · {:.2}×", spd)
            } else {
                "1.00× · Reverb On".to_string()
            };
            let speed_card = lab_hub_card(ui, id("alab-open-speed"), "clock", "Speed & Vibe", spd_label, spd_active, None);
            let eq_card = lab_hub_card(ui, id("alab-open-eq"), "volume", "Equalizer", if eq_on { "Active" } else { "Off" }, eq_on, Some(paint(move |p: &mut Painter<'_>, r: Rect| draw_eq_curve(p, r, &eq, false)).w(78.0).h(34.0).no_shrink()));
            let rev_card = lab_hub_card(ui, id("alab-open-reverb"), "sparkles", "Reverb", rev_label, rev_on, Some(rev_preview));
            let d8_card = lab_hub_card(ui, id("alab-open-8d"), "swap", "8D Audio", d8_label, d8_on, None);
            let lim_card = lab_hub_card(ui, id("alab-open-limiter"), "volume", "Peak Limiter & Meters", lim_label, lim_on, Some(spectrum_preview));
            let q_card = lab_hub_card(ui, id("alab-open-quality"), "sparkles", "Audio Quality", quality_label, false, None);
            let trans_card = lab_hub_card(ui, id("alab-open-transition"), "shuffle", "Transition", t_label, t_cross, Some(trans_preview));

            // Audio Lab cards ordered alphabetically
            col()
                .w_full()
                .gap(12.0)
                .child(page_title("Sound Deck"))
                .child(d8_card)
                .child(q_card)
                .child(eq_card)
                .child(lim_card)
                .child(rev_card)
                .child(speed_card)
                .child(trans_card)
        }
    }
}

fn lab_hub_card<'a>(
    ui: &mut Ui,
    card_id: Id,
    badge_icon: &'static str,
    title: &'static str,
    subtitle: impl Into<std::borrow::Cow<'a, str>>,
    active_dot: bool,
    preview: Option<El<'a>>,
) -> El<'a> {
    let h = hover(ui, card_id);
    let liquid = crate::theme::is_liquid_glass();
    row()
        .id(card_id)
        .w_full()
        .pad(14.0, 16.0, 14.0, 16.0)
        .gap(14.0)
        .radius(if liquid { 18.0 } else { 14.0 })
        .stroke(if liquid { 1.1 } else { 1.0 }, Color::WHITE.with_alpha(if liquid { 0.22 + 0.12 * h } else { 0.05 + 0.05 * h }))
        .bg(if liquid {
            Color::WHITE.with_alpha(0.075 + 0.06 * h)
        } else {
            Color::rgba(27.0 / 255.0 + 0.03 * h, 31.0 / 255.0 + 0.03 * h, 42.0 / 255.0 + 0.03 * h, 1.0)
        })
        .child(light_badge(badge_icon))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(7.0)
                        .align_center()
                        .child(text(title, bold(15.5, TEXT)))
                        .child_if(active_dot, || div().size(7.0, 7.0).radius(3.5).bg(GREEN)),
                )
                .child(text(subtitle.into(), font(12.5, TEXT_SECONDARY))),
        )
        .child_opt(preview)
        .child(icon("chevron", 15.0, TEXT_SECONDARY))
}

fn render_speed_vibe<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let rate = super::settings_prefs::playback_speed(&shell.settings);
    let rev_on = pref_bool(&shell.settings, &["audioLab", "reverb", "enabled"], false);
    let acc = crate::theme::accent();

    // Presets: (key, title, subtitle, speed_rate, enable_reverb, reverb_preset_id, reverb_mix)
    const PRESETS: [(&str, &str, &str, f32, bool, &str, f32); 7] = [
        ("normal", "Normal", "Original studio speed", 1.00, false, "room", 0.25),
        ("slowed", "Slowed", "Laid-back 0.85× tape feel", 0.85, false, "hall", 0.35),
        ("slowed_reverb", "Slowed + Reverb", "0.82× with lush concert hall", 0.82, true, "hall", 0.42),
        ("deep_slowed", "Deep Slowed", "0.75× dreamy cathedral vibe", 0.75, true, "cathedral", 0.50),
        ("daycore", "Daycore", "0.90× gentle warm room", 0.90, true, "room", 0.26),
        ("sped_up", "Sped Up", "Upbeat 1.15× energy", 1.15, false, "room", 0.20),
        ("nightcore", "Nightcore", "High-energy 1.25× pitch", 1.25, false, "room", 0.20),
    ];

    let mut grid = row().w_full().wrap().gap(8.0).margin(4.0, 0.0, 14.0, 0.0);
    for (i, (_key, title, desc, target_rate, want_rev, rev_preset, rev_mix)) in PRESETS.iter().enumerate() {
        let me = id_at("alab-speed-preset", i);
        if ui.clicked(me) {
            set_pref(&mut shell.settings, &["audioLab", "speed", "rate"], json!(*target_rate));
            set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(*want_rev));
            if *want_rev {
                if let Some(preset) = REVERB_PRESETS.iter().find(|p| p.id == *rev_preset) {
                    apply_reverb_preset(&mut shell.settings, preset);
                }
                set_pref(&mut shell.settings, &["audioLab", "reverb", "mix"], json!(*rev_mix));
            }
            *dirty = true;
        }
        let active = (rate - *target_rate).abs() < 0.015 && rev_on == *want_rev;
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.96);
        grid = grid.child(
            col()
                .id(me)
                .min_w(165.0)
                .grow(1.0)
                .p(12.0)
                .gap(4.0)
                .radius(12.0)
                .bg(if active { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.05 + 0.06 * h) })
                .stroke(1.0, if active { acc.with_alpha(0.65) } else { Color::WHITE.with_alpha(0.08 + 0.08 * h) })
                .scale(s)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .align_center()
                        .child(text(*title, bold(13.5, if active { acc } else { TEXT })))
                        .child(text(format!("{:.2}×", target_rate), bold(11.5, if active { acc } else { TEXT_SECONDARY }))),
                )
                .child(text(*desc, font(11.5, TEXT_SECONDARY).lines(1))),
        );
    }

    let (spd_slider, spd_changed) = slider_row(
        ui,
        id("alab-speed-slider"),
        "Custom playback speed",
        format!("{:.2}×", rate),
        rate,
        0.50,
        1.75,
        0.01,
    );
    if let Some(v) = spd_changed {
        let rounded = (v * 100.0).round() / 100.0;
        set_pref(&mut shell.settings, &["audioLab", "speed", "rate"], json!(rounded));
        *dirty = true;
    }

    let (rev_toggle, flip_rev) = toggle_row(
        ui,
        id("alab-speed-rev"),
        Some("sparkles"),
        "Pair with Reverb",
        rev_on,
    );
    if flip_rev {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(!rev_on));
        *dirty = true;
    }

    let reset_id = id("alab-speed-reset");
    if ui.clicked(reset_id) {
        set_pref(&mut shell.settings, &["audioLab", "speed", "rate"], json!(1.0));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(false));
        *dirty = true;
    }

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Sound Deck"))
        .child(page_title("Speed & Vibe"))
        .child(section_title("Vibe presets"))
        .child(grid)
        .child(section_title("Custom speed"))
        .child(
            card_group()
                .child(spd_slider)
                .child(row_divider())
                .child(rev_toggle),
        )
        .child(row().margin(14.0, 0.0, 0.0, 0.0).child(action_pill(ui, reset_id, "Reset to Normal (1.00×)", false, false)))
}

fn render_transition_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let body = transition_section(shell, ui, dirty);
    col().w_full().child(back_button(ui, id("alab-back"), "Sound Deck")).child(page_title("Transition")).child(body)
}

fn render_equalizer<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let enabled = pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(&shell.settings, &["audioLab", "eq", "autoPreamp"], true);
    let preamp = pref_f32(&shell.settings, &["audioLab", "eq", "preamp"], 0.0);
    let preset_id = pref_str(&shell.settings, &["audioLab", "eq", "presetId"], "flat").to_string();
    let mut gains = eq_gains(&shell.settings);

    let (master_row, flip_master) = toggle_row(ui, id("eq-master"), Some("volume"), "Enable equalizer (alpha)", enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(!enabled));
        *dirty = true;
    }

    // preset chips
    let mut presets_row = row().w_full().wrap().gap(7.0).margin(10.0, 0.0, 12.0, 0.0);
    for (idx, preset) in EQ_PRESETS.iter().enumerate() {
        let me = id_at("eq-preset", idx);
        if ui.clicked(me) {
            gains = preset.gains;
            set_eq_gains(&mut shell.settings, gains, preset.id);
            set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
            *dirty = true;
        }
        let active = preset_id == preset.id;
        let h = hover(ui, me);
        presets_row = presets_row.child(
            row()
                .id(me)
                .px(13.0)
                .py(7.0)
                .radius(999.0)
                .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
                .child(text(preset.name, bold(12.5, if active { Color::BLACK } else { TEXT }))),
        );
    }

    let eq_preview = build_eq_settings(&shell.settings);
    let graph = div()
        .w_full()
        .h(132.0)
        .radius(22.0)
        .bg(Color::hex(0x111113))
        .stroke(1.0, Color::WHITE.with_alpha(0.06))
        .p(12.0)
        .child(paint(move |p: &mut Painter<'_>, r: Rect| draw_eq_curve(p, r, &eq_preview, true)).w_full().h_full());

    // 6 band sliders
    let mut bands_card = card_group();
    for i in 0..6 {
        let me = id_at("eq-band", i);
        let (sl, changed) = slider(ui, me, gains[i], -12.0, 12.0, 0.5);
        if let Some(v) = changed {
            gains[i] = v;
            set_eq_gains(&mut shell.settings, gains, "custom");
            *dirty = true;
        }
        let db_str = format!("{:+.1} dB", gains[i]);
        bands_card = bands_card.child(
            row()
                .w_full()
                .px(14.0)
                .py(5.0)
                .gap(12.0)
                .align_center()
                .child(text(format!("{} Hz", EQ_LABELS[i]), bold(12.5, TEXT_SECONDARY)).w(54.0).no_shrink())
                .child(div().grow(1.0).min_w(0.0).child(sl))
                .child(text(db_str, bold(12.0, TEXT)).w(56.0).no_shrink()),
        );
    }

    let (auto_row, flip_auto) = toggle_row(ui, id("eq-auto-pre"), None, "Auto-preamp", auto_preamp);
    if flip_auto {
        set_pref(&mut shell.settings, &["audioLab", "eq", "autoPreamp"], json!(!auto_preamp));
        *dirty = true;
    }
    let (pre_row, pre_changed) = slider_row(
        ui,
        id("eq-preamp"),
        "Preamp",
        format!("{:+.1} dB", preamp),
        preamp,
        -12.0,
        12.0,
        0.5,
    );
    if let Some(v) = pre_changed {
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(v));
        *dirty = true;
    }
    if ui.clicked(id("eq-reset")) {
        set_eq_gains(&mut shell.settings, [0.0; 6], "flat");
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(0.0));
        *dirty = true;
    }

    // Integrated Reverb sound & controls inside Equalizer (works on both Desktop & Mobile)
    let fx = build_fx_settings(&shell.settings);
    let rev = fx.reverb;
    let (rev_master, flip_rev_master) = toggle_row(ui, id("eq-rev-on"), Some("sparkles"), "Enable reverb", rev.enabled);
    if flip_rev_master {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(!rev.enabled));
        *dirty = true;
    }
    let mut rev_presets = row().w_full().wrap().gap(7.0).px(14.0).py(10.0);
    for (idx, preset) in REVERB_PRESETS.iter().enumerate() {
        let me = id_at("eq-rev-pre", idx);
        if ui.clicked(me) {
            set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(true));
            apply_reverb_preset(&mut shell.settings, preset);
            *dirty = true;
        }
        let active = rev.enabled && rev.preset_id == preset.id;
        let h = hover(ui, me);
        rev_presets = rev_presets.child(
            row()
                .id(me)
                .px(12.0)
                .py(6.0)
                .radius(10.0)
                .bg(if active { crate::theme::accent() } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
                .child(text(preset.name, bold(12.0, if active { crate::theme::BG } else { TEXT }))),
        );
    }
    let (rev_mix_row, rev_mix_ch) = slider_row(
        ui,
        id("eq-rev-mix"),
        "Reverb mix",
        format!("{}%", (rev.mix * 100.0).round() as i32),
        rev.mix,
        0.0,
        1.0,
        0.01,
    );
    if let Some(v) = rev_mix_ch {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "mix"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (rev_room_row, rev_room_ch) = slider_row(
        ui,
        id("eq-rev-room"),
        "Room size",
        format!("{}%", (rev.room_size * 100.0).round() as i32),
        rev.room_size,
        0.1,
        1.0,
        0.01,
    );
    if let Some(v) = rev_room_ch {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "roomSize"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (rev_damp_row, rev_damp_ch) = slider_row(
        ui,
        id("eq-rev-damp"),
        "Damping",
        format!("{}%", (rev.damping * 100.0).round() as i32),
        rev.damping,
        0.0,
        1.0,
        0.01,
    );
    if let Some(v) = rev_damp_ch {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "damping"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let mut reverb_card = card_group().child(rev_master);
    if rev.enabled {
        reverb_card = reverb_card
            .child(row_divider())
            .child(rev_presets)
            .child(row_divider())
            .child(rev_mix_row)
            .child(row_divider())
            .child(rev_room_row)
            .child(row_divider())
            .child(rev_damp_row);
    }

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Sound Deck"))
        .child(page_title("Equalizer"))
        .child(card_group().child(master_row))
        .child(presets_row)
        .child(graph.margin(0.0, 0.0, 12.0, 0.0))
        .child(bands_card)
        .child(section_title("Reverb"))
        .child(reverb_card)
        .child(section_title("Headroom"))
        .child(card_group().child(auto_row).child(row_divider()).child(pre_row))
        .child(row().margin(12.0, 0.0, 0.0, 0.0).child(action_pill(ui, id("eq-reset"), "Reset to Flat", false, false)))
}

fn render_reverb<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let fx = build_fx_settings(&shell.settings);
    let rev = fx.reverb;

    let (master_row, flip_master) = toggle_row(ui, id("rev-master"), Some("sparkles"), "Enable reverb", rev.enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(!rev.enabled));
        *dirty = true;
    }

    let mut presets_row = row().w_full().wrap().gap(7.0).margin(10.0, 0.0, 12.0, 0.0);
    for (idx, preset) in REVERB_PRESETS.iter().enumerate() {
        let me = id_at("rev-preset", idx);
        if ui.clicked(me) {
            apply_reverb_preset(&mut shell.settings, preset);
            set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(true));
            *dirty = true;
        }
        let active = rev.preset_id == preset.id;
        let h = hover(ui, me);
        presets_row = presets_row.child(
            row()
                .id(me)
                .px(13.0)
                .py(7.0)
                .radius(999.0)
                .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
                .child(text(preset.name, bold(12.5, if active { Color::BLACK } else { TEXT }))),
        );
    }

    let room = rev.room_size;
    let damp = rev.damping;
    let rev_on = rev.enabled;
    let graph = card_group()
        .pad(14.0, 16.0, 14.0, 16.0)
        .child(paint(move |p: &mut Painter<'_>, r: Rect| draw_reverb_decay(p, r, room, damp, rev_on)).w_full().h(88.0));

    let (mix_row, mix_c) = slider_row(ui, id("rev-mix"), "Mix", format!("{}%", (rev.mix * 100.0).round() as i32), rev.mix, 0.0, 1.0, 0.02);
    if let Some(v) = mix_c {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "mix"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (room_row, room_c) = slider_row(ui, id("rev-room"), "Room size", format!("{}%", (rev.room_size * 100.0).round() as i32), rev.room_size, 0.0, 1.0, 0.02);
    if let Some(v) = room_c {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "roomSize"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (damp_row, damp_c) = slider_row(ui, id("rev-damp"), "Damping", format!("{}%", (rev.damping * 100.0).round() as i32), rev.damping, 0.0, 1.0, 0.02);
    if let Some(v) = damp_c {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "damping"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (width_row, width_c) = slider_row(ui, id("rev-width"), "Stereo width", format!("{}%", (rev.width * 100.0).round() as i32), rev.width, 0.0, 1.0, 0.05);
    if let Some(v) = width_c {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "width"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (pre_row, pre_c) = slider_row(ui, id("rev-predelay"), "Pre-delay", format!("{} ms", rev.pre_delay_ms.round() as i32), rev.pre_delay_ms, 0.0, 100.0, 1.0);
    if let Some(v) = pre_c {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "preDelayMs"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }
    let (low_row, low_c) = slider_row(ui, id("rev-lowcut"), "Low cut", format!("{} Hz", rev.low_cut_hz.round() as i32), rev.low_cut_hz, 20.0, 500.0, 10.0);
    if let Some(v) = low_c {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "lowCutHz"], json!(v));
        set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
        *dirty = true;
    }

    let controls = card_group()
        .child(mix_row).child(row_divider())
        .child(room_row).child(row_divider())
        .child(damp_row).child(row_divider())
        .child(width_row).child(row_divider())
        .child(pre_row).child(row_divider())
        .child(low_row);

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Sound Deck"))
        .child(page_title("Reverb"))
        .child(card_group().child(master_row))
        .child(presets_row)
        .child(graph.margin(0.0, 0.0, 12.0, 0.0))
        .child(controls)
}

fn render_eight_d<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let fx = build_fx_settings(&shell.settings);
    let d8 = fx.eight_d;
    let playing = !shell.player.paused();
    if d8.enabled && playing {
        ui.keep_moving();
    }
    let acc = crate::theme::accent();

    let (master_row, flip_master) = toggle_row(ui, id("8d-master"), Some("swap"), "Enable 8D audio", d8.enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "enabled"], json!(!d8.enabled));
        *dirty = true;
    }

    let (speed_row, speed_c) = slider_row(
        ui,
        id("8d-speed"),
        "Rotation speed",
        format!("{:.2} Hz", d8.rotation_speed_hz),
        d8.rotation_speed_hz,
        0.05,
        0.5,
        0.01,
    );
    if let Some(v) = speed_c {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "speed"], json!(v));
        *dirty = true;
    }
    let (depth_row, depth_c) = slider_row(
        ui,
        id("8d-depth"),
        "Panning depth",
        format!("{}%", (d8.depth * 100.0).round() as i32),
        d8.depth,
        0.0,
        1.0,
        0.02,
    );
    if let Some(v) = depth_c {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "depth"], json!(v));
        *dirty = true;
    }

    // 100% sample-accurate sync to the real audio DSP 8D panning phase (sin = -1 Left, +1 Right)
    let phase = if d8.enabled {
        crate::audio::fx::eight_d_phase()
    } else {
        0.0
    };
    let orbit_r = 54.0 * (0.42 + 0.58 * d8.depth.clamp(0.0, 1.0));
    let pan = phase.sin() * d8.depth.clamp(0.0, 1.0);
    let left_lvl = if d8.enabled { ((1.0 - pan) * 0.5).clamp(0.08, 1.0) } else { 0.15 };
    let right_lvl = if d8.enabled { ((1.0 + pan) * 0.5).clamp(0.08, 1.0) } else { 0.15 };
    let left_col = TEXT_SECONDARY.lerp(acc, if d8.enabled && pan < 0.0 { (-pan).clamp(0.0, 1.0) } else { 0.0 });
    let right_col = TEXT_SECONDARY.lerp(acc, if d8.enabled && pan > 0.0 { pan.clamp(0.0, 1.0) } else { 0.0 });
    let active_8d = d8.enabled && playing;

    // Modern studio precision stereo-field scope (zero cartoon shapes)
    let orbit_canvas = paint(move |p: &mut Painter<'_>, r: Rect| {
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.5;

        // Precision concentric reference rings
        for (frac, alpha) in [(1.0_f32, 0.18_f32), (0.68, 0.09), (0.36, 0.07)] {
            let rr = orbit_r * frac;
            p.scene.stroke(
                Rect::new(cx - rr, cy - rr, rr * 2.0, rr * 2.0),
                rr,
                if frac > 0.95 { 1.1 } else { 0.8 },
                Color::WHITE.with_alpha(if d8.enabled { alpha } else { alpha * 0.55 }),
            );
        }

        // Subtle studio crosshair axes (L-R horizontal & F-B vertical)
        p.scene.fill(Rect::new(cx - orbit_r - 6.0, cy - 0.5, (orbit_r + 6.0) * 2.0, 1.0), 0.5, Color::WHITE.with_alpha(0.07));
        p.scene.fill(Rect::new(cx - 0.5, cy - orbit_r - 6.0, 1.0, (orbit_r + 6.0) * 2.0), 0.5, Color::WHITE.with_alpha(0.07));

        // Minimal geometric center reticle
        p.scene.fill(Rect::new(cx - 5.0, cy - 5.0, 10.0, 10.0), 5.0, Color::hex(0x161a24));
        p.scene.stroke(Rect::new(cx - 5.0, cy - 5.0, 10.0, 10.0), 5.0, 1.2, Color::WHITE.with_alpha(0.35));
        p.scene.fill(Rect::new(cx - 1.5, cy - 1.5, 3.0, 3.0), 1.5, Color::WHITE.with_alpha(0.85));

        // Orbiting spatial phase vector + continuous arc trail (1:1 match with Mobile 8D Scope)
        let ox = cx + phase.sin() * orbit_r;
        let oy = cy - phase.cos() * orbit_r;
        if active_8d {
            // Smooth continuous radial vector from center reticle to acoustic node
            let steps = 28;
            for s in 3..steps {
                let t = s as f32 / steps as f32;
                let vx = cx + (ox - cx) * t;
                let vy = cy + (oy - cy) * t;
                p.scene.fill(Rect::new(vx - 0.7, vy - 0.7, 1.4, 1.4), 0.7, acc.with_alpha(0.28));
            }
            // Smooth continuous trailing sweep arc along the orbit ring
            for step in 1..=26 {
                let ta = phase - (step as f32 / 26.0) * 0.95;
                let tx = cx + ta.sin() * orbit_r;
                let ty = cy - ta.cos() * orbit_r;
                let alpha = (1.0 - step as f32 / 27.0) * 0.45;
                p.scene.fill(Rect::new(tx - 1.1, ty - 1.1, 2.2, 2.2), 1.1, acc.with_alpha(alpha));
            }
        }

        // Sharp, minimal acoustic node
        if d8.enabled {
            p.scene.soft(Rect::new(ox - 10.0, oy - 10.0, 20.0, 20.0), 10.0, 10.0, acc.with_alpha(0.45));
        }
        p.scene.fill(Rect::new(ox - 5.5, oy - 5.5, 11.0, 11.0), 5.5, if d8.enabled { acc } else { Color::WHITE.with_alpha(0.35) });
        p.scene.fill(Rect::new(ox - 2.2, oy - 2.2, 4.4, 4.4), 2.2, Color::WHITE);
    })
    .size(144.0, 144.0);

    let ear_meter = |label: &'static str, level: f32, col_txt: Color| {
        let bar_h = 72.0_f32;
        let fill_h = (bar_h * level).clamp(4.0, bar_h);
        col()
            .align_center()
            .gap(8.0)
            .child(text(label, bold(11.5, col_txt).tracking(0.06)))
            .child(
                div()
                    .w(5.0)
                    .h(bar_h)
                    .radius(2.5)
                    .bg(Color::WHITE.with_alpha(0.08))
                    .clip()
                    .child(
                        div()
                            .absolute(None, Some(0.0), Some(0.0), Some(0.0))
                            .h(fill_h)
                            .radius(2.5)
                            .bg(if d8.enabled { acc.lerp(Color::WHITE, 0.25) } else { Color::WHITE.with_alpha(0.25) }),
                    ),
            )
    };

    let orbit_stage = row()
        .w_full()
        .h(164.0)
        .center()
        .gap(26.0)
        .child(ear_meter("L", left_lvl, left_col))
        .child(orbit_canvas)
        .child(ear_meter("R", right_lvl, right_col));

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Sound Deck"))
        .child(page_title("8D Audio"))
        .child(card_group().child(master_row))
        .child(card_group().child(orbit_stage).margin(12.0, 0.0, 0.0, 0.0))
        .child(text("Smoothly pans stereo audio around your head. Best on headphones.", font(12.5, TEXT_SECONDARY).line_height(1.4)).margin(10.0, 4.0, 12.0, 4.0))
        .child(card_group().child(speed_row).child(row_divider()).child(depth_row))
}

fn render_limiter<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let fx = build_fx_settings(&shell.settings);
    let lim = fx.limiter;
    let meter = shell.player.meter_snapshot();
    if !shell.player.paused() {
        ui.keep_moving();
    }

    let (master_row, flip_master) = toggle_row(ui, id("lim-master"), Some("volume"), "Enable peak limiter", lim.enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "limiter", "enabled"], json!(!lim.enabled));
        *dirty = true;
    }
    let (ceil_row, ceil_c) = slider_row(
        ui,
        id("lim-ceiling"),
        "Ceiling",
        format!("{:.1} dB", lim.ceiling_db),
        lim.ceiling_db,
        -6.0,
        0.0,
        0.1,
    );
    if let Some(v) = ceil_c {
        set_pref(&mut shell.settings, &["audioLab", "limiter", "ceilingDb"], json!(v));
        *dirty = true;
    }

    let spectrum = card_group()
        .pad(16.0, 18.0, 16.0, 18.0)
        .gap(10.0)
        .child(paint(move |p: &mut Painter<'_>, r: Rect| draw_spectrum_bars(p, r, &meter)).w_full().h(96.0))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(col().grow(1.0).gap(4.0).child(text(format!("L  {:.0}%", meter.peak_l * 100.0), font(11.5, TEXT_SECONDARY))).child(meter_bar(meter.peak_l)))
                .child(col().grow(1.0).gap(4.0).child(text(format!("R  {:.0}%", meter.peak_r * 100.0), font(11.5, TEXT_SECONDARY))).child(meter_bar(meter.peak_r))),
        )
        .child(text(
            format!("Loudness  {:.1} dBFS RMS", 20.0 * meter.rms.max(1e-4).log10()),
            font(11.5, TEXT_SECONDARY),
        ));

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Sound Deck"))
        .child(page_title("Peak Limiter & Meters"))
        .child(card_group().child(master_row).child(row_divider()).child(ceil_row))
        .child(section_title("Live Output"))
        .child(spectrum)
}

fn meter_bar<'a>(level: f32) -> El<'a> {
    let frac = level.clamp(0.0, 1.0);
    let color = if level > 0.96 { DANGER } else if level > 0.80 { Color::hex(0xfbbf24) } else { GREEN };
    div()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .bg(Color::WHITE.with_alpha(0.08))
        .clip()
        .child(div().h_full().w_pct(frac).radius(3.0).bg(color))
}

fn draw_reverb_decay(p: &mut Painter<'_>, r: Rect, room_size: f32, damping: f32, on: bool) {
    let bars = 18usize;
    let gap = 2.0;
    let bw = ((r.w - gap * (bars - 1) as f32) / bars as f32).max(1.5);
    let decay = 1.6 + (1.0 - room_size.clamp(0.0, 1.0)) * 5.0 + damping.clamp(0.0, 1.0) * 1.4;
    let color = if on { Color::WHITE.with_alpha(0.88) } else { Color::WHITE.with_alpha(0.32) };
    for i in 0..bars {
        let t = i as f32 / (bars - 1).max(1) as f32;
        let amp = (-t * decay).exp().max(0.06);
        let bh = (r.h * amp).max(2.0);
        let x = r.x + i as f32 * (bw + gap);
        let y = r.y + r.h - bh;
        p.scene.fill(Rect::new(x, y, bw, bh), bw * 0.45, color);
    }
}

fn draw_spectrum_bars(p: &mut Painter<'_>, r: Rect, meter: &MeterSnapshot) {
    let bars = meter.bands.len();
    let gap = (r.w * 0.018).clamp(1.5, 5.0);
    let bw = ((r.w - gap * (bars - 1) as f32) / bars as f32).max(1.5);
    for (i, &v) in meter.bands.iter().enumerate() {
        let bh = (r.h * v.clamp(0.04, 1.0)).max(2.0);
        let x = r.x + i as f32 * (bw + gap);
        let y = r.y + r.h - bh;
        let alpha = 0.28 + 0.65 * v.clamp(0.0, 1.0);
        p.scene.fill(Rect::new(x, y, bw, bh), bw * 0.45, Color::WHITE.with_alpha(alpha));
    }
}

fn eq_freq_u(freq: f32) -> f32 {
    ((freq / 20.0).ln() / (1000.0f32).ln()).clamp(0.0, 1.0)
}

fn draw_eq_curve(p: &mut Painter<'_>, r: Rect, eq: &crate::audio::eq::EqSettings, detailed: bool) {
    let mid_y = r.y + r.h * 0.5;
    if detailed {
        for frac in [0.25, 0.75] {
            p.scene.fill(Rect::new(r.x, r.y + r.h * frac, r.w, 1.0), 0.0, Color::WHITE.with_alpha(0.045));
        }
        // log-spaced vertical gridlines aligning near the 6 EQ center frequencies
        for freq in EQ_FREQS {
            let gx = r.x + eq_freq_u(freq) * r.w;
            p.scene.fill(Rect::new(gx, r.y, 1.0, r.h), 0.0, Color::WHITE.with_alpha(0.045));
        }
    }
    p.scene.fill(Rect::new(r.x, mid_y, r.w, 1.0), 0.0, Color::WHITE.with_alpha(if detailed { 0.14 } else { 0.11 }));

    let samples = if detailed { 220 } else { 64 };
    let color = if eq.enabled { Color::WHITE } else { Color::WHITE.with_alpha(0.38) };
    let flat_eq = crate::audio::eq::EqSettings { preamp_db: 0.0, ..eq.clone() };
    let y_at_u = |u: f32| -> (f32, f32) {
        let freq = 20.0 * (1000.0f32).powf(u);
        let db = if eq.enabled { curve_db(&flat_eq, freq, 48_000.0).clamp(-13.0, 13.0) } else { 0.0 };
        let x = r.x + u * r.w;
        let y = mid_y - (db / 14.0) * (r.h * 0.44);
        (x, y)
    };

    let pts: Vec<(f32, f32)> = (0..samples).map(|i| y_at_u(i as f32 / (samples - 1) as f32)).collect();

    // soft layered fill under boosted/cut curve regions
    if detailed {
        let col_w = (r.w / (samples - 1) as f32) + 0.6;
        for &(x, y) in &pts {
            let dist = (y - mid_y).abs();
            if dist > 0.6 {
                p.scene.fill(Rect::new(x - col_w * 0.5, y.min(mid_y), col_w, dist), 0.0, color.with_alpha(0.08));
            }
        }
    }

    // continuous anti-aliased curve pass using feathered overlapping discs interpolated along steep slopes
    let stroke_r = if detailed { 1.45 } else { 1.05 };
    let feather = if detailed { 0.55 } else { 0.45 };
    let draw_ribbon = |scene: &mut crate::gfx::Scene, radius: f32, blur: f32, col: Color| {
        for pair in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let dist = ((x1 - x0).hypot(y1 - y0)).max(0.01);
            let sub_steps = ((dist / 1.1).ceil() as usize).clamp(1, 8);
            for s in 0..sub_steps {
                let t = s as f32 / sub_steps as f32;
                let cx = x0 + (x1 - x0) * t;
                let cy = y0 + (y1 - y0) * t;
                scene.soft(Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0), radius, blur, col);
            }
        }
        if let Some(&(lx, ly)) = pts.last() {
            scene.soft(Rect::new(lx - radius, ly - radius, radius * 2.0, radius * 2.0), radius, blur, col);
        }
    };

    if detailed && eq.enabled {
        draw_ribbon(p.scene, stroke_r * 2.4, 3.2, Color::WHITE.with_alpha(0.11));
    }
    draw_ribbon(p.scene, stroke_r, feather, color);

    // crisp frequency band handle dots along the curve in the editor view
    if detailed {
        for freq in EQ_FREQS {
            let (nx, ny) = y_at_u(eq_freq_u(freq));
            if eq.enabled {
                p.scene.fill(Rect::new(nx - 5.5, ny - 5.5, 11.0, 11.0), 5.5, Color::WHITE.with_alpha(0.16));
                p.scene.fill(Rect::new(nx - 3.2, ny - 3.2, 6.4, 6.4), 3.2, Color::WHITE);
            } else {
                p.scene.fill(Rect::new(nx - 2.4, ny - 2.4, 4.8, 4.8), 2.4, Color::WHITE.with_alpha(0.32));
            }
        }
    }
}

fn render_audio_quality<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let accent = crate::theme::accent();
    let opts = [
        ("lossless", "Lossless", "Bit-perfect FLAC when available, falls back cleanly", "FLAC"),
        ("high", "High", "Highest bitrate Opus / AAC stream", "OPUS"),
        ("auto", "Auto", "Adapts to your network connection", "AUTO"),
        ("low", "Low", "Data-saving stream for slower connections", "SAVER"),
    ];
    let mut group = card_group();
    for (idx, (val, title, desc, badge)) in opts.iter().enumerate() {
        let me = id_at("aq-opt", idx);
        if ui.clicked(me) {
            shell.settings.audio_quality = (*val).to_string();
            shell.settings.high_quality_audio = *val != "low";
            *dirty = true;
            if *val == "lossless" {
                shell.trigger_lossless_upgrade();
            }
        }
        let active = shell.settings.audio_quality == *val;
        let is_lossless = *val == "lossless";
        let h = hover(ui, me);
        if idx > 0 {
            group = group.child(row_divider());
        }
        let badge_bg = if is_lossless {
            accent.with_alpha(if active { 0.28 } else { 0.14 })
        } else {
            Color::WHITE.with_alpha(if active { 0.14 } else { 0.07 })
        };
        let badge_fg = if is_lossless { accent } else { Color::WHITE.with_alpha(0.76) };
        group = group.child(
            row()
                .id(me)
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .align_center()
                .radius(20.0)
                .bg(if active { accent.with_alpha(0.11) } else { Color::WHITE.with_alpha(0.04 * h) })
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .align_center()
                                .gap(8.0)
                                .child(text(*title, bold(14.0, TEXT)))
                                .child(
                                    row()
                                        .px(6.5)
                                        .py(2.0)
                                        .radius(6.0)
                                        .bg(badge_bg)
                                        .stroke(1.0, badge_fg.with_alpha(0.32))
                                        .child(text(*badge, bold(9.5, badge_fg).tracking(0.05))),
                                ),
                        )
                        .child(text(*desc, font(11.8, TEXT_SECONDARY).lines(1))),
                )
                .child(
                    div()
                        .size(18.0, 18.0)
                        .radius(9.0)
                        .stroke(2.0, if active { accent } else { Color::WHITE.with_alpha(0.3) })
                        .center()
                        .child_if(active, || div().size(8.0, 8.0).radius(4.0).bg(accent)),
                ),
        );
    }

    let studio_only = pref_bool(&shell.settings, &["audioQuality", "studioOnly"], false);
    let instant_fallback = pref_bool(&shell.settings, &["audioQuality", "instantFallback"], true);
    let wait_secs = pref_f32(&shell.settings, &["audioQuality", "providerWaitSecs"], 8.0).clamp(4.0, 15.0);

    let (r_studio, f_studio) = toggle_row(ui, id("aq-studio-only"), Some("music"), "Use only studio version", studio_only);
    let (r_fallback, f_fallback) = toggle_row(ui, id("aq-instant-fb"), Some("sparkles"), "Play standard quality first while lossless loads", instant_fallback);
    let (r_wait, wait_changed) = slider_row(ui, id("aq-wait-secs"), "Provider wait", format!("{}s", wait_secs.round() as i32), wait_secs, 4.0, 15.0, 1.0);

    if f_studio {
        set_pref(&mut shell.settings, &["audioQuality", "studioOnly"], json!(!studio_only));
        *dirty = true;
    }
    if f_fallback {
        set_pref(&mut shell.settings, &["audioQuality", "instantFallback"], json!(!instant_fallback));
        *dirty = true;
    }
    if let Some(v) = wait_changed {
        set_pref(&mut shell.settings, &["audioQuality", "providerWaitSecs"], json!(v.round() as u64));
        *dirty = true;
    }

    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let sess_exp = shell.settings.prefs.pointer("/audioQuality/monochromeSessionExpires").and_then(serde_json::Value::as_i64).unwrap_or(0);
    let verified = sess_exp > now_unix + 30
        && !pref_str(&shell.settings, &["audioQuality", "monochromeSession"], "").trim().is_empty();
    if ui.clicked(id("aq-verify-lossless")) {
        shell.open_lossless_check();
    }
    let verify_row = row()
        .w_full()
        .min_h(56.0)
        .px(16.0)
        .py(10.0)
        .gap(12.0)
        .align_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Lossless verification", bold(13.5, TEXT)))
                .child(text(
                    if verified { "Session active — FLAC ready" } else { "Quick check needed before FLAC streams" },
                    font(11.8, if verified { Color::hex(0x34d399) } else { TEXT_SECONDARY }).lines(1),
                )),
        )
        .child(action_pill(ui, id("aq-verify-lossless"), if verified { "Re-verify" } else { "Verify" }, false, !verified));

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Sound Deck"))
        .child(page_title("Audio Quality"))
        .child(section_title("STREAMING TIER"))
        .child(group)
        .child(section_title("LOSSLESS OPTIONS"))
        .child(
            card_group()
                .child(verify_row)
                .child(row_divider())
                .child(r_studio)
                .child(row_divider())
                .child(r_fallback)
                .child(row_divider())
                .child(r_wait),
        )
}

// playback

fn render_playback<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let pause_mute = pref_bool(&shell.settings, &["playback", "pauseOnMute"], false);
    let remember = pref_bool(&shell.settings, &["playback", "rememberState"], true);
    let keep_shuffle = pref_bool(&shell.settings, &["playback", "persistentShuffle"], false);
    let skip_silence = pref_bool(&shell.settings, &["playback", "skipSilence"], false);
    let no_auto_skip = pref_bool(&shell.settings, &["playback", "disableAutoSkip"], true);
    let timeout = pref_f32(&shell.settings, &["playback", "skipTimeoutSecs"], 12.0);

    let (r_norm, f_norm) = toggle_row(ui, id("pb-norm"), Some("volume"), "Even out songs", shell.settings.normalize_volume);
    let (r_mute, f_mute) = toggle_row(ui, id("pb-mute"), Some("mute"), "Pause when muted", pause_mute);
    let (r_rem, f_rem) = toggle_row(ui, id("pb-rem"), Some("clock"), "Save last state", remember);
    let (r_shuf, f_shuf) = toggle_row(ui, id("pb-shuf"), Some("shuffle"), "Keep shuffle on", keep_shuffle);
    let (r_sil, f_sil) = toggle_row(ui, id("pb-sil"), Some("next"), "Skip silence", skip_silence);
    let (r_fail, f_fail) = toggle_row(ui, id("pb-fail"), Some("pause"), "Don't skip on failure", no_auto_skip);
    let (r_to, to_changed) = slider_row(ui, id("pb-timeout"), "Skip timeout", format!("{}s", timeout as i32), timeout, 5.0, 30.0, 1.0);
    let autoplay = autoplay_enabled(&shell.settings);
    let (r_auto, f_auto) = toggle_row(ui, id("pb-autoplay"), Some("radio"), "Autoplay", autoplay);
    if f_auto {
        set_pref(&mut shell.settings, &["playback", "autoplay"], json!(!autoplay));
        *dirty = true;
    }
    let transition = transition_section(shell, ui, dirty);

    if f_norm {
        shell.settings.normalize_volume = !shell.settings.normalize_volume;
        *dirty = true;
    }
    if f_mute {
        set_pref(&mut shell.settings, &["playback", "pauseOnMute"], json!(!pause_mute));
        *dirty = true;
    }
    if f_rem {
        set_pref(&mut shell.settings, &["playback", "rememberState"], json!(!remember));
        *dirty = true;
    }
    if f_shuf {
        set_pref(&mut shell.settings, &["playback", "persistentShuffle"], json!(!keep_shuffle));
        *dirty = true;
    }
    if f_sil {
        set_pref(&mut shell.settings, &["playback", "skipSilence"], json!(!skip_silence));
        *dirty = true;
    }
    if f_fail {
        set_pref(&mut shell.settings, &["playback", "disableAutoSkip"], json!(!no_auto_skip));
        *dirty = true;
    }
    if let Some(v) = to_changed {
        set_pref(&mut shell.settings, &["playback", "skipTimeoutSecs"], json!(v));
        *dirty = true;
    }

    let sc_fallback = pref_bool(&shell.settings, &["playback", "soundcloudFallback"], false);
    let (r_sc, f_sc) = toggle_row(ui, id("pb-sc-fallback"), Some("radio"), "SoundCloud fallback", sc_fallback);
    if f_sc {
        set_pref(&mut shell.settings, &["playback", "soundcloudFallback"], json!(!sc_fallback));
        *dirty = true;
    }

    let smart_cache = pref_bool(&shell.settings, &["playback", "smartOfflineCache"], false);
    let (r_scache, f_scache) = toggle_row(ui, id("pb-smart-cache"), Some("download"), "Smart offline auto-cache", smart_cache);
    if f_scache {
        set_pref(&mut shell.settings, &["playback", "smartOfflineCache"], json!(!smart_cache));
        *dirty = true;
    }

    let cur_vibe = pref_str(&shell.settings, &["playback", "recommendationVibe"], "mainstream").to_string();
    let mut vibe_row = row().w_full().gap(8.0);
    for (key, label) in [("mainstream", "Mainstream"), ("balanced", "Balanced"), ("deep_cuts", "Deep Cuts")] {
        let vid = id(&format!("pb-vibe-{key}"));
        if ui.clicked(vid) && cur_vibe != key {
            set_pref(&mut shell.settings, &["playback", "recommendationVibe"], json!(key));
            *dirty = true;
        }
        let active = cur_vibe == key;
        let acc = crate::theme::accent();
        vibe_row = vibe_row.child(
            row()
                .id(vid)
                .grow(1.0)
                .py(9.0)
                .radius(12.0)
                .justify_center()
                .align_center()
                .bg(if active { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.05) })
                .stroke(1.0, if active { acc.with_alpha(0.70) } else { Color::WHITE.with_alpha(0.10) })
                .child(text(label, bold(12.0, if active { acc } else { TEXT }))),
        );
    }

    let mut pb_group = card_group().child(r_auto).child(row_divider()).child(r_norm);
    if !shell.phone {
        pb_group = pb_group.child(row_divider()).child(r_mute);
    }
    pb_group = pb_group
        .child(row_divider())
        .child(r_rem)
        .child(row_divider())
        .child(r_shuf)
        .child(row_divider())
        .child(r_sc)
        .child(row_divider())
        .child(r_scache);

    let cur_xfade = super::settings_prefs::crossfade_secs_u8(&shell.settings);
    let mut xfade_row = row().w_full().gap(8.0);
    for (secs_val, label) in [(0u8, "Off"), (2, "2s"), (4, "4s"), (6, "6s"), (8, "8s"), (12, "12s")] {
        let xid = id(&format!("pb-xfade-pill-{secs_val}"));
        if ui.clicked(xid) {
            set_pref(&mut shell.settings, &["playback", "crossfadeSecs"], json!(secs_val));
            set_pref(
                &mut shell.settings,
                &["playback", "transition"],
                json!(if secs_val == 0 { "gapless" } else { "crossfade" }),
            );
            *dirty = true;
        }
        let active = cur_xfade == secs_val;
        let acc = crate::theme::accent();
        xfade_row = xfade_row.child(
            row()
                .id(xid)
                .grow(1.0)
                .py(9.0)
                .radius(12.0)
                .justify_center()
                .align_center()
                .bg(if active { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.05) })
                .stroke(1.0, if active { acc.with_alpha(0.70) } else { Color::WHITE.with_alpha(0.10) })
                .child(text(label, bold(12.0, if active { acc } else { TEXT }))),
        );
    }

    let t_mode = pref_str(&shell.settings, &["playback", "transition"], "gapless");
    let t_secs = pref_f32(&shell.settings, &["playback", "crossfadeSecs"], 0.0).clamp(0.0, 12.0);
    let t_sub = match t_mode {
        "crossfade" if t_secs > 0.0 => format!("Crossfade · {}s", t_secs.round() as i32),
        "quick" => "Quick Mix · 2.5s".to_string(),
        "smooth" => "Smooth Fade · 8s".to_string(),
        "vinyl" => "Vinyl Cut · 0.8s".to_string(),
        _ => "Gapless".to_string(),
    };
    let open_tr = id("pb-open-transition");
    if ui.clicked(open_tr) {
        shell.settings_ui.category = Category::AudioLab;
        shell.settings_ui.audio_lab_sub = Some("transition");
    }
    let open_qual = id("pb-open-quality");
    if ui.clicked(open_qual) {
        shell.settings_ui.category = Category::AudioLab;
        shell.settings_ui.audio_lab_sub = Some("quality");
    }
    let open_np = id("pb-open-nowplaying");
    if ui.clicked(open_np) {
        shell.settings_ui.category = Category::NowPlaying;
    }
    let _ = transition;
    let related = card_group()
        .child(lab_hub_card(ui, open_tr, "shuffle", "Transition", t_sub, t_mode != "gapless", None))
        .child(row_divider())
        .child(lab_hub_card(ui, open_qual, "sparkles", "Audio Quality", "FLAC, Opus & stream bitrate", false, None))
        .child(row_divider())
        .child(lab_hub_card(ui, open_np, "lyrics", "Now playing", "Lyrics, canvas & visualizer", false, None));

    col()
        .w_full()
        .child(page_title("Playback"))
        .child(pb_group)
        .child(section_title("Crossfade"))
        .child(xfade_row)
        .child(section_title("Recommendation vibe"))
        .child(vibe_row)
        .child(section_title("Related"))
        .child(related)
        .child(section_title("Skipping & Recovery"))
        .child(card_group().child(r_sil).child(row_divider()).child(r_fail).child(row_divider()).child(r_to))
}

// gapless, crossfade, quick mix, smooth fade, and vinyl cut — each with its own waveform transition preview
fn transition_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let mode = pref_str(&shell.settings, &["playback", "transition"], "gapless").to_string();
    let secs = pref_f32(&shell.settings, &["playback", "crossfadeSecs"], 6.0).clamp(1.0, 12.0);
    let modes = [
        ("gapless", "Gapless", "Seamless join", 0.04),
        ("crossfade", "Crossfade", "Custom overlap", 0.18 + 0.62 * (secs - 1.0) / 11.0),
        ("quick", "Quick Mix", "2.5s DJ blend", 0.30),
        ("smooth", "Smooth Fade", "8s slow blend", 0.72),
        ("vinyl", "Vinyl Cut", "0.8s crisp dip", 0.14),
    ];
    let mut block = if shell.phone {
        let mut r1 = row().w_full().gap(10.0);
        let mut r2 = row().w_full().gap(10.0);
        let mut r3 = row().w_full().gap(10.0);
        for (i, (key, label, sub, overlap)) in modes.iter().enumerate() {
            let me = id_at("pb-transition", i);
            if ui.clicked(me) && mode != *key {
                set_pref(&mut shell.settings, &["playback", "transition"], json!(key));
                *dirty = true;
            }
            let picked = mode == *key;
            let h = hover(ui, me);
            let lit = ui.flag(crate::ui::sub(me, 3), picked, 0.3);
            let picture = transition_picture::picture(ui, me, *overlap, picked && *key != "gapless").w_full().h(48.0);
            let card = col()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .p(12.0)
                .gap(8.0)
                .radius(18.0)
                .bg(CARD_BG.lerp(Color::hex(0x2a2a2a), h.max(lit * 0.6)))
                .stroke(1.5, Color::WHITE.with_alpha(0.5 * lit))
                .child(picture)
                .child(
                    row()
                        .justify_between()
                        .align_center()
                        .child(col().gap(1.0).child(text(*label, bold(13.5, TEXT))).child(text(*sub, font(11.0, TEXT_SECONDARY))))
                        .child_if(picked, || icon("check", 14.0, TEXT)),
                );
            match i {
                0 | 1 => r1 = r1.child(card),
                2 | 3 => r2 = r2.child(card),
                _ => r3 = r3.child(card).child(div().grow(1.0).min_w(0.0)),
            }
        }
        col().w_full().gap(10.0).child(r1).child(r2).child(r3)
    } else {
        let mut top_row = row().w_full().gap(10.0);
        let mut bot_row = row().w_full().gap(10.0);
        for (i, (key, label, sub, overlap)) in modes.iter().enumerate() {
            let me = id_at("pb-transition", i);
            if ui.clicked(me) && mode != *key {
                set_pref(&mut shell.settings, &["playback", "transition"], json!(key));
                *dirty = true;
            }
            let picked = mode == *key;
            let h = hover(ui, me);
            let lit = ui.flag(crate::ui::sub(me, 3), picked, 0.3);
            let picture = transition_picture::picture(ui, me, *overlap, picked && *key != "gapless").w_full().h(54.0);
            let card = col()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .p(12.0)
                .gap(8.0)
                .radius(20.0)
                .bg(CARD_BG.lerp(Color::hex(0x2a2a2a), h.max(lit * 0.6)))
                .stroke(1.5, Color::WHITE.with_alpha(0.5 * lit))
                .child(picture)
                .child(
                    row()
                        .justify_between()
                        .align_center()
                        .child(col().gap(1.0).child(text(*label, bold(13.5, TEXT))).child(text(*sub, font(11.0, TEXT_SECONDARY))))
                        .child_if(picked, || icon("check", 14.0, TEXT)),
                );
            if i < 2 {
                top_row = top_row.child(card);
            } else {
                bot_row = bot_row.child(card);
            }
        }
        col().w_full().gap(10.0).child(top_row).child(bot_row)
    };
    if mode == "crossfade" {
        let (r_len, len_changed) = slider_row(ui, id("pb-xfade"), "Length", format!("{}s", secs.round() as i32), secs, 1.0, 12.0, 1.0);
        if let Some(v) = len_changed {
            set_pref(&mut shell.settings, &["playback", "crossfadeSecs"], json!(v));
            *dirty = true;
        }
        block = block.child(card_group().child(r_len));
    }
    block
}

// now playing

fn render_now_playing<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let size = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let high_bloom = high_bloom_enabled(&shell.settings);
    let romanize = romanize_enabled(&shell.settings);
    // the switch shows what was picked, and data saver can still keep covers still without flipping it
    let anim_covers = pref_bool(&shell.settings, &["nowPlaying", "animatedCovers"], true);

    let (r_size, size_changed) = slider_row(
        ui,
        id("np-ly-size"),
        "Lyrics text size",
        format!("{}%", (size * 100.0).round() as i32),
        size,
        0.8,
        1.35,
        0.01,
    );
    let offset_s = (shell.settings.lyrics_offset_ms as f32 / 1000.0).clamp(-5.0, 5.0);
    let offset_label = if shell.settings.lyrics_offset_ms == 0 {
        "0.00s".to_string()
    } else {
        format!("{:+.2}s", offset_s)
    };
    let (r_offset, offset_changed) = slider_row(ui, id("np-ly-offset"), "Lyrics timing offset", offset_label, offset_s, -5.0, 5.0, 0.01);
    let (r_rom, f_rom) = toggle_row(ui, id("np-ly-rom"), Some("lyrics"), "Romanise lyrics", romanize);
    let hangul = super::settings_prefs::hangul_readings(&shell.settings);
    let (r_hangul, f_hangul) = toggle_row(ui, id("np-ly-hangul"), Some("lyrics"), "Readings in Hangul (Japanese, Chinese)", hangul);
    let (r_blur, f_blur) = toggle_row(ui, id("np-ly-blur"), Some("expand"), "Distance blur", shell.settings.lyrics_blur);
    let (r_bloom, f_bloom) = toggle_row(ui, id("np-ly-bloom"), Some("sparkles"), "High quality bloom", high_bloom);
    let vid_cc = super::settings_prefs::video_captions_enabled(&shell.settings);
    let (r_vid_cc, f_vid_cc) = toggle_row(ui, id("np-vid-cc"), Some("lyrics"), "Music video captions (CC)", vid_cc);
    let (r_cov, f_cov) = toggle_row(ui, id("np-anim-cov"), Some("album"), "Apple Music animated covers", anim_covers);
    let hq_cov = pref_bool(&shell.settings, &["nowPlaying", "canvasBestQuality"], true);
    let (r_hq, f_hq) = toggle_row(ui, id("np-anim-hq"), Some("expand"), "High quality animated covers", hq_cov);
    let canvas_bg = canvas_background_enabled(&shell.settings);
    let (r_cbg, f_cbg) = toggle_row(ui, id("np-canvas-bg"), Some("sparkles"), "Show it behind the player too", canvas_bg);
    let style = player_style_section(shell, ui, dirty);
    if f_cbg {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBackground"], json!(!canvas_bg));
        *dirty = true;
    }
    if let Some(v) = size_changed {
        shell.settings.lyrics_size = v as f64;
        *dirty = true;
    }
    if let Some(v) = offset_changed {
        shell.settings.lyrics_offset_ms = (v * 1000.0).round() as i32;
        *dirty = true;
    }
    if f_rom {
        set_pref(&mut shell.settings, &["nowPlaying", "romanizeLyrics"], json!(!romanize));
        *dirty = true;
    }
    // the readings are worked out as lyrics load, so the song playing now loads its lyrics again to show the change at once
    if f_hangul {
        set_pref(&mut shell.settings, &["nowPlaying", "hangulReadings"], json!(!hangul));
        super::romanize::HANGUL.store(!hangul, std::sync::atomic::Ordering::Relaxed);
        if let (Some(song), super::LyricsState::Found(_)) = (shell.current.clone(), &shell.lyrics) {
            let pick = shell.lyrics_source.map_or(crate::backend::LyricsPick::Usual, crate::backend::LyricsPick::Provider);
            shell.backend.lyrics(song, pick);
        }
        *dirty = true;
    }
    if f_blur {
        shell.settings.lyrics_blur = !shell.settings.lyrics_blur;
        *dirty = true;
    }
    if f_bloom {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsHighBloom"], json!(!high_bloom));
        shell.settings.lyrics_glow = !high_bloom;
        *dirty = true;
    }
    if f_vid_cc {
        set_pref(&mut shell.settings, &["nowPlaying", "videoCaptions"], json!(!vid_cc));
        shell.video_captions = !vid_cc;
        *dirty = true;
    }
    if f_cov {
        set_pref(&mut shell.settings, &["nowPlaying", "animatedCovers"], json!(!anim_covers));
        *dirty = true;
    }
    if f_hq {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBestQuality"], json!(!hq_cov));
        *dirty = true;
    }
    if (f_cov || f_hq) && animated_covers_enabled(&shell.settings) {
        let hq = canvas_high_quality(&shell.settings);
        if let Some(song) = shell.current.clone() {
            shell.backend.canvas(song, hq);
        }
        if let Some((aid, url)) = shell.artist.as_ref().and_then(|a| Some((a.id.clone(), a.video()?.to_string()))) {
            shell.backend.artist_clip(&aid, &url, hq);
        }
        if let Some(page) = shell.route.as_ref() {
            if let Some(Ok(col_data)) = &page.loaded {
                let key = format!("{:?}", page.opened.id);
                let is_album = matches!(page.opened.id, crate::backend::CollectionId::Album(_));
                shell.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, col_data.songs.first().cloned(), hq);
            }
        }
    }
    if f_hq && shell.video_mode {
        if let Some(song) = shell.current.clone() {
            shell.video_loading = true;
            shell.backend.video_stream(song, shell.video_quality);
        }
    }

    let viz_on = super::settings_prefs::visualizer_enabled(&shell.settings);
    let (r_viz, f_viz) = toggle_row(ui, id("np-viz"), Some("chart"), "Audio visualizer in full player", viz_on);
    if f_viz {
        set_pref(&mut shell.settings, &["nowPlaying", "visualizer"], json!(!viz_on));
        *dirty = true;
    }

    let hq_song_cov = super::settings_prefs::high_quality_covers(&shell.settings);
    let (r_hq_song_cov, f_hq_song_cov) = toggle_row(ui, id("np-hq-song-cov"), Some("album"), "High quality song cover", hq_song_cov);
    if f_hq_song_cov {
        set_pref(&mut shell.settings, &["nowPlaying", "highQualityCovers"], json!(!hq_song_cov));
        *dirty = true;
    }

    let cur_seek = super::settings_prefs::seekbar_style(&shell.settings).to_string();
    let mut seek_row = row().w_full().gap(8.0);
    for (key, label) in [("wavelength", "Wavelength"), ("wavey", "Wavey"), ("simple", "Simple")] {
        let sid = id(&format!("np-seek-style-{key}"));
        if ui.clicked(sid) && cur_seek != key {
            set_pref(&mut shell.settings, &["nowPlaying", "seekbarStyle"], json!(key));
            *dirty = true;
        }
        let active = cur_seek == key;
        let acc = crate::theme::accent();
        let preview_key = key;
        let preview_col = if active { acc } else { Color::WHITE.with_alpha(0.55) };
        let mini_preview = crate::ui::paint(move |p: &mut crate::ui::Painter<'_>, r: crate::gfx::Rect| {
            let cy = r.y + r.h * 0.5;
            match preview_key {
                "wavelength" => {
                    let heights = [0.35_f32, 0.72, 0.95, 0.55, 0.82, 0.42, 0.65, 0.30, 0.48, 0.28];
                    let n = heights.len();
                    let bw = 3.0_f32;
                    let step = (r.w - bw) / (n - 1).max(1) as f32;
                    for (i, &hf) in heights.iter().enumerate() {
                        let bh = (r.h * hf).max(3.0);
                        let c = if i < 6 { preview_col } else { Color::WHITE.with_alpha(0.20) };
                        p.scene.fill(crate::gfx::Rect::new(r.x + i as f32 * step, cy - bh * 0.5, bw, bh), 1.5, c);
                    }
                }
                "wavey" => {
                    let played_w = r.w * 0.62;
                    let mut x = 0.0_f32;
                    while x <= played_w {
                        let y = cy + (x * 0.24).sin() * 4.0;
                        p.scene.fill(crate::gfx::Rect::new(r.x + x, y - 1.2, 2.4, 2.4), 1.2, preview_col);
                        x += 2.2;
                    }
                    p.scene.fill(crate::gfx::Rect::new(r.x + played_w, cy - 1.0, r.w - played_w, 2.0), 1.0, Color::WHITE.with_alpha(0.20));
                }
                _ => {
                    let played_w = r.w * 0.62;
                    p.scene.fill(crate::gfx::Rect::new(r.x, cy - 1.5, r.w, 3.0), 1.5, Color::WHITE.with_alpha(0.18));
                    p.scene.fill(crate::gfx::Rect::new(r.x, cy - 1.5, played_w, 3.0), 1.5, preview_col);
                }
            }
        })
        .size(64.0, 16.0);
        seek_row = seek_row.child(
            col()
                .id(sid)
                .grow(1.0)
                .py(10.0)
                .gap(7.0)
                .radius(12.0)
                .align_center()
                .bg(if active { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.05) })
                .stroke(1.0, if active { acc.with_alpha(0.70) } else { Color::WHITE.with_alpha(0.10) })
                .child(mini_preview)
                .child(text(label, bold(12.0, if active { acc } else { TEXT }))),
        );
    }

    let cur_sub_mode = super::settings_prefs::lyrics_sub_mode(&shell.settings);
    let mut sub_mode_row = row().w_full().gap(8.0);
    for (key, label) in [("auto", "Auto"), ("translation", "Translation"), ("off", "Off")] {
        let mid = id(&format!("np-ly-submode-{key}"));
        if ui.clicked(mid) && cur_sub_mode != key {
            set_pref(&mut shell.settings, &["lyrics", "subMode"], json!(key));
            *dirty = true;
        }
        let active = cur_sub_mode == key;
        let acc = crate::theme::accent();
        sub_mode_row = sub_mode_row.child(
            row()
                .id(mid)
                .grow(1.0)
                .py(10.0)
                .radius(12.0)
                .justify_center()
                .align_center()
                .bg(if active { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.05) })
                .stroke(1.0, if active { acc.with_alpha(0.70) } else { Color::WHITE.with_alpha(0.10) })
                .child(text(label, bold(12.5, if active { acc } else { TEXT }))),
        );
    }

    col()
        .w_full()
        .child(page_title("Now playing"))
        .child(section_title("Player style"))
        .child(style)
        .child(section_title("Seekbar style"))
        .child(seek_row)
        .child(section_title("Lyrics"))
        .child(
            card_group()
                .child(r_blur)
                .child(row_divider())
                .child(r_bloom)
                .child(row_divider())
                .child(r_size)
                .child(row_divider())
                .child(r_offset)
                .child(row_divider())
                .child(r_rom)
                .child_if(romanize, || row_divider())
                .child_if(romanize, || r_hangul)
                .child(row_divider())
                .child(r_vid_cc),
        )
        .child(section_title("Sub-line display"))
        .child(sub_mode_row)
        .child(section_title("Lyrics translation"))
        .child(translation_section(shell, ui, dirty))
        .child(section_title("Artwork & Visuals"))
        .child(
            card_group()
                .child(r_hq_song_cov)
                .child(row_divider())
                .child(r_cov)
                .child_if(anim_covers, row_divider)
                .child_if(anim_covers, || r_cbg)
                .child(row_divider())
                .child(r_viz)
                .child_if(anim_covers, row_divider)
                .child_if(anim_covers, || r_hq),
        )
}

// edge to edge or square, each card a tiny full player drawn with the playing song's cover
fn translation_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    use cadenza_core::lyrics::translate::{provider_by_id, PROVIDERS};
    let on = pref_bool(&shell.settings, &["lyrics", "translate", "enabled"], false);
    let provider_id = pref_str(&shell.settings, &["lyrics", "translate", "provider"], "Google").to_string();
    let mut target_lang = pref_str(&shell.settings, &["lyrics", "translate", "targetLang"], "en").to_string();
    let mut api_key = pref_str(&shell.settings, &["lyrics", "translate", "apiKey"], "").to_string();
    let mut base_url = pref_str(&shell.settings, &["lyrics", "translate", "baseUrl"], "").to_string();
    let mut model = pref_str(&shell.settings, &["lyrics", "translate", "model"], "").to_string();
    let info = provider_by_id(&provider_id);

    let (r_on, flip_on) = toggle_row(ui, id("tr-enable"), Some("lyrics"), "Translate lyrics", on);
    if flip_on {
        set_pref(&mut shell.settings, &["lyrics", "translate", "enabled"], json!(!on));
        *dirty = true;
    }

    let mut chips = row().w_full().wrap().gap(7.0).px(14.0).py(10.0);
    for (idx, p) in PROVIDERS.iter().enumerate() {
        let me = id_at("tr-prov", idx);
        if ui.clicked(me) {
            set_pref(&mut shell.settings, &["lyrics", "translate", "provider"], json!(p.id));
            *dirty = true;
        }
        let active = info.id == p.id;
        let h = hover(ui, me);
        chips = chips.child(
            row()
                .id(me)
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
                .child(text(p.label, bold(12.0, if active { Color::BLACK } else { TEXT }))),
        );
    }

    let (lang_field, lang_ed, _) = text_field(
        ui,
        id("tr-lang"),
        &mut target_lang,
        TextFieldOpts { placeholder: "Target language (e.g. en, es, ja, ko)", max_len: 12, ..TextFieldOpts::default() },
    );
    if lang_ed {
        set_pref(&mut shell.settings, &["lyrics", "translate", "targetLang"], json!(target_lang));
        *dirty = true;
    }

    let mut card = card_group()
        .child(r_on)
        .child(row_divider())
        .child(chips)
        .child(row_divider())
        .child(col().w_full().px(14.0).py(10.0).gap(6.0).child(text("Target language", bold(13.0, TEXT))).child(lang_field));

    if info.needs_key {
        let (key_field, key_ed, _) = text_field(
            ui,
            id("tr-key"),
            &mut api_key,
            TextFieldOpts { placeholder: "Paste API key", max_len: 200, ..TextFieldOpts::default() },
        );
        if key_ed {
            set_pref(&mut shell.settings, &["lyrics", "translate", "apiKey"], json!(api_key));
            *dirty = true;
        }
        card = card
            .child(row_divider())
            .child(col().w_full().px(14.0).py(10.0).gap(6.0).child(text(format!("{} API key", info.label), bold(13.0, TEXT))).child(key_field));
    }

    if info.id == "Custom" || info.id == "Ollama" {
        let (url_field, url_ed, _) = text_field(
            ui,
            id("tr-url"),
            &mut base_url,
            TextFieldOpts { placeholder: "http://localhost:11434/v1", max_len: 200, ..TextFieldOpts::default() },
        );
        if url_ed {
            set_pref(&mut shell.settings, &["lyrics", "translate", "baseUrl"], json!(base_url));
            *dirty = true;
        }
        card = card
            .child(row_divider())
            .child(col().w_full().px(14.0).py(10.0).gap(6.0).child(text("Endpoint URL", bold(13.0, TEXT))).child(url_field));
    }

    if info.is_ai {
        let ph = if info.default_model.is_empty() { "Model name" } else { info.default_model };
        let (model_field, model_ed, _) = text_field(
            ui,
            id("tr-model"),
            &mut model,
            TextFieldOpts { placeholder: ph, max_len: 120, ..TextFieldOpts::default() },
        );
        if model_ed {
            set_pref(&mut shell.settings, &["lyrics", "translate", "model"], json!(model));
            *dirty = true;
        }
        card = card
            .child(row_divider())
            .child(col().w_full().px(14.0).py(10.0).gap(6.0).child(text("Model", bold(13.0, TEXT))).child(model_field));
    }

    card
}

fn player_style_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let cur_style = super::settings_prefs::player_style(&shell.settings).to_string();
    let url = shell.current.as_ref().map(|s| s.thumbnail.clone()).unwrap_or_default();
    let cover = shell.images.get(&shell.backend, &url, 96.0, 96.0, 2.0);
    let acc = crate::theme::accent();
    let lg = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let styles = [
        ("edge", "Full"),
        ("square", "Card"),
        ("vinyl", "Vinyl"),
        ("minimal", "Minimal"),
    ];
    let mut cards = row().w_full().gap(10.0).wrap();
    for (i, (key, label)) in styles.into_iter().enumerate() {
        let me = id_at("np-style", i);
        if ui.clicked(me) && cur_style != key {
            set_pref(&mut shell.settings, &["nowPlaying", "playerStyle"], json!(key));
            *dirty = true;
        }
        let picked = cur_style == key;
        let h = hover(ui, me);
        let lit = ui.flag(crate::ui::sub(me, 3), picked, 0.28);
        let is_phone = shell.phone;
        let pic_h = if is_phone { 112.0 } else { 88.0 };
        let picture = paint(move |p: &mut Painter<'_>, r: Rect| {
            if is_phone {
                mobile_style_picture(p, r, key, cover, acc);
            } else {
                style_picture(p, r, key, cover, acc);
            }
        })
        .w_full()
        .h(pic_h);
        let mut card = col()
            .id(me)
            .grow(1.0)
            .min_w(148.0)
            .p(11.0)
            .gap(8.0)
            .radius(16.0)
            .bg(if lg {
                Color::WHITE.with_alpha(0.06 + 0.05 * h.max(lit * 0.7))
            } else {
                CARD_BG.lerp(crate::theme::SURFACE_ELEVATED, h.max(lit * 0.6))
            })
            .stroke(1.25, if picked { acc.with_alpha(0.75) } else { Color::WHITE.with_alpha(0.08 + 0.10 * h) })
            .child(picture)
            .child(
                row()
                    .justify_between()
                    .align_center()
                    .child(text(label, bold(13.0, TEXT)))
                    .child_if(picked, || {
                        row()
                            .size(20.0, 20.0)
                            .radius(6.5)
                            .center()
                            .bg(acc)
                            .child(icon("check", 11.5, crate::theme::BG))
                    }),
            );
        if lg {
            card = card.glass(crate::theme::liquid_blur() * 0.65, crate::theme::liquid_sat()).clip();
        }
        cards = cards.child(card);
    }
    cards
}

// Portrait mobile phone mockup preview for Edge to edge vs Studio Square in Mobile Settings
fn mobile_style_picture(p: &mut Painter<'_>, r: Rect, style: &str, cover: Option<ImageId>, acc: Color) {
    let pw = (r.h * 0.56).min(r.w * 0.72).max(58.0);
    let phone = Rect::new(r.x + (r.w - pw) * 0.5, r.y + 2.0, pw, r.h - 4.0);
    let bg_top = if style == "minimal" { Color::hex(0x090b10) } else { Color::hex(0x131722) };
    let bg_bot = Color::hex(0x06080d);
    p.scene.fill(
        phone,
        12.0,
        Fill::Linear { from: (phone.x, phone.y), to: (phone.x, phone.bottom()), start: bg_top, end: bg_bot },
    );
    p.scene.push_clip(phone, 12.0);
    if style == "vinyl" {
        let side = (pw - 14.0).min(phone.h * 0.44);
        let cx = phone.x + (pw - side) * 0.5;
        let cy = phone.y + 14.0;
        let disc = Rect::new(cx, cy, side, side);
        p.scene.fill(disc, side * 0.5, Color::hex(0x0a0b0f));
        p.scene.stroke(disc, side * 0.5, 1.0, Color::WHITE.with_alpha(0.22));
        let groove = Rect::new(cx + side * 0.14, cy + side * 0.14, side * 0.72, side * 0.72);
        p.scene.stroke(groove, side * 0.36, 0.75, Color::WHITE.with_alpha(0.08));
        let ls = side * 0.48;
        let lbl = Rect::new(cx + (side - ls) * 0.5, cy + (side - ls) * 0.5, ls, ls);
        match cover {
            Some(c) => p.scene.image(c, lbl, ls * 0.5, 1.0),
            None => p.scene.fill(lbl, ls * 0.5, acc.lerp(Color::hex(0x23293a), 0.55)),
        }
        let hs = (side * 0.12).max(4.0);
        p.scene.fill(Rect::new(cx + (side - hs) * 0.5, cy + (side - hs) * 0.5, hs, hs), hs * 0.5, Color::hex(0x0a0b0f));
        let ly = disc.bottom() + 7.0;
        p.scene.fill(Rect::new(phone.x + pw * 0.22, ly, pw * 0.56, 3.0), 1.5, Color::WHITE.with_alpha(0.75));
    } else if style == "minimal" {
        let side = (pw * 0.44).min(phone.h * 0.26);
        let cx = phone.x + (pw - side) * 0.5;
        let cy = phone.y + 22.0;
        let art = Rect::new(cx, cy, side, side);
        match cover {
            Some(c) => p.scene.image(c, art, 5.0, 1.0),
            None => p.scene.fill(art, 5.0, acc.lerp(Color::hex(0x23293a), 0.65)),
        }
        p.scene.stroke(art, 5.0, 0.75, Color::WHITE.with_alpha(0.20));
    } else if style == "square" {
        let side = (pw - 18.0).min(phone.h * 0.42);
        let cx = phone.x + (pw - side) * 0.5;
        let cy = phone.y + 14.0;
        let art = Rect::new(cx, cy, side, side);
        match cover {
            Some(c) => p.scene.image(c, art, 6.0, 1.0),
            None => p.scene.fill(art, 6.0, acc.lerp(Color::hex(0x23293a), 0.65)),
        }
        p.scene.stroke(art, 6.0, 0.75, Color::WHITE.with_alpha(0.18));
        let ly = art.bottom() + 7.0;
        p.scene.fill(Rect::new(phone.x + pw * 0.22, ly, pw * 0.56, 3.0), 1.5, Color::WHITE.with_alpha(0.75));
    } else {
        let eh = phone.h * 0.62;
        let top_art = Rect::new(phone.x, phone.y, pw, eh);
        let a = pw / eh.max(1.0);
        let uv = [0.5 - 0.5 * a.clamp(0.1, 1.0), 0.0, 0.5 + 0.5 * a.clamp(0.1, 1.0), 1.0];
        // image_uv_ramped takes scene coordinates: fade out at top_art.bottom(), full opacity from top half down to 50%
        let ramp = [None, Some(((phone.x, top_art.bottom()), (phone.x, phone.y + eh * 0.48)))];
        match cover {
            Some(c) => p.scene.image_uv_ramped(c, top_art, uv, 1.0, ramp),
            None => p.scene.fill(
                top_art,
                0.0,
                Fill::Linear { from: (phone.x, phone.y), to: (phone.x, top_art.bottom()), start: acc.with_alpha(0.65), end: Color::TRANSPARENT },
            ),
        }
        let ly = top_art.bottom() - 12.0;
        p.scene.fill(Rect::new(phone.x + pw * 0.18, ly, pw * 0.64, 3.0), 1.5, Color::WHITE.with_alpha(0.85));
    }
    p.scene.fill(Rect::new(phone.x + pw * 0.36, phone.y + 5.0, pw * 0.28, 2.0), 1.0, Color::WHITE.with_alpha(0.45));
    let ty = phone.bottom() - 34.0;
    p.scene.fill(Rect::new(phone.x + 8.0, ty, pw * 0.54, 3.5), 1.75, Color::WHITE.with_alpha(0.85));
    let sy = ty + 8.0;
    p.scene.fill(Rect::new(phone.x + 8.0, sy, pw - 16.0, 2.2), 1.1, Color::WHITE.with_alpha(0.20));
    p.scene.fill(Rect::new(phone.x + 8.0, sy, (pw - 16.0) * 0.58, 2.2), 1.1, acc);
    let by = sy + 7.0;
    p.scene.fill(Rect::new(phone.x + pw * 0.5 - 6.0, by, 12.0, 10.0), 3.0, Color::WHITE.with_alpha(0.85));
    p.scene.pop_clip();
    p.scene.stroke(phone, 12.0, 1.0, Color::WHITE.with_alpha(0.18));
}

// Cadenza mini full-screen player preview (Edge-to-edge bleed vs Studio Square vs Spinning Vinyl vs Minimal)
fn style_picture(p: &mut Painter<'_>, r: Rect, style: &str, cover: Option<ImageId>, acc: Color) {
    let bg_top = if style == "minimal" { Color::hex(0x090b10) } else { Color::hex(0x131724) };
    let bg_bot = if style == "minimal" { Color::hex(0x05060a) } else { Color::hex(0x0b0e16) };
    p.scene.fill(
        r,
        10.0,
        Fill::Linear {
            from: (r.x, r.y),
            to: (r.x, r.bottom()),
            start: bg_top,
            end: bg_bot,
        },
    );
    p.scene.stroke(r, 10.0, 1.0, Color::WHITE.with_alpha(0.08));

    let half = r.w * 0.48;
    // miniature squared-smooth top-left controls
    p.scene.fill(Rect::new(r.x + 8.0, r.y + 7.0, 9.0, 9.0), 3.0, Color::WHITE.with_alpha(0.14));
    p.scene.fill(Rect::new(r.x + 20.0, r.y + 7.0, 9.0, 9.0), 3.0, Color::WHITE.with_alpha(0.14));

    if style == "vinyl" {
        let side = (half * 0.62).min(r.h * 0.56);
        let cx = r.x + half * 0.52;
        let cy = r.y + r.h * 0.44;
        let disc = Rect::new(cx - side * 0.5, cy - side * 0.5, side, side);
        p.scene.soft(disc.outset(8.0), side * 0.5 + 8.0, 16.0, acc.with_alpha(0.18));
        p.scene.fill(disc, side * 0.5, Color::hex(0x0a0b0f));
        p.scene.stroke(disc, side * 0.5, 1.0, Color::WHITE.with_alpha(0.24));
        for f in [0.80_f32, 0.64] {
            let gs = side * f;
            p.scene.stroke(Rect::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs), gs * 0.5, 0.75, Color::WHITE.with_alpha(0.08));
        }
        let ls = side * 0.48;
        let lbl = Rect::new(cx - ls * 0.5, cy - ls * 0.5, ls, ls);
        match cover {
            Some(c) => p.scene.image(c, lbl, ls * 0.5, 1.0),
            None => p.scene.fill(lbl, ls * 0.5, acc.lerp(Color::hex(0x23293a), 0.55)),
        }
        let hs = (side * 0.12).max(4.0);
        p.scene.fill(Rect::new(cx - hs * 0.5, cy - hs * 0.5, hs, hs), hs * 0.5, Color::hex(0x0a0b0f));
        let bar_y = disc.bottom() + 7.0;
        p.scene.fill(Rect::new(disc.x, bar_y, side, 2.5), 1.25, Color::WHITE.with_alpha(0.18));
        p.scene.fill(Rect::new(disc.x, bar_y, side * 0.55, 2.5), 1.25, acc);
        p.scene.fill(Rect::new(cx - 4.0, bar_y + 6.0, 8.0, 4.0), 2.0, Color::WHITE.with_alpha(0.75));
    } else if style == "minimal" {
        let side = (half * 0.36).min(r.h * 0.34);
        let cx = r.x + half * 0.52;
        let cy = r.y + r.h * 0.42;
        let card = Rect::new(cx - side * 0.5, cy - side * 0.5, side, side);
        match cover {
            Some(c) => p.scene.image(c, card, 5.0, 1.0),
            None => p.scene.fill(card, 5.0, acc.lerp(Color::hex(0x23293a), 0.65)),
        }
        p.scene.stroke(card, 5.0, 0.8, Color::WHITE.with_alpha(0.22));
        let bar_w = half * 0.58;
        let bar_y = card.bottom() + 10.0;
        p.scene.fill(Rect::new(cx - bar_w * 0.5, bar_y, bar_w, 2.2), 1.1, Color::WHITE.with_alpha(0.18));
        p.scene.fill(Rect::new(cx - bar_w * 0.5, bar_y, bar_w * 0.52, 2.2), 1.1, acc);
        p.scene.fill(Rect::new(cx - 4.0, bar_y + 6.0, 8.0, 3.5), 1.75, Color::WHITE.with_alpha(0.70));
    } else if style == "square" {
        // soft ambient glow behind framed square cover
        let side = (half * 0.56).min(r.h * 0.52);
        let cx = r.x + half * 0.52;
        let cy = r.y + r.h * 0.44;
        let card = Rect::new(cx - side * 0.5, cy - side * 0.5, side, side);
        p.scene.soft(
            Rect::new(card.x - 10.0, card.y - 10.0, side + 20.0, side + 20.0),
            16.0,
            18.0,
            acc.with_alpha(0.20),
        );
        match cover {
            Some(c) => p.scene.image(c, card, 6.0, 1.0),
            None => p.scene.fill(card, 6.0, acc.lerp(Color::hex(0x23293a), 0.65)),
        }
        p.scene.stroke(card, 6.0, 0.8, Color::WHITE.with_alpha(0.18));
        // mini accent seekbar + transport dots below square card
        let bar_y = card.bottom() + 7.0;
        p.scene.fill(Rect::new(card.x, bar_y, side, 2.5), 1.25, Color::WHITE.with_alpha(0.18));
        p.scene.fill(Rect::new(card.x, bar_y, side * 0.55, 2.5), 1.25, acc);
        p.scene.fill(Rect::new(cx - 4.0, bar_y + 6.0, 8.0, 4.0), 2.0, Color::WHITE.with_alpha(0.75));
    } else {
        // atmospheric full-bleed left half dissolving smoothly into Studio Slate
        let left = Rect::new(r.x, r.y, half, r.h);
        let a = left.w / left.h.max(1.0);
        let uv = if a >= 1.0 { [0.0, 0.5 - 0.5 / a, 1.0, 0.5 + 0.5 / a] } else { [0.5 - 0.5 * a, 0.0, 0.5 + 0.5 * a, 1.0] };
        match cover {
            Some(c) => p.scene.image_uv(c, left, uv, 10.0, 0.92),
            None => p.scene.fill(left, 10.0, acc.lerp(Color::hex(0x1f2536), 0.55)),
        }
        let from = left.x + half * 0.42;
        p.scene.fill(
            Rect::new(from, r.y, left.right() - from + 2.0, r.h),
            0.0,
            Fill::Linear { from: (from, 0.0), to: (left.right(), 0.0), start: Color::TRANSPARENT, end: bg_top },
        );
        // mini title + accent seekbar at bottom-left
        p.scene.fill(Rect::new(r.x + 10.0, r.bottom() - 21.0, half * 0.52, 4.0), 2.0, Color::WHITE.with_alpha(0.85));
        p.scene.fill(Rect::new(r.x + 10.0, r.bottom() - 13.0, half * 0.66, 2.5), 1.25, Color::WHITE.with_alpha(0.22));
        p.scene.fill(Rect::new(r.x + 10.0, r.bottom() - 13.0, half * 0.36, 2.5), 1.25, acc);
    }

    // right side: Cadenza lyrics + mini visualizer strip + bottom-right glass dock
    let rx = r.x + half + 10.0;
    let rw = (r.right() - rx - 12.0).max(20.0);
    let widths = [0.76, 0.92, 0.62, 0.78];
    let alphas = if style != "edge" { [0.95, 0.44, 0.24, 0.12] } else { [0.95, 0.52, 0.36, 0.26] };
    for (k, (&wf, &al)) in widths.iter().zip(alphas.iter()).enumerate() {
        let col = if k == 0 { acc.lerp(Color::WHITE, 0.65) } else { Color::WHITE };
        p.scene.fill(Rect::new(rx, r.y + 18.0 + k as f32 * 11.5, rw * wf, 4.5), 2.25, col.with_alpha(al));
    }

    // mini 10-bar spectrum visualizer above the bottom-right dock
    let viz_y = r.bottom() - 24.0;
    const VIZ_H: [f32; 10] = [4.0, 7.0, 10.0, 6.0, 11.0, 8.0, 5.0, 9.0, 6.0, 4.0];
    for (k, &vh) in VIZ_H.iter().enumerate() {
        let bx = rx + k as f32 * 6.0;
        if bx + 3.0 < r.right() - 10.0 {
            p.scene.fill(Rect::new(bx, viz_y - vh, 3.0, vh), 1.5, acc.with_alpha(0.55));
        }
    }

    // miniature Cadenza horizontal bottom-right frosted dock
    let dock_w = (rw * 0.68).clamp(44.0, 72.0);
    let dock = Rect::new(r.right() - dock_w - 8.0, r.bottom() - 16.0, dock_w, 10.0);
    p.scene.fill(dock, 4.0, Color::WHITE.with_alpha(0.12));
    p.scene.stroke(dock, 4.0, 0.75, Color::WHITE.with_alpha(0.20));
    p.scene.fill(Rect::new(dock.x + 4.0, dock.y + 3.0, 5.0, 4.0), 1.5, acc);
}

// app behaviour

fn render_behavior<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let data_saver = pref_bool(&shell.settings, &["behavior", "dataSaver"], false);
    let bg_restrict = background_restriction_enabled(&shell.settings);

    let (r_data, f_data) = toggle_row(ui, id("bh-saver"), Some("download"), "Data saver", data_saver);
    let (r_bg, f_bg) = toggle_row(ui, id("bh-bg-restrict"), Some("clock"), "Background restriction", bg_restrict);
    let (r_exp, f_exp) = toggle_row(ui, id("bh-exp"), Some("close"), "Hide explicit songs on Home", shell.settings.hide_explicit);

    if f_data {
        set_pref(&mut shell.settings, &["behavior", "dataSaver"], json!(!data_saver));
        *dirty = true;
    }
    if f_bg {
        set_pref(&mut shell.settings, &["behavior", "backgroundRestriction"], json!(!bg_restrict));
        *dirty = true;
    }
    if f_exp {
        shell.settings.hide_explicit = !shell.settings.hide_explicit;
        *dirty = true;
    }

    let mut group = card_group().child(language_row(shell, ui, dirty));
    if !shell.phone {
        group = group.child(row_divider()).child(r_bg);
    }
    let group = group.child(row_divider()).child(r_data).child(row_divider()).child(r_exp);
    #[cfg(any(target_os = "linux", windows))]
    let group = tray_rows(shell, ui, dirty, group);

    if shell.phone {
        return col().w_full().child(page_title("App behaviour")).child(group);
    }

    let acc = crate::theme::accent();
    let keycap = |k: &'static str| {
        row()
            .px(8.0)
            .py(3.0)
            .radius(6.0)
            .bg(Color::WHITE.with_alpha(0.08))
            .stroke(1.0, Color::WHITE.with_alpha(0.14))
            .child(text(k, bold(11.0, TEXT)))
    };
    let shortcut_row = |action: &'static str, scope: &'static str, keys: &[&'static str]| {
        let mut caps = row().gap(5.0).align_center();
        for &k in keys {
            caps = caps.child(keycap(k));
        }
        row()
            .w_full()
            .px(14.0)
            .py(9.0)
            .align_center()
            .justify_between()
            .child(
                col()
                    .gap(1.0)
                    .child(text(action, bold(13.0, TEXT)))
                    .child(text(scope, font(11.0, TEXT_SECONDARY))),
            )
            .child(caps)
    };
    let shortcuts_data: [(&'static str, &'static str, &[&'static str]); 11] = [
        ("Play / Pause", "Works anywhere (minimized & full player)", &["Space"]),
        ("Play / Pause (alt)", "Full player only", &["K"]),
        ("Seek backward / forward 5s", "Full player only", &["← / J", "→ / L"]),
        ("Previous / Next track", "Full player only", &["P", "N"]),
        ("Volume up / down (±5%)", "Full player only", &["↑", "↓"]),
        ("Mute / Unmute", "Full player only", &["M"]),
        ("Toggle Fullscreen", "Full player only", &["F"]),
        ("Toggle Queue", "Full player only", &["Q"]),
        ("Toggle Shuffle / Repeat", "Full player only", &["S", "R"]),
        ("Toggle Music Video / Captions", "Full player only", &["V", "C"]),
        ("Close overlay / Minimize player", "Works anywhere", &["Esc"]),
    ];
    let mut shortcuts_card = card_group();
    for (idx, (act, scope, keys)) in shortcuts_data.iter().enumerate() {
        if idx > 0 {
            shortcuts_card = shortcuts_card.child(row_divider());
        }
        shortcuts_card = shortcuts_card.child(shortcut_row(act, scope, keys));
    }

    col()
        .w_full()
        .child(page_title("App behaviour"))
        .child(group)
        .child(section_title("Keyboard shortcuts"))
        .child(
            text("Spacebar controls playback even when minimized. All other shortcuts are active inside the Full Music Player.", font(12.0, acc.with_alpha(0.85)))
                .margin(0.0, 0.0, 8.0, 4.0),
        )
        .child(shortcuts_card)
}

// Desktop close action (Minimize to Tray vs Close Cadenza) and Start Minimized
#[cfg(any(target_os = "linux", windows))]
fn tray_rows<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, group: El<'a>) -> El<'a> {
    let close_to_tray = crate::shell::settings_prefs::close_to_tray_enabled(&shell.settings);
    let start_min = crate::shell::settings_prefs::start_minimized_enabled(&shell.settings);
    let acc = crate::theme::accent();

    let id_tray = id("bh-close-tray");
    let id_exit = id("bh-close-exit");
    if ui.clicked(id_tray) && !close_to_tray {
        set_pref(&mut shell.settings, &["behavior", "closeToTray"], json!(true));
        *dirty = true;
    }
    if ui.clicked(id_exit) && close_to_tray {
        set_pref(&mut shell.settings, &["behavior", "closeToTray"], json!(false));
        *dirty = true;
    }

    let h_tray = hover(ui, id_tray);
    let h_exit = hover(ui, id_exit);
    let seg_btn = |btn_id, label: &'static str, active: bool, h: f32| {
        row()
            .id(btn_id)
            .px(12.0)
            .py(6.0)
            .radius(8.0)
            .center()
            .bg(if active { acc } else { Color::WHITE.with_alpha(0.06 + 0.06 * h) })
            .child(text(label, bold(12.0, if active { crate::theme::BG } else { TEXT })))
    };

    let close_row = row()
        .w_full()
        .min_h(56.0)
        .px(16.0)
        .py(11.0)
        .gap(12.0)
        .align_center()
        .child(light_badge("winMin"))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("When closing Cadenza", bold(14.0, TEXT)))
                .child(text(
                    if close_to_tray {
                        "Minimizes to the system tray and keeps playing."
                    } else {
                        "Exits Cadenza completely when you close the window."
                    },
                    font(11.5, TEXT_SECONDARY),
                )),
        )
        .child(
            row()
                .gap(6.0)
                .p(3.0)
                .radius(10.0)
                .bg(Color::WHITE.with_alpha(0.05))
                .stroke(1.0, Color::WHITE.with_alpha(0.08))
                .child(seg_btn(id_tray, "Minimize to Tray", close_to_tray, h_tray))
                .child(seg_btn(id_exit, "Close Cadenza", !close_to_tray, h_exit)),
        );

    let (r_start_min, f_start_min) = toggle_row_inner(
        ui,
        id("bh-start-min"),
        Some("clock"),
        "Start Minimized",
        Some(("Cadenza will start in the background without opening the main window.", TEXT_SECONDARY)),
        start_min,
    );
    if f_start_min {
        set_pref(&mut shell.settings, &["behavior", "startMinimized"], json!(!start_min));
        *dirty = true;
    }

    let group = group.child(row_divider()).child(close_row);
    #[cfg(windows)]
    let group = {
        let win_startup = crate::shell::settings_prefs::windows_startup_enabled();
        let (r_startup, f_startup) = toggle_row_inner(
            ui,
            id("bh-win-startup"),
            Some("play"),
            "Start with Windows",
            Some(("Launch Cadenza automatically when you sign in to Windows.", TEXT_SECONDARY)),
            win_startup,
        );
        if f_startup {
            let next = !win_startup;
            if crate::shell::settings_prefs::set_windows_startup(next) {
                set_pref(&mut shell.settings, &["behavior", "startWithWindows"], json!(next));
                *dirty = true;
            }
        }
        group.child(row_divider()).child(r_startup)
    };

    let group = group.child(row_divider()).child(r_start_min);
    #[cfg(windows)]
    {
        return group;
    }
    #[cfg(target_os = "linux")]
    {
    if !crate::gnome_panel::is_gnome_session() {
        return group;
    }
    let top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
    let note = if top_bar && shell.top_bar_extension_active() {
        ("Active in your GNOME top bar", GREEN)
    } else if top_bar {
        ("Installed. Log out and back in once so GNOME can load it.", Color::hex(0xfbbf24))
    } else {
        ("Shows Cadenza, Previous, Play/Pause and Next in the top bar", TEXT_SECONDARY)
    };
    let (r_bar, f_bar) = toggle_row_note(ui, id("bh-topbar"), Some("play"), "Show playback buttons in top bar (GNOME)", note, top_bar);
    if f_bar {
        let next = !top_bar;
        set_pref(&mut shell.settings, &["behavior", "topBarControls"], json!(next));
        shell.set_top_bar_controls(next);
        *dirty = true;
    }
    group.child(row_divider()).child(r_bar)
    }
}

// customisation

fn render_appearance<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let cover_r = pref_f32(&shell.settings, &["appearance", "coverRadius"], 14.0).clamp(0.0, 24.0);
    let blur = blur_enabled(&shell.settings);
    let el_blur = element_blur_enabled(&shell.settings);
    let anim = animations_enabled(&shell.settings);
    let anim_cov = animated_covers_enabled(&shell.settings);
    let pill_size = pref_str(&shell.settings, &["customisation", "pillSize"], "standard").to_string();
    let cur_accent = shell
        .settings
        .prefs
        .get("appearance")
        .and_then(|a| a.get("accentHex"))
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .unwrap_or(0xf5a623);

    // Preferred accent color swatches — sleek modern studio grid
    let swatches: &[(u32, &str)] = &[
        (0xf5a623, "Amber"),
        (0xff5c5c, "Coral"),
        (0x34d399, "Mint"),
        (0x38bdf8, "Sky"),
        (0xa78bfa, "Violet"),
        (0xf472b6, "Rose"),
        (0xf4f6fb, "White"),
    ];
    let mut swatch_row = row().gap(8.0).wrap().align_center();
    for (idx, &(hex, name)) in swatches.iter().enumerate() {
        let me = id_at("ap-accent", idx);
        let selected = cur_accent == hex;
        if ui.clicked(me) && !selected {
            set_pref(&mut shell.settings, &["appearance", "accentHex"], json!(hex));
            crate::theme::ACCENT_HEX.store(hex, std::sync::atomic::Ordering::Relaxed);
            *dirty = true;
        }
        let h = hover(ui, me);
        let c = Color::hex(hex);
        swatch_row = swatch_row.child(
            row()
                .id(me)
                .h(34.0)
                .px(11.0)
                .gap(8.0)
                .radius(10.0)
                .align_center()
                .bg(if selected { c.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.045 + 0.055 * h) })
                .stroke(1.0, if selected { c.with_alpha(0.75) } else { Color::WHITE.with_alpha(0.07 + 0.06 * h) })
                .child(div().size(12.0, 12.0).radius(6.0).bg(c))
                .child(text(name, bold(12.0, if selected { TEXT } else { TEXT_SECONDARY }))),
        );
    }
    let oled = super::settings_prefs::oled_mode_enabled(&shell.settings);
    let cover_tint = super::settings_prefs::cover_color_theming_enabled(&shell.settings);
    let cur_style_lbl = match super::settings_prefs::player_style(&shell.settings) {
        "vinyl" => "Vinyl",
        "minimal" => "Minimal",
        "square" => "Card",
        _ => "Full",
    };

    // One-tap Theme Presets
    let presets: &[(&str, &str, u32)] = &[
        ("slate", "Studio Slate", 0xf5a623),
        ("oled", "Pure OLED", 0x38bdf8),
        ("vinyl", "Warm Vinyl", 0xf5a623),
        ("glass", "Midnight Glass", 0xa78bfa),
        ("minimal", "Minimal Mono", 0xf8fafc),
    ];
    let mut preset_row = row().gap(8.0).wrap().align_center();
    for (idx, &(key, label, dot_hex)) in presets.iter().enumerate() {
        let me = id_at("ap-preset", idx);
        if ui.clicked(me) {
            super::settings_prefs::apply_theme_preset(&mut shell.settings, key);
            shell.apply_settings();
            *dirty = true;
        }
        let h = hover(ui, me);
        let dot = Color::hex(dot_hex);
        preset_row = preset_row.child(
            row()
                .id(me)
                .h(34.0)
                .px(12.0)
                .gap(7.0)
                .radius(10.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.05 + 0.06 * h))
                .stroke(1.0, Color::WHITE.with_alpha(0.09 + 0.08 * h))
                .child(div().size(9.0, 9.0).radius(4.5).bg(dot))
                .child(text(label, bold(12.0, TEXT))),
        );
    }

    // Live Preview Card reflecting OLED, Accent, Cover Rounding, and Player Style in real time
    let preview_bg = if oled { Color::BLACK } else { Color::hex(0x0d0f14) };
    let preview_acc = Color::hex(cur_accent);
    let preview_title = shell.current.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| "Midnight City".into());
    let preview_artist = shell.current.as_ref().map(|s| s.artist_names()).unwrap_or_else(|| "Cadenza Live Preview".into());
    let live_preview = col()
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("LIVE PREVIEW", bold(10.0, TEXT_SECONDARY).tracking(0.08)))
                .child(text(format!("{} · {}", if oled { "Pure OLED" } else { "Studio Slate" }, cur_style_lbl), font(11.0, preview_acc))),
        )
        .child(
            row()
                .w_full()
                .p(12.0)
                .gap(12.0)
                .radius(14.0)
                .align_center()
                .bg(preview_bg)
                .stroke(1.0, preview_acc.with_alpha(0.32))
                .child(
                    row()
                        .size(44.0, 44.0)
                        .radius(if cur_style_lbl == "Vinyl" { 22.0 } else { (cover_r * 0.65).clamp(4.0, 14.0) })
                        .center()
                        .bg(preview_acc.with_alpha(0.20))
                        .stroke(1.0, preview_acc.with_alpha(0.55))
                        .child(icon("music", 18.0, preview_acc)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(preview_title, bold(13.0, TEXT).lines(1)))
                        .child(text(preview_artist, font(11.5, TEXT_SECONDARY).lines(1)))
                        .child(
                            div()
                                .w_full()
                                .h(3.5)
                                .radius(2.0)
                                .bg(Color::WHITE.with_alpha(0.14))
                                .child(div().h_full().w_pct(0.58).radius(2.0).bg(preview_acc)),
                        ),
                )
                .child(
                    row()
                        .size(32.0, 32.0)
                        .radius(16.0)
                        .center()
                        .bg(preview_acc)
                        .child(icon("play", 13.0, crate::theme::BG)),
                ),
        )
        .child(preset_row);

    let (r_oled, oled_ch) = toggle_row(
        ui,
        id("ap-oled"),
        Some("sparkles"),
        "Pure Black OLED mode",
        oled,
    );
    if oled_ch {
        let next = !oled;
        set_pref(&mut shell.settings, &["appearance", "oledMode"], json!(next));
        crate::theme::OLED_MODE.store(next, std::sync::atomic::Ordering::Relaxed);
        *dirty = true;
    }
    let (r_cov_tint, cov_tint_ch) = toggle_row(
        ui,
        id("ap-cover-tint"),
        Some("album"),
        "Match cover color",
        cover_tint,
    );
    if cov_tint_ch {
        set_pref(&mut shell.settings, &["appearance", "coverColorTheming"], json!(!cover_tint));
        *dirty = true;
    }

    let r_accent = col()
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .child(live_preview)
        .child(row_divider())
        .child(r_oled)
        .child(row_divider())
        .child(r_cov_tint)
        .child(row_divider())
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(
                    row()
                        .gap(10.0)
                        .align_center()
                        .child(light_badge("sparkles"))
                        .child(text("Accent color", bold(14.0, TEXT))),
                )
                .child(div().size(10.0, 10.0).radius(5.0).bg(Color::hex(cur_accent))),
        )
        .child(swatch_row);

    // Custom workspace wallpaper (PNG, JPG, WebP, animated GIF, or MP4 up to 30s)
    let wp_path = pref_str(&shell.settings, &["appearance", "wallpaperPath"], "").to_string();
    let wp_op = pref_f32(&shell.settings, &["appearance", "wallpaperOpacity"], 0.42).clamp(0.10, 1.0);
    let wp_blur = pref_f32(&shell.settings, &["appearance", "wallpaperBlur"], 0.0).clamp(0.0, 36.0);
    let wp_pick_id = id("ap-wp-pick");
    let wp_clear_id = id("ap-wp-clear");
    if ui.clicked(wp_pick_id) {
        let wake = shell.wake.clone();
        shell.wallpaper.pick_file(wake);
    }
    if ui.clicked(wp_clear_id) {
        set_pref(&mut shell.settings, &["appearance", "wallpaperPath"], json!(""));
        *dirty = true;
    }
    let wp_ext = std::path::Path::new(&wp_path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_uppercase();
    let wp_name = if wp_path.is_empty() {
        "PNG, JPG, WebP, GIF, or MP4 (≤30s)".to_string()
    } else {
        std::path::Path::new(&wp_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom wallpaper")
            .to_string()
    };
    let acc = crate::theme::accent();
    let r_wp = row()
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .align_center()
        .child(light_badge("album"))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(7.0)
                        .align_center()
                        .child(text("Workspace wallpaper", bold(14.0, TEXT)))
                        .child_if(!wp_ext.is_empty(), || {
                            row()
                                .px(6.0)
                                .py(2.0)
                                .radius(5.0)
                                .bg(acc.with_alpha(0.16))
                                .child(text(wp_ext.clone(), bold(10.0, acc)))
                        }),
                )
                .child(text(wp_name, font(11.5, TEXT_SECONDARY).lines(1))),
        )
        .child(
            row()
                .gap(6.0)
                .child(action_pill(ui, wp_pick_id, if wp_path.is_empty() { "Choose..." } else { "Change" }, false, true))
                .child_if(!wp_path.is_empty(), || action_pill(ui, wp_clear_id, "Clear", true, false)),
        );
    let (r_wp_op, wp_op_ch) = slider_row(ui, id("ap-wp-op"), "Wallpaper opacity", format!("{}%", (wp_op * 100.0).round() as i32), wp_op, 0.10, 1.0, 0.01);
    let (r_wp_blur, wp_blur_ch) = slider_row(ui, id("ap-wp-blur"), "Wallpaper blur", format!("{} px", wp_blur.round() as i32), wp_blur, 0.0, 36.0, 1.0);
    if let Some(v) = wp_op_ch {
        set_pref(&mut shell.settings, &["appearance", "wallpaperOpacity"], json!(v));
        *dirty = true;
    }
    if let Some(v) = wp_blur_ch {
        set_pref(&mut shell.settings, &["appearance", "wallpaperBlur"], json!(v));
        *dirty = true;
    }
    let mut wp_group = card_group().child(r_wp);
    if !wp_path.is_empty() {
        wp_group = wp_group
            .child(row_divider())
            .child(r_wp_op)
            .child(row_divider())
            .child(r_wp_blur);
    }

    // Now-Playing Pill size selector
    let pill_opts = [("compact", "Compact"), ("standard", "Standard"), ("large", "Large")];
    let mut pill_btns = row().gap(4.0).p(3.0).radius(10.0).bg(Color::WHITE.with_alpha(0.05));
    for (idx, (val, lbl)) in pill_opts.into_iter().enumerate() {
        let me = id_at("ap-pill-sz", idx);
        let active = val == pill_size;
        if ui.clicked(me) && !active {
            set_pref(&mut shell.settings, &["customisation", "pillSize"], json!(val));
            *dirty = true;
        }
        let h = hover(ui, me);
        pill_btns = pill_btns.child(
            row()
                .id(me)
                .px(11.0)
                .py(5.0)
                .radius(7.5)
                .bg(if active { acc } else { Color::WHITE.with_alpha(0.06 * h) })
                .child(text(lbl, bold(11.5, if active { crate::theme::BG } else { TEXT_SECONDARY }))),
        );
    }
    let r_pill_sz = row()
        .w_full()
        .min_h(52.0)
        .px(16.0)
        .py(10.0)
        .gap(12.0)
        .align_center()
        .child(light_badge("music"))
        .child(text("Now-playing bar size", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
        .child(pill_btns);

    let (r_rad, rad_changed) = slider_row(ui, id("ap-rad"), "Cover rounding", format!("{} px", cover_r.round() as i32), cover_r, 0.0, 24.0, 1.0);
    let (r_cov, f_cov) = toggle_row(ui, id("ap-acov"), Some("album"), "Animated album covers", anim_cov);
    let (r_amb, f_amb) = toggle_row(ui, id("ap-amb"), Some("sparkles"), "Animated ambient backdrop", shell.settings.animated_backgrounds);
    let (r_blur, f_blur) = toggle_row(ui, id("ap-blur"), Some("expand"), "Backdrop blur", blur);
    let r_bq = blur_quality_row(shell, ui, dirty);
    let (r_eb, f_eb) = toggle_row(ui, id("ap-eb"), Some("lyrics"), "Soft blur on lyrics & sections", el_blur);
    let (r_anim, f_anim) = toggle_row(ui, id("ap-anim"), Some("play"), "UI & seekbar animations", anim);

    // Ambient floating particles segmented selector
    let p_cur = super::settings_prefs::particle_style(&shell.settings).to_string();
    let p_opts = [("off", "Off"), ("stardust", "Stardust"), ("embers", "Embers"), ("aurora", "Aurora")];
    let mut p_btns = row().gap(4.0).p(3.0).radius(10.0).bg(Color::WHITE.with_alpha(0.05));
    for (idx, (val, lbl)) in p_opts.into_iter().enumerate() {
        let me = id_at("ap-part", idx);
        let active = val == p_cur;
        if ui.clicked(me) && !active {
            set_pref(&mut shell.settings, &["appearance", "particles"], json!(val));
            *dirty = true;
        }
        let h = hover(ui, me);
        p_btns = p_btns.child(
            row()
                .id(me)
                .px(10.0)
                .py(5.0)
                .radius(7.5)
                .bg(if active { acc } else { Color::WHITE.with_alpha(0.06 * h) })
                .child(text(lbl, bold(11.5, if active { crate::theme::BG } else { TEXT_SECONDARY }))),
        );
    }
    let r_particles = if shell.phone {
        col()
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(10.0)
            .child(row().gap(10.0).align_center().child(light_badge("sparkles")).child(text("Ambient particles", bold(14.0, TEXT))))
            .child(p_btns)
    } else {
        row()
            .w_full()
            .min_h(52.0)
            .px(16.0)
            .py(10.0)
            .gap(12.0)
            .align_center()
            .child(light_badge("sparkles"))
            .child(text("Ambient particles", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
            .child(p_btns)
    };

    if let Some(v) = rad_changed {
        set_pref(&mut shell.settings, &["appearance", "coverRadius"], json!(v));
        *dirty = true;
    }
    if f_cov {
        set_pref(&mut shell.settings, &["nowPlaying", "animatedCovers"], json!(!anim_cov));
        *dirty = true;
    }
    if f_amb {
        shell.settings.animated_backgrounds = !shell.settings.animated_backgrounds;
        *dirty = true;
    }
    if f_blur {
        set_pref(&mut shell.settings, &["appearance", "blur"], json!(!blur));
        *dirty = true;
    }
    if f_eb {
        set_pref(&mut shell.settings, &["appearance", "elementBlur"], json!(!el_blur));
        *dirty = true;
    }
    if f_anim {
        set_pref(&mut shell.settings, &["appearance", "animations"], json!(!anim));
        *dirty = true;
    }

    // Liquid Glass controls (moved from Experimental into Appearance -> Customisation)
    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let lg_int = pref_f32(&shell.settings, &["experimental", "liquidGlassIntensity"], 75.0).clamp(20.0, 100.0);
    let lg_rim = pref_bool(&shell.settings, &["experimental", "liquidGlassRim"], true);
    let lg_cards = pref_bool(&shell.settings, &["experimental", "liquidGlassCards"], true);

    let (r_liquid, f_liquid) = toggle_row(ui, id("ap-liquid-glass"), Some("sparkles"), "Liquid Glass", liquid);
    let (r_lg_int, lg_int_ch) = slider_row(
        ui,
        id("ap-lg-int"),
        "Liquid Glass intensity",
        format!("{}%", lg_int.round() as i32),
        lg_int,
        20.0,
        100.0,
        1.0,
    );
    let (r_lg_rim, f_lg_rim) = toggle_row(ui, id("ap-lg-rim"), Some("expand"), "Specular glass rim", lg_rim);
    let (r_lg_cards, f_lg_cards) = toggle_row(ui, id("ap-lg-cards"), Some("home"), "Liquid Glass on Home & dialogs", lg_cards);

    if f_liquid {
        set_pref(&mut shell.settings, &["experimental", "liquidGlass"], json!(!liquid));
        crate::theme::LIQUID_GLASS.store(!liquid, std::sync::atomic::Ordering::Relaxed);
        *dirty = true;
    }
    if let Some(v) = lg_int_ch {
        set_pref(&mut shell.settings, &["experimental", "liquidGlassIntensity"], json!(v));
        crate::theme::LIQUID_INTENSITY.store(v.round() as u32, std::sync::atomic::Ordering::Relaxed);
        *dirty = true;
    }
    if f_lg_rim {
        set_pref(&mut shell.settings, &["experimental", "liquidGlassRim"], json!(!lg_rim));
        crate::theme::LIQUID_RIM_ON.store(!lg_rim, std::sync::atomic::Ordering::Relaxed);
        *dirty = true;
    }
    if f_lg_cards {
        set_pref(&mut shell.settings, &["experimental", "liquidGlassCards"], json!(!lg_cards));
        crate::theme::LIQUID_CARDS_ON.store(!lg_cards, std::sync::atomic::Ordering::Relaxed);
        *dirty = true;
    }
    let mut lg_group = card_group().child(r_liquid);
    if liquid {
        lg_group = lg_group
            .child(row_divider())
            .child(r_lg_int)
            .child(row_divider())
            .child(r_lg_rim)
            .child(row_divider())
            .child(r_lg_cards);
    }

    let layout_group = if shell.phone {
        card_group().child(r_rad)
    } else {
        card_group().child(r_pill_sz).child(row_divider()).child(r_rad)
    };

    // One-tap Low-End / Performance Mode preset for lower-spec phones & laptops
    let low_end = !blur && !shell.settings.animated_backgrounds && p_cur == "off" && !liquid;
    let (r_low_end, f_low_end) = toggle_row(ui, id("ap-low-end"), Some("clock"), "Low-end performance mode", low_end);
    if f_low_end {
        let enable_low = !low_end;
        set_pref(&mut shell.settings, &["appearance", "blur"], json!(!enable_low));
        set_pref(&mut shell.settings, &["appearance", "elementBlur"], json!(!enable_low));
        set_pref(&mut shell.settings, &["appearance", "particles"], json!(if enable_low { "off" } else { "stardust" }));
        set_pref(&mut shell.settings, &["experimental", "liquidGlass"], json!(!enable_low));
        crate::theme::LIQUID_GLASS.store(!enable_low, std::sync::atomic::Ordering::Relaxed);
        shell.settings.animated_backgrounds = !enable_low;
        shell.settings.lyrics_blur = !enable_low;
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Customisation"))
        .child(section_title("Theme & Wallpaper"))
        .child(card_group().child(r_accent))
        .child(wp_group.margin(10.0, 0.0, 0.0, 0.0))
        .child(section_title("Liquid Glass"))
        .child(lg_group)
        .child(section_title("Layout & Surfaces"))
        .child(layout_group)
        .child(section_title("Motion & Effects"))
        .child(
            card_group()
                .child(r_low_end)
                .child(row_divider())
                .child(r_particles)
                .child(row_divider())
                .child(r_cov)
                .child(row_divider())
                .child(r_amb)
                .child(row_divider())
                .child(r_anim)
                .child(row_divider())
                .child(r_blur)
                .child(row_divider())
                .child(r_bq)
                .child(row_divider())
                .child(r_eb),
        )
}

// the app's language: the computer's own, or english or korean whatever the computer uses
fn language_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [("system", "System"), ("en", "English"), ("ko", "한국어")];
    let current = super::settings_prefs::language(&shell.settings).to_string();
    let mut pills = row().gap(6.0);
    for (idx, (value, label)) in opts.into_iter().enumerate() {
        let me = id_at("bh-lang", idx);
        if ui.clicked(me) && value != current {
            set_pref(&mut shell.settings, &["behavior", "language"], json!(value));
            crate::i18n::set_choice(value);
            // korean lyrics drop their romanised line in korean, so the song playing now loads its lyrics again
            if let (Some(song), super::LyricsState::Found(_)) = (shell.current.clone(), &shell.lyrics) {
                let pick = shell.lyrics_source.map_or(crate::backend::LyricsPick::Usual, crate::backend::LyricsPick::Provider);
                shell.backend.lyrics(song, pick);
            }
            *dirty = true;
        }
        pills = pills.child(action_pill(ui, me, label, false, value == current));
    }
    let copy = col().grow(1.0).min_w(0.0).child(text("Language", bold(14.0, TEXT)));
    if shell.phone {
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(row().gap(12.0).align_center().child(light_badge("info")).child(copy))
            .child(pills.wrap())
    } else {
        row().w_full().min_h(52.0).px(14.0).py(10.0).gap(13.0).child(light_badge("info")).child(copy).child(pills)
    }
}

// three pills for how sharp blurs are, with a line under saying what the picked one costs
fn blur_quality_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [(BlurQuality::UltraLow, "ultraLow", "Ultra low"), (BlurQuality::Low, "low", "Low"), (BlurQuality::High, "high", "High")];
    let current = blur_quality(&shell.settings);
    let mut pills = row().gap(6.0);
    for (idx, (quality, value, label)) in opts.into_iter().enumerate() {
        let me = id_at("ap-bq", idx);
        if ui.clicked(me) && quality != current {
            set_pref(&mut shell.settings, &["appearance", "blurQuality"], json!(value));
            *dirty = true;
        }
        pills = pills.child(action_pill(ui, me, label, false, quality == current));
    }
    let copy = col().grow(1.0).min_w(0.0).child(text("Blur quality", bold(14.0, TEXT)));
    if shell.phone {
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(row().gap(12.0).align_center().child(light_badge("sparkles")).child(copy))
            .child(pills.wrap())
    } else {
        row().w_full().min_h(52.0).px(14.0).py(10.0).gap(13.0).align_center().child(light_badge("sparkles")).child(copy).child(pills)
    }
}

// storage

fn render_storage<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("st-clear")) {
        shell.backend.clear_cache();
    }
    if ui.clicked(id("st-export")) {
        shell.backend.export_user_data();
    }
    if ui.clicked(id("st-import")) {
        shell.backend.import_user_data();
    }
    let st = shell.storage;
    let stat_box = |label: &'static str, value: String| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .p(16.0)
            .radius(22.0)
            .bg(CARD_BG)
            .gap(4.0)
            .child(text(label, font(12.0, TEXT_SECONDARY)))
            .child(text(value, bold(20.0, TEXT)))
    };

    let stats_row = row()
        .w_full()
        .gap(10.0)
        .child(stat_box("Library DB", format_bytes(st.library_bytes)))
        .child(stat_box("Local Audio", format_bytes(st.local_bytes)))
        .child(stat_box("Playlist Covers", format_bytes(st.covers_bytes)));

    col()
        .w_full()
        .child(page_title("Storage"))
        .child(stats_row)
        .child(section_title("Maintenance & Backups"))
        .child(
            card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
                row()
                    .w_full()
                    .wrap()
                    .gap(10.0)
                    .child(action_pill(ui, id("st-clear"), "Clear Cache", false, false))
                    .child(action_pill(ui, id("st-export"), "Export Backup (.json)", false, false))
                    .child(action_pill(ui, id("st-import"), "Import Backup (.json)", false, false)),
            ),
        )
}

// local music

fn render_local<'a>(shell: &mut Shell, ui: &mut Ui, _dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("loc-add")) {
        shell.backend.pick_music_folder();
    }
    if ui.clicked(id("loc-files")) {
        shell.backend.pick_local_files();
    }
    if ui.clicked(id("loc-scan-os")) {
        shell.backend.scan_os_local();
    }
    if ui.clicked(id("loc-rescan")) {
        shell.backend.rescan_local();
    }
    let mut remove_folder = None;
    for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
        if ui.clicked(id_at("loc-rm", idx)) {
            remove_folder = Some(folder.clone());
        }
    }
    if let Some(folder) = remove_folder {
        shell.backend.remove_local_folder(folder);
    }
    let mut remove_file = None;
    for (idx, file) in shell.settings.local_files.iter().enumerate() {
        if ui.clicked(id_at("loc-file-rm", idx)) {
            remove_file = Some(file.clone());
        }
    }
    if let Some(file) = remove_file {
        shell.backend.remove_local_file(file);
    }

    let mut list = card_group();
    if shell.settings.shared_folders.is_empty() {
        list = list.child(text("No folders added — songs are played straight from disk without copying", font(13.0, TEXT_SECONDARY)).p(14.0));
    } else {
        for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
            if idx > 0 {
                list = list.child(row_divider());
            }
            list = list.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("folder"))
                    .child(text(folder.clone(), font(13.0, TEXT).lines(1)).grow(1.0).min_w(0.0))
                    .child(action_pill(ui, id_at("loc-rm", idx), "Remove", true, false)),
            );
        }
    }

    let mut out = col()
        .w_full()
        .child(page_title("Local music"))
        .child(
            row()
                .w_full()
                .wrap()
                .gap(10.0)
                .margin(0.0, 0.0, 14.0, 0.0)
                .child(action_pill(ui, id("loc-add"), "Add folder", false, true))
                .child(action_pill(ui, id("loc-files"), "Import songs", false, false))
                .child(action_pill(ui, id("loc-scan-os"), "Scan whole OS", false, false))
                .child(action_pill(ui, id("loc-rescan"), "Rescan now", false, false)),
        )
        .child(section_title("Watched folders"))
        .child(list);

    if !shell.settings.local_files.is_empty() {
        let mut files = card_group();
        for (idx, file) in shell.settings.local_files.iter().enumerate() {
            if idx > 0 {
                files = files.child(row_divider());
            }
            let name = std::path::Path::new(file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(file.as_str())
                .to_string();
            files = files.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("music"))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(name, font(13.0, TEXT).lines(1)))
                            .child(text(file.clone(), font(11.0, TEXT_SECONDARY).lines(1))),
                    )
                    .child(action_pill(ui, id_at("loc-file-rm", idx), "Remove", true, false)),
            );
        }
        out = out.child(section_title("Imported files")).child(files);
    }
    out
}

// advanced

fn render_advanced<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool) -> El<'a> {
    let providers = shell.settings.provider_metas();

    // handle provider reorder / enable clicks
    for (idx, p) in providers.iter().enumerate() {
        if ui.clicked(id_at("prov-up", idx)) && idx > 0 {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx - 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-dn", idx)) && idx + 1 < providers.len() {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx + 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-tog", idx)) {
            if p.enabled {
                if !shell.settings.lyrics_providers_disabled.contains(&p.id) {
                    shell.settings.lyrics_providers_disabled.push(p.id.clone());
                }
            } else {
                shell.settings.lyrics_providers_disabled.retain(|x| x != &p.id);
            }
            *dirty = true;
        }
    }

    let providers = shell.settings.provider_metas();
    let mut prov_group = card_group();
    for (idx, p) in providers.iter().enumerate() {
        if idx > 0 {
            prov_group = prov_group.child(row_divider());
        }
        let btn = |ui: &mut Ui, me: Id, sym: &'static str, disabled: bool| {
            let h = if disabled { 0.0 } else { hover(ui, me) };
            row()
                .id(me)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .bg(Color::WHITE.with_alpha(if disabled { 0.03 } else { 0.08 + 0.08 * h }))
                .child(text(sym, bold(13.0, Color::WHITE.with_alpha(if disabled { 0.25 } else { 0.9 }))))
        };
        let info = col().grow(1.0).min_w(0.0).child(text(format!("{}. {}", idx + 1, p.display_name), bold(13.5, TEXT)));
        let tog_id = id_at("prov-tog", idx);
        prov_group = prov_group.child(
            row()
                .w_full()
                .px(14.0)
                .py(9.0)
                .gap(8.0)
                .child(info)
                .child(btn(ui, id_at("prov-up", idx), "↑", idx == 0))
                .child(btn(ui, id_at("prov-dn", idx), "↓", idx + 1 >= providers.len()))
                .child(div().id(tog_id).child(toggle_switch(ui, tog_id, p.enabled))),
        );
    }

    // the phone's override lyrics sorting, off lets the source with the most features win and on lets this order decide
    let order_first = pref_bool(&shell.settings, &["nowPlaying", "lyricsOrderOverride"], false);
    let (r_order, f_order) = toggle_row(ui, id("adv-lyrics-order"), Some("list"), "Use my source order", order_first);
    if f_order {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsOrderOverride"], json!(!order_first));
        *dirty = true;
    }
    let show_toast = pref_bool(&shell.settings, &["advanced", "showStreamSourceToast"], false);
    let (r_toast, f_toast) = toggle_row(ui, id("adv-toast"), None, "Show where songs play from", show_toast);
    if f_toast {
        set_pref(&mut shell.settings, &["advanced", "showStreamSourceToast"], json!(!show_toast));
        *dirty = true;
    }
    if ui.clicked(id("adv-reset")) {
        *reset_defaults = true;
    }

    // --- Recommendation Engine (TD-SA-DR) Controls (FR-4 & Section 4.1) ---
    let td_cfg = super::settings_prefs::td_sa_dr_config(&shell.settings);
    let decay_opts = [(7.0_f32, "7d"), (14.0, "14d"), (30.0, "30d")];
    let mut decay_pills = row().gap(6.0);
    for (idx, (days, label)) in decay_opts.into_iter().enumerate() {
        let me = id_at("td-decay", idx);
        let active = (td_cfg.decay_window_days as f32 - days).abs() < 0.5;
        if ui.clicked(me) && !active {
            set_pref(&mut shell.settings, &["recommendation", "decayWindowDays"], json!(days));
            *dirty = true;
            shell.backend.local_recommend();
        }
        decay_pills = decay_pills.child(action_pill(ui, me, label, false, active));
    }
    let decay_row = if shell.phone {
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(row().gap(12.0).align_center().child(light_badge("sparkles")).child(text("Recency decay window", bold(14.0, TEXT))))
            .child(decay_pills.wrap())
    } else {
        row()
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .align_center()
            .child(light_badge("sparkles"))
            .child(text("Recency decay window", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
            .child(decay_pills)
    };

    let (r_like_boost, like_boost_ch) = slider_row(
        ui,
        id("td-like-boost"),
        "Like boost weight",
        format!("+{:.1}", td_cfg.like_boost),
        td_cfg.like_boost as f32,
        0.5,
        3.0,
        0.1,
    );
    if let Some(v) = like_boost_ch {
        set_pref(&mut shell.settings, &["recommendation", "likeBoost"], json!(v));
        *dirty = true;
        shell.backend.local_recommend();
    }

    let mut skip_pills = row().gap(6.0);
    for (idx, lim) in [2usize, 3, 4, 5].into_iter().enumerate() {
        let me = id_at("td-skiplim", idx);
        let active = td_cfg.skip_artist_limit == lim;
        if ui.clicked(me) && !active {
            set_pref(&mut shell.settings, &["recommendation", "skipArtistLimit"], json!(lim));
            *dirty = true;
            shell.backend.local_recommend();
        }
        let lbl = match lim {
            2 => "2 skips",
            3 => "3 skips",
            4 => "4 skips",
            _ => "5 skips",
        };
        skip_pills = skip_pills.child(action_pill(ui, me, lbl, false, active));
    }
    let skip_row = if shell.phone {
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(row().gap(12.0).align_center().child(light_badge("close")).child(text("Artist skip suppression", bold(14.0, TEXT))))
            .child(skip_pills.wrap())
    } else {
        row()
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .align_center()
            .child(light_badge("close"))
            .child(text("Artist skip suppression", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
            .child(skip_pills)
    };

    let mut cap_pills = row().gap(6.0);
    for (idx, cap) in [1usize, 2, 3, 4].into_iter().enumerate() {
        let me = id_at("td-cap", idx);
        let active = td_cfg.max_per_artist == cap;
        if ui.clicked(me) && !active {
            set_pref(&mut shell.settings, &["recommendation", "maxPerArtist"], json!(cap));
            *dirty = true;
            shell.backend.local_recommend();
        }
        let lbl = match cap {
            1 => "1",
            2 => "2",
            3 => "3",
            _ => "4",
        };
        cap_pills = cap_pills.child(action_pill(ui, me, lbl, false, active));
    }
    let cap_row = if shell.phone {
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(row().gap(12.0).align_center().child(light_badge("artist")).child(text("Max songs per artist", bold(14.0, TEXT))))
            .child(cap_pills.wrap())
    } else {
        row()
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .align_center()
            .child(light_badge("artist"))
            .child(text("Max songs per artist", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
            .child(cap_pills)
    };

    if ui.clicked(id("td-refresh")) {
        shell.backend.local_recommend();
        shell.toast("Recommendations refreshed.".into());
    }
    let latency_label = if shell.local_recs.total_events_scanned > 0 {
        format!(
            "Last refresh: {:.2} ms · {} plays analyzed",
            shell.local_recs.elapsed_ms, shell.local_recs.total_events_scanned
        )
    } else {
        "Local recommendation engine ready".to_string()
    };
    let latency_row = if shell.phone {
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(text(latency_label, font(12.0, TEXT_SECONDARY)))
            .child(action_pill(ui, id("td-refresh"), "Refresh now", false, false))
    } else {
        row()
            .w_full()
            .px(14.0)
            .py(10.0)
            .justify_between()
            .align_center()
            .child(text(latency_label, font(12.0, TEXT_SECONDARY)))
            .child(action_pill(ui, id("td-refresh"), "Refresh now", false, false))
    };

    let updates = super::update::section(shell, ui, dirty);
    col()
        .w_full()
        .child(page_title("Advanced"))
        .child(updates)
        .child(section_title("Recommendations"))
        .child(
            card_group()
                .child(decay_row)
                .child(row_divider())
                .child(r_like_boost)
                .child(row_divider())
                .child(skip_row)
                .child(row_divider())
                .child(cap_row)
                .child(row_divider())
                .child(latency_row),
        )
        .child(section_title("Lyrics sources"))
        .child(card_group().child(r_order))
        .child_if(order_first, || prov_group.margin(10.0, 0.0, 0.0, 0.0))
        .child(section_title("Diagnostics"))
        .child(
            card_group()
                .child(r_toast)
                .child(row_divider())
                .child(row().p(12.0).child(action_pill(ui, id("adv-reset"), "Reset all Settings to Default", true, false))),
        )
}

// telemetry (General -> Telemetry)

fn render_telemetry<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let tel_on = super::settings_prefs::telemetry_enabled(&shell.settings);
    let sync_plays = super::settings_prefs::telemetry_sync_plays(&shell.settings);
    let sync_skips = super::settings_prefs::telemetry_sync_skips(&shell.settings);
    let sync_meta = super::settings_prefs::telemetry_sync_metadata(&shell.settings);

    let (r_master, f_master) = toggle_row(ui, id("tel-master"), Some("chart"), "Enable anonymized telemetry", tel_on);
    if f_master {
        let next = !tel_on;
        set_pref(&mut shell.settings, &["telemetry", "enabled"], json!(next));
        if next {
            super::settings_prefs::ensure_telemetry_install_id(&mut shell.settings);
        }
        *dirty = true;
    }

    let (r_plays, f_plays) = toggle_row(ui, id("tel-plays"), Some("play"), "Share play & listen duration", sync_plays);
    if f_plays {
        set_pref(&mut shell.settings, &["telemetry", "syncPlays"], json!(!sync_plays));
        *dirty = true;
    }

    let (r_skips, f_skips) = toggle_row(ui, id("tel-skips"), Some("close"), "Share early skip signals (< 30s)", sync_skips);
    if f_skips {
        set_pref(&mut shell.settings, &["telemetry", "syncSkips"], json!(!sync_skips));
        *dirty = true;
    }

    let (r_meta, f_meta) = toggle_row(ui, id("tel-meta"), Some("music"), "Include track & artist names", sync_meta);
    if f_meta {
        set_pref(&mut shell.settings, &["telemetry", "syncMetadata"], json!(!sync_meta));
        *dirty = true;
    }

    if ui.clicked(id("tel-delete")) {
        let active_id = super::settings_prefs::active_cadenza_id(&shell.settings);
        let user_key = if !active_id.is_empty() {
            active_id
        } else {
            let raw_id = super::settings_prefs::ensure_telemetry_install_id(&mut shell.settings);
            cadenza_core::supabase::hash_pseudonymous_id(&raw_id)
        };
        let u = super::settings_prefs::supabase_url(&shell.settings);
        let k = super::settings_prefs::supabase_anon_key(&shell.settings);
        shell.backend.delete_telemetry(u, k, user_key);
    }

    let is_reg = super::settings_prefs::is_registered_account(&shell.settings);
    let rid = super::settings_prefs::registered_id(&shell.settings);
    let gid = super::settings_prefs::guest_id(&shell.settings);
    let (id_title, id_preview) = if is_reg && !rid.is_empty() {
        ("Cadenza ID", rid)
    } else if !gid.is_empty() {
        ("Guest ID", format!("{gid} (Connect Discord or Google to claim your Cadenza ID)"))
    } else {
        ("Guest ID", "Assigning…".to_string())
    };

    let mut out = col()
        .w_full()
        .child(page_title("Telemetry"))
        .child(
            card_group()
                .child(r_master)
                .child(row_divider())
                .child(
                    text(
                        "Telemetry helps Cadenza deliver far better music recommendations tailored to your taste. It is strictly opt-in (off by default) and only shares your anonymous Cadenza ID and playback signals — never your name, email, or account details.",
                        font(12.5, TEXT_SECONDARY).line_height(1.4),
                    )
                    .p(14.0),
                ),
        );

    if tel_on {
        out = out.child(section_title("What gets shared")).child(
            card_group()
                .child(r_plays)
                .child(row_divider())
                .child(r_skips)
                .child(row_divider())
                .child(r_meta),
        );
    }

    out.child(section_title("Privacy & Data Controls")).child(
        card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(12.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .child(text(id_title, bold(13.5, TEXT)))
                    .child(text(id_preview, bold(12.0, crate::theme::accent()))),
            )
            .child(
                row()
                    .w_full()
                    .wrap()
                    .gap(10.0)
                    .child(action_pill(ui, id("tel-delete"), "Delete Synced Telemetry Data", true, false)),
            ),
    )
}

// experimental (hidden by default; unlocked by tapping the Cadenza icon in Settings 5 times)

fn render_experimental<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("exp-onboarding")) {
        shell.settings_ui.close(&shell.backend);
        shell.launch_onboarding();
    }
    if ui.clicked(id("exp-hide-tab")) {
        set_pref(&mut shell.settings, &["experimental", "unlocked"], json!(false));
        shell.settings_ui.category = Category::Appearance;
        *dirty = true;
        shell.toast("Experimental tab hidden.".into());
    }

    let welcome_row = row()
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(12.0)
        .align_center()
        .child(light_badge("cadenza"))
        .child(text("Welcome Setup", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
        .child(action_pill(ui, id("exp-onboarding"), "Launch", false, true));

    let hide_row = row()
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(12.0)
        .align_center()
        .child(light_badge("flask"))
        .child(text("Experimental tab visibility", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
        .child(action_pill(ui, id("exp-hide-tab"), "Hide tab", true, false));

    col()
        .w_full()
        .child(page_title("Experimental"))
        .child(section_title("SETUP ASSISTANT"))
        .child(card_group().child(welcome_row))
        .child(section_title("LAB ACCESS"))
        .child(card_group().child(hide_row))
}
