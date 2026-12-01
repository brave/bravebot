//! Replacing an access token before it expires.
//!
//! The renewer is the one [`crate::oauth`] states for any sign-in, given the Google account and the
//! refresh of [`super::exchange`]. Where the access token is within a minute of its expiry, the
//! refresh token is presented to Google's token endpoint under the client the sign-in was made under
//! and the claim on the file, the reply is written, and only then is the new access token handed out.
//! The states of that renewal (a claim another process holds, a write the file could not take, a
//! sign-in that ended) are exercised through the ChatGPT account, which is the other kind of it. The
//! tests below are what is particular to this one.

use super::account::Google;

/// Hands out access tokens for the stored Google sign-in, replacing one that is about to expire.
pub type Renewer = crate::oauth::Renewer<Google>;

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]
    #![expect(
        clippy::let_underscore_must_use,
        reason = "a scratch directory that is not there to be removed is not a fault"
    )]
    use super::super::Hosts;
    use super::super::account::{self, Account};
    use super::*;
    use crate::Secret;
    use crate::oauth::encoding::now;
    use crate::oauth::stand_in::{Reply, named, serve};
    use crate::oauth::{Class, TokenError};
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(&format!("bravebot-google-renew-{name}"));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        directory.join("google-account.json")
    }

    fn stored(access: &str, refresh: &str, lasts: i64, secret: Option<&str>) -> Account {
        Account {
            access_token: Secret::new(access),
            refresh_token: Secret::new(refresh),
            expires_at: now().saturating_add_signed(lasts),
            client_id: "test-client.apps.googleusercontent.com".to_string(),
            client_secret: secret.map(Secret::new),
        }
    }

    fn renewer(base: &str, path: &Path) -> Renewer {
        Renewer::at(
            Hosts::at(base),
            ureq::Agent::config_builder(),
            path.to_path_buf(),
        )
    }

    fn on_disk(path: &Path) -> Account {
        account::load_at(path)
            .expect("a read")
            .expect("a stored sign-in")
    }

    /// A token with more than a minute left is sent as it is and nothing is asked of Google. A
    /// renewer that renewed every time would spend the refresh token on each request.
    #[test]
    fn a_token_with_more_than_a_minute_left_is_used_and_nothing_is_asked() {
        let path = scratch("fresh");
        account::save_at(&path, &stored("still-good", "r0", 120, None)).expect("a stored account");
        let server = serve(vec![]);

        let access = renewer(&server.base, &path)
            .access_token()
            .expect("a token");

        assert_eq!(access.token.expose(), "still-good");
        assert!(server.finish().is_empty());
    }

    /// A refresh presents the stored refresh token under the stored client, with its secret where the
    /// client has one and no secret field where it has none, in the fields listed and no other, with no
    /// credential in a header, and what it gives is in the file before the token is handed out. A
    /// refresh that presented no client would be refused by Google, one that sent an empty secret
    /// would be refused for a public client, and one that did not write would present a refresh token
    /// the server had replaced.
    #[test]
    fn a_refresh_presents_the_stored_refresh_token_under_the_stored_client_and_writes_the_reply() {
        for secret in [Some("a-test-client-secret"), None] {
            let path = scratch("writes");
            account::save_at(&path, &stored("old", "r0", -5, secret)).expect("a stored account");
            let server = serve(vec![Reply::json(
                200,
                "{\"access_token\":\"new\",\"refresh_token\":\"r1\",\"expires_in\":1800}",
            )]);

            let access = renewer(&server.base, &path)
                .access_token()
                .expect("a token");
            let asked = server.finish();

            assert_eq!(access.token.expose(), "new");
            assert_eq!(asked.len(), 1, "{asked:?}");
            let asked = &asked[0];
            assert_eq!(
                (asked.method.as_str(), asked.path.as_str()),
                ("POST", "/token")
            );
            assert_eq!(
                asked.header("content-type"),
                Some("application/x-www-form-urlencoded")
            );
            assert_eq!(asked.header("authorization"), None);
            let form = asked.form();
            let names: Vec<&str> = form.iter().map(|(name, _)| name.as_str()).collect();
            let wanted: &[&str] = if secret.is_some() {
                &["grant_type", "client_id", "client_secret", "refresh_token"]
            } else {
                &["grant_type", "client_id", "refresh_token"]
            };
            assert_eq!(names, wanted);
            assert_eq!(named(&form, "grant_type"), "refresh_token");
            assert_eq!(named(&form, "refresh_token"), "r0");
            assert_eq!(
                named(&form, "client_id"),
                "test-client.apps.googleusercontent.com"
            );
            let file = on_disk(&path);
            assert_eq!(file.access_token.expose(), "new");
            assert_eq!(file.refresh_token.expose(), "r1");
            assert_eq!(file.client_id, "test-client.apps.googleusercontent.com");
            assert_eq!(
                file.client_secret.as_ref().map(Secret::expose),
                secret,
                "the client is kept across a refresh"
            );
        }
    }

    /// A reply that grants no refresh token keeps the one presented: replacing it with nothing would
    /// sign the person out an hour later. Google does not replace a refresh token on use.
    #[test]
    fn a_reply_with_no_refresh_token_keeps_the_one_presented() {
        let path = scratch("kept");
        account::save_at(&path, &stored("old", "r0", -5, None)).expect("a stored account");
        let server = serve(vec![Reply::json(
            200,
            "{\"access_token\":\"new\",\"expires_in\":3600}",
        )]);

        renewer(&server.base, &path)
            .access_token()
            .expect("a token");
        server.finish();

        let file = on_disk(&path);
        assert_eq!(file.access_token.expose(), "new");
        assert_eq!(file.refresh_token.expose(), "r0");
    }

    /// A refresh refused as `invalid_grant` ends the sign-in: the file is removed and every later ask
    /// says it ended without asking again. Any other refusal, and `invalid_grant` at another status
    /// class, leaves the file and says which class it was. The codes another sign-in ends for do not
    /// end this one.
    #[test]
    fn a_refresh_refused_as_ended_removes_the_sign_in_and_any_other_leaves_it() {
        let path = scratch("ended");
        account::save_at(&path, &stored("old", "r0", -5, None)).expect("a stored account");
        let server = serve(vec![Reply::json(400, "{\"error\":\"invalid_grant\"}")]);
        let mut ending = renewer(&server.base, &path);

        assert!(matches!(ending.access_token(), Err(TokenError::Ended)));
        assert!(matches!(ending.access_token(), Err(TokenError::Ended)));
        assert_eq!(server.finish().len(), 1);
        assert!(!path.exists(), "the sign-in that ended was kept");

        for (reply, class) in [
            (
                Reply::json(503, "{\"error\":\"invalid_grant\"}"),
                Class::Unavailable,
            ),
            (
                Reply::json(400, "{\"error\":\"invalid_client\"}"),
                Class::Refused,
            ),
            (
                Reply::json(400, "{\"error\":\"invalid_refresh_token\"}"),
                Class::Refused,
            ),
            (Reply::json(429, "{}"), Class::RateLimited),
            (Reply::json(200, "{\"nothing\":1}"), Class::Incomplete),
        ] {
            let path = scratch("failed");
            account::save_at(&path, &stored("old", "r0", -5, None)).expect("a stored account");
            let server = serve(vec![reply]);

            let outcome = renewer(&server.base, &path).access_token();
            server.finish();

            assert!(
                matches!(outcome, Err(TokenError::Refresh(found)) if found == class),
                "{outcome:?} where {class:?} was wanted"
            );
            assert_eq!(on_disk(&path).refresh_token.expose(), "r0");
        }
    }

    /// A redirect in answer to a refresh is a failure and is not followed: it would carry the refresh
    /// token and the client secret to a host nobody compiled in.
    #[test]
    fn a_redirect_in_answer_to_a_refresh_is_not_followed_and_the_sign_in_is_left_alone() {
        let path = scratch("redirect");
        account::save_at(
            &path,
            &stored("old", "r0", -5, Some("a-test-client-secret")),
        )
        .expect("a stored account");
        let elsewhere = serve(vec![]);
        let server = serve(vec![Reply::redirect(&format!("{}/token", elsewhere.base))]);

        let outcome = renewer(&server.base, &path).access_token();

        assert!(
            matches!(outcome, Err(TokenError::Refresh(Class::Refused))),
            "{outcome:?}"
        );
        assert_eq!(server.finish().len(), 1);
        let reached = elsewhere.finish();
        assert!(reached.is_empty(), "the redirect was followed: {reached:?}");
        assert_eq!(on_disk(&path).refresh_token.expose(), "r0");
    }

    /// Nothing stored is not signed in, and is not an ask of the endpoint.
    #[test]
    fn no_stored_sign_in_is_not_signed_in() {
        let path = scratch("none");
        let server = serve(vec![]);

        let outcome = renewer(&server.base, &path).access_token();

        assert!(matches!(outcome, Err(TokenError::NotSignedIn)));
        assert!(server.finish().is_empty());
    }
}
