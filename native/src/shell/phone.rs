// the iphone's frame, the page full screen with the mini player card and the tab pill floating over its foot like the android app

use super::{Metrics, Shell, Tab};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, SURFACE, TEXT, TEXT_SECONDARY};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, id_at, image, row, text, Curve, El, Ui};
use crate::widgets::bounce;

// the tab pill and the mini player card above it, and the room around them
pub(super) const NAV_H: f32 = 60.0;
pub(super) const MINI_H: f32 = 58.0;
const GAP: f32 = 8.0;
const SIDE: f32 = 14.0;

// how far pages keep their words from the screen's edges
pub(super) const GUTTER: f32 = 20.0;

// home, search, library, stats, and the cadenza settings tab
const TABS: [(&str, &str); 5] = [
    ("home", "homeFilled"),
    ("search", "searchFilled"),
    ("library", "libraryFilled"),
    ("chart", "chart"),
    ("cadenza", "cadenza"),
];

// the parts of the screen the notch, the status bar and the home bar keep for themselves, in points
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

// where the floating mini player and tabs begin, so pages can scroll their last row clear of them
pub(super) fn foot_top(shell: &Shell, m: &Metrics) -> f32 {
    let nav = nav_rect(m);
    if shell.current.is_some() {
        nav.y - GAP - MINI_H
    } else {
        nav.y
    }
}

// the pill sits just above the home bar, and on a phone without one it keeps a small gap from the edge
fn nav_rect(m: &Metrics) -> Rect {
    let below = (m.safe_bottom - 8.0).max(12.0);
    Rect::new(SIDE, m.height - below - NAV_H, m.width - SIDE * 2.0, NAV_H)
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, m: &Metrics) {
    let nav = nav_rect(m);
    let shown = ui.flag(id("mini-shown"), shell.current.is_some(), 0.35);
    if shown > 0.001 {
        let rect = Rect::new(nav.x, nav.y - GAP - MINI_H, nav.w, MINI_H);
        let card = mini(shell, ui, scene.scale()).opacity(shown).offset(0.0, 14.0 * (1.0 - shown));
        ui.render(scene, text_system, card, rect);
        if let Some(r) = ui.rect(id("mini-body")) {
            shell.pill_rect = Some(r);
        }
    }
    let pill = tabs(shell, ui, nav.w);
    ui.render(scene, text_system, pill, nav);
}

pub(super) fn clicks(shell: &mut Shell, ui: &mut Ui) {
    for (i, tab) in [Tab::Home, Tab::Search, Tab::Library, Tab::Stats].into_iter().enumerate() {
        if ui.clicked(id_at("phone-tab", i)) {
            go_to(shell, ui, tab);
        }
    }
    if ui.clicked(id_at("phone-tab", 4)) {
        if !shell.settings_ui.open {
            shell.open_settings(None, None);
        }
        shell.settings_ui.phone_page = false;
    }
    if ui.clicked(id("mini-body")) && shell.current.is_some() {
        if shell.settings_ui.open {
            shell.settings_ui.close(&shell.backend);
            ui.blur();
        }
        shell.full_open = true;
    }
    if ui.clicked(id("mini-like")) {
        if let Some(song) = shell.current.clone().filter(|_| shell.steer.is_none()) {
            if !shell.liked_ids.remove(&song.id) {
                shell.liked_ids.insert(song.id.clone());
            }
            shell.backend.toggle_like(song);
        }
    }
    if ui.clicked(id("mini-play")) {
        shell.toggle_play();
    }
    if ui.clicked(id("mini-next")) {
        shell.next();
    }
}

// a tab tap puts settings away, and tapping the tab already showing goes back to its top page like on ios
fn go_to(shell: &mut Shell, ui: &mut Ui, tab: Tab) {
    let again = shell.tab == tab && !shell.settings_ui.open;
    if shell.settings_ui.open {
        shell.settings_ui.close(&shell.backend);
        ui.blur();
    }
    shell.tab = tab;
    shell.close_route();
    shell.close_artist();
    if again && tab == Tab::Search {
        shell.search.category = None;
    }
    if again && tab == Tab::Local {
        shell.local.selected_album = None;
        shell.local.selected_artist = None;
        shell.local.menu_open = false;
    }
    if tab == Tab::Local {
        shell.backend.local_tracks();
    }
}

// the song playing with its cover, play and skip, and a thin line along the foot for how far in it is
fn mini<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32) -> El<'a> {
    let song = shell.current.clone();
    let (title, artist) = song.as_ref().map(|s| (s.title.clone(), s.artist_names())).unwrap_or_default();
    let cover = song.as_ref().and_then(|s| shell.covers(scale).get(&s.thumbnail, 40.0, 40.0));
    let art = match cover {
        Some(c) => image(c).size(40.0, 40.0).radius(10.0),
        None => row().size(40.0, 40.0).radius(10.0).center().no_shrink().bg(SURFACE).child(icon("music", 16.0, TEXT_SECONDARY)),
    };
    // while the song is still arriving the cover dims and breathes instead of showing a spinner
    let breath = ui.flag(id("mini-buffering"), shell.buffering(), 0.3);
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let art = div()
        .size(40.0, 40.0)
        .no_shrink()
        .radius(10.0)
        .clip()
        .child(art)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));
    let duration = shell.duration();
    let progress = if duration > 0.0 { (shell.position() / duration) as f32 } else { 0.0 };

    let like_id = id("mini-like");
    let play_id = id("mini-play");
    let next_id = id("mini-next");
    let liked = shell.current_liked();
    let like_fill = ui.anim(id("mini-like-fill"), if liked { 1.0 } else { 0.0 }, 0.24, Curve::Ios);
    let like_pop = 1.0 + 0.22 * (like_fill * std::f32::consts::PI).sin();
    let like_scale = bounce(ui, like_id, 1.0, 0.84) * like_pop;
    let play_scale = bounce(ui, play_id, 1.0, 0.86);
    let next_scale = bounce(ui, next_id, 1.0, 0.86);
    let went_on = ui.clicked(next_id);
    let acc = crate::theme::accent();
    let like_col = Color::WHITE.with_alpha(0.72).lerp(acc, like_fill);
    let like = (shell.steer.is_none()).then(|| {
        row()
            .id(like_id)
            .size(36.0, 36.0)
            .center()
            .no_shrink()
            .scale(like_scale)
            .child(icon(if liked { "heartFilled" } else { "heart" }, 17.5, like_col))
    });
    let play = row().id(play_id).size(38.0, 38.0).center().no_shrink().scale(play_scale).child(play_glyph(ui, play_id, shell.playing(), (16.0, 18.0), Color::WHITE));
    let next = row().id(next_id).size(38.0, 38.0).center().no_shrink().scale(next_scale).child(skip_glyph(ui, next_id, false, went_on, (19.0, 13.5), Color::WHITE));

    let line = div()
        .absolute(None, Some(16.0), Some(0.0), Some(16.0))
        .h(2.0)
        .radius(1.0)
        .bg(Color::WHITE.with_alpha(0.12))
        .clip()
        .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(progress.clamp(0.0, 1.0)).bg(acc.lerp(Color::WHITE, 0.25)));

    let me = id("mini-body");
    let press = bounce(ui, me, 1.0, 0.98);
    let lg = crate::theme::is_liquid_glass();
    let blur = if lg { crate::theme::liquid_blur().min(16.0) } else { GLASS_BLUR };
    let sat = if lg { crate::theme::liquid_sat() } else { GLASS_SATURATION };
    let bg = if lg { Color::hex(0x10141f).with_alpha(0.56) } else { GLASS_TINT };
    let rim = if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.08) };
    row()
        .id(me)
        .w_full()
        .h(MINI_H)
        .gap(8.0)
        .pad(9.0, 6.0, 9.0, 9.0)
        .radius(16.0)
        .align_center()
        .glass(blur, sat)
        .bg(bg)
        .stroke(if lg { 1.1 } else { 0.75 }, rim)
        .shadow(10.0, 28.0, Color::BLACK.with_alpha(0.42))
        .clip()
        .scale(press)
        .child_if(lg, || {
            div()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .h(20.0)
                .bg_vertical(crate::theme::liquid_sheen(), Color::TRANSPARENT)
        })
        .child(art)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title, bold(13.5, TEXT).lines(1)))
                .child(text(artist, font(12.0, TEXT_SECONDARY).lines(1))),
        )
        .child_opt(like)
        .child(play)
        .child(next)
        .child(line)
}

// five tabs in one Vitro Liquid Glass pill, with a refracting Liquid Glass lens sliding smoothly under the active tab
fn tabs<'a>(shell: &Shell, ui: &mut Ui, width: f32) -> El<'a> {
    const PAD: f32 = 6.0;
    let open = if shell.settings_ui.open {
        4
    } else {
        match shell.tab {
            Tab::Home => 0,
            Tab::Search => 1,
            Tab::Library | Tab::Local => 2,
            Tab::Stats => 3,
        }
    };
    let acc = crate::theme::accent();
    let lg = crate::theme::is_liquid_glass();
    let slot = (width - PAD * 2.0) / TABS.len() as f32;
    let at = ui.anim(id("phone-tab-at"), open as f32, 0.34, Curve::Ios);
    let vel = (at - open as f32).abs().clamp(0.0, 1.0);
    let lens_h = NAV_H - PAD * 2.0;
    let mut lit = div()
        .absolute(Some(PAD), None, Some(PAD), Some(PAD + at * slot))
        .w(slot)
        .radius(13.0);
    if lg {
        lit = lit
            .glass(crate::theme::liquid_blur().min(12.0), crate::theme::liquid_sat() * 1.15)
            .bg(Color::WHITE.with_alpha(0.14 + 0.08 * vel).lerp(acc.with_alpha(0.24), 0.45))
            .stroke(1.15, Color::WHITE.with_alpha(0.36 + 0.18 * vel))
            .clip()
            .child(
                div()
                    .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                    .h(lens_h * 0.48)
                    .bg_vertical(Color::WHITE.with_alpha(0.22), Color::TRANSPARENT),
            );
    } else {
        lit = lit.bg(acc.with_alpha(0.20));
    }
    let blur = if lg { crate::theme::liquid_blur().min(16.0) } else { GLASS_BLUR };
    let sat = if lg { crate::theme::liquid_sat() } else { GLASS_SATURATION };
    let bg = if lg { Color::hex(0x10141f).with_alpha(0.56) } else { GLASS_TINT };
    let rim = if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.08) };
    let mut pill = row()
        .w_full()
        .h(NAV_H)
        .p(PAD)
        .radius(18.0)
        .glass(blur, sat)
        .bg(bg)
        .stroke(if lg { 1.15 } else { 0.75 }, rim)
        .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.48))
        .clip()
        .child_if(lg, || {
            div()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .h(22.0)
                .bg_vertical(crate::theme::liquid_sheen(), Color::TRANSPARENT)
        })
        .child(lit);
    for (i, (rest, filled)) in TABS.into_iter().enumerate() {
        let me = id_at("phone-tab", i);
        let press = bounce(ui, me, 1.0, 0.86);
        let on = i == open;
        let glyph = if on { filled } else { rest };
        let col = if on { acc } else { Color::WHITE.with_alpha(0.62) };
        pill = pill.child(row().id(me).w(slot).h_full().center().scale(press).child(icon(glyph, 22.0, col)));
    }
    pill
}
