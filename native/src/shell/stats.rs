// Listening Stats & Recap page inside Preferences, powered by LibrarySnapshot::recap

use super::settings::{card_group, page_title, row_divider, section_title};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, ACCENT, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, row, text, El};

pub(super) fn render<'a>(shell: &Shell) -> El<'a> {
    let Some(snap) = shell.library.snapshot() else {
        return col()
            .w_full()
            .child(page_title("Listening Stats"))
            .child(text("Loading your library stats...", font(13.0, TEXT_SECONDARY)));
    };

    let recap = &snap.recap;
    let total_mins = recap.minutes;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    let time_label = if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    };

    let subtitle = if recap.month_label.is_empty() {
        "Your listening activity on this computer.".to_string()
    } else {
        format!("Recap for {}", recap.month_label)
    };

    let acc = crate::theme::accent();
    let top_artist_name = recap
        .top_artists
        .first()
        .map(|a| a.name.clone())
        .unwrap_or_else(|| "Keep listening".into());
    let top_song_title = recap
        .top_songs
        .first()
        .map(|s| s.song.title.clone())
        .unwrap_or_else(|| "No top track yet".into());
    let wrapped_month = if recap.month_label.is_empty() {
        "MONTHLY WRAPPED".to_string()
    } else {
        format!("{} WRAPPED", recap.month_label.to_uppercase())
    };
    let wrapped_card = col()
        .w_full()
        .p(16.0)
        .margin(0.0, 0.0, 12.0, 0.0)
        .gap(10.0)
        .radius(16.0)
        .bg(acc.with_alpha(0.11))
        .stroke(1.0, acc.with_alpha(0.40))
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text(wrapped_month, bold(10.5, acc).tracking(0.10)))
                .child(text("CADENZA", bold(10.0, TEXT_TERTIARY).tracking(0.12))),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Top Artist", font(11.0, TEXT_SECONDARY)))
                        .child(text(top_artist_name, bold(16.0, TEXT).lines(1))),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Top Track", font(11.0, TEXT_SECONDARY)))
                        .child(text(top_song_title, bold(16.0, TEXT).lines(1))),
                )
                .child(
                    col()
                        .gap(2.0)
                        .align_end()
                        .child(text("Listened", font(11.0, TEXT_SECONDARY)))
                        .child(text(time_label.clone(), bold(16.0, acc))),
                ),
        );

    let kpis = row()
        .w_full()
        .gap(10.0)
        .child(kpi_card("Listening time", time_label))
        .child(kpi_card("Total plays", recap.plays.to_string()))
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
        .child(text(subtitle, font(12.5, TEXT_SECONDARY)).margin(-8.0, 0.0, 14.0, 2.0))
        .child(wrapped_card)
        .child(kpis)
        .child(section_title("TOP ARTISTS"))
        .child(artists_card)
        .child(section_title("TOP TRACKS"))
        .child(tracks_card)
}

fn kpi_card<'a>(label: &'static str, value: String) -> El<'a> {
    col()
        .grow(1.0)
        .min_w(0.0)
        .radius(12.0)
        .bg(Color::hex(0x1c202b))
        .stroke(1.0, Color::WHITE.with_alpha(0.05))
        .pad(14.0, 16.0, 14.0, 16.0)
        .gap(4.0)
        .child(text(value, bold(20.0, TEXT).tracking(-0.02)))
        .child(text(label, font(11.5, TEXT_SECONDARY)))
}
