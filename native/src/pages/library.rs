// the library tab, the phone's and the tv's together, filter chips, a listening stats card, category cards with covers peeking out, pinned playlists and the chosen list, with covers picked per playlist

use super::artwork::{self, CoverChoice, CoverStyle, Shape};
use super::shelves::Frame;
use super::{Covers, Opened};
use crate::backend::{Backend, CollectionId, PlaylistEdit, LOCAL_DOWNLOADS_ID, LOCAL_LIKED_ID};
use crate::gfx::Color;
use crate::theme::{bold, font, ACCENT, BG, HOVER, SURFACE, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, sub, text, text_raw, Curve, El, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use cadenza_core::library::{LibrarySnapshot, PlaylistSummary};
use cadenza_core::youtube::models::{PlaylistItem, SongItem, YTItem};

// playlist tile measurements, slightly roomier than home shelves for a dedicated library grid
const TILE_W: f32 = 176.0;
const TILE_PAD: f32 = 8.0;
const ART_SIZE: f32 = TILE_W - TILE_PAD * 2.0;
const ART_RADIUS: f32 = 14.0;
const TILE_GAP: f32 = 14.0;

// cover picker popover measurements and Cadenza translucent glass tile colours
const PANEL_BG: Color = Color::hex(0x14171f);
const PANEL_TILE: Color = Color::rgba(1.0, 1.0, 1.0, 0.065);
const PANEL_LIT: Color = Color::rgba(1.0, 1.0, 1.0, 0.135);
const PICKER_PAD: f32 = 12.0;
const PICKER_W: f32 = 252.0;
const PICKER_ROW_H: f32 = 38.0;
const PICKER_EST_H: f32 = 324.0;

// turns a stored playlist cover value into a drawn style or a picked file path
pub fn parse_cover_choice(raw: Option<&str>) -> Option<CoverChoice> {
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    match CoverStyle::from_key(value) {
        Some(style) => Some(CoverChoice::Generated(style)),
        None => Some(CoverChoice::Picked(value.to_string())),
    }
}

// Smart auto-playlists generated automatically from listening history and likes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartPlaylist {
    MostPlayed,
    RecentlyAdded,
}

// what clicking inside the library page asked the shell to do
#[derive(Clone, Debug)]
pub enum LibraryAction {
    None,
    Open(Opened),
    OpenSmartPlaylist(SmartPlaylist),
    OpenPicker(String),
    ClosePicker,
    SetCover { playlist_id: String, cover: Option<String> },
    PickPicture { playlist_id: String },
    Filter(usize),
    Play(Vec<SongItem>, usize),
    // a right click on a song or a playlist, for its sheet
    Menu(YTItem),
    // the new playlist tile, which opens the playlist sheet
    NewPlaylist,
    // dedicated local files playlist card inside Library (not shown in sidebar)
    OpenLocal,
    TogglePin(String),
    Delete(String),
    EditPlaylist(String),
    QueuePlaylist(String),
    OpenFollowedArtist(String),
    UnfollowArtist(String),
    ImportLink(String),
}

// the chips along the top: Playlists, Followed, Liked, History (Statistics moved to its own sidebar tab)
pub const FILTERS: [&str; 4] = ["Playlists", "Followed", "Liked", "History"];

#[derive(Default)]
pub struct LibraryPage {
    snapshot: Option<LibrarySnapshot>,
    // parsed once whenever a snapshot lands so every frame borrows from self with no allocation
    choices: Vec<Option<CoverChoice>>,
    device_choices: Vec<Option<CoverChoice>>,
    picker: Option<String>,
    filter: usize,
    // a delete waiting for its second press
    delete_armed: Option<String>,
    // most-recently-played playlist IDs first so playing Playlist #2 moves it right after Local files
    recent_playlist_order: Vec<String>,
    // inline shared playlist link importer (YouTube, Spotify, Apple Music, Cadenza share links)
    import_open: bool,
    import_url: String,
}

impl LibraryPage {
    pub fn new() -> Self {
        Self::default()
    }

    // replaces the shown library when a fresh snapshot arrives from the backend
    pub fn accept(&mut self, snapshot: LibrarySnapshot) {
        self.choices = snapshot.playlists.iter().map(|p| parse_cover_choice(p.cover.as_deref())).collect();
        self.device_choices = snapshot.device_playlists.iter().map(|p| parse_cover_choice(p.cover.as_deref())).collect();
        if let Some(open_id) = &self.picker {
            if !snapshot.playlists.iter().any(|p| &p.id == open_id) {
                self.picker = None;
            }
        }
        self.snapshot = Some(snapshot);
    }

    pub fn snapshot(&self) -> Option<&LibrarySnapshot> {
        self.snapshot.as_ref()
    }

    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    pub fn close_picker(&mut self) {
        self.picker = None;
    }

    // moves a played playlist to the front of user playlists (right after Liked songs -> Local files)
    pub fn mark_playlist_played(&mut self, playlist_id: &str) {
        if playlist_id.is_empty() {
            return;
        }
        self.recent_playlist_order.retain(|id| id != playlist_id);
        self.recent_playlist_order.insert(0, playlist_id.to_string());
    }

    // applies a library action, sending cover updates to the backend and handing back any playlist to open
    pub fn handle(&mut self, action: LibraryAction, backend: &Backend) -> Option<Opened> {
        match action {
            LibraryAction::None => None,
            LibraryAction::Open(opened) => {
                self.picker = None;
                Some(opened)
            }
            LibraryAction::OpenPicker(id) => {
                self.picker = if self.picker.as_deref() == Some(id.as_str()) { None } else { Some(id) };
                None
            }
            LibraryAction::ClosePicker => {
                self.picker = None;
                None
            }
            LibraryAction::SetCover { playlist_id, cover } => {
                self.picker = None;
                backend.set_playlist_cover(playlist_id, cover);
                None
            }
            LibraryAction::PickPicture { playlist_id } => {
                self.picker = None;
                backend.pick_playlist_cover(playlist_id);
                None
            }
            LibraryAction::Filter(i) => {
                self.filter = i.min(FILTERS.len() - 1);
                None
            }
            LibraryAction::TogglePin(id) => {
                self.picker = None;
                backend.playlist(PlaylistEdit::TogglePin(id));
                None
            }
            LibraryAction::Delete(id) => {
                if self.delete_armed.as_deref() == Some(id.as_str()) {
                    self.picker = None;
                    self.delete_armed = None;
                    backend.playlist(PlaylistEdit::Delete(id));
                } else {
                    self.delete_armed = Some(id);
                }
                None
            }
            // playing and the song menu are the shell's to do
            // the shell answers these itself
            LibraryAction::Play(..)
            | LibraryAction::OpenSmartPlaylist(_)
            | LibraryAction::Menu(_)
            | LibraryAction::NewPlaylist
            | LibraryAction::OpenLocal
            | LibraryAction::EditPlaylist(_)
            | LibraryAction::QueuePlaylist(_)
            | LibraryAction::OpenFollowedArtist(_)
            | LibraryAction::UnfollowArtist(_)
            | LibraryAction::ImportLink(_) => None,
        }
    }

    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        downloads_count: usize,
        followed_artists: &[String],
    ) -> (El<'a>, LibraryAction) {
        let mut action = LibraryAction::None;
        for i in 0..FILTERS.len() {
            if ui.clicked(id_at("lib-chip", i)) {
                action = LibraryAction::Filter(i);
            }
        }
        // the new playlist tile and inline playlist link importer run before the page borrows &self
        if ui.clicked(id("lib-new")) {
            action = LibraryAction::NewPlaylist;
        }
        if ui.clicked(id("lib-import-toggle")) {
            self.import_open = !self.import_open;
            if self.import_open {
                ui.focus(id("lib-import-url"));
            }
        }
        if ui.clicked(id("lib-import-close")) {
            self.import_open = false;
            self.import_url.clear();
        }
        if ui.clicked(id("lib-import-paste")) {
            if let Some(pasted) = crate::system::paste_text() {
                let trimmed = pasted.trim().to_string();
                if !trimmed.is_empty() {
                    self.import_url.clear();
                    self.import_open = false;
                    action = LibraryAction::ImportLink(trimmed);
                }
            }
        }
        let import_bar_el = if self.import_open {
            let (field, _, submitted) = text_field(
                ui,
                id("lib-import-url"),
                &mut self.import_url,
                TextFieldOpts {
                    placeholder: "Paste YouTube, Spotify, Apple Music, or Cadenza playlist link…",
                    max_len: 1024,
                    icon: Some("link"),
                    clearable: true,
                    radius: 11.0,
                    ..TextFieldOpts::default()
                },
            );
            let url_trim = self.import_url.trim().to_string();
            let can_go = !url_trim.is_empty();
            if (submitted || ui.clicked(id("lib-import-go"))) && can_go {
                action = LibraryAction::ImportLink(url_trim);
                self.import_url.clear();
                self.import_open = false;
            }
            let acc = crate::theme::accent();
            let lg = crate::theme::is_liquid_glass();
            let go_id = id("lib-import-go");
            let go_h = if can_go { hover(ui, go_id) } else { 0.0 };
            let paste_id = id("lib-import-paste");
            let paste_h = hover(ui, paste_id);
            let close_id = id("lib-import-close");
            let close_h = hover(ui, close_id);
            let mut bar = row()
                .w_full()
                .max_w(780.0)
                .gap(8.0)
                .p(10.0)
                .radius(14.0)
                .align_center()
                .margin(14.0, 0.0, 0.0, 0.0)
                .bg(if lg { Color::WHITE.with_alpha(0.08) } else { SURFACE })
                .stroke(1.0, if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.09) })
                .child(div().grow(1.0).min_w(0.0).child(field))
                .child(
                    row()
                        .id(paste_id)
                        .h(38.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(10.0)
                        .center()
                        .no_shrink()
                        .bg(Color::WHITE.with_alpha(0.08 + 0.08 * paste_h))
                        .stroke(1.0, Color::WHITE.with_alpha(0.10 + 0.08 * paste_h))
                        .child(icon("link", 13.0, TEXT))
                        .child(text("Paste & Import", bold(12.0, TEXT))),
                )
                .child(
                    row()
                        .id(go_id)
                        .h(38.0)
                        .px(14.0)
                        .radius(10.0)
                        .center()
                        .no_shrink()
                        .bg(if can_go { acc.lerp(Color::WHITE, 0.10 * go_h) } else { Color::WHITE.with_alpha(0.06) })
                        .child(text("Import", bold(12.5, if can_go { BG } else { TEXT_TERTIARY }))),
                )
                .child(
                    row()
                        .id(close_id)
                        .size(34.0, 34.0)
                        .radius(9.0)
                        .center()
                        .no_shrink()
                        .bg(Color::WHITE.with_alpha(0.05 + 0.08 * close_h))
                        .child(icon("close", 12.0, TEXT_SECONDARY)),
                );
            if lg {
                bar = bar.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
            }
            Some(bar)
        } else {
            None
        };
        let this: &'a Self = self;
        let mobile = crate::system::MOBILE || frame.width < 520.0;
        let top_pad = if mobile { 54.0 } else { 96.0 };
        let bottom_pad = if mobile { 32.0 } else { 120.0 };
        let mut page = col().scroll_y(id("library")).w_full().h_full().pad(top_pad, frame.gutter, bottom_pad, frame.content_x);
        let subtitle = match &this.snapshot {
            None => "Loading your library…".to_string(),
            Some(snap) => library_summary(snap),
        };
        let imp_btn_id = id("lib-import-toggle");
        let imp_h = hover(ui, imp_btn_id);
        let imp_p = bounce(ui, imp_btn_id, 1.03, 0.96);
        let acc = crate::theme::accent();
        let lg = crate::theme::is_liquid_glass();
        let mut import_btn = row()
            .id(imp_btn_id)
            .h(38.0)
            .px(14.0)
            .gap(7.0)
            .radius(11.0)
            .center()
            .no_shrink()
            .bg(if this.import_open {
                acc.with_alpha(0.20)
            } else if lg {
                Color::WHITE.with_alpha(0.08 + 0.06 * imp_h)
            } else {
                SURFACE.lerp(Color::WHITE, 0.08 * imp_h)
            })
            .stroke(
                1.0,
                if this.import_open {
                    acc.with_alpha(0.65)
                } else if lg {
                    crate::theme::liquid_rim()
                } else {
                    Color::WHITE.with_alpha(0.10 + 0.08 * imp_h)
                },
            )
            .scale(imp_p)
            .child(icon("link", 14.0, if this.import_open { acc } else { TEXT }))
            .child(text("Import link", bold(13.0, if this.import_open { acc } else { TEXT })));
        if lg && !this.import_open {
            import_btn = import_btn.glass(crate::theme::liquid_blur() * 0.65, crate::theme::liquid_sat()).clip();
        }
        let header_row = row()
            .w_full()
            .justify_between()
            .align_end()
            .gap(16.0)
            .child(
                col()
                    .min_w(0.0)
                    .child(text("Library", bold(if mobile { 34.0 } else { 44.0 }, TEXT).tracking(-0.05)))
                    .child(text(subtitle, font(14.0, TEXT_SECONDARY)).margin(4.0, 0.0, 0.0, 0.0)),
            )
            .child(import_btn);
        page = page
            .child(header_row)
            .child_opt(import_bar_el)
            .child(chips(ui, this.filter).margin(20.0, 0.0, 0.0, 0.0));
        let Some(snap) = &this.snapshot else {
            return (div().w_full().h_full().child(page.child(skeleton_grid())), action);
        };
        match this.filter {
            0 => {
                let mut tiles = row().wrap().align_start().gap(TILE_GAP).margin(22.0, 0.0, 0.0, 0.0);
                tiles = tiles
                    .child(liked_tile(ui, covers, snap, &mut action))
                    .child(smart_tile(
                        ui,
                        "lib-smart-most-played",
                        "Most Played",
                        snap.most_played_songs.len(),
                        "chart",
                        Color::hex(0xf59e0b),
                        Color::hex(0x241910),
                        SmartPlaylist::MostPlayed,
                        &mut action,
                    ))
                    .child(smart_tile(
                        ui,
                        "lib-smart-recently-added",
                        "Recently Added",
                        snap.recently_added_songs.len(),
                        "clock",
                        Color::hex(0x38bdf8),
                        Color::hex(0x101e2b),
                        SmartPlaylist::RecentlyAdded,
                        &mut action,
                    ))
                    .child(downloads_tile(ui, downloads_count, &mut action))
                    .child(local_tile(ui, &mut action));
                // Sort user playlists so the most recently played playlist sits right after Local files
                let mut order: Vec<usize> = (0..snap.playlists.len()).collect();
                order.sort_by_key(|&idx| {
                    let pid = &snap.playlists[idx].id;
                    let rec = this.recent_playlist_order.iter().position(|id| id == pid).unwrap_or(usize::MAX);
                    (rec, idx)
                });
                for i in order {
                    let p = &snap.playlists[i];
                    tiles = tiles.child(this.tile(ui, covers, p, i, &mut action));
                }
                for (i, p) in snap.device_playlists.iter().enumerate().filter(|(_, p)| p.in_my_playlists) {
                    let choice = this.device_choices.get(i).and_then(Option::as_ref);
                    tiles = tiles.child(device_tile(ui, covers, p, choice, i, &mut action));
                }
                tiles = tiles.child(new_tile(ui));
                page = page.child(tiles);
            }
            1 => {
                let acc = crate::theme::accent();
                let lg = crate::theme::is_liquid_glass();
                if followed_artists.is_empty() {
                    page = page.child(
                        text(
                            "Follow your favorite artists from their profile page to see them here and tune your Home feed.",
                            font(14.0, TEXT_TERTIARY),
                        )
                        .margin(24.0, 0.0, 0.0, 4.0),
                    );
                } else {
                    let mut list = row().wrap().align_start().gap(12.0).margin(22.0, 0.0, 0.0, 0.0);
                    for (i, artist_name) in followed_artists.iter().enumerate() {
                        let card_id = id_at("lib-followed-card", i);
                        let unfollow_id = id_at("lib-followed-unfollow", i);
                        let lit = hover(ui, card_id);
                        let u_lit = hover(ui, unfollow_id);
                        if ui.clicked(unfollow_id) {
                            action = LibraryAction::UnfollowArtist(artist_name.clone());
                        } else if ui.clicked(card_id) {
                            action = LibraryAction::OpenFollowedArtist(artist_name.clone());
                        }
                        let lower_name = artist_name.trim().to_lowercase();
                        // Look up artist cover/artwork from library songs
                        let art_url = snap
                            .recent_songs
                            .iter()
                            .chain(snap.liked_songs.iter())
                            .find(|s| s.artists.iter().any(|a| a.name.trim().to_lowercase() == lower_name))
                            .map(|s| s.thumbnail.clone())
                            .filter(|u| !u.is_empty());
                        let initial = artist_name
                            .trim()
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "♪".to_string());
                        let tile_w = if frame.width < 560.0 { 164.0 } else { 184.0 };
                        let art_sq = tile_w - 20.0;
                        let cover_img = art_url.as_deref().and_then(|u| covers.get(u, art_sq, art_sq));
                        let cover_box = div()
                            .size(art_sq, art_sq)
                            .radius(14.0)
                            .bg(acc.with_alpha(0.14))
                            .stroke(1.0, Color::WHITE.with_alpha(0.10))
                            .clip()
                            .child(if let Some(tex) = cover_img {
                                crate::ui::image(tex).w_full().h_full().radius(14.0)
                            } else {
                                row()
                                    .w_full()
                                    .h_full()
                                    .center()
                                    .bg_vertical(acc.with_alpha(0.24), Color::hex(0x141822))
                                    .child(text(initial, bold(44.0, acc)))
                            })
                            .child(
                                row()
                                    .id(unfollow_id)
                                    .absolute(Some(8.0), Some(8.0), None, None)
                                    .px(9.0)
                                    .py(4.0)
                                    .radius(8.0)
                                    .bg(Color::hex(0x0d0f14).with_alpha(0.76 + 0.16 * u_lit))
                                    .stroke(1.0, Color::WHITE.with_alpha(0.16 + 0.14 * u_lit))
                                    .child(text(if u_lit > 0.5 { "Unfollow" } else { "Following" }, bold(10.5, TEXT))),
                            );
                        let mut card = col()
                            .id(card_id)
                            .w(tile_w)
                            .p(10.0)
                            .gap(9.0)
                            .radius(18.0)
                            .bg(if lg {
                                Color::WHITE.with_alpha(0.055 + 0.05 * lit)
                            } else {
                                SURFACE.lerp(Color::WHITE.with_alpha(HOVER), lit)
                            })
                            .stroke(1.0, Color::WHITE.with_alpha(0.07 + 0.10 * lit))
                            .child(cover_box)
                            .child(
                                col()
                                    .w_full()
                                    .gap(2.0)
                                    .px(2.0)
                                    .child(text(artist_name.clone(), bold(14.0, TEXT).lines(1)))
                                    .child(text("Artist · Following", font(11.5, TEXT_SECONDARY).lines(1))),
                            );
                        if lg {
                            card = card.glass(crate::theme::liquid_blur() * 0.65, crate::theme::liquid_sat()).clip();
                        }
                        list = list.child(card);
                    }
                    page = page.child(list);
                }
            }
            2 => {
                if ui.clicked(id("lib-liked-play")) && !snap.liked_songs.is_empty() {
                    action = LibraryAction::Play(snap.liked_songs.clone(), 0);
                }
                let acc = crate::theme::accent();
                let play = row()
                    .id(id("lib-liked-play"))
                    .self_start()
                    .gap(8.0)
                    .px(20.0)
                    .py(10.0)
                    .radius(11.0)
                    .bg(acc)
                    .margin(22.0, 0.0, 12.0, 0.0)
                    .child(icon("play", 13.0, crate::theme::BG))
                    .child(text("Play all", bold(13.5, crate::theme::BG)));
                page = page.child_if(!snap.liked_songs.is_empty(), || play).child(song_list(ui, covers, &snap.liked_songs, 500, "lib-liked-row", &mut action));
                if snap.liked_songs.is_empty() {
                    page = page.child(text("Songs you like show up here.", font(14.0, TEXT_TERTIARY)).margin(22.0, 0.0, 0.0, 4.0));
                }
            }
            _ => {
                page = page.child(song_list(ui, covers, &snap.recent_songs, 200, "lib-history", &mut action).margin(22.0, 0.0, 0.0, 0.0));
                if snap.recent_songs.is_empty() {
                    page = page.child(text("What you play shows up here.", font(14.0, TEXT_TERTIARY)).margin(22.0, 0.0, 0.0, 4.0));
                }
            }
        }

        let active = this.active_picker();
        let open = ui.flag(id("cover-picker-open"), active.is_some(), 0.2);
        let armed = this.delete_armed.as_deref();
        let overlay = active.map(|(index, playlist, choice)| cover_picker(ui, covers, frame, index, playlist, choice, open.max(0.01), armed == Some(playlist.id.as_str()), &mut action));
        (div().w_full().h_full().child(page).child_opt(overlay), action)
    }

    fn tile<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, i: usize, action: &mut LibraryAction) -> El<'a> {
        let choice = self.choices.get(i).and_then(Option::as_ref);
        let open_here = self.picker.as_deref() == Some(playlist.id.as_str());
        playlist_tile(ui, covers, playlist, choice, i, open_here, action)
    }

    fn active_picker(&self) -> Option<(usize, &PlaylistSummary, Option<&CoverChoice>)> {
        let target = self.picker.as_deref()?;
        let snap = self.snapshot.as_ref()?;
        let index = snap.playlists.iter().position(|p| p.id == target)?;
        let choice = self.choices.get(index).and_then(Option::as_ref);
        Some((index, &snap.playlists[index], choice))
    }
}

fn chips<'a>(ui: &mut Ui, on: usize) -> El<'a> {
    let acc = crate::theme::accent();
    let lg = crate::theme::is_liquid_glass();
    let track_id = id("lib-chip-track");
    let indicator = ui
        .rect(track_id)
        .zip(ui.rect(id_at("lib-chip", on)))
        .map(|(bar, tab)| {
            let x = ui.anim(id("lib-chip-pill-x"), (tab.x - bar.x).max(0.0), 0.26, Curve::Ios);
            let w = ui.anim(id("lib-chip-pill-w"), tab.w.max(24.0), 0.26, Curve::Ios);
            (x, w)
        });

    let mut strip = row()
        .sensor(track_id)
        .self_start()
        .p(4.0)
        .gap(4.0)
        .radius(12.0)
        .bg(if lg { Color::WHITE.with_alpha(0.08) } else { SURFACE });
    if lg {
        strip = strip
            .glass(crate::theme::liquid_blur() * 0.65, crate::theme::liquid_sat())
            .stroke(1.0, crate::theme::liquid_rim());
    }
    if let Some((px, pw)) = indicator {
        strip = strip.child(
            div()
                .absolute(Some(4.0), None, None, Some(px))
                .w(pw)
                .h(34.0)
                .radius(9.0)
                .bg(acc),
        );
    }
    for (i, label) in FILTERS.iter().enumerate() {
        let me = id_at("lib-chip", i);
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.96);
        let active = i == on;
        let bg = if active && indicator.is_none() {
            acc
        } else if active {
            Color::TRANSPARENT
        } else {
            Color::WHITE.with_alpha(0.07 * lit)
        };
        strip = strip.child(
            row()
                .id(me)
                .h(34.0)
                .px(16.0)
                .radius(9.0)
                .center()
                .bg(bg)
                .scale(press)
                .child(text(*label, bold(13.0, if active { crate::theme::BG } else { TEXT_SECONDARY.lerp(TEXT, lit) }))),
        );
    }
    strip
}

// Smart auto-playlist tile (Most Played / Recently Added)
#[allow(clippy::too_many_arguments)]
fn smart_tile<'a>(
    ui: &mut Ui,
    key: &'static str,
    title: &'static str,
    count: usize,
    glyph: &'static str,
    tint: Color,
    deep: Color,
    kind: SmartPlaylist,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id(key);
    if ui.clicked(me) {
        *action = LibraryAction::OpenSmartPlaylist(kind);
    }
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    let art = row()
        .size(ART_SIZE, ART_SIZE)
        .radius(ART_RADIUS)
        .center()
        .bg_vertical(tint.lerp(deep, 0.62), Color::hex(0x10131c))
        .stroke(1.0, Color::WHITE.with_alpha(0.09 + 0.08 * lit))
        .child(
            row()
                .size(56.0, 56.0)
                .radius(16.0)
                .center()
                .bg(tint.with_alpha(0.18))
                .child(icon(glyph, 26.0, tint)),
        );
    let sub = if count == 0 {
        "Smart playlist".to_string()
    } else {
        format!("Smart · {}", song_count(count))
    };
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.05 * lit))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(10.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text(title, bold(13.5, TEXT).lines(1)))
                .child(text(sub, font(12.0, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// Dedicated offline Downloaded Music playlist card inside Library
fn downloads_tile<'a>(ui: &mut Ui, count: usize, action: &mut LibraryAction) -> El<'a> {
    let me = id("lib-downloads-tile");
    if ui.clicked(me) {
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(LOCAL_DOWNLOADS_ID.to_string()),
            title: "Downloaded music".into(),
            cover: None,
        });
    }
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    let emerald = Color::hex(0x34d399);
    let art = row()
        .size(ART_SIZE, ART_SIZE)
        .radius(ART_RADIUS)
        .center()
        .bg_vertical(emerald.lerp(Color::hex(0x132422), 0.60), Color::hex(0x0f1517))
        .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * lit))
        .child(
            row()
                .size(56.0, 56.0)
                .radius(16.0)
                .center()
                .bg(emerald.with_alpha(0.18))
                .child(icon("download", 26.0, emerald)),
        );
    let sub = if count == 0 {
        "Available offline".to_string()
    } else {
        song_count(count)
    };
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.05 * lit))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(10.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text("Downloaded music", bold(13.5, TEXT).lines(1)))
                .child(text(sub, font(12.0, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// Dedicated Local Files playlist card inside Library (not shown in the sidebar)
fn local_tile<'a>(ui: &mut Ui, action: &mut LibraryAction) -> El<'a> {
    let me = id("lib-local-tile");
    if ui.clicked(me) {
        *action = LibraryAction::OpenLocal;
    }
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.96);
    let acc = crate::theme::accent();
    let art = row()
        .size(ART_SIZE, ART_SIZE)
        .radius(ART_RADIUS)
        .center()
        .bg_vertical(acc.lerp(Color::hex(0x1b2434), 0.62), Color::hex(0x121620))
        .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * lit))
        .child(
            row()
                .size(56.0, 56.0)
                .radius(16.0)
                .center()
                .bg(acc.with_alpha(0.18))
                .child(icon("folder", 28.0, acc)),
        );
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.05 * lit))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(10.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text("Local files", bold(13.5, TEXT).lines(1)))
                .child(text("On this device", font(12.0, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

#[allow(dead_code)]
fn heading<'a>(words: &'static str) -> El<'a> {
    text(words, bold(20.0, Color::WHITE.with_alpha(0.75)).tracking(-0.04)).margin(30.0, 0.0, 12.0, 0.0)
}

// this month at a glance like the tv's recap card, plays and time, the most played artists and the top songs' covers
#[allow(dead_code)]
fn stats_card<'a>(covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, width: f32) -> El<'a> {
    let recap = &snap.recap;
    let hours = recap.minutes / 60;
    let time = if hours > 0 { format!("{hours}h {}m", recap.minutes % 60) } else { format!("{}m", recap.minutes) };
    let big = |value: String, label: &'static str| col().gap(2.0).child(text(value, bold(34.0, TEXT).tracking(-0.04))).child(text(label, font(13.0, TEXT_SECONDARY)));
    let artists = recap.top_artists.iter().take(3).map(|a| a.name.as_str()).collect::<Vec<_>>().join(" · ");
    let mut stack = row().gap(-18.0).align_center();
    for (k, entry) in recap.top_songs.iter().take(5).enumerate() {
        let art = covers.get(&entry.song.thumbnail, 72.0, 72.0);
        let tile = match art {
            Some(img) => crate::ui::image(img).size(72.0, 72.0).radius(14.0),
            None => div().size(72.0, 72.0).radius(14.0).bg(SURFACE),
        };
        stack = stack.child(tile.stroke(2.0, Color::hex(0x1b1b1d)).shadow(6.0, 16.0, Color::BLACK.with_alpha(0.5)).offset(0.0, if k % 2 == 0 { 0.0 } else { 6.0 }));
    }
    let wide = width > 720.0;
    let numbers = row().gap(36.0).child(big(recap.plays.to_string(), "plays")).child(big(time, "listened"));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(14.0)
        .child(text(crate::i18n::tr(format!("{} so far", recap.month_label).into()), bold(13.0, TEXT).tracking(0.02)))
        .child(numbers)
        .child_if(!artists.is_empty(), || text(crate::i18n::tr(format!("Most played: {artists}").into()), font(13.5, TEXT_SECONDARY).lines(1)));
    let body = if wide { row().w_full().gap(24.0).align_center().child(words).child(stack) } else { row().w_full().child(words) };
    let lg = crate::theme::liquid_cards();
    let mut card = col()
        .w_full()
        .p(22.0)
        .radius(18.0)
        .bg_vertical(
            if lg { Color::WHITE.with_alpha(0.08) } else { Color::hex(0x1b1f2a) },
            if lg { Color::WHITE.with_alpha(0.04) } else { Color::hex(0x14171f) },
        )
        .stroke(1.0, if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.06) })
        .child(body);
    if lg {
        card = card.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat());
    }
    card
}

// the tv's category cards, what it is, how many, and a couple of covers peeking from the corner
#[allow(dead_code)]
fn category_cards<'a>(ui: &mut Ui, covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let cards: [(&'static str, String, Vec<&'a str>, usize); 4] = [
        ("Liked songs", song_count(snap.liked_songs.len()), snap.liked_songs.iter().take(2).map(|s| s.thumbnail.as_str()).collect(), 2),
        ("Playlists", format!("{} playlists", snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count()), snap.playlists.iter().filter_map(|p| p.covers.first().map(String::as_str)).take(2).collect(), 1),
        ("Played lately", song_count(snap.recent_songs.len()), snap.recent_songs.iter().take(2).map(|s| s.thumbnail.as_str()).collect(), 3),
        ("From devices", format!("{} playlists", snap.device_playlists.len()), snap.device_playlists.iter().filter_map(|p| p.covers.first().map(String::as_str)).take(2).collect(), 4),
    ];
    let mut grid = row().w_full().gap(14.0).wrap();
    for (k, (title, count, peeks, filter)) in cards.into_iter().enumerate() {
        let me = id_at("lib-cat", k);
        if ui.clicked(me) {
            *action = LibraryAction::Filter(filter);
        }
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.97);
        let mut corner = div().absolute(None, Some(-14.0), Some(-18.0), None).size(110.0, 90.0);
        for (j, url) in peeks.iter().enumerate() {
            let tile = match covers.get(url, 64.0, 64.0) {
                Some(img) => crate::ui::image(img).size(64.0, 64.0).radius(12.0),
                None => div().size(64.0, 64.0).radius(12.0).bg(SURFACE),
            };
            corner = corner.child(tile.absolute(Some(if j == 0 { 4.0 } else { 22.0 }), Some(if j == 0 { 30.0 } else { 0.0 }), None, None).shadow(6.0, 14.0, Color::BLACK.with_alpha(0.45)));
        }
        grid = grid.child(
            col()
                .id(me)
                .w(0.0)
                .grow(1.0)
                .min_w(200.0)
                .h(118.0)
                .p(18.0)
                .gap(4.0)
                .radius(26.0)
                .clip()
                .bg(Color::hex(0x242426).lerp(Color::hex(0x303033), lit))
                .scale(press)
                .child(text(title, bold(17.0, TEXT).tracking(-0.03)))
                .child(text(count, font(13.0, TEXT_SECONDARY)))
                .child(corner.scale(1.0 + 0.04 * lit)),
        );
    }
    grid
}

// a list of songs as rows, a click plays from that one and a right click opens its menu
fn song_list<'a>(ui: &mut Ui, covers: &mut Covers<'_>, songs: &'a [SongItem], max: usize, key: &'static str, action: &mut LibraryAction) -> El<'a> {
    let mut list = col().w_full().gap(2.0);
    for (i, song) in songs.iter().enumerate().take(max) {
        let me = id_at(key, i);
        if ui.clicked(me) {
            *action = LibraryAction::Play(songs.to_vec(), i);
        }
        if ui.context_clicked(me) {
            *action = LibraryAction::Menu(YTItem::Song(song.clone()));
        }
        let lit = hover(ui, me);
        let art = match covers.get(&song.thumbnail, 48.0, 48.0) {
            Some(img) => crate::ui::image(img).size(48.0, 48.0).radius(10.0),
            None => div().size(48.0, 48.0).radius(10.0).bg(SURFACE).no_shrink(),
        };
        list = list.child(
            row()
                .id(me)
                .w_full()
                .gap(14.0)
                .p(6.0)
                .radius(14.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.05 * lit))
                .child(art)
                .child(col().grow(1.0).min_w(0.0).gap(3.0).child(text_raw(song.title.as_str(), bold(14.5, TEXT).lines(1))).child(text(song.artist_names(), font(12.5, TEXT_SECONDARY).lines(1)))),
        );
    }
    list
}

// the first tile of the playlists grid, a name to type and a button to make it
// a dashed tile with a plus that opens the sheet for making a playlist, like the phone's
fn new_tile<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("lib-new");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .gap(10.0)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.06 * lit))
        .scale(press)
        .child(
            col()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .stroke(1.5, Color::WHITE.with_alpha(0.16 + 0.1 * lit))
                .child(row().size(48.0, 48.0).radius(24.0).center().bg(Color::WHITE.with_alpha(0.1 + 0.06 * lit)).child(icon("plus", 18.0, TEXT))),
        )
        .child(text("New playlist", bold(13.5, TEXT).lines(1)))
}

fn liked_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let me = id("lib-liked");
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(LOCAL_LIKED_ID, "Liked songs"));
    }
    if ui.clicked(me) {
        let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(LOCAL_LIKED_ID.to_string()),
            title: "Liked songs".into(),
            cover,
        });
    }
    let art = artwork::artwork(covers, artwork::liked_art(&snap.liked_songs), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE)
        .shadow(8.0 + 4.0 * h, 22.0 + 6.0 * h, Color::BLACK.with_alpha(0.38 + 0.14 * h))
        .scale(1.0 + 0.025 * h);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.06 * h))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(10.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text("Liked songs", bold(13.5, TEXT).lines(1)))
                .child(text(song_count(snap.liked_songs.len()), font(12.0, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// a playlist of yours as an item, which is all its sheet needs to know
pub(crate) fn playlist_item(id: &str, name: &str) -> YTItem {
    YTItem::Playlist(PlaylistItem { id: id.to_string(), title: name.to_string(), author: None, song_count_text: None, thumbnail: None })
}

#[allow(clippy::too_many_arguments)]
fn playlist_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    playlist: &'a PlaylistSummary,
    choice: Option<&'a CoverChoice>,
    index: usize,
    picker_here: bool,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id_at("lib-playlist", index);
    let more = id_at("lib-more", index);
    // pointer_in keeps the tile lit while the cursor moves onto its corner menu button
    let over = ui.pointer_in(me) || picker_here;
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);

    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(&playlist.id, &playlist.name));
    }
    if ui.clicked(more) {
        *action = LibraryAction::OpenPicker(playlist.id.clone());
    } else if ui.clicked(me) {
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => playlist.covers.first().cloned(),
        };
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(playlist.id.clone()),
            title: playlist.name.clone(),
            cover,
        });
    }

    let more_btn = row()
        .id(more)
        .absolute(Some(8.0), Some(8.0), None, None)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, Color::WHITE.with_alpha(0.14))
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, TEXT));

    let art = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(
            artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE)
                .shadow(8.0 + 4.0 * h, 22.0 + 6.0 * h, Color::BLACK.with_alpha(0.38 + 0.14 * h))
                .scale(1.0 + 0.025 * h),
        )
        .child(more_btn);

    let sub_row = row()
        .gap(5.0)
        .margin(2.0, 0.0, 0.0, 0.0)
        .child_if(playlist.is_pinned, || icon("pin", 11.0, TEXT_SECONDARY))
        .child(text(song_count(playlist.song_ids.len()), font(12.0, TEXT_SECONDARY).lines(1)));

    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.06 * h))
        .scale(press)
        .child(art)
        .child(col().margin(10.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(playlist.name.as_str(), bold(13.5, TEXT).lines(1))).child(sub_row))
}

fn device_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, choice: Option<&'a CoverChoice>, index: usize, action: &mut LibraryAction) -> El<'a> {
    let me = id_at("lib-device-playlist", index);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(&playlist.id, &playlist.name));
    }
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.clicked(me) {
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => playlist.covers.first().cloned(),
        };
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(playlist.id.clone()),
            title: playlist.name.clone(),
            cover,
        });
    }
    let art = artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE)
        .shadow(8.0 + 4.0 * h, 22.0 + 6.0 * h, Color::BLACK.with_alpha(0.38 + 0.14 * h))
        .scale(1.0 + 0.025 * h);
    let detail = match playlist.device_name.as_deref() {
        Some(device) => format!("{device} · {}", song_count(playlist.song_ids.len())),
        None => song_count(playlist.song_ids.len()),
    };
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(16.0)
        .bg(Color::WHITE.with_alpha(0.06 * h))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(10.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text_raw(playlist.name.as_str(), bold(13.5, TEXT).lines(1)))
                .child(text(detail, font(12.0, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn cover_picker<'a>(
    ui: &mut Ui,
    _covers: &mut Covers<'_>,
    frame: &Frame,
    index: usize,
    playlist: &'a PlaylistSummary,
    choice: Option<&'a CoverChoice>,
    open: f32,
    delete_armed: bool,
    action: &mut LibraryAction,
) -> El<'a> {
    let edit_btn = id("cover-picker-edit");
    let queue_btn = id("cover-picker-queue");
    let pin = id("cover-picker-pin");
    let delete = id("cover-picker-delete");
    if ui.clicked(edit_btn) {
        *action = LibraryAction::EditPlaylist(playlist.id.clone());
    }
    if ui.clicked(queue_btn) {
        *action = LibraryAction::QueuePlaylist(playlist.id.clone());
    }
    if ui.clicked(pin) {
        *action = LibraryAction::TogglePin(playlist.id.clone());
    }
    if ui.clicked(delete) {
        *action = LibraryAction::Delete(playlist.id.clone());
    }
    let scrim = id("cover-picker-scrim");
    let close = id("cover-picker-close");
    let pick_picture = id("cover-picker-file");
    let clear_cover = id("cover-picker-clear");

    if ui.clicked(scrim) || ui.clicked(close) {
        *action = LibraryAction::ClosePicker;
    }
    if ui.clicked(pick_picture) {
        *action = LibraryAction::PickPicture { playlist_id: playlist.id.clone() };
    }
    if ui.clicked(clear_cover) {
        *action = LibraryAction::SetCover { playlist_id: playlist.id.clone(), cover: None };
    }

    let anchor = ui.rect(id_at("lib-more", index)).or_else(|| ui.rect(id_at("lib-playlist", index)));
    let bounds = ui.rect(id("library"));
    let view_w = bounds.map_or(frame.width, |r| r.w);
    let view_h = bounds.map_or(720.0, |r| r.h);
    let (left, top) = match anchor {
        Some(r) => {
            let x = (r.right() - PICKER_W).clamp(16.0, (view_w - PICKER_W - 16.0).max(16.0));
            // open above the button if there isn't room below, and always clamp cleanly inside the viewport so nothing clips
            let below_y = r.bottom() + 8.0;
            let fits_below = below_y + PICKER_EST_H <= view_h - 18.0;
            let raw_y = if fits_below { below_y } else { r.y - PICKER_EST_H - 8.0 };
            let y = raw_y.clamp(16.0, (view_h - PICKER_EST_H - 18.0).max(16.0));
            (x, y)
        }
        None => (((view_w - PICKER_W) * 0.5).max(16.0), ((view_h - PICKER_EST_H) * 0.5).max(16.0)),
    };

    let close_h = hover(ui, close);
    let head = row()
        .justify_between()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text("Playlist settings", bold(14.5, TEXT).lines(1)))
                .child(text_raw(playlist.name.as_str(), font(11.5, TEXT_SECONDARY).lines(1)).margin(1.0, 0.0, 0.0, 0.0)),
        )
        .child(
            row()
                .id(close)
                .size(28.0, 28.0)
                .radius(9.0)
                .center()
                .bg(Color::WHITE.with_alpha(0.08 + 0.1 * close_h))
                .child(icon("close", 12.0, Color::WHITE.with_alpha(0.85))),
        );

    let using_picked = matches!(choice, Some(CoverChoice::Picked(_)));
    let using_backdrop = !using_picked;
    let actions = col()
        .radius(12.0)
        .bg(PANEL_TILE)
        .clip()
        .child(picker_row(ui, edit_btn, "edit", "Edit details", false))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, queue_btn, "queue", "Add to queue", false))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, pick_picture, "album", "Choose a picture…", using_picked))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, clear_cover, "sparkles", "Use Default", using_backdrop))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, pin, "pin", if playlist.is_pinned { "Unpin" } else { "Pin to the top" }, false))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, delete, "close", if delete_armed { "Press again to delete" } else { "Delete playlist" }, delete_armed));

    let liquid = crate::theme::is_liquid_glass();
    let max_panel_h = (view_h - 32.0).max(200.0);
    let mut panel = col()
        .scroll_y(id("cover-picker-scroll"))
        .absolute(Some(top), None, None, Some(left))
        .w(PICKER_W)
        .max_h(max_panel_h)
        .p(PICKER_PAD)
        .gap(10.0)
        .radius(16.0)
        .bg(if liquid { crate::theme::liquid_modal_tint() } else { PANEL_BG })
        .stroke(1.0, if liquid { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.08) })
        .shadow(16.0, 40.0, Color::BLACK.with_alpha(if liquid { 0.36 } else { 0.52 }))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .child(head)
        .child(actions);
    if liquid {
        panel = panel.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat());
    }

    div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(div().id(scrim).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha((if liquid { 0.16 } else { 0.32 }) * open)))
        .child(panel)
}

fn picker_row<'a>(ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, active: bool) -> El<'a> {
    let lit = hover(ui, me);
    row()
        .id(me)
        .h(PICKER_ROW_H)
        .px(12.0)
        .gap(10.0)
        .align_center()
        .bg(PANEL_LIT.with_alpha(lit))
        .child(icon(glyph, 16.0, if active { ACCENT } else { Color::WHITE.with_alpha(0.85) }))
        .child(text(label, font(13.5, if active { ACCENT } else { TEXT })))
}

fn skeleton_grid<'a>() -> El<'a> {
    let block = |w: f32, h: f32, r: f32| div().size(w, h).no_shrink().radius(r).bg(SURFACE);
    let mut grid = row().wrap().align_start().gap(TILE_GAP).margin(22.0, 0.0, 0.0, 0.0);
    for _ in 0..6 {
        grid = grid.child(
            col()
                .w(TILE_W)
                .p(TILE_PAD)
                .gap(8.0)
                .child(block(ART_SIZE, ART_SIZE, ART_RADIUS))
                .child(block(112.0, 12.0, 6.0))
                .child(block(68.0, 10.0, 5.0)),
        );
    }
    grid
}

#[allow(dead_code)]
fn style_label(style: CoverStyle) -> &'static str {
    match style {
        CoverStyle::GradientTop => "Gradient",
        CoverStyle::GradientBottom => "Title below",
        CoverStyle::Bloom => "Bloom",
        CoverStyle::Backdrop => "Backdrop",
    }
}

fn song_count(count: usize) -> String {
    match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    }
}

fn library_summary(snap: &LibrarySnapshot) -> String {
    let playlists = match snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() {
        0 => None,
        1 => Some("1 playlist".to_string()),
        n => Some(format!("{n} playlists")),
    };
    let liked = match snap.liked_songs.len() {
        0 => None,
        1 => Some("1 liked song".to_string()),
        n => Some(format!("{n} liked songs")),
    };
    match (playlists, liked) {
        (Some(p), Some(l)) => format!("{p} · {l}"),
        (Some(p), None) => p,
        (None, Some(l)) => l,
        (None, None) => "Your playlists and liked songs".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_cover_parses_styles_and_paths() {
        assert_eq!(parse_cover_choice(None), None);
        assert_eq!(parse_cover_choice(Some("   ")), None);
        assert_eq!(parse_cover_choice(Some("gt")), Some(CoverChoice::Generated(CoverStyle::GradientTop)));
        assert_eq!(parse_cover_choice(Some("bd")), Some(CoverChoice::Generated(CoverStyle::Backdrop)));
        assert_eq!(parse_cover_choice(Some("/covers/img.1.jpg")), Some(CoverChoice::Picked("/covers/img.1.jpg".into())));
    }
}
