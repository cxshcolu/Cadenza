// a small centred card that says what happened and offers what to do next, for playback errors, updates and anything that shouldn't just be a toast

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, ACCENT, BG, PANEL, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Ui};
use crate::widgets::{bounce, hover};

const RED: Color = Color::hex(0xff453a);
const WIDTH: f32 = 420.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AlertAction {
    Retry,
    Skip,
    Dismiss,
    InstallUpdate,
    UpdateLater,
    UpdateRemindLater,
}

impl AlertAction {
    fn label(self) -> &'static str {
        match self {
            Self::Retry => "Try again",
            Self::Skip => "Next song",
            Self::Dismiss => "OK",
            Self::InstallUpdate => "Update Now",
            Self::UpdateLater => "Update Later",
            Self::UpdateRemindLater => "Not now, remind me after 24 hours",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tone {
    Problem,
    News,
}

#[derive(Clone, Debug)]
pub(crate) struct Alert {
    pub title: String,
    pub message: String,
    pub tone: Tone,
    // the last one is the main button, drawn white
    pub actions: Vec<AlertAction>,
}

impl Alert {
    pub fn problem(title: impl Into<String>, message: impl Into<String>, actions: Vec<AlertAction>) -> Self {
        Self { title: title.into(), message: message.into(), tone: Tone::Problem, actions }
    }

    pub fn news(title: impl Into<String>, message: impl Into<String>, actions: Vec<AlertAction>) -> Self {
        Self { title: title.into(), message: message.into(), tone: Tone::News, actions }
    }
}

// which button was pressed this frame if any, and a click on the dim around the card counts as the first, gentle one
pub(super) fn clicked(shell: &Shell, ui: &Ui) -> Option<AlertAction> {
    let alert = shell.alert.as_ref()?;
    if ui.clicked(id("alert-scrim")) {
        let gentle = alert.actions.first().copied().filter(|a| *a == AlertAction::UpdateLater);
        return Some(gentle.unwrap_or(AlertAction::Dismiss));
    }
    alert.actions.iter().enumerate().find(|(i, _)| ui.clicked(id_at("alert-btn", *i))).map(|(_, a)| *a)
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(id("alert"), shell.alert.is_some(), if shell.alert.is_some() { 0.38 } else { 0.24 });
    if open < 0.001 {
        return;
    }
    // the card stays readable while it fades out, so it keeps the last words it showed
    if let Some(alert) = &shell.alert {
        shell.alert_shown = Some(alert.clone());
    }
    let Some(alert) = shell.alert_shown.clone() else { return };
    let lg = crate::theme::liquid_cards();
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha((if lg { 0.16 } else { 0.5 }) * open));
    ui.render(scene, text_system, div().id(id("alert-scrim")).w_full().h_full(), full);

    let is_problem = alert.tone == Tone::Problem;
    let badge = if is_problem {
        row()
            .size(44.0, 44.0)
            .radius(22.0)
            .center()
            .bg(RED)
            .scale(0.7 + 0.3 * open)
            .child(icon("close", 18.0, Color::WHITE))
    } else {
        row()
            .size(46.0, 46.0)
            .radius(14.0)
            .center()
            .bg(ACCENT.with_alpha(0.16))
            .stroke(1.0, ACCENT.with_alpha(0.38))
            .scale(0.7 + 0.3 * open)
            .child(icon("cadenza", 24.0, ACCENT))
    };

    // split any full-width "remind me after 24 hours" action into a large pill row spanning under the side-by-side buttons
    let remind_idx = alert.actions.iter().position(|a| *a == AlertAction::UpdateRemindLater);
    let inline_indices: Vec<usize> = (0..alert.actions.len()).filter(|i| Some(*i) != remind_idx).collect();
    let mut top_buttons = row().w_full().gap(10.0);
    for (pos, &i) in inline_indices.iter().enumerate() {
        let act = alert.actions[i];
        let is_primary = act == AlertAction::InstallUpdate || (remind_idx.is_none() && pos + 1 == inline_indices.len());
        top_buttons = top_buttons.child(button(ui, i, act.label(), is_primary, !is_problem));
    }

    let mut actions_col = col().w_full().gap(10.0).margin(18.0, 0.0, 0.0, 0.0).child(top_buttons);
    if let Some(ri) = remind_idx {
        actions_col = actions_col.child(full_pill_button(ui, ri, alert.actions[ri].label()));
    }

    let lg = crate::theme::liquid_cards();
    let acc = crate::theme::accent();
    let mut card = col()
        .id(id("alert-card"))
        .w(WIDTH)
        .p(24.0)
        .gap(6.0)
        .radius(24.0)
        .bg(if lg { crate::theme::liquid_modal_tint() } else { PANEL })
        .stroke(1.0, if lg { crate::theme::liquid_rim() } else if is_problem { Color::WHITE.with_alpha(0.09) } else { acc.with_alpha(0.24) })
        .shadow(24.0, 70.0, Color::BLACK.with_alpha(0.55 * open))
        .opacity(open)
        .scale(0.92 + 0.08 * open)
        .offset(0.0, 14.0 * (1.0 - open))
        .child(badge.margin(0.0, 0.0, 10.0, 0.0))
        .child(text(crate::i18n::tr(alert.title.as_str().into()), bold(20.0, TEXT).tracking(-0.02)))
        .child(text(crate::i18n::tr(alert.message.as_str().into()), font(14.0, TEXT_SECONDARY).line_height(1.42)))
        .child(actions_col);
    if lg {
        card = card.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
    }
    let layer = row().w_full().h_full().center().child(card);
    ui.render(scene, text_system, layer, full);
}

fn button<'a>(ui: &mut Ui, index: usize, label: &'static str, main: bool, accent_primary: bool) -> El<'a> {
    let me = id_at("alert-btn", index);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    let (bg, fg, border) = if main && accent_primary {
        (ACCENT.lerp(Color::WHITE, 0.10 * lit), BG, ACCENT)
    } else if main {
        (Color::WHITE.with_alpha(0.92 + 0.08 * lit), Color::BLACK, Color::TRANSPARENT)
    } else {
        (SURFACE_ELEVATED.lerp(Color::WHITE.with_alpha(0.16), lit), TEXT, Color::WHITE.with_alpha(0.10 + 0.08 * lit))
    };
    row()
        .id(me)
        .grow(1.0)
        .min_w(0.0)
        .h(42.0)
        .radius(21.0)
        .center()
        .bg(bg)
        .stroke(1.0, border)
        .scale(press)
        .child(text(label, bold(13.5, fg)))
}

fn full_pill_button<'a>(ui: &mut Ui, index: usize, label: &'static str) -> El<'a> {
    let me = id_at("alert-btn", index);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.015, 0.97);
    row()
        .id(me)
        .w_full()
        .h(44.0)
        .px(18.0)
        .radius(22.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.06 + 0.08 * lit))
        .stroke(1.0, Color::WHITE.with_alpha(0.12 + 0.10 * lit))
        .scale(press)
        .child(text(label, bold(13.0, TEXT_SECONDARY.lerp(TEXT, lit))))
}
