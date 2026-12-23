// readings written in hangul instead of latin letters, for people who read korean: japanese romaji and chinese pinyin turned into how they sound, same rules as the phone's HangulReading.kt

const G: u32 = 0;
const N: u32 = 2;
const D: u32 = 3;
const R: u32 = 5;
const M: u32 = 6;
const B: u32 = 7;
const S: u32 = 9;
const SS: u32 = 10;
const O: u32 = 11;
const J: u32 = 12;
const JJ: u32 = 13;
const CH: u32 = 14;
const K: u32 = 15;
const T: u32 = 16;
const P: u32 = 17;
const H: u32 = 18;
const JONG_N: u32 = 4;
const JONG_S: u32 = 19;

fn syllable(cho: u32, jung: u32, jong: u32) -> char {
    char::from_u32(0xAC00 + (cho * 21 + jung) * 28 + jong).unwrap_or('?')
}

fn vowel_index(vowel: char, glide: Option<char>) -> u32 {
    match (glide, vowel) {
        (Some('y'), 'a') => 2,
        (Some('y'), 'u') => 17,
        (Some('y'), 'o') => 12,
        (Some('y'), 'e') => 7,
        (Some('y'), _) => 20,
        (Some('w'), 'a') => 9,
        (Some('w'), 'i') => 16,
        (Some('w'), 'e') => 15,
        (Some('w'), 'o') => 14,
        (Some('w'), _) => 13,
        (_, 'a') => 0,
        (_, 'i') => 20,
        (_, 'u') => 13,
        (_, 'e') => 5,
        _ => 8,
    }
}

const ONSETS: [&str; 34] = [
    "ts", "sh", "ch", "ky", "gy", "ny", "hy", "my", "ry", "by", "py", "dy", "ty", "fy", "vy", "kw", "gw", "k", "g", "s", "z", "j", "t", "d", "n", "h",
    "f", "b", "p", "m", "y", "r", "w", "v",
];

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o')
}

// adds a final consonant to the last syllable written, false when there's no open syllable to take it
fn add_jong(out: &mut String, jong: u32) -> bool {
    let Some(last) = out.chars().last() else { return false };
    let code = last as u32;
    if !(0xAC00..=0xD7A3).contains(&code) || (code - 0xAC00) % 28 != 0 {
        return false;
    }
    out.pop();
    out.push(char::from_u32(code + jong).unwrap_or(last));
    true
}

// japanese hepburn as romanize.rs writes it: kya -> 캬, tsu -> 츠, a doubled consonant (kk, tch) -> ㅅ under the syllable before, a lone n -> ㄴ
pub fn from_romaji(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() * 2);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if !c.is_ascii_lowercase() {
            out.push(c);
            i += 1;
            continue;
        }
        let next = chars.get(i + 1).copied();
        if c == 'n' && next.is_none_or(|n| !is_vowel(n) && n != 'y') {
            if !add_jong(&mut out, JONG_N) {
                out.push('응');
            }
            i += 1;
            continue;
        }
        if !is_vowel(c) && (Some(c) == next || (c == 't' && next == Some('c'))) {
            add_jong(&mut out, JONG_S);
            i += 1;
            continue;
        }
        if is_vowel(c) {
            // ああ is sung twice, so a repeated vowel stays; long vowels come in as a dash and pass through as one
            out.push(syllable(O, vowel_index(c, None), 0));
            i += 1;
            continue;
        }
        let rest: String = chars[i..].iter().collect();
        let Some(onset) = ONSETS.iter().find(|o| rest.starts_with(**o)) else {
            out.push(c);
            i += 1;
            continue;
        };
        let len = onset.chars().count();
        // a consonant with no vowel is a small tsu at the end of a word (待っ+て comes in as matt), said as ㅅ under the syllable before, never left as a latin letter
        let Some(vowel) = chars.get(i + len).copied().filter(|v| is_vowel(*v)) else {
            add_jong(&mut out, JONG_S);
            i += len;
            continue;
        };
        let mut glide = if len == 2 && matches!(onset.as_bytes()[1], b'y' | b'w') { Some(onset.as_bytes()[1] as char) } else { None };
        if *onset == "y" || *onset == "w" {
            glide = Some(onset.as_bytes()[0] as char);
        }
        // を comes out as wo but is said o
        if *onset == "w" && vowel == 'o' {
            glide = None;
        }
        // sh says shi as 시 and sha as 샤
        if *onset == "sh" && vowel != 'i' {
            glide = Some('y');
        }
        let cho = match onset.as_bytes()[0] {
            b'k' => K,
            b'g' => G,
            b'z' | b'j' => J,
            b'd' => D,
            b'n' => N,
            b'h' => H,
            b'b' | b'v' => B,
            b'p' => P,
            b'm' => M,
            b'r' => R,
            b's' => S,
            b't' if *onset == "ts" => CH,
            b't' => T,
            b'c' => CH,
            b'f' if vowel == 'u' => H,
            b'f' => P,
            _ => O,
        };
        let jung = if vowel == 'u' && glide.is_none() && matches!(*onset, "s" | "z" | "ts") { 18 } else { vowel_index(vowel, glide) };
        out.push(syllable(cho, jung, 0));
        i += len + 1;
    }
    out
}

const INITIALS: [(&str, u32); 21] = [
    ("zh", J), ("ch", CH), ("sh", S), ("b", B), ("p", P), ("m", M), ("f", P), ("d", D), ("t", T), ("n", N), ("l", R), ("g", G), ("k", K), ("h", H),
    ("j", J), ("q", CH), ("x", S), ("r", R), ("z", JJ), ("c", CH), ("s", SS),
];

// finals written as if they had no initial, the initial replaces the ㅇ of the first syllable
fn final_of(f: &str) -> Option<&'static str> {
    Some(match f {
        "a" => "아", "o" => "오", "e" => "어", "i" => "이", "u" => "우", "v" | "ü" => "위",
        "ai" => "아이", "ei" => "에이", "ao" => "아오", "ou" => "어우", "an" => "안", "en" => "언",
        "ang" => "앙", "eng" => "엉", "ong" => "웅", "er" => "얼",
        "ia" => "야", "ie" => "예", "iao" => "야오", "iu" => "유", "ian" => "옌", "in" => "인",
        "iang" => "양", "ing" => "잉", "iong" => "융",
        "ua" => "와", "uo" => "워", "uai" => "와이", "ui" => "웨이", "uan" => "완", "un" => "운",
        "uang" => "왕", "ueng" => "웡", "ue" | "ve" | "üe" => "웨", "van" => "위안", "vn" => "윈",
        _ => return None,
    })
}

// y and w syllables have no initial of their own
fn whole_of(s: &str) -> Option<&'static str> {
    Some(match s {
        "ya" => "야", "ye" => "예", "yao" => "야오", "you" => "유", "yan" => "옌", "yin" => "인",
        "yang" => "양", "ying" => "잉", "yong" => "융", "yi" => "이", "yu" => "위", "yue" => "웨",
        "yuan" => "위안", "yun" => "윈", "wu" => "우", "wa" => "와", "wo" => "워", "wai" => "와이",
        "wei" => "웨이", "wan" => "완", "wen" => "원", "wang" => "왕", "weng" => "웡",
        _ => return None,
    })
}

fn pinyin_syllable(s: &str) -> Option<String> {
    if let Some(w) = whole_of(s) {
        return Some(w.to_string());
    }
    let Some((initial, cho)) = INITIALS.iter().find(|(i, _)| s.starts_with(i)) else {
        return final_of(s).map(str::to_string);
    };
    let mut fin = s[initial.len()..].to_string();
    // j q x take ü, written u
    if matches!(*initial, "j" | "q" | "x") && fin.starts_with('u') {
        fin = format!("v{}", &fin[1..]);
    }
    // the buzzed i of zhi chi shi ri zi ci si is 으
    let body = if fin == "i" && matches!(*initial, "zh" | "ch" | "sh" | "r" | "z" | "c" | "s") { "으" } else { final_of(&fin)? };
    let mut chars = body.chars();
    let first = chars.next()? as u32 - 0xAC00;
    let mut jung = (first % (21 * 28)) / 28;
    // after ㅈ ㅉ ㅊ korean writes the plain vowel: jia 자, jie 제, jiu 주
    if matches!(*cho, J | JJ | CH) {
        jung = match jung { 2 => 0, 6 => 4, 7 => 5, 12 => 8, 17 => 13, other => other };
    }
    let mut out = String::new();
    out.push(syllable(*cho, jung, first % 28));
    out.extend(chars);
    Some(out)
}

// chinese pinyin (no tone marks) in hangul the way korean writes chinese, syllable by syllable: zhong -> 중, xue -> 쉐
pub fn from_pinyin(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::with_capacity(lower.len() * 2);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(&pinyin_syllable(word).unwrap_or_else(|| word.clone()));
            word.clear();
        }
    };
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c == 'ü' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese() {
        assert_eq!(from_romaji("konnichiha"), "콘니치하");
        assert_eq!(from_romaji("tsuki"), "츠키");
        assert_eq!(from_romaji("gakko"), "갓코");
        assert_eq!(from_romaji("matchi"), "맛치");
        assert_eq!(from_romaji("shishasu"), "시샤스");
        assert_eq!(from_romaji("wo"), "오");
        assert_eq!(from_romaji("aa"), "아아");
        assert_eq!(from_romaji("matt"), "맛");
        assert_eq!(from_romaji("to-kyo-"), "토-쿄-");
        assert_eq!(from_romaji("n"), "응");
    }

    #[test]
    fn chinese() {
        assert_eq!(from_pinyin("zhong"), "중");
        assert_eq!(from_pinyin("xue"), "쉐");
        assert_eq!(from_pinyin("jia"), "자");
        assert_eq!(from_pinyin("shi"), "스");
        assert_eq!(from_pinyin("hao"), "하오");
        assert_eq!(from_pinyin("wo"), "워");
    }
}
