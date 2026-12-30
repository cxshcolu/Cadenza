// the lyrics source picker in the song menu's style, with per-song timing offset, automatic up top, and every source's sync quality

use super::sheet::{panel, place, scrim};
use super::{LyricsState, Shell};
use crate::backend::LyricsPick;
use crate::gfx::{Color, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Id, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::lyrics::models::LyricsProvider;

const WIDTH: f32 = 308.0;

// opens beside the button it came from and asks every source what it has for this song, once per song
pub(super) fn open(shell: &mut Shell, anchor: Id) {
    let Some(song) = shell.current.clone() else {
        shell.toast("Play a song to pick where its lyrics come from.".into());
        return;
    };
    shell.lyrics_menu = Some(anchor);
    if shell.lyrics_found.as_ref().is_none_or(|(id, _)| *id != song.id) {
        shell.lyrics_found = Some((song.id.clone(), Vec::new()));
        shell.lyrics_scanning = true;
        shell.backend.lyrics_scan(song);
    }
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    for me in ["fp-lyrics-src", "pane-lyrics-src"] {
        if ui.clicked(id(me)) {
            if shell.lyrics_menu.is_some() {
                shell.lyrics_menu = None;
            } else {
                open(shell, id(me));
            }
        }
    }
    if shell.lyrics_menu.is_none() {
        return;
    }
    if ui.clicked(id("lm-scrim")) {
        shell.lyrics_menu = None;
        return;
    }
    let Some(song) = shell.current.clone() else { return };
    if ui.clicked(id("lm-off-m500")) {
        shell.adjust_lyrics_offset(Some(-500));
        return;
    }
    if ui.clicked(id("lm-off-m100")) {
        shell.adjust_lyrics_offset(Some(-100));
        return;
    }
    if ui.clicked(id("lm-off-reset")) {
        shell.adjust_lyrics_offset(None);
        return;
    }
    if ui.clicked(id("lm-off-p100")) {
        shell.adjust_lyrics_offset(Some(100));
        return;
    }
    if ui.clicked(id("lm-off-p500")) {
        shell.adjust_lyrics_offset(Some(500));
        return;
    }
    if ui.clicked(id("lm-auto")) {
        shell.lyrics_menu = None;
        shell.lyrics = LyricsState::Finding;
        shell.lyrics_source = None;
        shell.backend.lyrics(song, LyricsPick::Auto);
        return;
    }
    if ui.clicked(id("lm-order")) {
        shell.lyrics_menu = None;
        shell.open_settings(Some("advanced"), None);
        return;
    }
    if ui.clicked(id("lm-translate")) {
        let on = super::settings_prefs::pref_bool(&shell.settings, &["lyrics", "translate", "enabled"], false);
        super::settings_prefs::set_pref(&mut shell.settings, &["lyrics", "translate", "enabled"], serde_json::json!(!on));
        shell.backend.update_settings(shell.settings.clone());
        return;
    }
    for (bid, style_key) in [("lm-style-classic", "classic"), ("lm-style-editorial", "editorial"), ("lm-style-tight", "tight")] {
        if ui.clicked(id(bid)) {
            super::settings_prefs::set_pref(&mut shell.settings, &["lyrics", "style"], serde_json::json!(style_key));
            shell.backend.update_settings(shell.settings.clone());
            return;
        }
    }
    if ui.clicked(id("lm-zen")) {
        shell.zen_lyrics = !shell.zen_lyrics;
        if shell.zen_lyrics {
            shell.queue_open = false;
        }
        shell.lyrics_menu = None;
        return;
    }
    let order = shell.settings.ordered_enabled_providers();
    if let Some(p) = order.iter().enumerate().find(|(i, _)| ui.clicked(id_at("lm-src", *i))).map(|(_, p)| *p) {
        shell.lyrics_menu = None;
        shell.lyrics = LyricsState::Finding;
        shell.lyrics_source = Some(p);
        shell.backend.lyrics(song, LyricsPick::Provider(p));
    }
}

fn format_offset(ms: i32) -> String {
    if ms == 0 {
        "0.0s".into()
    } else {
        format!("{:+.1}s", ms as f32 / 1000.0)
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(id("lyrics-menu"), shell.lyrics_menu.is_some(), if shell.lyrics_menu.is_some() { 0.32 } else { 0.22 });
    if open < 0.001 {
        return;
    }
    if let Some(a) = shell.lyrics_menu {
        shell.lyrics_menu_shown = a;
    }
    scrim(ui, scene, text_system, id("lm-scrim"), open, w, h);

    let order = shell.settings.ordered_enabled_providers();
    let found: Vec<(LyricsProvider, i32)> = shell.lyrics_found.as_ref().filter(|(sid, _)| shell.current.as_ref().is_some_and(|c| c.id == *sid)).map(|(_, f)| f.clone()).unwrap_or_default();
    let scanning = shell.lyrics_scanning;
    let current_name = match &shell.lyrics {
        LyricsState::Found(l) => l.provider_name.clone(),
        LyricsState::Finding => "Looking...".into(),
        _ => "None found".into(),
    };
    let song_offset = shell.song_lyrics_offset_ms();
    let total_offset = shell.lyrics_offset_ms();

    let list_h = (order.len() as f32 * 36.0).min((h * 0.36).max(130.0));
    let ph = 14.0 * 2.0 + 44.0 + 10.0 + 62.0 + 10.0 + 62.0 + 10.0 + 22.0 + 38.0 + list_h + 10.0 + 38.0;
    let (rect, rise) = place(ui, shell.lyrics_menu_shown, None, w, h, WIDTH, ph);

    let acc = crate::theme::accent();
    let header = row()
        .h(44.0)
        .px(4.0)
        .gap(10.0)
        .align_center()
        .child(div().w(3.0).h(26.0).radius(1.5).bg(acc))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("LYRICS ENGINE", bold(10.0, acc).tracking(0.08)))
                .child(text(current_name, bold(14.0, TEXT).lines(1))),
        );

    let step_btn = |ui: &mut Ui, btn_id: Id, label: &'static str, active: bool| -> El<'static> {
        let lit = hover(ui, btn_id);
        let press = bounce(ui, btn_id, 1.03, 0.94);
        row()
            .id(btn_id)
            .grow(1.0)
            .h(28.0)
            .radius(7.0)
            .center()
            .bg(if active { acc } else { Color::WHITE.with_alpha(0.06 + 0.08 * lit) })
            .stroke(1.0, Color::WHITE.with_alpha(0.07 + 0.06 * lit))
            .scale(press)
            .child(text(label, bold(11.0, if active { crate::theme::BG } else { TEXT })))
    };

    let reset_id = id("lm-off-reset");
    let reset_lit = hover(ui, reset_id);
    let reset_press = bounce(ui, reset_id, 1.03, 0.94);
    let value_label = if shell.settings.lyrics_offset_ms != 0 && song_offset != 0 {
        format!("{} ({})", format_offset(song_offset), format_offset(total_offset))
    } else {
        format_offset(song_offset)
    };
    let offset_card = col()
        .h(62.0)
        .px(4.0)
        .gap(7.0)
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .child(text("TIMING OFFSET", bold(10.0, TEXT_TERTIARY).tracking(0.08)))
                .child(
                    row()
                        .id(reset_id)
                        .px(8.0)
                        .py(2.0)
                        .radius(6.0)
                        .bg(if song_offset != 0 {
                            acc
                        } else {
                            Color::WHITE.with_alpha(0.07 + 0.06 * reset_lit)
                        })
                        .scale(reset_press)
                        .child(text(value_label, bold(11.0, if song_offset != 0 { crate::theme::BG } else { TEXT_SECONDARY }))),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(5.0)
                .child(step_btn(ui, id("lm-off-m500"), "-0.5s", false))
                .child(step_btn(ui, id("lm-off-m100"), "-0.1s", false))
                .child(step_btn(ui, id("lm-off-p100"), "+0.1s", false))
                .child(step_btn(ui, id("lm-off-p500"), "+0.5s", false)),
        );

    let auto_me = id("lm-auto");
    let auto_lit = hover(ui, auto_me);
    let auto_press = bounce(ui, auto_me, 1.0, 0.96);
    let auto_on = shell.lyrics_source.is_none();
    let auto = row()
        .id(auto_me)
        .h(38.0)
        .px(10.0)
        .gap(10.0)
        .radius(9.0)
        .align_center()
        .bg(if auto_on { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.06 * auto_lit) })
        .stroke(1.0, if auto_on { acc.with_alpha(0.55) } else { Color::TRANSPARENT })
        .scale(auto_press)
        .child(icon("sparkles", 14.5, if auto_on { acc } else { TEXT_SECONDARY }))
        .child(text("Automatic (Best match)", bold(12.5, if auto_on { acc } else { TEXT })).grow(1.0))
        .child_if(auto_on, || icon("check", 14.0, acc));

    let picked = shell.lyrics_source;
    let mut list = col().scroll_y(id("lm-list")).h(list_h).gap(2.0);
    for (i, p) in order.iter().enumerate() {
        let me = id_at("lm-src", i);
        let lit = hover(ui, me);
        let sync = found.iter().find(|(fp, _)| fp == p).map(|(_, s)| *s);
        let (badge, strong) = match sync {
            Some(3) => ("Word", true),
            Some(2) => ("Line", true),
            Some(_) => ("Plain", false),
            None if scanning => ("...", false),
            None => ("None", false),
        };
        let on = picked == Some(*p);
        list = list.child(
            row()
                .id(me)
                .h(36.0)
                .px(10.0)
                .gap(8.0)
                .radius(8.0)
                .align_center()
                .bg(if on { acc.with_alpha(0.16) } else { Color::WHITE.with_alpha(0.06 * lit) })
                .child(text(p.display_name(), font(12.5, if on { acc } else if sync.is_some() || scanning { TEXT } else { TEXT_TERTIARY }).lines(1)).grow(1.0).min_w(0.0))
                .child(row().px(7.0).py(2.0).radius(6.0).bg(if strong { acc.with_alpha(0.15) } else { Color::WHITE.with_alpha(0.06) }).child(text(badge, bold(10.0, if strong { acc } else { TEXT_SECONDARY }))))
                .child_if(on, || icon("check", 13.0, acc)),
        );
    }

    let tr_me = id("lm-translate");
    let tr_lit = hover(ui, tr_me);
    let tr_on = super::settings_prefs::pref_bool(&shell.settings, &["lyrics", "translate", "enabled"], false);
    let tr_prov = super::settings_prefs::pref_str(&shell.settings, &["lyrics", "translate", "provider"], "Google");
    let order_me = id("lm-order");
    let order_lit = hover(ui, order_me);

    let footer_bar = row()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .id(tr_me)
                .grow(1.0)
                .h(36.0)
                .px(10.0)
                .gap(7.0)
                .radius(9.0)
                .align_center()
                .bg(if tr_on { acc } else { Color::WHITE.with_alpha(0.06 + 0.07 * tr_lit) })
                .stroke(1.0, if tr_on { Color::TRANSPARENT } else { Color::WHITE.with_alpha(0.08) })
                .child(icon("sparkles", 13.5, if tr_on { crate::theme::BG } else { TEXT_SECONDARY }))
                .child(text(format!("Translate · {tr_prov}"), bold(11.5, if tr_on { crate::theme::BG } else { TEXT }).lines(1)).min_w(0.0)),
        )
        .child(
            row()
                .id(order_me)
                .h(36.0)
                .px(10.0)
                .gap(6.0)
                .radius(9.0)
                .align_center()
                .no_shrink()
                .bg(Color::WHITE.with_alpha(0.06 + 0.07 * order_lit))
                .stroke(1.0, Color::WHITE.with_alpha(0.08))
                .child(icon("list", 13.5, TEXT_SECONDARY))
                .child(text("Order", bold(11.5, TEXT))),
        );

    let lyric_style = super::settings_prefs::pref_str(&shell.settings, &["lyrics", "style"], "classic");
    let style_card = col()
        .h(62.0)
        .px(4.0)
        .gap(7.0)
        .child(text("LYRIC STYLE & FOCUS", bold(10.0, TEXT_TERTIARY).tracking(0.08)))
        .child(
            row()
                .w_full()
                .gap(5.0)
                .child(step_btn(ui, id("lm-style-classic"), "Classic", lyric_style == "classic"))
                .child(step_btn(ui, id("lm-style-editorial"), "Editorial", lyric_style == "editorial"))
                .child(step_btn(ui, id("lm-style-tight"), "Compact", lyric_style == "tight"))
                .child(step_btn(ui, id("lm-zen"), "Zen", shell.zen_lyrics)),
        );

    let panel = panel(id("lm-panel"), open, rise, WIDTH, ph, 14.0)
        .child(header)
        .child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(offset_card)
        .child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(style_card)
        .child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(text("SOURCES", bold(10.0, TEXT_TERTIARY).tracking(0.08)).px(4.0))
        .child(auto)
        .child(list)
        .child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(footer_bar);
    ui.render(scene, text_system, panel, rect);
}

// the small source chip shown over the lyrics, with the source's name
pub(super) fn chip<'a>(ui: &mut Ui, me: Id, label: String) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    row()
        .id(me)
        .gap(6.0)
        .px(10.0)
        .py(6.0)
        .radius(9.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.08 + 0.08 * lit))
        .scale(press)
        .child(text(label, bold(11.5, Color::WHITE.with_alpha(0.82 + 0.18 * lit)).lines(1)).max_w(130.0))
        .child(icon("chevron", 10.0, Color::WHITE.with_alpha(0.6)))
}
