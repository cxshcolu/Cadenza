// Cadenza's Create / Edit Playlist modal — clean Studio Slate + Liquid Glass card with live Backdrop cover preview and custom photo upload.

use super::sheet::scrim;
use super::Shell;
use crate::backend::{CoverPick, PlaylistEdit};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::artwork::{self, Art, CoverChoice, CoverStyle, Shape};
use crate::pages::library::parse_cover_choice;
use crate::theme::{bold, font, BG, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, row, text, text_raw, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use cadenza_core::youtube::models::SongItem;
use std::path::PathBuf;

const WIDTH: f32 = 468.0;
const HEIGHT: f32 = 456.0;
const PREVIEW: f32 = 112.0;
const FIELD_H: f32 = 42.0;
const UNTITLED: &str = "Untitled playlist";

#[derive(Default)]
pub(crate) struct PlaylistForm {
    open: bool,
    editing: bool,
    id: String,
    songs: Vec<SongItem>,
    artwork: Option<String>,
    name: String,
    description: String,
    /// Newly picked custom picture file path
    picture: Option<PathBuf>,
    /// Existing custom picture path when editing a playlist
    existing_picture: Option<String>,
    /// True if the user chose to clear an existing custom photo back to the default Backdrop cover
    reset_to_backdrop: bool,
    /// True once the cover choice changed
    touched: bool,
}

impl PlaylistForm {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn picked(&mut self, path: PathBuf) {
        if self.open {
            self.picture = Some(path);
            self.reset_to_backdrop = false;
            self.touched = true;
        }
    }
}

// Opens Cadenza's Create Playlist modal — always defaulting to Cadenza's Backdrop theme cover
pub(super) fn open_new(shell: &mut Shell, songs: Vec<SongItem>) {
    shell.sheet.close();
    let artwork = songs.first().map(|s| s.thumbnail.clone()).filter(|t| !t.is_empty());
    shell.playlist_form = PlaylistForm {
        open: true,
        id: cadenza_core::library::new_playlist_id(),
        songs,
        artwork,
        touched: true,
        ..PlaylistForm::default()
    };
}

// Opens Cadenza's Edit Playlist modal with its current details
pub(super) fn open_edit(shell: &mut Shell, playlist_id: &str) {
    let Some(summary) = shell.library.snapshot().and_then(|s| s.playlists.iter().find(|p| p.id == playlist_id)).cloned() else {
        return;
    };
    shell.sheet.close();
    let existing_picture = match parse_cover_choice(summary.cover.as_deref()) {
        Some(CoverChoice::Picked(path)) => Some(path),
        _ => None,
    };
    shell.playlist_form = PlaylistForm {
        open: true,
        editing: true,
        id: summary.id,
        artwork: summary.covers.first().cloned(),
        name: summary.name,
        description: summary.description.unwrap_or_default(),
        existing_picture,
        ..PlaylistForm::default()
    };
}

fn submit(shell: &mut Shell) {
    let form = std::mem::take(&mut shell.playlist_form);
    let name = form.name.trim().to_string();
    if name.is_empty() {
        shell.playlist_form = form;
        return;
    }
    let description = Some(form.description.trim().to_string()).filter(|d| !d.is_empty());
    // Default is always Cadenza's Backdrop cover ("bd") unless a custom photo was selected
    let cover = if !form.touched {
        None
    } else if let Some(path) = form.picture {
        Some(CoverPick::Picture(path))
    } else if form.reset_to_backdrop || !form.editing {
        Some(CoverPick::Style(CoverStyle::Backdrop.key().to_string()))
    } else {
        None
    };
    let edit = if form.editing {
        PlaylistEdit::Edit { id: form.id, name, description, cover }
    } else {
        PlaylistEdit::Create { id: form.id, name, description, cover, songs: form.songs }
    };
    shell.backend.playlist(edit);
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, scale: f32) {
    let showing = shell.playlist_form.open;
    let open = ui.flag(id("playlist-form"), showing, if showing { 0.26 } else { 0.18 });
    if open < 0.001 {
        return;
    }
    if ui.clicked(id("pf-scrim")) || ui.clicked(id("pf-close")) || ui.clicked(id("pf-cancel")) {
        shell.playlist_form.open = false;
    }
    if ui.clicked(id("pf-pick-photo")) || ui.clicked(id("pf-cover-preview")) {
        shell.backend.pick_picture();
    }
    if ui.clicked(id("pf-use-backdrop")) {
        shell.playlist_form.picture = None;
        shell.playlist_form.existing_picture = None;
        shell.playlist_form.reset_to_backdrop = true;
        shell.playlist_form.touched = true;
    }

    let liquid = crate::theme::is_liquid_glass();
    let acc = crate::theme::accent();

    let (name_field, _, name_done) = text_field(
        ui,
        id("pf-name"),
        &mut shell.playlist_form.name,
        TextFieldOpts {
            placeholder: "Give your playlist a name",
            max_len: 60,
            height: FIELD_H,
            radius: 11.0,
            bg: Some(Color::WHITE.with_alpha(if liquid { 0.08 } else { 0.055 })),
            ..TextFieldOpts::default()
        },
    );
    let (about_field, _, about_done) = text_field(
        ui,
        id("pf-about"),
        &mut shell.playlist_form.description,
        TextFieldOpts {
            placeholder: "Optional mood, vibe, or notes",
            max_len: 200,
            height: FIELD_H,
            radius: 11.0,
            bg: Some(Color::WHITE.with_alpha(if liquid { 0.08 } else { 0.055 })),
            ..TextFieldOpts::default()
        },
    );
    let ready = !shell.playlist_form.name.trim().is_empty();
    if ready && (name_done || about_done || ui.clicked(id("pf-save"))) {
        submit(shell);
    }

    let form = &shell.playlist_form;
    let title = if form.name.trim().is_empty() {
        UNTITLED.to_string()
    } else {
        form.name.trim().to_string()
    };
    let (seed, artwork_url, editing, song_count) = (form.id.clone(), form.artwork.clone(), form.editing, form.songs.len());
    let custom_pic = form
        .picture
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .or_else(|| (!form.reset_to_backdrop).then(|| form.existing_picture.clone()).flatten());
    let has_custom_pic = custom_pic.is_some();

    scrim(ui, scene, text_system, id("pf-scrim"), open, w, h);

    // Live cover preview — always Cadenza's Backdrop cover unless the user uploaded a custom photo
    let mut covers = shell.covers(scale);
    let preview_art = match custom_pic.as_deref() {
        Some(path) => artwork::artwork(&mut covers, Art::Custom(path), Shape::Rounded(16.0), PREVIEW, PREVIEW),
        None => artwork::artwork(
            &mut covers,
            Art::Generated { style: CoverStyle::Backdrop, title: &title, seed: &seed, artwork: artwork_url.as_deref() },
            Shape::Rounded(16.0),
            PREVIEW,
            PREVIEW,
        ),
    };
    drop(covers);

    let cov_id = id("pf-cover-preview");
    let cov_h = hover(ui, cov_id);
    let cover_tile = div()
        .id(cov_id)
        .size(PREVIEW, PREVIEW)
        .radius(16.0)
        .no_shrink()
        .clip()
        .stroke(1.0, Color::WHITE.with_alpha(0.14 + 0.16 * cov_h))
        .shadow(10.0, 26.0, Color::BLACK.with_alpha(0.45))
        .child(preview_art)
        .child(
            row()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .bg(Color::BLACK.with_alpha(0.48 * cov_h))
                .opacity(cov_h)
                .child(icon("album", 22.0, Color::WHITE)),
        );

    let photo_btn_id = id("pf-pick-photo");
    let ph = hover(ui, photo_btn_id);
    let photo_btn = row()
        .id(photo_btn_id)
        .h(30.0)
        .px(11.0)
        .gap(6.0)
        .radius(8.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.08 + 0.08 * ph))
        .stroke(1.0, Color::WHITE.with_alpha(0.10 + 0.08 * ph))
        .child(icon("album", 12.5, TEXT))
        .child(text(if has_custom_pic { "Change photo" } else { "Upload photo" }, bold(11.5, TEXT)));

    let reset_btn_id = id("pf-use-backdrop");
    let rh = hover(ui, reset_btn_id);
    let reset_btn = row()
        .id(reset_btn_id)
        .h(30.0)
        .px(10.0)
        .gap(5.0)
        .radius(8.0)
        .align_center()
        .bg(acc.with_alpha(0.14 + 0.08 * rh))
        .stroke(1.0, acc.with_alpha(0.32))
        .child(icon("sparkles", 12.0, acc))
        .child(text("Use Backdrop", bold(11.5, acc)));

    let cover_meta = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(text_raw(title.clone(), bold(18.0, TEXT).tracking(-0.02).lines(1)))
        .child(text(
            if song_count == 1 {
                "1 track queued to add".to_string()
            } else if song_count > 1 {
                format!("{song_count} tracks queued to add")
            } else {
                "Adapts automatically to your playlist artwork".to_string()
            },
            font(11.5, TEXT_SECONDARY).lines(1),
        ))
        .child(
            row()
                .gap(8.0)
                .margin(6.0, 0.0, 0.0, 0.0)
                .child(photo_btn)
                .child_if(has_custom_pic, || reset_btn),
        );

    let preview_card = row()
        .w_full()
        .p(14.0)
        .gap(16.0)
        .radius(16.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(if liquid { 0.065 } else { 0.04 }))
        .stroke(1.0, if liquid { crate::theme::liquid_rim().with_alpha(0.65) } else { Color::WHITE.with_alpha(0.07) })
        .child(cover_tile)
        .child(cover_meta);

    let close_id = id("pf-close");
    let close_h = hover(ui, close_id);
    let close_s = bounce(ui, close_id, 1.04, 0.94);
    let head = row()
        .w_full()
        .align_center()
        .justify_between()
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(
                    row()
                        .size(30.0, 30.0)
                        .radius(9.0)
                        .center()
                        .bg(acc.with_alpha(0.16))
                        .stroke(1.0, acc.with_alpha(0.32))
                        .child(icon("plus", 14.0, acc)),
                )
                .child(text(if editing { "Edit playlist" } else { "Create playlist" }, bold(17.5, TEXT).tracking(-0.02))),
        )
        .child(
            row()
                .id(close_id)
                .size(32.0, 32.0)
                .radius(10.0)
                .center()
                .bg(Color::WHITE.with_alpha(0.07 + 0.08 * close_h))
                .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * close_h))
                .scale(close_s)
                .child(icon("close", 12.0, Color::WHITE.with_alpha(0.75 + 0.25 * close_h))),
        );

    let field_label = |words: &'static str| {
        text(words, bold(11.0, TEXT_TERTIARY).tracking(0.06)).margin(0.0, 0.0, 6.0, 2.0)
    };

    let cancel_id = id("pf-cancel");
    let cancel_h = hover(ui, cancel_id);
    let cancel_btn = row()
        .id(cancel_id)
        .h(42.0)
        .px(20.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.06 + 0.07 * cancel_h))
        .stroke(1.0, Color::WHITE.with_alpha(0.08))
        .child(text("Cancel", bold(13.0, TEXT_SECONDARY.lerp(TEXT, cancel_h))));

    let save_id = id("pf-save");
    let save_h = if ready { hover(ui, save_id) } else { 0.0 };
    let save_press = if ready { bounce(ui, save_id, 1.02, 0.96) } else { 1.0 };
    let save_btn = row()
        .id(save_id)
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h(42.0)
        .px(20.0)
        .radius(11.0)
        .center()
        .bg(if ready { acc.lerp(Color::WHITE, 0.08 * save_h) } else { Color::WHITE.with_alpha(0.07) })
        .scale(save_press)
        .child(text(
            if editing { "Save changes" } else { "Create playlist" },
            bold(13.5, if ready { BG } else { TEXT_TERTIARY }),
        ));

    let body = col()
        .w_full()
        .h_full()
        .gap(14.0)
        .child(head)
        .child(preview_card)
        .child(col().w_full().child(field_label("PLAYLIST NAME")).child(name_field))
        .child(col().w_full().child(field_label("DESCRIPTION")).child(about_field))
        .child(div().grow(1.0).min_h(8.0))
        .child(row().w_full().gap(10.0).no_shrink().child(cancel_btn).child(save_btn));

    let mut card = col()
        .id(id("pf-panel"))
        .w_full()
        .h_full()
        .p(20.0)
        .radius(if liquid { 22.0 } else { 18.0 });
    if liquid {
        card = card
            .glass(crate::theme::liquid_blur(), crate::theme::liquid_sat())
            .bg(crate::theme::liquid_modal_tint())
            .stroke(1.25, crate::theme::liquid_rim())
            .child(
                div()
                    .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                    .h(68.0)
                    .bg_vertical(crate::theme::liquid_sheen(), Color::TRANSPARENT),
            );
    } else {
        card = card
            .bg(Color::hex(0x161922))
            .stroke(1.0, Color::WHITE.with_alpha(0.09));
    }
    let card = card
        .shadow(22.0, 56.0, Color::BLACK.with_alpha(0.62 * open))
        .clip()
        .opacity(open)
        .scale(0.96 + 0.04 * open)
        .offset(0.0, 12.0 * (1.0 - open))
        .child(body);

    let rect = Rect::new(((w - WIDTH) * 0.5).max(16.0), ((h - HEIGHT) * 0.5).max(16.0), WIDTH, HEIGHT);
    ui.render(scene, text_system, card, rect);
}
