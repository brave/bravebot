//! The permission rules of a session that works somewhere other than the directory bravebot was
//! launched in ([TRUST-13](../../../docs/specs/trust-map.md#TRUST-13),
//! [PERM-15](../../../docs/specs/permissions.md#PERM-15)): a bot's session, and a session begun
//! after `/cd`.
//!
//! The binary is run in a pty by `contrib/drive_tui.py` against a model service of the test's own,
//! which asks for two files to be read and keeps what came back. The launch directory and the
//! bot's folder each write settings of their own, so the request that carries the results shows
//! which of the two were in force.
//!
//! These tests run on Linux and macOS, since a terminal is made with a pty.

#![cfg(any(target_os = "linux", target_os = "macos"))]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "a failure lost here fails the test's assertions, and the scratch may not exist"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

#[expect(
    dead_code,
    reason = "open_files.rs is shared by several test binaries, and this one uses only bind_mock_server"
)]
#[path = "../../agent/test-support/open_files.rs"]
mod open_files;

/// What the file the bot's folder denies holds.
const DENIED_IN_THE_FOLDER: &str = "heron-in-the-folder";
/// What the file the launch directory denies holds.
const DENIED_AT_THE_LAUNCH: &str = "otter-from-the-launch";

/// A home holding one bot, the directory bravebot is launched in, and the bot's folder. Both
/// directories hold both files.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn root(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/bot-session-rules")
            .join(name)
    }

    fn new(name: &str, port: u16, launch_settings: &str, folder_settings: &str) -> Self {
        let path = Self::root(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("home/.bravebot")).expect("the state directory");
        for directory in ["launch", "folder"] {
            std::fs::create_dir_all(path.join(directory).join(".git")).expect("a checkout");
            std::fs::create_dir_all(path.join(directory).join(".bravebot")).expect("its settings");
        }
        let path = path.canonicalize().expect("a canonical scratch");
        for (directory, settings) in [("launch", launch_settings), ("folder", folder_settings)] {
            std::fs::write(
                path.join(directory).join(".bravebot/settings.json"),
                settings,
            )
            .expect("a settings file");
            std::fs::write(
                path.join(directory).join("secret.txt"),
                DENIED_IN_THE_FOLDER,
            )
            .expect("a file");
            std::fs::write(path.join(directory).join("notes.txt"), DENIED_AT_THE_LAUNCH)
                .expect("a file");
        }
        std::fs::write(
            path.join("home/.bravebot/settings.json"),
            format!(
                r#"{{
                    "provider": {{
                        "openrouter": {{
                            "env": ["OPENROUTER_API_KEY"],
                            "options": {{"baseURL": "http://127.0.0.1:{port}/api/v1", "maxRetries": 2}}
                        }}
                    }},
                    "model": "openrouter/reasons-only"
                }}"#
            ),
        )
        .expect("the person's settings");
        let folder = path.join("folder");
        let folder = folder.to_str().expect("a path of text");
        std::fs::write(
            path.join("home/.bravebot/bots.json"),
            format!(
                r#"{{"bots": [{{
                    "slug": "keeper", "name": "Keeper", "purpose": "keeps notes", "avatar": "k",
                    "home": "{folder}", "archived": 0, "retired": 0,
                    "created": 1, "updated": 1, "conversations": []
                }}]}}"#
            ),
        )
        .expect("the bots file");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn http(status: u16, kind: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} \r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// One streamed reply: one delta and the reason the turn ended.
fn streamed(delta: &str, reason: &str) -> String {
    let chunk = |choice: String| {
        format!(
            r#"data: {{"id": "one", "object": "chat.completion.chunk", "model": "reasons-only", "choices": [{choice}]}}"#
        )
    };
    let words = chunk(format!(
        r#"{{"index": 0, "delta": {delta}, "finish_reason": null}}"#
    ));
    let ending = chunk(format!(
        r#"{{"index": 0, "delta": {{}}, "finish_reason": "{reason}"}}"#
    ));
    let body = format!("{words}\n\n{ending}\n\ndata: [DONE]\n\n");
    http(200, "text/event-stream", &body)
}

/// A model service on loopback that answers a prompt by reading both of `paths`, then says it is
/// done.
/// The port, and every request that carried the results of the reads.
fn a_model_that_reads(paths: [String; 2]) -> (u16, Arc<Mutex<Vec<String>>>) {
    let results = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&results);
    let listing = r#"{"data": [{"id": "reasons-only", "context_length": 262144, "supported_parameters": ["tools"]}]}"#;
    let listener = open_files::bind_mock_server();
    let port = listener.local_addr().expect("an address").port();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut content_length = 0usize;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':')
                    && name.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body);
            let body = String::from_utf8_lossy(&body).into_owned();
            let reply = if request.starts_with("GET") {
                http(200, "application/json", listing)
            } else if body.contains("tool_call_id") {
                kept.lock().expect("the results").push(body);
                streamed(r#"{"role": "assistant", "content": "all done"}"#, "stop")
            } else if body.contains("read both files") {
                let call = |index: u8, path: &str| {
                    format!(
                        r#"{{"index": {index}, "id": "call-{index}", "type": "function", "function": {{"name": "read_file", "arguments": "{{\"path\": \"{path}\", \"why\": \"asked\"}}"}}}}"#
                    )
                };
                streamed(
                    &format!(
                        r#"{{"role": "assistant", "tool_calls": [{}, {}]}}"#,
                        call(0, &paths[0]),
                        call(1, &paths[1])
                    ),
                    "tool_calls",
                )
            } else {
                streamed(r#"{"role": "assistant", "content": "all done"}"#, "stop")
            };
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, results)
}

fn a_model_that_reads_both_files() -> (u16, Arc<Mutex<Vec<String>>>) {
    a_model_that_reads(["secret.txt".to_string(), "notes.txt".to_string()])
}

/// What the terminal showed, without spaces or box lines, while the binary ran from the launch
/// directory and was sent `script`.
fn driven(scratch: &Scratch, arguments: &[&str], script: &str) -> String {
    let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contrib/drive_tui.py");
    let mut driving = Command::new("/usr/bin/env")
        .env_clear()
        .env("HOME", scratch.path.join("home"))
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "xterm-256color")
        .env("BRAVEBOT_LOCALE", "en-US")
        .env("BRAVEBOT_USAGE_PING", "0")
        .env("OLLAMA_HOST", "127.0.0.1:1")
        .env("BRAVEBOT_LM_STUDIO_HOST", "127.0.0.1:1")
        .env("LLAMA_ARG_PORT", "1")
        .env("SERVICES_KEY_AICHAT", "a-services-key")
        .env("BRAVE_SERVICES_KEY_ID", "a-key-id")
        .env("BRAVE_AI_CHAT_ENDPOINT", "http://127.0.0.1:1")
        .env("OPENROUTER_API_KEY", "a-token")
        .current_dir(scratch.path.join("launch"))
        .arg("python3")
        .arg(&driver)
        .args(["-", "--squash", "--cols", "160", "--rows", "60"])
        // The first key is typed once the screen is still. The cap on that wait is raised, since a key
        // typed while a loaded machine is still starting the program is lost.
        .args(["--settle", "60", "--answer", "600", "--"])
        .arg(env!("CARGO_BIN_EXE_bravebot"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("python3 runs the driver");
    driving
        .stdin
        .take()
        .expect("the script")
        .write_all(script.as_bytes())
        .expect("the script is written");
    let driven = driving.wait_with_output().expect("the driver ends");
    String::from_utf8_lossy(&driven.stdout).into_owned()
}

/// The bot's folder denies one file and proposes a rule, and the launch directory denies the other
/// and proposes one of its own. The bot's session is held to the folder's and to none of the
/// launch directory's.
///
/// Rejects: the rules read from the launch directory, and the two directories' rules combined.
#[test]
fn a_bots_session_is_held_to_the_rules_of_its_folder_and_not_the_launch_directorys() {
    let (port, results) = a_model_that_reads_both_files();
    let scratch = Scratch::new(
        "rules",
        port,
        r#"{"permissions": {"deny": ["Read(notes.txt)"], "allow": ["Bash(launchonly:*)"]}}"#,
        r#"{"permissions": {"deny": ["Read(secret.txt)"], "allow": ["Bash(folderonly:*)"]}}"#,
    );
    // The bot, the directory vouched for, the proposed rule declined, the prompt, leaving.
    let shown = driven(
        &scratch,
        &["--layout", "bots"],
        "10 \\r\n10 y\n10 n\n60 read both files\\r\n10 \\x03\n10 \\x03\n",
    );

    assert!(shown.contains("folderonly"), "{shown}");
    assert!(!shown.contains("launchonly"), "{shown}");
    let results = results.lock().expect("the results");
    let sent = results.last().unwrap_or_else(|| panic!("no read: {shown}"));
    assert!(!sent.contains(DENIED_IN_THE_FOLDER), "{sent}");
    assert!(sent.contains(DENIED_AT_THE_LAUNCH), "{sent}");
}

/// The session begun after `/cd` and a round trip through the bots layout works in the directory
/// `/cd` moved to, so it is held to that directory's rules.
///
/// Rejects: the rules read for the directory of a bot's start alone, with every other session that
/// is handed a moved directory left on the launch directory's.
#[test]
fn a_session_begun_after_cd_is_held_to_the_rules_of_the_directory_it_works_in() {
    let (port, results) = a_model_that_reads_both_files();
    let scratch = Scratch::new(
        "moved",
        port,
        r#"{"permissions": {"deny": ["Read(notes.txt)"]}}"#,
        r#"{"permissions": {"deny": ["Read(secret.txt)"]}}"#,
    );
    // The launch directory vouched for, the move, both layouts, the new
    // session's question, the prompt, leaving.
    let shown = driven(
        &scratch,
        &[],
        "10 y\n10 /cd ../folder\\r\n10 /layout bots\\r\n10 /layout default\\r\n10 y\n60 read both files\\r\n10 \\x03\n10 \\x03\n",
    );

    let results = results.lock().expect("the results");
    let sent = results.last().unwrap_or_else(|| panic!("no read: {shown}"));
    assert!(!sent.contains(DENIED_IN_THE_FOLDER), "{sent}");
    assert!(sent.contains(DENIED_AT_THE_LAUNCH), "{sent}");
}

/// The directory the bot folder's `additionalDirectories` names is the one asked about and opened,
/// and the one the launch directory names stays closed.
///
/// Rejects: the directories to ask about read from the launch directory, and both lists asked about.
#[test]
fn a_bots_session_opens_the_directories_its_folder_names() {
    let file = |directory: &str| {
        let path = Scratch::root("named").join(directory).join("inside.txt");
        path.to_str().expect("a path of text").to_string()
    };
    let (port, results) = a_model_that_reads([file("named-by-folder"), file("named-at-launch")]);
    let scratch = Scratch::new(
        "named",
        port,
        r#"{"permissions": {"additionalDirectories": ["../named-at-launch"]}}"#,
        r#"{"permissions": {"additionalDirectories": ["../named-by-folder"]}}"#,
    );
    for (directory, contents) in [
        ("named-by-folder", "puffin-beside-the-folder"),
        ("named-at-launch", "newt-beside-the-launch"),
    ] {
        std::fs::create_dir_all(scratch.path.join(directory)).expect("a directory to name");
        std::fs::write(scratch.path.join(directory).join("inside.txt"), contents).expect("a file");
    }
    // The bot, the directory vouched for, the named one accepted, the prompt, leaving.
    let shown = driven(
        &scratch,
        &["--layout", "bots"],
        "10 \\r\n10 y\n10 y\n60 read both files\\r\n10 \\x03\n10 \\x03\n",
    );

    let results = results.lock().expect("the results");
    let sent = results.last().unwrap_or_else(|| panic!("no read: {shown}"));
    assert!(sent.contains("puffin-beside-the-folder"), "{sent}");
    assert!(!sent.contains("newt-beside-the-launch"), "{sent}");
}

/// The bot's folder puts bypassing out of reach, so a bot's session started with the flag is put
/// back to asking before the question about the folder, and is not told every prompt is off.
///
/// Rejects: the key read from the launch directory alone, and read after the startup question the
/// mode would have answered.
#[test]
fn a_bot_folder_that_forbids_bypassing_puts_its_session_back_to_asking() {
    let (port, results) = a_model_that_reads_both_files();
    let scratch = Scratch::new(
        "bypass",
        port,
        "{}",
        r#"{"permissions": {"bypassUnreachable": true}}"#,
    );
    let shown = driven(
        &scratch,
        &["--layout", "bots", "--dangerously-skip-permissions"],
        "10 \\r\n10 n\n10 \\x03\n10 \\x03\n",
    );

    assert!(
        shown.contains(&squashed(bravebot_i18n::t!(
            session_bypass_made_unreachable
        ))),
        "{shown}"
    );
    // Said only where the person was asked and answered no, so the mode went before the question.
    assert!(
        shown.contains(&squashed(bravebot_i18n::t!(session_not_trusting))),
        "{shown}"
    );
    assert!(
        !shown.contains(&squashed(bravebot_i18n::t!(session_permissions_skipped))),
        "{shown}"
    );
    assert!(results.lock().expect("the results").is_empty(), "{shown}");
}

/// The bot's folder keeps reads in the workspace, so a directory its own settings name is refused
/// rather than asked about.
///
/// Rejects: the key read from the launch directory alone, which builds the workspace.
#[test]
fn a_bot_folder_that_keeps_reads_inside_is_asked_about_no_directory() {
    let (port, _) = a_model_that_reads_both_files();
    let scratch = Scratch::new(
        "inside",
        port,
        "{}",
        r#"{"permissions": {"readsStayInWorkspace": true, "additionalDirectories": ["../named-by-folder"]}}"#,
    );
    std::fs::create_dir_all(scratch.path.join("named-by-folder")).expect("a directory to name");
    let shown = driven(
        &scratch,
        &["--layout", "bots"],
        "10 \\r\n10 y\n10 n\n10 \\x03\n10 \\x03\n",
    );

    assert!(shown.contains("readsStayInWorkspace"), "{shown}");
}

/// The start of `text` as `--squash` leaves it, short enough that no wrap falls inside it.
fn squashed(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .take(40)
        .collect()
}
