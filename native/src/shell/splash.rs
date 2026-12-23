// Cadenza cinematic boot splash: horizontal light-horizon ignition, symmetrical kinetic acoustic light-bars, frosted glass emblem badge with additive glow, live loading rail, and smooth zoom-through reveal.

use super::Shell;
use crate::gfx::{Color, Fill, Glow, Layer, Rect, Scene, TextSystem};
use crate::pages::home::Feed;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, paint, row, text, Curve, Painter, Ui};

const MIN_SHOW_SECS: f32 = 1.90;
const MAX_WAIT_SECS: f32 = 4.20;
const FADE_OUT_SECS: f32 = 0.54;

#[derive(Default)]
pub(crate) struct SplashState {
    started_at: Option<f32>,
    exit_at: Option<f32>,
    done: bool,
    smooth_progress: f32,
}

impl SplashState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active(&self) -> bool {
        !self.done
    }

    /// Returns 0.0 while splash covers the screen, ramping 0.0 -> 1.0 during reveal, and 1.0 once finished.
    pub fn reveal_progress(&self, time: f32) -> f32 {
        if self.done {
            return 1.0;
        }
        match self.exit_at {
            Some(ex) => Curve::FastOutSlowIn.at(((time - ex) / FADE_OUT_SECS).clamp(0.0, 1.0)),
            None => 0.0,
        }
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    if shell.splash.done {
        return;
    }
    // Skip boot splash cleanly if First-Run Welcome Setup is active or in headless snapshots
    if shell.onboarding.covers_app() || shell.full_progress.is_some() || shell.route_progress.is_some() {
        shell.splash.done = true;
        return;
    }

    let start = *shell.splash.started_at.get_or_insert(time);
    let elapsed = (time - start).max(0.0);

    // Real startup readiness milestones
    let settings_ready = shell.settings_loaded;
    let lib_ready = shell.library_empty.is_some();
    let feed_ready = !matches!(shell.home.feed, Feed::Loading);

    let target_progress = if feed_ready && lib_ready && settings_ready {
        1.0
    } else if lib_ready && settings_ready {
        0.78
    } else if settings_ready {
        0.46
    } else {
        0.22
    };
    let dt = ui.dt().clamp(0.001, 0.05);
    shell.splash.smooth_progress += (target_progress - shell.splash.smooth_progress) * (dt * 6.5).min(1.0);

    let all_ready = settings_ready && lib_ready && feed_ready;
    let user_skip = elapsed > 0.72 && ui.clicked(id("cadenza-splash"));
    if shell.splash.exit_at.is_none() && ((all_ready && elapsed >= MIN_SHOW_SECS) || elapsed >= MAX_WAIT_SECS || user_skip) {
        shell.splash.exit_at = Some(time);
        shell.splash.smooth_progress = 1.0;
    }

    let exit_t = match shell.splash.exit_at {
        Some(ex) => ((time - ex) / FADE_OUT_SECS).clamp(0.0, 1.0),
        None => 0.0,
    };
    if exit_t >= 0.999 {
        shell.splash.done = true;
        return;
    }

    ui.keep_moving();

    let exit_e = Curve::FastOutSlowIn.at(exit_t);
    let master_alpha = (1.0 - exit_e).clamp(0.0, 1.0);
    let master_scale = 1.0 + 0.08 * exit_e;

    let acc = crate::theme::accent();
    let full = Rect::new(0.0, 0.0, w, h);

    // Choreography curves
    let beam_in = Curve::FastOutSlowIn.at((elapsed / 0.58).clamp(0.0, 1.0));
    let bars_in = Curve::FastOutSlowIn.at(((elapsed - 0.14) / 0.72).clamp(0.0, 1.0));
    let badge_in = Curve::Ios.at(((elapsed - 0.12) / 0.62).clamp(0.0, 1.0));
    let sheen_t = ((elapsed - 0.58) / 0.72).clamp(0.0, 1.0);
    let word_in = Curve::FastOutSlowIn.at(((elapsed - 0.42) / 0.52).clamp(0.0, 1.0));
    let rail_in = Curve::FastOutSlowIn.at(((elapsed - 0.66) / 0.45).clamp(0.0, 1.0));

    let status_text = if shell.splash.exit_at.is_some() || all_ready {
        "Ready"
    } else if !settings_ready {
        "Starting audio engine..."
    } else if !lib_ready {
        "Loading library..."
    } else {
        "Preparing your feed..."
    };

    let progress = shell.splash.smooth_progress.clamp(0.0, 1.0);

    // 1. Studio obsidian backdrop, volumetric horizon beam, and symmetrical acoustic light-bar soundstage
    let bg_paint = paint(move |p: &mut Painter<'_>, r: Rect| {
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.44;

        // Deep layered obsidian canvas
        p.scene.fill(
            r,
            0.0,
            Fill::Linear {
                from: (r.x, r.y),
                to: (r.x, r.y + r.h),
                start: Color::hex(0x090c14).with_alpha(master_alpha),
                end: Color::hex(0x05070b).with_alpha(master_alpha),
            },
        );

        // Wide elliptical soundstage aura along the horizon
        let aura_rx = (r.w * 0.40).clamp(260.0, 480.0) * (0.65 + 0.35 * beam_in) * (1.0 + 0.18 * exit_e);
        let aura_ry = (r.h * 0.24).clamp(120.0, 210.0) * (0.70 + 0.30 * beam_in);
        p.scene.fill(
            Rect::new(cx - aura_rx, cy - aura_ry, aura_rx * 2.0, aura_ry * 2.0),
            aura_ry,
            Fill::Radial {
                center: (cx, cy),
                radius: (aura_rx, aura_ry),
                inner: acc.with_alpha(0.22 * beam_in * master_alpha),
                outer: Color::TRANSPARENT,
                eased: true,
            },
        );

        // Crisp inner core spotlight behind the glass emblem
        let core_r = 128.0 * (0.75 + 0.25 * badge_in);
        p.scene.fill(
            Rect::new(cx - core_r, cy - core_r, core_r * 2.0, core_r * 2.0),
            core_r,
            Fill::Radial {
                center: (cx, cy),
                radius: (core_r, core_r),
                inner: acc.lerp(Color::WHITE, 0.35).with_alpha(0.24 * badge_in * master_alpha),
                outer: Color::TRANSPARENT,
                eased: true,
            },
        );

        // Razor-thin luminous horizon beam slicing outward from center
        let half_beam = (r.w * 0.34).clamp(210.0, 380.0) * beam_in * (1.0 + 0.35 * exit_e);
        if half_beam > 2.0 {
            let beam_alpha = (0.72 * beam_in * (1.0 - 0.35 * exit_e)).clamp(0.0, 1.0) * master_alpha;
            let beam_mid = acc.lerp(Color::WHITE, 0.55).with_alpha(beam_alpha);
            // Soft outer halo ribbon
            p.scene.fill(
                Rect::new(cx - half_beam, cy - 3.0, half_beam, 6.0),
                0.0,
                Fill::Linear {
                    from: (cx - half_beam, cy),
                    to: (cx, cy),
                    start: Color::TRANSPARENT,
                    end: acc.with_alpha(0.22 * beam_alpha),
                },
            );
            p.scene.fill(
                Rect::new(cx, cy - 3.0, half_beam, 6.0),
                0.0,
                Fill::Linear {
                    from: (cx, cy),
                    to: (cx + half_beam, cy),
                    start: acc.with_alpha(0.22 * beam_alpha),
                    end: Color::TRANSPARENT,
                },
            );
            // Crisp 1.5px core filament
            p.scene.fill(
                Rect::new(cx - half_beam, cy - 0.75, half_beam, 1.5),
                0.0,
                Fill::Linear {
                    from: (cx - half_beam, cy),
                    to: (cx, cy),
                    start: Color::TRANSPARENT,
                    end: beam_mid,
                },
            );
            p.scene.fill(
                Rect::new(cx, cy - 0.75, half_beam, 1.5),
                0.0,
                Fill::Linear {
                    from: (cx, cy),
                    to: (cx + half_beam, cy),
                    start: beam_mid,
                    end: Color::TRANSPARENT,
                },
            );
        }

        // Symmetrical kinetic acoustic light-bars flanking the emblem (ZERO dots — pure crisp vertical soundwave slats)
        let per_side: usize = 18;
        let bar_w: f32 = 3.2;
        let bar_step: f32 = 10.5;
        let inner_gap: f32 = 66.0; // starts cleanly outside the frosted emblem badge
        for i in 0..per_side {
            let fi = i as f32;
            let norm = fi / (per_side as f32 - 1.0);
            // Stagger outward from center
            let delay = norm * 0.42;
            let local_in = Curve::FastOutSlowIn.at(((bars_in - delay) / (1.0 - delay).max(0.1)).clamp(0.0, 1.0));
            if local_in <= 0.005 {
                continue;
            }
            // Harmonic traveling chord wave with smooth Gaussian falloff
            let envelope = (-norm * norm * 3.4).exp();
            let wave_a = (elapsed * 3.8 - fi * 0.44).sin() * 0.5 + 0.5;
            let wave_b = (elapsed * 2.1 + fi * 0.27).cos() * 0.5 + 0.5;
            let amp = (0.32 + 0.68 * (wave_a * 0.65 + wave_b * 0.35)) * envelope;
            let bar_h = (10.0 + amp * 68.0) * local_in;
            let offset_x = inner_gap + fi * bar_step + 14.0 * exit_e * (0.4 + norm);

            let bar_alpha = ((0.82 - norm * 0.64) * local_in * master_alpha).clamp(0.0, 0.85);
            let tip_col = acc.with_alpha(bar_alpha * 0.20);
            let core_col = acc.lerp(Color::WHITE, 0.32 * envelope).with_alpha(bar_alpha);

            for sign in [-1.0_f32, 1.0_f32] {
                let bx = cx + sign * offset_x - bar_w * 0.5;
                let half_h = bar_h * 0.5;
                // Upper half (bright core -> luminous tip)
                p.scene.fill(
                    Rect::new(bx, cy - half_h, bar_w, half_h + 0.5),
                    bar_w * 0.5,
                    Fill::Linear {
                        from: (bx, cy - half_h),
                        to: (bx, cy),
                        start: tip_col,
                        end: core_col,
                    },
                );
                // Lower mirror half (bright core -> luminous tip)
                p.scene.fill(
                    Rect::new(bx, cy - 0.5, bar_w, half_h + 0.5),
                    bar_w * 0.5,
                    Fill::Linear {
                        from: (bx, cy),
                        to: (bx, cy + half_h),
                        start: core_col,
                        end: tip_col,
                    },
                );
            }
        }
    })
    .w_full()
    .h_full();

    // 2. Frosted dark glass emblem squircle with specular sheen sweep + GPU additive-glow Cadenza icon
    let badge_sheen = paint(move |p: &mut Painter<'_>, r: Rect| {
        // Crisp top-rim specular glint fading out toward both corners
        let mid_x = r.x + r.w * 0.5;
        let rim_w = (r.w * 0.5 - 12.0).max(0.0);
        if rim_w > 1.0 {
            p.scene.fill(
                Rect::new(r.x + 12.0, r.y + 1.0, rim_w, 1.4),
                0.7,
                Fill::Linear {
                    from: (r.x + 12.0, r.y),
                    to: (mid_x, r.y),
                    start: Color::TRANSPARENT,
                    end: Color::WHITE.with_alpha(0.42),
                },
            );
            p.scene.fill(
                Rect::new(mid_x, r.y + 1.0, rim_w, 1.4),
                0.7,
                Fill::Linear {
                    from: (mid_x, r.y),
                    to: (r.x + r.w - 12.0, r.y),
                    start: Color::WHITE.with_alpha(0.42),
                    end: Color::TRANSPARENT,
                },
            );
        }
        // Subtle top-half inner glass sheen
        p.scene.fill(
            Rect::new(r.x, r.y, r.w, r.h * 0.48),
            24.0,
            Fill::Linear {
                from: (r.x, r.y),
                to: (r.x, r.y + r.h * 0.48),
                start: Color::WHITE.with_alpha(0.08),
                end: Color::TRANSPARENT,
            },
        );
        // Single sleek glass reflection glide across the emblem face
        if sheen_t > 0.001 && sheen_t < 0.999 {
            let sweep_x = r.x - 42.0 + (r.w + 84.0) * Curve::FastOutSlowIn.at(sheen_t);
            let sweep_alpha = (sheen_t * std::f32::consts::PI).sin() * 0.22;
            p.scene.fill(
                Rect::new(sweep_x, r.y, 38.0, r.h),
                0.0,
                Fill::Linear {
                    from: (sweep_x, r.y),
                    to: (sweep_x + 38.0, r.y + 18.0),
                    start: Color::TRANSPARENT,
                    end: Color::WHITE.with_alpha(sweep_alpha),
                },
            );
        }
    })
    .w_full()
    .h_full();

    let emblem_badge = div()
        .size(96.0, 96.0)
        .radius(26.0)
        .bg_vertical(Color::hex(0x141926).with_alpha(0.94), Color::hex(0x0b0e17).with_alpha(0.96))
        .stroke(1.25, Color::WHITE.lerp(acc, 0.42).with_alpha(0.32))
        .shadow(16.0, 36.0, Color::BLACK.with_alpha(0.62))
        .clip()
        .opacity(badge_in)
        .scale(0.76 + 0.24 * badge_in)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(badge_sheen))
        .child(
            row()
                .w_full()
                .h_full()
                .center()
                .layer(Layer::new(Rect::new(0.0, 0.0, 0.0, 0.0)).glow(Glow::add(acc.with_alpha(0.62), 14.0)))
                .child(icon("cadenza", 50.0, Color::WHITE)),
        );

    // 3. Custom luminous progress rail with gradient fill and leading light flare
    let bar_w = 220.0_f32;
    let progress_rail = paint(move |p: &mut Painter<'_>, r: Rect| {
        let track_y = r.y + (r.h - 3.5) * 0.5;
        // Frosted track
        p.scene.fill(Rect::new(r.x, track_y, r.w, 3.5), 2.0, Color::WHITE.with_alpha(0.09));
        let fill_w = (r.w * progress).clamp(10.0, r.w);
        // Gradient luminous fill
        p.scene.fill(
            Rect::new(r.x, track_y, fill_w, 3.5),
            2.0,
            Fill::Linear {
                from: (r.x, track_y),
                to: (r.x + fill_w, track_y),
                start: acc.with_alpha(0.55),
                end: acc.lerp(Color::WHITE, 0.45),
            },
        );
        // Leading edge light flare
        let tip_x = r.x + fill_w;
        let tip_y = track_y + 1.75;
        p.scene.fill(
            Rect::new(tip_x - 14.0, tip_y - 9.0, 28.0, 18.0),
            9.0,
            Fill::Radial {
                center: (tip_x, tip_y),
                radius: (14.0, 9.0),
                inner: Color::WHITE.lerp(acc, 0.30).with_alpha(0.75),
                outer: Color::TRANSPARENT,
                eased: true,
            },
        );
    })
    .w(bar_w)
    .h(18.0);

    // Align the emblem dead-center on cy (44% of screen height), with wordmark & rail sitting cleanly beneath
    let badge_top = (h * 0.44 - 48.0).max(24.0);
    let center_ui = col()
        .w_full()
        .h_full()
        .align_center()
        .pad(badge_top, 0.0, 0.0, 0.0)
        .opacity(master_alpha)
        .pivot(0.5, 0.44)
        .scale(master_scale)
        .child(emblem_badge)
        .child(
            text("CADENZA", bold(24.0, TEXT).tracking(0.30))
                .margin(28.0, 0.0, 0.0, 0.0)
                .opacity(word_in)
                .offset(0.0, 10.0 * (1.0 - word_in)),
        )
        .child(
            col()
                .align_center()
                .gap(4.0)
                .margin(18.0, 0.0, 0.0, 0.0)
                .opacity(rail_in)
                .child(progress_rail)
                .child(text(status_text, font(11.5, TEXT_SECONDARY).tracking(0.05))),
        );

    let layer = div()
        .id(id("cadenza-splash"))
        .w_full()
        .h_full()
        .child(bg_paint)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(center_ui));

    ui.render(scene, text_system, layer, full);
}
