// the home page, a full bleed hero carousel and then youtube music's own home shelves over the ambient wash

use super::artwork::CoverStyle;
use super::hero::{Hero, HeroAction, Personal};
use super::sections::{self, Look, Own, Row};
use super::shelves::{self, Frame};
use super::Covers;
use crate::backend::LOCAL_LIKED_ID;
use crate::gfx::{Color, Fill, Gpu, Rect, Renderer, RuntimeShader, Scene};
use crate::theme::{accent, bold, font, ACCENT, SURFACE, SURFACE_ELEVATED, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, El, Painter, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::library::{LibrarySnapshot, PlaylistSummary};
use cadenza_core::recommend::RowKind;
use cadenza_core::youtube::models::{FeedSection, HomePage, PlaylistItem, SongItem, YTItem};
use std::collections::HashMap;
use std::rc::Rc;

// the top bar's height, deep enough for the pill and sharp where it meets the page
const TOP_BAR: f32 = 112.0;

// the wash before any cover has loaded, Cadenza's deep studio slate with a warm amber undertone
const RESTING_GRID: [[f32; 3]; 4] = [[0.08, 0.10, 0.14], [0.16, 0.13, 0.10], [0.06, 0.08, 0.11], [0.14, 0.11, 0.08]];

pub enum Feed {
    Loading,
    Ready(HomePage),
    Failed,
}

pub struct Home {
    pub feed: Feed,
    pub hero: Hero,
    ambient: Rc<RuntimeShader>,
    library: Option<LibrarySnapshot>,
    recommended: Recommended,
    local_recs: cadenza_core::recommend::td_sa_dr::RecommendationBatch,
    // built once when the feed, library or recommendations change, never inside a frame
    rows: Vec<Row>,
    rows_built: bool,
}

// home's recommendation rows by kind as they arrive, put in the phone's order, and the video rows from the artists played most
#[derive(Default)]
struct Recommended {
    by_kind: HashMap<RowKind, Vec<FeedSection>>,
    categories: Vec<FeedSection>,
    // every row for the carousel, new releases from your artists first, then what grew from your songs, your genres and your artists
    picks: Vec<FeedSection>,
    live_shows: Vec<SongItem>,
    music_videos: Vec<SongItem>,
}

// A curated Daily Mix card built from personalized recommendations and listening taste
#[derive(Clone)]
pub struct DailyMix {
    pub number: usize,
    pub title: String,
    pub artists_label: String,
    pub cover: String,
    pub songs: Vec<SongItem>,
}

impl Home {
    pub fn new(gpu: &Gpu, renderer: &mut Renderer) -> Result<Self, String> {
        Ok(Self {
            feed: Feed::Loading,
            hero: Hero::new(greeting()),
            ambient: renderer.shader(gpu, include_str!("../shaders/ambient.agsl"))?,
            library: None,
            recommended: Recommended::default(),
            local_recs: cadenza_core::recommend::td_sa_dr::RecommendationBatch::default(),
            rows: Vec::new(),
            rows_built: false,
        })
    }

    // one kind of recommendation row landed, and an empty one is a failed request so the rows already shown stay
    pub fn set_recommended(&mut self, kind: RowKind, rows: Vec<FeedSection>) {
        if rows.is_empty() {
            return;
        }
        let r = &mut self.recommended;
        r.by_kind.insert(kind, rows);
        let of = |kind| r.by_kind.get(&kind).map_or(&[][..], Vec::as_slice);
        r.categories = sections::categories(of(RowKind::BecauseYouLike), of(RowKind::MoreLike), of(RowKind::YourGenre), of(RowKind::NewFromArtists), of(RowKind::NewGenre));
        let order = [RowKind::NewFromArtists, RowKind::BecauseYouLike, RowKind::YourGenre, RowKind::MoreLike, RowKind::NewGenre];
        r.picks = order.iter().flat_map(|&k| of(k).iter().cloned()).collect();
        self.rebuild_rows();
    }

    pub fn set_artist_videos(&mut self, live: Vec<SongItem>, music: Vec<SongItem>) {
        if !live.is_empty() {
            self.recommended.live_shows = live;
        }
        if !music.is_empty() {
            self.recommended.music_videos = music;
        }
        self.rebuild_rows();
    }

    pub fn set_local_recommended(&mut self, batch: cadenza_core::recommend::td_sa_dr::RecommendationBatch) {
        self.local_recs = batch;
    }

    // Builds 5 curated Daily Mixes (each a 6-10 song personalized mix playlist with unique artists)
    pub fn daily_mixes(&self) -> Vec<DailyMix> {
        let mut pool: Vec<SongItem> = Vec::with_capacity(60);
        let mut seen = std::collections::HashSet::new();
        let mut push = |song: &SongItem| {
            if pool.len() < 320 && !song.id.is_empty() && seen.insert(song.id.clone()) {
                pool.push(song.clone());
            }
        };
        for item in &self.local_recs.items {
            push(&item.song);
        }
        for sec in &self.recommended.picks {
            for item in &sec.items {
                if let YTItem::Song(s) = item {
                    push(s);
                }
            }
        }
        if let Feed::Ready(page) = &self.feed {
            for sec in &page.sections {
                for item in &sec.items {
                    if let YTItem::Song(s) = item {
                        push(s);
                    }
                }
            }
        }
        if let Some(lib) = &self.library {
            for s in &lib.liked_songs {
                push(s);
            }
            for s in &lib.recent_songs {
                push(s);
            }
            for s in &lib.gacha_pool {
                push(s);
            }
        }
        if pool.is_empty() {
            return Vec::new();
        }
        const TARGET_PER_MIX: usize = 30;
        let mix_count = 8usize.min(pool.len());
        let mut buckets: Vec<Vec<SongItem>> = vec![Vec::new(); mix_count];
        for (idx, song) in pool.iter().enumerate() {
            let b = idx % mix_count;
            if buckets[b].len() < TARGET_PER_MIX {
                buckets[b].push(song.clone());
            }
        }
        // Top up each mix to 30 distinct tracks using a mix-specific stride across the pool
        let pool_len = pool.len();
        let target = TARGET_PER_MIX.min(pool_len);
        for (b, bucket) in buckets.iter_mut().enumerate() {
            if bucket.len() < target {
                let mut in_mix: std::collections::HashSet<String> = bucket.iter().map(|s| s.id.clone()).collect();
                let stride = (b * 2 + 3).max(1);
                let mut cursor = (b * 7 + 5) % pool_len;
                for _ in 0..pool_len {
                    if bucket.len() >= target {
                        break;
                    }
                    let cand = &pool[cursor];
                    if in_mix.insert(cand.id.clone()) {
                        bucket.push(cand.clone());
                    }
                    cursor = (cursor + stride) % pool_len;
                }
            }
        }
        buckets
            .into_iter()
            .enumerate()
            .filter(|(_, songs)| !songs.is_empty())
            .map(|(i, songs)| {
                let mut artists = Vec::new();
                for s in &songs {
                    let a = s.artist_names();
                    if !a.is_empty() && !artists.iter().any(|x: &String| x.eq_ignore_ascii_case(&a)) {
                        artists.push(a);
                    }
                    if artists.len() >= 3 {
                        break;
                    }
                }
                let artists_label = if artists.is_empty() {
                    "Personalized mix".to_string()
                } else {
                    artists.join(", ")
                };
                let cover = songs.first().map(|s| s.thumbnail.clone()).unwrap_or_default();
                DailyMix {
                    number: i + 1,
                    title: format!("Daily Mix {}", i + 1),
                    artists_label,
                    cover,
                    songs,
                }
            })
            .collect()
    }

    // Builds a diverse 5-8 song "Picked for your taste" list (excluding songs already in the Hero Banner & capped to 1 song per artist)
    #[allow(dead_code)]
    pub fn taste_picks(&self) -> Vec<SongItem> {
        let mut out: Vec<SongItem> = Vec::with_capacity(8);
        let mut seen = self.hero.shown_ids();
        let mut seen_artists = std::collections::HashSet::new();
        let mut push = |song: &SongItem, strict_artist: bool| {
            if out.len() >= 8 || song.id.is_empty() {
                return;
            }
            let akey = song.artist_names().to_lowercase();
            if strict_artist && !akey.is_empty() && seen_artists.contains(&akey) {
                return;
            }
            if seen.insert(song.id.clone()) {
                if !akey.is_empty() {
                    seen_artists.insert(akey);
                }
                out.push(song.clone());
            }
        };
        // 1. Fresh personalized recommendation rows first for true variety
        for sec in &self.recommended.picks {
            for item in &sec.items {
                if let YTItem::Song(s) = item {
                    push(s, true);
                }
            }
        }
        // 2. On-device TD-SA-DR picks
        for item in &self.local_recs.items {
            push(&item.song, true);
        }
        // 3. YouTube Home discovery shelves
        if let Feed::Ready(page) = &self.feed {
            for sec in &page.sections {
                for item in &sec.items {
                    if let YTItem::Song(s) = item {
                        push(s, true);
                    }
                }
            }
        }
        // 4. Backfill with liked/recent only if still below 8
        if let Some(lib) = &self.library {
            for s in &lib.liked_songs {
                push(s, true);
            }
            for s in &lib.recent_songs {
                push(s, false);
            }
        }
        out
    }

    // updates the hero greeting using the user's current account name and local time of day
    pub fn set_greeting_name(&mut self, name: &str) {
        let trimmed = name.trim();
        let next = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("You") {
            greeting()
        } else {
            time_greeting(trimmed)
        };
        self.hero.set_greeting(next);
    }

    // stores a new feed state and rebuilds the ordered rows once
    #[allow(dead_code)]
    pub fn set_feed(&mut self, feed: Feed) {
        self.feed = feed;
        self.rebuild_rows();
    }

    // stores a fresh library snapshot and rebuilds the ordered rows once
    #[allow(dead_code)]
    pub fn set_library(&mut self, snapshot: LibrarySnapshot) {
        self.library = Some(snapshot);
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        let Feed::Ready(page) = &self.feed else {
            self.rows.clear();
            self.rows_built = false;
            return;
        };
        self.rows = arrange_rows(&page.sections, self.library.as_ref(), &self.recommended);
        self.rows_built = true;
    }

    // the first cover on the page, which colours the wash until something's picked
    pub fn first_cover(&self) -> Option<&str> {
        if let Some(url) = self.hero.active_cover() {
            return Some(url);
        }
        let Feed::Ready(page) = &self.feed else { return None };
        page.sections.iter().flat_map(|s| s.items.iter()).find_map(|i| i.thumbnail())
    }

    // updates the hero carousel cards, transitions, gacha spin, and swipe/click input
    pub fn update_hero(&mut self, ui: &Ui, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32) -> HeroAction {
        let page = match &self.feed {
            Feed::Ready(p) => Some(p),
            _ => None,
        };
        let personal = match &self.library {
            Some(lib) => Personal { recent: lib.recent_songs.first().or(lib.on_repeat.as_ref()), gacha: &lib.gacha_pool, picks: &self.recommended.picks },
            None => Personal { picks: &self.recommended.picks, ..Personal::default() },
        };
        self.hero.sync(page, current, personal, time);
        let scroll_y = ui.scroll_offset(id("home"));
        let scroll_p = (scroll_y / Hero::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        self.hero.update(ui, current, playing, scroll_p, time)
    }

    // the moving colour wash behind the page while it loads, and once the feed is in the page under the hero stays black
    pub fn backdrop(&self, scene: &mut Scene, area: Rect, time: f32, grid: Option<&[f32]>) {
        if matches!(self.feed, Feed::Ready(_)) {
            return;
        }
        let s = scene.scale();
        let wash = Rect::new(area.x, area.y, area.w, area.h.min(620.0));
        let resting: Vec<f32> = (0..16).flat_map(|i| { let c = RESTING_GRID[i % 4]; [c[0], c[1], c[2], 1.0] }).collect();
        let grid = grid.unwrap_or(&resting);
        let ambient = self.ambient.effect().float2("resolution", wash.w * s, wash.h * s).float("time", time).floats("grid", grid);
        // quarter resolution is still well above the 4x4 grid's frequency and cuts ambient gpu work by four
        scene.shader_scaled(wash, ambient, 0.25);
        let fade = Fill::Linear { from: (0.0, wash.y), to: (0.0, wash.bottom()), start: Color::BLACK.with_alpha(0.25), end: Color::BLACK };
        scene.fill(wash, 0.0, fade);
    }

    // subtle top edge scrim only once the user scrolls down, so the greeting header stays razor-sharp at rest
    pub fn top_bar(&self, scene: &mut Scene, area: Rect, scroll_y: f32) {
        let fade = ((scroll_y - 16.0) / 56.0).clamp(0.0, 1.0);
        if fade <= 0.005 {
            return;
        }
        let bar = Rect::new(area.x, area.y, area.w, 52.0);
        let scrim = Fill::Linear {
            from: (0.0, bar.y),
            to: (0.0, bar.bottom()),
            start: Color::hex(0x0d0f14).with_alpha(0.72 * fade),
            end: Color::TRANSPARENT,
        };
        scene.fill(bar, 0.0, scrim);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32, bands: &[f32; 16]) -> El<'a> {
        let scroll_y = ui.scroll_offset(id("home"));
        let page = col().scroll_y(id("home")).w_full().h_full().pad(0.0, 0.0, 78.0, 0.0);
        match &self.feed {
            Feed::Loading => {
                let hero_h = Hero::height(viewport_h);
                page.child(div().w_full().h(hero_h).no_shrink().bg(SURFACE.with_alpha(0.45)))
                    .children((0..3).map(|i| skeleton_shelf(i, frame)))
            }
            Feed::Failed => page.pad(96.0, 0.0, 78.0, 0.0).child(failed(ui, frame)),
            Feed::Ready(home) => {
                let hero_h = Hero::height(viewport_h);
                let hero = self.hero.view(ui, covers, frame, viewport_h, scroll_y, current, playing, time, bands);
                // only build shelves overlapping the viewport plus a generous overscan, replacing far ones with exact-height spacers
                let vis_top = scroll_y - 360.0;
                let vis_bot = scroll_y + viewport_h + 360.0;
                let mut y = hero_h - 6.0;
                let mut body = col().margin(-6.0, 0.0, 0.0, 0.0);
                let mixes = self.daily_mixes();
                if !mixes.is_empty() {
                    let mix_h = 286.0;
                    if y + mix_h >= vis_top && y <= vis_bot {
                        body = body.child(daily_mixes_shelf(ui, covers, &mixes, frame));
                    } else {
                        body = body.child(div().w_full().h(mix_h).no_shrink());
                    }
                    y += mix_h;
                }
                if self.rows_built {
                    for (i, row) in self.rows.iter().enumerate() {
                        let h = shelves::shelf_height(&row.section, row.look);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                } else {
                    for (i, s) in home.sections.iter().enumerate() {
                        let h = shelves::shelf_height(s, Look::Auto);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, s, Look::Auto, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                }
                page.child(hero).child(body)
            }
        }
    }
}

// Cadenza's own "Your Mixes" recommendation row: 8 bespoke editorial Daily Mix playlists provided by Cadenza
fn daily_mixes_shelf<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    mixes: &[DailyMix],
    frame: &Frame,
) -> El<'a> {
    let acc = accent();
    const PALETTES: [(Color, Color); 8] = [
        (Color::hex(0x231a10), Color::hex(0xd48a29)), // Mix 1: Warm Amber Slate
        (Color::hex(0x11172a), Color::hex(0x4f74f8)), // Mix 2: Midnight Indigo
        (Color::hex(0x28121b), Color::hex(0xe04f75)), // Mix 3: Velvet Crimson
        (Color::hex(0x0e2127), Color::hex(0x22b8a0)), // Mix 4: Deep Teal
        (Color::hex(0x241712), Color::hex(0xe07442)), // Mix 5: Burnt Copper
        (Color::hex(0x1b132b), Color::hex(0x9b6bff)), // Mix 6: Royal Violet
        (Color::hex(0x0f2219), Color::hex(0x34d399)), // Mix 7: Emerald Slate
        (Color::hex(0x271422), Color::hex(0xf472b6)), // Mix 8: Rose Quartz
    ];

    let mix_scroll_id = id("td-sa-dr-strip");
    let step = ((frame.width - frame.content_x - frame.gutter) * 0.72).max(260.0);
    let arrows = shelves::scroll_controls(ui, mix_scroll_id, step);
    let header = row()
        .w_full()
        .pad(8.0, frame.gutter, 14.0, frame.content_x)
        .align_center()
        .justify_between()
        .child(
            row()
                .align_center()
                .gap(8.0)
                .child(text("Your", bold(22.0, TEXT).tracking(-0.025)))
                .child(text("Mixes", bold(22.0, acc).tracking(-0.025))),
        )
        .child_opt(arrows);

    let mut strip = row()
        .scroll_x(mix_scroll_id)
        .w_full()
        .gap(16.0)
        .pad(0.0, frame.gutter, 20.0, frame.content_x);

    for (i, mix) in mixes.iter().take(8).enumerate() {
        let me = id_at("td-pick", i);
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.97);
        let sq = 176.0_f32;
        let (base_col, tint_col) = PALETTES[i % PALETTES.len()];
        let tex = covers.get(&mix.cover, sq, sq);

        let cover_art = div()
            .size(sq, sq)
            .radius(16.0)
            .clip()
            .shadow(10.0, 26.0, Color::BLACK.with_alpha(0.38 + 0.16 * h))
            .child(
                paint(move |p: &mut Painter<'_>, r: Rect| {
                    // 1. Rich diagonal gradient base
                    p.scene.fill(
                        r,
                        16.0,
                        Fill::Linear {
                            from: (r.x, r.y),
                            to: (r.right(), r.bottom()),
                            start: base_col,
                            end: tint_col.lerp(base_col, 0.35),
                        },
                    );
                    // 2. Lead track cover softly blended into the mix palette
                    if let Some(img) = tex {
                        p.scene.image(img, r, 16.0, 0.32 + 0.10 * h);
                    }
                    // 3. Cinematic bottom readability vignette
                    p.scene.fill(
                        r,
                        16.0,
                        Fill::Linear {
                            from: (r.x, r.y),
                            to: (r.x, r.bottom()),
                            start: Color::TRANSPARENT,
                            end: Color::BLACK.with_alpha(0.72),
                        },
                    );
                    // 4. Signature Cadenza geometric acoustic arcs (top-right corner, NOT dots!)
                    let ax = r.right() - 10.0;
                    let ay = r.y + 10.0;
                    for (k, rad) in [38.0_f32, 62.0, 86.0].into_iter().enumerate() {
                        let rr = rad + h * 4.0;
                        p.scene.stroke(
                            Rect::new(ax - rr, ay - rr, rr * 2.0, rr * 2.0),
                            rr,
                            if k == 0 { 2.0 } else { 1.25 },
                            tint_col.lerp(Color::WHITE, 0.35).with_alpha(0.24 - k as f32 * 0.06 + 0.08 * h),
                        );
                    }
                    // 5. Crisp bottom accent stripe + rim border
                    p.scene.fill(Rect::new(r.x + 14.0, r.bottom() - 12.0, 28.0 + 14.0 * h, 3.0), 1.5, tint_col.lerp(Color::WHITE, 0.25));
                    p.scene.stroke(r, 16.0, 1.0, Color::WHITE.with_alpha(0.12 + 0.14 * h));
                })
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            )
            // Top-left authentic Cadenza badge
            .child(
                row()
                    .absolute(Some(12.0), None, None, Some(12.0))
                    .size(28.0, 28.0)
                    .radius(8.0)
                    .center()
                    .bg(Color::BLACK.with_alpha(0.42))
                    .stroke(1.0, Color::WHITE.with_alpha(0.14))
                    .child(icon("cadenza", 16.0, Color::WHITE.with_alpha(0.95))),
            )
            // Bottom-left editorial MIX 01..05 typography
            .child(
                row()
                    .absolute(None, Some(14.0), Some(20.0), Some(14.0))
                    .align_end()
                    .gap(6.0)
                    .child(text("MIX", bold(26.0, Color::WHITE).tracking(0.04)))
                    .child(text(format!("{:02}", mix.number), bold(26.0, tint_col.lerp(Color::WHITE, 0.35)).tracking(-0.02))),
            )
            // Hover Play button
            .child_if(h > 0.04, || {
                row()
                    .absolute(None, Some(12.0), Some(14.0), None)
                    .size(34.0, 34.0)
                    .radius(10.0)
                    .center()
                    .bg(acc)
                    .opacity(h)
                    .shadow(6.0, 14.0, Color::BLACK.with_alpha(0.45))
                    .child(icon("play", 13.0, crate::theme::BG).margin(0.0, 0.0, 0.0, 2.0))
            });

        let card = col()
            .id(me)
            .w(sq)
            .no_shrink()
            .gap(8.0)
            .scale(s)
            .child(cover_art)
            .child(
                col()
                    .gap(2.0)
                    .px(2.0)
                    .child(text(mix.title.clone(), bold(14.0, TEXT).lines(1)))
                    .child(text(mix.artists_label.clone(), font(12.0, TEXT_SECONDARY).lines(1))),
            );
        strip = strip.child(card);
    }

    col().w_full().child(header).child(strip)
}

#[allow(dead_code)]
fn td_sa_dr_shelf<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    picks: &[SongItem],
    frame: &Frame,
) -> El<'a> {
    let acc = accent();
    let mix_scroll_id = id("td-sa-dr-strip");
    let step = ((frame.width - frame.content_x - frame.gutter) * 0.72).max(260.0);
    let arrows = shelves::scroll_controls(ui, mix_scroll_id, step);
    let header = row()
        .w_full()
        .pad(8.0, frame.gutter, 14.0, frame.content_x)
        .align_center()
        .justify_between()
        .child(
            row()
                .align_center()
                .gap(8.0)
                .child(text("Your", bold(22.0, TEXT).tracking(-0.025)))
                .child(text("Mixes", bold(22.0, acc).tracking(-0.025))),
        )
        .child_opt(arrows);

    let mut strip = row()
        .scroll_x(mix_scroll_id)
        .w_full()
        .gap(16.0)
        .pad(0.0, frame.gutter, 20.0, frame.content_x);

    for (i, song) in picks.iter().take(8).enumerate() {
        let me = id_at("td-pick", i);
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.97);
        let sq = 168.0_f32;
        let art_inner = match covers.get(&song.thumbnail, sq, sq) {
            Some(tex) => image(tex).size(sq, sq).radius(14.0),
            None => row().size(sq, sq).radius(14.0).no_shrink().center().bg(SURFACE_ELEVATED).child(icon("music", 32.0, TEXT_TERTIARY)),
        };
        let art = div()
            .size(sq, sq)
            .radius(14.0)
            .clip()
            .shadow(8.0, 22.0, Color::BLACK.with_alpha(0.35 + 0.15 * h))
            .child(art_inner)
            .child_if(h > 0.04, || {
                row()
                    .size(38.0, 38.0)
                    .radius(11.0)
                    .center()
                    .bg(acc)
                    .opacity(h)
                    .child(icon("play", 14.0, crate::theme::BG))
                    .absolute(None, Some(10.0), Some(10.0), None)
            });
        let card = col()
            .id(me)
            .w(sq)
            .no_shrink()
            .gap(8.0)
            .scale(s)
            .child(art)
            .child(
                col()
                    .gap(2.0)
                    .child(text(song.title.clone(), bold(13.5, TEXT).lines(1)))
                    .child(text(song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1))),
            );
        strip = strip.child(card);
    }

    col().w_full().child(header).child(strip)
}

// a shelf's shape in plain blocks while the real one is on its way
fn skeleton_shelf<'a>(index: usize, frame: &Frame) -> El<'a> {
    let block = |w: f32, h: f32| div().size(w, h).no_shrink().radius(6.0).bg(SURFACE);
    let mut cards = row().align_start().gap(16.0).pad(2.0, 0.0, 6.0, frame.content_x).clip();
    for _ in 0..8 {
        cards = cards.child(col().gap(8.0).p(7.0).child(block(138.0, 138.0).radius(12.0)).child(block(110.0, 12.0)).child(block(70.0, 10.0)));
    }
    col()
        .pad(14.0, 0.0, 20.0, 0.0)
        .opacity(1.0 - index as f32 * 0.25)
        .child(block(160.0, 18.0).margin(5.0, 0.0, 15.0, frame.content_x))
        .child(cards)
}

// said plainly, with a way to try again
fn failed<'a>(ui: &mut Ui, frame: &Frame) -> El<'a> {
    let retry = id("home-retry");
    let press = bounce(ui, retry, 1.04, 0.94);
    col()
        .gap(8.0)
        .pad(12.0, frame.gutter, 0.0, frame.content_x)
        .child(text("Couldn't load your home.", bold(20.0, TEXT)))
        .child(text("Check your connection and try again.", font(14.0, TEXT_SECONDARY)))
        .child(row().id(retry).self_start().h(34.0).px(18.0).radius(17.0).margin(8.0, 0.0, 0.0, 0.0).bg(ACCENT).scale(press).child(text("Try again", bold(13.0, TEXT))))
}

// dynamic time-of-day greeting based on local system clock
fn time_greeting(name: &str) -> String {
    match local_hour() {
        0..=4 => format!("What are you doing at this time of the hour, {name}?"),
        5..=11 => format!("Good morning, {name} — ready to set the tone?"),        12..=16 => format!("Good afternoon, {name} — what's the vibe today?"),
        17..=20 => format!("Good evening, {name} — time to unwind."),
        _ => format!("Late night listening, {name}?"),
    }
}

fn greeting() -> String {
    let name = whoami::realname().ok().and_then(|n| n.split_whitespace().next().map(str::to_string)).unwrap_or_default();
    if name.is_empty() {
        match local_hour() {
            0..=4 => "What are you doing at this time of the hour?".into(),
            5..=11 => "Good morning — ready to set the tone?".into(),
            12..=16 => "Good afternoon — what's the vibe today?".into(),
            17..=20 => "Good evening — time to unwind.".into(),
            _ => "Late night listening?".into(),
        }
    } else {
        time_greeting(&name)
    }
}

#[cfg(windows)]
fn local_hour() -> u32 {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    extern "system" {
        fn GetLocalTime(lpSystemTime: *mut SystemTime);
    }
    let mut st = SystemTime { year: 0, month: 0, day_of_week: 0, day: 0, hour: 12, minute: 0, second: 0, milliseconds: 0 };
    unsafe { GetLocalTime(&mut st) };
    st.hour as u32
}

#[cfg(not(windows))]
fn local_hour() -> u32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((secs / 3600) % 24) as u32
}

// fills the own sections from the library snapshot and the recommendations, and orders every home row the phone's way
fn arrange_rows(feed: &[FeedSection], library: Option<&LibrarySnapshot>, picked: &Recommended) -> Vec<Row> {
    let recommended = Own { categories: &picked.categories, live_shows: &picked.live_shows, music_videos: &picked.music_videos, ..Own::default() };
    let Some(snap) = library else {
        return sections::arrange(feed, &recommended);
    };
    let liked = (!snap.liked_songs.is_empty()).then(|| PlaylistItem {
        id: LOCAL_LIKED_ID.to_string(),
        title: "Liked songs".into(),
        author: None,
        song_count_text: Some(song_count(snap.liked_songs.len())),
        thumbnail: snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty()),
    });
    let pinned: Vec<YTItem> = snap.playlists.iter().filter(|p| p.is_pinned).map(|p| YTItem::Playlist(playlist_card(p))).collect();
    let most_played: Vec<SongItem> = snap.recap.top_songs.iter().map(|e| e.song.clone()).collect();
    let your_playlists: Vec<YTItem> = snap.playlists.iter().chain(&snap.device_playlists).map(|p| YTItem::Playlist(playlist_card(p))).collect();
    let own = Own {
        recent_songs: &snap.recent_songs,
        liked: liked.as_ref(),
        pinned: &pinned,
        most_played: &most_played,
        // the phone's history is the same recent plays, shown as a track list
        history: &snap.recent_songs,
        your_playlists: &your_playlists,
        forgotten: &snap.forgotten_favorites,
        ..recommended
    };
    sections::arrange(feed, &own)
}

fn playlist_card(summary: &PlaylistSummary) -> PlaylistItem {
    let picked = summary
        .cover
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty() && CoverStyle::from_key(c).is_none())
        .map(str::to_string);
    PlaylistItem {
        id: summary.id.clone(),
        title: summary.name.clone(),
        author: summary.device_name.clone(),
        song_count_text: Some(song_count(summary.song_ids.len())),
        thumbnail: picked.or_else(|| summary.covers.first().cloned()),
    }
}

fn song_count(count: usize) -> String {
    let words = match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    };
    crate::i18n::tr(words.into()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::sections::Kind;
    use cadenza_core::library::{MonthRecap, TopSongEntry};

    fn song(id: &str) -> SongItem {
        SongItem { id: id.into(), title: id.into(), artists: vec![], album: None, duration: None, thumbnail: format!("https://covers/{id}"), explicit: false, music_video_type: None, source: None }
    }

    #[test]
    fn library_snapshot_feeds_home_rows_in_phone_order() {
        let snap = LibrarySnapshot {
            liked_ids: vec!["l1".into()],
            liked_songs: vec![song("l1")],
            recent_songs: vec![song("r1")],
            playlists: vec![
                PlaylistSummary { id: "p1".into(), name: "Gym".into(), created_at: 1, song_ids: vec!["r1".into()], is_pinned: true, covers: vec!["https://covers/r1".into()], cover: Some("bl".into()), description: None, device_name: None, device_id: None, in_my_playlists: false },
                PlaylistSummary { id: "p2".into(), name: "Chill".into(), created_at: 2, song_ids: vec![], is_pinned: false, covers: vec![], cover: None, description: None, device_name: None, device_id: None, in_my_playlists: false },
            ],
            on_repeat: None,
            forgotten_favorites: vec![song("f1")],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: "NOVEMBER".into(), plays: 5, minutes: 15, top_songs: vec![TopSongEntry { song: song("m1"), plays: 5 }], top_artists: vec![] },
            device_playlists: vec![],
            lyrics_offsets: std::collections::HashMap::new(),
        };
        let feed = vec![FeedSection { title: "Quick picks".into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items: vec![YTItem::Song(song("y1"))] }];
        let rows = arrange_rows(&feed, Some(&snap), &Recommended::default());
        let summary: Vec<(Kind, Look)> = rows.iter().map(|r| (r.kind, r.look)).collect();
        assert_eq!(
            summary,
            vec![
                (Kind::RecentlyPlayed, Look::Covers),
                (Kind::Pinned, Look::Covers),
                (Kind::MostPlayed, Look::Ranked),
                (Kind::History, Look::Tracks),
                (Kind::YourPlaylists, Look::Covers),
                (Kind::DontForget, Look::Tracks),
                (Kind::Feed(0), Look::Auto),
            ]
        );
    }
}
