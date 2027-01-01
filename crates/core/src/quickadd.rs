//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" → a title, a day and maybe a time. The words come from the files of the
//! languages, see `Words`.
use crate::date::Date;
use crate::i18n::{locales, plural, without_accents, words, Locale, Words};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

type Say<'a> = &'a [&'static Words];
type Of = fn(&Words) -> &Vec<&'static str>;

fn has(say: Say, of: Of, word: &str) -> bool {
    say.iter().any(|w| of(w).contains(&word))
}
/// How many of the words from `at` on are one of these phrases, the longest one counts.
fn phrase(say: Say, of: Of, low: &[String], at: usize) -> Option<usize> {
    let fits = |p: &str| {
        let n = p.split(' ').count();
        (at + n <= low.len() && p.split(' ').zip(&low[at..]).all(|(p, l)| means(say, l, p))).then_some(n)
    };
    say.iter().flat_map(|w| of(w)).filter_map(|p| fits(p)).max()
}
/// The word itself, or with something short that the language puts behind it.
fn means(say: Say, written: &str, word: &str) -> bool {
    written.strip_prefix(word).is_some_and(|end| end.is_empty() || has(say, |w| &w.particles, end))
}
/// How many of the last words are one of these phrases.
fn ends_with(say: Say, of: Of, low: &[String]) -> usize {
    let fits = |p: &str| {
        let n = p.split(' ').count();
        (n <= low.len() && p.split(' ').eq(low[low.len() - n..].iter().map(String::as_str))).then_some(n)
    };
    say.iter().flat_map(|w| of(w)).filter_map(|p| fits(p)).max().unwrap_or(0)
}

/// `15:30`, `3pm`, `15h30`, `下午3点半`.
struct Time {
    h: i64,
    m: Option<i64>,
    pm: Option<bool>,
    /// Said to be a time by more than its digits.
    sure: bool,
    /// Written like a price.
    dotted: bool,
    /// What follows the hour is a word for it, so minutes may still come.
    open: bool,
}
impl Time {
    fn read(say: Say, tok: &str) -> Option<Time> {
        let tok = without_ending(say, tok);
        let tok = without_particle(say, tok);
        let cut = |of: Of| say.iter().flat_map(|w| of(w)).find_map(|p| tok.strip_suffix(p).or_else(|| tok.strip_prefix(p)));
        let (body, pm) = match (cut(|w| &w.pm), cut(|w| &w.am)) {
            (Some(t), _) => (t.trim(), Some(true)),
            (_, Some(t)) => (t.trim(), Some(false)),
            _ => (tok, None),
        };
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let (h, rest) = body.split_at(digits);
        let mut t = Time { h: h.parse().ok().filter(|_| digits <= 2)?, m: None, pm, sure: pm.is_some(), dotted: false, open: false };
        if rest.is_empty() {
            return Some(t);
        }
        t.sure = true;
        if let Some(m) = rest.strip_prefix([':', '.']) {
            t.m = Some(m.parse().ok().filter(|_| m.len() == 2 && m.bytes().all(|c| c.is_ascii_digit()))?);
            t.dotted = rest.starts_with('.') && pm.is_none();
            return Some(t);
        }
        let m = say.iter().flat_map(|w| &w.clock).filter_map(|c| rest.strip_prefix(c)).min_by_key(|m| m.len())?;
        t.open = m.is_empty();
        t.m = if m.is_empty() { None } else { Some(minutes(say, m)?) };
        Some(t)
    }
    fn minutes(&self) -> Option<i64> {
        let h = match self.pm {
            Some(p) if self.h <= 12 => self.h % 12 + if p { 12 } else { 0 },
            Some(false) => return None,
            _ => self.h,
        };
        let m = self.m.unwrap_or(0);
        (h < 24 && m < 60).then_some(h * 60 + m)
    }
}
/// Some languages put an ending behind a number: `15:30'da`, `15te`.
fn without_ending<'a>(say: Say, tok: &'a str) -> &'a str {
    let tok = tok.split_once(['\'', '’']).filter(|t| !t.1.is_empty() && t.1.chars().all(char::is_alphabetic)).map_or(tok, |t| t.0);
    let ends = say.iter().flat_map(|w| &w.endings).filter_map(|e| tok.strip_suffix(e));
    ends.into_iter().find(|t| t.ends_with(|c: char| c.is_ascii_digit())).unwrap_or(tok)
}
fn without_particle<'a>(say: Say, tok: &'a str) -> &'a str {
    say.iter().flat_map(|w| &w.particles).filter_map(|p| tok.strip_suffix(p)).min_by_key(|t| t.len()).unwrap_or(tok)
}
/// The part after the hour: `30`, `30分`, or half of it.
fn minutes(say: Say, m: &str) -> Option<i64> {
    let m = without_particle(say, m);
    if ["半", "반"].contains(&m) {
        return Some(30);
    }
    let n = m.bytes().take_while(u8::is_ascii_digit).count();
    ((1..=2).contains(&n) && (n == 2 && m.len() == 2 || has(say, |w| &w.minutes, &m[n..]))).then(|| m[..n].parse().ok())?
}

/// How a part of the day can begin that is also said beside a number of other things: "Abends 2 Tabletten".
const ORDINARY: &[&str] = &[
    "am",
    "in",
    "en",
    "por",
    "de",
    "à",
    "pela",
    "ce",
    "cet",
    "matin",
    "soir",
    "morgens",
    "vormittag",
    "vormittags",
    "nachmittag",
    "nachmittags",
    "abend",
    "abends",
    "früh",
    "rano",
    "wieczorem",
    "po",
    "popołudniu",
    "przed",
    "утром",
    "днем",
    "днём",
    "вечером",
    "di",
    "del",
    "della",
    "ráno",
    "večer",
    "dopoledne",
    "odpoledne",
];

/// A time that begins at this word: minutes after midnight, how many words it takes, and whether it could be a price.
fn time_at(say: Say, low: &[String], at: usize) -> Option<(i64, usize, bool)> {
    // The part of the day and how many words it takes: "pm", "de la tarde".
    let half = |i: usize| {
        let pm = phrase(say, |w| &w.pm, low, i).map(|n| (true, n));
        pm.or_else(|| Some((false, phrase(say, |w| &w.am, low, i)?)))
    };
    let mut i = at;
    // Include the joiner in "akşam saat 8", but leave "I am at 5:30" alone.
    let before = half(at).map(|(pm, n)| {
        let join = if low[at] == "am" && n == 1 { 0 } else { phrase(say, |w| &w.at, low, at + n).unwrap_or(0) };
        (pm, n + join)
    });
    i += before.map_or(0, |h| h.1);
    let mut t = Time::read(say, low.get(i)?)?;
    i += 1;
    if low.get(i).is_some_and(|w| say.iter().flat_map(|s| &s.clock).any(|c| means(say, w, c))) {
        // "15 Uhr", or "15.30 Uhr"
        (t.sure, t.open, t.dotted) = (true, t.m.is_none(), false);
        i += 1;
    }
    if t.open {
        if let Some(m) = low.get(i).and_then(|m| minutes(say, m)) {
            t.m = Some(m);
            i += 1;
        }
    }
    // In front of a mere number these are ordinary words: "Arzt am 3 Mai", "I am 5 minutes late", "In the evening 3 friends
    // come", "Por la noche 3 pastillas". Not so "in the evening at 7".
    if let Some(n) = phrase(say, |w| &w.half, low, i).filter(|_| t.m.is_none()) {
        t.m = Some(30);
        i += n;
    }
    let before = before.filter(|(_, n)| t.sure || !ORDINARY.contains(&low[at].as_str()) || ends_with(say, |w| &w.at, &low[..at + n]) > 0);
    let after = half(i).filter(|_| before.is_none() && t.pm.is_none());
    i += after.map_or(0, |h| h.1);
    t.pm = t.pm.or(before.or(after).map(|h| h.0));
    t.dotted &= t.pm.is_none();
    (t.sure || t.pm.is_some()).then_some(())?;
    // "Movie tonight at 8:30". The same hours as in `plain_hour`.
    if t.pm.is_none() && (5..=11).contains(&t.h) && low.iter().any(|w| has(say, |s| &s.tonight, w)) {
        t.pm = Some(true);
    }
    i += low.get(i).is_some_and(|w| has(say, |w| &w.endings, w)) as usize;
    Some((t.minutes()?, i - at, t.dotted))
}

/// An hour that nothing but its place makes one: "tomorrow at 5", "tonight at 8", "at noon". Minutes, and how many words it takes.
fn plain_hour(say: Say, low: &[String], at: usize, beside_day: bool, today: Date) -> Option<(i64, usize)> {
    let number = |w: &str| w.len() <= 2 && w.bytes().all(|b| b.is_ascii_digit());
    let said = phrase(say, |w| &w.plain, low, at).unwrap_or(0);
    // The number may belong to it: "a la 1", as "a la 2" is something else.
    let i = at + said - (said > 1 && number(&low[at + said - 1])) as usize;
    // Noon can follow a preposition ("at noon") or include it ("ao meio-dia").
    // Match the whole phrase before testing whether the next word is a day.
    let noon = |start| phrase(say, |w| &w.midday, low, start).map(|n| start + n);
    let midday = noon(i).or_else(|| if i == at { None } else { noon(at) });
    let mut end = midday.unwrap_or(i + 1);
    let half = phrase(say, |w| &w.half, low, end);
    end += half.unwrap_or(0);
    // "a las 15 horas" counts to twenty-four.
    let hours = midday.is_none() && low.get(end).is_some_and(|w| has(say, |w| &w.hours, w));
    end += hours as usize;
    end += (said > 0 && low.get(end).is_some_and(|w| has(say, |w| &w.endings, w))) as usize;
    let next = end + phrase(say, |w| &w.joiners, low, end).unwrap_or(0);
    let before_day = || next < low.len() && day_at(say, low, next, today).is_some_and(|d| d.0.is_some());
    if midday.is_some() {
        return (said > 0 || beside_day || before_day()).then_some((12 * 60 + if half.is_some() { 30 } else { 0 }, end - at));
    }
    let word = without_ending(say, low.get(i)?);
    // "at 5 pm" says it all, "de las 9 a las 11" and "a las 9 y diez" are not understood.
    let part = phrase(say, |w| &w.am, low, end).or_else(|| phrase(say, |w| &w.pm, low, end)).or_else(|| phrase(say, |w| &w.clock, low, end)).is_some();
    let more = |i: usize| low.get(i).is_some_and(|w| has(say, |w| &w.more, w));
    let range = at > 0 && (more(at - 1) || more(at) && number(&low[at - 1]));
    if said == 0 || !(beside_day || end == low.len() || before_day()) || part || range || more(end) {
        return None;
    }
    let digits = word.trim_end_matches('.');
    let h: i64 = digits.parse().ok().filter(|_| number(digits))?;
    let evening = |i: usize| low.get(i).is_some_and(|x| has(say, |w| &w.tonight, x));
    let h = match h {
        5..=11 if beside_day && evening(at - 1) || evening(next) && before_day() => h + 12,
        // Nobody means the middle of the night without saying so.
        1..=6 if !word.starts_with('0') && !hours => h + 12,
        _ => h,
    };
    (h < 24).then_some((h * 60 + half.map_or(0, |_| 30), end - at))
}

/// A short form right after a joiner of its own language: "on sat", "w pt". "à mon frère" has nothing to do with Monday.
fn joined(say: Say, low: &[String], at: usize) -> bool {
    say.iter().any(|w| w.short.contains(&low[at].as_str()) && ends_with(&[*w], |w| &w.joiners, &low[..at]) > 0)
}
/// A short form is a day after a joiner ("on sat", "w pt"), or when it is not the first word and nothing but a time follows
/// it ("Dentist sat 3pm", "Dentist sat at 3"). Never right after "the".
fn means_day(say: Say, low: &[String], at: usize, n: usize, today: Date) -> bool {
    if joined(say, low, at) {
        return true;
    }
    let rest = at + n;
    let time = || {
        let at = rest + phrase(say, |w| &w.at, low, rest).unwrap_or(0);
        time_at(say, low, at).map(|t| at + t.1).or_else(|| Some(rest + plain_hour(say, low, rest, true, today)?.1))
    };
    at > 0 && low[at - 1] != "the" && (rest == low.len() || time() == Some(low.len()))
}
/// A month that is named from `at` on, how many words that takes, and whether nothing else is written like this behind the
/// number of a day. `behind`: one stands in front of it. If not, accents must be right: "Marco 5" is not `março`.
fn month_at(say: Say, low: &[String], at: usize, behind: bool) -> Option<(u8, usize, bool)> {
    // "mar" is March in English, but Tuesday in Spanish.
    if say.iter().flat_map(|w| &w.days).any(|d| d.contains(&low[at].as_str())) {
        return None;
    }
    // Turkish puts an ending behind a name: 5 Ocak'ta. English does not.
    let name = |w: &str| {
        let ending = |end: &str| !["s", "ll", "d", "re", "ve"].contains(&end) && end.chars().all(char::is_alphabetic);
        w.split_once(['\'', '’']).filter(|(_, end)| ending(end)).map_or(w, |w| w.0).to_string()
    };
    let next: Vec<String> = low[at..].iter().take(2).map(|w| name(w)).collect();
    let next_plain: Vec<String> = next.iter().map(|w| without_accents(w)).collect();
    let fits = |name: &str, next: &[String]| {
        let n = name.split(' ').count();
        (n <= next.len() && name.split(' ').zip(next).all(|(part, w)| means(say, w, part))).then_some(n)
    };
    let months = say.iter().flat_map(|w| w.months.iter().zip(1..).flat_map(move |(names, m)| names.iter().map(move |n| (*w, n, m))));
    let found = months.filter_map(|(w, name, m)| {
        let n = fits(&name.name, &next).or_else(|| fits(&name.without_accents, &next_plain).filter(|_| behind))?;
        // "5 stycznia" is a date, but "5 tháng 2" can be five months, and "10 December songs" are none in English.
        let only = !name.short && !name.name.contains(|c: char| c.is_ascii_digit()) && (name.inflected || !w.month_first);
        Some((m, n, only))
    });
    found.max_by_key(|m| (m.1, m.2))
}
/// `5`, `5.`, `5th`, `5日`: the day of a month, and whether more than its digits says so.
fn day_number(say: Say, word: &str) -> Option<(u8, bool)> {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let (n, end) = word.split_at(digits);
    let n = n.parse().ok().filter(|n| digits <= 2 && (1..=31).contains(n))?;
    let sure = say.iter().flat_map(|w| &w.ordinals).any(|o| means(say, end, o));
    (sure || end.is_empty() || end == ".").then_some((n, sure))
}
fn valid(y: i32, m: u8, d: u8) -> Option<Date> {
    Some(Date::new(y, m, d)).filter(|x| d <= x.month_len())
}
/// `2027-01-05`, `1月5日`, `2027年1月5日`: a year if there is one, the month and the day.
fn date_in_one(say: Say, word: &str) -> Option<(Option<i32>, u8, u8)> {
    if let Some(d) = Date::exact(word) {
        return Some((Some(d.y), d.m, d.d));
    }
    let (year, rest) = match word.split_once(['年', '년']) {
        Some((y, rest)) => (Some(y.parse().ok().filter(|_| y.len() == 4)?), rest),
        None => (None, word),
    };
    let months = say.iter().flat_map(|w| w.months.iter().zip(1..)).flat_map(|(names, m)| names.iter().map(move |n| (&n.name, m)));
    months.filter(|(name, _)| name.starts_with(|c: char| c.is_ascii_digit())).find_map(|(name, m)| {
        let (d, sure) = day_number(say, rest.strip_prefix(name.as_str())?)?;
        // Without a year it can be one that has a February 29.
        (sure && valid(year.unwrap_or(2028), m, d).is_some()).then_some((year, m, d))
    })
}
/// A date that begins at this word, and how many words it takes: "Jan 5", "the 5th of January 2027", "5. Januar". No day when
/// that one is over: then it is only mentioned, and nobody would find there what is added now. `sure`: what stands in front of
/// it already says that it is one.
fn date_at(say: Say, low: &[String], at: usize, today: Date, sure: bool) -> Option<(Option<Date>, usize)> {
    // Without a year it is the next one, which for February 29 can be some years ahead.
    let when = |y: Option<i32>, m: u8, d: u8| match y {
        Some(y) => valid(y, m, d).map(|x| Some(x).filter(|x| *x >= today)),
        None => (today.y..=today.y + 8).filter_map(|y| valid(y, m, d)).find(|x| *x >= today).map(Some),
    };
    if low.get(at)? == "the" {
        day_number(say, low.get(at + 1)?)?;
        // "The 5 May report" is about something else, as is "the May 5 report" below.
        return date_at(say, low, at + 1, today, sure).filter(|(_, n)| at + 1 + n == low.len() || day_number(say, &low[at + 1]).is_some_and(|d| d.1)).map(|(d, n)| (d, n + 1));
    }
    // Other numbers of four digits are not years: "Jan 5 1500 m".
    let year = |i: usize| {
        let w = low.get(i)?;
        let ends = say.iter().flat_map(|s| &s.year).copied().chain(["年", "년", "."]);
        let w = ends.filter_map(|end| w.strip_suffix(end)).min_by_key(|w| w.len()).unwrap_or(w);
        w.parse::<i32>().ok().filter(|y| w.len() == 4 && (1900..2200).contains(y))
    };
    let of = |i: usize| i + low.get(i).is_some_and(|w| has(say, |s| &s.of, w)) as usize;
    // "2028. január 5."
    let first = year(at);
    let from = at + first.is_some() as usize;
    // A number alone behind the month, and only a joiner of a language that writes it like this makes it a date.
    let mut month_first = false;
    let (y, m, d, mut end, mut sure) = if let Some((y, m, d)) = low.get(from).and_then(|w| date_in_one(say, w)) {
        (first.or(y), m, d, from + 1, true)
    } else if let Some((d, th)) = day_number(say, low.get(from)?) {
        let i = of(from + 1);
        let (m, n, only) = (i < low.len()).then(|| month_at(say, low, i, true))??;
        (first, m, d, i + n, sure || th || i > from + 1 || only)
    } else {
        let (m, n, _) = month_at(say, low, from, false).filter(|_| at == 0 || low[at - 1] != "the")?;
        let word = low.get(from + n)?;
        let (d, th) = day_number(say, word)?;
        let end = from + n + 1;
        // "May 5 pm" is an hour, but "1월 5일 오후 3시" is a day with one behind it.
        let hour = [phrase(say, |w| &w.am, low, end), phrase(say, |w| &w.pm, low, end)].iter().any(Option::is_some);
        if !th && hour && time_at(say, low, end).is_none() {
            return None;
        }
        month_first = true;
        (first, m, d, end, sure || th || word.ends_with('.'))
    };
    let last = year(of(end)).filter(|_| y.is_none());
    if last.is_some() {
        end = of(end) + 1;
        end += low.get(end).is_some_and(|w| has(say, |s| &s.year, w)) as usize;
    }
    let y = y.or(last);
    let day = when(y, m, d)?;
    // "5 Ocak Salı": the name of that same day says nothing new.
    if let Some(n) = day.and_then(|day| weekday_at(say, low, end, day)) {
        (end, sure) = (end + n, true);
    }
    // A month and a number in the middle of a text are not enough: "In May 5 days off".
    let time_before = || (1..=at.min(3)).any(|n| time_at(say, low, at - n).is_some_and(|t| t.1 == n));
    let time_behind = || time_at(say, low, end + phrase(say, |w| &w.at, low, end).unwrap_or(0)).is_some();
    let joined = || {
        let joins = |w: &&'static Words| ends_with(&[*w], |w| &w.joiners, &low[..at]) > 0 && (w.month_first || !month_first);
        ends_with(say, |w| &w.date_joiners, &low[..at]) > 0 || say.iter().any(joins)
    };
    let meant = sure || y.is_some() || at == 0 || end == low.len() || time_behind() || joined() || time_before();
    meant.then_some((day, end - at))
}
/// How many words from `at` on are the name of the weekday that `day` is.
fn weekday_at(say: Say, low: &[String], at: usize, day: Date) -> Option<usize> {
    let names = say.iter().filter_map(|w| w.days.get(day.weekday())).flatten();
    let fits = |p: &str| {
        let n = p.split(' ').count();
        (at + n <= low.len() && p.split(' ').zip(&low[at..]).all(|(p, w)| means(say, w, p))).then_some(n)
    };
    names.filter_map(|p| fits(p)).max()
}
/// A day that begins at this word, how many words it takes, and whether it is a date. No day: see `date_at`.
fn day_at(say: Say, low: &[String], at: usize, today: Date) -> Option<(Option<Date>, usize, bool)> {
    let near: [(Of, i64); 3] = [(|w| &w.today, 0), (|w| &w.tomorrow, 1), (|w| &w.after_tomorrow, 2)];
    let near = near.into_iter().filter_map(|(of, days)| Some((Some(today.add(days)), phrase(say, of, low, at)?, false)));
    let days: [Of; 7] = [|w| &w.days[0], |w| &w.days[1], |w| &w.days[2], |w| &w.days[3], |w| &w.days[4], |w| &w.days[5], |w| &w.days[6]];
    let named = days.into_iter().enumerate().filter_map(|(wd, of)| {
        let n = phrase(say, of, low, at)?;
        let short = has(say, |w| &w.short, &low[at]);
        // "Tuesday, January 5" is one day. A short form can also be a name: "Dinner with Sam Jan 5".
        let next = at + n + phrase(say, |w| &w.date_joiners, low, at + n).unwrap_or(0);
        if let Some((d, more)) = date_at(say, low, next, today, true) {
            if !short || d.is_some_and(|d| d.weekday() == wd) || joined(say, low, at) {
                return Some((d, next + more - at, true));
            }
        }
        if short && !means_day(say, low, at, n, today) {
            return None;
        }
        let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
        Some((Some(today.add(if ahead == 0 { 7 } else { ahead })), n, false))
    });
    let date = date_at(say, low, at, today, false).map(|(d, n)| (d, n, true));
    near.chain(named).chain(date).max_by_key(|d| d.1)
}

// Read only clock-sized numbers, not general Chinese text or amounts.
fn clock_number(s: &str) -> Option<i64> {
    let digit = |s: &str| match s {
        "两" | "兩" => Some(2),
        _ if s.chars().count() == 1 => "零一二三四五六七八九".chars().position(|c| s.starts_with(c)).map(|i| i as i64),
        _ => None,
    };
    if let Some((tens, ones)) = s.split_once('十') {
        let tens = if tens.is_empty() { 1 } else { digit(tens)? };
        let ones = if ones.is_empty() { 0 } else { digit(ones)? };
        return (tens > 0).then_some(tens * 10 + ones);
    }
    if s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()) {
        return s.parse().ok();
    }
    digit(s).or_else(|| digit(s.strip_prefix('零')?))
}

/// Expand only a confirmed time at the start of a phrase. Reuse ordinary
/// day parsing so "明晚" is relative to today, not to the open calendar page.
fn chinese_clock(w: &Words, text: &str, after_day: bool) -> Option<(String, usize)> {
    let point = if w.clock.contains(&"点") {
        '点'
    } else if w.clock.contains(&"點") {
        '點'
    } else {
        return None;
    };
    let shortcuts = [("今晚", "今天 ", "晚上"), ("今早", "今天 ", "早上"), ("明晚", "明天 ", "晚上"), ("明早", "明天 ", "早上")];
    let (day, period, rest) = shortcuts.into_iter().find_map(|(key, day, period)| Some((day, period, text.strip_prefix(key)?))).unwrap_or_else(|| {
        let period = w.am.iter().chain(&w.pm).copied().find(|p| text.starts_with(p)).unwrap_or("");
        ("", period, &text[period.len()..])
    });
    let (h, tail) = rest.split_once([point, ':'])?;
    let hour = clock_number(h)?;
    let colon = rest[h.len()..].starts_with(':');
    let (minute, tail) = if colon {
        if period.is_empty() {
            return None;
        }
        (clock_number(tail.get(..2)?)?, &tail[2..])
    } else if let Some(t) = tail.strip_prefix('半') {
        (30, t)
    } else if let Some(t) = tail.strip_prefix("一刻") {
        (15, t)
    } else if let Some(t) = tail.strip_prefix("三刻") {
        (45, t)
    } else if let Some(pair) = tail.split_once('分').and_then(|(m, t)| Some((clock_number(m)?, t))) {
        pair
    } else {
        if period.is_empty() && !after_day || tail.starts_with(['零', '一', '二', '三', '四', '五', '六', '七', '八', '九', '十']) {
            return None;
        }
        (0, tail.strip_prefix(['钟', '鐘']).unwrap_or(tail))
    };
    if hour > 23 || minute > 59 || !period.is_empty() && hour > 12 || tail.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let pm = w.pm.contains(&period) && !(period == "中午" && hour == 11);
    let hour = if pm {
        hour % 12 + 12
    } else if w.am.contains(&period) {
        hour % 12
    } else {
        hour
    };
    Some((format!("{day}{hour:02}:{minute:02}"), text.len() - tail.len()))
}

/// Puts spaces behind a day and a time that some languages write together with the rest: `明日の15時に歯医者`, `明天下午3点看牙医`.
/// Only at the beginning, or it would find some inside of words.
fn apart(w: &'static Words, part: &str) -> String {
    let mut out = String::new();
    let mut rest = part;
    let half = |t: &str| w.am.iter().chain(&w.pm).filter(|h| t.starts_with(**h)).map(|h| h.len()).max();
    loop {
        let days = [&w.today, &w.tomorrow, &w.after_tomorrow].into_iter().chain(&w.days).flatten();
        let day = days.filter(|d| rest.starts_with(**d)).map(|d| d.len()).max();
        // The longest one: `1月5日`, `2027年12月24日`.
        let date = || {
            let ends = rest.char_indices().map(|(i, c)| i + c.len_utf8()).take(11);
            let ends = ends.filter(|end| !w.particles.iter().any(|p| rest[..*end].ends_with(p)));
            ends.filter(|end| date_in_one(&[w], &rest[..*end]).is_some()).last()
        };
        let time = || {
            let from = half(rest).unwrap_or(0);
            let ends = rest.char_indices().map(|(i, c)| i + c.len_utf8()).filter(|end| *end > from).take(9);
            let ends = ends.filter(|end| !w.particles.iter().any(|p| rest[..*end].ends_with(p)));
            ends.filter(|end| Time::read(&[w], &rest[..*end]).is_some_and(|t| t.sure && t.h < 24)).last()
        };
        let date_end = day.or_else(date);
        if date_end.is_none() {
            if let Some((clock, end)) = chinese_clock(w, rest, !out.is_empty()) {
                out += &clock;
                out.push(' ');
                rest = &rest[end..];
                break;
            }
        }
        let Some(end) = date_end.or_else(time) else { break };
        let goes_on = |t: &str| t.starts_with(|c: char| c.is_ascii_digit()) || half(t).is_some();
        let mut tail = &rest[end..];
        // `明日の15時` is one time, but `明日の会議の資料` is about the meeting.
        if let Some(t) = w.particles.iter().filter_map(|p| tail.strip_prefix(p).filter(|t| *p != "の" || goes_on(t))).min_by_key(|t| t.len()) {
            tail = t;
        }
        // Where there are such particles, a day without one is the beginning of something else: `今日中に`, or a name.
        if !w.particles.is_empty() && tail.len() + end == rest.len() && !tail.is_empty() && !goes_on(tail) {
            break;
        }
        out += &rest[..end];
        out.push(' ');
        rest = tail;
    }
    out + rest
}

/// `page` is the day that is meant when the text names none.
pub fn parse(text: &str, today: Date, page: Date) -> Option<Entry> {
    read(&words(), text, today, page)
}

/// A relative appointment counts from submission, even on another day's page.
pub fn parse_at(text: &str, now: i64, page: Date) -> Option<Entry> {
    if let Some((delay, title)) = text.trim().split_once(['后', '後']) {
        let delay = narrow(delay.trim());
        if ["小时", "小時", "分钟", "分鐘", "分", "刻钟", "刻鐘", "小时半", "小時半"].iter().any(|s| delay.ends_with(s)) {
            if let Some(seconds) = chinese_duration(&delay).filter(|s| s % 60 == 0) {
                let title = title.trim_start_matches([' ', '，', ',']).trim();
                let start = now.checked_add(seconds)?;
                return (!title.is_empty()).then(|| Entry { title: title.into(), day: Date::of(start), minutes: Some(crate::date::minutes(start)) });
            }
        }
    }
    parse(text, Date::of(now), page)
}

// Input vocabulary is independent of whether a translated interface is installed.
fn arabic_words() -> &'static Words {
    static ARABIC: std::sync::OnceLock<Words> = std::sync::OnceLock::new();
    ARABIC.get_or_init(|| Words {
        today: vec!["اليوم"],
        tomorrow: vec!["بكرة", "غدا", "غداً"],
        after_tomorrow: vec!["بعد غد", "بعد بكرة"],
        days: vec![vec!["الاثنين", "الإثنين"], vec!["الثلاثاء"], vec!["الأربعاء", "الاربعاء"], vec!["الخميس"], vec!["الجمعة"], vec!["السبت"], vec!["الأحد", "الاحد"]],
        am: vec!["الصبح", "بالصبح", "صباحا", "صباحًا", "صباحاً", "الصباح"],
        pm: vec!["العصر", "بالعصر", "بالليل", "بعد الظهر", "عصرا", "عصراً", "مساء", "مساءً"],
        joiners: vec!["الساعة", "في الساعة", "يوم"],
        at: vec!["الساعة", "في الساعة"],
        plain: vec!["الساعة", "في الساعة"],
        ..Default::default()
    })
}

fn next_week(text: &str, w: &'static Words, today: Date) -> Option<String> {
    let rest = text.strip_prefix('下')?;
    let rest = rest.strip_prefix(['个', '個']).unwrap_or(rest);
    let (day, tail) = w.days.iter().enumerate().find_map(|(day, names)| names.iter().find_map(|name| Some((day, rest.strip_prefix(name)?))))?;
    let date = today.week_start(true).add(7 + day as i64);
    Some(apart(w, &format!("{}{tail}", date.key())))
}

fn read(say: Say, text: &str, today: Date, page: Date) -> Option<Entry> {
    let mut extra;
    let arabic = text.contains(|c| ('\u{0600}'..='\u{06ff}').contains(&c));
    let say = if arabic {
        extra = say.to_vec();
        extra.push(arabic_words());
        &extra[..]
    } else {
        say
    };
    let mut text = text.to_string();
    // Somebody may write Chinese and Japanese. What the words of one do not take apart is left for the other.
    let close: Vec<_> = say.iter().filter(|w| w.no_spaces).collect();
    if !close.is_empty() {
        let split = |p: &str| {
            // They share some words, but only Japanese has these letters, and particles.
            let kana = p.contains(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) && close.iter().any(|w| !w.particles.is_empty());
            close
                .iter()
                .filter(|w| !kana || !w.particles.is_empty())
                .map(|w| {
                    if w.clock.contains(&"点") || w.clock.contains(&"點") {
                        return next_week(p, w, today).unwrap_or_else(|| apart(w, p));
                    }
                    apart(w, p)
                })
                .find(|t| t != p)
                .unwrap_or(p.into())
        };
        text = narrow(&text).split_whitespace().map(|p| split(p) + " ").collect();
    }
    let toks: Vec<&str> = text.split_whitespace().collect();
    // The point of a large Turkish `İ` is a sign of its own when it is small.
    let low: Vec<String> = toks
        .iter()
        .map(|t| {
            let word = bare(t).to_lowercase().replace('\u{307}', "");
            if arabic {
                word.trim_matches('،').chars().map(local_digit).collect()
            } else {
                word
            }
        })
        .collect();
    let mut day = None;
    let mut minutes = None;
    // The places of the words that make the title.
    let mut words: Vec<usize> = Vec::new();
    let drop_joiner = |words: &mut Vec<usize>, date: bool| {
        let last: Vec<String> = words.iter().map(|i| low[*i].clone()).collect();
        let more = if date { ends_with(say, |w| &w.date_joiners, &last) } else { 0 };
        words.truncate(words.len() - ends_with(say, |w| &w.joiners, &last).max(more));
    };
    // "12.50" may be a price. It is a time next to a day or after "at", so until then it stays a word: its place, and the time.
    let mut maybe: Option<(usize, i64)> = None;
    let mut after_day = false;
    let mut i = 0;
    while i < toks.len() {
        let beside_day = std::mem::take(&mut after_day);
        if minutes.is_none() {
            if let Some((m, n, dotted)) = time_at(say, &low, i) {
                if dotted && !beside_day && ends_with(say, |w| &w.at, &low[..i]) == 0 {
                    maybe = Some((words.len(), m));
                    words.push(i);
                    i += 1;
                    continue;
                }
                minutes = Some(m);
                drop_joiner(&mut words, false);
                i += n;
                continue;
            }
        }
        if let Some((m, n)) = plain_hour(say, &low, i, beside_day, today).filter(|_| minutes.is_none()) {
            minutes = Some(m);
            i += n;
            continue;
        }
        if day.is_none() {
            if let Some((d, n, date)) = day_at(say, &low, i, today) {
                if d.is_none() {
                    words.extend(i..i + n);
                    i += n;
                    continue;
                }
                day = d;
                after_day = true;
                if let Some((_, m)) = maybe.filter(|m| minutes.is_none() && m.0 + 1 == words.len()) {
                    minutes = Some(m);
                    words.pop();
                }
                drop_joiner(&mut words, date);
                i += n;
                continue;
            }
        }
        words.push(i);
        i += 1;
    }
    let title = words.iter().map(|i| toks[*i]).collect::<Vec<_>>().join(" ").trim_matches([',', ' ']).to_string();
    (!title.is_empty()).then_some(Entry { title, day: day.unwrap_or(page), minutes })
}

/// What a sum with days comes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sum {
    Day(Date),
    /// So many lie between two of them.
    Days(u64),
}
/// `today + 90`, `friday - 2 days`, `24.12. - today`.
pub fn sum(text: &str, today: Date) -> Option<Sum> {
    total(&words(), text, today)
}
fn total(say: Say, text: &str, today: Date) -> Option<Sum> {
    let low: Vec<String> = narrow(text).replace('+', " + ").split_whitespace().map(|t| bare(t).to_lowercase().replace('\u{307}', "")).collect();
    // Written like this it may also be over.
    let day = |at: usize| {
        let one = Date::exact(low.get(at)?).or_else(|| pointed(&low[at], today));
        one.map(|d| (d, at + 1)).or_else(|| day_at(say, &low, at, today).and_then(|(d, n, _)| Some((d?, at + n))))
    };
    let (from, at) = day(0)?;
    let sign = match low.get(at)?.as_str() {
        "+" => 1,
        "-" | "\u{2013}" | "\u{2212}" => -1,
        _ => return None,
    };
    let rest = low[at + 1..].concat();
    let (n, unit) = rest.split_at(rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len()));
    if let Some(n) = n.parse().ok().filter(|n| *n < 1_000_000) {
        if matches!(unit, "" | "d" | "day" | "days") || plural(n, "day", "days").to_lowercase().replace(' ', "") == rest {
            return Some(Sum::Day(from.add(sign * n as i64)));
        }
    }
    let (to, end) = day(at + 1).filter(|_| sign < 0)?;
    (end == low.len()).then(|| Sum::Days(from.days().abs_diff(to.days())))
}

/// `24.12.`, the next one, `1.2.2027` and `2027.2.1`. Without the last point `24.12` is a number.
fn pointed(word: &str, today: Date) -> Option<Date> {
    let short = word.strip_suffix('.');
    let parts = short.unwrap_or(word).split('.').map(|p| p.parse().ok()).collect::<Option<Vec<i32>>>()?;
    let at = |y, m: i32, d: i32| valid(y, m as u8, d as u8).filter(|_| (1..=12).contains(&m) && (1..=31).contains(&d));
    match parts[..] {
        [d, m] if short.is_some() => (today.y..=today.y + 8).filter_map(|y| at(y, m, d)).find(|x| *x >= today),
        [y @ 1900..2200, m, d] | [d, m, y @ 1900..2200] => at(y, m, d),
        _ => None,
    }
}
/// A word without the signs around it: `tomorrow.`, `3pm!`, `@3pm`. The points of `p.m.` and of `3.` belong to them.
fn bare(word: &str) -> &str {
    let word = word.trim_start_matches([',', ';']).trim_end_matches([',', ';', '!', '?']);
    let word = word.strip_prefix('@').filter(|w| w.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(word);
    let end = word.trim_end_matches(['.', '!', '?']);
    if word.ends_with('.') && (end.contains('.') || end.bytes().all(|b| b.is_ascii_digit())) {
        word
    } else {
        end
    }
}
/// The wide letters and signs of a Chinese or Japanese keyboard as ordinary ones.
fn narrow(text: &str) -> String {
    let one = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        c => c,
    };
    text.chars().map(one).collect()
}
fn local_digit(c: char) -> char {
    match c {
        '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
        '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
        '๐'..='๙' => char::from(b'0' + (c as u32 - '๐' as u32) as u8),
        '০'..='৯' => char::from(b'0' + (c as u32 - '০' as u32) as u8),
        '०'..='९' => char::from(b'0' + (c as u32 - '०' as u32) as u8),
        // Each of these Indic digit blocks runs from U+…66 to U+…6F.
        '੦'..='੯' | '૦'..='૯' | '୦'..='୯' | '௦'..='௯' | '౦'..='౯' | '೦'..='೯' | '൦'..='൯' => char::from(b'0' + ((c as u8 & 15) - 6)),
        _ => c,
    }
}

/// Read complete units, not fragments of a task name. Larger units come first.
fn chinese_duration(mut rest: &str) -> Option<i64> {
    let mut total = 0;
    let mut previous = DAY_MAX;
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit() && !"零一二两兩三四五六七八九十".contains(c))?;
        let (number, tail) = rest.split_at(end);
        let tail = tail.trim_start();
        let (tail, half) = if number.is_empty() {
            let tail = tail.strip_prefix('半')?;
            (tail.strip_prefix(['个', '個']).unwrap_or(tail), true)
        } else {
            let tail = tail.strip_prefix(['个', '個']).unwrap_or(tail);
            (tail.strip_prefix('半').unwrap_or(tail), tail.starts_with('半'))
        };
        let (unit, mut tail) = [("小时", 3600), ("小時", 3600), ("刻钟", 900), ("刻鐘", 900), ("分钟", 60), ("分鐘", 60), ("分", 60), ("秒钟", 1), ("秒鐘", 1), ("秒", 1)]
            .into_iter()
            .find_map(|(name, unit)| Some((unit, tail.strip_prefix(name)?)))?;
        let n = if number.is_empty() { 0 } else { clock_number(number).or_else(|| number.parse::<i64>().ok())? };
        let after = tail.starts_with('半');
        if unit >= previous || n > DAY_MAX / unit || (half || after) && (!matches!(unit, 60 | 3600) || half && after) {
            return None;
        }
        if after {
            tail = &tail['半'.len_utf8()..];
        }
        total += n * unit + if half || after { unit / 2 } else { 0 };
        rest = tail.trim_start();
        previous = unit;
    }
    (1..=DAY_MAX).contains(&total).then_some(total)
}

/// Timer vocabulary for keyboards without a full interface translation yet.
fn timer_words() -> &'static Words {
    static EXTRA: std::sync::OnceLock<Words> = std::sync::OnceLock::new();
    EXTRA.get_or_init(|| Words {
        timer: vec!["จับเวลา", "ตั้งเวลา", "টাইমার", "टाइमर", "مؤقت", "تايمر"],
        hours: vec!["ชั่วโมง", "ชม", "ঘণ্টা", "ঘন্টা", "घंटा", "घंटे", "घण्टा", "घण्टे", "ساعة", "ساعات"],
        minutes: vec!["นาที", "মিনিট", "मिनट", "دقيقة", "دقائق"],
        seconds: vec!["วินาที", "সেকেন্ড", "सेकंड", "सेकण्ड", "ثانية", "ثوان", "ثواني"],
        ..Default::default()
    })
}
/// `timer 25`, `minutnik 1h 30m`, `10分タイマー` → seconds. The word may be of any language, nothing else is written like this.
pub fn timer(text: &str) -> Option<i64> {
    let text = narrow(text.trim()).to_lowercase();
    locales().iter().map(Locale::words).chain([timer_words()]).find_map(|w| {
        // A shorter word may also match the start or end of a longer
        // one (计时 inside 计时器 or 倒计时). Accept only a complete duration.
        w.timer.iter().find_map(|t| {
            let behind = text.strip_prefix(t).filter(|r| w.no_spaces || r.starts_with(char::is_whitespace));
            let long = behind.or_else(|| text.strip_suffix(t).filter(|_| w.no_spaces))?;
            length(&[words(), vec![w]].concat(), long)
        })
    })
}
/// `25`, `10m`, `1h 30`, `1h 30m 15s`, `90s`, `1:30`, `1:30:00` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    let mut say = words();
    say.push(timer_words());
    length(&say, &narrow(text))
}
fn length(say: Say, text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    let t = if t.is_ascii() {
        t
    } else {
        if let Some(seconds) = chinese_duration(&t) {
            return Some(seconds);
        }
        t.chars().map(local_digit).collect()
    };
    // Reject negative lengths instead of losing a minus or reading "1:-30" as 30 seconds.
    if t.contains(['-', '−']) {
        return None;
    }
    if let Ok(m) = t.parse::<i64>() {
        return (1..=1440).contains(&m).then(|| m * 60);
    }
    if t.contains(':') {
        // Treat the colon form as a duration, not a clock.  Users commonly
        // enter `1:60` or `0:90` while extending a timer; normalize the
        // seconds (and the optional minute field) instead of rejecting an
        // otherwise unambiguous value.
        let parts = t.split(':').map(|p| p.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>()?;
        let v = match parts[..] {
            [m, s] if m >= 0 && s >= 0 => m.checked_mul(60)?.checked_add(s)?,
            [h, m, s] if h >= 0 && m >= 0 && s >= 0 => h.checked_mul(3600)?.checked_add(m.checked_mul(60)?)?.checked_add(s)?,
            _ => return None,
        };
        return (v > 0 && v <= DAY_MAX).then_some(v);
    }
    let (mut total, mut num) = (0i64, String::new());
    let mut unit = String::new();
    let mut last_k = 0i64;
    let mut flush = |num: &mut String, unit: &mut String| -> Option<()> {
        if num.is_empty() && unit.is_empty() {
            return Some(());
        }
        let k = match unit.as_str() {
            // The unit after the last one goes without saying.
            "" if last_k == 3600 => 60,
            "" if last_k == 60 => 1,
            u if has(say, |w| &w.hours, u) => 3600,
            u if has(say, |w| &w.minutes, u) => 60,
            u if has(say, |w| &w.seconds, u) => 1,
            _ => return None,
        };
        last_k = k;
        let secs = (num.replace(',', ".").parse::<f64>().ok()? * k as f64).round();
        if !(0.0..=DAY_MAX as f64).contains(&secs) {
            return None;
        }
        total = total.checked_add(secs as i64)?;
        num.clear();
        unit.clear();
        Some(())
    };
    let mut last = ' ';
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        let before = std::mem::replace(&mut last, c);
        // A fraction can start a number (".5h", "1h .5m"), but the comma in "1h,30m" separates units.
        let fraction = matches!(c, '.' | ',') && before.is_whitespace() && chars.peek().is_some_and(char::is_ascii_digit);
        if c.is_ascii_digit() || fraction {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?;
            } else if !num.is_empty() && before.is_whitespace() {
                return None;
            }
            num.push(c);
        } else if matches!(c, '.' | ',') && !num.is_empty() && unit.is_empty() {
            // "1.5h", or "2,5 min" the way it is written in Polish.
            num.push(c);
        } else if c.is_alphabetic() || matches!(c, '\u{0e48}' | '\u{09cd}' | '\u{094d}') {
            // Keep the Thai tone mark and Bengali and Devanagari viramas in the unit.
            unit.push(c);
        } else if c.is_numeric() || !c.is_whitespace() && !num.is_empty() && unit.is_empty() {
            // "5-10 min" is not 510 of them.
            return None;
        }
    }
    flush(&mut num, &mut unit)?;
    (total > 0 && total <= DAY_MAX).then_some(total)
}
const DAY_MAX: i64 = 86_400;

#[cfg(test)]
mod tests {
    use super::*;
    fn say(codes: &[&str]) -> Vec<&'static Words> {
        codes.iter().map(|c| crate::i18n::find(c).unwrap().words()).collect()
    }
    fn some() -> Vec<&'static Words> {
        say(&["en", "pl", "ru"])
    }
    #[test]
    fn understands() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("Dentist 3pm"), Some(("Dentist".into(), t, Some(900))));
        assert_eq!(p("Dentist at 3 pm tomorrow"), Some(("Dentist".into(), t.add(1), Some(900))));
        assert_eq!(p("Call tomorrow 00:-5"), Some(("Call 00:-5".into(), t.add(1), None)));
        assert_eq!(p("Call tomorrow 10:+5"), Some(("Call 10:+5".into(), t.add(1), None)));
        assert_eq!(p("Call tomorrow 00:05"), Some(("Call".into(), t.add(1), Some(5))));
        assert_eq!(p("Dentist at 3 pm, room 5"), Some(("Dentist room 5".into(), t, Some(900))), "as with \"3pm,\"");
        assert_eq!(p("Dentysta jutro o 15:30"), Some(("Dentysta".into(), t.add(1), Some(930))));
        assert_eq!(p("Call Sam on Friday"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Obiad w czwartek 12.00"), Some(("Obiad".into(), t.add(7), Some(720))));
        assert_eq!(p("Стоматолог завтра в 15:30"), Some(("Стоматолог".into(), t.add(1), Some(930))));
        assert_eq!(p("Обед сегодня в 13:00"), Some(("Обед".into(), t, Some(780))));
        assert_eq!(p("Звонок послезавтра"), Some(("Звонок".into(), t.add(2), None)));
        assert_eq!(p("Обед в четверг 12:00"), Some(("Обед".into(), t.add(7), Some(720))));
        for (name, ahead) in [("понедельник", 4), ("вторник", 5), ("среду", 6), ("пятницу", 1), ("субботу", 2), ("воскресенье", 3)] {
            assert_eq!(p(&format!("Звонок в {name}")), Some(("Звонок".into(), t.add(ahead), None)));
        }
        assert_eq!(p("Buy 2 tickets"), Some(("Buy 2 tickets".into(), t, None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn a_price_is_not_a_time() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day, e.minutes)).unwrap();
        assert_eq!(p("Pay 12.50"), ("Pay 12.50".into(), t, None));
        assert_eq!(p("Pay 12.50 on Friday"), ("Pay 12.50".into(), t.add(1), None));
        assert_eq!(p("Pay 12.50 at 15:00"), ("Pay 12.50".into(), t, Some(900)));
        assert_eq!(p("Spend it on 12.50"), ("Spend it on 12.50".into(), t, None));
        assert_eq!(p("Obiad o 12.30"), ("Obiad".into(), t, Some(750)));
        assert_eq!(p("Lunch at 12.30"), ("Lunch".into(), t, Some(750)));
        assert_eq!(p("Lunch tomorrow at 12.30"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch tomorrow 12.30"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch 12.30 tomorrow"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch 3.30pm"), ("Lunch".into(), t, Some(930)));
        assert_eq!(p("Lunch 3.30 pm"), ("Lunch".into(), t, Some(930)));
    }
    #[test]
    fn short_day_names_only_where_a_day_is_meant() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day, e.minutes));
        // After a joiner.
        assert_eq!(p("Call Sam on fri"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Kino w pt"), Some(("Kino".into(), t.add(1), None)));
        // Not the first word, and nothing but a time after it.
        assert_eq!(p("Dentist sat 3pm"), Some(("Dentist".into(), t.add(2), Some(900))));
        assert_eq!(p("Dentist sat 3 pm"), Some(("Dentist".into(), t.add(2), Some(900))));
        assert_eq!(p("Dentysta sob 15:30"), Some(("Dentysta".into(), t.add(2), Some(930))));
        assert_eq!(p("Dentist sat"), Some(("Dentist".into(), t.add(2), None)));
        // Also with the word that belongs to the time.
        for (text, ahead, time) in [
            ("Dentist wed at 3pm", 6, 900),
            ("Dentist fri @ 3:30 pm", 1, 930),
            ("Dentist mon at 9", 4, 540),
            ("Dentist mon at 9 am", 4, 540),
            ("Dentist fri at noon", 1, 720),
            ("Dentist pt o 15:30", 1, 930),
        ] {
            assert_eq!(p(text), Some(("Dentist".into(), t.add(ahead), Some(time))), "{text}");
        }
        assert_eq!(p("They sat at 5 tables"), Some(("They sat at 5 tables".into(), t, None)));
        assert_eq!(p("They wed at 3pm in Vegas"), Some(("They wed in Vegas".into(), t, Some(900))));
        // Ordinary words.
        assert_eq!(p("Watch the sun rise"), Some(("Watch the sun rise".into(), t, None)));
        assert_eq!(p("Watch the sun"), Some(("Watch the sun".into(), t, None)));
        assert_eq!(p("Get wed in Vegas"), Some(("Get wed in Vegas".into(), t, None)));
        assert_eq!(p("Sat exam"), Some(("Sat exam".into(), t, None)));
        // Full names keep working anywhere.
        assert_eq!(p("Saturday brunch"), Some(("brunch".into(), t.add(2), None)));
        assert_eq!(p("Brunch the saturday"), Some(("Brunch the".into(), t.add(2), None)));
    }
    #[test]
    fn other_languages() {
        let t = Date::new(2026, 12, 24); // Thursday
        let all = [
            ("de", "Zahnarzt morgen um 15 Uhr", "Zahnarzt", 1, Some(900)),
            ("de", "Zahnarzt übermorgen 15 Uhr 30", "Zahnarzt", 2, Some(930)),
            ("de", "Essen am Samstag 12.30 Uhr", "Essen", 2, Some(750)),
            ("de", "Arzt am 3 Mai", "Arzt", 130, None),
            ("de", "Am 3. Mai zum Arzt", "zum Arzt", 130, None),
            ("de", "Am 3 Aufgaben arbeiten morgen", "Am 3 Aufgaben arbeiten", 1, None),
            ("de", "Say I am 5 minutes late", "Say I am 5 minutes late", 0, None),
            ("de", "Zahnarzt morgen 10 am", "Zahnarzt", 1, Some(600)),
            ("ko", "치과 PM 3시", "치과", 0, Some(900)),
            ("ko", "치과 AM 12:00", "치과", 0, Some(0)),
            ("ko", "토요일 12시 30분에 점심", "점심", 2, Some(750)),
            ("ko", "내일 오후 3시 반에 치과", "치과", 1, Some(930)),
            ("ko", "내일 오후 3시 30분부터 치과", "치과", 1, Some(930)),
            ("ja", "PM 3:00 歯医者", "歯医者", 0, Some(900)),
            ("de", "Kino Sa 20 Uhr", "Kino", 2, Some(1200)),
            ("de", "Was tun", "Was tun", 0, None),
            ("fr", "Dentiste demain à 15h30", "Dentiste", 1, Some(930)),
            ("fr", "déjeuner 13h", "déjeuner", 0, Some(780)),
            ("fr", "Appeler Luc après-demain", "Appeler Luc", 2, None),
            ("fr", "Dîner samedi 20 h", "Dîner", 2, Some(1200)),
            // "mon" is Monday in English, "à" stands before a day in French. Together they are no day.
            ("fr", "Téléphoner à mon frère", "Téléphoner à mon frère", 0, None),
            ("fr", "Passer à mon bureau demain à 15h", "Passer à mon bureau", 1, Some(900)),
            ("fr", "Dentiste le mar à 15h", "Dentiste", 5, Some(900)),
            ("fr", "Dentist on mon", "Dentist", 4, None),
            ("es", "Dentista mañana a las 15:30", "Dentista", 1, Some(930)),
            ("es", "Dentista pasado mañana a las 9", "Dentista", 2, Some(540)),
            ("es", "Comer el sábado 14:00", "Comer", 2, Some(840)),
            ("es", "Cena a las 9 de la noche", "Cena", 0, Some(1260)),
            ("it", "Dentista domani alle ore 15:30", "Dentista", 1, Some(930)),
            ("it", "Cena sabato alle 20:00", "Cena", 2, Some(1200)),
            ("pt", "Dentista amanhã às 15h30", "Dentista", 1, Some(930)),
            ("pt", "Ligar depois de amanhã às 9h", "Ligar", 2, Some(540)),
            ("pt", "Jantar no sábado 20:00", "Jantar", 2, Some(1200)),
            ("pt", "A segunda parte", "A segunda parte", 0, None),
            ("pt", "Depois de amanhã, 9h dentista", "dentista", 2, Some(540)),
            ("pt", "Ligar depois de comer", "Ligar depois de comer", 0, None),
            ("pt", "Dentista 9h amanhã", "Dentista", 1, Some(540)),
            ("cs", "Zubař zítra v 15:30", "Zubař", 1, Some(930)),
            ("cs", "Oběd v sobotu 12:00", "Oběd", 2, Some(720)),
            ("hu", "Fogorvos holnap 15 óra", "Fogorvos", 1, Some(900)),
            ("hu", "Ebéd szombaton 12:30", "Ebéd", 2, Some(750)),
            ("hu", "Holnapután hívd Annát", "hívd Annát", 2, None),
            ("tr", "Dişçi yarın 15:30'da", "Dişçi", 1, Some(930)),
            ("tr", "Yemek cumartesi saat 13:00", "Yemek", 2, Some(780)),
            ("tr", "Yemek akşam 8", "Yemek", 0, Some(1200)),
            ("tr", "Bu akşam 9'da dizi", "dizi", 0, Some(1260)),
            ("tr", "Akşam 9 buçukta dizi", "dizi", 0, Some(1290)),
            ("tr", "Akşam 8 de dizi", "dizi", 0, Some(1200)),
            ("tr", "Akşam 8de dizi", "dizi", 0, Some(1200)),
            ("tr", "Yarın sabah 9'da toplantı", "toplantı", 1, Some(540)),
            ("tr", "Yarın 15:30 da dişçi", "dişçi", 1, Some(930)),
            ("tr", "Cumartesi akşamı 8'de sinema", "sinema", 2, Some(1200)),
            ("tr", "Dişçi yarın saat 3'te", "Dişçi", 1, Some(900)),
            ("tr", "Dişçi yarın saat 3 buçukta", "Dişçi", 1, Some(930)),
            ("tr", "Dişçi saat 9 buçukta", "Dişçi", 0, Some(570)),
            ("tr", "Yarın saat 15 te dişçi", "dişçi", 1, Some(900)),
            ("tr", "Dişçi saat 15te", "Dişçi", 0, Some(900)),
            ("tr", "Cumartesi günü sinema", "sinema", 2, None),
            ("tr", "Dişçi bu cuma", "Dişçi", 1, None),
            ("tr", "Dişçi önümüzdeki salı günü", "Dişçi", 5, None),
            ("tr", "Ödevi yarına yap", "Ödevi yap", 1, None),
            ("tr", "DİŞÇİ PAZARTESİ 15:00", "DİŞÇİ", 4, Some(900)),
            ("tr", "5 de elma al", "5 de elma al", 0, None),
            ("tr", "3 buçuk kilo elma al", "3 buçuk kilo elma al", 0, None),
            ("tr", "2 saat 10 dakika çalış", "2 saat 10 dakika çalış", 0, None),
            ("tr", "Saat 3 tane al", "Saat 3 tane al", 0, None),
            ("tr", "Bu kitabı oku", "Bu kitabı oku", 0, None),
            ("tr", "Annemi ara öbür gün", "Annemi ara", 2, None),
            ("vi", "Nha sĩ ngày mai lúc 15h30", "Nha sĩ", 1, Some(930)),
            ("vi", "Ăn trưa thứ bảy 12 giờ", "Ăn trưa", 2, Some(720)),
            ("vi", "Họp 3 giờ chiều", "Họp", 0, Some(900)),
            ("ko", "내일 오후 3시 치과", "치과", 1, Some(900)),
            ("ko", "토요일 12시 30분 점심", "점심", 2, Some(750)),
            ("ko", "내일 15:30에 치과", "치과", 1, Some(930)),
            ("zh-cn", "明天下午3点看牙医", "看牙医", 1, Some(900)),
            ("zh-cn", "周六12点半午餐", "午餐", 2, Some(750)),
            ("zh-cn", "后天 15：30 开会", "开会", 2, Some(930)),
            ("zh-cn", "买2张票", "买2张票", 0, None),
            ("zh-tw", "明天下午3點30分看牙醫", "看牙醫", 1, Some(930)),
            ("zh-tw", "看牙醫 星期六 15:30", "看牙醫", 2, Some(930)),
            ("ja", "明日の15時に歯医者", "歯医者", 1, Some(900)),
            ("ja", "明後日 15時30分 会議", "会議", 2, Some(930)),
            ("ja", "土曜日に買い物", "買い物", 2, None),
            ("ja", "午後３時に電話", "電話", 0, Some(900)),
            ("ja", "明日の会議の資料", "明日の会議の資料", 0, None),
            ("ja", "今日中に返事", "今日中に返事", 0, None),
        ];
        let wrong = all.iter().filter_map(|(code, text, title, ahead, time)| {
            let e = read(&say(&["en", code]), text, t, t)?;
            let got = (e.title.as_str(), e.day.days() - t.days(), e.minutes);
            (got != (*title, *ahead, *time)).then(|| format!("{code}: {text} -> {got:?}"))
        });
        assert_eq!(wrong.collect::<Vec<_>>(), Vec::<String>::new());
    }
    #[test]
    fn signs_around_a_day_and_a_time() {
        let t = Date::new(2026, 12, 26); // Saturday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day.days() - t.days(), e.minutes)).unwrap();
        for s in ["Dentist 3 p.m.", "Dentist 3p.m.", "Dentist 3 p.m., please", "Dentist @3pm", "Dentist @ 3pm", "Dentist 3pm.", "Dentist 3pm!"] {
            assert_eq!((p(s).1, p(s).2), (0, Some(900)), "{s}");
        }
        assert_eq!(p("Dentist 3 p.m."), ("Dentist".into(), 0, Some(900)));
        assert_eq!(p("Dentist @3pm"), ("Dentist".into(), 0, Some(900)));
        assert_eq!(p("Dentist 9 a.m. tomorrow"), ("Dentist".into(), 1, Some(540)));
        assert_eq!(p("Dentist tomorrow at 5 a.m.!"), ("Dentist".into(), 1, Some(300)));
        assert_eq!(p("Dentist 3p.m.?"), ("Dentist".into(), 0, Some(900)));
        assert_eq!(p("Dentist tomorrow at 5 A.M.?!,"), ("Dentist".into(), 1, Some(300)));
        assert_eq!(p("Dentist tomorrow."), ("Dentist".into(), 1, None));
        assert_eq!(p("Dentist day after tomorrow"), ("Dentist".into(), 2, None));
        assert_eq!(p("Dentist the day after tomorrow at 3 p.m."), ("Dentist".into(), 2, Some(900)));
        assert_eq!(p("The day after tomorrow exam"), ("exam".into(), 2, None));
        assert_eq!(p("Dentist tomorrow! Bring the card."), ("Dentist Bring the card.".into(), 1, None));
        assert_eq!(p("Write to sam@3pm.com"), ("Write to sam@3pm.com".into(), 0, None));
        assert_eq!(p("Pay 12.50."), ("Pay 12.50.".into(), 0, None));
        assert_eq!(p("Read chapter 3."), ("Read chapter 3.".into(), 0, None));
    }
    #[test]
    fn an_hour_beside_a_day() {
        let t = Date::new(2026, 12, 26); // Saturday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day.days() - t.days(), e.minutes)).unwrap();
        for (text, title, ahead, time) in [
            ("Dentist tomorrow at 5", "Dentist", 1, Some(1020)),
            ("Dentist tomorrow @ 5", "Dentist", 1, Some(1020)),
            ("Dentist at 5 tomorrow", "Dentist", 1, Some(1020)),
            ("Dentist at 5 on Monday", "Dentist", 2, Some(1020)),
            ("Tomorrow at 9 dentist", "dentist", 1, Some(540)),
            ("Dentist on Monday at 10.", "Dentist", 2, Some(600)),
            ("Call Sam at 3", "Call Sam", 0, Some(900)),
            ("Dentist tomorrow at 5 pm", "Dentist", 1, Some(1020)),
            ("Dentist tomorrow at 5:30pm", "Dentist", 1, Some(1050)),
            ("Movie tonight at 8", "Movie", 0, Some(1200)),
            ("Tonight at 8 movie", "movie", 0, Some(1200)),
            ("Movie at 8 tonight", "Movie", 0, Some(1200)),
            ("Movie tonight 8pm", "Movie", 0, Some(1200)),
            ("Movie tonight at 8:30", "Movie", 0, Some(1230)),
            ("Movie tonight 8:30", "Movie", 0, Some(1230)),
            ("Movie at 8:30 tonight", "Movie", 0, Some(1230)),
            ("Movie tonight at 8.30", "Movie", 0, Some(1230)),
            ("Tonight dinner with Ann at 7:15", "dinner with Ann", 0, Some(1155)),
            ("Movie tonight 20:30", "Movie", 0, Some(1230)),
            ("Movie tonight at 12:15", "Movie", 0, Some(735)),
            ("Finish tonight, not at 8:30 am", "Finish not", 0, Some(510)),
            ("Movie today at 8:30", "Movie", 0, Some(510)),
            ("Run tomorrow morning at 6", "Run", 1, Some(360)),
            ("Run at 6 in the morning", "Run", 0, Some(360)),
            ("Dinner tomorrow evening at 7", "Dinner", 1, Some(1140)),
            ("Dinner 7 in the evening", "Dinner", 0, Some(1140)),
            ("Lunch at noon", "Lunch", 0, Some(720)),
            ("Lunch tomorrow at noon", "Lunch", 1, Some(720)),
            ("Lunch at noon on Friday", "Lunch", 6, Some(720)),
            ("Dinner in the evening at 7", "Dinner", 0, Some(1140)),
            ("In the evening 3 friends come", "In the evening 3 friends come", 0, None),
            ("Buy 2 evening dresses", "Buy 2 evening dresses", 0, None),
            ("Look at 5 houses", "Look at 5 houses", 0, None),
            ("Look at 5 houses tomorrow", "Look at 5 houses", 1, None),
            ("Buy 2 tickets tomorrow", "Buy 2 tickets", 1, None),
            ("Read about noon", "Read about noon", 0, None),
            ("Meet at 221 tomorrow", "Meet at 221", 1, None),
        ] {
            assert_eq!(p(text), (title.into(), ahead, time), "{text}");
        }
    }
    #[test]
    fn day_parts_survive_a_joiner_before_the_hour() {
        let today = Date::new(2026, 12, 24);
        for (lang, input, title, day, minutes) in
            [("tr", "Sinema yarın akşam saat 8:30", "Sinema", 1, 1230), ("tr", "Sinema yarın akşam saat 8", "Sinema", 1, 1200), ("en", "I am at 5:30 with Bob", "I am with Bob", 0, 330)]
        {
            let e = read(&say(&["en", lang]), input, today, today).unwrap();
            assert_eq!((e.title.as_str(), e.day, e.minutes), (title, today.add(day), Some(minutes)), "{input}");
        }
    }
    #[test]
    fn hours_the_way_they_are_said() {
        let t = Date::new(2026, 12, 24); // Thursday
        let all = [
            ("de", "Zahnarzt morgen um 9", "Zahnarzt", 1, Some(540)),
            ("de", "Zahnarzt am Montag um 3", "Zahnarzt", 4, Some(900)),
            ("de", "Kino heute Abend um 8", "Kino", 0, Some(1200)),
            ("de", "Kino morgen Abend um 8 Uhr", "Kino", 1, Some(1200)),
            ("de", "Kino morgen Abend 20 Uhr", "Kino", 1, Some(1200)),
            ("de", "Kino morgen um 8 Uhr abends", "Kino", 1, Some(1200)),
            ("de", "Arzt morgen früh um 8:30", "Arzt", 1, Some(510)),
            ("de", "Abends 2 Tabletten", "Abends 2 Tabletten", 0, None),
            ("de", "Um 5 Kisten bitten", "Um 5 Kisten bitten", 0, None),
            ("de", "Treffen morgen um 9 oder 10", "Treffen um 9 oder 10", 1, None),
            ("pl", "Dentysta jutro o 9", "Dentysta", 1, Some(540)),
            ("pl", "Dentysta jutro o godz. 15", "Dentysta", 1, Some(900)),
            ("pl", "Kino jutro o 8 wieczorem", "Kino", 1, Some(1200)),
            ("pl", "Kino jutro wieczorem o 8:30", "Kino", 1, Some(1230)),
            ("pl", "Dentysta jutro o 3 po południu", "Dentysta", 1, Some(900)),
            ("pl", "Rano 2 tabletki", "Rano 2 tabletki", 0, None),
            ("pl", "Artykuł o 3 miastach jutro", "Artykuł o 3 miastach", 1, None),
            ("ru", "Врач завтра в 9", "Врач", 1, Some(540)),
            ("ru", "Врач завтра в 9 утра", "Врач", 1, Some(540)),
            ("ru", "Кино завтра в 7 вечера", "Кино", 1, Some(1140)),
            ("ru", "Кино завтра в 7 часов вечера", "Кино", 1, Some(1140)),
            ("ru", "Кино завтра вечером в 7:30", "Кино", 1, Some(1170)),
            ("ru", "Обед в 2 часа дня", "Обед", 0, Some(840)),
            ("ru", "Отпуск 3 дня", "Отпуск 3 дня", 0, None),
            ("ru", "Вечером 2 таблетки", "Вечером 2 таблетки", 0, None),
            ("it", "Dentista domani alle 15", "Dentista", 1, Some(900)),
            ("it", "Dentista domani alle 9 e mezza", "Dentista", 1, Some(570)),
            ("it", "Cinema domani sera alle 8", "Cinema", 1, Some(1200)),
            ("it", "Cinema domani alle 8 di sera", "Cinema", 1, Some(1200)),
            ("it", "Dentista domani alle 3 del pomeriggio", "Dentista", 1, Some(900)),
            ("it", "Lavoro dalle 9 alle 11", "Lavoro dalle 9 alle 11", 0, None),
            ("cs", "Zubař zítra v 9", "Zubař", 1, Some(540)),
            ("cs", "Kino zítra v 8 večer", "Kino", 1, Some(1200)),
            ("cs", "Kino zítra večer v 8:30", "Kino", 1, Some(1230)),
            ("cs", "Oběd ve 2 odpoledne", "Oběd", 0, Some(840)),
            ("cs", "Večer 2 prášky", "Večer 2 prášky", 0, None),
            ("it", "Di sera 2 pastiglie", "Di sera 2 pastiglie", 0, None),
            ("pt", "Dentista amanhã às 9", "Dentista", 1, Some(540)),
            ("pt", "Dentista amanhã às 9 e meia", "Dentista", 1, Some(570)),
            ("pt", "Trabalho das 9 às 11", "Trabalho das 9 às 11", 0, None),
        ];
        for (code, text, title, ahead, minutes) in all {
            let e = read(&say(&["en", code]), text, t, t).unwrap();
            assert_eq!((e.title.as_str(), e.day, e.minutes), (title, t.add(ahead), minutes), "{text}");
        }
    }
    #[test]
    fn an_hour_on_its_own_in_spanish() {
        let t = Date::new(2026, 12, 24); // Thursday
        let all = [
            ("Dentista a las 9", "Dentista", 0, Some(540)),
            ("Dentista a las 9 mañana", "Dentista", 1, Some(540)),
            ("Dentista a las 9 el viernes", "Dentista", 1, Some(540)),
            ("Junta mañana a las 9 con Ana", "Junta con Ana", 1, Some(540)),
            ("Mañana a las 9 dentista", "dentista", 1, Some(540)),
            // The way it is said: nobody means the night.
            ("Comida mañana a la 1", "Comida", 1, Some(780)),
            ("Junta a las 3", "Junta", 0, Some(900)),
            ("Gimnasio a las 7", "Gimnasio", 0, Some(420)),
            // Counted to twenty-four.
            ("Tren a las 3 hrs", "Tren", 0, Some(180)),
            ("Tren a las 03", "Tren", 0, Some(180)),
            ("Junta mañana a las 17 horas", "Junta", 1, Some(1020)),
            // The part of the day is said in more than one way.
            ("Cena a las 9 en la noche", "Cena", 0, Some(1260)),
            ("Mañana a las 9 por la noche cena", "cena", 1, Some(1260)),
            ("Cena mañana por la noche a las 9", "Cena", 1, Some(1260)),
            ("Vuelo a las 3 de la madrugada", "Vuelo", 0, Some(180)),
            ("Comida a la 1 del mediodía", "Comida", 0, Some(780)),
            ("Junta a las 9 y media", "Junta", 0, Some(570)),
            ("Mañana a las 9 y media junta", "junta", 1, Some(570)),
            ("Cena a las 9 y media de la noche", "Cena", 0, Some(1290)),
            // What is counted, and what is not understood, stays as it is.
            ("Invitar a las 3 amigas", "Invitar a las 3 amigas", 0, None),
            ("Mañana llamar a las 2 clínicas", "llamar a las 2 clínicas", 1, None),
            ("Por la noche 3 pastillas", "Por la noche 3 pastillas", 0, None),
            ("Cambiar a la 2", "Cambiar a la 2", 0, None),
            ("Mañana a las 10 menos cuarto junta", "a las 10 menos cuarto junta", 1, None),
            ("Mañana a las 9 o 10 junta", "a las 9 o 10 junta", 1, None),
            ("Ir a las 25", "Ir a las 25", 0, None),
            ("Clase de las 9 a las 11", "Clase de las 9 a las 11", 0, None),
            ("Regar a las 7 y a las 8", "Regar a las 7 y a las 8", 0, None),
            ("Estudiar 3 y media horas", "Estudiar 3 y media horas", 0, None),
        ];
        let wrong = all.iter().filter_map(|(text, title, ahead, time)| {
            let e = read(&say(&["en", "es"]), text, t, t)?;
            let got = (e.title.as_str(), e.day.days() - t.days(), e.minutes);
            (got != (*title, *ahead, *time)).then(|| format!("{text} -> {got:?}"))
        });
        assert_eq!(wrong.collect::<Vec<_>>(), Vec::<String>::new());
    }
    #[test]
    fn portuguese_noon_evening_and_short_months() {
        let today = Date::new(2026, 12, 24);
        let lang = say(&["en", "pt"]);
        for (text, title, days, time) in [
            ("Almoço ao meio-dia", "Almoço", 0, Some(720)),
            ("Almoço amanhã ao meio-dia e meia", "Almoço", 1, Some(750)),
            ("Almoço ao meio-dia no sábado", "Almoço", 2, Some(720)),
            ("Jantar sábado à noite às 8:30", "Jantar", 2, Some(1230)),
            ("Dentista amanhã de manhã às 9", "Dentista", 1, Some(540)),
            ("Voo às 3 da madrugada", "Voo", 0, Some(180)),
            ("Reunião 3h à tarde", "Reunião", 0, Some(900)),
            ("Dentista 5 de fev às 15h", "Dentista", 43, Some(900)),
            ("Festa 31 dez", "Festa", 7, None),
            ("À noite 3 comprimidos", "À noite 3 comprimidos", 0, None),
            ("De manhã 2 comprimidos", "De manhã 2 comprimidos", 0, None),
            ("Ligar para o Meio-dia Bar", "Ligar para o Meio-dia Bar", 0, None),
            ("Trocar 5 dez por 10", "Trocar 5 dez por 10", 0, None),
            ("Lembrete às 8 e meia", "Lembrete", 0, Some(510)),
        ] {
            let e = read(&lang, text, today, today).unwrap();
            assert_eq!((e.title.as_str(), e.day, e.minutes), (title, today.add(days), time), "{text}");
        }
    }

    #[test]
    fn this_day() {
        let t = Date::new(2026, 12, 23); // Wednesday
        let p = |s: &str| read(&some(), s, t, t).map(|e| (e.title, e.day.days() - t.days(), e.minutes)).unwrap();
        assert_eq!(p("Exam this Friday"), ("Exam".into(), 2, None));
        assert_eq!(p("This Friday exam"), ("exam".into(), 2, None));
        assert_eq!(p("Exam this Friday 3pm"), ("Exam".into(), 2, Some(900)));
        // Whether "next" skips one depends on who says it, so it is the nearest one too.
        assert_eq!(p("Exam next Friday"), ("Exam".into(), 2, None));
        assert_eq!(p("Exam on next Friday."), ("Exam".into(), 2, None));
        assert_eq!(p("Exam next fri 3pm"), ("Exam".into(), 2, Some(900)));
        assert_eq!(p("Exam next Thursday"), ("Exam".into(), 1, None));
        assert_eq!(p("Exam next Wednesday"), ("Exam".into(), 7, None));
        assert_eq!(p("Egzamin w ten piątek"), ("Egzamin".into(), 2, None));
        assert_eq!(p("Kino w tę sobotę"), ("Kino".into(), 3, None));
        assert_eq!(p("Read this tomorrow"), ("Read this".into(), 1, None));
        assert_eq!(p("Watch this sun rise"), ("Watch this sun rise".into(), 0, None));
        assert_eq!(p("Finish this report"), ("Finish this report".into(), 0, None));
        assert_eq!(p("Read next chapter tomorrow"), ("Read next chapter".into(), 1, None));
    }
    #[test]
    fn dates() {
        let t = Date::new(2026, 12, 24); // Thursday
        let all = [
            ("en", "Dentist Jan 5 3pm", "Dentist", "2027-01-05", Some(900)),
            ("en", "Dentist 3pm on January 5th", "Dentist", "2027-01-05", Some(900)),
            ("en", "Dentist on the 5th of January at 15:30", "Dentist", "2027-01-05", Some(930)),
            ("en", "Party 31 Dec", "Party", "2026-12-31", None),
            ("en", "Party Dec 24", "Party", "2026-12-24", None),
            ("en", "Party Dec 23", "Party", "2027-12-23", None),
            ("en", "Trip May 5, 2028", "Trip", "2028-05-05", None),
            ("en", "Trip 2027-05-05 9:00", "Trip", "2027-05-05", Some(540)),
            ("en", "Dentist Tuesday, January 5", "Dentist", "2027-01-05", None),
            ("en", "Birthday Feb 29", "Birthday", "2028-02-29", None),
            ("en", "Jan 5 dentist", "dentist", "2027-01-05", None),
            ("en", "Party sat Jan 9 with Sam", "Party with Sam", "2027-01-09", None),
            ("en", "Dentist Jan. 5", "Dentist", "2027-01-05", None),
            ("en", "Dentist Jan 5 3pm with Sam", "Dentist with Sam", "2027-01-05", Some(900)),
            ("en", "Trip Dec 25 2037", "Trip", "2037-12-25", None),
            ("en", "Dentist Jan 5 at 3pm with Sam", "Dentist with Sam", "2027-01-05", Some(900)),
            ("en", "Lunch on Jan 5 with Sam", "Lunch with Sam", "2027-01-05", None),
            ("en", "Dentist Tues Jan 5", "Dentist", "2027-01-05", None),
            ("en", "Dinner with Sam Jan 5", "Dinner with Sam", "2027-01-05", None),
            // Not dates.
            ("en", "Top 10 December songs", "Top 10 December songs", "2026-12-24", None),
            ("en", "Review the 5 May report", "Review the 5 May report", "2026-12-24", None),
            ("de", "Urlaub für Mai 5 Tage", "Urlaub für Mai 5 Tage", "2026-12-24", None),
            ("pt", "Dar ao Marco 20", "Dar ao Marco 20", "2026-12-24", None),
            ("hu", "Fogorvos 2026. január 5.", "Fogorvos 2026. január 5.", "2026-12-24", None),
            ("ko", "2026년 1월 5일 치과", "2026년 1월 5일 치과", "2026-12-24", None),
            ("tr", "Dişçi 2026 5 Ocak", "Dişçi 2026 5 Ocak", "2026-12-24", None),
            ("en", "In May 5 days off", "In May 5 days off", "2026-12-24", None),
            ("en", "Email Jan 3 times", "Email Jan 3 times", "2026-12-24", None),
            ("en", "Top 10 Dec songs", "Top 10 Dec songs", "2026-12-24", None),
            ("en", "Review 2025-01-15 report", "Review 2025-01-15 report", "2026-12-24", None),
            ("en", "Trip Dec 25 2025", "Trip Dec 25 2025", "2026-12-24", None),
            ("en", "Dinner 5 Jan's place", "Dinner 5 Jan's place", "2026-12-24", None),
            ("de", "Im Mai 5 Tage Urlaub", "Im Mai 5 Tage Urlaub", "2026-12-24", None),
            ("vi", "Nghỉ 5 tháng 2 tuần", "Nghỉ 5 tháng 2 tuần", "2026-12-24", None),
            ("vi", "Mỗi ngày 5h tập thể dục", "Mỗi ngày tập thể dục", "2026-12-24", Some(300)),
            ("pt", "Todo dia 8h academia", "Todo dia academia", "2026-12-24", Some(480)),
            ("it", "Visitare il Mar Morto", "Visitare il Mar Morto", "2026-12-24", None),
            ("ja", "2月30日に歯医者", "2月30日に歯医者", "2026-12-24", None),
            ("en", "Call May", "Call May", "2026-12-24", None),
            ("en", "Party Feb 30", "Party Feb 30", "2026-12-24", None),
            ("en", "Call May 5 pm", "Call May", "2026-12-24", Some(1020)),
            ("en", "Read the May 5 report", "Read the May 5 report", "2026-12-24", None),
            ("en", "Trip 2027-13-05", "Trip 2027-13-05", "2026-12-24", None),
            ("de", "Zahnarzt am 5. Januar um 15 Uhr", "Zahnarzt", "2027-01-05", Some(900)),
            ("fr", "Dentiste le 1er février à 15h30", "Dentiste", "2027-02-01", Some(930)),
            ("es", "Dentista el 5 de enero de 2028 a las 15:30", "Dentista", "2028-01-05", Some(930)),
            ("es", "Cena mar 20:00", "Cena", "2026-12-29", Some(1200)),
            ("it", "Dentista il 5 gennaio alle 15:30", "Dentista", "2027-01-05", Some(930)),
            ("pt", "Dentista no dia 5 de março às 9h", "Dentista", "2027-03-05", Some(540)),
            ("pl", "Dentysta 5 stycznia o 15:30", "Dentysta", "2027-01-05", Some(930)),
            ("cs", "Zubař 5. ledna v 15:30", "Zubař", "2027-01-05", Some(930)),
            ("hu", "Fogorvos január 5-én 15:30", "Fogorvos", "2027-01-05", Some(930)),
            ("tr", "Dişçi 5 Ocak'ta 15:30", "Dişçi", "2027-01-05", Some(930)),
            ("ru", "Стоматолог 5 января в 15:30", "Стоматолог", "2027-01-05", Some(930)),
            ("vi", "Nha sĩ vào ngày 5 tháng 12 lúc 15h30", "Nha sĩ", "2027-12-05", Some(930)),
            ("ko", "1월 5일 오후 3시 치과", "치과", "2027-01-05", Some(900)),
            ("ko", "1월5일에 치과", "치과", "2027-01-05", None),
            ("ja", "1月5日15時に歯医者", "歯医者", "2027-01-05", Some(900)),
            ("ja", "12月31日に買い物", "買い物", "2026-12-31", None),
            ("ja", "1月5日中に返事", "1月5日中に返事", "2026-12-24", None),
            ("de", "Zahnarzt Di 5. Okt. 15 Uhr", "Zahnarzt", "2027-10-05", Some(900)),
            ("fr", "Dentiste mar 5 janvier avec Luc", "Dentiste avec Luc", "2027-01-05", None),
            ("fr", "Dentiste 5 fevrier", "Dentiste", "2027-02-05", None),
            ("es", "Dentista el 5 de enero del 2028", "Dentista", "2028-01-05", None),
            ("pl", "Spotkanie 5 stycznia z Anną", "Spotkanie z Anną", "2027-01-05", None),
            ("hu", "Fogorvos 2028. január 5.", "Fogorvos", "2028-01-05", None),
            ("hu", "Fogorvos május 5. Annával", "Fogorvos Annával", "2027-05-05", None),
            ("fr", "Dîner avec Sam 5 janvier", "Dîner avec Sam", "2027-01-05", None),
            ("de", "Geschenk für Sun 5. Januar", "Geschenk für Sun", "2027-01-05", None),
            ("de", "Zahnarzt 5. Jan um 15 Uhr", "Zahnarzt", "2027-01-05", Some(900)),
            ("ru", "Стоматолог 5 января 2028г.", "Стоматолог", "2028-01-05", None),
            ("vi", "Nha sĩ thứ ba ngày 5 tháng 1", "Nha sĩ", "2027-01-05", None),
            ("zh-cn", "1月5日周二看牙医", "看牙医", "2027-01-05", None),
            ("tr", "Dişçi 5 KASIM", "Dişçi", "2027-11-05", None),
            ("tr", "Dişçi 5 NİSAN", "Dişçi", "2027-04-05", None),
            ("tr", "Dişçi 5 Ocak Salı 15:30", "Dişçi", "2027-01-05", Some(930)),
            ("ru", "Стоматолог 5 января 2028 года", "Стоматолог", "2028-01-05", None),
            ("ru", "Стоматолог 5-го янв", "Стоматолог", "2027-01-05", None),
            ("vi", "Nha sĩ 5 tháng 1 năm 2028", "Nha sĩ", "2028-01-05", None),
            ("ko", "2028년 1월 5일 치과", "치과", "2028-01-05", None),
            ("ja", "2028年 1月5日 歯医者", "歯医者", "2028-01-05", None),
            ("zh-cn", "1月5号下午3点看牙医", "看牙医", "2027-01-05", Some(900)),
            ("zh-tw", "2028年1月5日 看牙醫", "看牙醫", "2028-01-05", None),
        ];
        let wrong = all.iter().filter_map(|(code, text, title, day, time)| {
            let e = read(&say(&["en", code]), text, t, t)?;
            let got = (e.title.as_str(), e.day.key(), e.minutes);
            (got != (*title, day.to_string(), *time)).then(|| format!("{code}: {text} -> {got:?}"))
        });
        assert_eq!(wrong.collect::<Vec<_>>(), Vec::<String>::new());
    }
    #[test]
    fn relative_appointments_follow_the_clock_not_the_calendar_page() {
        let today = Date::new(2026, 12, 31);
        let now = today.at(23 * 60 + 45);
        let page = today.add(9);
        for (input, minutes, title) in
            [("半小时后开会", 15, "开会"), ("一个半小时后，复盘", 75, "复盘"), ("１小時２０分鐘後出門", 65, "出門"), ("二十五分钟后 接人", 10, "接人"), ("一刻钟后重启", 0, "重启")]
        {
            let event = parse_at(input, now, page).unwrap();
            assert_eq!(event, Entry { title: title.into(), day: today.add(1), minutes: Some(minutes) });
        }
        assert_eq!(parse_at("半小时后", now, page), None);
        assert_eq!(parse_at("一小时二十分后出门", now, page).unwrap(), Entry { title: "出门".into(), day: today.add(1), minutes: Some(65) });
        assert_eq!(parse_at("半分钟后出门", now, page).unwrap().minutes, None);
        for text in ["三天后再说", "5秒后", "开会后反馈", "25小时后开会", "准备五分钟后出门"] {
            assert_eq!(parse_at(text, now, page).unwrap(), Entry { title: text.into(), day: page, minutes: None });
        }
    }
    #[test]
    fn arabic_times_work_without_changing_the_interface_language() {
        let today = Date::new(2026, 12, 24);
        for (text, title, days, minutes) in [
            ("اجتماع الخميس 3 العصر", "اجتماع", 7, 900),
            ("تمرين بكرة الساعة 7 الصبح", "تمرين", 1, 420),
            ("قهوة 11 الصبح", "قهوة", 0, 660),
            ("عشاء 8 بالليل", "عشاء", 0, 1200),
            ("اتصال ٣:٣٠ بالعصر", "اتصال", 0, 930),
            ("رحلة ۱۲ بالصبح", "رحلة", 0, 0),
        ] {
            let event = read(&some(), text, today, today).unwrap();
            assert_eq!(event, Entry { title: title.into(), day: today.add(days), minutes: Some(minutes) }, "{text}");
        }
    }
    #[test]
    fn chinese_spoken_clocks_keep_titles_and_calendar_days() {
        let today = Date::new(2026, 12, 24);
        let page = today.add(5);
        for (code, text, title, day, time) in [
            ("zh-cn", "明晚八点半看电影", "看电影", 1, Some(1230)),
            ("zh-cn", "周六下午两点一刻开会", "开会", 2, Some(855)),
            ("zh-cn", "今晚８：３０接人", "接人", 0, Some(1230)),
            ("zh-cn", "明天十点零五分复诊", "复诊", 1, Some(605)),
            ("zh-cn", "中午十一点半吃饭", "吃饭", 5, Some(690)),
            ("zh-cn", "中午11:30吃饭", "吃饭", 5, Some(690)),
            ("zh-cn", "下周三十点开会", "开会", 6, Some(600)),
            ("zh-cn", "明天上午十点开会", "开会", 1, Some(600)),
            ("zh-cn", "下周五下午三点复盘", "复盘", 8, Some(900)),
            ("zh-cn", "下个星期一开会", "开会", 4, None),
            ("zh-tw", "下週日下午兩點出發", "出發", 10, Some(840)),
            ("zh-cn", "下周计划", "下周计划", 5, None),
            ("zh-tw", "明早九點三刻看牙醫", "看牙醫", 1, Some(585)),
            ("zh-tw", "下午兩點二十分開會", "開會", 5, Some(860)),
            ("zh-cn", "买两张票", "买两张票", 5, None),
            ("zh-cn", "一点心意", "一点心意", 5, None),
            ("zh-cn", "明晚看电影", "明晚看电影", 5, None),
            ("zh-cn", "明晚八点六十分看电影", "明晚八点六十分看电影", 5, None),
        ] {
            let e = read(&say(&["en", code]), text, today, page).unwrap();
            assert_eq!((e.title.as_str(), e.day, e.minutes), (title, today.add(day), time), "{text}");
        }
    }

    #[test]
    fn chinese_and_japanese_side_by_side() {
        let t = Date::new(2026, 12, 24);
        let p = |s: &str| read(&say(&["en", "ja", "zh-cn"]), s, t, t).map(|e| (e.title, e.day.days() - t.days(), e.minutes)).unwrap();
        assert_eq!(p("明天下午3点看牙医"), ("看牙医".into(), 1, Some(900)));
        assert_eq!(p("明日の15時に歯医者"), ("歯医者".into(), 1, Some(900)));
        assert_eq!(p("今日中に返事"), ("今日中に返事".into(), 0, None), "by the end of today, which is no day to put it on");
    }
    #[test]
    fn a_page_of_another_day() {
        let (t, page) = (Date::new(2026, 12, 24), Date::new(2026, 12, 30));
        let p = |s: &str| read(&some(), s, t, page).map(|e| (e.title, e.day));
        assert_eq!(p("Lunch 13:00"), Some(("Lunch".into(), page)), "no day is named");
        assert_eq!(p("Lunch today 13:00"), Some(("Lunch".into(), t)));
        assert_eq!(p("Obiad dzisiaj"), Some(("Obiad".into(), t)));
        assert_eq!(p("Lunch tomorrow"), Some(("Lunch".into(), t.add(1))));
        // Only the first day counts, also when it is today.
        assert_eq!(p("Today read the Monday report"), Some(("read the Monday report".into(), t)));
    }
    #[test]
    fn sums_with_days() {
        // A Thursday.
        let t = Date::new(2026, 12, 24);
        let sum = |s: &str| total(&say(&["en", "de", "pl"]), s, t);
        let day = |y, m, d| Some(Sum::Day(Date::new(y, m, d)));
        assert_eq!(sum("today + 90"), day(2027, 3, 24));
        assert_eq!(sum("Tomorrow+2 days"), day(2026, 12, 27));
        assert_eq!(sum("heute - 10d"), day(2026, 12, 14));
        assert_eq!(sum("5 march - 1"), day(2027, 3, 4));
        assert_eq!(sum("2024-02-28 + 2"), day(2024, 3, 1));
        for no in ["100-10-20+5", "2024-2-01 + 2", "2024-02-011 + 1", "2024-2-010 + 1", "today - 100-10-20"] {
            assert_eq!(sum(no), None, "{no}");
        }
        assert_eq!(sum("friday - today"), Some(Sum::Days(1)));
        assert_eq!(sum("today - 5 march"), Some(Sum::Days(71)));
        assert_eq!(sum("1.2.2027 - dziś"), Some(Sum::Days(39)));
        assert_eq!(sum("today - 2026-01-01"), Some(Sum::Days(357)));
        assert_eq!(sum("24.12. - today"), Some(Sum::Days(0)));
        assert_eq!(sum("1.2. - 1"), day(2027, 1, 31));
        assert_eq!(sum("2027.2.1. + 1"), day(2027, 2, 2));
        for no in ["", "+", "today", "today +", "today -", "today + tomorrow", "today + 5 apples", "today + 99999999999", "sun + moon", "today - friday lunch"] {
            assert_eq!(sum(no), None, "{no}");
        }
        for no in ["2 + 2", "1.2 - 1", "1.2.3 + 1", "24.13. + 1", "0.1. + 1", "30.2.2027 + 1"] {
            assert_eq!(sum(no), None, "{no}");
        }
    }
    #[test]
    fn negative_durations_are_not_timers() {
        for text in ["-5m", "1h -30m", "1h-30m", "1:-30", "-1:90", "−5m", "－5m"] {
            assert_eq!(duration(text), None, "{text}");
            assert_eq!(timer(&format!("timer {text}")), None, "{text}");
        }
        assert_eq!(duration("1h, 30m"), Some(5400));
        assert_eq!(timer("timer 1.5h"), Some(5400));
        assert_eq!(timer("timer 1:30"), Some(90));
    }

    #[test]
    fn timers_understand_spoken_chinese_durations() {
        for (text, seconds) in [("半分钟", 30), ("一分钟半", 90), ("兩分半", 150), ("1小时2分半", 3750)] {
            assert_eq!(timer(&format!("倒计时{text}")), Some(seconds));
            assert_eq!(duration(text), Some(seconds));
        }
        for (s, secs) in [("二十五分钟", 1500), ("半个小时", 1800), ("一個半小時", 5400), ("两小时半", 9000), ("１小时十五分30秒", 4530), ("三刻鐘", 2700), ("二十四小时", DAY_MAX)]
        {
            assert_eq!(duration(s), Some(secs), "{s}");
            assert_eq!(timer(&format!("倒计时{s}")), Some(secs));
            assert_eq!(timer(&format!("{s}倒數")), Some(secs));
        }
        for bad in ["一", "半", "二十五小时", "一分半秒", "一小时后提醒我", "半小时半", "二十四小时一秒", "零分钟", "999999999999999999999小时"] {
            assert_eq!(duration(bad), None, "{bad}");
        }
    }
    #[test]
    fn timer_units_keep_combining_marks_and_accept_local_digits() {
        for input in ["੧5m", "૧5m", "୧5m", "௧5m", "౧5m", "೧5m", "൧5m"] {
            assert_eq!(duration(input), Some(900), "{input}");
            assert_eq!(timer(&format!("timer {input}")), Some(900));
        }
        assert_eq!(duration("၁5m"), None, "unknown digits must not disappear");
        for (command, seconds) in [
            ("จับเวลา 2 ชั่วโมง", 7200),
            ("ตั้งเวลา 1ชม. 30นาที", 5400),
            ("จับเวลา ๓๐ นาที", 1800),
            ("টাইমার 2 ঘণ্টা", 7200),
            ("টাইমার ৩০ সেকেন্ড", 30),
            ("টাইমার ১ ঘন্টা ৫ মিনিট", 3900),
            ("टाइमर 2 घण्टे", 7200),
            ("टाइमर २ घंटे", 7200),
            ("टाइमर १:३०", 90),
            ("مؤقت ٢٥ دقيقة", 1500),
            ("تايمر ۳ دقائق", 180),
        ] {
            let (_, value) = command.split_once(' ').unwrap();
            assert_eq!(timer(command), Some(seconds), "{command}");
            assert_eq!(duration(value), Some(seconds), "{value}");
        }
        assert_eq!(timer("จับเวลา -๕ นาที"), None);
        assert_eq!(timer("টাইমার ২৫ ঘণ্টা"), None);
        assert_eq!(timer("टाइमर २ घंटे काम"), None);
    }
    #[test]
    fn durations() {
        for invalid in ["1:2:3:4", "99:00:00", "-1:00", "1:-30"] {
            assert_eq!(duration(invalid), None, "{invalid}");
            assert_eq!(timer(&format!("timer {invalid}")), None, "{invalid}");
        }
        for (s, v) in [
            ("90:00", 5400),
            ("0:59", 59),
            ("25", 1500),
            ("10m", 600),
            ("1h 30m", 5400),
            ("1ч 30м", 5400),
            ("2 часа 5 минут", 7500),
            ("1,5 ч", 5400),
            ("90 сек", 90),
            ("1 минута 30 секунд", 90),
            ("1h30", 5400),
            ("90s", 90),
            ("1:30", 90),
            ("1:30:00", 5400),
            ("0:01:05", 65),
            ("1:60", 120),
            ("1:90", 150),
            ("0:90", 90),
            ("1:00:60", 3660),
            ("1:60:00", 7200),
            ("99:00:00", 0),
            ("5 min", 300),
            ("0", 0),
            ("abc", 0),
            ("99999999999999999999h", 0),
            ("1.5h", 5400),
            ("2,5 min", 150),
            ("0.5 h 10m", 2400),
            ("1..5h", 0),
            ("1.5", 0),
            ("5-10 min", 0),
            ("1 minute", 60),
            ("30 seconds", 30),
            ("2 hrs 1 second", 7201),
            ("1 godzinę 2 minuty", 3720),
            ("45 sekund", 45),
            ("5/10m", 0),
            ("1 30m", 0),
            ("1h, 30m", 5400),
            ("5m.", 300),
            ("1h,30m", 5400),
            ("1h .5m", 3630),
            (",5 min", 30),
            ("5 m", 300),
            ("5m!", 300),
            ("0:05:30", 330),
            ("1h 30", 5400),
            ("1h 30m 15s", 5415),
            ("5m 30", 330),
        ] {
            assert_eq!(length(&some(), s).unwrap_or(0), v, "{s}");
        }
        for (s, v) in [
            ("timer .5h", 1800),
            ("Timer 10 Minuten", 600),
            ("minuteur 1h 30min", 5400),
            ("计时10分钟", 600),
            ("计时器 10", 600),
            ("计时器10分钟", 600),
            ("10分钟倒计时", 600),
            ("計時器 10 分鐘", 600),
            ("计时器 -10", 0),
            ("计时器 10分钟开会", 0),
            ("10分タイマー", 600),
            ("タイマー １時間３０分", 5400),
            ("타이머 25", 1500),
            ("zamanlayıcı 90 sn", 90),
            ("sayac 10", 600),
            ("hẹn giờ 5 phút", 300),
            ("timer 1:30:00", 5400),
            ("timer", 0),
            ("timers 10", 0),
        ] {
            assert_eq!(timer(s).unwrap_or(0), v, "{s}");
        }
    }
}
