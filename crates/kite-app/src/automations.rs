//! Automations: scheduled prompts (`automations.json`). A scheduler thread checks every 20 s and runs
//! what is due as a new chat with no one watching: the permission mode applies as in any chat, and
//! approvals wait as cards in the panel. Agents can propose one (kite-mcp `automation_propose`); it
//! runs only after the user confirms it.
//!
//! With a `trigger`, the schedule is how often it is checked, and the task runs only when it fires: `page_change`
//! when the page's text (or a selector's) hash differs from the last one seen, `check` when a cheap one-shot yes/no
//! question turns to yes. The last hash or answer is kept in `trigger_state`.
//!
//! Schedules: "every 30 min", "every 2 hours", "hourly", "daily 08:00", "weekdays 09:30", "weekends 10:00",
//! "mon 10:00" (any day name), or 5-field cron "0 8 * * 1-5" (numbers, `*`, `a-b`, lists, `/n`).
use crate::{agent_runner, ai, approvals, library, main_thread, mcp_host, mcp_servers, store_glue};
use kite_agents::{AgentKind, Event, SessionConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Schedule {
    /// Seconds between runs.
    Every(i64),
    Cron(Cron),
}

/// Allowed values per field: minute 0-59, hour 0-23, day of month 1-31, month 1-12, weekday 0-6 (Sunday 0).
#[derive(Debug, Clone, PartialEq)]
pub struct Cron {
    min: Vec<bool>,
    hour: Vec<bool>,
    mday: Vec<bool>,
    mon: Vec<bool>,
    wday: Vec<bool>,
    /// Both day fields restricted: either may match (cron's rule).
    any_day: bool,
}

/// A moment's calendar fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tm {
    pub min: u32,
    pub hour: u32,
    pub mday: u32,
    pub mon: u32,
    pub wday: u32,
}

const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

pub fn parse(text: &str) -> Result<Schedule, String> {
    let t = text.trim().to_lowercase();
    let w: Vec<&str> = t.split_whitespace().filter(|w| *w != "at").collect();
    let bad = || format!("unknown schedule \"{text}\" (try \"every 30 min\", \"daily 08:00\", \"weekdays 09:30\" or cron \"0 8 * * 1-5\")");
    match w.as_slice() {
        ["hourly"] | ["every", "hour"] => Ok(Schedule::Every(3600)),
        ["every", n, unit] => {
            let n: i64 = n.parse().map_err(|_| bad())?;
            let secs = match *unit {
                "m" | "min" | "mins" | "minute" | "minutes" => 60,
                "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
                "d" | "day" | "days" => 86400,
                _ => return Err(bad()),
            };
            if n < 1 {
                return Err(bad());
            }
            Ok(Schedule::Every(n.checked_mul(secs).ok_or_else(bad)?))
        }
        [days, time] => {
            let (h, m) = time.split_once(':').ok_or_else(bad)?;
            let (h, m): (u32, u32) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
            if h > 23 || m > 59 {
                return Err(bad());
            }
            let dow = match *days {
                "daily" | "everyday" => "*".to_string(),
                "weekdays" => "1-5".into(),
                "weekends" => "0,6".into(),
                d => DAYS.iter().position(|x| d.starts_with(x)).ok_or_else(bad)?.to_string(),
            };
            cron(&format!("{m} {h} * * {dow}")).map_err(|_| bad())
        }
        [_, _, _, _, _] => cron(&t),
        _ => Err(bad()),
    }
}

fn cron(t: &str) -> Result<Schedule, String> {
    let f: Vec<&str> = t.split_whitespace().collect();
    let wday = field(f[4], 0, 7)?;
    let mut wd = vec![false; 7];
    for (i, on) in wday.iter().enumerate() {
        wd[i % 7] |= *on; // 7 is Sunday too
    }
    let (mday, mon) = (field(f[2], 1, 31)?, field(f[3], 1, 12)?);
    Ok(Schedule::Cron(Cron { min: field(f[0], 0, 59)?, hour: field(f[1], 0, 23)?, mday, mon, wday: wd, any_day: f[2] != "*" && f[4] != "*" }))
}

/// One cron field to a table indexed by value (0..=max).
fn field(s: &str, min: u32, max: u32) -> Result<Vec<bool>, String> {
    let mut on = vec![false; max as usize + 1];
    for part in s.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, n)) => (r, n.parse::<u32>().map_err(|_| format!("bad step {part}"))?),
            None => (part, 1),
        };
        let (a, b) = match range {
            "*" => (min, max),
            r => match r.split_once('-') {
                Some((a, b)) => (a.parse().map_err(|_| format!("bad {r}"))?, b.parse().map_err(|_| format!("bad {r}"))?),
                None => {
                    let a = r.parse().map_err(|_| format!("bad {r}"))?;
                    (a, if step > 1 { max } else { a })
                }
            },
        };
        if a < min || b > max || a > b || step == 0 {
            return Err(format!("{part} is out of range {min}-{max}"));
        }
        for v in (a..=b).step_by(step as usize) {
            on[v as usize] = true;
        }
    }
    Ok(on)
}

impl Cron {
    fn matches(&self, t: Tm) -> bool {
        let (md, wd) = (self.mday[t.mday as usize], self.wday[t.wday as usize]);
        let day = if self.any_day { md || wd } else { md && wd };
        self.min[t.min as usize] && self.hour[t.hour as usize] && self.mon[t.mon as usize] && day
    }
}

/// The first run strictly after `t` (unix seconds). `fields` gives a moment's calendar fields (local time).
pub fn next_after(s: &Schedule, t: i64, fields: impl Fn(i64) -> Tm) -> i64 {
    match s {
        Schedule::Every(secs) => t.saturating_add(*secs),
        Schedule::Cron(c) => {
            let Some(mut m) = (t.div_euclid(60) + 1).checked_mul(60) else { return i64::MAX };
            for _ in 0..8 * 366 * 24 * 60 {
                if c.matches(fields(m)) {
                    return m;
                }
                let Some(next) = m.checked_add(60) else { return i64::MAX };
                m = next;
            }
            i64::MAX // never (e.g. Feb 31)
        }
    }
}

/// Calendar fields in UTC (tests).
#[cfg(test)]
pub fn utc_fields(t: i64) -> Tm {
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    // Civil from days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let mday = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mon = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Tm { min: (secs / 60 % 60) as u32, hour: (secs / 3600) as u32, mday, mon, wday: (days + 4).rem_euclid(7) as u32 }
}

/// Calendar fields in the Mac's time zone.
pub fn local_fields(t: i64) -> Tm {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt: libc::time_t = t;
    unsafe { libc::localtime_r(&tt, &mut tm) };
    Tm { min: tm.tm_min as u32, hour: tm.tm_hour as u32, mday: tm.tm_mday as u32, mon: tm.tm_mon as u32 + 1, wday: tm.tm_wday as u32 }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

fn next_run(schedule: &str, after: i64) -> Option<i64> {
    parse(schedule).ok().map(|s| next_after(&s, after, local_fields))
}

// --- Triggers ---

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// The page's text (or `selector`'s) changed. `login`: read with the user's session, in a tab.
    PageChange {
        url: String,
        #[serde(default)]
        selector: Option<String>,
        #[serde(default)]
        login: bool,
    },
    /// A yes/no question for a cheap model.
    Check { prompt: String },
}

/// FNV-1a, stable across builds (it is saved).
pub fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// What was observed (page text, or the model's answer) -> (fire, the new state to keep). A page fires when its
/// hash differs from a known one (the first look only records it); a check fires when the answer turns to yes.
pub fn fires(t: &Trigger, last: Option<&str>, observed: &str) -> (bool, String) {
    match t {
        Trigger::PageChange { .. } => {
            let h = hash(observed);
            (last.is_some_and(|l| l != h), h)
        }
        Trigger::Check { .. } => {
            let yes = observed.trim().trim_start_matches(['*', '"']).to_lowercase().starts_with("yes");
            (yes && last != Some("yes"), if yes { "yes" } else { "no" }.to_string())
        }
    }
}

/// Look at the trigger (off the main thread); run the task when it fires.
fn poll(id: u64, t: Trigger, last: Option<String>, agent: Option<(AgentKind, Option<String>)>) {
    std::thread::spawn(move || {
        let observed = match &t {
            Trigger::PageChange { url, selector, login } => {
                kite_mcp::watch_text(&crate::browser_api::KiteBrowser, url, selector.as_deref(), *login)
            }
            Trigger::Check { prompt } => match &agent {
                Some((kind, key)) => kite_agents::one_shot(
                    kind,
                    key.as_deref(),
                    &format!("Answer with only yes or no. Local time now: {}.\n\n{prompt}", now_text()),
                ),
                None => Err(anyhow::anyhow!("no agent for checks")),
            },
        };
        let observed = match observed {
            Ok(o) => o,
            Err(e) => return eprintln!("kite: automation {id}: trigger: {e:#}"),
        };
        let (fire, state) = fires(&t, last.as_deref(), &observed);
        main_thread::run(move || {
            edit(|l| l.iter_mut().filter(|a| a.id == id).for_each(|a| a.trigger_state = Some(state.clone())));
            publish();
            // Still wanted and not already running (the user may have paused it meanwhile).
            let ok = all().iter().any(|a| a.id == id && a.enabled && !a.proposed && a.last_status.as_deref() != Some("running"));
            if fire && ok {
                run_now(id);
            }
        });
    });
}

fn now_text() -> String {
    let f = local_fields(now());
    format!("{} {:02}-{:02} {:02}:{:02}", DAYS[f.wday as usize], f.mon, f.mday, f.hour, f.min)
}

// --- Persistence ---

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Automation {
    pub id: u64,
    pub name: String,
    pub prompt: String,
    pub agent: String,
    /// Project folder; None = ~/Kite.
    #[serde(default)]
    pub cwd: Option<String>,
    pub schedule: String,
    pub enabled: bool,
    /// Proposed by an agent, not confirmed yet.
    #[serde(default)]
    pub proposed: bool,
    #[serde(default)]
    pub next_run: Option<i64>,
    #[serde(default)]
    pub last_run: Option<i64>,
    /// "running" | "done" | "error"
    #[serde(default)]
    pub last_status: Option<String>,
    #[serde(default)]
    pub last_chat: Option<i64>,
    /// Run only when this fires; the schedule is how often it is looked at.
    #[serde(default)]
    pub trigger: Option<Trigger>,
    /// The trigger's last page hash or check answer.
    #[serde(default)]
    pub trigger_state: Option<String>,
}

static LIST: Mutex<Option<Vec<Automation>>> = Mutex::new(None);
/// Running automations' stoppers (AI off stops them).
static RUNNING: Mutex<Vec<(u64, Box<dyn Fn() + Send>)>> = Mutex::new(Vec::new());

/// The chats of the automations running now (`kite.running`).
pub fn running_chats() -> Vec<i64> {
    let ids: Vec<u64> = RUNNING.lock().unwrap().iter().map(|(id, _)| *id).collect();
    all().into_iter().filter(|a| ids.contains(&a.id)).filter_map(|a| a.last_chat).collect()
}

fn path() -> std::path::PathBuf {
    crate::data_dir().join("automations.json")
}

/// Change the list and save it.
fn edit<R>(f: impl FnOnce(&mut Vec<Automation>) -> R) -> R {
    let mut guard = LIST.lock().unwrap();
    let list = guard.get_or_insert_with(|| std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default());
    let r = f(list);
    if let Err(e) = std::fs::write(path(), serde_json::to_string_pretty(list).unwrap()) {
        eprintln!("kite: automations.json: {e}");
    }
    r
}

fn all() -> Vec<Automation> {
    edit(|l| l.clone())
}

pub fn install() {
    // A run that was going when Kite quit did not finish.
    edit(|l| {
        for a in l.iter_mut().filter(|a| a.last_status.as_deref() == Some("running")) {
            a.last_status = Some("error".into());
        }
    });
    publish();
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(20));
        main_thread::run(tick);
    });
}

/// Run what is due (a run missed while Kite was closed runs once at the next tick).
fn tick() {
    if !ai::enabled() {
        return;
    }
    let t = now();
    let due: Vec<Automation> = all()
        .into_iter()
        .filter(|a| a.enabled && !a.proposed && a.last_status.as_deref() != Some("running") && a.next_run.is_some_and(|n| n <= t))
        .collect();
    for a in due {
        match a.trigger {
            None => run_now(a.id),
            Some(trigger) => {
                edit(|l| l.iter_mut().filter(|x| x.id == a.id).for_each(|x| x.next_run = next_run(&x.schedule, t)));
                let agent = agent_runner::cheapest_agent().map(|(kind, key, _)| (kind, key));
                poll(a.id, trigger, a.trigger_state, agent);
            }
        }
    }
}

fn notice(text: String, kind: &str) {
    agent_runner::notice(json!({"text": text, "kind": kind}));
}

/// `create_automation` / `update_automation` arg: { id? (update), name, prompt, agent, cwd?, schedule, enabled? }.
pub fn save(arg: &Json) {
    let s = |k: &str| arg[k].as_str().map(|v| v.trim().to_string());
    let id = arg["id"].as_u64();
    let schedule = s("schedule");
    if let Some(sch) = &schedule {
        if let Err(e) = parse(sch) {
            return notice(e, "error");
        }
    }
    edit(|l| {
        let a = match id.and_then(|id| l.iter().position(|a| a.id == id)) {
            Some(i) => &mut l[i],
            None => {
                let (Some(name), Some(prompt), Some(_)) = (s("name"), s("prompt"), &schedule) else { return };
                let id = l.iter().map(|a| a.id).max().unwrap_or(0) + 1;
                l.push(Automation { id, name, prompt, agent: "claude-code".into(), enabled: true, ..Default::default() });
                l.last_mut().unwrap()
            }
        };
        if let Some(v) = s("name") {
            a.name = v;
        }
        if let Some(v) = s("prompt") {
            a.prompt = v;
        }
        if let Some(v) = s("agent").filter(|v| !v.is_empty()) {
            a.agent = v;
        }
        if arg.get("cwd").is_some() {
            a.cwd = s("cwd").filter(|v| !v.is_empty());
        }
        if let Some(v) = schedule {
            a.next_run = next_run(&v, now());
            a.schedule = v;
        }
        if let Some(v) = arg["enabled"].as_bool() {
            a.enabled = v;
        }
        // A trigger, or anything else (false) to clear it.
        if let Some(t) = arg.get("trigger") {
            a.trigger = serde_json::from_value(t.clone()).ok();
            a.trigger_state = None;
        }
    });
    publish();
}

/// `pause_automation` arg: { id, paused }.
pub fn pause(id: u64, paused: bool) {
    edit(|l| {
        if let Some(a) = l.iter_mut().find(|a| a.id == id) {
            a.enabled = !paused;
            if !paused {
                a.next_run = next_run(&a.schedule, now());
            }
        }
    });
    publish();
}

/// `confirm_automation` arg: id (an agent's proposal starts running on its schedule).
pub fn confirm(id: u64) {
    edit(|l| {
        if let Some(a) = l.iter_mut().find(|a| a.id == id) {
            a.proposed = false;
            a.enabled = true;
            a.next_run = next_run(&a.schedule, now());
        }
    });
    publish();
}

pub fn delete(id: u64) {
    edit(|l| l.retain(|a| a.id != id));
    publish();
}

/// From kite-mcp's `automation_propose` (any thread). The chat's agent and folder are the defaults.
pub fn propose(chat: Option<i64>, spec: &Json) -> anyhow::Result<u64> {
    let s = |k: &str| spec[k].as_str().unwrap_or("").trim().to_string();
    let (name, prompt, schedule) = (s("name"), s("prompt"), s("schedule"));
    if name.is_empty() || prompt.is_empty() {
        anyhow::bail!("name and prompt are required");
    }
    parse(&schedule).map_err(|e| anyhow::anyhow!(e))?;
    let row = chat.and_then(|c| store_glue::with(|s| s.chat(c)));
    let agent = Some(s("agent")).filter(|a| !a.is_empty()).or(row.as_ref().map(|r| r.agent.clone())).unwrap_or("claude-code".into());
    let cwd = row.map(|r| r.cwd);
    let trigger = serde_json::from_value(spec["trigger"].clone()).ok();
    let id = edit(|l| {
        let id = l.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        l.push(Automation { id, name: name.clone(), prompt: prompt.clone(), agent, cwd, schedule: schedule.clone(), proposed: true, trigger, ..Default::default() });
        id
    });
    main_thread::run(move || {
        publish();
        if let Some(chat) = chat {
            agent_runner::add_block(chat, json!({"kind": "automation", "data": {"id": id, "name": name, "prompt": prompt, "schedule": schedule}}));
        }
        notice(format!("An agent proposed the automation \"{name}\": confirm it to schedule it"), "info");
    });
    Ok(id)
}

pub fn stop_all() {
    for (_, stop) in RUNNING.lock().unwrap().iter() {
        stop();
    }
}

/// `run_automation_now` arg: id. Main thread.
pub fn run_now(id: u64) {
    if !ai::enabled() {
        return notice("AI is off (Settings)".into(), "info");
    }
    let Some(a) = all().into_iter().find(|a| a.id == id) else { return };
    let (kind, api_key) = match agent_runner::resolve_agent(&a.agent) {
        Ok(k) => k,
        Err(e) => {
            edit(|l| l.iter_mut().filter(|x| x.id == id).for_each(|x| x.last_status = Some("error".into())));
            publish();
            return notice(format!("Automation \"{}\": {e:#}", a.name), "error");
        }
    };
    let cwd = a.cwd.clone().map(std::path::PathBuf::from).unwrap_or_else(library::plugin_dir);
    let _ = std::fs::create_dir_all(&cwd);
    let Some(chat) = store_glue::with(|s| s.create_chat(&a.name, &a.agent, &cwd.to_string_lossy())) else { return };
    let user = json!({"role": "user", "text": a.prompt});
    store_glue::with(|s| s.add_message(chat, "user", &user));
    let t = now();
    edit(|l| {
        if let Some(x) = l.iter_mut().find(|x| x.id == id) {
            x.last_run = Some(t);
            x.last_chat = Some(chat);
            x.last_status = Some("running".into());
            x.next_run = next_run(&x.schedule, t);
        }
    });
    publish();
    agent_runner::publish_chats();
    notice(format!("Automation \"{}\" is running", a.name), "info");
    let (mcp_url, mcp_token) = mcp_host::endpoint(chat);
    let cfg = SessionConfig {
        cwd: cwd.clone(),
        mcp_url: format!("{mcp_url}?chat={chat}"),
        mcp_token,
        api_key,
        plugin_dir: Some(library::plugin_dir()),
        session_dir: crate::data_dir().join("sessions").join(chat.to_string()),
        full_access: approvals::launch_full_access(None),
        mcp_servers: mcp_servers::load(),
        ..Default::default()
    };
    let mut prompt = format!(
        "<kite_automation>A scheduled run of the automation \"{}\". The user is not watching: do the task without \
         asking questions, then end with a short summary of what you found or did.</kite_automation>\n\n",
        a.name
    );
    if kind != AgentKind::ClaudeCode {
        prompt.push_str(&library::skills_index());
    }
    prompt.push_str(&crate::assistant::preamble());
    prompt.push_str(&crate::memory::preamble());
    prompt.push_str(&a.prompt);
    let name = a.name.clone();
    std::thread::spawn(move || {
        let result = headless(id, chat, kind, cfg, &prompt);
        RUNNING.lock().unwrap().retain(|(x, _)| *x != id);
        main_thread::run(move || {
            let ok = result.is_ok();
            edit(|l| l.iter_mut().filter(|x| x.id == id).for_each(|x| x.last_status = Some(if ok { "done" } else { "error" }.into())));
            publish();
            match result {
                Ok(text) => {
                    notice(format!("Automation \"{name}\" finished"), "success");
                    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                    crate::notify::post(&format!("{name} finished"), &agent_runner::clip(first, 200), Some(chat));
                }
                Err(e) => {
                    notice(format!("Automation \"{name}\" failed: {e:#}"), "error");
                    crate::notify::post(&format!("{name} failed"), &format!("{e:#}"), Some(chat));
                }
            }
        });
    });
}

/// One unattended run; its transcript goes to kite.db (chat `chat`) when it ends.
/// Returns the last assistant text.
fn headless(id: u64, chat: i64, kind: AgentKind, cfg: SessionConfig, prompt: &str) -> anyhow::Result<String> {
    let mut s = kite_agents::start(&kind, cfg)?;
    RUNNING.lock().unwrap().push((id, s.stopper()));
    s.send(prompt)?;
    let mut msgs: Vec<Json> = Vec::new();
    let mut text = String::new();
    let mut failed = None;
    let flush = |text: &mut String, msgs: &mut Vec<Json>| {
        if !text.trim().is_empty() {
            msgs.push(json!({"role": "assistant", "text": std::mem::take(text)}));
        }
        text.clear();
    };
    loop {
        match s.next_event() {
            Some(Event::Text(t)) => text.push_str(&t),
            Some(Event::ToolCall { name, input, .. }) => {
                flush(&mut text, &mut msgs);
                msgs.push(json!({"role": "tool", "text": name, "tool": name, "detail": serde_json::to_string_pretty(&input).unwrap_or_default()}));
            }
            Some(Event::Permission { id, action }) => {
                let _ = s.respond(&id, approvals::check(Some(chat), action));
            }
            Some(Event::Error(e)) => {
                msgs.push(json!({"role": "error", "text": e}));
                failed = Some(e);
            }
            Some(Event::Done { .. }) | None => break,
            Some(_) => {}
        }
    }
    s.stop();
    flush(&mut text, &mut msgs);
    for m in &msgs {
        store_glue::with(|st| st.add_message(chat, m["role"].as_str().unwrap_or("assistant"), m));
    }
    match failed {
        Some(e) => anyhow::bail!(e),
        None => Ok(msgs.iter().rev().find(|m| m["role"] == "assistant").and_then(|m| m["text"].as_str()).unwrap_or("").to_string()),
    }
}

/// `kite.automations`.
pub fn publish() {
    let list = serde_json::to_value(all()).unwrap_or(Json::Null);
    agent_runner::set_shared("kite.automations", list);
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-07 is a Monday. 00:00 UTC:
    const MON: i64 = 1_796_601_600;

    #[test]
    fn utc_fields_are_right() {
        assert_eq!(utc_fields(MON), Tm { min: 0, hour: 0, mday: 7, mon: 12, wday: 1 });
        assert_eq!(utc_fields(0), Tm { min: 0, hour: 0, mday: 1, mon: 1, wday: 4 });
        assert_eq!(utc_fields(951_782_400 + 3600 * 13 + 60 * 5), Tm { min: 5, hour: 13, mday: 29, mon: 2, wday: 2 }); // 2000-02-29
    }

    #[test]
    fn trigger_hashes_and_firing() {
        assert_eq!(hash(""), "cbf29ce484222325");
        assert_eq!(hash("a"), "af63dc4c8601ec8c");
        let page = Trigger::PageChange { url: "https://a.com".into(), selector: None, login: false };
        let (fire, h1) = fires(&page, None, "price 10");
        assert!(!fire, "the first look only records");
        assert_eq!(fires(&page, Some(&h1), "price 10"), (false, h1.clone()));
        let (fire, h2) = fires(&page, Some(&h1), "price 9");
        assert!(fire && h2 != h1);
        let check = Trigger::Check { prompt: "Is it the weekend?".into() };
        assert_eq!(fires(&check, None, "Yes."), (true, "yes".into()));
        assert_eq!(fires(&check, Some("yes"), "yes"), (false, "yes".into()), "fires once per turn to yes");
        assert_eq!(fires(&check, Some("yes"), "No"), (false, "no".into()));
        assert_eq!(fires(&check, Some("no"), "**Yes**"), (true, "yes".into()));
        let saved: Trigger = serde_json::from_value(json!({"kind": "page_change", "url": "https://a.com", "login": true})).unwrap();
        assert_eq!(saved, Trigger::PageChange { url: "https://a.com".into(), selector: None, login: true });
        assert!(serde_json::from_value::<Trigger>(json!(false)).is_err(), "false clears");
    }

    #[test]
    fn parses() {
        assert_eq!(parse("every 30 min"), Ok(Schedule::Every(1800)));
        assert_eq!(parse("Every 2 hours"), Ok(Schedule::Every(7200)));
        assert_eq!(parse("hourly"), Ok(Schedule::Every(3600)));
        assert_eq!(parse("daily 08:00"), parse("0 8 * * *"));
        assert_eq!(parse("daily at 8:00"), parse("0 8 * * *"));
        assert_eq!(parse("weekdays 09:30"), parse("30 9 * * 1-5"));
        assert_eq!(parse("monday 10:00"), parse("0 10 * * 1"));
        assert_eq!(parse("0 9 * * 7"), parse("0 9 * * 0"));
        for bad in ["", "every 0 min", "every few min", "daily 25:00", "sometimes 08:00", "61 * * * *", "* * *", "*/0 * * * *"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    fn next(s: &str, t: i64) -> i64 {
        next_after(&parse(s).unwrap(), t, utc_fields)
    }

    #[test]
    fn next_runs() {
        assert_eq!(next("every 30 min", MON), MON + 1800);
        assert_eq!(next("daily 08:00", MON), MON + 8 * 3600);
        assert_eq!(next("daily 08:00", MON + 8 * 3600), MON + 32 * 3600, "strictly after");
        // Friday 18:00 -> weekdays 09:30 is next Monday.
        let fri = MON + 4 * 86400 + 18 * 3600;
        assert_eq!(next("weekdays 09:30", fri), MON + 7 * 86400 + 9 * 3600 + 1800);
        assert_eq!(next("sat 10:00", MON), MON + 5 * 86400 + 10 * 3600);
        assert_eq!(next("*/15 * * * *", MON + 61), MON + 900);
        // Day of month or weekday: the 1st (a Friday in Jan 2027) or any Monday.
        assert_eq!(next("0 0 1 * 1", MON), MON + 7 * 86400);
        assert_eq!(next("0 0 1 1 *", MON), 1_798_761_600); // 2027-01-01
        assert_eq!(next("0 0 31 2 *", MON), i64::MAX);
    }

    #[test]
    fn oversized_intervals_are_rejected() {
        assert!(parse("every 9223372036854775807 days").is_err());
        assert!(parse("every 153722867280912931 min").is_err());
        assert_eq!(next_after(&Schedule::Every(i64::MAX), MON, utc_fields), i64::MAX);
    }

    #[test]
    fn leap_day_schedules_find_the_next_leap_year() {
        assert_eq!(next("0 0 29 2 *", MON), 1_835_395_200);
        assert_eq!(next("0 0 29 2 *", 4_007_836_800), 4_233_686_400);
    }
}
