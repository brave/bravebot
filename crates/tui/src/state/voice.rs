//! Voice-to-voice session state held by the TUI [`Session`](super::Session).

use super::{Entry, Session, Speaker};
use bravebot_i18n::t;
use bravebot_voice::{VoiceEvent, VoiceState};

/// Display and status state for the TUI's live voice-to-voice mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceUi {
    /// Current phase reported by the voice session worker.
    pub state: VoiceState,
    /// Whether microphone input is muted while voice mode is active.
    pub muted: bool,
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
            VoiceEvent::AssistantSaid(_) => {
                self.streaming_reply.clear();
            }
            VoiceEvent::Stopped => {
                self.reset();
            }
            VoiceEvent::UserSaid(_) | VoiceEvent::RunTask { .. } | VoiceEvent::Error(_) => {}
        }
    }

    /// Clear all active voice state.
    pub fn reset(&mut self) {
        self.state = VoiceState::Off;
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

    /// Begin a turn for a task delegated by the voice model's `run_task` tool.
    ///
    /// Calls `begin_turn` so status, turn counter, transcript entry, and rewind bookkeeping match
    /// every other turn submitted through `Held::submit`.
    pub fn start_voice_task(&mut self, task: String) -> String {
        self.begin_turn(
            task,
            (Vec::new(), Vec::new()),
            Vec::new(),
            super::NamesFrom::nothing(),
        )
    }

    /// Mark voice mode active with the configured model and voice persona.
    pub fn set_voice_active(&mut self, model: String, voice: String) {
        self.voice.state = VoiceState::Connecting;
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
        self.transcript.push(Entry::user(trimmed));
        self.scroll = 0;
    }

    /// Record what the voice assistant said aloud into the transcript.
    pub fn record_voice_assistant(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        self.transcript
            .push(Entry::assistant(trimmed.to_string(), Vec::new()));
        self.scroll = 0;
    }

    /// Extract a concise summary of the latest turn outcome added after `since_len` transcript
    /// entries, to hand back to the voice model after a delegated `run_task` completes.
    ///
    /// The text of the entry is the planner's reply, which can hold content it read from files,
    /// the web or command output. At most [`VOICE_SUMMARY_MAX_CHARS`] characters of it are
    /// returned, followed by the catalog's notice when there was more.
    pub fn voice_task_summary_since(&self, since_len: usize) -> String {
        let slice = self.transcript.get(since_len..).unwrap_or(&[]);
        for entry in slice.iter().rev() {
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
