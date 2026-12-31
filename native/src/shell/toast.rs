// the error toast & glowing achievement badge unlock toast at the foot of the page

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, row, text, Ui};
use crate::widgets::icon_button;

// auto-dismiss regular notifiers after 3 seconds and badge unlock achievements after 4.5 seconds
pub(crate) const SHOWN_FOR: f32 = 3.0;
pub(crate) const BADGE_SHOWN_FOR: f32 = 4.5;

#[derive(Clone, Debug)]
pub(crate) enum ToastKind {
    Message(String),
    Badge {
        title: String,
        desc: String,
        glyph: &'static str,
        hex: u32,
        tier: &'static str,
    },
}

pub(crate) fn shown_for(kind: &ToastKind) -> f32 {
    match kind {
        ToastKind::Message(_) => SHOWN_FOR,
        ToastKind::Badge { .. } => BADGE_SHOWN_FOR,
    }
}

impl Shell {
    // toasts are the app's own words, so their formatted lines read in the app's language too
    pub(crate) fn toast(&mut self, message: String) {
        self.toast = Some((ToastKind::Message(crate::i18n::tr(message.into()).into_owned()), None));
    }

    // glowing achievement toast shown whenever a new Cadenza Badge unlocks
    pub(crate) fn toast_badge(&mut self, title: String, desc: String, glyph: &'static str, hex: u32, tier: &'static str) {
        let item = ToastKind::Badge { title, desc, glyph, hex, tier };
        if matches!(self.toast.as_ref().map(|(k, _)| k), Some(ToastKind::Badge { .. })) {
            self.badge_toast_queue.push_back(item);
        } else {
            self.toast = Some((item, None));
        }
    }
}

// foot is where whatever floats at the bottom of the page begins, and the toast sits just above it
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, foot: f32, now: f32) {
    if ui.clicked(id("toast-close")) {
        shell.toast = shell.badge_toast_queue.pop_front().map(|k| (k, None));
    }
    // the clock starts the first frame it's seen, so a message raised between frames still gets its full duration
    let mut progress = 0.0_f32;
    let mut expired = false;
    if let Some((kind, shown)) = &mut shell.toast {
        let dur = shown_for(kind);
        let since = *shown.get_or_insert(now);
        let elapsed = (now - since).max(0.0);
        progress = (elapsed / dur).clamp(0.0, 1.0);
        if elapsed >= dur {
            expired = true;
        } else {
            ui.keep_moving();
        }
    }
    if expired {
        shell.toast = shell.badge_toast_queue.pop_front().map(|k| (k, None));
    }
    let on = ui.flag(id("toast"), shell.toast.is_some(), 0.28);
    let Some((kind, _)) = shell.toast.as_ref().filter(|_| on > 0.001) else { return };
    let acc = crate::theme::accent();
    let liquid = crate::theme::is_liquid_glass();
    let (blur, sat, tint, rim_w, rim_c) = if liquid {
        (crate::theme::liquid_blur(), crate::theme::liquid_sat(), crate::theme::liquid_tint(), 1.0, crate::theme::liquid_rim())
    } else {
        (GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, 0.75, Color::WHITE.with_alpha(0.08))
    };

    match kind {
        ToastKind::Message(message) => {
            let warn = row().size(20.0, 20.0).radius(7.0).center().no_shrink().bg(Color::hex(0xff453a)).child(text("!", bold(12.0, TEXT)));
            let timer_bar = div()
                .absolute(None, Some(0.0), Some(0.0), Some(0.0))
                .h(3.0)
                .bg(Color::WHITE.with_alpha(0.10))
                .child(
                    div()
                        .absolute(Some(0.0), None, Some(0.0), Some(0.0))
                        .w_pct(progress)
                        .bg(acc.with_alpha(0.95)),
                );
            let pill = div()
                .radius(13.0)
                .max_w(560.0)
                .glass(blur, sat)
                .bg(tint)
                .stroke(rim_w, rim_c)
                .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.48))
                .clip()
                .opacity(on)
                .offset(0.0, 14.0 * (1.0 - on))
                .child(
                    row()
                        .gap(10.0)
                        .pad(9.0, 10.0, 11.0, 12.0)
                        .align_center()
                        .child(warn)
                        .child(text(message.clone(), font(13.0, TEXT).lines(2)).min_w(0.0))
                        .child(icon_button(ui, id("toast-close"), "close", (12.0, 12.0), 24.0, 0.7)),
                )
                .child(timer_bar);
            let bar = row().w_full().justify_center().px(24.0).child(pill);
            ui.render(scene, text_system, bar, Rect::new(main.x, foot - 76.0, main.w, 54.0));
        }
        ToastKind::Badge { title, desc, glyph, hex, tier } => {
            let badge_col = Color::hex(*hex);
            let gold = Color::hex(0xfbbf24).lerp(badge_col, 0.45);
            let pulse = 0.85 + 0.15 * (now * 4.2).sin();
            let badge_pill = row()
                .size(38.0, 38.0)
                .radius(12.0)
                .center()
                .no_shrink()
                .bg(gold.with_alpha(0.22 * pulse))
                .stroke(1.25, gold.with_alpha(0.75))
                .shadow(0.0, 14.0, gold.with_alpha(0.42 * on))
                .child(icon(glyph, 19.0, gold));
            let kicker_row = row()
                .gap(7.0)
                .align_center()
                .child(text("BADGE UNLOCKED", bold(10.0, gold).tracking(0.11)))
                .child(
                    row()
                        .px(6.0)
                        .py(1.5)
                        .radius(5.0)
                        .bg(gold.with_alpha(0.18))
                        .child(text(*tier, bold(9.0, gold).tracking(0.06))),
                );
            let copy = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(kicker_row)
                .child(text(title.clone(), bold(14.0, TEXT).lines(1)))
                .child(text(desc.clone(), font(12.0, TEXT_SECONDARY).lines(1)));
            let timer_bar = div()
                .absolute(None, Some(0.0), Some(0.0), Some(0.0))
                .h(3.0)
                .bg(gold.with_alpha(0.14))
                .child(
                    div()
                        .absolute(Some(0.0), None, Some(0.0), Some(0.0))
                        .w_pct(progress)
                        .bg(gold.with_alpha(0.95)),
                );
            let pill = div()
                .radius(16.0)
                .max_w(460.0)
                .glass(blur, sat)
                .bg(tint.lerp(gold, 0.08))
                .stroke(1.3, gold.with_alpha(0.68))
                .shadow(14.0, 38.0, gold.with_alpha(0.32 * on))
                .clip()
                .opacity(on)
                .offset(0.0, 18.0 * (1.0 - on))
                .child(
                    row()
                        .gap(12.0)
                        .pad(11.0, 12.0, 13.0, 14.0)
                        .align_center()
                        .child(badge_pill)
                        .child(copy)
                        .child(icon_button(ui, id("toast-close"), "close", (12.0, 12.0), 24.0, 0.7)),
                )
                .child(timer_bar);
            let bar = row().w_full().justify_center().px(24.0).child(pill);
            ui.render(scene, text_system, bar, Rect::new(main.x, foot - 96.0, main.w, 74.0));
        }
    }
}
