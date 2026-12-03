//! Newline-delimited JSON over the socket, read one bounded line at a time.
//!
//! The first line a peer sends is the secret. Every line after it is one JSON-RPC message. A line
//! is read up to a limit, so a peer that never sends a newline cannot make the reader hold an
//! unbounded buffer.

use std::io::{self, BufRead};

/// One line read from a stream.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    /// The line's bytes, without the newline.
    Read(Vec<u8>),
    /// The stream ended with nothing after the last newline.
    End,
    /// The line reached the limit before its newline.
    TooLong,
}

/// Reads one line of at most `limit` bytes, not counting the newline.
///
/// A stream that ends partway through a line returns what it had, since a peer that writes one
/// last message and closes has sent that message.
pub fn read_line(input: &mut impl BufRead, limit: usize) -> io::Result<Line> {
    read_line_observed(input, limit, |_| {})
}

/// Reads as [`read_line`] does, and hands every byte before the newline to `observe`, including
/// bytes past `limit` that are drained rather than kept.
pub fn read_line_observed(
    input: &mut impl BufRead,
    limit: usize,
    observe: impl FnMut(&[u8]),
) -> io::Result<Line> {
    read_line_resumed(input, limit, &mut Partial::default(), observe)
}

/// What has been read of a line when a read returns an error, so that the read that follows
/// carries on with the same line.
#[derive(Debug, Default)]
pub struct Partial {
    /// The bytes kept so far, at most the limit.
    line: Vec<u8>,
    /// The line passed the limit and its rest is being drained.
    draining: bool,
}

/// Reads as [`read_line_observed`] does, and keeps what it has read of a line in `partial` when
/// the stream returns an error such as a read timeout. Calling it again with the same `partial`
/// reads the rest of that line, and `observe` has been given each byte once.
pub fn read_line_resumed(
    input: &mut impl BufRead,
    limit: usize,
    partial: &mut Partial,
    mut observe: impl FnMut(&[u8]),
) -> io::Result<Line> {
    loop {
        let available = match input.fill_buf() {
            Ok(available) => available,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if available.is_empty() {
            let line = std::mem::take(&mut partial.line);
            if std::mem::take(&mut partial.draining) {
                return Ok(Line::TooLong);
            }
            return Ok(if line.is_empty() {
                Line::End
            } else {
                Line::Read(line)
            });
        }
        let (taken, ends) = match available.iter().position(|&byte| byte == b'\n') {
            Some(newline) => (newline, true),
            None => (available.len(), false),
        };
        observe(&available[..taken]);
        if partial.draining || partial.line.len() + taken > limit {
            input.consume(if ends { taken + 1 } else { taken });
            if ends {
                partial.line.clear();
                partial.draining = false;
                return Ok(Line::TooLong);
            }
            partial.line.clear();
            partial.draining = true;
            continue;
        }
        partial.line.extend_from_slice(&available[..taken]);
        input.consume(if ends { taken + 1 } else { taken });
        if ends {
            return Ok(Line::Read(std::mem::take(&mut partial.line)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Several lines on one stream are read as several, in order.
    #[test]
    fn lines_are_read_one_at_a_time() {
        let mut input = io::Cursor::new(b"first\nsecond\n".to_vec());
        assert_eq!(
            read_line(&mut input, 16).unwrap(),
            Line::Read(b"first".to_vec())
        );
        assert_eq!(
            read_line(&mut input, 16).unwrap(),
            Line::Read(b"second".to_vec())
        );
        assert_eq!(read_line(&mut input, 16).unwrap(), Line::End);
    }

    /// A peer that never sends a newline is stopped at the limit rather than buffered without end.
    #[test]
    fn a_line_past_the_limit_is_too_long() {
        let mut input = io::Cursor::new(b"0123456789abcdef!\n".to_vec());
        assert_eq!(read_line(&mut input, 16).unwrap(), Line::TooLong);
        assert_eq!(read_line(&mut input, 16).unwrap(), Line::End);

        let mut input = io::Cursor::new(b"0123456789abcdef\n".to_vec());
        assert_eq!(
            read_line(&mut input, 16).unwrap(),
            Line::Read(b"0123456789abcdef".to_vec())
        );
    }

    /// The observer receives the whole line even where the buffer keeps only its start.
    #[test]
    fn a_line_past_the_limit_is_observed_and_drained() {
        let mut input = io::Cursor::new(b"0123456789abcdef!\nnext\n".to_vec());
        let mut observed: Vec<u8> = Vec::new();
        assert_eq!(
            read_line_observed(&mut input, 4, |bytes| observed.extend(bytes)).unwrap(),
            Line::TooLong
        );
        assert_eq!(observed, b"0123456789abcdef!");
        assert_eq!(
            read_line(&mut input, 16).unwrap(),
            Line::Read(b"next".to_vec())
        );
    }

    /// A read that waits out a timeout in the middle of a line keeps what came of it: the line sent
    /// in two parts is read whole, a line past the limit is drained across a wait and still too
    /// long, and the observer is given each byte once. A read that starts the line again returns only
    /// the second part.
    #[test]
    fn a_line_cut_by_a_wait_is_completed_by_the_next_read() {
        struct Waits(Vec<Result<&'static [u8], io::ErrorKind>>);
        impl io::Read for Waits {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                match self.0.pop() {
                    Some(Ok(bytes)) => {
                        buf[..bytes.len()].copy_from_slice(bytes);
                        Ok(bytes.len())
                    }
                    Some(Err(kind)) => Err(kind.into()),
                    None => Ok(0),
                }
            }
        }
        let reads = |mut parts: Vec<Result<&'static [u8], io::ErrorKind>>| {
            parts.reverse();
            io::BufReader::new(Waits(parts))
        };

        let mut input = reads(vec![
            Ok(b"{\"id\":"),
            Err(io::ErrorKind::WouldBlock),
            Ok(b"1}\nnext\n"),
        ]);
        let mut partial = Partial::default();
        let mut observed: Vec<u8> = Vec::new();
        let first = read_line_resumed(&mut input, 16, &mut partial, |b| observed.extend(b));
        assert_eq!(first.unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert_eq!(
            read_line_resumed(&mut input, 16, &mut partial, |b| observed.extend(b)).unwrap(),
            Line::Read(b"{\"id\":1}".to_vec())
        );
        assert_eq!(observed, b"{\"id\":1}");
        assert_eq!(
            read_line_resumed(&mut input, 16, &mut partial, |_| {}).unwrap(),
            Line::Read(b"next".to_vec())
        );

        let mut input = reads(vec![
            Ok(b"0123456789"),
            Err(io::ErrorKind::TimedOut),
            Ok(b"abcdefghij\nnext\n"),
        ]);
        let mut partial = Partial::default();
        let mut observed: Vec<u8> = Vec::new();
        let first = read_line_resumed(&mut input, 16, &mut partial, |b| observed.extend(b));
        assert_eq!(first.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(
            read_line_resumed(&mut input, 16, &mut partial, |b| observed.extend(b)).unwrap(),
            Line::TooLong
        );
        assert_eq!(observed, b"0123456789abcdefghij");
        assert_eq!(
            read_line_resumed(&mut input, 16, &mut partial, |_| {}).unwrap(),
            Line::Read(b"next".to_vec())
        );
    }

    /// A last message with no newline after it is still the message that was sent.
    #[test]
    fn a_last_line_without_a_newline_is_read() {
        let mut input = io::Cursor::new(b"last".to_vec());
        assert_eq!(
            read_line(&mut input, 16).unwrap(),
            Line::Read(b"last".to_vec())
        );
        assert_eq!(read_line(&mut input, 16).unwrap(), Line::End);
    }
}
