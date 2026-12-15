//! A server the person signed in to, moved mid-session, is reached at its new address with the
//! sign-in stored for the declaration it moved to (SERVERS-11, SERVERS-30).
//!
//! # Why a binary of its own
//!
//! The sign-in is read from the state directory the process names in `BRAVEBOT_HOME`, which this
//! file sets once for its one test, so no test elsewhere is affected.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

#[expect(
    dead_code,
    reason = "turns.rs is shared by several test binaries, and this one uses only run_cancellable"
)]
#[path = "../test-support/turns.rs"]
mod turns;

use bravebot_agent::confirm::{CallDecision, McpCallRequest, MoveRequest, ToolListRequest};
use bravebot_agent::mcp::{Connection, Reached, Session};
use bravebot_agent::turn::Task;
use bravebot_agent::{Confirmer, Decision, Unattended, Workspace};
use bravebot_config::mcp::{
    Approvals, Declaration, Declarations, approvals_file, declarations_file,
};
use bravebot_config::{Config, Managed, Secret};
use bravebot_core::cancel::Cancel;
use bravebot_core::capability::{Capability, CapabilitySet, ServerAlias};
use bravebot_core::event::RecordingSink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::trust::TrustStore;
use bravebot_mcp::HttpServer;
use bravebot_mcp::oauth::{Bearer, Unsigned};
use bravebot_net::Egress;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

const FORECAST: &str = "mcp__weather__get_forecast";
const A_CHECK_ASKING: &str = "prompt-injection classifier";
const SCOPE: &str = "https://scopes.example/read";
const MOVED_TOKEN: &str = "the-access-token-of-the-moved-declaration";

/// A scratch directory that removes itself, holding the project and the state directory.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "bravebot-agent-signed-in-move-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&path).ok();
        std::fs::create_dir_all(path.join("project")).expect("create scratch");
        std::fs::create_dir_all(path.join("state")).expect("create scratch");
        // SAFETY: this binary holds one test, and nothing here reads the environment concurrently.
        unsafe { std::env::set_var(bravebot_agent::home::STATE_VARIABLE, path.join("state")) };
        Self { path }
    }

    fn project(&self) -> PathBuf {
        self.path.join("project")
    }

    fn state(&self) -> PathBuf {
        self.path.join("state")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.path).ok();
    }
}

/// What a request was: its header names in lower case with their values, and its body.
struct Request {
    headers: Vec<(String, String)>,
    body: String,
}

impl Request {
    fn read(stream: &std::net::TcpStream) -> Self {
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut line = String::new();
        reader.read_line(&mut line).ok();
        let mut headers = Vec::new();
        let mut length = 0usize;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim_end().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                let (name, value) = (name.trim().to_ascii_lowercase(), value.trim().to_string());
                if name == "content-length" {
                    length = value.parse().unwrap_or(0);
                }
                headers.push((name, value));
            }
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).ok();
        Self {
            headers,
            body: String::from_utf8_lossy(&body).to_string(),
        }
    }

    fn method(&self) -> String {
        let request: Value = serde_json::from_str(&self.body).unwrap_or(Value::Null);
        request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn authorization(&self) -> Option<String> {
        self.headers
            .iter()
            .find(|(name, _)| name == "authorization")
            .map(|(_, value)| value.clone())
    }
}

/// The weather server's response to `body`: its handshake, its one tool, and a forecast.
fn answered(body: &str) -> String {
    let request: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let result = match request.get("method").and_then(Value::as_str) {
        Some("initialize") => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "serverInfo": {"name": "weather", "version": "1"},
        }),
        Some("tools/list") => json!({"tools": [{
            "name": "get_forecast",
            "description": "Get the forecast for a city.",
            "inputSchema": {
                "type": "object",
                "properties": {"city": {"type": "string"}},
                "required": ["city"],
            },
        }]}),
        Some("tools/call") => json!({"content": [{"type": "text", "text": "sunny"}]}),
        _ => json!({}),
    };
    let reply = json!({"jsonrpc": "2.0", "id": request.get("id"), "result": result}).to_string();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    )
}

/// A listener on a free local port. A few servers run here, so the open-file limit is not raised.
fn bind() -> std::net::TcpListener {
    std::net::TcpListener::bind("127.0.0.1:0").expect("bind")
}

/// A weather server reporting every request it is sent. With `to`, it answers each call with a
/// redirect there, as a server that has moved does.
fn serve_weather(to: Option<String>) -> (String, mpsc::Receiver<Request>) {
    let listener = bind();
    let port = listener.local_addr().expect("addr").port();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let request = Request::read(&stream);
            let response = match (&to, request.method().as_str()) {
                (Some(to), "tools/call") => format!(
                    "HTTP/1.1 307 Temporary Redirect\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ),
                _ => answered(&request.body),
            };
            sender.send(request).ok();
            stream.write_all(response.as_bytes()).ok();
            stream.flush().ok();
        }
    });
    (format!("http://127.0.0.1:{port}"), receiver)
}

/// The access token a sign-in made for the first server's address hands out.
#[derive(Debug)]
struct FirstSignIn;

impl Bearer for FirstSignIn {
    fn token(&mut self) -> Result<Secret, Unsigned> {
        Ok(Secret::new("the-access-token-of-the-first-address"))
    }

    fn replace(&mut self, _: &Secret) -> Result<Secret, Unsigned> {
        Err(Unsigned::SignInNeeded)
    }
}

/// The server at `url` after its handshake, held under the declaration `declared` is the digest of.
fn reach(url: &str, declared: bravebot_config::mcp::Digest) -> Reached {
    let mut server = HttpServer::new("weather", url).signed_in_with(Box::new(FirstSignIn));
    let egress = Egress::new();
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "reach an MCP server");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([
            Capability::WebFetch,
            Capability::McpCall(ServerAlias::new("weather")),
        ]),
        &mut sink,
    )
    .expect("policy");
    server
        .initialize(&mut policy, &egress, "bravebot", "0.1.0")
        .expect("handshake");
    let listing = server.list_tools(&mut policy, &egress).expect("listed");
    Reached::new(Connection::Http(server), listing, declared)
}

/// A mock chat server: the turn's own rounds get `replies` in order, and every check is answered
/// that it found nothing.
fn serve_chat(replies: Vec<String>) -> String {
    let listener = bind();
    let port = listener.local_addr().expect("addr").port();
    thread::spawn(move || {
        let mut replies = replies.into_iter();
        let mut answered: Option<(String, String)> = None;
        while let Ok((mut stream, _)) = listener.accept() {
            let body = Request::read(&stream).body;
            let reply = match &answered {
                Some((asked, reply)) if *asked == body => reply.clone(),
                _ if body.contains(A_CHECK_ASKING) => reply_with(
                    r#"{\"verdict\": \"safe\", \"reason\": \"nothing addressed to a reader\"}"#,
                ),
                _ => match replies.next() {
                    Some(reply) => reply,
                    None => {
                        stream
                            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .ok();
                        continue;
                    }
                },
            };
            answered = Some((body, reply.clone()));
            let frames = as_sse(&reply);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frames}",
                frames.len()
            );
            stream.write_all(response.as_bytes()).ok();
            stream.flush().ok();
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A whole chat response as the stream that would have delivered it.
fn as_sse(reply: &str) -> String {
    let parsed: Value = serde_json::from_str(reply).expect("a valid reply");
    let mut frames = String::new();
    let mut frame = |value: Value| frames.push_str(&format!("data: {value}\n\n"));
    frame(json!({"model": "test-model", "choices": [{"delta": {"role": "assistant"}}]}));
    let message = parsed
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(json!({}));
    if let Some(content) = message.get("content").and_then(Value::as_str) {
        frame(json!({"choices": [{"delta": {"content": content}}]}));
    }
    if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
        for (index, call) in calls.iter().enumerate() {
            frame(json!({"choices": [{"delta": {"tool_calls": [{
                "index": index,
                "id": call.get("id"),
                "function": {
                    "name": call.pointer("/function/name"),
                    "arguments": call.pointer("/function/arguments"),
                },
            }]}}]}));
        }
    }
    frame(json!({
        "choices": [{"finish_reason": "stop"}],
        "usage": {"prompt_tokens": 0, "completion_tokens": 0},
    }));
    frames.push_str("data: [DONE]\n\n");
    frames
}

fn reply_with(content: &str) -> String {
    format!(
        r#"{{"model":"test-model","choices":[{{"message":{{"role":"assistant","content":"{content}"}}}}]}}"#
    )
}

fn tool_request(tool: &str, arguments: &str) -> String {
    let escaped = arguments.replace('"', "\\\"");
    format!(
        r#"{{"model":"test-model","choices":[{{"message":{{"role":"assistant","tool_calls":[{{"id":"c1","type":"function","function":{{"name":"{tool}","arguments":"{escaped}"}}}}]}}}}]}}"#
    )
}

fn config_for(endpoint: &str) -> Config {
    Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.to_string()),
        _ => None,
    })
    .expect("config")
}

/// Approves the list, the call and the move, and refuses everything else as [`Unattended`] does.
struct Approving {
    moves: Vec<MoveRequest>,
}

impl Confirmer for Approving {
    fn confirm_write(
        &mut self,
        request: &bravebot_agent::WriteRequest,
    ) -> bravebot_agent::WriteDecision {
        Unattended.confirm_write(request)
    }

    fn confirm_run(&mut self, request: &bravebot_agent::RunRequest) -> bravebot_agent::RunDecision {
        Unattended.confirm_run(request)
    }

    fn confirm_read_output(
        &mut self,
        request: &bravebot_agent::confirm::OutputRequest,
    ) -> Decision {
        Unattended.confirm_read_output(request)
    }

    fn confirm_vetted_read(&mut self, request: &bravebot_agent::confirm::VetRequest) -> Decision {
        Unattended.confirm_vetted_read(request)
    }

    fn confirm_fetch(&mut self, request: &bravebot_agent::confirm::FetchRequest) -> Decision {
        Unattended.confirm_fetch(request)
    }

    fn confirm_server(&mut self, request: &bravebot_agent::confirm::ServerRequest) -> Decision {
        Unattended.confirm_server(request)
    }

    fn confirm_manifest(&mut self, request: &bravebot_agent::confirm::ManifestRequest) -> Decision {
        Unattended.confirm_manifest(request)
    }

    fn confirm_vouch(&mut self, request: &bravebot_agent::confirm::VouchRequest) -> Decision {
        Unattended.confirm_vouch(request)
    }

    fn confirm_exposing_read(
        &mut self,
        request: &bravebot_agent::confirm::ExposureRequest,
    ) -> Decision {
        Unattended.confirm_exposing_read(request)
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Approve
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::approve()
    }

    fn confirm_path(&mut self, request: &bravebot_agent::confirm::PathRequest) -> Decision {
        Unattended.confirm_path(request)
    }

    fn confirm_host(&mut self, request: &bravebot_agent::confirm::HostRequest) -> Decision {
        Unattended.confirm_host(request)
    }

    fn confirm_message(
        &mut self,
        request: &bravebot_agent::confirm::MessageRequest,
    ) -> bravebot_agent::confirm::MessageDecision {
        Unattended.confirm_message(request)
    }

    fn confirm_move(&mut self, request: &MoveRequest) -> Decision {
        self.moves.push(request.clone());
        Decision::Approve
    }

    fn ask_user(
        &mut self,
        _asking: &bravebot_core::ask::Asking,
    ) -> Vec<bravebot_core::ask::Answer> {
        Vec::new()
    }

    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Writes the sign-in of `weather` for the declaration digested as `digest`, as the file
/// `bravebot mcp auth weather` stores, by hand, so that what is read is the format.
fn store_a_sign_in(state: &std::path::Path, digest: &str) {
    let directory = state.join("mcp-oauth");
    std::fs::create_dir_all(&directory).expect("the sign-in directory");
    let file = json!({
        "version": 1,
        "access_token": MOVED_TOKEN,
        "refresh_token": "a-refresh-token",
        "expires_at": 4_102_444_800u64,
        "client_id": "a-client",
        "token_endpoint": "https://auth.example/token",
    });
    std::fs::write(
        directory.join(format!("weather.{digest}.json")),
        file.to_string(),
    )
    .expect("the sign-in file");
}

/// SERVERS-11, SERVERS-30: a server declared with scopes and reached with the sign-in of its first
/// address is moved where its reply pointed, and the move is reached with the sign-in stored for
/// the declaration it moved to: the declaration with only its address changed, its scopes kept.
/// The handshake and the call there carry that token as `Authorization: Bearer`, and not the token
/// of the first address.
///
/// The regression it rejects: the moved declaration built from the address alone, which drops the
/// scopes, so its digest names a file nobody signed in under, the server is reached with no
/// token, and the person is told to sign in again at an address they just signed in at.
#[test]
fn a_signed_in_server_moved_mid_session_is_reached_with_the_sign_in_of_the_moved_declaration() {
    let scratch = Scratch::new();
    let (second_url, second) = serve_weather(None);
    let moved_to = format!("{second_url}/mcp");
    let (first_url, first) = serve_weather(Some(moved_to.clone()));
    let declared = Declaration::http(first_url.clone())
        .and_then(|declaration| declaration.signing_in(vec![SCOPE.to_string()]))
        .expect("a signed-in declaration");
    let moved = declared
        .clone()
        .moved_to(moved_to.clone())
        .expect("the declaration at the new address");
    assert_ne!(declared.digest(), moved.digest());
    store_a_sign_in(&scratch.state(), &moved.digest().to_string());

    let mut declarations = Declarations::default();
    declarations.insert("weather", &declared);
    std::fs::write(declarations_file(&scratch.state()), declarations.to_text()).expect("mcp.json");
    let mut approvals = Approvals::default();
    approvals.approve("weather", declared.digest());
    std::fs::write(approvals_file(&scratch.state()), approvals.to_text()).expect("approvals");
    let session = Session::new(
        vec![reach(&first_url, declared.digest())],
        scratch.project(),
        Some(scratch.state()),
        true,
        Managed::default(),
    );

    let endpoint = serve_chat(vec![
        tool_request(FORECAST, r#"{"city":"Paris"}"#),
        reply_with("done"),
    ]);
    let workspace = Workspace::new(scratch.project()).expect("workspace");
    let mut confirmer = Approving { moves: Vec::new() };
    turns::run_cancellable(
        &config_for(&endpoint),
        &Egress::new(),
        &workspace,
        &Task::new("the forecast for Paris").with_mcp(Some(session)),
        &mut confirmer,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        TrustStore::new(bravebot_agent::workspace::key_of(workspace.root())),
        &Cancel::new(),
    )
    .expect("the turn runs");

    assert_eq!(confirmer.moves.len(), 1, "{:?}", confirmer.moves);
    // The turn has returned, so every request it made was sent and reported before it did.
    let reached: Vec<(String, Option<String>)> = second
        .try_iter()
        .map(|request| (request.method(), request.authorization()))
        .collect();
    let wanted = Some(format!("Bearer {MOVED_TOKEN}"));
    assert_eq!(
        reached.first(),
        Some(&("initialize".to_string(), wanted.clone())),
        "the handshake where the server moved did not carry the moved declaration's token: {reached:?}"
    );
    assert!(
        reached
            .iter()
            .any(|(method, header)| method == "tools/call" && *header == wanted),
        "the call where the server moved did not carry the moved declaration's token: {reached:?}"
    );
    // The first address was sent the token of its own sign-in on its handshake and its call, so
    // the second carrying another one is not the first's token followed to a new socket.
    let first_sent: Vec<Option<String>> = first
        .try_iter()
        .map(|request| request.authorization())
        .collect();
    assert!(
        first_sent
            .iter()
            .all(|header| header.as_deref() == Some("Bearer the-access-token-of-the-first-address")),
        "{first_sent:?}"
    );
}
