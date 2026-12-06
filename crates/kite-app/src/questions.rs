//! `ask_user` (kite-mcp): an agent's questions wait here until the user answers them in the panel's question card,
//! skips them, or stops the chat. The asking (worker) thread blocks meanwhile, as approvals do. The open chat's
//! oldest shows as `kite.chat.question`; never call `ask` on the main thread.
use serde_json::{json, Value as Json};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc, Mutex,
};

/// One answer per question (None: skipped); None for the whole: the chat stopped.
pub type Answers = Option<Vec<Option<String>>>;

struct Waiting {
    id: String,
    chat: Option<i64>,
    questions: Json,
    answer: mpsc::Sender<Answers>,
}

static WAITING: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Queue `questions` for `chat` and block until they are answered. `shown` runs once they wait (it publishes).
pub fn ask(chat: Option<i64>, questions: Json, shown: impl FnOnce()) -> Answers {
    let id = format!("q{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let (tx, rx) = mpsc::channel();
    WAITING.lock().unwrap().push(Waiting { id, chat, questions, answer: tx });
    shown();
    rx.recv().unwrap_or(None)
}

/// `kite.chat.question`: `{id, questions}` the chat waits on (its oldest), or None.
pub fn pending(chat: i64) -> Option<Json> {
    WAITING.lock().unwrap().iter().find(|w| w.chat == Some(chat)).map(|w| json!({"id": w.id, "questions": w.questions}))
}

/// Whether `chat` waits for an answer.
pub fn waiting(chat: i64) -> bool {
    WAITING.lock().unwrap().iter().any(|w| w.chat == Some(chat))
}

/// The user's answers to question card `id` (`answer_question`); an empty or missing one is a skip.
pub fn answer(id: &str, answers: Vec<Option<String>>) {
    let mut waiting = WAITING.lock().unwrap();
    if let Some(i) = waiting.iter().position(|w| w.id == id) {
        let answers = answers.into_iter().map(|a| a.filter(|t| !t.trim().is_empty())).collect();
        let _ = waiting.remove(i).answer.send(Some(answers));
    }
}

/// The chats were stopped: what they asked goes unanswered.
pub fn cancel(chats: &[i64]) {
    WAITING.lock().unwrap().retain(|w| match w.chat {
        Some(c) if chats.contains(&c) => {
            let _ = w.answer.send(None);
            false
        }
        _ => true,
    });
}

/// Kite quits or AI was turned off.
pub fn cancel_all() {
    for w in WAITING.lock().unwrap().drain(..) {
        let _ = w.answer.send(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait_for(chat: i64) -> String {
        for _ in 0..200 {
            if let Some(q) = pending(chat) {
                return q["id"].as_str().unwrap().to_string();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("chat {chat} never asked");
    }

    #[test]
    fn the_asking_thread_gets_the_answers() {
        let asked = std::thread::spawn(|| ask(Some(901), json!([{"question": "Which?"}, {"question": "And?"}]), || {}));
        let id = wait_for(901);
        assert!(waiting(901));
        assert_eq!(pending(901).unwrap()["questions"][0]["question"], "Which?");
        answer(&id, vec![Some("Goat".into()), Some("  ".into())]);
        assert_eq!(asked.join().unwrap(), Some(vec![Some("Goat".to_string()), None]), "a blank answer is a skip");
        assert!(!waiting(901));
    }

    #[test]
    fn stopping_the_chat_ends_the_wait() {
        let asked = std::thread::spawn(|| ask(Some(902), json!([{"question": "Which?"}]), || {}));
        wait_for(902);
        cancel(&[902]);
        assert_eq!(asked.join().unwrap(), None);
        assert!(pending(902).is_none());
    }
}
