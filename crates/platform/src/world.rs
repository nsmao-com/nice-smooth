//! Offline world clocks for Start and the taskbar. Cities use the Windows rules in effect on the requested day.
use smooth_core::date::{minutes, Date, DAY};
use std::collections::HashMap;
use std::sync::OnceLock;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION};

type Rules = DYNAMIC_TIME_ZONE_INFORMATION;

fn rules() -> &'static HashMap<String, Rules> {
    static ZONES: OnceLock<HashMap<String, Rules>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let mut zones = HashMap::new();
        let mut z = Rules::default();
        for i in 0.. {
            if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 {
                break;
            }
            zones.insert(crate::util::text(&z.TimeZoneKeyName), z);
        }
        zones
    })
}

/// Load alongside Windows search settings, off the input thread.
pub fn prepare() {
    rules();
}

/// Persist Windows keys, not offsets or translated names. Rules change with the date.
pub fn zones() -> Vec<&'static str> {
    let mut keys: Vec<_> = rules().keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

pub fn clock(key: &str, utc: i64) -> Option<i64> {
    Zone::City(rules().get(key)?).wall(utc)
}

pub fn label(key: &str) -> String {
    let name = rules().get(key).map(|z| crate::util::text(&z.StandardName)).unwrap_or_default();
    if name.is_empty() {
        key.to_string()
    } else {
        name
    }
}

#[derive(Clone, Copy)]
enum Zone {
    Fixed(i64),
    Local,
    City(&'static Rules),
}

fn digits(s: &str) -> Option<i64> {
    if s.len() > 2 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn offset(s: &str) -> Option<i64> {
    let s = s.strip_prefix("utc").or_else(|| s.strip_prefix("gmt"))?;
    if s.is_empty() {
        return Some(0);
    }
    let sign = match s.as_bytes()[0] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let value = &s[1..];
    let (h, m) = match value.split_once(':') {
        Some((h, m)) if m.len() == 2 => (digits(h)?, digits(m)?),
        None if value.len() == 4 => (digits(value.get(..2)?)?, digits(value.get(2..)?)?),
        None => (digits(value)?, 0),
        _ => return None,
    };
    let n = sign * (h * 60 + m);
    (m < 60 && (-720..=840).contains(&n)).then_some(n)
}

fn zone(s: &str) -> Option<Zone> {
    use Zone::*;
    // Accept common calendar TZIDs without guessing the city from an arbitrary path.
    let name = match s.trim() {
        "asia/shanghai" => "shanghai",
        "asia/hong_kong" => "hong kong",
        "asia/taipei" => "taipei",
        "asia/tokyo" => "tokyo",
        "asia/seoul" => "seoul",
        "asia/singapore" => "singapore",
        "asia/bangkok" => "bangkok",
        "asia/kolkata" => "kolkata",
        "asia/dubai" => "dubai",
        "australia/sydney" => "sydney",
        "pacific/auckland" => "auckland",
        "europe/moscow" => "moscow",
        "europe/london" => "london",
        "europe/paris" => "paris",
        "europe/berlin" => "berlin",
        "america/new_york" => "new york",
        "america/chicago" => "chicago",
        "america/denver" => "denver",
        "america/los_angeles" => "los angeles",
        "america/sao_paulo" => "sao paulo",
        "africa/johannesburg" => "johannesburg",
        "etc/utc" => "utc",
        name => name,
    };
    let key = match name {
        "local" | "本地" | "当地" | "當地" | "местное" => return Some(Local),
        "jst" | "kst" => return Some(Fixed(540)),
        "ist" => return Some(Fixed(330)),
        "est" => return Some(Fixed(-300)),
        "edt" => return Some(Fixed(-240)),
        "mdt" => return Some(Fixed(-360)),
        "mst" | "pdt" => return Some(Fixed(-420)),
        "pst" => return Some(Fixed(-480)),
        "cet" => return Some(Fixed(60)),
        "cest" => return Some(Fixed(120)),
        "beijing" | "shanghai" | "shenzhen" | "hong kong" | "北京" | "上海" | "深圳" | "香港" | "中国" | "中國" => "China",
        "taipei" | "台北" | "臺北" => "Taipei",
        "tokyo" | "东京" | "東京" | "токио" => "Tokyo",
        "seoul" | "首尔" | "首爾" | "서울" => "Korea",
        "singapore" | "新加坡" | "kuala lumpur" | "吉隆坡" => "Singapore",
        "bangkok" | "曼谷" | "hanoi" | "河内" | "河內" => "SE Asia",
        "delhi" | "new delhi" | "mumbai" | "kolkata" | "新德里" | "孟买" | "孟買" => "India",
        "dubai" | "迪拜" | "杜拜" => "Arabian",
        "sydney" | "melbourne" | "悉尼" | "雪梨" | "墨尔本" | "墨爾本" => "AUS Eastern",
        "auckland" | "奥克兰" | "奧克蘭" => "New Zealand",
        "moscow" | "мск" | "москва" | "москве" | "莫斯科" => "Russian",
        "london" | "伦敦" | "倫敦" | "лондон" | "лондоне" => "GMT",
        "paris" | "madrid" | "巴黎" | "马德里" | "馬德里" => "Romance",
        "berlin" | "rome" | "amsterdam" | "柏林" | "罗马" | "羅馬" => "W. Europe",
        "new york" | "nyc" | "toronto" | "boston" | "washington" | "纽约" | "紐約" | "多伦多" | "多倫多" | "нью-йорк" | "нью-йорке" => "Eastern",
        "chicago" | "dallas" | "芝加哥" => "Central",
        "denver" | "丹佛" => "Mountain",
        "los angeles" | "san francisco" | "seattle" | "vancouver" | "la" | "洛杉矶" | "洛杉磯" | "旧金山" | "舊金山" | "西雅图" | "西雅圖" | "温哥华" | "溫哥華" => "Pacific",
        "sao paulo" | "são paulo" | "圣保罗" | "聖保羅" => "E. South America",
        "johannesburg" | "cape town" | "开普敦" | "開普敦" => "South Africa",
        // Honour explicit UTC offsets before Windows keys like UTC-02.
        s => return offset(s).map(Fixed).or_else(|| rules().iter().find(|(key, _)| key.eq_ignore_ascii_case(s)).map(|(_, z)| City(z))),
    };
    rules().get(&format!("{key} Standard Time")).map(City)
}

impl Zone {
    fn wall(self, utc: i64) -> Option<i64> {
        let info = match self {
            Self::Fixed(m) => return Some(utc + m * 60),
            Self::Local => None,
            Self::City(z) => Some(std::ptr::from_ref(z)),
        };
        let d = Date::of(utc);
        let m = minutes(utc);
        let input = SYSTEMTIME { wYear: d.y as u16, wMonth: d.m.into(), wDay: d.d.into(), wHour: (m / 60) as u16, wMinute: (m % 60) as u16, ..Default::default() };
        let mut out = SYSTEMTIME::default();
        unsafe { SystemTimeToTzSpecificLocalTimeEx(info, &input, &mut out) }.ok()?;
        Some(Date::new(out.wYear.into(), out.wMonth as u8, out.wDay as u8).at(i64::from(out.wHour) * 60 + i64::from(out.wMinute)))
    }
    // Try the offsets on either side of the date. Never silently choose a nonexistent
    // spring hour or one of two possible instants during the autumn repeat.
    fn instant(self, wall: i64) -> Option<i64> {
        let candidate = |t| Some(wall - (self.wall(t)? - t));
        let a = candidate(wall - DAY)?;
        let b = candidate(wall + DAY)?;
        match (self.wall(a)? == wall, a != b && self.wall(b)? == wall) {
            (true, false) => Some(a),
            (false, true) => Some(b),
            _ => None,
        }
    }
}

fn time(s: &str) -> Option<(i64, &str)> {
    let end = s.find(|c: char| !c.is_ascii_digit() && c != ':')?;
    let (clock, rest) = s.split_at(end);
    let (h, m) = match clock.split_once(':') {
        Some((h, m)) if m.len() == 2 => (digits(h)?, digits(m)?),
        None => (digits(clock)?, 0),
        _ => return None,
    };
    let rest = rest.trim_start();
    let (h, rest) = match (rest.get(..2), rest.get(2..)) {
        // "America/New_York" is a zone, not the AM suffix.
        (Some(am @ ("am" | "pm")), Some(tail)) if (1..=12).contains(&h) && !rest.starts_with("america/") => (h % 12 + if am == "pm" { 12 } else { 0 }, tail),
        _ if h < 24 && clock.contains(':') => (h, rest),
        _ => return None,
    };
    (m < 60).then_some((h * 60 + m, rest.trim()))
}

/// Returns the destination clock and UTC offset, both for the same instant.
pub fn lookup(query: &str, utc: i64) -> Option<(i64, i64)> {
    if query.len() > 120 {
        return None;
    }
    let q = query.to_lowercase();
    let now = utc.div_euclid(60) * 60;
    let current = ["time in ", "time ", "время в ", "время ", "时间 ", "時間 "].iter().find_map(|p| q.strip_prefix(p)).or_else(|| q.strip_suffix("时间")).or_else(|| q.strip_suffix("時間"));
    let (instant, destination) = if let Some(name) = current {
        (now, zone(name)?)
    } else {
        let (m, places) = time(&q)?;
        let (from, to) = [" to ", " в ", "->", "→", "转", "轉", "到"].iter().find_map(|sep| places.split_once(sep)).unwrap_or((places, "local"));
        let source = zone(from)?;
        let date = Date::of(source.wall(now)?);
        (source.instant(date.at(m))?, zone(to)?)
    };
    let result = destination.wall(instant)?;
    Some((result, (result - instant) / 60))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_zone_keys_track_summer_time_and_cross_midnight() {
        let keys = zones();
        let ny = "Eastern Standard Time";
        assert!(keys.contains(&ny) && !label(ny).is_empty());
        let jan = Date::new(2026, 1, 1);
        let jul = Date::new(2026, 7, 1);
        assert_eq!(clock(ny, jan.at(0)), Some(jan.add(-1).at(19 * 60)));
        assert_eq!(clock(ny, jul.at(0)), Some(jul.add(-1).at(20 * 60)));
        assert_eq!(clock("India Standard Time", jul.at(0)), Some(jul.at(330)));
        assert_eq!(clock("Unknown time zone", jul.at(0)), None);
    }
    #[test]
    fn clocks_use_the_day_in_the_source_city_and_real_summer_rules() {
        let jan = Date::new(2026, 1, 1);
        let jul = Date::new(2026, 7, 1);
        assert_eq!(lookup("北京时间", jan.at(0)), Some((jan.at(480), 480)));
        assert_eq!(lookup("time in new york", jul.at(720)), Some((jul.at(480), -240)));
        assert_eq!(lookup("time Sydney", jan.at(0)), Some((jan.at(660), 660)));
        assert_eq!(lookup("время токио", jan.at(0)), Some((jan.at(540), 540)));
        assert_eq!(lookup("time UTC+5:30", jan.at(0)), Some((jan.at(330), 330)));
        assert_eq!(lookup("18:00 utc to tokyo", jan.at(0)), Some((jan.add(1).at(180), 540)));
        assert_eq!(lookup("10:30 pm pst в мск", jan.at(720)), Some((jan.add(1).at(570), 180)));
        assert_eq!(lookup("09:00纽约转北京", jan.at(0)), Some((jan.add(-1).at(1320), 480)));
        assert_eq!(lookup("09:00纽约转北京", jul.at(720)), Some((jul.at(1260), 480)));
        assert_eq!(lookup("12am JST -> GMT", jan.at(0)), Some((jan.add(-1).at(900), 0)));
    }
    #[test]
    fn calendar_ids_and_windows_zone_keys_work_on_both_sides_of_a_conversion() {
        let jul = Date::new(2026, 7, 1);
        let jan = Date::new(2026, 1, 1);
        assert_eq!(lookup("time in Asia/Tokyo", jul.at(0)), Some((jul.at(540), 540)));
        assert_eq!(lookup("09:00 America/New_York 转 China Standard Time", jul.at(720)), Some((jul.at(1260), 480)));
        assert_eq!(lookup("12:00 America/New_York to UTC", jul.at(720)), Some((jul.at(960), 0)));
        assert_eq!(lookup("09:00 Eastern Standard Time -> Asia/Shanghai", jan.at(720)), Some((jan.at(1320), 480)));
        assert_eq!(lookup("23:30 UTC to Nepal Standard Time", jan.at(0)), Some((jan.add(1).at(315), 345)));
        assert_eq!(lookup("time in Europe/Tokyo", jul.at(0)), None);
        assert_eq!(lookup("02:30 America/New_York to Etc/UTC", Date::new(2026, 3, 8).at(720)), None);
    }
    #[test]
    fn no_guess_for_invalid_queries_or_clocks_in_a_dst_gap_or_fold() {
        let march = Date::new(2026, 3, 8).at(720);
        assert_eq!(lookup("02:30 new york to utc", march), None);
        assert_eq!(lookup("01:30 new york to utc", Date::new(2026, 11, 1).at(720)), None);
        for query in ["time", "time tracking", "time UTC+14:30", "time gmt-12:01", "time utc+你好", "23:60 UTC", "24:00 GMT", "time xyz", "14:00", "12:30 pm", "9am foo", "10 + 2"] {
            assert_eq!(lookup(query, march), None, "{query}");
        }
    }
}
