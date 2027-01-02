//! `bravebot auth login google`, `auth status google` and `auth logout google` through the built binary,
//! with a client of the person's own and no Google Cloud CLI, against a stand-in for Google's token
//! endpoint.
//!
//! The binary reaches the stand-in through the `test-hosts` seam of `bravebot-skus`, which this crate's
//! dev-dependencies turn on, so the binary `cargo test` builds has it and no release does. Every run
//! sets the variable, so a seam that is off shows as a stand-in that was never asked and never as a
//! request to Google. The client id and secret are made-up values typed at the terminal.
//!
//! The sign-in needs a terminal, so it runs under `script`, whose arguments differ between the two
//! systems this file runs on. Windows has no `script`, and these tests do not run there.

#![cfg(any(target_os = "linux", target_os = "macos"))]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory that is not there to be removed is not a fault, and a browser's page is not read"
)]
#![expect(
    clippy::string_slice,
    reason = "the offsets are where `find` matched an ASCII marker in the same string"
)]

mod terminal;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use terminal::{Terminal, in_a_sized_terminal};

const CLIENT_ID: &str = "test-client.apps.googleusercontent.com";
const CLIENT_SECRET: &str = "PLACEHOLDER-GOOGLE-CLIENT-SECRET-c1";
const ACCESS: &str = "PLACEHOLDER-GOOGLE-ACCESS-TOKEN-a1";
const REFRESH: &str = "PLACEHOLDER-GOOGLE-REFRESH-TOKEN-r1";
const CODE: &str = "PLACEHOLDER-GOOGLE-CODE-k1";
const PROJECT: &str = "example-project-1";
const BOUND: Duration = Duration::from_secs(60);

/// A server on a loopback port that answers every request to `/token` with a grant, and records the
/// body of each.
struct StandIn {
    base: String,
    bodies: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StandIn {
    fn new() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a stand-in listener");
        listener
            .set_nonblocking(true)
            .expect("a non-blocking listener");
        let base = format!("http://{}", listener.local_addr().expect("an address"));
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let bodies = Arc::clone(&bodies);
            let stop = Arc::clone(&stop);
            move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let body = serve(stream);
                            bodies.lock().expect("the record").push(body);
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
            }
        });
        Self {
            base,
            bodies,
            stop,
            thread: Some(thread),
        }
    }

    fn bodies(&self) -> Vec<String> {
        self.bodies.lock().expect("the record").clone()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Read one request on `stream`, answer it with a grant, and return its body.
fn serve(stream: TcpStream) -> String {
    stream.set_nonblocking(false).expect("a blocking stream");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).expect("a request line");
    let mut length = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("a header");
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().expect("a length");
        }
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).expect("a body");
    let grant = serde_json::json!({
        "access_token": ACCESS,
        "refresh_token": REFRESH,
        "expires_in": 3600,
        "scope": "https://www.googleapis.com/auth/cloud-platform",
        "token_type": "Bearer",
    })
    .to_string();
    let text = format!(
        "HTTP/1.1 200 Stand-in\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{grant}",
        grant.len()
    );
    let mut stream = reader.into_inner();
    stream.write_all(text.as_bytes()).expect("a reply");
    stream.flush().expect("a flush");
    String::from_utf8(body).expect("a text body")
}

/// A directory a run takes as its home, removed when the test ends. Its `PATH` holds nothing, so no
/// Google Cloud CLI and no browser opener is found.
struct Home {
    path: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
        let _ = std::fs::remove_dir_all(&path);
        let me = Self {
            path: {
                for directory in [".bravebot", "work/.git"] {
                    std::fs::create_dir_all(path.join(directory)).expect("create scratch");
                }
                path.canonicalize().expect("canonical scratch")
            },
        };
        let _ = std::fs::remove_dir_all(me.programs());
        std::fs::create_dir_all(me.programs()).expect("create the programs directory");
        std::fs::create_dir_all(me.temporary()).expect("create a temporary directory");
        me
    }

    /// The temporary directory a run is given, a sibling of the home so that it holds none of the
    /// stand-ins. The search for programs always leaves out the system temporary directory
    /// (SANDBOX-30), so from a checkout under it, as a clone into `$TMPDIR` is, a run with no
    /// `TMPDIR` of its own does not find the stand-in `gcloud`.
    fn temporary(&self) -> PathBuf {
        let mut sibling = self.path.clone().into_os_string();
        sibling.push("-tmp");
        PathBuf::from(sibling)
    }

    /// The directory a run takes as its `PATH`, a `bin` in the home as the stand-ins of `running.rs`
    /// are.
    fn programs(&self) -> PathBuf {
        self.path.join("bin")
    }

    fn account(&self) -> PathBuf {
        self.path.join(".bravebot/google-account.json")
    }

    fn settings(&self) -> Option<String> {
        std::fs::read_to_string(self.path.join(".bravebot/settings.json")).ok()
    }

    fn stored(&self) -> Option<serde_json::Value> {
        let text = std::fs::read_to_string(self.account()).ok()?;
        Some(serde_json::from_str(&text).expect("a sign-in file that is JSON"))
    }

    /// Hold a sign-in made under `client_id` and `client_secret`, as a sign-in leaves it.
    fn hold(&self, client_id: &str, client_secret: &str) {
        let text = serde_json::json!({
            "version": 1,
            "access_token": ACCESS,
            "refresh_token": REFRESH,
            "expires_at": 4_102_444_800u64,
            "client_id": client_id,
            "client_secret": client_secret,
        });
        self.write_account(&text.to_string());
    }

    /// Put `text` in the sign-in file, readable by its owner alone.
    fn write_account(&self, text: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(self.account(), text).expect("write the sign-in file");
        std::fs::set_permissions(self.account(), std::fs::Permissions::from_mode(0o600))
            .expect("restrict the sign-in file");
    }

    /// Put a Google Cloud CLI on the `PATH` of a run. It logs every start to `$HOME/gcloud-log`, gives
    /// no token until its login has run, and its login writes one line and signs in.
    fn with_gcloud(&self) {
        use std::os::unix::fs::PermissionsExt;
        let program = self.programs().join("gcloud");
        std::fs::write(
            &program,
            concat!(
                "#!/bin/sh\n",
                "echo \"$*\" >> \"$HOME/gcloud-log\"\n",
                "case \"$3\" in\n",
                "  print-access-token) if [ -e \"$HOME/gcloud-signed\" ]; then echo placeholder-gcloud-token; else exit 1; fi ;;\n",
                "  login) echo 'Go to the following link in your browser: https://accounts.example.invalid/placeholder'; : > \"$HOME/gcloud-signed\" ;;\n",
                "  *) exit 2 ;;\n",
                "esac\n"
            ),
        )
        .expect("write the stand-in gcloud");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("make the stand-in gcloud runnable");
    }

    /// What the stand-in Google Cloud CLI was started with, one start a line.
    fn gcloud_starts(&self) -> Vec<String> {
        std::fs::read_to_string(self.path.join("gcloud-log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
        let _ = std::fs::remove_dir_all(self.programs());
        let _ = std::fs::remove_dir_all(self.temporary());
    }
}

fn environment(command: &mut Command, home: &Home, stand_in: &StandIn) {
    command
        .env_clear()
        .env("HOME", &home.path)
        .env("PATH", home.programs())
        .env("TMPDIR", home.temporary())
        .env("BRAVEBOT_LOCALE", "en-US")
        .env("OLLAMA_HOST", "127.0.0.1:1")
        .env("BRAVEBOT_LM_STUDIO_HOST", "127.0.0.1:1")
        .env("LLAMA_ARG_PORT", "1")
        .env("SERVICES_KEY_AICHAT", "a-services-key")
        .env("BRAVE_SERVICES_KEY_ID", "a-key-id")
        .env("BRAVE_AI_CHAT_ENDPOINT", "http://127.0.0.1:1")
        .env("BRAVEBOT_TEST_GOOGLE_STAND_IN", &stand_in.base)
        .current_dir(home.path.join("work"));
}

/// Run the binary with `arguments`, its stdin empty and its streams pipes.
fn bravebot(home: &Home, stand_in: &StandIn, arguments: &[&str]) -> (Output, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bravebot"));
    environment(&mut command, home, stand_in);
    let output = command
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("the built binary runs");
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output, said)
}

/// `bravebot auth login google` in a terminal, with the stdin questions about to be answered.
fn login(home: &Home, stand_in: &StandIn) -> Terminal {
    let mut command = in_a_sized_terminal(&["auth", "login", "google"]);
    environment(&mut command, home, stand_in);
    Terminal::start(command)
}

/// The text after `marker` on the line of `shown` that follows it, up to the line's end.
fn line_after<'a>(shown: &'a str, marker: &str) -> Option<&'a str> {
    let start = shown.find(marker)? + marker.len();
    let rest = shown[start..].trim_start_matches(['\r', '\n']);
    let end = rest.find(['\r', '\n'])?;
    Some(&rest[..end])
}

/// Answer the questions, then act as the browser: return to the listener with the state the address
/// carried and a code. Returns what the terminal showed and the status the command ended with.
fn sign_in_as_the_browser(mut terminal: Terminal, stand_in: &StandIn) -> (String, Option<i32>) {
    assert!(
        terminal.shows("OAuth client id", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line(CLIENT_ID);
    assert!(
        terminal.shows("Client secret", BOUND),
        "{}",
        terminal.shown.text()
    );
    // Read one key at a time with nothing drawn, so the return is a key of its own.
    terminal.press(&format!("{CLIENT_SECRET}\r"));
    assert!(
        terminal.shows("Vertex AI API enabled", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line(PROJECT);
    as_the_browser(terminal, stand_in, CLIENT_ID)
}

/// From the address on: act as the browser, and return what the terminal showed and the status.
/// The address must carry `client_id`.
fn as_the_browser(
    terminal: Terminal,
    stand_in: &StandIn,
    client_id: &str,
) -> (String, Option<i32>) {
    assert!(
        terminal.shows("Waiting for the browser", BOUND),
        "{}",
        terminal.shown.text()
    );
    let shown = terminal.shown.text();
    let address = line_after(&shown, "to sign in to Google:").expect("the address");
    assert!(
        address.starts_with(&format!("{}/authorize?", stand_in.base)),
        "the sign-in was not pointed at the stand-in: {address}"
    );
    assert!(
        address.contains(&format!("client_id={client_id}")),
        "{address}"
    );
    assert!(!address.contains(CLIENT_SECRET), "{address}");
    let state = address
        .split(['?', '&'])
        .find_map(|pair| pair.strip_prefix("state="))
        .expect("a state");
    let port: u16 = shown
        .split("port ")
        .nth(1)
        .and_then(|rest| {
            rest.split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|digits| digits.parse().ok())
        })
        .expect("the listener's port");
    let mut browser = TcpStream::connect(("127.0.0.1", port)).expect("the listener");
    browser
        .write_all(
            format!("GET /auth/callback?state={state}&code={CODE} HTTP/1.1\r\nhost: x\r\n\r\n")
                .as_bytes(),
        )
        .expect("the callback");
    let mut page = String::new();
    let _ = browser.read_to_string(&mut page);
    let ran = terminal.finish(BOUND);
    (ran.shown, ran.code)
}

/// G-3, G-19: `auth login google` with a client typed at the terminal and no Google Cloud CLI stores
/// the sign-in with the client beside the refresh token, sends the client and the code to the token
/// endpoint, records the project's block, and shows no token or secret.
///
/// Rejects a sign-in that does not store the account, one that stores it without the client it was
/// made under, one that leaves the secret out of the exchange, and one that prints a token or the
/// secret.
#[test]
fn a_sign_in_with_a_client_of_the_persons_own_is_stored_with_the_client() {
    let home = Home::new("google-sign-in-stores");
    let stand_in = StandIn::new();

    let (shown, code) = sign_in_as_the_browser(login(&home, &stand_in), &stand_in);

    assert_eq!(code, Some(0), "{shown}");
    assert!(shown.contains("signed in to Google"), "{shown}");
    let stored = home.stored().expect("the sign-in was not stored");
    assert_eq!(stored["refresh_token"], REFRESH);
    assert_eq!(stored["access_token"], ACCESS);
    assert_eq!(stored["client_id"], CLIENT_ID);
    assert_eq!(stored["client_secret"], CLIENT_SECRET);

    let bodies = stand_in.bodies();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    for part in [
        "grant_type=authorization_code".to_string(),
        format!("code={CODE}"),
        format!("client_id={CLIENT_ID}"),
        format!("client_secret={CLIENT_SECRET}"),
    ] {
        assert!(bodies[0].contains(&part), "{part} is not in {}", bodies[0]);
    }

    let settings = home
        .settings()
        .expect("the project's block was not recorded");
    assert!(settings.contains(PROJECT), "{settings}");
    for secret in [ACCESS, REFRESH, CLIENT_SECRET] {
        assert!(!shown.contains(secret), "{secret} was shown: {shown}");
        assert!(!settings.contains(secret), "{secret} is in the settings");
    }
}

/// G-16, G-18: after a sign-in, `auth status google` says so and succeeds with no Google Cloud CLI,
/// and `auth logout google` removes the file and says that nothing is ended at Google. A second
/// logout is not an error.
///
/// Rejects a status that reads only the Google Cloud CLI's row, and a logout that leaves the file.
#[test]
fn status_reports_the_held_sign_in_and_logout_removes_it() {
    let home = Home::new("google-sign-in-status-logout");
    let stand_in = StandIn::new();
    let (shown, code) = sign_in_as_the_browser(login(&home, &stand_in), &stand_in);
    assert_eq!(code, Some(0), "{shown}");

    let (output, said) = bravebot(&home, &stand_in, &["auth", "status", "google"]);
    // The gcloud row is not listed where the sign-in is held, so one that is absent cannot fail it.
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(
        said.contains("signed in to Google with bravebot's own sign-in"),
        "{said}"
    );
    assert!(!said.contains("gcloud"), "{said}");

    let (output, said) = bravebot(&home, &stand_in, &["auth", "logout", "google"]);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(said.contains("ends nothing at Google"), "{said}");
    assert!(
        home.stored().is_none() && !home.account().exists(),
        "the sign-in file is still there"
    );

    let (output, said) = bravebot(&home, &stand_in, &["auth", "logout", "google"]);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(!said.contains("ends nothing at Google"), "{said}");
}

/// G-20: with no client id typed and no Google Cloud CLI, nothing is left to sign in with, so the
/// command is refused in words that name a client of the person's own and the CLI, before any
/// request and with nothing written.
///
/// Rejects a sign-in that goes on without a client, and one that still refuses before asking for the
/// client because the CLI is absent.
#[test]
fn no_client_and_no_cli_is_refused_with_nothing_started() {
    let home = Home::new("google-sign-in-no-client");
    let stand_in = StandIn::new();
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("OAuth client id", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line("");

    let ran = terminal.finish(BOUND);

    assert_eq!(ran.code, Some(1), "{}", ran.shown);
    // The question is the plain one: nothing typed is not a way to the Google Cloud CLI here.
    assert!(
        !ran.shown.contains("or nothing to sign in with"),
        "{}",
        ran.shown
    );
    assert!(
        ran.shown.contains("needs an OAuth client id of your own"),
        "{}",
        ran.shown
    );
    assert!(ran.shown.contains("Google Cloud CLI"), "{}", ran.shown);
    assert!(stand_in.bodies().is_empty(), "the stand-in was asked");
    assert!(!home.account().exists());
    assert!(home.settings().is_none());
}

const STORED_ID: &str = "stored-client.apps.googleusercontent.com";
const STORED_SECRET: &str = "PLACEHOLDER-GOOGLE-CLIENT-SECRET-s2";

/// GOOGLE-11: where a sign-in is held, the command says which client it was made under, does not
/// ask for the client again, and signs in again under it when nothing is typed at the offer: no secret
/// is asked for, the browser address carries the stored id, the exchange carries the stored secret,
/// and the stored client is kept.
///
/// Rejects a command that asks the plain client question again (the id and the secret), one that
/// drops the stored secret, and one that signs in under another client.
#[test]
fn a_held_sign_in_offers_its_client_and_nothing_typed_signs_in_under_it() {
    let home = Home::new("google-sign-in-offers-client");
    let stand_in = StandIn::new();
    home.hold(STORED_ID, STORED_SECRET);
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("OAuth client id to sign in under instead", BOUND),
        "{}",
        terminal.shown.text()
    );
    let offered = terminal.shown.text();
    assert!(offered.contains(STORED_ID), "{offered}");
    assert!(
        offered.contains("client secret kept with it stays"),
        "{offered}"
    );
    assert!(!offered.contains(STORED_SECRET), "{offered}");
    terminal.type_line("");
    assert!(
        terminal.shows("Vertex AI API enabled", BOUND),
        "{}",
        terminal.shown.text()
    );
    assert!(
        !terminal.shown.text().contains("Client secret, or nothing"),
        "the secret was asked for: {}",
        terminal.shown.text()
    );
    terminal.type_line(PROJECT);

    let (shown, code) = as_the_browser(terminal, &stand_in, STORED_ID);

    assert_eq!(code, Some(0), "{shown}");
    let stored = home.stored().expect("the sign-in was kept");
    assert_eq!(stored["client_id"], STORED_ID);
    assert_eq!(stored["client_secret"], STORED_SECRET);
    let bodies = stand_in.bodies();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    for part in [
        format!("client_id={STORED_ID}"),
        format!("client_secret={STORED_SECRET}"),
    ] {
        assert!(bodies[0].contains(&part), "{part} is not in {}", bodies[0]);
    }
    assert!(!shown.contains(STORED_SECRET), "{shown}");
}

/// GOOGLE-11: where a sign-in is held, an id typed at the offer replaces the stored client, is
/// followed by the question for the secret, and is the client the new sign-in is stored under.
///
/// Rejects an offer that cannot be answered with another client.
#[test]
fn a_held_sign_in_is_replaced_by_another_client_typed_at_the_offer() {
    let home = Home::new("google-sign-in-replaces-client");
    let stand_in = StandIn::new();
    home.hold(STORED_ID, STORED_SECRET);
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("OAuth client id to sign in under instead", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line(CLIENT_ID);
    assert!(
        terminal.shows("Client secret", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.press(&format!("{CLIENT_SECRET}\r"));
    assert!(
        terminal.shows("Vertex AI API enabled", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line(PROJECT);

    let (shown, code) = as_the_browser(terminal, &stand_in, CLIENT_ID);

    assert_eq!(code, Some(0), "{shown}");
    let stored = home.stored().expect("the sign-in was stored");
    assert_eq!(stored["client_id"], CLIENT_ID);
    assert_eq!(stored["client_secret"], CLIENT_SECRET);
}

/// GOOGLE-11: where a Google Cloud CLI is on `PATH` and no sign-in is held, no client question is
/// asked and the CLI route runs with its own steps: the project is the first question, the CLI is
/// started, and nothing is stored by bravebot.
///
/// Rejects a command that asks for the client before the CLI route.
#[test]
fn with_gcloud_and_no_sign_in_held_no_client_is_asked_for() {
    let home = Home::new("google-sign-in-cli-route");
    let stand_in = StandIn::new();
    home.with_gcloud();
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("Google Cloud project that has", BOUND),
        "{}",
        terminal.shown.text()
    );
    assert!(
        !terminal.shown.text().contains("OAuth client id"),
        "the client was asked for: {}",
        terminal.shown.text()
    );
    terminal.type_line(PROJECT);

    let ran = terminal.finish(BOUND);

    assert!(
        ran.shown
            .contains("signed in to Google with the Google Cloud CLI"),
        "{}",
        ran.shown
    );
    assert!(!ran.shown.contains("OAuth client id"), "{}", ran.shown);
    assert!(
        home.gcloud_starts()
            .iter()
            .any(|start| start.contains("login")),
        "{:?}",
        home.gcloud_starts()
    );
    assert!(stand_in.bodies().is_empty(), "the stand-in was asked");
    assert!(!home.account().exists());
}

/// GOOGLE-12: the list of ways marks Google as held where a sign-in file is held, without starting the
/// Google Cloud CLI, even where a block names a project the CLI would be asked about. The stand-in CLI
/// gives no token, so a list that asked it would not mark the line, and would log a start.
///
/// Rejects a list that asks the CLI before looking at the file.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn the_way_list_marks_a_held_sign_in_without_asking_gcloud() {
    let home = Home::new("google-sign-in-list-held");
    let stand_in = StandIn::new();
    home.with_gcloud();
    home.hold(STORED_ID, STORED_SECRET);
    std::fs::write(
        home.path.join(".bravebot/settings.json"),
        format!(
            r#"{{"provider": {{"google-vertex": {{"options": {{"project": "{PROJECT}", "location": "global"}}}}}}}}"#
        ),
    )
    .expect("write settings");
    let mut command = in_a_sized_terminal(&["auth", "login"]);
    environment(&mut command, &home, &stand_in);
    let mut terminal = Terminal::start(command);
    assert!(
        terminal.shows("Enter select", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.press("\x1b");

    let ran = terminal.finish(BOUND);

    // Strip ANSI escape sequences and isolate the `google` row up to the footer so a badge on an
    // earlier or later row cannot satisfy the assertion.
    let mut clean = String::with_capacity(ran.shown.len());
    let mut chars = ran.shown.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for esc in chars.by_ref() {
                if esc.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c != '\r' {
            clean.push(c);
        }
    }
    let (_, after_google) = clean
        .split_once("\n    google")
        .unwrap_or_else(|| panic!("google row not listed: {clean}"));
    let google_entry = after_google
        .split_once("\n\n")
        .map_or(after_google, |(entry, _)| entry);
    assert!(google_entry.contains("(signed in)"), "{google_entry}");
    assert!(
        home.gcloud_starts().is_empty(),
        "the CLI was started: {:?}",
        home.gcloud_starts()
    );
}

/// CLI-23: a stored sign-in that cannot be read is reported by `auth status google` with what is
/// wrong with it, and not with the sentence that sends the person to this command.
///
/// Rejects a status that says only to run `auth status google`.
#[test]
fn status_says_why_an_unreadable_sign_in_file_cannot_be_read() {
    let home = Home::new("google-sign-in-status-unreadable");
    let stand_in = StandIn::new();
    home.write_account("this is not JSON");

    let (output, said) = bravebot(&home, &stand_in, &["auth", "status", "google"]);

    assert_ne!(output.status.code(), Some(0), "{said}");
    assert!(said.contains("the file is not valid JSON"), "{said}");
    assert!(
        !said.contains("auth status google"),
        "the sentence names the command that was run: {said}"
    );
}

/// GOOGLE-10, TS-002: where the sign-in file cannot be read, nothing typed at the question for a
/// client is refused with a way out, with the status 1, before any request, and the file and the
/// settings are left as they were.
///
/// Rejects a sign-in that goes on without a client, one that replaces the file, and one that
/// records a block for it.
#[test]
fn an_unreadable_sign_in_file_and_no_client_typed_is_refused_with_nothing_written() {
    let home = Home::new("google-sign-in-unreadable-no-client");
    let stand_in = StandIn::new();
    home.write_account("this is not JSON");
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("OAuth client id", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line("");

    let ran = terminal.finish(BOUND);

    assert_eq!(ran.code, Some(1), "{}", ran.shown);
    assert!(
        ran.shown.contains("stored Google sign-in cannot be read"),
        "{}",
        ran.shown
    );
    assert!(stand_in.bodies().is_empty(), "the stand-in was asked");
    assert_eq!(
        std::fs::read_to_string(home.account()).as_deref().ok(),
        Some("this is not JSON"),
        "the sign-in file was changed"
    );
    assert!(home.settings().is_none());
}

/// TS-002: an id that is not one word of printable characters is refused with the status 2, with no
/// request, and nothing written. The id is checked with the secret, so the secret is asked for first.
///
/// Rejects an id that is taken as it is, and a refusal that still goes on to the browser.
#[test]
fn a_client_id_that_is_not_one_word_is_refused_with_nothing_written() {
    let home = Home::new("google-sign-in-bad-id");
    let stand_in = StandIn::new();
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("OAuth client id", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line("not a client id");
    assert!(
        terminal.shows("Client secret", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.press(&format!("{CLIENT_SECRET}\r"));

    let ran = terminal.finish(BOUND);

    assert_eq!(ran.code, Some(2), "{}", ran.shown);
    assert!(
        ran.shown.contains("not an OAuth client id"),
        "{}",
        ran.shown
    );
    assert!(
        !ran.shown.contains("Waiting for the browser"),
        "{}",
        ran.shown
    );
    assert!(stand_in.bodies().is_empty(), "the stand-in was asked");
    assert!(!home.account().exists());
    assert!(home.settings().is_none());
}

/// TS-002: a secret that is not one word of printable characters is refused with the status 2, with
/// no request, and nothing written.
///
/// Rejects a secret that is taken as it is, and a refusal that still goes on to the browser.
#[test]
fn a_client_secret_that_is_not_one_word_is_refused_with_nothing_written() {
    let home = Home::new("google-sign-in-bad-secret");
    let stand_in = StandIn::new();
    let mut terminal = login(&home, &stand_in);
    assert!(
        terminal.shows("OAuth client id", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.type_line(CLIENT_ID);
    assert!(
        terminal.shows("Client secret", BOUND),
        "{}",
        terminal.shown.text()
    );
    terminal.press("not a secret\r");

    let ran = terminal.finish(BOUND);

    assert_eq!(ran.code, Some(2), "{}", ran.shown);
    assert!(ran.shown.contains("not a client secret"), "{}", ran.shown);
    assert!(
        !ran.shown.contains("Waiting for the browser"),
        "{}",
        ran.shown
    );
    assert!(stand_in.bodies().is_empty(), "the stand-in was asked");
    assert!(!home.account().exists());
    assert!(home.settings().is_none());
}
