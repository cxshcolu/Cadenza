// Cadenza Playlist & Album detail page: atmospheric cover-tinted top banner + inline Add Songs picker + full-width track table

use super::{Covers, Opened};
use crate::backend::Collection;
use crate::gfx::{Color, Fill, Rect, Scene};
use crate::theme::{bold, font, BG, CONTENT_X, SURFACE, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::transport::play_glyph;
use crate::ui::{col, div, icon, id, id_at, image, row, text, text_raw, El, Reorder, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use cadenza_core::library::LibrarySnapshot;
use cadenza_core::local::LocalTrack;
use cadenza_core::youtube::models::SongItem;
use std::collections::HashSet;

// editorial header cover & table geometry
const COVER_SIZE: f32 = 188.0;
const BANNER_GAP: f32 = 28.0;
const THUMB: f32 = 42.0;
const ROW_PAD: f32 = 7.0;
const NAME_GAP: f32 = 14.0;
const INDEX_W: f32 = 28.0;
const ARTIST_SHARE: f32 = 0.28;
const TIME_W: f32 = 64.0;
const MORE_W: f32 = 32.0;
const GRIP_W: f32 = 28.0;
const RIGHT_GUTTER: f32 = 40.0;

// a row is its cover plus padding, and rows sit 2 apart, which is what scrolling and a drag count in
const STRIDE: f32 = THUMB + ROW_PAD * 2.0 + 2.0;

// small square sample fetched to extract the cover's ambient tint
const THEME_SAMPLE: f32 = 56.0;

pub struct CollectionPage {
    pub opened: Opened,
    pub loaded: Option<Result<Collection, String>>,
    // one of your own playlists, whose songs can be dragged into a new order or added to inline
    pub editable: bool,
    pub add_open: bool,
    pub add_query: String,
    pub filter_query: String,
    pub menu_open: bool,
    pub delete_armed: bool,
}

pub enum Action {
    None,
    Play(usize),
    Shuffle,
    Back,
    Retry,
    // a song's menu, from its ••• (anchored there) or a right click (at the pointer)
    Menu(usize, bool),
    // adds a song directly to this editable playlist
    AddSong(SongItem),
    // 1-tap clean duplicates on user playlists (removed duplicate songs, and whether their ID still exists in kept songs)
    CleanDuplicates(Vec<(SongItem, bool)>),
    // offline downloads for the whole playlist
    DownloadPlaylist,
    RemovePlaylistDownloads,
    // tapped (not dragged) the 3-bar reorder handle
    GripHint,
    // playlist burger-menu settings (mirrors Library's 3-dot menu)
    EditDetails,
    AddAllToQueue,
    PickPicture,
    ResetBackdrop,
    TogglePin,
    DeletePlaylist,
    // save an album or online collection directly into user Playlists without downloading
    SaveToPlaylists,
    // copy cross-platform shareable Cadenza playlist link to clipboard
    SharePlaylist,
}

impl CollectionPage {
    pub fn new(opened: Opened) -> Self {
        Self {
            opened,
            loaded: None,
            editable: false,
            add_open: false,
            add_query: String::new(),
            filter_query: String::new(),
            menu_open: false,
            delete_armed: false,
        }
    }

    // reads a drag on your own playlist's rows, and a drop moves the song on the page at once so this frame already draws the new order
    pub fn reorder(&mut self, ui: &mut Ui) -> (Reorder, Option<(String, String)>) {
        let count = self.collection().map_or(0, |c| c.songs.len());
        if !self.editable || count == 0 || !self.filter_query.trim().is_empty() {
            return (Reorder::default(), None);
        }
        let drag = ui.reorder(id("collection-rows"), count, STRIDE, |i| id_at("collection-grip", i));
        let Some((from, to, _)) = drag.dropped else { return (drag, None) };
        let Some(Ok(collection)) = self.loaded.as_mut() else { return (drag, None) };
        let moved = (collection.songs[from].id.clone(), collection.songs[to].id.clone());
        let song = collection.songs.remove(from);
        collection.songs.insert(to, song);
        (drag, Some(moved))
    }

    fn collection(&self) -> Option<&Collection> {
        self.loaded.as_ref().and_then(|r| r.as_ref().ok())
    }

    pub fn cover(&self) -> Option<&str> {
        self.collection().and_then(|c| c.cover.as_deref()).or(self.opened.cover.as_deref())
    }

    pub fn songs(&self) -> &[SongItem] {
        self.collection().map_or(&[], |c| c.songs.as_slice())
    }

    pub fn title(&self) -> &str {
        self.collection().map_or(self.opened.title.as_str(), |c| c.title.as_str())
    }

    // Studio Slate canvas with a soft top ambient wash tinted by the cover's palette (transparent when a custom wallpaper is active)
    #[allow(clippy::too_many_arguments)]
    pub fn backdrop(
        &self,
        scene: &mut Scene,
        covers: &mut Covers<'_>,
        area: Rect,
        theme: Color,
        _live_canvas: Option<crate::gfx::ImageId>,
        _canvas_fade: f32,
        has_wallpaper: bool,
    ) {
        if has_wallpaper {
            scene.fill(area, 0.0, BG.with_alpha(0.28));
        } else {
            scene.fill(area, 0.0, BG);
        }
        if let Some(u) = self.cover().map(str::to_string) {
            let _ = covers.get(&u, THEME_SAMPLE, THEME_SAMPLE);
        }
        let wash_h = (area.h * 0.52).clamp(280.0, 440.0);
        let wash_rect = Rect::new(area.x, area.y, area.w, wash_h);
        scene.fill(
            wash_rect,
            0.0,
            Fill::Linear {
                from: (area.x, area.y),
                to: (area.x, area.y + wash_h),
                start: theme.with_alpha(0.58),
                end: BG.with_alpha(0.0),
            },
        );
        // subtle radial glow anchored behind the cover artwork
        let glow_r = 320.0;
        let gx = area.x + CONTENT_X + COVER_SIZE * 0.5;
        let gy = area.y + 160.0;
        scene.fill(
            Rect::new(gx - glow_r, gy - glow_r, glow_r * 2.0, glow_r * 2.0),
            glow_r,
            Fill::Radial {
                center: (gx, gy),
                radius: (glow_r, glow_r),
                inner: theme.with_alpha(0.24),
                outer: Color::TRANSPARENT,
                eased: true,
            },
        );
    }

    // playing is the song playing now, if any, so its row and the play button reflect active playback
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        area: Rect,
        top: f32,
        playing: Option<&str>,
        sounding: bool,
        drag: &Reorder,
        library: Option<&LibrarySnapshot>,
        local_tracks: &[LocalTrack],
        downloaded_ids: &HashSet<String>,
        hide_hero_cover: bool,
    ) -> (El<'a>, Action) {
        let mut action = Action::None;
        if ui.clicked(id("collection-back")) {
            action = Action::Back;
        }
        if ui.clicked(id("collection-play")) {
            action = Action::Play(0);
        }
        if ui.clicked(id("collection-shuffle")) {
            action = Action::Shuffle;
        }
        if ui.clicked(id("collection-download")) {
            let all_dl = self.loaded.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|c| {
                !c.songs.is_empty() && c.songs.iter().all(|s| downloaded_ids.contains(&s.id))
            });
            action = if all_dl {
                Action::RemovePlaylistDownloads
            } else {
                Action::DownloadPlaylist
            };
        }
        if ui.clicked(id("collection-retry")) {
            action = Action::Retry;
        }
        if self.editable && (ui.clicked(id("collection-clean-dups")) || ui.clicked(id("col-menu-clean-dups"))) {
            self.menu_open = false;
            if let Some(Ok(col)) = self.loaded.as_mut() {
                let removed = deduplicate_songs(&mut col.songs);
                if !removed.is_empty() {
                    action = Action::CleanDuplicates(removed);
                }
            }
        }
        if self.editable && ui.clicked(id("collection-add-toggle")) {
            self.add_open = !self.add_open;
            self.menu_open = false;
            if self.add_open {
                ui.focus(id("collection-add-q"));
            }
        }
        if self.editable && ui.clicked(id("collection-burger")) {
            self.menu_open = !self.menu_open;
            self.delete_armed = false;
        }
        if self.menu_open {
            if ui.clicked(id("col-menu-scrim")) || ui.clicked(id("col-menu-close")) {
                self.menu_open = false;
                self.delete_armed = false;
            } else if ui.clicked(id("col-menu-dl")) {
                self.menu_open = false;
                action = Action::DownloadPlaylist;
            } else if ui.clicked(id("col-menu-rm-dl")) {
                self.menu_open = false;
                action = Action::RemovePlaylistDownloads;
            } else if ui.clicked(id("col-menu-edit")) {
                self.menu_open = false;
                action = Action::EditDetails;
            } else if ui.clicked(id("col-menu-queue")) {
                self.menu_open = false;
                action = Action::AddAllToQueue;
            } else if ui.clicked(id("col-menu-pic")) {
                self.menu_open = false;
                action = Action::PickPicture;
            } else if ui.clicked(id("col-menu-bd")) {
                self.menu_open = false;
                action = Action::ResetBackdrop;
            } else if ui.clicked(id("col-menu-pin")) {
                self.menu_open = false;
                action = Action::TogglePin;
            } else if ui.clicked(id("col-menu-del")) {
                if self.delete_armed {
                    self.menu_open = false;
                    self.delete_armed = false;
                    action = Action::DeletePlaylist;
                } else {
                    self.delete_armed = true;
                }
            }
        }

        if ui.clicked(id("collection-save-pl")) {
            action = Action::SaveToPlaylists;
        }
        if ui.clicked(id("collection-share")) {
            action = Action::SharePlaylist;
        }

        // Build candidate list for the inline "+ Add songs" drawer before borrowing self immutably
        let candidates: Vec<SongItem> = if self.editable && self.add_open {
            let existing: HashSet<String> = self.songs().iter().map(|s| s.id.clone()).collect();
            let q = self.add_query.trim().to_lowercase();
            let mut seen = existing;
            let mut out = Vec::new();
            let mut consider = |song: &SongItem| {
                if out.len() >= 8 || song.id.is_empty() || seen.contains(&song.id) {
                    return;
                }
                let matches_q = q.is_empty()
                    || song.title.to_lowercase().contains(&q)
                    || song.artist_names().to_lowercase().contains(&q);
                if matches_q {
                    seen.insert(song.id.clone());
                    out.push(song.clone());
                }
            };
            if let Some(snap) = library {
                for s in &snap.recent_songs {
                    consider(s);
                }
                for s in &snap.liked_songs {
                    consider(s);
                }
            }
            for t in local_tracks {
                consider(&t.song());
            }
            out
        } else {
            Vec::new()
        };

        // Handle clicks on candidate "+ Add" buttons
        if let Some(picked) = candidates
            .iter()
            .enumerate()
            .find(|(k, _)| ui.clicked(id_at("collection-add-pick", *k)))
            .map(|(_, s)| s.clone())
        {
            if let Some(Ok(col)) = self.loaded.as_mut() {
                if !col.songs.iter().any(|s| s.id == picked.id) {
                    col.songs.push(picked.clone());
                }
            }
            action = Action::AddSong(picked);
        }

        // Render the inline search input (borrows &mut self.add_query)
        let add_input = if self.editable && self.add_open {
            let (field, _, _) = text_field(
                ui,
                id("collection-add-q"),
                &mut self.add_query,
                TextFieldOpts {
                    placeholder: "Search your recent, liked, or local tracks to add…",
                    max_len: 100,
                    font_size: 13.5,
                    height: 38.0,
                    radius: 10.0,
                    px: 14.0,
                    icon_size: 14.0,
                    border: true,
                    tracking: -0.01,
                    icon: Some("search"),
                    clearable: true,
                    bg: Some(Color::WHITE.with_alpha(0.06)),
                    ..TextFieldOpts::default()
                },
            );
            Some(field)
        } else {
            None
        };

        // In-playlist Search filter input (shown whenever the collection has tracks)
        let has_tracks = !self.songs().is_empty();
        let filter_input = if has_tracks {
            let (field, _, _) = text_field(
                ui,
                id("collection-filter-q"),
                &mut self.filter_query,
                TextFieldOpts {
                    placeholder: "Filter tracks in this playlist…",
                    max_len: 100,
                    font_size: 13.0,
                    height: 36.0,
                    radius: 10.0,
                    px: 13.0,
                    icon_size: 13.5,
                    border: true,
                    tracking: -0.01,
                    icon: Some("search"),
                    clearable: true,
                    bg: Some(Color::WHITE.with_alpha(0.05)),
                    ..TextFieldOpts::default()
                },
            );
            Some(field)
        } else {
            None
        };

        let dup_count = if self.editable { count_duplicates(self.songs()) } else { 0 };

        let this: &'a Self = self;
        let mobile = crate::system::MOBILE || area.w < 560.0;
        let accent = crate::theme::accent();
        let liquid = crate::theme::is_liquid_glass();
        let emerald = Color::hex(0x34d399);
        let (title, subtitle) = match this.collection() {
            Some(c) => (c.title.as_str(), c.subtitle.as_str()),
            None => (this.opened.title.as_str(), ""),
        };
        let song_count = this.songs().len();
        let eligible_count = this.songs().iter().filter(|s| s.source.is_none()).count();
        let downloaded_count = this.songs().iter().filter(|s| downloaded_ids.contains(&s.id)).count();
        let all_downloaded = eligible_count > 0 && downloaded_count >= eligible_count;
        let is_downloads_page = matches!(&this.opened.id, crate::backend::CollectionId::Playlist(p) if p == crate::backend::LOCAL_DOWNLOADS_ID);
        let total_secs: i64 = this.songs().iter().filter_map(|s| s.duration).sum();
        let sub_is_count = subtitle.ends_with(" song") || subtitle.ends_with(" songs");
        let meta_line = if song_count == 0 {
            if sub_is_count { "Empty playlist".to_string() } else { subtitle.to_string() }
        } else {
            let count_str = if song_count == 1 { "1 track".to_string() } else { format!("{song_count} tracks") };
            let dur_str = if total_secs >= 3600 {
                format!("{} hr {} min", total_secs / 3600, (total_secs % 3600) / 60)
            } else if total_secs >= 60 {
                format!("{} min", total_secs / 60)
            } else {
                String::new()
            };
            let dl_str = if !is_downloads_page && downloaded_count > 0 {
                format!("{downloaded_count} saved")
            } else {
                String::new()
            };
            let show_sub = !subtitle.is_empty() && !sub_is_count;
            let mut parts: Vec<String> = Vec::new();
            if show_sub {
                parts.push(subtitle.to_string());
            }
            parts.push(count_str);
            if !dur_str.is_empty() {
                parts.push(dur_str);
            }
            if !dl_str.is_empty() {
                parts.push(dl_str);
            }
            parts.join("  ·  ")
        };

        let mine = this.songs().iter().any(|s| Some(s.id.as_str()) == playing);
        let sounding_here = mine && sounding;

        let cover_sz = if mobile { 152.0 } else { COVER_SIZE };
        let cover_rad = if mobile { 14.0 } else { 16.0 };
        let cover_img = this.cover().and_then(|u| covers.get(u, cover_sz, cover_sz));
        let base_cover = if let Some(mix_num) = super::home::daily_mix_number(title) {
            super::home::daily_mix_cover(mix_num, cover_img, cover_sz, cover_rad, 0.0)
        } else {
            div()
                .size(cover_sz, cover_sz)
                .no_shrink()
                .radius(cover_rad)
                .bg(SURFACE)
                .stroke(1.0, Color::WHITE.with_alpha(0.12))
                .shadow(14.0, 36.0, Color::BLACK.with_alpha(0.45))
                .clip()
                .child_opt(cover_img.map(|img| image(img).size(cover_sz, cover_sz)))
                .child_if(cover_img.is_none(), || {
                    div().w_full().h_full().center().child(icon(if is_downloads_page { "download" } else { "music" }, if mobile { 38.0 } else { 46.0 }, if is_downloads_page { emerald } else { TEXT_TERTIARY }))
                })
        };
        let cover_art = base_cover
            .id(id("collection-hero-art"))
            .opacity(if hide_hero_cover { 0.0 } else { 1.0 });

        let play_id = id("collection-play");
        let play_lit = hover(ui, play_id);
        let play_press = bounce(ui, play_id, 1.03, 0.95);
        let glyph = play_glyph(ui, play_id, sounding_here, (13.0, 15.0), BG);
        let play_btn = row()
            .id(play_id)
            .h(40.0)
            .px(if mobile { 20.0 } else { 22.0 })
            .gap(8.0)
            .align_center()
            .no_shrink()
            .radius(11.0)
            .bg(accent.lerp(Color::WHITE, 0.12 * play_lit))
            .scale(play_press)
            .child(glyph)
            .child(text(if sounding_here { "Pause" } else { "Play" }, bold(14.0, BG)));

        let shuffle_id = id("collection-shuffle");
        let shuffle_lit = hover(ui, shuffle_id);
        let shuffle_press = bounce(ui, shuffle_id, 1.03, 0.95);
        let mut shuffle_btn = if mobile {
            row()
                .id(shuffle_id)
                .size(40.0, 40.0)
                .center()
                .no_shrink()
                .radius(11.0)
                .bg(if liquid { Color::WHITE.with_alpha(0.09 + 0.08 * shuffle_lit) } else { SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * shuffle_lit) })
                .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * shuffle_lit } else { 0.12 + 0.10 * shuffle_lit }))
                .scale(shuffle_press)
                .child(icon("shuffle", 16.0, TEXT))
        } else {
            row()
                .id(shuffle_id)
                .h(40.0)
                .px(18.0)
                .gap(8.0)
                .align_center()
                .radius(11.0)
                .bg(if liquid { Color::WHITE.with_alpha(0.09 + 0.08 * shuffle_lit) } else { SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * shuffle_lit) })
                .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * shuffle_lit } else { 0.12 + 0.10 * shuffle_lit }))
                .scale(shuffle_press)
                .child(icon("shuffle", 15.0, TEXT))
                .child(text("Shuffle", bold(13.5, TEXT)))
        };
        if liquid {
            shuffle_btn = shuffle_btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
        }

        let dl_btn = if eligible_count > 0 && !is_downloads_page {
            let dl_id = id("collection-download");
            let dl_lit = hover(ui, dl_id);
            let dl_press = bounce(ui, dl_id, 1.03, 0.95);
            let fg = if all_downloaded { emerald } else { TEXT };
            let mut btn = if mobile {
                row()
                    .id(dl_id)
                    .size(40.0, 40.0)
                    .center()
                    .no_shrink()
                    .radius(11.0)
                    .bg(if all_downloaded {
                        emerald.with_alpha(0.18 + 0.06 * dl_lit)
                    } else if liquid {
                        Color::WHITE.with_alpha(0.09 + 0.08 * dl_lit)
                    } else {
                        SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * dl_lit)
                    })
                    .stroke(
                        1.0,
                        if all_downloaded {
                            emerald.with_alpha(0.55)
                        } else {
                            Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * dl_lit } else { 0.12 + 0.10 * dl_lit })
                        },
                    )
                    .scale(dl_press)
                    .child(icon(if all_downloaded { "check" } else { "download" }, 16.0, fg))
            } else {
                row()
                    .id(dl_id)
                    .h(40.0)
                    .px(16.0)
                    .gap(7.0)
                    .align_center()
                    .radius(11.0)
                    .bg(if all_downloaded {
                        emerald.with_alpha(0.18 + 0.06 * dl_lit)
                    } else if liquid {
                        Color::WHITE.with_alpha(0.09 + 0.08 * dl_lit)
                    } else {
                        SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * dl_lit)
                    })
                    .stroke(
                        1.0,
                        if all_downloaded {
                            emerald.with_alpha(0.55)
                        } else {
                            Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * dl_lit } else { 0.12 + 0.10 * dl_lit })
                        },
                    )
                    .scale(dl_press)
                    .child(icon(if all_downloaded { "check" } else { "download" }, 14.5, fg))
                    .child(text(if all_downloaded { "Downloaded" } else { "Download" }, bold(13.5, fg)))
            };
            if liquid && !all_downloaded {
                btn = btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
            }
            Some(btn)
        } else {
            None
        };

        let add_btn = if this.editable {
            let add_id = id("collection-add-toggle");
            let add_lit = hover(ui, add_id);
            let add_press = bounce(ui, add_id, 1.03, 0.95);
            let active = this.add_open;
            let mut btn = if mobile {
                row()
                    .id(add_id)
                    .size(40.0, 40.0)
                    .center()
                    .no_shrink()
                    .radius(11.0)
                    .bg(if active {
                        accent.with_alpha(0.22)
                    } else if liquid {
                        Color::WHITE.with_alpha(0.09 + 0.08 * add_lit)
                    } else {
                        SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * add_lit)
                    })
                    .stroke(
                        1.0,
                        if active {
                            accent.with_alpha(0.55)
                        } else {
                            Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * add_lit } else { 0.12 + 0.10 * add_lit })
                        },
                    )
                    .scale(add_press)
                    .child(icon(if active { "close" } else { "plus" }, 16.0, if active { accent } else { TEXT }))
            } else {
                row()
                    .id(add_id)
                    .h(40.0)
                    .px(16.0)
                    .gap(7.0)
                    .align_center()
                    .radius(11.0)
                    .bg(if active {
                        accent.with_alpha(0.22)
                    } else if liquid {
                        Color::WHITE.with_alpha(0.09 + 0.08 * add_lit)
                    } else {
                        SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * add_lit)
                    })
                    .stroke(
                        1.0,
                        if active {
                            accent.with_alpha(0.55)
                        } else {
                            Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * add_lit } else { 0.12 + 0.10 * add_lit })
                        },
                    )
                    .scale(add_press)
                    .child(icon(if active { "close" } else { "plus" }, 13.5, if active { accent } else { TEXT }))
                    .child(text(if active { "Done" } else { "Add songs" }, bold(13.5, if active { accent } else { TEXT })))
            };
            if liquid && !active {
                btn = btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
            }
            Some(btn)
        } else {
            None
        };

        let burger_btn = if this.editable {
            let b_id = id("collection-burger");
            let b_lit = hover(ui, b_id);
            let b_press = bounce(ui, b_id, 1.04, 0.94);
            let active = this.menu_open;
            let mut btn = row()
                .id(b_id)
                .size(40.0, 40.0)
                .center()
                .no_shrink()
                .radius(11.0)
                .bg(if active {
                    accent.with_alpha(0.22)
                } else if liquid {
                    Color::WHITE.with_alpha(0.09 + 0.08 * b_lit)
                } else {
                    SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * b_lit)
                })
                .stroke(
                    1.0,
                    if active {
                        accent.with_alpha(0.55)
                    } else {
                        Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * b_lit } else { 0.12 + 0.10 * b_lit })
                    },
                )
                .scale(b_press)
                .child(icon("queue", 16.0, if active { accent } else { TEXT }));
            if liquid && !active {
                btn = btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
            }
            Some(btn)
        } else {
            None
        };

        let clean_dups_btn = if this.editable && dup_count > 0 {
            let cd_id = id("collection-clean-dups");
            let cd_lit = hover(ui, cd_id);
            let cd_press = bounce(ui, cd_id, 1.03, 0.95);
            let warn = Color::hex(0xf59e0b);
            Some(
                row()
                    .id(cd_id)
                    .h(40.0)
                    .px(14.0)
                    .gap(7.0)
                    .align_center()
                    .no_shrink()
                    .radius(11.0)
                    .bg(warn.with_alpha(0.16 + 0.08 * cd_lit))
                    .stroke(1.0, warn.with_alpha(0.45 + 0.15 * cd_lit))
                    .scale(cd_press)
                    .child(icon("sparkles", 14.0, warn))
                    .child(text(format!("Clean duplicates ({dup_count})"), bold(13.0, warn))),
            )
        } else {
            None
        };

        let already_saved_as_pl = !this.editable
            && library.is_some_and(|snap| {
                snap.playlists
                    .iter()
                    .any(|p| p.name.trim().eq_ignore_ascii_case(title.trim()))
            });

        let save_pl_btn = if !this.editable && !is_downloads_page && !this.songs().is_empty() {
            let sp_id = id("collection-save-pl");
            let sp_lit = hover(ui, sp_id);
            let sp_press = bounce(ui, sp_id, 1.03, 0.95);
            let fg = if already_saved_as_pl { accent } else { TEXT };
            let mut btn = row()
                .id(sp_id)
                .h(40.0)
                .px(16.0)
                .gap(7.0)
                .align_center()
                .no_shrink()
                .radius(11.0)
                .bg(if already_saved_as_pl {
                    accent.with_alpha(0.18 + 0.06 * sp_lit)
                } else if liquid {
                    Color::WHITE.with_alpha(0.09 + 0.08 * sp_lit)
                } else {
                    SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * sp_lit)
                })
                .stroke(
                    1.0,
                    if already_saved_as_pl {
                        accent.with_alpha(0.55)
                    } else {
                        Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * sp_lit } else { 0.12 + 0.10 * sp_lit })
                    },
                )
                .scale(sp_press)
                .child(icon(if already_saved_as_pl { "check" } else { "playlistAdd" }, 14.5, fg))
                .child(text(if already_saved_as_pl { "Saved" } else { "Save to Playlists" }, bold(13.5, fg)));
            if liquid && !already_saved_as_pl {
                btn = btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
            }
            Some(btn)
        } else {
            None
        };

        let share_btn = if !this.songs().is_empty() && !is_downloads_page {
            let sh_id = id("collection-share");
            let sh_lit = hover(ui, sh_id);
            let sh_press = bounce(ui, sh_id, 1.03, 0.95);
            let mut btn = row()
                .id(sh_id)
                .h(40.0)
                .px(if mobile { 12.0 } else { 15.0 })
                .gap(7.0)
                .align_center()
                .no_shrink()
                .radius(11.0)
                .bg(if liquid {
                    Color::WHITE.with_alpha(0.09 + 0.08 * sh_lit)
                } else {
                    SURFACE.lerp(SURFACE_ELEVATED, 0.5 + 0.5 * sh_lit)
                })
                .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.22 + 0.14 * sh_lit } else { 0.12 + 0.10 * sh_lit }))
                .scale(sh_press)
                .child(icon("share", 14.5, TEXT))
                .child_if(!mobile, || text("Share", bold(13.5, TEXT)));
            if liquid {
                btn = btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
            }
            Some(btn)
        } else {
            None
        };

        let eyebrow = if is_downloads_page { "OFFLINE" } else if this.editable { "PLAYLIST" } else { "COLLECTION" };
        let actions_row = row()
            .gap(if mobile { 8.0 } else { 10.0 })
            .align_center()
            .wrap()
            .margin(if mobile { 10.0 } else { 14.0 }, 0.0, 0.0, 0.0)
            .child(play_btn)
            .child(shuffle_btn)
            .child_opt(save_pl_btn)
            .child_opt(dl_btn)
            .child_opt(share_btn)
            .child_opt(add_btn)
            .child_opt(clean_dups_btn)
            .child_opt(burger_btn);

        let banner = if mobile {
            col()
                .w_full()
                .align_center()
                .gap(10.0)
                .margin(0.0, 0.0, 16.0, 0.0)
                .child(cover_art)
                .child(
                    col()
                        .w_full()
                        .align_center()
                        .gap(3.0)
                        .child(text(eyebrow, bold(10.0, if is_downloads_page { emerald } else { accent }).tracking(0.10)))
                        .child(text_raw(title, bold(22.0, TEXT).tracking(-0.035).line_height(1.12).align(crate::gfx::Align::Center).lines(2)))
                        .child_if(!meta_line.is_empty(), || {
                            text(meta_line, font(12.0, TEXT_SECONDARY).align(crate::gfx::Align::Center).lines(1)).margin(2.0, 0.0, 0.0, 0.0)
                        })
                        .child(actions_row),
                )
        } else {
            let info = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(text(eyebrow, bold(11.0, accent).tracking(0.10)))
                .child(text_raw(title, bold(34.0, TEXT).tracking(-0.04).line_height(1.08).lines(2)))
                .child_if(!meta_line.is_empty(), || {
                    text(meta_line, font(13.5, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)
                })
                .child(actions_row);

            row()
                .w_full()
                .gap(BANNER_GAP)
                .align_end()
                .margin(0.0, 0.0, 24.0, 0.0)
                .child(cover_art)
                .child(info)
        };

        // Inline "+ Add songs" drawer
        let add_drawer = add_input.map(|field| {
            let mut drawer = col()
                .w_full()
                .p(16.0)
                .gap(10.0)
                .radius(14.0)
                .margin(0.0, 0.0, 22.0, 0.0)
                .bg(if liquid { Color::WHITE.with_alpha(0.07) } else { SURFACE.with_alpha(0.88) })
                .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.20 } else { 0.10 }))
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(text("Add songs to playlist", bold(14.5, TEXT)))
                        .child(text("From your recent, liked & local library", font(12.0, TEXT_TERTIARY))),
                )
                .child(field);
            if candidates.is_empty() {
                drawer = drawer.child(
                    text("No matching tracks found to add.", font(13.0, TEXT_TERTIARY)).margin(4.0, 0.0, 2.0, 2.0),
                );
            } else {
                for (k, song) in candidates.iter().enumerate() {
                    let pick_id = id_at("collection-add-pick", k);
                    let lit = hover(ui, pick_id);
                    let thumb = covers.get(&song.thumbnail, 34.0, 34.0);
                    drawer = drawer.child(
                        row()
                            .w_full()
                            .gap(12.0)
                            .pad(5.0, 8.0, 5.0, 6.0)
                            .radius(9.0)
                            .align_center()
                            .bg(Color::WHITE.with_alpha(0.04 * lit))
                            .child(
                                div()
                                    .size(34.0, 34.0)
                                    .radius(7.0)
                                    .bg(SURFACE_ELEVATED)
                                    .no_shrink()
                                    .clip()
                                    .child_opt(thumb.map(|t| image(t).size(34.0, 34.0))),
                            )
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(2.0)
                                    .child(text(song.title.clone(), bold(13.5, TEXT).lines(1)))
                                    .child(text(song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1))),
                            )
                            .child(
                                row()
                                    .id(pick_id)
                                    .h(30.0)
                                    .px(12.0)
                                    .gap(5.0)
                                    .radius(8.0)
                                    .align_center()
                                    .no_shrink()
                                    .bg(accent.with_alpha(0.18 + 0.14 * lit))
                                    .stroke(1.0, accent.with_alpha(0.38 + 0.25 * lit))
                                    .child(icon("plus", 11.0, accent))
                                    .child(text("Add", bold(12.0, accent))),
                            ),
                    );
                }
            }
            if liquid {
                drawer = drawer.glass(crate::theme::liquid_blur() * 0.8, crate::theme::liquid_sat()).clip();
            }
            drawer
        });

        let left_pad = if mobile { 16.0 } else { CONTENT_X };
        let right_pad = if mobile { 16.0 } else { RIGHT_GUTTER };
        let content_w = (area.w - left_pad - right_pad).max(280.0);
        let artist_w = (content_w * ARTIST_SHARE).clamp(120.0, 280.0).round();
        let top_pad = if mobile { top.max(38.0) + 6.0 } else { top.max(44.0) + 12.0 };
        let list_id = id("collection-rows");

        // Inline Back button living naturally inside the playlist page right above the cover art
        let back_id = id("collection-back");
        let back_lit = hover(ui, back_id);
        let back_press = bounce(ui, back_id, 1.03, 0.95);
        let mut back_inline = row()
            .id(back_id)
            .self_start()
            .no_shrink()
            .h(34.0)
            .px(12.0)
            .gap(6.0)
            .radius(10.0)
            .margin(0.0, 0.0, 18.0, 0.0)
            .align_center()
            .bg(if liquid { Color::WHITE.with_alpha(0.08 + 0.09 * back_lit) } else { SURFACE.lerp(SURFACE_ELEVATED, 0.4 + 0.6 * back_lit) })
            .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.20 + 0.14 * back_lit } else { 0.10 + 0.09 * back_lit }))
            .scale(back_press)
            .child(icon("arrowLeft", 14.0, TEXT))
            .child(text("Back", bold(12.5, TEXT)));
        if liquid {
            back_inline = back_inline.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
        }

        let filter_bar = filter_input.map(|field| {
            row()
                .w_full()
                .max_w(420.0)
                .margin(0.0, 0.0, 14.0, 0.0)
                .child(field)
        });

        let mut scroller = col()
            .scroll_y(list_id)
            .scrollbar_clear(top.max(54.0), 24.0)
            .w_full()
            .h_full()
            .pad(top_pad, right_pad, if mobile { 32.0 } else { 136.0 }, left_pad)
            .child(back_inline)
            .child(banner)
            .child_opt(add_drawer)
            .child_opt(filter_bar)
            .child_if(!mobile, || header(artist_w, this.editable && this.filter_query.trim().is_empty()))
            .child_if(!mobile, || div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.08)).margin(0.0, 0.0, 6.0, 0.0));

        match &this.loaded {
            None => {
                let block = |w: f32| div().h(12.0).w(w).radius(6.0).bg(Color::WHITE.with_alpha(0.10));
                for _ in 0..8 {
                    scroller = scroller.child(
                        row()
                            .gap(NAME_GAP)
                            .p(ROW_PAD)
                            .align_center()
                            .child(div().size(THUMB, THUMB).radius(8.0).bg(Color::WHITE.with_alpha(0.09)))
                            .child(block(210.0)),
                    );
                }
            }
            Some(Err(message)) => {
                scroller = scroller
                    .child(text_raw(crate::i18n::tr(message.as_str().into()), font(15.0, TEXT_SECONDARY)).margin(12.0, 0.0, 0.0, 0.0))
                    .child(
                        row()
                            .id(id("collection-retry"))
                            .self_start()
                            .h(36.0)
                            .px(18.0)
                            .radius(10.0)
                            .margin(12.0, 0.0, 0.0, 0.0)
                            .center()
                            .bg(accent)
                            .child(text("Try again", bold(13.0, BG))),
                    );
            }
            Some(Ok(collection)) => {
                let q = this.filter_query.trim().to_lowercase();
                let filtering = !q.is_empty();
                let visible: Vec<(usize, &SongItem)> = collection
                    .songs
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| {
                        !filtering
                            || s.title.to_lowercase().contains(&q)
                            || s.artist_names().to_lowercase().contains(&q)
                            || s.album.as_ref().is_some_and(|a| a.name.to_lowercase().contains(&q))
                    })
                    .collect();
                let count = visible.len();
                let stride = STRIDE;
                let scroll_y = ui.scroll_offset(list_id);
                let drawer_extra = if this.add_open { 140.0 + candidates.len() as f32 * 48.0 } else { 0.0 };
                let filter_extra = if has_tracks { 50.0 } else { 0.0 };
                let head_h = top_pad + 52.0 + cover_sz + 24.0 + drawer_extra + filter_extra + if mobile { 84.0 } else { 37.0 };
                let start = (((scroll_y - head_h) / stride).floor() as isize - 3).clamp(0, count as isize) as usize;
                let end = (((scroll_y - head_h + area.h) / stride).ceil() as isize + 3).clamp(start as isize, count as isize) as usize;

                if count == 0 {
                    let empty_msg = if filtering {
                        "No tracks in this playlist match your search."
                    } else if is_downloads_page {
                        "No downloaded songs yet. Tap Download on any song or playlist to play it offline."
                    } else if this.editable {
                        "No tracks in this playlist yet. Tap + above to start adding songs."
                    } else {
                        "No tracks in this collection yet."
                    };
                    scroller = scroller.child(
                        text(empty_msg, font(14.0, TEXT_TERTIARY))
                            .margin(18.0, 0.0, 0.0, 4.0),
                    );
                }
                if start > 0 {
                    scroller = scroller.child(div().h((start as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                for &(i, song) in &visible[start..end] {
                    let me = id_at("collection-row", i);
                    let more = id_at("collection-more", i);
                    if ui.clicked(me) {
                        action = Action::Play(i);
                    }
                    if ui.clicked(more) {
                        action = Action::Menu(i, false);
                    }
                    if ui.context_clicked(me) || ui.context_clicked(more) {
                        action = Action::Menu(i, true);
                    }
                    let lit = hover(ui, me);
                    let more_lit = hover(ui, more);
                    let current = Some(song.id.as_str()) == playing;
                    let thumb = covers.get(&song.thumbnail, THUMB, THUMB);

                    let idx_cell = row().w(INDEX_W).no_shrink().center().child(if current {
                        icon("volume", 14.0, accent)
                    } else {
                        text(format!("{}", i + 1), font(12.5, TEXT_TERTIARY.lerp(TEXT, lit)))
                    });

                    let art = div()
                        .size(THUMB, THUMB)
                        .no_shrink()
                        .radius(8.0)
                        .bg(SURFACE)
                        .clip()
                        .child_opt(thumb.map(|t| image(t).size(THUMB, THUMB)))
                        .child_if(current, || {
                            div()
                                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .center()
                                .bg(Color::BLACK.with_alpha(0.45))
                                .child(icon("volume", 15.0, accent))
                        });

                    let name = text_raw(song.title.as_str(), bold(14.0, if current { accent } else { TEXT }).lines(1)).min_w(0.0);
                    let more_button = row()
                        .id(more)
                        .w(MORE_W)
                        .h(28.0)
                        .no_shrink()
                        .radius(8.0)
                        .center()
                        .bg(Color::WHITE.with_alpha(0.10 * more_lit))
                        .child(icon("more", 15.0, Color::WHITE.with_alpha(0.65 + 0.35 * lit.max(more_lit))));

                    let row_bg = if current {
                        accent.with_alpha(0.11 + 0.05 * lit)
                    } else {
                        Color::WHITE.with_alpha(0.06 * lit)
                    };

                    let is_saved = downloaded_ids.contains(&song.id);
                    let artist_line = row()
                        .gap(5.0)
                        .align_center()
                        .min_w(0.0)
                        .child_if(is_saved, || icon("download", 11.5, emerald).no_shrink())
                        .child(text(song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1)).min_w(0.0));

                    let mut line = if mobile {
                        row()
                            .id(me)
                            .gap(11.0)
                            .pad(7.0, 2.0, 7.0, 4.0)
                            .margin(0.0, 0.0, 2.0, 0.0)
                            .radius(12.0)
                            .align_center()
                            .bg(row_bg)
                            .child(art)
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(2.0)
                                    .child(name)
                                    .child(artist_line),
                            )
                            .child(more_button)
                    } else {
                        let title_row = row()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(7.0)
                            .align_center()
                            .child(name)
                            .child_if(is_saved, || icon("download", 12.0, emerald).no_shrink());
                        row()
                            .id(me)
                            .gap(NAME_GAP)
                            .p(ROW_PAD)
                            .margin(0.0, 0.0, 2.0, 0.0)
                            .radius(10.0)
                            .align_center()
                            .bg(row_bg)
                            .child(idx_cell)
                            .child(art)
                            .child(title_row)
                            .child(cell(song.artist_names(), artist_w))
                            .child(cell(song.duration.map(clock).unwrap_or_default(), TIME_W))
                            .child(more_button)
                    };

                    if this.editable && !filtering {
                        let grip = id_at("collection-grip", i);
                        if ui.clicked(grip) && drag.dropped.is_none() {
                            action = Action::GripHint;
                        }
                        let grip_lit = hover(ui, grip);
                        let held_here = drag.lifts(i);
                        line = line.child(
                            row()
                                .id(grip)
                                .w(if mobile { 34.0 } else { GRIP_W })
                                .h(if mobile { 38.0 } else { 28.0 })
                                .no_shrink()
                                .radius(8.0)
                                .center()
                                .bg(Color::WHITE.with_alpha(if held_here { 0.16 } else { 0.10 * grip_lit }))
                                .child(icon("list", 15.0, if held_here { accent } else { Color::WHITE.with_alpha(0.46 + 0.44 * lit.max(grip_lit)) })),
                        );
                        let shift = ui.reorder_shift(drag, i, id(&song.id), STRIDE);
                        if held_here {
                            line = line.bg(SURFACE_ELEVATED).shadow(10.0, 24.0, Color::BLACK.with_alpha(0.45)).scale(1.015);
                        }
                        line = line.offset(0.0, shift);
                    }
                    scroller = scroller.child(line);
                }
                if end < count {
                    scroller = scroller.child(div().h(((count - end) as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
            }
        }

        let menu_anim = ui.flag(id("col-menu-open"), this.editable && this.menu_open, 0.18);
        let overlay = if menu_anim > 0.001 && this.editable {
            let pid = match &this.opened.id {
                crate::backend::CollectionId::Playlist(id) => Some(id.as_str()),
                _ => None,
            };
            let summary = pid.and_then(|p| library.and_then(|s| s.playlists.iter().find(|pl| pl.id == p)));
            let is_pinned = summary.is_some_and(|p| p.is_pinned);
            let using_picked = summary
                .and_then(|p| crate::pages::library::parse_cover_choice(p.cover.as_deref()))
                .is_some_and(|c| matches!(c, crate::pages::artwork::CoverChoice::Picked(_)));
            let using_backdrop = !using_picked;

            const MENU_W: f32 = 252.0;
            const MENU_EST_H: f32 = 390.0;
            let anchor = ui.rect(id("collection-burger"));
            let (left, top) = match anchor {
                Some(r) => {
                    let x = (r.right() - MENU_W).clamp(16.0, (area.w - MENU_W - 16.0).max(16.0));
                    let below = r.bottom() + 8.0;
                    let y = if below + MENU_EST_H <= area.h - 18.0 {
                        below
                    } else {
                        (r.y - MENU_EST_H - 8.0).clamp(16.0, (area.h - MENU_EST_H - 18.0).max(16.0))
                    };
                    (x, y)
                }
                None => (((area.w - MENU_W) * 0.5).max(16.0), 180.0),
            };

            let menu_row = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, active: bool| {
                let lit = hover(ui, me);
                let ink = if active { accent } else { TEXT };
                row()
                    .id(me)
                    .h(38.0)
                    .px(12.0)
                    .gap(10.0)
                    .align_center()
                    .bg(Color::WHITE.with_alpha(0.08 * lit))
                    .child(icon(glyph, 14.0, if active { accent } else { TEXT_SECONDARY.lerp(TEXT, lit) }))
                    .child(text(label, bold(12.5, ink).lines(1)))
            };

            let close_id = id("col-menu-close");
            let close_h = hover(ui, close_id);
            let head = row()
                .justify_between()
                .gap(8.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text("Playlist settings", bold(14.5, TEXT).lines(1)))
                        .child(text_raw(title, font(11.5, TEXT_SECONDARY).lines(1)).margin(1.0, 0.0, 0.0, 0.0)),
                )
                .child(
                    row()
                        .id(close_id)
                        .size(28.0, 28.0)
                        .radius(9.0)
                        .center()
                        .bg(Color::WHITE.with_alpha(0.08 + 0.1 * close_h))
                        .child(icon("close", 12.0, Color::WHITE.with_alpha(0.85))),
                );

            let actions = col()
                .radius(12.0)
                .bg(Color::WHITE.with_alpha(0.065))
                .clip()
                .child_if(eligible_count > 0, || menu_row(ui, id("col-menu-dl"), if all_downloaded { "check" } else { "download" }, if all_downloaded { "All tracks downloaded" } else { "Download all tracks" }, all_downloaded))
                .child_if(eligible_count > 0, || div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child_if(downloaded_count > 0, || menu_row(ui, id("col-menu-rm-dl"), "close", "Remove downloads", false))
                .child_if(downloaded_count > 0, || div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child(menu_row(ui, id("col-menu-edit"), "edit", "Edit details", false))
                .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child_if(dup_count > 0, || menu_row(ui, id("col-menu-clean-dups"), "sparkles", "Clean duplicates", true))
                .child_if(dup_count > 0, || div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child(menu_row(ui, id("col-menu-queue"), "queue", "Add to queue", false))
                .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child(menu_row(ui, id("col-menu-pic"), "album", "Choose a picture…", using_picked))
                .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child(menu_row(ui, id("col-menu-bd"), "sparkles", "Use Default", using_backdrop))
                .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child(menu_row(ui, id("col-menu-pin"), "pin", if is_pinned { "Unpin" } else { "Pin to the top" }, false))
                .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
                .child(menu_row(ui, id("col-menu-del"), "close", if this.delete_armed { "Press again to delete" } else { "Delete playlist" }, this.delete_armed));

            let mut panel = col()
                .absolute(Some(top), None, None, Some(left))
                .w(MENU_W)
                .p(12.0)
                .gap(10.0)
                .radius(16.0)
                .bg(if liquid { crate::theme::liquid_modal_tint() } else { Color::hex(0x14171f) })
                .stroke(1.0, if liquid { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.08) })
                .shadow(16.0, 40.0, Color::BLACK.with_alpha(if liquid { 0.36 } else { 0.52 }))
                .opacity(menu_anim)
                .scale(0.95 + 0.05 * menu_anim)
                .child(head)
                .child(actions);
            if liquid {
                panel = panel.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
            }
            Some(
                div()
                    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .child(div().id(id("col-menu-scrim")).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                    .child(panel),
            )
        } else {
            None
        };

        (div().w_full().h_full().child(scroller).child_opt(overlay), action)
    }

    // squared-smooth Vitro Liquid Glass back button (kept for optional overlay use)
    #[allow(dead_code)]
    pub fn back_button<'a>(&self, ui: &mut Ui, back_x: f32, top: f32) -> El<'a> {
        let back_id = id("collection-back");
        let back_lit = hover(ui, back_id);
        let press = bounce(ui, back_id, 1.04, 0.94);
        let liquid = crate::theme::is_liquid_glass();
        let mut btn = row()
            .id(back_id)
            .absolute(Some(top), None, None, Some(back_x))
            .h(34.0)
            .px(12.0)
            .gap(6.0)
            .radius(10.0)
            .align_center()
            .bg(if liquid { Color::WHITE.with_alpha(0.08 + 0.10 * back_lit) } else { Color::BLACK.with_alpha(0.42 + 0.16 * back_lit) })
            .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.22 + 0.16 * back_lit } else { 0.12 + 0.10 * back_lit }))
            .scale(press)
            .child(icon("arrowLeft", 14.0, TEXT))
            .child(text("Back", bold(12.5, TEXT)));
        if liquid {
            btn = btn.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat()).clip();
        } else {
            btn = btn.glass(crate::theme::GLASS_BLUR, crate::theme::GLASS_SATURATION);
        }
        btn
    }

    // subtle top scrim so scrolled rows fade cleanly under the window chrome
    pub fn top_fade(&self, scene: &mut Scene, area: Rect, _theme: Color) {
        let fade_h = 54.0;
        scene.fill(
            Rect::new(area.x, area.y, area.w, fade_h),
            0.0,
            Fill::Linear {
                from: (0.0, area.y),
                to: (0.0, area.y + fade_h),
                start: BG.with_alpha(0.88),
                end: BG.with_alpha(0.0),
            },
        );
    }
}

fn header<'a>(artist_w: f32, editable: bool) -> El<'a> {
    let label = |words: &'static str| text(words, bold(11.5, TEXT_TERTIARY).tracking(0.06));
    row()
        .h(30.0)
        .align_center()
        .pad(0.0, ROW_PAD, 0.0, ROW_PAD)
        .gap(NAME_GAP)
        .child(row().w(INDEX_W).no_shrink().center().child(label("#")))
        .child(div().w(THUMB).no_shrink())
        .child(row().grow(1.0).min_w(0.0).child(label("TITLE")))
        .child(row().w(artist_w).no_shrink().px(10.0).child(label("ARTIST")))
        .child(row().w(TIME_W).no_shrink().px(10.0).child(label("TIME")))
        .child(div().w(MORE_W).no_shrink())
        .child_if(editable, || div().w(GRIP_W).no_shrink())
}

fn cell<'a>(words: String, width: f32) -> El<'a> {
    row()
        .w(width)
        .no_shrink()
        .px(10.0)
        .min_w(0.0)
        .child(text(words, font(13.0, TEXT_SECONDARY).lines(1)).min_w(0.0))
}

fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

fn normalized_dup_key(song: &SongItem) -> String {
    let title: String = song
        .title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let artist: String = song
        .artist_names()
        .split([',', '&'])
        .next()
        .unwrap_or("")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    format!("{title}|{artist}")
}

fn count_duplicates(songs: &[SongItem]) -> usize {
    let mut seen_ids: HashSet<&str> = HashSet::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut dups = 0usize;
    for s in songs {
        let key = normalized_dup_key(s);
        let id_new = seen_ids.insert(s.id.as_str());
        let key_new = key.len() > 2 && seen_keys.insert(key);
        if !id_new || (!key_new && !s.title.trim().is_empty()) {
            dups += 1;
        }
    }
    dups
}

fn deduplicate_songs(songs: &mut Vec<SongItem>) -> Vec<(SongItem, bool)> {
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut kept = Vec::with_capacity(songs.len());
    let mut removed = Vec::new();
    for s in songs.drain(..) {
        let key = normalized_dup_key(&s);
        let id_dup = !seen_ids.insert(s.id.clone());
        let key_dup = !s.title.trim().is_empty() && !seen_keys.insert(key);
        if id_dup || key_dup {
            removed.push((s, id_dup));
        } else {
            kept.push(s);
        }
    }
    *songs = kept;
    removed
}
