// profiles, the who's listening screen when the app opens with more than one person or a passcode, the passcode pad, and the profiles page in settings

use super::settings::{action_pill, card_group, page_title, section_title};
use super::settings_prefs::{
    ensure_profile_card_meta, profile_avatar_path, profile_joined_label, profile_name, set_pref,
};
use super::Shell;
use crate::backend::{ProfileEdit, ProfileNews};
use crate::gfx::{Color, Fill, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, sub, text, Curve, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use cadenza_core::profiles::{Check, Profile, Registry, PASSCODE_LENGTH};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

// what a right passcode leads to, into the app as this profile or a restart into another one
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Then {
    Enter,
    Switch,
}

// the passcode being typed while setting one up, first the new code and then the same again
#[derive(Clone, Debug, PartialEq, Eq)]
enum Setup {
    First,
    Again(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AccountConfirm {
    SignOut,
    UnbindDiscord,
    UnbindGoogle,
}

#[derive(Default)]
pub(crate) struct ProfilesUi {
    pub registry: Registry,
    // the who's listening screen covers the app until someone's picked
    pub gate: bool,
    // the profile whose passcode is being typed, and what happens once it's right
    asking: Option<(String, Then)>,
    pin: String,
    note: Option<String>,
    checking: bool,
    shake_at: f32,
    // the settings page's state, a new profile's name, the open one's new name, a passcode being set up, and a delete waiting for its second press
    new_name: String,
    rename: Option<String>,
    setup: Option<Setup>,
    setup_pin: String,
    delete_armed: Option<String>,
    // synced or picked avatar texture (reused on the Profile ID Card and left rail button)
    avatar_path: Option<String>,
    pub(crate) avatar_tex: Option<ImageId>,
    avatar_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    picked_avatar: Option<String>,
    // cached rotated vertical marquee texture for ProfileIdCard (name, silver, tile_h, image)
    marquee_tex: Option<(String, bool, f32, ImageId)>,
    // android-matched showcase header textures (seamless dot tile & giant MOCHY column)
    dots_tex: Option<ImageId>,
    giant_tex: Option<(f32, f32, ImageId)>,
    // inline edit draft opened from the card name pencil icon
    editing_name: Option<String>,
    // confirmation warning before signing out or unbinding a login provider
    confirm_action: Option<AccountConfirm>,
    // Discord-style profile card popout anchored next to the bottom-left sidebar
    pub(crate) popout_open: bool,
}

impl ProfilesUi {
    // reads the list at start, and more than one person or a passcode on the open profile puts the gate up
    pub fn load(&mut self) {
        self.registry = cadenza_core::profiles::load();
        let active_locked = self.active().is_some_and(Profile::locked);
        self.gate = self.registry.profiles.len() > 1 || active_locked;
    }

    pub fn active(&self) -> Option<&Profile> {
        self.registry.profiles.iter().find(|p| p.id == self.registry.active)
    }

    pub(crate) fn sync_resources(
        &mut self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        settings: &cadenza_core::library::AppSettings,
        marquee_wanted: Option<(String, bool)>,
    ) {
        if let Some(rx) = &self.avatar_rx {
            if let Ok(picked) = rx.try_recv() {
                self.avatar_rx = None;
                if let Some(path) = picked {
                    let path_str = path.to_string_lossy().to_string();
                    if let Some(old) = self.avatar_tex.take() {
                        renderer.remove_image(old);
                    }
                    self.avatar_tex = load_avatar_file(gpu, renderer, &path);
                    self.avatar_path = Some(path_str.clone());
                    self.picked_avatar = Some(path_str);
                }
            }
        }

        let desired_path = profile_avatar_path(settings);
        if desired_path != self.avatar_path && self.picked_avatar.is_none() {
            if let Some(old) = self.avatar_tex.take() {
                renderer.remove_image(old);
            }
            self.avatar_tex = desired_path.as_deref().and_then(|p| load_avatar_file(gpu, renderer, Path::new(p)));
            self.avatar_path = desired_path;
        }

        if let Some((name, silver)) = marquee_wanted {
            let needs_rebuild = match &self.marquee_tex {
                Some((cur_name, cur_silver, _, _)) => cur_name != &name || *cur_silver != silver,
                None => true,
            };
            if needs_rebuild {
                if let Some((_, _, _, old)) = self.marquee_tex.take() {
                    renderer.remove_image(old);
                }
                if let Some((tile_h, tex)) = upload_marquee_tile(gpu, renderer, &name, silver) {
                    self.marquee_tex = Some((name, silver, tile_h, tex));
                }
            }
            if !silver {
                if self.dots_tex.is_none() {
                    self.dots_tex = Some(upload_dots_tile(gpu, renderer));
                }
                if self.giant_tex.is_none() {
                    self.giant_tex = Some(upload_giant_tile(gpu, renderer));
                }
            }
        }
    }

    pub(crate) fn marquee_for(&self, name: &str, silver: bool) -> Option<(ImageId, f32)> {
        self.marquee_tex
            .as_ref()
            .filter(|(n, s, _, _)| n == name && *s == silver)
            .map(|(_, _, h, id)| (*id, *h))
    }
}

pub(crate) fn load_avatar_file(gpu: &Gpu, renderer: &mut Renderer, path: &Path) -> Option<ImageId> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let cropped = image::imageops::crop_imm(&img, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let resized = image::imageops::resize(&cropped, 256, 256, image::imageops::FilterType::CatmullRom);
    let mut rgba = resized.into_raw();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
    Some(renderer.upload_image_premul(gpu, 256, 256, &rgba))
}

fn swash_alpha(img: &cosmic_text::SwashImage, gx: usize, gy: usize, gw: usize) -> u8 {
    use cosmic_text::SwashContent;
    match img.content {
        SwashContent::Mask => img.data[gy * gw + gx],
        SwashContent::SubpixelMask => {
            let base = (gy * gw + gx) * 3;
            ((img.data[base] as u16 + img.data[base + 1] as u16 + img.data[base + 2] as u16) / 3) as u8
        }
        SwashContent::Color => img.data[(gy * gw + gx) * 4 + 3],
    }
}

fn rasterize_rotated_text_rgba(phrase: &str, strip_w: f32, font_px_1x: f32, line_h_1x: f32, fg: Color, scale: f32) -> (u32, u32, f32, Vec<u8>) {
    use cosmic_text::{fontdb, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap};

    let font_px = font_px_1x * scale;
    let line_h = line_h_1x * scale;

    let mut fonts = FontSystem::new_with_fonts([fontdb::Source::Binary(Arc::new(crate::gfx::INTER_BOLD))]);
    fonts.db_mut().set_sans_serif_family("Inter");
    let mut swash = SwashCache::new();
    let mut buffer = Buffer::new(&mut fonts, Metrics::new(font_px, line_h));
    buffer.set_wrap(Wrap::None);
    let attrs = Attrs::new().family(Family::Name("Inter")).weight(Weight::BOLD);
    buffer.set_text(phrase, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts, false);

    let mut line_w = 0.0f32;
    let mut line_y = line_h * 0.7;
    let mut min_hy = i32::MAX;
    let mut max_hy = i32::MIN;
    let mut max_hx = 0i32;

    for run in buffer.layout_runs() {
        line_w = line_w.max(run.line_w);
        line_y = run.line_y;
        for glyph in run.glyphs {
            let phys = glyph.physical((0.0, 0.0), 1.0);
            let Some(img) = swash.get_image_uncached(&mut fonts, phys.cache_key) else {
                continue;
            };
            let gw = img.placement.width as usize;
            let gh = img.placement.height as usize;
            if gw == 0 || gh == 0 {
                continue;
            }
            for gy in 0..gh {
                let hy = phys.y + run.line_y.round() as i32 - img.placement.top + gy as i32;
                for gx in 0..gw {
                    if swash_alpha(&img, gx, gy, gw) > 0 {
                        min_hy = min_hy.min(hy);
                        max_hy = max_hy.max(hy);
                        max_hx = max_hx.max(phys.x + img.placement.left + gx as i32);
                    }
                }
            }
        }
    }

    let pw = (strip_w * scale).round().max(8.0) as u32;
    let ph = ((line_w.ceil() as i32).max(max_hx + 8).max(160) as u32).max(160);
    let tile_h = ph as f32 / scale;
    let mut rgba = vec![0u8; (pw * ph * 4) as usize];

    // center around actual rendered glyph bounds so rotated text sits dead-center in the strip
    let mid_y = if min_hy <= max_hy {
        (min_hy + max_hy) / 2
    } else {
        (line_y - font_px * 0.35).round() as i32
    };
    let strip_cx = (pw as i32) / 2;

    for run in buffer.layout_runs() {
        for glyph in run.glyphs {
            let phys = glyph.physical((0.0, 0.0), 1.0);
            let Some(img) = swash.get_image_uncached(&mut fonts, phys.cache_key) else {
                continue;
            };
            let gw = img.placement.width as usize;
            let gh = img.placement.height as usize;
            if gw == 0 || gh == 0 {
                continue;
            }
            for gy in 0..gh {
                let hy = phys.y + run.line_y.round() as i32 - img.placement.top + gy as i32;
                let dst_x = strip_cx - (hy - mid_y);
                if dst_x < 0 || dst_x >= pw as i32 {
                    continue;
                }
                for gx in 0..gw {
                    let hx = phys.x + img.placement.left + gx as i32;
                    let dst_y = hx;
                    if dst_y < 0 || dst_y >= ph as i32 {
                        continue;
                    }
                    let mask = swash_alpha(&img, gx, gy, gw);
                    if mask == 0 {
                        continue;
                    }
                    let cov = (mask as f32 / 255.0) * fg.a;
                    let idx = ((dst_y as u32 * pw + dst_x as u32) * 4) as usize;
                    let inv = 1.0 - cov;
                    let r = (fg.r * cov * 255.0 + rgba[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                    let g = (fg.g * cov * 255.0 + rgba[idx + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                    let b = (fg.b * cov * 255.0 + rgba[idx + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                    let a = (cov * 255.0 + rgba[idx + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                    rgba[idx] = r;
                    rgba[idx + 1] = g;
                    rgba[idx + 2] = b;
                    rgba[idx + 3] = a;
                }
            }
        }
    }

    (pw, ph, tile_h, rgba)
}

fn rasterize_rotated_marquee_rgba(name: &str, silver: bool) -> (u32, u32, f32, Vec<u8>) {
    let display = if name.trim().is_empty() { "LISTENER" } else { name.trim() };
    let phrase = format!("{}'s CARD   ·   ", display);
    let fg = if silver {
        Color::rgba(43.0 / 255.0, 43.0 / 255.0, 48.0 / 255.0, 0.78)
    } else {
        Color::hex(0x8a8a8a)
    };
    rasterize_rotated_text_rgba(&phrase, 48.0, 16.5, 22.0, fg, 2.0)
}

pub(crate) fn upload_marquee_tile(gpu: &Gpu, renderer: &mut Renderer, name: &str, silver: bool) -> Option<(f32, ImageId)> {
    let (pw, ph, tile_h, rgba) = rasterize_rotated_marquee_rgba(name, silver);
    Some((tile_h, renderer.upload_image_premul(gpu, pw, ph, &rgba)))
}

// 170px seamless tile of Android's 17dp dot grid (1.3dp anti-aliased dots in HeaderDots #262626)
fn rasterize_dots_tile_rgba() -> (u32, Vec<u8>) {
    const STEP: usize = 17;
    const CELLS: usize = 10;
    const SIZE: usize = STEP * CELLS;
    const RADIUS: f32 = 1.35;
    let c = Color::hex(0x262626);
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for cy in 0..CELLS {
        let dot_y = cy as f32 * STEP as f32 + STEP as f32 * 0.5;
        for cx in 0..CELLS {
            let dot_x = cx as f32 * STEP as f32 + STEP as f32 * 0.5;
            let y0 = (dot_y - RADIUS - 1.0).floor().max(0.0) as usize;
            let y1 = (dot_y + RADIUS + 1.0).ceil().min((SIZE - 1) as f32) as usize;
            let x0 = (dot_x - RADIUS - 1.0).floor().max(0.0) as usize;
            let x1 = (dot_x + RADIUS + 1.0).ceil().min((SIZE - 1) as f32) as usize;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let dx = (px as f32 + 0.5) - dot_x;
                    let dy = (py as f32 + 0.5) - dot_y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let cov = (RADIUS + 0.5 - dist).clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        continue;
                    }
                    let idx = (py * SIZE + px) * 4;
                    rgba[idx] = (c.r * cov * 255.0).round() as u8;
                    rgba[idx + 1] = (c.g * cov * 255.0).round() as u8;
                    rgba[idx + 2] = (c.b * cov * 255.0).round() as u8;
                    rgba[idx + 3] = (cov * 255.0).round() as u8;
                }
            }
        }
    }
    (SIZE as u32, rgba)
}

fn upload_dots_tile(gpu: &Gpu, renderer: &mut Renderer) -> ImageId {
    let (sz, rgba) = rasterize_dots_tile_rgba();
    renderer.upload_image_premul(gpu, sz, sz, &rgba)
}

fn upload_giant_tile(gpu: &Gpu, renderer: &mut Renderer) -> (f32, f32, ImageId) {
    let strip_w = 108.0f32;
    let (pw, ph, tile_h, rgba) = rasterize_rotated_text_rgba("CADENZA ", strip_w, 108.0, 128.0, Color::hex(0x242a38), 1.0);
    (pw as f32, tile_h, renderer.upload_image_premul(gpu, pw, ph, &rgba))
}

#[derive(Default)]
pub(crate) struct CardEdits {
    pub save_name: Option<String>,
    pub cancel_name: bool,
}

pub(crate) struct IdCardProps<'a> {
    pub name: String,
    pub card_number: String,
    pub joined_label: String,
    pub avatar: Option<ImageId>,
    pub avatar_click_id: Option<Id>,
    pub marquee: Option<(ImageId, f32)>,
    pub silver: bool,
    pub show_edit_hint: bool,
    pub edit_name: Option<&'a mut String>,
    pub width: f32,
    pub time: f32,
    pub anim: bool,
}

fn mini_icon_btn<'a>(ui: &mut Ui, btn_id: Id, ic: &'static str, bg: Color, fg: Color) -> El<'a> {
    let h = hover(ui, btn_id);
    row()
        .id(btn_id)
        .size(22.0, 22.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(Color::rgba(bg.r, bg.g, bg.b, (bg.a + 0.14 * h).min(1.0)))
        .child(icon(ic, 11.0, fg))
}

// mobile-matched 1.89:1 Profile ID Card (dark in Settings -> Profiles, brushed silver in Onboarding Welcome)
pub(crate) fn id_card<'a>(ui: &mut Ui, mut props: IdCardProps<'_>) -> (El<'a>, CardEdits) {
    let silver = props.silver;
    let width = if props.width > 0.0 { props.width } else { 400.0 };
    let height = (width / 1.89).round();
    let strip_w = (width * 40.0 / 332.0).round();
    let unit = width / 332.0;
    let primary = if silver { Color::hex(0x111114) } else { Color::WHITE };
    let muted = if silver { Color::hex(0x3a3a40) } else { Color::hex(0xb5b5b5) };
    let avatar_bg = if silver { Color::hex(0x5a5a60) } else { Color::hex(0x4f4f4f) };
    let strip_bg = if silver { Color::BLACK.with_alpha(0.18) } else { Color::hex(0x1b1b1b) };
    let radius = 22.0;

    let backdrop = paint(move |p: &mut Painter<'_>, r: Rect| {
        if silver {
            p.scene.fill(
                r,
                radius,
                Fill::Linear {
                    from: (r.x, r.y),
                    to: (r.right(), r.bottom()),
                    start: Color::hex(0xbfc1c6),
                    end: Color::hex(0x9c9ea5),
                },
            );
            p.scene.fill(
                r,
                radius,
                Fill::Linear {
                    from: (r.x + r.w * 0.12, r.y),
                    to: (r.x + r.w * 0.65, r.bottom()),
                    start: Color::hex(0xe9eaee).with_alpha(0.58),
                    end: Color::hex(0xa9abb2).with_alpha(0.28),
                },
            );
            // subtle brushed metallic sheen lines inside the card
            p.scene.push_clip(r, radius);
            let mut y = r.y + 4.0;
            while y < r.bottom() {
                p.scene.fill(Rect::new(r.x, y, r.w, 1.0), 0.0, Color::WHITE.with_alpha(0.03));
                y += 4.0;
            }
            p.scene.pop_clip();
        } else {
            p.scene.fill(r, radius, Color::hex(0x2f2f2f));
            p.scene.fill(
                r,
                radius,
                Fill::Linear {
                    from: (r.x, r.y),
                    to: (r.x, r.bottom()),
                    start: Color::WHITE.with_alpha(0.045),
                    end: Color::TRANSPARENT,
                },
            );
        }
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    let avatar_el = {
        let sz = (unit * 96.0).round().clamp(88.0, 118.0);
        let rad = sz * 0.5;
        let (click_hover, click_scale) = if let Some(cid) = props.avatar_click_id {
            (hover(ui, cid), bounce(ui, cid, 1.04, 0.95))
        } else {
            (0.0, 1.0)
        };
        let mut inner = if let Some(tex) = props.avatar {
            div().size(sz, sz).radius(rad).clip().no_shrink().child(image(tex).w_full().h_full().radius(rad))
        } else {
            row()
                .size(sz, sz)
                .radius(rad)
                .center()
                .no_shrink()
                .bg(avatar_bg)
                .child(icon(if props.avatar_click_id.is_some() { "plus" } else { "profile" }, 34.0, Color::WHITE.with_alpha(0.92)))
        };
        if let Some(cid) = props.avatar_click_id {
            inner = inner
                .id(cid)
                .scale(click_scale)
                .stroke(1.5, Color::WHITE.with_alpha(0.14 + 0.34 * click_hover));
        }
        inner
    };

    let display_name = if props.name.trim().is_empty() {
        "Stranger".to_string()
    } else {
        props.name.trim().to_string()
    };
    let time = props.time;
    let anim = props.anim;
    let marquee = props.marquee;
    if anim && marquee.is_some() {
        ui.keep_moving();
    }

    let stub = paint(move |p: &mut Painter<'_>, r: Rect| {
        // extend clip left inside the card so the vertical divider stays crisp while right corners clip at `radius`
        let clip_r = Rect::new(r.x - radius * 2.0, r.y, r.w + radius * 2.0, r.h);
        p.scene.push_clip(clip_r, radius);
        p.scene.fill(r, 0.0, strip_bg);
        if let Some((tex, tile_h)) = marquee {
            if tile_h > 1.0 {
                let offset = if anim { (time * 28.0) % tile_h } else { 0.0 };
                let mut y = r.y + offset - tile_h;
                while y < r.bottom() {
                    p.scene.image(tex, Rect::new(r.x, y, r.w, tile_h), 0.0, 1.0);
                    y += tile_h;
                }
            }
        }
        p.scene.pop_clip();
    })
    .w(strip_w)
    .h_full()
    .no_shrink();

    let mut edits = CardEdits::default();

    let usr_row = row()
        .align_center()
        .child(text(format!("PROFILE USR#{}", props.card_number), bold((unit * 10.5).clamp(10.0, 12.0), muted).tracking(0.06)));

    let name_row = if let Some(draft) = props.edit_name.as_deref_mut() {
        let (field, _, submitted) = text_field(
            ui,
            id("pf-card-name-input"),
            draft,
            TextFieldOpts {
                placeholder: "Name",
                max_len: 32,
                font_size: 14.0,
                height: 28.0,
                radius: 8.0,
                bg: Some(Color::BLACK.with_alpha(0.35)),
                ..TextFieldOpts::default()
            },
        );
        if submitted || ui.clicked(id("pf-card-name-save")) {
            edits.save_name = Some(draft.trim().to_string());
        }
        if ui.clicked(id("pf-card-name-cancel")) {
            edits.cancel_name = true;
        }
        row()
            .w_full()
            .align_center()
            .gap(5.0)
            .child(div().grow(1.0).min_w(0.0).child(field))
            .child(mini_icon_btn(ui, id("pf-card-name-save"), "check", Color::WHITE.with_alpha(0.18), primary))
            .child(mini_icon_btn(ui, id("pf-card-name-cancel"), "close", Color::WHITE.with_alpha(0.08), muted))
    } else if props.show_edit_hint {
        let btn_id = id("pf-card-edit-name");
        let h = hover(ui, btn_id);
        row()
            .id(btn_id)
            .align_center()
            .gap(6.0)
            .px(6.0)
            .py(2.0)
            .margin(-2.0, 0.0, -2.0, -6.0)
            .radius(8.0)
            .bg(Color::WHITE.with_alpha(0.09 * h))
            .child(text(display_name, bold((unit * 21.0).clamp(20.0, 24.0), primary).lines(1)))
            .child(icon("edit", (unit * 12.0).clamp(11.0, 14.0), primary.with_alpha(0.70 + 0.30 * h)))
    } else {
        row()
            .align_center()
            .gap(6.0)
            .child(text(display_name, bold((unit * 21.0).clamp(20.0, 24.0), primary).lines(1)))
    };

    let left = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .pad(unit * 18.0, unit * 12.0, unit * 18.0, unit * 20.0)
        .justify_between()
        .child(usr_row)
        .child(
            row()
                .w_full()
                .align_center()
                .gap(unit * 16.0)
                .child(avatar_el)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text("ID CARD OF", bold((unit * 9.5).clamp(9.5, 11.0), muted).tracking(0.08)))
                        .child(name_row)
                        .child(text(format!("joined at {}", props.joined_label), bold((unit * 10.5).clamp(10.0, 12.0), primary.with_alpha(0.85)).lines(1))),
                ),
        );

    let card = row()
        .w(width)
        .h(height)
        .radius(radius)
        .clip()
        .stroke(1.0, Color::WHITE.with_alpha(if silver { 0.34 } else { 0.08 }))
        .child(backdrop)
        .child(left)
        .child(stub);
    (card, edits)
}

impl Shell {
    // greets with the currently authorized Discord/Google account name first, then saved profile name, then local profile
    pub(crate) fn refresh_greeting(&mut self) {
        let dc = super::settings_integrations::active_discord_user(self)
            .map(|u| u.username)
            .filter(|n| !n.trim().is_empty());
        let google = {
            let g = super::settings_prefs::pref_str(&self.settings, &["profile", "googleName"], "");
            let t = g.trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        };
        let pref = {
            let p = super::settings_prefs::profile_name(&self.settings);
            let t = p.trim().to_string();
            if t.is_empty() || t.eq_ignore_ascii_case("You") { None } else { Some(t) }
        };
        let local = self.profiles.active().map(|p| p.name.trim().to_string()).filter(|n| !n.is_empty());
        let name = dc.or(google).or(pref).or(local).unwrap_or_default();
        self.home.set_greeting_name(&name);
    }
}

impl Shell {
    pub(crate) fn accept_profiles(&mut self, news: ProfileNews) {
        let ui = &mut self.profiles;
        match news {
            ProfileNews::Changed(reg) => {
                ui.registry = reg;
                ui.setup = None;
                ui.setup_pin.clear();
                ui.new_name.clear();
                ui.delete_armed = None;
                self.refresh_greeting();
            }
            ProfileNews::Failed(message) => self.toast(message),
            ProfileNews::Checked { id, result } => {
                ui.checking = false;
                let Some((asked, then)) = ui.asking.clone().filter(|(a, _)| *a == id) else { return };
                match result {
                    Check::Right => {
                        ui.asking = None;
                        ui.pin.clear();
                        ui.note = None;
                        match then {
                            Then::Enter => ui.gate = false,
                            Then::Switch => self.restart_as(&asked),
                        }
                    }
                    Check::Wrong { tries_left } => {
                        ui.pin.clear();
                        ui.shake_at = self.clock_at;
                        ui.note = Some(match tries_left {
                            0 => "That's not it.".into(),
                            1 => "That's not it. One more try before a short wait.".into(),
                            n => format!("That's not it. {n} tries left."),
                        });
                    }
                    Check::Waiting { until_ms } => {
                        ui.pin.clear();
                        let secs = ((until_ms - chrono_now()) / 1000).max(1);
                        ui.note = Some(if secs >= 90 { format!("Too many tries. Wait {} minutes.", (secs + 59) / 60) } else { format!("Too many tries. Wait {secs} seconds.") });
                    }
                }
            }
        }
    }

    // picking the open profile just goes in, another one restarts the app as it, and a passcode is asked for first either way
    fn choose_profile(&mut self, id: String) {
        let Some(p) = self.profiles.registry.profiles.iter().find(|p| p.id == id).cloned() else { return };
        let then = if p.id == self.profiles.registry.active { Then::Enter } else { Then::Switch };
        if p.locked() {
            self.profiles.asking = Some((p.id, then));
            self.profiles.pin.clear();
            self.profiles.note = None;
            return;
        }
        match then {
            Then::Enter => self.profiles.gate = false,
            Then::Switch => self.restart_as(&p.id),
        }
    }

    // the next start opens this profile, so the app closes and opens itself again into it
    fn restart_as(&mut self, id: &str) {
        if let Err(message) = cadenza_core::profiles::set_active(id) {
            self.toast(message);
            return;
        }
        match std::env::current_exe().map(|exe| std::process::Command::new(exe).arg("--wait-instance").spawn()) {
            Ok(Ok(_)) => self.window_request = Some(super::WindowRequest::Quit),
            _ => self.toast("Close and open Cadenza again to switch profiles.".into()),
        }
    }

    // a digit from the pad or the keyboard, and six of them check the passcode
    fn pin_digit(&mut self, d: char) {
        let ui = &mut self.profiles;
        if ui.checking || ui.pin.len() >= PASSCODE_LENGTH {
            return;
        }
        ui.pin.push(d);
        if ui.pin.len() == PASSCODE_LENGTH {
            if let Some((id, _)) = ui.asking.clone() {
                ui.checking = true;
                self.backend.profile(ProfileEdit::Check { id, code: ui.pin.clone() });
            }
        }
    }
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// a round badge with the first letter, tinted the profile's colour
fn avatar<'a>(p: &Profile, size: f32) -> El<'a> {
    let tint = if p.tint == 0 { Color::hex(0x8e8e93) } else { Color::hex(p.tint) };
    let letter: String = p.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    row()
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg_vertical(tint, Color::rgba(tint.r * 0.55, tint.g * 0.55, tint.b * 0.55, 1.0))
        .child(text(letter, bold(size * 0.42, Color::WHITE)))
}

// the who's listening screen, over everything until someone's picked
pub(super) fn draw_gate(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(id("profile-gate"), shell.profiles.gate, if shell.profiles.gate { 0.01 } else { 0.5 });
    if open < 0.001 {
        return;
    }
    let profiles: Vec<Profile> = shell.profiles.registry.profiles.clone();
    if shell.profiles.asking.is_none() {
        for (i, p) in profiles.iter().enumerate() {
            if ui.clicked(id_at("gate-profile", i)) {
                shell.choose_profile(p.id.clone());
            }
        }
    }
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(open));
    let content = match shell.profiles.asking.clone() {
        Some((asked, _)) => passcode_pad(shell, ui, &profiles, &asked),
        None => {
            let mut cards = row().gap(28.0).justify_center().wrap();
            for (i, p) in profiles.iter().enumerate() {
                let me = id_at("gate-profile", i);
                let lit = hover(ui, me);
                let press = bounce(ui, me, 1.05, 0.95);
                cards = cards.child(
                    col()
                        .id(me)
                        .w(150.0)
                        .gap(14.0)
                        .align_center()
                        .scale(press)
                        .child(avatar(p, 120.0).shadow(14.0 + 10.0 * lit, 40.0, Color::BLACK.with_alpha(0.5)).stroke(3.0, Color::WHITE.with_alpha(0.7 * lit)))
                        .child(row().gap(6.0).align_center().child(text(p.name.clone(), bold(17.0, Color::WHITE.with_alpha(0.75 + 0.25 * lit)).lines(1))).child_if(p.locked(), || icon("lock", 13.0, TEXT_SECONDARY))),
                );
            }
            col().gap(42.0).align_center().child(text("Who's listening?", bold(46.0, TEXT).tracking(-0.05))).child(cards)
        }
    };
    let layer = col().id(id("gate-cover")).w_full().h_full().center().opacity(open).scale(1.0 + 0.04 * (1.0 - open)).child(content);
    ui.render(scene, text_system, layer, full);
}

// the passcode pad with the profile, six dots, a number pad and what the last try said
fn passcode_pad<'a>(shell: &mut Shell, ui: &mut Ui, profiles: &[Profile], asked: &str) -> El<'a> {
    // the keyboard types into the pad while it shows, digits, backspace and escape
    ui.focus(id("pin-input"));
    let typed = std::mem::take(&mut ui.input.typed);
    for c in typed.chars().filter(char::is_ascii_digit) {
        shell.pin_digit(c);
    }
    if (ui.input.backspace || ui.clicked(id("pin-del"))) && !shell.profiles.checking {
        shell.profiles.pin.pop();
    }
    for d in 0..10 {
        if ui.clicked(id_at("pin-key", d)) {
            shell.pin_digit(char::from(b'0' + d as u8));
        }
    }
    if ui.clicked(id("pin-cancel")) || ui.input.escape {
        shell.profiles.asking = None;
        shell.profiles.pin.clear();
        shell.profiles.note = None;
    }
    let Some(p) = profiles.iter().find(|p| p.id == asked) else { return col() };
    let filled = shell.profiles.pin.len();
    // a wrong code shakes the dots, settling on a spring over half a second
    let since = shell.clock_at - shell.profiles.shake_at;
    let shake = if since < 0.5 { (since * 40.0).sin() * 12.0 * (1.0 - since / 0.5) } else { 0.0 };
    if since < 0.5 {
        ui.keep_moving();
    }
    let mut dots = row().gap(14.0).offset(shake, 0.0);
    for i in 0..PASSCODE_LENGTH {
        let on = ui.anim(sub(id("pin-dot"), i as u64), if i < filled { 1.0 } else { 0.0 }, 0.18, Curve::Ios);
        dots = dots.child(div().size(14.0, 14.0).radius(7.0).stroke(1.5, Color::WHITE.with_alpha(0.6)).child(div().size(14.0, 14.0).radius(7.0).bg(Color::WHITE).scale(on).opacity(on)));
    }
    let key = |ui: &mut Ui, me: Id, label: &'static str| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.04, 0.9);
        row().id(me).size(72.0, 72.0).radius(36.0).center().bg(Color::WHITE.with_alpha(0.1 + 0.1 * lit)).scale(press).child(text(label, bold(26.0, TEXT)))
    };
    const LABELS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let mut pad = col().gap(16.0);
    for line in [[1, 2, 3], [4, 5, 6], [7, 8, 9]] {
        let mut r = row().gap(22.0);
        for d in line {
            r = r.child(key(ui, id_at("pin-key", d), LABELS[d]));
        }
        pad = pad.child(r);
    }
    let del_lit = hover(ui, id("pin-del"));
    pad = pad.child(
        row()
            .gap(22.0)
            .child(div().size(72.0, 72.0))
            .child(key(ui, id_at("pin-key", 0), "0"))
            .child(row().id(id("pin-del")).size(72.0, 72.0).radius(36.0).center().bg(Color::WHITE.with_alpha(0.06 * del_lit)).child(icon("arrowLeft", 20.0, TEXT))),
    );
    let note = shell.profiles.note.clone().unwrap_or_else(|| if shell.profiles.checking { "Checking...".into() } else { format!("Enter {}'s passcode", p.name) });
    let cancel_lit = hover(ui, id("pin-cancel"));
    col()
        .gap(22.0)
        .align_center()
        .child(avatar(p, 88.0))
        .child(text(crate::i18n::tr(note.into()), font(15.0, if shell.profiles.note.is_some() { Color::hex(0xff8a80) } else { TEXT_SECONDARY })))
        .child(dots)
        .child(pad.margin(10.0, 0.0, 0.0, 0.0))
        .child(row().id(id("pin-cancel")).px(16.0).py(8.0).radius(999.0).bg(Color::WHITE.with_alpha(0.06 * cancel_lit)).child(text("Back", bold(14.0, TEXT_SECONDARY))))
}

fn apply_profile_name(shell: &mut Shell, me: Option<&Profile>, name: String, dirty: &mut bool) {
    if let Some(p) = me {
        shell.backend.profile(ProfileEdit::Rename { id: p.id.clone(), name: name.clone() });
    }
    shell.settings.profile_name = name.clone();
    set_pref(&mut shell.settings, &["profile", "name"], json!(name.clone()));
    shell.home.set_greeting_name(&name);
    shell.profiles.rename = None;
    *dirty = true;
}

// the profiles page in settings, the Mobile-style Profile ID Card, switching, names, passcodes and adding someone
pub(super) fn settings_page<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let mut settings_dirty = ensure_profile_card_meta(&mut shell.settings);
    if let Some(picked) = shell.profiles.picked_avatar.take() {
        set_pref(&mut shell.settings, &["profile", "avatarPath"], json!(picked));
        set_pref(&mut shell.settings, &["profile", "avatarSynced"], json!(false));
        settings_dirty = true;
    }
    if ui.clicked(id("pf-card-avatar")) && shell.profiles.avatar_rx.is_none() {
        let (tx, rx) = mpsc::channel();
        let wake = shell.wake.clone();
        shell.profiles.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
            wake();
        });
    }

    if ui.clicked(id("pf-dc-auth")) {
        shell.profiles.confirm_action = None;
        super::settings_integrations::start_discord_auth(shell);
    }
    if ui.clicked(id("pf-dc-unauth")) {
        shell.profiles.confirm_action = Some(AccountConfirm::UnbindDiscord);
    }
    if ui.clicked(id("pf-photo-btn")) && shell.profiles.avatar_rx.is_none() {
        let (tx, rx) = mpsc::channel();
        let wake = shell.wake.clone();
        shell.profiles.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
            wake();
        });
    }

    let reg = shell.profiles.registry.clone();
    let active = reg.active.clone();
    let me_profile = reg.profiles.iter().find(|p| p.id == active).cloned();
    let dc_user = super::settings_integrations::active_discord_user(shell);
    let dc_authed = super::settings_integrations::saved_discord_user(&shell.settings).is_some();
    let dc_waiting = shell.settings_ui.integrations.discord_waiting;
    let acc = crate::theme::accent();

    let card_name = dc_user
        .as_ref()
        .map(|u| u.display_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if !profile_name(&shell.settings).is_empty() {
                profile_name(&shell.settings)
            } else if let Some(p) = &me_profile {
                p.name.clone()
            } else {
                "Listener".to_string()
            }
        });
    let dc_handle = dc_user.as_ref().map(|u| u.username.clone()).filter(|s| !s.is_empty()).map(|u| format!("@{u}"));
    let joined_label = profile_joined_label(&shell.settings);

    if ui.clicked(id("pf-card-edit-name")) {
        shell.profiles.editing_name = Some(card_name.clone());
        ui.focus(id("pf-card-name-input"));
    }

    let dc_banner_tex = dc_user
        .as_ref()
        .and_then(|u| u.banner_url.as_deref())
        .and_then(|url| shell.images.get(&shell.backend, url, 640.0, 140.0, 2.0));
    let dc_avatar_tex = dc_user
        .as_ref()
        .and_then(|u| u.avatar_url.as_deref())
        .and_then(|url| shell.images.get(&shell.backend, url, 96.0, 96.0, 2.0));
    let shown_avatar = dc_avatar_tex.or(shell.profiles.avatar_tex);

    let is_phone = shell.phone;
    let liquid = crate::theme::is_liquid_glass();
    let card_bg = if liquid { Color::rgba(0.09, 0.11, 0.16, 0.58) } else { Color::hex(0x181c26) };
    let banner_color = dc_user.as_ref().and_then(|u| u.banner_color).map(Color::hex).unwrap_or(acc);
    let banner_h = if is_phone { 108.0_f32 } else { 138.0_f32 };
    let av_outer = if is_phone { 76.0_f32 } else { 88.0_f32 };
    let av_inner_sz = av_outer - 8.0;
    let banner_base = match dc_banner_tex {
        Some(tex) => div().w_full().h(banner_h).clip().child(image(tex).w_full().h_full()),
        None => div()
            .w_full()
            .h(banner_h)
            .bg_vertical(banner_color.with_alpha(0.72), banner_color.lerp(card_bg, 0.82)),
    };
    let banner_el = div()
        .w_full()
        .h(banner_h)
        .clip()
        .child(banner_base)
        .child(
            div()
                .absolute(None, Some(0.0), Some(0.0), Some(0.0))
                .h(48.0)
                .bg_vertical(Color::TRANSPARENT, card_bg),
        );

    let mut editing_name = shell.profiles.editing_name.take();
    let avatar_id = id("pf-card-avatar");
    let av_hover = hover(ui, avatar_id);
    let av_press = bounce(ui, avatar_id, 1.02, 0.96);
    let initial = card_name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "C".into());
    let av_inner = if let Some(tex) = shown_avatar {
        image(tex).w(av_inner_sz).h(av_inner_sz).radius(16.0)
    } else {
        row()
            .size(av_inner_sz, av_inner_sz)
            .radius(16.0)
            .center()
            .bg(Color::hex(0x242a38))
            .child(text(initial, bold(if is_phone { 26.0 } else { 30.0 }, TEXT)))
    };
    let hero_avatar = div()
        .id(avatar_id)
        .size(av_outer, av_outer)
        .radius(20.0)
        .p(4.0)
        .no_shrink()
        .bg(card_bg)
        .stroke(1.0, Color::WHITE.with_alpha(0.10))
        .shadow(8.0, 22.0, Color::BLACK.with_alpha(0.42))
        .scale(av_press + 0.015 * av_hover)
        .child(av_inner);

    let name_block = if let Some(draft) = editing_name.as_mut() {
        let (nf, _, submitted) = text_field(
            ui,
            id("pf-card-name-input"),
            draft,
            TextFieldOpts { placeholder: "Display name", max_len: 32, height: 36.0, radius: 10.0, ..TextFieldOpts::default() },
        );
        let save_inline = id("pf-card-name-save");
        if (ui.clicked(save_inline) || submitted) && !draft.trim().is_empty() {
            let next_name = draft.trim().to_string();
            apply_profile_name(shell, me_profile.as_ref(), next_name, &mut settings_dirty);
            shell.toast("Updated listener name.".into());
            editing_name = None;
        }
        row().gap(8.0).align_center().child(div().grow(1.0).min_w(0.0).child(nf)).child(action_pill(ui, save_inline, "Save", false, true))
    } else {
        row()
            .id(id("pf-card-edit-name"))
            .gap(8.0)
            .align_center()
            .child(text(card_name.clone(), bold(23.0, TEXT).tracking(-0.025).lines(1)))
            .child(icon("edit", 13.0, TEXT_TERTIARY))
    };
    shell.profiles.editing_name = editing_name;

    let since_text = if joined_label.is_empty() {
        "Cadenza listener".to_string()
    } else {
        format!("Member since {joined_label}")
    };
    let is_registered = dc_authed || super::settings_prefs::google_connected(&shell.settings);
    let rid = super::settings_prefs::registered_id(&shell.settings);
    let gid = super::settings_prefs::guest_id(&shell.settings);
    if is_registered && ui.clicked(id("pf-sign-out")) {
        shell.profiles.confirm_action = Some(AccountConfirm::SignOut);
    }
    if ui.clicked(id("pf-confirm-cancel")) {
        shell.profiles.confirm_action = None;
    }
    if ui.clicked(id("pf-confirm-proceed")) {
        if let Some(pending) = shell.profiles.confirm_action.take() {
            match pending {
                AccountConfirm::SignOut => {
                    super::settings_integrations::cancel_discord_auth(shell);
                    shell.onboarding.awaiting_google = false;
                    shell.backend.google_authorize_cancel();
                    if !rid.is_empty() {
                        shell.backend.switch_to_guest_library(rid.clone());
                    }
                    set_pref(&mut shell.settings, &["integrations", "discord", "account"], json!(null));
                    set_pref(&mut shell.settings, &["integrations", "discord", "unlinked"], json!(true));
                    set_pref(&mut shell.settings, &["profile", "authProvider"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "googleId"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "googleName"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "googleAvatarUrl"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "registeredId"], json!(""));
                    shell.clear_connect_state();
                    settings_dirty = true;
                    shell.refresh_greeting();
                    shell.toast("Signed out — switched back to your local Guest library.".into());
                }
                AccountConfirm::UnbindDiscord => {
                    super::settings_integrations::unauthorize_discord(shell);
                }
                AccountConfirm::UnbindGoogle => {
                    let u = super::settings_prefs::supabase_url(&shell.settings);
                    let k = super::settings_prefs::supabase_anon_key(&shell.settings);
                    set_pref(&mut shell.settings, &["profile", "authProvider"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "googleId"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "googleName"], json!(""));
                    set_pref(&mut shell.settings, &["profile", "googleAvatarUrl"], json!(""));
                    if dc_authed {
                        if !rid.is_empty() {
                            shell.backend.unbind_provider(u, k, rid.clone(), "google".into());
                        }
                        shell.toast("Google unbound — you can now bind a different email safely.".into());
                    } else {
                        if !rid.is_empty() {
                            shell.backend.switch_to_guest_library(rid.clone());
                        }
                        set_pref(&mut shell.settings, &["profile", "registeredId"], json!(""));
                        shell.clear_connect_state();
                        shell.toast("Signed out — switched back to your local Guest library.".into());
                    }
                    settings_dirty = true;
                    shell.refresh_greeting();
                }
            }
        }
    }
    let cid_badge = if is_registered && !rid.is_empty() {
        Some(format!("Cadenza ID · {rid}"))
    } else if !gid.is_empty() {
        Some(format!("Guest ID · {gid}"))
    } else {
        None
    };
    let subtitle_line = match (&dc_handle, since_text.as_str()) {
        (Some(h), s) => format!("{h}  ·  {s}"),
        (None, s) => s.to_string(),
    };
    let genres = super::settings_prefs::taste_genres(&shell.settings);
    let mut meta_chips = row().gap(6.0).wrap().align_center();
    if let Some(cid_text) = cid_badge {
        meta_chips = meta_chips.child(
            row()
                .px(10.0)
                .py(4.0)
                .radius(8.0)
                .bg(acc.with_alpha(0.14))
                .stroke(1.0, acc.with_alpha(0.28))
                .child(text(cid_text, bold(11.5, acc))),
        );
    }
    for g in genres.iter().take(4) {
        meta_chips = meta_chips.child(
            row()
                .px(10.0)
                .py(4.0)
                .radius(8.0)
                .bg(Color::WHITE.with_alpha(0.06))
                .stroke(1.0, Color::WHITE.with_alpha(0.06))
                .child(text(g.clone(), font(11.5, TEXT_SECONDARY))),
        );
    }

    // Top 3 Unlocked Trophy Badges pinned directly on the Profile Identity Card
    let trophy_strip = shell.library.snapshot().and_then(|snap| {
        let has_account = !super::settings_prefs::registered_id(&shell.settings).is_empty();
        let has_discord = dc_authed || shell.connect_session.is_some();
        let uses_lossless = shell.settings.audio_quality == "lossless";
        let followed_count = super::settings_prefs::followed_artists(&shell.settings).len();
        let offline_count = shell.local.tracks.len();
        let synced_badges = super::settings_prefs::unlocked_badges(&shell.settings);
        let badges = super::stats::evaluate_badges(
            snap,
            has_account,
            has_discord,
            uses_lossless,
            followed_count,
            offline_count,
            &synced_badges,
        );
        let unlocked: Vec<_> = badges.into_iter().filter(|b| b.unlocked).take(3).collect();
        if unlocked.is_empty() {
            return None;
        }
        let mut strip = row().gap(8.0).wrap().margin(8.0, 0.0, 0.0, 0.0);
        for b in unlocked {
            let tint = Color::hex(b.hex);
            strip = strip.child(
                row()
                    .px(9.0)
                    .py(4.5)
                    .gap(6.0)
                    .radius(9.0)
                    .align_center()
                    .bg(tint.with_alpha(0.14))
                    .stroke(1.0, tint.with_alpha(0.38))
                    .child(icon("sparkles", 11.5, tint))
                    .child(text(b.title, bold(11.0, TEXT))),
            );
        }
        Some(strip)
    });

    let photo_btn = (!is_phone).then(|| action_pill(ui, id("pf-photo-btn"), "Change photo", false, false));
    let sign_out_btn = is_registered.then(|| action_pill(ui, id("pf-sign-out"), "Sign out", true, false));
    let card_pad = if is_phone { (12.0, 16.0, 16.0, 16.0) } else { (14.0, 22.0, 22.0, 22.0) };
    let av_left = if is_phone { 16.0 } else { 22.0 };
    let hero_card = div()
        .w_full()
        .radius(18.0)
        .bg(card_bg)
        .stroke(1.0, if liquid { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.07) })
        .clip()
        .child(
            col()
                .w_full()
                .child(banner_el)
                .child(
                    col()
                        .w_full()
                        .pad(card_pad.0, card_pad.1, card_pad.2, card_pad.3)
                        .gap(if is_phone { 10.0 } else { 12.0 })
                        .child(
                            row()
                                .w_full()
                                .h(if is_phone { 32.0 } else { 36.0 })
                                .align_center()
                                .child(div().grow(1.0))
                                .child(row().gap(8.0).align_center().child_opt(photo_btn).child_opt(sign_out_btn)),
                        )
                        .child(
                            col()
                                .w_full()
                                .gap(4.0)
                                .child(name_block)
                                .child(text(subtitle_line, font(12.5, TEXT_SECONDARY).lines(1)))
                                .child(meta_chips.margin(6.0, 0.0, 0.0, 0.0))
                                .child_opt(trophy_strip),
                        ),
                ),
        )
        .child(hero_avatar.absolute(Some(banner_h - av_outer * 0.52), None, None, Some(av_left)));

    // Discord Account Binding row
    let dc_sub = if dc_authed {
        match dc_user.as_ref().map(|u| u.username.as_str()).filter(|s| !s.is_empty()) {
            Some(u) if is_phone => format!("Bound as @{u}"),
            Some(u) => format!("Bound as @{u} · Syncs profile avatar, banner & account ID."),
            None => "Bound to your Cadenza account.".to_string(),
        }
    } else if is_phone {
        "Sign in, sync avatar & playlists".to_string()
    } else {
        "Bind your Discord account to sign in, sync playlists, and pull your avatar & banner.".to_string()
    };
    let dc_row = row()
        .w_full()
        .pad(12.0, 14.0, 12.0, 14.0)
        .gap(12.0)
        .align_center()
        .child(super::settings::light_badge("share"))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Discord", bold(14.0, TEXT)))
                .child(text(dc_sub, font(12.0, TEXT_SECONDARY).lines(if is_phone { 1 } else { 2 }))),
        )
        .child(if dc_authed {
            action_pill(ui, id("pf-dc-unauth"), "Unbind", true, false)
        } else {
            action_pill(ui, id("pf-dc-auth"), if dc_waiting { "Waiting..." } else if is_phone { "Bind" } else { "Bind Discord" }, false, !dc_waiting)
        });

    // Google Account Binding row
    if ui.clicked(id("pf-g-auth")) {
        shell.profiles.confirm_action = None;
        let u = super::settings_prefs::supabase_url(&shell.settings);
        let k = super::settings_prefs::supabase_anon_key(&shell.settings);
        shell.onboarding.awaiting_google = true;
        shell.backend.google_authorize(u, k);
        shell.toast("Approve Cadenza in your browser to bind Google.".into());
    }
    if ui.clicked(id("pf-g-cancel")) {
        shell.onboarding.awaiting_google = false;
        shell.backend.google_authorize_cancel();
        shell.toast("Google binding cancelled.".into());
    }
    if ui.clicked(id("pf-g-unauth")) {
        shell.profiles.confirm_action = Some(AccountConfirm::UnbindGoogle);
    }
    let g_authed = super::settings_prefs::google_connected(&shell.settings);
    let g_name = super::settings_prefs::google_display_name(&shell.settings);
    let g_waiting = shell.onboarding.awaiting_google;
    let g_sub = if g_authed {
        if g_name.is_empty() {
            "Bound to your Cadenza account.".to_string()
        } else if is_phone {
            format!("Bound as {g_name}")
        } else {
            format!("Bound as {g_name} · Syncs your playlists & account ID.")
        }
    } else if is_phone {
        "Sign in & sync playlists".to_string()
    } else {
        "Bind a Google account to sign in and keep playlists synced across devices.".to_string()
    };
    let google_row = row()
        .w_full()
        .pad(12.0, 14.0, 12.0, 14.0)
        .gap(12.0)
        .align_center()
        .child(super::settings::light_badge("google"))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Google", bold(14.0, TEXT)))
                .child(text(g_sub, font(12.0, TEXT_SECONDARY).lines(if is_phone { 1 } else { 2 }))),
        )
        .child(if g_authed {
            action_pill(ui, id("pf-g-unauth"), "Unbind", true, false)
        } else {
            row()
                .gap(6.0)
                .align_center()
                .child_if(g_waiting, || action_pill(ui, id("pf-g-cancel"), "Cancel", false, true))
                .child(action_pill(
                    ui,
                    id("pf-g-auth"),
                    if g_waiting { "Reopen" } else if is_phone { "Bind" } else { "Bind Google" },
                    false,
                    true,
                ))
        });

    let discord_card = card_group().child(dc_row).child(super::settings::row_divider()).child(google_row);
    let google_card = div();

    if settings_dirty {
        shell.backend.update_settings(shell.settings.clone());
    }

    let confirm_banner = shell.profiles.confirm_action.map(|pending| {
        let (title, body, cta) = match pending {
            AccountConfirm::SignOut => (
                "Sign out of your Cadenza account?",
                "You'll switch back to your local Guest library. Your synced playlists stay safe in the cloud and return when you sign back in.",
                "Sign out",
            ),
            AccountConfirm::UnbindDiscord if g_authed => (
                "Unbind Discord from this account?",
                "Discord will be detached from your Cadenza ID so you can bind another account later. You'll stay signed in with Google.",
                "Unbind Discord",
            ),
            AccountConfirm::UnbindDiscord => (
                "Sign out by unbinding Discord?",
                "Discord is your only login on this Cadenza ID. Continuing will sign you out to your local Guest library without deleting your cloud account.",
                "Continue & sign out",
            ),
            AccountConfirm::UnbindGoogle if dc_authed => (
                "Unbind Google from this account?",
                "Google will be detached from your Cadenza ID so you can safely swap to another email. You'll stay signed in with Discord.",
                "Unbind Google",
            ),
            AccountConfirm::UnbindGoogle => (
                "Sign out by unbinding Google?",
                "Google is your only login on this Cadenza ID. Continuing will sign you out to your local Guest library without deleting your cloud account.",
                "Continue & sign out",
            ),
        };
        let warn = Color::hex(0xf87171);
        col()
            .w_full()
            .p(16.0)
            .gap(10.0)
            .radius(16.0)
            .margin(12.0, 0.0, 2.0, 0.0)
            .bg(warn.with_alpha(0.10))
            .stroke(1.0, warn.with_alpha(0.36))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(
                        row()
                            .size(30.0, 30.0)
                            .radius(9.0)
                            .center()
                            .no_shrink()
                            .bg(warn.with_alpha(0.18))
                            .child(icon("info", 15.0, warn)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(title, bold(14.0, TEXT)))
                            .child(text(body, font(12.0, TEXT_SECONDARY).line_height(1.4))),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(action_pill(ui, id("pf-confirm-cancel"), "Cancel", false, false))
                    .child(action_pill(ui, id("pf-confirm-proceed"), cta, true, false)),
            )
    });

    col()
        .w_full()
        .child(page_title("Account"))
        .child(hero_card)
        .child_opt(confirm_banner)
        .child(section_title("Account Bindings"))
        .child(
            text(
                "Bind Discord and/or Google to the same Cadenza ID. Unbinding one lets you safely swap to another email without mixing accounts.",
                font(12.0, TEXT_SECONDARY),
            )
            .margin(0.0, 0.0, 10.0, 2.0),
        )
        .child(discord_card)
        .child(google_card.margin(10.0, 0.0, 0.0, 0.0))
}

// Discord-style floating profile card anchored beside the bottom-left sidebar profile button
pub(super) fn draw_popout(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    if shell.profiles.popout_open {
        if ui.clicked(id("pf-popout-scrim")) {
            shell.profiles.popout_open = false;
        }
        if ui.clicked(id("pf-pop-manage")) {
            shell.profiles.popout_open = false;
            shell.open_settings(Some("profiles"), None);
        }
        if ui.clicked(id("pf-pop-discord")) {
            shell.profiles.popout_open = false;
            if super::settings_integrations::saved_discord_user(&shell.settings).is_some() {
                shell.open_settings(Some("integrations"), None);
                shell.settings_ui.integrations.sub = Some("discord");
            } else {
                super::settings_integrations::start_discord_auth(shell);
            }
        }
    }

    let open = ui.flag(
        id("pf-popout-anim"),
        shell.profiles.popout_open,
        if super::settings_prefs::animations_enabled(&shell.settings) {
            if shell.profiles.popout_open { 0.24 } else { 0.18 }
        } else {
            0.0
        },
    );
    if open <= 0.002 {
        return;
    }

    let full = Rect::new(0.0, 0.0, w, h);
    if shell.profiles.popout_open {
        ui.render(scene, text_system, div().id(id("pf-popout-scrim")).w_full().h_full(), full);
    }

    let scale = scene.scale();
    let dc_user = super::settings_integrations::active_discord_user(shell);
    let dc_authed = super::settings_integrations::saved_discord_user(&shell.settings).is_some();
    let dc_connected = dc_authed || shell.backend.discord_status() == cadenza_core::integrations::discord::DiscordStatus::Connected;
    let acc = crate::theme::accent();

    let display_name = dc_user
        .as_ref()
        .map(|u| u.display_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let saved = profile_name(&shell.settings);
            if !saved.is_empty() {
                saved
            } else {
                shell.profiles.active().map(|p| p.name.clone()).unwrap_or_else(|| "Listener".to_string())
            }
        });
    let handle = dc_user
        .as_ref()
        .map(|u| u.username.clone())
        .filter(|s| !s.is_empty())
        .map(|u| format!("@{u}"));

    let banner_tex = dc_user
        .as_ref()
        .and_then(|u| u.banner_url.as_deref())
        .and_then(|url| shell.images.get(&shell.backend, url, 320.0, 108.0, scale));
    let dc_avatar_tex = dc_user
        .as_ref()
        .and_then(|u| u.avatar_url.as_deref())
        .and_then(|url| shell.images.get(&shell.backend, url, 84.0, 84.0, scale));
    let avatar_tex = dc_avatar_tex.or(shell.profiles.avatar_tex);

    let banner_color = dc_user
        .as_ref()
        .and_then(|u| u.banner_color)
        .map(Color::hex)
        .unwrap_or(acc);

    let card_w = 314.0_f32;
    let banner_h = 98.0_f32;
    let banner = match banner_tex {
        Some(tex) => div().w_full().h(banner_h).clip().child(image(tex).w_full().h_full()),
        None => div()
            .w_full()
            .h(banner_h)
            .bg_vertical(banner_color.with_alpha(0.75), banner_color.lerp(Color::hex(0x14171f), 0.72)),
    };

    let initial = display_name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "C".into());
    let av_face = match avatar_tex {
        Some(tex) => image(tex).size(66.0, 66.0).radius(18.0),
        None => row()
            .size(66.0, 66.0)
            .radius(18.0)
            .center()
            .bg(Color::hex(0x242a38))
            .child(text(initial, bold(24.0, acc))),
    };
    let status_dot_color = if dc_connected { Color::hex(0x23a55a) } else { acc };
    let avatar_badge = div()
        .size(74.0, 74.0)
        .radius(21.0)
        .p(4.0)
        .bg(Color::hex(0x14171f))
        .child(av_face)
        .child(
            div()
                .size(16.0, 16.0)
                .radius(8.0)
                .bg(status_dot_color)
                .stroke(3.0, Color::hex(0x14171f))
                .absolute(None, Some(1.0), Some(1.0), None),
        );

    // live "Listening to Cadenza" mini card inside the profile popout
    let playing_card = shell.current.clone().map(|song| {
        let cover = shell.images.get(&shell.backend, &song.thumbnail, 48.0, 48.0, scale);
        let art = match cover {
            Some(tex) => image(tex).size(44.0, 44.0).radius(8.0),
            None => row().size(44.0, 44.0).radius(8.0).center().bg(Color::hex(0x242a38)).child(icon("music", 16.0, TEXT_TERTIARY)),
        };
        let status_hdr = if shell.playing() { "LISTENING TO CADENZA" } else { "PAUSED ON CADENZA" };
        let artist_str = song.artist_names();
        col()
            .w_full()
            .p(11.0)
            .gap(8.0)
            .radius(12.0)
            .bg(Color::WHITE.with_alpha(0.055))
            .child(text(status_hdr, bold(10.0, TEXT_TERTIARY).tracking(0.08)))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(art)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(song.title, bold(13.0, TEXT).lines(1)))
                            .child(text(artist_str, font(11.5, TEXT_SECONDARY).lines(1))),
                    ),
            )
    });

    let pop_btn = |ui: &mut Ui, me: Id, glyph: &'static str, label: &'static str| {
        let bh = hover(ui, me);
        let bs = bounce(ui, me, 1.02, 0.96);
        row()
            .id(me)
            .grow(1.0)
            .min_w(0.0)
            .h(36.0)
            .px(10.0)
            .gap(7.0)
            .radius(10.0)
            .center()
            .bg(Color::WHITE.with_alpha(0.07 + 0.08 * bh))
            .scale(bs)
            .child(icon(glyph, 14.0, TEXT))
            .child(text(label, bold(12.0, TEXT)))
    };

    let joined = profile_joined_label(&shell.settings);
    let is_registered = dc_authed || super::settings_prefs::google_connected(&shell.settings);
    let rid = super::settings_prefs::registered_id(&shell.settings);
    let gid = super::settings_prefs::guest_id(&shell.settings);
    let cid_pop_line = if is_registered && !rid.is_empty() {
        Some(format!("Your Cadenza ID is: {rid}"))
    } else if !gid.is_empty() {
        Some(format!("Your Guest ID is: {gid}"))
    } else {
        None
    };

    let body = col()
        .w_full()
        .pad(44.0, 16.0, 16.0, 16.0)
        .gap(10.0)
        .child(
            col()
                .gap(2.0)
                .child(text(display_name, bold(18.5, TEXT).tracking(-0.02).lines(1)))
                .child_opt(handle.map(|h| text(h, font(12.5, TEXT_SECONDARY).lines(1))))
                .child_if(!joined.is_empty(), || text(format!("Member since {joined}"), font(11.5, TEXT_TERTIARY)))
                .child_opt(cid_pop_line.map(|line| text(line, bold(11.5, acc)))),
        )
        .child_opt(playing_card)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(pop_btn(ui, id("pf-pop-manage"), "profile", "Manage Profile"))
                .child(pop_btn(ui, id("pf-pop-discord"), "share", if dc_authed { "Discord RPC" } else { "Authorize Discord" })),
        );

    let lg = crate::theme::liquid_cards();
    let mut card = div()
        .id(id("pf-popout-card"))
        .w(card_w)
        .radius(18.0)
        .bg(if lg { crate::theme::liquid_modal_tint() } else { Color::hex(0x14171f) })
        .stroke(1.0, if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.09) })
        .shadow(18.0, 44.0, Color::BLACK.with_alpha(0.55 * open))
        .clip()
        .opacity(open)
        .scale(0.94 + 0.06 * open)
        .offset(-10.0 * (1.0 - open), 8.0 * (1.0 - open))
        .child(
            col()
                .w_full()
                .child(banner)
                .child(body),
        )
        .child(avatar_badge.absolute(Some(banner_h - 38.0), None, None, Some(16.0)));
    if lg {
        card = card.glass(crate::theme::liquid_blur(), crate::theme::liquid_sat());
    }

    let left_x = crate::theme::RAIL_X + crate::theme::RAIL_W + 14.0;
    let wrap = col()
        .w_full()
        .h_full()
        .justify_end()
        .align_start()
        .pad(0.0, 0.0, 14.0, left_x)
        .child(card);
    ui.render(scene, text_system, wrap, full);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_marquee_rasterizes_pixels_with_embedded_inter() {
        let (pw, ph, tile_h, rgba) = rasterize_rotated_marquee_rgba("Kuldip", false);
        assert_eq!(pw, 96);
        assert!(ph >= 160);
        assert!(tile_h >= 80.0);
        assert!(rgba.chunks_exact(4).any(|px| px[3] > 0));
    }

    #[test]
    fn dots_tile_rasterizes_grid() {
        let (sz, rgba) = rasterize_dots_tile_rgba();
        assert_eq!(sz, 170);
        assert!(rgba.chunks_exact(4).any(|px| px[3] > 0));
    }
}
