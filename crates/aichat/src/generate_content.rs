//! Client for Google's native `generateContent` API.
//!
//! The service a `google-vertex` entry naming no project reaches: Vertex AI express mode, which
//! takes an API key and nothing else. It answers the same questions as [`crate::AichatClient`] and
//! returns the same [`Completion`], so a caller chooses between them once and the turn loop is
//! unchanged. What differs is underneath: the `generateContent` protocol rather than chat
//! completions, a key in `x-goog-api-key`, the model named in the path rather than the body, and a
//! tool call that arrives whole with a signature to send back.
//!
//! Every request goes through [`bravebot_net::Egress`], so the policy gate sees this traffic
//! exactly as it sees the other backends'. The reply is labelled untrusted-public and nothing here
//! reads it to decide anything: this module speaks the wire protocol and mints no witness.
//!
//! The retry helpers, the memory of what a model has refused, and the SSE decoder are the aichat
//! client's and are used here. A request refused on its contents is sent again once without the
//! thinking budget, since which models read one is not listed anywhere, and what answered is
//! remembered.

pub mod protocol;

use crate::anthropic::what_was_written;
use crate::call::{CallState, Concession, Driven, Plan, drive};
use crate::protocol::{ChatRequest, SseDecoder, ToolCall, Usage};
use crate::request_rate::RateKey;
use crate::{
    Arrived, BACKOFF, ChatError, Completion, CutOff, Progress, ReplyWithin, addressed, learned_key,
    pause_before_retry, read_in_background, refuses_the_body, reply_bound,
    worth_another_attempt_or_report,
};
use bravebot_config::Secret;
use bravebot_config::provider::Provider;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, Request};
use protocol::{Decoded, FINISH_MAX_TOKENS, Response, WireUsage};
use serde_json::Value;
use std::num::NonZeroU64;
use std::time::Duration;

/// How long a reply is allowed to run where nobody stated a ceiling: what the largest model this
/// API serves writes. It bounds how long a reply is waited for and is never sent.
const ASSUMED_CEILING: u64 = 65_536;

/// One client for one request, to the service a `google-vertex` entry naming no project reaches.
pub struct GenerateContentClient<'a> {
    egress: &'a Egress,
    provider: &'a Provider,
    /// What the service calls the model, which is the name the request's path carries.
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
    /// [`call::drive`](crate::call::drive). Requests carry the thinking budget a turn's level asks
    /// for until the model refuses it, which is the only way to find out that it reads none. The
    /// wait before the first retry is [`BACKOFF`] unless a test shortens it.
    call: CallState,
}

impl Driven for GenerateContentClient<'_> {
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

    /// Only a refusal of the body is answered by giving something up, and only the thinking budget,
    /// and only where the request carried one: a request without a level was not refused for it,
    /// and giving it up there would record a refusal nobody saw.
    fn refused(&self, request: &ChatRequest, concession: Concession, error: &ChatError) -> bool {
        refuses_the_body(error)
            && match concession {
                Concession::Effort => request.effort.is_some(),
                Concession::CacheTtl
                | Concession::Breakpoints
                | Concession::Ceiling
                | Concession::ArgumentsAsWritten
                | Concession::ThinkingShown
                | Concession::ServiceTier => false,
            }
    }

    fn asks_again(&self, attempt: u32, error: &ChatError) -> bool {
        worth_another_attempt_or_report(self.provider.patience, attempt, error)
    }

    fn retry_window(&self) -> Option<Duration> {
        self.provider.patience.retry_window()
    }

    fn of_the_connection(error: &ChatError) -> bool {
        crate::failed_connection(error)
    }

    fn pause(&self, failures: u32, error: &ChatError) -> Duration {
        pause_before_retry(self.call.pace.backoff, failures, error)
    }
}

impl<'a> GenerateContentClient<'a> {
    /// A client for `provider`, asking for `model` by the name that service knows it by, and
    /// carrying `token` as the key where the entry named a place for one to live.
    ///
    /// The token is taken rather than derived, as the aichat client's is: the caller has already
    /// had to find it to know whether the request can be sent at all.
    pub fn new(
        egress: &'a Egress,
        provider: &'a Provider,
        model: impl Into<String>,
        token: Option<Secret>,
    ) -> Self {
        let model = model.into();
        Self {
            call: CallState::new(BACKOFF),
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
        learned_key(&self.provider.completion_url(), &self.model)
    }

    /// The ceiling somebody stated for this model, exported or in its block.
    fn stated_ceiling(&self) -> Option<u64> {
        self.provider.stated_output_limit(&self.key)
    }

    /// The body one request carries, before it is encoded.
    ///
    /// Separate from [`GenerateContentClient::build`] so what a configuration puts in a request can
    /// be read without sending it.
    fn contents_for(&self, request: &ChatRequest) -> protocol::GenerateContentRequest {
        protocol::request_from(&request.messages, request.tools.as_deref())
            .with_ceiling(self.stated_ceiling())
            .with_effort(request.effort.filter(|_| !self.call.refusals.effort))
            .with_schema(
                request
                    .response_format
                    .as_ref()
                    .map(crate::protocol::ResponseFormat::schema),
            )
    }

    /// The request for one attempt, addressed and authenticated.
    ///
    /// The options a model's block carries are merged into the body and never interpreted, one
    /// level down for an object the turn also wrote into. They come from the settings file, which is
    /// the person's own configuration surface, so they are trusted exactly as far as a variable they
    /// exported would be. A key the request already set wins, because a configuration must not
    /// rewrite the conversation a turn built, and the keys in [`protocol::TOOL_KEYS`] are the
    /// request's whether or not the turn set them.
    fn build(&self, request: &ChatRequest, streaming: bool) -> Result<Request, ChatError> {
        // A model whose name could move the request has no URL, and nothing is sent: the key goes
        // only where the entry names.
        let url = self
            .provider
            .generate_content_url(&self.model, streaming)
            .ok_or_else(|| {
                ChatError::Encode(
                    "the model name holds a character that cannot go in a request path".to_string(),
                )
            })?;
        let mut body = serde_json::to_value(self.contents_for(request))
            .map_err(|error| ChatError::Encode(error.to_string()))?;
        if let Some(options) = self
            .provider
            .model(&self.key)
            .and_then(|model| model.request_options(request.variant.as_deref()))
        {
            // The generation settings are one object the turn also writes into, so a setting the
            // options add to it, such as a temperature, joins what the turn set and never
            // replaces it.
            crate::merge_options_one_level_down(&mut body, &options, &protocol::TOOL_KEYS);
        }
        let body =
            serde_json::to_vec(&body).map_err(|error| ChatError::Encode(error.to_string()))?;

        let bound = reply_bound(self.stated_ceiling().unwrap_or(ASSUMED_CEILING));
        Ok(addressed(
            url,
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
            order: &[Concession::Effort],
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
            .decode_transport("generateContent", label)
            .decode(response.body);

        // Decode the bill independently of the assistant's content.
        let envelope: Value =
            serde_json::from_slice(&bytes).map_err(|error| ChatError::Decode {
                detail: format!("{error} (received {} bytes)", bytes.len()),
            })?;
        self.call
            .spent
            .record(reported_usage(&envelope).map(Usage::from));

        let parsed: Response =
            serde_json::from_value(envelope).map_err(|error| ChatError::Decode {
                detail: format!("{error} (received {} bytes)", bytes.len()),
            })?;

        if let Some(failure) = protocol::unfinished(&parsed) {
            return Err(ChatError::Reported { failure });
        }

        let (content, calls, mut thought) = protocol::parts_of(&parsed);
        thought |= parsed.usage_metadata.is_some_and(|usage| usage.reasoned());
        let usage = parsed.usage_metadata.map(Usage::from).unwrap_or_default();

        if protocol::finish_of(&parsed) == Some(FINISH_MAX_TOKENS) {
            let cut_off = self.cut_off(usage, thought);
            return what_was_written(content, label, self.model.clone(), usage, cut_off);
        }
        if content.is_empty() && calls.is_empty() {
            return Err(ChatError::NoContent);
        }

        Ok(Completion {
            content: Labelled::new(content, label),
            model: self.model.clone(),
            calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
            uncacheable: 0,
        })
    }

    /// What a reply the ceiling stopped was doing, from its structure.
    ///
    /// A call arrives whole, so none is ever open. The ceiling is the one somebody stated, and
    /// otherwise what the reply had written when the model stopped, since no figure was sent and
    /// the model's own is not told.
    fn cut_off(&self, usage: Usage, thought: bool) -> CutOff {
        CutOff {
            ceiling: self.stated_ceiling().unwrap_or(usage.completion_tokens),
            call: None,
            thought,
        }
    }

    /// Send a request and read the reply as it arrives.
    ///
    /// Identical to [`GenerateContentClient::complete`] in what it produces and the gates it passes.
    /// `progress` is called as pieces land so a caller can show the reply arriving.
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
            order: &[Concession::Effort],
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
        let decoding = policy.decode_transport("generateContent stream", Label::untrusted_public());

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
                // Keep reading a piece of a known kind that is malformed, so later completion and
                // usage pieces can establish its cost. Anything that is not JSON at all and does not
                // look like it is a keepalive.
                let Ok(value) = serde_json::from_str::<Value>(&payload) else {
                    if payload.trim_start().starts_with(['{', '[']) {
                        reply.unreadable = true;
                    }
                    continue;
                };
                match protocol::chunk(&value) {
                    // Reported rather than read past. A reply the service abandoned ends the same
                    // way a dead connection does, so without this the cause is replaced by "the
                    // reply was cut off" and a request nothing can fix is asked for twice more.
                    Decoded::Failed(failure) => return Err(ChatError::Reported { failure }),
                    Decoded::Chunk(response) => reply.absorb(&response),
                    Decoded::Unreadable => reply.unreadable = true,
                    Decoded::Ignored => {}
                }
                if reply.reported_in_full() {
                    self.call.spent.record(Some(reply.usage()));
                }
            }

            progress(Progress {
                written: Labelled::new(&reply.text[written_before..], label),
                output_tokens: reply.output_so_far(),
                calling: reply
                    .calls
                    .last()
                    .map(|call| Labelled::new(call.function.name.as_str(), label)),
                thinking: Labelled::new("", label),
                counted_by_server: reply.counted,
                prose: Progress::has_prose(&reply.text),
                ..Progress::quiet(attempt)
            });
        }

        // Checked before the reply is taken apart, because the question is about the stream and not
        // about what it carried. A service that hangs up mid-reply leaves the same end of input as
        // one that finished, so without this a cut-off answer is returned as a whole one.
        if !reply.ended {
            return Err(ChatError::Incomplete);
        }

        if reply.unreadable {
            return Err(ChatError::Decode {
                detail: "the reply contained content in a shape this does not read".to_string(),
            });
        }

        if let Some(failure) = reply.failure {
            return Err(ChatError::Reported { failure });
        }

        let usage = reply.usage();

        if reply.finish.as_deref() == Some(FINISH_MAX_TOKENS) {
            let thought = reply.thought || reply.reported.reasoned();
            let cut_off = self.cut_off(usage, thought);
            return what_was_written(reply.text, label, self.model.clone(), usage, cut_off);
        }

        if reply.text.is_empty() && reply.calls.is_empty() {
            return Err(ChatError::NoContent);
        }

        Ok(Completion {
            content: Labelled::new(reply.text, label),
            model: self.model.clone(),
            calls: reply.calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
            uncacheable: 0,
        })
    }
}

/// Validate reported counts independently of assistant content.
fn reported_usage(envelope: &Value) -> Option<WireUsage> {
    let value = envelope.get("usageMetadata")?;
    value.get("promptTokenCount")?.as_u64()?;
    serde_json::from_value(value.clone()).ok()
}

/// A reply being assembled from the pieces of one stream.
#[derive(Debug, Default)]
struct Reply {
    text: String,
    /// Where the words have reached, so that a call or reasoning between two pieces of text puts
    /// them on separate paragraphs even where the stream divides between them.
    placed: crate::reply_text::TextBlocks,
    /// Calls in the order they arrived, each whole.
    calls: Vec<ToolCall>,
    /// What the service has reported so far, each report replacing what it restates.
    reported: WireUsage,
    /// Whether the reply's count is the service's rather than a tally of what arrived.
    counted: bool,
    /// Pieces of text that arrived, tallied for the live figure until the service gives its own.
    tally: u64,
    /// Whether a piece said the reply was over: it gave a finish reason, or refused the prompt.
    ended: bool,
    finish: Option<String>,
    /// Why the service stopped the reply without finishing it, where it did.
    failure: Option<crate::anthropic::protocol::Failure>,
    /// Whether any reasoning arrived.
    thought: bool,
    /// Whether a known piece could not be decoded.
    ///
    /// Kept rather than failed on the spot so the stream is still drained: the reply is refused
    /// once it has ended, in the same place a reply that arrived whole is.
    unreadable: bool,
}

impl Reply {
    /// Whether the reply is over and the service has said what the prompt cost. The service leaves
    /// out a count that is zero, so a reply that wrote nothing states no output figure, and the
    /// figures it did state are the whole of the bill.
    fn reported_in_full(&self) -> bool {
        self.ended && self.reported.prompt_token_count.is_some()
    }

    /// What the reply cost, as the service reported it where it has and as tallied where not.
    fn usage(&self) -> Usage {
        let mut usage = Usage::from(self.reported);
        if !self.counted && !self.reported_in_full() {
            usage.completion_tokens = self.tally;
            // The output is the driver's tally of what arrived, not the service's figure.
            usage.usage_stated = false;
        }
        usage
    }

    /// Output as best it can be known while the reply arrives: the service's figure once it has
    /// given one, and until then the pieces of text and the calls that have arrived.
    fn output_so_far(&self) -> u64 {
        if self.counted {
            Usage::from(self.reported).completion_tokens
        } else {
            self.tally + self.calls.len() as u64
        }
    }

    fn absorb(&mut self, response: &Response) {
        if let Some(usage) = response.usage_metadata {
            self.counted |= usage.counts_the_reply();
            self.reported = self.reported.then(usage);
        }
        let written_before = self.text.len();
        let mut calls = Vec::new();
        let thought = protocol::read_parts(response, &mut self.placed, &mut self.text, &mut calls);
        if self.text.len() > written_before {
            self.tally += 1;
        }
        self.calls.extend(calls);
        self.thought |= thought;
        if let Some(failure) = protocol::unfinished(response) {
            self.failure = Some(failure);
            self.ended = true;
        }
        if let Some(finish) = protocol::finish_of(response) {
            self.finish = Some(finish.to_string());
            self.ended = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ChatRequest, Message};
    use serde_json::Value;

    /// BACKEND-76: a generateContent request names the sent id in the path and takes its options
    /// from the map key.
    ///
    /// Two keys share one sent id and carry different `top_k`. Looking the options up by the sent
    /// id would give both the first entry's value. Leaving the key equal to the sent id would find
    /// no entry, and the body would carry neither.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_generate_content_request_sends_the_sent_id_and_the_keys_options() {
        let egress = Egress::new();
        let provider = aliased(
            r#"{
                "coding-default": {"modelID": "gemini-2.5-flash", "options": {"top_k": 3}},
                "review-default": {"id": "gemini-2.5-flash", "options": {"top_k": 9}}
            }"#,
        );
        let request =
            ChatRequest::new("google-vertex/coding-default", vec![Message::user("hello")]);
        let sent = |key: &str| {
            let http = GenerateContentClient::new(&egress, &provider, "gemini-2.5-flash", None)
                .with_model_key(key)
                .build(&request, false)
                .expect("built");
            assert!(
                http.url.contains("gemini-2.5-flash"),
                "the path did not name the sent id: {}",
                http.url
            );
            serde_json::from_slice::<Value>(http.body.as_ref().expect("a body")).expect("json")
        };
        let coding = sent("coding-default");
        let review = sent("review-default");
        assert_eq!(coding["top_k"], 3);
        assert_eq!(review["top_k"], 9);
    }

    /// A stream states usage where the service gave the output count, or where the reply has ended
    /// and the service gave the prompt count, since it leaves out an output count that is zero. A
    /// reply still arriving that holds a prompt count and no output count is charged the driver's
    /// tally, which is not a figure the service gave.
    ///
    /// Rejects: a tally marked stated because the prompt count was.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_stream_states_usage_only_where_the_service_gave_the_whole_bill() {
        let piece = |text: &str| serde_json::from_str::<Response>(text).expect("a response");
        let mut arriving = Reply::default();
        arriving.absorb(&piece(
            r#"{"candidates": [{"content": {"parts": [{"text": "hi"}]}}],
                "usageMetadata": {"promptTokenCount": 10}}"#,
        ));
        let usage = arriving.usage();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (10, 1));
        assert!(!usage.usage_stated);

        let mut counted = Reply::default();
        counted.absorb(&piece(
            r#"{"candidates": [{"content": {"parts": [{"text": "hi"}]}}],
                "usageMetadata": {"promptTokenCount": 10, "candidatesTokenCount": 4}}"#,
        ));
        let usage = counted.usage();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (10, 4));
        assert!(usage.usage_stated);

        let mut ended = Reply::default();
        ended.absorb(&piece(
            r#"{"candidates": [{"content": {"parts": [{"text": "hi"}]},
                "finishReason": "STOP"}], "usageMetadata": {"promptTokenCount": 10}}"#,
        ));
        assert!(
            ended.usage().usage_stated,
            "an ended reply omits a zero count"
        );
    }

    /// A stream that writes text, makes a call and writes text again is one reply whose two pieces
    /// of text are on separate paragraphs, wherever the service divides the stream, and two pieces
    /// with no call between them are one sentence.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn streamed_text_either_side_of_a_call_is_two_paragraphs() {
        let mut reply = Reply::default();
        for piece in [
            r#"{"candidates": [{"content": {"parts": [{"text": "I will "}]}}]}"#,
            r#"{"candidates": [{"content": {"parts": [{"text": "check the tests."}]}}]}"#,
            r#"{"candidates": [{"content": {"parts": [{"functionCall": {"name": "run"}}]}}]}"#,
            r#"{"candidates": [{"content": {"parts": [{"text": "The fix is signed."}]}}]}"#,
        ] {
            reply.absorb(&serde_json::from_str::<Response>(piece).expect("a response"));
        }
        assert_eq!(reply.text, "I will check the tests.\n\nThe fix is signed.");
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.tally, 3);
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn aliased(models: &str) -> Provider {
        let text = format!(r#"{{"provider": {{"google-vertex": {{"models": {models}}}}}}}"#);
        let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
            panic!("not an object");
        };
        Provider::all(&root).pop().expect("one provider")
    }
}
