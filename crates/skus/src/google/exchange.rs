//! The requests to Google's token endpoint: the code exchange, which presents the authorization code
//! and the PKCE verifier, and the refresh, which presents the refresh token.
//!
//! The reply is bytes this program did not write. What is taken from it is two tokens that are never
//! read, a number of seconds, and whether the scope asked for was granted. The one field of an error
//! body that is read is the code, compared with `invalid_grant`. The rest of the body, including every
//! error text, is dropped in this module.

use super::{Client, Hosts, LONGEST_TOKEN_LIFETIME, SCOPE, SHORTEST_TOKEN_LIFETIME};
use crate::Secret;
use crate::oauth::{
    Class, INVALID_GRANT, Lifetime, REPLY_LIMIT, Refused, Renewed, class_of, ends_the_sign_in,
    form, send,
};
use crate::secret::Document;

/// An access token's life when the reply states none.
const DEFAULT_LIFETIME: u64 = 3600;

/// What the token endpoint granted at the code exchange.
///
/// No equality, which the tokens do not have: see [`Secret`].
pub(super) struct Tokens {
    pub(super) access: Secret,
    /// The refresh token, where the reply holds one.
    pub(super) refresh: Option<Secret>,
    pub(super) lifetime: Lifetime,
    /// Whether the scope asked for was granted.
    pub(super) has_scope: bool,
}

/// The fields of a request under `client`: its id, and its secret where it has one.
fn under<'a>(client: &'a Client, mut fields: Vec<(&'a str, &'a str)>) -> Vec<(&'a str, &'a str)> {
    fields.push(("client_id", client.id()));
    if let Some(secret) = client.secret() {
        fields.push(("client_secret", secret.expose()));
    }
    fields
}

/// Present the code and the verifier under the client, for tokens.
pub(super) fn exchange(
    agent: &ureq::Agent,
    hosts: &Hosts,
    client: &Client,
    code: &Secret,
    verifier: &Secret,
    redirect_uri: &str,
) -> Result<Tokens, Class> {
    let mut fields = under(client, vec![("grant_type", "authorization_code")]);
    fields.push(("code", code.expose()));
    fields.push(("code_verifier", verifier.expose()));
    fields.push(("redirect_uri", redirect_uri));
    // The body is every secret of the exchange, so it is a buffer that clears itself.
    let body = Secret::new(form(&fields));
    let granted = granted(send(agent, &hosts.token, &body, None)?)?;
    Ok(Tokens {
        access: granted.access,
        refresh: granted.refresh,
        lifetime: granted.lifetime,
        has_scope: granted.has_scope,
    })
}

/// Present the refresh token under the client, for a new access token.
///
/// The reply's scope is not read: the sign-in already checked it, and a refresh that states none
/// changes nothing about that.
pub(super) fn refresh(
    agent: &ureq::Agent,
    hosts: &Hosts,
    client: &Client,
    refresh_token: &Secret,
) -> Result<Renewed, Refused> {
    let mut fields = under(client, vec![("grant_type", "refresh_token")]);
    fields.push(("refresh_token", refresh_token.expose()));
    let body = Secret::new(form(&fields));
    let mut response = send(agent, &hosts.token, &body, None).map_err(Refused::Failed)?;
    // The one code RFC 6749 gives for it: the sign-in ends for no other.
    if ends_the_sign_in(&mut response, &[INVALID_GRANT]) {
        return Err(Refused::Ended);
    }
    let granted = granted(response).map_err(Refused::Failed)?;
    Ok(Renewed {
        access: granted.access,
        refresh: granted.refresh,
        lifetime: granted.lifetime,
    })
}

/// The tokens of a reply, or the class of its status where it is not a success.
fn granted(mut response: ureq::http::Response<ureq::Body>) -> Result<Tokens, Class> {
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(class_of(status));
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT)
        .read_to_string()
        .map_err(|_| Class::Incomplete)?;
    // Held in a buffer that clears itself: the text of a good reply is both tokens.
    let text = Secret::new(text);
    parse(text.expose())
}

/// The tokens of a reply, or `Incomplete` where it is not the shape the exchange records.
fn parse(text: &str) -> Result<Tokens, Class> {
    let document = Document::of(serde_json::from_str(text).map_err(|_| Class::Incomplete)?);
    let value = document.read();

    let token = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|token| !token.is_empty())
            .map(Secret::new)
            .ok_or(Class::Incomplete)
    };
    let access = token("access_token")?;
    // Absent or null is no new refresh token. One that is present must be a usable one.
    let refresh = match value.get("refresh_token") {
        None | Some(serde_json::Value::Null) => None,
        Some(_) => Some(token("refresh_token")?),
    };
    // A lifetime that is present must be a count of seconds, and is held between the shortest and the
    // longest an access token is taken to last.
    let seconds = match value.get("expires_in") {
        None | Some(serde_json::Value::Null) => DEFAULT_LIFETIME,
        Some(stated) => stated.as_u64().ok_or(Class::Incomplete)?,
    };
    let has_scope = value
        .get("scope")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|granted| granted.split_whitespace().any(|scope| scope == SCOPE));
    Ok(Tokens {
        access,
        refresh,
        lifetime: Lifetime::For(seconds.clamp(SHORTEST_TOKEN_LIFETIME, LONGEST_TOKEN_LIFETIME)),
        has_scope,
    })
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;

    fn reply(extra: &str) -> String {
        format!(
            "{{\"access_token\":\"an-access\",\"refresh_token\":\"a-refresh\",\
             \"scope\":\"https://www.googleapis.com/auth/cloud-platform\"{extra}}}"
        )
    }

    /// A reply is read for the two tokens, the lifetime and the scope, and nothing else is kept.
    #[test]
    fn a_reply_gives_the_tokens_the_lifetime_and_whether_the_scope_was_granted() {
        let tokens =
            parse(&reply(",\"expires_in\":1800,\"id_token\":\"not-kept\"")).expect("a reply");

        assert_eq!(tokens.access.expose(), "an-access");
        assert_eq!(
            tokens.refresh.as_ref().expect("a refresh token").expose(),
            "a-refresh"
        );
        assert_eq!(tokens.lifetime, Lifetime::For(1800));
        assert!(tokens.has_scope);
    }

    /// The scope is read as a list of words. A scope that holds the word as part of another, or
    /// names a narrower scope only, or is absent, does not grant it.
    #[test]
    fn the_scope_is_granted_only_where_the_reply_lists_it_as_a_word() {
        let with = |scope: &str| {
            parse(&format!(
                "{{\"access_token\":\"a\",\"refresh_token\":\"r\",\"scope\":\"{scope}\"}}"
            ))
            .expect("a reply")
            .has_scope
        };

        assert!(with(
            "openid  https://www.googleapis.com/auth/cloud-platform email"
        ));
        assert!(!with("openid email"));
        assert!(!with(
            "https://www.googleapis.com/auth/cloud-platform.read-only"
        ));
        assert!(!with("xhttps://www.googleapis.com/auth/cloud-platform"));
        assert!(
            !parse("{\"access_token\":\"a\",\"refresh_token\":\"r\"}")
                .expect("a reply")
                .has_scope
        );
    }

    /// A reply with no refresh token is read as one with none, and a null is the same. One that is
    /// present and unusable is not a reply the exchange records.
    #[test]
    fn a_reply_may_hold_no_refresh_token_and_one_that_is_present_must_be_usable() {
        for text in [
            "{\"access_token\":\"a\"}",
            "{\"access_token\":\"a\",\"refresh_token\":null}",
        ] {
            assert!(parse(text).expect("a reply").refresh.is_none(), "{text}");
        }
        for text in [
            "{\"access_token\":\"a\",\"refresh_token\":\"\"}",
            "{\"access_token\":\"a\",\"refresh_token\":1}",
        ] {
            assert!(matches!(parse(text), Err(Class::Incomplete)), "{text}");
        }
    }

    /// A lifetime outside the two distances is held to them, and one that is not a count of seconds
    /// is refused. A reply that stated 1 would have the token replaced on every ask, and one that
    /// stated the largest count would have it never replaced.
    #[test]
    fn a_lifetime_is_held_between_five_minutes_and_a_day_and_must_be_a_count() {
        for (extra, seconds) in [
            ("", 3600),
            (",\"expires_in\":null", 3600),
            (",\"expires_in\":3599", 3599),
            (",\"expires_in\":1", 300),
            (",\"expires_in\":0", 300),
            (",\"expires_in\":18446744073709551615", 86_400),
        ] {
            let tokens = parse(&reply(extra)).expect("a reply");
            assert_eq!(tokens.lifetime, Lifetime::For(seconds), "{extra}");
        }
        for extra in [
            ",\"expires_in\":\"soon\"",
            ",\"expires_in\":-5",
            ",\"expires_in\":1.5",
        ] {
            assert!(
                matches!(parse(&reply(extra)), Err(Class::Incomplete)),
                "{extra}"
            );
        }
    }

    /// A reply without an access token, with an empty one, or that is not JSON is incomplete.
    #[test]
    fn a_reply_that_is_not_the_recorded_shape_is_incomplete() {
        for text in [
            "",
            "not json",
            "[]",
            "{}",
            "{\"refresh_token\":\"r\"}",
            "{\"access_token\":\"\"}",
            "{\"access_token\":1}",
        ] {
            assert!(matches!(parse(text), Err(Class::Incomplete)), "{text}");
        }
    }
}
