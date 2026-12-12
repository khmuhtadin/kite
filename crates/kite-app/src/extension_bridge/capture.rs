//! The exact authorized document. A browser replacement (even at the same URL) invalidates its grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Page {
    pub tab: u64,
    pub browser: i32,
    pub profile: String,
    pub url: String,
}

impl Page {
    pub fn eligible(&self, profile: &str, same_context: bool, private: bool, verifying: bool) -> bool {
        !profile.is_empty() && self.profile == profile && same_context && !private && !verifying
            && (self.url.starts_with("https://") || self.url.starts_with("http://"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Page {
        Page { tab: 12, browser: 40, profile: "work".into(), url: "https://fixture.invalid/page".into() }
    }

    #[test]
    fn capture_requires_a_valid_matching_non_private_profile() {
        let p = page();
        assert!(p.eligible("work", true, false, false));
        assert!(!p.eligible("personal", true, false, false));
        assert!(!p.eligible("work", false, false, false));
        assert!(!p.eligible("work", true, true, false));
        assert!(!p.eligible("work", true, false, true));
        for url in ["about:blank", "chrome-extension://fixture", "file:///fixture"] {
            assert!(!Page { url: url.into(), ..page() }.eligible("work", true, false, false));
        }
    }

    #[test]
    fn the_same_url_does_not_authorize_a_new_browser_or_a_different_tab() {
        assert_ne!(page(), Page { browser: 41, ..page() });
        assert_ne!(page(), Page { tab: 13, ..page() });
        assert_ne!(page(), Page { url: "https://fixture.invalid/new".into(), ..page() });
    }
}
