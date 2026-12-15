//! The requests to the token endpoint of an MCP server: the code exchange, which presents the
//! authorization code and the PKCE verifier, and the refresh, which presents the refresh token.
//!
//! The reply is bytes this program did not write. What is taken from it is two tokens that are never
//! read and a number of seconds. The one field of an error body that is read is the code, compared
//! with `invalid_grant`. The rest of the body, including every error text, is dropped in this module.

use super::{Account, Client};
use crate::Secret;
use crate::oauth::{
    Class, INVALID_GRANT, Lifetime, REPLY_LIMIT, Refused, Renewed, class_of, ends_the_sign_in,
    form, send,
};
use crate::secret::Document;

/// An access token's life when the reply states none.
const DEFAULT_LIFETIME: u64 = 3600;

/// The fewest seconds an access token is taken to last, whatever the reply says. A reply that stated
/// 1 would have the token replaced on every ask, and a refresh token presented on each.
const SHORTEST_LIFETIME: u64 = 300;

/// The most seconds an access token is taken to last, whatever the reply says. A reply that stated
/// 18446744073709551615 would have a token never replaced by the clock.
const LONGEST_LIFETIME: u64 = 86_400;

/// What the token endpoint granted.
///
/// No equality, which the tokens do not have: see [`Secret`].
pub(super) struct Tokens {
    pub(super) access: Secret,
    /// The refresh token, where the reply holds one.
    pub(super) refresh: Option<Secret>,
    pub(super) lifetime: Lifetime,
}

/// The fields of a request under `client`: its id, and its secret where it has one.
fn under<'a>(
    client_id: &'a str,
    client_secret: Option<&'a Secret>,
    mut fields: Vec<(&'a str, &'a str)>,
) -> Vec<(&'a str, &'a str)> {
    fields.push(("client_id", client_id));
    if let Some(secret) = client_secret {
        fields.push(("client_secret", secret.expose()));
    }
    fields
}

/// Present the code and the verifier under the client, for tokens.
pub(super) fn exchange(
    agent: &ureq::Agent,
    token_endpoint: &str,
    client: &Client,
    code: &Secret,
    verifier: &Secret,
    redirect_uri: &str,
) -> Result<Tokens, Class> {
    let mut fields = under(
        client.id(),
        client.secret(),
        vec![("grant_type", "authorization_code")],
    );
    fields.push(("code", code.expose()));
    fields.push(("code_verifier", verifier.expose()));
    fields.push(("redirect_uri", redirect_uri));
    // The body is every secret of the exchange, so it is a buffer that clears itself.
    let body = Secret::new(form(&fields));
    granted(send(agent, token_endpoint, &body, None)?)
}

/// Present the refresh token of `account` under its client, to the endpoint it was made through.
pub(super) fn refresh(agent: &ureq::Agent, account: &Account) -> Result<Renewed, Refused> {
    let mut fields = under(
        &account.client_id,
        account.client_secret.as_ref(),
        vec![("grant_type", "refresh_token")],
    );
    fields.push(("refresh_token", account.refresh_token.expose()));
    let body = Secret::new(form(&fields));
    let mut response =
        send(agent, &account.token_endpoint, &body, None).map_err(Refused::Failed)?;
    // The one code RFC 6749 gives for it: the sign-in ends for no other.
    if ends_the_sign_in(&mut response, &[INVALID_GRANT]) {
        return Err(Refused::Ended);
    }
    let tokens = granted(response).map_err(Refused::Failed)?;
    Ok(Renewed {
        access: tokens.access,
        refresh: tokens.refresh,
        lifetime: tokens.lifetime,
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
    Ok(Tokens {
        access,
        refresh,
        lifetime: Lifetime::For(seconds.clamp(SHORTEST_LIFETIME, LONGEST_LIFETIME)),
    })
}
