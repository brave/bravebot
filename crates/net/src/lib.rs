//! The single network egress path.
//!
//! Every outbound request carrying labelled content goes through [`Egress::fetch`], and the HTTP
//! client behind it is private to this module, so nothing outside it can use that client to reach
//! the network without passing the policy gate. That is deliberate: in the design this replaces,
//! two of three fetchers bypassed the redirect check because using the hardened helper was
//! optional.
//!
//! One other crate opens a socket, and it is a recorded exception rather than an oversight.
//! `bravebot-skus` builds its own client for the subscription service, over the transport this
//! module resolved, and carries a credential and an order id rather than workspace content or
//! model output. What that costs, including the revalidation below, which it does not get, is
//! under `## Known costs` in `docs/specs/network-egress.md`. `make check-security` holds every
//! manifest under `crates/` to that list, so a third client fails a build rather than arriving
//! with a paragraph here saying it cannot exist.
//!
//! Redirects are followed manually and **revalidated on every hop**. Otherwise a
//! permitted host could redirect to a denied one and the gate would only ever have
//! seen the first URL.
//!
//! Timeouts bound each phase of a request separately rather than the call as a whole, so a
//! reply that takes a long time to write is not confused with a connection that has died. See
//! [`Timeouts`].
//!
//! Responses are size-capped and content-type filtered. That is resource hygiene, not
//! content inspection: the bytes are never parsed to decide anything, they are handed
//! back for the caller to label.

#![forbid(unsafe_code)]

mod address;
#[cfg(test)]
mod fixtures;
pub mod transport;
pub mod websocket;

pub use transport::{Transport, TrustError, TrustRoots};
/// Re-exported so a caller that builds a credential header can clear it on drop without its own
/// `zeroize` dependency.
pub use zeroize::Zeroizing;

use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::{Denial, Policy};
use bravebot_core::value::Labelled;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Response bodies are truncated past this size.
pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// Redirect hops followed before giving up.
pub const MAX_REDIRECTS: usize = 5;

/// The longest body of a non-success reply that a request asking for it is handed
/// ([`Request::reading_a_refusal`]).
///
/// A refusal that says why is a small object. A longer body is not handed over cut, since half of it
/// would be read as if it were whole: the failure is the status alone.
pub const REFUSAL_BODY_BYTES: usize = 16 * 1024;

/// How long each part of a request may take.
///
/// Deliberately not one end-to-end bound. A single global timeout counts the time the model
/// spends writing its reply, so a long answer is indistinguishable from a stalled connection and
/// is cut off for being long. Split up, the two questions can be asked separately: a reply is
/// allowed to take a while, and a connection that has stopped delivering it is not.
#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    /// Resolving the host name.
    ///
    /// The transport bounds connecting by this as well, so what it is given is this or
    /// [`Timeouts::connect`], whichever is larger, and a lookup is allowed that long. A lookup
    /// bound under the connection bound would be ending connections rather than lookups.
    pub resolve: Duration,
    /// Opening the socket, including the TLS handshake, from the name having resolved.
    pub connect: Duration,
    /// Sending the request, from the connection having opened.
    ///
    /// A request body is bounded by this and [`Timeouts::reply`] together rather than by this
    /// alone. The transport carries a send bound into the wait for the reply, so a bound tight
    /// enough to time the body precisely would cut the reply short as well, and the reply is the
    /// one that must not be cut short.
    pub send: Duration,
    /// The reply: the wait for it to begin, and then the whole of it.
    ///
    /// Generous, because this is where a model thinking and then writing a long answer spends
    /// its time, and none of that is a fault. It is the only bound on the wait before the reply
    /// starts, since nothing has arrived yet for a gap to be measured between, and it bounds the
    /// body again from the moment the headers arrive rather than counting the two together.
    ///
    /// A request that knows how long its reply can run states its own in place of this one
    /// ([`Request::reply_within`], [`Request::stream_within`]), since no one figure fits a reply
    /// of every length.
    pub reply: Duration,
    /// The longest gap between two pieces of a reply that is still arriving.
    ///
    /// This is the one that catches a dead connection, which is what a closed laptop lid leaves
    /// behind: the socket is gone and nothing on it says so, so a read would otherwise wait for
    /// bytes that are never coming.
    pub idle: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            resolve: Duration::from_secs(15),
            connect: Duration::from_secs(30),
            send: Duration::from_secs(60),
            reply: Duration::from_secs(600),
            idle: Duration::from_secs(120),
        }
    }
}

#[derive(Debug)]
pub enum EgressError {
    /// The policy refused this request.
    Denied(Denial),
    /// A redirect chain exceeded [`MAX_REDIRECTS`].
    TooManyRedirects { url: String },
    /// A redirect response carried no usable target.
    MissingLocation { url: String },
    /// The URL could not be parsed, or was not http(s).
    InvalidUrl { url: String, detail: String },
    /// A redirect would have continued an https chain over cleartext http.
    InsecureRedirect { url: String },
    /// The host resolved to an address that is not public: this machine, a private network, a link
    /// local address or a metadata service.
    ///
    /// Carries the URL and nothing of the address. Where it was found is a fact about the network
    /// the answer came from, and the request was never sent.
    AddressRefused { url: String },
    /// Transport failure.
    Transport {
        url: String,
        detail: String,
        /// Whether sending the same request again could get past it.
        ///
        /// Decided from what the transport reported, never from anything a server sent: a
        /// timeout, a reset, or a name that did not resolve are facts about the connection.
        transient: bool,
        /// Which part of the request the failure ended, chosen from the kind of error the
        /// transport raised and never from `detail` or anything a server sent. `None` where the
        /// failure was none of the three: a reply larger than a reply is read to, or a request
        /// whose thread ended without a reply.
        cause: Option<TransportCause>,
    },
    /// The reply was still arriving when the time it was given ran out.
    ///
    /// Not a transport failure, because the two are answered differently: a connection that went
    /// quiet may be dead and another attempt may get past it, where a reply cut at its deadline was
    /// being written, and another attempt writes it as long and is billed for it again. Decided
    /// from which of the transport's bounds ended the read, never from anything a server sent.
    OutOfTime { url: String },
    /// The server returned a non-success status.
    Status {
        url: String,
        status: u16,
        /// How long the server asked for the next request to wait, where its `Retry-After` header
        /// parsed.
        ///
        /// A number of seconds read out of the header and clamped to [`LONGEST_RETRY_AFTER`],
        /// never the header's text. It only ever sets a timer, so a server that writes nonsense
        /// there gets the caller's own backoff and one that writes a huge figure gets an hour.
        retry_after: Option<Duration>,
        /// The whole body of the reply, where the request asked for it
        /// ([`Request::reading_a_refusal`]) and it is no longer than [`REFUSAL_BODY_BYTES`].
        ///
        /// Untrusted, and labelled as the caller's request said replies are. Nothing here reads it, so
        /// what it holds reaches no message, trace or log from this crate. `None` for a request that
        /// did not ask, for a body too long to hand over and for one that could not be read.
        body: Option<Labelled<Vec<u8>>>,
    },
    /// The caller asked to stop while the request was still being waited on.
    Stopped { url: String },
}

/// Which part of a request a transport failure ended.
///
/// One of a closed set, chosen from the kind of error the transport raised: the variant of ureq's
/// error, or the kind of an I/O error. Never from the transport's text, a reply, a header or an
/// address, so a caller may say it back in its own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportCause {
    /// The connection could not be made, or failed: a name that did not resolve, a refused or
    /// reset connection, a failed TLS handshake, or a bound on resolving, connecting or sending.
    Connection,
    /// The reply did not begin within the bound on the wait for it.
    Begin,
    /// The reply went quiet for longer than the gap allowed between two pieces of it
    /// ([`Timeouts::idle`], or the gap the request stated with [`Request::idle_within`]).
    IdleGap,
}

impl TransportCause {
    /// The cause's fixed name, for a record that holds names and no types, such as how a
    /// delegate's run ended.
    pub fn name(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Begin => "begin",
            Self::IdleGap => "idle-gap",
        }
    }
}

impl fmt::Display for EgressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied(d) => write!(f, "{d}"),
            Self::TooManyRedirects { url } => {
                write!(f, "too many redirects starting from {url}")
            }
            Self::MissingLocation { url } => {
                write!(f, "{url} returned a redirect with no location")
            }
            Self::InvalidUrl { url, detail } => write!(f, "invalid url {url}: {detail}"),
            Self::InsecureRedirect { url } => {
                write!(f, "{url} was redirected out of https to cleartext http")
            }
            Self::AddressRefused { url } => {
                write!(
                    f,
                    "{url} was not fetched: its host is not at a public address"
                )
            }
            Self::Transport { url, detail, .. } => {
                write!(f, "request to {url} failed: {detail}")
            }
            Self::OutOfTime { url } => {
                write!(f, "the reply from {url} ran past the time it was given")
            }
            Self::Status { url, status, .. } => write!(f, "{url} returned HTTP {status}"),
            Self::Stopped { url } => write!(f, "the request to {url} was stopped"),
        }
    }
}

impl EgressError {
    /// Whether sending the same request again is worth doing.
    ///
    /// A connection that died and an overloaded server are both temporary, and a request that
    /// never arrived has changed nothing, so sending it again is the same request rather than a
    /// second one. Everything else is a decision that will be made the same way twice.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Transport { transient, .. } => *transient,
            Self::Status { status, .. } => RETRYABLE_STATUSES.contains(status),
            Self::Denied(_)
            | Self::TooManyRedirects { .. }
            | Self::MissingLocation { .. }
            | Self::InvalidUrl { .. }
            // The same chain answers the same way, so another attempt is the same downgrade.
            | Self::InsecureRedirect { .. }
            // A name answers where it pointed a moment ago, and a person is not told to try again
            // at something that was refused for where it is.
            | Self::AddressRefused { .. }
            // The same reply takes as long again and is billed again.
            | Self::OutOfTime { .. }
            // The one error that says the reply is not wanted. Sending it again would be
            // answering a request somebody withdrew.
            | Self::Stopped { .. } => false,
        }
    }

    /// The same failure, reported as a failure of `url` and carrying nothing of where it
    /// actually happened.
    ///
    /// Everything a failure says about a place comes from the URL it happened on, down to the
    /// transport quoting back the string it was handed. Past the first hop that string is one a
    /// server wrote into a `Location` header, and an error's text is the part of a failure a
    /// caller formats into whatever it is building, including a message the planner reads. So a
    /// redirect's URL is not carried out of the crate that followed it: the caller is told which
    /// of its own requests failed and how, which is the whole of what it asked.
    fn into_a_failure_of(self, url: &str) -> Self {
        let url = url.to_string();
        match self {
            // The policy's own words about a gate it applied, naming what a person approved.
            Self::Denied(denial) => Self::Denied(denial),
            Self::TooManyRedirects { .. } => Self::TooManyRedirects { url },
            Self::MissingLocation { .. } => Self::MissingLocation { url },
            Self::Stopped { .. } => Self::Stopped { url },
            Self::OutOfTime { .. } => Self::OutOfTime { url },
            Self::Status {
                status,
                retry_after,
                body,
                ..
            } => Self::Status {
                url,
                status,
                retry_after,
                body,
            },
            // The detail here is this crate's own sentence about a shape, so it survives.
            Self::InvalidUrl { detail, .. } => Self::InvalidUrl { url, detail },
            Self::InsecureRedirect { .. } => Self::InsecureRedirect { url },
            Self::AddressRefused { .. } => Self::AddressRefused { url },
            // The detail here is the transport's, and a transport reports a URL it could not use
            // by quoting it: `ureq::Error::BadUri` is "bad uri: <the whole string>". Keeping the
            // ones that do not quote it would mean reading the detail to decide, which is a
            // branch on a string a server chose. So the cost is paid instead: a timeout or a
            // refused connection on a hop reads as this sentence, and `transient` still carries
            // the part of it anything decides on.
            Self::Transport {
                transient, cause, ..
            } => Self::Transport {
                url,
                detail: "a request after a redirect did not complete".to_string(),
                transient,
                cause,
            },
        }
    }
}

/// The longest wait a `Retry-After` header is taken to ask for.
///
/// Whatever a server writes is clamped to this, so the number a caller sets a timer from is bounded
/// by this program rather than by the server. The caller decides how much of it to wait out.
pub const LONGEST_RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// The wait a `Retry-After` value asks for, as of `now`.
///
/// Either whole seconds or an HTTP date in the IMF-fixdate form (`Sun, 06 Nov 1994 08:49:37 GMT`),
/// the two forms RFC 9110 gives it. A date already past asks for no wait. Anything else, including
/// a sign, a fraction, or one of the obsolete date forms, is not a figure and reads as absent.
fn retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let value = value.trim();
    let asked = if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        // A figure too large for a u64 is still a long wait, so it clamps rather than vanishes.
        Duration::from_secs(value.parse().unwrap_or(u64::MAX))
    } else {
        let at = UNIX_EPOCH + Duration::from_secs(http_date_seconds(value)?);
        at.duration_since(now).unwrap_or(Duration::ZERO)
    };
    Some(asked.min(LONGEST_RETRY_AFTER))
}

/// Seconds since the epoch of an IMF-fixdate, or `None` where `value` is not one.
fn http_date_seconds(value: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let parts: Vec<&str> = value.split(' ').collect();
    let [day_name, day, month, year, time, zone] = parts[..] else {
        return None;
    };
    if !DAYS.iter().any(|d| day_name.strip_suffix(',') == Some(d)) || zone != "GMT" {
        return None;
    }
    let day: u64 = day.parse().ok().filter(|d| (1..=31).contains(d))?;
    let month = MONTHS.iter().position(|m| *m == month)? as u64 + 1;
    let year: u64 = year.parse().ok().filter(|y| (1970..=9999).contains(y))?;
    let clock: Vec<u64> = time
        .split(':')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let [hour, minute, second] = clock[..] else {
        return None;
    };
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Days from the epoch to the civil date, counting March as the first month so the leap day
    // is the last day of the year.
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y / 400;
    let year_of_era = y % 400;
    let day_of_year = (153 * m + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Statuses a server uses to say "not now" rather than "no".
///
/// 408 and 504 are timeouts, 429 is a rate limit, and 500, 502 and 503 are a server that is
/// unwell rather than a request that is wrong. 520 to 524 are what a proxy in front of a service
/// answers when the service behind it fails, closes the connection, does not answer in time or
/// cannot be reached. 525 and 526 are a certificate the proxy cannot accept, which a second
/// request meets again, so they are not in the set.
const RETRYABLE_STATUSES: [u16; 11] = [408, 429, 500, 502, 503, 504, 520, 521, 522, 523, 524];

impl std::error::Error for EgressError {}

impl From<Denial> for EgressError {
    fn from(value: Denial) -> Self {
        Self::Denied(value)
    }
}

/// A fetched response. The body is labelled, so a caller receives untrusted bytes it
/// cannot inspect without going through the policy.
///
/// Nothing here names where a redirect chain ended. Past the first hop the URL a request is on is
/// a string a server wrote into a `Location` header, and a caller able to read it could put it in
/// a result the planner is sent as the driver's own words, so that detail stops in this crate.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Labelled<Vec<u8>>,
    /// Whether the body hit [`MAX_RESPONSE_BYTES`].
    pub truncated: bool,
}

/// A response whose body is read in pieces as it arrives.
///
/// Same gates as [`Response`], and the same cap: what changes is when the caller sees the bytes,
/// not whether anything checked them. The label is fixed before the first byte is read, so a
/// stream cannot acquire a better one partway through.
pub struct Streamed<'r> {
    pub status: u16,
    pub content_type: Option<String>,
    /// The URL the caller asked for, which is the only URL this hands back: it is what a failure
    /// part-way through the body names, and where a redirect chain ended stays in this crate.
    requested: String,
    label: Label,
    /// `Send`, so a caller can read the body on a thread it is able to walk away from.
    ///
    /// Reading is the one part of a request that blocks for as long as the other end is quiet,
    /// and there is no way to interrupt a read in progress. A caller that has to answer a person
    /// promptly moves the reading somewhere it can abandon; nothing about a read needs to happen
    /// on any particular thread, since it applies nothing and decides nothing.
    reader: Box<dyn std::io::Read + Send + 'r>,
    read: usize,
    truncated: bool,
    /// The most of the body this will hand back, [`MAX_RESPONSE_BYTES`] unless the caller moved it.
    cap: usize,
    /// How much is asked of the reader at a time.
    chunk: usize,
}

impl Streamed<'_> {
    /// Raise or lower the cap this body is read under, for a caller that saves it to a file
    /// instead of holding it in a conversation.
    ///
    /// Only the size changes. The label was fixed before the first byte and nothing here can
    /// change it, and the cap is still enforced across the whole stream. Reads are larger too,
    /// since a body worth raising the cap for is not one that has to look like it is being typed.
    #[must_use]
    pub fn capped_at(mut self, cap: usize) -> Self {
        self.cap = cap;
        self.chunk = DOWNLOAD_CHUNK_BYTES;
        self
    }

    /// The label every piece of this body carries.
    pub fn label(&self) -> Label {
        self.label
    }

    /// Read the next piece, or `None` at the end of the body.
    ///
    /// Each piece comes back labelled, exactly as a whole body would: a caller that wants to look
    /// at one still has to go through the policy. The cap is enforced across the whole stream, so
    /// an endless response is cut off rather than read forever.
    ///
    /// A byte past the cap is read but never handed back, the same way the buffered path does it:
    /// reaching the cap and being cut by it are different outcomes, and a body that ends exactly
    /// at the cap was not cut.
    pub fn next_chunk(&mut self) -> Result<Option<Labelled<Vec<u8>>>, EgressError> {
        if self.truncated {
            return Ok(None);
        }

        let remaining = self.cap + 1 - self.read;
        let mut buffer = vec![0u8; self.chunk.min(remaining)];
        match self.reader.read(&mut buffer) {
            Ok(0) => Ok(None),
            Ok(n) => {
                self.read += n;
                buffer.truncate(n);
                if self.read > self.cap {
                    self.truncated = true;
                    buffer.truncate(n - (self.read - self.cap));
                    if buffer.is_empty() {
                        return Ok(None);
                    }
                }
                Ok(Some(Labelled::new(buffer, self.label)))
            }
            Err(e) => Err(body_failure(&self.requested, &e)),
        }
    }

    /// How many bytes [`Streamed::next_chunk`] has handed back so far.
    ///
    /// The stream's own count of what it moved, so a caller reporting a size reads a number and
    /// not the released bytes. The one byte past the cap that is read to learn the body was cut is
    /// never handed back and so is not counted.
    pub fn handed_back(&self) -> usize {
        self.read.min(self.cap)
    }

    /// Whether the cap stopped the read before the body ended.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

impl fmt::Debug for Streamed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // No body: it has not all arrived, and printing what has would expose labelled bytes.
        f.debug_struct("Streamed")
            .field("status", &self.status)
            .field("url", &self.requested)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// How much is read from a streaming body at a time.
///
/// Small enough that a reply appears to arrive as it is written rather than in visible jumps.
const STREAM_CHUNK_BYTES: usize = 1024;

/// How much is read at a time from a body that is going to a file.
const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;

/// A request to send.
#[derive(Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate answer the caller gives about one request"
)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// Headers attached only when the request target matches the socket of [`Request::url`].
    pub socket_headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// How long the reply may take, where the request says. Otherwise [`Timeouts::reply`].
    pub reply: Option<ReplyBound>,
    /// The longest gap between two pieces of the reply, where the request says. Otherwise
    /// [`Timeouts::idle`].
    pub idle: Option<Duration>,
    /// Whether a reply from this machine is waited on for as long as it takes. See
    /// [`Request::patient_on_this_machine`].
    pub patient_on_this_machine: bool,
    /// Whether a redirect in answer is a failure rather than a hop to follow. See
    /// [`Request::refusing_redirects`].
    pub redirects_refused: bool,
    /// Whether a non-success status carries the whole body with it, where it is short enough. See
    /// [`Request::reading_a_refusal`].
    pub refusal_read: bool,
    /// Whether the client certificate is presented to the host of [`Request::url`]. See
    /// [`Request::with_client_certificate`].
    pub client_certificate: bool,
    /// What the request is for, written on the diagnostic log line if it fails. See
    /// [`Request::for_purpose`].
    pub purpose: Purpose,
}

/// A request prints the names of its headers and never their values, since a value can be a
/// credential. The body is not printed either: it can carry one as well.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = |headers: &[(String, String)]| -> Vec<String> {
            headers.iter().map(|(name, _)| name.clone()).collect()
        };
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &names(&self.headers))
            .field("socket_headers", &names(&self.socket_headers))
            .field("body_bytes", &self.body.as_ref().map(Vec::len))
            .field("reply", &self.reply)
            .field("idle", &self.idle)
            .field("patient_on_this_machine", &self.patient_on_this_machine)
            .field("redirects_refused", &self.redirects_refused)
            .field("refusal_read", &self.refusal_read)
            .field("client_certificate", &self.client_certificate)
            .field("purpose", &self.purpose)
            .finish()
    }
}

/// How long a reply may take, stated by the request that asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyBound {
    /// The wait for the reply to begin, and then the whole of it: a reply written in full before
    /// any of it is sent.
    Whole(Duration),
    /// The reply from the moment it begins: a stream, whose first bytes are sent at once. The wait
    /// for them stays [`Timeouts::reply`], so a server that never answers is given up on no later
    /// than any other.
    Begun(Duration),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// What a request is for, from a list fixed in this source.
///
/// The caller chooses it, and it is written on the `net.fetch` diagnostic log line of a request that
/// fails ([DIAG-7](../../../docs/specs/diagnostic-log.md#DIAG-7)), so that a reader of the log can
/// tell which of a run's requests failed. It carries no data: a URL, a header, a body or anything a
/// server wrote is not a purpose, and nothing derives one from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A request whose caller states no purpose.
    Unlabelled,
    /// A model reply, or a turn's other request to a model service.
    Reply,
    /// The list of models a service or a local server offers.
    ModelListing,
    /// The list of models an account is offered, asked for at the route that answers for one
    /// account, which a gateway without it answers with 404.
    AccountModelListing,
    /// An embedding.
    Embedding,
    /// An image generated or edited.
    ImageGeneration,
    /// A page `fetch_url` retrieved.
    PageFetch,
    /// A file `download` saved.
    Download,
    /// A web search.
    WebSearch,
    /// A request to an image registry for the digest of an image.
    ImageRegistry,
    /// A call to an MCP server.
    McpCall,
    /// The discovery of an MCP server's sign-in metadata.
    McpSignIn,
    /// The check for a newer version.
    UpdateCheck,
    /// The count of a launch.
    UsagePing,
    /// A crash report sent.
    CrashReport,
}

impl Purpose {
    /// Every purpose, so a test can hold the words to their shape.
    pub const ALL: [Self; 15] = [
        Self::Unlabelled,
        Self::Reply,
        Self::ModelListing,
        Self::AccountModelListing,
        Self::Embedding,
        Self::ImageGeneration,
        Self::PageFetch,
        Self::Download,
        Self::WebSearch,
        Self::ImageRegistry,
        Self::McpCall,
        Self::McpSignIn,
        Self::UpdateCheck,
        Self::UsagePing,
        Self::CrashReport,
    ];

    /// The word the diagnostic log writes, in lower case letters and underscores.
    pub fn word(self) -> &'static str {
        match self {
            Self::Unlabelled => "unlabelled",
            Self::Reply => "reply",
            Self::ModelListing => "model_listing",
            Self::AccountModelListing => "account_model_listing",
            Self::Embedding => "embedding",
            Self::ImageGeneration => "image_generation",
            Self::PageFetch => "page_fetch",
            Self::Download => "download",
            Self::WebSearch => "web_search",
            Self::ImageRegistry => "image_registry",
            Self::McpCall => "mcp_call",
            Self::McpSignIn => "mcp_sign_in",
            Self::UpdateCheck => "update_check",
            Self::UsagePing => "usage_ping",
            Self::CrashReport => "crash_report",
        }
    }
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            socket_headers: Vec::new(),
            body: None,
            reply: None,
            idle: None,
            patient_on_this_machine: false,
            redirects_refused: false,
            refusal_read: false,
            client_certificate: false,
            purpose: Purpose::Unlabelled,
        }
    }

    pub fn post(url: impl Into<String>, body: Vec<u8>) -> Self {
        Self {
            method: Method::Post,
            url: url.into(),
            headers: Vec::new(),
            socket_headers: Vec::new(),
            body: Some(body),
            reply: None,
            idle: None,
            patient_on_this_machine: false,
            redirects_refused: false,
            refusal_read: false,
            client_certificate: false,
            purpose: Purpose::Unlabelled,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Add a header that is only sent when the target URL matches the socket of [`Request::url`].
    ///
    /// If a redirect hop leaves that socket, these headers are not sent, so credentials
    /// or server-scoped headers never leak to an unintended destination.
    pub fn socket_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.socket_headers.push((name.into(), value.into()));
        self
    }

    /// Say what the request is for, so that the diagnostic log line of a failure of it says too.
    ///
    /// The purpose stays with the request through every redirect hop. It is one of a fixed list
    /// and is the caller's, so the log line it is written on holds nothing a server chose.
    pub fn for_purpose(mut self, purpose: Purpose) -> Self {
        self.purpose = purpose;
        self
    }

    /// Present the client certificate the environment named (NET-11) to the host this request
    /// names, if that host asks for one.
    ///
    /// For a request to a model provider or its gateway, whose URL the person configured. Every
    /// other request, and every redirect hop to a socket other than [`Request::url`]'s, is sent on
    /// an agent that holds no certificate.
    pub fn with_client_certificate(mut self) -> Self {
        self.client_certificate = true;
        self
    }

    /// Give the reply `bound` rather than [`Timeouts::reply`], and no longer.
    ///
    /// For a caller that knows how long its reply can run. The gap allowed between two pieces of
    /// it stays [`Timeouts::idle`], because what that bound catches is the same connection
    /// whatever was asked for.
    pub fn reply_within(mut self, bound: Duration) -> Self {
        self.reply = Some(ReplyBound::Whole(bound));
        self
    }

    /// As [`Request::reply_within`], for a reply that begins at once and may then run for `bound`.
    pub fn stream_within(mut self, bound: Duration) -> Self {
        self.reply = Some(ReplyBound::Begun(bound));
        self
    }

    /// Allow `gap` between two pieces of the reply rather than [`Timeouts::idle`], in either
    /// direction.
    ///
    /// For a caller whose person stated how long a quiet reply is waited on. The gap is the only
    /// bound this moves: the wait for the reply to begin and the time the whole of it may take stay
    /// whatever [`Request::reply_within`], [`Request::stream_within`] or [`Timeouts::reply`] say, so a
    /// gap longer than those leaves the reply to be ended by them.
    pub fn idle_within(mut self, gap: Duration) -> Self {
        self.idle = Some(gap);
        self
    }

    /// Where the URL names this machine and no proxy carries it, wait on the reply for as long as
    /// it takes: no bound on its start, its length, or the gaps in it. Resolving and connecting
    /// keep theirs, and so does every hop past a redirect.
    ///
    /// Honoured only by [`Egress::fetch_streaming`] given a [`Cancel`], since a server here that
    /// never answers is then waited on until somebody stops it. The caller reading the stream has
    /// to look at the token between pieces for that to be true.
    pub fn patient_on_this_machine(mut self) -> Self {
        self.patient_on_this_machine = true;
        self
    }

    /// Answer a redirect with the status it came with, as [`EgressError::Status`], and send nothing
    /// to the address it names.
    ///
    /// For a request to a host nobody but this program chose, carrying a credential that host alone
    /// is meant to see ([CHATGPT-2](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-2)). A redirect
    /// re-sends the request, and a hop is a place a reply named.
    pub fn refusing_redirects(mut self) -> Self {
        self.redirects_refused = true;
        self
    }

    /// Hand back the whole body of a non-success reply in [`EgressError::Status`], where it is no
    /// longer than [`REFUSAL_BODY_BYTES`].
    ///
    /// For a request whose caller decides what to do from a code the service writes in its refusal,
    /// and compares it with a closed list of its own. This crate does not read the body: it is
    /// capped and labelled, as a body is, and handed back. The body is read with the reply, so it is
    /// bounded by the same waits and a caller that stops the request stops the read. One that is too
    /// long, or cannot be read, leaves the status alone, since the status is the fact that was
    /// received. Only the body of the URL the caller asked for is handed over: one a redirect led to
    /// is not, and neither is one to a request that waits without bound
    /// ([`Request::patient_on_this_machine`]). The caller that asks takes what it needs from the body
    /// and drops it, so a failure that carries one travels no further than the call that asked.
    pub fn reading_a_refusal(mut self) -> Self {
        self.refusal_read = true;
        self
    }

    /// Whether a reply with this status is a hop to follow rather than an answer.
    fn follows(&self, status: u16) -> bool {
        is_redirect(status) && !self.redirects_refused
    }
}

/// The one way out of the process.
pub struct Egress {
    agent: ureq::Agent,
    /// The same configuration, resolving through [`address::GuardedResolver`]. A fetch in flight is
    /// sent with this one and everything else with `agent`, so a local model endpoint on loopback
    /// is untouched.
    guarded: ureq::Agent,
    /// The same lookup, made by this crate for the host of a fetch in flight that a proxy carries.
    /// ureq resolves only the proxy's own host through an agent's resolver and leaves the target to
    /// the proxy, so `guarded` cannot classify the target there.
    target_guard: std::sync::Arc<address::GuardedResolver>,
    /// What the agent was configured with, so a request stating its own reply bound can have the
    /// phases that carry it worked out again the same way.
    timeouts: Timeouts,
    /// The agents that present the client certificate (NET-11), where the environment named one.
    /// Used only for a request that asks for it, to the socket it names.
    presenting: Option<std::sync::Mutex<Presenting>>,
    /// What the environment resolved to, kept to read the certificate and key again.
    transport: Transport,
    /// Builds the two agents for a pair, the same way [`Egress::resolving_through`] built the first.
    rebuild: Rebuild,
}

/// Builds the ordinary agent and the guarded one for a client pair.
type Rebuild = Box<dyn Fn(&transport::ClientPair) -> (ureq::Agent, ureq::Agent) + Send + Sync>;

/// The pair in use and the two agents built to present it.
struct Presenting {
    pair: transport::ClientPair,
    agent: ureq::Agent,
    guarded: ureq::Agent,
}

/// The two agents of one configuration: the one a backend's request goes out on, and the one that
/// resolves through [`address::GuardedResolver`] for a fetch in flight.
fn build_agents<R: ureq::unversioned::resolver::Resolver>(
    timeouts: Timeouts,
    builder: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    system: &impl Fn() -> R,
) -> (ureq::Agent, ureq::Agent) {
    // ureq gives a phase the earliest of its own deadline and the deadlines of the phases
    // before it (`Timeout::preceeding`, ureq 3.4 src/timings.rs), which its configuration
    // does not say. A number handed over here therefore bounds the phase it names *and* the
    // phases after it, so each one below covers every phase whose deadline it sets. Passing
    // `send` straight to the send phases instead would bound the wait for the reply by
    // `send`, and an endpoint that took longer than that to start answering would be
    // reported as a failed send and the request sent again.
    let config = builder
        // Redirects are handled here so each hop can be revalidated; letting the
        // client follow them silently would defeat the gate.
        .max_redirects(0)
        // A status is a reply, not a failure to get one. Left as ureq has it, every non-2xx
        // comes back as a transport error carrying the status in its text, so the status
        // check below never runs and nothing downstream can tell 403 from a dead socket:
        // a refused credential loses the sign-in that fixes it, and a 429 stops counting as
        // worth another attempt.
        .http_status_as_error(false)
        // Bounds connecting too, from the moment the name resolved.
        .timeout_resolve(Some(timeouts.resolve.max(timeouts.connect)))
        // Bounds the request going out too, from the moment the connection opened.
        .timeout_connect(Some(timeouts.connect.max(timeouts.send)))
        // Bounds the request body and then the wait for the reply too, both from the
        // moment the request headers went out.
        .timeout_send_request(Some(timeouts.send + timeouts.reply))
        // Bounds the wait for the reply too, from the moment the body went out, which is
        // the moment that wait begins.
        .timeout_send_body(Some(timeouts.reply))
        // ureq keeps checking this one while the body arrives, so it bounds the whole
        // reply rather than only its headers.
        .timeout_recv_response(Some(timeouts.reply))
        // Recomputed on every read, which is what makes it a gap rather than a total.
        .timeout_recv_body(Some(timeouts.idle))
        .build();
    let guarded = ureq::Agent::with_parts(
        config.clone(),
        ureq::unversioned::transport::DefaultConnector::default(),
        address::GuardedResolver::over(address::Lookup::new(system()), address::is_public),
    );
    let agent = ureq::Agent::with_parts(
        config,
        ureq::unversioned::transport::DefaultConnector::default(),
        address::Lookup::new(system()),
    );
    (agent, guarded)
}

impl Default for Egress {
    fn default() -> Self {
        Self::new()
    }
}

impl Egress {
    pub fn new() -> Self {
        Self::with_timeouts(Timeouts::default())
    }

    /// An egress for a request that carries a credential in the clear to this machine, the plain
    /// `http` request that mints a voice secret for a plain `ws` endpoint (NET-13).
    ///
    /// It never uses a proxy, whatever the environment or a settings file names and whatever
    /// `NO_PROXY` holds, empty included, because a proxy would be sent the credential. It resolves the
    /// host itself and refuses the request, before any connection, unless every address the host
    /// resolves to is loopback, an address written in the URL included. The refusal is
    /// [`EgressError::AddressRefused`], which for this egress means the host is not on this machine.
    /// It presents no client certificate. Only the destination is restricted: the policy gate still
    /// runs for every hop.
    pub fn direct_loopback() -> Self {
        Self::direct_loopback_through(
            Timeouts::default(),
            Transport::shared(),
            ureq::unversioned::resolver::DefaultResolver::default,
        )
    }

    /// As [`Egress::direct_loopback`], against the transport and the lookup the caller states, so a
    /// test can configure a proxy and say what a name resolves to.
    fn direct_loopback_through<R: ureq::unversioned::resolver::Resolver>(
        timeouts: Timeouts,
        transport: &Transport,
        system: impl Fn() -> R + Clone + Send + Sync + 'static,
    ) -> Self {
        let mut egress =
            Self::resolving_through(timeouts, &transport.without_proxy(), system.clone());
        let config = egress.agent.config().clone();
        let loopback_only = || {
            ureq::Agent::with_parts(
                config.clone(),
                ureq::unversioned::transport::DefaultConnector::default(),
                address::GuardedResolver::over_every_host(
                    address::Lookup::new(system()),
                    address::is_loopback,
                ),
            )
        };
        // Both agents: which one a request goes out on depends on whether a fetch is in flight, and
        // this egress is held to the same rule for either.
        egress.agent = loopback_only();
        egress.guarded = loopback_only();
        egress.presenting = None;
        egress
    }

    /// The gap between two pieces of a reply this egress allows where a request states none
    /// ([`Request::idle_within`]).
    pub fn idle(&self) -> Duration {
        self.timeouts.idle
    }

    /// As [`Egress::new`], with different bounds on how long a request may take.
    ///
    /// Exists so the bounds can be exercised in a test at a scale a test can wait for, and for the
    /// requests a start waits on before it has said anything: asking a local Ollama, LM Studio or
    /// llama-server what it serves (`bravebot_aichat::ollama`, `lm_studio` and `llama_server`).
    /// Every other request takes the defaults.
    pub fn with_timeouts(timeouts: Timeouts) -> Self {
        Self::with_transport(timeouts, Transport::shared())
    }

    /// As [`Egress::with_timeouts`], against trust roots and a proxy the caller states.
    ///
    /// Private, because the product has one answer to both and it is the environment's. A test
    /// states them so that what the environment resolves to can be pinned without setting a
    /// variable for every other test in the process.
    fn with_transport(timeouts: Timeouts, transport: &Transport) -> Self {
        Self::resolving_through(
            timeouts,
            transport,
            ureq::unversioned::resolver::DefaultResolver::default,
        )
    }

    /// As [`Egress::with_transport`], with the system's lookup replaced by what `system` makes,
    /// once for each of the two agents.
    ///
    /// Each agent still wraps it as the product does, so a test that makes `system` fail is
    /// reading how the product reports that failure and not a stand-in's.
    fn resolving_through<R: ureq::unversioned::resolver::Resolver>(
        timeouts: Timeouts,
        transport: &Transport,
        system: impl Fn() -> R + Send + Sync + 'static,
    ) -> Self {
        let (agent, guarded) = build_agents(timeouts, transport.agent_config_builder(), &system);
        let target_guard = std::sync::Arc::new(address::GuardedResolver::over(
            address::Lookup::new(system()),
            address::is_public,
        ));
        let held = transport.clone();
        let rebuild: Rebuild = Box::new(move |pair| {
            build_agents(
                timeouts,
                held.agent_config_builder_presenting(pair),
                &system,
            )
        });
        let presenting = transport.names_client_certificate().then(|| {
            let pair = transport.client_pair();
            let (agent, guarded) = rebuild(&pair);
            std::sync::Mutex::new(Presenting {
                pair,
                agent,
                guarded,
            })
        });
        Self {
            agent,
            guarded,
            target_guard,
            timeouts,
            presenting,
            transport: transport.clone(),
            rebuild,
        }
    }

    /// The agent for one hop of `request`: the one that presents the client certificate where the
    /// request asks for it and `url` is on the socket it names, and otherwise the one that holds
    /// none (NET-11). A redirect to another socket therefore never carries the certificate.
    fn agent_for_hop(&self, request: &Request, fetching: bool, url: &str) -> ureq::Agent {
        let declared = bravebot_core::url::socket_of(&request.url);
        let presents = request.client_certificate
            && declared.is_some()
            && declared == bravebot_core::url::socket_of(url);
        if let (true, Some(presenting)) = (presents, &self.presenting) {
            let held = presenting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            return if fetching && !self.proxied(url) {
                held.guarded.clone()
            } else {
                held.agent.clone()
            };
        }
        self.agent_for(fetching, url).clone()
    }

    /// Read the certificate and key again after a handshake that did not succeed, and say whether
    /// the pair changed, so that sending once more can differ from the first attempt (NET-11).
    ///
    /// A reading that cannot be used keeps the pair in use. The log names which of the two files
    /// could not be used, by its role and never its path or contents.
    fn refresh_client_pair(&self) -> bool {
        let Some(presenting) = &self.presenting else {
            return false;
        };
        let mut held = presenting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let reread = self.transport.reread_client_pair(&held.pair);
        for file in &reread.failed {
            bravebot_diag::info(
                "client_pair_reread_failed",
                &[
                    ("file", bravebot_diag::Field::word(file)),
                    ("reason", bravebot_diag::Field::word("unusable")),
                ],
            );
        }
        let changed = !reread.pair.same_as(&held.pair);
        bravebot_diag::info(
            "client_pair_reread",
            &[(
                "changed",
                bravebot_diag::Field::word(if changed { "yes" } else { "no" }),
            )],
        );
        if changed {
            let (agent, guarded) = (self.rebuild)(&reread.pair);
            *held = Presenting {
                pair: reread.pair,
                agent,
                guarded,
            };
        }
        changed
    }

    /// One hop, on the thread that calls this or on one it can walk away from.
    fn send_hop(
        &self,
        request: &Request,
        url: &str,
        patient: bool,
        fetching: bool,
        started: std::time::Instant,
        cancel: Option<&Cancel>,
    ) -> Result<Sent, EgressError> {
        match cancel {
            Some(cancel) => self.send_watching(request, url, patient, fetching, started, cancel),
            None => {
                let agent = self.agent_for_hop(request, fetching, url);
                if let Some(guard) = self.target_guard_for(fetching, url) {
                    check_target(&guard, &agent, self.timeouts, url)?;
                }
                send(&agent, self.timeouts, request, url, patient, started, None)
            }
        }
    }

    /// The lookup to classify `url`'s host with before the hop is sent, for a fetch in flight that
    /// a proxy carries. A hop that goes direct is classified by the lookup its agent makes, and a
    /// request that is not a fetch is not classified at all.
    fn target_guard_for(
        &self,
        fetching: bool,
        url: &str,
    ) -> Option<std::sync::Arc<address::GuardedResolver>> {
        (fetching && self.proxied(url)).then(|| self.target_guard.clone())
    }

    /// As built, with the lookup a fetch in flight makes replaced, so a test can state what a name
    /// resolves to without a name server.
    #[cfg(test)]
    fn guarded_by(mut self, resolver: address::GuardedResolver) -> Self {
        self.guarded = ureq::Agent::with_parts(
            self.agent.config().clone(),
            ureq::unversioned::transport::DefaultConnector::default(),
            resolver,
        );
        self
    }

    /// As built, with the lookup that classifies a proxied fetch's host replaced, so a test can
    /// state what a name resolves to behind a proxy without a name server.
    #[cfg(test)]
    fn target_guarded_by(mut self, resolver: address::GuardedResolver) -> Self {
        self.target_guard = std::sync::Arc::new(resolver);
        self
    }

    /// The agent for one request: the guarded one for a fetch in flight that no proxy stands in
    /// front of.
    ///
    /// A proxy resolves the target itself, and ureq resolves the proxy's own host through the
    /// resolver instead, so guarding that lookup would refuse a proxy on this machine and check
    /// nothing about the target. A fetch behind a proxy is classified by [`check_target`] before
    /// the hop is sent, and what that leaves unchecked is recorded in
    /// `docs/specs/tools/fetch-url.md`.
    fn agent_for(&self, fetching: bool, url: &str) -> &ureq::Agent {
        if fetching && !self.proxied(url) {
            &self.guarded
        } else {
            &self.agent
        }
    }

    /// Whether a proxy stands between this machine and `url`'s host.
    fn proxied(&self, url: &str) -> bool {
        let Ok(uri) = url.parse::<ureq::http::Uri>() else {
            return false;
        };
        self.agent
            .config()
            .proxy()
            .is_some_and(|proxy| !proxy.is_no_proxy(&uri))
    }

    /// Send a request, checking the policy before the initial URL and before every
    /// redirect hop.
    ///
    /// `label` is the label the response body carries. It comes from the caller's
    /// capability, not from anything the server says.
    pub fn fetch<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        request: Request,
        label: Label,
    ) -> Result<Response, EgressError> {
        self.fetch_watching(policy, request, label, None)
    }

    /// As [`Egress::fetch`], but abandonable while it waits.
    ///
    /// For a fetch a person is waiting on inside a turn they can stop. Every gate is the same one
    /// at the same point: the token decides how long this waits, never where the request may go or
    /// what its body is labelled.
    pub fn fetch_watching<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        request: Request,
        label: Label,
        cancel: Option<&Cancel>,
    ) -> Result<Response, EgressError> {
        // Never stoppable: the body is read to its end below, and a stop pressed meanwhile is not
        // acted on.
        let (status, content_type, reader) =
            self.fetch_checked(policy, &request, label, cancel, false)?;
        // The URL the caller asked for, not the one the body is arriving from: a redirect chain
        // ends somewhere a server chose, and this failure is reported to whoever asked.
        let (body, truncated) = read_capped(reader).map_err(|e| body_failure(&request.url, &e))?;

        Ok(Response {
            status,
            content_type,
            body: Labelled::new(body, label),
            truncated,
        })
    }

    /// As [`Egress::fetch`], but handing back the body to read as it arrives.
    ///
    /// Every gate is the same and runs at the same point: the policy is checked before the initial
    /// URL and before every redirect hop, before any body exists. What differs is only that the
    /// caller reads the body in pieces, so a long reply can be shown while it is still being
    /// written. The label is fixed here, from the caller's capability, so no piece of the stream
    /// can arrive better labelled than the whole would have been.
    pub fn fetch_streaming<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        request: Request,
        label: Label,
        cancel: Option<&Cancel>,
    ) -> Result<Streamed<'static>, EgressError> {
        let (status, content_type, reader) =
            self.fetch_checked(policy, &request, label, cancel, cancel.is_some())?;

        Ok(Streamed {
            status,
            content_type,
            requested: request.url.clone(),
            label,
            reader,
            read: 0,
            truncated: false,
            cap: MAX_RESPONSE_BYTES,
            chunk: STREAM_CHUNK_BYTES,
        })
    }

    /// Send, following and revalidating redirects, and return the body reader unread.
    ///
    /// The single place the gate is applied, so a streamed request cannot take a different path
    /// through the checks than a buffered one.
    ///
    /// Also the single place a failure past the first hop is reported from. Once a redirect has
    /// been followed, every URL the loop below holds is one a server wrote into a `Location`
    /// header, so each of the errors it can build names a place the caller never asked about.
    /// Rewriting them here rather than at each construction is what keeps that true: a new arm in
    /// there cannot forget a discipline it does not have to apply.
    ///
    /// A body that fails while it is read is reported from here too, by the reader this hands back,
    /// so a request that got past the status is written to the diagnostic log however its body is
    /// then read.
    #[expect(
        clippy::type_complexity,
        reason = "the status, content type and boxed body reader return together, and both callers destructure the tuple"
    )]
    fn fetch_checked<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        request: &Request,
        label: Label,
        cancel: Option<&Cancel>,
        stoppable: bool,
    ) -> Result<(u16, Option<String>, Box<dyn std::io::Read + Send>), EgressError> {
        let started = std::time::Instant::now();
        let mut redirected = false;
        let outcome = match self.follow(policy, request, label, cancel, stoppable, &mut redirected)
        {
            Err(error) if redirected => Err(error.into_a_failure_of(&request.url)),
            outcome => outcome,
        };
        if let Err(error) = &outcome {
            log_failure(
                &request.url,
                request.purpose,
                error,
                None,
                started.elapsed(),
            );
        }
        outcome.map(|(status, content_type, reader)| {
            let reader: Box<dyn std::io::Read + Send> = Box::new(LoggedBody {
                reader,
                url: request.url.clone(),
                purpose: request.purpose,
                status,
                started,
                cancel: cancel.cloned(),
                written: false,
            });
            (status, content_type, reader)
        })
    }

    /// Whether a connection to `url` would end on this machine: its host is one, and no proxy
    /// stands between.
    fn reaches_here(&self, url: &str) -> bool {
        let Ok(uri) = url.parse::<ureq::http::Uri>() else {
            return false;
        };
        !self.proxied(url) && uri.host().is_some_and(names_this_machine)
    }

    /// The redirect loop itself: send, revalidate, follow, and hand back the body reader unread.
    #[expect(
        clippy::type_complexity,
        reason = "the same status, content type and body reader tuple, destructured by fetch_checked, its one caller"
    )]
    fn follow<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        request: &Request,
        label: Label,
        cancel: Option<&Cancel>,
        stoppable: bool,
        redirected: &mut bool,
    ) -> Result<(u16, Option<String>, Box<dyn std::io::Read + Send>), EgressError> {
        // When the request began, which a failure the log records is timed from.
        let started = std::time::Instant::now();
        let mut url = request.url.clone();
        let mut hops = 0;
        let fetching = policy.fetch_in_flight();

        loop {
            require_http_scheme(&url)?;
            policy.before_network(&url)?;

            // The caller's URL only. A hop past it is somewhere a server named, and how long to
            // wait on it is not the server's to lengthen. And only a caller that can walk away from
            // the wait and the body both, since with no bound nothing else ends a server that hung.
            let patient = request.patient_on_this_machine
                && stoppable
                && hops == 0
                && self.reaches_here(&url);
            let response = self.send_hop(request, &url, patient, fetching, started, cancel);
            // A connection that did not get through, to a host this request presents the client
            // certificate to, may be the certificate rotating under it. Read the files again and
            // send once more only when they now hold a different pair.
            let response = match response {
                Err(EgressError::Transport { .. })
                    if request.client_certificate && hops == 0 && self.refresh_client_pair() =>
                {
                    self.send_hop(request, &url, patient, fetching, started, cancel)?
                }
                other => other?,
            };
            let status = response.status;

            if request.follows(status) {
                if hops >= MAX_REDIRECTS {
                    return Err(EgressError::TooManyRedirects {
                        url: request.url.clone(),
                    });
                }
                let location = response
                    .location
                    .ok_or_else(|| EgressError::MissingLocation { url: url.clone() })?;
                // Resolved against the current URL so a relative Location is checked
                // as the absolute URL it will actually resolve to.
                url = resolve(&url, &location)?;
                hops += 1;
                *redirected = true;
                continue;
            }

            if !(200..300).contains(&status) {
                return Err(EgressError::Status {
                    url,
                    status,
                    retry_after: response.retry_after,
                    body: response.refusal.map(|whole| Labelled::new(whole, label)),
                });
            }

            return Ok((status, response.content_type, response.reader));
        }
    }

    /// One hop, sent on a thread this one can walk away from when the caller says to stop.
    ///
    /// The wait before a reply begins is the longest one in a turn and the least interruptible:
    /// name resolution, the connection, the request going out and the endpoint's first byte all
    /// happen inside a single call that cannot be asked to return. Left on this thread, a stop
    /// pressed while an endpoint is still quiet could not be noticed until it answered or the
    /// bound on the reply ran out, which is ten minutes or more.
    ///
    /// Nothing on the other thread holds a policy or a workspace: every gate has been passed
    /// before it starts, and it sends bytes and hands back a reader. So a request walked away
    /// from leaves a socket to be closed when the far end finishes or the connection times out,
    /// and nothing else.
    fn send_watching(
        &self,
        request: &Request,
        url: &str,
        patient: bool,
        fetching: bool,
        started: std::time::Instant,
        cancel: &Cancel,
    ) -> Result<Sent, EgressError> {
        let (answered, waiting) = std::sync::mpsc::channel();
        let (agent, hop, target) = (
            self.agent_for_hop(request, fetching, url),
            request.clone(),
            url.to_string(),
        );
        let guard = self.target_guard_for(fetching, url);
        let timeouts = self.timeouts;
        let stop = cancel.clone();
        std::thread::spawn(move || {
            // The lookup is made here with the request, since it waits as long as any other part
            // of one and a stop must not have to wait for it.
            let outcome = match &guard {
                Some(guard) => check_target(guard, &agent, timeouts, &target),
                None => Ok(()),
            }
            .and_then(|()| {
                send(
                    &agent,
                    timeouts,
                    &hop,
                    &target,
                    patient,
                    started,
                    Some(&stop),
                )
            });
            // A send that fails means the caller stopped, so there is nobody left to answer.
            let _ = answered.send(outcome);
        });

        loop {
            if cancel.is_cancelled() {
                return Err(EgressError::Stopped {
                    url: url.to_string(),
                });
            }
            match waiting.recv_timeout(STOP_CHECK) {
                Ok(sent) => return sent,
                // Nothing has arrived yet, which is the whole point of waiting with a limit.
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                // The thread is gone without having answered, which only a panic leaves behind.
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(EgressError::Transport {
                        url: url.to_string(),
                        detail: "the request ended without a reply".to_string(),
                        transient: false,
                        cause: None,
                    });
                }
            }
        }
    }
}

/// Refuse a hop to a host that resolves, from this machine, to an address that is not public.
///
/// For a hop a proxy carries, where the agent's own lookup is of the proxy. The proxy looks the
/// host up again, so this is a check of the name as this machine sees it and does not pin what the
/// proxy connects to. A lookup that fails, or that does not finish in time, is left to the proxy:
/// a network that reaches the world only through one need not resolve the world's names, and a
/// name it cannot resolve has no answer to classify.
fn check_target(
    guard: &address::GuardedResolver,
    agent: &ureq::Agent,
    timeouts: Timeouts,
    url: &str,
) -> Result<(), EgressError> {
    use ureq::unversioned::resolver::Resolver;
    use ureq::unversioned::transport::{NextTimeout, time::Duration as Bound};

    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return Ok(());
    };
    let bound = NextTimeout {
        after: Bound::Exact(timeouts.resolve),
        reason: ureq::Timeout::Resolve,
    };
    match guard.resolve(&uri, agent.config(), bound) {
        Err(error) if address::is_refusal(&error) => Err(EgressError::AddressRefused {
            url: url.to_string(),
        }),
        _ => Ok(()),
    }
}

/// What one hop answers with.
struct Sent {
    status: u16,
    location: Option<String>,
    content_type: Option<String>,
    reader: Box<dyn std::io::Read + Send>,
    /// The wait the server asked for.
    retry_after: Option<Duration>,
    /// The whole body of a refusal, for a request that asked for it and got one.
    refusal: Option<Vec<u8>>,
}

/// One hop, on whichever thread calls it.
///
/// Owns nothing of the caller's, so the whole of it can be handed to a thread that is allowed to
/// outlive the wait for it. `started` is when the request began, which a failure the log records is
/// timed from, and `stopped_by` is the caller's token where there is one: a read that fails after a
/// person stopped the request is a stop, which the log does not count.
fn send(
    agent: &ureq::Agent,
    timeouts: Timeouts,
    request: &Request,
    url: &str,
    patient: bool,
    started: std::time::Instant,
    stopped_by: Option<&Cancel>,
) -> Result<Sent, EgressError> {
    let declared_socket = bravebot_core::url::socket_of(&request.url);
    let current_socket = bravebot_core::url::socket_of(url);
    let on_declared_socket = declared_socket.is_some() && declared_socket == current_socket;

    let headers = request
        .headers
        .iter()
        .filter(|(name, _)| on_declared_socket || !name.eq_ignore_ascii_case("authorization"))
        .chain(request.socket_headers.iter().filter(|_| on_declared_socket));

    // GET and POST builders have different types in ureq, so the header loop is
    // repeated rather than abstracted over them.
    let result = match request.method {
        Method::Get => {
            let mut builder = agent.get(url);
            for (name, value) in headers {
                builder = builder.header(name, value);
            }
            within(builder, timeouts, request, patient).call()
        }
        Method::Post => {
            let mut builder = agent.post(url);
            for (name, value) in headers {
                builder = builder.header(name, value);
            }
            let builder = within(builder, timeouts, request, patient);
            match &request.body {
                Some(bytes) => builder.send(&bytes[..]),
                None => builder.send_empty(),
            }
        }
    };

    let response = match result {
        Ok(r) => r,
        // A redirect with max_redirects(0) is returned as a response, not an
        // error, so anything here is a genuine transport failure.
        // A reply asked for whole is written before any of it is sent, so its deadline can pass
        // while its headers are still awaited, and it was being written then as surely as one cut
        // part way. Any other reply that never began is the connection's.
        Err(ureq::Error::Timeout(ureq::Timeout::RecvResponse))
            if matches!(request.reply, Some(ReplyBound::Whole(_))) =>
        {
            return Err(EgressError::OutOfTime {
                url: url.to_string(),
            });
        }
        Err(e) if address::is_refusal(&e) => {
            return Err(EgressError::AddressRefused {
                url: url.to_string(),
            });
        }
        Err(e) => {
            return Err(EgressError::Transport {
                url: url.to_string(),
                detail: call_failure(&e).to_string(),
                transient: is_transient_call(&e),
                cause: Some(cause_of_call(&e)),
            });
        }
    };

    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let location = header("location");
    let content_type = header("content-type");
    let retry_after =
        header("retry-after").and_then(|value| retry_after(&value, SystemTime::now()));

    let mut reader: Box<dyn std::io::Read + Send> = Box::new(response.into_body().into_reader());
    // Read here, with the reply, so that it is on the thread a stop abandons and under the bounds
    // the body of any reply is under. Only the body of the URL the caller asked for is handed over,
    // so a body a redirect led to is never taken for that host's, and a redirect that is followed has
    // no use for one. A request that waits without bound hands none over either, since a stop would
    // leave this read blocked.
    let asked = request.refusal_read
        && url == request.url
        && !patient
        && !(200..300).contains(&status)
        && !request.follows(status);
    let refusal = if asked {
        match read_refusal(&mut reader) {
            Ok(whole) => whole,
            // The status is the failure, and the log says that its body was not had, as it says
            // of any body that fails while it is read. Against the URL the caller asked for, which
            // is not necessarily the one this hop went to.
            Err(error) => {
                if !stopped_by.is_some_and(Cancel::is_cancelled) {
                    log_failure(
                        &request.url,
                        request.purpose,
                        &body_failure(&request.url, &error),
                        Some(status),
                        started.elapsed(),
                    );
                }
                None
            }
        }
    } else {
        None
    };

    Ok(Sent {
        status,
        location,
        content_type,
        reader,
        retry_after,
        refusal,
    })
}

/// `builder` with the bounds the request states on its reply, where it states any.
///
/// A whole reply sets the same three phases [`Egress::with_transport`] sets from
/// [`Timeouts::reply`], for the reason given there: each bounds the phases after it, so leaving one
/// at the agent's figure would cut the reply off there. The body's is `send` longer than the
/// reply's, so the wait for the reply ends on the reply's own bound and is named for it, which is
/// what [`send`] tells a reply out of time from a request that did not get through by. A begun one
/// sets only the last, which ureq counts from the headers arriving, and the two before it keep the
/// wait for them at the agent's.
///
/// A request that states its own gap between two pieces of the reply sets the body's bound alone,
/// which ureq counts afresh on every read and carries into no other phase.
///
/// A patient one lifts every bound from the request going out onwards, since each carries into the
/// phases after it. Connecting keeps its bound, which carries only into sending the headers.
fn within<B>(
    builder: ureq::RequestBuilder<B>,
    timeouts: Timeouts,
    request: &Request,
    patient: bool,
) -> ureq::RequestBuilder<B> {
    if patient {
        return builder
            .config()
            .timeout_send_request(None)
            .timeout_send_body(None)
            .timeout_recv_response(None)
            .timeout_recv_body(None)
            .build();
    }
    let builder = match request.idle {
        Some(gap) => builder.config().timeout_recv_body(Some(gap)).build(),
        None => builder,
    };
    match request.reply {
        None => builder,
        Some(ReplyBound::Whole(bound)) => builder
            .config()
            .timeout_send_request(Some(timeouts.send + bound))
            .timeout_send_body(Some(timeouts.send + bound))
            .timeout_recv_response(Some(bound))
            .build(),
        Some(ReplyBound::Begun(bound)) => {
            builder.config().timeout_recv_response(Some(bound)).build()
        }
    }
}

/// Writes a failed request to the diagnostic log: the host asked, what the caller said the request
/// was for, what kind of failure, the status where there was one, and how long it took. The URL is
/// the caller's, never a redirect target, and only its host is kept; the failure's own text can
/// carry what a server said, so it is not.
///
/// `replied` is the status a reply began with, for a failure that came after it began.
fn log_failure(
    url: &str,
    purpose: Purpose,
    error: &EgressError,
    replied: Option<u16>,
    elapsed: Duration,
) {
    if let Some(mut fields) = failure_fields(url, purpose, error, elapsed) {
        if let Some(status) = replied {
            fields.push(("status", bravebot_diag::Field::num(status)));
        }
        bravebot_diag::error("net.fetch", &fields);
    }
}

/// What a failed request is recorded as, or `None` for a stop: a person ending a run is not a
/// failure, and logging it would leave a file for a run that went wrong nowhere.
fn failure_fields(
    url: &str,
    purpose: Purpose,
    error: &EgressError,
    elapsed: Duration,
) -> Option<Vec<(&'static str, bravebot_diag::Field)>> {
    let (kind, status) = match error {
        EgressError::Denied(_) => ("denied", None),
        EgressError::TooManyRedirects { .. } => ("too_many_redirects", None),
        EgressError::MissingLocation { .. } => ("missing_location", None),
        EgressError::InvalidUrl { .. } => ("invalid_url", None),
        EgressError::InsecureRedirect { .. } => ("insecure_redirect", None),
        EgressError::AddressRefused { .. } => ("address_refused", None),
        EgressError::Transport { .. } => ("transport", None),
        EgressError::OutOfTime { .. } => ("out_of_time", None),
        EgressError::Status { status, .. } => ("status", Some(*status)),
        EgressError::Stopped { .. } => return None,
    };
    let mut fields = vec![
        ("host", bravebot_diag::Field::host(url)),
        ("kind", bravebot_diag::Field::word(kind)),
        ("purpose", bravebot_diag::Field::word(purpose.word())),
        ("transient", bravebot_diag::Field::num(error.is_transient())),
        ("elapsed_ms", bravebot_diag::Field::num(elapsed.as_millis())),
    ];
    if let Some(status) = status {
        fields.push(("status", bravebot_diag::Field::num(status)));
    }
    Some(fields)
}

/// How often a thread waiting on a reply looks at whether the caller has stopped.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// Whether a failure to send or to read the reply is worth another attempt.
///
/// Everything here is the connection giving out: a timeout, a socket that went away, a network
/// that is down, a name that did not resolve because the machine's network was not up yet. A
/// protocol error or a malformed URL is the request being wrong, and sending it again would be
/// wrong again.
///
/// A name that failed to resolve is [`ureq::Error::HostNotFound`] by the time it gets here, because
/// [`address::Lookup`] reports it so: ureq's own error for it is an I/O error of a kind that
/// [`is_transient_io`] cannot name.
fn is_transient_call(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Timeout(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => true,
        ureq::Error::Io(e) => is_transient_io(e),
        _ => false,
    }
}

/// What a read of a reply's body that failed is reported as.
///
/// ureq names the reply's own deadline, [`Timeouts::reply`] or the bound its request stated, as
/// the wait for the response, which it keeps counting from the headers while the body arrives. Any
/// other failure, the gap bound among them, is the connection's.
///
/// ureq wraps the gap bound ([`ureq::Timeout::RecvBody`]) in an I/O error of kind `Other`, which
/// [`is_transient_io`] does not name, so a wrapped ureq error is classified by its variant as a
/// failed call is. An I/O error that wraps nothing keeps being classified by its kind alone.
fn body_failure(url: &str, error: &std::io::Error) -> EgressError {
    let cause = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>());
    if matches!(
        cause,
        Some(ureq::Error::Timeout(ureq::Timeout::RecvResponse))
    ) {
        return EgressError::OutOfTime {
            url: url.to_string(),
        };
    }
    EgressError::Transport {
        url: url.to_string(),
        detail: cause
            .map_or_else(|| io_failure(error), call_failure)
            .to_string(),
        transient: is_transient_io(error) || cause.is_some_and(is_transient_call),
        cause: Some(cause.map_or(TransportCause::Connection, cause_of_call)),
    }
}

/// Which part of a request a failed call ended, by the variant of the transport's error and
/// never its text.
///
/// ureq names the bound on the wait for a reply to begin [`ureq::Timeout::RecvResponse`] and the
/// gap between two pieces of a reply that is arriving [`ureq::Timeout::RecvBody`]. Every other
/// failure, the bounds on resolving, connecting and sending among them, is the connection's.
fn cause_of_call(error: &ureq::Error) -> TransportCause {
    match error {
        ureq::Error::Timeout(ureq::Timeout::RecvResponse) => TransportCause::Begin,
        ureq::Error::Timeout(ureq::Timeout::RecvBody) => TransportCause::IdleGap,
        _ => TransportCause::Connection,
    }
}

/// A reply's body reader that writes a failed read to the diagnostic log as it fails.
///
/// The request that owns the body got past `fetch_checked` on a 2xx status, so nothing there saw
/// what became of the rest of it. Writing the failure here covers a body read whole and one read
/// in pieces without either having to remember to, and the kind written is the one the caller is
/// told because both come from [`body_failure`].
struct LoggedBody {
    reader: Box<dyn std::io::Read + Send>,
    /// The URL the caller asked for, which is not necessarily the one the body is arriving from.
    url: String,
    /// What the caller said the request is for, which the failure names.
    purpose: Purpose,
    /// The status the reply began with, which the failure names.
    status: u16,
    /// When the request began, which the failure is timed from.
    started: std::time::Instant,
    /// The caller's token. A read that ends after a person stopped the request is a stop, whatever
    /// ended it, and DIAG-7 does not count a stopped request as a failure.
    cancel: Option<Cancel>,
    /// Whether the failure is written already, so a caller that reads again after it adds no line.
    written: bool,
}

impl std::io::Read for LoggedBody {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        // An interrupted read is repeated, as `Read` says to, so it is never where a body failed
        // and the caller is never told it was.
        let read = loop {
            match self.reader.read(buffer) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                read => break read,
            }
        };
        if let Err(error) = &read
            && !self.written
            && !self.cancel.as_ref().is_some_and(Cancel::is_cancelled)
        {
            self.written = true;
            log_failure(
                &self.url,
                self.purpose,
                &body_failure(&self.url, error),
                Some(self.status),
                self.started.elapsed(),
            );
        }
        read
    }
}

/// The sentence a failed call is reported as, chosen by which failure it was.
///
/// The transport's own text for a failure is never used: a TLS handshake that fails on the name
/// prints every name the server's certificate presented, and ureq quotes back a URI it could not
/// use, so that text is the server's, and a failure's text reaches the planner as the driver's own
/// words. Matching on the variant reads nothing a server wrote.
fn call_failure(error: &ureq::Error) -> &'static str {
    match error {
        ureq::Error::Timeout(_) => "the request timed out",
        ureq::Error::HostNotFound => "the host could not be found",
        ureq::Error::ConnectionFailed => "the connection could not be made",
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) => {
            "the TLS handshake failed"
        }
        ureq::Error::Io(e) => io_failure(e),
        _ => "the request did not complete",
    }
}

/// The same for a failure of the connection, by the kind of I/O error and never its message.
///
/// A rustls error that reaches the caller as an I/O error is `InvalidData`, which is also what a
/// reply that could not be parsed is, so that kind says only that what came back was unusable.
fn io_failure(error: &std::io::Error) -> &'static str {
    use std::io::ErrorKind::*;
    match error.kind() {
        TimedOut => "the request timed out",
        ConnectionRefused => "the connection was refused",
        ConnectionReset | ConnectionAborted | BrokenPipe => "the connection was reset",
        UnexpectedEof => "the connection closed before the reply was complete",
        InvalidData => "the reply could not be used, or the TLS handshake failed",
        _ => "the connection failed",
    }
}

fn is_transient_io(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        error.kind(),
        TimedOut
            | Interrupted
            | UnexpectedEof
            | ConnectionReset
            | ConnectionAborted
            | BrokenPipe
            | NotConnected
            | WouldBlock
            | NetworkUnreachable
            | HostUnreachable
            | NetworkDown
    )
}

fn is_redirect(status: u16) -> bool {
    (300..400).contains(&status)
}

/// Whether a URL's host is this machine: `localhost` or a loopback address.
///
/// No other name, since what one resolves to is up to whoever answers the lookup. A bracketed IPv6
/// literal is read without its brackets, and an IPv4-mapped loopback address counts.
pub fn names_this_machine(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.to_canonical().is_loopback())
}

/// Reject anything that is not http(s) before it reaches the client, so a `file://` or
/// similar cannot be used to read local data through the network path.
///
/// The test is `bravebot_core::url::is_http`, which the tools that fetch or download run before
/// anybody is asked, so the question and the egress accept the same URLs.
fn require_http_scheme(url: &str) -> Result<(), EgressError> {
    if bravebot_core::url::is_http(url) {
        return Ok(());
    }
    Err(EgressError::InvalidUrl {
        url: url.to_string(),
        detail: "only http and https are permitted".into(),
    })
}

/// Resolve a `Location` value against the URL it came from, refusing one that leaves TLS.
///
/// The one way a hop is computed, so a chain cannot advance without being held to the transport the
/// hop before it used. `send` re-sends the whole request on every hop, headers and body alike, so a
/// hop out of https would put what the one before it carried on the wire in the clear.
///
/// The refusal reads the URL that was produced rather than the `Location` that produced it, because
/// each of the four forms below yields a scheme by a different route and only one of them states one
/// at all. Checking the result holds every form, including any added later.
fn resolve(base: &str, location: &str) -> Result<String, EgressError> {
    let next = join(base, location)?;
    if base.starts_with("https://") && !next.starts_with("https://") {
        return Err(EgressError::InsecureRedirect {
            // The URL the request is on, never the one a server named: past the first hop that
            // string would be a server's own bytes.
            url: base.to_string(),
        });
    }
    Ok(next)
}

/// A `Location` value as the absolute URL it resolves to.
///
/// Handles absolute, scheme-relative, path-absolute, and relative forms, because a
/// server can use any of them and each must be checked as the absolute URL it becomes.
fn join(base: &str, location: &str) -> Result<String, EgressError> {
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_string());
    }

    let separator = base.find("://").ok_or_else(|| EgressError::InvalidUrl {
        url: base.to_string(),
        detail: "no scheme".into(),
    })?;
    // Scheme without its "://", then everything after it.
    let scheme = &base[..separator];
    let rest = &base[separator + 3..];
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];

    // "//host/path" keeps the current scheme but replaces the authority.
    if let Some(host_and_path) = location.strip_prefix("//") {
        return Ok(format!("{scheme}://{host_and_path}"));
    }

    if location.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{location}"));
    }

    let path = &rest[authority_end..];
    let parent = match path.rfind('/') {
        Some(index) => &path[..=index],
        None => "/",
    };
    Ok(format!("{scheme}://{authority}{parent}{location}"))
}

/// Read at most [`MAX_RESPONSE_BYTES`], reporting whether the cap was hit.
///
/// Truncation is size hygiene, not filtering: nothing is inspected, and the caller
/// still receives the bytes labelled.
///
/// A read that fails is an error rather than a short body. The two are indistinguishable once
/// the bytes are handed back, and treating a cut-off reply as a complete one turns a transport
/// failure into whatever the truncated bytes happen to parse as.
fn read_capped(reader: Box<dyn std::io::Read>) -> Result<(Vec<u8>, bool), std::io::Error> {
    read_up_to(reader, MAX_RESPONSE_BYTES)
}

/// `reader` to its end, cut at `cap` bytes, and whether it was cut.
fn read_up_to(
    mut reader: impl std::io::Read,
    cap: usize,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    use std::io::Read;
    let mut buffer = Vec::new();
    let mut limited = reader.by_ref().take(cap as u64 + 1);
    limited.read_to_end(&mut buffer)?;

    if buffer.len() > cap {
        buffer.truncate(cap);
        return Ok((buffer, true));
    }
    Ok((buffer, false))
}

/// The whole body of a non-success reply, or `None` where it is longer than [`REFUSAL_BODY_BYTES`].
fn read_refusal(reader: impl std::io::Read) -> Result<Option<Vec<u8>>, std::io::Error> {
    let (body, cut) = read_up_to(reader, REFUSAL_BODY_BYTES)?;
    Ok((!cut).then_some(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serialises the tests that read the process-wide diagnostic log.
    static DIAG_LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The one way out is built from the shared transport, so the certificate authorities and the
    /// proxy a machine states reach the gated path rather than only whichever client happened to
    /// be configured with them. A client built from the library's own defaults here would leave
    /// every agent request on a different trust set from the rest of the process.
    #[test]
    fn the_one_way_out_is_built_against_the_stated_transport_rather_than_a_default_client() {
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, Some("http://proxy.corp:3128"), None),
        );

        let config = egress.agent.config();
        assert_eq!(config.proxy().map(|proxy| proxy.port()), Some(3128));
        assert!(matches!(
            config.tls_config().root_certs(),
            ureq::tls::RootCerts::WebPki
        ));
    }

    /// `url` as the client reads it, written out in full with the port it connects to, or `None`
    /// where the client cannot read it, has no host to connect to, or has no default port for its
    /// scheme.
    fn as_the_client_reads(url: &str) -> Option<String> {
        let uri: ureq::http::Uri = url.parse().ok()?;
        let scheme = uri.scheme_str()?.to_ascii_lowercase();
        let default = match scheme.as_str() {
            "http" => 80,
            "https" => 443,
            _ => return None,
        };
        let port = uri.port_u16().unwrap_or(default);
        let host = uri
            .host()
            .filter(|host| !host.is_empty())?
            .to_ascii_lowercase();
        Some(format!("{scheme}://{host}:{port}/"))
    }

    /// Whether a hop left the declared socket is decided by `socket_of`, and where the bytes go is
    /// decided by the client's parser. The two have to read one port from one url, so each url
    /// here is read by the client as well: a url the client reads a port from keeps that port in
    /// its socket, and a url it reads none from, although a `:` follows the host, names no socket
    /// for a comparison to find equal to another that names none.
    #[test]
    fn a_socket_is_the_one_the_client_connects_to() {
        for url in [
            "http://h/a",
            "https://h/a",
            "HTTP://H:00080/c",
            "http://h:0080/a",
            "http://h:65535/a",
            "http://h:065535/b",
            "https://[::1]/x",
            "http://[::1]:8080/x",
            "http://u@h:81/a",
            "http://h:81@h2:82/a",
            "http://h:80?x=1",
        ] {
            let read = as_the_client_reads(url).expect("the client reads the url");
            let socket = bravebot_core::url::socket_of(url);
            assert!(socket.is_some(), "{url}");
            assert_eq!(
                socket,
                bravebot_core::url::socket_of(&read),
                "{url} is not the socket the client connects to"
            );
        }

        for url in [
            "http://127.0.0.1:/a",
            "https://127.0.0.1:/b",
            "http://h:abc/a",
            "http://h:99999/a",
            "http://h:65536/a",
            "http://h:-80/a",
            "http://h: 80/a",
            "http://h:8o/a",
            "http://h:80:90/a",
            "http://h:?x=1",
            "http://[::1]:/a",
            "http://[::1]:abc/a",
            "http://[::1]:99999/a",
            "http://[::1]8080/a",
            "http://[::1/a",
        ] {
            let read = url
                .parse::<ureq::http::Uri>()
                .ok()
                .and_then(|uri| uri.port_u16());
            assert_eq!(read, None, "the client reads a port from {url}");
            assert_eq!(bravebot_core::url::socket_of(url), None, "{url}");
        }
    }

    /// The rows above are the ones that went wrong. This is every combination of the pieces an
    /// authority is written from, so a url nobody thought to list is held to the same thing: where
    /// the client reads a url and a socket is reported for it, they are the same socket, and a url
    /// the client reads with no port or a plain one always has a socket.
    #[test]
    fn no_url_the_client_reads_is_given_a_socket_it_does_not_connect_to() {
        let schemes = ["http", "HTTPS", "ws", "ftp"];
        let users = ["", "u@", "u:p@", "u@v@"];
        // Whether each piece is written plainly: a host with nothing after it but a port, and a
        // port that is none or digits that fit. Only a url written that way is owed a socket.
        let hosts = [
            ("h", true),
            ("H", true),
            ("[::1]", true),
            ("[::1", false),
            ("::1", false),
            ("", false),
            ("[::1]x", false),
            ("[]", false),
            ("h%41", false),
        ];
        let ports = [
            ("", true),
            (":", false),
            (":80", true),
            (":0", true),
            (":+1", false),
            (":x", false),
            (":65536", false),
            (":1:2", false),
            (":080", true),
            (":443", true),
        ];
        let rests = ["", "/p", "?q@z:9", "#f"];

        let (mut compared, mut owed) = (0, 0);
        for scheme in schemes {
            for user in users {
                for (host, plain_host) in hosts {
                    for (port, plain_port) in ports {
                        for rest in rests {
                            let plain = plain_host && plain_port;
                            let url = format!("{scheme}://{user}{host}{port}{rest}");
                            let socket = bravebot_core::url::socket_of(&url);
                            if matches!(scheme, "ws" | "ftp") {
                                assert_eq!(socket, None, "{url} is not one the client connects to");
                            }
                            let Some(read) = as_the_client_reads(&url) else {
                                continue;
                            };
                            if plain {
                                owed += 1;
                                assert!(socket.is_some(), "{url} is read by the client");
                            }
                            if let Some(socket) = socket {
                                compared += 1;
                                assert_eq!(
                                    Some(socket),
                                    bravebot_core::url::socket_of(&read),
                                    "{url} is not the socket the client connects to"
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(
            compared > 100 && owed > 100,
            "{compared} compared, {owed} owed a socket"
        );
    }

    /// A browser's parser reads `\` in an `http` or `https` authority as `/`, so
    /// `https://evil.test\@good.brave.com/` goes to `evil.test` there and a reader that ends the
    /// authority only at `/`, `?` and `#` would name `good.brave.com`. A gate that compared that
    /// name would approve a request to another host. The client is the one that connects, so each
    /// url here is either one it will not parse, which sends nothing, or one whose host is the
    /// name `host_of` reports.
    #[test]
    fn a_backslash_does_not_make_the_gate_read_another_host_than_the_client() {
        let mut refused = 0;
        for url in [
            "https://evil.test\\@good.brave.com/",
            "https://evil.test\\.brave.com/",
            "https://evil.test\\good.brave.com",
            "http://evil.test\\?@good.brave.com/",
            "http://evil.test\\#@good.brave.com/",
            "https://good.brave.com\\@evil.test/",
            "https://u@evil.test\\@good.brave.com/",
            "https://evil.test%5C@good.brave.com/",
            "https://good.brave.com/\\@evil.test/",
        ] {
            let Some(uri) = url.parse::<ureq::http::Uri>().ok() else {
                refused += 1;
                continue;
            };
            assert_eq!(
                bravebot_core::url::host_of(url),
                uri.host().map(str::to_ascii_lowercase),
                "{url} is read as another host than the client connects to"
            );
        }
        assert!(refused > 0, "no url here is one the client refuses");
    }

    /// Only a connection that ends here is waited on without bounds. A name that merely sounds
    /// local, or an address on the local network, is another machine that can go quiet for good.
    #[test]
    fn only_this_machine_is_this_machine() {
        let direct = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        );
        for here in [
            "http://localhost:11434/v1/chat/completions",
            "http://LOCALHOST:11434",
            "http://127.0.0.1:11434",
            "http://127.1.2.3",
            "http://[::1]:11434",
            "http://[::ffff:127.0.0.1]:11434",
            "https://localhost/v1",
        ] {
            assert!(direct.reaches_here(here), "{here}");
        }
        for elsewhere in [
            "https://api.example.com/v1",
            "http://192.168.1.20:11434",
            "http://10.0.0.1",
            "http://localhost.example.com",
            "http://mylocalhost:11434",
            "http://0.0.0.0:11434",
            "http://[::]:11434",
            "not a url",
        ] {
            assert!(!direct.reaches_here(elsewhere), "{elsewhere}");
        }

        // Through a proxy the connection ends at the proxy, wherever the URL points.
        let proxied = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, Some("http://proxy.corp:3128"), None),
        );
        assert!(!proxied.reaches_here("http://localhost:11434/v1"));
        assert!(!proxied.reaches_here("http://127.0.0.1:11434/v1"));
    }

    /// A URL naming this machine does not make a request patient when a proxy carries it, because
    /// the proxy is another machine that can go quiet for good. The proxy here answers after a
    /// silence longer than the reply bound, so the ask being honoured lets that answer through.
    #[test]
    fn a_request_through_a_proxy_keeps_its_bounds_when_it_asks_to_be_patient() {
        use std::io::{BufRead, BufReader, Read, Write};

        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback");
        let proxy = format!(
            "http://127.0.0.1:{}",
            listener.local_addr().expect("addr").port()
        );
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            // The client tunnels through the proxy: it asks for a CONNECT, is told it has one, and
            // then sends the request it means.
            loop {
                let mut line = String::new();
                let mut length = 0;
                let mut first = None;
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    if first.is_none() {
                        first = Some(line.clone());
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let Some(first) = first else {
                    return;
                };
                let _ = reader.read_exact(&mut vec![0; length]);
                if first.starts_with("CONNECT") {
                    let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                    continue;
                }
                std::thread::sleep(Duration::from_millis(800));
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                );
                return;
            }
        });

        let egress = Egress::with_transport(
            Timeouts {
                reply: Duration::from_millis(300),
                idle: Duration::from_millis(300),
                ..Timeouts::default()
            },
            &Transport::stated(TrustRoots::Bundled, Some(&proxy), None),
        );
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "fetch a page");
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        )
        .expect("policy begins");

        let outcome = egress
            .fetch_streaming(
                &mut policy,
                Request::post("http://localhost:9/v1", b"{}".to_vec()).patient_on_this_machine(),
                Label::untrusted_public(),
                Some(&Cancel::new()),
            )
            .map(|_| ());
        assert!(
            matches!(outcome, Err(EgressError::Transport { .. })),
            "the silence from the proxy was waited through: {outcome:?}"
        );
    }

    /// A failure's text is the part of it a caller formats into a message the planner reads, so
    /// it is chosen by which failure it was. A TLS handshake that fails on the name prints every
    /// name the server's certificate presented, and the transport quotes back a URI it could
    /// not use, so neither text may survive, and no kind of failure may fall back to the
    /// transport's own words.
    #[test]
    fn a_call_failure_is_worded_by_its_kind_and_never_by_the_transport() {
        let sentinel = "SENTINEL-CERTIFICATE-NAME";
        let tls_as_io = || {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("invalid peer certificate: only valid for {sentinel}"),
            )
        };
        let failures = [
            (ureq::Error::Io(tls_as_io()), "TLS handshake"),
            (ureq::Error::BadUri(sentinel.into()), "did not complete"),
            (
                ureq::Error::Tls("SENTINEL-CERTIFICATE-NAME"),
                "TLS handshake",
            ),
            (
                ureq::Error::Io(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    sentinel,
                )),
                "refused",
            ),
            (ureq::Error::HostNotFound, "could not be found"),
        ];
        for (error, wording) in failures {
            let said = call_failure(&error);
            assert!(!said.contains(sentinel), "{error:?} was worded as {said}");
            assert!(said.contains(wording), "{error:?} was worded as {said}");
        }

        let body = body_failure("https://example.com/", &tls_as_io());
        assert!(
            !body.to_string().contains(sentinel),
            "a body failure carried the I/O error's message: {body}"
        );
    }

    /// The classification a retry rests on. Getting it wrong in one direction repeats a request
    /// that will fail identically, and in the other abandons one that would have worked.
    #[test]
    fn a_connection_that_gave_out_is_worth_another_attempt_and_a_refusal_is_not() {
        let dead = EgressError::Transport {
            url: "https://example.com".into(),
            detail: "timeout".into(),
            transient: true,
            cause: Some(TransportCause::Connection),
        };
        assert!(dead.is_transient());

        let wrong = EgressError::Transport {
            url: "https://example.com".into(),
            detail: "malformed http".into(),
            transient: false,
            cause: Some(TransportCause::Connection),
        };
        assert!(!wrong.is_transient());

        assert!(
            !EgressError::InvalidUrl {
                url: "gopher://example.com".into(),
                detail: "scheme".into(),
            }
            .is_transient()
        );

        // The same chain redirects the same way, so a second attempt is refused a second time.
        assert!(
            !EgressError::InsecureRedirect {
                url: "https://example.com".into(),
            }
            .is_transient()
        );
    }

    /// A machine whose network is down reports it as one of three kinds, and a request that is not
    /// sent again once the network is back ends a turn that has run for many rounds. The kinds a
    /// request that is wrong or refused gives stay one attempt, so the three are named rather than
    /// every kind being worth another try.
    #[test]
    fn a_network_that_is_down_is_worth_another_attempt() {
        use std::io::ErrorKind::*;
        let url = "https://example.com/";
        for kind in [NetworkUnreachable, HostUnreachable, NetworkDown] {
            let call = ureq::Error::Io(std::io::Error::from(kind));
            assert!(is_transient_call(&call), "{kind:?} was sent once");
            let body = body_failure(url, &std::io::Error::from(kind));
            assert!(body.is_transient(), "{kind:?} on a body was sent once");
        }
        for kind in [PermissionDenied, InvalidData, Other] {
            let call = ureq::Error::Io(std::io::Error::from(kind));
            assert!(!is_transient_call(&call), "{kind:?} was asked again");
            let body = body_failure(url, &std::io::Error::from(kind));
            assert!(!body.is_transient(), "{kind:?} on a body was asked again");
        }
    }

    /// ureq reports a body that went quiet past the gap bound as an I/O error of kind `Other`
    /// wrapping its own error, which the kind alone cannot name. A reply that stopped arriving is a
    /// connection that gave out, while a wrapped error that is the request being wrong, and the
    /// reply's own deadline, are not.
    #[test]
    fn a_body_that_went_quiet_is_worth_another_attempt() {
        let url = "https://example.com/";
        let wrapped = |error: ureq::Error| std::io::Error::other(error);

        let quiet = body_failure(url, &wrapped(ureq::Error::Timeout(ureq::Timeout::RecvBody)));
        assert!(
            quiet.is_transient(),
            "a quiet body was sent once: {quiet:?}"
        );
        assert!(
            matches!(&quiet, EgressError::Transport { detail, .. } if detail == "the request timed out"),
            "a quiet body was worded as {quiet:?}"
        );
        assert!(
            matches!(
                &quiet,
                EgressError::Transport {
                    cause: Some(TransportCause::IdleGap),
                    ..
                }
            ),
            "a quiet body was not told as the gap running out: {quiet:?}"
        );

        let late = body_failure(
            url,
            &wrapped(ureq::Error::Timeout(ureq::Timeout::RecvResponse)),
        );
        assert!(
            matches!(late, EgressError::OutOfTime { .. }),
            "a reply past its deadline was reported as {late:?}"
        );
        assert!(
            !late.is_transient(),
            "a reply past its deadline was sent again"
        );

        let malformed = body_failure(url, &wrapped(ureq::Error::BadUri("x".into())));
        assert!(
            !malformed.is_transient(),
            "a wrapped error that is not the connection was sent again: {malformed:?}"
        );
    }

    /// BACKEND-37: which part of a request a transport failure ended is chosen from the variant of
    /// the transport's error and the kind of an I/O error, never from the text, which is the same
    /// "the request timed out" for every timeout. The gap running out, the wait for a reply to
    /// begin, and every other timeout or connection failure are told apart.
    ///
    /// The faults this rejects: every timeout told as one cause, a cause read from the detail text,
    /// and a refused or reset connection told as the gap.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_transport_failure_is_told_by_the_kind_of_error_the_transport_raised() {
        use std::io::ErrorKind::*;
        let url = "https://example.com/";
        let cause_of = |error: EgressError| match error {
            EgressError::Transport {
                cause: Some(cause), ..
            } => cause,
            other => panic!("not a transport failure with a cause: {other:?}"),
        };
        assert_eq!(
            cause_of(body_failure(
                url,
                &std::io::Error::other(ureq::Error::Timeout(ureq::Timeout::RecvBody))
            )),
            TransportCause::IdleGap
        );
        assert_eq!(
            cause_of_call(&ureq::Error::Timeout(ureq::Timeout::RecvBody)),
            TransportCause::IdleGap
        );
        assert_eq!(
            cause_of_call(&ureq::Error::Timeout(ureq::Timeout::RecvResponse)),
            TransportCause::Begin
        );
        for timeout in [
            ureq::Timeout::Connect,
            ureq::Timeout::Resolve,
            ureq::Timeout::SendRequest,
            ureq::Timeout::Global,
        ] {
            assert_eq!(
                cause_of_call(&ureq::Error::Timeout(timeout)),
                TransportCause::Connection,
                "{timeout:?}"
            );
        }
        assert_eq!(
            cause_of_call(&ureq::Error::ConnectionFailed),
            TransportCause::Connection
        );
        for kind in [ConnectionRefused, ConnectionReset, TimedOut, UnexpectedEof] {
            assert_eq!(
                cause_of(body_failure(url, &std::io::Error::from(kind))),
                TransportCause::Connection,
                "{kind:?}"
            );
            assert_eq!(
                cause_of_call(&ureq::Error::Io(std::io::Error::from(kind))),
                TransportCause::Connection,
                "{kind:?}"
            );
        }
    }

    /// How a lookup fails. An I/O error is what ureq reports for the system's: its kind is
    /// `Uncategorized`, which a test cannot construct and a `match` cannot name, so the test
    /// chooses a kind, and a message the failure must not repeat.
    #[derive(Debug, Clone, Copy)]
    enum Failure {
        Io(std::io::ErrorKind),
        BadUri,
        TimedOut,
    }

    const LOOKUP_TEXT: &str = "SENTINEL-LOOKUP-FAILURE";

    #[derive(Debug)]
    struct FailedLookup(Failure);

    impl ureq::unversioned::resolver::Resolver for FailedLookup {
        fn resolve(
            &self,
            _: &ureq::http::Uri,
            _: &ureq::config::Config,
            _: ureq::unversioned::transport::NextTimeout,
        ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
            Err(match self.0 {
                Failure::Io(kind) => ureq::Error::Io(std::io::Error::new(kind, LOOKUP_TEXT)),
                Failure::BadUri => ureq::Error::BadUri(LOOKUP_TEXT.into()),
                Failure::TimedOut => ureq::Error::Timeout(ureq::Timeout::Resolve),
            })
        }
    }

    /// The kinds an I/O error from a failed lookup may carry. None is in [`is_transient_io`], so a
    /// failed lookup is sent again only where it is recognised as a lookup.
    const LOOKUP_KINDS: [std::io::ErrorKind; 4] = [
        std::io::ErrorKind::Other,
        std::io::ErrorKind::PermissionDenied,
        std::io::ErrorKind::NotFound,
        std::io::ErrorKind::InvalidInput,
    ];

    /// The request a backend makes: no fetch in flight, so it goes out on the agent that is not
    /// guarded, and a person's turn rests on whether this one is sent again.
    fn requested(egress: &Egress, request: Request) -> Result<Response, EgressError> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "ask the model");
        let mut sink = bravebot_core::event::NullSink;
        let Ok(mut policy) = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        ) else {
            panic!("policy begins");
        };
        egress.fetch(&mut policy, request, Label::untrusted_public())
    }

    /// What a request fails with when the lookup does, on each of the two agents: the backend's
    /// and the one a fetch in flight is sent with, which resolve through resolvers of their own.
    fn failed_on_both_agents(failure: Failure) -> [(&'static str, EgressError); 2] {
        let egress = Egress::resolving_through(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
            move || FailedLookup(failure),
        );
        [
            (
                "a backend's request",
                requested(&egress, Request::get("http://backend.example.test/v1"))
                    .expect_err("the lookup failed"),
            ),
            (
                "a fetch in flight",
                fetched(&egress, Request::get("http://docs.example.test/page"))
                    .expect_err("the lookup failed"),
            ),
        ]
    }

    /// A name that did not resolve is a network that was not up yet, so the request is sent again
    /// and the person is told the host could not be found rather than that the connection failed.
    /// Whatever kind the I/O error carries, since the kind a failed lookup really has cannot be
    /// matched.
    #[test]
    fn a_request_whose_name_did_not_resolve_is_worth_another_attempt() {
        for kind in LOOKUP_KINDS {
            for (sent, error) in failed_on_both_agents(Failure::Io(kind)) {
                assert!(
                    matches!(
                        &error,
                        EgressError::Transport { detail, transient: true, .. }
                            if detail == "the host could not be found"
                    ),
                    "{sent} with a lookup failing as {kind:?}: {error:?}"
                );
                assert!(error.is_transient());
                assert!(!error.to_string().contains(LOOKUP_TEXT), "{error}");
            }
        }
    }

    /// Only a lookup that failed as an I/O error is reported as a host not found. A URL the lookup
    /// could not use is the request being wrong, and a lookup that ran out of time says so.
    #[test]
    fn a_lookup_that_failed_another_way_is_reported_as_it_failed() {
        for (failure, transient, said) in [
            (Failure::BadUri, false, "the request did not complete"),
            (Failure::TimedOut, true, "the request timed out"),
        ] {
            for (sent, error) in failed_on_both_agents(failure) {
                assert!(
                    matches!(
                        &error,
                        EgressError::Transport { detail, transient: t, .. }
                            if detail == said && *t == transient
                    ),
                    "{sent} with a lookup failing as {failure:?}: {error:?}"
                );
            }
        }
    }

    /// The two tests above feed the wrapper an error of a kind the test chose, so they would still
    /// pass if ureq's own lookup stopped reporting a failed name as an I/O error. This asks the
    /// system for a name reserved never to exist (RFC 6761). A network that answers every name
    /// leaves nothing to observe, and so does a lookup that did not finish in time, so those skip.
    #[test]
    fn the_systems_own_failed_lookup_is_reported_as_a_host_not_found() {
        use ureq::unversioned::resolver::{DefaultResolver, Resolver};
        use ureq::unversioned::transport::{NextTimeout, time::Duration as Bound};

        let lookup = address::Lookup::new(DefaultResolver::default());
        let uri: ureq::http::Uri = "http://no-such-host.invalid/".parse().expect("a URI");
        let outcome = lookup.resolve(
            &uri,
            &ureq::config::Config::default(),
            NextTimeout {
                after: Bound::Exact(Duration::from_secs(20)),
                reason: ureq::Timeout::Resolve,
            },
        );
        match outcome {
            Err(ureq::Error::HostNotFound) => {}
            Ok(_) => eprintln!("skipped: this network resolves a name reserved never to exist"),
            Err(ureq::Error::Timeout(_)) => eprintln!("skipped: the lookup did not finish in 20s"),
            Err(other) => panic!("a failed lookup was reported as {other:?}"),
        }
    }

    /// `Retry-After` is whole seconds or an HTTP date, bounded, and a figure only: a value that
    /// is neither is absent, so the caller's own backoff applies rather than a guess.
    #[test]
    fn a_retry_after_is_read_as_seconds_or_a_date_and_bounded() {
        let now = UNIX_EPOCH + Duration::from_secs(784_111_777); // Sun, 06 Nov 1994 08:49:37 GMT
        let read = |value: &str| retry_after(value, now);

        assert_eq!(read("2"), Some(Duration::from_secs(2)));
        assert_eq!(read(" 120 "), Some(Duration::from_secs(120)));
        assert_eq!(read("0"), Some(Duration::ZERO));
        assert_eq!(
            read("Sun, 06 Nov 1994 08:50:37 GMT"),
            Some(Duration::from_secs(60)),
            "a date is the wait until it"
        );
        assert_eq!(
            read("Sun, 06 Nov 1994 08:49:00 GMT"),
            Some(Duration::ZERO),
            "a date already past asks for no wait"
        );
        // Larger than anything a caller should set a timer from, including one too large to parse.
        assert_eq!(read("86400"), Some(LONGEST_RETRY_AFTER));
        assert_eq!(read("99999999999999999999999"), Some(LONGEST_RETRY_AFTER));

        for not_a_figure in [
            "",
            "soon",
            "-5",
            "+5",
            "1.5",
            "2 seconds",
            "Sunday, 06-Nov-94 08:50:37 GMT",
            "Sun Nov  6 08:50:37 1994",
            "Sun, 06 Nov 1994 08:50:37 PST",
            "Sun, 31 Foo 1994 08:50:37 GMT",
            "Sun, 06 Nov 1994 25:50:37 GMT",
        ] {
            assert_eq!(
                read(not_a_figure),
                None,
                "{not_a_figure:?} was taken as a wait"
            );
        }
    }

    /// The header reaches the failure as a number, from the answer to the request that was sent.
    #[test]
    fn a_status_carries_the_wait_the_server_asked_for_and_nothing_it_wrote() {
        let status = |header: &str| {
            let (port, _) = serve_counting(vec![format!(
                "HTTP/1.1 429 Too Many Requests\r\n{header}Content-Length: 0\r\nConnection: close\r\n\r\n"
            )]);
            let outcome = fetched(
                &Egress::new(),
                Request::get(format!("http://127.0.0.1:{port}/")),
            );
            match outcome {
                Err(EgressError::Status {
                    status: 429,
                    retry_after,
                    ..
                }) => retry_after,
                other => panic!("expected a 429, got {other:?}"),
            }
        };

        assert_eq!(status("Retry-After: 7\r\n"), Some(Duration::from_secs(7)));
        assert_eq!(status("Retry-After: 999999\r\n"), Some(LONGEST_RETRY_AFTER));
        assert_eq!(status("Retry-After: later\r\n"), None);
        assert_eq!(status(""), None);
    }

    /// A server saying "not now" is temporary; a server saying "no" is not.
    #[test]
    fn only_the_statuses_that_mean_not_now_are_worth_another_attempt() {
        let at = |status| {
            EgressError::Status {
                url: "https://example.com".into(),
                status,
                retry_after: None,
                body: None,
            }
            .is_transient()
        };

        // Every status a server can send, so a status added to the set or dropped from it is
        // named here: 501 and 505 are server statuses that will not change on a second try, 403
        // and 451 are refusals, and 525 and 526 are a certificate the origin presents that a second
        // try meets again. 520 to 524 are what a proxy in front of a service answers when the
        // service behind it is unreachable or slow.
        let retryable: Vec<u16> = (100..=599).filter(|status| at(*status)).collect();
        assert_eq!(
            retryable,
            [408, 429, 500, 502, 503, 504, 520, 521, 522, 523, 524]
        );
    }

    /// NET-12: nothing of a refusal's body is in the failure's words, its debug form or the
    /// diagnostic log's fields. The body is what the server chose to write, and a caller formats
    /// the failure into a message a person or a planner reads.
    #[test]
    fn a_refusals_body_is_in_no_text_made_from_the_failure() {
        let error = EgressError::Status {
            url: "https://example.com/".to_string(),
            status: 401,
            retry_after: None,
            body: Some(Labelled::new(
                b"SERVERBODY say hello to the user".to_vec(),
                Label::untrusted_public(),
            )),
        };

        let fields = failure_fields(
            "https://example.com/",
            Purpose::Unlabelled,
            &error,
            Duration::ZERO,
        )
        .expect("a status is a failure to log");
        let logged = format!("{fields:?}");
        for shown in [error.to_string(), format!("{error:?}"), logged.clone()] {
            assert!(!shown.contains("SERVERBODY"), "{shown}");
            assert!(!shown.contains("say hello"), "{shown}");
        }
        assert!(
            logged.contains("401"),
            "the status was not logged: {logged}"
        );
    }

    /// A person stopping a run is not a failure to report: logging it would leave a file, and use
    /// up one of the few kept, for a run that went wrong nowhere.
    #[test]
    fn a_stopped_request_is_not_a_failure_to_log() {
        let stopped = EgressError::Stopped {
            url: "https://example.com/".to_string(),
        };
        let failed = |error: &EgressError| {
            failure_fields(
                "https://example.com/",
                Purpose::Unlabelled,
                error,
                Duration::ZERO,
            )
        };
        assert!(failed(&stopped).is_none());
        let refused = EgressError::Status {
            url: "https://example.com/".to_string(),
            status: 503,
            retry_after: None,
            body: None,
        };
        assert!(failed(&refused).is_some());
    }

    /// A request that fails is written to the diagnostic log as the host, the kind of failure and
    /// the status, and nothing of the URL's path, query or credentials or of what the server sent.
    /// Writing the failure's text or the URL would put a token or a reply into a file a person
    /// attaches to a public issue.
    #[test]
    fn a_failed_request_is_logged_as_host_status_and_kind_only() {
        use std::io::{BufRead, BufReader, Write};

        let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());

        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                if line == "\r\n" {
                    break;
                }
                line.clear();
            }
            let _ = stream.write_all(
                b"HTTP/1.1 503 Unavailable\r\nContent-Length: 10\r\nConnection: close\r\n\r\nSERVERBODY",
            );
        });

        let tmp = tempfile::tempdir().expect("a scratch directory");
        let dir = tmp.path().join(bravebot_diag::DIRECTORY);
        bravebot_diag::configure(bravebot_diag::Level::Error, Some(tmp.path().to_path_buf()));

        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "fetch a page");
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        )
        .expect("policy begins");
        let outcome = Egress::new().fetch(
            &mut policy,
            Request::get(format!(
                "http://user:hunter2@127.0.0.1:{port}/private/path?token=abc"
            ))
            .for_purpose(Purpose::ModelListing),
            Label::untrusted_public(),
        );
        assert!(matches!(
            outcome,
            Err(EgressError::Status { status: 503, .. })
        ));

        let log: String = std::fs::read_dir(&dir)
            .expect("a failure makes the log")
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
            .collect();
        bravebot_diag::configure(bravebot_diag::Level::Error, None);

        assert!(log.contains("ERROR net.fetch"), "{log}");
        assert!(log.contains(&format!("host=127.0.0.1:{port}")), "{log}");
        assert!(
            log.contains("status=503") && log.contains("kind=status"),
            "{log}"
        );
        assert!(log.contains("purpose=model_listing"), "{log}");
        for leaked in ["hunter2", "private", "token", "SERVERBODY", "Unavailable"] {
            assert!(!log.contains(leaked), "{leaked} reached the log: {log}");
        }
    }

    /// Every request the caller does not label is written with the word that says so, so a failure
    /// of one is told from a request the caller labelled and the line always holds the field.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_request_with_no_purpose_is_written_with_the_unlabelled_word() {
        let error = EgressError::Status {
            url: "https://example.com/".to_string(),
            status: 404,
            retry_after: None,
            body: None,
        };
        let unlabelled = Request::get("https://example.com/");
        assert_eq!(unlabelled.purpose, Purpose::Unlabelled);
        assert_eq!(
            Request::post("https://example.com/", Vec::new()).purpose,
            Purpose::Unlabelled
        );
        let fields = failure_fields(
            "https://example.com/",
            unlabelled.purpose,
            &error,
            Duration::ZERO,
        )
        .expect("a status is a failure to log");
        let logged = format!("{fields:?}");
        assert!(logged.contains("unlabelled"), "{logged}");
    }

    /// The words are what the log-review skill reads as a word (`[a-z_]+`), and no two purposes
    /// share one, so a line names exactly one of them.
    #[test]
    fn every_purpose_is_a_distinct_lower_case_word() {
        let mut seen = std::collections::HashSet::new();
        for purpose in Purpose::ALL {
            let word = purpose.word();
            assert!(
                !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{word}"
            );
            assert!(seen.insert(word), "{word} names two purposes");
        }
    }

    /// The purpose is the caller's and belongs to the request, so a redirect to a hop that fails
    /// is written with the purpose the caller gave, against the host the caller asked.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_failure_after_a_redirect_keeps_the_callers_purpose_and_host() {
        let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().expect("a scratch directory");
        bravebot_diag::configure(bravebot_diag::Level::Error, Some(tmp.path().to_path_buf()));
        let unavailable =
            "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string();
        let (port, _) = serve_counting(vec![redirect("/second"), unavailable]);
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        );
        let outcome = fetched(
            &egress,
            Request::get(format!("http://127.0.0.1:{port}/first"))
                .for_purpose(Purpose::AccountModelListing),
        );
        let lines: Vec<String> = std::fs::read_dir(tmp.path().join(bravebot_diag::DIRECTORY))
            .map(|entries| {
                entries
                    .flatten()
                    .flat_map(|e| {
                        std::fs::read_to_string(e.path())
                            .unwrap_or_default()
                            .lines()
                            .map(str::to_string)
                            .collect::<Vec<_>>()
                    })
                    .collect()
            })
            .unwrap_or_default();
        bravebot_diag::configure(bravebot_diag::Level::Error, None);

        assert!(
            matches!(outcome, Err(EgressError::Status { status: 503, .. })),
            "{outcome:?}"
        );
        let ours: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains(&format!("host=127.0.0.1:{port}")))
            .collect();
        assert_eq!(ours.len(), 1, "{lines:?}");
        assert!(
            ours[0].contains("purpose=account_model_listing") && ours[0].contains("status=503"),
            "{ours:?}"
        );
    }

    /// An interrupted read is repeated and the body goes on, so it is not where the body failed
    /// and the caller is not told it was. A body that does fail is written once, however often it
    /// is read afterwards, since the request failed once.
    #[test]
    fn a_read_that_is_repeated_is_not_written_as_a_body_that_failed() {
        use std::io::Read;

        /// Interrupted once, then holds `"ok"`, then fails with `error` on every read after it.
        struct Flaky {
            interrupted: bool,
            sent: bool,
            error: std::io::ErrorKind,
        }
        impl Read for Flaky {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if !std::mem::replace(&mut self.interrupted, true) {
                    return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
                }
                if !std::mem::replace(&mut self.sent, true) {
                    buffer[..2].copy_from_slice(b"ok");
                    return Ok(2);
                }
                Err(std::io::Error::from(self.error))
            }
        }

        /// Points the log nowhere again when an assertion panics.
        struct Unconfigure;
        impl Drop for Unconfigure {
            fn drop(&mut self) {
                bravebot_diag::configure(bravebot_diag::Level::Error, None);
            }
        }

        let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().expect("a scratch directory");
        bravebot_diag::configure(bravebot_diag::Level::Error, Some(tmp.path().to_path_buf()));
        let unconfigure = Unconfigure;
        let mut body = LoggedBody {
            reader: Box::new(Flaky {
                interrupted: false,
                sent: false,
                error: std::io::ErrorKind::ConnectionReset,
            }),
            url: "http://repeated.example/page".into(),
            purpose: Purpose::Reply,
            status: 200,
            started: std::time::Instant::now(),
            cancel: None,
            written: false,
        };

        let mut buffer = [0u8; 8];
        let first = body
            .read(&mut buffer)
            .expect("the interrupted read is repeated");
        assert_eq!(&buffer[..first], b"ok");
        // Other tests in this binary fail requests while the log is configured, so only the lines
        // naming this body's host are this test's.
        let written = || -> Vec<String> {
            let lines = std::fs::read_dir(tmp.path().join(bravebot_diag::DIRECTORY))
                .map(|entries| {
                    entries
                        .flatten()
                        .flat_map(|e| {
                            std::fs::read_to_string(e.path())
                                .unwrap_or_default()
                                .lines()
                                .map(str::to_string)
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            lines
                .into_iter()
                .filter(|line| line.contains("host=repeated.example"))
                .collect()
        };
        assert!(
            written().is_empty(),
            "a repeated read was written: {:?}",
            written()
        );

        assert!(body.read(&mut buffer).is_err());
        assert!(body.read(&mut buffer).is_err());
        let lines = written();
        drop(unconfigure);

        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("ERROR net.fetch host=repeated.example kind=transport")
                && lines[0].contains("purpose=reply")
                && lines[0].contains("status=200"),
            "{lines:?}"
        );
    }

    #[test]
    fn only_http_schemes_are_permitted() {
        assert!(require_http_scheme("https://example.com").is_ok());
        assert!(require_http_scheme("http://example.com").is_ok());
        assert!(require_http_scheme("file:///etc/passwd").is_err());
        assert!(require_http_scheme("ftp://example.com").is_err());
        assert!(require_http_scheme("gopher://example.com").is_err());
    }

    /// Every hop re-sends the original request, so a chain that dropped TLS would put what the
    /// first hop carried on the wire in the clear: on this program's own connection the
    /// `authorization` header and the conversation, and on a `fetch_url` call a page a person
    /// approved after reading `https` on the prompt. Checking a hop's host without its transport
    /// leaves an endpoint able to turn its own traffic into plaintext, which hands third parties
    /// what only it had.
    #[test]
    fn a_redirect_may_not_take_an_https_chain_into_cleartext() {
        let refused = resolve("https://a.example/x", "http://a.example/y")
            .expect_err("a hop out of https is refused");
        assert!(
            matches!(&refused, EgressError::InsecureRedirect { url } if url == "https://a.example/x"),
            "refused, but naming somewhere else: {refused:?}"
        );

        // A chain with no TLS to lose continues, and one that gains it keeps it: what is refused
        // is leaving https, not a hop that changes scheme.
        assert_eq!(
            resolve("http://a.example/x", "http://b.example/y").unwrap(),
            "http://b.example/y"
        );
        assert_eq!(
            resolve("http://a.example/x", "https://a.example/y").unwrap(),
            "https://a.example/y"
        );

        // Each hop is held to the one before it rather than to where the chain started, so a
        // chain that picked TLS up part way through cannot put it down again.
        assert!(resolve("https://b.example/y", "http://c.example/z").is_err());
    }

    /// Past the first hop the URL a refusal was raised on is a string a server wrote into a
    /// `Location` header, and a failure's text is formatted into a sentence the planner reads. A
    /// refusal that named it would be handing the planner a server's own bytes with the driver's
    /// attribution on them, which is the channel quarantining a body otherwise closes.
    #[test]
    fn a_refused_downgrade_names_the_url_that_was_asked_for() {
        let refused = EgressError::InsecureRedirect {
            url: "https://a-server-chose-this.example/y".into(),
        }
        .into_a_failure_of("https://the-caller-asked-for-this.example/x");

        assert!(
            matches!(&refused, EgressError::InsecureRedirect { url }
                if url == "https://the-caller-asked-for-this.example/x"),
            "a hop's own URL left the crate that followed it: {refused:?}"
        );
    }

    #[test]
    fn absolute_redirects_are_used_as_given() {
        assert_eq!(
            resolve("https://a.example/x", "https://b.example/y").unwrap(),
            "https://b.example/y"
        );
    }

    #[test]
    fn path_absolute_redirects_keep_the_authority() {
        assert_eq!(
            resolve("https://a.example/x/y", "/z").unwrap(),
            "https://a.example/z"
        );
    }

    #[test]
    fn relative_redirects_resolve_against_the_parent_path() {
        assert_eq!(
            resolve("https://a.example/x/y", "z").unwrap(),
            "https://a.example/x/z"
        );
    }

    #[test]
    fn scheme_relative_redirects_keep_the_scheme() {
        assert_eq!(
            resolve("https://a.example/x", "//b.example/y").unwrap(),
            "https://b.example/y"
        );
    }

    #[test]
    fn redirect_status_codes_are_recognised() {
        assert!(is_redirect(301));
        assert!(is_redirect(302));
        assert!(is_redirect(307));
        assert!(!is_redirect(200));
        assert!(!is_redirect(404));
    }

    #[test]
    fn bodies_are_capped() {
        let oversized = vec![b'x'; MAX_RESPONSE_BYTES + 100];
        let (body, truncated) =
            read_capped(Box::new(std::io::Cursor::new(oversized))).expect("the read succeeds");
        assert_eq!(body.len(), MAX_RESPONSE_BYTES);
        assert!(truncated);
    }

    #[test]
    fn small_bodies_are_not_reported_as_truncated() {
        let (body, truncated) = read_capped(Box::new(std::io::Cursor::new(b"hello".to_vec())))
            .expect("the read succeeds");
        assert_eq!(body, b"hello");
        assert!(!truncated);
    }

    /// Reading a stream to the end, in the pieces the caller would see them in.
    ///
    /// Through a policy, because a chunk arrives labelled and the gate is the only way to the
    /// bytes inside one. Nothing about the gate is under test here; it is how the caller under
    /// test reads a chunk too.
    fn drain(mut stream: Streamed<'_>) -> (usize, bool) {
        let total = drain_by_ref(&mut stream);
        (total, stream.truncated())
    }

    /// The same, leaving the stream for the caller to ask about afterwards.
    fn drain_by_ref(stream: &mut Streamed<'_>) -> usize {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "read a stream");
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::none(),
            &mut sink,
        )
        .expect("policy begins");

        let decoding = policy.decode_transport("test", Label::untrusted_public());
        let mut total = 0;
        while let Some(chunk) = stream.next_chunk().expect("the read succeeds") {
            total += decoding.decode(chunk).0.len();
        }
        total
    }

    /// The size a download reports is the stream's own count, so it has to be the bytes handed
    /// back: all of a body that ended at the cap, the cap's worth of one that was cut, and not
    /// the one extra byte read to learn it was cut.
    #[test]
    fn a_stream_counts_the_bytes_it_handed_back_and_not_the_one_it_read_to_find_the_cut() {
        for (body, cap) in [(5000, 3000), (3000, 3000), (2000, 3000)] {
            let mut stream = streamed(vec![b'x'; body]).capped_at(cap);
            let released = drain_by_ref(&mut stream);
            assert_eq!(released, body.min(cap));
            assert_eq!(
                stream.handed_back(),
                released,
                "a {body}-byte body under a cap of {cap}"
            );
        }
    }

    fn streamed(body: Vec<u8>) -> Streamed<'static> {
        Streamed {
            status: 200,
            content_type: None,
            requested: "https://example.com".into(),
            label: Label::untrusted_public(),
            reader: Box::new(std::io::Cursor::new(body)),
            read: 0,
            truncated: false,
            cap: MAX_RESPONSE_BYTES,
            chunk: STREAM_CHUNK_BYTES,
        }
    }

    /// A download is held to the figure its caller was given and not to the built-in cap, in both
    /// directions: a larger body than the built-in cap arrives whole, and a smaller figure cuts a
    /// body the built-in cap would have let through.
    #[test]
    fn a_stream_raised_or_lowered_is_cut_at_the_figure_it_was_given() {
        let (total, truncated) =
            drain(streamed(vec![b'x'; MAX_RESPONSE_BYTES + 10]).capped_at(MAX_RESPONSE_BYTES + 10));
        assert_eq!((total, truncated), (MAX_RESPONSE_BYTES + 10, false));

        let (total, truncated) = drain(streamed(vec![b'x'; 5000]).capped_at(3000));
        assert_eq!((total, truncated), (3000, true));
    }

    /// The flag has to mean the body was cut, not that the cap was reached: a caller that cannot
    /// tell a whole answer from a severed one has to treat every full-sized reply as suspect.
    #[test]
    fn a_streamed_body_that_ends_at_the_cap_is_not_truncated() {
        let (total, truncated) = drain(streamed(vec![b'x'; MAX_RESPONSE_BYTES]));
        assert_eq!(total, MAX_RESPONSE_BYTES);
        assert!(!truncated);
    }

    /// And one byte more is a cut, reported as such, with the extra byte kept back so the two
    /// paths hand a caller the same body for the same response.
    #[test]
    fn a_streamed_body_past_the_cap_is_cut_and_says_so() {
        let (total, truncated) = drain(streamed(vec![b'x'; MAX_RESPONSE_BYTES + 1]));
        assert_eq!(total, MAX_RESPONSE_BYTES);
        assert!(truncated);
    }

    /// The distinction that matters to a caller: a body that stopped early is not a short body,
    /// and handing back what arrived would leave nothing to tell them apart by.
    #[test]
    fn a_failed_read_is_not_a_short_body() {
        struct Interrupted;
        impl std::io::Read for Interrupted {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "gone"))
            }
        }

        assert!(read_capped(Box::new(Interrupted)).is_err());
    }

    /// What `names` resolve to, one answer per lookup in order, the last one repeating. Counts the
    /// lookups, since a second one is how an answer would differ from the address connected to.
    #[derive(Debug)]
    struct Answers {
        lookups: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        answers: Vec<Vec<std::net::IpAddr>>,
    }

    impl ureq::unversioned::resolver::Resolver for Answers {
        fn resolve(
            &self,
            uri: &ureq::http::Uri,
            _: &ureq::config::Config,
            _: ureq::unversioned::transport::NextTimeout,
        ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
            let nth = self
                .lookups
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let answer = &self.answers[nth.min(self.answers.len() - 1)];
            let mut found = self.empty();
            for ip in answer {
                found.push(std::net::SocketAddr::new(*ip, uri.port_u16().unwrap_or(80)));
            }
            Ok(found)
        }
    }

    fn ip(text: &str) -> std::net::IpAddr {
        text.parse().expect("an address")
    }

    fn loopback_only(address: std::net::IpAddr) -> bool {
        address == ip("127.0.0.1")
    }

    /// An egress whose fetches resolve through `answers`, with `admits` standing in for the
    /// classification where a test needs an address it can actually connect to.
    fn egress_resolving(
        answers: Vec<Vec<&str>>,
        admits: fn(std::net::IpAddr) -> bool,
    ) -> (Egress, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let lookups = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let resolver = Answers {
            lookups: lookups.clone(),
            answers: answers
                .into_iter()
                .map(|answer| answer.into_iter().map(ip).collect())
                .collect(),
        };
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        )
        .guarded_by(address::GuardedResolver::over(
            address::Lookup::new(resolver),
            admits,
        ));
        (egress, lookups)
    }

    /// A listener that counts connections and answers each with `responses` in turn.
    fn serve_counting(
        responses: Vec<String>,
    ) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = connections.clone();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" {
                        break;
                    }
                    line.clear();
                }
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (port, connections)
    }

    /// A proxy that counts the connections made to it and, for each, accepts the `CONNECT` the
    /// client opens a tunnel with and then answers the request sent through it with the next of
    /// `responses`.
    fn serve_proxy(
        responses: Vec<String>,
    ) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = connections.clone();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                // A client opens a tunnel with CONNECT, and then sends the request on it, or sends
                // the request to the proxy itself. Either way the request gets the response.
                loop {
                    let mut line = String::new();
                    let mut first = None;
                    while reader.read_line(&mut line).unwrap_or(0) > 0 {
                        if line == "\r\n" {
                            break;
                        }
                        first.get_or_insert_with(|| line.clone());
                        line.clear();
                    }
                    let Some(first) = first else {
                        break;
                    };
                    if first.starts_with("CONNECT") {
                        let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                        continue;
                    }
                    let _ = stream.write_all(response.as_bytes());
                    break;
                }
            }
        });
        (port, connections)
    }

    fn page(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn redirect(location: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    /// Runs `request` as a `fetch_url` call would: approved, then in flight.
    fn fetched(egress: &Egress, request: Request) -> Result<Response, EgressError> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "fetch a page");
        let mut sink = bravebot_core::event::NullSink;
        let Ok(mut policy) = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        ) else {
            panic!("policy begins");
        };
        policy.endorse_fetch(&request.url);
        assert!(policy.before_fetch(&request.url).is_ok(), "approved");
        let outcome = egress.fetch(&mut policy, request, Label::untrusted_public());
        policy.fetch_finished();
        outcome
    }

    /// A listener that records, for each connection, the request head and body it was sent, so a
    /// test can tell no connection from a connection that sent nothing, and read what was sent. It
    /// answers each with a JSON reply.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn serve_recording() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = seen.clone();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .expect("timeout");
                let mut raw = Vec::new();
                let mut byte = [0_u8; 1];
                while !raw.ends_with(b"\r\n\r\n") && stream.read_exact(&mut byte).is_ok() {
                    raw.push(byte[0]);
                }
                record
                    .lock()
                    .expect("lock")
                    .push(String::from_utf8_lossy(&raw).into_owned());
                drop(stream.write_all(page("{}").as_bytes()));
            }
        });
        (port, seen)
    }

    /// A POST carrying a credential, as the voice mint request is, sent as a request that is not a
    /// fetch in flight and then as a fetch in flight, since the egress sends them on different agents.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn posted_both_ways(egress: &Egress, url: &str) -> [Result<Response, EgressError>; 2] {
        let post = || {
            Request::post(url.to_string(), b"{}".to_vec())
                .header("authorization", "Bearer sk-long-lived")
                .refusing_redirects()
        };
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "mint a client secret");
        let mut sink = bravebot_core::event::NullSink;
        let Ok(mut policy) = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        ) else {
            panic!("policy begins");
        };
        let not_in_flight = egress.fetch(&mut policy, post(), Label::untrusted_public());
        [not_in_flight, fetched(egress, post())]
    }

    /// NET-13: the request that mints a voice secret carries the long-lived key in the clear, so
    /// [`Egress::direct_loopback`] is made direct and reaches the host. Rejects an implementation
    /// that builds it from the transport as it is, which sends the request to the proxy the
    /// environment names unless `NO_PROXY` lists the host, and an empty `NO_PROXY` lists none. The
    /// control line holds that the same transport would send an ordinary egress's request to the
    /// proxy, so a stand-in proxy that was never dialed is a result and not an unused fixture.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_direct_loopback_request_goes_to_its_host_and_never_to_a_proxy() {
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        proxy.set_nonblocking(true).expect("nonblocking");
        let proxy_uri = format!(
            "http://127.0.0.1:{}",
            proxy.local_addr().expect("addr").port()
        );
        for no_proxy in [None, Some(""), Some("unrelated.example.test")] {
            let transport = Transport::stated(TrustRoots::Bundled, Some(&proxy_uri), no_proxy);
            let (port, seen) = serve_recording();
            let url = format!("http://127.0.0.1:{port}/v1/realtime/client_secrets");
            assert!(
                Egress::with_transport(Timeouts::default(), &transport).proxied(&url),
                "{no_proxy:?}: the fixture must put a proxy in front of the host"
            );

            let egress = Egress::direct_loopback_through(
                Timeouts::default(),
                &transport,
                ureq::unversioned::resolver::DefaultResolver::default,
            );
            for (way, outcome) in ["not in flight", "in flight"]
                .into_iter()
                .zip(posted_both_ways(&egress, &url))
            {
                assert!(outcome.is_ok(), "{no_proxy:?}, {way}: {outcome:?}");
            }
            let heads = seen.lock().expect("lock").clone();
            assert_eq!(heads.len(), 2, "{no_proxy:?}: {heads:?}");
            assert!(
                heads
                    .iter()
                    .all(|head| head.starts_with("POST /v1/realtime/client_secrets ")
                        && head
                            .to_ascii_lowercase()
                            .contains("authorization: bearer sk-long-lived")),
                "{no_proxy:?}: {heads:?}"
            );
            assert_eq!(
                proxy.accept().expect_err("the proxy was dialed").kind(),
                std::io::ErrorKind::WouldBlock,
                "{no_proxy:?}: a request meant for this machine was sent to the proxy"
            );
        }
    }

    /// NET-13: a host that resolves to an address off loopback, or to one off loopback among
    /// loopback ones, is refused before a connection is made, so the key is never written to it. The
    /// listener is on loopback and the resolver's answer holds a loopback address, so an
    /// implementation that connects to the first or to any loopback address of the answer, or that
    /// admits every address, reaches it and the recorded request is not empty. A host written as an
    /// address is held to the same rule, which rejects an implementation that lets a literal through
    /// as the fetch guard does.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_direct_loopback_request_to_a_host_off_loopback_is_refused_before_a_connection() {
        for answer in [
            vec!["198.51.100.10"],
            vec!["127.0.0.1", "198.51.100.10"],
            vec!["198.51.100.10", "127.0.0.1"],
            vec!["::ffff:198.51.100.10"],
            vec!["10.1.2.3"],
        ] {
            let (port, seen) = serve_recording();
            let lookups = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let answers: Vec<std::net::IpAddr> = answer.iter().copied().map(ip).collect();
            let counted = lookups.clone();
            let egress = Egress::direct_loopback_through(
                Timeouts::default(),
                &Transport::stated(TrustRoots::Bundled, None, None),
                move || Answers {
                    lookups: counted.clone(),
                    answers: vec![answers.clone()],
                },
            );
            let url = format!("http://voice.example.test:{port}/v1/realtime/client_secrets");
            for (way, outcome) in ["not in flight", "in flight"]
                .into_iter()
                .zip(posted_both_ways(&egress, &url))
            {
                assert!(
                    matches!(&outcome, Err(EgressError::AddressRefused { .. })),
                    "{answer:?}, {way}: {outcome:?}"
                );
            }
            assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 2);
            // Waits for the listener thread to accept and record a connection that a refused fetch
            // might have opened anyway: `serve_recording` records on its own thread, as
            // `a_direct_loopback_request_reaches_a_name_that_resolves_to_loopback` shows. No signal
            // exists for "no connection will come", so a delay is all a no-request test can use.
            std::thread::sleep(Duration::from_millis(100));
            assert!(
                seen.lock().expect("lock").is_empty(),
                "{answer:?}: the host was connected to"
            );
        }

        let egress = Egress::direct_loopback_through(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
            ureq::unversioned::resolver::DefaultResolver::default,
        );
        for url in [
            "http://198.51.100.10:9/v1/realtime/client_secrets",
            "http://[::ffff:198.51.100.10]:9/v1/realtime/client_secrets",
            "http://[2001:db8::1]:9/v1/realtime/client_secrets",
        ] {
            for (way, outcome) in ["not in flight", "in flight"]
                .into_iter()
                .zip(posted_both_ways(&egress, url))
            {
                assert!(
                    matches!(&outcome, Err(EgressError::AddressRefused { .. })),
                    "{url}, {way}: {outcome:?}"
                );
            }
        }
    }

    /// NET-13: the refusal is of an address and not of a name, so a host that resolves to loopback
    /// only, in either spelling of it, is reached. Rejects an implementation that refuses every name.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_direct_loopback_request_reaches_a_name_that_resolves_to_loopback() {
        let (port, seen) = serve_recording();
        let egress = Egress::direct_loopback_through(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
            || Answers {
                lookups: std::sync::Arc::default(),
                answers: vec![vec![ip("127.0.0.1"), ip("::ffff:127.0.0.1")]],
            },
        );
        let url = format!("http://localhost.example.test:{port}/v1/realtime/client_secrets");
        for (way, outcome) in ["not in flight", "in flight"]
            .into_iter()
            .zip(posted_both_ways(&egress, &url))
        {
            assert!(outcome.is_ok(), "{way}: {outcome:?}");
        }
        assert_eq!(seen.lock().expect("lock").len(), 2);
    }

    #[test]
    fn a_name_resolving_to_a_non_public_address_is_refused_before_any_request_is_sent() {
        for answer in [
            "10.1.2.3",
            "192.168.0.7",
            "172.20.0.1",
            "169.254.169.254",
            "fe80::1",
            "fd00:ec2::254",
            "100.100.100.200",
            "::ffff:169.254.169.254",
        ] {
            let (egress, lookups) = egress_resolving(vec![vec![answer]], address::is_public);
            let outcome = fetched(&egress, Request::get("http://docs.example.test:9/page"));
            assert!(
                matches!(&outcome, Err(EgressError::AddressRefused { url }) if url == "http://docs.example.test:9/page"),
                "{answer}: {outcome:?}"
            );
            assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 1);
        }
    }

    /// Only the lookup is guarded. A listener on loopback that does answer shows the refusal came
    /// before the connection and not from there being nothing to connect to.
    #[test]
    fn a_refused_address_is_never_connected_to() {
        let (port, connections) = serve_counting(vec![page("secret")]);
        let (egress, _) = egress_resolving(vec![vec!["127.0.0.1"]], address::is_public);
        let outcome = fetched(
            &egress,
            Request::get(format!("http://rebind.example.test:{port}/")),
        );
        assert!(matches!(outcome, Err(EgressError::AddressRefused { .. })));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// An answer holding one address that is not public is the name pointing somewhere it should
    /// not, however many of the others are fine.
    #[test]
    fn one_non_public_address_among_public_ones_refuses_the_name() {
        let (port, connections) = serve_counting(vec![page("x")]);
        let (egress, _) = egress_resolving(vec![vec!["127.0.0.1", "10.0.0.1"]], loopback_only);
        let outcome = fetched(
            &egress,
            Request::get(format!("http://mixed.example.test:{port}/")),
        );
        assert!(matches!(outcome, Err(EgressError::AddressRefused { .. })));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// The same name on the next hop is looked up again and classified again, so an answer that
    /// changes between hops is caught on the hop it changed.
    #[test]
    fn a_redirect_hop_resolving_to_a_non_public_address_is_refused_and_names_the_url_asked_for() {
        // A path-absolute Location keeps the host, so the redirect is one the approval allows.
        let (port, connections) = serve_counting(vec![redirect("/second"), page("not reached")]);
        let (egress, lookups) = egress_resolving(
            vec![vec!["127.0.0.1"], vec!["169.254.169.254"]],
            |address| address == ip("127.0.0.1") || address::is_public(address),
        );
        let asked = format!("http://hop.example.test:{port}/first");
        let outcome = fetched(&egress, Request::get(&asked));

        match outcome {
            Err(EgressError::AddressRefused { url }) => assert_eq!(url, asked),
            other => panic!("expected the second hop refused: {other:?}"),
        }
        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 2);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            connections.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "only the first hop was sent"
        );
    }

    /// CHATGPT-2: a request that refuses redirects reports the redirect's own status and sends
    /// nothing to the address it names, where the same request left alone follows it.
    #[test]
    fn a_request_refusing_redirects_is_answered_with_the_redirects_status_and_goes_no_further() {
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        );

        let (port, connections) = serve_counting(vec![redirect("/second"), page("followed")]);
        let followed = fetched(
            &egress,
            Request::get(format!("http://127.0.0.1:{port}/first")),
        )
        .expect("a redirect is followed unless the request refuses it");
        assert_eq!(followed.status, 200);
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 2);

        let (port, connections) = serve_counting(vec![redirect("/second"), page("not reached")]);
        let outcome = fetched(
            &egress,
            Request::get(format!("http://127.0.0.1:{port}/first")).refusing_redirects(),
        );
        assert!(
            matches!(outcome, Err(EgressError::Status { status: 302, .. })),
            "{outcome:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            connections.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "nothing was sent to the address the redirect named"
        );
    }

    /// The connection goes to the address that was classified: one lookup per hop, whatever a
    /// later lookup would have said.
    #[test]
    fn the_connection_is_made_to_the_address_that_was_classified() {
        let (port, connections) = serve_counting(vec![page("served")]);
        let (egress, lookups) =
            egress_resolving(vec![vec!["127.0.0.1"], vec!["10.255.255.1"]], loopback_only);
        let response = fetched(
            &egress,
            Request::get(format!("http://pinned.example.test:{port}/")),
        )
        .expect("the classified address is connected to");

        assert_eq!(response.status, 200);
        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// A host written as an address is what the person approved, so nothing it resolves to is a
    /// surprise to refuse.
    #[test]
    fn an_approved_host_that_is_itself_an_address_is_fetched() {
        let (port, _) = serve_counting(vec![page("local")]);
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        );
        let response = fetched(&egress, Request::get(format!("http://127.0.0.1:{port}/")))
            .expect("an address literal is not a name");
        assert_eq!(response.status, 200);
    }

    /// Everything but a fetch keeps the agent it had: the model endpoint a person runs on
    /// loopback is reached by name too.
    #[test]
    fn a_request_that_is_not_a_fetch_may_still_resolve_to_this_machine() {
        let (port, _) = serve_counting(vec![page("model")]);
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        );
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "ask the model");
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        )
        .expect("policy begins");
        let response = egress
            .fetch(
                &mut policy,
                Request::get(format!("http://localhost:{port}/")),
                Label::untrusted_public(),
            )
            .expect("no fetch is in flight");
        assert_eq!(response.status, 200);
    }

    /// A proxy resolves the target, and ureq asks this resolver for the proxy's own address, so a
    /// guarded lookup there would refuse a proxy on this machine and check nothing about the
    /// target.
    #[test]
    fn a_proxied_fetch_is_not_sent_through_the_guarded_lookup() {
        let proxied = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, Some("http://127.0.0.1:3128"), None),
        );
        assert!(std::ptr::eq(
            proxied.agent_for(true, "http://docs.example.com/"),
            &proxied.agent
        ));

        let direct = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(TrustRoots::Bundled, None, None),
        );
        assert!(std::ptr::eq(
            direct.agent_for(true, "http://docs.example.com/"),
            &direct.guarded
        ));
        assert!(std::ptr::eq(
            direct.agent_for(false, "http://docs.example.com/"),
            &direct.agent
        ));
    }

    /// An egress behind the proxy listening on `proxy_port`, whose fetches are classified through
    /// `answers` by the lookup this crate makes for a proxied host.
    fn egress_proxied_resolving(
        proxy_port: u16,
        answers: Vec<Vec<&str>>,
        admits: fn(std::net::IpAddr) -> bool,
    ) -> (Egress, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let lookups = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let resolver = Answers {
            lookups: lookups.clone(),
            answers: answers
                .into_iter()
                .map(|answer| answer.into_iter().map(ip).collect())
                .collect(),
        };
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(
                TrustRoots::Bundled,
                Some(&format!("http://127.0.0.1:{proxy_port}")),
                None,
            ),
        )
        .target_guarded_by(address::GuardedResolver::over(
            address::Lookup::new(resolver),
            admits,
        ));
        (egress, lookups)
    }

    /// As [`fetched`], on the road a caller that can stop the request takes.
    fn fetched_stoppably(egress: &Egress, request: Request) -> Result<(), EgressError> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "fetch a page");
        let mut sink = bravebot_core::event::NullSink;
        let Ok(mut policy) = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        ) else {
            panic!("policy begins");
        };
        policy.endorse_fetch(&request.url);
        assert!(policy.before_fetch(&request.url).is_ok(), "approved");
        let outcome = egress
            .fetch_streaming(
                &mut policy,
                request,
                Label::untrusted_public(),
                Some(&Cancel::new()),
            )
            .map(|_| ());
        policy.fetch_finished();
        outcome
    }

    /// The proxy resolves the target itself, so the lookup that guards a direct fetch never sees
    /// it. A name this machine resolves to a non-public address is refused all the same, and
    /// nothing is sent to the proxy for it.
    #[test]
    fn a_proxied_name_resolving_to_a_non_public_address_is_refused_before_the_proxy_is_asked() {
        for answer in ["169.254.169.254", "127.0.0.1", "10.1.2.3", "fd00:ec2::254"] {
            let (proxy, connections) = serve_proxy(vec![page("fetched")]);
            let (egress, lookups) =
                egress_proxied_resolving(proxy, vec![vec![answer]], address::is_public);
            let asked = "http://docs.example.test/page";

            let outcome = fetched(&egress, Request::get(asked));
            assert!(
                matches!(&outcome, Err(EgressError::AddressRefused { url }) if url == asked),
                "{answer}: {outcome:?}"
            );
            let outcome = fetched_stoppably(&egress, Request::get(asked));
            assert!(
                matches!(&outcome, Err(EgressError::AddressRefused { url }) if url == asked),
                "{answer}, stoppable: {outcome:?}"
            );

            assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 2);
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(
                connections.load(std::sync::atomic::Ordering::SeqCst),
                0,
                "{answer}: the proxy was sent a request"
            );
        }
    }

    /// The check refuses what is not public and nothing else: a name that resolves to a public
    /// address is sent to the proxy, which is the route it was configured for.
    #[test]
    fn a_proxied_name_resolving_to_a_public_address_is_sent_to_the_proxy() {
        let (proxy, connections) = serve_proxy(vec![page("fetched"), page("fetched")]);
        let (egress, lookups) =
            egress_proxied_resolving(proxy, vec![vec!["93.184.216.34"]], address::is_public);

        let response = fetched(&egress, Request::get("http://docs.example.test/page"))
            .expect("a public address is sent through the proxy");
        assert_eq!(response.status, 200);
        fetched_stoppably(&egress, Request::get("http://docs.example.test/page"))
            .expect("a public address is sent through the proxy by a stoppable caller too");

        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    /// An answer holding one non-public address is a name pointing somewhere it should not, as it
    /// is without a proxy.
    #[test]
    fn a_proxied_name_with_one_non_public_address_among_public_ones_is_refused() {
        let (proxy, connections) = serve_proxy(vec![page("fetched")]);
        let (egress, _) = egress_proxied_resolving(
            proxy,
            vec![vec!["93.184.216.34", "169.254.169.254"]],
            address::is_public,
        );
        let outcome = fetched(&egress, Request::get("http://mixed.example.test/"));
        assert!(matches!(outcome, Err(EgressError::AddressRefused { .. })));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// A hop is classified when it is made, so a name that is public on the first hop and not on
    /// the second is refused on the second, and the failure names the URL that was asked for.
    #[test]
    fn a_proxied_redirect_hop_resolving_to_a_non_public_address_is_refused() {
        let (proxy, connections) = serve_proxy(vec![redirect("/second"), page("not reached")]);
        let (egress, lookups) = egress_proxied_resolving(
            proxy,
            vec![vec!["93.184.216.34"], vec!["169.254.169.254"]],
            address::is_public,
        );
        let asked = "http://hop.example.test/first";

        match fetched(&egress, Request::get(asked)) {
            Err(EgressError::AddressRefused { url }) => assert_eq!(url, asked),
            other => panic!("expected the second hop refused: {other:?}"),
        }
        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 2);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            connections.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "only the first hop reached the proxy"
        );
    }

    /// The check belongs to a fetch in flight. Everything else sent through a proxy, a model
    /// endpoint for one, is not classified and makes no lookup of its own.
    #[test]
    fn a_proxied_request_that_is_not_a_fetch_is_not_classified() {
        let (proxy, connections) = serve_proxy(vec![page("model")]);
        let (egress, lookups) =
            egress_proxied_resolving(proxy, vec![vec!["10.1.2.3"]], address::is_public);
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "ask the model");
        let mut sink = bravebot_core::event::NullSink;
        let mut policy = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        )
        .expect("policy begins");
        let response = egress
            .fetch(
                &mut policy,
                Request::get("http://model.example.test/v1"),
                Label::untrusted_public(),
            )
            .expect("no fetch is in flight");

        assert_eq!(response.status, 200);
        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// A host the proxy is not used for goes direct, so the lookup that classifies it is the
    /// agent's own and is made once.
    #[test]
    fn a_host_excluded_from_the_proxy_is_classified_once() {
        let (port, connections) = serve_counting(vec![page("direct")]);
        let (proxy, proxied) = serve_proxy(vec![page("proxied")]);
        let lookups = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let answers = || Answers {
            lookups: lookups.clone(),
            answers: vec![vec![ip("127.0.0.1")]],
        };
        let egress = Egress::with_transport(
            Timeouts::default(),
            &Transport::stated(
                TrustRoots::Bundled,
                Some(&format!("http://127.0.0.1:{proxy}")),
                Some("direct.example.test"),
            ),
        )
        .guarded_by(address::GuardedResolver::over(
            address::Lookup::new(answers()),
            loopback_only,
        ))
        .target_guarded_by(address::GuardedResolver::over(
            address::Lookup::new(answers()),
            loopback_only,
        ));

        let response = fetched(
            &egress,
            Request::get(format!("http://direct.example.test:{port}/")),
        )
        .expect("a host the proxy is not used for is fetched directly");

        assert_eq!(response.status, 200);
        assert_eq!(lookups.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(proxied.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn a_refused_address_is_a_failure_that_says_nothing_of_the_address_and_is_not_retried() {
        let error = EgressError::AddressRefused {
            url: "http://docs.example.com/".into(),
        };
        assert!(!error.is_transient());
        let text = error.to_string();
        assert!(text.contains("http://docs.example.com/"));
        let fields = failure_fields(
            "http://docs.example.com/",
            Purpose::PageFetch,
            &error,
            Duration::ZERO,
        )
        .expect("a refusal is logged");
        assert!(fields.iter().any(
            |(name, value)| *name == "kind" && format!("{value:?}").contains("address_refused")
        ));
    }

    /// The certificate and key files and the authority file of one test, in a scratch directory.
    struct ClientFiles {
        _directory: tempfile::TempDir,
        authority: std::path::PathBuf,
        certificate: std::path::PathBuf,
        key: std::path::PathBuf,
    }

    fn client_files(pair: fixtures::Pair) -> ClientFiles {
        let directory = tempfile::tempdir().expect("a scratch directory");
        let files = ClientFiles {
            authority: directory.path().join("authority.pem"),
            certificate: directory.path().join("client.crt"),
            key: directory.path().join("client.key"),
            _directory: directory,
        };
        fixtures::write_authority(&files.authority);
        pair.write_certificate(&files.certificate);
        pair.write_key(&files.key);
        files
    }

    /// An egress whose transport trusts the test authority and names `files` as its client pair.
    fn egress_presenting(files: &ClientFiles) -> Egress {
        Egress::with_transport(
            Timeouts::default(),
            &Transport::stated_with_roots_and_client_pair(
                TrustRoots::Named {
                    file: Some(files.authority.clone()),
                    directory: None,
                },
                Some(&files.certificate),
                Some(&files.key),
            ),
        )
    }

    /// A hook that replaces the pair in `files` with `next` when the server accepts its first
    /// connection, which is before that connection's handshake is read.
    fn replacing_with(files: &ClientFiles, next: fixtures::Pair) -> Option<fixtures::Hook> {
        let (certificate, key) = (files.certificate.clone(), files.key.clone());
        Some(std::sync::Arc::new(move |connection| {
            if connection == 0 {
                next.write_certificate(&certificate);
                next.write_key(&key);
            }
        }))
    }

    /// A hook that writes `next`'s certificate beside the key already in `files`, as a rotation
    /// does that has replaced one of the two files and not yet the other.
    fn replacing_only_the_certificate(
        files: &ClientFiles,
        next: fixtures::Pair,
    ) -> Option<fixtures::Hook> {
        let certificate = files.certificate.clone();
        Some(std::sync::Arc::new(move |connection| {
            if connection == 0 {
                next.write_certificate(&certificate);
            }
        }))
    }

    /// Sends `request` as a model request is sent: no fetch is in flight and nothing was approved.
    fn sent_to_a_provider(egress: &Egress, request: Request) -> Result<Response, EgressError> {
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "ask the model");
        let mut sink = bravebot_core::event::NullSink;
        // A test helper: a policy that does not begin is a broken fixture.
        // nosemgrep: trailofbits.rs.panic-in-function-returning-result.panic-in-function-returning-result
        let mut policy = bravebot_core::policy::Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::WebFetch,
            ]),
            &mut sink,
        )
        .expect("policy begins");
        egress.fetch(&mut policy, request, Label::untrusted_public())
    }

    /// Holds the process-wide diagnostic log pointed at a scratch directory, and points it nowhere
    /// when dropped, whether or not the test passed.
    struct Logged {
        directory: tempfile::TempDir,
        _held: std::sync::MutexGuard<'static, ()>,
    }

    impl Logged {
        fn start() -> Self {
            let held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
            let directory = tempfile::tempdir().expect("a scratch directory");
            bravebot_diag::configure(
                bravebot_diag::Level::Info,
                Some(directory.path().to_path_buf()),
            );
            Self {
                directory,
                _held: held,
            }
        }

        /// The lines written about the client pair.
        fn about_the_pair(&self) -> String {
            std::fs::read_dir(self.directory.path().join(bravebot_diag::DIRECTORY))
                .map(|entries| {
                    entries
                        .flatten()
                        .flat_map(|entry| {
                            std::fs::read_to_string(entry.path())
                                .unwrap_or_default()
                                .lines()
                                .filter(|line| line.contains("client_pair_reread"))
                                .map(str::to_string)
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default()
        }
    }

    impl Drop for Logged {
        fn drop(&mut self) {
            bravebot_diag::configure(bravebot_diag::Level::Error, None);
        }
    }

    /// NET-11: a server that requires a client certificate is given the pair the environment named
    /// by a request marked as a provider's, and answers it. Rejects an implementation that loads the
    /// pair and never offers it, or offers a different one.
    #[test]
    fn a_client_certificate_is_presented_to_a_server_that_requires_one() {
        let files = client_files(fixtures::GOOD);
        let server = fixtures::Server::start(true, vec![fixtures::ok("answered")], None);
        let egress = egress_presenting(&files);

        let response = sent_to_a_provider(
            &egress,
            Request::get(server.url("/v1/models")).with_client_certificate(),
        )
        .expect("the server accepts the pair it requires");

        assert_eq!(response.status, 200);
        let attempts = server.attempts();
        assert_eq!(attempts.len(), 1, "{attempts:?}");
        assert_eq!(
            attempts[0].presented.as_deref(),
            Some(fixtures::GOOD.certificate_der().as_slice())
        );
        assert!(attempts[0].read_request);
    }

    /// NET-11: a request that is not marked is sent on an agent that holds no certificate, although
    /// the environment named one and the server asked. Rejects an implementation that presents the
    /// pair to every host, which is what the sign-in clients and a fetch would then do.
    #[test]
    fn a_client_certificate_is_not_sent_on_a_request_that_does_not_ask_for_it() {
        let files = client_files(fixtures::GOOD);
        let server =
            fixtures::Server::start(false, vec![fixtures::ok("a"), fixtures::ok("b")], None);
        let egress = egress_presenting(&files);

        let marked = sent_to_a_provider(
            &egress,
            Request::get(server.url("/marked")).with_client_certificate(),
        )
        .expect("answered");
        let plain = sent_to_a_provider(&egress, Request::get(server.url("/plain")))
            .expect("a server that does not require one answers");

        assert_eq!((marked.status, plain.status), (200, 200));
        let attempts = server.attempts();
        assert_eq!(attempts.len(), 2, "{attempts:?}");
        assert_eq!(
            attempts[0].presented.as_deref(),
            Some(fixtures::GOOD.certificate_der().as_slice()),
            "the marked request is the control: the server does ask"
        );
        assert_eq!(
            attempts[1].presented, None,
            "the plain request presented one"
        );
        assert!(attempts[1].read_request);
    }

    /// NET-11, NET-2: a redirect to another socket is sent without the certificate, and a redirect
    /// within the socket keeps presenting it. Rejects an implementation that keeps the presenting
    /// agent for every hop, and one that drops the pair on every hop.
    #[test]
    fn a_client_certificate_is_not_sent_to_another_socket_on_a_redirect() {
        let elsewhere = fixtures::Server::start(false, vec![fixtures::ok("elsewhere")], None);
        let home = fixtures::Server::start(
            false,
            vec![
                fixtures::redirect("/second"),
                fixtures::redirect(&elsewhere.url("/landed")),
            ],
            None,
        );
        let files = client_files(fixtures::GOOD);
        let egress = egress_presenting(&files);

        let response = sent_to_a_provider(
            &egress,
            Request::get(home.url("/first")).with_client_certificate(),
        );
        // The second reply is read by the same server for the second hop.
        let home_attempts = home.attempts();
        let elsewhere_attempts = elsewhere.attempts();

        assert!(response.is_ok(), "{response:?}");
        assert_eq!(home_attempts.len(), 2, "{home_attempts:?}");
        for attempt in &home_attempts {
            assert_eq!(
                attempt.presented.as_deref(),
                Some(fixtures::GOOD.certificate_der().as_slice()),
                "a hop on the request's own socket presents the pair"
            );
        }
        assert_eq!(elsewhere_attempts.len(), 1, "{elsewhere_attempts:?}");
        assert_eq!(
            elsewhere_attempts[0].presented, None,
            "the hop to another socket presented the pair"
        );
        assert!(elsewhere_attempts[0].read_request);
    }

    /// NET-6, NET-11: a first hop that fails, on a pair the files no longer hold, is sent once more
    /// with the pair they now hold. The pair in use at the start is one the server does not trust and
    /// the server replaces the files as it accepts the first connection, so only a re-read can make
    /// the second connection succeed. Rejects an implementation that never reads the files again,
    /// and one that reads them and keeps using the first pair.
    #[test]
    fn a_changed_pair_is_sent_once_more_after_a_refused_handshake() {
        let logged = Logged::start();
        let files = client_files(fixtures::STRANGER);
        let server = fixtures::Server::start(
            true,
            vec![fixtures::ok("answered")],
            replacing_with(&files, fixtures::CHANGED),
        );
        let egress = egress_presenting(&files);

        let response = sent_to_a_provider(
            &egress,
            Request::get(server.url("/v1/models")).with_client_certificate(),
        )
        .expect("the second send presents the pair the files now hold");

        assert_eq!(response.status, 200);
        let attempts = server.attempts();
        assert_eq!(attempts.len(), 2, "{attempts:?}");
        assert!(!attempts[0].read_request, "the first pair was refused");
        assert_eq!(
            attempts[1].presented.as_deref(),
            Some(fixtures::CHANGED.certificate_der().as_slice())
        );
        assert!(attempts[1].read_request);
        let log = logged.about_the_pair();
        assert!(log.contains("client_pair_reread "), "{log}");
        assert!(log.contains("changed=yes"), "{log}");
    }

    /// NET-6, NET-11: the same failure with files that still hold the same pair is not sent again,
    /// since the second send would fail as the first did. Rejects an implementation that retries
    /// after every connection failure whether or not the pair changed.
    #[test]
    fn an_unchanged_pair_is_not_sent_again() {
        let logged = Logged::start();
        let files = client_files(fixtures::STRANGER);
        let server = fixtures::Server::start(true, vec![fixtures::ok("never read")], None);
        let egress = egress_presenting(&files);

        let outcome = sent_to_a_provider(
            &egress,
            Request::get(server.url("/v1/models")).with_client_certificate(),
        );

        assert!(
            matches!(outcome, Err(EgressError::Transport { .. })),
            "{outcome:?}"
        );
        let attempts = server.attempts();
        assert_eq!(attempts.len(), 1, "sent again: {attempts:?}");
        let log = logged.about_the_pair();
        assert!(log.contains("changed=no"), "{log}");
    }

    /// NET-11: a rotation that has replaced the certificate and not yet the key is read as a pair
    /// that disagree, so the pair in use stays and nothing is sent again. The log says which file
    /// could not be used by its role and never by its path. Rejects an implementation that adopts
    /// whatever it reads, which would stop presenting anything until the key was replaced.
    #[test]
    fn a_half_written_rotation_keeps_the_pair_in_use_and_is_not_sent_again() {
        let logged = Logged::start();
        let files = client_files(fixtures::STRANGER);
        let server = fixtures::Server::start(
            true,
            vec![fixtures::ok("never read")],
            replacing_only_the_certificate(&files, fixtures::CHANGED),
        );
        let egress = egress_presenting(&files);

        let outcome = sent_to_a_provider(
            &egress,
            Request::get(server.url("/v1/models")).with_client_certificate(),
        );

        assert!(
            matches!(outcome, Err(EgressError::Transport { .. })),
            "{outcome:?}"
        );
        assert_eq!(server.attempts().len(), 1);
        let log = logged.about_the_pair();
        assert!(log.contains("client_pair_reread_failed"), "{log}");
        assert!(log.contains("file=key"), "{log}");
        assert!(log.contains("changed=no"), "{log}");
        let directory = files
            .key
            .parent()
            .expect("a directory")
            .display()
            .to_string();
        assert!(!log.contains(&directory), "a path reached the log: {log}");
    }

    /// NET-6: a refusal by status is not a connection that failed, so the files are not read again
    /// and nothing is sent twice, although the files now hold a different pair. Rejects an
    /// implementation that retries on any error rather than on a failed connection.
    #[test]
    fn a_refusal_by_status_does_not_read_the_pair_again() {
        let logged = Logged::start();
        let files = client_files(fixtures::GOOD);
        let refused = "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let server = fixtures::Server::start(
            true,
            vec![refused.to_string(), fixtures::ok("never read")],
            replacing_with(&files, fixtures::CHANGED),
        );
        let egress = egress_presenting(&files);

        let outcome = sent_to_a_provider(
            &egress,
            Request::get(server.url("/v1/models")).with_client_certificate(),
        );

        assert!(
            matches!(outcome, Err(EgressError::Status { status: 503, .. })),
            "{outcome:?}"
        );
        assert_eq!(server.attempts().len(), 1);
        assert_eq!(logged.about_the_pair(), "");
    }

    /// NET-11: a key that is not the certificate's is refused by its path when the pair is read,
    /// without panicking, and no request carries a certificate. Rejects an implementation that
    /// skips the agreement check, which the TLS library then fails on at the first request.
    #[test]
    fn a_mismatched_pair_is_refused_with_the_key_path_and_presents_nothing() {
        let logged = Logged::start();
        let files = client_files(fixtures::GOOD);
        fixtures::CHANGED.write_key(&files.key);
        let transport = Transport::stated_with_roots_and_client_pair(
            TrustRoots::Named {
                file: Some(files.authority.clone()),
                directory: None,
            },
            Some(&files.certificate),
            Some(&files.key),
        );
        let [problem] = transport.client_problems() else {
            panic!("one problem expected: {:?}", transport.client_problems());
        };
        assert_eq!(problem.path, files.key);
        assert!(
            problem
                .to_string()
                .contains(&files.key.display().to_string())
        );
        assert!(!transport.presents_client_certificate());

        let server = fixtures::Server::start(false, vec![fixtures::ok("never read")], None);
        let egress = Egress::with_transport(Timeouts::default(), &transport);
        let outcome = sent_to_a_provider(
            &egress,
            Request::get(server.url("/v1/models")).with_client_certificate(),
        );

        assert!(
            matches!(outcome, Err(EgressError::Transport { .. })),
            "{outcome:?}"
        );
        for attempt in server.attempts() {
            assert_eq!(attempt.presented, None);
            assert!(!attempt.read_request, "the request reached the server");
        }
        drop(logged);
    }

    /// A request printed with `{:?}` names its headers and holds none of their values, in either
    /// header list or in the body. The regression it rejects: the derived `Debug`, which prints
    /// every value, so a key sent in a header reaches a log line that formats the request.
    #[test]
    fn a_request_prints_its_header_names_and_never_their_values() {
        let request = Request::post("https://example.test/path", b"body-sentinel".to_vec())
            .header("X-Test-Header", "sentinel-value")
            .socket_header("X-Test-Socket-Header", "sentinel-value");
        let printed = format!("{request:?}");
        assert!(printed.contains("X-Test-Header"), "{printed}");
        assert!(printed.contains("X-Test-Socket-Header"), "{printed}");
        assert!(!printed.contains("sentinel-value"), "{printed}");
        assert!(!printed.contains("body-sentinel"), "{printed}");
    }

    /// NET-7: the certificates a transport names are what a handshake is put to, and they replace
    /// the built-in set. Rejects a client that ignores the named roots (the handshake with the test
    /// authority's server then fails), one that trusts the built-in set alone, and one that trusts
    /// whatever it is shown (a handshake with an authority that did not sign the server then
    /// succeeds).
    #[test]
    fn named_roots_decide_who_a_handshake_trusts() {
        let directory = tempfile::tempdir().expect("a scratch directory");
        let authority = directory.path().join("authority.pem");
        let other = directory.path().join("other.pem");
        fixtures::write_authority(&authority);
        fixtures::STRANGER.write_certificate(&other);
        let server = fixtures::Server::start(false, vec![fixtures::ok("answered")], None);
        let reached_by = |roots: TrustRoots| {
            let egress =
                Egress::with_transport(Timeouts::default(), &Transport::stated(roots, None, None));
            sent_to_a_provider(&egress, Request::get(server.url("/v1/models")))
        };

        let named = reached_by(TrustRoots::Named {
            file: Some(authority),
            directory: None,
        });
        let built_in = reached_by(TrustRoots::Bundled);
        let another = reached_by(TrustRoots::Named {
            file: Some(other),
            directory: None,
        });

        assert!(
            matches!(&named, Ok(response) if response.status == 200),
            "the authority that signed the server is trusted when it is named: {named:?}"
        );
        assert!(
            matches!(built_in, Err(EgressError::Transport { .. })),
            "the built-in set does not hold the test authority: {built_in:?}"
        );
        assert!(
            matches!(another, Err(EgressError::Transport { .. })),
            "naming a different authority does not leave the built-in set or the first one trusted: {another:?}"
        );
    }
}
