//! The words of a song and when each line of them is sung.
use crate::search::encode;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds from the start.
    pub at: f64,
    /// Empty while nobody sings.
    pub text: String,
}
/// One recording of a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub duration: f64,
    pub lines: Arc<[Line]>,
    script: Script,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Script {
    Latin,
    Han,
    Japanese,
    Korean,
    Cyrillic,
    Other,
}

impl Script {
    // Count once on the worker, not on every media position update.
    fn of(lines: &[Line]) -> Self {
        let mut counts = [0usize; 6];
        for c in lines.iter().flat_map(|l| l.text.chars()).filter(|c| c.is_alphabetic()) {
            let script = match c {
                'A'..='Z' | 'a'..='z' | 'À'..='ɏ' | 'Ḁ'..='ỿ' => Self::Latin,
                '一'..='鿿' | '㐀'..='䶿' => Self::Han,
                'ぁ'..='ヿ' | 'ｦ'..='ﾟ' => Self::Japanese,
                '가'..='힣' | 'ㄱ'..='ㆎ' => Self::Korean,
                'Ѐ'..='ӿ' => Self::Cyrillic,
                _ => Self::Other,
            };
            counts[script as usize] += 1;
        }
        // Japanese commonly uses more kanji than kana.
        if counts[Self::Japanese as usize] > 0 {
            counts[Self::Japanese as usize] += counts[Self::Han as usize];
        }
        [Self::Latin, Self::Han, Self::Japanese, Self::Korean, Self::Cyrillic, Self::Other].into_iter().max_by_key(|s| counts[*s as usize]).unwrap()
    }
}

/// Seconds in `mm:ss`, `mm:ss.xx` or `mm:ss:xx`.
fn time(s: &str) -> Option<f64> {
    let (m, rest) = s.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    let s: f64 = rest.trim().replacen(':', ".", 1).parse().ok()?;
    (s.is_finite() && (0.0..60.0).contains(&s)).then_some(m as f64 * 60.0 + s)
}
/// Lines like `[01:02.50] words`, with several times in front if they are sung again.
pub fn parse(lrc: &str) -> Vec<Line> {
    let lrc = lrc.strip_prefix('\u{feff}').unwrap_or(lrc);
    let (mut out, mut offset) = (vec![], 0.0);
    for l in lrc.lines() {
        let (mut rest, mut times) = (l.trim(), vec![]);
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(t) = time(tag) {
                times.push(t);
            } else if let Some(ms) = tag.strip_prefix("offset:").and_then(|o| o.trim().parse::<i32>().ok()) {
                offset = ms as f64 / 1000.0;
            } else {
                break;
            }
            rest = after.trim_start();
        }
        out.extend(times.into_iter().map(|at| Line { at, text: rest.trim().to_string() }));
    }
    // A positive offset means the words come sooner.
    out.iter_mut().for_each(|l| l.at = (l.at - offset).max(0.0));
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// The title without what shops and video sites add to it.
fn plain(title: &str) -> String {
    const WORDS: [&str; 8] = ["feat", "featuring", "ft", "audio", "áudio", "explicit", "4k", "hd"];
    const BEGINNINGS: [&str; 7] = ["official", "video", "vídeo", "clipe", "lyric", "remaster", "visuali"];
    let extra = |s: &str| {
        let lower = s.to_lowercase();
        let suffix = lower.trim_start_matches(['(', '[']).trim();
        if let Some(source) = suffix.strip_prefix("from ") {
            let source = source.trim();
            return [('"', '"'), ('“', '”'), ('‘', '’'), ('\'', '\'')].iter().any(|&(open, close)| source.strip_prefix(open).and_then(|s| s.strip_suffix(close)).is_some_and(|s| !s.trim().is_empty()));
        }
        lower.split(|c: char| !c.is_alphanumeric()).any(|word| WORDS.contains(&word) || BEGINNINGS.iter().any(|b| word.starts_with(b)))
    };
    let mut t = title.trim().to_string();
    while let Some(open) = t.char_indices().filter(|c| matches!(c.1, '(' | '[')).map(|c| c.0).find(|i| extra(t[*i..].split([')', ']']).next().unwrap_or(""))) {
        let end = t[open..].find([')', ']']).map_or(t.len(), |e| open + e + 1);
        t.replace_range(open..end, "");
    }
    if let Some((song, more)) = t.rsplit_once(" - ") {
        if extra(more) {
            t = song.to_string();
        }
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        title.trim().to_string()
    } else {
        t
    }
}
fn credit(artist: &str) -> &str {
    artist.trim().trim_end_matches(" - Topic").trim_end_matches("VEVO").trim()
}
pub fn searchable(title: &str, artist: &str, duration: f64) -> bool {
    !title.trim().is_empty() && !credit(artist).is_empty() && (duration <= 0.0 || (40.0..1200.0).contains(&duration))
}
/// Where to ask for a song; `None` for what is hardly one.
pub fn address(title: &str, artist: &str, duration: f64) -> Option<String> {
    if !searchable(title, artist, duration) {
        return None;
    }
    let artist = credit(artist);
    // Remove a matching channel prefix before interpreting video labels:
    // a word such as "Video" may itself be part of the title.
    let name = |s: &str| s.split_whitespace().collect::<String>().to_lowercase();
    let (artist, title) = title.split_once(" - ").filter(|(a, song)| !song.trim().is_empty() && name(a) == name(artist)).unwrap_or((artist, title));
    Some(format!("https://lrclib.net/api/search?track_name={}&artist_name={}", encode(&plain(title)), encode(artist.trim())))
}
/// Ask for the full credit first. A comma may be part of a band's name.
pub fn first_credit(title: &str, artist: &str, duration: f64) -> Option<String> {
    let (first, rest) = artist
        .split_once([',', '，', '、', ';'])
        // Apple Music sometimes appends the album to the artist field using
        // an em dash. Keep the displayed metadata, but retry LRCLIB with the
        // actual artist when the full credit has no matching recording.
        .or_else(|| artist.split_once(['—', '–']))?;
    if first.trim().is_empty() || rest.trim().is_empty() {
        return None;
    }
    let title = title.split_once(" - ").filter(|(a, _)| a.trim().eq_ignore_ascii_case(artist.trim())).map_or(title, |(_, song)| song);
    address(title, first.trim(), duration)
}
/// The recordings in an answer that say when each line is sung.
pub fn songs(json: &str) -> Vec<Song> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let song = |x: &Value| {
        let lines = parse(x["syncedLyrics"].as_str()?);
        (lines.len() > 1).then_some(Song { duration: x["duration"].as_f64()?, script: Script::of(&lines), lines: lines.into() })
    };
    v.as_array().into_iter().flatten().filter_map(song).collect()
}
/// The recording that is as long as what is playing. In another one the words would come at the wrong time.
pub fn pick(songs: &[Song], duration: f64) -> Option<&Song> {
    closest(songs, duration, None)
}
pub fn pick_for<'a>(songs: &'a [Song], duration: f64, language: &str) -> Option<&'a Song> {
    let wanted = match language.split('-').next()? {
        "zh" => Script::Han,
        "ja" => Script::Japanese,
        "ko" => Script::Korean,
        "ru" => Script::Cyrillic,
        _ => Script::Latin,
    };
    closest(songs, duration, Some(wanted))
}
fn closest(songs: &[Song], duration: f64, preferred: Option<Script>) -> Option<&Song> {
    let off = |s: &Song| (s.duration - duration).abs();
    let other = |s: &Song| preferred.is_some_and(|p| p != s.script);
    songs.iter().filter(|s| duration > 0.0 && off(s) <= 3.0).min_by(|a, b| other(a).cmp(&other(b)).then_with(|| off(a).total_cmp(&off(b))))
}
/// The line at `t`, unless the first one is still to come.
pub fn line_at(lines: &[Line], t: f64) -> Option<usize> {
    lines.partition_point(|l| l.at <= t).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_leading_bom_is_metadata() {
        let tracks = songs(r#"[{"duration":20,"syncedLyrics":"\ufeff[00:01]a\ufeffb\n[00:02]c"}]"#);
        let lines = &pick(&tracks, 20.).unwrap().lines;
        assert_eq!(lines[0].text, "a\u{feff}b");
        assert_eq!(line_at(lines, 1.), Some(0));
        assert_eq!(line_at(lines, 2.), Some(1));
        assert_eq!(parse("\u{feff}[offset:500]\r\n[00:02]a")[0].at, 1.5);
    }
    #[test]
    fn reads_lines_in_order() {
        let l = parse("[ar:Somebody]\n[00:12.50] First\n[01:02.00][00:30:25] Again \n[00:20.00]\nno time\n[99] [00:61.0] odd\n[00:01.5");
        let want = [(12.5, "First"), (20.0, ""), (30.25, "Again"), (62.0, "Again")];
        assert_eq!(l, want.map(|(at, text)| Line { at, text: text.into() }));
        assert_eq!(parse("[offset:500]\n[00:02.00]a\n[00:00.10]b").iter().map(|l| l.at).collect::<Vec<_>>(), [0.0, 1.5]);
        assert_eq!([0.0, 12.5, 29.0, 500.0].map(|t| line_at(&l, t)), [None, Some(0), Some(1), Some(3)]);
    }
    #[test]
    fn asks_for_the_song_itself() {
        for (title, want) in [
            ("Song (feat. Other) [Official Video]", "Song"),
            ("Song - 2011 Remaster", "Song"),
            ("Song (Part 2)", "Song (Part 2)"),
            ("Song (Defeated)", "Song (Defeated)"),
            ("Song (Remastered 2009) [HD]", "Song"),
            ("Song - Live", "Song - Live"),
            ("Song (From \"A Film\")", "Song"),
            ("Song - From “A Film”", "Song"),
            ("Song [FROM 'A Film']", "Song"),
            ("Song - From The Start", "Song - From The Start"),
            ("Song (From The Vault)", "Song (From The Vault)"),
            ("Song - From \"Unclosed", "Song - From \"Unclosed"),
            ("Canção (Clipe Oficial", "Canção"),
            ("(Official Video)", "(Official Video)"),
        ] {
            assert_eq!(plain(title), want);
        }
        assert_eq!(address("Band - A Song (Official Audio)", "Band - Topic", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=A%20Song&artist_name=Band");
        assert_eq!(address("A Band - Video Games (Official Video)", "ABandVEVO", 200.), address("Video Games", "A Band", 200.));
        assert_eq!((address("Talk", "", 200.0), address("Talk", "Channel", 5000.0), address(" ", "x", 200.0)), (None, None, None));
    }
    #[test]
    fn only_relax_multi_artist_credits() {
        assert_eq!(first_credit("A, B - Track (From \"Movie\")", "A, B", 100.), address("Track", "A", 100.));
        assert_eq!(first_credit("Track", "甲、乙", 100.), address("Track", "甲", 100.));
        assert_eq!(first_credit("champagne problems", "Taylor Swift — evermore (deluxe version)", 244.), address("champagne problems", "Taylor Swift", 244.));
        assert_eq!(first_credit("Track", "Artist – Album", 100.), address("Track", "Artist", 100.));
        assert_eq!(first_credit("Track", "Artist—Album", 100.), address("Track", "Artist", 100.));
        for artist in ["", "Solo", ", B", "A, "] {
            assert!(first_credit("Track", artist, 100.).is_none());
        }
    }
    #[test]
    fn prefer_the_ui_script_only_inside_the_timing_window() {
        let recording = |duration, text: &str| {
            let lines = parse(&format!("[00:01]{text}\n[00:02]{text}"));
            Song { duration, script: Script::of(&lines), lines: lines.into() }
        };
        let all = [recording(100., "abc"), recording(102., "文字"), recording(101., "汉字"), recording(103., "日本語かな"), recording(104., "한글")];
        assert_eq!(pick_for(&all, 100., "zh-cn"), Some(&all[2]));
        assert_eq!(pick_for(&all, 101., "en"), Some(&all[0]));
        assert_eq!(pick_for(&all, 100., "ja"), Some(&all[3]));
        assert_eq!(pick_for(&all, 100., "ko"), Some(&all[0]));
        assert_eq!(pick_for(&all, 101., "ko"), Some(&all[4]));
        assert_eq!(pick_for(&all, 110., "en"), None);
    }
    #[test]
    fn takes_the_recording_of_the_same_length() {
        let s = songs(
            r#"[{"duration":200.0,"syncedLyrics":"[00:01.00]a\n[00:02.00]b"},{"duration":203.4,"syncedLyrics":"[00:03.00]c\n[00:04.00]d"},{"duration":201,"syncedLyrics":null},{"duration":201,"syncedLyrics":""}]"#,
        );
        assert_eq!(s.len(), 2);
        assert_eq!([199.0, 202.9, 210.0, 0.0].map(|d| pick(&s, d).map(|s| s.lines[0].text.as_str())), [Some("a"), Some("c"), None, None]);
        assert!(songs("<html>").is_empty());
    }
}
