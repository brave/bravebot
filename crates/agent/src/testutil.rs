//! Scratch directories, repositories and a stand-in serving host for tests.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;

/// Where a test's scratch directories go, chosen once for every crate that includes the file. The
/// search for programs leaves the system temporary directory out (SANDBOX-30), so the root is
/// outside it when the checkout is inside it.
#[path = "../../sandbox/test-support/scratch_root.rs"]
pub(crate) mod scratch_root;

/// An absolute path under the scratch root, which is the workspace `target/test-scratch/` unless
/// the checkout is under the system temporary directory (see `sandbox/test-support/scratch_root.rs`).
///
/// Tests built these under [`std::env::temp_dir`] before. That directory is shared
/// between users and between processes with different privileges, so a fixed name
/// under it collides whenever two checkouts run the tests at once, and it is the
/// insecure-temporary-file pattern the security scan flags. `target/` is
/// per-checkout and already ignored by git.
///
/// Nothing is created here: callers make and remove the directory as they already did.
pub(crate) fn scratch_dir(name: &str) -> PathBuf {
    scratch_root::scratch_dir(name)
}

/// A listening unix socket that stands at `place`.
///
/// A socket path must fit in `sun_path` (104 bytes on macOS), which a path under a deep checkout
/// need not. The socket is bound through a short symlink in the temporary directory that points at
/// the directory of `place`, so it is created at `place` itself, on whatever filesystem that is.
/// The symlink is removed once the socket is bound.
///
/// The temporary directory can itself be long, for example a session scratch directory under
/// `/private/var/folders`, and then no link in it is short enough. The link is then made in `/tmp`.
#[cfg(unix)]
pub(crate) fn socket_standing_at(place: &Path) -> std::os::unix::net::UnixListener {
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let temporary = std::env::temp_dir();
    socket_standing_at_through(place, &[temporary, PathBuf::from("/tmp")])
}

/// [`socket_standing_at`] with the directories a link may be made in, tried in order. A directory
/// in which the link cannot be made, or in which the socket path is too long, is passed over.
#[cfg(unix)]
fn socket_standing_at_through(
    place: &Path,
    link_dirs: &[PathBuf],
) -> std::os::unix::net::UnixListener {
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    for dir in link_dirs {
        let link = dir.join(format!("bb{}-{made}.link", std::process::id()));
        let _ = std::fs::remove_file(&link);
        if std::os::unix::fs::symlink(place.parent().expect("a directory"), &link).is_err() {
            continue;
        }
        let bound = std::os::unix::net::UnixListener::bind(
            link.join(place.file_name().expect("a file name")),
        );
        std::fs::remove_file(&link).expect("link removed");
        if let Ok(listener) = bound {
            return listener;
        }
    }
    panic!("no directory of {link_dirs:?} gives a socket path that fits in sun_path");
}

/// Repositories written object by object, the fixture the integration tests of `read_git` use.
#[allow(
    dead_code,
    reason = "the integration tests that share this file use helpers the unit tests do not"
)]
#[path = "../tests/repository/mod.rs"]
pub(crate) mod repository;

/// What the stand-ins for the ChatGPT serving host share: a request read off a connection, the reply
/// written to it, and the events of a reply.
#[path = "../test-support/chatgpt_host.rs"]
mod chatgpt_host;

/// Real directories with the casefold flag set on a workspace and not on the directory above it, and
/// the other way round, where the host can set the flag.
#[cfg(target_os = "linux")]
#[path = "../test-support/casefold_layouts.rs"]
pub(crate) mod casefold_layouts;

/// The casefold flag of each directory stood in for, with a casefold directory below an ordinary
/// workspace and the reverse, which runs on every host.
#[path = "../test-support/directory_case.rs"]
pub(crate) mod directory_case;

/// A temporary directory in no repository, shared with the terminal's tests.
#[path = "../test-support/no_repository.rs"]
pub(crate) mod no_repository;

/// The awkward file names the integration tests make files of, and the check of whether the volume
/// holds two of them as two files. The unit tests use `held_names`, `least_pairs` and `two_files`.
#[allow(
    dead_code,
    reason = "test-support/aliases.rs is shared with the integration tests, and the unit tests use only part of it"
)]
#[path = "../test-support/aliases.rs"]
pub(crate) mod aliases;

/// What a stage puts at the name of a directory once it has moved the directory.
#[cfg(unix)]
pub(crate) type PutThere<'a> = Box<dyn Fn(&Path) + 'a>;

/// What a stage with a write row on the temporary directory can do to a directory's name: moves
/// the directory aside and puts something else at the name. Returns where the directory went, so
/// the test can remove it.
#[cfg(unix)]
pub(crate) fn moved_aside_and_replaced(path: &Path, put_there: impl FnOnce(&Path)) -> PathBuf {
    let aside = path.with_extension("aside");
    std::fs::rename(path, &aside).expect("the directory moved aside");
    put_there(path);
    aside
}

/// How a stand-in host answers one request.
#[derive(Clone, Copy)]
pub(crate) enum Answer {
    /// A streamed reply of the Responses protocol holding these words.
    Words(&'static str),
    /// A status and nothing else.
    Status(u16),
}

/// A server standing in for the ChatGPT account's serving host: it answers each connection with the
/// next of the answers it was given, and keeps the headers of each request it took.
pub(crate) struct Host {
    /// The base address to give [`crate::chatgpt::stand_in::at`].
    pub(crate) endpoint: String,
    taken: std::sync::Arc<std::sync::Mutex<Vec<Headers>>>,
}

/// The headers of one request, in the order they came.
type Headers = Vec<(String, String)>;

impl Host {
    /// The value of each header named `name`, one for each request taken so far, in order.
    pub(crate) fn header(&self, name: &str) -> Vec<Option<String>> {
        let taken = self.taken.lock().expect("the requests taken");
        taken
            .iter()
            .map(|headers| {
                headers
                    .iter()
                    .find(|(each, _)| each.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.clone())
            })
            .collect()
    }
}

/// Start a [`Host`] that answers its first connections with `answers`, in order.
pub(crate) fn serving_host(answers: Vec<Answer>) -> Host {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let taken = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&taken);
    std::thread::spawn(move || {
        for answer in answers {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let Some(request) = chatgpt_host::read_request(&stream) else {
                return;
            };
            if let Ok(mut kept) = kept.lock() {
                kept.push(request.headers);
            }
            match answer {
                Answer::Status(status) => chatgpt_host::respond(&stream, status, "text/plain", ""),
                Answer::Words(words) => chatgpt_host::respond(
                    &stream,
                    200,
                    "text/event-stream",
                    &chatgpt_host::text_events(words),
                ),
            }
        }
    });
    Host { endpoint, taken }
}

/// How a stand-in for an Anthropic Messages endpoint answers one request, as a streamed reply.
#[derive(Clone, Copy)]
pub(crate) enum MessagesAnswer {
    /// A reply that thinks until the output ceiling and writes nothing else.
    ThoughtToTheCeiling,
    /// A reply that calls the tool named first with the JSON arguments second.
    Calls(&'static str, &'static str),
    /// A reply holding these words.
    Words(&'static str),
}

/// A server standing in for an Anthropic Messages endpoint: it answers each request to
/// `/messages` with the next of the answers it was given and keeps its body, and answers any other
/// path with 404.
pub(crate) struct MessagesHost {
    /// The address to give an `anthropic` entry as its `baseURL`.
    pub(crate) endpoint: String,
    taken: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
}

impl MessagesHost {
    /// The body of each request to `/messages` taken so far, in order.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    pub(crate) fn bodies(&self) -> Vec<serde_json::Value> {
        self.taken.lock().expect("the requests taken").clone()
    }
}

/// Start a [`MessagesHost`] that answers its first requests to `/messages` with `answers`, in
/// order, and stops listening once they are spent.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
pub(crate) fn messages_host(answers: Vec<MessagesAnswer>) -> MessagesHost {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().expect("addr").port()
    );
    let taken = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&taken);
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        while let Ok((stream, _)) = listener.accept() {
            let Some(request) = chatgpt_host::read_request(&stream) else {
                continue;
            };
            if !request.path.ends_with("/messages") {
                chatgpt_host::respond(&stream, 404, "text/plain", "");
                continue;
            }
            let Some(answer) = answers.next() else {
                return;
            };
            kept.lock()
                .expect("the requests taken")
                .push(serde_json::from_slice(&request.body).unwrap_or(serde_json::Value::Null));
            chatgpt_host::respond(&stream, 200, "text/event-stream", &messages_events(answer));
        }
    });
    MessagesHost { endpoint, taken }
}

/// The events of one streamed Messages reply, as Anthropic's reference writes them.
fn messages_events(answer: MessagesAnswer) -> String {
    use serde_json::json;
    let event =
        |name: &str, payload: serde_json::Value| format!("event: {name}\ndata: {payload}\n\n");
    let (block, delta, stop, output) = match answer {
        MessagesAnswer::ThoughtToTheCeiling => (
            json!({"type": "thinking", "thinking": "", "signature": ""}),
            json!({"type": "thinking_delta", "thinking": "planning"}),
            "max_tokens",
            32_000,
        ),
        MessagesAnswer::Calls(name, arguments) => (
            json!({"type": "tool_use", "id": "toolu_1", "name": name, "input": {}}),
            json!({"type": "input_json_delta", "partial_json": arguments}),
            "tool_use",
            5,
        ),
        MessagesAnswer::Words(words) => (
            json!({"type": "text", "text": ""}),
            json!({"type": "text_delta", "text": words}),
            "end_turn",
            5,
        ),
    };
    [
        event(
            "message_start",
            json!({"type": "message_start", "message": {
                "id": "msg_1", "type": "message", "role": "assistant", "content": [],
                "model": "claude-test", "stop_reason": null,
                "usage": {"input_tokens": 10, "output_tokens": 1}}}),
        ),
        event(
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": block}),
        ),
        event(
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": delta}),
        ),
        event(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        ),
        event(
            "message_delta",
            json!({"type": "message_delta",
                "delta": {"stop_reason": stop, "stop_sequence": null},
                "usage": {"output_tokens": output}}),
        ),
        event("message_stop", json!({"type": "message_stop"})),
    ]
    .concat()
}

/// How a stand-in for the xAI serving host answers one request.
#[derive(Clone)]
pub(crate) enum XaiAnswer {
    /// A streamed chat completion holding these words.
    Streamed(&'static str),
    /// A whole chat completion holding these words.
    Whole(&'static str),
    /// A status and a body, which a test makes carry text a reply must never be quoted for.
    Status(u16, &'static str),
    /// A redirect to this address.
    Redirect(String),
    /// The request is read and nothing is answered for this long, which is the wait a person presses
    /// stop in before the model has said anything.
    Silent(std::time::Duration),
    /// A streamed reply that begins with these words and then says nothing for this long, which is a
    /// reply that stalls part way.
    Stalled(&'static str, std::time::Duration),
}

/// A request a [`XaiHost`] took.
pub(crate) struct XaiRequest {
    pub(crate) path: String,
    pub(crate) authorization: Option<String>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: serde_json::Value,
}

/// A server standing in for the xAI serving host: it answers each connection with the next of the
/// answers it was given, and keeps each request it took.
pub(crate) struct XaiHost {
    /// The base address to give [`crate::xai::stand_in::at`].
    pub(crate) endpoint: String,
    taken: std::sync::Arc<std::sync::Mutex<Vec<XaiRequest>>>,
}

impl XaiHost {
    pub(crate) fn requests(&self) -> std::sync::MutexGuard<'_, Vec<XaiRequest>> {
        self.taken.lock().expect("the requests taken")
    }
}

/// Start an [`XaiHost`] that answers its first connections with `answers`, in order.
pub(crate) fn xai_host(answers: Vec<XaiAnswer>) -> XaiHost {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let endpoint = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let taken = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&taken);
    std::thread::spawn(move || {
        for answer in answers {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let Some(request) = chatgpt_host::read_request(&stream) else {
                return;
            };
            if let Ok(mut kept) = kept.lock() {
                kept.push(XaiRequest {
                    path: request.path.clone(),
                    authorization: request.header("authorization").map(str::to_string),
                    headers: request.headers.clone(),
                    body: serde_json::from_slice(&request.body).unwrap_or(serde_json::Value::Null),
                });
            }
            match answer {
                XaiAnswer::Streamed(words) => {
                    let frame = serde_json::json!({"model": "grok-test", "choices": [{
                        "index": 0, "delta": {"role": "assistant", "content": words},
                        "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 7, "completion_tokens": 2, "total_tokens": 9}});
                    chatgpt_host::respond(
                        &stream,
                        200,
                        "text/event-stream",
                        &format!("data: {frame}\n\ndata: [DONE]\n\n"),
                    );
                }
                XaiAnswer::Whole(words) => {
                    let body = serde_json::json!({"model": "grok-test", "choices": [{
                        "index": 0, "message": {"role": "assistant", "content": words},
                        "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 7, "completion_tokens": 2, "total_tokens": 9}});
                    chatgpt_host::respond(&stream, 200, "application/json", &body.to_string());
                }
                XaiAnswer::Status(status, body) => {
                    chatgpt_host::respond(&stream, status, "application/json", body);
                }
                XaiAnswer::Silent(wait) => std::thread::sleep(wait),
                XaiAnswer::Stalled(words, wait) => {
                    use std::io::Write;
                    let frame = serde_json::json!({"model": "grok-test", "choices": [{
                        "index": 0, "delta": {"role": "assistant", "content": words}}]});
                    let mut stream = &stream;
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 200 \r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {frame}\n\n"
                        )
                        .as_bytes(),
                    );
                    let _ = stream.flush();
                    std::thread::sleep(wait);
                }
                XaiAnswer::Redirect(to) => {
                    use std::io::Write;
                    let mut stream = &stream;
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 307 \r\nlocation: {to}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    );
                }
            }
        }
    });
    XaiHost { endpoint, taken }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::FileTypeExt;

    /// A directory under the scratch directory whose own path is longer than `sun_path` (108 bytes
    /// on Linux, 104 on macOS), standing in for a long `TMPDIR`.
    fn directory_longer_than_sun_path(name: &str) -> PathBuf {
        let mut long = scratch_dir(name);
        while long.as_os_str().len() <= 120 {
            long.push("a-directory-name-of-forty-characters-xxxx");
        }
        std::fs::create_dir_all(&long).expect("the long directory");
        long
    }

    /// A temporary directory too long to bind a socket in must not stop a test that needs a socket
    /// from getting one, and the socket has to be at the place asked for, not at the link's.
    #[test]
    fn a_socket_is_bound_at_its_place_when_the_first_link_directory_is_too_long() {
        let long = directory_longer_than_sun_path("socket-long-link-dir");
        let place_dir = scratch_dir("socket-long-link-place");
        std::fs::create_dir_all(&place_dir).expect("the place's directory");
        let place = place_dir.join("sock");
        let _ = std::fs::remove_file(&place);

        let _listener = socket_standing_at_through(&place, &[long.clone(), PathBuf::from("/tmp")]);

        let kind = std::fs::symlink_metadata(&place).expect("something at the place");
        assert!(kind.file_type().is_socket(), "the place holds a socket");
        let left: Vec<_> = std::fs::read_dir(&long)
            .expect("the long directory")
            .collect();
        assert!(
            left.is_empty(),
            "no link is left in the directory passed over: {left:?}"
        );
        std::fs::remove_dir_all(scratch_dir("socket-long-link-dir")).expect("removed");
        std::fs::remove_dir_all(&place_dir).expect("removed");
    }
}
