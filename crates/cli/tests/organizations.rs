//! `bravebot -p --organization <name>` run as a process against a stand-in gateway, and the two runs
//! it records set side by side with `stats confirm` and `stats compare` (DELEGATE-82, DELEGATE-83,
//! CLI-49).
//!
//! The subject is what reaches the wire and what is left on disk: which delegate kinds the planner
//! was offered, which lines the record holds, and what the comparison prints.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]
#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(
    clippy::let_underscore_must_use,
    reason = "cleanup and the stand-in gateway's socket calls fail the test through its assertions"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;

/// One character more than a word of a record may hold.
const LONG_NAME: &str = "sixty-one-characters-is-one-more-than-a-record-can-hold-abcde";

/// A directory handed to a run as its home, removed when the test that made it ends.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join(".bravebot")).expect("create scratch");
        std::fs::create_dir_all(path.join("project")).expect("create project");
        Self {
            path: path.canonicalize().expect("canonical scratch"),
        }
    }

    fn project(&self) -> PathBuf {
        self.path.join("project")
    }

    fn settings(&self, gateway: &Gateway) {
        let settings = format!(
            r#"{{
                "provider": {{
                    "openrouter": {{
                        "env": ["OPENROUTER_API_KEY"],
                        "options": {{"baseURL": "http://127.0.0.1:{}/api/v1"}}
                    }}
                }},
                "model": "openrouter/reasons-only",
                "organizations": {{
                    "solo-reader": {{"agents": ["reader"]}},
                    "pair": {{"agents": ["reader", "checker"], "maxRunning": 1}},
                    "misspelt": {{"agents": ["reeder"]}},
                    "empty": {{"agents": []}},
                    "primary": {{"agents": ["lead"]}},
                    "{LONG_NAME}": {{"agents": ["reader"]}}
                }}
            }}"#,
            gateway.port
        );
        std::fs::write(self.path.join(".bravebot/settings.json"), settings).expect("settings");
        std::fs::create_dir_all(self.path.join(".bravebot/agents")).expect("create agents");
        std::fs::write(
            self.path.join(".bravebot/agents/lead.md"),
            "---\nname: lead\ndescription: Leads.\nmode: primary\n---\nLead.\n",
        )
        .expect("definition");
    }

    /// The records of the runs made under this home, oldest first.
    fn records(&self) -> Vec<(String, Vec<serde_json::Value>)> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(self.path.join(".bravebot/swarm-runs"))
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        found.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
        found.sort_by_key(|path| {
            std::fs::metadata(path)
                .and_then(|data| data.modified())
                .expect("a time")
        });
        found
            .into_iter()
            .map(|path| {
                let id = path
                    .file_stem()
                    .expect("a name")
                    .to_string_lossy()
                    .into_owned();
                let lines = std::fs::read_to_string(&path)
                    .expect("read the record")
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("a JSON line"))
                    .collect();
                (id, lines)
            })
            .collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct Gateway {
    port: u16,
    asked: mpsc::Receiver<String>,
}

/// A gateway whose model answers every request with words and no call, reporting 60 tokens in and
/// 40 out, and keeps the body of each chat request.
fn gateway() -> Gateway {
    let listing = r#"{"data": [{"id": "reasons-only", "context_length": 262144, "supported_parameters": ["tools"]}]}"#;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().expect("addr").port();
    let (sender, asked) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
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
            let reply = match request.starts_with("GET") {
                true => http(listing, "application/json"),
                false => {
                    let _ = sender.send(String::from_utf8_lossy(&body).into_owned());
                    let frame = serde_json::json!({"model": "reasons-only", "choices": [{
                        "index": 0,
                        "delta": {"role": "assistant", "content": "all done"},
                        "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 60, "completion_tokens": 40}});
                    http(
                        &format!("data: {frame}\n\ndata: [DONE]\n\n"),
                        "text/event-stream",
                    )
                }
            };
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.flush();
        }
    });
    Gateway { port, asked }
}

fn http(body: &str, content_type: &str) -> String {
    format!(
        "HTTP/1.1 200 \r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn bravebot(home: &Path, cwd: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bravebot"))
        .env_clear()
        .env("HOME", home)
        .env("BRAVEBOT_LOCALE", "en-US")
        .env("OLLAMA_HOST", "127.0.0.1:1")
        .env("BRAVEBOT_LM_STUDIO_HOST", "127.0.0.1:1")
        .env("LLAMA_ARG_PORT", "1")
        .env("SERVICES_KEY_AICHAT", "a-services-key")
        .env("BRAVE_SERVICES_KEY_ID", "a-key-id")
        .env("BRAVE_AI_CHAT_ENDPOINT", "http://127.0.0.1:1")
        .env("OPENROUTER_API_KEY", "a-token")
        .args(arguments)
        .stdin(Stdio::null())
        .current_dir(cwd)
        .output()
        .expect("the built binary runs")
}

fn said(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The delegate kinds the request offered `spawn_agent`.
fn offered_kinds(body: &str) -> Vec<String> {
    let body: serde_json::Value = serde_json::from_str(body).expect("a request body");
    let spawn = body["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|tool| tool["function"]["name"] == "spawn_agent")
        .expect("spawn_agent is offered");
    spawn["function"]["parameters"]["properties"]["kind"]["enum"]
        .as_array()
        .expect("an enum of kinds")
        .iter()
        .map(|kind| kind.as_str().expect("a name").to_string())
        .collect()
}

/// DELEGATE-82, DELEGATE-83, CLI-49: a run held to an organization offers the planner only its
/// delegates, is recorded with its own requests though it started none, and two such runs confirmed
/// by the person are compared by organization with a recommendation from what they confirmed.
///
/// Rejects: a flag that is read and never narrows the offer, a record made only at the first
/// delegate, a record without the planner's tokens, and a comparison that names no organization or
/// ranks them by anything other than the confirmations.
#[test]
fn two_organizations_are_recorded_and_compared_with_a_recommendation() {
    let scratch = Scratch::new("organizations-compare");
    let gateway = gateway();
    scratch.settings(&gateway);
    let (home, project) = (scratch.path.clone(), scratch.project());

    let mut offers = Vec::new();
    for organization in ["solo-reader", "pair"] {
        let output = bravebot(
            &home,
            &project,
            &["-p", "say done", "--organization", organization],
        );
        let (out, err) = said(&output);
        assert!(output.status.success(), "{out}\n{err}");
        assert!(
            err.contains(&format!("held to the organization {organization}")),
            "{err}"
        );
        offers.push(offered_kinds(
            &gateway.asked.try_recv().expect("the planner was asked"),
        ));
    }
    assert_eq!(offers, [vec!["reader"], vec!["reader", "checker"]]);

    let records = scratch.records();
    assert_eq!(records.len(), 2, "{records:?}");
    for ((_, lines), organization) in records.iter().zip(["solo-reader", "pair"]) {
        assert_eq!(lines[0]["kind"], "organization", "{lines:?}");
        assert_eq!(lines[0]["organization"], organization, "{lines:?}");
        let request = lines
            .iter()
            .find(|line| line["kind"] == "request")
            .expect("the planner's request is recorded");
        assert_eq!(request["delegate"], "planner", "{request}");
        assert_eq!(request["input_tokens"], 60, "{request}");
        assert_eq!(request["output_tokens"], 40, "{request}");
    }

    // The person saw the milestone reached sooner in the second.
    let (first, second) = (&records[0].0, &records[1].0);
    for (record, outcome, at) in [(first, "finished", "90"), (second, "finished", "30")] {
        let output = bravebot(
            &home,
            &project,
            &[
                "stats",
                "confirm",
                record,
                "--task",
                "greet",
                "--milestone",
                "said",
                "--at",
                at,
                "--outcome",
                outcome,
                "--revision",
                "abc",
            ],
        );
        let (out, err) = said(&output);
        assert!(output.status.success(), "{out}\n{err}");
    }

    let output = bravebot(
        &home,
        &project,
        &["stats", "compare", first, second, "--baseline", first],
    );
    let (out, err) = said(&output);
    assert!(output.status.success(), "{out}\n{err}");
    assert!(out.contains("Organization"), "{out}");
    assert!(
        out.contains("pair: 1 of 1 confirmed runs reached the milestone"),
        "{out}"
    );
    assert!(out.contains("Recommended: pair,"), "{out}");
}

/// DELEGATE-82, CLI-49: a run that cannot be held to the organization it names is refused before
/// any request and leaves no record, and `--organization` is refused beside what it cannot cover.
///
/// Rejects: an unknown or misspelt name falling back to every delegate, a definition only a person
/// may start accepted as one of the run's delegates, a name the record would
/// drop when read back, a following flag taken as the name, and a record left by a run that never
/// ran.
#[test]
fn a_run_that_cannot_be_held_to_its_organization_is_refused_before_any_request() {
    let scratch = Scratch::new("organizations-refused");
    let gateway = gateway();
    scratch.settings(&gateway);
    let (home, project) = (scratch.path.clone(), scratch.project());
    std::fs::write(project.join("shape.json"), r#"{"type":"object"}"#).expect("write a schema");

    for (arguments, expected) in [
        (
            &["--organization", "nobody"][..],
            "which the organizations setting does not define",
        ),
        (
            &["--organization", "empty"],
            "is not a list of delegate names under agents",
        ),
        (&["--organization", "misspelt"], "lists reeder"),
        (&["--organization", "primary"], "lists lead"),
        (
            &["--organization", LONG_NAME],
            "a name is at most 60 characters",
        ),
        (&["--organization"], "requires the name of an organization"),
        (
            &["--organization", "  "],
            "requires the name of an organization",
        ),
        (
            &["--organization", "--incognito"],
            "requires the name of an organization",
        ),
        (
            &["--organization", "pair", "--input-format", "lines"],
            "cannot be used with --input-format lines",
        ),
        (
            &["--organization", "pair", "--goal", "done"],
            "cannot be used with --goal",
        ),
        (
            &[
                "--organization",
                "pair",
                "--output-schema",
                "shape.json",
                "--output-repair",
                "1",
            ],
            "cannot be used with --output-repair 1",
        ),
        (
            &["--organization", "pair", "--mode", "manifest"],
            "cannot be used with --mode manifest",
        ),
        (
            &["--organization", "pair", "--agent", "reader"],
            "works under the definition reader",
        ),
    ] {
        let mut all = vec!["-p", "say done"];
        all.extend_from_slice(arguments);
        let output = bravebot(&home, &project, &all);
        let (out, err) = said(&output);
        assert!(!output.status.success(), "{arguments:?}: {out}\n{err}");
        assert!(err.contains(expected), "{arguments:?}: {err}");
        assert!(
            gateway.asked.try_recv().is_err(),
            "{arguments:?} asked the model"
        );
    }
    assert!(scratch.records().is_empty(), "{:?}", scratch.records());
}
