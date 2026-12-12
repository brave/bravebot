//! The authorization request: the values one sign-in generates and the URL the browser is opened at.
//!
//! The URL is built from these values, the person's client id, the scopes the declaration names and
//! the authorization endpoint the person was shown. Nothing in it comes from a reply or a model.

use super::{Client, Endpoints};
use crate::Secret;
use crate::oauth::encoding::{base64url, percent_encode, random_value};
use sha2::{Digest, Sha256};

/// The values of one sign-in.
///
/// A second `bravebot mcp auth` makes a new one, so a callback carrying an earlier flow's `state` is
/// not this one's. The verifier leaves the process once, in the code exchange, and is cleared with
/// the rest when this is dropped.
pub(super) struct Request {
    verifier: Secret,
    state: Secret,
}

impl Request {
    pub(super) fn new() -> Self {
        Self {
            verifier: Secret::new(random_value()),
            state: Secret::new(random_value()),
        }
    }

    pub(super) fn state(&self) -> &Secret {
        &self.state
    }

    pub(super) fn verifier(&self) -> &Secret {
        &self.verifier
    }

    /// The URL the browser is opened at, which redirects to `redirect_uri`.
    ///
    /// It holds the `state`, the challenge and the client id, and nothing that can complete a
    /// sign-in: the challenge is public by construction, and a `code` obtained with another
    /// program's challenge does not exchange against this verifier. `access_type=offline` and
    /// `prompt=consent` are what make Google return a refresh token, and a server that does not
    /// know them ignores them (RFC 6749, 3.1).
    pub(super) fn url(
        &self,
        endpoints: &Endpoints,
        client: &Client,
        scopes: &[String],
        redirect_uri: &str,
    ) -> String {
        let challenge = base64url(&Sha256::digest(self.verifier.expose().as_bytes()));
        let scope = scopes.join(" ");
        let mut parameters = vec![
            ("response_type", "code"),
            ("client_id", client.id()),
            ("redirect_uri", redirect_uri),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", self.state.expose()),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ];
        // Only the scopes the declaration names, and none where it names none.
        if !scope.is_empty() {
            parameters.push(("scope", scope.as_str()));
        }
        let query: Vec<String> = parameters
            .into_iter()
            .map(|(name, value)| format!("{name}={}", percent_encode(value)))
            .collect();
        let joiner = if endpoints.authorize.contains('?') {
            '&'
        } else {
            '?'
        };
        format!("{}{joiner}{}", endpoints.authorize, query.join("&"))
    }
}
