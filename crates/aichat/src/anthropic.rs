//! Client for Anthropic's Messages API.
//!
//! The service an `anthropic` provider entry names. It answers the same questions as
//! [`crate::AichatClient`] and returns the same [`Completion`], so a caller chooses between them
//! once and the turn loop is unchanged. What differs is underneath: the Messages protocol rather
//! than chat completions, a key in `x-api-key` beside the version of the API the request is
//! written for, and a reply ceiling every request has to state.
//!
//! Every request goes through [`bravebot_net::Egress`], so the policy gate sees this traffic
//! exactly as it sees the other backends'. The reply is labelled untrusted-public and nothing here
//! reads it to decide anything: this module speaks the wire protocol and mints no witness.
//!
//! The retry helpers, the memory of what a model has refused, and the SSE decoder are the aichat
//! client's and are used here. The two loops that send a request, retry it and give up what a model
//! refuses are written for this protocol, following the aichat and Bedrock clients' in shape.
//!
//! A request refused on its contents is sent again one concession at a time, and the order is how
//! likely this API is to refuse each: the level, which models released before it refuse; the reply
//! ceiling, which models with a lower maximum refuse; the cache lifetime; the breakpoints, which
//! every model reads; and last the ask for arguments as they are written. What answered is
//! remembered, so a field that was never the cause is only recorded where the request that
//! succeeded went without it, and the fields the API is least likely to refuse are the last ones to
//! be blamed.

pub mod protocol;

use crate::call::{CallState, Concession, Driven, Plan, drive};
use crate::protocol::{ChatRequest, SseDecoder, Usage};
use crate::request_rate::RateKey;
use crate::{
    Arrived, BACKOFF, ChatError, Completion, CutOff, OpenCall, Progress, ReplyWithin, addressed,
    attempts_allowed, learned_key, pause_before_retry, read_in_background, refuses_the_body,
    reply_bound, worth_another_attempt,
};
use bravebot_config::provider::{Patience, Provider};
use bravebot_config::{CacheLifetimes, Config, Secret};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, EgressError, Request};
use protocol::{
    BlockStart, Decoded, Delta, Failure, MessageResponse, MessagesRequest,
    STOP_REASON_CONTEXT_FULL, STOP_REASON_MAX_TOKENS, STOP_REASON_REFUSAL, StreamEvent, WireUsage,
};
use serde_json::Value;
use std::num::NonZeroU64;
use std::time::Duration;

/// The status the service answers with when it is overloaded.
///
/// Not among the statuses the egress layer counts as worth asking again, being one only this service
/// uses, and the commonest way it fails: the API documents it as the service being busy for everybody
/// and not as anything wrong with the request.
const OVERLOADED: u16 = 529;

/// Whether a failed attempt should be repeated, when `patience` states how many requests may be sent.
///
/// What the other clients ask, a service that is overloaded besides, and a failure it reports part
/// way through a reply that a second attempt could get past.
fn worth_asking_again(patience: Patience, attempt: u32, error: &ChatError) -> bool {
    worth_another_attempt(patience, attempt, error)
        || (attempt < attempts_allowed(patience, false)
            && match error {
                ChatError::Egress(EgressError::Status { status, .. }) => *status == OVERLOADED,
                ChatError::Reported { failure } => failure.is_transient(),
                _ => false,
            })
}

/// One client for one request, to the service an `anthropic` entry names.
pub struct AnthropicClient<'a> {
    config: &'a Config,
    egress: &'a Egress,
    provider: &'a Provider,
    /// What the service calls the model, which is the name the request carries.
    ///
    /// Resolved by whoever chose the provider, because the name a session holds may be qualified
    /// by the provider's own id to say which service is meant, and that qualified form is one the
    /// service has never heard of.
    model: String,
    /// The key the block lists the model under. The ceiling and the options are read from it.
    key: String,
    token: Option<Secret>,
    /// The headers the block's `options.headers` asked for, resolved by the caller (BACKEND-60).
    headers: Vec<(String, Secret)>,
    /// What this call has spent, how it waits and learns that it should stop, and what this model
    /// has refused so far in the call in progress, loaded and settled by
    /// [`call::drive`](crate::call::drive).
    ///
    /// Nothing is refused until a model says so, which is the only way to find out: nothing in the
    /// listing says which models read a breakpoint, a lifetime on one, or a level. The listing says
    /// which models read a level, and a request is sent without one for a model it says reads none,
    /// so a level is only refused here for a roster that was not asked or is out of date. A model
    /// that refuses the assumed ceiling is sent the fallback. The wait before the first retry is
    /// [`BACKOFF`] unless a test shortens it.
    call: CallState,
}

impl Driven for AnthropicClient<'_> {
    type Error = ChatError;

    fn cancelled() -> ChatError {
        ChatError::Cancelled
    }

    fn state(&self) -> &CallState {
        &self.call
    }

    fn state_mut(&mut self) -> &mut CallState {
        &mut self.call
    }

    /// Only a refusal of the body is answered by giving something up, and only where the request
    /// carried what would be given up: a request without a level was not refused for it, and
    /// giving it up there would record a refusal nobody saw. The ceiling only where it was the
    /// assumed one, a figure somebody stated being their statement about the model and quietly
    /// sending less cutting replies short that they said could run. The lifetime only while
    /// breakpoints are sent and one of them states a lifetime, which with no setting is the hour
    /// on the tools and the system prompt.
    fn refused(&self, request: &ChatRequest, concession: Concession, error: &ChatError) -> bool {
        refuses_the_body(error)
            && match concession {
                Concession::Effort => request.effort.is_some(),
                Concession::Ceiling => self.stated_ceiling().is_none(),
                Concession::CacheTtl => {
                    !self.call.refusals.caching
                        && self.messages_for(request, false).states_a_lifetime()
                }
                Concession::Breakpoints => true,
                Concession::ArgumentsAsWritten => self.streams_arguments(request, true),
                Concession::ThinkingShown | Concession::ServiceTier => false,
            }
    }

    fn asks_again(&self, attempt: u32, error: &ChatError) -> bool {
        worth_asking_again(self.provider.patience, attempt, error)
    }

    fn retry_window(&self) -> Option<Duration> {
        self.provider.patience.retry_window()
    }

    fn of_the_connection(error: &ChatError) -> bool {
        crate::failed_connection(error)
            || matches!(
                error,
                ChatError::Egress(EgressError::Status { status, .. }) if *status == OVERLOADED
            )
    }

    fn pause(&self, failures: u32, error: &ChatError) -> Duration {
        pause_before_retry(self.call.pace.backoff, failures, error)
    }
}

impl<'a> AnthropicClient<'a> {
    /// A client for `provider`, asking for `model` by the name that service knows it by, and
    /// carrying `token` as the key where the entry named a place for one to live.
    ///
    /// The token is taken rather than derived, as the aichat client's is: the caller has already
    /// had to find it to know whether the request can be sent at all, and `None` is it saying the
    /// entry names nowhere for one to live.
    pub fn new(
        config: &'a Config,
        egress: &'a Egress,
        provider: &'a Provider,
        model: impl Into<String>,
        token: Option<Secret>,
    ) -> Self {
        let model = model.into();
        Self {
            call: CallState::new(BACKOFF),
            config,
            egress,
            provider,
            key: model.clone(),
            model,
            token,
            headers: Vec::new(),
        }
    }

    /// Read the ceiling and the options from `key`, the key the block lists the model under.
    pub fn with_model_key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    /// Requests handed to egress in the last call, including capability probes.
    pub fn attempts(&self) -> u32 {
        self.call.attempts()
    }

    /// The request fields the last call left out after the service refused them, in order.
    pub fn conceded(&self) -> crate::call::Conceded {
        self.call.conceded()
    }

    /// Total reported usage of completed attempts in the last call, including retries.
    /// Incomplete attempts add nothing. Returns `None` if no completed usage was reported.
    pub fn completed_usage(&self) -> Option<Usage> {
        self.call.completed_usage()
    }

    /// The cache-miss counts of the attempts that completed in the last call, one request each.
    pub fn completed_cache_misses(&self) -> crate::protocol::CacheMissCounts {
        self.call.completed_cache_misses()
    }

    /// The final attempt's measured prompt size, separate from the cost of earlier attempts.
    pub fn last_request_tokens(&self) -> Option<u64> {
        self.call.last_request_tokens()
    }

    /// Stop reading a streamed reply as soon as this says to.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.call = self.call.with_cancel(cancel);
        self
    }

    /// Set or clear the per-minute request cap for a trusted, resolved route.
    pub fn with_request_rate(mut self, key: RateKey<'_>, limit: Option<NonZeroU64>) -> Self {
        self.call.set_request_rate(key, limit);
        self
    }

    /// Also send the headers the gateway's block asked for, already resolved (BACKEND-60).
    ///
    /// Separate from [`Self::new`] because a value may name a variable and this crate reads none:
    /// the caller that resolved the token resolves these at the same moment, from the same
    /// environment.
    pub fn with_gateway_headers(mut self, headers: Vec<(String, Secret)>) -> Self {
        self.headers = headers;
        self
    }

    /// Wait this long before the first retry instead of the default one-second wait. Later
    /// retries still double it.
    ///
    /// Used by tests, which would otherwise spend real seconds on every retry they exercise.
    pub fn with_backoff(mut self, backoff: Duration) -> Self {
        self.call = self.call.with_backoff(backoff);
        self
    }

    /// What a refusal is remembered against: the service, and the name the model goes out under.
    fn refusal_key(&self) -> String {
        learned_key(&self.provider.messages_url(), &self.model)
    }

    /// The order a refusal of the body is answered in by [`AnthropicClient::complete`]: the level,
    /// which models released before it refuse; the reply ceiling, which models with a lower
    /// maximum refuse; the cache lifetime, ahead of the breakpoints that carry it so that a model
    /// reading a breakpoint and refusing a lifetime keeps its caching at its own default; and the
    /// breakpoints.
    const CONCESSIONS: [Concession; 4] = [
        Concession::Effort,
        Concession::Ceiling,
        Concession::CacheTtl,
        Concession::Breakpoints,
    ];

    /// The same for [`AnthropicClient::complete_streaming`], with the ask for arguments as they
    /// are written last: the thing a refusal is least likely to be about.
    const STREAMING_CONCESSIONS: [Concession; 5] = [
        Concession::Effort,
        Concession::Ceiling,
        Concession::CacheTtl,
        Concession::Breakpoints,
        Concession::ArgumentsAsWritten,
    ];

    /// The cache lifetimes a request asks for: the ones the settings make, an hour on the tools and
    /// the system prompt where they chose none, for a model that has not refused a lifetime.
    fn cache_ttl_asked(&self) -> CacheLifetimes {
        if self.call.refusals.cache_ttl {
            CacheLifetimes::NONE
        } else {
            CacheLifetimes::for_setting(self.config.prompt_cache_ttl)
        }
    }

    /// Whether this request asks for tool arguments as they are written.
    ///
    /// Streamed requests that offer a tool, and only those: a whole reply arrives at once however
    /// its arguments are sent, so there the ask buys nothing and gives up the service's own check
    /// that an argument parses.
    fn streams_arguments(&self, request: &ChatRequest, streaming: bool) -> bool {
        streaming
            && !self.call.refusals.arguments_as_written
            && request
                .tools
                .as_deref()
                .is_some_and(|tools| !tools.is_empty())
    }

    /// The ceiling somebody stated for this model, exported or in its block.
    fn stated_ceiling(&self) -> Option<u64> {
        self.provider.stated_output_limit(&self.key)
    }

    /// The ceiling a request to this model carries.
    fn ceiling_for(&self) -> u64 {
        self.stated_ceiling()
            .unwrap_or(if self.call.refusals.ceiling {
                bravebot_config::bedrock::OUTPUT_LIMIT_FALLBACK
            } else {
                bravebot_config::bedrock::OUTPUT_LIMIT
            })
    }

    /// The body one request carries, before it is encoded.
    ///
    /// Separate from [`AnthropicClient::build`] so what a configuration puts in a request can be
    /// read without sending it: the ceiling, the level and the breakpoints are decided here.
    fn messages_for(&self, request: &ChatRequest, streaming: bool) -> MessagesRequest {
        let messages =
            protocol::request_from(&self.model, &request.messages, request.tools.as_deref())
                .with_ceiling(self.ceiling_for())
                .with_effort(request.effort.filter(|_| !self.call.refusals.effort))
                .with_cache_ttl(self.cache_ttl_asked());
        let messages = if self.streams_arguments(request, streaming) {
            messages.with_arguments_as_written()
        } else {
            messages
        };
        let messages = if streaming {
            messages.streamed()
        } else {
            messages
        };
        let messages = if request.conversation_is_sent_again {
            messages
        } else {
            messages.without_the_conversation_breakpoint()
        };
        if self.call.refusals.caching {
            messages.without_breakpoints()
        } else {
            messages
        }
    }

    /// The request for one attempt, addressed and authenticated.
    ///
    /// The options a model's block carries are merged at the top level of the body and never
    /// interpreted. They come from the settings file, which is the person's own configuration
    /// surface, so they are trusted exactly as far as a variable they exported would be. A key the
    /// request already set wins, because a configuration must not rewrite the model or the messages
    /// a turn built, and the keys in [`protocol::TOOL_KEYS`] are the request's whether or not the
    /// turn set them.
    fn build(&self, request: &ChatRequest, streaming: bool) -> Result<Request, ChatError> {
        let messages = self.messages_for(request, streaming);
        let bound = reply_bound(messages.max_tokens);
        let mut body = serde_json::to_value(&messages)
            .map_err(|error| ChatError::Encode(error.to_string()))?;
        if let Some(options) = self
            .provider
            .model(&self.key)
            .and_then(|model| model.request_options(request.variant.as_deref()))
        {
            crate::merge_options(&mut body, &options, &protocol::TOOL_KEYS);
        }
        let body =
            serde_json::to_vec(&body).map_err(|error| ChatError::Encode(error.to_string()))?;

        // Fixed to this protocol's own route rather than `self.provider.completion_url()`, which
        // gives the entry's protocol: this client is built only where `self.model`'s own is the
        // Messages one, which a model's `npm` may state though the entry's does not.
        Ok(addressed(
            self.provider.messages_url(),
            body,
            self.provider,
            &self.key,
            self.token.as_ref(),
            &self.headers,
            if streaming {
                ReplyWithin::Streamed(bound)
            } else {
                ReplyWithin::Whole(bound)
            },
        ))
    }

    /// Send a request and wait for the whole reply.
    pub fn complete<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
    ) -> Result<Completion, ChatError> {
        self.call.spent.begin_call();
        let key = self.refusal_key();
        let plan = Plan {
            key: &key,
            order: &Self::CONCESSIONS,
        };
        drive(
            self,
            request,
            plan,
            policy,
            |client, policy, _| client.complete_once(policy, request),
            |_, _| {},
        )
    }

    fn complete_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
    ) -> Result<Completion, ChatError> {
        let http = self.build(request, false)?;
        self.call.spent.sent();
        let response = self.egress.fetch(policy, http, Label::untrusted_public())?;

        // The envelope is protocol, like the JSON envelope in the other backends: the bytes come
        // out to find the reply inside, and the reply is relabelled with exactly the label it
        // arrived under.
        let label = response.body.label();
        let (bytes, label) = policy
            .decode_transport("messages", label)
            .decode(response.body);

        // Decode the bill independently of the assistant's content.
        let envelope: Value =
            serde_json::from_slice(&bytes).map_err(|error| ChatError::Decode {
                detail: format!("{error} (received {} bytes)", bytes.len()),
            })?;
        self.call
            .spent
            .record(reported_usage(&envelope).map(Usage::from));

        let parsed: MessageResponse =
            serde_json::from_value(envelope).map_err(|error| ChatError::Decode {
                detail: format!("{error} (received {} bytes)", bytes.len()),
            })?;

        let stop = parsed.stop_reason.as_deref();
        if let Some(failure) = unfinished(stop) {
            return Err(ChatError::Reported { failure });
        }

        let (content, calls) = protocol::parts_of(&parsed.content);
        let usage = parsed.usage.map(Usage::from).unwrap_or_default();
        let model = parsed.model.unwrap_or_else(|| self.model.clone());

        if stop == Some(STOP_REASON_MAX_TOKENS) {
            // A call is open where the reply's last block is one: whatever came before it, the
            // model was writing that call when it ran out. A whole reply carries its arguments
            // parsed, so they are counted written back out.
            let open = match parsed.content.last() {
                Some(protocol::ReplyBlock::ToolUse { name, input, .. }) => {
                    Some((name.as_str(), input.to_string().len()))
                }
                _ => None,
            };
            let thought = parsed
                .content
                .iter()
                .any(protocol::ReplyBlock::is_reasoning);
            let cut_off = self.cut_off(request, open, thought);
            return what_was_written(content, label, model, usage, cut_off);
        }
        if content.is_empty() && calls.is_empty() {
            return Err(ChatError::NoContent);
        }

        Ok(Completion {
            content: Labelled::new(content, label),
            model,
            calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
            uncacheable: 0,
        })
    }

    /// What a reply the ceiling stopped was doing, from its structure.
    ///
    /// `open` is the name of the call it was writing, where one was open, and how many bytes of
    /// its arguments had arrived. The name is looked up in the request's own list and the
    /// request's copy kept, so what travels on is a name this program offered and never one the
    /// reply spelt.
    fn cut_off(&self, request: &ChatRequest, open: Option<(&str, usize)>, thought: bool) -> CutOff {
        CutOff {
            ceiling: self.ceiling_for(),
            call: open.map(|(name, arguments)| OpenCall {
                tool: request.offered(name),
                arguments,
            }),
            thought,
        }
    }

    /// Send a request and read the reply as it arrives.
    ///
    /// Identical to [`AnthropicClient::complete`] in what it produces and the gates it passes.
    /// `progress` is called as events land so a caller can show the reply arriving.
    pub fn complete_streaming<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        mut progress: impl FnMut(Progress),
    ) -> Result<Completion, ChatError> {
        self.call.spent.begin_call();
        let key = self.refusal_key();
        let plan = Plan {
            key: &key,
            order: &Self::STREAMING_CONCESSIONS,
        };
        drive(
            self,
            request,
            plan,
            &mut progress,
            |client, progress, attempt| client.stream_once(policy, request, attempt, progress),
            |progress, retry| {
                // Announced before the wait rather than after it, so the pause is explained
                // while it is happening. Reply progress resets; completed costs remain charged.
                progress(Progress::announcing(retry));
            },
        )
    }

    fn stream_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        attempt: u32,
        progress: &mut impl FnMut(Progress),
    ) -> Result<Completion, ChatError> {
        let http = self
            .build(request, true)?
            .header("accept", "text/event-stream");
        self.call.spent.sent();
        let stream = self.egress.fetch_streaming(
            policy,
            http,
            Label::untrusted_public(),
            self.call.pace.cancel.as_ref(),
        )?;
        let label = stream.label();

        let mut arriving = read_in_background(stream);

        let mut decoder = SseDecoder::new();
        let mut reply = Reply::default();
        // One envelope, arriving in frames, so it is authorised once rather than once a frame.
        let decoding = policy.decode_transport("messages stream", Label::untrusted_public());

        loop {
            let piece = match arriving.next(&self.call.pace) {
                Arrived::Piece(piece) => piece,
                Arrived::Ended { .. } => break,
                Arrived::StoppedPartWay(cause) => return Err(crate::stopped_part_way(cause)),
                Arrived::Failed(error) => return Err(error.into()),
                Arrived::Cancelled => return Err(ChatError::Cancelled),
            };

            let (bytes, _) = decoding.decode(piece);
            let written_before = reply.text.len();

            for payload in decoder.push(&bytes) {
                // Keep reading a frame of a known kind that is malformed, so later completion and
                // usage frames can establish its cost. Anything that is not JSON at all and does not
                // look like it is a keepalive.
                let Ok(value) = serde_json::from_str::<Value>(&payload) else {
                    if payload.trim_start().starts_with(['{', '[']) {
                        reply.unreadable = true;
                    }
                    continue;
                };
                match protocol::stream_event(&value) {
                    // Reported rather than read past. A reply the service abandoned ends the same
                    // way a dead connection does, so without this the cause is replaced by "the
                    // reply was cut off" and a request nothing can fix is asked for twice more.
                    Decoded::Event(StreamEvent::Failed { failure }) => {
                        return Err(ChatError::Reported { failure });
                    }
                    Decoded::Event(event) => reply.absorb(event),
                    Decoded::Unreadable => reply.unreadable = true,
                    Decoded::Ignored => {}
                }
                if reply.ended && reply.counted {
                    self.call.spent.record(Some(reply.usage()));
                }
            }

            progress(Progress {
                written: Labelled::new(&reply.text[written_before..], label),
                output_tokens: reply.output_so_far(),
                calling: reply.calling().map(|name| Labelled::new(name, label)),
                thinking: Labelled::new("", label),
                counted_by_server: reply.counted,
                prose: Progress::has_prose(&reply.text),
                ..Progress::quiet(attempt)
            });
        }

        // Checked before the reply is taken apart, because the question is about the stream and not
        // about what it carried. A service that hangs up mid-reply leaves the same end of input as
        // one that finished, so without this a cut-off answer is returned as a whole one and the
        // tool call the model was writing simply vanishes.
        if !reply.ended {
            return Err(ChatError::Incomplete);
        }

        if reply.unreadable {
            return Err(ChatError::Decode {
                detail: "the reply contained content in a shape this does not read".to_string(),
            });
        }

        let stop = reply.stop_reason.as_deref();
        if let Some(failure) = unfinished(stop) {
            return Err(ChatError::Reported { failure });
        }

        let usage = reply.usage();
        let model = reply.model.clone().unwrap_or_else(|| self.model.clone());

        if stop == Some(STOP_REASON_MAX_TOKENS) {
            let open = reply
                .open_call()
                .map(|call| (call.name.as_str(), call.arguments.len()));
            let cut_off = self.cut_off(request, open, reply.thought);
            return what_was_written(reply.text, label, model, usage, cut_off);
        }

        let calls = reply.calls();
        if reply.text.is_empty() && calls.is_empty() {
            return Err(ChatError::NoContent);
        }

        Ok(Completion {
            content: Labelled::new(reply.text, label),
            model,
            calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
            uncacheable: 0,
        })
    }
}

/// The failure a reply that stopped without finishing is, where its stop reason says it did.
///
/// A refusal and a conversation that filled the window are replies the service ended on purpose,
/// and sending either again unchanged says the same. What a person can do about each differs, which
/// is why they are two failures.
fn unfinished(stop: Option<&str>) -> Option<Failure> {
    match stop {
        Some(STOP_REASON_REFUSAL) => Some(Failure::Refusal),
        Some(STOP_REASON_CONTEXT_FULL) => Some(Failure::ContextFull),
        _ => None,
    }
}

/// What a reply the ceiling stopped is worth keeping.
///
/// The text, and never the calls. A reply cut off at the ceiling was cut off wherever the model
/// happened to be, so the last thing in it may be half a tool call: an argument stopped mid-string
/// is not an argument, and a call the model had not finished choosing is not one it asked for.
/// What it was doing goes with it, so the turn can tell the planner why its call was not made
/// (TURN-7).
///
/// Nothing written at all is returned as a failure. There is no reply to keep, so what is left is
/// the ceiling that stopped it and what the reply was doing.
pub(crate) fn what_was_written(
    content: String,
    label: Label,
    model: String,
    usage: Usage,
    cut_off: CutOff,
) -> Result<Completion, ChatError> {
    if content.is_empty() {
        return Err(ChatError::TooLong(cut_off));
    }
    Ok(Completion {
        content: Labelled::new(content, label),
        model,
        calls: Vec::new(),
        context_tokens: usage.prompt_tokens,
        usage,
        cut_off: Some(cut_off),
        uncacheable: 0,
    })
}

/// Validate reported counts independently of assistant content.
fn reported_usage(envelope: &Value) -> Option<WireUsage> {
    let value = envelope.get("usage")?;
    value.get("input_tokens")?.as_u64()?;
    value.get("output_tokens")?.as_u64()?;
    serde_json::from_value(value.clone()).ok()
}

/// One tool call a reply has begun writing.
#[derive(Debug)]
struct OpenedCall {
    /// The block index its arguments arrive under.
    index: usize,
    id: String,
    name: String,
    /// The pieces of its arguments, in order, which are not JSON until the last has arrived.
    arguments: String,
}

/// A reply being assembled from the events of one stream.
#[derive(Debug, Default)]
struct Reply {
    model: Option<String>,
    text: String,
    /// Where the words have reached, so that a call or reasoning between two blocks of text puts
    /// them on separate paragraphs.
    placed: crate::reply_text::TextBlocks,
    /// Tool calls by block index, since their arguments arrive in pieces across events.
    calls: Vec<OpenedCall>,
    /// What the service has reported so far, each report replacing what it restates.
    reported: WireUsage,
    /// Whether the reply's count is the service's rather than a tally of what arrived.
    counted: bool,
    /// Pieces of text that arrived, tallied for the live figure until the service gives its own.
    tally: u64,
    /// Pieces of a tool argument, tallied for the live figure and never for what the reply is
    /// charged, which stays the service's figure or a tally of the words.
    argument_pieces: u64,
    ended: bool,
    stop_reason: Option<String>,
    /// The index of the last block anything arrived for, which is the one being written when the
    /// reply stopped.
    last_block: Option<usize>,
    /// Whether any reasoning arrived. Known from the kind of block it arrives in.
    thought: bool,
    /// Whether a known event could not be decoded.
    ///
    /// Kept rather than failed on the spot so the stream is still drained: the reply is refused
    /// once it has ended, in the same place a reply that arrived whole is.
    unreadable: bool,
}

impl Reply {
    /// The name of the last tool call the reply has begun.
    ///
    /// Known from the event that opens the call, which is the first thing a service holding the
    /// argument back sends and the last thing it sends until the argument is whole.
    fn calling(&self) -> Option<&str> {
        self.calls.last().map(|call| call.name.as_str())
    }

    /// The call still being written, which is the one whose block was the last to receive
    /// anything. A call with text after it was finished, and the text was being written instead.
    fn open_call(&self) -> Option<&OpenedCall> {
        let last = self.last_block?;
        self.calls.iter().find(|call| call.index == last)
    }

    /// What the reply cost, as the service reported it where it has and as tallied where not.
    fn usage(&self) -> Usage {
        let mut usage = Usage::from(self.reported);
        if !self.counted {
            usage.completion_tokens = self.tally;
            // The output is the driver's tally of what arrived, not the service's figure.
            usage.usage_stated = false;
        }
        usage
    }

    /// Output as best it can be known while the reply arrives: the service's figure once it has
    /// given one, and until then the pieces of text and of argument that have arrived.
    fn output_so_far(&self) -> u64 {
        if self.counted {
            self.reported.output_tokens.unwrap_or(0)
        } else {
            self.tally + self.argument_pieces
        }
    }

    fn absorb(&mut self, event: StreamEvent) {
        match event {
            StreamEvent::MessageStart { model, usage } => {
                self.model = model.or(self.model.take());
                // The prompt's figures and a stub of the reply's, which the end of the stream
                // replaces: not the service's count of the reply, so not `counted`.
                if let Some(usage) = usage {
                    self.reported = self.reported.then(usage);
                }
            }
            StreamEvent::BlockStart { index, start } => {
                self.last_block = Some(index);
                match start {
                    // The opening event names the call and nothing else; every byte of its
                    // arguments arrives in the deltas that follow.
                    BlockStart::ToolUse { id, name } => {
                        self.placed.other_block();
                        self.calls.push(OpenedCall {
                            index,
                            id,
                            name,
                            arguments: String::new(),
                        });
                    }
                    BlockStart::Reasoning => {
                        self.placed.other_block();
                        self.thought = true;
                    }
                    BlockStart::Other => self.placed.other_block(),
                    BlockStart::Text => {}
                }
            }
            StreamEvent::BlockDelta { index, delta } => {
                self.last_block = Some(index);
                match delta {
                    Delta::Text(text) => {
                        self.placed.push(&mut self.text, &text);
                        self.tally += 1;
                    }
                    Delta::Arguments(fragment) => {
                        if let Some(call) = self.calls.iter_mut().find(|call| call.index == index) {
                            if !fragment.is_empty() {
                                self.argument_pieces += 1;
                            }
                            call.arguments.push_str(&fragment);
                        }
                    }
                    Delta::Reasoning => self.thought = true,
                    Delta::Other => {}
                }
            }
            // The counts here are cumulative, so what a report states replaces the earlier figure.
            StreamEvent::MessageDelta { stop_reason, usage } => {
                if stop_reason.is_some() {
                    self.stop_reason = stop_reason;
                }
                if let Some(usage) = usage {
                    self.counted |= usage.output_tokens.is_some();
                    self.reported = self.reported.then(usage);
                }
            }
            StreamEvent::MessageStop => self.ended = true,
            // Handled where the event is read, which has to return rather than carry on.
            StreamEvent::Failed { .. } => {}
        }
    }

    /// The calls this reply asked for, in the shape the agent expects.
    fn calls(&self) -> Vec<crate::protocol::ToolCall> {
        use crate::protocol::{ToolCall, ToolCallFunction};

        self.calls
            .iter()
            .map(|call| ToolCall {
                id: Some(call.id.clone()),
                function: ToolCallFunction {
                    name: call.name.clone(),
                    // An empty argument stream means a call with no arguments, which is `{}` rather
                    // than nothing: the turn loop parses this, and an empty string is not JSON.
                    arguments: Some(if call.arguments.is_empty() {
                        "{}".to_string()
                    } else {
                        call.arguments.clone()
                    }),
                },
                extra_content: None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Message;
    use bravebot_net::ReplyBound;

    fn config() -> Config {
        Config::from_lookup(|key| {
            match key {
                "SERVICES_KEY_AICHAT" => Some("test-signing-key"),
                "BRAVE_SERVICES_KEY_ID" => Some("test-key-id"),
                "BRAVE_AI_CHAT_ENDPOINT" => Some("https://brave.example.invalid"),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured")
    }

    fn provider(options: &str) -> Provider {
        let text = format!(
            r#"{{"provider": {{"anthropic": {{"env": ["A_VARIABLE"], "options": {options}}}}}}}"#
        );
        let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
            panic!("not an object");
        };
        Provider::all(&root).pop().expect("one provider")
    }

    /// How long a reply is given follows the ceiling its request carries, because the ceiling is the
    /// one figure that says how long the reply can run. A streamed reply is given it from the moment
    /// it begins and a whole one for the wait as well, since the model writes it before any of it is
    /// sent. The gap between two pieces is the egress layer's unless a block states one.
    #[test]
    fn a_reply_is_given_the_time_its_ceiling_takes_to_write() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(r#"{"baseURL": "https://proxy.example.invalid/v1"}"#);
        let client = AnthropicClient::new(&config, &egress, &provider, "claude-test", None);
        let request = ChatRequest::new("anthropic/claude-test", vec![Message::user("hello")]);

        // 32,000 tokens at the slowest rate assumed, after the wait for the prompt to be read.
        let allowed = Duration::from_secs(120 + 32_000 / 25);
        assert!(allowed > bravebot_net::Timeouts::default().reply);
        assert_eq!(
            client.build(&request, true).expect("built").reply,
            Some(ReplyBound::Begun(allowed))
        );
        assert_eq!(
            client.build(&request, false).expect("built").reply,
            Some(ReplyBound::Whole(allowed))
        );
        assert_eq!(client.build(&request, true).expect("built").idle, None);

        // A ceiling somebody stated is the one the time follows, and a short one is never given
        // less than a reply of unstated length is.
        let stated = provider.clone().with_output_budget(Some(1_000));
        let short = AnthropicClient::new(&config, &egress, &stated, "claude-test", None);
        assert_eq!(
            short.build(&request, true).expect("built").reply,
            Some(ReplyBound::Begun(bravebot_net::Timeouts::default().reply))
        );
    }

    /// A gap a block states is the one allowed between two pieces of the reply.
    #[test]
    fn the_gap_a_block_states_is_the_one_allowed_between_pieces_of_a_reply() {
        let config = config();
        let egress = Egress::new();
        let provider =
            provider(r#"{"baseURL": "https://proxy.example.invalid/v1", "idleTimeoutMs": 4000}"#);
        let client = AnthropicClient::new(&config, &egress, &provider, "claude-test", None);
        let request = ChatRequest::new("anthropic/claude-test", vec![Message::user("hello")]);
        assert_eq!(
            client.build(&request, true).expect("built").idle,
            Some(Duration::from_millis(4000))
        );
    }

    /// BACKEND-76: a Messages request names the sent id and takes its options from the map key.
    ///
    /// Two keys share one sent id and carry different `top_k`. Looking the options up by the sent
    /// id would give both the first entry's value. Leaving the key equal to the sent id would find
    /// no entry, and the body would carry neither.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_messages_request_sends_the_sent_id_and_the_keys_options() {
        let config = config();
        let egress = Egress::new();
        let provider = aliased(
            r#"{
                "coding-default": {"modelID": "claude-sonnet", "options": {"top_k": 3}},
                "review-default": {"id": "claude-sonnet", "options": {"top_k": 9}}
            }"#,
        );
        let request = ChatRequest::new("anthropic/coding-default", vec![Message::user("hello")]);
        let sent = |key: &str| {
            let http = AnthropicClient::new(&config, &egress, &provider, "claude-sonnet", None)
                .with_model_key(key)
                .build(&request, false)
                .expect("built");
            serde_json::from_slice::<serde_json::Value>(http.body.as_ref().expect("a body"))
                .expect("json")
        };
        let coding = sent("coding-default");
        let review = sent("review-default");
        assert_eq!(coding["model"], "claude-sonnet");
        assert_eq!(review["model"], "claude-sonnet");
        assert_eq!(coding["top_k"], 3);
        assert_eq!(review["top_k"], 9);
    }

    /// A stream that writes text, makes a call and writes text again is one reply whose two pieces
    /// of text are on separate paragraphs, and two text blocks with no block between them are one
    /// sentence. The call's own block, and a block of reasoning, are what lie between.
    #[test]
    fn streamed_text_either_side_of_a_call_is_two_paragraphs() {
        let mut reply = Reply::default();
        let events = [
            (0, BlockStart::Text, Some("I will ")),
            (0, BlockStart::Text, Some("check the tests.")),
            (
                1,
                BlockStart::ToolUse {
                    id: "toolu_1".into(),
                    name: "run".into(),
                },
                None,
            ),
            (2, BlockStart::Text, Some("The fix is signed.")),
            (3, BlockStart::Reasoning, None),
            (4, BlockStart::Text, Some("Done.")),
        ];
        for (index, start, text) in events {
            reply.absorb(StreamEvent::BlockStart { index, start });
            if let Some(text) = text {
                reply.absorb(StreamEvent::BlockDelta {
                    index,
                    delta: Delta::Text(text.into()),
                });
            }
        }
        assert_eq!(
            reply.text,
            "I will check the tests.\n\nThe fix is signed.\n\nDone."
        );
    }

    /// A stream states usage only where the service gave the output count at the end. The start of
    /// the stream holds a stub output count, so a reply that ends without the service's count is
    /// charged the driver's tally, which is not a figure the service gave.
    ///
    /// Rejects: a tally marked stated because the start event held both counts.
    #[test]
    fn a_stream_states_usage_only_where_the_service_gave_the_output_count() {
        let start = StreamEvent::MessageStart {
            model: None,
            usage: Some(WireUsage {
                input_tokens: Some(25),
                output_tokens: Some(1),
                ..WireUsage::default()
            }),
        };
        let text = |reply: &mut Reply| {
            reply.absorb(StreamEvent::BlockStart {
                index: 0,
                start: BlockStart::Text,
            });
            reply.absorb(StreamEvent::BlockDelta {
                index: 0,
                delta: Delta::Text("hello".into()),
            });
        };

        let mut tallied = Reply::default();
        tallied.absorb(start.clone());
        text(&mut tallied);
        tallied.absorb(StreamEvent::MessageStop);
        let usage = tallied.usage();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (25, 1));
        assert!(!usage.usage_stated);

        let mut counted = Reply::default();
        counted.absorb(start);
        text(&mut counted);
        counted.absorb(StreamEvent::MessageDelta {
            stop_reason: Some("end_turn".to_string()),
            usage: Some(WireUsage {
                output_tokens: Some(15),
                ..WireUsage::default()
            }),
        });
        counted.absorb(StreamEvent::MessageStop);
        let usage = counted.usage();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (25, 15));
        assert!(usage.usage_stated);
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn aliased(models: &str) -> Provider {
        let text = format!(
            r#"{{"provider": {{"anthropic": {{"options": {{"baseURL": "https://proxy.example.invalid/v1"}}, "models": {models}}}}}}}"#
        );
        let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
            panic!("not an object");
        };
        Provider::all(&root).pop().expect("one provider")
    }
}
