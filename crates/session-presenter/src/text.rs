// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Text from a session as runs the platform draws: text drawn as it is, and marks for each
//! character that could hide, reorder or forge what is shown.
//!
//! The marks are the terminal's (LAYER-3): a control character is drawn as
//! [`bravebot_core::invisible::control_mark`] gives it, and a character
//! [`bravebot_core::invisible::draws_as_nothing`] holds is written out as
//! [`bravebot_core::invisible::written_out`] writes it. A mark is a run of its own, so the
//! platform styles it and text that spells a mark itself is drawn as text. Each character is
//! mapped by its code point alone, except that in lines a carriage return before a line feed is
//! one line break: nothing here reads what the text says.

use bravebot_core::invisible;

/// One run of text as the platform draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// The text drawn, or the mark that stands for one character.
    pub text: String,
    /// Whether `text` is a mark, which the platform draws in a style content cannot take.
    pub escaped: bool,
}

/// Whether text keeps its line breaks and tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One line, such as a name or a path: a line break and a tab are marks.
    OneLine,
    /// Lines, such as a message or a diff: a line feed and a tab are kept, and a carriage return
    /// before a line feed is one line break.
    Lines,
}

/// `text` as the runs the platform draws.
pub fn segments(text: &str, layout: Layout) -> Vec<Segment> {
    let mut runs = Vec::new();
    let mut plain = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if layout == Layout::Lines {
            if c == '\r' && chars.peek() == Some(&'\n') {
                continue;
            }
            if c == '\n' || c == '\t' {
                plain.push(c);
                continue;
            }
        }
        let mark = invisible::control_mark(c)
            .or_else(|| invisible::draws_as_nothing(c).then(|| invisible::written_out(c)));
        match mark {
            Some(mark) => {
                if !plain.is_empty() {
                    runs.push(Segment {
                        text: std::mem::take(&mut plain),
                        escaped: false,
                    });
                }
                runs.push(Segment {
                    text: mark,
                    escaped: true,
                });
            }
            None => plain.push(c),
        }
    }
    if !plain.is_empty() {
        runs.push(Segment {
            text: plain,
            escaped: false,
        });
    }
    runs
}

/// The runs as one string, for a place that takes no styled runs, such as an accessibility label.
/// Each mark is already its own visible characters.
pub fn joined(runs: &[Segment]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

/// The most characters [`one_line`] keeps.
pub const ONE_LINE_CHARACTERS: usize = 200;

/// `text` for one line, such as the start of a session's first prompt in a list: cut to
/// [`ONE_LINE_CHARACTERS`] characters before anything else reads it, so a long prompt costs no
/// more than a short one, with each line break and tab made a space, so an ordinary break is not
/// drawn as a mark.
pub fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().take(ONE_LINE_CHARACTERS).peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' | '\n' | '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}
