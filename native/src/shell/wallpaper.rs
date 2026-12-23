// Custom workspace wallpapers supporting static images (PNG, JPG, WebP), animated GIFs, and MP4 video loops (up to 30s).

use crate::gfx::{Backdrop, Color, Gpu, ImageId, Rect, Renderer, Scene};
use crate::video::FrameSlot;
use cadenza_core::library::AppSettings;
use image::AnimationDecoder;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_STATIC_DIM: u32 = 1600;
const MAX_GIF_DIM: u32 = 960;
const MAX_GIF_FRAMES: usize = 120;
const MAX_MP4_SECS: f64 = 30.5;
const MAX_MP4_DIM: u32 = 1280;

struct DecodedWallpaper {
    path: String,
    width: u32,
    height: u32,
    frames: Vec<(Vec<u8>, f32)>,
}

struct UploadedFrame {
    id: ImageId,
    delay_secs: f32,
}

struct VideoLoop {
    stop: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
    slot: Arc<Mutex<FrameSlot>>,
    dims: Arc<Mutex<(u32, u32)>>,
    texture: Option<ImageId>,
    tex_dims: (u32, u32),
}

impl VideoLoop {
    fn start(path: PathBuf, wake: crate::shell::Wake) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let visible = Arc::new(AtomicBool::new(true));
        let slot = Arc::new(Mutex::new(FrameSlot::default()));
        let dims = Arc::new(Mutex::new((0u32, 0u32)));
        let (stop_t, vis_t, slot_t, dims_t) = (stop.clone(), visible.clone(), slot.clone(), dims.clone());
        let _ = std::thread::Builder::new()
            .name("cadenza-wp-video".into())
            .spawn(move || {
                #[cfg(target_os = "windows")]
                run_mf_mp4_loop(&path, &stop_t, &vis_t, &slot_t, &dims_t, &wake);
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = (&path, &stop_t, &vis_t, &slot_t, &dims_t, &wake);
                }
            });
        Self {
            stop,
            visible,
            slot,
            dims,
            texture: None,
            tex_dims: (0, 0),
        }
    }

    fn set_visible(&self, on: bool) {
        self.visible.store(on, Ordering::Relaxed);
    }

    fn upload(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> Option<(ImageId, u32, u32)> {
        let (w, h) = self.dims.lock().ok().map(|g| *g).unwrap_or((0, 0));
        if w == 0 || h == 0 {
            return self.texture.map(|id| (id, self.tex_dims.0, self.tex_dims.1));
        }
        let frame = self.slot.lock().ok().and_then(|mut s| s.take_ready());
        if let Some(rgba) = frame {
            if rgba.len() == (w as usize) * (h as usize) * 4 {
                if self.tex_dims != (w, h) {
                    if let Some(old) = self.texture.take() {
                        renderer.remove_image(old);
                    }
                    self.texture = Some(renderer.upload_image_premul(gpu, w, h, &rgba));
                    self.tex_dims = (w, h);
                } else if let Some(id) = self.texture {
                    renderer.update_image_premul(gpu, id, w, h, &rgba);
                } else {
                    self.texture = Some(renderer.upload_image_premul(gpu, w, h, &rgba));
                    self.tex_dims = (w, h);
                }
            }
            if let Ok(mut s) = self.slot.lock() {
                s.recycle(rgba);
            }
        }
        self.texture.map(|id| (id, self.tex_dims.0, self.tex_dims.1))
    }

    fn dispose(mut self, renderer: &mut Renderer) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.slot.lock() {
            s.clear();
        }
        if let Some(id) = self.texture.take() {
            renderer.remove_image(id);
        }
    }
}

impl Drop for VideoLoop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct WallpaperState {
    loaded_path: Option<String>,
    pending_path: Option<String>,
    decode_rx: Option<Receiver<Option<DecodedWallpaper>>>,
    pick_rx: Option<Receiver<Option<PathBuf>>>,
    pub picked_path: Option<String>,
    pub pick_error: Option<String>,
    frames: Vec<UploadedFrame>,
    video: Option<VideoLoop>,
    video_tex: Option<ImageId>,
    width: u32,
    height: u32,
    total_dur: f32,
}

impl WallpaperState {
    pub fn pick_file(&mut self, wake: crate::shell::Wake) {
        if self.pick_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pick_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now(
                "Choose wallpaper (Images, GIF, or MP4 up to 30s)",
                "Wallpapers",
                &["png", "jpg", "jpeg", "webp", "gif", "mp4"],
            );
            let _ = tx.send(picked);
            wake();
        });
    }

    pub fn sync_resources(
        &mut self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        settings: &AppSettings,
        wake: &crate::shell::Wake,
        visible: bool,
    ) {
        if let Some(rx) = &self.pick_rx {
            if let Ok(picked) = rx.try_recv() {
                self.pick_rx = None;
                if let Some(path) = picked {
                    if is_mp4(&path) {
                        if let Some(secs) = mp4_duration_secs(&path) {
                            if secs > MAX_MP4_SECS {
                                self.pick_error = Some(format!(
                                    "MP4 wallpapers must be 30 seconds or shorter ({:.0}s selected).",
                                    secs.round()
                                ));
                                return;
                            }
                        }
                    }
                    self.picked_path = Some(path.to_string_lossy().to_string());
                }
            }
        }

        if let Some(rx) = &self.decode_rx {
            if let Ok(decoded) = rx.try_recv() {
                self.decode_rx = None;
                self.pending_path = None;
                self.clear_gpu(renderer);
                if let Some(wp) = decoded {
                    self.width = wp.width;
                    self.height = wp.height;
                    self.loaded_path = Some(wp.path);
                    let mut total = 0.0f32;
                    for (rgba, delay) in wp.frames {
                        let id = renderer.upload_image_premul(gpu, wp.width, wp.height, &rgba);
                        total += delay;
                        self.frames.push(UploadedFrame { id, delay_secs: delay });
                    }
                    self.total_dur = total.max(0.05);
                }
            }
        }

        if let Some(v) = self.video.as_mut() {
            v.set_visible(visible);
            if let Some((id, w, h)) = v.upload(gpu, renderer) {
                self.video_tex = Some(id);
                self.width = w;
                self.height = h;
            }
        }

        let desired = super::settings_prefs::pref_str(settings, &["appearance", "wallpaperPath"], "").trim().to_string();
        if desired.is_empty() {
            if !self.frames.is_empty() || self.video.is_some() || self.loaded_path.is_some() {
                self.clear_gpu(renderer);
                self.loaded_path = None;
            }
            return;
        }
        if self.loaded_path.as_deref() == Some(desired.as_str()) || self.pending_path.as_deref() == Some(desired.as_str()) {
            return;
        }

        let path = PathBuf::from(&desired);
        if is_mp4(&path) {
            self.clear_gpu(renderer);
            if let Some(secs) = mp4_duration_secs(&path) {
                if secs > MAX_MP4_SECS {
                    self.loaded_path = Some(desired);
                    return;
                }
            }
            let player = VideoLoop::start(path, wake.clone());
            player.set_visible(visible);
            self.video = Some(player);
            self.loaded_path = Some(desired);
            return;
        }

        self.pending_path = Some(desired.clone());
        let (tx, rx) = mpsc::channel();
        self.decode_rx = Some(rx);
        let wake_cb = wake.clone();
        std::thread::spawn(move || {
            let res = decode_wallpaper(Path::new(&desired));
            let _ = tx.send(res);
            wake_cb();
        });
    }

    pub fn is_active(&self) -> bool {
        !self.frames.is_empty() || self.video_tex.is_some()
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1 || self.video.is_some()
    }

    pub fn next_frame_delay(&self) -> Option<Duration> {
        if self.video.is_some() {
            return Some(Duration::from_millis(33));
        }
        if self.frames.len() <= 1 {
            return None;
        }
        let min_d = self.frames.iter().map(|f| f.delay_secs).fold(0.05f32, f32::min).clamp(0.02, 0.12);
        Some(Duration::from_secs_f32(min_d))
    }

    pub fn draw(&self, scene: &mut Scene, rect: Rect, time: f32, opacity: f32, blur: f32) {
        if opacity <= 0.005 || self.width == 0 || self.height == 0 {
            return;
        }
        let img_id = if let Some(vtex) = self.video_tex {
            vtex
        } else if self.frames.is_empty() {
            return;
        } else if self.frames.len() == 1 {
            self.frames[0].id
        } else {
            let mut t = time.rem_euclid(self.total_dur);
            let mut picked = self.frames[0].id;
            for f in &self.frames {
                if t <= f.delay_secs {
                    picked = f.id;
                    break;
                }
                t -= f.delay_secs;
            }
            picked
        };

        // Cover-fit UV so wallpaper fills the workspace cleanly with zero stretching
        let img_aspect = self.width as f32 / self.height as f32;
        let rect_aspect = rect.w / rect.h.max(1.0);
        let uv = if img_aspect > rect_aspect {
            let keep = rect_aspect / img_aspect;
            let pad = (1.0 - keep) * 0.5;
            [pad, 0.0, 1.0 - pad, 1.0]
        } else {
            let keep = img_aspect / rect_aspect;
            let pad = (1.0 - keep) * 0.5;
            [0.0, pad, 1.0, 1.0 - pad]
        };

        scene.image_uv(img_id, rect, uv, 0.0, opacity.clamp(0.05, 1.0));
        if blur > 0.5 {
            scene.backdrop(Backdrop::blur(rect, blur.clamp(0.0, 40.0)).saturation(1.08));
        }
        // Subtle dark readability veil so text and cards remain crisp
        let dim = (1.0 - opacity * 0.55).clamp(0.18, 0.72);
        scene.fill(rect, 0.0, Color::hex(0x0b0e16).with_alpha(dim * 0.45));
    }

    fn clear_gpu(&mut self, renderer: &mut Renderer) {
        for f in self.frames.drain(..) {
            renderer.remove_image(f.id);
        }
        if let Some(v) = self.video.take() {
            v.dispose(renderer);
        }
        self.video_tex = None;
        self.width = 0;
        self.height = 0;
        self.total_dur = 0.0;
    }
}

#[cfg(target_os = "windows")]
fn run_mf_mp4_loop(
    path: &Path,
    stop: &AtomicBool,
    visible: &AtomicBool,
    slot: &Mutex<FrameSlot>,
    dims: &Mutex<(u32, u32)>,
    wake: &crate::shell::Wake,
) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaType, IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromURL, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32,
        MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
        MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION, MFSTARTUP_LITE,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    unsafe {
        let com_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let com_init = com_hr.is_ok();
        if com_hr.is_err() && com_hr != RPC_E_CHANGED_MODE {
            crate::diag::log("wallpaper mp4: COM init failed");
            return;
        }
        if MFStartup(MF_VERSION, MFSTARTUP_LITE).is_err() {
            if com_init {
                CoUninitialize();
            }
            crate::diag::log("wallpaper mp4: MFStartup failed");
            return;
        }

        let open_reader = || -> Option<(IMFSourceReader, u32, u32, i32)> {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).ok()?;
            let attrs = attrs?;
            let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
            let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs).ok()?;
            let out_type: IMFMediaType = MFCreateMediaType().ok()?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &out_type)
                .ok()?;
            let actual = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .ok()?;
            let packed = actual.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let w = (packed >> 32) as u32;
            let h = (packed & 0xffff_ffff) as u32;
            if w == 0 || h == 0 {
                return None;
            }
            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or((w * 4) as i32);
            Some((reader, w, h, stride))
        };

        let mut work_buf: Vec<u8> = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            let Some((reader, src_w, src_h, stride)) = open_reader() else {
                crate::diag::log(&format!("wallpaper mp4: couldn't open {}", path.display()));
                break;
            };
            let (dst_w, dst_h) = fit_dims(src_w, src_h, MAX_MP4_DIM);
            if let Ok(mut d) = dims.lock() {
                *d = (dst_w, dst_h);
            }
            let mut loop_start: Option<(Instant, i64)> = None;
            let mut got_any_frame = false;

            while !stop.load(Ordering::Relaxed) {
                if !visible.load(Ordering::Relaxed) {
                    loop_start = None;
                    std::thread::sleep(Duration::from_millis(80));
                    continue;
                }
                let mut flags = 0u32;
                let mut ts_100ns = 0i64;
                let mut sample = None;
                let hr = reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts_100ns),
                    Some(&mut sample),
                );
                if hr.is_err() || (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
                    break;
                }
                let Some(sample) = sample else { continue };
                let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
                let mut ptr = std::ptr::null_mut();
                let mut cur_len = 0u32;
                if buf.Lock(&mut ptr, None, Some(&mut cur_len)).is_err() {
                    continue;
                }
                let raw = std::slice::from_raw_parts(ptr, cur_len as usize);
                bgra_to_rgba_scaled(raw, src_w, src_h, stride, dst_w, dst_h, &mut work_buf);
                let _ = buf.Unlock();

                if let Ok(mut s) = slot.lock() {
                    s.publish(&mut work_buf);
                }
                got_any_frame = true;
                wake();

                // Pace playback to the video's native frame timestamps
                let (origin_t, origin_ts) = *loop_start.get_or_insert((Instant::now(), ts_100ns));
                let target_secs = ((ts_100ns - origin_ts).max(0) as f64) / 10_000_000.0;
                let elapsed = origin_t.elapsed().as_secs_f64();
                if target_secs > elapsed + 0.002 {
                    let wait = (target_secs - elapsed).min(0.25);
                    std::thread::sleep(Duration::from_secs_f64(wait));
                }
            }
            if !got_any_frame {
                break;
            }
        }

        let _ = MFShutdown();
        if com_init {
            CoUninitialize();
        }
    }
}

#[cfg(target_os = "windows")]
fn bgra_to_rgba_scaled(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst_w: u32,
    dst_h: u32,
    out: &mut Vec<u8>,
) {
    let needed = (dst_w as usize) * (dst_h as usize) * 4;
    if out.len() != needed {
        out.resize(needed, 255);
    }
    let abs_stride = stride.unsigned_abs() as usize;
    let bottom_up = stride < 0;
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    if abs_stride < sw * 4 || src.len() < abs_stride * sh {
        return;
    }
    for dy in 0..dh {
        let sy_logical = (dy * sh) / dh;
        let sy = if bottom_up { sh - 1 - sy_logical } else { sy_logical };
        let row_off = sy * abs_stride;
        let dst_row = dy * dw * 4;
        for dx in 0..dw {
            let sx = (dx * sw) / dw;
            let sp = row_off + sx * 4;
            let dp = dst_row + dx * 4;
            out[dp] = src[sp + 2];
            out[dp + 1] = src[sp + 1];
            out[dp + 2] = src[sp];
            out[dp + 3] = 255;
        }
    }
}

fn is_mp4(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("m4v"))
}

// Lightweight ISO BMFF parser reading moov -> mvhd to enforce the 30-second MP4 wallpaper limit
fn mp4_duration_secs(path: &Path) -> Option<f64> {
    let mut file = File::open(path).ok()?;
    let mut data = Vec::new();
    let len = file.metadata().ok()?.len();
    if len <= 4 * 1024 * 1024 {
        file.read_to_end(&mut data).ok()?;
        return find_mvhd_duration(&data);
    }
    let mut head = vec![0u8; 512 * 1024];
    let n = file.read(&mut head).ok()?;
    if let Some(d) = find_mvhd_duration(&head[..n]) {
        return Some(d);
    }
    use std::io::{Seek, SeekFrom};
    let tail_len = (512 * 1024).min(len) as usize;
    file.seek(SeekFrom::End(-(tail_len as i64))).ok()?;
    let mut tail = vec![0u8; tail_len];
    let n2 = file.read(&mut tail).ok()?;
    find_mvhd_duration(&tail[..n2])
}

fn find_mvhd_duration(bytes: &[u8]) -> Option<f64> {
    let needle = b"mvhd";
    let mut i = 4usize;
    while i + 28 < bytes.len() {
        if &bytes[i..i + 4] == needle {
            let version = bytes[i + 4];
            if version == 0 && i + 24 <= bytes.len() {
                let timescale = u32::from_be_bytes(bytes[i + 16..i + 20].try_into().ok()?);
                let duration = u32::from_be_bytes(bytes[i + 20..i + 24].try_into().ok()?);
                if timescale > 0 {
                    return Some(duration as f64 / timescale as f64);
                }
            } else if version == 1 && i + 36 <= bytes.len() {
                let timescale = u32::from_be_bytes(bytes[i + 24..i + 28].try_into().ok()?);
                let duration = u64::from_be_bytes(bytes[i + 28..i + 36].try_into().ok()?);
                if timescale > 0 {
                    return Some(duration as f64 / timescale as f64);
                }
            }
        }
        i += 1;
    }
    None
}

fn decode_wallpaper(path: &Path) -> Option<DecodedWallpaper> {
    let path_str = path.to_string_lossy().to_string();
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));

    if is_gif {
        if let Ok(file) = File::open(path) {
            if let Ok(decoder) = image::codecs::gif::GifDecoder::new(BufReader::new(file)) {
                let mut out_frames = Vec::new();
                let mut out_w = 0u32;
                let mut out_h = 0u32;
                for frame_res in decoder.into_frames().take(MAX_GIF_FRAMES) {
                    let Ok(frame) = frame_res else { break };
                    let (num, den) = frame.delay().numer_denom_ms();
                    let delay_ms = if den == 0 { 66.0 } else { (num as f32 / den as f32).max(20.0) };
                    let mut buf = frame.into_buffer();
                    let (w, h) = buf.dimensions();
                    let (tw, th) = fit_dims(w, h, MAX_GIF_DIM);
                    if tw != w || th != h {
                        buf = image::imageops::resize(&buf, tw, th, image::imageops::FilterType::Triangle);
                    }
                    if out_w == 0 {
                        out_w = tw;
                        out_h = th;
                    } else if tw != out_w || th != out_h {
                        buf = image::imageops::resize(&buf, out_w, out_h, image::imageops::FilterType::Triangle);
                    }
                    let mut rgba = buf.into_raw();
                    premultiply(&mut rgba);
                    out_frames.push((rgba, (delay_ms / 1000.0).clamp(0.02, 2.0)));
                }
                if !out_frames.is_empty() && out_w > 0 && out_h > 0 {
                    return Some(DecodedWallpaper {
                        path: path_str,
                        width: out_w,
                        height: out_h,
                        frames: out_frames,
                    });
                }
            }
        }
    }

    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let (tw, th) = fit_dims(w, h, MAX_STATIC_DIM);
    let resized = if tw != w || th != h {
        image::imageops::resize(&img, tw, th, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    let mut rgba = resized.into_raw();
    premultiply(&mut rgba);
    Some(DecodedWallpaper {
        path: path_str,
        width: tw,
        height: th,
        frames: vec![(rgba, 1.0)],
    })
}

fn fit_dims(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    if w <= max_dim && h <= max_dim {
        return (w.max(1), h.max(1));
    }
    if w >= h {
        let nh = ((h as f64 * max_dim as f64) / w as f64).round().max(1.0) as u32;
        (max_dim, nh)
    } else {
        let nw = ((w as f64 * max_dim as f64) / h as f64).round().max(1.0) as u32;
        (nw, max_dim)
    }
}

fn premultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
}
