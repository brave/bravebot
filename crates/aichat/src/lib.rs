//! Client for an OpenAI-compatible backend.
//!
//! Targets `POST /v1/chat/completions`. Despite the `/v1` prefix that is the **v2**
//! API for Brave's own endpoint: the server infers the version from the path, so there is no
//! `/v2/` route to construct. `/v1/conversation` is the older, deprecated surface.
//!
//! Two services are reached through this one client, because they speak the same protocol. Brave's
//! endpoint signs its requests; see [`bravebot_signing`]. A configured gateway bearer-authenticates
//! and may carry pass-through options in the body. What differs between them is a URL, a header and
//! a body field, which is why [`AichatClient::prepare`] is the only place that branches on it: the
//! framing, the retries and the cancellation are the same code for both.
//!
//! All traffic goes through [`bravebot_net::Egress`] so the policy gate sees it, and the model
//! reported in the response is preserved because the server may substitute a different
//! one than was requested.

#![forbid(unsafe_code)]

pub mod anthropic;
pub mod call;
pub mod conversation;
pub mod embeddings;
pub mod generate_content;
pub mod images;
pub mod llama_server;
pub mod lm_studio;
pub mod models;
pub mod ollama;
pub mod ollama_chat;
pub mod protocol;
pub mod reply_text;
pub mod request_rate;
pub mod responses;
pub mod roster;

#[cfg(test)]
mod local_servers;
#[cfg(test)]
mod stand_in;

use bravebot_config::provider::Patience;
use bravebot_config::{CacheLifetimes, Config, Secret};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, EgressError, Purpose, Request};
use call::{CallState, Concession, Driven, Pace, Plan, drive};
use protocol::{ChatChunk, ChatRequest, ChatResponse, STREAM_DONE, SseDecoder, StreamAccumulator};
use request_rate::RateKey;
use std::fmt;
use std::num::NonZeroU64;
use std::time::Duration;

/// Header that tells Brave's endpoint which product is calling.
const BRAVE_PRODUCT_HEADER: &str = "Brave-Product";
const BRAVE_PRODUCT: &str = "bravebot";

/// Mark a request as coming from bravebot so Brave's endpoint serves this product's roster and
/// routing rather than Leo's.
fn as_brave_bot(request: Request) -> Request {
    request.header(BRAVE_PRODUCT_HEADER, BRAVE_PRODUCT)
}

#[derive(Debug)]
pub enum ChatError {
    /// The request could not be serialised.
    Encode(String),
    /// The response was not the expected shape.
    Decode { detail: String },
    /// The request never left, or failed in transit.
    Egress(EgressError),
    /// A well-formed response carrying no usable content.
    NoContent,
    /// The stream stopped without the server saying the reply was over.
    ///
    /// Distinct from [`ChatError::NoContent`]: there may be a great deal of content, and the
    /// problem is that there was going to be more. Retried like a connection that died, because
    /// that is most often what it is.
    Incomplete,
    /// The stream began and then went quiet for longer than the gap allowed between two pieces of
    /// it, which the network layer told from the kind of error the transport raised.
    ///
    /// The reply stopping, as [`ChatError::Incomplete`] is, and retried like it, kept apart so the
    /// failure can name the gap and the setting that changes it.
    WentQuiet,
    /// The ChatGPT account's access token could not be had or was refused twice, or the serving host
    /// refused a request in a code that names the account
    /// ([CHATGPT-8](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
    ///
    /// A value from a closed set chosen from the step that failed or the code that was compared,
    /// never text from a reply.
    Account(AccountFailure),
    /// The caller asked for the reply to stop, whether or not it had begun arriving.
    ///
    /// Never retried: it is the one error that says the answer is no longer wanted.
    Cancelled,
    /// The service said it was not going to finish the reply, whether part way through it or by
    /// the reason it stopped.
    ///
    /// Named by the failure the service reported rather than by a status: the status was sent and
    /// accepted before the reply began, so this is the only thing that says why it stopped. The
    /// failure is one of a closed set this crate holds, never the service's text.
    Reported {
        failure: anthropic::protocol::Failure,
    },
    /// `options.baseURL` is a whole-value `{env:NAME}` and the variable holds nothing, or holds a
    /// value that is not an `http` or `https` URL. Nothing was sent. The braces and the value are
    /// not carried.
    UnresolvedHost,
    /// The model was cut off at the token ceiling with nothing to show for it.
    ///
    /// Distinct from [`ChatError::Incomplete`], which is a connection that died: this reply ended
    /// because it ran out of room, so sending it again unchanged produces the same result. Only
    /// where the reply said nothing before it stopped, which is what a model that spent the whole
    /// ceiling on reasoning leaves. A reply that wrote anything is returned as
    /// [`Completion::cut_off`], because throwing away what it did say is the one outcome nobody
    /// asked for.
    TooLong(CutOff),
}

impl fmt::Display for ChatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(detail) => write!(f, "could not encode the request: {detail}"),
            Self::Decode { detail } => write!(f, "unexpected response: {detail}"),
            Self::Egress(e) => write!(f, "{e}"),
            Self::NoContent => f.write_str("the response contained no message content"),
            Self::Incomplete => {
                f.write_str("the reply stopped before the server said it was finished")
            }
            Self::WentQuiet => f.write_str(
                "the reply went quiet for longer than the gap allowed before the server said it \
                 was finished",
            ),
            Self::UnresolvedHost => f.write_str(
                "the gateway host is a variable that is unset or is not an http URL, so nothing was sent",
            ),
            Self::Cancelled => f.write_str("the reply was stopped while it was being waited for"),
            Self::Reported { failure } => {
                write!(f, "the service stopped the reply and reported {failure}")
            }
            Self::TooLong(cut_off) => write!(f, "{cut_off}"),
            Self::Account(failure @ AccountFailure::Xai(_)) => write!(f, "xAI account: {failure}"),
            Self::Account(failure) => write!(f, "ChatGPT account: {failure}"),
        }
    }
}

impl std::error::Error for ChatError {}

/// What a failed request is as a [`ChatError`], for a request that asked for the body of a refusal
/// ([`Request::reading_a_refusal`]).
///
/// A refusal whose `error.code` is one of [`responses::protocol::REFUSAL_CODES`] is the account being
/// refused, and says so. One whose `error.code` is [`responses::protocol::MODEL_NOT_OFFERED`] is the
/// model being refused, which the account does not offer. Any other body, or none, leaves the status
/// alone with the body dropped, as it is for a request that did not ask, so what a status decides is
/// decided the same way for both. Every other failure is converted as it is.
///
/// The one place the body of a refusal is read, and all it reads is the code, whole, against the
/// closed list and the one more code ([CHATGPT-8](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
/// What leaves is a value from this crate's own set, and nothing the service wrote.
pub(crate) fn failure_of_refusal<S: Sink>(
    policy: &mut Policy<'_, S>,
    mut error: EgressError,
) -> ChatError {
    let EgressError::Status {
        status,
        retry_after,
        body,
        ..
    } = &mut error
    else {
        return error.into();
    };
    let (status, retry_after) = (*status, *retry_after);
    // Taken out of the error, so the status that is handed on carries none of it.
    let Some(body) = body.take() else {
        return error.into();
    };
    let label = body.label();
    let (bytes, _) = policy.decode_transport("refusal", label).decode(body);
    if let Some(refusal) = responses::protocol::refusal_in(&bytes) {
        return ChatError::Account(AccountFailure::Named {
            refusal,
            status: Some(status),
            retry_after,
        });
    }
    if responses::protocol::model_not_offered_in(&bytes) {
        return ChatError::Account(AccountFailure::ModelNotOffered);
    }
    error.into()
}

impl From<EgressError> for ChatError {
    fn from(value: EgressError) -> Self {
        match value {
            // Reported as the stop it is rather than as a transport failure, so a caller reading
            // the outcome cannot mistake a withdrawn request for a connection that broke.
            EgressError::Stopped { .. } => Self::Cancelled,
            other => Self::Egress(other),
        }
    }
}

/// A completion, with the model the server actually used.
#[derive(Debug)]
pub struct Completion {
    /// The assistant's reply. Untrusted: it is model output, so it may carry anything
    /// an injected instruction put there.
    pub content: Labelled<String>,
    /// The model reported by the server, which may differ from the one requested:
    /// unrecognised names may be reset by the server, and some entries resolve randomly within a
    /// weighted ensemble.
    pub model: String,
    /// Tools the model asked to call. Empty when it answered directly.
    ///
    /// The arguments are model output and therefore untrusted; a caller must gate them
    /// before letting any of it direct an operation.
    pub calls: Vec<protocol::ToolCall>,
    /// Prompt size of the final reply, excluding costs retained from earlier attempts.
    pub context_tokens: u64,
    /// What this call cost, including reported usage from completed retry attempts.
    pub usage: protocol::Usage,
    /// Where the service stopped the reply at its output ceiling rather than letting it finish,
    /// what the reply had got to.
    ///
    /// What is here is what the model wrote before it ran out of room, which is kept rather than
    /// discarded: the alternative throws away a whole turn's work to report that it was too long.
    /// A caller showing this to a person has to say so, and one continuing a conversation with it
    /// is continuing from a sentence that stops mid-word.
    ///
    /// Always `None` from the aichat endpoint and from an OpenAI-compatible gateway, which state
    /// no ceiling: the request carries no `max_tokens` field, so whatever bounds a reply there
    /// belongs to the service and is not reported as this. Set by [`bravebot_bedrock`] and by
    /// [`anthropic::AnthropicClient`], whose requests state one.
    pub cut_off: Option<CutOff>,
}

/// What a reply the output ceiling stopped was doing when it stopped.
///
/// Taken from which events arrived and how many bytes, and never from what any of them said, so
/// a caller may decide on it without reading the reply. The one name in it is copied from the
/// request's own list of tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutOff {
    /// The ceiling it reached, in tokens. This program's own figure, not the service's.
    pub ceiling: u64,
    /// The tool call it was part way through, where one was open when it stopped.
    pub call: Option<OpenCall>,
    /// Whether any of its reasoning arrived.
    pub thought: bool,
}

impl fmt::Display for CutOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ceiling = self.ceiling;
        write!(f, "the model reached its output limit of {ceiling} tokens ")?;
        match (&self.call, self.thought) {
            (
                Some(OpenCall {
                    tool: Some(tool), ..
                }),
                _,
            ) => write!(
                f,
                "while writing a call to {tool}, so the call was not made"
            )?,
            (Some(OpenCall { tool: None, .. }), _) => {
                f.write_str("while writing a tool call, so the call was not made")?
            }
            (None, true) => f.write_str("while thinking, and wrote nothing")?,
            (None, false) => f.write_str("before writing anything")?,
        }
        f.write_str(". Raise it with BRAVEBOT_OUTPUT_BUDGET, or ask for less in one turn")
    }
}

/// A tool call a reply was still writing when the ceiling stopped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCall {
    /// The offered tool it named, spelt as the request offered it, and `None` where it named
    /// none of them. The reply's own spelling never travels.
    pub tool: Option<String>,
    /// How many bytes of its arguments had arrived, counted and never read.
    pub arguments: usize,
}

/// Where a ChatGPT account's access token comes from, one request at a time
/// ([CHATGPT-7](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-7)).
///
/// A trait for the reason [`Subscription`] is one: this crate does not know where the sign-in is
/// kept or how it is renewed, and a token read once would be past its expiry in a long turn.
pub trait AccountAccess {
    /// The token to send the next request with: the stored one where it has more than a minute
    /// left, and otherwise a new one.
    fn access_token(&mut self) -> Result<Secret, AccountFailure>;

    /// A token other than `refused`, which the serving host turned away. The caller sends the
    /// request once more with it and does not ask again for the same request.
    fn replace_refused(&mut self, refused: &Secret) -> Result<Secret, AccountFailure>;
}

/// Why a ChatGPT account's request was not sent, or was refused, or an xAI account's was not.
///
/// Each is a step, or a code compared with a closed list, and no text from a reply, so a sentence
/// made from it quotes nothing ([CHATGPT-8](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8),
/// [XAI-15](../../../docs/specs/xai-sign-in.md#XAI-15)). The sentence for each is in the message
/// catalog and is chosen by the layer that shows the failure, since this crate has none: it names
/// the condition and says nothing to a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountFailure {
    /// Nothing is stored.
    NotSignedIn,
    /// The authorization server said the refresh token is no longer valid, and the stored sign-in
    /// was removed.
    Ended,
    /// The serving host refused the token it was sent, and a new one was refused as well.
    Refused,
    /// The serving host refused a request in a code that names the account, which a new token or a
    /// second request does not change, and no sentence sends the person to sign in again for.
    ///
    /// Carries what the refusal said besides its code, as numbers and never as text: the status of
    /// the reply that refused, and the wait its `Retry-After` header asked for. A refusal that
    /// arrived as an event of a stream that had begun was answered 200 and carries neither.
    Named {
        refusal: responses::protocol::Refusal,
        /// The status of the reply, where the refusal came with one.
        status: Option<u16>,
        /// How long the service asked for the next request to wait, read out of the header as a
        /// number of seconds and bounded by `bravebot_net::LONGEST_RETRY_AFTER`. Read at any status
        /// and said only at a 429 ([`AccountFailure::wait`]).
        retry_after: Option<Duration>,
    },
    /// The serving host refused the model of the request, because the account does not offer it.
    ///
    /// A refusal of the model and not of the sign-in: a new token or a second request does not
    /// change it, and no sentence sends the person to sign in again for it. Another model can be
    /// chosen. It carries nothing the service said, so it names no model.
    ModelNotOffered,
    /// The sign-in file could not be read, or the claim on it could not be taken.
    Unusable,
    /// The token could not be renewed, and the reason is the class of the reply.
    Renewal(RenewalFailure),
    /// The xAI account failed, in one of the ways [`XaiFailure`] names. Kept apart from the ChatGPT
    /// account's, since its sentences name another service and another command.
    Xai(XaiFailure),
}

/// Why an xAI account's request was not sent, or was refused
/// ([XAI-15](../../../docs/specs/xai-sign-in.md#XAI-15)).
///
/// Chosen from the step that failed or from a status, and never from a reply's text: the service
/// answers a token it does not accept with a 400, and an error body can carry an identifier, so the
/// body of a refusal is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XaiFailure {
    /// Nothing is stored.
    NotSignedIn,
    /// The authorization server said the refresh token is no longer valid, and the stored sign-in
    /// was removed.
    Ended,
    /// The serving host refused the access token it was sent with a 400, a 401 or a 403, and refused
    /// the new one it was then sent with a 401 ([XAI-18](../../../docs/specs/xai-sign-in.md#XAI-18)).
    Rejected,
    /// The serving host refused the request with a 403 after the access token was replaced, so the
    /// token is not one it could not validate. No refusal for a plan was observed, and the failure is
    /// decided from the status alone ([XAI-18](../../../docs/specs/xai-sign-in.md#XAI-18)). Signing in
    /// again does not change a refusal that a new token did not, so no command is named.
    NotPermitted,
    /// The sign-in file could not be read, or the claim on it could not be taken.
    Unusable,
    /// The token could not be renewed, and the reason is the class of the reply.
    Renewal(RenewalFailure),
}

impl XaiFailure {
    /// A fixed name for a front end to word the failure from, one for each value.
    pub fn name(self) -> &'static str {
        match self {
            Self::NotSignedIn => "xai-not-signed-in",
            Self::Ended => "xai-ended",
            Self::Rejected => "xai-token-refused",
            Self::NotPermitted => "xai-not-permitted",
            Self::Unusable => "xai-unusable",
            Self::Renewal(RenewalFailure::Refused) => "xai-renewal-refused",
            Self::Renewal(RenewalFailure::RateLimited) => "xai-renewal-rate-limited",
            Self::Renewal(RenewalFailure::Unavailable) => "xai-renewal-unavailable",
            Self::Renewal(RenewalFailure::Incomplete) => "xai-renewal-incomplete",
            Self::Renewal(RenewalFailure::Transport) => "xai-renewal-transport",
        }
    }
}

/// The class of a failed renewal, in the categories the other services' failures have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewalFailure {
    Refused,
    RateLimited,
    Unavailable,
    Incomplete,
    Transport,
}

impl AccountFailure {
    /// A fixed name for a front end to word the failure from, in the way the agent's failure
    /// categories are named. One name for each value, and no text taken from a reply.
    pub fn name(self) -> &'static str {
        match self {
            Self::NotSignedIn => "not-signed-in",
            Self::Ended => "ended",
            Self::Refused => "token-refused",
            Self::Named { refusal, .. } => refusal.name(),
            Self::ModelNotOffered => "model-not-offered",
            Self::Unusable => "unusable",
            Self::Renewal(RenewalFailure::Refused) => "renewal-refused",
            Self::Renewal(RenewalFailure::RateLimited) => "renewal-rate-limited",
            Self::Renewal(RenewalFailure::Unavailable) => "renewal-unavailable",
            Self::Renewal(RenewalFailure::Incomplete) => "renewal-incomplete",
            Self::Renewal(RenewalFailure::Transport) => "renewal-transport",
            Self::Xai(failure) => failure.name(),
        }
    }

    /// The status of the reply that refused, for a refusal that named the account in one.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Named { status, .. } => *status,
            _ => None,
        }
    }

    /// The wait the service asked for, where it is one a person can act on: a refusal that named
    /// the account, came as a 429 and carried a `Retry-After`. The request was not repeated, so
    /// unlike the wait of any other 429, which this client sits through up to [`LONGEST_WAIT`], the
    /// whole of it is still ahead.
    pub fn wait(&self) -> Option<Duration> {
        match self {
            Self::Named {
                status: Some(429),
                retry_after,
                ..
            } => *retry_after,
            _ => None,
        }
    }
}

/// The name of the condition and no sentence, for a log or an assertion. This crate has no message
/// catalog, so the sentence a person reads is chosen by the layer that shows the failure, from the
/// condition alone ([CHATGPT-8](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
impl fmt::Display for AccountFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A source of the key premium requests are authorised with, asked once per request.
///
/// A trait rather than a key held here because the caller that owns the key also decides what is
/// counted against it (a session's `limit` in credits is one for each premium request), and
/// because it keeps this crate independent of where the key comes from.
pub trait Subscription {
    /// The key presenting the next premium request.
    fn next_credential(&mut self) -> SubscriptionCredential;
}

/// The key ready to be attached to one request.
pub struct SubscriptionCredential {
    /// The bearer key the premium host reads.
    pub key: Secret,
}

/// Redacting rather than derived: the value is a bearer credential, and the obvious debugging
/// reflex of printing a request would otherwise put a live one in a log.
impl fmt::Debug for SubscriptionCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SubscriptionCredential(<redacted>)")
    }
}

pub struct AichatClient<'a> {
    /// What this call has spent, how it waits between attempts and learns that it should stop, and
    /// what this service has refused for the model of the call in progress. The wait is
    /// [`BACKOFF`] unless overridden by [`Self::with_backoff`].
    ///
    /// Nothing is refused until a service says so, because there is no field in this protocol's model
    /// listings, or in Brave's, that answers whether a service reads a breakpoint, a cache lifetime or
    /// a level: a settings block names its models and never their parameters. Asking costs one extra
    /// round trip against a service that refuses, once per process; not asking costs the whole prompt
    /// on every request against every service that would have cached it.
    ///
    /// Brave's own endpoint is never sent a lifetime, a lifetime being a choice about a gateway's
    /// account. Loaded and settled by [`call::drive`].
    call: CallState,
    config: &'a Config,
    egress: &'a Egress,
    subscription: Option<&'a mut dyn Subscription>,
    /// Whether a request of this client was routed to the premium host with a key from the
    /// subscription source. Set by [`Self::route`] once the source has produced the key, and never
    /// from a reply. It stays false where no premium host is configured and where no source was
    /// lent. It is not cleared between requests, and the decision not to is deliberate: the
    /// configuration and whether a source was lent are fixed for the life of a client, and with
    /// both a premium host and a source every request `route` makes is premium, so a client never
    /// sends a premium request and a free one. A request through a gateway does not call `route`
    /// and does not set it.
    premium_key: bool,
    gateway: Option<Gateway<'a>>,
    /// The `prompt_cache_key` a gateway request carries, where its block set `options.setCacheKey`
    /// ([BACKEND-69](../../../docs/specs/backends.md#BACKEND-69)). Made for the session by whoever
    /// holds the session and never read from the conversation.
    cache_key: Option<String>,
}

/// Where a request goes when a configured gateway serves the model, rather than Brave's endpoint.
///
/// Holds the resolved token rather than the means of resolving one, because a caller has already
/// had to find it to know whether the request can be sent at all.
///
/// Optional, because a gateway block may name nowhere for a credential to live, and one that names
/// none is somebody saying none is needed. The caller has decided that too: a block naming a
/// credential nothing holds never reaches here.
struct Gateway<'a> {
    provider: &'a bravebot_config::provider::Provider,
    /// What this gateway calls the model, which is the name the request carries.
    ///
    /// Resolved by whoever chose the gateway, because the name a request arrives with may be
    /// qualified by the provider's own id to say which service was meant, and that qualified form is
    /// one the gateway has never heard of.
    model: String,
    /// The key the block lists the model under. Options are read from it.
    key: String,
    token: Option<Secret>,
    /// Whether the token is an OAuth access token, sent as a bearer whatever header the provider
    /// puts its own key in ([`AichatClient::with_access_token`]).
    access_token: bool,
    /// Whether a redirect in answer is a failure and nothing is sent to the address it names, as it
    /// is for a request to a host this program compiled in
    /// ([`AichatClient::refusing_redirects`]).
    redirects_refused: bool,
    /// The headers the block asked for, resolved by the caller.
    ///
    /// Resolved elsewhere for the reason the token is: a value may name a variable, and this crate
    /// reads none. Carried and attached, never read: a name and a value from a settings file are
    /// the person's own words, and nothing here decides anything on them.
    headers: Vec<(String, Secret)>,
}

impl<'a> AichatClient<'a> {
    /// Requests handed to egress in the last call, including capability probes.
    pub fn attempts(&self) -> u32 {
        self.call.attempts()
    }

    /// The request fields the last call left out after the service refused them, in order.
    pub fn conceded(&self) -> call::Conceded {
        self.call.conceded()
    }

    /// Whether a request of this client was routed to the premium host with the stored key, which
    /// is set when the key is produced and before the reply is known.
    pub fn presented_a_premium_key(&self) -> bool {
        self.premium_key
    }

    /// Total reported usage of completed attempts in the last call, including retries.
    /// Incomplete attempts add nothing. Returns `None` if no completed usage was reported.
    pub fn completed_usage(&self) -> Option<protocol::Usage> {
        self.call.completed_usage()
    }

    /// The cache-miss counts of the attempts that completed in the last call, one request each.
    pub fn completed_cache_misses(&self) -> protocol::CacheMissCounts {
        self.call.completed_cache_misses()
    }

    /// The final attempt's measured prompt size, separate from the cost of earlier attempts.
    pub fn last_request_tokens(&self) -> Option<u64> {
        self.call.last_request_tokens()
    }

    pub fn new(config: &'a Config, egress: &'a Egress) -> Self {
        Self {
            call: CallState::new(BACKOFF),
            config,
            egress,
            subscription: None,
            premium_key: false,
            gateway: None,
            cache_key: None,
        }
    }

    /// Carry `key` as the `prompt_cache_key` of every request to a gateway whose block set
    /// `options.setCacheKey`, and of none other.
    pub fn with_cache_key(mut self, key: impl Into<String>) -> Self {
        self.cache_key = Some(key.into());
        self
    }

    /// Send this request to a configured gateway instead of to Brave, bearer-authenticated where the
    /// gateway's block named a credential.
    ///
    /// The model has already decided this: a caller reaches for it because the name it holds is one
    /// the provider offers. Nothing here re-decides that, and neither is the token re-derived: `None`
    /// is the caller saying the block named nowhere for one to live, which a local Ollama's block
    /// does, and not a token it could not find. A block that named a credential nothing holds is
    /// refused before this, because such a request fails at the far end for a reason nothing local
    /// could explain.
    ///
    /// `model` is what this gateway calls it, taken rather than derived for the same reason the token
    /// is: the caller resolved the provider and the name together, and deriving one of them again
    /// here would be a second place for the two to disagree.
    pub fn for_gateway(
        mut self,
        provider: &'a bravebot_config::provider::Provider,
        model: impl Into<String>,
        token: Option<Secret>,
    ) -> Self {
        let model = model.into();
        self.gateway = Some(Gateway {
            provider,
            key: model.clone(),
            model,
            token,
            access_token: false,
            // An Azure key goes to the host the entry names and to no address a reply names
            // ([BACKEND-79](../../../docs/specs/backends.md#BACKEND-79)).
            redirects_refused: provider.at_azure(),
            headers: Vec::new(),
        });
        self
    }

    /// Read this gateway model's options, variants and stated limits from `key`, the key the block
    /// lists it under, rather than from the id the request names.
    ///
    /// Does nothing where no gateway is set. A caller that does not set one leaves the key equal to
    /// the sent id, which is the reading of an entry that names neither `modelID` nor `id`.
    pub fn with_model_key(mut self, key: impl Into<String>) -> Self {
        if let Some(gateway) = self.gateway.as_mut() {
            gateway.key = key.into();
        }
        self
    }

    /// Send the gateway's token as an OAuth bearer, as a Google Cloud access token is, rather than in
    /// the header the provider takes its key in. Does nothing where no gateway is set.
    pub fn with_access_token(mut self) -> Self {
        if let Some(gateway) = self.gateway.as_mut() {
            gateway.access_token = true;
        }
        self
    }

    /// Answer a redirect with the status it came with and send nothing to the address it names, with
    /// the token on the socket the request is addressed to alone.
    ///
    /// For a gateway whose host is a constant of this program and whose token is the person's own
    /// sign-in ([XAI-16](../../../docs/specs/xai-sign-in.md#XAI-16)): a redirect re-sends the request, and
    /// the conversation with it, to a place a reply named. A configured gateway keeps following
    /// redirects, since its host is the person's own, except an Azure OpenAI entry, which
    /// [`Self::for_gateway`] makes refuse them ([BACKEND-79](../../../docs/specs/backends.md#BACKEND-79)). Does nothing where no gateway is set.
    pub fn refusing_redirects(mut self) -> Self {
        if let Some(gateway) = self.gateway.as_mut() {
            gateway.redirects_refused = true;
        }
        self
    }

    /// Also send the headers the gateway's block asked for, already resolved.
    ///
    /// Separate from [`Self::for_gateway`] because a value may name a variable and this crate reads
    /// none: the caller that resolved the token resolves these at the same moment, from the same
    /// environment. Does nothing where no gateway is set, these being a property of a gateway block.
    pub fn with_gateway_headers(mut self, headers: Vec<(String, Secret)>) -> Self {
        if let Some(gateway) = self.gateway.as_mut() {
            gateway.headers = headers;
        }
        self
    }

    /// Send requests on the premium tier, presenting the key on each.
    pub fn with_subscription(mut self, subscription: &'a mut dyn Subscription) -> Self {
        self.subscription = Some(subscription);
        self
    }

    /// Stop reading a streamed reply as soon as this says to.
    ///
    /// A stream only ever reads, so there is nothing part done to leave behind and no reason to
    /// go on reading a reply nobody is waiting for. Without it, a person who has stopped the turn
    /// watches the rest of the answer arrive first, which is the whole of what they asked to
    /// stop. A caller that offers no way to say so is never stopped.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.call = self.call.with_cancel(cancel);
        self
    }

    /// Set or clear the per-minute request cap for a trusted, resolved route.
    pub fn with_request_rate(mut self, key: RateKey<'_>, limit: Option<NonZeroU64>) -> Self {
        self.call.set_request_rate(key, limit);
        self
    }

    /// What the request is held to: the gateway block's figures, or the configuration's for
    /// Brave's own endpoint.
    fn patience(&self) -> Patience {
        self.gateway.as_ref().map_or_else(
            || self.config.patience(),
            |gateway| gateway.provider.patience,
        )
    }

    /// Wait this long before the first retry instead of the default one-second wait. Later
    /// retries still double it.
    ///
    /// Used by tests, which would otherwise spend real seconds on every retry they exercise.
    pub fn with_backoff(mut self, backoff: Duration) -> Self {
        self.call = self.call.with_backoff(backoff);
        self
    }

    /// Where this request goes, and any credential to attach.
    ///
    /// The premium host and the key travel together: the key belongs to the premium deployment, so
    /// a build with no premium host sends no key rather than sending one somewhere it does not
    /// belong.
    ///
    /// With both a premium host and a source of the key, every request is premium and carries the
    /// key the source gives.
    fn route(&mut self) -> Result<(String, Option<SubscriptionCredential>), ChatError> {
        let base = self.config.chat_completions_url();

        let Some(premium_url) = self.config.premium_chat_completions_url() else {
            return Ok((base, None));
        };

        match self.subscription.as_mut() {
            Some(source) => {
                self.premium_key = true;
                Ok((premium_url, Some(source.next_credential())))
            }
            // Premium is configured but no key is held, which is not an error: a caller with none
            // sends the free endpoint's signed request.
            None => Ok((base, None)),
        }
    }

    /// The body this request goes out as, asking the service to cache the prefix and carrying the
    /// level somebody asked for, less whichever of those it has already refused.
    ///
    /// Marked on a copy on its way out rather than in the request the caller holds, so nothing a
    /// turn built and nothing a session records carries a breakpoint: the mark belongs to this
    /// request only. The level is dropped from the encoded body for the same reason, the request the
    /// caller holds still being the level they asked for.
    fn body(&self, request: &ChatRequest) -> Result<serde_json::Value, ChatError> {
        let mut body = match self.call.refusals.caching {
            false => request.marked_body(self.cache_ttl_asked()),
            true => serde_json::to_value(request),
        }
        .map_err(|e| ChatError::Encode(e.to_string()))?;
        if self.call.refusals.effort
            && let Some(fields) = body.as_object_mut()
        {
            fields.remove(protocol::EFFORT_FIELD);
        }
        if !self
            .gateway
            .as_ref()
            .is_some_and(|gateway| gateway.provider.takes_extra_content())
        {
            protocol::remove_extra_content(&mut body);
        }
        Ok(body)
    }

    /// What a refusal is remembered against: the service, and the name the model goes out under.
    fn refusal_key(&self, request: &ChatRequest) -> String {
        match self.gateway.as_ref() {
            Some(gateway) => learned_key(
                &gateway
                    .provider
                    .chat_completions_url_in(|name| std::env::var(name).ok())
                    .unwrap_or_default(),
                &gateway.model,
            ),
            None => learned_key(&self.config.chat_completions_url(), &request.model),
        }
    }

    /// The cache lifetimes a request asks for, for a gateway that has not refused a lifetime: the
    /// ones the settings make, which where they chose none is an hour on the tools and the system
    /// prompt and nothing on the conversation. Brave's own endpoint is asked for none.
    fn cache_ttl_asked(&self) -> CacheLifetimes {
        if self.gateway.is_none() || self.call.refusals.cache_ttl {
            CacheLifetimes::NONE
        } else {
            CacheLifetimes::for_setting(self.config.prompt_cache_ttl)
        }
    }

    /// The order a refusal of the body is answered in, in both loops.
    ///
    /// The lifetime first, ahead of the breakpoints that carry it: a service that reads a
    /// breakpoint and refuses a lifetime on it keeps its caching at its own default. Then the
    /// breakpoints. Then the level, the body having been refused without the breakpoints as well:
    /// either field is refused with the same status, so a request still carrying breakpoints gives
    /// up those first, and reading a breakpoint refusal as a refusal of the level would stop
    /// sending a level to a model that reads one.
    const CONCESSIONS: [Concession; 3] = [
        Concession::CacheTtl,
        Concession::Breakpoints,
        Concession::Effort,
    ];

    /// The request to send, addressed and authenticated for whichever service serves it.
    ///
    /// The one place either backend is branched on. Both speak the same protocol over the same
    /// egress path, so what a gateway changes is the host, the credential, and a body that may carry
    /// pass-through options; everything after this point is shared.
    ///
    /// The options are merged at the top level of the body and reach it as written. The program reads
    /// only the key names named here and the `id` of each `plugins` entry. They come from the
    /// settings file, which is the person's own configuration surface, so they are trusted exactly as
    /// far as a variable they exported would be. A key the request already set wins, because a
    /// configuration must not rewrite the model or the messages a turn built, and the keys in
    /// [`protocol::TOOL_KEYS`] are the request's whether or not the turn set them. The keys in
    /// [`protocol::RETRIEVAL_KEYS`] and the web-search entries of `plugins` are not merged either,
    /// since a service that retrieves puts pages into the context that the reply's label does not
    /// account for (`protocol::merged_option` decides it,
    /// [LABEL-8](../../../docs/specs/labels.md#LABEL-8)).
    ///
    /// The model is the exception, and the one field a gateway rewrites. A request may name it
    /// qualified by the provider id, which is how it says which service is meant and is a name that
    /// service does not know. Done here because this is the only place a gateway is branched on, so
    /// the qualified form cannot reach the wire by some path that forgot to strip it.
    fn prepare(&mut self, request: &ChatRequest) -> Result<Request, ChatError> {
        let encode = |value: &serde_json::Value| {
            serde_json::to_vec(value).map_err(|e| ChatError::Encode(e.to_string()))
        };

        let mut body = self.body(request)?;

        if let Some(gateway) = self.gateway.as_ref() {
            if let Some(object) = body.as_object_mut() {
                object.insert(
                    "model".to_string(),
                    serde_json::Value::String(gateway.model.clone()),
                );
            }
            if let (Some(object), Some(key)) = (
                body.as_object_mut(),
                self.cache_key
                    .as_ref()
                    .filter(|_| gateway.provider.set_cache_key),
            ) {
                object.insert(
                    "prompt_cache_key".to_string(),
                    serde_json::Value::String(key.clone()),
                );
                // OpenRouter's own field for grouping a session's requests, with the value of the
                // cache key and so from no other source (BACKEND-69).
                if gateway.provider.at_openrouter() {
                    object.insert(
                        "session_id".to_string(),
                        serde_json::Value::String(key.clone()),
                    );
                }
            }
            if let Some(options) = gateway
                .provider
                .model(&gateway.key)
                .and_then(|model| model.request_options(request.variant.as_deref()))
            {
                let merged: serde_json::Map<String, serde_json::Value> = options
                    .iter()
                    .filter_map(|(key, value)| {
                        protocol::merged_option(key, value).map(|value| (key.clone(), value))
                    })
                    .collect();
                merge_options(&mut body, &merged, &protocol::TOOL_KEYS);
            }
            let url = gateway
                .provider
                .chat_completions_url_in(|name| std::env::var(name).ok())
                .map_err(|_| ChatError::UnresolvedHost)?;
            let mut http = Request::post(url, encode(&body)?)
                .for_purpose(Purpose::Reply)
                .with_client_certificate()
                .header("content-type", "application/json");
            if let Some(gap) = gateway.provider.patience.idle_timeout {
                http = http.idle_within(gap);
            }
            if gateway.redirects_refused {
                http = http.refusing_redirects();
            }
            if let Some(token) = gateway.token.as_ref().map(Secret::expose) {
                let (name, value) = if gateway.access_token {
                    bravebot_config::provider::Provider::bearer_header(token)
                } else {
                    gateway.provider.credential_header_for(&gateway.key, token)
                };
                http = if gateway.redirects_refused {
                    http.socket_header(name, value)
                } else {
                    http.header(name, value)
                };
            }
            // After the credential, and never over it: a name this request already set is refused
            // where the block is read, because `Request::header` appends and a second copy of one
            // of these would be sent rather than replace the first.
            for (name, value) in &gateway.headers {
                http = http.header(name.clone(), value.expose());
            }
            return Ok(http);
        }

        let body = encode(&body)?;
        let (url, credential) = self.route()?;

        let http = Request::post(url, body.clone())
            .for_purpose(Purpose::Reply)
            .with_client_certificate()
            .header("content-type", "application/json");
        let http = match credential {
            // The premium host authorises on the key alone, so the request is not signed and the
            // key is the one `authorization` it carries. A redirect is answered with its status
            // and nothing is sent to the address it names, since a bearer key goes to the host it
            // was configured for and no other.
            Some(credential) => http.refusing_redirects().socket_header(
                "authorization",
                format!("Bearer {}", credential.key.expose()),
            ),
            None => {
                let headers = bravebot_signing::sign(
                    self.config.signing_key.expose(),
                    &self.config.key_id,
                    &body,
                );
                http.header("digest", &headers.digest)
                    .header("authorization", &headers.authorization)
            }
        };
        Ok(as_brave_bot(http))
    }

    /// Send a chat completion request.
    ///
    /// The reply is labelled untrusted-public: it is remote content we do not control,
    /// but carries no confidentiality of ours.
    pub fn complete<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
    ) -> Result<Completion, ChatError> {
        self.call.spent.begin_call();
        let key = self.refusal_key(request);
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

    /// One attempt at [`AichatClient::complete`].
    fn complete_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
    ) -> Result<Completion, ChatError> {
        let http = self.prepare(request)?;

        self.call.spent.sent();
        let response = self.egress.fetch(policy, http, Label::untrusted_public())?;

        // Decoding the transport envelope needs the raw bytes, so the kernel releases them
        // through the gate that exists for exactly that and hands the label back to be
        // reapplied to the extracted text below. The assistant's reply therefore stays
        // untrusted; only the envelope is treated as protocol.
        let label = response.body.label();
        let (bytes, label) = policy.decode_transport("chat", label).decode(response.body);

        let envelope: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| ChatError::Decode {
                detail: format!("{e} (received {} bytes)", bytes.len()),
            })?;
        // Usage belongs to the completed transport response, even if its tool calls are invalid.
        self.call.spent.record(reported_usage(&envelope));
        let parsed: ChatResponse =
            serde_json::from_slice(&bytes).map_err(|e| ChatError::Decode {
                detail: format!("{e} (received {} bytes)", bytes.len()),
            })?;

        let calls = parsed.tool_calls().to_vec();

        // A response requesting tools carries no text of its own, which is not an error.
        let content = match parsed.first_content() {
            Some(text) => text,
            None if !calls.is_empty() => String::new(),
            None => return Err(ChatError::NoContent),
        };

        let usage = parsed.usage();

        Ok(Completion {
            content: Labelled::new(content, label),
            model: parsed.model.unwrap_or_else(|| "unreported".to_string()),
            calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
        })
    }

    /// Send a chat completion request and read the reply as it arrives.
    ///
    /// Identical to [`AichatClient::complete`] in what it produces and in the gates it passes;
    /// `progress` is called as chunks land so a caller can show the reply arriving.
    ///
    /// What it receives is how much the model has written and the words written since the last
    /// call, still labelled. The words are untrusted model output and stay that way here: this
    /// crate mints nothing, and a caller that wants to read them needs a witness of its own,
    /// which the display gate is the only reasonable place to get. A caller with nowhere to draw
    /// them can ignore them and read the count.
    pub fn complete_streaming<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        mut progress: impl FnMut(Progress),
    ) -> Result<Completion, ChatError> {
        self.call.spent.begin_call();
        let request = request.clone().streamed();
        let key = self.refusal_key(&request);
        let plan = Plan {
            key: &key,
            order: &Self::CONCESSIONS,
        };
        drive(
            self,
            &request,
            plan,
            &mut progress,
            |client, progress, attempt| client.stream_once(policy, &request, attempt, progress),
            |progress, retry| {
                // Announced before the wait rather than after it, so the pause is explained
                // while it is happening. Reply content and progress start again from nothing;
                // completed costs remain in the call total.
                progress(Progress::announcing(retry));
            },
        )
    }

    /// One attempt at [`AichatClient::complete_streaming`].
    ///
    /// A failed attempt leaves nothing behind. The reply is reassembled from the frames of one
    /// stream, so a stream that stopped halfway cannot be continued by a second one: what it had
    /// written is dropped and the request is sent again whole.
    fn stream_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        attempt: u32,
        progress: &mut impl FnMut(Progress),
    ) -> Result<Completion, ChatError> {
        // A model on this machine may send nothing at all for minutes while it writes a tool call,
        // Ollama not even its headers, and this wait can be stopped at any moment of it.
        let http = self
            .prepare(request)?
            .header("accept", "text/event-stream")
            .patient_on_this_machine();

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
        let mut accumulated = StreamAccumulator::new();
        let mut reported = None;
        let mut malformed = false;
        // One envelope, arriving in frames, so it is authorised once rather than once a frame.
        let decoding = policy.decode_transport("chat stream", Label::untrusted_public());

        loop {
            let piece = match arriving.next(&self.call.pace) {
                Arrived::Piece(piece) => piece,
                Arrived::Ended { .. } => break,
                Arrived::StoppedPartWay(cause) => return Err(stopped_part_way(cause)),
                Arrived::Failed(e) => return Err(e.into()),
                Arrived::Cancelled => return Err(ChatError::Cancelled),
            };

            // The SSE envelope is transport structure, like the JSON envelope in `complete`: the
            // bytes are taken out to find where events begin and end, and the reply that comes out
            // is relabelled with exactly the label it arrived under.
            let (bytes, _) = decoding.decode(piece);

            // Where the reply stood before this chunk was folded in, so what the chunk added can
            // be handed on without sending the whole reply again on every frame of a long one.
            let written_before = accumulated.content().len();

            for payload in decoder.push(&bytes) {
                if payload == STREAM_DONE {
                    accumulated.mark_ended();
                    continue;
                }
                // Ignore non-JSON keepalives. Decode protocol metadata separately so a malformed
                // tool call cannot discard usage or a completion marker in the same frame.
                let Ok(envelope) = serde_json::from_str::<serde_json::Value>(&payload) else {
                    if payload.trim_start().starts_with(['{', '[']) {
                        malformed = true;
                    }
                    continue;
                };
                reported = reported_usage(&envelope).or(reported);
                let ended = envelope
                    .get("choices")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|choices| {
                        choices.iter().any(|choice| {
                            choice
                                .get("finish_reason")
                                .and_then(serde_json::Value::as_str)
                                .is_some()
                        })
                    });
                let Ok(chunk) = serde_json::from_str::<ChatChunk>(&payload) else {
                    malformed = true;
                    if ended {
                        accumulated.mark_ended();
                    }
                    continue;
                };
                accumulated.push(chunk);
            }

            // Protocol completion establishes usage even if the server keeps the socket open.
            if accumulated.ended() {
                self.call.spent.record(reported);
            }

            let thinking = accumulated.take_thinking();
            progress(Progress {
                written: Labelled::new(&accumulated.content()[written_before..], label),
                output_tokens: reported.map_or_else(
                    || accumulated.output_tokens(),
                    |usage| usage.completion_tokens,
                ),
                calling: accumulated.calling().map(|name| Labelled::new(name, label)),
                thinking: Labelled::new(&thinking, label),
                counted_by_server: reported.is_some(),
                prose: Progress::has_prose(accumulated.content()),
                ..Progress::quiet(attempt)
            });
        }

        // Checked before the reply is taken apart, because the question is about the stream and
        // not about what it managed to carry. A server that hangs up mid-reply leaves the same
        // end of input as one that finished, so without this a cut-off answer was returned as a
        // whole one: the tool call the model was in the middle of writing simply vanished, and
        // the turn ended on what looked like a considered reply.
        if !accumulated.ended() {
            return Err(ChatError::Incomplete);
        }

        let (content, model, calls, usage) = accumulated.finish();
        let usage = reported.unwrap_or(usage);
        self.call.spent.record(reported);
        if malformed {
            return Err(ChatError::Decode {
                detail: "the completed stream contained a malformed response frame".to_string(),
            });
        }

        if content.is_empty() && calls.is_empty() {
            return Err(ChatError::NoContent);
        }

        Ok(Completion {
            content: Labelled::new(content, label),
            model: model.unwrap_or_else(|| "unreported".to_string()),
            calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
        })
    }
}

/// Validate usage without decoding assistant content or tool calls.
///
/// A prompt count that is present must be an unsigned integer. One that is absent is accepted
/// only where DeepSeek's hit and miss counts are both unsigned integers whose sum fits, which is
/// what [`protocol::Usage`] rebuilds the total from (BACKEND-31).
fn reported_usage(envelope: &serde_json::Value) -> Option<protocol::Usage> {
    let value = envelope.get("usage")?;
    match value.get("prompt_tokens") {
        Some(prompt) => {
            prompt.as_u64()?;
        }
        None => {
            let hit = value.get("prompt_cache_hit_tokens")?.as_u64()?;
            let miss = value.get("prompt_cache_miss_tokens")?.as_u64()?;
            hit.checked_add(miss)?;
        }
    }
    value.get("completion_tokens")?.as_u64()?;
    serde_json::from_value(value.clone()).ok()
}

/// How far a streamed reply has got.
///
/// The words are borrowed from the reply being assembled and carry the label the stream arrived
/// under, so nothing here is a copy and nothing here is readable without a witness. A caller with
/// a screen has one; a caller without a screen never mints it and never sees the text.
/// Neither `Copy` nor comparable, because the labelled words are neither. That is the point:
/// a value that cannot be compared cannot be branched on by accident.
#[derive(Debug, Clone)]
pub struct Progress<'a> {
    /// What the model wrote since the last report, still labelled.
    ///
    /// The part rather than the whole, so drawing a reply as it arrives costs what the reply
    /// costs rather than the square of it.
    pub written: Labelled<&'a str>,
    /// Output tokens so far: the server's own figure once it has given one, and until then a count
    /// of the chunks that carried text or a piece of a tool argument.
    pub output_tokens: u64,
    /// The tool call the model is writing, named as the model named it, once the reply has begun
    /// one.
    ///
    /// The last call the reply began, under the label its words carry, from the moment its name
    /// arrives until the reply ends. A service may hold an argument back until it is whole, and
    /// then this is the only sign of what the model is doing through a silence that can last
    /// minutes.
    pub calling: Option<Labelled<&'a str>>,
    /// What the model thought since the last report, still labelled, for a service that sends its
    /// thinking as it goes (BACKEND-46, BACKEND-59).
    ///
    /// Carried for a screen and read by nothing else: it is not part of the reply, is never
    /// recorded, and never reaches a later request. Empty from a service that sends none.
    pub thinking: Labelled<&'a str>,
    /// Whether that figure is the server's rather than an estimate.
    ///
    /// Worth knowing at the point of display: an estimate presented as a billed figure would be
    /// the kind of number that looks like data and is not.
    pub counted_by_server: bool,
    /// Whether a text event has delivered anything in this attempt, as opposed to thinking or a
    /// call.
    ///
    /// A fact about which kind of event the stream has delivered, like [`Progress::calling`] and
    /// [`Progress::attempt`], worked out where the stream is decoded and handed on as a bare flag.
    /// Nothing about what the text says goes into it, not even whether it is blank. The turn reads
    /// it to tell a reply still being thought out, which a line typed meanwhile may cut short,
    /// from one a person is already reading (INPUT-10).
    pub prose: bool,
    /// Which attempt this is, counting from one.
    ///
    /// Above one, an earlier attempt failed in transit and this one restarted the reply. The
    /// count goes back to zero with it, so a display that only ever saw the number climb would
    /// otherwise show it falling for no stated reason.
    pub attempt: u32,
    /// When the next attempt will be sent, on the report that announces the wait before it and
    /// on no other.
    ///
    /// Numbers the driver worked out from a count and a timer. A display that has this knows how
    /// long to say the request will be quiet, which it cannot tell from the attempt number alone.
    pub retry: Option<call::Retry>,
}

impl Progress<'_> {
    /// A report of attempt `attempt` that has said nothing yet: no words, no thinking, no call, no
    /// tokens and no wait. A client sets what its stream has delivered and takes the rest from
    /// here.
    pub fn quiet(attempt: u32) -> Progress<'static> {
        Progress {
            written: Labelled::new("", Label::untrusted_public()),
            output_tokens: 0,
            calling: None,
            thinking: Labelled::new("", Label::untrusted_public()),
            counted_by_server: false,
            prose: false,
            attempt,
            retry: None,
        }
    }

    /// The report that announces `retry`, before the pause it names.
    ///
    /// Nothing of the reply so far is in it, since the attempt that failed is thrown away, and its
    /// `prose` is false because the request that follows has said nothing. A line typed meanwhile
    /// may therefore end the wait (INPUT-10).
    pub fn announcing(retry: call::Retry) -> Progress<'static> {
        Progress {
            retry: Some(retry),
            ..Progress::quiet(retry.attempt)
        }
    }

    /// Whether `text`, the reply written so far, is anything at all, for a client to state in the
    /// report it makes of that reply. Only whether a text event has delivered something is asked:
    /// the text is not read.
    pub fn has_prose(text: &str) -> bool {
        !text.is_empty()
    }
}

/// How many times one request is sent before its failure is the caller's, where the provider's block
/// states no retry count.
///
/// Three because the failures this covers are a connection that died while nobody was looking and
/// a service that answered with a status meaning not now, and a machine coming back from sleep
/// needs a moment before its network works. A rate limit that carries no wait has
/// [`RATE_LIMIT_ATTEMPTS`] instead.
pub const ATTEMPTS: u32 = 3;

/// How long to wait after the first failure. Doubled for each attempt after that.
const BACKOFF: Duration = Duration::from_secs(1);

/// How many times one request is sent before a rate limit that carries no wait is the caller's,
/// where the provider's block states no retry count.
///
/// Six requests, so five waits. With [`BACKOFF`] as the base the waits are 8, 16, 32, 64 and 120
/// seconds ([`rate_limit_backoff`]), 240 seconds in all, which outlasts a limit that lifts within
/// a minute and stops short of holding a turn for longer than a person would wait unprompted.
pub const RATE_LIMIT_ATTEMPTS: u32 = 6;

/// How many times longer than the doubling from [`BACKOFF`] the first wait after a rate limit that
/// carries no wait is. A limit is a count of requests per window, so sending again within a second
/// or two is asking inside the window that refused the request.
const RATE_LIMIT_FIRST_WAIT_FACTOR: u32 = 8;

/// The longest pause taken on a service's say-so before sending a request again.
///
/// A wait the service asks for beyond this is not waited out: the request fails at once and the
/// failure says how long the service asked for, so the person decides when to ask again rather
/// than a turn sitting unattended for minutes. Lower than `bravebot_net::LONGEST_RETRY_AFTER`,
/// which only bounds the figure the network layer will carry.
pub const LONGEST_WAIT: Duration = Duration::from_secs(120);

/// The longest pause the client chooses between two attempts, which the doubling from [`BACKOFF`]
/// stays at once it reaches it.
///
/// Half of [`LONGEST_WAIT`], so a pause the client chose is never longer than one it would sit
/// through for a service. A wait a service asks for is not held to it.
pub const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// The slowest a reply is taken to be written, in tokens a second.
///
/// Well under half the slowest rate measured on Bedrock, 69 tokens a second on Claude Opus 5.5, so
/// a reply running to its ceiling on a slow day still finishes inside the bound.
const SLOWEST_WRITING: u64 = 25;

/// How long a reply may take to begin, reading the prompt, before the first token of it.
const BEFORE_WRITING: Duration = Duration::from_secs(120);

/// How long a reply that may run to `ceiling` tokens is given.
///
/// For a service whose requests state a ceiling, which is what says how long a reply can run.
/// Never less than the bound the egress layer puts on a reply of unstated length, which stays the
/// figure for a short reply.
pub fn reply_bound(ceiling: u64) -> Duration {
    (BEFORE_WRITING + Duration::from_secs(ceiling.div_ceil(SLOWEST_WRITING)))
        .max(bravebot_net::Timeouts::default().reply)
}

/// Merge a model's request options into `body` at the top level.
///
/// Each option whose key is not in `owned` and which the body does not already hold is inserted. A
/// key the body holds keeps its value. A body that is not an object is left as it is. Only the
/// option keys and whether the body holds a key are read; no message content is.
pub(crate) fn merge_options(
    body: &mut serde_json::Value,
    options: &serde_json::Map<String, serde_json::Value>,
    owned: &[&str],
) {
    let Some(object) = body.as_object_mut() else {
        return;
    };
    for (key, value) in options {
        if !owned.contains(&key.as_str()) {
            object.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
}

/// Merge a model's request options into `body`, one level down for an object both hold.
///
/// Each option whose key is not in `owned` is inserted where the body lacks the key. Where the body
/// and the option both hold an object at the key, each entry of the option's object that the body's
/// object lacks is added to it. Any other key the body holds keeps its value. A body that is not an
/// object is left as it is. Only the option keys and whether the body holds an object at a key are
/// read; no message content is.
pub(crate) fn merge_options_one_level_down(
    body: &mut serde_json::Value,
    options: &serde_json::Map<String, serde_json::Value>,
    owned: &[&str],
) {
    use serde_json::Value;

    let Some(object) = body.as_object_mut() else {
        return;
    };
    for (key, value) in options {
        if owned.contains(&key.as_str()) {
            continue;
        }
        match (object.get_mut(key), value) {
            (Some(Value::Object(built)), Value::Object(added)) => {
                for (name, setting) in added {
                    built.entry(name.clone()).or_insert_with(|| setting.clone());
                }
            }
            (Some(_), _) => {}
            (None, _) => {
                object.insert(key.clone(), value.clone());
            }
        }
    }
}

/// How long [`addressed`] waits for a reply, and whether it reads it as it arrives: a stream's
/// headers come at once and the model writes after them, where a reply asked for whole is
/// written before any of it is sent.
pub(crate) enum ReplyWithin {
    Whole(Duration),
    Streamed(Duration),
}

impl ReplyWithin {
    fn apply(self, http: Request) -> Request {
        match self {
            Self::Whole(bound) => http.reply_within(bound),
            Self::Streamed(bound) => http.stream_within(bound),
        }
    }
}

/// A model request to `url` carrying `body`, addressed, authenticated and bounded.
///
/// The one place the Anthropic, generateContent and Ollama clients attach the service's fixed
/// headers, the key the entry names (`token`), the headers the block's `options.headers` asked for
/// and the bound on the reply, so a change to any of them is made once.
///
/// `key` is the block's own key for the model this request is for, read for
/// [`Provider::protocol_for`](bravebot_config::provider::Provider::protocol_for) so the headers
/// attached are the ones that model's own protocol fixes where its `npm` moved it to another one
/// than the entry's.
pub(crate) fn addressed(
    url: String,
    body: Vec<u8>,
    provider: &bravebot_config::provider::Provider,
    key: &str,
    token: Option<&Secret>,
    headers: &[(String, Secret)],
    within: ReplyWithin,
) -> Request {
    let mut http = Request::post(url, body)
        .for_purpose(Purpose::Reply)
        .with_client_certificate()
        .header("content-type", "application/json");
    for (name, value) in
        bravebot_config::provider::Provider::fixed_headers_for(provider.protocol_for(key))
    {
        http = http.header(*name, *value);
    }
    if let Some(token) = token.map(Secret::expose) {
        // Attached to the socket the request was addressed to and to no other, so a hop to
        // another host does not carry the key along. `authorization` gets that from the egress
        // layer, which does not know this header is a credential.
        let (name, value) = provider.credential_header_for(key, token);
        http = http.socket_header(name, value);
    }
    // After the credential, and never over it: a name this request already set is refused
    // where the block is read, because `Request::header` appends and a second copy of one of
    // these would be sent rather than replace the first.
    for (name, value) in headers {
        http = http.header(name.clone(), value.expose());
    }
    let mut http = within.apply(http);
    if let Some(gap) = provider.patience.idle_timeout {
        http = http.idle_within(gap);
    }
    http
}

/// How often a reply that has not started arriving looks up to see whether it should stop.
///
/// The same interval the rest of the system waits on for the same question, and short enough that
/// a person cannot tell it from at once.
const WAKE: Duration = Duration::from_millis(50);

/// Read a streamed body on a thread of its own and hand each piece on as it arrives, unopened.
///
/// A read blocks for as long as the other end is quiet and cannot be interrupted, and the longest
/// quiet in a turn is the one before the model's first word: a model thinking is a socket with
/// nothing on it. Checked between chunks and no closer, a stop pressed then could not be noticed
/// until the model started writing, which is the moment somebody is most likely to have pressed
/// it. So the read runs where the caller can walk away from it.
///
/// Nothing on the thread holds a policy, a workspace or a tool. It moves each result from
/// [`bravebot_net::Streamed::next_chunk`] into the channel without opening a piece or touching its
/// label, and the caller decodes what it receives. A request walked away from leaves a socket to be
/// dropped when the server finishes or the connection times out, and nothing else.
///
/// The channel holds at most 16 pieces, so a server faster than the decoder cannot pile a whole
/// reply into it. The decoder has never been the slow end, so the bound is small. The thread stops
/// when the body ends, when a read fails, or when the [`Arriving`] it returns is dropped.
pub fn read_in_background(stream: bravebot_net::Streamed<'static>) -> Arriving {
    const CHUNKS_AHEAD: usize = 16;

    let (chunks, arriving) = std::sync::mpsc::sync_channel(CHUNKS_AHEAD);
    let cut = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cut_by_the_cap = std::sync::Arc::clone(&cut);
    std::thread::spawn(move || {
        let mut stream = stream;
        loop {
            match stream.next_chunk() {
                // A send that fails means the receiver is gone, which means the caller
                // stopped: there is nobody left to read for.
                Ok(Some(piece)) => {
                    if chunks.send(Ok(Some(piece))).is_err() {
                        return;
                    }
                }
                end => {
                    // Recorded before the end is sent, so a caller that has received the end
                    // reads the answer to whether the cap cut the body.
                    cut_by_the_cap.store(stream.truncated(), std::sync::atomic::Ordering::SeqCst);
                    let _ = chunks.send(end);
                    return;
                }
            }
        }
    });
    Arriving {
        receiver: arriving,
        began: false,
        cut,
    }
}

/// What [`Arriving::next`] found on a streamed body.
pub enum Arrived {
    /// A piece of the body, unopened and under the label it arrived with.
    Piece(Labelled<Vec<u8>>),
    /// The body ended, or the reader is gone without saying so.
    ///
    /// `cut` is whether the cap on the body stopped it before the server did, which a reader that
    /// is gone without saying so reports as `false`.
    Ended { cut: bool },
    /// A read failed after some of the body had arrived, and which part of the request the
    /// transport said it ended, where it named one.
    StoppedPartWay(Option<bravebot_net::TransportCause>),
    /// A read failed before any of the body arrived, or failed with something other than a
    /// transport error.
    Failed(EgressError),
    /// The turn was stopped.
    Cancelled,
}

/// A streamed body being read by [`read_in_background`], taken a piece at a time with
/// [`Arriving::next`].
pub struct Arriving {
    receiver: std::sync::mpsc::Receiver<Result<Option<Labelled<Vec<u8>>>, EgressError>>,
    /// Whether any of the body has arrived, which is a fact about the connection and not about
    /// what the body said.
    began: bool,
    /// Whether the cap on the body cut it, set by the reading thread before it sends the end.
    cut: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Arriving {
    /// Wait for the next piece of the body, looking up every [`WAKE`] to see whether `pace` says
    /// the turn was stopped.
    ///
    /// A piece is handed on unopened: this neither decodes it nor reads its label.
    pub fn next(&mut self, pace: &Pace) -> Arrived {
        loop {
            match self.receiver.recv_timeout(WAKE) {
                Ok(Ok(Some(piece))) => {
                    self.began = true;
                    // A stream is read and nothing else, so there is nothing part written to
                    // leave behind by stopping here, and the caller is throwing the reply away
                    // regardless.
                    if pace.cancelled() {
                        return Arrived::Cancelled;
                    }
                    return Arrived::Piece(piece);
                }
                Ok(Ok(None)) => {
                    return Arrived::Ended {
                        cut: self.cut.load(std::sync::atomic::Ordering::SeqCst),
                    };
                }
                // A read that fails once the reply has begun is the reply stopping, whatever the
                // socket reported: the request got through and part of the answer is here.
                // Reported as a connection failure, the turn said so to a person whose model had
                // been writing for minutes.
                Ok(Err(EgressError::Transport { cause, .. })) if self.began => {
                    return Arrived::StoppedPartWay(cause);
                }
                // A reply cut at its deadline among them: asked for again, it runs as long.
                Ok(Err(error)) => return Arrived::Failed(error),
                // Nothing has arrived yet, which is the whole point of waiting with a limit: it is
                // the only chance to look at anything while a reply is still being waited for.
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if pace.cancelled() {
                        return Arrived::Cancelled;
                    }
                }
                // The reader is gone without having said the body ended, which is the silence a
                // connection that died leaves, and the caller answers it as one.
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Arrived::Ended { cut: false };
                }
            }
        }
    }
}

/// What a streamed reply that began and then failed to arrive is reported as: one that went quiet
/// past the gap where the transport said so, and one that stopped otherwise.
///
/// Chosen from the cause the network layer took from the kind of error the transport raised, and
/// never from its text. A stream from this machine that asked to be waited on is held to no gap
/// ([NET-10](../../../docs/specs/network-egress.md#NET-10)), so its transport never raises the
/// gap's error and it is never reported as having gone quiet past one.
pub fn stopped_part_way(cause: Option<bravebot_net::TransportCause>) -> ChatError {
    match cause {
        Some(bravebot_net::TransportCause::IdleGap) => ChatError::WentQuiet,
        Some(bravebot_net::TransportCause::Connection | bravebot_net::TransportCause::Begin)
        | None => ChatError::Incomplete,
    }
}

impl Driven for AichatClient<'_> {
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

    /// What the model is remembered to refuse, with the breakpoints given up from the start where
    /// the service is one that takes none ([`bravebot_config::provider::Provider::takes_cache_markers`]).
    ///
    /// They are recorded as given up as well as left out of the body, so a refusal of a request
    /// that carried no breakpoints is not read as a refusal of them: [`call::drive`] would send the
    /// same body again before it blamed the level.
    fn recall(&self, key: &str) -> Refusals {
        let found = remembered(key);
        Refusals {
            caching: found.caching
                || self
                    .gateway
                    .as_ref()
                    .is_some_and(|gateway| !gateway.provider.takes_cache_markers()),
            ..found
        }
    }

    /// Only a refusal of the body is answered by giving something up, and only where the request
    /// carried what would be given up, so a service that answers this status for its own reasons
    /// cannot make a retry loop out of it. The lifetime is only in question while breakpoints are
    /// sent and one of those the request carries states a lifetime, the breakpoints being what
    /// carries it.
    fn refused(&self, request: &ChatRequest, concession: Concession, error: &ChatError) -> bool {
        refuses_the_body(error)
            && match concession {
                Concession::CacheTtl => {
                    !self.call.refusals.caching && request.states_a_lifetime(self.cache_ttl_asked())
                }
                Concession::Breakpoints => true,
                Concession::Effort => request.effort.is_some(),
                Concession::Ceiling
                | Concession::ArgumentsAsWritten
                | Concession::ThinkingShown => false,
            }
    }

    fn asks_again(&self, attempt: u32, error: &ChatError) -> bool {
        worth_another_attempt(self.patience(), attempt, error)
    }

    fn retry_window(&self) -> Option<Duration> {
        self.patience().retry_window()
    }

    fn of_the_connection(error: &ChatError) -> bool {
        failed_connection(error)
    }

    fn pause(&self, failures: u32, error: &ChatError) -> Duration {
        pause_before_retry(self.call.pace.backoff, failures, error)
    }
}

/// Whether `error` is the connection failing, or a status that means not now, that a second attempt
/// is worth: a failure of the transport, not of a reply that began.
fn failed_connection(error: &ChatError) -> bool {
    matches!(error, ChatError::Egress(e) if retryable_within_ceiling(e))
}

/// Whether a failed attempt should be repeated, when `allowed` requests may be sent in all.
///
/// Only transport failures qualify, and only from the layer that knows what happened to the
/// connection. A reply that arrived and would not decode is not a connection problem, and
/// asking for it again would produce the same thing.
fn worth_another_attempt(patience: Patience, attempt: u32, error: &ChatError) -> bool {
    let rate_limited = matches!(error, ChatError::Egress(e) if rate_limit_without_wait(e));
    if attempt >= attempts_allowed(patience, rate_limited) {
        return false;
    }
    match error {
        ChatError::Egress(e) => retryable_within_ceiling(e),
        // A reply that stopped early is a request that did not complete, whatever the socket
        // thought. Sending it again is the same remedy, and the partial is thrown away for the
        // same reason: half a reply cannot be continued by a second stream.
        ChatError::Incomplete | ChatError::WentQuiet => true,
        _ => false,
    }
}

/// The pause after `failures` failed attempts: `base` doubled for each failure after the first, and
/// never more than [`LONGEST_PAUSE`].
///
/// Saturating, so a window of an hour of failures cannot overflow the doubling.
pub fn backoff(base: Duration, failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(31);
    base.saturating_mul(1 << doublings).min(LONGEST_PAUSE)
}

/// Whether a failed attempt should be repeated, for a client that also reads a failure the service
/// reports part way through a reply.
///
/// What [`worth_another_attempt`] asks, and a reported failure that a second attempt could get
/// past.
fn worth_another_attempt_or_report(patience: Patience, attempt: u32, error: &ChatError) -> bool {
    worth_another_attempt(patience, attempt, error)
        || (attempt < attempts_allowed(patience, false)
            && matches!(error, ChatError::Reported { failure } if failure.is_transient()))
}

/// The wait a service asked for with a 429, or none. Another status keeps the doubling whatever
/// header it carried: the header is read as a rate limit's only.
pub fn asked_wait(error: &EgressError) -> Duration {
    match error {
        EgressError::Status {
            status: 429,
            retry_after: Some(asked),
            ..
        } => *asked,
        _ => Duration::ZERO,
    }
}

/// Whether a failure of the transport is sent again: it is transient, and the service did not ask
/// for a wait longer than [`LONGEST_WAIT`].
///
/// One rule for the ceiling, so this client and the Bedrock client cannot disagree about when a
/// rate limit is waited out and when it ends the call at once. A wait of exactly the ceiling is
/// taken.
pub fn retryable_within_ceiling(error: &EgressError) -> bool {
    error.is_transient() && asked_wait(error) <= LONGEST_WAIT
}

/// Whether `error` is a rate limit that carries no wait: a 429 with no `Retry-After`, one that did
/// not parse, or one that asked for none. Decided from the status and the parsed figure alone.
pub fn rate_limit_without_wait(error: &EgressError) -> bool {
    matches!(error, EgressError::Status { status: 429, .. }) && asked_wait(error).is_zero()
}

/// How many requests are sent for one call before a failure is the caller's.
///
/// What the block stated, plus the first request, where it stated a count. Otherwise
/// [`RATE_LIMIT_ATTEMPTS`] where `rate_limited` says the failure is a rate limit that carries no
/// wait ([`rate_limit_without_wait`]), and [`ATTEMPTS`] for every other failure. A stated count
/// replaces either default, so `maxRetries: 0` sends once and the cap on the count holds for a rate
/// limit as for any failure.
pub fn attempts_allowed(patience: Patience, rate_limited: bool) -> u32 {
    patience.attempts(if rate_limited {
        RATE_LIMIT_ATTEMPTS
    } else {
        ATTEMPTS
    })
}

/// The pause before sending again after `failures` rate limits that carried no wait: eight times
/// the doubling from `base`, at most [`LONGEST_WAIT`].
///
/// The base is the one the client was given, so a test that shortens it shortens this schedule in
/// proportion. Saturating, so a large count of failures stays at the ceiling.
pub fn rate_limit_backoff(base: Duration, failures: u32) -> Duration {
    base.saturating_mul(RATE_LIMIT_FIRST_WAIT_FACTOR)
        .saturating_mul(2u32.saturating_pow(failures.saturating_sub(1)))
        .min(LONGEST_WAIT)
}

/// The pause before sending again after `failures` failures of the transport: what the service
/// asked for where it said, the rate limit schedule for a 429 that said nothing, and the doubling
/// otherwise. Never less than the doubling, so a `Retry-After: 0` sends the next request after the
/// pause it would have had anyway rather than at once.
pub fn pause_after_failure(base: Duration, failures: u32, error: &EgressError) -> Duration {
    if rate_limit_without_wait(error) {
        return rate_limit_backoff(base, failures).max(backoff(base, failures));
    }
    asked_wait(error).max(backoff(base, failures))
}

fn pause_before_retry(base: Duration, failures: u32, error: &ChatError) -> Duration {
    match error {
        ChatError::Egress(e) => pause_after_failure(base, failures, e),
        _ => backoff(base, failures),
    }
}

/// Writes the decision to send again to the diagnostic log: which attempt, and the wait before it.
fn log_retry(attempt: u32, wait: Duration) {
    bravebot_diag::info(
        "aichat.retry",
        &[
            ("attempt", bravebot_diag::Field::num(attempt)),
            ("backoff_ms", bravebot_diag::Field::num(wait.as_millis())),
        ],
    );
}

/// Statuses a service uses to say the body is not one it will take.
///
/// A refusal of the request as written, rather than of the credential, the model, or the rate. The
/// same statuses cover a prompt too long for the model, which is why nothing is concluded from one
/// until the request has been sent again without the breakpoints.
const REFUSED_BODY_STATUSES: [u16; 2] = [400, 422];

fn refuses_the_body(error: &ChatError) -> bool {
    matches!(
        error,
        ChatError::Egress(EgressError::Status { status, .. })
            if REFUSED_BODY_STATUSES.contains(status)
    )
}

/// What a service has refused to be asked for, for one of the models it serves.
///
/// Nothing a service declares: what it answered a request with. Every field is a concession nobody
/// asked for, so a refusal costs the concession rather than the turn. One value is kept by every
/// client that learns refusals, and [`call::drive`] loads, changes and settles it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refusals {
    /// It will not take a request that marks a prefix to cache.
    pub caching: bool,
    /// It will not take a request that says how long to keep the cache.
    pub cache_ttl: bool,
    /// It will not take a request that names how hard to think.
    pub effort: bool,
    /// It will not take a request that asks for a tool's arguments as they are written.
    ///
    /// Learned by the Messages client alone, the one service here that is asked for them in the
    /// request.
    pub arguments_as_written: bool,
    /// It will not take the ceiling a request states where nobody stated one.
    ///
    /// Learned by the Messages client alone, the one service here whose every request states one.
    pub ceiling: bool,
    /// It will not take a streamed request that asks to show thinking as it happens.
    ///
    /// Learned by the Bedrock client alone. A model that does not take adaptive thinking, such as
    /// Claude Haiku 4.5, refuses the ask. The one field an earlier process may have found out: the
    /// agent keeps it for later sessions ([BACKEND-63](../../../docs/specs/backends.md#BACKEND-63)).
    pub thinking_shown: bool,
}

/// What each service-and-model pair has refused.
///
/// Process-wide, because a client is built per request and would otherwise re-learn the same
/// refusal for every turn, which is the round trip this is here to spend once. Forgotten when the
/// process ends, which is also when a service that has since started reading one of these fields
/// gets asked again.
fn learned() -> &'static std::sync::Mutex<std::collections::HashMap<String, Refusals>> {
    static LEARNED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Refusals>>,
    > = std::sync::OnceLock::new();
    LEARNED.get_or_init(Default::default)
}

/// What a refusal is remembered against: the service, and the name the model goes out under.
///
/// The service as well as the model, because a model id is only unique within one of them. Two
/// gateways can serve the same id, and one gateway refusing would otherwise stop the asking
/// everywhere, Brave's endpoint included. Both of Brave's hosts answer to the base host here,
/// being one deployment rather than two services.
fn learned_key(service: &str, model: &str) -> String {
    format!("{service}\n{model}")
}

fn remembered(key: &str) -> Refusals {
    learned()
        .lock()
        .ok()
        .and_then(|learned| learned.get(key).copied())
        .unwrap_or_default()
}

fn remember(key: &str, refusals: Refusals) {
    if let Ok(mut learned) = learned().lock() {
        learned.insert(key.to_string(), refusals);
    }
}

/// What this service has refused for this model, in the name the model goes out under.
pub fn refusals(service: &str, model: &str) -> Refusals {
    remembered(&learned_key(service, model))
}

/// Whether a level sent to this model at this service is read, as far as anything here knows.
///
/// True until the service has refused one, because a settings block names its models and never
/// their parameters: a refusal is the only answer such a service gives, and reporting a level as
/// unread before there is one would report a charge as off on a model that reads it.
pub fn reads_effort(service: &str, model: &str) -> bool {
    !refusals(service, model).effort
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::expect_used,
        reason = "a fixture that does not parse is a broken test, and the message names the fixture"
    )]
    use super::*;
    use bravebot_config::DEFAULT_MODEL;
    use protocol::Message;

    /// The sentence for a reply the ceiling stopped, byte for byte, in each of its four forms.
    /// Written once, as `Display for CutOff`, and used by every error that carries one.
    #[test]
    fn a_reply_the_ceiling_stopped_is_described_in_one_sentence_per_state() {
        let cut = |call: Option<OpenCall>, thought: bool| CutOff {
            ceiling: 32_000,
            call,
            thought,
        };
        let call = |tool: Option<&str>| {
            Some(OpenCall {
                tool: tool.map(str::to_string),
                arguments: 10,
            })
        };
        let tail = ". Raise it with BRAVEBOT_OUTPUT_BUDGET, or ask for less in one turn";
        let cases = [
            (
                cut(call(Some("write_file")), true),
                "the model reached its output limit of 32000 tokens while writing a call to write_file, so the call was not made",
            ),
            (
                cut(call(None), false),
                "the model reached its output limit of 32000 tokens while writing a tool call, so the call was not made",
            ),
            (
                cut(None, true),
                "the model reached its output limit of 32000 tokens while thinking, and wrote nothing",
            ),
            (
                cut(None, false),
                "the model reached its output limit of 32000 tokens before writing anything",
            ),
        ];
        for (cut_off, head) in cases {
            let want = format!("{head}{tail}");
            assert_eq!(cut_off.to_string(), want);
            assert_eq!(ChatError::TooLong(cut_off.clone()).to_string(), want);
        }
    }

    /// BACKEND-80: a whole-value `{env:NAME}` host that does not resolve is refused before a
    /// request is built. `prepare` returns `UnresolvedHost` and no `Request`, so an empty URL is
    /// never handed to the transport.
    #[test]
    fn an_unresolved_host_is_not_a_request() {
        let root: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"provider": {"gw": {"options": {"baseURL": "{env:GATEWAY_HOST_UNSET}"}}}}"#,
        )
        .expect("json");
        let provider = bravebot_config::provider::Provider::all(&root).remove(0);
        let config = config();
        let egress = Egress::new();
        let mut client =
            AichatClient::new(&config, &egress).for_gateway(&provider, "a-model", None);
        let error = client
            .prepare(&protocol::ChatRequest::new("a-model", vec![]))
            .expect_err("an unset host is a request");
        assert!(matches!(error, ChatError::UnresolvedHost), "{error}");
    }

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

    fn provider(models: &str) -> bravebot_config::provider::Provider {
        provider_block(&format!(
            r#"{{"provider": {{"openrouter": {{
                "options": {{"baseURL": "https://openrouter.example.invalid/api/v1"}},
                "models": {models}
            }}}}}}"#
        ))
    }

    /// The one provider a whole settings block configures, for a test that varies more than the
    /// models.
    fn provider_block(text: &str) -> bravebot_config::provider::Provider {
        let serde_json::Value::Object(root) = serde_json::from_str(text).expect("json") else {
            panic!("not an object");
        };
        bravebot_config::provider::Provider::all(&root)
            .pop()
            .expect("one provider")
    }

    fn request(model: &str) -> ChatRequest {
        ChatRequest::new(model, vec![Message::user("hello")])
    }

    fn body(http: &Request) -> serde_json::Value {
        serde_json::from_slice(http.body.as_ref().expect("a body")).expect("json")
    }

    fn header<'a>(http: &'a Request, name: &str) -> Option<&'a str> {
        http.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    /// CHATGPT-8: each failure of a ChatGPT account has a name of its own, from a closed set, which
    /// is what the desktop is sent so it can word the failure. A name two failures shared would
    /// give them one sentence, and a usage limit would read as an account that may not be used.
    #[test]
    fn each_account_failure_has_a_fixed_name_of_its_own() {
        let names = [
            (AccountFailure::NotSignedIn, "not-signed-in"),
            (AccountFailure::Ended, "ended"),
            (AccountFailure::Refused, "token-refused"),
            (AccountFailure::Unusable, "unusable"),
            (
                AccountFailure::Named {
                    refusal: responses::protocol::Refusal::UsageLimit,
                    status: Some(429),
                    retry_after: Some(Duration::from_secs(600)),
                },
                "usage-limit",
            ),
            (
                AccountFailure::Named {
                    refusal: responses::protocol::Refusal::NotPermitted,
                    status: None,
                    retry_after: None,
                },
                "not-permitted",
            ),
            (AccountFailure::ModelNotOffered, "model-not-offered"),
            (
                AccountFailure::Renewal(RenewalFailure::Refused),
                "renewal-refused",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::RateLimited),
                "renewal-rate-limited",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Unavailable),
                "renewal-unavailable",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Incomplete),
                "renewal-incomplete",
            ),
            (
                AccountFailure::Renewal(RenewalFailure::Transport),
                "renewal-transport",
            ),
        ];
        for (failure, name) in names {
            assert_eq!(failure.name(), name, "{failure:?}");
        }
        let mut distinct: Vec<&str> = names.iter().map(|(_, name)| *name).collect();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), names.len(), "two failures share a name");
    }

    /// CHATGPT-8: this crate names the condition of an account failure and words none, since it has
    /// no catalog and the layer that shows a failure chooses the sentence. A sentence here would
    /// reach a person in English whatever language they chose, and would be a second place for the
    /// wording. What is shown is the failure's fixed name, which differs between failures, so a
    /// person shown the wrong sentence for a condition is not hidden by two that read alike.
    #[test]
    fn an_account_failure_is_shown_as_its_name_and_never_as_a_sentence() {
        use responses::protocol::Refusal;
        let every = [
            AccountFailure::NotSignedIn,
            AccountFailure::Ended,
            AccountFailure::Refused,
            AccountFailure::Unusable,
            AccountFailure::Named {
                refusal: Refusal::UsageLimit,
                status: Some(429),
                retry_after: Some(Duration::from_secs(600)),
            },
            AccountFailure::Named {
                refusal: Refusal::NotPermitted,
                status: None,
                retry_after: None,
            },
            AccountFailure::ModelNotOffered,
            AccountFailure::Renewal(RenewalFailure::Refused),
            AccountFailure::Renewal(RenewalFailure::RateLimited),
            AccountFailure::Renewal(RenewalFailure::Unavailable),
            AccountFailure::Renewal(RenewalFailure::Incomplete),
            AccountFailure::Renewal(RenewalFailure::Transport),
        ];
        let mut shown: Vec<String> = every.iter().map(ToString::to_string).collect();
        for (failure, said) in every.iter().zip(&shown) {
            assert_eq!(said, failure.name(), "{failure:?}");
            assert!(
                !said.contains(char::is_whitespace) && !said.contains('.'),
                "{failure:?} is worded as a sentence: {said}"
            );
            assert!(
                !said.contains("login") && !said.contains("chatgpt"),
                "{failure:?} names a command: {said}"
            );
        }
        for refusal in [Refusal::UsageLimit, Refusal::NotPermitted] {
            assert_eq!(refusal.to_string(), refusal.name());
            assert!(
                !refusal.to_string().contains(char::is_whitespace),
                "{refusal:?} is worded as a sentence"
            );
        }
        shown.sort();
        shown.dedup();
        assert_eq!(shown.len(), every.len(), "two conditions read the same");
        assert_eq!(
            ChatError::Account(AccountFailure::Ended).to_string(),
            "ChatGPT account: ended"
        );
    }

    /// The name a request carries says which service is meant, and the id in front of it is this
    /// crate's own filing. Sent as it stands, the gateway is asked for a model it has never heard of.
    #[test]
    fn only_the_name_the_gateway_knows_reaches_it() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(r#"{"z-ai/glm-4.6": {}}"#);
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "z-ai/glm-4.6", Some(Secret::new("a-token")))
            .prepare(&request("openrouter/z-ai/glm-4.6"))
            .expect("prepared");

        assert_eq!(
            body(&http).get("model"),
            Some(&serde_json::json!("z-ai/glm-4.6"))
        );
    }

    /// The options belong to the model the gateway knows, so they have to be looked up under that
    /// name. Looked up under the qualified one they are silently never applied.
    #[test]
    fn a_qualified_name_still_finds_the_options_its_model_configured() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"z-ai/glm-4.6": {"options": {"provider": {"order": ["amazon-bedrock"]}}}}"#,
        );
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "z-ai/glm-4.6", Some(Secret::new("a-token")))
            .prepare(&request("openrouter/z-ai/glm-4.6"))
            .expect("prepared");

        assert_eq!(
            body(&http).get("provider"),
            Some(&serde_json::json!({"order": ["amazon-bedrock"]}))
        );
    }

    /// BACKEND-76: two keys may name one sent id and still send different option bodies. The request
    /// names the parsed sent id, from `modelID` or from `id` alone. An entry that sets neither sends
    /// the key. Looking the options up by the sent id would give both keys the first entry's body.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn two_keys_sharing_one_sent_id_send_it_and_each_keys_options() {
        let provider = provider(
            r#"{
                "coding-default": {"modelID": "gpt-4o", "name": "Coding", "options": {"provider": {"order": ["a"]}}},
                "review-default": {"id": "gpt-4o", "options": {"provider": {"order": ["b"]}}},
                "plain": {}
            }"#,
        );
        let coding = provider.model("coding-default").expect("the key");
        let review = provider.model("review-default").expect("the key");
        let plain = provider.model("plain").expect("the key");
        assert_ne!(coding.key, coding.id);
        assert_eq!(coding.id, "gpt-4o");
        assert_ne!(review.key, review.id);
        assert_eq!(review.id, "gpt-4o");
        assert_eq!(plain.key, plain.id);
        assert_eq!(plain.name, "plain");

        let config = config();
        let egress = Egress::new();
        let sent = |model: &bravebot_config::provider::Model| {
            let http = AichatClient::new(&config, &egress)
                .for_gateway(&provider, model.id.as_str(), Some(Secret::new("a-token")))
                .with_model_key(model.key.as_str())
                .prepare(&request(&format!("openrouter/{}", model.key)))
                .expect("prepared");
            body(&http)
        };
        let coding_body = sent(coding);
        let review_body = sent(review);
        let plain_body = sent(plain);
        assert_eq!(
            coding_body.get("model"),
            Some(&serde_json::Value::String(coding.id.clone()))
        );
        assert_eq!(
            review_body.get("model"),
            Some(&serde_json::Value::String(review.id.clone()))
        );
        assert_eq!(
            plain_body.get("model"),
            Some(&serde_json::Value::String(plain.key.clone()))
        );
        assert_eq!(
            coding_body.get("provider"),
            Some(&serde_json::json!({"order": ["a"]}))
        );
        assert_eq!(
            review_body.get("provider"),
            Some(&serde_json::json!({"order": ["b"]}))
        );
        assert!(plain_body.get("provider").is_none());
    }

    /// A gateway is reached at its own host with its own credential. Signing it as though it were
    /// Brave's endpoint would send a bearer service to a service that has never heard of one.
    #[test]
    fn a_gateway_request_goes_to_the_configured_host_with_a_bearer_token() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(r#"{"z-ai/glm-4.6": {}}"#);
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "z-ai/glm-4.6", Some(Secret::new("a-token")))
            .prepare(&request("z-ai/glm-4.6"))
            .expect("prepared");

        assert_eq!(
            http.url,
            "https://openrouter.example.invalid/api/v1/chat/completions"
        );
        assert_eq!(header(&http, "authorization"), Some("Bearer a-token"));
        assert_eq!(header(&http, "digest"), None);
        assert_eq!(header(&http, "Brave-Product"), None);
    }

    fn vertex_provider() -> bravebot_config::provider::Provider {
        provider_block(
            r#"{"provider": {"google-vertex": {"options": {"project": "example-project-1"}}}}"#,
        )
    }

    /// The service refuses a key sent as a bearer token, so the header every other gateway takes is
    /// the one that cannot work here. Nothing goes in `authorization` either, which the service does
    /// not read for a key and anything on the path could log.
    #[test]
    fn a_google_vertex_request_carries_its_key_in_x_goog_api_key_and_no_authorization_header() {
        let config = config();
        let egress = Egress::new();
        let provider = vertex_provider();
        let http = AichatClient::new(&config, &egress)
            .for_gateway(
                &provider,
                "google/gemini-2.5-flash",
                Some(Secret::new("placeholder-key")),
            )
            .prepare(&request("google-vertex/google/gemini-2.5-flash"))
            .expect("prepared");

        assert_eq!(
            http.url,
            "https://aiplatform.googleapis.com/v1/projects/example-project-1/locations/global/endpoints/openapi/chat/completions"
        );
        assert_eq!(header(&http, "x-goog-api-key"), Some("placeholder-key"));
        assert_eq!(header(&http, "authorization"), None);
        assert_eq!(
            body(&http).get("model"),
            Some(&serde_json::json!("google/gemini-2.5-flash"))
        );
    }

    #[test]
    fn another_gateway_still_sends_its_token_as_a_bearer() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(r#"{"z-ai/glm-4.6": {}}"#);
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "z-ai/glm-4.6", Some(Secret::new("a-token")))
            .prepare(&request("z-ai/glm-4.6"))
            .expect("prepared");

        assert_eq!(header(&http, "authorization"), Some("Bearer a-token"));
        assert_eq!(header(&http, "x-goog-api-key"), None);
    }

    /// BACKEND-65: a Google Cloud access token is an OAuth credential, and the service reads it as
    /// a bearer. It is not the key header's value, which the service refuses a token in.
    #[test]
    fn a_google_vertex_access_token_is_sent_as_a_bearer_and_not_in_the_key_header() {
        let config = config();
        let egress = Egress::new();
        let provider = vertex_provider();
        let http = AichatClient::new(&config, &egress)
            .for_gateway(
                &provider,
                "google/gemini-2.5-flash",
                Some(Secret::new("placeholder-access-token")),
            )
            .with_access_token()
            .prepare(&request("google-vertex/google/gemini-2.5-flash"))
            .expect("prepared");

        assert_eq!(
            header(&http, "authorization"),
            Some("Bearer placeholder-access-token")
        );
        assert_eq!(header(&http, "x-goog-api-key"), None);
    }

    /// A conversation can change service between two turns. Only Google is sent the member it
    /// attached, since another service ignores it or refuses the request for carrying it.
    #[test]
    fn extra_content_reaches_only_a_google_vertex_service() {
        let config = config();
        let egress = Egress::new();
        let signature = serde_json::json!({"google": {"thought_signature": "opaque-signature"}});
        let history = || {
            let mut request = request("m");
            request.messages.push(Message::assistant_calling(
                "",
                vec![protocol::ToolCallRequest {
                    id: "call_1".into(),
                    kind: "function".into(),
                    function: protocol::ToolCallRequestFunction {
                        name: "read_file".into(),
                        arguments: "{}".into(),
                    },
                    extra_content: Some(signature.clone()),
                }],
            ));
            request
        };
        let calls = |http: &Request| {
            body(http)["messages"]
                .as_array()
                .expect("messages")
                .iter()
                .find_map(|message| message.get("tool_calls").cloned())
                .expect("the call stays")
        };

        let vertex = vertex_provider();
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&vertex, "m", Some(Secret::new("placeholder-key")))
            .prepare(&history())
            .expect("prepared");
        assert_eq!(calls(&http)[0]["extra_content"], signature);

        let other = provider(r#"{"m": {}}"#);
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&other, "m", Some(Secret::new("a-token")))
            .prepare(&history())
            .expect("prepared");
        assert_eq!(calls(&http)[0]["id"], "call_1");
        assert!(calls(&http)[0].get("extra_content").is_none());
    }

    /// Brave's own endpoint is no gateway, so no service of its own attached the member and the
    /// request is built without it, whatever a conversation carried over from another service.
    #[test]
    fn extra_content_is_not_sent_to_braves_own_endpoint() {
        let config = config();
        let egress = Egress::new();
        let mut request = request("m");
        request.messages.push(Message::assistant_calling(
            "",
            vec![protocol::ToolCallRequest {
                id: "call_1".into(),
                kind: "function".into(),
                function: protocol::ToolCallRequestFunction {
                    name: "read_file".into(),
                    arguments: "{}".into(),
                },
                extra_content: Some(serde_json::json!({"google": {"thought_signature": "s"}})),
            }],
        ));
        let http = AichatClient::new(&config, &egress)
            .prepare(&request)
            .expect("prepared");
        let calls = body(&http)["messages"]
            .as_array()
            .expect("messages")
            .iter()
            .find_map(|message| message.get("tool_calls").cloned())
            .expect("the call stays");
        assert_eq!(calls[0]["id"], "call_1");
        assert!(calls[0].get("extra_content").is_none(), "{calls}");
    }

    /// A local Ollama wants no credential, and `Bearer` with nothing after it is not the same request
    /// as one carrying no credential at all: some services read the empty value as a bad token and
    /// refuse, which is the failure this exists to avoid.
    ///
    /// Its own block rather than the shared fixture, because the fixture names the one service this
    /// system has an endpoint compiled in for, and that service always wants a token. A test reading
    /// as though OpenRouter were asked without one asserts the opposite of what it is named for.
    #[test]
    fn a_gateway_needing_no_credential_sends_no_authorization_header() {
        let config = config();
        let egress = Egress::new();
        let provider = provider_block(
            r#"{"provider": {"ollama": {
                "name": "Ollama (local)",
                "options": {"baseURL": "http://localhost:11434/v1"},
                "models": {"qwen3-coder-oc:latest": {}}
            }}}"#,
        );
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "qwen3-coder-oc:latest", None)
            .prepare(&request("qwen3-coder-oc:latest"))
            .expect("prepared");

        assert_eq!(http.url, "http://localhost:11434/v1/chat/completions");
        assert_eq!(header(&http, "authorization"), None);
        assert_eq!(
            body(&http).get("model"),
            Some(&serde_json::json!("qwen3-coder-oc:latest"))
        );
    }

    /// Nothing changes for Brave's endpoint, which is every existing request. A gateway is additive,
    /// and a client built without one still signs.
    #[test]
    fn a_request_without_a_gateway_is_still_signed() {
        let config = config();
        let egress = Egress::new();
        let http = AichatClient::new(&config, &egress)
            .prepare(&request(DEFAULT_MODEL))
            .expect("prepared");

        assert_eq!(
            http.url,
            "https://brave.example.invalid/v1/chat/completions"
        );
        assert!(header(&http, "digest").is_some());
        assert!(
            header(&http, "authorization").is_some_and(|value| !value.starts_with("Bearer ")),
            "a signed request does not bearer-authenticate"
        );
        assert_eq!(header(&http, "Brave-Product"), Some("bravebot"));
    }

    /// The interface reports what a request carries, and once a service has refused the field no
    /// request to that model carries a level. Reporting one as in force names a charge somebody
    /// chose and stopped getting, and the refusal is the only description a settings-declared
    /// gateway offers.
    #[test]
    fn a_model_whose_service_refused_a_level_is_reported_as_reading_none() {
        let service = "https://reported.example.invalid/v1/chat/completions";
        remember(
            &learned_key(service, "the-model-that-refused"),
            Refusals {
                caching: true,
                cache_ttl: false,
                effort: true,
                ..Refusals::default()
            },
        );

        assert!(!reads_effort(service, "the-model-that-refused"));
        assert!(reads_effort(service, "a-model-that-has-not"));
        assert!(reads_effort(
            "https://elsewhere.example.invalid/v1/chat/completions",
            "the-model-that-refused"
        ));
    }

    /// The escape hatch the block exists for: a gateway's routing controls are its own invention, so
    /// they reach the body whole rather than through a schema that has to know what they mean.
    #[test]
    fn model_options_are_merged_into_the_request_body() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"anthropic/claude-sonnet-4.5": {"options": {
                "provider": {"order": ["amazon-bedrock"], "allow_fallbacks": false}
            }}}"#,
        );
        let http = AichatClient::new(&config, &egress)
            .for_gateway(
                &provider,
                "anthropic/claude-sonnet-4.5",
                Some(Secret::new("a-token")),
            )
            .prepare(&request("anthropic/claude-sonnet-4.5"))
            .expect("prepared");

        let body = body(&http);
        assert_eq!(
            body.get("provider"),
            Some(&serde_json::json!({"order": ["amazon-bedrock"], "allow_fallbacks": false}))
        );
        assert_eq!(
            body.get("model"),
            Some(&serde_json::json!("anthropic/claude-sonnet-4.5"))
        );
    }

    /// BACKEND-69: a block that set `options.setCacheKey` has each request carry the key it was
    /// given, and one that did not carries none. The regressions it rejects are a key sent with the
    /// setting off, a key never sent, and a model's own `options` replacing the program's value.
    #[test]
    fn a_gateway_that_set_a_cache_key_sends_the_key_and_one_that_did_not_sends_none() {
        let config = config();
        let egress = Egress::new();
        let sent = |setting: &str, model_options: &str| {
            let provider = provider_block(&format!(
                r#"{{"provider": {{"gw": {{
                    "options": {{"baseURL": "https://gw.example.invalid/v1"{setting}}},
                    "models": {{"m": {{"options": {model_options}}}}}
                }}}}}}"#
            ));
            let http = AichatClient::new(&config, &egress)
                .for_gateway(&provider, "m", Some(Secret::new("a-token")))
                .with_cache_key("session-key")
                .prepare(&request("m"))
                .expect("prepared");
            body(&http).get("prompt_cache_key").cloned()
        };

        assert_eq!(
            sent(r#", "setCacheKey": true"#, "{}"),
            Some(serde_json::json!("session-key"))
        );
        assert_eq!(sent("", "{}"), None, "sent with the setting absent");
        assert_eq!(
            sent(r#", "setCacheKey": false"#, "{}"),
            None,
            "sent with the setting off"
        );
        assert_eq!(
            sent(
                r#", "setCacheKey": true"#,
                r#"{"prompt_cache_key": "from-the-file"}"#
            ),
            Some(serde_json::json!("session-key")),
            "a model's options replaced the key"
        );
    }

    /// BACKEND-69: a request to OpenRouter that carries the cache key also carries it as
    /// `session_id`, and nothing else does. The regressions it rejects are a `session_id` sent with
    /// the setting off or absent, one sent to another host (including names that contain
    /// `openrouter.ai`), one whose value differs from the key, and a model's own `options.session_id`
    /// replacing the program's value.
    #[test]
    fn a_session_id_goes_to_openrouter_alone_with_the_cache_key_and_only_where_the_block_set_it() {
        let config = config();
        let egress = Egress::new();
        let sent = |base_url: &str, setting: &str, model_options: &str, key: &str| {
            let provider = provider_block(&format!(
                r#"{{"provider": {{"gw": {{
                    "options": {{"baseURL": "{base_url}"{setting}}},
                    "models": {{"m": {{"options": {model_options}}}}}
                }}}}}}"#
            ));
            let http = AichatClient::new(&config, &egress)
                .for_gateway(&provider, "m", Some(Secret::new("a-token")))
                .with_cache_key(key)
                .prepare(&request("m"))
                .unwrap();
            let body = body(&http);
            (
                body.get("prompt_cache_key").cloned(),
                body.get("session_id").cloned(),
            )
        };
        let on = r#", "setCacheKey": true"#;
        let openrouter = "https://openrouter.ai/api/v1";

        assert_eq!(
            sent(openrouter, on, "{}", "session-key"),
            (
                Some(serde_json::json!("session-key")),
                Some(serde_json::json!("session-key"))
            ),
            "the session id is not the cache key"
        );
        assert_ne!(
            sent(openrouter, on, "{}", "next-session-key").1,
            sent(openrouter, on, "{}", "session-key").1,
            "the next session has the same session id"
        );
        assert_eq!(
            sent(openrouter, "", "{}", "session-key"),
            (None, None),
            "sent with the setting absent"
        );
        assert_eq!(
            sent(openrouter, r#", "setCacheKey": false"#, "{}", "session-key"),
            (None, None),
            "sent with the setting off"
        );
        assert_eq!(
            sent(
                openrouter,
                on,
                r#"{"session_id": "from-the-file"}"#,
                "session-key"
            )
            .1,
            Some(serde_json::json!("session-key")),
            "a model's options replaced the session id"
        );
        for other in [
            "https://gw.example.invalid/v1",
            "https://openrouter.ai.evil.example/api/v1",
            "https://notopenrouter.ai/api/v1",
            "https://proxy.example.invalid/openrouter.ai/api/v1",
            "https://proxy.example.invalid/v1?host=openrouter.ai",
            "https://openrouter.ai@proxy.example.invalid/v1",
            "https://openrouter.ai:8443/api/v1",
            "https://api.openai.com/v1",
        ] {
            assert_eq!(
                sent(other, on, "{}", "session-key"),
                (Some(serde_json::json!("session-key")), None),
                "{other} was sent a session id"
            );
        }
    }

    /// A configuration may add to a request and must not rewrite it. Letting `options` replace the
    /// model or the messages would let the file decide what a turn asked, which is not what a
    /// destination is for.
    #[test]
    fn model_options_cannot_overwrite_what_the_turn_built() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"m": {"options": {"model": "something/else", "messages": [], "stream": true}}}"#,
        );
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "m", Some(Secret::new("a-token")))
            .prepare(&request("m"))
            .expect("prepared");

        let body = body(&http);
        assert_eq!(body.get("model"), Some(&serde_json::json!("m")));
        assert_eq!(
            body.get("messages")
                .and_then(|it| it.as_array())
                .map(Vec::len),
            Some(1)
        );
    }

    /// BACKEND-15: the keys naming a request's tools are the request's. A model's options and the
    /// variant a request names add none of them to a request that offers none, which would let a
    /// service run a tool beside text nobody vouched for, and replace none of them in a request that
    /// offers tools. Keys that are not those still reach the body.
    #[test]
    fn options_and_a_variant_cannot_supply_the_keys_naming_a_requests_tools() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"m": {
                "options": {
                    "tools": [{"type": "function", "function": {"name": "web_search", "parameters": {"type": "object"}}}],
                    "tool_choice": "required",
                    "functions": [],
                    "function_call": "auto",
                    "parallel_tool_calls": false,
                    "top_k": 5
                },
                "variants": {"v": {"tool_choice": "required", "seed": 7}}
            }}"#,
        );
        let client = || AichatClient::new(&config, &egress);

        for request in [
            request("m"),
            request("m").with_variant(Some("v".to_string())),
        ] {
            let http = client()
                .for_gateway(&provider, "m", Some(Secret::new("a-token")))
                .prepare(&request)
                .expect("prepared");
            let body = body(&http);
            for key in [
                "tools",
                "tool_choice",
                "functions",
                "function_call",
                "parallel_tool_calls",
            ] {
                assert!(body.get(key).is_none(), "{key} reached {body}");
            }
            assert_eq!(body.get("top_k"), Some(&serde_json::json!(5)));
        }

        let offered = request("m").with_tools(vec![protocol::Tool::function(
            "read_file",
            "Read a file",
            serde_json::json!({"type": "object"}),
        )]);
        let http = client()
            .for_gateway(&provider, "m", Some(Secret::new("a-token")))
            .prepare(&offered)
            .expect("prepared");
        let body = body(&http);
        assert_eq!(body["tools"].as_array().map(Vec::len), Some(1));
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        for key in [
            "tool_choice",
            "functions",
            "function_call",
            "parallel_tool_calls",
        ] {
            assert!(body.get(key).is_none(), "{key} reached {body}");
        }
    }

    /// BACKEND-15 and LABEL-8: a model's options and the variant a request names cannot turn on
    /// the service's own web retrieval, which would put pages into the model's context and give the
    /// reply the label of a context that never held them. `web_search_options` is held whole, and
    /// `plugins` loses its entries with the id `web` and keeps the others. A key that is not a
    /// retrieval switch still reaches the body.
    ///
    /// The regressions it rejects are an implementation that withholds only `web_search_options`,
    /// one that withholds the whole `plugins` list and so drops a plugin that retrieves nothing,
    /// one that lets the list through whole, one that compares the id with case, one that lets a
    /// `plugins` value that is not a list through, and one that does not read the bare name.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn options_and_a_variant_cannot_switch_on_the_services_web_retrieval() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"m": {
                "options": {
                    "plugins": [{"id": "web"}, {"id": "file-parser", "pdf": {"engine": "native"}}],
                    "web_search_options": {"search_context_size": "low"},
                    "top_k": 5
                },
                "variants": {
                    "v": {"web_search_options": {}, "seed": 7},
                    "all-web": {"plugins": [{"id": "web", "max_results": 1}, {"id": "WEB"}]},
                    "not-a-list": {"plugins": "web"},
                    "bare": {"plugins": ["web", "file-parser"]},
                    "none-web": {"plugins": [{"id": "file-parser"}]}
                }
            }}"#,
        );
        let sent = |variant: Option<&str>| {
            let http = AichatClient::new(&config, &egress)
                .for_gateway(&provider, "m", Some(Secret::new("a-token")))
                .prepare(&request("m").with_variant(variant.map(str::to_string)))
                .expect("prepared");
            body(&http)
        };
        let kept = serde_json::json!([{"id": "file-parser", "pdf": {"engine": "native"}}]);

        for variant in [None, Some("v")] {
            let body = sent(variant);
            assert!(
                body.get("web_search_options").is_none(),
                "web_search_options reached {body}"
            );
            assert_eq!(body.get("plugins"), Some(&kept), "plugins in {body}");
            assert_eq!(body.get("top_k"), Some(&serde_json::json!(5)));
        }
        assert_eq!(sent(Some("v")).get("seed"), Some(&serde_json::json!(7)));

        for variant in ["all-web", "not-a-list"] {
            let body = sent(Some(variant));
            assert!(
                body.get("plugins").is_none(),
                "a web plugin reached the body through the variant {variant}: {body}"
            );
        }
        assert_eq!(
            sent(Some("bare")).get("plugins"),
            Some(&serde_json::json!(["file-parser"]))
        );
        assert_eq!(
            sent(Some("none-web")).get("plugins"),
            Some(&serde_json::json!([{"id": "file-parser"}]))
        );
    }

    /// BACKEND-66: the variant a request names reaches the body as `options` do, and a request that
    /// names none sends the body it sent before the model had variants.
    #[test]
    fn a_chosen_variant_reaches_the_body_and_none_chosen_adds_nothing() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"m": {"variants": {"high": {"reasoningEffort": "high", "disabled": false}}}}"#,
        );
        let client = AichatClient::new(&config, &egress);

        let chosen = client
            .for_gateway(&provider, "m", Some(Secret::new("a-token")))
            .prepare(&request("m").with_variant(Some("high".to_string())))
            .expect("prepared");
        assert_eq!(
            body(&chosen).get("reasoningEffort"),
            Some(&serde_json::json!("high"))
        );

        let unchosen = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "m", Some(Secret::new("a-token")))
            .prepare(&request("m"))
            .expect("prepared");
        let body = body(&unchosen);
        let keys: Vec<&String> = body.as_object().expect("an object").keys().collect();
        assert_eq!(keys, ["messages", "model"]);
    }

    /// BACKEND-66: a variant cannot replace what the turn built, the level `/effort` chose
    /// included.
    #[test]
    fn a_variant_cannot_overwrite_what_the_turn_built() {
        let config = config();
        let egress = Egress::new();
        let provider = provider(
            r#"{"m": {"variants": {"v": {"model": "something/else", "messages": [], "reasoning_effort": "low"}}}}"#,
        );
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "m", Some(Secret::new("a-token")))
            .prepare(
                &request("m")
                    .with_effort(Some(protocol::Effort::High))
                    .with_variant(Some("v".to_string())),
            )
            .expect("prepared");

        let body = body(&http);
        assert_eq!(body.get("model"), Some(&serde_json::json!("m")));
        assert_eq!(body["messages"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            body.get("reasoning_effort"),
            Some(&serde_json::json!("high"))
        );
    }

    /// A model with nothing to add sends the body the turn built, so a gateway entry that states
    /// only a window is not also a request modifier.
    #[test]
    fn a_model_with_no_options_adds_nothing_to_the_body() {
        let config = config();
        let egress = Egress::new();
        let provider =
            provider(r#"{"z-ai/glm-4.6": {"limit": {"context": 131072, "output": 8192}}}"#);
        let http = AichatClient::new(&config, &egress)
            .for_gateway(&provider, "z-ai/glm-4.6", Some(Secret::new("a-token")))
            .prepare(&request("z-ai/glm-4.6"))
            .expect("prepared");

        let body = body(&http);
        let keys: Vec<&String> = body.as_object().expect("an object").keys().collect();
        assert_eq!(keys, ["messages", "model"]);
    }

    /// The lifetime the settings chose goes to a gateway on the prompt's and the conversation's
    /// breakpoints, and to nowhere else: Brave's own endpoint is sent none. A gateway whose
    /// settings chose none is sent an hour on the prompt and nothing on the conversation, and a
    /// gateway that refused a lifetime is sent none on either.
    #[test]
    fn a_chosen_lifetime_goes_to_a_gateway_and_to_nothing_else() {
        let egress = Egress::new();
        let provider = provider(r#"{"z-ai/glm-4.6": {}}"#);
        let asked = ChatRequest::new(
            "z-ai/glm-4.6",
            vec![Message::system("be brief"), Message::user("hello")],
        );
        let cache_controls = |client: &AichatClient| {
            let body = client.body(&asked).expect("a body");
            body["messages"]
                .as_array()
                .expect("messages")
                .iter()
                .map(|message| message["content"][0]["cache_control"].clone())
                .collect::<Vec<_>>()
        };
        let plain = || serde_json::json!({"type": "ephemeral"});

        let mut chosen = config();
        chosen.prompt_cache_ttl = Some(bravebot_config::CacheTtl::OneHour);
        let gateway =
            AichatClient::new(&chosen, &egress).for_gateway(&provider, "z-ai/glm-4.6", None);
        let hour = serde_json::json!({"type": "ephemeral", "ttl": "1h"});
        assert_eq!(cache_controls(&gateway), [hour.clone(), hour]);

        let own = AichatClient::new(&chosen, &egress);
        assert_eq!(
            cache_controls(&own),
            [plain(), plain()],
            "Brave's endpoint was sent one"
        );

        let unchosen = config();
        let gateway =
            AichatClient::new(&unchosen, &egress).for_gateway(&provider, "z-ai/glm-4.6", None);
        assert_eq!(
            cache_controls(&gateway),
            [
                serde_json::json!({"type": "ephemeral", "ttl": "1h"}),
                plain()
            ],
            "the default is an hour on the prompt and nothing on the conversation"
        );
        let own = AichatClient::new(&unchosen, &egress);
        assert_eq!(
            cache_controls(&own),
            [plain(), plain()],
            "Brave's endpoint was sent the default hour"
        );

        let mut refused =
            AichatClient::new(&chosen, &egress).for_gateway(&provider, "z-ai/glm-4.6", None);
        refused.call.refusals.cache_ttl = true;
        assert_eq!(
            cache_controls(&refused),
            [plain(), plain()],
            "a refused lifetime was sent again"
        );
        let mut refused =
            AichatClient::new(&unchosen, &egress).for_gateway(&provider, "z-ai/glm-4.6", None);
        refused.call.refusals.cache_ttl = true;
        assert_eq!(
            cache_controls(&refused),
            [plain(), plain()],
            "a refused default hour was sent again"
        );
    }

    /// BACKEND-32: a request to OpenAI's own API carries no breakpoints, because that service
    /// caches without being asked and its request schema has no such mark on a content part, and a
    /// request to any other host under the same id still does. The breakpoints are given up before
    /// the first request, so a refusal that follows is about something else, and the body is not
    /// sent again for it as it would be for the breakpoints.
    #[test]
    fn a_request_to_openais_own_api_is_sent_no_breakpoints_and_one_to_a_proxy_is() {
        let egress = Egress::new();
        let config = config();
        let asked = ChatRequest::new(
            "gpt-4o-mini",
            vec![Message::system("be brief"), Message::user("hello")],
        );
        let own = provider_block(r#"{"provider": {"openai": {"env": ["OPENAI_API_KEY"]}}}"#);
        let proxy = provider_block(
            r#"{"provider": {"openai": {
                "env": ["OPENAI_API_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/openai/v1"}
            }}}"#,
        );

        let sent_to = |provider: &bravebot_config::provider::Provider| {
            let mut client =
                AichatClient::new(&config, &egress).for_gateway(provider, "gpt-4o-mini", None);
            let key = client.refusal_key(&asked);
            let recalled = client.recall(&key);
            client.call.refusals = recalled;
            let body = client.body(&asked).expect("a body").to_string();
            (recalled.caching, body.contains("cache_control"))
        };
        assert_eq!(sent_to(&own), (true, false), "OpenAI was sent breakpoints");
        assert_eq!(
            sent_to(&proxy),
            (false, true),
            "a proxy keyed openai was taken for OpenAI"
        );
    }

    /// BACKEND-22: at OpenAI's own API the level is the one concession, since the breakpoints were
    /// given up before the first request. A request refused on its contents is sent again once,
    /// without the level, and then the refusal is reported. A gateway that is sent the breakpoints
    /// is sent the body three times before it is.
    #[test]
    fn a_refusal_at_openais_own_api_gives_up_the_level_and_nothing_else() {
        use protocol::Effort;

        let egress = Egress::new();
        let config = config();
        let own = provider_block(r#"{"provider": {"openai": {"env": ["OPENAI_API_KEY"]}}}"#);
        let proxy = provider_block(
            r#"{"provider": {"openai": {
                "env": ["OPENAI_API_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/openai/v1"}
            }}}"#,
        );

        // Each request a service that refuses every one is sent, as whether it carried a
        // breakpoint and whether it carried a level.
        let sent_to = |provider: &bravebot_config::provider::Provider, model: &str| {
            let asked = ChatRequest::new(
                model,
                vec![Message::system("be brief"), Message::user("hello")],
            )
            .with_effort(Some(Effort::High));
            let mut client = AichatClient::new(&config, &egress).for_gateway(provider, model, None);
            let key = client.refusal_key(&asked);
            let plan = Plan {
                key: &key,
                order: &AichatClient::CONCESSIONS,
            };
            let mut seen = Vec::new();
            let result = drive(
                &mut client,
                &asked,
                plan,
                &mut (),
                |client, (), _| {
                    let body = client.body(&asked).expect("a body").to_string();
                    seen.push((
                        body.contains("cache_control"),
                        body.contains("\"ttl\""),
                        body.contains("reasoning_effort"),
                    ));
                    Err(ChatError::Egress(EgressError::Status {
                        url: "https://api.openai.com/v1/chat/completions".to_string(),
                        status: 400,
                        retry_after: None,
                        body: None,
                    }))
                },
                |(), _| {},
            );
            assert!(
                result.is_err(),
                "a service that refused everything answered"
            );
            seen
        };

        let seen = sent_to(&own, "backend-22-own");
        assert_eq!(
            seen,
            [(false, false, true), (false, false, false)],
            "{seen:?}"
        );

        // A proxy keyed openai is sent the breakpoints, with the default hour on the prompt's, and
        // gives up the lifetime, then the breakpoints, before the level.
        let seen = sent_to(&proxy, "backend-22-proxy");
        assert_eq!(
            seen,
            [
                (true, true, true),
                (true, false, true),
                (false, false, true),
                (false, false, false)
            ],
            "{seen:?}"
        );
    }

    /// BACKEND-54: a transient failure is sent again unless a 429 asked for a wait past the
    /// ceiling. A wait of exactly the ceiling is taken, one second more is not, a `Retry-After` on
    /// another status is not read as a wait, and a failure that is not transient is never sent
    /// again however short the wait it carries.
    #[test]
    fn a_transient_failure_is_retried_unless_a_429_asked_for_more_than_the_ceiling() {
        let status = |status: u16, retry_after: Option<Duration>| EgressError::Status {
            url: "https://example.invalid/v1".to_string(),
            status,
            retry_after,
            body: None,
        };
        let second = Duration::from_secs(1);

        assert!(retryable_within_ceiling(&status(429, Some(LONGEST_WAIT))));
        assert!(!retryable_within_ceiling(&status(
            429,
            Some(LONGEST_WAIT + second)
        )));
        assert!(retryable_within_ceiling(&status(429, None)));
        assert!(retryable_within_ceiling(&status(
            503,
            Some(LONGEST_WAIT + second)
        )));
        assert!(!retryable_within_ceiling(&status(404, Some(second))));
        assert!(!retryable_within_ceiling(&EgressError::OutOfTime {
            url: "https://example.invalid/v1".to_string(),
        }));
    }

    fn rate_limit(retry_after: Option<Duration>) -> EgressError {
        EgressError::Status {
            url: "https://example.invalid/v1".to_string(),
            status: 429,
            retry_after,
            body: None,
        }
    }

    fn other_status(status: u16, retry_after: Option<Duration>) -> EgressError {
        EgressError::Status {
            url: "https://example.invalid/v1".to_string(),
            status,
            retry_after,
            body: None,
        }
    }

    /// BACKEND-54: only a 429 that carries no wait is on the rate limit schedule. A 429 that asked
    /// for a wait, with any figure, and every other status are not, so a `Retry-After` on a 503
    /// does not lengthen the count and a 429 that named its wait keeps the count it always had.
    #[test]
    fn only_a_429_that_carries_no_wait_is_on_the_rate_limit_schedule() {
        assert!(rate_limit_without_wait(&rate_limit(None)));
        assert!(rate_limit_without_wait(&rate_limit(Some(Duration::ZERO))));
        assert!(!rate_limit_without_wait(&rate_limit(Some(
            Duration::from_secs(1)
        ))));
        for status in [408, 500, 502, 503, 504] {
            assert!(
                !rate_limit_without_wait(&other_status(status, None)),
                "{status}"
            );
        }
        assert!(!rate_limit_without_wait(&EgressError::OutOfTime {
            url: "https://example.invalid/v1".to_string(),
        }));
    }

    /// BACKEND-55: a rate limit with no wait is sent again up to five times where the block states
    /// no count, every other failure twice, and a stated count replaces either figure, with zero
    /// sending once and the cap of seven holding for both.
    #[test]
    fn a_stated_count_replaces_the_default_for_a_rate_limit_as_for_any_failure() {
        let stated = |retries: Option<u32>| Patience {
            max_retries: retries,
            idle_timeout: None,
            retry_window: None,
        };
        assert_eq!(attempts_allowed(stated(None), true), 6);
        assert_eq!(attempts_allowed(stated(None), false), 3);
        for rate_limited in [true, false] {
            assert_eq!(attempts_allowed(stated(Some(0)), rate_limited), 1);
            assert_eq!(attempts_allowed(stated(Some(2)), rate_limited), 3);
            assert_eq!(attempts_allowed(stated(Some(7)), rate_limited), 8);
        }
    }

    /// BACKEND-54: the waits after a rate limit that carried none run 8, 16, 32 and 64 seconds and
    /// then stay at the two minute ceiling, so five waits total 240 seconds and no count of
    /// failures, however large, goes past the ceiling or overflows. The waits scale with the base
    /// the client was given.
    #[test]
    fn the_rate_limit_schedule_doubles_from_eight_seconds_and_stops_at_the_ceiling() {
        let second = Duration::from_secs(1);
        let waits: Vec<_> = (1..=5).map(|n| rate_limit_backoff(second, n)).collect();
        assert_eq!(
            waits,
            [8, 16, 32, 64, 120].map(Duration::from_secs),
            "{waits:?}"
        );
        assert_eq!(waits.iter().sum::<Duration>(), Duration::from_secs(240));
        assert_eq!(rate_limit_backoff(second, 7), LONGEST_WAIT);
        assert_eq!(rate_limit_backoff(second, u32::MAX), LONGEST_WAIT);
        assert_eq!(
            rate_limit_backoff(Duration::from_millis(1), 2),
            Duration::from_millis(16)
        );
    }

    /// BACKEND-54: the pause after a 429 with no wait is the schedule, after a 429 that asked for
    /// one is what it asked for, and after any other failure is the doubling from one second.
    #[test]
    fn the_pause_follows_the_failure_that_ended_the_attempt() {
        let second = Duration::from_secs(1);
        assert_eq!(
            pause_after_failure(second, 1, &rate_limit(None)),
            Duration::from_secs(8)
        );
        assert_eq!(
            pause_after_failure(second, 3, &rate_limit(Some(Duration::ZERO))),
            Duration::from_secs(32)
        );
        assert_eq!(
            pause_after_failure(second, 1, &rate_limit(Some(Duration::from_secs(30)))),
            Duration::from_secs(30)
        );
        assert_eq!(
            pause_after_failure(second, 1, &other_status(503, None)),
            Duration::from_secs(1)
        );
        assert_eq!(
            pause_after_failure(second, 2, &other_status(503, Some(Duration::from_secs(90)))),
            Duration::from_secs(2)
        );
    }

    /// BACKEND-55: the pause between attempts doubles from the base, stops growing at a minute, and
    /// stays there however many failures there have been. Rejects a pause with no cap, which an
    /// hour of failures would take to days, and one that overflows on a long run of them.
    #[test]
    fn the_pause_doubles_to_a_cap_and_stays_there() {
        let seconds = |failures| backoff(BACKOFF, failures).as_secs();

        let first_seven: Vec<u64> = (1..=7).map(seconds).collect();
        assert_eq!(first_seven, [1, 2, 4, 8, 16, 32, 60]);
        for failures in [8, 9, 20, 32, 33, 100, u32::MAX] {
            assert_eq!(seconds(failures), 60, "after {failures} failures");
        }
        assert_eq!(
            backoff(Duration::from_millis(1), 3),
            Duration::from_millis(4),
            "a base below a second doubles from itself"
        );
        assert_eq!(
            backoff(Duration::from_secs(90), 1),
            LONGEST_PAUSE,
            "a base above the cap is held to it"
        );
    }

    /// BACKEND-37: a read that fails once any of the body arrived is a reply that stopped part
    /// way, and one that fails before anything arrived stays the failure it was. Every streaming
    /// client takes its body through [`Arriving::next`], so this pins each of its answers once.
    #[test]
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    fn a_body_read_in_the_background_says_what_arrived_and_whether_it_began() {
        type Read = Result<Option<Labelled<Vec<u8>>>, EgressError>;

        fn arriving(
            results: Vec<Read>,
            hang_up: bool,
        ) -> (Arriving, Option<std::sync::mpsc::SyncSender<Read>>) {
            let (sender, receiver) = std::sync::mpsc::sync_channel(results.len().max(1));
            for result in results {
                sender.send(result).expect("queued");
            }
            let arriving = Arriving {
                receiver,
                began: false,
                cut: std::sync::Arc::default(),
            };
            // The sender is kept for as long as the caller holds it, so an empty channel is a
            // reader still waiting rather than one that is gone.
            (arriving, (!hang_up).then_some(sender))
        }
        fn piece() -> Read {
            Ok(Some(Labelled::new(
                b"x".to_vec(),
                Label::untrusted_public(),
            )))
        }
        fn cut() -> Read {
            Err(EgressError::Transport {
                url: "https://example.invalid".into(),
                detail: "reset".into(),
                transient: true,
                cause: Some(bravebot_net::TransportCause::Connection),
            })
        }
        let going = Pace::new(Duration::ZERO);

        let (mut began, _keep) = arriving(vec![piece(), cut()], false);
        assert!(matches!(began.next(&going), Arrived::Piece(_)));
        assert!(
            matches!(
                began.next(&going),
                Arrived::StoppedPartWay(Some(bravebot_net::TransportCause::Connection))
            ),
            "a transport failure after a piece is a reply that stopped part way"
        );

        // The gap running out after a piece is the reply stopping, with the gap as its cause, so
        // the failure can name the gap and the setting that changes it.
        let quiet = || {
            Err(EgressError::Transport {
                url: "https://example.invalid".into(),
                detail: "the request timed out".into(),
                transient: true,
                cause: Some(bravebot_net::TransportCause::IdleGap),
            })
        };
        let (mut went_quiet, _keep) = arriving(vec![piece(), quiet()], false);
        assert!(matches!(went_quiet.next(&going), Arrived::Piece(_)));
        assert!(
            matches!(
                went_quiet.next(&going),
                Arrived::StoppedPartWay(Some(bravebot_net::TransportCause::IdleGap))
            ),
            "the gap was dropped from a reply that went quiet part way"
        );
        assert!(matches!(
            stopped_part_way(Some(bravebot_net::TransportCause::IdleGap)),
            ChatError::WentQuiet
        ));
        for cause in [
            Some(bravebot_net::TransportCause::Connection),
            Some(bravebot_net::TransportCause::Begin),
            None,
        ] {
            assert!(
                matches!(stopped_part_way(cause), ChatError::Incomplete),
                "{cause:?} was told as the gap"
            );
        }

        let (mut never, _keep) = arriving(vec![cut()], false);
        assert!(
            matches!(
                never.next(&going),
                Arrived::Failed(EgressError::Transport { .. })
            ),
            "a transport failure before any piece is still a transport failure"
        );

        let (mut late, _keep) = arriving(
            vec![
                piece(),
                Err(EgressError::OutOfTime {
                    url: "https://example.invalid".into(),
                }),
            ],
            false,
        );
        assert!(matches!(late.next(&going), Arrived::Piece(_)));
        assert!(
            matches!(
                late.next(&going),
                Arrived::Failed(EgressError::OutOfTime { .. })
            ),
            "a failure other than a transport one is handed on even after the body began"
        );

        let (mut ended, _keep) = arriving(vec![piece(), Ok(None)], false);
        assert!(matches!(ended.next(&going), Arrived::Piece(_)));
        assert!(matches!(ended.next(&going), Arrived::Ended { cut: false }));

        let (mut gone, _gone) = arriving(vec![], true);
        assert!(
            matches!(gone.next(&going), Arrived::Ended { cut: false }),
            "a reader gone without a word is an end the caller answers"
        );

        let cancel = bravebot_core::cancel::Cancel::new();
        let stopped = Pace {
            cancel: Some(cancel.clone()),
            backoff: Duration::ZERO,
        };
        cancel.cancel();
        let (mut quiet, _keep) = arriving(vec![], false);
        assert!(
            matches!(quiet.next(&stopped), Arrived::Cancelled),
            "a stop is noticed while nothing arrives"
        );
        let (mut after, _keep) = arriving(vec![piece(), cut()], false);
        assert!(
            matches!(after.next(&stopped), Arrived::Cancelled),
            "a piece that arrives after a stop is not handed on"
        );
        assert!(
            after.began,
            "the piece that arrived after the stop still counts as the body beginning"
        );
    }
}
