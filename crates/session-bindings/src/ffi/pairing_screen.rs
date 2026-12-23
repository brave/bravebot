// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pairing screen as the platform sees it, converted from the presenter's own: what the
//! platform knows goes in, and what to draw and what a tap does comes out, with nothing decided
//! here.

use bravebot_session_presenter::{pairing, screens};

use super::PairingNote;

/// How a pairing ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PairingEnding {
    Paired,
    Refused,
    KeyDiffers,
    NoSecureLock,
    InvitationUnreadable,
    NoRoute,
    NotAccepted,
    ClosedBeforeHandshake,
    LocalNetworkDenied,
    KeyUnavailable,
    Failed,
}

/// Where the pairing is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PairingProgress {
    Idle,
    Confirming,
    Pairing { code: Option<String> },
    Ended { ending: PairingEnding },
}

/// What the platform knows about the pairing screen.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact the platform reports about the screen"
)]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingInput {
    pub typed: bool,
    pub readable: bool,
    pub progress: PairingProgress,
    pub secure_lock: bool,
    pub paired: bool,
}

/// How strongly a line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PairingTone {
    Plain,
    Good,
    Bad,
}

/// A line the screen says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PairingLine {
    pub note: PairingNote,
    pub tone: PairingTone,
}

/// The question asked before a pairing the phone holds is replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PairingQuestion {
    pub ask: PairingNote,
    pub confirm: PairingNote,
    pub cancel: PairingNote,
}

/// What to draw.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the screen that the platform draws"
)]
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingScreen {
    pub line: Option<PairingLine>,
    pub host: bool,
    pub can_pair: bool,
    pub waiting: bool,
    pub code: Option<String>,
    pub question: Option<PairingQuestion>,
    pub connected: bool,
    pub settings: bool,
}

/// What a tap does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PairingStep {
    Nothing,
    Ask,
    Start,
    End { ending: PairingEnding },
}

/// The presenter's note as the platform names it, variant for variant (the other way is in
/// `messages`), so a variant either side adds without the other does not compile.
impl From<screens::PairingNote> for PairingNote {
    fn from(note: screens::PairingNote) -> Self {
        match note {
            screens::PairingNote::InvitationLabel => Self::InvitationLabel,
            screens::PairingNote::InvitationHint => Self::InvitationHint,
            screens::PairingNote::InvitationUnreadable => Self::InvitationUnreadable,
            screens::PairingNote::HostAddress => Self::HostAddress,
            screens::PairingNote::HostKey => Self::HostKey,
            screens::PairingNote::Pair => Self::Pair,
            screens::PairingNote::CodeInstruction => Self::CodeInstruction,
            screens::PairingNote::Waiting => Self::Waiting,
            screens::PairingNote::Paired => Self::Paired,
            screens::PairingNote::Refused => Self::Refused,
            screens::PairingNote::KeyDiffers => Self::KeyDiffers,
            screens::PairingNote::NoSecureLock => Self::NoSecureLock,
            screens::PairingNote::NoRoute => Self::NoRoute,
            screens::PairingNote::NotAccepted => Self::NotAccepted,
            screens::PairingNote::ClosedBeforeHandshake => Self::ClosedBeforeHandshake,
            screens::PairingNote::WorkspaceLabel => Self::WorkspaceLabel,
            screens::PairingNote::WorkspaceHint => Self::WorkspaceHint,
            screens::PairingNote::LocalNetworkDenied => Self::LocalNetworkDenied,
            screens::PairingNote::KeyUnavailable => Self::KeyUnavailable,
            screens::PairingNote::Failed => Self::Failed,
            screens::PairingNote::ReplaceQuestion => Self::ReplaceQuestion,
            screens::PairingNote::ReplaceConfirm => Self::ReplaceConfirm,
            screens::PairingNote::ReplaceCancel => Self::ReplaceCancel,
        }
    }
}

macro_rules! both_ways {
    ($ours:ident <=> $theirs:path { $($variant:ident),* $(,)? }) => {
        impl From<$ours> for $theirs {
            fn from(value: $ours) -> Self {
                match value { $($ours::$variant => <$theirs>::$variant),* }
            }
        }
        impl From<$theirs> for $ours {
            fn from(value: $theirs) -> Self {
                match value { $(<$theirs>::$variant => $ours::$variant),* }
            }
        }
    };
}

both_ways!(PairingEnding <=> pairing::Ending {
    Paired, Refused, KeyDiffers, NoSecureLock, InvitationUnreadable, NoRoute,
    NotAccepted, ClosedBeforeHandshake, LocalNetworkDenied, KeyUnavailable, Failed
});

impl From<PairingProgress> for pairing::Progress {
    fn from(progress: PairingProgress) -> Self {
        match progress {
            PairingProgress::Idle => Self::Idle,
            PairingProgress::Confirming => Self::Confirming,
            PairingProgress::Pairing { code } => Self::Pairing { code },
            PairingProgress::Ended { ending } => Self::Ended {
                ending: ending.into(),
            },
        }
    }
}

impl From<PairingInput> for pairing::Input {
    fn from(input: PairingInput) -> Self {
        Self {
            typed: input.typed,
            readable: input.readable,
            progress: input.progress.into(),
            secure_lock: input.secure_lock,
            paired: input.paired,
        }
    }
}

impl From<pairing::Tone> for PairingTone {
    fn from(tone: pairing::Tone) -> Self {
        match tone {
            pairing::Tone::Plain => Self::Plain,
            pairing::Tone::Good => Self::Good,
            pairing::Tone::Bad => Self::Bad,
        }
    }
}

impl From<pairing::Screen> for PairingScreen {
    fn from(screen: pairing::Screen) -> Self {
        Self {
            line: screen.line.map(|line| PairingLine {
                note: line.note.into(),
                tone: line.tone.into(),
            }),
            host: screen.host,
            can_pair: screen.can_pair,
            waiting: screen.waiting,
            code: screen.code,
            question: screen.question.map(|question| PairingQuestion {
                ask: question.ask.into(),
                confirm: question.confirm.into(),
                cancel: question.cancel.into(),
            }),
            connected: screen.connected,
            settings: screen.settings,
        }
    }
}

impl From<pairing::Step> for PairingStep {
    fn from(step: pairing::Step) -> Self {
        match step {
            pairing::Step::Nothing => Self::Nothing,
            pairing::Step::Ask => Self::Ask,
            pairing::Step::Start => Self::Start,
            pairing::Step::End(ending) => Self::End {
                ending: ending.into(),
            },
        }
    }
}

/// What to draw for `input`.
#[uniffi::export]
pub fn pairing_screen(input: PairingInput) -> PairingScreen {
    pairing::screen(&input.into()).into()
}

/// What a tap on Pair does.
#[uniffi::export]
pub fn pairing_tap(input: PairingInput) -> PairingStep {
    pairing::tap_pair(&input.into()).into()
}

/// What the person's yes to the question does.
#[uniffi::export]
pub fn pairing_confirm(input: PairingInput) -> PairingStep {
    pairing::confirm_replace(&input.into()).into()
}
