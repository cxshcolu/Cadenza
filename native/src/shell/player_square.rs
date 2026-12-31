// the full player's square look, the cover as a rounded card in the middle of its side with the seek bar and song under it, and nothing dissolving or reflected

use super::cover_fade;
use super::player::{seek_line, time_row, transport_row, video_mode_pill, Stage, LYRICS_FROM};
use super::Shell;
use crate::gfx::{Align, Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, SURFACE, TEXT};
use crate::ui::{col, id, row, sub, text, El, Ui};
use crate::widgets::{bounce, hover};

// the card's rounded corners, its share of the room left of the lyrics, and how much of the window's height it may take
const RADIUS: f32 = 12.0;
const SIDE_FRAC: f32 = 0.56;
const HEIGHT_FRAC: f32 = 0.45;

// from the card down, the gap, the times with the seek bar, Switch to video pill, title and artist, then the transport
const INFO_GAP: f32 = 16.0;
const INFO_H: f32 = 148.0;
const TRANSPORT_H: f32 = 66.0;
const MARGIN: f32 = 36.0;

// a little shade over the whole wash, since nothing darkens the lyrics side the way the edge to edge look's panel does
const SHADE: f32 = 0.12;

// where the card sits for a window, worked out once a frame before anything is drawn
pub(super) struct Card {
    x: f32,
    y: f32,
    side: f32,
    // how far the card rises when the transport shows and would otherwise run off the bottom
    lift_room: f32,
}

impl Card {
    pub fn new(w: f32, h: f32) -> Self {
        let room = w * LYRICS_FROM;
        let side = (room * SIDE_FRAC).min(h * HEIGHT_FRAC).min(h - INFO_GAP - INFO_H - TRANSPORT_H - MARGIN * 2.0).max(96.0);
        // centred comfortably with room below for the seek bar, video pill, title, and transport buttons
        let total_h = side + INFO_GAP + INFO_H + TRANSPORT_H;
        let y = ((h - total_h) * 0.46).max(MARGIN);
        Self { x: (room - side) * 0.5, y, side, lift_room: 0.0 }
    }

    // the pointer over the bottom of the card or the song under it, where the transport wakes up
    pub fn near_info(&self, x: f32, y: f32) -> bool {
        x > self.x - 40.0 && x < self.x + self.side + 40.0 && y > self.y + self.side * 0.7
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, stage: &Stage, card: &Card) {
    let Stage { w, h, url, song, anim, controls_vis, time, .. } = *stage;
    let (s, side) = (scene.scale(), card.side);
    let style = super::settings_prefs::player_style(&shell.settings);
    let is_vinyl = style == "vinyl";
    let is_minimal = style == "minimal";
    let shade = if is_minimal {
        if crate::theme::is_oled() { 0.72 } else { 0.42 }
    } else {
        SHADE
    };
    scene.fill(Rect::new(0.0, 0.0, w, h), 0.0, Color::BLACK.with_alpha(shade));

    // the card rises with the transport and breathes subtly on play/pause (Apple Music physical cover zoom)
    let lift = card.lift_room * controls_vis;
    let play_zoom = ui.flag(id("fp-cover-play-zoom"), shell.playing(), if anim { 0.34 } else { 0.0 });
    let base_scale = if is_minimal { 0.56 } else { 1.0 };
    let scale = base_scale * (0.92 + 0.08 * play_zoom);
    let drawn_side = side * scale;
    let pad = (side - drawn_side) * 0.5;
    let rect = Rect::new(card.x + pad, card.y - lift + pad, drawn_side, drawn_side);
    let still = cover_fade::cover(ui, id("fp-cover"), url, anim, |u| shell.images.get(&shell.backend, u, side, side, s));
    let live = shell.canvas_image;
    let live_fade = ui.flag(sub(id("fp-canvas-fade"), song), live.is_some(), if anim { 0.45 } else { 0.0 });

    if is_vinyl {
        // Continuous 33 1/3 RPM rotation while playing (pauses cleanly in place when paused)
        let dt = ui.dt().clamp(0.0, 0.05);
        let spin_active = shell.playing() && anim;
        let angle = {
            let a = ui.memory::<f32>(id("fp-vinyl-angle"));
            if spin_active {
                *a = (*a + dt * 0.58) % std::f32::consts::TAU;
            }
            *a
        };
        if spin_active {
            ui.keep_moving();
        }

        let r_full = drawn_side * 0.5;
        scene.soft(
            rect.translate(0.0, 14.0 + 6.0 * play_zoom),
            r_full,
            34.0 + 18.0 * play_zoom,
            Color::BLACK.with_alpha(0.48 + 0.20 * play_zoom),
        );
        // Deep charcoal-black 180g vinyl platter (matching Mobile's crisp studio vinyl)
        scene.fill(
            rect,
            r_full,
            crate::gfx::Fill::Linear {
                from: (rect.x, rect.y),
                to: (rect.right(), rect.bottom()),
                start: Color::hex(0x14161d),
                end: Color::hex(0x07080b),
            },
        );
        // Raised outer rim bevel
        scene.stroke(rect, r_full, 1.5, Color::WHITE.with_alpha(0.16));
        scene.stroke(rect.inset(2.0), (r_full - 2.0).max(1.0), 0.8, Color::BLACK.with_alpha(0.60));

        // 24 ultra-fine pressed micro-grooves with realistic track-band contrast (no artificial glare dots)
        for i in 0..24 {
            let frac = 0.96 - (i as f32) * 0.019;
            let gs = drawn_side * frac;
            let gp = (drawn_side - gs) * 0.5;
            let is_track_gap = i == 6 || i == 13 || i == 19;
            let band_alpha = if is_track_gap { 0.072 } else if i % 2 == 0 { 0.030 } else { 0.015 };
            scene.stroke(
                Rect::new(rect.x + gp, rect.y + gp, gs, gs),
                gs * 0.5,
                if is_track_gap { 1.0 } else { 0.65 },
                Color::WHITE.with_alpha(band_alpha),
            );
        }

        // Deadwax inner run-out ring
        let dw_s = drawn_side * 0.50;
        let dw_p = (drawn_side - dw_s) * 0.5;
        scene.fill(Rect::new(rect.x + dw_p, rect.y + dw_p, dw_s, dw_s), dw_s * 0.5, Color::hex(0x0b0c10));
        scene.stroke(Rect::new(rect.x + dw_p, rect.y + dw_p, dw_s, dw_s), dw_s * 0.5, 0.9, Color::WHITE.with_alpha(0.08));

        // Center circular album cover label spinning smoothly on the GPU (clean, no center hole)
        let lbl_s = drawn_side * 0.44;
        let lbl_p = (drawn_side - lbl_s) * 0.5;
        let lbl_rect = Rect::new(rect.x + lbl_p, rect.y + lbl_p, lbl_s, lbl_s);
        if still.gap() > 0.001 && live_fade < 0.999 {
            scene.fill(lbl_rect, lbl_s * 0.5, SURFACE);
        }
        if live_fade < 0.999 {
            still.draw_rotated(scene, lbl_rect, lbl_s * 0.5, 1.0, angle);
        }
        if let Some(cv) = live.filter(|_| live_fade > 0.001) {
            scene.image_rotated(cv, lbl_rect, lbl_s * 0.5, live_fade, angle);
        }
        scene.stroke(lbl_rect, lbl_s * 0.5, 1.4, Color::BLACK.with_alpha(0.55));
    } else {
        scene.soft(
            rect.translate(0.0, 12.0 + 6.0 * play_zoom),
            RADIUS,
            26.0 + 18.0 * play_zoom,
            Color::BLACK.with_alpha(0.28 + 0.14 * play_zoom),
        );
        if still.gap() > 0.001 && live_fade < 0.999 {
            scene.fill(rect, RADIUS, SURFACE);
        }
        if live_fade < 0.999 {
            still.draw(scene, rect, RADIUS, 1.0);
        }
        if let Some(cv) = live.filter(|_| live_fade > 0.001) {
            scene.image(cv, rect, RADIUS, live_fade);
        }
        scene.stroke(rect, RADIUS, 0.75, Color::WHITE.with_alpha(0.08));
    }

    let top = (card.y - lift + side) + INFO_GAP;
    let info = info(shell, ui, side, controls_vis, time);
    ui.render(scene, text_system, info, Rect::new(card.x, top, side, (h - top).max(0.0)));
}

// the times over the seek bar, Switch to video pill above the centered title, and the transport when it's awake
fn info<'a>(shell: &mut Shell, ui: &mut Ui, side: f32, controls_vis: f32, time: f32) -> El<'a> {
    let can_video = shell.current.as_ref().is_some_and(|s| s.source.as_deref() != Some("local"));
    let (title, from) = match &shell.current {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
    };
    let (position, duration) = (shell.fp_seek_scrub.unwrap_or_else(|| shell.position()), shell.duration());
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let info_id = id("fp-song-info");
    let lit = if shell.current.is_some() { hover(ui, info_id) } else { 0.0 };
    let press = if shell.current.is_some() { bounce(ui, info_id, 1.0, 0.985) } else { 1.0 };
    let transport = transport_row(shell, ui).margin(10.0, 0.0, 0.0, 0.0).opacity(controls_vis * controls_vis).offset(0.0, 10.0 * (1.0 - controls_vis));
    let inset = (side * 0.04).clamp(6.0, 18.0);

    let liked = shell.current.as_ref().is_some_and(|s| shell.liked_ids.contains(&s.id));
    let mut stack = col()
        .w_full()
        .child(col().w_full().px(inset).child(time_row(position, duration)).child(seek_line(ui, progress, shell.playing(), time, super::settings_prefs::seekbar_style(&shell.settings)).margin(4.0, 0.0, 0.0, 0.0)));
    if can_video || shell.current.is_some() {
        let mut pills = row().w_full().justify_center().align_center().gap(8.0).margin(10.0, 0.0, 0.0, 0.0);
        if can_video {
            pills = pills.child(video_mode_pill(shell, ui, time));
        }
        if let Some(badge) = super::player::codec_badge(shell, ui) {
            pills = pills.child(badge);
        }
        if shell.current.is_some() {
            pills = pills.child(super::player::like_heart_button(ui, id("fp-like"), liked, 34.0, 10.0));
        }
        stack = stack.child(pills);
    }
    stack
        .child(
            col()
                .id(info_id)
                .w_full()
                .gap(3.0)
                .pad(5.0, 10.0, 5.0, 10.0)
                .margin(6.0, 0.0, 0.0, 0.0)
                .radius(12.0)
                .bg(Color::WHITE.with_alpha(0.09 * lit))
                .scale(press)
                .child(text(title, bold(15.5, TEXT).tracking(-0.02).lines(1).align(Align::Center)).w_full())
                .child(text(from, font(14.0, Color::WHITE.with_alpha(0.68)).lines(1).align(Align::Center)).w_full()),
        )
        .child(transport)
}
