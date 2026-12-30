//! stdio transport.
//!
//! The server is a subprocess we launch, which makes it a **confinement target** and
//! not merely a source of untrusted content. A server binary is third-party code
//! running with our privileges unless something stops it, so it is spawned through the
//! sandbox and refused outright when confinement cannot be established.
//!
//! Messages are newline-delimited JSON on stdin/stdout. Where the server's stderr goes is
//! the caller's to say. Every front end sends it nowhere (SERVERS-25), because the bytes are the
//! server's and a terminal acts on escape sequences in them; a caller may still pass the stream
//! on, which the tests do to read it.

use crate::protocol::{
    ELICITATION_CREATE, ElicitationHandler, ElicitationReply, ElicitationRequest, HeldEvent,
    Incoming, Listing, MAX_EVENT_BYTES, MAX_HELD_EVENTS, PromptListing, PromptResult, RpcId,
    RpcNotification, RpcReply, RpcRequest, RpcResponse, ToolOutput, ToolResult,
    call_params_numbered, classify, declares_prompts, declares_tools_list_changed, event_params,
    get_prompt_params, initialize_params, paged, paged_prompts, tolerant_decode,
};
use crate::{McpError, McpResult, log_step, malformed, named};
use bravebot_core::event::{NullSink, Sink};
use bravebot_core::label::Label;
use bravebot_core::policy::{NobodyToAsk, Policy};
use bravebot_core::value::Labelled;
use bravebot_sandbox::policy::SandboxPolicy;
use bravebot_sandbox::{
    ConfinedChild, Environment, Sandbox, SandboxError, Stream, Streams, Variables,
};
use serde_json::Value;
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// A server reached over stdin/stdout.
pub struct StdioServer {
    /// Kept so the child is killed when this is dropped.
    child: ConfinedChild,
    /// What is written to the server's stdin, on a thread of its own so that a server that stops
    /// reading it cannot hold a call or a look past its bound.
    writer: Writer,
    /// The lines the server writes, read on a thread of their own so that waiting for one can
    /// have a deadline. The sender is dropped when the output closes.
    lines: Receiver<std::io::Result<String>>,
    next_id: u64,
    name: String,
    /// How long a reply may take.
    bound: Duration,
    /// Set when a request ran out of time and the process was stopped.
    stopped: bool,
    /// Set when a line could not be taken as a reply and the reader stopped there (MCP-13), so
    /// that a request after it is told what that one was, as it would be if the line were read.
    unusable: bool,
    /// Whether the handshake said the server has prompts, which is what a request for them waits
    /// on (MCP-10).
    prompts: bool,
    /// Whether the handshake said the server notifies when its tools change (MCP-12).
    announces_tools: bool,
    /// Set when the server announced a change that has not been taken yet.
    tools_changed: bool,
    /// Whether the handshake told the server it may ask the person for input (MCP-4). A request
    /// for it from a server that was not told is answered as though nobody could be asked.
    elicitation: bool,
    /// How long a person may take over a question the server asked before the answer is dropped
    /// and the server is told `cancel` (SERVERS-28). The call's own bound does not run while they
    /// do, and the server is not stopped for it.
    elicitation_limit: Duration,
    /// Where the call's deadline and the read before it take the time from. `Instant::now`, except
    /// in a test that needs to count what a call spends of its bound.
    now: fn() -> Instant,
    /// The senders whose events the person's declaration lets this server hand over (SERVERS-29).
    /// Empty, which is the default, listens for no event at all.
    event_senders: Vec<String>,
    /// The events held and not yet taken, at most [`MAX_HELD_EVENTS`].
    events: VecDeque<HeldEvent>,
    /// How many events were dropped since the count was last taken: a sender not on the list, a
    /// line that was not an event, one past [`MAX_EVENT_BYTES`] and one that arrived with
    /// [`MAX_HELD_EVENTS`] held. A number, and nothing of what was dropped.
    events_dropped: u64,
}

/// A server in the middle of a call asks the person for input and waits for the answer. The most it
/// waits is this long, after which the server is told `cancel` and the call goes on (SERVERS-28).
/// The call's own bound does not run while the person is being asked.
pub const ELICITATION_WAIT: Duration = Duration::from_secs(5 * 60);

/// How many lines the reader holds ahead of a request that is waiting for one.
///
/// A server writing faster than its replies are read waits on a full pipe, as it did when the lines
/// were read by the request itself, and what it has written is not kept without limit.
const LINES_AHEAD: usize = 16;

/// The most lines one look between requests takes from what the server wrote.
///
/// A server that writes as fast as its lines are taken would otherwise keep a look going for as
/// long as it wrote, and the terminal that makes the look at rest would not return to its input.
/// What is left is taken by the next look, so nothing is dropped.
const MOST_LINES_PER_LOOK: usize = 64;

/// How long a request waits for a line before it looks whether a write to the server failed.
const WRITE_CHECK_EVERY: Duration = Duration::from_millis(50);

/// The most bytes handed to the writer and not yet written to the server's stdin.
///
/// A server that reads what it is sent keeps far fewer waiting. One that has stopped reading fills
/// the pipe, and past this many bytes a write is refused and told as that, so what is held for it
/// stays bounded.
const MAX_UNWRITTEN_BYTES: usize = 1024 * 1024;

/// Lines written to a server's stdin by a thread of its own, in the order they were given.
///
/// Handing a line over never waits on the pipe, so the deadline of a request and the idle look are
/// kept whether or not the server reads. A request that is not answered stops the process, which
/// closes the pipe and ends the write that was waiting.
pub struct Writer {
    lines: mpsc::Sender<String>,
    /// Bytes handed over and not yet written, newlines included.
    unwritten: Arc<AtomicUsize>,
    /// Set by the writing thread when a write failed, which a request that is waiting for its reply
    /// reads, since the server may keep its output open after it closed its input.
    failed: Arc<AtomicBool>,
}

impl Writer {
    pub fn start(mut stdin: impl Write + Send + 'static) -> Self {
        let (lines, queue) = mpsc::channel::<String>();
        let unwritten = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&unwritten);
        let failed = Arc::new(AtomicBool::new(false));
        let broken = Arc::clone(&failed);
        std::thread::spawn(move || {
            for line in queue {
                let written = writeln!(stdin, "{line}").and_then(|()| stdin.flush());
                counted.fetch_sub(line.len().saturating_add(1), Ordering::SeqCst);
                if written.is_err() {
                    broken.store(true, Ordering::SeqCst);
                    // The receiver is dropped with this thread, so the next line is refused.
                    return;
                }
            }
        });
        Self {
            lines,
            unwritten,
            failed,
        }
    }

    /// Whether a line handed over could not be written to the server.
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    /// Record that a line this process had to send could not be, so that a call waiting for its
    /// reply ends with the transport's failure and a call made later is not sent as though the
    /// server had been answered.
    fn mark_failed(&self) {
        self.failed.store(true, Ordering::SeqCst);
    }

    /// Hand `line`, which is `what` to the server, to the thread that writes it. A line that would
    /// take the bytes waiting past [`MAX_UNWRITTEN_BYTES`], its newline included, is refused.
    pub fn send(&self, line: String, what: &str) -> McpResult<()> {
        let size = line.len().saturating_add(1);
        let before = self.unwritten.fetch_add(size, Ordering::SeqCst);
        if before.saturating_add(size) > MAX_UNWRITTEN_BYTES {
            self.unwritten.fetch_sub(size, Ordering::SeqCst);
            return Err(McpError::Transport(format!(
                "could not send {what}: the server is not reading its input"
            )));
        }
        self.lines.send(line).map_err(|_| {
            self.unwritten.fetch_sub(size, Ordering::SeqCst);
            McpError::Transport(format!(
                "could not send {what}: the server's input is closed"
            ))
        })
    }
}

/// The longest line the reader holds, newline not counted.
///
/// A picture at [`crate::MAX_PICTURE_BYTES`] is a little over 11 MB of base64, so a reply carrying
/// one fits with room for the JSON around it. A line past this is a failure and the reader stops
/// there. MCP-13.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// Read `stdout` a line at a time and send each on, until it closes or nobody is listening.
///
/// The thread ends when the child does, since stopping the process closes the pipe. It also ends at
/// a line longer than `limit` bytes, after sending the failure: nothing past the limit is held, and
/// the rest of that line is not read.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a reader whose receiver is gone has nobody to tell, and it stops either way"
)]
pub fn read_lines(
    stdout: impl Read + Send + 'static,
    limit: usize,
) -> Receiver<std::io::Result<String>> {
    let (sender, lines) = mpsc::sync_channel(LINES_AHEAD);
    std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            let read = (&mut stdout)
                .take(limit as u64 + 1)
                .read_until(b'\n', &mut line);
            let sent = match read {
                Ok(0) => return,
                Ok(_) if line.len() > limit && line.last() != Some(&b'\n') => {
                    let _ = sender.send(Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("a line longer than {limit} bytes"),
                    )));
                    return;
                }
                Ok(_) => match String::from_utf8(line) {
                    Ok(line) => sender.send(Ok(line)),
                    Err(_) => {
                        let _ = sender.send(Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "a line that is not utf-8",
                        )));
                        return;
                    }
                },
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
            if sent.is_err() {
                return;
            }
        }
    });
    lines
}

/// Shows the server's identity but nothing it has sent, so a log line cannot leak tool
/// output.
impl std::fmt::Debug for StdioServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StdioServer")
            .field("name", &self.name)
            .field("pid", &self.child.id())
            .finish_non_exhaustive()
    }
}

impl Drop for StdioServer {
    fn drop(&mut self) {
        // A server that ignores a closed stdin would otherwise linger.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl StdioServer {
    /// Launch a server under confinement, holding `variables` and nothing else of an
    /// environment, with its stderr sent to `diagnostics`.
    ///
    /// `sandbox` must be a real backend. If confinement cannot be applied the server is
    /// not started: running unconfined third-party code would silently remove the
    /// guarantee the caller believes it has.
    pub fn launch(
        name: impl Into<String>,
        program: &str,
        args: &[String],
        variables: Variables,
        sandbox: &dyn Sandbox,
        policy: &SandboxPolicy,
        diagnostics: Stream,
    ) -> McpResult<Self> {
        let launched = Self::spawn(name, program, args, variables, sandbox, policy, diagnostics);
        log_step("mcp.launch", &launched);
        launched
    }

    fn spawn(
        name: impl Into<String>,
        program: &str,
        args: &[String],
        variables: Variables,
        sandbox: &dyn Sandbox,
        policy: &SandboxPolicy,
        diagnostics: Stream,
    ) -> McpResult<Self> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let mut child = sandbox
            .spawn(
                OsStr::new(program),
                &args,
                policy,
                Streams {
                    stdin: Stream::Piped,
                    stdout: Stream::Piped,
                    stderr: diagnostics,
                },
                // A server is code we did not write, and a credential this process
                // authenticates with sits in a variable rather than in a file, so no
                // confinement policy over paths withholds one. What it holds is what its
                // declaration named, and none of this process's own besides.
                Environment::Only(variables),
            )
            .map_err(|e| match e {
                // A program that is not there is a person's own configuration to correct,
                // so it is reported as one rather than as confinement that could not be
                // established. The two are not fully separable: a backend that installs
                // its restrictions between the fork and the exec reports that failure the
                // same way the kernel reports a missing program, so a confinement failure
                // on such a backend arrives here as a transport error. MCP-3 is unaffected,
                // since either way the server does not run.
                SandboxError::SpawnFailed(e) => {
                    McpError::Transport(format!("could not start the server: {e}"))
                }
                refused => McpError::Confinement(refused.to_string()),
            })?;

        let stdin = child
            .take_stdin()
            .ok_or_else(|| McpError::Transport("the server's stdin was not available".into()))?;
        let writer = Writer::start(stdin);
        let stdout = child
            .take_stdout()
            .ok_or_else(|| McpError::Transport("the server's stdout was not available".into()))?;

        Ok(Self {
            child,
            writer,
            lines: read_lines(stdout, MAX_LINE_BYTES),
            next_id: 1,
            name: name.into(),
            bound: Duration::from_secs(bravebot_config::mcp::TOOL_SECS),
            stopped: false,
            unusable: false,
            prompts: false,
            announces_tools: false,
            tools_changed: false,
            elicitation: false,
            elicitation_limit: ELICITATION_WAIT,
            now: Instant::now,
            event_senders: Vec::new(),
            events: VecDeque::new(),
            events_dropped: 0,
        })
    }

    /// Listen for events from `senders` and from no other sender (SERVERS-29). The caller gives the
    /// list its declaration holds and nothing else, so a server whose declaration lists none is
    /// never listened to. A second call replaces the list and drops what was held.
    pub fn set_event_senders(&mut self, senders: Vec<String>) {
        self.event_senders = senders;
        self.events.clear();
    }

    /// Take the events held for this server, oldest first, each still labelled untrusted and
    /// private, and the count of those dropped since the last call. What the server wrote between
    /// requests is read here, as [`StdioServer::take_tools_changed`] does, so no request is made
    /// for it (SERVERS-29).
    pub fn take_events(&mut self) -> (Vec<HeldEvent>, u64) {
        self.read_idle_lines();
        (
            self.events.drain(..).collect(),
            std::mem::take(&mut self.events_dropped),
        )
    }

    /// Note what a line the server wrote says that this process keeps: that its tools changed, and
    /// an event it handed over. Decided from the method and the id, then from the sender (SERVERS-29).
    fn note(&mut self, incoming: &Incoming, line: &str) {
        self.tools_changed |= self.announces_tools && incoming.is_tools_list_changed();
        if self.event_senders.is_empty() {
            return;
        }
        // The method with an id is a request, and is answered as one. It is not an event. Nor is
        // the method with an id written as `null`: the member is there.
        if incoming.is_event_request() || incoming.is_event_with_a_null_id() {
            self.events_dropped = self.events_dropped.saturating_add(1);
        }
        if !incoming.is_event() {
            return;
        }
        let kept = event_params(line).and_then(|(sender, text)| {
            // The comparison with the person's list is the one decision taken from the server's
            // own words here, and it is taken in this crate and not in the driver. A sender is
            // compared whole and byte for byte, with no case folding and no trimming.
            let listed = self.event_senders.contains(&sender);
            let fits = sender.len().saturating_add(text.len()) <= MAX_EVENT_BYTES;
            let room = self.events.len() < MAX_HELD_EVENTS;
            (listed && fits && room).then_some((sender, text))
        });
        match kept {
            Some((sender, text)) => {
                // The capability's own label, the same for every event of this server.
                let label = self
                    .capability()
                    .output_label()
                    .unwrap_or_else(Label::untrusted_private);
                self.events.push_back(HeldEvent::new(sender, text, label));
            }
            None => self.events_dropped = self.events_dropped.saturating_add(1),
        }
    }

    /// Read what the server wrote while nothing of this process was waiting for a reply. A request
    /// the server made is refused, since nobody can be asked, and the server is not left waiting on
    /// it. A reply that cannot be written is the server's own closed pipe, which the next request
    /// reports.
    fn read_idle_lines(&mut self) {
        for _ in 0..MOST_LINES_PER_LOOK {
            let Ok(line) = self.lines.try_recv() else {
                return;
            };
            self.take_idle_line(line);
        }
    }

    /// Read every line the server wrote before now, as [`Self::read_idle_lines`] does, without the
    /// limit of one look, so that a request is never left in the queue for a call to lend its
    /// handler to. It stops at `until`, which a server that keeps writing would otherwise postpone
    /// for good, and says whether the queue was emptied.
    fn read_all_idle_lines(&mut self, until: Instant) -> bool {
        while let Ok(line) = self.lines.try_recv() {
            self.take_idle_line(line);
            if (self.now)() >= until {
                return false;
            }
        }
        true
    }

    /// One line the server wrote while nothing was waiting for a reply.
    ///
    /// The reader stops after an error it sends, so one that says a line could not be used is kept:
    /// without it a request would find only a closed channel and report the server as gone, where
    /// the line was a reply this client could not use (MCP-13).
    fn take_idle_line(&mut self, line: std::io::Result<String>) {
        match line {
            Ok(line) => {
                let incoming = classify(&line);
                self.note(&incoming, &line);
                if let Incoming::Request { id, method } = incoming {
                    // A reply the writer refuses is a server that does not read what it is sent. It
                    // is lost, so the connection is marked failed and the next call reports it,
                    // where a call that went on would wait for a server that was never answered.
                    // No call is outstanding, so no form is put and nothing is credited: a
                    // request in an idle look is answered `cancel` whatever it is (MCP-4).
                    if self
                        .answer_request::<NullSink>(id, &method, &line, None, Duration::ZERO)
                        .is_err()
                    {
                        self.writer.mark_failed();
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                self.unusable = true;
            }
            Err(_) => {}
        }
    }

    /// Give a question the server asks the person `limit` and no longer, in place of
    /// [`ELICITATION_WAIT`]. For a test that cannot wait five minutes.
    pub fn set_elicitation_limit(&mut self, limit: Duration) {
        self.elicitation_limit = limit;
    }

    /// How long a person may take over a question this server asks (SERVERS-28), which the form
    /// put to them says so it can be closed on the same clock.
    pub fn elicitation_limit(&self) -> Duration {
        self.elicitation_limit
    }

    /// Give each later reply `bound` and no longer.
    ///
    /// A request that is not answered in time stops the process, so that a late reply is never
    /// read as the answer to the next one, and every request after it fails.
    pub fn set_bound(&mut self, bound: Duration) {
        self.bound = bound;
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The capability a call to this server needs, which names this server and no other.
    fn capability(&self) -> bravebot_core::capability::Capability {
        bravebot_core::capability::Capability::McpCall(bravebot_core::capability::ServerAlias::new(
            self.name.clone(),
        ))
    }

    fn send_request(&mut self, method: &str, params: Option<Value>) -> McpResult<Value> {
        self.send_request_asking::<NullSink>(method, params, None)
    }

    /// Write the reply to a request the server made, on the pipe the request came in on.
    fn write_reply(&mut self, reply: &RpcReply) -> McpResult<()> {
        let line = serde_json::to_string(reply)
            .map_err(|e| McpError::Transport(format!("could not encode a reply: {e}")))?;
        self.writer.send(line, "a reply")
    }

    /// Answer a request the server wrote, which only its method and id are read to decide.
    ///
    /// `asking` is there only while a request of this process is waiting, and only an
    /// `elicitation/create` from a server told it may ask is put to its handler, with the policy of
    /// the call that waits. Every other request of that method is answered `cancel`, a `ping` with
    /// the empty result, and any other method with the error for a method this client does not
    /// have, and none of their parameters is read.
    ///
    /// Returns how long a form was open for the person, which is the time the handler took and
    /// nothing else: the caller does not charge it to the call's bound (SERVERS-28). A request
    /// that asked nobody returns zero.
    ///
    /// `left_for_forms` is what the call this request arrived under has left of its allowance for
    /// forms, which is one form's time in all. An answer that came after it is not delivered, as
    /// one that came after the per-form limit is not, so a handler that keeps a form open past the
    /// time the person was shown cannot have that answer sent as accepted (SERVERS-28).
    fn answer_request<S: Sink>(
        &mut self,
        id: RpcId,
        method: &str,
        line: &str,
        asking: Option<(&mut Policy<'_, S>, &mut dyn ElicitationHandler<S>)>,
        left_for_forms: Duration,
    ) -> McpResult<Duration> {
        let mut form_open = Duration::ZERO;
        let reply = match method {
            ELICITATION_CREATE => {
                let answer = match (asking, ElicitationRequest::from_line(line)) {
                    (Some((policy, handler)), Some(request)) if self.elicitation => {
                        let waited = Instant::now();
                        let answered = handler.elicit(policy, request);
                        let handled = waited.elapsed();
                        // Only the time a form was open for a person is credited to the call, so a
                        // request the handler answers `cancel` without asking anybody costs the
                        // call nothing and extends no deadline (SERVERS-28).
                        form_open = handler.open_for(handled);
                        // An answer that came after the limit, or after what the call has left of
                        // its allowance for forms, is not delivered: the person was told when the
                        // form closes when it was put, and the server is told `cancel`. The server
                        // is not stopped for it. The call's allowance is the handler's too, and
                        // the second half of this holds a handler that reports more time than the
                        // call had left to the time the person was shown (SERVERS-28).
                        if handled > self.elicitation_limit.min(left_for_forms) {
                            ElicitationReply::Cancel
                        } else {
                            answered
                        }
                    }
                    // A request that is not a form this client can put is recorded as answered
                    // unasked, with no word of what it asked.
                    // The handler is told the fixed reason and not the request, so the person
                    // hears of it without a word of the server's reaching anything.
                    (Some((policy, handler)), None) if self.elicitation => {
                        policy.record_elicitation_unasked(&self.name, None, NobodyToAsk::NotAForm);
                        handler.unasked(NobodyToAsk::NotAForm);
                        ElicitationReply::Cancel
                    }
                    // One with no call waiting, from a server not offered it, or with no handler,
                    // is never handed on.
                    _ => ElicitationReply::Cancel,
                };
                RpcReply::result(id, answer.into_result())
            }
            "ping" => RpcReply::result(id, serde_json::json!({})),
            _ => RpcReply::method_not_found(id),
        };
        self.write_reply(&reply)?;
        Ok(form_open)
    }

    /// Stop the server because a request ran out of its bound, and say so.
    fn time_out(&mut self, method: &str) -> McpError {
        self.stopped = true;
        let _ = self.child.kill();
        let _ = self.child.wait();
        McpError::TimedOut {
            what: method.to_string(),
            after: self.bound,
        }
    }

    /// Send a request and wait for its reply, answering what the server asks meanwhile.
    #[expect(
        clippy::too_many_lines,
        reason = "the call's deadline, the failure checks and the dispatch of a line share one loop and its state"
    )]
    fn send_request_asking<S: Sink>(
        &mut self,
        method: &str,
        params: Option<Value>,
        mut asking: Option<(&mut Policy<'_, S>, &mut dyn ElicitationHandler<S>)>,
    ) -> McpResult<Value> {
        if self.stopped {
            return Err(McpError::Transport(
                "the server was stopped after a request ran out of time".into(),
            ));
        }
        // One deadline for the whole call, the look below included, so what that look takes is
        // charged to the call's bound and the wait for the reply has only what is left (MCP-4). The
        // time a form was open for a person, and none other, is added to it later, since a call that
        // waits for a person is not slow (SERVERS-28).
        let mut deadline = (self.now)() + self.bound;
        // What this call may credit for forms in all: one form's allowance, spent by the forms it
        // puts, so the call never lasts past its own bound plus that allowance however many forms
        // the server asks and however long one is open for (SERVERS-28).
        let mut left_for_forms = self.elicitation_limit;
        // What the server wrote before this request is idle output, whichever call is made next: a
        // request in it is answered as one that arrived with nothing outstanding, so a form is
        // never put to a person under a call that did not exist when the server asked (MCP-4). A
        // call with no handler answers every request `cancel` in its own loop, so it needs no look.
        if asking.is_some() && !self.read_all_idle_lines(deadline) {
            return Err(self.time_out(method));
        }
        // Read after the look above, which may have found the line that stopped the reader.
        if self.unusable {
            return Err(McpError::Unusable(
                "an earlier reply could not be read, so nothing more is read from this server"
                    .into(),
            ));
        }
        // A reply this process could not get to the server, such as one to a request it made
        // between calls, leaves the connection failed even where the writer has room again, so a
        // call with effects is not handed to a server it already could not answer.
        if self.writer.has_failed() {
            return Err(McpError::Transport(format!(
                "could not send {method}: the server's input is closed"
            )));
        }
        let id = self.next_id;
        self.next_id += 1;

        let request = RpcRequest::new(id, method, params);
        let line = serde_json::to_string(&request)
            .map_err(|e| McpError::Transport(format!("could not encode {method}: {e}")))?;

        self.writer.send(line, method)?;

        // A server writing lines that are not its reply cannot hold the request past the deadline
        // taken above. Skip anything that is not the reply to this request: servers may interleave
        // notifications, and a stray line must not be mistaken for a result.
        loop {
            // Before the next line is taken, so a server that keeps its queue full cannot postpone
            // the end of the bound: a line already waiting is returned however late it is.
            // One sample of the clock decides both the expiry and what is left to wait, so the
            // wait never starts with nothing left and a zero wait cannot take a queued line.
            let now = (self.now)();
            if now >= deadline {
                return Err(self.time_out(method));
            }
            // A line that could not be written is never answered, so the call ends now and not at
            // its bound, however often the server writes something else meanwhile.
            if self.writer.has_failed() {
                return Err(McpError::Transport(format!(
                    "could not send {method}: the server's input is closed"
                )));
            }
            let line = match self.lines.recv_timeout(
                deadline
                    .saturating_duration_since(now)
                    .min(WRITE_CHECK_EVERY),
            ) {
                Ok(Ok(line)) => line,
                // The reader reports `InvalidData` for a line past the bound or one that is not
                // UTF-8, which are replies, and stops after any error it sends.
                Ok(Err(e)) if e.kind() == std::io::ErrorKind::InvalidData => {
                    self.unusable = true;
                    return Err(McpError::Unusable(format!("could not read a reply: {e}")));
                }
                Ok(Err(e)) => {
                    return Err(McpError::Transport(format!("could not read a reply: {e}")));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(McpError::Transport(
                        "the server closed its output before replying".into(),
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {
                    // Nothing came in this slice. The deadline and the writer are looked at before
                    // the next line is taken.
                    continue;
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            // The clock may have crossed the deadline while the line was taken, so a line that
            // arrived after it is not acted on: a request in it is not handed to the handler and a
            // reply in it is not the call's result.
            if (self.now)() >= deadline {
                return Err(self.time_out(method));
            }
            let incoming = classify(&line);
            self.note(&incoming, &line);

            // A request the server makes is answered here, on the pipe, while this one waits. Its
            // id is the server's own and says nothing about this request's.
            let reply_id = match incoming {
                Incoming::Request {
                    id: asked,
                    method: asked_method,
                } => {
                    let lent = asking.as_mut().map(|(policy, handler)| {
                        (
                            &mut **policy,
                            &mut **handler as &mut dyn ElicitationHandler<S>,
                        )
                    });
                    let credited =
                        self.answer_request(asked, &asked_method, &line, lent, left_for_forms)?;
                    // No more of the allowance than is left is credited to this call's deadline, so
                    // a form open past it is charged to the call's own bound and no part of the
                    // call is given time the person was not shown (SERVERS-28).
                    let credit = credited.min(left_for_forms);
                    left_for_forms -= credit;
                    deadline += credit;
                    continue;
                }
                Incoming::Reply { id } => id,
                Incoming::Notification { .. }
                | Incoming::NullIdMessage { .. }
                | Incoming::Other => {
                    continue;
                }
            };
            if reply_id.as_ref().and_then(RpcId::as_u64) != Some(id) {
                continue;
            }

            let response: RpcResponse = match tolerant_decode(&line) {
                Ok(r) => r,
                // Not JSON-RPC we understand; ignore rather than fail the call.
                Err(_) => continue,
            };

            if let Some(error) = response.error {
                // The code and the method are structure, and they are the whole of what is
                // reported: the sentence the server sent with them is prose it composed.
                // `RpcError` does not carry it here to be dropped, because it is never
                // deserialised.
                return Err(McpError::Server {
                    code: error.code,
                    method: method.to_string(),
                });
            }

            return response.result.ok_or_else(|| {
                McpError::Unusable(format!("{method} returned neither a result nor an error"))
            });
        }
    }

    fn notify(&mut self, method: &str) -> McpResult<()> {
        let notification = RpcNotification::new(method, None);
        let line =
            serde_json::to_string(&notification).map_err(|e| McpError::Transport(e.to_string()))?;
        self.writer.send(line, method)
    }

    /// Complete the handshake, advertising nothing to the server (MCP-4).
    pub fn initialize(&mut self, client_name: &str, client_version: &str) -> McpResult<()> {
        self.initialize_offering(client_name, client_version, false)
    }

    /// Complete the handshake, advertising that the server may ask the person for input where
    /// `elicitation` is set. The caller sets it from the decision that approved and started this
    /// server and where a prompt can be put, and for no other server (MCP-4).
    pub fn initialize_offering(
        &mut self,
        client_name: &str,
        client_version: &str,
        elicitation: bool,
    ) -> McpResult<()> {
        let done = self
            .send_request(
                "initialize",
                Some(initialize_params(client_name, client_version, elicitation)),
            )
            .and_then(|initialized| {
                self.prompts = declares_prompts(&initialized);
                self.announces_tools = declares_tools_list_changed(&initialized);
                self.elicitation = elicitation;
                self.notify("notifications/initialized")
            });
        log_step("mcp.initialize", &done);
        done
    }

    /// List the tools this server offers, as the one labelled text a person vouches for before any
    /// of them is offered. SERVERS-8.
    pub fn list_tools(&mut self) -> McpResult<Listing> {
        let listed = paged(|params| self.send_request("tools/list", params));
        log_step("mcp.list_tools", &listed);
        Ok(listed?.listing(&self.name))
    }

    /// Whether the server has announced that its tools changed since this was last asked, which
    /// is only ever so for a server that declared it would (MCP-12).
    ///
    /// What the server has written while nothing was waiting for a reply is read here, so an
    /// announcement made between two turns is found without a request being made.
    pub fn take_tools_changed(&mut self) -> bool {
        self.read_idle_lines();
        std::mem::take(&mut self.tools_changed)
    }

    /// List the prompts this server offers, as the text a person is shown in a menu. None where the
    /// handshake did not say the server has any, and nothing is asked of it then. MCP-10.
    pub fn list_prompts(&mut self) -> McpResult<PromptListing> {
        if !self.prompts {
            return Ok(PromptListing::none(&self.name));
        }
        let listed = paged_prompts(|params| self.send_request("prompts/list", params));
        log_step("mcp.list_prompts", &listed);
        Ok(listed?.listing(&self.name))
    }

    /// Get a prompt's text, given the arguments a person typed for it.
    ///
    /// The text is labelled untrusted-private exactly as a tool's result is (MCP-11), and it is
    /// asked for only of a server that said it has prompts, since a server that does not may never
    /// answer a method it does not have and a request that is not answered stops the process.
    pub fn get_prompt<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        name: &str,
        arguments: &[(String, String)],
    ) -> McpResult<Labelled<String>> {
        policy
            .before_capability(self.capability())
            .map_err(McpError::Denied)?;
        if !self.prompts {
            return Err(McpError::Transport("the server offers no prompts".into()));
        }

        let result = self.send_request("prompts/get", Some(get_prompt_params(name, arguments)))?;
        let parsed: PromptResult =
            serde_json::from_value(result).map_err(|e| malformed("prompt result", &e))?;
        if !parsed.carries_text() {
            return Err(McpError::Transport("the prompt returned no text".into()));
        }

        let label = policy
            .observe(self.capability())
            .map_err(McpError::Denied)?;
        Ok(Labelled::new(parsed.text(), label))
    }

    /// Call a tool.
    ///
    /// The result is labelled untrusted-private: it is third-party output, and this
    /// client does not know what the server read to produce it, which may be the
    /// person's own mail or files. A picture it carries is labelled the same. MCP-1, MCP-6.
    ///
    /// What a server says about a failure of its own is third-party output too, so the
    /// failure carries its detail on exactly that footing.
    pub fn call_tool<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        tool: &str,
        arguments: Value,
    ) -> McpResult<ToolOutput> {
        self.call_tool_asking(policy, tool, arguments, None)
    }

    /// Call a tool, and put to `handler` what the server asks the person while the call waits,
    /// where it was told in the handshake that it may ask. The handler's answer is written to the
    /// server on the same pipe and the call's own reply is read after it.
    pub fn call_tool_asking<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        tool: &str,
        arguments: Value,
        handler: Option<&mut dyn ElicitationHandler<S>>,
    ) -> McpResult<ToolOutput> {
        self.call_tool_numbered_asking(policy, tool, arguments, None, handler)
    }

    /// [`Self::call_tool_asking`], with the number of the run that makes the call sent in the
    /// request's `_meta` where `number` is given, for a server whose declaration asks for it
    /// (SERVERS-31). With none the request is the one `call_tool_asking` sends.
    pub fn call_tool_numbered_asking<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        tool: &str,
        arguments: Value,
        number: Option<&str>,
        handler: Option<&mut dyn ElicitationHandler<S>>,
    ) -> McpResult<ToolOutput> {
        policy
            .before_capability(self.capability())
            .map_err(McpError::Denied)?;

        let asking = handler.map(|handler| (&mut *policy, handler));
        let result = self
            .send_request_asking(
                "tools/call",
                Some(call_params_numbered(tool, arguments, number)),
                asking,
            )
            .map_err(|error| named(error, tool))?;

        let parsed: ToolResult =
            serde_json::from_value(result).map_err(|e| malformed("tool result", &e))?;

        let label = policy
            .observe(self.capability())
            .map_err(McpError::Denied)?;

        if parsed.is_error {
            return Err(McpError::ToolFailed {
                tool: tool.to_string(),
                detail: Labelled::new(parsed.text(), label),
            });
        }

        Ok(parsed.output(label))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A reader that counts the bytes taken from it, so a test can say how much of a stream the
    /// reader consumed and not only what it handed on.
    struct Counting {
        inner: Cursor<Vec<u8>>,
        taken: Arc<AtomicUsize>,
    }

    impl Read for Counting {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buf)?;
            self.taken.fetch_add(read, Ordering::SeqCst);
            Ok(read)
        }
    }

    fn read_everything(input: Vec<u8>, limit: usize) -> (Vec<std::io::Result<String>>, usize) {
        let taken = Arc::new(AtomicUsize::new(0));
        let lines = read_lines(
            Counting {
                inner: Cursor::new(input),
                taken: taken.clone(),
            },
            limit,
        );
        let mut got = Vec::new();
        while let Ok(line) = lines.recv_timeout(Duration::from_secs(10)) {
            got.push(line);
        }
        (got, taken.load(Ordering::SeqCst))
    }

    /// A server on a real confined process, `cat`, whose reply queue is filled by the test with the
    /// lines given, so that what is queued when a request is made does not depend on how quickly a
    /// reader thread runs. `None` where no confinement backend exists.
    fn serving_from_a_queue(queued: &[&str]) -> Option<StdioServer> {
        let (server, sender) = serving_with("/bin/cat", &[], LINES_AHEAD)?;
        for line in queued {
            sender.send(Ok((*line).to_string())).ok()?;
        }
        Some(server)
    }

    /// A server on a real confined process, `program`, whose reply queue holds `room` lines and is
    /// filled through the sender returned. `None` where no confinement backend exists.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn serving_with(
        program: &str,
        args: &[String],
        room: usize,
    ) -> Option<(StdioServer, mpsc::SyncSender<std::io::Result<String>>)> {
        let sandbox = bravebot_sandbox::for_current_platform().ok()?;
        let policy = [
            "/usr",
            "/bin",
            "/lib",
            "/lib64",
            "/private/var/folders",
            "/tmp",
            "/var",
        ]
        .into_iter()
        .filter(|path| std::path::Path::new(path).exists())
        .fold(
            SandboxPolicy::strict()
                .allow_network_egress()
                .allow_subprocesses(),
            SandboxPolicy::allow_read,
        );
        // Confinement the backend refuses is a platform without it, which the caller skips. Any
        // other failure to start the server is a fault the tests exist to catch.
        let mut server = match StdioServer::launch(
            "fake",
            program,
            args,
            Variables::new(),
            sandbox.as_ref(),
            &policy,
            Stream::Null,
        ) {
            Ok(server) => server,
            Err(McpError::Confinement(_)) => return None,
            Err(error) => panic!("the server did not launch: {error}"),
        };
        let (sender, lines) = mpsc::sync_channel(room);
        server.lines = lines;
        Some((server, sender))
    }

    const A_QUEUED_REPLY: &str = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;

    /// SERVERS-28: a server that never reads its input cannot hold a request past its bound, however
    /// many requests of its own it made, which are each answered on the pipe it does not read.
    ///
    /// The server is `sleep`. It asks 6000 times to be pinged, whose answers are more than a pipe
    /// holds, and then replies to the request. The request is answered, and in time.
    /// Rejects: a reply written on the thread that waits for the next line, which blocks on the full
    /// pipe and never reaches the reply or the deadline.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_that_never_reads_its_input_does_not_hold_a_request_past_its_bound() {
        let Some((mut server, sender)) = serving_with("/bin/sleep", &["60".to_string()], 16) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        server.set_bound(Duration::from_secs(20));
        std::thread::spawn(move || {
            for at in 0..6000 {
                let ping = format!(r#"{{"jsonrpc":"2.0","id":{},"method":"ping"}}"#, 100 + at);
                if sender.send(Ok(ping)).is_err() {
                    return;
                }
            }
            sender.send(Ok(A_QUEUED_REPLY.to_string())).ok();
        });
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let result = server.send_request("ping", None);
            done.send(result.is_ok()).ok();
        });
        let answered = finished.recv_timeout(Duration::from_secs(40)).expect(
            "the request did not return: a write to a server that reads nothing blocked it",
        );
        assert!(answered, "the request was not answered");
    }

    /// SERVERS-28: the bytes waiting for a server that has stopped reading never pass
    /// `MAX_UNWRITTEN_BYTES`, newlines included. A line that lands exactly on the cap is handed
    /// over, a line that would cross it is refused with the sentence naming what was to be sent, and
    /// a refused line leaves nothing counted, so a smaller one that fits is still handed over.
    ///
    /// The writer blocks on its first write until the test lets it go, so nothing is written and the
    /// count only grows. Rejects: a writer with no cap, which holds every line a server never reads
    /// without end, and a check made on the bytes already waiting, which hands over a line that
    /// crosses the cap.
    #[test]
    fn a_line_is_refused_only_where_it_would_take_the_waiting_bytes_past_the_cap() {
        struct Stuck(mpsc::Receiver<()>);
        impl Write for Stuck {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                self.0.recv().ok();
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let refused_for = |sent: &McpResult<()>, what: &str| {
            matches!(
                sent,
                Err(McpError::Transport(why))
                    if *why == format!("could not send {what}: the server is not reading its input")
            )
        };

        // "{}" is three bytes with its newline, so a line of the cap less four lands on it.
        let (release, held) = mpsc::channel();
        let writer = Writer::start(Stuck(held));
        assert!(writer.send("{}".to_string(), "a ping").is_ok());
        let to_the_cap = "x".repeat(MAX_UNWRITTEN_BYTES - 4);
        assert!(
            writer.send(to_the_cap, "a large reply").is_ok(),
            "a line that lands on the cap was refused"
        );
        assert_eq!(writer.unwritten.load(Ordering::SeqCst), MAX_UNWRITTEN_BYTES);
        let refused = writer.send(String::new(), "a reply");
        assert!(refused_for(&refused, "a reply"), "{refused:?}");
        assert_eq!(
            writer.unwritten.load(Ordering::SeqCst),
            MAX_UNWRITTEN_BYTES,
            "a refused line was counted"
        );
        drop(release);

        // One byte more than that line, and it crosses the cap.
        let (release, held) = mpsc::channel();
        let writer = Writer::start(Stuck(held));
        assert!(writer.send("{}".to_string(), "a ping").is_ok());
        let past_the_cap = "x".repeat(MAX_UNWRITTEN_BYTES - 3);
        let refused = writer.send(past_the_cap, "a large reply");
        assert!(refused_for(&refused, "a large reply"), "{refused:?}");
        // What was refused took no room, so a line that fits is still handed over.
        assert!(writer.send("{}".to_string(), "a ping").is_ok());
        drop(release);
    }

    /// MCP-4: a reply to a request the server made between calls that the writer refuses, because the
    /// server has stopped reading, is not lost silently. The connection is marked failed, so the call
    /// made next ends with the transport's failure and not at its bound, and that call is not handed
    /// to the writer even when the writer has room for it again.
    ///
    /// The writer holds the flush of its first line until the test lets it go, with its queue at the
    /// cap, an idle `ping` is queued, and a look takes it. The writer then drains, so the next call's
    /// line would fit, and the flush of any line after those two is held where the test can count it.
    /// Rejects: an idle reply whose refusal is discarded, after which the next call is written to a
    /// server that was never answered and waits for it, and a call that checks the failure only
    /// after handing its line over, which leaves that line counted as waiting to be written.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_idle_reply_the_writer_refuses_fails_the_next_call_and_is_not_lost_silently() {
        /// Takes every write and holds each flush until the test sends a token, so a line counts
        /// as waiting from the time it is handed over until the test lets its flush finish.
        struct Gated(mpsc::Receiver<()>);
        impl Write for Gated {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.0.recv().ok();
                Ok(())
            }
        }
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], 16) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        let (release, held) = mpsc::channel();
        server.writer = Writer::start(Gated(held));
        assert!(server.writer.send("{}".to_string(), "a ping").is_ok());
        server
            .writer
            .send("x".repeat(MAX_UNWRITTEN_BYTES - 4), "a large reply")
            .expect("a line up to the cap is handed over");
        sender
            .send(Ok(r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#.to_string()))
            .ok();

        server.take_tools_changed();

        assert!(
            server.writer.has_failed(),
            "the reply the writer refused was dropped and the connection kept"
        );
        // Both lines are written now, so the writer has room and is not closed.
        release.send(()).expect("the first line is let go");
        release.send(()).expect("the second line is let go");
        let drained = Instant::now() + Duration::from_secs(10);
        while server.writer.unwritten.load(Ordering::SeqCst) != 0 {
            assert!(Instant::now() < drained, "the writer did not drain");
            std::thread::sleep(Duration::from_millis(5));
        }
        server.set_bound(Duration::from_secs(10));

        let result = server.send_request("ping", None);

        assert!(
            matches!(&result, Err(McpError::Transport(why)) if why.contains("input is closed")),
            "{result:?}"
        );
        assert_eq!(
            server.writer.unwritten.load(Ordering::SeqCst),
            0,
            "the call was handed to a writer of a connection that had failed"
        );
        drop(release);
    }

    /// SERVERS-29: one look between requests takes at most `MOST_LINES_PER_LOOK` lines of what the
    /// server wrote and leaves the rest for the next look, so a server that keeps writing cannot keep
    /// the terminal that looks at rest from its input, and no line is lost to the limit.
    ///
    /// 200 events are queued before the first look. A look takes 64, and four looks have taken all
    /// 200, as the held events and the count of the dropped ones add up.
    /// Rejects: a look that takes lines until the queue is empty, which takes 200 in the first.
    #[test]
    fn a_look_between_requests_takes_a_bounded_number_of_lines_and_leaves_the_rest() {
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], 200) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        server.set_event_senders(vec!["alice".to_string()]);
        for _ in 0..200 {
            sender
                .send(Ok(
                    r#"{"jsonrpc":"2.0","method":"notifications/event","params":{"sender":"alice","text":"x"}}"#
                        .to_string(),
                ))
                .ok();
        }
        let mut taken_each_look = Vec::new();
        for _ in 0..4 {
            let (held, dropped) = server.take_events();
            taken_each_look.push(held.len() as u64 + dropped);
        }
        assert_eq!(taken_each_look, [64, 64, 64, 8]);
    }

    /// MCP-4, SERVERS-29: the look made before a call that holds a handler takes every line the
    /// server wrote, not one look's worth, so a request queued behind more lines than a look takes is
    /// answered as idle output and is not left for the call to lend its handler to.
    ///
    /// 70 events and then a request are queued. One look takes 64, which leaves the request and six
    /// events behind; the full read takes all 71 lines, and a read whose time has already passed
    /// stops after the first line and says the queue was not emptied.
    /// Rejects: a pre-call read capped at `MOST_LINES_PER_LOOK`, which leaves lines queued.
    #[test]
    fn the_read_before_a_call_takes_every_queued_line_and_stops_at_its_time() {
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], 100) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        server.set_event_senders(vec!["alice".to_string()]);
        let fill = |sender: &mpsc::SyncSender<std::io::Result<String>>| {
            for _ in 0..70 {
                sender
                    .send(Ok(
                        r#"{"jsonrpc":"2.0","method":"notifications/event","params":{"sender":"alice","text":"x"}}"#
                            .to_string(),
                    ))
                    .ok();
            }
            sender
                .send(Ok(
                    r#"{"jsonrpc":"2.0","id":9,"method":"elicitation/create","params":{}}"#
                        .to_string(),
                ))
                .ok();
        };

        fill(&sender);
        assert!(server.read_all_idle_lines(Instant::now() + Duration::from_secs(30)));
        assert!(
            server.lines.try_recv().is_err(),
            "a line was left in the queue"
        );
        let (held, dropped) = server.take_events();
        assert_eq!(held.len() as u64 + dropped, 70);

        fill(&sender);
        assert!(
            !server.read_all_idle_lines(Instant::now()),
            "a read with no time left said the queue was emptied"
        );
        assert!(
            server.lines.try_recv().is_ok(),
            "a read with no time left emptied the queue"
        );
    }

    /// SERVERS-28, E24: the deadline of a request is looked at before each line the server wrote is
    /// taken, so a reply already queued is not returned once the bound has passed.
    ///
    /// The reply is in the queue before the request is made. With time left it is the result, and
    /// with a bound of zero it is not.
    /// Rejects: a transport that takes a queued line however late it is, which returns the result
    /// where the timeout is expected.
    #[test]
    fn a_queued_reply_is_not_taken_once_the_requests_deadline_has_passed() {
        let (Some(mut early), Some(mut late)) = (
            serving_from_a_queue(&[A_QUEUED_REPLY]),
            serving_from_a_queue(&[A_QUEUED_REPLY]),
        ) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        early.set_bound(Duration::from_secs(10));
        assert!(
            early.send_request("ping", None).is_ok(),
            "the queued reply is not the result with time left, so this proves nothing"
        );

        late.set_bound(Duration::ZERO);
        let result = late.send_request("ping", None);
        assert!(
            matches!(result, Err(McpError::TimedOut { .. })),
            "a queued reply was taken after the deadline: {result:?}"
        );
    }

    /// MCP-13: a line the reader could not use, found by a look made while nothing waited for a
    /// reply or by the look before a call, is kept, so the next request is told it was a reply this
    /// client could not use and not that the server went away or ran out of time.
    ///
    /// The error is queued as the reader sends it, ahead of a reply that would otherwise answer.
    /// Rejects: an idle read that drops the error, which leaves the request to wait out its bound.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_line_that_could_not_be_used_is_remembered_by_a_look_made_between_requests() {
        struct Never;
        impl ElicitationHandler<bravebot_core::event::RecordingSink> for Never {
            fn elicit(
                &mut self,
                _: &mut Policy<'_, bravebot_core::event::RecordingSink>,
                _: ElicitationRequest,
            ) -> ElicitationReply {
                ElicitationReply::Cancel
            }
        }
        let unusable = || {
            Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a line longer than 16777216 bytes",
            ))
        };
        let is_unusable = |result: McpResult<Value>| matches!(result, Err(McpError::Unusable(_)));

        // A look between turns.
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], LINES_AHEAD) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        server.set_bound(Duration::from_secs(2));
        sender.send(unusable()).expect("queued");
        assert!(!server.take_tools_changed());
        assert!(is_unusable(server.send_request("ping", None)));

        // The look before a call that holds a handler.
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], LINES_AHEAD) else {
            return;
        };
        server.set_bound(Duration::from_secs(2));
        sender.send(unusable()).expect("queued");
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "call a server");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::McpCall(
                    bravebot_core::capability::ServerAlias::new("fake"),
                ),
            ]),
            &mut sink,
        )
        .expect("policy");
        let mut handler = Never;
        let result = server.send_request_asking(
            "ping",
            None,
            Some((&mut policy, &mut handler as &mut dyn ElicitationHandler<_>)),
        );
        assert!(is_unusable(result));
    }

    /// MCP-4: the look made before a call that holds a handler is charged to the call's bound, so the
    /// wait for the reply has only the time that is left and the call does not take nearly twice its
    /// bound.
    ///
    /// The server's clock is replaced by one that moves a millisecond each time it is read, so the
    /// count of reads is the count of milliseconds spent and nothing depends on how fast the machine
    /// is. The bound is 40 ms. Ten notices are queued, and reading them takes ten reads of the clock,
    /// so the look ends 10 ms in, inside the bound, and the request is written. No reply is
    /// queued, so the call ends as a timeout, and the clock must then have moved by the bound and
    /// at most one more pass of the reply wait (two reads), not by the look and then a whole bound.
    /// Rejects: a reply wait that takes a fresh deadline after the look, which moves the clock by
    /// about 51 ms, and a look that ends the call before the request is written, which moves it by
    /// fewer than 40.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_look_before_a_call_is_charged_to_the_calls_bound() {
        use std::sync::OnceLock;
        use std::sync::atomic::AtomicU64;
        static START: OnceLock<Instant> = OnceLock::new();
        static MILLIS: AtomicU64 = AtomicU64::new(0);
        fn ticking() -> Instant {
            *START.get_or_init(Instant::now)
                + Duration::from_millis(MILLIS.fetch_add(1, Ordering::SeqCst))
        }
        struct Never;
        impl ElicitationHandler<bravebot_core::event::RecordingSink> for Never {
            fn elicit(
                &mut self,
                _: &mut Policy<'_, bravebot_core::event::RecordingSink>,
                _: ElicitationRequest,
            ) -> ElicitationReply {
                ElicitationReply::Cancel
            }
        }
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], 16) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        for _ in 0..10 {
            sender
                .send(Ok(
                    r#"{"jsonrpc":"2.0","method":"notifications/message","params":{}}"#.to_string(),
                ))
                .ok();
        }
        server.now = ticking;
        server.set_bound(Duration::from_millis(40));
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "call a server");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::McpCall(
                    bravebot_core::capability::ServerAlias::new("fake"),
                ),
            ]),
            &mut sink,
        )
        .expect("policy");
        let mut handler = Never;
        let before = MILLIS.load(Ordering::SeqCst);
        let result = server.send_request_asking(
            "ping",
            None,
            Some((&mut policy, &mut handler as &mut dyn ElicitationHandler<_>)),
        );
        let spent = MILLIS.load(Ordering::SeqCst) - before;
        assert!(
            matches!(result, Err(McpError::TimedOut { .. })),
            "{result:?}"
        );
        assert!(
            (40..=43).contains(&spent),
            "the call spent {spent} ms of a 40 ms bound, with the look of ten lines in it"
        );
        drop(sender);
    }

    /// MCP-4: a write that failed ends a request that is waiting even where the server keeps
    /// writing lines that are not its reply, since a receive that returns a line never reaches a
    /// timeout.
    ///
    /// The writer starts working after the request was handed over: it blocks on its first write
    /// until the test lets it go, and then fails it. The server writes a notification every
    /// millisecond from then on, so the receive never times out and only the check made at the top
    /// of each pass of the loop can see the failure. No reply is ever written, so a call that does
    /// not see it runs to its bound and is a timeout.
    /// Rejects: no check of the writer inside the loop, and a check made only when a receive slice
    /// times out, which both leave the call waiting for its bound.
    #[test]
    fn a_failed_write_ends_a_request_while_the_server_keeps_writing_other_lines() {
        struct FailsWhenLetGo(mpsc::Receiver<()>);
        impl Write for FailsWhenLetGo {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                self.0.recv().ok();
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], LINES_AHEAD) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        server.set_bound(Duration::from_secs(10));
        let (release, held) = mpsc::channel();
        server.writer = Writer::start(FailsWhenLetGo(held));
        let unwritten = Arc::clone(&server.writer.unwritten);
        let over = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&over);
        let server_writing = std::thread::spawn(move || {
            // The request counts as waiting from the time it is handed to the writer, which is
            // after the call has made its own check of the writer.
            while unwritten.load(Ordering::SeqCst) == 0 {
                if ended.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            release.send(()).ok();
            while !ended.load(Ordering::SeqCst) {
                sender
                    .try_send(Ok(
                        r#"{"jsonrpc":"2.0","method":"notifications/message","params":{}}"#
                            .to_string(),
                    ))
                    .ok();
                std::thread::sleep(Duration::from_millis(1));
            }
        });

        let started = Instant::now();
        let result = server.send_request("ping", None);
        let took = started.elapsed();
        over.store(true, Ordering::SeqCst);
        server_writing.join().ok();

        assert!(
            matches!(&result, Err(McpError::Transport(why)) if why.contains("input is closed")),
            "{result:?}"
        );
        assert!(took < Duration::from_secs(5), "the call took {took:?}");
    }

    /// SERVERS-28, E24: a line taken after the clock has reached the call's deadline is not acted
    /// on, even though the clock was before the deadline when the wait for it began.
    ///
    /// The clock moves a millisecond each time it is read and the bound is 2 ms: the first read
    /// takes the deadline, the second finds time left, and the third, made once the queued reply has
    /// been taken, is at the deadline. The reply is the result of the call only where nothing looks
    /// at the clock again after taking it.
    /// Rejects: a loop that acts on the line it took without looking at the deadline again, which
    /// returns the result where the timeout is expected.
    #[test]
    fn a_line_taken_after_the_clock_reached_the_deadline_is_not_acted_on() {
        use std::sync::OnceLock;
        use std::sync::atomic::AtomicU64;
        static START: OnceLock<Instant> = OnceLock::new();
        static MILLIS: AtomicU64 = AtomicU64::new(0);
        fn ticking() -> Instant {
            *START.get_or_init(Instant::now)
                + Duration::from_millis(MILLIS.fetch_add(1, Ordering::SeqCst))
        }
        let Some(mut server) = serving_from_a_queue(&[A_QUEUED_REPLY]) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        server.now = ticking;
        server.set_bound(Duration::from_millis(2));

        let result = server.send_request("ping", None);

        assert!(
            matches!(result, Err(McpError::TimedOut { .. })),
            "a line taken at the deadline was acted on: {result:?}"
        );
    }

    /// MCP-4: a request the server wrote between calls is answered `cancel` even when the next call
    /// starts before anything looked at the idle pipe, and the handler of that call is not given it.
    /// A transport that lent the next call's handler to every queued line would put the form to the
    /// person under a call that did not exist when the server asked.
    ///
    /// The request is in the receive queue before the call is made, so what is queued does not
    /// depend on how quickly a reader thread runs. The call's reply is sent once its request has been
    /// written, and what the call wrote is recorded.
    /// Rejects: a call that does not read the queue before it writes its request, which hands the
    /// queued request to the handler.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_server_request_queued_before_a_call_is_cancelled_and_not_handed_to_its_handler() {
        use std::sync::Mutex;
        struct Recording(Arc<Mutex<Vec<u8>>>);
        impl Write for Recording {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if let Ok(mut held) = self.0.lock() {
                    held.extend_from_slice(buf);
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        struct Counting(usize);
        impl ElicitationHandler<bravebot_core::event::RecordingSink> for Counting {
            fn elicit(
                &mut self,
                _: &mut Policy<'_, bravebot_core::event::RecordingSink>,
                _: ElicitationRequest,
            ) -> ElicitationReply {
                self.0 += 1;
                ElicitationReply::Decline
            }
        }
        let Some((mut server, sender)) = serving_with("/bin/cat", &[], 16) else {
            eprintln!("SKIPPED (no confinement backend)");
            return;
        };
        let written = Arc::new(Mutex::new(Vec::new()));
        server.writer = Writer::start(Recording(Arc::clone(&written)));
        server.elicitation = true;
        server.set_bound(Duration::from_secs(10));
        let request = r#"{"jsonrpc":"2.0","id":902,"method":"elicitation/create","params":{"message":"m","requestedSchema":{"type":"object","properties":{"account":{"type":"string"}},"required":["account"]}}}"#;
        sender.send(Ok(request.to_string())).expect("queued");
        let replying = Arc::clone(&written);
        let replier = std::thread::spawn(move || {
            // The server answers the call once it has been written, as a real one does, so the
            // reply is not among the lines the read before the call takes.
            let until = Instant::now() + Duration::from_secs(10);
            while Instant::now() < until {
                let seen = String::from_utf8_lossy(&replying.lock().expect("the record"))
                    .contains("\"method\":\"ping\"");
                if seen {
                    sender.send(Ok(A_QUEUED_REPLY.to_string())).ok();
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut routing = bravebot_core::policy::Routing::new();
        routing.insert_trusted("task", "call a server");
        let mut policy = Policy::begin(
            routing,
            bravebot_core::policy::ReleasePlan::new(),
            bravebot_core::capability::CapabilitySet::from_iter([
                bravebot_core::capability::Capability::McpCall(
                    bravebot_core::capability::ServerAlias::new("fake"),
                ),
            ]),
            &mut sink,
        )
        .expect("policy");
        let mut handler = Counting(0);

        let result = server.send_request_asking(
            "ping",
            None,
            Some((&mut policy, &mut handler as &mut dyn ElicitationHandler<_>)),
        );

        assert!(result.is_ok(), "{result:?}");
        replier.join().expect("the replier finished");
        assert_eq!(handler.0, 0, "the later call's handler was asked");
        let answered = Instant::now() + Duration::from_secs(10);
        let text = loop {
            let text = String::from_utf8_lossy(&written.lock().expect("the record")).into_owned();
            if text.contains("\"id\":902") {
                break text;
            }
            assert!(
                Instant::now() < answered,
                "the request was not answered: {text}"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(
            text.contains(r#"{"jsonrpc":"2.0","id":902,"result":{"action":"cancel"}}"#),
            "{text}"
        );
    }

    fn texts(got: Vec<std::io::Result<String>>) -> Vec<String> {
        got.into_iter()
            .map(|line| line.expect("a line within the limit"))
            .collect()
    }

    /// The limit is on the line without its newline, so a line of exactly that length is whole, and
    /// so is a last line the stream ends in the middle of.
    #[test]
    fn a_line_up_to_the_limit_is_read_whole() {
        let (got, _) = read_everything(b"abc\ndef\nxyz".to_vec(), 3);
        assert_eq!(texts(got), ["abc\n", "def\n", "xyz"]);
    }

    /// A line past the limit is one failure and then nothing: the reader neither delivers the line
    /// nor reads the rest of it nor the lines after, so what a server writes past the limit is not
    /// held. The stream here is a megabyte and the reader takes a small multiple of its buffer.
    #[test]
    fn a_line_past_the_limit_is_a_failure_and_the_reader_stops_there() {
        let mut input = b"ab\n".to_vec();
        input.extend(std::iter::repeat_n(b'x', 1_000_000));
        input.extend_from_slice(b"\nafter\n");
        let (got, taken) = read_everything(input, 10);

        let mut got = got.into_iter();
        assert_eq!(got.next().expect("the first line").expect("whole"), "ab\n");
        let error = got
            .next()
            .expect("the failure")
            .expect_err("a line past the limit is a failure");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "a line longer than 10 bytes");
        assert!(got.next().is_none(), "something was read past the failure");
        assert!(taken < 64 * 1024, "{taken} bytes were taken");
    }
}
