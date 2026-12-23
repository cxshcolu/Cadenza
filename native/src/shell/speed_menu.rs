// Compact anchored Speed & Vibe popover for the Full Music Player (Normal, Slowed, Slowed + Reverb, Nightcore, Custom Speed)

use super::settings_prefs::{apply_reverb_preset, playback_speed, pref_bool, set_pref};
use super::sheet::{panel, place, scrim};
use super::Shell;
use crate::audio::fx::REVERB_PRESETS;
use crate::gfx::{Color, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, text, Ui};
use crate::widgets::{bounce, hover, slider, toggle_switch};
use serde_json::json;

const WIDTH: f32 = 312.0;

// Presets: (title, speed_rate, enable_reverb, reverb_preset_id, reverb_mix)
const PRESETS: [(&str, f32, bool, &str, f32); 6] = [
    ("Normal", 1.00, false, "room", 0.25),
    ("Slowed", 0.85, false, "hall", 0.35),
    ("Slowed + Reverb", 0.82, true, "hall", 0.42),
    ("Deep Slowed", 0.75, true, "cathedral", 0.50),
    ("Sped Up", 1.15, false, "room", 0.20),
    ("Nightcore", 1.25, false, "room", 0.20),
];

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("fp-speed-vibe")) {
        if shell.speed_menu.is_some() {
            shell.speed_menu = None;
        } else {
            shell.sheet.close();
            shell.lyrics_menu = None;
            shell.video_popover = super::VideoPopover::None;
            shell.speed_menu = Some(id("fp-speed-vibe"));
        }
        return;
    }
    if shell.speed_menu.is_none() {
        return;
    }
    if ui.clicked(id("sm-scrim")) {
        shell.speed_menu = None;
        return;
    }
    let mut dirty = false;
    for (i, (_title, target_rate, want_rev, rev_preset, rev_mix)) in PRESETS.iter().enumerate() {
        if ui.clicked(id_at("sm-preset", i)) {
            set_pref(&mut shell.settings, &["audioLab", "speed", "rate"], json!(*target_rate));
            set_pref(&mut shell.settings, &["audioLab", "fx", "reverb", "enabled"], json!(*want_rev));
            if *want_rev {
                if let Some(preset) = REVERB_PRESETS.iter().find(|p| p.id == *rev_preset) {
                    apply_reverb_preset(&mut shell.settings, preset);
                }
                set_pref(&mut shell.settings, &["audioLab", "fx", "reverb", "mix"], json!(*rev_mix));
            }
            dirty = true;
        }
    }
    if ui.clicked(id("sm-rev-toggle")) {
        let rev_on = pref_bool(&shell.settings, &["audioLab", "fx", "reverb", "enabled"], false);
        set_pref(&mut shell.settings, &["audioLab", "fx", "reverb", "enabled"], json!(!rev_on));
        dirty = true;
    }
    if ui.clicked(id("sm-reset")) {
        set_pref(&mut shell.settings, &["audioLab", "speed", "rate"], json!(1.0));
        set_pref(&mut shell.settings, &["audioLab", "fx", "reverb", "enabled"], json!(false));
        dirty = true;
    }
    if dirty {
        shell.apply_settings();
        shell.backend.update_settings(shell.settings.clone());
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(
        id("speed-menu"),
        shell.speed_menu.is_some(),
        if shell.speed_menu.is_some() { 0.28 } else { 0.20 },
    );
    if open < 0.001 {
        return;
    }
    if let Some(a) = shell.speed_menu {
        shell.speed_menu_shown = a;
    }
    scrim(ui, scene, text_system, id("sm-scrim"), open, w, h);

    let acc = crate::theme::accent();
    let rate = playback_speed(&shell.settings);
    let rev_on = pref_bool(&shell.settings, &["audioLab", "fx", "reverb", "enabled"], false);

    let ph = 342.0_f32;
    let (rect, rise) = place(ui, shell.speed_menu_shown, None, w, h, WIDTH, ph);

    let header = row()
        .h(38.0)
        .px(4.0)
        .gap(10.0)
        .align_center()
        .justify_between()
        .child(
            row()
                .gap(9.0)
                .align_center()
                .child(div().w(3.0).h(22.0).radius(1.5).bg(acc))
                .child(
                    col()
                        .gap(1.0)
                        .child(text("SPEED & VIBE", bold(10.0, acc).tracking(0.08)))
                        .child(text(if rev_on { "Tape speed · Reverb On" } else { "Real-time tape speed" }, font(11.5, TEXT_SECONDARY))),
                ),
        )
        .child(
            row()
                .px(9.0)
                .py(4.0)
                .radius(7.0)
                .bg(acc.with_alpha(0.18))
                .child(text(format!("{:.2}×", rate), bold(12.0, acc))),
        );

    // 2-column preset grid
    let mut presets_col = col().w_full().gap(6.0);
    for chunk in [0usize..2, 2..4, 4..6] {
        let mut r = row().w_full().gap(6.0);
        for i in chunk {
            let (title, target_rate, want_rev, _, _) = PRESETS[i];
            let me = id_at("sm-preset", i);
            let active = (rate - target_rate).abs() < 0.015 && rev_on == want_rev;
            let lit = hover(ui, me);
            let press = bounce(ui, me, 1.02, 0.96);
            r = r.child(
                row()
                    .id(me)
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(36.0)
                    .px(10.0)
                    .radius(9.0)
                    .align_center()
                    .justify_center()
                    .bg(if active { acc.with_alpha(0.20) } else { Color::WHITE.with_alpha(0.05 + 0.07 * lit) })
                    .stroke(1.0, if active { acc.with_alpha(0.65) } else { Color::WHITE.with_alpha(0.08 + 0.08 * lit) })
                    .scale(press)
                    .child(text(title, bold(11.5, if active { acc } else { TEXT }).lines(1)).min_w(0.0)),
            );
        }
        presets_col = presets_col.child(r);
    }

    // Custom speed slider
    let (sl, changed) = slider(ui, id("sm-speed-slider"), rate, 0.50, 1.75, 0.01);
    if let Some(v) = changed {
        let rounded = (v * 100.0).round() / 100.0;
        set_pref(&mut shell.settings, &["audioLab", "speed", "rate"], json!(rounded));
        shell.apply_settings();
        shell.backend.update_settings(shell.settings.clone());
    }
    let slider_block = col()
        .w_full()
        .px(4.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("CUSTOM SPEED", bold(10.0, TEXT_TERTIARY).tracking(0.08)))
                .child(text(format!("{:.2}×", rate), bold(11.5, TEXT_SECONDARY))),
        )
        .child(sl);

    // Pair with Reverb + Reset
    let rev_row = row()
        .id(id("sm-rev-toggle"))
        .w_full()
        .h(36.0)
        .px(6.0)
        .radius(9.0)
        .align_center()
        .justify_between()
        .bg(Color::WHITE.with_alpha(0.05 * hover(ui, id("sm-rev-toggle"))))
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(icon("sparkles", 14.0, if rev_on { acc } else { TEXT_SECONDARY }))
                .child(text("Pair with Reverb", bold(12.5, TEXT))),
        )
        .child(toggle_switch(ui, id("sm-rev-sw"), rev_on));

    let reset_id = id("sm-reset");
    let reset_lit = hover(ui, reset_id);
    let reset_btn = row()
        .id(reset_id)
        .w_full()
        .h(32.0)
        .radius(8.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.06 + 0.07 * reset_lit))
        .stroke(1.0, Color::WHITE.with_alpha(0.08))
        .child(text("Reset to Normal (1.00×)", bold(11.5, TEXT_SECONDARY.lerp(TEXT, reset_lit))));

    let p = panel(id("sm-panel"), open, rise, WIDTH, ph, 14.0)
        .child(header)
        .child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(presets_col)
        .child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(slider_block)
        .child(rev_row)
        .child(reset_btn);
    ui.render(scene, text_system, p, rect);
}
