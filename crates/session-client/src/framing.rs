// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Newline-delimited messages from a byte stream.

/// The longest line a peer may send, in bytes, before the connection is ended.
pub const MAX_LINE: usize = 16 * 1024 * 1024;

/// A line longer than the limit arrived without ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTooLong(pub usize);

/// Splits a byte stream into lines.
///
/// A read is not a message: it can hold several, or half of one, and it can end inside a
/// multi-byte character. Lines are split on the newline byte, which never occurs inside a UTF-8
/// sequence, so a character split across two reads is whole by the time its line is. Blank lines
/// are skipped, as the bridge does on input.
#[derive(Debug)]
pub struct LineFramer {
    pending: Vec<u8>,
    max_line: usize,
}

impl Default for LineFramer {
    fn default() -> Self {
        Self::new(MAX_LINE)
    }
}

impl LineFramer {
    pub fn new(max_line: usize) -> Self {
        Self {
            pending: Vec::new(),
            max_line,
        }
    }

    /// Feed a read and return the complete lines it finished, in order, as bytes. A line that is
    /// not UTF-8 is still returned, for the reader to report.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, LineTooLong> {
        let mut lines = Vec::new();
        let mut rest = chunk;
        while let Some(at) = rest.iter().position(|byte| *byte == b'\n') {
            self.pending.extend_from_slice(&rest[..at]);
            rest = &rest[at + 1..];
            let line = std::mem::take(&mut self.pending);
            if !line.iter().all(u8::is_ascii_whitespace) {
                lines.push(line);
            }
        }
        self.pending.extend_from_slice(rest);
        if self.pending.len() > self.max_line {
            self.pending.clear();
            return Err(LineTooLong(self.max_line));
        }
        Ok(lines)
    }

    pub fn reset(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_split_across_reads_is_delivered_once_whole() {
        let mut framer = LineFramer::default();
        assert!(framer.push(b"{\"a\":").unwrap().is_empty());
        assert_eq!(framer.push(b"1}\n").unwrap(), vec![b"{\"a\":1}".to_vec()]);
    }

    #[test]
    fn several_lines_in_one_read_arrive_in_order_and_a_trailing_fragment_waits() {
        let mut framer = LineFramer::default();
        assert_eq!(
            framer.push(b"one\n\n  \ntwo\nthr").unwrap(),
            vec![b"one".to_vec(), b"two".to_vec()]
        );
        assert_eq!(framer.push(b"ee\n").unwrap(), vec![b"three".to_vec()]);
    }

    #[test]
    fn a_character_split_across_reads_is_whole_in_its_line() {
        let text = "é✓\n".as_bytes();
        let mut framer = LineFramer::default();
        let mut lines = Vec::new();
        for byte in text {
            lines.extend(framer.push(std::slice::from_ref(byte)).unwrap());
        }
        assert_eq!(lines, vec!["é✓".as_bytes().to_vec()]);
    }

    #[test]
    fn a_line_past_the_limit_without_a_newline_is_refused_and_forgotten() {
        let mut framer = LineFramer::new(8);
        assert!(framer.push(b"12345678").unwrap().is_empty());
        assert_eq!(framer.push(b"9"), Err(LineTooLong(8)));
        assert_eq!(framer.push(b"ok\n").unwrap(), vec![b"ok".to_vec()]);
    }
}
