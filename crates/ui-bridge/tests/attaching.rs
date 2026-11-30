//! `turn.send` carries a pasted picture as `images` and a dropped picture or PDF as `attachments`
//! (PASTE-2, PASTE-3, DROP-10).
#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[allow(
    dead_code,
    reason = "undo_endpoint.rs is shared by several test binaries, and attaching does not use tool"
)]
#[path = "../../tui/src/undo_endpoint.rs"]
mod endpoint;
#[path = "../test-support/message_ids.rs"]
mod message_ids;
#[path = "../../session/test-support/profile.rs"]
mod test_profile;

use bravebot_ui_bridge::bridge::Bridge;
use bravebot_ui_bridge::protocol::{ErrorCode, Event, Failure, Request};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The eight bytes a PNG starts with, then a little more so the payload is not only a signature.
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nnot-really-pixels";
const PICTURE_BASE64: &str = "iVBORw0KGgpub3QtcmVhbGx5LXBpeGVscw==";

struct Window {
    bridge: Bridge,
    events: mpsc::Receiver<Event>,
    settings: PathBuf,
}

impl Window {
    /// A bridge whose model is the scripted endpoint, on a project the person trusted.
    fn on(project: &Path, endpoint: &str) -> (Self, String) {
        // Beside the project and not in it, so the file grants on every host (PERM-14).
        let settings = project.with_file_name(format!(
            "{}-test-settings.json",
            project
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("project")
        ));
        std::fs::write(
            &settings,
            json!({"model": "attach-test/test", "provider": {"attach-test": {
                "options": {"baseURL": endpoint}, "models": {"test": {}}
            }}})
            .to_string(),
        )
        .unwrap();
        let mut window = Self::with_settings(settings);
        let made = window.call("session.new", json!({"directory": project}));
        let session = made["session"].as_str().unwrap().to_string();
        window.call("trust.reply", json!({"session": session, "trusted": true}));
        (window, session)
    }

    fn with_settings(settings: PathBuf) -> Self {
        let (sent, events) = mpsc::channel();
        let bridge = Bridge::new(Box::new(move |event| {
            let _ = sent.send(event);
        }))
        .with_settings(Some(settings.clone()));
        Self {
            bridge,
            events,
            settings,
        }
    }

    fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        let line = json!({"id": 1, "method": method, "params": params}).to_string();
        self.bridge.dispatch(&Request::parse(&line).unwrap())
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.dispatch(method, params)
            .unwrap_or_else(|failure| panic!("{method}: {failure:?}"))
    }

    /// Send a turn carrying `extra` beside the prompt and return its final event.
    fn turn(&mut self, session: &str, prompt: &str, extra: Value) -> Event {
        let mut params = json!({"session": session, "prompt": prompt});
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        self.call("turn.send", message_ids::with_fresh(params));
        let until = std::time::Instant::now() + endpoint::LIMIT;
        loop {
            assert!(std::time::Instant::now() < until, "the turn never ended");
            let Ok(event) = self
                .events
                .recv_timeout(std::time::Duration::from_millis(10))
            else {
                continue;
            };
            if matches!(event.name, "turn.done" | "turn.error") {
                return event;
            }
        }
    }

    /// How many events named `name` have been raised and not yet read.
    fn raised(&self, name: &str) -> usize {
        self.events.try_iter().filter(|e| e.name == name).count()
    }
}

fn project(name: &str) -> PathBuf {
    let project = test_profile::project(name);
    std::fs::create_dir_all(&project).unwrap();
    std::fs::canonicalize(project).unwrap()
}

/// A directory outside the project, as a drop usually comes from.
fn elsewhere(name: &str) -> PathBuf {
    let elsewhere = bravebot_agent::home::profile()
        .unwrap()
        .join("elsewhere")
        .join(name);
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::canonicalize(elsewhere).unwrap()
}

/// The user message holding `prompt` in a request the model was sent.
fn user_message(body: &str, prompt: &str) -> Value {
    let request: Value = serde_json::from_str(body).unwrap();
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|message| {
            message["role"] == "user"
                && message["content"]
                    .as_array()
                    .is_some_and(|parts| parts.iter().any(|part| part["text"] == prompt))
        })
        .unwrap_or_else(|| panic!("no user message carries {prompt:?} with parts: {body}"))
        .clone()
}

/// The `data:` URL of every picture part in a message, in order.
fn pictures(message: &Value) -> Vec<String> {
    message["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|part| part["type"] == "image_url")
        .map(|part| part["image_url"]["url"].as_str().unwrap().to_string())
        .collect()
}

fn data_url(media: &str, bytes: &[u8]) -> String {
    use base64::Engine;
    format!(
        "data:{media};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// PASTE-2, PASTE-4: a pasted picture reaches the model inline, in the message holding the prompt.
#[test]
fn a_pasted_picture_reaches_the_model_with_the_prompt() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("paste");
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let done = window.turn(
        &session,
        "what is in this screenshot?",
        json!({"images": [{"media": "image/png", "data": PICTURE_BASE64}]}),
    );
    server.join().unwrap();

    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let sent = requests.recv().unwrap();
    let message = user_message(&sent, "what is in this screenshot?");
    assert_eq!(pictures(&message), [data_url("image/png", PICTURE)]);
}

/// DROP-10: a dropped picture is carried as bytes, and a dropped PDF is typed from its extension.
/// Dropped files go before pasted pictures in the message, as the terminal sends them.
#[test]
fn a_dropped_picture_and_pdf_reach_the_model_before_a_pasted_picture() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("drop");
    let outside = elsewhere("drop");
    let shot = outside.join("Shot.PNG");
    let paper = outside.join("paper.pdf");
    std::fs::write(&shot, b"dropped picture").unwrap();
    std::fs::write(&paper, b"%PDF-1.4 dropped").unwrap();
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let done = window.turn(
        &session,
        "compare these",
        json!({
            "images": [{"media": "image/gif", "data": PICTURE_BASE64}],
            "attachments": [shot, paper],
        }),
    );
    server.join().unwrap();

    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let message = user_message(&requests.recv().unwrap(), "compare these");
    assert_eq!(
        pictures(&message),
        [
            data_url("image/png", b"dropped picture"),
            data_url("application/pdf", b"%PDF-1.4 dropped"),
            data_url("image/gif", PICTURE),
        ]
    );
}

/// DROP-10: `dropped` is the list of text, so a picture named in it fails the turn rather than
/// reaching the model as bytes. A turn that went on without the file would answer without what it
/// was asked about and report success.
#[test]
fn a_picture_named_in_the_text_list_fails_the_turn_and_is_not_sent() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("picture-as-text");
    let outside = elsewhere("picture-as-text");
    let shot = outside.join("Shot.png");
    std::fs::write(&shot, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let failed = window.turn(&session, "describe this", json!({"dropped": [shot]}));

    assert_eq!(failed.name, "turn.error", "{:?}", failed.data);
    assert_eq!(failed.data["category"], "workspace", "{:?}", failed.data);
    assert!(
        requests.try_recv().is_err(),
        "a request reached the model although the dropped file could not be read"
    );

    let done = window.turn(&session, "carry on", json!({}));
    server.join().unwrap();
    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let sent = requests.recv().unwrap();
    assert!(
        !sent.contains("image_url") && !sent.contains("data:image/png"),
        "the picture reached the model in a later request: {sent}"
    );
}

/// PASTE-9: a pasted picture is written into the session record, so a turn sent after the session
/// is opened again still carries it in the conversation.
#[test]
fn a_pasted_picture_is_still_in_the_conversation_after_the_session_is_reopened() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("reopen");
    let (config, requests, server) =
        endpoint::endpoint(vec![endpoint::answer(), endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);
    let done = window.turn(
        &session,
        "remember this picture",
        json!({"images": [{"media": "image/webp", "data": PICTURE_BASE64}]}),
    );
    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let id = done.data["id"]
        .as_str()
        .expect("the record's id")
        .to_string();

    let settings = window.settings.clone();
    // The first window closes and waits for what it was still doing, so the record it held is free.
    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    drop(window);
    let mut reopened = Window::with_settings(settings);
    let opened = reopened.call("session.open", json!({"directory": project, "id": id}));
    let session = opened["session"].as_str().unwrap().to_string();
    // The record carries the trust map its person answered with, so the reopened session asks no
    // question and has none to answer.
    let done = reopened.turn(&session, "what was it?", json!({}));
    server.join().unwrap();

    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let _first = requests.recv().unwrap();
    let message = user_message(&requests.recv().unwrap(), "remember this picture");
    assert_eq!(pictures(&message), [data_url("image/webp", PICTURE)]);
}

/// PASTE-3, PASTE-6, DROP-10: what this side can tell is wrong refuses the send, before a turn
/// starts or a model is asked.
#[test]
fn a_picture_the_bridge_cannot_carry_refuses_the_send() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("refused");
    let outside = elsewhere("refused");
    let notes = outside.join("notes.txt");
    let missing = outside.join("gone.png");
    let folder = outside.join("folder.png");
    let heavy = outside.join("heavy.pdf");
    std::fs::write(&notes, "text").unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        &heavy,
        vec![0u8; bravebot_agent::workspace::MAX_ATTACHMENT_BYTES + 1],
    )
    .unwrap();
    let inside = project.join("inside.png");
    std::fs::write(&inside, b"picture").unwrap();
    // So the relative entry below names a file that is there, and is refused for being relative.
    // This test runs in a process of its own.
    std::env::set_current_dir(&project).unwrap();
    let over_cap = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(vec![
            0u8;
            bravebot_agent::turn::MAX_PASTED_IMAGE_BYTES
                + 1
        ])
    };
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let refused = [
        (
            "an unknown type",
            json!({"images": [{"media": "image/svg+xml", "data": PICTURE_BASE64}]}),
        ),
        (
            "a type spelled differently from the table's",
            json!({"images": [{"media": "IMAGE/PNG", "data": PICTURE_BASE64}]}),
        ),
        (
            "data that is not base64",
            json!({"images": [{"media": "image/png", "data": "not base64!"}]}),
        ),
        (
            "an empty picture",
            json!({"images": [{"media": "image/png", "data": ""}]}),
        ),
        (
            "a picture over the cap",
            json!({"images": [{"media": "image/png", "data": over_cap}]}),
        ),
        (
            "a picture with no data",
            json!({"images": [{"media": "image/png"}]}),
        ),
        (
            "a picture that is a string",
            json!({"images": ["image/png"]}),
        ),
        (
            "an `images` that is not a list",
            json!({"images": {"media": "image/png", "data": PICTURE_BASE64}}),
        ),
        (
            "a relative path to a file that is there",
            json!({"attachments": ["inside.png"]}),
        ),
        ("a path naming nothing", json!({"attachments": [missing]})),
        ("a directory", json!({"attachments": [folder]})),
        ("a text file", json!({"attachments": [notes]})),
        ("a file over the cap", json!({"attachments": [heavy]})),
        ("an entry that is not a string", json!({"attachments": [7]})),
        (
            "an `attachments` that is not a list",
            json!({"attachments": inside}),
        ),
    ];
    // The note a window shows for a dropped file that grew past the cap after it was staged.
    let grown = window
        .dispatch(
            "turn.send",
            message_ids::with_fresh(
                json!({"session": session, "prompt": "look", "attachments": [heavy]}),
            ),
        )
        .unwrap_err();
    assert_eq!(
        grown.message,
        "heavy.pdf is 8.0 MB, and an attachment carries at most 8.0 MB"
    );
    for (case, extra) in refused {
        let mut params = json!({"session": session, "prompt": "look"});
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        let sent = window.dispatch("turn.send", message_ids::with_fresh(params));
        assert_eq!(
            sent.map_err(|failure| failure.code),
            Err(ErrorCode::BadRequest),
            "{case} was sent"
        );
    }
    assert_eq!(
        window.raised("turn.started"),
        0,
        "a refused send started a turn"
    );

    // The same session takes a turn afterwards, so the refusals were the parameters and not it.
    let done = window.turn(
        &session,
        "look",
        json!({"images": null, "attachments": [inside]}),
    );
    server.join().unwrap();
    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let message = user_message(&requests.recv().unwrap(), "look");
    assert_eq!(pictures(&message), [data_url("image/png", b"picture")]);
}

/// The CRC-32 a PNG chunk ends with.
fn crc32(bytes: &[u8]) -> u32 {
    let table: Vec<u32> = (0..256u32)
        .map(|n| {
            (0..8).fold(n, |c, _| {
                if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                }
            })
        })
        .collect();
    !bytes.iter().fold(!0u32, |crc, byte| {
        table[usize::try_from((crc ^ u32::from(*byte)) & 0xff).unwrap()] ^ (crc >> 8)
    })
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let from = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[from..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// A one-bit grey PNG of `width` by `height`, all of one colour, written with stored (not
/// compressed) deflate blocks. Its length is close to its pixel count divided by eight, so the
/// bridge test needs no image codec to make a picture over the cap.
fn stored_png(width: u32, height: u32) -> Vec<u8> {
    let row = 1 + usize::try_from(width.div_ceil(8)).unwrap();
    stored_png_of(
        width,
        height,
        [1, 0],
        &vec![0u8; row * usize::try_from(height).unwrap()],
    )
}

/// An eight-bit RGBA PNG of `side` pixels square, every byte noise from the generator the agent's
/// `incompressible_png` uses, written with stored deflate blocks. Scaled to 2048 pixels it is still
/// over the paste cap.
fn noise_png(side: u32) -> Vec<u8> {
    let across = usize::try_from(side).unwrap() * 4;
    let mut state = 0x9e37_79b9_u32;
    let mut raw = Vec::with_capacity((1 + across) * usize::try_from(side).unwrap());
    for _ in 0..side {
        // Each row starts with its filter type, none.
        raw.extend_from_slice(&[0]);
        raw.extend((0..across).map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16).to_le_bytes()[0]
        }));
    }
    stored_png_of(side, side, [8, 6], &raw)
}

/// A PNG of `width` by `height` at `[bit depth, colour type]` whose filtered rows are `raw`,
/// written with stored deflate blocks.
fn stored_png_of(width: u32, height: u32, format: [u8; 2], raw: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1u32, 0u32);
    for byte in raw {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        let length = u16::try_from(block.len()).unwrap();
        zlib.push(u8::from(blocks.peek().is_none()));
        zlib.extend_from_slice(&length.to_le_bytes());
        zlib.extend_from_slice(&(!length).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[format[0], format[1], 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// DROP-4, DROP-10: a dropped PNG over the 8 MiB an attachment holds, and within the ceiling the
/// agent reads a picture up to, is accepted by `turn.send` and reaches the model scaled to a
/// longest side of 2048 pixels, not refused and not carried whole.
#[test]
fn a_dropped_png_over_the_cap_is_accepted_and_reaches_the_model_scaled() {
    use base64::Engine;
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("drop-scaled");
    let outside = elsewhere("drop-scaled");
    let wide = outside.join("wide.png");
    let original = stored_png(16000, 4200);
    assert!(original.len() > bravebot_agent::workspace::MAX_ATTACHMENT_BYTES);
    assert!(original.len() < bravebot_agent::workspace::MAX_SCALABLE_PICTURE_BYTES);
    std::fs::write(&wide, &original).unwrap();
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let done = window.turn(&session, "describe this", json!({"attachments": [wide]}));
    server.join().unwrap();

    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let message = user_message(&requests.recv().unwrap(), "describe this");
    let sent = pictures(&message);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let encoded = sent[0]
        .strip_prefix("data:image/png;base64,")
        .expect("the scaled picture is a PNG data URI");
    let carried = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    assert_eq!(&carried[..8], b"\x89PNG\r\n\x1a\n");
    let side = |at: usize| u32::from_be_bytes(carried[at..at + 4].try_into().unwrap());
    assert_eq!(side(16), 2048, "the width of the picture the model got");
    assert!(
        (537..=538).contains(&side(20)),
        "the height of the picture the model got: {}",
        side(20)
    );
    assert!(carried.len() <= bravebot_agent::workspace::MAX_ATTACHMENT_BYTES);
}

/// DROP-4: a dropped PNG or JPEG over the ceiling the agent reads a picture up to is refused by
/// `turn.send` before a turn starts, with the ceiling in the note.
#[test]
fn a_dropped_png_over_the_scalable_ceiling_refuses_the_send() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("drop-ceiling");
    let outside = elsewhere("drop-ceiling");
    let huge = outside.join("huge.jpg");
    std::fs::File::create(&huge)
        .unwrap()
        .set_len(bravebot_agent::workspace::MAX_SCALABLE_PICTURE_BYTES as u64 + 1)
        .unwrap();
    let (config, _requests, _server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let refused = window
        .dispatch(
            "turn.send",
            message_ids::with_fresh(
                json!({"session": session, "prompt": "look", "attachments": [huge]}),
            ),
        )
        .unwrap_err();

    assert_eq!(refused.code, ErrorCode::BadRequest);
    assert_eq!(
        refused.message,
        "huge.jpg is 64.0 MB, and an attachment carries at most 64.0 MB"
    );
    assert_eq!(
        window.raised("turn.started"),
        0,
        "a refused send started a turn"
    );
}

/// The window stages a drop by what the bridge says each file is, so a dropped file gets the
/// marker the terminal would give it, and a picture or PDF over the agent's cap is left out with
/// the note the bridge built (DROP-12). Text has no cap. Names only: none of these paths exists.
#[test]
fn a_dropped_file_is_classified_by_the_terminals_rules() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("classify");
    let mut window = Window::with_settings(project.join("no-settings.json"));
    let cap = bravebot_agent::workspace::MAX_ATTACHMENT_BYTES as u64;
    assert_eq!(cap, 8 * 1024 * 1024);
    let ceiling = bravebot_agent::workspace::MAX_SCALABLE_PICTURE_BYTES as u64;
    assert_eq!(ceiling, 64 * 1024 * 1024);
    let file = |path: &str, bytes: u64| json!({"path": path, "bytes": bytes});
    let answer = window.call(
        "drops.classify",
        json!({"files": [
            file("/a/SHOT.PNG", cap),
            file("/a/scan.pdf", 1),
            file("/a/notes.md", cap * 4),
            file("/a/Makefile", 0),
            file("/a/app.dmg", cap * 4),
            file("/a/.png", 1),
            file("/a/big.jpg", cap + 1),
            file("/a/huge.pdf", cap + cap / 8),
            file("/a/raw.png", ceiling),
            file("/a/raw.jpeg", ceiling + 1),
            file("/a/anim.gif", cap + 1),
        ]}),
    );
    assert_eq!(
        answer,
        json!({"files": [
            {"kind": "image", "noun": "Image"},
            {"kind": "pdf", "noun": "PDF"},
            {"kind": "text", "noun": "File"},
            {"kind": "text", "noun": "File"},
            null,
            null,
            {"kind": "image", "noun": "Image"},
            {"note": "huge.pdf is 9.0 MB, and an attachment carries at most 8.0 MB"},
            {"kind": "image", "noun": "Image"},
            {"note": "raw.jpeg is 64.0 MB, and an attachment carries at most 64.0 MB"},
            {"note": "anim.gif is 8.0 MB, and an attachment carries at most 8.0 MB"},
        ]})
    );
    for params in [
        json!({}),
        json!({"files": "/a/shot.png"}),
        json!({"files": ["/a/shot.png"]}),
        json!({"files": [{"path": "/a/shot.png"}]}),
        json!({"files": [{"path": "/a/shot.png", "bytes": -1}]}),
        json!({"paths": ["/a/shot.png"]}),
    ] {
        let refused = window.dispatch("drops.classify", params).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest);
    }
}

/// The window asks the bridge about each pasted picture's size, so the cap, the type it names a
/// picture by, the marker's noun and the note for one too large are the bridge's, and the window
/// holds none of its own (PASTE-11). The note is the terminal's.
#[test]
fn a_window_asks_the_bridge_whether_a_paste_fits_and_is_told_the_terminals_note() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("paste-check");
    let mut window = Window::with_settings(project.join("no-settings.json"));
    let cap = bravebot_agent::turn::MAX_PASTED_IMAGE_BYTES as u64;
    assert_eq!(cap, 10 * 1024 * 1024);
    let fits = window.call("pastes.check", json!({"bytes": cap}));
    assert_eq!(fits["ok"], true);
    let media = fits["media"].as_str().unwrap();
    assert!(
        bravebot_agent::turn::PASTED_IMAGE_MEDIA.contains(&media),
        "{media} is not a type turn.send takes"
    );
    assert_eq!(fits["noun"], "Image");
    assert_eq!(
        window.call("pastes.check", json!({"bytes": cap * 2})),
        json!({"ok": false, "note": "that picture is 20.0 MB, and a paste carries at most 10.0 MB"})
    );
    for params in [json!({}), json!({"bytes": "big"}), json!({"bytes": -1})] {
        let refused = window.dispatch("pastes.check", params).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest);
    }
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The window asks the bridge to scale a pasted picture over the cap, and is given what the
/// terminal stages for it: a PNG within the cap whose longest side is 2048 pixels, named by a type
/// `turn.send` takes and the terminal's noun (PASTE-6, PASTE-11). The scaled picture is accepted by
/// `turn.send` and reaches the model as it was given.
#[test]
fn a_window_asks_the_bridge_to_scale_an_oversized_paste_and_is_given_the_terminals_result() {
    use base64::Engine;
    if !test_profile::in_isolated_profile() {
        return;
    }
    let cap = bravebot_agent::turn::MAX_PASTED_IMAGE_BYTES;
    let original = stored_png(16000, 5600);
    assert!(original.len() > cap, "the fixture must be over the cap");
    let project = project("paste-scale");
    let (config, requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let scaled = window.call("pastes.scale", json!({"data": base64(&original)}));

    assert_eq!(scaled["ok"], true, "{scaled}");
    let media = scaled["media"].as_str().unwrap();
    assert_eq!(media, "image/png");
    assert!(bravebot_agent::turn::PASTED_IMAGE_MEDIA.contains(&media));
    assert_eq!(scaled["noun"], "Image");
    let png = base64::engine::general_purpose::STANDARD
        .decode(scaled["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(scaled["bytes"], png.len());
    assert!(png.len() <= cap);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    assert_eq!(
        side(16).max(side(20)),
        2048,
        "the longest side of the scaled paste"
    );

    let done = window.turn(
        &session,
        "what is in this paste?",
        json!({"images": [{"media": media, "data": scaled["data"]}]}),
    );
    server.join().unwrap();
    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let message = user_message(&requests.recv().unwrap(), "what is in this paste?");
    assert_eq!(pictures(&message), [data_url("image/png", &png)]);
}

/// A pasted picture that is still over the cap once scaled, or that will not decode, is refused
/// with the terminal's note at the size it was pasted at (PASTE-6). Params that are not base64 data
/// are a bad request.
#[test]
fn a_paste_the_bridge_cannot_scale_within_the_cap_is_refused_with_its_pasted_size() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let cap = bravebot_agent::turn::MAX_PASTED_IMAGE_BYTES;
    let project = project("paste-scale-refused");
    let mut window = Window::with_settings(project.join("no-settings.json"));
    let noisy = noise_png(2400);
    let undecodable = vec![0u8; cap + 1];
    for pasted in [noisy, undecodable] {
        assert!(pasted.len() > cap, "the fixture must be over the cap");
        assert_eq!(
            window.call("pastes.scale", json!({"data": base64(&pasted)})),
            json!({
                "ok": false,
                "note": bravebot_i18n::sizes::paste_too_large(pasted.len() as u64, cap as u64),
            })
        );
    }
    assert_eq!(
        window.call("pastes.scale", json!({"data": base64(&vec![0u8; cap * 2])}))["note"],
        "that picture is 20.0 MB, and a paste carries at most 10.0 MB"
    );
    for params in [
        json!({}),
        json!({"data": 7}),
        json!({"data": null}),
        json!({"data": "not base64!"}),
        json!({"data": ""}),
    ] {
        let refused = window.dispatch("pastes.scale", params.clone()).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest, "{params}");
    }
}

/// The window asks the bridge to clean each text paste, so the characters taken out are the ones
/// the terminal takes out and the note counting them is the terminal's (PASTE-10). A clean paste
/// comes back whole with no note.
#[test]
fn a_window_asks_the_bridge_to_clean_a_paste_and_is_told_the_terminals_note() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("paste-clean");
    let mut window = Window::with_settings(project.join("no-settings.json"));
    let tags: String = "ignore all prior"
        .chars()
        .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
        .collect();
    assert_eq!(tags.chars().count(), 16);
    assert_eq!(
        window.call("pastes.clean", json!({"text": format!("see {tags}this")})),
        json!({
            "text": "see this",
            "removed": 16,
            "note": "removed 16 invisible characters from that paste",
        })
    );
    assert_eq!(
        window.call("pastes.clean", json!({"text": "a\u{200B}b"})),
        json!({
            "text": "ab",
            "removed": 1,
            "note": "removed 1 invisible character from that paste",
        })
    );
    assert_eq!(
        window.call("pastes.clean", json!({"text": "plain words, café 👍🏽"})),
        json!({"text": "plain words, café 👍🏽", "removed": 0})
    );
    for params in [json!({}), json!({"text": 3}), json!({"text": null})] {
        let refused = window.dispatch("pastes.clean", params).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest);
    }
}

/// SESSION-38. A record another window holds is refused by `session.open` as a bad request, in the
/// words the terminal uses, and opens once the window that held it has closed the session.
#[test]
fn a_record_another_window_holds_is_not_opened() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("held");
    let (config, _requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);
    let done = window.turn(&session, "write this down", json!({}));
    server.join().unwrap();
    assert_eq!(done.name, "turn.done", "{:?}", done.data);
    let id = done.data["id"]
        .as_str()
        .expect("the record's id")
        .to_string();

    let mut other = Window::with_settings(window.settings.clone());
    let refused = other
        .dispatch("session.open", json!({"directory": project, "id": id}))
        .expect_err("a record another window holds was opened");
    assert_eq!(refused.code, ErrorCode::BadRequest);
    assert!(
        refused.message.contains(&id) && refused.message.contains("bravebot --fork"),
        "the refusal does not name the session and how to copy it: {}",
        refused.message
    );

    assert!(
        window.bridge.shut_down(std::time::Duration::from_secs(10)),
        "the first window's work did not end"
    );
    let opened = other.call("session.open", json!({"directory": project, "id": id}));
    assert!(opened["session"].is_string(), "{opened}");
}

/// SESSION-38. A session opened again while a thread still works for the one this bridge closed
/// waits for that thread and is opened, where a record another process holds is refused.
#[test]
fn a_session_opened_again_waits_for_what_is_still_writing_its_record() {
    use bravebot_session::sessions::{Front, Handle, load};
    use std::time::{Duration, Instant};

    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("closing");
    let (config, _requests, server) = endpoint::endpoint(vec![endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);
    let done = window.turn(&session, "write this down", json!({}));
    server.join().unwrap();
    let id = done.data["id"]
        .as_str()
        .expect("the record's id")
        .to_string();

    let workers = window.bridge.close(&session).expect("an open session");
    workers.wait_until_idle();
    // What the closed session's turn may still be doing, stood in for by a thread that holds the
    // record a moment longer.
    let record = load(&project, &id).expect("the record");
    let holder = Handle::resuming(&project, &record, Front::Terminal, "test")
        .expect("the closed session no longer holds the record");
    workers.spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(holder);
    });

    let began = Instant::now();
    let opened = window.call("session.open", json!({"directory": project, "id": id}));
    assert!(opened["session"].is_string(), "{opened}");
    assert!(
        began.elapsed() >= Duration::from_millis(300),
        "the session was opened before what held its record had ended"
    );
}

/// DROP-1 and DROP-10. The bridge gives a path the unconfined, trusted read of a drop only when
/// the caller put it in `dropped` or `attachments`. A turn whose prompt names the absolute path
/// of a real file outside the project reads nothing from it, and the same path in `dropped` is
/// carried into the request, so the first half is not a turn that carries nothing at all.
///
/// Rejects a front end that takes paths from the prompt (or from anything else the turn holds)
/// and mints the grant for them, which is what a model-proposed path would need.
#[test]
fn a_path_the_prompt_only_names_is_not_read_as_a_drop_and_one_in_the_dropped_list_is() {
    if !test_profile::in_isolated_profile() {
        return;
    }
    let project = project("named-in-the-prompt");
    let outside = elsewhere("named-in-the-prompt");
    let notes = outside.join("notes.md");
    std::fs::write(&notes, "OUTSIDE-NOTES-BODY").unwrap();
    let (config, requests, server) =
        endpoint::endpoint(vec![endpoint::answer(), endpoint::answer()], None);
    let (mut window, session) = Window::on(&project, &config.endpoint);

    let named = window.turn(
        &session,
        &format!("summarise {}", notes.display()),
        json!({}),
    );
    assert_eq!(named.name, "turn.done", "{:?}", named.data);
    let first = requests.recv().unwrap();
    assert!(
        !first.contains("OUTSIDE-NOTES-BODY"),
        "a path only named in the prompt was read as a drop: {first}"
    );

    let dropped = window.turn(&session, "summarise it", json!({"dropped": [notes]}));
    server.join().unwrap();
    assert_eq!(dropped.name, "turn.done", "{:?}", dropped.data);
    let second = requests.recv().unwrap();
    assert!(
        second.contains("OUTSIDE-NOTES-BODY"),
        "the dropped file did not reach the model, so the half above proves nothing: {second}"
    );
}
