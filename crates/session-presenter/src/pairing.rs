// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pairing screen: what it shows and what a tap on it does, from the few facts the platform
//! knows. The platform holds the text field's value, asks for its permission and does the pairing;
//! which words to say, whether Pair is offered, whether a pairing already kept is to be replaced
//! only after the person agrees, and what each way a pairing ends says, are decided here, so the
//! iPhone app does not write them again.

use crate::screens::PairingNote;

/// How a pairing ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Paired,
    Refused,
    KeyDiffers,
    NoSecureLock,
    InvitationUnreadable,
    NoRoute,
    /// The computer refused, reset or closed the connection before the handshake.
    NotAccepted,
    /// A phone that holds a pairing found its computer ended the connection before the handshake.
    /// That is also how a computer restarted with a new key, or one that no longer holds this
    /// phone, answers, so the words name those causes as well as the steps for a computer that is off.
    ClosedBeforeHandshake,
    LocalNetworkDenied,
    KeyUnavailable,
    Failed,
}

/// Where the pairing is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// Nothing is under way.
    Idle,
    /// The phone holds a pairing, and the person has been asked whether to replace it.
    Confirming,
    /// A pairing is under way, with the code to type on the host once the phone has it.
    Pairing { code: Option<String> },
    /// The last pairing ended like this.
    Ended { ending: Ending },
}

/// What the platform knows about the pairing screen.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact the platform reports about the screen"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// Whether anything but blanks is typed in the field.
    pub typed: bool,
    /// Whether what is typed reads as an invitation.
    pub readable: bool,
    pub progress: Progress,
    /// Whether the phone has a secure lock screen.
    pub secure_lock: bool,
    /// Whether the phone holds a pairing.
    pub paired: bool,
}

/// How strongly a line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

/// A line the screen says, by its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub note: PairingNote,
    pub tone: Tone,
}

/// The question the screen asks before it replaces a pairing the phone holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    pub ask: PairingNote,
    pub confirm: PairingNote,
    pub cancel: PairingNote,
}

/// What to draw.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the screen that the platform draws"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The line under the buttons, none where there is nothing to say.
    pub line: Option<Line>,
    /// Whether the host the invitation names is shown: its address and the start of its key hash.
    pub host: bool,
    /// Whether Pair is pressable.
    pub can_pair: bool,
    /// Whether the screen says it waits for the code to be typed on the host.
    pub waiting: bool,
    /// The code to type on the host.
    pub code: Option<String>,
    /// The question about replacing the pairing, in place of the Pair button's answer.
    pub question: Option<Question>,
    /// Whether the phone's link to the host it holds is shown.
    pub connected: bool,
    /// Whether the screen offers to open the phone's settings, which is where the line it says
    /// is put right: the secure lock screen and the local network permission.
    pub settings: bool,
}

/// What a tap on Pair, or on an answer to the question, does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing: a pairing is under way, or nothing was asked.
    Nothing,
    /// Ask whether to replace the pairing the phone holds.
    Ask,
    /// Start the pairing.
    Start,
    /// End at once, with this, and start nothing.
    End(Ending),
}

fn ending_note(ending: Ending) -> PairingNote {
    match ending {
        Ending::Paired => PairingNote::Paired,
        Ending::Refused => PairingNote::Refused,
        Ending::KeyDiffers => PairingNote::KeyDiffers,
        Ending::NoSecureLock => PairingNote::NoSecureLock,
        Ending::InvitationUnreadable => PairingNote::InvitationUnreadable,
        Ending::NoRoute => PairingNote::NoRoute,
        Ending::NotAccepted => PairingNote::NotAccepted,
        Ending::ClosedBeforeHandshake => PairingNote::ClosedBeforeHandshake,
        Ending::LocalNetworkDenied => PairingNote::LocalNetworkDenied,
        Ending::KeyUnavailable => PairingNote::KeyUnavailable,
        Ending::Failed => PairingNote::Failed,
    }
}

/// The screen for `input`. A phone with no secure lock screen is told so and cannot pair, whether
/// or not it holds a pairing, and shows no link to the host it holds. A pairing under way, or a
/// question waiting for its answer, cannot be started again.
pub fn screen(input: &Input) -> Screen {
    let pairing = matches!(input.progress, Progress::Pairing { .. });
    let confirming = matches!(input.progress, Progress::Confirming) && input.secure_lock;
    let line = if !input.secure_lock {
        Some(Line {
            note: PairingNote::NoSecureLock,
            tone: Tone::Bad,
        })
    } else if let Progress::Ended { ending } = input.progress {
        Some(Line {
            note: ending_note(ending),
            tone: if ending == Ending::Paired {
                Tone::Good
            } else {
                Tone::Bad
            },
        })
    } else if input.typed && !input.readable && !pairing && !confirming {
        Some(Line {
            note: PairingNote::InvitationUnreadable,
            tone: Tone::Bad,
        })
    } else {
        None
    };
    Screen {
        line,
        host: input.typed && input.readable,
        can_pair: input.typed && input.readable && !pairing && !confirming && input.secure_lock,
        waiting: pairing,
        code: match &input.progress {
            Progress::Pairing { code } => code.clone(),
            _ => None,
        },
        question: confirming.then_some(Question {
            ask: PairingNote::ReplaceQuestion,
            confirm: PairingNote::ReplaceConfirm,
            cancel: PairingNote::ReplaceCancel,
        }),
        connected: input.paired && input.secure_lock,
        settings: matches!(
            line,
            Some(Line {
                note: PairingNote::NoSecureLock | PairingNote::LocalNetworkDenied,
                ..
            })
        ),
    }
}

/// What a tap on Pair does. Nothing is started while a pairing is under way or a question waits.
/// No secure lock screen, or an invitation that does not read, ends it at once. A phone that holds
/// a pairing asks first, since a new pairing replaces the old one and drops the sends kept for its
/// host.
pub fn tap_pair(input: &Input) -> Step {
    if matches!(
        input.progress,
        Progress::Pairing { .. } | Progress::Confirming
    ) {
        return Step::Nothing;
    }
    if !input.secure_lock {
        return Step::End(Ending::NoSecureLock);
    }
    if !(input.typed && input.readable) {
        return Step::End(Ending::InvitationUnreadable);
    }
    if input.paired { Step::Ask } else { Step::Start }
}

/// What the person's yes to the question does: start the pairing, or end it where the phone lost
/// its secure lock screen meanwhile.
pub fn confirm_replace(input: &Input) -> Step {
    if !matches!(input.progress, Progress::Confirming) {
        return Step::Nothing;
    }
    if !input.secure_lock {
        return Step::End(Ending::NoSecureLock);
    }
    Step::Start
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(progress: Progress) -> Input {
        Input {
            typed: true,
            readable: true,
            progress,
            secure_lock: true,
            paired: false,
        }
    }

    fn note(screen: &Screen) -> Option<(PairingNote, Tone)> {
        screen.line.map(|line| (line.note, line.tone))
    }

    /// An empty field has no host to show and nothing to pair with, so the screen draws neither and says nothing.
    #[test]
    fn an_empty_field_shows_no_host_and_offers_nothing() {
        let screen = screen(&Input {
            typed: false,
            readable: false,
            ..input(Progress::Idle)
        });
        assert!(!screen.host && !screen.can_pair && screen.line.is_none());
    }

    /// The person checks the host address and key hash start before pairing, so a readable invitation shows them and offers the pair button.
    #[test]
    fn a_readable_invitation_shows_the_host_and_offers_pair() {
        let screen = screen(&input(Progress::Idle));
        assert!(screen.host && screen.can_pair && screen.line.is_none());
    }

    /// Text that does not read as an invitation must say so and must not offer to pair, or the person would tap and get a failure with no reason.
    #[test]
    fn text_that_is_not_an_invitation_is_said_and_cannot_be_paired() {
        let screen = screen(&Input {
            readable: false,
            ..input(Progress::Idle)
        });
        assert_eq!(
            note(&screen),
            Some((PairingNote::InvitationUnreadable, Tone::Bad))
        );
        assert!(!screen.host && !screen.can_pair);
    }

    /// A phone with no secure lock screen must not pair or show a kept link as usable, because the pairing key needs the lock.
    #[test]
    fn no_secure_lock_stops_pairing_and_hides_a_kept_link() {
        let screen = screen(&Input {
            secure_lock: false,
            paired: true,
            ..input(Progress::Idle)
        });
        assert_eq!(note(&screen), Some((PairingNote::NoSecureLock, Tone::Bad)));
        assert!(!screen.can_pair && !screen.connected);
    }

    /// While a pairing runs, the person needs the code the host shows, and a second tap must not start a second pairing.
    #[test]
    fn a_pairing_under_way_shows_its_code_and_cannot_be_started_again() {
        let waiting = screen(&input(Progress::Pairing { code: None }));
        assert!(waiting.waiting && waiting.code.is_none() && !waiting.can_pair);
        let shown = screen(&input(Progress::Pairing {
            code: Some("123456".into()),
        }));
        assert_eq!(shown.code.as_deref(), Some("123456"));
        assert!(!shown.can_pair);
    }

    /// Each way a pairing ends is said in its own words, and only a pairing that worked is drawn as good, so a failure is never shown as a success.
    #[test]
    fn each_ending_is_its_own_words_in_the_tone_that_says_whether_it_worked() {
        let endings = [
            (Ending::Paired, PairingNote::Paired, Tone::Good),
            (Ending::Refused, PairingNote::Refused, Tone::Bad),
            (Ending::KeyDiffers, PairingNote::KeyDiffers, Tone::Bad),
            (Ending::NoSecureLock, PairingNote::NoSecureLock, Tone::Bad),
            (
                Ending::InvitationUnreadable,
                PairingNote::InvitationUnreadable,
                Tone::Bad,
            ),
            (Ending::NoRoute, PairingNote::NoRoute, Tone::Bad),
            (Ending::NotAccepted, PairingNote::NotAccepted, Tone::Bad),
            (
                Ending::ClosedBeforeHandshake,
                PairingNote::ClosedBeforeHandshake,
                Tone::Bad,
            ),
            (
                Ending::LocalNetworkDenied,
                PairingNote::LocalNetworkDenied,
                Tone::Bad,
            ),
            (
                Ending::KeyUnavailable,
                PairingNote::KeyUnavailable,
                Tone::Bad,
            ),
            (Ending::Failed, PairingNote::Failed, Tone::Bad),
        ];
        for (ending, expected, tone) in endings {
            let screen = screen(&input(Progress::Ended { ending }));
            assert_eq!(note(&screen), Some((expected, tone)), "{ending:?}");
        }
    }

    /// The phone's settings are where a missing lock screen and a denied local network permission
    /// are put right, so the screen offers them for those two lines and for no other, which a
    /// person could not fix there.
    #[test]
    fn the_settings_are_offered_for_the_lines_they_put_right_and_no_other() {
        for ending in [
            Ending::Paired,
            Ending::Refused,
            Ending::KeyDiffers,
            Ending::InvitationUnreadable,
            Ending::NoRoute,
            Ending::NotAccepted,
            Ending::ClosedBeforeHandshake,
            Ending::KeyUnavailable,
            Ending::Failed,
        ] {
            assert!(
                !screen(&input(Progress::Ended { ending })).settings,
                "{ending:?}"
            );
        }
        for ending in [Ending::NoSecureLock, Ending::LocalNetworkDenied] {
            assert!(
                screen(&input(Progress::Ended { ending })).settings,
                "{ending:?}"
            );
        }
        let no_lock = screen(&Input {
            secure_lock: false,
            ..input(Progress::Idle)
        });
        assert!(no_lock.settings, "a phone with no secure lock screen");
        assert!(!screen(&input(Progress::Idle)).settings);
    }

    /// A kept pairing is shown as a link only where the phone holds one, so the person is not told they are connected when they are not.
    #[test]
    fn a_pairing_the_phone_holds_shows_its_link() {
        assert!(
            screen(&Input {
                paired: true,
                ..input(Progress::Idle)
            })
            .connected
        );
        assert!(!screen(&input(Progress::Idle)).connected);
    }

    /// A tap pairs at once only where the phone holds no pairing: where it holds one, the person
    /// is asked first, and nothing is started until they say yes.
    #[test]
    fn a_tap_replaces_a_pairing_only_after_the_person_agrees() {
        assert_eq!(tap_pair(&input(Progress::Idle)), Step::Start);
        let held = Input {
            paired: true,
            ..input(Progress::Idle)
        };
        assert_eq!(tap_pair(&held), Step::Ask);
        let asking = Input {
            progress: Progress::Confirming,
            ..held.clone()
        };
        let screen = screen(&asking);
        let asked = screen
            .question
            .map(|question| (question.ask, question.confirm, question.cancel));
        assert_eq!(
            asked,
            Some((
                PairingNote::ReplaceQuestion,
                PairingNote::ReplaceConfirm,
                PairingNote::ReplaceCancel
            ))
        );
        assert!(!screen.can_pair);
        // A second tap while the question waits starts nothing, and the yes starts the pairing.
        assert_eq!(tap_pair(&asking), Step::Nothing);
        assert_eq!(confirm_replace(&asking), Step::Start);
    }

    /// A yes that arrives with no question showing, for example one left over from a dismissed question, must not replace the held pairing.
    #[test]
    fn a_yes_with_no_question_waiting_starts_nothing() {
        for progress in [
            Progress::Idle,
            Progress::Pairing { code: None },
            Progress::Ended {
                ending: Ending::Failed,
            },
        ] {
            assert_eq!(confirm_replace(&input(progress)), Step::Nothing);
        }
    }

    /// A tap that cannot pair ends at once with its reason, even where a pairing is held, so the person is not asked to replace a pairing for a pairing that could not start.
    #[test]
    fn a_tap_with_no_secure_lock_or_no_invitation_ends_at_once() {
        assert_eq!(
            tap_pair(&Input {
                secure_lock: false,
                paired: true,
                ..input(Progress::Idle)
            }),
            Step::End(Ending::NoSecureLock)
        );
        assert_eq!(
            tap_pair(&Input {
                readable: false,
                paired: true,
                ..input(Progress::Idle)
            }),
            Step::End(Ending::InvitationUnreadable)
        );
        let asking = Input {
            secure_lock: false,
            paired: true,
            ..input(Progress::Confirming)
        };
        assert_eq!(confirm_replace(&asking), Step::End(Ending::NoSecureLock));
        assert!(screen(&asking).question.is_none());
    }

    /// A second tap while a pairing runs must not start another connection to the host.
    #[test]
    fn a_tap_while_pairing_starts_nothing() {
        assert_eq!(
            tap_pair(&input(Progress::Pairing { code: None })),
            Step::Nothing
        );
    }
}
