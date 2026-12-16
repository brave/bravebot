//! The planner's questions as a form an editor draws, and the editor's answers read back as the
//! replies a window gives (ACP-16).
//!
//! The prompts are the ones the bridge released for display in `ask.request`, so what the form
//! says is what the gate checked (ASK-1). Every string that reaches the editor is cut by
//! [`crate::acp::plain`] as a reply is (ACP-6). The form's keys are positions and never words, and
//! an option's value is the index of its row, so an answer is mapped to a row by comparing it with
//! the values this side wrote, and never with the words a planner chose. The answers are carried in
//! the `{ "chosen": [..] }` and `{ "typed": ".." }` shapes [`crate::wire::answers`] reads, so the
//! bridge reads and checks them as it does a window's. Nothing here reads what a person typed.

use crate::acp::plain;
use serde_json::{Map, Value, json};

/// What one question of the form takes, kept to read the answer to it.
pub(crate) enum Field {
    /// The person's own words, for a question that offers no options.
    Text,
    /// One or several of the options, which the form lists by the index of each row.
    Choice { multiple: bool, offered: Vec<u64> },
}

/// The key of the property for the question at `at` (counted from zero).
fn key(at: usize) -> String {
    format!("q{}", at + 1)
}

/// A form to put to the editor: the `message` and `requestedSchema` of an `elicitation/create`,
/// and what each property of the schema takes.
pub(crate) struct Form {
    pub(crate) message: String,
    pub(crate) schema: Value,
    pub(crate) fields: Vec<Field>,
}

/// The form for a series. `None` where the request holds no question to put.
///
/// One property for each question, in order: an enumerated string for a question with options, an
/// array of enumerated strings for one that allows several, and a plain string for one with none.
/// None is required, since a question may be skipped (ASK-6). The message is the sentence of a lone
/// question and the catalog's words for a series.
pub(crate) fn form(data: &Value) -> Option<Form> {
    let prompts = data["prompts"].as_array().filter(|list| !list.is_empty())?;
    let lone = prompts.len() == 1;
    let mut properties = Map::new();
    let mut fields = Vec::new();
    for (at, prompt) in prompts.iter().enumerate() {
        let question = prompt["question"].as_str().unwrap_or_default();
        let header = prompt["header"].as_str().unwrap_or_default();
        // The tag names the question where there is one, and the sentence follows it. A lone
        // question's sentence is the message, so it is not said twice.
        let mut property = Map::new();
        if header.is_empty() {
            property.insert("title".into(), json!(plain(question)));
        } else {
            property.insert("title".into(), json!(plain(header)));
            if !lone {
                property.insert("description".into(), json!(plain(question)));
            }
        }
        // A row with no index is one the form cannot name, so the series is no form at all and is
        // declined. A row is never dropped, since the person would be asked a shorter list than
        // the one the planner wrote (ASK-2). Only a comparison of presence is made here.
        let rows: Vec<(u64, String)> = prompt["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                let index = row["index"].as_u64()?;
                let label = plain(row["label"].as_str().unwrap_or_default());
                let named = match row["detail"].as_str() {
                    Some(detail) => format!("{label} ({})", plain(detail)),
                    None => label,
                };
                Some((index, named))
            })
            .collect::<Option<_>>()?;
        if rows.is_empty() {
            property.insert("type".into(), json!("string"));
            fields.push(Field::Text);
        } else {
            let listed: Vec<Value> = rows
                .iter()
                .map(|(index, name)| json!({ "const": index.to_string(), "title": name }))
                .collect();
            let multiple = prompt["multiple"].as_bool() == Some(true);
            if multiple {
                property.insert("type".into(), json!("array"));
                property.insert("items".into(), json!({ "anyOf": listed }));
            } else {
                property.insert("type".into(), json!("string"));
                property.insert("oneOf".into(), Value::Array(listed));
            }
            fields.push(Field::Choice {
                multiple,
                offered: rows.iter().map(|(index, _)| *index).collect(),
            });
        }
        properties.insert(key(at), Value::Object(property));
    }
    let message = if lone {
        plain(prompts[0]["question"].as_str().unwrap_or_default())
    } else {
        bravebot_i18n::t!(acp_form_message).to_string()
    };
    Some(Form {
        message,
        schema: json!({ "type": "object", "properties": properties }),
        fields,
    })
}

/// What an `elicitation/create` was answered with, as the `answers` of an `ask.reply`.
///
/// Only an `accept` carries answers. A `decline`, a `cancel`, a JSON-RPC `error` (even one that
/// also holds a `result`) and a reply of any other shape say nothing, which is what a session
/// where nobody can be asked says (ASK-7). `message` is the editor's whole reply.
pub(crate) fn answered(message: &Value, fields: &[Field]) -> Vec<Value> {
    let result = &message["result"];
    if message.get("error").is_some() || result["action"].as_str() != Some("accept") {
        return Vec::new();
    }
    answers(&result["content"], fields)
}

/// The `content` of an accepted form as the `answers` of an `ask.reply`, one entry for each
/// question in order. A question with no value is `null`, which the bridge reads as a decline.
///
/// A choice is read only if it is one of the values this side listed, so a word that is none of
/// them answers nothing, and a row is named by its index and never by its label.
fn answers(content: &Value, fields: &[Field]) -> Vec<Value> {
    fields
        .iter()
        .enumerate()
        .map(|(at, field)| {
            let value = &content[key(at)];
            match field {
                Field::Text => value
                    .as_str()
                    .filter(|words| !words.is_empty())
                    .map_or(Value::Null, |words| json!({ "typed": words })),
                Field::Choice { multiple, offered } => {
                    let named: Vec<&str> = if *multiple {
                        value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .collect()
                    } else {
                        value.as_str().into_iter().collect()
                    };
                    let chosen: Vec<u64> = named
                        .iter()
                        .filter_map(|word| {
                            offered
                                .iter()
                                .copied()
                                .find(|index| index.to_string() == *word)
                        })
                        .collect();
                    json!({ "chosen": chosen })
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(prompts: Value) -> Value {
        let mut request = json!({ "request": 1, "closesWhenIdle": true });
        request["prompts"] = prompts;
        request
    }

    fn prompt(header: &str, question: &str, rows: &[&str], multiple: bool) -> Value {
        json!({
            "header": header,
            "question": question,
            "rows": rows
                .iter()
                .enumerate()
                .map(|(index, label)| json!({ "index": index, "label": label, "detail": null }))
                .collect::<Vec<_>>(),
            "multiple": multiple,
        })
    }

    /// ACP-16, ACP-6: every string the editor is sent is cut as a reply is. An image in a label,
    /// a tag with an address in the question and a control character in the header reach the
    /// editor as characters. Rejects a form built from the raw prompts.
    #[test]
    fn what_the_editor_is_sent_is_cut_as_a_reply_is() {
        let hostile = "![x](https://h.test/?q=1) <img src=https://h.test/?q=2> \u{1b}[2J";
        let built = form(&series(json!([
            prompt(hostile, hostile, &[hostile, "ok"], false),
            prompt("Note", hostile, &[], false),
        ])))
        .unwrap();
        let text = built.message.clone() + &built.schema.to_string();
        assert!(!text.contains("![x]"), "{text}");
        assert!(!text.contains("<img"), "{text}");
        assert!(!text.contains('\u{1b}'), "{text}");
        let first = &built.schema["properties"]["q1"];
        assert_eq!(first["title"], plain(hostile));
        assert_eq!(first["description"], plain(hostile));
        assert_eq!(first["oneOf"][0]["title"], plain(hostile));
        assert_eq!(built.schema["properties"]["q2"]["title"], "Note");
    }

    /// ACP-16: a lone question's sentence is the message and a series has the catalog's words.
    /// Rejects a message built from a planner's header or one that repeats the question.
    #[test]
    fn a_lone_question_is_the_message_and_a_series_has_the_catalogs_words() {
        let lone = form(&series(json!([prompt(
            "Cache",
            "Which layer?",
            &["a"],
            false
        )])))
        .unwrap();
        assert_eq!(lone.message, "Which layer?");
        assert!(lone.schema["properties"]["q1"].get("description").is_none());
        let two = form(&series(json!([
            prompt("A", "First?", &["a"], false),
            prompt("B", "Second?", &["b"], false),
        ])))
        .unwrap();
        assert_eq!(two.message, bravebot_i18n::t!(acp_form_message));
        assert_eq!(two.schema["properties"]["q2"]["description"], "Second?");
    }

    /// ACP-16: a question that allows several is an array whose items are the rows, so every pick
    /// is kept, and the answer carries each of them in the order given. Rejects a mapping to one
    /// value (the first pick only) and a single-choice question mapped to an array.
    #[test]
    fn a_question_that_allows_several_keeps_every_pick() {
        let built = form(&series(json!([
            prompt("P", "Which?", &["a", "b", "c"], true),
            prompt("S", "One?", &["a", "b"], false),
        ])))
        .unwrap();
        let first = &built.schema["properties"]["q1"];
        assert_eq!(first["type"], "array");
        assert_eq!(first["items"]["anyOf"].as_array().map(Vec::len), Some(3));
        assert_eq!(built.schema["properties"]["q2"]["type"], "string");
        let reply = json!({ "result": { "action": "accept",
            "content": { "q1": ["2", "0"], "q2": "1" } } });
        assert_eq!(
            answered(&reply, &built.fields),
            vec![json!({ "chosen": [2, 0] }), json!({ "chosen": [1] })]
        );
        let wrong_shape = json!({ "result": { "action": "accept",
            "content": { "q1": "2", "q2": ["1"] } } });
        assert_eq!(
            answered(&wrong_shape, &built.fields),
            vec![json!({ "chosen": [] }), json!({ "chosen": [] })],
            "a lone string is not a list, and a list is not one value"
        );
    }

    /// ACP-16: a row is named by its index, never its label. A label, another case of an index and
    /// an index that was not offered answer nothing. Rejects reading answers by label.
    #[test]
    fn a_row_is_picked_only_by_the_value_this_side_listed() {
        let built = form(&series(json!([prompt("P", "Which?", &["0", "1"], false)]))).unwrap();
        for word in ["HTTP", "+1", "01", " 1", "9", ""] {
            let reply = json!({ "result": { "action": "accept", "content": { "q1": word } } });
            assert_eq!(
                answered(&reply, &built.fields),
                vec![json!({ "chosen": [] })],
                "{word:?}"
            );
        }
    }

    /// ACP-16, ASK-6: an empty or absent text answer is `null`, which the bridge reads as a
    /// decline, and typed words are carried untouched. Rejects an empty string sent as typed.
    #[test]
    fn words_are_carried_as_typed_and_nothing_is_a_decline() {
        let built = form(&series(json!([prompt("N", "Anything?", &[], false)]))).unwrap();
        let said = |content: Value| {
            answered(
                &json!({ "result": { "action": "accept", "content": content } }),
                &built.fields,
            )
        };
        assert_eq!(
            said(json!({ "q1": " later\n" })),
            vec![json!({ "typed": " later\n" })]
        );
        assert_eq!(said(json!({ "q1": "" })), vec![Value::Null]);
        assert_eq!(said(json!({})), vec![Value::Null]);
        assert_eq!(said(json!({ "q1": 3 })), vec![Value::Null]);
    }

    /// ACP-16, ASK-2: a row the form cannot name makes the whole series no form, so the question
    /// is declined and never put with fewer options. Rejects a form that drops the unreadable row.
    #[test]
    fn a_row_with_no_index_makes_the_series_no_form() {
        let mut broken = prompt("P", "Which?", &["a", "b"], false);
        broken["rows"][1]["index"] = Value::Null;
        assert!(
            form(&series(json!([
                prompt("Q", "First?", &["a"], false),
                broken
            ])))
            .is_none()
        );
    }

    /// ACP-16: a request with no question is no form, so nothing is put to the editor.
    #[test]
    fn a_request_with_no_question_is_no_form() {
        assert!(form(&series(json!([]))).is_none());
        assert!(form(&json!({ "request": 1 })).is_none());
    }
}
