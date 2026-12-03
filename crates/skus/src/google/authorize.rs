//! The authorization request: the values one sign-in generates and the URL the browser is opened at.
//!
//! The URL is built from these values, the person's client id and constants. Nothing in it comes from
//! a settings file, a model or a page.

use super::{Client, Hosts, SCOPE};
use crate::Secret;
use crate::oauth::encoding::{base64url, percent_encode, random_value};
use sha2::{Digest, Sha256};

/// The values of one sign-in.
///
/// A second `auth login google` makes a new one, so a callback carrying an earlier flow's `state` is
/// not this one's. The verifier leaves the process once, in the code exchange, and is cleared with the
/// rest when this is dropped.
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
    /// `prompt=consent` are what make Google return a refresh token.
    pub(super) fn url(&self, hosts: &Hosts, client: &Client, redirect_uri: &str) -> String {
        let challenge = base64url(&Sha256::digest(self.verifier.expose().as_bytes()));
        let parameters = [
            ("response_type", "code"),
            ("client_id", client.id()),
            ("redirect_uri", redirect_uri),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", self.state.expose()),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ];
        let query: Vec<String> = parameters
            .into_iter()
            .map(|(name, value)| format!("{name}={}", percent_encode(value)))
            .collect();
        format!("{}?{}", hosts.authorize, query.join("&"))
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;
    use crate::oauth::stand_in::{named, parameters};

    const REDIRECT: &str = "http://127.0.0.1:40000/auth/callback";

    fn client() -> Client {
        Client::new("test-client.apps.googleusercontent.com", None).expect("a client")
    }

    /// The request carries the listed parameters and no other, under the person's client and the
    /// program's scope, to the compiled-in authorization page. A request that left out `access_type`
    /// would get no refresh token, one that named another scope would get a token Vertex AI refuses,
    /// and one that added a parameter would say more than the spec lists.
    #[test]
    fn the_request_carries_the_listed_parameters_under_the_persons_client() {
        let url = Request::new().url(&Hosts::compiled_in(), &client(), REDIRECT);

        assert!(
            url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"),
            "{url}"
        );
        let found = parameters(&url);
        let mut names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "access_type",
                "client_id",
                "code_challenge",
                "code_challenge_method",
                "prompt",
                "redirect_uri",
                "response_type",
                "scope",
                "state",
            ]
        );
        assert_eq!(named(&found, "response_type"), "code");
        assert_eq!(
            named(&found, "client_id"),
            "test-client.apps.googleusercontent.com"
        );
        assert_eq!(named(&found, "redirect_uri"), REDIRECT);
        assert_eq!(
            named(&found, "scope"),
            "https://www.googleapis.com/auth/cloud-platform"
        );
        assert_eq!(named(&found, "code_challenge_method"), "S256");
        assert_eq!(named(&found, "access_type"), "offline");
        assert_eq!(named(&found, "prompt"), "consent");
    }

    /// The challenge is the S256 of the verifier this request holds, and the verifier is not in the
    /// URL. A `plain` method, or a challenge of another value, would let a program that read the URL
    /// complete the sign-in.
    #[test]
    fn the_challenge_is_the_hash_of_the_verifier_and_the_verifier_is_not_in_the_url() {
        let request = Request::new();
        let url = request.url(&Hosts::compiled_in(), &client(), REDIRECT);
        let found = parameters(&url);

        let expected = base64url(&Sha256::digest(request.verifier().expose().as_bytes()));
        assert_eq!(named(&found, "code_challenge"), expected);
        assert!(!url.contains(request.verifier().expose()), "{url}");
    }

    /// Each sign-in makes values of its own, and the state is not the verifier. A `state` that two
    /// sign-ins shared would let a callback meant for the first complete the second.
    #[test]
    fn each_sign_in_generates_its_own_verifier_and_state() {
        let first = Request::new();
        let second = Request::new();

        assert_ne!(first.verifier().expose(), second.verifier().expose());
        assert_ne!(first.state().expose(), second.state().expose());
        assert_ne!(first.state().expose(), first.verifier().expose());
    }

    /// The query is encoded, so the redirect's `:` and `/` and the scope's `/` are read back whole.
    #[test]
    fn the_values_are_percent_encoded_in_the_url() {
        let url = Request::new().url(&Hosts::compiled_in(), &client(), REDIRECT);

        assert!(
            url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A40000%2Fauth%2Fcallback"),
            "{url}"
        );
        assert!(
            url.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcloud-platform"),
            "{url}"
        );
        assert!(!url.contains(' '), "{url}");
    }
}
