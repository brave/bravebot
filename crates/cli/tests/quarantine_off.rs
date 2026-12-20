//! What the built binary does with the quarantine setting and flag: a one-shot run, a session in
//! lines in a background process, and an incognito run each take the value from the home settings
//! file or from `--dangerously-disable-quarantine`, say so, store it in the record they write, and a
//! resume keeps the stored value.
//!
//! [QUARANTINE-2], [QUARANTINE-3], [QUARANTINE-6] and [QUARANTINE-7] are properties of the wiring
//! between the entry point, the plain client, the one-shot run and the record, which the pure
//! helpers (`quarantine_off_line`, `quarantine_off_of`) cannot show: a call site that passes `false`
//! leaves every helper test green.
//!
//! A foreground `--plain` session keeps no record (it has no session id), so the plain client's
//! record and resume are driven through the background host, which runs the same `plain::hosted`.
//!
//! [QUARANTINE-2]: ../../../docs/specs/quarantine-off.md
//! [QUARANTINE-3]: ../../../docs/specs/quarantine-off.md
//! [QUARANTINE-6]: ../../../docs/specs/quarantine-off.md
//! [QUARANTINE-7]: ../../../docs/specs/quarantine-off.md
#![cfg(unix)]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

#[expect(
    dead_code,
    reason = "open_files.rs is shared by several test binaries, and this one uses only bind_mock_server"
)]
#[path = "../../agent/test-support/open_files.rs"]
mod open_files;

/// What a session with quarantine off says about it, as the English catalog words it.
const NOTICE: &str = "Quarantine is off in this session";

/// The one tool of the three a session with quarantine on offers that the planner is not offered
/// with it off (QUARANTINE-3).
const A_PROCESSOR_TOOL: &str = "vet_content";

const OFF: &str = r#"{"quarantine": {"enabled": false}}"#;
const ON: &str = r#"{"quarantine": {"enabled": true}}"#;

const SESSION_ID: &str = "3f2a9c1e-7b44-4d0e-9a51-0c6d2b8e4f10";

const AT_A_GATEWAY: &[(&str, &str)] = &[
    ("SERVICES_KEY_AICHAT", "a-services-key"),
    ("BRAVE_SERVICES_KEY_ID", "a-key-id"),
    ("BRAVE_AI_CHAT_ENDPOINT", "http://127.0.0.1:1"),
    ("OPENROUTER_API_KEY", "a-token"),
];

/// A home with a directory to work in, under `/tmp` so that a background session's socket path fits
/// in `sun_path`.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = PathBuf::from(format!(
            "/tmp/bbqo-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        drop(std::fs::remove_dir_all(&path));
        std::fs::create_dir_all(path.join("work")).unwrap();
        Self(path)
    }

    fn work(&self) -> PathBuf {
        self.0.join("work")
    }

    /// Write the home settings file: the gateway's provider, and `extra` merged over it.
    fn settings(&self, gateway: &Gateway, extra: &str) {
        let mut settings: serde_json::Value = serde_json::from_str(&settings_for(gateway)).unwrap();
        let extra: serde_json::Value = serde_json::from_str(extra).unwrap();
        for (key, value) in extra.as_object().unwrap() {
            settings[key] = value.clone();
        }
        std::fs::create_dir_all(self.0.join(".bravebot")).unwrap();
        std::fs::write(self.0.join(".bravebot/settings.json"), settings.to_string()).unwrap();
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// A background process that is killed where a failed assertion leaves it running.
struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

struct Gateway {
    port: u16,
    asked: mpsc::Receiver<String>,
}

fn http(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} \r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn streamed(reply: &str) -> String {
    let chunk = |delta: &str| {
        format!(
            r#"data: {{"id": "one", "object": "chat.completion.chunk", "model": "reasons-only", "choices": [{delta}]}}"#
        )
    };
    let words = chunk(&format!(
        r#"{{"index": 0, "delta": {{"role": "assistant", "content": "{reply}"}}}}"#
    ));
    let ending = chunk(r#"{"index": 0, "delta": {}, "finish_reason": "stop"}"#);
    let body = format!("{words}\n\n{ending}\n\ndata: [DONE]\n\n");
    format!(
        "HTTP/1.1 200 \r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// One gateway on loopback offering one model that takes tools, answering every chat request with
/// `reply`, streamed where the request asked for a stream.
fn a_gateway_answering(reply: &'static str) -> Gateway {
    let listing = r#"{"data": [{"id": "reasons-only", "context_length": 262144, "supported_parameters": ["tools"]}]}"#;
    let listener = open_files::bind_mock_server();
    let port = listener.local_addr().unwrap().port();
    let (sender, asked) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            drop(reader.read_line(&mut request));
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
            drop(reader.read_exact(&mut body));
            let answer = if request.starts_with("GET") {
                http(200, listing)
            } else {
                let body = String::from_utf8_lossy(&body).into_owned();
                let answer = if body.contains(r#""stream":true"#) {
                    streamed(reply)
                } else {
                    http(
                        200,
                        &format!(
                            r#"{{"id": "one", "object": "chat.completion", "model": "reasons-only", "choices": [{{"index": 0, "message": {{"role": "assistant", "content": "{reply}"}}, "finish_reason": "stop"}}]}}"#
                        ),
                    )
                };
                drop(sender.send(body));
                answer
            };
            drop(stream.write_all(answer.as_bytes()));
            drop(stream.flush());
        }
    });
    Gateway { port, asked }
}

fn settings_for(gateway: &Gateway) -> String {
    format!(
        r#"{{
            "provider": {{
                "openrouter": {{
                    "env": ["OPENROUTER_API_KEY"],
                    "options": {{"baseURL": "http://127.0.0.1:{}/api/v1", "maxRetries": 2}}
                }}
            }},
            "model": "openrouter/reasons-only"
        }}"#,
        gateway.port
    )
}

/// Every chat request the gateway has been sent since the last call, oldest first.
fn requests(gateway: &Gateway) -> Vec<String> {
    let mut bodies = Vec::new();
    while let Ok(body) = gateway.asked.recv_timeout(Duration::from_millis(500)) {
        bodies.push(body);
    }
    bodies
}

fn bravebot_command(home: &Home) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bravebot"));
    command
        .env_clear()
        .env("HOME", &home.0)
        .env("BRAVEBOT_LOCALE", "en-US")
        .env("OLLAMA_HOST", "127.0.0.1:1")
        .env("BRAVEBOT_LM_STUDIO_HOST", "127.0.0.1:1")
        .env("LLAMA_ARG_PORT", "1")
        .env("BRAVEBOT_USAGE_PING", "0")
        .envs(AT_A_GATEWAY.iter().copied())
        .current_dir(home.work())
        .stdin(Stdio::null());
    command
}

/// What a one-shot run said and wrote.
struct Ran {
    output: Output,
    stdout: String,
    stderr: String,
}

impl Ran {
    /// The session the result object names, or `None` where it is null.
    fn session(&self) -> Option<String> {
        let marker = r#""session":"#;
        let (_, rest) = self.stdout.split_once(marker)?;
        rest.strip_prefix('"')?
            .split('"')
            .next()
            .map(str::to_string)
    }
}

/// A one-shot run in the home's work directory with the result object asked for.
fn run(home: &Home, arguments: &[&str]) -> Ran {
    let output = bravebot_command(home)
        .arg("--json")
        .args(arguments)
        .output()
        .unwrap();
    Ran {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        output,
    }
}

/// The saved record of the session `id`, as it is on disk.
fn record_of(home: &Home, id: &str) -> serde_json::Value {
    fn find(path: &Path, name: &str) -> Option<PathBuf> {
        for entry in std::fs::read_dir(path).ok()? {
            let path = entry.ok()?.path();
            if path.is_dir() {
                if let Some(found) = find(&path, name) {
                    return Some(found);
                }
            } else if path.file_name().is_some_and(|file| file == name) {
                return Some(path);
            }
        }
        None
    }
    let file = find(&home.0.join(".bravebot/sessions"), &format!("{id}.json"));
    assert!(file.is_some(), "no record for {id}");
    serde_json::from_slice(&std::fs::read(file.unwrap()).unwrap()).unwrap()
}

/// Whether a record says quarantine was off. A record with quarantine on does not state the key.
fn off_in(record: &serde_json::Value) -> bool {
    record
        .get("quarantine_off")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

fn the_files_under(path: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(the_files_under(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// Whether the planner was offered the tools that open a held reference.
fn offered_the_processor_tools(request: &str) -> bool {
    request.contains(A_PROCESSOR_TOOL)
}

/// A one-shot run says the notice on stderr, stores `"quarantine_off": true` in its record and puts
/// no processor tool in front of the planner; the same run without the home setting does none of
/// the three. The wiring is `with_quarantine_off` on the one-shot task and `quarantine_off_for` at
/// its handle. Rejects: a call site that passes `false`, which the pure helpers cannot see.
#[test]
fn a_one_shot_run_with_the_home_setting_off_says_so_stores_it_and_one_without_does_not() {
    let gateway = a_gateway_answering("a reply");
    let off = Home::new();
    off.settings(&gateway, OFF);
    let on = Home::new();
    on.settings(&gateway, "{}");

    let ran = run(&off, &["-p", "say something"]);
    assert_eq!(ran.output.status.code(), Some(0), "{}", ran.stderr);
    assert!(ran.stderr.contains(NOTICE), "no notice: {}", ran.stderr);
    let id = ran.session().unwrap();
    assert!(
        record_of(&off, &id)["quarantine_off"] == true,
        "{}",
        record_of(&off, &id)
    );
    let sent = requests(&gateway);
    assert!(!sent.is_empty(), "the turn never reached the gateway");
    assert!(
        sent.iter().all(|body| !offered_the_processor_tools(body)),
        "the turn was run with quarantine on"
    );

    let ran = run(&on, &["-p", "say something"]);
    assert_eq!(ran.output.status.code(), Some(0), "{}", ran.stderr);
    assert!(!ran.stderr.contains(NOTICE), "{}", ran.stderr);
    let id = ran.session().unwrap();
    assert!(!off_in(&record_of(&on, &id)), "{}", record_of(&on, &id));
    let sent = requests(&gateway);
    assert!(
        sent.iter().any(|body| offered_the_processor_tools(body)),
        "the control run did not offer the processor tools, so the check above shows nothing"
    );
}

/// A continued one-shot run keeps the value its record holds, whatever the home setting says on the
/// day: an off record continued with the setting back on is off again (notice, record still true,
/// no processor tool), and an on record continued with the setting off stays on. Rejects: a
/// continuation that reads today's setting, and one that stores `false` over a stored `true`.
#[test]
fn a_continued_one_shot_run_keeps_the_value_its_record_holds() {
    let gateway = a_gateway_answering("a reply");

    let home = Home::new();
    home.settings(&gateway, OFF);
    let first = run(&home, &["-p", "FIRST"]);
    assert_eq!(first.output.status.code(), Some(0), "{}", first.stderr);
    let id = first.session().unwrap();
    assert!(off_in(&record_of(&home, &id)));
    let _ = requests(&gateway);

    home.settings(&gateway, ON);
    let second = run(&home, &["--resume", &id, "-p", "SECOND"]);
    assert_eq!(second.output.status.code(), Some(0), "{}", second.stderr);
    assert_eq!(second.session(), Some(id.clone()), "{}", second.stdout);
    assert!(
        second.stderr.contains(NOTICE),
        "no notice on a continued off session: {}",
        second.stderr
    );
    let record = record_of(&home, &id);
    assert_eq!(record["turns"], 2, "{record}");
    assert!(off_in(&record), "the continuation lost the value: {record}");
    let sent = requests(&gateway);
    assert!(!sent.is_empty());
    assert!(
        sent.iter().all(|body| !offered_the_processor_tools(body)),
        "the continued turn was run with quarantine on"
    );

    let home = Home::new();
    home.settings(&gateway, "{}");
    let first = run(&home, &["-p", "FIRST"]);
    assert_eq!(first.output.status.code(), Some(0), "{}", first.stderr);
    let id = first.session().unwrap();
    let _ = requests(&gateway);

    home.settings(&gateway, OFF);
    let second = run(&home, &["--resume", &id, "-p", "SECOND"]);
    assert_eq!(second.output.status.code(), Some(0), "{}", second.stderr);
    assert!(
        !second.stderr.contains(NOTICE),
        "a continued on session said it was off: {}",
        second.stderr
    );
    let record = record_of(&home, &id);
    assert_eq!(record["turns"], 2, "{record}");
    assert!(!off_in(&record), "the continuation turned it off: {record}");
    let sent = requests(&gateway);
    assert!(
        sent.iter().any(|body| offered_the_processor_tools(body)),
        "the continued turn was run with quarantine off"
    );
}

/// An incognito run started with the home setting off has quarantine off (the notice is said and
/// the planner is offered no processor tool) and writes no record: nothing at all is written under
/// `.bravebot/sessions`. Rejects: an incognito start that ignores the setting, and one that stores
/// the value somewhere because it has no record to put it in.
#[test]
fn an_incognito_run_with_the_home_setting_off_says_so_and_writes_no_record() {
    let gateway = a_gateway_answering("a reply");
    let home = Home::new();
    home.settings(&gateway, OFF);

    let ran = run(&home, &["--incognito", "-p", "private"]);

    assert_eq!(ran.output.status.code(), Some(0), "{}", ran.stderr);
    assert!(ran.stderr.contains(NOTICE), "no notice: {}", ran.stderr);
    assert!(ran.stdout.contains(r#""session":null"#), "{}", ran.stdout);
    let sent = requests(&gateway);
    assert!(!sent.is_empty(), "the turn never reached the gateway");
    assert!(
        sent.iter().all(|body| !offered_the_processor_tools(body)),
        "the incognito turn was run with quarantine on"
    );
    let sessions = home.0.join(".bravebot/sessions");
    let written = the_files_under(&sessions);
    assert!(
        written.is_empty(),
        "an incognito run wrote under {sessions:?}: {written:?}"
    );
}

/// `--dangerously-disable-quarantine` on a one-shot run with no settings key turns quarantine off
/// for it (notice, `"quarantine_off": true`, no processor tool), and it outranks a home `true`.
/// Rejects: a flag taken out of the arguments and then not acted on.
#[test]
fn the_disable_flag_turns_quarantine_off_for_a_one_shot_run_with_no_settings_key() {
    let gateway = a_gateway_answering("a reply");
    for settings in ["{}", ON] {
        let home = Home::new();
        home.settings(&gateway, settings);

        let ran = run(&home, &["--dangerously-disable-quarantine", "-p", "go"]);

        assert_eq!(ran.output.status.code(), Some(0), "{}", ran.stderr);
        assert!(
            ran.stderr.contains(NOTICE),
            "{settings}: no notice: {}",
            ran.stderr
        );
        let id = ran.session().unwrap();
        let record = record_of(&home, &id);
        assert!(off_in(&record), "{settings}: {record}");
        let sent = requests(&gateway);
        assert!(!sent.is_empty());
        assert!(
            sent.iter().all(|body| !offered_the_processor_tools(body)),
            "{settings}: the turn was run with quarantine on"
        );
    }
}

/// The flag beside a way of carrying on a session that exists is refused with the flag named,
/// nothing is sent, and the record is as it was, whichever side of the task the way is on.
/// Rejects: a flag ignored silently beside `--resume`, which a person who typed it would read as
/// quarantine being off.
#[test]
fn the_disable_flag_beside_a_resume_is_refused_naming_the_flag() {
    let gateway = a_gateway_answering("a reply");
    let home = Home::new();
    home.settings(&gateway, "{}");
    let first = run(&home, &["-p", "FIRST"]);
    let id = first.session().unwrap();
    let before = record_of(&home, &id);
    let _ = requests(&gateway);

    for typed in [
        vec![
            "--dangerously-disable-quarantine",
            "--resume",
            &id,
            "-p",
            "more",
        ],
        vec![
            "--resume",
            &id,
            "-p",
            "more",
            "--dangerously-disable-quarantine",
        ],
        vec![
            "-p",
            "more",
            "--continue",
            "--dangerously-disable-quarantine",
        ],
    ] {
        let ran = run(&home, &typed);

        assert_eq!(
            ran.output.status.code(),
            Some(2),
            "{typed:?}: {}",
            ran.stdout
        );
        let said = format!("{}{}", ran.stdout, ran.stderr);
        assert!(
            said.contains("--dangerously-disable-quarantine"),
            "{typed:?}: the refusal does not name the flag: {said}"
        );
        assert!(!said.contains(NOTICE), "{typed:?}: {said}");
    }
    assert!(
        requests(&gateway).is_empty(),
        "a refused line sent a request"
    );
    assert_eq!(
        record_of(&home, &id),
        before,
        "a refused line changed the record"
    );
}

/// Run `--plain` in a terminal of its own (the `script` program), type `answers`, and return what
/// the terminal showed once it contains `until` or the run ends, stopping the run after 60 seconds.
fn plain_in_a_terminal(home: &Home, arguments: &[&str], answers: &str, until: &str) -> String {
    let mut terminal = Command::new("script");
    terminal
        .env_clear()
        .env("HOME", &home.0)
        .env("BRAVEBOT_LOCALE", "en-US")
        .env("OLLAMA_HOST", "127.0.0.1:1")
        .env("BRAVEBOT_LM_STUDIO_HOST", "127.0.0.1:1")
        .env("LLAMA_ARG_PORT", "1")
        .env("BRAVEBOT_USAGE_PING", "0")
        .envs(AT_A_GATEWAY.iter().copied())
        .current_dir(home.work());
    if cfg!(target_os = "linux") {
        let command = std::iter::once(format!("'{}'", env!("CARGO_BIN_EXE_bravebot")))
            .chain(arguments.iter().map(|argument| argument.to_string()))
            .collect::<Vec<_>>()
            .join(" ");
        terminal.args(["-qec", &command, "/dev/null"]);
    } else {
        terminal
            .args(["-q", "/dev/null", env!("CARGO_BIN_EXE_bravebot")])
            .args(arguments);
    }
    let mut child = terminal
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(answers.as_bytes()).unwrap();
    // The BSD `script` sends the end of the input into the terminal as soon as its own stdin
    // closes, ahead of a line the run has not read yet, so the input is held open there.
    if cfg!(target_os = "linux") {
        drop(input);
    } else {
        std::mem::forget(input);
    }
    let (sender, received) = mpsc::channel::<Vec<u8>>();
    for mut stream in [
        Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>,
        Box::new(child.stderr.take().unwrap()) as Box<dyn Read + Send>,
    ] {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(read) = stream.read(&mut chunk) {
                if read == 0 || sender.send(chunk[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    drop(sender);
    let mut shown = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while !shown.contains(until) && std::time::Instant::now() < deadline {
        match received.recv_timeout(Duration::from_millis(50)) {
            Ok(bytes) => shown.push_str(&String::from_utf8_lossy(&bytes)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(child.kill());
    drop(child.wait());
    shown
}

/// `--plain` in the foreground with the home setting off says the notice in the transcript, after
/// the startup question is answered; with the setting absent it says nothing about quarantine.
/// Nothing is stored here, since a foreground session in lines has no record. Rejects: a plain
/// client that decides the value and never says it.
#[test]
fn a_plain_session_with_the_home_setting_off_says_so_in_its_transcript_and_one_without_does_not() {
    let gateway = a_gateway_answering("all done");

    let home = Home::new();
    home.settings(&gateway, OFF);
    let shown = plain_in_a_terminal(&home, &["--plain"], "n\nhello\n", NOTICE);
    assert!(shown.contains(NOTICE), "no notice: {shown}");

    // The control runs until the model's reply is shown, which is after the point where the notice
    // would have been said.
    let home = Home::new();
    home.settings(&gateway, "{}");
    let shown = plain_in_a_terminal(&home, &["--plain"], "n\nhello\n", "all done");
    assert!(
        !shown.contains(NOTICE),
        "a session with quarantine on said it was off: {shown}"
    );
    assert!(!shown.is_empty(), "the control session said nothing at all");
}

/// A background session in lines, which is the plain client's `begin` with a record kept.
struct Plain {
    host: Host,
    socket: PathBuf,
}

/// Start the host for `SESSION_ID` with `first_prompt`, as `attach` does.
fn a_host(home: &Home, first_prompt: &str) -> Plain {
    let job = home.0.join(format!(".bravebot/jobs/{SESSION_ID}"));
    std::fs::create_dir_all(&job).unwrap();
    std::fs::write(job.join("first-prompt"), first_prompt).unwrap();
    drop(std::fs::remove_file(job.join("attach.sock")));
    let mut command = bravebot_command(home);
    let host = command
        .args(["__bg-host", SESSION_ID])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let host = Host(host);
    let socket = job.join("attach.sock");
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while !socket.exists() {
        assert!(std::time::Instant::now() < until, "the host never listened");
        std::thread::sleep(Duration::from_millis(50));
    }
    Plain { host, socket }
}

fn a_token(socket: &Path) -> String {
    std::fs::read_to_string(socket.with_file_name("attach.token"))
        .unwrap()
        .trim()
        .to_string()
}

/// Read what an attached terminal is shown until it contains any one of `wanted`.
fn shown_until_any(seen: &mut BufReader<UnixStream>, wanted: &[&str]) -> String {
    let mut transcript = String::new();
    let mut chunk = [0u8; 1024];
    while !wanted.iter().any(|text| transcript.contains(text)) {
        let read = match seen.read(&mut chunk) {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            other => other.unwrap(),
        };
        assert!(
            read > 0,
            "the session ended before {wanted:?}: {transcript}"
        );
        transcript.push_str(&String::from_utf8_lossy(&chunk[..read]));
    }
    transcript
}

/// Attach a terminal to the host.
fn attached(plain: &Plain) -> (UnixStream, BufReader<UnixStream>) {
    let mut terminal = UnixStream::connect(&plain.socket).unwrap();
    terminal
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    writeln!(terminal, "{}\nattach", a_token(&plain.socket)).unwrap();
    let seen = BufReader::new(terminal.try_clone().unwrap());
    (terminal, seen)
}

/// Run the first turn of a new background session in lines: the startup question is answered `n`
/// and the gateway's reply is waited for. Returns everything the terminal was shown and the body
/// of the request the turn made. The host is stopped after.
fn a_first_turn(home: &Home, gateway: &Gateway) -> (String, String) {
    let mut plain = a_host(home, "fix the build");
    let (mut terminal, mut seen) = attached(&plain);
    let mut shown = shown_until_any(&mut seen, &["trust this directory?"]);
    // The question is drawn a moment before the session reads an answer to it, and a line sent in
    // that moment is refused, so it is sent again.
    loop {
        writeln!(terminal, "n").unwrap();
        let more = shown_until_any(&mut seen, &["all done", "Not sent"]);
        shown.push_str(&more);
        if more.contains("all done") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let request = gateway.asked.recv_timeout(Duration::from_secs(60)).unwrap();
    drop(seen);
    drop(terminal);
    stop(home, &mut plain);
    (shown, request)
}

fn stop(home: &Home, plain: &mut Plain) {
    let stopped = bravebot_command(home)
        .args(["sessions", "stop", SESSION_ID.get(..8).unwrap()])
        .output()
        .unwrap();
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    plain.host.0.wait().unwrap();
}

/// Start the stopped session again, as `attach` does, and send it one reply. Returns everything the
/// terminal was shown up to the reply's answer, and the body of the request the reply made.
fn a_second_turn(home: &Home, gateway: &Gateway) -> (String, String) {
    let mut plain = a_host(home, "");
    let (terminal, mut seen) = attached(&plain);
    let mut shown = shown_until_any(&mut seen, &["earlier conversation (1 turn)"]);
    // Idle with nothing to start with, so a reply is the next prompt.
    let until = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let mut stream = UnixStream::connect(&plain.socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        write!(stream, "{}\nreply\nand the tests\n", a_token(&plain.socket)).unwrap();
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer).unwrap();
        if answer.trim() == "ok" {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "the reply was never taken: {answer}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let request = gateway.asked.recv_timeout(Duration::from_secs(60)).unwrap();
    shown.push_str(&shown_until_any(&mut seen, &["all done"]));
    drop(seen);
    drop(terminal);
    // The record is written after the reply is shown.
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while record_of(home, SESSION_ID)["turns"].as_u64() < Some(2) {
        assert!(
            std::time::Instant::now() < until,
            "the second turn was never recorded"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    stop(home, &mut plain);
    (shown, request)
}

/// A session in lines in a background process opened with the home setting off says so to the
/// terminal attached to it, stores `"quarantine_off": true` in the record it keeps through
/// `Kept::opening`, and offers the planner no processor tool; the same session without the setting
/// does none of the three. Rejects: `Kept::opening` handed `false`, and a `Running` built without
/// the value.
#[test]
fn a_session_in_lines_with_the_home_setting_off_says_so_and_stores_it_and_one_without_does_not() {
    let gateway = a_gateway_answering("all done");

    let home = Home::new();
    home.settings(&gateway, OFF);
    let (shown, request) = a_first_turn(&home, &gateway);
    assert!(shown.contains(NOTICE), "no notice: {shown}");
    let record = record_of(&home, SESSION_ID);
    assert_eq!(record["turns"], 1, "{record}");
    assert!(off_in(&record), "the record does not say it: {record}");
    assert!(
        !offered_the_processor_tools(&request),
        "the turn was run with quarantine on"
    );

    let home = Home::new();
    home.settings(&gateway, "{}");
    let (shown, request) = a_first_turn(&home, &gateway);
    assert!(!shown.contains(NOTICE), "{shown}");
    let record = record_of(&home, SESSION_ID);
    assert_eq!(record["turns"], 1, "{record}");
    assert!(!off_in(&record), "{record}");
    assert!(
        offered_the_processor_tools(&request),
        "the control turn did not offer the processor tools, so the check above shows nothing"
    );
}

/// A session in lines started again from its record keeps the value the record holds: an off record
/// resumed with the setting back on says so again, stays `true` in the record and offers no
/// processor tool; an on record resumed with the setting off says nothing, stays on in the record
/// and offers the tools. Rejects: a resume that reads today's setting, and a resume that keeps the
/// value in memory but stores `false`.
#[test]
fn a_session_in_lines_started_again_keeps_the_value_its_record_holds() {
    let gateway = a_gateway_answering("all done");

    let home = Home::new();
    home.settings(&gateway, OFF);
    let _ = a_first_turn(&home, &gateway);
    assert!(off_in(&record_of(&home, SESSION_ID)));
    home.settings(&gateway, ON);
    let (shown, request) = a_second_turn(&home, &gateway);
    assert!(
        shown.contains(NOTICE),
        "no notice on a resumed off session: {shown}"
    );
    let record = record_of(&home, SESSION_ID);
    assert_eq!(record["turns"], 2, "{record}");
    assert!(off_in(&record), "the resume lost the value: {record}");
    assert!(
        !offered_the_processor_tools(&request),
        "the resumed turn was run with quarantine on"
    );

    let home = Home::new();
    home.settings(&gateway, "{}");
    let _ = a_first_turn(&home, &gateway);
    assert!(!off_in(&record_of(&home, SESSION_ID)));
    home.settings(&gateway, OFF);
    let (shown, request) = a_second_turn(&home, &gateway);
    assert!(
        !shown.contains(NOTICE),
        "a resumed on session said it was off: {shown}"
    );
    let record = record_of(&home, SESSION_ID);
    assert_eq!(record["turns"], 2, "{record}");
    assert!(!off_in(&record), "the resume turned it off: {record}");
    assert!(
        offered_the_processor_tools(&request),
        "the resumed turn was run with quarantine off"
    );
}
