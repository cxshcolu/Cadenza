// Compact always-on-top floating Mini Player & Floating Desktop Lyrics bar

use super::settings_prefs::animations_enabled;
use super::{cover_fade, lyrics, player, Shell, WindowRequest};
use crate::gfx::{Align, Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, SURFACE, TEXT, TEXT_SECONDARY};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, row, text, El, Id, Ui};
use crate::widgets::{bounce, hover};

pub(crate) const MINI_W: f32 = 420.0;
pub(crate) const MINI_H: f32 = 104.0;

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("mini-expand")) || ui.clicked(id("mini-art")) {
        shell.mini_player = false;
        shell.window_request = Some(WindowRequest::MiniPlayer(false));
        return;
    }
    if ui.clicked(id("mini-lyrics-mode")) {
        shell.mini_lyrics_mode = !shell.mini_lyrics_mode;
        return;
    }
    if ui.clicked(id("mini-play")) {
        shell.toggle_play();
    }
    if ui.clicked(id("mini-prev")) {
        shell.previous();
    }
    if ui.clicked(id("mini-next")) {
        shell.next();
    }
    if ui.clicked(id("mini-seek")) {
        if let (Some(r), Some((x, _))) = (ui.rect(id("mini-seek")), ui.input.pointer) {
            let at = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
            shell.seek(at * shell.duration());
        }
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    let song = shell.current.clone();
    let url = song.as_ref().map_or("", |s| s.thumbnail.as_str()).to_string();
    let anim = animations_enabled(&shell.settings);
    let acc = crate::theme::accent();

    // Soft ambient cover wash + Studio Slate veil
    player::wash(shell, ui, scene, w, h, time, &url, anim);
    scene.fill(full, 0.0, Color::hex(0x0b0e16).with_alpha(if shell.mini_lyrics_mode { 0.84 } else { 0.74 }));
    scene.stroke(full, 0.0, 1.0, Color::WHITE.with_alpha(0.10));

    let duration = shell.duration();
    let frac = if duration > 0.0 { (shell.position() / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let seek_id = id("mini-seek");
    let seek_lit = hover(ui, seek_id);
    let bar_h = 3.0 + 1.5 * seek_lit;
    let seek = div()
        .id(seek_id)
        .absolute(None, Some(0.0), Some(0.0), Some(0.0))
        .h(10.0)
        .child(
            div()
                .absolute(None, Some(0.0), Some(0.0), Some(0.0))
                .h(bar_h)
                .bg(Color::WHITE.with_alpha(0.12))
                .child(div().h_full().w_pct(frac).bg(acc)),
        );

    let lyr_id = id("mini-lyrics-mode");
    let lyr_lit = hover(ui, lyr_id);
    let lyr_press = bounce(ui, lyr_id, 1.08, 0.90);
    let lyr_btn = row()
        .id(lyr_id)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .no_shrink()
        .bg(if shell.mini_lyrics_mode { acc.with_alpha(0.18 + 0.10 * lyr_lit) } else { Color::WHITE.with_alpha(0.10 * lyr_lit) })
        .scale(lyr_press)
        .child(icon("lyrics", 13.5, if shell.mini_lyrics_mode { acc } else { Color::WHITE.with_alpha(0.72 + 0.28 * lyr_lit) }));

    let exp_id = id("mini-expand");
    let exp_lit = hover(ui, exp_id);
    let exp_press = bounce(ui, exp_id, 1.08, 0.90);
    let exp_btn = row()
        .id(exp_id)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.10 * exp_lit))
        .scale(exp_press)
        .child(icon("expand", 13.5, Color::WHITE.with_alpha(0.72 + 0.28 * exp_lit)));

    // Floating Desktop Lyrics Mode: large centered live lyric + dimmed upcoming line + sleek corner controls
    if shell.mini_lyrics_mode {
        let now = shell.lyrics_clock();
        let active_line = lyrics::sung_text(&shell.lyrics, now)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| song.as_ref().map(|s| format!("{} — {}", s.title, s.artist_names())).unwrap_or_else(|| "Nothing playing".into()));
        let next_line = lyrics::next_sung_text(&shell.lyrics, now)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let hovering_window = ui.input.pointer.is_some();
        let ctrl_alpha = ui.flag(id("mini-lyr-hover"), hovering_window || !shell.playing(), if anim { 0.22 } else { 0.0 });

        let play_id = id("mini-play");
        let play_lit = hover(ui, play_id);
        let play_btn = row()
            .id(play_id)
            .size(28.0, 28.0)
            .radius(9.0)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.10 * play_lit))
            .child(play_glyph(ui, play_id, shell.playing(), (12.0, 13.0), Color::WHITE.with_alpha(0.85)));

        let mut lyric_stack = col()
            .w_full()
            .h_full()
            .justify_center()
            .align_center()
            .pad(12.0, 22.0, 16.0, 22.0)
            .gap(4.0)
            .child(text(active_line, bold(16.5, TEXT).lines(2).align(Align::Center)).w_full());
        if let Some(next) = next_line {
            lyric_stack = lyric_stack.child(text(next, font(12.0, Color::WHITE.with_alpha(0.50)).lines(1).align(Align::Center)).w_full());
        }

        let top_right = row()
            .absolute(Some(8.0), Some(8.0), None, None)
            .gap(2.0)
            .align_center()
            .opacity(ctrl_alpha)
            .child(play_btn)
            .child(lyr_btn)
            .child(exp_btn);

        let root = div().w_full().h_full().child(lyric_stack).child(top_right).child(seek);
        ui.render(scene, text_system, root, full);
        return;
    }

    let art_sq = 66.0;
    let cover = cover_fade::cover(ui, id("mini-cover"), &url, anim, |u| shell.images.get(&shell.backend, u, art_sq, art_sq, scene.scale()));
    let art_lit = hover(ui, id("mini-art"));
    let art_press = bounce(ui, id("mini-art"), 1.03, 0.94);
    let art = div()
        .id(id("mini-art"))
        .size(art_sq, art_sq)
        .no_shrink()
        .radius(12.0)
        .clip()
        .scale(art_press)
        .child(cover.stack(art_sq, art_sq, 12.0, row().radius(12.0).center().bg(SURFACE).child(icon("music", 20.0, TEXT_SECONDARY))))
        .child_if(art_lit > 0.01, || {
            row()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .bg(Color::BLACK.with_alpha(0.38 * art_lit))
                .child(icon("expand", 16.0, Color::WHITE.with_alpha(art_lit)))
        });

    let (title, artist) = match &song {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => ("Nothing playing".to_string(), "Pick a song in Cadenza".to_string()),
    };

    // Show the live synced lyric line right underneath the title when available, otherwise artist
    let live_lyric = lyrics::sung_text(&shell.lyrics, shell.lyrics_clock())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (sub_text, sub_color) = match live_lyric {
        Some(line) => (line, acc.lerp(Color::WHITE, 0.30)),
        None => (artist, TEXT_SECONDARY),
    };

    let info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text(title, bold(13.5, TEXT).lines(1)))
        .child(text(sub_text, font(11.5, sub_color).lines(1)));

    let play_id = id("mini-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.08, 0.90);
    let play_btn = row()
        .id(play_id)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.10 + 0.12 * play_lit))
        .scale(play_press)
        .child(play_glyph(ui, play_id, shell.playing(), (14.5, 16.0), Color::WHITE));

    let controls = row()
        .gap(2.0)
        .align_center()
        .no_shrink()
        .child(mini_skip(ui, id("mini-prev"), true))
        .child(play_btn)
        .child(mini_skip(ui, id("mini-next"), false))
        .child(div().w(2.0))
        .child(lyr_btn)
        .child(exp_btn);

    let body = row()
        .w_full()
        .h_full()
        .align_center()
        .pad(14.0, 14.0, 18.0, 16.0)
        .gap(12.0)
        .child(art)
        .child(info)
        .child(controls);

    let root = div().w_full().h_full().child(body).child(seek);
    ui.render(scene, text_system, root, full);
}

fn mini_skip<'a>(ui: &mut Ui, me: Id, back: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.08, 0.90);
    row()
        .id(me)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.10 * lit))
        .scale(press)
        .child(skip_glyph(ui, me, back, ui.pressed(me), (13.5, 13.5), Color::WHITE.with_alpha(0.80 + 0.20 * lit)))
}
