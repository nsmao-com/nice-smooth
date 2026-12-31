//! T3 Code threads and opt-in, in-memory local agent sessions.
use crate::config::Agents;
use serde_json::Value;

/// One thread the way T3 Code keeps it. What does not apply is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub project: String,
    /// The thread that started this one to do a part of its work.
    pub parent: String,
    /// The last run that has begun, and how it is going.
    pub run: String,
    pub status: String,
    /// Another message is waiting for its turn.
    pub queued: bool,
    /// What kind of answer it asks for.
    pub request: String,
    /// Work that goes on after the run, as JSON.
    pub background: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Stopped by the user, or never started.
    Idle,
    Working,
    /// It has asked something.
    #[serde(rename = "waiting_input")]
    Question,
    /// It wants to do something it may not do by itself.
    #[serde(rename = "waiting_approval")]
    Approval,
    #[serde(rename = "completed")]
    Done,
    Failed,
}
impl Phase {
    /// Nothing happens until the user does something.
    pub fn waits(self) -> bool {
        matches!(self, Phase::Question | Phase::Approval)
    }
    pub fn wanted(self, by: Agents) -> bool {
        match by {
            Agents::Off => false,
            Agents::Needed => self.waits() || self == Phase::Failed,
            Agents::All => self.waits() || matches!(self, Phase::Failed | Phase::Done),
        }
    }
}

pub type SessionKey = (String, String, String);

/// The entire wire format. Never forward hook input, credentials or tool arguments.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionEvent {
    pub agent: String,
    #[serde(default)]
    pub harness: String,
    pub session_id: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub message: String,
    pub status: Phase,
    pub timestamp: Option<i64>,
    pub window_pid: Option<u32>,
    pub window_handle: Option<isize>,
}

impl SessionEvent {
    pub fn parse(input: &[u8], adapter: &str, now: i64) -> Option<Self> {
        let input = input.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(input);
        let mut e: Self = if adapter.is_empty() {
            serde_json::from_slice(input).ok()?
        } else {
            #[derive(serde::Deserialize)]
            struct Hook {
                hook_event_name: String,
                session_id: String,
                cwd: Option<String>,
                notification_type: Option<String>,
            }
            let h: Hook = serde_json::from_slice(input).ok()?;
            let agent = match adapter {
                "claude" => "Claude Code",
                "codex" => "Codex",
                _ => return None,
            };
            let status = match (h.hook_event_name.as_str(), h.notification_type.as_deref()) {
                ("UserPromptSubmit", _) => Phase::Working,
                ("Stop", _) => Phase::Done,
                ("SessionEnd", _) => Phase::Idle,
                ("StopFailure", _) => Phase::Failed,
                ("Notification", Some("permission_prompt")) => Phase::Approval,
                ("Notification", Some("idle_prompt")) => Phase::Question,
                _ => return None,
            };
            let project = h.cwd.as_deref().unwrap_or_default().trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
            Self {
                agent: agent.into(),
                harness: String::new(),
                session_id: h.session_id,
                status,
                timestamp: Some(now),
                project: project.into(),
                message: String::new(),
                window_pid: None,
                window_handle: None,
            }
        };
        let valid = |s: &str, limit| s.len() <= limit && s.trim() == s && !s.chars().any(|c| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
        let at = *e.timestamp.get_or_insert(now);
        if !(-5..=120).contains(&now.saturating_sub(at))
            || e.agent.is_empty()
            || e.session_id.is_empty()
            || !valid(&e.agent, 80)
            || !valid(&e.harness, 80)
            || !valid(&e.session_id, 192)
            || !valid(&e.project, 240)
            || !valid(&e.message, 384)
            || e.window_pid == Some(0)
            || e.window_handle.is_some_and(|h| h == 0 || e.window_pid.is_none())
        {
            return None;
        }
        Some(e)
    }
    pub fn key(&self) -> SessionKey {
        (self.agent.clone(), self.harness.clone(), self.session_id.clone())
    }
    pub fn heading(&self) -> String {
        [self.agent.as_str(), &self.harness, &self.project].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

#[derive(Debug)]
struct Session {
    event: SessionEvent,
    pending: Option<i64>,
    /// A toast expiring or being suppressed is not a read receipt.
    unread: bool,
}

#[derive(Default, Debug)]
pub struct Sessions(Vec<Session>);

impl Sessions {
    pub fn list(&self) -> impl Iterator<Item = &SessionEvent> {
        self.0.iter().map(|s| &s.event).filter(|e| e.status != Phase::Idle)
    }
    pub fn unread(&self, event: &SessionEvent) -> bool {
        self.0.iter().any(|s| s.unread && &s.event == event)
    }
    /// An old click must not acknowledge a later result or a permission request.
    pub fn mark_read(&mut self, key: &SessionKey, phase: Phase, at: Option<i64>) -> bool {
        let Some(s) = self.0.iter_mut().find(|s| s.unread && s.event.status == phase && s.event.timestamp == at && &s.event.key() == key) else { return false };
        s.unread = false;
        s.pending = None;
        true
    }
    pub fn attention(&self, by: Agents) -> impl Iterator<Item = (Phase, usize)> + '_ {
        [Phase::Approval, Phase::Question, Phase::Failed, Phase::Done].into_iter().filter_map(move |phase| {
            if !phase.wanted(by) {
                return None;
            }
            let n = self.0.iter().filter(|s| s.event.status == phase && (phase.waits() || s.unread)).count();
            (n > 0).then_some((phase, n))
        })
    }
    pub fn expire(&mut self, now: i64) {
        self.0.retain(|s| {
            let ttl = match s.event.status {
                Phase::Idle => 120,
                Phase::Done | Phase::Failed => 900,
                _ => 8 * 3600,
            };
            now.saturating_sub(s.event.timestamp.unwrap_or_default()) < ttl
        });
    }
    /// Return true only on a phase change. Keep brief idle tombstones for delayed events.
    pub fn update(&mut self, e: SessionEvent, by: Agents, now: i64) -> bool {
        if by == Agents::Off {
            return false;
        }
        self.expire(now);
        let previous = self.0.iter().position(|s| s.event.agent == e.agent && s.event.harness == e.harness && s.event.session_id == e.session_id);
        let mut pending = None;
        let mut unread = matches!(e.status, Phase::Done | Phase::Failed) && e.status.wanted(by);
        let mut changed = true;
        if let Some(i) = previous {
            if self.0[i].event.timestamp > e.timestamp {
                return false;
            }
            let was = self.0.remove(i);
            changed = was.event.status != e.status;
            if !changed {
                pending = was.pending;
                unread = was.unread;
            }
        }
        if changed && e.status.wanted(by) {
            pending = Some(now);
        }
        self.0.insert(0, Session { event: e, pending, unread });
        self.0.sort_by_key(|s| (!s.event.status.waits(), s.event.status == Phase::Idle));
        self.0.truncate(24);
        changed
    }
    pub fn waiting(&self) -> bool {
        self.0.iter().any(|s| s.pending.is_some())
    }
    pub fn next_alert(&mut self, by: Agents, now: i64) -> Option<&SessionEvent> {
        for s in &mut self.0 {
            if s.pending.take().is_some_and(|t| (0..30).contains(&now.saturating_sub(t))) && s.event.status.wanted(by) {
                return Some(&s.event);
            }
        }
        None
    }
    pub fn silence(&mut self) {
        for s in &mut self.0 {
            s.pending = None;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: String,
    pub title: String,
    pub project: String,
    pub run: String,
    pub phase: Phase,
}

/// The same rules T3 Code itself goes by.
fn phase(r: &Row) -> Phase {
    match r.request.as_str() {
        "user_input" => return Phase::Question,
        "" | "auth_refresh" => {}
        _ => return Phase::Approval,
    }
    let tasks = serde_json::from_str::<Value>(&r.background).ok();
    let tasks = tasks.as_ref().and_then(Value::as_array).map_or(&[][..], |a| a);
    let is = |t: &Value, k: &str| t[k].as_bool() == Some(true);
    if tasks.iter().any(|t| is(t, "needsUserAction")) {
        return Phase::Question;
    }
    // A command left running does not keep a thread from being done, a helper does.
    let more = r.queued || tasks.iter().any(|t| is(t, "awaited") || matches!(t["kind"].as_str(), Some("subagent" | "background_task")));
    match r.status.as_str() {
        "preparing" | "starting" | "running" | "waiting" => Phase::Working,
        "completed" if more => Phase::Working,
        "completed" => Phase::Done,
        "failed" => Phase::Failed,
        _ => Phase::Idle,
    }
}

/// The threads the user has started. When a helper of one of them waits, the thread does.
pub fn agents(rows: &[Row]) -> Vec<Agent> {
    let mut out: Vec<Agent> = rows
        .iter()
        .filter(|r| r.parent.is_empty())
        .map(|r| {
            // Pending requests belong to the thread, not necessarily to its latest (cancelled) run.
            let run = if r.status == "cancelled" { String::new() } else { r.run.clone() };
            Agent { id: r.id.clone(), title: r.title.trim().into(), project: r.project.clone(), run, phase: phase(r) }
        })
        .collect();
    for r in rows.iter().filter(|r| !r.parent.is_empty()) {
        let asks = phase(r);
        if !asks.waits() {
            continue;
        }
        let mut top = r;
        // Helpers can have helpers. Not more often than there are rows, whatever is written there.
        for _ in 0..rows.len() {
            match rows.iter().find(|p| p.id == top.parent) {
                Some(p) => top = p,
                None => break,
            }
        }
        if let Some(a) = out.iter_mut().find(|a| a.id == top.id && a.phase == Phase::Working) {
            a.phase = asks;
        }
    }
    out
}

/// Where T3 Code works when that is not Windows itself, by its `desktop-settings.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wsl {
    /// `None` is the one Windows takes when nobody says which.
    pub distro: Option<String>,
    /// Nothing runs on the side of Windows, what is there was left behind.
    pub only: bool,
}
pub fn wsl(settings: &str) -> Option<Wsl> {
    let v: Value = serde_json::from_str(settings).ok()?;
    let on = |k: &str| v.get(k).and_then(Value::as_bool) == Some(true);
    let distro = v.get("wslDistro").and_then(Value::as_str).filter(|d| !d.is_empty()).map(String::from);
    on("wslBackendEnabled").then(|| Wsl { distro, only: on("wslOnly") })
}

/// What the user may want to hear about since the last look. That a thread seen for the first time is over is no news:
/// it has only been renamed or opened again. That it waits for the user is.
pub fn news<'a>(was: &[Agent], now: &'a [Agent]) -> Vec<&'a Agent> {
    now.iter()
        .filter(|a| {
            let before = was.iter().find(|b| b.id == a.id);
            match a.phase {
                Phase::Idle | Phase::Working => false,
                Phase::Question | Phase::Approval => before.is_none_or(|b| b.phase != a.phase || !b.run.is_empty() && !a.run.is_empty() && b.run != a.run),
                Phase::Done | Phase::Failed => before.is_some_and(|b| b.run != a.run || b.phase == Phase::Working || b.phase.waits()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hooks_only_forward_the_session_and_project_name() {
        for adapter in ["claude", "codex"] {
            let raw =
                br#"{"session_id":"s","hook_event_name":"Stop","cwd":"D:\\private\\project","prompt":"private","last_assistant_message":"private","tool_input":{"url":"private"},"window_pid":123}"#;
            let e = SessionEvent::parse(raw, adapter, 100).unwrap();
            assert_eq!(e.project, "project");
            assert_eq!(e.status, Phase::Done);
            assert!(e.window_pid.is_none());
            let wire = serde_json::to_string(&e).unwrap();
            assert!(!wire.contains("private"));
            assert_eq!(SessionEvent::parse(wire.as_bytes(), "", 101), Some(e));
            assert!(SessionEvent::parse(wire.as_bytes(), "", 221).is_none());
            assert!(SessionEvent::parse(raw, "", 100).is_none());
        }
        let prompt = br#"{"session_id":"s","hook_event_name":"Notification","notification_type":"permission_prompt"}"#;
        assert_eq!(SessionEvent::parse(prompt, "claude", 1).unwrap().status, Phase::Approval);
        for extra in [r#""window_handle":12"#, r#""message":"a\nb""#, r#""url":"foo""#, r#""timestamp":999999"#] {
            let raw = format!(r#"{{"agent":"a","session_id":"x","status":"working",{extra}}}"#);
            assert!(SessionEvent::parse(raw.as_bytes(), "", 100).is_none());
        }
    }
    #[test]
    fn session_attention_outlives_banners_but_not_a_new_turn() {
        let mut book = Sessions::default();
        let mut e = SessionEvent::parse(br#"{"agent":"a","session_id":"s","status":"completed"}"#, "", 100).unwrap();
        book.update(e.clone(), Agents::All, 100);
        book.silence();
        assert!(book.unread(&e));
        assert_eq!(book.attention(Agents::Needed).count(), 0);
        let mut other = e.clone();
        other.session_id = "other".into();
        other.status = Phase::Approval;
        book.update(other.clone(), Agents::All, 100);
        assert_eq!(book.attention(Agents::All).collect::<Vec<_>>(), [(Phase::Approval, 1), (Phase::Done, 1)]);
        assert!(!book.mark_read(&other.key(), other.status, other.timestamp));
        assert!(book.mark_read(&e.key(), e.status, e.timestamp));
        book.update(e.clone(), Agents::All, 101);
        assert!(!book.unread(&e));
        for phase in [Phase::Working, Phase::Done] {
            e.status = phase;
            e.timestamp = Some(102);
            book.update(e.clone(), Agents::All, 102);
        }
        assert!(!book.mark_read(&e.key(), Phase::Done, Some(100)));
        assert!(book.unread(&e));
        book.expire(1002);
        assert_eq!(book.attention(Agents::All).collect::<Vec<_>>(), [(Phase::Approval, 1)]);
        other.status = Phase::Working;
        other.timestamp = Some(1003);
        book.update(other, Agents::All, 1003);
        assert_eq!(book.attention(Agents::All).count(), 0);
    }
    #[test]
    fn local_sessions_prioritize_waits_and_supersede_stale_alerts() {
        let mut book = Sessions::default();
        let mut e = SessionEvent::parse(br#"{"agent":"a","session_id":"s","status":"completed"}"#, "", 100).unwrap();
        assert!(!book.update(e.clone(), Agents::Off, 100));
        assert!(book.list().next().is_none());
        book.update(e.clone(), Agents::All, 100);
        e.harness = "ide".into();
        e.status = Phase::Question;
        book.update(e.clone(), Agents::All, 100);
        assert_eq!(book.list().count(), 2);
        assert_eq!(book.next_alert(Agents::All, 101).unwrap().status, Phase::Question);
        assert!(!book.update(e.clone(), Agents::All, 102));
        assert!(book.next_alert(Agents::Needed, 103).is_none());
        e.status = Phase::Failed;
        book.update(e.clone(), Agents::Needed, 104);
        e.status = Phase::Idle;
        e.timestamp = Some(105);
        book.update(e.clone(), Agents::Needed, 105);
        e.status = Phase::Working;
        e.timestamp = Some(104);
        assert!(!book.update(e.clone(), Agents::All, 106));
        assert_eq!(book.list().count(), 1);
        assert!(book.next_alert(Agents::All, 106).is_none());
        for i in 0..40 {
            e.session_id = i.to_string();
            book.update(e.clone(), Agents::All, 106);
        }
        assert_eq!(book.list().count(), 24);
        book.expire(30000);
        assert!(book.list().next().is_none());
    }
    fn row(id: &str, status: &str) -> Row {
        Row { id: id.into(), title: format!("{id} "), run: "1".into(), status: status.into(), ..Default::default() }
    }
    fn one(r: Row) -> Phase {
        agents(&[r])[0].phase
    }
    #[test]
    fn each_state_has_its_meaning() {
        for (s, p) in [("running", Phase::Working), ("waiting", Phase::Working), ("completed", Phase::Done), ("failed", Phase::Failed), ("interrupted", Phase::Idle), ("", Phase::Idle)] {
            assert_eq!(one(row("a", s)), p, "{s}");
        }
        assert_eq!(one(Row { request: "user_input".into(), ..row("a", "running") }), Phase::Question);
        assert_eq!(one(Row { request: "command".into(), ..row("a", "running") }), Phase::Approval);
        assert_eq!(one(Row { request: "auth_refresh".into(), ..row("a", "running") }), Phase::Working);
    }
    #[test]
    fn it_is_not_done_while_something_goes_on() {
        let with = |b: &str| one(Row { background: b.into(), ..row("a", "completed") });
        assert_eq!(one(Row { queued: true, ..row("a", "completed") }), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"subagent"}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","awaited":true}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","needsUserAction":true}]"#), Phase::Question);
        for quiet in [r#"[{"taskId":"x","kind":"command"}]"#, "[]", "null", "", "{", r#"{"kind":"subagent"}"#] {
            assert_eq!(with(quiet), Phase::Done, "{quiet}");
        }
    }
    #[test]
    fn a_helper_speaks_through_its_thread() {
        let asks = Row { parent: "b".into(), request: "command".into(), ..row("c", "running") };
        let v = agents(&[row("a", "running"), Row { parent: "a".into(), ..row("b", "running") }, asks.clone()]);
        assert_eq!((v.len(), v[0].phase, v[0].title.as_str()), (1, Phase::Approval, "a"));
        // One that goes in circles.
        assert!(agents(&[Row { parent: "c".into(), ..row("b", "running") }, asks]).is_empty());
    }
    #[test]
    fn it_can_work_in_a_distribution() {
        let of = |distro: Option<&str>, only| Some(Wsl { distro: distro.map(String::from), only });
        assert_eq!(wsl(r#"{"wslBackendEnabled":true,"wslDistro":"Ubuntu","wslOnly":true}"#), of(Some("Ubuntu"), true));
        assert_eq!(wsl(r#"{"wslBackendEnabled":true,"wslDistro":null}"#), of(None, false));
        // T3 Code stays on Windows unless the first of the two is on as well.
        for off in [r#"{"wslBackendEnabled":false,"wslDistro":"Ubuntu","wslOnly":true}"#, r#"{"wslOnly":true}"#, "{}", "[]", "", r#"{"wslBackendEnabled":"true"}"#] {
            assert_eq!(wsl(off), None, "{off}");
        }
    }
    #[test]
    fn a_new_wait_can_be_of_the_same_kind_as_the_last_one() {
        for request in ["command", "user_input"] {
            let asks = |run: &str, status: &str| agents(&[Row { run: run.into(), request: request.into(), ..row("a", status) }]);
            let was = asks("1", "running");
            let now = asks("2", "waiting");
            assert_eq!(news(&was, &now), [&now[0]]);
            assert!(news(&now, &now).is_empty());
            assert!(news(&was, &asks("", "waiting")).is_empty());
            assert!(news(&asks("", "waiting"), &now).is_empty());
            assert!(news(&was, &asks("2", "cancelled")).is_empty());
        }
    }
    #[test]
    fn only_changes_are_news() {
        let v = |s: &str, run: &str| agents(&[Row { run: run.into(), ..row("a", s) }]);
        let phases = |was: &[Agent], now: &[Agent]| news(was, now).iter().map(|a| a.phase).collect::<Vec<_>>();
        assert_eq!(phases(&v("running", "1"), &v("completed", "1")), [Phase::Done]);
        assert_eq!(phases(&v("completed", "1"), &v("completed", "2")), [Phase::Done], "it was over before the next look");
        assert_eq!(phases(&v("completed", "1"), &v("completed", "1")), []);
        assert_eq!(phases(&[], &v("completed", "1")), []);
        assert_eq!(phases(&v("running", "1"), &v("interrupted", "1")), []);
        let asks = agents(&[Row { request: "user_input".into(), ..row("a", "running") }]);
        assert_eq!(phases(&v("running", "1"), &asks), [Phase::Question]);
        assert_eq!(phases(&[], &asks), [Phase::Question], "it began and asked between two looks");
        assert_eq!(phases(&asks, &asks), []);
        assert!(!Phase::Done.wanted(Agents::Needed) && Phase::Done.wanted(Agents::All) && !Phase::Question.wanted(Agents::Off));
    }
}
