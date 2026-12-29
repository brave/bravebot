//! Wire types for OpenAI's Responses API, and the translation to and from the shapes the rest of
//! this agent speaks ([BACKEND-61](../../../../docs/specs/backends.md#BACKEND-61)).
//!
//! The agent's conversation is held in OpenAI-compatible chat types. [`crate::conversation`]
//! restates it as turns of blocks, and this module spells those blocks the way this API does:
//!
//! - The conversation is a flat list of `input` items. Words are a `message` item holding typed
//!   parts, a picture is an `input_image` part holding a data URI, and a document of a type this
//!   API takes is an `input_file` part holding the same data URI under a made-up filename, since a
//!   data URI names no file. A call and its result are items of their own beside the messages and
//!   not parts inside them, so a turn is cut wherever one falls.
//! - The system prompt is `instructions`, and each tool is one flat object.
//! - A request is always streamed and never asks the service to keep anything: `stream` and
//!   `store` are fixed here.
//! - The reply is read from events. The items it is made of arrive in `output_item.done` events,
//!   and the `output` list of the final event is empty on the host that serves a ChatGPT account, so
//!   nothing is read from it.
//! - Usage counts the prompt with the cached part inside it, and the reasoning inside the reply.
//!
//! Nothing here inspects content to make a decision. Text is moved between shapes and handed on with
//! whatever label it arrived under.

use crate::anthropic::protocol::Failure;
use crate::conversation::{self, Spelling};
use crate::protocol::{Cached, Costs, Effort, Message, Tool, ToolCall, ToolCallFunction, Usage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The media types this API takes as a picture.
const PICTURE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/// The media types this API takes as a document. Read from the Responses API's published
/// description and not from an observed call: this program has not been run against a reachable
/// OpenAI credential to see which types the service accepts. A picture is `input_image`, a
/// document naming one of these is `input_file`, and any other type is dropped.
const DOCUMENT_TYPES: [&str; 1] = ["application/pdf"];

/// The fields of a request that belong to the request and not to a model's `options`, whether or not
/// the turn set them: a person's configuration carries what a model is told, not which conversation
/// the service holds, whether it keeps it, how it is read back or what tools exist.
pub const OWNED: [&str; 8] = [
    "model",
    "instructions",
    "input",
    "tools",
    "tool_choice",
    "stream",
    "store",
    "previous_response_id",
];

/// The `reasoning.summary` value a request asks for where it asks for reasoning at all.
const SUMMARY: &str = "auto";

/// A request to `/responses`.
#[derive(Debug, Clone, Serialize)]
pub struct ResponsesRequest {
    /// The name the service knows the model by.
    pub model: String,
    /// The system prompt, hoisted out of the conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    pub input: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolSpec>>,
    /// `auto` wherever a tool is offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<&'static str>,
    /// Always set: a service in this protocol may refuse a reply asked for whole.
    pub stream: bool,
    /// Always `false`: nothing is asked to be kept at the service, so the conversation is the
    /// session's alone.
    pub store: bool,
    /// Absent unless a level was given, so a request nobody asked anything of sends the body it
    /// always sent and the model keeps its own defaults.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
}

/// One item of `input`.
///
/// Serialised only: the tag is a fixed string this crate chooses, never one it reads back.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    Message {
        role: &'static str,
        content: Vec<Part>,
    },
    FunctionCall {
        call_id: String,
        name: String,
        /// The arguments as the string that holds them.
        arguments: String,
    },
    FunctionCallOutput {
        call_id: String,
        output: String,
    },
}

/// One part of a message. A user's words are `input_text` and the model's own are `output_text`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    InputText {
        text: String,
    },
    OutputText {
        text: String,
    },
    InputImage {
        image_url: String,
    },
    /// A document, carried inline as the data URI it arrived as. `filename` is made up, since a
    /// data URI names no file.
    InputFile {
        filename: String,
        file_data: String,
    },
}

/// A tool as this API takes it: one flat object, not nested under a `function` key.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolSpec {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub name: String,
    pub description: String,
    pub parameters: Value,
    /// Always `false`: strict mode wants every property required and no other allowed, which a tool
    /// with an optional argument is not, and the service's own default is not this program's to
    /// guess at.
    pub strict: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reasoning {
    pub effort: &'static str,
    pub summary: &'static str,
}

/// A block of a turn before it is placed among the items.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(String),
    Picture(String),
    Document {
        file_data: String,
        filename: String,
    },
    Call {
        id: String,
        name: String,
        arguments: String,
    },
    Result {
        id: String,
        text: String,
    },
}

/// How this API spells the blocks of a turn.
struct Spell;

impl Spelling for Spell {
    type Block = Block;

    fn text(&self, text: &str) -> Block {
        Block::Text(text.to_string())
    }

    /// A picture or a document is a data URI, held under the block its type belongs to. A type
    /// neither list takes is dropped.
    fn attachment(&self, media_type: &str, data: &str, position: usize) -> Option<Block> {
        let data_uri = format!("data:{media_type};base64,{data}");
        if PICTURE_TYPES.contains(&media_type) {
            Some(Block::Picture(data_uri))
        } else if DOCUMENT_TYPES.contains(&media_type) {
            Some(Block::Document {
                file_data: data_uri,
                filename: document_name(media_type, position),
            })
        } else {
            None
        }
    }

    fn call(&self, id: &str, name: &str, input: Value) -> Block {
        Block::Call {
            id: id.to_string(),
            name: name.to_string(),
            arguments: input.to_string(),
        }
    }

    fn result(&self, id: &str, text: String) -> Block {
        Block::Result {
            id: id.to_string(),
            text,
        }
    }
}

/// The filename a document is given, since a data URI names none. `position` is the attachment's
/// place in the turn, which is the only name there is to give it.
fn document_name(media_type: &str, position: usize) -> String {
    let extension = media_type.rsplit('/').next().unwrap_or("bin");
    format!("document-{position}.{extension}")
}

/// Cut a turn's blocks into items: the words and pictures before a call or a result are one
/// message, the call or the result is an item of its own, and what follows starts another message.
fn items_of(role: &'static str, blocks: Vec<Block>, items: &mut Vec<Item>) {
    let mut parts: Vec<Part> = Vec::new();
    let flush = |parts: &mut Vec<Part>, items: &mut Vec<Item>| {
        if !parts.is_empty() {
            items.push(Item::Message {
                role,
                content: std::mem::take(parts),
            });
        }
    };
    for block in blocks {
        match block {
            Block::Text(text) if role == "assistant" => parts.push(Part::OutputText { text }),
            Block::Text(text) => parts.push(Part::InputText { text }),
            Block::Picture(image_url) => parts.push(Part::InputImage { image_url }),
            Block::Document {
                file_data,
                filename,
            } => parts.push(Part::InputFile {
                filename,
                file_data,
            }),
            Block::Call {
                id,
                name,
                arguments,
            } => {
                flush(&mut parts, items);
                items.push(Item::FunctionCall {
                    call_id: id,
                    name,
                    arguments,
                });
            }
            Block::Result { id, text } => {
                flush(&mut parts, items);
                items.push(Item::FunctionCallOutput {
                    call_id: id,
                    output: text,
                });
            }
        }
    }
    flush(&mut parts, items);
}

/// The request body for a conversation, a model's name and the tools offered.
///
/// `effort` is the level a turn asked for and `ceiling` the output ceiling somebody stated, both
/// absent where nobody asked.
pub fn request_from(
    model: &str,
    messages: &[Message],
    tools: Option<&[Tool]>,
    effort: Option<Effort>,
    ceiling: Option<u64>,
) -> ResponsesRequest {
    let offered = tools.filter(|tools| !tools.is_empty());
    let walked = conversation::walk(&Spell, messages, offered.is_some());
    let mut input = Vec::new();
    for turn in walked.turns {
        items_of(turn.role, turn.blocks, &mut input);
    }
    ResponsesRequest {
        model: model.to_string(),
        instructions: walked.system,
        input,
        tools: offered.map(|tools| tools.iter().map(tool_from).collect()),
        tool_choice: offered.map(|_| "auto"),
        stream: true,
        store: false,
        reasoning: effort.map(|effort| Reasoning {
            effort: effort.as_str(),
            summary: SUMMARY,
        }),
        max_output_tokens: ceiling,
    }
}

impl ResponsesRequest {
    /// Move the system prompt from `instructions` into the first `input` item, as a `developer`
    /// message ([BACKEND-61](../../../../docs/specs/backends.md#BACKEND-61)).
    ///
    /// A GPT-6.2 or later model does not cache what `instructions` holds, and caches a leading
    /// developer message. Only a route whose trusted configuration says it takes this shape is sent
    /// it. A request with no system prompt is unchanged, and so is the order of the turns after the
    /// new first item.
    pub fn with_leading_developer_message(mut self) -> Self {
        if let Some(text) = self.instructions.take() {
            self.input.insert(
                0,
                Item::Message {
                    role: "developer",
                    content: vec![Part::InputText { text }],
                },
            );
        }
        self
    }
}

fn tool_from(tool: &Tool) -> ToolSpec {
    ToolSpec {
        kind: "function",
        name: tool.function.name.clone(),
        description: tool.function.description.clone(),
        parameters: tool.function.parameters.clone(),
        strict: false,
    }
}

/// The figures a reply reports, each as the service states it.
///
/// Every figure is optional because only the final event carries them, and a service that leaves
/// one out has not said it was zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct WireUsage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub input_tokens_details: Option<InputDetails>,
    #[serde(default)]
    pub output_tokens_details: Option<OutputDetails>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct InputDetails {
    #[serde(default)]
    pub cached_tokens: Option<u64>,
    #[serde(default)]
    pub cache_write_tokens: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct OutputDetails {
    #[serde(default)]
    pub reasoning_tokens: Option<u64>,
}

impl WireUsage {
    /// Whether the reply's own count is stated, which is what a live figure is replaced by.
    pub fn counts_the_reply(&self) -> bool {
        self.output_tokens.is_some()
    }

    /// Whether the model reasoned, which a reply cut off before it wrote anything shows only by
    /// the count.
    pub fn reasoned(&self) -> bool {
        self.output_tokens_details
            .and_then(|details| details.reasoning_tokens)
            .is_some_and(|tokens| tokens > 0)
    }
}

impl From<WireUsage> for Usage {
    fn from(usage: WireUsage) -> Self {
        let details = usage.input_tokens_details.unwrap_or_default();
        Self {
            // The prompt as sent, whoever read it: this API counts the cached part inside it.
            prompt_tokens: usage.input_tokens.unwrap_or(0),
            // The reasoning is written and billed as output, and counted inside it.
            completion_tokens: usage.output_tokens.unwrap_or(0),
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: details.cached_tokens.unwrap_or(0),
                written_tokens: details.cache_write_tokens.unwrap_or(0),
                stated: details.cached_tokens.is_some() || details.cache_write_tokens.is_some(),
            },
            // This API states no cost (SESSION-43).
            cost: Costs::default(),
            // The prompt and output counts are the figures a reply states or does not: one of
            // the two alone states no usage.
            usage_stated: usage.input_tokens.is_some() && usage.output_tokens.is_some(),
        }
    }
}

/// What a stream's final event says, which is how the reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The reply is whole.
    Completed,
    /// The service stopped the reply, at the ceiling or for another reason.
    Incomplete,
}

/// One event of a stream, as far as a reply is assembled from it.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A piece of the reply's words.
    Text(String),
    /// A piece of the reasoning summary.
    Thinking(String),
    /// An item that is a call has begun, with the name it was given.
    CallBegun {
        index: u64,
        id: String,
        name: String,
    },
    /// A piece of the arguments of the call at `index`, as the model wrote it.
    Arguments { index: u64, piece: String },
    /// A call is whole, with its arguments in full.
    CallDone {
        index: u64,
        id: String,
        name: String,
        arguments: String,
    },
    /// The reply is over, and the figures the service reported with it.
    Ended {
        ending: Ending,
        usage: Option<WireUsage>,
        model: Option<String>,
        /// Whether the service stopped the reply for its content, which is not a ceiling.
        withheld: bool,
    },
    /// The service declined to write the reply, in a content part of type `refusal`. Carries none
    /// of the words the service wrote, so they reach no screen, record or error.
    Declined,
    /// The service says it could not write the reply, in the kind of event the [`Carrier`] names.
    Failed(Failure, Carrier),
    /// The service says what it says to an account that may not be used this way, in a code of
    /// [`REFUSAL_CODES`], in the kind of event the [`Carrier`] names.
    Refused(Refusal, Carrier),
}

/// What reading one payload of the stream came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    Event(Event),
    /// A kind of event this does not know, or one that says nothing a reply is made of.
    Ignored,
    /// An event of a kind this does know, in a shape it cannot read.
    Unreadable,
}

/// Read one payload of the stream.
pub fn stream_event(value: &Value) -> Decoded {
    let Some(kind) = value.get("type").and_then(Value::as_str) else {
        return Decoded::Ignored;
    };
    match kind {
        "response.output_text.delta" => match value.get("delta").and_then(Value::as_str) {
            Some(delta) => Decoded::Event(Event::Text(delta.to_string())),
            None => Decoded::Unreadable,
        },
        "response.refusal.delta" => match value.get("delta").and_then(Value::as_str) {
            Some(_) => Decoded::Event(Event::Declined),
            None => Decoded::Unreadable,
        },
        "response.refusal.done" => match value.get("refusal").and_then(Value::as_str) {
            Some(_) => Decoded::Event(Event::Declined),
            None => Decoded::Unreadable,
        },
        "response.content_part.added" | "response.content_part.done" => content_part(value),
        "response.reasoning_summary_text.delta" => match value.get("delta").and_then(Value::as_str)
        {
            Some(delta) => Decoded::Event(Event::Thinking(delta.to_string())),
            None => Decoded::Unreadable,
        },
        "response.output_item.added" => {
            let Some(item) = value.get("item") else {
                return Decoded::Unreadable;
            };
            if item.get("type").and_then(Value::as_str) != Some("function_call") {
                return Decoded::Ignored;
            }
            match (
                value.get("output_index").and_then(Value::as_u64),
                item.get("call_id").and_then(Value::as_str),
                item.get("name").and_then(Value::as_str),
            ) {
                (Some(index), Some(id), Some(name)) => Decoded::Event(Event::CallBegun {
                    index,
                    id: id.to_string(),
                    name: name.to_string(),
                }),
                _ => Decoded::Unreadable,
            }
        }
        "response.function_call_arguments.delta" => match (
            value.get("output_index").and_then(Value::as_u64),
            value.get("delta").and_then(Value::as_str),
        ) {
            (Some(index), Some(piece)) => Decoded::Event(Event::Arguments {
                index,
                piece: piece.to_string(),
            }),
            _ => Decoded::Unreadable,
        },
        "response.output_item.done" => {
            let Some(item) = value.get("item") else {
                return Decoded::Unreadable;
            };
            if item.get("type").and_then(Value::as_str) == Some("message") {
                return finished_message(item);
            }
            if item.get("type").and_then(Value::as_str) != Some("function_call") {
                return Decoded::Ignored;
            }
            match (
                value.get("output_index").and_then(Value::as_u64),
                item.get("call_id").and_then(Value::as_str),
                item.get("name").and_then(Value::as_str),
                item.get("arguments").and_then(Value::as_str),
            ) {
                (Some(index), Some(id), Some(name), Some(arguments)) => {
                    Decoded::Event(Event::CallDone {
                        index,
                        id: id.to_string(),
                        name: name.to_string(),
                        arguments: arguments.to_string(),
                    })
                }
                _ => Decoded::Unreadable,
            }
        }
        "response.completed" => ended(value, Ending::Completed),
        "response.incomplete" => ended(value, Ending::Incomplete),
        "response.failed" => failed(
            value
                .pointer("/response/error/code")
                .and_then(Value::as_str),
            Carrier::Failed,
        ),
        // An error the service raised on the stream itself, outside any response.
        "error" => failed(error_event_code(value), Carrier::Error),
        _ => Decoded::Ignored,
    }
}

/// A content part, announced when it opens and again when it is whole. Only the part's type is
/// read, never what it says.
fn content_part(value: &Value) -> Decoded {
    match value
        .get("part")
        .and_then(|part| part.get("type"))
        .and_then(Value::as_str)
    {
        Some("refusal") => Decoded::Event(Event::Declined),
        Some(_) => Decoded::Ignored,
        None => Decoded::Unreadable,
    }
}

/// A finished message item, which is a refusal where its content holds a part of type `refusal`.
/// Only the part's type is read, never what it says.
fn finished_message(item: &Value) -> Decoded {
    let declined = item
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|parts| {
            parts
                .iter()
                .any(|part| part.get("type").and_then(Value::as_str) == Some("refusal"))
        });
    match declined {
        true => Decoded::Event(Event::Declined),
        false => Decoded::Ignored,
    }
}

/// The code an `error` event names, as a string where it holds one.
///
/// OpenAI's OpenAPI description states it as the event's own `code`. The service was seen to send it
/// inside an `error` object, with the status beside that object, over its websocket, and the readers
/// of OpenAI's SDK and of Codex take it from there. Where both are strings the object's wins, as it
/// does for those readers, and where the object holds none, or one that is not a string, the event's
/// own is the code. The comparison is made on the whole string, against closed lists
/// ([CHATGPT-8](../../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
fn error_event_code(value: &Value) -> Option<&str> {
    value
        .pointer("/error/code")
        .and_then(Value::as_str)
        .or_else(|| value.get("code").and_then(Value::as_str))
}

/// A final event: the model that answered and the usage, where the response states them.
fn ended(value: &Value, ending: Ending) -> Decoded {
    let Some(response) = value.get("response") else {
        return Decoded::Unreadable;
    };
    let usage = match response.get("usage") {
        None | Some(Value::Null) => None,
        Some(usage) => match serde_json::from_value::<WireUsage>(usage.clone()) {
            Ok(usage) => Some(usage),
            Err(_) => return Decoded::Unreadable,
        },
    };
    Decoded::Event(Event::Ended {
        ending,
        usage,
        model: response
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string),
        withheld: response
            .pointer("/incomplete_details/reason")
            .and_then(Value::as_str)
            == Some("content_filter"),
    })
}

/// What a refusal of the ChatGPT account says about it
/// ([CHATGPT-8](../../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The account has reached its usage limit.
    UsageLimit,
    /// The account may not be used this way: it is not eligible, what the request uses or the route
    /// it takes is not allowed, or the connection is not valid or not authorized for the request.
    NotPermitted,
}

impl Refusal {
    /// The fixed name of what the refusal says, which a front end words from and a log may print.
    pub fn name(self) -> &'static str {
        match self {
            Self::UsageLimit => "usage-limit",
            Self::NotPermitted => "not-permitted",
        }
    }
}

/// The name of what the refusal says and no sentence, for a log or an assertion. The sentence for
/// each is in the message catalog and is chosen by the layer that shows it
/// ([CHATGPT-8](../../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The codes of a refusal that says something about the account, each with what it says.
///
/// Seven are read from another program's source and listed in OpenAI's documentation. One of the
/// seven, `subscription_sharing_unsupported_capability`, was seen from the service, as the
/// `error.code` of a 400, and the other six were not. The eighth,
/// `subscription_sharing_workplace_individual_usage_limit_exceeded`, is stated by other programs'
/// sources and a pull request of theirs, is not in the OpenAI pages and API description that were
/// read ([Known costs]), and was not seen. A code that is not listed, whatever it says, is not one
/// of these: the two codes that service uses for a condition that passes are left out on purpose.
///
/// [Known costs]: ../../../../docs/specs/chatgpt-sign-in.md#known-costs
pub(crate) const REFUSAL_CODES: &[(&str, Refusal)] = &[
    (
        "subscription_sharing_usage_limit_exceeded",
        Refusal::UsageLimit,
    ),
    (
        "subscription_sharing_user_not_eligible",
        Refusal::NotPermitted,
    ),
    (
        "subscription_sharing_unsupported_capability",
        Refusal::NotPermitted,
    ),
    (
        "subscription_sharing_route_not_supported",
        Refusal::NotPermitted,
    ),
    ("subscription_sharing_invalid_user", Refusal::NotPermitted),
    ("chatpass_v2_scope_not_authorized", Refusal::NotPermitted),
    (
        "chatpass_v2_invalid_authorization_context",
        Refusal::NotPermitted,
    ),
    // The limit a workspace administrator sets for a user of a ChatGPT Business plan.
    (
        "subscription_sharing_workplace_individual_usage_limit_exceeded",
        Refusal::UsageLimit,
    ),
];

/// What `code` says, where it is one of [`REFUSAL_CODES`], compared as a whole.
pub(crate) fn refusal_named(code: &str) -> Option<Refusal> {
    REFUSAL_CODES
        .iter()
        .find(|(listed, _)| *listed == code)
        .map(|(_, refusal)| *refusal)
}

/// The code the service gives a model the account does not offer, in the `error.code` of the
/// refusal's body.
pub(crate) const MODEL_NOT_OFFERED: &str = "model_not_found";

/// The `error.code` of the body of a refusal: an object whose `error` holds a string `code`.
///
/// A body of another shape has none. The refusals that carry only a `detail` sentence, and the ones
/// that hold `error` as a string, are such bodies, and what they say is left to their status.
fn error_code_in(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(body)
        .ok()?
        .pointer("/error/code")?
        .as_str()
        .map(str::to_string)
}

/// What the body of a refusal says: the `error.code` of an object, where it is a string and is one of
/// [`REFUSAL_CODES`].
///
/// A comparison made on a refusal's body, with [`model_not_offered_in`]. Nothing else in the body
/// is read, and nothing of it is kept.
pub(crate) fn refusal_in(body: &[u8]) -> Option<Refusal> {
    error_code_in(body).as_deref().and_then(refusal_named)
}

/// Whether the body of a refusal says the model is one the account does not offer: its
/// `error.code`, compared as a whole with [`MODEL_NOT_OFFERED`].
pub(crate) fn model_not_offered_in(body: &[u8]) -> bool {
    error_code_in(body).as_deref() == Some(MODEL_NOT_OFFERED)
}

/// What a failure event says, from the `code` the service wrote in it: the account's refusal where it
/// is one of [`REFUSAL_CODES`], and otherwise the failure the code stands for. `carrier` is given by
/// the arm of [`stream_event`] that routed the event, so it is this crate's own value and nothing is
/// read from the event to choose it.
fn failed(code: Option<&str>, carrier: Carrier) -> Decoded {
    match code.and_then(refusal_named) {
        Some(refusal) => Decoded::Event(Event::Refused(refusal, carrier)),
        None => Decoded::Event(Event::Failed(
            code.map_or(Failure::Unknown, failure_named),
            carrier,
        )),
    }
}

/// Which kind of event carried a failure.
///
/// A closed pair set by the arm of [`stream_event`] that read the event as a failure or a refusal,
/// one arm for `response.failed` and one for `error`. The word that reaches the diagnostic log is
/// this crate's own and is not derived from the event's text after the arm has run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrier {
    /// A `response.failed` event.
    Failed,
    /// An `error` event.
    Error,
}

impl Carrier {
    /// The word the diagnostic log says it with.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Error => "error",
        }
    }
}

/// The failure a code the service sent stands for.
///
/// Matched against the codes this API documents, and anything else is [`Failure::Unknown`]: what
/// the service wrote is never carried, because it is text a page could have written.
pub fn failure_named(code: &str) -> Failure {
    match code {
        "invalid_request_error" | "invalid_prompt" | "invalid_image" | "unsupported_value" => {
            Failure::InvalidRequest
        }
        "context_length_exceeded" => Failure::ContextFull,
        "insufficient_quota" => Failure::Billing,
        "rate_limit_exceeded" => Failure::RateLimit,
        "server_error" | "api_error" => Failure::Api,
        "overloaded" => Failure::Overloaded,
        "timeout" => Failure::Timeout,
        "content_filter" | "refusal" => Failure::Refusal,
        _ => Failure::Unknown,
    }
}

/// A call as the agent holds it, with its arguments as the string the model wrote.
pub fn call_from(id: &str, name: &str, arguments: &str) -> ToolCall {
    ToolCall {
        id: Some(id.to_string()),
        function: ToolCallFunction {
            name: name.to_string(),
            // A call that takes nothing arrives with no arguments written, and is an empty object.
            arguments: Some(if arguments.trim().is_empty() {
                "{}".to_string()
            } else {
                arguments.to_string()
            }),
        },
        extra_content: None,
    }
}

#[cfg(test)]
#[path = "../../test-support/refusal_codes.rs"]
mod refusal_codes;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Content, Part as ChatPart, Role};
    use serde_json::json;

    fn say(role: Role, text: &str) -> Message {
        match role {
            Role::System => Message::system(text),
            Role::User => Message::user(text),
            Role::Assistant => Message::assistant(text),
            Role::Tool => unreachable!("a result names the call it answers"),
        }
    }

    fn event(value: Value) -> Decoded {
        stream_event(&value)
    }

    /// A report states usage where it holds an input count and an output count. One with only one
    /// of them, or none, states none.
    ///
    /// Rejects: an absent count read as a stated zero, and a report stated from one count.
    #[test]
    fn a_usage_report_states_usage_only_where_it_holds_both_counts() {
        let stated = |usage: WireUsage| Usage::from(usage).usage_stated;
        assert!(!stated(WireUsage::default()));
        assert!(!stated(WireUsage {
            output_tokens: Some(7),
            ..WireUsage::default()
        }));
        assert!(!stated(WireUsage {
            input_tokens: Some(7),
            ..WireUsage::default()
        }));
        assert!(stated(WireUsage {
            input_tokens: Some(0),
            output_tokens: Some(0),
            ..WireUsage::default()
        }));
    }

    /// BACKEND-61: the body is the one this API states, with the two fields no request goes
    /// without. A body that streamed nothing, or asked the service to keep the conversation, is a
    /// request the host refuses or one that leaves the conversation where it cannot be deleted.
    #[test]
    fn a_request_is_the_body_this_api_states() {
        let messages = vec![
            say(Role::System, "Be terse."),
            say(Role::User, "hello"),
            say(Role::Assistant, "hi"),
            say(Role::User, "again"),
        ];
        let body = serde_json::to_value(request_from("gpt-example", &messages, None, None, None))
            .expect("encodes");
        assert_eq!(
            body,
            json!({
                "model": "gpt-example",
                "instructions": "Be terse.",
                "input": [
                    {"type": "message", "role": "user",
                     "content": [{"type": "input_text", "text": "hello"}]},
                    {"type": "message", "role": "assistant",
                     "content": [{"type": "output_text", "text": "hi"}]},
                    {"type": "message", "role": "user",
                     "content": [{"type": "input_text", "text": "again"}]},
                ],
                "stream": true,
                "store": false,
            })
        );
    }

    /// BACKEND-61: where a route takes the system prompt as a leading developer message, the prompt
    /// is the first `input` item with the role `developer` and the request carries no `instructions`.
    /// The turns follow in their own order, and `stream`, `store` and the other fields are as they
    /// are in the other shape. A request with no system prompt is the same in both shapes.
    ///
    /// Rejects: a body that keeps `instructions` beside the developer item, so the prompt is billed
    /// uncached and sent twice; a developer item placed after the first turn, where it is not a
    /// prefix; the prompt moved with a turn's role or an `output_text` part; a turn dropped or
    /// reordered; and a request with no prompt that gains an empty developer item.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_leading_developer_message_replaces_instructions_and_nothing_else() {
        let messages = vec![
            say(Role::System, "Be terse."),
            say(Role::User, "hello"),
            say(Role::Assistant, "hi"),
            say(Role::User, "again"),
        ];
        let plain =
            serde_json::to_value(request_from("m", &messages, None, None, None)).expect("encodes");
        let moved = serde_json::to_value(
            request_from("m", &messages, None, None, None).with_leading_developer_message(),
        )
        .expect("encodes");
        assert_eq!(
            moved,
            json!({
                "model": "m",
                "input": [
                    {"type": "message", "role": "developer",
                     "content": [{"type": "input_text", "text": "Be terse."}]},
                    {"type": "message", "role": "user",
                     "content": [{"type": "input_text", "text": "hello"}]},
                    {"type": "message", "role": "assistant",
                     "content": [{"type": "output_text", "text": "hi"}]},
                    {"type": "message", "role": "user",
                     "content": [{"type": "input_text", "text": "again"}]},
                ],
                "stream": true,
                "store": false,
            })
        );
        assert_eq!(plain["instructions"], json!("Be terse."));

        let bare = vec![say(Role::User, "hello")];
        assert_eq!(
            serde_json::to_value(
                request_from("m", &bare, None, None, None).with_leading_developer_message()
            )
            .expect("encodes"),
            serde_json::to_value(request_from("m", &bare, None, None, None)).expect("encodes"),
        );
    }

    /// The note the agent writes after the first prompt of a session begins with a count, and a
    /// prompt ending in a number followed by it would read as one number unless the note's part
    /// starts on a new paragraph.
    #[test]
    fn a_note_after_the_line_a_person_typed_is_a_part_on_a_new_paragraph() {
        let messages = vec![
            say(Role::User, "see issues/1106"),
            say(
                Role::User,
                "16 skills, of your own or the project's, are not listed above: a, b.",
            ),
        ];
        let body = serde_json::to_value(request_from("gpt-example", &messages, None, None, None))
            .expect("encodes");
        assert_eq!(body["input"].as_array().expect("input").len(), 1);
        let parts = body["input"][0]["content"].as_array().expect("parts");
        assert_eq!(parts[0]["text"], "see issues/1106");
        let note = parts[1]["text"].as_str().expect("a text part");
        assert!(note.starts_with("\n\n16 skills"), "{note:?}");
    }

    fn calling() -> Vec<Message> {
        let call = call_from("call_1", "add", r#"{"a":2,"b":3}"#)
            .as_request()
            .expect("a call with an id");
        vec![
            Message::user("add them"),
            Message::assistant_calling("one moment", vec![call]),
            Message::tool_result("call_1", "5"),
        ]
    }

    fn add_tool() -> Vec<Tool> {
        vec![Tool::function(
            "add",
            "Add two integers",
            json!({"type": "object", "properties": {"a": {"type": "integer"}}}),
        )]
    }

    /// A call recorded under a name this API does not take is sent under the fixed word, with its
    /// id, so the output item still answers it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_call_stored_under_a_name_no_wire_takes_is_sent_under_the_fixed_word() {
        let tools = add_tool();
        let call = call_from("call_1", "check the weather now", "{}")
            .as_request()
            .expect("a call with an id");
        let messages = vec![
            Message::user("go"),
            Message::assistant_calling("", vec![call]),
            Message::tool_result("call_1", "no such tool"),
        ];
        let body = serde_json::to_value(request_from("m", &messages, Some(&tools), None, None))
            .expect("encodes");
        let text = body["input"].to_string();
        assert!(text.contains("unknown_tool"), "{text}");
        assert!(!text.contains("check the weather now"), "{text}");
        assert!(text.contains("call_1"), "{text}");
    }

    /// BACKEND-61: a call and its result are items of their own, in the order they happened, and a
    /// tool is one flat object. A call nested in the assistant's message, or a tool under a
    /// `function` key, is a shape this API refuses.
    #[test]
    fn a_call_and_its_result_are_items_beside_the_messages() {
        let tools = add_tool();
        let body = serde_json::to_value(request_from("m", &calling(), Some(&tools), None, None))
            .expect("encodes");
        assert_eq!(
            body["input"],
            json!([
                {"type": "message", "role": "user",
                 "content": [{"type": "input_text", "text": "add them"}]},
                {"type": "message", "role": "assistant",
                 "content": [{"type": "output_text", "text": "one moment"}]},
                {"type": "function_call", "call_id": "call_1", "name": "add",
                 "arguments": "{\"a\":2,\"b\":3}"},
                {"type": "function_call_output", "call_id": "call_1", "output": "5"},
            ])
        );
        assert_eq!(
            body["tools"],
            json!([{"type": "function", "name": "add", "description": "Add two integers",
                    "parameters": {"type": "object", "properties": {"a": {"type": "integer"}}},
                    "strict": false}])
        );
        assert_eq!(body["tool_choice"], "auto");
    }

    /// BACKEND-61: a request offering no tool carries no tool fields and states its calls and
    /// results as text, which the shared walk does for every service that refuses a call block
    /// in a request that declares none.
    #[test]
    fn a_request_offering_no_tools_sends_no_tool_fields_and_its_calls_as_text() {
        let body =
            serde_json::to_value(request_from("m", &calling(), None, None, None)).expect("encodes");
        assert!(body.get("tools").is_none() && body.get("tool_choice").is_none());
        assert!(
            body["input"]
                .as_array()
                .expect("a list")
                .iter()
                .all(|item| item["type"] == "message"),
            "{body}"
        );
    }

    /// BACKEND-61: the level and its summary travel together, and only where a level was given.
    #[test]
    fn reasoning_is_the_level_and_a_summary_only_where_a_level_was_given() {
        let with = serde_json::to_value(request_from(
            "m",
            &[say(Role::User, "x")],
            None,
            Some(Effort::High),
            Some(4096),
        ))
        .expect("encodes");
        assert_eq!(
            with["reasoning"],
            json!({"effort": "high", "summary": "auto"})
        );
        assert_eq!(with["max_output_tokens"], 4096);

        let without =
            serde_json::to_value(request_from("m", &[say(Role::User, "x")], None, None, None))
                .expect("encodes");
        assert!(without.get("reasoning").is_none(), "{without}");
        assert!(without.get("max_output_tokens").is_none(), "{without}");
    }

    /// BACKEND-61: a picture is an `input_image` holding a data URI, and a document of a type this
    /// API takes is an `input_file` holding the same data URI under a filename made from its place
    /// in the turn, since a data URI names no file. The regression this rejects is a document of a
    /// type this API takes being dropped and never reaching the request.
    #[test]
    fn a_picture_crosses_as_a_data_uri_and_a_document_crosses_as_an_input_file() {
        let message = Message {
            content: Content::Parts(vec![
                ChatPart::Text {
                    text: "look".to_string(),
                },
                ChatPart::ImageUrl {
                    image_url: crate::protocol::ImageUrl {
                        url: "data:image/png;base64,AAAA".to_string(),
                    },
                },
                ChatPart::ImageUrl {
                    image_url: crate::protocol::ImageUrl {
                        url: "data:application/pdf;base64,BBBB".to_string(),
                    },
                },
            ]),
            ..Message::user("")
        };
        let body =
            serde_json::to_value(request_from("m", &[message], None, None, None)).expect("encodes");
        assert_eq!(
            body["input"][0]["content"],
            json!([
                {"type": "input_text", "text": "look"},
                {"type": "input_image", "image_url": "data:image/png;base64,AAAA"},
                {
                    "type": "input_file",
                    "filename": "document-2.pdf",
                    "file_data": "data:application/pdf;base64,BBBB",
                },
            ])
        );
    }

    /// BACKEND-61: a document of a type this API does not take as one is dropped, the way a
    /// picture of a type it does not take is dropped.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_document_of_a_type_this_api_does_not_take_is_dropped() {
        let message = Message {
            content: Content::Parts(vec![
                ChatPart::Text {
                    text: "look".to_string(),
                },
                ChatPart::ImageUrl {
                    image_url: crate::protocol::ImageUrl {
                        url: "data:application/zip;base64,BBBB".to_string(),
                    },
                },
            ]),
            ..Message::user("")
        };
        let body =
            serde_json::to_value(request_from("m", &[message], None, None, None)).expect("encodes");
        assert_eq!(
            body["input"][0]["content"],
            json!([{"type": "input_text", "text": "look"}])
        );
    }

    /// BACKEND-61: a refusal content part is read as a refusal and carries none of its words. It
    /// is announced by `response.refusal.delta` events or by a content part event, closed by
    /// `response.refusal.done`, and present in a finished message item. The regression it rejects is
    /// reading the part as nothing, which ends the turn as an empty reply, or keeping its words as
    /// the reply's.
    #[test]
    fn a_refusal_part_decodes_to_an_event_that_carries_no_words() {
        for payload in [
            json!({"type": "response.refusal.delta", "delta": "I can't help with that"}),
            json!({"type": "response.refusal.done", "refusal": "I can't help with that"}),
            json!({"type": "response.content_part.added", "output_index": 0, "content_index": 1,
                   "part": {"type": "refusal", "refusal": ""}}),
            json!({"type": "response.content_part.done", "output_index": 0, "content_index": 1,
                   "part": {"type": "refusal", "refusal": "I can't help with that"}}),
            json!({"type": "response.output_item.done", "output_index": 0,
                   "item": {"type": "message", "role": "assistant", "content": [
                       {"type": "output_text", "text": "ok"},
                       {"type": "refusal", "refusal": "I can't help with that"}]}}),
        ] {
            assert_eq!(
                event(payload.clone()),
                Decoded::Event(Event::Declined),
                "{payload}"
            );
        }
        for payload in [
            json!({"type": "response.output_item.done", "output_index": 0,
                   "item": {"type": "message", "content": [{"type": "output_text", "text": "ok"}]}}),
            json!({"type": "response.output_item.done", "output_index": 0,
                   "item": {"type": "message"}}),
            json!({"type": "response.content_part.added", "output_index": 0, "content_index": 0,
                   "part": {"type": "output_text", "text": ""}}),
            json!({"type": "response.content_part.done", "output_index": 0, "content_index": 0,
                   "part": {"type": "output_text", "text": "ok"}}),
        ] {
            assert_eq!(event(payload.clone()), Decoded::Ignored, "{payload}");
        }
        for payload in [
            json!({"type": "response.content_part.added", "output_index": 0}),
            json!({"type": "response.content_part.done", "part": {"refusal": "x"}}),
            json!({"type": "response.content_part.done", "part": {"type": 3}}),
            json!({"type": "response.refusal.delta", "delta": 7}),
            json!({"type": "response.refusal.delta"}),
            json!({"type": "response.refusal.done", "refusal": null}),
        ] {
            assert_eq!(event(payload.clone()), Decoded::Unreadable, "{payload}");
        }
    }

    /// BACKEND-61: the events that carry a reply decode to what they carry, including the one that
    /// is whole only in its `done` form.
    #[test]
    fn the_events_that_carry_a_reply_decode() {
        assert_eq!(
            event(json!({"type": "response.output_text.delta", "delta": "ok"})),
            Decoded::Event(Event::Text("ok".to_string()))
        );
        assert_eq!(
            event(json!({"type": "response.reasoning_summary_text.delta", "delta": "hm"})),
            Decoded::Event(Event::Thinking("hm".to_string()))
        );
        assert_eq!(
            event(
                json!({"type": "response.output_item.added", "output_index": 1,
                         "item": {"type": "function_call", "call_id": "c", "name": "add",
                                  "arguments": ""}})
            ),
            Decoded::Event(Event::CallBegun {
                index: 1,
                id: "c".to_string(),
                name: "add".to_string()
            })
        );
        assert_eq!(
            event(
                json!({"type": "response.function_call_arguments.delta", "output_index": 1,
                         "delta": "{\"a\""})
            ),
            Decoded::Event(Event::Arguments {
                index: 1,
                piece: "{\"a\"".to_string()
            })
        );
        assert_eq!(
            event(
                json!({"type": "response.output_item.done", "output_index": 1,
                         "item": {"type": "function_call", "call_id": "c", "name": "add",
                                  "arguments": "{\"a\":2}"}})
            ),
            Decoded::Event(Event::CallDone {
                index: 1,
                id: "c".to_string(),
                name: "add".to_string(),
                arguments: "{\"a\":2}".to_string()
            })
        );
    }

    /// BACKEND-61: the three ways a stream ends, each with the figures it reported. The final
    /// event's own `output` list is not read, since it is empty on the host that serves a ChatGPT
    /// account and a reply built from it would have nothing in it.
    #[test]
    fn a_stream_ends_in_one_of_three_events_and_reports_usage() {
        let usage = json!({"input_tokens": 23, "output_tokens": 5,
                           "input_tokens_details": {"cached_tokens": 4, "cache_write_tokens": 2},
                           "output_tokens_details": {"reasoning_tokens": 3}, "total_tokens": 28});
        let wire = WireUsage {
            input_tokens: Some(23),
            output_tokens: Some(5),
            input_tokens_details: Some(InputDetails {
                cached_tokens: Some(4),
                cache_write_tokens: Some(2),
            }),
            output_tokens_details: Some(OutputDetails {
                reasoning_tokens: Some(3),
            }),
        };
        for (kind, ending) in [
            ("response.completed", Ending::Completed),
            ("response.incomplete", Ending::Incomplete),
        ] {
            assert_eq!(
                event(
                    json!({"type": kind, "response": {"model": "m", "usage": usage,
                                                       "output": []}})
                ),
                Decoded::Event(Event::Ended {
                    ending,
                    usage: Some(wire),
                    model: Some("m".to_string()),
                    withheld: false,
                }),
                "{kind}"
            );
        }
        let usage = Usage::from(wire);
        assert_eq!(usage.prompt_tokens, 23);
        assert_eq!(usage.completion_tokens, 5);
        assert_eq!(usage.cached.read_tokens, 4);
        assert_eq!(usage.cached.written_tokens, 2);
        assert!(wire.reasoned());

        assert_eq!(
            event(json!({"type": "response.completed", "response": {"output": []}})),
            Decoded::Event(Event::Ended {
                ending: Ending::Completed,
                usage: None,
                model: None,
                withheld: false,
            }),
            "a final event with no usage is a reply whose cost was not stated"
        );
    }

    /// BACKEND-31: a cache figure stated as zero is a round that missed, and a details object that
    /// leaves both out, or states them as `null`, is a service that said nothing. A session record
    /// keeps a block for the first and none for the second, so the reader has to tell them apart.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stated_zero_is_a_cache_figure_and_an_absent_or_null_one_is_not() {
        for (details, stated) in [
            (json!({"cached_tokens": 0}), true),
            (json!({"cache_write_tokens": 0}), true),
            (json!({}), false),
            (
                json!({"cached_tokens": null, "cache_write_tokens": null}),
                false,
            ),
            (Value::Null, false),
        ] {
            let wire: WireUsage = serde_json::from_value(
                json!({"input_tokens": 9, "output_tokens": 1, "input_tokens_details": details}),
            )
            .expect("a usage object");
            let cached = Usage::from(wire).cached;
            assert_eq!(cached.stated, stated, "{details}");
            assert_eq!(
                (cached.read_tokens, cached.written_tokens),
                (0, 0),
                "{details}"
            );
        }
    }

    /// BACKEND-61: a failure is one of a closed set and never named by what the service wrote, so a
    /// code this does not know is `Unknown` and its text reaches nobody.
    #[test]
    fn a_reported_failure_is_one_of_a_closed_set_and_never_named_by_the_service() {
        let failed = |code: &str| {
            event(json!({"type": "response.failed",
                         "response": {"error": {"code": code, "message": "words a page wrote"}}}))
        };
        assert_eq!(
            failed("rate_limit_exceeded"),
            Decoded::Event(Event::Failed(Failure::RateLimit, Carrier::Failed))
        );
        assert_eq!(
            failed("server_error"),
            Decoded::Event(Event::Failed(Failure::Api, Carrier::Failed))
        );
        for (code, failure) in [
            ("invalid_request_error", Failure::InvalidRequest),
            ("context_length_exceeded", Failure::ContextFull),
            ("insufficient_quota", Failure::Billing),
            ("api_error", Failure::Api),
            ("overloaded", Failure::Overloaded),
            ("timeout", Failure::Timeout),
            ("content_filter", Failure::Refusal),
        ] {
            assert_eq!(
                failed(code),
                Decoded::Event(Event::Failed(failure, Carrier::Failed)),
                "{code}"
            );
        }
        assert_eq!(
            failed("a code nobody documented"),
            Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Failed))
        );
        assert_eq!(
            event(json!({"type": "error", "code": "insufficient_quota", "message": "x"})),
            Decoded::Event(Event::Failed(Failure::Billing, Carrier::Error))
        );
        assert_eq!(
            event(json!({"type": "response.failed", "response": {}})),
            Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Failed))
        );
    }

    /// DIAG-7: the kind of event that carried a failure or a refusal is set by the arm of
    /// `stream_event` that routed the event, `failed` for a `response.failed` and `error` for an
    /// `error`, whether the code is unlisted, listed as a failure or a refusal of the account. A
    /// decoder that swapped the two words in its arms, or that named the kind from anything but
    /// the arm, would fail this.
    #[test]
    fn the_kind_of_event_that_carried_a_failure_is_set_by_the_arm_that_read_it() {
        let unlisted = "private_code_nobody_documented";
        for (code, failure) in [
            (unlisted, Failure::Unknown),
            ("rate_limit_exceeded", Failure::RateLimit),
        ] {
            assert_eq!(
                event(json!({"type": "response.failed",
                             "response": {"error": {"code": code, "message": "x"}}})),
                Decoded::Event(Event::Failed(failure, Carrier::Failed)),
                "{code}"
            );
            assert_eq!(
                event(json!({"type": "error", "error": {"code": code, "message": "x"}})),
                Decoded::Event(Event::Failed(failure, Carrier::Error)),
                "{code}"
            );
        }
        assert_eq!(
            event(json!({"type": "response.failed", "response": {}})),
            Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Failed))
        );
        assert_eq!(
            event(json!({"type": "error"})),
            Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Error))
        );
        for (code, refusal) in REFUSAL_CODES {
            assert_eq!(
                event(json!({"type": "response.failed",
                             "response": {"error": {"code": code}}})),
                Decoded::Event(Event::Refused(*refusal, Carrier::Failed)),
                "{code}"
            );
            assert_eq!(
                event(json!({"type": "error", "code": code})),
                Decoded::Event(Event::Refused(*refusal, Carrier::Error)),
                "{code}"
            );
        }
        assert_eq!(Carrier::Failed.as_str(), "failed");
        assert_eq!(Carrier::Error.as_str(), "error");
    }

    use super::refusal_codes::{INVALID_USER, NOT_ELIGIBLE, USAGE_LIMIT, WORKPLACE_USAGE_LIMIT};

    /// CHATGPT-8: the codes that say something about the account are these eight, and the two usage
    /// limits are told apart from the six that say it may not be used this way. The two codes the
    /// same service uses for a condition that passes are not among them. A list that gave the
    /// workplace limit the sentence for an account that may not be used this way would not say the
    /// limit was reached, and one that left it out would have a 429 that names it waited out and
    /// asked for again.
    #[test]
    fn the_listed_codes_are_the_eight_the_clause_names_and_the_usage_limits_are_told_apart() {
        assert_eq!(
            REFUSAL_CODES,
            [
                (USAGE_LIMIT, Refusal::UsageLimit),
                (NOT_ELIGIBLE, Refusal::NotPermitted),
                (
                    "subscription_sharing_unsupported_capability",
                    Refusal::NotPermitted
                ),
                (
                    "subscription_sharing_route_not_supported",
                    Refusal::NotPermitted
                ),
                (INVALID_USER, Refusal::NotPermitted),
                ("chatpass_v2_scope_not_authorized", Refusal::NotPermitted),
                (
                    "chatpass_v2_invalid_authorization_context",
                    Refusal::NotPermitted
                ),
                (WORKPLACE_USAGE_LIMIT, Refusal::UsageLimit),
            ]
        );
    }

    /// CHATGPT-8: a refusal says something about the account only by its `error.code` being, as a
    /// whole, one of the listed codes, and what it says is what the code says. A code that merely
    /// resembles a listed one, a listed code written anywhere else in the body and a body that is not
    /// an object are not that.
    #[test]
    fn only_a_refusals_error_code_that_is_a_listed_code_says_something_of_the_account() {
        let coded = |code: &str| json!({"error": {"code": code}}).to_string();
        for (code, refusal) in REFUSAL_CODES {
            assert_eq!(refusal_in(coded(code).as_bytes()), Some(*refusal), "{code}");
        }
        let among_others = json!({"error": {"code": INVALID_USER, "message": "words", "type": "t"},
                                  "other": 1});
        assert_eq!(
            refusal_in(among_others.to_string().as_bytes()),
            Some(Refusal::NotPermitted)
        );

        for code in [
            "subscription_sharing_usage_unavailable",
            "subscription_sharing_user_unavailable",
            "subscription_sharing",
            "subscription_sharing_invalid_user_",
            " subscription_sharing_invalid_user",
            "Subscription_Sharing_Invalid_User",
            "subscription_sharing_workplace_usage_limit_exceeded",
            "subscription_sharing_workplace_individual_usage_limit",
            "subscription_sharing_workplace_individual_usage_limit_exceeded_",
            "rate_limit_exceeded",
            "",
        ] {
            assert_eq!(
                refusal_in(coded(code).as_bytes()),
                None,
                "{code:?} is not a listed code"
            );
        }

        for elsewhere in [
            json!({"code": INVALID_USER}),
            json!({"error": {"message": INVALID_USER}}),
            json!({"error": {"type": INVALID_USER}}),
            json!({"error": INVALID_USER}),
            json!({"detail": INVALID_USER}),
            json!({"error": {"code": [INVALID_USER]}}),
            json!({"error": {"code": 7}}),
            json!({"errors": [{"code": INVALID_USER}]}),
            json!({"response": {"error": {"code": INVALID_USER}}}),
            json!([{"error": {"code": INVALID_USER}}]),
            json!(INVALID_USER),
            json!(null),
        ] {
            assert_eq!(
                refusal_in(elsewhere.to_string().as_bytes()),
                None,
                "{elsewhere}"
            );
        }
        for body in [
            "",
            "not json",
            "{",
            "{\"error\":{\"code\":\"subscription_sharing_invalid_user",
        ] {
            assert_eq!(refusal_in(body.as_bytes()), None, "{body:?}");
        }
    }

    /// CHATGPT-8: the code of a model the account does not offer is `model_not_found`, as the clause
    /// writes it. It is read from `error.code` as a whole and says the model is refused, and it is not
    /// one of the codes that say something of the account, so the two are not mistaken for each other
    /// by a client that reads both. It is not read on a stream, where it has not been seen.
    #[test]
    fn the_code_of_a_model_the_account_does_not_offer_is_read_apart_from_the_accounts_refusals() {
        let coded = |code: &str| json!({"error": {"code": code}}).to_string();
        assert!(model_not_offered_in(coded("model_not_found").as_bytes()));
        assert_eq!(refusal_in(coded("model_not_found").as_bytes()), None);
        for (code, _) in REFUSAL_CODES {
            assert!(!model_not_offered_in(coded(code).as_bytes()), "{code}");
        }
        for code in [
            "model_not_found_",
            "Model_Not_Found",
            " model_not_found",
            "",
        ] {
            assert!(!model_not_offered_in(coded(code).as_bytes()), "{code:?}");
        }
        assert!(!model_not_offered_in(
            json!({"detail": "model_not_found"}).to_string().as_bytes()
        ));
        assert!(!model_not_offered_in(b"not json"));
        assert_eq!(
            event(json!({"type": "response.failed",
                         "response": {"error": {"code": "model_not_found"}}})),
            Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Failed))
        );
    }

    /// CHATGPT-8: a listed code reported on the stream is the account's refusal and no other failure,
    /// whichever event carries it, and the codes beside it that the same service uses for a condition
    /// that passes are failures it did not name.
    #[test]
    fn a_listed_code_reported_on_the_stream_is_a_refusal_and_no_other_failure() {
        for (code, refusal) in REFUSAL_CODES {
            assert_eq!(
                event(json!({"type": "response.failed",
                             "response": {"error": {"code": code, "message": "x"}}})),
                Decoded::Event(Event::Refused(*refusal, Carrier::Failed)),
                "{code}"
            );
            assert_eq!(
                event(json!({"type": "error", "code": code, "message": "x"})),
                Decoded::Event(Event::Refused(*refusal, Carrier::Error)),
                "{code}"
            );
        }
        for code in [
            "subscription_sharing_usage_unavailable",
            "subscription_sharing_user_unavailable",
        ] {
            assert_eq!(
                event(json!({"type": "response.failed", "response": {"error": {"code": code}}})),
                Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Failed)),
                "{code}"
            );
        }
    }

    /// CHATGPT-8: an `error` event names its code in the event itself, which is the form OpenAI's
    /// OpenAPI description states, or in an `error` object inside it, which is the form the service
    /// sent over its websocket and the one the readers of OpenAI's SDK and of Codex take. Where both
    /// are strings the object's is the code, as it is for those readers, and where the object holds
    /// none the event's own is. A reader of the event's own `code` alone reads no code in the form
    /// the service sent and reports an account's refusal as an unknown failure, one that preferred
    /// the event's own would read a different code for an event that holds both, and one that read
    /// the object's `type` where it has no code would report the frame the service sent with a null
    /// code as an invalid request.
    #[test]
    fn an_error_event_names_its_code_in_the_event_or_in_its_error_object_and_the_object_wins() {
        let nested = |code: Value| {
            event(json!({"type": "error", "status": 400,
                         "error": {"type": "invalid_request_error", "message": "x",
                                   "code": code, "param": null}}))
        };
        assert_eq!(
            nested(json!("insufficient_quota")),
            Decoded::Event(Event::Failed(Failure::Billing, Carrier::Error))
        );
        for (code, refusal) in REFUSAL_CODES {
            assert_eq!(
                nested(json!(code)),
                Decoded::Event(Event::Refused(*refusal, Carrier::Error)),
                "{code}"
            );
        }
        // What the service sent over its websocket for a request that named a listed model and no
        // input: an `error` object whose `type` is `invalid_request_error` and whose `code` is null,
        // and no code in the event. The `type` is a code this reader maps to a failure of its own,
        // so a reader that took it for the code where the object holds none would report an invalid
        // request.
        assert_eq!(
            nested(Value::Null),
            Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Error))
        );

        assert_eq!(
            event(json!({"type": "error", "code": USAGE_LIMIT, "message": "x"})),
            Decoded::Event(Event::Refused(Refusal::UsageLimit, Carrier::Error)),
            "the form the OpenAPI description states is still read"
        );
        assert_eq!(
            event(json!({"type": "error", "code": USAGE_LIMIT, "error": {"code": null}})),
            Decoded::Event(Event::Refused(Refusal::UsageLimit, Carrier::Error)),
            "an `error` object with no code leaves the event's own"
        );
        assert_eq!(
            event(json!({"type": "error", "code": USAGE_LIMIT, "error": {"code": 7}})),
            Decoded::Event(Event::Refused(Refusal::UsageLimit, Carrier::Error)),
            "an `error` object whose code is not a string leaves the event's own"
        );

        assert_eq!(
            event(json!({"type": "error", "code": "rate_limit_exceeded",
                         "error": {"code": USAGE_LIMIT}})),
            Decoded::Event(Event::Refused(Refusal::UsageLimit, Carrier::Error)),
            "the object's code wins over the event's"
        );
        assert_eq!(
            event(json!({"type": "error", "code": USAGE_LIMIT,
                         "error": {"code": "rate_limit_exceeded"}})),
            Decoded::Event(Event::Failed(Failure::RateLimit, Carrier::Error)),
            "the object's code wins over the event's, listed or not"
        );

        for none in [
            json!({"type": "error"}),
            json!({"type": "error", "error": "a string"}),
            json!({"type": "error", "error": {"message": USAGE_LIMIT}}),
            json!({"type": "error", "error": [{"code": USAGE_LIMIT}]}),
            json!({"type": "error", "response": {"error": {"code": USAGE_LIMIT}}}),
            json!({"type": "error", "detail": {"code": USAGE_LIMIT}}),
        ] {
            assert_eq!(
                event(none.clone()),
                Decoded::Event(Event::Failed(Failure::Unknown, Carrier::Error)),
                "{none}"
            );
        }
    }

    /// BACKEND-61: an event this does not know is ignored, and one it knows in a shape it cannot
    /// read is unreadable and not ignored, so a reply built from a malformed piece is refused
    /// rather than returned short.
    #[test]
    fn an_unknown_event_is_ignored_and_a_known_one_in_a_wrong_shape_is_not() {
        for ignored in [
            json!({"type": "response.created", "response": {}}),
            json!({"type": "response.metadata", "metadata": {}}),
            json!({"type": "response.output_item.added", "output_index": 0,
                   "item": {"type": "message", "role": "assistant", "content": []}}),
            json!({"type": "response.output_item.done", "output_index": 0,
                   "item": {"type": "reasoning", "summary": []}}),
            json!({"no": "type"}),
        ] {
            assert_eq!(event(ignored.clone()), Decoded::Ignored, "{ignored}");
        }
        for unreadable in [
            json!({"type": "response.output_text.delta", "delta": 7}),
            json!({"type": "response.output_item.done", "output_index": 0,
                   "item": {"type": "function_call", "name": "add"}}),
            json!({"type": "response.completed"}),
            json!({"type": "response.completed", "response": {"usage": {"input_tokens": "x"}}}),
        ] {
            assert_eq!(
                event(unreadable.clone()),
                Decoded::Unreadable,
                "{unreadable}"
            );
        }
    }

    /// BACKEND-61: a call that wrote no arguments is an empty object, which is what a tool taking
    /// none is called with.
    #[test]
    fn a_call_with_no_arguments_written_is_an_empty_object() {
        assert_eq!(
            call_from("c", "list", "").function.arguments.as_deref(),
            Some("{}")
        );
        assert_eq!(
            call_from("c", "list", r#"{"a":1}"#)
                .function
                .arguments
                .as_deref(),
            Some(r#"{"a":1}"#)
        );
    }
}
