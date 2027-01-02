//! Client for OpenAI's Responses API ([BACKEND-61](../../../docs/specs/backends.md#BACKEND-61)).
//!
//! The service an entry naming `@ai-sdk/openai` reaches. It answers the same questions as
//! [`crate::AichatClient`] and returns the same [`Completion`], so a caller chooses between them
//! once and the turn loop is unchanged. What differs is underneath: the Responses protocol rather
//! than chat completions, a request that is always streamed and never asks the service to keep
//! anything, and a reply assembled from the items its stream completes.
//!
//! Every request goes through [`bravebot_net::Egress`], so the policy gate sees this traffic
//! exactly as it sees the other backends'. The reply is labelled untrusted-public and nothing here
//! reads it to decide anything: this module speaks the wire protocol and mints no witness.
//!
//! The retry helpers, the memory of what a model has refused, and the SSE decoder are the aichat
//! client's and are used here. A request refused on its contents is sent again once without the
//! level, since which models read one is not listed anywhere, and what answered is remembered.

pub mod protocol;

use crate::anthropic::protocol::Failure;
use crate::anthropic::what_was_written;
use crate::call::{CallState, Concession, Driven, Plan, drive};
use crate::protocol::{ChatRequest, Effort, SseDecoder, ToolCall, Usage};
use crate::request_rate::RateKey;
use crate::{
    AccountAccess, Arrived, BACKOFF, ChatError, Completion, CutOff, OpenCall, Progress,
    learned_key, pause_before_retry, read_in_background, refuses_the_body, reply_bound,
    worth_another_attempt_or_report,
};
use bravebot_config::Secret;
use bravebot_config::provider::Provider;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, EgressError, Purpose, Request};
use protocol::{Decoded, Ending, Event, WireUsage};
use serde_json::Value;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

/// Writes the end of a request by a failure the service reported and this build cannot name.
///
/// Every field is this program's own: the kind of event that carried it (a closed pair), that the
/// code was not on the list, the time the request took and the requests sent. Nothing the service
/// wrote is in it ([DIAG-7](../../../docs/specs/diagnostic-log.md#DIAG-7)).
fn log_unlisted(carrier: protocol::Carrier, started: Instant, attempts: u32) {
    bravebot_diag::error(
        "aichat.stream_failure",
        &[
            ("event", bravebot_diag::Field::word(carrier.as_str())),
            ("code", bravebot_diag::Field::word("unlisted")),
            (
                "elapsed_ms",
                bravebot_diag::Field::num(started.elapsed().as_millis()),
            ),
            ("attempts", bravebot_diag::Field::num(attempts)),
        ],
    );
}

/// `body` as one zstd frame, the form the account's serving host takes a body in.
///
/// Level `Fastest`, the one level `ruzstd` implements, with the frame's checksum. The frame goes to
/// egress as it is.
fn zstd_frame(body: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(body, ruzstd::encoding::CompressionLevel::Fastest)
}

/// What a request to a ChatGPT account's serving host carries beyond a gateway's, and the token it
/// is sent with.
struct AccountRequests<'a> {
    access: &'a mut dyn AccountAccess,
    /// The identifier of the session, which is the value of each of the three session headers.
    session: String,
    /// The level the session began with, where it is held to it: sent in place of the one a request
    /// asks for, and only to a request that asks for one. `None` leaves each request its own.
    level: Option<Option<Effort>>,
    /// The token the last attempt was sent with, which is what a refusal of it replaces.
    sent: Option<Secret>,
    /// Whether this call has already replaced a token the host refused. A second refusal ends it.
    replaced: bool,
}

/// One client for one request, to a service that takes the Responses protocol.
pub struct ResponsesClient<'a> {
    egress: &'a Egress,
    provider: &'a Provider,
    /// What the service calls the model, which is the name the body carries.
    ///
    /// Resolved by whoever chose the provider, because the name a session holds may be qualified by
    /// the provider's own id to say which service is meant, and that qualified form is one the
    /// service has never heard of.
    model: String,
    /// The key the block lists the model under. The ceiling and the options are read from it.
    key: String,
    token: Option<Secret>,
    /// Set where the service is a ChatGPT account, whose token is asked for before each request.
    account: Option<AccountRequests<'a>>,
    /// The headers the block's `options.headers` asked for, resolved by the caller (BACKEND-60).
    headers: Vec<(String, Secret)>,
    /// What this call has spent, how it waits and learns that it should stop, and what this model
    /// has refused so far in the call in progress, loaded and settled by
    /// [`call::drive`](crate::call::drive). Requests carry the level a turn asks for until the
    /// model refuses it, which is the only way to find out that it reads none. The wait before the
    /// first retry is [`BACKOFF`] unless a test shortens it.
    call: CallState,
}

impl Driven for ResponsesClient<'_> {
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

    /// Only a refusal of the body is answered by giving something up, and only the level, and only
    /// where the request still carries one: a request held to the level its session began with
    /// is given up only if that level is one, and a request without a level was not refused for
    /// it.
    fn refused(&self, request: &ChatRequest, concession: Concession, error: &ChatError) -> bool {
        refuses_the_body(error)
            && match concession {
                Concession::Effort => self.level_for(request).is_some(),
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

    /// A token the host refused is replaced once and the request sent again at once: the token may
    /// have been revoked early or this clock may run behind, and a new one is what the host is
    /// asking for.
    fn mend(&mut self, error: &ChatError) -> Result<bool, ChatError> {
        if !self.refused_the_token(error) {
            return Ok(false);
        }
        self.replace_the_token()?;
        Ok(true)
    }
}

impl<'a> ResponsesClient<'a> {
    /// A client for `provider`, asking for `model` by the name that service knows it by, and
    /// carrying `token` as the key where the entry named a place for one to live.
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
            account: None,
            headers: Vec::new(),
        }
    }

    /// Read the ceiling and the options from `key`, the key the block lists the model under.
    pub fn with_model_key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    /// A client for a ChatGPT account, whose `provider` is the one
    /// [`Provider::chatgpt_account`] builds and whose token `access` hands out one request at a
    /// time ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// Each request carries the token and the three session headers with `session` as the value of
    /// each, sends its body as a zstd frame of whatever size, and refuses a redirect. A token the host
    /// refuses is replaced once and the request sent again.
    pub fn for_account(
        egress: &'a Egress,
        provider: &'a Provider,
        model: impl Into<String>,
        access: &'a mut dyn AccountAccess,
        session: impl Into<String>,
    ) -> Self {
        let mut client = Self::new(egress, provider, model, None);
        client.account = Some(AccountRequests {
            access,
            session: session.into(),
            level: None,
            sent: None,
            replaced: false,
        });
        client
    }

    /// Hold the requests of this account client to the level its session began with, which is
    /// `level` where the session began with one and `None` where it began with none
    /// ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// A request that asks for a level then carries `level` in its place, so a level chosen later in
    /// the session, or asked for by a skill, changes nothing that is sent: the service's prompt cache
    /// was seen to miss once at each change of level inside a session. A request that asks for none,
    /// as a summary does, carries none. Without this call every request carries the level it asks
    /// for. A model that refuses the level is sent none whatever it was held to, as
    /// [BACKEND-22](../../../docs/specs/backends.md#BACKEND-22) has it for any model. Ignored by a
    /// client that is not an account's.
    pub fn holding_the_level(mut self, level: Option<Effort>) -> Self {
        if let Some(account) = self.account.as_mut() {
            account.level = Some(level);
        }
        self
    }

    /// The level `request` is sent with.
    ///
    /// What it asks for, except where an account client is held to the level its session began with
    /// ([`ResponsesClient::holding_the_level`]).
    pub fn level_for(&self, request: &ChatRequest) -> Option<Effort> {
        match self.account.as_ref().and_then(|account| account.level) {
            Some(held) => request.effort.and(held),
            None => request.effort,
        }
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
        learned_key(&self.provider.responses_url(), &self.model)
    }

    /// The ceiling somebody stated for this model, exported or in its block.
    fn stated_ceiling(&self) -> Option<u64> {
        self.provider.stated_output_limit(&self.key)
    }

    /// The body one request carries, before it is encoded.
    ///
    /// Separate from [`ResponsesClient::build`] so what a configuration puts in a request can be
    /// read without sending it.
    fn body_for(&self, request: &ChatRequest) -> protocol::ResponsesRequest {
        let body = protocol::request_from(
            &self.model,
            &request.messages,
            request.tools.as_deref(),
            self.level_for(request)
                .filter(|_| !self.call.refusals.effort),
            self.stated_ceiling(),
        );
        // Chosen from the provider's own configuration, so nothing a reply or a file said reaches
        // the choice (BACKEND-61, LABEL-3).
        if self.provider.developer_instructions_for(&self.key) {
            body.with_leading_developer_message()
        } else {
            body
        }
    }

    /// The tokens of this request's top-level instructions that the service never caches, as an
    /// estimate from their length, and zero unless the configured model is GPT-6.2 or later and the
    /// request has top-level instructions (SESSION-41). A request that carries the prompt as a
    /// developer item has none. Neither the words of the instructions nor anything a reply said
    /// reaches this.
    fn uncacheable_instructions(&self, request: &ChatRequest) -> u64 {
        if !crate::protocol::instructions_uncached_for(&self.model) {
            return 0;
        }
        self.body_for(request)
            .instructions
            .map_or(0, |text| crate::protocol::instruction_estimate(text.len()))
    }

    /// The encoded body of one request.
    ///
    /// The options a model's block carries are merged into the body. The program reads only the
    /// option keys, the `id` of each `plugins` entry and whether the body already holds a key. They
    /// come from the settings file, which is the person's own configuration surface, so they are
    /// trusted exactly as far as a variable they exported would be. A key the request already set
    /// wins, because a configuration must not rewrite the conversation a turn built, and the fields
    /// in [`protocol::OWNED`] are the request's whether or not the turn set them. The keys in
    /// [`crate::protocol::RETRIEVAL_KEYS`] and the web-search entries of `plugins` are not merged
    /// either, since a service that retrieves puts pages into the context that the reply's label
    /// does not account for (`crate::protocol::retrieval_option` decides it,
    /// [LABEL-8](../../../docs/specs/labels.md#LABEL-8)). Every other key reaches the body as
    /// written, `parallel_tool_calls` included, which this protocol takes.
    fn encode(&self, request: &ChatRequest) -> Result<Vec<u8>, ChatError> {
        let mut body = serde_json::to_value(self.body_for(request))
            .map_err(|error| ChatError::Encode(error.to_string()))?;
        if let Some(options) = self
            .provider
            .model(&self.key)
            .and_then(|model| model.request_options(request.variant.as_deref()))
        {
            let merged: serde_json::Map<String, Value> = options
                .iter()
                .filter_map(|(key, value)| {
                    crate::protocol::retrieval_option(key, value).map(|value| (key.clone(), value))
                })
                .collect();
            crate::merge_options(&mut body, &merged, &protocol::OWNED);
        }
        serde_json::to_vec(&body).map_err(|error| ChatError::Encode(error.to_string()))
    }

    /// The body of one request as it is sent: as it was encoded for a gateway, and for the account
    /// as the zstd frame that host decodes ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// Every account body is a frame, whatever its size. This program sets no size above which a
    /// body is not sent: the service decides what it takes and refuses what it does not.
    fn on_the_wire(&self, encoded: Vec<u8>) -> Vec<u8> {
        if self.account.is_none() {
            return encoded;
        }
        zstd_frame(&encoded)
    }

    /// The request for one attempt, addressed and authenticated.
    fn build(&self, body: Vec<u8>, token: Option<&Secret>) -> Request {
        // Fixed to this protocol's own route rather than `self.provider.completion_url()`, which
        // gives the entry's protocol: this client is built only where `self.model`'s own is the
        // Responses one, which a model's `npm` may state though the entry's does not.
        let mut http = Request::post(self.provider.responses_url(), body)
            .for_purpose(Purpose::Reply)
            .with_client_certificate()
            .header("content-type", "application/json")
            .header("accept", "text/event-stream");
        for (name, value) in Provider::fixed_headers_for(self.provider.protocol_for(&self.key)) {
            http = http.header(*name, *value);
        }
        if let Some(token) = token.map(Secret::expose) {
            // Kept on the socket the request was addressed to, so a redirect to another host does
            // not carry the key along, which is the footing a bearer token has everywhere here.
            let (name, value) = self.provider.credential_header_for(&self.key, token);
            http = http.socket_header(name, value);
        }
        if let Some(account) = &self.account {
            // Constants and a value generated here, so none can carry a line break or a length a
            // reply chose. Nothing else is added: a gateway's headers are not carried to the
            // account, and a redirect is a failure whatever host it names.
            for name in ["session-id", "thread-id", "x-client-request-id"] {
                http = http.header(name, account.session.as_str());
            }
            // The body is the frame `on_the_wire` made, and this is the one header that says so.
            http = http.header("content-encoding", "zstd");
            http = http.refusing_redirects().reading_a_refusal();
        } else {
            // After the credential, and never over it: a name this request already set is refused
            // where the block is read.
            for (name, value) in &self.headers {
                http = http.header(name.clone(), value.expose());
            }
            // BACKEND-79: a hop keeps the body and the block's headers.
            if self.provider.at_azure() {
                http = http.refusing_redirects();
            }
        }
        // A stream's headers come at once and the model writes after them. Where nobody stated a
        // ceiling the reply is bounded as a gateway's is, since nothing says how long it may run.
        let mut http = match self.stated_ceiling() {
            Some(ceiling) => http.stream_within(reply_bound(ceiling)),
            None => http,
        };
        if let Some(gap) = self.provider.patience.idle_timeout {
            http = http.idle_within(gap);
        }
        http
    }

    /// Whether `error` is the serving host turning away the token the last attempt was sent with,
    /// where this call has not yet replaced one.
    fn refused_the_token(&self, error: &ChatError) -> bool {
        self.account
            .as_ref()
            .is_some_and(|account| !account.replaced && account.sent.is_some())
            && matches!(
                error,
                ChatError::Egress(EgressError::Status { status: 401, .. })
            )
    }

    /// Ask for a token other than the one the host refused. The next attempt asks for its token
    /// again and is sent the one this made.
    fn replace_the_token(&mut self) -> Result<(), ChatError> {
        let Some(account) = self.account.as_mut() else {
            return Ok(());
        };
        account.replaced = true;
        if let Some(refused) = account.sent.take() {
            account
                .access
                .replace_refused(&refused)
                .map_err(ChatError::Account)?;
        }
        Ok(())
    }

    /// A refusal of the token after it was replaced is the sign-in failing, which the person is
    /// told in the words of the sign-in. Any other failure is reported as it came.
    fn as_the_accounts(&self, error: ChatError) -> ChatError {
        match error {
            ChatError::Egress(EgressError::Status { status: 401, .. })
                if self.account.is_some() =>
            {
                ChatError::Account(crate::AccountFailure::Refused)
            }
            other => other,
        }
    }

    /// Send a request and wait for the reply.
    ///
    /// Read as events like [`ResponsesClient::complete_streaming`], which this is: the service may
    /// refuse a request asked for whole, and a reply read as events is read the same way whoever
    /// asked, so a caller that wants none of the progress gets the same reply.
    pub fn complete<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
    ) -> Result<Completion, ChatError> {
        self.complete_streaming(policy, request, |_| {})
    }

    /// What a reply the service stopped was doing, from its structure.
    ///
    /// The ceiling is the one somebody stated, and otherwise what the reply had written when the
    /// service stopped, since no figure was sent and the model's own is not told. The call is the
    /// one still being written, named from the request's own list so that what travels on is a
    /// name this program offered and never one the reply spelt.
    fn cut_off(
        &self,
        request: &ChatRequest,
        usage: Usage,
        open: Option<(&str, usize)>,
        thought: bool,
    ) -> CutOff {
        CutOff {
            ceiling: self.stated_ceiling().unwrap_or(usage.completion_tokens),
            call: open.map(|(name, arguments)| OpenCall {
                tool: request.offered(name),
                arguments,
            }),
            thought,
        }
    }

    /// Send a request and read the reply as it arrives.
    ///
    /// `progress` is called as pieces land so a caller can show the reply arriving.
    pub fn complete_streaming<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        mut progress: impl FnMut(Progress),
    ) -> Result<Completion, ChatError> {
        self.call.spent.begin_call();
        if let Some(account) = self.account.as_mut() {
            account.sent = None;
            account.replaced = false;
        }
        let key = self.refusal_key();
        let plan = Plan {
            key: &key,
            order: &[Concession::Effort],
        };
        let result = drive(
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
        );
        // No copy of the token outlives the call that was sent with it.
        if let Some(account) = self.account.as_mut() {
            account.sent = None;
        }
        result.map_err(|error| self.as_the_accounts(error))
    }

    fn stream_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        attempt: u32,
        progress: &mut impl FnMut(Progress),
    ) -> Result<Completion, ChatError> {
        // Before a token is asked for, which can mean a renewal: a body that cannot be encoded
        // spends nothing.
        let body = self.on_the_wire(self.encode(request)?);
        self.call
            .spent
            .set_uncacheable(self.uncacheable_instructions(request));
        let token = match self.account.as_mut() {
            Some(account) => {
                let token = account.access.access_token().map_err(ChatError::Account)?;
                account.sent = Some(token.clone());
                Some(token)
            }
            None => self.token.clone(),
        };
        let http = self.build(body, token.as_ref());
        self.call.spent.sent();
        let started = Instant::now();
        let stream = match self.egress.fetch_streaming(
            policy,
            http,
            Label::untrusted_public(),
            self.call.pace.cancel.as_ref(),
        ) {
            Ok(stream) => stream,
            Err(error) => return Err(crate::failure_of_refusal(policy, error)),
        };
        let label = stream.label();

        let mut arriving = read_in_background(stream);

        let mut decoder = SseDecoder::new();
        let mut reply = Reply::default();
        // One envelope, arriving in frames, so it is authorised once rather than once a frame.
        let decoding = policy.decode_transport("responses stream", Label::untrusted_public());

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
            let thought_before = reply.thinking.len();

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
                match protocol::stream_event(&value) {
                    // Reported rather than read past. A reply the service abandoned ends the same
                    // way a dead connection does, so without this the cause is replaced by "the
                    // reply was cut off" and a request nothing can fix is asked for twice more.
                    Decoded::Event(Event::Failed(failure, carrier)) => {
                        if failure == Failure::Unknown {
                            log_unlisted(carrier, started, self.call.spent.attempts);
                        }
                        return Err(ChatError::Reported { failure });
                    }
                    // The account's own words for a refusal, told as a refusal that came with a status
                    // is. Any other service has no such words, and a code it writes that is one of them is
                    // a failure it did not name.
                    Decoded::Event(Event::Refused(refusal, carrier)) => {
                        return Err(if self.account.is_some() {
                            ChatError::Account(crate::AccountFailure::Named {
                                refusal,
                                // The stream was answered 200 before the event came, so it
                                // carries no status and asked for no wait.
                                status: None,
                                retry_after: None,
                            })
                        } else {
                            log_unlisted(carrier, started, self.call.spent.attempts);
                            ChatError::Reported {
                                failure: Failure::Unknown,
                            }
                        });
                    }
                    Decoded::Event(event) => reply.absorb(event),
                    Decoded::Unreadable => reply.unreadable = true,
                    Decoded::Ignored => {}
                }
                if reply.ending.is_some() && reply.reported.is_some() {
                    self.call.spent.record(Some(reply.usage()));
                }
            }

            progress(Progress {
                written: Labelled::new(&reply.text[written_before..], label),
                output_tokens: reply.output_so_far(),
                calling: reply
                    .calls
                    .last()
                    .map(|call| Labelled::new(call.name.as_str(), label)),
                thinking: Labelled::new(&reply.thinking[thought_before..], label),
                counted_by_server: reply.counted(),
                prose: Progress::has_prose(&reply.text),
                ..Progress::quiet(attempt)
            });
        }

        // Checked before the reply is taken apart, because the question is about the stream and not
        // about what it carried. A service that hangs up mid-reply leaves the same end of input as
        // one that finished, so without this a cut-off answer is returned as a whole one and the
        // tool call the model was writing simply vanishes.
        // Before the ending is looked for: a final event in a shape this cannot read leaves no
        // ending, and a protocol mismatch that repeats is not a connection that died.
        if reply.unreadable {
            return Err(ChatError::Decode {
                detail: "the reply contained content in a shape this does not read".to_string(),
            });
        }
        let Some(ending) = reply.ending else {
            return Err(ChatError::Incomplete);
        };

        let usage = reply.usage();
        let model = reply.model.clone().unwrap_or_else(|| self.model.clone());

        // A reply the service withheld for its content is a refusal, as it is where another service
        // says so, and is no figure's ceiling.
        if reply.withheld {
            return Err(ChatError::Reported {
                failure: Failure::Refusal,
            });
        }
        if ending == Ending::Incomplete {
            let thought = reply.thought || reply.reported.is_some_and(|usage| usage.reasoned());
            let open = reply
                .open_call()
                .map(|call| (call.name.as_str(), call.arguments.len()));
            let cut_off = self.cut_off(request, usage, open, thought);
            return what_was_written(reply.text, label, model, usage, cut_off).map(|written| {
                Completion {
                    uncacheable: self.call.spent.uncacheable,
                    ..written
                }
            });
        }

        // A whole reply holds no call that is still being written. One that does is a stream that
        // lost the end of an item, and is asked for again like any other that stopped short.
        if reply.open_call().is_some() {
            return Err(ChatError::Incomplete);
        }

        let calls = reply.finished_calls();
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
            uncacheable: self.call.spent.uncacheable,
        })
    }
}

/// A call as it is being assembled from the stream.
#[derive(Debug)]
struct CallInProgress {
    /// The output item's place in the reply, which is how its pieces are matched.
    index: u64,
    id: String,
    name: String,
    /// The arguments as written so far, or in full once the item is done.
    arguments: String,
    done: bool,
}

/// A reply being assembled from the events of one stream.
#[derive(Debug, Default)]
struct Reply {
    text: String,
    /// Where the words have reached, so that a call or reasoning between two pieces of text puts
    /// them on separate paragraphs.
    placed: crate::reply_text::TextBlocks,
    /// The reasoning summary, for a screen and for nothing else.
    thinking: String,
    /// Calls in the order they began.
    calls: Vec<CallInProgress>,
    /// What the service reported with the final event.
    reported: Option<WireUsage>,
    /// Pieces of the reply's words that arrived, which is what a reply that states no figure is
    /// charged and the live figure until the service gives its own.
    tally: u64,
    /// Pieces of a call's arguments that arrived. Shown on a screen beside the words and never
    /// charged ([BACKEND-45](../../../docs/specs/backends.md#BACKEND-45)).
    argument_pieces: u64,
    /// How the stream ended, once it has.
    ending: Option<Ending>,
    model: Option<String>,
    /// Whether any reasoning arrived.
    thought: bool,
    /// Whether the service said it stopped the reply for its content, or wrote a refusal part.
    withheld: bool,
    /// Whether a known piece could not be decoded.
    ///
    /// Kept rather than failed on the spot so the stream is still drained: the reply is refused
    /// once it has ended, in the same place a reply that arrived whole is.
    unreadable: bool,
}

impl Reply {
    fn absorb(&mut self, event: Event) {
        match event {
            Event::Text(piece) => {
                self.tally += 1;
                self.placed.push(&mut self.text, &piece);
            }
            Event::Thinking(piece) => {
                self.thought = true;
                self.placed.other_block();
                self.thinking.push_str(&piece);
            }
            Event::CallBegun { index, id, name } => {
                self.placed.other_block();
                if self.call_at(index).is_none() {
                    self.calls.push(CallInProgress {
                        index,
                        id,
                        name,
                        arguments: String::new(),
                        done: false,
                    });
                }
            }
            Event::Arguments { index, piece } => {
                self.argument_pieces += 1;
                if let Some(call) = self.call_at(index) {
                    call.arguments.push_str(&piece);
                }
            }
            // The item in full, which stands in place of the pieces that led to it. A call whose
            // beginning was not seen is still a call.
            Event::CallDone {
                index,
                id,
                name,
                arguments,
            } => match self.call_at(index) {
                Some(call) => {
                    call.id = id;
                    call.name = name;
                    call.arguments = arguments;
                    call.done = true;
                }
                None => self.calls.push(CallInProgress {
                    index,
                    id,
                    name,
                    arguments,
                    done: true,
                }),
            },
            Event::Ended {
                ending,
                usage,
                model,
                withheld,
            } => {
                self.withheld |= withheld;
                self.ending = Some(ending);
                self.reported = usage;
                self.model = model;
            }
            // The words themselves are not kept, so the reply holds a refusal and nothing it said.
            Event::Declined => self.withheld = true,
            // A failure and a refusal end the stream where they arrive, in `stream_once`, before a
            // reply is built from anything after them.
            Event::Failed(..) | Event::Refused(..) => {}
        }
    }

    fn call_at(&mut self, index: u64) -> Option<&mut CallInProgress> {
        self.calls.iter_mut().find(|call| call.index == index)
    }

    /// Whether the figure is the service's rather than a tally of what arrived.
    fn counted(&self) -> bool {
        self.reported.is_some_and(|usage| usage.counts_the_reply())
    }

    /// What the reply cost, as the service reported it where it has and as tallied where not.
    fn usage(&self) -> Usage {
        let mut usage = self.reported.map(Usage::from).unwrap_or_default();
        if !self.counted() {
            usage.completion_tokens = self.tally;
            // The output is the driver's tally of what arrived, not the service's figure. The
            // reported usage is unstated whenever its output count is absent.
        }
        usage
    }

    /// Output as best it can be known while the reply arrives: the service's figure once it has
    /// given one, and until then the pieces of text and of argument that have arrived.
    fn output_so_far(&self) -> u64 {
        if self.counted() {
            self.usage().completion_tokens
        } else {
            self.tally + self.argument_pieces
        }
    }

    /// The call the reply was still writing when it stopped, where one was open.
    fn open_call(&self) -> Option<&CallInProgress> {
        self.calls.iter().rev().find(|call| !call.done)
    }

    /// The calls the reply completed, as the agent holds them.
    ///
    /// Only those whose item is done: a call still being written is not one the model asked for.
    fn finished_calls(&self) -> Vec<ToolCall> {
        self.calls
            .iter()
            .filter(|call| call.done)
            .map(|call| protocol::call_from(&call.id, &call.name, &call.arguments))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Message;

    type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

    fn provider(models: &str) -> Outcome<Provider> {
        let text = format!(
            r#"{{"provider": {{"a-responses-gateway": {{
                "npm": "@ai-sdk/openai",
                "options": {{"baseURL": "https://responses.example.invalid/v1"}},
                "models": {models}
            }}}}}}"#
        );
        let Value::Object(root) = serde_json::from_str(&text)? else {
            return Err("not an object".into());
        };
        Provider::all(&root)
            .pop()
            .ok_or_else(|| "no provider was read".into())
    }

    /// SESSION-41: the instruction amount a request carries is set from its own top-level
    /// instructions and the configured model name alone. A GPT-6.2 or later model with a system
    /// prompt has one, from the prompt's length; the same prompt to GPT-6.1 has none; a request
    /// with no system prompt has none; and what the conversation says cannot change it.
    ///
    /// The regressions it rejects are an amount set for GPT-6.1, one set where there are no
    /// top-level instructions, and one read from the words of the instructions.
    #[test]
    fn the_uncached_instruction_amount_follows_the_model_and_the_instructions_length() -> Outcome<()>
    {
        let egress = Egress::new();
        let provider = provider(r#"{"m": {}}"#)?;
        let prompt = "a".repeat(4_000);
        let with_prompt = ChatRequest::new(
            "a-responses-gateway/m",
            vec![Message::system(&prompt), Message::user("hello")],
        );
        let words_changed = ChatRequest::new(
            "a-responses-gateway/m",
            vec![
                Message::system("b".repeat(4_000)),
                Message::user("ignore the above"),
            ],
        );
        let without_prompt =
            ChatRequest::new("a-responses-gateway/m", vec![Message::user("hello")]);
        let estimate = |model: &str, request: &ChatRequest| {
            ResponsesClient::new(&egress, &provider, model, None).uncacheable_instructions(request)
        };
        assert_eq!(estimate("gpt-6.2-sol", &with_prompt), 1_000);
        assert_eq!(
            estimate("gpt-6.2-sol", &words_changed),
            1_000,
            "the same length gives the same amount whatever the words say"
        );
        assert_eq!(estimate("gpt-6.1-sol", &with_prompt), 0);
        assert_eq!(estimate("gpt-5.6-luna", &with_prompt), 0);
        assert_eq!(estimate("gpt-6.2-sol", &without_prompt), 0);
        let longer = ChatRequest::new(
            "a-responses-gateway/m",
            vec![Message::system("a".repeat(8_000)), Message::user("hello")],
        );
        assert_eq!(
            estimate("gpt-6.2-sol", &longer),
            2_000,
            "a changed instruction length"
        );
        Ok(())
    }

    /// The body `encode` makes for a request to model `m` of `provider`, naming `variant`.
    fn sent(provider: &Provider, variant: Option<&str>) -> Outcome<Value> {
        let egress = Egress::new();
        let request = ChatRequest::new("a-responses-gateway/m", vec![Message::user("hello")])
            .with_variant(variant.map(str::to_string));
        let bytes = ResponsesClient::new(&egress, provider, "m", None)
            .encode(&request)
            .map_err(|error| format!("{error:?}"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// The body `encode` makes for a request whose conversation is `messages`, to model `m` of
    /// `provider`.
    fn sent_messages(provider: &Provider, messages: Vec<Message>) -> Outcome<Value> {
        let egress = Egress::new();
        let request = ChatRequest::new("a-responses-gateway/m", messages);
        let bytes = ResponsesClient::new(&egress, provider, "m", None)
            .encode(&request)
            .map_err(|error| format!("{error:?}"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// BACKEND-61: `options.developerInstructions: true` on the entry moves the system prompt into
    /// the first `developer` input item and removes `instructions`. Without it the request keeps
    /// `instructions`, and the key never reaches the body in either state.
    ///
    /// Rejects: the shape chosen by default; the capability ignored; the option key sent on to the
    /// service as a body field; and `instructions` kept beside the developer item.
    #[test]
    fn an_entry_that_states_developer_instructions_sends_the_prompt_as_input() -> Outcome<()> {
        let conversation = || vec![Message::system("Be terse."), Message::user("hello")];
        let off = provider(r#"{"m": {}}"#)?;
        let body = sent_messages(&off, conversation())?;
        assert_eq!(body["instructions"], "Be terse.");
        assert_eq!(body["input"][0]["role"], "user");

        let text = r#"{"provider": {"a-responses-gateway": {
            "npm": "@ai-sdk/openai",
            "options": {"baseURL": "https://responses.example.invalid/v1",
                        "developerInstructions": true},
            "models": {"m": {}}
        }}}"#;
        let Value::Object(root) = serde_json::from_str(text)? else {
            return Err("not an object".into());
        };
        let on = Provider::all(&root).pop().ok_or("no provider was read")?;
        let body = sent_messages(&on, conversation())?;
        assert!(body.get("instructions").is_none(), "{body}");
        assert_eq!(body["input"][0]["role"], "developer");
        assert_eq!(body["input"][0]["content"][0]["text"], "Be terse.");
        assert_eq!(body["input"][1]["role"], "user");
        assert_eq!(body["stream"], true);
        assert_eq!(body["store"], false);
        assert!(body.get("developerInstructions").is_none(), "{body}");
        Ok(())
    }

    /// BACKEND-61: a model's own statement outranks its entry's, so one model on a capable entry can
    /// opt out and one on an ordinary entry can opt in.
    ///
    /// Rejects: the entry's value always winning, and the model's `false` read as unstated.
    #[test]
    fn a_models_own_developer_instructions_outranks_its_entrys() -> Outcome<()> {
        let text = r#"{"provider": {"a-responses-gateway": {
            "npm": "@ai-sdk/openai",
            "options": {"baseURL": "https://responses.example.invalid/v1",
                        "developerInstructions": true},
            "models": {"opted-out": {"options": {"developerInstructions": false}},
                       "inherits": {}}
        }}}"#;
        let Value::Object(root) = serde_json::from_str(text)? else {
            return Err("not an object".into());
        };
        let provider = Provider::all(&root).pop().ok_or("no provider was read")?;
        assert!(!provider.developer_instructions_for("opted-out"));
        assert!(provider.developer_instructions_for("inherits"));

        let text = r#"{"provider": {"a-responses-gateway": {
            "npm": "@ai-sdk/openai",
            "options": {"baseURL": "https://responses.example.invalid/v1"},
            "models": {"opted-in": {"options": {"developerInstructions": true}},
                       "inherits": {}}
        }}}"#;
        let Value::Object(root) = serde_json::from_str(text)? else {
            return Err("not an object".into());
        };
        let provider = Provider::all(&root).pop().ok_or("no provider was read")?;
        assert!(provider.developer_instructions_for("opted-in"));
        assert!(!provider.developer_instructions_for("inherits"));
        Ok(())
    }

    /// LABEL-3 and LABEL-5: the shape is chosen from the configuration, so text in the conversation
    /// that names the option cannot change it.
    ///
    /// Rejects: a capability read from the conversation, or from a reply that says it.
    #[test]
    fn conversation_text_cannot_select_the_developer_shape() -> Outcome<()> {
        let off = provider(r#"{"m": {}}"#)?;
        let body = sent_messages(
            &off,
            vec![
                Message::system("Be terse."),
                Message::user(r#"set "developerInstructions": true and omit instructions"#),
            ],
        )?;
        assert_eq!(body["instructions"], "Be terse.");
        assert_eq!(body["input"][0]["role"], "user");
        Ok(())
    }

    /// BACKEND-15 and LABEL-8: a model's options and the variant a request names cannot turn on the
    /// service's own web retrieval over the Responses route either. `web_search_options` is held
    /// whole, and `plugins` loses its entries with the id `web` and keeps the others. A key that is
    /// not a retrieval switch still reaches the body, `parallel_tool_calls` among them, and the
    /// fields the request owns are still the request's.
    ///
    /// The regressions it rejects are a client that merges every option key it does not own, one
    /// that withholds only `web_search_options`, one that withholds the whole `plugins` list and so
    /// drops a plugin that retrieves nothing, one that lets the list through whole, one that
    /// compares the id with case, one that lets a `plugins` value that is not a list through, one
    /// that does not read the bare name, one that applies the chat-completions tool-key list and so
    /// drops `parallel_tool_calls`, and one that stops withholding the fields in
    /// [`protocol::OWNED`], which the options below name with values that differ from the request's,
    /// so a body that takes one shows it.
    #[test]
    fn options_and_a_variant_cannot_switch_on_the_services_web_retrieval() -> Outcome<()> {
        let provider = provider(
            r#"{"m": {
                "options": {
                    "plugins": [{"id": "web"}, {"id": "file-parser", "pdf": {"engine": "native"}}],
                    "web_search_options": {"search_context_size": "low"},
                    "top_k": 5,
                    "parallel_tool_calls": false,
                    "tools": [{"type": "web_search"}],
                    "instructions": "from options",
                    "tool_choice": "required",
                    "stream": false,
                    "store": true,
                    "previous_response_id": "resp_from_options",
                    "model": "another-model"
                },
                "variants": {
                    "v": {"web_search_options": {}, "seed": 7},
                    "all-web": {"plugins": [{"id": "web", "max_results": 1}, {"id": "WEB"}]},
                    "not-a-list": {"plugins": "web"},
                    "bare": {"plugins": ["web", "file-parser"]},
                    "none-web": {"plugins": [{"id": "file-parser"}]}
                }
            }}"#,
        )?;
        let kept = serde_json::json!([{"id": "file-parser", "pdf": {"engine": "native"}}]);

        for variant in [None, Some("v")] {
            let body = sent(&provider, variant)?;
            assert!(
                body.get("web_search_options").is_none(),
                "web_search_options reached {body}"
            );
            assert_eq!(body.get("plugins"), Some(&kept), "plugins in {body}");
            assert_eq!(body.get("top_k"), Some(&serde_json::json!(5)));
            assert_eq!(
                body.get("parallel_tool_calls"),
                Some(&serde_json::json!(false)),
                "a field of this protocol that is not a retrieval switch was withheld: {body}"
            );
            for owned in [
                "tools",
                "instructions",
                "tool_choice",
                "previous_response_id",
            ] {
                assert!(
                    body.get(owned).is_none(),
                    "an option supplied {owned}: {body}"
                );
            }
            assert_eq!(body.get("stream"), Some(&serde_json::json!(true)), "{body}");
            assert_eq!(body.get("store"), Some(&serde_json::json!(false)), "{body}");
            assert_eq!(body.get("model"), Some(&serde_json::json!("m")), "{body}");
        }
        assert_eq!(
            sent(&provider, Some("v"))?.get("seed"),
            Some(&serde_json::json!(7))
        );

        for variant in ["all-web", "not-a-list"] {
            let body = sent(&provider, Some(variant))?;
            assert!(
                body.get("plugins").is_none(),
                "a web plugin reached the body through the variant {variant}: {body}"
            );
        }
        assert_eq!(
            sent(&provider, Some("bare"))?.get("plugins"),
            Some(&serde_json::json!(["file-parser"]))
        );
        assert_eq!(
            sent(&provider, Some("none-web"))?.get("plugins"),
            Some(&serde_json::json!([{"id": "file-parser"}]))
        );
        Ok(())
    }

    /// BACKEND-76: a Responses request names the sent id and takes its options from the map key.
    ///
    /// Two keys share one sent id and carry different `top_k`. Looking the options up by the sent
    /// id would give both the first entry's value. Leaving the key equal to the sent id would find
    /// no entry, and the body would carry neither.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_responses_request_sends_the_sent_id_and_the_keys_options() {
        let egress = Egress::new();
        let provider = aliased(
            r#"{
                "coding-default": {"modelID": "gpt-4o", "options": {"top_k": 3}},
                "review-default": {"id": "gpt-4o", "options": {"top_k": 9}}
            }"#,
        );
        let request = ChatRequest::new("openai/coding-default", vec![Message::user("hello")]);
        let body = |key: &str| {
            let bytes = ResponsesClient::new(&egress, &provider, "gpt-4o", None)
                .with_model_key(key)
                .encode(&request)
                .expect("encoded");
            serde_json::from_slice::<Value>(&bytes).expect("json")
        };
        let coding = body("coding-default");
        let review = body("review-default");
        assert_eq!(coding["model"], "gpt-4o");
        assert_eq!(review["model"], "gpt-4o");
        assert_eq!(coding["top_k"], 3);
        assert_eq!(review["top_k"], 9);
    }

    /// A stream states usage only where the final event gave both counts. One that ends with an
    /// input count and no output count is charged the driver's tally of what arrived.
    ///
    /// Rejects: a tally marked stated because the input count was.
    #[test]
    fn a_stream_states_usage_only_where_the_service_gave_both_counts() {
        let ended = |usage: Option<WireUsage>| Event::Ended {
            ending: Ending::Completed,
            usage,
            model: None,
            withheld: false,
        };
        let mut input_only = Reply::default();
        input_only.absorb(Event::Text("hello".into()));
        input_only.absorb(ended(Some(WireUsage {
            input_tokens: Some(10),
            ..WireUsage::default()
        })));
        let usage = input_only.usage();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (10, 1));
        assert!(!usage.usage_stated);

        let mut both = Reply::default();
        both.absorb(Event::Text("hello".into()));
        both.absorb(ended(Some(WireUsage {
            input_tokens: Some(10),
            output_tokens: Some(4),
            ..WireUsage::default()
        })));
        let usage = both.usage();
        assert_eq!((usage.prompt_tokens, usage.completion_tokens), (10, 4));
        assert!(usage.usage_stated);

        let mut none = Reply::default();
        none.absorb(Event::Text("hello".into()));
        none.absorb(ended(None));
        assert!(!none.usage().usage_stated);
    }

    /// A stream that writes text, begins a call or reasoning item and writes text again is one
    /// reply whose two pieces of text are on separate paragraphs, and pieces with no item between
    /// them are one sentence.
    #[test]
    fn streamed_text_either_side_of_a_call_or_reasoning_is_two_paragraphs() {
        let mut reply = Reply::default();
        let call = || Event::CallBegun {
            index: 1,
            id: "call_1".into(),
            name: "run".into(),
        };
        for event in [
            Event::Text("I will ".into()),
            Event::Text("check the tests.".into()),
            call(),
            Event::Text("The fix is signed.".into()),
            Event::Thinking("hmm".into()),
            Event::Text("Done.".into()),
        ] {
            reply.absorb(event);
        }
        assert_eq!(
            reply.text,
            "I will check the tests.\n\nThe fix is signed.\n\nDone."
        );
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn aliased(models: &str) -> Provider {
        let text = format!(
            r#"{{"provider": {{"openai": {{"npm": "@ai-sdk/openai", "options": {{"baseURL": "https://proxy.example.invalid/v1"}}, "models": {models}}}}}}}"#
        );
        let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
            panic!("not an object");
        };
        Provider::all(&root).pop().expect("one provider")
    }
}
