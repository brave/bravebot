//! Turning the agent's types into JSON, and reading answers back.
//!
//! One function per row of the protocol's type table, so the projection lives in one
//! place and a change to it is a change to one function. Pure: nothing here does I/O,
//! which is what makes the whole table testable in a few milliseconds.
//!
//! Two rules run through all of it.
//!
//! **Send the discriminant, not the prose.** [`Landing::describe`] and
//! [`Reach::note`] return sentences meant for a screen. They are wording, they will
//! change, and a client that matches on them is matching on prose — which is how a
//! message that merely mentions a refusal becomes one. The tag is the contract; a
//! front-end may render its own words from it.
//!
//! **Unknown input degrades toward less trust.** Reading a tag we do not recognise gives
//! the more restrictive variant, never the more permissive one, mirroring what
//! `Snapshot` and `Record::trust_map` already do upstream. There is no error case for a
//! decision, because refusing to parse an answer and refusing the write it answers are
//! the same outcome and only one of them is honest about it. [`composed`], [`permission_mode`] and
//! [`sandbox_mode`] are the functions here that refuse, and each reads a claim a request
//! makes rather than an answer to a question: there is no quieter reading of a client asking
//! for a tag it may not have, and a turn that went out untagged instead would be drawn as a
//! prompt nobody typed.

use bravebot_agent::PermissionMode;
use bravebot_agent::confirm::{
    CallDecision, Decision, ExposureRequest, FetchRequest, HookRequest, HostRequest, Intent,
    ManifestRequest, McpCallRequest, MoveRequest, OutputRequest, RunDecision, RunRequest,
    ServerRequest, ToolListRequest, VetRequest, VouchRequest, WriteDecision, WriteRequest,
};
use bravebot_agent::conversation::{Address, Composed, Said};
use bravebot_agent::diff::Change;
use bravebot_agent::report::{Activity, CallId, Landing, Phase, Reach, Shown};
use bravebot_agent::servers::Question;
use bravebot_aichat::CutOff;
use bravebot_config::mcp::Declaration;
use bravebot_core::ask::{Answer, Asking};
use bravebot_core::label::Label;
use bravebot_core::todo::{Row, Status};
use bravebot_sandbox::SandboxMode;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// Unchanged lines shown either side of a change, for orientation.
///
/// The same figure the terminal confirmer uses, so the two front-ends show a reviewer
/// the same amount of context and an approval means the same thing in both.
const CONTEXT_LINES: usize = 2;

// ---------------------------------------------------------------- enums, outbound

pub fn intent(intent: Intent) -> &'static str {
    match intent {
        Intent::Create => "create",
        Intent::Overwrite => "overwrite",
        Intent::Edit => "edit",
    }
}

pub fn phase(phase: Phase) -> &'static str {
    match phase {
        Phase::Planning => "planning",
        Phase::Thinking => "thinking",
        Phase::Compacting => "compacting",
        Phase::Reconnecting(_) => "reconnecting",
    }
}

/// When a request waiting to be sent again will be sent, or `null` for every other phase and for
/// an attempt that is already out.
///
/// Milliseconds from the moment the event is sent, because the two ends do not share a clock: the
/// front end adds them to the time it received the event. The numbers are the driver's own,
/// worked out from a count and a timer, and `gives_up_in_ms` is `null` where a count and not a
/// window decides how long the request goes on.
pub fn retry(phase: Phase) -> Value {
    let millis = |span: std::time::Duration| u64::try_from(span.as_millis()).unwrap_or(u64::MAX);
    match phase {
        Phase::Reconnecting(Some(retry)) => json!({
            "attempt": retry.attempt,
            "in_ms": millis(retry.pause),
            "gives_up_in_ms": retry.gives_up_in.map(millis),
        }),
        _ => Value::Null,
    }
}

pub fn reach(reach: Reach) -> &'static str {
    match reach {
        Reach::NotThePlanner => "not_the_planner",
        Reach::NoModel => "no_model",
    }
}

pub fn landing(landing: Landing) -> &'static str {
    match landing {
        Landing::Context => "context",
        Landing::Quarantined => "quarantined",
        Landing::Reserved => "reserved",
    }
}

pub fn status(status: Status) -> &'static str {
    match status {
        Status::Pending => "pending",
        Status::Active => "active",
        Status::Waiting => "waiting",
        Status::Done => "done",
        Status::Cancelled => "cancelled",
    }
}

/// The name a front end knows a permission mode by. The inverse of [`permission_mode`] for the
/// five a window may choose. A window cannot reach accepting runs (MODE-11), so its name is only
/// ever sent.
pub fn permission_mode_name(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "ask",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::Bypass => "bypass",
        PermissionMode::Auto => "auto",
        PermissionMode::AcceptRuns => "acceptRuns",
    }
}

/// The name a front end knows a sandbox mode by.
pub fn sandbox_mode_name(mode: SandboxMode) -> &'static str {
    mode.name()
}

// ---------------------------------------------------------------- inbound

/// The permission mode a `session.mode` asks for.
///
/// Refused rather than read as asking where the word is anything else, `acceptRuns` included:
/// accepting runs needs the sandbox mode `off`, which no window reaches (MODE-15). Quietly asking
/// instead would leave a client drawing a mode the session is not in. Whether the session may enter
/// bypass is decided where the mode is set (MODE-11).
pub fn permission_mode(value: &Value) -> Result<PermissionMode, Failure> {
    match value.as_str() {
        Some("ask") => Ok(PermissionMode::Ask),
        Some("acceptEdits") => Ok(PermissionMode::AcceptEdits),
        Some("plan") => Ok(PermissionMode::Plan),
        Some("auto") => Ok(PermissionMode::Auto),
        Some("bypass") => Ok(PermissionMode::Bypass),
        _ => Err(Failure::bad_request(format!(
            "`mode` may be `ask`, `acceptEdits`, `plan`, `auto` or `bypass`, not {value}"
        ))),
    }
}

/// The sandbox mode a `session.sandbox` asks for.
///
/// `strict`, `read-only` and `workspace-write` only. `off` is refused, and so is any other word,
/// because a window says a program is unconfined only on the card for one line asked to run with no
/// sandbox (SANDBOX-29), and nothing it draws says that every program of a session is
/// (SANDBOX-22). Reading the word as `workspace-write` instead would leave a client drawing a mode
/// the session is not in.
pub fn sandbox_mode(value: &Value) -> Result<SandboxMode, Failure> {
    match value.as_str().and_then(SandboxMode::parse) {
        Some(mode) if mode != SandboxMode::Off => Ok(mode),
        _ => Err(Failure::bad_request(format!(
            "`mode` may be `strict`, `read-only` or `workspace-write`, not {value}"
        ))),
    }
}

/// The sentence for a mode the managed file does not allow, naming the file.
pub fn sandbox_refusal(refused: &bravebot_config::sandbox::Refused) -> String {
    use bravebot_config::sandbox::Floor;
    let file = refused.pinned_in.display();
    let asked = refused.asked.name();
    let pinned = refused.pinned.name();
    match refused.because {
        Floor::Mode => {
            let looser = bravebot_agent::sandbox_reason::looser(refused);
            format!(
                "The sandbox mode {asked} is refused: {file} sets sandbox.mode to {pinned}, and a session may read and write no more than that. {looser}"
            )
        }
        Floor::Network => format!(
            "The sandbox mode {asked} is refused: {file} pins run.network to closed, so the mode must be {pinned} or stricter."
        ),
    }
}

/// Read a decision the front-end sent.
///
/// Total, and deliberately so. Only the exact word "approve" approves; anything else —
/// a typo, a tag from a newer client, a null, a number — is a refusal. An approval is
/// the one thing in this protocol that must never be produced by accident, so it is the
/// one thing that gets no benefit of the doubt.
pub fn decision(value: &Value) -> Decision {
    match value.as_str() {
        Some("approve") => Decision::Approve,
        _ => Decision::Reject,
    }
}

/// Read an answer to a run, which is two answers rather than one.
///
/// `remember` is only ever read from an approval. A refusal that remembered would be a
/// standing "never ask me again" nobody asked for, and the kernel has no such state to
/// put it in — but the more important reason is that a client sending
/// `{"decision": "reject", "remember": true}` has said something incoherent, and the
/// reading that costs least is the one that forgets.
///
/// Anything other than a literal `true` is a no, on the same grounds as [`decision`]:
/// remembering is nearly as consequential as approving, since it answers every later
/// question about the same command.
///
/// `note_value` goes only with the plain yes and the refusal, so a standing answer never holds a
/// note ([PROMPT-12](../../../docs/specs/prompting.md)).
pub fn run_decision(
    decision_value: &Value,
    remember_value: &Value,
    note_value: &Value,
) -> RunDecision {
    match decision(decision_value) {
        Decision::Approve if remember_value.as_bool() == Some(true) => {
            RunDecision::approve_always()
        }
        Decision::Approve => noted(RunDecision::approve(), note_value, RunDecision::with_note),
        Decision::Reject => noted(RunDecision::reject(), note_value, RunDecision::with_note),
    }
}

/// Read the words a person typed beside an answer ([PROMPT-12](../../../docs/specs/prompting.md)).
///
/// Only a JSON string is a note. A number, a boolean, an object or null is no note, as an absent
/// field is. The string is handed on as sent: the agent's `with_note` tidies it, and a blank one
/// becomes no note there.
pub fn note(value: &Value) -> Option<&str> {
    value.as_str()
}

/// Read an answer to a write, with the note typed beside it.
///
/// The decision is read as [`decision`] reads it. The answers this protocol sends to a write are
/// the plain yes and the refusal, and both may carry a note.
pub fn write_decision(decision_value: &Value, note_value: &Value) -> WriteDecision {
    noted(
        WriteDecision::from(decision(decision_value)),
        note_value,
        WriteDecision::with_note,
    )
}

/// `answer` with the note in `note_value` attached, where there is one.
fn noted<T>(answer: T, note_value: &Value, with_note: fn(T, &str) -> T) -> T {
    match note(note_value) {
        Some(text) => with_note(answer, text),
        None => answer,
    }
}

// ---------------------------------------------------------------- structures

/// One line of a diff.
///
/// `Elided` carries a count rather than text: it stands for a run of unchanged lines
/// nobody needs to see, and giving it a `text` field would invite a client to render an
/// empty string where the agent meant "forty lines you do not care about".
pub fn change(change: &Change) -> Value {
    match change {
        Change::Kept(text) => json!({ "kind": "kept", "text": text }),
        Change::Added(text) => json!({ "kind": "added", "text": text }),
        Change::Removed(text) => json!({ "kind": "removed", "text": text }),
        Change::Elided(lines) => json!({ "kind": "elided", "lines": lines }),
    }
}

/// A call the turn made, as the person watching sees it.
///
/// `note: null` means the call has not finished. That is the only thing distinguishing a
/// running line from one that finished with nothing to say, so it is sent as an explicit
/// null rather than an absent key: a client reading an absent key as "finished, no note"
/// would draw every in-flight call as complete.
///
/// `shownTarget` is `target` spelled as [`Activity::shown_target`] spells it, so a file's name that
/// is blank or ends in whitespace is visible where a window draws the line (PROMPT-1). `target`
/// stays what a window matches a call to its confirmation on. `shownFile` is the same name for a
/// list of files, with the slot a reference was drawn under and a leading `./` taken off and then
/// spelled, so a window lists a file once and draws it as the confirmation for it does.
///
/// `call` is the id dispatch gave the call ([`Activity::call`]), the same on its start and its
/// finish, so a window pairs the two by it when calls overlap. Null for a line no dispatch made.
///
/// `waitedSeconds` is what the call spent at a model of its own, null for the nearly all of
/// them that asked none. Whole seconds, as `remainingSeconds` is: what it answers is whether a
/// slow call was slow because a model was, and that question is not decided in milliseconds.
///
/// `writtenText` is `{ old, new }`, the whole text of the file a landed write left and replaced
/// (`old` is null for a file the write created),
/// for a client that draws a diff of it, and is absent for every other call, for a write that
/// failed, was refused or changed nothing, and for one past [`WRITTEN_TEXT_BYTES`] on either side.
/// The session view does not keep it in its rows.
///
/// `output` is `{ lines, total }`, what a command printed, for a client that draws it under the
/// call: the lines the agent kept (at most its kept-lines figure, each cut to its kept width) and
/// how many there were. Absent for a call no command produced. The session view does not keep it
/// in its rows either.
pub fn activity(activity: &Activity) -> Value {
    let mut data = json!({
        "call": activity.call.map(CallId::get),
        "verb": activity.verb,
        "target": activity.target,
        "shownTarget": activity.shown_target(),
        "shownFile": activity.shown_file(),
        "why": activity.why,
        "note": activity.note,
        "failed": activity.failed,
        "untrusted": activity.untrusted,
        "changes": activity.changes.iter().map(change).collect::<Vec<_>>(),
        "waitedSeconds": activity.waited.map(|waited| waited.as_secs()),
    });
    if let Some(operation) = activity.board_operation {
        data["boardOperation"] = json!(operation);
    }
    // Added only where a write landed, so every other call's data is as it was. The text is
    // carried and never read here: only its length is measured against the bound.
    if let Some(texts) = activity.texts.as_ref().filter(|texts| fits(texts))
        && let Some(object) = data.as_object_mut()
    {
        object.insert(
            "writtenText".to_string(),
            json!({ "old": texts.old, "new": texts.new }),
        );
    }
    // What a command printed, as the agent released it for a screen: its lines, already bounded,
    // and how many there were. Present for a call a command produced, which the agent says and
    // nothing here decides from the lines.
    if let Some(output) = &activity.output
        && let Some(object) = data.as_object_mut()
    {
        object.insert(
            "output".to_string(),
            json!({ "lines": output.lines, "total": output.total }),
        );
    }
    data
}

/// The most bytes of either side of a write that [`activity`] carries as `writtenText`.
///
/// A write past it is carried with its counts and hunks and with no whole text, so a client that
/// draws a diff of the file draws none for it. A cut text would draw as a file that was never
/// there. The bound keeps one event, and the trace beside it, from holding a whole large file twice.
pub const WRITTEN_TEXT_BYTES: usize = 256 * 1024;

/// Whether both sides of a write are within [`WRITTEN_TEXT_BYTES`]. A measurement of lengths and
/// nothing else.
fn fits(texts: &bravebot_agent::report::WrittenText) -> bool {
    texts.old.as_ref().map_or(0, String::len) <= WRITTEN_TEXT_BYTES
        && texts.new.len() <= WRITTEN_TEXT_BYTES
}

/// Quarantined content, released for a screen and stopping there.
///
/// The preview is already trimmed by the kernel to twelve lines of at most a hundred and
/// sixty characters, and `lines` is the true total, so a client can say what it left out.
/// A preview that stops without saying so reads as the whole thing.
pub fn shown(shown: &Shown) -> Value {
    json!({
        "origin": shown.origin,
        "reach": reach(shown.reach),
        "label": shown.label,
        "labelAxes": label_axes(&shown.label),
        "preview": shown.preview,
        "lines": shown.lines,
    })
}

/// What a reply the output ceiling stopped was doing, for the failure it ended the turn with.
///
/// The ceiling is this program's own figure, and the tool is the request's spelling of one it
/// offered, so nothing here is the reply's own text. `null` where the turn did not end on a stop.
pub fn cut_off(cut_off: Option<&CutOff>) -> Value {
    let Some(cut_off) = cut_off else {
        return Value::Null;
    };
    json!({
        "ceiling": cut_off.ceiling,
        "call": cut_off.call.as_ref().map(|call| json!({ "tool": call.tool })),
        "thought": cut_off.thought,
    })
}

/// One task from the plan a turn is working to.
pub fn row(row: &Row) -> Value {
    json!({ "content": row.content, "status": status(row.status) })
}

/// Project an accepted prompt through the same tag rules as saved history.
pub fn submitted(text: &str, composed: Option<&Composed>, address: Option<&Address>) -> Value {
    let entry = match composed {
        Some(why) => Said::Composed {
            why: why.clone(),
            text: text.to_string(),
        },
        None => Said::User(text.to_string(), address.cloned()),
    };
    said(&entry)
}

/// The definition a turn was addressed to, as the driver recorded it, or `null` where it was
/// addressed to none ([ADDRESS-12](../../../docs/specs/addressing-a-definition.md#ADDRESS-12)).
///
/// `standing` says whether it was the definition the session stands under, which a bot's
/// conversation has for every turn, or one named for the turn alone. `at` is when the line was said,
/// where the record says.
pub fn addressed_to(address: Option<&Address>) -> Value {
    match address {
        Some(address) => {
            let mut value = json!({
                "definition": address.definition,
                "standing": address.standing,
            });
            if let Some(at) = address.at {
                value["at"] = json!(at);
            }
            value
        }
        None => Value::Null,
    }
}

/// A whole transcript, each prompt carrying the ordinal `session.fork` cuts on.
///
/// The ordinal is counted here because it is the agent's own count of what the user said, and
/// [`crate::fork::cut`] resolves it against that count. A client that counts instead holds a
/// second copy of the rule, and the two agree only for as long as nobody adds a kind of user
/// message: a kind added without a tag would be a `Said::User` here, drawn as a prompt by no
/// window watching a live session, and a fork of anything after it would arrive short and be
/// refused. Every message the agent composes is tagged, so none is.
///
/// Sent beside each thing said rather than composed from the list, so that a client drawing one
/// kind of user message differently costs nobody a working fork.
pub fn recounted(said: &[Said]) -> Vec<Value> {
    let mut prompt = 0usize;
    said.iter()
        .map(|entry| {
            let mut value = self::said(entry);
            if matches!(entry, Said::User(..)) {
                value["prompt"] = json!(prompt);
                prompt += 1;
            }
            value
        })
        .collect()
}

/// Where a message a retrieval drew on was said, as a window finds it in its own transcript: the
/// exchange, as the `prompt` [`recounted`] numbers its user rows by, what it was there, and its
/// place in the record's numbering, which a window asks for its excerpts by (RETRIEVE-32). No
/// word of the message (RETRIEVE-27).
pub fn place(place: &bravebot_agent::report::Place) -> Value {
    use bravebot_agent::report::Spoken;
    let (said, nth) = match place.said {
        Spoken::Prompt => ("prompt", None),
        Spoken::Reply { nth } => ("reply", Some(nth)),
        Spoken::Tool { nth } => ("tool", nth),
        Spoken::Other => ("other", None),
    };
    json!({ "ordinal": place.ordinal, "prompt": place.prompt, "said": said, "nth": nth })
}

/// What each exchange's retrievals drew on, keyed by its prompt as [`recounted`] numbers it, for
/// a window drawing a transcript it did not watch (RETRIEVE-27).
pub fn recalled(by_prompt: &[(u32, Vec<bravebot_agent::report::Place>)]) -> Value {
    Value::Array(
        by_prompt
            .iter()
            .map(|(prompt, used)| {
                json!({ "prompt": prompt, "used": used.iter().map(place).collect::<Vec<_>>() })
            })
            .collect(),
    )
}

/// The rows of one exchange of a recounted conversation: its `prompt`th user row and what was said
/// after it up to the next, in the shape [`recounted`] gives them
/// ([SESSION-39](../../../docs/specs/sessions.md#SESSION-39)).
pub fn exchange(said: &[Said], prompt: usize) -> Vec<Value> {
    recounted(said)
        .into_iter()
        .skip_while(|row| row["prompt"] != json!(prompt))
        .enumerate()
        .take_while(|(index, row)| *index == 0 || row.get("prompt").is_none())
        .map(|(_, row)| row)
        .collect()
}

/// Rewind points, live notices and restored activity rows use the same wording.
pub(crate) fn board_label(retry: Option<&str>) -> String {
    match retry {
        Some(id) => format!("Retried {id}"),
        None => "Resumed ready tasks".into(),
    }
}

/// One thing said, from a conversation nobody watched happen.
///
/// A `Tool` line says only that a call happened and what it was about. The record does
/// not store what came of it, so there is no note here and a client must not draw one:
/// live turns get `tool.finished` with an outcome, replayed ones do not, and inventing
/// one would be worse than the gap.
///
/// A line somebody composed rather than typed crosses as a tag of its own and the fields the
/// client needs to write its own row, and its text is dropped here rather than sent. The
/// projection carries it for a transcript that draws the message plainly, and this client does not
/// draw one: sending both would offer a choice between a tag and a sentence, and the sentence is
/// the one whose words came out of a file.
fn said(said: &Said) -> Value {
    match said {
        Said::User(text, address) => {
            let mut row = json!({ "kind": "user", "text": text });
            if address.is_some() {
                row["address"] = addressed_to(address.as_ref());
            }
            row
        }
        Said::Assistant(text) => json!({ "kind": "assistant", "text": text }),
        Said::Composed {
            why: Composed::BoardAction { retry },
            ..
        } => {
            let mut row = json!({
                "kind": "board_action",
                "text": board_label(retry.as_deref()),
                "action": if retry.is_some() { "retry" } else { "release" }
            });
            if let Some(id) = retry {
                row["id"] = json!(id);
            }
            row
        }
        Said::Tool { line, why } => json!({ "kind": "tool", "text": line, "why": why }),
        Said::Composed {
            why: Composed::Attached { path },
            ..
        } => json!({ "kind": "attached", "path": path }),
        Said::Composed {
            why: Composed::Watch { number, path },
            ..
        } => json!({ "kind": "watch", "number": number, "path": path }),
        // No field of its own, because the row a transcript draws for this is about the turn
        // rather than about anything in it, and no prose either: the words are a prompt the front
        // end composed, and a client offered both would be offered the choice the tag removes.
        Said::Composed {
            why: Composed::Consolidation,
            ..
        } => json!({ "kind": "consolidation" }),
        // Both fields are the driver's, a counter's name and a media type from its own table, so
        // the row is drawn from them as the two above are drawn from theirs.
        Said::Composed {
            why: Composed::Vetted { reference, media },
            ..
        } => json!({ "kind": "vetted", "reference": reference, "media": media }),
        // Both fields and words of a message between sessions are driver-written or the sender's
        // own, and cross as fields so the window draws a block marked as a message and never a
        // prompt (MSG-11). `text` is null where the planner was given a reference, and no content
        // is held for it.
        Said::Composed {
            why:
                Composed::SessionMessage {
                    from,
                    name,
                    label,
                    text,
                },
            ..
        } => json!({
            "kind": "session_message",
            "direction": "from",
            "heading": bravebot_agent::messages::heading(true, from, name, label),
            "kept": text.is_none().then(bravebot_agent::messages::kept),
            "session": from,
            "name": name,
            "label": label,
            "text": text,
        }),
        Said::Sent {
            to,
            name,
            label,
            text,
        } => json!({
            "kind": "session_message",
            "direction": "to",
            "heading": bravebot_agent::messages::heading(false, to, name, label),
            "kept": null,
            "session": to,
            "name": name,
            "label": label,
            "text": text,
        }),
        // Written for the planner and left out of a projection by `Conversation::recounted`, so
        // none reaches here. A tag added without a row is drawn as its words, never dropped.
        Said::Composed {
            why:
                Composed::ToolResult
                | Composed::Resumed
                | Composed::Summary
                | Composed::Imported
                | Composed::Skill { .. }
                | Composed::SkillNamed { .. }
                | Composed::SkillKept { .. }
                | Composed::Notice
                | Composed::ModeNotice { .. }
                | Composed::MessageSent { .. }
                | Composed::Retrieved { .. }
                | Composed::Written,
            text,
        } => json!({ "kind": "user", "text": text }),
    }
}

/// The word a `turn.send` may carry to say the front end composed its prompt, if it carries one.
///
/// The one tag a request may claim, and the reason this is a closed match rather than a parse of
/// whatever the field holds. [`Composed::Attached`] and [`Composed::Watch`] are the agent's own
/// account of what a turn did, so a front end able to name either would be a front end able to
/// have a transcript draw a file's row, or a watch's, around a line a person typed, which is the
/// escape the tags exist to close. Naming one of those is refused rather than ignored: a client
/// asking for a tag it may not have has misunderstood the protocol, and a turn that quietly went
/// out untagged would be drawn as a prompt nobody typed.
///
/// Absent is the ordinary case and means a person typed it.
pub fn composed(value: Option<&Value>) -> Result<Option<Composed>, Failure> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(word)) if word == "consolidation" => Ok(Some(Composed::Consolidation)),
        Some(other) => Err(Failure::bad_request(format!(
            "`composed` may only say `consolidation`, not {other}"
        ))),
    }
}

/// The longest `messageId` a `turn.send` may carry.
pub const MESSAGE_ID_LENGTH: usize = 64;

/// The id a client gave a `turn.send`
/// ([RPCVIEW-10](../../../docs/specs/session-view.md#RPCVIEW-10)).
///
/// Every send from a client carries one, new for each Send action, so a send repeated after a lost
/// answer can be told from a new one. It is required rather than optional: a client that left it
/// out would lose that protection, and nothing would notice. It is 1 to [`MESSAGE_ID_LENGTH`]
/// ASCII letters, digits, `-` or `_`, which a UUID is, so it is short and holds nothing that needs
/// escaping in a log.
pub fn message_id(value: Option<&Value>) -> Result<String, Failure> {
    match value {
        Some(Value::String(id))
            if (1..=MESSAGE_ID_LENGTH).contains(&id.len())
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') =>
        {
            Ok(id.clone())
        }
        _ => Err(Failure::bad_request(format!(
            "`messageId` must be 1 to {MESSAGE_ID_LENGTH} ASCII letters, digits, `-` or `_`"
        ))),
    }
}

/// The definition a `turn.send` says the session's conversation belongs to, if it says one
/// ([MEMORY-10](../../../docs/specs/definition-memory.md#MEMORY-10)).
///
/// The desktop's main process sets it from the row of the bot a person opened, and strips it from
/// anything a window sends. It is still checked here: it becomes the name a turn is addressed to,
/// and it is made into a path when the definition is read, so only a name a definition can be
/// kept under for a memory is taken. Anything else is refused and not ignored, because a turn that
/// quietly went out unaddressed would hold the session's whole reach.
pub fn definition(value: Option<&Value>) -> Result<Option<String>, Failure> {
    slug_named(
        value,
        "`definition` may only be the name of a bot's definition",
    )
}

/// The definition a `turn.send` addresses for that turn alone, if it names one
/// ([MEMORY-14](../../../docs/specs/definition-memory.md#MEMORY-14)).
///
/// The desktop's main process sets it from the bot a person picked in the composer and strips it
/// from anything a window sends. It is checked as `definition` is, for the same reasons.
pub fn address(value: Option<&Value>) -> Result<Option<String>, Failure> {
    slug_named(
        value,
        "`address` may only be the name of a bot's definition",
    )
}

fn slug_named(value: Option<&Value>, refusal: &str) -> Result<Option<String>, Failure> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) if bravebot_agent::memory::is_a_slug(name) => {
            Ok(Some(name.clone()))
        }
        Some(_) => Err(Failure::bad_request(refusal)),
    }
}

/// A write awaiting a person's decision.
///
/// The complete body is **not** sent, only the diff. A reviewer reads a few lines rather
/// than spotting a difference in a whole file, and putting `contents` on the wire invites
/// a front-end to show that instead. `existing` says whether anything would be lost
/// without shipping what it was.
///
/// `untrusted` means the body came from somewhere nobody vouched for. Reviewing that is a
/// different act from reviewing the model's own work, and a front-end must not make the
/// two look alike.
///
/// `credentials` is why a write the path's own rule would not have asked about is being
/// asked about at all: the scan inferred a secret in the body and put the guess to a
/// person. Leaving it off the wire would send a front-end an approval prompt for an
/// ordinary-looking write with the reason for it removed.
pub fn write_request(id: u64, request: &WriteRequest) -> Value {
    let diff = &request.diff;
    json!({
        "request": id,
        "path": request.path,
        "shownPath": bravebot_agent::confirm::shown_name(&request.path),
        "intent": intent(request.intent),
        "untrusted": request.untrusted,
        "remark": request.remark.as_ref().map(|r| json!({"preview": r.preview, "lines": r.lines, "label": r.label, "labelAxes": label_axes(&r.label)})),
        // Already a kind, a location and a masked preview each, so sending them repeats no
        // character of the value. The terminal draws these beside the diff for the same
        // reason `CONTEXT_LINES` is shared: the decision is about these lines, and an
        // approval has to mean the same thing in both front-ends.
        "credentials": request.credentials,
        // What approving sends to an external service, with where it goes, so a front-end draws
        // the request that leaves the machine and not only the file it is saved to. Null for a
        // write that sends nothing. `text` is a display copy with the characters that draw as
        // nothing written out; the request carries the prompt as it is. The heading and the
        // attribution are the catalog's words, so no front-end composes its own.
        "outgoing": request.outgoing.as_ref().map(|sent| json!({
            "to": sent.to,
            "heading": bravebot_approval::outgoing_heading(&sent.to),
            "text": bravebot_approval::outgoing_display(&sent.text),
            "attribution": bravebot_approval::outgoing_attribution(),
        })),
        // The driver's own record, so a front-end can say the working directory's file was
        // written after the checkout it is being brought back from was made.
        "writtenSinceCheckout": request.written_since_checkout,
        // What the write does to the file's line terminators, which the changes below cannot
        // show: they are compared without them. Null where both sides end in `\n`.
        "lineEndings": request.line_endings_note(),
        // How many characters in the lines added or removed draw as nothing, already written out
        // in `changes`, and the sentence that says so in the catalog's words, or null where none do.
        "hidden": diff.hidden(),
        "hiddenNote": bravebot_approval::write_hidden_note(diff.hidden()),
        "existing": request.is_overwrite(),
        "added": diff.added(),
        "removed": diff.removed(),
        // False when the diff had to give up on an exact answer, which happens where a
        // stretch of the two files is too large or too different to line up within the
        // steps one diff may take. A reviewer is entitled to know they are reading an
        // approximation of the change.
        "exact": diff.is_exact(),
        "changes": diff.condensed(CONTEXT_LINES).iter().map(change).collect::<Vec<_>>(),
    })
}

/// A pipeline awaiting a person's decision.
///
/// Every stage carries the name the model wrote **and** what it resolved to, because they
/// are not the same claim: `$PATH` decides what `grep` means, and somebody vouching for a
/// program should be looking at the binary they are vouching for. A front-end that shows
/// only one of the two is showing the wrong one.
///
/// `display` is the agent's own rendering of the argv, so both front-ends put the same
/// characters in front of a reviewer — argument boundaries included, which is where a
/// space in a filename stops being cosmetic.
///
/// `releasesPrivate` is a second and independent reason to be careful, on confidentiality
/// rather than integrity: bytes going into a program are released somewhere this policy
/// stops governing. It is sent separately from the stages because it is not a property of
/// any one of them.
pub fn run_request(id: u64, request: &RunRequest) -> Value {
    let stages: Vec<Value> = request
        .plan
        .steps()
        .iter()
        .map(|stage| {
            json!({
                "program": stage.program,
                "resolved": stage.resolved.display().to_string(),
                // The file the step runs after the path that starts it, which is what the
                // terminal shows under the step.
                "binary": stage.binary(),
                // The same file spelled as the terminal draws it, so a path ending in whitespace
                // or holding a byte that is not text is not drawn as another. The window draws
                // this and never `binary`, `resolved` or `startedAs`.
                "shownBinary": bravebot_agent::confirm::shown_binary(stage),
                "startedAs": stage.started_as.display().to_string(),
                "args": stage.args,
                "display": stage.as_written(),
            })
        })
        .collect();

    json!({
        "request": id,
        "stages": stages,
        "directory": request.directory(),
        // Spelled as `shownWrites` is.
        "shownDirectory": request.shown_directory(),
        // The line as the planner spelled it, which is not what an approval binds to: two
        // spellings that compile to the same plan are one endorsement. It is sent because a
        // reader with only the plan has nothing to compare it against, and a compiler that got
        // the line wrong would then produce a prompt indistinguishable from a correct one. Empty
        // for a call that was spelled as argv stages rather than as a line, and a front end
        // draws nothing for those; the field is sent either way, so a front end can tell a call
        // with no line from a build that does not send the field at all.
        "line": request.plan.line,
        "plan": request.plan.steps.display(),
        "writes": request
            .plan
            .writes
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>(),
        // Each path spelled as the other front ends draw it, so a path ending in whitespace or
        // holding a character that draws as nothing is not drawn as another. The window draws
        // this and never `writes`, as it draws `shownPath` and never `path`. A destination that a
        // link leads elsewhere carries where it lands, and a protected one says so, in the words
        // every other front end draws.
        "shownWrites": request.shown_writes(),
        // Whether a destination is a protected path. A front end that answers for the person does
        // not answer a request with this set, and `canBeRemembered` is false for it.
        "protected": request.protected,
        "stdin": request.stdin,
        "releasesPrivate": request.releases_private(),
        // Whether the line carries a value the person registered as private (CRED-27). The card
        // says so and offers no answer that outlasts the line.
        "privateValue": request.private_value,
        // The credential scopes and toolchain lists the planner asked this line to be lent, by
        // their menu names. A front end that draws nothing for them would approve a grant it
        // never showed.
        "requestedScopes": request.requested_scopes(),
        // Whether a standing answer exists for this line at all. Decided here, once, so a front
        // end offers `Trust` and describes the remembered approval from this answer instead of
        // re-deriving the reasons a line is always asked about.
        "canBeRemembered": request.can_be_remembered(),
        // What the line reaches that nothing here holds: a container daemon, a tool already
        // logged in, the ssh agent, a machine's metadata service. Nothing is handed over when one
        // is used and nobody can refuse it, so the only thing available is that whoever grants it
        // is told what they are granting. Sent as the kind and the word that named it rather than
        // as a sentence, for the reason a vetting verdict is: the words belong to whichever front
        // end draws them. Empty for nearly every line, and a front end draws nothing for those.
        "ambient": request
            .ambient_authority()
            .iter()
            .map(|spent| json!({ "authority": spent.authority.name(), "named": spent.named }))
            .collect::<Vec<_>>(),
        // What approving-and-remembering would cover, which is the thing the second
        // answer needs to be about. A pipeline vouches for all of its stages: one that
        // still had to ask about a stage would not have stopped asking.
        "vouches": request
            .would_vouch_for()
            .iter()
            .map(|command| json!({ "program": command.program.display().to_string(), "args": command.args, "display": command.display() }))
            .collect::<Vec<_>>(),
        // What the stages are confined to, in the sentences the agent worded for it, or null where
        // the turn does not confine them. Worded once in the agent so no front end carries its own
        // copy of them; a front end that draws a run says so beside the line either way.
        "confinement": request.confined.as_ref().map(|confined| json!({
            "heading": confined.heading(),
            "directories": confined
                .directories
                .iter()
                .map(|directory| directory.display().to_string())
                .collect::<Vec<_>>(),
            // Spelled as `shownWrites` is.
            "shownDirectories": confined
                .directories
                .iter()
                .map(|directory| bravebot_agent::confirm::shown_path(directory))
                .collect::<Vec<_>>(),
            "sentences": confined.sentences(),
        })),
        // The sentence for that null, in the catalog's words and so in the person's language.
        "notSandboxed": request.confined.is_none().then(bravebot_approval::not_sandboxed),
        // Whether the planner asked to run this line with no sandbox. Such a line has no standing
        // answer, so `canBeRemembered` is false for it, and the two sentences below say so in the
        // catalog's words. Both are null for every other line.
        "unconfined": request.unconfined,
        "unconfinedNote": request.unconfined.then(bravebot_approval::unconfined),
        "notRememberedNote": request.unconfined.then(bravebot_approval::unconfined_not_remembered),
        "summary": request.summary(),
    })
}

/// A command's output the planner has asked to read.
///
/// The bytes are here in full, and that is the point rather than an oversight: a person
/// deciding whether the model may read something must be reading it themselves, so a
/// front-end that truncates this is asking them to approve what they cannot see. Unlike
/// every other question in this file the answer rests on the content, which is why
/// [`crate::turn::BridgeConfirmer::confirm_read_output`] cannot fall back to anything
/// except no.
///
/// `output` has each character that draws as nothing already written out, `hidden` counts them and
/// `hiddenNote` is the sentence that says so, in the catalog's words, or null where there are none.
/// The agent made all three, so the front end draws what it is sent and reads none of it.
///
/// It is released for a screen and stops there. Nothing here may be fed back to the model
/// by the front-end; approving is how it reaches the planner, and that path runs through
/// the kernel.
pub fn output_request(id: u64, request: &OutputRequest) -> Value {
    json!({
        "request": id,
        "command": request.command,
        "reference": request.reference,
        "lines": request.lines,
        "hidden": request.hidden,
        "hiddenNote": bravebot_approval::hidden_note(request.hidden),
        "output": request.output,
        "label": request.label,
        "labelAxes": label_axes(&request.label),
        "vetting": vetting(request.verdict, request.reason.as_deref(), request.reason_label.as_deref()),
        "summary": request.summary(),
    })
}

/// A quarantined file the model would like to read.
///
/// `truncated` is load-bearing: a preview that stops without saying so reads as the whole
/// file, and a person vouching for a path on the strength of its first few lines should
/// know that is what they are doing.
///
/// `preview` has each character that draws as nothing written out, and `hidden` is how many
/// there were in it, as `hidden` is on an output request. `hiddenNote` is the sentence saying so,
/// in the catalog's words, so a front end that draws it carries no copy of its own. The planner's
/// copy of the file is the file's own bytes.
pub fn vouch_request(id: u64, request: &VouchRequest) -> Value {
    json!({
        "request": id,
        "path": request.path,
        "shownPath": bravebot_agent::confirm::shown_name(&request.path),
        "rule": request.rule,
        "shownRule": bravebot_agent::confirm::shown_name(&request.rule),
        "preview": request.preview,
        "label": request.label,
        "labelAxes": label_axes(&request.label),
        "truncated": request.truncated,
        "hidden": request.hidden,
        "hiddenNote": bravebot_approval::hidden_note(request.hidden),
        "vetting": vetting(request.verdict, request.reason.as_deref(), request.reason_label.as_deref()),
    })
}

/// A URL the model has asked to fetch.
///
/// `host` is sent beside `url` and is never to be derived from it by whoever draws this: the
/// agent's parser took it out of the URL, and `https://example.com@evil.test/` is a string whose
/// host a reader, and a front end splitting on the first slash, both get wrong. What a yes agrees
/// to is talking to that host, so it is the field the question is about.
///
/// Nothing of what would come back is here, because nothing has been fetched: the question is
/// put before the request goes out, and the body is quarantined whatever is answered (FETCH-1).
///
/// `ambient` has the shape a run's has, so one drawing serves both: the kind of authority and the
/// word that named it, and no sentence. It is empty for every host but a machine's metadata
/// service, which hands the credentials of the role this machine runs as to whatever opens the
/// socket, so a request to one is a grant of that and an address alone does not say so.
pub fn fetch_request(id: u64, request: &FetchRequest) -> Value {
    json!({
        "request": id,
        "url": request.url,
        "host": request.host,
        "redirectedFrom": request.redirected_from,
        // Whether the card may offer to keep the host for the session (FETCH-3).
        "maySession": request.may_keep_host,
        // Whether the URL carries a value the person registered as private (CRED-27).
        "privateValue": request.private_value,
        "ambient": request
            .ambient_authority()
            .iter()
            .map(|spent| json!({ "authority": spent.authority.name(), "named": spent.named }))
            .collect::<Vec<_>>(),
        "summary": request.summary(),
    })
}

/// A language server the planner would like started.
///
/// `program` is the absolute path the server's name resolved to. The agent picks the name from
/// its own table, so nothing a turn read chooses what runs. A front end draws the path as sent.
///
/// `runsBuildTooling` is sent as a boolean and the front end writes the sentence. When it is
/// true, starting the server runs code from the dependency tree with the person's own access,
/// as a build does. The card must say so (LSP-5). `declared` is set for a server the person
/// declared themselves, whose program is one this code did not choose: what starting it runs
/// is not known, and the card says that instead (LSP-11). `args` are the arguments it is
/// started with.
pub fn server_request(id: u64, request: &ServerRequest) -> Value {
    json!({
        "request": id,
        "language": request.language,
        "program": request.program,
        "args": request.args,
        "argumentsLine": request.arguments_line(),
        "workspace": request.workspace,
        "runsBuildTooling": request.runs_build_tooling,
        "declared": request.declared,
        "summary": request.summary(),
    })
}

/// Read an answer to whether to use an MCP server (SERVERS-4), which has three answers.
///
/// `remember` is answer 2, which also approves every server a checkout in this project requests
/// from now on. As with a run, it is read from an approval only and from nothing but a literal
/// `true`, so a malformed reply is the narrower answer.
pub fn start_answer(
    decision_value: &Value,
    remember_value: &Value,
) -> bravebot_agent::servers::Answer {
    use bravebot_agent::servers::Answer;
    match decision(decision_value) {
        Decision::Approve if remember_value.as_bool() == Some(true) => Answer::Project,
        Decision::Approve => Answer::Once,
        Decision::Reject => Answer::No,
    }
}

/// Read an answer to a call to an MCP server's tool (SERVERS-7), which has three answers.
///
/// `remember` is answer 2, which stops asking about this one tool in this project. It is read as
/// [`start_answer`] reads it.
///
/// `note_value` goes only with the plain yes and the refusal, as in [`run_decision`].
pub fn call_decision(
    decision_value: &Value,
    remember_value: &Value,
    note_value: &Value,
) -> CallDecision {
    match decision(decision_value) {
        Decision::Approve if remember_value.as_bool() == Some(true) => {
            CallDecision::approve_and_stand()
        }
        Decision::Approve => noted(CallDecision::approve(), note_value, CallDecision::with_note),
        Decision::Reject => noted(CallDecision::reject(), note_value, CallDecision::with_note),
    }
}

/// A fetch answer: a yes, a no, and a yes that keeps the host for the session where `remember` is
/// the boolean `true` (FETCH-3). Anything else in `remember` keeps nothing.
pub fn fetch_decision(
    decision_value: &Value,
    remember_value: &Value,
) -> bravebot_agent::confirm::FetchDecision {
    match decision(decision_value) {
        Decision::Approve if remember_value.as_bool() == Some(true) => {
            bravebot_agent::confirm::FetchDecision::for_the_session()
        }
        answer => bravebot_agent::confirm::FetchDecision::once(answer),
    }
}

/// Whether to use an MCP server a project requests, put before it is started (SERVERS-4).
///
/// Everything the declaration says, as fields: what it runs or reaches, the names of the
/// variables it receives with the ones whose value it stores marked, the files it may read, the
/// directory it runs in, and the digest an approval binds to (SERVERS-5). A stored value is not
/// sent, only its name. `program` is where a local server's program resolved, sent where it is
/// not the word the declaration starts with. `fetching` is the agent's own lines about a runner
/// that fetches what it runs when it starts, empty for any other program (SERVERS-6).
pub fn mcp_server_request(id: u64, question: &Question<'_>) -> Value {
    let declaration = question.declaration;
    let (command, url, directory) = match declaration {
        Declaration::Stdio {
            argv, directory, ..
        } => (Some(argv.clone()), None, directory.clone()),
        Declaration::Http { url, .. } => (None, Some(url.clone()), None),
    };
    let program = match (question.program, declaration) {
        (Some(program), Declaration::Stdio { argv, .. })
            if argv.first().map(std::path::Path::new) != Some(program.as_path()) =>
        {
            Some(program.display().to_string())
        }
        _ => None,
    };
    let variables: Vec<Value> = declaration
        .stored()
        .map(|name| json!({ "name": name, "stored": true }))
        .chain(
            declaration
                .variables()
                .iter()
                .map(|name| json!({ "name": name, "stored": false })),
        )
        .collect();
    json!({
        "request": id,
        "alias": question.alias,
        "transport": declaration.transport(),
        "command": command,
        "url": url,
        "program": program,
        "variables": variables,
        "reads": declaration.reads(),
        "directory": directory,
        "digest": question.digest().short(),
        "requestedBy": question.file,
        "changed": question.changed,
        // Every line the terminal draws above the answers, worded once in the agent.
        "lines": question.lines(),
        "fetching": bravebot_agent::servers::fetching(question.alias, declaration)
            .iter()
            .map(|line| line.trim().to_string())
            .collect::<Vec<_>>(),
    })
}

/// The tools an MCP server lists, put to the person before any of them is offered to the model
/// (SERVERS-8).
///
/// Each tool as the client drew it: its name under the alias, each argument as `{ text, choices }`
/// and the server's own sentence about it. `text` is the client's own words for the argument.
/// `choices` holds the values the server says the argument takes, one string each, which are the
/// server's text like the sentence. A front end draws both as text behind a marker and nowhere a
/// reader would take them for the application's own words. `refused` counts the tools the client
/// would not draw.
pub fn mcp_tools_request(id: u64, request: &ToolListRequest) -> Value {
    let tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            let arguments: Vec<Value> = tool
                .arguments
                .iter()
                .map(|argument| json!({ "text": argument.text, "choices": argument.choices }))
                .collect();
            json!({
                "name": tool.name,
                "arguments": arguments,
                "description": tool.description,
                "read_only": tool.read_only,
            })
        })
        .collect();
    json!({
        "request": id,
        "alias": request.alias,
        "tools": tools,
        "refused": request.refused,
        "withheld": request.withheld,
        "vetting": vetting(request.verdict, request.reason.as_deref(), None),
    })
}

/// One call to an MCP server's tool, put to the person before it is made (SERVERS-7).
///
/// `name` is `alias:tool`, the name a person reads and a rule matches. Each argument is its name
/// and its value as JSON, as the planner wrote it. `mayStand` says whether answer 2 can be
/// recorded; where it cannot, a front end does not offer it. `askedForPrivateArguments` says the
/// call is asked because its arguments are private, which is why a front end that does not offer
/// answer 2 says no stored answer covers the call. `also` is the arguments of each later call of
/// the same round to the same tool that the answer covers, in the same shape as `arguments`, and
/// is empty where the call is asked on its own.
pub fn mcp_call_request(id: u64, request: &McpCallRequest) -> Value {
    let listed = |arguments: &[(String, String)]| -> Vec<Value> {
        arguments
            .iter()
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect()
    };
    let arguments = listed(&request.arguments);
    let also: Vec<Vec<Value>> = request.also.iter().map(|call| listed(call)).collect();
    json!({
        "request": id,
        "alias": request.alias,
        "tool": request.tool,
        "name": request.name(),
        "arguments": arguments,
        "description": request.description,
        "mayStand": request.may_stand,
        "askedForPrivateArguments": request.asked_for_private_arguments,
        "also": also,
    })
}

/// A remote MCP server whose reply pointed somewhere it is not declared (SERVERS-11).
///
/// `authority` is the host and port the destination reaches, taken from it by the agent's parser,
/// for the reason a fetch's host is sent beside its URL. `mayRecord` says whether a yes is written
/// into the declarations or lasts for this session only.
pub fn mcp_move_request(id: u64, request: &MoveRequest) -> Value {
    json!({
        "request": id,
        "alias": request.alias,
        "declared": request.declared,
        "destination": request.destination,
        "authority": request.authority,
        "mayRecord": request.may_record,
    })
}

/// A frozen plan a manifest run is about to walk.
///
/// `steps` has one line per step, in order, as the agent rendered it: the tier, what the step
/// does, and the routing it fixed. A front end draws every line and does not shorten the list,
/// because the answer covers the whole plan (MANIFEST-10).
///
/// `title` is the task as the run's record is titled: each dropped file's marker replaced by the
/// file's name. A front end shows it where the task is named in a line, and need not work it out.
///
/// The task is the person's own words and the steps are the driver's rendering of a plan made
/// from those words alone, so neither is untrusted content.
pub fn manifest_request(id: u64, request: &ManifestRequest, title: &str) -> Value {
    json!({
        "request": id,
        "task": request.task,
        "title": title,
        "steps": request.steps,
    })
}

/// A vouched file the planner asked to read, which the scan found a credential in.
///
/// `credentials` has one line per finding, as the agent wrote it: the kind, where it is, and a
/// mask of the value. No line holds any part of a value, and the file's text is not sent
/// (CRED-19). A front end draws the lines as sent.
pub fn exposure_request(id: u64, request: &ExposureRequest) -> Value {
    json!({
        "request": id,
        "path": request.path,
        "shownPath": bravebot_agent::confirm::shown_name(&request.path),
        "credentials": request.credentials,
        "summary": request.summary(),
    })
}

/// Hosts a confined program tried to reach that the allowed-hosts list does not name (SANDBOX-24).
///
/// `hosts` are names or addresses the program chose. They are the program's bytes, so a front end
/// draws them as text and never as markup.
pub fn host_request(id: u64, request: &HostRequest) -> Value {
    json!({
        "request": id,
        "hosts": request.hosts,
    })
}

/// A path outside the workspace the planner asked for programs to reach (SANDBOX-28).
///
/// The path goes out only as `shownPath`, spelled as [`bravebot_agent::confirm::shown_path`]
/// spells it, with a byte that is not text written `\xNN`. The raw path is not sent, because a
/// path that is not UTF-8 has no JSON string, and the agent binds a yes to its own request. `why`
/// is the planner's reason with each character that draws as nothing written out. `write` says
/// whether programs may write the path as well as read it.
pub fn path_request(id: u64, request: &bravebot_agent::confirm::PathRequest) -> Value {
    json!({
        "request": id,
        "shownPath": bravebot_agent::confirm::shown_path(&request.path),
        "write": request.write,
        "why": bravebot_agent::confirm::printable_spelled(&request.why),
    })
}

/// A hook a plugin carries, about to run for the first time in this session (HOOK-11).
///
/// `plugin` and each word of `argv` are the plugin's text, so a front end draws them as text behind
/// a marker. They are display copies with each character that draws as nothing written out, and
/// `hidden` and `hiddenNote` count those and say so (PROMPT-13). `argv` holds one entry for each
/// word. `moment` is the driver's word. `records` says whether a yes is saved or lasts until the
/// session ends.
pub fn plugin_hook_request(id: u64, request: &HookRequest) -> Value {
    use bravebot_agent::confirm::printable_spelled;
    let argv: Vec<String> = request
        .argv
        .iter()
        .map(|word| printable_spelled(word))
        .collect();
    json!({
        "request": id,
        "plugin": printable_spelled(&request.plugin),
        "moment": request.moment,
        "argv": argv,
        "records": request.records,
        "hidden": request.hidden(),
        "hiddenNote": bravebot_approval::hook_hidden_note(&bravebot_approval::Hook {
            plugin: &request.plugin,
            moment: request.moment,
            argv: &request.argv,
            records: request.records,
        }),
    })
}

// ---------------------------------------------------------------- asking

/// A series of questions, released for display.
///
/// The prompts are already shaped by the kernel — one row per choice, in order, nothing
/// filtered or reordered — so this copies rather than formats. That is the point of the
/// shaping happening up there: what the model wrote must not be able to decide which
/// options a person is shown the existence of, and a front-end that built rows itself would
/// be the place that decision crept back in.
///
/// `index` travels with every row so a selection can be reported back as data rather than
/// by matching label text, and `key` travels with every prompt so a front-end can tell two
/// questions apart without reimplementing the rule for what makes them different.
///
/// The same goes for where a question stands and whether settling it ends the series (ASK-6):
/// `place` is the sentence the picker's title uses, null for a series of one, and `last` is the
/// answer [`Asking::ends_at`] gives. The window puts the questions one at a time and keeps only
/// which one it is on, so it says the position and ends the series from these and decides neither.
///
/// `closesWhenIdle` is [`Asking::closes_when_idle`], which the driver sets for the planner's own
/// `ask_user` and for no other question (ASK-9). An editor that draws questions as forms reads it
/// to tell those from a plan to approve, a spend limit and a rule to keep, which it does not draw
/// as forms (ACP-16).
pub fn ask_request(id: u64, asking: &Asking) -> Value {
    let total = asking.prompts.len();
    let mut request = json!({
        "request": id,
        "closesWhenIdle": asking.closes_when_idle,
        "prompts": asking
            .prompts
            .iter()
            .enumerate()
            .map(|(at, prompt)| {
                json!({
                    "header": prompt.header,
                    "question": prompt.question,
                    "multiple": prompt.multiple,
                    "key": prompt.key,
                    "place": bravebot_i18n::ask::place(at, total),
                    "last": asking.ends_at(at),
                    "rows": prompt
                        .rows
                        .iter()
                        .map(|row| json!({
                            "index": row.index,
                            "label": row.label,
                            "detail": row.detail,
                        }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>(),
    });
    if bravebot_agent::team_acceptance::is_checkpoint(asking) {
        request["teamAcceptance"] = json!(true);
    }
    request
}

/// Read the answers a front-end sent.
///
/// Total, like every other reader here. Anything unreadable is [`Answer::Declined`] — which
/// is a real answer rather than an error, and the one that assumes least about what somebody
/// meant.
///
/// A typed answer wins over choices when both are present. It is the more specific thing to
/// have done, and a client that sends both has said something ambiguous that should not
/// resolve into a selection nobody made.
pub fn answers(value: &Value) -> Vec<Answer> {
    let Some(list) = value.as_array() else {
        // Not a list at all. Nothing here claims a person answered anything, which is
        // exactly what the empty reply means.
        return Vec::new();
    };
    list.iter().map(answer).collect()
}

/// What became of each question put, for the window to draw under the call (ASK-13).
///
/// `rows` has one `{ question, outcome }` pair per question in `asking`, worded by
/// [`bravebot_agent::settled::pairs`] so the window says nothing of its own. For the screen only:
/// the planner is told the answers by the call's result.
pub fn ask_settled(asking: &Asking, answers: &[Answer]) -> Value {
    json!({
        "rows": bravebot_agent::settled::pairs(asking, answers)
            .into_iter()
            .map(|(question, outcome)| json!({ "question": question, "outcome": outcome }))
            .collect::<Vec<_>>(),
    })
}

fn answer(value: &Value) -> Answer {
    let Some(object) = value.as_object() else {
        return Answer::Declined;
    };

    if let Some(text) = object.get("typed").and_then(Value::as_str) {
        return Answer::Typed(text.to_string());
    }

    match object.get("chosen").and_then(Value::as_array) {
        Some(chosen) => Answer::Chosen(
            chosen
                .iter()
                // Preserve malformed entries until fitted() can distinguish ordinary
                // questions (drop them) from checkpoints (reject ambiguous answers).
                .map(|value| {
                    value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .unwrap_or(usize::MAX)
                })
                .collect(),
        ),
        None => Answer::Declined,
    }
}

/// Hold answers to the questions they answer.
///
/// Three things are checked, and each of them is a way a front-end could otherwise put words
/// in a person's mouth:
///
/// - **An index must name a choice that exists.** An out-of-range one is dropped rather than
///   passed on, because what it would select is undefined and "undefined" must not become a
///   selection.
/// - **A single-choice question gets at most one.** The model asked for one; a reply with
///   three has not answered *that* question, and taking the first is the reading that adds
///   nothing.
/// - **A selection with nothing left in it is a decline**, not an empty choice. Somebody who
///   picked only options that do not exist has not picked anything.
///
/// Extra answers beyond the questions asked are dropped. Missing ones are simply absent: the
/// kernel reads a short list as declines for the rest, so there is nothing to pad with and
/// padding would be this code answering on somebody's behalf.
pub fn fitted(answers: Vec<Answer>, asking: &Asking) -> Vec<Answer> {
    // A checkpoint must be a single explicit choice. Truncating [0, 1] or
    // dropping an invalid index next to 0 would manufacture an acceptance.
    if bravebot_agent::team_acceptance::is_checkpoint(asking)
        && (answers.len() > 1
            || matches!(answers.first(), Some(Answer::Chosen(indices)) if indices.len() != 1))
    {
        return vec![Answer::Declined];
    }
    answers
        .into_iter()
        .zip(&asking.prompts)
        .map(|(answer, prompt)| match answer {
            Answer::Chosen(indices) => {
                let mut kept: Vec<usize> = indices
                    .into_iter()
                    .filter(|index| *index < prompt.rows.len())
                    .collect();
                if !prompt.multiple {
                    kept.truncate(1);
                }
                if kept.is_empty() {
                    Answer::Declined
                } else {
                    Answer::Chosen(kept)
                }
            }
            other => other,
        })
        .collect()
}

/// A label as the trail writes it, with both axes named so a client draws it without reading the
/// short form itself. `Label::named` is the only reader of those words; one it does not know
/// crosses as untrusted and private.
fn label_axes(word: &str) -> Value {
    bravebot_session::audit::label_json(Label::named(word).unwrap_or(Label::untrusted_private()))
}

/// Advice for the person, never an approval or planner input. The reason carries the label it was
/// released under (LABEL-10).
fn vetting(
    verdict: bravebot_core::vetting::Verdict,
    reason: Option<&str>,
    label: Option<&str>,
) -> Value {
    json!({ "verdict": verdict.word(), "reason": reason, "label": label,
        "labelAxes": label.map(label_axes), "detail": match verdict {
        bravebot_core::vetting::Verdict::Inconclusive(detail) => Some(detail), _ => None,
    } })
}

/// A vetted read put to the person. Where the slot holds a picture or a PDF, `content` is empty
/// and `picture` names the copy to open, the file's media type and its size, all of them the
/// driver's (VET-4). Otherwise `content` has each character that draws as nothing already written
/// out, and `hidden` and `hiddenNote` count them and say so, as on an output request.
pub fn vet_request(id: u64, request: &VetRequest) -> Value {
    let picture = request.picture.as_ref().map(|picture| {
        json!({ "path": picture.path.display().to_string(), "media": picture.media,
            "bytes": picture.bytes })
    });
    json!({ "request": id, "origin": request.origin, "expects": request.expects,
        "summary": request.summary(), "content": request.content, "label": request.label,
        "labelAxes": request.label.as_deref().map(label_axes), "lines": request.lines,
        "hidden": request.hidden, "hiddenNote": bravebot_approval::hidden_note(request.hidden), "picture": picture,
        "vetting": vetting(request.verdict, request.reason.as_deref(), request.reason_label.as_deref()) })
}
