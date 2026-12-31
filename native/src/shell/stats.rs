// Listening Stats & Recap page inside Preferences, powered by LibrarySnapshot

use super::settings::{card_group, page_title, row_divider, section_title};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, ACCENT, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::library::{LibrarySnapshot, MonthRecap};

pub(crate) struct BadgeDef {
    pub title: &'static str,
    pub desc: &'static str,
    pub unlocked: bool,
    pub hex: u32,
}

/// Evaluates all 16 Cadenza Badges from lifetime listening, library, streak, and account milestones.
pub(crate) fn evaluate_badges(
    snap: &LibrarySnapshot,
    has_account: bool,
    has_discord: bool,
    uses_lossless: bool,
) -> Vec<BadgeDef> {
    let lifetime_plays = snap.all_time_recap.plays.max(snap.recap.plays);
    let top_track_plays = snap
        .all_time_recap
        .top_songs
        .first()
        .or_else(|| snap.recap.top_songs.first())
        .map(|s| s.plays)
        .unwrap_or(0);
    let best_streak = snap.longest_streak_days.max(snap.current_streak_days);

    vec![
        BadgeDef { title: "Early Supporter", desc: "Signed in with a Cadenza account", unlocked: has_account, hex: 0xf5a623 },
        BadgeDef { title: "On Repeat", desc: "Play a single track 25+ times", unlocked: top_track_plays >= 25, hex: 0xf472b6 },
        BadgeDef { title: "Obsessed", desc: "Play a single track 100+ times", unlocked: top_track_plays >= 100, hex: 0xec4899 },
        BadgeDef { title: "Audiophile", desc: "Enable lossless audio quality", unlocked: uses_lossless, hex: 0x38bdf8 },
        BadgeDef { title: "Curator", desc: "Create 3 or more playlists", unlocked: snap.playlists.len() >= 3, hex: 0x34d399 },
        BadgeDef { title: "Collector", desc: "Like 50 or more tracks", unlocked: snap.liked_ids.len() >= 50, hex: 0xf87171 },
        BadgeDef { title: "100 Club", desc: "Reach 100 total plays", unlocked: lifetime_plays >= 100, hex: 0xfbbf24 },
        BadgeDef { title: "500 Club", desc: "Reach 500 total plays", unlocked: lifetime_plays >= 500, hex: 0xf59e0b },
        BadgeDef { title: "1K Club", desc: "Reach 1,000 total plays", unlocked: lifetime_plays >= 1000, hex: 0xf8fafc },
        BadgeDef { title: "5K Legend", desc: "Reach 5,000 total plays", unlocked: lifetime_plays >= 5000, hex: 0xa78bfa },
        BadgeDef { title: "Night Owl", desc: "15+ late-night plays (11 PM–5 AM)", unlocked: snap.night_owl_plays >= 15, hex: 0x818cf8 },
        BadgeDef { title: "Early Bird", desc: "15+ morning plays (5 AM–9 AM)", unlocked: snap.early_bird_plays >= 15, hex: 0xfcd34d },
        BadgeDef { title: "Streak Starter", desc: "Maintain a 3-day listening streak", unlocked: best_streak >= 3, hex: 0xfb923c },
        BadgeDef { title: "Dedicated", desc: "Maintain a 7-day listening streak", unlocked: best_streak >= 7, hex: 0xf97316 },
        BadgeDef { title: "Unstoppable", desc: "Maintain a 30-day listening streak", unlocked: best_streak >= 30, hex: 0xef4444 },
        BadgeDef { title: "Connected", desc: "Connect Discord or Cadenza Connect", unlocked: has_discord, hex: 0x60a5fa },
    ]
}

/// Formats an uppercase month label like "MARCH 2026" into a compact pill like "Mar 2026".
pub(crate) fn format_month_pill(label: &str) -> String {
    let mut parts = label.split_whitespace();
    let Some(m) = parts.next() else {
        return "This Month".to_string();
    };
    let short_m = if m.len() >= 3 {
        let mut ch = m[..3].chars();
        match ch.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str().to_lowercase()),
            None => m.to_string(),
        }
    } else {
        m.to_string()
    };
    match parts.next() {
        Some(y) => format!("{short_m} {y}"),
        None => short_m,
    }
}

/// Renders the expandable/collapsible 16-badge dropdown card.
pub(crate) fn render_badges_dropdown<'a>(
    ui: &mut Ui,
    badges: &[BadgeDef],
    prefix: &'static str,
) -> El<'a> {
    let acc = crate::theme::accent();
    let toggle_id = id(prefix);
    let mem_id = id(match prefix {
        "prefs-badges-toggle" => "prefs-badges-open",
        _ => "page-badges-open",
    });
    let grid_id = id(match prefix {
        "prefs-badges-toggle" => "prefs-badges-grid",
        _ => "page-badges-grid",
    });

    let expanded = {
        let cur = *ui.memory::<bool>(mem_id);
        let next = if ui.clicked(toggle_id) { !cur } else { cur };
        *ui.memory::<bool>(mem_id) = next;
        next
    };

    let unlocked_count = badges.iter().filter(|b| b.unlocked).count();
    let total_count = badges.len();
    let toggle_lit = hover(ui, toggle_id);

    let header = row()
        .id(toggle_id)
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(10.0)
        .radius(12.0)
        .align_center()
        .justify_between()
        .bg(Color::WHITE.with_alpha(0.03 + 0.05 * toggle_lit))
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(
                    row()
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .bg(acc.with_alpha(0.16))
                        .child(icon("sparkles", 14.0, acc)),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(text("Cadenza Badges", bold(13.5, TEXT)))
                        .child(text(
                            format!("{unlocked_count} / {total_count} unlocked"),
                            font(11.5, TEXT_SECONDARY),
                        )),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .align_center()
                .px(10.0)
                .py(5.0)
                .radius(8.0)
                .bg(Color::WHITE.with_alpha(0.06 + 0.06 * toggle_lit))
                .child(text(
                    if expanded { "Collapse" } else { "View all" },
                    bold(11.5, TEXT_SECONDARY.lerp(TEXT, toggle_lit)),
                ))
                .child(icon(
                    if expanded { "close" } else { "chevron" },
                    11.0,
                    TEXT_SECONDARY.lerp(TEXT, toggle_lit),
                )),
        );

    let mut card = card_group().pad(10.0, 12.0, 10.0, 12.0).gap(10.0).child(header);

    if !expanded {
        // Collapsed state: show top earned badge pills
        let earned: Vec<&BadgeDef> = badges.iter().filter(|b| b.unlocked).take(5).collect();
        if earned.is_empty() {
            card = card.child(
                text(
                    "Listen, like tracks, and build streaks to unlock Cadenza badges.",
                    font(12.0, TEXT_TERTIARY),
                )
                .margin(0.0, 4.0, 2.0, 6.0),
            );
        } else {
            let mut preview = row().w_full().gap(7.0).wrap().px(4.0);
            for b in earned {
                let tint = Color::hex(b.hex);
                preview = preview.child(
                    row()
                        .px(10.0)
                        .py(6.0)
                        .gap(6.0)
                        .radius(10.0)
                        .align_center()
                        .bg(tint.with_alpha(0.14))
                        .stroke(1.0, tint.with_alpha(0.42))
                        .child(div().size(6.5, 6.5).radius(3.25).bg(tint))
                        .child(text(b.title, bold(11.5, TEXT))),
                );
            }
            if unlocked_count > 5 {
                preview = preview.child(
                    row()
                        .px(9.0)
                        .py(6.0)
                        .radius(10.0)
                        .align_center()
                        .bg(Color::WHITE.with_alpha(0.06))
                        .child(text(format!("+{} more", unlocked_count - 5), bold(11.0, TEXT_SECONDARY))),
                );
            }
            card = card.child(preview);
        }
    } else {
        // Expanded state: scrollable grid of all 16 badges
        let mut grid = col()
            .scroll_y(grid_id)
            .w_full()
            .max_h(268.0)
            .gap(8.0)
            .pad(2.0, 4.0, 4.0, 4.0);

        for chunk in badges.chunks(2) {
            let mut r = row().w_full().gap(8.0);
            for b in chunk {
                let tint = Color::hex(b.hex);
                let tile = row()
                    .grow(1.0)
                    .min_w(0.0)
                    .p(10.0)
                    .gap(9.0)
                    .radius(11.0)
                    .align_center()
                    .bg(if b.unlocked {
                        tint.with_alpha(0.13)
                    } else {
                        Color::WHITE.with_alpha(0.03)
                    })
                    .stroke(
                        1.0,
                        if b.unlocked {
                            tint.with_alpha(0.45)
                        } else {
                            Color::WHITE.with_alpha(0.07)
                        },
                    )
                    .child(
                        row()
                            .size(26.0, 26.0)
                            .radius(8.0)
                            .center()
                            .no_shrink()
                            .bg(if b.unlocked {
                                tint.with_alpha(0.22)
                            } else {
                                Color::WHITE.with_alpha(0.05)
                            })
                            .child(if b.unlocked {
                                icon("check", 12.0, tint)
                            } else {
                                div().size(7.0, 7.0).radius(3.5).bg(Color::WHITE.with_alpha(0.22))
                            }),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(
                                b.title,
                                bold(12.0, if b.unlocked { TEXT } else { TEXT_TERTIARY }).lines(1),
                            ))
                            .child(text(
                                b.desc,
                                font(10.5, if b.unlocked { TEXT_SECONDARY } else { TEXT_TERTIARY }).lines(1),
                            )),
                    );
                r = r.child(tile);
            }
            if chunk.len() == 1 {
                r = r.child(div().grow(1.0).min_w(0.0));
            }
            grid = grid.child(r);
        }
        card = card.child(grid);
    }

    card
}

pub(super) fn render<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    let Some(snap) = shell.library.snapshot() else {
        return col()
            .w_full()
            .child(page_title("Listening Stats"))
            .child(text("Loading your library stats...", font(13.0, TEXT_SECONDARY)));
    };

    let acc = crate::theme::accent();

    // Build period selector list: All Time + current month + previous months from history
    let mut periods: Vec<(String, &MonthRecap)> = Vec::with_capacity(2 + snap.monthly_recaps.len());
    periods.push(("All Time".to_string(), &snap.all_time_recap));
    periods.push((format_month_pill(&snap.recap.month_label), &snap.recap));
    for m in &snap.monthly_recaps {
        periods.push((format_month_pill(&m.month_label), m));
    }

    let selected_idx: usize = {
        let mut cur = *ui.memory::<usize>(id("prefs-stats-period"));
        for i in 0..periods.len() {
            if ui.clicked(id_at("prefs-stats-pill", i)) {
                cur = i;
            }
        }
        if cur >= periods.len() {
            cur = 0;
        }
        *ui.memory::<usize>(id("prefs-stats-period")) = cur;
        cur
    };

    let (active_pill_label, recap) = &periods[selected_idx];
    let total_mins = recap.minutes;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    let time_label = if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    };

    let subtitle = if selected_idx == 0 {
        "Your all-time listening activity on this computer.".to_string()
    } else if recap.month_label.is_empty() {
        format!("Recap for {active_pill_label}")
    } else {
        format!("Recap for {}", recap.month_label)
    };

    // Period selector pills strip
    let mut period_strip = row()
        .scroll_x(id("prefs-stats-periods"))
        .w_full()
        .gap(7.0)
        .margin(0.0, 0.0, 14.0, 0.0);
    for (i, (label, _)) in periods.iter().enumerate() {
        let me = id_at("prefs-stats-pill", i);
        let on = i == selected_idx;
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.96);
        period_strip = period_strip.child(
            row()
                .id(me)
                .h(30.0)
                .px(12.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(if on {
                    acc.with_alpha(0.22)
                } else {
                    Color::WHITE.with_alpha(0.04 + 0.06 * lit)
                })
                .stroke(
                    1.0,
                    if on {
                        acc.with_alpha(0.72)
                    } else {
                        Color::WHITE.with_alpha(0.08 + 0.08 * lit)
                    },
                )
                .scale(press)
                .child(text(
                    label.clone(),
                    bold(11.5, if on { TEXT } else { TEXT_SECONDARY.lerp(TEXT, lit) }),
                )),
        );
    }

    // Monthly Wrapped is Mobile-only: show a clean availability notice during the last 7 days of the month
    let days_left = days_remaining_in_month();
    let wrapped_notice = (days_left <= 7).then(|| {
        let month_title = if snap.recap.month_label.is_empty() {
            "Your Monthly Wrapped is ready".to_string()
        } else {
            format!("Your {} Wrapped is ready", snap.recap.month_label)
        };
        row()
            .w_full()
            .p(14.0)
            .margin(0.0, 0.0, 12.0, 0.0)
            .gap(12.0)
            .radius(14.0)
            .align_center()
            .bg(acc.with_alpha(0.10))
            .stroke(1.0, acc.with_alpha(0.36))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(text("AVAILABLE ON MOBILE", bold(9.5, acc).tracking(0.10)))
                    .child(text(month_title, bold(14.5, TEXT).lines(1)))
                    .child(text(
                        "Open Cadenza on your phone to watch your interactive Monthly Wrapped.",
                        font(12.0, TEXT_SECONDARY).lines(2),
                    )),
            )
    });

    // 16 Cadenza Badges inside expandable/collapsible dropdown
    let has_account = !shell
        .settings
        .prefs
        .pointer("/account/cadenzaId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .is_empty();
    let has_discord = !shell
        .settings
        .prefs
        .pointer("/integrations/discord/accessToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .is_empty()
        || shell.connect_session.is_some();
    let uses_lossless = shell.settings.audio_quality == "lossless";
    let badges = evaluate_badges(snap, has_account, has_discord, uses_lossless);
    let badges_card = render_badges_dropdown(ui, &badges, "prefs-badges-toggle");

    let streak_val = format!("{}d", snap.current_streak_days);
    let streak_sub = format!("Streak · Best {}d", snap.longest_streak_days);

    let kpis = row()
        .w_full()
        .gap(10.0)
        .wrap()
        .child(kpi_card("Listening time", time_label))
        .child(kpi_card("Total plays", recap.plays.to_string()))
        .child(kpi_card_owned(streak_sub, streak_val))
        .child(kpi_card("Liked tracks", snap.liked_ids.len().to_string()))
        .child(kpi_card("Playlists", snap.playlists.len().to_string()));

    let max_artist = recap.top_artists.first().map(|a| a.plays).unwrap_or(1).max(1) as f32;
    let mut artists_card = card_group().pad(12.0, 14.0, 12.0, 14.0).gap(10.0);
    if recap.top_artists.is_empty() {
        artists_card = artists_card.child(text("Play a few songs to see your top artists.", font(12.5, TEXT_TERTIARY)));
    } else {
        for a in recap.top_artists.iter().take(5) {
            let frac = (a.plays as f32 / max_artist).clamp(0.05, 1.0);
            artists_card = artists_card.child(
                col()
                    .w_full()
                    .gap(5.0)
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .child(text(a.name.clone(), bold(13.0, TEXT).lines(1)))
                            .child(text(format!("{} plays", a.plays), font(11.5, TEXT_SECONDARY))),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(6.0)
                            .radius(3.0)
                            .bg(Color::WHITE.with_alpha(0.07))
                            .clip()
                            .child(div().h_full().w_pct(frac).radius(3.0).bg(ACCENT)),
                    ),
            );
        }
    }

    let mut tracks_card = card_group();
    if recap.top_songs.is_empty() {
        tracks_card = tracks_card
            .pad(12.0, 14.0, 12.0, 14.0)
            .child(text("No listening history yet.", font(12.5, TEXT_TERTIARY)));
    } else {
        for (i, entry) in recap.top_songs.iter().take(5).enumerate() {
            if i > 0 {
                tracks_card = tracks_card.child(row_divider());
            }
            tracks_card = tracks_card.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(12.0)
                    .align_center()
                    .child(text(format!("{}", i + 1), bold(12.5, ACCENT)).w(18.0))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(entry.song.title.clone(), bold(13.5, TEXT).lines(1)))
                            .child(text(entry.song.artist_names(), font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(text(format!("{}", entry.plays), bold(12.5, TEXT_SECONDARY))),
            );
        }
    }

    col()
        .w_full()
        .child(page_title("Listening Stats"))
        .child(text(subtitle, font(12.5, TEXT_SECONDARY)).margin(-8.0, 0.0, 12.0, 2.0))
        .child(period_strip)
        .child_opt(wrapped_notice)
        .child(kpis)
        .child(section_title("BADGES"))
        .child(badges_card)
        .child(section_title("TOP ARTISTS"))
        .child(artists_card)
        .child(section_title("TOP TRACKS"))
        .child(tracks_card)
}

fn kpi_card<'a>(label: &'static str, value: String) -> El<'a> {
    kpi_card_owned(label.to_string(), value)
}

fn kpi_card_owned<'a>(label: String, value: String) -> El<'a> {
    col()
        .grow(1.0)
        .min_w(118.0)
        .radius(12.0)
        .bg(Color::hex(0x1c202b))
        .stroke(1.0, Color::WHITE.with_alpha(0.05))
        .pad(14.0, 16.0, 14.0, 16.0)
        .gap(4.0)
        .child(text(value, bold(20.0, TEXT).tracking(-0.02)))
        .child(text(label, font(11.5, TEXT_SECONDARY).lines(1)))
}

/// Days left in the current calendar month (0 on the last day, 6 a week before).
fn days_remaining_in_month() -> u32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Howard Hinnant civil-from-days algorithm (UTC)
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let days_in_month: u32 = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => 30,
    };
    days_in_month.saturating_sub(day)
}
