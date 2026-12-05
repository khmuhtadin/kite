//! Steering and take-over. An agent process gets one pump thread for its whole life: prompts reach it
//! through its `Sender` (a message sent while it works steers the turn) and every event goes to the chat.
//! A steered turn may end in more than one Done (ACP cancels and prompts again; Claude may run the
//! message as its own turn), so the pump never stops at Done, only when the process ends.
use kite_agents::{Event, Session};
use serde_json::Value as Json;

/// Run until the agent process ends. Approvals block here (`check`), never on the main thread.
/// `resume` gets the conversation id at each Done.
pub fn pump(
    s: &mut dyn Session,
    check: impl Fn(kite_perm::Action) -> bool,
    mut deliver: impl FnMut(Option<Event>),
    mut resume: impl FnMut(Option<String>),
) {
    loop {
        match s.next_event() {
            Some(Event::Permission { id, action }) => {
                if let Err(e) = s.respond(&id, check(action)) {
                    eprintln!("kite: respond {id}: {e:#}");
                }
            }
            Some(e) => {
                if matches!(e, Event::Done { .. }) {
                    resume(s.resume_id());
                }
                deliver(Some(e));
            }
            None => {
                deliver(None);
                return;
            }
        }
    }
}

/// The tab an agent's browser tool call acts on (`tab` in its input).
pub fn agent_tab(input: &Json) -> Option<u64> {
    input["tab"].as_u64()
}

/// The tab `open` made ("opened tab 12 ...").
pub fn opened_tab(output: &str) -> Option<u64> {
    output.strip_prefix("opened tab ")?.split_whitespace().next()?.parse().ok()
}

/// The message that hands the browser back after `take_over`.
pub fn hand_back_prompt(note: &str) -> String {
    let note = note.trim();
    if note.is_empty() {
        "I took over the browser for a moment and I'm handing it back. Pages may have changed: check the tab before you continue.".into()
    } else {
        format!("I took over the browser and did: {note}\nPages may have changed: check the tab, then continue.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Arc, Mutex};

    /// Answers each prompt with its text and a Done; a prompt sent mid-turn is answered too.
    struct Fake {
        rx: Receiver<Option<Event>>,
        tx: Sender<Option<Event>>,
        prompts: Arc<Mutex<Vec<String>>>,
    }

    fn answer(tx: &Sender<Option<Event>>, prompts: &Mutex<Vec<String>>, p: &str) {
        prompts.lock().unwrap().push(p.to_string());
        let _ = tx.send(Some(Event::Text(format!("re: {p}"))));
        let _ = tx.send(Some(Event::Done { cost_usd: None }));
    }

    impl Session for Fake {
        fn send(&mut self, p: &str) -> anyhow::Result<()> {
            answer(&self.tx, &self.prompts, p);
            Ok(())
        }
        fn next_event(&mut self) -> Option<Event> {
            self.rx.recv().ok().flatten()
        }
        fn respond(&mut self, _: &str, _: bool) -> anyhow::Result<()> {
            Ok(())
        }
        fn stop(&mut self) {}
        fn stopper(&self) -> Box<dyn Fn() + Send> {
            let tx = self.tx.clone();
            Box::new(move || {
                let _ = tx.send(None);
            })
        }
        fn sender(&self) -> kite_agents::Sender {
            let (tx, prompts) = (self.tx.clone(), self.prompts.clone());
            Box::new(move |p| {
                answer(&tx, &prompts, p);
                Ok(())
            })
        }
        fn resume_id(&self) -> Option<String> {
            Some("r1".into())
        }
    }

    #[test]
    fn pump_keeps_delivering_after_done_until_the_process_ends() {
        let (tx, rx) = channel();
        let mut s = Fake { rx, tx, prompts: Arc::default() };
        let sender = s.sender();
        let stop = s.stopper();
        s.send("first").unwrap();
        sender("go left").unwrap(); // a steer while the first turn runs
        stop();
        let mut texts = Vec::new();
        let mut dones = 0;
        let mut ended = false;
        let mut resumes = Vec::new();
        pump(
            &mut s,
            |_| true,
            |e| match e {
                Some(Event::Text(t)) => texts.push(t),
                Some(Event::Done { .. }) => dones += 1,
                None => ended = true,
                _ => {}
            },
            |id| resumes.push(id),
        );
        assert_eq!(texts, ["re: first", "re: go left"]);
        assert_eq!(dones, 2);
        assert!(ended);
        assert_eq!(resumes, [Some("r1".to_string()), Some("r1".to_string())]);
    }

    #[test]
    fn helpers() {
        assert_eq!(opened_tab("opened tab 12\nurl: x"), Some(12));
        assert_eq!(opened_tab("clicked"), None);
        assert_eq!(agent_tab(&serde_json::json!({"tab": 4, "ref": "e1"})), Some(4));
        assert!(hand_back_prompt("filled the form").contains("did: filled the form"));
        assert!(hand_back_prompt(" ").contains("handing it back"));
    }
}
