//! The sign-in to a remote server that asks for OAuth: finding where the server says its
//! authorization server is, finding the endpoints that server says it has, and the source of the
//! access token a request carries ([SERVERS-30](../../../docs/specs/mcp-servers.md#SERVERS-30)).
//!
//! # What is untrusted here
//!
//! Everything a metadata document says. The server a person declared wrote the first, and the
//! authorization server that one names wrote the second, so an address in either is bytes somebody
//! else chose. This module is not the driver. It reads those bytes only to take out printable
//! `https` addresses, and hands them to the command a person typed, which shows them and goes on
//! only on a `y`. Nothing here decides what a turn does, nothing here is reached from a turn, and
//! no address is fetched before the person agreed to the host that names it, except the metadata
//! of the server the person declared.
//!
//! Every request goes through the egress gate like any other, with no credential and with a
//! redirect answered with its status and followed nowhere.
//!
//! # The token
//!
//! A request to the declared server carries an access token a [`Bearer`] hands out. The trait is
//! here so this crate holds no sign-in code: `bravebot-agent` gives it the renewer of
//! `bravebot-skus`. The token is a [`Secret`], so a print of it is a redaction.

use bravebot_config::Secret;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::RecordingSink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_net::{Egress, EgressError, Purpose, Request};
use serde_json::Value;

/// The most a metadata document may be before it is refused, so a body somebody sent cannot fill
/// memory.
const MOST_BYTES: usize = 256 * 1024;

/// The longest address that is taken: a longer one is not what a server publishes.
const MOST_ADDRESS: usize = 2048;

/// The most authorization servers that are offered to a person.
const MOST_SERVERS: usize = 4;

/// Why an access token could not be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsigned {
    /// Nothing is stored, or the server ended the sign-in. A person signs in again.
    SignInNeeded,
    /// A renewal failed in another way, which ends nothing.
    Unavailable,
}

/// Where an access token comes from.
pub trait Bearer: Send + std::fmt::Debug {
    /// The access token to send, replaced first where it is about to expire.
    fn token(&mut self) -> Result<Secret, Unsigned>;
    /// A token other than `refused`, which the server turned away before its expiry. Asked at most
    /// once for a request.
    fn replace(&mut self, refused: &Secret) -> Result<Secret, Unsigned>;
}

/// Why metadata could not be had. None holds text a server wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    /// The gate refused the request.
    Denied,
    /// The server answered with a status that is not a success, a redirect included.
    Status,
    /// The request did not complete.
    Transport,
    /// The reply was not a document of the shape the metadata has, or named nothing usable.
    Unusable,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Denied => "denied",
            Self::Status => "status",
            Self::Transport => "transport",
            Self::Unusable => "unusable",
        })
    }
}

impl std::error::Error for Failed {}

/// The endpoints an authorization server says it has. Each is a printable `https` address, or
/// `http` where it names a loopback address a test runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
}

/// The address of the protected-resource metadata of the server at `url` (RFC 9728): the path of
/// the server after the well-known name. `None` where `url` has no host.
pub fn resource_metadata_url(url: &str) -> Option<String> {
    well_known(url, "oauth-protected-resource")
}

/// The address of the authorization-server metadata of `issuer` (RFC 8414).
pub fn issuer_metadata_url(issuer: &str) -> Option<String> {
    well_known(issuer, "oauth-authorization-server")
}

/// `url` with the well-known `name` put between its authority and its path.
#[expect(
    clippy::string_slice,
    reason = "the cuts are at the position of an ASCII `/` found in the same string"
)]
fn well_known(url: &str, name: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], rest[at..].trim_end_matches('/')),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{authority}/.well-known/{name}{path}"))
}

/// The authorization servers the server at `url` says it has, as addresses to show a person.
///
/// Asked of the declared server's own host and no other. At most [`MOST_SERVERS`], each printable.
pub fn authorization_servers(url: &str) -> Result<Vec<String>, Failed> {
    let metadata = resource_metadata_url(url).ok_or(Failed::Unusable)?;
    let document = get(&metadata)?;
    let listed = document
        .get("authorization_servers")
        .and_then(Value::as_array)
        .ok_or(Failed::Unusable)?;
    let servers: Vec<String> = listed
        .iter()
        .filter_map(Value::as_str)
        .filter(|address| address_to_show(address))
        .take(MOST_SERVERS)
        .map(str::to_string)
        .collect();
    if servers.is_empty() {
        return Err(Failed::Unusable);
    }
    Ok(servers)
}

/// The endpoints the authorization server at `issuer` says it has. `issuer` is one a person agreed
/// to. The document has to name the same issuer, as RFC 8414 requires, so a server cannot answer
/// with the endpoints of another.
pub fn endpoints(issuer: &str) -> Result<Endpoints, Failed> {
    let metadata = issuer_metadata_url(issuer).ok_or(Failed::Unusable)?;
    let document = match get(&metadata) {
        Ok(document) => document,
        // A server that publishes the OpenID Connect document and not the OAuth one.
        Err(Failed::Status | Failed::Unusable) => get(&format!(
            "{}/.well-known/openid-configuration",
            issuer.trim_end_matches('/')
        ))?,
        Err(other) => return Err(other),
    };
    let text = |name: &str| {
        document
            .get(name)
            .and_then(Value::as_str)
            .filter(|address| address_to_show(address))
            .map(str::to_string)
    };
    let (Some(named), Some(authorize), Some(token)) = (
        text("issuer"),
        text("authorization_endpoint"),
        text("token_endpoint"),
    ) else {
        return Err(Failed::Unusable);
    };
    if named.trim_end_matches('/') != issuer.trim_end_matches('/') {
        return Err(Failed::Unusable);
    }
    Ok(Endpoints {
        issuer: named,
        authorize,
        token,
    })
}

/// Whether `address` is shown to a person as written: not long, made of printable ASCII with no
/// space, so that a document cannot put a control sequence on a terminal, and `https`, or `http` to
/// this machine, which is where a test runs a server.
///
/// The host is read with [`bravebot_core::url::host_of`] before it is compared
/// ([CMP-001](../../../docs/best-practices/comparisons.md#CMP-001)). `bravebot_skus::mcp_oauth::is_endpoint`
/// makes the same decision on the token endpoint when a sign-in is made and read, and cannot call
/// this, since the two crates do not depend on each other and `bravebot-skus` depends on none.
pub fn address_to_show(address: &str) -> bool {
    if address.len() > MOST_ADDRESS || !address.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    let Some((scheme, rest)) = address.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    match scheme {
        "https" => true,
        "http" => matches!(
            bravebot_core::url::host_of(address).as_deref(),
            Some("127.0.0.1" | "localhost" | "::1")
        ),
        _ => false,
    }
}

/// A `GET` of `address` through the egress gate, with no credential, and its body as JSON.
fn get(address: &str) -> Result<Value, Failed> {
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("oauth metadata", address);
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::WebFetch]),
        &mut sink,
    )
    .map_err(|_| Failed::Denied)?;
    let request = Request::get(address)
        .for_purpose(Purpose::McpSignIn)
        .header("accept", "application/json")
        .reply_within(std::time::Duration::from_secs(30))
        .refusing_redirects();
    // Untrusted-public: a server's metadata is third-party content.
    let response = Egress::new()
        .fetch(
            &mut policy,
            request,
            bravebot_core::label::Label::untrusted_public(),
        )
        .map_err(|error| match error {
            EgressError::Denied(_) => Failed::Denied,
            EgressError::Status { .. } => Failed::Status,
            _ => Failed::Transport,
        })?;
    let label = response.body.label();
    let (bytes, _) = policy
        .decode_transport("oauth metadata", label)
        .decode(response.body);
    if bytes.len() > MOST_BYTES {
        return Err(Failed::Unusable);
    }
    serde_json::from_slice::<Value>(&bytes).map_err(|_| Failed::Unusable)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 9728 puts the well-known name between the authority and the path, and RFC 8414 does the
    /// same for an issuer. A name put after the path would ask a host for a document that is not
    /// published there.
    #[test]
    fn the_well_known_name_goes_between_the_authority_and_the_path() {
        assert_eq!(
            resource_metadata_url("https://gmailmcp.googleapis.com/mcp/v1").as_deref(),
            Some("https://gmailmcp.googleapis.com/.well-known/oauth-protected-resource/mcp/v1")
        );
        assert_eq!(
            resource_metadata_url("https://mcp.example").as_deref(),
            Some("https://mcp.example/.well-known/oauth-protected-resource")
        );
        assert_eq!(
            resource_metadata_url("https://mcp.example:8443/a/?q=1#f").as_deref(),
            Some("https://mcp.example:8443/.well-known/oauth-protected-resource/a")
        );
        assert_eq!(
            issuer_metadata_url("https://accounts.google.com/").as_deref(),
            Some("https://accounts.google.com/.well-known/oauth-authorization-server")
        );
        assert_eq!(resource_metadata_url("not a url"), None);
        assert_eq!(resource_metadata_url("https:///x"), None);
    }

    /// An address is shown only where it is one printable word of the kinds a token may go to.
    #[test]
    fn an_address_is_shown_only_where_it_is_https_or_this_machine_and_printable() {
        for shown in [
            "https://accounts.google.com/",
            "https://auth.example:8443/token?a=b",
            "http://127.0.0.1:9/token",
            "http://localhost/token",
            "http://LocalHost:9/token",
            "http://[::1]:9/token",
        ] {
            assert!(address_to_show(shown), "{shown}");
        }
        for hidden in [
            "",
            "http://auth.example/token",
            "http://[::2]:9/token",
            "http://localhost.example/token",
            "https://u:p@auth.example/",
            "https://auth.example/\u{1b}[2J",
            "https://auth.example/a b",
            "https://auth.example/\n",
            "javascript:alert(1)",
            "https://",
        ] {
            assert!(!address_to_show(hidden), "{hidden:?}");
        }
        assert!(!address_to_show(&format!(
            "https://a.example/{}",
            "x".repeat(MOST_ADDRESS)
        )));
    }
}
