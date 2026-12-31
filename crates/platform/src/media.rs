//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use smooth_core::lyrics::Line;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Media::MediaPlaybackAutoRepeatMode as Mode;
use windows::Storage::Streams::*;
use windows_future::{AsyncStatus, IAsyncOperation};

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

/// A timeline update must not convert the same recording again. Always convert
/// from the original, never from a previous (possibly lossy) display variant.
#[derive(Default)]
pub struct LyricDisplay {
    language: &'static str,
    source: Arc<[Line]>,
    shown: Arc<[Line]>,
}

fn kana_or_hangul(s: &str) -> bool {
    s.chars().any(|c| matches!(c, 'ぁ'..='ヿ' | 'ｦ'..='ﾟ' | '가'..='힣' | 'ㄱ'..='ㆎ' | '\u{1100}'..='\u{11ff}'))
}

impl LyricDisplay {
    pub fn lines(&mut self, language: &'static str, title: &str, artist: &str, lines: &Arc<[Line]>) -> Arc<[Line]> {
        use windows::Win32::Globalization::{LCMapStringEx, LCMAP_SIMPLIFIED_CHINESE, LCMAP_TRADITIONAL_CHINESE};
        let (locale, flag) = match language {
            "zh-cn" => (w!("zh-CN"), LCMAP_SIMPLIFIED_CHINESE),
            "zh-tw" => (w!("zh-TW"), LCMAP_TRADITIONAL_CHINESE),
            _ => return lines.clone(),
        };
        if kana_or_hangul(title) || kana_or_hangul(artist) {
            return lines.clone();
        }
        if language == self.language && Arc::ptr_eq(lines, &self.source) {
            return self.shown.clone();
        }
        self.language = language;
        self.source = lines.clone();
        self.shown = lines.clone();
        if lines.iter().any(|l| kana_or_hangul(&l.text)) || !lines.iter().any(|l| l.text.chars().any(|c| matches!(c, '一'..='鿿'))) {
            return lines.clone();
        }
        let text = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        let src: Vec<u16> = text.encode_utf16().collect();
        let mut buf = vec![0; src.len()];
        // Positive source length: neither buffer includes a terminating NUL.
        let n = unsafe { LCMapStringEx(locale, flag, &src, Some(&mut buf), None, None, Default::default()) };
        if n > 0 {
            if let Ok(mut mapped) = String::from_utf16(&buf[..n as usize]) {
                if language == "zh-tw" {
                    mapped = mapped.replace('墻', "牆");
                }
                if mapped != text && mapped.split('\n').count() == lines.len() {
                    self.shown = lines.iter().zip(mapped.split('\n')).map(|(l, s)| Line { at: l.at, text: s.into() }).collect();
                }
            }
        }
        self.shown.clone()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    fn read(mode: Mode) -> Option<Self> {
        match mode {
            Mode::None => Some(Self::Off),
            Mode::List => Some(Self::All),
            Mode::Track => Some(Self::One),
            _ => None,
        }
    }

    fn next(self) -> Mode {
        match self {
            Self::Off => Mode::List,
            Self::All => Mode::Track,
            Self::One => Mode::None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    /// Changes when the watched session or recording changes, not on timeline ticks.
    pub revision: u64,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    pub rate: f64,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// Only present when the player both reports and accepts the mode.
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    /// Its place among all that offer something to play, and how many these are.
    pub source: Option<usize>,
    pub sources: usize,
}
impl Track {
    pub fn seekable(&self, revision: u64) -> bool {
        self.revision == revision && self.can_seek
    }

    fn apple_music(&self) -> bool {
        let app = self.app.split('!').next().unwrap_or_default();
        let package = app.split('_').next().unwrap_or_default();
        package.eq_ignore_ascii_case("AppleInc.AppleMusicWin") || package.eq_ignore_ascii_case("AppleInc.AppleMusic") || app.eq_ignore_ascii_case("AppleMusic.exe")
    }

    // Apple Music reports whole seconds on Windows. Compensate only when
    // displaying lyrics, never in the progress bar or a seek request.
    pub fn lyric_time(&self) -> f64 {
        self.now() + if self.apple_music() { 1. } else { 0. }
    }

    // Apple Music for Windows can append the album to the artist field.
    // Keep the original for display; only use the artist for matching.
    pub fn matching_artist(&self) -> &str {
        if self.apple_music() {
            if let Some((artist, _)) = self.artist.split_once(" — ").filter(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty()) {
                return artist.trim();
            }
        }
        &self.artist
    }

    pub fn now(&self) -> f64 {
        self.position_at(Instant::now())
    }

    /// Compare both readings at the same instant, not when a deferred
    /// pause finally reaches the UI.
    pub fn jumped(&self, next: &Self) -> bool {
        let at = self.at.max(next.at);
        (self.position_at(at) - next.position_at(at)).abs() >= 1.5
    }

    fn position_at(&self, at: Instant) -> f64 {
        let p = self.position + if self.playing { at.saturating_duration_since(self.at).as_secs_f64() * self.rate } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && self.revision == o.revision
            && self.rate == o.rate
            && (self.shuffle, self.repeat) == (o.shuffle, o.repeat)
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek)
            && (self.source, self.sources) == (o.source, o.sources)
            && !self.jumped(o)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Position updates can arrive at video frame rate.
    Timeline,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(u64, f64),
    Shuffle(u64),
    Repeat(u64),
    /// Follow the one in this place.
    Source(usize),
    Players,
    Preview(u64, Button),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

/// What Windows announced since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct News {
    sessions: bool,
    players: bool,
    song: bool,
    playback: bool,
}
/// Players announce every change several times over, and Windows does it on threads of its own that are still busy with the session
/// when the first word arrives. So let it finish before asking the same session about it.
const SETTLE: Duration = Duration::from_millis(40);
const RESYNC: Duration = Duration::from_millis(500);

/// Some players publish a session before its first title, then send only
/// timeline events (or nothing). Keep the retry local to the watched session.
#[derive(Default)]
struct TitleRetry {
    attempts: usize,
    due: Option<Instant>,
}
impl TitleRetry {
    fn missing(&mut self, now: Instant) {
        if self.due.is_some_and(|due| due > now) {
            return;
        }
        self.due = [180, 700, 2000].get(self.attempts).map(|&ms| now + Duration::from_millis(ms));
        self.attempts += usize::from(self.due.is_some());
    }

    fn next(&self, rx: &Receiver<Cmd>) -> Option<Cmd> {
        use std::sync::mpsc::RecvTimeoutError;
        let Some(due) = self.due else { return rx.recv().ok() };
        match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => Some(Cmd::Song),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    fn ready(&self) -> bool {
        self.due.is_some_and(|due| due <= Instant::now())
    }
}

// Track::now advances between readings. Only timeline-only batches can wait:
// a pause, session switch or track change must shorten an outstanding wait.
fn deadline(first: Cmd, now: Instant, sampled: Instant) -> Instant {
    let settle = now + SETTLE;
    if first == Cmd::Timeline {
        settle.max(sampled + RESYNC)
    } else {
        settle
    }
}

/// All the news of a moment, up to the first thing the user wants, which does not wait.
fn gather(first: Cmd, rx: &Receiver<Cmd>, sampled: Instant) -> (News, Option<Cmd>) {
    let (mut news, mut next, mut until) = (News::default(), first, deadline(first, Instant::now(), sampled));
    loop {
        match next {
            Cmd::Sessions => news.sessions = true,
            Cmd::Players => news.players = true,
            Cmd::Song => news.song = true,
            Cmd::Changed => news.playback = true,
            Cmd::Timeline => {}
            wish => return (news, Some(wish)),
        }
        let now = Instant::now();
        if next != Cmd::Timeline {
            until = until.min(now + SETTLE);
        }
        if now >= until {
            return (news, None);
        }
        match rx.recv_timeout(until - now) {
            Ok(c) => next = c,
            Err(_) => return (news, None),
        }
    }
}

/// The answer of a player or of Windows. One that hangs must not keep this thread for ever.
fn answer<T: RuntimeType + 'static>(asked: Result<IAsyncOperation<T>>) -> Result<T> {
    let (asked, until) = (asked?, Instant::now() + Duration::from_secs(3));
    while asked.Status()? == AsyncStatus::Started {
        if Instant::now() > until {
            let _ = asked.Cancel();
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ABORT));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    asked.GetResults()
}
/// Windows refuses while players come and go. Without another try there would be no music until the next start.
fn manager() -> Option<Manager> {
    [0, 1, 2, 5, 15, 60, 300].into_iter().find_map(|wait| {
        std::thread::sleep(Duration::from_secs(wait));
        answer(Manager::RequestAsync()).ok()
    })
}

const TICKS: f64 = 1e7;

// Windows uses absolute timeline ticks. The card and its slider use seconds since the start.
fn elapsed_seconds(start: i64, position: i64) -> f64 {
    position.saturating_sub(start) as f64 / TICKS
}
fn seek_ticks(start: i64, seconds: f64) -> i64 {
    start.saturating_add((seconds.max(0.0) * TICKS).round() as i64)
}

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = answer(r.OpenReadAsync()).ok()?;
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    // Some players do not know the size beforehand, or hand it over in pieces.
    let mut b = vec![];
    loop {
        let (at, n) = (b.len(), answer::<u32>(rd.LoadAsync(1 << 16).and_then(|a| a.cast())).ok()? as usize);
        if n == 0 {
            return image::decode(&b, 400).ok();
        }
        if at + n > 20_000_000 {
            return None;
        }
        b.resize(at + n, 0);
        rd.ReadBytes(&mut b[at..]).ok()?;
    }
}

static FILTER: Mutex<(bool, Vec<String>, String)> = Mutex::new((false, vec![], String::new()));
/// Re-evaluate the preference when a previously unknown player starts.
pub fn filter(pill: &smooth_core::config::PillCfg) {
    *FILTER.lock().unwrap() = (pill.only_selected, if pill.only_selected { pill.selected.clone() } else { pill.quiet.clone() }, pill.pinned_player.clone());
}

/// A pin identifies an application, not a tab. Leave ambiguous sessions to Windows.
fn preferred(pin: &str, players: &[Player], list: &[String], only: bool) -> Option<u64> {
    if pin.is_empty() || list.iter().any(|app| app == pin) != only {
        return None;
    }
    let mut playing = players.iter().filter(|p| p.playing && p.app == pin);
    let key = playing.next()?.key;
    playing.next().is_none().then_some(key)
}
fn paused_clip(t: &Track, manual: bool) -> bool {
    !manual && !t.playing && !t.can_prev && !t.can_next && t.artist.trim().is_empty()
}

/// A browser can own both a paused preview and a playlist. Use the session key, not the app name.
fn instead(players: &[Player], skipped: &[u64], list: &[String], only: bool) -> Option<u64> {
    players.iter().filter(|p| list.contains(&p.app) == only && !skipped.contains(&p.key)).min_by_key(|p| (!p.playing, !p.can_prev && !p.can_next)).map(|p| p.key)
}

/// Windows can leave a paused player current even after another one starts.
/// A session key also distinguishes two tabs with the very same app ID.
fn follow(current: Option<u64>, before: Option<u64>, players: &[Player], skipped: &[u64], list: &[String], only: bool) -> Option<u64> {
    let allowed = |p: &&Player| list.contains(&p.app) == only && !skipped.contains(&p.key);
    let playing = players.iter().filter(allowed).filter(|p| p.playing).min_by_key(|p| (Some(p.key) != current, Some(p.key) != before));
    if let Some(player) = playing {
        return Some(player.key);
    }
    if current.is_some_and(|key| skipped.contains(&key)) {
        return instead(players, skipped, list, only);
    }
    [current, before].into_iter().flatten().find(|key| players.iter().filter(allowed).any(|p| p.key == *key))
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Timeline));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn name(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}
/// The place of a player among all of them. Windows may hand out another object for the same one; then its name tells, if it is
/// the only one of that name. A browser can have several.
fn place<T: PartialEq>(all: &[T], one: &T, app: &str, name: impl Fn(&T) -> String) -> Option<usize> {
    all.iter().position(|x| x == one).or_else(|| {
        let mut same = (0..all.len()).filter(|i| name(&all[*i]) == app);
        same.next().filter(|_| same.next().is_none())
    })
}

fn timeline(s: &Session, playing: bool, rate: f64) -> Result<(f64, f64)> {
    let t = s.GetTimelineProperties()?;
    let start = t.StartTime()?.Duration;
    let end = elapsed_seconds(start, t.EndTime()?.Duration);
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(((elapsed_seconds(start, t.Position()?.Duration) + age * rate).max(0.0), end.max(0.0)))
}

/// While the local clock matches Windows, a timeline event alone does not
/// require reading transport controls, source names or the session list.
/// Still reconcile periodically for players that miss a playback event.
fn clock_matches(track: &Track, position: f64, duration: f64, at: Instant) -> bool {
    track.playing && duration > 0. && track.duration == duration && (track.position_at(at) - position.min(duration)).abs() < 1.5
}

fn read(s: &Session, song: &(String, String, Option<Arc<Pixels>>), all: &[Session], revision: u64) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let rate = i.PlaybackRate().and_then(|r| r.Value()).ok().filter(|r| r.is_finite() && *r > 0.).unwrap_or(1.);
    // A valid playing session can have no timeline. Keep its title and
    // transport buttons; seeking stays disabled until a duration arrives.
    let (position, end) = timeline(s, playing, rate).unwrap_or_default();
    Ok(Track {
        revision,
        app: name(s),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        rate,
        position,
        duration: end,
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: end > 0.0 && c.IsPlaybackPositionEnabled().unwrap_or(false),
        shuffle: if c.IsShuffleEnabled().unwrap_or(false) { i.IsShuffleActive().and_then(|v| v.Value()).ok() } else { None },
        repeat: if c.IsRepeatEnabled().unwrap_or(false) { i.AutoRepeatMode().and_then(|v| v.Value()).ok().and_then(Repeat::read) } else { None },
        source: place(all, s, &name(s), name),
        sources: all.len(),
    })
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Some(m) = manager() else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut picked: Option<(Session, String)> = None;
        let mut song = (String::new(), String::new(), None);
        let mut title_retry = TitleRetry::default();
        let mut revision = 0;
        // Has a missing cover been asked for a second time?
        let mut again = false;
        let mut last: Option<Track> = None;
        let (mut news, mut wish) = (News { sessions: true, ..Default::default() }, None);
        let mut transports = Vec::new();
        let mut players = Vec::new();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        let mut skipped = Vec::new();
        let mut replacement = None;
        let mut pin = String::new();
        loop {
            if news.sessions {
                all = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // Windows also says so when only the current player changes: a session that is still there keeps its key
                // and its subscription. A stale preview click must never control a replacement session.
                let mut old = std::mem::take(&mut transports);
                transports = all
                    .iter()
                    .filter_map(|s| match old.iter().position(|t: &Transport| t.session == *s) {
                        Some(i) => Some(old.swap_remove(i)),
                        None => {
                            sequence += 1;
                            Transport::new(sequence, s.clone(), &own).ok()
                        }
                    })
                    .collect();
            }
            if let Some(Cmd::Preview(key, button)) = wish {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            let mut playback_changed = false;
            if news.sessions || news.players {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    playback_changed = true;
                    players = next;
                    post_players(players.clone());
                }
            }
            let other = match wish {
                Some(Cmd::Source(i)) => all.get(i).map(|s| (s.clone(), name(s))),
                _ => None,
            };
            let turn = other.is_some();
            let (only, list, preferred_app) = FILTER.lock().unwrap().clone();
            if pin != preferred_app {
                pin = preferred_app;
                picked = None;
            }
            picked = other.or(picked);
            if news.sessions || turn || news.players {
                skipped.retain(|key| !turn && players.iter().any(|p| p.key == *key && !p.playing && !p.can_prev && !p.can_next));
            }
            let manual = picked.as_ref().and_then(|(s, app)| place(&all, s, app, name));
            if manual.is_none() {
                picked = None;
            }
            if news.sessions || turn || watch.is_none() || playback_changed || replacement.is_some() {
                let by_key = |key| transports.iter().find(|t| t.key == key).map(|t| t.session.clone());
                let chosen = replacement.take().and_then(by_key).or_else(|| manual.map(|i| all[i].clone())).or_else(|| preferred(&pin, &players, &list, only).and_then(by_key)).or_else(|| {
                    let key = |s: &Session| {
                        let source = &all[place(&all, s, &name(s), name)?];
                        transports.iter().find(|t| &t.session == source).map(|t| t.key)
                    };
                    let current = m.GetCurrentSession().ok();
                    let before = watch.as_ref().and_then(|w| key(&w.session));
                    follow(current.as_ref().and_then(key), before, &players, &skipped, &list, only).and_then(by_key).or(current)
                });
                let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c);
                if !same {
                    revision += 1;
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    song = Default::default();
                    title_retry = TitleRetry::default();
                    again = false;
                    news.song = true;
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                let _ = match wish {
                    Some(Cmd::Toggle) => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Some(Cmd::Next) => s.TrySkipNextAsync().map(|_| ()),
                    Some(Cmd::Prev) => s.TrySkipPreviousAsync().map(|_| ()),
                    _ => Ok(()),
                };
                if !(news.song || again || song.0.is_empty()) && song.2.is_none() {
                    (news.song, again) = (true, true);
                }
                // Some sessions publish their first title only when playback starts.
                if news.song || (news.players || news.playback) && song.0.trim().is_empty() && title_retry.due.is_none() || title_retry.ready() {
                    if let Ok(p) = answer(s.TryGetMediaPropertiesAsync()) {
                        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                        if title.trim().is_empty() {
                            title_retry.missing(Instant::now());
                        } else {
                            title_retry = TitleRetry::default();
                        }
                        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                        let new = p.Thumbnail().ok().and_then(|t| cover(&t));
                        // Keep the same picture object when nothing changed, so nothing is redrawn.
                        let keep = song.0 == title && song.1 == artist && song.2.as_deref() == new.as_ref();
                        if !keep {
                            if song.0 != title || song.1 != artist {
                                revision += 1;
                            }
                            again &= song.0 == title && song.1 == artist;
                            song = (title, artist, new.map(Arc::new));
                        }
                    } else {
                        title_retry.missing(Instant::now());
                    }
                }
            } else {
                song = Default::default();
            }
            let current = || watch.as_ref().and_then(|w| read(&w.session, &song, &all, revision).ok()).filter(|t| !t.title.trim().is_empty());
            let mut now = current();
            // Session and metadata notifications can be ahead of the release
            // in this same batch. Use the latest mode, but never act on a
            // replacement session. Reconcile with the player off the UI thread.
            if let (Some(cmd), Some(w), Some(track)) = (wish, &watch, &now) {
                let s = &w.session;
                let request = match cmd {
                    Cmd::Seek(key, seconds) if track.seekable(key) => {
                        let requested = seconds.clamp(0.0, track.duration);
                        Some(s.GetTimelineProperties().and_then(|p| s.TryChangePlaybackPositionAsync(seek_ticks(p.StartTime()?.Duration, requested))))
                    }
                    Cmd::Shuffle(key) if key == track.revision => track.shuffle.map(|on| s.TryChangeShuffleActiveAsync(!on)),
                    Cmd::Repeat(key) if key == track.revision => track.repeat.map(|mode| s.TryChangeAutoRepeatModeAsync(mode.next())),
                    _ => None,
                };
                if request.is_some_and(|op| answer(op).is_ok_and(|ok| ok)) {
                    now = current().or(now);
                }
            }
            if let Some(clip) = now.as_ref().filter(|t| paused_clip(t, manual.is_some())) {
                let source = clip.source.and_then(|i| all.get(i));
                if let Some(t) = transports.iter().find(|t| Some(&t.session) == source && !skipped.contains(&t.key)) {
                    skipped.push(t.key);
                    replacement = instead(&players, &skipped, &list, only);
                    if replacement.is_some() {
                        // Each retry excludes one more session from this snapshot. Never
                        // replay a command or wait for another player notification.
                        news = News::default();
                        wish = None;
                        continue;
                    }
                }
                now = None;
            }
            if now != last || matches!(wish, Some(Cmd::Seek(..))) {
                last = now.clone();
                post(now);
            }
            let full_read = Instant::now();
            loop {
                let sampled = Instant::now();
                let Some(c) = title_retry.next(&rx) else { return };
                (news, wish) = gather(c, &rx, sampled);
                if news != News::default() || wish.is_some() || title_retry.ready() || full_read.elapsed() >= Duration::from_secs(5) {
                    break;
                }
                let Some((w, track)) = watch.as_ref().zip(last.as_ref()) else { break };
                if !track.playing || track.duration <= 0. || (song.2.is_none() && !again) {
                    break;
                }
                if !timeline(&w.session, true, track.rate).is_ok_and(|(p, d)| clock_matches(track, p, d, Instant::now())) {
                    break;
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_display_converts_locally_without_retiming_or_changing_other_scripts() {
        let mut display = LyricDisplay::default();
        let lines: Arc<[Line]> = smooth_core::lyrics::parse("[00:00.25]軟體\n[00:01]\n[00:02]音乐\n[00:03]").into();
        let cn = display.lines("zh-cn", "", "", &lines);
        assert_eq!(cn[0].text, "软体");
        assert!(Arc::ptr_eq(&cn, &display.lines("zh-cn", "", "", &lines)));
        let tw = display.lines("zh-tw", "", "", &lines);
        assert_eq!(tw[2].text, "音樂");
        assert_eq!(tw.iter().map(|l| l.at).collect::<Vec<_>>(), [0.25, 1., 2., 3.]);
        for (lang, title, artist) in [("en", "", ""), ("zh-tw", "かな", ""), ("zh-cn", "", "한글")] {
            assert!(Arc::ptr_eq(&lines, &display.lines(lang, title, artist, &lines)));
        }
        let japanese = smooth_core::lyrics::parse("[00:00]音楽\n[00:02]テスト").into();
        assert!(Arc::ptr_eq(&japanese, &display.lines("zh-cn", "", "", &japanese)));
    }
    #[test]
    fn position_and_seek_share_the_same_timeline_origin() {
        for start in [0, -500_000_000, 900_000_001] {
            let position = start + 125_000_000;
            assert_eq!(elapsed_seconds(start, position), 12.5);
            assert_eq!(seek_ticks(start, 12.5), position);
            assert_eq!(seek_ticks(start, 0.0), start);
        }
        assert_eq!(seek_ticks(i64::MAX - 10, 1.0), i64::MAX);
    }
    #[test]
    fn a_pin_needs_one_playing_session_and_respects_filters() {
        let player = |key, playing| Player { key, app: "browser".into(), playing, can_play_pause: true, can_prev: false, can_next: false };
        let tabs = [player(1, false), player(2, true)];
        let browser = ["browser".to_string()];
        assert_eq!(preferred("browser", &tabs, &[], false), Some(2));
        assert_eq!(preferred("browser", &tabs, &browser, true), Some(2));
        assert_eq!(preferred("browser", &tabs, &browser, false), None);
        assert_eq!(preferred("browser", &tabs, &[], true), None);
        assert_eq!(preferred("browser", &tabs[..1], &[], false), None);
        assert_eq!(preferred("browser", &[player(1, true), player(2, true)], &[], false), None);
        assert_eq!(preferred("", &tabs, &[], false), None);
    }
    #[test]
    fn a_paused_windows_choice_yields_to_a_playing_session() {
        let player = |key, app: &str, playing| Player { key, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        let players = [player(1, "Apple Music", false), player(2, "Spotify", true)];
        assert_eq!(follow(Some(1), None, &players, &[], &[], false), Some(2));
        assert_eq!(follow(None, None, &players, &[], &[], false), Some(2));
        assert_eq!(follow(Some(1), None, &players, &[], &["Spotify".into()], false), Some(1));
        let tabs = [player(1, "Browser", false), player(2, "Browser", true), player(3, "Browser", true)];
        assert_eq!(follow(Some(1), Some(3), &tabs, &[], &[], false), Some(3));
        assert_eq!(follow(Some(2), Some(3), &tabs, &[], &[], false), Some(2));
        assert_eq!(follow(Some(1), None, &tabs, &[2], &[], false), Some(3));
    }
    #[test]
    fn a_quiet_player_leaves_the_place_to_another() {
        let player = |key, app: &str, playing| Player { key, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        let quiet = ["video".to_string()];
        let both = [player(1, "video", true), player(2, "songs", true)];
        assert_eq!(follow(Some(1), None, &both, &[], &[], false), Some(1));
        assert_eq!(follow(Some(1), None, &both, &[], &quiet, false), Some(2));
        assert_eq!(follow(Some(2), None, &both, &[], &quiet, false), Some(2));
        assert_eq!(follow(None, None, &both, &[], &["songs".into()], true), Some(2));
        // Paused, it stays until something else plays.
        let paused = [player(1, "video", true), player(2, "songs", false), player(3, "radio", false)];
        assert_eq!(follow(Some(1), Some(2), &paused, &[], &quiet, false), Some(2));
        assert_eq!(follow(Some(1), None, &paused, &[], &quiet, false), None);
    }
    #[test]
    fn repeat_cycles_through_list_and_track_before_turning_off() {
        let mut mode = Mode::None;
        for expected in [Repeat::Off, Repeat::All, Repeat::One] {
            assert_eq!(Repeat::read(mode), Some(expected));
            mode = expected.next();
        }
        assert_eq!(mode, Mode::None);
    }
    #[test]
    fn paused_previews_do_not_displace_music_or_a_manual_choice() {
        let mut t = Track {
            revision: 1,
            app: "browser".into(),
            title: "Clip".into(),
            artist: String::new(),
            cover: None,
            playing: false,
            rate: 1.,
            position: 0.,
            duration: 5.,
            at: Instant::now(),
            can_next: false,
            can_prev: false,
            can_seek: true,
            shuffle: None,
            repeat: None,
            source: Some(0),
            sources: 3,
        };
        assert!(paused_clip(&t, false));
        assert!(!paused_clip(&t, true));
        t.playing = true;
        assert!(!paused_clip(&t, false));
        let normal = t.clone();
        let at = normal.at + Duration::from_secs(2);
        assert!(clock_matches(&normal, 2., 5., at));
        assert!(!clock_matches(&normal, 0., 5., at));
        assert!(!clock_matches(&normal, 2., 0., at));
        assert!(!clock_matches(&normal, 2., 6., at));
        t.rate = 1.5;
        assert_ne!(t, normal);
        assert_eq!(t.position_at(t.at + Duration::from_secs(2)), 3.);
        assert_eq!(t.position_at(t.at + Duration::from_secs(4)), 5.);
        t.playing = false;
        assert_eq!(t.position_at(t.at + Duration::from_secs(2)), 0.);
        t.can_prev = true;
        assert!(!paused_clip(&t, false));
        t.can_prev = false;
        t.artist = "Singer".into();
        assert!(!paused_clip(&t, false));
        let player = |key, app: &str, playing, can_next| Player { key, app: app.into(), playing, can_play_pause: true, can_prev: false, can_next };
        let players = [player(1, "browser", false, false), player(2, "browser", false, true), player(3, "radio", true, false)];
        let radio = ["radio".to_string()];
        assert_eq!(instead(&players, &[1], &[], false), Some(3));
        assert_eq!(instead(&players, &[1], &radio, false), Some(2));
        assert_eq!(instead(&players, &[1, 2], &radio, false), None);
        assert_eq!(instead(&players, &[1], &radio, true), Some(3));
    }
    #[test]
    fn a_player_is_found_by_its_name_only_if_that_is_its_own() {
        let name = |s: &(i32, &str)| s.1.to_string();
        let all = [(1, "browser"), (2, "browser"), (3, "songs")];
        assert_eq!(place(&all, &(2, "browser"), "browser", name), Some(1));
        assert_eq!(place(&all, &(7, "songs"), "songs", name), Some(2));
        assert_eq!(place(&all, &(7, "browser"), "browser", name), None);
        assert_eq!(place(&all, &(7, "radio"), "radio", name), None);
    }
    #[test]
    fn late_titles_retry_without_blocking_commands_or_polling_forever() {
        let (tx, rx) = channel();
        let mut retry = TitleRetry::default();
        let mut at = Instant::now();
        for ms in [180, 700, 2000] {
            retry.missing(at);
            retry.missing(at);
            at += Duration::from_millis(ms);
            assert_eq!(retry.due, Some(at));
            tx.send(Cmd::Next).unwrap();
            assert_eq!(retry.next(&rx), Some(Cmd::Next));
        }
        retry.missing(at);
        assert!(retry.due.is_none());
        retry.due = Some(Instant::now());
        assert_eq!(retry.next(&rx), Some(Cmd::Song));
        drop(tx);
        assert_eq!(retry.next(&rx), None);
    }
    #[test]
    fn news_come_together_and_wishes_at_once() {
        let (tx, rx) = channel();
        let now = Instant::now();
        let gather = |first, rx: &Receiver<Cmd>| super::gather(first, rx, now);
        let mut due = deadline(Cmd::Timeline, now + Duration::from_millis(10), now);
        let mut reads = 0;
        for ms in (10..=10_000).step_by(10) {
            let at = now + Duration::from_millis(ms);
            if at >= due {
                due = deadline(Cmd::Timeline, at + Duration::from_millis(10), at);
                reads += 1;
            }
        }
        assert_eq!(reads, 20);
        assert_eq!(deadline(Cmd::Changed, now, now), now + SETTLE);
        tx.send(Cmd::Seek(2, 3.)).unwrap();
        assert_eq!(gather(Cmd::Timeline, &rx), (News::default(), Some(Cmd::Seek(2, 3.))));
        [Cmd::Players, Cmd::Changed, Cmd::Song, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Changed, &rx), (News { players: true, song: true, sessions: false, playback: true }, None));
        tx.send(Cmd::Changed).unwrap();
        assert!(gather(Cmd::Timeline, &rx).0.playback);
        [Cmd::Toggle, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Sessions, &rx), (News { sessions: true, ..Default::default() }, Some(Cmd::Toggle)));
        assert_eq!(rx.try_recv(), Ok(Cmd::Changed), "what came later is still there");
    }
}
