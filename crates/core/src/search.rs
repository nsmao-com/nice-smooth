//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.

pub fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' | 'ả' | 'ạ' => 'a',
        'ằ' | 'ẳ' | 'ẵ' | 'ắ' | 'ặ' | 'ầ' | 'ẩ' | 'ẫ' | 'ấ' | 'ậ' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ẻ' | 'ẽ' | 'ẹ' | 'ề' | 'ể' | 'ễ' | 'ế' | 'ệ' => 'e',
        'ğ' => 'g',
        'í' | 'ì' | 'î' | 'ï' | 'ı' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'ł' | 'ľ' | 'ĺ' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ő' | 'ỏ' | 'ọ' => 'o',
        'ồ' | 'ổ' | 'ỗ' | 'ố' | 'ộ' | 'ơ' | 'ờ' | 'ở' | 'ỡ' | 'ớ' | 'ợ' => 'o',
        'ř' | 'ŕ' => 'r',
        'ś' | 'š' | 'ß' | 'ș' | 'ş' => 's',
        'ť' | 'ț' | 'ţ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' | 'ủ' | 'ũ' | 'ụ' => 'u',
        'ư' | 'ừ' | 'ử' | 'ữ' | 'ứ' | 'ự' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'ё' => 'е',
        c => c,
    }
}

/// Letters that stand for two are written out: `Straße` has the ones of `Strasse`.
fn both(c: char) -> Option<[char; 2]> {
    Some(match c {
        'ß' | 'ẞ' => ['s', 's'],
        'æ' => ['a', 'e'],
        'Æ' => ['A', 'e'],
        'œ' => ['o', 'e'],
        'Œ' => ['O', 'e'],
        _ => return None,
    })
}
/// Some keyboards write an accent behind its letter, as a character of its own.
fn accent(c: &char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}')
}
fn letters(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars().filter(|c| !accent(c)) {
        match both(c) {
            Some(two) => out.extend(two),
            None => out.push(c),
        }
    }
    out
}
/// A text the way it is compared: small letters without accents.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| !accent(c)) {
        match both(c) {
            _ if c.is_ascii() => out.push(c.to_ascii_lowercase()),
            Some(two) => out.extend(two.map(fold)),
            None => out.push(fold(c)),
        }
    }
    out
}

/// The same keys on the other layout, English for Russian and Russian for English: `вшысщкв` is `discord`.
pub fn other_layout(query: &str) -> Option<String> {
    const EN: &str = "`qwertyuiop[]asdfghjkl;',.zxcvbnm~QWERTYUIOP{}ASDFGHJKL:\"<>ZXCVBNM";
    const RU: &str = "ёйцукенгшщзхъфывапролджэбюячсмитьЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭБЮЯЧСМИТЬ";
    let mut typed = query.chars().filter(|c| c.is_alphabetic());
    let latin = typed.next()?.is_ascii();
    if typed.next().is_none() || query.contains(['/', '\\', '@']) || as_url(query).is_some() {
        return None;
    }
    let (from, to) = if latin { (EN, RU) } else { (RU, EN) };
    let same = |c: char| c.is_whitespace() || c.is_ascii_digit() || "-_!%*()=+".contains(c);
    query.chars().map(|c| if same(c) { Some(c) } else { from.chars().zip(to.chars()).find(|x| x.0 == c).map(|x| x.1) }).collect()
}

/// A single pronunciation per character keeps work linear. Resolve common
/// compounds where the default reading would misfile an app.
pub(crate) fn syllable(prev: Option<char>, c: char, next: Option<char>) -> Option<&'static str> {
    use pinyin::ToPinyin;
    match (prev, c, next) {
        (Some('音'), '乐' | '樂', _) => Some("yue"),
        (Some('新' | '辨' | '頻' | '频' | '速' | '用' | '效'), '率', _) => Some("lv"),
        (Some('银' | '銀'), '行', _) => Some("hang"),
        (_, '重', Some('庆' | '慶')) => Some("chong"),
        (_, '长' | '長', Some('安' | '沙' | '城' | '江')) => Some("chang"),
        _ => Some(c.to_pinyin()?.plain()),
    }
}

pub(crate) fn romanized(name: &str, initials: bool) -> Option<String> {
    if name.is_ascii() {
        return None;
    }
    let mut chars = name.char_indices().peekable();
    let mut out = None;
    let mut prev = None;
    while let Some((i, c)) = chars.next() {
        if let Some(p) = syllable(prev, c, chars.peek().map(|x| x.1)) {
            let text = out.get_or_insert_with(|| name[..i].to_owned());
            if initials {
                text.push(p.chars().next()?);
            } else {
                text.push_str(p);
            }
        } else if let Some(text) = &mut out {
            text.push(c);
        }
        prev = Some(c);
    }
    out
}

/// A fallback for display names, never for commands or paths.
pub enum Reading {
    Latin { forms: Vec<String>, russian: bool },
    Kana(String),
    Initials(String),
}

pub(crate) fn initial(c: char) -> char {
    match c {
        '가'..='힣' => "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ".chars().nth((c as usize - '가' as usize) / (21 * 28)).unwrap_or(c),
        _ => c,
    }
}

fn kana(c: char) -> char {
    match c {
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

fn russian(c: char) -> bool {
    matches!(c, 'А'..='я' | 'ё' | 'Ё')
}

/// A bounded set of common spellings, rather than branching at every letter.
fn spellings(text: &str) -> Vec<String> {
    const LETTERS: [&str; 32] =
        ["a", "b", "v", "g", "d", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s", "t", "u", "f", "kh", "ts", "ch", "sh", "shch", "", "y", "", "e", "yu", "ya"];
    let mut forms = vec![String::with_capacity(text.len())];
    for c in text.chars() {
        if !russian(c) {
            for s in &mut forms {
                s.push(c);
            }
            continue;
        }
        let first = c.to_lowercase().next().unwrap_or(c);
        let normal = if first == 'ё' { "yo" } else { LETTERS[first as usize - 'а' as usize] };
        let short = match first {
            'х' => "h",
            'щ' => "sch",
            'ё' => "e",
            _ => normal,
        };
        if normal != short && forms.len() == 1 {
            forms.push(forms[0].clone());
        }
        forms[0].push_str(normal);
        if let Some(second) = forms.get_mut(1) {
            second.push_str(short);
        }
    }
    forms
}

impl Reading {
    pub fn new(q: &str) -> Option<Self> {
        if q.chars().filter(|c| c.is_alphabetic()).take(2).count() < 2 || q.contains(['/', '\\', '@']) || as_url(q).is_some() {
            return None;
        }
        if q.contains(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヶ')) {
            return Some(Self::Kana(q.chars().map(kana).collect()));
        }
        if q.chars().filter(|c| matches!(c, 'ㄱ'..='ㅎ')).take(2).count() == 2 {
            return Some(Self::Initials(q.to_owned()));
        }
        if q.chars().any(|c| c.is_alphabetic() && !c.is_ascii() && !russian(c)) {
            return None;
        }
        let latin = spellings(q);
        (latin[0].chars().filter(char::is_ascii_alphabetic).take(2).count() == 2).then(|| Self::Latin { forms: latin, russian: q.contains(russian) })
    }

    pub fn score(&self, name: &str) -> Option<i32> {
        let (forms, from_russian) = match self {
            Self::Kana(q) => {
                if !name.contains(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヶ')) {
                    return None;
                }
                return score_exact(q, &name.chars().map(kana).collect::<String>());
            }
            Self::Initials(q) => {
                if !name.contains(|c| matches!(c, '가'..='힣')) {
                    return None;
                }
                return score_exact(q, &name.chars().map(initial).collect::<String>());
            }
            Self::Latin { forms, russian } => (forms, *russian),
        };
        let score = |n: &str| forms.iter().filter_map(|q| score_exact(q, n)).max();
        if name.contains(russian) {
            if name.chars().any(|c| ('\u{0400}'..='\u{052f}').contains(&c) && !russian(c)) {
                return None;
            }
            spellings(name).iter().filter_map(|n| score(n)).max()
        } else if from_russian {
            score(name)
        } else {
            score(&romanized(name, false)?).max(score(&romanized(name, true)?))
        }
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere, each may have one slip.
pub fn score(query: &str, name: &str) -> Option<i32> {
    rank(query, name, true)
}
/// The same without slips: for what must not happen by mistake, and for long texts, where something always looks alike.
pub fn score_exact(query: &str, name: &str) -> Option<i32> {
    rank(query, name, false)
}
fn rank(query: &str, name: &str, slips: bool) -> Option<i32> {
    let name = letters(name);
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        let q: Vec<char> = plain(word).chars().collect();
        if q.is_empty() {
            continue;
        }
        any = true;
        total += word_score(&q, &low, &start).or_else(|| (slips && slipped(&q, &low, &start)).then_some(80))?;
    }
    any.then_some(total - (low.len() as i32) / 4)
}

/// Whether each word of `query` is somewhere in one of the texts.
pub fn mentions(query: &str, texts: &[&str]) -> bool {
    let texts: Vec<String> = texts.iter().map(|t| plain(t)).collect();
    // Only compute readings for a word that wasn't in any of the labels.
    // A single initial would match nearly every settings group.
    let mut readings = None;
    query.split_whitespace().map(plain).all(|w| {
        texts.iter().any(|t| t.contains(&w))
            || w.len() >= 2
                && w.bytes().all(|b| b.is_ascii_alphabetic())
                && readings.get_or_insert_with(|| texts.iter().flat_map(|t| [false, true].into_iter().filter_map(move |short| romanized(t, short))).collect::<Vec<_>>()).iter().any(|t| t.contains(&w))
    })
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            // Later matches can improve a substring, but never a word boundary.
            let bonus = n as i32 * 4;
            if i == 0 {
                return Some(if n == low.len() { 1000 } else { 800 } + bonus);
            }
            if start(i) {
                return Some(600 + bonus);
            }
            best.get_or_insert(300 - i.min(40) as i32 + bonus);
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]);
    if n >= 2 && initials.take(n).eq(q.iter().copied()) {
        return Some(500 + n as i32 * 4);
    }
    // Letters in order, starting at a word, without big holes.
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(200 - gaps * 15)
        })
        .max()
}

/// The first letter has to be right, and short words are taken at their word: that keeps the noise out. What is found
/// like this comes after everything that was typed right.
fn slipped(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> bool {
    q.len() >= 4 && (0..low.len()).any(|i| low[i] == q[0] && start(i) && slip(&q[1..], &low[i + 1..], true))
}
/// Whether `q` begins `name` but for one slip, if there is one to `spare`: a wrong letter, one too many,
/// one left out, or two the wrong way round.
fn slip(q: &[char], name: &[char], spare: bool) -> bool {
    match (q, name) {
        ([], _) => true,
        ([_], []) => spare,
        (_, []) => false,
        ([a, q @ ..], [b, name @ ..]) if a == b => slip(q, name, spare),
        _ if !spare => false,
        _ => {
            slip(&q[1..], &name[1..], false)
                || slip(&q[1..], name, false)
                || slip(q, &name[1..], false)
                || (q.len() > 1 && name.len() > 1 && q[0] == name[1] && q[1] == name[0] && slip(&q[2..], &name[2..], false))
        }
    }
}

/// An app by the file of its program, as people know it from elsewhere: `cmd`, `regedit`, `services.msc`. What only starts
/// other programs says nothing about the app.
pub fn program_score(query: &str, target: &str) -> Option<i32> {
    learned_program_score(query, target, false)
}

/// Let a learned executable prefix work before the localized display name
/// matches. Never use a generic launcher as an application's name.
pub fn learned_program_score(query: &str, target: &str, learned: bool) -> Option<i32> {
    const STARTERS: [&str; 11] = ["update", "launcher", "rundll32", "msiexec", "java", "javaw", "wscript", "cscript", "conhost", "chrome_proxy", "msedge_proxy"];
    let file = target.rsplit(['\\', '/']).next()?;
    let (name, end) = file.rsplit_once('.')?;
    let one_of = |all: &[&str], s: &str| all.iter().any(|a| s.eq_ignore_ascii_case(a));
    if !one_of(&["exe", "msc", "cpl"], end) || one_of(&STARTERS, name) {
        return None;
    }
    if one_of(&[name, file], query) {
        return Some(1000);
    }
    let prefix = file.get(..query.len()).is_some_and(|f| f.eq_ignore_ascii_case(query));
    if learned && prefix && !query.is_empty() {
        Some(780)
    } else {
        (query.len() > 1 && prefix).then_some(290)
    }
}

/// What comes with Windows and does not tell its English name where Windows speaks another language: packages, one of the apps
/// in a package, and shortcuts that are called something else on the disk.
const ENGLISH: [(&str, &str); 43] = [
    ("Administrative Tools", "Windows Tools"),
    ("dfrgui", "Defragment and Optimize Drives"),
    ("LiveCaptions", "Live captions"),
    ("Magnify", "Magnifier"),
    ("Memory Diagnostics Tool", "Windows Memory Diagnostic"),
    ("Microsoft.BingNews", "News"),
    ("Microsoft.BingWeather", "Weather"),
    ("Microsoft.CompanyPortal", "Company Portal"),
    ("Microsoft.GetHelp", "Get Help"),
    ("Microsoft.Getstarted", "Tips"),
    ("Microsoft.Microsoft3DViewer", "3D Viewer"),
    ("Microsoft.MicrosoftSolitaireCollection", "Solitaire Collection"),
    ("Microsoft.MicrosoftStickyNotes", "Sticky Notes"),
    ("Microsoft.MixedReality.Portal", "Mixed Reality Portal"),
    ("Microsoft.OneDrive.Photos", "Photos"),
    ("Microsoft.Paint", "Paint"),
    ("Microsoft.People", "People"),
    ("Microsoft.RemoteDesktop", "Remote Desktop"),
    ("Microsoft.ScreenSketch", "Snipping Tool"),
    ("Microsoft.Windows.Explorer", "File Explorer"),
    ("Microsoft.Windows.Photos", "Photos"),
    ("Microsoft.WindowsAlarms", "Clock"),
    ("Microsoft.WindowsCalculator", "Calculator"),
    ("Microsoft.WindowsCamera", "Camera"),
    ("microsoft.windowscommunicationsapps!microsoft.windowslive.calendar", "Calendar"),
    ("microsoft.windowscommunicationsapps!microsoft.windowslive.mail", "Mail"),
    ("Microsoft.WindowsFeedbackHub", "Feedback Hub"),
    ("Microsoft.WindowsMaps", "Maps"),
    ("Microsoft.WindowsNotepad", "Notepad"),
    ("Microsoft.WindowsSoundRecorder", "Sound Recorder"),
    ("Microsoft.WindowsTerminal", "Terminal"),
    ("Microsoft.YourPhone", "Phone Link"),
    ("Microsoft.ZuneMusic", "Media Player"),
    ("Microsoft.ZuneVideo", "Movies & TV"),
    ("MicrosoftCorporationII.MicrosoftFamily", "Family"),
    ("MicrosoftCorporationII.QuickAssist", "Quick Assist"),
    ("MicrosoftWindows.Client.CBS!WebExperienceHost", "Get Started"),
    ("MicrosoftWindows.Client.CBS!WindowsBackup", "Windows Backup"),
    ("MicrosoftWindows.Client.CoreAI!ClickToDoApp", "Click to Do"),
    ("RecoveryDrive", "Recovery Drive"),
    ("services", "Services"),
    ("VoiceAccess", "Voice access"),
    ("windows.immersivecontrolpanel", "Settings"),
];
/// The English name of an app by its id, or of a shortcut by its file, if it is one of those.
pub fn english(id: &str) -> Option<&'static str> {
    let (family, app) = id.split_once('!').unwrap_or((id, ""));
    // Behind the name of a package is who made it.
    let package = if app.is_empty() { family } else { family.split('_').next().unwrap_or(family) };
    ENGLISH
        .iter()
        .find(|(name, _)| match name.split_once('!') {
            Some((p, a)) => p.eq_ignore_ascii_case(package) && a.eq_ignore_ascii_case(app),
            None => name.eq_ignore_ascii_case(package),
        })
        .map(|e| e.1)
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(char::is_whitespace)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => return Some(("Wikipedia", wikipedia(crate::i18n::language_code(), rest))),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

/// The one in the language on the screen. Both kinds of Chinese share one.
fn wikipedia(code: &str, what: &str) -> String {
    let language = code.split('-').next().unwrap_or(code);
    format!("https://{language}.wikipedia.org/w/index.php?search={}", encode(what))
}

pub fn encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
    out
}

/// `example.com/x`, `localhost:3000` or `192.168.1.1` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    for scheme in ["https://", "http://"] {
        if q.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme)) {
            // A local host can be just one letter. A path or query alone is not a host.
            let authority = q[scheme.len()..].split(['/', '?', '#']).next()?;
            let host = authority.rsplit('@').next()?;
            return (!host.is_empty() && !host.starts_with(':')).then(|| q.to_string());
        }
    }
    let host = q.split(['/', '?', '#']).next()?;
    if let Some(address) = host.strip_prefix('[') {
        // A colon only introduces a port outside the brackets.
        let (literal, suffix) = address.split_once(']')?;
        let ip = literal.parse::<std::net::Ipv6Addr>().ok()?;
        if !suffix.is_empty() {
            let port = suffix.strip_prefix(':')?;
            if !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            port.parse::<u16>().ok()?;
        }
        let near = ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local();
        return Some(format!("{}://{q}", if near { "http" } else { "https" }));
    }
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    port.parse::<u16>().ok()?;
    // Things on this PC or in the house seldom have a certificate.
    if host.eq_ignore_ascii_case("localhost") {
        return Some(format!("http://{q}"));
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        let near = ip.is_loopback() || ip.is_private() || ip.is_link_local();
        return Some(format!("{}://{q}", if near { "http" } else { "https" }));
    }
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    // These common build inputs share their extension with India's country code.
    if host.contains('\\') || host.eq_ignore_ascii_case("configure.in") || host.eq_ignore_ascii_case("Makefile.in") {
        return None;
    }
    // Besides these the countries that speak a language of the interface, but not `py` and `do`: those are files.
    let known = [
        "com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs", "ar", "at", "bo", "br", "by", "ch", "cl", "cn", "cr", "cu", "cz",
        "ec", "es", "fr", "gt", "hk", "hn", "hu", "it", "jp", "kr", "kz", "mx", "ni", "pa", "pe", "pt", "ru", "sv", "tr", "tw", "uy", "ve", "vn", "au", "bd", "be", "bg", "ca", "dk", "ee", "fi", "gh",
        "gr", "hr", "id", "ie", "in", "ke", "lt", "lu", "lv", "ng", "nl", "no", "nz", "ro", "se", "si", "sk", "th", "ua", "us", "za",
    ];
    (host.contains('.') && !host.starts_with('.') && !host.contains('@') && known.contains(&tld.as_str())).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn settings_are_found_by_any_of_their_texts() {
        let row = ["Automatyczne ukrywanie", "Hide by itself", "Dotknij krawędzi"];
        assert!(["ukryw", "HIDE", "krawedzi hide", " "].iter().all(|q| mentions(q, &row)));
        assert!(!mentions("hide clock", &row));
        let bar = ["任务栏", "阴影", "Shadow"];
        for q in ["rwl 阴影", "renwulan YINYING", "rwl shadow", "任务栏 yy"] {
            assert!(mentions(q, &bar), "{q}");
        }
        assert!(!mentions("r", &bar));
        assert!(!mentions("rwl ziti", &bar));
        for (typed, text) in [("grösse", "Größe"), ("grosse", "Größe"), ("schliessen", "Fenster schließen"), ("größe", "Groesse, Grösse"), ("kich thuoc", "Ki\u{301}ch thu\u{31b}o\u{301}c")] {
            assert!(mentions(typed, &[text]), "{typed}");
        }
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn initial_search_stops_at_the_query_but_keeps_ranking_word_boundaries() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let name: Vec<_> = "v s c extra words".chars().collect();
        let start = |i| {
            calls.set(calls.get() + 1);
            i == 0 || name[i - 1] == ' '
        };
        assert_eq!(word_score(&['v', 's'], &name, &start), Some(508));
        assert_eq!(calls.replace(0), 2);
        assert_eq!(word_score(&['z', 's'], &name, &start), None);
        assert_eq!(calls.replace(0), 1);
        assert_eq!(word_score(&['z'], &name, &start), None);
        assert_eq!(calls.get(), 0);
        assert_eq!(score_exact("go", "Logo Go"), Some(607));
        assert_eq!(score_exact("go", "Go"), Some(1008));
        assert_eq!(score_exact("go", "Go Go"), Some(807));
        assert_eq!(score_exact("po2", "PowerOffice 2026"), Some(508));
    }
    #[test]
    fn accents_need_not_be_typed() {
        for (typed, name) in
            [("priklad", "Příklad"), ("tazky", "Ťažký"), ("dabel", "Ďábel"), ("lubica", "Ľubica"), ("erzsebet furdo", "Erzsébet Fürdő"), ("stiri tari", "Știri Țări"), ("dorde", "Đorđe")]
        {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
    }
    #[test]
    fn letters_that_stand_for_two() {
        for (query, name) in [("strasse", "Hauptstraße"), ("straße", "Strasse"), ("aeroskobing", "Ærøskøbing"), ("coeur", "Cœur"), ("STRASSE", "STRAẞE")] {
            assert!(score(query, name).is_some_and(|s| s >= 260), "{query}");
        }
    }
    #[test]
    fn every_language_can_be_typed_plainly() {
        // Turkish, Vietnamese and Russian.
        for (typed, name) in [
            ("dogrulama", "Doğrulama"),
            ("isik", "Işık"),
            ("duvar kagidi", "Duvar kâğıdı"),
            ("istanbul", "İstanbul"),
            ("cai dat", "Cài đặt"),
            ("trinh duyet", "Trình duyệt"),
            ("dieu khien", "Điều khiển"),
            ("елка", "Ёлка"),
        ] {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
        // All the vowels of Vietnamese, with every tone.
        for (plain, marked) in [('a', "àảãáạăằẳẵắặâầẩẫấậ"), ('e', "èẻẽéẹêềểễếệ"), ('i', "ìỉĩíị"), ('o', "òỏõóọôồổỗốộơờởỡớợ"), ('u', "ùủũúụưừửữứự"), ('y', "ỳỷỹýỵ")]
        {
            for c in marked.chars().chain(marked.to_uppercase().chars()) {
                assert_eq!(fold(c), plain, "{c}");
            }
        }
    }
    #[test]
    fn an_accent_can_be_a_character_of_its_own() {
        assert_eq!(score("Ca\u{300}i \u{111}a\u{323}\u{306}t", "Cài đặt"), score("Cài đặt", "Cài đặt"));
        assert_eq!(score("cafe", "Cafe\u{301}"), score("cafe", "Café"));
        assert_eq!(score("\u{300}", "Cài đặt"), None, "nothing but an accent");
    }
    #[test]
    fn a_slip_of_the_fingers_still_finds_it() {
        let apps = ["Google Chrome", "Discord", "Spotify", "Notepad", "Visual Studio Code"];
        // Two the wrong way round, a wrong one, one too many, one left out.
        for typed in ["chorme", "chrime", "chroome", "chome"] {
            assert_eq!(best(typed, &apps), Some("Google Chrome"), "{typed}");
        }
        assert_eq!(best("sptify", &apps), Some("Spotify"));
        assert_eq!(best("studoi", &apps), Some("Visual Studio Code"));
        // Typed right always wins, two slips are one too many, and short words are taken at their word.
        assert!(score("note", "Notepad") > score("nite", "Notepad"));
        assert_eq!((best("chorem", &apps), best("dsi", &apps), best("xhrome", &apps)), (None, None, None));
        assert_eq!((score_exact("chorme", "Google Chrome"), score_exact("chrome", "Google Chrome")), (None, score("chrome", "Google Chrome")));
    }
    #[test]
    fn explicit_urls_need_a_host_instead_of_a_minimum_length() {
        for q in ["http://pi", "HTTPS://nas", "http://x/a", "https://[::1]:8443/"] {
            assert_eq!(as_url(q).as_deref(), Some(q));
        }
        for q in ["http:///folder", "https://?query", "http://#anchor", "http://:8080", "https://user@/path"] {
            assert_eq!(as_url(q), None, "{q}");
        }
    }
    #[test]
    fn programs_go_by_their_files() {
        let cmd = r"C:\Windows\System32\cmd.exe";
        assert_eq!([program_score("cmd", cmd), program_score("CMD.EXE", cmd), program_score("cm", cmd)], [Some(1000), Some(1000), Some(290)]);
        assert_eq!(program_score("services.msc", r"C:\Windows\system32\services.msc"), Some(1000));
        for (q, target) in
            [("windows", cmd), ("md", cmd), ("c", cmd), ("żółw", cmd), ("update", r"C:\Chat\Update.exe"), ("chrome", r"C:\Chrome\chrome_proxy.exe"), ("notes", r"C:\notes.txt"), ("x", "")]
        {
            assert_eq!(program_score(q, target), None, "{q}");
        }
    }
    #[test]
    fn pinyin_matches_syllables_and_initials() {
        for (query, name) in [("shuaxinlv", "刷新率"), ("fbl", "分辨率"), ("pinlv", "頻率")] {
            assert!(Reading::new(query).unwrap().score(name).is_some(), "{query}");
        }
        for (q, name) in [("wx", "微信"), ("wei xin", "微信"), ("WEIXIN", "微信"), ("wyy", "网易云音乐"), ("yinyue", "音乐"), ("yin hang", "銀行"), ("cqs", "重庆市"), ("qqyy", "QQ音乐")]
        {
            assert!(Reading::new(q).unwrap().score(name).is_some(), "{q}: {name}");
        }
        assert!(Reading::new("wx").unwrap().score("网盘").is_none());
        assert!(Reading::new("wx").unwrap().score("Word").is_none());
    }
    #[test]
    fn russian_readings_match_names_in_either_script() {
        for (q, name) in [("кило", "Kilo"), ("Kilo", "Кило"), ("КИл", "Kilo"), ("киlo", "Kilo"), ("khrom", "Хром"), ("hrom", "Хром"), ("Щит", "Shchit"), ("schit", "Щит"), ("yozh", "Ёж")]
        {
            assert!(Reading::new(q).unwrap().score(name).is_some(), "{q} -> {name}");
        }
        for (q, name) in [("дискорд", "Discord"), ("kilo", "Кіло"), ("кило", "Notes"), ("xx", "xx")] {
            assert!(Reading::new(q).unwrap().score(name).is_none(), "{q} -> {name}");
        }
        for q in ["Кіло", "x", "42", "ъь", "https://kilo.com", "user@host", "D:\\app"] {
            assert!(Reading::new(q).is_none(), "{q}");
        }
    }
    #[test]
    fn the_other_layout_has_the_same_keys() {
        for (en, ru) in [("ghbdtn!", "привет!"), (",kjryjn", "блокнот"), ("Discord", "Вшысщкв"), ("Yo 42", "Нщ 42"), ("`;", "ёж")] {
            assert_eq!(other_layout(ru).as_deref(), Some(en));
        }
        assert_eq!(other_layout(",kjryjn").as_deref(), Some("блокнот"));
        for q in ["x", "42", "app тест", "rust-lang.org", "https://example.com", "Łódź"] {
            assert_eq!(other_layout(q), None, "{q}");
        }
    }
    #[test]
    fn country_addresses_open_directly_without_promoting_common_filenames() {
        for q in ["amazon.nl", "svt.se", "abc.net.au/news", "canada.ca", "example.IN:8443/a", "www.gov.za", "site.com.ua?q=1", "site.be", "site.lu"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")), "{q}");
        }
        for q in ["README.md", "main.py", "configure.in", "Makefile.in", r"build\sample.in", "someone@example.ca"] {
            assert_eq!(as_url(q), None, "{q}");
        }
    }

    #[test]
    fn ipv6_literals_keep_their_port_path_query_and_fragment() {
        for address in ["[::1]", "[::1]:3000/app", "[fd12::1]/admin", "[fc00::42]?a=b", "[fe80::1]:8080/#stats"] {
            assert_eq!(as_url(address), Some(format!("http://{address}")));
        }
        assert_eq!(as_url("[2001:db8::1]:443/path").as_deref(), Some("https://[2001:db8::1]:443/path"));
        for address in ["::1", "[]", "[::1", "[::1]x", "[::1]@example.org", "[::1]:", "[::1]:+80", "[::1]:65536", "[::1]:80:80", "[example.org]", "[127.0.0.1]"] {
            assert_eq!(as_url(address), None, "{address}");
        }
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        for q in ["localhost", "LocalHost:3000/app", "127.0.0.1:8080", "192.168.1.1", "10.0.0.2/admin"] {
            assert_eq!(as_url(q), Some(format!("http://{q}")), "{q}");
        }
        assert_eq!(as_url("1.1.1.1").as_deref(), Some("https://1.1.1.1"));
        for q in ["1.2.3", "300.1.1.1", "192.168.1.1:x", "localhost.txt"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(as_url("hello world.com"), None);
        for q in ["GITHUB.COM", "example.com:8443/x", "example.com?q=a.b", "example.com#top"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        assert_eq!(as_url("HTTPS://Example.com").as_deref(), Some("HTTPS://Example.com"));
        for q in ["ola@example.com", "example.com:x", "example.com:", "example.com:99999", "notes.txt?a.com", ".com:80", "https://"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(["en", "pl", "zh-tw"].map(|l| wikipedia(l, "a b")), ["en", "pl", "zh"].map(|l| format!("https://{l}.wikipedia.org/w/index.php?search=a%20b")));
        for q in ["sat.gob.mx", "mercadolibre.com.mx/ofertas", "rae.es", "allegro.cz", "www.gov.br"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        for q in ["main.py", "run.sh", "README.md", "a.mxl"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
        assert_eq!(encode("A-z_9.~ +%&/?=中🎵"), "A-z_9.~%20%2B%25%26%2F%3F%3D%E4%B8%AD%F0%9F%8E%B5");
        for b in 0..=127u8 {
            let expected = match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            };
            assert_eq!(encode(&(b as char).to_string()), expected);
        }
    }
    #[test]
    fn shortcuts_accept_pasted_whitespace_and_full_width_spaces() {
        for q in ["yt\tlo fi", "yt\u{3000}lo fi", "yt\u{a0} lo fi"] {
            assert_eq!(shortcut(q), shortcut("yt lo fi"), "{q}");
        }
        assert_eq!(shortcut("yt\t "), None);
        assert_eq!(shortcut("ytlo fi"), None);
    }
}
