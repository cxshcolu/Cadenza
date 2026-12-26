#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RadialGradientBrush,
    ID2D1RenderTarget, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT,
    D2D1_ARC_SIZE_LARGE, D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_IMMEDIATELY, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{AddFontMemResourceEx, ValidateRect};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
};
use windows::Win32::System::SystemInformation::{
    GetNativeSystemInfo, PROCESSOR_ARCHITECTURE_AMD64, PROCESSOR_ARCHITECTURE_ARM64, SYSTEM_INFO,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetCursor, SetTimer, ShowWindow, TranslateMessage, CREATESTRUCTW, CS_HREDRAW,
    CS_VREDRAW, HTCAPTION, IDC_ARROW, IDC_HAND, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_MINIMIZE,
    SW_SHOW, WM_APP, WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_PAINT, WM_TIMER, WNDCLASSW, WS_MINIMIZEBOX, WS_POPUP,
    WS_VISIBLE,
};

const WIN_W: i32 = 540;
const WIN_H: i32 = 380;
const WM_UPDATE_STATE: u32 = WM_APP + 1;
const TIMER_ANIM: usize = 1;
const CREATE_NO_WINDOW: u32 = 0x08000000;

const GITHUB_API_LATEST: &str = "https://api.github.com/repos/cxshcolu/Cadenza/releases/latest";
const UNINSTALL_REG_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Cadenza";

// Bundled Inter fonts from Cadenza Desktop for razor-sharp, identical typography
const INTER_BOLD: &[u8] = include_bytes!("../../native/assets/fonts/inter_bold.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../native/assets/fonts/inter_semibold.ttf");

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

const C_BG: D2D1_COLOR_F = rgba(9, 11, 16, 1.0);
const C_CARD: D2D1_COLOR_F = rgba(19, 23, 33, 0.78);
const C_BORDER: D2D1_COLOR_F = rgba(255, 255, 255, 0.09);
const C_ACCENT: D2D1_COLOR_F = rgba(245, 166, 35, 1.0);
const C_DANGER: D2D1_COLOR_F = rgba(232, 76, 88, 1.0);
const C_TEXT: D2D1_COLOR_F = rgba(246, 248, 252, 1.0);
const C_DARK: D2D1_COLOR_F = rgba(11, 13, 18, 1.0);

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn ease_out_cubic(x: f32) -> f32 {
    let x = clamp01(x);
    1.0 - (1.0 - x).powi(3)
}

#[derive(Clone, PartialEq, Eq)]
enum Mode {
    FreshInstall,
    AlreadyInstalled,
    Working,
    DoneInstalled,
    DoneUninstalled,
    Error,
}

#[derive(Clone)]
struct UiState {
    mode: Mode,
    is_64bit: bool,
    desktop_shortcut: bool,
    title: String,
    subtitle: String,
    progress: f32,
    pending_self_delete: bool,
}

#[derive(Clone, Copy)]
struct HitRect {
    id: u32,
    rect: D2D_RECT_F,
}

const HIT_MINIMIZE: u32 = 10;
const HIT_CLOSE: u32 = 11;
const HIT_PRIMARY: u32 = 1;
const HIT_SECONDARY: u32 = 2;
const HIT_TOGGLE: u32 = 3;

struct GfxResources {
    d2d: ID2D1Factory,
    rt: ID2D1RenderTarget,
    _hwnd_rt: ID2D1HwndRenderTarget,
    _dwrite: IDWriteFactory,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    round_stroke: ID2D1StrokeStyle,
}

struct AnimState {
    started: Instant,
    last_tick: Instant,
    hover_id: u32,
    pressed_id: u32,
    h_primary: f32,
    h_secondary: f32,
    h_min: f32,
    h_close: f32,
    toggle_t: f32,
    disp_progress: f32,
    mode_fade: f32,
    last_mode: Mode,
}

struct AppCtx {
    state: Arc<Mutex<UiState>>,
    hits: Vec<HitRect>,
    gfx: Option<GfxResources>,
    anim: AnimState,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn is_64bit_os() -> bool {
    let mut info = SYSTEM_INFO::default();
    unsafe { GetNativeSystemInfo(&mut info) };
    let arch = unsafe { info.Anonymous.Anonymous.wProcessorArchitecture };
    arch == PROCESSOR_ARCHITECTURE_AMD64 || arch == PROCESSOR_ARCHITECTURE_ARM64
}

fn appdata_cadenza_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\AppData\Roaming"));
    base.join("Cadenza")
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Cadenza.lnk"),
    )
}

fn desktop_shortcut_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(home).join("Desktop").join("Cadenza.lnk"))
}

fn is_installed() -> bool {
    appdata_cadenza_dir().join("Cadenza.exe").exists()
}

fn load_embedded_fonts() {
    unsafe {
        let mut n1 = 0u32;
        let mut n2 = 0u32;
        let _ = AddFontMemResourceEx(INTER_BOLD.as_ptr() as *const _, INTER_BOLD.len() as u32, None, &mut n1);
        let _ = AddFontMemResourceEx(INTER_SEMIBOLD.as_ptr() as *const _, INTER_SEMIBOLD.len() as u32, None, &mut n2);
    }
}

fn main() {
    load_embedded_fonts();
    let auto_update = std::env::args().any(|a| a == "--update");
    let is_64 = is_64bit_os();
    let installed = is_installed();
    let init_mode = if auto_update {
        Mode::Working
    } else if installed {
        Mode::AlreadyInstalled
    } else {
        Mode::FreshInstall
    };

    let initial = UiState {
        mode: init_mode.clone(),
        is_64bit: is_64,
        desktop_shortcut: true,
        title: if auto_update { "Updating Cadenza".into() } else { "Cadenza".into() },
        subtitle: if auto_update {
            "Checking for the latest release…".into()
        } else if installed {
            "Cadenza is already installed on this PC.".into()
        } else {
            "Built for the way you listen.".into()
        },
        progress: if auto_update { 0.06 } else { 0.0 },
        pending_self_delete: false,
    };

    let shared = Arc::new(Mutex::new(initial));
    let now = Instant::now();
    let ctx = Box::new(AppCtx {
        state: shared.clone(),
        hits: Vec::new(),
        gfx: None,
        anim: AnimState {
            started: now,
            last_tick: now,
            hover_id: 0,
            pressed_id: 0,
            h_primary: 0.0,
            h_secondary: 0.0,
            h_min: 0.0,
            h_close: 0.0,
            toggle_t: 1.0,
            disp_progress: 0.0,
            mode_fade: 0.0,
            last_mode: init_mode,
        },
    });
    let ctx_ptr = Box::into_raw(ctx);

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let cls_name = w!("CadenzaInstallerD2D");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            hIcon: LoadIconW(hinst, PCWSTR(1 as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cls_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let x = (sx - WIN_W) / 2;
        let y = (sy - WIN_H) / 2;

        let hwnd = CreateWindowExW(
            Default::default(),
            cls_name,
            w!("Cadenza Setup"),
            WS_POPUP | WS_MINIMIZEBOX | WS_VISIBLE,
            x,
            y,
            WIN_W,
            WIN_H,
            None,
            None,
            hinst,
            Some(ctx_ptr as *const _),
        )
        .expect("failed to create installer window");

        // Windows 11 native rounded corners + subtle OS drop shadow
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
        let margins = MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetTimer(hwnd, TIMER_ANIM, 16, None);
        if auto_update {
            start_install_thread(hwnd, shared.clone());
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let self_del = shared.lock().map(|s| s.pending_self_delete).unwrap_or(false);
        if self_del {
            schedule_dir_cleanup(&appdata_cadenza_dir());
        }
    }
}

fn schedule_dir_cleanup(dir: &Path) {
    let dir_str = dir.to_string_lossy();
    let script = format!("ping 127.0.0.1 -n 2 >nul & rmdir /S /Q \"{}\"", dir_str);
    let _ = Command::new("cmd")
        .args(["/C", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn get_ctx(hwnd: HWND) -> Option<&'static mut AppCtx> {
    unsafe {
        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
        ) as *mut AppCtx;
        if ptr.is_null() { None } else { Some(&mut *ptr) }
    }
}

fn init_gfx(hwnd: HWND) -> Option<GfxResources> {
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: (rc.right - rc.left).max(1) as u32,
                height: (rc.bottom - rc.top).max(1) as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
        };
        let hwnd_rt = d2d.CreateHwndRenderTarget(&rt_props, &hwnd_props).ok()?;
        let rt: ID2D1RenderTarget = hwnd_rt.cast().ok()?;
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let make_fmt = |family: PCWSTR, weight, size: f32, align| -> Option<IDWriteTextFormat> {
            let f = dwrite
                .CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-US"))
                .ok()?;
            let _ = f.SetTextAlignment(align);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            Some(f)
        };

        let family = w!("Inter");
        let fmt_title = make_fmt(family, DWRITE_FONT_WEIGHT_BOLD, 28.0, DWRITE_TEXT_ALIGNMENT_CENTER)?;
        let fmt_sub = make_fmt(family, DWRITE_FONT_WEIGHT_NORMAL, 13.5, DWRITE_TEXT_ALIGNMENT_CENTER)?;
        let fmt_btn = make_fmt(family, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.5, DWRITE_TEXT_ALIGNMENT_CENTER)?;
        let fmt_small = make_fmt(family, DWRITE_FONT_WEIGHT_NORMAL, 13.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;

        let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        let round_stroke = d2d.CreateStrokeStyle(&stroke_props, None).ok()?;

        Some(GfxResources { d2d, rt, _hwnd_rt: hwnd_rt, _dwrite: dwrite, fmt_title, fmt_sub, fmt_btn, fmt_small, round_stroke })
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            unsafe {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                    cs.lpCreateParams as _,
                );
            }
            if let Some(ctx) = get_ctx(hwnd) {
                ctx.gfx = init_gfx(hwnd);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER => {
            if let Some(ctx) = get_ctx(hwnd) {
                render_frame(hwnd, ctx);
            }
            LRESULT(0)
        }
        WM_UPDATE_STATE => LRESULT(0),
        WM_PAINT => {
            if let Some(ctx) = get_ctx(hwnd) {
                render_frame(hwnd, ctx);
            }
            unsafe { let _ = ValidateRect(hwnd, None); }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(ctx) = get_ctx(hwnd) {
                let (x, y) = to_dips(ctx, lparam);
                let hit = ctx.hits.iter().find(|h| pt_in_rect(x, y, h.rect)).map(|h| h.id).unwrap_or(0);
                ctx.anim.hover_id = hit;
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, if hit != 0 { IDC_HAND } else { IDC_ARROW }) {
                        SetCursor(cur);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some(ctx) = get_ctx(hwnd) {
                let (x, y) = to_dips(ctx, lparam);
                let hit = ctx.hits.iter().find(|h| pt_in_rect(x, y, h.rect)).map(|h| h.id).unwrap_or(0);
                if hit != 0 {
                    ctx.anim.pressed_id = hit;
                } else {
                    // Drag frameless window anywhere outside buttons
                    unsafe {
                        let _ = ReleaseCapture();
                        SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(ctx) = get_ctx(hwnd) {
                let (x, y) = to_dips(ctx, lparam);
                let hit = ctx.hits.iter().find(|h| pt_in_rect(x, y, h.rect)).map(|h| h.id).unwrap_or(0);
                let pressed = ctx.anim.pressed_id;
                ctx.anim.pressed_id = 0;
                if hit != 0 && hit == pressed {
                    handle_click(hwnd, ctx, hit);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn to_dips(ctx: &AppCtx, lparam: LPARAM) -> (f32, f32) {
    let px = (lparam.0 & 0xFFFF) as i16 as f32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    if let Some(g) = ctx.gfx.as_ref() {
        let mut dx = 96.0f32;
        let mut dy = 96.0f32;
        unsafe { g.rt.GetDpi(&mut dx, &mut dy) };
        if dx > 0.0 && dy > 0.0 {
            return (px * 96.0 / dx, py * 96.0 / dy);
        }
    }
    (px, py)
}

fn pt_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn handle_click(hwnd: HWND, ctx: &mut AppCtx, hit: u32) {
    if hit == HIT_CLOSE {
        unsafe { PostQuitMessage(0) };
        return;
    }
    if hit == HIT_MINIMIZE {
        unsafe { let _ = ShowWindow(hwnd, SW_MINIMIZE); }
        return;
    }

    let mode = ctx.state.lock().map(|s| s.mode.clone()).unwrap_or(Mode::Error);
    match mode {
        Mode::FreshInstall => {
            if hit == HIT_TOGGLE {
                if let Ok(mut s) = ctx.state.lock() {
                    s.desktop_shortcut = !s.desktop_shortcut;
                }
            } else if hit == HIT_PRIMARY {
                start_install_thread(hwnd, ctx.state.clone());
            }
        }
        Mode::AlreadyInstalled => {
            if hit == HIT_PRIMARY {
                start_install_thread(hwnd, ctx.state.clone());
            } else if hit == HIT_SECONDARY {
                start_uninstall_thread(hwnd, ctx.state.clone());
            }
        }
        Mode::DoneInstalled => {
            if hit == HIT_PRIMARY {
                let exe = appdata_cadenza_dir().join("Cadenza.exe");
                let _ = Command::new(exe).spawn();
                unsafe { PostQuitMessage(0) };
            } else if hit == HIT_SECONDARY {
                unsafe { PostQuitMessage(0) };
            }
        }
        Mode::DoneUninstalled | Mode::Error => {
            if hit == HIT_PRIMARY {
                unsafe { PostQuitMessage(0) };
            }
        }
        Mode::Working => {}
    }
}

// ---------------------------------------------------------------------------
// Direct2D 60fps Hardware-Accelerated Renderer
// ---------------------------------------------------------------------------
fn render_frame(hwnd: HWND, ctx: &mut AppCtx) {
    let snap = match ctx.state.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };

    if ctx.gfx.is_none() {
        ctx.gfx = init_gfx(hwnd);
    }
    let Some(g) = ctx.gfx.as_ref() else { return };

    // Advance 60fps smooth spring/exponential animations
    let now = Instant::now();
    let dt = (now - ctx.anim.last_tick).as_secs_f32().clamp(0.001, 0.05);
    ctx.anim.last_tick = now;
    let t = (now - ctx.anim.started).as_secs_f32();
    let k = 1.0 - (-dt * 14.0).exp();

    if ctx.anim.last_mode != snap.mode {
        ctx.anim.last_mode = snap.mode.clone();
        ctx.anim.mode_fade = 0.0;
    }
    ctx.anim.mode_fade = (ctx.anim.mode_fade + dt * 3.4).min(1.0);
    ctx.anim.h_primary = lerp(ctx.anim.h_primary, if ctx.anim.hover_id == HIT_PRIMARY { 1.0 } else { 0.0 }, k);
    ctx.anim.h_secondary = lerp(ctx.anim.h_secondary, if ctx.anim.hover_id == HIT_SECONDARY { 1.0 } else { 0.0 }, k);
    ctx.anim.h_min = lerp(ctx.anim.h_min, if ctx.anim.hover_id == HIT_MINIMIZE { 1.0 } else { 0.0 }, k);
    ctx.anim.h_close = lerp(ctx.anim.h_close, if ctx.anim.hover_id == HIT_CLOSE { 1.0 } else { 0.0 }, k);
    ctx.anim.toggle_t = lerp(ctx.anim.toggle_t, if snap.desktop_shortcut { 1.0 } else { 0.0 }, k);
    ctx.anim.disp_progress = lerp(ctx.anim.disp_progress, snap.progress, 1.0 - (-dt * 8.0).exp());

    let intro_t = ease_out_cubic(t / 0.55);
    let fade = ease_out_cubic(ctx.anim.mode_fade);
    let w = WIN_W as f32;
    let h = WIN_H as f32;

    ctx.hits.clear();

    unsafe {
        g.rt.BeginDraw();
        g.rt.Clear(Some(&C_BG));

        // 1. Living Ambient Aurora Glows (warm amber + soft midnight indigo)
        let ax = w * 0.50 + (t * 0.65).sin() * 56.0;
        let ay = 98.0 + (t * 0.45).cos() * 18.0;
        if let Ok(glow1) = make_radial_glow(&g.rt, ax, ay, 240.0, rgba(245, 166, 35, 0.22 * intro_t)) {
            g.rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &glow1);
        }
        let bx = w * 0.84 + (t * 0.4).cos() * 34.0;
        let by = h * 0.82 + (t * 0.5).sin() * 24.0;
        if let Ok(glow2) = make_radial_glow(&g.rt, bx, by, 210.0, rgba(72, 92, 220, 0.14 * intro_t)) {
            g.rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &glow2);
        }

        // 2. Subtle Micro Dot-Grid (Cadenza studio signature)
        if let Ok(dot_br) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.045), None) {
            let mut y = 18.0;
            while y < h {
                let mut x = 18.0;
                while x < w {
                    g.rt.FillEllipse(
                        &D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: 1.0, radiusY: 1.0 },
                        &dot_br,
                    );
                    x += 24.0;
                }
                y += 24.0;
            }
        }

        // 3. Outer subtle liquid-glass window rim
        if let Ok(rim_br) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.11), None) {
            g.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: 0.5, top: 0.5, right: w - 0.5, bottom: h - 0.5 },
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                &rim_br,
                1.0,
                None,
            );
        }

        // 4. Minimalist Top-Right Controls (Minimize + Close ONLY, no system titlebar!)
        let min_r = D2D_RECT_F { left: w - 82.0, top: 14.0, right: w - 50.0, bottom: 46.0 };
        let cls_r = D2D_RECT_F { left: w - 44.0, top: 14.0, right: w - 12.0, bottom: 46.0 };
        ctx.hits.push(HitRect { id: HIT_MINIMIZE, rect: min_r });
        ctx.hits.push(HitRect { id: HIT_CLOSE, rect: cls_r });

        if let Ok(br) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.05 + 0.10 * ctx.anim.h_min), None) {
            g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: min_r, radiusX: 9.0, radiusY: 9.0 }, &br);
        }
        if let Ok(br) = g.rt.CreateSolidColorBrush(&rgba(232, 76, 88, 0.10 * (1.0 - ctx.anim.h_close) + 0.85 * ctx.anim.h_close), None) {
            let bg_col = if ctx.anim.h_close > 0.02 {
                rgba(232, 76, 88, 0.85 * ctx.anim.h_close)
            } else {
                rgba(255, 255, 255, 0.05)
            };
            drop(br);
            if let Ok(br2) = g.rt.CreateSolidColorBrush(&bg_col, None) {
                g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cls_r, radiusX: 9.0, radiusY: 9.0 }, &br2);
            }
        }
        if let Ok(ic_br) = g.rt.CreateSolidColorBrush(&rgba(245, 247, 252, 0.72 + 0.28 * ctx.anim.h_min), None) {
            let cy = (min_r.top + min_r.bottom) * 0.5;
            g.rt.DrawLine(D2D_POINT_2F { x: min_r.left + 10.5, y: cy }, D2D_POINT_2F { x: min_r.right - 10.5, y: cy }, &ic_br, 1.7, &g.round_stroke);
        }
        if let Ok(ic_br) = g.rt.CreateSolidColorBrush(&rgba(245, 247, 252, 0.75 + 0.25 * ctx.anim.h_close), None) {
            let cx = (cls_r.left + cls_r.right) * 0.5;
            let cy = (cls_r.top + cls_r.bottom) * 0.5;
            let d = 4.6;
            g.rt.DrawLine(D2D_POINT_2F { x: cx - d, y: cy - d }, D2D_POINT_2F { x: cx + d, y: cy + d }, &ic_br, 1.7, &g.round_stroke);
            g.rt.DrawLine(D2D_POINT_2F { x: cx + d, y: cy - d }, D2D_POINT_2F { x: cx - d, y: cy + d }, &ic_br, 1.7, &g.round_stroke);
        }

        // 5. Authentic cadenza.svg Logo Badge (centered hero with gentle breathing + equalizer animation)
        let slide_y = (1.0 - intro_t) * 18.0;
        let logo_cx = w * 0.5;
        let logo_cy = 96.0 + slide_y + (t * 1.6).sin() * 2.2;
        draw_cadenza_svg_badge(g, logo_cx, logo_cy, 72.0, t, snap.mode == Mode::Working, intro_t);

        // 6. Crisp Inter Typography (Title + Subtitle)
        draw_dwrite_text(
            g,
            &g.fmt_title,
            &snap.title,
            D2D_RECT_F { left: 32.0, top: 146.0 + slide_y, right: w - 32.0, bottom: 184.0 + slide_y },
            rgba(246, 248, 252, intro_t),
        );
        draw_dwrite_text(
            g,
            &g.fmt_sub,
            &snap.subtitle,
            D2D_RECT_F { left: 36.0, top: 184.0 + slide_y, right: w - 36.0, bottom: 214.0 + slide_y },
            rgba(160, 170, 192, intro_t * fade),
        );

        // 7. Interactive Footer Area per Mode
        let m_y = (1.0 - fade) * 12.0;
        match snap.mode {
            Mode::FreshInstall => {
                // Sleek glass card with sliding iOS-style toggle for Desktop shortcut
                let row_r = D2D_RECT_F { left: 42.0, top: 232.0 + m_y, right: w - 42.0, bottom: 278.0 + m_y };
                ctx.hits.push(HitRect { id: HIT_TOGGLE, rect: row_r });
                fill_glass_card(g, row_r, 12.0, fade);
                draw_dwrite_text(
                    g,
                    &g.fmt_small,
                    "Create Desktop shortcut",
                    D2D_RECT_F { left: row_r.left + 16.0, top: row_r.top, right: row_r.right - 72.0, bottom: row_r.bottom },
                    rgba(235, 240, 248, fade),
                );
                draw_toggle_switch(g, row_r.right - 56.0, (row_r.top + row_r.bottom) * 0.5, ctx.anim.toggle_t, fade);

                let btn_r = D2D_RECT_F { left: 42.0, top: 298.0 + m_y, right: w - 42.0, bottom: 348.0 + m_y };
                ctx.hits.push(HitRect { id: HIT_PRIMARY, rect: btn_r });
                draw_primary_button(g, btn_r, "Install Cadenza", ctx.anim.h_primary, ctx.anim.pressed_id == HIT_PRIMARY, fade);
            }
            Mode::AlreadyInstalled => {
                let mid = w * 0.5;
                let btn_re = D2D_RECT_F { left: 42.0, top: 290.0 + m_y, right: mid - 8.0, bottom: 342.0 + m_y };
                let btn_un = D2D_RECT_F { left: mid + 8.0, top: 290.0 + m_y, right: w - 42.0, bottom: 342.0 + m_y };
                ctx.hits.push(HitRect { id: HIT_PRIMARY, rect: btn_re });
                ctx.hits.push(HitRect { id: HIT_SECONDARY, rect: btn_un });
                draw_primary_button(g, btn_re, "Reinstall", ctx.anim.h_primary, ctx.anim.pressed_id == HIT_PRIMARY, fade);
                draw_danger_button(g, btn_un, "Uninstall", ctx.anim.h_secondary, ctx.anim.pressed_id == HIT_SECONDARY, fade);
            }
            Mode::Working => {
                // Smooth animated progress track with gliding shimmer highlight
                let track = D2D_RECT_F { left: 56.0, top: 256.0 + m_y, right: w - 56.0, bottom: 268.0 + m_y };
                fill_glass_card(g, track, 6.0, fade);
                let pct = clamp01(ctx.anim.disp_progress);
                let fill_w = (track.right - track.left) * pct;
                if fill_w > 4.0 {
                    let fr = D2D_RECT_F { left: track.left, top: track.top, right: track.left + fill_w, bottom: track.bottom };
                    if let Ok(br) = g.rt.CreateSolidColorBrush(&rgba(245, 166, 35, fade), None) {
                        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fr, radiusX: 6.0, radiusY: 6.0 }, &br);
                    }
                    // Gliding specular highlight inside progress bar
                    let shim_x = track.left + ((t * 1.15) % 1.4 - 0.2) * (track.right - track.left);
                    if shim_x > fr.left && shim_x < fr.right {
                        if let Ok(sh_br) = make_radial_glow(&g.rt, shim_x, (fr.top + fr.bottom) * 0.5, 42.0, rgba(255, 255, 255, 0.55 * fade)) {
                            g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fr, radiusX: 6.0, radiusY: 6.0 }, &sh_br);
                        }
                    }
                }
                let pct_txt = format!("{}%", (pct * 100.0).round() as i32);
                draw_dwrite_text(
                    g,
                    &g.fmt_sub,
                    &pct_txt,
                    D2D_RECT_F { left: 56.0, top: 278.0 + m_y, right: w - 56.0, bottom: 306.0 + m_y },
                    rgba(245, 166, 35, 0.9 * fade),
                );
            }
            Mode::DoneInstalled => {
                let mid = w * 0.5;
                let btn_go = D2D_RECT_F { left: 42.0, top: 290.0 + m_y, right: mid + 46.0, bottom: 342.0 + m_y };
                let btn_cl = D2D_RECT_F { left: mid + 60.0, top: 290.0 + m_y, right: w - 42.0, bottom: 342.0 + m_y };
                ctx.hits.push(HitRect { id: HIT_PRIMARY, rect: btn_go });
                ctx.hits.push(HitRect { id: HIT_SECONDARY, rect: btn_cl });
                draw_primary_button(g, btn_go, "Launch Cadenza", ctx.anim.h_primary, ctx.anim.pressed_id == HIT_PRIMARY, fade);
                draw_secondary_button(g, btn_cl, "Close", ctx.anim.h_secondary, ctx.anim.pressed_id == HIT_SECONDARY, fade);
            }
            Mode::DoneUninstalled | Mode::Error => {
                let btn_cl = D2D_RECT_F { left: 42.0, top: 290.0 + m_y, right: w - 42.0, bottom: 342.0 + m_y };
                ctx.hits.push(HitRect { id: HIT_PRIMARY, rect: btn_cl });
                draw_secondary_button(g, btn_cl, "Close", ctx.anim.h_primary, ctx.anim.pressed_id == HIT_PRIMARY, fade);
            }
        }

        let _ = g.rt.EndDraw(None, None);
    }
}

/// Renders the exact `native/assets/icons/cadenza.svg` geometry (open 270° resonance arc + 3 asymmetric rounded bars)
unsafe fn draw_cadenza_svg_badge(g: &GfxResources, cx: f32, cy: f32, size: f32, t: f32, active: bool, alpha: f32) {
    let half = size * 0.5;
    let badge = D2D_RECT_F { left: cx - half, top: cy - half, right: cx + half, bottom: cy + half };

    // Glass squircle container
    if let Ok(bg) = g.rt.CreateSolidColorBrush(&rgba(14, 17, 25, 0.92 * alpha), None) {
        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: badge, radiusX: 18.0, radiusY: 18.0 }, &bg);
    }
    if let Ok(rim) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.14 * alpha), None) {
        g.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: badge, radiusX: 18.0, radiusY: 18.0 }, &rim, 1.2, None);
    }

    // Scale from cadenza.svg 24x24 viewBox -> inner icon size
    let icon_size = size * 0.64;
    let s = icon_size / 24.0;
    let ox = cx - icon_size * 0.5;
    let oy = cy - icon_size * 0.5;
    let sw = 2.15 * s;

    // 1. Open 270-degree resonance arc: M 12 3.25 A 8.75 8.75 0 1 0 20.75 12
    if let Ok(geo) = g.d2d.CreatePathGeometry() {
        if let Ok(sink) = geo.Open() {
            let p_start = D2D_POINT_2F { x: ox + 12.0 * s, y: oy + 3.25 * s };
            let p_end = D2D_POINT_2F { x: ox + 20.75 * s, y: oy + 12.0 * s };
            sink.BeginFigure(p_start, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p_end,
                size: D2D_SIZE_F { width: 8.75 * s, height: 8.75 * s },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_LARGE,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            if let Ok(arc_br) = g.rt.CreateSolidColorBrush(&rgba(245, 166, 35, alpha), None) {
                g.rt.DrawGeometry(&geo, &arc_br, sw, &g.round_stroke);
            }
        }
    }

    // 2. Three asymmetric waveform bars: (8.5, 9.6..14.4), (12.0, 7.2..16.8), (15.5, 10.6..13.4)
    if let Ok(bar_br) = g.rt.CreateSolidColorBrush(&rgba(248, 250, 252, alpha), None) {
        let bars: [(f32, f32, f32, f32); 3] = [
            (8.5, 2.4, 0.0, 1.0),
            (12.0, 4.8, 1.7, 1.25),
            (15.5, 1.4, 3.3, 0.9),
        ];
        for (bx, base_half, phase, amp_mul) in bars {
            let pulse = if active {
                1.0 + 0.35 * amp_mul * (t * 7.5 + phase).sin()
            } else {
                1.0 + 0.10 * (t * 2.4 + phase).sin()
            };
            let hh = (base_half * pulse).clamp(1.2, 5.2);
            let x = ox + bx * s;
            let y1 = oy + (12.0 - hh) * s;
            let y2 = oy + (12.0 + hh) * s;
            g.rt.DrawLine(D2D_POINT_2F { x, y: y1 }, D2D_POINT_2F { x, y: y2 }, &bar_br, sw, &g.round_stroke);
        }
    }
}

unsafe fn make_radial_glow(rt: &ID2D1RenderTarget, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) -> windows::core::Result<ID2D1RadialGradientBrush> {
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: col },
        D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: col.r, g: col.g, b: col.b, a: 0.0 } },
    ];
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    rt.CreateRadialGradientBrush(
        &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: D2D_POINT_2F { x: cx, y: cy },
            gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
            radiusX: r,
            radiusY: r,
        },
        None,
        &coll,
    )
}

unsafe fn fill_glass_card(g: &GfxResources, r: D2D_RECT_F, rad: f32, alpha: f32) {
    if let Ok(bg) = g.rt.CreateSolidColorBrush(&D2D1_COLOR_F { a: C_CARD.a * alpha, ..C_CARD }, None) {
        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &bg);
    }
    if let Ok(bd) = g.rt.CreateSolidColorBrush(&D2D1_COLOR_F { a: C_BORDER.a * alpha, ..C_BORDER }, None) {
        g.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &bd, 1.0, None);
    }
}

unsafe fn draw_toggle_switch(g: &GfxResources, left: f32, cy: f32, t: f32, alpha: f32) {
    let tw = 40.0;
    let th = 22.0;
    let tr = D2D_RECT_F { left, top: cy - th * 0.5, right: left + tw, bottom: cy + th * 0.5 };
    let track_col = D2D1_COLOR_F {
        r: lerp(0.18, C_ACCENT.r, t),
        g: lerp(0.20, C_ACCENT.g, t),
        b: lerp(0.26, C_ACCENT.b, t),
        a: alpha,
    };
    if let Ok(br) = g.rt.CreateSolidColorBrush(&track_col, None) {
        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr, radiusX: 11.0, radiusY: 11.0 }, &br);
    }
    let kx = left + 11.0 + t * (tw - 22.0);
    if let Ok(kb) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, alpha), None) {
        g.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: kx, y: cy }, radiusX: 8.2, radiusY: 8.2 }, &kb);
    }
}

fn inset_rect(r: D2D_RECT_F, d: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: r.left + d, top: r.top + d, right: r.right - d, bottom: r.bottom - d }
}

unsafe fn draw_primary_button(g: &GfxResources, r: D2D_RECT_F, label: &str, hov: f32, pressed: bool, alpha: f32) {
    let r = if pressed { inset_rect(r, 1.5) } else { r };
    let col = D2D1_COLOR_F {
        r: lerp(C_ACCENT.r, 1.0, 0.16 * hov),
        g: lerp(C_ACCENT.g, 0.78, 0.18 * hov),
        b: lerp(C_ACCENT.b, 0.34, 0.18 * hov),
        a: alpha,
    };
    if let Ok(br) = g.rt.CreateSolidColorBrush(&col, None) {
        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 13.0, radiusY: 13.0 }, &br);
    }
    draw_dwrite_text(g, &g.fmt_btn, label, r, D2D1_COLOR_F { a: alpha, ..C_DARK });
}

unsafe fn draw_danger_button(g: &GfxResources, r: D2D_RECT_F, label: &str, hov: f32, pressed: bool, alpha: f32) {
    let r = if pressed { inset_rect(r, 1.5) } else { r };
    let col = D2D1_COLOR_F {
        r: C_DANGER.r,
        g: C_DANGER.g,
        b: C_DANGER.b,
        a: (0.16 + 0.72 * hov) * alpha,
    };
    if let Ok(br) = g.rt.CreateSolidColorBrush(&col, None) {
        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 13.0, radiusY: 13.0 }, &br);
    }
    if let Ok(bd) = g.rt.CreateSolidColorBrush(&rgba(232, 76, 88, (0.45 + 0.45 * hov) * alpha), None) {
        g.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 13.0, radiusY: 13.0 }, &bd, 1.1, None);
    }
    draw_dwrite_text(g, &g.fmt_btn, label, r, D2D1_COLOR_F { a: alpha, ..C_TEXT });
}

unsafe fn draw_secondary_button(g: &GfxResources, r: D2D_RECT_F, label: &str, hov: f32, pressed: bool, alpha: f32) {
    let r = if pressed { inset_rect(r, 1.5) } else { r };
    if let Ok(br) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, (0.07 + 0.08 * hov) * alpha), None) {
        g.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 13.0, radiusY: 13.0 }, &br);
    }
    if let Ok(bd) = g.rt.CreateSolidColorBrush(&rgba(255, 255, 255, (0.12 + 0.12 * hov) * alpha), None) {
        g.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 13.0, radiusY: 13.0 }, &bd, 1.0, None);
    }
    draw_dwrite_text(g, &g.fmt_btn, label, r, D2D1_COLOR_F { a: alpha, ..C_TEXT });
}

unsafe fn draw_dwrite_text(g: &GfxResources, fmt: &IDWriteTextFormat, text: &str, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
    if let Ok(br) = g.rt.CreateSolidColorBrush(&color, None) {
        let wide: Vec<u16> = OsStr::new(text).encode_wide().collect();
        g.rt.DrawText(&wide, fmt, &rect, &br, windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
    }
}

fn push_state(_hwnd_raw: isize, state: &Arc<Mutex<UiState>>, f: impl FnOnce(&mut UiState)) {
    if let Ok(mut s) = state.lock() {
        f(&mut s);
    }
}

// ---------------------------------------------------------------------------
// Install & Uninstall Workers
// ---------------------------------------------------------------------------
fn start_install_thread(hwnd: HWND, state: Arc<Mutex<UiState>>) {
    let hwnd_raw = hwnd.0 as isize;
    let (is_64, desktop_sc) = state.lock().map(|s| (s.is_64bit, s.desktop_shortcut)).unwrap_or((true, true));
    push_state(hwnd_raw, &state, |s| {
        s.mode = Mode::Working;
        s.title = "Installing Cadenza".into();
        s.subtitle = "Checking for the latest release…".into();
        s.progress = 0.08;
    });

    thread::spawn(move || {
        match run_install(hwnd_raw, &state, is_64, desktop_sc) {
            Ok(version) => {
                push_state(hwnd_raw, &state, |s| {
                    s.mode = Mode::DoneInstalled;
                    s.title = format!("Cadenza {} is ready", version);
                    s.subtitle = "Everything is set up and ready to play.".into();
                    s.progress = 1.0;
                });
            }
            Err(err) => {
                push_state(hwnd_raw, &state, |s| {
                    s.mode = Mode::Error;
                    s.title = "Installation failed".into();
                    s.subtitle = err;
                });
            }
        }
    });
}

fn run_install(hwnd_raw: isize, state: &Arc<Mutex<UiState>>, is_64: bool, desktop_sc: bool) -> Result<String, String> {
    let json_bytes = winhttp_download_bytes(GITHUB_API_LATEST)?;
    let release: serde_json::Value = serde_json::from_slice(&json_bytes).map_err(|e| format!("Invalid GitHub response: {e}"))?;
    let tag = release.get("tag_name").and_then(|v| v.as_str()).unwrap_or("latest").to_string();
    let assets = release.get("assets").and_then(|v| v.as_array()).ok_or("No release assets found on GitHub.")?;

    let (_, download_url) = pick_release_asset(assets, is_64)
        .ok_or_else(|| format!("No matching Windows release found in {}.", tag))?;

    push_state(hwnd_raw, state, |s| {
        s.title = format!("Downloading Cadenza {}", tag);
        s.subtitle = "Preparing download…".into();
        s.progress = 0.14;
    });

    let dir = appdata_cadenza_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create install folder: {e}"))?;
    let _ = Command::new("taskkill").args(["/IM", "Cadenza.exe", "/F"]).creation_flags(CREATE_NO_WINDOW).output();
    thread::sleep(std::time::Duration::from_millis(250));

    let temp_exe = dir.join("Cadenza.exe.downloading");
    let final_exe = dir.join("Cadenza.exe");

    winhttp_download_to_file(&download_url, &temp_exe, |done, total| {
        let frac = if total > 0 { done as f32 / total as f32 } else { 0.5 };
        push_state(hwnd_raw, state, |s| {
            s.progress = 0.14 + 0.74 * frac.clamp(0.0, 1.0);
            if total > 0 {
                s.subtitle = format!("{:.1} MB / {:.1} MB", done as f64 / 1_048_576.0, total as f64 / 1_048_576.0);
            }
        });
    })?;

    if final_exe.exists() {
        let _ = fs::remove_file(&final_exe);
    }
    fs::rename(&temp_exe, &final_exe).map_err(|e| format!("Could not finalize Cadenza.exe: {e}"))?;

    push_state(hwnd_raw, state, |s| {
        s.title = "Finishing up…".into();
        s.subtitle = "Creating shortcuts".into();
        s.progress = 0.94;
    });

    let setup_copy = dir.join("CadenzaSetup.exe");
    if let Ok(cur_exe) = std::env::current_exe() {
        if cur_exe.canonicalize().ok() != setup_copy.canonicalize().ok() {
            let _ = fs::copy(&cur_exe, &setup_copy);
        }
    }

    if let Some(sm) = start_menu_shortcut_path() {
        let _ = create_shortcut(&final_exe, &sm, "Cadenza Music Player");
    }
    if desktop_sc {
        if let Some(dk) = desktop_shortcut_path() {
            let _ = create_shortcut(&final_exe, &dk, "Cadenza Music Player");
        }
    }

    let _ = register_uninstall_entry(&dir, &final_exe, &setup_copy, &tag);
    Ok(tag)
}

fn start_uninstall_thread(hwnd: HWND, state: Arc<Mutex<UiState>>) {
    let hwnd_raw = hwnd.0 as isize;
    push_state(hwnd_raw, &state, |s| {
        s.mode = Mode::Working;
        s.title = "Uninstalling Cadenza".into();
        s.subtitle = "Removing application files…".into();
        s.progress = 0.30;
    });

    thread::spawn(move || {
        let _ = Command::new("taskkill").args(["/IM", "Cadenza.exe", "/F"]).creation_flags(CREATE_NO_WINDOW).output();
        thread::sleep(std::time::Duration::from_millis(300));

        push_state(hwnd_raw, &state, |s| {
            s.subtitle = "Cleaning up shortcuts…".into();
            s.progress = 0.70;
        });

        if let Some(sm) = start_menu_shortcut_path() {
            let _ = fs::remove_file(sm);
        }
        if let Some(dk) = desktop_shortcut_path() {
            let _ = fs::remove_file(dk);
        }
        unsafe {
            let sub = to_wide(UNINSTALL_REG_SUBKEY);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()));
        }

        let dir = appdata_cadenza_dir();
        let _ = fs::remove_file(dir.join("Cadenza.exe"));

        let running_in_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|par| par.to_string_lossy().eq_ignore_ascii_case(&dir.to_string_lossy())))
            .unwrap_or(false);
        if !running_in_dir {
            let _ = fs::remove_dir_all(&dir);
        }

        push_state(hwnd_raw, &state, |s| {
            s.mode = Mode::DoneUninstalled;
            s.title = "Cadenza uninstalled".into();
            s.subtitle = "Cadenza has been removed from your PC.".into();
            s.progress = 1.0;
            s.pending_self_delete = running_in_dir;
        });
    });
}

fn pick_release_asset(assets: &[serde_json::Value], is_64: bool) -> Option<(String, String)> {
    let mut candidates = Vec::new();
    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str())?;
        let url = a.get("browser_download_url").and_then(|v| v.as_str())?;
        let lower = name.to_lowercase();
        if !lower.ends_with(".exe") || lower.contains("setup") || lower.contains("installer") {
            continue;
        }
        candidates.push((name.to_string(), lower, url.to_string()));
    }

    if is_64 {
        if let Some((n, _, u)) = candidates.iter().find(|(_, l, _)| l.contains("x64") || l.contains("x86_64") || l.contains("64")) {
            return Some((n.clone(), u.clone()));
        }
    } else if let Some((n, _, u)) = candidates.iter().find(|(_, l, _)| l.contains("x86") || l.contains("i686") || l.contains("32")) {
        return Some((n.clone(), u.clone()));
    }

    candidates.into_iter().next().map(|(n, _, u)| (n, u))
}

// ---------------------------------------------------------------------------
// WinHTTP Native HTTPS Client
// ---------------------------------------------------------------------------
fn parse_url(url: &str) -> Result<(String, u16, String, bool), String> {
    let wide = to_wide(url);
    let mut host_buf = [0u16; 256];
    let mut path_buf = [0u16; 2048];
    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        ..Default::default()
    };
    unsafe {
        WinHttpCrackUrl(&wide[..wide.len() - 1], 0, &mut comps).map_err(|e| format!("Invalid URL: {e}"))?;
    }
    let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
    let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
    let secure = comps.nPort == 443 || url.starts_with("https://");
    Ok((host, comps.nPort, path, secure))
}

fn winhttp_download_bytes(url: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    winhttp_stream(url, |chunk, _, _| {
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(out)
}

fn winhttp_download_to_file(url: &str, dest: &Path, mut on_progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let mut file = File::create(dest).map_err(|e| format!("Could not create file: {e}"))?;
    winhttp_stream(url, |chunk, done, total| {
        file.write_all(chunk).map_err(|e| format!("Write error: {e}"))?;
        on_progress(done, total);
        Ok(())
    })?;
    file.flush().map_err(|e| format!("Flush error: {e}"))?;
    Ok(())
}

fn winhttp_stream(url: &str, mut on_chunk: impl FnMut(&[u8], u64, u64) -> Result<(), String>) -> Result<(), String> {
    let (host, port, path, secure) = parse_url(url)?;
    let agent = to_wide("Cadenza-Installer/1.1");
    let host_w = to_wide(&host);
    let path_w = to_wide(&path);

    unsafe {
        let session = WinHttpOpen(PCWSTR(agent.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() {
            return Err("WinHttpOpen failed.".into());
        }
        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("Could not connect to server.".into());
        }
        let flags = if secure { WINHTTP_FLAG_SECURE } else { Default::default() };
        let req = WinHttpOpenRequest(connect, w!("GET"), PCWSTR(path_w.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags);
        if req.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed.".into());
        }

        let res = (|| -> Result<(), String> {
            WinHttpSendRequest(req, None, None, 0, 0, 0).map_err(|e| format!("Network error: {e}"))?;
            WinHttpReceiveResponse(req, std::ptr::null_mut()).map_err(|e| format!("No response from server: {e}"))?;

            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut _ as *mut _),
                &mut status_len,
                std::ptr::null_mut(),
            );
            if status >= 400 {
                return Err(format!("Server returned HTTP {status}."));
            }

            let mut total_len_u32: u32 = 0;
            let mut len_sz = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut total_len_u32 as *mut _ as *mut _),
                &mut len_sz,
                std::ptr::null_mut(),
            );
            let total = total_len_u32 as u64;
            let mut downloaded: u64 = 0;
            let mut buf = vec![0u8; 65536];

            loop {
                let mut avail: u32 = 0;
                WinHttpQueryDataAvailable(req, &mut avail).map_err(|e| format!("Download interrupted: {e}"))?;
                if avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(buf.len()) as u32;
                let mut read: u32 = 0;
                WinHttpReadData(req, buf.as_mut_ptr() as *mut _, to_read, &mut read).map_err(|e| format!("Read error: {e}"))?;
                if read == 0 {
                    break;
                }
                downloaded += read as u64;
                on_chunk(&buf[..read as usize], downloaded, total)?;
            }
            Ok(())
        })();

        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        res
    }
}

// ---------------------------------------------------------------------------
// Shortcuts & Windows Apps Registration
// ---------------------------------------------------------------------------
fn create_shortcut(target: &Path, link_path: &Path, desc: &str) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
            let target_w = to_wide(&target.to_string_lossy());
            let dir_w = to_wide(&target.parent().unwrap_or(Path::new("")).to_string_lossy());
            let desc_w = to_wide(desc);
            link.SetPath(PCWSTR(target_w.as_ptr())).map_err(|e| e.to_string())?;
            link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr())).map_err(|e| e.to_string())?;
            link.SetDescription(PCWSTR(desc_w.as_ptr())).map_err(|e| e.to_string())?;
            link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0).map_err(|e| e.to_string())?;
            let pf: IPersistFile = link.cast().map_err(|e| e.to_string())?;
            let lnk_w = to_wide(&link_path.to_string_lossy());
            pf.Save(PCWSTR(lnk_w.as_ptr()), true).map_err(|e| e.to_string())?;
            Ok(())
        })();
        CoUninitialize();
        res
    }
}

fn register_uninstall_entry(dir: &Path, exe: &Path, setup_exe: &Path, version: &str) -> Result<(), String> {
    unsafe {
        let sub = to_wide(UNINSTALL_REG_SUBKEY);
        let mut hkey = HKEY::default();
        RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), &mut hkey)
            .ok()
            .map_err(|e| e.to_string())?;

        let set_sz = |name: &str, val: &str| {
            let nw = to_wide(name);
            let vw = to_wide(val);
            let bytes = std::slice::from_raw_parts(vw.as_ptr() as *const u8, vw.len() * 2);
            let _ = RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), 0, REG_SZ, Some(bytes));
        };

        set_sz("DisplayName", "Cadenza");
        set_sz("Publisher", "Cadenza");
        set_sz("DisplayVersion", version.trim_start_matches('v'));
        set_sz("DisplayIcon", &exe.to_string_lossy());
        set_sz("InstallLocation", &dir.to_string_lossy());
        set_sz("UninstallString", &format!("\"{}\"", setup_exe.to_string_lossy()));

        let _ = RegCloseKey(hkey);
        Ok(())
    }
}
