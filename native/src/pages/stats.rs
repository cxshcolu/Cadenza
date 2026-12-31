// Dedicated Statistics page in Cadenza: listening overview, top artists with proportion bars, top tracks, and library totals

use super::shelves::Frame;
use super::Covers;
use crate::gfx::{Color, Fill, Rect};
use crate::theme::{bold, font, BG, SURFACE, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, text_raw, El, Painter, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::library::LibrarySnapshot;
use cadenza_core::youtube::models::{SongItem, YTItem};

pub enum StatsAction {
    None,
    Play(Vec<SongItem>, usize),
    Artist(String, String),
    Menu(YTItem),
}

pub fn view<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    frame: &Frame,
    snap: Option<&'a LibrarySnapshot>,
    local_count: usize,
    has_account: bool,
    has_discord: bool,
    uses_lossless: bool,
) -> (El<'a>, StatsAction) {
    let mut action = StatsAction::None;
    let acc = crate::theme::accent();
    let lg = crate::theme::is_liquid_glass();

    let mut page = col()
        .scroll_y(id("stats"))
        .w_full()
        .h_full()
        .pad(88.0, frame.gutter, 136.0, frame.content_x);

    let header = col()
        .gap(4.0)
        .margin(0.0, 0.0, 24.0, 0.0)
        .child(text("LISTENING INSIGHTS", bold(11.0, acc).tracking(0.10)))
        .child(text("Statistics", bold(42.0, TEXT).tracking(-0.04)));
    page = page.child(header);

    let Some(snap) = snap else {
        return (
            page.child(text("Loading your listening stats…", font(14.5, TEXT_SECONDARY))),
            action,
        );
    };

    // Previous Months selector pills: All Time + current month + previous months from history
    let mut periods: Vec<(String, &cadenza_core::library::MonthRecap)> =
        Vec::with_capacity(2 + snap.monthly_recaps.len());
    periods.push(("All Time".to_string(), &snap.all_time_recap));
    periods.push((
        crate::shell::stats::format_month_pill(&snap.recap.month_label),
        &snap.recap,
    ));
    for m in &snap.monthly_recaps {
        periods.push((crate::shell::stats::format_month_pill(&m.month_label), m));
    }

    let selected_idx: usize = {
        let mut cur = *ui.memory::<usize>(id("stats-page-period"));
        for i in 0..periods.len() {
            if ui.clicked(id_at("stats-page-pill", i)) {
                cur = i;
            }
        }
        if cur >= periods.len() {
            cur = 0;
        }
        *ui.memory::<usize>(id("stats-page-period")) = cur;
        cur
    };

    let mut period_strip = row()
        .scroll_x(id("stats-page-periods"))
        .w_full()
        .gap(8.0)
        .margin(0.0, 0.0, 18.0, 0.0);
    for (i, (label, _)) in periods.iter().enumerate() {
        let me = id_at("stats-page-pill", i);
        let on = i == selected_idx;
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.96);
        period_strip = period_strip.child(
            row()
                .id(me)
                .h(34.0)
                .px(14.0)
                .radius(11.0)
                .center()
                .no_shrink()
                .bg(if on {
                    acc.with_alpha(0.22)
                } else if lg {
                    Color::WHITE.with_alpha(0.06 + 0.06 * lit)
                } else {
                    SURFACE.lerp(SURFACE_ELEVATED, lit)
                })
                .stroke(
                    1.0,
                    if on {
                        acc.with_alpha(0.75)
                    } else {
                        Color::WHITE.with_alpha(if lg { 0.16 } else { 0.08 })
                    },
                )
                .scale(press)
                .child(text(
                    label.clone(),
                    bold(12.5, if on { TEXT } else { TEXT_SECONDARY.lerp(TEXT, lit) }),
                )),
        );
    }
    page = page.child(period_strip);

    let recap = periods[selected_idx].1;
    let hours = recap.minutes / 60;
    let mins = recap.minutes % 60;
    let time_val = if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    };
    let streak_val = format!("{}d", snap.current_streak_days);
    let streak_sub = format!("Best: {} days", snap.longest_streak_days);

    let _ = local_count;
    // 1. Hero KPI strip (4 glass/slate metric cards including Listening Streak)
    let kpis: [(&str, String, String, &'static str); 4] = [
        ("TOTAL PLAYS", recap.plays.to_string(), recap.month_label.clone(), "play"),
        ("TIME LISTENED", time_val, "Active playback".to_string(), "clock"),
        ("LISTENING STREAK", streak_val, streak_sub, "sparkles"),
        (
            "LIKED SONGS",
            format!("{}", snap.liked_songs.len()),
            "Saved favorites".to_string(),
            "heart",
        ),
    ];

    let mut kpi_row = row().w_full().gap(14.0).wrap().margin(0.0, 0.0, 18.0, 0.0);
    for (k, (eyebrow, value, sub_label, ic)) in kpis.into_iter().enumerate() {
        let mut card = col()
            .grow(1.0)
            .min_w(180.0)
            .p(18.0)
            .gap(8.0)
            .radius(16.0)
            .bg(if lg { Color::WHITE.with_alpha(0.07) } else { SURFACE })
            .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.18 } else { 0.07 }))
            .child(
                row()
                    .w_full()
                    .align_center()
                    .justify_between()
                    .child(text(eyebrow, bold(10.5, if k == 0 { acc } else { TEXT_TERTIARY }).tracking(0.08)))
                    .child(
                        row()
                            .size(28.0, 28.0)
                            .radius(8.0)
                            .center()
                            .bg(if k == 0 { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.06) })
                            .child(icon(ic, 13.5, if k == 0 { acc } else { TEXT_SECONDARY })),
                    ),
            )
            .child(text(value, bold(30.0, TEXT).tracking(-0.04)))
            .child(text(sub_label, font(12.0, TEXT_SECONDARY).lines(1)));
        if lg {
            card = card.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
        }
        kpi_row = kpi_row.child(card);
    }
    page = page.child(kpi_row);

    // 1b. Expandable/collapsible 16 Cadenza Badges dropdown
    let badges = crate::shell::stats::evaluate_badges(snap, has_account, has_discord, uses_lossless);
    let badges_card = crate::shell::stats::render_badges_dropdown(ui, &badges, "page-badges-toggle")
        .margin(0.0, 0.0, 20.0, 0.0);
    page = page.child(badges_card);

    // 2. Two-column analytics grid: Top Artists (left) + Top Tracks (right)
    let usable = (frame.width - frame.content_x - frame.gutter).max(320.0);
    let wide = usable > 780.0;

    // Top Artists panel with animated proportion bars
    let max_artist_plays = recap.top_artists.first().map(|a| a.plays).unwrap_or(1).max(1) as f32;
    let mut artists_panel = col()
        .grow(1.0)
        .min_w(0.0)
        .p(20.0)
        .gap(12.0)
        .radius(18.0)
        .bg(if lg { Color::WHITE.with_alpha(0.065) } else { SURFACE })
        .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.18 } else { 0.07 }))
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .margin(0.0, 0.0, 4.0, 0.0)
                .child(text("Top Artists", bold(18.0, TEXT).tracking(-0.03)))
                .child(text(recap.month_label.clone(), font(12.0, TEXT_TERTIARY))),
        );

    if recap.top_artists.is_empty() {
        artists_panel = artists_panel.child(
            text("Listen to more tracks to see your top artists.", font(13.5, TEXT_TERTIARY)).margin(8.0, 0.0, 8.0, 0.0),
        );
    } else {
        for (i, artist) in recap.top_artists.iter().take(8).enumerate() {
            let me = id_at("stats-artist", i);
            let lit = hover(ui, me);
            if ui.clicked(me) {
                if let Some(aid) = artist.id.as_ref().filter(|s| !s.is_empty()) {
                    action = StatsAction::Artist(aid.clone(), artist.name.clone());
                }
            }
            let frac = (artist.plays as f32 / max_artist_plays).clamp(0.08, 1.0);
            let is_top = i == 0;
            let bar_col = if is_top { acc } else { acc.lerp(Color::WHITE, 0.35).with_alpha(0.72) };
            let bar = paint(move |p: &mut Painter<'_>, r: Rect| {
                p.scene.fill(r, 3.0, Color::WHITE.with_alpha(0.07));
                let fw = (r.w * frac).max(6.0);
                p.scene.fill(
                    Rect::new(r.x, r.y, fw, r.h),
                    3.0,
                    Fill::Linear {
                        from: (r.x, r.y),
                        to: (r.x + fw, r.y),
                        start: bar_col.with_alpha(0.55),
                        end: bar_col,
                    },
                );
            })
            .w_full()
            .h(6.0);

            let artist_thumb = recap
                .top_songs
                .iter()
                .map(|e| &e.song)
                .chain(snap.liked_songs.iter())
                .find(|s| {
                    s.artists.iter().any(|ar| {
                        ar.name.eq_ignore_ascii_case(&artist.name)
                            || (artist.id.is_some() && ar.id == artist.id)
                    })
                })
                .map(|s| s.thumbnail.as_str())
                .filter(|t| !t.is_empty());
            let avatar_img = artist_thumb.and_then(|u| covers.get(u, 30.0, 30.0));
            let initial = artist.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "♪".into());
            let avatar = div()
                .size(30.0, 30.0)
                .radius(15.0)
                .bg(SURFACE_ELEVATED)
                .stroke(1.0, Color::WHITE.with_alpha(if is_top { 0.35 } else { 0.14 }))
                .no_shrink()
                .clip()
                .child(match avatar_img {
                    Some(img) => image(img).size(30.0, 30.0),
                    None => row().w_full().h_full().center().child(text(initial, bold(12.0, TEXT_SECONDARY))),
                });

            artists_panel = artists_panel.child(
                col()
                    .id(me)
                    .w_full()
                    .p(8.0)
                    .gap(6.0)
                    .radius(10.0)
                    .bg(Color::WHITE.with_alpha(0.05 * lit))
                    .child(
                        row()
                            .w_full()
                            .align_center()
                            .gap(10.0)
                            .child(
                                row()
                                    .size(24.0, 24.0)
                                    .radius(7.0)
                                    .center()
                                    .no_shrink()
                                    .bg(if is_top { acc.with_alpha(0.22) } else { Color::WHITE.with_alpha(0.06) })
                                    .child(text(format!("{}", i + 1), bold(11.5, if is_top { acc } else { TEXT_SECONDARY }))),
                            )
                            .child(avatar)
                            .child(text_raw(artist.name.as_str(), bold(14.0, TEXT).lines(1)).grow(1.0).min_w(0.0))
                            .child(text(format!("{} plays", artist.plays), font(12.0, TEXT_SECONDARY)).no_shrink()),
                    )
                    .child(bar),
            );
        }
    }
    if lg {
        artists_panel = artists_panel.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
    }

    // Top Tracks panel with covers & play count badges
    let top_songs: Vec<SongItem> = recap.top_songs.iter().take(8).map(|e| e.song.clone()).collect();
    let mut tracks_panel = col()
        .grow(1.0)
        .min_w(0.0)
        .p(20.0)
        .gap(8.0)
        .radius(18.0)
        .bg(if lg { Color::WHITE.with_alpha(0.065) } else { SURFACE })
        .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.18 } else { 0.07 }))
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .margin(0.0, 0.0, 6.0, 0.0)
                .child(text("Most Played Tracks", bold(18.0, TEXT).tracking(-0.03)))
                .child_if(!top_songs.is_empty(), || {
                    let play_id = id("stats-play-top");
                    let lit = hover(ui, play_id);
                    let press = bounce(ui, play_id, 1.03, 0.95);
                    if ui.clicked(play_id) {
                        action = StatsAction::Play(top_songs.clone(), 0);
                    }
                    row()
                        .id(play_id)
                        .h(28.0)
                        .px(11.0)
                        .gap(5.0)
                        .radius(8.0)
                        .align_center()
                        .bg(acc.lerp(Color::WHITE, 0.12 * lit))
                        .scale(press)
                        .child(icon("play", 10.5, BG))
                        .child(text("Play top", bold(11.5, BG)))
                }),
        );

    if recap.top_songs.is_empty() {
        tracks_panel = tracks_panel.child(
            text("Your most replayed tracks will appear here.", font(13.5, TEXT_TERTIARY)).margin(8.0, 0.0, 8.0, 0.0),
        );
    } else {
        for (i, entry) in recap.top_songs.iter().take(8).enumerate() {
            let me = id_at("stats-track", i);
            let lit = hover(ui, me);
            if ui.clicked(me) {
                action = StatsAction::Play(top_songs.clone(), i);
            }
            if ui.context_clicked(me) {
                action = StatsAction::Menu(YTItem::Song(entry.song.clone()));
            }
            let thumb = covers.get(&entry.song.thumbnail, 42.0, 42.0);
            let art = div()
                .size(42.0, 42.0)
                .radius(9.0)
                .bg(SURFACE_ELEVATED)
                .no_shrink()
                .clip()
                .child_opt(thumb.map(|img| image(img).size(42.0, 42.0)));
            tracks_panel = tracks_panel.child(
                row()
                    .id(me)
                    .w_full()
                    .gap(12.0)
                    .p(6.0)
                    .radius(10.0)
                    .align_center()
                    .bg(Color::WHITE.with_alpha(0.055 * lit))
                    .child(text(format!("{}", i + 1), bold(12.0, if i == 0 { acc } else { TEXT_TERTIARY })).w(18.0).no_shrink())
                    .child(art)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text_raw(entry.song.title.as_str(), bold(13.5, TEXT).lines(1)))
                            .child(text(entry.song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1))),
                    )
                    .child(
                        row()
                            .px(9.0)
                            .py(4.0)
                            .radius(7.0)
                            .no_shrink()
                            .bg(if i == 0 { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.06) })
                            .child(text(format!("{}×", entry.plays), bold(11.5, if i == 0 { acc } else { TEXT_SECONDARY }))),
                    ),
            );
        }
    }
    if lg {
        tracks_panel = tracks_panel.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
    }

    let grid = if wide {
        row().w_full().gap(16.0).align_start().child(artists_panel).child(tracks_panel)
    } else {
        col().w_full().gap(16.0).child(artists_panel).child(tracks_panel)
    };
    page = page.child(grid);

    // 3. Collection summary footer strip
    let mut summary_bar = row()
        .w_full()
        .p(16.0)
        .gap(20.0)
        .radius(14.0)
        .margin(16.0, 0.0, 0.0, 0.0)
        .align_center()
        .justify_between()
        .bg(if lg { Color::WHITE.with_alpha(0.05) } else { SURFACE.with_alpha(0.75) })
        .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.14 } else { 0.06 }))
        .child(
            row()
                .gap(24.0)
                .align_center()
                .child(mini_stat("Playlists", snap.playlists.len()))
                .child(mini_stat("Liked songs", snap.liked_songs.len()))
                .child(mini_stat("Recent history", snap.recent_songs.len()))
                .child(mini_stat("Local files", local_count)),
        );
    if lg {
        summary_bar = summary_bar.glass(crate::theme::liquid_blur() * 0.6, crate::theme::liquid_sat()).clip();
    }
    page = page.child(summary_bar);

    (page, action)
}

fn mini_stat<'a>(label: &'static str, value: usize) -> El<'a> {
    row()
        .gap(6.0)
        .align_center()
        .child(text(value.to_string(), bold(14.0, TEXT)))
        .child(text(label, font(12.5, TEXT_SECONDARY)))
}
