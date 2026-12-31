// Listening Stats & Recap page inside Preferences, powered by LibrarySnapshot

use super::settings::{card_group, page_title, row_divider, section_title};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, ACCENT, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::library::{LibrarySnapshot, MonthRecap};

#[derive(Clone, Copy)]
pub(crate) enum BadgeTier {
    Bronze,
    Silver,
    Gold,
    Platinum,
    Legend,
}

impl BadgeTier {
    pub fn label(self) -> &'static str {
        match self {
            BadgeTier::Bronze => "BRONZE",
            BadgeTier::Silver => "SILVER",
            BadgeTier::Gold => "GOLD",
            BadgeTier::Platinum => "PLATINUM",
            BadgeTier::Legend => "LEGEND",
        }
    }

    pub fn color(self) -> Color {
        match self {
            BadgeTier::Bronze => Color::hex(0xcd7f32),
            BadgeTier::Silver => Color::hex(0xcbd5e1),
            BadgeTier::Gold => Color::hex(0xfbbf24),
            BadgeTier::Platinum => Color::hex(0x67e8f9),
            BadgeTier::Legend => Color::hex(0xe879f9),
        }
    }
}

pub(crate) struct BadgeDef {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub progress_text: String,
    pub progress: f32,
    pub unlocked: bool,
    pub hex: u32,
    pub tier: BadgeTier,
    pub icon: &'static str,
}

fn ratio(cur: usize, target: usize) -> f32 {
    if target == 0 {
        return 0.0;
    }
    (cur as f32 / target as f32).clamp(0.0, 1.0)
}

/// Evaluates all 32 Cadenza Badges (1-to-1 parity with Cadenza Mobile), merging permanently synced unlocks from Supabase.
pub(crate) fn evaluate_badges(
    snap: &LibrarySnapshot,
    has_account: bool,
    has_discord: bool,
    uses_lossless: bool,
    followed_artists_count: usize,
    offline_count: usize,
    synced_unlocked: &[String],
) -> Vec<BadgeDef> {
    let lifetime_plays = snap.all_time_recap.plays.max(snap.recap.plays);
    let lifetime_minutes = snap.all_time_recap.minutes.max(snap.recap.minutes);
    let total_hours = lifetime_minutes as f32 / 60.0;
    let month_plays = snap.recap.plays;
    let top_track_plays = snap
        .all_time_recap
        .top_songs
        .first()
        .or_else(|| snap.recap.top_songs.first())
        .map(|s| s.plays)
        .unwrap_or(0);
    let top_artist_plays = snap
        .all_time_recap
        .top_artists
        .first()
        .or_else(|| snap.recap.top_artists.first())
        .map(|a| a.plays)
        .unwrap_or(0);
    let unique_artists = snap
        .all_time_recap
        .unique_artists
        .max(snap.recap.unique_artists)
        .max(snap.all_time_recap.top_artists.len());
    let best_streak = snap.longest_streak_days.max(snap.current_streak_days) as usize;
    let liked_count = snap.liked_ids.len();
    let playlist_count = snap.playlists.len();
    let night_plays = snap.night_owl_plays;

    let mut badges = vec![
        // Community & Setup
        BadgeDef {
            id: "early",
            title: "Early Supporter",
            desc: "Signed in with a Cadenza ID",
            progress_text: if has_account { "Unlocked".into() } else { "Sign in to unlock".into() },
            progress: if has_account { 1.0 } else { 0.0 },
            unlocked: has_account,
            hex: 0xf5a623,
            tier: BadgeTier::Gold,
            icon: "verified",
        },
        BadgeDef {
            id: "connected",
            title: "Connected",
            desc: "Link Discord or pair PC & Phone",
            progress_text: if has_discord { "Connected".into() } else { "Link Discord or Connect".into() },
            progress: if has_discord { 1.0 } else { 0.0 },
            unlocked: has_discord,
            hex: 0x60a5fa,
            tier: BadgeTier::Silver,
            icon: "devices",
        },
        BadgeDef {
            id: "audiophile",
            title: "Audiophile",
            desc: "Stream music in Lossless FLAC mode",
            progress_text: if uses_lossless { "Lossless enabled".into() } else { "Switch quality to Lossless".into() },
            progress: if uses_lossless { 1.0 } else { 0.0 },
            unlocked: uses_lossless,
            hex: 0x38bdf8,
            tier: BadgeTier::Gold,
            icon: "hq",
        },
        // Listening Milestones — Plays
        BadgeDef {
            id: "first_spin",
            title: "First Spin",
            desc: "Play your very first track",
            progress_text: format!("{} / 1 play", lifetime_plays.min(1)),
            progress: ratio(lifetime_plays, 1),
            unlocked: lifetime_plays >= 1,
            hex: 0xcd7f32,
            tier: BadgeTier::Bronze,
            icon: "album",
        },
        BadgeDef {
            id: "club_100",
            title: "100 Club",
            desc: "Reach 100 total plays",
            progress_text: format!("{} / 100 plays", lifetime_plays.min(100)),
            progress: ratio(lifetime_plays, 100),
            unlocked: lifetime_plays >= 100,
            hex: 0xfbbf24,
            tier: BadgeTier::Bronze,
            icon: "bolt",
        },
        BadgeDef {
            id: "club_250",
            title: "250 Club",
            desc: "Reach 250 total plays",
            progress_text: format!("{} / 250 plays", lifetime_plays.min(250)),
            progress: ratio(lifetime_plays, 250),
            unlocked: lifetime_plays >= 250,
            hex: 0xcbd5e1,
            tier: BadgeTier::Silver,
            icon: "bolt",
        },
        BadgeDef {
            id: "club_500",
            title: "500 Club",
            desc: "Reach 500 total plays",
            progress_text: format!("{} / 500 plays", lifetime_plays.min(500)),
            progress: ratio(lifetime_plays, 500),
            unlocked: lifetime_plays >= 500,
            hex: 0xfb923c,
            tier: BadgeTier::Silver,
            icon: "bolt",
        },
        BadgeDef {
            id: "club_1k",
            title: "1K Club",
            desc: "Reach 1,000 total plays",
            progress_text: format!("{} / 1,000 plays", lifetime_plays.min(1000)),
            progress: ratio(lifetime_plays, 1000),
            unlocked: lifetime_plays >= 1000,
            hex: 0xfbbf24,
            tier: BadgeTier::Gold,
            icon: "badge",
        },
        BadgeDef {
            id: "club_2500",
            title: "2.5K Legend",
            desc: "Reach 2,500 total plays",
            progress_text: format!("{} / 2,500 plays", lifetime_plays.min(2500)),
            progress: ratio(lifetime_plays, 2500),
            unlocked: lifetime_plays >= 2500,
            hex: 0x67e8f9,
            tier: BadgeTier::Platinum,
            icon: "starCircle",
        },
        BadgeDef {
            id: "club_5k",
            title: "5K Legend",
            desc: "Reach 5,000 total plays",
            progress_text: format!("{} / 5,000 plays", lifetime_plays.min(5000)),
            progress: ratio(lifetime_plays, 5000),
            unlocked: lifetime_plays >= 5000,
            hex: 0x38bdf8,
            tier: BadgeTier::Platinum,
            icon: "sparkles",
        },
        BadgeDef {
            id: "club_10k",
            title: "10K Icon",
            desc: "Reach 10,000 total plays",
            progress_text: format!("{} / 10,000 plays", lifetime_plays.min(10000)),
            progress: ratio(lifetime_plays, 10000),
            unlocked: lifetime_plays >= 10000,
            hex: 0xe879f9,
            tier: BadgeTier::Legend,
            icon: "trophy",
        },
        // Listening Milestones — Hours
        BadgeDef {
            id: "binge_listener",
            title: "Binge Listener",
            desc: "Listen for 10+ total hours",
            progress_text: format!("{:.1} / 10h listened", total_hours.min(10.0)),
            progress: ratio(lifetime_minutes, 600),
            unlocked: lifetime_minutes >= 600,
            hex: 0xcd7f32,
            tier: BadgeTier::Bronze,
            icon: "headphones",
        },
        BadgeDef {
            id: "marathoner",
            title: "Marathoner",
            desc: "Listen for 50+ total hours",
            progress_text: format!("{:.1} / 50h listened", total_hours.min(50.0)),
            progress: ratio(lifetime_minutes, 3000),
            unlocked: lifetime_minutes >= 3000,
            hex: 0x2dd4bf,
            tier: BadgeTier::Gold,
            icon: "hourglass",
        },
        BadgeDef {
            id: "centurion",
            title: "Centurion",
            desc: "Listen for 100+ total hours",
            progress_text: format!("{:.1} / 100h listened", total_hours.min(100.0)),
            progress: ratio(lifetime_minutes, 6000),
            unlocked: lifetime_minutes >= 6000,
            hex: 0x67e8f9,
            tier: BadgeTier::Platinum,
            icon: "timelapse",
        },
        // Devotion & Habits
        BadgeDef {
            id: "on_repeat",
            title: "On Repeat",
            desc: "Play one track 25+ times",
            progress_text: format!("{} / 25 plays on #1 track", top_track_plays.min(25)),
            progress: ratio(top_track_plays, 25),
            unlocked: top_track_plays >= 25,
            hex: 0xf472b6,
            tier: BadgeTier::Silver,
            icon: "repeatOne",
        },
        BadgeDef {
            id: "obsessed",
            title: "Obsessed",
            desc: "Play one track 50+ times",
            progress_text: format!("{} / 50 plays on #1 track", top_track_plays.min(50)),
            progress: ratio(top_track_plays, 50),
            unlocked: top_track_plays >= 50,
            hex: 0xfb7185,
            tier: BadgeTier::Gold,
            icon: "infinity",
        },
        BadgeDef {
            id: "loyal_fan",
            title: "Loyal Fan",
            desc: "Play one artist 100+ times",
            progress_text: format!("{} / 100 plays on #1 artist", top_artist_plays.min(100)),
            progress: ratio(top_artist_plays, 100),
            unlocked: top_artist_plays >= 100,
            hex: 0x67e8f9,
            tier: BadgeTier::Platinum,
            icon: "heart",
        },
        BadgeDef {
            id: "night_owl",
            title: "Night Owl",
            desc: "20+ plays between 11 PM and 4 AM",
            progress_text: format!("{} / 20 late-night plays", night_plays.min(20)),
            progress: ratio(night_plays, 20),
            unlocked: night_plays >= 20,
            hex: 0xa78bfa,
            tier: BadgeTier::Silver,
            icon: "moon",
        },
        BadgeDef {
            id: "weekend_warrior",
            title: "Weekend Warrior",
            desc: "Rack up 50+ plays this month",
            progress_text: format!("{} / 50 plays this month", month_plays.min(50)),
            progress: ratio(month_plays, 50),
            unlocked: month_plays >= 50,
            hex: 0xfb923c,
            tier: BadgeTier::Silver,
            icon: "weekend",
        },
        // Streaks
        BadgeDef {
            id: "streak_3",
            title: "Streak Starter",
            desc: "Hit a 3-day listening streak",
            progress_text: format!("{} / 3 day streak", best_streak.min(3)),
            progress: ratio(best_streak, 3),
            unlocked: best_streak >= 3,
            hex: 0xf97316,
            tier: BadgeTier::Bronze,
            icon: "flame",
        },
        BadgeDef {
            id: "streak_7",
            title: "Dedicated",
            desc: "Hit a 7-day listening streak",
            progress_text: format!("{} / 7 day streak", best_streak.min(7)),
            progress: ratio(best_streak, 7),
            unlocked: best_streak >= 7,
            hex: 0xef4444,
            tier: BadgeTier::Silver,
            icon: "flame",
        },
        BadgeDef {
            id: "streak_14",
            title: "Fortnight Flow",
            desc: "Hit a 14-day listening streak",
            progress_text: format!("{} / 14 day streak", best_streak.min(14)),
            progress: ratio(best_streak, 14),
            unlocked: best_streak >= 14,
            hex: 0xfbbf24,
            tier: BadgeTier::Gold,
            icon: "bolt",
        },
        BadgeDef {
            id: "streak_30",
            title: "Unstoppable",
            desc: "Hit a 30-day listening streak",
            progress_text: format!("{} / 30 day streak", best_streak.min(30)),
            progress: ratio(best_streak, 30),
            unlocked: best_streak >= 30,
            hex: 0xe879f9,
            tier: BadgeTier::Legend,
            icon: "medal",
        },
        // Library & Curation
        BadgeDef {
            id: "curator",
            title: "Curator",
            desc: "Create 3 or more playlists",
            progress_text: format!("{} / 3 playlists", playlist_count.min(3)),
            progress: ratio(playlist_count, 3),
            unlocked: playlist_count >= 3,
            hex: 0x34d399,
            tier: BadgeTier::Bronze,
            icon: "queueMusic",
        },
        BadgeDef {
            id: "archivist",
            title: "Archivist",
            desc: "Create 10 or more playlists",
            progress_text: format!("{} / 10 playlists", playlist_count.min(10)),
            progress: ratio(playlist_count, 10),
            unlocked: playlist_count >= 10,
            hex: 0x10b981,
            tier: BadgeTier::Gold,
            icon: "libraryFilled",
        },
        BadgeDef {
            id: "collector",
            title: "Collector",
            desc: "Save 50+ liked songs",
            progress_text: format!("{} / 50 liked songs", liked_count.min(50)),
            progress: ratio(liked_count, 50),
            unlocked: liked_count >= 50,
            hex: 0xf87171,
            tier: BadgeTier::Silver,
            icon: "heartFilled",
        },
        BadgeDef {
            id: "hoarder",
            title: "Hoarder",
            desc: "Save 200+ liked songs",
            progress_text: format!("{} / 200 liked songs", liked_count.min(200)),
            progress: ratio(liked_count, 200),
            unlocked: liked_count >= 200,
            hex: 0xec4899,
            tier: BadgeTier::Gold,
            icon: "diamond",
        },
        BadgeDef {
            id: "offline_ready",
            title: "Offline Ready",
            desc: "Keep 10+ local or offline songs",
            progress_text: format!("{} / 10 offline songs", offline_count.min(10)),
            progress: ratio(offline_count, 10),
            unlocked: offline_count >= 10,
            hex: 0x38bdf8,
            tier: BadgeTier::Silver,
            icon: "downloadDone",
        },
        // Discovery
        BadgeDef {
            id: "superfan",
            title: "Superfan",
            desc: "Follow 5+ artists",
            progress_text: format!("{} / 5 followed artists", followed_artists_count.min(5)),
            progress: ratio(followed_artists_count, 5),
            unlocked: followed_artists_count >= 5,
            hex: 0xcd7f32,
            tier: BadgeTier::Bronze,
            icon: "personAdd",
        },
        BadgeDef {
            id: "taste_maker",
            title: "Taste Maker",
            desc: "Follow 10+ artists",
            progress_text: format!("{} / 10 followed artists", followed_artists_count.min(10)),
            progress: ratio(followed_artists_count, 10),
            unlocked: followed_artists_count >= 10,
            hex: 0xfbbf24,
            tier: BadgeTier::Gold,
            icon: "grid",
        },
        BadgeDef {
            id: "explorer",
            title: "Explorer",
            desc: "Listen to 50+ unique artists",
            progress_text: format!("{} / 50 unique artists", unique_artists.min(50)),
            progress: ratio(unique_artists, 50),
            unlocked: unique_artists >= 50,
            hex: 0x818cf8,
            tier: BadgeTier::Silver,
            icon: "compass",
        },
        BadgeDef {
            id: "sonic_voyager",
            title: "Sonic Voyager",
            desc: "Listen to 150+ unique artists",
            progress_text: format!("{} / 150 unique artists", unique_artists.min(150)),
            progress: ratio(unique_artists, 150),
            unlocked: unique_artists >= 150,
            hex: 0x67e8f9,
            tier: BadgeTier::Platinum,
            icon: "globe",
        },
    ];
    if !synced_unlocked.is_empty() {
        for b in &mut badges {
            if !b.unlocked && synced_unlocked.iter().any(|id| id == b.id) {
                b.unlocked = true;
                b.progress = 1.0;
                b.progress_text = "Unlocked (Synced)".to_string();
            }
        }
    }
    badges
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

/// Renders the expandable/collapsible 32-badge dropdown card with custom Badge icons, tier pills, and live progress bars.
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
    let total_count = badges.len().max(1);
    let completion = (unlocked_count as f32 / total_count as f32).clamp(0.0, 1.0);
    let toggle_lit = hover(ui, toggle_id);

    let header = row()
        .id(toggle_id)
        .w_full()
        .px(12.0)
        .py(11.0)
        .gap(12.0)
        .radius(13.0)
        .align_center()
        .justify_between()
        .bg(Color::WHITE.with_alpha(0.03 + 0.05 * toggle_lit))
        .child(
            row()
                .gap(12.0)
                .align_center()
                .child(
                    row()
                        .size(34.0, 34.0)
                        .radius(11.0)
                        .center()
                        .no_shrink()
                        .bg(acc.with_alpha(0.16))
                        .stroke(1.0, acc.with_alpha(0.42))
                        .child(icon("badge", 17.5, acc)),
                )
                .child(
                    col()
                        .gap(4.0)
                        .child(
                            row()
                                .gap(8.0)
                                .align_center()
                                .child(text("Cadenza Badges", bold(14.5, TEXT)))
                                .child(
                                    row()
                                        .px(7.0)
                                        .py(2.0)
                                        .radius(6.0)
                                        .bg(acc.with_alpha(0.16))
                                        .child(text(
                                            format!("{unlocked_count} / {total_count}"),
                                            bold(10.5, acc),
                                        )),
                                ),
                        )
                        .child(
                            row()
                                .w(160.0)
                                .h(4.0)
                                .radius(2.0)
                                .clip()
                                .bg(Color::WHITE.with_alpha(0.08))
                                .child(div().w((160.0 * completion).max(if unlocked_count > 0 { 6.0 } else { 0.0 })).h(4.0).radius(2.0).bg(acc)),
                        ),
                ),
        )
        .child(
            row()
                .gap(6.0)
                .align_center()
                .px(11.0)
                .py(6.0)
                .radius(9.0)
                .bg(Color::WHITE.with_alpha(0.06 + 0.06 * toggle_lit))
                .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * toggle_lit))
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

    let mut card = card_group().pad(10.0, 12.0, 12.0, 12.0).gap(10.0).child(header);

    if !expanded {
        // Collapsed state: show top earned badge pills with custom Badge icon
        let earned: Vec<&BadgeDef> = badges.iter().filter(|b| b.unlocked).take(6).collect();
        if earned.is_empty() {
            card = card.child(
                text(
                    "Listen, like tracks, follow artists, and build streaks to unlock Cadenza badges.",
                    font(12.0, TEXT_TERTIARY),
                )
                .margin(0.0, 4.0, 2.0, 6.0),
            );
        } else {
            let mut preview = row().w_full().gap(8.0).wrap().px(4.0);
            for b in earned {
                let tier_col = b.tier.color();
                let tint = Color::hex(b.hex);
                preview = preview.child(
                    row()
                        .px(10.0)
                        .py(6.0)
                        .gap(6.5)
                        .radius(10.0)
                        .align_center()
                        .bg(tint.with_alpha(0.13))
                        .stroke(1.0, tier_col.with_alpha(0.42))
                        .child(icon(b.icon, 13.0, tier_col))
                        .child(text(b.title, bold(11.5, TEXT))),
                );
            }
            if unlocked_count > 6 {
                preview = preview.child(
                    row()
                        .px(10.0)
                        .py(6.0)
                        .radius(10.0)
                        .align_center()
                        .bg(Color::WHITE.with_alpha(0.06))
                        .stroke(1.0, Color::WHITE.with_alpha(0.09))
                        .child(text(format!("+{} more", unlocked_count - 6), bold(11.0, TEXT_SECONDARY))),
                );
            }
            card = card.child(preview);
        }
    } else {
        // Expanded state: unlocked badges first, then locked badges with live progress bars
        let mut ordered: Vec<&BadgeDef> = badges.iter().collect();
        ordered.sort_by(|a, b| b.unlocked.cmp(&a.unlocked));

        let mut grid = col()
            .scroll_y(grid_id)
            .w_full()
            .max_h(360.0)
            .gap(9.0)
            .pad(2.0, 4.0, 4.0, 4.0);

        for chunk in ordered.chunks(2) {
            let mut r = row().w_full().gap(10.0);
            for b in chunk {
                let tint = Color::hex(b.hex);
                let tier_col = b.tier.color();
                let fill_pct = if b.unlocked {
                    1.0
                } else {
                    b.progress.clamp(0.0, 1.0)
                };
                let tile = row()
                    .w_pct(0.5)
                    .grow(1.0)
                    .min_w(0.0)
                    .p(11.0)
                    .gap(11.0)
                    .radius(13.0)
                    .align_center()
                    .bg(if b.unlocked {
                        tint.with_alpha(0.12)
                    } else {
                        Color::WHITE.with_alpha(0.03)
                    })
                    .stroke(
                        1.0,
                        if b.unlocked {
                            tier_col.with_alpha(0.46)
                        } else {
                            Color::WHITE.with_alpha(0.07)
                        },
                    )
                    .child(
                        row()
                            .size(36.0, 36.0)
                            .radius(18.0)
                            .center()
                            .no_shrink()
                            .bg(if b.unlocked {
                                tint.with_alpha(0.22)
                            } else {
                                Color::WHITE.with_alpha(0.05)
                            })
                            .stroke(
                                1.2,
                                if b.unlocked {
                                    tier_col.with_alpha(0.75)
                                } else {
                                    Color::WHITE.with_alpha(0.12)
                                },
                            )
                            .child(icon(
                                b.icon,
                                18.0,
                                if b.unlocked { tier_col } else { TEXT_TERTIARY.with_alpha(0.65) },
                            )),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(
                                row()
                                    .w_full()
                                    .gap(6.0)
                                    .align_center()
                                    .justify_between()
                                    .child(
                                        text(
                                            b.title,
                                            bold(12.5, if b.unlocked { TEXT } else { TEXT_SECONDARY }).lines(1),
                                        )
                                        .grow(1.0)
                                        .min_w(0.0),
                                    )
                                    .child(
                                        row()
                                            .px(5.5)
                                            .py(1.5)
                                            .radius(5.0)
                                            .no_shrink()
                                            .bg(if b.unlocked {
                                                tier_col.with_alpha(0.18)
                                            } else {
                                                Color::WHITE.with_alpha(0.05)
                                            })
                                            .child(text(
                                                b.tier.label(),
                                                bold(8.5, if b.unlocked { tier_col } else { TEXT_TERTIARY }).tracking(0.06),
                                            )),
                                    ),
                            )
                            .child(text(
                                b.desc,
                                font(11.0, if b.unlocked { TEXT_SECONDARY } else { TEXT_TERTIARY }).lines(1),
                            ))
                            .child(
                                row()
                                    .w_full()
                                    .gap(8.0)
                                    .align_center()
                                    .margin(2.0, 0.0, 0.0, 0.0)
                                    .child(
                                        row()
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .h(3.5)
                                            .radius(2.0)
                                            .clip()
                                            .bg(Color::WHITE.with_alpha(0.08))
                                            .child_if(fill_pct > 0.0, || {
                                                div()
                                                    .w_pct(fill_pct)
                                                    .h(3.5)
                                                    .radius(2.0)
                                                    .bg(if b.unlocked { tier_col } else { tint.with_alpha(0.65) })
                                            }),
                                    )
                                    .child(
                                        text(
                                            b.progress_text.clone(),
                                            font(10.0, if b.unlocked { tier_col } else { TEXT_TERTIARY }).lines(1),
                                        )
                                        .no_shrink(),
                                    ),
                            ),
                    );
                r = r.child(tile);
            }
            if chunk.len() == 1 {
                r = r.child(div().w_pct(0.5).grow(1.0).min_w(0.0));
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
        .w_full()
        .wrap()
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

    // Monthly Wrapped is Mobile-only: show a clean availability notice during the last 3 days of the month
    let days_left = days_remaining_in_month();
    let wrapped_notice = (days_left <= 3).then(|| {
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

    // 32 Cadenza Badges inside expandable/collapsible dropdown
    let has_account = !super::settings_prefs::registered_id(&shell.settings).is_empty();
    let has_discord = shell
        .settings
        .prefs
        .pointer("/integrations/discord/account")
        .is_some_and(|v| !v.is_null())
        || !shell
            .settings
            .prefs
            .pointer("/integrations/discord/accessToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
        || shell.connect_session.is_some();
    let uses_lossless = shell.settings.audio_quality == "lossless";
    let followed_count = super::settings_prefs::followed_artists(&shell.settings).len();
    let offline_count = shell.local.tracks.len();
    let synced_badges = super::settings_prefs::unlocked_badges(&shell.settings);
    let badges = evaluate_badges(snap, has_account, has_discord, uses_lossless, followed_count, offline_count, &synced_badges);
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

/// Days left in the current local calendar month (0 on the last day, 2 three days before).
pub(crate) fn days_remaining_in_month() -> u32 {
    cadenza_core::library::local_days_remaining_in_month()
}
