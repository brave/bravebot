//! The access token of a remote MCP server the person signed in to
//! ([SERVERS-30](../../../docs/specs/mcp-servers.md#SERVERS-30)).
//!
//! The sign-in is made by `bravebot mcp auth <alias>`, typed by the person at a terminal, and kept in
//! a file by `bravebot-skus`. This hands a request the access token that file holds, renewed where it
//! is within a minute of its end, and says nothing else: it starts no sign-in, opens no browser and
//! asks nobody. A server that turns the token away is told of as needing the person to sign in again,
//! in the words of [`the_sign_in_is_needed`], and nothing is retried beyond the one renewal
//! [`bravebot_mcp::HttpServer`] makes.
//!
//! No token reaches a prompt, a report, the trail or a result: the token is a [`Secret`] from the
//! renewer to the header, and the one failure a turn is told of is a closed set.

use bravebot_config::Secret;
use bravebot_i18n::t;
use bravebot_mcp::oauth::{Bearer, Unsigned};
use bravebot_net::Transport;
use bravebot_skus::mcp_oauth::{Access, Renewer, TokenError};

/// What discovering where a server signs in can come to, and the endpoints it can find. Re-exported
/// so the command a person types reaches discovery through this crate, as it reaches the rest of
/// what a session starts a server with.
pub use bravebot_mcp::oauth::{Endpoints, Failed, address_to_show};

/// The authorization servers the server at `url` says it has, asked of its own host.
pub fn authorization_servers(url: &str) -> Result<Vec<String>, Failed> {
    bravebot_mcp::oauth::authorization_servers(url)
}

/// The endpoints the authorization server `issuer` says it has, which a person agreed to.
pub fn endpoints(issuer: &str) -> Result<Endpoints, Failed> {
    bravebot_mcp::oauth::endpoints(issuer)
}

/// The access token of the sign-in of one alias, made for one declaration.
///
/// Opened when the server is started and read once for each request. The renewer reads the file
/// again whenever the token is within a minute of its end, under the claim the file is written
/// under, so a second process that renews at the same time does not present the same refresh token.
pub struct StoredSignIn {
    /// `None` where the file cannot be named: no state directory, or an alias or digest that names
    /// no file. Every request then ends as needing the person to sign in.
    renewer: Option<Renewer>,
}

impl std::fmt::Debug for StoredSignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoredSignIn(<redacted>)")
    }
}

impl StoredSignIn {
    /// The sign-in of `alias` made for the declaration digested as `digest`. Nothing is read until a
    /// token is asked for.
    pub fn open(alias: &str, digest: &str) -> Self {
        Self {
            renewer: Renewer::open(alias, digest, Transport::shared().agent_config_builder()).ok(),
        }
    }

    /// The sign-in kept in `file`, where a test says so instead of the state directory's.
    #[cfg(test)]
    pub(crate) fn at(file: std::path::PathBuf) -> Self {
        Self {
            renewer: Some(Renewer::at(
                file,
                Transport::shared().agent_config_builder(),
            )),
        }
    }
}

/// The token of an answer of the renewer, or the closed reason there is none.
fn token_of(answer: Result<Access, TokenError>) -> Result<Secret, Unsigned> {
    match answer {
        // Not signed in, or the server ended the sign-in: the person signs in again.
        Err(TokenError::NotSignedIn | TokenError::Ended) => Err(Unsigned::SignInNeeded),
        // A file that cannot be read, or a renewal that failed in another way, ends nothing, and
        // signing in again is not what mends it.
        Err(TokenError::Store(_) | TokenError::Refresh(_)) => Err(Unsigned::Unavailable),
        Ok(access) => Ok(Secret::new(access.token.expose())),
    }
}

impl Bearer for StoredSignIn {
    fn token(&mut self) -> Result<Secret, Unsigned> {
        match self.renewer.as_mut() {
            Some(renewer) => token_of(renewer.access_token()),
            None => Err(Unsigned::SignInNeeded),
        }
    }

    fn replace(&mut self, refused: &Secret) -> Result<Secret, Unsigned> {
        let refused = bravebot_skus::Secret::new(refused.expose());
        match self.renewer.as_mut() {
            Some(renewer) => token_of(renewer.replace_refused(&refused)),
            None => Err(Unsigned::SignInNeeded),
        }
    }
}

/// The sentence a person is told when a server needs them to sign in, naming the command that does
/// it. The alias is the person's own word and is passed drawn.
pub fn the_sign_in_is_needed(alias: &str) -> String {
    t!(mcp_sign_in_needed, alias = alias)
}
