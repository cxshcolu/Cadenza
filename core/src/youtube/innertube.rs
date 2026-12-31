use crate::youtube::client::YouTubeClient;
use crate::youtube::json::Json;
use crate::youtube::models::*;
use crate::youtube::proxy;
use crate::youtube::renderers;
use crate::youtube::search::{self, Candidate, ParsedYouTubeUrl};
use base64::Engine;
use regex::Regex;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

pub struct InnerTube {
    pub http: Client,
    pub stream_http: Client,
    // playback's own connections, swapped for new ones when songs keep failing, the way reopening the app would
    playback: std::sync::RwLock<Client>,
    visitor_data: RwLock<Option<String>>,
    own_visitor_ids: RwLock<HashMap<&'static str, String>>,
    visitor_mint_lock: tokio::sync::Mutex<()>,
    stream_cache: RwLock<HashMap<String, StreamInfo>>,
    // remembers whichever playback client succeeded last so subsequent tracks hit it first
    last_working_client: RwLock<usize>,
    // per-client 5-minute rate-limit / 403 / bot-check cooldown (client_name -> expires_at_unix)
    client_cooldowns: RwLock<HashMap<&'static str, i64>>,
    // positive + negative cache for official music video lookups (song_id -> Option<mv_video_id>)
    mv_id_cache: RwLock<HashMap<String, Option<String>>>,
    // resolved MV video stream cache ((video_id, max_height) -> (stream, expires_at_unix))
    video_stream_cache: RwLock<HashMap<(String, u32), (VideoStreamInfo, i64)>>,
    proxy_port: RwLock<u16>,
    // proof-of-origin token for anti-bot attestation, populated externally (e.g. a WebView)
    po_token: RwLock<Option<String>>,
}

impl InnerTube {
    pub fn new() -> Arc<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(4)
            .build()
            .expect("Failed to create HTTP client");
        let stream_http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(2)
            .build()
            .expect("Failed to create stream HTTP client");
        let playback = http.clone();
        Arc::new(Self {
            http,
            stream_http,
            playback: std::sync::RwLock::new(playback),
            visitor_data: RwLock::new(None),
            own_visitor_ids: RwLock::new(HashMap::new()),
            visitor_mint_lock: tokio::sync::Mutex::new(()),
            stream_cache: RwLock::new(HashMap::new()),
            last_working_client: RwLock::new(0),
            client_cooldowns: RwLock::new(HashMap::new()),
            mv_id_cache: RwLock::new(HashMap::new()),
            video_stream_cache: RwLock::new(HashMap::new()),
            proxy_port: RwLock::new(0),
            po_token: RwLock::new(None),
        })
    }

    // fresh client used only when playback recovery needs brand new sockets without interrupting lyrics, covers or browsing
    fn playback_client() -> reqwest::Result<Client> {
        Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(2)
            .build()
    }

    // what playback asks youtube through right now, a clone is only a handle to the shared connections
    pub fn play_http(&self) -> Client {
        match self.playback.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    // what reopening the app gives playback, new connections, a new visitor id and no remembered song links
    pub async fn recover(&self) {
        if let Ok(fresh) = Self::playback_client() {
            if let Ok(mut client) = self.playback.write() {
                *client = fresh;
            }
        }
        self.reset_visitor_data().await;
        self.reset_po_token().await;
        self.own_visitor_ids.write().await.clear();
        self.stream_cache.write().await.clear();
        self.client_cooldowns.write().await.clear();
    }

    fn new_cpn() -> String {
        const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64
            ^ 0x5DEECE66D;
        let mut out = String::with_capacity(16);
        for _ in 0..16 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            out.push(CHARS[((seed >> 33) as usize) % CHARS.len()] as char);
        }
        out
    }

    pub async fn set_proxy_port(&self, port: u16) {
        *self.proxy_port.write().await = port;
    }

    pub async fn get_proxy_port(&self) -> u16 {
        *self.proxy_port.read().await
    }

    // set the anti-bot proof-of-origin token (populated externally, e.g. by a WebView)
    pub async fn set_po_token(&self, token: String) {
        *self.po_token.write().await = Some(token);
    }

    // current anti-bot proof-of-origin token, if any
    pub async fn po_token(&self) -> Option<String> {
        self.po_token.read().await.clone()
    }

    // clear the anti-bot token alongside visitor data when youtube raises a bot check
    pub async fn reset_po_token(&self) {
        *self.po_token.write().await = None;
    }

    pub async fn ensure_visitor_data(&self) -> Option<String> {
        if let Some(existing) = self.visitor_data.read().await.clone() {
            return Some(existing);
        }
        let fetched = self.fetch_visitor_data().await;
        if let Some(ref val) = fetched {
            *self.visitor_data.write().await = Some(val.clone());
        }
        fetched
    }

    pub async fn reset_visitor_data(&self) {
        *self.visitor_data.write().await = None;
    }

    async fn fetch_visitor_data(&self) -> Option<String> {
        let resp = self
            .play_http()
            .get("https://music.youtube.com/sw.js_data")
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .send()
            .await
            .ok()?;
        let text = resp.text().await.ok()?;
        if text.len() <= 5 {
            return None;
        }
        let json = Json::from_str(&text[5..]).ok()?;
        json.at(0)
            .at(2)
            .array()
            .into_iter()
            .filter_map(|v| v.string())
            .find(|s| s.starts_with("Cgt") || s.starts_with("Cgs"))
    }

    async fn visitor_for(&self, client: &YouTubeClient) -> Option<String> {
        if !client.own_visitor_id {
            return self.ensure_visitor_data().await;
        }
        if let Some(existing) = self.own_visitor_ids.read().await.get(client.name).cloned() {
            return Some(existing);
        }
        let _guard = self.visitor_mint_lock.lock().await;
        if let Some(existing) = self.own_visitor_ids.read().await.get(client.name).cloned() {
            return Some(existing);
        }
        let body = json!({ "context": client.context(None) });
        let answer = self.post_inner(&self.play_http(), "visitor_id", client, body, &[], None).await.ok()?;
        let visitor = answer.get("responseContext").get("visitorData").string()?;
        self.own_visitor_ids.write().await.insert(client.name, visitor.clone());
        Some(visitor)
    }

    async fn reset_visitor_for(&self, client: &YouTubeClient) {
        if client.own_visitor_id {
            self.own_visitor_ids.write().await.remove(client.name);
        } else {
            self.reset_visitor_data().await;
        }
    }

    pub async fn post(
        &self,
        endpoint: &str,
        client: &YouTubeClient,
        body: Value,
        query: &[(&str, &str)],
    ) -> Result<Json, String> {
        self.post_with(&self.http, endpoint, client, body, query).await
    }

    // the same ask over a chosen set of connections, so playback can use its own
    async fn post_with(
        &self,
        http: &Client,
        endpoint: &str,
        client: &YouTubeClient,
        body: Value,
        query: &[(&str, &str)],
    ) -> Result<Json, String> {
        let visitor = self.visitor_for(client).await;
        self.post_inner(http, endpoint, client, body, query, visitor.as_deref()).await
    }

    async fn post_inner(
        &self,
        http: &Client,
        endpoint: &str,
        client: &YouTubeClient,
        mut body: Value,
        query: &[(&str, &str)],
        visitor: Option<&str>,
    ) -> Result<Json, String> {
        let mut url = format!(
            "{}/youtubei/v1/{}?prettyPrint=false",
            client.api_origin, endpoint
        );
        for (k, v) in query {
            let encoded_v: String = url::form_urlencoded::byte_serialize(v.as_bytes()).collect();
            url.push_str(&format!("&{}={}", k, encoded_v));
        }

        if let Some(obj) = body.as_object_mut() {
            let mut context = client.context(visitor);
            if let Some(context_obj) = context.as_object_mut() {
                if client.client_screen == Some("EMBED") {
                    context_obj.insert(
                        "thirdParty".to_string(),
                        json!({ "embedUrl": "https://www.youtube.com/" }),
                    );
                }
                if let Some(po_token) = &*self.po_token.read().await {
                    context_obj.insert("poToken".to_string(), json!(po_token));
                }
            }
            obj.insert("context".to_string(), context);
        }

        let mut req = http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("User-Agent", client.user_agent)
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("X-Goog-Api-Format-Version", client.api_format_version)
            .header("X-YouTube-Client-Name", client.id)
            .header("X-YouTube-Client-Version", client.version);

        if client.send_origin_headers {
            req = req
                .header("X-Origin", client.api_origin)
                .header("Referer", format!("{}/", client.api_origin));
        }

        if let Some(v) = visitor {
            req = req.header("X-Goog-Visitor-Id", v);
        }

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        let status = resp.status();

        if !status.is_success() {
            return Err(format!(
                "YouTube answered with an error ({}).",
                status.as_u16()
            ));
        }

        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        Json::from_slice(&bytes)
    }

    pub async fn home(&self, params: Option<&str>) -> Result<HomePage, String> {
        self.ensure_visitor_data().await;
        let mut body = json!({ "browseId": "FEmusic_home" });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, body, &[])
            .await?;
        let section_list = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer");

        let chips = section_list
            .get("header")
            .get("chipCloudRenderer")
            .get("chips")
            .array()
            .into_iter()
            .filter_map(|chip| {
                let renderer = chip.get("chipCloudChipRenderer");
                let title = renderer.get("text").text()?;
                Some(HomeChip {
                    title,
                    params: renderer
                        .get("navigationEndpoint")
                        .get("browseEndpoint")
                        .get("params")
                        .string(),
                })
            })
            .collect();

        let sections = section_list
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect();

        Ok(HomePage {
            chips,
            sections,
            continuation: section_list.continuation(),
        })
    }

    pub async fn home_continuation(&self, token: &str) -> Result<HomePage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let list = response
            .get("continuationContents")
            .get("sectionListContinuation");
        let sections = list
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect();
        Ok(HomePage {
            chips: Vec::new(),
            sections,
            continuation: list.continuation(),
        })
    }

    pub async fn search_suggestions(&self, input: &str) -> Result<SearchSuggestions, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(input) {
            let items = self.resolve_url(&parsed).await.into_iter().collect();
            return Ok(SearchSuggestions { queries: Vec::new(), items });
        }
        let response = self
            .post(
                "music/get_search_suggestions",
                &YouTubeClient::WEB_REMIX,
                json!({ "input": input }),
                &[],
            )
            .await?;
        let groups: Vec<&Json> = response
            .get("contents")
            .array()
            .iter()
            .map(|g| g.get("searchSuggestionsSectionRenderer").get("contents"))
            .collect();
        let mut seen_q: HashSet<String> = HashSet::new();
        let queries: Vec<String> = groups
            .iter()
            .flat_map(|g| g.children("searchSuggestionRenderer"))
            .filter_map(|r| r.get("suggestion").text())
            .filter(|q| !q.trim().is_empty() && seen_q.insert(q.to_lowercase()))
            .collect();
        let raw_items: Vec<YTItem> = groups
            .iter()
            .flat_map(|g| g.children("musicResponsiveListItemRenderer"))
            .filter_map(|r| renderers::list_item(&r, None))
            .collect();
        Ok(SearchSuggestions { queries, items: search::dedup_items(raw_items) })
    }

    // fetches one song or video by id from the youtube music queue panel
    async fn video_item(&self, id: &str) -> Option<SongItem> {
        let response = self
            .post("next", &YouTubeClient::WEB_REMIX, json!({ "videoId": id }), &[])
            .await
            .ok()?;
        let contents = response
            .get("contents")
            .get("singleColumnMusicWatchNextResultsRenderer")
            .get("tabbedRenderer")
            .get("watchNextTabbedResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("musicQueueRenderer")
            .get("content")
            .get("playlistPanelRenderer")
            .get("contents");
        let mut first = None;
        for content in contents.array() {
            let renderer = if content.get("playlistPanelVideoRenderer").exists() {
                content.get("playlistPanelVideoRenderer")
            } else {
                content
                    .get("playlistPanelVideoWrapperRenderer")
                    .get("primaryRenderer")
                    .get("playlistPanelVideoRenderer")
            };
            if let Some(song) = renderers::queue_item(&renderer) {
                if song.id == id {
                    return Some(song);
                }
                if first.is_none() {
                    first = Some(song);
                }
            }
        }
        first
    }

    // turns a pasted youtube or youtube music url directly into the matching song, album, artist or playlist
    pub async fn resolve_url(&self, parsed: &ParsedYouTubeUrl) -> Option<YTItem> {
        match parsed {
            ParsedYouTubeUrl::Video(id) => self.video_item(id).await.map(YTItem::Song),
            ParsedYouTubeUrl::Artist(id) => self.artist(id).await.ok().map(|p| YTItem::Artist(p.artist)),
            ParsedYouTubeUrl::Album(id) => self.album(id).await.ok().map(|p| YTItem::Album(p.album)),
            ParsedYouTubeUrl::Playlist(id) => self.playlist(id).await.ok().map(|p| YTItem::Playlist(p.playlist)),
        }
    }

    pub async fn search_summary(&self, query: &str) -> Result<SearchSummary, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(query) {
            let top = self.resolve_url(&parsed).await;
            return Ok(SearchSummary { top, sections: Vec::new(), corrected_query: None, did_you_mean: None });
        }

        // fetch the summary and official studio songs together so songs carry full albums, durations and play counts
        let (summary_res, songs_res) = tokio::join!(
            self.post("search", &YouTubeClient::WEB_REMIX, json!({ "query": query }), &[]),
            self.search_filtered_candidates(query, "EgWKAQIIAWoKEAkQBRAKEAMQBA=="),
        );
        let response = summary_res?;
        let contents = response
            .get("contents")
            .get("tabbedSearchResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");

        let mut corrected_query: Option<String> = None;
        let mut did_you_mean: Option<String> = None;
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut order = 0usize;

        for content in contents.array() {
            let card = content.get("musicCardShelfRenderer");
            if card.exists() {
                let mut card_artist: Option<ArtistRef> = None;
                if let Some((top_item, pop)) = Self::top_result_with_pop(&card) {
                    if let YTItem::Artist(ref a) = top_item {
                        card_artist = Some(ArtistRef { name: a.title.clone(), id: Some(a.id.clone()) });
                    }
                    candidates.push(Candidate { item: top_item, order, from_card: true, popularity: pop });
                    order += 1;
                }
                for item in card.get("contents").children("musicResponsiveListItemRenderer") {
                    if let Some(parsed) = renderers::list_item_with_artist(&item, None, card_artist.as_ref()) {
                        let pop = renderers::list_item_popularity(&item);
                        candidates.push(Candidate { item: parsed, order, from_card: false, popularity: pop });
                        order += 1;
                    }
                }
            } else if content.get("itemSectionRenderer").exists() {
                for entry in content.get("itemSectionRenderer").get("contents").array() {
                    if entry.get("showingResultsForRenderer").exists() {
                        corrected_query = entry.get("showingResultsForRenderer").get("correctedQuery").text();
                    } else if entry.get("didYouMeanRenderer").exists() {
                        did_you_mean = entry.get("didYouMeanRenderer").get("correctedQuery").text();
                    } else if entry.get("musicResponsiveListItemRenderer").exists() {
                        let r = entry.get("musicResponsiveListItemRenderer");
                        if let Some(parsed) = renderers::list_item(&r, None) {
                            let pop = renderers::list_item_popularity(&r);
                            candidates.push(Candidate { item: parsed, order, from_card: false, popularity: pop });
                            order += 1;
                        }
                    }
                }
            } else if content.get("musicShelfRenderer").exists() {
                for r in content.get("musicShelfRenderer").get("contents").children("musicResponsiveListItemRenderer") {
                    if let Some(parsed) = renderers::list_item(&r, None) {
                        let pop = renderers::list_item_popularity(&r);
                        candidates.push(Candidate { item: parsed, order, from_card: false, popularity: pop });
                        order += 1;
                    }
                }
            } else if let Some(sec) = renderers::section(&content) {
                for item in sec.items {
                    candidates.push(Candidate { item, order, from_card: false, popularity: 0 });
                    order += 1;
                }
            }
        }

        // merge top filtered official studio songs to enrich album, duration and play counts without losing summary order
        if let Ok((song_cands, _)) = songs_res {
            for (i, mut sc) in song_cands.into_iter().take(12).enumerate() {
                sc.order = order + i;
                candidates.push(sc);
            }
        }

        let effective_query = corrected_query.as_deref().unwrap_or(query);
        let deduped = search::dedup_candidates(candidates);
        let top = search::pick_top_result(&deduped, effective_query);
        let remaining: Vec<Candidate> = deduped
            .into_iter()
            .filter(|c| top.as_ref().is_none_or(|t| c.item.id() != t.id() && !search::is_same_song_edition(&c.item, t)))
            .collect();
        let sections = Self::grouped_by_kind_ranked(remaining, effective_query);

        Ok(SearchSummary { top, sections, corrected_query, did_you_mean })
    }

    fn grouped_by_kind_ranked(items: Vec<Candidate>, query: &str) -> Vec<FeedSection> {
        let allow_long = crate::youtube::quality::query_allows_long_or_mix(query);
        let mut songs: Vec<Candidate> = Vec::new();
        let mut artists: Vec<Candidate> = Vec::new();
        let mut albums: Vec<Candidate> = Vec::new();
        let mut videos: Vec<Candidate> = Vec::new();
        let mut playlists: Vec<Candidate> = Vec::new();

        for c in items {
            match &c.item {
                YTItem::Song(s) if !s.is_video() => {
                    if !allow_long {
                        if s.duration.is_some_and(|d| d > crate::youtube::quality::MAX_STUDIO_DURATION_SECS || d < 30) {
                            continue;
                        }
                        if crate::youtube::quality::is_compilation_or_bootleg_title(&s.title) {
                            continue;
                        }
                    }
                    songs.push(c);
                }
                YTItem::Song(_) => videos.push(c),
                YTItem::Artist(_) => artists.push(c),
                YTItem::Album(_) => albums.push(c),
                YTItem::Playlist(_) => playlists.push(c),
            }
        }

        // rank studio songs by relevance and play count so official tracks sit ahead of covers and remixes
        search::rank_songs(&mut songs, query);
        // deduplicate same (core title | lead artist) keeping the highest-ranked official studio song
        let mut seen_song_keys = std::collections::HashSet::new();
        songs.retain(|c| {
            if let YTItem::Song(ref s) = c.item {
                seen_song_keys.insert(crate::youtube::quality::canonical_dedupe_key(&s.title, &s.artist_names()))
            } else {
                true
            }
        });
        // keep artists with real audiences ahead of tiny homonym channels
        artists.sort_by(|a, b| {
            let a_real = a.popularity >= 1_000 || a.order <= 4;
            let b_real = b.popularity >= 1_000 || b.order <= 4;
            b_real.cmp(&a_real).then_with(|| b.popularity.cmp(&a.popularity)).then_with(|| a.order.cmp(&b.order))
        });

        let mut sections = Vec::new();
        let mut push_sec = |title: &str, list: Vec<Candidate>| {
            if !list.is_empty() {
                sections.push(FeedSection {
                    title: title.to_string(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: list.into_iter().map(|c| c.item).collect(),
                });
            }
        };
        push_sec("Songs", songs);
        push_sec("Artists", artists);
        push_sec("Albums", albums);
        push_sec("Videos", videos);
        push_sec("Playlists", playlists);
        sections
    }

    async fn search_filtered_candidates(&self, query: &str, params: &str) -> Result<(Vec<Candidate>, Option<String>), String> {
        let response = self
            .post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({ "query": query, "params": params }),
                &[],
            )
            .await?;
        let shelf = response
            .get("contents")
            .get("tabbedSearchResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .first_child("musicShelfRenderer");
        let mut out = Vec::new();
        for (order, r) in shelf.get("contents").children("musicResponsiveListItemRenderer").into_iter().enumerate() {
            if let Some(item) = renderers::list_item(&r, None) {
                let popularity = renderers::list_item_popularity(&r);
                out.push(Candidate { item, order, from_card: false, popularity });
            }
        }
        Ok((out, shelf.continuation()))
    }

    pub async fn search(&self, query: &str, filter: &str) -> Result<SearchResult, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(query) {
            let items = self.resolve_url(&parsed).await.into_iter().collect();
            return Ok(SearchResult { items, continuation: None });
        }
        if filter == "playlists" {
            // combine youtube music featured playlists and community playlists under one playlists filter
            let (feat, comm) = tokio::join!(
                self.search_filtered_candidates(query, "EgeKAQQoADgBagwQDhAKEAMQBRAJEAQ="),
                self.search_filtered_candidates(query, "EgeKAQQoAEABagoQAxAEEAoQCRAF"),
            );
            let mut combined = Vec::new();
            let mut continuation = None;
            if let Ok((items, _)) = feat {
                combined.extend(items.into_iter().take(6).map(|c| c.item));
            }
            if let Ok((items, cont)) = comm {
                combined.extend(items.into_iter().map(|c| c.item));
                continuation = cont;
            }
            return Ok(SearchResult { items: search::dedup_items(combined), continuation });
        }
        let params = match filter {
            "songs" => Some("EgWKAQIIAWoKEAkQBRAKEAMQBA=="),
            "videos" => Some("EgWKAQIQAWoKEAkQChAFEAMQBA=="),
            "albums" => Some("EgWKAQIYAWoKEAkQChAFEAMQBA=="),
            "artists" => Some("EgWKAQIgAWoKEAkQChAFEAMQBA=="),
            _ => None,
        };
        let Some(p) = params else {
            let sum = self.search_summary(query).await?;
            let mut items: Vec<YTItem> = sum.top.into_iter().collect();
            items.extend(sum.sections.into_iter().flat_map(|s| s.items));
            return Ok(SearchResult { items: search::dedup_items(items), continuation: None });
        };
        let (mut cands, continuation) = self.search_filtered_candidates(query, p).await?;
        cands = search::dedup_candidates(cands);
        if filter == "songs" {
            let allow_long = crate::youtube::quality::query_allows_long_or_mix(query);
            if !allow_long {
                cands.retain(|c| match &c.item {
                    YTItem::Song(s) => {
                        !s.duration.is_some_and(|d| d > crate::youtube::quality::MAX_STUDIO_DURATION_SECS || d < 30)
                            && !crate::youtube::quality::is_compilation_or_bootleg_title(&s.title)
                    }
                    _ => true,
                });
            }
            search::rank_songs(&mut cands, query);
            let mut seen_keys = std::collections::HashSet::new();
            cands.retain(|c| match &c.item {
                YTItem::Song(s) => seen_keys.insert(crate::youtube::quality::canonical_dedupe_key(&s.title, &s.artist_names())),
                _ => true,
            });
        }
        Ok(SearchResult {
            items: cands.into_iter().map(|c| c.item).collect(),
            continuation,
        })
    }

    pub async fn search_continuation(&self, token: &str) -> Result<SearchResult, String> {
        let response = self
            .post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let shelf = response
            .get("continuationContents")
            .get("musicShelfContinuation");
        let items: Vec<YTItem> = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None))
            .collect();
        let continuation = if items.is_empty() {
            None
        } else {
            shelf.continuation()
        };
        Ok(SearchResult {
            items,
            continuation,
        })
    }

    pub async fn album(&self, browse_id: &str) -> Result<AlbumPage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let columns = response.get("contents").get("twoColumnBrowseResultsRenderer");
        let header = columns
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .first_child("musicResponsiveHeaderRenderer");
        let title = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the album title.".to_string())?;

        let canonical = response
            .get("microformat")
            .get("microformatDataRenderer")
            .get("urlCanonical")
            .string();
        let playlist_id = canonical
            .and_then(|c| c.split("list=").nth(1).map(|s| s.to_string()));

        let album = AlbumItem {
            browse_id: browse_id.to_string(),
            playlist_id,
            title,
            artists: renderers::as_artists(&renderers::names_only(
                &header.get("straplineTextOne").runs(),
            )),
            year: header
                .get("subtitle")
                .runs()
                .last()
                .and_then(|r| r.text.parse::<i64>().ok()),
            thumbnail: header.get("thumbnail").thumbnail_url().unwrap_or_default(),
            explicit: false,
        };

        let secondary = columns
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents");
        let tracks = secondary
            .first_child("musicShelfRenderer")
            .get("contents")
            .children("musicResponsiveListItemRenderer");
        let songs = tracks
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, Some(&album)).and_then(|i| i.song().cloned()))
            .collect();
        let other_versions = secondary
            .array()
            .iter()
            .find_map(renderers::section)
            .map(|s| s.items)
            .unwrap_or_default();

        Ok(AlbumPage {
            album,
            songs,
            other_versions,
            description: header
                .get("description")
                .get("musicDescriptionShelfRenderer")
                .get("description")
                .text(),
        })
    }

    pub async fn artist(&self, browse_id: &str) -> Result<ArtistPage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let header = if response.get("header").get("musicImmersiveHeaderRenderer").exists() {
            response.get("header").get("musicImmersiveHeaderRenderer")
        } else {
            response.get("header").get("musicVisualHeaderRenderer")
        };
        let name = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the artist name.".to_string())?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let subscribe = header
            .get("subscriptionButton")
            .get("subscribeButtonRenderer");

        Ok(ArtistPage {
            artist: ArtistItem {
                id: browse_id.to_string(),
                title: name,
                thumbnail: header
                    .get("thumbnail")
                    .thumbnail_url()
                    .or_else(|| header.get("foregroundThumbnail").thumbnail_url()),
                subtitle: None,
            },
            banner: header.get("thumbnail").thumbnail_url(),
            subscribers: subscribe
                .get("longSubscriberCountText")
                .text()
                .or_else(|| subscribe.get("shortSubscriberCountText").text()),
            monthly_listeners: header.get("monthlyListenerCount").text(),
            description: header.get("description").text().or_else(|| {
                contents
                    .first_child("musicDescriptionShelfRenderer")
                    .get("description")
                    .text()
            }),
            shuffle_endpoint: Self::watch_endpoint(
                &header
                    .get("playButton")
                    .get("buttonRenderer")
                    .get("navigationEndpoint"),
            ),
            radio_endpoint: Self::watch_endpoint(
                &header
                    .get("startRadioButton")
                    .get("buttonRenderer")
                    .get("navigationEndpoint"),
            ),
            sections: contents
                .array()
                .iter()
                .filter_map(renderers::section)
                .collect(),
        })
    }

    pub async fn playlist(&self, playlist_id: &str) -> Result<PlaylistPage, String> {
        let browse_id = if playlist_id.starts_with("VL") {
            playlist_id.to_string()
        } else {
            format!("VL{}", playlist_id)
        };
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let columns = response.get("contents").get("twoColumnBrowseResultsRenderer");
        let base = columns
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .at(0);
        let header = if base.get("musicResponsiveHeaderRenderer").exists() {
            base.get("musicResponsiveHeaderRenderer")
        } else {
            base.get("musicEditablePlaylistDetailHeaderRenderer")
                .get("header")
                .get("musicResponsiveHeaderRenderer")
        };
        let title = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the playlist title.".to_string())?;
        let shelf = columns
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicPlaylistShelfRenderer");

        let songs = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();

        Ok(PlaylistPage {
            playlist: PlaylistItem {
                id: playlist_id.to_string(),
                title,
                author: header.get("straplineTextOne").text(),
                song_count_text: header
                    .get("secondSubtitle")
                    .runs()
                    .first()
                    .map(|r| r.text.clone()),
                thumbnail: header.get("thumbnail").thumbnail_url(),
            },
            songs,
            continuation: shelf
                .get("contents")
                .continuation()
                .or_else(|| shelf.continuation()),
        })
    }

    pub async fn playlist_continuation(
        &self,
        token: &str,
    ) -> Result<(Vec<SongItem>, Option<String>), String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let appended = response
            .get("onResponseReceivedActions")
            .at(0)
            .get("appendContinuationItemsAction")
            .get("continuationItems");
        if appended.exists() {
            let songs = appended
                .children("musicResponsiveListItemRenderer")
                .into_iter()
                .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
                .collect();
            return Ok((songs, appended.continuation()));
        }
        let shelf = response
            .get("continuationContents")
            .get("musicPlaylistShelfContinuation");
        let songs = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        Ok((songs, shelf.continuation()))
    }

    pub async fn browse_section(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<Vec<YTItem>, String> {
        let mut body = json!({ "browseId": browse_id });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, body, &[])
            .await?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let mut items = Vec::new();
        for content in contents.array() {
            if let Some(sec) = renderers::section(&content) {
                items.extend(sec.items);
            }
            let grid = content.get("gridRenderer").get("items");
            for item in grid.array() {
                if item.get("musicTwoRowItemRenderer").exists() {
                    if let Some(parsed) =
                        renderers::two_row_item(&item.get("musicTwoRowItemRenderer"))
                    {
                        items.push(parsed);
                    }
                }
            }
        }
        Ok(items)
    }

    // the moods and genres page search opens on, each grid's title and its tiles
    pub async fn moods_and_genres(&self) -> Result<Vec<MoodSection>, String> {
        self.ensure_visitor_data().await;
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": "FEmusic_moods_and_genres" }),
                &[],
            )
            .await?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let sections = contents
            .array()
            .into_iter()
            .filter_map(|content| {
                let grid = content.get("gridRenderer");
                let title = grid
                    .get("header")
                    .get("gridHeaderRenderer")
                    .get("title")
                    .text()?;
                let items: Vec<MoodItem> = grid
                    .get("items")
                    .children("musicNavigationButtonRenderer")
                    .into_iter()
                    .filter_map(|button| {
                        let endpoint = button.get("clickCommand").get("browseEndpoint");
                        Some(MoodItem {
                            title: button.get("buttonText").text()?,
                            stripe_color: button.get("solid").get("leftStripeColor").int(),
                            browse_id: endpoint.get("browseId").string()?,
                            params: endpoint.get("params").string(),
                        })
                    })
                    .collect();
                (!items.is_empty()).then_some(MoodSection { title, items })
            })
            .collect();
        Ok(sections)
    }

    pub fn next<'a>(
        &'a self,
        endpoint: WatchEndpoint,
        continuation: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<NextResult, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let mut body = json!({
                "enablePersistentPlaylistPanel": true,
                "isAudioOnly": true,
            });
            if let Some(ref v) = endpoint.video_id {
                body["videoId"] = json!(v);
            }
            if let Some(ref p) = endpoint.playlist_id {
                body["playlistId"] = json!(p);
            }
            if let Some(ref p) = endpoint.params {
                body["params"] = json!(p);
            }
            if let Some(idx) = endpoint.index {
                body["index"] = json!(idx);
            }
            if let Some(ref c) = continuation {
                body["continuation"] = json!(c);
            }

            let response = self
                .post("next", &YouTubeClient::WEB_REMIX, body, &[])
                .await?;
            let tabs = response
                .get("contents")
                .get("singleColumnMusicWatchNextResultsRenderer")
                .get("tabbedRenderer")
                .get("watchNextTabbedResultsRenderer")
                .get("tabs");
            let panel = if response
                .get("continuationContents")
                .get("playlistPanelContinuation")
                .exists()
            {
                response
                    .get("continuationContents")
                    .get("playlistPanelContinuation")
            } else {
                tabs.at(0)
                    .get("tabRenderer")
                    .get("content")
                    .get("musicQueueRenderer")
                    .get("content")
                    .get("playlistPanelRenderer")
            };

            let mut items = Vec::new();
            let mut current_index = None;
            for content in panel.get("contents").array() {
                let renderer = if content.get("playlistPanelVideoRenderer").exists() {
                    content.get("playlistPanelVideoRenderer")
                } else {
                    content
                        .get("playlistPanelVideoWrapperRenderer")
                        .get("primaryRenderer")
                        .get("playlistPanelVideoRenderer")
                };
                if let Some(song) = renderers::queue_item(&renderer) {
                    if renderer.get("selected").bool() == Some(true) {
                        current_index = Some(items.len());
                    }
                    items.push(song);
                }
            }

            let lyrics_browse_id = tabs
                .at(1)
                .get("tabRenderer")
                .get("endpoint")
                .get("browseEndpoint")
                .get("browseId")
                .string();
            let related_browse_id = tabs
                .at(2)
                .get("tabRenderer")
                .get("endpoint")
                .get("browseEndpoint")
                .get("browseId")
                .string();

            let automix = panel
                .get("contents")
                .last()
                .get("automixPreviewVideoRenderer")
                .get("content")
                .get("automixPlaylistVideoRenderer")
                .get("navigationEndpoint")
                .get("watchPlaylistEndpoint");

            if continuation.is_none() {
                if let Some(playlist_id) = automix.get("playlistId").string() {
                    if let Ok(mix) = self
                        .next(
                            WatchEndpoint {
                                video_id: None,
                                playlist_id: Some(playlist_id),
                                params: automix.get("params").string(),
                                index: None,
                            },
                            None,
                        )
                        .await
                    {
                        let known: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
                        items.extend(mix.items.into_iter().filter(|i| !known.contains(&i.id)));
                        return Ok(NextResult {
                            items,
                            current_index,
                            continuation: mix.continuation,
                            lyrics_browse_id,
                            related_browse_id,
                        });
                    }
                }
            }

            Ok(NextResult {
                items,
                current_index,
                continuation: panel.continuation(),
                lyrics_browse_id,
                related_browse_id,
            })
        })
    }

    // the shelves on a song's related tab, songs, albums, artists and playlists like it
    pub async fn related(&self, browse_id: &str) -> Result<Vec<FeedSection>, String> {
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, json!({ "browseId": browse_id }), &[])
            .await?;
        Ok(response
            .get("contents")
            .get("sectionListRenderer")
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect())
    }

    pub async fn lyrics(&self, browse_id: &str) -> Result<Option<String>, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        Ok(response
            .get("contents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicDescriptionShelfRenderer")
            .get("description")
            .text())
    }

    pub async fn stream(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
    ) -> Result<StreamInfo, String> {
        self.stream_with_quality(video_id, prefer_high_quality, None).await
    }

    pub async fn stream_with_quality(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        quality: Option<&str>,
    ) -> Result<StreamInfo, String> {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.stream_cache.read().await.get(video_id).cloned() {
            if cached.expires_at_unix > now_unix {
                return Ok(cached);
            }
        }

        let mut reasons = Vec::new();
        // Proven fallback chain covering studio tracks AND rare meme/indie/UGC uploads:
        // VISION_OS -> ANDROID_VR -> IPAD_OS -> IOS_MUSIC -> TV_EMBEDDED -> ANDROID_TESTSUITE -> WEB_EMBEDDED_PLAYER
        const ANDROID_TESTSUITE: YouTubeClient = YouTubeClient {
            name: "ANDROID_TESTSUITE",
            version: "1.9",
            id: "30",
            user_agent: "com.google.android.youtube/1.9 (Linux; U; Android 11) gzip",
            os_name: Some("Android"),
            os_version: Some("11"),
            device_make: None,
            device_model: None,
            api_origin: "https://www.youtube.com",
            api_format_version: "2",
            client_screen: Some("WATCH"),
            platform: Some("MOBILE"),
            own_visitor_id: true,
            send_origin_headers: false,
        };
        const WEB_EMBEDDED_PLAYER: YouTubeClient = YouTubeClient {
            name: "WEB_EMBEDDED_PLAYER",
            version: "1.20260707.01.00",
            id: "56",
            user_agent: YouTubeClient::WEB_USER_AGENT,
            os_name: None,
            os_version: None,
            device_make: None,
            device_model: None,
            api_origin: "https://www.youtube.com",
            api_format_version: "1",
            client_screen: Some("EMBED"),
            platform: None,
            own_visitor_id: false,
            send_origin_headers: true,
        };
        let pool = [
            YouTubeClient::VISION_OS,
            YouTubeClient::ANDROID_VR,
            YouTubeClient::IPAD_OS,
            YouTubeClient::IOS_MUSIC,
            YouTubeClient::TV_EMBEDDED,
            ANDROID_TESTSUITE,
            WEB_EMBEDDED_PLAYER,
        ];
        let start_idx = (*self.last_working_client.read().await).min(pool.len() - 1);
        let order: Vec<usize> = (0..pool.len()).map(|off| (start_idx + off) % pool.len()).collect();
        let port = self.get_proxy_port().await;

        let cooldowns = self.client_cooldowns.read().await.clone();
        let any_healthy = order
            .iter()
            .any(|&idx| cooldowns.get(pool[idx].name).copied().unwrap_or(0) <= now_unix);

        for idx in order {
            let client = &pool[idx];
            if any_healthy && cooldowns.get(client.name).copied().unwrap_or(0) > now_unix {
                continue;
            }
            let response = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(reason) => {
                    let lower = reason.to_lowercase();
                    // Only put a client on global cooldown for IP/rate-limit/bot errors,
                    // not for per-video LOGIN_REQUIRED/UNPLAYABLE on a single UGC/meme upload.
                    if lower.contains("429")
                        || lower.contains("403")
                        || lower.contains("not a bot")
                        || lower.contains("too many")
                    {
                        self.client_cooldowns.write().await.insert(client.name, now_unix + 300);
                    }
                    reasons.push(format!("{}: {}", client.name, reason));
                    continue;
                }
            };

            let Some((mut info, size, init_end)) =
                self.pick_stream(&response, client, prefer_high_quality, quality, video_id, port)
            else {
                reasons.push(format!("{}: no playable stream found", client.name));
                continue;
            };
            // Verify stream serves past 1 MB on iOS/iPadOS (and sized non-VISIONOS streams);
            // for unsized muxed formats on meme/UGC uploads, probe byte 0..=1023 so short clips never falsely fail.
            let is_ios = client.name == "IOS" || client.name == "IOS_MUSIC";
            let needs_end_probe = is_ios || (client.name != "VISIONOS" && size.is_some_and(|s| s > 1024));
            let needs_start_probe = !needs_end_probe && client.name != "VISIONOS";
            let (whole, patched_init) = if needs_end_probe {
                tokio::join!(
                    self.serves_whole_song(&info, size),
                    self.fetch_patched_init(&info, init_end)
                )
            } else if needs_start_probe {
                tokio::join!(
                    self.serves_first_bytes(&info),
                    self.fetch_patched_init(&info, init_end)
                )
            } else {
                (true, self.fetch_patched_init(&info, init_end).await)
            };
            if !whole {
                reasons.push(format!("{}: only serves the start of the song", client.name));
                continue;
            }
            info.patched_init = patched_init;
            *self.last_working_client.write().await = idx;
            // prune expired links and keep up to 160 valid stream URLs so replaying/shuffling avoids re-hitting /player
            let mut cache = self.stream_cache.write().await;
            cache.retain(|_, v| v.expires_at_unix > now_unix);
            while cache.len() >= 160 {
                let Some(oldest) = cache.iter().min_by_key(|(_, v)| v.expires_at_unix).map(|(k, _)| k.clone()) else {
                    break;
                };
                cache.remove(&oldest);
            }
            cache.insert(video_id.to_string(), info.clone());
            return Ok(info);
        }

        if reasons.is_empty() {
            Err("Couldn't play this song.".to_string())
        } else {
            Err(reasons.join(" | "))
        }
    }

    pub async fn cached_stream(&self, video_id: &str) -> Option<StreamInfo> {
        self.stream_cache.read().await.get(video_id).cloned()
    }

    pub async fn invalidate_stream(&self, video_id: &str) {
        self.stream_cache.write().await.remove(video_id);
    }

    pub async fn stream_cache_len(&self) -> usize {
        self.stream_cache.read().await.len()
    }

    pub async fn clear_stream_cache(&self) -> usize {
        let mut guard = self.stream_cache.write().await;
        let n = guard.len();
        guard.clear();
        n
    }

    // one client's player answer, resetting visitorData + brief backoff if youtube rate-limits or raises a bot check
    async fn player_with_retry(&self, client: &YouTubeClient, video_id: &str) -> Result<Json, String> {
        let answer = self.player(client, video_id).await;
        if let Err(ref reason) = answer {
            let lower = reason.to_lowercase();
            let transient = lower.contains("not a bot")
                || lower.contains("login_required")
                || lower.contains("429")
                || lower.contains("403")
                || lower.contains("unplayable")
                || lower.contains("unavailable")
                || lower.contains("too many");
            if transient {
                self.reset_visitor_for(client).await;
                self.reset_po_token().await;
                tokio::time::sleep(Duration::from_millis(320)).await;
                return self.player(client, video_id).await;
            }
        }
        answer
    }

    // one client's player answer, or youtube's reason when it won't play the song for that client
    async fn player(&self, client: &YouTubeClient, video_id: &str) -> Result<Json, String> {
        let response = self
            .post_with(
                &self.play_http(),
                "player",
                client,
                json!({
                    "videoId": video_id,
                    "cpn": Self::new_cpn(),
                    "contentCheckOk": true,
                    "racyCheckOk": true,
                }),
                &[],
            )
            .await?;
        let playability = response.get("playabilityStatus");
        let status = playability.get("status").string().unwrap_or_else(|| "UNKNOWN".to_string());
        if status != "OK" {
            return Err(playability.get("reason").string().unwrap_or(status));
        }
        Ok(response)
    }

    // verifies the stream URL returns audio bytes at offset 0 (used for unsized muxed UGC/meme streams)
    async fn serves_first_bytes(&self, info: &StreamInfo) -> bool {
        let mut req = self
            .play_http()
            .get(&info.url)
            .header("Range", "bytes=0-1023")
            .timeout(Duration::from_secs(8));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        match req.send().await {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }

    // ipad links answer 403 past their first megabyte, and webkit then plays silence until the song's full length
    async fn serves_whole_song(&self, info: &StreamInfo, size: Option<u64>) -> bool {
        // without a size, ask well past that first megabyte, where a song shorter than that answers 416
        let (byte, size_known) = match size {
            Some(s) if s > 1 => (s - 1, true),
            _ => (2 * 1024 * 1024, false),
        };
        let mut req = self
            .play_http()
            .get(&info.url)
            .header("Range", format!("bytes={}-{}", byte, byte))
            .timeout(Duration::from_secs(8));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        match req.send().await {
            Ok(resp) => resp.status().is_success() || (!size_known && resp.status().as_u16() == 416),
            Err(_) => false,
        }
    }

    // fetch the fMP4 init segment (ftyp + moov) and zero its header durations so CoreMedia doesn't double-count them
    async fn fetch_patched_init(&self, info: &StreamInfo, init_end: Option<u64>) -> Option<Vec<u8>> {
        if info.codec != "AAC" {
            return None;
        }
        let end = init_end.filter(|&e| (32..=65_535).contains(&e)).unwrap_or(4095);
        let mut req = self
            .play_http()
            .get(&info.url)
            .header("Range", format!("bytes=0-{}", end))
            .timeout(Duration::from_secs(8));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let resp = req.send().await.ok()?;
        let status = resp.status().as_u16();
        if status != 200 && status != 206 {
            return None;
        }
        if status == 206 {
            let cr = resp.headers().get("content-range")?.to_str().ok()?;
            if !cr.trim().starts_with("bytes 0-") {
                return None;
            }
        }
        let mut buf = resp.bytes().await.ok()?.to_vec();
        let moov_end = proxy::patch_fmp4_init(&mut buf)?;
        buf.truncate(moov_end);
        Some(buf)
    }

    fn pick_stream(
        &self,
        response: &Json,
        client: &YouTubeClient,
        prefer_high_quality: bool,
        quality: Option<&str>,
        video_id: &str,
        proxy_port: u16,
    ) -> Option<(StreamInfo, Option<u64>, Option<u64>)> {
        let streaming = response.get("streamingData");
        let lifetime = streaming.get("expiresInSeconds").int().unwrap_or(21_540);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let expires_at_unix = now_unix + lifetime - 60;
        let loudness = response
            .get("playerConfig")
            .get("audioConfig")
            .get("loudnessDb")
            .double();

        let mut audio: Vec<&Json> = streaming
            .get("adaptiveFormats")
            .array()
            .iter()
            .filter(|f| {
                let mime = f.get("mimeType").string().unwrap_or_default();
                supported_audio_mime(&mime)
                    && f.get("url").string().is_some()
            })
            .collect();

        // Fallback to muxed formats (video/mp4 with AAC audio) when adaptiveFormats lacks audio-only URLs
        // (common on rare meme/UGC uploads or embedded player responses).
        if audio.is_empty() {
            audio = streaming
                .get("formats")
                .array()
                .iter()
                .filter(|f| {
                    let mime = f.get("mimeType").string().unwrap_or_default();
                    supported_muxed_audio_mime(&mime)
                        && f.get("url").string().is_some()
                })
                .collect();
        }

        // aac in mp4 wins whenever there is one, and webm opus is only the fallback for a client that offers no mp4
        audio.sort_by_key(|f| {
            let mime = f.get("mimeType").string().unwrap_or_default();
            let is_mp4 = mime.starts_with("audio/mp4") || mime.starts_with("video/mp4");
            let bitrate = f.get("bitrate").int().unwrap_or(0);
            (if is_mp4 { 1 } else { 0 }, bitrate)
        });

        let tier = quality.unwrap_or(if prefer_high_quality { "high" } else { "low" });
        let format: &Json = match tier {
            "low" => audio
                .iter()
                .copied()
                .filter(|f| {
                    let m = f.get("mimeType").string().unwrap_or_default();
                    m.starts_with("audio/mp4") || m.starts_with("video/mp4")
                })
                .min_by_key(|f| f.get("bitrate").int().unwrap_or(i64::MAX))
                .or_else(|| audio.first().copied()),
            "medium" => {
                let mp4s: Vec<&Json> = audio
                    .iter()
                    .copied()
                    .filter(|f| {
                        let m = f.get("mimeType").string().unwrap_or_default();
                        m.starts_with("audio/mp4") || m.starts_with("video/mp4")
                    })
                    .collect();
                mp4s.iter()
                    .rev()
                    .copied()
                    .find(|f| f.get("bitrate").int().unwrap_or(0) <= 145_000)
                    .or_else(|| mp4s.first().copied())
                    .or_else(|| audio.first().copied())
            }
            _ => {
                if prefer_high_quality || tier == "high" || tier == "auto" {
                    audio.last().copied()
                } else {
                    audio
                        .iter()
                        .copied()
                        .find(|f| {
                            let m = f.get("mimeType").string().unwrap_or_default();
                            m.starts_with("audio/mp4") || m.starts_with("video/mp4")
                        })
                        .or_else(|| audio.first().copied())
                }
            }
        }?;

        let url = format.get("url").string()?;
        let mime = format.get("mimeType").string().unwrap_or_default();
        let codec = if mime.starts_with("audio/mp4") || mime.starts_with("video/mp4") {
            "AAC".to_string()
        } else {
            "Opus".to_string()
        };
        let sample_rate = format.get("audioSampleRate").int();
        let format_label = match sample_rate {
            Some(sr) => format!("{} · {:.1} kHz", codec, (sr as f64) / 1000.0),
            None => codec.clone(),
        };
        let proxy_url = format!("http://127.0.0.1:{}/stream/{}", proxy_port, video_id);

        let size = format.get("contentLength").int().and_then(|n| u64::try_from(n).ok());
        let info = StreamInfo {
            url,
            proxy_url,
            headers: client.stream_headers(),
            codec,
            sample_rate,
            bitrate: format.get("bitrate").int(),
            loudness_db: format.get("loudnessDb").double().or(loudness),
            expires_at_unix,
            is_hls: false,
            approx_duration: format.get("approxDurationMs").double().map(|ms| ms / 1000.0),
            format_label,
            content_length: size,
            mime_type: (!mime.is_empty()).then_some(mime),
            patched_init: None,
        };
        let init_end = format
            .get("initRange")
            .get("end")
            .int()
            .and_then(|n| u64::try_from(n).ok());
        Some((info, size, init_end))
    }

    // description text off youtube's player metadata for the song about sheet
    pub async fn media_description(&self, video_id: &str) -> Option<String> {
        let response = self
            .post(
                "player",
                &YouTubeClient::WEB_REMIX,
                json!({ "videoId": video_id, "contentCheckOk": true, "racyCheckOk": true }),
                &[],
            )
            .await
            .ok()?;
        let desc = response.get("videoDetails").get("shortDescription").string()?;
        let trimmed = desc.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    // finds the official music video id matching a song (with positive + negative cache so replays never re-search)
    pub async fn find_music_video_id(&self, song: &SongItem) -> Option<String> {
        if song.is_video() {
            return Some(song.id.clone());
        }
        if let Some(cached) = self.mv_id_cache.read().await.get(&song.id).cloned() {
            return cached;
        }
        let found = self.find_music_video_id_uncached(song).await;
        let mut cache = self.mv_id_cache.write().await;
        if cache.len() >= 300 {
            cache.clear();
        }
        cache.insert(song.id.clone(), found.clone());
        found
    }

    async fn find_music_video_id_uncached(&self, song: &SongItem) -> Option<String> {
        let artist_full = song.artist_names();
        let want_title = fold_match(&song.title);
        if want_title.is_empty() || artist_full.trim().is_empty() {
            return None;
        }
        let want_artists: Vec<String> = split_artists(&artist_full);
        let primary_artist = song
            .artists
            .first()
            .map(|a| a.name.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(artist_full.trim());
        let want_channel_ids: Vec<&str> = song
            .artists
            .iter()
            .filter_map(|a| a.id.as_deref())
            .filter(|id| !id.is_empty())
            .collect();
        let raw_song_lower = song.title.to_lowercase();
        let song_dur = song.duration.filter(|&d| d > 0);

        let score_candidate = |cand: &SongItem, from_artist_channel: bool| -> Option<i32> {
            // reject the studio audio track itself unless it's actually a video
            if cand.id == song.id && !cand.is_video() {
                return None;
            }
            let ct = fold_match(&cand.title);
            if ct.is_empty() {
                return None;
            }
            let title_exact = ct == want_title;
            let title_contains = ct.contains(&want_title) || (want_title.len() >= 5 && want_title.contains(&ct));
            if !title_exact && !title_contains {
                return None;
            }

            // verify artist identity via channel ID, artist/channel name (including VEVO), or artist name in video title (for label/director channels)
            let cand_channel_match = from_artist_channel
                || (!want_channel_ids.is_empty()
                    && cand
                        .artists
                        .iter()
                        .filter_map(|a| a.id.as_deref())
                        .any(|cid| want_channel_ids.contains(&cid)));
            let cand_artists: Vec<String> = cand.artists.iter().flat_map(|a| split_artists(&a.name)).collect();
            let cand_artist_name_match = want_artists.iter().any(|wa| {
                cand_artists.iter().any(|ca| {
                    let ca_vevo = ca.strip_suffix("vevo").unwrap_or(ca);
                    ca == wa || ca_vevo == wa || ca.contains(wa.as_str()) || (ca.len() >= 3 && wa.contains(ca.as_str()))
                })
            });

            // strictly require the video to belong to the artist's own channel (or VEVO/official artist channel) — never accept random third-party uploads
            if !from_artist_channel && !cand_channel_match && !cand_artist_name_match {
                return None;
            }

            // duration sanity: skip 15s teasers or 1-hour loops/full albums
            if let (Some(sd), Some(cd)) = (song_dur, cand.duration.filter(|&d| d > 0)) {
                if cd < (sd / 2).max(30) || cd > sd + 240 {
                    return None;
                }
            }

            let raw_cand_lower = cand.title.to_lowercase();
            // hard-reject lyric videos, audio-only uploads, and fan edits unless the song itself is that version
            let hard_reject = [
                "official audio",
                "audio only",
                "(audio)",
                "[audio]",
                "lyric video",
                "lyrics",
                "lyric",
                "karaoke",
                "slowed",
                "reverb",
                "sped up",
                "nightcore",
                "reaction",
                "teaser",
                "trailer",
                "behind the scenes",
                "making of",
                "1 hour",
                "mashup",
                "fan made",
                "fan video",
                "amv",
            ];
            for term in hard_reject {
                if raw_cand_lower.contains(term) && !raw_song_lower.contains(term) {
                    return None;
                }
            }

            let mut score: i32 = 0;

            if title_exact {
                score += 60;
            } else {
                score += 38;
            }
            if from_artist_channel || cand_channel_match {
                score += 80;
            } else if cand_artist_name_match {
                score += 55;
            }
            if cand.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_OMV") {
                score += 50;
            }
            if raw_cand_lower.contains("official music video")
                || raw_cand_lower.contains("official video")
                || raw_cand_lower.contains("official mv")
                || raw_cand_lower.contains("official m/v")
                || raw_cand_lower.contains("(m/v)")
            {
                score += 35;
            }
            if cand.artists.iter().any(|a| a.name.to_lowercase().ends_with("vevo")) {
                score += 25;
            }
            if let (Some(sd), Some(cd)) = (song_dur, cand.duration.filter(|&d| d > 0)) {
                let diff = cd - sd;
                if (-15..=90).contains(&diff) {
                    score += 15;
                }
            }

            // softly penalize alternate performances so official studio MVs always win when available
            let soft_penalties = [
                ("instrumental", -120),
                ("cover", -120),
                ("live", -75),
                ("concert", -90),
                ("acoustic", -80),
                ("remix", -80),
            ];
            for (term, penalty) in soft_penalties {
                if raw_cand_lower.contains(term) && !raw_song_lower.contains(term) {
                    score += penalty;
                }
            }
            Some(score)
        };

        let mut best: Option<(i32, String)> = None;
        let consider = |best: &mut Option<(i32, String)>, cand: &SongItem, from_artist_channel: bool| {
            if let Some(sc) = score_candidate(cand, from_artist_channel) {
                if best.as_ref().is_none_or(|(b, _)| sc > *b) {
                    *best = Some((sc, cand.id.clone()));
                }
            }
        };

        // Stage 1: check the primary artist's official YouTube Music channel Videos section first
        if let Some(artist_id) = want_channel_ids.first() {
            if let Ok(page) = self.artist(artist_id).await {
                for sec in &page.sections {
                    let is_video_sec = sec.title.to_lowercase().contains("video");
                    for item in &sec.items {
                        if let YTItem::Song(c) = item {
                            if is_video_sec || c.is_video() {
                                consider(&mut best, c, true);
                            }
                        }
                    }
                }
                if let Some((sc, id)) = &best {
                    if *sc >= 110 {
                        return Some(id.clone());
                    }
                }
            }
        }

        // Stage 2: search YouTube Music videos explicitly for "{artist} {title} official music video"
        let q1 = format!("{primary_artist} {want_title} official music video");
        if let Ok(found) = self.search(&q1, "videos").await {
            for item in &found.items {
                if let YTItem::Song(c) = item {
                    consider(&mut best, c, false);
                }
            }
        }
        if let Some((sc, id)) = &best {
            if *sc >= 95 {
                return Some(id.clone());
            }
        }

        // Stage 3: broader fallback search "{artist} {title}" in videos (catches non-English MVs without "official music video" in title)
        let q2 = format!("{primary_artist} {want_title}");
        if let Ok(found) = self.search(&q2, "videos").await {
            for item in &found.items {
                if let YTItem::Song(c) = item {
                    consider(&mut best, c, false);
                }
            }
        }

        best.filter(|(sc, _)| *sc >= 95).map(|(_, id)| id)
    }

    // resolves an adaptive h.264 mp4 video stream for pure rust playback up to the requested vertical resolution (e.g. 480, 720, 1080)
    pub async fn video_stream(&self, video_id: &str, max_height: u32) -> Result<VideoStreamInfo, String> {
        let max_height = max_height.clamp(240, 2160);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some((cached, exp)) = self.video_stream_cache.read().await.get(&(video_id.to_string(), max_height)).cloned() {
            if exp > now_unix {
                return Ok(cached);
            }
        }
        let clients = [YouTubeClient::VISION_OS, YouTubeClient::IPAD_OS, YouTubeClient::ANDROID_VR];
        let start_idx = (*self.last_working_client.read().await).min(clients.len() - 1);
        for off in 0..clients.len() {
            let client = &clients[(start_idx + off) % clients.len()];
            let Ok(response) = self.player_with_retry(client, video_id).await else { continue };
            let mut failed_heights: Vec<u32> = Vec::new();
            for mut picked in self.pick_video_streams(&response, client, video_id, max_height) {
                if self.serves_whole_url(&picked.url, &picked.headers, picked.content_length).await {
                    // drop any higher tiers that failed the range check so the UI only offers playable qualities
                    picked.available_heights.retain(|h| !failed_heights.contains(h));
                    let mut vcache = self.video_stream_cache.write().await;
                    vcache.retain(|_, (_, exp)| *exp > now_unix);
                    if vcache.len() >= 60 {
                        vcache.clear();
                    }
                    // YouTube stream URLs stay valid for ~5h; cache conservatively for 3h
                    vcache.insert((video_id.to_string(), max_height), (picked.clone(), now_unix + 3 * 3600));
                    return Ok(picked);
                }
                failed_heights.push(picked.height);
            }
        }
        Err("Couldn't find a playable H.264 video stream.".into())
    }

    fn pick_video_streams(
        &self,
        response: &Json,
        client: &YouTubeClient,
        video_id: &str,
        max_height: u32,
    ) -> Vec<VideoStreamInfo> {
        let formats = response.get("streamingData").get("adaptiveFormats").array();
        let mut h264: Vec<(u32, u32, &Json)> = formats
            .iter()
            .filter_map(|f| {
                let mime = f.get("mimeType").string()?;
                if !mime.starts_with("video/mp4") || !mime.contains("avc1") {
                    return None;
                }
                let _url = f.get("url").string()?;
                let h = f.get("height").int().and_then(|v| u32::try_from(v).ok())?;
                let br = f.get("bitrate").int().and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
                // require dash initRange + indexRange so the pure-rust segment demuxer can play it
                if !f.get("initRange").exists() || !f.get("indexRange").exists() {
                    return None;
                }
                (h >= 240).then_some((h, br, f))
            })
            .collect();
        if h264.is_empty() {
            return Vec::new();
        }
        // collect all distinct available heights (descending) and pick the highest-bitrate stream for each height
        h264.sort_by_key(|(h, br, _)| (*h, *br));
        let mut by_height: Vec<(u32, u32, &Json)> = Vec::new();
        for &(h, br, f) in h264.iter().rev() {
            if !by_height.iter().any(|(eh, _, _)| *eh == h) {
                by_height.push((h, br, f));
            }
        }
        let available_heights: Vec<u32> = by_height.iter().map(|(h, _, _)| *h).collect();

        // try sharpest stream <= max_height first, stepping down cleanly if a higher tier fails range check
        let mut ordered: Vec<&(u32, u32, &Json)> = by_height.iter().filter(|(h, _, _)| *h <= max_height).collect();
        if ordered.is_empty() {
            if let Some(smallest) = by_height.last() {
                ordered.push(smallest);
            }
        }
        ordered
            .into_iter()
            .filter_map(|(height, _, f)| {
                let url = f.get("url").string()?;
                let width = f.get("width").int().and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
                let fps = f.get("fps").int().and_then(|v| u32::try_from(v).ok()).unwrap_or(30);
                let range = |name: &str| -> Option<(u64, u64)> {
                    let obj = f.get(name);
                    let s = obj.get("start").int().and_then(|v| u64::try_from(v).ok())?;
                    let e = obj.get("end").int().and_then(|v| u64::try_from(v).ok())?;
                    (e >= s).then_some((s, e))
                };
                let duration = f
                    .get("approxDurationMs")
                    .double()
                    .map(|ms| ms / 1000.0)
                    .or_else(|| response.get("videoDetails").get("lengthSeconds").double());
                Some(VideoStreamInfo {
                    video_id: video_id.to_string(),
                    url,
                    headers: client.stream_headers(),
                    width,
                    height: *height,
                    fps,
                    init_range: range("initRange"),
                    index_range: range("indexRange"),
                    content_length: f.get("contentLength").int().and_then(|v| u64::try_from(v).ok()),
                    duration,
                    available_heights: available_heights.clone(),
                })
            })
            .collect()
    }

    // checks that a stream url serves bytes near the end instead of cutting off after the first megabyte
    async fn serves_whole_url(&self, url: &str, headers: &HashMap<String, String>, size: Option<u64>) -> bool {
        let (byte, size_known) = match size {
            Some(s) if s > 1 => (s - 1, true),
            _ => (2 * 1024 * 1024, false),
        };
        let mut req = self
            .http
            .get(url)
            .header("Range", format!("bytes={byte}-{byte}"))
            .timeout(Duration::from_secs(8));
        for (k, v) in headers {
            req = req.header(k, v);
        }
        match req.send().await {
            Ok(resp) => resp.status().is_success() || (!size_known && resp.status().as_u16() == 416),
            Err(_) => false,
        }
    }

    pub async fn transcript(&self, video_id: &str) -> Result<Option<String>, String> {
        let mut raw = vec![0x0au8, 0x0bu8];
        raw.extend_from_slice(video_id.as_bytes());
        let params = base64::engine::general_purpose::STANDARD.encode(&raw);
        let response = self
            .post(
                "get_transcript",
                &YouTubeClient::WEB,
                json!({ "params": params }),
                &[],
            )
            .await?;
        let groups = response
            .get("actions")
            .at(0)
            .get("updateEngagementPanelAction")
            .get("content")
            .get("transcriptRenderer")
            .get("body")
            .get("transcriptBodyRenderer")
            .get("cueGroups")
            .array();
        let mut lines = Vec::new();
        for group in groups {
            let cue = group
                .get("transcriptCueGroupRenderer")
                .get("cues")
                .at(0)
                .get("transcriptCueRenderer");
            if let (Some(ms), Some(text)) = (
                cue.get("startOffsetMs").int(),
                cue.get("cue").get("simpleText").string(),
            ) {
                let clean = text.trim_matches(|c: char| c == '♪' || c.is_whitespace());
                if !clean.is_empty() {
                    lines.push(format!(
                        "[{:02}:{:02}.{:03}]{}",
                        ms / 60_000,
                        (ms / 1000) % 60,
                        ms % 1000,
                        clean
                    ));
                }
            }
        }
        if lines.is_empty() {
            Ok(None)
        } else {
            Ok(Some(lines.join("\n")))
        }
    }

    pub async fn subtitle_lyrics(&self, video_id: &str) -> Result<Option<String>, String> {
        if let Ok(Some(uploaded)) = self.caption_lyrics(video_id, true).await {
            return Ok(Some(uploaded));
        }
        Ok(self.transcript(video_id).await.ok().flatten())
    }

    pub async fn caption_lyrics(
        &self,
        video_id: &str,
        uploaded_only: bool,
    ) -> Result<Option<String>, String> {
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::IPAD_OS,
            YouTubeClient::WEB_REMIX,
        ];
        for client in &clients {
            let Ok(response) = self
                .post(
                    "player",
                    client,
                    json!({
                        "videoId": video_id,
                        "contentCheckOk": true,
                        "racyCheckOk": true,
                    }),
                    &[],
                )
                .await
            else {
                continue;
            };
            let tracks = response
                .get("captions")
                .get("playerCaptionsTracklistRenderer")
                .get("captionTracks")
                .array();
            let Some(auto_track) = tracks
                .iter()
                .find(|t| t.get("kind").str() == Some("asr"))
            else {
                continue;
            };
            let language = auto_track
                .get("languageCode")
                .string()
                .and_then(|l| l.split('-').next().map(|s| s.to_string()));
            let uploaded = tracks.iter().find(|t| {
                t.get("kind").str() != Some("asr")
                    && t.get("languageCode")
                        .string()
                        .and_then(|l| l.split('-').next().map(|s| s.to_string()))
                        == language
            });
            let track = if uploaded_only {
                uploaded
            } else {
                uploaded.or(Some(auto_track))
            };
            let Some(track) = track else {
                return Ok(None);
            };
            let Some(base_url) = track.get("baseUrl").string() else {
                continue;
            };
            let url = if base_url.contains("fmt=") {
                let re = Regex::new(r"fmt=[^&]+").unwrap();
                re.replace(&base_url, "fmt=json3").to_string()
            } else {
                format!("{}&fmt=json3", base_url)
            };
            let Ok(resp) = self
                .http
                .get(&url)
                .header("User-Agent", client.user_agent)
                .timeout(Duration::from_secs(10))
                .send()
                .await
            else {
                continue;
            };
            let Ok(bytes) = resp.bytes().await else {
                continue;
            };
            let Ok(json) = Json::from_slice(&bytes) else {
                continue;
            };
            if let Some(lrc) = Self::timed_text_to_lrc(&json) {
                if !lrc.is_empty() {
                    return Ok(Some(lrc));
                }
            }
        }
        Ok(None)
    }

    fn timed_text_to_lrc(json: &Json) -> Option<String> {
        let mut lines = Vec::new();
        let mut previous: Option<String> = None;
        let bracket_re = Regex::new(r"\[[^\]]*\]").unwrap();
        let ws_re = Regex::new(r"\s+").unwrap();

        for event in json.get("events").array() {
            let Some(start) = event.get("tStartMs").int() else {
                continue;
            };
            let joined: String = event
                .get("segs")
                .array()
                .into_iter()
                .filter_map(|s| s.get("utf8").string())
                .collect();
            let step1 = bracket_re.replace_all(&joined, " ");
            let step2 = step1.replace('♪', " ");
            let text = ws_re.replace_all(&step2, " ").trim().to_string();
            if text.is_empty() || previous.as_deref() == Some(text.as_str()) {
                continue;
            }
            previous = Some(text.clone());
            lines.push(format!(
                "[{:02}:{:02}.{:03}]{}",
                start / 60_000,
                (start / 1000) % 60,
                start % 1000,
                text
            ));
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    fn top_result_with_pop(card: &Json) -> Option<(YTItem, u64)> {
        let title_runs = card.get("title").runs();
        let endpoint = title_runs
            .first()
            .map(|r| r.endpoint)
            .filter(|e| e.exists())
            .unwrap_or_else(|| card.get("onTap"));
        let title = card.get("title").text().unwrap_or_default();
        let subtitle = card.get("subtitle").runs();
        let thumbnail = card.get("thumbnail").thumbnail_url();
        let explicit = card.get("subtitleBadges").has_explicit_badge();
        let pop = subtitle.iter().filter_map(|r| search::parse_popularity(&r.text)).max().unwrap_or(0);

        if let Some(video_id) = endpoint.get("watchEndpoint").get("videoId").string() {
            let mut artists: Vec<ArtistRef> = subtitle
                .iter()
                .filter(|r| {
                    r.browse_id()
                        .as_deref()
                        .map(|id| id.starts_with("UC"))
                        .unwrap_or(false)
                })
                .map(|r| ArtistRef {
                    name: r.text.clone(),
                    id: r.browse_id(),
                })
                .collect();
            if artists.is_empty() {
                for part in renderers::split_by_separator(&subtitle) {
                    let clean: Vec<ArtistRef> = renderers::names_only(&part)
                        .into_iter()
                        .filter(|r| !search::is_meta_token(&r.text))
                        .map(|r| ArtistRef { name: r.text.clone(), id: r.browse_id() })
                        .collect();
                    if !clean.is_empty() {
                        artists = clean;
                        break;
                    }
                }
            }
            let album = subtitle
                .iter()
                .find(|r| {
                    r.browse_id()
                        .as_deref()
                        .map(|id| id.starts_with("MPREb_"))
                        .unwrap_or(false)
                })
                .and_then(|r| {
                    r.browse_id().map(|id| AlbumRef {
                        name: r.text.clone(),
                        id,
                    })
                });
            let item = YTItem::Song(SongItem {
                id: video_id,
                title,
                artists,
                album,
                duration: subtitle.iter().rev().find_map(|r| renderers::parsed_duration(r.text.trim())),
                thumbnail: thumbnail.unwrap_or_default(),
                explicit,
                music_video_type: endpoint
                    .get("watchEndpoint")
                    .get("watchEndpointMusicSupportedConfigs")
                    .get("watchEndpointMusicConfig")
                    .get("musicVideoType")
                    .string(),
                source: None,
            });
            return Some((item, pop));
        }

        let browse_id = endpoint.get("browseEndpoint").get("browseId").string()?;
        let pt = endpoint.page_type().unwrap_or_default();
        if renderers::is_artist_page(&pt) {
            return Some((
                YTItem::Artist(ArtistItem {
                    id: browse_id,
                    title,
                    thumbnail,
                    subtitle: card.get("subtitle").text(),
                }),
                pop,
            ));
        }
        if renderers::is_album_page(&pt) {
            let playlist_id = card
                .get("buttons")
                .array()
                .into_iter()
                .find_map(|b| {
                    let cmd = b.get("buttonRenderer").get("command");
                    cmd.get("watchPlaylistEndpoint")
                        .get("playlistId")
                        .string()
                        .or_else(|| cmd.get("watchEndpoint").get("playlistId").string())
                });
            let mut artists: Vec<ArtistRef> = subtitle
                .iter()
                .filter(|r| r.browse_id().is_some())
                .map(|r| ArtistRef { name: r.text.clone(), id: r.browse_id() })
                .collect();
            if artists.is_empty() {
                for part in renderers::split_by_separator(&subtitle) {
                    let clean: Vec<ArtistRef> = renderers::names_only(&part)
                        .into_iter()
                        .filter(|r| !search::is_meta_token(&r.text))
                        .map(|r| ArtistRef { name: r.text.clone(), id: r.browse_id() })
                        .collect();
                    if !clean.is_empty() {
                        artists = clean;
                        break;
                    }
                }
            }
            let year = subtitle.iter().rev().find_map(|r| r.text.trim().parse::<i64>().ok().filter(|&y| (1900..=2100).contains(&y)));
            return Some((
                YTItem::Album(AlbumItem {
                    browse_id,
                    playlist_id,
                    title,
                    artists,
                    year,
                    thumbnail: thumbnail.unwrap_or_default(),
                    explicit,
                }),
                pop,
            ));
        }
        if pt == "MUSIC_PAGE_TYPE_PLAYLIST" {
            return Some((
                YTItem::Playlist(PlaylistItem {
                    id: browse_id.strip_prefix("VL").unwrap_or(&browse_id).to_string(),
                    title,
                    author: subtitle.last().map(|r| r.text.clone()),
                    song_count_text: None,
                    thumbnail,
                }),
                pop,
            ));
        }
        None
    }

    fn watch_endpoint(navigation: &Json) -> Option<WatchEndpoint> {
        let endpoint = if navigation.get("watchEndpoint").exists() {
            navigation.get("watchEndpoint")
        } else {
            navigation.get("watchPlaylistEndpoint")
        };
        if !endpoint.exists() {
            return None;
        }
        Some(WatchEndpoint {
            video_id: endpoint.get("videoId").string(),
            playlist_id: endpoint.get("playlistId").string(),
            params: endpoint.get("params").string(),
            index: None,
        })
    }
}

// only what the decoder opens, since youtube also lists he-aac and dolby tracks that end in the unplayable format popup
fn supported_audio_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    let codecs = lower.split_once("codecs=").map(|(_, c)| c.trim_matches(['\'', '"', ' ']).to_string());
    let lists = |name: &str| codecs.as_deref().is_some_and(|c| c.split(',').any(|c| c.trim() == name));
    if lower.starts_with("audio/mp4") {
        // an mp4 with no codec list is the player's plain aac
        return codecs.is_none() || lists("mp4a.40.2");
    }
    lower.starts_with("audio/webm") && lists("opus")
}

// muxed fallback for rare meme/UGC uploads where adaptiveFormats has no audio-only stream
fn supported_muxed_audio_mime(mime: &str) -> bool {
    if supported_audio_mime(mime) {
        return true;
    }
    let lower = mime.to_ascii_lowercase();
    if lower.starts_with("video/mp4") {
        let codecs = lower.split_once("codecs=").map(|(_, c)| c.trim_matches(['\'', '"', ' ']).to_string());
        return codecs.is_none()
            || codecs
                .as_deref()
                .is_some_and(|c| c.split(',').any(|t| t.trim() == "mp4a.40.2"));
    }
    false
}

#[cfg(test)]
mod stream_format_tests {
    use super::supported_audio_mime;

    #[test]
    fn only_selects_streams_the_decoder_opens() {
        assert!(supported_audio_mime("audio/mp4; codecs=\"mp4a.40.2\""));
        assert!(supported_audio_mime("audio/mp4"));
        assert!(supported_audio_mime("audio/webm; codecs=\"opus\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"ac-3\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"ec-3\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"mp4a.40.5\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"mp4a.40.29\""));
        assert!(!supported_audio_mime("audio/webm; codecs=\"vorbis\""));
        assert!(!supported_audio_mime("audio/webm"));
    }
}

// strips bracketed tags like official video and folds case for loose title matching
fn fold_match(raw: &str) -> String {
    let mut s = raw.to_lowercase();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(a), Some(b)) = (s.find(open), s.find(close)) {
            if b > a {
                s.replace_range(a..=b, " ");
            } else {
                break;
            }
        }
    }
    s.chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn split_artists(raw: &str) -> Vec<String> {
    let lower = raw
        .to_lowercase()
        .replace(" feat. ", ",")
        .replace(" feat ", ",")
        .replace(" ft. ", ",")
        .replace(" ft ", ",")
        .replace(" featuring ", ",")
        .replace(" & ", ",")
        .replace(" x ", ",")
        .replace('×', ",");
    lower
        .split(',')
        .map(fold_match)
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // a real song's link before and after playback starts fresh, the second asked anew and served over the new connections
    #[tokio::test]
    #[ignore]
    async fn live_stream_link_after_a_fresh_start() {
        let innertube = InnerTube::new();
        let id = "dQw4w9WgXcQ";
        innertube.stream(id, false).await.expect("a link before starting fresh");
        assert!(innertube.cached_stream(id).await.is_some());
        innertube.recover().await;
        assert!(innertube.cached_stream(id).await.is_none());
        let info = innertube.stream(id, false).await.expect("a link after starting fresh");
        let mut first_bytes = innertube.play_http().get(&info.url).header("Range", "bytes=0-1023");
        for (k, v) in &info.headers {
            first_bytes = first_bytes.header(k, v);
        }
        let answer = first_bytes.send().await.expect("the song's first bytes");
        assert_eq!(answer.status().as_u16(), 206);
    }
}
