// Cadenza floating Now-Playing bar with cover art, animated like heart, transport, volume, modes, and wavy progress

use super::settings_prefs::animations_enabled;
use super::{cover_fade, Metrics, PaneTab, Shell};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, SURFACE, TEXT, TEXT_SECONDARY};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, paint, row, sub, text, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover};

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, m: &Metrics) {
    let size_pref = super::settings_prefs::pref_str(&shell.settings, &["customisation", "pillSize"], "standard");
    let (height, button, play, art_sq) = if m.compact || size_pref == "compact" {
        (48.0, 30.0, 32.0, 32.0)
    } else if size_pref == "large" {
        (64.0, 38.0, 40.0, 44.0)
    } else {
        (56.0, 34.0, 36.0, 38.0)
    };
    let song = shell.current.clone();
    let (url, scale, anim) = (song.as_ref().map_or("", |s| s.thumbnail.as_str()), scene.scale(), animations_enabled(&shell.settings));
    let cover = cover_fade::cover(ui, id("pill-cover"), url, anim, |u| shell.images.get(&shell.backend, u, art_sq, art_sq, scale));
    let (title, artist, title_color) = match &song {
        Some(s) => (s.title.clone(), s.artist_names(), TEXT),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string(), TEXT_SECONDARY),
    };
    let (art_w, art_h, art_r) = (art_sq, art_sq, 9.0);
    let art_inner = cover.stack(art_w, art_h, art_r, row().radius(art_r).center().bg(SURFACE).child(icon("music", 16.0, TEXT_SECONDARY)));
    let buffering = shell.buffering();
    let breath = ui.flag(id("pill-buffering"), buffering, 0.3);
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let art = div()
        .size(art_w, art_h)
        .no_shrink()
        .radius(art_r)
        .clip()
        .child(art_inner)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));
    let duration = shell.duration();
    let progress = if duration > 0.0 { (shell.position() / duration) as f32 } else { 0.0 };

    let chip_id = id("pill-chip");
    let chip_glow = hover(ui, chip_id);
    let chip_press = bounce(ui, chip_id, 1.0, 0.97);
    let chip = row()
        .id(chip_id)
        .gap(11.0)
        .pad(4.0, 10.0, 4.0, 4.0)
        .radius(11.0)
        .min_w(0.0)
        .bg(Color::WHITE.with_alpha(0.08 * chip_glow))
        .scale(chip_press)
        .child(art)
        .child(
            col()
                .gap(2.0)
                .min_w(0.0)
                .max_w(m.np_text + 26.0)
                .child(text(title, font(13.0, title_color).lines(1)))
                .child(text(artist, font(11.2, TEXT_SECONDARY).lines(1))),
        );

    let play_id = id("pill-play");
    let play_glow = hover(ui, play_id);
    let play_scale = bounce(ui, play_id, 1.06, 0.90);
    let play_button = row()
        .id(play_id)
        .size(play, play)
        .radius(10.0)
        .center()
        .no_shrink()
        .margin(0.0, 1.0, 0.0, 1.0)
        .bg(Color::WHITE.with_alpha(0.11 * play_glow))
        .scale(play_scale)
        .child(play_glyph(ui, play_id, shell.playing(), (15.0, 17.0), Color::WHITE.with_alpha(0.94 + 0.06 * play_glow)));

    let transport = row()
        .gap(3.0)
        .no_shrink()
        .child(skip_button(ui, id("pill-prev"), true, button))
        .child(play_button)
        .child(skip_button(ui, id("pill-next"), false, button));

    let pane = shell.pane;
    let pane_on = |tab: PaneTab| pane == Some(tab);
    let vol_ctrl = shell
        .steered()
        .is_none_or(|r| r.volume.is_some())
        .then(|| super::volume::pill_control(shell, ui, anim, button));
    let liked = song.as_ref().is_some_and(|s| shell.liked_ids.contains(&s.id));
    let pill_like = song
        .is_some()
        .then(|| super::player::like_heart_button(ui, id("pill-like"), liked, button, 9.0));

    let custom_out = super::play_on::picked_output(shell).is_some();
    let out_open = shell.sheet.is_open() && shell.sheet.anchor_is(id("pill-output"));
    let remote_dev = shell.connect_remote_name();
    let output_btn = if shell.jam.is_active() {
        let me = id("pill-output");
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let acc = crate::theme::accent();
        let bg = if out_open { acc } else { acc.with_alpha(0.16 + 0.08 * h) };
        let fg = if out_open { Color::hex(0x0d0f14) } else { acc };
        let label = format!("JAM · {}", shell.jam.listener_count.max(1));
        row()
            .id(me)
            .h(button)
            .gap(5.0)
            .px(9.0)
            .radius(10.0)
            .align_center()
            .no_shrink()
            .bg(bg)
            .stroke(1.0, acc.with_alpha(0.45))
            .scale(press)
            .child(icon("radio", 12.5, fg))
            .child(text(label, crate::theme::bold(10.8, fg).lines(1)))
    } else if let Some(dev_name) = remote_dev {
        let me = id("pill-output");
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let bg = if out_open { crate::theme::accent() } else { Color::WHITE.with_alpha(0.11 * h) };
        let fg = if out_open { Color::hex(0x0d0f14) } else { crate::theme::accent() };
        let label_fg = if out_open { Color::hex(0x0d0f14) } else { Color::WHITE.with_alpha(0.84 + 0.16 * h) };
        row()
            .id(me)
            .h(button)
            .gap(6.0)
            .px(9.0)
            .radius(10.0)
            .align_center()
            .no_shrink()
            .bg(bg)
            .scale(press)
            .child(icon("phone", 13.5, fg))
            .child(div().max_w(108.0).min_w(0.0).child(text(dev_name, font(11.5, label_fg).lines(1))))
    } else {
        mode_button(ui, id("pill-output"), "swap", button, custom_out, out_open)
    };
    let modes = row()
        .gap(3.0)
        .no_shrink()
        .child_opt(pill_like)
        .child_opt(vol_ctrl)
        .child(output_btn)
        .child(mode_button(ui, id("pill-mini"), "winRestore", button, shell.mini_player, false))
        .child(mode_button(ui, id("pill-shuffle"), "shuffle", button, shell.shuffle, false))
        .child(mode_button(ui, id("pill-repeat"), "repeat", button, shell.repeat, false))
        .child(mode_button(ui, id("pill-queue"), "queue", button, false, pane_on(PaneTab::Queue)))
        .child(mode_button(ui, id("pill-lyrics"), "lyrics", button, false, pane_on(PaneTab::Lyrics)));

    let seek = id("pill-seek");
    let thick = 2.0 + 1.2 * hover(ui, seek);
    let wave = ui.flag(sub(seek, 50), shell.playing() && anim, 0.35);
    let frac = progress.clamp(0.0, 1.0);
    let now = ui.time();
    let rail = paint(move |p: &mut Painter<'_>, r: Rect| {
        let mid_y = r.y + r.h - 2.6;
        let played_w = (r.w * frac).clamp(0.0, r.w);
        let rem_w = (r.w - played_w).max(0.0);
        if rem_w > 0.5 {
            p.scene.fill(
                Rect::new(r.x + played_w, mid_y - thick * 0.5, rem_w, thick),
                thick * 0.5,
                Color::WHITE.with_alpha(0.14),
            );
        }
        if played_w > 0.5 {
            if wave < 0.01 {
                p.scene.fill(
                    Rect::new(r.x, mid_y - thick * 0.5, played_w, thick),
                    thick * 0.5,
                    Color::WHITE.with_alpha(0.92),
                );
            } else {
                let amp = 1.35 * wave;
                let freq = 0.125;
                let phase = now * 3.0;
                let mut x = 0.0_f32;
                while x <= played_w {
                    let edge_l = (x / 14.0).clamp(0.0, 1.0);
                    let edge_r = ((played_w - x) / 12.0).clamp(0.0, 1.0);
                    let y = mid_y + (x * freq - phase).sin() * amp * edge_l.min(edge_r);
                    p.scene.fill(
                        Rect::new(r.x + x - thick * 0.5, y - thick * 0.5, thick, thick),
                        thick * 0.5,
                        Color::WHITE.with_alpha(0.94),
                    );
                    x += 1.75;
                }
            }
        }
    })
    .w_full()
    .h_full();
    let progress = div().id(seek).absolute(None, Some(14.0), Some(0.0), Some(14.0)).h(9.0).child(rail);

    let (gap, pad) = if m.compact { (5.0, (5.0, 9.0, 5.0, 7.0)) } else { (10.0, (6.0, 12.0, 6.0, 8.0)) };
    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let (blur, sat, tint, rim_w, rim_c) = if liquid {
        (crate::theme::liquid_blur(), crate::theme::liquid_sat(), crate::theme::liquid_tint(), 1.25, crate::theme::liquid_rim())
    } else {
        (GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, 0.75, Color::WHITE.with_alpha(0.065))
    };
    let mut pill = row()
        .id(id("pill-body"))
        .h(height)
        .min_w(0.0)
        .gap(gap)
        .pad(pad.0, pad.1, pad.2, pad.3)
        .radius(16.0)
        .glass(blur, sat)
        .bg(tint)
        .stroke(rim_w, rim_c)
        .shadow(14.0, 36.0, Color::BLACK.with_alpha(if liquid { 0.36 } else { 0.50 }))
        .clip();
    if liquid {
        pill = pill.child(
            div()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .h(height * 0.46)
                .bg_vertical(Color::WHITE.with_alpha(0.18), Color::TRANSPARENT),
        );
    } else {
        pill = pill.child(
            div()
                .absolute(Some(0.0), Some(16.0), None, Some(16.0))
                .h(1.0)
                .bg(Color::WHITE.with_alpha(0.14)),
        );
    }
    let pill = pill
        .child(chip)
        .child(transport)
        .child(div().size(1.0, 18.0).no_shrink().margin(0.0, 3.0, 0.0, 3.0).bg(Color::WHITE.with_alpha(0.16)))
        .child(modes)
        .child(progress);

    let bar = row().w_full().justify_end().pad(0.0, 20.0, 0.0, 20.0).child(pill);
    ui.render(scene, text_system, bar, Rect::new(main.x, main.bottom() - height - 20.0, main.w, height));
}

fn mode_button<'a>(ui: &mut Ui, me: Id, name: &'static str, size: f32, on: bool, pane: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.90);
    let lit = if on || pane { 1.0 } else { h };
    let bg = if pane { crate::theme::accent() } else { Color::WHITE.with_alpha(0.11 * h) };
    let fg = if pane { Color::hex(0x0d0f14) } else { Color::WHITE.with_alpha(0.72 + 0.28 * lit) };
    row()
        .id(me)
        .size(size, size)
        .radius(10.0)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(name, 15.0, fg))
        .child_if(on, || div().absolute(None, None, Some(2.5), Some((size - 3.5) * 0.5)).size(3.5, 3.5).radius(1.75).bg(crate::theme::accent()))
}

fn skip_button<'a>(ui: &mut Ui, me: Id, backwards: bool, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.90);
    let pressed = ui.clicked(me);
    let glyph = skip_glyph(ui, me, backwards, pressed, (18.0, 13.0), Color::WHITE.with_alpha(0.72 + 0.28 * lit));
    row().id(me).size(size, size).radius(10.0).center().no_shrink().bg(Color::WHITE.with_alpha(0.11 * lit)).scale(press).child(glyph)
}
