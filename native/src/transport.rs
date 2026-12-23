// the transport buttons' motion from the phone's TransportIcons.kt, play and pause squash, swap while tiny and spring back, and a skip runs one cycle per press on a single spring so quick presses run together

use crate::gfx::Color;
use crate::ui::{icon, paint, sub, El, Id, Spring, Ui};

// how small play and pause get before they swap and spring back
const SQUASH_LOW: f32 = 0.5;
const SQUASH_SECS: f32 = 0.11;
const PLAY_STIFFNESS: f32 = 420.0;
const PLAY_DAMPING: f32 = 0.34;
const SKIP_STIFFNESS: f32 = 320.0;
const SKIP_DAMPING: f32 = 0.6;

// the skip icon's own units, 50 by 34 from y = -1, with the triangle's centre and the step between triangles
const SKIP_W: f32 = 50.0;
const SKIP_H: f32 = 34.0;
const TRI_CX: f32 = 14.35;
const TRI_CY: f32 = 14.5;
const SKIP_STEP: f32 = 21.05;

// where skipTriangle.svg's view box sits in those units
const TRI_X: f32 = 0.0;
const TRI_Y: f32 = -1.3;
const TRI_W: f32 = 28.0;
const TRI_H: f32 = 32.6;

struct PlayGlyph {
    shows_pause: Option<bool>,
    target: bool,
    // where the squash started from and when, while it's squashing
    squash: Option<(f32, f32)>,
    spring: Spring,
}

impl Default for PlayGlyph {
    fn default() -> Self {
        Self { shows_pause: None, target: false, squash: None, spring: Spring::at(1.0) }
    }
}

#[derive(Default)]
struct SkipGlyph {
    target: f32,
    spring: Spring,
}

// the tween's curve is fast out and linear in, so a slow start then straight in
fn squash_curve(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (1.2 - 0.2 * x)
}

// the play or pause glyph, size wide by tall, squashing and springing whenever playing flips
pub fn play_glyph<'a>(ui: &mut Ui, me: Id, playing: bool, size: (f32, f32), color: Color) -> El<'a> {
    let (now, dt) = (ui.time(), ui.dt());
    let g: &mut PlayGlyph = ui.memory(sub(me, 7));
    if g.shows_pause.is_none() {
        g.shows_pause = Some(playing);
        g.target = playing;
    }
    if playing != g.target {
        g.target = playing;
        g.squash = Some((g.spring.x, now));
    }
    let mut moving = false;
    if let Some((from, started)) = g.squash {
        let t = (now - started) / SQUASH_SECS;
        g.spring.x = from + (SQUASH_LOW - from) * squash_curve(t);
        moving = true;
        // the swap happens while it's at its smallest, where the change can't be seen
        if t >= 1.0 {
            g.squash = None;
            g.shows_pause = Some(g.target);
            g.spring = Spring::at(SQUASH_LOW);
        }
    } else if !g.spring.settled(1.0) {
        g.spring.step(1.0, PLAY_STIFFNESS, PLAY_DAMPING, dt);
        moving = true;
    }
    let (scale, pause) = (g.spring.x, g.shows_pause == Some(true));
    if moving {
        ui.keep_moving();
    }
    icon(if pause { "pause" } else { "play" }, size.0, color).size(size.0, size.1).scale(scale)
}

// the skip glyph, the front triangle runs off and shrinks away, the back one takes its place and a new one grows in behind
pub fn skip_glyph<'a>(ui: &mut Ui, me: Id, backwards: bool, pressed: bool, size: (f32, f32), color: Color) -> El<'a> {
    let dt = ui.dt();
    let g: &mut SkipGlyph = ui.memory(sub(me, 8));
    if pressed {
        g.target += 1.0;
    }
    let moving = !g.spring.settled(g.target);
    if moving {
        g.spring.step(g.target, SKIP_STIFFNESS, SKIP_DAMPING, dt);
    }
    // how far into the newest step it is, and when far behind it just plays the steps it's catching up on
    let behind = g.spring.x - (g.target - 1.0);
    let phase = if behind >= 0.0 { behind } else { g.spring.x - g.spring.x.floor() };
    if moving {
        ui.keep_moving();
    }
    let f = phase.max(0.0);
    let gone = f.min(1.0);
    // each triangle's shift along the icon, its size and how solid it is
    let triangles = [(0.0, f, (f * 2.5).min(1.0)), (SKIP_STEP * f, 1.0, 1.0), (SKIP_STEP + SKIP_STEP * 0.8 * gone, 1.0 - gone, 1.0 - gone)];
    paint(move |p, rect| {
        let s = (rect.w / SKIP_W).min(rect.h / SKIP_H);
        let ox = rect.x + (rect.w - SKIP_W * s) * 0.5;
        let oy = rect.y + (rect.h - SKIP_H * s) * 0.5;
        // icon units to the screen, the view box starts at y = -1
        let at = |u: f32, v: f32| (ox + u * s, oy + (v + 1.0) * s);
        let name = if backwards { "skipTriangleBack" } else { "skipTriangle" };
        for (shift, scale, alpha) in triangles {
            if scale <= 0.001 || alpha <= 0.001 {
                continue;
            }
            // going back mirrors the whole icon, so the triangles run the other way
            let (left, centre) = if backwards { (SKIP_W - shift - TRI_W, SKIP_W - shift - TRI_CX) } else { (shift + TRI_X, shift + TRI_CX) };
            let (x, y) = at(left, TRI_Y);
            let pivot = at(centre, TRI_CY);
            p.scene.push_transform(scale, pivot, (0.0, 0.0));
            p.scene.push_opacity(alpha);
            p.icons.draw(p.scene, p.text, name, crate::gfx::Rect::new(x, y, TRI_W * s, TRI_H * s), color);
            p.scene.pop_opacity();
            p.scene.pop_transform();
        }
    })
    .size(size.0, size.1)
    .no_shrink()
}
