// the app's colours and measurements in one place, so every screen uses the same numbers

// the whole palette is here even where nothing native uses a colour yet
#![allow(dead_code)]

use crate::gfx::{Color, TextStyle, Weight};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// global toggles mirrored from settings so every widget, button, search bar and card responds instantly
pub static LIQUID_GLASS: AtomicBool = AtomicBool::new(false);
pub static LIQUID_INTENSITY: AtomicU32 = AtomicU32::new(75);
pub static LIQUID_RIM_ON: AtomicBool = AtomicBool::new(true);
pub static LIQUID_CARDS_ON: AtomicBool = AtomicBool::new(true);
pub static OLED_MODE: AtomicBool = AtomicBool::new(false);
pub static ACCENT_HEX: AtomicU32 = AtomicU32::new(0xf5a623);

pub fn is_oled() -> bool {
    OLED_MODE.load(Ordering::Relaxed)
}

pub fn bg() -> Color {
    if is_oled() {
        Color::BLACK
    } else {
        BG
    }
}

pub fn is_liquid_glass() -> bool {
    LIQUID_GLASS.load(Ordering::Relaxed)
}

pub fn accent() -> Color {
    Color::hex(ACCENT_HEX.load(Ordering::Relaxed))
}

pub fn liquid_strength() -> f32 {
    (LIQUID_INTENSITY.load(Ordering::Relaxed).clamp(20, 100) as f32) / 100.0
}

pub fn liquid_blur() -> f32 {
    // 16..44px keeps shapes & colors behind the glass visibly recognizable instead of smearing into flat gray
    16.0 + 28.0 * liquid_strength()
}

pub fn liquid_sat() -> f32 {
    1.75 + 1.15 * liquid_strength()
}

pub fn liquid_tint() -> Color {
    let s = liquid_strength();
    // ultra-clear refractive glass so album covers and page content shine right through
    Color::rgba(240.0 / 255.0, 245.0 / 255.0, 255.0 / 255.0, (0.04 + 0.05 * s).clamp(0.03, 0.10))
}

pub fn liquid_modal_tint() -> Color {
    let s = liquid_strength();
    // higher intensity = clearer, more transparent glass (0.34 down to 0.12)
    Color::rgba(14.0 / 255.0, 18.0 / 255.0, 28.0 / 255.0, (0.38 - 0.26 * s).clamp(0.11, 0.40))
}

pub fn liquid_rim() -> Color {
    if LIQUID_RIM_ON.load(Ordering::Relaxed) {
        Color::rgba(1.0, 1.0, 1.0, 0.20 + 0.28 * liquid_strength())
    } else {
        Color::TRANSPARENT
    }
}

pub fn liquid_sheen() -> Color {
    Color::rgba(1.0, 1.0, 1.0, 0.10 + 0.14 * liquid_strength())
}

pub fn liquid_cards() -> bool {
    is_liquid_glass() && LIQUID_CARDS_ON.load(Ordering::Relaxed)
}

pub const BG: Color = Color::hex(0x0d0f14);
pub const PANEL: Color = Color::hex(0x14171f);
pub const SURFACE: Color = Color::hex(0x1b1f2a);
pub const SURFACE_ELEVATED: Color = Color::hex(0x242a38);
pub const SWITCH_ON: Color = Color::hex(0xf5a623);
pub const TEXT: Color = Color::hex(0xf4f6fb);
pub const TEXT_SECONDARY: Color = Color::rgba(0.957, 0.965, 0.984, 0.64);
pub const TEXT_TERTIARY: Color = Color::rgba(0.957, 0.965, 0.984, 0.40);
pub const ACCENT: Color = Color::hex(0xf5a623);
pub const CYAN: Color = Color::hex(0x38bdf8);
pub const EMERALD: Color = Color::hex(0x34d399);
pub const CORAL: Color = Color::hex(0xf87171);

// studio glass blur tuned for crisp midnight slate surfaces
pub const GLASS_BLUR: f32 = 42.0;
pub const GLASS_SATURATION: f32 = 1.6;
pub const GLASS_TINT: Color = Color::rgba(20.0 / 255.0, 23.0 / 255.0, 31.0 / 255.0, 0.78);

// experimental iOS-style Liquid Glass: deeper refraction, ultra-clear tint, luminous specular rim
pub const LIQUID_BLUR: f32 = 64.0;
pub const LIQUID_SATURATION: f32 = 2.35;
pub const LIQUID_TINT: Color = Color::rgba(26.0 / 255.0, 32.0 / 255.0, 46.0 / 255.0, 0.34);
pub const LIQUID_MODAL_TINT: Color = Color::rgba(18.0 / 255.0, 22.0 / 255.0, 32.0 / 255.0, 0.46);
pub const LIQUID_RIM: Color = Color::rgba(1.0, 1.0, 1.0, 0.30);

// sharper desktop-native geometry
pub const MODAL_RADIUS: f32 = 22.0;
pub const CARD_RADIUS: f32 = 14.0;
pub const ROW_RADIUS: f32 = 10.0;

pub const RAIL_X: f32 = 12.0;
pub const RAIL_W: f32 = 62.0;
pub const CONTENT_X: f32 = 108.0;
pub const CONTENT_X_RAIL_HIDDEN: f32 = 86.0;
pub const RIGHT_PANE_W: f32 = 420.0;
pub const GUTTER: f32 = 32.0;

// snappy console-detent hover fade
pub const HOVER: f32 = 0.12;

// body text is inter semibold at 13px, and every other size scales from it
pub fn font(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::SemiBold, color)
}

pub fn bold(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::Bold, color)
}
