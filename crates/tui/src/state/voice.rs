//! Voice-to-voice session state held by the TUI [`Session`](super::Session).

use super::{Entry, Session, Speaker};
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

    /// Update the local muted flag for voice mode.
    pub fn set_voice_muted(&mut self, muted: bool) {
        self.voice.muted = muted;
        if muted && self.voice.state == VoiceState::Listening {
            self.voice.state = VoiceState::Muted;
        } else if !muted && self.voice.state == VoiceState::Muted {
            self.voice.state = VoiceState::Listening;
        }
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
    pub fn voice_task_summary_since(&self, since_len: usize) -> String {
        let slice = self.transcript.get(since_len..).unwrap_or(&[]);
        for entry in slice.iter().rev() {
            match entry.speaker {
                Speaker::Assistant if !entry.text.trim().is_empty() => {
                    return entry.text.trim().to_string();
                }
                Speaker::Failure if !entry.text.trim().is_empty() => {
                    return format!("The task failed: {}", entry.text.trim());
                }
                Speaker::Stopped if !entry.text.trim().is_empty() => {
                    return format!("The task was stopped: {}", entry.text.trim());
                }
                _ => {}
            }
        }
        "The task finished.".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
