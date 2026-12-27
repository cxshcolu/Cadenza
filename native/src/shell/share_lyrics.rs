use super::settings_prefs::{high_bloom_enabled, pref_bool, romanize_enabled, set_pref};
use super::{LyricsState, Shell};
use crate::audio::disk_cache;
use crate::gfx::{Backdrop, Color, Rect, Scene, TextSystem};
use crate::share_export::{self, ExportBg, ExportJob, ExportLine, ExportStyle, ExportWord};
use crate::system;
use crate::theme::{
    accent, bold, font, is_liquid_glass, liquid_blur, liquid_modal_tint, liquid_rim, liquid_sat, liquid_sheen,
    BG, MODAL_RADIUS, PANEL, TEXT, TEXT_SECONDARY,
};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, Curve, El, Id, Ui};
use crate::widgets::{bounce, hover, slider};
use cadenza_core::lyrics::models::LyricLine;
use cadenza_core::youtube::models::SongItem;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) const MAX_SHARE_LINES: usize = 6;

#[derive(Clone, Debug)]
enum ExportOutcome {
    Running,
    Copied,
    Saved(PathBuf),
    Failed(String),
}

pub(crate) struct ShareLyricsUi {
    pub open: bool,
    opened_at: f32,
    needs_scroll: bool,
    song: Option<SongItem>,
    lines: Vec<LyricLine>,
    synced: bool,
    anchor_idx: usize,
    start_idx: usize,
    end_idx: usize,

    is_video: bool,
    style: ExportStyle,
    bg: ExportBg,
    brightness: f32,
    solid_rgb: [u8; 3],
    custom_bg_path: Option<PathBuf>,
    show_sub: bool,
    hd_1080: bool,

    preview_playing: bool,
    preview_started_at: f32,
    saved_main_pos: Option<f64>,
    saved_main_playing: bool,

    export_progress: Arc<AtomicU32>,
    export_result: Arc<Mutex<Option<ExportOutcome>>>,
    exporting: bool,
    last_saved: Option<PathBuf>,
}

impl Default for ShareLyricsUi {
    fn default() -> Self {
        Self {
            open: false,
            opened_at: 0.0,
            needs_scroll: false,
            song: None,
            lines: Vec::new(),
            synced: false,
            anchor_idx: 0,
            start_idx: 0,
            end_idx: 0,
            is_video: false,
            style: ExportStyle::LiquidCard,
            bg: ExportBg::Flowing,
            brightness: 0.72,
            solid_rgb: [21, 25, 38],
            custom_bg_path: None,
            show_sub: true,
            hd_1080: true,
            preview_playing: false,
            preview_started_at: 0.0,
            saved_main_pos: None,
            saved_main_playing: false,
            export_progress: Arc::new(AtomicU32::new(0)),
            export_result: Arc::new(Mutex::new(None)),
            exporting: false,
            last_saved: None,
        }
    }
}

impl ShareLyricsUi {
    pub(crate) fn open_from_shell(shell: &mut Shell, initial_idx: usize) {
        let Some(song) = shell.current.clone() else {
            shell.toast("Play a song first to share its lyrics.".into());
            return;
        };
        let (lines, synced) = match &shell.lyrics {
            LyricsState::Found(found) => {
                let vis: Vec<LyricLine> = found
                    .lines
                    .iter()
                    .filter(|l| !l.text.trim().is_empty())
                    .cloned()
                    .collect();
                (vis, found.is_synced)
            }
            _ => {
                shell.toast("No lyrics available for this song yet.".into());
                return;
            }
        };
        if lines.is_empty() {
            shell.toast("No lyrics available for this song yet.".into());
            return;
        }

        // Dismiss the "(New)" pill in the 3-dot menu persistently once the user opens Share Lyrics!
        if !pref_bool(&shell.settings, &["ui", "shareLyricsSeen"], false) {
            set_pref(&mut shell.settings, &["ui", "shareLyricsSeen"], json!(true));
            shell.backend.update_settings(shell.settings.clone());
        }

        let clamped = initial_idx.min(lines.len() - 1);
        let ui = &mut shell.share_lyrics;
        ui.open = true;
        ui.opened_at = -1.0;
        ui.needs_scroll = true;
        ui.song = Some(song);
        ui.lines = lines;
        ui.synced = synced;
        ui.anchor_idx = clamped;
        ui.start_idx = clamped;
        ui.end_idx = clamped;
        ui.is_video = false;
        ui.show_sub = romanize_enabled(&shell.settings);
        ui.preview_playing = false;
        ui.exporting = false;
        ui.last_saved = None;
        if let Ok(mut guard) = ui.export_result.lock() {
            *guard = None;
        }
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.preview_playing = false;
    }

    fn stop_preview_audio(shell: &mut Shell) {
        if !shell.share_lyrics.preview_playing {
            return;
        }
        shell.share_lyrics.preview_playing = false;
        if let Some(pos) = shell.share_lyrics.saved_main_pos.take() {
            shell.seek(pos);
            if shell.share_lyrics.saved_main_playing {
                shell.resume_or_retry();
            } else {
                shell.pause_playback();
            }
        }
    }

    fn toggle_preview_audio(shell: &mut Shell, time: f32) {
        if shell.share_lyrics.preview_playing {
            Self::stop_preview_audio(shell);
            return;
        }
        let (start_ms, _) = shell.share_lyrics.time_range_ms();
        let offset_ms = shell
            .share_lyrics
            .song
            .as_ref()
            .and_then(|s| shell.lyrics_offsets.get(&s.id).copied())
            .unwrap_or(0) as i64;
        let audio_start_sec = ((start_ms as i64 - offset_ms).max(0) as f64) / 1000.0;
        shell.share_lyrics.saved_main_pos = Some(shell.position());
        shell.share_lyrics.saved_main_playing = shell.playing();
        shell.share_lyrics.preview_playing = true;
        shell.share_lyrics.preview_started_at = time;
        shell.seek(audio_start_sec);
        shell.resume_or_retry();
    }

    fn selected_slice(&self) -> &[LyricLine] {
        if self.lines.is_empty() {
            return &[];
        }
        let s = self.start_idx.min(self.lines.len() - 1);
        let e = self.end_idx.clamp(s, self.lines.len() - 1);
        &self.lines[s..=e]
    }

    fn selected_count(&self) -> usize {
        self.selected_slice().len().clamp(1, MAX_SHARE_LINES)
    }

    fn time_range_ms(&self) -> (u64, u64) {
        let slice = self.selected_slice();
        if slice.is_empty() {
            return (0, 6000);
        }
        let start = ((slice.first().unwrap().time * 1000.0) as i64 - 250).max(0) as u64;
        let last = slice.last().unwrap();
        let end = if let Some(e) = last.end {
            if e > last.time {
                (e * 1000.0) as u64 + 550
            } else {
                (last.time * 1000.0) as u64 + 3200
            }
        } else if self.end_idx + 1 < self.lines.len() {
            (self.lines[self.end_idx + 1].time * 1000.0) as u64 + 250
        } else {
            (last.time * 1000.0) as u64 + 3200
        };
        let end = if end <= start + 1800 { start + 3500 } else { end };
        (start, end)
    }

    fn toggle_line(&mut self, idx: usize) {
        if idx >= self.lines.len() {
            return;
        }
        if idx == self.start_idx && idx == self.end_idx {
            return;
        }
        if idx < self.start_idx {
            let new_count = self.end_idx - idx + 1;
            if new_count > MAX_SHARE_LINES {
                // Too far away: start a fresh single-line selection at idx instead of auto-selecting 6 lines
                self.start_idx = idx;
                self.end_idx = idx;
            } else {
                self.start_idx = idx;
            }
        } else if idx > self.end_idx {
            let new_count = idx - self.start_idx + 1;
            if new_count > MAX_SHARE_LINES {
                // Too far away: start a fresh single-line selection at idx instead of auto-selecting 6 lines
                self.start_idx = idx;
                self.end_idx = idx;
            } else {
                self.end_idx = idx;
            }
        } else if idx == self.start_idx {
            self.start_idx = (self.start_idx + 1).min(self.end_idx);
        } else if idx == self.end_idx {
            self.end_idx = self.end_idx.saturating_sub(1).max(self.start_idx);
        } else {
            self.end_idx = idx;
        }
    }

    fn build_job(&self, shell: &Shell, for_video: bool) -> Option<ExportJob> {
        let song = self.song.as_ref()?;
        let slice = self.selected_slice();
        if slice.is_empty() {
            return None;
        }
        let (start_ms, end_ms) = self.time_range_ms();
        let offset_ms = shell.lyrics_offsets.get(&song.id).copied().unwrap_or(0) as i64;
        let audio_start_ms = (start_ms as i64 - offset_ms).max(0) as u64;

        let mut export_lines = Vec::with_capacity(slice.len());
        for (i, l) in slice.iter().enumerate() {
            let ls = (l.time * 1000.0).max(0.0) as u64;
            let le = l
                .end
                .filter(|&e| e > l.time)
                .map(|e| (e * 1000.0) as u64)
                .unwrap_or_else(|| {
                    slice
                        .get(i + 1)
                        .map(|n| (n.time * 1000.0) as u64)
                        .unwrap_or(end_ms)
                });
            let sub = if self.show_sub {
                l.sub_line
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(l.text.trim()))
                    .map(String::from)
            } else {
                None
            };
            let words = l
                .words
                .iter()
                .map(|w| ExportWord {
                    text: w.text.clone(),
                    start_ms: (w.start * 1000.0).max(0.0) as u64,
                    end_ms: (w.end * 1000.0).max(0.0) as u64,
                })
                .collect();
            export_lines.push(ExportLine {
                text: l.text.clone(),
                sub,
                start_ms: ls,
                end_ms: le,
                words,
            });
        }

        let acc = accent();
        let accent_rgb = [
            (acc.r * 255.0).round() as u8,
            (acc.g * 255.0).round() as u8,
            (acc.b * 255.0).round() as u8,
        ];
        let audio_path = {
            let direct = PathBuf::from(&song.id);
            if direct.exists() {
                Some(direct)
            } else {
                disk_cache::existing_audio_path(&song.id)
            }
        };

        let (width, height) = if for_video {
            if self.hd_1080 { (1080, 1920) } else { (720, 1280) }
        } else {
            (1080, 1920)
        };

        Some(ExportJob {
            width,
            height,
            title: song.title.clone(),
            artist: song.artist_names(),
            style: self.style,
            bg: self.bg,
            brightness: self.brightness,
            liquid_glass: is_liquid_glass(),
            accent_rgb,
            solid_rgb: self.solid_rgb,
            cover_url: song.thumbnail.clone(),
            custom_bg_path: self.custom_bg_path.clone(),
            audio_path,
            lines: export_lines,
            start_ms,
            end_ms,
            audio_start_ms,
            is_video: for_video,
        })
    }

    fn start_copy_image(shell: &mut Shell) {
        if shell.share_lyrics.exporting {
            return;
        }
        let Some(job) = shell.share_lyrics.build_job(shell, false) else {
            return;
        };
        shell.share_lyrics.exporting = true;
        shell.share_lyrics.export_progress.store(25, Ordering::Relaxed);
        let prog = shell.share_lyrics.export_progress.clone();
        let res_slot = shell.share_lyrics.export_result.clone();
        if let Ok(mut g) = res_slot.lock() {
            *g = Some(ExportOutcome::Running);
        }
        std::thread::spawn(move || {
            let img = share_export::render_static_png(&job);
            prog.store(80, Ordering::Relaxed);
            let ok = system::copy_image(img.width() as usize, img.height() as usize, img.into_raw());
            prog.store(100, Ordering::Relaxed);
            if let Ok(mut g) = res_slot.lock() {
                *g = Some(if ok {
                    ExportOutcome::Copied
                } else {
                    ExportOutcome::Failed("Could not write image to clipboard".into())
                });
            }
        });
    }

    fn start_save_file(shell: &mut Shell) {
        if shell.share_lyrics.exporting {
            return;
        }
        let is_video = shell.share_lyrics.is_video;
        let title = shell
            .share_lyrics
            .song
            .as_ref()
            .map(|s| s.title.clone())
            .unwrap_or_else(|| "Lyrics".into());
        let clean: String = title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let (default_name, kind, ext) = if is_video {
            (format!("Cadenza_{clean}.mp4"), "MP4 Video", ["mp4"])
        } else {
            (format!("Cadenza_{clean}.png"), "PNG Image", ["png"])
        };
        let Some(out_path) = system::save_file_now("Export Cadenza Lyrics", &default_name, kind, &ext) else {
            return;
        };
        let Some(job) = shell.share_lyrics.build_job(shell, is_video) else {
            return;
        };
        shell.share_lyrics.exporting = true;
        shell.share_lyrics.export_progress.store(4, Ordering::Relaxed);
        let prog = shell.share_lyrics.export_progress.clone();
        let res_slot = shell.share_lyrics.export_result.clone();
        if let Ok(mut g) = res_slot.lock() {
            *g = Some(ExportOutcome::Running);
        }
        std::thread::spawn(move || {
            let outcome = if is_video {
                match share_export::export_karaoke_mp4(&job, &out_path, prog.clone()) {
                    Ok(()) => ExportOutcome::Saved(out_path),
                    Err(e) => ExportOutcome::Failed(e),
                }
            } else {
                prog.store(35, Ordering::Relaxed);
                let img = share_export::render_static_png(&job);
                prog.store(85, Ordering::Relaxed);
                match img.save(&out_path) {
                    Ok(()) => {
                        prog.store(100, Ordering::Relaxed);
                        ExportOutcome::Saved(out_path)
                    }
                    Err(e) => ExportOutcome::Failed(format!("Save failed: {e}")),
                }
            };
            if let Ok(mut g) = res_slot.lock() {
                *g = Some(outcome);
            }
        });
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    // Poll background export completion
    let finished = {
        let mut taken = None;
        if let Ok(mut guard) = shell.share_lyrics.export_result.lock() {
            if !matches!(*guard, None | Some(ExportOutcome::Running)) {
                taken = guard.take();
            }
        }
        taken
    };
    if let Some(outcome) = finished {
        shell.share_lyrics.exporting = false;
        match outcome {
            ExportOutcome::Copied => {
                shell.toast("Copied lyric card to clipboard.".into());
            }
            ExportOutcome::Saved(p) => {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
                shell.share_lyrics.last_saved = Some(p);
                shell.toast(format!("Saved {name}"));
            }
            ExportOutcome::Failed(msg) => {
                shell.toast(msg);
            }
            ExportOutcome::Running => {}
        }
    }

    if shell.share_lyrics.open && shell.share_lyrics.opened_at < 0.0 {
        shell.share_lyrics.opened_at = time;
    }

    let open_raw = ui.flag(id("share-lyrics-modal"), shell.share_lyrics.open, 0.36);
    if open_raw <= 0.002 {
        return;
    }
    let open = Curve::FastOutSlowIn.at(open_raw);

    // Directional lyric morph-in progress (0..1 over 0.52s after opening)
    let morph_raw = if shell.share_lyrics.open && shell.share_lyrics.opened_at >= 0.0 {
        ((time - shell.share_lyrics.opened_at) / 0.52).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let morph_t = Curve::FastOutSlowIn.at(morph_raw);
    if morph_raw < 0.999 || shell.share_lyrics.exporting || shell.share_lyrics.preview_playing || shell.share_lyrics.bg == ExportBg::Flowing {
        ui.keep_moving();
    }

    // Auto-scroll lyric picker straight to the anchor line on open
    if shell.share_lyrics.needs_scroll && shell.share_lyrics.open {
        shell.share_lyrics.needs_scroll = false;
        let approx_y = (shell.share_lyrics.anchor_idx.saturating_sub(2) as f32) * 52.0;
        ui.scroll_to(id("share-lines-scroll"), approx_y);
    }

    // Loop live audio preview cleanly within [start_ms..end_ms] while Preview Card is active
    if shell.share_lyrics.open && shell.share_lyrics.preview_playing {
        let (start_ms, end_ms) = shell.share_lyrics.time_range_ms();
        let offset_ms = shell
            .share_lyrics
            .song
            .as_ref()
            .and_then(|s| shell.lyrics_offsets.get(&s.id).copied())
            .unwrap_or(0) as i64;
        let cur_lyric_ms = ((shell.position() * 1000.0) as i64 + offset_ms).max(0) as u64;
        if cur_lyric_ms >= end_ms {
            let audio_start_sec = ((start_ms as i64 - offset_ms).max(0) as f64) / 1000.0;
            shell.seek(audio_start_sec);
        }
    }

    // Handle clicks
    if shell.share_lyrics.open {
        if ui.clicked(id("share-lyrics-scrim")) || ui.clicked(id("share-lyrics-close")) {
            ShareLyricsUi::stop_preview_audio(shell);
            shell.share_lyrics.close();
            return;
        }
        if ui.clicked(id("share-reset-lines")) {
            let a = shell.share_lyrics.anchor_idx;
            shell.share_lyrics.start_idx = a;
            shell.share_lyrics.end_idx = a;
        }
        if ui.clicked(id("share-fmt-static")) {
            ShareLyricsUi::stop_preview_audio(shell);
            shell.share_lyrics.is_video = false;
        }
        if ui.clicked(id("share-fmt-video")) {
            if shell.share_lyrics.synced {
                shell.share_lyrics.is_video = true;
            } else {
                shell.toast("This track only has plain lyrics — Static PNG is available.".into());
            }
        }
        if ui.clicked(id("share-style-card")) {
            shell.share_lyrics.style = ExportStyle::LiquidCard;
        }
        if ui.clicked(id("share-style-cinematic")) {
            shell.share_lyrics.style = ExportStyle::Cinematic;
        }
        if ui.clicked(id("share-style-studio")) {
            shell.share_lyrics.style = ExportStyle::Studio;
            shell.share_lyrics.bg = ExportBg::Studio;
        }
        if ui.clicked(id("share-bg-flowing")) {
            shell.share_lyrics.bg = ExportBg::Flowing;
        }
        if ui.clicked(id("share-bg-cover")) {
            shell.share_lyrics.bg = ExportBg::Cover;
        }
        if ui.clicked(id("share-bg-studio")) {
            shell.share_lyrics.bg = ExportBg::Studio;
        }
        if ui.clicked(id("share-bg-solid")) {
            shell.share_lyrics.bg = ExportBg::Solid;
        }
        if ui.clicked(id("share-bg-photo")) {
            if let Some(p) = system::pick_file_now("Choose Background Photo", "Images", &["png", "jpg", "jpeg", "webp"]) {
                shell.share_lyrics.custom_bg_path = Some(p);
                shell.share_lyrics.bg = ExportBg::CustomPhoto;
            }
        }
        if ui.clicked(id("share-q-1080")) {
            shell.share_lyrics.hd_1080 = true;
        }
        if ui.clicked(id("share-q-720")) {
            shell.share_lyrics.hd_1080 = false;
        }
        if ui.clicked(id("share-sub-toggle")) {
            shell.share_lyrics.show_sub = !shell.share_lyrics.show_sub;
        }
        if ui.clicked(id("share-preview-play")) && shell.share_lyrics.is_video {
            ShareLyricsUi::toggle_preview_audio(shell, time);
        }
        if ui.clicked(id("share-copy-btn")) {
            ShareLyricsUi::start_copy_image(shell);
        }
        if ui.clicked(id("share-save-btn")) {
            ShareLyricsUi::start_save_file(shell);
        }
        if ui.clicked(id("share-reveal-btn")) {
            if let Some(p) = shell.share_lyrics.last_saved.clone() {
                system::reveal_in_explorer(&p);
            }
        }
        let acc = accent();
        let swatches: [[u8; 3]; 7] = [
            [(acc.r * 255.0) as u8, (acc.g * 255.0) as u8, (acc.b * 255.0) as u8],
            [21, 25, 38],
            [30, 58, 95],
            [58, 31, 71],
            [20, 61, 51],
            [74, 37, 27],
            [11, 13, 18],
        ];
        for (idx, rgb) in swatches.iter().enumerate() {
            if ui.clicked(id_at("share-swatch", idx)) {
                shell.share_lyrics.solid_rgb = *rgb;
            }
        }
        let line_count = shell.share_lyrics.lines.len();
        for i in 0..line_count {
            if ui.clicked(id_at("share-line", i)) {
                shell.share_lyrics.toggle_line(i);
                break;
            }
        }
    }

    let liquid = is_liquid_glass();
    let acc = accent();
    let full = Rect::new(0.0, 0.0, w, h);
    scene.backdrop(Backdrop::blur(full, if liquid { 12.0 } else { 9.0 }).opacity(open));
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.62 * open));
    ui.render(scene, text_system, div().id(id("share-lyrics-scrim")), full);

    let mw = (w - 56.0).clamp(760.0, 1060.0);
    let mh = (h - 56.0).clamp(540.0, 660.0);
    let rect = Rect::new((w - mw) * 0.5, (h - mh) * 0.5 + 22.0 * (1.0 - open), mw, mh);

    if liquid {
        scene.backdrop(Backdrop::blur(rect, liquid_blur()).saturation(liquid_sat()).radius(MODAL_RADIUS).opacity(open));
    }
    scene.soft(rect.translate(0.0, 18.0), MODAL_RADIUS, 48.0, Color::BLACK.with_alpha(0.58 * open));

    let modal_bg = if liquid { liquid_modal_tint() } else { PANEL };
    let border_col = if liquid { liquid_rim() } else { Color::WHITE.with_alpha(0.10) };

    let song_title = shell
        .share_lyrics
        .song
        .as_ref()
        .map(|s| format!("{} · {}", s.title, s.artist_names()))
        .unwrap_or_default();
    let selected_count = shell.share_lyrics.selected_count();

    let header = row()
        .no_shrink()
        .justify_between()
        .align_center()
        .pad(16.0, 20.0, 14.0, 22.0)
        .child(
            col()
                .gap(2.0)
                .child(text("Share Lyrics Studio", bold(18.5, TEXT)))
                .child(text(song_title, font(12.0, TEXT_SECONDARY).lines(1))),
        )
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(
                    div()
                        .pad(5.0, 11.0, 5.0, 11.0)
                        .radius(10.0)
                        .bg(acc.with_alpha(0.16))
                        .stroke(1.0, acc.with_alpha(0.45))
                        .child(text(format!("{selected_count} / {MAX_SHARE_LINES} lines"), bold(12.0, acc))),
                )
                .child(close_btn(ui)),
        );

    // 3-Column Desktop Layout: [Left: Clipped Lyric Picker] | [Center: Live 9:16 Preview] | [Right: Inspector & Sticky Export]
    let col_left = build_lyrics_column(shell, ui, liquid, acc, morph_t);
    let col_center = build_preview_column(shell, ui, scene.scale(), time, morph_t);
    let col_right = build_inspector_column(shell, ui, scene.scale(), liquid, acc);

    let body = row()
        .grow(1.0)
        .min_h(0.0)
        .gap(18.0)
        .pad(14.0, 20.0, 18.0, 20.0)
        .child(col_left)
        .child(div().w(1.0).h_full().no_shrink().bg(Color::WHITE.with_alpha(0.06)))
        .child(col_center)
        .child(div().w(1.0).h_full().no_shrink().bg(Color::WHITE.with_alpha(0.06)))
        .child(col_right);

    let modal_scale = 0.94 + 0.06 * open;
    let mut modal = col()
        .id(id("share-lyrics-modal-box"))
        .w_full()
        .h_full()
        .radius(MODAL_RADIUS)
        .bg(modal_bg)
        .stroke(1.2, border_col)
        .scale(modal_scale)
        .opacity(open)
        .clip()
        .child(header)
        .child(div().h(1.0).w_full().no_shrink().bg(Color::WHITE.with_alpha(0.07)))
        .child(body);

    if liquid {
        modal = modal.child(div().absolute(Some(0.0), Some(0.0), None, Some(0.0)).h(1.0).bg(liquid_sheen()));
    }

    if shell.share_lyrics.exporting {
        let pct = shell.share_lyrics.export_progress.load(Ordering::Relaxed).min(100);
        let label = if shell.share_lyrics.is_video {
            format!("Exporting Karaoke MP4… {pct}%")
        } else {
            format!("Creating Lyric Card… {pct}%")
        };
        let bar_w = 248.0;
        let fill_w = (bar_w * (pct as f32 / 100.0)).max(10.0);
        let overlay = col()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .bg(Color::BLACK.with_alpha(0.74))
            .child(
                col()
                    .w(310.0)
                    .p(24.0)
                    .radius(20.0)
                    .bg(Color::hex(0x111520).with_alpha(0.96))
                    .stroke(1.2, acc.with_alpha(0.45))
                    .align_center()
                    .gap(12.0)
                    .child(text(label, bold(15.0, TEXT)))
                    .child(
                        div()
                            .w(bar_w)
                            .h(6.0)
                            .radius(3.0)
                            .bg(Color::WHITE.with_alpha(0.12))
                            .child(div().w(fill_w).h(6.0).radius(3.0).bg(acc)),
                    ),
            );
        modal = modal.child(overlay);
    }

    ui.render(scene, text_system, modal, rect);
}

fn close_btn<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("share-lyrics-close");
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.92);
    row()
        .id(me)
        .size(32.0, 32.0)
        .radius(10.0)
        .center()
        .scale(s)
        .bg(Color::WHITE.with_alpha(0.07 + 0.08 * h))
        .child(icon("close", 14.0, Color::WHITE.with_alpha(0.75 + 0.25 * h)))
}

// Column 1: Properly clipped scrollable lyric picker with directional morph-in animation!
fn build_lyrics_column<'a>(shell: &mut Shell, ui: &mut Ui, liquid: bool, acc: Color, morph_t: f32) -> El<'a> {
    let start = shell.share_lyrics.start_idx;
    let end = shell.share_lyrics.end_idx;
    let anchor = shell.share_lyrics.anchor_idx as i32;
    let count = shell.share_lyrics.selected_count();
    let prog = count as f32 / MAX_SHARE_LINES as f32;

    let reset_me = id("share-reset-lines");
    let reset_h = hover(ui, reset_me);
    let col_header = col()
        .no_shrink()
        .gap(7.0)
        .child(
            row()
                .justify_between()
                .align_center()
                .child(text("Select Lines", bold(13.5, TEXT)))
                .child(
                    div()
                        .id(reset_me)
                        .pad(3.0, 8.0, 3.0, 8.0)
                        .radius(7.0)
                        .bg(Color::WHITE.with_alpha(0.05 + 0.07 * reset_h))
                        .child(text("Reset", font(11.0, TEXT_SECONDARY))),
                ),
        )
        .child(
            div()
                .w_full()
                .h(4.0)
                .radius(2.0)
                .bg(Color::WHITE.with_alpha(0.10))
                .child(div().w_pct(prog).h(4.0).radius(2.0).bg(acc)),
        );

    let mut list = col().w_full().gap(6.0).pad(2.0, 8.0, 12.0, 0.0);
    for (i, l) in shell.share_lyrics.lines.iter().enumerate() {
        let me = id_at("share-line", i);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.98);
        let selected = i >= start && i <= end;
        let sel_anim = ui.flag(id_at("share-line-sel", i), selected, 0.20);

        // Directional morph-in: anchor line morphs in place, lines above slide up from anchor, lines below slide down!
        let delta = i as i32 - anchor;
        let dist = (delta.abs().clamp(1, 5) as f32) / 5.0;
        let dy = if delta == 0 {
            0.0
        } else if delta < 0 {
            28.0 * dist * (1.0 - morph_t)
        } else {
            -28.0 * dist * (1.0 - morph_t)
        };
        let item_alpha = if delta == 0 {
            (0.65 + 0.35 * morph_t).clamp(0.0, 1.0)
        } else {
            ((morph_t - 0.12 * dist) / (1.0 - 0.12 * dist)).clamp(0.0, 1.0)
        };
        let item_scale = if delta == 0 { 0.94 + 0.06 * morph_t } else { 0.97 + 0.03 * morph_t };

        let base_a = if liquid { 0.22 } else { 0.28 };
        let bg = Color::WHITE
            .with_alpha(0.04 + 0.05 * h)
            .lerp(acc.with_alpha(base_a), sel_anim);
        let border = Color::WHITE
            .with_alpha(0.07)
            .lerp(acc.with_alpha(0.88), sel_anim);
        let txt_col = Color::WHITE.with_alpha(0.66 + 0.34 * sel_anim);

        list = list.child(
            div()
                .id(me)
                .w_full()
                .pad(10.0, 12.0, 10.0, 12.0)
                .radius(12.0)
                .bg(bg)
                .stroke(1.0 + 0.4 * sel_anim, border)
                .scale(press * item_scale)
                .offset(0.0, dy)
                .opacity(item_alpha)
                .child(text(
                    l.text.clone(),
                    if selected {
                        bold(12.8, txt_col).line_height(1.26)
                    } else {
                        font(12.8, txt_col).line_height(1.26)
                    },
                )),
        );
    }

    col()
        .w(290.0)
        .no_shrink()
        .h_full()
        .min_h(0.0)
        .gap(10.0)
        .child(col_header)
        .child(
            div()
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .clip()
                .scroll_y(id("share-lines-scroll"))
                .child(list),
        )
}

// Column 2: Live Animated 9:16 Preview Stage with real GPU blur & authentic Cadenza mark
fn build_preview_column<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, time: f32, morph_t: f32) -> El<'a> {
    let acc = accent();
    let liquid = is_liquid_glass();
    let song = shell.share_lyrics.song.clone();
    let title = song.as_ref().map(|s| s.title.clone()).unwrap_or_default();
    let artist = song.as_ref().map(|s| s.artist_names()).unwrap_or_default();
    let thumb_url = song.as_ref().map(|s| s.thumbnail.clone()).unwrap_or_default();
    let cover_img = shell.covers(scale).get(&thumb_url, 280.0, 496.0);
    let small_cover = shell.covers(scale).get(&thumb_url, 34.0, 34.0);

    let (start_ms, end_ms) = shell.share_lyrics.time_range_ms();
    let offset_ms = song
        .as_ref()
        .and_then(|s| shell.lyrics_offsets.get(&s.id).copied())
        .unwrap_or(0) as i64;
    let active_ms = if shell.share_lyrics.is_video && shell.share_lyrics.preview_playing {
        (((shell.position() * 1000.0) as i64 + offset_ms).max(0) as u64).clamp(start_ms, end_ms)
    } else {
        (start_ms + end_ms) / 2
    };

    let dim_alpha = (1.0 - shell.share_lyrics.brightness * 0.85).clamp(0.10, 0.82);
    let solid = shell.share_lyrics.solid_rgb;
    let solid_col = Color::rgba(solid[0] as f32 / 255.0, solid[1] as f32 / 255.0, solid[2] as f32 / 255.0, 1.0);
    let flow_dx = (time * 0.75).sin() * 16.0;
    let flow_dy = (time * 0.60).cos() * 16.0;

    let bg_layer: El<'a> = match shell.share_lyrics.bg {
        ExportBg::Solid => div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(solid_col),
        ExportBg::Studio => div()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .bg(Color::hex(0x090b10))
            .child(
                div()
                    .absolute(Some(50.0 + flow_dy), Some(-40.0 + flow_dx), None, Some(-40.0 - flow_dx))
                    .h(260.0)
                    .radius(130.0)
                    .bg(acc.with_alpha(0.28)),
            ),
        ExportBg::Flowing => match cover_img {
            Some(c) => div()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .child(
                    image(c)
                        .absolute(Some(-36.0 + flow_dy), Some(-36.0 - flow_dx), Some(-36.0 - flow_dy), Some(-36.0 + flow_dx))
                        .scale(1.32),
                )
                .child(
                    div()
                        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .glass(28.0, 1.85),
                ),
            None => div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::hex(0x151926)),
        },
        ExportBg::Cover | ExportBg::CustomPhoto => match cover_img {
            Some(c) => image(c)
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .w_full()
                .h_full(),
            None => div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::hex(0x151926)),
        },
    };

    let slice = shell.share_lyrics.selected_slice().to_vec();
    let count = slice.len().clamp(1, MAX_SHARE_LINES);
    let fs = match count {
        0..=2 => 18.5,
        3 => 16.5,
        4 => 14.8,
        _ => 13.0,
    };
    let line_gap = match count {
        0..=3 => 13.5,
        4 => 11.0,
        _ => 9.0,
    };
    let is_video = shell.share_lyrics.is_video;
    let show_sub = shell.share_lyrics.show_sub;

    let is_liquid_card = shell.share_lyrics.style == ExportStyle::LiquidCard;
    let mut lyrics_col = if is_liquid_card {
        col().gap(line_gap).py(6.0)
    } else {
        col().grow(1.0).justify_center().gap(line_gap).min_h(0.0)
    };
    let bloom_shader = shell.lyrics_bloom.clone();
    let high_bloom = high_bloom_enabled(&shell.settings);
    let now_sec = active_ms as f64 / 1000.0;
    for (i, l) in slice.iter().enumerate() {
        let ls = (l.time * 1000.0).max(0.0) as u64;
        let le = l
            .end
            .filter(|&e| e > l.time)
            .map(|e| (e * 1000.0) as u64)
            .unwrap_or_else(|| slice.get(i + 1).map(|n| (n.time * 1000.0) as u64).unwrap_or(end_ms));
        let is_active = is_video && active_ms >= ls && active_ms <= le;
        let is_past = is_video && active_ms > le;
        let main_line: El<'a> = if is_video {
            super::lyrics::share_karaoke_line(
                ui,
                id_at("share-karaoke-line", i),
                l,
                le as f64 / 1000.0,
                now_sec,
                fs,
                bloom_shader.clone(),
                high_bloom,
            )
        } else {
            let col_txt = if !is_video {
                Color::WHITE
            } else if is_past {
                Color::WHITE.with_alpha(0.84)
            } else {
                Color::WHITE.with_alpha(0.36)
            };
            text(l.text.clone(), bold(fs, col_txt).line_height(1.24))
        };
        let mut line_box = col().gap(2.0).child(main_line);
        if show_sub {
            if let Some(sub_t) = l.sub_line.as_deref().map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(l.text.trim())) {
                line_box = line_box.child(text(sub_t.to_string(), font((fs * 0.65).clamp(8.5, 11.0), Color::WHITE.with_alpha(if !is_video || is_active { 0.76 } else { 0.35 }))));
            }
        }
        lyrics_col = lyrics_col.child(line_box);
    }

    let art_el = match small_cover {
        Some(c) => image(c).size(34.0, 34.0).radius(8.0),
        None => div().size(34.0, 34.0).radius(8.0).bg(acc.with_alpha(0.25)),
    };
    let card_header = row()
        .gap(9.0)
        .align_center()
        .child(art_el)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(title, bold(12.0, Color::WHITE).lines(1)))
                .child(text(artist, font(9.8, Color::WHITE.with_alpha(0.74)).lines(1))),
        );

    // Authentic Cadenza mark: resonance ring + 3 waveform bars
    let cadenza_mark = div()
        .size(16.0, 16.0)
        .radius(8.0)
        .stroke(1.8, acc)
        .child(
            paint(move |p, r| {
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5;
                let rad = r.w.min(r.h) * 0.44;
                let bw = (rad * 0.24).max(1.5);
                for (ox, bh) in [(-0.34f32, 0.28f32), (0.0, 0.54), (0.34, 0.20)] {
                    p.scene.fill(
                        Rect::new(cx + ox * rad - bw * 0.5, cy - bh * rad, bw, bh * rad * 2.0),
                        bw * 0.5,
                        Color::WHITE,
                    );
                }
            })
            .w_full()
            .h_full(),
        );

    let card_footer = row()
        .gap(7.0)
        .align_center()
        .child(cadenza_mark)
        .child(text("Cadenza", bold(11.0, Color::WHITE.with_alpha(0.88))));

    let inner_card = if is_liquid_card {
        // Content-hugging compact Liquid Card centered vertically (matches export 1:1!)
        col()
            .w_full()
            .gap(12.0)
            .p(16.0)
            .radius(18.0)
            .bg(Color::hex(0x10141f).with_alpha(if liquid { 0.56 } else { 0.88 }))
            .stroke(1.0, Color::WHITE.with_alpha(if liquid { 0.22 } else { 0.10 }))
            .child(card_header)
            .child(lyrics_col)
            .child(card_footer)
    } else {
        col()
            .w_full()
            .h_full()
            .gap(12.0)
            .p(18.0)
            .child(card_header)
            .child(lyrics_col)
            .child(card_footer)
    };

    let card = div()
        .size(270.0, 480.0)
        .no_shrink()
        .radius(22.0)
        .clip()
        .stroke(1.0, Color::WHITE.with_alpha(0.14))
        .scale(0.95 + 0.05 * morph_t)
        .offset(0.0, 12.0 * (1.0 - morph_t))
        .child(bg_layer)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::hex(0x07090e).with_alpha(dim_alpha)))
        .child(if is_liquid_card {
            col().w_full().h_full().justify_center().px(14.0).py(16.0).child(inner_card)
        } else {
            div().w_full().h_full().child(inner_card)
        });

    let play_btn: Option<El<'a>> = if is_video {
        let me = id("share-preview-play");
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.0, 0.94);
        let playing = shell.share_lyrics.preview_playing;
        Some(
            row()
                .id(me)
                .gap(7.0)
                .pad(8.0, 16.0, 8.0, 16.0)
                .radius(12.0)
                .center()
                .scale(s)
                .bg(Color::WHITE.with_alpha(0.09 + 0.07 * h))
                .stroke(1.0, Color::WHITE.with_alpha(0.16))
                .child(icon(if playing { "pause" } else { "play" }, 13.0, Color::WHITE))
                .child(text(if playing { "Pause Preview" } else { "Preview Card" }, bold(12.0, Color::WHITE))),
        )
    } else {
        None
    };

    col()
        .grow(1.0)
        .h_full()
        .align_center()
        .justify_center()
        .gap(12.0)
        .child(card)
        .child_opt(play_btn)
}

// Column 3: Inspector with Visual Preview Cards & Sticky Export Footer (always reachable!)
fn build_inspector_column<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, liquid: bool, acc: Color) -> El<'a> {
    let is_video = shell.share_lyrics.is_video;
    let style = shell.share_lyrics.style;
    let bg = shell.share_lyrics.bg;
    let bright = shell.share_lyrics.brightness;
    let bright_pct = (bright * 100.0).round() as i32;
    let thumb_url = shell
        .share_lyrics
        .song
        .as_ref()
        .map(|s| s.thumbnail.clone())
        .unwrap_or_default();
    let mini_cover = shell.covers(scale).get(&thumb_url, 64.0, 64.0);
    let solid = shell.share_lyrics.solid_rgb;
    let solid_col = Color::rgba(solid[0] as f32 / 255.0, solid[1] as f32 / 255.0, solid[2] as f32 / 255.0, 1.0);

    let format_row = row()
        .gap(6.0)
        .p(4.0)
        .radius(12.0)
        .bg(Color::WHITE.with_alpha(if liquid { 0.07 } else { 0.05 }))
        .child(seg_btn(ui, id("share-fmt-static"), "Static PNG", !is_video, acc))
        .child(seg_btn(
            ui,
            id("share-fmt-video"),
            if shell.share_lyrics.synced { "Karaoke MP4" } else { "MP4 (No Sync)" },
            is_video,
            acc,
        ));

    // Visual Style Preview Cards
    let style_row = row()
        .gap(8.0)
        .child(style_preview_card(
            ui,
            id("share-style-card"),
            "Liquid Card",
            style == ExportStyle::LiquidCard,
            acc,
            mini_style_thumb(ExportStyle::LiquidCard, mini_cover, acc, liquid),
        ))
        .child(style_preview_card(
            ui,
            id("share-style-cinematic"),
            "Cinematic",
            style == ExportStyle::Cinematic,
            acc,
            mini_style_thumb(ExportStyle::Cinematic, mini_cover, acc, liquid),
        ))
        .child(style_preview_card(
            ui,
            id("share-style-studio"),
            "Studio",
            style == ExportStyle::Studio,
            acc,
            mini_style_thumb(ExportStyle::Studio, mini_cover, acc, liquid),
        ));

    let bg_row = row()
        .gap(6.0)
        .child(bg_preview_card(
            ui,
            id("share-bg-flowing"),
            if is_video { "Flowing" } else { "Blur" },
            bg == ExportBg::Flowing,
            acc,
            mini_bg_thumb(ExportBg::Flowing, mini_cover, acc, solid_col),
        ))
        .child(bg_preview_card(
            ui,
            id("share-bg-cover"),
            "Cover",
            bg == ExportBg::Cover,
            acc,
            mini_bg_thumb(ExportBg::Cover, mini_cover, acc, solid_col),
        ))
        .child(bg_preview_card(
            ui,
            id("share-bg-studio"),
            "Studio",
            bg == ExportBg::Studio,
            acc,
            mini_bg_thumb(ExportBg::Studio, mini_cover, acc, solid_col),
        ))
        .child(bg_preview_card(
            ui,
            id("share-bg-solid"),
            "Solid",
            bg == ExportBg::Solid,
            acc,
            mini_bg_thumb(ExportBg::Solid, mini_cover, acc, solid_col),
        ))
        .child(bg_preview_card(
            ui,
            id("share-bg-photo"),
            "Photo",
            bg == ExportBg::CustomPhoto,
            acc,
            mini_bg_thumb(ExportBg::CustomPhoto, mini_cover, acc, solid_col),
        ));

    let swatch_row: Option<El<'a>> = if bg == ExportBg::Solid {
        let swatches: [[u8; 3]; 7] = [
            [(acc.r * 255.0) as u8, (acc.g * 255.0) as u8, (acc.b * 255.0) as u8],
            [21, 25, 38],
            [30, 58, 95],
            [58, 31, 71],
            [20, 61, 51],
            [74, 37, 27],
            [11, 13, 18],
        ];
        let mut r = row().gap(8.0);
        for (idx, rgb) in swatches.iter().enumerate() {
            let active = shell.share_lyrics.solid_rgb == *rgb;
            let c = Color::rgba(rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0, 1.0);
            r = r.child(
                div()
                    .id(id_at("share-swatch", idx))
                    .size(25.0, 25.0)
                    .radius(12.5)
                    .bg(c)
                    .stroke(if active { 2.4 } else { 1.0 }, if active { Color::WHITE } else { Color::WHITE.with_alpha(0.25) }),
            );
        }
        Some(r)
    } else {
        None
    };

    let (bright_bar, bright_upd) = slider(ui, id("share-bright-slider"), bright, 0.25, 1.0, 0.01);
    if let Some(v) = bright_upd {
        shell.share_lyrics.brightness = v;
    }
    let bright_block = col()
        .gap(5.0)
        .child(
            row()
                .justify_between()
                .child(text("Brightness", bold(12.0, TEXT_SECONDARY)))
                .child(text(format!("{bright_pct}%"), bold(12.0, acc))),
        )
        .child(bright_bar);

    let options_row = row()
        .gap(7.0)
        .wrap()
        .align_center()
        .child(chip_btn(ui, id("share-sub-toggle"), "Sub-lines", shell.share_lyrics.show_sub, acc))
        .child_opt(if is_video {
            Some(
                row()
                    .gap(6.0)
                    .child(chip_btn(ui, id("share-q-1080"), "1080p", shell.share_lyrics.hd_1080, acc))
                    .child(chip_btn(ui, id("share-q-720"), "720p", !shell.share_lyrics.hd_1080, acc)),
            )
        } else {
            None
        });

    let copy_btn = {
        let me = id("share-copy-btn");
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.0, 0.96);
        row()
            .id(me)
            .w_full()
            .h(42.0)
            .radius(12.0)
            .center()
            .scale(s)
            .bg(Color::WHITE.with_alpha(0.09 + 0.06 * h))
            .stroke(1.0, Color::WHITE.with_alpha(0.16))
            .child(text("Copy Image to Clipboard", bold(13.0, Color::WHITE)))
    };

    let save_btn = {
        let me = id("share-save-btn");
        let s = bounce(ui, me, 1.0, 0.96);
        row()
            .id(me)
            .w_full()
            .h(44.0)
            .radius(12.0)
            .center()
            .scale(s)
            .bg(acc)
            .child(text(if is_video { "Save Video" } else { "Save PNG Card" }, bold(13.5, BG)))
    };

    let reveal_btn: Option<El<'a>> = shell.share_lyrics.last_saved.as_ref().map(|_| {
        let me = id("share-reveal-btn");
        let h = hover(ui, me);
        row()
            .id(me)
            .w_full()
            .h(36.0)
            .radius(10.0)
            .center()
            .bg(acc.with_alpha(0.14 + 0.08 * h))
            .stroke(1.0, acc.with_alpha(0.45))
            .child(text("Show Exported File in Explorer", bold(12.0, acc)))
    });

    col()
        .w(310.0)
        .no_shrink()
        .h_full()
        .min_h(0.0)
        .gap(13.0)
        .child(text("Studio Controls", bold(13.5, TEXT)))
        .child(format_row)
        .child(col().gap(6.0).child(text("Style", bold(12.0, TEXT_SECONDARY))).child(style_row))
        .child(col().gap(6.0).child(text("Background", bold(12.0, TEXT_SECONDARY))).child(bg_row).child_opt(swatch_row))
        .child(bright_block)
        .child(options_row)
        .child(div().grow(1.0))
        .child_opt(reveal_btn)
        .child(col().no_shrink().gap(8.0).child(copy_btn).child(save_btn))
}

fn seg_btn<'a>(ui: &mut Ui, me: Id, label: &'static str, active: bool, acc: Color) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.97);
    let fg = if active { BG } else { Color::WHITE.with_alpha(0.70 + 0.25 * h) };
    row()
        .id(me)
        .grow(1.0)
        .h(34.0)
        .radius(9.0)
        .center()
        .scale(s)
        .bg(if active { acc } else { Color::WHITE.with_alpha(0.05 * h) })
        .child(text(label, bold(12.0, fg)))
}

fn style_preview_card<'a>(ui: &mut Ui, me: Id, label: &'static str, active: bool, acc: Color, thumb: El<'a>) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.96);
    col()
        .id(me)
        .grow(1.0)
        .p(5.0)
        .gap(5.0)
        .radius(13.0)
        .align_center()
        .scale(s)
        .bg(if active { acc.with_alpha(0.16) } else { Color::WHITE.with_alpha(0.04 + 0.05 * h) })
        .stroke(if active { 1.6 } else { 1.0 }, if active { acc } else { Color::WHITE.with_alpha(0.10) })
        .child(div().w_full().h(46.0).radius(8.0).clip().child(thumb))
        .child(text(label, bold(10.8, if active { Color::WHITE } else { TEXT_SECONDARY }).lines(1)))
}

fn bg_preview_card<'a>(ui: &mut Ui, me: Id, label: &'static str, active: bool, acc: Color, thumb: El<'a>) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.96);
    col()
        .id(me)
        .grow(1.0)
        .p(4.0)
        .gap(4.0)
        .radius(12.0)
        .align_center()
        .scale(s)
        .bg(if active { acc.with_alpha(0.16) } else { Color::WHITE.with_alpha(0.04 + 0.05 * h) })
        .stroke(if active { 1.6 } else { 1.0 }, if active { acc } else { Color::WHITE.with_alpha(0.10) })
        .child(div().w_full().h(42.0).radius(8.0).clip().child(thumb))
        .child(text(label, bold(10.2, if active { Color::WHITE } else { TEXT_SECONDARY }).lines(1)))
}

fn mini_bars<'a>(padded: bool) -> El<'a> {
    col()
        .w_full()
        .h_full()
        .justify_center()
        .gap(3.5)
        .p(if padded { 5.0 } else { 8.0 })
        .child(div().w(28.0).h(3.0).radius(1.5).bg(Color::WHITE))
        .child(div().w(42.0).h(3.0).radius(1.5).bg(Color::WHITE.with_alpha(0.72)))
        .child(div().w(20.0).h(3.0).radius(1.5).bg(Color::WHITE.with_alpha(0.45)))
}

fn mini_style_thumb<'a>(style: ExportStyle, cover: Option<crate::gfx::ImageId>, acc: Color, liquid: bool) -> El<'a> {
    let art: El<'a> = match cover {
        Some(c) => div()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(image(c).w_full().h_full())
            .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).glass(10.0, 1.4)),
        None => div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::hex(0x1a2030)),
    };
    match style {
        ExportStyle::Studio => div()
            .w_full()
            .h_full()
            .bg(Color::hex(0x090b10))
            .child(div().absolute(Some(-8.0), Some(8.0), None, Some(8.0)).h(32.0).radius(16.0).bg(acc.with_alpha(0.38)))
            .child(mini_bars(false)),
        ExportStyle::Cinematic => div()
            .w_full()
            .h_full()
            .child(art)
            .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(0.42)))
            .child(mini_bars(false)),
        ExportStyle::LiquidCard => div()
            .w_full()
            .h_full()
            .child(art)
            .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(0.30)))
            .child(
                div().w_full().h_full().p(5.0).child(
                    div()
                        .w_full()
                        .h_full()
                        .radius(5.0)
                        .bg(Color::hex(0x10141f).with_alpha(if liquid { 0.62 } else { 0.88 }))
                        .stroke(0.8, Color::WHITE.with_alpha(0.24))
                        .child(mini_bars(true)),
                ),
            ),
    }
}

fn mini_bg_thumb<'a>(bg: ExportBg, cover: Option<crate::gfx::ImageId>, acc: Color, solid: Color) -> El<'a> {
    match bg {
        ExportBg::Solid => div().w_full().h_full().bg(solid),
        ExportBg::Studio => div()
            .w_full()
            .h_full()
            .bg(Color::hex(0x090b10))
            .child(div().absolute(Some(4.0), Some(8.0), Some(4.0), Some(8.0)).radius(18.0).bg(acc.with_alpha(0.55))),
        ExportBg::CustomPhoto => row()
            .w_full()
            .h_full()
            .center()
            .bg(Color::WHITE.with_alpha(0.08))
            .child(text("+", bold(18.0, Color::WHITE.with_alpha(0.75)))),
        ExportBg::Cover => match cover {
            Some(c) => image(c).w_full().h_full(),
            None => div().w_full().h_full().bg(Color::hex(0x1a2030)),
        },
        ExportBg::Flowing => match cover {
            Some(c) => div()
                .w_full()
                .h_full()
                .child(image(c).w_full().h_full())
                .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).glass(8.0, 1.5)),
            None => div().w_full().h_full().bg(Color::hex(0x1a2030)),
        },
    }
}

fn chip_btn<'a>(ui: &mut Ui, me: Id, label: &'static str, active: bool, acc: Color) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.96);
    row()
        .id(me)
        .pad(7.0, 12.0, 7.0, 12.0)
        .radius(10.0)
        .center()
        .scale(s)
        .bg(if active { acc.with_alpha(0.22) } else { Color::WHITE.with_alpha(0.06 + 0.05 * h) })
        .stroke(1.0, if active { acc } else { Color::WHITE.with_alpha(0.10) })
        .child(text(label, bold(11.8, if active { acc } else { Color::WHITE.with_alpha(0.78) })))
}
