//! The file a swarm run's record is appended to.
//!
//! The lines come from [`bravebot_core::swarm_record`], which also documents the format. This
//! module opens the file, shares it between the threads of a run's delegates, and writes a line.
//!
//! The file is `<state directory>/swarm-runs/<run>.jsonl`, in a directory made `0700` and a file
//! made `0600` by the helpers every other file in the state directory goes through (STATE-1). It
//! is state the run wrote: nothing reads it back as an instruction.
//!
//! A failed write never fails the run. The first failure of a run is recorded in the audit trail
//! (`swarm_record`) and the rest are not, so a full disk costs one line and no turn.

use bravebot_core::label::Label;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The directory under the state directory that holds the records.
pub const DIRECTORY: &str = "swarm-runs";

struct Shared {
    file: Mutex<std::fs::File>,
    path: PathBuf,
    /// Set by the first failed write, so the trail hears of one failure and not one per line.
    failed: AtomicBool,
    /// When the turn that runs the swarm began, which every line's `at_ms` counts from.
    began: std::time::Instant,
    /// How many delegates are running, and the rises of that number nobody has written yet.
    running: Mutex<Running>,
}

/// The driver's count of running delegates. The driver raises it as it starts a delegate's thread
/// and the thread's end lowers it.
#[derive(Default)]
struct Running {
    now: usize,
    highest: usize,
    /// Each time `highest` rose and the `at_ms` it did, until a line is written for it.
    unwritten: Vec<(u64, usize)>,
}

/// An open record, cloned into every delegate's task so all of a run's lines go to one file.
///
/// It also holds the replay the run was started with, where there is one, so every delegate of the
/// run reaches the same answers through the handle it already has.
#[derive(Clone)]
pub struct SwarmRecord {
    shared: Arc<Shared>,
    replay: Option<Arc<Replay>>,
    /// Whether the run's own requests are written too, and not its delegates' alone (DELEGATE-83).
    whole_run: bool,
}

/// What a request or spend line of the run itself, not of a delegate, names under `delegate`
/// (DELEGATE-83). A delegate's id is `d` and digits, with dots between levels, so no delegate has
/// it.
pub const PLANNER: &str = "planner";

impl std::fmt::Debug for SwarmRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SwarmRecord")
            .field("path", &self.shared.path)
            .finish()
    }
}

impl SwarmRecord {
    /// Start the record of a new run under `state`, in a file of its own named from the time and
    /// a number nothing a model wrote reaches.
    ///
    /// Fails where the directory or the file cannot be made, and the caller then runs without a
    /// record.
    pub fn begin(state: &Path) -> std::io::Result<Self> {
        Self::begin_at(state, std::time::Instant::now())
    }

    /// [`SwarmRecord::begin`], with every line's `at_ms` counted from `began`, the instant the turn
    /// that runs the swarm began, so the first delegate's `at_ms` is the run's setup time.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the low 64 bits of an unpredictable number are as unpredictable as the whole"
    )]
    pub fn begin_at(state: &Path, began: std::time::Instant) -> std::io::Result<Self> {
        let directory = state.join(DIRECTORY);
        crate::home::create_directory(&directory)?;
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let name = format!(
            "{seconds}-{:016x}.jsonl",
            crate::home::unpredictable() as u64
        );
        Self::open(&directory.join(name), began)
    }

    fn open(path: &Path, began: std::time::Instant) -> std::io::Result<Self> {
        let file = crate::home::append_to_file(path)?;
        Ok(Self {
            shared: Arc::new(Shared {
                file: Mutex::new(file),
                path: path.to_path_buf(),
                failed: AtomicBool::new(false),
                began,
                running: Mutex::new(Running::default()),
            }),
            replay: None,
            whole_run: false,
        })
    }

    /// The whole milliseconds since the turn began, from a monotonic clock, for a line's `at_ms`.
    pub fn at_ms(&self) -> u64 {
        u64::try_from(self.shared.began.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Count one more delegate running, until the returned guard is dropped. Called by the driver
    /// as it starts a delegate's thread, so the count never rests on what a delegate did.
    #[must_use]
    pub(crate) fn delegate_running(&self) -> DelegateRunning {
        let at_ms = self.at_ms();
        if let Ok(mut running) = self.shared.running.lock() {
            running.now += 1;
            if running.now > running.highest {
                running.highest = running.now;
                let highest = running.highest;
                running.unwritten.push((at_ms, highest));
            }
        }
        DelegateRunning {
            shared: Arc::clone(&self.shared),
        }
    }

    /// The rises of the running count that have no line yet, taken so each is written once.
    fn take_rises(&self) -> Vec<(u64, usize)> {
        self.shared
            .running
            .lock()
            .map(|mut running| std::mem::take(&mut running.unwritten))
            .unwrap_or_default()
    }

    /// The record of a run held to the organization the person named (DELEGATE-83): made before the
    /// turn starts, so a run that starts no delegate has one, and holding the run's own requests as
    /// well as its delegates', so what two organizations spent can be compared.
    ///
    /// `swarm` says whether a replay the person's environment names applies, as it does to the
    /// record a swarm run makes.
    ///
    /// Fails as [`SwarmRecord::begin`] does, or where the organization's line cannot be written.
    pub fn for_organization(
        state: &Path,
        began: std::time::Instant,
        organization: &str,
        swarm: bool,
    ) -> std::io::Result<Self> {
        let mut record = Self::begin_at(state, began)?;
        record.whole_run = true;
        if record.append(&bravebot_core::swarm_record::organization_line(
            record.at_ms(),
            organization,
        )) {
            return Err(std::io::Error::other(
                "the organization line was not written",
            ));
        }
        let replay = swarm
            .then(crate::home::replay_record)
            .flatten()
            .map(|path| Replay::read(&path, state).unwrap_or_else(Replay::unusable));
        Ok(record.with_replay(replay))
    }

    /// This record, with `replay` as the source of its delegates' answers.
    #[must_use]
    pub fn with_replay(mut self, replay: Option<Replay>) -> Self {
        self.replay = replay.map(Arc::new);
        self
    }

    /// The file the lines go to.
    pub fn path(&self) -> &Path {
        &self.shared.path
    }

    /// Append `line` and a newline in one write, so lines from two delegates never interleave.
    ///
    /// Returns `true` the first time a write fails and `false` otherwise, so a caller tells the
    /// trail once.
    pub fn append(&self, line: &str) -> bool {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        let written = match self.shared.file.lock() {
            Ok(mut file) => file.write_all(&bytes).is_ok(),
            Err(_) => false,
        };
        !written && !self.shared.failed.swap(true, Ordering::Relaxed)
    }
}

/// One delegate counted as running in a record, until it is dropped, which is when the delegate's
/// thread ends by any route.
pub(crate) struct DelegateRunning {
    shared: Arc<Shared>,
}

impl Drop for DelegateRunning {
    fn drop(&mut self) {
        if let Ok(mut running) = self.shared.running.lock() {
            running.now = running.now.saturating_sub(1);
        }
    }
}

/// The record this run's delegates write to, made the first time the turn the person asked for
/// starts a delegate in a swarm and kept in `held` for the rest of the turn.
///
/// `None` for a turn that is itself a delegate (it takes its parent's, which `held` already holds
/// from the task), where `swarm` is off, where the session is incognito (it writes nothing into the
/// state directory, so it makes no record and takes no replay, INCOG-3), and where the state
/// directory is unknown or cannot hold the file. Decided from the configuration, the task and the
/// path, none of which a model wrote.
///
/// `unopened` is set where the file could not be made, so the caller that holds the policy tells
/// the trail once ([`trace_an_unopened_record`]).
pub(crate) fn for_run<'h>(
    held: &'h mut Option<SwarmRecord>,
    tried: &mut bool,
    unopened: &mut bool,
    swarm: bool,
    is_a_delegate: bool,
    state: Option<&Path>,
    began: std::time::Instant,
) -> Option<&'h SwarmRecord> {
    if held.is_none()
        && !*tried
        && swarm
        && !is_a_delegate
        && !bravebot_core::incognito::engaged()
        && let Some(state) = state
    {
        *tried = true;
        // A replayed run writes a record of its own like any other, so it can be compared with the
        // run it replays. The replay is named by the person's environment alone
        // ([`crate::home::REPLAY_VARIABLE`]) and takes effect here, in a swarm run's own turn, for
        // the delegates it starts: the planner's requests are not read from it.
        match SwarmRecord::begin_at(state, began) {
            Ok(record) => {
                *held =
                    Some(record.with_replay(
                        crate::home::replay_record().map(|path| {
                            Replay::read(&path, state).unwrap_or_else(Replay::unusable)
                        }),
                    ));
            }
            Err(_) => *unopened = true,
        }
    }
    held.as_ref()
}

/// Tell the trail, once, that the run's record file could not be made, so the run goes on without
/// one. `unopened` is the flag [`for_run`] sets.
pub(crate) fn trace_an_unopened_record<S: bravebot_core::event::Sink>(
    unopened: &mut bool,
    policy: &mut bravebot_core::policy::Policy<'_, S>,
) {
    if std::mem::take(unopened) {
        policy.record_swarm_record_failed();
    }
}

/// The record a run's delegate writes to: the task's, and only where the run is a delegate.
///
/// The planner's own requests are in the audit trail already (TRACE-13), so a turn's own run
/// writes nothing here.
pub(crate) fn of_a_delegate<'a, S: bravebot_core::event::Sink>(
    record: Option<&'a SwarmRecord>,
    policy: &bravebot_core::policy::Policy<'_, S>,
) -> Option<&'a SwarmRecord> {
    policy.delegate_id().and(record)
}

/// The record a request or spend line of this run goes to, and the name it is written under: a
/// delegate's own id, or [`PLANNER`] for the run itself where the record holds the whole run.
fn counted<'a, S: bravebot_core::event::Sink>(
    record: Option<&'a SwarmRecord>,
    policy: &bravebot_core::policy::Policy<'_, S>,
) -> Option<(&'a SwarmRecord, String)> {
    let record = record?;
    match policy.delegate_id() {
        Some(id) => Some((record, id.to_string())),
        None => record.whole_run.then(|| (record, PLANNER.to_string())),
    }
}

/// Append `line` to `record`, and tell the trail once if it could not be written.
pub(crate) fn write_line<S: bravebot_core::event::Sink>(
    record: &SwarmRecord,
    policy: &mut bravebot_core::policy::Policy<'_, S>,
    line: &str,
) {
    if record.append(line) {
        policy.record_swarm_record_failed();
    }
}

/// Write the delegate's own line, once, and then the line for the context the next request carries.
///
/// `noted` is the run's own flag that the first has been written. `model` is the one the request
/// is sent to and `effort` the level it is sent at, both of which the turn settled before sending.
pub(crate) fn note_before_a_request<S: bravebot_core::event::Sink>(
    record: Option<&SwarmRecord>,
    policy: &mut bravebot_core::policy::Policy<'_, S>,
    noted: &mut bool,
    spec: Option<&bravebot_core::delegate::DelegateSpec>,
    model: &str,
    effort: Option<bravebot_aichat::protocol::Effort>,
    (round, messages): (usize, usize),
) {
    let Some(record) = of_a_delegate(record, policy) else {
        return;
    };
    // The rises of the running count the driver made since the last line, each at the time it
    // rose, written ahead of the delegate that reaches this point first.
    for (at_ms, workers) in record.take_rises() {
        write_line(
            record,
            policy,
            &bravebot_core::swarm_record::workers_line(at_ms, workers),
        );
    }
    if !*noted {
        *noted = true;
        if let Some(spec) = spec {
            let line = bravebot_core::swarm_record::delegate_line(
                record.at_ms(),
                &spec.id().to_string(),
                spec.definition(),
                Some(model),
                effort.map(bravebot_aichat::protocol::Effort::as_str),
            );
            write_line(record, policy, &line);
        }
    }
    let line = policy.swarm_context_line(record.at_ms(), round, messages);
    write_line(record, policy, &line);
}

/// Write the line for one request the delegate sent and what the backend counted for it.
///
/// `stated` is whether the service stated the usage `served` was made from. Where it did not, the
/// line holds no count.
pub(crate) fn note_request<S: bravebot_core::event::Sink>(
    record: Option<&SwarmRecord>,
    policy: &mut bravebot_core::policy::Policy<'_, S>,
    round: usize,
    served: &crate::outcome::Served,
    stated: bool,
    failed: bool,
) {
    let Some((record, delegate)) = counted(record, policy) else {
        return;
    };
    let line = bravebot_core::swarm_record::request_line(
        record.at_ms(),
        &delegate,
        round,
        &bravebot_core::swarm_record::Counts {
            provider: &served.provider,
            model: &served.model,
            tokens: served.tokens,
            input_tokens: served.input_tokens,
            output_tokens: served.output_tokens,
            stated,
            failed,
        },
    );
    write_line(record, policy, &line);
}

/// What a `request` line says a charge of `purpose` was for, or `None` for a purpose whose tokens
/// are written elsewhere: a round reply by [`note_request`], and a delegate's own total, which the
/// child's lines already hold and which the parent adds to its own account.
fn spending_of(purpose: crate::outcome::Purpose) -> Option<bravebot_core::swarm_record::Spending> {
    use bravebot_core::swarm_record::Spending;
    match purpose {
        crate::outcome::Purpose::Compaction => Some(Spending::Compaction),
        crate::outcome::Purpose::Processor => Some(Spending::Processor),
        crate::outcome::Purpose::Check => Some(Spending::Check),
        crate::outcome::Purpose::Server => Some(Spending::Server),
        crate::outcome::Purpose::Advisor => Some(Spending::Advisor),
        crate::outcome::Purpose::Image => Some(Spending::Image),
        crate::outcome::Purpose::Goal => Some(Spending::Goal),
        crate::outcome::Purpose::Planner
        | crate::outcome::Purpose::Delegate
        | crate::outcome::Purpose::Manifest
        | crate::outcome::Purpose::Side => None,
    }
}

/// Write the line for tokens a delegate's context spent on a request that is not one of its round
/// replies: a compaction, a processor, a check, an advisor, an image or a goal's judge. The line holds the driver's
/// counts and a fixed word and nothing the model wrote. `completed` is whether the request got a
/// reply, of whatever kind, and not whether the reply could be read.
///
/// Nothing is written for a call that made no request and spent nothing, and nothing for a purpose
/// [`spending_of`] has no word for.
pub(crate) fn note_spend<S: bravebot_core::event::Sink>(
    record: Option<&SwarmRecord>,
    policy: &mut bravebot_core::policy::Policy<'_, S>,
    round: usize,
    purpose: crate::outcome::Purpose,
    usage: bravebot_aichat::protocol::Usage,
    completed: bool,
) {
    let Some((record, delegate)) = counted(record, policy) else {
        return;
    };
    let Some(spending) = spending_of(purpose) else {
        return;
    };
    if !completed && usage.total() == 0 {
        return;
    }
    let line = bravebot_core::swarm_record::spend_line(
        record.at_ms(),
        &delegate,
        round,
        spending,
        &bravebot_core::swarm_record::Spend {
            tokens: usage.total(),
            input_tokens: usage.prompt_tokens,
            output_tokens: usage.completion_tokens,
            stated: usage.usage_stated,
            failed: !completed,
        },
    );
    write_line(record, policy, &line);
}

/// What an answer line needs besides the answer: the run's record, the round and how many calls
/// the reply asked for. Built by the round from the driver's own counts.
#[derive(Clone, Copy)]
pub(crate) struct Answering<'a> {
    pub record: Option<&'a SwarmRecord>,
    pub round: usize,
    pub calls: &'a [bravebot_aichat::protocol::ToolCall],
}

/// Write the line for one answer, with the name of the reference an untrusted one was quarantined
/// under, taken from the presentation the kernel chose.
pub(crate) fn note_answer<S: bravebot_core::event::Sink>(
    swarm: Answering<'_>,
    policy: &mut bravebot_core::policy::Policy<'_, S>,
    answer: &bravebot_core::value::Labelled<String>,
    presented: &bravebot_core::reference::Presentation,
) {
    let Some(record) = of_a_delegate(swarm.record, policy) else {
        return;
    };
    let reference = match presented {
        bravebot_core::reference::Presentation::Quarantined(reference) => {
            Some(reference.slot.to_string())
        }
        bravebot_core::reference::Presentation::Visible(_) => None,
    };
    // Handed to the kernel with the answer, which keeps their words only where the answer's label
    // is trusted, as it keeps the answer's own.
    let calls: Vec<_> = swarm
        .calls
        .iter()
        .map(|call| bravebot_core::swarm_record::RecordedCall {
            id: call.id.as_deref(),
            name: &call.function.name,
            arguments: call.function.arguments.as_deref(),
        })
        .collect();
    let line = policy.swarm_answer_line(
        record.at_ms(),
        swarm.round,
        answer,
        reference.as_deref(),
        &calls,
    );
    write_line(record, policy, &line);
}

/// The answers a recorded run's delegates gave, by delegate, in the order they gave them.
///
/// Read from the file [`crate::home::REPLAY_VARIABLE`] names, which is taken as data and only where
/// it is a regular file under `<state directory>/swarm-runs` ([`Replay::read`]). A line that is not
/// a JSON object, or has no delegate, is skipped, and the
/// fields of one that has are read for what they are: counts as counts, a label as one of the four
/// words [`Label::named`] knows, words and calls as bytes to hand on. Nothing in a line is run, and
/// nothing here branches on the words of an answer. A file over [`LARGEST_REPLAY`] bytes is read
/// up to that size. A record that cannot be used is refused, so a delegate is stopped and never
/// sent to a model.
#[derive(Debug, Default)]
pub struct Replay {
    delegates: Mutex<std::collections::HashMap<String, std::collections::VecDeque<Recorded>>>,
    /// Set where the record named could not be used (see [`Replay::read`]): every delegate is then
    /// refused with a message that says so, and none is sent to a model.
    unusable: bool,
}

/// The most bytes of a record a replay reads.
pub const LARGEST_REPLAY: u64 = 64 * 1024 * 1024;

/// One recorded answer with what its request reported.
#[derive(Debug, Clone)]
pub struct Recorded {
    /// The label the recorded run gave the answer, the upper bound of the one the replay gives it.
    pub label: Label,
    /// The words, where the answer was trusted; empty otherwise.
    pub text: String,
    /// The calls, where the answer was trusted and the record holds them.
    pub calls: Vec<serde_json::Value>,
    /// What the matching request line reported.
    pub provider: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Whether the request line held token counts. A line without them was written for a reply
    /// whose service stated no usage, and the replay hands that reply back as unstated too.
    pub stated: bool,
}

impl Replay {
    /// The answers in the record at `path`, where it is one this program's own writer made under
    /// `state`: a regular file whose canonical path lies inside `<state>/swarm-runs`. `None` for a
    /// path that names anything else (a file elsewhere, a link out of the directory, a pipe, a
    /// directory) or that cannot be read, so the caller refuses the run's delegates and no file the
    /// state directory did not hold gives an answer its label.
    ///
    /// The state directory is trusted as the person's own (STATE-1), which is what makes a record in
    /// it state the run wrote. Bytes that are not UTF-8 are read lossily, so a cut inside a
    /// multibyte character spoils one line and not the whole record.
    pub fn read(path: &Path, state: &Path) -> Option<Self> {
        use std::io::Read as _;
        let directory = std::fs::canonicalize(state.join(DIRECTORY)).ok()?;
        let canonical = std::fs::canonicalize(path).ok()?;
        if !canonical.starts_with(&directory) {
            return None;
        }
        // Opened without waiting and checked on the open file, so what was checked is what is
        // read and a pipe in the directory is refused and never waited on.
        let file = crate::recall::store::open_regular(&canonical).ok()?;
        let mut bytes = Vec::new();
        file.take(LARGEST_REPLAY).read_to_end(&mut bytes).ok()?;
        Some(Self::from_lines(&String::from_utf8_lossy(&bytes)))
    }

    /// A replay that holds no answer, so every delegate of the run is refused with the message for
    /// a record that could not be used.
    pub fn unusable() -> Self {
        Self {
            delegates: Mutex::new(std::collections::HashMap::new()),
            unusable: true,
        }
    }

    /// The answers in `text`, which is a record's lines.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass over the lines with the pairing state it shares"
    )]
    pub fn from_lines(text: &str) -> Self {
        #[derive(Default)]
        struct Pending {
            requests: Vec<(String, String, u64, u64, bool)>,
            answers: Vec<(Label, String, Vec<serde_json::Value>)>,
        }
        let mut seen: std::collections::HashMap<String, Pending> = std::collections::HashMap::new();
        for line in text.lines() {
            let Ok(serde_json::Value::Object(line)) = serde_json::from_str(line) else {
                continue;
            };
            let Some(delegate) = line.get("delegate").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let words = |key: &str| {
                line.get(key)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let count = |key: &str| {
                line.get(key)
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default()
            };
            match line.get("kind").and_then(serde_json::Value::as_str) {
                Some("request")
                    if line.get("outcome").and_then(serde_json::Value::as_str)
                        == Some("answered")
                        && line
                            .get("purpose")
                            .and_then(serde_json::Value::as_str)
                            .is_none_or(|purpose| purpose == "planner") =>
                {
                    seen.entry(delegate.to_string())
                        .or_default()
                        .requests
                        .push((
                            words("provider"),
                            words("model"),
                            count("input_tokens"),
                            count("output_tokens"),
                            line.contains_key("input_tokens"),
                        ));
                }
                Some("answer") => {
                    // A label that is none of the four words is read as the worst one, so a line
                    // that cannot say what its answer was can only make the replay stricter.
                    let label = Label::named(&words("label")).unwrap_or(Label::untrusted_private());
                    // A call with no name cannot be made, so an answer holding one is read as an
                    // answer the record cannot state, which is the worst label with no words and
                    // no calls, and no call is dropped from an answer that otherwise replays.
                    let calls = line
                        .get("tool_calls")
                        .and_then(serde_json::Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let label = if calls
                        .iter()
                        .all(|call| call.get("name").is_some_and(serde_json::Value::is_string))
                    {
                        label
                    } else {
                        Label::untrusted_private()
                    };
                    let (text, calls) = if label.is_trusted() {
                        (words("text"), calls)
                    } else {
                        (String::new(), Vec::new())
                    };
                    seen.entry(delegate.to_string())
                        .or_default()
                        .answers
                        .push((label, text, calls));
                }
                _ => {}
            }
        }
        let delegates = seen
            .into_iter()
            .map(|(delegate, pending)| {
                // Requests and answers are paired by position within a delegate. A request line
                // with outcome `answered` is written for every reply that reaches `after_a_reply`,
                // and each such reply is then recorded as an answer, except where the delegate
                // stops first (its round limit, a stop, a refused adoption), which is its last
                // request, so no later answer shifts. An empty reply is not an answered request
                // and is not paired. A re-ask after an empty reply therefore adds no answered
                // request line.
                let mut requests = pending.requests.into_iter();
                let answers = pending
                    .answers
                    .into_iter()
                    .map(|(label, text, calls)| {
                        let (provider, model, input_tokens, output_tokens, stated) =
                            requests.next().unwrap_or_default();
                        Recorded {
                            label,
                            text,
                            calls,
                            provider,
                            model,
                            input_tokens,
                            output_tokens,
                            stated,
                        }
                    })
                    .collect();
                (delegate, answers)
            })
            .collect();
        Self {
            delegates: Mutex::new(delegates),
            unusable: false,
        }
    }

    /// The next answer recorded for `delegate`, taken out so it is given once.
    fn next_for(&self, delegate: &str) -> Option<Recorded> {
        self.delegates.lock().ok()?.get_mut(delegate)?.pop_front()
    }

    /// Whether an answer is still recorded for `delegate`, without taking it.
    fn has_more_for(&self, delegate: &str) -> bool {
        self.delegates
            .lock()
            .is_ok_and(|queues| queues.get(delegate).is_some_and(|queue| !queue.is_empty()))
    }
}

/// Whether the replay of this run still holds an answer for the delegate this policy belongs to,
/// which is false where the run is not a replay, where the record is unusable, and where every
/// answer recorded for the delegate has been given.
///
/// Decided from the delegate's id and the queue's length, both the driver's own, and never from
/// what an answer says. Nothing is taken from the queue.
pub(crate) fn answers_remain<S: bravebot_core::event::Sink>(
    record: Option<&SwarmRecord>,
    policy: &bravebot_core::policy::Policy<'_, S>,
) -> bool {
    let Some(replay) = of_a_delegate(record, policy).and_then(|record| record.replay.as_ref())
    else {
        return false;
    };
    policy
        .delegate_id()
        .is_some_and(|id| replay.has_more_for(&id.to_string()))
}

/// What a delegate's request is answered with.
pub(crate) enum Replayed {
    /// This run is not a replay, or this is not a delegate: send the request.
    Off,
    /// The recorded answer, to be taken as the reply.
    Answer(Box<Recorded>),
    /// A replay whose record could not be used: refuse it, and send nothing.
    Unusable,
    /// A replay with nothing recorded left for this delegate: refuse it, and send nothing.
    Exhausted,
}

/// Whether the delegate this policy belongs to is answered from a replay (BRAVEBOT_SWARM_REPLAY),
/// so that a request other than a round reply, such as the judge of its goal, is not sent either.
///
/// Decided from the run's own switch and the delegate's id, never from what an answer says.
pub(crate) fn replays<S: bravebot_core::event::Sink>(
    record: Option<&SwarmRecord>,
    policy: &bravebot_core::policy::Policy<'_, S>,
) -> bool {
    of_a_delegate(record, policy).is_some_and(|record| record.replay.is_some())
}

/// The next recorded answer for the delegate this policy belongs to, where the run is a replay.
///
/// Decided from the delegate's id and from whether an answer is left, both the driver's own, and
/// never from what an answer says.
pub(crate) fn next_replayed<S: bravebot_core::event::Sink>(
    record: Option<&SwarmRecord>,
    policy: &bravebot_core::policy::Policy<'_, S>,
) -> Replayed {
    let Some(replay) = of_a_delegate(record, policy).and_then(|record| record.replay.as_ref())
    else {
        return Replayed::Off;
    };
    if replay.unusable {
        return Replayed::Unusable;
    }
    let delegate = policy
        .delegate_id()
        .map(|id| id.to_string())
        .unwrap_or_default();
    replay
        .next_for(&delegate)
        .map_or(Replayed::Exhausted, |recorded| {
            Replayed::Answer(Box::new(recorded))
        })
}

impl Recorded {
    /// The completion a backend would have returned for this answer: the words under the label a
    /// transport gives, so the kernel adopts them like any reply, the recorded calls, and the
    /// counts the request line reported.
    pub(crate) fn as_completion(&self, model: &str) -> bravebot_aichat::Completion {
        let calls = self
            .calls
            .iter()
            .filter_map(|call| {
                serde_json::from_value(serde_json::json!({
                    "id": call.get("id"),
                    "function": {
                        "name": call.get("name")?,
                        "arguments": call.get("arguments"),
                    },
                }))
                .ok()
            })
            .collect();
        let mut usage: bravebot_aichat::protocol::Usage =
            serde_json::from_value(serde_json::json!({
                "prompt_tokens": self.input_tokens,
                "completion_tokens": self.output_tokens,
            }))
            .unwrap_or_default();
        usage.usage_stated = self.stated;
        bravebot_aichat::Completion {
            content: bravebot_core::value::Labelled::new(
                self.text.clone(),
                Label::untrusted_public(),
            ),
            model: model.to_string(),
            calls,
            context_tokens: self.input_tokens,
            usage,
            cut_off: None,
            uncacheable: 0,
        }
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;
    use bravebot_core::swarm_record::{
        Counts, RecordedCall, Spend, Spending, answer_line, request_line, spend_line,
    };

    fn request(delegate: &str, input: u64, output: u64) -> String {
        request_line(
            0,
            delegate,
            0,
            &Counts {
                provider: "aichat",
                model: "the-model",
                tokens: input + output,
                input_tokens: input,
                output_tokens: output,
                stated: true,
                failed: false,
            },
        )
    }

    /// A request line whose outcome is `failed` is not an answered request, so it is left out of
    /// the pairing and each answer takes the counts of the answered request that came with it.
    ///
    /// Rejects: a reader that pairs by position over every request line, which gives the first
    /// answer the failed request's provider, model and counts.
    #[test]
    fn a_failed_request_line_is_not_paired_with_the_answer_after_it() {
        let failed = request_line(
            0,
            "d1",
            0,
            &Counts {
                provider: "failed-provider",
                model: "failed-model",
                tokens: 99,
                input_tokens: 90,
                output_tokens: 9,
                stated: true,
                failed: true,
            },
        );
        assert!(failed.contains("\"outcome\":\"failed\""), "{failed}");
        let lines = [
            failed,
            request("d1", 7, 3),
            answer_line(
                0,
                "d1",
                0,
                Label::trusted_public(),
                Some("words"),
                None,
                &[],
            ),
        ]
        .join("\n");
        let recorded = Replay::from_lines(&lines)
            .next_for("d1")
            .expect("an answer for d1");
        assert_eq!(
            (recorded.provider.as_str(), recorded.model.as_str()),
            ("aichat", "the-model")
        );
        assert_eq!((recorded.input_tokens, recorded.output_tokens), (7, 3));
    }

    /// A request line that holds no counts was written for a reply whose service stated no usage,
    /// and the answer paired with it replays as unstated, with zero counts, while an answer paired
    /// with a line that holds counts replays as stated.
    ///
    /// Rejects: a replay that hands a countless line back as stated, which would read as a
    /// reply the service measured at zero tokens.
    #[test]
    fn a_countless_request_line_replays_its_answer_as_unstated() {
        let countless = request_line(
            0,
            "d1",
            0,
            &Counts {
                provider: "aichat",
                model: "the-model",
                tokens: 0,
                input_tokens: 0,
                output_tokens: 0,
                stated: false,
                failed: false,
            },
        );
        assert!(!countless.contains("input_tokens"), "{countless}");
        let answer = |delegate: &str| {
            answer_line(
                0,
                delegate,
                0,
                Label::trusted_public(),
                Some("words"),
                None,
                &[],
            )
        };
        let lines = [countless, answer("d1"), request("d2", 7, 3), answer("d2")].join("\n");
        let replay = Replay::from_lines(&lines);

        let unstated = replay.next_for("d1").expect("an answer for d1");
        let stated = replay.next_for("d2").expect("an answer for d2");

        assert!(!unstated.stated);
        assert!(!unstated.as_completion("m").usage.usage_stated);
        assert_eq!((unstated.input_tokens, unstated.output_tokens), (0, 0));
        assert!(stated.stated);
        assert!(stated.as_completion("m").usage.usage_stated);
        assert_eq!((stated.input_tokens, stated.output_tokens), (7, 3));
    }

    /// A request line of any purpose other than `planner` is left out of the pairing, so the
    /// request and answer of a round keep their counts when a compaction, a processor or a check
    /// line was written between them.
    ///
    /// Rejects: a reader that pairs by position over every answered request line, which gives the
    /// answer the compaction's counts (500 and 50) in place of the round reply's (7 and 3).
    #[test]
    fn a_spend_line_is_not_paired_with_the_answer_after_it() {
        let compaction = spend_line(
            0,
            "d1",
            0,
            Spending::Compaction,
            &Spend {
                tokens: 550,
                input_tokens: 500,
                output_tokens: 50,
                stated: true,
                failed: false,
            },
        );
        let lines = [
            compaction,
            request("d1", 7, 3),
            answer_line(
                0,
                "d1",
                0,
                Label::trusted_public(),
                Some("words"),
                None,
                &[],
            ),
        ]
        .join("\n");
        let replay = Replay::from_lines(&lines);
        let recorded = replay.next_for("d1").expect("an answer for d1");

        assert_eq!(
            (recorded.provider.as_str(), recorded.model.as_str()),
            ("aichat", "the-model")
        );
        assert_eq!((recorded.input_tokens, recorded.output_tokens), (7, 3));
    }

    /// A request line written before `purpose` and `at_ms` existed is a round reply's, so it is
    /// paired with the answer that follows it and the answer gets its counts.
    ///
    /// Rejects: a reader that pairs only the lines that name the `planner` purpose, which gives
    /// every answer of an older record zero counts.
    #[test]
    fn a_request_line_with_no_purpose_is_paired_with_its_answer() {
        let old = r#"{"v":1,"kind":"request","delegate":"d1","round":0,"provider":"aichat","model":"the-model","tokens":10,"input_tokens":7,"output_tokens":3,"outcome":"answered"}"#;
        let lines = [
            old.to_string(),
            answer_line(
                0,
                "d1",
                0,
                Label::trusted_public(),
                Some("words"),
                None,
                &[],
            ),
        ]
        .join("\n");
        let replay = Replay::from_lines(&lines);
        let recorded = replay.next_for("d1").expect("an answer for d1");

        assert_eq!(
            (recorded.provider.as_str(), recorded.model.as_str()),
            ("aichat", "the-model")
        );
        assert_eq!((recorded.input_tokens, recorded.output_tokens), (7, 3));
        assert!(recorded.stated);
    }

    /// A trusted answer that asked for a tool comes back from the record with the call as the
    /// backend would have given it, the words under the transport's label, and the counts of the
    /// request line beside it.
    ///
    /// Rejects: a call that does not deserialize and is dropped, a call that loses its id or its
    /// arguments, counts that are not the request line's.
    #[test]
    fn a_trusted_answer_with_a_tool_call_comes_back_from_the_record_with_its_call_and_counts() {
        let calls = [RecordedCall {
            id: Some("call_1"),
            name: "read_file",
            arguments: Some("{\"path\":\"a.txt\"}"),
        }];
        let lines = [
            request("d1", 7, 3),
            answer_line(
                0,
                "d1",
                0,
                Label::trusted_public(),
                Some("reading"),
                None,
                &calls,
            ),
        ]
        .join("\n");
        let replay = Replay::from_lines(&lines);
        let recorded = replay.next_for("d1").expect("an answer for d1");
        assert_eq!(recorded.label, Label::trusted_public());
        assert_eq!(recorded.text, "reading");
        assert_eq!(
            (recorded.provider.as_str(), recorded.model.as_str()),
            ("aichat", "the-model")
        );
        let completion = recorded.as_completion("used");
        assert_eq!(completion.calls.len(), 1, "the call did not survive");
        assert_eq!(completion.calls[0].id.as_deref(), Some("call_1"));
        assert_eq!(completion.calls[0].function.name, "read_file");
        assert_eq!(
            completion.calls[0].function.arguments.as_deref(),
            Some("{\"path\":\"a.txt\"}")
        );
        assert_eq!(completion.model, "used");
        assert_eq!(completion.content.label(), Label::untrusted_public());
        assert_eq!(completion.usage.prompt_tokens, 7);
        assert_eq!(completion.usage.completion_tokens, 3);
        assert_eq!(completion.usage.total(), 10);
        assert_eq!(completion.context_tokens, 7);
        assert!(replay.next_for("d1").is_none(), "an answer was given twice");
        assert!(
            replay.next_for("d2").is_none(),
            "an answer for another delegate"
        );
    }

    /// An untrusted answer is read back empty and with no calls, under its stored label, and a
    /// label that is none of the four words is read as the worst. Answers of one delegate come out
    /// in the order they were recorded, each with the request line that matches it.
    #[test]
    fn an_untrusted_or_unreadable_answer_is_read_back_empty_and_answers_keep_their_order() {
        let lines = [
            request("d1", 1, 1),
            answer_line(
                0,
                "d1",
                0,
                Label::untrusted_public(),
                Some("SECRET"),
                Some("ref:0"),
                &[],
            ),
            request("d1", 2, 2),
            answer_line(
                0,
                "d1",
                1,
                Label::trusted_public(),
                Some("second"),
                None,
                &[],
            ),
            "not json".to_string(),
            "[1,2]".to_string(),
            "{\"kind\":\"answer\",\"label\":\"(T,pub)\",\"text\":\"no delegate\"}".to_string(),
            "{\"kind\":\"answer\",\"delegate\":\"d2\",\"label\":\"better\",\"text\":\"words\"}"
                .to_string(),
        ]
        .join("\n");
        let replay = Replay::from_lines(&lines);
        let first = replay.next_for("d1").expect("first");
        assert_eq!(first.label, Label::untrusted_public());
        assert!(first.text.is_empty() && first.calls.is_empty());
        assert_eq!(first.input_tokens, 1);
        let second = replay.next_for("d1").expect("second");
        assert_eq!(second.text, "second");
        assert_eq!(second.input_tokens, 2);
        assert!(replay.next_for("d1").is_none());
        let unknown = replay.next_for("d2").expect("an unreadable label");
        assert_eq!(unknown.label, Label::untrusted_private());
        assert!(
            unknown.text.is_empty(),
            "words kept under a label no word names"
        );
    }

    /// A file that is not there holds no answers and is not a usable record.
    #[test]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing the scratch directory may find nothing to remove"
    )]
    fn a_record_that_cannot_be_read_is_not_usable() {
        let state = crate::testutil::scratch_dir("replay-unreadable");
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(state.join(DIRECTORY)).expect("directory");
        let missing = state.join(DIRECTORY).join("none.jsonl");
        assert!(Replay::read(&missing, &state).is_none());
        let _ = std::fs::remove_dir_all(&state);
    }

    /// Only a regular file under `<state>/swarm-runs` is a usable record: a copy elsewhere, a
    /// directory and a link out of the directory are refused, and a link that stays inside is read.
    /// A cut inside a multibyte character costs the line it is in and not the rest of the record.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing the scratch directory may find nothing to remove"
    )]
    #[test]
    fn only_a_regular_file_under_the_swarm_runs_directory_is_a_usable_record() {
        let state = crate::testutil::scratch_dir("replay-location");
        let _ = std::fs::remove_dir_all(&state);
        let runs = state.join(DIRECTORY);
        std::fs::create_dir_all(&runs).expect("directory");
        std::fs::create_dir_all(state.join("elsewhere")).expect("directory");
        let line = answer_line(
            0,
            "d1",
            0,
            Label::trusted_public(),
            Some("words"),
            None,
            &[],
        );
        let mut bytes = line.clone().into_bytes();
        bytes.push(b'\n');
        bytes.extend_from_slice(&[0xE2, 0x82, b'\n']);
        std::fs::write(runs.join("a.jsonl"), &bytes).expect("record");
        std::fs::write(state.join("elsewhere").join("b.jsonl"), &line).expect("copy");

        let inside = Replay::read(&runs.join("a.jsonl"), &state).expect("a record in swarm-runs");
        assert_eq!(inside.next_for("d1").expect("answer").text, "words");
        assert!(
            Replay::read(&state.join("elsewhere").join("b.jsonl"), &state).is_none(),
            "a file outside swarm-runs was read"
        );
        assert!(
            Replay::read(&runs, &state).is_none(),
            "a directory was read"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(state.join("elsewhere").join("b.jsonl"), runs.join("out"))
                .expect("link");
            assert!(
                Replay::read(&runs.join("out"), &state).is_none(),
                "a link out of swarm-runs was followed"
            );
            std::os::unix::fs::symlink(runs.join("a.jsonl"), runs.join("in")).expect("link");
            assert!(Replay::read(&runs.join("in"), &state).is_some());
            // A pipe with no writer is refused and not waited on.
            let made = std::process::Command::new("mkfifo")
                .arg(runs.join("pipe"))
                .status();
            if made.is_ok_and(|status| status.success()) {
                // Read on a thread with a deadline, so a read that waits for a writer fails the
                // test and does not hang it.
                let pipe = runs.join("pipe");
                let (sent, received) = std::sync::mpsc::channel();
                let state_for_read = state.clone();
                std::thread::spawn(move || {
                    let _ = sent.send(Replay::read(&pipe, &state_for_read).is_none());
                });
                assert!(
                    received
                        .recv_timeout(std::time::Duration::from_secs(10))
                        .expect("the read waited on the pipe"),
                    "a pipe was read"
                );
            } else {
                eprintln!("mkfifo is not installed, so a pipe is not tried");
            }
        }
        let _ = std::fs::remove_dir_all(&state);
    }

    /// A call with no name is a record the replay cannot state, so the answer is read as the worst
    /// label with no words and no calls and is not replayed with the call dropped.
    #[test]
    fn an_answer_holding_a_call_with_no_name_is_read_as_unreadable() {
        let line = "{\"kind\":\"answer\",\"delegate\":\"d1\",\"label\":\"(T,pub)\",\"text\":\"words\",\"tool_calls\":[{\"id\":\"c\",\"arguments\":\"{}\"}]}";
        let recorded = Replay::from_lines(line).next_for("d1").expect("an answer");
        assert_eq!(recorded.label, Label::untrusted_private());
        assert!(recorded.text.is_empty() && recorded.calls.is_empty());
    }

    /// The peak is the most delegates running at once, written once for each new high: two that
    /// overlap raise it to two, and a third that starts after both ended does not raise it, nor does
    /// it write a line.
    ///
    /// Rejects: a count that counts the delegates started in the run (three), one that never falls
    /// when a delegate ends (three), and one that writes a line for a start that is not a new high.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "removing the scratch directory may find nothing to remove"
    )]
    #[test]
    fn the_peak_is_the_most_running_at_once_and_each_rise_is_written_once() {
        let state = crate::testutil::scratch_dir("peak-running");
        let record = SwarmRecord::begin(&state).expect("a record");
        let first = record.delegate_running();
        let second = record.delegate_running();
        drop(first);
        drop(second);
        let third = record.delegate_running();
        let rises = record.take_rises();
        assert_eq!(
            rises.iter().map(|rise| rise.1).collect::<Vec<_>>(),
            [1, 2],
            "{rises:?}"
        );
        assert!(rises[0].0 <= rises[1].0, "{rises:?}");
        assert!(record.take_rises().is_empty(), "a rise was written twice");
        drop(third);
        let fourth = record.delegate_running();
        assert!(record.take_rises().is_empty(), "{:?}", record.take_rises());
        drop(fourth);
        let _ = std::fs::remove_dir_all(&state);
    }
}
