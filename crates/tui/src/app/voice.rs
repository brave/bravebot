//! Live voice-to-voice integration for the TUI event loop.
//!
//! Keeps voice session management separate from bravebot's turn/tool-calling logic:
//! - Spoken user and assistant transcripts are appended to the session transcript.
//! - When the voice model calls `run_task`, this module surfaces the task to `event_loop`, which
//!   runs it through bravebot's normal `Held::submit` turn loop (planner, policy, approvals, tools)
//!   and hands the resulting trusted summary back to the voice session to speak aloud.

use crate::command_table::{VOICE_MUTE, VOICE_OFF, VOICE_ON, VOICE_STATUS};
use crate::state::{Entry, Session};
use bravebot_config::Config;
use bravebot_voice::{VoiceEvent, VoiceHandle, resolve_voice_config};

/// A delegated task requested by the voice model for bravebot's planner to execute.
pub(super) struct DelegatedVoiceTask {
    pub(super) call_id: String,
    pub(super) task: String,
}

/// Handle `/voice [on | off | mute | status]`.
pub(super) fn handle_voice_command(
    session: &mut Session,
    config: &Config,
    voice: &mut Option<VoiceHandle>,
    argument: &str,
) {
    let word = argument.trim().to_ascii_lowercase();
    match word.as_str() {
        "" => toggle_voice(session, config, voice),
        VOICE_ON => {
            if voice.is_some() {
                session.transcript.push(Entry::system(
                    "Voice mode is already active (F8 to mute, F7 or /voice off to stop).",
                ));
            } else {
                start_voice(session, config, voice);
            }
        }
        VOICE_OFF => {
            if voice.is_some() {
                stop_voice(session, voice);
            } else {
                session
                    .transcript
                    .push(Entry::system("Voice mode is already off."));
            }
        }
        VOICE_MUTE => toggle_mute(session, voice),
        VOICE_STATUS => report_voice_status(session, voice.as_ref()),
        other => {
            session.transcript.push(Entry::system(format!(
                "Unknown /voice option `{other}`. Use: /voice [on | off | mute | status]"
            )));
        }
    }
}

/// Toggle voice mode on or off (`Alt-R` or bare `/voice`).
pub(super) fn toggle_voice(
    session: &mut Session,
    config: &Config,
    voice: &mut Option<VoiceHandle>,
) {
    if voice.is_some() {
        stop_voice(session, voice);
    } else {
        start_voice(session, config, voice);
    }
}

/// Toggle microphone mute while voice mode is active (`Alt-M` or `/voice mute`).
pub(super) fn toggle_mute(session: &mut Session, voice: &mut Option<VoiceHandle>) {
    let Some(handle) = voice.as_ref() else {
        session.transcript.push(Entry::system(
            "Voice mode is off. Run /voice or press F7 to start it.",
        ));
        return;
    };
    let next_muted = !session.voice().muted;
    handle.set_muted(next_muted);
    session.set_voice_muted(next_muted);
    let note = if next_muted {
        "Voice microphone muted (F8 to unmute)."
    } else {
        "Voice microphone unmuted."
    };
    session.transcript.push(Entry::system(note));
}

/// Start a live voice-to-voice session.
fn start_voice(session: &mut Session, config: &Config, voice: &mut Option<VoiceHandle>) {
    let voice_config = match resolve_voice_config(config) {
        Ok(cfg) => cfg,
        Err(err) => {
            session
                .transcript
                .push(Entry::failure(format!("Could not start voice mode: {err}")));
            return;
        }
    };

    match VoiceHandle::start_live(&voice_config) {
        Ok(handle) => {
            let model = handle.model().to_string();
            let persona = handle.voice().to_string();
            session.set_voice_active(model.clone(), persona.clone());
            *voice = Some(handle);
            session.transcript.push(Entry::system(format!(
                "Voice mode active ({model}, voice: {persona}). Speak naturally; F8 mutes, F7 or /voice off stops."
            )));
        }
        Err(err) => {
            session.set_voice_off();
            session
                .transcript
                .push(Entry::failure(format!("Could not start voice mode: {err}")));
        }
    }
}

/// Stop an active voice-to-voice session.
pub(super) fn stop_voice(session: &mut Session, voice: &mut Option<VoiceHandle>) {
    if let Some(mut handle) = voice.take() {
        handle.stop();
    }
    session.set_voice_off();
    session
        .transcript
        .push(Entry::system("Voice mode stopped."));
}

/// Print current voice mode status into the transcript.
fn report_voice_status(session: &mut Session, voice: Option<&VoiceHandle>) {
    let line = match voice {
        Some(handle) => format!(
            "Voice mode: {} (model: {}, voice: {}, muted: {})",
            session.voice().state.label(),
            handle.model(),
            handle.voice(),
            if session.voice().muted { "yes" } else { "no" },
        ),
        None => "Voice mode: off (run /voice or press F7 to start).".to_string(),
    };
    session.transcript.push(Entry::system(line));
}

/// Drain pending [`VoiceEvent`]s into `session`, setting `*needs_draw` if anything changed.
///
/// Returns a [`DelegatedVoiceTask`] if the voice model asked bravebot's planner to execute a task.
pub(super) fn drain_voice_events(
    session: &mut Session,
    voice: &mut Option<VoiceHandle>,
    needs_draw: &mut bool,
) -> Option<DelegatedVoiceTask> {
    let mut stopped = false;
    let mut delegated = None;

    if let Some(handle) = voice.as_ref() {
        while let Some(event) = handle.try_recv() {
            *needs_draw = true;
            session.apply_voice_event(&event);
            match event {
                VoiceEvent::UserSaid(text) => {
                    session.record_voice_user(&text);
                }
                VoiceEvent::AssistantSaid(text) => {
                    session.record_voice_assistant(&text);
                }
                VoiceEvent::RunTask { call_id, task } => {
                    delegated = Some(DelegatedVoiceTask { call_id, task });
                    // Process the task before draining further events so ordering stays linear.
                    break;
                }
                VoiceEvent::Error(message) => {
                    session
                        .transcript
                        .push(Entry::failure(format!("Voice error: {message}")));
                }
                VoiceEvent::Stopped => {
                    stopped = true;
                    break;
                }
                VoiceEvent::StateChanged(_) | VoiceEvent::AssistantDelta(_) => {}
            }
        }
    }

    if stopped {
        *voice = None;
        session.set_voice_off();
    }

    delegated
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Action, handle_key, handle_key_while_working};
    use crate::state::Speaker;
    use bravebot_voice::{
        ClientCommand, NullAudio, ProviderEvent, VoiceError, VoiceProvider, VoiceState,
    };
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    struct ScriptedProvider {
        events: VecDeque<ProviderEvent>,
    }

    impl VoiceProvider for ScriptedProvider {
        fn send(&mut self, _cmd: ClientCommand) -> Result<(), VoiceError> {
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
            Ok(self.events.pop_front())
        }

        fn close(&mut self) {}
    }

    fn test_session() -> Session {
        Session::new("test")
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let area = buf.area;
        let mut out = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn f7_and_f8_toggle_voice_and_mute_idle_and_while_working() {
        let mut session = test_session();
        let f7 = KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE);
        let f8 = KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE);

        assert_eq!(handle_key(&mut session, f7), Action::ToggleVoice);
        assert_eq!(handle_key(&mut session, f8), Action::ToggleVoiceMute);
        assert_eq!(
            handle_key_while_working(&mut session, f7),
            Action::ToggleVoice
        );
        assert_eq!(
            handle_key_while_working(&mut session, f8),
            Action::ToggleVoiceMute
        );
    }

    #[test]
    fn voice_slash_command_dispatches_with_arguments() {
        let mut session = test_session();
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);

        for (line, expected) in [
            ("/voice", ""),
            ("/voice on", "on"),
            ("/voice status", "status"),
        ] {
            for ch in line.chars() {
                handle_key(
                    &mut session,
                    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
                );
            }
            assert_eq!(
                handle_key(&mut session, enter),
                Action::Voice(expected.to_string())
            );
        }
    }

    #[test]
    fn voice_events_populate_transcript_and_surface_delegated_task() {
        let mut session = test_session();
        session.set_voice_active("gpt-realtime".to_string(), "alloy".to_string());

        let provider = ScriptedProvider {
            events: VecDeque::from([
                ProviderEvent::SessionReady {
                    session_id: "s1".to_string(),
                },
                ProviderEvent::UserTranscript {
                    item_id: "u1".to_string(),
                    text: "summarize Cargo.toml".to_string(),
                },
                ProviderEvent::AssistantTextDone {
                    response_id: "r1".to_string(),
                    text: "Sure, I will have bravebot inspect Cargo.toml.".to_string(),
                },
                ProviderEvent::TaskRequested {
                    call_id: "call_9".to_string(),
                    task: "read and summarize Cargo.toml".to_string(),
                },
            ]),
        };
        let mut voice = Some(VoiceHandle::start_with(
            Box::new(provider),
            Box::new(NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        ));

        let mut needs_draw = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut delegated = None;
        while Instant::now() < deadline && delegated.is_none() {
            delegated = drain_voice_events(&mut session, &mut voice, &mut needs_draw);
            if delegated.is_none() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        let delegated = delegated.expect("expected delegated task from voice provider");
        assert_eq!(delegated.call_id, "call_9");
        assert_eq!(delegated.task, "read and summarize Cargo.toml");
        assert!(needs_draw);
        assert_eq!(session.voice().state, VoiceState::DelegatedTask);

        assert!(
            session
                .transcript
                .iter()
                .any(|e| e.speaker == Speaker::User && e.text == "summarize Cargo.toml")
        );
        assert!(session.transcript.iter().any(|e| {
            e.speaker == Speaker::Assistant
                && e.text == "Sure, I will have bravebot inspect Cargo.toml."
        }));

        // Verify summary extraction only reads entries after `before`.
        let before = session.transcript.len();
        session.transcript.push(Entry::assistant(
            "Workspace has 39 crates.".to_string(),
            Vec::new(),
        ));
        assert_eq!(
            session.voice_task_summary_since(before),
            "Workspace has 39 crates."
        );

        stop_voice(&mut session, &mut voice);
        assert!(voice.is_none());
        assert!(!session.voice_active());
    }

    #[test]
    fn hint_bar_draws_voice_indicator_only_when_active() {
        let mut session = test_session();
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();

        terminal
            .draw(|frame| {
                crate::render::draw(frame, &session);
            })
            .unwrap();
        assert!(!buffer_text(&terminal).contains("voice:"));

        session.set_voice_active("gpt-realtime".to_string(), "alloy".to_string());
        session.apply_voice_event(&VoiceEvent::StateChanged(VoiceState::Listening));
        terminal
            .draw(|frame| {
                crate::render::draw(frame, &session);
            })
            .unwrap();
        assert!(buffer_text(&terminal).contains("● voice: listening"));

        session.set_voice_off();
        terminal
            .draw(|frame| {
                crate::render::draw(frame, &session);
            })
            .unwrap();
        assert!(!buffer_text(&terminal).contains("voice:"));
    }
}
