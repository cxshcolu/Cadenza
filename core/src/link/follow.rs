// the settings that follow a controller onto whatever it steers, in the words the phone uses for them, so either side can win on the other

use crate::library::AppSettings;
use serde_json::{json, Map, Value};

// what this computer's settings say, for each one a phone has too
pub fn values(s: &AppSettings) -> Map<String, Value> {
    let flag = |path: &[&str], default: bool| pref(s, path).and_then(Value::as_bool).unwrap_or(default);
    let transition = pref(s, &["playback", "transition"]).and_then(Value::as_str).unwrap_or("gapless");
    let seconds = pref(s, &["playback", "crossfadeSecs"]).and_then(Value::as_f64).unwrap_or(6.0).clamp(1.0, 12.0);
    let quality = match s.audio_quality.as_str() {
        "high" => "HIGH",
        "low" => "LOW",
        _ => "AUTO",
    };
    let mut out = Map::new();
    out.insert("normalize".into(), json!(s.normalize_volume));
    out.insert("skipSilence".into(), json!(flag(&["playback", "skipSilence"], false)));
    out.insert("autoplay".into(), json!(flag(&["playback", "autoplay"], true)));
    out.insert("pauseOnMute".into(), json!(flag(&["playback", "pauseOnMute"], false)));
    out.insert("rememberState".into(), json!(flag(&["playback", "rememberState"], true)));
    out.insert("keepShuffle".into(), json!(flag(&["playback", "persistentShuffle"], false)));
    out.insert("transition".into(), json!(if transition == "crossfade" { "MANUAL_CROSSFADE" } else { "OFF" }));
    out.insert("crossfadeSeconds".into(), json!(seconds));
    out.insert("audioQuality".into(), json!(quality));
    out.insert("dataSaver".into(), json!(flag(&["behavior", "dataSaver"], false)));
    out.insert("eq".into(), json!(flag(&["audioLab", "eq", "enabled"], false)));
    out.insert("hideExplicit".into(), json!(s.hide_explicit));
    out.insert("lyricsBlur".into(), json!(s.lyrics_blur));
    out.insert("animatedCovers".into(), json!(flag(&["nowPlaying", "animatedCovers"], true)));
    out.insert("animatedCoversBest".into(), json!(flag(&["nowPlaying", "canvasBestQuality"], true)));
    out.insert("videoBackground".into(), json!(flag(&["nowPlaying", "ytVideoBackground"], false)));
    out
}

// a controller's values land here, keys this computer doesn't have are let go, and true when anything really changed
pub fn apply(s: &mut AppSettings, values: &Map<String, Value>) -> bool {
    let before = serde_json::to_value(&*s).unwrap_or(Value::Null);
    for (key, value) in values {
        apply_one(s, key, value);
    }
    serde_json::to_value(&*s).unwrap_or(Value::Null) != before
}

// false when the key isn't one that follows, so an older single-key call can still try the rest
pub fn apply_one(s: &mut AppSettings, key: &str, value: &Value) -> bool {
    let on = value.as_bool();
    let word = value.as_str();
    match (key, on, word) {
        ("normalize", Some(v), _) => s.normalize_volume = v,
        ("skipSilence", Some(v), _) => set_pref(s, &["playback", "skipSilence"], json!(v)),
        ("autoplay", Some(v), _) => set_pref(s, &["playback", "autoplay"], json!(v)),
        ("pauseOnMute", Some(v), _) => set_pref(s, &["playback", "pauseOnMute"], json!(v)),
        ("rememberState", Some(v), _) => set_pref(s, &["playback", "rememberState"], json!(v)),
        ("keepShuffle", Some(v), _) => set_pref(s, &["playback", "persistentShuffle"], json!(v)),
        // auto crossfade and crossmix are both songs blending, which this computer only does one way
        ("transition", _, Some(v)) => set_pref(s, &["playback", "transition"], json!(if v == "OFF" { "gapless" } else { "crossfade" })),
        ("crossfadeSeconds", _, _) => match value.as_f64() {
            Some(v) => set_pref(s, &["playback", "crossfadeSecs"], json!(v.clamp(1.0, 12.0).round())),
            None => return false,
        },
        // medium sits between this computer's two, and auto picks between them by itself
        ("audioQuality", _, Some(v)) => {
            let quality = match v {
                "HIGH" => "high",
                "LOW" => "low",
                _ => "auto",
            };
            s.audio_quality = quality.into();
            s.high_quality_audio = quality != "low";
        }
        ("dataSaver", Some(v), _) => set_pref(s, &["behavior", "dataSaver"], json!(v)),
        ("eq", Some(v), _) => set_pref(s, &["audioLab", "eq", "enabled"], json!(v)),
        ("hideExplicit", Some(v), _) => s.hide_explicit = v,
        ("lyricsBlur", Some(v), _) => s.lyrics_blur = v,
        ("animatedCovers", Some(v), _) => set_pref(s, &["nowPlaying", "animatedCovers"], json!(v)),
        ("animatedCoversBest", Some(v), _) => set_pref(s, &["nowPlaying", "canvasBestQuality"], json!(v)),
        ("videoBackground", Some(v), _) => set_pref(s, &["nowPlaying", "ytVideoBackground"], json!(v)),
        _ => return false,
    }
    true
}

// only what differs from what the other side already took
pub fn changed(now: &Map<String, Value>, landed: &Map<String, Value>) -> Map<String, Value> {
    now.iter().filter(|(key, value)| landed.get(*key) != Some(*value)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn pref<'a>(s: &'a AppSettings, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(&s.prefs, |at, key| at.get(*key))
}

// the same shape the window's own settings write, so either side reads it back the same
fn set_pref(s: &mut AppSettings, path: &[&str], value: Value) {
    if !s.prefs.is_object() {
        s.prefs = json!({});
    }
    let mut at = &mut s.prefs;
    for key in &path[..path.len().saturating_sub(1)] {
        if !at.get(*key).is_some_and(Value::is_object) {
            at[*key] = json!({});
        }
        at = &mut at[*key];
    }
    if let Some(last) = path.last() {
        at[*last] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back_the_same_after_a_round_trip() {
        let mut here = AppSettings::default();
        set_pref(&mut here, &["playback", "transition"], json!("crossfade"));
        set_pref(&mut here, &["playback", "crossfadeSecs"], json!(8.0));
        here.audio_quality = "low".into();
        let sent = values(&here);
        let mut there = AppSettings::default();
        assert!(apply(&mut there, &sent));
        assert_eq!(values(&there), sent);
        assert!(!apply(&mut there, &sent));
    }

    #[test]
    fn a_phone_only_mode_lands_on_the_closest_one_here() {
        let mut s = AppSettings::default();
        let mut sent = Map::new();
        sent.insert("transition".into(), json!("CROSSMIX"));
        sent.insert("audioQuality".into(), json!("MEDIUM"));
        sent.insert("playerStyle".into(), json!("FLAGSHIP"));
        apply(&mut s, &sent);
        assert_eq!(values(&s)["transition"], json!("MANUAL_CROSSFADE"));
        assert_eq!(s.audio_quality, "auto");
    }
}
