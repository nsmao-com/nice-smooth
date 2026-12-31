//! Civil dates. Times are "local seconds": seconds since 1970-01-01 on the user's own clock.
use serde::{Deserialize, Serialize};

pub const DAY: i64 = 86_400;

// Calendar facts from System.Globalization.ChineseLunisolarCalendar, lunar years 1901–2100.
// For each year: (ToDateTime(year, 1, 1).DayOfYear - 1) << 17 | GetLeapMonth(year) << 13
// | one bit per chronological month, low bit first, set when GetDaysInMonth is 30 rather than 29.
// This makes lookup independent of Windows locale, time zone and any installed runtime.
#[rustfmt::skip]
const LUNAR_YEARS: [u32; 200] = [
    0x620752, 0x4c0ea5, 0x38d64a, 0x5c064b, 0x440a9b, 0x30b556, 0x56056a, 0x400b59, 0x2a7752, 0x500752, // 1901
    0x3afb25, 0x600b25, 0x480a4b, 0x32d4ab, 0x5802ad, 0x42056b, 0x2c6b69, 0x520da9, 0x3f1d92, 0x640e92, // 1911
    0x4c0d25, 0x36da4d, 0x5c0a56, 0x4602b6, 0x2eb5b5, 0x5606d4, 0x400ea9, 0x2c7e92, 0x500e92, 0x3aed26, // 1921
    0x5e052b, 0x480a57, 0x32d2b6, 0x580b5a, 0x4406d4, 0x2e8ec9, 0x520749, 0x3d1693, 0x620a93, 0x4c052b, // 1931
    0x34ea5b, 0x5a0aad, 0x46056a, 0x30bb55, 0x560ba4, 0x400b49, 0x2a7a93, 0x500a95, 0x39152d, 0x5e0536, // 1941
    0x480aad, 0x34d5aa, 0x5805b2, 0x420da5, 0x2e9d4a, 0x540d4a, 0x3d2a95, 0x600a97, 0x4c0556, 0x36eab5, // 1951
    0x5a0ad5, 0x4606d2, 0x30aea5, 0x560ea5, 0x40064a, 0x288c97, 0x4e0a9b, 0x3b155a, 0x5e056a, 0x480b69, // 1961
    0x34d752, 0x5a0b52, 0x420b25, 0x2cb64b, 0x520a4b, 0x3d34ab, 0x6002ad, 0x4a056d, 0x36eb69, 0x5c0da9, // 1971
    0x460d92, 0x30bd25, 0x560d25, 0x417a4d, 0x640a56, 0x4e02b6, 0x38e5b5, 0x5e06d5, 0x480ea9, 0x34de92, // 1981
    0x5a0e92, 0x440d26, 0x2c8a56, 0x500a57, 0x3d34d6, 0x62035a, 0x4a06d5, 0x36d6c9, 0x5c0749, 0x460693, // 1991
    0x2eb52b, 0x54052b, 0x3e0a5b, 0x2a755a, 0x4e056a, 0x391b55, 0x600ba4, 0x4a0b49, 0x32da93, 0x580a95, // 2001
    0x42052d, 0x2caaad, 0x500ab5, 0x3d55aa, 0x6205d2, 0x4c0da5, 0x36fd4a, 0x5c0d4a, 0x460c95, 0x30b52e, // 2011
    0x540556, 0x3e0ab5, 0x2a75b2, 0x5006d2, 0x38eea5, 0x5e0725, 0x48064b, 0x32cc97, 0x560cab, 0x42055a, // 2021
    0x2c8ad6, 0x520b69, 0x3d9752, 0x620b52, 0x4c0b25, 0x36fa4b, 0x5a0a4b, 0x4404ab, 0x2ec55b, 0x5405ad, // 2031
    0x3e0b6a, 0x2a7b52, 0x500d92, 0x3b1d25, 0x5e0d25, 0x480a55, 0x32d4ad, 0x5804b6, 0x4005b5, 0x2c8daa, // 2041
    0x520ec9, 0x3f3e92, 0x620e92, 0x4c0d26, 0x36ea56, 0x5a0a57, 0x4404d6, 0x2ea6d5, 0x540755, 0x400749, // 2051
    0x288e93, 0x4e0693, 0x39152b, 0x5e052b, 0x460a5b, 0x32d55a, 0x58056a, 0x420b65, 0x2cb74a, 0x520b4a, // 2061
    0x3d3a95, 0x620a95, 0x4a052d, 0x34eaad, 0x5a0ab5, 0x4605aa, 0x2eaba5, 0x540da5, 0x400d4a, 0x2a9c95, // 2071
    0x4e0c96, 0x39194e, 0x5e0556, 0x480ab5, 0x32d5b2, 0x5806d2, 0x420ea5, 0x2eae4a, 0x50068b, 0x3b2c97, // 2081
    0x6004ab, 0x4a055b, 0x34ead6, 0x5a0b6a, 0x460752, 0x30b725, 0x540b45, 0x3e0a8b, 0x28749b, 0x4e04ab, // 2091
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Date {
    pub y: i32,
    pub m: u8,
    pub d: u8,
}

impl Date {
    pub fn new(y: i32, m: u8, d: u8) -> Self {
        Self { y, m, d }
    }
    /// Days since 1970-01-01.
    pub fn days(&self) -> i64 {
        let y = self.y as i64 - (self.m <= 2) as i64;
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (self.m as i64 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + self.d as i64 - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }
    pub fn from_days(z: i64) -> Self {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        Self { y: (yoe + era * 400 + (m <= 2) as i64) as i32, m, d }
    }
    pub fn add(&self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }
    /// 0 = Monday … 6 = Sunday.
    pub fn weekday(&self) -> usize {
        (self.days() + 3).rem_euclid(7) as usize
    }
    pub fn month_len(&self) -> u8 {
        match self.m {
            2 => 28 + ((self.y % 4 == 0 && self.y % 100 != 0) || self.y % 400 == 0) as u8,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    pub fn add_months(&self, n: i32) -> Self {
        let t = self.y * 12 + self.m as i32 - 1 + n;
        let mut r = Self { y: t.div_euclid(12), m: (t.rem_euclid(12) + 1) as u8, d: 1 };
        r.d = self.d.min(r.month_len());
        r
    }
    pub fn week_start(&self, monday: bool) -> Self {
        self.add(-(if monday { self.weekday() } else { (self.weekday() + 1) % 7 } as i64))
    }
    pub fn at(&self, minutes: i64) -> i64 {
        self.days() * DAY + minutes * 60
    }
    pub fn of(secs: i64) -> Self {
        Self::from_days(secs.div_euclid(DAY))
    }
    pub fn key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
    /// The Gregorian year of lunar New Year, numbered month, leap marker and day.
    fn lunar_parts(self) -> Option<(i32, usize, bool, usize)> {
        if !(1901..=2101).contains(&self.y) {
            return None;
        }
        let days = self.days();
        for year in [self.y, self.y - 1] {
            let Some(&entry) = LUNAR_YEARS.get((year - 1901) as usize) else { continue };
            let mut offset = days - Self::new(year, 1, 1).days() - i64::from(entry >> 17);
            if offset < 0 {
                continue;
            }
            let leap = ((entry >> 13) & 15) as usize;
            for index in 1..=12 + usize::from(leap != 0) {
                let len = 29 + i64::from((entry >> (index - 1)) & 1);
                if offset < len {
                    let month = index - usize::from(leap != 0 && index >= leap);
                    return Some((year, month, index == leap, offset as usize + 1));
                }
                offset -= len;
            }
            break;
        }
        None
    }
    pub fn lunar(self, with_year: bool) -> Option<String> {
        let (year, month, leap, day) = self.lunar_parts()?;
        let traditional = crate::i18n::language_code() == "zh-tw";
        let months = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", if traditional { "臘" } else { "腊" }];
        let days = [
            "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十", "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十", "廿一", "廿二", "廿三",
            "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
        ];
        let prefix = match (leap, traditional) {
            (true, true) => "閏",
            (true, false) => "闰",
            _ => "",
        };
        let mut date = String::new();
        if with_year {
            let cycle = (year - 4) as usize;
            date.push("甲乙丙丁戊己庚辛壬癸".chars().nth(cycle % 10)?);
            date.push("子丑寅卯辰巳午未申酉戌亥".chars().nth(cycle % 12)?);
            date.push_str("年 ");
        }
        Some(format!("{date}{prefix}{}月{}", months[month - 1], days[day - 1]))
    }
    /// Civil (Friday epoch) Hijri calendar. This is a day label, not a prediction of moon visibility.
    pub fn civil_hijri(self) -> Option<String> {
        let elapsed = self.days() - Self::new(622, 7, 19).days();
        if elapsed < 0 {
            return None;
        }
        // Each 30-year cycle has eleven intercalary days, all at the ends of years.
        let mut y = 1 + elapsed / 10631 * 30;
        let mut day = elapsed % 10631;
        loop {
            let length = 354 + i64::from((11 * y + 14) % 30 < 11);
            if day < length {
                break;
            }
            day -= length;
            y += 1;
        }
        let names = ["Muharram", "Safar", "Rabi I", "Rabi II", "Jumada I", "Jumada II", "Rajab", "Sha'ban", "Ramadan", "Shawwal", "Dhu al-Qadah", "Dhu al-Hijjah"];
        // The final month absorbs the leap day.
        let pair = (day / 59).min(5);
        let rest = day - pair * 59;
        let month = (pair * 2) as usize + usize::from(rest >= 30);
        let d = if rest >= 30 { rest - 29 } else { rest + 1 };
        Some(format!("{d} {} {y}", names[month]))
    }
    /// Apply Bangladesh's 2019 revision uniformly, including when browsing earlier years.
    pub fn bangla(self) -> Option<String> {
        let start = self.y.checked_sub(i32::from((self.m, self.d) < (4, 14)))?;
        if start <= 593 {
            return None;
        }
        let y = start - 593;
        let names = ["Boishakh", "Joishtho", "Asharh", "Srabon", "Bhadro", "Ashwin", "Kartik", "Agrahayan", "Poush", "Magh", "Falgun", "Chaitra"];
        let day = self.days() - Self::new(start, 4, 14).days();
        let (month, d) = if day < 186 {
            (day / 31, day % 31 + 1)
        } else if day < 306 {
            (6 + (day - 186) / 30, (day - 186) % 30 + 1)
        } else if (self.m, self.d) < (3, 15) {
            // Falgun begins on 14 February and includes 29 February in a leap year.
            (10, day - 306 + 1)
        } else {
            (11, self.days() - Self::new(self.y, 3, 15).days() + 1)
        };
        Some(format!("{d} {} {y}", names[month as usize]))
    }
    /// Search needs a complete YYYY-MM-DD; feeds also use parse on timestamps.
    pub(crate) fn exact(s: &str) -> Option<Self> {
        if s.len() != 10 || !s.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7) { b == b'-' } else { b.is_ascii_digit() }) {
            return None;
        }
        Self::parse(s)
    }
    pub fn parse(s: &str) -> Option<Self> {
        let mut p = s.splitn(3, '-');
        let d = Self { y: p.next()?.parse().ok()?, m: p.next()?.parse().ok()?, d: p.next()?.get(..2)?.parse().ok()? };
        (1..=12).contains(&d.m).then_some(d).filter(|d| d.d >= 1 && d.d <= d.month_len())
    }
}

/// Minutes after midnight.
pub fn minutes(secs: i64) -> i64 {
    secs.rem_euclid(DAY) / 60
}

/// Which part of a day something takes, with minutes after midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Whole,
    From(i64),
    /// It began on a day before.
    Until(i64),
}
/// `start` and `end` are local seconds of something that touches this day.
pub fn part(start: i64, end: i64, day: Date) -> Part {
    let (a, b) = (day.at(0), day.add(1).at(0));
    match (start <= a, end >= b) {
        (true, true) => Part::Whole,
        (true, false) if start < a => Part::Until(minutes(end)),
        _ => Part::From(minutes(start)),
    }
}

/// `2026-12-25 140322`, for the names of files.
pub fn stamp(secs: i64) -> String {
    let s = secs.rem_euclid(DAY);
    format!("{} {:02}{:02}{:02}", Date::of(secs).key(), s / 3600, s / 60 % 60, s % 60)
}

pub fn clock(minutes: i64, h24: bool) -> String {
    time(minutes, h24, String::new())
}
/// The same down to the second.
pub fn clock_seconds(secs: i64, h24: bool) -> String {
    time(minutes(secs), h24, format!(":{:02}", secs.rem_euclid(60)))
}
fn time(minutes: i64, h24: bool, seconds: String) -> String {
    let minutes = minutes.rem_euclid(DAY / 60);
    let (h, m) = (minutes / 60, minutes % 60);
    if h24 {
        format!("{h}:{m:02}{seconds}")
    } else {
        crate::i18n::half_day(h >= 12).replace("{}", &format!("{}:{m:02}{seconds}", if h % 12 == 0 { 12 } else { h % 12 }))
    }
}

/// `1:05`, `1:02:03`.
pub fn countdown(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Whether to tell now, so many seconds before, that something starts. `last`: when that was asked before. A computer that
/// slept through that moment is only told what has not begun, or just has.
pub fn soon(start: i64, before: i64, last: i64, now: i64) -> bool {
    start.saturating_sub(before) > last && reminder_window(start, before, now)
}

/// A late calendar sync can still bring news after the lead time has passed.
pub fn reminder_window(start: i64, before: i64, now: i64) -> bool {
    start.saturating_sub(before) <= now && start > now.saturating_sub(300)
}

/// `4h 13m`, `8m`, `20s`.
pub fn span(secs: i64) -> String {
    if (1..60).contains(&secs) {
        return format!("{secs}s");
    }
    let m = (secs.max(0) + 30) / 60;
    if m >= 1440 {
        format!("{}d {}h", m / 1440, m / 60 % 24)
    } else if m >= 60 {
        format!("{}h {}m", m / 60, m % 60)
    } else {
        format!("{m}m")
    }
}

/// The same without rounding, for what somebody has asked for: `1m 30s`.
pub fn exact(secs: i64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    match (h, m) {
        _ if secs <= 60 || s == 0 => span(secs),
        (0, _) => format!("{m}m {s}s"),
        (_, 0) => format!("{h}h {s}s"),
        _ => format!("{h}h {m}m {s}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lunar_years_roll_at_spring_festival_and_repeat_the_leap_month() {
        assert_eq!(Date::new(1901, 2, 18).lunar_parts(), None);
        assert_eq!(Date::new(1901, 2, 19).lunar_parts(), Some((1901, 1, false, 1)));
        assert_eq!(Date::new(2024, 2, 9).lunar_parts(), Some((2023, 12, false, 30)));
        assert_eq!(Date::new(2024, 2, 10).lunar(true).as_deref(), Some("甲辰年 正月初一"));
        assert_eq!(Date::new(2024, 9, 17).lunar(false).as_deref(), Some("八月十五"));
        assert_eq!(Date::new(2025, 7, 25).lunar_parts(), Some((2025, 6, true, 1)));
        assert_eq!(Date::new(2025, 8, 23).lunar_parts(), Some((2025, 7, false, 1)));
        assert_eq!(Date::new(2033, 12, 22).lunar_parts(), Some((2033, 11, true, 1)));
        assert_eq!(Date::new(2101, 1, 28).lunar_parts(), Some((2100, 12, false, 29)));
        assert_eq!(Date::new(2101, 1, 29).lunar_parts(), None);
    }
    #[test]
    fn lunar_months_span_the_supported_range_without_gaps() {
        let mut d = Date::new(1901, 2, 19);
        for year in 1901..=2100 {
            let mut month = 1;
            while let Some((y, m, leap, day)) = d.lunar_parts() {
                if y != year {
                    break;
                }
                assert_eq!((m, day), (month - usize::from(leap), 1));
                month += usize::from(!leap);
                d = d.add(29);
                if d.lunar_parts().is_some_and(|(_, _, _, day)| day == 30) {
                    d = d.add(1);
                }
            }
            assert_eq!(month, 13);
        }
        assert_eq!(d, Date::new(2101, 1, 29));
    }
    #[test]
    fn civil_hijri_includes_the_last_day_of_leap_years() {
        let epoch = Date::new(622, 7, 19);
        assert_eq!(epoch.add(-1).civil_hijri(), None);
        for (n, date) in [(0, "1 Muharram 1"), (353, "29 Dhu al-Hijjah 1"), (708, "30 Dhu al-Hijjah 2"), (709, "1 Muharram 3"), (10631, "1 Muharram 31")] {
            assert_eq!(epoch.add(n).civil_hijri().as_deref(), Some(date));
        }
        assert_eq!(Date::new(2024, 3, 11).civil_hijri().as_deref(), Some("1 Ramadan 1445"));
        assert_eq!(Date::new(2024, 4, 10).civil_hijri().as_deref(), Some("1 Shawwal 1445"));
    }
    #[test]
    fn bangla_2019_revision_keeps_the_spring_dates_aligned() {
        for (date, label) in [
            ((2019, 10, 16), "31 Ashwin 1426"),
            ((2019, 10, 17), "1 Kartik 1426"),
            ((2024, 2, 21), "8 Falgun 1430"),
            ((2024, 3, 14), "30 Falgun 1430"),
            ((2024, 3, 15), "1 Chaitra 1430"),
            ((2024, 4, 13), "30 Chaitra 1430"),
            ((2024, 4, 14), "1 Boishakh 1431"),
            ((2024, 12, 16), "1 Poush 1431"),
            ((2025, 3, 14), "29 Falgun 1431"),
            ((2025, 3, 15), "1 Chaitra 1431"),
        ] {
            assert_eq!(Date::new(date.0, date.1, date.2).bangla().as_deref(), Some(label));
        }
    }
    #[test]
    fn a_reminder_comes_once_and_not_too_late() {
        let (start, ten) = (36_000, 600);
        assert!(!soon(start, ten, 35_300, 35_360));
        assert!(soon(start, ten, 35_360, 35_420));
        assert!(!soon(start, ten, 35_420, 35_480), "once is enough");
        assert!(soon(start, ten, 30_000, 36_200), "asleep in between, but it has only just begun");
        assert!(!soon(start, ten, 30_000, 40_000));
    }
    #[test]
    fn round_trips_and_weekdays() {
        for z in -200_000..200_000 {
            assert_eq!(Date::from_days(z).days(), z);
        }
        assert_eq!(Date::new(2026, 12, 24).weekday(), 3); // Thursday
        assert_eq!(Date::new(2026, 12, 24).week_start(true), Date::new(2026, 12, 21));
        assert_eq!(Date::new(2026, 12, 24).week_start(false), Date::new(2026, 12, 20));
        assert_eq!(Date::new(2026, 1, 31).add_months(1), Date::new(2026, 2, 28));
        assert_eq!(Date::new(2026, 1, 15).add_months(-1), Date::new(2025, 12, 15));
    }
    #[test]
    fn a_night_shift_ends_the_next_day() {
        let d = Date::new(2026, 12, 24);
        let (ten, six) = (d.at(22 * 60), d.add(1).at(6 * 60));
        assert_eq!((part(ten, six, d), part(ten, six, d.add(1))), (Part::From(22 * 60), Part::Until(6 * 60)));
        // Over a weekend only the days between are taken as a whole.
        let end = d.add(2).at(12 * 60 + 30);
        assert_eq!([0, 1, 2].map(|i| part(ten, end, d.add(i))), [Part::From(22 * 60), Part::Whole, Part::Until(12 * 60 + 30)]);
        // From midnight to midnight is the whole day, and what ends there takes nothing of the next one.
        assert_eq!(part(d.at(0), d.add(1).at(0), d), Part::Whole);
        assert_eq!(part(ten, d.add(1).at(0), d), Part::From(22 * 60));
        // At midnight, for an hour or for no time at all.
        assert_eq!((part(d.at(0), d.at(60), d), part(d.at(0), d.at(0), d)), (Part::From(0), Part::From(0)));
        assert_eq!(part(d.at(15 * 60), d.at(15 * 60), d), Part::From(15 * 60));
    }
    #[test]
    fn formats() {
        let _language = crate::i18n::test_language();
        assert_eq!(stamp(Date::new(2026, 12, 25).at(14 * 60 + 3) + 7), "2026-12-25 140307");
        assert_eq!(clock(13 * 60 + 5, true), "13:05");
        assert_eq!(clock(-10, true), "23:50");
        assert_eq!(clock(-10, false), "11:50 PM");
        assert_eq!(clock(1445, false), "12:05 AM");
        assert_eq!(clock_seconds(-1, true), "23:59:59");
        assert_eq!((clock_seconds(5 * 60 + 7, false), clock_seconds(5 * 60 + 7, true)), ("12:05:07 AM".into(), "0:05:07".into()));
        assert_eq!(clock_seconds(Date::new(2026, 12, 25).at(12 * 60 + 32) + 5, false), "12:32:05 PM");
        assert_eq!(countdown(3723), "1:02:03");
        assert_eq!(span(4 * 3600 + 13 * 60), "4h 13m");
        assert_eq!((span(0), span(4), span(59), span(61), exact(90)), ("0m".into(), "4s".into(), "59s".into(), "1m".into(), "1m 30s".into()));
        assert_eq!([45, 3600, 3630, 5400, 5445].map(exact), ["45s", "1h 0m", "1h 30s", "1h 30m", "1h 30m 45s"]);
        assert!(Date::parse("2026-02-30").is_none());
    }
}
