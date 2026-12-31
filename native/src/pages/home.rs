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

const HOME_MOODS: [&str; 6] = ["All", "Chill", "Workout", "Late Night", "Focus", "Hype"];

fn mood_keywords(mood: usize) -> &'static [&'static str] {
    match mood {
        1 => &["chill", "lofi", "lo-fi", "relax", "acoustic", "ambient", "indie", "soul", "r&b", "smooth", "soft", "unwind", "mellow", "calm", "jazz", "easy", "slow"],
        2 => &["workout", "gym", "energy", "energetic", "pump", "cardio", "run", "power", "beast", "training", "fitness", "rock", "metal", "hip-hop", "rap", "trap", "edm", "electronic", "fast", "upbeat"],
        3 => &["night", "midnight", "late", "after hours", "dark", "moon", "dream", "drive", "sad", "moody", "slow", "r&b", "synth", "nocturne", "sleep", "2am", "3am", "vibe"],
        4 => &["focus", "study", "work", "instrumental", "piano", "classical", "ambient", "lofi", "lo-fi", "coding", "deep", "concentration", "beats", "minimal", "soundtrack", "score"],
        5 => &["hype", "party", "club", "turn up", "banger", "dance", "pop", "rap", "hip hop", "trap", "festival", "edm", "lit", "fire", "hits", "trending", "hot", "chart"],
        _ => &[],
    }
}

fn text_matches_mood(text: &str, kws: &[&str]) -> bool {
    let lower = text.to_lowercase();
    kws.iter().any(|k| lower.contains(k))
}

fn item_matches_mood(item: &YTItem, kws: &[&str]) -> bool {
    match item {
        YTItem::Song(s) => {
            text_matches_mood(&s.title, kws)
                || text_matches_mood(&s.artist_names(), kws)
                || s.album.as_ref().is_some_and(|a| text_matches_mood(&a.name, kws))
        }
        YTItem::Album(a) => {
            text_matches_mood(&a.title, kws)
                || a.artists.iter().any(|ar| text_matches_mood(&ar.name, kws))
        }
        YTItem::Artist(a) => {
            text_matches_mood(&a.title, kws)
                || a.subtitle.as_deref().is_some_and(|sub| text_matches_mood(sub, kws))
        }
        YTItem::Playlist(p) => {
            text_matches_mood(&p.title, kws)
                || p.author.as_deref().is_some_and(|au| text_matches_mood(au, kws))
        }
    }
}

fn filter_section_by_mood(sec: &FeedSection, mood: usize) -> Option<FeedSection> {
    if mood == 0 {
        return Some(sec.clone());
    }
    let kws = mood_keywords(mood);
    let head = format!("{} {}", sec.label.as_deref().unwrap_or(""), sec.title);
    if text_matches_mood(&head, kws) {
        return Some(sec.clone());
    }
    let items: Vec<YTItem> = sec
        .items
        .iter()
        .filter(|it| item_matches_mood(it, kws))
        .cloned()
        .collect();
    if items.is_empty() {
        None
    } else {
        let mut out = sec.clone();
        out.items = items;
        Some(out)
    }
}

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
    active_mood: usize,
    mood_rows: Vec<Row>,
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
            active_mood: 0,
            mood_rows: Vec::new(),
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

    // Builds up to 8 curated Daily Mixes using Mobile's legit-studio-song & explicit-first algorithm
    pub fn daily_mixes(&self) -> Vec<DailyMix> {
        let allow_holiday = self.library.as_ref().is_some_and(|lib| {
            lib.liked_songs.iter().chain(&lib.recent_songs).any(|s| is_seasonal_spam(&s.title))
        });
        let mut raw_pool: Vec<SongItem> = Vec::with_capacity(120);
        let mut seen = std::collections::HashSet::new();
        let mut push = |song: &SongItem| {
            if raw_pool.len() < 320
                && !song.id.is_empty()
                && is_legit_studio_song(song, allow_holiday)
                && seen.insert(song.id.clone())
            {
                raw_pool.push(song.clone());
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
                if is_unwanted_generic_section(sec, allow_holiday) {
                    continue;
                }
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
        let pool = prioritize_explicit_songs(raw_pool);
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
            self.mood_rows.clear();
            return;
        };
        self.rows = arrange_rows(&page.sections, self.library.as_ref(), &self.recommended);
        self.rows_built = true;
        self.rebuild_mood_rows();
    }

    fn rebuild_mood_rows(&mut self) {
        self.mood_rows.clear();
        if self.active_mood == 0 {
            return;
        }
        if self.rows_built {
            for r in &self.rows {
                if let Some(sec) = filter_section_by_mood(&r.section, self.active_mood) {
                    self.mood_rows.push(Row { kind: r.kind, look: r.look, section: sec });
                }
            }
        } else if let Feed::Ready(page) = &self.feed {
            for (i, s) in page.sections.iter().enumerate() {
                if let Some(sec) = filter_section_by_mood(s, self.active_mood) {
                    self.mood_rows.push(Row { kind: sections::Kind::Feed(i), look: Look::Auto, section: sec });
                }
            }
        }
    }

    // handles quick-filter mood chip clicks and rebuilds cached mood shelves only when the mood changes
    pub fn update_mood(&mut self, ui: &Ui) {
        let mut next = self.active_mood;
        if ui.clicked(id("home-mood-reset")) {
            next = 0;
        }
        for i in 0..HOME_MOODS.len() {
            if ui.clicked(id_at("home-mood-chip", i)) {
                next = i;
            }
        }
        if next >= HOME_MOODS.len() {
            next = 0;
        }
        if next != self.active_mood {
            self.active_mood = next;
            self.rebuild_mood_rows();
        }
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
        let scroll_p = (scroll_y / self.hero.height(viewport_h).max(1.0)).clamp(0.0, 1.0);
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
        // set_floating_foot already clears the floating mini-player + bottom nav bar on mobile
        let foot_pad = if crate::system::MOBILE { 24.0 } else { 78.0 };
        let page = col().scroll_y(id("home")).w_full().h_full().pad(0.0, 0.0, foot_pad, 0.0);
        match &self.feed {
            Feed::Loading => {
                let hero_h = self.hero.height(viewport_h);
                page.child(div().w_full().h(hero_h).no_shrink().bg(SURFACE.with_alpha(0.45)))
                    .children((0..3).map(|i| skeleton_shelf(i, frame)))
            }
            Feed::Failed => page.pad(96.0, 0.0, foot_pad, 0.0).child(failed(ui, frame)),
            Feed::Ready(home) => {
                let active_mood = self.active_mood;

                let hero_h = self.hero.height(viewport_h);
                let hero = self.hero.view(ui, covers, frame, viewport_h, scroll_y, current, playing, time, bands);
                // only build shelves overlapping the viewport plus a generous overscan, replacing far ones with exact-height spacers
                let vis_top = scroll_y - 360.0;
                let vis_bot = scroll_y + viewport_h + 360.0;
                let mut y = hero_h - 6.0;
                let mut body = col().margin(-6.0, 0.0, 0.0, 0.0);

                // Quick-filter Mood Chips bar at the top of Home shelves
                body = body.child(mood_chips_bar(ui, active_mood, frame));
                y += 54.0;

                let mixes: Vec<DailyMix> = if active_mood == 0 {
                    self.daily_mixes()
                } else {
                    let kws = mood_keywords(active_mood);
                    self.daily_mixes()
                        .into_iter()
                        .filter(|m| {
                            text_matches_mood(&m.artists_label, kws)
                                || m.songs.iter().any(|s| {
                                    text_matches_mood(&s.title, kws)
                                        || text_matches_mood(&s.artist_names(), kws)
                                })
                        })
                        .collect()
                };
                let mut shown_shelves = 0usize;
                if !mixes.is_empty() {
                    shown_shelves += 1;
                    let mix_h = 286.0;
                    if y + mix_h >= vis_top && y <= vis_bot {
                        body = body.child(daily_mixes_shelf(ui, covers, &mixes, frame));
                    } else {
                        body = body.child(div().w_full().h(mix_h).no_shrink());
                    }
                    y += mix_h;
                }
                if active_mood > 0 {
                    for (i, row) in self.mood_rows.iter().enumerate() {
                        shown_shelves += 1;
                        let h = shelves::shelf_height(&row.section, row.look);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                } else if self.rows_built {
                    for (i, row) in self.rows.iter().enumerate() {
                        shown_shelves += 1;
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
                        shown_shelves += 1;
                        let h = shelves::shelf_height(s, Look::Auto);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, s, Look::Auto, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                }
                if active_mood > 0 && shown_shelves == 0 {
                    let reset_id = id("home-mood-reset");
                    let lit = hover(ui, reset_id);
                    let press = bounce(ui, reset_id, 1.03, 0.95);
                    let acc = accent();
                    body = body.child(
                        col()
                            .pad(20.0, frame.gutter, 24.0, frame.content_x)
                            .gap(10.0)
                            .child(text(
                                format!("No shelves matched \"{}\" right now.", HOME_MOODS[active_mood]),
                                bold(16.0, TEXT),
                            ))
                            .child(text(
                                "Try another mood chip or switch back to All to browse everything.",
                                font(13.0, TEXT_SECONDARY),
                            ))
                            .child(
                                row()
                                    .id(reset_id)
                                    .self_start()
                                    .h(34.0)
                                    .px(16.0)
                                    .radius(10.0)
                                    .center()
                                    .bg(acc.lerp(Color::WHITE, 0.10 * lit))
                                    .scale(press)
                                    .child(text("Show All", bold(13.0, crate::theme::BG))),
                            ),
                    );
                }
                page.child(hero).child(body)
            }
        }
    }
}

fn mood_chips_bar<'a>(ui: &mut Ui, active: usize, frame: &Frame) -> El<'a> {
    let acc = accent();
    let liquid = crate::theme::is_liquid_glass();
    let mut strip = row()
        .scroll_x(id("home-mood-strip"))
        .w_full()
        .h(54.0)
        .align_center()
        .gap(8.0)
        .pad(10.0, frame.gutter, 10.0, frame.content_x);
    for (i, label) in HOME_MOODS.iter().enumerate() {
        let me = id_at("home-mood-chip", i);
        let on = i == active;
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.02, 0.96);
        let mut chip = row()
            .id(me)
            .h(34.0)
            .px(15.0)
            .gap(6.0)
            .radius(11.0)
            .center()
            .no_shrink()
            .bg(if on {
                acc.with_alpha(0.22)
            } else if liquid {
                Color::WHITE.with_alpha(0.06 + 0.08 * lit)
            } else {
                SURFACE.lerp(SURFACE_ELEVATED, 0.35 + 0.65 * lit)
            })
            .stroke(
                if on { 1.2 } else { 1.0 },
                if on {
                    acc.with_alpha(0.76)
                } else if liquid {
                    Color::WHITE.with_alpha(0.18 + 0.14 * lit)
                } else {
                    Color::WHITE.with_alpha(0.09 + 0.08 * lit)
                },
            )
            .scale(press)
            .child_if(on, || div().size(6.0, 6.0).radius(3.0).bg(acc))
            .child(text(*label, bold(13.0, if on { TEXT } else { TEXT_SECONDARY.lerp(TEXT, lit) })));
        if liquid && !on {
            chip = chip.glass(crate::theme::liquid_blur() * 0.7, crate::theme::liquid_sat()).clip();
        }
        strip = strip.child(chip);
    }
    strip
}

const DAILY_MIX_PALETTES: [(Color, Color); 8] = [
    (Color::hex(0x231a10), Color::hex(0xd48a29)), // Mix 1: Warm Amber Slate
    (Color::hex(0x11172a), Color::hex(0x4f74f8)), // Mix 2: Midnight Indigo
    (Color::hex(0x28121b), Color::hex(0xe04f75)), // Mix 3: Velvet Crimson
    (Color::hex(0x0e2127), Color::hex(0x22b8a0)), // Mix 4: Deep Teal
    (Color::hex(0x241712), Color::hex(0xe07442)), // Mix 5: Burnt Copper
    (Color::hex(0x1b132b), Color::hex(0x9b6bff)), // Mix 6: Royal Violet
    (Color::hex(0x0f2219), Color::hex(0x34d399)), // Mix 7: Emerald Slate
    (Color::hex(0x271422), Color::hex(0xf472b6)), // Mix 8: Rose Quartz
];

pub fn daily_mix_number(title: &str) -> Option<usize> {
    let rest = title.trim().strip_prefix("Daily Mix ")?;
    let n = rest.trim().parse::<usize>().ok()?;
    if (1..=8).contains(&n) { Some(n) } else { None }
}

pub fn daily_mix_cover<'a>(
    number: usize,
    tex: Option<crate::gfx::ImageId>,
    size: f32,
    radius: f32,
    h: f32,
) -> El<'a> {
    let idx = number.saturating_sub(1) % DAILY_MIX_PALETTES.len();
    let (base_col, tint_col) = DAILY_MIX_PALETTES[idx];
    let scale = (size / 176.0).clamp(0.65, 1.35);
    let badge_sz = (28.0 * scale).round();
    let badge_pad = (12.0 * scale).round();
    let title_sz = (26.0 * scale).clamp(18.0, 32.0);
    div()
        .size(size, size)
        .no_shrink()
        .radius(radius)
        .clip()
        .shadow(10.0, 26.0, Color::BLACK.with_alpha(0.38 + 0.16 * h))
        .child(
            paint(move |p: &mut Painter<'_>, r: Rect| {
                p.scene.fill(
                    r,
                    radius,
                    Fill::Linear {
                        from: (r.x, r.y),
                        to: (r.right(), r.bottom()),
                        start: base_col,
                        end: tint_col.lerp(base_col, 0.35),
                    },
                );
                if let Some(img) = tex {
                    p.scene.image(img, r, radius, 0.32 + 0.10 * h);
                }
                p.scene.fill(
                    r,
                    radius,
                    Fill::Linear {
                        from: (r.x, r.y),
                        to: (r.x, r.bottom()),
                        start: Color::TRANSPARENT,
                        end: Color::BLACK.with_alpha(0.72),
                    },
                );
                let ax = r.right() - 10.0 * scale;
                let ay = r.y + 10.0 * scale;
                for (k, rad) in [38.0_f32, 62.0, 86.0].into_iter().enumerate() {
                    let rr = (rad + h * 4.0) * scale;
                    p.scene.stroke(
                        Rect::new(ax - rr, ay - rr, rr * 2.0, rr * 2.0),
                        rr,
                        if k == 0 { 2.0 } else { 1.25 },
                        tint_col.lerp(Color::WHITE, 0.35).with_alpha(0.24 - k as f32 * 0.06 + 0.08 * h),
                    );
                }
                p.scene.fill(
                    Rect::new(r.x + 14.0 * scale, r.bottom() - 12.0 * scale, (28.0 + 14.0 * h) * scale, 3.0),
                    1.5,
                    tint_col.lerp(Color::WHITE, 0.25),
                );
                p.scene.stroke(r, radius, 1.0, Color::WHITE.with_alpha(0.12 + 0.14 * h));
            })
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        )
        .child(
            row()
                .absolute(Some(badge_pad), None, None, Some(badge_pad))
                .size(badge_sz, badge_sz)
                .radius((8.0 * scale).round())
                .center()
                .bg(Color::BLACK.with_alpha(0.42))
                .stroke(1.0, Color::WHITE.with_alpha(0.14))
                .child(icon("cadenza", (16.0 * scale).round(), Color::WHITE.with_alpha(0.95))),
        )
        .child(
            row()
                .absolute(None, Some(14.0 * scale), Some(18.0 * scale), Some(14.0 * scale))
                .align_end()
                .gap(5.0 * scale)
                .child(text("MIX", bold(title_sz, Color::WHITE).tracking(0.04)))
                .child(text(format!("{:02}", number), bold(title_sz, tint_col.lerp(Color::WHITE, 0.35)).tracking(-0.02))),
        )
}

fn daily_mixes_shelf<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    mixes: &[DailyMix],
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

    let mobile = crate::system::MOBILE || frame.width < 560.0;
    for (i, mix) in mixes.iter().take(8).enumerate() {
        let me = id_at("td-pick", i);
        let h = hover(ui, me);
        let s = bounce(ui, me, 1.02, 0.97);
        let sq = if mobile { 148.0_f32 } else { 176.0_f32 };
        let tex = covers.get(&mix.cover, sq, sq);

        let cover_art = daily_mix_cover(mix.number, tex, sq, 16.0, h)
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

const SEASONAL_TERMS: &[&str] = &[
    "christmas", "xmas", "holiday", "santa", "jingle", "mistletoe",
    "silent night", "merry ", "noel", "carol",
];

const COMPILATION_SPAM_TERMS: &[&str] = &[
    "playlist", "compilation", "nonstop", "non-stop", "1 hour", "2 hour",
    "3 hour", "10 hour", "best of ", "top 50", "top 100", "top 40", "top 20",
    "songs of 20", "hits 202", "hits of 20", "megamix", "full album",
    "music mix", "mix 202", "mashup", "slowed", "sped up", "8d audio",
    "nightcore", "karaoke", "instrumental", "lofi beats", "study music",
    "sleep music", "30 songs", "50 songs", "20 songs", "medley",
];

fn is_seasonal_spam(text: &str) -> bool {
    let lower = text.to_lowercase();
    SEASONAL_TERMS.iter().any(|k| lower.contains(k))
}

fn is_unwanted_generic_section(sec: &FeedSection, allow_holiday: bool) -> bool {
    let t = format!("{} {}", sec.label.as_deref().unwrap_or(""), sec.title).to_lowercase();
    if !allow_holiday && is_seasonal_spam(&t) {
        return true;
    }
    const BLOCKED: &[&str] = &[
        "kids", "children", "nursery", "lullab", "cocomelon", "baby shark", "cartoon",
        "devotional", "bhajan", "bollywood", "hindi", "punjabi", "bhojpuri", "tamil",
        "telugu", "malayalam", "kannada", "marathi", "gujarati", "bengali", "arabic",
        "islamic", "gospel choir", "sleep sounds", "white noise",
    ];
    BLOCKED.iter().any(|k| t.contains(k))
}

fn is_legit_studio_song(song: &SongItem, allow_holiday: bool) -> bool {
    // Reject 30-song compilation videos, 1-hour mixes (> 9 min) and tiny clips (< 45s)
    if let Some(dur) = song.duration {
        if dur > 540 || dur < 45 {
            return false;
        }
    }
    if song.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_UGC") {
        return false;
    }
    let title_lower = song.title.to_lowercase();
    let hay = format!("{} {}", title_lower, song.artist_names().to_lowercase());
    if !allow_holiday && is_seasonal_spam(&hay) {
        return false;
    }
    if COMPILATION_SPAM_TERMS.iter().any(|k| title_lower.contains(k)) {
        return false;
    }
    const BLOCKED: &[&str] = &[
        "cocomelon", "baby shark", "pinkfong", "nursery rhyme", "wheels on the bus",
        "twinkle twinkle", "super simple songs", "chu chu tv", "little baby bum",
        "kids song", "rhymes for kids", "lullaby for babies", "bhajan", "aarti", "chalisa",
    ];
    !BLOCKED.iter().any(|k| hay.contains(k))
}

fn dedupe_song_key(s: &SongItem) -> String {
    let mut t = s.title.to_lowercase();
    for tag in ["(clean)", "[clean]", "clean version", "radio edit", "(edited)", "(explicit)", "[explicit]"] {
        t = t.replace(tag, "");
    }
    let t_norm: String = t.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let lead_artist = s.artist_names();
    let a_first = lead_artist.split([',', '&']).next().unwrap_or("");
    let a_norm: String = a_first.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    format!("{t_norm}|{a_norm}")
}

fn is_clean_edit_title(title: &str) -> bool {
    let l = title.to_lowercase();
    l.contains("(clean)")
        || l.contains("[clean]")
        || l.contains("clean version")
        || l.contains("radio edit")
        || l.contains("(edited)")
}

fn prioritize_explicit_songs(songs: Vec<SongItem>) -> Vec<SongItem> {
    let mut explicit_by_key: HashMap<String, SongItem> = HashMap::new();
    for s in &songs {
        if s.explicit {
            explicit_by_key.entry(dedupe_song_key(s)).or_insert_with(|| s.clone());
        }
    }
    let mut out = Vec::with_capacity(songs.len());
    let mut emitted = std::collections::HashSet::new();
    for s in songs {
        if !s.explicit || is_clean_edit_title(&s.title) {
            if let Some(twin) = explicit_by_key.get(&dedupe_song_key(&s)) {
                if emitted.insert(twin.id.clone()) {
                    out.push(twin.clone());
                    continue;
                }
            }
        }
        if emitted.insert(s.id.clone()) {
            out.push(s);
        }
    }
    out
}

fn filter_and_prioritize_section(
    sec: &FeedSection,
    allow_holiday: bool,
    used_song_ids: &mut std::collections::HashSet<String>,
) -> Option<FeedSection> {
    if is_unwanted_generic_section(sec, allow_holiday) {
        return None;
    }
    let mut explicit_by_key: HashMap<String, SongItem> = HashMap::new();
    for item in &sec.items {
        if let YTItem::Song(s) = item {
            if s.explicit && is_legit_studio_song(s, allow_holiday) {
                explicit_by_key.entry(dedupe_song_key(s)).or_insert_with(|| s.clone());
            }
        }
    }
    let mut filtered = sec.clone();
    let mut kept = Vec::with_capacity(sec.items.len());
    for item in &sec.items {
        match item {
            YTItem::Song(s) => {
                if !is_legit_studio_song(s, allow_holiday) {
                    continue;
                }
                let chosen = if !s.explicit || is_clean_edit_title(&s.title) {
                    explicit_by_key.get(&dedupe_song_key(s)).unwrap_or(s)
                } else {
                    s
                };
                if used_song_ids.insert(chosen.id.clone()) {
                    kept.push(YTItem::Song(chosen.clone()));
                }
            }
            other => kept.push(other.clone()),
        }
    }
    if kept.is_empty() {
        return None;
    }
    filtered.items = kept;
    Some(filtered)
}

fn arrange_rows(feed: &[FeedSection], library: Option<&LibrarySnapshot>, picked: &Recommended) -> Vec<Row> {
    let allow_holiday = library.is_some_and(|lib| {
        lib.liked_songs.iter().chain(&lib.recent_songs).any(|s| is_seasonal_spam(&s.title))
    });
    let mut used_song_ids = std::collections::HashSet::new();
    let mut clean_feed: Vec<FeedSection> = Vec::with_capacity(picked.picks.len() + feed.len() + 2);
    if let Some(snap) = library {
        let repeat_items: Vec<YTItem> = snap
            .recap
            .top_songs
            .iter()
            .take(12)
            .filter(|e| !e.song.id.is_empty() && used_song_ids.insert(e.song.id.clone()))
            .map(|e| YTItem::Song(e.song.clone()))
            .collect();
        if repeat_items.len() >= 3 {
            clean_feed.push(FeedSection {
                label: Some("HEAVY ROTATION".into()),
                title: "On Repeat".into(),
                thumbnail: None,
                items: repeat_items,
                more_browse_id: None,
                more_params: None,
            });
        }
    }
    for sec in &picked.picks {
        if let Some(clean) = filter_and_prioritize_section(sec, allow_holiday, &mut used_song_ids) {
            clean_feed.push(clean);
        }
    }
    for sec in feed {
        if let Some(clean) = filter_and_prioritize_section(sec, allow_holiday, &mut used_song_ids) {
            clean_feed.push(clean);
        }
    }
    if let Some(snap) = library {
        let recent_ids: std::collections::HashSet<&str> =
            snap.recent_songs.iter().take(10).map(|s| s.id.as_str()).collect();
        let forgotten_items: Vec<YTItem> = snap
            .liked_songs
            .iter()
            .filter(|s| !s.id.is_empty() && !recent_ids.contains(s.id.as_str()))
            .take(12)
            .map(|s| YTItem::Song(s.clone()))
            .collect();
        if forgotten_items.len() >= 3 {
            clean_feed.push(FeedSection {
                label: Some("REDISCOVER".into()),
                title: "Forgotten Favorites".into(),
                thumbnail: None,
                items: forgotten_items,
                more_browse_id: None,
                more_params: None,
            });
        }
    }
    let feed = &clean_feed;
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
            recap: MonthRecap { month_label: "NOVEMBER".into(), plays: 5, minutes: 15, unique_artists: 1, top_songs: vec![TopSongEntry { song: song("m1"), plays: 5 }], top_artists: vec![] },
            all_time_recap: MonthRecap::default(),
            monthly_recaps: vec![],
            current_streak_days: 0,
            longest_streak_days: 0,
            night_owl_plays: 0,
            early_bird_plays: 0,
            daily_plays: vec![],
            most_played_songs: vec![],
            recently_added_songs: vec![],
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
