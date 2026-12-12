//! The MCP sign-in from the first request to the file, against a server a test runs in place of the
//! authorization server the person was shown.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory that is not there to be removed is not a fault, and a setup that fails fails the test where it is next used"
)]
#![expect(clippy::string_slice, reason = "the slice is of a fixed ASCII digest")]

use super::*;
use crate::oauth::stand_in::{Reply, named, parameters, serve, visit};
use sha2::{Digest, Sha256};
use std::time::Duration;

const ID: &str = "mcp-client.apps.example";
const SECRET: &str = "a-test-client-secret";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const READ: &str = "https://mail.example/auth/mail.readonly";
const LABELS: &str = "https://mail.example/auth/mail.labels";

fn client(secret: Option<&str>) -> Client {
    Client::new(ID, secret).expect("a client")
}

fn transport() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let directory = crate::testutil::scratch_dir(&format!("bravebot-mcp-oauth-{name}"));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory.join("mail.sign-in.json")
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

fn endpoints(base: &str) -> Endpoints {
    Endpoints {
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
    }
}

fn granted() -> String {
    serde_json::json!({
        "access_token": "an-access",
        "refresh_token": "a-refresh",
        "expires_in": 1800,
        "scope": "ignored",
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
    scopes: &[String],
    replies: Vec<Reply>,
    returns: Returns<'_>,
    limits: &Limits,
) -> Outcome {
    let server = serve(replies);
    let mut announced = None;
    let target = Target {
        alias: "mail",
        digest: DIGEST,
        scopes,
    };
    let result = run(
        &endpoints(&server.base),
        client,
        &target,
        transport(),
        limits,
        &PAGES,
        path,
        encoding::clock,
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

fn stored(path: &std::path::Path) -> Option<Account> {
    account::load_at(path).expect("a readable file")
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_string()).collect()
}

/// A first sign-in, from the first request to the file: the browser is sent to the authorization
/// endpoint the person was shown, under their client and with the scopes the declaration names and
/// no other; the code is exchanged at the token endpoint they were shown, under that client and its
/// secret, with the verifier whose hash the URL carried; and the tokens, the expiry, the client and
/// the token endpoint are stored.
///
/// The regressions it rejects: a request that adds a scope of its own, such as `openid`, which the
/// declaration never named; a verifier that is not the one the challenge was made from; and a store
/// that leaves out the endpoint, which a renewal would then have to find again from bytes a server
/// wrote.
#[test]
fn a_sign_in_exchanges_the_code_at_the_endpoint_shown_and_stores_the_account_with_it() {
    let path = scratch("first");
    let scopes = words(&[READ, LABELS]);

    let (result, announced, asked) = signed_in(
        &path,
        &client(Some(SECRET)),
        &scopes,
        vec![Reply::json(200, &granted())],
        Returns::With("code=the-code"),
        &brief(),
    );

    let signed = result.expect("a sign-in");
    let (url, port) = announced.expect("an announcement");
    assert!(url.contains("/authorize?"), "{url}");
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
    assert_eq!(named(&found, "client_id"), ID);
    assert_eq!(named(&found, "scope"), format!("{READ} {LABELS}"));
    assert_eq!(named(&found, "code_challenge_method"), "S256");
    assert_eq!(
        named(&found, "redirect_uri"),
        format!("http://127.0.0.1:{port}/auth/callback")
    );

    assert_eq!(asked.len(), 1, "{asked:?}");
    let request = &asked[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/token")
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
    assert_eq!(named(&form, "client_secret"), SECRET);
    assert_eq!(named(&form, "code"), "the-code");
    assert_eq!(
        crate::oauth::encoding::base64url(&Sha256::digest(
            named(&form, "code_verifier").as_bytes()
        )),
        named(&found, "code_challenge")
    );

    let account = stored(&path).expect("an account");
    assert_eq!(account.access_token.expose(), "an-access");
    assert_eq!(account.refresh_token.expose(), "a-refresh");
    assert_eq!(account.client_id, ID);
    assert_eq!(
        account.client_secret.as_ref().map(Secret::expose),
        Some(SECRET)
    );
    assert!(
        account.token_endpoint.ends_with("/token")
            && account.token_endpoint.starts_with("http://127.0.0.1:"),
        "{}",
        account.token_endpoint
    );
    let now = encoding::now();
    assert!(
        (now + 1790..=now + 1810).contains(&account.expires_at),
        "{} against {now}",
        account.expires_at
    );
    assert_eq!(signed.expires, encoding::utc(account.expires_at));
    assert_eq!(signed.stored_in, path);
}

/// A declaration that names no scope asks for none, and a client with no secret presents none. A
/// request that sent an empty `scope=` or a `client_secret=` with nothing in it would be refused by
/// a server that checks either.
#[test]
fn no_scope_and_no_secret_are_asked_for_or_sent() {
    let path = scratch("bare");

    let (result, announced, asked) = signed_in(
        &path,
        &client(None),
        &[],
        vec![Reply::json(200, &granted())],
        Returns::With("code=the-code"),
        &brief(),
    );

    result.expect("a sign-in");
    let found = parameters(&announced.expect("an announcement").0);
    assert!(found.iter().all(|(name, _)| name != "scope"), "{found:?}");
    let form = asked[0].form();
    assert!(
        form.iter().all(|(name, _)| name != "client_secret"),
        "{form:?}"
    );
    assert!(stored(&path).expect("an account").client_secret.is_none());
}

/// An endpoint that is not `https`, or `http` to a loopback address, or that carries a credential,
/// a space or a control character, ends the sign-in before a listener is bound, an address is shown
/// or anything is sent. The regression it rejects: a flow that takes whatever address it is handed,
/// which sends a code, a verifier and a refresh token in the clear to a host on the network.
#[test]
fn an_endpoint_that_is_not_https_or_loopback_ends_the_sign_in_before_anything_is_opened() {
    let server = serve(vec![]);
    for (authorize, token) in [
        (
            "http://auth.example/authorize",
            "https://auth.example/token",
        ),
        (
            "https://auth.example/authorize",
            "http://auth.example/token",
        ),
        (
            "https://user:pw@auth.example/a",
            "https://auth.example/token",
        ),
        ("https://auth.example/a b", "https://auth.example/token"),
        ("javascript:alert(1)", "https://auth.example/token"),
        ("https://auth.example/a", "ftp://auth.example/token"),
        ("https://auth.example/a", "https://"),
        (
            "https://auth.example/a\u{1b}[2J",
            "https://auth.example/token",
        ),
        ("", ""),
    ] {
        let path = scratch("endpoint");
        let mut announced = false;
        let target = Target {
            alias: "mail",
            digest: DIGEST,
            scopes: &[],
        };

        let result = run(
            &Endpoints {
                authorize: authorize.to_string(),
                token: token.to_string(),
            },
            &client(None),
            &target,
            transport(),
            &brief(),
            &PAGES,
            &path,
            encoding::clock,
            &AtomicBool::new(false),
            |_| announced = true,
        );

        assert!(
            matches!(result, Err(SignInError::Endpoint)),
            "{authorize} {token}: {result:?}"
        );
        assert!(!announced, "{authorize} {token}: an address was shown");
        assert!(!path.exists(), "{authorize} {token}: an account was stored");
    }
    assert!(server.finish().is_empty());
}

/// Which addresses a token may be sent to is read from the text and nothing else: `https` anywhere,
/// and `http` only to the three spellings of this machine. `localhost.example` and a loopback name
/// as the end of a longer host are not this machine.
#[test]
fn is_endpoint_accepts_https_and_loopback_http_and_nothing_else() {
    for accepted in [
        "https://auth.example/o/authorize",
        "https://auth.example:8443/token?x=1",
        "http://127.0.0.1:4000/token",
        "http://localhost/token",
        "http://LocalHost:9/token",
        "http://[::1]:4000/token",
    ] {
        assert!(is_endpoint(accepted), "{accepted}");
    }
    for refused in [
        "",
        "auth.example/token",
        "http://auth.example/token",
        "http://127.0.0.1.example/token",
        "http://localhost.example/token",
        "http://notlocalhost/token",
        "http://[::2]:4000/token",
        "https://u@auth.example/token",
        "https:///token",
        "https://auth.example/to ken",
        "https://auth.example/tok\u{e9}n",
        "file:///etc/passwd",
    ] {
        assert!(!is_endpoint(refused), "{refused}");
    }
    assert!(!is_endpoint(&format!(
        "https://a.example/{}",
        "x".repeat(2048)
    )));
}

/// A redirect in answer to the exchange is a failure and is not followed. The request carries the
/// code and the verifier, and a followed redirect would send both to a host the person was never
/// shown.
#[test]
fn a_redirect_in_answer_to_the_exchange_is_not_followed() {
    let path = scratch("redirect");
    let elsewhere = serve(vec![Reply::json(200, "{}")]);

    let (result, _, asked) = signed_in(
        &path,
        &client(None),
        &[],
        vec![Reply::redirect(&format!("{}/token", elsewhere.base))],
        Returns::With("code=the-code"),
        &brief(),
    );

    let reached = elsewhere.finish();
    assert!(reached.is_empty(), "the redirect was followed: {reached:?}");
    assert_eq!(asked.len(), 1);
    assert!(
        matches!(result, Err(SignInError::Exchange(Class::Refused))),
        "{result:?}"
    );
    assert!(!path.exists());
}

/// A failed exchange stores nothing, is reported in the category of the status, and quotes nothing
/// the server said: its error text is a value it chose.
#[test]
fn a_failed_exchange_is_classed_by_its_status_and_quotes_nothing() {
    for (status, class) in [
        (400, Class::Refused),
        (403, Class::Refused),
        (429, Class::RateLimited),
        (503, Class::Unavailable),
    ] {
        let path = scratch("failed");
        let body = "{\"error\":\"invalid_grant\",\"error_description\":\"a-secret-detail\"}";

        let (result, _, _) = signed_in(
            &path,
            &client(None),
            &[],
            vec![Reply::json(status, body)],
            Returns::With("code=the-code"),
            &brief(),
        );

        let failure = result.expect_err("a failure");
        assert!(
            matches!(failure, SignInError::Exchange(found) if found == class),
            "{status}: {failure:?}"
        );
        for said in [failure.to_string(), format!("{failure:?}")] {
            for secret in ["a-secret-detail", "invalid_grant", "the-code"] {
                assert!(!said.contains(secret), "{status}: {said}");
            }
        }
        assert!(!path.exists(), "{status}: an account was stored");
    }
}

/// A grant with no refresh token stores nothing: it cannot be renewed, so a stored sign-in would
/// end with the access token within the hour and the person would not know why.
#[test]
fn a_grant_with_no_refresh_token_stores_nothing() {
    let path = scratch("no-refresh");

    let (result, _, _) = signed_in(
        &path,
        &client(None),
        &[],
        vec![Reply::json(
            200,
            "{\"access_token\":\"a\",\"expires_in\":60}",
        )],
        Returns::With("code=the-code"),
        &brief(),
    );

    assert!(
        matches!(result, Err(SignInError::NoRefreshToken)),
        "{result:?}"
    );
    assert!(!path.exists());
}

/// A callback with another `state`, or none that comes, ends nothing early and stores nothing. The
/// listener answers the one with the wrong state as any other request, so a page or a program that
/// sends a code of its own cannot complete the sign-in.
#[test]
fn a_callback_with_another_state_completes_nothing_and_a_browser_that_never_returns_times_out() {
    for returns in [Returns::WrongState, Returns::Nothing] {
        let path = scratch("state");

        let (result, announced, asked) = signed_in(
            &path,
            &client(None),
            &[],
            vec![],
            returns,
            &Limits {
                callback: Duration::from_millis(300),
            },
        );

        assert!(announced.is_some(), "the person was not told where to go");
        assert!(matches!(result, Err(SignInError::TimedOut)), "{result:?}");
        assert!(asked.is_empty(), "{asked:?}");
        assert!(!path.exists());
    }
}

/// A callback that carries no code ends the sign-in with nothing sent.
#[test]
fn a_callback_without_a_code_stops_before_the_exchange() {
    let path = scratch("no-code");

    let (result, _, asked) = signed_in(
        &path,
        &client(None),
        &[],
        vec![],
        Returns::With("error=access_denied"),
        &brief(),
    );

    assert!(matches!(result, Err(SignInError::NoCode)), "{result:?}");
    assert!(asked.is_empty(), "{asked:?}");
    assert!(!path.exists());
}

/// A failed sign-in leaves a stored one as it was, and a completed one replaces it.
#[test]
fn a_failed_sign_in_leaves_a_stored_one_and_a_completed_one_replaces_it() {
    let path = scratch("over");
    let before = Account {
        access_token: Secret::new("old-access"),
        refresh_token: Secret::new("old-refresh"),
        expires_at: 5,
        client_id: ID.to_string(),
        client_secret: None,
        token_endpoint: "https://auth.example/token".to_string(),
    };
    account::save_at(&path, &before).expect("a stored account");

    let (failed, _, _) = signed_in(
        &path,
        &client(None),
        &[],
        vec![Reply::json(400, "{}")],
        Returns::With("code=c"),
        &brief(),
    );
    assert!(failed.is_err());
    assert_eq!(
        stored(&path).expect("the account").access_token.expose(),
        "old-access"
    );

    let (done, _, _) = signed_in(
        &path,
        &client(None),
        &[],
        vec![Reply::json(200, &granted())],
        Returns::With("code=c"),
        &brief(),
    );
    done.expect("a sign-in");
    let now = stored(&path).expect("an account");
    assert_eq!(now.access_token.expose(), "an-access");
    assert!(now.token_endpoint.starts_with("http://127.0.0.1:"));
}

fn later() -> u64 {
    4_000_000_000
}

fn account_for(base: &str) -> Account {
    Account {
        access_token: Secret::new("old-access"),
        refresh_token: Secret::new("old-refresh"),
        expires_at: 5,
        client_id: ID.to_string(),
        client_secret: Some(Secret::new(SECRET)),
        token_endpoint: format!("{base}/token"),
    }
}

/// A renewal presents the refresh token, the client and its secret to the token endpoint stored in
/// the sign-in, and to no other host, and the file then holds the new tokens and the same endpoint.
/// A second server stands where a discovery of the endpoint at renewal time would have led: it is
/// asked nothing. The regressions it rejects: a renewal that finds its endpoint again from the
/// server's metadata, which sends the refresh token to whatever the metadata names that day; and
/// one that drops the client's secret, which the server then refuses.
#[test]
fn a_renewal_goes_to_the_endpoint_stored_with_the_sign_in_and_nowhere_else() {
    let path = scratch("renew");
    let shown = serve(vec![Reply::json(
        200,
        "{\"access_token\":\"new-access\",\"refresh_token\":\"new-refresh\",\"expires_in\":1800}",
    )]);
    let other = serve(vec![Reply::json(200, &granted())]);
    account::save_at(&path, &account_for(&shown.base)).expect("a stored account");
    let shown_base = shown.base.clone();
    let mut renewer = Renewer(oauth::Renewer::at((), transport(), path.clone()).clocked(later));

    let access = renewer.access_token().expect("a renewal");

    assert_eq!(access.token.expose(), "new-access");
    assert!(access.unwritten.is_none());
    let asked = shown.finish();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].path, "/token");
    let form = asked[0].form();
    assert_eq!(named(&form, "grant_type"), "refresh_token");
    assert_eq!(named(&form, "refresh_token"), "old-refresh");
    assert_eq!(named(&form, "client_id"), ID);
    assert_eq!(named(&form, "client_secret"), SECRET);
    assert!(other.finish().is_empty());
    let kept = stored(&path).expect("an account");
    assert_eq!(kept.access_token.expose(), "new-access");
    assert_eq!(kept.refresh_token.expose(), "new-refresh");
    assert_eq!(kept.token_endpoint, format!("{shown_base}/token"));
}

/// A token that is not within a minute of its end is handed out as it is and nothing is asked. A
/// renewal on every call would present the refresh token on each one.
#[test]
fn a_token_with_more_than_a_minute_left_is_not_renewed() {
    let path = scratch("fresh");
    let server = serve(vec![]);
    let mut account = account_for(&server.base);
    account.expires_at = encoding::now() + 3600;
    account::save_at(&path, &account).expect("a stored account");
    let mut renewer = Renewer(oauth::Renewer::at((), transport(), path));

    let access = renewer.access_token().expect("the stored token");

    assert_eq!(access.token.expose(), "old-access");
    assert!(server.finish().is_empty());
}

/// A refresh token the server says is no longer valid ends the sign-in: the file is removed, and the
/// answer is that it ended, so the caller says to sign in again and does not try the refresh token
/// again on every call. Any other refusal ends nothing.
#[test]
fn a_refresh_token_the_server_refuses_as_invalid_ends_the_sign_in_and_other_refusals_do_not() {
    let path = scratch("ended");
    let server = serve(vec![Reply::json(400, "{\"error\":\"invalid_grant\"}")]);
    account::save_at(&path, &account_for(&server.base)).expect("a stored account");
    let mut renewer = Renewer(oauth::Renewer::at((), transport(), path.clone()).clocked(later));

    let failure = renewer.access_token().expect_err("an ended sign-in");

    assert!(matches!(failure, TokenError::Ended), "{failure:?}");
    assert!(!path.exists());
    server.finish();

    let path = scratch("unavailable");
    let server = serve(vec![Reply::json(503, "")]);
    account::save_at(&path, &account_for(&server.base)).expect("a stored account");
    let mut renewer = Renewer(oauth::Renewer::at((), transport(), path.clone()).clocked(later));
    let failure = renewer.access_token().expect_err("a failed refresh");
    assert!(
        matches!(failure, TokenError::Refresh(Class::Unavailable)),
        "{failure:?}"
    );
    assert!(
        path.exists(),
        "a refusal that ends nothing removed the sign-in"
    );
    server.finish();
}

/// A file edited to name an endpoint a token may not be sent to is not read, so a refresh token is
/// not sent there: the file is a defect and the stand-in is asked nothing. The regression it
/// rejects: a read that takes the stored endpoint as it finds it.
#[test]
fn a_file_that_names_an_endpoint_a_token_may_not_go_to_is_not_read() {
    let path = scratch("edited");
    let mut account = account_for("http://auth.example");
    account.token_endpoint = "http://auth.example/token".to_string();
    // Written as the file would be, since a save does not refuse what it is given.
    account::save_at(&path, &account).expect("a stored account");
    let mut renewer = Renewer(oauth::Renewer::at((), transport(), path).clocked(later));

    let failure = renewer.access_token().expect_err("a refused file");

    assert!(
        matches!(failure, TokenError::Store(AccountError::Malformed(_))),
        "{failure:?}"
    );
}

/// The file holds the fields the clause names and no others, and a client secret only where the
/// client has one.
#[test]
fn the_file_holds_the_named_fields_and_a_secret_only_where_there_is_one() {
    let path = scratch("fields");
    let mut account = account_for("https://auth.example");
    account::save_at(&path, &account).expect("a write");
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("the file")).expect("JSON");
    let mut names: Vec<&str> = written
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "access_token",
            "client_id",
            "client_secret",
            "expires_at",
            "refresh_token",
            "token_endpoint",
            "version"
        ]
    );

    account.client_secret = None;
    account::save_at(&path, &account).expect("a write");
    let loaded = stored(&path).expect("an account");
    assert!(loaded.client_secret.is_none());
    assert!(
        !std::fs::read_to_string(&path)
            .expect("the file")
            .contains("client_secret")
    );
}

/// The tokens are not in the debug form, which is where a panic or a log line would print them.
#[test]
fn the_tokens_are_redacted_wherever_the_account_is_printed() {
    let printed = format!("{:?}", account_for("https://auth.example"));

    for secret in ["old-access", "old-refresh", SECRET] {
        assert!(!printed.contains(secret), "{printed}");
    }
}

/// The file is created readable by its owner alone, as it is created, and so is what replaces it.
#[cfg(unix)]
#[test]
fn the_file_is_readable_by_its_owner_alone_and_so_is_its_replacement() {
    use std::os::unix::fs::PermissionsExt;

    let path = scratch("mode");
    for _ in 0..2 {
        account::save_at(&path, &account_for("https://auth.example")).expect("a write");
        let mode = std::fs::metadata(&path)
            .expect("the file")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }
}

/// A file that cannot be used is an error that names its defect and quotes none of it, and is not
/// read as an absent sign-in.
#[test]
fn a_file_that_cannot_be_used_names_its_defect_and_quotes_none_of_it() {
    let path = scratch("defects");
    for (contents, defect) in [
        ("", Defect::Empty),
        ("not json {", Defect::NotJson),
        ("{\"version\": 2}", Defect::OtherVersion),
        (
            "{\"version\":1,\"access_token\":\"a-secret\",\"refresh_token\":\"r\",\"client_id\":\"c\"}",
            Defect::MissingField,
        ),
        (
            "{\"version\":1,\"access_token\":\"a-secret\",\"refresh_token\":\"r\",\"client_id\":\"c\",\"token_endpoint\":\"https://a.example/t\",\"expires_at\":\"1\"}",
            Defect::NoExpiry,
        ),
    ] {
        std::fs::write(&path, contents).expect("a file");

        let failure = account::load_at(&path).expect_err(contents);

        assert!(
            matches!(failure, AccountError::Malformed(found) if found == defect),
            "{contents:?}: {failure:?}"
        );
        assert!(!format!("{failure:?}").contains("a-secret"));
    }
}

/// The file of a sign-in is named for the alias and the declaration digest, and a word that could
/// name another place is refused. A sign-in made for one declaration is not one for another, and
/// an alias with a separator in it would write the tokens outside the directory.
#[test]
fn a_sign_in_is_kept_under_the_alias_and_the_digest_and_nothing_else_names_a_file() {
    let other = "f".repeat(64);
    let one = path("mail", DIGEST);
    let two = path("mail", &other);
    let three = path("chat", DIGEST);
    if let (Ok(one), Ok(two), Ok(three)) = (one, two, three) {
        assert_ne!(one, two);
        assert_ne!(one, three);
        assert!(
            one.ends_with(format!("mcp-oauth/mail.{DIGEST}.json")),
            "{}",
            one.display()
        );
    }
    for (alias, digest) in [
        ("", DIGEST),
        ("../mail", DIGEST),
        ("a/b", DIGEST),
        ("a\\b", DIGEST),
        (".", DIGEST),
        ("mail", ""),
        ("mail", "../../etc/passwd"),
        ("mail", &DIGEST[1..]),
        ("mail", &"g".repeat(64)),
    ] {
        assert!(
            matches!(path(alias, digest), Err(AccountError::Nowhere { .. })),
            "{alias:?} {digest:?}"
        );
    }
    assert!(matches!(
        path(&"a".repeat(65), DIGEST),
        Err(AccountError::Nowhere { .. })
    ));
}

/// `forget_every` removes the sign-ins of one alias under every digest, and nothing else: not the
/// sign-in of another alias, including one whose name starts with this alias and a dash, not a file
/// that is not named for a digest. The regressions it rejects: a prefix
/// match on the alias, which takes `mail-2`'s tokens with `mail`'s, and one that removes only the
/// digest the declaration has now, which leaves a changed declaration's tokens in the directory
/// for ever.
#[test]
fn every_sign_in_of_an_alias_is_forgotten_and_no_other_file() {
    let state = scratch("forget-every")
        .parent()
        .expect("a parent")
        .to_path_buf();
    let directory = state.join("mcp-oauth");
    std::fs::create_dir_all(&directory).expect("the directory");
    let other = "f".repeat(64);
    let kept = [
        format!("mail-2.{DIGEST}.json"),
        format!("chat.{DIGEST}.json"),
        format!("mail.{}.json", "z".repeat(64)),
        "mail.json".to_string(),
    ];
    let gone = [format!("mail.{DIGEST}.json"), format!("mail.{other}.json")];
    for name in kept.iter().chain(&gone) {
        std::fs::write(directory.join(name), "{}").expect("a file");
    }

    let removed = forget_every(&state, "mail").expect("a removal");

    assert_eq!(removed, 2);
    for name in &gone {
        assert!(!directory.join(name).exists(), "{name} was left");
    }
    for name in &kept {
        assert!(directory.join(name).exists(), "{name} was removed");
    }
    assert_eq!(forget_every(&state, "mail").expect("again"), 0);
    assert_eq!(
        forget_every(&state.join("absent"), "mail").expect("none"),
        0
    );
    assert_eq!(forget_every(&state, "../mail").expect("not a name"), 0);
    assert!(directory.join(format!("mail-2.{DIGEST}.json")).exists());
}

/// No sentence of an error holds a value the flow handled.
#[test]
fn no_error_of_a_sign_in_holds_a_value_the_flow_handled() {
    for failure in [
        SignInError::Endpoint,
        SignInError::Listener,
        SignInError::TimedOut,
        SignInError::NoCode,
        SignInError::NoRefreshToken,
        SignInError::Clock,
        SignInError::Cancelled,
        SignInError::Exchange(Class::Refused),
        SignInError::Exchange(Class::Transport),
    ] {
        for said in [failure.to_string(), format!("{failure:?}")] {
            assert!(!said.contains("http"), "{said}");
            assert!(!said.contains("access_token"), "{said}");
            assert!(said.len() < 60, "{said}");
        }
    }
}
