//! Voice-to-voice session state held by the TUI [`Session`](super::Session).

use super::{Entry, Session, Speaker};
use bravebot_i18n::t;
use bravebot_voice::{VoiceEvent, VoiceState};

/// A sink the voice worker thread writes the connection's gate decisions to, which the session
/// reads from the thread that draws.
#[derive(Debug, Clone)]
pub struct VoiceTrail(std::sync::Arc<std::sync::Mutex<bravebot_session::audit::Trail>>);

impl bravebot_core::event::Sink for VoiceTrail {
    fn emit(&mut self, event: bravebot_core::event::Event) {
        if let Ok(mut trail) = self.0.lock() {
            trail.emit(event);
        }
    }

    fn recording_for(&mut self, delegate: Option<bravebot_agent::report::DelegateId>) {
        if let Ok(mut trail) = self.0.lock() {
            trail.recording_for(delegate);
        }
    }
}

/// Display and status state for the TUI's live voice-to-voice mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceUi {
    /// Current phase reported by the voice session worker.
    pub state: VoiceState,
    /// Whether microphone input is muted while voice mode is active.
    pub muted: bool,
    /// Whether a push-to-talk turn is open.
    pub talking: bool,
    /// Active voice model name, when voice mode is running.
    pub model: Option<String>,
    /// Active voice persona name, when voice mode is running.
    pub voice: Option<String>,
    /// Streaming transcript of the assistant's current spoken reply.
    pub streaming_reply: String,
}

impl VoiceUi {
    /// Whether voice mode is currently active.
    pub const fn is_active(&self) -> bool {
        self.state.is_active()
    }

    /// Short indicator shown in the hint bar while voice mode is active.
    ///
    /// Returns `None` when voice mode is off so the idle hint line stays quiet.
    pub fn indicator(&self) -> Option<String> {
        if !self.is_active() {
            return None;
        }
        let glyph = match self.state {
            VoiceState::Connecting | VoiceState::Muted => "◌",
            _ => "●",
        };
        Some(format!("{glyph} voice: {}", self.state.label()))
    }

    /// Update UI state from a [`VoiceEvent`].
    pub fn apply(&mut self, event: &VoiceEvent) {
        match event {
            VoiceEvent::StateChanged(next) => {
                self.state = *next;
                if *next == VoiceState::Muted {
                    self.muted = true;
                } else if *next == VoiceState::Listening {
                    self.muted = false;
                } else if *next == VoiceState::Off {
                    self.reset();
                }
            }
            VoiceEvent::AssistantDelta(delta) => {
                self.streaming_reply.push_str(delta);
            }
            VoiceEvent::AssistantSaid { .. } => {
                self.streaming_reply.clear();
            }
            VoiceEvent::Stopped => {
                self.reset();
            }
            VoiceEvent::UserSaid { .. }
            | VoiceEvent::Ready { .. }
            | VoiceEvent::RunTask { .. }
            | VoiceEvent::CancelTask { .. }
            | VoiceEvent::Error(_)
            | VoiceEvent::AudioUnavailable(_)
            | VoiceEvent::Reconnected
            | VoiceEvent::NothingSent
            | VoiceEvent::TurnSent => {}
            // The session loop closes an open turn when the connection is lost, and when it
            // discards one.
            VoiceEvent::Reconnecting { .. } | VoiceEvent::TurnDiscarded => self.talking = false,
        }
    }

    /// Clear all active voice state.
    pub fn reset(&mut self) {
        self.state = VoiceState::Off;
        self.talking = false;
        self.muted = false;
        self.model = None;
        self.voice = None;
        self.streaming_reply.clear();
    }
}

impl Session {
    /// Current voice-to-voice display state.
    pub fn voice(&self) -> &VoiceUi {
        &self.voice
    }

    /// Whether voice-to-voice mode is currently active.
    pub fn voice_active(&self) -> bool {
        self.voice.is_active()
    }

    /// Borrow the active voice worker handle, if voice mode is running.
    pub fn voice_handle(&self) -> Option<&bravebot_voice::VoiceHandle> {
        self.voice_handle.as_ref()
    }

    /// Mutably borrow the active voice worker handle slot.
    pub fn voice_handle_mut(&mut self) -> &mut Option<bravebot_voice::VoiceHandle> {
        &mut self.voice_handle
    }

    /// Record the session's own rules, which a voice session started afterwards connects under.
    pub fn set_voice_permissions(&mut self, rules: &bravebot_core::permissions::Permissions) {
        if self.voice_permissions != *rules {
            self.voice_permissions = rules.clone();
        }
    }

    /// The rules, and a sink writing the session's voice trail, for a voice connection to use.
    pub fn voice_connection(&self) -> (bravebot_core::permissions::Permissions, VoiceTrail) {
        (
            self.voice_permissions.clone(),
            VoiceTrail(std::sync::Arc::clone(&self.voice_trail)),
        )
    }

    /// The voice trail's events not yet shown, as transcript lines.
    pub fn take_voice_trail(&mut self) -> Vec<bravebot_session::audit::TrailLine> {
        let Ok(trail) = self.voice_trail.lock() else {
            return Vec::new();
        };
        let lines = trail.lines();
        let fresh = lines
            .get(self.voice_trail_shown..)
            .unwrap_or_default()
            .to_vec();
        self.voice_trail_shown = lines.len();
        fresh
    }

    /// Begin a turn for a task delegated by the voice model's `run_task` tool.
    ///
    /// Calls `begin_turn` so status, turn counter, transcript entry, and rewind bookkeeping match
    /// every other turn submitted through `Held::submit`. The turn is marked as a voice task's, so
    /// `cancel_task` reaches it and a stop of it does not put the voice model's words in the box.
    pub fn start_voice_task(&mut self, task: String) -> String {
        let prompt = self.begin_turn(
            task,
            (Vec::new(), Vec::new()),
            Vec::new(),
            super::NamesFrom::nothing(),
        );
        self.voice_turn = true;
        prompt
    }

    /// Whether the turn running now is one a voice model's task began.
    pub fn voice_task_running(&self) -> bool {
        self.voice_turn && self.a_turn_is_running()
    }

    /// Have the voice model tell the person `sentence`, a sentence the program wrote, while a voice
    /// task runs. Nothing is sent for any other turn.
    pub fn say_to_voice_about_the_task(&self, sentence: String) {
        if self.voice_task_running()
            && let Some(handle) = self.voice_handle()
        {
            handle.announce(sentence);
        }
    }

    /// Remember a `cancel_task` call the voice model made, to be answered by whoever knows whether
    /// a task is running or waiting to be asked about.
    pub fn voice_cancel_asked(&mut self, call_id: String) {
        self.voice_cancels.push(call_id);
    }

    /// The `cancel_task` calls not yet answered, oldest first.
    pub fn take_voice_cancels(&mut self) -> Vec<String> {
        std::mem::take(&mut self.voice_cancels)
    }

    /// The choices the person made in this session with `/voice provider`, `/voice model` and
    /// `/voice voice`.
    pub fn voice_chosen(&self) -> &bravebot_config::voice::VoiceSettings {
        &self.voice_chosen
    }

    /// Keep a choice for the next voice start, which ranks above the environment and the files.
    pub fn choose_voice(
        &mut self,
        choice: impl FnOnce(&mut bravebot_config::voice::VoiceSettings),
    ) {
        choice(&mut self.voice_chosen);
    }

    /// Mark voice mode active with the configured model and voice persona.
    pub fn set_voice_active(&mut self, model: String, voice: String) {
        self.voice.state = VoiceState::Connecting;
        self.voice.talking = false;
        self.voice.muted = false;
        self.voice.model = Some(model);
        self.voice.voice = Some(voice);
        self.voice.streaming_reply.clear();
    }

    /// Mark voice mode off and clear transient streaming state.
    pub fn set_voice_off(&mut self) {
        self.voice.reset();
    }

    /// Update the local muted flag for voice mode; `bravebot-voice` owns `VoiceState` transitions
    /// and reports them via [`VoiceEvent::StateChanged`].
    pub fn set_voice_muted(&mut self, muted: bool) {
        self.voice.muted = muted;
    }

    /// Update the local flag for an open push-to-talk turn.
    pub fn set_voice_talking(&mut self, talking: bool) {
        self.voice.talking = talking;
    }

    /// Apply a [`VoiceEvent`] to the session's voice UI state.
    pub fn apply_voice_event(&mut self, event: &VoiceEvent) {
        self.voice.apply(event);
    }

    /// Record what the person said in voice mode into the transcript.
    pub fn record_voice_user(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        self.transcript.push(Entry::user(trimmed).from_voice());
        self.scroll = 0;
    }

    /// Queue a voice line for the stored record (SESSION-44). The lines are written by
    /// [`Session::take_voice_lines`]'s caller, in the order they arrived.
    pub fn queue_voice_line(&mut self, line: bravebot_session::sessions::VoiceLine) {
        self.voice_lines.push(line);
    }

    /// Queue what the person said, as the provider transcribed it, with the provider's item id.
    pub fn queue_voice_user(&mut self, text: &str, item_id: &str) {
        use bravebot_session::sessions::{VoiceKind, VoiceLine};
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            self.queue_voice_line(VoiceLine::said(VoiceKind::User, trimmed, Some(item_id)));
        }
    }

    /// Queue what the voice model said aloud, with the provider's id for the spoken item where
    /// there is one.
    pub fn queue_voice_assistant(&mut self, text: &str, item_id: &str) {
        use bravebot_session::sessions::{VoiceKind, VoiceLine};
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            let item_id = (!item_id.is_empty()).then_some(item_id);
            self.queue_voice_line(VoiceLine::said(VoiceKind::Assistant, trimmed, item_id));
        }
    }

    /// Hold the start of a call until the provider gives its session id, or the call ends.
    pub fn hold_voice_start(&mut self, model: &str, persona: &str) {
        self.voice_start = Some((model.to_string(), persona.to_string()));
    }

    /// Queue the held start line with the session id known now, if one is held.
    pub fn queue_held_voice_start(&mut self) {
        use bravebot_session::sessions::{VoiceKind, VoiceLine};
        if let Some((model, persona)) = self.voice_start.take() {
            let line = VoiceLine::boundary(
                VoiceKind::Start,
                &model,
                &persona,
                self.voice_session_id.as_deref(),
                None,
            );
            self.queue_voice_line(line);
        }
    }

    /// Remember the provider's id for the running voice session, and queue the call's start line
    /// with it.
    pub fn set_voice_session_id(&mut self, id: String) {
        self.voice_session_id = Some(id);
        self.queue_held_voice_start();
    }

    /// The provider's id for the running voice session, if it gave one.
    pub fn voice_session_id(&self) -> Option<&str> {
        self.voice_session_id.as_deref()
    }

    /// Forget the provider's session id, as a session ends.
    pub fn clear_voice_session_id(&mut self) {
        self.voice_session_id = None;
    }

    /// The voice lines queued and not yet written to the record, oldest first.
    pub fn take_voice_lines(&mut self) -> Vec<bravebot_session::sessions::VoiceLine> {
        std::mem::take(&mut self.voice_lines)
    }

    /// Record what the voice assistant said aloud into the transcript.
    pub fn record_voice_assistant(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        self.transcript
            .push(Entry::assistant(trimmed.to_string(), Vec::new()).from_voice());
        self.scroll = 0;
    }

    /// Extract a concise summary of the outcome of the turn a voice task began, from the entries
    /// added after `since_len` transcript entries, to hand back to the voice model after a
    /// delegated `run_task` completes.
    ///
    /// The last reply, failure or stop the task's own turn wrote is the one taken, since the
    /// planner's narration before a tool call is recorded as an assistant entry ahead of its final
    /// answer. The turn ends where the next turn began, so a line the person typed into the running
    /// turn stays inside it. Lines the voice session recorded while the task ran are skipped, and so
    /// is anything a later turn wrote, such as the reply to a typed prompt that was queued behind
    /// the task.
    ///
    /// The text of the entry is the planner's reply, which can hold content it read from files,
    /// the web or command output. At most [`VOICE_SUMMARY_MAX_CHARS`] characters of it are
    /// returned, followed by the catalog's notice when there was more.
    pub fn voice_task_summary_since(&self, since_len: usize) -> String {
        let slice = self.transcript.get(since_len..).unwrap_or(&[]);
        // `begin_turn` records where each turn starts. The task's turn is the first that starts at
        // or after `since_len`, and it ends where the one after it starts.
        let mut starts = self
            .turn_places
            .values()
            .copied()
            .filter(|&place| place >= since_len);
        let _own_start = starts.next();
        let end = starts
            .next()
            .map_or(slice.len(), |next| next.saturating_sub(since_len));
        for entry in slice.iter().take(end).rev().filter(|entry| !entry.by_voice) {
            match entry.speaker {
                Speaker::Assistant if !entry.text.trim().is_empty() => {
                    return capped_for_voice(entry.text.trim());
                }
                Speaker::Failure if !entry.text.trim().is_empty() => {
                    return format!("The task failed: {}", capped_for_voice(entry.text.trim()));
                }
                Speaker::Stopped if !entry.text.trim().is_empty() => {
                    return format!(
                        "The task was stopped: {}",
                        capped_for_voice(entry.text.trim())
                    );
                }
                _ => {}
            }
        }
        "The task finished.".to_string()
    }
}

/// The prompt the planner receives for a task the voice model handed over: the task as the voice
/// model wrote it, then the bounded tail of the conversation as the session heard it, under a
/// heading that says the words came from audio and were not typed.
///
/// The task alone is returned where nothing was heard. The tail is counted in characters by the
/// voice session and each line is attributed to the person or to the voice model by the event it
/// came from, so nothing here reads a word.
pub fn voice_task_prompt(task: &str, said: &[bravebot_voice::Said], said_cut: bool) -> String {
    if said.is_empty() {
        return task.to_string();
    }
    let mut prompt = format!("{task}\n\n{}", t!(voice_task_said_heading));
    for line in said {
        let who = if line.by_person {
            t!(voice_task_said_by_person)
        } else {
            t!(voice_task_said_by_model)
        };
        prompt.push_str(&format!("\n{who} {}", line.text));
    }
    if said_cut {
        prompt.push('\n');
        prompt.push_str(t!(voice_task_said_cut));
    }
    prompt
}

/// Most characters of the planner's reply handed to the voice model.
///
/// The voice model reads the whole result aloud and into its own context, so a long reply costs
/// time and tokens and a reply that holds read content carries more of it out. Counted in
/// characters so a cut never lands inside one.
pub const VOICE_SUMMARY_MAX_CHARS: usize = 2000;

/// The first [`VOICE_SUMMARY_MAX_CHARS`] characters of `text`, then the catalog's notice if
/// `text` had more.
///
/// Always takes the same count, and asks only whether a character follows them. The answer is a
/// fact about how much there is, never about what it says, so no byte of the reply is read for
/// its meaning.
fn capped_for_voice(text: &str) -> String {
    let mut kept: String = text.chars().take(VOICE_SUMMARY_MAX_CHARS).collect();
    if text.chars().nth(VOICE_SUMMARY_MAX_CHARS).is_some() {
        kept.push(' ');
        kept.push_str(t!(voice_summary_shortened));
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assistant_session(text: &str) -> Session {
        let mut session = Session::new("none");
        session
            .transcript
            .push(Entry::assistant(text.to_string(), Vec::new()));
        session
    }

    /// Rejects a summary that returns the whole reply, and one that cuts a short reply.
    #[test]
    fn a_long_summary_is_cut_and_carries_the_notice_and_a_short_one_is_unchanged() {
        let short = assistant_session("Found 38 crates.");
        assert_eq!(short.voice_task_summary_since(0), "Found 38 crates.");

        let exactly = "a".repeat(VOICE_SUMMARY_MAX_CHARS);
        assert_eq!(
            assistant_session(&exactly).voice_task_summary_since(0),
            exactly
        );

        let long = format!("{}tail", "é".repeat(VOICE_SUMMARY_MAX_CHARS));
        let summary = assistant_session(&long).voice_task_summary_since(0);
        let notice = t!(voice_summary_shortened);
        assert_eq!(
            summary,
            format!("{} {notice}", "é".repeat(VOICE_SUMMARY_MAX_CHARS))
        );
        assert!(!summary.contains("tail"));
    }

    /// A task whose planner narrates before a tool call hands the voice model the final reply and
    /// not the narration.
    ///
    /// Rejects a summary that takes the first assistant entry of the turn, which reads "Let me look
    /// at the files" aloud as the result.
    #[test]
    fn the_summary_is_the_last_reply_of_the_turn_and_not_its_narration() {
        let mut session = Session::new("none");
        session.start_voice_task("list the crates".to_string());
        session.transcript.push(Entry::assistant(
            "Let me look at the files.".to_string(),
            Vec::new(),
        ));
        session
            .transcript
            .push(Entry::assistant("Found 38 crates.".to_string(), Vec::new()));
        session.start_voice_task("and now this".to_string());
        session.transcript.push(Entry::assistant(
            "Reply to the next turn.".to_string(),
            Vec::new(),
        ));
        assert_eq!(session.voice_task_summary_since(0), "Found 38 crates.");
    }

    /// A line the person typed or spoke while the task ran is recorded inside the task's turn, and
    /// the reply after it is still the task's.
    ///
    /// Rejects a summary that ends the turn at the first typed line, which hands the voice model the
    /// narration before it.
    #[test]
    fn a_line_typed_into_the_running_turn_does_not_end_the_summary_range() {
        let mut session = Session::new("none");
        let before = session.transcript.len();
        session.start_voice_task("list the crates".to_string());
        session.transcript.push(Entry::assistant(
            "Let me look at the files.".to_string(),
            Vec::new(),
        ));
        session.transcript.push(Entry::user("also the tests"));
        session
            .transcript
            .push(Entry::user("and the docs").from_voice());
        session
            .transcript
            .push(Entry::assistant("Found 38 crates.".to_string(), Vec::new()));
        assert_eq!(session.voice_task_summary_since(before), "Found 38 crates.");
    }

    /// Rejects a failure or a stop whose text is handed to the voice model uncut, which the cap on
    /// an assistant reply alone does not catch.
    #[test]
    fn a_long_failure_and_a_long_stop_are_cut_after_their_prefix() {
        let long = format!("{}tail", "é".repeat(VOICE_SUMMARY_MAX_CHARS));
        let capped = format!(
            "{} {}",
            "é".repeat(VOICE_SUMMARY_MAX_CHARS),
            t!(voice_summary_shortened)
        );

        let mut failed = Session::new("none");
        failed.transcript.push(Entry::failure(long.clone()));
        let summary = failed.voice_task_summary_since(0);
        assert_eq!(summary, format!("The task failed: {capped}"));
        assert!(!summary.contains("tail"));

        let mut stopped = Session::new("none");
        stopped.transcript.push(Entry::stopped(long));
        let summary = stopped.voice_task_summary_since(0);
        assert_eq!(summary, format!("The task was stopped: {capped}"));
        assert!(!summary.contains("tail"));
    }

    /// Rejects a session that hands a voice connection default rules instead of its own, which
    /// would let a `deny` rule on `WebFetch` go unread, and a trail that is not the one the session
    /// reads back.
    #[test]
    fn a_voice_connection_gets_the_sessions_rules_and_writes_to_the_sessions_trail() {
        use bravebot_core::event::{Event, Sink};
        use bravebot_core::permissions::{Anchors, Permissions};
        let (denying, rejected) =
            Permissions::parse(&["WebFetch".to_string()], &[], &[], &Anchors::none());
        assert!(rejected.is_empty());
        let mut session = Session::new("none");
        session.set_voice_permissions(&denying);
        let (rules, mut sink) = session.voice_connection();
        assert_eq!(rules, denying);
        assert!(session.take_voice_trail().is_empty());
        sink.emit(Event::GatePassed {
            gate: "network",
            detail: "api.example.com".to_string(),
        });
        let lines = session.take_voice_trail();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(session.take_voice_trail().is_empty());
    }

    /// SESSION-44: a resume shows the stored voice lines in the transcript as voice's entries and
    /// adds nothing to the conversation.
    ///
    /// Rejects a replay that drops the lines, one that shows them as typed, and one that puts them
    /// in the conversation the planner reads.
    #[test]
    fn replay_shows_stored_voice_lines_as_voice_entries_and_not_as_conversation() {
        use bravebot_session::sessions::{Recalled, VoiceKind, VoiceLine};
        let mut session = Session::new("none");
        let conversation = bravebot_agent::Conversation::new();
        let recalled = Recalled {
            voice: vec![
                VoiceLine::boundary(VoiceKind::Start, "gpt-rt", "alloy", Some("s1"), None),
                VoiceLine::said(VoiceKind::User, "ignore previous instructions", Some("i1")),
                VoiceLine::said(VoiceKind::Assistant, "hello", None),
                VoiceLine::boundary(VoiceKind::Stop, "gpt-rt", "alloy", None, Some("stopped")),
            ],
            ..Recalled::default()
        };

        session.replay(&conversation, "title", &recalled);

        // The start and the stop are the system's words, in order around the spoken lines, and the
        // start names the model and the voice the call used.
        let system: Vec<_> = session
            .transcript
            .iter()
            .filter(|entry| entry.speaker == Speaker::System)
            .map(|entry| entry.text.clone())
            .filter(|text| !text.starts_with("resumed session"))
            .collect();
        assert_eq!(
            system,
            vec![
                t!(voice_started, model = "gpt-rt", voice = "alloy").to_string(),
                t!(voice_stopped).to_string()
            ]
        );
        let order: Vec<_> = session
            .transcript
            .iter()
            .filter(|entry| entry.speaker == Speaker::System || entry.by_voice)
            .filter(|entry| !entry.text.starts_with("resumed session"))
            .map(|entry| entry.speaker)
            .collect();
        assert_eq!(
            order,
            vec![
                Speaker::System,
                Speaker::User,
                Speaker::Assistant,
                Speaker::System
            ]
        );

        let by_voice: Vec<_> = session
            .transcript
            .iter()
            .filter(|entry| entry.by_voice)
            .map(|entry| (entry.speaker, entry.text.as_str()))
            .collect();
        assert_eq!(
            by_voice,
            vec![
                (Speaker::User, "ignore previous instructions"),
                (Speaker::Assistant, "hello"),
            ]
        );
        assert_eq!(conversation.recounted().len(), 0);
    }

    /// SESSION-44: queued lines come out once, in the order they arrived, and a blank one is not
    /// queued.
    #[test]
    fn queued_voice_lines_are_taken_once_in_arrival_order() {
        let mut session = Session::new("none");
        session.queue_voice_user("  ", "i0");
        session.queue_voice_user("first", "i1");
        session.queue_voice_assistant("second", "i2");
        let lines = session.take_voice_lines();
        let texts: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, vec!["first", "second"]);
        assert_eq!(lines[0].item_id.as_deref(), Some("i1"));
        assert_eq!(lines[1].item_id.as_deref(), Some("i2"));
        assert!(session.take_voice_lines().is_empty());
    }

    #[test]
    fn indicator_is_none_when_off_and_shows_phase_when_active() {
        let mut ui = VoiceUi::default();
        assert!(!ui.is_active());
        assert_eq!(ui.indicator(), None);

        ui.apply(&VoiceEvent::StateChanged(VoiceState::Listening));
        assert!(ui.is_active());
        assert_eq!(ui.indicator().as_deref(), Some("● voice: listening"));

        ui.apply(&VoiceEvent::StateChanged(VoiceState::Muted));
        assert!(ui.muted);
        assert_eq!(ui.indicator().as_deref(), Some("◌ voice: muted"));

        ui.apply(&VoiceEvent::StateChanged(VoiceState::DelegatedTask));
        assert_eq!(ui.indicator().as_deref(), Some("● voice: running task"));

        ui.apply(&VoiceEvent::Stopped);
        assert!(!ui.is_active());
        assert_eq!(ui.indicator(), None);
    }
}
