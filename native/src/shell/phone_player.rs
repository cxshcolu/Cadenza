// the iphone's full player, the cover and the song over the warped wash, with lyrics or the queue swapping in above the same seek bar and buttons

use super::player::{self, clock, WARP_SHADE};
use super::settings_prefs::{animations_enabled, element_blur_enabled, high_bloom_enabled, liquid_glass_enabled, romanize_enabled, square_player};
use super::{cover_fade, lyrics, lyrics_menu, pane, queue, Shell};
use crate::gfx::{Color, Fill, Rect, Scene, TextSystem};
use crate::theme::{bold, font, SURFACE, TEXT, TEXT_SECONDARY};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, image, paint, row, sub, text, Curve, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover};

// the seek bar with the transport under it, shared by every view, and the row of buttons below that
const CONTROLS_H: f32 = 124.0;
const ROW_H: f32 = 44.0;
const SIDE: f32 = 24.0;

// the song's name and artist under the cover, and the small header the lyrics and queue views use instead
const TITLE_H: f32 = 58.0;
const HEADER_H: f32 = 52.0;

// how far the cover view gets pulled down before letting go puts the player away
const CLOSE_PULL: f32 = 130.0;

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("fpp-lyrics")) {
        let showing = shell.lyrics_open && !shell.queue_open;
        shell.lyrics_open = !showing;
        shell.queue_open = false;
    }
    if ui.clicked(id("fpp-lyric-line")) {
        shell.lyrics_open = true;
        shell.queue_open = false;
    }
    if ui.clicked(id("fpp-like")) {
        like(shell);
    }
    if ui.clicked(id("fpp-header-back")) {
        shell.lyrics_open = false;
        shell.queue_open = false;
    }
}

// how far the player is pulled down right now, so the page under it gets drawn while it shows
pub(super) fn pulled(ui: &mut Ui) -> f32 {
    ui.memory::<(f32, f32)>(id("fpp-pull-state")).0
}

pub(super) fn content(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let anim = animations_enabled(&shell.settings);
    let top = shell.insets.top.max(20.0);
    let row_y = h - (shell.insets.bottom + 14.0).max(32.0) - ROW_H;
    let controls_y = row_y - 20.0 - CONTROLS_H;
    let head_y = top + 44.0;
    let dur = if anim { 0.36 } else { 0.0 };
    let words = ui.flag(id("fpp-words"), shell.lyrics_open && !shell.queue_open, dur);
    let list = ui.flag(id("fpp-list"), shell.queue_open, dur);
    let away = words.max(list);

    // Pull-down to minimize is strictly the top handle bar zone (top + 46px);
    // Swipe-up to Lyrics & Swipe-down back to Cover are strictly in the bottom controls zone (controls_y..h)
    let handle_zone_y = top + 46.0;
    let pull = pull(shell, ui, handle_zone_y, controls_y);
    if pull > 0.0 {
        // the page shows through above the player as it comes down, rounding off like a card
        scene.fill(Rect::new(0.0, 0.0, w, h), 0.0, Color::BLACK.with_alpha(0.5 * (1.0 - pull / h).max(0.0)));
        scene.push_clip(Rect::new(0.0, pull, w, h), (pull * 0.4).min(32.0));
        scene.push_transform(1.0, (0.0, 0.0), (0.0, pull));
    }
    wash(shell, ui, scene, text_system, w, h, time);
    // full-screen hit blocker so touches & swipes inside the player NEVER scroll Home/Library underneath
    ui.render(scene, text_system, div().id(id("fpp-hit-blocker")).w_full().h_full(), Rect::new(0.0, 0.0, w, h));

    if away < 0.999 {
        cover_view(shell, ui, scene, text_system, w, head_y, controls_y, 1.0 - away);
    }
    if away > 0.001 {
        header(shell, ui, scene, text_system, w, head_y, away);
    }
    // draw top_bar AFTER cover_view so the centered handle and 3-dot menu ALWAYS sit above Edge-to-Edge artwork
    top_bar(shell, ui, scene, text_system, w, top);
    let mut area_y = head_y + HEADER_H + 10.0;
    let has_docked_video = words > 0.001 && shell.video_mode && shell.yt_video_image.is_some();
    // when Music Video is active in full Lyrics view, dock a clean 16:9 video player above the scrolling lyrics (same as desktop minimized video + lyrics)
    if has_docked_video {
        if let Some(vid) = shell.yt_video_image {
            let vw = (w - SIDE * 1.4).max(160.0);
            let vh = (vw * 9.0 / 16.0).min((controls_y - area_y) * 0.44).max(110.0);
            let vw = (vh * 16.0 / 9.0).min(vw);
            let vrect = Rect::new((w - vw) * 0.5, area_y, vw, vh);
            scene.push_opacity(words);
            scene.soft(vrect.translate(0.0, 8.0), 14.0, 22.0, Color::BLACK.with_alpha(0.45));
            scene.image(vid, vrect, 14.0, 1.0);
            scene.stroke(vrect, 14.0, 1.0, Color::WHITE.with_alpha(0.14));
            scene.pop_opacity();
            area_y = vrect.bottom() + 8.0;
        }
    }
    let area = Rect::new(0.0, area_y, w, (controls_y - 6.0 - area_y).max(120.0));
    if words > 0.001 {
        lyrics_view(shell, ui, scene, text_system, area, words, has_docked_video);
    }
    if list > 0.001 {
        let rows = queue::view(shell, ui, scene.scale(), 4.0, 24.0);
        let shown = col().w_full().h_full().px(SIDE - 10.0).opacity(list).offset(0.0, 18.0 * (1.0 - list)).child(rows);
        ui.render(scene, text_system, shown, area);
    }
    let controls = controls(shell, ui, time);
    ui.render(scene, text_system, controls, Rect::new(SIDE, controls_y, w - SIDE * 2.0, CONTROLS_H));
    let buttons = bottom_row(shell, ui, 1.0 - away);
    ui.render(scene, text_system, buttons, Rect::new(SIDE - 4.0, row_y, w - SIDE * 2.0 + 8.0, ROW_H));

    if pull > 0.0 {
        scene.pop_transform();
        scene.pop_clip();
    }
}

// pulling down is strictly anchored to the top handle bar zone (handle_zone_y) and smoothly lets you drag back up without closing until lift;
// swiping up to open Lyrics and swiping down to return to Cover are strictly in the bottom controls zone (y >= controls_y)
fn pull(shell: &mut Shell, ui: &mut Ui, handle_zone_y: f32, controls_y: f32) -> f32 {
    let on_cover = shell.full_open && !shell.lyrics_open && !shell.queue_open && !shell.sheet.is_open();
    let on_subview = shell.full_open && (shell.lyrics_open || shell.queue_open) && !shell.sheet.is_open();
    let pointer_y = ui.input.pointer.map(|(_, y)| y);
    let in_handle_bar = shell.full_open && !shell.sheet.is_open() && pointer_y.is_some_and(|y| y <= handle_zone_y);
    let in_controls = shell.full_open && !shell.sheet.is_open() && shell.fp_seek_scrub.is_none() && pointer_y.is_some_and(|y| y >= controls_y);
    let (dy, touching, dt) = (ui.input.raw_scroll_y(), ui.input.touching, ui.dt());

    let (pulled, ate_scroll) = {
        let state: &mut (f32, f32) = ui.memory(id("fpp-pull-state")); // (down_pull, controls_swipe: +up / -down)
        let mut eat = false;
        if touching {
            if state.0 > 0.0 {
                // already dragging from the top handle: allow dragging smoothly both down AND back up until finger lift
                state.0 = (state.0 - dy).max(0.0);
                state.1 = 0.0;
                eat = true;
            } else if in_handle_bar && dy < 0.0 && state.1.abs() < 8.0 {
                state.0 = (-dy).max(0.0);
                state.1 = 0.0;
                eat = true;
            } else if in_controls {
                if on_cover && dy > 0.0 {
                    state.1 = (state.1 + dy).max(0.0);
                    eat = true;
                } else if on_subview && dy < 0.0 {
                    state.1 = (state.1 + dy).min(0.0);
                    eat = true;
                } else if state.1 != 0.0 {
                    // allow reversing mid-swipe in the controls zone without triggering
                    state.1 += dy;
                    eat = true;
                }
            }
        } else {
            // Finger lifted: decide whether to dismiss, switch between Cover & Lyrics, or smoothly spring back
            if state.0 > CLOSE_PULL && shell.full_open {
                shell.full_open = false;
                state.0 = 0.0;
            } else if state.0 > 0.0 {
                state.0 *= (-dt * 16.0).exp();
                if state.0 < 0.5 {
                    state.0 = 0.0;
                }
            }
            if state.1 > 60.0 && on_cover {
                shell.lyrics_open = true;
                shell.queue_open = false;
            } else if state.1 < -60.0 && on_subview {
                shell.lyrics_open = false;
                shell.queue_open = false;
            }
            state.1 = 0.0;
        }
        (state.0, eat)
    };
    if ate_scroll {
        ui.input.scroll_direct = 0.0;
    }
    if pulled > 0.0 {
        ui.keep_moving();
    }
    pulled
}

// Vitro Liquid Glass translucent backdrop letting the live Home page refract softly behind the player,
// or the classic warped cover wash when Liquid Glass is disabled
fn wash(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    let url = shell.current.as_ref().map(|song| song.thumbnail.clone()).unwrap_or_default();
    let anim = animations_enabled(&shell.settings);
    let glass = liquid_glass_enabled(&shell.settings);
    if glass {
        // cap blur radius slightly on mobile so low-end GPUs stay silky 60fps while preserving rich Vitro Liquid Glass depth
        let blur = crate::theme::liquid_blur().min(16.0);
        let sat = crate::theme::liquid_sat();
        let tint = shell
            .images
            .theme(&url)
            .unwrap_or_else(crate::theme::accent)
            .lerp(Color::hex(0x0a0d14), 0.72)
            .with_alpha(0.62);
        let glass_pane = div()
            .w_full()
            .h_full()
            .glass(blur, sat)
            .bg(tint)
            .child(
                div()
                    .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                    .h(120.0)
                    .bg_vertical(crate::theme::liquid_sheen(), Color::TRANSPARENT),
            );
        ui.render(scene, text_system, glass_pane, full);
        let foot = Rect::new(0.0, h * 0.45, w, h * 0.55);
        scene.fill(foot, 0.0, Fill::Linear { from: (0.0, foot.y), to: (0.0, h), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(0.52) });
        return;
    }
    if shell.settings.animated_backgrounds {
        player::wash(shell, ui, scene, w, h, time, &url, anim);
    } else {
        let base = shell
            .images
            .theme(&url)
            .unwrap_or_else(crate::theme::accent)
            .lerp(Color::hex(0x0e1118), 0.80);
        scene.fill(full, 0.0, base);
    }
    scene.fill(full, 0.0, Color::BLACK.with_alpha(WARP_SHADE + 0.08));
    let foot = Rect::new(0.0, h * 0.45, w, h * 0.55);
    scene.fill(foot, 0.0, Fill::Linear { from: (0.0, foot.y), to: (0.0, h), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(0.5) });
}

// the handle dead-center to put the player away, and the song's 3-dot menu on the right (Video & Sound Lab live inside the 3-dot menu)
fn top_bar(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, top: f32) {
    let close = id("fp-close");
    let lit = hover(ui, close);
    let handle = row().id(close).size(96.0, 32.0).center().child(div().size(40.0, 5.0).radius(2.5).bg(Color::WHITE.with_alpha(0.45 + 0.3 * lit)));
    let more = disc(ui, id("fp-more"), "more", shell.sheet.is_open());
    let bar = row().w_full().h_full().align_center().justify_between().px(SIDE - 6.0).child(div().size(36.0, 36.0)).child(handle).child(more);
    ui.render(scene, text_system, bar, Rect::new(0.0, top + 2.0, w, 38.0));
}

// the cover or larger 16:9 music video, live karaoke/romanized lyrics directly below it, then the song's name with the heart beside it
#[allow(clippy::too_many_arguments)]
fn cover_view(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, from_y: f32, controls_y: f32, shown: f32) {
    let anim = animations_enabled(&shell.settings);
    let title_y = controls_y - 8.0 - TITLE_H;
    let caption_h = 84.0;
    let room = (title_y - caption_h - 10.0 - from_y).max(96.0);
    let is_yt_video = shell.yt_video_image.is_some();
    let edge_to_edge = !is_yt_video && !square_player(&shell.settings);
    let url = shell.current.as_ref().map(|song| song.thumbnail.clone()).unwrap_or_default();
    let song_key = shell.current.as_ref().map(|s| s.id.clone()).unwrap_or_default();
    let s = scene.scale();

    let cap_top = if edge_to_edge {
        // Bigger full-bleed Edge-to-Edge artwork: crisp & sharp at the top, smoothly melting out at the BOTTOM into the player
        let edge_h = (title_y + 38.0).max(330.0);
        let edge_rect = Rect::new(0.0, 0.0, w, edge_h);
        let side_req = w.max(edge_h);
        let still = cover_fade::cover(ui, id("fpp-cover"), &url, anim, |u| shell.images.get(&shell.backend, u, side_req, side_req, s));
        let live = shell.canvas_image;
        let live_fade = ui.flag(sub(id("fpp-canvas-fade"), id(&song_key)), live.is_some(), if anim { 0.45 } else { 0.0 });
        // Center-crop UVs for 1:1 album cover into (w x edge_h) so it never stretches
        let aspect = w / edge_h.max(1.0);
        let uv = if aspect >= 1.0 {
            let h_frac = (1.0 / aspect).clamp(0.1, 1.0);
            [0.0, 0.5 - 0.5 * h_frac, 1.0, 0.5 + 0.5 * h_frac]
        } else {
            let w_frac = aspect.clamp(0.1, 1.0);
            [0.5 - 0.5 * w_frac, 0.0, 0.5 + 0.5 * w_frac, 1.0]
        };
        // image_uv_ramped: (transparent_pt, opaque_pt) -> bottom (edge_h) is 0% alpha, upper 54% is 100% razor-sharp!
        let alpha_ramp = [None, Some(((0.0, edge_h), (0.0, edge_h * 0.54)))];
        scene.push_opacity(shown);
        if still.gap() > 0.001 && live.is_none() {
            scene.fill(edge_rect, 0.0, SURFACE.with_alpha(0.35));
        }
        if live_fade < 0.999 {
            for (id, a) in [still.under, still.over].into_iter().flatten() {
                if a > 0.001 {
                    scene.image_uv_ramped(id, edge_rect, uv, a, alpha_ramp);
                }
            }
        }
        if let Some(cv) = live.filter(|_| live_fade > 0.001) {
            scene.image_uv_ramped(cv, edge_rect, uv, live_fade, alpha_ramp);
        }
        // light top scrim only under status bar icons so artwork stays vivid & unblurred
        scene.fill(
            Rect::new(0.0, 0.0, w, from_y + 10.0),
            0.0,
            Fill::Linear { from: (0.0, 0.0), to: (0.0, from_y + 10.0), start: Color::BLACK.with_alpha(0.42), end: Color::TRANSPARENT },
        );
        scene.pop_opacity();
        (title_y - caption_h - 6.0).max(from_y + 120.0)
    } else {
        let (base_w, base_h) = if is_yt_video {
            // larger 16:9 widescreen framing for Music Video — zero black letterbox bars
            let vw = (w - 16.0).max(180.0);
            let vh = (vw * 9.0 / 16.0).min(room);
            let vw = (vh * 16.0 / 9.0).min(vw);
            (vw, vh)
        } else {
            // generous bigger square cover on Studio Square
            let side = (w - 32.0).min(room);
            (side, side)
        };
        let (x, y) = ((w - base_w) * 0.5, from_y + (room - base_h) * if is_yt_video { 0.34 } else { 0.45 });
        let rest = if shell.playing() || shell.current.is_none() || is_yt_video { 1.0 } else { 0.90 };
        let settle = ui.anim(id("fpp-cover-size"), rest, if anim { 0.45 } else { 0.0 }, Curve::Ios);
        let k = settle * (0.94 + 0.06 * shown);
        let rect = Rect::new(x + base_w * (1.0 - k) * 0.5, y + base_h * (1.0 - k) * 0.5, base_w * k, base_h * k);

        let still = cover_fade::cover(ui, id("fpp-cover"), &url, anim, |u| shell.images.get(&shell.backend, u, base_w, base_h, s));
        let live = shell.yt_video_image.or(shell.canvas_image);
        let live_fade = ui.flag(sub(id("fpp-canvas-fade"), id(&song_key)), live.is_some(), if anim { 0.45 } else { 0.0 });
        scene.push_opacity(shown);
        scene.soft(rect.translate(0.0, 14.0), 16.0, 32.0, Color::BLACK.with_alpha(0.5));
        if still.gap() > 0.001 && live.is_none() {
            scene.fill(rect, 16.0, SURFACE);
        }
        if live_fade < 0.999 {
            still.draw(scene, rect, 16.0, 1.0);
        }
        if let Some(cv) = live.filter(|_| live_fade > 0.001) {
            scene.image(cv, rect, 16.0, live_fade);
        }
        scene.pop_opacity();
        (rect.bottom() + 10.0).min(title_y - caption_h)
    };

    // buttery-smooth inline karaoke lyric ticker:
    // outgoing line glides upward and fades out cleanly while the upcoming line promotes smoothly into the active line
    let cap_rect = Rect::new(SIDE, cap_top, w - SIDE * 2.0, (title_y - cap_top - 10.0).max(58.0));
    let now_clock = shell.lyrics_clock();
    // match video_caption's +0.08s lookahead so the transition triggers on the exact same frame (zero double-flash!)
    let cur_idx = lyrics::sung_line(&shell.lyrics, now_clock + 0.08);
    let cur_text = lyrics::sung_text(&shell.lyrics, now_clock + 0.08).unwrap_or("").to_string();
    let cur_align = lyrics::caption_align(&shell.lyrics, now_clock + 0.08, 0);
    let next_align = lyrics::caption_align(&shell.lyrics, now_clock + 0.08, 1);
    let now_t = ui.time();

    struct InlineLyricMem {
        song_id: String,
        cur_idx: Option<usize>,
        cur_text: String,
        cur_align: crate::gfx::Align,
        prev_text: Option<(String, crate::gfx::Align)>,
        changed_at: f32,
    }
    impl Default for InlineLyricMem {
        fn default() -> Self {
            Self {
                song_id: String::new(),
                cur_idx: None,
                cur_text: String::new(),
                cur_align: crate::gfx::Align::Center,
                prev_text: None,
                changed_at: -10.0,
            }
        }
    }

    let (slide_t, out_text, out_p) = {
        let mem: &mut InlineLyricMem = ui.memory(id("fpp-inline-slide-v3"));
        if mem.song_id != song_key {
            mem.song_id = song_key.clone();
            mem.cur_idx = cur_idx;
            mem.cur_text = cur_text.clone();
            mem.cur_align = cur_align;
            mem.prev_text = None;
            mem.changed_at = now_t - 10.0;
        } else if mem.cur_idx != cur_idx {
            if !mem.cur_text.is_empty() && mem.cur_text != cur_text {
                mem.prev_text = Some((mem.cur_text.clone(), mem.cur_align));
            }
            mem.cur_idx = cur_idx;
            mem.cur_text = cur_text.clone();
            mem.cur_align = cur_align;
            mem.changed_at = now_t;
        }
        let raw_p = if anim { ((now_t - mem.changed_at) / 0.38).clamp(0.0, 1.0) } else { 1.0 };
        let prev = if raw_p < 0.999 { mem.prev_text.clone() } else { None };
        if raw_p < 0.999 {
            ui.keep_moving();
        }
        (Curve::Ios.at(raw_p), prev, raw_p)
    };

    let next_line = lyrics::next_sung_text(&shell.lyrics, now_clock + 0.08).map(str::to_string);
    let cap_id = id("fpp-lyric-line");
    let cap_press = bounce(ui, cap_id, 1.0, 0.97);
    if let Some(cap_el) = lyrics::video_caption(
        ui,
        &shell.lyrics,
        now_clock,
        18.5,
        Color::WHITE,
        true,
        romanize_enabled(&shell.settings),
        anim,
        shell.lyrics_bloom.clone(),
        high_bloom_enabled(&shell.settings),
    ) {
        // outgoing line smoothly fades out and glides up on its own vocal side (left/right/center)
        let outgoing_el = out_text.map(|(prev, p_align)| {
            let fade_out = (1.0 - Curve::Ease.at((out_p / 0.72).clamp(0.0, 1.0))).max(0.0);
            let exit_y = -22.0 * slide_t;
            let exit_scale = 1.0 - 0.05 * slide_t;
            div()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .w_full()
                .opacity(shown * fade_out * 0.85)
                .scale(exit_scale)
                .offset(0.0, exit_y)
                .child(text(prev, bold(18.0, Color::WHITE).align(p_align).lines(1)).w_full())
        });
        // new upcoming line gently fades in on its own vocal side after a brief stagger
        let next_t = Curve::Ios.at(((out_p - 0.16) / 0.84).clamp(0.0, 1.0));
        let upcoming = next_line.map(|nxt| {
            text(nxt, font(13.5, Color::WHITE.with_alpha(0.42)).align(next_align).lines(1))
                .w_full()
                .opacity(next_t)
                .offset(0.0, 8.0 * (1.0 - next_t))
        });
        // active line promotes smoothly from the upcoming line's brightness (0.42 -> 1.0) and position (+20px -> 0px)
        let active_wrap = div()
            .w_full()
            .opacity(0.42 + 0.58 * slide_t)
            .offset(0.0, 20.0 * (1.0 - slide_t))
            .child(cap_el);
        let cap_box = col()
            .id(cap_id)
            .w_full()
            .h_full()
            .gap(5.0)
            .justify_center()
            .align_center()
            .clip()
            .scale(cap_press)
            .opacity(shown)
            .child_opt(outgoing_el)
            .child(active_wrap)
            .child_opt(upcoming);
        ui.render(scene, text_system, cap_box, cap_rect);
    } else {
        // during an instrumental intro or long mid-song pause, softly preview the NEXT upcoming line on its own vocal side
        // (never re-showing the already-finished line centered)
        let (upcoming_text, upcoming_align) = if cur_idx.is_some() {
            (next_line.clone(), next_align)
        } else {
            let first = if let super::LyricsState::Found(ref f) = shell.lyrics {
                f.lines.iter().find(|l| !l.text.trim().is_empty()).map(|l| l.text.clone())
            } else {
                None
            };
            (first, lyrics::caption_align(&shell.lyrics, 0.0, 0))
        };
        if let Some(up_txt) = upcoming_text {
            let pause_box = col()
                .id(cap_id)
                .w_full()
                .h_full()
                .justify_center()
                .scale(cap_press)
                .opacity(shown * 0.45)
                .child(text(up_txt, font(14.5, Color::WHITE.with_alpha(0.75)).align(upcoming_align).lines(2)).w_full());
            ui.render(scene, text_system, pause_box, cap_rect);
        }
    }

    let (title, artist) = match &shell.current {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => ("Nothing playing".to_string(), "Pick a song".to_string()),
    };
    let now_time = ui.time();
    let title_marquee = marquee_text(title, bold(22.0, TEXT).tracking(-0.03), 28.0, now_time, anim);
    let artist_marquee = marquee_text(artist, font(16.0, Color::WHITE.with_alpha(0.65)), 22.0, now_time, anim);
    // the heart likes the song here, and steering a phone leaves liking to that phone
    let heart = (shell.current.is_some() && shell.steer.is_none()).then(|| {
        let me = id("fpp-like");
        let lit = hover(ui, me);
        let liked = shell.current_liked();
        let fill = ui.anim(id("fpp-like-fill"), if liked { 1.0 } else { 0.0 }, 0.24, Curve::Ios);
        let pop = 1.0 + 0.24 * (fill * std::f32::consts::PI).sin();
        let press = bounce(ui, me, 1.0, 0.86) * pop;
        let glyph = if liked { "heartFilled" } else { "heart" };
        let col = Color::WHITE.lerp(crate::theme::accent(), fill);
        row().id(me).size(40.0, 40.0).radius(12.0).center().no_shrink().bg(Color::WHITE.with_alpha(0.11 + 0.08 * lit)).stroke(1.0, Color::WHITE.with_alpha(0.10)).scale(press).child(icon(glyph, 18.5, col))
    });
    let block = row()
        .w_full()
        .h_full()
        .gap(12.0)
        .align_center()
        .opacity(shown)
        .offset(0.0, 10.0 * (1.0 - shown))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(title_marquee)
                .child(artist_marquee),
        )
        .child_opt(heart);
    ui.render(scene, text_system, block, Rect::new(SIDE, title_y, w - SIDE * 2.0, TITLE_H));
}

// the small cover and the song's name the lyrics and queue sit under, with the lyrics source to pick from
#[allow(clippy::too_many_arguments)]
fn header(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, y: f32, shown: f32) {
    let Some(song) = shell.current.clone() else { return };
    let cover = shell.covers(scene.scale()).get(&song.thumbnail, HEADER_H, HEADER_H);
    let art = match cover {
        Some(c) => image(c).size(HEADER_H, HEADER_H).radius(10.0),
        None => div().size(HEADER_H, HEADER_H).no_shrink().radius(10.0).bg(SURFACE),
    };
    let back_id = id("fpp-header-back");
    let back_lit = hover(ui, back_id);
    let back_press = bounce(ui, back_id, 1.0, 0.97);
    let source = (shell.lyrics_open && !shell.queue_open).then(|| lyrics_menu::chip(ui, id("fp-lyrics-src"), pane::source_name(shell)));
    let head = row()
        .w_full()
        .h_full()
        .gap(10.0)
        .align_center()
        .opacity(shown)
        .offset(0.0, -10.0 * (1.0 - shown))
        .child(
            row()
                .id(back_id)
                .grow(1.0)
                .min_w(0.0)
                .gap(12.0)
                .align_center()
                .p(4.0)
                .margin(-4.0, 0.0, -4.0, -4.0)
                .radius(12.0)
                .bg(Color::WHITE.with_alpha(0.08 * back_lit))
                .scale(back_press)
                .child(art)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(song.title.clone(), bold(16.0, TEXT).lines(1)))
                        .child(text(song.artist_names(), font(13.5, TEXT_SECONDARY).lines(1))),
                ),
        )
        .child_opt(source);
    ui.render(scene, text_system, head, Rect::new(SIDE, y, w - SIDE * 2.0, HEADER_H));
}

// the same airy lyrics as the desktop's player, sized for a phone held upright
fn lyrics_view(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, area: Rect, shown: f32, has_docked_video: bool) {
    let scale_pref = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let size = (30.0 * scale_pref).clamp(22.0, 40.0);
    let look = lyrics::LyricsLook {
        view: id("fp-lyrics"),
        size,
        gap: size * 0.72,
        pad: (if has_docked_video { 10.0 } else { area.h * 0.16 }, size * 1.1, area.h * 0.45, SIDE),
        follow_at: if has_docked_video { 0.14 } else { 0.28 },
        blur_step: size * 0.09,
        blur_enabled: shell.settings.lyrics_blur && element_blur_enabled(&shell.settings),
        high_bloom: high_bloom_enabled(&shell.settings),
        romanize: romanize_enabled(&shell.settings),
        animations: animations_enabled(&shell.settings),
        bloom_shader: shell.lyrics_bloom.clone(),
        edge_fade: false,
    };
    if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
        shell.seek_to_lyric(t);
    }
    let now = shell.lyrics_clock();
    let sung = lyrics::sung_line(&shell.lyrics, now);
    lyrics::follow(ui, &look, &shell.lyrics, sung);
    let words = col().w_full().h_full().opacity(shown).offset(0.0, 18.0 * (1.0 - shown)).child(lyrics::view(ui, &shell.lyrics, sung, &look, now));
    ui.render(scene, text_system, words, area);
}

// the wavy snake seek bar with the times under it, then shuffle, back, play, skip and repeat
fn controls<'a>(shell: &mut Shell, ui: &mut Ui, time: f32) -> El<'a> {
    let (position, duration) = (shell.fp_seek_scrub.unwrap_or_else(|| shell.position()), shell.duration());
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let line = player::seek_line(ui, progress, shell.playing(), time, super::settings_prefs::seekbar_style(&shell.settings));
    let times = row()
        .justify_between()
        .margin(4.0, 0.0, 0.0, 0.0)
        .child(text(clock(position), font(12.5, Color::WHITE.with_alpha(0.65))))
        .child(text(clock(duration), font(12.5, Color::WHITE.with_alpha(0.65))));

    let (prev_id, next_id, play_id) = (id("fp-prev"), id("fp-next"), id("fp-play"));
    let (went_back, went_on) = (ui.clicked(prev_id), ui.clicked(next_id));
    let prev_glyph = skip_glyph(ui, prev_id, true, went_back, (28.0, 20.0), Color::WHITE);
    let next_glyph = skip_glyph(ui, next_id, false, went_on, (28.0, 20.0), Color::WHITE);
    let play_glyph = play_glyph(ui, play_id, shell.playing(), (24.0, 28.0), Color::WHITE);
    let transport = row()
        .w_full()
        .justify_between()
        .align_center()
        .margin(10.0, 0.0, 0.0, 0.0)
        .child(sq_mode_btn(ui, id("fp-shuffle"), "shuffle", shell.shuffle))
        .child(sq_btn(ui, prev_id, prev_glyph, 52.0, 48.0, 14.0, false))
        .child(sq_btn(ui, play_id, play_glyph, 66.0, 58.0, 16.0, true))
        .child(sq_btn(ui, next_id, next_glyph, 52.0, 48.0, 14.0, false))
        .child(sq_mode_btn(ui, id("fp-repeat"), "repeat", shell.repeat));
    col().w_full().h_full().child(line).child(times).child(transport)
}

// squared-smooth transport button matching desktop Cadenza's design language
fn sq_btn<'a>(ui: &mut Ui, me: Id, glyph: El<'a>, w: f32, h: f32, rad: f32, primary: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.03, 0.90);
    row()
        .id(me)
        .size(w, h)
        .radius(rad)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(if primary { 0.14 + 0.08 * lit } else { 0.06 + 0.09 * lit }))
        .stroke(1.0, Color::WHITE.with_alpha(if primary { 0.16 } else { 0.06 }))
        .scale(press)
        .child(glyph)
}

fn sq_mode_btn<'a>(ui: &mut Ui, me: Id, name: &'static str, on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.04, 0.90);
    let acc = crate::theme::accent();
    let fg = if on { acc } else { Color::WHITE.with_alpha(0.60 + 0.35 * lit) };
    row()
        .id(me)
        .size(40.0, 40.0)
        .radius(12.0)
        .center()
        .no_shrink()
        .bg(if on { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.08 * lit) })
        .stroke(1.0, if on { acc.with_alpha(0.42) } else { Color::TRANSPARENT })
        .scale(press)
        .child(icon(name, 17.0, fg))
}

// clean bottom controls row: Next Up / Queue button on the left (replaces the 3-line queue icon) + standalone Lyrics toggle on the right
fn bottom_row<'a>(shell: &mut Shell, ui: &mut Ui, _peek: f32) -> El<'a> {
    let sleep = shell.sleep_timer.badge().map(|badge| {
        row().h(40.0).px(12.0).gap(6.0).radius(12.0).align_center().no_shrink().bg(Color::WHITE.with_alpha(0.12)).stroke(1.0, Color::WHITE.with_alpha(0.10)).child(icon("clock", 13.0, Color::WHITE)).child(text(badge, bold(12.5, Color::WHITE)))
    });
    let words_on = shell.lyrics_open && !shell.queue_open;
    let q_id = id("fp-queue");
    let q_lit = hover(ui, q_id);
    let q_press = bounce(ui, q_id, 1.0, 0.96);
    let acc = crate::theme::accent();
    let q_on = shell.queue_open;
    let next_label = match shell.queue.get(shell.index + 1) {
        Some(nxt) => format!("{} · {}", nxt.title, nxt.artist_names()),
        None => "Up next queue".to_string(),
    };
    let queue_btn = row()
        .id(q_id)
        .grow(1.0)
        .min_w(0.0)
        .h(42.0)
        .px(13.0)
        .gap(7.0)
        .radius(13.0)
        .align_center()
        .bg(if q_on { acc.with_alpha(0.22) } else { Color::WHITE.with_alpha(0.09 + 0.06 * q_lit) })
        .stroke(1.0, if q_on { acc.with_alpha(0.55) } else { Color::WHITE.with_alpha(0.10) })
        .scale(q_press)
        .child(text("Next:", bold(12.0, acc)).no_shrink())
        .child(text(next_label, font(12.5, if q_on { TEXT } else { Color::WHITE.with_alpha(0.86) }).lines(1)).min_w(0.0));

    let lyrics_btn = segment(ui, id("fpp-lyrics"), "lyrics", words_on);
    row()
        .w_full()
        .h_full()
        .gap(10.0)
        .align_center()
        .child_opt(sleep)
        .child(queue_btn)
        .child(lyrics_btn)
}

fn segment<'a>(ui: &mut Ui, me: Id, glyph: &'static str, on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.9);
    let acc = crate::theme::accent();
    row()
        .id(me)
        .size(46.0, 42.0)
        .radius(13.0)
        .center()
        .no_shrink()
        .bg(if on { acc } else { Color::WHITE.with_alpha(0.10 + 0.08 * lit) })
        .stroke(1.0, if on { acc.with_alpha(0.60) } else { Color::WHITE.with_alpha(0.10) })
        .scale(press)
        .child(icon(glyph, 17.0, if on { crate::theme::BG } else { Color::WHITE }))
}

fn disc<'a>(ui: &mut Ui, me: Id, glyph: &'static str, on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.9);
    row()
        .id(me)
        .size(36.0, 36.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(if on { Color::WHITE.with_alpha(0.9) } else { Color::WHITE.with_alpha(0.13 + 0.08 * lit) })
        .stroke(1.0, Color::WHITE.with_alpha(0.10))
        .scale(press)
        .child(icon(glyph, 16.0, if on { Color::BLACK } else { Color::WHITE }))
}

// smooth marquee scrolling text for long song titles & artist names (pauses at start, glides smoothly in a loop when overflowing)
fn marquee_text<'a>(label: String, style: crate::gfx::TextStyle, height: f32, time: f32, animate: bool) -> El<'a> {
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let mut flat = style.clone();
        flat.max_width = None;
        flat.max_lines = Some(1);
        let (tw, _) = p.text.measure(&label, &flat);
        if tw <= r.w + 1.0 || !animate {
            let mut clamped = style.clone();
            clamped.max_width = Some(r.w + 0.01);
            clamped.max_lines = Some(1);
            p.scene.text(p.text, &label, r.x, r.y, &clamped);
            return;
        }
        let gap = 48.0_f32;
        let loop_dist = tw + gap;
        let speed = 34.0_f32;
        let pause = 2.0_f32;
        let cycle = pause + loop_dist / speed;
        let phase = time % cycle;
        let shift = if phase < pause { 0.0 } else { (phase - pause) * speed };
        p.scene.push_clip(r, 0.0);
        p.scene.text(p.text, &label, r.x - shift, r.y, &flat);
        if shift > 0.0 {
            p.scene.text(p.text, &label, r.x - shift + loop_dist, r.y, &flat);
        }
        p.scene.pop_clip();
    })
    .w_full()
    .h(height)
}

// the heart flips at once and the library's next snapshot settles it
fn like(shell: &mut Shell) {
    let Some(song) = shell.current.clone().filter(|_| shell.steer.is_none()) else { return };
    if !shell.liked_ids.remove(&song.id) {
        shell.liked_ids.insert(song.id.clone());
    }
    shell.backend.toggle_like(song);
}
