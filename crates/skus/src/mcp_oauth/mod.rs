//! Signing in to a remote MCP server that asks for OAuth, in a browser, and keeping the sign-in
//! ([mcp-servers.md](../../../../docs/specs/mcp-servers.md#SERVERS-30)).
//!
//! # Why this crate has no labels
//!
//! The reason is the one [the crate](crate) gives. A person types `bravebot mcp auth <alias>` at a
//! shell, so no planner exists and no model has a context. The bytes read from outside are a
//! callback from a browser and the replies of a token endpoint. They are compared and parsed here.
//! What leaves this module is a token that is never read, a number of seconds, and a value from the
//! closed set of [`Class`], [`SignInError`] and [`TokenError`]. No string taken from a reply is
//! part of one.
//!
//! # Where the destinations come from
//!
//! The other sign-ins compile their hosts in. This one cannot: the authorization and token
//! endpoints of an MCP server are published by the server, which is bytes somebody else wrote. So
//! this module never discovers them. The caller asks the person, who is shown both, and passes the
//! [`Endpoints`] the person agreed to. A token endpoint is kept in the sign-in's file beside the
//! tokens, so a renewal goes to the host the person was shown and to no other, and nothing a reply,
//! a model, a settings file or an environment variable says can change it.
//!
//! # What is here and what is not
//!
//! The sign-in, the file it is stored in, and the replacing of an access token that is about to
//! expire ([`Renewer`]). The discovery of the endpoints is in `bravebot-mcp`, since it goes through
//! the egress gate, and the request that carries the access token is in `bravebot-agent`.
//!
//! One file for each alias and declaration digest, `mcp-oauth/<alias>.<digest>.json`, so a changed
//! declaration has no sign-in until the person signs in again.

mod account;
mod authorize;
mod exchange;

pub use crate::chatgpt::Announcement;
pub use crate::chatgpt::Limits;
pub use crate::chatgpt::Pages;
pub use crate::google::Client;
pub use crate::google::NotAClient;
pub use crate::oauth::{Access, AccountError, Class, Defect, TokenError};
pub use account::{Account, McpOauth, forget, forget_every, path};

use crate::Secret;
use crate::oauth::{self, encoding};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The two endpoints the person agreed to. Each is `https`, or `http` to a loopback address, and
/// printable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// Where the browser is sent.
    pub authorize: String,
    /// Where the code and the refresh token are presented.
    pub token: String,
}

/// What the sign-in is for.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// The alias of the declaration, which names the file.
    pub alias: &'a str,
    /// The digest of the declaration, which names the file.
    pub digest: &'a str,
    /// The scopes the declaration names, and the only ones asked for.
    pub scopes: &'a [String],
}

/// Whether `url` is an endpoint a token may be sent to: `https`, or `http` to a loopback address
/// where a test or a server on this machine answers, printable, and with no credential in it.
///
/// The host is read before it is compared, as `bravebot_core::url::host_of` reads one
/// ([CMP-001](../../../../docs/best-practices/comparisons.md#CMP-001)): bracketed IPv6 literals
/// without their brackets, the port left out, and the case folded. It is spelled here and not taken
/// from `bravebot-core` because [LAYER-1](../../../../docs/specs/layering.md#LAYER-1) gives this
/// crate no dependency on another crate here, the cost [`crate::store`] records for its own copies.
/// `bravebot_mcp::oauth::address_to_show` makes the same decision with `host_of`, and the tests of
/// both hold the same cases.
pub fn is_endpoint(url: &str) -> bool {
    if url.len() > 2048 || !url.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    match scheme {
        "https" => true,
        "http" => is_loopback_host(&host_of_authority(authority)),
        _ => false,
    }
}

/// The host of an authority with no credential in it, lowercased: the part before the port, and the
/// inside of a bracketed IPv6 literal.
fn host_of_authority(authority: &str) -> String {
    let host = match authority.strip_prefix('[') {
        Some(rest) => rest.split_once(']').map_or("", |(inside, _)| inside),
        None => authority
            .split_once(':')
            .map_or(authority, |(host, _)| host),
    };
    host.to_ascii_lowercase()
}

/// The three spellings of this machine a loopback server is reached by.
fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// Why the sign-in stopped.
///
/// Each variant is the step that failed and, for a failed request, the class of its status. None
/// holds text taken from a reply, a request, a callback or a settings file.
#[derive(Debug)]
pub enum SignInError {
    /// An endpoint is not one a token may be sent to. Nothing was opened or sent.
    Endpoint,
    /// The listener could not start. No browser was opened.
    Listener,
    /// The browser did not come back within the time allowed.
    TimedOut,
    /// The callback carried no authorization code.
    NoCode,
    /// The token request failed.
    Exchange(Class),
    /// The reply held no refresh token, so the sign-in could not be renewed.
    NoRefreshToken,
    /// The clock is set before 1970, so no expiry can be compared with it. Nothing was stored.
    Clock,
    /// The sign-in could not be stored.
    Store(AccountError),
    /// The caller's stop was set before the sign-in was stored. Nothing was stored.
    Cancelled,
}

/// A short name for the step, for a log or a test.
impl std::fmt::Display for SignInError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Endpoint => f.write_str("endpoint"),
            Self::Listener => f.write_str("listener"),
            Self::TimedOut => f.write_str("timed out"),
            Self::NoCode => f.write_str("no code"),
            Self::Exchange(class) => write!(f, "exchange {class}"),
            Self::NoRefreshToken => f.write_str("no refresh token"),
            Self::Clock => f.write_str("clock"),
            Self::Store(failure) => write!(f, "store {failure}"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for SignInError {}

/// A completed sign-in. It holds nothing secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    /// When the access token expires, as `2026-10-22T21:05:27Z`.
    pub expires: String,
    /// Where the sign-in was stored.
    pub stored_in: std::path::PathBuf,
}

/// Sign in to `target` through `endpoints`, under `client`, and store the sign-in where [`path`]
/// says.
///
/// `announce` is called once, with the authorization URL and the port, after the listener is bound
/// and before anything waits. `transport` is what the caller has decided its clients trust and go
/// through, half-built so the caller can finish it. Setting `stop` ends the sign-in with
/// [`SignInError::Cancelled`] at any point before it is stored, and does nothing after.
#[expect(
    clippy::too_many_arguments,
    reason = "the endpoints, client and target, and the transport, limits, pages, stop and announcement the other sign-ins take"
)]
pub fn sign_in(
    endpoints: &Endpoints,
    client: &Client,
    target: &Target<'_>,
    transport: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    limits: &Limits,
    pages: &Pages<'_>,
    stop: &AtomicBool,
    announce: impl FnOnce(&Announcement<'_>),
) -> Result<SignedIn, SignInError> {
    let destination = path(target.alias, target.digest).map_err(SignInError::Store)?;
    run(
        endpoints,
        client,
        target,
        transport,
        limits,
        pages,
        &destination,
        encoding::clock,
        stop,
        announce,
    )
}

/// The sign-in, with `clock` as the seconds since 1970 or `None` where it reads before that.
#[expect(
    clippy::too_many_arguments,
    reason = "the clock and the destination are passed in only so tests can stand them in"
)]
fn run(
    endpoints: &Endpoints,
    client: &Client,
    target: &Target<'_>,
    transport: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    limits: &Limits,
    pages: &Pages<'_>,
    destination: &Path,
    clock: impl Fn() -> Option<u64>,
    stop: &AtomicBool,
    announce: impl FnOnce(&Announcement<'_>),
) -> Result<SignedIn, SignInError> {
    clock().ok_or(SignInError::Clock)?;
    if !is_endpoint(&endpoints.authorize) || !is_endpoint(&endpoints.token) {
        return Err(SignInError::Endpoint);
    }
    let request = authorize::Request::new();

    let listener = crate::chatgpt::listener::Listener::bind().map_err(|_| SignInError::Listener)?;
    let port = listener.port().map_err(|_| SignInError::Listener)?;
    let redirect_uri = format!("http://127.0.0.1:{port}/auth/callback");
    announce(&Announcement {
        url: &request.url(endpoints, client, target.scopes, &redirect_uri),
        port,
    });

    let callback = listener
        .wait(request.state(), limits.callback, pages, stop)
        .map_err(|waited| match waited {
            crate::chatgpt::listener::Waited::TimedOut => SignInError::TimedOut,
            crate::chatgpt::listener::Waited::Cancelled => SignInError::Cancelled,
        })?;
    let code = callback.code.ok_or(SignInError::NoCode)?;

    let agent = oauth::agent(transport);
    let tokens = exchange::exchange(
        &agent,
        &endpoints.token,
        client,
        &code,
        request.verifier(),
        &redirect_uri,
    )
    .map_err(SignInError::Exchange)?;
    // A grant with no refresh token cannot be renewed, so a sign-in stored from it would end with the
    // access token.
    let refresh = tokens.refresh.ok_or(SignInError::NoRefreshToken)?;
    let now = clock().ok_or(SignInError::Clock)?;
    let signed_in = Account {
        access_token: tokens.access,
        refresh_token: refresh,
        expires_at: tokens.lifetime.expiry(now),
        client_id: client.id().to_string(),
        client_secret: client.secret().cloned(),
        token_endpoint: endpoints.token.clone(),
    };
    if stop.load(Ordering::SeqCst) {
        return Err(SignInError::Cancelled);
    }
    account::save_at(destination, &signed_in).map_err(SignInError::Store)?;
    Ok(SignedIn {
        expires: signed_in.expires(),
        stored_in: destination.to_path_buf(),
    })
}

/// Hands out the access token of one alias and declaration, replacing one that is about to expire
/// by presenting the refresh token to the token endpoint the sign-in was made through.
pub struct Renewer(oauth::Renewer<McpOauth>);

impl Renewer {
    /// A renewer for the sign-in of `alias` made for the declaration digested as `digest`. Nothing
    /// is read until a token is asked for.
    pub fn open(
        alias: &str,
        digest: &str,
        transport: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    ) -> Result<Self, AccountError> {
        Ok(Self::at(path(alias, digest)?, transport))
    }

    /// A renewer for the sign-in kept in `file`. For a test, which names a scratch file.
    pub fn at(
        file: std::path::PathBuf,
        transport: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    ) -> Self {
        Self(oauth::Renewer::at((), transport, file))
    }

    /// The access token to send a request with: the stored one where its expiry is more than a
    /// minute away, and otherwise a new one.
    pub fn access_token(&mut self) -> Result<Access, TokenError> {
        self.0.access_token()
    }

    /// A token other than `refused`, which the server turned away before its expiry. The caller
    /// sends the request once more with it, and does not call this a second time for the same
    /// request.
    pub fn replace_refused(&mut self, refused: &Secret) -> Result<Access, TokenError> {
        self.0.replace_refused(refused)
    }
}

#[cfg(test)]
mod tests;
