//! BACKEND-64 through the built binary: the window of the model a session opens on is asked for
//! while the first frame is drawn, adopted when it arrives, and waited for by a turn that is sent
//! before it has.
//!
//! The gateway is a stand-in that holds its listing. A start that waited for the listing would never
//! draw while it is held, and a turn that did not would reach the gateway before the listing is
//! answered, so both are told from the order in which the gateway saw things and not from how long
//! anything took.
//!
//! The tests below `a_turn_sent_before_the_window_arrives_waits_for_it` are about the window kept
//! from an earlier session (also BACKEND-64): one that is fresh is adopted before the first frame,
//! ahead of the listing; one that is stale is not; a listing that answers with no window leaves
//! it as it was; a settings-stated budget outranks it as it outranks a live listing; and an
//! incognito session reads it but does not write one.
//!
//! These tests run on Linux and macOS, as `chatgpt_start.rs` does, since the home directory the
//! binary reads is set by `HOME` and a terminal is made with `script`.

#![cfg(any(target_os = "linux", target_os = "macos"))]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]

use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

mod chatgpt_run;
#[path = "../../agent/test-support/chatgpt_stand_in.rs"]
mod chatgpt_stand_in;
mod terminal;

use chatgpt_run::{Scratch, environment};
use chatgpt_stand_in::StandIn;
use terminal::{Terminal, in_a_sized_terminal};

/// The window the gateway states for its one model, which is not the default budget.
const WINDOW: u64 = 65_536;

/// What the gateway saw, in the order it saw it.
#[derive(Default)]
struct Seen {
    events: Vec<&'static str>,
    /// Whether the listing may be answered.
    released: bool,
}

/// A loopback gateway whose listing waits until it is released, or until a turn reaches it, or until
/// `at_most` has passed.
struct Gateway {
    base: String,
    seen: Arc<(Mutex<Seen>, Condvar)>,
}

impl Gateway {
    fn holding_its_listing(at_most: Duration) -> Self {
        Self::listening(at_most, true)
    }

    /// Like [`Self::holding_its_listing`], but the roster names no model at all, so nothing
    /// describes a window for `m`, which is still the model in force. A gateway naming `m` with
    /// the `context_length` field merely absent falls back to the assumed window instead of
    /// stating none, so leaving the model out is what reaches a listing that answers with no
    /// window (BACKEND-64).
    fn holding_its_listing_with_no_window(at_most: Duration) -> Self {
        Self::listening(at_most, false)
    }

    fn listening(at_most: Duration, states_a_window: bool) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let base = format!("http://{}", listener.local_addr().expect("an address"));
        let seen = Arc::new((Mutex::new(Seen::default()), Condvar::new()));
        std::thread::spawn({
            let seen = Arc::clone(&seen);
            move || {
                for stream in listener.incoming().flatten() {
                    let seen = Arc::clone(&seen);
                    std::thread::spawn(move || {
                        Self::answer(stream, &seen, at_most, states_a_window);
                    });
                }
            }
        });
        Self { base, seen }
    }

    fn answer(
        stream: std::net::TcpStream,
        seen: &Arc<(Mutex<Seen>, Condvar)>,
        at_most: Duration,
        states_a_window: bool,
    ) {
        let watched = stream.try_clone().expect("the connection");
        let mut reader = BufReader::new(stream);
        let mut request = String::new();
        if reader.read_line(&mut request).is_err() {
            return;
        }
        let mut length = 0_usize;
        let mut header = String::new();
        while matches!(reader.read_line(&mut header), Ok(read) if read > 2) {
            if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
            header.clear();
        }
        let mut body = vec![0_u8; length];
        let _ = std::io::Read::read_exact(&mut reader, &mut body);

        let (state, changed) = &**seen;
        let listing = request.starts_with("GET ") && request.contains("/models");
        let (status, text) = if listing {
            state
                .lock()
                .expect("what was seen")
                .events
                .push("listing asked");
            changed.notify_all();
            // Nothing more is sent on a request that has been read, so this read returns when the
            // client closes the connection, which a client that gave up on the listing does.
            std::thread::spawn({
                let seen = Arc::clone(seen);
                let mut watched = watched;
                move || {
                    let mut byte = [0_u8; 1];
                    if matches!(std::io::Read::read(&mut watched, &mut byte), Ok(0) | Err(_)) {
                        let (state, changed) = &*seen;
                        let mut held = state.lock().expect("what was seen");
                        if !held.events.contains(&"listing answered") {
                            held.events.push("listing abandoned");
                        }
                        drop(held);
                        changed.notify_all();
                    }
                }
            });
            let held = state.lock().expect("what was seen");
            let (mut held, _) = changed
                .wait_timeout_while(held, at_most, |held| {
                    !held.released
                        && !held.events.contains(&"turn sent")
                        && !held.events.contains(&"listing abandoned")
                })
                .expect("what was seen");
            held.events.push("listing answered");
            drop(held);
            changed.notify_all();
            (
                "200 OK",
                if states_a_window {
                    format!(r#"{{"data": [{{"id": "m", "context_length": {WINDOW}}}]}}"#)
                } else {
                    r#"{"data": []}"#.to_string()
                },
            )
        } else {
            state
                .lock()
                .expect("what was seen")
                .events
                .push("turn sent");
            changed.notify_all();
            (
                "500 Internal Server Error",
                r#"{"error": {"message": "a stand-in answers no chat"}}"#.to_string(),
            )
        };
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        let _ = reader.into_inner().write_all(response.as_bytes());
    }

    fn release(&self) {
        let (state, changed) = &*self.seen;
        state.lock().expect("what was seen").released = true;
        changed.notify_all();
    }

    fn events(&self) -> Vec<&'static str> {
        self.seen.0.lock().expect("what was seen").events.clone()
    }

    /// Whether the gateway has seen `event` before `bound` passes.
    fn saw(&self, event: &str, bound: Duration) -> bool {
        let stop = Instant::now() + bound;
        while Instant::now() < stop {
            if self.events().contains(&event) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }
}

/// A home whose only service is `gateway`, with its one model in force.
fn home_on(name: &str, gateway: &Gateway) -> Scratch {
    let home = Scratch::new(name);
    std::fs::write(
        home.path.join(".bravebot/settings.json"),
        format!(
            r#"{{"model": "held/m", "provider": {{"held": {{"options": {{"baseURL": "{}/v1"}}}}}}}}"#,
            gateway.base
        ),
    )
    .expect("write the settings");
    home
}

/// The id of the session a start resumes, so that the context has a measured size before any turn.
const RESUMED: &str = "window-lookup-session";

/// The size the resumed session's last request came to: half of [`WINDOW`], and past the default
/// budget, which a session that has not adopted the window draws as a full context.
const MEASURED: u64 = WINDOW / 2;

/// Store a session in the home's working directory whose last request came to `measured` tokens.
fn store_a_measured_session(home: &Scratch, measured: u64) {
    let work = home.path.join("work");
    let project = work.to_str().expect("utf-8");
    let key: String = project
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' => c,
            _ => '-',
        })
        .collect();
    let directory = home.path.join(".bravebot/sessions").join(key);
    std::fs::create_dir_all(&directory).expect("the sessions directory");
    let record = serde_json::json!({
        "id": RESUMED, "directory": project, "title": "earlier", "started": 1, "updated": 1,
        "front": "terminal",
        "conversation": {
            "messages": [{"role": "user", "content": "earlier"}],
            "context": "trusted",
            "measured": measured,
        },
    });
    std::fs::write(
        directory.join(format!("{RESUMED}.json")),
        record.to_string(),
    )
    .expect("write the record");
}

/// Seed `model-windows.json` in `home`'s state directory with a window kept for `model`, as an
/// earlier session's listing would have left it, reported `age` before now
/// ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)). Returns the text written, so a
/// test can assert the file still holds exactly this later.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn seed_kept_window(home: &Scratch, model: &str, window: u64, age: Duration) -> String {
    std::fs::create_dir_all(home.path.join(".bravebot")).expect("the state directory");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    let found = now.saturating_sub(age.as_secs());
    let text = format!(r#"{{"windows":{{"{model}":{{"window":{window},"found":{found}}}}}}}"#);
    std::fs::write(home.path.join(".bravebot/model-windows.json"), &text)
        .expect("seed the kept window");
    text
}

/// What `model-windows.json` in `home`'s state directory holds, or `None` where there is no such
/// file.
fn kept_window_file(home: &Scratch) -> Option<String> {
    std::fs::read_to_string(home.path.join(".bravebot/model-windows.json")).ok()
}

/// Whether `home`'s kept window file contains `needle` before `bound` passes.
///
/// Polled rather than read once: the write happens once the process has read the listing's
/// reply, which is after the gateway has seen itself send it.
fn kept_window_file_shows(home: &Scratch, needle: &str, bound: Duration) -> bool {
    let stop = Instant::now() + bound;
    while Instant::now() < stop {
        if kept_window_file(home).is_some_and(|text| text.contains(needle)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

/// BACKEND-64: the first frame is drawn while the window is still being asked for, and the window is
/// adopted on the pass of the loop it arrives, with no key pressed.
///
/// The session resumed has a last request of half the window, which the hint line states as a share
/// of the budget. Until the window arrives the budget is the default one, so the line reads a full
/// context, and once the window is adopted it reads half. Adoption says nothing else at a start
/// (the note that the budget moved is left for a model a person picks), so the reading is what shows
/// it.
///
/// The gateway answers its listing only when the test releases it, which is after the frame is on the
/// screen. A start that waited for the listing never draws, so the frame is not seen and the test
/// fails. The regressions it rejects are a start that holds the first frame for the service, and a
/// window asked for and never adopted, which leaves the reading on the default budget.
#[test]
fn a_session_draws_while_its_window_is_asked_for_and_takes_it_when_it_comes() {
    let gateway = Gateway::holding_its_listing(Duration::from_secs(60));
    let home = home_on("cli-window-lookup-frame", &gateway);
    store_a_measured_session(&home, MEASURED);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&["--resume", RESUMED, "--dangerously-skip-permissions"]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let drawn = terminal.shows("Brave Bot to do anything", Duration::from_secs(30));
    let asked = gateway.saw("listing asked", Duration::from_secs(5));
    let events_at_the_frame = gateway.events();
    let on_the_default_budget = terminal.shows("context ~100%", Duration::from_secs(30));
    gateway.release();
    // The hint line is redrawn as a diff, so only the changed cell (`50%  ·`) reaches the stream.
    let adopted = terminal.shows("50%  ·", Duration::from_secs(30));
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(
        drawn,
        "the first frame was not drawn while the listing was held: {}",
        ran.shown
    );
    assert!(asked, "the window was never asked for: {}", ran.shown);
    assert_eq!(
        events_at_the_frame,
        ["listing asked"],
        "the frame was drawn after the listing was answered or given up on"
    );
    assert!(
        on_the_default_budget,
        "the resumed session did not read against the default budget while the listing was held: {}",
        ran.shown
    );
    assert!(
        adopted,
        "the window the gateway stated was not adopted: {}",
        ran.shown
    );
}

/// BACKEND-64: a turn sent before the window has arrived waits for it. `-i` sends its prompt as the
/// first turn at once, while the listing is still held.
///
/// The gateway answers its listing when a turn reaches it, or after two seconds. A turn that does not
/// wait reaches it first, so the gateway sees the turn before the answer. The regression it rejects
/// is a turn sized against the default budget for want of a lookup that was on its way.
#[test]
fn a_turn_sent_before_the_window_arrives_waits_for_it() {
    let gateway = Gateway::holding_its_listing(Duration::from_secs(2));
    let home = home_on("cli-window-lookup-turn", &gateway);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&["-i", "hello", "--dangerously-skip-permissions"]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let sent = gateway.saw("turn sent", Duration::from_secs(60));
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(sent, "the turn never reached the gateway: {}", ran.shown);
    assert_eq!(
        gateway.events(),
        ["listing asked", "listing answered", "turn sent"],
        "{}",
        ran.shown
    );
}

/// A window kept for `held/m` that is neither [`WINDOW`] (what the gateway states) nor
/// [`bravebot_config::DEFAULT_CONTEXT_BUDGET`], so the three are told apart on the screen.
const KEPT_WINDOW: u64 = 48_000;

/// BACKEND-64: a window kept from an earlier session, reported within the last thirty days, is
/// adopted before the first frame is drawn, so a start on a slow service compacts against it
/// rather than the default while the listing is asked again, and the listing's own answer still
/// replaces it once it arrives.
///
/// The session resumed has a last request of half [`KEPT_WINDOW`]: against the default budget
/// that reads `context ~100%`, as the unkept case above shows; against the kept window it reads
/// `context 50%`. Seeing the second on the first frame is what shows the kept window was adopted
/// before anything was asked for. Once the listing answers, what is kept on disk is checked
/// instead of the screen: the hint line is redrawn as a diff, and a percentage that happens to
/// share a digit, or all of them, with the one it replaces may not be resent at all
/// ([`a_session_draws_while_its_window_is_asked_for_and_takes_it_when_it_comes`] picks `50%` for
/// its own second reading for the same reason), where the file is not.
#[test]
fn a_fresh_kept_window_is_used_while_the_listing_is_asked_again() {
    let measured = KEPT_WINDOW / 2;
    let gateway = Gateway::holding_its_listing(Duration::from_secs(60));
    let home = home_on("cli-window-lookup-kept-fresh", &gateway);
    seed_kept_window(
        &home,
        "held/m",
        KEPT_WINDOW,
        Duration::from_secs(24 * 60 * 60),
    );
    store_a_measured_session(&home, measured);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&["--resume", RESUMED, "--dangerously-skip-permissions"]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let drawn = terminal.shows("context 50%", Duration::from_secs(30));
    let asked = gateway.saw("listing asked", Duration::from_secs(5));
    let events_at_the_frame = gateway.events();
    gateway.release();
    let replaced = kept_window_file_shows(
        &home,
        &format!("\"window\":{WINDOW}"),
        Duration::from_secs(30),
    );
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(
        drawn,
        "the kept window was not adopted before the first frame: {}",
        ran.shown
    );
    assert!(asked, "the window was never asked for: {}", ran.shown);
    assert_eq!(
        events_at_the_frame,
        ["listing asked"],
        "the frame was drawn after the listing was answered or given up on"
    );
    assert!(
        replaced,
        "the listing's own window did not replace the kept one once it arrived: {:?}",
        kept_window_file(&home)
    );
}

/// BACKEND-64: a window kept more than thirty days ago is not used, and the default stands in
/// while the listing is asked again, the same as where nothing was ever kept.
///
/// The session resumed is measured the same as
/// [`a_fresh_kept_window_is_used_while_the_listing_is_asked_again`], half [`KEPT_WINDOW`], which
/// would read `context 50%` were the stale entry honoured. Reading `context ~100%` instead, the
/// same the unkept case reads, is what shows it was not.
#[test]
fn a_kept_window_older_than_thirty_days_is_not_used() {
    let measured = KEPT_WINDOW / 2;
    let gateway = Gateway::holding_its_listing(Duration::from_secs(60));
    let home = home_on("cli-window-lookup-kept-expired", &gateway);
    seed_kept_window(
        &home,
        "held/m",
        KEPT_WINDOW,
        Duration::from_secs(31 * 24 * 60 * 60),
    );
    store_a_measured_session(&home, measured);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&["--resume", RESUMED, "--dangerously-skip-permissions"]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let on_the_default_budget = terminal.shows("context ~100%", Duration::from_secs(30));
    gateway.release();
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(
        on_the_default_budget,
        "a kept window older than thirty days was used instead of the default: {}",
        ran.shown
    );
}

/// BACKEND-64: a listing that answers with no window for `held/m` leaves what was kept for it
/// from an earlier session as it was, rather than erasing it.
///
/// The session resumed is measured the same as
/// [`a_fresh_kept_window_is_used_while_the_listing_is_asked_again`], so the first frame reads
/// `context 50%` against the kept window. Adopting a listing that names no window drops the
/// budget to the default, which the same measure reads as `~100%`, and `keep_window` runs right
/// after `adopt_window` in the same pass (`bravebot_tui::app::models::adopt_listing`), so seeing
/// that reading is the signal that the write this test rejects, had it happened, already would
/// have. The fault this rejects: writing on every listing answered regardless of what it said,
/// which drops a kept figure other requests still confirm the moment one quiet listing leaves
/// the model out. The file is checked against exactly what was seeded, pinning the key `held/m`
/// and not only a substring of the window.
#[test]
fn a_listing_with_no_window_leaves_the_kept_entry_as_it_was() {
    let measured = KEPT_WINDOW / 2;
    let gateway = Gateway::holding_its_listing_with_no_window(Duration::from_secs(60));
    let home = home_on("cli-window-lookup-kept-no-window", &gateway);
    let seeded = seed_kept_window(
        &home,
        "held/m",
        KEPT_WINDOW,
        Duration::from_secs(24 * 60 * 60),
    );
    store_a_measured_session(&home, measured);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&["--resume", RESUMED, "--dangerously-skip-permissions"]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let drawn = terminal.shows("context 50%", Duration::from_secs(30));
    gateway.release();
    // `measured` is exactly `DEFAULT_CONTEXT_BUDGET`, so the hint line reads `~100%` once the
    // budget falls back to it; the digits differ from `50%`, so the diffed redraw sends them.
    let fell_back_to_the_default = terminal.shows("~100%", Duration::from_secs(30));
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(
        drawn,
        "the kept window was not adopted before the first frame: {}",
        ran.shown
    );
    assert!(
        fell_back_to_the_default,
        "a listing with no window did not drop the budget to the default: {}",
        ran.shown
    );
    assert_eq!(
        kept_window_file(&home),
        Some(seeded),
        "a listing with no window changed the entry kept for held/m"
    );
}

/// BACKEND-64, BACKEND-14: a budget set by hand (`BRAVEBOT_CONTEXT_BUDGET`) outranks a fresher
/// kept window, as it already outranks a live listing's own figure: both are adopted through
/// `Config::adopt_window`, which this setting turns into a no-op regardless of what it is asked
/// to adopt.
///
/// The session resumed has a last request of half the chosen budget, 6,000 against 12,000, which
/// reads `context 50%`. Against the fresher kept window, 48,000, the same count would read
/// `context 12%`, and that is never shown, before the listing answers or after.
#[test]
fn a_budget_set_by_hand_outranks_a_fresher_kept_window() {
    const CHOSEN: u64 = 12_000;
    let measured = CHOSEN / 2;
    let gateway = Gateway::holding_its_listing(Duration::from_secs(60));
    let home = home_on("cli-window-lookup-kept-outranked", &gateway);
    seed_kept_window(
        &home,
        "held/m",
        KEPT_WINDOW,
        Duration::from_secs(24 * 60 * 60),
    );
    store_a_measured_session(&home, measured);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&["--resume", RESUMED, "--dangerously-skip-permissions"]);
    environment(&mut command, &home, &stand_in);
    command.env("BRAVEBOT_CONTEXT_BUDGET", CHOSEN.to_string());
    let terminal = Terminal::start(command);

    let drawn = terminal.shows("context 50%", Duration::from_secs(30));
    gateway.release();
    let answered = gateway.saw("listing answered", Duration::from_secs(30));
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(
        drawn,
        "the kept window stood against the budget set by hand: {}",
        ran.shown
    );
    assert!(answered, "the listing never answered: {}", ran.shown);
    assert!(
        !ran.shown.contains("context 12%"),
        "the kept window reached the budget at some point: {}",
        ran.shown
    );
}

/// BACKEND-64, INCOG-5: an incognito session reads a window an earlier, ordinary session kept,
/// exactly as [BACKEND-63](../../../docs/specs/backends.md#BACKEND-63)'s kept refusal is read in
/// one.
///
/// The seeded file is the same one
/// [`a_fresh_kept_window_is_used_while_the_listing_is_asked_again`] writes by hand to stand in
/// for what an earlier ordinary session would have left; this run is the one that is incognito.
#[test]
fn an_incognito_session_reads_a_window_an_earlier_session_kept() {
    let measured = KEPT_WINDOW / 2;
    let gateway = Gateway::holding_its_listing(Duration::from_secs(60));
    let home = home_on("cli-window-lookup-kept-incognito-read", &gateway);
    seed_kept_window(
        &home,
        "held/m",
        KEPT_WINDOW,
        Duration::from_secs(24 * 60 * 60),
    );
    store_a_measured_session(&home, measured);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&[
        "--resume",
        RESUMED,
        "--incognito",
        "--dangerously-skip-permissions",
    ]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let drawn = terminal.shows("context 50%", Duration::from_secs(30));
    gateway.release();
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(
        drawn,
        "an incognito session did not read the window an earlier session kept: {}",
        ran.shown
    );
}

/// BACKEND-64, INCOG-5: an incognito session writes no kept window, the same as the kept
/// refusal of BACKEND-63 ([`INCOG-5`](../../../docs/specs/incognito.md#INCOG-5)).
///
/// The gateway states [`WINDOW`] for `held/m`, which a session that could write one would keep.
///
/// The write this rejects happens once the process has read the listing's reply, after the
/// gateway has already marked it answered, so a wait bounded only by that event would pass on a
/// write that simply had not landed yet. An ordinary (non-incognito) run of the same start is
/// made first, polled with [`kept_window_file_shows`] until it finds the write that run makes:
/// `bound` is how long that write has ever needed to land by. The incognito run below polls for
/// the same length before the absence is checked, so it is given as long to write as a write has
/// ever taken, and not a moment less.
#[test]
fn an_incognito_session_writes_no_kept_window() {
    let bound = Duration::from_secs(10);

    let ordinary_gateway = Gateway::holding_its_listing(Duration::from_secs(2));
    let ordinary_home = home_on("cli-window-lookup-kept-ordinary-control", &ordinary_gateway);
    let ordinary_stand_in = StandIn::new(vec![]);
    let mut ordinary_command =
        in_a_sized_terminal(&["-i", "hello", "--dangerously-skip-permissions"]);
    environment(&mut ordinary_command, &ordinary_home, &ordinary_stand_in);
    let ordinary_terminal = Terminal::start(ordinary_command);
    let wrote = kept_window_file_shows(&ordinary_home, "held/m", bound);
    let ordinary_ran = ordinary_terminal.finish(Duration::from_millis(200));
    assert!(
        wrote,
        "an ordinary session never wrote a kept window within {bound:?}: {}",
        ordinary_ran.shown
    );

    let gateway = Gateway::holding_its_listing(Duration::from_secs(2));
    let home = home_on("cli-window-lookup-kept-incognito-write", &gateway);
    let stand_in = StandIn::new(vec![]);
    let mut command = in_a_sized_terminal(&[
        "-i",
        "hello",
        "--incognito",
        "--dangerously-skip-permissions",
    ]);
    environment(&mut command, &home, &stand_in);
    let terminal = Terminal::start(command);

    let answered = gateway.saw("listing answered", Duration::from_secs(60));
    let wrote_while_incognito = kept_window_file_shows(&home, "held/m", bound);
    let ran = terminal.finish(Duration::from_millis(200));

    assert!(answered, "the listing never answered: {}", ran.shown);
    assert!(
        !wrote_while_incognito,
        "an incognito session wrote a kept window within the bound an ordinary one needed: {}",
        ran.shown
    );
    assert_eq!(
        kept_window_file(&home),
        None,
        "an incognito session wrote a kept window"
    );
}
