// Cadenza left navigation sidebar and corner toggle button

use super::{Metrics, Shell, Tab};
use crate::backend::CollectionId;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::Opened;
use crate::theme::{bold, GLASS_BLUR, GLASS_SATURATION, RAIL_W, RAIL_X, SURFACE, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, image, row, sub, text, Curve, El, Id, Ui};
use crate::widgets::{bounce, hover};

// Studio Slate glass tint for the sidebar
const RAIL_TINT: Color = Color::rgba(20.0 / 255.0, 23.0 / 255.0, 31.0 / 255.0, 0.74);

pub(super) fn corner_nav(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, m: &Metrics) {
    let logo = id("corner-logo");
    let toggle = id("corner-toggle");
    let logo_scale = bounce(ui, logo, 1.08, 0.9);
    let toggle_scale = bounce(ui, toggle, 1.08, 0.9);
    let toggle_glow = hover(ui, toggle);
    let toggle_icon = if shell.sidebar_open { "sidebar" } else { "sidebarExpand" };
    let nav = col()
        .align_center()
        .gap(8.0)
        .pad(6.0, 0.0, 0.0, 0.0)
        .child(row().id(logo).size(38.0, 36.0).center().scale(logo_scale).child(icon("cadenza", 28.0, Color::WHITE.with_alpha(0.95))))
        .child(
            row()
                .id(toggle)
                .size(40.0, 40.0)
                .radius(11.0)
                .center()
                .bg(Color::WHITE.with_alpha(0.09 * toggle_glow))
                .scale(toggle_scale)
                .child(icon(toggle_icon, 19.0, Color::WHITE.with_alpha(0.86 + 0.14 * toggle_glow))),
        );
    ui.render(scene, text, nav, Rect::new(RAIL_X, m.corner_top, RAIL_W, 6.0 + 36.0 + 8.0 + 40.0));
}

pub(super) fn sidebar(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, m: &Metrics, open: f32) {
    let top = m.corner_top - 4.0;
    let full_h = (m.height - top - 10.0).max(120.0);
    let open = open.clamp(0.0, 1.0);
    let roll_h = (full_h * open).max(0.0);
    if roll_h < 2.0 {
        return;
    }
    let full_rect = Rect::new(RAIL_X, top, RAIL_W, full_h);
    let visible_rect = Rect::new(RAIL_X, top, RAIL_W, roll_h);
    let corner_r = 14.0f32.min(roll_h * 0.5);

    let nav = col()
        .align_center()
        .gap(5.0)
        .w_full()
        .child(nav_row(ui, id("nav-home"), if shell.tab == Tab::Home { "homeFilled" } else { "home" }, shell.tab == Tab::Home))
        .child(nav_row(ui, id("nav-library"), if shell.tab == Tab::Library || shell.tab == Tab::Local { "libraryFilled" } else { "library" }, shell.tab == Tab::Library || shell.tab == Tab::Local))
        .child(nav_row(ui, id("nav-stats"), "chart", shell.tab == Tab::Stats))
        .child(nav_row(ui, id("nav-search"), if shell.tab == Tab::Search { "searchFilled" } else { "search" }, shell.tab == Tab::Search));

    let mut playlists = col()
        .scroll_y(id("rail-scroll"))
        .no_scrollbar()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .align_center()
        .gap(8.0)
        .pad(2.0, 0.0, 2.0, 0.0)
        .child(liked_button(ui));
    let showing = shell.route.as_ref().and_then(|r| match &r.opened.id {
        CollectionId::Playlist(id) => Some(id.clone()),
        _ => None,
    });
    let mut to_open = None;
    for (i, entry) in rail_playlists(shell).into_iter().enumerate() {
        let me = id_at("rail-playlist", i);
        if ui.clicked(me) {
            to_open = Some((
                Opened { id: CollectionId::Playlist(entry.id.clone()), title: entry.name.clone(), cover: entry.art.clone() },
                ui.rect(me),
            ));
        }
        if ui.context_clicked(me) {
            super::sheet::open_item(shell, crate::pages::library::playlist_item(&entry.id, &entry.name), me, None);
        }
        let art = entry.art.as_deref().and_then(|u| shell.covers(scene.scale()).get(u, 32.0, 32.0));
        playlists = playlists.child(playlist_button(ui, me, &entry, art, showing.as_deref() == Some(entry.id.as_str())));
    }
    let playlists = playlists.child(new_button(ui));
    if let Some((opened, from_rect)) = to_open {
        shell.open(opened, from_rect);
    }

    let dc_srv = id("rail-discord");
    let dc_glow = hover(ui, dc_srv);
    let dc_scale = bounce(ui, dc_srv, 1.08, 0.9);
    let dc_color = Color::rgba(88.0 / 255.0, 101.0 / 255.0, 242.0 / 255.0, 1.0);
    let discord_btn = row()
        .id(dc_srv)
        .size(42.0, 42.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(dc_color.with_alpha(0.14 * dc_glow))
        .scale(dc_scale)
        .child(icon("discord", 19.0, Color::WHITE.with_alpha(0.72).lerp(dc_color, dc_glow)));

    let gear = id("rail-settings");
    let gear_glow = hover(ui, gear);
    let gear_scale = bounce(ui, gear, 1.08, 0.9);
    let gear_btn = row()
        .id(gear)
        .size(42.0, 42.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(if shell.settings_ui.open { 0.16 } else { 0.09 * gear_glow }))
        .scale(gear_scale)
        .child(icon("settings", 19.0, Color::WHITE.with_alpha(if shell.settings_ui.open { 1.0 } else { 0.72 + 0.28 * gear_glow })));

    let profile = id("rail-profile");
    let profile_glow = hover(ui, profile);
    let dc_avatar = super::settings_integrations::active_discord_user(shell)
        .and_then(|u| u.avatar_url)
        .and_then(|url| shell.images.get(&shell.backend, &url, 40.0, 40.0, scene.scale()));
    let profile_circle = if let Some(tex) = dc_avatar.or(shell.profiles.avatar_tex) {
        div()
            .size(34.0, 34.0)
            .radius(10.0)
            .clip()
            .scale(1.0 + 0.05 * profile_glow)
            .child(image(tex).w_full().h_full().radius(10.0))
    } else {
        row()
            .size(34.0, 34.0)
            .radius(10.0)
            .center()
            .scale(1.0 + 0.05 * profile_glow)
            .bg_vertical(Color::rgba(0.894, 0.894, 0.91, 0.96), Color::rgba(0.569, 0.569, 0.596, 0.92))
            .child(icon("profile", 16.5, Color::rgba(0.06, 0.06, 0.07, 0.85)))
    };
    let footer = col()
        .align_center()
        .gap(7.0)
        .child(discord_btn)
        .child(gear_btn)
        .child(row().id(profile).size(42.0, 42.0).radius(11.0).center().bg(Color::WHITE.with_alpha(0.09 * profile_glow)).child(profile_circle));

    let liquid = super::settings_prefs::liquid_glass_enabled(&shell.settings);
    let (blur, sat, tint, rim_w, rim_c) = if liquid {
        (crate::theme::liquid_blur(), crate::theme::liquid_sat(), crate::theme::liquid_tint(), 1.25, crate::theme::liquid_rim())
    } else {
        (GLASS_BLUR, GLASS_SATURATION, RAIL_TINT, 0.75, Color::WHITE.with_alpha(0.08))
    };
    let mut shell_bg = div()
        .w_full()
        .h_full()
        .radius(corner_r)
        .glass(blur, sat)
        .bg(tint)
        .stroke(rim_w, rim_c)
        .shadow(14.0, 32.0, Color::BLACK.with_alpha((if liquid { 0.32 } else { 0.42 }) * open))
        .clip();
    if liquid {
        shell_bg = shell_bg.child(
            div()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .h(48.0)
                .bg_vertical(Color::WHITE.with_alpha(0.16), Color::TRANSPARENT),
        );
    }
    ui.render(scene, text, shell_bg, visible_rect);

    let content_alpha = ((open - 0.08) / 0.45).clamp(0.0, 1.0);
    let rail = col()
        .align_center()
        .pad(102.0, 8.0, 12.0, 8.0)
        .opacity(content_alpha)
        .child(nav)
        .child(divider())
        .child(playlists)
        .child(divider())
        .child(footer);
    scene.push_clip(visible_rect, corner_r);
    ui.render(scene, text, rail, full_rect);
    scene.pop_clip();

    // Frosted floating hover tooltips to the right of the sidebar rail
    if open > 0.85 {
        let mut hovered_tip: Option<(Rect, String)> = None;
        let static_tips: [(Id, &str); 9] = [
            (id("nav-home"), "Home"),
            (id("nav-library"), "Library"),
            (id("nav-stats"), "Statistics"),
            (id("nav-search"), "Search"),
            (id("rail-liked"), "Liked Songs"),
            (id("rail-new"), "New Playlist"),
            (id("rail-discord"), "Discord Server"),
            (id("rail-settings"), "Settings"),
            (id("rail-profile"), "Profile & Account"),
        ];
        for (tid, label) in static_tips {
            if ui.hovered(tid) {
                if let Some(r) = ui.rect(tid) {
                    hovered_tip = Some((r, label.to_string()));
                    break;
                }
            }
        }
        if hovered_tip.is_none() {
            for (i, entry) in rail_playlists(shell).into_iter().enumerate() {
                let me = id_at("rail-playlist", i);
                if ui.hovered(me) {
                    if let Some(r) = ui.rect(me) {
                        hovered_tip = Some((r, entry.name));
                        break;
                    }
                }
            }
        }
        if let Some((anchor, label)) = hovered_tip {
            let tip_h = 30.0;
            let tip_x = RAIL_X + RAIL_W + 10.0;
            let tip_y = anchor.y + (anchor.h - tip_h) * 0.5;
            let tip_w = (label.chars().count() as f32 * 7.6 + 24.0).clamp(64.0, 220.0);
            let pill = row()
                .h(tip_h)
                .px(11.0)
                .radius(9.0)
                .align_center()
                .glass(14.0, 1.25)
                .bg(Color::hex(0x141822).with_alpha(0.92))
                .stroke(1.0, Color::WHITE.with_alpha(0.14))
                .shadow(6.0, 18.0, Color::BLACK.with_alpha(0.45))
                .child(crate::ui::text(label, bold(12.0, Color::WHITE.with_alpha(0.94)).lines(1)));
            ui.render(scene, text, pill, Rect::new(tip_x, tip_y, tip_w, tip_h));
        }
    }
}

fn nav_row<'a>(ui: &mut Ui, me: Id, name: &'static str, selected: bool) -> El<'a> {
    let acc = crate::theme::accent();
    let h = hover(ui, me);
    let sel = ui.anim(sub(me, 11), if selected { 1.0 } else { 0.0 }, 0.24, Curve::FastOutSlowIn);
    let press = bounce(ui, me, 1.06, 0.91);
    let bg = Color::WHITE
        .with_alpha(0.09 * h)
        .lerp(acc.with_alpha(0.18 + 0.06 * h), sel);
    let rim = Color::WHITE
        .with_alpha(0.10 * h)
        .lerp(acc.with_alpha(0.42), sel);
    let ink = Color::WHITE.with_alpha(0.68 + 0.32 * h).lerp(acc, sel);
    let bar_h = (sel * 20.0 + (1.0 - sel) * h * 10.0).clamp(0.0, 22.0);
    let icon_shift = (h * (1.0 - sel) * 1.5) + sel * 1.0;

    row()
        .id(me)
        .size(44.0, 42.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(bg)
        .stroke(1.0, rim)
        .scale(press)
        .child_if(bar_h > 0.5, || {
            div()
                .absolute(Some((42.0 - bar_h) * 0.5), None, None, Some(2.0))
                .size(3.0, bar_h)
                .radius(1.5)
                .bg(acc.with_alpha((0.55 * h + 0.45 * sel).clamp(0.0, 1.0)))
        })
        .child(icon(name, 19.5 + 1.0 * sel, ink).offset(icon_shift, 0.0))
}

fn divider<'a>() -> El<'a> {
    div().size(24.0, 1.0).no_shrink().margin(11.0, 0.0, 11.0, 0.0).bg(Color::WHITE.with_alpha(0.1))
}

struct RailPlaylist {
    id: String,
    name: String,
    art: Option<String>,
}

fn rail_playlists(shell: &Shell) -> Vec<RailPlaylist> {
    let Some(snap) = shell.library.snapshot() else { return Vec::new() };
    let mine = snap.playlists.iter();
    let kept = snap.device_playlists.iter().filter(|p| p.in_my_playlists);
    mine.chain(kept)
        .map(|p| {
            let picked = p.cover.as_deref().filter(|c| std::path::Path::new(c).is_absolute()).map(str::to_string);
            RailPlaylist { id: p.id.clone(), name: p.name.clone(), art: picked.or_else(|| p.covers.first().cloned()) }
        })
        .collect()
}

fn playlist_button<'a>(ui: &mut Ui, me: Id, p: &RailPlaylist, art: Option<crate::gfx::ImageId>, open: bool) -> El<'a> {
    let s = bounce(ui, me, 1.06, 0.92);
    let ring = if open { 0.85 } else { hover(ui, me) * 0.22 };
    let face = match art {
        Some(img) => image(img).size(36.0, 36.0).radius(10.0),
        None => {
            let letter: String = p.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
            row().size(36.0, 36.0).radius(10.0).center().bg(SURFACE).child(text(letter, bold(14.0, Color::WHITE.with_alpha(0.82))))
        }
    };
    row().id(me).size(36.0, 36.0).radius(10.0).no_shrink().stroke(1.5, Color::WHITE.with_alpha(ring)).scale(s).child(face)
}

fn liked_button<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("rail-liked");
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.05, 0.93);
    row()
        .id(me)
        .size(38.0, 38.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(SURFACE.lerp(Color::WHITE.with_alpha(0.16), h))
        .scale(s)
        .child(icon("heartFilled", 16.5, Color::WHITE.with_alpha(0.88)))
}

fn new_button<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("rail-new");
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.05, 0.93);
    let rest = TEXT_SECONDARY.a;
    row()
        .id(me)
        .size(38.0, 38.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .margin(2.0, 0.0, 0.0, 0.0)
        .bg(Color::WHITE.with_alpha(0.05 + 0.09 * h))
        .scale(s)
        .child(icon("plus", 16.0, Color::WHITE.with_alpha(rest + (1.0 - rest) * h)))
}
