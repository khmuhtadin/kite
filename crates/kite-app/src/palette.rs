//! The search palette (⇧⌘A, ⌘K): `palette_search {q}` → `kite.palette`, open tabs, recently closed tabs,
//! chats, bookmarks and history matching the query, best first; `reopen_closed`; `open_palette` (a new
//! `kite.open_palette` number asks the UI to open it). Kite's own commands are matched in Luau.
use crate::{agent_runner, store_glue, tabs};
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicU64, Ordering};
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &["open_palette", "reopen_closed", "palette_search"];

static OPENED: AtomicU64 = AtomicU64::new(0);

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| {
            let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
            invoke(name, &arg);
        });
    }
}

pub fn invoke(name: &str, arg: &Json) {
    match name {
        "open_palette" => {
            let n = OPENED.fetch_add(1, Ordering::Relaxed) + 1;
            agent_runner::set_shared("kite.open_palette", json!(n));
        }
        "reopen_closed" => {
            let index = arg.as_u64().map(|i| i as usize);
            tabs::with(|t| t.reopen_closed(index));
        }
        "palette_search" => {
            let q = arg["q"].as_str().unwrap_or_default().to_string();
            agent_runner::set_shared("kite.palette", search(&q));
        }
        _ => unreachable!("not a palette action: {name}"),
    }
}

/// How well `q` matches a title and url (None: some word of `q` is in neither). Every word counts: the
/// title starting with it is best, then the host, then a word of the title, then anywhere in either.
pub fn score(q: &str, title: &str, url: &str) -> Option<u32> {
    let title = title.to_lowercase();
    let url = url.to_lowercase();
    let rest = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").trim_start_matches("www.");
    let mut total = 0;
    for word in q.to_lowercase().split_whitespace() {
        total += if title.starts_with(word) {
            40
        } else if host.starts_with(word) {
            30
        } else if title.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word)) {
            20
        } else if title.contains(word) || rest.contains(word) {
            5
        } else {
            return None;
        };
    }
    Some(total)
}

/// The items matching `q`, best first (ties keep their order), at most `limit`.
pub fn rank<T>(q: &str, items: Vec<T>, key: impl Fn(&T) -> (&str, &str), limit: usize) -> Vec<T> {
    let mut scored: Vec<(u32, T)> = items
        .into_iter()
        .filter_map(|item| {
            let (title, url) = key(&item);
            score(q, title, url).map(|s| (s, item))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, item)| item).collect()
}

/// `kite.palette` for `q`. Empty: other open tabs (most recent first), recently closed, recent chats.
/// At most 300 characters: a row shows one line (a data: URL can be megabytes, too long to lay out).
fn short(s: &str) -> String {
    s.chars().take(300).collect()
}

fn search(q: &str) -> Json {
    let empty = q.trim().is_empty();
    let snapshot = tabs::SNAPSHOT.lock().unwrap().clone();
    let (mru, closed) = tabs::with(|t| (t.model.mru.clone(), t.closed.clone())).unwrap_or_default();
    let mut open: Vec<_> = snapshot.iter().filter(|t| !t.active && t.url != tabs::NEW_TAB_URL).collect();
    open.sort_by_key(|t| mru.iter().position(|&id| id == t.id).unwrap_or(usize::MAX));
    let open = rank(q, open, |t| (t.title.as_str(), t.url.as_str()), if empty { 4 } else { 6 });
    let closed: Vec<(usize, _)> = closed.into_iter().enumerate().collect();
    let closed = rank(q, closed, |(_, c)| (c.title.as_str(), c.url.as_str()), if empty { 4 } else { 5 });
    let chats = store_glue::with(|s| s.list_chats()).unwrap_or_default();
    let chats: Vec<_> = chats.into_iter().filter(|c| c.parent_id.is_none()).collect();
    let chats = rank(q, chats, |c| (c.title.as_str(), ""), if empty { 3 } else { 5 });
    let open_urls: Vec<&str> = snapshot.iter().map(|t| t.url.as_str()).collect();
    let (mut bookmarks, mut history) = (Vec::new(), Vec::new());
    if !empty {
        let marks = store_glue::with(|s| s.search_bookmarks(q, 20)).unwrap_or_default();
        let marks: Vec<_> = marks.into_iter().filter(|b| !open_urls.contains(&b.url.as_str())).collect();
        bookmarks = rank(q, marks, |b| (b.title.as_str(), b.url.as_str()), 4);
        let visits = store_glue::with(|s| s.search_history(q, 40)).unwrap_or_default();
        let visits: Vec<_> = visits
            .into_iter()
            .filter(|v| !open_urls.contains(&v.url.as_str()) && !bookmarks.iter().any(|b| b.url == v.url))
            .collect();
        history = rank(q, visits, |v| (v.title.as_str(), v.url.as_str()), 6);
    }
    let page = |title: &str, url: &str| json!({"title": short(if title.is_empty() { url } else { title }), "url": short(url)});
    json!({
        "q": q,
        "tabs": open.iter().map(|t| json!({"id": t.id, "title": short(&t.title), "url": short(&t.url)})).collect::<Vec<_>>(),
        "closed": closed.iter().map(|(i, c)| json!({"index": i, "title": short(if c.title.is_empty() { &c.url } else { &c.title }), "url": short(&c.url), "closed": c.closed})).collect::<Vec<_>>(),
        "chats": chats.iter().map(|c| json!({"id": c.id, "title": c.title, "agent": c.agent, "updated": c.created_at})).collect::<Vec<_>>(),
        "bookmarks": bookmarks.iter().map(|b| page(&b.title, &b.url)).collect::<Vec<_>>(),
        "history": history.iter().map(|v| page(&v.title, &v.url)).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_match() {
        assert!(score("rust doc", "Rust Documentation", "https://doc.rust-lang.org/").is_some());
        assert_eq!(score("rust python", "Rust Documentation", "https://doc.rust-lang.org/"), None);
        assert_eq!(score("", "Anything", "https://a.com/"), Some(0));
    }

    #[test]
    fn title_start_beats_host_beats_word_beats_anywhere() {
        let title_start = score("git", "GitHub", "https://example.com/").unwrap();
        let host = score("git", "Code hosting", "https://www.github.com/").unwrap();
        let word = score("git", "Learn Git branching", "https://example.com/").unwrap();
        let anywhere = score("git", "Digital", "https://example.com/").unwrap();
        assert!(title_start > host && host > word && word > anywhere, "{title_start} {host} {word} {anywhere}");
    }

    #[test]
    fn rank_orders_best_first_keeps_ties_and_limits() {
        let items = vec![
            ("Digital garden", "https://a.com/"),
            ("GitHub", "https://github.com/"),
            ("Git book", "https://git-scm.com/book"),
            ("Weather", "https://weather.com/"),
        ];
        let ranked = rank("git", items.clone(), |(t, u)| (*t, *u), 10);
        assert_eq!(ranked.iter().map(|(t, _)| *t).collect::<Vec<_>>(), vec!["GitHub", "Git book", "Digital garden"]);
        assert_eq!(rank("git", items.clone(), |(t, u)| (*t, *u), 1).len(), 1);
        // An empty query keeps everything, in order.
        assert_eq!(rank("", items, |(t, u)| (*t, *u), 10)[3].0, "Weather");
    }
}
