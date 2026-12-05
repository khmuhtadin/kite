//! kite-perm: classify agent actions and decide allow / ask / deny. See INTERFACES.md.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category { Read, WriteInProject, WriteOutside, Shell, ShellDestructive, Send, Pay, Signin, Browse }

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope { Once, Session, Project }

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
    /// Default for writes inside the project: Allow, or Ask if the user wants to be asked.
    pub write_in_project: Decision,
    /// Project-scoped rules, saved to rules.json.
    pub rules: Vec<Rule>,
    /// Session-scoped rules, never saved.
    #[serde(skip)]
    pub session: Vec<Rule>,
}

impl Default for Policy {
    fn default() -> Self {
        Policy { write_in_project: Decision::Allow, rules: Vec::new(), session: Vec::new() }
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
        if c == Category::Read {
            return (c, Decision::Allow);
        }
        if c == Category::Pay {
            return (c, Decision::Ask);
        }
        let s = subject(a, c);
        let rule = self.session.iter().chain(self.rules.iter()).find(|r| r.category == c && r.subject == s);
        if let Some(r) = rule {
            return (c, if r.allow { Decision::Allow } else { Decision::Deny });
        }
        let d = match c {
            Category::WriteInProject => self.write_in_project,
            Category::Browse => Decision::Allow,
            _ => Decision::Ask,
        };
        (c, d)
    }

    /// Remember the user's answer. Once remembers nothing. Pay and Read are never remembered.
    pub fn remember(&mut self, a: &Action, allow: bool, scope: Scope) {
        let c = classify(a);
        if c == Category::Pay || c == Category::Read {
            return;
        }
        let rule = Rule { category: c, subject: subject(a, c), allow };
        let list = match scope {
            Scope::Once => return,
            Scope::Session => &mut self.session,
            Scope::Project => &mut self.rules,
        };
        list.retain(|r| !(r.category == rule.category && r.subject == rule.subject));
        list.push(rule);
    }
}

/// The exact thing a remembered rule matches on.
fn subject(a: &Action, c: Category) -> String {
    match c {
        Category::Shell | Category::ShellDestructive => command(&a.args).unwrap_or_default(),
        Category::WriteInProject | Category::WriteOutside => paths(&a.args).join("\n"),
        _ => format!("{} {}", tool_name(&a.tool), target(&a.args).unwrap_or_default()),
    }
}

// ---------------------------------------------------------------- classify

const BROWSER_READ: &[&str] = &["tabs", "snapshot", "text", "screenshot", "wait"];
const BROWSER_ACT: &[&str] = &[
    "open", "navigate", "type", "fill", "select", "scroll", "hover", "eval", "close", "back", "forward", "download",
];

/// `mcp__kite__click` -> `click`.
fn tool_name(tool: &str) -> &str {
    tool.strip_prefix("mcp__kite__").unwrap_or(tool)
}

pub fn classify(a: &Action) -> Category {
    let root = a.project_root.as_deref();
    let tool = tool_name(&a.tool);
    match tool {
        // Claude Code
        "Read" | "Glob" | "Grep" | "LS" | "WebFetch" | "WebSearch" | "TodoWrite" | "Task" | "BashOutput" | "Skill" => {
            Category::Read
        }
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => classify_write(&a.args, root),
        "Bash" => classify_shell(&a.args, root),
        // Codex
        "commandExecution" => classify_shell(&a.args, root),
        "fileChange" => classify_write(&a.args, root),
        // ACP kinds
        "read" | "search" | "think" | "fetch" => Category::Read,
        "edit" | "delete" | "move" => classify_write(&a.args, root),
        "execute" => classify_shell(&a.args, root),
        // Kite's own tools
        "read_file" | "list" | "grep" => Category::Read,
        "write_file" | "edit_file" => classify_write(&a.args, root),
        "bash" => classify_shell(&a.args, root),
        "send" | "upload" => Category::Send,
        "pay" => Category::Pay,
        // Kite's memory (kite.db): reading it is a read; a note is a local write like one in the project.
        "memory_search" => Category::Read,
        "memory_write" => Category::WriteInProject,
        "sign_in" | "signin" => Category::Signin,
        // Browser tools from kite-mcp
        "click" | "press" => classify_click(&a.args),
        t if BROWSER_READ.contains(&t) => Category::Read,
        t if BROWSER_ACT.contains(&t) => Category::Browse,
        _ => match a.args.get("kind").and_then(Value::as_str) {
            // ACP tool call whose tool is a title and whose kind is in args.
            Some(k) if k != tool => classify(&Action { tool: k.to_string(), ..a.clone() }),
            _ => Category::Shell,
        },
    }
}

/// Clicking a button labelled "Pay" or "Send" is not plain browsing.
fn classify_click(args: &Value) -> Category {
    let label = ["element", "label", "name", "title"]
        .iter()
        .filter_map(|k| args.get(*k).and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let words: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if has(&["pay", "buy", "purchase", "checkout", "donate", "subscribe"]) || label.contains("place order") {
        Category::Pay
    } else if has(&["send", "post", "publish", "tweet", "reply"]) {
        Category::Send
    } else if has(&["login", "signin"]) || label.contains("sign in") || label.contains("log in") {
        Category::Signin
    } else {
        Category::Browse
    }
}

fn classify_write(args: &Value, root: Option<&Path>) -> Category {
    let ps = paths(args);
    if !ps.is_empty() && ps.iter().all(|p| inside(p, root)) {
        Category::WriteInProject
    } else {
        Category::WriteOutside
    }
}

fn classify_shell(args: &Value, root: Option<&Path>) -> Category {
    let Some(cmd) = command(args) else { return Category::Shell };
    if is_destructive(&cmd, root) {
        Category::ShellDestructive
    } else if is_read_only(&cmd) {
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
    if parts.len() == 3 && (parts[1] == "-c" || parts[1] == "-lc") {
        return Some(parts[2].to_string());
    }
    Some(parts.join(" "))
}

/// `/bin/zsh -lc 'cmd'` -> `cmd` (single quoted, no quote inside); anything else as is.
fn unwrap_shell(s: &str) -> &str {
    let Some((shell, rest)) = s.split_once(' ') else { return s };
    let shell_name = shell.rsplit('/').next().unwrap_or(shell);
    if !matches!(shell_name, "sh" | "bash" | "zsh") {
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

/// All file paths an action touches.
fn paths(args: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for k in ["file_path", "path", "notebook_path", "abs_path", "filePath", "destination", "new_path"] {
        if let Some(s) = field(args, k).and_then(Value::as_str) {
            out.push(s.to_string());
        }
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

/// URL or element label, whichever the action has.
fn target(args: &Value) -> Option<String> {
    str_field(args, &["url", "element", "label", "name", "title", "ref", "to"])
}

// ---------------------------------------------------------------- paths

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Lexical cleanup: drop `.`, apply `..`.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Absolute, normalized path with symlinks resolved on the part that exists.
fn resolve(p: &str, root: Option<&Path>) -> Option<PathBuf> {
    let p = if p == "~" {
        home()
    } else if let Some(rest) = p.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(p)
    };
    let abs = if p.is_absolute() { p } else { root?.join(p) };
    let abs = normalize(&abs);
    let mut existing = abs.clone();
    let mut rest = Vec::new();
    while !existing.exists() {
        rest.push(existing.file_name()?.to_os_string());
        existing.pop();
    }
    let mut real = std::fs::canonicalize(&existing).ok()?;
    for part in rest.iter().rev() {
        real.push(part);
    }
    Some(real)
}

fn inside(p: &str, root: Option<&Path>) -> bool {
    let Some(root) = root.and_then(|r| resolve(&r.to_string_lossy(), None)) else { return false };
    resolve(p, Some(&root)).is_some_and(|p| p.starts_with(&root))
}

// ---------------------------------------------------------------- shell

/// Remove quotes; operators inside quotes become `_` so they are not mistaken for real ones.
fn unquote(cmd: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    for ch in cmd.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) if ";|&<>\n".contains(ch) => out.push('_'),
            Some(_) => out.push(ch),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None => out.push(ch),
        }
    }
    out
}

/// Split on `;`, `&&`, `||`, `|`, `&`, newline. Returns (segment, piped into from the previous one).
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
            ';' | '\n' | '|' => true,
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
        *first = first.rsplit('/').next().unwrap_or("").to_string();
    }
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
            if c.is_whitespace() || ";|&<>".contains(c) {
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

/// rm -rf, git push --force, sudo, curl | sh, `>` to a path outside the project, ...
pub fn is_destructive(cmd: &str, root: Option<&Path>) -> bool {
    let plain = unquote(cmd);
    if segments(&plain).iter().any(|(s, piped)| segment_destructive(&words(s), *piped)) {
        return true;
    }
    redirect_targets(&plain).iter().any(|t| !t.starts_with("/dev/") && !inside(t, root))
}

const READ_ONLY: &[&str] = &[
    "ls", "cat", "pwd", "echo", "head", "tail", "wc", "grep", "rg", "which", "whoami", "date", "file", "stat",
    "du", "df", "tree", "find", "git", "uname", "cd", "true",
];
const GIT_READ_ONLY: &[&str] = &["status", "diff", "log", "show", "rev-parse", "ls-files", "blame"];

/// Commands that only look at things. They count as Read so they are never asked.
pub fn is_read_only(cmd: &str) -> bool {
    if cmd.contains("$(") || cmd.contains('`') {
        return false;
    }
    let plain = unquote(cmd);
    if plain.contains('>') {
        return false;
    }
    let segs = segments(&plain);
    !segs.is_empty()
        && segs.iter().all(|(s, _)| {
            let w = words(s);
            match w.first().map(String::as_str) {
                Some("git") => w.get(1).is_some_and(|s| GIT_READ_ONLY.contains(&s.as_str())),
                Some("find") => !w.iter().any(|x| x.starts_with("-exec") || x == "-delete" || x == "-ok" || x.starts_with("-fprint")),
                // sed only reads with -n and no in-place edit.
                Some("sed") => w.iter().any(|x| x == "-n") && !w.iter().any(|x| x.starts_with("-i") || x.starts_with("--in-place")),
                Some(c) => READ_ONLY.contains(&c),
                None => false,
            }
        })
}

// ---------------------------------------------------------------- describe

pub fn describe(a: &Action) -> Card {
    let c = classify(a);
    let tool = tool_name(&a.tool);
    let headline = match c {
        Category::Read => "Read".to_string(),
        Category::WriteInProject if tool == "memory_write" => "Save to memory".to_string(),
        Category::WriteInProject => "Change files in the project".to_string(),
        Category::WriteOutside => "Change files outside the project".to_string(),
        Category::Shell if command(&a.args).is_none() => format!("Use tool {tool}"),
        Category::Shell => "Run a command".to_string(),
        Category::ShellDestructive => "Run a destructive command".to_string(),
        Category::Send => "Send".to_string(),
        Category::Pay => "Pay".to_string(),
        Category::Signin => "Sign in".to_string(),
        Category::Browse => format!("Browser: {tool}"),
    };
    let mut rows = vec![("Agent".to_string(), a.agent.clone()), ("Tool".to_string(), a.tool.clone())];
    let mut push = |label: &str, value: Option<String>| {
        if let Some(v) = value {
            rows.push((label.to_string(), v));
        }
    };
    if matches!(c, Category::WriteInProject | Category::WriteOutside) {
        for p in paths(&a.args) {
            push("Path", Some(p));
        }
    }
    push("Command", command(&a.args));
    push("URL", str_field(&a.args, &["url"]));
    push("Element", str_field(&a.args, &["element", "label", "name", "title", "ref"]));
    push("Text", str_field(&a.args, &["text", "value"]));
    push("To", str_field(&a.args, &["to", "recipient"]));
    let amount = field(&a.args, "amount").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()));
    push("Amount", amount);
    push("Currency", str_field(&a.args, &["currency"]));
    push("Folder", a.project_root.as_ref().map(|p| p.display().to_string()));
    Card { headline, rows }
}
