// the right pane with the queue or lyrics, beside the page on wide windows and over it with a scrim on narrow ones

use super::settings_prefs::{animations_enabled, element_blur_enabled, high_bloom_enabled, romanize_enabled};
use super::{cover_fade, lyrics, Metrics, PaneTab, Shell};
use crate::gfx::{Backdrop, Color, Rect, Scene, TextSystem};
use crate::theme::{
    accent, bold, font, is_liquid_glass, liquid_blur, liquid_modal_tint, liquid_rim, liquid_sat, liquid_sheen,
    BG, HOVER, PANEL, SURFACE, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY, TEXT_TERTIARY,
};
use crate::ui::{col, div, icon, id, id_at, image, row, sub, text, Curve, El, Id, Ui};
use crate::widgets::{bounce, hover};

// an up next row is its cover (42) plus vertical padding (12) plus row gap (2), which is what a drag in the pane counts in
const QUEUE_PITCH: f32 = 56.0;

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, m: &Metrics, open: f32) {
    let liquid = is_liquid_glass();
    let full = Rect::new(0.0, 0.0, m.width, m.height);
    if !m.pane_beside {
        // a dark, lightly blurred scrim over the page, and a click on it puts the pane away
        scene.backdrop(Backdrop::blur(full, if liquid { 4.0 } else { 6.0 }).opacity(open));
        scene.fill(full, 0.0, Color::BLACK.with_alpha((if liquid { 0.22 } else { 0.50 }) * open));
        ui.render(scene, text_system, div().id(id("pane-scrim")), full);
    }
    let rect = Rect::new(m.width - m.pane_w * open, 0.0, m.pane_w, m.height);
    if !m.pane_beside {
        scene.soft(rect.translate(-20.0, 0.0), 0.0, 30.0, Color::BLACK.with_alpha((if liquid { 0.42 } else { 0.68 }) * open));
    }
    if liquid {
        scene.backdrop(Backdrop::blur(rect, liquid_blur()).saturation(liquid_sat()).opacity(open));
    }

    let tab = shell.shown_pane;
    let switcher_bg = if liquid { Color::WHITE.with_alpha(0.08) } else { SURFACE };
    let header = row()
        .justify_between()
        .align_center()
        .gap(10.0)
        .pad(header_top(shell.mac), 14.0, 12.0, 14.0)
        .child(
            row()
                .grow(1.0)
                .gap(4.0)
                .p(3.0)
                .radius(11.0)
                .bg(switcher_bg)
                .child(tab_button(ui, id("pane-tab-queue"), "queue", "Queue", tab == PaneTab::Queue))
                .child(tab_button(ui, id("pane-tab-lyrics"), "lyrics", "Lyrics", tab == PaneTab::Lyrics)),
        )
        .child(close_button(ui, liquid));

    let body = match tab {
        PaneTab::Queue => queue(shell, ui, scene.scale(), liquid),
        PaneTab::Lyrics => {
            let look = pane_lyrics(shell);
            if let Some(idx) = lyrics::context_clicked_index(ui, &look, &shell.lyrics) {
                super::share_lyrics::ShareLyricsUi::open_from_shell(shell, idx);
            } else if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
                shell.seek_to_lyric(t);
            }
            let now = shell.lyrics_clock();
            let sung = lyrics::sung_line(&shell.lyrics, now);
            lyrics::follow(ui, &look, &shell.lyrics, sung);
            let lyrics_bar = lyrics_header(shell, ui, scene.scale(), liquid);
            let docked_video = docked_video_card(shell, ui, m.pane_w);
            col()
                .grow(1.0)
                .min_h(0.0)
                .child(lyrics_bar)
                .child_opt(docked_video)
                .child(div().grow(1.0).min_h(0.0).w_full().clip().child(lyrics::view(ui, &shell.lyrics, sung, &look, now)))
        }
    };

    let inner = col()
        .w_full()
        .h_full()
        .opacity(open)
        .offset(24.0 * (1.0 - open), 0.0)
        .child(header)
        .child(div().h(1.0).w_full().no_shrink().bg(Color::WHITE.with_alpha(if liquid { 0.10 } else { 0.05 })))
        .child(body);

    let panel_bg = if liquid { liquid_modal_tint() } else { PANEL };
    let left_edge = if liquid { liquid_rim() } else { Color::WHITE.with_alpha(0.06) };
    let mut pane = col()
        .bg(panel_bg)
        .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w(1.0).bg(left_edge));
    if liquid {
        pane = pane.child(div().absolute(Some(0.0), Some(0.0), None, Some(0.0)).h(1.0).bg(liquid_sheen()));
    }
    let pane = pane.child(inner);
    ui.render(scene, text_system, pane, rect);
}

fn tab_button<'a>(ui: &mut Ui, me: Id, icon_name: &'static str, label: &'static str, active: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.96);
    let acc = accent();
    let fg = if active { BG } else { Color::WHITE.with_alpha(TEXT_SECONDARY.a + (1.0 - TEXT_SECONDARY.a) * h) };
    row()
        .id(me)
        .grow(1.0)
        .h(30.0)
        .gap(6.0)
        .radius(8.0)
        .center()
        .scale(press)
        .bg(if active { acc } else { Color::WHITE.with_alpha(0.07 * h) })
        .child(icon(icon_name, 13.5, fg))
        .child(text(label, bold(12.5, fg)))
}

fn close_button<'a>(ui: &mut Ui, liquid: bool) -> El<'a> {
    let me = id("pane-close");
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.92);
    let base_alpha = if liquid { 0.07 } else { 0.04 };
    row()
        .id(me)
        .size(30.0, 30.0)
        .no_shrink()
        .radius(9.0)
        .center()
        .bg(Color::WHITE.with_alpha(base_alpha + 0.09 * h))
        .scale(s)
        .child(icon("close", 13.5, Color::WHITE.with_alpha(TEXT_SECONDARY.a + (1.0 - TEXT_SECONDARY.a) * h)))
}

fn lyrics_header<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, liquid: bool) -> El<'a> {
    let mut bar = row()
        .pad(12.0, 14.0, 8.0, 14.0)
        .gap(10.0)
        .justify_between()
        .align_center();

    if let Some(song) = shell.current.clone() {
        let artist = song.artist_names();
        let cover = shell.covers(scale).get(&song.thumbnail, 32.0, 32.0);
        let art = match cover {
            Some(c) => image(c).size(32.0, 32.0).radius(7.0),
            None => div().size(32.0, 32.0).no_shrink().radius(7.0).bg(if liquid { Color::WHITE.with_alpha(0.08) } else { SURFACE }),
        };
        bar = bar
            .child(
                row()
                    .gap(9.0)
                    .min_w(0.0)
                    .grow(1.0)
                    .align_center()
                    .child(art)
                    .child(
                        col()
                            .gap(1.0)
                            .min_w(0.0)
                            .grow(1.0)
                            .child(text(song.title, bold(13.0, TEXT).lines(1)))
                            .child(text(artist, font(11.0, TEXT_SECONDARY).lines(1))),
                    ),
            )
            .child(super::lyrics_menu::chip(ui, id("pane-lyrics-src"), source_name(shell)));
    } else {
        bar = bar.child(text("LYRICS", bold(11.0, TEXT_TERTIARY).tracking(0.08)));
    }
    bar
}

// the name on the source chip, the source in use or what's happening
pub(super) fn source_name(shell: &Shell) -> String {
    match &shell.lyrics {
        super::LyricsState::Found(l) if shell.lyrics_source.is_none() => format!("Auto · {}", l.provider_name),
        super::LyricsState::Found(l) => l.provider_name.clone(),
        super::LyricsState::Finding => "Looking...".into(),
        _ => "Pick a source".into(),
    }
}

// the pane's lyrics are 24px lines scaled by the user's preference, with generous horizontal padding so 1.06x active scale never clips left- or right-aligned lines
fn pane_lyrics(shell: &Shell) -> lyrics::LyricsLook {
    let scale_pref = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let size = (24.0 * scale_pref).clamp(18.0, 34.0);
    let side_pad = (size * 1.15).max(28.0);
    let video_docked = shell.video_mode;
    lyrics::LyricsLook {
        view: id("pane-lyrics"),
        size,
        gap: size * 0.85,
        pad: (if video_docked { 6.0 } else { 10.0 }, side_pad, 48.0, side_pad),
        follow_at: if video_docked { 0.04 } else { 0.32 },
        blur_step: 2.5,
        blur_enabled: shell.settings.lyrics_blur && element_blur_enabled(&shell.settings),
        high_bloom: high_bloom_enabled(&shell.settings),
        romanize: romanize_enabled(&shell.settings),
        animations: animations_enabled(&shell.settings),
        bloom_shader: shell.lyrics_bloom.clone(),
        edge_fade: false,
    }
}

fn queue<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, liquid: bool) -> El<'a> {
    // the cross and a finished drag change the queue before the rows are built from it
    if let Some(i) = (shell.index + 1..shell.queue.len()).find(|i| ui.clicked(id_at("queue-remove", *i))) {
        shell.remove_from_queue(i);
    }
    let after = shell.index + 1;
    let drag = ui.reorder(id("pane-queue"), shell.queue.len().saturating_sub(after).min(60), QUEUE_PITCH, |k| id_at("queue-grip", after + k));
    if let Some((from, to, _)) = drag.dropped {
        shell.move_in_queue(after + from, after + to);
    }
    let list = col().scroll_y(id("pane-queue")).grow(1.0).min_h(0.0).gap(2.0).pad(12.0, 14.0, 28.0, 14.0);
    let Some(song) = shell.current.clone() else {
        return list.child(
            col()
                .p(16.0)
                .radius(13.0)
                .gap(6.0)
                .bg(if liquid { Color::WHITE.with_alpha(0.06) } else { SURFACE })
                .child(text("Queue is quiet", bold(14.0, TEXT)))
                .child(text("Play any track from Home or Search to build your queue.", font(12.5, TEXT_SECONDARY).line_height(1.4))),
        );
    };

    let acc = accent();
    let anim = animations_enabled(&shell.settings);
    let cover = cover_fade::cover(ui, id("pane-cover"), &song.thumbnail, anim, |u| shell.images.get(&shell.backend, u, 48.0, 48.0, scale));
    let art = cover.stack(48.0, 48.0, 9.0, div().radius(9.0).bg(SURFACE_ELEVATED));
    let card_bg = if liquid { Color::WHITE.with_alpha(0.08) } else { SURFACE };

    let is_playing = shell.playing();
    let now_eyebrow = row()
        .justify_between()
        .align_center()
        .margin(0.0, 2.0, 6.0, 2.0)
        .child(text("NOW PLAYING", bold(10.5, TEXT_TERTIARY).tracking(0.08)))
        .child(
            row()
                .gap(5.0)
                .align_center()
                .child(div().size(6.0, 6.0).radius(3.0).bg(if is_playing { acc } else { TEXT_TERTIARY }))
                .child(text(if is_playing { "Playing" } else { "Paused" }, bold(10.5, if is_playing { acc } else { TEXT_TERTIARY }))),
        );

    let now = row()
        .gap(11.0)
        .p(10.0)
        .radius(13.0)
        .align_center()
        .bg(card_bg)
        .margin(0.0, 0.0, 14.0, 0.0)
        .child(div().w(3.0).h(32.0).radius(1.5).no_shrink().bg(acc))
        .child(art)
        .child(
            col()
                .gap(2.0)
                .min_w(0.0)
                .grow(1.0)
                .child(text(song.title.clone(), bold(13.5, TEXT).lines(1)))
                .child(text(song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1))),
        );

    let mut list = list.child(now_eyebrow).child(now);
    let upcoming: Vec<(usize, cadenza_core::youtube::models::SongItem)> = shell.queue.iter().cloned().enumerate().skip(shell.index + 1).take(60).collect();
    if upcoming.is_empty() {
        // youtube's radio for the song fills this in a moment after it starts
        return list.child(text("Finding what plays next...", font(12.5, TEXT_SECONDARY)).margin(4.0, 2.0, 0.0, 2.0));
    }

    let up_next_header = row()
        .justify_between()
        .align_center()
        .margin(0.0, 2.0, 6.0, 2.0)
        .child(text("UP NEXT", bold(10.5, TEXT_TERTIARY).tracking(0.08)))
        .child(text(format!("{} tracks", upcoming.len()), font(11.0, TEXT_TERTIARY)));
    list = list.child(up_next_header);

    for (k, (i, next)) in upcoming.into_iter().enumerate() {
        let me = id_at("queue-row", i);
        if ui.context_clicked(me) {
            super::sheet::open_queued(shell, next.clone(), i, me, ui.input.pointer);
        }
        let h = hover(ui, me);
        let cover = shell.covers(scale).get(&next.thumbnail, 42.0, 42.0);
        let art = match cover {
            Some(c) => image(c).size(42.0, 42.0).radius(9.0),
            None => div().size(42.0, 42.0).no_shrink().radius(9.0).bg(SURFACE),
        };
        let shift = ui.reorder_shift(&drag, k, id(&next.id), QUEUE_PITCH);
        let lifted = drag.lifts(k);
        // the buttons stay while the pointer is on them, since that takes the hover off the row itself
        let shown = ui.anim(sub(me, 3), if ui.pointer_in(me) || lifted { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
        let row_hover = if liquid { Color::WHITE.with_alpha(0.09 * h) } else { SURFACE.with_alpha(0.95 * h) };
        let mut r = row()
            .id(me)
            .gap(11.0)
            .p(6.0)
            .radius(10.0)
            .align_center()
            .bg(row_hover)
            .child(art)
            .child(
                col()
                    .gap(2.0)
                    .min_w(0.0)
                    .grow(1.0)
                    .child(text(next.title.clone(), font(13.0, TEXT).lines(1)))
                    .child(text(next.artist_names(), font(11.5, TEXT_SECONDARY).lines(1))),
            );
        if shown > 0.01 {
            r = r.child(super::queue::small_button(ui, id_at("queue-remove", i), "close", shown));
            if shell.steer.is_none() {
                r = r.child(super::queue::small_button(ui, id_at("queue-grip", i), "list", shown));
            }
        }
        if lifted {
            r = r.bg(SURFACE_ELEVATED).shadow(10.0, 24.0, Color::BLACK.with_alpha(0.42)).scale(1.02);
        }
        list = list.child(r.offset(0.0, shift));
    }
    list
}

// docked 16:9 Music Video mini-player pinned above the sidebar lyrics when full player is minimized
fn docked_video_card<'a>(shell: &Shell, ui: &mut Ui, pane_w: f32) -> Option<El<'a>> {
    if !shell.video_mode {
        return None;
    }
    let w = (pane_w - 28.0).max(200.0);
    let aspect = shell.video_aspect().clamp(1.2, 2.2);
    let h = (w / aspect).clamp(130.0, 255.0);
    let exp_id = id("pane-video-expand");
    let close_id = id("pane-video-close");
    let lit = hover(ui, exp_id).max(hover(ui, close_id));
    let close_lit = hover(ui, close_id);

    let body = match shell.yt_video_image {
        Some(tex) => image(tex).w_full().h_full().radius(12.0),
        None => row()
            .w_full()
            .h_full()
            .center()
            .bg(Color::BLACK.with_alpha(0.55))
            .child(text(if shell.video_loading { "Loading video…" } else { "Music video" }, font(12.0, TEXT_SECONDARY))),
    };

    let overlay_controls = row()
        .absolute(Some(8.0), Some(8.0), None, Some(8.0))
        .justify_between()
        .align_center()
        .opacity(0.45 + 0.55 * lit)
        .child(
            row()
                .px(8.0)
                .py(4.0)
                .gap(5.0)
                .radius(7.0)
                .align_center()
                .bg(Color::BLACK.with_alpha(0.62))
                .child(icon("expand", 11.0, TEXT))
                .child(text("Expand", bold(10.5, TEXT))),
        )
        .child(
            row()
                .id(close_id)
                .size(24.0, 24.0)
                .radius(7.0)
                .center()
                .bg(Color::BLACK.with_alpha(0.62 + 0.20 * close_lit))
                .child(icon("close", 10.5, TEXT)),
        );

    Some(
        div()
            .id(exp_id)
            .w(w)
            .h(h)
            .no_shrink()
            .radius(12.0)
            .margin(4.0, 14.0, 10.0, 14.0)
            .bg(Color::BLACK)
            .stroke(1.0, Color::WHITE.with_alpha(0.12 + 0.14 * lit))
            .shadow(8.0, 22.0, Color::BLACK.with_alpha(0.42))
            .clip()
            .child(body)
            .child(overlay_controls),
    )
}

// windows and linux place their window controls in the top-right corner, so keep the pane header below them
fn header_top(mac: bool) -> f32 {
    if mac || crate::system::MOBILE { 16.0 } else { super::window_controls::BOTTOM + 8.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_mac_pane_header_clears_window_controls() {
        assert_eq!(header_top(true), 16.0);
        assert!(header_top(false) > super::super::window_controls::BOTTOM);
    }
}
