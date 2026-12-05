//! Recently closed tabs (`kite.closed`): the newest 25, newest first, kept in the saved session. Pure; tabs.rs
//! records a tab as it closes and reopens one with `reopen_closed`.
use serde::{Deserialize, Serialize};

pub const MAX: usize = 25;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Closed {
    pub url: String,
    pub title: String,
    pub profile: String,
    /// Unix seconds.
    pub closed: u64,
}

/// Put `c` first (an older entry with its url goes), keep `MAX`. New-tab pages are not worth reopening.
pub fn push(list: &mut Vec<Closed>, c: Closed) {
    if c.url.is_empty() || c.url == crate::tabs::NEW_TAB_URL {
        return;
    }
    list.retain(|x| x.url != c.url);
    list.insert(0, c);
    list.truncate(MAX);
}

/// Take the entry at `index` (None: the newest) out of the list.
pub fn take(list: &mut Vec<Closed>, index: Option<usize>) -> Option<Closed> {
    let i = index.unwrap_or(0);
    (i < list.len()).then(|| list.remove(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str, at: u64) -> Closed {
        Closed { url: url.into(), title: url.into(), profile: "default".into(), closed: at }
    }

    #[test]
    fn newest_first_without_repeats_and_capped() {
        let mut list = Vec::new();
        push(&mut list, tab("https://a.com/", 1));
        push(&mut list, tab("https://b.com/", 2));
        push(&mut list, tab("https://a.com/", 3));
        assert_eq!(list.iter().map(|c| c.closed).collect::<Vec<_>>(), vec![3, 2]);
        push(&mut list, tab(crate::tabs::NEW_TAB_URL, 4));
        assert_eq!(list.len(), 2);
        for i in 0..40 {
            push(&mut list, tab(&format!("https://{i}.com/"), 10 + i));
        }
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0].url, "https://39.com/");
    }

    #[test]
    fn take_by_index_or_newest() {
        let mut list = vec![tab("https://a.com/", 2), tab("https://b.com/", 1)];
        assert_eq!(take(&mut list, Some(1)).unwrap().url, "https://b.com/");
        assert_eq!(take(&mut list, Some(5)), None);
        assert_eq!(take(&mut list, None).unwrap().url, "https://a.com/");
        assert_eq!(take(&mut list, None), None);
    }
}
