//! Rich answers: TeX spans in assistant markdown, and kite-mcp's `Panel` (the `show` and
//! `automation_propose` tools) on the open chat.
use crate::{agent_runner, automations, main_thread};
use serde_json::{json, Value as Json};

/// TeX spans in markdown: `$…$` (inline, one line) and `$$…$$` (display). Each is `{start, stop, display}`,
/// 1-based inclusive byte indexes with the delimiters (`string.sub(text, start, stop)` in Luau). Code spans,
/// code fences and `\$` are skipped; `$5 and $10` is not math (an opening `$` takes no space after it, a
/// closing one no space before it and no digit after it).
pub fn math_spans(text: &str) -> Vec<Json> {
    let b = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'`' => {
                // Skip a code span or fence: up to the same run of backticks.
                let run = b[i..].iter().take_while(|&&c| c == b'`').count();
                let fence = &text[i..i + run];
                i = match text[i + run..].find(fence) {
                    Some(j) => i + run + j + run,
                    None => b.len(),
                };
            }
            b'$' if b.get(i + 1) == Some(&b'$') => match text[i + 2..].find("$$") {
                Some(j) if j > 0 => {
                    let stop = i + 2 + j + 2;
                    spans.push(json!({"start": i + 1, "stop": stop, "display": true}));
                    i = stop;
                }
                _ => i += 2,
            },
            b'$' => {
                let open_ok = b.get(i + 1).is_some_and(|c| !c.is_ascii_whitespace() && *c != b'$');
                let close = (i + 1..b.len()).take_while(|&j| b[j] != b'\n').find(|&j| {
                    b[j] == b'$' && b[j - 1] != b'\\' && !b[j - 1].is_ascii_whitespace() && !b.get(j + 1).is_some_and(u8::is_ascii_digit)
                });
                match close {
                    Some(j) if open_ok && j > i + 1 => {
                        spans.push(json!({"start": i + 1, "stop": j + 1, "display": false}));
                        i = j + 1;
                    }
                    _ => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    spans
}

pub struct KitePanel;

impl kite_mcp::Panel for KitePanel {
    fn show(&self, chat: Option<&str>, kind: &str, data: Json) -> anyhow::Result<()> {
        let chat = chat.and_then(|c| c.parse::<i64>().ok()).ok_or_else(|| anyhow::anyhow!("show works in Kite chats only"))?;
        let block = json!({"kind": kind, "data": data});
        main_thread::run(move || agent_runner::add_block(chat, block));
        Ok(())
    }

    fn propose_automation(&self, chat: Option<&str>, spec: Json) -> anyhow::Result<String> {
        let chat = chat.and_then(|c| c.parse::<i64>().ok());
        let id = automations::propose(chat, &spec)?;
        Ok(id.to_string())
    }

    /// The question card in the chat's panel; this (worker) thread waits for the answers.
    fn ask(&self, chat: Option<&str>, questions: Json) -> anyhow::Result<Vec<Option<String>>> {
        let chat = chat.and_then(|c| c.parse::<i64>().ok()).ok_or_else(|| anyhow::anyhow!("ask_user works in Kite chats only"))?;
        let first = questions[0]["question"].as_str().unwrap_or("").to_string();
        let shown = move || {
            main_thread::run(move || {
                agent_runner::publish();
                crate::notify::post("An agent has a question for you", &first, Some(chat));
            })
        };
        crate::questions::ask(Some(chat), questions, shown).ok_or_else(|| anyhow::anyhow!("the user stopped the chat before answering"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(t: &str) -> Vec<(String, bool)> {
        math_spans(t)
            .iter()
            .map(|s| {
                let (a, b) = (s["start"].as_u64().unwrap() as usize, s["stop"].as_u64().unwrap() as usize);
                (t[a - 1..b].to_string(), s["display"].as_bool().unwrap())
            })
            .collect()
    }

    #[test]
    fn finds_tex() {
        assert_eq!(spans("Area is $\\pi r^2$ here."), [("$\\pi r^2$".to_string(), false)]);
        assert_eq!(spans("$$\\int_0^1 x\\,dx$$"), [("$$\\int_0^1 x\\,dx$$".to_string(), true)]);
        assert_eq!(spans("a $x$ and $$y$$"), [("$x$".to_string(), false), ("$$y$$".to_string(), true)]);
    }

    #[test]
    fn skips_money_code_and_escapes() {
        assert!(spans("It costs $5 and $10 today.").is_empty());
        assert!(spans("Use `$HOME` and `$x$`.").is_empty());
        assert!(spans("```\n$a$\n```").is_empty());
        assert!(spans("Price \\$3 or \\$4").is_empty());
        assert!(spans("$ x $").is_empty());
        assert_eq!(spans("é $x$"), [("$x$".to_string(), false)]);
    }
}
