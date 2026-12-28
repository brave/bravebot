// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the phone says when the host stops it for a session ([PRESENT-18]).
//!
//! The host names what went past the phone's ceiling in its own words, one for each field of the
//! scope. Each is read into a thing the phone says in plain words, and a name that is not one the
//! host is known to send reads as something the computer did not approve for this phone, so a host
//! that names more than this phone knows still stops it with words a person can follow.
//!
//! [PRESENT-18]: https://github.com/brave/bravebot/blob/main/docs/specs/session-presenter.md#PRESENT-18

use crate::text::{self, Layout, Segment};

/// What went past what the person approved for this phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Went {
    ProjectDirectory,
    OpenDirectories,
    TrustedPaths,
    DistrustedPaths,
    UndecidedPaths,
    Programs,
    ExposedFiles,
    McpServers,
    References,
    SkillDirectories,
    Checkouts,
    LanguageServers,
    StandingAnswers,
    AllowRules,
    AskRules,
    DenyRules,
    SandboxMode,
    PermissionMode,
    ReadsOutsideTheWorkspace,
    AutomaticVetting,
    ConfinedLines,
    /// A name this phone does not know.
    Unknown,
}

impl Went {
    /// Every kind of thing that can have gone past, in the order of the host's fields, and then the
    /// name this phone does not know.
    pub const EVERY: [Self; 22] = [
        Self::ProjectDirectory,
        Self::OpenDirectories,
        Self::TrustedPaths,
        Self::DistrustedPaths,
        Self::UndecidedPaths,
        Self::Programs,
        Self::ExposedFiles,
        Self::McpServers,
        Self::References,
        Self::SkillDirectories,
        Self::Checkouts,
        Self::LanguageServers,
        Self::StandingAnswers,
        Self::AllowRules,
        Self::AskRules,
        Self::DenyRules,
        Self::SandboxMode,
        Self::PermissionMode,
        Self::ReadsOutsideTheWorkspace,
        Self::AutomaticVetting,
        Self::ConfinedLines,
        Self::Unknown,
    ];

    /// The host's name for a field of the scope, as `Field::name` gives it.
    pub fn from_host(name: &str) -> Self {
        match name {
            "the project directory" => Self::ProjectDirectory,
            "the open directories" => Self::OpenDirectories,
            "the trusted paths" => Self::TrustedPaths,
            "the distrusted paths" => Self::DistrustedPaths,
            "the undecided paths" => Self::UndecidedPaths,
            "the programs vouched for" => Self::Programs,
            "the files agreed to be shown" => Self::ExposedFiles,
            "the servers asked for" => Self::McpServers,
            "the references" => Self::References,
            "the skill directories" => Self::SkillDirectories,
            "the checkouts kept" => Self::Checkouts,
            "the language servers started" => Self::LanguageServers,
            "the tools no longer asked about" => Self::StandingAnswers,
            "the allow rules" => Self::AllowRules,
            "the ask rules" => Self::AskRules,
            "the deny rules" => Self::DenyRules,
            "the sandbox mode" => Self::SandboxMode,
            "the permission mode" => Self::PermissionMode,
            "whether reads stay in the workspace" => Self::ReadsOutsideTheWorkspace,
            "automatic vetting" => Self::AutomaticVetting,
            "whether confined run lines start unasked" => Self::ConfinedLines,
            _ => Self::Unknown,
        }
    }
}

/// A phone the host stopped for a session: what went past, and the session to name to the host.
#[derive(Debug, Clone, PartialEq)]
pub struct Stopped {
    /// What went past, each once, in the order the host named it. Never empty.
    pub went: Vec<Went>,
    /// The session's id, as a person types it on the computer.
    pub session: Option<Vec<Segment>>,
}

impl Stopped {
    /// The stop the host told, naming `names`, in `session`.
    pub fn of(names: &[String], session: Option<&str>) -> Self {
        let mut went: Vec<Went> = Vec::new();
        for name in names {
            let read = Went::from_host(name);
            if !went.contains(&read) {
                went.push(read);
            }
        }
        if went.is_empty() {
            went.push(Went::Unknown);
        }
        Self {
            went,
            session: session.map(|id| text::segments(id, Layout::OneLine)),
        }
    }
}
