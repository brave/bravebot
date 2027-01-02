// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What each keyed `session/prompt` of an editor's session asked, and how it ended (ACP-26).

use crate::sends::{SENDS_KEPT, digest};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The member of a `session/prompt`'s `_meta` that holds its key.
pub(crate) const KEY: &str = "bravebot/idempotencyKey";

/// The member of a keyed prompt's result `_meta` that names the prompt.
const MESSAGE_ID: &str = "bravebot/messageId";

/// How a prompt is answered: its result, or its error's code, message and `data`.
pub(crate) type Outcome = Result<Value, (i64, String, Option<Value>)>;

/// The keyed prompts one session has taken on. A record lasts as long as the session: none is
/// dropped to make room, since a dropped key could be sent again and start a second turn.
#[derive(Default)]
pub(crate) struct Prompts {
    keyed: HashMap<String, Keyed>,
    /// The prompt now running, where it was sent with a key.
    running: Option<Running>,
}

struct Keyed {
    digest: [u8; 32],
    message_id: String,
    /// `None` while the prompt runs.
    outcome: Option<Outcome>,
}

struct Running {
    key: String,
    /// The ids of the requests that sent the prompt again, answered when it ends.
    retries: Vec<Value>,
}

/// What a keyed prompt is to its session.
pub(crate) enum Earlier {
    /// A key not seen before.
    New,
    /// The running prompt sent again: its request is answered when that one ends.
    Waiting,
    /// A finished prompt sent again, answered with its first outcome.
    Answered(Outcome),
    /// Refused, with why.
    Refused(String),
}

impl Prompts {
    /// What the `prompt` sent under `key` by the request `id` is. The request is kept where it is
    /// to wait.
    pub(crate) fn earlier(&mut self, key: &str, prompt: &Value, id: &Value) -> Earlier {
        let Some(kept) = self.keyed.get(key) else {
            return if self.keyed.len() < SENDS_KEPT {
                Earlier::New
            } else {
                Earlier::Refused(format!(
                    "this session has recorded {SENDS_KEPT} idempotency keys, the most it keeps; \
                     another needs a new session"
                ))
            };
        };
        if kept.digest != digest(prompt) {
            return Earlier::Refused(
                "this idempotency key was sent before with another prompt; a new prompt needs a \
                 new key"
                    .to_string(),
            );
        }
        if let Some(outcome) = &kept.outcome {
            return Earlier::Answered(outcome.clone());
        }
        if let Some(running) = &mut self.running {
            running.retries.push(id.clone());
        }
        Earlier::Waiting
    }

    /// Record the prompt being dispatched, before anything is done with it.
    pub(crate) fn record(&mut self, key: String, prompt: &Value, message_id: String) {
        let kept = Keyed {
            digest: digest(prompt),
            message_id,
            outcome: None,
        };
        self.keyed.insert(key.clone(), kept);
        self.running = Some(Running {
            key,
            retries: Vec::new(),
        });
    }

    /// Whether the request `id` is a retry waiting on the running prompt.
    pub(crate) fn waiting(&self, id: &Value) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| running.retries.contains(id))
    }

    /// The running prompt ended with `outcome`. Says how it is answered, which for a keyed prompt
    /// that succeeded names it, and which retries are answered the same way.
    pub(crate) fn end(&mut self, mut outcome: Outcome) -> (Outcome, Vec<Value>) {
        let Some(running) = self.running.take() else {
            return (outcome, Vec::new());
        };
        if let Some(kept) = self.keyed.get_mut(&running.key) {
            if let Ok(result) = &mut outcome {
                result["_meta"] = json!({ MESSAGE_ID: kept.message_id });
            }
            kept.outcome = Some(outcome.clone());
        }
        (outcome, running.retries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(words: &str) -> Value {
        json!([{"type": "text", "text": words}])
    }

    /// ACP-26. The last new key that fits is taken. Past it a new key is refused, and every key
    /// already recorded still replays and still refuses another prompt, so none was dropped to make
    /// room. Rejects: no limit, a limit that evicts a record, and one that refuses recorded keys.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "only the record of the ended prompt is wanted here"
    )]
    #[test]
    fn a_new_key_past_the_limit_is_refused_and_no_record_is_dropped() {
        let mut prompts = Prompts::default();
        let id = json!(1);
        for at in 0..SENDS_KEPT {
            let key = format!("k{at}");
            let earlier = prompts.earlier(&key, &prompt("hi"), &id);
            assert!(matches!(earlier, Earlier::New), "{key} refused");
            prompts.record(key, &prompt("hi"), format!("acp-{at}"));
            let _ = prompts.end(Ok(json!({"stopReason": "end_turn"})));
        }
        let Earlier::Refused(why) = prompts.earlier("new", &prompt("hi"), &id) else {
            panic!("a key past the limit was taken");
        };
        assert!(why.contains("4096"), "{why}");
        for key in ["k0".to_string(), format!("k{}", SENDS_KEPT - 1)] {
            let earlier = prompts.earlier(&key, &prompt("hi"), &id);
            assert!(matches!(earlier, Earlier::Answered(Ok(_))), "{key}");
            let earlier = prompts.earlier(&key, &prompt("bye"), &id);
            assert!(matches!(earlier, Earlier::Refused(_)), "{key}");
        }
    }

    /// ACP-26. The prompt compared is the JSON value and not its spelling, so a retry a client
    /// serialised in another order is the same prompt. Rejects: a comparison of the bytes sent.
    #[test]
    fn a_prompt_with_its_members_in_another_order_is_the_same_prompt() {
        let first: Value = serde_json::from_str(r#"[{"type":"text","text":"hi"}]"#).unwrap();
        let again: Value = serde_json::from_str(r#"[ {"text":"hi", "type":"text"} ]"#).unwrap();
        let mut prompts = Prompts::default();
        prompts.record("k".to_string(), &first, "acp-1".to_string());
        let earlier = prompts.earlier("k", &again, &json!(2));
        assert!(matches!(earlier, Earlier::Waiting));
        assert!(prompts.waiting(&json!(2)));
    }
}
