// the queue in the full player in the lyrics' place, what already played, the song playing now, then what plays next with shuffle and repeat beside it

use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, HOVER, SURFACE, TEXT};
use crate::ui::{col, div, icon, id, id_at, image, row, sub, text, Curve, El, Id, Ui};
use crate::widgets::{bounce, hover};

// how many songs either side of the current one the list shows
const SHOWN: usize = 60;
const HISTORY: usize = 30;
const THUMB: f32 = 40.0;
const GAP: f32 = 2.0;

// a row is its cover plus its padding, and rows sit this far apart, which is what a drag counts in
const PITCH: f32 = THUMB + 12.0 + GAP;

// the dragged row's own background, solid so the rows it passes don't show through it
const LIFTED: Color = Color::hex(0x2a2a2a);

// one song as the list shows it, its spot in the queue and a key from its id that a drag's slide follows
struct Shown {
    at: usize,
    key: Id,
    title: String,
    artist: String,
    thumbnail: String,
}

// whether the list has been put on the playing song since the queue opened
#[derive(Default)]
struct Placed(bool);

// top is how far down the list starts, and bottom keeps the last rows clear of the corner buttons
pub(super) fn view<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, top: f32, bottom: f32) -> El<'a> {
    // the clear, close, and cross clicks land before the rows are built, so the list shows the queue as it is now
    if ui.clicked(id("fpq-close")) {
        shell.queue_open = false;
    }
    if ui.clicked(id("fpq-clear")) {
        shell.clear_history();
    }
    if let Some(i) = (shell.index + 1..shell.queue.len()).find(|i| ui.clicked(id_at("fpq-remove", *i))) {
        shell.remove_from_queue(i);
    }
    let list_id = id("fpq-list");
    let after = shell.index + 1;
    let ahead = shell.queue.len().saturating_sub(after).min(SHOWN);
    let drag = ui.reorder(list_id, ahead, PITCH, |k| id_at("fpq-grip", after + k));
    if let Some((from, to, _)) = drag.dropped {
        shell.move_in_queue(after + from, after + to);
    }

    let pick = |from: usize, to: usize| -> Vec<Shown> {
        shell.queue.iter().enumerate().take(to).skip(from).map(|(i, s)| Shown { at: i, key: id(&s.id), title: s.title.clone(), artist: s.artist_names(), thumbnail: s.thumbnail.clone() }).collect()
    };
    let history = pick(shell.index.saturating_sub(HISTORY), shell.index);
    let now = pick(shell.index, shell.index + 1);
    let upcoming = pick(after, after + SHOWN);

    let mut list = col().scroll_y(list_id).grow(1.0).min_h(0.0).gap(GAP).pad(0.0, 24.0, bottom, 0.0);
    if !history.is_empty() {
        list = list.child(heading("HISTORY", Some(clear_button(ui))));
        for item in history {
            list = list.child(song_row(shell, ui, scale, item, 0.55, false, None));
        }
    }
    let now_id = sub(list_id, 1);
    let close_id = id("fpq-close");
    let close_lit = hover(ui, close_id);
    let close_press = bounce(ui, close_id, 1.06, 0.92);
    let close_btn = row()
        .id(close_id)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.10 * close_lit))
        .scale(close_press)
        .child(icon("close", 13.0, Color::WHITE.with_alpha(0.72 + 0.28 * close_lit)));
    let now_head = row()
        .w_full()
        .justify_between()
        .align_center()
        .h(36.0)
        .margin(14.0, 0.0, 4.0, 2.0)
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(text("NOW PLAYING", bold(11.0, Color::WHITE.with_alpha(0.55)).tracking(0.09)))
                .child(
                    row()
                        .gap(6.0)
                        .align_center()
                        .child(div().size(6.0, 6.0).radius(3.0).bg(crate::theme::accent()))
                        .child(text(if shell.playing() { "Playing" } else { "Paused" }, bold(10.5, crate::theme::accent()))),
                ),
        )
        .child(close_btn);
    list = list.child(div().id(now_id).w_full().child(now_head));
    for item in now {
        list = list.child(song_row(shell, ui, scale, item, 1.0, true, None));
    }
    let toggles = row().gap(6.0).child(toggle(ui, id("fpq-shuffle"), "shuffle", shell.shuffle)).child(toggle(ui, id("fpq-repeat"), "repeat", shell.repeat));
    let up_next_secs: i64 = shell
        .queue
        .iter()
        .skip(after)
        .filter_map(|s| s.duration)
        .map(|d| d.max(0))
        .sum();
    let up_next_count = shell.queue.len().saturating_sub(after);
    let up_next_meta = if up_next_count == 0 {
        String::new()
    } else if up_next_secs > 0 {
        let mins = up_next_secs / 60;
        let hrs = mins / 60;
        let rem_m = mins % 60;
        if hrs > 0 {
            format!("{up_next_count} tracks · {hrs}h {rem_m}m")
        } else {
            format!("{up_next_count} tracks · {mins}m")
        }
    } else {
        format!("{up_next_count} tracks")
    };
    let up_next_head = row()
        .w_full()
        .justify_between()
        .align_center()
        .h(36.0)
        .margin(14.0, 0.0, 4.0, 2.0)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(text("UP NEXT", bold(11.0, Color::WHITE.with_alpha(0.55)).tracking(0.09)))
                .child_if(!up_next_meta.is_empty(), || {
                    text(up_next_meta.clone(), bold(10.5, crate::theme::accent()))
                }),
        )
        .child(toggles);
    list = list.child(up_next_head);
    if upcoming.is_empty() {
        list = list.child(text("Nothing's queued after this song yet.", font(14.0, Color::WHITE.with_alpha(0.6))).margin(6.0, 0.0, 0.0, 6.0));
    }
    for (k, item) in upcoming.into_iter().enumerate() {
        let shift = ui.reorder_shift(&drag, k, item.key, PITCH);
        list = list.child(song_row(shell, ui, scale, item, 1.0, false, Some((shift, drag.lifts(k)))));
    }
    place_on_now(ui, shell.queue_open, list_id, now_id);
    col().w_full().h_full().pad(top, 0.0, 0.0, 0.0).child(list)
}

// the first time the queue shows after opening, it lands with the playing song at the top and history a scroll up
fn place_on_now(ui: &mut Ui, open: bool, list: Id, now: Id) {
    let memory = sub(list, 2);
    if !open {
        ui.memory::<Placed>(memory).0 = false;
        return;
    }
    if ui.memory::<Placed>(memory).0 {
        return;
    }
    let (Some(view), Some(at)) = (ui.rect(list), ui.rect(now)) else { return };
    let offset = ui.scroll_offset(list);
    ui.scroll_to(list, (at.y - view.y + offset).max(0.0));
    ui.memory::<Placed>(memory).0 = true;
}

fn heading<'a>(words: &'static str, side: Option<El<'a>>) -> El<'a> {
    row()
        .w_full()
        .justify_between()
        .align_center()
        .h(36.0)
        .margin(14.0, 0.0, 4.0, 2.0)
        .child(text(words, bold(11.0, Color::WHITE.with_alpha(0.55)).tracking(0.09)))
        .child_opt(side)
}

// one song with its cover, name and artist, the playing one highlighted with an accent bar and glass tint
fn song_row<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, item: Shown, alpha: f32, playing: bool, upcoming: Option<(f32, bool)>) -> El<'a> {
    let Shown { at: i, title, artist, thumbnail, .. } = item;
    let me = id_at("fpq-row", i);
    if ui.context_clicked(me) {
        if let Some(song) = shell.queue.get(i).cloned() {
            super::sheet::open_queued(shell, song, i, me, ui.input.pointer);
        }
    }
    let acc = crate::theme::accent();
    let lit = hover(ui, me);
    let picture = shell.images.get(&shell.backend, &thumbnail, THUMB, THUMB, scale);
    let art = div()
        .size(THUMB, THUMB)
        .no_shrink()
        .radius(8.0)
        .bg(SURFACE)
        .clip()
        .child_opt(picture.map(|p| image(p).size(THUMB, THUMB)))
        .child_if(playing, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.45)).child(icon("volume", 15.0, acc)));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title, bold(13.5, if playing { acc } else { TEXT }).lines(1)).min_w(0.0))
        .child(text(artist, font(12.0, Color::WHITE.with_alpha(0.6)).lines(1)).min_w(0.0));
    let mut r = row()
        .id(me)
        .gap(11.0)
        .p(6.0)
        .radius(10.0)
        .align_center()
        .opacity(alpha + (1.0 - alpha) * lit)
        .bg(if playing { acc.with_alpha(0.14 + 0.05 * lit) } else { Color::WHITE.with_alpha(0.07 * lit) })
        .stroke(1.0, if playing { acc.with_alpha(0.32) } else { Color::TRANSPARENT })
        .child_if(playing, || div().w(3.0).h(28.0).radius(1.5).no_shrink().bg(acc))
        .child(art)
        .child(words);
    let Some((shift, lifted)) = upcoming else { return r };
    // the buttons stay while the pointer is on them, since that takes the hover off the row itself
    let over = ui.pointer_in(me) || lifted;
    let shown = ui.anim(sub(me, 3), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    if shown > 0.01 {
        r = r.child(small_button(ui, id_at("fpq-remove", i), "close", shown));
        // the steered phone can't be told a new order, so there's nothing to drag
        if shell.steer.is_none() {
            r = r.child(small_button(ui, id_at("fpq-grip", i), "list", shown));
        }
    }
    if lifted {
        r = r.bg(LIFTED).shadow(10.0, 24.0, Color::BLACK.with_alpha(0.4)).scale(1.02).opacity(1.0);
    }
    r.offset(0.0, shift)
}

// a squared-smooth icon button that fades in with its row
pub(super) fn small_button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, shown: f32) -> El<'a> {
    let lit = hover(ui, me);
    row().id(me).size(28.0, 28.0).no_shrink().radius(8.0).center().opacity(shown).bg(Color::WHITE.with_alpha(0.10 * lit)).child(icon(glyph, 13.5, Color::WHITE.with_alpha(0.7 + 0.3 * lit)))
}

// a squared-smooth button beside the history heading that clears played tracks
fn clear_button<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("fpq-clear");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.03, 0.94);
    row()
        .id(me)
        .h(28.0)
        .px(11.0)
        .radius(8.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.08 + 0.08 * lit))
        .stroke(1.0, Color::WHITE.with_alpha(0.10))
        .scale(press)
        .child(text("Clear", bold(11.5, TEXT)))
}

// a squared-smooth toggle button filled with accent when active
fn toggle<'a>(ui: &mut Ui, me: Id, glyph: &'static str, on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.05, 0.92);
    let acc = crate::theme::accent();
    row()
        .id(me)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .bg(if on { acc } else { Color::WHITE.with_alpha(0.10 + 0.10 * lit) })
        .stroke(1.0, if on { Color::TRANSPARENT } else { Color::WHITE.with_alpha(0.10) })
        .scale(press)
        .child(icon(glyph, 13.5, if on { crate::theme::BG } else { TEXT }))
}
