// the full player, the cover (or a live animated one) either melting edge to edge into the warped wash or sitting as a square card, roomy lyrics with romanisation, shuffle and repeat, and controls that hide themselves

use super::cover_fade;
use super::player_square::{self, Card};
use super::settings_prefs::{
    animations_enabled, caption_prefs, element_blur_enabled, high_bloom_enabled, romanize_enabled, set_pref, square_player,
    CAPTION_COLORS, CAPTION_SIZES,
};
use super::{lyrics, queue, volume, Shell, VideoPopover};
use crate::gfx::{Backdrop, Color, Edge, Fill, ImageId, Layer, Mask, Rect, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, id_at, paint, row, sub, text, Curve, El, Id, Painter, Ui};
use crate::video::VideoEdgeColors;
use crate::widgets::{bounce, hover, slider};
use std::f32::consts::PI;

// edge colors drift calmly over this duration and ignore tiny frame to frame changes like the phone's video mode
const VIDEO_AMBIENT_FADE_SECS: f32 = 1.4;
const VIDEO_AMBIENT_MIN_CHANGE: f32 = 0.04;
const VIDEO_AMBIENT_DEFAULT: Color = Color::hex(0x141416);

// eased edge colors sampled from the playing youtube video so the player backdrop adapts calmly without moving
pub(super) struct VideoAmbient {
    last_raw: Option<VideoEdgeColors>,
    from_left: Color,
    from_right: Color,
    from_bottom: Color,
    to_left: Color,
    to_right: Color,
    to_bottom: Color,
    start: f32,
}

impl Default for VideoAmbient {
    fn default() -> Self {
        Self {
            last_raw: None,
            from_left: VIDEO_AMBIENT_DEFAULT,
            from_right: VIDEO_AMBIENT_DEFAULT,
            from_bottom: VIDEO_AMBIENT_DEFAULT,
            to_left: VIDEO_AMBIENT_DEFAULT,
            to_right: VIDEO_AMBIENT_DEFAULT,
            to_bottom: VIDEO_AMBIENT_DEFAULT,
            start: 0.0,
        }
    }
}

impl VideoAmbient {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn follow(&mut self, next: VideoEdgeColors, time: f32) {
        if let Some(prev) = self.last_raw {
            if rgb_dist(prev.left, next.left) < VIDEO_AMBIENT_MIN_CHANGE
                && rgb_dist(prev.right, next.right) < VIDEO_AMBIENT_MIN_CHANGE
                && rgb_dist(prev.bottom, next.bottom) < VIDEO_AMBIENT_MIN_CHANGE
            {
                return;
            }
        }
        let (cur_l, cur_r, cur_b) = self.colors(time);
        self.last_raw = Some(next);
        self.from_left = cur_l;
        self.from_right = cur_r;
        self.from_bottom = cur_b;
        self.to_left = tone_edge(next.left, 0.22, 0.86);
        self.to_right = tone_edge(next.right, 0.19, 0.80);
        self.to_bottom = tone_edge(next.bottom, 0.17, 0.82);
        self.start = time;
    }

    pub(super) fn is_fading(&self, time: f32) -> bool {
        self.last_raw.is_some() && VIDEO_AMBIENT_FADE_SECS > 0.0 && (time - self.start) < VIDEO_AMBIENT_FADE_SECS
    }

    pub(super) fn colors(&self, time: f32) -> (Color, Color, Color) {
        let t = if VIDEO_AMBIENT_FADE_SECS <= 0.0 {
            1.0
        } else {
            Curve::FastOutSlowIn.at(((time - self.start) / VIDEO_AMBIENT_FADE_SECS).clamp(0.0, 1.0))
        };
        (
            self.from_left.lerp(self.to_left, t),
            self.from_right.lerp(self.to_right, t),
            self.from_bottom.lerp(self.to_bottom, t),
        )
    }
}

fn rgb_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs())
}

// keeps the video edge hue while holding lightness calm so white lyrics and controls always read cleanly
fn tone_edge(rgb: [f32; 3], max_lightness: f32, sat_scale: f32) -> Color {
    let (r, g, b) = (rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    let s = if d < 1e-5 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let h = if d < 1e-5 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    let s = (s * sat_scale).clamp(0.0, 0.72);
    let l = l.clamp(0.06, max_lightness);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    Color::rgba(r1 + m, g1 + m, b1 + m, 1.0)
}

pub(super) const OPEN_SECS: f32 = 0.62;
pub(super) const CLOSE_SECS: f32 = 0.48;

// the cover takes this much of the width, its last stretch fading and blurring into the wash
const COVER_FRAC: f32 = 0.475;
const DISSOLVE: f32 = 280.0;

// the phone's backdrop, the soft cover warped over the screen at 1.6x so its edges never show, under a 22% shade
pub(super) const WARP_ZOOM: f32 = 1.6;
pub(super) const WARP_SHADE: f32 = 0.22;

// an animated cover's blurred copy, flipped across the cover's right edge and gone by 85% of the way across (HorizontalCoverReflection)
const MIRROR_STRENGTH: f32 = 0.9;
const MIRROR_FADE_END: f32 = 0.85;

// the lyrics column starts here, with generous right padding inside so 1.06x active scale and blur never clip a glyph
pub(super) const LYRICS_FROM: f32 = 0.545;

// the phone's landscape shades (FlagshipLandscape.kt), 22% more black from the dissolve on and up to 26% more again when the cover is white
const PANEL_SHADE: f32 = 0.22;
const GLARE_SHADE: f32 = 0.26;
const TITLE_GLARE: f32 = 0.30;

// seconds after leaving the player controls area while playing before the buttons tuck away and the seek bar settles down
const CONTROLS_IDLE_SECS: f32 = 1.6;

// the bottom right stack's room, tall enough for the sleep badge, the open volume pill and the three buttons under it
const CORNER_HEIGHT: f32 = 360.0;

// tells the event loop when the player controls should wake up to auto-hide
pub(super) fn controls_hide_in(shell: &Shell, time: f32) -> Option<f32> {
    if !shell.playing()
        || shell.queue_open
        || shell.sheet.is_open()
        || shell.lyrics_menu.is_some()
        || shell.speed_menu.is_some()
        || shell.settings_ui.open
        || shell.full_progress.is_some()
        || shell.fp_controls_at <= 0.0
    {
        return None;
    }
    let left = CONTROLS_IDLE_SECS - (time - shell.fp_controls_at);
    (left > 0.0).then_some(left)
}

// what both cover looks read from the top of the frame
#[derive(Clone, Copy)]
pub(super) struct Stage<'a> {
    pub w: f32,
    pub h: f32,
    pub url: &'a str,
    pub song: Id,
    pub anim: bool,
    pub yt_active: bool,
    pub yt_fade: f32,
    pub edge_left: Color,
    pub edge_bottom: Color,
    pub controls_vis: f32,
    pub time: f32,
}

// Smooth pill-to-full-player morph: grows from the Now Playing pill's exact rectangle to full window
// with natural corner un-rounding, frosted glass rim, subtle backdrop dim, and crisp content settle.
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, open: f32, from: Rect, time: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    let moving = open < 0.999;
    if moving {
        scene.fill(full, 0.0, Color::BLACK.with_alpha(0.72 * open));
        let lerp = |a: f32, b: f32| a + (b - a) * open;
        let rect = Rect::new(
            lerp(from.x, 0.0),
            lerp(from.y, 0.0),
            lerp(from.w, w),
            lerp(from.h, h),
        );
        let start_r = (from.h * 0.42).min(24.0);
        let radius = start_r * (1.0 - open).powf(1.25);
        // Subtle elevated backing + frosted glass rim while morphing from the pill
        scene.fill(rect, radius, crate::theme::BG.with_alpha(0.92 * open.min(1.0)));
        let scale = 0.93 + 0.07 * open;
        let offset = (
            rect.x + (rect.w - w * scale) * 0.5,
            rect.y + (rect.h - h * scale) * 0.5,
        );
        scene.push_clip(rect, radius);
        scene.push_transform(scale, (0.0, 0.0), offset);
        scene.push_opacity(((open - 0.06) / 0.40).clamp(0.0, 1.0));
    }
    if shell.phone {
        super::phone_player::content(shell, ui, scene, text_system, w, h, time);
    } else {
        content(shell, ui, scene, text_system, w, h, time);
    }
    if moving {
        scene.pop_opacity();
        scene.pop_transform();
        scene.pop_clip();
        let lerp = |a: f32, b: f32| a + (b - a) * open;
        let rect = Rect::new(
            lerp(from.x, 0.0),
            lerp(from.y, 0.0),
            lerp(from.w, w),
            lerp(from.h, h),
        );
        let start_r = (from.h * 0.42).min(24.0);
        let radius = start_r * (1.0 - open).powf(1.25);
        scene.stroke(rect, radius, 1.0, Color::WHITE.with_alpha(0.18 * (1.0 - open)));
    }
}

fn content(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let s = scene.scale();
    let full = Rect::new(0.0, 0.0, w, h);
    let url = shell.current.as_ref().map(|song| song.thumbnail.clone()).unwrap_or_default();
    let anim = animations_enabled(&shell.settings);

    // auto-hide transport buttons until hovered (or pointer moved in video mode, paused, or menu open)
    let cw = w * COVER_FRAC;
    let square = square_player(&shell.settings);
    let card = Card::new(w, h);
    // wait ~0.75s after first decoded frame so the video buffers and starts playing smoothly in the background before fading in
    let yt_ready = shell.yt_video_image.is_some() && shell.video_ready_at.is_some_and(|t| time - t >= 0.75);
    let song = id(shell.current.as_ref().map(|s| s.id.as_str()).unwrap_or(""));
    let yt_fade = ui.flag(sub(id("fp-yt-bg-fade"), song), yt_ready, if anim { 0.65 } else { 0.0 });
    let yt_active = yt_ready;
    let pointer = ui.input.pointer;
    let pointer_moved = pointer.is_some() && pointer != shell.fp_last_pointer;
    shell.fp_last_pointer = pointer;
    let hovering_player = pointer.is_some_and(|(x, y)| {
        if yt_active {
            y > h * 0.68
        } else if square {
            card.near_info(x, y)
        } else {
            x < cw && y > h * 0.62
        }
    });
    let hovering_corners = pointer.is_some_and(|(x, y)| {
        (x > w - 460.0 && y > h - 140.0)
            || (x > w - 160.0 && y < 100.0)
            || (x < 148.0 && y < 100.0)
    });
    let keep_shown = hovering_player
        || (yt_active && pointer_moved)
        || ui.input.down
        || !shell.playing()
        || shell.video_loading
        || shell.video_popover != VideoPopover::None
        || shell.queue_open
        || shell.sheet.is_open()
        || shell.lyrics_menu.is_some()
        || shell.speed_menu.is_some()
        || shell.settings_ui.open
        || shell.full_progress.is_some();
    if keep_shown || shell.fp_controls_at <= 0.0 {
        shell.fp_controls_at = time;
    }
    let controls_wanted = keep_shown || (time - shell.fp_controls_at) < CONTROLS_IDLE_SECS;
    let controls_vis = ui.anim(
        id("fp-controls-vis"),
        if controls_wanted { 1.0 } else { 0.0 },
        if !anim { 0.0 } else if controls_wanted { 0.30 } else { 0.48 },
        if controls_wanted { Curve::Ios } else { Curve::FastOutSlowIn },
    );
    let corner_wanted = controls_wanted || hovering_corners || volume::is_open(shell);
    let corner_vis = ui.anim(
        id("fp-corners-vis"),
        if corner_wanted { 1.0 } else { 0.0 },
        if !anim { 0.0 } else if corner_wanted { 0.24 } else { 0.45 },
        if corner_wanted { Curve::Ios } else { Curve::FastOutSlowIn },
    );

    let (edge_left, edge_right, edge_bottom) = shell.yt_ambient.colors(time);
    let stage = Stage { w, h, url: &url, song, anim, yt_active, yt_fade, edge_left, edge_bottom, controls_vis, time };
    let swap = ui.flag(id("fp-queue-open"), shell.queue_open, if anim { 0.3 } else { 0.0 });

    if shell.video_loading || (yt_fade > 0.001 && yt_fade < 0.999) {
        ui.keep_moving();
    }

    // draw the audio stage underneath whenever the music video isn't fully opaque, so switching crossfades smoothly instead of snapping
    if yt_fade < 0.999 {
        wash(shell, ui, scene, w, h, time, &url, anim);
        scene.fill(full, 0.0, Color::BLACK.with_alpha(WARP_SHADE));

        let zen = ui.flag(id("fp-zen-anim"), shell.zen_lyrics, if anim { 0.36 } else { 0.0 });
        if zen < 0.999 {
            scene.push_opacity(1.0 - zen);
            if square {
                player_square::draw(shell, ui, scene, text_system, &stage, &card);
            } else {
                dissolve_column(shell, ui, scene, text_system, &stage);
            }
            scene.pop_opacity();
        }
        if zen > 0.001 {
            scene.fill(full, 0.0, Color::BLACK.with_alpha(0.32 * zen));
        }

        // the right side, big airy lyrics with romanisation, or centered full-width canvas in Zen Mode
        let lyric_x = (w * LYRICS_FROM) * (1.0 - zen) + (w * 0.16) * zen;
        let lyric_w = ((w - w * LYRICS_FROM - 20.0).max(200.0)) * (1.0 - zen) + (w * 0.68).max(320.0) * zen;
        let column = Rect::new(lyric_x, 0.0, lyric_w, h);
        if swap < 0.999 {
            let scale_pref = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
            let style_pref = super::settings_prefs::pref_str(&shell.settings, &["lyrics", "style"], "classic");
            let (style_scale, gap_mult) = match style_pref {
                "editorial" => (1.14_f32, 0.92_f32),
                "tight" => (0.90_f32, 0.62_f32),
                _ => (1.0_f32, 0.78_f32),
            };
            // bigger editorial default size and generous line spacing toward the bottom, with wide right pad so 1.06x active scale + blur never clips
            let size = ((w * 0.032).clamp(32.0, 56.0) * scale_pref * style_scale).clamp(24.0, 72.0);
            let pad_right = (size * 1.45).max(58.0);
            let pad_left = (size * 0.95).max(38.0);
            let look = lyrics::LyricsLook {
                view: id("fp-lyrics"),
                size,
                gap: size * gap_mult,
                pad: (h * 0.20, pad_right, h * 0.54, pad_left),
                follow_at: if square { 0.42 } else { 0.34 },
                blur_step: size * 0.095,
                blur_enabled: shell.settings.lyrics_blur && element_blur_enabled(&shell.settings),
                high_bloom: high_bloom_enabled(&shell.settings),
                romanize: romanize_enabled(&shell.settings),
                animations: anim,
                bloom_shader: shell.lyrics_bloom.clone(),
                edge_fade: square,
            };
            if let Some(idx) = lyrics::context_clicked_index(ui, &look, &shell.lyrics) {
                super::share_lyrics::ShareLyricsUi::open_from_shell(shell, idx);
            } else if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
                shell.seek_to_lyric(t);
            }
            let now = shell.lyrics_clock();
            let sung = lyrics::sung_line(&shell.lyrics, now);
            lyrics::follow(ui, &look, &shell.lyrics, sung);
            let words = col().w_full().h_full().opacity(1.0 - swap).offset(0.0, -16.0 * swap).child(lyrics::view(ui, &shell.lyrics, sung, &look, now));
            ui.render(scene, text_system, words, column);
        }
        if swap > 0.001 && yt_fade <= 0.001 {
            if ui.clicked(id("fpq-scrim")) {
                shell.queue_open = false;
            }
            if shell.queue_open {
                ui.render(scene, text_system, div().id(id("fpq-scrim")).w_full().h_full(), Rect::new(0.0, 72.0, lyric_x, (h - 220.0).max(0.0)));
            }
            let list = queue::view(shell, ui, s, h * 0.14, 150.0);
            ui.render(scene, text_system, col().w_full().h_full().opacity(swap).offset(0.0, 16.0 * (1.0 - swap)).child(list), column);
        }
    }

    if yt_fade > 0.001 {
        // full-window cinema music video stage fading smoothly over the audio player
        scene.push_opacity(yt_fade);
        draw_video_cinema(shell, ui, scene, text_system, &stage, edge_right);
        if swap > 0.001 {
            let lyric_x = w * LYRICS_FROM;
            let column = Rect::new(lyric_x, 0.0, (w - lyric_x - 20.0).max(200.0), h);
            if ui.clicked(id("fpq-scrim")) {
                shell.queue_open = false;
            }
            if shell.queue_open {
                ui.render(scene, text_system, div().id(id("fpq-scrim")).w_full().h_full(), Rect::new(0.0, 72.0, lyric_x, (h - 150.0).max(0.0)));
            }
            scene.fill(
                Rect::new(lyric_x - 40.0, 0.0, w - (lyric_x - 40.0), h),
                0.0,
                Fill::Linear {
                    from: (lyric_x - 40.0, 0.0),
                    to: (lyric_x + 40.0, 0.0),
                    start: Color::TRANSPARENT,
                    end: Color::BLACK.with_alpha(0.78 * swap),
                },
            );
            let list = queue::view(shell, ui, s, h * 0.14, 150.0);
            ui.render(scene, text_system, col().w_full().h_full().opacity(swap).offset(0.0, 16.0 * (1.0 - swap)).child(list), column);
        }
        scene.pop_opacity();
    }

    // close and real os fullscreen buttons stay clearly readable even on pure white album covers, with generous 42x42 hitboxes
    let corner_alpha = if yt_active { corner_vis } else { 0.62 + 0.38 * corner_vis };
    let close = top_disc(ui, id("fp-close"), "close", false);
    let can_fullscreen = !crate::system::MOBILE;
    if shell.mac {
        let top_bar = row()
            .gap(10.0)
            .opacity(corner_alpha)
            .child(top_disc(ui, id("fp-fullscreen"), "expand", shell.fullscreen))
            .child(close);
        ui.render(scene, text_system, top_bar, Rect::new(w - 94.0 - 20.0, 20.0, 94.0, 42.0));
    } else if can_fullscreen {
        let top_bar = row()
            .gap(10.0)
            .opacity(corner_alpha)
            .child(close)
            .child(top_disc(ui, id("fp-fullscreen"), "expand", shell.fullscreen));
        ui.render(scene, text_system, top_bar, Rect::new(20.0, 20.0, 94.0, 42.0));
    } else {
        ui.render(scene, text_system, close.opacity(corner_alpha), Rect::new(20.0, 20.0, 42.0, 42.0));
    }
    // live 32-bar audio spectrum visualizer along the bottom of the lyrics stage when enabled
    if !yt_active && super::settings_prefs::visualizer_enabled(&shell.settings) {
        let viz_x = w * LYRICS_FROM + 12.0;
        let viz_w = (w - viz_x - 28.0).max(160.0);
        let viz_rect = Rect::new(viz_x, h - 148.0, viz_w, 64.0);
        draw_audio_visualizer(shell, ui, scene, viz_rect, time);
    }

    // horizontal Cadenza utility dock at the bottom right (volume, visualizer, zen mode, mini player, speed & vibe, sound lab, lyrics source, more, queue)
    if !yt_active {
        let speaker = shell
            .steered()
            .is_none_or(|r| r.volume.is_some())
            .then(|| volume::horizontal_control(shell, ui, anim));
        let dock_alpha = if shell.zen_lyrics { corner_vis } else { corner_alpha };
        let dock = corner_buttons(shell, ui, speaker).opacity(dock_alpha);
        ui.render(scene, text_system, dock, Rect::new(w - 580.0, h - 108.0, 552.0, 84.0));
    }
}

// the edge to edge look, the cover filling its side and melting into the wash with a reflection under it and the song over its foot
fn dissolve_column(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, stage: &Stage) {
    let Stage { w, h, url, song, anim, yt_active, yt_fade, edge_left, edge_bottom, controls_vis, time } = *stage;
    let (s, cw) = (scene.scale(), w * COVER_FRAC);
    // the artwork column, a sharp square cover (or animated cover) dissolving smoothly into the backdrop
    let glare = shell.images.glare(url);
    let still = cover_fade::cover(ui, id("fp-cover"), url, anim, |u| shell.images.get(&shell.backend, u, cw, cw, s));
    let live_canvas = shell.canvas_image;
    let canvas_fade = ui.flag(sub(id("fp-canvas-fade"), song), live_canvas.is_some(), if anim { 0.45 } else { 0.0 });
    let sq = cw.min(h * 0.74);
    if yt_fade < 0.999 {
        if let Some(soft) = shell.canvas_bg {
            draw_mirror(scene, soft, cw, sq, w, h, MIRROR_STRENGTH * canvas_fade * (1.0 - yt_fade));
        }
    }

    if live_canvas.is_some() || !still.is_empty() {
        let col_rect = Rect::new(0.0, 0.0, cw, h);
        let overlap = (sq * 0.14).clamp(48.0, 88.0);
        let top_rect = Rect::new(0.0, 0.0, cw, sq);
        let bot_y = (sq - overlap).max(0.0);
        let bot_rect = Rect::new(0.0, bot_y, cw, h - bot_y);

        scene.push_layer(Layer::new(col_rect).mask(Mask::linear((cw - DISSOLVE, 0.0), (cw, 0.0), 1.0, 0.0).eased()));

        // below youtube video, melt into its calm bottom edge color instead of a moving blurred reflection
        if yt_active {
            scene.fill(
                bot_rect,
                0.0,
                Fill::Linear {
                    from: (0.0, bot_rect.y),
                    to: (0.0, h),
                    start: edge_bottom,
                    end: edge_left.lerp(edge_bottom, 0.55),
                },
            );
        } else {
            scene.push_layer(Layer::new(bot_rect).blur(32.0));
            let flipped = [0.0, 1.0, 1.0, 0.22];
            match live_canvas {
                Some(cv) => scene.image_uv(cv, bot_rect, flipped, 0.0, 1.0),
                None => still.draw_uv(scene, bot_rect, flipped, 0.0, 1.0),
            }
            scene.pop_layer();
        }

        // the sharp square cover or video on top, its bottom edge eased gently into what's below
        scene.push_layer(Layer::new(top_rect).mask(Mask::linear((0.0, sq - overlap), (0.0, sq), 1.0, 0.0).eased()));
        if canvas_fade < 0.999 {
            still.draw(scene, top_rect, 0.0, 1.0);
        }
        if let Some(cv) = live_canvas {
            if canvas_fade > 0.001 {
                scene.image(cv, top_rect, 0.0, canvas_fade);
            }
        }
        scene.pop_layer();

        // progressive blur across the lower transition only when blur quality is above ultra-low (saves 2 full-height GPU passes by default)
        let seam_h = (sq * 0.30).clamp(96.0, 175.0);
        let heavy_blur = !yt_active && super::settings_prefs::blur_quality(&shell.settings) != crate::gfx::BlurQuality::UltraLow;
        if heavy_blur {
            let prog_y = (sq - seam_h).max(0.0);
            let prog_rect = Rect::new(0.0, prog_y, cw, h - prog_y);
            scene.backdrop(Backdrop::progressive(prog_rect, 38.0, Edge::Bottom).ramp(0.62));
        }

        // subtle readability shade over the lower controls region
        let foot = Rect::new(0.0, (sq - seam_h * 0.5).max(0.0), cw, h - (sq - seam_h * 0.5).max(0.0));
        scene.fill(
            foot,
            0.0,
            Fill::Linear { from: (0.0, foot.y), to: (0.0, h), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(if yt_active { 0.44 } else { 0.56 }) },
        );
        if !yt_active && glare > 0.004 {
            let dark = Color::BLACK.with_alpha(TITLE_GLARE * glare);
            scene.fill(foot, 0.0, Fill::Linear { from: (0.0, foot.y), to: (0.0, h * 0.72), start: Color::TRANSPARENT, end: dark });
        }
        scene.pop_layer();

        // soft right edge progressive blur melting the cover into the lyrics backdrop
        if heavy_blur {
            let band = Backdrop::progressive(Rect::new(cw - DISSOLVE - 50.0, 0.0, DISSOLVE + 110.0, h), 54.0, Edge::Right);
            scene.backdrop(band.mask(Mask::linear((cw, 0.0), (cw + 60.0, 0.0), 1.0, 0.0)));
        }
    }

    // the panel shade and the glare guard as one gradient, clear where the dissolve starts and held from the cover's edge to the window's
    let cover_panel = 1.0 - (1.0 - PANEL_SHADE) * (1.0 - GLARE_SHADE * glare);
    let panel = cover_panel * (1.0 - yt_fade) + 0.12 * yt_fade;
    let from = cw - DISSOLVE;
    scene.fill(Rect::new(from, 0.0, w - from, h), 0.0, Fill::Linear { from: (from, 0.0), to: (cw, 0.0), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(panel) });

    let info = info_block(shell, ui, cw, h, controls_vis, time);
    ui.render(scene, text_system, info, Rect::new(0.0, 0.0, cw, h));
}

// full-window YouTube-style widescreen music video stage with karaoke captions (smooth word fill + adlibs), quality selector, and clean horizontal cinema dock
fn draw_video_cinema(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, stage: &Stage, edge_right: Color) {
    let Stage { w, h, anim, yt_fade, edge_left, controls_vis, time, .. } = *stage;
    let full = Rect::new(0.0, 0.0, w, h);

    // dark cinema backdrop with subtle ambient edge glow behind letterbox bars
    scene.fill(full, 0.0, Color::hex(0x090a0d));
    scene.fill(
        full,
        0.0,
        Fill::Linear {
            from: (0.0, 0.0),
            to: (w, 0.0),
            start: edge_left.with_alpha(0.30 * yt_fade),
            end: edge_right.with_alpha(0.30 * yt_fade),
        },
    );

    // fit the widescreen video cleanly across the full window preserving its true aspect ratio
    if let Some(vid) = shell.yt_video_image {
        let aspect = shell.video_aspect().clamp(1.0, 2.6);
        let win_aspect = w / h.max(1.0);
        let (vw, vh) = if win_aspect > aspect { (h * aspect, h) } else { (w, w / aspect) };
        let video_rect = Rect::new((w - vw) * 0.5, (h - vh) * 0.5, vw, vh);
        scene.image(vid, video_rect, 0.0, 1.0);
    }

    // subtle top and bottom scrims when controls are visible so text stays crisp over bright video scenes
    if controls_vis > 0.004 {
        scene.fill(
            Rect::new(0.0, 0.0, w, 96.0),
            0.0,
            Fill::Linear {
                from: (0.0, 0.0),
                to: (0.0, 96.0),
                start: Color::BLACK.with_alpha(0.55 * controls_vis),
                end: Color::TRANSPARENT,
            },
        );
        let foot_y = h * 0.50;
        scene.fill(
            Rect::new(0.0, foot_y, w, h - foot_y),
            0.0,
            Fill::Linear {
                from: (0.0, foot_y),
                to: (0.0, h),
                start: Color::TRANSPARENT,
                end: Color::BLACK.with_alpha(0.86 * controls_vis),
            },
        );
    }

    // karaoke-synced captions with user customization (position, size, color, backdrop, opacity, adlibs)
    if shell.video_captions && !shell.queue_open {
        let now = shell.lyrics_clock();
        let prefs = caption_prefs(&shell.settings);
        let cap_size = ((w * 0.023).clamp(18.0, 28.0) * prefs.size_scale).clamp(12.0, 44.0);
        let cap_color = Color::hex(prefs.color_hex);
        let bg_a = prefs.bg_opacity;
        if let Some(body) = lyrics::video_caption(
            ui,
            &shell.lyrics,
            now,
            cap_size,
            cap_color,
            prefs.adlibs,
            romanize_enabled(&shell.settings),
            anim,
            None,
            false,
        ) {
            let pill = match prefs.backdrop.as_str() {
                "none" => col()
                    .max_w((w * 0.76).clamp(320.0, 960.0))
                    .px(16.0)
                    .py(6.0)
                    .align_center()
                    .child(body),
                "glass" => col()
                    .max_w((w * 0.74).clamp(320.0, 940.0))
                    .px(24.0)
                    .py(10.0)
                    .radius(16.0)
                    .align_center()
                    .bg(Color::BLACK.with_alpha(bg_a * 0.65))
                    .stroke(if bg_a > 0.04 { 1.0 } else { 0.0 }, Color::WHITE.with_alpha(0.26 * bg_a))
                    .child(body),
                _ => col()
                    .max_w((w * 0.74).clamp(320.0, 940.0))
                    .px(24.0)
                    .py(10.0)
                    .radius(14.0)
                    .align_center()
                    .bg(Color::BLACK.with_alpha(bg_a))
                    .stroke(if bg_a > 0.04 { 0.75 } else { 0.0 }, Color::WHITE.with_alpha(0.12 * bg_a))
                    .child(body),
            };
            let side_pad = (w * 0.10).clamp(36.0, 140.0);
            let cap_wrap = match prefs.position.as_str() {
                "top" => col()
                    .w_full()
                    .h_full()
                    .align_center()
                    .pad(76.0, side_pad, 0.0, side_pad)
                    .child(pill),
                "center" => col()
                    .w_full()
                    .h_full()
                    .justify_center()
                    .align_center()
                    .pad(0.0, side_pad, controls_vis * 64.0, side_pad)
                    .child(pill),
                _ => col()
                    .w_full()
                    .h_full()
                    .justify_end()
                    .align_center()
                    .pad(0.0, side_pad, 40.0 + controls_vis * 194.0, side_pad)
                    .child(pill),
            };
            ui.render(scene, text_system, cap_wrap, full);
        }
    }

    // auto-hiding cinema bottom dock: Switch to audio pill above title, unobstructed seek bar, and 3-zone horizontal control bar
    if controls_vis > 0.004 {
        let (title, from) = match &shell.current {
            Some(s) => (s.title.clone(), s.artist_names()),
            None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
        };
        let (position, duration) = (shell.fp_seek_scrub.unwrap_or_else(|| shell.position()), shell.duration());
        let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
        let info_id = id("fp-song-info");
        let info_lit = hover(ui, info_id);
        let info_press = bounce(ui, info_id, 1.0, 0.985);
        let pad_x = (w * 0.04).clamp(28.0, 52.0);
        let title_size = (w * 0.021).clamp(19.0, 26.0);
        let acc = crate::theme::accent();

        // left zone: frameless video quality selector + CC captions button
        let qual_id = id("fp-video-qual");
        let qual_lit = hover(ui, qual_id);
        let qual_press = bounce(ui, qual_id, 1.04, 0.94);
        let qual_open = shell.video_popover == VideoPopover::Quality;
        let shown_h = if shell.video_actual_height > 0 { shell.video_actual_height } else { shell.video_quality };
        let is_hd = shown_h >= 720;
        let qual_btn = row()
            .id(qual_id)
            .h(34.0)
            .px(10.0)
            .gap(5.0)
            .radius(9.0)
            .align_center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.10 * qual_lit))
            .scale(qual_press)
            .child(text(format!("{shown_h}p"), bold(12.5, if qual_open { acc } else { Color::WHITE.with_alpha(0.86 + 0.14 * qual_lit) })))
            .child_if(is_hd, || text("HD", bold(10.0, acc)));

        let cc_id = id("fp-video-cc");
        let cc_lit = hover(ui, cc_id);
        let cc_press = bounce(ui, cc_id, 1.04, 0.94);
        let cc_on = shell.video_captions;
        let cc_open = shell.video_popover == VideoPopover::Captions;
        let cc_btn = row()
            .id(cc_id)
            .h(34.0)
            .px(10.0)
            .radius(9.0)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.10 * cc_lit))
            .scale(cc_press)
            .child(text("CC", bold(12.5, if cc_on || cc_open { acc } else { Color::WHITE.with_alpha(0.76 + 0.24 * cc_lit) })));

        let left_zone = row()
            .absolute(Some(0.0), None, Some(0.0), Some(0.0))
            .gap(4.0)
            .align_center()
            .child(qual_btn)
            .child(cc_btn);

        // right zone: frameless utility icons (Volume | Speed & Vibe | Audio Lab | Lyrics | More | Queue)
        let speed_active = (super::settings_prefs::playback_speed(&shell.settings) - 1.0).abs() > 0.005;
        let lab_active = super::settings_prefs::build_eq_settings(&shell.settings).enabled
            || super::settings_prefs::build_fx_settings(&shell.settings).reverb.enabled;
        let tool_btn = |ui: &mut Ui, me: Id, name: &'static str, open_now: bool, dot: bool| {
            let lit = hover(ui, me);
            let press = bounce(ui, me, 1.06, 0.92);
            row()
                .id(me)
                .size(36.0, 36.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(Color::WHITE.with_alpha(0.10 * lit))
                .scale(press)
                .child(icon(name, 16.0, if open_now { acc } else { Color::WHITE.with_alpha(0.76 + 0.24 * lit) }))
                .child_if(dot && !open_now, || {
                    div()
                        .absolute(Some(6.0), Some(6.0), None, None)
                        .size(4.5, 4.5)
                        .radius(2.25)
                        .bg(acc)
                })
        };
        let speaker = shell.steered().is_none_or(|r| r.volume.is_some()).then(|| volume::horizontal_control(shell, ui, anim));
        let mut dock_row = row().gap(4.0).align_center();
        if let Some(sp) = speaker {
            dock_row = dock_row
                .child(sp)
                .child(div().w(1.0).h(18.0).margin(0.0, 4.0, 0.0, 4.0).bg(Color::WHITE.with_alpha(0.12)));
        }
        let lab_open = shell.settings_ui.open && shell.settings_ui.category == super::settings_prefs::Category::AudioLab;
        dock_row = dock_row
            .child(tool_btn(ui, id("fp-speed-vibe"), "sparkles", shell.speed_menu.is_some(), speed_active))
            .child(tool_btn(ui, id("fp-audio-lab"), "settings", lab_open, lab_active))
            .child(tool_btn(ui, id("fp-lyrics-src"), "lyrics", shell.lyrics_menu.is_some(), false))
            .child(tool_btn(ui, id("fp-more"), "more", shell.sheet.is_open(), false))
            .child(tool_btn(ui, id("fp-queue"), "queue", shell.queue_open, false));
        let right_zone = row()
            .absolute(Some(0.0), Some(0.0), Some(0.0), None)
            .justify_end()
            .align_center()
            .child(dock_row);

        let bottom_bar = div()
            .w_full()
            .h(54.0)
            .margin(4.0, 0.0, 0.0, 0.0)
            .child(row().w_full().h_full().center().child(transport_row(shell, ui)))
            .child(left_zone)
            .child(right_zone);

        let liked = shell.current.as_ref().is_some_and(|s| shell.liked_ids.contains(&s.id));
        let overlay = col()
            .w_full()
            .h_full()
            .justify_end()
            .pad(0.0, pad_x, 18.0, pad_x)
            .opacity(controls_vis)
            .offset(0.0, 12.0 * (1.0 - controls_vis))
            .child(row().margin(0.0, 0.0, 8.0, 0.0).child(video_mode_pill(shell, ui, time)))
            .child(
                row()
                    .w_full()
                    .align_center()
                    .gap(10.0)
                    .child(
                        col()
                            .id(info_id)
                            .grow(1.0)
                            .gap(2.0)
                            .min_w(0.0)
                            .pad(4.0, 8.0, 4.0, 8.0)
                            .margin(-4.0, -8.0, -4.0, -8.0)
                            .radius(12.0)
                            .bg(Color::WHITE.with_alpha(0.09 * info_lit))
                            .scale(info_press)
                            .child(text(title, bold(title_size, TEXT).tracking(-0.035).lines(1)).min_w(0.0))
                            .child(
                                row()
                                    .align_center()
                                    .gap(8.0)
                                    .min_w(0.0)
                                    .child(text(from, font(13.0, Color::WHITE.with_alpha(0.68)).lines(1)).min_w(0.0))
                                    .child_opt(codec_badge(shell, ui)),
                            ),
                    )
                    .child_if(shell.current.is_some(), || like_heart_button(ui, id("fp-like"), liked, 36.0, 10.0)),
            )
            .child(seek_line(ui, progress, shell.playing(), time, super::settings_prefs::seekbar_style(&shell.settings)).margin(10.0, 0.0, 0.0, 0.0))
            .child(time_row(position, duration).margin(4.0, 0.0, 0.0, 0.0))
            .child(bottom_bar);
        ui.render(scene, text_system, overlay, full);

        // floating popovers for Video Quality list and Captions customization studio
        if shell.video_popover != VideoPopover::None {
            draw_video_popover(shell, ui, scene, text_system, w, h, pad_x);
        }
    }
}

fn draw_video_popover(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, pad_x: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    ui.render(scene, text_system, div().id(id("fp-vpop-scrim")).w_full().h_full(), full);

    let amber = crate::theme::accent();
    let glass = crate::theme::is_liquid_glass();
    let panel_bg = if glass { Color::hex(0x161924).with_alpha(0.86) } else { Color::hex(0x14171f).with_alpha(0.95) };
    let panel_stroke = Color::WHITE.with_alpha(if glass { 0.24 } else { 0.12 });

    match shell.video_popover {
        VideoPopover::None => {}
        VideoPopover::Quality => {
            let heights = shell.available_video_qualities();
            let active_h = if shell.video_actual_height > 0 { shell.video_actual_height } else { shell.video_quality };
            let mut list = col()
                .w(210.0)
                .p(10.0)
                .gap(4.0)
                .radius(16.0)
                .bg(panel_bg)
                .stroke(1.0, panel_stroke)
                .child(text("Video quality", bold(12.0, TEXT_SECONDARY)).px(8.0).py(4.0));
            for (i, height) in heights.into_iter().enumerate() {
                let me = id_at("fp-vqual-opt", i);
                let lit = hover(ui, me);
                let picked = height == active_h;
                let hd = height >= 720;
                list = list.child(
                    row()
                        .id(me)
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .radius(10.0)
                        .align_center()
                        .justify_between()
                        .bg(if picked { amber.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.08 * lit) })
                        .child(
                            row()
                                .gap(6.0)
                                .align_center()
                                .child(text(format!("{height}p"), bold(13.0, if picked { amber } else { TEXT })))
                                .child_if(hd, || text("HD", bold(10.0, amber.with_alpha(0.9)))),
                        )
                        .child_if(picked, || icon("check", 14.0, amber)),
                );
            }
            let wrap = col().w_full().h_full().justify_end().pad(0.0, 0.0, 84.0, pad_x).child(list);
            ui.render(scene, text_system, wrap, full);
        }
        VideoPopover::Captions => {
            let prefs = caption_prefs(&shell.settings);
            let seg = |ui: &mut Ui, me: Id, label: &'static str, active: bool| {
                let lit = hover(ui, me);
                row()
                    .id(me)
                    .grow(1.0)
                    .h(30.0)
                    .radius(8.0)
                    .center()
                    .bg(if active { amber.with_alpha(0.24) } else { Color::WHITE.with_alpha(0.06 + 0.08 * lit) })
                    .stroke(1.0, if active { amber.with_alpha(0.70) } else { Color::TRANSPARENT })
                    .child(text(label, bold(11.5, if active { amber } else { TEXT })))
            };
            let toggle_chip = |ui: &mut Ui, me: Id, label: &'static str, on: bool| {
                let lit = hover(ui, me);
                row()
                    .id(me)
                    .w_full()
                    .h(36.0)
                    .px(10.0)
                    .radius(10.0)
                    .align_center()
                    .justify_between()
                    .bg(Color::WHITE.with_alpha(0.04 + 0.08 * lit))
                    .child(text(label, bold(13.0, TEXT)))
                    .child(
                        row()
                            .px(9.0)
                            .py(3.0)
                            .radius(999.0)
                            .bg(if on { amber.with_alpha(0.24) } else { Color::WHITE.with_alpha(0.10) })
                            .child(text(if on { "On" } else { "Off" }, bold(11.0, if on { amber } else { TEXT_SECONDARY }))),
                    )
            };

            let pos_row = row()
                .w_full()
                .gap(6.0)
                .child(seg(ui, id("fp-vcap-pos-top"), "Top", prefs.position == "top"))
                .child(seg(ui, id("fp-vcap-pos-mid"), "Center", prefs.position == "center"))
                .child(seg(ui, id("fp-vcap-pos-bot"), "Bottom", prefs.position == "bottom"));

            let mut size_row = row().w_full().gap(6.0);
            for (i, &(sz, lbl)) in CAPTION_SIZES.iter().enumerate() {
                size_row = size_row.child(seg(ui, id_at("fp-vcap-sz", i), lbl, (prefs.size_scale - sz).abs() < 0.05));
            }

            let mut color_row = row().w_full().gap(8.0).align_center();
            for (i, &(hex, _)) in CAPTION_COLORS.iter().enumerate() {
                let me = id_at("fp-vcap-col", i);
                let lit = hover(ui, me);
                let picked = prefs.color_hex == hex;
                color_row = color_row.child(
                    row()
                        .id(me)
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .bg(Color::hex(hex))
                        .stroke(if picked { 2.5 } else { 1.0 }, if picked { amber } else { Color::WHITE.with_alpha(0.25 + 0.25 * lit) })
                        .child_if(picked, || icon("check", 12.0, Color::BLACK)),
                );
            }

            let bg_row = row()
                .w_full()
                .gap(6.0)
                .child(seg(ui, id("fp-vcap-bg-pill"), "Pill", prefs.backdrop == "pill"))
                .child(seg(ui, id("fp-vcap-bg-glass"), "Glass", prefs.backdrop == "glass"))
                .child(seg(ui, id("fp-vcap-bg-none"), "None", prefs.backdrop == "none"));

            let (op_slider, op_changed) = slider(ui, id("fp-vcap-bg-op"), prefs.bg_opacity, 0.0, 1.0, 0.05);
            if let Some(v) = op_changed {
                set_pref(&mut shell.settings, &["nowPlaying", "captions", "bgOpacity"], serde_json::json!(v));
                shell.backend.update_settings(shell.settings.clone());
            }
            let op_pct = (op_changed.unwrap_or(prefs.bg_opacity) * 100.0).round() as i32;
            let op_section = col()
                .w_full()
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .px(2.0)
                        .child(text("Background opacity", bold(11.5, TEXT_SECONDARY)))
                        .child(text(format!("{op_pct}%"), bold(11.5, amber))),
                )
                .child(op_slider);

            let panel = col()
                .w(284.0)
                .p(12.0)
                .gap(10.0)
                .radius(16.0)
                .bg(panel_bg)
                .stroke(1.0, panel_stroke)
                .child(text("Captions", bold(13.0, TEXT)).px(4.0))
                .child(toggle_chip(ui, id("fp-vcap-toggle"), "Show captions", shell.video_captions))
                .child(toggle_chip(ui, id("fp-vcap-adlibs"), "Show adlibs", prefs.adlibs))
                .child(col().w_full().gap(5.0).child(text("Position", bold(11.5, TEXT_SECONDARY)).px(2.0)).child(pos_row))
                .child(col().w_full().gap(5.0).child(text("Size", bold(11.5, TEXT_SECONDARY)).px(2.0)).child(size_row))
                .child(col().w_full().gap(5.0).child(text("Color", bold(11.5, TEXT_SECONDARY)).px(2.0)).child(color_row))
                .child(col().w_full().gap(5.0).child(text("Backdrop", bold(11.5, TEXT_SECONDARY)).px(2.0)).child(bg_row))
                .child_if(prefs.backdrop != "none", || op_section);

            let wrap = col().w_full().h_full().justify_end().pad(0.0, 0.0, 84.0, pad_x + 48.0).child(panel);
            ui.render(scene, text_system, wrap, full);
        }
    }
}

// the soft cover warped over the whole window, the last song's wash staying underneath while the new one fades in over it
#[allow(clippy::too_many_arguments)]
pub(super) fn wash(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, w: f32, h: f32, time: f32, url: &str, anim: bool) {
    let full = Rect::new(0.0, 0.0, w, h);
    let s = scene.scale();
    let soft = cover_fade::cover(ui, id("fp-wash"), url, anim, |u| shell.images.soft(&shell.backend, u));
    let Some(warp_shader) = shell.warp.as_ref() else {
        scene.fill(full, 0.0, Color::hex(0x141414));
        return;
    };
    if soft.gap() > 0.001 {
        scene.fill(full, 0.0, Color::hex(0x141414));
    }
    let warp_t = if shell.settings.animated_backgrounds { time } else { 0.0 };
    // two quarter size passes only while a skip fades, one the rest of the time
    for (soft, alpha) in [soft.under, soft.over].into_iter().flatten() {
        let warp = warp_shader.effect().float2("resolution", w * s, h * s).float("time", warp_t).float("zoom", WARP_ZOOM).image_stretched("image", soft);
        scene.push_opacity(alpha);
        scene.shader_scaled(full, warp, 0.25);
        scene.pop_opacity();
    }
}

// frameless top-left close & fullscreen buttons with soft contrast backing for readability over bright art
fn top_disc<'a>(ui: &mut Ui, me: Id, glyph: &'static str, active: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.06, 0.92);
    let acc = crate::theme::accent();
    let fg = if active { acc } else { Color::WHITE.with_alpha(0.84 + 0.16 * lit) };
    let contrast = paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.soft(r, r.w * 0.5, 16.0, Color::BLACK.with_alpha(0.28 + 0.12 * lit));
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let inner = row()
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.12 * lit))
        .scale(press)
        .child(contrast)
        .child(icon(glyph, 16.0, fg));
    row().id(me).size(42.0, 42.0).center().no_shrink().child(inner)
}

// frameless Option A Switch to video / Switch to audio control with soft legibility glow so it stays crisp over any cover or video
pub(super) fn video_mode_pill<'a>(shell: &Shell, ui: &mut Ui, time: f32) -> El<'a> {
    let me = id("fp-video-toggle");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.03, 0.95);
    let active = shell.video_mode;
    let acc = crate::theme::accent();

    let (lead_el, label, text_col): (El<'a>, &'static str, Color) = if shell.video_loading {
        let pulse = 0.72 + 0.28 * (time * 3.5).sin().abs();
        let spinner = paint(move |p: &mut Painter<'_>, r: Rect| {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let rad = (r.w.min(r.h) * 0.5 - 1.5).max(3.5);
            let n = 8;
            let head = (time * 8.0) % (n as f32);
            for i in 0..n {
                let angle = (i as f32 / n as f32) * std::f32::consts::TAU;
                let dist = (head - i as f32).rem_euclid(n as f32);
                let alpha = (1.0 - dist / (n as f32)).powf(1.6).clamp(0.14, 1.0);
                let dot = 2.4;
                let x = cx + angle.cos() * rad - dot * 0.5;
                let y = cy + angle.sin() * rad - dot * 0.5;
                p.scene.fill(Rect::new(x, y, dot, dot), dot * 0.5, acc.with_alpha(alpha));
            }
        })
        .size(14.0, 14.0)
        .no_shrink();
        (spinner, "Loading video...", Color::WHITE.with_alpha(pulse))
    } else if active {
        (icon("music", 13.0, acc), "Switch to audio", Color::WHITE.lerp(acc, 0.35 + 0.45 * lit))
    } else {
        (
            icon("play", 12.5, Color::WHITE.with_alpha(0.88).lerp(acc, lit)),
            "Switch to video",
            Color::WHITE.with_alpha(0.88).lerp(acc, lit),
        )
    };

    // Soft invisible dark glow behind text so it stays clearly legible even on white covers or bright video scenes
    let legibility = paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.soft(
            Rect::new(r.x - 10.0, r.y - 4.0, r.w + 20.0, r.h + 8.0),
            16.0,
            18.0,
            Color::BLACK.with_alpha(0.42 + 0.14 * lit),
        );
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    row()
        .id(me)
        .h(28.0)
        .px(4.0)
        .gap(7.0)
        .align_center()
        .no_shrink()
        .scale(press)
        .child(legibility)
        .child(lead_el)
        .child(text(label, bold(12.5, text_col)))
}

// the moving cover's soft copy flipped across the cover's right edge, laid out like the column (square over a flipped stretch), one ramped quad each and no layer
fn draw_mirror(scene: &mut Scene, soft: ImageId, cw: f32, sq: f32, w: f32, h: f32, alpha: f32) {
    if alpha <= 0.002 {
        return;
    }
    // the fold sits where the cover starts to dissolve, so the cover fades out over its own reflection
    let x0 = cw - DISSOLVE;
    let reach = cw.min((w - x0) * MIRROR_FADE_END);
    let fade = Some(((x0 + reach, 0.0), (x0, 0.0)));
    scene.image_uv_ramped(soft, Rect::new(x0, 0.0, cw, sq), [1.0, 0.0, 0.0, 1.0], alpha, [fade, None]);
    scene.image_uv_ramped(soft, Rect::new(x0, sq, cw, h - sq), [1.0, 1.0, 0.0, 0.22], alpha, [fade, None]);
}

pub(super) fn codec_badge<'a>(shell: &Shell, ui: &mut Ui) -> Option<El<'a>> {
    let stats = shell.player.stats();
    let decoded = stats.as_ref().map(|s| &s.decoded);
    let raw = decoded
        .and_then(|d| d.codec.clone())
        .or_else(|| shell.stream_meta.as_ref().map(|m| m.codec.clone()))?;
    let mut label = raw.trim().to_uppercase();
    if label.is_empty() {
        return None;
    }
    if label == "FLAC"
        && decoded.is_some_and(|d| d.bit_depth.is_some_and(|b| b > 16) || d.sample_rate.is_some_and(|r| r > 48_000))
    {
        label = "HI-RES FLAC".to_string();
    }
    let lossless = label.contains("FLAC") || matches!(label.as_str(), "ALAC" | "WAV" | "PCM" | "AIFF");
    let accent = crate::theme::accent();
    let me = id("fp-codec-badge");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.04, 0.94);
    let (bg, border, fg) = if lossless {
        (accent.with_alpha(0.22 + 0.12 * lit), accent.with_alpha(0.55 + 0.25 * lit), accent)
    } else {
        (Color::WHITE.with_alpha(0.10 + 0.10 * lit), Color::WHITE.with_alpha(0.26 + 0.20 * lit), Color::WHITE.with_alpha(0.84 + 0.16 * lit))
    };
    Some(
        row()
            .id(me)
            .px(7.0)
            .py(2.5)
            .radius(6.0)
            .no_shrink()
            .align_center()
            .bg(bg)
            .stroke(1.0, border)
            .scale(press)
            .child(text(label, bold(9.5, fg).tracking(0.06))),
    )
}

// song title, Switch to video pill above it, progress bar with times, and auto-hiding modern transport ([Shuffle] [Prev] [Play] [Next] [Repeat])
fn info_block<'a>(shell: &mut Shell, ui: &mut Ui, cw: f32, h: f32, controls_vis: f32, time: f32) -> El<'a> {
    let song = shell.current.clone();
    let can_video = song.as_ref().is_some_and(|s| s.source.as_deref() != Some("local"));
    let (title, from) = match &song {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
    };
    let pad_x = (cw * 0.11).clamp(36.0, 96.0);
    let title_size = (cw * 0.042).clamp(22.0, 34.0);
    let (position, duration) = (shell.fp_seek_scrub.unwrap_or_else(|| shell.position()), shell.duration());
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };

    let line = seek_line(ui, progress, shell.playing(), time, super::settings_prefs::seekbar_style(&shell.settings));
    let times = time_row(position, duration);

    // move both title/seek and transport down in lockstep so the seek bar can never overlap the buttons mid-transition
    let idle_settle = 58.0 * (1.0 - controls_vis);
    let transport_alpha = (controls_vis * controls_vis).clamp(0.0, 1.0);
    let transport = transport_row(shell, ui).margin(8.0, 0.0, 0.0, 0.0).opacity(transport_alpha).offset(0.0, idle_settle + 10.0 * (1.0 - controls_vis));

    let info_id = id("fp-song-info");
    let info_lit = if song.is_some() { hover(ui, info_id) } else { 0.0 };
    let info_press = if song.is_some() { bounce(ui, info_id, 1.0, 0.985) } else { 1.0 };

    let liked = song.as_ref().is_some_and(|s| shell.liked_ids.contains(&s.id));
    let mut stack = col().w_full().offset(0.0, idle_settle);
    if can_video {
        stack = stack.child(row().margin(0.0, 0.0, 10.0, 0.0).child(video_mode_pill(shell, ui, time)));
    }
    stack = stack
        .child(
            row()
                .w_full()
                .align_center()
                .gap(10.0)
                .child(
                    col()
                        .id(info_id)
                        .grow(1.0)
                        .gap(3.0)
                        .min_w(0.0)
                        .pad(4.0, 8.0, 4.0, 8.0)
                        .margin(-4.0, -8.0, -4.0, -8.0)
                        .radius(12.0)
                        .bg(Color::WHITE.with_alpha(0.09 * info_lit))
                        .scale(info_press)
                        .child(text(title, bold(title_size, TEXT).tracking(-0.045).lines(1)).min_w(0.0))
                        .child(
                            row()
                                .align_center()
                                .gap(8.0)
                                .min_w(0.0)
                                .child(text(from, font(13.5, Color::WHITE.with_alpha(0.68)).lines(1)).min_w(0.0))
                                .child_opt(codec_badge(shell, ui)),
                        ),
                )
                .child_if(song.is_some(), || like_heart_button(ui, id("fp-like"), liked, 38.0, 10.0)),
        )
        .child(line.margin(14.0, 0.0, 0.0, 0.0))
        .child(times.margin(4.0, 0.0, 0.0, 0.0));

    col()
        .w_full()
        .h_full()
        .justify_end()
        .pad(0.0, pad_x, h * 0.055, pad_x)
        .child(stack)
        .child(transport)
}

// Three selectable seekbar styles ("wavelength" | "wavey" | "simple") with zero-twitch smooth wave animation from start to current timestamp
pub(super) fn seek_line<'a>(ui: &mut Ui, progress: f32, playing: bool, time: f32, style: &str) -> El<'a> {
    let seek = id("fp-seek");
    let lit = if ui.dragging(seek) { 1.0 } else { hover(ui, seek) };
    let wave = ui.flag(sub(seek, 50), playing, 0.35);
    if playing || wave > 0.01 {
        ui.keep_moving();
    }
    let frac = progress.clamp(0.0, 1.0);
    let pointer_x = ui.input.pointer.map(|(x, _)| x);
    let hover_active = lit > 0.05;
    let acc = crate::theme::accent();
    let mode: u8 = match style {
        "wavey" => 1,
        "simple" => 2,
        _ => 0,
    };

    let waveform = paint(move |p: &mut Painter<'_>, r: Rect| {
        if r.w <= 4.0 {
            return;
        }
        let mid_y = r.y + r.h * 0.5;
        let played_x = r.x + r.w * frac;

        if mode == 2 {
            // Simple: clean straight rounded progress line + circular thumb
            let track_h = 4.0 + 1.8 * lit;
            p.scene.fill(
                Rect::new(r.x, mid_y - track_h * 0.5, r.w, track_h),
                track_h * 0.5,
                Color::WHITE.with_alpha(0.22),
            );
            let fill_w = (played_x - r.x).clamp(0.0, r.w);
            if fill_w > 0.5 {
                p.scene.fill(
                    Rect::new(r.x, mid_y - track_h * 0.5, fill_w, track_h),
                    track_h * 0.5,
                    Color::WHITE.with_alpha(0.95),
                );
            }
            let thumb_r = 5.2 + 2.0 * lit;
            p.scene.fill(
                Rect::new(played_x - thumb_r, mid_y - thumb_r, thumb_r * 2.0, thumb_r * 2.0),
                thumb_r,
                Color::WHITE,
            );
            return;
        }

        if mode == 1 {
            // Wavey: smooth continuous flowing sine-wave line from start (0) to current timestamp, flat after
            let unplayed_w = (r.x + r.w - played_x).clamp(0.0, r.w);
            if unplayed_w > 1.0 {
                p.scene.fill(
                    Rect::new(played_x, mid_y - 1.4, unplayed_w, 2.8),
                    1.4,
                    Color::WHITE.with_alpha(0.24),
                );
            }
            let played_w = (played_x - r.x).clamp(0.0, r.w);
            if played_w > 1.0 {
                let amp = (4.2 - 1.4 * lit) * wave;
                let stroke = 3.2 + 0.6 * lit;
                let phase = time * 3.4;
                let step = 1.6_f32;
                let mut x = 0.0_f32;
                while x <= played_w {
                    let start_taper = (x / 10.0).clamp(0.0, 1.0);
                    let end_taper = ((played_w - x) / 14.0).clamp(0.0, 1.0);
                    let y = mid_y + (x * 0.145 - phase).sin() * amp * start_taper * end_taper;
                    p.scene.fill(
                        Rect::new(r.x + x - stroke * 0.5, y - stroke * 0.5, stroke, stroke),
                        stroke * 0.5,
                        Color::WHITE.with_alpha(0.95),
                    );
                    x += step;
                }
            }
            let thumb_h = 13.0 + 4.0 * lit;
            p.scene.fill(
                Rect::new(played_x - 2.0, mid_y - thumb_h * 0.5, 4.0, thumb_h),
                2.0,
                Color::WHITE,
            );
            return;
        }

        // Wavelength: 56 calm acoustic bars with smooth traveling wave from start (0) to current timestamp
        const BARS: usize = 56;
        let slot_w = r.w / BARS as f32;
        let bar_w = (slot_w * 0.54).clamp(2.0, 4.0);
        let max_h = r.h * (0.78 + 0.12 * lit);
        let min_h = 3.5_f32;
        let phase = time * 3.4;

        let mut heights = [0.0_f32; BARS];
        for i in 0..BARS {
            let t = i as f32 / (BARS - 1) as f32;
            let cx = r.x + slot_w * (i as f32 + 0.5);
            let contour = 0.46 + 0.54 * (t * PI).sin().clamp(0.18, 1.0);
            let phrase = 0.70 + 0.30 * (t * PI * 5.0 + 0.7).sin().abs();
            let detail = 0.50 + 0.50 * ((i as f32 * 1.73 + 0.4).sin() * (i as f32 * 0.61 + 1.1).cos()).abs();
            let mut amp = (contour * phrase * detail).clamp(0.20, 1.0);
            if wave > 0.01 && cx < played_x + 18.0 {
                let edge = ((played_x + 14.0 - cx) / 26.0).clamp(0.0, 1.0);
                let smooth_edge = edge * edge * (3.0 - 2.0 * edge);
                let wave_val = 0.74 + 0.26 * ((cx - r.x) * 0.048 - phase).sin();
                amp = (amp * (1.0 + (wave_val - 1.0) * wave * smooth_edge)).clamp(0.16, 1.0);
            }
            if let Some(px) = pointer_x.filter(|_| hover_active) {
                let dp = (cx - px).abs();
                if dp < slot_w * 2.2 {
                    amp = (amp * (1.0 + 0.18 * lit * (1.0 - dp / (slot_w * 2.2)))).clamp(0.20, 1.0);
                }
            }
            heights[i] = min_h + (max_h - min_h) * amp;
        }

        for (i, &h) in heights.iter().enumerate() {
            let cx = r.x + slot_w * (i as f32 + 0.5);
            let bar_rect = Rect::new(cx - bar_w * 0.5, mid_y - h * 0.5, bar_w, h);
            let hovered = pointer_x.is_some_and(|px| hover_active && px > played_x && cx <= px);
            p.scene.fill(bar_rect, bar_w * 0.5, Color::WHITE.with_alpha(if hovered { 0.42 } else { 0.22 }));
        }

        let clip_w = (played_x - r.x).clamp(0.0, r.w);
        if clip_w > 0.5 {
            p.scene.push_clip(Rect::new(r.x, r.y, clip_w, r.h), 0.0);
            for (i, &h) in heights.iter().enumerate() {
                let cx = r.x + slot_w * (i as f32 + 0.5);
                if cx - bar_w * 0.5 > played_x {
                    break;
                }
                let bar_rect = Rect::new(cx - bar_w * 0.5, mid_y - h * 0.5, bar_w, h);
                p.scene.fill(bar_rect, bar_w * 0.5, Color::WHITE.with_alpha(0.95));
            }
            p.scene.pop_clip();
        }

        if lit > 0.05 {
            let pin_h = r.h * 0.96;
            let pin_w = 2.6 + 0.8 * lit;
            p.scene.soft(
                Rect::new(played_x - 6.0, mid_y - pin_h * 0.5, 12.0, pin_h),
                6.0,
                10.0,
                acc.with_alpha(0.35 * lit),
            );
            p.scene.fill(
                Rect::new(played_x - pin_w * 0.5, mid_y - pin_h * 0.5, pin_w, pin_h),
                pin_w * 0.5,
                Color::WHITE.with_alpha(0.88 + 0.12 * lit),
            );
        }
    })
    .w_full()
    .h_full();

    div().id(seek).h(28.0).w_full().child(waveform)
}

// how far in the song is and how long it runs, at either end of the seek line
pub(super) fn time_row<'a>(position: f64, duration: f64) -> El<'a> {
    row()
        .justify_between()
        .child(text(clock(position), font(12.5, Color::WHITE.with_alpha(0.72))))
        .child(text(clock(duration), font(12.5, Color::WHITE.with_alpha(0.72))))
}

// shuffle, previous, play, next and repeat in one row, the shell answers their clicks by id
pub(super) fn transport_row<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    let shuf_btn = mode_pill_button(ui, id("fp-shuffle"), "shuffle", shell.shuffle);
    let rep_btn = mode_pill_button(ui, id("fp-repeat"), "repeat", shell.repeat);

    let prev_id = id("fp-prev");
    let next_id = id("fp-next");
    let play_id = id("fp-play");
    let (went_back, went_on) = (ui.clicked(prev_id), ui.clicked(next_id));
    let prev_glyph = skip_glyph(ui, prev_id, true, went_back, (24.0, 17.0), Color::WHITE);
    let prev = round_button(ui, prev_id, prev_glyph, 44.0);
    let next_glyph = skip_glyph(ui, next_id, false, went_on, (24.0, 17.0), Color::WHITE);
    let next = round_button(ui, next_id, next_glyph, 44.0);
    let play_glyph = play_glyph(ui, play_id, shell.playing(), (20.0, 24.0), Color::WHITE);
    let play = round_button(ui, play_id, play_glyph, 54.0);
    row().justify_center().align_center().gap(18.0).child(shuf_btn).child(prev).child(play).child(next).child(rep_btn)
}

// shuffle and repeat beside prev and next, no disc at rest, a soft disc on hover and a bright icon with a dot when on
pub(super) fn mode_pill_button<'a>(ui: &mut Ui, me: Id, name: &'static str, on: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.08, 0.88);
    let fg = Color::WHITE.with_alpha(if on { 1.0 } else { 0.56 + 0.42 * h });
    row()
        .id(me)
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.11 * h))
        .scale(press)
        .child(icon(name, 17.0, fg))
        .child_if(on, || div().absolute(None, None, Some(3.0), Some(17.0)).size(4.0, 4.0).radius(2.0).bg(Color::WHITE))
}

// a transport glyph on a disc that lights under the pointer and gives under a press
pub(super) fn round_button<'a>(ui: &mut Ui, me: Id, glyph: El<'a>, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.05, 0.90);
    row().id(me).size(size, size).radius(size * 0.5).center().no_shrink().bg(Color::WHITE.with_alpha(0.13 * lit)).scale(press).child(glyph)
}

// real-time 32-bar audio spectrum visualizer driven by the audio engine's 16-band FFT meter
fn draw_audio_visualizer(shell: &Shell, ui: &mut Ui, scene: &mut Scene, rect: Rect, time: f32) {
    let playing = shell.playing();
    let snap = shell.player.meter_snapshot();
    let active_t = ui.flag(id("fp-viz-active"), playing, 0.35);
    if playing || active_t > 0.01 {
        ui.keep_moving();
    }
    let acc = crate::theme::accent();
    let bars = 32usize;
    let gap = 4.0_f32;
    let bar_w = ((rect.w - gap * (bars as f32 - 1.0)) / bars as f32).clamp(3.0, 12.0);
    let total_w = bar_w * bars as f32 + gap * (bars as f32 - 1.0);
    let start_x = rect.x + (rect.w - total_w) * 0.5;

    for i in 0..bars {
        // interpolate smoothly across the 16 spectrum bands (symmetrical studio balance)
        let pos = (i as f32 / (bars - 1) as f32) * 15.0;
        let idx = (pos.floor() as usize).min(14);
        let frac = pos - idx as f32;
        let raw = snap.bands[idx] * (1.0 - frac) + snap.bands[idx + 1] * frac;
        // smooth curve so quiet passages still breathe gracefully and loud peaks feel punchy
        let shaped = (raw.clamp(0.0, 1.0).powf(0.65) * 1.15).clamp(0.0, 1.0);
        let idle_ripple = 0.06 + 0.03 * (time * 2.4 + i as f32 * 0.35).sin().abs();
        let target = if playing { shaped.max(idle_ripple) } else { 0.04 } * active_t.max(0.15);
        let level = ui.anim(sub(id("fp-viz-bar"), i as u64), target, 0.08, Curve::Ease);

        let bh = (level * rect.h).clamp(3.0, rect.h);
        let bx = start_x + i as f32 * (bar_w + gap);
        let by = rect.bottom() - bh;
        let bar_rect = Rect::new(bx, by, bar_w, bh);

        if level > 0.42 {
            scene.soft(
                bar_rect.outset(4.0),
                bar_w * 0.5 + 3.0,
                14.0,
                acc.with_alpha((level - 0.35) * 0.28),
            );
        }
        scene.fill(
            bar_rect,
            bar_w * 0.5,
            Fill::Linear {
                from: (bx, rect.bottom()),
                to: (bx, by),
                start: acc.with_alpha(0.32 + 0.45 * level),
                end: Color::WHITE.with_alpha(0.55 + 0.40 * level),
            },
        );
    }
}

// horizontal Cadenza utility dock anchored in the bottom right (volume, visualizer, speed & vibe, sound lab, lyrics source, more, queue)
fn corner_buttons<'a>(shell: &Shell, ui: &mut Ui, speaker: Option<El<'a>>) -> El<'a> {
    let more = id("fp-more");
    let queue = id("fp-queue");
    let source = id("fp-lyrics-src");
    let viz = id("fp-viz-toggle");
    let lab = id("fp-audio-lab");
    let speed = id("fp-speed-vibe");
    let viz_on = super::settings_prefs::visualizer_enabled(&shell.settings);
    let speed_active = (super::settings_prefs::playback_speed(&shell.settings) - 1.0).abs() > 0.005;
    let lab_active = super::settings_prefs::build_eq_settings(&shell.settings).enabled
        || super::settings_prefs::build_fx_settings(&shell.settings).reverb.enabled;
    let lab_open = shell.settings_ui.open && shell.settings_ui.category == super::settings_prefs::Category::AudioLab;
    let acc = crate::theme::accent();

    let tool_btn = |ui: &mut Ui, me: Id, name: &'static str, open_now: bool, dot: bool| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.06, 0.92);
        row()
            .id(me)
            .size(36.0, 36.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.10 * lit))
            .scale(press)
            .child(icon(name, 16.0, if open_now { acc } else { Color::WHITE.with_alpha(0.76 + 0.24 * lit) }))
            .child_if(dot && !open_now, || {
                div()
                    .absolute(Some(6.0), Some(6.0), None, None)
                    .size(4.5, 4.5)
                    .radius(2.25)
                    .bg(acc)
            })
    };

    let sleep_badge = shell.sleep_timer.badge();
    let sleep_id = id("fp-sleep-badge");
    let sleep_lit = hover(ui, sleep_id);

    let mut dock_row = row().gap(4.0).align_center();
    if let Some(speaker) = speaker {
        dock_row = dock_row
            .child(speaker)
            .child(div().w(1.0).h(18.0).margin(0.0, 4.0, 0.0, 4.0).bg(Color::WHITE.with_alpha(0.12)));
    }
    dock_row = dock_row
        .child(tool_btn(ui, id("fp-zen-lyrics"), "expand", shell.zen_lyrics, false))
        .child(tool_btn(ui, id("fp-mini-player"), "winRestore", shell.mini_player, false))
        .child(tool_btn(ui, viz, "chart", viz_on, false))
        .child(tool_btn(ui, speed, "sparkles", shell.speed_menu.is_some(), speed_active))
        .child(tool_btn(ui, lab, "settings", lab_open, lab_active))
        .child(tool_btn(ui, source, "lyrics", shell.lyrics_menu.is_some(), false))
        .child(tool_btn(ui, more, "more", shell.sheet.is_open(), false))
        .child(tool_btn(ui, queue, "queue", shell.queue_open, false));

    let mut wrap = col()
        .w_full()
        .h_full()
        .justify_end()
        .align_end()
        .gap(8.0);
    if let Some(badge) = sleep_badge {
        wrap = wrap.child(
            row()
                .id(sleep_id)
                .h(28.0)
                .px(11.0)
                .gap(6.0)
                .radius(9.0)
                .align_center()
                .bg(Color::rgba(0.08, 0.10, 0.14, 0.80).lerp(Color::WHITE, 0.10 * sleep_lit))
                .stroke(1.0, Color::WHITE.with_alpha(0.12))
                .child(icon("clock", 12.5, acc))
                .child(text(badge, bold(11.5, Color::WHITE))),
        );
    }
    wrap.child(dock_row)
}

// animated hollow -> filled heart button with smooth spring pop & fill transition
pub(super) fn like_heart_button<'a>(ui: &mut Ui, me: Id, liked: bool, size: f32, radius: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.06, 0.88);
    let fill = ui.flag(sub(me, 11), liked, 0.28);
    let pop = 1.0 + 0.30 * (fill * (1.0 - fill) * 4.0);
    let heart_col = Color::hex(0xf43f5e);
    let glyph_sz = (size * 0.46).clamp(14.0, 18.0);
    let inner = div()
        .size(glyph_sz, glyph_sz)
        .scale(pop)
        .child(
            div()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .opacity((1.0 - fill * 0.85).clamp(0.0, 1.0))
                .child(icon("heart", glyph_sz, Color::WHITE.with_alpha(0.70 + 0.30 * lit))),
        )
        .child_if(fill > 0.01, || {
            div()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .opacity(fill)
                .scale(0.35 + 0.65 * fill)
                .child(icon("heartFilled", glyph_sz, heart_col))
        });
    row()
        .id(me)
        .size(size, size)
        .radius(radius)
        .center()
        .no_shrink()
        .bg(if fill > 0.05 {
            heart_col.with_alpha(0.14 * fill + 0.08 * lit)
        } else {
            Color::WHITE.with_alpha(0.09 * lit)
        })
        .scale(press)
        .child(inner)
}

// seconds the way the player shows them, like 3 07
pub(super) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
