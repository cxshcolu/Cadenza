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
    StartFlow(Vec<SongItem>, String),
    TogglePlay,
    Open(super::Opened),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlowSource {
    YourTaste,
    Recommended,
    Discovery,
    Throwbacks,
}

impl FlowSource {
    const ALL: [Self; 4] = [Self::YourTaste, Self::Recommended, Self::Discovery, Self::Throwbacks];
    fn label(self) -> &'static str {
        match self {
            Self::YourTaste => "Your Taste",
            Self::Recommended => "Recommended",
            Self::Discovery => "Discovery Mix",
            Self::Throwbacks => "Throwbacks",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlowMood {
    All,
    Chill,
    LateNight,
    Hype,
    Focus,
    Rnb,
    HipHop,
    Pop,
    Indie,
}

impl FlowMood {
    const ALL: [Self; 9] = [
        Self::All,
        Self::Chill,
        Self::LateNight,
        Self::Hype,
        Self::Focus,
        Self::Rnb,
        Self::HipHop,
        Self::Pop,
        Self::Indie,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::All => "All Vibes",
            Self::Chill => "Chill",
            Self::LateNight => "Late Night",
            Self::Hype => "Hype",
            Self::Focus => "Focus",
            Self::Rnb => "R&B",
            Self::HipHop => "Hip-Hop",
            Self::Pop => "Pop",
            Self::Indie => "Indie",
        }
    }
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::All => &[],
            Self::Chill => &["chill", "lofi", "lo-fi", "acoustic", "soft", "dream", "slow", "calm"],
            Self::LateNight => &["night", "midnight", "moon", "dark", "after", "r&b", "soul", "sza", "weeknd", "frank", "party"],
            Self::Hype => &["hype", "remix", "club", "party", "trap", "rage", "carti", "travis", "future", "fast", "up"],
            Self::Focus => &["focus", "study", "instrumental", "piano", "ambient", "classical", "lofi"],
            Self::Rnb => &["r&b", "soul", "sza", "chris brown", "usher", "weeknd", "brent", "frank", "summer"],
            Self::HipHop => &["hip", "rap", "drake", "kendrick", "carti", "future", "travis", "lil", "post malone", "eminem"],
            Self::Pop => &["pop", "taylor", "ariana", "billie", "sabrina", "bruno", "dua", "newjeans", "k-pop"],
            Self::Indie => &["indie", "alt", "rock", "arctic", "tame", "clairo", "mac", "cigarettes"],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlowFreshness {
    Familiar,
    Balanced,
    Fresh,
}

impl FlowFreshness {
    const ALL: [Self; 3] = [Self::Familiar, Self::Balanced, Self::Fresh];
    fn label(self) -> &'static str {
        match self {
            Self::Familiar => "Familiar",
            Self::Balanced => "Balanced",
            Self::Fresh => "Mostly New",
        }
    }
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
    taste_pool: Vec<SongItem>,
    rec_pool: Vec<SongItem>,
    feed_pool: Vec<SongItem>,
    recent_shuffles: Vec<String>,
    vibe_open: bool,
    flow_source: FlowSource,
    flow_mood: FlowMood,
    flow_freshness: FlowFreshness,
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
            taste_pool: Vec::new(),
            rec_pool: Vec::new(),
            feed_pool: Vec::new(),
            recent_shuffles: Vec::new(),
            vibe_open: false,
            flow_source: FlowSource::YourTaste,
            flow_mood: FlowMood::All,
            flow_freshness: FlowFreshness::Balanced,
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

    pub fn height(&self, _viewport_h: f32) -> f32 {
        let base = if crate::system::MOBILE { 268.0 } else { 304.0 };
        if self.vibe_open {
            base + if crate::system::MOBILE { 286.0 } else { 224.0 }
        } else {
            base
        }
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
        self.taste_pool = personal.gacha.iter().filter(|s| !s.id.is_empty()).cloned().collect();
        if let Some(rec) = personal.recent {
            if !self.taste_pool.iter().any(|s| s.id == rec.id) {
                self.taste_pool.insert(0, rec.clone());
            }
        }
        self.rec_pool = personal
            .picks
            .iter()
            .flat_map(|sec| sec.items.iter().filter_map(as_song))
            .filter(|s| !s.id.is_empty() && !is_spam_title(&s.title))
            .cloned()
            .collect();
        self.feed_pool = page
            .map(|p| {
                p.sections
                    .iter()
                    .flat_map(|sec| sec.items.iter().filter_map(as_song))
                    .filter(|s| !s.id.is_empty() && !is_spam_title(&s.title))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.index = 0;
    }

    fn build_flow_queue(&mut self, cur_id: &str, now: f32) -> Vec<SongItem> {
        let mut ordered: Vec<SongItem> = Vec::with_capacity(64);
        let mut seen = HashSet::new();
        fn push_unique(ordered: &mut Vec<SongItem>, seen: &mut HashSet<String>, list: &[SongItem]) {
            for s in list {
                if !s.id.is_empty() && seen.insert(s.id.clone()) {
                    ordered.push(s.clone());
                }
            }
        }
        match self.flow_source {
            FlowSource::YourTaste => {
                push_unique(&mut ordered, &mut seen, &self.taste_pool);
                push_unique(&mut ordered, &mut seen, &self.rec_pool);
                push_unique(&mut ordered, &mut seen, &self.feed_pool);
            }
            FlowSource::Recommended => {
                push_unique(&mut ordered, &mut seen, &self.rec_pool);
                push_unique(&mut ordered, &mut seen, &self.feed_pool);
                push_unique(&mut ordered, &mut seen, &self.taste_pool);
            }
            FlowSource::Discovery => {
                // interleave taste + fresh discovery
                let max_len = self.rec_pool.len().max(self.feed_pool.len()).max(self.taste_pool.len());
                for i in 0..max_len {
                    if let Some(s) = self.rec_pool.get(i) {
                        if seen.insert(s.id.clone()) {
                            ordered.push(s.clone());
                        }
                    }
                    if let Some(s) = self.feed_pool.get(i) {
                        if seen.insert(s.id.clone()) {
                            ordered.push(s.clone());
                        }
                    }
                    if let Some(s) = self.taste_pool.get(i) {
                        if seen.insert(s.id.clone()) {
                            ordered.push(s.clone());
                        }
                    }
                }
            }
            FlowSource::Throwbacks => {
                let mut rev_taste = self.taste_pool.clone();
                rev_taste.reverse();
                push_unique(&mut ordered, &mut seen, &rev_taste);
                push_unique(&mut ordered, &mut seen, &self.shuffle_pool);
            }
        }
        if ordered.is_empty() {
            push_unique(&mut ordered, &mut seen, &self.shuffle_pool);
            push_unique(&mut ordered, &mut seen, &self.quick_picks);
        }

        // Apply Freshness preference (Familiar puts taste_pool first; Fresh puts feed/rec first)
        if self.flow_freshness == FlowFreshness::Fresh {
            let taste_ids: HashSet<String> = self.taste_pool.iter().map(|s| s.id.clone()).collect();
            ordered.sort_by_key(|s| if taste_ids.contains(&s.id) { 1u8 } else { 0u8 });
        } else if self.flow_freshness == FlowFreshness::Familiar {
            let taste_ids: HashSet<String> = self.taste_pool.iter().map(|s| s.id.clone()).collect();
            ordered.sort_by_key(|s| if taste_ids.contains(&s.id) { 0u8 } else { 1u8 });
        }

        // Prioritize tracks matching the chosen Mood / Genre keywords
        let kws = self.flow_mood.keywords();
        if !kws.is_empty() {
            let mut matched = Vec::new();
            let mut rest = Vec::new();
            for s in ordered {
                let hay = format!("{} {}", s.title.to_lowercase(), s.artist_names().to_lowercase());
                if kws.iter().any(|k| hay.contains(k)) {
                    matched.push(s);
                } else {
                    rest.push(s);
                }
            }
            matched.extend(rest);
            ordered = matched;
        }

        // Light Fisher-Yates shuffle within the top window so every Flow start feels fresh
        let n = ordered.len().min(30);
        let seed = (now.to_bits() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (n as u64);
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(seed | 1);
        for i in (1..n).rev() {
            self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let j = ((self.rng >> 33) as usize) % (i + 1);
            ordered.swap(i, j);
        }
        // Avoid repeating the currently playing track as #1
        if ordered.len() > 1 && ordered[0].id == cur_id {
            ordered.swap(0, 1);
        }
        ordered.truncate(30);
        ordered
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
            let cur_id = current.map(|c| c.id.as_str()).unwrap_or("");
            let queue = self.build_flow_queue(cur_id, now);
            if !queue.is_empty() {
                let msg = format!("Flow · {} · {}", self.flow_source.label(), self.flow_mood.label());
                return HeroAction::StartFlow(queue, msg);
            }
            if let Some(item) = self.spotlights.first() {
                return HeroAction::Play(item.song.clone());
            }
        }
        if ui.clicked(id("home-shuffle-mix")) || ui.clicked(id("flow-vibe-done")) {
            self.vibe_open = !self.vibe_open;
            return HeroAction::None;
        }
        if self.vibe_open {
            for (i, src) in FlowSource::ALL.into_iter().enumerate() {
                if ui.clicked(id_at("flow-src", i)) {
                    self.flow_source = src;
                }
            }
            for (i, mood) in FlowMood::ALL.into_iter().enumerate() {
                if ui.clicked(id_at("flow-mood", i)) {
                    self.flow_mood = mood;
                }
            }
            for (i, fresh) in FlowFreshness::ALL.into_iter().enumerate() {
                if ui.clicked(id_at("flow-fresh", i)) {
                    self.flow_freshness = fresh;
                }
            }
            if ui.clicked(id("flow-vibe-apply")) {
                self.vibe_open = false;
                let cur_id = current.map(|c| c.id.as_str()).unwrap_or("");
                let queue = self.build_flow_queue(cur_id, now);
                if !queue.is_empty() {
                    let msg = format!("Flow · {} · {}", self.flow_source.label(), self.flow_mood.label());
                    return HeroAction::StartFlow(queue, msg);
                }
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
        let mobile = crate::system::MOBILE || frame.width < 560.0;
        let top_pad = if mobile { 44.0 } else { 36.0 };
        let bot_pad = 10.0;
        let card_h = if mobile { 142.0 } else { 196.0 };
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

            let cx = if mobile {
                r.right() - 52.0
            } else {
                r.right() - (r.w * 0.23).clamp(145.0, 250.0)
            };
            let cy = if mobile { r.bottom() - 48.0 } else { r.y + r.h * 0.50 };

            // Ambient reactive halo behind the Cadenza emblem
            let glow_r = if mobile { 78.0 + 5.0 * breathe + bass * 20.0 } else { 138.0 + 10.0 * breathe + bass * 44.0 };
            p.scene.soft(
                Rect::new(cx - glow_r, cy - glow_r, glow_r * 2.0, glow_r * 2.0),
                glow_r,
                if mobile { 54.0 } else { 96.0 },
                acc.with_alpha((0.12 + 0.04 * breathe + raw_energy * 0.18) * if mobile { 0.65 } else { 1.0 }),
            );

            // Unique Cadenza reactive acoustic light-slab horizon (vertical ribbons — NOT dots!)
            let count = if mobile { 13i32 } else { 29i32 };
            let pitch = if mobile { 7.0_f32 } else { 10.0_f32 };
            let total_w = (count - 1) as f32 * pitch;
            let x0 = cx - total_w * 0.5;
            let alpha_scale = if mobile { 0.30 } else { 1.0 };
            let h_scale = if mobile { 0.48 } else { 1.0 };
            for i in 0..count {
                let nx = (i as f32 / (count - 1) as f32) * 2.0 - 1.0;
                let dist = nx.abs();
                let env = (1.0 - dist * dist).clamp(0.0, 1.0).powf(0.85);
                let center_pocket = if dist < 0.36 { 0.38 + 0.62 * (dist / 0.36) } else { 1.0 };
                let band_idx = ((dist * 15.0).round() as usize).min(15);
                let b = if playing { live_bands[band_idx].clamp(0.0, 1.0) } else { 0.0 };

                let wave_h = if playing {
                    let ripple = ((time * 3.4 - dist * 5.2).sin() * 0.5 + 0.5) * 14.0;
                    (20.0 + env * (42.0 + b * 104.0 + ripple)) * center_pocket * h_scale
                } else {
                    let calm = ((time * 1.15 - dist * 3.4).sin() * 0.5 + 0.5) * 10.0;
                    (15.0 + env * (42.0 + calm)) * center_pocket * h_scale
                };

                let slab_w = 2.6 + env * 1.2;
                let bx = x0 + i as f32 * pitch - slab_w * 0.5;
                let by = cy - wave_h * 0.5;
                let col = acc.lerp(Color::WHITE, (0.20 + 0.45 * env + b * 0.30).clamp(0.0, 0.85));
                let alpha = ((0.14 + 0.38 * env + b * 0.38) * (0.45 + 0.55 * center_pocket) * alpha_scale).clamp(0.0, 0.88);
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
        let logo_scale = 1.0 + 0.025 * breathe + bass * 0.11;
        let logo_col = acc.lerp(Color::WHITE, (0.55 + raw_energy * 0.35).clamp(0.0, 0.96));
        let cadenza_emblem = if mobile {
            row()
                .size(48.0, 48.0)
                .center()
                .absolute(None, Some(18.0), Some(22.0), None)
                .scale(logo_scale)
                .child(icon("cadenza", 40.0, logo_col.with_alpha(0.36 + 0.18 * raw_energy)))
        } else {
            row()
                .size(116.0, 116.0)
                .center()
                .absolute(Some(card_h * 0.50 - 58.0), Some((emblem_right - 12.0).max(22.0)), None, None)
                .scale(logo_scale)
                .child(icon("cadenza", 96.0, logo_col.with_alpha(0.88 + 0.12 * raw_energy)))
        };

        let play_id = id("home-spot-play");
        let ph = hover(ui, play_id);
        let ps = bounce(ui, play_id, 1.03, 0.95);
        let play_btn = row()
            .id(play_id)
            .h(if mobile { 38.0 } else { 42.0 })
            .px(if mobile { 18.0 } else { 24.0 })
            .gap(8.0)
            .radius(11.0)
            .align_center()
            .no_shrink()
            .bg(acc.lerp(Color::WHITE, 0.12 * ph))
            .scale(ps)
            .child(icon("play", 13.5, BG))
            .child(text("Play Flow", bold(if mobile { 13.5 } else { 14.0 }, BG)));

        let mix_id = id("home-shuffle-mix");
        let mix_h = hover(ui, mix_id);
        let mix_s = bounce(ui, mix_id, 1.03, 0.96);
        let mut mix_btn = row()
            .id(mix_id)
            .h(if mobile { 38.0 } else { 42.0 })
            .px(if mobile { 14.0 } else { 18.0 })
            .gap(7.0)
            .radius(11.0)
            .align_center()
            .no_shrink()
            .bg(if self.vibe_open {
                acc.with_alpha(0.22)
            } else if lg {
                Color::WHITE.with_alpha(0.10 + 0.08 * mix_h)
            } else {
                SURFACE.lerp(Color::WHITE, 0.08 + 0.08 * mix_h)
            })
            .stroke(
                1.0,
                if self.vibe_open {
                    acc.with_alpha(0.65)
                } else if lg {
                    crate::theme::liquid_rim()
                } else {
                    Color::WHITE.with_alpha(0.10)
                },
            )
            .scale(mix_s)
            .child(icon("sparkles", 14.0, if self.vibe_open { acc } else { TEXT }))
            .child(text(if mobile { "Vibe" } else { "Switch Vibe" }, bold(13.5, if self.vibe_open { acc } else { TEXT })));
        if lg && !self.vibe_open {
            mix_btn = mix_btn.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat());
        }

        let flow_desc = if mobile {
            format!("{} · {}", self.flow_source.label(), self.flow_mood.label())
        } else {
            format!(
                "Endless music tuned to your taste · {} · {}",
                self.flow_source.label(),
                self.flow_mood.label()
            )
        };
        let title_size = if mobile { 28.0 } else { 42.0 };
        let left_stage = col()
            .w_full()
            .h_full()
            .justify_center()
            .gap(if mobile { 6.0 } else { 10.0 })
            .pad(
                if mobile { 14.0 } else { 24.0 },
                if mobile { 16.0 } else { 28.0 },
                if mobile { 14.0 } else { 24.0 },
                if mobile { 18.0 } else { 32.0 },
            )
            .child(text("Flow", bold(title_size, TEXT).tracking(-0.045).line_height(1.0)))
            .child(text(flow_desc, font(if mobile { 12.5 } else { 13.5 }, TEXT_SECONDARY).lines(1)).max_w(440.0))
            .child(row().gap(10.0).align_center().margin(if mobile { 6.0 } else { 8.0 }, 0.0, 0.0, 0.0).child(play_btn).child(mix_btn));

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

        // Greeting header cleanly ABOVE the Flow card so it never truncates or crowds the banner
        let greeting_header = row()
            .w_full()
            .align_center()
            .margin(0.0, 0.0, 12.0, 2.0)
            .child(text(self.greeting.clone(), bold(if mobile { 21.0 } else { 24.0 }, TEXT).tracking(-0.03).lines(2)));

        // Expandable Switch Vibe settings panel for Flow recommendations
        let vibe_panel = self.vibe_open.then(|| {
            let chip = |ui: &mut Ui, me: crate::ui::Id, label: &'static str, active: bool| {
                let h = hover(ui, me);
                row()
                    .id(me)
                    .h(30.0)
                    .px(11.0)
                    .radius(9.0)
                    .center()
                    .no_shrink()
                    .bg(if active { acc } else { Color::WHITE.with_alpha(0.07 + 0.07 * h) })
                    .child(text(label, bold(12.0, if active { BG } else { TEXT_SECONDARY.lerp(TEXT, h) })))
            };
            let mut src_row = row().w_full().wrap().gap(6.0);
            for (i, src) in FlowSource::ALL.into_iter().enumerate() {
                src_row = src_row.child(chip(ui, id_at("flow-src", i), src.label(), self.flow_source == src));
            }
            let mut mood_row = row().w_full().wrap().gap(6.0);
            for (i, mood) in FlowMood::ALL.into_iter().enumerate() {
                mood_row = mood_row.child(chip(ui, id_at("flow-mood", i), mood.label(), self.flow_mood == mood));
            }
            let mut fresh_row = row().w_full().wrap().gap(6.0);
            for (i, fresh) in FlowFreshness::ALL.into_iter().enumerate() {
                fresh_row = fresh_row.child(chip(ui, id_at("flow-fresh", i), fresh.label(), self.flow_freshness == fresh));
            }
            let apply_h = hover(ui, id("flow-vibe-apply"));
            let mut card = col()
                .w_full()
                .p(16.0)
                .gap(10.0)
                .radius(18.0)
                .margin(10.0, 0.0, 0.0, 0.0)
                .bg(if lg { Color::hex(0x131722).with_alpha(0.76) } else { SURFACE.with_alpha(0.95) })
                .stroke(1.0, if lg { crate::theme::liquid_rim() } else { Color::WHITE.with_alpha(0.10) })
                .child(text("SOURCE", bold(10.5, TEXT_SECONDARY).tracking(0.08)))
                .child(src_row)
                .child(text("MOOD & GENRE", bold(10.5, TEXT_SECONDARY).tracking(0.08)).margin(2.0, 0.0, 0.0, 0.0))
                .child(mood_row)
                .child(text("DISCOVERY BALANCE", bold(10.5, TEXT_SECONDARY).tracking(0.08)).margin(2.0, 0.0, 0.0, 0.0))
                .child(fresh_row)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .align_center()
                        .margin(4.0, 0.0, 0.0, 0.0)
                        .child(
                            row()
                                .id(id("flow-vibe-done"))
                                .h(34.0)
                                .px(14.0)
                                .radius(10.0)
                                .center()
                                .bg(Color::WHITE.with_alpha(0.07))
                                .child(text("Close", bold(12.5, TEXT_SECONDARY))),
                        )
                        .child(
                            row()
                                .id(id("flow-vibe-apply"))
                                .h(34.0)
                                .px(16.0)
                                .gap(6.0)
                                .radius(10.0)
                                .center()
                                .bg(acc.lerp(Color::WHITE, 0.10 * apply_h))
                                .child(icon("play", 11.5, BG))
                                .child(text("Play This Vibe", bold(12.5, BG))),
                        ),
                );
            if lg {
                card = card.glass(crate::theme::liquid_blur().min(16.0), crate::theme::liquid_sat()).clip();
            }
            card
        });

        col()
            .w_full()
            .no_shrink()
            .pad(top_pad, frame.gutter, bot_pad, frame.content_x)
            .child(greeting_header)
            .child(banner_card)
            .child_opt(vibe_panel)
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
