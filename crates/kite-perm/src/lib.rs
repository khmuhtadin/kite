//! kite-perm: classify agent actions and decide allow / ask / deny. See INTERFACES.md.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

pub mod computer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Read,
    /// Reading files outside the project (or sensitive files anywhere).
    ReadOutside,
    WriteInProject,
    WriteOutside,
    /// Writing agent / shell / git config, where a change can switch approvals off or run code later.
    WriteConfig,
    Shell,
    ShellDestructive,
    Send,
    Pay,
    Signin,
    Browse,
    /// JavaScript in a page (`eval`).
    Script,
    /// Changing Kite itself through the `kite_*` tools (providers, imports, settings).
    KiteSettings,
    /// A non-GET HTTP request sent with the user's session (`request`).
    Request,
    /// `upload` of files from the project to a site (remembered per site). From outside the project: Send.
    Upload,
    /// A click or Enter that submits a form on a site the user never visited before today (kite-app sets
    /// `new_site` in args; kite-mcp sets `submits`). Remembered per site.
    SubmitNewSite,
    /// An agent outside Kite (or the `kite` CLI) starting and steering chats in Kite (`run_task`, `session_*`).
    /// Asked once per calling client, kept for the session; a task in a folder of its own asks per folder.
    Tasks,
    /// Driving another Mac app (kite-mcp `computer_*`): asked for every action unless the user allowed that app
    /// for the session. Apps on the denylist (`computer::denied`) are refused, in Full Access too.
    Computer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub agent: String,
    pub tool: String,
    pub args: serde_json::Value,
    pub project_root: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision { Allow, Ask, Deny }

/// Guard: the rules below decide. Full (Full Access, for testing): every action is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Guard,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope { Once, Session, Project }

/// The user's per-category setting (Settings > Checks). No entry: the defaults below.
/// Always: ask (remembered rules still apply). FirstTime: ask once per subject, then the answer is
/// kept, even for categories that are otherwise never remembered. Never: the check is off (allow).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check { Always, FirstTime, Never }

/// What the approval UI shows: a headline and exact values (path, command, amount, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub headline: String,
    pub rows: Vec<(String, String)>,
}

/// A remembered answer. `subject` is the exact thing approved (command, paths, or tool + target).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub category: Category,
    pub subject: String,
    pub allow: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub mode: Mode,
    /// Default for writes inside the project: Allow, or Ask if the user wants to be asked.
    pub write_in_project: Decision,
    /// Project-scoped rules, saved to rules.json.
    pub rules: Vec<Rule>,
    /// Session-scoped rules, never saved.
    #[serde(skip)]
    pub session: Vec<Rule>,
    /// Per-category checks the user set; they win over `write_in_project` and the defaults.
    pub checks: HashMap<Category, Check>,
    /// Apps the user added to computer use's denylist (bundle ids or names), on top of `computer::DENIED_*`.
    pub computer_deny: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Policy { mode: Mode::Guard, write_in_project: Decision::Allow, rules: Vec::new(), session: Vec::new(), checks: HashMap::new(), computer_deny: Vec::new() }
    }
}

impl Policy {
    /// Load rules.json. A missing file gives the defaults.
    pub fn load(path: &Path) -> anyhow::Result<Policy> {
        if !path.exists() {
            return Ok(Policy::default());
        }
        let text = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn decide(&self, a: &Action) -> (Category, Decision) {
        let c = classify(a);
        if c == Category::Computer {
            return (c, self.decide_computer(a));
        }
        if c == Category::Read || self.mode == Mode::Full {
            return (c, Decision::Allow);
        }
        // Page scripts and HTTP where a saved password can be: asked every time, whatever was remembered or set.
        if saved_login_page(a) {
            return (c, Decision::Ask);
        }
        let check = self.checks.get(&c).copied();
        if check == Some(Check::Never) {
            return (c, Decision::Allow);
        }
        if self.keeps(a, c) {
            let s = subject(a, c);
            let rule = self.session.iter().chain(self.rules.iter()).find(|r| r.category == c && r.subject == s);
            if let Some(r) = rule {
                return (c, if r.allow { Decision::Allow } else { Decision::Deny });
            }
        }
        let d = match c {
            _ if check.is_some() => Decision::Ask,
            Category::WriteInProject => self.write_in_project,
            Category::Browse => Decision::Allow,
            _ => Decision::Ask,
        };
        (c, d)
    }

    /// Computer use: the denylist refuses; Full Access allows; else an allow kept for the app this session, or ask.
    /// Per-category checks and project rules never apply.
    fn decide_computer(&self, a: &Action) -> Decision {
        let bundle = str_field(&a.args, &["bundle_id"]).unwrap_or_default();
        let name = str_field(&a.args, &["app"]).unwrap_or_default();
        if computer::denied(&bundle, &name, &self.computer_deny) {
            return Decision::Deny;
        }
        if self.mode == Mode::Full {
            return Decision::Allow;
        }
        let s = subject(a, Category::Computer);
        match self.session.iter().find(|r| r.category == Category::Computer && r.subject == s) {
            Some(r) if r.allow => Decision::Allow,
            _ => Decision::Ask,
        }
    }

    /// Whether an answer may be kept for the session or project. Destructive commands, Send, Pay,
    /// config writes and sensitive files are asked every time; so is anything without a subject.
    pub fn rememberable(a: &Action) -> bool {
        let c = classify(a);
        if saved_login_page(a) {
            return false;
        }
        let ok = match c {
            Category::Pay => tool_name(&a.tool) == "autofill_card",
            Category::Read | Category::ShellDestructive | Category::Send | Category::WriteConfig => false,
            Category::ReadOutside => !paths(&a.args).iter().any(|p| sensitive(p, a.project_root.as_deref())),
            Category::KiteSettings => !KITE_PERMISSION.contains(&tool_name(&a.tool)),
            Category::Tasks | Category::Computer => true,
            Category::Shell => !command(&a.args)
                .is_some_and(|cmd| unquote(&cmd).split_whitespace().any(|w| sensitive(w, a.project_root.as_deref()))),
            _ => true,
        };
        ok && !subject(a, c).is_empty()
    }

    /// Whether answers for this action are kept: `rememberable`, or its category is set to FirstTime.
    fn keeps(&self, a: &Action, c: Category) -> bool {
        if saved_login_page(a) {
            return false;
        }
        Policy::rememberable(a) || (self.checks.get(&c) == Some(&Check::FirstTime) && !subject(a, c).is_empty())
    }

    /// The scope an answer is kept for: what the user picked, or Project for an allow in a FirstTime category.
    pub fn answer_scope(&self, a: &Action, allow: bool, picked: Scope) -> Scope {
        let c = classify(a);
        match self.checks.get(&c) {
            Some(Check::FirstTime) if allow && picked == Scope::Once => Scope::Project,
            // Asked once per client: a plain Allow lasts for the session.
            _ if c == Category::Tasks && allow => Scope::Session,
            // "Allow this app for the session": never longer.
            _ if c == Category::Computer && picked == Scope::Project => Scope::Session,
            _ => picked,
        }
    }

    /// Remember the user's answer. Once remembers nothing; neither does anything not kept (`keeps`).
    pub fn remember(&mut self, a: &Action, allow: bool, scope: Scope) {
        let c = classify(a);
        if !self.keeps(a, c) {
            return;
        }
        // Only an allow for the session is kept for computer use; a deny asks again next time.
        if c == Category::Computer && (!allow || scope == Scope::Once) {
            return;
        }
        let rule = Rule { category: c, subject: subject(a, c), allow };
        let list = match scope {
            Scope::Once => return,
            // Kite's own settings and outside clients' tasks are remembered for the session only.
            Scope::Session | Scope::Project if matches!(c, Category::KiteSettings | Category::Tasks | Category::Computer) => &mut self.session,
            // A saved login filled by an agent: per site, for the session only.
            // So is a new password saved by an agent, and reading text-message codes.
            Scope::Project if matches!(tool_name(&a.tool), "autofill" | "new_password" | "sms_codes" | "autofill_card") => &mut self.session,
            Scope::Session => &mut self.session,
            Scope::Project => &mut self.rules,
        };
        list.retain(|r| !(r.category == rule.category && r.subject == rule.subject));
        // A task allowed in a folder of its own (or with Full Access) also allows the client's later calls.
        if c == Category::Tasks && allow && rule.subject != a.agent {
            list.retain(|r| !(r.category == c && r.subject == a.agent));
            list.push(Rule { category: c, subject: a.agent.clone(), allow });
        }
        list.push(rule);
    }
}

/// The exact thing a remembered rule matches on.
fn subject(a: &Action, c: Category) -> String {
    let root = a.project_root.as_deref();
    match c {
        // Its own rules: an allowed "Sign in" click never allows filling a saved login.
        Category::Signin if matches!(tool_name(&a.tool), "autofill" | "new_password") => {
            // These grants are session-only. Never let an approval for one
            // identity authorize a different account at the same origin.
            format!("{} {} {} {}", tool_name(&a.tool), origin(&str_field(&a.args, &["url"]).unwrap_or_default()),
                a.args["profile"], a.args["username"])
        }
        Category::Signin if tool_name(&a.tool) == "sms_codes" => "sms_codes".to_string(),
        // One card on one site: clicking the site's Pay button still asks every time.
        Category::Pay if tool_name(&a.tool) == "autofill_card" => {
            format!("autofill_card {} {}", origin(&str_field(&a.args, &["url"]).unwrap_or_default()), a.args["card"])
        }
        Category::Request => request_subject(&a.args),
        // A user MCP server's tool (`mcp__<server>__<tool>`): the tool, whatever its args say.
        Category::Shell if a.tool.starts_with("mcp__") && !a.tool.starts_with("mcp__kite__") => a.tool.clone(),
        Category::Shell | Category::ShellDestructive => command(&a.args).unwrap_or_else(|| tool_name(&a.tool).to_string()),
        Category::KiteSettings => tool_name(&a.tool).to_string(),
        // The app, by bundle id.
        Category::Computer => str_field(&a.args, &["bundle_id"]).unwrap_or_default(),
        // The calling client, the folder when a task names one (it becomes that chat's project), and a CLI
        // task's Full Access: an allowed guard task does not allow a full-access one.
        Category::Tasks => {
            let mut s = a.agent.clone();
            if let Some(cwd) = str_field(&a.args, &["cwd"]) {
                s += &format!("\n{cwd}");
            }
            if a.args["permission"] == "full-access" {
                s += "\nfull-access";
            }
            s
        }
        Category::WriteInProject | Category::WriteOutside | Category::WriteConfig => paths(&a.args).join("\n"),
        // The folder read from: a directory itself, else the file's parent.
        Category::ReadOutside => paths(&a.args)
            .iter()
            .filter_map(|p| resolve(p, root))
            .map(|p| if p.is_dir() { p } else { p.parent().map(Path::to_path_buf).unwrap_or(p) })
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n"),
        // Browser actions: the site, from the tab's url (never the agent-supplied label).
        _ => origin(&str_field(&a.args, &["url"]).unwrap_or_default()),
    }
}

/// kite-app sets `saved_login` on `eval`, `network` and `request` when the tab's site has a saved login or one was
/// filled there (the agent's own value is never kept). Those are asked every time and never remembered.
fn saved_login_page(a: &Action) -> bool {
    matches!(tool_name(&a.tool), "eval" | "network" | "request") && a.args.get("saved_login").and_then(Value::as_bool) == Some(true)
}

/// `https://mail.google.com/x?y` -> `https://mail.google.com`. Empty when there is no `scheme://host`.
pub fn origin(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return String::new() };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return String::new();
    }
    format!("{}://{}", scheme.to_lowercase(), host.to_lowercase())
}

// ---------------------------------------------------------------- classify

const BROWSER_READ: &[&str] = &["tabs", "snapshot", "text", "screenshot", "wait"];
const BROWSER_ACT: &[&str] = &[
    "open", "navigate", "type", "fill", "select", "scroll", "hover", "close", "back", "forward", "download",
];

/// Kite's self-control tools (kite-mcp) that only read.
const KITE_READ: &[&str] = &["kite_status", "kite_list_providers", "kite_list_importable", "kite_open_settings", "kite_bookmarks", "kite_history_search"];
/// Kite tools that change permissions: asked every time, never remembered.
const KITE_PERMISSION: &[&str] = &["kite_set_write_in_project"];

/// `mcp__kite__click` -> `click`.
fn tool_name(tool: &str) -> &str {
    tool.strip_prefix("mcp__kite__").unwrap_or(tool)
}

pub fn classify(a: &Action) -> Category {
    let root = a.project_root.as_deref();
    let tool = tool_name(&a.tool);
    match tool {
        // Claude Code
        "Read" | "Glob" | "Grep" | "LS" => classify_read(&a.args, root),
        "WebFetch" => Category::Browse,
        "WebSearch" | "TodoWrite" | "Task" | "BashOutput" | "Skill" => Category::Read,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => classify_write(&a.args, root),
        "Bash" => classify_shell(&a.args, root),
        // Codex
        "commandExecution" => classify_shell(&a.args, root),
        "fileChange" => classify_write(&a.args, root),
        // ACP kinds
        "read" | "search" => classify_read(&a.args, root),
        "think" => Category::Read,
        "fetch" => Category::Browse,
        "edit" | "delete" | "move" => classify_write(&a.args, root),
        "execute" => classify_shell(&a.args, root),
        // Kite's own tools
        "read_file" | "list" | "grep" => classify_read(&a.args, root),
        "write_file" | "edit_file" | "delete_file" => classify_write(&a.args, root),
        "bash" => classify_shell(&a.args, root),
        "send" => Category::Send,
        "upload" => classify_upload(&a.args, root),
        "pay" => Category::Pay,
        // Kite's memory tools (kite-mcp keeps them inside ~/Kite/memory): a search is a read; a note is a local
        // write like one in the project. The files themselves, through an agent's own file tools, follow the
        // normal path rules.
        "memory_search" => Category::Read,
        // Context awareness: the user's history and what Kite captured of their screen (kite-mcp), read-only.
        "history_search" | "history_read" => Category::Read,
        "memory_write" => Category::WriteInProject,
        // Agents working together (kite-mcp agents.rs). Nothing here changes permissions: a subagent's own
        // actions are classified on their own. Starting, steering and stopping are allowed like browsing
        // (kite-app limits how many run).
        "agents_available" | "agents_wait" | "agents_list" | "agents_result" | "board_read" | "project_info" => Category::Read,
        "agents_start" | "agents_send" | "agents_cancel" | "board_post" | "tabs_handoff" => Category::Browse,
        "project_note_add" => Category::WriteInProject,
        // Chats started and steered from outside Kite (kite-mcp tasks.rs).
        "run_task" | "session_status" | "session_steer" | "session_queue" | "session_stop" | "session_list" => Category::Tasks,
        // Kite's panel: a rich answer block; an automation the user still confirms in Kite.
        "show" | "automation_propose" | "ask_user" | "ask_form" | "verify_in_tab" => Category::Read,
        // Saved cards: listing them shows no number; adding one is the user typing it into Kite's own form.
        "cards" | "card_add" => Category::Read,
        // A saved card typed into a checkout: a payment (kite-app puts the card's name and expiry in args).
        "autofill_card" => Category::Pay,
        "sign_in" | "signin" => Category::Signin,
        // Filling a saved login from Kite's vault (the agent never gets the values).
        "autofill" | "secure_input" => Category::Signin,
        // A new password typed in and saved to the vault (sign-up, reset); one-time codes from text messages.
        "new_password" | "sms_codes" => Category::Signin,
        // Driving other Mac apps (kite-mcp computer.rs). Listing what runs is a read.
        "computer_apps" => Category::Read,
        t if t.starts_with("computer_") => Category::Computer,
        // Kite's self-control tools: reads are reads, everything else changes Kite.
        t if KITE_READ.contains(&t) => Category::Read,
        t if t.starts_with("kite_") => Category::KiteSettings,
        // A boost is CSS/JS Kite injects into every page of a site: config, always asked.
        "boost_save" => Category::WriteConfig,
        // Reading or answering the page's alert/confirm/prompt.
        "dialog" => Category::Browse,
        // Browser tools from kite-mcp
        "eval" => Category::Script,
        // Where a saved password can be on the page, reading the page's traffic is like running script in it.
        "request" | "network" if saved_login_page(a) => Category::Script,
        "request" => classify_request(&a.args),
        "network" => Category::Read,
        "web_read" => Category::Browse,
        "click" => classify_click(&a.args),
        "press" if field(&a.args, "key").and_then(Value::as_str) == Some("Enter") && message_field(&a.args) => Category::Send,
        "press" => classify_click(&a.args),
        "type" | "fill" if field(&a.args, "submit").and_then(Value::as_bool) == Some(true) && message_field(&a.args) => {
            Category::Send
        }
        t if BROWSER_READ.contains(&t) => Category::Read,
        t if BROWSER_ACT.contains(&t) => Category::Browse,
        // ACP tool call whose tool is a title and whose kind is in args. Only ACP agents send `kind`.
        _ if a.agent.starts_with("acp:") => match a.args.get("kind").and_then(Value::as_str) {
            Some(k) if k != tool => classify(&Action { tool: k.to_string(), ..a.clone() }),
            _ => Category::Shell,
        },
        _ => Category::Shell,
    }
}

/// `request`: GET/HEAD is browsing; anything else asks, and is a payment on a payment-looking path.
fn classify_request(args: &Value) -> Category {
    let method = str_field(args, &["method"]).unwrap_or_default().to_uppercase();
    if method.is_empty() || method == "GET" || method == "HEAD" {
        Category::Browse
    } else if payment_path(&str_field(args, &["url"]).unwrap_or_default()) {
        Category::Pay
    } else {
        Category::Request
    }
}

/// A url whose path has a word like checkout, pay, payment, order, purchase or billing.
fn payment_path(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path = rest.find('/').map_or("", |i| &rest[i..]).split(['?', '#']).next().unwrap_or("").to_lowercase();
    path.split(|c: char| !c.is_alphanumeric()).any(|w| {
        matches!(w, "pay" | "order" | "orders") || ["checkout", "payment", "purchase", "billing"].iter().any(|p| w.contains(p))
    })
}

/// Remembered per site and method: `https://shop.com POST`.
fn request_subject(args: &Value) -> String {
    let site = origin(&str_field(args, &["url"]).unwrap_or_default());
    if site.is_empty() {
        return site;
    }
    format!("{site} {}", str_field(args, &["method"]).unwrap_or_default().to_uppercase())
}

/// The element's label as ` word word ` (lowercase, single spaces), so phrases match whole words.
fn label_words(args: &Value) -> String {
    let label = ["element", "label", "name", "title"]
        .iter()
        .filter_map(|k| args.get(*k).and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let words: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

fn has_any(words: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| words.contains(&format!(" {p} ")))
}

const PAY: &[&str] = &[
    "pay", "buy", "purchase", "checkout", "donate", "subscribe", "place order", "place your order", "complete purchase",
    "confirm payment", "buy now", "pay now",
];
const SEND: &[&str] = &["send", "post", "publish", "reply", "tweet", "share", "submit comment"];
const SIGNIN: &[&str] = &["login", "signin", "sign in", "log in"];
const MESSAGE_FIELD: &[&str] = &[
    "message", "messages", "comment", "comments", "reply", "post", "tweet", "chat",
];

/// A field where Enter sends what was typed.
fn message_field(args: &Value) -> bool {
    has_any(&label_words(args), MESSAGE_FIELD)
}

/// Clicking a button labelled "Pay" or "Send" is not plain browsing; neither is submitting a form on a new site.
fn classify_click(args: &Value) -> Category {
    let words = label_words(args);
    let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
    if has_any(&words, PAY) {
        Category::Pay
    } else if has_any(&words, SEND) {
        Category::Send
    } else if flag("submits") && flag("new_site") {
        Category::SubmitNewSite
    } else if has_any(&words, SIGNIN) {
        Category::Signin
    } else {
        Category::Browse
    }
}

/// Files from the project go to a site: asked once per site. Anything else (outside, sensitive, none): Send.
fn classify_upload(args: &Value, root: Option<&Path>) -> Category {
    let ps = paths(args);
    if !ps.is_empty() && ps.iter().all(|p| inside(p, root) && !sensitive(p, root)) {
        Category::Upload
    } else {
        Category::Send
    }
}

/// Inside the project (or Kite's own ~/Kite) is a plain read; elsewhere, or a sensitive file, asks.
fn classify_read(args: &Value, root: Option<&Path>) -> Category {
    let mut ps = paths(args);
    // A Glob pattern can be a path of its own.
    if let Some(pat) = field(args, "pattern").and_then(Value::as_str).filter(|p| p.starts_with('/') || p.starts_with('~')) {
        ps.push(pat.to_string());
    }
    let kite = home().join("Kite");
    let ok = |p: &String| !sensitive(p, root) && (inside(p, root) || inside(p, Some(&kite)));
    if ps.iter().all(ok) {
        Category::Read
    } else {
        Category::ReadOutside
    }
}

fn classify_write(args: &Value, root: Option<&Path>) -> Category {
    let ps = paths(args);
    if ps.iter().any(|p| config(p, root)) {
        Category::WriteConfig
    } else if ps.iter().any(|p| kite_own(p, root)) {
        // Memory and skills steer every later chat: changing them by hand asks, even when the project is ~/Kite.
        Category::WriteOutside
    } else if !ps.is_empty() && ps.iter().all(|p| inside(p, root)) {
        Category::WriteInProject
    } else {
        Category::WriteOutside
    }
}

/// `cwd` outside the project or any `env` makes a command more than a plain read.
fn classify_shell(args: &Value, root: Option<&Path>) -> Category {
    let Some(cmd) = command(args) else { return Category::Shell };
    let cwd = str_field(args, &["cwd"]).filter(|d| !d.is_empty());
    let base = match &cwd {
        Some(d) => resolve(d, root),
        None => root.map(Path::to_path_buf),
    };
    let cwd_inside = cwd.as_deref().is_none_or(|d| inside(d, root));
    let has_env = match field(args, "env") {
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        _ => false,
    };
    if destructive(&cmd, root, base.as_deref()) {
        Category::ShellDestructive
    } else if cwd_inside && !has_env && is_read_only(&cmd) && words_inside(&cmd, root, base.as_deref()) {
        Category::Read
    } else {
        Category::Shell
    }
}

// ---------------------------------------------------------------- args

/// Look up a key in args, then in args.rawInput (ACP).
fn field<'a>(args: &'a Value, key: &str) -> Option<&'a Value> {
    args.get(key).or_else(|| args.get("rawInput").and_then(|r| r.get(key)))
}

fn str_field(args: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| field(args, k).and_then(Value::as_str)).map(str::to_string)
}

/// The shell command. Codex may send `["bash", "-lc", "cmd"]` or `/bin/zsh -lc 'cmd'`.
fn command(args: &Value) -> Option<String> {
    let v = field(args, "command").or_else(|| field(args, "cmd"))?;
    if let Some(s) = v.as_str() {
        return Some(unwrap_shell(s).to_string());
    }
    let parts: Vec<&str> = v.as_array()?.iter().filter_map(Value::as_str).collect();
    if parts.len() == 3 && is_shell(parts[0]) && (parts[1] == "-c" || parts[1] == "-lc") {
        return Some(parts[2].to_string());
    }
    Some(parts.join(" "))
}

/// `/bin/zsh -lc 'cmd'` -> `cmd` (single quoted, no quote inside); anything else as is.
fn unwrap_shell(s: &str) -> &str {
    let Some((shell, rest)) = s.split_once(' ') else { return s };
    if !is_shell(shell) {
        return s;
    }
    let Some(quoted) = rest.strip_prefix("-lc ").or_else(|| rest.strip_prefix("-c ")) else { return s };
    if let Some(inner) = quoted.strip_prefix('\'').and_then(|q| q.strip_suffix('\'')) {
        if !inner.contains('\'') {
            return inner;
        }
    }
    // Double quotes: classify the inner command (is_read_only already refuses $( and backticks).
    match quoted.strip_prefix('"').and_then(|q| q.strip_suffix('"')) {
        Some(inner) if !inner.contains('"') => inner,
        _ => s,
    }
}

fn is_shell(program: &str) -> bool {
    matches!(program, "sh" | "bash" | "zsh" | "/bin/sh" | "/bin/bash" | "/bin/zsh" | "/usr/bin/sh" | "/usr/bin/bash" | "/usr/bin/zsh")
}

/// All file paths an action touches.
fn paths(args: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for k in ["file_path", "path", "notebook_path", "abs_path", "filePath", "destination", "new_path"] {
        if let Some(s) = field(args, k).and_then(Value::as_str) {
            out.push(s.to_string());
        }
    }
    if let Some(list) = field(args, "paths").and_then(Value::as_array) {
        out.extend(list.iter().filter_map(Value::as_str).map(str::to_string));
    }
    if let Some(locs) = field(args, "locations").and_then(Value::as_array) {
        out.extend(locs.iter().filter_map(|l| l.get("path").and_then(Value::as_str)).map(str::to_string));
    }
    match field(args, "changes") {
        Some(Value::Array(list)) => {
            out.extend(list.iter().filter_map(|c| c.get("path").and_then(Value::as_str)).map(str::to_string))
        }
        Some(Value::Object(map)) => out.extend(map.keys().cloned()),
        _ => {}
    }
    out.dedup();
    out
}

// ---------------------------------------------------------------- paths

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Absolute path with symlinks resolved: the deepest ancestor that exists goes through
/// fs::canonicalize, the rest is appended. A `..` in the part that does not exist gives None.
/// A relative path is taken from `base`.
fn resolve(p: &str, base: Option<&Path>) -> Option<PathBuf> {
    let p = if p == "~" {
        home()
    } else if let Some(rest) = p.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(p)
    };
    let mut existing = if p.is_absolute() { p } else { base?.join(p) };
    let mut rest = Vec::new();
    while !existing.exists() {
        match existing.components().next_back()? {
            Component::Normal(name) => rest.push(name.to_os_string()),
            Component::CurDir => {}
            _ => return None,
        }
        existing.pop();
    }
    let mut real = std::fs::canonicalize(&existing).ok()?;
    for part in rest.iter().rev() {
        real.push(part);
    }
    Some(real)
}

fn inside(p: &str, root: Option<&Path>) -> bool {
    inside_from(p, root, root)
}

/// `p` (relative to the project) is in Kite's own memory or skills folder.
fn kite_own(p: &str, root: Option<&Path>) -> bool {
    ["memory", "skills"].iter().any(|d| inside_from(p, Some(&home().join("Kite").join(d)), root))
}

/// `p` (relative to `base`) is in `root`.
fn inside_from(p: &str, root: Option<&Path>, base: Option<&Path>) -> bool {
    let Some(root) = root.and_then(|r| resolve(&r.to_string_lossy(), None)) else { return false };
    resolve(p, base).is_some_and(|p| p.starts_with(&root))
}

/// The path as resolved, or as written when it cannot be.
fn real(p: &str, root: Option<&Path>) -> PathBuf {
    resolve(p, root).unwrap_or_else(|| PathBuf::from(p))
}

/// Keys, credentials, browser profiles: reading them always asks and is never remembered.
fn sensitive(p: &str, root: Option<&Path>) -> bool {
    let path = real(p, root);
    let home = real("~", None);
    let has = |name: &str| path.components().any(|c| c.as_os_str() == name);
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let support = home.join("Library/Application Support");
    has(".ssh")
        || has(".aws")
        || has(".gnupg")
        || has("Keychains")
        || path.starts_with(home.join(".config/gh"))
        || name == ".netrc"
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.starts_with(".env")
        || ["Google", "Arc", "Aside", "AskBrowser", "Kite", "BraveSoftware"].iter().any(|b| path.starts_with(support.join(b)))
}

/// Agent, git, editor and shell config, launch agents: a write here can switch approvals off or run
/// code later, so it always asks and is never remembered. Sensitive files count too.
fn config(p: &str, root: Option<&Path>) -> bool {
    let path = real(p, root);
    let dirs = [".claude", ".git", ".codex", ".gemini", ".opencode", ".vscode", "LaunchAgents"];
    let rc = [".mcp.json", ".zshrc", ".zshenv", ".zprofile", ".bashrc", ".bash_profile", ".profile"];
    path.components().any(|c| dirs.iter().any(|d| c.as_os_str() == *d))
        || path.file_name().is_some_and(|n| rc.iter().any(|r| n == *r))
        || sensitive(p, root)
}

// ---------------------------------------------------------------- shell

/// Remove quotes and backslash escapes; operators that are quoted or escaped become `_` so they are
/// not mistaken for real ones. `$(` and backticks stay live inside double quotes, as in the shell.
fn unquote(cmd: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut chars = cmd.chars();
    let literal = |ch: char| if ";|&<>()\n`".contains(ch) { '_' } else { ch };
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some('"') if ch == '\\' => out.extend(chars.next().map(literal)),
            Some('"') if "$()`".contains(ch) => out.push(ch),
            Some(_) => out.push(literal(ch)),
            None if ch == '\\' => out.extend(chars.next().map(literal)),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None => out.push(ch),
        }
    }
    out
}

/// Split on `;`, `&&`, `||`, `|`, `&`, newline, and the parentheses / backticks of subshells and
/// substitutions. Returns (segment, piped into from the previous one).
fn segments(cmd: &str) -> Vec<(String, bool)> {
    let chars: Vec<char> = cmd.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut piped = false;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let next = chars.get(i + 1).copied();
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        // `2>&1` and `&>` are redirects, not separators.
        let is_sep = match ch {
            ';' | '\n' | '|' | '(' | ')' | '`' | '{' | '}' => true,
            '&' => prev != Some('>') && next != Some('>'),
            _ => false,
        };
        if is_sep {
            out.push((cur.trim().to_string(), piped));
            cur.clear();
            piped = ch == '|' && next != Some('|');
            if next == Some(ch) {
                i += 1;
            }
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    out.push((cur.trim().to_string(), piped));
    out.retain(|(s, _)| !s.is_empty());
    out
}

/// Words of a segment with leading `VAR=value` dropped and the program reduced to its basename.
fn words(seg: &str) -> Vec<String> {
    let mut w: Vec<String> = seg.split_whitespace().map(str::to_string).collect();
    while w.first().is_some_and(|x| x.contains('=') && !x.starts_with('-')) {
        w.remove(0);
    }
    if let Some(first) = w.first_mut() {
        // `<(rm` and `$(rm` leave a `<` / `$` behind; the program is what follows.
        let prog = first.trim_start_matches(['<', '>', '$']);
        *first = prog.rsplit('/').next().unwrap_or("").to_string();
    }
    w.retain(|x| !x.is_empty());
    w
}

/// `-r`, `-rf`, `-fR`... or the long form.
fn has_flag(w: &[String], short: char, long: &str) -> bool {
    w.iter().skip(1).any(|x| x == long || (x.starts_with('-') && !x.starts_with("--") && x.contains(short)))
}

fn segment_destructive(w: &[String], piped: bool) -> bool {
    let Some(cmd) = w.first().map(String::as_str) else { return false };
    let sub = w.get(1).map(String::as_str).unwrap_or("");
    match cmd {
        "sudo" | "doas" | "su" | "dd" | "shred" | "truncate" | "shutdown" | "reboot" | "halt" => true,
        c if c.starts_with("mkfs") => true,
        "rm" => has_flag(w, 'r', "--recursive") || has_flag(w, 'R', "--recursive"),
        "chmod" | "chown" | "chgrp" => has_flag(w, 'R', "--recursive"),
        "git" => match sub {
            "push" => w.iter().any(|x| x == "-f" || x.starts_with("--force") || x.starts_with('+')),
            "reset" => w.iter().any(|x| x == "--hard"),
            "clean" => has_flag(w, 'f', "--force"),
            "branch" => w.iter().any(|x| x == "-D"),
            "checkout" | "restore" => w.iter().any(|x| x == "."),
            _ => false,
        },
        "find" => w.iter().any(|x| x == "-delete" || x.starts_with("-exec") || x == "-ok"),
        "xargs" => w.iter().any(|x| x == "rm"),
        "diskutil" => sub.starts_with("erase") || sub == "partitionDisk",
        "crontab" => w.iter().any(|x| x == "-r"),
        "sh" | "bash" | "zsh" | "fish" | "eval" => piped,
        _ => false,
    }
}

/// Targets of `>` / `>>` / `&>` redirects (not `2>&1`).
fn redirect_targets(cmd: &str) -> Vec<String> {
    let chars: Vec<char> = cmd.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '>' {
            i += 1;
            continue;
        }
        i += 1;
        if chars.get(i) == Some(&'>') {
            i += 1;
        }
        if chars.get(i) == Some(&'&') {
            continue;
        }
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        let mut t = String::new();
        while let Some(&c) = chars.get(i) {
            if c.is_whitespace() || ";|&<>()".contains(c) {
                break;
            }
            t.push(c);
            i += 1;
        }
        if !t.is_empty() {
            out.push(t);
        }
    }
    out
}

/// rm -rf, git push --force, sudo, curl | sh, `>` to a path outside the project or into config, ...
pub fn is_destructive(cmd: &str, root: Option<&Path>) -> bool {
    destructive(cmd, root, root)
}

/// The command is checked twice: as the shell parses it, and with every quote and backslash simply
/// removed, so quoting tricks can only make it look more dangerous, never less.
fn destructive(cmd: &str, root: Option<&Path>, base: Option<&Path>) -> bool {
    let plain = unquote(cmd);
    let bare: String = cmd.chars().filter(|c| !"'\"\\".contains(*c)).collect();
    if [&plain, &bare].iter().any(|c| segments(c).iter().any(|(s, piped)| segment_destructive(&words(s), *piped))) {
        return true;
    }
    redirect_targets(&plain)
        .iter()
        .any(|t| !t.starts_with("/dev/") && (!inside_from(t, root, base) || config(t, base)))
}

const READ_ONLY: &[&str] = &[
    "ls", "cat", "pwd", "echo", "head", "tail", "wc", "grep", "rg", "which", "whoami", "date", "file", "stat",
    "du", "df", "find", "git", "uname", "cd", "true",
];
const GIT_READ_ONLY: &[&str] = &["status", "diff", "log", "show", "rev-parse", "ls-files", "blame"];

/// Commands that only look at things. They count as Read so they are never asked (when their paths
/// are in the project, see `words_inside`). Anything the parser here might misread is not read-only:
/// backslashes, `$` (variables, env, substitution), backticks, `<`, `>`, process substitution,
/// newlines, a leading `VAR=` (e.g. GIT_EXTERNAL_DIFF) and flags that run or write something.
pub fn is_read_only(cmd: &str) -> bool {
    if cmd.contains(['\\', '$', '`', '\n', '<', '>']) {
        return false;
    }
    let plain = unquote(cmd);
    let segs = segments(&plain);
    !segs.is_empty()
        && segs.iter().all(|(s, _)| {
            if s.split_whitespace().next().is_some_and(|w| w.contains('=')) {
                return false;
            }
            if let Some(program) = s.split_whitespace().next().filter(|p| p.contains('/')) {
                if !matches!(Path::new(program).parent(), Some(p) if p == Path::new("/bin") || p == Path::new("/usr/bin")) {
                    return false;
                }
            }
            let w = words(s);
            let flag = |names: &[&str]| w.iter().any(|x| names.iter().any(|n| x == n || x.starts_with(&format!("{n}="))));
            match w.first().map(String::as_str) {
                Some("git") => {
                    w.get(1).is_some_and(|s| GIT_READ_ONLY.contains(&s.as_str()))
                        && !flag(&["-c", "--output", "--ext-diff", "--textconv", "--exec", "--upload-pack"])
                }
                Some("find") => !w
                    .iter()
                    .any(|x| x.starts_with("-exec") || x == "-delete" || x == "-ok" || x.starts_with("-fprint") || x == "-fls"),
                Some("rg") => !flag(&["--pre", "--pre-glob"]),
                Some("file") => !flag(&["-C", "--compile"]),
                Some(c) => READ_ONLY.contains(&c),
                None => false,
            }
        })
}

/// Every argument that could be a path stays in the project and is not sensitive.
fn words_inside(cmd: &str, root: Option<&Path>, base: Option<&Path>) -> bool {
    segments(&unquote(cmd)).iter().all(|(s, _)| {
        words(s).iter().skip(1).all(|w| {
            let w = if w.starts_with('-') {
                match w.split_once('=') {
                    Some((_, v)) => v,
                    None => return true,
                }
            } else {
                w.as_str()
            };
            if w.starts_with('~') && w != "~" && !w.starts_with("~/") {
                return false;
            }
            // Kite's own ~/Kite (skills, memory) reads like the project, as in classify_read.
            let kite = home().join("Kite");
            (inside_from(w, root, base) || inside_from(w, Some(&kite), base)) && !sensitive(w, base)
        })
    })
}

// ---------------------------------------------------------------- describe

pub fn describe(a: &Action) -> Card {
    let c = classify(a);
    let tool = tool_name(&a.tool);
    let headline = match c {
        Category::Read => "Read".to_string(),
        Category::ReadOutside if paths(&a.args).iter().any(|p| sensitive(p, a.project_root.as_deref())) => {
            "Read a sensitive file".to_string()
        }
        Category::ReadOutside => "Read files outside the project".to_string(),
        Category::WriteConfig if tool == "boost_save" => "Save a boost (CSS/JS run on a site)".to_string(),
        Category::WriteConfig => "Change agent, git or shell settings".to_string(),
        Category::Script => "Run JavaScript in the page".to_string(),
        Category::WriteInProject if tool == "memory_write" => "Save to memory".to_string(),
        Category::WriteInProject if tool == "project_note_add" => "Save a project note".to_string(),
        Category::WriteInProject => "Change files in the project".to_string(),
        Category::WriteOutside => "Change files outside the project".to_string(),
        Category::Shell if command(&a.args).is_none() => format!("Use tool {tool}"),
        Category::Shell => "Run a command".to_string(),
        Category::ShellDestructive => "Run a destructive command".to_string(),
        Category::Send if tool == "upload" => "Upload files from outside the project".to_string(),
        Category::Send => "Send".to_string(),
        Category::Upload => "Upload files to a site".to_string(),
        Category::SubmitNewSite => "Submit a form on a site you never visited".to_string(),
        Category::Pay if tool == "autofill_card" => format!("Pay with {}?", str_field(&a.args, &["card_name"]).unwrap_or_else(|| "a saved card".into())),
        Category::Pay => "Pay".to_string(),
        Category::Signin if tool == "autofill" => "Fill your saved login".to_string(),
        Category::Signin if tool == "new_password" => "Make a new password and save it".to_string(),
        Category::Signin if tool == "sms_codes" => "Read codes from your text messages".to_string(),
        Category::Signin => "Sign in".to_string(),
        Category::Browse => format!("Browser: {tool}"),
        Category::KiteSettings => match tool {
            "kite_add_provider" => "Add a provider to Kite".to_string(),
            "kite_remove_provider" => "Remove a provider from Kite".to_string(),
            "kite_import_browser" => "Import bookmarks and history".to_string(),
            "kite_set_write_in_project" => "Change Kite's permission for project writes".to_string(),
            _ => "Change Kite settings".to_string(),
        },
        Category::Request => "Send a request with your session".to_string(),
        Category::Tasks => format!("Let {} run tasks in Kite?", a.agent),
        Category::Computer => computer_headline(tool, &a.args),
    };
    if c == Category::Computer {
        let mut rows = vec![("Agent".to_string(), a.agent.clone())];
        let mut push = |label: &str, value: Option<String>| {
            if let Some(v) = value.filter(|v| !v.is_empty()) {
                rows.push((label.to_string(), v));
            }
        };
        let app = str_field(&a.args, &["app"]).unwrap_or_default();
        let bundle = str_field(&a.args, &["bundle_id"]).unwrap_or_default();
        push("App", Some(if bundle.is_empty() { app } else { format!("{app} ({bundle})") }));
        push("Element", str_field(&a.args, &["label"]));
        push("Text", str_field(&a.args, &["text"]));
        push("Keys", str_field(&a.args, &["keys"]));
        push("Menu", field(&a.args, "path").and_then(Value::as_array).map(|p| p.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" › ")));
        if let (Some(x), Some(y)) = (field(&a.args, "x").and_then(Value::as_f64), field(&a.args, "y").and_then(Value::as_f64)) {
            push("Point", Some(format!("{x:.0}, {y:.0} in the window")));
        }
        if let (Some(dx), Some(dy)) = (field(&a.args, "dx").and_then(Value::as_f64), field(&a.args, "dy").and_then(Value::as_f64)) {
            push("Scroll", Some(format!("{dx:.0}, {dy:.0}")));
        }
        return Card { headline, rows };
    }
    if c == Category::KiteSettings || c == Category::Tasks {
        let mut rows = vec![("Agent".to_string(), a.agent.clone()), ("Tool".to_string(), a.tool.clone())];
        for (k, v) in a.args.as_object().into_iter().flatten() {
            rows.push((k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())));
        }
        return Card { headline, rows };
    }
    // A saved login: the site and the username, nothing the agent passed.
    if tool == "autofill_card" {
        let site = origin(&str_field(&a.args, &["url"]).unwrap_or_default());
        let mut rows = vec![("Agent".to_string(), a.agent.clone()), ("Site".to_string(), site)];
        rows.push(("Card".to_string(), str_field(&a.args, &["card_label"]).unwrap_or_else(|| "(no such card)".into())));
        rows.push(("Expires".to_string(), str_field(&a.args, &["card_expires"]).unwrap_or_default()));
        return Card { headline, rows };
    }
    if tool == "new_password" {
        let site = origin(&str_field(&a.args, &["url"]).unwrap_or_default());
        let user = str_field(&a.args, &["username"]).unwrap_or_default();
        let mut rows = vec![("Agent".to_string(), a.agent.clone()), ("Site".to_string(), site), ("Username".to_string(), user)];
        if let Some(profile) = str_field(&a.args, &["profile"]) {
            rows.push(("Profile".to_string(), profile));
        }
        return Card { headline, rows };
    }
    if tool == "sms_codes" {
        let minutes = field(&a.args, "minutes").and_then(Value::as_i64).unwrap_or(10).clamp(1, 30);
        return Card { headline, rows: vec![("Agent".to_string(), a.agent.clone()), ("From the last".to_string(), format!("{minutes} minutes"))] };
    }
    if tool == "autofill" {
        let mut rows = vec![("Agent".to_string(), a.agent.clone()), ("Site".to_string(), origin(&str_field(&a.args, &["url"]).unwrap_or_default()))];
        rows.push(("Username".to_string(), a.args["username"].as_str().unwrap_or("(choose in tab)").to_string()));
        if let Some(profile) = str_field(&a.args, &["profile"]) {
            rows.push(("Profile".to_string(), profile));
        }
        return Card { headline, rows };
    }
    let mut rows = vec![("Agent".to_string(), a.agent.clone()), ("Tool".to_string(), a.tool.clone())];
    let mut push = |label: &str, value: Option<String>| {
        if let Some(v) = value {
            rows.push((label.to_string(), v));
        }
    };
    if matches!(c, Category::ReadOutside | Category::WriteInProject | Category::WriteOutside | Category::WriteConfig) || tool == "upload" {
        for p in paths(&a.args) {
            push("Path", Some(p));
        }
    }
    push("Command", command(&a.args));
    push("Cwd", str_field(&a.args, &["cwd"]).filter(|d| !d.is_empty()));
    if c == Category::Script {
        push("Script", str_field(&a.args, &["expression", "script"]));
    }
    if saved_login_page(a) {
        push("Saved password", Some("A password saved in Kite may be on this page".to_string()));
    }
    push("URL", str_field(&a.args, &["url"]));
    if tool == "request" {
        push("Method", str_field(&a.args, &["method"]));
        push("Body", field(&a.args, "body").map(|b| b.as_str().map(str::to_string).unwrap_or_else(|| b.to_string())));
    }
    if tool == "boost_save" {
        push("Site", str_field(&a.args, &["host"]));
        push("CSS", str_field(&a.args, &["css"]).filter(|s| !s.is_empty()));
        push("JS", str_field(&a.args, &["js"]).filter(|s| !s.is_empty()));
    }
    push("Element", str_field(&a.args, &["element", "label", "name", "title", "ref"]));
    push("Text", str_field(&a.args, &["text", "value"]));
    push("To", str_field(&a.args, &["to", "recipient"]));
    let amount = field(&a.args, "amount").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
    push("Amount", amount);
    push("Currency", str_field(&a.args, &["currency"]));
    push("Folder", a.project_root.as_ref().map(|p| p.display().to_string()));
    Card { headline, rows }
}

/// "Press “Send” in Mail", "Type in TextEdit", ...
fn computer_headline(tool: &str, args: &Value) -> String {
    let app = str_field(args, &["app"]).unwrap_or_else(|| "an app".into());
    let label = str_field(args, &["label"]).filter(|l| !l.is_empty());
    let on = |verb: &str| match &label {
        Some(l) => format!("{verb} \u{201c}{l}\u{201d} in {app}"),
        None => format!("{verb} in {app}"),
    };
    match tool {
        "computer_snapshot" => format!("Read what {app} shows"),
        "computer_screenshot" => format!("Take a screenshot of {app}"),
        "computer_press" => on("Press"),
        "computer_type" => format!("Type in {app}"),
        "computer_key" => format!("Press keys in {app}"),
        "computer_scroll" => format!("Scroll in {app}"),
        "computer_click" => on("Click"),
        "computer_menu" => format!("Use a menu of {app}"),
        "computer_open_app" => format!("Open {app}"),
        _ => format!("Control {app}"),
    }
}
