//! Where a turn's Google access token comes from, against a stand-in for Google's token endpoint.
//!
//! `BRAVEBOT_HOME`, `PATH` and the stand-in variable are process-wide and the renewer is one per
//! process, so everything is one test that goes through its steps in order, in a file of its own. The
//! values are made up: no client id, token or secret here is Google's.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory that is not there to be removed is not a fault, and the stand-in's reply to a client that has gone is not read"
)]
#![expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "the environment is set under one decision, in the only test of this binary"
)]

use bravebot_agent::backend::BackendError;
use bravebot_agent::gcloud::GcloudError;
use bravebot_agent::google::{GoogleFailure, bearer_token};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

type Asked = Arc<Mutex<Vec<(String, String)>>>;
type Replies = Arc<Mutex<VecDeque<(u16, String)>>>;

/// A server that answers each request with the next scripted reply, and records the request line and
/// the body of each.
fn serve() -> (String, Asked, Replies) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("an address"));
    let asked: Asked = Arc::default();
    let replies: Replies = Arc::default();
    std::thread::spawn({
        let (asked, replies) = (Arc::clone(&asked), Arc::clone(&replies));
        move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut bytes = Vec::new();
                let mut chunk = [0_u8; 1024];
                let (head, mut body) = loop {
                    let Ok(read) = stream.read(&mut chunk) else {
                        break (String::new(), Vec::new());
                    };
                    if read == 0 {
                        break (String::new(), Vec::new());
                    }
                    bytes.extend_from_slice(&chunk[..read]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&bytes[..end]).to_string();
                        break (head, bytes[end + 4..].to_vec());
                    }
                };
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                while body.len() < length {
                    let Ok(read) = stream.read(&mut chunk) else {
                        break;
                    };
                    if read == 0 {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read]);
                }
                let line = head.lines().next().unwrap_or_default().to_string();
                asked
                    .lock()
                    .expect("lock")
                    .push((line, String::from_utf8_lossy(&body).to_string()));
                let (status, text) = replies
                    .lock()
                    .expect("lock")
                    .pop_front()
                    .unwrap_or((500, "{}".to_string()));
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        }
    });
    (base, asked, replies)
}

fn write_account(home: &Path, access: &str, expires_at: u64) {
    let text = format!(
        r#"{{"version":1,"access_token":"{access}","refresh_token":"stored-refresh","expires_at":{expires_at},"client_id":"test-client.apps.googleusercontent.com"}}"#
    );
    std::fs::write(home.join("google-account.json"), text).expect("write the account");
}

/// Two directories of this run's own, removed when the test ends: the state directory and a `PATH`
/// that holds nothing.
struct Scratch {
    home: std::path::PathBuf,
    empty_path: std::path::PathBuf,
}

impl Scratch {
    fn new() -> Self {
        let base =
            std::env::temp_dir().join(format!("bravebot-google-bearer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, empty_path) = (base.join("home"), base.join("path"));
        std::fs::create_dir_all(&home).expect("a scratch home");
        std::fs::create_dir_all(&empty_path).expect("an empty PATH");
        Self { home, empty_path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(base) = self.home.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

fn asked_count(asked: &Asked) -> usize {
    asked.lock().expect("lock").len()
}

/// The turn's token is the stored Google sign-in where one is stored, renewed through the token
/// endpoint when it is about to expire, and the Google Cloud CLI's where none is.
///
/// Regressions it rejects, in the order of the steps: a route that asks the CLI where no sign-in is
/// stored changed (step 1), or asks the account where none is stored; an expired token sent as it is
/// (step 2); a token renewed on every ask (step 3); a refresh that ended the sign-in and was still
/// answered with the CLI's token or with the old one (step 4).
#[test]
fn a_turn_takes_its_google_token_from_the_stored_sign_in_and_otherwise_from_the_cli() {
    let scratch = Scratch::new();
    let home = &scratch.home;
    let empty_path = &scratch.empty_path;
    let (base, asked, replies) = serve();
    // SAFETY: this is the only test in this binary, so nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var("BRAVEBOT_HOME", home);
        std::env::set_var("PATH", empty_path);
        std::env::set_var(bravebot_skus::google::GOOGLE_STAND_IN, &base);
    }

    // 1. Nothing stored: the CLI is asked as before, which on a PATH with no `gcloud` is not installed,
    //    and the token endpoint is not asked.
    let failure = bearer_token().expect_err("no sign-in and no CLI");
    assert!(
        matches!(
            failure,
            BackendError::GoogleCloud(GcloudError::NotInstalled)
        ),
        "{failure}"
    );
    assert_eq!(asked_count(&asked), 0);

    // 2. A stored token that has expired is renewed through the endpoint before it is used, under the
    //    stored client, and the file holds the renewal.
    write_account(home, "old-access", 1);
    replies.lock().expect("lock").push_back((
        200,
        r#"{"access_token":"renewed-access","expires_in":3600}"#.to_string(),
    ));
    let token = bearer_token().expect("a renewed token");
    assert_eq!(token.expose(), "renewed-access");
    {
        let asked = asked.lock().expect("lock");
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].0.starts_with("POST /token"), "{:?}", asked[0]);
        assert!(
            asked[0].1.contains("grant_type=refresh_token"),
            "{:?}",
            asked[0]
        );
        assert!(
            asked[0].1.contains("refresh_token=stored-refresh"),
            "{:?}",
            asked[0]
        );
        assert!(
            asked[0]
                .1
                .contains("client_id=test-client.apps.googleusercontent.com"),
            "{:?}",
            asked[0]
        );
    }
    let stored = std::fs::read_to_string(home.join("google-account.json")).expect("file");
    assert!(
        stored.contains("renewed-access"),
        "the renewal was not stored"
    );

    // 3. The renewed token has an hour left, so it is used again and nothing is asked.
    let again = bearer_token().expect("the stored token");
    assert_eq!(again.expose(), "renewed-access");
    assert_eq!(asked_count(&asked), 1);

    // 4. A refresh refused as ended ends the sign-in: the file is removed and the failure names the
    //    command. It is the sign-in's failure, and the CLI's token is not put in its place.
    write_account(home, "old-access", 1);
    replies
        .lock()
        .expect("lock")
        .push_back((400, r#"{"error":"invalid_grant"}"#.to_string()));
    let ended = bearer_token().expect_err("the sign-in ended");
    assert!(
        matches!(ended, BackendError::GoogleAccount(GoogleFailure::Ended)),
        "{ended}"
    );
    assert!(format!("{ended}").contains("bravebot auth login google"));
    assert!(!home.join("google-account.json").exists());
    assert_eq!(asked_count(&asked), 2);
}
