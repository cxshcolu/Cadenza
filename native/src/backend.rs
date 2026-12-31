// the core crate on a tokio thread of its own, the ui asks for things and picks up the answers between frames without ever waiting on the network

use crate::audio::stream::StreamBuffer;
use cadenza_core::integrations::discord::{Activity, Discord, DiscordStatus};
use cadenza_core::integrations::scrobble::{self, Accounts, Listen};
use cadenza_core::integrations::scrobble_queue::{ScrobbleQueue, Site as ScrobbleSite};
use cadenza_core::library::{AppSettings, Library, LibrarySnapshot, PendingListen, PlayerSession};
use cadenza_core::modules::{self, Module};
use cadenza_core::profiles::{self, Check, Registry};
use cadenza_core::updater::{self, Prepared, Release};
use cadenza_core::link::{DeviceView, LinkHub, LinkStateView, PairingView, PlayerMirror};
use cadenza_core::local::LocalMusic;
use cadenza_core::lyrics::models::{Lyrics, LyricsProvider, LyricsQuery};
use cadenza_core::lyrics::service::LyricsService;
use cadenza_core::recommend::{self, Recommender, RowKind, Taste};
use cadenza_core::youtube::innertube::InnerTube;
use cadenza_core::youtube::models::{ArtistPage, FeedSection, HomePage, MoodSection, NextResult, SearchSuggestions, SongItem, StreamInfo, WatchEndpoint, YTItem};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// id for the local liked songs and offline downloads collections when opened from home or the library tab
#[allow(dead_code)]
pub const LOCAL_LIKED_ID: &str = "local:liked";
pub const LOCAL_DOWNLOADS_ID: &str = "local:downloads";

// picked covers are cropped to a 720px square like the phone's export size
const PICKED_COVER_SIZE: u32 = 720;
const PICKED_COVER_QUALITY: u8 = 92;

// fast-start first range (256 KB) gets the container header + first ~12s of audio into the decoder faster, then ramps to 1 MB chunks
const FIRST_DOWNLOAD_CHUNK: u64 = 256 << 10;
const DOWNLOAD_CHUNK: u64 = 1 << 20;
const DOWNLOAD_TRIES: usize = 3;
// how many times a song's link is swapped for a fresh one before giving up on it
const MAX_REFRESHES: usize = 3;
// a phone's song comes over in bigger pieces since the wi-fi has no youtube throttle, and a dropped piece is tried this many times while the phone is looked for again
const LINK_CHUNK: u64 = 4 << 20;
const LINK_TRIES: usize = 6;
const STREAM_TIMEOUT: Duration = Duration::from_secs(25);
const IMAGE_TIMEOUT: Duration = Duration::from_secs(15);

// pixels ready for the gpu, premultiplied rgba plus colour stats worked out off the main thread
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub grid: Vec<f32>,
    pub glare: Option<f32>,
    pub theme: Option<[f32; 3]>,
}

// where the playing audio stream comes from and its container metadata for the stream info sheet
#[derive(Clone, Debug, Default)]
pub struct StreamMeta {
    pub provider: String,
    pub codec: String,
    pub mime: Option<String>,
    pub sample_rate: Option<i64>,
    pub bitrate: Option<i64>,
    pub loudness_db: Option<f64>,
    pub file_size: Option<u64>,
    pub media_id: String,
    // the paired phone a song streams from, named in the stream info
    pub device: Option<String>,
}

// a song ready to play, with its bytes arriving in the background and what youtube says about it
pub struct Playable {
    pub buffer: Arc<StreamBuffer>,
    pub duration: Option<f64>,
    pub loudness_db: Option<f64>,
    pub meta: StreamMeta,
}

// an album or a playlist, the way their page shows it
#[derive(Clone)]
pub struct Collection {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub songs: Vec<SongItem>,
}

// which album or playlist to open, the id is youtube's browse id for albums and the playlist id for playlists
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionId {
    Album(String),
    Playlist(String),
}

// storage numbers shown in settings -> storage
#[derive(Clone, Copy, Debug, Default)]
pub struct StorageStats {
    pub library_bytes: u64,
    pub local_tracks: usize,
    pub local_bytes: u64,
    pub covers_bytes: u64,
}

pub enum Reply {
    // the queue, song and second left playing last time, sent once at startup
    Session(Option<PlayerSession>),
    Home(Result<HomePage, String>),
    // one kind of home's recommendation rows, sent as soon as it's ready rather than waiting on the slowest
    Recommended(RowKind, Vec<FeedSection>),
    // a picture picked for the playlist sheet's cover
    PickedPicture(PathBuf),
    // live shows and music videos off the pages of the artists played most
    ArtistVideos { live: Vec<SongItem>, music: Vec<SongItem> },
    Collection { id: CollectionId, result: Result<Collection, String> },
    Image { key: String, pixels: Option<Pixels> },
    // the lyrics found, and every source that answered, for the source picker
    Lyrics { song_id: String, lyrics: Option<Lyrics>, picked: Option<LyricsProvider> },
    // which sources have lyrics for a song and how well timed they are (3 word, 2 line, 1 plain)
    LyricsScan { song_id: String, found: Vec<(LyricsProvider, i32)> },
    Canvas { song_id: String, clip: Option<PathBuf> },
    CollectionCanvas { key: String, clip: Option<PathBuf> },
    Stream { song_id: String, result: Result<Playable, String> },
    LosslessUpgrade { song_id: String, stream: Playable },
    LosslessNeedsCheck,
    LosslessSessionSaved(Result<i64, String>),
    Next { song_id: String, result: Result<NextResult, String> },
    // more songs for autoplay, carrying on the radio that seed started
    More { seed: String, result: Result<NextResult, String> },
    Settings(AppSettings),
    Storage(StorageStats),
    Toast(String),
    // every speaker this computer has, for the device output page
    Outputs(Vec<crate::audio::OutputChoice>),
    Integration(IntegrationNews),
    Update(UpdateNews),
    Search { query: String, filter: Option<String>, result: Result<SearchOutcome, String> },
    SearchMore { query: String, filter: String, result: Result<(Vec<YTItem>, Option<String>), String> },
    SearchSuggestions { query: String, suggestions: SearchSuggestions },
    Moods(Result<Vec<MoodSection>, String>),
    Category { browse_id: String, result: Result<Vec<YTItem>, String> },
    Artist { id: String, result: Result<ArtistData, String> },
    ArtistEditorial { id: String, apple: Option<crate::canvas::ArtistEditorial> },
    Profiles(ProfileNews),
    Modules(Vec<Module>),
    McpStatus(cadenza_core::mcp::McpStatus),
    ArtistClip { id: String, clip: Option<PathBuf> },
    SongAbout { song_id: String, about: cadenza_core::song_about::SongAbout },
    VideoStream { song_id: String, stream: Option<cadenza_core::youtube::models::VideoStreamInfo>, intro_offset: f64 },
    LocalTracks { tracks: Vec<cadenza_core::local::LocalTrack>, scanning: bool },
    OnboardingArtists { query: String, artists: Vec<(String, String)> },
    ArtistAvatar { song_id: String, url: String },
    TasteSeeded,
    LocalRecommended(cadenza_core::recommend::td_sa_dr::RecommendationBatch),
    GoogleAuthorized(Result<cadenza_core::supabase::OAuthProfile, String>),
    GuestId(String),
    RegisteredId(String),
    AccountBindConflict { rejected_provider: String, primary_id: Option<String> },
    DownloadedIds(std::collections::HashSet<String>),
    ConnectState {
        devices: Vec<cadenza_core::supabase::OnlineDevice>,
        session: Option<cadenza_core::supabase::LiveSession>,
        clock_offset_ms: i64,
    },
    ConnectRealtime {
        payload: serde_json::Value,
        clock_offset_ms: i64,
    },
    JamRoom {
        code: String,
        session: Option<cadenza_core::supabase::LiveSession>,
        listener_count: Option<usize>,
    },
    JamSignal {
        code: String,
        kind: String,
        device_id: String,
    },
}

// what came back from the profile list, either the list after a change, a passcode check, or a problem
pub enum ProfileNews {
    Changed(Registry),
    Checked { id: String, result: Check },
    Failed(String),
}

// changes to the profile list, passcodes are hashed slowly on purpose so all of it runs off the ui thread
pub enum ProfileEdit {
    Create(String),
    Rename { id: String, name: String },
    Delete(String),
    Passcode { id: String, code: Option<String> },
    Check { id: String, code: String },
}

// what a search found, the top answer and sections for all, or one flat list with continuation for a filter
#[derive(Clone, Default)]
pub struct SearchOutcome {
    pub top: Option<YTItem>,
    pub sections: Vec<FeedSection>,
    pub items: Vec<YTItem>,
    pub corrected_query: Option<String>,
    pub did_you_mean: Option<String>,
    pub continuation: Option<String>,
}

// an artist's page from youtube, with apple music's banner, bio and moving picture when it has them
#[derive(Clone)]
pub struct ArtistData {
    pub page: ArtistPage,
    pub apple: Option<crate::canvas::ArtistEditorial>,
}

// what github said about updates, and how a download is going
pub enum UpdateNews {
    Checked {
        available: Option<Release>,
        current: Option<Release>,
        previous: Option<Release>,
        manual: bool,
    },
    CheckFailed { message: String, manual: bool },
    Progress(f32),
    Ready(Prepared),
    Failed(String),
}

// what came back from the scrobble sites and their sign-ins
pub enum IntegrationNews {
    LastfmSignedIn { user: String, session: String },
    LastfmFailed(String),
    ListenbrainzChecked(Result<String, String>),
    DiscordAuthorized(Result<cadenza_core::integrations::discord::DiscordUser, String>),
    ScrobbleFailed(String),
    SpotifyAuthorized(Result<(cadenza_core::integrations::spotify::SpotifyUser, cadenza_core::integrations::spotify::SpotifyTokens), String>),
    SpotifyRefreshed(cadenza_core::integrations::spotify::SpotifyTokens),
    SpotifyPlaylists(Result<Vec<cadenza_core::integrations::spotify::SpotifyPlaylist>, String>),
    SpotifyImportProgress { label: String, done: usize, total: usize },
    SpotifyImportDone { label: String, matched: usize, total: usize, songs: Vec<SongItem>, is_liked: bool, play_single: bool },
    SpotifyImportFailed(String),
}

// changes to the playlists made on this computer
pub enum PlaylistEdit {
    // songs into one of yours, one from a song's sheet or a whole album or playlist
    AddAll { songs: Vec<SongItem>, playlist_id: String, name: String },
    Remove { song_id: String, playlist_id: String },
    // a song dragged onto another's spot in one of yours
    Move { playlist_id: String, song_id: String, onto: String },
    // a new playlist of yours, with its cover and the songs it was made for already in it
    Create { id: String, name: String, description: Option<String>, cover: Option<CoverPick>, songs: Vec<SongItem> },
    // a new name and description, and a new cover when one was picked
    Edit { id: String, name: String, description: Option<String>, cover: Option<CoverPick> },
    Delete(String),
    TogglePin(String),
    // a device's playlist shown among your own playlists and in the sidebar, or taken back out
    ToggleInMine(String),
}

// a playlist cover chosen in its sheet, one of the drawn styles by its key, or a picture on disk still to be cropped
#[derive(Clone, Debug)]
pub enum CoverPick {
    Style(String),
    Picture(PathBuf),
}

// which lyrics to fetch, the usual (a remembered pick or the best source), a fresh automatic search, or one source in particular
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricsPick {
    Usual,
    Auto,
    Provider(LyricsProvider),
}

// library answers travel on their own channel so the shell can read them alongside network replies
#[allow(dead_code)]
pub enum LibraryReply {
    Snapshot(LibrarySnapshot),
    CoverError(String),
}

// mochy link and remote playback events coming back from the background hub
#[allow(dead_code)]
pub enum LinkReply {
    State(LinkStateView),
    Command(Value),
    Toast(String),
    PairResult(Result<DeviceView, String>),
    PairingResult(Result<PairingView, String>),
    SyncResult { id: String, result: Result<String, String> },
    RemoteError(String),
    // a device finished pairing with this computer, whichever side started it
    Paired { id: String, name: String },
}

enum Request {
    Home,
    Recommend { hide_explicit: bool },
    Image { key: String, url: String, width: u32, height: u32, blur: f32, fit: bool },
    Lyrics(SongItem, LyricsPick),
    LyricsScan(SongItem),
    SetLyricsOffset { song_id: String, offset_ms: i32 },
    Canvas { song: SongItem, high_quality: bool },
    CollectionCanvas { key: String, title: String, artist: String, is_album: bool, first_song: Option<SongItem>, high_quality: bool },
    Stream { song: SongItem, high_quality: bool, fresh: bool },
    UpgradeLossless { song: SongItem },
    LosslessToken { token: String },
    // songs keep failing, so playback's connections and youtube session start over
    Recover,
    Next(String),
    More { seed: String, continuation: Option<String> },
    Collection(CollectionId),
    Library,
    SetPlaylistCover { playlist_id: String, cover: Option<String> },
    PickPlaylistCover { playlist_id: String },
    PickPicture,
    Outputs,
    // a song living on a paired phone, copied into this computer's music folder
    SaveFromDevice(SongItem),
    // permanent offline download (both Desktop & Mobile)
    DownloadSong { song: SongItem, high_quality: bool },
    DownloadPlaylist { songs: Vec<SongItem>, name: String, high_quality: bool },
    RemovePlaylistDownloads { songs: Vec<SongItem>, name: String },
    DownloadedIds,
    ImportPlaylistLink { url: String },
    SaveAlbumToPlaylists { browse_id: String, title: String },
    ToggleLike(SongItem),
    Playlist(PlaylistEdit),
    RecordPlay { song: SongItem, at: i64 },
    SaveSession(PlayerSession),
    RecordListen { song: SongItem, started_ms: i64, listened_ms: i64 },
    CheckpointListen(PendingListen),
    GetSettings,
    UpdateSettings(AppSettings),
    StorageStats,
    ClearCache,
    ExportUserData,
    ImportUserData,
    PickMusicFolder,
    PickLocalFiles,
    ScanOsLocal,
    LocalTracks,
    RemoveLocalFolder(String),
    RemoveLocalFile(String),
    RescanLocal,
    LinkState,
    LinkOpenPairing,
    LinkClosePairing,
    LinkPair { peer_id: Option<String>, address: Option<String>, code: String },
    LinkUpdateDevice { id: String, patch: Value },
    LinkUnlink(String),
    LinkSync(String),
    LinkSyncProfile(String),
    LinkRemoteStart(String),
    LinkRemoteStop,
    LinkRemoteWatch(bool),
    LinkRemoteCommand { action: String, position: Option<f64>, value: Option<Value> },
    LinkRemoteQueue { action: String, index: i64 },
    LinkRemotePlay { songs: Vec<SongItem>, index: usize, position: f64, mode: String, title: Option<String> },
    LinkHandOver { id: String, songs: Vec<SongItem>, index: usize, position: f64 },
    LinkUpdatePlayer(PlayerMirror),
    JamConnect { code: String },
    JamDisconnect,
    JamDelete { code: String },
    JamSignal { code: String, payload: serde_json::Value },
    JamPush { code: String, session: cadenza_core::supabase::LiveSession, listener_count: usize },
    JamPull { code: String },
    NowPlaying(Accounts, Listen),
    Scrobble(Accounts, Listen),
    LastfmConnect { key: String, secret: String },
    DiscordAuthorize(String),
    DiscordAuthorizeCancel,
    SpotifyAuthorize(String),
    SpotifyAuthorizeCancel,
    SpotifyFetchPlaylists { client_id: String, access_token: String, refresh_token: Option<String>, expires_at: i64 },
    SpotifyImportUrl { url: String, client_id: String, access_token: Option<String>, refresh_token: Option<String>, expires_at: i64, play_single: bool },
    SpotifyImportFile,
    SpotifyImportPlaylist { playlist_id: String, name: String, client_id: String, access_token: String, refresh_token: Option<String>, expires_at: i64 },
    SpotifyImportLiked { client_id: String, access_token: String, refresh_token: Option<String>, expires_at: i64 },
    SpotifyImportCancel,
    GoogleAuthorize { url: String, anon_key: String },
    GoogleAuthorizeCancel,
    DeleteTelemetry { url: String, anon_key: String, userid: String },
    ResolveGuestId { url: String, anon_key: String, install_uuid: String },
    SignInProvider { url: String, anon_key: String, provider: &'static str, provider_user_id: String },
    BindProvider { url: String, anon_key: String, userid: String, provider: &'static str, provider_user_id: String },
    ResolveAccountId { url: String, anon_key: String, discord_id: Option<String>, google_id: Option<String>, newly_bound: Option<&'static str> },
    LocalRecommend,
    ListenbrainzCheck(String),
    CheckUpdate { previews: bool, manual: bool },
    Search { query: String, filter: Option<String>, hide_explicit: bool },
    SearchMore { query: String, filter: String, token: String, hide_explicit: bool },
    SearchSuggestions { query: String, hide_explicit: bool },
    Moods,
    Category { browse_id: String, params: Option<String> },
    Artist(String),
    ArtistEditorial { id: String, name: String },
    Profile(ProfileEdit),
    Modules,
    ModuleAdd(String),
    ModulePickFile,
    ModuleSave(Module),
    ModuleRemove(String),
    ArtistClip { id: String, url: String, high_quality: bool },
    SongAbout(SongItem),
    VideoStream { song: SongItem, max_height: u32 },
    OnboardingArtistSearch(String),
    ArtistAvatar { song_id: String, artist_name: String },
    SeedTaste { genres: Vec<String>, artists: Vec<String>, hide_explicit: bool },
    UnbindProvider { url: String, anon_key: String, userid: String, provider: String },
    SyncAccountLibrary { url: String, anon_key: String, prev_userid: Option<String>, userid: String },
    SwitchToGuestLibrary { prev_userid: String },
    DownloadUpdate(Release),
    ConnectPublish(serde_json::Value),
    ConnectBroadcast(serde_json::Value),
    McpRestart,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Backend {
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    discord: Discord,
    replies: mpsc::Receiver<Reply>,
    library_replies: mpsc::Receiver<LibraryReply>,
    link_replies: mpsc::Receiver<LinkReply>,
    mcp_commands: mpsc::Receiver<crate::mcp::McpCommand>,
}

impl Backend {
    // wake is called whenever an answer lands, so an idle window knows to draw it
    pub fn start(wake: Wake) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(6)
            .enable_all()
            .thread_name("mochy-core")
            .build()
            .map_err(|e| format!("Couldn't start the background worker ({e})."))?;
        let (requests, mut incoming) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let (outgoing, replies) = mpsc::channel();
        let (lib_outgoing, library_replies) = mpsc::channel();
        let (link_outgoing, link_replies) = mpsc::channel();
        let (mcp_tx, mcp_commands) = mpsc::channel();
        let req_loop = requests.clone();
        std::thread::Builder::new()
            .name("cadenza-backend".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let innertube = InnerTube::new();
// fetch Po Tokens from a local bgutil server if available, so YouTube playback isn't blocked by bot checks
let it = innertube.clone();
tokio::spawn(async move {
    let client = reqwest::Client::new();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let body = serde_json::json!({
            "bypass_cache": false,
            "challenge": "",
            "content_binding": "",
            "disable_tls_verification": false,
            "proxy": null,
            "innertube_context": null,
            "source_address": null,
        });
        if let Ok(resp) = client.post("http://127.0.0.1:4416/get_pot")
            .json(&body)
            .send()
            .await
        {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(token) = json.get("poToken").and_then(|v| v.as_str()) {
                    if !token.is_empty() {
                        it.set_po_token(token.to_string()).await;
                    }
                }
            }
        }
    }
});
                    let lyrics = LyricsService::new(innertube.clone());
                    let recommender = Recommender::new(innertube.clone());
                    let library = Library::new();
                    let event_store = Arc::new(
                        cadenza_core::recommend::td_sa_dr::LocalEventStore::open(&library.data_dir())
                            .or_else(|_| cadenza_core::recommend::td_sa_dr::LocalEventStore::open_in_memory())
                            .expect("SQLite event store"),
                    );
                    let local = LocalMusic::new(&library.data_dir());
                    let mods = Arc::new(tokio::sync::RwLock::new(modules::load(&library.data_dir())));
                    let scrobble_queue = Arc::new(ScrobbleQueue::open(&library.data_dir()));
                    let translate_cache = Arc::new(cadenza_core::lyrics::translate::TranslateCache::default());
                    // cache resolved music video ID + intro offset per song so toggling Audio <-> Video or changing quality always keeps the same MV
                    let mv_cache: Arc<tokio::sync::RwLock<std::collections::HashMap<String, (String, f64)>>> =
                        Arc::new(tokio::sync::RwLock::new(std::collections::HashMap::new()));
                    let artist_avatar_cache: Arc<tokio::sync::RwLock<std::collections::HashMap<String, String>>> =
                        Arc::new(tokio::sync::RwLock::new(std::collections::HashMap::new()));
                    let discord_oauth_cancel: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>> =
                        Arc::new(tokio::sync::Mutex::new(None));
                    let google_oauth_cancel: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>> =
                        Arc::new(tokio::sync::Mutex::new(None));
                    let spotify_oauth_cancel: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>> =
                        Arc::new(tokio::sync::Mutex::new(None));
                    let spotify_import_cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let link = LinkHub::new(library.clone(), local.clone());
                    // caps concurrent cover decodes so startup shelves never pile up dozens of decoded bitmaps in ram
                    let image_gate = Arc::new(tokio::sync::Semaphore::new(4));

                    // start mochy link in the background so pairing, mDNS, remote control and library sync stay live
                    let ev_link = link_outgoing.clone();
                    let ev_wake = wake.clone();
                    let ev_req = req_loop.clone();
                    let ev_lib = lib_outgoing.clone();
                    let lib_for_ev = library.clone();
                    link.start(env!("CARGO_PKG_VERSION"), move |event, payload| {
                        match event {
                            "link://changed" | "link://remote" | "link://controller" => {
                                let _ = ev_req.send(Request::LinkState);
                            }
                            "link://paired" => {
                                let _ = ev_req.send(Request::LinkState);
                                let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                                let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                                if !id.is_empty() && ev_link.send(LinkReply::Paired { id, name }).is_ok() {
                                    ev_wake();
                                }
                            }
                            "link://command" => {
                                if ev_link.send(LinkReply::Command(payload)).is_ok() {
                                    ev_wake();
                                }
                            }
                            "link://toast" => {
                                if let Some(msg) = payload.as_str().or_else(|| payload.get("message").and_then(|v| v.as_str())) {
                                    if ev_link.send(LinkReply::Toast(msg.to_string())).is_ok() {
                                        ev_wake();
                                    }
                                }
                            }
                            "library://changed" => {
                                let _ = ev_req.send(Request::Library);
                            }
                            "settings://changed" => {
                                let _ = ev_req.send(Request::GetSettings);
                            }
                            "link://unreachable" => {
                                // a phone answers this computer but can't call it: check the firewall and put it right
                                let (tell, wake) = (ev_link.clone(), ev_wake.clone());
                                std::thread::spawn(move || {
                                    let outcome = crate::firewall::ensure(true);
                                    if let Some(msg) = crate::firewall::message(outcome, true) {
                                        if tell.send(LinkReply::Toast(msg.into())).is_ok() {
                                            wake();
                                        }
                                    }
                                });
                            }
                            "link://log" => {
                                if let Some(line) = payload.as_str() {
                                    crate::diag::log(line);
                                }
                            }
                            "link://synced" => {
                                if let Some(id) = payload.get("id").and_then(|v| v.as_str()).map(str::to_string) {
                                    let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                                    let result = if ok {
                                        Ok(payload.get("message").and_then(|v| v.as_str()).unwrap_or_default().to_string())
                                    } else {
                                        Err(payload.get("error").and_then(|v| v.as_str()).unwrap_or("Sync failed").to_string())
                                    };
                                    let _ = ev_link.send(LinkReply::SyncResult { id, result });
                                    let _ = ev_req.send(Request::LinkState);
                                    ev_wake();
                                }
                            }
                            _ => {}
                        }
                        let _ = (&ev_lib, &lib_for_ev);
                    })
                    .await;
                    link.window_shown();
                    // a song the app was closed in the middle of last time counts now, and goes to the paired devices with the next sync
                    library.finish_pending_listen().await;

                    // phones reach this computer only once windows firewall lets this exe take calls, asked once per exe
                    {
                        let (tell, wake) = (link_outgoing.clone(), wake.clone());
                        std::thread::spawn(move || {
                            let outcome = crate::firewall::ensure(false);
                            if let Some(msg) = crate::firewall::message(outcome, false) {
                                if tell.send(LinkReply::Toast(msg.into())).is_ok() {
                                    wake();
                                }
                            }
                        });
                    }

                    // send initial settings and link state right away
                    let initial_settings = library.get_settings().await;
                    let mcp_host = Arc::new(tokio::sync::Mutex::new(crate::mcp::McpHost::new(
                        innertube.clone(),
                        library.clone(),
                        mcp_tx.clone(),
                        outgoing.clone(),
                        wake.clone(),
                    )));
                    mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&initial_settings)).await;
                    let _ = outgoing.send(Reply::Settings(initial_settings.clone()));
                    let _ = outgoing.send(Reply::Session(library.get_session().await));
                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                    wake();

                    // rescan local music folders and imported files in the background without blocking startup
                    {
                        let local_bg = local.clone();
                        let folders = initial_settings.shared_folders.clone();
                        let files = initial_settings.local_files.clone();
                        let out_bg = outgoing.clone();
                        let wk_bg = wake.clone();
                        let req_bg = req_loop.clone();
                        tokio::spawn(async move {
                            if !folders.is_empty() || !files.is_empty() {
                                local_bg.rescan(folders, files).await;
                                let _ = out_bg.send(Reply::LocalTracks { tracks: local_bg.all().await, scanning: false });
                                wk_bg();
                                let _ = req_bg.send(Request::LinkState);
                            }
                        });
                    }

                    // Realtime bidirectional cloud playlist & liked-songs sync (every 12s for signed-in CD-* accounts)
                    {
                        let lib_rt = library.clone();
                        let http_rt = innertube.http.clone();
                        let lib_out_rt = lib_outgoing.clone();
                        let out_rt = outgoing.clone();
                        let wk_rt = wake.clone();
                        tokio::spawn(async move {
                            let mut ticker = tokio::time::interval(Duration::from_secs(12));
                            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                            loop {
                                ticker.tick().await;
                                let s = lib_rt.get_settings().await;
                                let uid = crate::shell::settings_prefs::registered_id(&s);
                                if uid.is_empty() {
                                    continue;
                                }
                                let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) else {
                                    continue;
                                };
                                let (pl_res, lk_res, hist_res, followed_res, badges_res) = tokio::join!(
                                    cadenza_core::supabase::fetch_cloud_playlists(&http_rt, &cfg, &uid),
                                    cadenza_core::supabase::fetch_cloud_liked(&http_rt, &cfg, &uid),
                                    cadenza_core::supabase::fetch_cloud_history(&http_rt, &cfg, &uid),
                                    cadenza_core::supabase::fetch_followed_artists(&http_rt, &cfg, &uid),
                                    cadenza_core::supabase::fetch_unlocked_badges(&http_rt, &cfg, &uid),
                                );
                                // Sync followed artists cleanly with Supabase
                                if let Ok(remote_opt) = followed_res {
                                    let local_followed = crate::shell::settings_prefs::followed_artists(&s);
                                    if let Some(remote_followed) = remote_opt {
                                        if remote_followed != local_followed {
                                            let mut next_s = lib_rt.get_settings().await;
                                            crate::shell::settings_prefs::set_followed_artists(&mut next_s, remote_followed);
                                            let saved_s = lib_rt.update_settings(next_s).await;
                                            let _ = out_rt.send(Reply::Settings(saved_s));
                                            wk_rt();
                                        }
                                    } else if !local_followed.is_empty() {
                                        let _ = cadenza_core::supabase::upsert_followed_artists(&http_rt, &cfg, &uid, &local_followed).await;
                                    }
                                }
                                // Sync permanently unlocked badges (monotonic union across Mobile & Desktop)
                                if let Ok(remote_badges) = badges_res {
                                    let cur_s = lib_rt.get_settings().await;
                                    let cur_snap = lib_rt.snapshot().await;
                                    let local_synced = crate::shell::settings_prefs::unlocked_badges(&cur_s);
                                    let has_dc = cur_s
                                        .prefs
                                        .pointer("/integrations/discord/account")
                                        .is_some_and(|v| !v.is_null())
                                        || !cur_s
                                            .prefs
                                            .pointer("/integrations/discord/accessToken")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .is_empty();
                                    let uses_lossless = cur_s.audio_quality == "lossless";
                                    let f_cnt = crate::shell::settings_prefs::followed_artists(&cur_s).len();
                                    let eval = crate::shell::stats::evaluate_badges(
                                        &cur_snap,
                                        true,
                                        has_dc,
                                        uses_lossless,
                                        f_cnt,
                                        0,
                                        &local_synced,
                                    );
                                    let mut union: std::collections::BTreeSet<String> = remote_badges.iter().cloned().collect();
                                    for b in &local_synced {
                                        union.insert(b.clone());
                                    }
                                    for b in eval {
                                        if b.unlocked {
                                            union.insert(b.id.to_string());
                                        }
                                    }
                                    let merged_vec: Vec<String> = union.into_iter().collect();
                                    if merged_vec != local_synced {
                                        let mut next_s = lib_rt.get_settings().await;
                                        crate::shell::settings_prefs::set_unlocked_badges(&mut next_s, merged_vec.clone());
                                        let saved_s = lib_rt.update_settings(next_s).await;
                                        let _ = out_rt.send(Reply::Settings(saved_s));
                                        wk_rt();
                                    }
                                    let remote_set: std::collections::BTreeSet<String> = remote_badges.into_iter().collect();
                                    if merged_vec.iter().any(|id| !remote_set.contains(id)) {
                                        let _ = cadenza_core::supabase::upsert_unlocked_badges(&http_rt, &cfg, &uid, &merged_vec).await;
                                    }
                                }
                                let mut snap_opt = None;
                                if let (Ok(cloud_pl), Ok(cloud_lk)) = (pl_res, lk_res) {
                                    snap_opt = Some(lib_rt.merge_cloud_account(cloud_pl, cloud_lk).await);
                                }
                                if let Ok(cloud_hist) = hist_res {
                                    // Backfill any local plays missing from cloud (within ±15s dedup window)
                                    let local_hist = lib_rt.local_history_for_cloud(&uid, 1500).await;
                                    let mut cloud_by_song: std::collections::HashMap<String, Vec<i64>> = std::collections::HashMap::new();
                                    for ev in &cloud_hist {
                                        cloud_by_song.entry(ev.song_id.clone()).or_default().push(ev.played_at);
                                    }
                                    let missing: Vec<_> = local_hist
                                        .into_iter()
                                        .filter(|ev| {
                                            cloud_by_song
                                                .get(&ev.song_id)
                                                .is_none_or(|ts| !ts.iter().any(|&t| (t - ev.played_at).abs() <= 15_000))
                                        })
                                        .collect();
                                    if !missing.is_empty() {
                                        let _ = cadenza_core::supabase::push_cloud_plays_batch(&http_rt, &cfg, &missing).await;
                                    }
                                    snap_opt = Some(lib_rt.merge_cloud_history(cloud_hist).await);
                                }
                                if let Some(snap) = snap_opt {
                                    if lib_out_rt.send(LibraryReply::Snapshot(snap)).is_ok() {
                                        wk_rt();
                                    }
                                }
                            }
                        });
                    }

                    // Cadenza Connect: server-clock calibration + Supabase Realtime WebSocket + 4.5s REST fallback
                    let (connect_ws_tx, mut connect_ws_rx) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
                    let connect_clock_offset = Arc::new(std::sync::atomic::AtomicI64::new(0));
                    {
                        let lib_ws = library.clone();
                        let out_ws = outgoing.clone();
                        let wk_ws = wake.clone();
                        let clk_ws = connect_clock_offset.clone();
                        tokio::spawn(async move {
                            loop {
                                let s = lib_ws.get_settings().await;
                                let uid = crate::shell::settings_prefs::registered_id(&s);
                                let cfg_opt = crate::shell::settings_prefs::supabase_config(&s);
                                if uid.is_empty() || cfg_opt.is_none() {
                                    // Drain any queued broadcasts while signed out
                                    while connect_ws_rx.try_recv().is_ok() {}
                                    tokio::time::sleep(Duration::from_secs(4)).await;
                                    continue;
                                }
                                let cfg = cfg_opt.unwrap();
                                let out_cb = out_ws.clone();
                                let wk_cb = wk_ws.clone();
                                let clk_cb = clk_ws.clone();
                                let _ = cadenza_core::supabase::run_realtime_connect(
                                    &cfg,
                                    &uid,
                                    &mut connect_ws_rx,
                                    move |payload| {
                                        let offset = clk_cb.load(std::sync::atomic::Ordering::Relaxed);
                                        if out_cb.send(Reply::ConnectRealtime { payload, clock_offset_ms: offset }).is_ok() {
                                            wk_cb();
                                        }
                                    },
                                )
                                .await;
                                tokio::time::sleep(Duration::from_secs(4)).await;
                            }
                        });
                    }
                    {
                        let lib_c = library.clone();
                        let http_c = innertube.http.clone();
                        let out_c = outgoing.clone();
                        let wk_c = wake.clone();
                        let clk_c = connect_clock_offset.clone();
                        tokio::spawn(async move {
                            let mut ticker = tokio::time::interval(Duration::from_millis(4500));
                            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                            let mut tick_count: u64 = 0;
                            loop {
                                ticker.tick().await;
                                tick_count = tick_count.wrapping_add(1);
                                let s = lib_c.get_settings().await;
                                let uid = crate::shell::settings_prefs::registered_id(&s);
                                let guest_uid = crate::shell::settings_prefs::guest_id(&s);
                                let presence_uid = if !uid.is_empty() {
                                    uid.clone()
                                } else if !guest_uid.is_empty() {
                                    guest_uid
                                } else {
                                    format!("anon_{}", crate::shell::settings_prefs::pref_str(&s, &["telemetry", "installId"], "desktop"))
                                };
                                let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) else {
                                    continue;
                                };
                                // Calibrate PC clock against Supabase server clock on first tick and every ~90s
                                if tick_count == 1 || tick_count % 20 == 0 {
                                    let t0 = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                                    if let Ok(server_ms) = cadenza_core::supabase::fetch_server_time_ms(&http_c, &cfg).await {
                                        let t1 = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(t0);
                                        let local_mid = (t0 + t1) / 2;
                                        clk_c.store(server_ms - local_mid, std::sync::atomic::Ordering::Relaxed);
                                    }
                                }
                                let dev_id = format!("pc_{}", crate::shell::settings_prefs::pref_str(&s, &["telemetry", "installId"], "desktop"));
                                let dev_name = std::env::var("COMPUTERNAME")
                                    .or_else(|_| std::env::var("HOSTNAME"))
                                    .ok()
                                    .filter(|n| !n.trim().is_empty())
                                    .unwrap_or_else(|| "Windows PC".to_string());
                                let local_now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                                let offset = clk_c.load(std::sync::atomic::Ordering::Relaxed);
                                let srv_now = local_now + offset;
                                // Send presence heartbeat for both signed-in (CD-*) and guest (GCD-*) users so live active counts stay accurate
                                if tick_count % 2 == 1 {
                                    let _ = cadenza_core::supabase::heartbeat_device(&http_c, &cfg, &presence_uid, &dev_id, &dev_name, srv_now).await;
                                }
                                if uid.is_empty() {
                                    continue;
                                }
                                let (devs, sess) = tokio::join!(
                                    cadenza_core::supabase::fetch_online_devices(&http_c, &cfg, &uid, srv_now),
                                    cadenza_core::supabase::fetch_live_session(&http_c, &cfg, &uid),
                                );
                                if let (Ok(devices), Ok(session)) = (devs, sess) {
                                    if out_c.send(Reply::ConnectState { devices, session, clock_offset_ms: offset }).is_ok() {
                                        wk_c();
                                    }
                                }
                            }
                        });
                    }

                    let lossless_cache: LosslessCache = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
                    let jam_ws: Arc<
                        tokio::sync::Mutex<
                            Option<(
                                String,
                                tokio::sync::mpsc::UnboundedSender<serde_json::Value>,
                                tokio::task::JoinHandle<()>,
                            )>,
                        >,
                    > = Arc::new(tokio::sync::Mutex::new(None));
                    while let Some(request) = incoming.recv().await {
                        let connect_ws_tx = connect_ws_tx.clone();
                        let jam_ws = jam_ws.clone();
                        let mods = mods.clone();
                        let scrobble_queue = scrobble_queue.clone();
                        let translate_cache = translate_cache.clone();
                        let mv_cache = mv_cache.clone();
                        let artist_avatar_cache = artist_avatar_cache.clone();
                        let lossless_cache = lossless_cache.clone();
                        let discord_oauth_cancel = discord_oauth_cancel.clone();
                        let google_oauth_cancel = google_oauth_cancel.clone();
                        let spotify_oauth_cancel = spotify_oauth_cancel.clone();
                        let spotify_import_cancel = spotify_import_cancel.clone();
                        let event_store = event_store.clone();
                        let recommender = recommender.clone();
                        let image_gate = image_gate.clone();
                        let mcp_host = mcp_host.clone();
                        let (innertube, lyrics, library, local, link, outgoing, lib_outgoing, link_outgoing, wake) = (
                            innertube.clone(),
                            lyrics.clone(),
                            library.clone(),
                            local.clone(),
                            link.clone(),
                            outgoing.clone(),
                            lib_outgoing.clone(),
                            link_outgoing.clone(),
                            wake.clone(),
                        );
                        tokio::spawn(async move {
                            let reply = match request {
                                Request::Home => {
                                    let settings = library.get_settings().await;
                                    let hide_explicit = crate::shell::settings_prefs::pref_bool(&settings, &["playback", "hideExplicit"], false);
                                    let snap = library.snapshot().await;
                                    let allow_holiday = snap.recent_songs.iter().chain(snap.liked_songs.iter()).any(|s| cadenza_core::youtube::quality::is_seasonal_text(&s.title));
                                    let allow_regional = snap.recent_songs.iter().chain(snap.liked_songs.iter()).any(|s| {
                                        cadenza_core::youtube::quality::has_regional_non_latin_script(&s.title)
                                            || cadenza_core::youtube::quality::has_regional_non_latin_script(&s.artist_names())
                                    });

                                    let cache_dir = std::env::temp_dir().join("cadenza_cache");
                                    let cached_mainstream = cadenza_core::youtube::quality::load_cached_mainstream_songs(&cache_dir);
                                    let (raw_home, apple_charts) = if cached_mainstream.is_some() {
                                        (innertube.home(None).await, Vec::new())
                                    } else {
                                        tokio::join!(
                                            innertube.home(None),
                                            cadenza_core::youtube::quality::fetch_apple_music_top_songs(&innertube.http),
                                        )
                                    };

                                    // Use 6-hour disk cache if fresh, otherwise resolve up to 10 Apple Music Top Songs
                                    let mut mainstream_songs: Vec<YTItem> = cached_mainstream.unwrap_or_default();
                                    if mainstream_songs.is_empty() && !apple_charts.is_empty() {
                                        let mut set = tokio::task::JoinSet::new();
                                        for (rank, entry) in apple_charts.into_iter().take(10).enumerate() {
                                            let yt = innertube.clone();
                                            set.spawn(async move {
                                                let q = format!("{} {}", entry.artist, entry.title);
                                                let res = yt.search(&q, "songs").await.ok()?;
                                                let picked = res.items.into_iter().find_map(|it| match it {
                                                    YTItem::Song(s)
                                                        if cadenza_core::youtube::quality::is_legit_studio_song(
                                                            &s,
                                                            false,
                                                            true,
                                                            allow_holiday,
                                                            hide_explicit,
                                                        ) =>
                                                    {
                                                        Some(YTItem::Song(s))
                                                    }
                                                    _ => None,
                                                })?;
                                                Some((rank, picked))
                                            });
                                        }
                                        let mut ranked: Vec<(usize, YTItem)> = Vec::new();
                                        while let Some(res) = set.join_next().await {
                                            if let Ok(Some(hit)) = res {
                                                ranked.push(hit);
                                            }
                                        }
                                        ranked.sort_by_key(|(rank, _)| *rank);
                                        mainstream_songs = ranked.into_iter().map(|(_, it)| it).collect();
                                        cadenza_core::youtube::quality::save_cached_mainstream_songs(&cache_dir, &mainstream_songs);
                                    }

                                    let out = match raw_home {
                                        Ok(mut page) => {
                                            let mut cleaned_sections = Vec::new();
                                            if mainstream_songs.len() >= 4 {
                                                cleaned_sections.push(cadenza_core::youtube::models::FeedSection {
                                                    title: "Trending Mainstream Now".to_string(),
                                                    label: Some("CHARTS".to_string()),
                                                    thumbnail: None,
                                                    more_browse_id: None,
                                                    more_params: None,
                                                    items: mainstream_songs,
                                                });
                                            }
                                            for mut sec in page.sections {
                                                if !allow_holiday && cadenza_core::youtube::quality::is_seasonal_text(&sec.title) {
                                                    continue;
                                                }
                                                if !allow_regional && cadenza_core::youtube::quality::has_regional_non_latin_script(&sec.title) {
                                                    continue;
                                                }
                                                sec.items = cadenza_core::youtube::quality::filter_home_items(
                                                    sec.items,
                                                    allow_regional,
                                                    allow_holiday,
                                                    hide_explicit,
                                                    2,
                                                );
                                                if !sec.items.is_empty() {
                                                    cleaned_sections.push(sec);
                                                }
                                            }
                                            page.sections = cleaned_sections;
                                            Ok(page)
                                        }
                                        Err(e) if !mainstream_songs.is_empty() => Ok(cadenza_core::youtube::models::HomePage {
                                            sections: vec![cadenza_core::youtube::models::FeedSection {
                                                title: "Trending Mainstream Now".to_string(),
                                                label: Some("CHARTS".to_string()),
                                                thumbnail: None,
                                                more_browse_id: None,
                                                more_params: None,
                                                items: mainstream_songs,
                                            }],
                                            chips: Vec::new(),
                                            continuation: None,
                                        }),
                                        Err(e) => Err(e),
                                    };
                                    Some(Reply::Home(out))
                                }
                                Request::Recommend { hide_explicit } => {
                                    let settings = library.get_settings().await;
                                    let cfg = crate::shell::settings_prefs::td_sa_dr_config(&settings);
                                    if let Ok(batch) = event_store.recommend(&cfg, 12) {
                                        if outgoing.send(Reply::LocalRecommended(batch)).is_ok() {
                                            wake();
                                        }
                                    }
                                    recommend(&recommender, &library, &cfg, hide_explicit, &outgoing, &wake).await;
                                    let genres = crate::shell::settings_prefs::taste_genres(&settings);
                                    let followed = crate::shell::settings_prefs::followed_artists(&settings);
                                    let taste_artists = crate::shell::settings_prefs::taste_artists(&settings);
                                    let mut artists: Vec<String> = Vec::new();
                                    for a in followed.into_iter().chain(taste_artists.into_iter()) {
                                        let trimmed = a.trim();
                                        if !trimmed.is_empty() && !artists.iter().any(|e| e.eq_ignore_ascii_case(trimmed)) {
                                            artists.push(trimmed.to_string());
                                        }
                                    }
                                    if !genres.is_empty() || !artists.is_empty() {
                                        seed_taste_rows(&innertube, &genres, &artists, hide_explicit, &outgoing, &wake).await;
                                    }
                                    None
                                }
                                Request::LocalRecommend => {
                                    let settings = library.get_settings().await;
                                    let cfg = crate::shell::settings_prefs::td_sa_dr_config(&settings);
                                    event_store.recommend(&cfg, 12).ok().map(Reply::LocalRecommended)
                                }
                                Request::OnboardingArtistSearch(query) => {
                                    let mut artists: Vec<(String, String)> = Vec::new();
                                    if query == "__genres__" {
                                        let genre_seeds: &[(&str, &str)] = &[
                                            ("Pop", "Sabrina Carpenter"),
                                            ("Hip-Hop", "Kendrick Lamar"),
                                            ("R&B", "SZA"),
                                            ("Rock", "Coldplay"),
                                            ("Indie", "Clairo"),
                                            ("Electronic", "Daft Punk"),
                                            ("Lo-Fi", "Nujabes"),
                                            ("Jazz", "Laufey"),
                                            ("K-Pop", "NewJeans"),
                                            ("J-Pop", "YOASOBI"),
                                            ("OPM", "Ben&Ben"),
                                            ("Classical", "Ludovico Einaudi"),
                                            ("Acoustic", "Ed Sheeran"),
                                            ("Metal", "Metallica"),
                                            ("Chill", "Frank Ocean"),
                                        ];
                                        let mut set = tokio::task::JoinSet::new();
                                        for (idx, &(genre, seed)) in genre_seeds.iter().enumerate() {
                                            let it = innertube.clone();
                                            set.spawn(async move {
                                                let thumb = it
                                                    .search(seed, "artists")
                                                    .await
                                                    .ok()
                                                    .and_then(|r| {
                                                        r.items.into_iter().find_map(|item| match item {
                                                            YTItem::Artist(a) => a.thumbnail.filter(|t| !t.is_empty()),
                                                            _ => None,
                                                        })
                                                    })
                                                    .unwrap_or_default();
                                                (idx, genre.to_string(), thumb)
                                            });
                                        }
                                        let mut ordered: Vec<(usize, String, String)> = Vec::new();
                                        while let Some(Ok(item)) = set.join_next().await {
                                            ordered.push(item);
                                        }
                                        ordered.sort_by_key(|(idx, _, _)| *idx);
                                        artists = ordered.into_iter().map(|(_, g, t)| (g, t)).collect();
                                    } else if query == "__starters__" {
                                        let starter_names = [
                                            "The Weeknd", "Taylor Swift", "Drake", "SZA", "Billie Eilish", "Kendrick Lamar",
                                            "Bruno Mars", "Sabrina Carpenter", "Lil Tecca", "Frank Ocean", "NewJeans", "Coldplay",
                                        ];
                                        let mut set = tokio::task::JoinSet::new();
                                        for (idx, &name) in starter_names.iter().enumerate() {
                                            let it = innertube.clone();
                                            set.spawn(async move {
                                                let thumb = it
                                                    .search(name, "artists")
                                                    .await
                                                    .ok()
                                                    .and_then(|r| {
                                                        r.items.into_iter().find_map(|item| match item {
                                                            YTItem::Artist(a) => a.thumbnail.filter(|t| !t.is_empty()),
                                                            _ => None,
                                                        })
                                                    })
                                                    .unwrap_or_default();
                                                (idx, name.to_string(), thumb)
                                            });
                                        }
                                        let mut ordered: Vec<(usize, String, String)> = Vec::new();
                                        while let Some(Ok(item)) = set.join_next().await {
                                            ordered.push(item);
                                        }
                                        ordered.sort_by_key(|(idx, _, _)| *idx);
                                        artists = ordered.into_iter().map(|(_, n, t)| (n, t)).collect();
                                    } else if let Ok(found) = innertube.search(&query, "artists").await {
                                        for item in found.items.into_iter().take(12) {
                                            if let YTItem::Artist(a) = item {
                                                let n = a.title.trim().to_string();
                                                if !n.is_empty() && !artists.iter().any(|(e, _)| e.eq_ignore_ascii_case(&n)) {
                                                    artists.push((n, a.thumbnail.unwrap_or_default()));
                                                }
                                            }
                                        }
                                    }
                                    Some(Reply::OnboardingArtists { query, artists })
                                }
                                Request::ArtistAvatar { song_id, artist_name } => {
                                    let key = artist_name.trim().to_lowercase();
                                    let cached = artist_avatar_cache.read().await.get(&key).cloned();
                                    let url = if let Some(u) = cached {
                                        u
                                    } else {
                                        let found = innertube
                                            .search(&artist_name, "artists")
                                            .await
                                            .ok()
                                            .and_then(|r| {
                                                r.items.into_iter().find_map(|item| match item {
                                                    YTItem::Artist(a) => a.thumbnail.filter(|t| !t.is_empty()),
                                                    _ => None,
                                                })
                                            })
                                            .unwrap_or_default();
                                        if !found.is_empty() {
                                            artist_avatar_cache.write().await.insert(key, found.clone());
                                        }
                                        found
                                    };
                                    if url.is_empty() {
                                        None
                                    } else {
                                        Some(Reply::ArtistAvatar { song_id, url })
                                    }
                                }
                                Request::SeedTaste { genres, artists, hide_explicit } => {
                                    seed_taste_rows(&innertube, &genres, &artists, hide_explicit, &outgoing, &wake).await;
                                    Some(Reply::TasteSeeded)
                                }
                                Request::Image { key, url, width, height, blur, fit } => {
                                    let _permit = image_gate.acquire_owned().await.ok();
                                    let pixels = match own_art(&link, &local, &url).await {
                                        Some(Some(bytes)) => tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, false, fit)).await.ok().flatten(),
                                        Some(None) => None,
                                        None => fetch_image(&innertube, url, width, height, blur, fit).await,
                                    };
                                    Some(Reply::Image { key, pixels })
                                }
                                Request::Lyrics(song, pick) => {
                                    let song_id = song.id.clone();
                                    let query = LyricsQuery::from_song(&song, None, None);
                                    let mut from_disk_cache = false;
                                    let (mut best, picked) = match pick {
                                        LyricsPick::Provider(p) => {
                                            let found = lyrics.all_candidates(query, &[p]).await.into_iter().next().map(|c| c.lyrics);
                                            if let Some(l) = found.clone() {
                                                lyrics.choose(l.clone(), &song_id).await;
                                                let sid = song_id.clone();
                                                tokio::task::spawn_blocking(move || crate::lyrics_cache::put(&sid, &l));
                                            }
                                            (found, Some(p))
                                        }
                                        LyricsPick::Auto | LyricsPick::Usual => {
                                            if matches!(pick, LyricsPick::Auto) {
                                                lyrics.forget(&song_id).await;
                                                let sid = song_id.clone();
                                                let _ = tokio::task::spawn_blocking(move || crate::lyrics_cache::invalidate(&sid)).await;
                                            }
                                            // a sidecar .lrc beside a local audio file wins, followed by embedded USLT/LYRICS tags
                                            let mut from_local = None;
                                            if song.source.as_deref() == Some("local") {
                                                if let Some(lrc) = local.sidecar_lyrics(&song_id).await {
                                                    if let Some(mut parsed) = cadenza_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module) {
                                                        parsed.provider_name = "Local .lrc".into();
                                                        from_local = Some(parsed);
                                                    }
                                                }
                                                if from_local.is_none() {
                                                    if let Some(track) = local.get(&song_id).await {
                                                        let path = std::path::PathBuf::from(track.path);
                                                        from_local = tokio::task::spawn_blocking(move || {
                                                            cadenza_core::lyrics::embedded::read_embedded(&path)
                                                        })
                                                        .await
                                                        .ok()
                                                        .flatten();
                                                    }
                                                }
                                            }
                                            // persistent on-device lyrics cache avoids re-fetching across replays and restarts
                                            let mut from_module = from_local;
                                            if from_module.is_none() && matches!(pick, LyricsPick::Usual) {
                                                let sid = song_id.clone();
                                                if let Some(cached) = tokio::task::spawn_blocking(move || crate::lyrics_cache::get(&sid)).await.ok().flatten() {
                                                    from_disk_cache = true;
                                                    from_module = Some(cached);
                                                }
                                            }
                                            // lyrics modules come before the built-in sources while they're on
                                            if from_module.is_none() {
                                                for module in mods.read().await.iter().filter(|m| m.enabled && m.has_lyrics()) {
                                                    if let Some(found) = modules::lyrics(&innertube.http, module, &track_of(&song)).await {
                                                        from_module = Some(found);
                                                        break;
                                                    }
                                                }
                                            }
                                            let found = match from_module {
                                                Some(found) => Some(found),
                                                None => {
                                                    let settings = library.get_settings().await;
                                                    let providers = settings.ordered_enabled_providers();
                                                    let order_first = settings.prefs.pointer("/nowPlaying/lyricsOrderOverride").and_then(Value::as_bool).unwrap_or(false);
                                                    lyrics.lyrics(query, &providers, order_first).await.best
                                                }
                                            };
                                            if !from_disk_cache && song.source.as_deref() != Some("local") {
                                                if let Some(ref l) = found {
                                                    let sid = song_id.clone();
                                                    let l_clone = l.clone();
                                                    tokio::task::spawn_blocking(move || crate::lyrics_cache::put(&sid, &l_clone));
                                                }
                                            }
                                            (found, None)
                                        }
                                    };
                                    if let Some(ref mut found) = best {
                                        let hangul = crate::shell::romanize::HANGUL.load(std::sync::atomic::Ordering::Relaxed);
                                        crate::shell::romanize::populate_romanisation(found, hangul, crate::i18n::korean()).await;
                                        let settings = library.get_settings().await;
                                        if settings.prefs.pointer("/lyrics/translate/enabled").and_then(Value::as_bool).unwrap_or(false) {
                                            let cfg = crate::shell::settings_prefs::translate_config(&settings);
                                            let target = if cfg.target_lang.trim().is_empty() { "en".to_string() } else { cfg.target_lang.trim().to_string() };
                                            let texts: Vec<String> = found.lines.iter().filter(|l| !l.text.trim().is_empty()).map(|l| l.text.clone()).collect();
                                            if !texts.is_empty() {
                                                let translated = if let Some(cached) = translate_cache.get(&song_id, &target, &cfg.provider) {
                                                    Some(cached)
                                                } else {
                                                    let sid = song_id.clone();
                                                    let tgt = target.clone();
                                                    let prov = cfg.provider.clone();
                                                    let disk_tr = tokio::task::spawn_blocking(move || crate::lyrics_cache::get_translation(&sid, &tgt, &prov))
                                                        .await
                                                        .ok()
                                                        .flatten();
                                                    if let Some(cached) = disk_tr {
                                                        translate_cache.insert(song_id.clone(), target.clone(), cfg.provider.clone(), cached.clone());
                                                        Some(cached)
                                                    } else {
                                                        match cadenza_core::lyrics::translate::translate_lines(&innertube.http, &cfg, &texts).await {
                                                            Ok(out) => {
                                                                translate_cache.insert(song_id.clone(), target.clone(), cfg.provider.clone(), out.clone());
                                                                let sid = song_id.clone();
                                                                let tgt = target.clone();
                                                                let prov = cfg.provider.clone();
                                                                let out_clone = out.clone();
                                                                tokio::task::spawn_blocking(move || crate::lyrics_cache::put_translation(&sid, &tgt, &prov, &out_clone));
                                                                Some(out)
                                                            }
                                                            Err(_) => None,
                                                        }
                                                    }
                                                };
                                                if let Some(tr_lines) = translated {
                                                    let mut idx = 0usize;
                                                    for line in &mut found.lines {
                                                        if !line.text.trim().is_empty() {
                                                            if let Some(tr) = tr_lines.get(idx).filter(|s| !s.trim().is_empty()) {
                                                                line.sub_line = Some(tr.clone());
                                                            }
                                                            idx += 1;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    Some(Reply::Lyrics { song_id, lyrics: best, picked })
                                }
                                Request::LyricsScan(song) => {
                                    let song_id = song.id.clone();
                                    let providers = library.get_settings().await.ordered_enabled_providers();
                                    let all = lyrics.all_candidates(LyricsQuery::from_song(&song, None, None), &providers).await;
                                    Some(Reply::LyricsScan { song_id, found: all.iter().map(|c| (c.provider, c.lyrics.sync_raw)).collect() })
                                }
                                Request::SetLyricsOffset { song_id, offset_ms } => {
                                    library.set_lyrics_offset(&song_id, offset_ms).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::Canvas { song, high_quality } => {
                                    let clip = crate::canvas::song_clip(&innertube.http, &song, high_quality).await;
                                    Some(Reply::Canvas { song_id: song.id, clip })
                                }
                                Request::CollectionCanvas { key, title, artist, is_album, first_song, high_quality } => {
                                    let clip = crate::canvas::collection_clip(&innertube.http, &key, &title, &artist, is_album, first_song.as_ref(), high_quality).await;
                                    Some(Reply::CollectionCanvas { key, clip })
                                }
                                Request::Stream { song, high_quality, fresh } => {
                                    let song_id = song.id.clone();
                                    if fresh {
                                        innertube.invalidate_stream(&song_id).await;
                                        crate::audio::disk_cache::invalidate(&song_id);
                                    }
                                    // a module that plays songs gets the first go, and youtube plays what none of them have
                                    let sources: Vec<Module> = mods.read().await.iter().filter(|m| m.enabled && m.plays_songs()).cloned().collect();
                                    let mut result = linked_or_local(&link, &local, &song).await;
                                    let settings = if result.is_none() && song.source.is_none() {
                                        Some(library.get_settings().await)
                                    } else {
                                        None
                                    };
                                    let want_lossless = settings.as_ref().is_some_and(|s| s.audio_quality == "lossless");
                                    if result.is_none() && song.source.is_none() && !fresh {
                                        if let Some(dl) = crate::audio::disk_cache::get_download(&song_id) {
                                            result = Some(Ok(dl));
                                        } else if let Some(cached) = crate::audio::disk_cache::get(&song_id) {
                                            let cached_is_flac = cached.meta.codec.to_uppercase().contains("FLAC");
                                            if cached_is_flac || !want_lossless {
                                                result = Some(Ok(cached));
                                            } else if let Some(flac) = take_warm_lossless(&lossless_cache, &song_id) {
                                                let dur = flac.duration_secs.or_else(|| song.duration.map(|d| d as f64));
                                                result = Some(Ok(start_lossless_stream(&innertube, &song_id, flac, dur)));
                                            } else {
                                                result = Some(Ok(cached));
                                            }
                                        }
                                    }
                                    if result.is_none() && song.source.is_none() && want_lossless {
                                        if let Some(flac) = take_warm_lossless(&lossless_cache, &song_id) {
                                            let dur = flac.duration_secs.or_else(|| song.duration.map(|d| d as f64));
                                            result = Some(Ok(start_lossless_stream(&innertube, &song_id, flac, dur)));
                                        } else if let Some(ref s) = settings {
                                            let instant_fb = s.prefs.pointer("/audioQuality/instantFallback").and_then(Value::as_bool).unwrap_or(true);
                                            if !instant_fb {
                                                let wait_secs = s.prefs.pointer("/audioQuality/providerWaitSecs").and_then(Value::as_u64).unwrap_or(8);
                                                let studio_only = s.prefs.pointer("/audioQuality/studioOnly").and_then(Value::as_bool).unwrap_or(false);
                                                let session = active_lossless_session(s);
                                                match cadenza_core::lossless::resolve_flac(&innertube.http, &song, session.as_deref(), wait_secs, studio_only).await {
                                                    cadenza_core::lossless::LosslessOutcome::Found(flac) => {
                                                        remember_lossless(&lossless_cache, &song_id, &flac);
                                                        let dur = flac.duration_secs.or_else(|| song.duration.map(|d| d as f64));
                                                        result = Some(Ok(start_lossless_stream(&innertube, &song_id, flac, dur)));
                                                    }
                                                    cadenza_core::lossless::LosslessOutcome::NeedsVerification => {
                                                        let _ = outgoing.send(Reply::LosslessNeedsCheck);
                                                        wake();
                                                    }
                                                    cadenza_core::lossless::LosslessOutcome::Unavailable => {}
                                                }
                                            }
                                        }
                                    }
                                    if result.is_none() && song.source.is_none() {
                                        for module in &sources {
                                            if let Some(found) = modules::find_stream(&innertube.http, module, &track_of(&song)).await {
                                                if library.get_settings().await.prefs.pointer("/advanced/showStreamSourceToast").and_then(Value::as_bool) == Some(true) {
                                                    let _ = outgoing.send(Reply::Toast(format!("Playing from {}.", found.module)));
                                                }
                                                result = Some(Ok(start_module_stream(&innertube, &song_id, found)));
                                                break;
                                            }
                                        }
                                    }
                                    let result = match result {
                                        Some(r) => r,
                                        None => {
                                            let s_now = library.get_settings().await;
                                            let sc_on = crate::shell::settings_prefs::soundcloud_fallback_enabled(&s_now);
                                            let sc_fallback_song = (sc_on && song.source.is_none()).then(|| song.clone());
                                            match start_stream(&innertube, &song_id, high_quality, sc_fallback_song).await {
                                                Ok(p) => Ok(p),
                                                Err(yt_err) => {
                                                    let mut fallback: Option<Playable> = None;
                                                    if sc_on && song.source.is_none() {
                                                        if let Some(sc) = cadenza_core::soundcloud::find_fallback_stream(&innertube.http, &song).await {
                                                            crate::diag::log(&format!("soundcloud fallback matched for {song_id}: {} - {}", sc.artist, sc.title));
                                                            fallback = Some(start_soundcloud_stream(&innertube, &song_id, sc));
                                                        }
                                                    }
                                                    // Final failover: try lossless mirror when YouTube is bot-gating the IP
                                                    if fallback.is_none() && song.source.is_none() {
                                                        let session = active_lossless_session(&s_now);
                                                        if let cadenza_core::lossless::LosslessOutcome::Found(flac) =
                                                            cadenza_core::lossless::resolve_flac(&innertube.http, &song, session.as_deref(), 8, false).await
                                                        {
                                                            remember_lossless(&lossless_cache, &song_id, &flac);
                                                            let dur = flac.duration_secs.or_else(|| song.duration.map(|d| d as f64));
                                                            fallback = Some(start_lossless_stream(&innertube, &song_id, flac, dur));
                                                        }
                                                    }
                                                    fallback.ok_or(yt_err)
                                                }
                                            }
                                        }
                                    };
                                    Some(Reply::Stream { song_id, result })
                                }
                                Request::Recover => {
                                    innertube.recover().await;
                                    None
                                }
                                Request::UpgradeLossless { song } => {
                                    if song.source.is_some() {
                                        None
                                    } else {
                                        let settings = library.get_settings().await;
                                        let wait_secs = settings.prefs.pointer("/audioQuality/providerWaitSecs").and_then(Value::as_u64).unwrap_or(8);
                                        let studio_only = settings.prefs.pointer("/audioQuality/studioOnly").and_then(Value::as_bool).unwrap_or(false);
                                        let session = active_lossless_session(&settings);
                                        match cadenza_core::lossless::resolve_flac(&innertube.http, &song, session.as_deref(), wait_secs, studio_only).await {
                                            cadenza_core::lossless::LosslessOutcome::Found(flac) => {
                                                remember_lossless(&lossless_cache, &song.id, &flac);
                                                let dur = flac.duration_secs.or_else(|| song.duration.map(|d| d as f64));
                                                Some(Reply::LosslessUpgrade {
                                                    song_id: song.id.clone(),
                                                    stream: start_lossless_stream(&innertube, &song.id, flac, dur),
                                                })
                                            }
                                            cadenza_core::lossless::LosslessOutcome::NeedsVerification => Some(Reply::LosslessNeedsCheck),
                                            cadenza_core::lossless::LosslessOutcome::Unavailable => None,
                                        }
                                    }
                                }
                                Request::LosslessToken { token } => {
                                    match cadenza_core::lossless::exchange_turnstile_token(&innertube.http, &token).await {
                                        Ok(sess) => {
                                            let mut settings = library.get_settings().await;
                                            crate::shell::settings_prefs::set_pref(
                                                &mut settings,
                                                &["audioQuality", "monochromeSession"],
                                                serde_json::json!(sess.value),
                                            );
                                            crate::shell::settings_prefs::set_pref(
                                                &mut settings,
                                                &["audioQuality", "monochromeSessionExpires"],
                                                serde_json::json!(sess.expires_at),
                                            );
                                            library.update_settings(settings.clone()).await;
                                            let _ = outgoing.send(Reply::Settings(settings));
                                            Some(Reply::LosslessSessionSaved(Ok(sess.expires_at)))
                                        }
                                        Err(e) => Some(Reply::LosslessSessionSaved(Err(e))),
                                    }
                                }
                                Request::Collection(id) => {
                                    let result = load_collection(&innertube, &library, &id).await;
                                    Some(Reply::Collection { id, result })
                                }
                                // youtube music's own radio for the song, the queue that plays after a single pick
                                Request::Next(song_id) => {
                                    let endpoint = WatchEndpoint {
                                        video_id: Some(song_id.clone()),
                                        playlist_id: Some(format!("RDAMVM{song_id}")),
                                        params: Some("wAEB".into()),
                                        index: None,
                                    };
                                    Some(Reply::Next { result: innertube.next(endpoint, None).await, song_id })
                                }
                                // the radio's next page when there is one, otherwise a fresh radio from the queue's last song
                                Request::More { seed, continuation } => {
                                    let endpoint = WatchEndpoint {
                                        video_id: Some(seed.clone()),
                                        playlist_id: Some(format!("RDAMVM{seed}")),
                                        params: Some("wAEB".into()),
                                        index: None,
                                    };
                                    Some(Reply::More { result: innertube.next(endpoint, continuation).await, seed })
                                }
                                Request::Library => {
                                    library.reload().await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::SetPlaylistCover { playlist_id, cover } => {
                                    library.reload().await;
                                    library.set_playlist_cover(&playlist_id, cover).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::SaveFromDevice(song) => {
                                    let device = song.source.as_deref().and_then(|s| s.strip_prefix("link:")).unwrap_or_default().to_string();
                                    let note = link.save_file(&device, &song).await.unwrap_or_else(|e| e);
                                    // the music folder may have just been made and added, and the shell's copy of the settings has to know
                                    let _ = outgoing.send(Reply::Settings(library.get_settings().await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    Some(Reply::Toast(note))
                                }
                                Request::DownloadedIds => {
                                    let ids = tokio::task::spawn_blocking(crate::audio::disk_cache::downloaded_ids)
                                        .await
                                        .unwrap_or_default();
                                    Some(Reply::DownloadedIds(ids))
                                }
                                Request::ImportPlaylistLink { url } => {
                                    let it = innertube.clone();
                                    let lib = library.clone();
                                    let lib_out = lib_outgoing.clone();
                                    let out = outgoing.clone();
                                    let wk = wake.clone();
                                    tokio::spawn(async move {
                                        import_shared_playlist_link(it, lib, lib_out, out, wk, url).await;
                                    });
                                    None
                                }
                                Request::SaveAlbumToPlaylists { browse_id, title } => {
                                    let it = innertube.clone();
                                    let lib = library.clone();
                                    let lib_out = lib_outgoing.clone();
                                    let out = outgoing.clone();
                                    let wk = wake.clone();
                                    tokio::spawn(async move {
                                        save_album_to_playlists(it, lib, lib_out, out, wk, browse_id, title).await;
                                    });
                                    None
                                }
                                Request::DownloadSong { song, high_quality } => {
                                    let song_id = song.id.clone();
                                    let title = song.title.clone();
                                    if crate::audio::disk_cache::is_downloaded(&song_id) {
                                        let sid = song_id.clone();
                                        let _ = tokio::task::spawn_blocking(move || crate::audio::disk_cache::remove_download(&sid)).await;
                                        let ids = tokio::task::spawn_blocking(crate::audio::disk_cache::downloaded_ids).await.unwrap_or_default();
                                        let _ = outgoing.send(Reply::DownloadedIds(ids));
                                        let stats = compute_storage(&library, &local).await;
                                        let _ = outgoing.send(Reply::Storage(stats));
                                        Some(Reply::Toast(format!("Removed \u{201c}{title}\u{201d} from downloads.")))
                                    } else {
                                        let sid = song_id.clone();
                                        let song_meta = song.clone();
                                        let promoted = tokio::task::spawn_blocking(move || crate::audio::disk_cache::promote_from_cache(&sid, Some(&song_meta)))
                                            .await
                                            .unwrap_or(false);
                                        if promoted {
                                            // also ensure lyrics are cached for offline playback
                                            if crate::lyrics_cache::get(&song_id).is_none() {
                                                let q = LyricsQuery::from_song(&song, None, None);
                                                let s = library.get_settings().await;
                                                let provs = s.ordered_enabled_providers();
                                                if let Some(l) = lyrics.lyrics(q, &provs, false).await.best {
                                                    let sid2 = song_id.clone();
                                                    tokio::task::spawn_blocking(move || crate::lyrics_cache::put(&sid2, &l));
                                                }
                                            }
                                            let ids = tokio::task::spawn_blocking(crate::audio::disk_cache::downloaded_ids).await.unwrap_or_default();
                                            let _ = outgoing.send(Reply::DownloadedIds(ids));
                                            let stats = compute_storage(&library, &local).await;
                                            let _ = outgoing.send(Reply::Storage(stats));
                                            Some(Reply::Toast(format!("Downloaded \u{201c}{title}\u{201d} for offline playback.")))
                                        } else {
                                            let it = innertube.clone();
                                            let out_tx = outgoing.clone();
                                            let wake_cb = wake.clone();
                                            let lyr = lyrics.clone();
                                            let lib = library.clone();
                                            let loc = local.clone();
                                            let dl_title = title.clone();
                                            tokio::spawn(async move {
                                                let res = download_song_offline(&it, &song, high_quality).await;
                                                if res.is_ok() && crate::lyrics_cache::get(&song.id).is_none() {
                                                    let q = LyricsQuery::from_song(&song, None, None);
                                                    let s = lib.get_settings().await;
                                                    let provs = s.ordered_enabled_providers();
                                                    if let Some(l) = lyr.lyrics(q, &provs, false).await.best {
                                                        let sid2 = song.id.clone();
                                                        let _ = tokio::task::spawn_blocking(move || crate::lyrics_cache::put(&sid2, &l)).await;
                                                    }
                                                }
                                                let ids = tokio::task::spawn_blocking(crate::audio::disk_cache::downloaded_ids).await.unwrap_or_default();
                                                let _ = out_tx.send(Reply::DownloadedIds(ids));
                                                let stats = compute_storage(&lib, &loc).await;
                                                let _ = out_tx.send(Reply::Storage(stats));
                                                let msg = match res {
                                                    Ok(()) => format!("Downloaded \u{201c}{dl_title}\u{201d} for offline playback."),
                                                    Err(e) => format!("Couldn't download \u{201c}{dl_title}\u{201d}: {e}"),
                                                };
                                                let _ = out_tx.send(Reply::Toast(msg));
                                                wake_cb();
                                            });
                                            Some(Reply::Toast(format!("Downloading \u{201c}{title}\u{201d}…")))
                                        }
                                    }
                                }
                                Request::DownloadPlaylist { songs, name, high_quality } => {
                                    let eligible: Vec<SongItem> = songs
                                        .into_iter()
                                        .filter(|s| s.source.is_none() && !crate::audio::disk_cache::is_downloaded(&s.id))
                                        .collect();
                                    if eligible.is_empty() {
                                        Some(Reply::Toast("All tracks are already downloaded.".into()))
                                    } else {
                                        let total = eligible.len();
                                        let it = innertube.clone();
                                        let out_tx = outgoing.clone();
                                        let wake_cb = wake.clone();
                                        let lyr = lyrics.clone();
                                        let lib = library.clone();
                                        let loc = local.clone();
                                        let pl_name = name.clone();
                                        tokio::spawn(async move {
                                            let mut ok_count = 0usize;
                                            for song in eligible {
                                                let sid = song.id.clone();
                                                let s_meta = song.clone();
                                                let promoted = tokio::task::spawn_blocking(move || crate::audio::disk_cache::promote_from_cache(&sid, Some(&s_meta)))
                                                    .await
                                                    .unwrap_or(false);
                                                let ok = if promoted {
                                                    true
                                                } else {
                                                    download_song_offline(&it, &song, high_quality).await.is_ok()
                                                };
                                                if ok {
                                                    ok_count += 1;
                                                    if crate::lyrics_cache::get(&song.id).is_none() {
                                                        let q = LyricsQuery::from_song(&song, None, None);
                                                        let s = lib.get_settings().await;
                                                        let provs = s.ordered_enabled_providers();
                                                        if let Some(l) = lyr.lyrics(q, &provs, false).await.best {
                                                            let sid2 = song.id.clone();
                                                            let _ = tokio::task::spawn_blocking(move || crate::lyrics_cache::put(&sid2, &l)).await;
                                                        }
                                                    }
                                                    let ids = tokio::task::spawn_blocking(crate::audio::disk_cache::downloaded_ids).await.unwrap_or_default();
                                                    let _ = out_tx.send(Reply::DownloadedIds(ids));
                                                    wake_cb();
                                                }
                                            }
                                            let stats = compute_storage(&lib, &loc).await;
                                            let _ = out_tx.send(Reply::Storage(stats));
                                            let msg = if ok_count == total {
                                                format!("Downloaded {ok_count} tracks from \u{201c}{pl_name}\u{201d}.")
                                            } else if ok_count > 0 {
                                                format!("Downloaded {ok_count}/{total} tracks from \u{201c}{pl_name}\u{201d}.")
                                            } else {
                                                format!("Couldn't download tracks from \u{201c}{pl_name}\u{201d}.")
                                            };
                                            let _ = out_tx.send(Reply::Toast(msg));
                                            wake_cb();
                                        });
                                        Some(Reply::Toast(if total == 1 {
                                            format!("Downloading 1 track from \u{201c}{name}\u{201d}…")
                                        } else {
                                            format!("Downloading {total} tracks from \u{201c}{name}\u{201d}…")
                                        }))
                                    }
                                }
                                Request::RemovePlaylistDownloads { songs, name } => {
                                    let ids_to_rm: Vec<String> = songs.into_iter().filter(|s| s.source.is_none()).map(|s| s.id).collect();
                                    let removed = tokio::task::spawn_blocking(move || {
                                        let mut n = 0usize;
                                        for id in ids_to_rm {
                                            if crate::audio::disk_cache::remove_download(&id) {
                                                n += 1;
                                            }
                                        }
                                        n
                                    })
                                    .await
                                    .unwrap_or(0);
                                    let ids = tokio::task::spawn_blocking(crate::audio::disk_cache::downloaded_ids).await.unwrap_or_default();
                                    let _ = outgoing.send(Reply::DownloadedIds(ids));
                                    let stats = compute_storage(&library, &local).await;
                                    let _ = outgoing.send(Reply::Storage(stats));
                                    Some(Reply::Toast(if removed > 0 {
                                        format!("Removed {removed} downloads from \u{201c}{name}\u{201d}.")
                                    } else {
                                        "No downloaded tracks to remove.".into()
                                    }))
                                }
                                Request::Outputs => tokio::task::spawn_blocking(crate::audio::output_devices).await.ok().map(Reply::Outputs),
                                Request::PickPicture => {
                                    let picked = crate::system::pick_file("Choose a playlist cover", "Pictures", &["png", "jpg", "jpeg", "webp"]).await;
                                    picked.map(Reply::PickedPicture)
                                }
                                Request::PickPlaylistCover { playlist_id } => {
                                    pick_and_save_cover(&library, &playlist_id, &lib_outgoing, &wake).await;
                                    None
                                }
                                Request::Playlist(edit) => {
                                    let affected_pid: Option<(String, bool)> = match &edit {
                                        PlaylistEdit::AddAll { playlist_id, .. }
                                        | PlaylistEdit::Remove { playlist_id, .. }
                                        | PlaylistEdit::Move { playlist_id, .. } => Some((playlist_id.clone(), false)),
                                        PlaylistEdit::Edit { id, .. }
                                        | PlaylistEdit::Create { id, .. }
                                        | PlaylistEdit::TogglePin(id) => Some((id.clone(), false)),
                                        PlaylistEdit::Delete(id) => Some((id.clone(), true)),
                                        PlaylistEdit::ToggleInMine(_) => None,
                                    };
                                    let note = match edit {
                                        PlaylistEdit::AddAll { songs, playlist_id, name } => {
                                            let count = songs.len();
                                            library.add_all_to_playlist(songs, &playlist_id).await;
                                            Some(if count == 1 { format!("Added to {name}.") } else { format!("Added {count} songs to {name}.") })
                                        }
                                        PlaylistEdit::Remove { song_id, playlist_id } => {
                                            library.remove_from_playlist(&song_id, &playlist_id).await;
                                            Some("Taken out of the playlist.".to_string())
                                        }
                                        PlaylistEdit::Move { playlist_id, song_id, onto } => {
                                            library.move_in_playlist(&playlist_id, &song_id, &onto).await;
                                            None
                                        }
                                        PlaylistEdit::Edit { id, name, description, cover } => {
                                            library.edit_playlist(&id, name, description).await;
                                            match cover {
                                                Some(pick) => apply_cover(&library, &id, pick).await,
                                                None => None,
                                            }
                                        }
                                        PlaylistEdit::Create { id, name, description, cover, songs } => {
                                            library.create_playlist(id.clone(), name.clone(), description, None).await;
                                            if !songs.is_empty() {
                                                library.add_all_to_playlist(songs, &id).await;
                                            }
                                            let trouble = match cover {
                                                Some(pick) => apply_cover(&library, &id, pick).await,
                                                None => None,
                                            };
                                            trouble.or_else(|| Some(format!("Made \u{201c}{name}\u{201d}.")))
                                        }
                                        PlaylistEdit::Delete(id) => {
                                            library.delete_playlist(&id).await;
                                            Some("Playlist deleted.".to_string())
                                        }
                                        PlaylistEdit::TogglePin(id) => {
                                            library.toggle_pin(&id).await;
                                            None
                                        }
                                        PlaylistEdit::ToggleInMine(id) => Some(if library.toggle_in_my_playlists(&id).await {
                                            "Added to your playlists.".to_string()
                                        } else {
                                            "Removed from your playlists. It stays in From devices.".to_string()
                                        }),
                                    };
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    // Background cloud sync for signed-in CD-* accounts
                                    if let Some((pid, deleted)) = affected_pid {
                                        let s = library.get_settings().await;
                                        let uid = crate::shell::settings_prefs::registered_id(&s);
                                        if !uid.is_empty() {
                                            if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                                                let http = innertube.http.clone();
                                                if deleted {
                                                    tokio::spawn(async move {
                                                        if let Err(e) = cadenza_core::supabase::delete_cloud_playlist(&http, &cfg, &uid, &pid).await {
                                                            crate::diag::log(&format!("[cloud] delete playlist {pid}: {e}"));
                                                        }
                                                    });
                                                } else if let Some(cp) = library.export_cloud_playlist(&uid, &pid).await {
                                                    tokio::spawn(async move {
                                                        if let Err(e) = cadenza_core::supabase::upsert_cloud_playlist(&http, &cfg, &cp).await {
                                                            crate::diag::log(&format!("[cloud] upsert playlist {}: {e}", cp.id));
                                                        }
                                                    });
                                                }
                                            }
                                        }
                                    }
                                    note.map(Reply::Toast)
                                }
                                Request::ToggleLike(song) => {
                                    let liked = library.toggle_like(song.clone()).await;
                                    let liked_at = if liked {
                                        Some(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64))
                                    } else {
                                        None
                                    };
                                    let _ = event_store.set_like(&song, liked_at);
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    // Background cloud like sync for signed-in CD-* accounts
                                    let s = library.get_settings().await;
                                    let uid = crate::shell::settings_prefs::registered_id(&s);
                                    if !uid.is_empty() {
                                        if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                                            let http = innertube.http.clone();
                                            let song_clone = song.clone();
                                            tokio::spawn(async move {
                                                if let Err(e) = cadenza_core::supabase::sync_cloud_like(&http, &cfg, &uid, &song_clone, liked).await {
                                                    crate::diag::log(&format!("[cloud] like sync {}: {e}", song_clone.id));
                                                }
                                            });
                                        }
                                    }
                                    None
                                }
                                Request::RecordPlay { song, at } => {
                                    library.record_play(song.clone(), at).await;
                                    let settings = library.get_settings().await;
                                    let uid = crate::shell::settings_prefs::registered_id(&settings);
                                    if !uid.is_empty() {
                                        if let Some(sb_cfg) = crate::shell::settings_prefs::supabase_config(&settings) {
                                            let http = innertube.http.clone();
                                            tokio::spawn(async move {
                                                let _ = cadenza_core::supabase::push_cloud_play(&http, &sb_cfg, &uid, &song, at).await;
                                            });
                                        }
                                    }
                                    None
                                }
                                Request::CheckpointListen(pending) => {
                                    library.checkpoint_listen(&pending);
                                    None
                                }
                                Request::SaveSession(session) => {
                                    library.save_session(session).await;
                                    None
                                }
                                Request::RecordListen { song, started_ms, listened_ms } => {
                                    let skipped = cadenza_core::recommend::td_sa_dr::is_early_skip(
                                        listened_ms,
                                        song.duration.map(|d| d as i64),
                                    );
                                    let _ = event_store.record_event(&song, started_ms, listened_ms, skipped);
                                    library.record_listen(song.clone(), started_ms, listened_ms).await;
                                    // refresh on-device TD-SA-DR picks immediately
                                    let settings = library.get_settings().await;
                                    let cfg = crate::shell::settings_prefs::td_sa_dr_config(&settings);
                                    if let Ok(batch) = event_store.recommend(&cfg, 12) {
                                        if outgoing.send(Reply::LocalRecommended(batch)).is_ok() {
                                            wake();
                                        }
                                    }
                                    // opt-in anonymized telemetry sync to Supabase (off by default, zero PII)
                                    if crate::shell::settings_prefs::telemetry_enabled(&settings) {
                                        let allow_event = if skipped {
                                            crate::shell::settings_prefs::telemetry_sync_skips(&settings)
                                        } else {
                                            crate::shell::settings_prefs::telemetry_sync_plays(&settings)
                                        };
                                        if allow_event {
                                            if let Some(sb_cfg) = crate::shell::settings_prefs::supabase_config(&settings) {
                                                let raw_id = crate::shell::settings_prefs::pref_str(&settings, &["telemetry", "installUuid"], "");
                                                if !raw_id.trim().is_empty() {
                                                    let cid = crate::shell::settings_prefs::active_cadenza_id(&settings);
                                                    let user_key = if !cid.is_empty() {
                                                        cid
                                                    } else {
                                                        cadenza_core::supabase::hash_pseudonymous_id(raw_id)
                                                    };
                                                    let sync_meta = crate::shell::settings_prefs::telemetry_sync_metadata(&settings);
                                                    let ev = cadenza_core::supabase::TelemetryEvent {
                                                        userid: user_key,
                                                        track_id: song.id.clone(),
                                                        track_title: if sync_meta { song.title.clone() } else { "redacted".to_string() },
                                                        artist_name: if sync_meta { song.artist_names() } else { "redacted".to_string() },
                                                        played_at_unix: started_ms / 1000,
                                                        listened_sec: listened_ms / 1000,
                                                        duration_sec: song.duration,
                                                        skipped,
                                                    };
                                                    let http = innertube.http.clone();
                                                    tokio::spawn(async move {
                                                        let _ = cadenza_core::supabase::send_telemetry_event(&http, &sb_cfg, &ev).await;
                                                    });
                                                }
                                            }
                                        }
                                    }
                                    None
                                }
                                Request::GetSettings => Some(Reply::Settings(library.get_settings().await)),
                                Request::UpdateSettings(settings) => {
                                    let prev = library.get_settings().await;
                                    let saved = library.update_settings(settings).await;
                                    // Sync followed artists to Supabase whenever changed
                                    let prev_followed = crate::shell::settings_prefs::followed_artists(&prev);
                                    let next_followed = crate::shell::settings_prefs::followed_artists(&saved);
                                    if next_followed != prev_followed {
                                        let uid = crate::shell::settings_prefs::registered_id(&saved);
                                        if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&saved) {
                                            if !uid.is_empty() {
                                                let http_f = innertube.http.clone();
                                                tokio::spawn(async move {
                                                    let _ = cadenza_core::supabase::upsert_followed_artists(&http_f, &cfg, &uid, &next_followed).await;
                                                });
                                            }
                                        }
                                    }
                                    // a phone this computer steers takes the change too, without holding up the save
                                    let hub = link.clone();
                                    tokio::spawn(async move { hub.follow_settings().await });
                                    if saved.shared_folders != prev.shared_folders || saved.local_files != prev.local_files {
                                        local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                        let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    }
                                    mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&saved)).await;
                                    Some(Reply::Settings(saved))
                                }
                                Request::StorageStats => Some(Reply::Storage(compute_storage(&library, &local).await)),
                                Request::ClearCache => {
                                    let audio_cleared = crate::audio::disk_cache::total_bytes();
                                    crate::audio::disk_cache::clear();
                                    let lyrics_cleared = crate::lyrics_cache::total_bytes();
                                    crate::lyrics_cache::clear();
                                    let _ = lyrics.clear_cache().await;
                                    let cleared = clear_covers_cache(&library) + audio_cleared + lyrics_cleared;
                                    let stats = compute_storage(&library, &local).await;
                                    let _ = outgoing.send(Reply::Storage(stats));
                                    Some(Reply::Toast(if cleared > 0 {
                                        format!("Cleared cached files ({} freed).", format_bytes(cleared))
                                    } else {
                                        "Cache is already clean.".into()
                                    }))
                                }
                                Request::ExportUserData => {
                                    export_user_data(&library, &outgoing, &wake).await;
                                    None
                                }
                                Request::ImportUserData => {
                                    import_user_data(&library, &outgoing, &lib_outgoing, &wake).await;
                                    None
                                }
                                Request::LocalTracks => Some(Reply::LocalTracks { tracks: local.all().await, scanning: false }),
                                Request::PickMusicFolder => {
                                    if let Some(folder) = crate::system::pick_folder("Add a music folder").await {
                                        let path = folder.to_string_lossy().into_owned();
                                        let mut s = library.get_settings().await;
                                        if !s.shared_folders.contains(&path) {
                                            s.shared_folders.push(path);
                                            let saved = library.update_settings(s).await;
                                            let _ = outgoing.send(Reply::Settings(saved.clone()));
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                            wake();
                                            let count = local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                            let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local).await));
                                            let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                            let _ = outgoing.send(Reply::Toast(format!("Indexed {count} local tracks.")));
                                            wake();
                                        }
                                    }
                                    None
                                }
                                Request::PickLocalFiles => {
                                    let picked = crate::system::pick_files("Import audio files (plays straight from disk)", "Audio files", cadenza_core::local::AUDIO).await;
                                    if !picked.is_empty() {
                                        let mut s = library.get_settings().await;
                                        let mut added = 0usize;
                                        for p in picked {
                                            let path = p.to_string_lossy().into_owned();
                                            if !s.local_files.contains(&path) {
                                                s.local_files.push(path);
                                                added += 1;
                                            }
                                        }
                                        if added > 0 {
                                            let saved = library.update_settings(s).await;
                                            let _ = outgoing.send(Reply::Settings(saved.clone()));
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                            wake();
                                            local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                            let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local).await));
                                            let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                            let msg = if added == 1 { "Imported 1 song in-place.".into() } else { format!("Imported {added} songs in-place.") };
                                            let _ = outgoing.send(Reply::Toast(msg));
                                            wake();
                                        }
                                    }
                                    None
                                }
                                Request::ScanOsLocal => {
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                    let _ = outgoing.send(Reply::Toast("Scanning your device for music...".into()));
                                    wake();
                                    let mut s = library.get_settings().await;
                                    let (found_folders, count) = local.scan_os(s.shared_folders.clone(), s.local_files.clone()).await;
                                    let mut new_folders = 0usize;
                                    for f in found_folders {
                                        if !s.shared_folders.contains(&f) {
                                            s.shared_folders.push(f);
                                            new_folders += 1;
                                        }
                                    }
                                    if new_folders > 0 {
                                        let saved = library.update_settings(s).await;
                                        let _ = outgoing.send(Reply::Settings(saved));
                                    }
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local).await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    Some(Reply::Toast(format!("Found {count} local songs.")))
                                }
                                Request::RemoveLocalFolder(folder) => {
                                    let mut s = library.get_settings().await;
                                    s.shared_folders.retain(|f| f != &folder);
                                    let saved = library.update_settings(s).await;
                                    let _ = outgoing.send(Reply::Settings(saved.clone()));
                                    local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local).await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::RemoveLocalFile(file) => {
                                    let mut s = library.get_settings().await;
                                    s.local_files.retain(|f| f != &file);
                                    let saved = library.update_settings(s).await;
                                    let _ = outgoing.send(Reply::Settings(saved.clone()));
                                    local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local).await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::RescanLocal => {
                                    let s = library.get_settings().await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                    wake();
                                    let count = local.rescan(s.shared_folders, s.local_files).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local).await));
                                    Some(Reply::Toast(format!("Indexed {count} local tracks.")))
                                }
                                Request::LinkState => {
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkOpenPairing => {
                                    let res = link.open_pairing().await;
                                    let _ = link_outgoing.send(LinkReply::PairingResult(res));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkClosePairing => {
                                    link.close_pairing().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkPair { peer_id, address, code } => {
                                    let res = link.pair(peer_id, address, code).await;
                                    let _ = link_outgoing.send(LinkReply::PairResult(res));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkUpdateDevice { id, patch } => {
                                    link.update_device(&id, patch).await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkUnlink(id) => {
                                    link.unlink(&id).await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkSync(id) => {
                                    let result = link.sync(&id).await;
                                    let _ = link_outgoing.send(LinkReply::SyncResult { id, result });
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                    wake();
                                    None
                                }
                                Request::LinkSyncProfile(id) => {
                                    let _ = link.sync_profile_from_device(&id).await;
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkRemoteStart(id) => {
                                    if let Err(e) = link.remote_start(&id).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkRemoteStop => {
                                    link.remote_stop().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkRemoteWatch(open) => {
                                    link.remote_watch(open);
                                    if open {
                                        link.poll_remote().await;
                                        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                            wake();
                                        }
                                    }
                                    None
                                }
                                Request::LinkRemoteCommand { action, position, value } => {
                                    let mut body = json!({ "action": action });
                                    if let Some(pos) = position {
                                        body["position"] = json!((pos * 1000.0).round() as i64);
                                    }
                                    if let Some(value) = value {
                                        body["value"] = value;
                                    }
                                    if let Err(e) = link.remote_call("/control", Some(body)).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    link.poll_remote().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkRemoteQueue { action, index } => {
                                    let path = if action == "remove" { "/remove" } else { "/jump" };
                                    if let Err(e) = link.remote_call(path, Some(json!({ "index": index }))).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    link.poll_remote().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkHandOver { id, songs, index, position } => {
                                    if let Err(e) = link.hand_over(&id, songs, index, position).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkRemotePlay { songs, index, position, mode, title } => {
                                    if let Err(e) = link.remote_play(songs, index, position, &mode, title).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    link.poll_remote().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkUpdatePlayer(mirror) => {
                                    link.update_player(mirror).await;
                                    None
                                }
                                Request::NowPlaying(accounts, listen) => {
                                    scrobble::now_playing(&innertube.http, &accounts, &listen).await;
                                    None
                                }
                                Request::Scrobble(accounts, listen) => {
                                    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
                                    match scrobble::scrobble(&innertube.http, &accounts, &listen).await {
                                        Ok(()) => {
                                            scrobble_queue.flush(&innertube.http, &accounts, now).await;
                                            None
                                        }
                                        Err(site) => {
                                            let mut failed_sites = std::collections::BTreeSet::new();
                                            if site.contains("Last.fm") {
                                                failed_sites.insert(ScrobbleSite::Lastfm);
                                            }
                                            if site.contains("ListenBrainz") {
                                                failed_sites.insert(ScrobbleSite::Listenbrainz);
                                            }
                                            scrobble_queue.enqueue(listen, failed_sites).await;
                                            Some(Reply::Integration(IntegrationNews::ScrobbleFailed(format!("{site} (queued)"))))
                                        }
                                    }
                                },
                                Request::LastfmConnect { key, secret } => Some(Reply::Integration(lastfm_sign_in(&innertube.http, &key, &secret).await)),
                                Request::DiscordAuthorize(client_id) => {
                                    discord_oauth_sign_in(&innertube.http, &client_id, discord_oauth_cancel.clone())
                                        .await
                                        .map(Reply::Integration)
                                }
                                Request::DiscordAuthorizeCancel => {
                                    if let Some(tx) = discord_oauth_cancel.lock().await.take() {
                                        let _ = tx.send(());
                                    }
                                    None
                                }
                                Request::SpotifyAuthorize(client_id) => {
                                    spotify_oauth_sign_in(&innertube.http, &client_id, spotify_oauth_cancel.clone())
                                        .await
                                        .map(Reply::Integration)
                                }
                                Request::SpotifyAuthorizeCancel => {
                                    if let Some(tx) = spotify_oauth_cancel.lock().await.take() {
                                        let _ = tx.send(());
                                    }
                                    None
                                }
                                Request::SpotifyFetchPlaylists { client_id, access_token, refresh_token, expires_at } => {
                                    let tok = ensure_spotify_token(
                                        &innertube.http,
                                        &client_id,
                                        &access_token,
                                        refresh_token.as_deref(),
                                        expires_at,
                                        &outgoing,
                                        &wake,
                                    )
                                    .await;
                                    match tok {
                                        Ok(valid) => {
                                            let res = cadenza_core::integrations::spotify::fetch_user_playlists(&innertube.http, &valid).await;
                                            Some(Reply::Integration(IntegrationNews::SpotifyPlaylists(res)))
                                        }
                                        Err(e) => Some(Reply::Integration(IntegrationNews::SpotifyPlaylists(Err(e)))),
                                    }
                                }
                                Request::SpotifyImportCancel => {
                                    spotify_import_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                                    None
                                }
                                Request::SpotifyImportUrl { url, client_id, access_token, refresh_token, expires_at, play_single } => {
                                    spotify_import_cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                                    if let Some(link) = cadenza_core::integrations::spotify::parse_spotify_link(&url) {
                                        let is_single = matches!(link, cadenza_core::integrations::spotify::SpotifyLink::Track(_));
                                        // Try public embed fetch first (works with zero login); if private playlist & user connected Spotify, fall back to Web API
                                        let col_res = match cadenza_core::integrations::spotify::fetch_public_link(&innertube.http, &link).await {
                                            Ok(c) => Ok(c),
                                            Err(pub_err) => {
                                                if let (cadenza_core::integrations::spotify::SpotifyLink::Playlist(pid), Some(tok)) = (&link, access_token.as_deref()) {
                                                    match ensure_spotify_token(&innertube.http, &client_id, tok, refresh_token.as_deref(), expires_at, &outgoing, &wake).await {
                                                        Ok(valid) => cadenza_core::integrations::spotify::fetch_playlist_tracks(&innertube.http, &valid, pid).await,
                                                        Err(_) => Err(pub_err),
                                                    }
                                                } else {
                                                    Err(pub_err)
                                                }
                                            }
                                        };
                                        match col_res {
                                            Ok(col) => {
                                                run_spotify_import(
                                                    &innertube,
                                                    &library,
                                                    &lib_outgoing,
                                                    &outgoing,
                                                    &wake,
                                                    &spotify_import_cancel,
                                                    col.name,
                                                    col.description,
                                                    col.cover_url,
                                                    col.tracks,
                                                    false,
                                                    is_single && play_single,
                                                )
                                                .await;
                                                None
                                            }
                                            Err(e) => Some(Reply::Integration(IntegrationNews::SpotifyImportFailed(e))),
                                        }
                                    } else {
                                        Some(Reply::Integration(IntegrationNews::SpotifyImportFailed(
                                            "Paste a valid Spotify playlist, album, or track URL.".into(),
                                        )))
                                    }
                                }
                                Request::SpotifyImportFile => {
                                    let picked = crate::system::pick_files(
                                        "Import Spotify playlists (Exportify CSV or Spotify JSON)",
                                        "Spotify exports",
                                        &["csv", "json"],
                                    )
                                    .await;
                                    if picked.is_empty() {
                                        None
                                    } else {
                                        spotify_import_cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                                        for path in picked {
                                            if spotify_import_cancel.load(std::sync::atomic::Ordering::Relaxed) {
                                                break;
                                            }
                                            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Spotify Import").to_string();
                                            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                                            let Ok(content) = std::fs::read_to_string(&path) else {
                                                let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportFailed(
                                                    "Couldn't read that export file.".into(),
                                                )));
                                                wake();
                                                continue;
                                            };
                                            let parsed = if ext == "json" {
                                                cadenza_core::integrations::spotify::parse_spotify_json(&stem, &content)
                                            } else {
                                                cadenza_core::integrations::spotify::parse_exportify_csv(&stem, &content).map(|c| vec![c])
                                            };
                                            match parsed {
                                                Ok(collections) => {
                                                    for col in collections {
                                                        if spotify_import_cancel.load(std::sync::atomic::Ordering::Relaxed) {
                                                            break;
                                                        }
                                                        let lower = col.name.to_lowercase();
                                                        let is_liked = lower == "liked songs" || lower == "spotify liked songs";
                                                        run_spotify_import(
                                                            &innertube,
                                                            &library,
                                                            &lib_outgoing,
                                                            &outgoing,
                                                            &wake,
                                                            &spotify_import_cancel,
                                                            col.name,
                                                            col.description,
                                                            col.cover_url,
                                                            col.tracks,
                                                            is_liked,
                                                            false,
                                                        )
                                                        .await;
                                                    }
                                                }
                                                Err(e) => {
                                                    let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportFailed(e)));
                                                    wake();
                                                }
                                            }
                                        }
                                        None
                                    }
                                }
                                Request::SpotifyImportPlaylist { playlist_id, name, client_id, access_token, refresh_token, expires_at } => {
                                    spotify_import_cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                                    match ensure_spotify_token(&innertube.http, &client_id, &access_token, refresh_token.as_deref(), expires_at, &outgoing, &wake).await {
                                        Ok(valid) => match cadenza_core::integrations::spotify::fetch_playlist_tracks(&innertube.http, &valid, &playlist_id).await {
                                            Ok(col) => {
                                                let title = if col.name.trim().is_empty() { name } else { col.name };
                                                run_spotify_import(
                                                    &innertube,
                                                    &library,
                                                    &lib_outgoing,
                                                    &outgoing,
                                                    &wake,
                                                    &spotify_import_cancel,
                                                    title,
                                                    col.description,
                                                    col.cover_url,
                                                    col.tracks,
                                                    false,
                                                    false,
                                                )
                                                .await;
                                                None
                                            }
                                            Err(e) => Some(Reply::Integration(IntegrationNews::SpotifyImportFailed(e))),
                                        },
                                        Err(e) => Some(Reply::Integration(IntegrationNews::SpotifyImportFailed(e))),
                                    }
                                }
                                Request::SpotifyImportLiked { client_id, access_token, refresh_token, expires_at } => {
                                    spotify_import_cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                                    match ensure_spotify_token(&innertube.http, &client_id, &access_token, refresh_token.as_deref(), expires_at, &outgoing, &wake).await {
                                        Ok(valid) => match cadenza_core::integrations::spotify::fetch_liked_tracks(&innertube.http, &valid).await {
                                            Ok(tracks) => {
                                                run_spotify_import(
                                                    &innertube,
                                                    &library,
                                                    &lib_outgoing,
                                                    &outgoing,
                                                    &wake,
                                                    &spotify_import_cancel,
                                                    "Spotify Liked Songs".to_string(),
                                                    None,
                                                    None,
                                                    tracks,
                                                    true,
                                                    false,
                                                )
                                                .await;
                                                None
                                            }
                                            Err(e) => Some(Reply::Integration(IntegrationNews::SpotifyImportFailed(e))),
                                        },
                                        Err(e) => Some(Reply::Integration(IntegrationNews::SpotifyImportFailed(e))),
                                    }
                                }
                                Request::GoogleAuthorize { url, anon_key } => {
                                    supabase_google_oauth_sign_in(&innertube.http, &url, &anon_key, google_oauth_cancel.clone())
                                        .await
                                        .map(Reply::GoogleAuthorized)
                                }
                                Request::GoogleAuthorizeCancel => {
                                    if let Some(tx) = google_oauth_cancel.lock().await.take() {
                                        let _ = tx.send(());
                                    }
                                    None
                                }
                                Request::DeleteTelemetry { url, anon_key, userid } => {
                                    let msg = match cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        Some(cfg) => match cadenza_core::supabase::delete_telemetry_data(&innertube.http, &cfg, &userid).await {
                                            Ok(()) => "Deleted all synced telemetry data.".into(),
                                            Err(e) => e,
                                        },
                                        None => "Telemetry sync is not available right now.".into(),
                                    };
                                    Some(Reply::Toast(msg))
                                }
                                Request::ResolveGuestId { url, anon_key, install_uuid } => {
                                    if let Some(cfg) = cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        cadenza_core::supabase::resolve_guest_id(&innertube.http, &cfg, &install_uuid)
                                            .await
                                            .ok()
                                            .map(Reply::GuestId)
                                    } else {
                                        None
                                    }
                                }
                                Request::SignInProvider { url, anon_key, provider, provider_user_id } => {
                                    if let Some(cfg) = cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        match cadenza_core::supabase::sign_in_provider(&innertube.http, &cfg, provider, &provider_user_id).await {
                                            Ok(uid) => Some(Reply::RegisteredId(uid)),
                                            Err(err) => {
                                                crate::diag::log(&format!("[account] sign_in_provider({provider}) failed: {err}"));
                                                // Fallback to resolve_account_id if sign_in_provider RPC isn't available or overloaded
                                                let (dc, gg) = if provider == "discord" {
                                                    (Some(provider_user_id.as_str()), None)
                                                } else {
                                                    (None, Some(provider_user_id.as_str()))
                                                };
                                                match cadenza_core::supabase::resolve_account_id(&innertube.http, &cfg, dc, gg).await {
                                                    Ok(uid) => Some(Reply::RegisteredId(uid)),
                                                    Err(err2) => {
                                                        crate::diag::log(&format!("[account] resolve_account_id fallback failed: {err2}"));
                                                        let shown = if err2.contains("PGRST202") { &err } else { &err2 };
                                                        let brief: String = shown.chars().take(160).collect();
                                                        Some(Reply::Toast(format!("Account sign-in failed: {brief}")))
                                                    }
                                                }
                                            }
                                        }
                                    } else {
                                        None
                                    }
                                }
                                Request::BindProvider { url, anon_key, userid, provider, provider_user_id } => {
                                    if let Some(cfg) = cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        match cadenza_core::supabase::bind_provider(&innertube.http, &cfg, &userid, provider, &provider_user_id).await {
                                            Ok(uid) => Some(Reply::RegisteredId(uid)),
                                            Err(err) => {
                                                crate::diag::log(&format!("[account] bind_provider({provider} -> {userid}) failed: {err}"));
                                                if err.contains("CONFLICT") {
                                                    Some(Reply::AccountBindConflict {
                                                        rejected_provider: provider.to_string(),
                                                        primary_id: Some(userid),
                                                    })
                                                } else {
                                                    let brief: String = err.chars().take(160).collect();
                                                    Some(Reply::Toast(format!("Account bind failed: {brief}")))
                                                }
                                            }
                                        }
                                    } else {
                                        None
                                    }
                                }
                                Request::ResolveAccountId { url, anon_key, discord_id, google_id, newly_bound } => {
                                    if let Some(cfg) = cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        match cadenza_core::supabase::resolve_account_id(
                                            &innertube.http,
                                            &cfg,
                                            discord_id.as_deref(),
                                            google_id.as_deref(),
                                        )
                                        .await
                                        {
                                            Ok(uid) => Some(Reply::RegisteredId(uid)),
                                            Err(err) => {
                                                crate::diag::log(&format!("[account] resolve_account_id failed: {err}"));
                                                if err.contains("CONFLICT") {
                                                    // Strictly prevent two different CD-* IDs in one player: reject the newly attempted provider and keep the existing primary account
                                                    let rejected = newly_bound.unwrap_or("google");
                                                    let primary_id = if rejected == "discord" {
                                                        cadenza_core::supabase::resolve_account_id(&innertube.http, &cfg, None, google_id.as_deref()).await.ok()
                                                    } else {
                                                        cadenza_core::supabase::resolve_account_id(&innertube.http, &cfg, discord_id.as_deref(), None).await.ok()
                                                    };
                                                    Some(Reply::AccountBindConflict {
                                                        rejected_provider: rejected.to_string(),
                                                        primary_id,
                                                    })
                                                } else {
                                                    Some(Reply::Toast("Couldn't verify your Cadenza account ID right now — check cadenza_logs.logs.".into()))
                                                }
                                            }
                                        }
                                    } else {
                                        None
                                    }
                                }
                                Request::UnbindProvider { url, anon_key, userid, provider } => {
                                    if let Some(cfg) = cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        if let Err(e) = cadenza_core::supabase::unbind_account_provider(&innertube.http, &cfg, &userid, &provider).await {
                                            crate::diag::log(&format!("[account] unbind_provider({provider} from {userid}) failed: {e}"));
                                        }
                                    }
                                    None
                                }
                                Request::SyncAccountLibrary { url, anon_key, prev_userid, userid } => {
                                    let mut snap = library.switch_account_space(prev_userid.as_deref(), Some(&userid)).await;
                                    if let Some(cfg) = cadenza_core::supabase::SupabaseConfig::resolved(&url, &anon_key) {
                                        let cloud_pl = match cadenza_core::supabase::fetch_cloud_playlists(&innertube.http, &cfg, &userid).await {
                                            Ok(v) => v,
                                            Err(e) => {
                                                crate::diag::log(&format!("[cloud] fetch playlists failed for {userid}: {e}"));
                                                Vec::new()
                                            }
                                        };
                                        let cloud_lk = match cadenza_core::supabase::fetch_cloud_liked(&innertube.http, &cfg, &userid).await {
                                            Ok(v) => v,
                                            Err(e) => {
                                                crate::diag::log(&format!("[cloud] fetch liked failed for {userid}: {e}"));
                                                Vec::new()
                                            }
                                        };
                                        let cloud_ids: std::collections::HashSet<String> = cloud_pl.iter().map(|p| p.id.clone()).collect();
                                        snap = library.merge_cloud_account(cloud_pl, cloud_lk).await;
                                        // Push any local-only playlists in this account space up to the cloud
                                        let local_pl = library.export_cloud_playlists(&userid).await;
                                        for cp in local_pl {
                                            if !cloud_ids.contains(&cp.id) {
                                                if let Err(e) = cadenza_core::supabase::upsert_cloud_playlist(&innertube.http, &cfg, &cp).await {
                                                    crate::diag::log(&format!("[cloud] initial push playlist {}: {e}", cp.id));
                                                }
                                            }
                                        }
                                    }
                                    if lib_outgoing.send(LibraryReply::Snapshot(snap)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::SwitchToGuestLibrary { prev_userid } => {
                                    let snap = library.switch_account_space(Some(&prev_userid), None).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(snap)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::Search { query, filter, hide_explicit } => {
                                    let result = match filter.as_deref() {
                                        None => innertube.search_summary(&query).await.map(|s| {
                                            let top = s.top.filter(|item| !hide_explicit || !is_explicit_item(item));
                                            let sections = s
                                                .sections
                                                .into_iter()
                                                .filter_map(|mut sec| {
                                                    sec.items = strip_explicit(sec.items, hide_explicit);
                                                    (!sec.items.is_empty()).then_some(sec)
                                                })
                                                .collect();
                                            SearchOutcome {
                                                top,
                                                sections,
                                                items: Vec::new(),
                                                corrected_query: s.corrected_query,
                                                did_you_mean: s.did_you_mean,
                                                continuation: None,
                                            }
                                        }),
                                        Some(f) => innertube.search(&query, f).await.map(|r| SearchOutcome {
                                            items: strip_explicit(r.items, hide_explicit),
                                            continuation: r.continuation,
                                            ..SearchOutcome::default()
                                        }),
                                    };
                                    Some(Reply::Search { query, filter, result: result.map_err(|_| "Couldn't search right now. Check your connection and try again.".to_string()) })
                                }
                                Request::SearchMore { query, filter, token, hide_explicit } => {
                                    let result = innertube
                                        .search_continuation(&token)
                                        .await
                                        .map(|r| (strip_explicit(r.items, hide_explicit), r.continuation))
                                        .map_err(|_| "Couldn't load more results right now.".to_string());
                                    Some(Reply::SearchMore { query, filter, result })
                                }
                                Request::SearchSuggestions { query, hide_explicit } => match innertube.search_suggestions(&query).await {
                                    Ok(mut suggestions) => {
                                        suggestions.items = strip_explicit(suggestions.items, hide_explicit);
                                        Some(Reply::SearchSuggestions { query, suggestions })
                                    }
                                    Err(_) => None,
                                },
                                Request::Moods => Some(Reply::Moods(innertube.moods_and_genres().await.map_err(|_| "Couldn't load the categories.".to_string()))),
                                Request::Category { browse_id, params } => {
                                    let result = innertube.browse_section(&browse_id, params.as_deref()).await.map_err(|_| "Couldn't open this category. Try again.".to_string());
                                    Some(Reply::Category { browse_id, result })
                                }
                                Request::Artist(id) => {
                                    let result = match innertube.artist(&id).await {
                                        Ok(page) => {
                                            // publish apple music editorial immediately for logo, still and bio before any fallback video lookup
                                            let http = innertube.http.clone();
                                            let artist_name = page.artist.title.clone();
                                            let top_songs = crate::pages::artist::artist_songs(&page);
                                            let out = outgoing.clone();
                                            let wk = wake.clone();
                                            let aid = id.clone();
                                            tokio::spawn(async move {
                                                let mut apple = crate::canvas::lookup_artist_editorial(&http, &artist_name).await;
                                                if apple.is_some() && out.send(Reply::ArtistEditorial { id: aid.clone(), apple: apple.clone() }).is_ok() {
                                                    wk();
                                                }
                                                let has_video = apple.as_ref().and_then(|a| a.preferred_video()).is_some();
                                                if !has_video {
                                                    if let Some(fb) = crate::canvas::lookup_artist_fallback_video(&http, &artist_name, &top_songs).await {
                                                        apple.get_or_insert_with(Default::default).video = Some(fb);
                                                        if out.send(Reply::ArtistEditorial { id: aid, apple }).is_ok() {
                                                            wk();
                                                        }
                                                    }
                                                }
                                            });
                                            Ok(ArtistData { page, apple: None })
                                        }
                                        Err(_) => Err("Couldn't open this artist. Check your connection and try again.".to_string()),
                                    };
                                    Some(Reply::Artist { id, result })
                                }
                                Request::ArtistEditorial { id, name } => {
                                    let apple = crate::canvas::lookup_artist_editorial(&innertube.http, &name).await;
                                    apple.map(|a| Reply::ArtistEditorial { id, apple: Some(a) })
                                }
                                Request::ArtistClip { id, url, high_quality } => {
                                    let tier = if high_quality { "hq" } else { "lq" };
                                    let side = if high_quality { 1080 } else { 540 };
                                    let clip = crate::canvas::save_clip(&innertube.http, format!("{tier}_artist_{id}"), url, side, 28).await;
                                    Some(Reply::ArtistClip { id, clip })
                                }
                                Request::SongAbout(song) => {
                                    let song_id = song.id.clone();
                                    let out = outgoing.clone();
                                    let wk = wake.clone();
                                    cadenza_core::song_about::load(&innertube, &song, move |about| {
                                        if out.send(Reply::SongAbout { song_id: song_id.clone(), about }).is_ok() {
                                            wk();
                                        }
                                    })
                                    .await;
                                    None
                                }
                                Request::VideoStream { song, max_height } => {
                                    let song_id = song.id.clone();
                                    let cached = mv_cache.read().await.get(&song_id).cloned();
                                    let (stream, intro_offset) = if let Some((vid, off)) = cached {
                                        (innertube.video_stream(&vid, max_height).await.ok(), off)
                                    } else {
                                        match innertube.find_music_video_id(&song).await {
                                            Some(vid) => {
                                                let same_id = vid == song_id;
                                                let (s, off) = tokio::join!(
                                                    innertube.video_stream(&vid, max_height),
                                                    async {
                                                        if same_id {
                                                            0.0
                                                        } else {
                                                            fetch_mv_intro_offset(&innertube.http, &vid).await
                                                        }
                                                    }
                                                );
                                                let stream = s.ok();
                                                if stream.is_some() {
                                                    mv_cache.write().await.insert(song_id.clone(), (vid, off));
                                                }
                                                (stream, off)
                                            }
                                            None => (None, 0.0),
                                        }
                                    };
                                    Some(Reply::VideoStream { song_id, stream, intro_offset })
                                }
                                Request::Modules => Some(Reply::Modules(mods.read().await.clone())),
                                Request::ModuleAdd(link) => match modules::fetch(&innertube.http, &library.data_dir(), &link).await {
                                    Ok(module) => {
                                        let mut list = mods.write().await;
                                        let name = module.name.clone();
                                        for old in list.iter().filter(|m| m.id == module.id && m.dir != module.dir) {
                                            modules::remove_files(old);
                                        }
                                        list.retain(|m| m.id != module.id);
                                        list.push(module);
                                        let _ = modules::save(&library.data_dir(), &list);
                                        let _ = outgoing.send(Reply::Toast(format!("Added {name}.")));
                                        Some(Reply::Modules(list.clone()))
                                    }
                                    Err(message) => Some(Reply::Toast(message)),
                                },
                                Request::ModulePickFile => {
                                    let picked = crate::system::pick_file("Import a module", "Module archives", &["zip", "mochy", "json"]).await;
                                    if let Some(path) = picked {
                                        let data_dir = library.data_dir();
                                        let res = tokio::task::spawn_blocking(move || modules::install_file(&data_dir, &path))
                                            .await
                                            .unwrap_or_else(|_| Err("Couldn't read that module.".into()));
                                        match res {
                                            Ok(module) => {
                                                let mut list = mods.write().await;
                                                let name = module.name.clone();
                                                for old in list.iter().filter(|m| m.id == module.id && m.dir != module.dir) {
                                                    modules::remove_files(old);
                                                }
                                                list.retain(|m| m.id != module.id);
                                                list.push(module);
                                                let _ = modules::save(&library.data_dir(), &list);
                                                let _ = outgoing.send(Reply::Toast(format!("Added {name}.")));
                                                Some(Reply::Modules(list.clone()))
                                            }
                                            Err(message) => Some(Reply::Toast(message)),
                                        }
                                    } else {
                                        Some(Reply::Modules(mods.read().await.clone()))
                                    }
                                }
                                Request::ModuleSave(module) => {
                                    let mut list = mods.write().await;
                                    if let Some(slot) = list.iter_mut().find(|m| m.id == module.id) {
                                        *slot = module;
                                    }
                                    let _ = modules::save(&library.data_dir(), &list);
                                    Some(Reply::Modules(list.clone()))
                                }
                                Request::ModuleRemove(id) => {
                                    let mut list = mods.write().await;
                                    for removed in list.iter().filter(|m| m.id == id) {
                                        modules::remove_files(removed);
                                    }
                                    list.retain(|m| m.id != id);
                                    let _ = modules::save(&library.data_dir(), &list);
                                    Some(Reply::Modules(list.clone()))
                                }
                                Request::Profile(edit) => {
                                    let news = tokio::task::spawn_blocking(move || match edit {
                                        ProfileEdit::Create(name) => profiles::create(&name).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Rename { id, name } => profiles::rename(&id, &name).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Delete(id) => profiles::delete(&id).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Passcode { id, code } => profiles::set_passcode(&id, code.as_deref()).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Check { id, code } => ProfileNews::Checked { result: profiles::check(&id, &code), id },
                                    })
                                    .await
                                    .unwrap_or_else(|_| ProfileNews::Failed("Something went wrong with the profiles. Try again.".into()));
                                    Some(Reply::Profiles(news))
                                }
                                Request::CheckUpdate { previews, manual } => {
                                    let news = match updater::check_all(&innertube.http, env!("CARGO_PKG_VERSION"), previews).await {
                                        Ok(check) => UpdateNews::Checked {
                                            available: check.available,
                                            current: check.current_release,
                                            previous: check.previous_release,
                                            manual,
                                        },
                                        Err(message) => UpdateNews::CheckFailed { message, manual },
                                    };
                                    Some(Reply::Update(news))
                                }
                                Request::DownloadUpdate(release) => {
                                    // progress goes out every couple of percent so the settings card moves without flooding the ui
                                    let last = std::sync::atomic::AtomicU32::new(0);
                                    let (tx, wk) = (outgoing.clone(), wake.clone());
                                    let result = updater::download(&innertube.http, &release, |p| {
                                        let step = (p * 50.0) as u32;
                                        if last.swap(step, std::sync::atomic::Ordering::Relaxed) != step && tx.send(Reply::Update(UpdateNews::Progress(p))).is_ok() {
                                            wk();
                                        }
                                    })
                                    .await;
                                    Some(Reply::Update(match result {
                                        Ok(prepared) => UpdateNews::Ready(prepared),
                                        Err(message) => UpdateNews::Failed(message),
                                    }))
                                }
                                Request::ListenbrainzCheck(token) => {
                                    Some(Reply::Integration(IntegrationNews::ListenbrainzChecked(scrobble::listenbrainz_user(&innertube.http, &token).await)))
                                }
                                Request::ConnectPublish(payload) => {
                                    let s = library.get_settings().await;
                                    if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                                        let _ = cadenza_core::supabase::upsert_live_session(&innertube.http, &cfg, &payload).await;
                                    }
                                    None
                                }
                                Request::ConnectBroadcast(payload) => {
                                    let _ = connect_ws_tx.send(payload);
                                    None
                                }
                                Request::JamConnect { code } => {
                                    let s = library.get_settings().await;
                                    if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                                        // Auto-prune stale (>2h) abandoned Jam rows in background
                                        let http_prune = innertube.http.clone();
                                        let cfg_prune = cfg.clone();
                                        tokio::spawn(async move {
                                            let now_ms = std::time::SystemTime::now()
                                                .duration_since(std::time::UNIX_EPOCH)
                                                .map(|d| d.as_millis() as i64)
                                                .unwrap_or(0);
                                            if now_ms > cadenza_core::supabase::JAM_STALE_TIMEOUT_MS {
                                                let _ = cadenza_core::supabase::jam_prune_stale(
                                                    &http_prune,
                                                    &cfg_prune,
                                                    now_ms - cadenza_core::supabase::JAM_STALE_TIMEOUT_MS,
                                                )
                                                .await;
                                            }
                                        });
                                        let mut guard = jam_ws.lock().await;
                                        if let Some((_, _, old_handle)) = guard.take() {
                                            old_handle.abort();
                                        }
                                        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
                                        let code_bg = code.clone();
                                        let out_j = outgoing.clone();
                                        let wk_j = wake.clone();
                                        let handle = tokio::spawn(async move {
                                            loop {
                                                let code_cb = code_bg.clone();
                                                let out_cb = out_j.clone();
                                                let wk_cb = wk_j.clone();
                                                let _ = cadenza_core::supabase::run_realtime_jam(
                                                    &cfg,
                                                    &code_bg,
                                                    &mut rx,
                                                    move |payload| {
                                                        let kind = payload.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                                                        if kind == "jam_ended" {
                                                            if out_cb.send(Reply::JamRoom { code: code_cb.clone(), session: None, listener_count: None }).is_ok() {
                                                                wk_cb();
                                                            }
                                                        } else if kind == "jam_hello" || kind == "jam_bye" {
                                                            let did = payload.get("device_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                                            if out_cb.send(Reply::JamSignal { code: code_cb.clone(), kind: kind.to_string(), device_id: did }).is_ok() {
                                                                wk_cb();
                                                            }
                                                        } else {
                                                            let lc = payload.get("listener_count").and_then(|v| v.as_u64()).map(|n| n as usize);
                                                            if let Ok(sess) = serde_json::from_value::<cadenza_core::supabase::LiveSession>(payload) {
                                                                if out_cb.send(Reply::JamRoom { code: code_cb.clone(), session: Some(sess), listener_count: lc }).is_ok() {
                                                                    wk_cb();
                                                                }
                                                            }
                                                        }
                                                    },
                                                )
                                                .await;
                                                tokio::time::sleep(Duration::from_secs(2)).await;
                                            }
                                        });
                                        *guard = Some((code, tx, handle));
                                    }
                                    None
                                }
                                Request::JamDisconnect => {
                                    let mut guard = jam_ws.lock().await;
                                    if let Some((_, _, old_handle)) = guard.take() {
                                        old_handle.abort();
                                    }
                                    None
                                }
                                Request::JamDelete { code } => {
                                    let old_ws = {
                                        let mut guard = jam_ws.lock().await;
                                        if let Some((_, ref tx, _)) = *guard {
                                            let _ = tx.send(serde_json::json!({ "kind": "jam_ended" }));
                                        }
                                        guard.take()
                                    };
                                    let s = library.get_settings().await;
                                    let cfg_opt = crate::shell::settings_prefs::supabase_config(&s);
                                    let http_j = innertube.http.clone();
                                    tokio::spawn(async move {
                                        if let Some((_, _, handle)) = old_ws {
                                            tokio::time::sleep(Duration::from_millis(90)).await;
                                            handle.abort();
                                        }
                                        if let Some(cfg) = cfg_opt {
                                            let _ = cadenza_core::supabase::jam_delete_room(&http_j, &cfg, &code).await;
                                        }
                                    });
                                    None
                                }
                                Request::JamSignal { code, payload } => {
                                    let guard = jam_ws.lock().await;
                                    if let Some((ref active_code, ref tx, _)) = *guard {
                                        if active_code == &code {
                                            let _ = tx.send(payload);
                                        }
                                    }
                                    None
                                }
                                Request::JamPush { code, session, listener_count } => {
                                    if let Ok(mut val) = serde_json::to_value(&session) {
                                        if let serde_json::Value::Object(ref mut map) = val {
                                            map.insert("listener_count".to_string(), serde_json::json!(listener_count.max(1)));
                                        }
                                        let guard = jam_ws.lock().await;
                                        if let Some((ref active_code, ref tx, _)) = *guard {
                                            if active_code == &code {
                                                let _ = tx.send(val);
                                            }
                                        }
                                    }
                                    let s = library.get_settings().await;
                                    if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                                        let http_j = innertube.http.clone();
                                        tokio::spawn(async move {
                                            let _ = cadenza_core::supabase::jam_upsert_room(&http_j, &cfg, &code, &session).await;
                                        });
                                    }
                                    None
                                }
                                Request::JamPull { code } => {
                                    let s = library.get_settings().await;
                                    if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                                        let http_j = innertube.http.clone();
                                        let out_j = outgoing.clone();
                                        let wk_j = wake.clone();
                                        tokio::spawn(async move {
                                            if let Ok(session) = cadenza_core::supabase::jam_fetch_room(&http_j, &cfg, &code).await {
                                                let _ = out_j.send(Reply::JamRoom { code, session, listener_count: None });
                                                wk_j();
                                            }
                                        });
                                    }
                                    None
                                }
                                Request::McpRestart => {
                                    let current = library.get_settings().await;
                                    mcp_host.lock().await.stop();
                                    mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&current)).await;
                                    None
                                }
                            };
                            if let Some(reply) = reply {
                                if outgoing.send(reply).is_ok() {
                                    wake();
                                }
                            }
                        });
                    }
                });
            })
            .map_err(|e| format!("Couldn't start the background worker ({e})."))?;
        let discord = Discord::start_with_log(
            option_env!("DISCORD_CLIENT_ID").unwrap_or_default().to_string(),
            Arc::new(crate::diag::log),
        );
        Ok(Self {
            requests,
            discord,
            replies,
            library_replies,
            link_replies,
            mcp_commands,
        })
    }

    pub fn home(&self) {
        let _ = self.requests.send(Request::Home);
    }

    pub fn recommend(&self, hide_explicit: bool) {
        let _ = self.requests.send(Request::Recommend { hide_explicit });
    }

    // blur softens it after scaling, fit preserves full aspect without cropping for transparent wordmarks
    pub fn image(&self, key: String, url: String, width: u32, height: u32, blur: f32, fit: bool) {
        let _ = self.requests.send(Request::Image { key, url, width, height, blur, fit });
    }

    pub fn lyrics(&self, song: SongItem, pick: LyricsPick) {
        let _ = self.requests.send(Request::Lyrics(song, pick));
    }

    // asks every enabled source, for the source picker's list
    pub fn lyrics_scan(&self, song: SongItem) {
        let _ = self.requests.send(Request::LyricsScan(song));
    }

    pub fn set_lyrics_offset(&self, song_id: String, offset_ms: i32) {
        let _ = self.requests.send(Request::SetLyricsOffset { song_id, offset_ms });
    }

    pub fn canvas(&self, song: SongItem, high_quality: bool) {
        let _ = self.requests.send(Request::Canvas { song, high_quality });
    }

    pub fn collection_canvas(&self, key: String, title: String, artist: String, is_album: bool, first_song: Option<SongItem>, high_quality: bool) {
        let _ = self.requests.send(Request::CollectionCanvas { key, title, artist, is_album, first_song, high_quality });
    }

    // fresh skips the link youtube gave last time, for a retry after it stopped working
    pub fn stream(&self, song: &SongItem, high_quality: bool, fresh: bool) {
        let _ = self.requests.send(Request::Stream { song: song.clone(), high_quality, fresh });
    }

    pub fn recover(&self) {
        let _ = self.requests.send(Request::Recover);
    }

    pub fn modules(&self) {
        let _ = self.requests.send(Request::Modules);
    }

    pub fn module_add(&self, link: String) {
        let _ = self.requests.send(Request::ModuleAdd(link));
    }

    pub fn module_pick_file(&self) {
        let _ = self.requests.send(Request::ModulePickFile);
    }

    pub fn module_save(&self, module: Module) {
        let _ = self.requests.send(Request::ModuleSave(module));
    }

    pub fn module_remove(&self, id: String) {
        let _ = self.requests.send(Request::ModuleRemove(id));
    }

    pub fn more(&self, seed: &str, continuation: Option<String>) {
        let _ = self.requests.send(Request::More { seed: seed.to_string(), continuation });
    }

    pub fn collection(&self, id: CollectionId) {
        let _ = self.requests.send(Request::Collection(id));
    }

    pub fn next(&self, song_id: &str) {
        let _ = self.requests.send(Request::Next(song_id.to_string()));
    }

    pub fn library(&self) {
        let _ = self.requests.send(Request::Library);
    }

    pub fn set_playlist_cover(&self, playlist_id: String, cover: Option<String>) {
        let _ = self.requests.send(Request::SetPlaylistCover { playlist_id, cover });
    }

    pub fn save_from_device(&self, song: SongItem) {
        let _ = self.requests.send(Request::SaveFromDevice(song));
    }

    // a picture for a playlist that doesn't exist yet, cropped once the playlist is made
    pub fn pick_picture(&self) {
        let _ = self.requests.send(Request::PickPicture);
    }

    // asks for the list of speakers, which comes back as an outputs reply
    pub fn outputs(&self) {
        let _ = self.requests.send(Request::Outputs);
    }

    pub fn pick_playlist_cover(&self, playlist_id: String) {
        let _ = self.requests.send(Request::PickPlaylistCover { playlist_id });
    }

    pub fn playlist(&self, edit: PlaylistEdit) {
        let _ = self.requests.send(Request::Playlist(edit));
    }

    pub fn toggle_like(&self, song: SongItem) {
        let _ = self.requests.send(Request::ToggleLike(song));
    }

    // how long a finished song was really heard, for the stats here and on paired devices
    pub fn record_listen(&self, song: SongItem, started_ms: i64, listened_ms: i64) {
        let _ = self.requests.send(Request::RecordListen { song, started_ms, listened_ms });
    }

    pub fn record_play(&self, song: SongItem, at: i64) {
        let _ = self.requests.send(Request::RecordPlay { song, at });
    }

    // the song playing now, so a listen cut short by quitting is still counted at the next start
    pub fn checkpoint_listen(&self, song: SongItem, started_ms: i64, listened_ms: i64) {
        let _ = self.requests.send(Request::CheckpointListen(PendingListen { song, started_at: started_ms, listened_ms }));
    }

    pub fn save_session(&self, session: PlayerSession) {
        let _ = self.requests.send(Request::SaveSession(session));
    }

    pub fn update_settings(&self, settings: AppSettings) {
        let _ = self.requests.send(Request::UpdateSettings(settings));
    }

    pub fn storage_stats(&self) {
        let _ = self.requests.send(Request::StorageStats);
    }

    pub fn clear_cache(&self) {
        let _ = self.requests.send(Request::ClearCache);
    }

    pub fn export_user_data(&self) {
        let _ = self.requests.send(Request::ExportUserData);
    }

    pub fn import_user_data(&self) {
        let _ = self.requests.send(Request::ImportUserData);
    }

    pub fn pick_music_folder(&self) {
        let _ = self.requests.send(Request::PickMusicFolder);
    }

    pub fn pick_local_files(&self) {
        let _ = self.requests.send(Request::PickLocalFiles);
    }

    pub fn scan_os_local(&self) {
        let _ = self.requests.send(Request::ScanOsLocal);
    }

    pub fn local_tracks(&self) {
        let _ = self.requests.send(Request::LocalTracks);
    }

    pub fn remove_local_folder(&self, folder: String) {
        let _ = self.requests.send(Request::RemoveLocalFolder(folder));
    }

    pub fn remove_local_file(&self, file: String) {
        let _ = self.requests.send(Request::RemoveLocalFile(file));
    }

    pub fn rescan_local(&self) {
        let _ = self.requests.send(Request::RescanLocal);
    }

    pub fn link_state(&self) {
        let _ = self.requests.send(Request::LinkState);
    }

    pub fn link_open_pairing(&self) {
        let _ = self.requests.send(Request::LinkOpenPairing);
    }

    pub fn link_close_pairing(&self) {
        let _ = self.requests.send(Request::LinkClosePairing);
    }

    pub fn link_pair(&self, peer_id: Option<String>, address: Option<String>, code: String) {
        let _ = self.requests.send(Request::LinkPair { peer_id, address, code });
    }

    pub fn link_update_device(&self, id: String, patch: Value) {
        let _ = self.requests.send(Request::LinkUpdateDevice { id, patch });
    }

    pub fn link_unlink(&self, id: String) {
        let _ = self.requests.send(Request::LinkUnlink(id));
    }

    pub fn link_sync(&self, id: String) {
        let _ = self.requests.send(Request::LinkSync(id));
    }

    pub fn link_sync_profile(&self, id: String) {
        let _ = self.requests.send(Request::LinkSyncProfile(id));
    }

    pub fn link_remote_start(&self, id: String) {
        let _ = self.requests.send(Request::LinkRemoteStart(id));
    }

    pub fn link_remote_stop(&self) {
        let _ = self.requests.send(Request::LinkRemoteStop);
    }

    pub fn link_remote_watch(&self, open: bool) {
        let _ = self.requests.send(Request::LinkRemoteWatch(open));
    }

    pub fn link_remote_command(&self, action: &str, position: Option<f64>) {
        let _ = self.requests.send(Request::LinkRemoteCommand { action: action.to_string(), position, value: None });
    }

    // a button that says where it wants the phone to end up, like shuffle on or repeat off
    pub fn link_remote_set(&self, action: &str, value: Value) {
        let _ = self.requests.send(Request::LinkRemoteCommand { action: action.to_string(), position: None, value: Some(value) });
    }

    pub fn link_remote_queue(&self, action: &str, index: i64) {
        let _ = self.requests.send(Request::LinkRemoteQueue { action: action.to_string(), index });
    }

    pub fn link_remote_play(&self, songs: Vec<SongItem>, index: usize, position: f64, mode: &str, title: Option<String>) {
        let _ = self.requests.send(Request::LinkRemotePlay { songs, index, position, mode: mode.to_string(), title });
    }

    // what plays here goes over to a paired device, which this computer then steers
    pub fn link_hand_over(&self, id: String, songs: Vec<SongItem>, index: usize, position: f64) {
        let _ = self.requests.send(Request::LinkHandOver { id, songs, index, position });
    }

    pub fn link_update_player(&self, mirror: PlayerMirror) {
        let _ = self.requests.send(Request::LinkUpdatePlayer(mirror));
    }

    pub fn now_playing(&self, accounts: Accounts, listen: Listen) {
        let _ = self.requests.send(Request::NowPlaying(accounts, listen));
    }

    pub fn scrobble(&self, accounts: Accounts, listen: Listen) {
        let _ = self.requests.send(Request::Scrobble(accounts, listen));
    }

    pub fn lastfm_connect(&self, key: String, secret: String) {
        let _ = self.requests.send(Request::LastfmConnect { key, secret });
    }

    // none searches everything at once, a filter asks for one kind
    pub fn search(&self, query: &str, filter: Option<&str>, hide_explicit: bool) {
        let _ = self.requests.send(Request::Search { query: query.to_string(), filter: filter.map(str::to_string), hide_explicit });
    }

    pub fn search_more(&self, query: &str, filter: &str, token: &str, hide_explicit: bool) {
        let _ = self.requests.send(Request::SearchMore {
            query: query.to_string(),
            filter: filter.to_string(),
            token: token.to_string(),
            hide_explicit,
        });
    }

    pub fn search_suggestions(&self, query: &str, hide_explicit: bool) {
        let _ = self.requests.send(Request::SearchSuggestions { query: query.to_string(), hide_explicit });
    }

    pub fn moods(&self) {
        let _ = self.requests.send(Request::Moods);
    }

    pub fn category(&self, browse_id: &str, params: Option<&str>) {
        let _ = self.requests.send(Request::Category { browse_id: browse_id.to_string(), params: params.map(str::to_string) });
    }

    pub fn artist(&self, id: &str) {
        let _ = self.requests.send(Request::Artist(id.to_string()));
    }

    pub fn artist_editorial(&self, id: &str, name: &str) {
        let _ = self.requests.send(Request::ArtistEditorial { id: id.to_string(), name: name.to_string() });
    }

    pub fn artist_clip(&self, id: &str, url: &str, high_quality: bool) {
        let _ = self.requests.send(Request::ArtistClip { id: id.to_string(), url: url.to_string(), high_quality });
    }

    pub fn song_about(&self, song: SongItem) {
        let _ = self.requests.send(Request::SongAbout(song));
    }

    pub fn video_stream(&self, song: SongItem, max_height: u32) {
        let _ = self.requests.send(Request::VideoStream { song, max_height });
    }

    pub fn onboarding_artist_search(&self, query: String) {
        let _ = self.requests.send(Request::OnboardingArtistSearch(query));
    }

    pub fn artist_avatar(&self, song_id: String, artist_name: String) {
        let _ = self.requests.send(Request::ArtistAvatar { song_id, artist_name });
    }

    pub fn seed_taste(&self, genres: Vec<String>, artists: Vec<String>, hide_explicit: bool) {
        let _ = self.requests.send(Request::SeedTaste { genres, artists, hide_explicit });
    }

    pub fn profile(&self, edit: ProfileEdit) {
        let _ = self.requests.send(Request::Profile(edit));
    }

    pub fn check_update(&self, previews: bool, manual: bool) {
        let _ = self.requests.send(Request::CheckUpdate { previews, manual });
    }

    pub fn download_update(&self, release: Release) {
        let _ = self.requests.send(Request::DownloadUpdate(release));
    }

    pub fn connect_publish(&self, payload: serde_json::Value) {
        let _ = self.requests.send(Request::ConnectPublish(payload));
    }

    pub fn connect_broadcast(&self, payload: serde_json::Value) {
        let _ = self.requests.send(Request::ConnectBroadcast(payload));
    }

    pub fn jam_connect(&self, code: String) {
        let _ = self.requests.send(Request::JamConnect { code });
    }

    pub fn jam_disconnect(&self) {
        let _ = self.requests.send(Request::JamDisconnect);
    }

    pub fn jam_delete(&self, code: String) {
        let _ = self.requests.send(Request::JamDelete { code });
    }

    pub fn jam_signal(&self, code: String, payload: serde_json::Value) {
        let _ = self.requests.send(Request::JamSignal { code, payload });
    }

    pub fn jam_push(&self, code: String, session: cadenza_core::supabase::LiveSession, listener_count: usize) {
        let _ = self.requests.send(Request::JamPush { code, session, listener_count });
    }

    pub fn jam_pull(&self, code: String) {
        let _ = self.requests.send(Request::JamPull { code });
    }

    pub fn listenbrainz_check(&self, token: String) {
        let _ = self.requests.send(Request::ListenbrainzCheck(token));
    }

    // discord's status lives on its own thread, these only pass a wish along
    pub fn presence(&self, activity: Option<Activity>) {
        self.discord.set(activity);
    }

    pub fn discord_client(&self, id: String) {
        self.discord.set_client_id(id);
    }

    pub fn discord_status(&self) -> DiscordStatus {
        self.discord.status()
    }

    pub fn discord_user(&self) -> Option<cadenza_core::integrations::discord::DiscordUser> {
        self.discord.user()
    }

    pub fn discord_authorize(&self, client_id: String) {
        let _ = self.requests.send(Request::DiscordAuthorize(client_id));
    }

    pub fn discord_authorize_cancel(&self) {
        let _ = self.requests.send(Request::DiscordAuthorizeCancel);
    }

    pub fn spotify_authorize(&self, client_id: String) {
        let _ = self.requests.send(Request::SpotifyAuthorize(client_id));
    }

    pub fn spotify_authorize_cancel(&self) {
        let _ = self.requests.send(Request::SpotifyAuthorizeCancel);
    }

    pub fn spotify_fetch_playlists(&self, client_id: String, access_token: String, refresh_token: Option<String>, expires_at: i64) {
        let _ = self.requests.send(Request::SpotifyFetchPlaylists { client_id, access_token, refresh_token, expires_at });
    }

    pub fn spotify_import_url(
        &self,
        url: String,
        client_id: String,
        access_token: Option<String>,
        refresh_token: Option<String>,
        expires_at: i64,
        play_single: bool,
    ) {
        let _ = self.requests.send(Request::SpotifyImportUrl { url, client_id, access_token, refresh_token, expires_at, play_single });
    }

    pub fn spotify_import_file(&self) {
        let _ = self.requests.send(Request::SpotifyImportFile);
    }

    pub fn spotify_import_playlist(
        &self,
        playlist_id: String,
        name: String,
        client_id: String,
        access_token: String,
        refresh_token: Option<String>,
        expires_at: i64,
    ) {
        let _ = self.requests.send(Request::SpotifyImportPlaylist { playlist_id, name, client_id, access_token, refresh_token, expires_at });
    }

    pub fn spotify_import_liked(&self, client_id: String, access_token: String, refresh_token: Option<String>, expires_at: i64) {
        let _ = self.requests.send(Request::SpotifyImportLiked { client_id, access_token, refresh_token, expires_at });
    }

    pub fn spotify_import_cancel(&self) {
        let _ = self.requests.send(Request::SpotifyImportCancel);
    }

    pub fn google_authorize(&self, url: String, anon_key: String) {
        let _ = self.requests.send(Request::GoogleAuthorize { url, anon_key });
    }

    pub fn google_authorize_cancel(&self) {
        let _ = self.requests.send(Request::GoogleAuthorizeCancel);
    }

    pub fn delete_telemetry(&self, url: String, anon_key: String, userid: String) {
        let _ = self.requests.send(Request::DeleteTelemetry { url, anon_key, userid });
    }

    pub fn resolve_guest_id(&self, url: String, anon_key: String, install_uuid: String) {
        let _ = self.requests.send(Request::ResolveGuestId { url, anon_key, install_uuid });
    }

    pub fn sign_in_provider(&self, url: String, anon_key: String, provider: &'static str, provider_user_id: String) {
        let _ = self.requests.send(Request::SignInProvider { url, anon_key, provider, provider_user_id });
    }

    pub fn bind_provider(&self, url: String, anon_key: String, userid: String, provider: &'static str, provider_user_id: String) {
        let _ = self.requests.send(Request::BindProvider { url, anon_key, userid, provider, provider_user_id });
    }

    #[allow(dead_code)]
    pub fn resolve_account_id(
        &self,
        url: String,
        anon_key: String,
        discord_id: Option<String>,
        google_id: Option<String>,
        newly_bound: Option<&'static str>,
    ) {
        let _ = self.requests.send(Request::ResolveAccountId { url, anon_key, discord_id, google_id, newly_bound });
    }

    pub fn unbind_provider(&self, url: String, anon_key: String, userid: String, provider: String) {
        let _ = self.requests.send(Request::UnbindProvider { url, anon_key, userid, provider });
    }

    pub fn sync_account_library(&self, url: String, anon_key: String, prev_userid: Option<String>, userid: String) {
        let _ = self.requests.send(Request::SyncAccountLibrary { url, anon_key, prev_userid, userid });
    }

    pub fn switch_to_guest_library(&self, prev_userid: String) {
        let _ = self.requests.send(Request::SwitchToGuestLibrary { prev_userid });
    }

    pub fn local_recommend(&self) {
        let _ = self.requests.send(Request::LocalRecommend);
    }

    // everything that's landed since the last frame
    pub fn replies(&self) -> mpsc::TryIter<'_, Reply> {
        self.replies.try_iter()
    }

    pub fn library_replies(&self) -> mpsc::TryIter<'_, LibraryReply> {
        self.library_replies.try_iter()
    }

    pub fn link_replies(&self) -> mpsc::TryIter<'_, LinkReply> {
        self.link_replies.try_iter()
    }

    pub fn mcp_commands(&self) -> mpsc::TryIter<'_, crate::mcp::McpCommand> {
        self.mcp_commands.try_iter()
    }

    pub fn mcp_restart(&self) {
        let _ = self.requests.send(Request::McpRestart);
    }

    pub fn download_song(&self, song: SongItem, high_quality: bool) {
        let _ = self.requests.send(Request::DownloadSong { song, high_quality });
    }

    pub fn download_playlist(&self, songs: Vec<SongItem>, name: String, high_quality: bool) {
        let _ = self.requests.send(Request::DownloadPlaylist { songs, name, high_quality });
    }

    pub fn remove_playlist_downloads(&self, songs: Vec<SongItem>, name: String) {
        let _ = self.requests.send(Request::RemovePlaylistDownloads { songs, name });
    }

    pub fn downloaded_ids(&self) {
        let _ = self.requests.send(Request::DownloadedIds);
    }

    pub fn import_playlist_link(&self, url: String) {
        let _ = self.requests.send(Request::ImportPlaylistLink { url });
    }

    pub fn save_album_to_playlists(&self, browse_id: String, title: String) {
        let _ = self.requests.send(Request::SaveAlbumToPlaylists { browse_id, title });
    }

    pub fn upgrade_lossless(&self, song: SongItem) {
        let _ = self.requests.send(Request::UpgradeLossless { song });
    }

    pub fn submit_lossless_token(&self, token: String) {
        let _ = self.requests.send(Request::LosslessToken { token });
    }
}

// last.fm sign in trades a token approved in the browser for a session, waiting up to three minutes for the approval
async fn lastfm_sign_in(http: &reqwest::Client, key: &str, secret: &str) -> IntegrationNews {
    if key.trim().is_empty() || secret.trim().is_empty() {
        return IntegrationNews::LastfmFailed("Add a Last.fm API key and secret first.".into());
    }
    let token = match scrobble::lastfm_token(http, key, secret).await {
        Ok(t) => t,
        Err(e) => return IntegrationNews::LastfmFailed(format!("Last.fm said: {e}")),
    };
    if !cadenza_core::integrations::open_in_browser(&scrobble::lastfm_approve_url(key, &token)) {
        return IntegrationNews::LastfmFailed("Couldn't open your browser for Last.fm.".into());
    }
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if let Some((user, session)) = scrobble::lastfm_session(http, key, secret, &token).await {
            return IntegrationNews::LastfmSignedIn { user, session };
        }
    }
    IntegrationNews::LastfmFailed("Last.fm wasn't approved in time. Try connecting again.".into())
}

// opens Discord's browser OAuth screen, receives the implicit token on 127.0.0.1:48271/callback, and fetches full profile + Nitro banner
// returns None when superseded or cancelled by the user so stale errors never surface
async fn discord_oauth_sign_in(
    http: &reqwest::Client,
    client_id: &str,
    cancel_slot: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
) -> Option<IntegrationNews> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let cid = client_id.trim();
    if cid.is_empty() {
        return Some(IntegrationNews::DiscordAuthorized(Err("Add a Discord Application ID first.".into())));
    }

    // cancel any previously dangling login listener (e.g. if the user closed the browser tab) so we never get stuck
    if let Some(old) = cancel_slot.lock().await.take() {
        let _ = old.send(());
        tokio::time::sleep(Duration::from_millis(45)).await;
    }

    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    *cancel_slot.lock().await = Some(cancel_tx);

    // 1. Try authorizing directly inside the running Discord desktop app via local IPC (no browser!)
    #[cfg(not(target_os = "android"))]
    {
        let cid_owned = cid.to_string();
        let ipc_task = tokio::task::spawn_blocking(move || {
            cadenza_core::integrations::discord::authorize_in_discord_app(&cid_owned)
        });
        tokio::pin!(ipc_task);
        let ipc_res = tokio::select! {
            _ = &mut cancel_rx => {
                let _ = cancel_slot.lock().await.take();
                return None;
            }
            res = &mut ipc_task => res.ok(),
        };
        match ipc_res {
            Some(cadenza_core::integrations::discord::DesktopAuthResult::Authorized(user)) => {
                let _ = cancel_slot.lock().await.take();
                cadenza_core::integrations::bring_to_front();
                return Some(IntegrationNews::DiscordAuthorized(Ok(user)));
            }
            Some(cadenza_core::integrations::discord::DesktopAuthResult::Denied) => {
                let _ = cancel_slot.lock().await.take();
                cadenza_core::integrations::bring_to_front();
                return Some(IntegrationNews::DiscordAuthorized(Err("Discord authorization was cancelled.".into())));
            }
            _ => {}
        }
    }

    let addr = format!("127.0.0.1:{}", cadenza_core::integrations::discord::OAUTH_PORT);
    let mut listener = None;
    for _ in 0..8 {
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    let Some(listener) = listener else {
        let _ = cancel_slot.lock().await.take();
        return Some(IntegrationNews::DiscordAuthorized(Err(
            "Couldn't open the local Discord login callback port. Try again in a moment.".into(),
        )));
    };

    let auth_url = cadenza_core::integrations::discord::authorize_url(cid);
    if !cadenza_core::integrations::open_in_browser(&auth_url) {
        let _ = cancel_slot.lock().await.take();
        return Some(IntegrationNews::DiscordAuthorized(Err(
            "Couldn't open your browser for Discord authorization.".into(),
        )));
    }

    let callback_html = oauth_callback_html("Discord", false);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    let token: Option<Result<String, String>> = loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remain.is_zero() {
            break Some(Err("Discord authorization timed out. Try again.".into()));
        }
        let accepted = tokio::select! {
            _ = &mut cancel_rx => {
                // silently cancelled or replaced by a fresh login attempt
                break None;
            }
            res = tokio::time::timeout(remain, listener.accept()) => res,
        };
        let Ok(Ok((mut stream, _))) = accepted else {
            break Some(Err("Discord authorization timed out. Try again.".into()));
        };
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            // ignore speculative empty TCP preconnects from Brave/Chrome
            continue;
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
        if path.starts_with("/favicon") {
            let reply = "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            continue;
        }
        if path.starts_with("/token") {
            let reply = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            cadenza_core::integrations::bring_to_front();
            if let Some(q) = path.split_once('?').map(|(_, q)| q) {
                if let Some(tok) = q.split('&').find_map(|pair| pair.strip_prefix("access_token=")).filter(|s| !s.is_empty()) {
                    break Some(Ok(percent_decode_simple(tok)));
                }
            }
            break Some(Err("Discord authorization was cancelled.".into()));
        } else {
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                callback_html.len(),
                callback_html
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    };

    drop(listener);
    let _ = cancel_slot.lock().await.take();

    match token {
        None => None,
        Some(Ok(tok)) => Some(IntegrationNews::DiscordAuthorized(
            cadenza_core::integrations::discord::fetch_me(http, &tok).await,
        )),
        Some(Err(e)) => Some(IntegrationNews::DiscordAuthorized(Err(e))),
    }
}

// Compact, minimal browser callback page for Google & Discord sign-in
fn oauth_callback_html(provider: &str, instant_done: bool) -> String {
    let return_url = "cadenza://callback";
    let is_android = cfg!(target_os = "android");
    let initial_title = if instant_done {
        format!("{provider} connected")
    } else {
        "Connecting…".to_string()
    };
    let initial_sub = if instant_done {
        if is_android {
            "Returning to Cadenza…".to_string()
        } else {
            "You can close this tab and return to Cadenza.".to_string()
        }
    } else {
        format!("Finishing {provider} sign-in.")
    };
    let btn_label = if is_android { "Return to Cadenza" } else { "Close tab" };
    let script = if instant_done {
        if is_android {
            format!(
                r#"<script>
const u='{return_url}';
const c=document.getElementById('c');
c.href=u;
setTimeout(()=>{{window.location.replace(u);}},180);
</script>"#
            )
        } else {
            r#"<script>document.getElementById('c').onclick=(e)=>{e.preventDefault();window.close();};setTimeout(()=>{window.close();},180);</script>"#.to_string()
        }
    } else if is_android {
        format!(
            r#"<script>
const u='{return_url}';
const p=new URLSearchParams(location.hash.slice(1));const tok=p.get('access_token');
const t=document.getElementById('t'),s=document.getElementById('s'),dot=document.getElementById('d'),c=document.getElementById('c');
c.href=u;
if(tok){{fetch('/token?access_token='+encodeURIComponent(tok)).then(()=>{{t.textContent='{provider} connected';s.textContent='Returning to Cadenza…';dot.className='dot ok';setTimeout(()=>{{window.location.replace(u);}},180);}});}}
else{{fetch('/token?error=denied').then(()=>{{t.textContent='Sign-in cancelled';s.textContent='Tap below to go back to Cadenza.';dot.className='dot err';setTimeout(()=>{{window.location.replace(u);}},300);}});}}
</script>"#
        )
    } else {
        format!(
            r#"<script>
const p=new URLSearchParams(location.hash.slice(1));const tok=p.get('access_token');
const t=document.getElementById('t'),s=document.getElementById('s'),dot=document.getElementById('d');
document.getElementById('c').onclick=(e)=>{{e.preventDefault();window.close();}};
if(tok){{fetch('/token?access_token='+encodeURIComponent(tok)).then(()=>{{t.textContent='{provider} connected';s.textContent='Returning to Cadenza…';dot.className='dot ok';setTimeout(()=>{{window.close();}},160);}});}}
else{{fetch('/token?error=denied').then(()=>{{t.textContent='Sign-in cancelled';s.textContent='Returning to Cadenza…';dot.className='dot err';setTimeout(()=>{{window.close();}},240);}});}}
</script>"#
        )
    };
    let dot_cls = if instant_done { "dot ok" } else { "dot" };

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Cadenza · {provider}</title>
<style>
  *{{box-sizing:border-box}}
  html,body{{margin:0;height:100%;background:#0c0e13;color:#f4f6fb;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Inter,system-ui,sans-serif}}
  body{{display:flex;align-items:center;justify-content:center;padding:20px}}
  .card{{width:100%;max-width:340px;padding:24px 26px;border-radius:14px;background:#13161e;border:1px solid rgba(255,255,255,.08)}}
  .brand{{display:flex;align-items:center;gap:8px;margin-bottom:16px;color:rgba(244,246,251,.55);font-size:12.5px;font-weight:600}}
  .brand svg{{width:18px;height:18px;color:#f4f6fb}}
  .dot{{width:7px;height:7px;border-radius:50%;background:rgba(255,255,255,.28);margin-left:auto}}
  .dot.ok{{background:#34d399}}
  .dot.err{{background:#f87171}}
  h1{{margin:0 0 6px;font-size:17px;font-weight:650;letter-spacing:-.015em;color:#f4f6fb}}
  p{{margin:0 0 18px;font-size:13px;line-height:1.5;color:rgba(244,246,251,.58)}}
  a.btn{{display:inline-block;text-decoration:none;cursor:pointer;padding:9px 16px;border-radius:9px;font-size:13px;font-weight:600;
    background:#f4f6fb;color:#0c0e13;border:1px solid rgba(255,255,255,.12);transition:opacity .12s}}
  a.btn:hover{{opacity:.9}}
</style>
</head>
<body>
  <div class="card">
    <div class="brand">
      <svg viewBox="0 0 24 24" fill="none"><path d="M12 3.25A8.75 8.75 0 1 0 20.75 12" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/><path d="M8.5 9.6v4.8M12 7.2v9.6M15.5 10.6v2.8" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg>
      <span>Cadenza</span>
      <span id="d" class="{dot_cls}"></span>
    </div>
    <h1 id="t">{initial_title}</h1>
    <p id="s">{initial_sub}</p>
    <a id="c" class="btn" href="#">{btn_label}</a>
  </div>
  {script}
</body>
</html>"##
    )
}

async fn spotify_oauth_sign_in(
    http: &reqwest::Client,
    client_id: &str,
    cancel_slot: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
) -> Option<IntegrationNews> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let cid = client_id.trim();
    if cid.is_empty() {
        return Some(IntegrationNews::SpotifyAuthorized(Err(
            "Enter a Spotify Client ID first (from developer.spotify.com).".into(),
        )));
    }

    if let Some(old) = cancel_slot.lock().await.take() {
        let _ = old.send(());
        tokio::time::sleep(Duration::from_millis(45)).await;
    }
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    *cancel_slot.lock().await = Some(cancel_tx);

    let addr = format!("127.0.0.1:{}", cadenza_core::integrations::spotify::OAUTH_PORT);
    let mut listener = None;
    for _ in 0..8 {
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    let Some(listener) = listener else {
        let _ = cancel_slot.lock().await.take();
        return Some(IntegrationNews::SpotifyAuthorized(Err(
            "Couldn't open the local Spotify sign-in port. Try again.".into(),
        )));
    };

    let (verifier, challenge) = cadenza_core::integrations::spotify::generate_pkce();
    let auth_url = cadenza_core::integrations::spotify::authorize_url(cid, &challenge);
    if !cadenza_core::integrations::open_in_browser(&auth_url) {
        let _ = cancel_slot.lock().await.take();
        return Some(IntegrationNews::SpotifyAuthorized(Err(
            "Couldn't open your browser for Spotify sign-in.".into(),
        )));
    }

    let done_html = oauth_callback_html("Spotify", true);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    let code_res: Option<Result<String, String>> = loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remain.is_zero() {
            break Some(Err("Spotify sign-in timed out. Try again.".into()));
        }
        let accepted = tokio::select! {
            _ = &mut cancel_rx => break None,
            res = tokio::time::timeout(remain, listener.accept()) => res,
        };
        let Ok(Ok((mut stream, _))) = accepted else {
            break Some(Err("Spotify sign-in timed out. Try again.".into()));
        };
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
        if path.starts_with("/callback") {
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                done_html.len(),
                done_html
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            if let Some(code) = path
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|pair| pair.strip_prefix("code=")))
                .filter(|s| !s.is_empty())
            {
                break Some(Ok(percent_decode_simple(code)));
            }
            break Some(Err("Spotify sign-in was cancelled.".into()));
        } else {
            let reply = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    };

    drop(listener);
    let _ = cancel_slot.lock().await.take();

    let code = match code_res {
        None => return None,
        Some(Ok(c)) => c,
        Some(Err(e)) => return Some(IntegrationNews::SpotifyAuthorized(Err(e))),
    };

    match cadenza_core::integrations::spotify::exchange_code(http, cid, &code, &verifier).await {
        Ok(tokens) => match cadenza_core::integrations::spotify::fetch_me(http, &tokens.access_token).await {
            Ok(user) => Some(IntegrationNews::SpotifyAuthorized(Ok((user, tokens)))),
            Err(e) => Some(IntegrationNews::SpotifyAuthorized(Err(e))),
        },
        Err(e) => Some(IntegrationNews::SpotifyAuthorized(Err(e))),
    }
}

async fn ensure_spotify_token(
    http: &reqwest::Client,
    client_id: &str,
    access_token: &str,
    refresh_token: Option<&str>,
    expires_at: i64,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    if !access_token.trim().is_empty() && (expires_at == 0 || now < expires_at) {
        return Ok(access_token.to_string());
    }
    let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err("Spotify session expired. Please reconnect Spotify.".into());
    };
    let fresh = cadenza_core::integrations::spotify::refresh_access_token(http, client_id, rt).await?;
    let tok = fresh.access_token.clone();
    if outgoing.send(Reply::Integration(IntegrationNews::SpotifyRefreshed(fresh))).is_ok() {
        wake();
    }
    Ok(tok)
}

#[allow(clippy::too_many_arguments)]
async fn run_spotify_import(
    innertube: &Arc<InnerTube>,
    library: &Library,
    lib_outgoing: &mpsc::Sender<LibraryReply>,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
    cancel: &std::sync::atomic::AtomicBool,
    label: String,
    description: Option<String>,
    cover_url: Option<String>,
    tracks: Vec<cadenza_core::integrations::spotify::SpotifyTrack>,
    is_liked: bool,
    play_single: bool,
) {
    let total = tracks.len();
    if total == 0 {
        if outgoing
            .send(Reply::Integration(IntegrationNews::SpotifyImportFailed(
                "No tracks found to import.".into(),
            )))
            .is_ok()
        {
            wake();
        }
        return;
    }
    let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportProgress {
        label: label.clone(),
        done: 0,
        total,
    }));
    wake();

    let mut matched: Vec<SongItem> = Vec::with_capacity(total);
    let mut done = 0usize;

    // Match in small parallel batches of 4 so playlists import quickly without triggering rate limits
    for chunk in tracks.chunks(4) {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportFailed(
                "Spotify import cancelled.".into(),
            )));
            wake();
            return;
        }
        let mut set = tokio::task::JoinSet::new();
        for (idx, tr) in chunk.iter().cloned().enumerate() {
            let it = innertube.clone();
            set.spawn(async move { (idx, cadenza_core::integrations::spotify::match_track(&it, &tr).await) });
        }
        let mut batch: Vec<(usize, Option<SongItem>)> = Vec::with_capacity(chunk.len());
        while let Some(Ok(item)) = set.join_next().await {
            batch.push(item);
        }
        batch.sort_by_key(|(idx, _)| *idx);
        for (_, found) in batch {
            done += 1;
            if let Some(song) = found {
                if !matched.iter().any(|s| s.id == song.id) {
                    matched.push(song);
                }
            }
        }
        let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportProgress {
            label: label.clone(),
            done,
            total,
        }));
        wake();
    }

    if matched.is_empty() {
        let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportFailed(
            "Couldn't match any tracks from that Spotify import.".into(),
        )));
        wake();
        return;
    }

    if !play_single {
        if is_liked {
            let snap = library.snapshot().await;
            let already: std::collections::HashSet<String> = snap.liked_ids.into_iter().collect();
            let s = library.get_settings().await;
            let uid = crate::shell::settings_prefs::registered_id(&s);
            let sb_cfg = crate::shell::settings_prefs::supabase_config(&s);
            for song in &matched {
                if !already.contains(&song.id) {
                    library.toggle_like(song.clone()).await;
                    if !uid.is_empty() {
                        if let Some(cfg) = sb_cfg.clone() {
                            let http = innertube.http.clone();
                            let u = uid.clone();
                            let sc = song.clone();
                            tokio::spawn(async move {
                                let _ = cadenza_core::supabase::sync_cloud_like(&http, &cfg, &u, &sc, true).await;
                            });
                        }
                    }
                }
            }
            if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                wake();
            }
        } else {
            let pid = cadenza_core::library::new_playlist_id();
            library.create_playlist(pid.clone(), label.clone(), description, None).await;
            library.add_all_to_playlist(matched.clone(), &pid).await;
            // Apply the Spotify playlist cover image if available; otherwise default to Cadenza's Backdrop cover
            let saved_cover = if let Some(url) = cover_url.as_deref().filter(|u| u.starts_with("http")) {
                download_and_save_cover(&innertube.http, &library.covers_dir(), &pid, url).await
            } else {
                None
            };
            library.set_playlist_cover(&pid, Some(saved_cover.unwrap_or_else(|| "bd".to_string()))).await;
            if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                wake();
            }
            let s = library.get_settings().await;
            let uid = crate::shell::settings_prefs::registered_id(&s);
            if !uid.is_empty() {
                if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
                    if let Some(cp) = library.export_cloud_playlist(&uid, &pid).await {
                        let http = innertube.http.clone();
                        tokio::spawn(async move {
                            if let Err(e) = cadenza_core::supabase::upsert_cloud_playlist(&http, &cfg, &cp).await {
                                crate::diag::log(&format!("[cloud] spotify playlist sync {}: {e}", cp.id));
                            }
                        });
                    }
                }
            }
        }
    }

    let _ = outgoing.send(Reply::Integration(IntegrationNews::SpotifyImportDone {
        label,
        matched: matched.len(),
        total,
        songs: matched,
        is_liked,
        play_single,
    }));
    wake();
}

// Downloads a remote cover image (e.g. Spotify playlist artwork) and saves it cropped to 720x720 in playlist_covers
async fn download_and_save_cover(http: &reqwest::Client, covers_dir: &Path, playlist_id: &str, url: &str) -> Option<String> {
    let bytes = http
        .get(url)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .await
        .ok()?;
    let dir = covers_dir.to_path_buf();
    let pid = playlist_id.to_string();
    tokio::task::spawn_blocking(move || {
        let decoded = image::load_from_memory(&bytes).ok()?;
        let square = decoded
            .resize_to_fill(PICKED_COVER_SIZE, PICKED_COVER_SIZE, image::imageops::FilterType::Lanczos3)
            .to_rgb8();
        std::fs::create_dir_all(&dir).ok()?;
        let safe_id: String = pid
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect();
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let dest = dir.join(format!("img.{safe_id}.{stamp}.jpg"));
        let mut out = std::fs::File::create(&dest).ok()?;
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, PICKED_COVER_QUALITY);
        encoder.encode_image(&square).ok()?;
        Some(dest.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

fn percent_decode_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b as char);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

async fn save_album_to_playlists(
    innertube: Arc<InnerTube>,
    library: Arc<Library>,
    lib_outgoing: mpsc::Sender<LibraryReply>,
    outgoing: mpsc::Sender<Reply>,
    wake: Wake,
    browse_id: String,
    title: String,
) {
    let snap = library.snapshot().await;
    if snap.playlists.iter().any(|p| p.name.trim().eq_ignore_ascii_case(title.trim())) {
        let _ = outgoing.send(Reply::Toast(format!("\u{201c}{title}\u{201d} is already in your Playlists.")));
        wake();
        return;
    }
    match innertube.album(&browse_id).await {
        Ok(page) if !page.songs.is_empty() => {
            let name = if page.album.title.trim().is_empty() {
                title.clone()
            } else {
                page.album.title.clone()
            };
            let cover = (!page.album.thumbnail.trim().is_empty()).then_some(page.album.thumbnail.clone());
            let count = page.songs.len();
            create_imported_playlist(
                &innertube,
                &library,
                &lib_outgoing,
                &outgoing,
                &wake,
                name.clone(),
                Some("Saved from Artist Album".to_string()),
                cover,
                page.songs,
                format!("Saved \u{201c}{name}\u{201d} ({count} tracks) to Playlists."),
            )
            .await;
        }
        _ => {
            let _ = outgoing.send(Reply::Toast(format!("Couldn't save \u{201c}{title}\u{201d} right now.")));
            wake();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn create_imported_playlist(
    innertube: &Arc<InnerTube>,
    library: &Library,
    lib_outgoing: &mpsc::Sender<LibraryReply>,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
    name: String,
    description: Option<String>,
    cover_url: Option<String>,
    songs: Vec<SongItem>,
    toast_msg: String,
) {
    let pid = cadenza_core::library::new_playlist_id();
    library.create_playlist(pid.clone(), name, description, None).await;
    if !songs.is_empty() {
        library.add_all_to_playlist(songs, &pid).await;
    }
    let saved_cover = if let Some(url) = cover_url.as_deref().filter(|u| u.starts_with("http")) {
        download_and_save_cover(&innertube.http, &library.covers_dir(), &pid, url).await
    } else {
        None
    };
    library.set_playlist_cover(&pid, Some(saved_cover.unwrap_or_else(|| "bd".to_string()))).await;
    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
        wake();
    }
    let s = library.get_settings().await;
    let uid = crate::shell::settings_prefs::registered_id(&s);
    if !uid.is_empty() {
        if let Some(cfg) = crate::shell::settings_prefs::supabase_config(&s) {
            if let Some(cp) = library.export_cloud_playlist(&uid, &pid).await {
                let http = innertube.http.clone();
                tokio::spawn(async move {
                    if let Err(e) = cadenza_core::supabase::upsert_cloud_playlist(&http, &cfg, &cp).await {
                        crate::diag::log(&format!("[cloud] imported playlist sync {}: {e}", cp.id));
                    }
                });
            }
        }
    }
    let _ = outgoing.send(Reply::Toast(toast_msg));
    wake();
}

async fn import_shared_playlist_link(
    innertube: Arc<InnerTube>,
    library: Arc<Library>,
    lib_outgoing: mpsc::Sender<LibraryReply>,
    outgoing: mpsc::Sender<Reply>,
    wake: Wake,
    raw_url: String,
) {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return;
    }

    // 1. Cadenza share links: https://cxshcolu.me/cadenza?pl=...&ids=... or cadenza://playlist?...
    if trimmed.starts_with("cadenza://") || trimmed.contains("cxshcolu.me/cadenza") || trimmed.contains("ids=") && trimmed.contains("pl=") {
        if let Ok(parsed) = reqwest::Url::parse(trimmed) {
            let mut pl_name = String::new();
            let mut raw_ids = String::new();
            for (k, v) in parsed.query_pairs() {
                match k.as_ref() {
                    "pl" | "name" | "title" => pl_name = v.into_owned(),
                    "ids" | "tracks" => raw_ids = v.into_owned(),
                    _ => {}
                }
            }
            let ids: Vec<String> = raw_ids
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(60)
                .collect();
            if !ids.is_empty() {
                let name = if pl_name.trim().is_empty() {
                    "Shared Playlist".to_string()
                } else {
                    pl_name.trim().to_string()
                };
                let mut songs: Vec<SongItem> = Vec::with_capacity(ids.len());
                for chunk in ids.chunks(4) {
                    let mut set = tokio::task::JoinSet::new();
                    for (idx, vid) in chunk.iter().cloned().enumerate() {
                        let it = innertube.clone();
                        set.spawn(async move {
                            let ep = WatchEndpoint { video_id: Some(vid.clone()), playlist_id: None, params: None, index: None };
                            if let Ok(next) = it.next(ep, None).await {
                                if let Some(found) = next.items.into_iter().find(|s| s.id == vid) {
                                    return (idx, Some(found));
                                }
                            }
                            if let Ok(res) = it.search(&vid, "songs").await {
                                if let Some(YTItem::Song(s)) = res.items.into_iter().find(|i| matches!(i, YTItem::Song(_))) {
                                    return (idx, Some(s));
                                }
                            }
                            (idx, None)
                        });
                    }
                    let mut batch: Vec<(usize, Option<SongItem>)> = Vec::new();
                    while let Some(Ok(item)) = set.join_next().await {
                        batch.push(item);
                    }
                    batch.sort_by_key(|(idx, _)| *idx);
                    for (_, s) in batch {
                        if let Some(song) = s {
                            if !songs.iter().any(|x| x.id == song.id) {
                                songs.push(song);
                            }
                        }
                    }
                }
                if songs.is_empty() {
                    let _ = outgoing.send(Reply::Toast("Couldn't resolve tracks from that Cadenza share link.".into()));
                    wake();
                } else {
                    let count = songs.len();
                    let cover = songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                    create_imported_playlist(
                        &innertube,
                        &library,
                        &lib_outgoing,
                        &outgoing,
                        &wake,
                        name.clone(),
                        Some("Imported from Cadenza share link".into()),
                        cover,
                        songs,
                        format!("Imported \u{201c}{name}\u{201d} ({count} tracks) to Library."),
                    )
                    .await;
                }
                return;
            }
        }
    }

    // 2. Spotify public playlist / album / track links
    if let Some(sp_link) = cadenza_core::integrations::spotify::parse_spotify_link(trimmed) {
        match cadenza_core::integrations::spotify::fetch_public_link(&innertube.http, &sp_link).await {
            Ok(col) => {
                let mut matched: Vec<SongItem> = Vec::with_capacity(col.tracks.len());
                for chunk in col.tracks.chunks(4) {
                    let mut set = tokio::task::JoinSet::new();
                    for (idx, tr) in chunk.iter().cloned().enumerate() {
                        let it = innertube.clone();
                        set.spawn(async move { (idx, cadenza_core::integrations::spotify::match_track(&it, &tr).await) });
                    }
                    let mut batch: Vec<(usize, Option<SongItem>)> = Vec::new();
                    while let Some(Ok(item)) = set.join_next().await {
                        batch.push(item);
                    }
                    batch.sort_by_key(|(idx, _)| *idx);
                    for (_, found) in batch {
                        if let Some(song) = found {
                            if !matched.iter().any(|x| x.id == song.id) {
                                matched.push(song);
                            }
                        }
                    }
                }
                if matched.is_empty() {
                    let _ = outgoing.send(Reply::Toast("Couldn't match tracks from that Spotify link.".into()));
                    wake();
                } else {
                    let count = matched.len();
                    let name = col.name;
                    create_imported_playlist(
                        &innertube,
                        &library,
                        &lib_outgoing,
                        &outgoing,
                        &wake,
                        name.clone(),
                        col.description.or_else(|| Some("Imported from Spotify".into())),
                        col.cover_url,
                        matched,
                        format!("Imported \u{201c}{name}\u{201d} ({count} tracks) from Spotify."),
                    )
                    .await;
                }
            }
            Err(e) => {
                let _ = outgoing.send(Reply::Toast(e));
                wake();
            }
        }
        return;
    }

    // 3. YouTube / YouTube Music playlist URLs (?list=...)
    if let Ok(parsed) = reqwest::Url::parse(trimmed) {
        let host = parsed.host_str().unwrap_or("").to_lowercase();
        if host.contains("youtube.com") || host.contains("youtu.be") {
            let list_id: Option<String> = parsed
                .query_pairs()
                .find_map(|(k, v)| (k == "list" && !v.trim().is_empty()).then(|| v.into_owned()));
            if let Some(list_id) = list_id {
                match innertube.playlist(&list_id).await {
                    Ok(page) if !page.songs.is_empty() => {
                        let name = if page.playlist.title.trim().is_empty() {
                            "YouTube Playlist".to_string()
                        } else {
                            page.playlist.title.clone()
                        };
                        let desc = page
                            .playlist
                            .author
                            .map(|a| format!("Imported from YouTube · {a}"))
                            .or_else(|| Some("Imported from YouTube".into()));
                        let count = page.songs.len();
                        create_imported_playlist(
                            &innertube,
                            &library,
                            &lib_outgoing,
                            &outgoing,
                            &wake,
                            name.clone(),
                            desc,
                            page.playlist.thumbnail,
                            page.songs,
                            format!("Imported \u{201c}{name}\u{201d} ({count} tracks) from YouTube."),
                        )
                        .await;
                    }
                    _ => {
                        let _ = outgoing.send(Reply::Toast("Couldn't load that YouTube playlist. Make sure it's public or unlisted.".into()));
                        wake();
                    }
                }
                return;
            }
        }

        // 4. Apple Music public playlists / albums (music.apple.com)
        if host.contains("music.apple.com") {
            match fetch_apple_music_public(&innertube.http, trimmed).await {
                Ok((name, cover_url, tracks)) => {
                    let mut matched: Vec<SongItem> = Vec::with_capacity(tracks.len());
                    for chunk in tracks.chunks(4) {
                        let mut set = tokio::task::JoinSet::new();
                        for (idx, tr) in chunk.iter().cloned().enumerate() {
                            let it = innertube.clone();
                            set.spawn(async move { (idx, cadenza_core::integrations::spotify::match_track(&it, &tr).await) });
                        }
                        let mut batch: Vec<(usize, Option<SongItem>)> = Vec::new();
                        while let Some(Ok(item)) = set.join_next().await {
                            batch.push(item);
                        }
                        batch.sort_by_key(|(idx, _)| *idx);
                        for (_, found) in batch {
                            if let Some(song) = found {
                                if !matched.iter().any(|x| x.id == song.id) {
                                    matched.push(song);
                                }
                            }
                        }
                    }
                    if matched.is_empty() {
                        let _ = outgoing.send(Reply::Toast("Couldn't match tracks from that Apple Music link.".into()));
                        wake();
                    } else {
                        let count = matched.len();
                        create_imported_playlist(
                            &innertube,
                            &library,
                            &lib_outgoing,
                            &outgoing,
                            &wake,
                            name.clone(),
                            Some("Imported from Apple Music".into()),
                            cover_url,
                            matched,
                            format!("Imported \u{201c}{name}\u{201d} ({count} tracks) from Apple Music."),
                        )
                        .await;
                    }
                }
                Err(e) => {
                    let _ = outgoing.send(Reply::Toast(e));
                    wake();
                }
            }
            return;
        }
    }

    let _ = outgoing.send(Reply::Toast(
        "Paste a YouTube, Spotify, Apple Music, or Cadenza playlist link.".into(),
    ));
    wake();
}

async fn fetch_apple_music_public(
    http: &reqwest::Client,
    url: &str,
) -> Result<(String, Option<String>, Vec<cadenza_core::integrations::spotify::SpotifyTrack>), String> {
    let resp = http
        .get(url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Apple Music ({e})."))?;
    if !resp.status().is_success() {
        return Err(format!("Apple Music returned HTTP {}.", resp.status().as_u16()));
    }
    let html = resp
        .text()
        .await
        .map_err(|_| "Couldn't read Apple Music page.".to_string())?;

    let mut title = extract_html_meta(&html, "og:title")
        .map(|t| t.split(" on Apple Music").next().unwrap_or(&t).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Apple Music Playlist".to_string());
    let cover = extract_html_meta(&html, "og:image");
    let mut tracks: Vec<cadenza_core::integrations::spotify::SpotifyTrack> = Vec::new();

    // Parse all <script type="application/ld+json"> blocks for MusicPlaylist / MusicAlbum tracklists
    let mut rest = html.as_str();
    while let Some(pos) = rest.find("application/ld+json") {
        rest = &rest[pos + 19..];
        let Some(gt) = rest.find('>') else { break };
        rest = &rest[gt + 1..];
        let Some(end) = rest.find("</script>") else { break };
        let json_str = rest[..end].trim();
        rest = &rest[end + 9..];
        if let Ok(val) = serde_json::from_str::<Value>(json_str) {
            if let Some(n) = val.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                title = n.to_string();
            }
            if let Some(arr) = val.get("track").and_then(Value::as_array) {
                for item in arr {
                    let Some(tname) = item.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                        continue;
                    };
                    let mut artists = Vec::new();
                    if let Some(by) = item.get("byArtist") {
                        if let Some(arr_a) = by.as_array() {
                            for a in arr_a {
                                if let Some(an) = a.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                                    artists.push(an.to_string());
                                }
                            }
                        } else if let Some(an) = by.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                            artists.push(an.to_string());
                        }
                    }
                    tracks.push(cadenza_core::integrations::spotify::SpotifyTrack {
                        title: html_unescape_basic(tname),
                        artists: artists.into_iter().map(|a| html_unescape_basic(&a)).collect(),
                        album: None,
                        duration_sec: None,
                    });
                }
            }
        }
    }

    // Fallback: parse Apple Music's embedded serialized-server-data JSON if LD+JSON had no tracks
    if tracks.is_empty() {
        let mut cursor = html.as_str();
        while let Some(idx) = cursor.find("\"trackName\":\"") {
            cursor = &cursor[idx + 13..];
            let Some(end_t) = cursor.find('"') else { break };
            let tname = cursor[..end_t].trim().to_string();
            let window = &cursor[..cursor.len().min(400)];
            let artist = window
                .find("\"artistName\":\"")
                .and_then(|ai| {
                    let sub = &window[ai + 14..];
                    sub.find('"').map(|ae| sub[..ae].trim().to_string())
                })
                .unwrap_or_default();
            if !tname.is_empty() && !tracks.iter().any(|t| t.title.eq_ignore_ascii_case(&tname)) {
                tracks.push(cadenza_core::integrations::spotify::SpotifyTrack {
                    title: html_unescape_basic(&tname),
                    artists: if artist.is_empty() { Vec::new() } else { vec![html_unescape_basic(&artist)] },
                    album: None,
                    duration_sec: None,
                });
            }
            if tracks.len() >= 60 {
                break;
            }
        }
    }

    if tracks.is_empty() {
        return Err("Couldn't find public tracks on that Apple Music link.".into());
    }
    tracks.truncate(60);
    Ok((html_unescape_basic(&title), cover, tracks))
}

fn extract_html_meta(html: &str, property: &str) -> Option<String> {
    let needle = format!("property=\"{property}\"");
    let pos = html.find(&needle)?;
    let slice = &html[pos..html.len().min(pos + 512)];
    let cpos = slice.find("content=\"")?;
    let val = &slice[cpos + 9..];
    let end = val.find('"')?;
    let out = val[..end].trim();
    (!out.is_empty()).then(|| out.to_string())
}

fn html_unescape_basic(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

async fn load_collection(innertube: &InnerTube, library: &Library, id: &CollectionId) -> Result<Collection, String> {
    let sorry = |_| "Couldn't open this. Check your connection and try again.".to_string();
    match id {
        CollectionId::Album(browse_id) => {
            let page = innertube.album(browse_id).await.map_err(sorry)?;
            let artists = page.album.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
            let subtitle = match (artists.is_empty(), page.album.year) {
                (false, Some(y)) => format!("{artists} · {y}"),
                (false, None) => artists,
                (true, Some(y)) => y.to_string(),
                (true, None) => "Album".into(),
            };
            Ok(Collection { title: page.album.title, subtitle, cover: Some(page.album.thumbnail), songs: page.songs })
        }
        CollectionId::Playlist(playlist_id) => {
            if playlist_id == LOCAL_LIKED_ID {
                library.reload().await;
                let snap = library.snapshot().await;
                let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let subtitle = song_count_label(snap.liked_songs.len());
                return Ok(Collection { title: "Liked songs".into(), subtitle, cover, songs: snap.liked_songs });
            }
            if playlist_id == LOCAL_DOWNLOADS_ID {
                let songs = tokio::task::spawn_blocking(crate::audio::disk_cache::list_downloaded_songs)
                    .await
                    .unwrap_or_default();
                let cover = songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let count = song_count_label(songs.len());
                let subtitle = format!("Available offline \u{b7} {count}");
                return Ok(Collection { title: "Downloaded music".into(), subtitle, cover, songs });
            }
            if let Some((title, cover_choice, description, songs)) = library.playlist_songs(playlist_id).await {
                let picked = cover_choice.filter(|c| local_image_path(c).is_some() || c.starts_with("http://") || c.starts_with("https://") || c.starts_with("link-playlist-art:"));
                let cover = picked.or_else(|| songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty()));
                // what it's about leads, the way the phone puts the description under the title
                let count = song_count_label(songs.len());
                let subtitle = match description {
                    Some(about) => format!("{about} \u{b7} {count}"),
                    None => count,
                };
                return Ok(Collection { title, subtitle, cover, songs });
            }
            let page = innertube.playlist(playlist_id).await.map_err(sorry)?;
            let subtitle = page.playlist.author.clone().or(page.playlist.song_count_text.clone()).unwrap_or_else(|| "Playlist".into());
            Ok(Collection { title: page.playlist.title, subtitle, cover: page.playlist.thumbnail, songs: page.songs })
        }
    }
}

fn song_count_label(count: usize) -> String {
    let words = match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    };
    crate::i18n::tr(words.into()).into_owned()
}

// asks the user for a picture, crops it to a 720px square in playlist_covers, and updates the library
async fn pick_and_save_cover(library: &Library, playlist_id: &str, out: &mpsc::Sender<LibraryReply>, wake: &Wake) {
    let Some(source) = crate::system::pick_file("Choose a playlist cover", "Pictures", &["png", "jpg", "jpeg", "webp"]).await else { return };
    let covers_dir = library.covers_dir();
    let pid = playlist_id.to_string();
    let saved = tokio::task::spawn_blocking(move || save_picked_cover(&covers_dir, &pid, &source))
        .await
        .unwrap_or_else(|_| Err("Couldn't save that picture. Try again.".into()));
    match saved {
        Ok(path) => {
            library.reload().await;
            library.set_playlist_cover(playlist_id, Some(path)).await;
            if out.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                wake();
            }
        }
        Err(message) => {
            if out.send(LibraryReply::CoverError(message)).is_ok() {
                wake();
            }
        }
    }
}

// sets a chosen cover, cropping and saving a picked picture first, and hands back what to tell the listener if the picture didn't work
async fn apply_cover(library: &Library, playlist_id: &str, pick: CoverPick) -> Option<String> {
    let cover = match pick {
        CoverPick::Style(key) => key,
        CoverPick::Picture(source) => {
            let (covers_dir, pid) = (library.covers_dir(), playlist_id.to_string());
            let saved = tokio::task::spawn_blocking(move || save_picked_cover(&covers_dir, &pid, &source)).await;
            match saved.unwrap_or_else(|_| Err("Couldn't save that picture. Try again.".into())) {
                Ok(path) => path,
                Err(message) => return Some(message),
            }
        }
    };
    library.set_playlist_cover(playlist_id, Some(cover)).await;
    None
}

// center-crops a picked image to a 720px square jpeg under playlist_covers, matching the phone's export size
pub fn save_picked_cover(covers_dir: &Path, playlist_id: &str, source: &Path) -> Result<String, String> {
    let bytes = std::fs::read(source).map_err(|_| "Couldn't read that picture.".to_string())?;
    let decoded = image::load_from_memory(&bytes).map_err(|_| "Couldn't open that picture. Try a PNG, JPEG, or WebP image.".to_string())?;
    let square = decoded.resize_to_fill(PICKED_COVER_SIZE, PICKED_COVER_SIZE, image::imageops::FilterType::Lanczos3).to_rgb8();
    std::fs::create_dir_all(covers_dir).map_err(|_| "Couldn't create the covers folder.".to_string())?;
    let safe_id: String = playlist_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = covers_dir.join(format!("img.{safe_id}.{stamp}.jpg"));
    let mut out = std::fs::File::create(&dest).map_err(|_| "Couldn't save that picture.".to_string())?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, PICKED_COVER_QUALITY);
    encoder.encode_image(&square).map_err(|_| "Couldn't save that picture.".to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

async fn compute_storage(library: &Library, local: &LocalMusic) -> StorageStats {
    let tracks = local.all().await;
    let local_bytes: u64 = tracks.iter().map(|t| t.bytes).sum::<u64>() + crate::audio::disk_cache::downloads_bytes();
    let covers_bytes = dir_bytes(&library.covers_dir())
        + crate::audio::disk_cache::total_bytes()
        + crate::lyrics_cache::total_bytes();
    StorageStats {
        library_bytes: library.store_size_bytes(),
        local_tracks: tracks.len(),
        local_bytes,
        covers_bytes,
    }
}

async fn download_song_offline(innertube: &Arc<InnerTube>, song: &SongItem, high_quality: bool) -> Result<(), String> {
    let info = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&song.id, high_quality))
        .await
        .map_err(|_| "Timed out fetching audio stream.".to_string())?
        .map_err(|e| classify_stream_error(&e))?;
    let http = innertube.play_http();
    let mut bytes = Vec::new();
    let mut at = 0u64;
    let mut total: Option<u64> = info.content_length;
    loop {
        let mut req = http
            .get(&info.url)
            .header("Range", format!("bytes={}-{}", at, at + DOWNLOAD_CHUNK - 1))
            .timeout(Duration::from_secs(20));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let resp = req
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| "Network error while downloading.".to_string())?;
        if total.is_none() {
            total = resp
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next())
                .and_then(|t| t.parse::<u64>().ok())
                .or(resp.content_length());
        }
        let chunk = resp.bytes().await.map_err(|_| "Interrupted while downloading.".to_string())?;
        if chunk.is_empty() {
            break;
        }
        bytes.extend_from_slice(&chunk);
        at += chunk.len() as u64;
        if total.is_some_and(|t| at >= t) {
            break;
        }
    }
    let meta = crate::audio::disk_cache::CachedMeta {
        codec: info.codec,
        mime: info.mime_type,
        sample_rate: info.sample_rate,
        bitrate: info.bitrate,
        loudness_db: info.loudness_db,
        duration: info.approx_duration.or(song.duration.map(|d| d as f64)),
        file_size: bytes.len() as u64,
        song: Some(song.clone()),
    };
    let sid = song.id.clone();
    let ok = tokio::task::spawn_blocking(move || crate::audio::disk_cache::save_download(&sid, &bytes, &meta))
        .await
        .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err("Couldn't save the audio file to storage.".into())
    }
}

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn clear_covers_cache(library: &Library) -> u64 {
    let cache = library.data_dir().join("cache");
    let freed = dir_bytes(&cache);
    let _ = std::fs::remove_dir_all(&cache);
    freed
}

// opens Google OAuth in the browser (direct Google Desktop OAuth if configured so it shows "to continue to Cadenza", otherwise Supabase Auth)
async fn supabase_google_oauth_sign_in(
    http: &reqwest::Client,
    url: &str,
    anon_key: &str,
    cancel_slot: Arc<tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
) -> Option<Result<cadenza_core::supabase::OAuthProfile, String>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let sb_cfg = cadenza_core::supabase::SupabaseConfig::resolved(url, anon_key);
    let desktop_cid = cadenza_core::supabase::google_desktop_client_id();
    if desktop_cid.is_none() && sb_cfg.is_none() {
        return Some(Err("Google Sign-In is not configured yet.".into()));
    }

    if let Some(old) = cancel_slot.lock().await.take() {
        let _ = old.send(());
        tokio::time::sleep(Duration::from_millis(45)).await;
    }

    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    *cancel_slot.lock().await = Some(cancel_tx);

    let addr = format!("127.0.0.1:{}", cadenza_core::supabase::SUPABASE_OAUTH_PORT);
    let mut listener = None;
    for _ in 0..8 {
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    let Some(listener) = listener else {
        let _ = cancel_slot.lock().await.take();
        return Some(Err("Couldn't open the local Google sign-in callback port. Try again.".into()));
    };

    let auth_url = if let Some(ref cid) = desktop_cid {
        cadenza_core::supabase::google_desktop_authorize_url(cid)
    } else {
        cadenza_core::supabase::oauth_authorize_url(sb_cfg.as_ref().unwrap(), "google")
    };
    if !cadenza_core::integrations::open_in_browser(&auth_url) {
        let _ = cancel_slot.lock().await.take();
        return Some(Err("Couldn't open your browser for Google sign-in.".into()));
    }

    let done_html = oauth_callback_html("Google", true);
    let callback_html = oauth_callback_html("Google", false);

    enum OAuthOutcome {
        SupabaseToken(String),
        GoogleCode(String),
        Err(String),
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    let outcome: Option<OAuthOutcome> = loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remain.is_zero() {
            break Some(OAuthOutcome::Err("Google sign-in timed out. Try again.".into()));
        }
        let accepted = tokio::select! {
            _ = &mut cancel_rx => break None,
            res = tokio::time::timeout(remain, listener.accept()) => res,
        };
        let Ok(Ok((mut stream, _))) = accepted else {
            break Some(OAuthOutcome::Err("Google sign-in timed out. Try again.".into()));
        };
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            continue;
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
        if path.starts_with("/favicon") {
            let reply = "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            continue;
        }
        if path.starts_with("/callback") && path.contains("code=") {
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                done_html.len(),
                done_html
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            cadenza_core::integrations::bring_to_front();
            if let Some(code) = path
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|pair| pair.strip_prefix("code=")))
                .filter(|s| !s.is_empty())
            {
                break Some(OAuthOutcome::GoogleCode(percent_decode_simple(code)));
            }
            break Some(OAuthOutcome::Err("Google sign-in was cancelled.".into()));
        } else if path.starts_with("/token") {
            let reply = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            cadenza_core::integrations::bring_to_front();
            if let Some(q) = path.split_once('?').map(|(_, q)| q) {
                if let Some(tok) = q.split('&').find_map(|pair| pair.strip_prefix("access_token=")).filter(|s| !s.is_empty()) {
                    break Some(OAuthOutcome::SupabaseToken(percent_decode_simple(tok)));
                }
            }
            break Some(OAuthOutcome::Err("Google sign-in was cancelled.".into()));
        } else {
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                callback_html.len(),
                callback_html
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    };

    drop(listener);
    let _ = cancel_slot.lock().await.take();

    match outcome {
        None => None,
        Some(OAuthOutcome::SupabaseToken(tok)) => Some(
            cadenza_core::supabase::fetch_supabase_user(http, sb_cfg.as_ref().unwrap(), &tok, "google").await,
        ),
        Some(OAuthOutcome::GoogleCode(code)) => Some(
            cadenza_core::supabase::exchange_google_desktop_code(
                http,
                sb_cfg.as_ref(),
                desktop_cid.as_deref().unwrap_or_default(),
                cadenza_core::supabase::google_desktop_client_secret().as_deref(),
                &code,
            )
            .await,
        ),
        Some(OAuthOutcome::Err(e)) => Some(Err(e)),
    }
}

// every recommendation row at once, each kind sent home the moment it lands, with the artist pages fetched once for all the rows that use them
async fn recommend(
    recommender: &Recommender,
    library: &Library,
    cfg: &cadenza_core::recommend::td_sa_dr::TdSaDrConfig,
    hide_explicit: bool,
    out: &mpsc::Sender<Reply>,
    wake: &Wake,
) {
    let send = |reply: Reply| {
        if out.send(reply).is_ok() {
            wake();
        }
    };
    let taste = Taste::with_config(&library.listening().await, cfg);
    let songs = async {
        send(Reply::Recommended(RowKind::BecauseYouLike, recommender.because_you_like(&taste, hide_explicit).await));
    };
    let genres = async {
        let (yours, fresh) = recommender.genres(&taste, hide_explicit).await;
        send(Reply::Recommended(RowKind::YourGenre, yours));
        send(Reply::Recommended(RowKind::NewGenre, fresh));
    };
    let artists = async {
        let pages = recommender.artist_pages(&taste).await;
        let (live, music) = recommend::artist_videos(&pages, hide_explicit);
        send(Reply::ArtistVideos { live, music });
        send(Reply::Recommended(RowKind::NewFromArtists, recommend::new_from_artists(&pages, hide_explicit).into_iter().collect()));
        send(Reply::Recommended(RowKind::MoreLike, recommender.more_like(&taste, &pages, hide_explicit).await));
    };
    tokio::join!(songs, genres, artists);
}

async fn export_user_data(library: &Library, out: &mpsc::Sender<Reply>, wake: &Wake) {
    let Some(file) = crate::system::save_file("Export Cadenza backup", "cadenza-backup.json", "JSON", &["json"]).await else { return };
    let msg = match library.export_json().await {
        Ok(json) => match std::fs::write(&file, json) {
            Ok(()) => "Exported your library and settings.".into(),
            Err(_) => "Couldn't write the backup file.".into(),
        },
        Err(e) => format!("Couldn't export your data ({e})."),
    };
    if out.send(Reply::Toast(msg)).is_ok() {
        wake();
    }
}

async fn import_user_data(library: &Library, out: &mpsc::Sender<Reply>, lib_out: &mpsc::Sender<LibraryReply>, wake: &Wake) {
    let Some(file) = crate::system::pick_file("Import Cadenza backup", "JSON", &["json"]).await else { return };
    let msg = match std::fs::read_to_string(&file) {
        Ok(raw) => match library.import_json(&raw).await {
            Ok(snap) => {
                let _ = lib_out.send(LibraryReply::Snapshot(snap));
                let _ = out.send(Reply::Settings(library.get_settings().await));
                "Imported your backup.".into()
            }
            Err(e) => format!("Couldn't import that backup ({e})."),
        },
        Err(_) => "Couldn't read that file.".into(),
    };
    if out.send(Reply::Toast(msg)).is_ok() {
        wake();
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

// what a module is asked about, the song's name, its first artist, album and length
fn track_of(song: &SongItem) -> modules::Track {
    modules::Track {
        title: song.title.clone(),
        artist: song.artists.first().map(|a| a.name.clone()).unwrap_or_default(),
        album: song.album.as_ref().map(|a| a.name.clone()),
        duration_secs: song.duration,
    }
}

// a song living on a paired phone plays from the phone over the wi-fi, and a file on this computer straight from the disk, while anything else is youtube's
async fn linked_or_local(link: &Arc<LinkHub>, local: &LocalMusic, song: &SongItem) -> Option<Result<Playable, String>> {
    let source = song.source.as_deref()?;
    let duration = song.duration.map(|d| d as f64);
    if let Some(device_id) = source.strip_prefix("link:") {
        return Some(start_device_stream(link, device_id, song, duration).await);
    }
    if source != "local" {
        return None;
    }
    let Some(track) = local.get(&song.id).await else {
        return Some(Err("Couldn't find this song's file on this computer any more.".into()));
    };
    let ext = Path::new(&track.path).extension().and_then(|e| e.to_str()).unwrap_or("").to_uppercase();
    let Some(buffer) = StreamBuffer::from_file(PathBuf::from(&track.path)) else {
        return Some(Err("Couldn't find this song's file on this computer any more.".into()));
    };
    let file_size = Some(buffer.len());
    let meta = StreamMeta {
        provider: "Local file".into(),
        codec: if ext.is_empty() { "FILE".into() } else { track.quality() },
        mime: Some(track.mime.clone()),
        sample_rate: track.sample_rate.map(i64::from),
        bitrate: None,
        loudness_db: None,
        file_size,
        media_id: song.id.clone(),
        device: None,
    };
    Some(Ok(Playable { buffer, duration, loudness_db: None, meta }))
}

// a song living on a paired phone, found again first when it moved, then downloaded over the wi-fi and never asked of youtube
async fn start_device_stream(link: &Arc<LinkHub>, device_id: &str, song: &SongItem, duration: Option<f64>) -> Result<Playable, String> {
    let path = format!("/file/{}", song.id);
    let away = "This song lives on a phone that isn't around right now. Open Cadenza there and try again.";
    let url = link.reach_file(device_id, &path, false).await.ok_or(away)?;
    let file = link.file_of(device_id, &song.id).await;
    let mime = file.as_ref().map(|f| f.mime.clone()).filter(|m| !m.is_empty());
    let meta = StreamMeta {
        provider: "Cadenza Link".into(),
        // left empty so the stream info names what the decoder really found, a phone's mime can't tell aac from alac
        codec: String::new(),
        mime,
        file_size: file.as_ref().map(|f| f.bytes).filter(|b| *b > 0),
        media_id: song.id.clone(),
        device: link.device_name(device_id).await,
        ..StreamMeta::default()
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download_from_device(link.clone(), device_id.to_string(), path, url, buffer.clone()));
    Ok(Playable { buffer, duration, loudness_db: None, meta })
}

type LosslessCache = Arc<std::sync::Mutex<std::collections::HashMap<String, (cadenza_core::lossless::LosslessStream, std::time::Instant)>>>;

fn remember_lossless(cache: &LosslessCache, song_id: &str, stream: &cadenza_core::lossless::LosslessStream) {
    if let Ok(mut g) = cache.lock() {
        if g.len() > 128 {
            let cutoff = std::time::Instant::now() - Duration::from_secs(15 * 60);
            g.retain(|_, (_, at)| *at > cutoff);
        }
        g.insert(song_id.to_string(), (stream.clone(), std::time::Instant::now()));
    }
}

fn take_warm_lossless(cache: &LosslessCache, song_id: &str) -> Option<cadenza_core::lossless::LosslessStream> {
    let g = cache.lock().ok()?;
    let (stream, at) = g.get(song_id)?;
    (at.elapsed() < Duration::from_secs(15 * 60)).then(|| stream.clone())
}

fn active_lossless_session(settings: &AppSettings) -> Option<String> {
    let val = settings.prefs.pointer("/audioQuality/monochromeSession").and_then(Value::as_str)?;
    if val.trim().is_empty() {
        return None;
    }
    let exp = settings.prefs.pointer("/audioQuality/monochromeSessionExpires").and_then(Value::as_i64).unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if exp > now + 30 {
        Some(val.to_string())
    } else {
        None
    }
}

fn start_lossless_stream(
    innertube: &Arc<InnerTube>,
    song_id: &str,
    flac: cadenza_core::lossless::LosslessStream,
    duration: Option<f64>,
) -> Playable {
    let label = if flac.hi_res {
        format!("Hi-Res FLAC · {}-bit / {:.1} kHz", flac.bits_per_sample, flac.sample_rate as f64 / 1000.0)
    } else {
        format!("FLAC · {}-bit / {:.1} kHz", flac.bits_per_sample, flac.sample_rate as f64 / 1000.0)
    };
    let info = StreamInfo {
        url: flac.url,
        proxy_url: String::new(),
        headers: Default::default(),
        codec: flac.codec.clone(),
        sample_rate: Some(flac.sample_rate),
        bitrate: None,
        loudness_db: None,
        expires_at_unix: 1,
        is_hls: false,
        approx_duration: duration,
        format_label: label,
        content_length: None,
        mime_type: Some(flac.mime.clone()),
        patched_init: None,
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download(innertube.clone(), song_id.to_string(), true, info, buffer.clone(), None));
    let meta = StreamMeta {
        provider: "Lossless · FLAC".into(),
        codec: flac.codec,
        mime: Some(flac.mime),
        sample_rate: Some(flac.sample_rate),
        media_id: song_id.to_string(),
        ..StreamMeta::default()
    };
    Playable { buffer, duration, loudness_db: None, meta }
}

// a soundcloud fallback stream downloads natively and caches to the 2 GB disk cache just like youtube
fn start_soundcloud_stream(innertube: &Arc<InnerTube>, song_id: &str, sc: cadenza_core::soundcloud::SoundCloudStream) -> Playable {
    let mime = if sc.codec == "AAC" { "audio/mp4" } else { "audio/mpeg" };
    let mut headers = std::collections::HashMap::new();
    headers.insert(
        "User-Agent".to_string(),
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36".to_string(),
    );
    let info = StreamInfo {
        url: sc.url,
        proxy_url: String::new(),
        headers,
        codec: sc.codec.clone(),
        sample_rate: Some(44_100),
        bitrate: Some(128_000),
        loudness_db: None,
        // non-zero marker so completed fallback tracks also persist into the on-device audio disk cache
        expires_at_unix: 1,
        is_hls: sc.is_hls,
        approx_duration: sc.duration_secs,
        format_label: format!("{} · SoundCloud", sc.codec),
        content_length: None,
        mime_type: Some(mime.into()),
        patched_init: None,
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download(innertube.clone(), song_id.to_string(), false, info, buffer.clone(), None));
    let meta = StreamMeta {
        provider: "SoundCloud · Fallback".into(),
        codec: sc.codec,
        mime: Some(mime.into()),
        sample_rate: Some(44_100),
        bitrate: Some(128_000),
        media_id: song_id.to_string(),
        ..StreamMeta::default()
    };
    Playable { buffer, duration: sc.duration_secs, loudness_db: None, meta }
}

// a module's stream downloads the same way as youtube's, it just never asks youtube for a fresh link
fn start_module_stream(innertube: &Arc<InnerTube>, song_id: &str, found: modules::Found) -> Playable {
    let provider = if found.module.is_empty() { "Module".into() } else { found.module.clone() };
    let codec = if found.format.is_empty() { "MODULE".into() } else { found.format.to_uppercase() };
    let info = StreamInfo {
        url: found.url,
        proxy_url: String::new(),
        headers: Default::default(),
        codec: codec.clone(),
        sample_rate: None,
        bitrate: None,
        loudness_db: None,
        expires_at_unix: 0,
        is_hls: false,
        approx_duration: None,
        format_label: String::new(),
        content_length: None,
        mime_type: None,
        patched_init: None,
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download(innertube.clone(), song_id.to_string(), false, info, buffer.clone(), None));
    let meta = StreamMeta { provider, codec, media_id: song_id.to_string(), ..StreamMeta::default() };
    Playable { buffer, duration: None, loudness_db: None, meta }
}

// turns youtube's reason into a plain sentence, so a dropped connection isn't blamed on youtube
fn classify_stream_error(reason: &str) -> String {
    let lower = reason.to_lowercase();
    // the bot check is youtube doubting this computer for a while, not this song needing an account
    if lower.contains("not a bot") {
        return "YouTube is checking this isn't a bot. Try again in a moment.".into();
    }
    if lower.contains("sign in") || lower.contains("age") || lower.contains("login_required") {
        return "YouTube wants you signed in to play this one, so it was skipped.".into();
    }
    if lower.contains("network error") || lower.contains("dns") || lower.contains("timed out") {
        return "Couldn't reach YouTube. Check your connection and try again.".into();
    }
    "YouTube wouldn't hand over this song. Try again in a moment.".into()
}

// asks youtube where the song lives and starts downloading it, answering as soon as the first bytes can
async fn start_stream(
    innertube: &Arc<InnerTube>,
    song_id: &str,
    high_quality: bool,
    sc_fallback_song: Option<SongItem>,
) -> Result<Playable, String> {
    // youtube's player answer sometimes never comes, and past this saying so beats a song that silently never starts
    let asked = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(song_id, high_quality)).await;
    let info = match asked {
        Ok(Ok(info)) => info,
        Ok(Err(reason)) => {
            // youtube's own words go to the log, since the popup only says it in plain terms
            crate::diag::log(&format!("no link for {song_id}: {reason}"));
            return Err(classify_stream_error(&reason));
        }
        Err(_) => {
            crate::diag::log(&format!("no link for {song_id}: youtube didn't answer within {} seconds", STREAM_TIMEOUT.as_secs()));
            return Err("YouTube took too long to answer. Check your connection and try again.".into());
        }
    };
    if info.codec != "AAC" && info.codec != "Opus" {
        return Err("This song comes in a format the app can't play yet.".into());
    }
    let buffer = StreamBuffer::new();
    let (duration, loudness_db) = (info.approx_duration, info.loudness_db);
    let meta = StreamMeta {
        provider: "YouTube Music".into(),
        codec: info.codec.clone(),
        mime: info.mime_type.clone(),
        sample_rate: info.sample_rate,
        bitrate: info.bitrate,
        loudness_db: info.loudness_db,
        file_size: info.content_length,
        media_id: song_id.to_string(),
        device: None,
    };
    tokio::spawn(download(innertube.clone(), song_id.to_string(), high_quality, info, buffer.clone(), sc_fallback_song));
    Ok(Playable { buffer, duration, loudness_db, meta })
}

fn resolve_hls_url(base: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_string());
    }
    reqwest::Url::parse(base)
        .ok()
        .and_then(|u| u.join(trimmed).ok())
        .map(|u| u.to_string())
}

// the whole song a chunk at a time into the buffer the decoder reads from, a link that stops working is swapped for a fresh one and the download carries on from the same byte
async fn download_hls(innertube: Arc<InnerTube>, song_id: String, info: StreamInfo, buffer: Arc<StreamBuffer>) {
    let http = innertube.play_http();
    let mut playlist_url = info.url.clone();
    let mut manifest = String::new();

    // Fetch playlist (and follow master playlist -> first variant once if needed)
    for _ in 0..2 {
        let mut req = http.get(&playlist_url).timeout(Duration::from_secs(15));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let Ok(resp) = req.send().await.and_then(|r| r.error_for_status()) else {
            buffer.finish(false);
            return;
        };
        let Ok(text) = resp.text().await else {
            buffer.finish(false);
            return;
        };
        if text.contains("#EXT-X-STREAM-INF") {
            let mut next_is_variant = false;
            let mut variant: Option<String> = None;
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("#EXT-X-STREAM-INF") {
                    next_is_variant = true;
                } else if next_is_variant && !t.is_empty() && !t.starts_with('#') {
                    variant = resolve_hls_url(&playlist_url, t);
                    break;
                }
            }
            if let Some(v) = variant {
                playlist_url = v;
                continue;
            }
        }
        manifest = text;
        break;
    }

    // Collect optional fMP4 init segment (#EXT-X-MAP:URI="...") followed by all media segment URLs
    let mut seg_urls: Vec<String> = Vec::new();
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri_start) = rest.find("URI=\"") {
                let after = &rest[uri_start + 5..];
                if let Some(uri_end) = after.find('"') {
                    if let Some(u) = resolve_hls_url(&playlist_url, &after[..uri_end]) {
                        seg_urls.push(u);
                    }
                }
            }
        } else if !trimmed.starts_with('#') {
            if let Some(u) = resolve_hls_url(&playlist_url, trimmed) {
                seg_urls.push(u);
            }
        }
    }

    if seg_urls.is_empty() {
        buffer.finish(false);
        return;
    }

    let mut wrote_any = false;
    for seg_url in seg_urls {
        if unwanted(&buffer) {
            buffer.finish(false);
            return;
        }
        let mut sreq = http.get(&seg_url).timeout(Duration::from_secs(15));
        for (k, v) in &info.headers {
            sreq = sreq.header(k, v);
        }
        match sreq.send().await.and_then(|r| r.error_for_status()) {
            Ok(sr) => match sr.bytes().await {
                Ok(bytes) if !bytes.is_empty() => {
                    buffer.push(&bytes);
                    wrote_any = true;
                }
                _ => {}
            },
            Err(_) => {
                if !wrote_any {
                    buffer.finish(false);
                    return;
                }
            }
        }
    }

    buffer.finish(wrote_any);
    if wrote_any && info.expires_at_unix > 0 {
        if let Some(bytes) = buffer.snapshot_bytes() {
            let cached_meta = crate::audio::disk_cache::CachedMeta {
                codec: info.codec.clone(),
                mime: info.mime_type.clone(),
                sample_rate: info.sample_rate,
                bitrate: info.bitrate,
                loudness_db: info.loudness_db,
                duration: info.approx_duration,
                file_size: bytes.len() as u64,
                song: None,
            };
            let sid = song_id.clone();
            tokio::task::spawn_blocking(move || {
                crate::audio::disk_cache::put(&sid, &bytes, &cached_meta);
            });
        }
    }
}

async fn download(
    innertube: Arc<InnerTube>,
    song_id: String,
    high_quality: bool,
    mut info: StreamInfo,
    buffer: Arc<StreamBuffer>,
    mut sc_fallback_song: Option<SongItem>,
) {
    if info.is_hls {
        download_hls(innertube, song_id, info, buffer).await;
        return;
    }
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut refreshes = 0;
    let mut stalls = 0;
    loop {
        if unwanted(&buffer) {
            buffer.finish(false);
            return;
        }
        // asked for each piece, so a song still downloading moves onto the new connections once playback starts fresh
        let http = innertube.play_http();
        let mut fetched = None;
        let chunk_size = if at == 0 { FIRST_DOWNLOAD_CHUNK } else { DOWNLOAD_CHUNK };
        for attempt in 0..DOWNLOAD_TRIES {
            let mut request = http.get(&info.url).header("Range", format!("bytes={}-{}", at, at + chunk_size - 1)).timeout(Duration::from_secs(20));
            for (k, v) in &info.headers {
                request = request.header(k, v);
            }
            match request.send().await.and_then(|r| r.error_for_status()) {
                Ok(r) => {
                    fetched = Some(r);
                    break;
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await,
            }
        }
        let Some(response) = fetched else {
            // Only YouTube streams (non-empty proxy_url) should ask InnerTube for a fresh link
            if refreshes < MAX_REFRESHES && !info.proxy_url.is_empty() && info.expires_at_unix > 0 {
                refreshes += 1;
                innertube.invalidate_stream(&song_id).await;
                if let Ok(Ok(fresh)) = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&song_id, high_quality)).await {
                    if fresh.codec == info.codec || at == 0 {
                        info = fresh;
                        continue;
                    }
                }
            }
            // If YouTube CDN returned 403/error before any byte was written, seamlessly fail over to SoundCloud
            if at == 0 {
                if let Some(song) = sc_fallback_song.take() {
                    if let Some(sc) = cadenza_core::soundcloud::find_fallback_stream(&innertube.http, &song).await {
                        crate::diag::log(&format!(
                            "soundcloud mid-start fallback matched for {song_id}: {} - {}",
                            sc.artist, sc.title
                        ));
                        let mime = if sc.codec == "AAC" { "audio/mp4" } else { "audio/mpeg" };
                        let mut headers = std::collections::HashMap::new();
                        headers.insert(
                            "User-Agent".to_string(),
                            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36".to_string(),
                        );
                        info = StreamInfo {
                            url: sc.url,
                            proxy_url: String::new(),
                            headers,
                            codec: sc.codec.clone(),
                            sample_rate: Some(44_100),
                            bitrate: Some(128_000),
                            loudness_db: None,
                            expires_at_unix: 1,
                            is_hls: sc.is_hls,
                            approx_duration: sc.duration_secs,
                            format_label: format!("{} · SoundCloud", sc.codec),
                            content_length: None,
                            mime_type: Some(mime.into()),
                            patched_init: None,
                        };
                        if info.is_hls {
                            download_hls(innertube, song_id, info, buffer).await;
                            return;
                        }
                        continue;
                    }
                }
            }
            buffer.finish(false);
            return;
        };
        let before = at;
        match take_answer(response, &buffer, &mut at, &mut total).await {
            Taken::Finished => {
                buffer.finish(true);
                // Save completed YouTube audio to the on-device LRU disk cache so replays need 0 YouTube requests
                if info.expires_at_unix > 0 {
                    if let Some(bytes) = buffer.snapshot_bytes() {
                        let cached_meta = crate::audio::disk_cache::CachedMeta {
                            codec: info.codec.clone(),
                            mime: info.mime_type.clone(),
                            sample_rate: info.sample_rate,
                            bitrate: info.bitrate,
                            loudness_db: info.loudness_db,
                            duration: info.approx_duration,
                            file_size: bytes.len() as u64,
                            song: None,
                        };
                        let sid = song_id.clone();
                        tokio::task::spawn_blocking(move || {
                            crate::audio::disk_cache::put(&sid, &bytes, &cached_meta);
                        });
                    }
                }
                return;
            }
            Taken::Stop => return buffer.finish(false),
            Taken::More => {}
        }
        // a connection that keeps dropping without moving forward is given up on
        stalls = if at > before { 0 } else { stalls + 1 };
        if stalls > DOWNLOAD_TRIES {
            buffer.finish(false);
            return;
        }
    }
}

// nothing will ever read this song, the player let go of it or skipped past it
fn unwanted(buffer: &Arc<StreamBuffer>) -> bool {
    Arc::strong_count(buffer) == 1 || buffer.dropped()
}

// how one ranged answer went, the whole song is here, more is still to come, or the download has to stop
enum Taken {
    Finished,
    More,
    Stop,
}

// pours one ranged answer into the buffer from where the download got to
async fn take_answer(mut response: reqwest::Response, buffer: &Arc<StreamBuffer>, at: &mut u64, total: &mut Option<u64>) -> Taken {
    // the content range header says the whole size, and a plain 200 means the server sent everything at once
    let from_range = response.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit('/').next()).and_then(|t| t.parse::<u64>().ok());
    let size = from_range.or(if *at == 0 { response.content_length() } else { None });
    match (*total, size) {
        (None, Some(t)) => {
            *total = Some(t);
            buffer.set_total(t);
        }
        // a fresh link to a different file would splice two songs together, so it's better to stop
        (Some(known), Some(t)) if known != t => return Taken::Stop,
        _ => {}
    }
    let mut cut = false;
    // a server that ignored the range sent the song from its start, so what's already here is skipped
    let mut skip = if response.status().as_u16() == 200 { *at as usize } else { 0 };
    loop {
        if unwanted(buffer) {
            return Taken::Stop;
        }
        match response.chunk().await {
            Ok(Some(bytes)) => {
                let fresh = &bytes[skip.min(bytes.len())..];
                skip -= skip.min(bytes.len());
                *at += fresh.len() as u64;
                buffer.push(fresh);
            }
            Ok(None) => break,
            Err(_) => {
                cut = true;
                break;
            }
        }
    }
    if total.is_none_or(|t| *at >= t) && !cut {
        Taken::Finished
    } else {
        Taken::More
    }
}

// a phone's song a few megabytes at a time, and a dropped piece looks for the phone again and carries on from the same byte
async fn download_from_device(link: Arc<LinkHub>, device_id: String, path: String, mut url: String, buffer: Arc<StreamBuffer>) {
    let client = link.stream_client().clone();
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut misses = 0usize;
    loop {
        if unwanted(&buffer) {
            return buffer.finish(false);
        }
        let asked = client.get(&url).header("Range", format!("bytes={}-{}", at, at + LINK_CHUNK - 1)).timeout(Duration::from_secs(30)).send().await;
        let response = match asked {
            Ok(r) if r.status().is_success() => Some(r),
            // sharing switched off or the file gone, so asking again won't help
            Ok(r) if matches!(r.status().as_u16(), 403 | 404 | 416) => return buffer.finish(false),
            _ => None,
        };
        let before = at;
        if let Some(response) = response {
            match take_answer(response, &buffer, &mut at, &mut total).await {
                Taken::Finished => return buffer.finish(true),
                Taken::Stop => return buffer.finish(false),
                Taken::More => {}
            }
        }
        misses = if at > before { 0 } else { misses + 1 };
        if misses > LINK_TRIES {
            return buffer.finish(false);
        }
        if misses > 0 {
            tokio::time::sleep(Duration::from_millis(500 * misses as u64)).await;
            // the phone may have moved to another address, or the wi-fi blinked, so it's said hello to again and the link signed fresh
            if let Some(fresh) = link.reach_file(&device_id, &path, misses >= 2).await {
                url = fresh;
            }
        }
    }
}

// a cover kept inside a song file on this computer or on a paired phone, none for a web url, and an empty answer when the file has no picture or the phone is away
async fn own_art(link: &LinkHub, local: &LocalMusic, url: &str) -> Option<Option<Vec<u8>>> {
    if let Some(id) = url.strip_prefix("local-art:") {
        return Some(local.art(id).await.map(|(bytes, _)| bytes));
    }
    if let Some(rest) = url.strip_prefix("link-playlist-art:") {
        let (device, pid) = rest.split_once(':')?;
        for ep in [format!("/playlist-cover/{pid}"), format!("/cover/playlist/{pid}")] {
            let Some(signed) = link.file_url(device, &ep).await else { return Some(None) };
            if let Some(answer) = link.stream_client().get(signed).timeout(IMAGE_TIMEOUT).send().await.ok().and_then(|r| r.error_for_status().ok()) {
                if let Ok(bytes) = answer.bytes().await {
                    if !bytes.is_empty() {
                        return Some(Some(bytes.to_vec()));
                    }
                }
            }
        }
        return Some(None);
    }
    let (device, song) = url.strip_prefix("link-art:")?.split_once(':')?;
    let Some(signed) = link.file_url(device, &format!("/cover/{song}")).await else { return Some(None) };
    let answer = link.stream_client().get(signed).timeout(IMAGE_TIMEOUT).send().await.ok().and_then(|r| r.error_for_status().ok());
    let Some(answer) = answer else { return Some(None) };
    Some(answer.bytes().await.ok().map(|b| b.to_vec()))
}

async fn fetch_image(innertube: &InnerTube, url: String, width: u32, height: u32, blur: f32, fit: bool) -> Option<Pixels> {
    if let Some(path) = local_image_path(&url) {
        return tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&path).ok()?;
            cover_pixels(&bytes, width, height, blur, false, fit)
        })
        .await
        .ok()?;
    }
    let is_ytimg = url.contains("i.ytimg.com/");
    let bytes = match fetch_bytes(innertube, &url).await {
        Some(bytes) => bytes,
        // not every video has a big still, so a missing one falls back to the small one that always exists
        None if url.contains("/maxresdefault.jpg") => fetch_bytes(innertube, &url.replace("/maxresdefault.jpg", "/hqdefault.jpg")).await?,
        None => return None,
    };
    tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, is_ytimg && !fit, fit)).await.ok()?
}

// recognizes picked cover files on disk (plain paths or file uris) without touching network urls
fn local_image_path(url: &str) -> Option<PathBuf> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return None;
    }
    if let Some(rest) = url.strip_prefix("file://") {
        return (!rest.is_empty()).then(|| PathBuf::from(rest));
    }
    let path = Path::new(url);
    path.is_absolute().then(|| path.to_path_buf())
}

// a cover that never answers would sit loading forever, so past the timeout it's given up on like any failed one
async fn fetch_bytes(innertube: &InnerTube, url: &str) -> Option<Vec<u8>> {
    let response = innertube.http.get(url).timeout(IMAGE_TIMEOUT).send().await.ok()?.error_for_status().ok()?;
    Some(response.bytes().await.ok()?.to_vec())
}

// decoded, cropped to fill covers or aspect fitted for transparent wordmarks, analysed and premultiplied off the main thread
fn cover_pixels(bytes: &[u8], width: u32, height: u32, blur: f32, trim: bool, fit: bool) -> Option<Pixels> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let image = if trim { trim_letterbox(decoded) } else { decoded };
    let (tw, th) = (width.max(1), height.max(1));
    let mut filled = if !fit && image.width() == tw && image.height() == th {
        image.into_rgba8()
    } else if fit {
        if image.width() == tw && image.height() == th {
            image.into_rgba8()
        } else {
            image.resize(tw, th, image::imageops::FilterType::Lanczos3).into_rgba8()
        }
    } else {
        image.resize_to_fill(tw, th, image::imageops::FilterType::CatmullRom).into_rgba8()
    };
    if blur > 0.0 {
        filled = image::imageops::blur(&filled, blur);
    }
    let (w, h) = (filled.width(), filled.height());
    let mut rgba = filled.into_raw();
    let sharp = blur <= 0.0;
    let grid = if fit { Vec::new() } else { crate::images::compute_grid(w, h, &rgba) };
    let glare = (sharp && !fit).then(|| crate::images::compute_glare(w, h, &rgba));
    let theme = (sharp && !fit && w == h).then(|| crate::images::compute_theme_rgb(w, h, &rgba));
    // premultiply in place on this worker thread so the main thread only calls write_texture
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
            p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
            p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
        }
    }
    Some(Pixels { width: w, height: h, rgba, grid, glare, theme })
}

// video stills come 4 by 3 with black bars over and under the picture, cut off so a crop never shows them
fn trim_letterbox(image: image::DynamicImage) -> image::DynamicImage {
    let gray = image.to_luma8();
    let (w, h) = gray.dimensions();
    let dark = |y: u32| (0..w).step_by(4).all(|x| gray.get_pixel(x, y)[0] < 20);
    let top = (0..h / 4).take_while(|&y| dark(y)).count() as u32;
    let bottom = (0..h / 4).take_while(|&y| dark(h - 1 - y)).count() as u32;
    // both bars or neither, so a cover that's simply dark along one edge keeps it
    if top < 4 || bottom < 4 {
        return image;
    }
    image.crop_imm(0, top, w, h - top - bottom)
}

fn is_explicit_item(item: &YTItem) -> bool {
    match item {
        YTItem::Song(s) => s.explicit,
        YTItem::Album(a) => a.explicit,
        _ => false,
    }
}

fn strip_explicit(items: Vec<YTItem>, hide: bool) -> Vec<YTItem> {
    if !hide {
        return items;
    }
    items.into_iter().filter(|i| !is_explicit_item(i)).collect()
}

// seeds cold-start personalized Home recommendation rows directly from the user's onboarding genre & artist picks
async fn seed_taste_rows(
    innertube: &InnerTube,
    genres: &[String],
    artists: &[String],
    hide_explicit: bool,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) {
    let mut genre_sections: Vec<FeedSection> = Vec::new();
    for g in genres.iter().take(3) {
        let q = format!("{g} top songs");
        if let Ok(found) = innertube.search(&q, "songs").await {
            let items: Vec<YTItem> = strip_explicit(found.items, hide_explicit).into_iter().take(12).collect();
            if !items.is_empty() {
                genre_sections.push(FeedSection {
                    title: format!("Picked for your {g} vibe"),
                    label: Some("BASED ON YOUR TASTE".to_string()),
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items,
                });
            }
        }
    }
    if !genre_sections.is_empty() && outgoing.send(Reply::Recommended(RowKind::YourGenre, genre_sections)).is_ok() {
        wake();
    }

    let mut artist_sections: Vec<FeedSection> = Vec::new();
    for a in artists.iter().take(3) {
        if let Ok(found) = innertube.search(a, "songs").await {
            let items: Vec<YTItem> = strip_explicit(found.items, hide_explicit).into_iter().take(12).collect();
            if !items.is_empty() {
                artist_sections.push(FeedSection {
                    title: format!("Because you like {a}"),
                    label: Some("YOUR FAVORITE ARTISTS".to_string()),
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items,
                });
            }
        }
    }
    if !artist_sections.is_empty() && outgoing.send(Reply::Recommended(RowKind::MoreLike, artist_sections)).is_ok() {
        wake();
    }
}

// queries SponsorBlock's music_offtopic and intro segments so music videos with non-music intros sync automatically to studio audio and lyrics
async fn fetch_mv_intro_offset(http: &reqwest::Client, video_id: &str) -> f64 {
    let url = format!(
        "https://sponsor.ajay.app/api/skipSegments?videoID={video_id}&categories=%5B%22music_offtopic%22,%22intro%22%5D"
    );
    let Ok(resp) = http.get(url).timeout(std::time::Duration::from_secs(4)).send().await else {
        return 0.0;
    };
    if !resp.status().is_success() {
        return 0.0;
    }
    let Ok(val) = resp.json::<serde_json::Value>().await else {
        return 0.0;
    };
    let Some(arr) = val.as_array() else { return 0.0 };
    let mut offtopic_end: Option<f64> = None;
    let mut intro_end: Option<f64> = None;
    for seg in arr {
        let cat = seg.get("category").and_then(|c| c.as_str()).unwrap_or("");
        if let Some(pair) = seg.get("segment").and_then(|s| s.as_array()) {
            let start = pair.first().and_then(|v| v.as_f64()).unwrap_or(-1.0);
            let end = pair.get(1).and_then(|v| v.as_f64()).unwrap_or(-1.0);
            if (0.0..=5.0).contains(&start) && end > start + 0.3 && end <= 120.0 {
                if cat == "music_offtopic" {
                    offtopic_end = Some(offtopic_end.map_or(end, |prev| prev.max(end)));
                } else if cat == "intro" && end <= 60.0 {
                    intro_end = Some(intro_end.map_or(end, |prev| prev.max(end)));
                }
            }
        }
    }
    offtopic_end.or(intro_end).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_image_paths_stay_separate_from_urls() {
        let abs = std::env::temp_dir().join("cover.jpg");
        assert_eq!(local_image_path("https://example.com/a.jpg"), None);
        assert_eq!(local_image_path("http://example.com/a.jpg"), None);
        assert_eq!(local_image_path("gt"), None);
        assert_eq!(local_image_path(abs.to_str().unwrap()), Some(abs));
        assert_eq!(local_image_path("file:///tmp/cover.jpg"), Some(PathBuf::from("/tmp/cover.jpg")));
    }

    #[test]
    fn picked_cover_crops_to_720_square() {
        let dir = std::env::temp_dir().join(format!("mochy-cover-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("wide.png");
        let img = image::RgbImage::from_pixel(400, 200, image::Rgb([180, 60, 120]));
        img.save(&src).unwrap();

        let saved = save_picked_cover(&dir.join("playlist_covers"), "pl.1", &src).unwrap();
        let bytes = std::fs::read(&saved).unwrap();
        let out = image::load_from_memory(&bytes).unwrap();
        assert_eq!((out.width(), out.height()), (720, 720));

        let px = cover_pixels(&bytes, 160, 160, 0.0, false, false).unwrap();
        assert_eq!((px.width, px.height), (160, 160));
        let fit_px = cover_pixels(&bytes, 160, 160, 0.0, false, true).unwrap();
        assert_eq!((fit_px.width, fit_px.height), (160, 160));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stream_error_messages_distinguish_network_from_youtube() {
        assert_eq!(
            classify_stream_error("VISIONOS: Network error: error sending request"),
            "Couldn't reach YouTube. Check your connection and try again."
        );
        assert_eq!(
            classify_stream_error("VISIONOS: LOGIN_REQUIRED"),
            "YouTube wants you signed in to play this one, so it was skipped."
        );
        assert_eq!(
            classify_stream_error("VISIONOS: only serves the start of the song"),
            "YouTube wouldn't hand over this song. Try again in a moment."
        );
    }
}
