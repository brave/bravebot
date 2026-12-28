//! Connectors in the desktop front end: the MCP servers a person declares, approves and turns on
//! from the window (docs/specs/mcp-servers.md SERVERS-1, SERVERS-2, SERVERS-3, SERVERS-5).
//!
//! Driven through the binary with a home of the test's own, because the files written are the
//! person's own and a test in-process would be writing the developer's.

#![allow(clippy::disallowed_methods, reason = "the test names its program")]

use bravebot_config::mcp::{Backend, Declarations};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(60);

/// A home of a test's own under the build directory, outside any repository's `.bravebot`, removed
/// when the test ends.
struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("home/.bravebot")).expect("a home directory");
        Self {
            path: path.canonicalize().expect("a real scratch directory"),
        }
    }

    fn home(&self) -> PathBuf {
        self.path.join("home")
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.home().join(".bravebot").join(name)).unwrap_or_default()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct FrontEnd {
    child: Child,
    said: mpsc::Receiver<Value>,
    next: u64,
}

impl FrontEnd {
    fn start(home: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bravebot-rpc"))
            .env_clear()
            .env("HOME", home)
            .env("PATH", "/usr/bin:/bin")
            .env("BRAVEBOT_LOCALE", "en-US")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the built binary runs");
        let said = lines(child.stdout.take().expect("the front end answers"));
        Self {
            child,
            said,
            next: 0,
        }
    }

    /// Send a request and return its whole answer, `ok` or `error`.
    fn answered(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let line = json!({"id": id, "method": method, "params": params}).to_string();
        let stdin = self.child.stdin.as_mut().expect("requests are read");
        writeln!(stdin, "{line}").expect("the request is written");
        stdin.flush().expect("the request is sent");
        let deadline = std::time::Instant::now() + PATIENCE;
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match self.said.recv_timeout(left) {
                Ok(message) if message["id"] == id => return message,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        panic!("{method} was never answered");
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let answered = self.answered(method, params);
        answered
            .get("ok")
            .cloned()
            .unwrap_or_else(|| panic!("{method} failed: {answered}"))
    }

    fn refused(&mut self, method: &str, params: Value) -> String {
        let answered = self.answered(method, params);
        answered["error"]["message"]
            .as_str()
            .unwrap_or_else(|| panic!("{method} was not refused: {answered}"))
            .to_string()
    }
}

impl Drop for FrontEnd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lines(stdout: ChildStdout) -> mpsc::Receiver<Value> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && sender.send(value).is_err()
            {
                break;
            }
        }
    });
    receiver
}

fn remote(alias: &str, url: &str) -> Value {
    json!({"alias": alias, "transport": "http", "url": url})
}

fn with(mut params: Value, key: &str, value: Value) -> Value {
    params[key] = value;
    params
}

fn named<'a>(listed: &'a Value, alias: &str) -> Option<&'a Value> {
    listed["connectors"]
        .as_array()?
        .iter()
        .find(|connector| connector["alias"] == alias)
}

/// SERVERS-3: the form is not the approval. A preview writes nothing, and connecting takes back the
/// fingerprint of what was shown. Connected, the server is declared, approved and requested in the
/// home settings file; disconnected, only the request goes; removed, the declaration and approval go.
#[test]
fn a_connector_is_declared_approved_and_requested_only_as_it_was_shown() {
    let scratch = Scratch::new("bridge-connectors-remote");
    let mut front = FrontEnd::start(&scratch.home());

    let listed = front.call("connectors.list", json!({}));
    assert_eq!(listed["connectors"], json!([]));
    assert_eq!(listed["writable"], true);

    let form = remote("calc", "http://localhost:3333/mcp");
    let shown = front.call("connectors.preview", form.clone());
    assert_eq!(shown["transport"], "http");
    assert_eq!(shown["url"], "http://localhost:3333/mcp");
    assert_eq!(shown["exists"], false);
    let fingerprint = shown["fingerprint"]
        .as_str()
        .expect("a fingerprint")
        .to_string();
    assert!(
        scratch.file("mcp.json").is_empty(),
        "a preview wrote something"
    );

    // A form that changed after it was shown connects nothing.
    let moved = with(
        remote("calc", "http://localhost:4444/mcp"),
        "fingerprint",
        json!(fingerprint),
    );
    let said = front.refused("connectors.connect", moved);
    assert!(said.contains("other than what was shown"), "{said}");
    assert!(scratch.file("mcp.json").is_empty());

    let connected = front.call(
        "connectors.connect",
        with(form.clone(), "fingerprint", json!(fingerprint)),
    );
    let calc = named(&connected, "calc").expect("listed");
    assert_eq!(calc["connected"], true);
    assert_eq!(calc["approved"], true);
    assert_eq!(calc["requested"], true);
    assert!(scratch.file("mcp.json").contains("localhost:3333"));
    assert!(scratch.file("mcp-approved").contains(&fingerprint));
    let settings: Value = serde_json::from_str(&scratch.file("settings.json")).expect("json");
    assert_eq!(settings["mcp"]["request"], json!(["calc"]));

    let off = front.call("connectors.disconnect", json!({"alias": "calc"}));
    let calc = named(&off, "calc").expect("still declared");
    assert_eq!(calc["connected"], false);
    assert_eq!(calc["requested"], false);
    assert_eq!(calc["approved"], true, "turning it off keeps the approval");
    let settings: Value = serde_json::from_str(&scratch.file("settings.json")).expect("json");
    assert_eq!(settings["mcp"]["request"], json!([]));

    let gone = front.call("connectors.remove", json!({"alias": "calc"}));
    assert!(named(&gone, "calc").is_none());
    assert!(!scratch.file("mcp.json").contains("calc"));
    assert!(!scratch.file("mcp-approved").contains(&fingerprint));
}

/// SERVERS-3: removing a connector rewrites the approvals file, so an approvals file that cannot be
/// read refuses the removal, and a refused removal changes nothing: the approvals file, the
/// declaration and the home settings file's request all stay, so the connector stays on.
#[test]
fn removing_a_connector_leaves_an_approvals_file_it_cannot_read() {
    let scratch = Scratch::new("bridge-connectors-unreadable-approvals");
    let mut front = FrontEnd::start(&scratch.home());
    for (alias, url) in [
        ("calc", "http://localhost:3333/mcp"),
        ("other", "http://localhost:4444/mcp"),
    ] {
        let form = remote(alias, url);
        let shown = front.call("connectors.preview", form.clone());
        front.call(
            "connectors.connect",
            with(form, "fingerprint", shown["fingerprint"].clone()),
        );
    }

    let settings = scratch.file("settings.json");
    let requested: Value = serde_json::from_str(&settings).expect("json");
    assert_eq!(requested["mcp"]["request"], json!(["calc", "other"]));

    let approvals = scratch.home().join(".bravebot/mcp-approved");
    let readable = scratch.file("mcp-approved");
    let mut text = readable.clone();
    text.push_str(&"#".repeat(70 * 1024));
    std::fs::write(&approvals, &text).expect("an approvals file too large to read");

    let said = front.refused("connectors.remove", json!({"alias": "calc"}));
    assert!(said.contains("mcp-approved cannot be read"), "{said}");
    assert_eq!(
        std::fs::read_to_string(&approvals).expect("still there"),
        text,
        "the approvals file was written over"
    );
    assert!(scratch.file("mcp.json").contains("calc"));
    assert_eq!(
        scratch.file("settings.json"),
        settings,
        "the refused removal changed the home settings file"
    );

    // Readable again, calc is on as it was, and the same removal goes through and takes calc's
    // request with it.
    std::fs::write(&approvals, &readable).expect("a readable approvals file");
    let listed = front.call("connectors.list", json!({}));
    assert_eq!(named(&listed, "calc").expect("declared")["connected"], true);
    let gone = front.call("connectors.remove", json!({"alias": "calc"}));
    assert!(named(&gone, "calc").is_none());
    assert_eq!(named(&gone, "other").expect("declared")["connected"], true);
    let requested: Value = serde_json::from_str(&scratch.file("settings.json")).expect("json");
    assert_eq!(requested["mcp"]["request"], json!(["other"]));
}

/// A declarations file that cannot be read refuses a removal before the home settings file is
/// written, so a removal the window reports refused has not turned the connector off.
#[test]
fn removing_a_connector_leaves_the_request_when_the_declarations_cannot_be_read() {
    let scratch = Scratch::new("bridge-connectors-unreadable-declarations");
    let mut front = FrontEnd::start(&scratch.home());
    let form = remote("calc", "http://localhost:3333/mcp");
    let shown = front.call("connectors.preview", form.clone());
    front.call(
        "connectors.connect",
        with(form, "fingerprint", shown["fingerprint"].clone()),
    );
    let settings = scratch.file("settings.json");
    let requested: Value = serde_json::from_str(&settings).expect("json");
    assert_eq!(requested["mcp"]["request"], json!(["calc"]));

    let declarations = scratch.home().join(".bravebot/mcp.json");
    std::fs::write(&declarations, "not json").expect("a declarations file that cannot be read");

    let said = front.refused("connectors.remove", json!({"alias": "calc"}));
    assert!(said.contains("mcp.json cannot be read"), "{said}");
    assert_eq!(scratch.file("mcp.json"), "not json");
    assert_eq!(
        scratch.file("settings.json"),
        settings,
        "the refused removal changed the home settings file"
    );
}

/// Adding a connector cannot quietly change another of the same name. A settings page that means
/// to change one says so.
#[test]
fn a_connector_of_the_same_name_is_replaced_only_when_asked() {
    let scratch = Scratch::new("bridge-connectors-replace");
    let mut front = FrontEnd::start(&scratch.home());
    let first = remote("calc", "http://localhost:3333/mcp");
    let shown = front.call("connectors.preview", first.clone());
    front.call(
        "connectors.connect",
        with(first, "fingerprint", shown["fingerprint"].clone()),
    );

    let second = remote("calc", "http://localhost:4444/mcp");
    let shown = front.call("connectors.preview", second.clone());
    assert_eq!(shown["exists"], true);
    assert_eq!(shown["same"], false);
    let said = front.refused(
        "connectors.connect",
        with(second.clone(), "fingerprint", shown["fingerprint"].clone()),
    );
    assert!(said.contains("exists already"), "{said}");
    assert!(scratch.file("mcp.json").contains("3333"));

    let replaced = front.call(
        "connectors.connect",
        with(
            with(second, "fingerprint", shown["fingerprint"].clone()),
            "replace",
            json!(true),
        ),
    );
    assert_eq!(
        named(&replaced, "calc").unwrap()["url"],
        "http://localhost:4444/mcp"
    );
    assert_eq!(named(&replaced, "calc").unwrap()["connected"], true);
}

/// SERVERS-10: a stored value is written to the declarations and never sent back to the window,
/// a settings page keeps it without the person typing it again, and a program found through PATH
/// is given PATH.
#[test]
fn a_stored_value_is_kept_and_never_shown() {
    let scratch = Scratch::new("bridge-connectors-stored");
    let mut front = FrontEnd::start(&scratch.home());
    let form = json!({"alias": "github", "transport": "stdio",
        "command": ["github-mcp-server", "stdio", "--read-only"],
        "variables": [{"name": "GITHUB_PERSONAL_ACCESS_TOKEN", "value": "a-secret-token"}]});

    let shown = front.call("connectors.preview", form.clone());
    assert!(!shown.to_string().contains("a-secret-token"), "{shown}");
    assert_eq!(
        shown["variables"],
        json!([{"name": "GITHUB_PERSONAL_ACCESS_TOKEN", "stored": true},
               {"name": "PATH", "stored": false}])
    );
    let listed = front.call(
        "connectors.connect",
        with(form, "fingerprint", shown["fingerprint"].clone()),
    );
    assert!(!listed.to_string().contains("a-secret-token"), "{listed}");
    assert!(scratch.file("mcp.json").contains("a-secret-token"));

    // Another flag, and the token kept rather than typed again.
    let changed = json!({"alias": "github", "transport": "stdio",
        "command": ["github-mcp-server", "stdio", "--read-only", "--lockdown-mode"],
        "variables": [{"name": "GITHUB_PERSONAL_ACCESS_TOKEN", "keep": true}]});
    let shown = front.call("connectors.preview", changed.clone());
    assert_eq!(shown["exists"], true);
    assert!(!shown.to_string().contains("a-secret-token"), "{shown}");
    front.call(
        "connectors.connect",
        with(
            with(changed, "fingerprint", shown["fingerprint"].clone()),
            "replace",
            json!(true),
        ),
    );
    let declared = scratch.file("mcp.json");
    assert!(declared.contains("--lockdown-mode"), "{declared}");
    assert!(declared.contains("a-secret-token"), "{declared}");

    // Nothing to keep is refused rather than read as empty.
    let said = front.refused(
        "connectors.preview",
        json!({"alias": "other", "transport": "stdio", "command": ["x"],
            "variables": [{"name": "TOKEN", "keep": true}]}),
    );
    assert!(said.contains("no stored value"), "{said}");
}

/// SERVERS-15: the settings page has no field for a server's bounds, so changing the connector it
/// edits leaves the ones the person declared where they were.
#[test]
fn editing_a_connector_keeps_the_bounds_its_declaration_gave() {
    let scratch = Scratch::new("bridge-connectors-timeouts");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {"calc": {"transport": "http", "url": "http://localhost/mcp",
            "startup_timeout_secs": 7, "tool_timeout_secs": 300}}}"#,
    )
    .expect("a declaration");
    let mut front = FrontEnd::start(&scratch.home());

    let form = remote("calc", "http://localhost/moved");
    let shown = front.call("connectors.preview", form.clone());
    assert_eq!(shown["exists"], true);
    front.call(
        "connectors.connect",
        with(
            with(form, "fingerprint", shown["fingerprint"].clone()),
            "replace",
            json!(true),
        ),
    );

    let declared = scratch.file("mcp.json");
    assert!(declared.contains("http://localhost/moved"), "{declared}");
    assert!(
        declared.contains("\"startup_timeout_secs\": 7"),
        "{declared}"
    );
    assert!(
        declared.contains("\"tool_timeout_secs\": 300"),
        "{declared}"
    );
}

/// SERVERS-21: the settings page has no field for asking about every call, so editing a connector
/// declared to ask keeps the property, on either transport. The fingerprint the page shows and
/// approves is the digest of the declaration with the property, so the approval binds to it and a
/// declaration without it is a change.
#[test]
fn editing_a_connector_declared_to_ask_every_call_keeps_that_and_approves_it() {
    let scratch = Scratch::new("bridge-connectors-asks");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "cookies": {"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "cookies"],
                "variables": ["PATH"], "ask_every_call": true},
            "calc": {"transport": "http", "url": "http://localhost/mcp", "ask_every_call": true}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let same_stdio = json!({"alias": "cookies", "transport": "stdio",
        "command": ["bravebot-browser", "mcp", "--group", "cookies"],
        "variables": [{"name": "PATH"}]});
    let edited_stdio = json!({"alias": "cookies", "transport": "stdio",
        "command": ["bravebot-browser", "mcp", "--group", "cookies"],
        "variables": [{"name": "PATH"}, {"name": "LANG"}]});
    let same_http = remote("calc", "http://localhost/mcp");
    let edited_http = remote("calc", "http://localhost/moved");

    // Submitting what the listing shows is the declaration it already has.
    for form in [&same_stdio, &same_http] {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["same"], true, "{shown}");
        assert_eq!(shown["asks_every_call"], true, "{shown}");
    }

    for (alias, form) in [("cookies", edited_stdio), ("calc", edited_http)] {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["exists"], true, "{alias}: {shown}");
        assert_eq!(shown["same"], false, "{alias}: {shown}");
        assert_eq!(shown["asks_every_call"], true, "{alias}: {shown}");
        let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
        front.call(
            "connectors.connect",
            with(
                with(form, "fingerprint", json!(fingerprint)),
                "replace",
                json!(true),
            ),
        );

        let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
        let written = declared
            .get(alias)
            .expect("still declared")
            .declaration
            .expect("a declaration");
        assert!(
            written.asks_every_call(),
            "{alias}: {}",
            scratch.file("mcp.json")
        );
        // What was approved is the declaration that asks, not the one without the property.
        assert_eq!(written.digest().to_string(), fingerprint, "{alias}");
        assert_ne!(
            written
                .clone()
                .asking_every_call(false)
                .digest()
                .to_string(),
            fingerprint,
            "{alias}"
        );
        assert!(
            scratch.file("mcp-approved").contains(fingerprint),
            "{alias}"
        );
    }

    let listed = front.call("connectors.list", json!({}));
    for alias in ["cookies", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(connector["asks_every_call"], true, "{alias}: {connector}");
        assert_eq!(connector["approved"], true, "{alias}: {connector}");
    }
}

/// SERVERS-31: the settings page has no field for sending the run's number, so editing a connector
/// declared to send it keeps the property, on either transport, and the fingerprint the page
/// approves is the digest of the declaration with it. A listing shows the property.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn editing_a_connector_declared_to_send_the_delegate_number_keeps_that_and_approves_it() {
    let scratch = Scratch::new("bridge-connectors-number");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "probe": {"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "probe"],
                "variables": ["PATH"], "send_delegate_number": true},
            "calc": {"transport": "http", "url": "http://localhost/mcp", "send_delegate_number": true},
            "plain": {"transport": "http", "url": "http://localhost/plain"}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let listed = front.call("connectors.list", json!({}));
    for alias in ["probe", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(
            connector["sends_delegate_number"], true,
            "{alias}: {connector}"
        );
    }
    let plain = named(&listed, "plain").expect("listed");
    assert_eq!(plain["sends_delegate_number"], false, "{plain}");

    let edited_stdio = json!({"alias": "probe", "transport": "stdio",
        "command": ["bravebot-browser", "mcp", "--group", "probe"],
        "variables": [{"name": "PATH"}, {"name": "LANG"}]});
    let edited_http = remote("calc", "http://localhost/moved");
    for (alias, form) in [("probe", edited_stdio), ("calc", edited_http)] {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["exists"], true, "{alias}: {shown}");
        assert_eq!(shown["same"], false, "{alias}: {shown}");
        let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
        front.call(
            "connectors.connect",
            with(
                with(form, "fingerprint", json!(fingerprint)),
                "replace",
                json!(true),
            ),
        );

        let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
        let written = declared
            .get(alias)
            .expect("still declared")
            .declaration
            .expect("a declaration");
        assert!(
            written.sends_delegate_number(),
            "{alias}: {}",
            scratch.file("mcp.json")
        );
        assert_eq!(written.digest().to_string(), fingerprint, "{alias}");
        assert_ne!(
            written
                .clone()
                .sending_delegate_number(false)
                .digest()
                .to_string(),
            fingerprint,
            "{alias}"
        );
    }

    let listed = front.call("connectors.list", json!({}));
    for alias in ["probe", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(
            connector["sends_delegate_number"], true,
            "{alias}: {connector}"
        );
        assert_eq!(connector["approved"], true, "{alias}: {connector}");
    }
}

/// SERVERS-32: the settings page has no field for vouching for a server's results, so editing a
/// connector declared trusted keeps the property, on either transport, and the fingerprint the page
/// approves is the digest of the declaration with it. A listing shows the property, and a form that
/// creates a connector declares it untrusted. Rejects an edit that rebuilds the declaration without
/// the flag, which would silently turn a vouched-for server into an untrusted one (or, built the
/// other way round, a vouching nobody gave into a page edit).
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn editing_a_connector_declared_trusted_keeps_that_and_approves_it() {
    let scratch = Scratch::new("bridge-connectors-trusted");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "probe": {"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "probe"],
                "variables": ["PATH"], "trusted": true},
            "calc": {"transport": "http", "url": "http://localhost/mcp", "trusted": true},
            "plain": {"transport": "http", "url": "http://localhost/plain"}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let listed = front.call("connectors.list", json!({}));
    for alias in ["probe", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(connector["trusted"], true, "{alias}: {connector}");
    }
    let plain = named(&listed, "plain").expect("listed");
    assert_eq!(plain["trusted"], false, "{plain}");

    let edited_stdio = json!({"alias": "probe", "transport": "stdio",
        "command": ["bravebot-browser", "mcp", "--group", "probe"],
        "variables": [{"name": "PATH"}, {"name": "LANG"}]});
    let edited_http = remote("calc", "http://localhost/moved");
    for (alias, form) in [("probe", edited_stdio), ("calc", edited_http)] {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["exists"], true, "{alias}: {shown}");
        assert_eq!(shown["same"], false, "{alias}: {shown}");
        let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
        front.call(
            "connectors.connect",
            with(
                with(form, "fingerprint", json!(fingerprint)),
                "replace",
                json!(true),
            ),
        );

        let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
        let written = declared
            .get(alias)
            .expect("still declared")
            .declaration
            .expect("a declaration");
        assert!(
            written.is_trusted(),
            "{alias}: {}",
            scratch.file("mcp.json")
        );
        assert_eq!(written.digest().to_string(), fingerprint, "{alias}");
        assert_ne!(
            written.clone().trusting(false).digest().to_string(),
            fingerprint,
            "{alias}"
        );
    }

    let listed = front.call("connectors.list", json!({}));
    for alias in ["probe", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(connector["trusted"], true, "{alias}: {connector}");
        assert_eq!(connector["approved"], true, "{alias}: {connector}");
    }

    // A connector the page creates is not vouched for.
    let created = remote("fresh", "http://localhost/fresh");
    let shown = front.call("connectors.preview", created.clone());
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    front.call(
        "connectors.connect",
        with(created, "fingerprint", json!(fingerprint)),
    );
    let listed = front.call("connectors.list", json!({}));
    let fresh = named(&listed, "fresh").expect("listed");
    assert_eq!(fresh["trusted"], false, "{fresh}");
}

/// SERVERS-33: the settings page has no field for the shapes a person reads a tool's results by,
/// so a listing names the tools that have one, and editing such a connector keeps the shapes, on
/// either transport. The fingerprint the page approves is the digest of the declaration with
/// them, and the declaration without them is a different fingerprint. A connector the page
/// creates has none. Rejects an edit that rebuilds the declaration without the shapes, which would
/// silently stop releasing the results the person's shape allowed, or leave an approval bound to
/// a declaration that is not the one written.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn editing_a_connector_that_reads_results_by_a_shape_keeps_it_and_approves_it() {
    let scratch = Scratch::new("bridge-connectors-result-shapes");
    let shapes = r#"{"state": {"energy": {"type":"integer","min":0,"max":100},
        "team": {"type":"enum","values":["red","blue"]}}}"#;
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        format!(
            r#"{{"servers": {{
            "probe": {{"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "probe"],
                "variables": ["PATH"], "result_shapes": {shapes}}},
            "calc": {{"transport": "http", "url": "http://localhost/mcp", "result_shapes": {shapes}}},
            "plain": {{"transport": "http", "url": "http://localhost/plain"}}}}}}"#
        ),
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let listed = front.call("connectors.list", json!({}));
    for alias in ["probe", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(
            connector["result_shapes"],
            json!(["state"]),
            "{alias}: {connector}"
        );
    }
    let plain = named(&listed, "plain").expect("listed");
    assert_eq!(plain["result_shapes"], json!([]), "{plain}");

    let edited_stdio = json!({"alias": "probe", "transport": "stdio",
        "command": ["bravebot-browser", "mcp", "--group", "probe"],
        "variables": [{"name": "PATH"}, {"name": "LANG"}]});
    let edited_http = remote("calc", "http://localhost/moved");
    for (alias, form) in [("probe", edited_stdio), ("calc", edited_http)] {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["exists"], true, "{alias}: {shown}");
        assert_eq!(shown["same"], false, "{alias}: {shown}");
        let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
        front.call(
            "connectors.connect",
            with(
                with(form, "fingerprint", json!(fingerprint)),
                "replace",
                json!(true),
            ),
        );

        let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
        let written = declared
            .get(alias)
            .expect("still declared")
            .declaration
            .expect("a declaration");
        assert!(
            written.result_shapes().get("state").is_some(),
            "{alias}: {}",
            scratch.file("mcp.json")
        );
        assert_eq!(written.digest().to_string(), fingerprint, "{alias}");
        let without = written
            .clone()
            .shaping(Default::default())
            .expect("no shapes is allowed");
        assert_ne!(without.digest().to_string(), fingerprint, "{alias}");
    }

    let listed = front.call("connectors.list", json!({}));
    for alias in ["probe", "calc"] {
        let connector = named(&listed, alias).expect("listed");
        assert_eq!(
            connector["result_shapes"],
            json!(["state"]),
            "{alias}: {connector}"
        );
        assert_eq!(connector["approved"], true, "{alias}: {connector}");
    }

    // A connector the page creates reads its results by no shape.
    let created = remote("fresh", "http://localhost/fresh");
    let shown = front.call("connectors.preview", created.clone());
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    front.call(
        "connectors.connect",
        with(created, "fingerprint", json!(fingerprint)),
    );
    let listed = front.call("connectors.list", json!({}));
    let fresh = named(&listed, "fresh").expect("listed");
    assert_eq!(fresh["result_shapes"], json!([]), "{fresh}");
}

/// SERVERS-22: the settings page has no field for the arguments that take a choice, so editing a
/// connector that names some keeps them. The fingerprint the page shows and approves is the digest
/// of the declaration with them, so submitting what the listing shows is the declaration it already
/// has, the approval binds to the pairs, and a declaration without them is a change. A connector
/// edited to be reached by URL keeps none, since a remote server declares none, and keeps asking
/// every call.
#[test]
fn editing_a_connector_that_names_choice_arguments_keeps_them_and_approves_them() {
    let scratch = Scratch::new("bridge-connectors-choices");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "input": {"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "input"],
                "variables": ["PATH"], "ask_every_call": true,
                "choice_arguments": {"click_element": ["element_number"],
                    "type_text": ["element_number"]}},
            "moved": {"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "input"],
                "variables": ["PATH"], "ask_every_call": true,
                "choice_arguments": {"click_element": ["element_number"]}}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let command = |alias: &str, variables: Value| {
        json!({"alias": alias, "transport": "stdio",
            "command": ["bravebot-browser", "mcp", "--group", "input"],
            "variables": variables})
    };
    let same = command("input", json!([{"name": "PATH"}]));
    let shown = front.call("connectors.preview", same.clone());
    assert_eq!(shown["same"], true, "{shown}");

    let edited = command("input", json!([{"name": "PATH"}, {"name": "LANG"}]));
    let shown = front.call("connectors.preview", edited.clone());
    assert_eq!(shown["exists"], true, "{shown}");
    assert_eq!(shown["same"], false, "{shown}");
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    front.call(
        "connectors.connect",
        with(
            with(edited, "fingerprint", json!(fingerprint)),
            "replace",
            json!(true),
        ),
    );

    let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
    let written = declared
        .get("input")
        .expect("still declared")
        .declaration
        .expect("a declaration");
    let kept: bravebot_config::mcp::ChoiceArguments = [
        (
            "click_element".to_string(),
            ["element_number".to_string()].into(),
        ),
        (
            "type_text".to_string(),
            ["element_number".to_string()].into(),
        ),
    ]
    .into();
    assert_eq!(
        written.choice_arguments(),
        &kept,
        "{}",
        scratch.file("mcp.json")
    );
    assert!(written.asks_every_call());
    // What was approved is the declaration with the pairs, not the one without them.
    assert_eq!(written.digest().to_string(), fingerprint);
    assert_ne!(
        written
            .clone()
            .choosing(Default::default())
            .expect("the same declaration without them")
            .digest()
            .to_string(),
        fingerprint
    );
    assert!(scratch.file("mcp-approved").contains(fingerprint));

    let remote = with(
        remote("moved", "http://localhost/mcp"),
        "variables",
        json!([]),
    );
    let shown = front.call("connectors.preview", remote.clone());
    assert_eq!(shown["exists"], true, "{shown}");
    assert_eq!(shown["asks_every_call"], true, "{shown}");
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    front.call(
        "connectors.connect",
        with(
            with(remote, "fingerprint", json!(fingerprint)),
            "replace",
            json!(true),
        ),
    );
    let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
    let written = declared
        .get("moved")
        .expect("still declared")
        .declaration
        .expect("a declaration");
    assert!(written.asks_every_call());
    assert!(written.choice_arguments().is_empty());
    assert_eq!(written.digest().to_string(), fingerprint);
    assert_eq!(
        scratch.file("mcp.json").matches("choice_arguments").count(),
        1,
        "{}",
        scratch.file("mcp.json")
    );
}

/// SERVERS-29: the settings page has no field for the senders whose events a server may hand
/// over, so editing a connector that lists some keeps them. The fingerprint the page shows and
/// approves is the digest of the declaration with the list, so a declaration that lost it would be
/// a different one, and the person's list would be gone.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn editing_a_connector_that_lists_event_senders_keeps_them_and_approves_them() {
    let scratch = Scratch::new("bridge-connectors-event-senders");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "chat": {"transport": "stdio", "argv": ["chat-server"],
                "variables": ["PATH"], "event_senders": ["alice"]}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let edited = json!({"alias": "chat", "transport": "stdio", "command": ["chat-server"],
        "variables": [{"name": "PATH"}, {"name": "LANG"}]});
    let shown = front.call("connectors.preview", edited.clone());
    assert_eq!(shown["exists"], true, "{shown}");
    assert_eq!(shown["same"], false, "{shown}");
    // The review page draws the list it approves, by name.
    assert_eq!(shown["event_senders"], json!(["alice"]), "{shown}");
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    front.call(
        "connectors.connect",
        with(
            with(edited, "fingerprint", json!(fingerprint)),
            "replace",
            json!(true),
        ),
    );

    let declared = Declarations::parse(&scratch.file("mcp.json")).expect("declarations");
    let written = declared
        .get("chat")
        .expect("still declared")
        .declaration
        .expect("a declaration");
    assert_eq!(
        written.event_senders(),
        ["alice".to_string()].as_slice(),
        "{}",
        scratch.file("mcp.json")
    );
    // What was approved is the declaration with the list.
    assert_eq!(written.digest().to_string(), fingerprint);
    assert!(scratch.file("mcp-approved").contains(fingerprint));
}

/// SERVERS-3, SERVERS-26: the form has no field for the arguments a row may fill or the tools the
/// plan covers, so editing a connector keeps them, and the declaration approved is the one with
/// them. A connector edited to be reached by URL keeps neither, since a remote declaration cannot
/// hold them, and is not refused for it. The regression it rejects is an edit that writes the
/// connector without them under a new digest.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn editing_a_connector_that_names_apply_arguments_keeps_them_and_what_the_plan_covers() {
    let scratch = Scratch::new("bridge-connectors-apply");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "notes": {"transport": "stdio", "argv": ["notes-server"], "variables": ["PATH"],
                "apply_arguments": {"write": {"path": "entry"}}, "covered_tools": ["write"]},
            "moved": {"transport": "stdio", "argv": ["notes-server"], "variables": ["PATH"],
                "apply_arguments": {"write": {"path": "entry"}}, "covered_tools": ["write"]}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());
    let written = |alias: &str| {
        Declarations::parse(&scratch.file("mcp.json"))
            .expect("declarations")
            .get(alias)
            .expect("still declared")
            .declaration
            .expect("a declaration")
    };

    // The form the listing sends back unchanged resolves to the declaration as it is.
    let unchanged = json!({"alias": "notes", "transport": "stdio", "command": ["notes-server"],
        "variables": [{"name": "PATH"}]});
    let shown = front.call("connectors.preview", unchanged);
    assert_eq!(shown["exists"], true, "{shown}");
    assert_eq!(shown["same"], true, "{shown}");

    let edits = [
        (
            "notes",
            json!({"alias": "notes", "transport": "stdio", "command": ["notes-server"],
                "variables": [{"name": "PATH"}, {"name": "LANG"}]}),
        ),
        ("moved", remote("moved", "http://localhost/mcp")),
    ];
    for (alias, form) in edits {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["exists"], true, "{alias}: {shown}");
        assert_eq!(shown["same"], false, "{alias}: {shown}");
        // The preview shows what is approved: the arguments a row may fill and the covered tools,
        // or none on a connector reached by URL.
        let (apply, covered) = if alias == "notes" {
            (json!({"write": {"path": "entry"}}), json!(["write"]))
        } else {
            (json!({}), json!([]))
        };
        assert_eq!(shown["apply_arguments"], apply, "{alias}: {shown}");
        assert_eq!(shown["covered_tools"], covered, "{alias}: {shown}");
        assert_eq!(shown["openshell_image"], Value::Null, "{alias}: {shown}");
        let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
        let listed = front.call(
            "connectors.connect",
            with(
                with(form, "fingerprint", json!(fingerprint)),
                "replace",
                json!(true),
            ),
        );
        // The listing after the connect shows what the preview showed.
        let after = named(&listed, alias).expect("declared");
        assert_eq!(after["apply_arguments"], apply, "{alias}: {listed}");
        assert_eq!(after["covered_tools"], covered, "{alias}: {listed}");
        assert_eq!(after["openshell_image"], Value::Null, "{alias}: {listed}");
        // What was approved is the declaration as written.
        assert_eq!(written(alias).digest().to_string(), fingerprint, "{alias}");
        assert!(
            scratch.file("mcp-approved").contains(fingerprint),
            "{alias}"
        );
    }

    let notes = written("notes");
    assert_eq!(
        serde_json::to_value(notes.apply_arguments()).expect("serializable"),
        json!({"write": {"path": "entry"}}),
        "{}",
        scratch.file("mcp.json")
    );
    assert_eq!(
        notes.covered_tools().iter().collect::<Vec<_>>(),
        ["write"],
        "{}",
        scratch.file("mcp.json")
    );

    let moved = written("moved");
    assert_eq!(moved.transport(), "http");
    assert!(moved.apply_arguments().is_empty());
    assert!(moved.covered_tools().is_empty());
}

/// An image pinned to a digest, as `bravebot mcp add --openshell` writes one.
const PINNED: &str =
    "ghcr.io/x/y@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn openshell(alias: &str, argv: &[&str]) -> String {
    json!({"servers": {alias: {"transport": "stdio", "argv": argv,
        "backend": "openshell", "image": PINNED}}})
    .to_string()
}

/// SERVERS-3, SERVERS-23: the form has no field for the OpenShell sandbox, so editing a connector
/// that runs in one keeps the sandbox and its image, and the program is looked for in the image, so
/// no `PATH` is added. The regression it rejects is an edit that writes the connector as a native
/// server with `PATH` under a new digest, which would start it on this machine.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn editing_an_openshell_connector_keeps_its_sandbox_and_asks_for_no_path() {
    let scratch = Scratch::new("bridge-connectors-openshell");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        openshell("boxed", &["notes-server"]),
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    // The form the listing sends back unchanged resolves to the declaration as it is.
    let unchanged = json!({"alias": "boxed", "transport": "stdio", "command": ["notes-server"],
        "variables": []});
    let shown = front.call("connectors.preview", unchanged);
    assert_eq!(shown["exists"], true, "{shown}");
    assert_eq!(shown["same"], true, "{shown}");
    assert_eq!(shown["openshell_image"], PINNED, "{shown}");

    let form = json!({"alias": "boxed", "transport": "stdio",
        "command": ["notes-server", "--quiet"], "variables": []});
    let shown = front.call("connectors.preview", form.clone());
    assert_eq!(shown["same"], false, "{shown}");
    assert_eq!(shown["openshell_image"], PINNED, "{shown}");
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    let listed = front.call(
        "connectors.connect",
        with(
            with(form, "fingerprint", json!(fingerprint)),
            "replace",
            json!(true),
        ),
    );
    // The listing after the connect still shows the sandbox and its image.
    let after = named(&listed, "boxed").expect("declared");
    assert_eq!(after["openshell_image"], PINNED, "{listed}");
    assert_eq!(after["apply_arguments"], json!({}), "{listed}");
    assert_eq!(after["covered_tools"], json!([]), "{listed}");

    let written = Declarations::parse(&scratch.file("mcp.json"))
        .expect("declarations")
        .get("boxed")
        .expect("still declared")
        .declaration
        .expect("a declaration");
    assert_eq!(
        written.backend(),
        &Backend::OpenShell {
            image: PINNED.to_string()
        },
        "{}",
        scratch.file("mcp.json")
    );
    assert!(
        written.variables().is_empty(),
        "{}",
        scratch.file("mcp.json")
    );
    assert_eq!(written.digest().to_string(), fingerprint);
    assert!(scratch.file("mcp-approved").contains(fingerprint));
}

/// SERVERS-23, SERVERS-24: a server in a sandbox is given no variable, directory or file of this
/// machine, and a session refuses to start one that names any. So an edit of an OpenShell connector
/// that adds one is refused with the session's own reason, by the preview and by the connect, and
/// nothing is written.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_openshell_connector_edited_to_share_a_variable_or_directory_is_refused() {
    let scratch = Scratch::new("bridge-connectors-openshell-shared");
    let declared = openshell("boxed", &["notes-server"]);
    std::fs::write(scratch.home().join(".bravebot/mcp.json"), &declared).expect("declarations");
    let file = scratch.home().join("notes.txt");
    std::fs::write(&file, "notes").expect("a file to name");
    let mut front = FrontEnd::start(&scratch.home());

    let variables = "a server that runs in OpenShell is passed no variables yet; remove variables \
                     and env from its declaration";
    let files = "a server that runs in OpenShell reads only its image; remove reads and directory \
                 from its declaration";
    let forms = [
        (
            json!({"alias": "boxed", "transport": "stdio", "command": ["notes-server"],
                "variables": [{"name": "TOKEN"}]}),
            variables,
        ),
        (
            json!({"alias": "boxed", "transport": "stdio", "command": ["notes-server"],
                "variables": [{"name": "TOKEN", "value": "secret"}]}),
            variables,
        ),
        (
            json!({"alias": "boxed", "transport": "stdio", "command": ["notes-server"],
                "variables": [], "directory": "/"}),
            files,
        ),
        (
            json!({"alias": "boxed", "transport": "stdio",
                "command": ["notes-server", file.display().to_string()], "variables": []}),
            files,
        ),
    ];
    for (form, reason) in forms {
        let said = front.refused("connectors.preview", form.clone());
        assert_eq!(said, reason, "{form}");
        let said = front.refused(
            "connectors.connect",
            with(
                with(form.clone(), "fingerprint", json!("anything")),
                "replace",
                json!(true),
            ),
        );
        assert_eq!(said, reason, "{form}");
        assert_eq!(scratch.file("mcp.json"), declared, "{form}");
    }
    assert!(scratch.file("mcp-approved").is_empty());
}

/// SERVERS-3, SERVERS-23: a connector reached by URL cannot run in a sandbox, so an OpenShell
/// connector edited to be reached by URL drops the sandbox and is not refused for it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_openshell_connector_edited_to_be_reached_by_url_drops_its_sandbox() {
    let scratch = Scratch::new("bridge-connectors-openshell-remote");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        openshell("boxed", &["notes-server"]),
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let form = remote("boxed", "http://localhost/mcp");
    let shown = front.call("connectors.preview", form.clone());
    assert_eq!(shown["openshell_image"], Value::Null, "{shown}");
    let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
    front.call(
        "connectors.connect",
        with(
            with(form, "fingerprint", json!(fingerprint)),
            "replace",
            json!(true),
        ),
    );

    let written = Declarations::parse(&scratch.file("mcp.json"))
        .expect("declarations")
        .get("boxed")
        .expect("still declared")
        .declaration
        .expect("a declaration");
    assert_eq!(written.transport(), "http");
    assert_eq!(written.backend(), &Backend::Native);
    assert_eq!(written.digest().to_string(), fingerprint);
    assert!(scratch.file("mcp-approved").contains(fingerprint));
}

/// SERVERS-3: the settings page has no field for a connector's tool filters, the headers a remote
/// one sends, or the hosts a local one may reach, so editing a connector keeps them. The
/// fingerprint the page shows and approves is the digest of the declaration with them, so
/// submitting what the listing shows is the declaration it already has. A connector edited to the
/// other transport keeps its filters, and keeps the headers or the hosts only where the new
/// transport can hold them.
#[test]
fn editing_a_connector_keeps_its_tool_filters_headers_and_hosts() {
    let scratch = Scratch::new("bridge-connectors-filters");
    std::fs::write(
        scratch.home().join(".bravebot/mcp.json"),
        r#"{"servers": {
            "api": {"transport": "http", "url": "http://localhost/mcp",
                "tools": ["search"], "exclude_tools": ["delete"],
                "env_http_headers": {"X-Team": "TEAM_ID"}, "bearer_env": "API_TOKEN"},
            "local": {"transport": "stdio", "argv": ["bravebot-browser", "mcp", "--group", "tabs-read"],
                "variables": ["PATH"], "tools": ["list_tabs"], "exclude_tools": ["open_tab"],
                "allowed_hosts": ["example.com", "*.example.org"]},
            "moved": {"transport": "stdio", "argv": ["bravebot-browser", "mcp"],
                "variables": ["PATH"], "tools": ["list_tabs"], "exclude_tools": ["open_tab"],
                "allowed_hosts": ["example.com"]},
            "back": {"transport": "http", "url": "http://localhost/mcp",
                "tools": ["search"], "exclude_tools": ["delete"],
                "env_http_headers": {"X-Team": "TEAM_ID"}, "bearer_env": "API_TOKEN"}}}"#,
    )
    .expect("declarations");
    let mut front = FrontEnd::start(&scratch.home());

    let local = |alias: &str, variables: Value| {
        json!({"alias": alias, "transport": "stdio",
            "command": ["bravebot-browser", "mcp", "--group", "tabs-read"],
            "variables": variables})
    };
    let written = |alias: &str| {
        Declarations::parse(&scratch.file("mcp.json"))
            .expect("declarations")
            .get(alias)
            .expect("still declared")
            .declaration
            .expect("a declaration")
    };

    // Submitting what the listing shows is the declaration it already has.
    for form in [
        remote("api", "http://localhost/mcp"),
        local("local", json!([{"name": "PATH"}])),
    ] {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["same"], true, "{form}: {shown}");
    }

    let edits = [
        ("api", remote("api", "http://localhost/moved")),
        (
            "local",
            local("local", json!([{"name": "PATH"}, {"name": "LANG"}])),
        ),
        ("moved", remote("moved", "http://localhost/mcp")),
        ("back", local("back", json!([{"name": "PATH"}]))),
    ];
    for (alias, form) in edits {
        let shown = front.call("connectors.preview", form.clone());
        assert_eq!(shown["exists"], true, "{alias}: {shown}");
        assert_eq!(shown["same"], false, "{alias}: {shown}");
        let fingerprint = shown["fingerprint"].as_str().expect("a fingerprint");
        front.call(
            "connectors.connect",
            with(
                with(form, "fingerprint", json!(fingerprint)),
                "replace",
                json!(true),
            ),
        );
        let declared = written(alias);
        assert_eq!(declared.digest().to_string(), fingerprint, "{alias}");
        assert!(
            scratch.file("mcp-approved").contains(fingerprint),
            "{alias}"
        );
    }

    let api = written("api");
    assert_eq!(api.tools(), ["search"]);
    assert_eq!(api.exclude_tools(), ["delete"]);
    assert_eq!(
        api.env_http_headers().collect::<Vec<_>>(),
        [("X-Team", "TEAM_ID")]
    );
    assert_eq!(api.bearer_env(), Some("API_TOKEN"));

    let local = written("local");
    assert_eq!(local.tools(), ["list_tabs"]);
    assert_eq!(local.exclude_tools(), ["open_tab"]);
    assert_eq!(
        local.allowed_hosts(),
        Some(&["example.com".to_string(), "*.example.org".to_string()][..])
    );

    let moved = written("moved");
    assert_eq!(moved.transport(), "http");
    assert_eq!(moved.tools(), ["list_tabs"]);
    assert_eq!(moved.exclude_tools(), ["open_tab"]);
    assert_eq!(moved.allowed_hosts(), None);

    let back = written("back");
    assert_eq!(back.transport(), "stdio");
    assert_eq!(back.tools(), ["search"]);
    assert_eq!(back.exclude_tools(), ["delete"]);
    assert_eq!(back.env_http_headers().count(), 0);
    assert_eq!(back.bearer_env(), None);
}

/// A name or a form the declarations cannot hold is refused before anything is written.
#[test]
fn a_form_the_declarations_cannot_hold_is_refused() {
    let scratch = Scratch::new("bridge-connectors-refused");
    let mut front = FrontEnd::start(&scratch.home());
    for (form, says) in [
        (remote("a:b", "http://localhost/mcp"), "name"),
        (remote("calc", "ftp://localhost/mcp"), ""),
        (remote("calc", "http://user:pass@localhost/mcp"), ""),
        (
            json!({"alias": "calc", "transport": "http", "url": "http://localhost/mcp",
                "variables": [{"name": "TOKEN", "value": "x"}]}),
            "no variables",
        ),
        (
            json!({"alias": "calc", "transport": "stdio", "command": []}),
            "needs a program",
        ),
        (
            json!({"alias": "calc", "transport": "stdio", "command": ["x"],
                "variables": [{"name": "not a name"}]}),
            "variable",
        ),
        (
            json!({"alias": "calc", "transport": "stdio", "command": ["x"],
                "directory": "/no/such/directory"}),
            "not a directory",
        ),
    ] {
        let said = front.refused("connectors.preview", form.clone());
        assert!(said.contains(says), "{form}: {said}");
    }
    assert!(scratch.file("mcp.json").is_empty());
}

/// A connector turned off is turned on again from what the agent reports of it: its stored values
/// kept and its other variables named. That is the declaration it already has, so nothing new is
/// approved and its fingerprint is the one recorded.
#[test]
fn a_connector_turned_on_again_from_its_listing_is_the_same_declaration() {
    let scratch = Scratch::new("bridge-connectors-again");
    let mut front = FrontEnd::start(&scratch.home());
    let form = json!({"alias": "weather", "transport": "stdio",
        "command": ["weather-mcp", "--units", "metric"],
        "variables": [{"name": "WEATHER_KEY", "value": "k"}, {"name": "LANG"}]});
    let shown = front.call("connectors.preview", form.clone());
    let fingerprint = shown["fingerprint"].clone();
    front.call(
        "connectors.connect",
        with(form, "fingerprint", fingerprint.clone()),
    );
    let off = front.call("connectors.disconnect", json!({"alias": "weather"}));
    let listed = named(&off, "weather").expect("declared").clone();

    // What the window's formOf sends: stored values kept, others named, in the order listed.
    let variables: Vec<Value> = listed["variables"]
        .as_array()
        .expect("variables")
        .iter()
        .map(|variable| match variable["stored"].as_bool() {
            Some(true) => json!({"name": variable["name"], "keep": true}),
            _ => json!({"name": variable["name"]}),
        })
        .collect();
    let again = json!({"alias": "weather", "transport": "stdio",
        "command": listed["command"], "variables": variables});
    let shown = front.call("connectors.preview", again.clone());
    assert_eq!(shown["same"], true, "{shown}");
    assert_eq!(shown["fingerprint"], fingerprint);
    let on = front.call(
        "connectors.connect",
        with(
            with(again, "fingerprint", fingerprint),
            "replace",
            json!(true),
        ),
    );
    assert_eq!(named(&on, "weather").unwrap()["connected"], true);
}
