// the local tab: in-place audio indexed from watched folders, individual files, or a whole-OS scan, played straight from disk with zero copying

use super::shelves::Frame;
use super::Covers;
use crate::gfx::Color;
use crate::theme::{bold, font, ACCENT, SURFACE, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, row, text, El, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use cadenza_core::local::LocalTrack;
use cadenza_core::youtube::models::{SongItem, YTItem};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const FILTERS: [&str; 4] = ["All songs", "Albums", "Artists", "Folders"];

const TILE_W: f32 = 176.0;
const TILE_PAD: f32 = 8.0;
const ART_SIZE: f32 = TILE_W - TILE_PAD * 2.0;
const ART_RADIUS: f32 = 14.0;
const TILE_GAP: f32 = 14.0;

const MENU_BG: Color = Color::hex(0x232325);
const MENU_W: f32 = 276.0;

#[derive(Clone, Debug)]
pub enum LocalAction {
    None,
    Play(Vec<SongItem>, usize),
    Shuffle(Vec<SongItem>),
    Menu(YTItem),
    AddFolder,
    ImportFiles,
    ScanOs,
    Rescan,
    RemoveFolder(String),
    RemoveFile(String),
}

#[derive(Default)]
pub struct LocalPage {
    pub tracks: Vec<LocalTrack>,
    pub scanning: bool,
    pub filter: usize,
    pub search: String,
    pub menu_open: bool,
    pub selected_album: Option<String>,
    pub selected_artist: Option<String>,
    content_at: f32,
    content_fresh: bool,
}

impl LocalPage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accept(&mut self, tracks: Vec<LocalTrack>, scanning: bool) {
        let changed = self.tracks.len() != tracks.len() || self.scanning != scanning;
        self.tracks = tracks;
        self.scanning = scanning;
        if changed {
            self.content_fresh = true;
        }
        if let Some(album) = &self.selected_album {
            if !self.tracks.iter().any(|t| album_label(t) == album.as_str()) {
                self.selected_album = None;
            }
        }
        if let Some(artist) = &self.selected_artist {
            if !self.tracks.iter().any(|t| artist_label(t) == artist.as_str()) {
                self.selected_artist = None;
            }
        }
    }

    pub fn step_back(&mut self) -> bool {
        if self.menu_open {
            self.menu_open = false;
            true
        } else if self.selected_album.is_some() {
            self.selected_album = None;
            true
        } else if self.selected_artist.is_some() {
            self.selected_artist = None;
            true
        } else {
            false
        }
    }

    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        folders: &[String],
        files: &[String],
        playing_id: Option<&str>,
    ) -> (El<'a>, LocalAction) {
        let mut action = LocalAction::None;

        // handle clicks before borrowing self immutably for the layout tree
        if ui.clicked(id("local-plus")) {
            self.menu_open = !self.menu_open;
        }
        if self.menu_open && ui.clicked(id("local-plus-scrim")) {
            self.menu_open = false;
        }
        if ui.clicked(id("local-act-folder")) || ui.clicked(id("local-empty-folder")) || ui.clicked(id("local-folders-add")) {
            self.menu_open = false;
            action = LocalAction::AddFolder;
        }
        if ui.clicked(id("local-act-files")) || ui.clicked(id("local-empty-files")) || ui.clicked(id("local-folders-files")) {
            self.menu_open = false;
            action = LocalAction::ImportFiles;
        }
        if ui.clicked(id("local-act-scan-os")) || ui.clicked(id("local-empty-scan")) || ui.clicked(id("local-folders-scan")) {
            self.menu_open = false;
            action = LocalAction::ScanOs;
        }
        if ui.clicked(id("local-act-rescan")) || ui.clicked(id("local-folders-rescan")) {
            self.menu_open = false;
            action = LocalAction::Rescan;
        }
        for i in 0..FILTERS.len() {
            if ui.clicked(id_at("local-chip", i)) {
                self.filter = i;
                self.selected_album = None;
                self.selected_artist = None;
                self.content_fresh = true;
            }
        }
        if ui.clicked(id("local-sub-back")) {
            self.selected_album = None;
            self.selected_artist = None;
            self.content_fresh = true;
        }

        if self.content_fresh {
            self.content_at = ui.time();
            self.content_fresh = false;
        }
        let fade = fade_in(ui, self.content_at, 0.22);

        // search filter input (borrows &mut self.search before immutable borrow of self)
        let (filter_box, edited, _) = text_field(
            ui,
            id("local-filter"),
            &mut self.search,
            TextFieldOpts {
                placeholder: "Filter local songs, artists, albums, or format",
                max_len: 120,
                font_size: 14.0,
                height: 40.0,
                radius: 10.0,
                px: 14.0,
                icon_size: 15.0,
                border: true,
                tracking: -0.01,
                icon: Some("search"),
                clearable: true,
                bg: Some(Color::WHITE.with_alpha(0.06)),
                ..TextFieldOpts::default()
            },
        );
        if edited {
            self.content_at = ui.time();
        }

        let query = self.search.trim().to_ascii_lowercase();
        let filtered_indices: Vec<usize> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| matches_query(t, &query))
            .map(|(i, _)| i)
            .collect();

        if ui.clicked(id("local-play-all")) && !filtered_indices.is_empty() {
            let songs: Vec<SongItem> = filtered_indices.iter().map(|&i| self.tracks[i].song()).collect();
            action = LocalAction::Play(songs, 0);
        }
        if ui.clicked(id("local-shuffle-all")) && !filtered_indices.is_empty() {
            let songs: Vec<SongItem> = filtered_indices.iter().map(|&i| self.tracks[i].song()).collect();
            action = LocalAction::Shuffle(songs);
        }

        // detect album/artist drilldown clicks
        let mut open_album: Option<String> = None;
        let mut open_artist: Option<String> = None;

        let tracks = &self.tracks;
        let filter = self.filter;
        let scanning = self.scanning;
        let menu_open = self.menu_open;
        let selected_album = self.selected_album.clone();
        let selected_artist = self.selected_artist.clone();

        // header with prominent '+' button
        let subtitle = if scanning {
            if tracks.is_empty() {
                "Scanning for local audio…".to_string()
            } else {
                format!("Scanning… · {} found so far", song_count(tracks.len()))
            }
        } else if tracks.is_empty() {
            "Play audio straight from disk without copying files.".to_string()
        } else {
            let mut parts = vec![song_count(tracks.len())];
            if !folders.is_empty() {
                parts.push(count_label(folders.len(), "folder", "folders"));
            }
            if !files.is_empty() {
                parts.push(count_label(files.len(), "file", "files"));
            }
            parts.push("Played in place".to_string());
            parts.join(" · ")
        };

        let acc = crate::theme::accent();
        let lg = crate::theme::is_liquid_glass();
        let plus_id = id("local-plus");
        let plus_lit = hover(ui, plus_id);
        let plus_press = bounce(ui, plus_id, 1.03, 0.94);
        let mut plus_btn = row()
            .id(plus_id)
            .h(40.0)
            .px(16.0)
            .gap(8.0)
            .radius(11.0)
            .align_center()
            .no_shrink()
            .bg(if menu_open {
                acc
            } else if lg {
                Color::WHITE.with_alpha(0.09 + 0.08 * plus_lit)
            } else {
                SURFACE.lerp(crate::theme::SURFACE_ELEVATED, 0.4 + 0.6 * plus_lit)
            })
            .stroke(1.0, if menu_open { Color::TRANSPARENT } else { Color::WHITE.with_alpha(if lg { 0.22 + 0.14 * plus_lit } else { 0.10 + 0.08 * plus_lit }) })
            .scale(plus_press)
            .child(icon(if menu_open { "close" } else { "plus" }, 14.0, if menu_open { crate::theme::BG } else { TEXT }))
            .child(text(if menu_open { "Close" } else { "Add music" }, bold(13.0, if menu_open { crate::theme::BG } else { TEXT })));
        if lg && !menu_open {
            plus_btn = plus_btn.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
        }

        let scan_pulse = if scanning {
            ui.keep_moving();
            0.55 + 0.45 * (ui.time() * 3.4).sin().abs()
        } else {
            1.0
        };

        let header = row()
            .w_full()
            .align_end()
            .gap(16.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(text("ON THIS DEVICE", bold(11.0, acc).tracking(0.10)))
                    .child(text("Local Files", bold(42.0, TEXT).tracking(-0.04)))
                    .child(text(subtitle, font(13.5, TEXT_SECONDARY.with_alpha(TEXT_SECONDARY.a * scan_pulse)))),
            )
            .child(plus_btn);

        let mut page = col()
            .scroll_y(id("local-page"))
            .w_full()
            .h_full()
            .pad(88.0, frame.gutter, 130.0, frame.content_x)
            .child(header)
            .child(chips(ui, filter).margin(20.0, 0.0, 0.0, 0.0));

        // show filter box + squared-smooth play/shuffle controls when tracks exist and not on the Folders tab
        if !tracks.is_empty() && filter != 3 && selected_album.is_none() && selected_artist.is_none() {
            let play_id = id("local-play-all");
            let shuf_id = id("local-shuffle-all");
            let play_lit = hover(ui, play_id);
            let shuf_lit = hover(ui, shuf_id);
            let mut shuf_btn = row()
                .id(shuf_id)
                .gap(8.0)
                .px(18.0)
                .h(40.0)
                .radius(10.0)
                .align_center()
                .bg(if lg { Color::WHITE.with_alpha(0.08 + 0.08 * shuf_lit) } else { SURFACE.lerp(crate::theme::SURFACE_ELEVATED, 0.4 + 0.6 * shuf_lit) })
                .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.20 + 0.14 * shuf_lit } else { 0.10 + 0.08 * shuf_lit }))
                .scale(bounce(ui, shuf_id, 1.03, 0.95))
                .child(icon("shuffle", 14.0, TEXT))
                .child(text("Shuffle", bold(13.5, TEXT)));
            if lg {
                shuf_btn = shuf_btn.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
            }
            let toolbar = row()
                .w_full()
                .wrap()
                .align_center()
                .gap(10.0)
                .margin(18.0, 0.0, 0.0, 0.0)
                .child(div().grow(1.0).min_w(220.0).max_w(460.0).child(filter_box))
                .child(
                    row()
                        .id(play_id)
                        .gap(8.0)
                        .px(20.0)
                        .h(40.0)
                        .radius(10.0)
                        .align_center()
                        .bg(acc.lerp(Color::WHITE, 0.12 * play_lit))
                        .scale(bounce(ui, play_id, 1.03, 0.95))
                        .child(icon("play", 13.0, crate::theme::BG))
                        .child(text("Play all", bold(13.5, crate::theme::BG))),
                )
                .child(shuf_btn);
            page = page.child(toolbar);
        }

        // body content
        let body = if filter == 3 {
            folders_view(ui, tracks, folders, files, &mut action)
        } else if tracks.is_empty() {
            empty_state(ui, scanning)
        } else {
            match filter {
                0 => {
                    if filtered_indices.is_empty() {
                        col()
                            .margin(28.0, 0.0, 0.0, 4.0)
                            .child(text(format!("No local songs match \"{}\".", self.search.trim()), font(14.0, TEXT_TERTIARY)))
                    } else {
                        track_list(ui, covers, tracks, &filtered_indices, playing_id, "local-song", &mut action)
                    }
                }
                1 => {
                    if let Some(album_name) = selected_album.as_deref() {
                        album_detail(ui, covers, tracks, album_name, playing_id, &mut action)
                    } else {
                        albums_grid(ui, covers, tracks, &filtered_indices, &mut open_album, &mut action)
                    }
                }
                _ => {
                    if let Some(artist_name) = selected_artist.as_deref() {
                        artist_detail(ui, covers, tracks, artist_name, playing_id, &mut action)
                    } else {
                        artists_list(ui, covers, tracks, &filtered_indices, &mut open_artist)
                    }
                }
            }
        };

        page = page.child(body.margin(20.0, 0.0, 0.0, 0.0).opacity(fade).offset(0.0, (1.0 - fade) * 6.0));

        // apply drilldown selections after building the view
        if let Some(a) = open_album {
            self.selected_album = Some(a);
            self.content_fresh = true;
            ui.keep_moving();
        }
        if let Some(a) = open_artist {
            self.selected_artist = Some(a);
            self.content_fresh = true;
            ui.keep_moving();
        }

        // animated '+' popover menu overlay
        let menu_t = ui.flag(id("local-menu-open"), menu_open, 0.18);
        let overlay = (menu_t > 0.005).then(|| {
            let anchor = ui.rect(id("local-plus"));
            let right_x = anchor
                .map(|r| (r.right() - MENU_W).max(16.0))
                .unwrap_or_else(|| (frame.width - frame.gutter - MENU_W).max(16.0));
            let top_y = anchor.map(|r| r.bottom() + 10.0).unwrap_or(148.0);
            plus_menu(ui, right_x, top_y, menu_t, scanning)
        });

        (div().w_full().h_full().child(page).child_opt(overlay), action)
    }
}

fn fade_in(ui: &mut Ui, since: f32, dur: f32) -> f32 {
    if dur <= 0.0 {
        return 1.0;
    }
    let raw = ((ui.time() - since) / dur).clamp(0.0, 1.0);
    if raw < 1.0 {
        ui.keep_moving();
    }
    let inv = 1.0 - raw;
    1.0 - inv * inv * inv
}

fn chips<'a>(ui: &mut Ui, on: usize) -> El<'a> {
    let acc = crate::theme::accent();
    let lg = crate::theme::is_liquid_glass();
    let mut strip = row()
        .self_start()
        .p(4.0)
        .gap(4.0)
        .radius(12.0)
        .bg(if lg { Color::WHITE.with_alpha(0.08) } else { SURFACE })
        .wrap();
    if lg {
        strip = strip
            .glass(crate::theme::liquid_blur() * 0.65, crate::theme::liquid_sat())
            .stroke(1.0, crate::theme::liquid_rim());
    }
    for (i, label) in FILTERS.iter().enumerate() {
        let me = id_at("local-chip", i);
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.96);
        let active = i == on;
        strip = strip.child(
            row()
                .id(me)
                .h(34.0)
                .px(16.0)
                .radius(9.0)
                .center()
                .bg(if active { acc } else { Color::WHITE.with_alpha(0.07 * lit) })
                .scale(press)
                .child(text(*label, bold(13.0, if active { crate::theme::BG } else { TEXT_SECONDARY.lerp(TEXT, lit) }))),
        );
    }
    strip
}

fn plus_menu<'a>(ui: &mut Ui, x: f32, y: f32, open: f32, scanning: bool) -> El<'a> {
    let lg = crate::theme::is_liquid_glass();
    let item = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, title: &'static str, sub_line: &'static str, disabled: bool| {
        let lit = if disabled { 0.0 } else { hover(ui, me) };
        row()
            .id(me)
            .w_full()
            .gap(12.0)
            .px(10.0)
            .py(9.0)
            .radius(10.0)
            .align_center()
            .bg(Color::WHITE.with_alpha(0.08 * lit))
            .opacity(if disabled { 0.5 } else { 1.0 })
            .child(
                row()
                    .size(32.0, 32.0)
                    .radius(9.0)
                    .center()
                    .no_shrink()
                    .bg(Color::WHITE.with_alpha(0.08))
                    .child(icon(glyph, 15.0, TEXT)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(title, bold(13.5, TEXT).lines(1)))
                    .child(text(sub_line, font(11.5, TEXT_SECONDARY).lines(1))),
            )
    };

    let mut card = col()
        .absolute(Some(y), None, None, Some(x))
        .w(MENU_W)
        .p(8.0)
        .gap(2.0)
        .radius(16.0)
        .bg(if lg { crate::theme::liquid_modal_tint() } else { crate::theme::PANEL })
        .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.24 } else { 0.10 }))
        .shadow(16.0, 42.0, Color::BLACK.with_alpha(0.58))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, (1.0 - open) * -8.0)
        .child(item(ui, id("local-act-folder"), "folder", "Add folder", "Index a folder in place (no copy)", false))
        .child(item(ui, id("local-act-files"), "music", "Import songs", "Pick audio files directly (no copy)", false))
        .child(item(
            ui,
            id("local-act-scan-os"),
            "search",
            if scanning { "Scanning computer…" } else { "Scan whole OS" },
            "Discover music folders automatically",
            scanning,
        ))
        .child(div().w_full().h(1.0).margin(4.0, 10.0, 4.0, 10.0).bg(Color::WHITE.with_alpha(0.07)))
        .child(item(ui, id("local-act-rescan"), "update", "Rescan library", "Refresh tags and new files", scanning));
    if lg {
        card = card.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
    }

    div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(div().id(id("local-plus-scrim")).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(card)
}

fn empty_state<'a>(ui: &mut Ui, scanning: bool) -> El<'a> {
    let acc = crate::theme::accent();
    let lg = crate::theme::is_liquid_glass();
    let action_btn = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, primary: bool| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.03, 0.96);
        let mut b = row()
            .id(me)
            .gap(8.0)
            .px(18.0)
            .h(40.0)
            .radius(10.0)
            .align_center()
            .bg(if primary {
                acc.lerp(Color::WHITE, 0.12 * lit)
            } else if lg {
                Color::WHITE.with_alpha(0.08 + 0.08 * lit)
            } else {
                Color::WHITE.with_alpha(0.08 + 0.07 * lit)
            })
            .stroke(1.0, if primary { Color::TRANSPARENT } else { Color::WHITE.with_alpha(if lg { 0.20 + 0.12 * lit } else { 0.10 + 0.08 * lit }) })
            .scale(press)
            .child(icon(glyph, 14.5, if primary { crate::theme::BG } else { TEXT }))
            .child(text(label, bold(13.5, if primary { crate::theme::BG } else { TEXT })));
        if lg && !primary {
            b = b.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
        }
        b
    };

    let mut formats = row().wrap().gap(6.0);
    for fmt in ["FLAC", "ALAC", "WAV", "MP3", "M4A", "OGG", "OPUS"] {
        formats = formats.child(
            row()
                .px(8.0)
                .py(3.0)
                .radius(6.0)
                .bg(Color::WHITE.with_alpha(0.06))
                .stroke(1.0, Color::WHITE.with_alpha(0.08))
                .child(text(fmt, bold(10.5, TEXT_SECONDARY).tracking(0.05))),
        );
    }

    let mut card = col()
        .w_full()
        .max_w(760.0)
        .p(28.0)
        .gap(18.0)
        .radius(18.0)
        .bg(if lg { Color::WHITE.with_alpha(0.065) } else { SURFACE })
        .stroke(1.0, Color::WHITE.with_alpha(if lg { 0.18 } else { 0.08 }))
        .child(
            row()
                .w_full()
                .gap(16.0)
                .align_center()
                .child(
                    row()
                        .size(54.0, 54.0)
                        .radius(14.0)
                        .center()
                        .no_shrink()
                        .bg(acc.with_alpha(0.16))
                        .stroke(1.0, acc.with_alpha(0.32))
                        .child(icon("folderFilled", 24.0, acc)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(
                            if scanning { "Scanning your computer for audio…" } else { "Stream directly from your drive" },
                            bold(22.0, TEXT).tracking(-0.03),
                        ))
                        .child(text(
                            "Index folders or pick individual audio files — Cadenza plays them straight from disk with zero duplication.",
                            font(13.5, TEXT_SECONDARY).lines(2),
                        )),
                ),
        )
        .child(formats)
        .child(
            row()
                .w_full()
                .wrap()
                .gap(10.0)
                .margin(4.0, 0.0, 0.0, 0.0)
                .child(action_btn(ui, id("local-empty-folder"), "folder", "Add folder", true))
                .child(action_btn(ui, id("local-empty-files"), "music", "Import files", false))
                .child(action_btn(ui, id("local-empty-scan"), "search", "Scan device", false)),
        );
    if lg {
        card = card.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
    }
    card
}

fn track_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    indices: &[usize],
    playing_id: Option<&str>,
    key: &'static str,
    action: &mut LocalAction,
) -> El<'a> {
    let mut list = col().w_full().gap(2.0);
    let shown = indices.len().min(500);
    for (pos, &idx) in indices.iter().take(shown).enumerate() {
        let track = &tracks[idx];
        let me = id_at(key, pos);
        if ui.clicked(me) {
            let queue: Vec<SongItem> = indices.iter().map(|&i| tracks[i].song()).collect();
            *action = LocalAction::Play(queue, pos);
        }
        if ui.context_clicked(me) {
            *action = LocalAction::Menu(YTItem::Song(track.song()));
        }
        let lit = hover(ui, me);
        let active = playing_id == Some(track.id.as_str());
        let art = if track.has_art {
            covers.get(&format!("local-art:{}", track.id), 48.0, 48.0)
        } else {
            None
        };
        let thumb = match art {
            Some(img) => image(img).size(48.0, 48.0).radius(10.0).no_shrink(),
            None => row()
                .size(48.0, 48.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(SURFACE)
                .child(icon("music", 18.0, TEXT_SECONDARY)),
        };

        let sub_text = match (track.artist.is_empty(), track.album.is_empty()) {
            (false, false) => format!("{} · {}", track.artist, track.album),
            (false, true) => track.artist.clone(),
            (true, false) => track.album.clone(),
            (true, true) => parent_folder_name(&track.path),
        };
        let quality = track.quality();
        let dur = format_duration(track.duration);

        list = list.child(
            row()
                .id(me)
                .w_full()
                .gap(14.0)
                .px(8.0)
                .py(6.0)
                .radius(14.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(if active { 0.08 + 0.04 * lit } else { 0.055 * lit }))
                .child(thumb)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text(track.title.clone(), bold(14.5, if active { ACCENT } else { TEXT }).lines(1)))
                        .child(text(sub_text, font(12.5, TEXT_SECONDARY).lines(1))),
                )
                .child(
                    row()
                        .px(9.0)
                        .py(4.0)
                        .radius(999.0)
                        .no_shrink()
                        .bg(Color::WHITE.with_alpha(0.07))
                        .child(text(quality, font(11.0, TEXT_SECONDARY).lines(1))),
                )
                .child(
                    text(dur, font(12.5, TEXT_TERTIARY).lines(1))
                        .margin(0.0, 4.0, 0.0, 4.0),
                ),
        );
    }
    if indices.len() > shown {
        list = list.child(
            text(
                format!("Showing first {shown} of {} matching songs — use the filter bar to narrow down.", indices.len()),
                font(12.5, TEXT_TERTIARY),
            )
            .margin(14.0, 0.0, 0.0, 8.0),
        );
    }
    list
}

fn albums_grid<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    indices: &[usize],
    open_album: &mut Option<String>,
    action: &mut LocalAction,
) -> El<'a> {
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &idx in indices {
        grouped.entry(album_label(&tracks[idx]).to_string()).or_default().push(idx);
    }
    if grouped.is_empty() {
        return col().child(text("No matching local albums.", font(14.0, TEXT_TERTIARY)));
    }
    let mut tiles = row().w_full().wrap().align_start().gap(TILE_GAP);
    for (i, (album, mut members)) in grouped.into_iter().enumerate() {
        members.sort_by_key(|&idx| (tracks[idx].track.unwrap_or(u32::MAX), tracks[idx].title.to_ascii_lowercase()));
        let me = id_at("local-album", i);
        if ui.clicked(me) {
            *open_album = Some(album.clone());
        }
        if ui.context_clicked(me) {
            let songs: Vec<SongItem> = members.iter().map(|&idx| tracks[idx].song()).collect();
            *action = LocalAction::Play(songs, 0);
        }
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        let art_id = members.iter().find(|&&idx| tracks[idx].has_art).map(|&idx| format!("local-art:{}", tracks[idx].id));
        let art = art_id.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE));
        let cover = match art {
            Some(img) => image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS),
            None => row()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .bg(SURFACE)
                .child(icon("album", 36.0, TEXT_TERTIARY)),
        };
        let artist = members
            .first()
            .map(|&idx| artist_label(&tracks[idx]))
            .unwrap_or("Unknown Artist");
        tiles = tiles.child(
            col()
                .id(me)
                .w(TILE_W)
                .no_shrink()
                .p(TILE_PAD)
                .gap(8.0)
                .radius(18.0)
                .bg(Color::WHITE.with_alpha(0.06 * lit))
                .scale(press)
                .child(cover)
                .child(
                    col()
                        .w_full()
                        .gap(2.0)
                        .child(text(album, bold(13.5, TEXT).lines(1)))
                        .child(text(format!("{artist} · {}", song_count(members.len())), font(12.0, TEXT_SECONDARY).lines(1))),
                ),
        );
    }
    tiles
}

fn album_detail<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    album_name: &str,
    playing_id: Option<&str>,
    action: &mut LocalAction,
) -> El<'a> {
    let mut members: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| album_label(t) == album_name)
        .map(|(i, _)| i)
        .collect();
    members.sort_by_key(|&idx| (tracks[idx].track.unwrap_or(u32::MAX), tracks[idx].title.to_ascii_lowercase()));

    if ui.clicked(id("local-detail-play")) && !members.is_empty() {
        let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
        *action = LocalAction::Play(songs, 0);
    }
    if ui.clicked(id("local-detail-shuffle")) && !members.is_empty() {
        let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
        *action = LocalAction::Shuffle(songs);
    }

    let art_id = members.iter().find(|&&idx| tracks[idx].has_art).map(|&idx| format!("local-art:{}", tracks[idx].id));
    let cover = match art_id.as_deref().and_then(|u| covers.get(u, 112.0, 112.0)) {
        Some(img) => image(img).size(112.0, 112.0).radius(18.0).no_shrink(),
        None => row()
            .size(112.0, 112.0)
            .radius(18.0)
            .center()
            .no_shrink()
            .bg(SURFACE)
            .child(icon("album", 32.0, TEXT_TERTIARY)),
    };
    let artist = members.first().map(|&i| artist_label(&tracks[i])).unwrap_or("Unknown Artist");

    col()
        .w_full()
        .gap(18.0)
        .child(back_pill(ui, "Albums"))
        .child(
            row()
                .w_full()
                .gap(20.0)
                .align_center()
                .child(cover)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .child(text(album_name.to_string(), bold(28.0, TEXT).tracking(-0.04).lines(2)))
                        .child(text(format!("{artist} · {}", song_count(members.len())), font(13.5, TEXT_SECONDARY)))
                        .child(detail_actions(ui).margin(6.0, 0.0, 0.0, 0.0)),
                ),
        )
        .child(track_list(ui, covers, tracks, &members, playing_id, "local-album-song", action))
}

fn artists_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    indices: &[usize],
    open_artist: &mut Option<String>,
) -> El<'a> {
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &idx in indices {
        grouped.entry(artist_label(&tracks[idx]).to_string()).or_default().push(idx);
    }
    if grouped.is_empty() {
        return col().child(text("No matching local artists.", font(14.0, TEXT_TERTIARY)));
    }
    let mut list = col().w_full().gap(4.0);
    for (i, (artist, members)) in grouped.into_iter().enumerate() {
        let me = id_at("local-artist", i);
        if ui.clicked(me) {
            *open_artist = Some(artist.clone());
        }
        let lit = hover(ui, me);
        let albums: BTreeSet<&str> = members.iter().map(|&idx| album_label(&tracks[idx])).collect();
        let art_id = members.iter().find(|&&idx| tracks[idx].has_art).map(|&idx| format!("local-art:{}", tracks[idx].id));
        let avatar = match art_id.as_deref().and_then(|u| covers.get(u, 48.0, 48.0)) {
            Some(img) => image(img).size(48.0, 48.0).radius(24.0).no_shrink(),
            None => row()
                .size(48.0, 48.0)
                .radius(24.0)
                .center()
                .no_shrink()
                .bg(SURFACE)
                .child(icon("artist", 18.0, TEXT_SECONDARY)),
        };
        list = list.child(
            row()
                .id(me)
                .w_full()
                .gap(14.0)
                .px(10.0)
                .py(8.0)
                .radius(16.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.055 * lit))
                .child(avatar)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(artist, bold(14.5, TEXT).lines(1)))
                        .child(text(
                            format!("{} · {}", song_count(members.len()), count_label(albums.len(), "album", "albums")),
                            font(12.5, TEXT_SECONDARY).lines(1),
                        )),
                )
                .child(icon("chevron", 14.0, TEXT_TERTIARY)),
        );
    }
    list
}

fn artist_detail<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    artist_name: &str,
    playing_id: Option<&str>,
    action: &mut LocalAction,
) -> El<'a> {
    let members: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| artist_label(t) == artist_name)
        .map(|(i, _)| i)
        .collect();

    if ui.clicked(id("local-detail-play")) && !members.is_empty() {
        let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
        *action = LocalAction::Play(songs, 0);
    }
    if ui.clicked(id("local-detail-shuffle")) && !members.is_empty() {
        let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
        *action = LocalAction::Shuffle(songs);
    }

    col()
        .w_full()
        .gap(18.0)
        .child(back_pill(ui, "Artists"))
        .child(
            col()
                .gap(6.0)
                .child(text(artist_name.to_string(), bold(30.0, TEXT).tracking(-0.04).lines(2)))
                .child(text(song_count(members.len()), font(13.5, TEXT_SECONDARY)))
                .child(detail_actions(ui).margin(6.0, 0.0, 0.0, 0.0)),
        )
        .child(track_list(ui, covers, tracks, &members, playing_id, "local-artist-song", action))
}

fn folders_view<'a>(
    ui: &mut Ui,
    tracks: &[LocalTrack],
    folders: &[String],
    files: &[String],
    action: &mut LocalAction,
) -> El<'a> {
    let pill = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, primary: bool| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.03, 0.96);
        row()
            .id(me)
            .gap(8.0)
            .px(18.0)
            .h(38.0)
            .radius(19.0)
            .align_center()
            .bg(if primary {
                Color::WHITE
            } else {
                Color::WHITE.with_alpha(0.11 + 0.07 * lit)
            })
            .scale(press)
            .child(icon(glyph, 14.0, if primary { Color::BLACK } else { TEXT }))
            .child(text(label, bold(13.0, if primary { Color::BLACK } else { TEXT })))
    };

    let mut folder_card = col().w_full().radius(22.0).bg(Color::hex(0x1f1f22)).clip();
    if folders.is_empty() {
        folder_card = folder_card.child(
            text("No watched folders yet. Click Add folder or Scan whole OS to index your music in place.", font(13.0, TEXT_SECONDARY)).p(16.0),
        );
    } else {
        for (i, folder) in folders.iter().enumerate() {
            let rm_id = id_at("local-rm-folder", i);
            if ui.clicked(rm_id) {
                *action = LocalAction::RemoveFolder(folder.clone());
            }
            if i > 0 {
                folder_card = folder_card.child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.06)));
            }
            let count = tracks.iter().filter(|t| Path::new(&t.path).starts_with(Path::new(folder))).count();
            let rm_lit = hover(ui, rm_id);
            folder_card = folder_card.child(
                row()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .align_center()
                    .child(
                        row()
                            .size(34.0, 34.0)
                            .radius(17.0)
                            .center()
                            .no_shrink()
                            .bg(Color::WHITE.with_alpha(0.09))
                            .child(icon("folder", 15.0, TEXT)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(folder_display_name(folder), bold(13.5, TEXT).lines(1)))
                            .child(text(format!("{folder} · {}", song_count(count)), font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(
                        row()
                            .id(rm_id)
                            .px(13.0)
                            .h(30.0)
                            .radius(15.0)
                            .center()
                            .no_shrink()
                            .bg(Color::rgba(0.95, 0.35, 0.35, 0.14 + 0.10 * rm_lit))
                            .child(text("Remove", bold(12.0, Color::rgba(1.0, 0.62, 0.62, 1.0)))),
                    ),
            );
        }
    }

    let mut out = col()
        .w_full()
        .gap(16.0)
        .child(
            row()
                .w_full()
                .wrap()
                .gap(10.0)
                .child(pill(ui, id("local-folders-add"), "folder", "Add folder", true))
                .child(pill(ui, id("local-folders-files"), "music", "Import songs", false))
                .child(pill(ui, id("local-folders-scan"), "search", "Scan whole OS", false))
                .child(pill(ui, id("local-folders-rescan"), "update", "Rescan", false)),
        )
        .child(text("Watched folders", bold(17.0, Color::WHITE.with_alpha(0.75)).tracking(-0.03)).margin(6.0, 0.0, 0.0, 2.0))
        .child(folder_card);

    if !files.is_empty() {
        let mut files_card = col().w_full().radius(22.0).bg(Color::hex(0x1f1f22)).clip();
        for (i, file) in files.iter().enumerate() {
            let rm_id = id_at("local-rm-file", i);
            if ui.clicked(rm_id) {
                *action = LocalAction::RemoveFile(file.clone());
            }
            if i > 0 {
                files_card = files_card.child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.06)));
            }
            let rm_lit = hover(ui, rm_id);
            files_card = files_card.child(
                row()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .align_center()
                    .child(
                        row()
                            .size(34.0, 34.0)
                            .radius(17.0)
                            .center()
                            .no_shrink()
                            .bg(Color::WHITE.with_alpha(0.09))
                            .child(icon("music", 15.0, TEXT)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(folder_display_name(file), bold(13.5, TEXT).lines(1)))
                            .child(text(file.clone(), font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(
                        row()
                            .id(rm_id)
                            .px(13.0)
                            .h(30.0)
                            .radius(15.0)
                            .center()
                            .no_shrink()
                            .bg(Color::rgba(0.95, 0.35, 0.35, 0.14 + 0.10 * rm_lit))
                            .child(text("Remove", bold(12.0, Color::rgba(1.0, 0.62, 0.62, 1.0)))),
                    ),
            );
        }
        out = out
            .child(text("Imported files (in place)", bold(17.0, Color::WHITE.with_alpha(0.75)).tracking(-0.03)).margin(10.0, 0.0, 0.0, 2.0))
            .child(files_card);
    }

    out
}

fn back_pill<'a>(ui: &mut Ui, label: &'static str) -> El<'a> {
    let me = id("local-sub-back");
    let lit = hover(ui, me);
    row()
        .id(me)
        .self_start()
        .gap(6.0)
        .px(14.0)
        .py(8.0)
        .radius(999.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.10 + 0.07 * lit))
        .child(icon("arrowLeft", 14.0, TEXT))
        .child(text(label, bold(13.0, TEXT)))
}

fn detail_actions<'a>(ui: &mut Ui) -> El<'a> {
    let play = id("local-detail-play");
    let shuf = id("local-detail-shuffle");
    let shuf_lit = hover(ui, shuf);
    row()
        .gap(10.0)
        .child(
            row()
                .id(play)
                .gap(8.0)
                .px(20.0)
                .h(38.0)
                .radius(19.0)
                .align_center()
                .bg(Color::WHITE)
                .scale(bounce(ui, play, 1.03, 0.95))
                .child(icon("play", 12.0, Color::BLACK))
                .child(text("Play", bold(13.5, Color::BLACK))),
        )
        .child(
            row()
                .id(shuf)
                .gap(8.0)
                .px(18.0)
                .h(38.0)
                .radius(19.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.11 + 0.06 * shuf_lit))
                .scale(bounce(ui, shuf, 1.03, 0.95))
                .child(icon("shuffle", 13.0, TEXT))
                .child(text("Shuffle", bold(13.5, TEXT))),
        )
}

fn matches_query(track: &LocalTrack, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    track.title.to_ascii_lowercase().contains(q)
        || track.artist.to_ascii_lowercase().contains(q)
        || track.album.to_ascii_lowercase().contains(q)
        || track.format.to_ascii_lowercase().contains(q)
        || track.path.to_ascii_lowercase().contains(q)
}

fn album_label(t: &LocalTrack) -> &str {
    if t.album.trim().is_empty() { "Singles & Unknown Album" } else { t.album.as_str() }
}

fn artist_label(t: &LocalTrack) -> &str {
    if t.artist.trim().is_empty() { "Unknown Artist" } else { t.artist.as_str() }
}

fn folder_display_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn parent_folder_name(path: &str) -> String {
    Path::new(path)
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Local file")
        .to_string()
}

fn song_count(n: usize) -> String {
    count_label(n, "song", "songs")
}

fn count_label(n: usize, singular: &str, plural: &str) -> String {
    if n == 1 { format!("1 {singular}") } else { format!("{n} {plural}") }
}

fn format_duration(secs: i64) -> String {
    if secs <= 0 {
        return "—".to_string();
    }
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}
