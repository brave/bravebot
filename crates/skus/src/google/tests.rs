//! The sign-in from the first request to the file, against a server a test runs in place of Google.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory that is not there to be removed is not a fault, and a setup that fails fails the test where it is next used"
)]

use super::*;
use crate::Secret;
use crate::oauth::stand_in::{Reply, named, parameters, serve, visit};
use sha2::{Digest, Sha256};
use std::time::Duration;

const ID: &str = "test-client.apps.googleusercontent.com";
const SECRET: &str = "a-test-client-secret";

fn client(secret: Option<&str>) -> Client {
    Client::new(ID, secret).expect("a client")
}

fn transport() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let directory = crate::testutil::scratch_dir(&format!("bravebot-google-flow-{name}"));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory.join("google-account.json")
}

const PAGES: Pages<'static> = Pages {
    done: "Return to the program.",
    not_found: "Nothing here.",
};

fn brief() -> Limits {
    Limits {
        callback: Duration::from_secs(30),
    }
}

/// A grant of the scope asked for, with a refresh token.
fn granted() -> String {
    serde_json::json!({
        "access_token": "an-access",
        "refresh_token": "a-refresh",
        "expires_in": 1800,
        "scope": "https://www.googleapis.com/auth/cloud-platform",
        "id_token": "not-kept",
    })
    .to_string()
}

#[derive(Clone, Copy)]
enum Returns<'a> {
    /// The callback the server would send, with this query after the `state`.
    With(&'a str),
    /// The state the person's browser returns with is not the one asked for.
    WrongState,
    /// Nothing: the person never finishes.
    Nothing,
}

type Outcome = (
    Result<SignedIn, SignInError>,
    Option<(String, u16)>,
    Vec<crate::oauth::stand_in::Received>,
);

fn signed_in(
    path: &std::path::Path,
    client: &Client,
    replies: Vec<Reply>,
    returns: Returns<'_>,
    limits: &Limits,
) -> Outcome {
    signed_in_by(encoding::clock, path, client, replies, returns, limits)
}

fn signed_in_by(
    clock: impl Fn() -> Option<u64>,
    path: &std::path::Path,
    client: &Client,
    replies: Vec<Reply>,
    returns: Returns<'_>,
    limits: &Limits,
) -> Outcome {
    let server = serve(replies);
    let mut announced = None;
    let result = run(
        &Hosts::at(&server.base),
        client,
        transport(),
        limits,
        &PAGES,
        path,
        clock,
        &AtomicBool::new(false),
        |announcement| {
            announced = Some((announcement.url.to_string(), announcement.port));
            let state = named(&parameters(announcement.url), "state").to_string();
            let target = match returns {
                Returns::With(query) => Some(format!("/auth/callback?state={state}&{query}")),
                Returns::WrongState => Some("/auth/callback?state=another&code=the-code".into()),
                Returns::Nothing => None,
            };
            if let Some(target) = target {
                let port = announcement.port;
                std::thread::spawn(move || visit(port, &target));
            }
        },
    );
    (result, announced, server.finish())
}

/// A first sign-in, from the first request to the file: the person is sent to the authorization
/// page under their client, the browser returns with a code, the code is exchanged under that client
/// and its secret with the verifier whose hash the URL carried, and the tokens, the expiry and the
/// client are stored. G-2, G-3, G-4, G-5, G-6.
#[test]
fn a_sign_in_exchanges_the_code_under_the_persons_client_and_stores_the_account() {
    let path = scratch("first");

    let (result, announced, asked) = signed_in(
        &path,
        &client(Some(SECRET)),
        vec![Reply::json(200, &granted())],
        Returns::With("code=the-code"),
        &brief(),
    );

    let signed = result.expect("a sign-in");
    let (url, port) = announced.expect("an announcement");
    let found = parameters(&url);
    assert_eq!(named(&found, "client_id"), ID);

    assert_eq!(asked.len(), 1, "{asked:?}");
    let request = &asked[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/token")
    );
    assert_eq!(
        request.header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(request.header("authorization"), None);
    let form = request.form();
    let names: Vec<&str> = form.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "grant_type",
            "client_id",
            "client_secret",
            "code",
            "code_verifier",
            "redirect_uri"
        ]
    );
    assert_eq!(named(&form, "grant_type"), "authorization_code");
    assert_eq!(named(&form, "client_id"), ID);
    assert_eq!(named(&form, "client_secret"), SECRET);
    assert_eq!(named(&form, "code"), "the-code");
    assert_eq!(
        named(&form, "redirect_uri"),
        format!("http://127.0.0.1:{port}/auth/callback")
    );
    assert_eq!(
        encoding::base64url(&Sha256::digest(named(&form, "code_verifier").as_bytes())),
        named(&found, "code_challenge")
    );

    let stored = account::load_at(&path)
        .expect("a read")
        .expect("an account");
    assert_eq!(stored.access_token.expose(), "an-access");
    assert_eq!(stored.refresh_token.expose(), "a-refresh");
    assert_eq!(stored.client_id, ID);
    assert_eq!(
        stored.client_secret.as_ref().map(Secret::expose),
        Some(SECRET)
    );
    let now = encoding::now();
    assert!(
        (now + 1790..=now + 1810).contains(&stored.expires_at),
        "{} against {now}",
        stored.expires_at
    );
    assert_eq!(signed.expires, encoding::utc(stored.expires_at));
    assert_eq!(signed.stored_in, path);
}

/// A client with no secret sends none and stores none.
#[test]
fn a_client_with_no_secret_sends_none_and_stores_none() {
    let path = scratch("public");

    let (result, _, asked) = signed_in(
        &path,
        &client(None),
        vec![Reply::json(200, &granted())],
        Returns::With("code=the-code"),
        &brief(),
    );

    result.expect("a sign-in");
    let form = asked[0].form();
    assert!(form.iter().all(|(name, _)| name != "client_secret"));
    assert!(
        account::load_at(&path)
            .expect("a read")
            .expect("an account")
            .client_secret
            .is_none()
    );
}

/// The refresh a stored sign-in makes presents the client the sign-in was made under, which the
/// file kept. The sign-in is the real one and the renewer is the shipped one.
#[test]
fn the_renewer_presents_the_client_the_sign_in_stored() {
    let path = scratch("renew");
    let (result, ..) = signed_in(
        &path,
        &client(Some(SECRET)),
        vec![Reply::json(
            200,
            &granted().replace("\"expires_in\":1800", "\"expires_in\":300"),
        )],
        Returns::With("code=the-code"),
        &brief(),
    );
    result.expect("a sign-in");
    // The stored token expires in 300 seconds, so it is within the minute that a renewal is made
    // for only after the clock moves; rewrite the expiry to be past.
    let mut stored = account::load_at(&path)
        .expect("a read")
        .expect("an account");
    stored.expires_at = 1;
    account::save_at(&path, &stored).expect("a write");
    let server = serve(vec![Reply::json(
        200,
        "{\"access_token\":\"renewed\",\"expires_in\":3600}",
    )]);

    let access = Renewer::at(Hosts::at(&server.base), transport(), path.clone())
        .access_token()
        .expect("a token");
    let asked = server.finish();

    assert_eq!(access.token.expose(), "renewed");
    let form = asked[0].form();
    assert_eq!(named(&form, "client_id"), ID);
    assert_eq!(named(&form, "client_secret"), SECRET);
    assert_eq!(named(&form, "refresh_token"), "a-refresh");
}

/// A callback that does not carry the state asked for is not the callback, so the sign-in goes on
/// waiting and stops at its limit, asking nothing of the token endpoint and storing nothing.
#[test]
fn a_callback_with_another_state_is_not_the_callback() {
    let path = scratch("state");

    let (result, _, asked) = signed_in(
        &path,
        &client(None),
        vec![],
        Returns::WrongState,
        &Limits {
            callback: Duration::from_millis(600),
        },
    );

    assert!(matches!(result, Err(SignInError::TimedOut)), "{result:?}");
    assert!(asked.is_empty());
    assert!(!path.exists());
}

/// A browser that never comes back ends the sign-in at the limit with nothing stored.
#[test]
fn a_browser_that_never_returns_times_out() {
    let path = scratch("timeout");

    let (result, announced, asked) = signed_in(
        &path,
        &client(None),
        vec![],
        Returns::Nothing,
        &Limits {
            callback: Duration::from_millis(300),
        },
    );

    assert!(matches!(result, Err(SignInError::TimedOut)), "{result:?}");
    assert!(announced.is_some());
    assert!(asked.is_empty());
    assert!(!path.exists());
}

/// A callback with the state and no code is the end of the sign-in.
#[test]
fn a_callback_without_a_code_ends_the_sign_in() {
    let path = scratch("nocode");

    let (result, _, asked) = signed_in(
        &path,
        &client(None),
        vec![],
        Returns::With("error=access_denied"),
        &brief(),
    );

    assert!(matches!(result, Err(SignInError::NoCode)), "{result:?}");
    assert!(asked.is_empty());
    assert!(!path.exists());
}

/// A grant that lacks the scope asked for, or holds no refresh token, is not stored, and a reply
/// that is refused is told by its class. Nothing the server wrote is in the error.
#[test]
fn a_grant_that_cannot_be_used_is_not_stored_and_names_its_step() {
    let no_scope = serde_json::json!({
        "access_token": "a", "refresh_token": "r", "expires_in": 3600, "scope": "openid email"
    })
    .to_string();
    let no_refresh = serde_json::json!({
        "access_token": "a", "expires_in": 3600,
        "scope": "https://www.googleapis.com/auth/cloud-platform"
    })
    .to_string();
    for (reply, expected) in [
        (Reply::json(200, &no_scope), "scope not granted"),
        (Reply::json(200, &no_refresh), "no refresh token"),
        (
            Reply::json(
                400,
                "{\"error\":\"invalid_client\",\"error_description\":\"leak\"}",
            ),
            "exchange refused",
        ),
        (Reply::json(503, "{}"), "exchange unavailable"),
        (Reply::json(200, "{}"), "exchange incomplete"),
    ] {
        let path = scratch("unusable");

        let (result, _, _) = signed_in(
            &path,
            &client(None),
            vec![reply],
            Returns::With("code=the-code"),
            &brief(),
        );

        let failure = result.expect_err(expected);
        assert_eq!(failure.to_string(), expected);
        assert!(!format!("{failure:?}").contains("leak"));
        assert!(!path.exists(), "{expected}: a sign-in was stored");
    }
}

/// A redirect in answer to the code exchange is a failure and is not followed: it would carry the
/// code, the verifier and the client secret to a host nobody compiled in.
#[test]
fn a_redirect_in_answer_to_the_exchange_is_not_followed() {
    let path = scratch("redirect");
    let elsewhere = serve(vec![]);

    let (result, _, asked) = signed_in(
        &path,
        &client(Some(SECRET)),
        vec![Reply::redirect(&format!("{}/token", elsewhere.base))],
        Returns::With("code=the-code"),
        &brief(),
    );

    assert!(
        matches!(result, Err(SignInError::Exchange(Class::Refused))),
        "{result:?}"
    );
    assert_eq!(asked.len(), 1);
    assert!(elsewhere.finish().is_empty());
    assert!(!path.exists());
}

/// A clock set before 1970 ends the sign-in before anything is opened, and again where the reply
/// arrives, with nothing stored.
#[test]
fn a_clock_that_reads_no_time_ends_the_sign_in_with_nothing_stored() {
    let path = scratch("clock");
    let (result, announced, _) = signed_in_by(
        || None,
        &path,
        &client(None),
        vec![],
        Returns::Nothing,
        &brief(),
    );
    assert!(matches!(result, Err(SignInError::Clock)), "{result:?}");
    assert!(announced.is_none());

    let reads = std::sync::atomic::AtomicUsize::new(0);
    let (result, _, _) = signed_in_by(
        || (reads.fetch_add(1, Ordering::SeqCst) == 0).then(encoding::now),
        &path,
        &client(None),
        vec![Reply::json(200, &granted())],
        Returns::With("code=the-code"),
        &brief(),
    );
    assert!(matches!(result, Err(SignInError::Clock)), "{result:?}");
    assert!(!path.exists());
}

/// A stop set before the tokens are stored ends the sign-in with nothing stored.
#[test]
fn a_stop_ends_the_sign_in_with_nothing_stored() {
    let path = scratch("stop");
    let server = serve(vec![]);
    let stop = AtomicBool::new(true);

    let result = run(
        &Hosts::at(&server.base),
        &client(None),
        transport(),
        &brief(),
        &PAGES,
        &path,
        encoding::clock,
        &stop,
        |_| {},
    );

    assert!(matches!(result, Err(SignInError::Cancelled)), "{result:?}");
    assert!(server.finish().is_empty());
    assert!(!path.exists());
}

/// The constants of the kind: the destinations, the scope, and the lifetime bounds. Compiled in, and
/// the program holds no client of Google's own.
#[test]
fn the_compiled_in_destinations_scope_and_bounds_are_the_stated_ones() {
    let hosts = Hosts::compiled_in();
    assert_eq!(
        hosts.authorize,
        "https://accounts.google.com/o/oauth2/v2/auth"
    );
    assert_eq!(hosts.token, "https://oauth2.googleapis.com/token");
    assert_eq!(SCOPE, "https://www.googleapis.com/auth/cloud-platform");
    assert_eq!(
        (SHORTEST_TOKEN_LIFETIME, LONGEST_TOKEN_LIFETIME),
        (300, 86_400)
    );
}
