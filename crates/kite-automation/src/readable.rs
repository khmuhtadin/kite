//! Readable text of a page, Readability-style but simple: the main content (from the first `<article>` to the
//! last `</article>`, else `<main>`, else `<body>`), without navigation, header, footer, asides, forms and scripts.
//! One block per line, capped at `MAX_READABLE` characters. Also the page's selection, and the selection popup
//! (`SELECTION_JS`, run in an isolated world; it calls the `SELECTION_BINDING` binding).
use crate::Page;
use anyhow::Context;
use serde_json::json;

pub const MAX_READABLE: usize = 12_000;
/// The isolated world the selection popup runs in, and the binding it calls with `{kind, text}` JSON.
pub const SELECTION_WORLD: &str = "kite";
pub const SELECTION_BINDING: &str = "kiteSelection";
pub const SELECTION_JS: &str = include_str!("selection.js");

/// `Page::capture`: null when a secret field is focused or filled, else {title, url, html}.
const CAPTURE_JS: &str = r#"(() => {
  const secret = el => el && el.tagName === 'INPUT' && (el.type === 'password' || /^cc-|one-time-code/.test(el.autocomplete || ''));
  const exposed = d => {
    let a = d.activeElement;
    while (a && a.shadowRoot && a.shadowRoot.activeElement) a = a.shadowRoot.activeElement;
    return secret(a) || [...d.querySelectorAll('input')].some(el => secret(el) && el.value);
  };
  if (exposed(document)) return null;
  for (const f of document.querySelectorAll('iframe')) {
    try { if (f.contentDocument && exposed(f.contentDocument)) return null; } catch (e) {}
  }
  return {title: document.title, url: location.href, html: document.documentElement ? document.documentElement.outerHTML : ''};
})()"#;

pub struct Readable {
    pub title: String,
    pub url: String,
    pub text: String,
    pub selection: String,
}

/// Skipped with everything inside.
const SKIP: &[&str] =
    &["script", "style", "noscript", "svg", "template", "head", "nav", "header", "footer", "aside", "form", "iframe", "button", "select"];

const BLOCK: &[&str] = &[
    "p", "div", "br", "li", "ul", "ol", "tr", "td", "th", "table", "h1", "h2", "h3", "h4", "h5", "h6", "section",
    "article", "main", "blockquote", "pre", "hr", "dt", "dd", "figure", "figcaption",
];

/// The main content of an HTML document as text.
pub fn readable_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let part = main_part(&lower);
    let text = blocks(&html[part.0..part.1], &lower[part.0..part.1]);
    cap(&text, MAX_READABLE)
}

/// Byte range of the main content.
fn main_part(lower: &str) -> (usize, usize) {
    for tag in ["article", "main", "body"] {
        if let Some(start) = find_open(lower, tag, 0) {
            let end = lower.rfind(&format!("</{tag}")).filter(|e| *e > start).unwrap_or(lower.len());
            return (start, end);
        }
    }
    (0, lower.len())
}

/// The next `<tag` (followed by space, `>` or `/`) at or after `from`.
fn find_open(lower: &str, tag: &str, from: usize) -> Option<usize> {
    let pat = format!("<{tag}");
    let mut i = from;
    while let Some(p) = lower[i..].find(&pat) {
        let at = i + p;
        match lower.as_bytes().get(at + pat.len()) {
            Some(b'>' | b'/' | b' ' | b'\n' | b'\t' | b'\r') => return Some(at),
            _ => i = at + pat.len(),
        }
    }
    None
}

/// Where the element opened just before `from` ends: after its matching `</tag`, nested ones counted.
fn skip_element(lower: &str, tag: &str, from: usize) -> usize {
    let close = format!("</{tag}");
    let mut depth = 1;
    let mut i = from;
    loop {
        let Some(c) = lower[i..].find(&close).map(|p| i + p) else { return lower.len() };
        match find_open(lower, tag, i).filter(|o| *o < c) {
            Some(o) => {
                depth += 1;
                i = o + 1;
            }
            None => {
                depth -= 1;
                i = c + close.len();
                if depth == 0 {
                    return lower[i..].find('>').map_or(lower.len(), |p| i + p + 1);
                }
            }
        }
    }
}

fn blocks(html: &str, lower: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while let Some(off) = html[i..].find('<') {
        out.push_str(&html[i..i + off]);
        let start = i + off;
        if lower[start..].starts_with("<!--") {
            i = lower[start..].find("-->").map_or(html.len(), |j| start + j + 3);
            continue;
        }
        let Some(end) = html[start..].find('>').map(|j| start + j + 1) else {
            i = html.len();
            break;
        };
        let tag = &lower[start + 1..end - 1];
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        i = end;
        if !tag.starts_with('/') && !tag.ends_with('/') && SKIP.contains(&name.as_str()) {
            i = skip_element(lower, &name, end);
        } else if BLOCK.contains(&name.as_str()) {
            out.push('\n');
        } else {
            out.push(' ');
        }
    }
    out.push_str(&html[i..]);
    decode(&out)
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let entity = rest.find(';').filter(|e| *e <= 10).map(|e| &rest[1..e]);
        let ch = entity.and_then(|e| match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "copy" => Some('©'),
            _ => {
                let n = e.strip_prefix("#x").or(e.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16));
                let n = n.or(e.strip_prefix('#').map(|d| d.parse()));
                n.and_then(Result::ok).and_then(char::from_u32)
            }
        });
        match (entity, ch) {
            (Some(e), Some(c)) => {
                out.push(c);
                rest = &rest[e.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// At most `max` characters, marked when cut.
pub fn cap(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}\n… (cut)", &s[..i]),
        None => s.to_string(),
    }
}

impl Page<'_> {
    /// The page's title, url, readable text and selected text.
    pub fn readable(&self) -> anyhow::Result<Readable> {
        let v = self.eval(
            "({title: document.title, url: location.href, selection: String(getSelection()), \
              html: document.documentElement ? document.documentElement.outerHTML : ''})",
        )?;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Ok(Readable { title: s("title"), url: s("url"), text: readable_text(&s("html")), selection: s("selection").trim().to_string() })
    }

    /// What context awareness keeps of the page: title, url and readable text. None while a password, card or
    /// one-time-code field is focused or filled (in the page or a same-origin frame): nothing of it is read then.
    pub fn capture(&self) -> anyhow::Result<Option<Readable>> {
        let v = self.eval(CAPTURE_JS)?;
        if v.is_null() {
            return Ok(None);
        }
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Ok(Some(Readable { title: s("title"), url: s("url"), text: readable_text(&s("html")), selection: String::new() }))
    }

    /// The selection popup in the main frame's isolated world `SELECTION_WORLD`: selecting text shows Summarize and
    /// Translate; a click calls `SELECTION_BINDING` (CDP `Runtime.bindingCalled`, payload `{kind, text}`). Page
    /// scripts can't see or call either. Again after each load. The binding only lands in a world made while the
    /// Runtime domain is on; Runtime goes off again after, so console messages don't stream to the client.
    pub fn install_selection_popup(&self) -> anyhow::Result<()> {
        let _on = crate::RUNTIME_ON.lock().unwrap_or_else(|e| e.into_inner());
        self.cdp.send("Runtime.enable", json!({}))?;
        let installed = self.selection_world();
        self.cdp.send("Runtime.disable", json!({}))?;
        installed
    }

    fn selection_world(&self) -> anyhow::Result<()> {
        self.cdp.send("Runtime.addBinding", json!({"name": SELECTION_BINDING, "executionContextName": SELECTION_WORLD}))?;
        let tree = self.cdp.send("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().context("no main frame")?;
        let world = self.cdp.send("Page.createIsolatedWorld", json!({"frameId": frame, "worldName": SELECTION_WORLD}))?;
        let context = world["executionContextId"].as_i64().context("no isolated world")?;
        self.cdp.send("Runtime.evaluate", json!({"expression": SELECTION_JS, "contextId": context}))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn article_without_chrome() {
        let text = readable_text(include_str!("../tests/fixtures/article.html"));
        assert_eq!(
            text,
            "Kites over Lisbon\nEvery spring the hills of Alfama fill with kites & their makers.\n\
             A good kite needs a light frame — bamboo works best.\nKeep the line short in strong wind.\nLong tail\nTwo bridles"
        );
    }

    #[test]
    fn main_then_body() {
        assert_eq!(readable_text("<body><nav>Menu</nav><main><p>Hi</p></main><footer>(c)</footer></body>"), "Hi");
        assert_eq!(readable_text("<body><header><nav>a</nav>Site</header><p>One</p><p>Two</p></body>"), "One\nTwo");
        assert_eq!(readable_text("plain &lt;text&gt; &#8212; &#x41;"), "plain <text> — A");
        // Nested skipped elements end at their own close, and a <mainframe> is not <main>.
        assert_eq!(readable_text("<body><aside>a<aside>b</aside>c</aside><mainframe>Keep</mainframe></body>"), "Keep");
    }

    #[test]
    fn capped() {
        let long = format!("<p>{}</p>", "word ".repeat(5000));
        let text = readable_text(&long);
        assert!(text.ends_with("… (cut)"));
        assert_eq!(text.chars().count(), MAX_READABLE + "\n… (cut)".chars().count());
    }
}
