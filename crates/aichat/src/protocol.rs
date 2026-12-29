//! Wire types for the OpenAI-compatible chat completions API.
//!
//! Only the fields this client uses are modelled. Unknown response fields are ignored
//! rather than rejected, so a server-side addition does not break the client.

use bravebot_config::{CacheLifetimes, CacheTtl};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The body fields that say which tools a chat-completions request offers or how the model may
/// call them. A model's `options` are not a source of tool lists, so a request built without tools
/// offers none. `functions` and `function_call` are the older spelling of the same pair, and
/// `parallel_tool_calls` only qualifies a list.
pub const TOOL_KEYS: [&str; 5] = [
    "tools",
    "tool_choice",
    "functions",
    "function_call",
    "parallel_tool_calls",
];

/// The body fields of a chat-completions or Responses request that switch on the service's own web
/// retrieval ([LABEL-8], [BACKEND-15]). A service that retrieves adds pages to the model's context,
/// so a model's `options` are not a source of them: a reply to a request carrying one is a function
/// of more than the context this process built, and would be labelled as if it were not.
///
/// The names were not checked against any provider's documentation, and no read date is claimed
/// for them. They are `web_search_options` and the `plugins` entry with the id `web`. A gateway's
/// other switches are not listed ([Known costs](../../../docs/specs/labels.md#known-costs)). The
/// `plugins` list is held back only for its entries with the id `web`, since the list also carries
/// plugins that retrieve nothing.
///
/// [LABEL-8]: ../../../docs/specs/labels.md#LABEL-8
/// [BACKEND-15]: ../../../docs/specs/backends.md#BACKEND-15
pub const RETRIEVAL_KEYS: [&str; 1] = ["web_search_options"];

/// The id of the web-search entry in the `plugins` list of a request body.
const WEB_PLUGIN: &str = "web";

/// What a model's option `key`, holding `value`, adds to the body of a chat-completions request:
/// nothing for a key naming the request's tools ([`TOOL_KEYS`]) or switching on the service's own
/// retrieval ([`RETRIEVAL_KEYS`]), the `plugins` list without its web-search entries, and the value
/// itself for every other key.
///
/// The decision reads the key, the `id` of each `plugins` entry and the shape of what the person
/// wrote in their settings, and nothing a reply or a page says. A `plugins` value that is not a
/// list is withheld whole, since an entry in it cannot be told from a web-search one, and a list
/// left empty adds no key.
pub(crate) fn merged_option(key: &str, value: &Value) -> Option<Value> {
    if TOOL_KEYS.contains(&key) {
        return None;
    }
    retrieval_option(key, value)
}

/// What a model's option `key`, holding `value`, adds to the body of a request once the service's
/// own web retrieval is left out: nothing for a key in [`RETRIEVAL_KEYS`], the `plugins` list
/// without its web-search entries, and the value itself for every other key.
///
/// The same decision as [`merged_option`] without the tool keys: the Responses client, whose own
/// fields are [`crate::responses::protocol::OWNED`], withholds the same retrieval switches as the
/// chat-completions client and nothing else. It reads the key, the `id` of each `plugins` entry and
/// the shape of the value, and no byte of a reply or a page.
pub(crate) fn retrieval_option(key: &str, value: &Value) -> Option<Value> {
    if RETRIEVAL_KEYS.contains(&key) {
        return None;
    }
    if key != "plugins" {
        return Some(value.clone());
    }
    let kept: Vec<Value> = value
        .as_array()?
        .iter()
        .filter(|entry| !names_web_plugin(entry))
        .cloned()
        .collect();
    (!kept.is_empty()).then_some(Value::Array(kept))
}

/// Whether an entry of `plugins` is the web-search plugin: an object whose `id` is [`WEB_PLUGIN`],
/// or the bare name, in either case.
fn names_web_plugin(entry: &Value) -> bool {
    let name = match entry {
        Value::String(name) => Some(name.as_str()),
        other => other.get("id").and_then(Value::as_str),
    };
    name.is_some_and(|name| name.eq_ignore_ascii_case(WEB_PLUGIN))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    /// The result of a call the assistant asked for.
    ///
    /// Distinct from a user message on purpose: a result that arrives as something the user
    /// said is a result that can be read as an instruction from them.
    Tool,
}

/// What a message carries.
///
/// A bare string for everything said in words, which is all but one of them, and a list of parts
/// when a message carries something that is not words. Attachments are the only thing that is not,
/// and an attachment always arrives beside the line the user typed, so the parts form is never a
/// picture on its own.
///
/// `Text` comes first in the untagged enum on purpose: a stored session records `content` as a
/// bare JSON string, so a record written before parts existed still reads back as one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    Parts(Vec<Part>),
}

/// One piece of a message that carries more than words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text { text: String },
    ImageUrl { image_url: ImageUrl },
}

/// Where an image part's bytes are.
///
/// A `data:` URI rather than a link, because the alternative is asking the endpoint to fetch a URL
/// the conversation chose, which is an effect with a routing field nobody endorsed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageUrl {
    pub url: String,
}

impl Content {
    /// The words, when this message is words and nothing else.
    ///
    /// `None` rather than an empty string for a message carrying parts, so a caller asking "does
    /// this start with the resume marker" cannot get a yes from a message that has no text at all.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Content::Text(text) => Some(text),
            Content::Parts(_) => None,
        }
    }

    /// The words in this message, with anything that is not words left out.
    ///
    /// For a transcript, where an attachment is drawn from what the interface recorded rather than
    /// from the bytes on the wire.
    pub fn text(&self) -> String {
        match self {
            Content::Text(text) => text.clone(),
            Content::Parts(parts) => parts
                .iter()
                .filter_map(|part| match part {
                    Part::Text { text } => Some(text.as_str()),
                    Part::ImageUrl { .. } => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

impl From<String> for Content {
    fn from(text: String) -> Self {
        Content::Text(text)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Content,
    /// Calls this assistant turn asked for, in the API's own field.
    ///
    /// Tool calls belong here rather than written out in `content`. Described in prose they
    /// become an example of what an assistant turn looks like, and a model with such an example
    /// in front of it writes the next one as prose too, which is a call that never runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallRequest>>,
    /// Which call a [`Role::Tool`] message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self::plain(Role::System, content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::plain(Role::User, content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::plain(Role::Assistant, content)
    }

    /// An assistant turn that asked for calls, with the calls in the field the API reads.
    pub fn assistant_calling(content: impl Into<String>, calls: Vec<ToolCallRequest>) -> Self {
        Self {
            role: Role::Assistant,
            content: Content::Text(content.into()),
            tool_calls: Some(calls),
            tool_call_id: None,
        }
    }

    /// The result of one call, answering it by id.
    pub fn tool_result(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: Content::Text(content.into()),
            tool_calls: None,
            tool_call_id: Some(call_id.into()),
        }
    }

    fn plain(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: Content::Text(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    /// A user turn carrying attachments beside what the user typed.
    ///
    /// The only constructor that produces parts. Everything else the driver sends is words.
    pub fn user_parts(parts: Vec<Part>) -> Self {
        Self {
            role: Role::User,
            content: Content::Parts(parts),
            tool_calls: None,
            tool_call_id: None,
        }
    }
}

/// A call being sent back to the model as part of the conversation.
///
/// Separate from [`ToolCall`], which is the shape one arrives in: what arrives may be missing
/// its arguments, and what is sent may not.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolCallRequest {
    pub id: String,
    /// Always "function", which is the only kind the API defines. Owned rather than borrowed so
    /// a stored conversation can be read back into one of these.
    #[serde(rename = "type", default = "function_kind")]
    pub kind: String,
    pub function: ToolCallRequestFunction,
    /// What the service attached to the call, sent back as it arrived.
    ///
    /// Vertex AI puts a thought signature here and refuses the next request without it. Opaque:
    /// nothing reads inside it. Absent for a call that arrived with none, and skipped then, so a
    /// record written before this field existed reads back as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_content: Option<Value>,
}

/// The name a call is stored and sent under when the name a model wrote is not one a wire takes.
///
/// Not the name of any tool this program offers, so a call stored under it is never dispatched
/// again, and a result that answers it is matched by id.
pub const UNKNOWN_TOOL: &str = "unknown_tool";

/// The longest tool name every wire takes (Bedrock and Anthropic stop at 64).
const MOST_TOOL_NAME: usize = 64;

/// Whether `name` is one every wire here takes as a tool name: 1 to 64 letters, digits, `_` and `-`.
pub fn is_wire_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MOST_TOOL_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// `name` where a wire takes it, and [`UNKNOWN_TOOL`] where it does not.
///
/// The only decision made from the name is whether it fits the pattern. The result is one of two
/// values, `name` unchanged or a fixed word, and the text of a name that does not fit goes nowhere.
/// A name is never cut to fit, since a cut name could name another tool.
pub fn wire_tool_name(name: &str) -> &str {
    if is_wire_tool_name(name) {
        name
    } else {
        UNKNOWN_TOOL
    }
}

/// Put [`wire_tool_name`] on every tool call in a chat completions body.
///
/// A conversation read back from a record, or built by an earlier version, may hold a call whose
/// name no wire takes, and the service refuses the whole request for it.
pub fn spell_tool_names(body: &mut Value) {
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    for message in messages {
        let Some(calls) = message.get_mut("tool_calls").and_then(Value::as_array_mut) else {
            continue;
        };
        for call in calls {
            let Some(name) = call.pointer_mut("/function/name") else {
                continue;
            };
            if name.as_str().is_some_and(|n| !is_wire_tool_name(n)) {
                *name = Value::String(UNKNOWN_TOOL.to_string());
            }
        }
    }
}

/// Take `extra_content` out of every tool call in a request body.
///
/// For a service that does not take it, which either ignores the member or refuses the request for
/// carrying it. The call itself stays.
pub fn remove_extra_content(body: &mut Value) {
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    for message in messages {
        let Some(calls) = message.get_mut("tool_calls").and_then(Value::as_array_mut) else {
            continue;
        };
        for call in calls {
            if let Some(call) = call.as_object_mut() {
                call.remove("extra_content");
            }
        }
    }
}

fn function_kind() -> String {
    "function".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolCallRequestFunction {
    pub name: String,
    /// A JSON object, as a string, which is how the API carries it in both directions. A record
    /// holding an empty string reads back as `{}`, so a resumed conversation sends what a new one
    /// would.
    #[serde(deserialize_with = "arguments_read_back")]
    pub arguments: String,
}

/// The arguments a call is sent back with: what the model gave where that is anything, and `{}`
/// where it gave nothing.
///
/// A model calling a tool that takes no arguments may send an empty string, and an empty string is
/// not JSON. A server rendering the conversation for the model can drop or garble a call carrying
/// one, and a planner that cannot see the call it made makes it again.
fn arguments_to_send(arguments: Option<&str>) -> String {
    match arguments {
        Some(raw) if !raw.trim().is_empty() => raw.to_string(),
        _ => "{}".to_string(),
    }
}

fn arguments_read_back<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    let raw = <String as Deserialize>::deserialize(deserializer)?;
    Ok(arguments_to_send(Some(&raw)))
}

/// A tool the model may call, in OpenAI's function-tool shape.
#[derive(Debug, Clone, Serialize)]
pub struct Tool {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub function: ToolFunction,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolFunction {
    pub name: String,
    pub description: String,
    /// JSON Schema for the arguments.
    pub parameters: Value,
}

impl Tool {
    pub fn function(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: Value,
    ) -> Self {
        Self {
            kind: "function",
            function: ToolFunction {
                name: name.into(),
                description: description.into(),
                parameters,
            },
        }
    }
}

/// How hard the model is asked to think before it answers.
///
/// Five levels rather than a token count. A count is a number about a model's internals that only
/// somebody who already knows the model can set, and the same figure means something different on
/// the next one; a word ranks the same way whatever answers.
///
/// Not content, and nothing derived from content. The word comes from a person picking off a list
/// they read, on the same footing as the model name beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    /// Every level, cheapest first, which is the order a picker offers them in.
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
    ];

    /// The word this level is sent and stored as.
    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
        }
    }

    /// The level a word names, or `None` for a word that names none of them.
    ///
    /// Case-insensitive, because this reads a word somebody typed or a file they may have edited,
    /// and `High` is the same request as `high`. Anything else is no choice at all rather than a
    /// choice of something: an unrecognised word must not become a request field.
    pub fn named(word: &str) -> Option<Effort> {
        let word = word.trim();
        Effort::ALL
            .into_iter()
            .find(|level| level.as_str().eq_ignore_ascii_case(word))
    }
}

/// The name the effort field goes out under, for a caller that has to take it back out of a body a
/// service refused.
///
/// A `rename` cannot be written in terms of a constant, so this repeats the word the field
/// serializes as and a test holds the two together.
pub const EFFORT_FIELD: &str = "reasoning_effort";

/// The name the sampling temperature goes out under. A test holds it to the name the field
/// serializes as.
pub const TEMPERATURE_FIELD: &str = "temperature";

#[derive(Debug, Clone, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    /// Asks for a usage report on the final chunk. Meaningless without `stream`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<StreamOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    /// How hard to think, in the name this protocol gives the field.
    ///
    /// Absent unless somebody asked for a level, so a build nobody has asked sends exactly what it
    /// sent before and every service keeps its own default.
    #[serde(rename = "reasoning_effort", skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    /// The sampling temperature a delegate's spawn call asked for.
    ///
    /// Absent unless somebody asked for one, so every other request goes out as it did before and
    /// every service keeps its own default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// The JSON Schema the reply must match, in the shape this protocol gives structured output.
    ///
    /// Absent unless the person running the task supplied a schema, so every other request goes out
    /// as it did before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<ResponseFormat>,
    /// Whether a later request sends this conversation again, which is what makes a breakpoint on
    /// the end of it worth the write it costs.
    ///
    /// Not a field this protocol has: it decides what the body asks to be cached rather than
    /// travelling in one.
    #[serde(skip)]
    pub conversation_is_sent_again: bool,
    /// The named option set a person picked for this model, which the client merges into the body
    /// as the model's `options` are ([BACKEND-45](../../../docs/specs/backends.md#BACKEND-45)).
    ///
    /// Not a field of the protocol: a name is looked up in the model's own `variants` and adds
    /// nothing where there is none.
    #[serde(skip)]
    pub variant: Option<String>,
}

/// The `response_format` field asking for a reply that matches a schema.
#[derive(Debug, Clone, Serialize)]
pub struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
    json_schema: NamedSchema,
}

#[derive(Debug, Clone, Serialize)]
struct NamedSchema {
    name: &'static str,
    schema: serde_json::Value,
}

impl ResponseFormat {
    /// The `generateContent` client sends the raw schema as `responseJsonSchema`, not this
    /// protocol's `response_format` wrapper.
    pub fn schema(&self) -> &serde_json::Value {
        &self.json_schema.schema
    }

    /// A reply that is one JSON value matching `schema`.
    pub fn json_schema(schema: serde_json::Value) -> Self {
        Self {
            kind: "json_schema",
            json_schema: NamedSchema {
                name: "reply",
                schema,
            },
        }
    }
}

/// Options that only apply to a streamed request.
#[derive(Debug, Clone, Serialize)]
pub struct StreamOptions {
    /// Without this a streamed response reports no usage at all, and the turn could not say what
    /// it cost.
    pub include_usage: bool,
}

impl ChatRequest {
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            model: model.into(),
            messages,
            stream: None,
            stream_options: None,
            tools: None,
            effort: None,
            temperature: None,
            response_format: None,
            conversation_is_sent_again: true,
            variant: None,
        }
    }

    /// The conversation in this request is given up once it answers, so nothing asks for a cache of
    /// it.
    ///
    /// A breakpoint on the end of it would ask a service to store a prefix nothing sends again, and
    /// a cache write is charged above the tokens it covers. The prompt in front of it is marked as
    /// any other request's is, being the same bytes every time this request is made.
    pub fn giving_up_its_conversation(mut self) -> Self {
        self.conversation_is_sent_again = false;
        self
    }

    pub fn with_tools(mut self, tools: Vec<Tool>) -> Self {
        self.tools = if tools.is_empty() { None } else { Some(tools) };
        self
    }

    /// The name of the tool this request offered as `name`, as the request spelt it.
    ///
    /// The copy returned is the request's rather than the argument, so a caller holding a name a
    /// reply wrote can pass on a name without passing on anything the reply spelt.
    pub fn offered(&self, name: &str) -> Option<String> {
        self.tools
            .iter()
            .flatten()
            .map(|tool| &tool.function.name)
            .find(|offered| offered.as_str() == name)
            .cloned()
    }

    /// Ask for a particular amount of thinking, or leave the service to its own default.
    pub fn with_effort(mut self, effort: Option<Effort>) -> Self {
        self.effort = effort;
        self
    }

    /// Ask for a particular sampling temperature, or leave the service to its own default.
    pub fn with_temperature(mut self, temperature: Option<f64>) -> Self {
        self.temperature = temperature;
        self
    }

    /// Ask with the named option set of the model, or with none.
    pub fn with_variant(mut self, variant: Option<String>) -> Self {
        self.variant = variant;
        self
    }

    /// Ask for a reply that matches a JSON Schema, or leave the reply free.
    pub fn with_response_format(mut self, format: Option<ResponseFormat>) -> Self {
        self.response_format = format;
        self
    }

    /// Ask for the reply in chunks, with a usage report at the end.
    ///
    /// The two go together: streaming without `include_usage` would trade the cost figure for the
    /// live one, and both are wanted.
    pub fn streamed(mut self) -> Self {
        self.stream = Some(true);
        self.stream_options = Some(StreamOptions {
            include_usage: true,
        });
        self
    }

    /// This request's body with the prefixes worth caching marked, for a service that reads a
    /// breakpoint.
    ///
    /// A `Value` rather than a second request type. Every field is serialized from this struct and
    /// only the marked messages' content and the last tool definition are written over, so a field
    /// added to a request cannot be forgotten here, which is the way a parallel wire struct goes
    /// wrong.
    ///
    /// The last tool definition carries a breakpoint of its own: the schemas are the same bytes in
    /// every project while the system prompt is not, so without it a session in another directory
    /// writes the schemas again along with the prompt (BACKEND-32).
    ///
    /// `lifetimes` says what each breakpoint asks for: `prefix` on the last tool and the system
    /// prompt, `conversation` on the last thing the user said and on the answer before it, `None`
    /// being the service's own default.
    pub fn marked_body(&self, lifetimes: CacheLifetimes) -> Result<Value, serde_json::Error> {
        let mut body = serde_json::to_value(self)?;
        if let Some(last) = body
            .get_mut("tools")
            .and_then(Value::as_array_mut)
            .and_then(|tools| tools.last_mut())
            .and_then(Value::as_object_mut)
        {
            last.insert(
                "cache_control".to_string(),
                serde_json::to_value(CacheControl::Ephemeral {
                    ttl: lifetimes.prefix.map(CacheTtl::wire),
                })?,
            );
        }
        let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
            return Ok(body);
        };
        for at in breakpoints(&self.messages, self.conversation_is_sent_again) {
            let ttl = match self.messages[at].role {
                Role::System => lifetimes.prefix,
                _ => lifetimes.conversation,
            };
            let content = serde_json::to_value(marked(&self.messages[at].content, ttl))?;
            if let Some(message) = messages.get_mut(at).and_then(Value::as_object_mut) {
                message.insert("content".to_string(), content);
            }
        }
        Ok(body)
    }

    /// Whether the body [`ChatRequest::marked_body`] builds with `lifetimes` states a lifetime on
    /// any breakpoint, which is what a refusal of a lifetime could be about.
    ///
    /// Decided from where the breakpoints go, which is the tool list and the roles and the last
    /// block of the marked messages, and never from what the words say.
    pub fn states_a_lifetime(&self, lifetimes: CacheLifetimes) -> bool {
        let marked = breakpoints(&self.messages, self.conversation_is_sent_again);
        let on_the_prompt = marked
            .iter()
            .any(|&at| matches!(self.messages[at].role, Role::System));
        let on_the_conversation = marked
            .iter()
            .any(|&at| !matches!(self.messages[at].role, Role::System));
        let on_the_prefix = self.tools.is_some() || on_the_prompt;
        (on_the_prefix && lifetimes.prefix.is_some())
            || (on_the_conversation && lifetimes.conversation.is_some())
    }
}

/// A breakpoint: everything up to and including the block carrying this may be answered out of
/// the service's cache.
///
/// `ephemeral` is the only kind the shape defines. It may carry a `ttl`, which a service that reads
/// the field keeps the prefix for and one that does not refuses the request over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CacheControl {
    Ephemeral {
        #[serde(skip_serializing_if = "Option::is_none")]
        ttl: Option<&'static str>,
    },
}

/// One content block on its way out, which unlike a [`Part`] can carry a breakpoint.
///
/// Separate from [`Part`] because a part is also what a stored session records, and a breakpoint
/// belongs to one request rather than to the conversation. Keeping the field out of the recorded
/// type is what stops a breakpoint reaching a session file, where it would be read back and sent
/// again in a request that never asked for one.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum MarkedPart<'a> {
    Text {
        text: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        cache_control: Option<CacheControl>,
    },
    ImageUrl {
        image_url: &'a ImageUrl,
    },
}

impl<'a> From<&'a Part> for MarkedPart<'a> {
    fn from(part: &'a Part) -> Self {
        match part {
            Part::Text { text } => MarkedPart::Text {
                text,
                cache_control: None,
            },
            Part::ImageUrl { image_url } => MarkedPart::ImageUrl { image_url },
        }
    }
}

/// Which messages carry a breakpoint: the system prompt, the last thing the user said, and the
/// last assistant message in front of it that has words.
///
/// Those are the prefixes that outlive a request. The system prompt and the tool schemas in
/// front of it are the same bytes every turn, and the conversation up to the last user turn is the
/// same bytes for every round of that turn, since what a round adds is a call and its result on
/// the end. So the rounds within one turn read the whole conversation back and pay only for what
/// they appended, and the next turn extends the cached prefix rather than starting one.
///
/// The last user turn is marked wherever it sits, so a round that ends in a call and its result
/// still carries the mark that the first round of the turn wrote.
///
/// The answer in front of the last user turn is where the cache entry for the previous turn is
/// written. The last user turn's own mark is not enough: the driver puts notes of its own between
/// an answer and the next thing a person types (a note on resuming, the session's directory), and
/// a note a later request no longer sends moves the user turn, so the bytes in front of it differ
/// from the next request's and the entry written at that mark is not read back. The previous turn's
/// call, result and answer sit after the last mark of the request before and are then written
/// again by every turn. A mark on the answer is in front of those notes, so the next turn reads
/// everything up to the answer and writes only what came after it. The message is the newest
/// assistant message in front of the last user turn that has words; a message with none has no
/// block to carry a mark and is passed over for the one before it.
///
/// A result is not marked. Marking one would mean sending a `tool` message's content as a list of
/// blocks, which not every service that reads this wire format accepts, and a service that rejects
/// it costs the system prompt's breakpoint too. A call after the last user turn is not marked
/// either: with the tool schemas the four marks are the schemas, the prompt, that answer and the
/// last user turn, which is as many as a service allows.
///
/// The choice of message is made from roles and positions and never from the words.
///
/// The conversation's own breakpoints go on only where a later request sends that conversation
/// again. A request that gives its exchange up once it answers would be paying a cache write, which
/// costs more than the tokens it covers, for a prefix nothing can read back.
fn breakpoints(messages: &[Message], conversation_is_sent_again: bool) -> Vec<usize> {
    let system = messages
        .iter()
        .rposition(|message| matches!(message.role, Role::System));
    let last = messages
        .iter()
        .rposition(|message| matches!(message.role, Role::User))
        .filter(|_| conversation_is_sent_again);
    let answer = last.and_then(|user| {
        messages[..user]
            .iter()
            .rposition(|message| matches!(message.role, Role::Assistant) && ends_in_words(message))
    });
    system
        .into_iter()
        .chain(last)
        .filter(|&at| ends_in_words(&messages[at]))
        .chain(answer)
        .collect()
}

/// Whether a message ends in words, which is what a breakpoint has to sit on.
///
/// A message ending in a picture is left unmarked rather than marked behind the picture: what a
/// service makes of a breakpoint on an image block is not a thing to guess at. An empty string is
/// no words at all.
fn ends_in_words(message: &Message) -> bool {
    match &message.content {
        Content::Text(text) => !text.is_empty(),
        Content::Parts(parts) => {
            matches!(parts.last(), Some(Part::Text { text }) if !text.is_empty())
        }
    }
}

/// The same content as blocks, with the breakpoint on the words it ends in.
fn marked(content: &Content, ttl: Option<CacheTtl>) -> Vec<MarkedPart<'_>> {
    let mut parts = match content {
        Content::Text(text) => vec![MarkedPart::Text {
            text,
            cache_control: None,
        }],
        Content::Parts(parts) => parts.iter().map(MarkedPart::from).collect(),
    };
    if let Some(MarkedPart::Text { cache_control, .. }) = parts.last_mut() {
        *cache_control = Some(CacheControl::Ephemeral {
            ttl: ttl.map(CacheTtl::wire),
        });
    }
    parts
}

/// A tool call the model asked for.
///
/// The arguments are model output, so they are untrusted. Nothing here may be treated as
/// routing without a human endorsement.
#[derive(Debug, Clone, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub id: Option<String>,
    pub function: ToolCallFunction,
    /// What the service attached to the call, which [`ToolCall::as_request`] sends back with it.
    #[serde(default)]
    pub extra_content: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    /// A JSON object, delivered as a string by the API.
    #[serde(default)]
    pub arguments: Option<String>,
}

impl ToolCall {
    /// The same call, in the shape it is sent back in.
    ///
    /// `None` where the server gave the call no id. An id is what a result is matched to, so a
    /// call without one cannot be replayed as a call at all.
    pub fn as_request(&self) -> Option<ToolCallRequest> {
        Some(ToolCallRequest {
            id: self.id.clone()?,
            kind: function_kind(),
            function: ToolCallRequestFunction {
                name: self.function.name.clone(),
                arguments: arguments_to_send(self.function.arguments.as_deref()),
            },
            extra_content: self.extra_content.clone(),
        })
    }

    /// Parse the arguments.
    ///
    /// Parsing changes representation, not trust: the values remain model-supplied and
    /// must still pass the gates before they can direct anything.
    pub fn arguments(&self) -> Result<Value, serde_json::Error> {
        match self.function.arguments.as_deref() {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw),
            _ => Ok(serde_json::json!({})),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ChatResponse {
    /// The model actually used. Absent on some error shapes, so it is optional.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub choices: Vec<Choice>,
    /// What the request cost. Absent on error shapes and from some servers.
    #[serde(default)]
    pub usage: Option<Usage>,
}

/// Tokens a request consumed, as the server counted them.
///
/// Reported rather than estimated: a local guess would drift from what the user is actually
/// billed for, and the point of showing it is to be honest about cost.
///
/// Read through [`RawUsage`], which keeps which fields the reply held, so that a standard field
/// that is absent is told from one that is `null` or zero ([BACKEND-31]).
///
/// [BACKEND-31]: ../../../docs/specs/backends.md#BACKEND-31
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(from = "RawUsage")]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// Of the prompt, how much of it the service did not have to read again.
    pub cached: Cached,
    /// What the service said the request cost, where it said ([SESSION-43]). Nothing is composed
    /// from the token counts: a reply that states no cost leaves this empty, which is not a cost
    /// of zero.
    ///
    /// [SESSION-43]: ../../../docs/specs/sessions.md#SESSION-43
    pub cost: Costs,
    /// Whether the service stated the prompt and completion counts above. False for a default,
    /// for a count taken from a receipt or a tally of the chunks that arrived, for a reply that
    /// stated only one of the two counts, and for a reply that held no usage at all, so a record
    /// can tell a figure the service gave from one that is not. Set where each protocol reads a
    /// usage object, and never from any other text of the reply. A sum is stated only where each
    /// request in it was: [`Usage::add`] takes an empty side as holding no request, and
    /// [`Usage::add_request`] sums two requests that were both made.
    ///
    /// Not written with the figures, as [`Cached::stated`] is not.
    pub usage_stated: bool,
}

/// The units a provider-reported cost is kept in. A closed set the driver names: a reply never
/// supplies the word, so nothing a service wrote is kept as text ([SESSION-43]).
///
/// [SESSION-43]: ../../../docs/specs/sessions.md#SESSION-43
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Currency {
    /// The service's own credits, which is what an OpenRouter reply states when it names no
    /// currency.
    Credits,
    /// United States dollars, where the usage object says `"currency": "USD"`.
    Usd,
}

impl Currency {
    /// The unit named by the `currency` field of a usage object, or `None` for any other word.
    /// An absent field is [`Currency::Credits`] and is decided by the caller.
    fn named(word: &str) -> Option<Self> {
        match word {
            "USD" => Some(Self::Usd),
            _ => None,
        }
    }
}

/// The provider-reported cost of some requests, one amount per currency, in millionths of the
/// currency ([SESSION-43]).
///
/// Fixed-point: an amount is a whole number of millionths, so no floating-point figure is kept or
/// summed. An amount is `None` where no reply stated one in that currency, which is told from
/// `Some(0)`, a reply that stated a cost of zero. Amounts of different currencies are never added
/// to each other.
///
/// [SESSION-43]: ../../../docs/specs/sessions.md#SESSION-43
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Costs {
    /// Millionths of a credit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credits_micros: Option<u64>,
    /// Millionths of a dollar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd_micros: Option<u64>,
    /// How many replies stated a cost. A total over fewer replies than there were requests is the
    /// part the provider reported, and is worded so.
    #[serde(skip_serializing_if = "is_zero")]
    pub replies: u64,
}

impl Costs {
    /// The most one reply may state, in whole currency units. A larger figure is read as not a
    /// cost and dropped, so a hostile number cannot take the sums to the top of the range.
    pub const LARGEST_UNITS: u64 = 1_000_000_000;

    /// One reply's cost of `micros` millionths in `currency`.
    pub fn of(micros: u64, currency: Currency) -> Self {
        let mut costs = Self {
            replies: 1,
            ..Self::default()
        };
        match currency {
            Currency::Credits => costs.credits_micros = Some(micros),
            Currency::Usd => costs.usd_micros = Some(micros),
        }
        costs
    }

    /// Whether no reply stated a cost.
    pub fn is_empty(&self) -> bool {
        self.replies == 0
    }

    /// The amount stated in `currency`, or `None` where no reply stated one.
    pub fn in_currency(&self, currency: Currency) -> Option<u64> {
        match currency {
            Currency::Credits => self.credits_micros,
            Currency::Usd => self.usd_micros,
        }
    }

    /// Add another sum, each currency to itself. Saturates, as every sum here does.
    pub fn add(&mut self, other: Costs) {
        let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
        };
        self.credits_micros = sum(self.credits_micros, other.credits_micros);
        self.usd_micros = sum(self.usd_micros, other.usd_micros);
        self.replies = self.replies.saturating_add(other.replies);
    }

    /// The amount a usage object states in its `cost` field, in millionths, or `None`.
    ///
    /// Only a JSON number that is finite, not negative and no larger than
    /// [`Costs::LARGEST_UNITS`] is a cost. A string, `null`, a boolean, an object, a negative
    /// number and one too large are all dropped.
    fn micros_of(stated: &serde_json::Value) -> Option<u64> {
        let number = stated.as_number()?;
        if let Some(whole) = number.as_u64() {
            return whole
                .le(&Self::LARGEST_UNITS)
                .then(|| whole.saturating_mul(1_000_000));
        }
        let units = number.as_f64()?;
        if !units.is_finite() || units < 0.0 || units > Self::LARGEST_UNITS as f64 {
            return None;
        }
        // At most 10^9 * 10^6, which is far inside `u64`, and not negative.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked finite, not negative and at most 10^9 above, so the product fits u64"
        )]
        let millionths = (units * 1_000_000.0).round() as u64;
        Some(millionths)
    }
}

/// A usage object as a reply wrote it, with a field's presence kept.
///
/// A standard field is `Some` where the reply held its key, whatever the value, so that
/// DeepSeek's `prompt_cache_hit_tokens` and `prompt_cache_miss_tokens` are read only where the
/// standard field is absent. A standard field that is present is validated:
/// `prompt_tokens` and `completion_tokens` are unsigned integers, `cached_tokens` is an unsigned
/// integer or `null`, and a reply that writes anything else fails.
#[derive(Deserialize)]
struct RawUsage {
    #[serde(default, deserialize_with = "when_present")]
    prompt_tokens: Option<u64>,
    #[serde(default, deserialize_with = "when_present")]
    completion_tokens: Option<u64>,
    /// `Some(None)` is a details object written as `null`.
    #[serde(default, deserialize_with = "when_present")]
    prompt_tokens_details: Option<Option<RawDetails>>,
    /// Read as JSON values and then as unsigned integers, so that a figure that is not one costs
    /// the figure and not the reply.
    #[serde(default)]
    prompt_cache_hit_tokens: Option<serde_json::Value>,
    #[serde(default)]
    prompt_cache_miss_tokens: Option<serde_json::Value>,
    /// What the service says the request cost, as a JSON value so that a figure that is not a
    /// number costs the figure and not the reply (SESSION-43).
    #[serde(default)]
    cost: Option<serde_json::Value>,
    /// The unit of `cost` where the reply names one, as a JSON value for the same reason.
    #[serde(default)]
    currency: Option<serde_json::Value>,
}

/// The figures a usage object nests under `prompt_tokens_details`, read by [`Usage::from`] so that
/// the rest of the agent reads one shape however a service stated them.
///
/// The read is `cached_tokens` and the write is `cache_write_tokens`, the two figures OpenAI's
/// published description of the usage block gives `prompt_tokens_details` ([BACKEND-31]). A service
/// that states no write, or states one that JSON does not write as an unsigned integer, reports a
/// write of zero. A service that charges for a cache write may report it in a shape of its own.
///
/// Every level is optional because a server may state the field and put `null` in it, which
/// `serde(default)` does not cover: that only answers for a field nobody sent. Refusing such a
/// reply would fail the whole turn over a figure this reads for information. The write is taken as
/// a JSON value and read as an unsigned integer afterwards for the same reason, so a gateway that
/// states it as text, a negative number, or a number written with a fraction or an exponent, such
/// as `90.0` or `9e1`, costs the figure and not the reply.
///
/// [BACKEND-31]: ../../../docs/specs/backends.md#BACKEND-31
#[derive(Deserialize)]
struct RawDetails {
    /// `Some(None)` is a figure written as `null`.
    #[serde(default, deserialize_with = "when_present")]
    cached_tokens: Option<Option<u64>>,
    #[serde(default)]
    cache_write_tokens: Option<serde_json::Value>,
}

/// Deserialize a field that is present, wrapping the value in `Some`.
///
/// `serde(default)` answers for a key nobody sent and this runs only for a key that was sent, so
/// `None` means absent and `null` is whatever `T` makes of it: a failure for `u64`, `None` for an
/// `Option`.
fn when_present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

impl From<RawUsage> for Usage {
    /// Standard fields decide wherever the reply held them. DeepSeek's two top-level counts are
    /// read for what the standard fields left absent: the hit as the cached read, where
    /// `prompt_tokens_details.cached_tokens` is absent, and the hit plus the miss as the prompt
    /// total, where `prompt_tokens` is absent and the sum does not overflow.
    fn from(raw: RawUsage) -> Self {
        let hit = raw
            .prompt_cache_hit_tokens
            .as_ref()
            .and_then(serde_json::Value::as_u64);
        let miss = raw
            .prompt_cache_miss_tokens
            .as_ref()
            .and_then(serde_json::Value::as_u64);
        let standard_read_present = match &raw.prompt_tokens_details {
            None => false,
            Some(None) => true,
            Some(Some(details)) => details.cached_tokens.is_some(),
        };
        let details = raw.prompt_tokens_details.flatten();
        let read = details
            .as_ref()
            .and_then(|details| details.cached_tokens)
            .flatten();
        let written = details
            .and_then(|details| details.cache_write_tokens)
            .and_then(|figure| figure.as_u64());
        let fallback = if standard_read_present { None } else { hit };
        // A cost is kept with the token counts it belongs to: a usage object that states no
        // `prompt_tokens` of its own adds no cost (SESSION-43). The unit is the closed word the
        // driver maps a `currency` field to, and a reply naming any other drops the figure.
        //
        // The figure is a number from a service. It is read here, in the same read of the
        // transport envelope as the token counts (`Policy::decode_transport` has released the
        // bytes before any caller reaches this). The value is kept or dropped by a validity
        // filter (finite, non-negative, at most 1e9, currency absent or USD) and no decision
        // depends on it otherwise.
        let cost = match (raw.prompt_tokens, raw.cost.as_ref()) {
            (Some(_), Some(stated)) => {
                let currency = match raw.currency.as_ref() {
                    None => Some(Currency::Credits),
                    Some(word) => word.as_str().and_then(Currency::named),
                };
                match (Costs::micros_of(stated), currency) {
                    (Some(micros), Some(currency)) => Costs::of(micros, currency),
                    _ => Costs::default(),
                }
            }
            _ => Costs::default(),
        };
        let prompt_tokens = raw.prompt_tokens.unwrap_or_else(|| match (hit, miss) {
            (Some(hit), Some(miss)) => hit.checked_add(miss).unwrap_or_default(),
            _ => 0,
        });
        // The counts are figures a reply states or does not. A usage object that holds only one
        // of the two, or nothing, states no usage. DeepSeek's hit and miss give the prompt count
        // only, so they need a completion count beside them as the standard prompt count does.
        let prompt_stated = raw.prompt_tokens.is_some() || (hit.is_some() && miss.is_some());
        let usage_stated = prompt_stated && raw.completion_tokens.is_some();
        Usage {
            prompt_tokens,
            cost,
            usage_stated,
            completion_tokens: raw.completion_tokens.unwrap_or_default(),
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: read.or(fallback).unwrap_or_default(),
                written_tokens: written.unwrap_or_default(),
                stated: read.is_some() || written.is_some() || fallback.is_some(),
            },
        }
    }
}

/// How much of a prompt a service answered out of its own cache.
///
/// A split of [`Usage::prompt_tokens`] rather than anything extra: both figures are already
/// inside it, because what was sent is what was sent whoever ended up reading it. Kept because
/// the total cannot say what a round cost. Reading a cached token is a fraction of the price of
/// reading a fresh one and writing one costs above it, so a session whose cache hit every round
/// and one whose cache missed every round report the same prompt and differ about tenfold in
/// money and in latency.
///
/// Both zero means a service that said nothing about a cache as much as it means a round that
/// missed. [`Cached::stated`] tells the two apart: it is set where the reply held a cache figure,
/// zero or not.
///
/// A session record keeps the sum of these figures over the session, in its token split, for a
/// reader of the file. The status panel does not read them back: a resumed session reports nothing
/// there until a turn has run in it, rather than a figure the process that measured it took with
/// it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cached {
    /// Served out of the cache instead of read.
    pub read_tokens: u64,
    /// Written into the cache on the way past, for the next request to read back.
    pub written_tokens: u64,
    /// Of `written_tokens`, what was written for the one-hour lifetime, which is charged at a higher
    /// rate than a five-minute write. Zero where the service states no split, so a write it does
    /// not split is read as the shorter one. Never more than `written_tokens`.
    #[serde(skip_serializing_if = "is_zero")]
    pub written_1h_tokens: u64,
    /// Whether the reply held either figure as a number, so that a round whose cache missed is
    /// told from a service that states no cache figure. Set by the reader of each protocol from the
    /// presence of the numeric fields it parses, and never from any other text of the reply.
    ///
    /// Not written with the figures: a session record says it by keeping the figures at all
    /// ([SESSION-11](../../../docs/specs/sessions.md#SESSION-11)).
    #[serde(skip)]
    pub stated: bool,
}

fn is_zero(figure: &u64) -> bool {
    *figure == 0
}

impl Cached {
    /// Add another request's figures, for a total over a turn or a session.
    ///
    /// Saturates at `u64::MAX`, since a gateway can state the largest number for either figure.
    /// The total is stated where either part was.
    pub fn add(&mut self, other: Cached) {
        self.read_tokens = self.read_tokens.saturating_add(other.read_tokens);
        self.written_tokens = self.written_tokens.saturating_add(other.written_tokens);
        self.written_1h_tokens = self
            .written_1h_tokens
            .saturating_add(other.written_1h_tokens)
            .min(self.written_tokens);
        self.stated |= other.stated;
    }

    /// Whether either figure has anything in it.
    pub fn any(&self) -> bool {
        self.read_tokens > 0 || self.written_tokens > 0
    }
}

/// How one request's cache figures classify, from [`Usage`] alone.
///
/// [`cache_miss_category`] reads [`Cached::stated`], [`Cached::read_tokens`] and
/// [`Usage::prompt_tokens`]. A provider name, reply prose and model text are not arguments,
/// so none of them can choose a category. DeepSeek hit and miss counts are already folded
/// into the prompt total and the cache read by [`Usage::from`], and this enum has no variant
/// for them.
///
/// [`CacheMissCategory::Unstated`] is a missing figure. [BACKEND-31] calls a missing figure
/// silence, and this category is not a miss. [`CacheMissCategory::NotACause`] is a stated
/// read that covers the prompt, including a read above the prompt. The name marks that this
/// outcome is not a cause, so a full hit is not [`CacheMissCategory::CauseNotDetermined`].
///
/// [BACKEND-31]: ../../../docs/specs/backends.md#BACKEND-31
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheMissCategory {
    /// The reply stated no cache figure.
    Unstated,
    /// The reply stated a cache read of zero. Nothing was served from cache.
    StatedZero,
    /// The reply stated a read above zero, and uncached prompt tokens remain.
    /// No driver-owned fact explains the remainder.
    CauseNotDetermined,
    /// A stated read that covers the prompt. Not a cause.
    NotACause,
}

/// Classify one request from the usage the protocol parser already built.
///
/// A stated read of zero is [`CacheMissCategory::StatedZero`] even when the prompt is also
/// zero. A remainder of zero checked first would call that pair a full hit, and a stated
/// zero is a miss with a local cause whatever the prompt total is.
pub fn cache_miss_category(usage: &Usage) -> CacheMissCategory {
    cache_miss_category_excluding(usage, 0)
}

/// The most tokens [`instruction_estimate`] returns, so that a long instruction value cannot
/// stand for a larger part of the prompt than any model reads.
pub const MAX_INSTRUCTION_ESTIMATE: u64 = 200_000;

/// An estimate of the tokens a top-level instruction value takes, from its length in bytes alone.
///
/// One token for every four bytes, rounded up, and never above [`MAX_INSTRUCTION_ESTIMATE`]. The
/// words are not read, so nothing the instructions say can change it.
pub fn instruction_estimate(instructions_len: usize) -> u64 {
    u64::try_from(instructions_len.div_ceil(4))
        .unwrap_or(MAX_INSTRUCTION_ESTIMATE)
        .min(MAX_INSTRUCTION_ESTIMATE)
}

/// Whether the model name declares a GPT release of 6.2 or later, the ones whose Responses
/// top-level instructions the service never caches.
///
/// Reads only the configured name: the digits after `gpt-`, as `major.minor` or `major` alone
/// (which is minor 0). A prefix up to the last `/` is ignored. A name that does not begin
/// `gpt-<digits>` is not a release, so `gpt-5.6-luna`, `gpt-6-astra` and `gpt-6.1-sol` are not
/// and `gpt-6.2-sol`, `gpt-6.10` and `gpt-7` are.
pub fn instructions_uncached_for(model: &str) -> bool {
    let name = model.rsplit('/').next().unwrap_or(model);
    let Some(rest) = name.strip_prefix("gpt-") else {
        return false;
    };
    let mut digits = rest.split(|c: char| !(c.is_ascii_digit() || c == '.'));
    let release = digits.next().unwrap_or_default();
    let (major, minor) = release.split_once('.').unwrap_or((release, "0"));
    let (Ok(major), Ok(minor)) = (major.parse::<u32>(), minor.parse::<u32>()) else {
        return false;
    };
    (major, minor) >= (6, 2)
}

/// Classify one request whose prompt held `uncacheable` tokens the service never caches.
///
/// This is the one place a classification reads a figure other than the request's own `Usage`
/// ([SESSION-41]). The figure is [`instruction_estimate`] of the top-level instructions of a
/// GPT-6.2 or later Responses request, which only that client sets from its own request and its
/// configured model name. It is taken off the prompt before a stated read is compared with it, so
/// a read that covers the rest is [`CacheMissCategory::NotACause`]. A stated read of zero stays
/// [`CacheMissCategory::StatedZero`], and a figure of zero is the classification of
/// [`cache_miss_category`].
///
/// [SESSION-41]: ../../../docs/specs/sessions.md#SESSION-41
pub fn cache_miss_category_excluding(usage: &Usage, uncacheable: u64) -> CacheMissCategory {
    if !usage.cached.stated {
        return CacheMissCategory::Unstated;
    }
    if usage.cached.read_tokens == 0 {
        return CacheMissCategory::StatedZero;
    }
    let eligible = usage.prompt_tokens.saturating_sub(uncacheable);
    if eligible.saturating_sub(usage.cached.read_tokens) > 0 {
        return CacheMissCategory::CauseNotDetermined;
    }
    CacheMissCategory::NotACause
}

/// Local counts of cache-miss categories over requests.
///
/// Five numbers, not a log. [`CacheMissCounts::record`] classifies one [`Usage`] through
/// [`cache_miss_category`] and adds that count, and for a miss the uncached prompt tokens. It
/// takes no provider name, reply text or model text, calls no model, and builds no string a
/// planner is sent. An old JSON object that lacks this struct or a field reads as zeros.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheMissCounts {
    /// Requests whose reply stated no cache figure. Not a miss, and in neither denominator.
    #[serde(default)]
    pub unstated: u64,
    /// Requests that stated a cache read of zero.
    #[serde(default)]
    pub stated_zero: u64,
    /// Requests that stated a read above zero with prompt tokens left over.
    #[serde(default)]
    pub cause_not_determined: u64,
    /// Uncached prompt tokens of stated-zero misses: prompt minus cache read, saturating.
    #[serde(default)]
    pub stated_zero_uncached: u64,
    /// Uncached prompt tokens of cause-not-determined misses, the same remainder less the
    /// instruction estimate where one applied.
    #[serde(default)]
    pub cause_not_determined_uncached: u64,
    /// Requests classified with an instruction estimate taken off the prompt: a GPT-6.2 or later
    /// Responses request with top-level instructions and a stated read above zero. Not a miss.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub instruction_requests: u64,
    /// The estimated tokens of those requests' instructions, which the service bills uncached
    /// and which are in neither uncached figure above.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub instruction_uncached: u64,
}

impl CacheMissCounts {
    /// Add one request. An unstated figure increments only [`Self::unstated`]. A stated full hit
    /// adds nothing. Each add saturates at `u64::MAX`.
    pub fn record(&mut self, usage: &Usage) {
        self.record_excluding(usage, 0);
    }

    /// Add one request whose prompt held an estimated `uncacheable` instruction amount
    /// ([`cache_miss_category_excluding`]). A request with no such amount, or that stated no read
    /// above zero, is counted as [`Self::record`] counts it.
    pub fn record_excluding(&mut self, usage: &Usage, uncacheable: u64) {
        let applied = if usage.cached.stated && usage.cached.read_tokens > 0 {
            uncacheable.min(usage.prompt_tokens)
        } else {
            0
        };
        if applied > 0 {
            self.instruction_requests = self.instruction_requests.saturating_add(1);
            self.instruction_uncached = self.instruction_uncached.saturating_add(applied);
        }
        let uncached = usage
            .prompt_tokens
            .saturating_sub(applied)
            .saturating_sub(usage.cached.read_tokens);
        match cache_miss_category_excluding(usage, applied) {
            CacheMissCategory::Unstated => {
                self.unstated = self.unstated.saturating_add(1);
            }
            CacheMissCategory::StatedZero => {
                self.stated_zero = self.stated_zero.saturating_add(1);
                self.stated_zero_uncached = self.stated_zero_uncached.saturating_add(uncached);
            }
            CacheMissCategory::CauseNotDetermined => {
                self.cause_not_determined = self.cause_not_determined.saturating_add(1);
                self.cause_not_determined_uncached =
                    self.cause_not_determined_uncached.saturating_add(uncached);
            }
            CacheMissCategory::NotACause => {}
        }
    }

    /// Stated-zero misses plus cause-not-determined misses.
    ///
    /// Unstated requests and stated full hits are out of this denominator.
    pub fn misses(&self) -> u64 {
        self.stated_zero.saturating_add(self.cause_not_determined)
    }

    /// Uncached prompt tokens of the misses in [`Self::misses`].
    pub fn uncached_tokens(&self) -> u64 {
        self.stated_zero_uncached
            .saturating_add(self.cause_not_determined_uncached)
    }

    /// Cause-not-determined misses, the numerator of the miss share.
    pub fn unexplained_misses(&self) -> u64 {
        self.cause_not_determined
    }

    /// Uncached prompt tokens of cause-not-determined misses, the numerator of the token share.
    pub fn unexplained_uncached_tokens(&self) -> u64 {
        self.cause_not_determined_uncached
    }

    /// Unexplained share of misses, in tenths of a percent.
    ///
    /// `None` when there are no misses, so a zero denominator is not divided. A share of 0 of N
    /// is `Some(0)`. The division is integer, so 1 of 3 is 333, not 334, and the result is cut
    /// so it cannot exceed 1000.
    pub fn unexplained_of_misses_permille(&self) -> Option<u64> {
        let denominator = self.misses();
        (denominator > 0).then(|| share_permille(self.unexplained_misses(), denominator))
    }

    /// Unexplained share of uncached prompt tokens, in tenths of a percent.
    ///
    /// `None` when no miss left uncached tokens. Same truncation as
    /// [`Self::unexplained_of_misses_permille`].
    pub fn unexplained_of_uncached_permille(&self) -> Option<u64> {
        let denominator = self.uncached_tokens();
        (denominator > 0).then(|| share_permille(self.unexplained_uncached_tokens(), denominator))
    }

    /// Add counts already taken on another total. Does not classify a request.
    pub fn add(&mut self, other: Self) {
        self.unstated = self.unstated.saturating_add(other.unstated);
        self.stated_zero = self.stated_zero.saturating_add(other.stated_zero);
        self.cause_not_determined = self
            .cause_not_determined
            .saturating_add(other.cause_not_determined);
        self.stated_zero_uncached = self
            .stated_zero_uncached
            .saturating_add(other.stated_zero_uncached);
        self.cause_not_determined_uncached = self
            .cause_not_determined_uncached
            .saturating_add(other.cause_not_determined_uncached);
        self.instruction_requests = self
            .instruction_requests
            .saturating_add(other.instruction_requests);
        self.instruction_uncached = self
            .instruction_uncached
            .saturating_add(other.instruction_uncached);
    }

    /// Whether every count is zero, so a record can leave the field out.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `numerator * 1000 / denominator`, cut at 1000.
///
/// `denominator` is above zero. Integer division truncates, so a remainder never rounds up.
fn share_permille(numerator: u64, denominator: u64) -> u64 {
    let rate = u128::from(numerator) * 1000 / u128::from(denominator);
    u64::try_from(rate).unwrap_or(1000).min(1000)
}

impl Usage {
    /// Add another request's cost without treating the sum as a prompt measurement.
    ///
    /// Every sum saturates at `u64::MAX`, since a gateway states the counts and can state the
    /// largest number for any of them. A sum that wrapped would be a small wrong figure, and one
    /// that panicked would end the program over a figure that only feeds accounting.
    ///
    /// A sum is stated only where each request in it was. A side that holds no figure of any
    /// kind, such as the default a total starts from or a check that made no request, holds no
    /// request, so the other side's flag is kept. A reply that stated nothing and measured
    /// nothing cannot be told from that, so a total that starts from such a reply and adds a
    /// stated one is stated. [`Usage::add_request`] sums requests that were both made.
    pub fn add(&mut self, other: Self) {
        let stated = match (self.holds_no_figure(), other.holds_no_figure()) {
            (_, true) => self.usage_stated,
            (true, false) => other.usage_stated,
            (false, false) => self.usage_stated && other.usage_stated,
        };
        self.prompt_tokens =
            bravebot_core::saturating_token_sum(self.prompt_tokens, other.prompt_tokens);
        self.completion_tokens =
            bravebot_core::saturating_token_sum(self.completion_tokens, other.completion_tokens);
        self.cached.add(other.cached);
        self.cost.add(other.cost);
        self.usage_stated = stated;
    }

    /// Add the usage of another request that was made, which is stated only where this one and
    /// the other both are. A request whose reply held no usage is a request that stated none, so
    /// unlike [`Usage::add`] an empty side is not skipped.
    pub fn add_request(&mut self, other: Self) {
        let stated = self.usage_stated && other.usage_stated;
        self.add(other);
        self.usage_stated = stated;
    }

    /// Whether no count, cache figure or cost is held, whatever the stated flag says.
    fn holds_no_figure(&self) -> bool {
        self.prompt_tokens == 0
            && self.completion_tokens == 0
            && self.cached == Cached::default()
            && self.cost == Costs::default()
    }

    /// Everything this request cost, in and out. Saturates at `u64::MAX`, as `add` does.
    pub fn total(&self) -> u64 {
        bravebot_core::saturating_token_sum(self.prompt_tokens, self.completion_tokens)
    }
}

#[derive(Debug, Deserialize)]
pub struct Choice {
    #[serde(default)]
    pub message: Option<ResponseMessage>,
    #[serde(default)]
    pub finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ResponseMessage {
    #[serde(default)]
    pub content: Option<String>,
    /// Present when the model asked to call tools.
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCall>>,
}

impl ChatResponse {
    /// Tool calls from the first choice, if the model asked for any.
    pub fn tool_calls(&self) -> &[ToolCall] {
        self.choices
            .first()
            .and_then(|c| c.message.as_ref())
            .and_then(|m| m.tool_calls.as_deref())
            .unwrap_or(&[])
    }

    /// The first choice's text, if the response carried any.
    pub fn first_content(&self) -> Option<String> {
        self.choices.first()?.message.as_ref()?.content.clone()
    }

    /// What this response reported costing. Zero when the server said nothing.
    pub fn usage(&self) -> Usage {
        self.usage.unwrap_or_default()
    }
}

/// One chunk of a streamed completion.
///
/// Same envelope as [`ChatResponse`] but carrying `delta` instead of `message`, and with every
/// field optional: a chunk may be text, part of a tool call, a usage report, or nothing at all.
#[derive(Debug, Deserialize)]
pub struct ChatChunk {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub choices: Vec<ChunkChoice>,
    /// Present only on the final chunk, and only when usage was requested.
    #[serde(default)]
    pub usage: Option<Usage>,
    /// What the backend counted the request at, in its own final event.
    ///
    /// The deployed server does not answer `include_usage` with an OpenAI `usage` block. It sends
    /// a `brave-chat.contentReceipt` event instead, whose `total_tokens` is the input it counted
    /// after its own trimming. That is the only figure either side has for how large a request
    /// was, so it is read here rather than left on the floor: without it every prompt count in
    /// this crate is zero, which reads as a measurement and is not one.
    #[serde(default)]
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct ChunkChoice {
    #[serde(default)]
    pub delta: Option<Delta>,
    #[serde(default)]
    pub finish_reason: Option<String>,
}

/// What changed in this chunk.
#[derive(Debug, Deserialize)]
pub struct Delta {
    #[serde(default)]
    pub content: Option<String>,
    /// The model's working, for a service that sends it beside the text rather than inside it.
    ///
    /// Not asked for: nothing in a request makes a model send it, so this is whatever a service
    /// volunteers. Read for the screen's thinking view and nothing else (BACKEND-59). A value that
    /// is not text is read as nothing, since refusing the reply would fail the whole turn over a
    /// field this reads for display.
    #[serde(default, deserialize_with = "text_or_nothing")]
    pub reasoning_content: Option<String>,
    /// Tool calls arrive in fragments, each naming the index it belongs to.
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCallDelta>>,
}

fn text_or_nothing<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

/// A fragment of a tool call.
///
/// The API splits one call across many chunks: the first usually carries the id and name, and the
/// arguments arrive a few characters at a time. `index` says which call is being extended, since
/// a model may request several at once.
#[derive(Debug, Deserialize)]
pub struct ToolCallDelta {
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub function: Option<ToolCallFunctionDelta>,
    #[serde(default)]
    pub extra_content: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct ToolCallFunctionDelta {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arguments: Option<String>,
}

/// A completion assembled from streamed chunks.
///
/// Accumulating is bookkeeping, not interpretation: text is concatenated in arrival order and
/// argument fragments are joined per index. Nothing here reads the content to decide anything, so
/// the result is exactly what a non-streamed response would have carried.
#[derive(Debug, Default)]
pub struct StreamAccumulator {
    content: String,
    model: Option<String>,
    usage: Option<Usage>,
    /// What the backend said the request came to, where it said so in its own shape.
    receipt: Option<u64>,
    /// Calls under construction, keyed by the index the server gave them.
    calls: Vec<(usize, PartialCall)>,
    /// Chunks carrying text, which is the only honest live measure of output before the server
    /// reports its own count.
    content_chunks: u64,
    /// Chunks carrying a piece of a tool argument, counted toward the live figure and never toward
    /// what the reply is charged.
    argument_chunks: u64,
    /// The words of the model's thinking not yet handed to the caller's screen.
    ///
    /// Emptied at every report, so it holds one read's worth, and kept apart from `content`, which
    /// is the reply. It adds nothing to the count, which is of what the reply is made of.
    thinking: String,
    /// Whether the server said the reply was over, rather than the bytes merely stopping.
    ended: bool,
}

#[derive(Debug, Default)]
struct PartialCall {
    id: Option<String>,
    extra_content: Option<Value>,
    name: String,
    arguments: String,
}

impl StreamAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fold one chunk in.
    pub fn push(&mut self, chunk: ChatChunk) {
        if self.model.is_none() {
            self.model = chunk.model;
        }
        // Usage arrives once, on the final chunk, and is authoritative over anything counted here.
        if chunk.usage.is_some() {
            self.usage = chunk.usage;
        }
        // The other shape the same fact arrives in. Kept apart from `usage` because it reports
        // the input only: treating it as a usage block would say the reply was zero tokens long
        // and throw away the live count that had been on the screen all the way through.
        if let Some(total) = chunk.total_tokens {
            self.receipt = Some(total);
        }

        for choice in chunk.choices {
            // One of the two ways this protocol says a reply is finished. Recorded before the
            // delta is looked at, because the frame carrying it often carries nothing else.
            if choice.finish_reason.is_some() {
                self.ended = true;
            }

            let Some(delta) = choice.delta else { continue };

            if let Some(text) = delta.content
                && !text.is_empty()
            {
                self.content.push_str(&text);
                self.content_chunks += 1;
            }

            if let Some(words) = delta.reasoning_content {
                self.thinking.push_str(&words);
            }

            for fragment in delta.tool_calls.unwrap_or_default() {
                let call = match self.calls.iter_mut().find(|(i, _)| *i == fragment.index) {
                    Some((_, call)) => call,
                    None => {
                        self.calls.push((fragment.index, PartialCall::default()));
                        &mut self.calls.last_mut().expect("just pushed").1
                    }
                };
                // A gateway may repeat the id on a later fragment, and some send it empty. An
                // empty id names nothing, so it never replaces one already collected.
                if let Some(id) = fragment.id
                    && !id.is_empty()
                {
                    call.id = Some(id);
                }
                if fragment.extra_content.is_some() {
                    call.extra_content = fragment.extra_content;
                }
                if let Some(function) = fragment.function {
                    if let Some(name) = function.name {
                        call.name.push_str(&name);
                    }
                    if let Some(arguments) = function.arguments
                        && !arguments.is_empty()
                    {
                        call.arguments.push_str(&arguments);
                        self.argument_chunks += 1;
                    }
                }
            }
        }
    }

    /// The reply so far.
    pub fn content(&self) -> &str {
        &self.content
    }

    /// The thinking that arrived since it was last taken, for a screen to draw on request.
    ///
    /// No part of [`StreamAccumulator::content`] or of what [`StreamAccumulator::finish`] returns,
    /// so what is recorded and what a later request carries is the reply alone.
    pub fn take_thinking(&mut self) -> String {
        std::mem::take(&mut self.thinking)
    }

    /// Note that the stream reached its end-of-reply marker.
    ///
    /// Separate from [`StreamAccumulator::push`] because the marker is not a chunk: it is a
    /// payload this protocol spells `[DONE]`, and the decoder is what recognises it.
    pub fn mark_ended(&mut self) {
        self.ended = true;
    }

    /// Whether the server said the reply was over.
    ///
    /// A server that finished and a server that hung up halfway both leave the caller at the end
    /// of the bytes, so the difference cannot come from the bytes running out. It has to come
    /// from something the server said, and in this protocol there are two such things: a finish
    /// reason on a choice, and the end-of-stream payload. Either will do, because a server may
    /// send one without the other, and the deployed backend sends only the second.
    ///
    /// Every streaming protocol has a marker of this kind, so a client for a different one
    /// answers the same question from whatever its own marker is.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Output tokens as best they can be known right now.
    ///
    /// The server's own count once it has reported one, and until then the number of chunks that
    /// carried text or a piece of a tool argument. One chunk is one token by convention rather than
    /// by guarantee, so this is an estimate that gets replaced by the real figure, never one that
    /// persists beside it. An argument is output the model wrote as much as text is, and a count
    /// that skipped it would stand still for the whole of a long file.
    pub fn output_tokens(&self) -> u64 {
        match self.usage {
            Some(usage) => usage.completion_tokens,
            None => self.content_chunks + self.argument_chunks,
        }
    }

    /// The name of the last tool call the reply has begun, once any of it has arrived.
    pub fn calling(&self) -> Option<&str> {
        self.calls
            .last()
            .map(|(_, call)| call.name.as_str())
            .filter(|name| !name.is_empty())
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// What the reply cost, in whichever shape the server reported it.
    ///
    /// Falls back to the receipt for the input and to the live estimate for the output, so a
    /// server that reports only one of the two does not zero the other.
    pub fn usage(&self) -> Usage {
        self.usage.unwrap_or(Usage {
            prompt_tokens: self.receipt.unwrap_or_default(),
            completion_tokens: self.content_chunks,
            ..Usage::default()
        })
    }

    /// The finished tool calls, in the order the server indexed them.
    ///
    /// A fragment that never received a name is dropped: it cannot name a tool, so there is
    /// nothing to dispatch.
    pub fn tool_calls(&self) -> Vec<ToolCall> {
        let mut calls: Vec<&(usize, PartialCall)> = self.calls.iter().collect();
        calls.sort_by_key(|(index, _)| *index);
        calls
            .into_iter()
            .filter(|(_, call)| !call.name.is_empty())
            .map(|(_, call)| ToolCall {
                id: call.id.clone(),
                function: ToolCallFunction {
                    name: call.name.clone(),
                    arguments: Some(call.arguments.clone()),
                },
                extra_content: call.extra_content.clone(),
            })
            .collect()
    }

    /// Everything the stream produced, in the shape a one-shot response would have had.
    /// What the reply cost, or the estimate from its text that the count on the screen included.
    ///
    /// A server that answers `include_usage` with nothing left this at zero, so a session whose
    /// interface had been counting output all the way through recorded that it had cost nothing.
    /// Zero is not a better answer than an approximate one: it is a wrong answer that reads as a
    /// measurement, and the figure exists to tell somebody what a session cost them.
    ///
    /// The estimate is chunks of text rather than tokens, the part of what
    /// [`StreamAccumulator::output_tokens`] shows live that it has always shown. Pieces of a
    /// tool argument are left out: they keep the live count moving while a long file is written,
    /// and counting them here would raise what every reply without a figure is charged.
    pub fn finish(self) -> (String, Option<String>, Vec<ToolCall>, Usage) {
        let calls = self.tool_calls();
        let usage = self.usage.unwrap_or(Usage {
            prompt_tokens: self.receipt.unwrap_or_default(),
            completion_tokens: self.content_chunks,
            ..Usage::default()
        });
        (self.content, self.model, calls, usage)
    }
}

/// The longest line [`SseDecoder`] reads, counted in the bytes before the `\n` that ends it, so the
/// `\r` of a CRLF ending is counted.
///
/// The limit applies to every line, not only to `data:` ones, and a `data:` line is one payload,
/// so it is also the largest event a service can send. A line is held until its newline arrives,
/// so without a bound of the decoder's own, how much it holds is whatever its caller capped the
/// body at. Every caller leaves that at `MAX_RESPONSE_BYTES` (2 MiB), so none reaches this one.
/// Set far above any real event, as `MAX_FRAME_BYTES` is for the event stream Bedrock sends: the
/// largest event is a reply's worth of text.
const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

// A limit below the cap would end a stream the transport had let through whole.
const _: () = assert!(MAX_LINE_BYTES >= bravebot_net::MAX_RESPONSE_BYTES);

/// Pull `data:` payloads out of an SSE byte stream.
///
/// Framing only. This decides where one event ends and the next begins, which is transport
/// structure exactly like a JSON envelope, and never looks at what a payload says.
#[derive(Debug)]
pub struct SseDecoder {
    buffer: Vec<u8>,
    limit: usize,
    /// A line passed `limit`, so nothing more is read.
    overrun: bool,
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::with_limit(MAX_LINE_BYTES)
    }
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// A decoder that ends at a line longer than `limit`.
    ///
    /// The `sse` fuzz target builds one with a small limit. At the real one, which is far above
    /// what any input the fuzzer builds can reach, the bound would never be tested.
    #[doc(hidden)]
    pub fn with_limit(limit: usize) -> Self {
        Self {
            buffer: Vec::new(),
            limit,
            overrun: false,
        }
    }

    /// How many bytes are buffered waiting for their newline, which is at most the limit after any
    /// call to [`SseDecoder::push`].
    #[doc(hidden)]
    pub fn held(&self) -> usize {
        self.buffer.len()
    }

    /// Add bytes and take whatever complete `data:` payloads they finish.
    ///
    /// Events are separated by a blank line, and a payload split across reads stays buffered
    /// until it is whole: emitting a partial line would hand out truncated JSON.
    ///
    /// A line longer than `MAX_LINE_BYTES`, of any kind, ends the decoding. Payloads from the
    /// lines before it are returned, and it and every byte after it are discarded, whatever the
    /// reads were split into. Every caller accepts a reply only once a payload says it ended, so
    /// the reply is reported as incomplete. Skipping only that line would let a reply with a line
    /// missing finish.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut payloads = Vec::new();
        if self.overrun {
            return payloads;
        }
        self.buffer.extend_from_slice(bytes);

        // Lines are self-delimiting here, so events are taken a line at a time rather than by
        // scanning for a blank-line boundary: a `data:` line is complete on its own.
        while let Some(position) = self.buffer.iter().position(|b| *b == b'\n') {
            if position > self.limit {
                self.give_up();
                return payloads;
            }
            let line: Vec<u8> = self.buffer.drain(..=position).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);

            if let Some(payload) = line.strip_prefix("data:") {
                let payload = payload.trim();
                if !payload.is_empty() {
                    payloads.push(payload.to_string());
                }
            }
        }

        if self.buffer.len() > self.limit {
            self.give_up();
        }

        payloads
    }

    /// Stop reading and let go of what is buffered.
    fn give_up(&mut self) {
        self.overrun = true;
        self.buffer = Vec::new();
    }
}

/// The payload marking the end of an OpenAI-compatible stream.
pub const STREAM_DONE: &str = "[DONE]";

#[cfg(test)]
#[path = "../test-support/openai_chat.rs"]
mod openai_chat;

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_config::DEFAULT_MODEL;

    #[test]
    fn a_request_serialises_to_the_expected_shape() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")]);
        let json = serde_json::to_value(&request).unwrap();

        assert_eq!(json["model"], DEFAULT_MODEL);
        assert_eq!(json["messages"][0]["role"], "user");
        assert_eq!(json["messages"][0]["content"], "hello");
        // Omitted rather than sent as null, since the server has its own default.
        assert!(json.get("stream").is_none());
    }

    /// A build nobody has asked for a level must send what it always sent, or adding the field
    /// would change every request on every endpoint that has never seen it.
    #[test]
    fn a_request_nobody_asked_a_level_of_mentions_no_effort() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")]);
        let json = serde_json::to_value(&request).unwrap();
        assert!(json.get("reasoning_effort").is_none());
    }

    #[test]
    fn a_request_nobody_gave_a_schema_mentions_no_response_format() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")]);
        let json = serde_json::to_value(&request).unwrap();
        assert!(json.get("response_format").is_none());
    }

    #[test]
    fn a_schema_is_sent_as_the_response_format_this_protocol_names() {
        let schema = serde_json::json!({"type": "object", "required": ["verdict"]});
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")])
            .with_response_format(Some(ResponseFormat::json_schema(schema.clone())));
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["response_format"]["type"], "json_schema");
        assert_eq!(json["response_format"]["json_schema"]["name"], "reply");
        assert_eq!(json["response_format"]["json_schema"]["schema"], schema);
    }

    #[test]
    fn a_level_is_sent_in_the_name_this_protocol_gives_the_field() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")])
            .with_effort(Some(Effort::Xhigh));
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["reasoning_effort"], "xhigh");
    }

    /// A level a service refused is taken back out of the body by name, so the constant that names
    /// the field and the name the field goes out under have to be the same word. They are written
    /// twice because a `rename` takes a literal.
    #[test]
    fn the_constant_naming_the_effort_field_is_the_name_it_is_sent_under() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")])
            .with_effort(Some(Effort::Xhigh));
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json[EFFORT_FIELD], "xhigh");
    }

    /// AGENT-10. A temperature goes out as `temperature`, the name [`TEMPERATURE_FIELD`] holds,
    /// and a request that names none sends no such field, so a service keeps its own default.
    /// Rejects: a field that is always sent, or sent under another name.
    #[test]
    fn a_temperature_is_sent_only_where_one_was_asked_for() {
        let asked = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")])
            .with_temperature(Some(1.3));
        let json = serde_json::to_value(&asked).unwrap();
        assert_eq!(json[TEMPERATURE_FIELD], 1.3);
        assert_eq!(TEMPERATURE_FIELD, "temperature");
        let unasked = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hello")]);
        let json = serde_json::to_value(&unasked).unwrap();
        assert!(json.get(TEMPERATURE_FIELD).is_none(), "{json}");
    }

    #[test]
    fn every_level_has_a_word_that_reads_back_as_itself() {
        for level in Effort::ALL {
            assert_eq!(Effort::named(level.as_str()), Some(level));
        }
    }

    /// The word is read back from a file a person may have edited by hand, so the case they
    /// happened to type must not be the difference between a choice and none.
    #[test]
    fn a_level_is_named_whatever_case_it_was_written_in() {
        assert_eq!(Effort::named("  HIGH \n"), Some(Effort::High));
    }

    /// An unrecognised word is no choice at all rather than a choice of something: it must never
    /// become a request field.
    #[test]
    fn a_word_naming_no_level_is_not_a_choice() {
        for word in ["", "  ", "highest", "xxhigh", "3"] {
            assert_eq!(Effort::named(word), None, "{word:?} became a level");
        }
    }

    #[test]
    fn roles_serialise_lowercase() {
        let request = ChatRequest::new(
            DEFAULT_MODEL,
            vec![
                Message::system("be brief"),
                Message::user("hi"),
                Message::assistant("hello"),
            ],
        );
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["messages"][0]["role"], "system");
        assert_eq!(json["messages"][1]["role"], "user");
        assert_eq!(json["messages"][2]["role"], "assistant");
    }

    #[test]
    fn a_response_yields_its_first_choice() {
        let raw = r#"{
            "model": "some-model",
            "choices": [
                {"message": {"role": "assistant", "content": "the answer"}, "finish_reason": "stop"}
            ]
        }"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.model.as_deref(), Some("some-model"));
        assert_eq!(parsed.first_content().as_deref(), Some("the answer"));
    }

    mod streaming {
        use super::*;

        /// The shape the deployed backend actually answers in. It never sends an OpenAI `usage`
        /// block, so without reading its own receipt every prompt count here is zero, and
        /// anything deciding from how large a request was decides from nothing.
        #[test]
        fn the_backends_own_receipt_is_read_as_the_prompt_count() {
            let mut accumulated = StreamAccumulator::new();
            accumulated.push(
                serde_json::from_str(
                    r#"{"model":"claude-4-6-sonnet","choices":[{"delta":{"content":"hello"}}]}"#,
                )
                .expect("a chunk"),
            );
            accumulated.push(
                serde_json::from_str(
                    r#"{"total_tokens":4530,"trimmed_tokens":0,"object":"brave-chat.contentReceipt"}"#,
                )
                .expect("a receipt"),
            );

            let (_, _, _, usage) = accumulated.finish();
            assert_eq!(usage.prompt_tokens, 4530);
        }

        /// The receipt reports the input and nothing else. Read as a usage block it would say the
        /// reply was zero tokens long, throwing away the live count the screen had been showing.
        #[test]
        fn a_receipt_does_not_zero_the_output_count() {
            let mut accumulated = StreamAccumulator::new();
            for piece in ["one", "two", "three"] {
                accumulated.push(
                    serde_json::from_str(&format!(
                        r#"{{"choices":[{{"delta":{{"content":"{piece}"}}}}]}}"#
                    ))
                    .expect("a chunk"),
                );
            }
            accumulated.push(
                serde_json::from_str(r#"{"total_tokens":4530,"trimmed_tokens":0}"#)
                    .expect("a receipt"),
            );

            assert_eq!(accumulated.output_tokens(), 3, "the live estimate was lost");
            assert!(
                accumulated.usage.is_none(),
                "a receipt reports no output, so the count it shows is still an estimate"
            );
            let (_, _, _, usage) = accumulated.finish();
            assert_eq!(usage.completion_tokens, 3);
        }

        /// A server that does send a usage block is still believed over the receipt, since that
        /// one reports both halves.
        #[test]
        fn an_openai_usage_block_still_wins() {
            let mut accumulated = StreamAccumulator::new();
            accumulated.push(serde_json::from_str(r#"{"total_tokens":4530}"#).expect("a receipt"));
            accumulated.push(
                serde_json::from_str(
                    r#"{"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":22}}"#,
                )
                .expect("a usage chunk"),
            );

            let (_, _, _, usage) = accumulated.finish();
            assert_eq!(usage.prompt_tokens, 11);
            assert_eq!(usage.completion_tokens, 22);
            assert!(usage.usage_stated);
        }

        /// A stream that ends with no usage chunk, or with only the backend's receipt, states no
        /// usage: the receipt count and the chunk estimate are the driver's tally.
        ///
        /// Rejects: a fallback built from the receipt or the chunk count that is marked stated.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_stream_with_no_usage_chunk_states_no_usage() {
            let mut accumulated = StreamAccumulator::new();
            accumulated.push(
                serde_json::from_str(r#"{"choices":[{"delta":{"content":"hello"}}]}"#)
                    .expect("a chunk"),
            );
            assert!(!accumulated.usage().usage_stated);
            accumulated.push(
                serde_json::from_str(r#"{"total_tokens":4530,"trimmed_tokens":0}"#)
                    .expect("a receipt"),
            );
            assert!(!accumulated.usage().usage_stated);
            let (_, _, _, usage) = accumulated.finish();
            assert_eq!(usage.prompt_tokens, 4530);
            assert!(!usage.usage_stated);
        }

        /// The last chunk of a streamed reply states the cache figures in the same object a whole
        /// reply does, so a write stated there is what the turn reports.
        #[test]
        fn a_cache_write_in_the_usage_chunk_is_what_the_stream_reports() {
            let mut accumulated = StreamAccumulator::new();
            accumulated.push(
                serde_json::from_str(
                    r#"{"choices":[],"usage":{"prompt_tokens":1200,"completion_tokens":34,
                        "prompt_tokens_details":{"cached_tokens":1100,"cache_write_tokens":90}}}"#,
                )
                .expect("a usage chunk"),
            );

            let (_, _, _, usage) = accumulated.finish();
            assert_eq!(
                usage.cached,
                Cached {
                    written_1h_tokens: 0,
                    read_tokens: 1100,
                    written_tokens: 90,
                    stated: true
                }
            );
        }

        /// A stream whose final usage object states DeepSeek's counts reports the same figures a
        /// whole reply does, and a later usage object replaces an earlier one whole, with no field
        /// of the first carried into the second.
        #[test]
        fn deepseek_counts_in_the_final_usage_chunk_are_what_the_stream_reports() {
            let mut accumulated = StreamAccumulator::new();
            accumulated.push(
                serde_json::from_str(
                    r#"{"choices":[],"usage":{"completion_tokens":2,
                        "prompt_cache_hit_tokens":5,"prompt_cache_miss_tokens":5}}"#,
                )
                .unwrap(),
            );
            accumulated.push(
                serde_json::from_str(
                    r#"{"choices":[],"usage":{"completion_tokens":1,
                        "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}}"#,
                )
                .unwrap(),
            );

            let (_, _, _, usage) = accumulated.finish();
            assert_eq!(usage.prompt_tokens, 100);
            assert_eq!(usage.completion_tokens, 1);
            assert_eq!(
                usage.cached,
                Cached {
                    written_1h_tokens: 0,
                    read_tokens: 80,
                    written_tokens: 0,
                    stated: true
                }
            );
        }

        /// BACKEND-31: a stream from `api.openai.com` asked for with `stream_options.include_usage`
        /// ends in a chunk of its own, after the one that carries the finish reason and before
        /// `[DONE]`, whose `choices` is empty and whose `usage` is the figures of the round. The
        /// chunks before it carry `usage: null`. The figures are the cache figures a whole reply
        /// reports, so an accumulator that took a chunk with no choices for nothing would report a
        /// round that cost nothing, and one that did not take the finish reason for the end of the
        /// reply would leave a stream that never sends `[DONE]` incomplete. A reader that stops at
        /// the finish reason is the transport's to reject, in `tests/client.rs`.
        #[test]
        fn the_usage_chunk_with_no_choices_after_the_finish_reason_is_the_usage_the_stream_reports()
        {
            for shape in openai_chat::USAGE_SHAPES {
                let payloads = openai_chat::stream_chunks(shape.model, shape.json);

                let mut decoder = SseDecoder::new();
                let mut accumulated = StreamAccumulator::new();
                let mut wire = String::new();
                for payload in &payloads {
                    wire.push_str(&format!("data: {payload}\n\n"));
                }
                // No `[DONE]` is fed: the finish reason alone says the reply is over.
                for payload in decode(&mut decoder, &wire) {
                    assert_ne!(payload, STREAM_DONE, "{}", shape.what);
                    accumulated.push(chunk(&payload));
                }

                assert!(
                    accumulated.ended(),
                    "the finish reason did not end the reply: {}",
                    shape.what
                );
                let (content, model, _, usage) = accumulated.finish();
                assert_eq!(content, openai_chat::WORD, "{}", shape.what);
                assert_eq!(model.as_deref(), Some(shape.model), "{}", shape.what);
                assert_eq!(usage.prompt_tokens, shape.prompt_tokens, "{}", shape.what);
                assert_eq!(
                    usage.completion_tokens, shape.completion_tokens,
                    "{}",
                    shape.what
                );
                assert_eq!(
                    usage.cached,
                    Cached {
                        written_1h_tokens: 0,
                        read_tokens: shape.read_tokens,
                        written_tokens: shape.written_tokens,
                        stated: true
                    },
                    "{}",
                    shape.what
                );
            }
        }

        /// A streamed request must ask for usage too, or the turn would trade the cost figure for
        /// the live one.
        #[test]
        fn a_streamed_request_also_asks_for_usage() {
            let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")]).streamed();
            let json = serde_json::to_value(&request).unwrap();
            assert_eq!(json["stream"], true);
            assert_eq!(json["stream_options"]["include_usage"], true);
        }

        /// And an unstreamed one sends neither, since the server has its own default.
        #[test]
        fn an_unstreamed_request_mentions_neither() {
            let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")]);
            let json = serde_json::to_value(&request).unwrap();
            assert!(json.get("stream").is_none());
            assert!(json.get("stream_options").is_none());
        }

        fn decode(decoder: &mut SseDecoder, raw: &str) -> Vec<String> {
            decoder.push(raw.as_bytes())
        }

        #[test]
        fn data_lines_are_extracted() {
            let mut decoder = SseDecoder::new();
            let events = decode(&mut decoder, "data: {\"a\":1}\n\ndata: {\"b\":2}\n\n");
            assert_eq!(events, vec!["{\"a\":1}", "{\"b\":2}"]);
        }

        /// A payload split across reads must not be handed over early: half a JSON object would
        /// fail to parse and the text in it would be lost.
        #[test]
        fn a_payload_split_across_reads_waits_until_it_is_whole() {
            let mut decoder = SseDecoder::new();
            assert!(decode(&mut decoder, "data: {\"par").is_empty());
            assert!(decode(&mut decoder, "tial\":true}").is_empty());
            assert_eq!(decode(&mut decoder, "\n\n"), vec!["{\"partial\":true}"]);
        }

        /// Comments and blank lines are framing, not content, and carry nothing to accumulate.
        #[test]
        fn comments_and_blank_lines_are_ignored() {
            let mut decoder = SseDecoder::new();
            let events = decode(&mut decoder, ": keepalive\n\n\ndata: {\"real\":1}\n\n");
            assert_eq!(events, vec!["{\"real\":1}"]);
        }

        #[test]
        fn carriage_returns_are_tolerated() {
            let mut decoder = SseDecoder::new();
            assert_eq!(
                decode(&mut decoder, "data: {\"a\":1}\r\n\r\n"),
                vec!["{\"a\":1}"]
            );
        }

        /// A reply with a line missing is not the reply the service wrote. If only the long line
        /// were skipped, the lines after it could carry the reply's ending and the gap would be
        /// accepted as a whole answer.
        #[test]
        fn a_line_over_the_limit_ends_the_decoding() {
            let mut decoder = SseDecoder::with_limit(8);
            assert_eq!(decode(&mut decoder, "data: 1\n"), vec!["1"]);
            assert!(decode(&mut decoder, "data: 123456789\n").is_empty());
            assert!(decode(&mut decoder, "data: 2\n").is_empty());
            assert!(decode(&mut decoder, "data: 3\n").is_empty());
        }

        /// Lines before the long one in the same read are whole events, and are handed over.
        #[test]
        fn lines_read_before_a_line_over_the_limit_are_kept() {
            let mut decoder = SseDecoder::with_limit(8);
            let events = decode(&mut decoder, "data: 1\ndata: 2\ndata: 123456789\ndata: 3\n");
            assert_eq!(events, vec!["1", "2"]);
        }

        /// The limit counts the bytes before the `\n`, so a line of exactly that length is read
        /// and one byte more is not, and the `\r` of a CRLF ending is one of the bytes. A decoder
        /// that refused a line of exactly the limit would be refusing lines it was set to accept.
        #[test]
        fn a_line_of_exactly_the_limit_is_read() {
            let mut decoder = SseDecoder::with_limit(8);
            assert_eq!(decode(&mut decoder, "data: 12\n"), vec!["12"]);
            assert_eq!(decode(&mut decoder, "data: 1\r\n"), vec!["1"]);
            assert!(decode(&mut decoder, "data: 123\n").is_empty());
            assert!(decode(&mut decoder, "data: 4\n").is_empty());

            let mut crlf = SseDecoder::with_limit(8);
            assert!(decode(&mut crlf, "data: 12\r\n").is_empty());
        }

        /// A decoder built the way the callers build one takes its bound from the constant. The
        /// other tests set a small limit of their own, so a default that applied no bound would
        /// pass all of them.
        #[test]
        fn a_decoder_made_the_ordinary_way_is_bounded_by_the_constant() {
            assert_eq!(SseDecoder::new().limit, MAX_LINE_BYTES);
            assert_eq!(SseDecoder::default().limit, MAX_LINE_BYTES);
        }

        /// The fuzz target reads the buffer through `held`, so it has to be the bytes waiting for a
        /// newline: not the limit, not the bytes ever received, and nothing once the decoding ended.
        #[test]
        fn held_counts_the_bytes_waiting_for_their_newline() {
            let mut decoder = SseDecoder::with_limit(8);
            assert_eq!(decoder.held(), 0);
            decode(&mut decoder, "data: a");
            assert_eq!(decoder.held(), 7);
            decode(&mut decoder, "\n");
            assert_eq!(decoder.held(), 0);
            decode(&mut decoder, "data: 123456789");
            assert_eq!(decoder.held(), 0, "an overrun lets go of what it held");
        }

        /// A service that never sends a newline must not be able to grow the buffer past the
        /// limit, and what it sent after the limit is not read when the newline comes.
        #[test]
        fn a_line_with_no_newline_is_held_only_up_to_the_limit() {
            let mut decoder = SseDecoder::with_limit(64);
            for _ in 0..40 {
                assert!(decode(&mut decoder, "data: xxxxxxxxx").is_empty());
                assert!(decoder.buffer.len() <= 64, "held {}", decoder.buffer.len());
            }
            assert!(decode(&mut decoder, "\ndata: 1\n").is_empty());
            assert_eq!(decoder.buffer.capacity(), 0, "the buffer is let go of");
        }

        /// The reads a stream arrives in belong to the network, so the payloads, and which line
        /// is too long, cannot depend on where they fall. A line complete in one read is checked
        /// when its newline is found, and one in pieces is checked as it grows, so each is
        /// exercised at every split of streams holding both kinds of line, both line endings and
        /// a line at the limit. The payloads of the unsplit stream are stated, because splits that
        /// all gave the same wrong payloads would pass a comparison with each other.
        #[test]
        fn any_split_of_a_stream_gives_the_same_payloads() {
            let streams: [(&[u8], &[&str]); 5] = [
                (
                    b"data: 1\r\n\r\n: hi\n\ndata: 12\ndata: \xc3\xa9\n",
                    &["1", "12", "\u{e9}"],
                ),
                (b"data: 1\ndata: 123456789\ndata: 2\n", &["1"]),
                (b"data: 12\ndata: 123\ndata: 2\n", &["12"]),
                (b"data: 1\r\ndata: 12\r\ndata: 2\n", &["1"]),
                (b"data: 123456789\r\n", &[]),
            ];
            for (stream, expected) in streams {
                let whole = SseDecoder::with_limit(8).push(stream);
                assert_eq!(whole, expected, "unsplit, {stream:?}");

                for at in 0..=stream.len() {
                    let (first, second) = stream.split_at(at);
                    let mut decoder = SseDecoder::with_limit(8);
                    let mut split = decoder.push(first);
                    assert!(decoder.buffer.len() <= 8, "held {}", decoder.buffer.len());
                    split.extend(decoder.push(second));
                    assert!(decoder.buffer.len() <= 8, "held {}", decoder.buffer.len());
                    assert_eq!(split, whole, "split at {at} of {stream:?}");
                }

                let mut decoder = SseDecoder::with_limit(8);
                let mut bytewise = Vec::new();
                for byte in stream {
                    bytewise.extend(decoder.push(&[*byte]));
                    assert!(decoder.buffer.len() <= 8, "held {}", decoder.buffer.len());
                }
                assert_eq!(bytewise, whole, "byte at a time, {stream:?}");
            }
        }

        fn chunk(raw: &str) -> ChatChunk {
            serde_json::from_str(raw).expect("a chunk")
        }

        /// Text arrives in pieces and must come out as the reply that was written, in order.
        #[test]
        fn text_chunks_accumulate_in_order() {
            let mut acc = StreamAccumulator::new();
            for text in ["Hel", "lo", " there"] {
                acc.push(chunk(&format!(
                    r#"{{"choices":[{{"delta":{{"content":"{text}"}}}}]}}"#
                )));
            }
            assert_eq!(acc.content(), "Hello there");
        }

        /// Until the server reports, the count is the number of text chunks: something has to move
        /// while the user waits.
        /// A server that reports no usage used to end the turn at zero, so a session whose
        /// screen had been counting output all along recorded that it had cost nothing. Zero
        /// reads as a measurement, and it was not one.
        #[test]
        fn a_reply_with_no_usage_report_still_says_what_it_cost() {
            let mut acc = StreamAccumulator::new();
            for _ in 0..3 {
                acc.push(
                    serde_json::from_str(r#"{"choices":[{"delta":{"content":"word "}}]}"#)
                        .expect("a chunk"),
                );
            }

            assert!(acc.usage.is_none(), "the server reported nothing");
            let live = acc.output_tokens();
            let (_, _, _, usage) = acc.finish();
            assert_eq!(
                usage.completion_tokens, live,
                "the turn ended with a different figure from the one on the screen"
            );
            assert!(usage.completion_tokens > 0);
        }

        /// Several models sold through this protocol put their working in `reasoning_content`
        /// beside the text rather than inside it. It is not the answer, nothing in this tree asks
        /// for it, and a decoder that folded it into the reply would put a model's private
        /// working on a person's screen and back into the next request as words it had spoken.
        #[test]
        fn reasoning_in_its_own_field_is_no_part_of_the_reply() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"choices":[{"delta":{"reasoning_content":"the user wants a file"}}]}"#,
            ));
            acc.push(chunk(r#"{"choices":[{"delta":{"content":"Hello"}}]}"#));

            assert_eq!(acc.content(), "Hello");
            assert_eq!(
                acc.output_tokens(),
                1,
                "a chunk carrying only reasoning counted as output written"
            );
        }

        /// The same field is what `/thinking` draws (BACKEND-59). A screen is handed each piece
        /// once and in the order it arrived, since one that was handed everything again at every
        /// report would draw the same words over and over, and what the reply holds is its text
        /// alone however much was thought before it.
        #[test]
        fn thinking_is_taken_once_in_the_order_it_arrived_and_is_no_part_of_the_reply() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"choices":[{"delta":{"reasoning_content":"the user "}}]}"#,
            ));
            acc.push(chunk(
                r#"{"choices":[{"delta":{"reasoning_content":"wants a file"}}]}"#,
            ));
            assert_eq!(acc.take_thinking(), "the user wants a file");
            assert_eq!(
                acc.take_thinking(),
                "",
                "a piece of thinking was handed over twice"
            );

            acc.push(chunk(
                r#"{"choices":[{"delta":{"reasoning_content":" and a name"}}]}"#,
            ));
            acc.push(chunk(r#"{"choices":[{"delta":{"content":"Hello"}}]}"#));
            assert_eq!(acc.take_thinking(), " and a name");
            let (content, ..) = acc.finish();
            assert_eq!(content, "Hello");
        }

        /// A service may send the field in a shape that is not text, and a chunk this client
        /// refused for it would fail a turn that read past the field before this client read it.
        #[test]
        fn reasoning_that_is_not_text_is_read_as_nothing_and_the_reply_still_arrives() {
            for value in ["null", r#"{"text":"x"}"#, r#"["x"]"#, "7", "true"] {
                let mut acc = StreamAccumulator::new();
                acc.push(chunk(&format!(
                    r#"{{"choices":[{{"delta":{{"reasoning_content":{value},"content":"Hello"}}}}]}}"#
                )));
                assert_eq!(acc.content(), "Hello", "reasoning_content: {value}");
                assert_eq!(acc.take_thinking(), "", "reasoning_content: {value}");
            }
        }

        #[test]
        fn output_tokens_climb_as_text_arrives() {
            let mut acc = StreamAccumulator::new();
            assert_eq!(acc.output_tokens(), 0);
            for n in 1..=3 {
                acc.push(chunk(r#"{"choices":[{"delta":{"content":"x"}}]}"#));
                assert_eq!(acc.output_tokens(), n);
            }
            assert!(acc.usage.is_none());
        }

        /// A long file is written as a tool argument, so a count of text alone stands still for
        /// the whole of it, and the name is what says which call is taking the time.
        #[test]
        fn a_call_being_written_is_named_and_counted() {
            let mut acc = StreamAccumulator::new();
            assert_eq!(acc.calling(), None);
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"arguments":""}}]}}]}"#,
            ));
            assert_eq!(acc.calling(), None, "a call with no name yet was named");
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"write_file","arguments":""}}]}}]}"#,
            ));
            assert_eq!(acc.calling(), Some("write_file"));
            assert_eq!(acc.output_tokens(), 0, "a name alone counted as output");
            for n in 1..=3 {
                acc.push(chunk(
                    r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"x"}}]}}]}"#,
                ));
                assert_eq!(acc.output_tokens(), n, "an argument piece did not count");
            }
            assert_eq!(
                acc.usage().completion_tokens,
                0,
                "the live tally was charged"
            );
            assert_eq!(acc.calling(), Some("write_file"));
            let (_, _, _, charged) = acc.finish();
            assert_eq!(charged.completion_tokens, 0, "the live tally was charged");
        }

        /// And the server's figure replaces the estimate rather than sitting beside it, so there is
        /// only ever one number and it ends up correct.
        #[test]
        fn the_reported_usage_replaces_the_estimate() {
            let mut acc = StreamAccumulator::new();
            for _ in 0..3 {
                acc.push(chunk(r#"{"choices":[{"delta":{"content":"x"}}]}"#));
            }
            assert_eq!(acc.output_tokens(), 3);

            acc.push(chunk(
                r#"{"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":51}}"#,
            ));
            assert_eq!(acc.output_tokens(), 51);
            assert!(acc.usage.is_some());
            assert_eq!(acc.usage().prompt_tokens, 100);
        }

        /// An empty content field is not a token written, or a stream of empty deltas would inflate
        /// the count.
        #[test]
        fn empty_text_does_not_count() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(r#"{"choices":[{"delta":{"content":""}}]}"#));
            acc.push(chunk(r#"{"choices":[{"delta":{}}]}"#));
            assert_eq!(acc.output_tokens(), 0);
        }

        /// Tool arguments arrive a few characters at a time and have to be reassembled exactly, or
        /// the call would not parse as JSON.
        #[test]
        fn tool_call_fragments_are_reassembled() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}"#,
            ));
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"a.rs\"}"}}]}}]}"#,
            ));

            let calls = acc.tool_calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].function.name, "read_file");
            assert_eq!(calls[0].id.as_deref(), Some("call_1"));
            assert_eq!(calls[0].arguments().expect("parses")["path"], "a.rs");
        }

        /// A gateway that repeats the id empty on a later fragment must not blank the one it sent
        /// first, or the finished call cannot be matched with its result. A later non-empty id
        /// still replaces an earlier one.
        #[test]
        fn an_empty_id_on_a_later_fragment_keeps_the_collected_id() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}"#,
            ));
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"","function":{"arguments":"th\":\"a.rs\"}"}}]}}]}"#,
            ));

            let calls = acc.tool_calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id.as_deref(), Some("call_1"));
            assert!(
                calls[0]
                    .arguments()
                    .is_ok_and(|args| args["path"] == "a.rs")
            );

            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_2"}]}}]}"#,
            ));
            assert_eq!(acc.tool_calls()[0].id.as_deref(), Some("call_2"));

            // A call whose only id is empty has no id, rather than an empty one.
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"","function":{"name":"read_file","arguments":"{}"}}]}}]}"#,
            ));
            let calls = acc.tool_calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[1].id, None);
        }

        /// Several calls in one round are kept apart by index and come back in that order.
        #[test]
        fn concurrent_tool_calls_are_kept_separate_and_ordered() {
            let mut acc = StreamAccumulator::new();
            // Deliberately out of order, as a server may interleave them.
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"name":"second","arguments":"{}"}}]}}]}"#,
            ));
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"first","arguments":"{}"}}]}}]}"#,
            ));

            let calls = acc.tool_calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0].function.name, "first");
            assert_eq!(calls[1].function.name, "second");
        }

        /// A fragment that never named a tool cannot be dispatched, so it is dropped rather than
        /// producing a call with an empty name.
        #[test]
        fn a_nameless_tool_fragment_is_dropped() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{}"}}]}}]}"#,
            ));
            assert!(acc.tool_calls().is_empty());
        }

        /// The model is reported once, on an early chunk, and later chunks must not blank it.
        #[test]
        fn the_model_is_kept_from_the_first_chunk_that_names_it() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"model":"some-model","choices":[{"delta":{"content":"a"}}]}"#,
            ));
            acc.push(chunk(r#"{"choices":[{"delta":{"content":"b"}}]}"#));
            assert_eq!(acc.model(), Some("some-model"));
        }

        /// A streamed round must end up indistinguishable from a buffered one.
        #[test]
        fn a_finished_stream_matches_what_a_whole_response_would_have_carried() {
            let mut acc = StreamAccumulator::new();
            acc.push(chunk(
                r#"{"model":"m","choices":[{"delta":{"content":"the "}}]}"#,
            ));
            acc.push(chunk(r#"{"choices":[{"delta":{"content":"answer"}}]}"#));
            acc.push(chunk(
                r#"{"choices":[{"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":2}}"#,
            ));

            let (content, model, calls, usage) = acc.finish();
            assert_eq!(content, "the answer");
            assert_eq!(model.as_deref(), Some("m"));
            assert!(calls.is_empty());
            assert_eq!(usage.completion_tokens, 2);
            assert_eq!(usage.total(), 11);
        }
    }

    /// The server may substitute a model, so the reported one must be readable and is
    /// not assumed to match the request.
    #[test]
    fn the_reported_model_is_preserved() {
        let raw = r#"{"model":"substituted-model","choices":[{"message":{"content":"x"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.model.as_deref(), Some("substituted-model"));
    }

    /// Unknown fields must not break decoding, or a server-side addition would take the
    /// client down.
    #[test]
    fn unknown_fields_are_ignored() {
        let raw = r#"{
            "model": "m",
            "id": "chatcmpl-123",
            "usage": {"prompt_tokens": 1, "completion_tokens": 2},
            "some_future_field": {"nested": true},
            "choices": [{"message": {"content": "hi"}, "index": 0}]
        }"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.first_content().as_deref(), Some("hi"));
    }

    /// The same field on a reply that was not streamed, and the same reason: what the model
    /// answered is the text, and its working reached this process in a place of its own.
    #[test]
    fn a_reply_that_reasoned_in_its_own_field_answers_with_the_text_alone() {
        let raw = r#"{"choices":[{"message":{"content":"Hello","reasoning_content":"the user wants a file"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.first_content().as_deref(), Some("Hello"));
    }

    #[test]
    fn an_empty_choices_array_has_no_content() {
        let parsed: ChatResponse = serde_json::from_str(r#"{"choices":[]}"#).unwrap();
        assert!(parsed.first_content().is_none());
    }

    #[test]
    fn a_choice_without_content_has_no_content() {
        let raw = r#"{"choices":[{"message":{"role":"assistant"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert!(parsed.first_content().is_none());
    }

    #[test]
    fn tools_serialise_in_the_openai_function_shape() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")]).with_tools(vec![
            Tool::function(
                "read_file",
                "read a file",
                serde_json::json!({"type": "object", "properties": {"path": {"type": "string"}}}),
            ),
        ]);
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["tools"][0]["type"], "function");
        assert_eq!(json["tools"][0]["function"]["name"], "read_file");
        assert_eq!(json["tools"][0]["function"]["parameters"]["type"], "object");
    }

    /// An empty tool list is omitted rather than sent, since some servers reject [].
    #[test]
    fn an_empty_tool_list_is_omitted() {
        let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")]).with_tools(vec![]);
        let json = serde_json::to_value(&request).unwrap();
        assert!(json.get("tools").is_none());
    }

    #[test]
    fn tool_calls_are_parsed_from_a_response() {
        let raw = r#"{"choices":[{"message":{"role":"assistant","tool_calls":[
            {"id":"call_1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"main.rs\"}"}}
        ]}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        let calls = parsed.tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, "read_file");
        assert_eq!(calls[0].arguments().unwrap()["path"], "main.rs");
    }

    #[test]
    fn a_response_without_tool_calls_has_none() {
        let raw = r#"{"choices":[{"message":{"content":"just text"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert!(parsed.tool_calls().is_empty());
    }

    /// Some models send empty or absent arguments for a no-argument tool.
    #[test]
    fn empty_tool_arguments_parse_as_an_empty_object() {
        let raw = r#"{"choices":[{"message":{"tool_calls":[
            {"function":{"name":"list","arguments":""}}
        ]}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(
            parsed.tool_calls()[0].arguments().unwrap(),
            serde_json::json!({})
        );
    }

    /// The model reads the conversation back with its own calls in it, and an empty string is not
    /// JSON. A call made with its arguments empty, blank or absent goes back as `{}`, and one made
    /// with arguments goes back with them as they were.
    #[test]
    fn a_call_is_sent_back_with_its_arguments_or_an_empty_object() {
        let call = |arguments: Option<&str>| ToolCall {
            id: Some("call_1".into()),
            function: ToolCallFunction {
                name: "list".into(),
                arguments: arguments.map(str::to_string),
            },
            extra_content: None,
        };
        for missing in [None, Some(""), Some(" \n")] {
            let sent = call(missing).as_request().expect("a call with an id");
            assert_eq!(sent.function.arguments, "{}", "{missing:?}");
        }
        let given = r#"{"query":"rust"}"#;
        let sent = call(Some(given)).as_request().expect("a call with an id");
        assert_eq!(sent.function.arguments, given);
    }

    /// A stored conversation can hold a call whose arguments were recorded empty. It reads back as
    /// `{}`, so a resumed session sends the model a call it can read.
    #[test]
    fn a_stored_call_with_empty_arguments_reads_back_as_an_empty_object() {
        let stored = |arguments: &str| -> ToolCallRequest {
            serde_json::from_value(serde_json::json!({
                "id": "call_1",
                "type": "function",
                "function": {"name": "list", "arguments": arguments},
            }))
            .expect("a stored call")
        };
        assert_eq!(stored("").function.arguments, "{}");
        assert_eq!(stored("  ").function.arguments, "{}");
        let given = r#"{"query":"rust"}"#;
        assert_eq!(stored(given).function.arguments, given);
    }

    /// Vertex AI attaches a thought signature to a call and refuses the next request on a model that
    /// requires it unless the call comes back with it. Kept through the stream, and through the
    /// non-streamed reply, to the request built from the call.
    #[test]
    fn a_tool_calls_extra_content_is_kept_from_the_stream_and_sent_back() {
        let signature = serde_json::json!({"google": {"thought_signature": "opaque-signature"}});
        let chunk = |raw: &str| -> ChatChunk { serde_json::from_str(raw).expect("a chunk") };
        let mut acc = StreamAccumulator::new();
        acc.push(chunk(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"pa"},
                "extra_content":{"google":{"thought_signature":"opaque-signature"}}}]}}]}"#,
        ));
        acc.push(chunk(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"a.rs\"}"}}]}}]}"#,
        ));
        let calls = acc.tool_calls();
        assert_eq!(calls[0].extra_content.as_ref(), Some(&signature));
        let sent = serde_json::to_value(calls[0].as_request().expect("a call with an id"))
            .expect("serializes");
        assert_eq!(sent["extra_content"], signature);

        let raw = r#"{"choices":[{"message":{"role":"assistant","tool_calls":[
            {"id":"call_2","type":"function","function":{"name":"read_file","arguments":"{}"},
             "extra_content":{"google":{"thought_signature":"opaque-signature"}}}
        ]}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        let sent = serde_json::to_value(parsed.tool_calls()[0].as_request().expect("an id"))
            .expect("serializes");
        assert_eq!(sent["extra_content"], signature);
    }

    #[test]
    fn a_tool_call_without_extra_content_is_built_as_before() {
        let raw = r#"{"choices":[{"message":{"tool_calls":[
            {"id":"call_1","function":{"name":"list","arguments":"{}"}}
        ]}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        let sent = serde_json::to_value(parsed.tool_calls()[0].as_request().expect("an id"))
            .expect("serializes");
        assert!(sent.get("extra_content").is_none(), "{sent}");
    }

    /// A session record written before the member existed carries none, and reads back without
    /// growing one when it is written again.
    #[test]
    fn a_record_written_before_extra_content_reads_back_unchanged() {
        let stored = serde_json::json!({
            "id": "call_1",
            "type": "function",
            "function": {"name": "list", "arguments": "{}"},
        });
        let call: ToolCallRequest = serde_json::from_value(stored.clone()).expect("a stored call");
        assert!(call.extra_content.is_none());
        assert_eq!(serde_json::to_value(&call).expect("serializes"), stored);
    }

    /// A conversation saved with a Vertex call and opened again must still send the call back with
    /// the signature, or the first request after the resume is refused.
    #[test]
    fn a_stored_call_carrying_extra_content_reads_back_with_it() {
        let stored = serde_json::json!({
            "id": "call_1",
            "type": "function",
            "function": {"name": "list", "arguments": "{}"},
            "extra_content": {"google": {"thought_signature": "opaque-signature"}},
        });
        let call: ToolCallRequest = serde_json::from_value(stored.clone()).expect("a stored call");
        assert_eq!(call.extra_content.as_ref(), Some(&stored["extra_content"]));
        assert_eq!(serde_json::to_value(&call).expect("serializes"), stored);
    }

    #[test]
    fn extra_content_is_taken_from_every_call_in_a_body_and_the_call_stays() {
        let mut body = serde_json::json!({"messages": [
            {"role": "user", "content": "hi"},
            {"role": "assistant", "tool_calls": [
                {"id": "a", "type": "function", "function": {"name": "f", "arguments": "{}"}, "extra_content": {"x": 1}},
                {"id": "b", "type": "function", "function": {"name": "g", "arguments": "{}"}}
            ]}
        ]});
        remove_extra_content(&mut body);
        let calls = &body["messages"][1]["tool_calls"];
        assert_eq!(calls[0]["id"], "a");
        assert_eq!(calls[1]["id"], "b");
        assert!(calls[0].get("extra_content").is_none());
    }

    /// A call stored under a name no chat completions service takes is sent under the fixed word,
    /// with its id, and a name that fits is left as it is. The name is never cut to fit.
    #[test]
    fn a_tool_name_outside_the_pattern_is_replaced_in_every_call_of_a_body() {
        let long = "a".repeat(65);
        let fits = "b".repeat(64);
        let mut body = serde_json::json!({"messages": [
            {"role": "assistant", "tool_calls": [
                {"id": "a", "type": "function", "function": {"name": "check the weather", "arguments": "{}"}},
                {"id": "b", "type": "function", "function": {"name": "functions.read", "arguments": "{}"}},
                {"id": "c", "type": "function", "function": {"name": long, "arguments": "{}"}},
                {"id": "d", "type": "function", "function": {"name": fits, "arguments": "{}"}},
                {"id": "e", "type": "function", "function": {"name": "read_file-2", "arguments": "{}"}}
            ]},
            {"role": "tool", "tool_call_id": "a", "content": "no such tool"}
        ]});
        spell_tool_names(&mut body);
        let calls = &body["messages"][0]["tool_calls"];
        for (at, id) in ["a", "b", "c"].into_iter().enumerate() {
            assert_eq!(calls[at]["id"], id);
            assert_eq!(calls[at]["function"]["name"], UNKNOWN_TOOL, "{id}");
        }
        assert_eq!(calls[3]["function"]["name"], fits.as_str());
        assert_eq!(calls[4]["function"]["name"], "read_file-2");
        assert_eq!(body["messages"][1]["tool_call_id"], "a");
    }

    /// A wire refuses the whole request for a tool name outside its pattern, so the fixed word is
    /// chosen by exactly this check: a boundary that is too wide sends a name the wire refuses, and
    /// one that is too narrow replaces a name the wire takes. The samples sit on both sides of each
    /// limit (64 and 65 characters, `.`, `:`, `/` and a non-ASCII letter).
    #[test]
    fn a_name_is_taken_by_a_wire_only_as_one_to_sixty_four_letters_digits_underscores_and_hyphens()
    {
        for fits in [
            "a",
            "read_file",
            "mcp__weather__get-forecast",
            "z".repeat(64).as_str(),
        ] {
            assert!(is_wire_tool_name(fits), "{fits}");
        }
        for refused in ["", "a b", "a.b", "a:b", "é", "a/b", "z".repeat(65).as_str()] {
            assert!(!is_wire_tool_name(refused), "{refused}");
        }
    }

    #[test]
    fn a_missing_model_is_tolerated() {
        let raw = r#"{"choices":[{"message":{"content":"x"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert!(parsed.model.is_none());
        assert_eq!(parsed.first_content().as_deref(), Some("x"));
    }
    #[test]
    fn usage_is_parsed_when_the_server_reports_it() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":120,"completion_tokens":34},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().prompt_tokens, 120);
        assert_eq!(parsed.usage().completion_tokens, 34);
        assert_eq!(parsed.usage().total(), 154);
        assert!(parsed.usage().usage_stated);
    }

    /// A reply with no usage block states no usage, and one with both counts does. The swarm
    /// record writes no count for the first.
    ///
    /// Rejects: a reply whose absent usage block reads as a stated zero, and one stated from a
    /// single count.
    #[test]
    fn a_response_states_usage_only_where_it_holds_both_counts() {
        let without = r#"{"model":"m","choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(without).unwrap();
        assert!(!parsed.usage().usage_stated);
        let only_output = r#"{"model":"m","usage":{"completion_tokens":4},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(only_output).unwrap();
        assert!(!parsed.usage().usage_stated);
        let only_prompt = r#"{"model":"m","usage":{"prompt_tokens":4},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(only_prompt).unwrap();
        assert!(!parsed.usage().usage_stated);
        assert_eq!(parsed.usage().prompt_tokens, 4);
        let only_cache_counts = r#"{"model":"m","usage":{"prompt_cache_hit_tokens":3,
            "prompt_cache_miss_tokens":1},"choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(only_cache_counts).unwrap();
        assert!(!parsed.usage().usage_stated);
        let with = r#"{"model":"m","usage":{"prompt_tokens":0,"completion_tokens":0},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(with).unwrap();
        assert!(parsed.usage().usage_stated);
        let deepseek = r#"{"model":"m","usage":{"completion_tokens":2,
            "prompt_cache_hit_tokens":3,"prompt_cache_miss_tokens":1},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(deepseek).unwrap();
        assert!(parsed.usage().usage_stated);
    }

    fn counted(prompt: u64, completion: u64, usage_stated: bool) -> Usage {
        Usage {
            prompt_tokens: prompt,
            completion_tokens: completion,
            usage_stated,
            ..Usage::default()
        }
    }

    /// A sum is stated only where every request in it was. An empty tally holds no request, so it
    /// takes the flag of what is added, and a side that holds no figure adds nothing to the flag.
    ///
    /// Rejects: a sum that is stated where either part was.
    #[test]
    fn a_sum_is_stated_only_where_each_request_in_it_was() {
        let mut total = Usage::default();
        total.add(counted(10, 2, true));
        assert!(total.usage_stated, "an empty tally takes the flag added");
        total.add(counted(5, 1, true));
        assert!(total.usage_stated, "stated and stated stays stated");
        assert_eq!((total.prompt_tokens, total.completion_tokens), (15, 3));
        total.add(counted(4, 1, false));
        assert!(
            !total.usage_stated,
            "an unstated reply makes the sum unstated"
        );
        total.add(counted(1, 1, true));
        assert!(!total.usage_stated, "a stated reply does not restore it");

        let mut unstated = counted(10, 2, false);
        unstated.add(counted(5, 1, true));
        assert!(!unstated.usage_stated, "unstated and stated is unstated");

        let mut stated = counted(10, 2, true);
        stated.add(Usage::default());
        assert!(stated.usage_stated, "a side with no figure adds no request");
    }

    /// A request that was made and whose reply held no usage is unstated, even where it measured
    /// nothing, so a sum with it is unstated.
    ///
    /// Rejects: `add_request` that skips an empty side as `add` does.
    #[test]
    fn a_request_that_stated_nothing_makes_the_sum_of_requests_unstated() {
        let mut sum = counted(10, 2, true);
        sum.add_request(Usage::default());
        assert!(!sum.usage_stated);
        assert_eq!((sum.prompt_tokens, sum.completion_tokens), (10, 2));

        let mut both = counted(10, 2, true);
        both.add_request(counted(1, 1, true));
        assert!(both.usage_stated);
    }

    /// Not every server reports usage, and a missing count must read as zero rather than
    /// failing the response: the indicator is cosmetic, the reply is not.
    #[test]
    fn a_response_without_usage_reports_zero() {
        let raw = r#"{"model":"m","choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage(), Usage::default());
        assert_eq!(parsed.usage().total(), 0);
    }

    fn cost_of(usage: &str) -> Costs {
        let raw = format!(
            r#"{{"model":"m","usage":{usage},"choices":[{{"message":{{"content":"hi"}}}}]}}"#
        );
        serde_json::from_str::<ChatResponse>(&raw)
            .unwrap()
            .usage()
            .cost
    }

    /// SESSION-43: a figure the usage object states is kept in millionths of the currency, in the
    /// closed unit the driver names, and the reply that stated it is counted.
    #[test]
    fn a_stated_cost_is_kept_in_millionths_with_the_unit_the_driver_names() {
        assert_eq!(
            cost_of(r#"{"prompt_tokens":1,"cost":0.0025}"#),
            Costs::of(2_500, Currency::Credits),
            "an unnamed unit is the service's credits"
        );
        assert_eq!(
            cost_of(r#"{"prompt_tokens":1,"cost":2,"currency":"USD"}"#),
            Costs::of(2_000_000, Currency::Usd)
        );
        assert_eq!(
            cost_of(r#"{"prompt_tokens":1,"cost":0}"#),
            Costs::of(0, Currency::Credits),
            "a stated zero is a cost of zero and not an absent one"
        );
    }

    /// SESSION-43: a reply that states no cost, or one that is not a usable number, or names a
    /// unit the driver has no word for, leaves the cost empty and does not fail the reply.
    #[test]
    fn a_cost_that_is_not_a_usable_figure_is_dropped_without_failing_the_reply() {
        for (what, usage) in [
            ("none stated", r#"{"prompt_tokens":1}"#),
            ("text", r#"{"prompt_tokens":1,"cost":"3"}"#),
            ("null", r#"{"prompt_tokens":1,"cost":null}"#),
            ("an object", r#"{"prompt_tokens":1,"cost":{"a":1}}"#),
            ("negative", r#"{"prompt_tokens":1,"cost":-1}"#),
            ("negative fraction", r#"{"prompt_tokens":1,"cost":-0.5}"#),
            ("too large", r#"{"prompt_tokens":1,"cost":1000000001}"#),
            ("too large fraction", r#"{"prompt_tokens":1,"cost":1e12}"#),
            (
                "an unknown unit",
                r#"{"prompt_tokens":1,"cost":1,"currency":"EUR"}"#,
            ),
            (
                "a unit that is not text",
                r#"{"prompt_tokens":1,"cost":1,"currency":5}"#,
            ),
            (
                "no prompt count of its own",
                r#"{"completion_tokens":1,"cost":1}"#,
            ),
        ] {
            let costs = cost_of(usage);
            assert!(costs.is_empty(), "{what}: {costs:?}");
            assert_eq!(costs, Costs::default(), "{what}");
        }
    }

    /// SESSION-43: the unit is the closed word the driver maps a `currency` field to, so a name
    /// that is very long, or one with control characters, a line break or an escape sequence in it,
    /// drops the figure and keeps no text, while `"USD"` and an absent field are the two units
    /// read.
    ///
    /// The faults it rejects: a currency matched by prefix or after trimming, so that a long string
    /// starting `USD` or `"USD\n"` is kept as dollars; a currency of unbounded length or with
    /// control characters accepted as a unit; a reply failed over its currency; an absent currency
    /// dropped with the figure; a figure stated with a dropped currency kept as credits.
    #[test]
    fn a_currency_that_is_overlong_or_holds_control_characters_drops_the_figure() {
        let overlong = format!("USD{}", "x".repeat(4096));
        for (what, word) in [
            ("overlong", overlong.as_str()),
            ("a line break after the unit", "USD\\n"),
            ("a null byte after the unit", "USD\\u0000"),
            ("an escape sequence", "\\u001b[31mUSD"),
            ("a tab", "\\tUSD"),
            ("a different case", "usd"),
            ("a trailing space", "USD "),
            ("empty", ""),
        ] {
            let costs = cost_of(&format!(
                r#"{{"prompt_tokens":1,"cost":1,"currency":"{word}"}}"#
            ));
            assert_eq!(costs, Costs::default(), "{what}");
        }
        assert_eq!(
            cost_of(r#"{"prompt_tokens":1,"cost":1,"currency":"USD"}"#),
            Costs::of(1_000_000, Currency::Usd)
        );
        assert_eq!(
            cost_of(r#"{"prompt_tokens":1,"cost":1}"#),
            Costs::of(1_000_000, Currency::Credits)
        );
    }

    /// SESSION-43: sums keep each currency to itself, tell a stated zero from nothing stated, count
    /// the replies that stated one, and saturate.
    #[test]
    fn costs_add_per_currency_and_saturate() {
        let mut total = Costs::default();
        assert_eq!(total.in_currency(Currency::Credits), None);
        total.add(Costs::of(0, Currency::Credits));
        assert_eq!(total.in_currency(Currency::Credits), Some(0));
        assert_eq!(total.in_currency(Currency::Usd), None);
        total.add(Costs::of(7, Currency::Usd));
        total.add(Costs::of(5, Currency::Credits));
        assert_eq!(total.in_currency(Currency::Credits), Some(5));
        assert_eq!(total.in_currency(Currency::Usd), Some(7));
        assert_eq!(total.replies, 3);
        total.add(Costs::of(u64::MAX, Currency::Usd));
        assert_eq!(total.in_currency(Currency::Usd), Some(u64::MAX));
    }

    /// SESSION-43: the cost on a usage total follows `Usage::add`, so a turn's figure is the sum of
    /// its requests'.
    #[test]
    fn adding_usage_adds_the_costs() {
        let usage = |micros| Usage {
            prompt_tokens: 1,
            cost: Costs::of(micros, Currency::Credits),
            ..Default::default()
        };
        let mut total = usage(10);
        total.add(usage(32));
        assert_eq!(total.cost.in_currency(Currency::Credits), Some(42));
        assert_eq!(total.cost.replies, 2);
    }

    /// SESSION-43: the usage chunk that ends a stream states the cost as the whole reply would.
    #[test]
    fn a_streamed_usage_chunk_states_its_cost() {
        let mut accumulated = StreamAccumulator::new();
        accumulated.push(
            serde_json::from_str(
                r#"{"model":"m","choices":[{"delta":{"content":"hi"},"finish_reason":"stop"}]}"#,
            )
            .unwrap(),
        );
        accumulated.push(
            serde_json::from_str(
                r#"{"model":"m","choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2,"cost":0.5}}"#,
            )
            .unwrap(),
        );
        let (_, _, _, usage) = accumulated.finish();
        assert_eq!(usage.cost, Costs::of(500_000, Currency::Credits));
    }

    /// A partial usage object must not fail either.
    #[test]
    fn a_partial_usage_object_parses() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":9},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().total(), 9);
    }

    /// A gateway that caches states how much of the prompt it did not read again. Reading it costs
    /// a field, and without it a session behind such a gateway cannot say whether caching is on.
    #[test]
    fn the_cache_figure_is_read_out_of_the_details_object() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":1200,"completion_tokens":34,
            "prompt_tokens_details":{"cached_tokens":1100}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().cached.read_tokens, 1100);
        // Inside the prompt rather than beside it, so nothing about the total moved.
        assert_eq!(parsed.usage().prompt_tokens, 1200);
    }

    /// OpenAI's published description of the usage block names a `cache_write_tokens` beside
    /// `cached_tokens` ([BACKEND-31]). A reply that states it reports that write, and the prompt
    /// total, the completion count and the read are what they were without it: this reader neither
    /// adds the write to the prompt total nor takes it from it.
    ///
    /// [BACKEND-31]: ../../../docs/specs/backends.md#BACKEND-31
    #[test]
    fn a_cache_write_figure_beside_the_cached_one_is_read_as_the_write() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":1200,"completion_tokens":34,
            "prompt_tokens_details":{"cached_tokens":1100,"cache_write_tokens":90,"audio_tokens":0}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).expect("a reply with the extra field");
        assert_eq!(
            parsed.usage().cached,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 1100,
                written_tokens: 90,
                stated: true
            }
        );
        assert_eq!(parsed.usage().prompt_tokens, 1200);
        assert_eq!(parsed.usage().completion_tokens, 34);
        assert_eq!(parsed.usage().total(), 1234);
    }

    /// BACKEND-31: a whole reply from `api.openai.com`, in the keys it writes. The details object
    /// holds `audio_tokens` beside the cache figures, a model that states a write has it there, and
    /// both figures are counted inside the prompt, so the total is the prompt and the completion
    /// and the write is not added to it. A model that states no write is one a turn reports a
    /// write of zero for, even on a first request that a repeat then read from the cache: a write
    /// inferred from the prompt and the read would be a figure no reply stated.
    #[test]
    fn a_whole_reply_as_openai_sends_it_reports_the_cache_figures_it_states() {
        for shape in openai_chat::USAGE_SHAPES {
            let raw = openai_chat::whole_reply(shape.model, shape.json);
            let parsed: ChatResponse =
                serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{}: {e}", shape.what));
            let stated: serde_json::Value = serde_json::from_str(shape.json).expect("usage");
            assert_eq!(
                parsed.usage().cached,
                Cached {
                    written_1h_tokens: 0,
                    read_tokens: shape.read_tokens,
                    written_tokens: shape.written_tokens,
                    stated: true
                },
                "{}",
                shape.what
            );
            assert_eq!(
                parsed.usage().prompt_tokens,
                shape.prompt_tokens,
                "{}",
                shape.what
            );
            assert_eq!(
                parsed.usage().completion_tokens,
                shape.completion_tokens,
                "{}",
                shape.what
            );
            assert_eq!(
                parsed.usage().total(),
                stated["total_tokens"],
                "the total moved with the cache figures: {}",
                shape.what
            );
        }
    }

    /// A round that established a prefix and read nothing back states a write beside a read of
    /// zero, or a write alone. Each figure is read whether or not the other is stated.
    #[test]
    fn a_cache_write_is_read_with_no_cached_figure_beside_it() {
        for details in [
            r#"{"cache_write_tokens":90}"#,
            r#"{"cached_tokens":0,"cache_write_tokens":90}"#,
            r#"{"cached_tokens":null,"cache_write_tokens":90}"#,
        ] {
            let raw = format!(
                r#"{{"model":"m","usage":{{"prompt_tokens":100,"prompt_tokens_details":{details}}},
                "choices":[{{"message":{{"content":"hi"}}}}]}}"#
            );
            let parsed: ChatResponse =
                serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{details} was refused: {e}"));
            assert_eq!(
                parsed.usage().cached,
                Cached {
                    written_1h_tokens: 0,
                    read_tokens: 0,
                    written_tokens: 90,
                    stated: true
                },
                "{details}"
            );
        }
    }

    /// A gateway may state the write as `null`, as text, as a fraction, as a negative number or as
    /// something that is not a number at all, and a whole number written with a fraction or an
    /// exponent (`90.0`, `9e1`) is a float to the JSON reader, not an unsigned integer. Reading the
    /// figure is worth a field and no more, so each of those reads as a service that stated no
    /// write, leaves the cached figure and the rest of the usage read, and does not fail the reply
    /// it arrived on and with it the turn.
    #[test]
    fn a_cache_write_not_written_as_an_unsigned_integer_reads_as_silence_and_does_not_fail_the_reply()
     {
        for write in [
            "null",
            r#""90""#,
            r#""many""#,
            "90.5",
            "90.0",
            "9e1",
            "-90",
            "true",
            "[90]",
            r#"{"tokens":90}"#,
            "18446744073709551616",
        ] {
            let raw = format!(
                r#"{{"model":"m","usage":{{"prompt_tokens":1200,"completion_tokens":34,
                "prompt_tokens_details":{{"cached_tokens":1100,"cache_write_tokens":{write}}}}},
                "choices":[{{"message":{{"content":"hi"}}}}]}}"#
            );
            let parsed: ChatResponse =
                serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{write} was refused: {e}"));
            assert_eq!(
                parsed.usage().cached,
                Cached {
                    written_1h_tokens: 0,
                    read_tokens: 1100,
                    written_tokens: 0,
                    stated: true
                },
                "{write}"
            );
            assert_eq!(parsed.usage().prompt_tokens, 1200, "{write}");
            assert_eq!(parsed.usage().completion_tokens, 34, "{write}");
        }
    }

    /// The field is the newer half of this protocol and plenty of servers state neither it nor the
    /// object holding it, so both absences have to read as a server that said nothing.
    #[test]
    fn a_usage_object_without_cache_figures_still_parses() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":9,"prompt_tokens_details":{}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().cached, Cached::default());
        assert!(!parsed.usage().cached.any());
    }

    /// A reply that states a cache read of zero is a round that missed, and one whose details hold
    /// no cache figure, or a `null` one, is a service that said nothing. A session record keeps a
    /// block for the first and none for the second, so the reader has to tell them apart.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stated_zero_is_a_cache_figure_and_an_absent_or_null_one_is_not() {
        for (details, stated) in [
            (r#"{"cached_tokens":0}"#, true),
            (r#"{"cache_write_tokens":0}"#, true),
            (r#"{"audio_tokens":0}"#, false),
            (r#"{"cached_tokens":null}"#, false),
            (r#"{"cached_tokens":null,"cache_write_tokens":"90"}"#, false),
            ("null", false),
        ] {
            let raw = format!(
                r#"{{"model":"m","usage":{{"prompt_tokens":9,"prompt_tokens_details":{details}}},
                "choices":[{{"message":{{"content":"hi"}}}}]}}"#
            );
            let parsed: ChatResponse = serde_json::from_str(&raw).expect("a reply");
            assert_eq!(parsed.usage().cached.stated, stated, "{details}");
        }
    }

    /// A missing figure is silence, which BACKEND-31 keeps apart from a miss. Classifying every
    /// zero read as a stated-zero miss would count a service that said nothing as a miss.
    #[test]
    fn an_unstated_cache_figure_is_not_a_cache_miss() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":1000,"completion_tokens":1},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert!(!parsed.usage().cached.stated);
        assert_eq!(
            cache_miss_category(&parsed.usage()),
            CacheMissCategory::Unstated
        );
    }

    /// A stated read of zero is a miss: nothing was served from cache. Treating a stated zero as
    /// silence, or as a full hit because the prompt is also zero, would drop that miss.
    #[test]
    fn a_stated_zero_cache_read_is_a_cache_miss() {
        for usage in [
            r#"{"prompt_tokens":1000,"completion_tokens":1,"prompt_tokens_details":{"cached_tokens":0}}"#,
            r#"{"prompt_tokens":0,"completion_tokens":1,"prompt_tokens_details":{"cached_tokens":0}}"#,
        ] {
            let raw = format!(
                r#"{{"model":"m","usage":{usage},"choices":[{{"message":{{"content":"hi"}}}}]}}"#
            );
            let parsed: ChatResponse = serde_json::from_str(&raw).unwrap();
            assert!(parsed.usage().cached.stated, "{usage}");
            assert_eq!(parsed.usage().cached.read_tokens, 0, "{usage}");
            assert_eq!(
                cache_miss_category(&parsed.usage()),
                CacheMissCategory::StatedZero,
                "{usage}"
            );
        }
    }

    /// A stated read above zero with prompt tokens left over has no local cause. Calling every
    /// positive read a full hit, or inventing a provider cause for the remainder, would hide that.
    #[test]
    fn a_stated_partial_cache_read_is_a_cache_miss_with_no_local_cause() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":1000,"completion_tokens":1,
            "prompt_tokens_details":{"cached_tokens":400}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(
            cache_miss_category(&parsed.usage()),
            CacheMissCategory::CauseNotDetermined
        );
    }

    /// A GPT-6.2 or later Responses prompt of 1,000 tokens that holds 250 of uncached instructions
    /// and read the other 750 read all it could. Comparing the read with the whole prompt would
    /// count that as a partial miss, and a read of 749 is still one, with the instruction amount
    /// kept apart from both uncached figures.
    #[test]
    fn a_full_read_of_the_eligible_prefix_is_not_a_miss_but_a_partial_one_still_is() {
        let usage = |read: u64| Usage {
            prompt_tokens: 1000,
            cached: Cached {
                read_tokens: read,
                stated: true,
                ..Cached::default()
            },
            ..Usage::default()
        };
        assert_eq!(
            cache_miss_category(&usage(750)),
            CacheMissCategory::CauseNotDetermined,
            "without the estimate the read is partial"
        );
        assert_eq!(
            cache_miss_category_excluding(&usage(750), 250),
            CacheMissCategory::NotACause
        );
        assert_eq!(
            cache_miss_category_excluding(&usage(749), 250),
            CacheMissCategory::CauseNotDetermined
        );
        assert_eq!(
            cache_miss_category_excluding(&usage(0), 250),
            CacheMissCategory::StatedZero,
            "a read of zero stays a miss whatever the instructions were"
        );
        assert_eq!(
            cache_miss_category_excluding(&Usage::default(), 250),
            CacheMissCategory::Unstated,
            "absent usage metadata stays unstated"
        );

        let mut counts = CacheMissCounts::default();
        counts.record_excluding(&usage(750), 250);
        assert_eq!(counts.misses(), 0);
        assert_eq!(counts.instruction_requests, 1);
        assert_eq!(counts.instruction_uncached, 250);
        counts.record_excluding(&usage(700), 250);
        assert_eq!(counts.cause_not_determined, 1);
        assert_eq!(
            counts.cause_not_determined_uncached, 50,
            "the uncached figure leaves the instruction amount out"
        );
        assert_eq!(counts.instruction_uncached, 500);
    }

    /// An estimate larger than the prompt is cut to the prompt, and a request with no stated read
    /// records no instruction amount, so a figure the service did not report is not invented.
    #[test]
    fn the_instruction_amount_is_kept_only_where_a_read_was_stated_and_within_the_prompt() {
        let mut counts = CacheMissCounts::default();
        let stated = Usage {
            prompt_tokens: 100,
            cached: Cached {
                read_tokens: 10,
                stated: true,
                ..Cached::default()
            },
            ..Usage::default()
        };
        counts.record_excluding(&stated, 5_000);
        assert_eq!(counts.instruction_uncached, 100);
        let mut unstated = CacheMissCounts::default();
        unstated.record_excluding(&Usage::default(), 5_000);
        assert_eq!(unstated.unstated, 1);
        assert_eq!(unstated.instruction_requests, 0);
        assert_eq!(unstated.instruction_uncached, 0);

        let mut zero = CacheMissCounts::default();
        let stated_zero = Usage {
            prompt_tokens: 100,
            cached: Cached {
                read_tokens: 0,
                stated: true,
                ..Cached::default()
            },
            ..Usage::default()
        };
        zero.record_excluding(&stated_zero, 40);
        assert_eq!(zero.stated_zero, 1);
        assert_eq!(zero.instruction_requests, 0, "a stated zero kept an amount");
        assert_eq!(zero.instruction_uncached, 0);
        assert_eq!(
            zero.stated_zero_uncached, 100,
            "the estimate was taken off a stated zero"
        );
    }

    /// The estimate is a length, never above the cap, and rounds up.
    #[test]
    fn the_instruction_estimate_is_derived_from_a_length_and_bounded() {
        assert_eq!(instruction_estimate(0), 0);
        assert_eq!(instruction_estimate(1), 1);
        assert_eq!(instruction_estimate(4), 1);
        assert_eq!(instruction_estimate(5), 2);
        assert_eq!(instruction_estimate(4_000), 1_000);
        assert_eq!(instruction_estimate(usize::MAX), MAX_INSTRUCTION_ESTIMATE);
    }

    /// Only a name that declares GPT 6.2 or later, from the configured model alone, has uncached
    /// top-level instructions.
    #[test]
    fn only_a_declared_gpt_6_2_or_later_has_uncached_instructions() {
        for later in [
            "gpt-6.2",
            "gpt-6.2-sol",
            "gpt-6.10",
            "gpt-7",
            "openai/gpt-6.3-terra",
        ] {
            assert!(instructions_uncached_for(later), "{later}");
        }
        for earlier in [
            "gpt-6.1-sol",
            "gpt-6-astra",
            "gpt-6",
            "gpt-5.6-luna",
            "gpt-",
            "gpt-x",
            "claude-6.2",
            "my-gpt-6.2",
            "",
        ] {
            assert!(!instructions_uncached_for(earlier), "{earlier}");
        }
    }

    /// A stated read equal to the prompt covered it. Classifying every positive read as a miss
    /// without a local cause would count that hit as unexplained.
    #[test]
    fn a_stated_full_cache_hit_is_not_a_cache_miss() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":1000,"completion_tokens":1,
            "prompt_tokens_details":{"cached_tokens":1000}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(
            cache_miss_category(&parsed.usage()),
            CacheMissCategory::NotACause
        );
    }

    /// A stated read above the prompt still covered it. Comparing the two counts for inequality,
    /// instead of an uncached remainder, would call that read a miss without a local cause.
    #[test]
    fn a_stated_cache_read_above_the_prompt_is_not_a_cache_miss() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":1000,"completion_tokens":1,
            "prompt_tokens_details":{"cached_tokens":1200}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(
            cache_miss_category(&parsed.usage()),
            CacheMissCategory::NotACause
        );
    }

    /// DeepSeek hit and miss counts are already the cache read and the prompt total. A category
    /// of their own, or a different category from the same folded figures, would be a provider
    /// cause this classifier does not have.
    #[test]
    fn a_deepseek_usage_folded_into_cached_is_not_its_own_cache_miss_category() {
        let deepseek = r#"{"model":"m","usage":{"completion_tokens":1,
            "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let folded = r#"{"model":"m","usage":{"prompt_tokens":100,"completion_tokens":1,
            "prompt_tokens_details":{"cached_tokens":80}},
            "choices":[{"message":{"content":"a different reply"}}]}"#;
        let from_deepseek: ChatResponse = serde_json::from_str(deepseek).unwrap();
        let from_standard: ChatResponse = serde_json::from_str(folded).unwrap();
        assert_eq!(from_deepseek.usage().prompt_tokens, 100);
        assert_eq!(from_deepseek.usage().cached.read_tokens, 80);
        assert!(from_deepseek.usage().cached.stated);
        assert_eq!(
            cache_miss_category(&from_deepseek.usage()),
            cache_miss_category(&from_standard.usage())
        );
        assert_eq!(
            cache_miss_category(&from_deepseek.usage()),
            CacheMissCategory::CauseNotDetermined
        );
    }

    fn counted_usage(prompt: u64, read: u64, stated: bool) -> Usage {
        Usage {
            prompt_tokens: prompt,
            completion_tokens: 0,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: read,
                written_tokens: 0,
                stated,
            },
            cost: Costs::default(),
            usage_stated: true,
        }
    }

    /// A missing figure is silence. Counting it as a miss, or adding its prompt to the uncached
    /// denominator, would put a service that said nothing into the unexplained share.
    #[test]
    fn an_unstated_usage_is_outside_both_denominators() {
        let mut counts = CacheMissCounts::default();
        counts.record(&counted_usage(1000, 0, false));
        assert_eq!(counts.unstated, 1);
        assert_eq!(counts.misses(), 0);
        assert_eq!(counts.uncached_tokens(), 0);
        assert_eq!(counts.unexplained_of_misses_permille(), None);
        assert_eq!(counts.unexplained_of_uncached_permille(), None);
    }

    /// A stated read of zero is a miss with a local cause, including a prompt of zero. Leaving
    /// its prompt out of the token denominator would shrink that base, and a share of 0 of N
    /// is still a share.
    #[test]
    fn a_stated_zero_miss_adds_its_prompt_to_the_uncached_denominator() {
        let mut counts = CacheMissCounts::default();
        counts.record(&counted_usage(1000, 0, true));
        assert_eq!(counts.stated_zero, 1);
        assert_eq!(counts.misses(), 1);
        assert_eq!(counts.stated_zero_uncached, 1000);
        assert_eq!(counts.uncached_tokens(), 1000);
        assert_eq!(counts.unexplained_misses(), 0);
        assert_eq!(counts.unexplained_of_misses_permille(), Some(0));
        assert_eq!(counts.unexplained_of_uncached_permille(), Some(0));

        counts.record(&counted_usage(0, 0, true));
        assert_eq!(counts.misses(), 2);
        assert_eq!(counts.uncached_tokens(), 1000);
    }

    /// A stated read above zero with prompt tokens left over has no local cause. Counting it as
    /// a stated zero, or taking the whole prompt instead of the remainder, would hide that or
    /// inflate the token denominator. Alone, it is the whole of both shares.
    #[test]
    fn a_partial_miss_is_the_whole_unexplained_share() {
        let mut counts = CacheMissCounts::default();
        counts.record(&counted_usage(1000, 400, true));
        assert_eq!(counts.cause_not_determined, 1);
        assert_eq!(counts.cause_not_determined_uncached, 600);
        assert_eq!(counts.unexplained_misses(), 1);
        assert_eq!(counts.unexplained_uncached_tokens(), 600);
        assert_eq!(counts.misses(), 1);
        assert_eq!(counts.uncached_tokens(), 600);
        assert_eq!(counts.unexplained_of_misses_permille(), Some(1000));
        assert_eq!(counts.unexplained_of_uncached_permille(), Some(1000));
    }

    /// A stated read that covers the prompt is not a miss, including a read above the prompt.
    /// Counting either as a miss would put a hit in a denominator.
    #[test]
    fn a_full_cache_hit_is_outside_both_denominators() {
        let mut counts = CacheMissCounts::default();
        counts.record(&counted_usage(1000, 1000, true));
        assert_eq!(counts.misses(), 0);
        assert_eq!(counts.uncached_tokens(), 0);
        counts.record(&counted_usage(1000, 1200, true));
        assert_eq!(counts.misses(), 0);
        assert_eq!(counts.uncached_tokens(), 0);
        assert_eq!(counts.stated_zero, 0);
        assert_eq!(counts.cause_not_determined, 0);
    }

    /// No misses means there is no share. `Some(0)` would say a share was taken of an empty
    /// denominator.
    #[test]
    fn a_zero_miss_count_does_not_divide() {
        let counts = CacheMissCounts::default();
        assert_eq!(counts.misses(), 0);
        assert_eq!(counts.uncached_tokens(), 0);
        assert_eq!(counts.unexplained_of_misses_permille(), None);
        assert_eq!(counts.unexplained_of_uncached_permille(), None);
    }

    /// Unstated requests stay out of both denominators. Counting every miss as unexplained, or
    /// folding the unstated prompt into the token base, would change the shares.
    #[test]
    fn mixed_misses_exclude_unstated_requests_from_both_shares() {
        let mut counts = CacheMissCounts::default();
        counts.record(&counted_usage(1000, 0, true));
        counts.record(&counted_usage(1000, 400, true));
        counts.record(&counted_usage(1000, 0, false));
        assert_eq!(counts.unstated, 1);
        assert_eq!(counts.misses(), 2);
        assert_eq!(counts.unexplained_misses(), 1);
        assert_eq!(counts.unexplained_of_misses_permille(), Some(500));
        assert_eq!(counts.uncached_tokens(), 1600);
        assert_eq!(counts.unexplained_uncached_tokens(), 600);
        assert_eq!(counts.unexplained_of_uncached_permille(), Some(375));
    }

    /// 1 of 3 is 333, not 334, and 1 of 4 is 250. Rounding the third up would show 33.4%.
    #[test]
    fn an_unexplained_share_truncates_toward_zero() {
        let mut one_of_three = CacheMissCounts::default();
        one_of_three.record(&counted_usage(1000, 400, true));
        one_of_three.record(&counted_usage(1000, 0, true));
        one_of_three.record(&counted_usage(1000, 0, true));
        assert_eq!(one_of_three.misses(), 3);
        assert_eq!(one_of_three.unexplained_of_misses_permille(), Some(333));

        let mut one_of_four = CacheMissCounts::default();
        one_of_four.record(&counted_usage(1000, 400, true));
        one_of_four.record(&counted_usage(1000, 0, true));
        one_of_four.record(&counted_usage(1000, 0, true));
        one_of_four.record(&counted_usage(1000, 0, true));
        assert_eq!(one_of_four.misses(), 4);
        assert_eq!(one_of_four.unexplained_of_misses_permille(), Some(250));
    }

    /// A record written before these fields existed has no object, or lacks a field. Either must
    /// read as zeros, or an old file would fail to open or show misses it never counted.
    #[test]
    fn an_old_cache_miss_counts_object_reads_as_zeros() {
        let empty = serde_json::from_str::<CacheMissCounts>("{}");
        assert!(empty.is_ok(), "{empty:?}");
        assert_eq!(empty.unwrap(), CacheMissCounts::default());

        let partial = serde_json::from_str::<CacheMissCounts>(r#"{"unstated":2}"#);
        assert!(partial.is_ok(), "{partial:?}");
        let partial = partial.unwrap();
        assert_eq!(partial.unstated, 2);
        assert_eq!(partial.stated_zero, 0);
        assert_eq!(partial.cause_not_determined, 0);
        assert_eq!(partial.stated_zero_uncached, 0);
        assert_eq!(partial.cause_not_determined_uncached, 0);
        assert_eq!(partial.misses(), 0);
        assert_eq!(partial.uncached_tokens(), 0);
    }

    /// A gateway can state the largest prompt. Adding that miss twice must stay at the largest
    /// number. A wrap would report a small uncached total for the largest prompts.
    #[test]
    fn uncached_counts_stay_at_the_largest_number_when_added_twice() {
        let usage = counted_usage(u64::MAX, 0, true);
        let mut counts = CacheMissCounts::default();
        counts.record(&usage);
        counts.record(&usage);
        assert_eq!(counts.stated_zero, 2);
        assert_eq!(counts.stated_zero_uncached, u64::MAX);
        assert_eq!(counts.uncached_tokens(), u64::MAX);
    }

    /// A gateway states both cache figures and may state the largest number. Both figures
    /// saturate when summed, whether `Cached` or the `Usage` that carries it is added. The prompt
    /// and completion counts of `Usage` saturate too, and the tests below reach them.
    #[test]
    fn cache_figures_stated_at_the_largest_number_saturate_when_summed() {
        let raw = r#"{"model":"m","usage":{"prompt_tokens":10,"completion_tokens":1,
            "prompt_tokens_details":{"cached_tokens":18446744073709551615,
            "cache_write_tokens":18446744073709551615}},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let stated: ChatResponse = serde_json::from_str(raw).expect("a reply");
        let largest = Cached {
            written_1h_tokens: 0,
            read_tokens: u64::MAX,
            written_tokens: u64::MAX,
            stated: true,
        };
        assert_eq!(stated.usage().cached, largest);

        let mut cached = stated.usage().cached;
        cached.add(Cached {
            written_1h_tokens: 0,
            read_tokens: 1,
            written_tokens: 1,
            stated: true,
        });
        assert_eq!(cached, largest);

        let mut usage = stated.usage();
        usage.add(stated.usage());
        assert_eq!(usage.cached, largest);
        assert_eq!(usage.prompt_tokens, 20);
    }

    /// The one-hour share is summed over a turn and a session with the other figures, and a sum can
    /// never put more of the write in the one-hour lifetime than the write holds.
    #[test]
    fn the_one_hour_share_is_summed_and_stays_within_the_write() {
        let mut total = Cached {
            read_tokens: 0,
            written_tokens: 300,
            written_1h_tokens: 200,
            stated: true,
        };
        total.add(Cached {
            read_tokens: 0,
            written_tokens: 50,
            written_1h_tokens: 30,
            stated: true,
        });
        assert_eq!(total.written_tokens, 350);
        assert_eq!(total.written_1h_tokens, 230);

        let mut saturated = Cached {
            written_tokens: u64::MAX,
            written_1h_tokens: u64::MAX,
            ..Cached::default()
        };
        saturated.add(Cached {
            written_tokens: 1,
            written_1h_tokens: 1,
            ..Cached::default()
        });
        assert_eq!(saturated.written_tokens, u64::MAX);
        assert_eq!(saturated.written_1h_tokens, u64::MAX);
    }

    /// A record keeps a one-hour share only where there is one, so a record of a service that splits
    /// nothing reads as it did before the field and one that does keeps what it was told.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_zero_one_hour_share_is_left_out_of_a_record_and_a_stated_one_is_kept() {
        let plain = serde_json::to_value(Cached {
            read_tokens: 5,
            written_tokens: 7,
            ..Cached::default()
        })
        .expect("serialises");
        assert!(plain.get("written_1h_tokens").is_none(), "{plain}");
        let split = serde_json::to_value(Cached {
            written_tokens: 7,
            written_1h_tokens: 4,
            ..Cached::default()
        })
        .expect("serialises");
        assert_eq!(split["written_1h_tokens"], 4);
        let old: Cached = serde_json::from_str(r#"{"read_tokens":5,"written_tokens":7}"#)
            .expect("a record from before the field");
        assert_eq!(old.written_1h_tokens, 0);
    }

    /// A gateway states the prompt count and may state the largest number. Summing it with
    /// another request's count stops at that number, so the debug build does not panic and the
    /// release build does not hold a wrapped figure.
    #[test]
    fn prompt_counts_stated_at_the_largest_number_saturate_when_summed() {
        let largest = Usage {
            prompt_tokens: u64::MAX,
            ..Usage::default()
        };
        let one = Usage {
            prompt_tokens: 1,
            ..Usage::default()
        };
        let mut sum = largest;
        sum.add(one);
        assert_eq!(sum.prompt_tokens, u64::MAX);
        assert_eq!(sum.completion_tokens, 0);
        assert_eq!(sum.total(), u64::MAX);
    }

    /// The same for the completion count, which a gateway also states.
    #[test]
    fn completion_counts_stated_at_the_largest_number_saturate_when_summed() {
        let largest = Usage {
            completion_tokens: u64::MAX,
            ..Usage::default()
        };
        let one = Usage {
            completion_tokens: 1,
            ..Usage::default()
        };
        let mut sum = largest;
        sum.add(one);
        assert_eq!(sum.completion_tokens, u64::MAX);
        assert_eq!(sum.prompt_tokens, 0);
        assert_eq!(sum.total(), u64::MAX);
    }

    /// Both counts at the largest number add to more than a count holds, so the total stops
    /// at the largest number instead of wrapping to a small one.
    #[test]
    fn a_total_of_counts_stated_at_the_largest_number_saturates() {
        let usage = Usage {
            prompt_tokens: u64::MAX,
            completion_tokens: u64::MAX,
            ..Usage::default()
        };
        assert_eq!(usage.total(), u64::MAX);
    }

    /// A server may state the field and put `null` in it, at either level. Reading the figure is
    /// worth a field and no more than that, so a null has to read as the silence it is rather than
    /// failing the reply it arrived on and with it the turn.
    #[test]
    fn a_null_cache_figure_reads_as_silence_rather_than_failing_the_reply() {
        for usage in [
            r#"{"prompt_tokens":9,"completion_tokens":1,"prompt_tokens_details":null}"#,
            r#"{"prompt_tokens":9,"completion_tokens":1,"prompt_tokens_details":{"cached_tokens":null}}"#,
        ] {
            let raw = format!(
                r#"{{"model":"m","usage":{usage},"choices":[{{"message":{{"content":"hi"}}}}]}}"#
            );
            let parsed: ChatResponse =
                serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{usage} was refused: {e}"));
            assert_eq!(parsed.usage().cached, Cached::default());
            // The reply is still read for everything else it stated.
            assert_eq!(parsed.usage().prompt_tokens, 9);
        }
    }

    /// A gateway that states DeepSeek's two top-level counts and none of the standard ones: the hit
    /// is the cached read and the hit plus the miss is the prompt (BACKEND-31).
    #[test]
    fn deepseek_hit_and_miss_counts_are_read_as_the_cache_read_and_the_prompt() {
        let raw = r#"{"model":"m","usage":{"completion_tokens":1,
            "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20},
            "choices":[{"message":{"content":"hi"}}]}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().prompt_tokens, 100);
        assert_eq!(parsed.usage().completion_tokens, 1);
        assert_eq!(
            parsed.usage().cached,
            Cached {
                written_1h_tokens: 0,
                read_tokens: 80,
                written_tokens: 0,
                stated: true
            }
        );
    }

    /// The read is a number the reply stated, and the total is not guessed from it. A miss alone
    /// states no read and no total.
    #[test]
    fn a_hit_alone_gives_the_read_and_no_total_and_a_miss_alone_gives_nothing() {
        // Each case is the counts, then the cache read, whether a figure was stated and the prompt.
        for (counts, read, stated, prompt) in [
            (r#""prompt_cache_hit_tokens":80"#, 80, true, 0),
            (r#""prompt_cache_hit_tokens":0"#, 0, true, 0),
            (r#""prompt_cache_miss_tokens":20"#, 0, false, 0),
            (
                r#""prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":20"#,
                0,
                true,
                20,
            ),
        ] {
            let raw = format!(r#"{{"model":"m","usage":{{"completion_tokens":1,{counts}}}}}"#);
            let parsed: ChatResponse = serde_json::from_str(&raw).unwrap();
            let usage = parsed.usage();
            assert_eq!(usage.cached.read_tokens, read, "{counts}");
            assert_eq!(usage.cached.stated, stated, "{counts}");
            assert_eq!(usage.prompt_tokens, prompt, "{counts}");
        }
    }

    /// A standard field that is present decides, whatever it holds: an explicit zero, a `null`, a
    /// details object written as `null`, a prompt total of zero, and a total that disagrees with
    /// the sum of the two counts.
    #[test]
    fn a_standard_field_that_is_present_is_never_replaced_by_deepseeks() {
        for (usage, read, stated, prompt) in [
            (
                r#"{"prompt_tokens":100,"prompt_tokens_details":{"cached_tokens":0},
                "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}"#,
                0,
                true,
                100,
            ),
            (
                r#"{"prompt_tokens":100,"prompt_tokens_details":{"cached_tokens":null},
                "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}"#,
                0,
                false,
                100,
            ),
            (
                r#"{"prompt_tokens":100,"prompt_tokens_details":null,
                "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}"#,
                0,
                false,
                100,
            ),
            (
                r#"{"prompt_tokens":100,"prompt_tokens_details":{"cached_tokens":5},
                "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}"#,
                5,
                true,
                100,
            ),
            (
                r#"{"prompt_tokens":0,"prompt_cache_hit_tokens":80,
                "prompt_cache_miss_tokens":20}"#,
                80,
                true,
                0,
            ),
            (
                r#"{"prompt_tokens":7,"prompt_cache_hit_tokens":80,
                "prompt_cache_miss_tokens":20}"#,
                80,
                true,
                7,
            ),
        ] {
            let raw = format!(r#"{{"model":"m","usage":{usage}}}"#);
            let parsed: ChatResponse = serde_json::from_str(&raw).unwrap();
            assert_eq!(parsed.usage().cached.read_tokens, read, "{usage}");
            assert_eq!(parsed.usage().cached.stated, stated, "{usage}");
            assert_eq!(parsed.usage().prompt_tokens, prompt, "{usage}");
        }
    }

    /// A details object with no `cached_tokens` states no standard read, so the hit is read, and the
    /// write beside it is kept.
    #[test]
    fn a_details_object_without_a_read_leaves_the_hit_to_be_read() {
        for details in [r#"{}"#, r#"{"cache_write_tokens":3,"audio_tokens":0}"#] {
            let raw = format!(
                r#"{{"model":"m","usage":{{"prompt_tokens_details":{details},
                "prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}}}}"#
            );
            let parsed: ChatResponse = serde_json::from_str(&raw).unwrap();
            let cached = parsed.usage().cached;
            assert_eq!(cached.read_tokens, 80, "{details}");
            assert!(cached.stated, "{details}");
            assert_eq!(parsed.usage().prompt_tokens, 100, "{details}");
        }
    }

    /// A count that is text, negative, fractional, `null` or past `u64` is unavailable and costs
    /// that figure only. It never replaces a standard value, and an unavailable hit or miss leaves
    /// the total unavailable. Two valid counts that overflow when added leave the total at zero and
    /// the hit still read.
    #[test]
    fn a_deepseek_count_that_is_not_an_unsigned_integer_costs_the_figure_and_not_the_reply() {
        for bad in [
            "null",
            r#""80""#,
            "-80",
            "80.5",
            "80.0",
            "8e1",
            "true",
            "[80]",
            "18446744073709551616",
        ] {
            let raw = format!(
                r#"{{"model":"m","usage":{{"completion_tokens":1,
                "prompt_cache_hit_tokens":{bad},"prompt_cache_miss_tokens":20}}}}"#
            );
            let parsed: ChatResponse = serde_json::from_str(&raw)
                .map_err(|e| format!("{bad} was refused: {e}"))
                .unwrap();
            assert_eq!(parsed.usage().cached, Cached::default(), "{bad}");
            assert_eq!(parsed.usage().prompt_tokens, 0, "{bad}");
            assert_eq!(parsed.usage().completion_tokens, 1, "{bad}");

            let raw = format!(
                r#"{{"model":"m","usage":{{"prompt_tokens_details":{{"cached_tokens":null}},
                "prompt_cache_hit_tokens":{bad}}}}}"#
            );
            let parsed: ChatResponse = serde_json::from_str(&raw)
                .map_err(|e| format!("{bad} was refused: {e}"))
                .unwrap();
            assert_eq!(parsed.usage().cached, Cached::default(), "{bad}");
        }

        let raw = r#"{"model":"m","usage":{"prompt_cache_hit_tokens":80,
            "prompt_cache_miss_tokens":"20"}}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().cached.read_tokens, 80);
        assert_eq!(parsed.usage().prompt_tokens, 0);

        let raw = r#"{"model":"m","usage":{"prompt_cache_hit_tokens":18446744073709551615,
            "prompt_cache_miss_tokens":2}}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().prompt_tokens, 0, "the sum wrapped");
        assert_eq!(parsed.usage().cached.read_tokens, u64::MAX);
    }

    /// What a standard field was refused for stays refused: a `cached_tokens` that is not an
    /// unsigned integer or `null`, and a `null` or non-integer prompt or completion count, fail the
    /// reply as they did before DeepSeek's counts were read, and DeepSeek's counts beside them do
    /// not rescue it.
    #[test]
    fn validation_of_the_standard_fields_is_unchanged() {
        for usage in [
            r#"{"prompt_tokens_details":{"cached_tokens":"80"},"prompt_cache_hit_tokens":80}"#,
            r#"{"prompt_tokens_details":{"cached_tokens":-1},"prompt_cache_hit_tokens":80}"#,
            r#"{"prompt_tokens":null,"prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}"#,
            r#"{"prompt_tokens":"9","prompt_cache_hit_tokens":80,"prompt_cache_miss_tokens":20}"#,
            r#"{"completion_tokens":null,"prompt_cache_hit_tokens":80}"#,
        ] {
            let raw = format!(r#"{{"model":"m","usage":{usage}}}"#);
            assert!(
                serde_json::from_str::<ChatResponse>(&raw).is_err(),
                "{usage} was read"
            );
        }
        // A malformed write still reads as zero and leaves the reply.
        let raw = r#"{"model":"m","usage":{"prompt_tokens":9,
            "prompt_tokens_details":{"cached_tokens":4,"cache_write_tokens":"x"}}}"#;
        let parsed: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.usage().cached.written_tokens, 0);
        assert_eq!(parsed.usage().cached.read_tokens, 4);
    }

    /// Sessions on disk record `content` as a bare string. Reading one back has to keep working,
    /// or parts would have quietly orphaned every conversation anyone had already had.
    #[test]
    fn a_message_recorded_before_parts_existed_still_reads_back() {
        let raw = r#"{"role":"user","content":"make a game"}"#;
        let parsed: Message = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.content, Content::Text("make a game".into()));
    }

    /// And a message of words still goes out as a bare string, so nothing about the request the
    /// server sees changes for the conversations that carry no attachment.
    #[test]
    fn words_are_still_sent_as_a_bare_string() {
        let json = serde_json::to_string(&Message::user("hello")).unwrap();
        assert!(json.contains(r#""content":"hello""#), "{json}");
    }

    #[test]
    fn a_message_with_an_attachment_round_trips() {
        let message = Message::user_parts(vec![
            Part::Text {
                text: "what is this".into(),
            },
            Part::ImageUrl {
                image_url: ImageUrl {
                    url: "data:image/png;base64,AAAA".into(),
                },
            },
        ]);

        let json = serde_json::to_string(&message).unwrap();
        assert!(json.contains(r#""type":"image_url""#), "{json}");

        let back: Message = serde_json::from_str(&json).unwrap();
        assert_eq!(back.content, message.content);
    }

    /// The transcript reads the words out of a message that carries an attachment. A data URI is
    /// not something anyone wants scrolling past.
    #[test]
    fn the_words_of_a_message_leave_out_its_attachments() {
        let message = Message::user_parts(vec![
            Part::Text {
                text: "what is this".into(),
            },
            Part::ImageUrl {
                image_url: ImageUrl {
                    url: "data:image/png;base64,AAAA".into(),
                },
            },
        ]);
        assert_eq!(message.content.text(), "what is this");
    }

    /// `as_text` answers `None` for a message carrying parts rather than an empty string, so a
    /// caller asking whether it starts with a marker cannot get a yes out of a message that has
    /// no text at all.
    #[test]
    fn a_message_carrying_parts_has_no_text_to_match_a_marker_against() {
        let message = Message::user_parts(vec![Part::ImageUrl {
            image_url: ImageUrl {
                url: "data:image/png;base64,AAAA".into(),
            },
        }]);
        assert_eq!(message.content.as_text(), None);
    }

    mod breakpoints {
        use super::*;
        use serde_json::json;

        fn picture() -> Part {
            Part::ImageUrl {
                image_url: ImageUrl {
                    url: "data:image/png;base64,AAAA".into(),
                },
            }
        }

        /// The prefixes the next request will send again: the system prompt, which the tool
        /// schemas sit in front of, the conversation up to the last thing the user said, and the
        /// answer the previous turn ended in, which the notes the driver adds in front of the next
        /// thing a person types do not move.
        #[test]
        fn the_system_prompt_and_the_last_thing_the_user_said_are_marked() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("hi"),
                    Message::assistant("hello"),
                    Message::user("make a game"),
                ],
            );

            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];

            assert_eq!(
                messages[0]["content"],
                json!([{"type": "text", "text": "be brief", "cache_control": {"type": "ephemeral"}}])
            );
            assert_eq!(
                messages[3]["content"],
                json!([{"type": "text", "text": "make a game", "cache_control": {"type": "ephemeral"}}])
            );
            // The earlier user turn is the request it always was, down to the bare string, and the
            // answer after it carries the third mark.
            assert_eq!(messages[1]["content"], json!("hi"));
            assert_eq!(
                messages[2]["content"],
                json!([{"type": "text", "text": "hello", "cache_control": {"type": "ephemeral"}}])
            );
        }

        /// A request that gives its conversation up once it answers has no next request to read the
        /// conversation's prefix back, and a cache write is charged above the tokens it covers. The
        /// prompt is the other prefix: the same bytes every time such a request is made, so it is
        /// marked as any other request's is.
        #[test]
        fn a_request_giving_up_its_conversation_marks_the_prompt_alone() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("summarise what you are shown"),
                    Message::user("hi"),
                    Message::assistant("hello"),
                    Message::user("summarise everything above"),
                ],
            )
            .giving_up_its_conversation();

            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];

            assert_eq!(
                messages[0]["content"][0]["cache_control"],
                json!({"type": "ephemeral"})
            );
            assert_eq!(messages[3]["content"], json!("summarise everything above"));
        }

        /// A round in the middle of a turn ends in a result rather than in what the person said.
        /// Marking one would mean sending a `tool` message as a list of blocks, which not every
        /// service reading this wire format accepts, and a service that rejects the shape costs
        /// the system prompt's breakpoint too. The last user turn keeps its mark on those rounds,
        /// which is the part worth having.
        #[test]
        fn a_result_the_assistant_asked_for_is_not_marked() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("read it"),
                    Message::assistant_calling("", vec![]),
                    Message::tool_result("call-1", "the file"),
                ],
            );

            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];

            assert_eq!(
                messages[0]["content"][0]["cache_control"],
                json!({"type": "ephemeral"})
            );
            assert_eq!(messages[2]["content"], json!(""));
            assert_eq!(messages[3]["content"], json!("the file"));
            // The prefix through the last user turn is what the rounds after the first read back,
            // so it carries the mark although the request ends in a result.
            assert_eq!(
                messages[1]["content"],
                json!([{"type": "text", "text": "read it", "cache_control": {"type": "ephemeral"}}])
            );
        }

        /// The answer the previous turn ended in is marked, though the user has spoken since: the
        /// driver puts notes of its own in front of what the person typed (a resume note, the
        /// session's directory), so the bytes in front of the newest user turn are not the bytes the
        /// next request starts with, and the mark on the user turn is not read back past them.
        /// A mark on the answer sits in front of those notes, so the next turn reads the previous
        /// turn's call, result and answer from the cache as the native wire reads its last block.
        /// The result is a `tool` message and stays a bare string, as do the notes and the user
        /// turns that are not the last.
        ///
        /// Rejects a request that marks no earlier assistant message (the cost of #4524: the call,
        /// the result and the answer of the previous turn are written again by every turn), one that
        /// marks the `tool` message by sending its content as blocks, and one that marks the notes.
        #[test]
        fn the_answer_the_previous_turn_ended_in_is_marked_in_front_of_the_notes_after_it() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("read it"),
                    Message::assistant_calling("", vec![]),
                    Message::tool_result("call-1", "the file"),
                    Message::assistant("it holds words"),
                    Message::user("this session was resumed"),
                    Message::user("scratch is here"),
                    Message::user("what is on line 3"),
                ],
            );

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            let messages = &body["messages"];

            let mark = json!({"type": "ephemeral"});
            assert_eq!(messages[0]["content"][0]["cache_control"], mark);
            assert_eq!(
                messages[4]["content"],
                json!([{"type": "text", "text": "it holds words", "cache_control": {"type": "ephemeral"}}]),
                "{body}"
            );
            assert_eq!(
                messages[7]["content"],
                json!([{"type": "text", "text": "what is on line 3", "cache_control": {"type": "ephemeral"}}])
            );
            assert_eq!(messages[1]["content"], json!("read it"));
            assert_eq!(messages[2]["content"], json!(""));
            assert_eq!(messages[3]["content"], json!("the file"));
            assert_eq!(messages[5]["content"], json!("this session was resumed"));
            assert_eq!(messages[6]["content"], json!("scratch is here"));
            assert_eq!(
                body.to_string().matches("cache_control").count(),
                3,
                "{body}"
            );
        }

        /// Of several earlier answers the newest carries the mark, which is what rolls it forward
        /// from one turn to the next, and the older ones are sent as they were. Four marks in all
        /// with a tool list: the last tool, the prompt, that answer and the user turn, which is the
        /// most a service allows. A call with words after the user turn takes no mark of its own,
        /// since that would be a fifth.
        ///
        /// Rejects a request that marks every assistant message (past the four a service allows),
        /// one that leaves the mark on an older answer, and one that also marks a call of the
        /// turn in progress.
        #[test]
        fn the_mark_rolls_to_the_newest_answer_and_the_request_never_passes_four() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("first question"),
                    Message::assistant("first answer"),
                    Message::user("second question"),
                    Message::assistant("second answer"),
                    Message::user("read it"),
                    Message::assistant_calling("reading it", vec![]),
                    Message::tool_result("call-1", "the file"),
                ],
            )
            .with_tools(vec![Tool::function("read", "reads", json!({}))]);

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            let messages = &body["messages"];

            assert_eq!(messages[2]["content"], json!("first answer"));
            assert_eq!(
                messages[4]["content"],
                json!([{"type": "text", "text": "second answer", "cache_control": {"type": "ephemeral"}}])
            );
            assert_eq!(messages[6]["content"], json!("reading it"), "{body}");
            assert_eq!(messages[7]["content"], json!("the file"));
            assert_eq!(
                body.to_string().matches("cache_control").count(),
                4,
                "{body}"
            );
        }

        /// A turn's round that ends in a call and its result marks the prompt and the user turn
        /// and nothing between, when no earlier answer exists to carry a mark: the call is not
        /// marked, and the result is a `tool` message that is never sent as blocks.
        ///
        /// Rejects a request that marks the turn's own call or its result.
        #[test]
        fn a_round_in_the_first_turn_marks_the_prompt_and_the_user_turn_alone() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("read it"),
                    Message::assistant_calling("reading it", vec![]),
                    Message::tool_result("call-1", "the file"),
                ],
            );

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            let messages = &body["messages"];

            assert_eq!(messages[2]["content"], json!("reading it"), "{body}");
            assert_eq!(messages[3]["content"], json!("the file"));
            assert_eq!(
                body.to_string().matches("cache_control").count(),
                2,
                "{body}"
            );
        }

        /// An answer with no words has no block to carry a mark, and an empty block is one a service
        /// is entitled to reject. The mark goes on the newest earlier assistant message that has
        /// words instead, and none is placed where no earlier message has any.
        ///
        /// Rejects a request that sends an empty block to carry the mark, and one that marks nothing
        /// once the newest earlier assistant message is empty.
        #[test]
        fn an_earlier_assistant_message_with_no_words_is_passed_over_for_one_that_has_some() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("first question"),
                    Message::assistant("first answer"),
                    Message::user("second question"),
                    Message::assistant(""),
                    Message::user("third question"),
                ],
            );

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            let messages = &body["messages"];

            assert_eq!(messages[4]["content"], json!(""));
            assert_eq!(
                messages[2]["content"][0]["cache_control"],
                json!({"type": "ephemeral"}),
                "{body}"
            );
            assert_eq!(
                body.to_string().matches("cache_control").count(),
                3,
                "{body}"
            );

            let silent = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("first question"),
                    Message::assistant(""),
                    Message::user("second question"),
                ],
            );
            assert_eq!(
                silent
                    .marked_body(CacheLifetimes::NONE)
                    .unwrap()
                    .to_string()
                    .matches("cache_control")
                    .count(),
                2
            );
        }

        /// A request that gives its conversation up marks the prompt alone, though an earlier answer
        /// exists: the write on that message would be charged for a prefix no later request sends.
        #[test]
        fn a_request_giving_up_its_conversation_marks_no_assistant_message() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("summarise what you are shown"),
                    Message::user("hi"),
                    Message::assistant("hello"),
                    Message::user("summarise everything above"),
                ],
            )
            .giving_up_its_conversation();

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();

            assert_eq!(
                body.to_string().matches("cache_control").count(),
                1,
                "{body}"
            );
            assert_eq!(
                body["messages"][0]["content"][0]["cache_control"],
                json!({"type": "ephemeral"})
            );
            assert_eq!(body["messages"][2]["content"], json!("hello"));
        }

        /// The answer's mark is the conversation's, so it asks for the conversation's lifetime and
        /// not the prompt's: nothing by default, and the person's choice where one was made.
        /// `states_a_lifetime` reads the same placement, so a refusal of a lifetime is retried for
        /// a body whose only lifetime is on that message.
        ///
        /// Rejects a mark on the answer that carries the prompt's hour by default.
        #[test]
        fn the_answers_mark_asks_for_the_conversations_lifetime() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("hi"),
                    Message::assistant("hello"),
                    Message::user("and again"),
                ],
            );

            let defaulted = request
                .marked_body(CacheLifetimes::for_setting(None))
                .unwrap();
            assert_eq!(
                defaulted["messages"][0]["content"][0]["cache_control"],
                json!({"type": "ephemeral", "ttl": "1h"})
            );
            assert_eq!(
                defaulted["messages"][2]["content"][0]["cache_control"],
                json!({"type": "ephemeral"}),
                "{defaulted}"
            );

            let chosen = CacheLifetimes::for_setting(Some(CacheTtl::FiveMinutes));
            let body = request.marked_body(chosen).unwrap();
            assert_eq!(
                body["messages"][2]["content"][0]["cache_control"],
                json!({"type": "ephemeral", "ttl": "5m"}),
                "{body}"
            );
            assert!(request.states_a_lifetime(chosen));
        }

        /// A turn that ended on a result with no answer after it, because it was cut short, leaves a
        /// `tool` message in front of the next thing the user said. That message is never the one
        /// marked, and is never sent as blocks: the mark goes on the assistant message with words
        /// in front of it.
        ///
        /// Rejects a request that marks the `tool` message nearest the user turn.
        #[test]
        fn a_result_in_front_of_the_user_turn_is_passed_over_for_the_assistant_message_before_it() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("read it"),
                    Message::assistant_calling("reading it", vec![]),
                    Message::tool_result("call-1", "the file"),
                    Message::user("never mind"),
                ],
            );

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            let messages = &body["messages"];

            assert_eq!(messages[3]["content"], json!("the file"), "{body}");
            assert_eq!(
                messages[2]["content"][0]["cache_control"],
                json!({"type": "ephemeral"}),
                "{body}"
            );
        }

        /// A lifetime asked of the conversation alone is a lifetime stated, and a refusal of it is
        /// retried: the prompt and the tools state none here, so only the marks on the conversation
        /// can make the request state one. A request that gives its conversation up states none.
        ///
        /// Rejects `states_a_lifetime` reading only the prompt's and the tools' marks.
        #[test]
        fn a_lifetime_asked_of_the_conversation_alone_is_a_lifetime_stated() {
            let lifetimes = CacheLifetimes {
                prefix: None,
                conversation: Some(CacheTtl::FiveMinutes),
            };
            let messages = vec![
                Message::user("hi"),
                Message::assistant("hello"),
                Message::user("and again"),
            ];

            let request = ChatRequest::new(DEFAULT_MODEL, messages.clone());
            assert!(request.states_a_lifetime(lifetimes));
            assert!(!request.states_a_lifetime(CacheLifetimes::NONE));

            let given_up = ChatRequest::new(DEFAULT_MODEL, messages).giving_up_its_conversation();
            assert!(!given_up.states_a_lifetime(lifetimes));
        }

        /// A lifetime asked of the conversation is a lifetime stated when the answer's mark is the
        /// only one on the conversation. The last user turn ends in a picture and is left
        /// unmarked, and the prompt and the tools carry no lifetime, so the request states one
        /// only through the mark on the assistant message.
        ///
        /// Rejects `states_a_lifetime` counting the marks on user messages alone.
        #[test]
        fn a_lifetime_asked_of_the_answers_mark_alone_is_a_lifetime_stated() {
            let lifetimes = CacheLifetimes {
                prefix: None,
                conversation: Some(CacheTtl::FiveMinutes),
            };
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::user("hi"),
                    Message::assistant("hello"),
                    Message::user_parts(vec![
                        Part::Text {
                            text: "what is this".into(),
                        },
                        picture(),
                    ]),
                ],
            );

            let body = request.marked_body(lifetimes).unwrap();
            assert_eq!(
                body["messages"][1]["content"][0]["cache_control"],
                json!({"type": "ephemeral", "ttl": "5m"}),
                "{body}"
            );
            assert_eq!(body.to_string().matches("cache_control").count(), 1);

            assert!(request.states_a_lifetime(lifetimes));
            assert!(!request.states_a_lifetime(CacheLifetimes::NONE));
        }

        /// A user turn that ends in a picture is left unmarked, and the answer in front of it keeps
        /// its own mark: that one sits on words, and what precedes the picture is the prefix it
        /// covers.
        #[test]
        fn a_picture_in_the_last_user_turn_does_not_stop_the_answer_before_it_being_marked() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("hi"),
                    Message::assistant("hello"),
                    Message::user_parts(vec![
                        Part::Text {
                            text: "what is this".into(),
                        },
                        picture(),
                    ]),
                ],
            );

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            let messages = &body["messages"];

            assert_eq!(
                messages[3]["content"][0].get("cache_control"),
                None,
                "{body}"
            );
            assert_eq!(messages[3]["content"][1]["type"], json!("image_url"));
            assert_eq!(
                messages[2]["content"][0]["cache_control"],
                json!({"type": "ephemeral"}),
                "{body}"
            );
        }

        /// Several results in a row, from a turn that made more than one round of calls, still mark
        /// the one user turn they all follow and nothing after it.
        #[test]
        fn the_last_user_turn_is_marked_through_several_rounds_of_results() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![
                    Message::system("be brief"),
                    Message::user("first question"),
                    Message::assistant("first answer"),
                    Message::user("read it"),
                    Message::assistant_calling("", vec![]),
                    Message::tool_result("call-1", "the file"),
                    Message::assistant_calling("", vec![]),
                    Message::tool_result("call-2", "the other file"),
                ],
            );

            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];

            assert_eq!(messages[1]["content"], json!("first question"));
            assert_eq!(
                messages[3]["content"],
                json!([{"type": "text", "text": "read it", "cache_control": {"type": "ephemeral"}}])
            );
            assert_eq!(messages[5]["content"], json!("the file"));
            assert_eq!(messages[7]["content"], json!("the other file"));
        }

        /// A breakpoint has to sit on a block, and what a service makes of one on a picture is not
        /// a thing to guess at. The words the person typed arrive in front of the attachment, so
        /// the block on the end is the picture.
        #[test]
        fn a_turn_ending_in_a_picture_is_left_unmarked() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![Message::user_parts(vec![
                    Part::Text {
                        text: "what is this".into(),
                    },
                    picture(),
                ])],
            );

            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];

            assert_eq!(
                messages[0]["content"],
                json!([
                    {"type": "text", "text": "what is this"},
                    {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}}
                ])
            );
        }

        /// And where the words are the last block, the mark goes on them and the picture beside
        /// them is sent exactly as it was.
        #[test]
        fn the_words_after_a_picture_carry_the_mark() {
            let request = ChatRequest::new(
                DEFAULT_MODEL,
                vec![Message::user_parts(vec![
                    picture(),
                    Part::Text {
                        text: "what is this".into(),
                    },
                ])],
            );

            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];

            assert_eq!(
                messages[0]["content"][1]["cache_control"],
                json!({"type": "ephemeral"})
            );
            assert_eq!(messages[0]["content"][0]["type"], json!("image_url"));
        }

        /// The marked body is this request and not a second one built beside it. A field added to a
        /// request must reach the service whether or not the prefix was marked, and the way that
        /// goes wrong is a parallel wire struct nobody remembered to extend. The tools are the one
        /// other field marking writes to, and only by adding the breakpoint to the last of them.
        #[test]
        fn a_marked_body_changes_nothing_but_the_messages_and_the_last_tools_mark() {
            let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")])
                .with_tools(vec![Tool::function("read", "reads", json!({}))])
                .with_effort(Some(Effort::Xhigh))
                .streamed();

            let plain = serde_json::to_value(&request).unwrap();
            let marked = request.marked_body(CacheLifetimes::NONE).unwrap();

            let plain = plain.as_object().unwrap();
            let marked = marked.as_object().unwrap();
            for (field, value) in plain {
                if field == "messages" {
                    continue;
                }
                if field == "tools" {
                    let mut expected = value.clone();
                    expected[0]["cache_control"] = json!({"type": "ephemeral"});
                    assert_eq!(marked.get(field), Some(&expected), "the tools");
                    continue;
                }
                assert_eq!(marked.get(field), Some(value), "{field} did not survive");
            }
            assert_eq!(
                marked.len(),
                plain.len(),
                "a field appeared or went missing"
            );
        }

        /// The tool schemas are the same bytes in every project, and the system prompt is not: it
        /// names the working directory, the date and the project's rules. With the breakpoint only
        /// on the prompt, a session in another directory misses at the prompt and writes the
        /// schemas again with it. One on the last tool lets that session read the schemas back. It
        /// goes on the last tool only, carries the lifetime asked for, and a request with no tools
        /// gains none.
        ///
        /// Rejects a request that marks no tool, one that marks every tool (each a breakpoint, past
        /// the four a service allows), and one that drops the lifetime from the tool's mark.
        #[test]
        fn the_last_tool_definition_carries_a_breakpoint_with_the_lifetime_asked_for() {
            let request =
                ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")]).with_tools(vec![
                    Tool::function("read", "reads", json!({})),
                    Tool::function("write", "writes", json!({})),
                ]);

            let body = request.marked_body(CacheLifetimes::NONE).unwrap();
            assert_eq!(body["tools"][0].get("cache_control"), None, "{body}");
            assert_eq!(
                body["tools"][1]["cache_control"],
                json!({"type": "ephemeral"}),
                "{body}"
            );

            let hour = request
                .marked_body(CacheLifetimes::for_setting(Some(CacheTtl::OneHour)))
                .unwrap();
            assert_eq!(
                hour["tools"][1]["cache_control"],
                json!({"type": "ephemeral", "ttl": "1h"})
            );

            // With no lifetime chosen the schemas ask for an hour, as the system prompt does,
            // and the last thing the user said asks for nothing.
            let defaulted = ChatRequest::new(
                DEFAULT_MODEL,
                vec![Message::system("be brief"), Message::user("hi")],
            )
            .with_tools(vec![
                Tool::function("read", "reads", json!({})),
                Tool::function("write", "writes", json!({})),
            ])
            .marked_body(CacheLifetimes::for_setting(None))
            .unwrap();
            assert_eq!(
                defaulted["tools"][1]["cache_control"],
                json!({"type": "ephemeral", "ttl": "1h"}),
                "{defaulted}"
            );
            assert_eq!(
                defaulted["messages"][0]["content"][0]["cache_control"],
                json!({"type": "ephemeral", "ttl": "1h"}),
                "{defaulted}"
            );
            assert_eq!(
                defaulted["messages"][1]["content"][0]["cache_control"],
                json!({"type": "ephemeral"}),
                "{defaulted}"
            );

            let toolless = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("hi")]);
            let body = toolless.marked_body(CacheLifetimes::NONE).unwrap();
            assert_eq!(body.get("tools"), None, "{body}");
        }

        /// A marked message's blocks are the only thing built a second time, so they are where
        /// something can go missing: a block carries what the part it came from carried, and the
        /// mark is all that is new. Asserted against the serialization of the same content rather
        /// than against a literal, so a field a part gains and a marked block does not fails here
        /// instead of quietly stopping arriving.
        #[test]
        fn a_marked_block_is_the_block_it_came_from_and_the_mark() {
            let parts = vec![
                Part::Text {
                    text: "look".into(),
                },
                picture(),
                Part::Text {
                    text: "at this".into(),
                },
            ];
            let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user_parts(parts.clone())]);

            let mut expected = serde_json::to_value(&parts).unwrap();
            expected.as_array_mut().unwrap().last_mut().unwrap()["cache_control"] =
                json!({"type": "ephemeral"});

            assert_eq!(
                request.marked_body(CacheLifetimes::NONE).unwrap()["messages"][0]["content"],
                expected
            );
        }

        /// An empty message carries no words to mark. Marking one would send a block a service is
        /// entitled to reject, in place of the empty string it accepts today.
        #[test]
        fn an_empty_turn_is_left_alone() {
            let request = ChatRequest::new(DEFAULT_MODEL, vec![Message::user("")]);
            let messages = &request.marked_body(CacheLifetimes::NONE).unwrap()["messages"];
            assert_eq!(messages[0]["content"], json!(""));
        }
    }
}
