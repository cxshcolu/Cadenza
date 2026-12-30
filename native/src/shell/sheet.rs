// the sheet every menu shares, the phone's song menu look (YouTubeSongMenu.kt), big cards up top and groups of rows under, rising from the button or pointer that opened it

use super::settings_prefs::{animated_covers_enabled, canvas_high_quality, pref_bool, set_pref};
use super::Shell;
use crate::backend::{CollectionId, PlaylistEdit, LOCAL_LIKED_ID};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::Opened;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Id, Ui};
use crate::widgets::{bounce, hover};
use cadenza_core::youtube::models::{AlbumItem, PlaylistItem, SongItem, YTItem};
use serde_json::json;

pub(super) const PANEL: Color = Color::hex(0x14171f);
// translucent glass tiles so Vitro Liquid Glass refraction shines cleanly through every popover group
pub(super) const TILE: Color = Color::rgba(1.0, 1.0, 1.0, 0.065);
pub(super) const TILE_LIT: Color = Color::rgba(1.0, 1.0, 1.0, 0.135);
const DANGER: Color = Color::hex(0xf87171);

// fixed sizes, so the panel's height is known before it's laid out and it can sit right on its button
const WIDTH: f32 = 290.0;
const PAD: f32 = 10.0;
const GAP: f32 = 8.0;
const CARD_H: f32 = 74.0;
const ROW_H: f32 = 40.0;
const HEAD_H: f32 = 40.0;
const NOTE_H: f32 = 40.0;

// what a sheet is about
#[derive(Clone, Debug)]
pub(crate) enum Target {
    // a song, with the playlist of yours or the queue spot it was opened from so it can be taken out of there
    Song { song: SongItem, playlist: Option<String>, queued: Option<usize> },
    Album(AlbumItem),
    Playlist(PlaylistItem),
    // a playlist living here, editable when it was made on this computer rather than mirrored from a phone or the liked songs
    Own { id: String, name: String, editable: bool },
    Artist { id: String },
    OutputOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Download,
    PlayNext,
    AddToPlaylist,
    Share,
    ViewAlbum,
    ViewArtist,
    StartRadio,
    AddToQueue,
    Play,
    Shuffle,
    RemoveFromPlaylist,
    RemoveFromQueue,
    Edit,
    Pin,
    Delete,
    SongDetails,
    ToggleYtVideo,
    ToggleHqCovers,
    SleepTimer,
    AudioLab,
    Output,
    InMyPlaylists,
    ShareLyrics,
}

// one card or row, what it does, its icon and its words
#[derive(Clone, Copy)]
struct Item(Act, &'static str, &'static str);

// what the sheet shows, its actions or one of the sub views that open in the same panel
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Actions,
    Playlists,
    Delete,
    SongDetails,
    AboutSong,
    AboutSource,
    StreamInfo,
    SleepTimer,
    Output,
}

// what to do with a list of songs once they're here
#[derive(Clone, Debug)]
enum Then {
    Play,
    Shuffle,
    PlayNext,
    AddToQueue,
    Radio,
    AddTo(String, String),
    NewPlaylist,
}

// whose songs a sheet is waiting on
#[derive(Clone, Debug, PartialEq, Eq)]
enum Waiting {
    Collection(CollectionId),
    Artist(String),
}

#[derive(Default)]
pub(crate) struct SheetState {
    open: bool,
    // kept after it closes, so the sheet fades out showing what it showed
    target: Option<Target>,
    page: Page,
    // true when a sub view was entered from the actions page so back returns there instead of closing
    return_to_actions: bool,
    anchor: Id,
    at: Option<(f32, f32)>,
    // a play, shuffle or add that's waiting for an album's, playlist's or artist's songs to arrive
    pending: Option<(Waiting, Then)>,
}

impl SheetState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn anchor_is(&self, anchor: Id) -> bool {
        self.anchor == anchor
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub(super) fn set_page(&mut self, page: Page) {
        self.page = page;
    }

    // steps back one nested page inside the same panel before closing the sheet
    pub fn step_back(&mut self) -> bool {
        if !self.open {
            return false;
        }
        match self.page {
            Page::AboutSource => self.page = Page::AboutSong,
            Page::AboutSong | Page::StreamInfo => self.page = Page::SongDetails,
            Page::SongDetails | Page::SleepTimer | Page::Output if self.return_to_actions => self.page = Page::Actions,
            Page::Playlists | Page::Delete => self.page = Page::Actions,
            _ => self.open = false,
        }
        true
    }
}

// opens a sheet beside the button it came from, or at the pointer for a right click
pub(super) fn open(shell: &mut Shell, target: Target, anchor: Id, at: Option<(f32, f32)>) {
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(target);
    s.page = Page::Actions;
    s.return_to_actions = true;
    s.anchor = anchor;
    s.at = at;
}

// opens song details right over the title and artist text in the same menu panel style
pub(super) fn open_song_details(shell: &mut Shell, song: SongItem, anchor: Id) {
    shell.lyrics_menu = None;
    shell.song_about.prepare(&song);
    shell.backend.song_about(song.clone());
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(Target::Song { song, playlist: None, queued: None });
    s.page = Page::SongDetails;
    s.return_to_actions = false;
    s.anchor = anchor;
    s.at = None;
}

// opens the sleep timer right over its badge in the same menu panel style
pub(super) fn open_sleep_timer(shell: &mut Shell, anchor: Id) {
    let Some(song) = shell.current.clone() else { return };
    shell.lyrics_menu = None;
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(Target::Song { song, playlist: None, queued: None });
    s.page = Page::SleepTimer;
    s.return_to_actions = false;
    s.anchor = anchor;
    s.at = None;
}

// opens the audio output device switcher right over its button in the same glass popover style
pub(super) fn open_output(shell: &mut Shell, anchor: Id) {
    shell.lyrics_menu = None;
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(Target::OutputOnly);
    s.page = Page::Output;
    s.return_to_actions = false;
    s.anchor = anchor;
    s.at = None;
}

// a right click on any card or row, songs, albums, playlists and artists each get their own sheet
pub(super) fn open_item(shell: &mut Shell, item: YTItem, anchor: Id, at: Option<(f32, f32)>) {
    let target = match item {
        YTItem::Song(song) => Target::Song { song, playlist: None, queued: None },
        YTItem::Album(album) => Target::Album(album),
        YTItem::Artist(artist) => Target::Artist { id: artist.id },
        YTItem::Playlist(p) => match own_playlist(shell, &p.id) {
            Some(editable) => Target::Own { id: p.id, name: p.title, editable },
            None => Target::Playlist(p),
        },
    };
    open(shell, target, anchor, at);
}

// a song in an open album or playlist, and in one of yours it can be taken out from here
pub(super) fn open_listed(shell: &mut Shell, song: SongItem, list: &CollectionId, anchor: Id, at: Option<(f32, f32)>) {
    let playlist = match list {
        CollectionId::Playlist(pid) if own_playlist(shell, pid) == Some(true) => Some(pid.clone()),
        _ => None,
    };
    open(shell, Target::Song { song, playlist, queued: None }, anchor, at);
}

// a song in the queue, which can be taken out of it from here
pub(super) fn open_queued(shell: &mut Shell, song: SongItem, spot: usize, anchor: Id, at: Option<(f32, f32)>) {
    open(shell, Target::Song { song, playlist: None, queued: Some(spot) }, anchor, at);
}

// one of the playlists made on this computer, the ones you can change
pub(super) fn is_yours(shell: &Shell, playlist_id: &str) -> bool {
    own_playlist(shell, playlist_id) == Some(true)
}

// whether a playlist lives here, and if so whether it can be changed
fn own_playlist(shell: &Shell, playlist_id: &str) -> Option<bool> {
    if playlist_id == LOCAL_LIKED_ID {
        return Some(false);
    }
    let snap = shell.library.snapshot()?;
    let found = snap.playlists.iter().chain(&snap.device_playlists).find(|p| p.id == playlist_id)?;
    Some(found.device_id.is_none())
}

// the cards and groups of rows each kind of sheet shows, in the phone's order
fn layout(shell: &Shell, target: &Target) -> ([Item; 2], Vec<Vec<Item>>) {
    let play = [Item(Act::Play, "play", "Play"), Item(Act::Shuffle, "shuffle", "Shuffle")];
    let lists = [Item(Act::PlayNext, "playlistPlay", "Play next"), Item(Act::AddToQueue, "queueMusic", "Add to queue"), Item(Act::AddToPlaylist, "playlistAdd", "Add to a playlist")];
    match target {
        Target::Song { song, playlist, queued } => {
            let from_player = shell.sheet.anchor == id("fp-more");
            let mut groups = vec![
                vec![Item(Act::AddToPlaylist, "playlistAdd", "Add to a playlist"), Item(Act::Share, "share", "Share"), Item(Act::ViewAlbum, "album", "View album"), Item(Act::ViewArtist, "artist", "View artist")],
                vec![Item(Act::StartRadio, "radio", "Start radio"), Item(Act::AddToQueue, "queueMusic", "Add to queue")],
            ];
            if from_player {
                let mut player_group = vec![
                    Item(Act::SongDetails, "info", "Song details"),
                    Item(Act::ToggleYtVideo, "play", "Music video"),
                    Item(Act::AudioLab, "sparkles", "Sound Deck"),
                    Item(Act::ToggleHqCovers, "album", "High quality covers"),
                    Item(Act::SleepTimer, "clock", "Sleep timer"),
                ];
                if !shell.phone {
                    player_group.insert(0, Item(Act::ShareLyrics, "lyrics", "Share lyrics"));
                    player_group.push(Item(Act::Output, "volume", "Device output"));
                }
                groups.push(player_group);
            }
            let mut take_out = Vec::new();
            if playlist.is_some() {
                take_out.push(Item(Act::RemoveFromPlaylist, "close", "Remove from this playlist"));
            }
            // the playing song can't leave the queue from under itself
            if queued.is_some_and(|i| i != shell.index) {
                take_out.push(Item(Act::RemoveFromQueue, "close", "Remove from queue"));
            }
            if !take_out.is_empty() {
                groups.push(take_out);
            }
            let download = match song.source.as_deref() {
                Some(s) if s.starts_with("link:") => "Copy to this device",
                Some("local") => "Local file",
                _ if crate::audio::disk_cache::is_downloaded(&song.id) => "Downloaded",
                _ => "Download",
            };
            ([Item(Act::Download, "download", download), Item(Act::PlayNext, "playlistPlay", "Play next")], groups)
        }
        Target::Album(album) => {
            let mut more = vec![Item(Act::Share, "share", "Share")];
            if album.artists.iter().any(|a| a.id.is_some()) {
                more.push(Item(Act::ViewArtist, "artist", "View artist"));
            }
            (play, vec![lists.to_vec(), more])
        }
        Target::Playlist(_) => (play, vec![lists.to_vec(), vec![Item(Act::StartRadio, "radio", "Start radio"), Item(Act::Share, "share", "Share")]]),
        Target::Own { id, editable, .. } => {
            let mut groups = vec![lists.to_vec()];
            if *editable {
                let pinned = shell.library.snapshot().is_some_and(|s| s.playlists.iter().any(|p| p.id == *id && p.is_pinned));
                groups.push(vec![Item(Act::Edit, "list", "Edit"), Item(Act::Pin, "pin", if pinned { "Unpin" } else { "Pin" }), Item(Act::Delete, "close", "Delete")]);
            } else if let Some(shown) = shell.library.snapshot().and_then(|s| s.device_playlists.iter().find(|p| p.id == *id).map(|p| p.in_my_playlists)) {
                // a device's playlist can't be changed here, but it can sit among your own
                groups.push(vec![if shown {
                    Item(Act::InMyPlaylists, "close", "Hide from my playlists")
                } else {
                    Item(Act::InMyPlaylists, "playlistAdd", "Show in my playlists")
                }]);
            }
            (play, groups)
        }
        Target::Artist { .. } => ([Item(Act::Shuffle, "shuffle", "Shuffle"), Item(Act::StartRadio, "radio", "Start radio")], vec![vec![Item(Act::Share, "share", "Share")]]),
        Target::OutputOnly => ([Item(Act::Output, "volume", "Output"), Item(Act::Output, "volume", "Output")], vec![]),
    }
}

fn act_id(act: Act) -> Id {
    id_at("sheet-act", act as usize)
}

// what the sheet's clicks do, most put it away
pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("fp-more")) {
        match shell.current.clone().filter(|_| !(shell.sheet.open && shell.sheet.anchor == id("fp-more"))) {
            Some(song) => open(shell, Target::Song { song, playlist: None, queued: None }, id("fp-more"), None),
            None => shell.sheet.open = false,
        }
        return;
    }
    if ui.clicked(id("fp-song-info")) {
        match shell.current.clone().filter(|_| !(shell.sheet.open && shell.sheet.anchor == id("fp-song-info"))) {
            Some(song) => open_song_details(shell, song, id("fp-song-info")),
            None => shell.sheet.open = false,
        }
        return;
    }
    if ui.clicked(id("fp-sleep-badge")) {
        if shell.sheet.open && shell.sheet.anchor == id("fp-sleep-badge") {
            shell.sheet.open = false;
        } else {
            open_sleep_timer(shell, id("fp-sleep-badge"));
        }
        return;
    }
    if ui.clicked(id("pill-output")) {
        if shell.sheet.open && shell.sheet.anchor == id("pill-output") {
            shell.sheet.open = false;
        } else {
            open_output(shell, id("pill-output"));
        }
        return;
    }
    if !shell.sheet.open {
        return;
    }
    if ui.clicked(id("sheet-scrim")) {
        shell.sheet.open = false;
        return;
    }
    let Some(target) = shell.sheet.target.clone() else { return };
    match shell.sheet.page {
        Page::Actions => action_clicks(shell, ui, target),
        Page::Playlists => playlist_clicks(shell, ui, target),
        Page::Delete => delete_clicks(shell, ui, target),
        page @ (Page::SongDetails | Page::AboutSong | Page::AboutSource | Page::StreamInfo) => {
            if let Target::Song { song, .. } = target {
                super::song_details::clicks(shell, ui, page, &song);
            }
        }
        Page::SleepTimer => super::sleep_timer::clicks(shell, ui),
        Page::Output => super::play_on::clicks(shell, ui),
    }
}

fn action_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    let (cards, groups) = layout(shell, &target);
    let Some(act) = cards.iter().chain(groups.iter().flatten()).map(|i| i.0).find(|a| ui.clicked(act_id(*a))) else { return };
    // these open a sub view in the same anchored panel instead of creating a new sheet
    let next_page = match act {
        Act::AddToPlaylist => Some(Page::Playlists),
        Act::Delete => Some(Page::Delete),
        Act::SongDetails => Some(Page::SongDetails),
        Act::SleepTimer => Some(Page::SleepTimer),
        Act::Output => Some(Page::Output),
        _ => None,
    };
    if let Some(page) = next_page {
        if page == Page::SongDetails {
            if let Target::Song { song, .. } = &target {
                shell.song_about.prepare(song);
                shell.backend.song_about(song.clone());
            }
        }
        shell.sheet.return_to_actions = true;
        shell.sheet.page = page;
        return;
    }
    // these keep the sheet open while flipping a player toggle in place
    if matches!(act, Act::ToggleYtVideo | Act::ToggleHqCovers) {
        match act {
            Act::ToggleYtVideo => {
                shell.toggle_video_mode();
            }
            Act::ToggleHqCovers => {
                let was = pref_bool(&shell.settings, &["nowPlaying", "canvasBestQuality"], true);
                set_pref(&mut shell.settings, &["nowPlaying", "canvasBestQuality"], json!(!was));
                shell.backend.update_settings(shell.settings.clone());
                let hq = canvas_high_quality(&shell.settings);
                if let Some(song) = shell.current.clone() {
                    if animated_covers_enabled(&shell.settings) {
                        shell.backend.canvas(song.clone(), hq);
                    }
                    if shell.video_mode {
                        shell.video_loading = true;
                        shell.backend.video_stream(song, shell.video_quality);
                    }
                }
            }
            _ => {}
        }
        return;
    }
    shell.sheet.open = false;
    match (act, &target) {
        (Act::Download, Target::Song { song, .. }) => match song.source.as_deref() {
            Some(s) if s.starts_with("link:") => {
                shell.backend.save_from_device(song.clone());
                shell.toast("Copying from the phone...".into());
            }
            Some("local") => shell.toast("This song is already stored on this device.".into()),
            _ => {
                let hq = super::settings_prefs::high_quality_stream(&shell.settings);
                shell.backend.download_song(song.clone(), hq);
            }
        },
        (Act::PlayNext, Target::Song { song, .. }) => {
            let again = shell.current.as_ref().is_some_and(|c| c.id == song.id);
            shell.play_next(song.clone());
            shell.toast(if again { "It'll play again right after this." } else { "It'll play next." }.into());
        }
        (Act::AddToQueue, Target::Song { song, .. }) => {
            shell.add_to_queue(song.clone());
            shell.toast("Added to the end of the queue.".into());
        }
        (Act::StartRadio, Target::Song { song, .. }) => {
            // the playing song keeps going with its radio behind it, and any other song starts its own
            if shell.current.as_ref().is_some_and(|c| c.id == song.id) {
                shell.start_radio();
            } else {
                shell.pick(song.clone());
            }
            shell.toast("Starting a radio from this song.".into());
        }
        (Act::AudioLab, _) => {
            shell.full_open = false;
            shell.settings_ui.open = true;
            shell.settings_ui.category = super::settings_prefs::Category::AudioLab;
            shell.settings_ui.phone_page = true;
            shell.settings_ui.audio_lab_sub = None;
        }
        (Act::Share, _) => share(shell, &target),
        (Act::ViewAlbum, Target::Song { song, .. }) => match song.album.clone() {
            Some(album) => {
                shell.full_open = false;
                shell.open(Opened { id: CollectionId::Album(album.id), title: album.name, cover: Some(song.thumbnail.clone()) }, ui.clicked_rect());
            }
            None => shell.toast("This song isn't part of an album.".into()),
        },
        (Act::ViewArtist, _) => {
            let artists = match &target {
                Target::Song { song, .. } => song.artists.clone(),
                Target::Album(album) => album.artists.clone(),
                _ => Vec::new(),
            };
            match artists.into_iter().find(|a| a.id.is_some()) {
                Some(a) => {
                    shell.full_open = false;
                    shell.open_artist(a.id.unwrap_or_default(), a.name, ui.clicked_rect());
                }
                None => shell.toast("This artist doesn't have a page on YouTube Music.".into()),
            }
        }
        (Act::RemoveFromPlaylist, Target::Song { song, playlist: Some(playlist_id), .. }) => {
            shell.backend.playlist(PlaylistEdit::Remove { song_id: song.id.clone(), playlist_id: playlist_id.clone() });
        }
        (Act::RemoveFromQueue, Target::Song { song, queued: Some(at), .. }) => {
            // the queue may have moved on since the sheet opened, so the song is found again by id
            let still_there = shell.queue.get(*at).is_some_and(|s| s.id == song.id);
            let spot = if still_there { Some(*at) } else { shell.queue.iter().enumerate().skip(shell.index + 1).find(|(_, s)| s.id == song.id).map(|(i, _)| i) };
            if let Some(spot) = spot {
                shell.remove_from_queue(spot);
                shell.toast("Taken out of the queue.".into());
            }
        }
        (Act::Pin, Target::Own { id, .. }) => shell.backend.playlist(PlaylistEdit::TogglePin(id.clone())),
        (Act::InMyPlaylists, Target::Own { id, .. }) => shell.backend.playlist(PlaylistEdit::ToggleInMine(id.clone())),
        (Act::Edit, Target::Own { id, .. }) => super::playlist_form::open_edit(shell, id),
        (Act::Play, _) => with_songs(shell, &target, Then::Play),
        (Act::Shuffle, _) => with_songs(shell, &target, Then::Shuffle),
        (Act::PlayNext, _) => with_songs(shell, &target, Then::PlayNext),
        (Act::AddToQueue, _) => with_songs(shell, &target, Then::AddToQueue),
        (Act::StartRadio, _) => with_songs(shell, &target, Then::Radio),
        (Act::ShareLyrics, _) => {
            let sung = super::lyrics::sung_line(&shell.lyrics, shell.lyrics_clock()).unwrap_or(0);
            super::share_lyrics::ShareLyricsUi::open_from_shell(shell, sung);
        }
        _ => {}
    }
}

// the picker's clicks, back, a new playlist made with these songs, or one of yours
fn playlist_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    if ui.clicked(id("sheet-back")) {
        shell.sheet.page = Page::Actions;
        return;
    }
    if ui.clicked(id("sheet-create")) {
        shell.sheet.open = false;
        with_songs(shell, &target, Then::NewPlaylist);
        return;
    }
    let lists = writable_playlists(shell, &target);
    if let Some((pid, pname)) = lists.into_iter().enumerate().find(|(i, _)| ui.clicked(id_at("sheet-list", *i))).map(|(_, l)| l) {
        shell.sheet.open = false;
        with_songs(shell, &target, Then::AddTo(pid, pname));
    }
}

fn delete_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    if ui.clicked(id("sheet-back")) || ui.clicked(id("sheet-cancel")) {
        shell.sheet.page = Page::Actions;
        return;
    }
    if let (true, Target::Own { id: playlist_id, .. }) = (ui.clicked(id("sheet-confirm")), &target) {
        shell.sheet.open = false;
        shell.backend.playlist(PlaylistEdit::Delete(playlist_id.clone()));
    }
}

// the playlists made on this computer, leaving out the one the sheet is about (the ones mirrored from a phone can't take new songs here)
fn writable_playlists(shell: &Shell, target: &Target) -> Vec<(String, String)> {
    let skip = match target {
        Target::Own { id, .. } => Some(id.as_str()),
        _ => None,
    };
    let Some(snap) = shell.library.snapshot() else { return Vec::new() };
    snap.playlists.iter().filter(|p| p.device_id.is_none() && Some(p.id.as_str()) != skip).map(|p| (p.id.clone(), p.name.clone())).collect()
}

fn share(shell: &mut Shell, target: &Target) {
    let link = match target {
        Target::Song { song, .. } => format!("https://cxshcolu.me/cadenza?track={}", song.id),
        Target::Album(album) => match &album.playlist_id {
            Some(list) => format!("https://music.youtube.com/playlist?list={list}"),
            None => format!("https://music.youtube.com/browse/{}", album.browse_id),
        },
        Target::Playlist(p) => format!("https://music.youtube.com/playlist?list={}", p.id.strip_prefix("VL").unwrap_or(&p.id)),
        Target::Artist { id, .. } => format!("https://music.youtube.com/channel/{id}"),
        Target::Own { id, name, .. } => {
            let ids: Vec<String> = shell
                .library
                .snapshot()
                .and_then(|snap| snap.playlists.iter().find(|p| p.id == *id))
                .map(|p| p.song_ids.iter().take(50).cloned().collect())
                .unwrap_or_default();
            if ids.is_empty() {
                return shell.toast("Add at least one song to share this playlist.".into());
            }
            let safe_name = name.replace(' ', "+").replace('&', "and");
            format!("https://cxshcolu.me/cadenza?pl={safe_name}&ids={}", ids.join(","))
        }
        Target::OutputOnly => return,
    };
    let copied = crate::system::copy_text(link);
    shell.toast(if copied { "Shareable Cadenza link copied." } else { "Couldn't copy the link. Try again in a moment." }.into());
}

// does then with the target's songs, straight away for a song or a collection that's already open, otherwise once they've loaded
fn with_songs(shell: &mut Shell, target: &Target, then: Then) {
    let waiting = match target {
        Target::Song { song, .. } => return finish(shell, vec![song.clone()], then),
        Target::Album(album) => Waiting::Collection(CollectionId::Album(album.browse_id.clone())),
        Target::Playlist(p) => Waiting::Collection(CollectionId::Playlist(p.id.clone())),
        Target::Own { id, .. } => Waiting::Collection(CollectionId::Playlist(id.clone())),
        Target::Artist { id, .. } => Waiting::Artist(id.clone()),
        Target::OutputOnly => return,
    };
    if let Waiting::Collection(cid) = &waiting {
        let open = shell.route.as_ref().filter(|r| r.opened.id == *cid).and_then(|r| r.loaded.as_ref()).and_then(|l| l.as_ref().ok());
        if let Some(songs) = open.map(|c| c.songs.clone()) {
            return finish(shell, songs, then);
        }
    }
    match &waiting {
        Waiting::Collection(cid) => shell.backend.collection(cid.clone()),
        Waiting::Artist(artist_id) => shell.backend.artist(artist_id),
    }
    shell.sheet.pending = Some((waiting, then));
}

// an album's or playlist's songs came in, and a sheet may be waiting on them
pub(super) fn collection_arrived(shell: &mut Shell, cid: &CollectionId, songs: Option<Vec<SongItem>>) {
    arrived(shell, &Waiting::Collection(cid.clone()), songs);
}

pub(super) fn artist_arrived(shell: &mut Shell, artist_id: &str, songs: Option<Vec<SongItem>>) {
    arrived(shell, &Waiting::Artist(artist_id.to_string()), songs);
}

fn arrived(shell: &mut Shell, what: &Waiting, songs: Option<Vec<SongItem>>) {
    if shell.sheet.pending.as_ref().is_none_or(|(w, _)| w != what) {
        return;
    }
    let Some((_, then)) = shell.sheet.pending.take() else { return };
    match songs {
        Some(songs) => finish(shell, songs, then),
        None => shell.toast("Couldn't load the songs. Check your connection and try again.".into()),
    }
}

fn finish(shell: &mut Shell, songs: Vec<SongItem>, then: Then) {
    let Some(first) = songs.first().cloned() else {
        return shell.toast("nothing here".into());
    };
    let count = songs.len();
    match then {
        Then::Play => shell.play_list(songs, 0),
        Then::Shuffle => {
            shell.play_list(songs, 0);
            shell.set_shuffle(true);
        }
        Then::PlayNext => {
            // each one goes straight after the playing song, so going backwards keeps them in order
            for song in songs.into_iter().rev() {
                shell.play_next(song);
            }
            shell.toast(if count == 1 { "It'll play next.".into() } else { format!("{count} songs will play next.") });
        }
        Then::AddToQueue => {
            for song in songs {
                shell.add_to_queue(song);
            }
            shell.toast(if count == 1 { "Added to the end of the queue.".into() } else { format!("Added {count} songs to the queue.") });
        }
        Then::Radio => {
            shell.pick(first);
            shell.toast("Starting a radio.".into());
        }
        Then::AddTo(playlist_id, name) => shell.backend.playlist(PlaylistEdit::AddAll { songs, playlist_id, name }),
        Then::NewPlaylist => super::playlist_form::open_new(shell, songs),
    }
}

// under its button (or the pointer) when there's room, above it otherwise, left aligned for left side anchors and right aligned for right side anchors
pub(super) fn place(ui: &Ui, anchor: Id, at: Option<(f32, f32)>, w: f32, h: f32, width: f32, ph: f32) -> (Rect, f32) {
    let anchor = match at {
        Some((x, y)) => Rect::new(x + width, y, 0.0, 0.0),
        None => ui.rect(anchor).unwrap_or(Rect::new(w - 64.0, h - 128.0, 36.0, 36.0)),
    };
    let below = anchor.bottom() + 8.0 + ph <= h - 16.0;
    let y = if below { anchor.bottom() + 8.0 } else { (anchor.y - 10.0 - ph).max(16.0) };
    let x = if at.is_none() && anchor.x + anchor.w * 0.5 < w * 0.5 { anchor.x } else { anchor.right() - width };
    let rect = Rect::new(x.clamp(16.0, (w - width - 16.0).max(16.0)), y, width, ph);
    (rect, if below { -1.0 } else { 1.0 })
}

// the sheet's own card, rising a little toward where it opened from as it fades in
pub(super) fn panel<'a>(me: Id, open: f32, rise: f32, width: f32, ph: f32, pad: f32) -> El<'a> {
    let liquid = crate::theme::is_liquid_glass();
    let mut p = col()
        .id(me)
        .w_full()
        .h_full()
        .p(pad)
        .gap(GAP)
        .radius(18.0);
    if liquid {
        p = p
            .glass(crate::theme::liquid_blur(), crate::theme::liquid_sat())
            .bg(crate::theme::liquid_modal_tint())
            .stroke(1.0, crate::theme::liquid_rim());
    } else {
        p = p
            .bg(PANEL)
            .stroke(1.0, Color::WHITE.with_alpha(0.08));
    }
    p.shadow(16.0, 40.0, Color::BLACK.with_alpha(if liquid { 0.36 } else { 0.50 }))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(width * 0.025 * (1.0 - open), rise * ph * 0.035 * (1.0 - open))
}

// a light dim, and a click anywhere outside puts the sheet away
pub(super) fn scrim(ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, me: Id, open: f32, w: f32, h: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    let dim = if crate::theme::is_liquid_glass() { 0.14 } else { 0.30 };
    scene.fill(full, 0.0, Color::BLACK.with_alpha(dim * open));
    ui.render(scene, text_system, div().id(me).w_full().h_full(), full);
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, scale: f32) {
    let showing = shell.sheet.open;
    let open = ui.flag(id("sheet"), showing, if showing { 0.32 } else { 0.22 });
    if open < 0.001 {
        return;
    }
    let Some(target) = shell.sheet.target.clone() else { return };
    let page = shell.sheet.page;
    let show_back = shell.sheet.return_to_actions;
    let anchor = shell.sheet.anchor;
    let at = shell.sheet.at;
    scrim(ui, scene, text_system, id("sheet-scrim"), open, w, h);
    let width = match page {
        Page::Actions | Page::Playlists | Page::Delete => WIDTH,
        Page::SongDetails | Page::AboutSource | Page::SleepTimer | Page::Output => 320.0,
        Page::AboutSong | Page::StreamInfo => 360.0,
    }
    .min((w - 32.0).max(260.0));
    let (body, ph) = match page {
        Page::Actions => actions(shell, ui, &target),
        Page::Playlists => playlists(shell, ui, &target),
        Page::Delete => confirm_delete(ui, &target),
        Page::SongDetails | Page::AboutSong | Page::AboutSource | Page::StreamInfo => match &target {
            Target::Song { song, .. } => super::song_details::build(shell, ui, page, song, show_back, scale),
            _ => (Vec::new(), 120.0),
        },
        Page::SleepTimer => super::sleep_timer::build(shell, ui, show_back),
        Page::Output => super::play_on::build(shell, ui, show_back),
    };
    let clamped = ph.min((h - if shell.phone { 120.0 } else { 96.0 }).max(240.0));
    let scrollable = ph > clamped || matches!(page, Page::AboutSong | Page::StreamInfo | Page::SongDetails | Page::SleepTimer | Page::Output);
    let inner = if scrollable {
        col().scroll_y(id("sheet-scroll")).w_full().grow(1.0).min_h(0.0).gap(GAP).children(body)
    } else {
        col().w_full().gap(GAP).children(body)
    };
    if shell.phone {
        // Native mobile Vitro Liquid Glass bottom sheet: smooth slide-up from off-screen + interactive pull-down handle to dismiss
        let sheet_w = (w - 20.0).max(260.0);
        let sheet_h = (clamped + 24.0).min(h - shell.insets.top - 48.0);
        let bottom_gap = (shell.insets.bottom - 2.0).max(12.0);
        let rect = Rect::new(10.0, h - bottom_gap - sheet_h, sheet_w, sheet_h);

        let at_top = ui.scroll_offset(id("sheet-scroll")) <= 1.5;
        let dy = ui.input.raw_scroll_y();
        let touching = ui.input.touching;
        let dt = ui.dt();
        let (sheet_pull, ate_scroll) = {
            let p: &mut f32 = ui.memory(id("sheet-pull-down"));
            let mut eat = false;
            if !showing {
                *p = 0.0;
            } else if touching {
                if *p > 0.0 {
                    *p = (*p - dy).max(0.0);
                    eat = true;
                } else if at_top && dy < 0.0 {
                    *p = (-dy).max(0.0);
                    eat = true;
                }
            } else if *p > 0.0 {
                if *p > 86.0 {
                    shell.sheet.open = false;
                    *p = 0.0;
                } else {
                    *p *= (-dt * 16.0).exp();
                    if *p < 0.5 {
                        *p = 0.0;
                    }
                }
            }
            (*p, eat)
        };
        if ate_scroll {
            ui.input.scroll_direct = 0.0;
        }
        if sheet_pull > 0.0 {
            ui.keep_moving();
        }

        let liquid = crate::theme::is_liquid_glass();
        let handle = row().w_full().h(20.0).center().margin(0.0, 0.0, 2.0, 0.0).child(
            div().size(40.0, 4.5).radius(2.25).bg(Color::WHITE.with_alpha(0.36)),
        );
        let mut sheet = col()
            .id(id("sheet-panel"))
            .w_full()
            .h_full()
            .p(14.0)
            .gap(GAP)
            .radius(22.0);
        if liquid {
            sheet = sheet
                .glass(crate::theme::liquid_blur().min(18.0), crate::theme::liquid_sat())
                .bg(Color::hex(0x101420).with_alpha(0.78))
                .stroke(1.15, crate::theme::liquid_rim());
        } else {
            sheet = sheet.bg(PANEL).stroke(1.0, Color::WHITE.with_alpha(0.10));
        }
        let slide_y = (sheet_h + bottom_gap + 20.0) * (1.0 - open) + sheet_pull;
        let moved_rect = Rect::new(rect.x, rect.y + slide_y, rect.w, rect.h);
        let sheet = sheet
            .shadow(16.0, 44.0, Color::BLACK.with_alpha(0.55))
            .clip()
            .opacity(open)
            .child(handle)
            .child(inner);
        ui.render(scene, text_system, sheet, moved_rect);
        return;
    }
    let (rect, rise) = place(ui, anchor, at, w, h, width, clamped);
    let sheet = panel(id("sheet-panel"), open, rise, width, clamped, PAD).child(inner);
    ui.render(scene, text_system, sheet, rect);
}

fn actions<'a>(shell: &Shell, ui: &mut Ui, target: &Target) -> (Vec<El<'a>>, f32) {
    let (cards, groups) = layout(shell, target);
    let rows: usize = groups.iter().map(Vec::len).sum();
    let dividers = groups.len().saturating_sub(1);
    let intra_row_gaps: usize = groups.iter().map(|g| g.len().saturating_sub(1)).sum();
    let mut body = vec![cards.iter().fold(row().gap(6.0), |r, item| r.child(card(ui, *item)))];
    for (gi, group) in groups.iter().enumerate() {
        if gi > 0 {
            body.push(div().w_full().h(1.0).margin(2.0, 4.0, 2.0, 4.0).bg(Color::WHITE.with_alpha(0.07)));
        }
        body.push(group.iter().fold(col().gap(2.0), |list, item| list.child(menu_row(shell, ui, *item))));
    }
    let body_gaps = body.len().saturating_sub(1) as f32 * GAP;
    let ph = PAD * 2.0 + 44.0 + body_gaps + (dividers as f32 * 5.0) + (38.0 * rows as f32) + (intra_row_gaps as f32 * 2.0) + 6.0;
    (body, ph)
}

// the playlist picker, a new one made from these songs up top, then yours
fn playlists<'a>(shell: &mut Shell, ui: &mut Ui, target: &Target) -> (Vec<El<'a>>, f32) {
    let lists = writable_playlists(shell, target);
    let list_h = (lists.len() as f32 * ROW_H).min(ROW_H * 7.0);
    let ph = PAD * 2.0 + HEAD_H + GAP + ROW_H + if lists.is_empty() { 0.0 } else { GAP + list_h };
    let create = id("sheet-create");
    let create_lit = hover(ui, create);
    let new_row = row()
        .id(create)
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .radius(11.0)
        .align_center()
        .bg(TILE.lerp(TILE_LIT, create_lit))
        .child(icon("plus", 15.0, TEXT))
        .child(text("New playlist", bold(13.5, TEXT)));
    let mut body = vec![head(ui, "Add to a playlist"), new_row];
    if !lists.is_empty() {
        let mut list = col().scroll_y(id("sheet-lists")).h(list_h).radius(11.0).bg(TILE).clip();
        for (i, (_, name)) in lists.into_iter().enumerate() {
            let me = id_at("sheet-list", i);
            let lit = hover(ui, me);
            list = list.child(
                row()
                    .id(me)
                    .h(ROW_H)
                    .px(14.0)
                    .gap(12.0)
                    .align_center()
                    .bg(TILE_LIT.with_alpha(lit))
                    .child(icon("playlistAdd", 15.0, Color::WHITE.with_alpha(0.85)))
                    .child(text(name, font(13.5, TEXT).lines(1)).grow(1.0).min_w(0.0)),
            );
        }
        body.push(list);
    }
    (body, ph)
}

fn confirm_delete<'a>(ui: &mut Ui, target: &Target) -> (Vec<El<'a>>, f32) {
    let ph = PAD * 2.0 + HEAD_H + GAP + NOTE_H + GAP + ROW_H + GAP + ROW_H;
    let name = match target {
        Target::Own { name, .. } => name.clone(),
        _ => String::new(),
    };
    let note = text(crate::i18n::tr(format!("\u{201c}{name}\u{201d} will be gone from this computer. Its songs stay in your library.").into()), font(13.0, TEXT_SECONDARY).line_height(1.35)).w_full().h(NOTE_H).px(4.0);
    (vec![head(ui, "Delete this playlist?"), note, wide_button(ui, id("sheet-confirm"), "Delete", true, true), wide_button(ui, id("sheet-cancel"), "Keep it", true, false)], ph)
}

// a back button and the form's title
pub(super) fn head<'a>(ui: &mut Ui, title: &'static str) -> El<'a> {
    let back = id("sheet-back");
    let lit = hover(ui, back);
    row()
        .h(HEAD_H)
        .gap(10.0)
        .align_center()
        .child(row().id(back).size(32.0, 32.0).radius(9.0).center().bg(Color::WHITE.with_alpha(0.08 + 0.08 * lit)).child(icon("arrowLeft", 14.0, TEXT)))
        .child(text(title, bold(14.5, TEXT)))
}

fn wide_button<'a>(ui: &mut Ui, me: Id, label: &'static str, ready: bool, danger: bool) -> El<'a> {
    let lit = if ready { hover(ui, me) } else { 0.0 };
    let press = bounce(ui, me, 1.0, 0.97);
    let (bg, fg) = match (ready, danger) {
        (false, _) => (TILE, Color::WHITE.with_alpha(0.4)),
        (true, true) => (Color::rgba(1.0, 0.35, 0.35, 0.16 + 0.08 * lit), DANGER),
        (true, false) => (TILE.lerp(TILE_LIT, lit), TEXT),
    };
    row().id(me).h(ROW_H).radius(10.0).center().bg(bg).scale(press).child(text(label, bold(13.5, fg)))
}

// sleek horizontal quick-action chip with accent icon badge
fn card<'a>(ui: &mut Ui, Item(act, glyph, name): Item) -> El<'a> {
    let me = act_id(act);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.96);
    let acc = crate::theme::accent();
    row()
        .id(me)
        .grow(1.0)
        .h(44.0)
        .px(10.0)
        .gap(9.0)
        .radius(10.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.06 + 0.08 * lit))
        .stroke(1.0, Color::WHITE.with_alpha(0.08 + 0.08 * lit))
        .scale(press)
        .child(
            row()
                .size(26.0, 26.0)
                .radius(7.0)
                .center()
                .no_shrink()
                .bg(acc.with_alpha(0.16))
                .child(icon(glyph, 13.5, acc)),
        )
        .child(text(name, bold(12.5, TEXT).lines(1)).min_w(0.0))
}

fn menu_row<'a>(shell: &Shell, ui: &mut Ui, Item(act, glyph, name): Item) -> El<'a> {
    let me = act_id(act);
    let lit = hover(ui, me);
    let tint = if matches!(act, Act::Delete) { DANGER } else { TEXT };
    let acc = crate::theme::accent();
    let badge: Option<(String, bool)> = match act {
        Act::ToggleYtVideo => {
            let on = shell.video_mode;
            Some((if on { "On".into() } else { "Off".into() }, on))
        }
        Act::ToggleHqCovers => {
            let hq = canvas_high_quality(&shell.settings);
            Some((if hq { "Best".into() } else { "Light".into() }, hq))
        }
        Act::SleepTimer => shell.sleep_timer.badge().map(|b| (b, true)),
        Act::ShareLyrics => {
            let seen = pref_bool(&shell.settings, &["ui", "shareLyricsSeen"], false);
            if !seen {
                Some(("New".into(), true))
            } else {
                None
            }
        }
        _ => None,
    };
    let mut line = row()
        .id(me)
        .h(38.0)
        .px(10.0)
        .gap(10.0)
        .radius(9.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.07 * lit))
        .child(icon(glyph, 15.0, tint.with_alpha(0.75 + 0.25 * lit)))
        .child(text(name, font(13.0, tint)).grow(1.0).min_w(0.0));
    if let Some((label, active)) = badge {
        line = line.child(
            row()
                .px(8.0)
                .py(3.0)
                .radius(6.0)
                .no_shrink()
                .bg(if active { acc } else { Color::WHITE.with_alpha(0.08) })
                .child(text(label, bold(10.5, if active { crate::theme::BG } else { TEXT_SECONDARY }))),
        );
    }
    line
}
