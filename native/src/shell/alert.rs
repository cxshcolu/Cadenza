// a small centred card that says what happened and offers what to do next, for playback errors, updates and anything that shouldn't just be a toast

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, BG, PANEL, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Ui};
use crate::widgets::{bounce, hover};

const RED: Color = Color::hex(0xff453a);
const WIDTH_PROBLEM: f32 = 420.0;
const WIDTH_NEWS: f32 = 490.0;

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
            Self::UpdateLater => "Later",
            Self::UpdateRemindLater => "Remind me in 24 hours",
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

pub(super) fn clicked(shell: &Shell, ui: &Ui) -> Option<AlertAction> {
    let alert = shell.alert.as_ref()?;
    if ui.clicked(id("alert-scrim")) {
        let gentle = alert.actions.iter().copied().find(|a| *a == AlertAction::UpdateLater);
        return Some(gentle.unwrap_or(AlertAction::Dismiss));
    }
    alert.actions.iter().enumerate().find(|(i, _)| ui.clicked(id_at("alert-btn", *i))).map(|(_, a)| *a)
}

fn clean_md_inline(raw: &str) -> String {
    let mut s = raw.replace("**", "").replace('`', "");
    // Convert markdown links `[label](url)` -> `label`
    while let Some(open_b) = s.find('[') {
        if let Some(mid) = s[open_b..].find("](") {
            let mid_abs = open_b + mid;
            if let Some(close_p) = s[mid_abs + 2..].find(')') {
                let end_abs = mid_abs + 2 + close_p + 1;
                let label = s[open_b + 1..mid_abs].to_string();
                s.replace_range(open_b..end_abs, &label);
                continue;
            }
        }
        break;
    }
    s.trim().to_string()
}

fn build_release_notes<'a>(raw: &str, acc: Color) -> El<'a> {
    let mut notes_col = col().w_full().gap(6.0);
    let mut first_section = true;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line == "---" {
            continue;
        }
        if let Some(h) = line.strip_prefix("### ") {
            let heading = clean_md_inline(h);
            if heading.is_empty() {
                continue;
            }
            let top_m = if first_section { 0.0 } else { 10.0 };
            first_section = false;
            notes_col = notes_col.child(
                text(heading.to_uppercase(), bold(10.5, acc).tracking(0.08))
                    .margin(top_m, 0.0, 2.0, 0.0),
            );
        } else if let Some(h) = line.strip_prefix("## ").or_else(|| line.strip_prefix("# ")) {
            let heading = clean_md_inline(h);
            let lower = heading.to_lowercase();
            // Skip redundant top banner line like "What's New in Cadenza Desktop v1.1.0"
            if heading.is_empty() || lower.starts_with("what's new") || lower.starts_with("cadenza ") {
                continue;
            }
            let top_m = if first_section { 0.0 } else { 10.0 };
            first_section = false;
            notes_col = notes_col.child(
                text(heading.to_uppercase(), bold(10.5, acc).tracking(0.08))
                    .margin(top_m, 0.0, 2.0, 0.0),
            );
        } else if let Some(b) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            let item = clean_md_inline(b);
            if item.is_empty() {
                continue;
            }
            first_section = false;
            notes_col = notes_col.child(
                row()
                    .w_full()
                    .gap(9.0)
                    .align_start()
                    .child(
                        div()
                            .size(5.0, 5.0)
                            .radius(2.5)
                            .no_shrink()
                            .bg(acc.with_alpha(0.85))
                            .margin(7.0, 0.0, 0.0, 0.0),
                    )
                    .child(text(item, font(13.0, TEXT.with_alpha(0.86)).line_height(1.42)).grow(1.0).min_w(0.0)),
            );
        } else {
            let para = clean_md_inline(line);
            if para.is_empty() {
                continue;
            }
            first_section = false;
            notes_col = notes_col.child(
                text(para, font(13.0, TEXT_SECONDARY).line_height(1.42)),
            );
        }
    }

    div()
        .w_full()
        .max_h(248.0)
        .scroll_y(id("alert-notes-scroll"))
        .p(14.0)
        .radius(16.0)
        .bg(Color::BLACK.with_alpha(0.28))
        .stroke(1.0, Color::WHITE.with_alpha(0.08))
        .child(notes_col)
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(id("alert"), shell.alert.is_some(), if shell.alert.is_some() { 0.36 } else { 0.22 });
    if open < 0.001 {
        return;
    }
    if let Some(alert) = &shell.alert {
        shell.alert_shown = Some(alert.clone());
    }
    let Some(alert) = shell.alert_shown.clone() else { return };
    let lg = crate::theme::liquid_cards();
    let acc = crate::theme::accent();
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha((if lg { 0.28 } else { 0.56 }) * open));
    ui.render(scene, text_system, div().id(id("alert-scrim")).w_full().h_full(), full);

    let is_problem = alert.tone == Tone::Problem;
    let card_w = (if is_problem { WIDTH_PROBLEM } else { WIDTH_NEWS }).min(w - 32.0);

    let remind_idx = alert.actions.iter().position(|a| *a == AlertAction::UpdateRemindLater);
    let inline_indices: Vec<usize> = (0..alert.actions.len()).filter(|i| Some(*i) != remind_idx).collect();
    let mut top_buttons = row().w_full().gap(10.0);
    for (pos, &i) in inline_indices.iter().enumerate() {
        let act = alert.actions[i];
        let is_primary = act == AlertAction::InstallUpdate || (remind_idx.is_none() && pos + 1 == inline_indices.len());
        top_buttons = top_buttons.child(button(ui, i, act.label(), is_primary, !is_problem, acc));
    }

    let mut actions_col = col().w_full().gap(8.0).margin(16.0, 0.0, 0.0, 0.0).child(top_buttons);
    if let Some(ri) = remind_idx {
        actions_col = actions_col.child(subtle_link_button(ui, ri, alert.actions[ri].label()));
    }

    let mut card = col()
        .id(id("alert-card"))
        .w(card_w)
        .p(24.0)
        .gap(12.0)
        .radius(24.0)
        .bg(if lg { crate::theme::liquid_modal_tint() } else { PANEL })
        .stroke(1.0, if lg { crate::theme::liquid_rim() } else if is_problem { Color::WHITE.with_alpha(0.09) } else { acc.with_alpha(0.28) })
        .shadow(24.0, 72.0, Color::BLACK.with_alpha(0.58 * open))
        .opacity(open)
        .scale(0.93 + 0.07 * open)
        .offset(0.0, 14.0 * (1.0 - open));

    if is_problem {
        let badge = row()
            .size(44.0, 44.0)
            .radius(22.0)
            .center()
            .bg(RED)
            .scale(0.75 + 0.25 * open)
            .child(icon("close", 18.0, Color::WHITE));
        card = card
            .child(badge)
            .child(text(crate::i18n::tr(alert.title.as_str().into()), bold(20.0, TEXT).tracking(-0.02)))
            .child(text(crate::i18n::tr(alert.message.as_str().into()), font(14.0, TEXT_SECONDARY).line_height(1.42)))
            .child(actions_col);
    } else {
        let badge = row()
            .size(46.0, 46.0)
            .radius(14.0)
            .no_shrink()
            .center()
            .bg(acc.with_alpha(0.16))
            .stroke(1.0, acc.with_alpha(0.42))
            .scale(0.8 + 0.2 * open)
            .child(icon("cadenza", 24.0, acc));
        let header = row()
            .w_full()
            .gap(14.0)
            .align_center()
            .child(badge)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        row()
                            .gap(8.0)
                            .align_center()
                            .child(
                                row()
                                    .px(8.0)
                                    .h(20.0)
                                    .radius(6.0)
                                    .center()
                                    .bg(acc.with_alpha(0.18))
                                    .stroke(1.0, acc.with_alpha(0.36))
                                    .child(text(
                                        if alert.title.contains("Patch Notes") { "PATCH NOTES" } else { "UPDATE AVAILABLE" },
                                        bold(9.5, acc).tracking(0.08),
                                    )),
                            )
                            .child(text(format!("v{}", super::update::VERSION), font(11.5, TEXT_TERTIARY))),
                    )
                    .child(text(crate::i18n::tr(alert.title.as_str().into()), bold(20.0, TEXT).tracking(-0.025))),
            );
        card = card
            .child(header)
            .child(build_release_notes(&alert.message, acc))
            .child(actions_col);
    }

    if lg {
        card = card.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
    }
    let layer = row().w_full().h_full().center().child(card);
    ui.render(scene, text_system, layer, full);
}

fn button<'a>(ui: &mut Ui, index: usize, label: &'static str, main: bool, accent_primary: bool, acc: Color) -> El<'a> {
    let me = id_at("alert-btn", index);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    let (bg, fg, border) = if main && accent_primary {
        (acc.lerp(Color::WHITE, 0.12 * lit), BG, acc)
    } else if main {
        (Color::WHITE.with_alpha(0.92 + 0.08 * lit), Color::BLACK, Color::TRANSPARENT)
    } else {
        (SURFACE_ELEVATED.lerp(Color::WHITE.with_alpha(0.16), lit), TEXT, Color::WHITE.with_alpha(0.12 + 0.10 * lit))
    };
    row()
        .id(me)
        .grow(1.0)
        .min_w(0.0)
        .h(42.0)
        .radius(13.0)
        .center()
        .bg(bg)
        .stroke(1.0, border)
        .scale(press)
        .child(text(label, bold(13.5, fg)))
}

fn subtle_link_button<'a>(ui: &mut Ui, index: usize, label: &'static str) -> El<'a> {
    let me = id_at("alert-btn", index);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.015, 0.97);
    row()
        .id(me)
        .w_full()
        .h(34.0)
        .radius(10.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.05 * lit))
        .scale(press)
        .child(text(label, font(12.5, TEXT_SECONDARY.lerp(TEXT, lit))))
}
