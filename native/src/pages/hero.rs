// Cadenza's Home header: greeting + Spotify-style full-width Recommendation Banner + 3x2 Quick-Access Grid

use super::shelves::Frame;
use super::Covers;
use crate::gfx::{Color, Fill, Rect};
use crate::theme::{bold, font, BG, SURFACE, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, paint, row, text, El, Painter, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::youtube::models::{FeedSection, HomePage, SongItem, YTItem};
use std::collections::HashSet;

#[derive(Clone)]
pub enum HeroAction {
    None,
    Play(SongItem),
    TogglePlay,
    Open(super::Opened),
}

#[derive(Default, Clone, Copy)]
pub struct Personal<'a> {
    pub recent: Option<&'a SongItem>,
    pub gacha: &'a [SongItem],
    pub picks: &'a [FeedSection],
}

#[derive(Clone)]
struct SpotlightItem {
    eyebrow: String,
    song: SongItem,
}

pub struct Hero {
    greeting: String,
    spotlights: Vec<SpotlightItem>,
    quick_picks: Vec<SongItem>,
    shuffle_pool: Vec<SongItem>,
    recent_shuffles: Vec<String>,
    index: usize,
    built_signature: u64,
    rng: u64,
}

impl Hero {
    pub fn new(greeting: String) -> Self {
        Self {
            greeting,
            spotlights: Vec::new(),
            quick_picks: Vec::new(),
            shuffle_pool: Vec::new(),
            recent_shuffles: Vec::new(),
            index: 0,
            built_signature: 0,
            rng: 0x9e37_79b9_7f4a_7c15,
        }
    }

    pub fn set_greeting(&mut self, greeting: String) {
        if self.greeting != greeting {
            self.greeting = greeting;
            self.built_signature = 0;
        }
    }

    pub fn height(_viewport_h: f32) -> f32 {
        286.0
    }

    pub fn sync(&mut self, page: Option<&HomePage>, current: Option<&SongItem>, personal: Personal<'_>, _now: f32) {
        let sig = signature(&self.greeting, page, current, personal);
        if sig == self.built_signature && !self.spotlights.is_empty() {
            return;
        }
        self.built_signature = sig;

        // Single calm featured spotlight: Now Playing if active, otherwise a fresh recommended discovery pick
        let mut featured: Option<SpotlightItem> = None;
        if let Some(cur) = current {
            featured = Some(SpotlightItem { eyebrow: "NOW PLAYING".to_string(), song: cur.clone() });
        } else {
            for section in personal.picks {
                if let Some(song) = section.items.iter().find_map(as_song).filter(|s| !s.id.is_empty() && !is_spam_title(&s.title)) {
                    let label = if section.title.trim().is_empty() { "DISCOVER NOW" } else { section.title.as_str() };
                    featured = Some(SpotlightItem { eyebrow: label.to_string(), song: song.clone() });
                    break;
                }
            }
            if featured.is_none() {
                if let Some(rec) = personal.recent {
                    featured = Some(SpotlightItem { eyebrow: "JUMP BACK IN".to_string(), song: rec.clone() });
                }
            }
            if featured.is_none() {
                if let Some(p) = page {
                    'outer: for section in &p.sections {
                        for item in &section.items {
                            if let Some(song) = as_song(item).filter(|s| !s.id.is_empty() && !is_spam_title(&s.title)) {
                                featured = Some(SpotlightItem { eyebrow: "FEATURED PICK".to_string(), song: song.clone() });
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }

        let featured_id = featured.as_ref().map(|f| f.song.id.clone()).unwrap_or_default();

        // Build 6 fresh, artist-diverse quick-picks (prioritizing personalized discovery over repeated library tracks)
        let mut qp_seen_ids = HashSet::new();
        let mut qp_seen_artists = HashSet::new();
        if !featured_id.is_empty() {
            qp_seen_ids.insert(featured_id);
        }
        let mut qp = Vec::with_capacity(6);
        let mut push_qp = |song: &SongItem, strict_artist: bool| {
            if qp.len() >= 6 || song.id.is_empty() || is_spam_title(&song.title) {
                return;
            }
            let artist_key = song.artist_names().to_lowercase();
            if strict_artist && !artist_key.is_empty() && qp_seen_artists.contains(&artist_key) {
                return;
            }
            if qp_seen_ids.insert(song.id.clone()) {
                if !artist_key.is_empty() {
                    qp_seen_artists.insert(artist_key);
                }
                qp.push(song.clone());
            }
        };

        // 1. Fresh personalized recommendation rows first (1 song per artist)
        for section in personal.picks {
            for item in &section.items {
                if let Some(song) = as_song(item) {
                    push_qp(song, true);
                }
            }
        }
        // 2. YouTube Music Home discovery shelves (1 song per artist)
        if let Some(p) = page {
            for section in &p.sections {
                for item in &section.items {
                    if let Some(song) = as_song(item) {
                        push_qp(song, true);
                    }
                }
            }
        }
        // 3. Fallback to library picks only if discovery rows haven't loaded yet
        for s in personal.gacha {
            push_qp(s, true);
        }
        for section in personal.picks {
            for item in &section.items {
                if let Some(song) = as_song(item) {
                    push_qp(song, false);
                }
            }
        }

        // Build a wide shuffle pool across every personalized pick, home feed shelf, and library track (up to 120 unique songs)
        let mut pool_seen = HashSet::new();
        let mut pool = Vec::with_capacity(64);
        let mut add_pool = |song: &SongItem| {
            if pool.len() < 120 && !song.id.is_empty() && !is_spam_title(&song.title) && pool_seen.insert(song.id.clone()) {
                pool.push(song.clone());
            }
        };
        for section in personal.picks {
            for item in &section.items {
                if let Some(song) = as_song(item) {
                    add_pool(song);
                }
            }
        }
        if let Some(p) = page {
            for section in &p.sections {
                for item in &section.items {
                    if let Some(song) = as_song(item) {
                        add_pool(song);
                    }
                }
            }
        }
        for s in personal.gacha {
            add_pool(s);
        }

        self.spotlights = featured.into_iter().collect();
        self.quick_picks = qp;
        self.shuffle_pool = pool;
        self.index = 0;
    }

    pub fn shown_ids(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        for s in &self.spotlights {
            set.insert(s.song.id.clone());
        }
        for s in &self.quick_picks {
            set.insert(s.id.clone());
        }
        set
    }

    pub fn update(&mut self, ui: &Ui, current: Option<&SongItem>, _playing: bool, _scroll_p: f32, now: f32) -> HeroAction {
        if ui.clicked(id("home-spot-play")) {
            if let Some(item) = self.spotlights.first() {
                if current.is_some_and(|c| c.id == item.song.id) {
                    return HeroAction::TogglePlay;
                }
                return HeroAction::Play(item.song.clone());
            }
        }
        if ui.clicked(id("home-shuffle-mix")) {
            let cur_id = current.map(|c| c.id.as_str()).unwrap_or("");
            let source: &[SongItem] = if !self.shuffle_pool.is_empty() {
                &self.shuffle_pool
            } else {
                &self.quick_picks
            };
            // Prefer tracks that aren't currently playing and weren't just shuffled
            let mut candidates: Vec<&SongItem> = source
                .iter()
                .filter(|s| s.id != cur_id && !self.recent_shuffles.iter().any(|r| r == &s.id))
                .collect();
            if candidates.is_empty() {
                self.recent_shuffles.clear();
                candidates = source.iter().filter(|s| s.id != cur_id).collect();
            }
            if candidates.is_empty() {
                candidates = source.iter().collect();
            }
            if !candidates.is_empty() {
                let mix_seed = (now.to_bits() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (candidates.len() as u64);
                self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(mix_seed | 1);
                let pick = ((self.rng >> 33) as usize) % candidates.len();
                let chosen = candidates[pick].clone();
                self.recent_shuffles.push(chosen.id.clone());
                if self.recent_shuffles.len() > 24 {
                    self.recent_shuffles.remove(0);
                }
                return HeroAction::Play(chosen);
            }
        }
        for (i, song) in self.quick_picks.iter().enumerate() {
            if ui.clicked(id_at("home-qp", i)) {
                if current.is_some_and(|c| c.id == song.id) {
                    return HeroAction::TogglePlay;
                }
                return HeroAction::Play(song.clone());
            }
        }
        HeroAction::None
    }

    pub fn go_to(&mut self, to: usize, _now: f32) {
        if to < self.spotlights.len() {
            self.index = to;
        }
    }

    pub fn active_cover(&self) -> Option<&str> {
        self.spotlights.get(self.index).map(|s| s.song.thumbnail.as_str()).filter(|u| !u.is_empty())
    }

    pub fn is_animating(&self, _scroll_y: f32, _viewport_h: f32) -> bool {
        true
    }

    pub fn next_auto_turn(&self, _scroll_y: f32, _viewport_h: f32, _now: f32) -> Option<f32> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        &self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        _viewport_h: f32,
        _scroll_y: f32,
        current: Option<&SongItem>,
        playing: bool,
        time: f32,
        bands: &[f32; 16],
    ) -> El<'a> {
        let hero_h = Self::height(0.0);
        let acc = crate::theme::accent();
        let active = self.spotlights.first();
        let tint = active
            .and_then(|s| covers.images.theme(&s.song.thumbnail))
            .unwrap_or(acc);
        let lg = crate::theme::is_liquid_glass();
        let live_bands = *bands;
        let raw_energy: f32 = if playing {
            let sum: f32 = live_bands.iter().take(12).sum();
            (sum / 12.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bass: f32 = if playing {
            ((live_bands[0] + live_bands[1] + live_bands[2]) / 3.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let breathe = (time * 1.15).sin() * 0.5 + 0.5;
        let emblem_right = (frame.width * 0.21).clamp(150.0, 260.0) - 62.0;

        // Cinematic architectural Cadenza Flow banner with reactive vertical light-slab wave framing the real Cadenza logo
        let stage_bg = paint(move |p: &mut Painter<'_>, r: Rect| {
            // deep studio gradient with subtle cover-tinted atmospheric depth
            p.scene.fill(
                r,
                20.0,
                Fill::Linear {
                    from: (r.x, r.y),
                    to: (r.right(), r.bottom()),
                    start: tint.lerp(acc, 0.28).with_alpha(0.24),
                    end: Color::hex(0x0f1219).with_alpha(0.92),
                },
            );
            // subtle top specular sheen + crisp architectural border
            p.scene.fill(
                Rect::new(r.x, r.y, r.w, 64.0),
                20.0,
                Fill::Linear {
                    from: (r.x, r.y),
                    to: (r.x, r.y + 64.0),
                    start: Color::WHITE.with_alpha(if lg { 0.10 } else { 0.05 }),
                    end: Color::TRANSPARENT,
                },
            );
            p.scene.stroke(r, 20.0, 1.0, Color::WHITE.with_alpha(if lg { 0.18 } else { 0.08 }));

            let cx = r.right() - (r.w * 0.23).clamp(145.0, 250.0);
            let cy = r.y + r.h * 0.50;

            // Ambient reactive halo behind the Cadenza emblem
            let glow_r = 138.0 + 10.0 * breathe + bass * 44.0;
            p.scene.soft(
                Rect::new(cx - glow_r, cy - glow_r, glow_r * 2.0, glow_r * 2.0),
                glow_r,
                96.0,
                acc.with_alpha(0.12 + 0.04 * breathe + raw_energy * 0.18),
            );

            // Unique Cadenza reactive acoustic light-slab horizon (29 sleek vertical ribbons — NOT dots!)
            let count = 29i32;
            let pitch = 10.0_f32;
            let total_w = (count - 1) as f32 * pitch;
            let x0 = cx - total_w * 0.5;
            for i in 0..count {
                let nx = (i as f32 / (count - 1) as f32) * 2.0 - 1.0;
                let dist = nx.abs();
                let env = (1.0 - dist * dist).clamp(0.0, 1.0).powf(0.85);
                let center_pocket = if dist < 0.36 { 0.38 + 0.62 * (dist / 0.36) } else { 1.0 };
                let band_idx = ((dist * 15.0).round() as usize).min(15);
                let b = if playing { live_bands[band_idx].clamp(0.0, 1.0) } else { 0.0 };

                let wave_h = if playing {
                    let ripple = ((time * 3.4 - dist * 5.2).sin() * 0.5 + 0.5) * 14.0;
                    (20.0 + env * (42.0 + b * 104.0 + ripple)) * center_pocket
                } else {
                    let calm = ((time * 1.15 - dist * 3.4).sin() * 0.5 + 0.5) * 10.0;
                    (15.0 + env * (42.0 + calm)) * center_pocket
                };

                let slab_w = 2.6 + env * 1.2;
                let bx = x0 + i as f32 * pitch - slab_w * 0.5;
                let by = cy - wave_h * 0.5;
                let col = acc.lerp(Color::WHITE, (0.20 + 0.45 * env + b * 0.30).clamp(0.0, 0.85));
                let alpha = ((0.14 + 0.38 * env + b * 0.38) * (0.45 + 0.55 * center_pocket)).clamp(0.0, 0.88);
                p.scene.fill(
                    Rect::new(bx, by, slab_w, wave_h),
                    slab_w * 0.5,
                    Fill::Linear {
                        from: (bx, by),
                        to: (bx, by + wave_h),
                        start: col.with_alpha(alpha * 0.25),
                        end: col.with_alpha(alpha),
                    },
                );
            }
        })
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

        // Authentic Cadenza Logo emblem floating at the heart of the reactive acoustic wave
        let card_h = hero_h - 56.0;
        let logo_scale = 1.0 + 0.025 * breathe + bass * 0.11;
        let logo_col = acc.lerp(Color::WHITE, (0.55 + raw_energy * 0.35).clamp(0.0, 0.96));
        let cadenza_emblem = row()
            .size(116.0, 116.0)
            .center()
            .absolute(Some(card_h * 0.50 - 58.0), Some((emblem_right - 12.0).max(22.0)), None, None)
            .scale(logo_scale)
            .child(icon("cadenza", 96.0, logo_col.with_alpha(0.88 + 0.12 * raw_energy)));

        let is_cur = active.is_some_and(|spot| current.is_some_and(|c| c.id == spot.song.id));
        let is_playing = is_cur && playing;

        let play_id = id("home-spot-play");
        let ph = hover(ui, play_id);
        let ps = bounce(ui, play_id, 1.03, 0.95);
        let play_btn = row()
            .id(play_id)
            .h(42.0)
            .px(24.0)
            .gap(9.0)
            .radius(11.0)
            .align_center()
            .no_shrink()
            .bg(acc.lerp(Color::WHITE, 0.12 * ph))
            .scale(ps)
            .child(icon(if is_playing { "pause" } else { "play" }, 14.0, BG))
            .child(text(if is_playing { "Pause" } else { "Play Flow" }, bold(14.0, BG)));

        let mix_id = id("home-shuffle-mix");
        let mix_h = hover(ui, mix_id);
        let mix_s = bounce(ui, mix_id, 1.03, 0.96);
        let mut mix_btn = row()
            .id(mix_id)
            .h(42.0)
            .px(18.0)
            .gap(8.0)
            .radius(11.0)
            .align_center()
            .no_shrink()
            .bg(if lg { Color::WHITE.with_alpha(0.10 + 0.08 * mix_h) } else { SURFACE.lerp(Color::WHITE, 0.08 + 0.08 * mix_h) })
            .stroke(1.0, if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.10) })
            .scale(mix_s)
            .child(icon("shuffle", 14.5, TEXT))
            .child(text("Shuffle", bold(13.5, TEXT)));
        if lg {
            mix_btn = mix_btn.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat());
        }

        let left_stage = col()
            .w_full()
            .h_full()
            .justify_center()
            .gap(12.0)
            .pad(24.0, 28.0, 24.0, 32.0)
            .child(
                row()
                    .gap(7.0)
                    .align_center()
                    .child(div().size(6.0, 6.0).radius(3.0).bg(acc))
                    .child(text(self.greeting.clone(), bold(12.5, TEXT_SECONDARY).tracking(0.01))),
            )
            .child(
                row()
                    .gap(12.0)
                    .align_end()
                    .child(text("Cadenza", bold(44.0, TEXT).tracking(-0.045).line_height(1.0)))
                    .child(text("Flow", bold(44.0, acc).tracking(-0.045).line_height(1.0))),
            )
            .child(
                text("An endless stream tuned to your listening history and taste.", font(13.5, TEXT_SECONDARY))
                    .max_w(420.0),
            )
            .child(row().gap(10.0).align_center().margin(6.0, 0.0, 0.0, 0.0).child(play_btn).child(mix_btn));

        let mut banner_card = div()
            .w_full()
            .h(card_h)
            .radius(20.0)
            .clip()
            .shadow(14.0, 36.0, Color::BLACK.with_alpha(0.36))
            .child(stage_bg)
            .child(cadenza_emblem)
            .child(left_stage);
        if lg {
            banner_card = banner_card.glass(crate::theme::liquid_blur() * 0.6, crate::theme::liquid_sat());
        }

        div()
            .w_full()
            .h(hero_h)
            .no_shrink()
            .pad(44.0, frame.gutter, 12.0, frame.content_x)
            .child(banner_card)
    }
}

fn is_spam_title(title: &str) -> bool {
    let l = title.to_lowercase();
    l.contains("top hits 202") || l.contains("best english songs") || l.contains("trending music 202") || l.contains("nonstop") || l.len() > 68
}

fn as_song(item: &YTItem) -> Option<&SongItem> {
    match item {
        YTItem::Song(s) => Some(s),
        _ => None,
    }
}

fn signature(greeting: &str, page: Option<&HomePage>, current: Option<&SongItem>, personal: Personal<'_>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |s: &str| {
        for b in s.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    };
    mix(greeting);
    if let Some(c) = current {
        mix(&c.id);
    }
    if let Some(r) = personal.recent {
        mix(&r.id);
    }
    for s in personal.gacha.iter().take(6) {
        mix(&s.id);
    }
    for sec in personal.picks.iter().take(6) {
        mix(&sec.title);
        if let Some(first) = sec.items.first().and_then(as_song) {
            mix(&first.id);
        }
    }
    if let Some(p) = page {
        for sec in p.sections.iter().take(4) {
            mix(&sec.title);
        }
    }
    h
}
