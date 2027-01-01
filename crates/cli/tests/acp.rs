//! `bravebot acp` run as a process: an editor starts the built binary and speaks the Agent Client
//! Protocol to it (CLI-39, docs/specs/acp.md).
//!
//! The loop and every clause of ACP-1 to ACP-8 are the ones `crates/ui-bridge/tests/acp.rs` pins
//! in process. What these tests add is the entry point: the command is dispatched rather than taken
//! as a task, nothing the command line does before it reaches standard output, and an answer that
//! an editor gives or never gives has the same effect when the program is started this way.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../../tui/src/undo_endpoint.rs"]
mod endpoint;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A home and a project directory under this crate's build directory, emptied first.
fn scratch(name: &str) -> (PathBuf, PathBuf) {
    let home = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-scratch")
        .join(format!("acp-subcommand-{name}"));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("project");
    std::fs::create_dir_all(home.join(".bravebot")).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    (
        std::fs::canonicalize(&home).unwrap(),
        std::fs::canonicalize(&project).unwrap(),
    )
}

/// `bravebot` with `arguments`, in `project`, with `home` as the person's.
fn bravebot(home: &Path, project: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bravebot"));
    command.args(arguments);
    in_home(command, home, project)
}

/// `command` run in `project`, with `home` as the person's and its standard streams piped.
fn in_home(mut command: Command, home: &Path, project: &Path) -> Command {
    command
        .current_dir(project)
        .env("HOME", home)
        .env_remove("BRAVEBOT_HOME")
        .env("USERPROFILE", home)
        .env_remove(bravebot_agent::home::STATE_VARIABLE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// A running `bravebot acp` and the lines it has written to standard output.
struct Editor {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    seen: Vec<Value>,
    cursor: usize,
    next: u64,
}

impl Editor {
    fn start(mut command: Command) -> Self {
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (sent, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if sent.send(line).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            seen: Vec::new(),
            cursor: 0,
            next: 0,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// The next message matching `wanted`. Each line is checked to be one JSON value, since
    /// standard output holds nothing else (ACP-6).
    fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        let until = Instant::now() + endpoint::LIMIT * 2;
        loop {
            while self.cursor < self.seen.len() {
                self.cursor += 1;
                if wanted(&self.seen[self.cursor - 1]) {
                    return self.seen[self.cursor - 1].clone();
                }
            }
            let wait = until.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(wait.max(Duration::from_millis(1)))
                .unwrap_or_else(|_| panic!("never arrived: {:#?}", self.seen));
            let message: Value = serde_json::from_str(&line)
                .unwrap_or_else(|_| panic!("a line of standard output that is not JSON: {line:?}"));
            self.seen.push(message);
        }
    }

    fn response(&mut self, id: u64) -> Value {
        self.until(|message| message["id"] == json!(id) && message.get("method").is_none())
    }

    fn session(&mut self, project: &Path) -> String {
        let id = self.request("session/new", json!({"cwd": project, "mcpServers": []}));
        self.response(id)["result"]["sessionId"]
            .as_str()
            .expect("a session")
            .to_string()
    }

    fn prompt(&mut self, session: &str, words: &str) -> u64 {
        self.request(
            "session/prompt",
            json!({"sessionId": session, "prompt": [{"type": "text", "text": words}]}),
        )
    }

    /// Answer the next permission request with `option`, whether or not it was offered.
    fn answer_next(&mut self, option: &str) -> Value {
        let asked = self.until(|message| message["method"] == "session/request_permission");
        self.send(&json!({"jsonrpc": "2.0", "id": asked["id"],
            "result": {"outcome": {"outcome": "selected", "optionId": option}}}));
        asked
    }

    /// Close standard input and wait for the program to end, answering what it wrote to standard
    /// output after the last line this had read, and what it wrote to standard error.
    fn finish(mut self) -> (std::process::ExitStatus, Vec<String>, String) {
        drop(self.stdin.take());
        let until = Instant::now() + endpoint::LIMIT * 2;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < until, "the program did not end");
            std::thread::sleep(Duration::from_millis(20));
        };
        let rest = self.lines.iter().collect();
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut self.child.stderr.take().unwrap(), &mut stderr).unwrap();
        (status, rest, stderr)
    }
}

/// Write the settings file that makes `endpoint` the model, and return its path.
fn settings_for(home: &Path, endpoint: &str) -> PathBuf {
    let file = home.join("acp-settings.json");
    let settings = json!({"model": "acp-test/test", "provider": {"acp-test": {
        "options": {"baseURL": endpoint}, "models": {"test": {}}
    }}});
    std::fs::write(&file, settings.to_string()).unwrap();
    file
}

/// CLI-39: the command answers `initialize` on standard output with one line, and the answer is
/// the one `bravebot-acp` gives, with no model, credential or settings file in the home.
#[test]
fn acp_answers_initialize_with_one_json_line_and_nothing_else() {
    let (home, project) = scratch("initialize");
    let mut editor = Editor::start(bravebot(&home, &project, &["acp"]));
    let id = editor.request("initialize", json!({"protocolVersion": 1}));
    let answer = editor.response(id);
    assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
    assert_eq!(answer["result"]["protocolVersion"], 1, "{answer}");
    let capabilities = &answer["result"]["agentCapabilities"];
    assert_eq!(capabilities["loadSession"], false, "{answer}");
    assert_eq!(
        answer["result"]["authMethods"][0]["id"], "brave",
        "{answer}"
    );
    assert_eq!(
        answer["result"]["authMethods"].as_array().unwrap().len(),
        7,
        "{answer}"
    );
    assert_eq!(
        capabilities["promptCapabilities"]["image"], true,
        "{answer}"
    );
    let (status, rest, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert_eq!(rest, Vec::<String>::new(), "more than one line on stdout");
}

/// CLI-39: an input that ends before a line was sent leaves standard output empty and the status 0,
/// so nothing the command line does on the way to the loop is written there.
#[test]
fn acp_with_nothing_to_read_writes_nothing_to_standard_output() {
    let (home, project) = scratch("eof");
    let editor = Editor::start(bravebot(&home, &project, &["acp"]));
    let (status, rest, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert_eq!(rest, Vec::<String>::new());
}

/// CLI-39 and ACP-7: a flag that answers every question for the person is refused with the command,
/// before anything is read from the editor and with nothing on standard output.
#[test]
fn acp_refuses_the_flags_that_would_stop_the_editor_being_asked() {
    for flag in [
        "--dangerously-skip-permissions",
        "--dangerously-bypass-approvals-and-sandbox",
    ] {
        let (home, project) = scratch("bypass");
        let output = bravebot(&home, &project, &["acp", flag]).output().unwrap();
        assert!(!output.status.success(), "{flag} was taken");
        assert_eq!(output.stdout, b"", "{flag} wrote to standard output");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("acp does not take"),
            "{flag}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// CLI-39 and ACP-15: `acp --login <way>` runs that way's `auth login` and ends with its status,
/// so the `args` of a terminal method an editor was offered, appended to the command it started
/// the agent with, sign the person in. The output and the status are those of `auth login <way>`
/// run beside it, and nothing reaches standard output as a protocol message. The regression it
/// rejects: the flag taken and ignored, which would start the protocol loop in a terminal the
/// editor opened for the person.
#[test]
fn acp_login_runs_the_way_s_auth_login_and_ends_with_its_status() {
    let (home, project) = scratch("login");
    let by_auth = bravebot(&home, &project, &["auth", "login", "brave"])
        .output()
        .unwrap();
    let by_acp = bravebot(&home, &project, &["acp", "--login", "brave"])
        .output()
        .unwrap();
    assert_eq!(by_acp.status.code(), by_auth.status.code());
    assert_eq!(by_acp.stdout, by_auth.stdout);
    assert_eq!(by_acp.stderr, by_auth.stderr);
    assert!(
        !String::from_utf8_lossy(&by_acp.stderr).is_empty()
            || !String::from_utf8_lossy(&by_acp.stdout).is_empty(),
        "the sign-in said nothing, so it may not have run"
    );
}

/// CLI-39 and ACP-15: `--settings <file>` beside `--login <way>`, before or after the command, is
/// taken out of the arguments as for every command, so the sign-in runs and ends as it does without
/// the flag. The regression it rejects: `--login` refused, or the loop started, because a word
/// other than the way followed it.
#[test]
fn acp_login_runs_with_a_named_settings_file() {
    let (home, project) = scratch("login-settings");
    let settings = home.join("named.json");
    std::fs::write(&settings, "{}").unwrap();
    let settings = settings.to_str().unwrap();
    let plain = bravebot(&home, &project, &["acp", "--login", "brave"])
        .output()
        .unwrap();
    for arguments in [
        &["acp", "--login", "brave", "--settings", settings][..],
        &["acp", "--settings", settings, "--login", "brave"][..],
        &["--settings", settings, "acp", "--login", "brave"][..],
    ] {
        let named = bravebot(&home, &project, arguments).output().unwrap();
        assert_eq!(named.status.code(), plain.status.code(), "{arguments:?}");
        assert_eq!(named.stdout, plain.stdout, "{arguments:?}");
        let stderr = String::from_utf8_lossy(&named.stderr);
        assert!(
            !stderr.contains("acp takes no arguments but --login"),
            "{arguments:?}: {stderr}"
        );
        assert!(
            !stderr.is_empty(),
            "{arguments:?}: the sign-in said nothing"
        );
    }
}

/// CLI-39 and ACP-15: `--login` takes the name of a way and nothing after it. A name no way has,
/// a missing name and a word after the name are refused with nothing on standard output. The
/// regression it rejects: an unknown way or a stray word taken, or the loop started for them.
#[test]
fn acp_login_takes_one_way_and_nothing_else() {
    for arguments in [
        &["acp", "--login"][..],
        &["acp", "--login", "nonesuch"][..],
        &["acp", "--login", "brave", "extra"][..],
        &["acp", "brave"][..],
    ] {
        let (home, project) = scratch("login-refused");
        let output = bravebot(&home, &project, arguments).output().unwrap();
        assert!(!output.status.success(), "{arguments:?} was taken");
        assert_eq!(output.stdout, b"", "{arguments:?} wrote to standard output");
        // The refusal of the command line, and not a sign-in that failed for its own reason.
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("acp takes no arguments but --login"),
            "{arguments:?}: {stderr}"
        );
    }
}

/// CLI-39 and ACP-15 (3476-9, 3476-10, 3476-16): through the installed command, as an editor
/// starts it (`bravebot acp`), the terminal method offered for `brave` carries arguments the same
/// command takes, and `authenticate` for it answers whether that sign-in is held. With nothing
/// stored it is the authentication-required error naming the command to type. With a key stored in
/// the state directory it is `{}`, and nothing written to standard output holds the key. The
/// regressions it rejects: `authenticate` answering success with no sign-in, an answer that echoes
/// the stored key, and method arguments `bravebot acp` itself does not take.
#[test]
fn acp_authenticate_reports_the_stored_sign_in_and_never_the_key() {
    const KEY: &str = "placeholder-brave-key-for-acp-15-process";
    let (home, project) = scratch("authenticate");
    let mut editor = Editor::start(bravebot(&home, &project, &["acp"]));
    let id = editor.request(
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {"auth": {"terminal": true}}}),
    );
    let answer = editor.response(id);
    let method = answer["result"]["authMethods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|method| method["id"] == "brave")
        .unwrap()
        .clone();
    assert_eq!(method["type"], "terminal", "{method}");
    assert_eq!(method["args"], json!(["--login", "brave"]), "{method}");

    let id = editor.request("authenticate", json!({"methodId": "brave"}));
    let refused = editor.response(id);
    assert_eq!(refused["error"]["code"], -32000, "{refused}");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("bravebot auth login brave"),
        "{refused}"
    );

    let key = bravebot_config::Secret::new(KEY.to_string());
    std::fs::write(
        home.join(".bravebot")
            .join(bravebot_config::brave_key::FILE),
        bravebot_config::brave_key::to_text(&key).expose(),
    )
    .unwrap();
    let id = editor.request("authenticate", json!({"methodId": "brave"}));
    let accepted = editor.response(id);
    assert_eq!(accepted["result"], json!({}), "{accepted}");

    // The arguments the method names are ones the same command takes, and run `auth login brave`.
    let mut arguments = vec!["acp"];
    arguments.extend(
        method["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| word.as_str().unwrap()),
    );
    let by_method = bravebot(&home, &project, &arguments).output().unwrap();
    let by_auth = bravebot(&home, &project, &["auth", "login", "brave"])
        .output()
        .unwrap();
    assert_eq!(by_method.status.code(), by_auth.status.code());
    assert_eq!(by_method.stdout, by_auth.stdout);

    let seen = editor.seen.clone();
    let (status, rest, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    for said in seen
        .iter()
        .map(Value::to_string)
        .chain(rest)
        .chain([stderr])
    {
        assert!(!said.contains(KEY), "the key crossed the protocol: {said}");
    }
}

/// CLI-39 and ACP-15 (3476-11): no value the person's environment or settings hold reaches the
/// editor through a method. The program is started with a marker in a variable and in the settings
/// file it was named, and the `initialize` answer, for a client that runs terminals and one that
/// does not, holds neither the marker nor an `env` on any method. The regression it rejects: a
/// method whose `env` or text is built from the environment or the settings.
#[test]
fn acp_methods_carry_nothing_the_environment_or_the_settings_hold() {
    const MARKER: &str = "marker-5f3a9c-must-not-cross";
    let (home, project) = scratch("method-env");
    let settings = home.join("marker-settings.json");
    std::fs::write(
        &settings,
        json!({"model": format!("{MARKER}/m"), "provider": {MARKER: {
            "options": {"baseURL": format!("https://{MARKER}.example/v1")},
            "models": {"m": {}}
        }}})
        .to_string(),
    )
    .unwrap();
    for capabilities in [json!({"auth": {"terminal": true}}), json!({})] {
        let mut command = bravebot(
            &home,
            &project,
            &["acp", "--settings", settings.to_str().unwrap()],
        );
        command
            .env("AWS_PROFILE", MARKER)
            .env("BRAVEBOT_MODEL", MARKER);
        let mut editor = Editor::start(command);
        let id = editor.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": capabilities}),
        );
        let answer = editor.response(id);
        let methods = answer["result"]["authMethods"].as_array().unwrap();
        assert_eq!(methods.len(), 7, "{answer}");
        for method in methods {
            assert!(method.get("env").is_none(), "{method}");
        }
        assert!(!answer.to_string().contains(MARKER), "{answer}");
        let (status, _rest, stderr) = editor.finish();
        assert!(status.success(), "{status}: {stderr}");
    }
}

/// CLI-39: a flag that shapes a session is refused beside the command, as it is beside the other
/// commands that start no session, and so is a word the command does not read.
#[test]
fn acp_refuses_flags_and_words_that_shape_nothing_it_starts() {
    for arguments in [
        &["acp", "--accept-edits"][..],
        &["acp", "--agent", "reviewer"][..],
        &["acp", "--tools", "read_file"][..],
        &["acp", "extra"][..],
    ] {
        let (home, project) = scratch("refused");
        let output = bravebot(&home, &project, arguments).output().unwrap();
        assert!(!output.status.success(), "{arguments:?} was taken");
        assert_eq!(output.stdout, b"", "{arguments:?} wrote to standard output");
    }
}

/// CLI-39: `--settings` names the file the sessions read, as it does for `bravebot-acp`, so the
/// model a prompt reaches is the one the file names, and a slash word in the prompt reaches it as
/// the text the editor sent (ACP-1).
#[test]
fn acp_reads_the_named_settings_and_sends_a_slash_word_to_the_model_as_text() {
    let (home, project) = scratch("settings");
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let settings = settings_for(&home, &config.endpoint);
    let mut editor = Editor::start(bravebot(
        &home,
        &project,
        &["acp", "--settings", settings.to_str().unwrap()],
    ));
    let session = editor.session(&project);
    let prompt = editor.prompt(&session, "/compact now");
    editor.answer_next("allow-once");
    let done = editor.response(prompt);
    assert_eq!(done["result"]["stopReason"], "end_turn", "{done}");
    let body = requests.recv_timeout(endpoint::LIMIT).unwrap();
    assert!(body.contains("/compact now"), "the model was sent {body}");
    server.join().unwrap();
    let (status, _, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
}

/// BACKEND-83: an editor shows no sign-in, so a turn whose AWS credentials are refused runs
/// `aws sso login` from the request path instead of ending with no sign-in run. The stand-in refuses
/// every export, so no request is signed or sent.
#[cfg(unix)]
#[test]
fn acp_runs_aws_sso_login_for_a_turn_it_cannot_show_a_sign_in_for() {
    use std::os::unix::fs::PermissionsExt;
    let (home, project) = scratch("aws-sign-in");
    // The lookup for `aws` leaves out the checkout the session is in (SANDBOX-30). Without this the
    // checkout is this repository's, which holds the stand-in too.
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let aws = bin.join("aws");
    std::fs::write(
        &aws,
        r#"#!/bin/sh
echo "$1 $2" >> "$HOME/aws-calls"
case "$1 $2" in
  "configure list-profiles") printf 'work\n' ;;
  "sso login") exit 0 ;;
  "configure export-credentials") exit 255 ;;
  *) exit 2 ;;
esac
"#,
    )
    .unwrap();
    std::fs::set_permissions(&aws, std::fs::Permissions::from_mode(0o755)).unwrap();
    let settings = home.join("acp-settings.json");
    std::fs::write(&settings, r#"{"model": "opus"}"#).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_bravebot"));
    // The environment of whoever runs the suite can name a model or a route of its own.
    command
        .env_clear()
        .args(["acp", "--settings", settings.to_str().unwrap()]);
    let mut command = in_home(command, &home, &project);
    command
        .env("PATH", format!("{}:/usr/bin:/bin", bin.to_str().unwrap()))
        .env("SERVICES_KEY_AICHAT", "a-services-key")
        .env("BRAVE_SERVICES_KEY_ID", "a-key-id")
        .env("BRAVE_AI_CHAT_ENDPOINT", "https://ai-chat.bsg.brave.com")
        .env(
            "BRAVE_AI_CHAT_PREMIUM_ENDPOINT",
            "https://ai-chat-premium.bsg.brave.com",
        )
        .env("BRAVEBOT_USAGE_PING", "0")
        .env("BRAVEBOT_USE_BEDROCK", "1")
        .env("AWS_REGION", "us-east-1")
        .env("AWS_PROFILE", "work")
        .env("ANTHROPIC_DEFAULT_OPUS_MODEL", "an-opus-arn");
    let mut editor = Editor::start(command);
    let session = editor.session(&project);
    let prompt = editor.prompt(&session, "hello");
    editor.answer_next("allow-once");
    let done = editor.response(prompt);
    let (status, _, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    let calls = std::fs::read_to_string(home.join("aws-calls")).unwrap_or_default();
    assert!(
        calls.lines().any(|call| call == "sso login"),
        "{calls}\n{done}\n{stderr}"
    );
}

/// CLI-39 with ACP-3: an answer that selects an option the question never offered refuses it, for
/// the trust question and for the write after it, so the file is not written and the prompt ends.
#[test]
fn acp_treats_an_option_never_offered_as_a_refusal() {
    let (home, project) = scratch("unoffered");
    let (config, _requests, _server) = endpoint::endpoint(
        vec![
            endpoint::tool(
                "write_file",
                json!({"path": "output.txt", "contents": "written"}),
            ),
            endpoint::answer(),
        ],
        None,
    );
    let settings = settings_for(&home, &config.endpoint);
    let mut editor = Editor::start(bravebot(
        &home,
        &project,
        &["acp", "--settings", settings.to_str().unwrap()],
    ));
    let session = editor.session(&project);
    let prompt = editor.prompt(&session, "write it");
    editor.answer_next("allow-forever");
    editor.answer_next("allow-forever");
    let done = editor.response(prompt);
    assert_eq!(done["result"]["stopReason"], "end_turn", "{done}");
    let (status, _, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert!(
        !project.join("output.txt").exists(),
        "an answer that selected nothing offered approved a write"
    );
}

/// CLI-39 with ACP-4: the end of the input closes the session the editor opened and the program
/// waits for its `session-ended` hook, which takes a second, so the hook has written when the
/// program is gone. A program that dropped its sessions at the end of its input would be gone
/// before the hook wrote.
#[test]
fn acp_waits_for_the_end_of_an_open_session_before_it_exits() {
    let (home, project) = scratch("hooks");
    let log = home.join("hooks.log");
    let hooks: Vec<Value> = ["session-started", "session-ended"]
        .iter()
        .map(|moment| {
            let wait = if *moment == "session-ended" {
                "sleep 1; "
            } else {
                ""
            };
            json!({"on": moment, "run": ["/bin/sh", "-c",
                format!("{wait}echo {moment} >> '{}'", log.display())]})
        })
        .collect();
    std::fs::write(
        bravebot_config::hooks::hooks_file(&home.join(".bravebot")),
        json!({ "hooks": hooks }).to_string(),
    )
    .unwrap();
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let settings = settings_for(&home, &config.endpoint);
    let mut editor = Editor::start(bravebot(
        &home,
        &project,
        &["acp", "--settings", settings.to_str().unwrap()],
    ));
    let session = editor.session(&project);
    let prompt = editor.prompt(&session, "hello");
    editor.answer_next("allow-once");
    editor.response(prompt);
    let (status, _, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap_or_default(),
        "session-started\nsession-ended\n",
        "the program was gone before the end of the session had run"
    );
}

/// CLI-39 with RPCVIEW-8: a descriptor the program was started with, other than standard input,
/// output and error, reaches none of the programs it starts. A shell opens a file at descriptor 9
/// and starts `bravebot acp` with it open, and a `session-started` hook reports whether it has
/// descriptor 9 and writes to it if so. A program that left the descriptor open would let the
/// hook write into the file. The descriptor has one digit because dash, the `/bin/sh` on Debian
/// and Ubuntu, reads `200>>file` as the argument `200` and a redirection of standard output.
#[cfg(unix)]
#[test]
fn acp_gives_a_descriptor_it_was_started_with_to_none_of_the_programs_it_starts() {
    let (home, project) = scratch("descriptors");
    let leaked = home.join("leaked.txt");
    let seen = home.join("seen.txt");
    std::fs::write(&leaked, "").unwrap();
    let check = format!(
        "if [ -e /dev/fd/9 ]; then echo held; echo hook > /dev/fd/9; else echo absent; fi > '{}'",
        seen.display()
    );
    std::fs::write(
        bravebot_config::hooks::hooks_file(&home.join(".bravebot")),
        json!({"hooks": [{"on": "session-started", "run": ["/bin/sh", "-c", check]}]}).to_string(),
    )
    .unwrap();
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let settings = settings_for(&home, &config.endpoint);
    let mut shell = Command::new("/bin/sh");
    shell.args([
        "-c",
        r#"exec "$0" acp --settings "$1" 9>>"$2""#,
        env!("CARGO_BIN_EXE_bravebot"),
        settings.to_str().unwrap(),
        leaked.to_str().unwrap(),
    ]);
    let mut editor = Editor::start(in_home(shell, &home, &project));
    let session = editor.session(&project);
    let prompt = editor.prompt(&session, "hello");
    editor.answer_next("allow-once");
    editor.response(prompt);
    let (status, _, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap(),
        "absent\n",
        "the hook was given the descriptor the program was started with"
    );
    assert_eq!(std::fs::read_to_string(&leaked).unwrap(), "");
}

/// CLI-39: an input that ends while a write waits on the editor leaves the write unwritten, the
/// program ends with the status 0 and nothing but protocol messages is on standard output. The
/// write question is put after the trust question was rejected, so the file stays unwritten for a
/// rejected trust answer too. This test does not tell the refusal of the waiting question from the
/// cancellation of its turn: the end of the input cancels the turn, so nothing is written either
/// way, and the process ends before a model request that follows a refusal could be observed. The
/// refusal itself is pinned in process by
/// `bravebot_ui_bridge::acp::the_end_of_the_input_refuses_a_question_still_waiting` (ACP-4).
#[test]
fn acp_ending_its_input_with_a_question_waiting_writes_nothing_and_exits() {
    let (home, project) = scratch("ends");
    let (config, _requests, _server) = endpoint::endpoint(
        vec![
            endpoint::tool(
                "write_file",
                json!({"path": "output.txt", "contents": "written"}),
            ),
            endpoint::answer(),
        ],
        None,
    );
    let settings = settings_for(&home, &config.endpoint);
    let mut editor = Editor::start(bravebot(
        &home,
        &project,
        &["acp", "--settings", settings.to_str().unwrap()],
    ));
    let session = editor.session(&project);
    editor.prompt(&session, "write it");
    // Untrusted, so that the write is a question: in a trusted directory it is not asked about.
    editor.answer_next("reject-once");
    let write = editor.until(|message| message["method"] == "session/request_permission");
    assert_ne!(write["params"]["toolCall"]["kind"], "other", "{write}");
    let (status, rest, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    for line in rest {
        serde_json::from_str::<Value>(&line)
            .unwrap_or_else(|_| panic!("not a protocol message: {line:?}"));
    }
    assert!(
        !project.join("output.txt").exists(),
        "a write was approved by an input that ended"
    );
    assert!(
        !stderr.contains("still working"),
        "a session was still working when the program ended: {stderr}"
    );
}

/// The variables that make a process one of a build that reaches Brave's backend, and nothing of
/// the person's who runs the suite.
fn brave_environment(command: &mut Command, path: &str) {
    command
        .env("PATH", path)
        .env("SERVICES_KEY_AICHAT", "a-services-key")
        .env("BRAVE_SERVICES_KEY_ID", "a-key-id")
        .env("BRAVE_AI_CHAT_ENDPOINT", "https://ai-chat.bsg.brave.com")
        .env(
            "BRAVE_AI_CHAT_PREMIUM_ENDPOINT",
            "https://ai-chat-premium.bsg.brave.com",
        )
        .env("BRAVEBOT_USAGE_PING", "0");
}

fn initialize(editor: &mut Editor) -> Value {
    let id = editor.request("initialize", json!({"protocolVersion": 1}));
    editor.response(id)["result"].clone()
}

fn auth_status(editor: &mut Editor) -> Value {
    let id = editor.request("auth/status", json!({}));
    editor.response(id)["result"].clone()
}

fn updates(editor: &Editor) -> Vec<Value> {
    editor
        .seen
        .iter()
        .filter(|message| message["method"] == "auth/status_update")
        .map(|message| message["params"].clone())
        .collect()
}

/// ACP-27 over the process: a key stored from outside while the editor is idle is told once, by
/// the launcher's own polling, and neither the key nor anything else the process holds is in any
/// message.
#[test]
fn acp_tells_an_idle_editor_of_a_key_stored_from_outside() {
    const KEY: &str = "placeholder-brave-key-marker";
    let (home, project) = scratch("status-key");
    let mut command = Command::new(env!("CARGO_BIN_EXE_bravebot"));
    command.env_clear().arg("acp");
    let mut command = in_home(command, &home, &project);
    brave_environment(&mut command, "/usr/bin:/bin");
    let mut editor = Editor::start(command);
    let result = initialize(&mut editor);
    assert_eq!(result["agentCapabilities"]["auth"], json!({"status": {}}));
    let before = auth_status(&mut editor);
    assert_eq!(before, json!({"state": "not_required", "accounts": []}));

    bravebot_agent::key_entry::store_brave_key(
        &home.join(".bravebot"),
        &bravebot_config::Secret::new(KEY.to_string()),
    )
    .unwrap();
    let update = editor.until(|message| message["method"] == "auth/status_update");
    assert_eq!(
        update["params"],
        json!({"state": "authenticated",
            "accounts": [{"label": "Brave premium service", "active": true}]})
    );
    // A second request after the update, so that a second update would have been read by now.
    assert_eq!(auth_status(&mut editor), update["params"]);
    assert_eq!(updates(&editor), [update["params"].clone()]);
    let said = format!("{:?}", editor.seen);
    let (status, rest, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert!(rest.is_empty(), "{rest:?}");
    for secret in [KEY, "a-services-key", "a-key-id", "marker"] {
        assert!(!said.contains(secret), "{secret}: {said}");
    }
}

/// ACP-27 over the process: the AWS account serving the default model is asked of the `aws`
/// installed outside the checkout and not of one in it (SANDBOX-30), nothing that program prints is
/// in any message, and a session that lapses is told after `authenticate` without waiting for the
/// next period.
#[cfg(unix)]
#[test]
fn acp_reports_an_aws_session_and_says_when_authenticate_finds_it_lapsed() {
    use std::os::unix::fs::PermissionsExt;
    let (home, project) = scratch("status-aws");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    let here = project.join("sub");
    std::fs::create_dir_all(&here).unwrap();
    let program = |directory: &Path, body: &str| {
        std::fs::create_dir_all(directory).unwrap();
        let path = directory.join("aws");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let installed = home.join("bin");
    program(
        &installed,
        r#"case "$1 $2" in
  "configure list-profiles") printf 'work\n' ;;
  "configure export-credentials")
    if [ -e "$HOME/aws-signed-in" ]; then
      printf '{"Version":1,"AccessKeyId":"id-marker","SecretAccessKey":"secret-marker","SessionToken":"token-marker","Expiration":"2099-01-01T00:00:00Z"}'
    else
      echo stderr-marker >&2
      exit 255
    fi ;;
  *) exit 2 ;;
esac"#,
    );
    let planted = home.join("planted-aws");
    program(
        &project.join("bin"),
        &format!("printf x >> '{}'; exit 255", planted.display()),
    );
    std::fs::write(home.join("aws-signed-in"), "").unwrap();
    let settings = home.join("acp-settings.json");
    std::fs::write(&settings, r#"{"model": "opus"}"#).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_bravebot"));
    command
        .env_clear()
        .args(["acp", "--settings", settings.to_str().unwrap()]);
    let mut command = in_home(command, &home, &project);
    command.current_dir(&here);
    brave_environment(
        &mut command,
        &format!(
            "{}:{}:/usr/bin:/bin",
            project.join("bin").display(),
            installed.display()
        ),
    );
    command
        .env("BRAVEBOT_USE_BEDROCK", "1")
        .env("AWS_REGION", "us-east-1")
        .env("AWS_PROFILE", "work")
        .env("ANTHROPIC_DEFAULT_OPUS_MODEL", "arn-marker");
    let mut editor = Editor::start(command);
    initialize(&mut editor);
    let signed_in = auth_status(&mut editor);
    assert_eq!(
        signed_in,
        json!({"state": "authenticated",
            "accounts": [{"label": "Amazon Bedrock", "active": true}]})
    );

    std::fs::remove_file(home.join("aws-signed-in")).unwrap();
    let asked = Instant::now();
    let id = editor.request("authenticate", json!({"methodId": "bedrock"}));
    assert_eq!(editor.response(id)["error"]["code"], -32000);
    let update = editor.until(|message| message["method"] == "auth/status_update");
    assert_eq!(
        update["params"],
        json!({"state": "unauthenticated", "accounts": []})
    );
    // The CLI is otherwise asked once a minute.
    assert!(asked.elapsed() < Duration::from_secs(30));

    // Sign in again, so that the next reading keeps an export, then sign out and send only
    // `auth/status`. `authenticate` drops a kept export itself, so it cannot show that the
    // reading does.
    std::fs::write(home.join("aws-signed-in"), "").unwrap();
    assert_eq!(auth_status(&mut editor), signed_in);
    std::fs::remove_file(home.join("aws-signed-in")).unwrap();
    assert_eq!(
        auth_status(&mut editor),
        json!({"state": "unauthenticated", "accounts": []})
    );

    let said = format!("{:?}", editor.seen);
    let (status, _, stderr) = editor.finish();
    assert!(status.success(), "{status}: {stderr}");
    assert!(!planted.exists(), "the aws in the checkout was started");
    assert!(!said.contains("marker"), "{said}");
}
