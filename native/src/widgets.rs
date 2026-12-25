// the small pieces every screen shares, like button feel, icon buttons, toggle switches, sliders and text fields

use crate::gfx::Color;
use crate::theme::{font, ACCENT, HOVER, TEXT};
use crate::ui::{div, icon, row, sub, text, Curve, El, Id, Ui};

// crisp console-detent button response
pub fn bounce(ui: &mut Ui, me: Id, hover: f32, press: f32) -> f32 {
    let target = if ui.pressed(me) {
        press.max(0.95)
    } else if ui.hovered(me) {
        hover.min(1.03)
    } else {
        1.0
    };
    ui.anim(sub(me, 1), target, 0.16, Curve::Ease)
}

// 0 to 1 as the pointer comes onto the box, over a quick hover fade
pub fn hover(ui: &mut Ui, me: Id) -> f32 {
    let on = ui.hovered(me);
    ui.anim(sub(me, 2), if on { 1.0 } else { 0.0 }, HOVER, Curve::Ease)
}

// a round icon button, dim at rest and white under the pointer with a faint disc (or crystal glass bubble in Liquid Glass mode)
pub fn icon_button<'a>(ui: &mut Ui, me: Id, name: &'static str, glyph: (f32, f32), size: f32, rest: f32) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let liquid = crate::theme::is_liquid_glass();
    let mut btn = row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(if liquid {
            Color::WHITE.with_alpha(0.08 + 0.14 * h)
        } else {
            Color::WHITE.with_alpha(0.11 * h)
        })
        .scale(press)
        .child(icon(name, glyph.0, Color::WHITE.with_alpha(rest + (1.0 - rest) * h)).size(glyph.0, glyph.1));
    if liquid {
        btn = btn.stroke(1.0, Color::WHITE.with_alpha(0.18 + 0.20 * h));
    }
    btn
}

// sleek studio toggle switch, 44 by 26, snapping cleanly to warm amber (or frosted liquid glass rim) when active
pub fn toggle_switch<'a>(ui: &mut Ui, me: Id, on: bool) -> El<'a> {
    let t = ui.flag(sub(me, 10), on, 0.18);
    let liquid = crate::theme::is_liquid_glass();
    let acc = crate::theme::accent();
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let track = if liquid {
        Color::rgba(
            lerp(1.0, acc.r),
            lerp(1.0, acc.g),
            lerp(1.0, acc.b),
            lerp(0.14, 0.78),
        )
    } else {
        Color::rgba(
            lerp(42.0 / 255.0, acc.r),
            lerp(48.0 / 255.0, acc.g),
            lerp(62.0 / 255.0, acc.b),
            1.0,
        )
    };
    let knob = if liquid {
        Color::rgba(1.0, 1.0, 1.0, 0.96)
    } else {
        Color::rgba(
            lerp(0.96, 13.0 / 255.0),
            lerp(0.97, 15.0 / 255.0),
            lerp(0.99, 20.0 / 255.0),
            1.0,
        )
    };
    let thumb = div()
        .size(20.0, 20.0)
        .radius(10.0)
        .bg(knob)
        .shadow(1.0, 3.0, Color::BLACK.with_alpha(0.32))
        .absolute(Some(3.0), None, None, Some(3.0 + 18.0 * t));
    let mut wrap = div().size(44.0, 26.0).radius(13.0).no_shrink().bg(track).child(thumb);
    if liquid {
        wrap = wrap.stroke(1.0, Color::WHITE.with_alpha(0.26 + 0.14 * t));
    }
    wrap
}

// a horizontal slider that gives back its element, plus the new value while it's dragged, touched, or clicked
pub fn slider<'a>(ui: &mut Ui, me: Id, value: f32, min: f32, max: f32, step: f32) -> (El<'a>, Option<f32>) {
    let mut updated = None;
    let span = (max - min).max(1e-6);
    const PAD: f32 = 9.0;
    let touch_hit = ui.input.touching
        && ui.rect(me).is_some_and(|r| ui.input.pointer.is_some_and(|(px, py)| r.outset(10.0).contains(px, py)));
    if ui.dragging(me) || ui.clicked(me) || touch_hit {
        if let (Some(r), Some((px, _))) = (ui.rect(me), ui.input.pointer) {
            let frac = ((px - (r.x + PAD)) / (r.w - PAD * 2.0).max(1.0)).clamp(0.0, 1.0);
            let mut v = min + frac * span;
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            v = v.clamp(min, max);
            if (v - value).abs() > 1e-4 {
                updated = Some(v);
            }
        }
    }
    let shown = updated.unwrap_or(value);
    let frac = ((shown - min) / span).clamp(0.0, 1.0);
    let h = hover(ui, me);
    let active = if ui.dragging(me) || touch_hit { 1.0 } else { h };
    let acc = crate::theme::accent();
    let thumb_r = 8.0 + 1.0 * active;

    let face = crate::ui::paint(move |p, r| {
        let left = r.x + PAD;
        let usable_w = (r.w - PAD * 2.0).max(1.0);
        let cy = r.y + r.h * 0.5;
        let track_h = 4.0;
        let thumb_cx = left + frac * usable_w;

        // Track background (runs strictly between min and max thumb centers so the dot sits flush at both edges)
        p.scene.fill(
            crate::gfx::Rect::new(left, cy - track_h * 0.5, usable_w, track_h),
            track_h * 0.5,
            Color::WHITE.with_alpha(0.16),
        );
        // Active filled portion up to thumb center
        let fill_w = (thumb_cx - left).max(0.0);
        if fill_w > 0.5 {
            p.scene.fill(
                crate::gfx::Rect::new(left, cy - track_h * 0.5, fill_w, track_h),
                track_h * 0.5,
                acc,
            );
        }
        // Soft drop shadow + crisp white circular thumb
        p.scene.soft(
            crate::gfx::Rect::new(thumb_cx - thumb_r - 2.0, cy - thumb_r - 1.0, (thumb_r + 2.0) * 2.0, (thumb_r + 2.0) * 2.0),
            thumb_r + 2.0,
            5.0,
            Color::BLACK.with_alpha(0.42),
        );
        p.scene.fill(
            crate::gfx::Rect::new(thumb_cx - thumb_r, cy - thumb_r, thumb_r * 2.0, thumb_r * 2.0),
            thumb_r,
            Color::WHITE,
        );
    })
    .w_full()
    .h_full();

    let el = div().id(me).w_full().h(24.0).child(face);
    (el, updated)
}

#[derive(Clone, Copy)]
pub struct TextFieldOpts<'a> {
    pub placeholder: &'a str,
    pub max_len: usize,
    pub digits_only: bool,
    pub font_size: f32,
    pub height: f32,
    pub radius: f32,
    pub px: f32,
    pub icon_size: f32,
    pub border: bool,
    pub tracking: f32,
    pub icon: Option<&'static str>,
    pub clearable: bool,
    pub bg: Option<Color>,
}

impl<'a> Default for TextFieldOpts<'a> {
    fn default() -> Self {
        Self {
            placeholder: "",
            max_len: 80,
            digits_only: false,
            font_size: 13.5,
            height: 40.0,
            radius: 20.0,
            px: 14.0,
            icon_size: 14.0,
            border: true,
            tracking: -0.02,
            icon: None,
            clearable: false,
            bg: None,
        }
    }
}

// a one line pill shaped text field
pub fn text_field<'a>(ui: &mut Ui, me: Id, value: &mut String, opts: TextFieldOpts<'_>) -> (El<'a>, bool, bool) {
    let clear_id = sub(me, 77);
    let paste_id = sub(me, 78);
    let mut cleared = false;
    let mut pasted = false;
    if opts.clearable && ui.clicked(clear_id) {
        value.clear();
        ui.focus(me);
        cleared = true;
    }
    if crate::system::MOBILE && ui.clicked(paste_id) {
        if let Some(clip) = crate::system::paste_text() {
            let clean: String = clip
                .chars()
                .filter(|c| !c.is_control() && (!opts.digits_only || c.is_ascii_digit()))
                .collect();
            if !clean.is_empty() {
                let rem = opts.max_len.saturating_sub(value.chars().count());
                if rem > 0 {
                    value.extend(clean.chars().take(rem));
                    pasted = true;
                }
            }
        }
        ui.focus(me);
    }
    let (edited, submitted) = ui.edit_text(me, value, opts.max_len, opts.digits_only);
    let focused = ui.is_focused(me);
    let focus_t = ui.flag(sub(me, 11), focused, 0.18);
    let selected = ui.text_is_selected(me);
    let h = hover(ui, me);
    let bg = match opts.bg {
        Some(c) => Color::rgba(
            (c.r + 0.04 * focus_t + 0.02 * h * (1.0 - focus_t)).min(1.0),
            (c.g + 0.04 * focus_t + 0.02 * h * (1.0 - focus_t)).min(1.0),
            (c.b + 0.04 * focus_t + 0.02 * h * (1.0 - focus_t)).min(1.0),
            (c.a + 0.05 * focus_t + 0.025 * h * (1.0 - focus_t)).min(1.0),
        ),
        None => Color::WHITE.with_alpha(0.10 + 0.03 * h * (1.0 - focus_t) + 0.05 * focus_t),
    };
    let caret_on = focused && ((ui.time() * 2.0) as i32 % 2 == 0);
    let content = if value.is_empty() {
        let placeholder = crate::i18n::tr(opts.placeholder.into());
        let label = if caret_on { format!("|{placeholder}") } else { placeholder.into_owned() };
        text(label, font(opts.font_size, Color::WHITE.with_alpha(0.42 + 0.08 * focus_t)).tracking(0.0).lines(1))
    } else {
        let shown = if caret_on && !selected {
            format!("{value}|")
        } else {
            value.clone()
        };
        let content = text(
            shown,
            font(opts.font_size, TEXT).tracking(opts.tracking).lines(1),
        );
        if selected {
            content.bg(ACCENT.with_alpha(0.55)).radius(2.0)
        } else {
            content
        }
    };
    let mut field = row()
        .id(me)
        .w_full()
        .h(opts.height)
        .radius(opts.radius)
        .px(opts.px)
        .gap(10.0)
        .align_center();
    if crate::theme::is_liquid_glass() {
        field = field
            .glass(44.0, 2.1)
            .bg(Color::rgba(1.0, 1.0, 1.0, 0.08 + 0.04 * h + 0.05 * focus_t))
            .stroke(1.1, Color::WHITE.with_alpha(0.24 + 0.24 * focus_t + 0.08 * h))
            .clip();
    } else {
        field = field.bg(bg);
        if opts.border {
            field = field.stroke(1.0, Color::WHITE.with_alpha(0.22 * focus_t));
        }
    }
    if let Some(ic) = opts.icon {
        field = field.child(icon(ic, opts.icon_size, Color::WHITE.with_alpha(0.52 + 0.22 * focus_t)));
    }
    field = field.child(div().grow(1.0).min_w(0.0).child(content));
    if crate::system::MOBILE && focused {
        let ph = hover(ui, paste_id);
        let paste_pill = row()
            .id(paste_id)
            .h((opts.height - 12.0).clamp(24.0, 28.0))
            .px(9.0)
            .radius(8.0)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.12 + 0.08 * ph))
            .stroke(1.0, Color::WHITE.with_alpha(0.14))
            .child(text("Paste", crate::theme::bold(11.5, TEXT)));
        field = field.child(paste_pill);
    }
    if opts.clearable && !value.is_empty() {
        field = field.child(icon_button(ui, clear_id, "close", (11.0, 11.0), 22.0, 0.7));
    }
    (field, edited || cleared || pasted, submitted)
}
