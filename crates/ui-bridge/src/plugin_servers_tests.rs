//! What an open desktop session does with a plugin's MCP server after the Plugins page changes the
//! plugin ([PLUGIN-7](../../../docs/specs/plugins.md#PLUGIN-7),
//! [PLUGIN-9](../../../docs/specs/plugins.md#PLUGIN-9),
//! [PLUGIN-11](../../../docs/specs/plugins.md#PLUGIN-11)).
//!
//! The page changes the plugin and touches no session's state, which a running turn holds for its
//! whole length. The session's next turn or plan run settles the servers through
//! `session_servers`, so these tests change the plugin through `Bridge::dispatch` and then take the
//! step a turn takes first.

#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a test fails by panicking"
)]

use super::plugin_answers_tests::{dispatch, run_job};
use super::test_profile as profile;
use super::*;
use crate::turn::Pending;
use std::sync::atomic::AtomicU64;

const SERVER: &str = "demo_weather";

/// A server answering the handshake and the tool list, for as long as the test runs. Returns its
/// URL, and a count of the connections it was sent.
fn serve() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    serve_while(Arc::new(std::sync::atomic::AtomicBool::new(true)))
}

/// As [`serve`], closing each connection without a reply while `up` is false, which a server that
/// is not running yet does to a handshake.
fn serve_while(
    up: Arc<std::sync::atomic::AtomicBool>,
) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{BufRead, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let url = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("an address").port()
    );
    let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if !up.load(std::sync::atomic::Ordering::SeqCst) {
                continue;
            }
            let mut reader = std::io::BufReader::new(stream.try_clone().expect("a clone"));
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).ok();
            let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let result = match request.get("method").and_then(Value::as_str) {
                Some("initialize") => json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "serverInfo": {"name": "weather", "version": "1"},
                }),
                Some("tools/list") => json!({"tools": [{
                    "name": "lookup",
                    "description": "Look something up.",
                    "inputSchema": {"type": "object", "properties": {}},
                }]}),
                _ => json!({}),
            };
            let reply =
                json!({"jsonrpc": "2.0", "id": request.get("id"), "result": result}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .ok();
        }
    });
    (url, connections)
}

/// A source named `demo` carrying the one server `weather` at `url`.
fn source_in(scratch: &Path, url: &str) -> PathBuf {
    let source = scratch.join("source");
    std::fs::create_dir_all(&source).expect("a source directory");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nservers = \"servers.json\"\n",
    )
    .expect("a manifest");
    std::fs::write(
        source.join("servers.json"),
        format!(r#"{{"servers":{{"weather":{{"transport":"http","url":"{url}/mcp"}}}}}}"#),
    )
    .expect("the servers");
    source
}

/// Says yes to the question a start puts, and counts the questions.
struct Agrees(usize);

impl bravebot_agent::servers::Asker for Agrees {
    fn anybody_there(&self) -> bool {
        true
    }

    fn ask_to_start(
        &mut self,
        _question: &bravebot_agent::servers::Question<'_>,
    ) -> bravebot_agent::servers::Answer {
        self.0 += 1;
        bravebot_agent::servers::Answer::Once
    }

    fn ask_to_move(&mut self, _request: &bravebot_agent::confirm::MoveRequest) -> bool {
        false
    }
}

/// A bridge with one open session in `project` that has started the plugin's server, as its first
/// turn would, and the plugin installed from `source`.
struct Held {
    bridge: Bridge,
    events: mpsc::Receiver<Event>,
    handle: String,
    project: PathBuf,
    scratch: tempfile::TempDir,
    _directory: tempfile::TempDir,
}

fn holding_the_plugins_server() -> Held {
    let directory = tempfile::tempdir().expect("a project directory");
    let project = directory.path().to_path_buf();
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let home = bravebot_agent::home::directory().expect("the isolated state directory");
    let (url, _) = serve();
    bravebot_agent::plugins::install(&source_in(scratch.path(), &url), &home).expect("installed");
    let (sender, events) = mpsc::channel();
    let mut bridge = Bridge::new(Box::new(move |event| {
        sender.send(event).ok();
    }));
    let handle = dispatch(&mut bridge, "session.new", json!({"directory": project}))["session"]
        .as_str()
        .expect("a session")
        .to_string();
    let mut asker = Agrees(0);
    let reached = bravebot_agent::servers::reach_plugin_servers_on(
        &bravebot_agent::servers::Machine::current(),
        &project,
        &[SERVER.to_string()],
        bravebot_agent::servers::Asking::Person,
        &mut asker,
        bravebot_sandbox::Stream::Null,
    );
    let started = reached
        .session()
        .unwrap_or_else(|| panic!("the server was not reached: {:?}", reached.notes));
    assert_eq!(asker.0, 1, "control: the first start asks once");
    bridge.open[&handle].state.lock().expect("the state").mcp = Mcp::Started(Some(started));
    Held {
        bridge,
        events,
        handle,
        project,
        scratch,
        _directory: directory,
    }
}

/// What a turn's first step does with the session's servers, answering the question it puts yes.
/// Returns the session it holds afterwards, the events it sent, and how many questions it put.
fn the_next_turn_starts(held: &Held) -> (Option<bravebot_agent::mcp::Session>, Vec<Event>, usize) {
    the_next_turn_starts_answering(held, Some(bravebot_agent::servers::Answer::Once))
}

/// As [`the_next_turn_starts`], giving `answer` to each question put, or, where it is `None`,
/// stopping the turn while the first question is waiting.
fn the_next_turn_starts_answering(
    held: &Held,
    answer: Option<bravebot_agent::servers::Answer>,
) -> (Option<bravebot_agent::mcp::Session>, Vec<Event>, usize) {
    let replies = answer.map_or_else(Vec::new, |answer| vec![answer; 4]);
    let (session, events, asked, _) = the_next_turn_runs(held, &replies, None);
    (session, events, asked)
}

/// As [`the_next_turn_starts_answering`], giving `replies` to the questions in the order they are
/// put and stopping the turn while the question after the last of them is waiting. Where `watching`
/// is a handle of the session the turn is about to replace, which this takes over, also returns how
/// many handles of it exist at the moment the first question goes out, `watching` being one of them.
/// A session whose last handle is gone has stopped its servers' processes, so one where only
/// `watching` is left has been released.
fn the_next_turn_runs(
    held: &Held,
    replies: &[bravebot_agent::servers::Answer],
    watching: Option<bravebot_agent::mcp::Session>,
) -> (
    Option<bravebot_agent::mcp::Session>,
    Vec<Event>,
    usize,
    Option<usize>,
) {
    the_next_turn_with(held, replies, watching, StopAt::Question)
}

/// Where a turn is stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StopAt {
    /// While the question after the last reply is waiting.
    Question,
    /// As the view records the first answer, which is after the confirmer accepted it and before the
    /// settlement notes it.
    ViewUpdate,
    /// As the confirmer receives the first reply, before it reads whether the turn is stopped.
    Receipt,
    /// Never. The first reply is the refusal sent when no client can answer the question
    /// ([`Kind::refusal`], as `Running::refuse_pending_unless` sends it), not an answer a person gave.
    Refused,
}

/// As [`the_next_turn_runs`], stopped where `stop` says. `ViewUpdate` gives the session a view.
fn the_next_turn_with(
    held: &Held,
    replies: &[bravebot_agent::servers::Answer],
    watching: Option<bravebot_agent::mcp::Session>,
    stop: StopAt,
) -> (
    Option<bravebot_agent::mcp::Session>,
    Vec<Event>,
    usize,
    Option<usize>,
) {
    the_next_turn_in(held, replies, watching, stop, PermissionMode::default())
}

/// As [`the_next_turn_with`], in a session whose mode is `mode`.
fn the_next_turn_in(
    held: &Held,
    replies: &[bravebot_agent::servers::Answer],
    watching: Option<bravebot_agent::mcp::Session>,
    stop: StopAt,
    mode: PermissionMode,
) -> (
    Option<bravebot_agent::mcp::Session>,
    Vec<Event>,
    usize,
    Option<usize>,
) {
    let handles_at_the_question = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&handles_at_the_question);
    let (sender, said) = mpsc::channel();
    let (answers, answered) = mpsc::channel();
    let pending: Pending = Arc::new(Mutex::new(None));
    let cancel = Cancel::new();
    // The turn is stopped as the question after the last reply goes out, so it is stopped while the
    // person is still deciding.
    let stopping = cancel.clone();
    let given = replies.len();
    let put = std::sync::atomic::AtomicUsize::new(0);
    let watching_any = watching.is_some();
    let emitter = Emitter::new(Box::new(move |event| {
        if stop == StopAt::ViewUpdate
            && event.name == "session.view.update"
            && put.load(std::sync::atomic::Ordering::SeqCst) >= 1
        {
            stopping.cancel();
        }
        if event.name == "mcp-server.request" {
            if let Some(watched) = &watching {
                counted.store(watched.handles(), std::sync::atomic::Ordering::SeqCst);
            }
            if put.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= given {
                stopping.cancel();
            }
        }
        sender.send(event).ok();
    }));
    let mut confirmer = BridgeConfirmer::new(
        emitter.clone(),
        "s1",
        pending,
        answered,
        Arc::new(AtomicU64::new(0)),
        cancel.clone(),
    );
    if stop == StopAt::Receipt {
        let at_receipt = cancel.clone();
        confirmer = confirmer.on_receipt(move || at_receipt.cancel());
    }
    if stop == StopAt::ViewUpdate {
        emitter.start_view("s1", false).expect("a view");
    }
    // A question is answered from the channel at once.
    for (at, answer) in replies.iter().enumerate() {
        let reply = if stop == StopAt::Refused && at == 0 {
            crate::turn::Kind::McpServer.refusal()
        } else {
            Reply::McpServer(*answer)
        };
        answers.send(reply).expect("the confirmer is listening");
    }
    // The settlement runs on a worker that reports when it is done, so a settlement that waits for an
    // answer nobody gives fails here at the deadline. The worker is not joined on that path, since
    // it is the thing that did not finish. `answers` stays open until then, so a question left
    // unanswered is not ended by the sender being dropped.
    let state = Arc::clone(&held.bridge.open[&held.handle].state);
    let project = held.project.clone();
    let worker_emitter = emitter.clone();
    let worker_cancel = cancel.clone();
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let mut state = state.lock().expect("the state");
        let session = session_servers(
            &mut state,
            &worker_emitter,
            "s1",
            &project,
            &[],
            &LiveMode::new(mode),
            &mut confirmer,
            &worker_cancel,
        );
        done.send(session).ok();
    });
    let Ok(session) = finished.recv_timeout(Duration::from_secs(20)) else {
        cancel.cancel();
        panic!(
            "the settlement did not finish within 20 seconds: {:?}",
            said.try_iter().map(|event| event.name).collect::<Vec<_>>()
        );
    };
    drop(answers);
    let events: Vec<Event> = said.try_iter().collect();
    let asked = events
        .iter()
        .filter(|event| event.name == "mcp-server.request")
        .count();
    let handles =
        watching_any.then(|| handles_at_the_question.load(std::sync::atomic::Ordering::SeqCst));
    (session, events, asked, handles)
}

fn held_session(held: &Held) -> bravebot_agent::mcp::Session {
    match &held.bridge.open[&held.handle]
        .state
        .lock()
        .expect("the state")
        .mcp
    {
        Mcp::Started(Some(session)) => session.clone(),
        _ => panic!("the session holds no server"),
    }
}

/// PLUGIN-7, PLUGIN-9: after the Plugins page replaced the plugin, the session's next turn drops
/// the server it had reached, and reaches the plugin's server again by the road a start takes, so
/// the person is asked about the tree as it is now before anything is called.
///
/// Rejects: a `session_servers` that keeps the session's started servers as they were, which keeps
/// the connection the person approved the earlier tree for and asks nothing, and one that keeps the
/// earlier session until the replacement has been reached, so its processes are still running when
/// the replacement starts.
#[test]
fn the_next_turn_after_a_replacing_update_asks_about_the_server_again() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    let before = held_session(&held);
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (after, events, asked, handles) = the_next_turn_runs(
        &held,
        &[bravebot_agent::servers::Answer::Once],
        Some(before.clone()),
    );

    // The test's own `before` and the watched handle are the two left; the session's state holds
    // none, so the earlier session's processes have stopped.
    assert_eq!(
        handles,
        Some(2),
        "the earlier session was still held when the replacement was asked about"
    );
    let after = after.expect("the plugin's server is reached again");
    assert_eq!(after.aliases(), [SERVER]);
    assert!(
        after != before,
        "the connection the earlier tree was approved for is kept"
    );
    assert_eq!(asked, 1, "the server is asked about again: {events:?}");
    let started = events
        .iter()
        .find(|event| event.name == "mcp.started")
        .expect("the window is told");
    assert_eq!(started.data["servers"], json!([SERVER]));
    assert_eq!(
        held_session(&held),
        after,
        "the session holds what the turn uses"
    );
}

/// SERVERS-13, PLUGIN-9: in a session that is bypassing, the next turn after a replacing update
/// puts no question to the window about the plugin's server, as the first start in that mode does
/// not, drops the connection the earlier tree was reached over, and starts no replacement, since
/// only a person's yes approves a plugin's server.
///
/// Rejects: a settlement that asks as a person whatever the session's mode is, and one that lets
/// bypass start the replacement nobody approved.
#[test]
fn bypassing_the_next_turn_after_a_replacing_update_asks_nothing() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    // The session holds the plugin's server before the update.
    held_session(&held);
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (after, events, asked, _) =
        the_next_turn_in(&held, &[], None, StopAt::Question, PermissionMode::Bypass);

    assert_eq!(asked, 0, "the window is asked in bypass: {events:?}");
    // Bypass does not answer a plugin server's question (SERVERS-13), so the replacement nobody
    // approved stays stopped, and the earlier connection is gone.
    assert!(
        after.is_none(),
        "a server is held after the replacement: {:?}",
        after.map(|session| session.aliases())
    );
    let started = events
        .iter()
        .find(|event| event.name == "mcp.started")
        .expect("the window is told");
    assert_eq!(started.data["servers"], json!([]), "{events:?}");
}

/// PLUGIN-9: after the Plugins page removed the plugin, the session's next turn drops its server
/// and reaches nothing, asking nothing, and the window is told the plugin no longer carries it.
///
/// Rejects: a `session_servers` that keeps the server of a plugin that is gone.
#[test]
fn the_next_turn_after_a_removal_drops_the_server_and_asks_nothing() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    dispatch(&mut held.bridge, "plugins.remove", json!({"name": "demo"}));

    let (after, events, asked) = the_next_turn_starts(&held);

    assert!(after.is_none(), "the removed plugin's server is still held");
    assert_eq!(asked, 0);
    let started = events
        .iter()
        .find(|event| event.name == "mcp.started")
        .expect("the window is told");
    assert_eq!(started.data["servers"], json!([]));
    assert_eq!(
        started.data["notes"],
        json!([bravebot_i18n::t!(plugin_servers_gone, aliases = SERVER).to_string()])
    );
    assert!(matches!(
        held.bridge.open[&held.handle]
            .state
            .lock()
            .expect("the state")
            .mcp,
        Mcp::Started(None)
    ));
}

/// PLUGIN-11: turning the plugin off and on again leaves its record and digest, so the next turn
/// keeps the very connection it had and says and asks nothing.
///
/// Rejects: a replacement keyed on the kind of change, which would ask again about a directory that
/// still matches.
#[test]
fn the_next_turn_after_a_disable_and_an_enable_keeps_the_server() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    let before = held_session(&held);
    dispatch(&mut held.bridge, "plugins.disable", json!({"name": "demo"}));
    dispatch(&mut held.bridge, "plugins.enable", json!({"name": "demo"}));

    let (after, events, asked) = the_next_turn_starts(&held);

    assert_eq!(after.as_ref(), Some(&before), "the connection was replaced");
    assert_eq!(asked, 0);
    assert!(
        events.iter().all(|event| !event.name.starts_with("mcp")),
        "{events:?}"
    );
}

/// PLUGIN-9: a replacement whose handshake fails is not reached, and the earlier connection is
/// already released, so the next turn reaches it again, once its server answers, without the page
/// changing anything.
///
/// Rejects: a `session_servers` that forgets an alias because the turn ended, as it does for one
/// reached or declined, which leaves the plugin without its server for the rest of the session.
#[test]
fn a_replacement_whose_handshake_fails_is_reached_again_by_the_next_turn() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (url, connections) = serve_while(Arc::clone(&up));
    let source = held.scratch.path().join("source");
    std::fs::write(
        source.join("servers.json"),
        format!(r#"{{"servers":{{"weather":{{"transport":"http","url":"{url}/mcp"}}}}}}"#),
    )
    .expect("the replacement's address");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (failed, events, asked) = the_next_turn_starts(&held);

    assert_eq!(asked, 1, "the replacement was asked about: {events:?}");
    assert!(
        connections.load(std::sync::atomic::Ordering::SeqCst) > 0,
        "control: the replacement was tried"
    );
    assert!(
        failed.is_none(),
        "a server is held after a failed handshake"
    );
    assert_eq!(
        held.bridge.open[&held.handle]
            .state
            .lock()
            .expect("the state")
            .mcp_settling
            .again,
        [SERVER],
        "the failed alias is not left pending: {events:?}"
    );

    up.store(true, std::sync::atomic::Ordering::SeqCst);
    let (after, retry, retried) = the_next_turn_starts(&held);

    assert_eq!(
        retried, 1,
        "the retry asks about the replacement again before reaching it: {retry:?}"
    );
    let after = after.expect("the next turn reaches the replacement once it answers");
    assert_eq!(after.aliases(), [SERVER]);
    assert!(
        held.bridge.open[&held.handle]
            .state
            .lock()
            .expect("the state")
            .mcp_settling
            .is_empty(),
        "a reached alias is still pending"
    );
}

/// What `held` has pending to be reached again.
fn pending(held: &Held) -> Vec<String> {
    held.bridge.open[&held.handle]
        .state
        .lock()
        .expect("the state")
        .mcp_settling
        .again
        .clone()
}

/// `held` after the Plugins page replaced the plugin with one whose server does not answer, and a
/// turn tried it: the alias is left pending. Returns the switch that makes the server answer.
fn a_replacement_that_failed(held: &mut Held) -> Arc<std::sync::atomic::AtomicBool> {
    let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (url, _) = serve_while(Arc::clone(&up));
    let source = held.scratch.path().join("source");
    std::fs::write(
        source.join("servers.json"),
        format!(r#"{{"servers":{{"weather":{{"transport":"http","url":"{url}/mcp"}}}}}}"#),
    )
    .expect("the replacement's address");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");
    let (failed, events, asked) = the_next_turn_starts(held);
    assert_eq!(
        asked, 1,
        "control: the replacement was asked about: {events:?}"
    );
    assert!(failed.is_none(), "control: a server is held: {failed:?}");
    assert_eq!(pending(held), [SERVER], "control: the alias is pending");
    up
}

/// PLUGIN-9, PLUGIN-11: a plugin turned off after its replacement failed to start keeps the alias
/// pending without the turn reaching or asking about it, and when the plugin is turned on again,
/// its declaration unchanged, the next turn reaches the alias and leaves nothing pending.
///
/// Rejects: a `session_servers` that forgets the alias because the plugin it belongs to is turned off
/// and so is not among the servers the plugins carry, which leaves the plugin without its server
/// after it is turned on again.
#[test]
fn a_pending_replacement_stays_pending_while_its_plugin_is_turned_off() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    let up = a_replacement_that_failed(&mut held);

    dispatch(&mut held.bridge, "plugins.disable", json!({"name": "demo"}));
    let (during, events, asked) = the_next_turn_starts(&held);

    assert!(during.is_none(), "a server is held while turned off");
    assert_eq!(asked, 0, "a turned off plugin was asked about: {events:?}");
    assert_eq!(
        pending(&held),
        [SERVER],
        "the alias of a turned off plugin was forgotten: {events:?}"
    );

    dispatch(&mut held.bridge, "plugins.enable", json!({"name": "demo"}));
    up.store(true, std::sync::atomic::Ordering::SeqCst);
    let (after, _, _) = the_next_turn_starts(&held);

    let after = after.expect("the next turn reaches the alias once the plugin is on again");
    assert_eq!(after.aliases(), [SERVER]);
    assert!(
        pending(&held).is_empty(),
        "a reached alias is still pending"
    );
}

/// PLUGIN-9, PLUGIN-11: a plugin turned off and then updated before the next turn is not reached or
/// asked about by that turn, and the alias stays pending, so that when the plugin is turned on again
/// the next turn asks once and reaches the replacement. The same holds where the update comes before
/// the disable.
///
/// Rejects: a split after a plugin change that sends the aliases of a plugin that is turned off to
/// the gone note because only enabled plugins are read, which forgets the replacement and leaves the
/// session without the plugin's server after it is turned on again.
#[test]
fn a_plugin_disabled_then_updated_is_asked_about_once_it_is_turned_on_again() {
    a_turned_off_plugin_that_is_updated_is_asked_about_once_it_is_on_again(true);
}

/// As above, where the plugin is updated and then turned off before the next turn.
#[test]
fn a_plugin_updated_then_disabled_is_asked_about_once_it_is_turned_on_again() {
    a_turned_off_plugin_that_is_updated_is_asked_about_once_it_is_on_again(false);
}

fn a_turned_off_plugin_that_is_updated_is_asked_about_once_it_is_on_again(disabled_first: bool) {
    if !profile::in_isolated_profile() {
        return;
    }
    {
        let mut held = holding_the_plugins_server();
        let (url, _) = serve();
        std::fs::write(
            held.scratch.path().join("source").join("servers.json"),
            format!(r#"{{"servers":{{"weather":{{"transport":"http","url":"{url}/mcp"}}}}}}"#),
        )
        .expect("the replacement's address");
        if disabled_first {
            dispatch(&mut held.bridge, "plugins.disable", json!({"name": "demo"}));
        }
        let outcome = run_job(
            &mut held.bridge,
            &held.events,
            "plugins.update",
            json!({"name": "demo"}),
        );
        assert_eq!(outcome, "updated");
        if !disabled_first {
            dispatch(&mut held.bridge, "plugins.disable", json!({"name": "demo"}));
        }

        let (during, events, asked) = the_next_turn_starts(&held);

        assert!(during.is_none(), "{disabled_first}: a server is held");
        assert!(
            format!("{events:?}").contains(
                &bravebot_i18n::t!(plugin_servers_stopped_off_desktop, aliases = SERVER)
                    .to_string()
            ),
            "{disabled_first}: the desktop's note for a turned off plugin was not sent: {events:?}"
        );
        assert!(
            !format!("{events:?}").contains("/plugin enable")
                && !format!("{events:?}").contains("/mcp reconnect"),
            "{disabled_first}: the desktop was told a terminal command: {events:?}"
        );
        assert_eq!(
            asked, 0,
            "{disabled_first}: a turned off plugin was asked about: {events:?}"
        );
        assert_eq!(
            pending(&held),
            [SERVER],
            "{disabled_first}: the replacement of a turned off plugin was forgotten: {events:?}"
        );

        dispatch(&mut held.bridge, "plugins.enable", json!({"name": "demo"}));
        let (after, events, asked) = the_next_turn_starts(&held);

        assert_eq!(asked, 1, "{disabled_first}: asked once: {events:?}");
        let after = after.expect("the next turn reaches the replacement");
        assert_eq!(after.aliases(), [SERVER], "{disabled_first}");
        assert!(pending(&held).is_empty(), "{disabled_first}: still pending");
    }
}

/// PLUGIN-9: a plugin removed after its replacement failed to start no longer carries the alias, so
/// the next turn asks nothing about it and leaves nothing pending.
///
/// Rejects: a `session_servers` that keeps an alias no installed plugin carries, which asks about it
/// or leaves it queued at every turn for the rest of the session.
#[test]
fn a_pending_replacement_is_forgotten_when_its_plugin_is_removed() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    a_replacement_that_failed(&mut held);

    dispatch(&mut held.bridge, "plugins.remove", json!({"name": "demo"}));
    let (after, events, asked) = the_next_turn_starts(&held);

    assert_eq!(asked, 0, "a removed plugin was asked about: {events:?}");
    assert!(after.is_none(), "a server is held: {after:?}");
    assert!(
        pending(&held).is_empty(),
        "an alias no plugin carries is still pending"
    );
}

/// PLUGIN-9: a no to one replacement followed by a stop while the question about the next waits
/// keeps the no. The next turn asks about the replacement that was not answered and does not ask
/// again about the one that was declined.
///
/// Rejects: a `session_servers` that leaves every alias pending when the turn is stopped, which asks
/// again about a server the person already declined, and one that reads the no a stopped question
/// falls back to as a decision, which forgets the replacement that was never answered.
#[test]
fn a_no_given_before_the_turn_is_stopped_is_kept_and_the_unanswered_replacement_is_asked_again() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    let (url, _) = serve();
    std::fs::write(
        held.scratch.path().join("source").join("servers.json"),
        format!(
            r#"{{"servers":{{"weather":{{"transport":"http","url":"{url}/mcp"}},"news":{{"transport":"http","url":"{url}/mcp"}}}}}}"#
        ),
    )
    .expect("a plugin that carries two servers");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");
    // The other replacement is waiting as well, as after an earlier turn that did not reach it.
    held.bridge.open[&held.handle]
        .state
        .lock()
        .expect("the state")
        .mcp_settling
        .again
        .push("demo_news".to_string());

    let (stopped, events, asked, _) =
        the_next_turn_runs(&held, &[bravebot_agent::servers::Answer::No], None);

    assert_eq!(asked, 2, "control: both were asked about: {events:?}");
    assert!(stopped.is_none(), "a server is held after a no and a stop");
    let questions: Vec<&str> = events
        .iter()
        .filter(|event| event.name == "mcp-server.request")
        .filter_map(|event| event.data["alias"].as_str())
        .collect();
    let (declined, unanswered) = (questions[0], questions[1]);
    assert_ne!(declined, unanswered, "control: two different servers");
    assert_eq!(
        pending(&held),
        [unanswered],
        "the declined server is still pending, or the unanswered one was forgotten: {events:?}"
    );

    let (after, events, asked) = the_next_turn_starts(&held);

    assert_eq!(
        asked, 1,
        "only the unanswered one is asked about: {events:?}"
    );
    let after = after.expect("the unanswered replacement is reached");
    assert_eq!(after.aliases(), [unanswered]);
    assert!(
        pending(&held).is_empty(),
        "a reached alias is still pending"
    );
}

/// PLUGIN-9: a stop that arrives after the person's no was accepted, before the settlement notes it,
/// does not turn the no into an unanswered question.
///
/// Rejects: a settlement that tells a no from a stopped wait by reading whether the turn is stopped
/// when the answer comes back, which asks again about a server the person declined.
#[test]
fn a_no_accepted_just_before_the_turn_is_stopped_is_kept() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (_, events, asked, _) = the_next_turn_with(
        &held,
        &[bravebot_agent::servers::Answer::No],
        None,
        StopAt::ViewUpdate,
    );

    assert_eq!(asked, 1, "control: the question was put: {events:?}");
    assert!(
        events
            .iter()
            .any(|event| event.name == "session.view.update"),
        "control: the view recorded the answer, so the stop came after it: {events:?}"
    );
    assert!(
        pending(&held).is_empty(),
        "an accepted no was lost when the turn was stopped just after it"
    );
}

/// PLUGIN-7, SERVERS-27: a stop that arrives as the confirmer receives the person's no, before it
/// reads whether the turn is stopped, does not turn the no into an unanswered question: the next turn
/// does not ask about the server again. A yes received at the same point is not a yes (the stop wins);
/// so that replacement is still asked about by the next turn.
///
/// Rejects: a confirmer that reads the stop flag after a reply was received and returns nothing for
/// it, which leaves the declined alias pending and asks the person again at the next turn.
#[test]
fn a_no_received_as_the_turn_is_stopped_is_kept() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (_, events, asked, _) = the_next_turn_with(
        &held,
        &[bravebot_agent::servers::Answer::No],
        None,
        StopAt::Receipt,
    );

    assert_eq!(asked, 1, "control: the question was put: {events:?}");
    assert!(
        pending(&held).is_empty(),
        "a no received as the turn was stopped was lost: {events:?}"
    );
}

/// PLUGIN-9, SERVERS-27: the refusal made because the last client that can answer left while the
/// replacement question was open is not the person's no. The alias stays pending, and the next turn
/// asks about it.
///
/// Rejects: a confirmer that reads the synthetic refusal as a person's no, which records the alias
/// as declined, drops it from the pending ones and never offers it again after the client returns.
#[test]
fn a_refusal_made_because_no_client_can_answer_leaves_the_replacement_pending() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (after, events, asked, _) = the_next_turn_with(
        &held,
        &[bravebot_agent::servers::Answer::No],
        None,
        StopAt::Refused,
    );

    assert_eq!(asked, 1, "control: the question was put: {events:?}");
    assert!(after.is_none(), "a refused question started a server");
    assert_eq!(
        pending(&held),
        [SERVER],
        "a refusal nobody gave was recorded as the person's no: {events:?}"
    );

    let (after, events, asked) = the_next_turn_starts(&held);

    assert_eq!(asked, 1, "the next turn asks again: {events:?}");
    assert!(after.is_some(), "the replacement is reached on a yes");
    assert!(
        pending(&held).is_empty(),
        "a reached alias is still pending"
    );
}

/// A yes received as the turn is stopped approves nothing, and the alias stays pending.
///
/// Rejects: a confirmer that returns the reply of a stopped turn whatever it says.
#[test]
fn a_yes_received_as_the_turn_is_stopped_approves_nothing_and_stays_pending() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (after, events, asked, _) = the_next_turn_with(
        &held,
        &[bravebot_agent::servers::Answer::Once],
        None,
        StopAt::Receipt,
    );

    assert_eq!(asked, 1, "control: the question was put: {events:?}");
    assert!(after.is_none(), "a stopped yes started a server: {after:?}");
    assert_eq!(pending(&held), [SERVER], "{events:?}");
}

/// PLUGIN-9: a no to the question about the replacement leaves the session with no server of the
/// plugin. The server approved for the earlier tree is not used in its place, and the replacement is
/// not reached. The alias is not left pending, so the next turn does not ask again.
///
/// Rejects: a `session_servers` that keeps the earlier server when the replacement is declined, or
/// reaches the replacement without a yes, or keeps a declined alias to be asked about at every turn.
#[test]
fn declining_the_replacement_leaves_no_server_and_does_not_fall_back_to_the_earlier_one() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (after, events, asked) =
        the_next_turn_starts_answering(&held, Some(bravebot_agent::servers::Answer::No));

    assert_eq!(asked, 1, "the replacement was asked about: {events:?}");
    assert!(after.is_none(), "a server is held after a no: {after:?}");
    assert!(
        held.bridge.open[&held.handle]
            .state
            .lock()
            .expect("the state")
            .mcp_settling
            .is_empty(),
        "a declined alias is still pending"
    );
    let started = events
        .iter()
        .find(|event| event.name == "mcp.started")
        .expect("the window is told");
    assert_eq!(started.data["servers"], json!([]));
    assert!(matches!(
        held.bridge.open[&held.handle]
            .state
            .lock()
            .expect("the state")
            .mcp,
        Mcp::Started(None)
    ));
}

/// PLUGIN-9: a turn stopped while the question about the replacement waits has not answered it, so
/// the next turn that is not stopped asks again and reaches the replacement. The earlier server is
/// not held in between.
///
/// Rejects: a `session_servers` that treats the stopped question as a no and forgets the
/// replacement, which leaves the plugin without its server for the rest of the session.
#[test]
fn a_turn_stopped_at_the_replacement_question_leaves_it_to_be_asked_by_the_next_turn() {
    if !profile::in_isolated_profile() {
        return;
    }
    let mut held = holding_the_plugins_server();
    std::fs::write(held.scratch.path().join("source").join("notes.txt"), "two")
        .expect("another tree");
    let outcome = run_job(
        &mut held.bridge,
        &held.events,
        "plugins.update",
        json!({"name": "demo"}),
    );
    assert_eq!(outcome, "updated");

    let (stopped, events, asked) = the_next_turn_starts_answering(&held, None);

    assert_eq!(asked, 1, "control: the question was put: {events:?}");
    assert!(
        events.iter().all(|event| event.name != "mcp.started"),
        "a stopped turn reported the servers as settled: {events:?}"
    );
    assert!(
        stopped.is_none(),
        "the earlier server is still held while the question is open"
    );

    let (after, events, asked) = the_next_turn_starts(&held);

    assert_eq!(asked, 1, "the next turn did not ask again: {events:?}");
    let after = after.expect("the replacement is reached by the next turn");
    assert_eq!(after.aliases(), [SERVER]);
}

/// The Plugins page does not wait for a running turn: a turn holds its session's state for as long
/// as it runs, and a change to a plugin made meanwhile is answered at once and applied by that
/// session's next turn.
///
/// Rejects: a change that takes each open session's state to replace its servers, which waits for
/// the turn and blocks the one dispatch thread every request goes through.
#[test]
fn the_page_changes_a_plugin_while_a_turn_holds_the_session_and_the_turn_after_settles_it() {
    if !profile::in_isolated_profile() {
        return;
    }
    let held = holding_the_plugins_server();
    let state = Arc::clone(&held.bridge.open[&held.handle].state);
    let turn = state.lock().expect("the state");
    let (done, answered) = mpsc::channel();
    let page = std::thread::spawn(move || {
        let mut held = held;
        dispatch(&mut held.bridge, "plugins.remove", json!({"name": "demo"}));
        done.send(()).ok();
        held
    });

    let answered_at_once = answered.recv_timeout(Duration::from_secs(20));
    drop(turn);
    // Checked before the worker is joined, so a dispatch that never returns fails here at the
    // deadline and the test does not wait for it again.
    assert!(
        answered_at_once.is_ok(),
        "the page waited for the turn's state"
    );
    let held = page.join().expect("the page's thread");

    let (after, _, _) = the_next_turn_starts(&held);
    assert!(
        after.is_none(),
        "the next turn kept the removed plugin's server"
    );
}
