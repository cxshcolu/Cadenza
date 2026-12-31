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
    followed_artists_count: usize,
    synced_unlocked_badges: &[String],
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
        .self_start()
        .wrap()
        .p(4.0)
        .gap(6.0)
        .radius(14.0)
        .bg(if lg { Color::WHITE.with_alpha(0.06) } else { SURFACE })
        .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.14 } else { 0.08 }))
        .margin(0.0, 0.0, 18.0, 0.0);
    for (i, (label, _)) in periods.iter().enumerate() {
        let me = id_at("stats-page-pill", i);
        let on = i == selected_idx;
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.96);
        period_strip = period_strip.child(
            row()
                .id(me)
                .h(32.0)
                .px(14.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(if on {
                    Color::WHITE.with_alpha(0.95)
                } else {
                    Color::WHITE.with_alpha(0.06 * lit)
                })
                .scale(press)
                .child(text(
                    label.clone(),
                    bold(12.5, if on { BG } else { TEXT_SECONDARY.lerp(TEXT, lit) }),
                )),
        );
    }
    page = page.child(period_strip);

    // Compact Monthly Wrapped banner — visible only during the last 3 days of the month (Mobile-only experience)
    if crate::shell::stats::days_remaining_in_month() <= 3 {
        let month_title = if snap.recap.month_label.is_empty() {
            "Your Monthly Wrapped is available".to_string()
        } else {
            format!("Your {} Wrapped is available", snap.recap.month_label)
        };
        let wrapped_banner = row()
            .w_full()
            .pad(12.0, 16.0, 12.0, 16.0)
            .margin(0.0, 0.0, 18.0, 0.0)
            .gap(12.0)
            .radius(14.0)
            .align_center()
            .bg(acc.with_alpha(if lg { 0.14 } else { 0.10 }))
            .stroke(1.0, acc.with_alpha(0.38))
            .child(
                row()
                    .w(34.0)
                    .h(34.0)
                    .radius(10.0)
                    .center()
                    .no_shrink()
                    .bg(acc.with_alpha(0.20))
                    .child(icon("sparkles", 16.0, acc)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(month_title, bold(13.5, TEXT).lines(1)))
                    .child(text(
                        "Check it out on Cadenza Mobile — Monthly Wrapped is only available on mobile.",
                        font(12.0, TEXT_SECONDARY).lines(1),
                    )),
            )
            .child(
                row()
                    .px(10.0)
                    .py(4.0)
                    .radius(8.0)
                    .no_shrink()
                    .bg(acc.with_alpha(0.18))
                    .child(text("MOBILE ONLY", bold(10.0, acc).tracking(0.08))),
            );
        page = page.child(wrapped_banner);
    }

    let recap = periods[selected_idx].1;
    let days = recap.minutes / 1440;
    let hours = (recap.minutes % 1440) / 60;
    let mins = recap.minutes % 60;
    let time_val = if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    };
    let avg_min = if recap.plays > 0 {
        recap.minutes as f32 / recap.plays as f32
    } else {
        0.0
    };
    let time_sub = if days > 0 {
        format!("{:.1}h total · {:.1}m/play", recap.minutes as f32 / 60.0, avg_min)
    } else if recap.plays > 0 {
        format!("{} min · {:.1}m/play", recap.minutes, avg_min)
    } else {
        "Active playback only".to_string()
    };
    let streak_val = format!("{}d", snap.current_streak_days);
    let streak_sub = format!("Best: {} days", snap.longest_streak_days);

    let _ = local_count;
    let usable = (frame.width - frame.content_x - frame.gutter).max(320.0);
    let wide = usable > 780.0;

    // 1. Hero KPI strip (4 equal-width glass/slate metric cards)
    let kpis: [(&str, String, String, &'static str); 4] = [
        ("TOTAL PLAYS", recap.plays.to_string(), recap.month_label.clone(), "play"),
        ("TIME LISTENED", time_val, time_sub, "clock"),
        ("LISTENING STREAK", streak_val, streak_sub, "flame"),
        (
            "LIKED SONGS",
            format!("{}", snap.liked_songs.len()),
            "Saved favorites".to_string(),
            "heart",
        ),
    ];

    let mut kpi_row = row().w_full().gap(14.0).margin(0.0, 0.0, 18.0, 0.0);
    if !wide {
        kpi_row = kpi_row.wrap();
    }
    for (k, (eyebrow, value, sub_label, ic)) in kpis.into_iter().enumerate() {
        let mut card = col()
            .w_pct(if wide { 0.25 } else { 0.48 })
            .grow(1.0)
            .min_w(0.0)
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
                            .no_shrink()
                            .bg(if k == 0 { acc.with_alpha(0.18) } else { Color::WHITE.with_alpha(0.06) })
                            .child(icon(ic, 13.5, if k == 0 { acc } else { TEXT_SECONDARY })),
                    ),
            )
            .child(text(value, bold(28.0, TEXT).tracking(-0.04).lines(1)))
            .child(text(sub_label, font(12.0, TEXT_SECONDARY).lines(1)));
        if lg {
            card = card.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
        }
        kpi_row = kpi_row.child(card);
    }
    page = page.child(kpi_row);

    // 1a. Balanced Bento Row: Interactive Mouse-Hover 12-Week Heatmap (left) + Top Artist Milestone Card (right)
    {
        let mut counts_84 = vec![0usize; 84];
        let mut dates_84 = vec![String::new(); 84];
        let src_len = snap.daily_plays.len();
        let take_n = src_len.min(84);
        let offset = 84 - take_n;
        for (i, (date_str, count)) in snap.daily_plays[src_len - take_n..].iter().enumerate() {
            counts_84[offset + i] = *count;
            dates_84[offset + i] = date_str.clone();
        }
        let active_days_count = counts_84.iter().filter(|&&c| c > 0).count();
        let (peak_idx, peak_plays) = counts_84
            .iter()
            .enumerate()
            .max_by_key(|&(_, &c)| c)
            .map(|(i, &c)| (i, c))
            .unwrap_or((0, 0));
        let max_cell = peak_plays.max(1) as f32;

        // Build real interactive 12-column × 7-row mouse-hover cells
        let mut hovered_info: Option<(String, usize)> = None;
        let mut cols_row = row().w_full().gap(5.0);
        for col_i in 0..12usize {
            let mut week_col = col().grow(1.0).min_w(0.0).gap(5.0);
            for row_i in 0..7usize {
                let idx = col_i * 7 + row_i;
                let c = counts_84[idx];
                let cell_id = id_at("stats-heat-cell", idx);
                let h = hover(ui, cell_id);
                if h > 0.25 {
                    let d = dates_84.get(idx).cloned().unwrap_or_default();
                    hovered_info = Some((d, c));
                }
                let base_color = if c == 0 {
                    Color::WHITE.with_alpha(0.055)
                } else {
                    let t = (c as f32 / max_cell).clamp(0.0, 1.0);
                    acc.with_alpha(0.24 + 0.76 * t.sqrt())
                };
                let cell_color = base_color.lerp(Color::WHITE, 0.22 * h);
                let border_alpha = if h > 0.1 {
                    0.75 * h
                } else if c > 0 && c == peak_plays {
                    0.42
                } else {
                    0.05
                };
                let cell = div()
                    .id(cell_id)
                    .w_full()
                    .h(14.0)
                    .radius(4.0)
                    .bg(cell_color)
                    .stroke(1.0, Color::WHITE.with_alpha(border_alpha))
                    .scale(1.0 + 0.12 * h);
                week_col = week_col.child(cell);
            }
            cols_row = cols_row.child(week_col);
        }

        let status_label = if let Some((ref d_str, cnt)) = hovered_info {
            let noun = if cnt == 1 { "play" } else { "plays" };
            if d_str.is_empty() {
                format!("{cnt} {noun}")
            } else {
                format!("{d_str} · {cnt} {noun}")
            }
        } else if peak_plays > 0 {
            let day_str = dates_84.get(peak_idx).map(String::as_str).unwrap_or("");
            if day_str.is_empty() {
                format!("{active_days_count} active days · Peak: {peak_plays} plays")
            } else {
                format!("{active_days_count} active days · Peak: {peak_plays} ({day_str})")
            }
        } else {
            "No plays in last 12 weeks".to_string()
        };

        let mut legend = row().gap(4.0).align_center().child(text("Less", font(11.0, TEXT_TERTIARY)));
        for alpha in [0.06f32, 0.28, 0.52, 0.76, 1.0] {
            let swatch_col = if alpha < 0.1 {
                Color::WHITE.with_alpha(0.06)
            } else {
                acc.with_alpha(alpha)
            };
            legend = legend.child(div().size(11.0, 11.0).radius(3.0).bg(swatch_col));
        }
        legend = legend.child(text("More", font(11.0, TEXT_TERTIARY)));

        let mut heatmap_card = col()
            .w_pct(if wide && recap.top_artists.first().is_some() { 0.65 } else { 1.0 })
            .grow(1.0)
            .min_w(0.0)
            .p(20.0)
            .gap(14.0)
            .radius(18.0)
            .bg(if lg { Color::WHITE.with_alpha(0.065) } else { SURFACE })
            .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.18 } else { 0.07 }))
            .child(
                row()
                    .w_full()
                    .align_center()
                    .justify_between()
                    .gap(10.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(text("Listening Activity", bold(17.5, TEXT).tracking(-0.02)))
                            .child(text(
                                status_label,
                                font(12.0, if hovered_info.is_some() { acc } else { TEXT_SECONDARY }).lines(1),
                            )),
                    )
                    .child(legend.no_shrink()),
            )
            .child(cols_row)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text("12 weeks ago", font(11.0, TEXT_TERTIARY)))
                    .child(text("Hover any day to inspect", font(10.5, TEXT_TERTIARY)))
                    .child(text("Today", font(11.0, TEXT_TERTIARY))),
            );
        if lg {
            heatmap_card = heatmap_card
                .glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat())
                .clip();
        }

        // Dedicated Top Artist Milestone spotlight card paired beside the heatmap
        let milestone_card_opt = recap.top_artists.first().filter(|_| recap.plays > 0).map(|top_artist| {
            let pct = ((top_artist.plays as f32 / recap.plays as f32) * 100.0)
                .round()
                .clamp(1.0, 100.0) as usize;
            let tier_label = if top_artist.plays >= 100 {
                "Superfan"
            } else if top_artist.plays >= 25 {
                "Top Listener"
            } else {
                "Rising Fan"
            };
            let pill_id = id("stats-top-artist-milestone");
            let lit = hover(ui, pill_id);
            let press = bounce(ui, pill_id, 1.015, 0.97);
            if ui.clicked(pill_id) {
                if let Some(aid) = top_artist.id.as_ref().filter(|s| !s.is_empty()) {
                    action = StatsAction::Artist(aid.clone(), top_artist.name.clone());
                }
            }
            let artist_thumb = recap
                .top_songs
                .iter()
                .find(|e| {
                    e.song.artists.iter().any(|ar| {
                        ar.name.eq_ignore_ascii_case(&top_artist.name)
                            || (top_artist.id.is_some() && ar.id == top_artist.id)
                    })
                })
                .map(|s| s.song.thumbnail.as_str())
                .filter(|t| !t.is_empty());
            let avatar_img = artist_thumb.and_then(|u| covers.get(u, 60.0, 60.0));
            let initial = top_artist
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "♪".into());
            let avatar = div()
                .size(60.0, 60.0)
                .radius(30.0)
                .bg(SURFACE_ELEVATED)
                .stroke(1.8, acc.with_alpha(0.75))
                .no_shrink()
                .clip()
                .child(match avatar_img {
                    Some(img) => image(img).size(60.0, 60.0),
                    None => row().w_full().h_full().center().child(text(initial, bold(22.0, acc))),
                });

            let mut card = col()
                .id(pill_id)
                .w_pct(if wide { 0.35 } else { 1.0 })
                .grow(1.0)
                .min_w(0.0)
                .p(20.0)
                .gap(14.0)
                .radius(18.0)
                .justify_between()
                .bg(acc.with_alpha(0.10 + 0.05 * lit))
                .stroke(1.0, acc.with_alpha(0.32 + 0.22 * lit))
                .scale(press)
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(
                            row()
                                .gap(6.0)
                                .align_center()
                                .child(icon("sparkles", 13.0, acc))
                                .child(text("TOP ARTIST MILESTONE", bold(10.0, acc).tracking(0.09))),
                        )
                        .child(
                            row()
                                .px(8.0)
                                .py(3.0)
                                .radius(999.0)
                                .bg(acc.with_alpha(0.18))
                                .child(text(tier_label, bold(10.0, acc))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .gap(14.0)
                        .align_center()
                        .child(avatar)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(4.0)
                                .child(text_raw(top_artist.name.as_str(), bold(20.0, TEXT).tracking(-0.03).lines(1)))
                                .child(text(
                                    format!("{}% of your listening · {} plays", pct, top_artist.plays),
                                    font(12.5, TEXT_SECONDARY).lines(1),
                                )),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(text("Click to open artist profile", font(11.5, TEXT_TERTIARY)))
                        .child(icon("chevron", 12.0, acc)),
                );
            if lg {
                card = card.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
            }
            card
        });

        let bento = if wide {
            let mut r = row().w_full().gap(16.0).margin(0.0, 0.0, 18.0, 0.0).child(heatmap_card);
            if let Some(mc) = milestone_card_opt {
                r = r.child(mc);
            }
            r
        } else {
            let mut c = col().w_full().gap(14.0).margin(0.0, 0.0, 18.0, 0.0).child(heatmap_card);
            if let Some(mc) = milestone_card_opt {
                c = c.child(mc);
            }
            c
        };
        page = page.child(bento);
    }

    // 1b. Expandable/collapsible 32 Cadenza Badges dropdown
    let badges = crate::shell::stats::evaluate_badges(
        snap,
        has_account,
        has_discord,
        uses_lossless,
        followed_artists_count,
        local_count,
        synced_unlocked_badges,
    );
    let badges_card = crate::shell::stats::render_badges_dropdown(ui, &badges, "page-badges-toggle")
        .margin(0.0, 0.0, 18.0, 0.0);
    page = page.child(badges_card);

    // 2. Two-column equal 50/50 analytics grid: Top Artists (left) + Top Tracks (right)
    let max_artist_plays = recap.top_artists.first().map(|a| a.plays).unwrap_or(1).max(1) as f32;
    let mut artists_panel = col()
        .w_pct(if wide { 0.5 } else { 1.0 })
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
        .w_pct(if wide { 0.5 } else { 1.0 })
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
