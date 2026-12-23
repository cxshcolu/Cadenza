// the error toast, a glass pill at the foot of the page saying what went wrong, gone after a few seconds

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, TEXT};
use crate::ui::{div, id, row, text, Ui};
use crate::widgets::icon_button;

// auto-dismiss every notifier after 3 seconds with a smooth fill-in timer bar
pub(crate) const SHOWN_FOR: f32 = 3.0;

impl Shell {
    // toasts are the app's own words, so their formatted lines read in the app's language too
    pub(crate) fn toast(&mut self, message: String) {
        self.toast = Some((crate::i18n::tr(message.into()).into_owned(), None));
    }
}

// foot is where whatever floats at the bottom of the page begins, and the toast sits just above it
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, foot: f32, now: f32) {
    if ui.clicked(id("toast-close")) {
        shell.toast = None;
    }
    // the clock starts the first frame it's seen, so a message raised between frames still gets its full 3 seconds
    let mut progress = 0.0_f32;
    if let Some((_, shown)) = &mut shell.toast {
        let since = *shown.get_or_insert(now);
        let elapsed = (now - since).max(0.0);
        progress = (elapsed / SHOWN_FOR).clamp(0.0, 1.0);
        if elapsed >= SHOWN_FOR {
            shell.toast = None;
        } else {
            ui.keep_moving();
        }
    }
    let on = ui.flag(id("toast"), shell.toast.is_some(), 0.28);
    let Some((message, _)) = shell.toast.as_ref().filter(|_| on > 0.001) else { return };
    let acc = crate::theme::accent();
    let liquid = crate::theme::is_liquid_glass();
    let (blur, sat, tint, rim_w, rim_c) = if liquid {
        (crate::theme::liquid_blur(), crate::theme::liquid_sat(), crate::theme::liquid_tint(), 1.0, crate::theme::liquid_rim())
    } else {
        (GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, 0.75, Color::WHITE.with_alpha(0.08))
    };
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
