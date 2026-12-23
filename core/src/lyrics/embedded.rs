// reads embedded lyrics tags (USLT / LYRICS) from local audio files via lofty

use crate::lyrics::models::{Lyrics, LyricsProvider};
use crate::lyrics::parser::LyricsParser;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::ItemKey;
use std::path::Path;

pub fn read_embedded(path: &Path) -> Option<Lyrics> {
    let tagged = Probe::open(path).ok()?.read().ok()?;
    let raw = tagged
        .tags()
        .iter()
        .find_map(|tag| tag.get_string(ItemKey::Lyrics).map(str::to_string))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut lyrics = LyricsParser::parse(trimmed, LyricsProvider::Module)
        .or_else(|| LyricsParser::plain(trimmed, LyricsProvider::Module))?;
    lyrics.provider_name = "Embedded".into();
    (!lyrics.lines.is_empty()).then_some(lyrics)
}
