//! A stand-in model and a person's `delegateChecks` setting, for the tests of checked delegates.
//!
//! `mock_model` answers every request as `test-model`, which a delegate with a `model:` reads as a
//! reply from a model it did not name (DELEGATE-22). This server answers as the model each request names,
//! and chooses its reply from the request itself.

#![allow(
    dead_code,
    reason = "each test binary that includes this uses a part of it"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use bravebot_agent::turn::{self, Task};
use bravebot_agent::{Conversation, RunDecision, Workspace};
use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::permissions::{Anchors, Permissions};
use bravebot_core::programs::TrustedPrograms;
use bravebot_core::trust::TrustStore;

#[path = "mock_model.rs"]
pub mod mock_model;
pub use mock_model::{Scratch, answers::Answers, reply_with, tool_request, trust_of};

/// The turn's own prompt, which only its requests hold.
pub const LEAD: &str = "ASK-THE-FIXER";
/// The task the turn hands the delegate.
pub const TASK: &str = "FIX-IT-NOW";

/// One request a run of the delegate sent.
#[derive(Clone, Debug)]
pub struct Asked {
    pub model: String,
    pub body: String,
    /// Whether no tool has answered in it yet.
    pub first: bool,
}

/// What the stand-in says to a delegate's request, and the model it says answered where that is not
/// the one asked for.
pub struct Said {
    pub reply: String,
    pub answered_as: Option<String>,
}

pub fn say(reply: String) -> Said {
    Said {
        reply,
        answered_as: None,
    }
}

/// A request the service refuses, which ends a delegate with an error instead of a report.
pub fn refused() -> Said {
    say("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string())
}

/// Serve the turn's `spawn` call and then its closing words, and give each delegate request to
/// `delegate`. Every request body is reported.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::let_underscore_must_use, reason = "a client may hang up early")]
fn serve(
    spawn: serde_json::Value,
    delegate: impl Fn(&Asked) -> Said + Send + Sync + 'static,
) -> (String, Receiver<Asked>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (sender, received) = channel();
    let delegate = Arc::new(delegate);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let (sender, delegate, spawn) = (sender.clone(), delegate.clone(), spawn.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut length = 0usize;
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.trim().is_empty() {
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                let parsed: serde_json::Value =
                    serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
                let asked = Asked {
                    model: parsed["model"].as_str().unwrap_or_default().to_string(),
                    first: !body.contains("\"role\":\"tool\""),
                    body,
                };
                let _ = sender.send(asked.clone());
                let said = if asked.body.contains(LEAD) {
                    say(if asked.first {
                        tool_request("spawn_agent", &spawn.to_string())
                    } else {
                        reply_with("waiting for it")
                    })
                } else {
                    delegate(&asked)
                };
                if said.reply.starts_with("HTTP/") {
                    let _ = stream.write_all(said.reply.as_bytes());
                    return;
                }
                let frames = mock_model::as_sse(&said.reply).replace(
                    "test-model",
                    said.answered_as.as_deref().unwrap_or(&asked.model),
                );
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frames}",
                        frames.len()
                    )
                    .as_bytes(),
                );
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), received)
}

/// A delegate that writes `done.txt` and then says it has finished.
pub fn writes() -> impl Fn(&Asked) -> Said + Send + Sync + 'static {
    |asked| {
        say(if asked.first {
            tool_request("write_file", r#"{"path":"done.txt","contents":"X"}"#)
        } else {
            reply_with("finished")
        })
    }
}

/// A working directory and a state directory holding the definition `fixer`.
pub struct Fixture {
    pub work: Scratch,
    pub home: Scratch,
    pub workspace: Workspace,
    /// The `delegateChecks` entry set for `entry_for`, or none. `Some(None)` is one that cannot be
    /// used.
    pub check: Option<Option<Vec<String>>>,
    /// The definition the `delegateChecks` entry is for.
    pub entry_for: &'static str,
    /// The organization the run is held to, or none.
    pub organization: Option<bravebot_config::Organization>,
    /// Stop each delegate as it starts, as the person's `x` in its view does.
    pub stop_each_delegate: bool,
    /// Stop each delegate as it starts, as the planner's `job_output` with `kill` does.
    pub planner_stops_each_delegate: bool,
    /// Permission allow rules, under which a line runs with no question.
    pub allow: Vec<String>,
    /// The `spawn_agent` call the turn makes.
    pub spawn: serde_json::Value,
    pub run: RunDecision,
    /// The turn's own stop, which a test may press while the delegate is being answered.
    pub cancel: Cancel,
    /// Press the turn's stop when a reply to a delegate has been taken as its reply, which is
    /// after the request ended and before the delegate's turn ends.
    pub cancel_after_a_delegate_reply: bool,
}

/// What one turn left behind.
pub struct Ran {
    /// Every request, the turn's and the delegate's.
    pub requests: Vec<Asked>,
    pub trail: Vec<String>,
    pub runs: usize,
    /// What the person was told.
    pub notices: Vec<String>,
    /// What the person was shown of each command's output.
    pub printed: Vec<bravebot_agent::report::Printed>,
}

impl Ran {
    /// The models the delegate's requests named, in order.
    pub fn models(&self) -> Vec<&str> {
        self.delegated().map(|asked| asked.model.as_str()).collect()
    }

    pub fn delegated(&self) -> impl Iterator<Item = &Asked> {
        self.requests
            .iter()
            .filter(|asked| !asked.body.contains(LEAD))
    }

    /// Whether any request the turn's own planner sent holds `text`.
    pub fn planner_read(&self, text: &str) -> bool {
        self.requests
            .iter()
            .any(|asked| asked.body.contains(LEAD) && asked.body.contains(text))
    }
}

#[expect(clippy::expect_used, reason = "a test fails by panicking")]
pub fn definition(home: &std::path::Path, front: &str) {
    std::fs::create_dir_all(home.join("agents")).expect("the definitions directory");
    std::fs::write(
        home.join("agents").join("fixer.md"),
        format!("---\nname: fixer\ndescription: Fixes.\n{front}\n---\n\nFix what you are told.\n"),
    )
    .expect("the definition");
}

/// A skill of the person's own whose frontmatter also holds `front`.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
pub fn skill(home: &std::path::Path, name: &str, front: &str) {
    let at = home.join("skills").join(name);
    std::fs::create_dir_all(&at).expect("the skill's directory");
    std::fs::write(
        at.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Helps.\n{front}\n---\n\nDo it well.\n"),
    )
    .expect("the skill");
}

pub fn check(words: &[&str]) -> Option<Option<Vec<String>>> {
    Some(Some(words.iter().map(ToString::to_string).collect()))
}

/// Keeps what the person was told, and stops each delegate where asked to.
struct Watching {
    kept: bravebot_agent::report::RecordingReporter,
    stop_each_delegate: bool,
    planner_stops_each_delegate: bool,
    /// The turn's stop, where it is pressed after a delegate's reply.
    cancel_after_a_delegate_reply: Option<Cancel>,
}

impl bravebot_agent::report::Reporter for Watching {
    fn todos(&mut self, _rows: Vec<bravebot_core::todo::Row>) {}

    fn notice(&mut self, text: String) {
        self.kept.notice(text);
    }

    fn printed(&mut self, output: bravebot_agent::report::Printed) {
        self.kept.printed(output);
    }

    /// Reported once a reply is taken, so a delegate's request named here has been answered and
    /// its turn has not ended.
    fn request_spent(
        &mut self,
        request: bravebot_agent::report::Request,
        _spent: bravebot_agent::outcome::Spent,
    ) {
        if let (Some(cancel), Some(_)) = (&self.cancel_after_a_delegate_reply, request.from) {
            cancel.cancel();
        }
    }

    fn delegate_started(&mut self, delegation: bravebot_agent::report::Delegation) {
        if self.stop_each_delegate {
            delegation.stop.request();
        }
        if self.planner_stops_each_delegate {
            delegation.stop.request_by_planner();
        }
    }
}

fn rules(allow: &[String]) -> Permissions {
    let (permissions, rejected) = Permissions::parse(&[], &[], allow, &Anchors::none());
    assert!(rejected.is_empty(), "a rule in this test did not parse");
    permissions
}

impl Fixture {
    /// `fixer` on the model `small`, passing where `done.txt` is there.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    pub fn new(name: &str) -> Self {
        let work = Scratch::new(&format!("{name}-work"));
        let home = Scratch::new(&format!("{name}-home"));
        definition(&home.path, "kind: worker\nmodel: small");
        let workspace = Workspace::new(&work.path).expect("workspace");
        Self {
            work,
            home,
            workspace,
            check: check(&["test", "-f", "done.txt"]),
            entry_for: "fixer",
            organization: None,
            stop_each_delegate: false,
            planner_stops_each_delegate: false,
            allow: Vec::new(),
            spawn: serde_json::json!({"kind": "fixer", "task": TASK}),
            run: RunDecision::approve(),
            cancel: Cancel::new(),
            cancel_after_a_delegate_reply: false,
        }
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    pub fn turn(&self, delegate: impl Fn(&Asked) -> Said + Send + Sync + 'static) -> Ran {
        let (endpoint, received) = serve(self.spawn.clone(), delegate);
        let mut config: Config = mock_model::config_for(&endpoint);
        config.organization.clone_from(&self.organization);
        if let Some(entry) = &self.check {
            config
                .delegate_checks
                .insert(self.entry_for.to_string(), entry.clone());
        }
        let mut confirmer = Answers::new(self.run.clone());
        let mut sink = RecordingSink::new();
        let trust: TrustStore = trust_of(&self.workspace, false);
        let mut reporter = Watching {
            kept: Default::default(),
            stop_each_delegate: self.stop_each_delegate,
            planner_stops_each_delegate: self.planner_stops_each_delegate,
            cancel_after_a_delegate_reply: self
                .cancel_after_a_delegate_reply
                .then(|| self.cancel.clone()),
        };
        let outcome = turn::resume(
            &config,
            &bravebot_net::Egress::new(),
            &self.workspace,
            &Task::new(LEAD)
                .with_home(Some(self.home.path.clone()))
                .with_permissions(rules(&self.allow)),
            &mut Conversation::new(),
            &mut confirmer,
            &mut reporter,
            &mut sink,
            trust,
            TrustedPrograms::new(),
            None,
            &self.cancel,
        )
        .outcome;
        if !self.cancel.is_cancelled() {
            outcome.expect("the turn runs");
        }
        Ran {
            requests: received.try_iter().collect(),
            trail: sink
                .events()
                .iter()
                .filter_map(|event| match event {
                    Event::GatePassed {
                        gate: "delegate_check",
                        detail,
                    } => Some(detail.clone()),
                    _ => None,
                })
                .collect(),
            runs: confirmer.runs.len(),
            notices: reporter.kept.notices,
            printed: reporter.kept.printed,
        }
    }

    /// The model and the outcome of every line of the outcome record, whichever repository it is
    /// filed under.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    pub fn recorded(&self) -> Vec<(String, bool)> {
        self.recorded_lines()
            .iter()
            .map(|line| {
                (
                    line["model"].as_str().expect("a model").to_string(),
                    line["pass"].as_bool().expect("an outcome"),
                )
            })
            .collect()
    }

    /// Every line of the outcome record as it was written, whichever repository it is filed under.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    pub fn recorded_lines(&self) -> Vec<serde_json::Value> {
        let Ok(files) = std::fs::read_dir(self.home.path.join("delegate-outcomes")) else {
            return Vec::new();
        };
        files
            .flat_map(|file| {
                std::fs::read_to_string(file.expect("an entry").path())
                    .expect("the record")
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("a line of the record"))
                    .collect::<Vec<serde_json::Value>>()
            })
            .collect()
    }
}
