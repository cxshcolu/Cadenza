// High-res PNG card & Windows Media Foundation H.264 Karaoke MP4 exporter for Desktop Share Lyrics Studio.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use image::{imageops, Rgba, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ExportWord {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Clone, Debug)]
pub struct ExportLine {
    pub text: String,
    pub sub: Option<String>,
    pub start_ms: u64,
    pub end_ms: u64,
    pub words: Vec<ExportWord>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportStyle {
    LiquidCard,
    Cinematic,
    Studio,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportBg {
    Flowing,
    Cover,
    Studio,
    Solid,
    CustomPhoto,
}

#[derive(Clone, Debug)]
pub struct ExportJob {
    pub width: u32,
    pub height: u32,
    pub title: String,
    pub artist: String,
    pub style: ExportStyle,
    pub bg: ExportBg,
    pub brightness: f32,
    pub liquid_glass: bool,
    pub accent_rgb: [u8; 3],
    pub solid_rgb: [u8; 3],
    pub cover_url: String,
    pub custom_bg_path: Option<PathBuf>,
    pub audio_path: Option<PathBuf>,
    pub lines: Vec<ExportLine>,
    pub start_ms: u64,
    pub end_ms: u64,
    pub audio_start_ms: u64,
    pub is_video: bool,
}

fn load_image_from_url_or_path(src: &str) -> Option<RgbaImage> {
    if src.trim().is_empty() {
        return None;
    }
    if src.starts_with("http://") || src.starts_with("https://") {
        let url = src.to_string();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        let bytes = rt
            .block_on(async move {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(10))
                    .build()
                    .ok()?;
                client.get(&url).send().await.ok()?.bytes().await.ok()
            })?;
        image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8())
    } else {
        image::open(src).ok().map(|i| i.to_rgba8())
    }
}

fn fast_blur(src: &RgbaImage, small: u32) -> RgbaImage {
    let down = imageops::resize(src, small, small, imageops::FilterType::Triangle);
    imageops::blur(&down, 4.5)
}

#[inline]
fn blend_pixel(dst: &mut [u8], sr: u8, sg: u8, sb: u8, sa: u8) {
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst[0] = sr;
        dst[1] = sg;
        dst[2] = sb;
        dst[3] = 255;
        return;
    }
    let a = sa as u32;
    let inv = 255 - a;
    dst[0] = ((sr as u32 * a + dst[0] as u32 * inv) / 255) as u8;
    dst[1] = ((sg as u32 * a + dst[1] as u32 * inv) / 255) as u8;
    dst[2] = ((sb as u32 * a + dst[2] as u32 * inv) / 255) as u8;
    dst[3] = 255;
}

fn fill_rounded_rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, r: f32, rgba: [u8; 4]) {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let x0 = (x.floor() as i32).max(0);
    let y0 = (y.floor() as i32).max(0);
    let x1 = ((x + w).ceil() as i32).min(iw);
    let y1 = ((y + h).ceil() as i32).min(ih);
    let r = r.min(w * 0.5).min(h * 0.5);
    let buf = img.as_mut();
    for py in y0..y1 {
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let fy = py as f32 + 0.5;
            let dx = (x + r - fx).max(0.0).max(fx - (x + w - r));
            let dy = (y + r - fy).max(0.0).max(fy - (y + h - r));
            let dist = (dx * dx + dy * dy).sqrt() - r;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.001 {
                let a = (rgba[3] as f32 * cov) as u8;
                let off = ((py * iw + px) * 4) as usize;
                blend_pixel(&mut buf[off..off + 4], rgba[0], rgba[1], rgba[2], a);
            }
        }
    }
}

fn stroke_rounded_rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, r: f32, thick: f32, rgba: [u8; 4]) {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let x0 = ((x - thick).floor() as i32).max(0);
    let y0 = ((y - thick).floor() as i32).max(0);
    let x1 = ((x + w + thick).ceil() as i32).min(iw);
    let y1 = ((y + h + thick).ceil() as i32).min(ih);
    let r = r.min(w * 0.5).min(h * 0.5);
    let half = thick * 0.5;
    let buf = img.as_mut();
    for py in y0..y1 {
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let fy = py as f32 + 0.5;
            let dx = (x + r - fx).max(0.0).max(fx - (x + w - r));
            let dy = (y + r - fy).max(0.0).max(fy - (y + h - r));
            let sdf = (dx * dx + dy * dy).sqrt() - r;
            let ring = (half + 0.5 - sdf.abs()).clamp(0.0, 1.0);
            if ring > 0.001 {
                let a = (rgba[3] as f32 * ring) as u8;
                let off = ((py * iw + px) * 4) as usize;
                blend_pixel(&mut buf[off..off + 4], rgba[0], rgba[1], rgba[2], a);
            }
        }
    }
}

fn blit_cover_rounded(dst: &mut RgbaImage, src: &RgbaImage, x: i32, y: i32, size: u32, radius: f32) {
    let scaled = imageops::resize(src, size, size, imageops::FilterType::Lanczos3);
    let dw = dst.width() as i32;
    let dh = dst.height() as i32;
    let s = size as f32;
    let r = radius.min(s * 0.5);
    let dst_buf = dst.as_mut();
    let src_buf = scaled.as_raw();
    for sy in 0..size as i32 {
        let py = y + sy;
        if py < 0 || py >= dh {
            continue;
        }
        for sx in 0..size as i32 {
            let px = x + sx;
            if px < 0 || px >= dw {
                continue;
            }
            let fx = sx as f32 + 0.5;
            let fy = sy as f32 + 0.5;
            let dx = (r - fx).max(0.0).max(fx - (s - r));
            let dy = (r - fy).max(0.0).max(fy - (s - r));
            let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - r)).clamp(0.0, 1.0);
            if cov > 0.001 {
                let so = ((sy as u32 * size + sx as u32) * 4) as usize;
                let doff = ((py * dw + px) * 4) as usize;
                let a = (src_buf[so + 3] as f32 * cov) as u8;
                blend_pixel(&mut dst_buf[doff..doff + 4], src_buf[so], src_buf[so + 1], src_buf[so + 2], a);
            }
        }
    }
}

fn draw_cadenza_mark(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, accent: [u8; 3]) {
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let stroke = (r * 0.24).max(1.5);
    let half = stroke * 0.5;
    let x0 = ((cx - r - stroke - 2.0).floor() as i32).max(0);
    let y0 = ((cy - r - stroke - 2.0).floor() as i32).max(0);
    let x1 = ((cx + r + stroke + 2.0).ceil() as i32).min(iw);
    let y1 = ((cy + r + stroke + 2.0).ceil() as i32).min(ih);
    let buf = img.as_mut();
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dy = py as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx).to_degrees().rem_euclid(360.0);
            if ang <= 275.0 {
                let ring = (half + 0.6 - (dist - r).abs()).clamp(0.0, 1.0);
                if ring > 0.001 {
                    let off = ((py * iw + px) * 4) as usize;
                    blend_pixel(&mut buf[off..off + 4], accent[0], accent[1], accent[2], (255.0 * ring) as u8);
                }
            }
        }
    }
    let bar_w = (r * 0.22).max(1.6);
    for (ox, bh) in [(-0.36f32, 0.28f32), (0.0, 0.54), (0.36, 0.18)] {
        let bx = cx + ox * r - bar_w * 0.5;
        let by = cy - bh * r;
        fill_rounded_rect(img, bx, by, bar_w, bh * r * 2.0, bar_w * 0.5, [255, 255, 255, 245]);
    }
}

fn draw_background(img: &mut RgbaImage, bg_bmp: Option<&RgbaImage>, job: &ExportJob, t_sec: f32) {
    let w = img.width();
    let h = img.height();
    let dim_alpha = ((1.0 - job.brightness.clamp(0.25, 1.0) * 0.85) * 255.0).clamp(25.0, 210.0) as u8;

    match job.bg {
        ExportBg::Solid => {
            let mut c = [job.solid_rgb[0], job.solid_rgb[1], job.solid_rgb[2], 255];
            blend_pixel(&mut c, 7, 9, 14, dim_alpha);
            let px = Rgba(c);
            for p in img.pixels_mut() {
                *p = px;
            }
            return;
        }
        ExportBg::Studio | ExportBg::Flowing => {
            // Compute smooth blurred/gradient backgrounds at 1/4 resolution then upscale -> 16x faster!
            let sw = (w / 4).max(64);
            let sh = (h / 4).max(64);
            let mut small = RgbaImage::new(sw, sh);
            let swf = sw as f32;
            let shf = sh as f32;
            if job.bg == ExportBg::Studio {
                let cx = swf * 0.5 + (t_sec * 0.8).sin() * swf * 0.16;
                let cy = shf * 0.42 + (t_sec * 0.6).cos() * shf * 0.08;
                let rad = swf * 0.85;
                let acc = job.accent_rgb;
                let buf = small.as_mut();
                for y in 0..sh {
                    for x in 0..sw {
                        let dx = x as f32 - cx;
                        let dy = y as f32 - cy;
                        let g = (1.0 - (dx * dx + dy * dy).sqrt() / rad).clamp(0.0, 1.0);
                        let g = g * g * 0.44;
                        let off = ((y * sw + x) * 4) as usize;
                        buf[off] = (9.0 + acc[0] as f32 * g).min(255.0) as u8;
                        buf[off + 1] = (11.0 + acc[1] as f32 * g).min(255.0) as u8;
                        buf[off + 2] = (16.0 + acc[2] as f32 * g).min(255.0) as u8;
                        buf[off + 3] = 255;
                        blend_pixel(&mut buf[off..off + 4], 7, 9, 14, dim_alpha);
                    }
                }
            } else if let Some(src) = bg_bmp {
                let zoom = 1.48 + 0.07 * (t_sec * 1.0).sin();
                let dx = (t_sec * 0.85).sin() * 0.08;
                let dy = (t_sec * 0.68).cos() * 0.08;
                let src_w = src.width() as f32;
                let src_h = src.height() as f32;
                let src_aspect = src_w / src_h.max(1.0);
                let dst_aspect = swf / shf.max(1.0);
                let (ux_scale, uy_scale) = if src_aspect > dst_aspect {
                    (dst_aspect / src_aspect / zoom, 1.0 / zoom)
                } else {
                    (1.0 / zoom, src_aspect / dst_aspect / zoom)
                };
                let src_raw = src.as_raw();
                let sw_i = src.width() as i32;
                let sh_i = src.height() as i32;
                let buf = small.as_mut();
                let acc = job.accent_rgb;
                let acx = swf * (0.5 + (t_sec * 0.8).cos() * 0.24);
                let acy = shf * (0.45 + (t_sec * 0.65).sin() * 0.18);
                let arad = swf * 0.92;
                for y in 0..sh {
                    let ny = (y as f32 / shf - 0.5) * uy_scale + 0.5 + dy;
                    let sy = (ny * src_h).clamp(0.0, src_h - 1.001);
                    let sy0 = sy as i32;
                    let sy1 = (sy0 + 1).min(sh_i - 1);
                    let fy = sy - sy0 as f32;
                    for x in 0..sw {
                        let nx = (x as f32 / swf - 0.5) * ux_scale + 0.5 + dx;
                        let sx = (nx * src_w).clamp(0.0, src_w - 1.001);
                        let sx0 = sx as i32;
                        let sx1 = (sx0 + 1).min(sw_i - 1);
                        let fx = sx - sx0 as f32;
                        let o00 = ((sy0 * sw_i + sx0) * 4) as usize;
                        let o10 = ((sy0 * sw_i + sx1) * 4) as usize;
                        let o01 = ((sy1 * sw_i + sx0) * 4) as usize;
                        let o11 = ((sy1 * sw_i + sx1) * 4) as usize;
                        let mut rgb = [0.0f32; 3];
                        for c in 0..3 {
                            let top = src_raw[o00 + c] as f32 * (1.0 - fx) + src_raw[o10 + c] as f32 * fx;
                            let bot = src_raw[o01 + c] as f32 * (1.0 - fx) + src_raw[o11 + c] as f32 * fx;
                            rgb[c] = top * (1.0 - fy) + bot * fy;
                        }
                        let adx = x as f32 - acx;
                        let ady = y as f32 - acy;
                        let ag = (1.0 - (adx * adx + ady * ady).sqrt() / arad).clamp(0.0, 1.0);
                        let ag = ag * ag * 0.24;
                        let off = ((y * sw + x) * 4) as usize;
                        buf[off] = (rgb[0] * (1.0 - ag) + acc[0] as f32 * ag) as u8;
                        buf[off + 1] = (rgb[1] * (1.0 - ag) + acc[1] as f32 * ag) as u8;
                        buf[off + 2] = (rgb[2] * (1.0 - ag) + acc[2] as f32 * ag) as u8;
                        buf[off + 3] = 255;
                        blend_pixel(&mut buf[off..off + 4], 7, 9, 14, dim_alpha);
                    }
                }
            }
            let up = imageops::resize(&small, w, h, imageops::FilterType::Triangle);
            img.as_mut().copy_from_slice(up.as_raw());
            return;
        }
        ExportBg::Cover | ExportBg::CustomPhoto => {
            if let Some(src) = bg_bmp {
                let sw = src.width() as f32;
                let sh = src.height() as f32;
                let wf = w as f32;
                let hf = h as f32;
                let scale = (wf / sw.max(1.0)).max(hf / sh.max(1.0));
                let rw = (sw * scale).round().max(wf) as u32;
                let rh = (sh * scale).round().max(hf) as u32;
                let resized = imageops::resize(src, rw, rh, imageops::FilterType::Triangle);
                let ox = (rw - w) / 2;
                let oy = (rh - h) / 2;
                let src_raw = resized.as_raw();
                let dst_raw = img.as_mut();
                for y in 0..h {
                    let srow = (((y + oy) * rw + ox) * 4) as usize;
                    let drow = ((y * w) * 4) as usize;
                    dst_raw[drow..drow + (w * 4) as usize].copy_from_slice(&src_raw[srow..srow + (w * 4) as usize]);
                }
            } else {
                for p in img.pixels_mut() {
                    *p = Rgba([16, 20, 31, 255]);
                }
            }
            for px in img.as_mut().chunks_exact_mut(4) {
                blend_pixel(px, 7, 9, 14, dim_alpha);
            }
        }
    }
}

static EXPORT_INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/inter_bold.ttf");

fn make_export_font_system() -> FontSystem {
    let mut fs = FontSystem::new();
    fs.db_mut().load_font_data(EXPORT_INTER_BOLD.to_vec());
    fs
}

fn measure_text_height(font_system: &mut FontSystem, text: &str, size: f32, line_h: f32, max_w: f32, bold: bool) -> f32 {
    let mut buffer = Buffer::new(font_system, Metrics::new(size, line_h));
    buffer.set_size(Some(max_w), None);
    let attrs = Attrs::new()
        .family(Family::Name("Inter 24pt"))
        .weight(if bold { Weight::BOLD } else { Weight::MEDIUM })
        .letter_spacing(-0.03);
    buffer.set_text(text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(font_system, false);
    let count = buffer.layout_runs().count().max(1);
    count as f32 * line_h
}

fn smoothstep_f32(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

fn note_envelope_f32(start: f32, end: f32, now: f32, attack: f32, release: f32) -> f32 {
    if end <= start || now < start || now > end {
        return 0.0;
    }
    let p = (now - start) / (end - start);
    let a = if attack > 0.0 { p / attack } else { 1.0 };
    let r = if release > 0.0 { (1.0 - p) / release } else { 1.0 };
    smoothstep_f32(a.min(r).clamp(0.0, 1.0))
}

struct MappedWordSpan {
    start_byte: usize,
    end_byte: usize,
    letters: usize,
    start_sec: f32,
    end_sec: f32,
    hold: f32,
}

fn build_word_spans(line: &ExportLine) -> Vec<MappedWordSpan> {
    let raw: Vec<ExportWord> = if !line.words.is_empty() {
        line.words.clone()
    } else {
        let parts: Vec<&str> = line.text.split_whitespace().collect();
        if parts.is_empty() {
            Vec::new()
        } else {
            let weights: Vec<f32> = parts.iter().map(|p| p.chars().count().clamp(1, 40) as f32).collect();
            let total: f32 = weights.iter().sum::<f32>().max(1.0);
            let span = line.end_ms.saturating_sub(line.start_ms).clamp(400, 9000) as f32;
            let mut cur = line.start_ms as f32;
            parts
                .iter()
                .zip(weights)
                .map(|(p, w)| {
                    let d = span * (w / total);
                    let s = cur as u64;
                    cur += d;
                    ExportWord { text: (*p).to_string(), start_ms: s, end_ms: cur as u64 }
                })
                .collect()
        }
    };
    let mut out = Vec::with_capacity(raw.len());
    let mut cursor = 0usize;
    for w in &raw {
        let clean = w.text.trim();
        if clean.is_empty() {
            continue;
        }
        let s_byte = line.text[cursor..]
            .find(clean)
            .map(|o| cursor + o)
            .unwrap_or(cursor.min(line.text.len()));
        let e_byte = (s_byte + clean.len()).min(line.text.len());
        cursor = e_byte;
        let letters = line.text[s_byte..e_byte].chars().count().max(1);
        let s_sec = w.start_ms as f32 / 1000.0;
        let e_sec = (w.end_ms as f32 / 1000.0).max(s_sec + 0.05);
        let sec_per_char = (e_sec - s_sec) / letters as f32;
        let hold = smoothstep_f32((sec_per_char - 0.10) / (0.34 - 0.10));
        out.push(MappedWordSpan { start_byte: s_byte, end_byte: e_byte, letters, start_sec: s_sec, end_sec: e_sec, hold });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_wavy_karaoke_block(
    img: &mut RgbaImage,
    font_system: &mut FontSystem,
    swash: &mut SwashCache,
    line: &ExportLine,
    x: f32,
    y: f32,
    max_w: f32,
    size: f32,
    line_h: f32,
    song_ms: u64,
    unsung_alpha: u8,
) -> f32 {
    let mut buffer = Buffer::new(font_system, Metrics::new(size, line_h));
    buffer.set_size(Some(max_w), None);
    let attrs = Attrs::new()
        .family(Family::Name("Inter 24pt"))
        .weight(Weight::BOLD)
        .letter_spacing(-0.03);
    buffer.set_text(&line.text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(font_system, false);

    let spans = build_word_spans(line);
    let now_sec = song_ms as f32 / 1000.0;
    let runs_count = buffer.layout_runs().count().max(1);
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let buf = img.as_mut();
    let soft = 0.60f32;

    for run in buffer.layout_runs() {
        for glyph in run.glyphs.iter() {
            let phys = glyph.physical((x, y + run.line_y), 1.0);
            let Some(gimg) = swash.get_image_uncached(font_system, phys.cache_key) else {
                continue;
            };
            if gimg.placement.width == 0 || gimg.placement.height == 0 {
                continue;
            }
            // Locate which timed word & character index this glyph belongs to
            let mut alpha_base = unsung_alpha;
            let mut dy_wave = (0.094 * size).round() as i32;
            if let Some(w) = spans.iter().rev().find(|s| s.start_byte <= glyph.start) {
                let c_idx = if glyph.start >= w.end_byte {
                    w.letters.saturating_sub(1)
                } else {
                    line.text[w.start_byte..glyph.start].chars().count().min(w.letters.saturating_sub(1))
                };
                let c = c_idx as f32;
                let p = ((now_sec - w.start_sec) / (w.end_sec - w.start_sec).max(0.01)).clamp(0.0, 1.0);
                let head = -soft + p * (w.letters as f32 + 2.0 * soft);
                let lit = ((head + soft - c) / (2.0 * soft)).clamp(0.0, 1.0);
                let word_rise = (p / 0.85).clamp(0.0, 1.0);
                let letter_rise = ((head - c + 0.50) / 2.50).clamp(0.0, 1.0);
                let rise = smoothstep_f32(word_rise * 0.45 + letter_rise * 0.55);
                let swell_env = if w.hold > 0.0 {
                    w.hold * note_envelope_f32(w.start_sec, w.end_sec, now_sec, 0.20, 0.12)
                } else {
                    0.0
                };
                let swell = swell_env * smoothstep_f32((head - c + 0.35) / 1.40);
                let dy = 0.094 * size * (1.0 - rise) - 0.08 * size * swell;
                dy_wave = dy.round() as i32;
                alpha_base = (unsung_alpha as f32 + (255.0 - unsung_alpha as f32) * lit) as u8;
            }

            let gx0 = phys.x + gimg.placement.left;
            let gy0 = phys.y - gimg.placement.top + dy_wave;
            let gw = gimg.placement.width as i32;
            let gh = gimg.placement.height as i32;
            for cy in 0..gh {
                let py = gy0 + cy;
                if py < 0 || py >= ih {
                    continue;
                }
                for cx in 0..gw {
                    let px = gx0 + cx;
                    if px < 0 || px >= iw {
                        continue;
                    }
                    let cov = gimg.data[(cy * gw + cx) as usize];
                    if cov == 0 {
                        continue;
                    }
                    let a = ((cov as u32 * alpha_base as u32) / 255) as u8;
                    let off = ((py * iw + px) * 4) as usize;
                    blend_pixel(&mut buf[off..off + 4], 255, 255, 255, a);
                }
            }
        }
    }

    runs_count as f32 * line_h
}

#[allow(clippy::too_many_arguments)]
fn draw_text_block(
    img: &mut RgbaImage,
    font_system: &mut FontSystem,
    swash: &mut SwashCache,
    text: &str,
    x: f32,
    y: f32,
    max_w: f32,
    size: f32,
    line_h: f32,
    bold: bool,
    color: [u8; 4],
    sweep_frac: Option<f32>,
    unsung_alpha: u8,
) -> f32 {
    let mut buffer = Buffer::new(font_system, Metrics::new(size, line_h));
    buffer.set_size(Some(max_w), None);
    let attrs = Attrs::new()
        .family(Family::Name("Inter 24pt"))
        .weight(if bold { Weight::BOLD } else { Weight::MEDIUM })
        .letter_spacing(-0.03);
    buffer.set_text(text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(font_system, false);

    let runs_count = buffer.layout_runs().count().max(1);
    let iw = img.width() as i32;
    let ih = img.height() as i32;
    let buf = img.as_mut();

    for (run_idx, run) in buffer.layout_runs().enumerate() {
        let run_w = run.line_w.max(1.0);
        let row_fill = sweep_frac.map(|f| (f * runs_count as f32 - run_idx as f32).clamp(0.0, 1.0));
        for glyph in run.glyphs.iter() {
            let phys = glyph.physical((x, y + run.line_y), 1.0);
            let Some(gimg) = swash.get_image_uncached(font_system, phys.cache_key) else {
                continue;
            };
            if gimg.placement.width == 0 || gimg.placement.height == 0 {
                continue;
            }
            let (alpha_base, dy_wave) = if let Some(rf) = row_fill {
                let gx_frac = (glyph.x / run_w).clamp(0.0, 1.0);
                let edge = rf;
                let soft = 0.08f32;
                let lit = ((edge + soft - gx_frac) / (2.0 * soft)).clamp(0.0, 1.0);
                let a = (unsung_alpha as f32 + (color[3] as f32 - unsung_alpha as f32) * lit) as u8;
                // Gentle Cadenza desktop wave rise: unsung sits +0.09*size lower, smoothly rises to 0.0!
                let dy = 0.09 * size * (1.0 - lit * lit * (3.0 - 2.0 * lit));
                (a, dy.round() as i32)
            } else {
                (color[3], 0)
            };

            let gx0 = phys.x + gimg.placement.left;
            let gy0 = phys.y - gimg.placement.top + dy_wave;
            let gw = gimg.placement.width as i32;
            let gh = gimg.placement.height as i32;
            for cy in 0..gh {
                let py = gy0 + cy;
                if py < 0 || py >= ih {
                    continue;
                }
                for cx in 0..gw {
                    let px = gx0 + cx;
                    if px < 0 || px >= iw {
                        continue;
                    }
                    let cov = gimg.data[(cy * gw + cx) as usize];
                    if cov == 0 {
                        continue;
                    }
                    let a = ((cov as u32 * alpha_base as u32) / 255) as u8;
                    let off = ((py * iw + px) * 4) as usize;
                    blend_pixel(&mut buf[off..off + 4], color[0], color[1], color[2], a);
                }
            }
        }
    }

    runs_count as f32 * line_h
}

pub fn render_frame(
    job: &ExportJob,
    font_system: &mut FontSystem,
    swash: &mut SwashCache,
    cover_bmp: Option<&RgbaImage>,
    bg_bmp: Option<&RgbaImage>,
    t_sec: f32,
    song_ms: u64,
) -> RgbaImage {
    let w = job.width;
    let h = job.height;
    let wf = w as f32;
    let hf = h as f32;
    let sc = wf / 720.0;
    let mut img = RgbaImage::new(w, h);

    // 1. Background + brightness dim veil
    draw_background(&mut img, bg_bmp, job, t_sec);

    // 2. Measure lyrics first so LiquidCard hugs its content vertically & centers cleanly (1:1 with preview!)
    let (card_l, card_r, pad_x) = match job.style {
        ExportStyle::LiquidCard => (38.0 * sc, wf - 38.0 * sc, 78.0 * sc),
        ExportStyle::Cinematic | ExportStyle::Studio => (0.0, wf, 48.0 * sc),
    };
    let art_sz = (88.0 * sc).round() as u32;
    let max_text_w = (card_r - pad_x * 2.0).max(200.0);
    let n = job.lines.len();
    let line_fs = match n {
        0..=2 => 50.0,
        3 => 44.0,
        4 => 40.0,
        _ => 35.0,
    } * sc;
    let line_lh = line_fs * 1.24;
    let sub_fs = 22.0 * sc;
    let sub_lh = sub_fs * 1.25;
    let line_gap = match n {
        0..=3 => 34.0,
        4 => 28.0,
        _ => 22.0,
    } * sc;

    let mut total_h = 0.0f32;
    for (idx, l) in job.lines.iter().enumerate() {
        total_h += measure_text_height(font_system, &l.text, line_fs, line_lh, max_text_w, true);
        if let Some(sub) = &l.sub {
            total_h += measure_text_height(font_system, sub, sub_fs, sub_lh, max_text_w, false) + 6.0 * sc;
        }
        if idx + 1 < n {
            total_h += line_gap;
        }
    }

    let (card_t, card_b) = if job.style == ExportStyle::LiquidCard {
        let pad_v = 42.0 * sc;
        let hdr_gap = 36.0 * sc;
        let ftr_gap = 40.0 * sc;
        let ftr_h = 34.0 * sc;
        let wanted_h = (pad_v * 2.0 + art_sz as f32 + hdr_gap + total_h + ftr_gap + ftr_h)
            .clamp(300.0 * sc, hf - 88.0 * sc);
        let top = (hf - wanted_h) * 0.5;
        (top, top + wanted_h)
    } else {
        (0.0, hf)
    };

    if job.style == ExportStyle::LiquidCard {
        let card_a = if job.liquid_glass { 142 } else { 224 };
        let rim_a = if job.liquid_glass { 58 } else { 26 };
        fill_rounded_rect(&mut img, card_l, card_t, card_r - card_l, card_b - card_t, 44.0 * sc, [16, 20, 31, card_a]);
        stroke_rounded_rect(&mut img, card_l, card_t, card_r - card_l, card_b - card_t, 44.0 * sc, 2.0 * sc, [255, 255, 255, rim_a]);
    }

    // 3. Header: Album cover + Title & Artist
    let header_y = card_t + 42.0 * sc;
    if let Some(cov) = cover_bmp {
        blit_cover_rounded(&mut img, cov, pad_x.round() as i32, header_y.round() as i32, art_sz, 16.0 * sc);
    } else {
        fill_rounded_rect(&mut img, pad_x, header_y, art_sz as f32, art_sz as f32, 16.0 * sc, [job.accent_rgb[0], job.accent_rgb[1], job.accent_rgb[2], 70]);
    }
    let tx = pad_x + art_sz as f32 + 20.0 * sc;
    let title_w = (card_r - tx - 28.0 * sc).max(100.0);
    draw_text_block(&mut img, font_system, swash, &job.title, tx, header_y + 10.0 * sc, title_w, 28.0 * sc, 34.0 * sc, true, [255, 255, 255, 255], None, 255);
    draw_text_block(&mut img, font_system, swash, &job.artist, tx, header_y + 46.0 * sc, title_w, 21.0 * sc, 26.0 * sc, false, [240, 244, 252, 185], None, 185);

    // 4. Lyrics Block — centered cleanly inside card (1:1 with preview!)
    let area_top = header_y + art_sz as f32 + 34.0 * sc;
    let area_bottom = card_b - 86.0 * sc;
    let avail_h = (area_bottom - area_top).max(0.0);
    let mut cur_y = area_top + ((avail_h - total_h) * 0.5).max(0.0);

    for (idx, l) in job.lines.iter().enumerate() {
        let is_active = job.is_video && song_ms >= l.start_ms.saturating_sub(140) && song_ms <= l.end_ms + 280;
        let is_past = job.is_video && song_ms > l.end_ms + 280;
        let used = if job.is_video && is_active {
            draw_wavy_karaoke_block(
                &mut img,
                font_system,
                swash,
                l,
                pad_x,
                cur_y,
                max_text_w,
                line_fs,
                line_lh,
                song_ms,
                118,
            )
        } else {
            let col = if !job.is_video {
                [255, 255, 255, 255]
            } else if is_past {
                [248, 250, 252, 215]
            } else {
                [235, 240, 252, 118]
            };
            draw_text_block(
                &mut img,
                font_system,
                swash,
                &l.text,
                pad_x,
                cur_y,
                max_text_w,
                line_fs,
                line_lh,
                true,
                col,
                None,
                118,
            )
        };
        cur_y += used;
        if let Some(sub) = &l.sub {
            let sub_a = if !job.is_video || is_active { 205 } else { 115 };
            let sh = draw_text_block(
                &mut img,
                font_system,
                swash,
                sub,
                pad_x,
                cur_y + 4.0 * sc,
                max_text_w,
                sub_fs,
                sub_lh,
                false,
                [225, 232, 245, sub_a],
                None,
                sub_a,
            );
            cur_y += sh + 6.0 * sc;
        }
        if idx + 1 < n {
            cur_y += line_gap;
        }
    }

    // 5. Footer: Cadenza Mark + "Cadenza"
    let foot_y = card_b - 54.0 * sc;
    draw_cadenza_mark(&mut img, pad_x + 16.0 * sc, foot_y, 15.0 * sc, job.accent_rgb);
    draw_text_block(
        &mut img,
        font_system,
        swash,
        "Cadenza",
        pad_x + 42.0 * sc,
        foot_y - 14.0 * sc,
        240.0 * sc,
        23.0 * sc,
        28.0 * sc,
        true,
        [248, 250, 252, 224],
        None,
        224,
    );

    img
}

/// Renders a high-res Static PNG card (returns RGBA image ready for clipboard or PNG file save).
pub fn render_static_png(job: &ExportJob) -> RgbaImage {
    let mut font_system = make_export_font_system();
    let mut swash = SwashCache::new();
    let cover_bmp = load_image_from_url_or_path(&job.cover_url);
    let raw_bg = match job.bg {
        ExportBg::CustomPhoto => job.custom_bg_path.as_ref().and_then(|p| image::open(p).ok().map(|i| i.to_rgba8())),
        _ => cover_bmp.clone(),
    };
    let bg_bmp = match (job.bg, raw_bg) {
        (ExportBg::Flowing, Some(b)) => Some(fast_blur(&b, 64)),
        (_, b) => b,
    };
    let mid_ms = (job.start_ms + job.end_ms) / 2;
    render_frame(job, &mut font_system, &mut swash, cover_bmp.as_ref(), bg_bmp.as_ref(), 0.0, mid_ms)
}

/// Exports a Karaoke MP4 video using Windows Media Foundation (`IMFSinkWriter`) with synced song audio.
#[cfg(target_os = "windows")]
pub fn export_karaoke_mp4(job: &ExportJob, out_path: &Path, progress: Arc<AtomicU32>) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    progress.store(2, Ordering::Relaxed);
    let cover_bmp = load_image_from_url_or_path(&job.cover_url);
    let raw_bg = match job.bg {
        ExportBg::CustomPhoto => job.custom_bg_path.as_ref().and_then(|p| image::open(p).ok().map(|i| i.to_rgba8())),
        _ => cover_bmp.clone(),
    };
    let bg_bmp = match (job.bg, raw_bg) {
        (ExportBg::Flowing, Some(b)) => Some(fast_blur(&b, 64)),
        (_, b) => b,
    };

    let fps: u32 = 30;
    let duration_ms = job.end_ms.saturating_sub(job.start_ms).clamp(2000, 45_000);
    let total_frames = ((duration_ms * fps as u64) / 1000).max(1) as u32;
    let frame_dur_100ns: i64 = 10_000_000 / fps as i64;
    let w = job.width;
    let h = job.height;

    // Decode synced audio slice into 44.1kHz stereo i16 PCM if available
    let pcm_audio = job.audio_path.as_ref().and_then(|p| {
        decode_audio_slice_pcm(p, job.audio_start_ms, duration_ms)
    });

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(|e| format!("MFStartup failed: {e}"))?;

        let res = (|| -> Result<(), String> {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("MFCreateAttributes: {e}"))?;
            let attrs = attrs.unwrap();
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);

            let out_h = HSTRING::from(out_path.as_os_str());
            let writer = MFCreateSinkWriterFromURL(PCWSTR(out_h.as_ptr()), None, &attrs)
                .map_err(|e| format!("MFCreateSinkWriterFromURL: {e}"))?;

            // Output video stream: H.264
            let out_vtype = MFCreateMediaType().map_err(|e| format!("out_vtype: {e}"))?;
            out_vtype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.to_string())?;
            out_vtype.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(|e| e.to_string())?;
            out_vtype.SetUINT32(&MF_MT_AVG_BITRATE, if w >= 1080 { 6_000_000 } else { 3_500_000 }).map_err(|e| e.to_string())?;
            out_vtype.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| e.to_string())?;
            out_vtype.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64)).map_err(|e| e.to_string())?;
            out_vtype.SetUINT64(&MF_MT_FRAME_RATE, ((fps as u64) << 32) | 1u64).map_err(|e| e.to_string())?;
            out_vtype.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1u64).map_err(|e| e.to_string())?;
            let video_stream = writer.AddStream(&out_vtype).map_err(|e| format!("AddStream video: {e}"))?;

            // Input video stream: RGB32 (BGRA)
            let in_vtype = MFCreateMediaType().map_err(|e| format!("in_vtype: {e}"))?;
            in_vtype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.to_string())?;
            in_vtype.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| e.to_string())?;
            in_vtype.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| e.to_string())?;
            in_vtype.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | (h as u64)).map_err(|e| e.to_string())?;
            in_vtype.SetUINT64(&MF_MT_FRAME_RATE, ((fps as u64) << 32) | 1u64).map_err(|e| e.to_string())?;
            in_vtype.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1u64).map_err(|e| e.to_string())?;
            writer.SetInputMediaType(video_stream, &in_vtype, None).map_err(|e| format!("SetInputMediaType video: {e}"))?;

            // Optional AAC audio stream from decoded PCM
            let audio_stream = if let Some((sr, ch, _)) = &pcm_audio {
                let out_atype = MFCreateMediaType().map_err(|e| e.to_string())?;
                out_atype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| e.to_string())?;
                out_atype.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).map_err(|e| e.to_string())?;
                out_atype.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(|e| e.to_string())?;
                out_atype.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, *sr).map_err(|e| e.to_string())?;
                out_atype.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, *ch).map_err(|e| e.to_string())?;
                out_atype.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000).map_err(|e| e.to_string())?;
                if let Ok(stream_idx) = writer.AddStream(&out_atype) {
                    let in_atype = MFCreateMediaType().map_err(|e| e.to_string())?;
                    in_atype.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| e.to_string())?;
                    in_atype.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(|e| e.to_string())?;
                    in_atype.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(|e| e.to_string())?;
                    in_atype.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, *sr).map_err(|e| e.to_string())?;
                    in_atype.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, *ch).map_err(|e| e.to_string())?;
                    in_atype.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, (*ch) * 2).map_err(|e| e.to_string())?;
                    in_atype.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, (*sr) * (*ch) * 2).map_err(|e| e.to_string())?;
                    if writer.SetInputMediaType(stream_idx, &in_atype, None).is_ok() {
                        Some(stream_idx)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            writer.BeginWriting().map_err(|e| format!("BeginWriting: {e}"))?;

            let stride = (w * 4) as usize;
            let frame_bytes = (w * h * 4) as u32;
            let batch_size = std::thread::available_parallelism().map(|n| n.get().clamp(2, 8)).unwrap_or(4);
            let mut fi = 0u32;
            while fi < total_frames {
                let end_fi = (fi + batch_size as u32).min(total_frames);
                let indices: Vec<u32> = (fi..end_fi).collect();
                // Render frame batch in parallel across CPU cores!
                let rendered: Vec<(u32, RgbaImage)> = std::thread::scope(|s| {
                    let mut handles = Vec::with_capacity(indices.len());
                    for f_idx in indices {
                        let cov_ref = cover_bmp.as_ref();
                        let bg_ref = bg_bmp.as_ref();
                        handles.push(s.spawn(move || {
                            let mut fs = make_export_font_system();
                            let mut sw = SwashCache::new();
                            let t_sec = f_idx as f32 / fps as f32;
                            let song_ms = job.start_ms + ((f_idx as u64 * 1000) / fps as u64);
                            let frame = render_frame(job, &mut fs, &mut sw, cov_ref, bg_ref, t_sec, song_ms);
                            (f_idx, frame)
                        }));
                    }
                    handles.into_iter().map(|h| h.join().unwrap()).collect()
                });

                for (f_idx, frame) in rendered {
                    let raw = frame.as_raw();
                    let mbuf = MFCreateMemoryBuffer(frame_bytes).map_err(|e| e.to_string())?;
                    let mut dst_ptr: *mut u8 = std::ptr::null_mut();
                    mbuf.Lock(&mut dst_ptr, None, None).map_err(|e| e.to_string())?;
                    let dst = std::slice::from_raw_parts_mut(dst_ptr, frame_bytes as usize);
                    for y in 0..h as usize {
                        let src_row = &raw[y * stride..(y + 1) * stride];
                        let dst_row = &mut dst[(h as usize - 1 - y) * stride..(h as usize - y) * stride];
                        for x in 0..w as usize {
                            let o = x * 4;
                            dst_row[o] = src_row[o + 2];
                            dst_row[o + 1] = src_row[o + 1];
                            dst_row[o + 2] = src_row[o];
                            dst_row[o + 3] = 255;
                        }
                    }
                    mbuf.Unlock().map_err(|e| e.to_string())?;
                    mbuf.SetCurrentLength(frame_bytes).map_err(|e| e.to_string())?;

                    let sample = MFCreateSample().map_err(|e| e.to_string())?;
                    sample.AddBuffer(&mbuf).map_err(|e| e.to_string())?;
                    sample.SetSampleTime(f_idx as i64 * frame_dur_100ns).map_err(|e| e.to_string())?;
                    sample.SetSampleDuration(frame_dur_100ns).map_err(|e| e.to_string())?;
                    writer.WriteSample(video_stream, &sample).map_err(|e| format!("WriteSample video: {e}"))?;
                }
                let pct = 6 + ((end_fi as u64 * 82) / total_frames as u64) as u32;
                progress.store(pct.min(88), Ordering::Relaxed);
                fi = end_fi;
            }

            // Write synced PCM audio chunks to AAC encoder
            if let (Some(a_stream), Some((sr, ch, samples))) = (audio_stream, &pcm_audio) {
                progress.store(92, Ordering::Relaxed);
                let chunk_frames = (*sr as usize / 10).max(1024);
                let chunk_samples = chunk_frames * (*ch as usize);
                let mut written_frames: u64 = 0;
                for chunk in samples.chunks(chunk_samples) {
                    let byte_len = (chunk.len() * 2) as u32;
                    let mbuf = MFCreateMemoryBuffer(byte_len).map_err(|e| e.to_string())?;
                    let mut dst_ptr: *mut u8 = std::ptr::null_mut();
                    mbuf.Lock(&mut dst_ptr, None, None).map_err(|e| e.to_string())?;
                    let dst = std::slice::from_raw_parts_mut(dst_ptr, byte_len as usize);
                    for (i, &s) in chunk.iter().enumerate() {
                        let b = s.to_le_bytes();
                        dst[i * 2] = b[0];
                        dst[i * 2 + 1] = b[1];
                    }
                    mbuf.Unlock().map_err(|e| e.to_string())?;
                    mbuf.SetCurrentLength(byte_len).map_err(|e| e.to_string())?;

                    let frames_here = (chunk.len() / (*ch as usize)) as u64;
                    let pts_100ns = (written_frames * 10_000_000 / *sr as u64) as i64;
                    let dur_100ns = (frames_here * 10_000_000 / *sr as u64) as i64;
                    written_frames += frames_here;

                    let sample = MFCreateSample().map_err(|e| e.to_string())?;
                    sample.AddBuffer(&mbuf).map_err(|e| e.to_string())?;
                    sample.SetSampleTime(pts_100ns).map_err(|e| e.to_string())?;
                    sample.SetSampleDuration(dur_100ns).map_err(|e| e.to_string())?;
                    let _ = writer.WriteSample(a_stream, &sample);
                }
            }

            writer.Finalize().map_err(|e| format!("Finalize: {e}"))?;
            progress.store(100, Ordering::Relaxed);
            Ok(())
        })();

        let _ = MFShutdown();
        CoUninitialize();
        res
    }
}

#[cfg(not(target_os = "windows"))]
pub fn export_karaoke_mp4(_job: &ExportJob, _out_path: &Path, progress: Arc<AtomicU32>) -> Result<(), String> {
    progress.store(100, Ordering::Relaxed);
    Err("MP4 export is currently supported on Windows".to_string())
}

/// Decodes `[start_ms .. start_ms + duration_ms]` into 44.1kHz stereo i16 PCM using Cadenza's symphonia decoder.
#[cfg(target_os = "windows")]
fn decode_audio_slice_pcm(path: &Path, start_ms: u64, duration_ms: u64) -> Option<(u32, u32, Vec<i16>)> {
    let sr = 44_100u32;
    let samples = crate::audio::decode::decode_slice_i16(
        path,
        start_ms as f64 / 1000.0,
        duration_ms as f64 / 1000.0,
        sr,
    )?;
    Some((sr, 2, samples))
}
