//! INPUT-33 and #3846 on a real pty: the keyboard query the session asks before its first frame.
//!
//! Each test starts a small Python program that makes a pty, starts this test binary on it as its
//! controlling terminal, and answers the query as one kind of terminal would. The binary runs the
//! ignored test below, which asks through `enhanced_keys` and `terminal_answers_queries` and prints
//! what it was told.

use super::super::terminal::{KEYBOARD_QUERY_BOUND, enhanced_keys, terminal_answers_queries};
use std::time::{Duration, Instant};

/// Starts the program it is given on a pty, answers the keyboard query the way its first argument
/// names, then types `z`, and prints what the program wrote, how many times it was asked, and
/// `exit <code>`. Prints `hung` where the program had not ended twenty seconds after it started.
const DRIVER: &str = r#"
import os, pty, select, signal, sys, time

mode, argv = sys.argv[1], sys.argv[2:]
child, master = pty.fork()
if child == 0:
    if mode == "stdin-not-the-terminal":
        devnull = os.open(os.devnull, os.O_RDONLY)
        os.dup2(devnull, 0)
        os.close(devnull)
    os.execv(argv[0], argv)

QUERY = b"\x1b[?u\x1b[c"
FLAGS = b"\x1b[?1u"
ATTRIBUTES = b"\x1b[?62c"
END = b"z"
ANSWERS = {
    "supported": [FLAGS + ATTRIBUTES],
    "supported-in-pieces": [FLAGS[:3], FLAGS[3:] + ATTRIBUTES],
    "a-key-before-the-answer": [b"x" + FLAGS + ATTRIBUTES],
    "a-key-after-the-answer": [FLAGS + ATTRIBUTES + b"y"],
    "unsupported": [ATTRIBUTES],
    "a-reply-cut-short": [b"\x1b[?"],
    "nothing": [],
    "late": [],
    "stdin-not-the-terminal": [],
}[mode]


def say(piece):
    try:
        os.write(master, piece)
    except OSError:
        pass


def read_for(seconds):
    global written
    end = time.time() + seconds
    while time.time() < end:
        if select.select([master], [], [], 0.01)[0]:
            try:
                data = os.read(master, 65536)
            except OSError:
                return
            if not data:
                return
            written += data


written, answered, deadline = b"", False, time.time() + 20
while True:
    if time.time() > deadline:
        os.kill(child, signal.SIGKILL)
        os.waitpid(child, 0)
        print("hung")
        sys.stdout.write(written.decode(errors="replace"))
        sys.exit(0)
    if select.select([master], [], [], 0.01)[0]:
        try:
            data = os.read(master, 65536)
        except OSError:
            break
        if not data:
            break
        written += data
    if not answered and QUERY in written:
        answered = True
        for at, piece in enumerate(ANSWERS):
            if at:
                time.sleep(0.05)
            say(piece)
        if mode == "late":
            read_for(1.5)
            say(FLAGS + ATTRIBUTES)
        if mode != "a-reply-cut-short":
            read_for(0.2)
            say(END)

_, status = os.waitpid(child, 0)
sys.stdout.write(written.decode(errors="replace"))
sys.stdout.write("\nqueries %d\n" % written.count(QUERY))
sys.stdout.write("exit %d\n" % os.waitstatus_to_exitcode(status))
"#;

const CHILD: &str = "app::tests::keyboard_query::a_child_that_asks_the_keyboard_query_on_its_pty";

const ASKED: &str = "keyboard-query-asked: ";

/// Set for the driver, and through it the child, so that the child run by hand on a person's own
/// terminal asks it nothing.
const DRIVEN: &str = "BRAVEBOT_KEYBOARD_QUERY_DRIVEN";

const END: char = 'z';

/// How long the child waits for the driver's `z` after the query, which bounds a run where the
/// driver never types it.
const KEPT_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug)]
struct Asked {
    enhanced: bool,
    answered: bool,
    answered_alike_again: bool,
    settings_before: String,
    settings_after: String,
    kept: String,
    took: Duration,
    queries: usize,
}

/// Runs the child on a pty whose terminal answers as `mode` says, and reads back what it printed.
fn asked_on_a_pty(mode: &str) -> Asked {
    // The program started is this test binary, the one that is already running and is being tested,
    // so nothing here is decided by a path that anything else could have put in its place.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().expect("this test binary");
    let output = std::process::Command::new("/usr/bin/python3")
        .args(["-I", "-c", DRIVER, mode])
        .arg(exe)
        .args([
            "--ignored",
            "--exact",
            "--nocapture",
            "--test-threads=1",
            CHILD,
        ])
        .env(DRIVEN, "1")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("python runs the driver");
    let said = String::from_utf8_lossy(&output.stdout).replace('\r', "");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !said.lines().any(|line| line == "hung"),
        "{mode}: the keyboard query never returned: {said}{stderr}"
    );
    let last = |name: &str| {
        said.lines()
            .rev()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or_else(|| panic!("{mode}: the driver printed no {name:?}: {said}{stderr}"))
    };
    assert_eq!(
        last("exit "),
        "0",
        "{mode}: the child did not pass: {said}{stderr}"
    );
    let queries = last("queries ").parse().expect("a count of queries");
    // libtest prints the test's name and then what the test printed on the same line.
    let lines: Vec<&str> = said
        .lines()
        .filter_map(|line| Some(line.split_once(ASKED)?.1))
        .collect();
    let &[line] = lines.as_slice() else {
        panic!("{mode}: the child said {lines:?} about the query: {said}{stderr}")
    };
    let (fields, kept) = line
        .split_once(" kept=")
        .unwrap_or_else(|| panic!("{mode}: no kept in {line:?}"));
    let field = |name: &str| {
        fields
            .split_whitespace()
            .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("{mode}: no {name} in {line:?}"))
    };
    let flag = |name: &str| field(name) == "true";
    let settings_before = field("before");
    assert!(
        !matches!(settings_before, "" | "none"),
        "{mode}: the child could not read its terminal's settings: {line:?}"
    );
    assert!(
        !settings_before
            .split(',')
            .any(|setting| setting.starts_with('?')),
        "{mode}: `stty -a` did not show every setting raw mode changes: {line:?}"
    );
    Asked {
        enhanced: flag("enhanced"),
        answered: flag("answered"),
        answered_alike_again: flag("again"),
        settings_before: settings_before.to_owned(),
        settings_after: field("after").to_owned(),
        kept: kept.to_owned(),
        took: Duration::from_millis(field("ms").parse().expect("a count of milliseconds")),
        queries,
    }
}

/// Room for a loaded runner past the query's own wait, and well under the twenty seconds after
/// which the driver calls the query hung.
fn bound_with_room() -> Duration {
    KEYBOARD_QUERY_BOUND * 3
}

/// The terminal settings raw mode changes, as `stty -a` names them on both Linux and macOS.
const RAW_MODE_CHANGES: [&str; 16] = [
    "icanon", "isig", "iexten", "echo", "echonl", "icrnl", "ixon", "opost", "brkint", "istrip",
    "inlcr", "igncr", "parmrk", "ignbrk", "parenb", "cs8",
];

/// Each setting raw mode changes on the controlling terminal, with a `-` where it is off.
///
/// Compared rather than all of `stty -g`, which also carries state the kernel keeps for itself,
/// such as the `PENDIN` bit macOS sets when line editing comes back on.
fn terminal_settings() -> Option<String> {
    let tty = std::fs::File::open("/dev/tty").ok()?;
    let output = std::process::Command::new("/bin/stty")
        .arg("-a")
        .stdin(tty)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    let words: Vec<&str> = printed.split_whitespace().collect();
    let settings: Vec<String> = RAW_MODE_CHANGES
        .iter()
        .map(|name| {
            if words.contains(name) {
                (*name).to_owned()
            } else if words.contains(&format!("-{name}").as_str()) {
                format!("-{name}")
            } else {
                format!("?{name}")
            }
        })
        .collect();
    Some(settings.join(","))
}

/// Asks the query twice on the pty the driver started it on, reads the keys typed until the
/// driver's `z`, and prints what came back. Run only by the tests below, which read what it prints.
#[test]
#[ignore = "run on a pty by the keyboard query tests in this module"]
fn a_child_that_asks_the_keyboard_query_on_its_pty() {
    use ratatui::crossterm::event::{self, Event, KeyCode};
    use ratatui::crossterm::terminal::{disable_raw_mode, enable_raw_mode};

    if std::env::var_os(DRIVEN).is_none() {
        return;
    }
    let before = terminal_settings();
    let asked = Instant::now();
    let enhanced = enhanced_keys();
    let took = asked.elapsed();
    let answered = terminal_answers_queries();
    let after = terminal_settings();
    let answered_alike_again =
        enhanced_keys() == enhanced && terminal_answers_queries() == answered;

    let mut kept = String::new();
    let raw = enable_raw_mode().is_ok();
    let until = Instant::now() + KEPT_WAIT;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || !event::poll(left).unwrap_or(false) {
            break;
        }
        match event::read() {
            Ok(Event::Key(key)) => match key.code {
                KeyCode::Char(END) => break,
                KeyCode::Char(typed) => kept.push(typed),
                _ => {}
            },
            Ok(_) => {}
            Err(_) => break,
        }
    }
    if raw {
        let _ = disable_raw_mode();
    }

    let shown =
        |settings: Option<String>| settings.map_or("none".to_owned(), |s| s.trim().to_owned());
    println!(
        "{ASKED}enhanced={enhanced} answered={answered} again={answered_alike_again} \
         before={} after={} ms={} kept={kept}",
        shown(before),
        shown(after),
        took.as_millis()
    );
}

/// A terminal that understands disambiguated keys says so, and the session asks for them.
#[test]
fn a_terminal_that_reports_its_flags_is_asked_for_disambiguated_keys() {
    let asked = asked_on_a_pty("supported");

    assert!(asked.answered, "{asked:?}");
    assert!(asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
}

/// The answer is asked for once and kept, so asking again writes no second query.
#[test]
fn a_second_ask_is_answered_without_asking_the_terminal_again() {
    let asked = asked_on_a_pty("supported");

    assert_eq!(asked.queries, 1, "{asked:?}");
    assert!(asked.answered_alike_again, "{asked:?}");
}

/// The reply in two reads, split inside the flags sequence, is read as one reply.
#[test]
fn a_reply_split_across_two_reads_is_read_whole() {
    let asked = asked_on_a_pty("supported-in-pieces");

    assert!(asked.answered, "{asked:?}");
    assert!(asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
}

/// A key that arrives ahead of the reply is not taken by the query: it is still there to be read.
#[test]
fn a_key_typed_before_the_reply_is_kept() {
    let asked = asked_on_a_pty("a-key-before-the-answer");

    assert!(asked.answered, "{asked:?}");
    assert!(asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
    assert_eq!(asked.kept, "x", "{asked:?}");
}

/// A key that arrives in the same read as the reply, after it, is not taken with the reply.
#[test]
fn a_key_typed_after_the_reply_is_kept() {
    let asked = asked_on_a_pty("a-key-after-the-answer");

    assert!(asked.answered, "{asked:?}");
    assert!(asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
    assert_eq!(asked.kept, "y", "{asked:?}");
}

/// A terminal that answers only the device attributes request answered, and does not understand
/// disambiguated keys, so the session does not ask for them.
#[test]
fn a_terminal_that_answers_only_its_attributes_is_not_asked_for_disambiguated_keys() {
    let asked = asked_on_a_pty("unsupported");

    assert!(asked.answered, "{asked:?}");
    assert!(!asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
}

/// A reply that stops partway through a sequence is no answer, and the query still ends at the
/// bound.
#[test]
fn a_reply_cut_short_counts_as_unanswered() {
    let asked = asked_on_a_pty("a-reply-cut-short");

    assert!(!asked.answered, "{asked:?}");
    assert!(!asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
    assert!(asked.took >= KEYBOARD_QUERY_BOUND, "{asked:?}");
    assert!(asked.took < bound_with_room(), "{asked:?}");
    assert_eq!(asked.kept, "", "{asked:?}");
}

/// A terminal that answers nothing counts as one that does not answer, is not asked for
/// disambiguated keys, and is not asked again.
#[test]
fn a_terminal_that_answers_nothing_counts_as_unanswered() {
    let asked = asked_on_a_pty("nothing");

    assert!(!asked.answered, "{asked:?}");
    assert!(!asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
    assert_eq!(asked.queries, 1, "{asked:?}");
    assert!(asked.took >= KEYBOARD_QUERY_BOUND, "{asked:?}");
    assert!(asked.took < bound_with_room(), "{asked:?}");
}

/// A reply that comes after the bound is not waited for, and is not read as keys when it comes.
#[test]
fn a_reply_after_the_bound_is_not_waited_for_or_typed() {
    let asked = asked_on_a_pty("late");

    assert!(!asked.answered, "{asked:?}");
    assert!(!asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
    assert!(asked.took >= KEYBOARD_QUERY_BOUND, "{asked:?}");
    assert!(asked.took < bound_with_room(), "{asked:?}");
    assert_eq!(asked.kept, "", "{asked:?}");
}

/// Where stdin is not the terminal and `/dev/tty` is, the query ends, counts as unanswered, and is
/// not asked again.
///
/// On macOS the event reader cannot be set up on `/dev/tty` and every poll fails at once, so the
/// query ends at once rather than at the bound. The regression this rejects is the query polling
/// again after each failure, which never ended, so a test that began a session from a child with
/// stdin at `/dev/null` ran until it was killed. On Linux the reader is set up, nothing answers,
/// and the query waits out the bound.
#[test]
fn a_query_whose_poll_fails_ends_and_counts_as_unanswered() {
    let asked = asked_on_a_pty("stdin-not-the-terminal");

    assert!(!asked.answered, "{asked:?}");
    assert!(!asked.enhanced, "{asked:?}");
    assert_eq!(
        asked.settings_after, asked.settings_before,
        "the query left the terminal changed: {asked:?}"
    );
    assert_eq!(asked.queries, 1, "{asked:?}");
    assert!(asked.took < bound_with_room(), "{asked:?}");
    if cfg!(target_os = "macos") {
        assert!(asked.took < KEYBOARD_QUERY_BOUND, "{asked:?}");
    } else {
        assert!(asked.took >= KEYBOARD_QUERY_BOUND, "{asked:?}");
    }
}
