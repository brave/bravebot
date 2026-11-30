//! Signing in to Google with an OAuth client the person registered, in a browser, with no Google Cloud
//! CLI ([google-sign-in.md](../../../../docs/design/google-sign-in.md)).
//!
//! # Why this crate has no labels
//!
//! The reason is the one [the crate](crate) gives. A person types `bravebot auth login google` at a
//! shell, so no planner exists and no model has a context. The bytes read from outside are a
//! callback from a browser and the replies of Google's token endpoint. They are compared and parsed
//! here. What leaves this module is a token that is never read, a number of seconds, and a value from
//! the closed set of [`Class`] and [`SignInError`], each chosen from a step and the class of a
//! status. No string taken from a reply is part of either.
//!
//! # The client
//!
//! The program ships no OAuth client id and no client secret. A person registers a Desktop client in
//! their own Google Cloud project and gives bravebot its id, and its secret where the client has one,
//! as a [`Client`]. The sign-in takes the client as an argument and keeps it in the account file, as
//! the connector vault keeps the client id and secret of a connection in the credential item the
//! refresh token is in, so a refresh presents the client the sign-in was made under and no setting,
//! environment variable or `provider` block holds either.
//!
//! # What is here and what is not
//!
//! The sign-in, the file it is stored in, the forgetting of it, and the replacing of an access token
//! that is about to expire ([`Renewer`]). The listener, the PKCE values, the file, the claim and the
//! renewer are the ones [`crate::chatgpt`] and [`crate::oauth`] state for every sign-in. The requests
//! that carry an access token are in `bravebot-agent`.
//!
//! The hosts are constants ([`Hosts::compiled_in`]), and a test points the flow at a server of its
//! own through a constructor that exists only in test builds, and in a build with the `test-hosts`
//! feature, through [`GOOGLE_STAND_IN`]. A release build refuses that feature.

mod account;
mod authorize;
mod exchange;
mod renew;

// One `use` each, so the layering scan for the ChatGPT flow's `sign_in` (a group from the module plus the
// word) does not read this file, which uses the listener and the page types and not that flow.
pub use crate::chatgpt::Announcement;
pub use crate::chatgpt::Limits;
pub use crate::chatgpt::Pages;
pub use crate::oauth::{Access, AccountError, Class, Defect, TokenError};
pub use account::{Account, Client, Google, NotAClient, path};
pub use renew::Renewer;

use crate::oauth::{self, encoding};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The scope the sign-in asks for, which Vertex AI accepts. It is a constant of the program, and the
/// person who decided which client the sign-in uses confirms that it is the one a request needs.
pub const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";

/// The authorization page the browser is opened at.
const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";

/// The token endpoint that takes the code and the refresh token, and no other host does.
const TOKEN: &str = "https://oauth2.googleapis.com/token";

/// The fewest seconds an access token is taken to last, whatever the reply says. A reply that stated
/// 1 would have the token replaced on every ask, and a refresh token presented on each.
const SHORTEST_TOKEN_LIFETIME: u64 = 300;

/// The most seconds an access token is taken to last, whatever the reply says. A reply that stated
/// 18446744073709551615 would have a token never replaced by the clock.
const LONGEST_TOKEN_LIFETIME: u64 = 86_400;

/// The destinations of the sign-in. Compiled in: nothing a page, a reply, a model, a settings file
/// or an environment variable says names one.
pub struct Hosts {
    authorize: String,
    token: String,
}

/// The variable that names a stand-in for every destination, in a build with the `test-hosts`
/// feature. A build without it holds no code that reads the variable, and a release build with it
/// does not compile, so no variable can name a destination in anything that ships.
#[cfg(all(feature = "test-hosts", debug_assertions))]
pub const GOOGLE_STAND_IN: &str = "BRAVEBOT_TEST_GOOGLE_STAND_IN";

impl Hosts {
    /// The authorization page the browser is opened at and the token endpoint.
    pub fn compiled_in() -> Self {
        #[cfg(all(feature = "test-hosts", debug_assertions))]
        if let Some(base) = std::env::var(GOOGLE_STAND_IN)
            .ok()
            .filter(|base| !base.is_empty())
        {
            return Self::at(&base);
        }
        Self {
            authorize: AUTHORIZE.to_string(),
            token: TOKEN.to_string(),
        }
    }

    /// Every destination under `base`, a server a test runs. Not in a release build, so no flag, no
    /// variable and no file can send a token anywhere but the hosts above.
    #[cfg(any(test, feature = "test-hosts"))]
    pub fn at(base: &str) -> Self {
        Self {
            authorize: format!("{base}/authorize"),
            token: format!("{base}/token"),
        }
    }
}

/// Why the sign-in stopped.
///
/// Each variant is the step that failed and, for a failed request, the class of its status. None
/// holds text taken from a reply, a request, a callback or a settings file.
#[derive(Debug)]
pub enum SignInError {
    /// The listener could not start. No browser was opened.
    Listener,
    /// The browser did not come back within the time allowed.
    TimedOut,
    /// The callback carried no authorization code.
    NoCode,
    /// The token request failed.
    Exchange(Class),
    /// The reply did not grant the scope the program asked for.
    NoScope,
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
            Self::Listener => f.write_str("listener"),
            Self::TimedOut => f.write_str("timed out"),
            Self::NoCode => f.write_str("no code"),
            Self::Exchange(class) => write!(f, "exchange {class}"),
            Self::NoScope => f.write_str("scope not granted"),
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

/// Sign in under `client`, and store the account where [`path`] says.
///
/// `announce` is called once, with the authorization URL and the port, after the listener is bound
/// and before anything waits. It shows the URL and asks for the browser, and the sign-in carries on
/// whether or not a browser opened. `transport` is what the caller has decided its clients trust and
/// go through, half-built so the caller can finish it. `pages` is the words the browser is shown when
/// it returns. Setting `stop` ends the sign-in with [`SignInError::Cancelled`] at any point before it
/// is stored, and does nothing after.
pub fn sign_in(
    hosts: &Hosts,
    client: &Client,
    transport: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    limits: &Limits,
    pages: &Pages<'_>,
    stop: &AtomicBool,
    announce: impl FnOnce(&Announcement<'_>),
) -> Result<SignedIn, SignInError> {
    let destination = path().map_err(SignInError::Store)?;
    run(
        hosts,
        client,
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
///
/// The access token's expiry is compared with the clock, and a clock that reads no time would put
/// every expiry after it. So the clock is read before anything is opened or bound, and again where the
/// reply arrives, and a reading of `None` at either ends the sign-in with nothing stored.
#[expect(
    clippy::too_many_arguments,
    reason = "the clock and the destination are passed in only so tests can stand them in"
)]
fn run(
    hosts: &Hosts,
    client: &Client,
    transport: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
    limits: &Limits,
    pages: &Pages<'_>,
    destination: &Path,
    clock: impl Fn() -> Option<u64>,
    stop: &AtomicBool,
    announce: impl FnOnce(&Announcement<'_>),
) -> Result<SignedIn, SignInError> {
    clock().ok_or(SignInError::Clock)?;
    let request = authorize::Request::new();

    let listener = crate::chatgpt::listener::Listener::bind().map_err(|_| SignInError::Listener)?;
    let port = listener.port().map_err(|_| SignInError::Listener)?;
    let redirect_uri = format!("http://127.0.0.1:{port}/auth/callback");
    announce(&Announcement {
        url: &request.url(hosts, client, &redirect_uri),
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
        hosts,
        client,
        &code,
        request.verifier(),
        &redirect_uri,
    )
    .map_err(SignInError::Exchange)?;
    // A grant that lacks the scope asked for is not stored: a turn would send a token the service
    // turns away.
    if !tokens.has_scope {
        return Err(SignInError::NoScope);
    }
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

#[cfg(test)]
mod tests;
