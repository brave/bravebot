//! The WebSocket side of the `ws_frame` and `ws_head` targets: frames built from fields, a judge
//! that says what a client or a server must make of a stream of bytes, and the same for the head
//! of an upgrade answer.
//!
//! The judges follow RFC 6455 (sections 4.1, 5.1, 5.2 and 5.5) and NET-16 in
//! `docs/specs/network-egress.md`. They read nothing from `bravebot_net`, so a disagreement is a
//! defect in one of the two. The numbers the parser keeps private are restated here, and a target
//! fails when the two disagree about where a claim becomes impossible.

#![forbid(unsafe_code)]

use arbitrary::Arbitrary;

/// The most one frame may state, which is the hard limit of the parser.
pub const MAX_FRAME_BYTES: u64 = 16 * 1024 * 1024;

/// The default cap on one message.
pub const MAX_MESSAGE_BYTES: u64 = 4 * 1024 * 1024;

/// The most bytes of an upgrade head that are read.
pub const MAX_HEAD_BYTES: usize = 32 * 1024;

/// The key the head targets expect in `Sec-WebSocket-Accept`: the one RFC 6455 section 1.3 works
/// out for the client key `dGhlIHNhbXBsZSBub25jZQ==`.
pub const ACCEPT_KEY: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// Why a frame is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// RSV1, RSV2 or RSV3 is set and no extension was negotiated (RFC 6455 section 5.2).
    Reserved,
    /// The server sent a masked frame (section 5.1).
    MaskedFromServer,
    /// The client sent an unmasked frame (section 5.1), which a server refuses.
    UnmaskedFromClient,
    /// A control frame with fin clear (section 5.5).
    FragmentedControl,
    /// A control frame that states more than 125 bytes of payload (section 5.5).
    LongControl,
    /// An opcode that RFC 6455 reserves, 3 to 7 and 11 to 15 (section 5.2).
    ReservedOpcode,
    /// A frame that states more than [`MAX_FRAME_BYTES`] (NET-16).
    FrameCap,
    /// A data frame that would take the message past its cap (NET-16).
    MessageCap,
}

/// What reading the first frame of a stream must give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The stream is empty.
    Eof,
    /// A whole frame, its payload unmasked.
    Frame {
        fin: bool,
        opcode: u8,
        payload: Vec<u8>,
    },
    Refused(Refusal),
    /// The stream ends inside the frame.
    Truncated,
    /// Only a parser gives this: an answer the judge never does.
    Unexpected(String),
}

/// What the first frame of `stream` must make a reader do, and how many bytes of the stream it
/// reads to get there. A frame is refused from its two header bytes where it can be, and from the
/// stated length where that is what refuses it, so a refusal reads no more than the header and the
/// length field, and never the mask or the payload. `from_client` says who sent it. `held` bytes of
/// a message are already read and `most` is the message cap, which is never above
/// [`MAX_FRAME_BYTES`].
pub fn judge(stream: &[u8], from_client: bool, held: u64, most: u64) -> (Verdict, usize) {
    let Some(&first) = stream.first() else {
        return (Verdict::Eof, 0);
    };
    let Some(&second) = stream.get(1) else {
        return (Verdict::Truncated, stream.len());
    };
    let fin = first & 0x80 != 0;
    let opcode = first & 0x0F;
    let masked = second & 0x80 != 0;
    let code = second & 0x7F;
    let control = opcode >= 8;

    let refused = if first & 0x70 != 0 {
        Some(Refusal::Reserved)
    } else if from_client && !masked {
        Some(Refusal::UnmaskedFromClient)
    } else if !from_client && masked {
        Some(Refusal::MaskedFromServer)
    } else if matches!(opcode, 0x3..=0x7 | 0xB..=0xF) {
        Some(Refusal::ReservedOpcode)
    } else if control && !fin {
        Some(Refusal::FragmentedControl)
    } else if control && code > 125 {
        Some(Refusal::LongControl)
    } else {
        None
    };
    if let Some(why) = refused {
        return (Verdict::Refused(why), 2);
    }

    let (stated, mut at) = match code {
        126 | 127 => {
            let width = if code == 126 { 2 } else { 8 };
            let Some(field) = stream.get(2..2 + width) else {
                return (Verdict::Truncated, stream.len());
            };
            let value = field
                .iter()
                .fold(0u64, |sum, &byte| (sum << 8) | u64::from(byte));
            (value, 2 + width)
        }
        short => (u64::from(short), 2),
    };
    if stated > MAX_FRAME_BYTES {
        return (Verdict::Refused(Refusal::FrameCap), at);
    }
    let room = u128::from(most.min(MAX_FRAME_BYTES));
    if !control && u128::from(held) + u128::from(stated) > room {
        return (Verdict::Refused(Refusal::MessageCap), at);
    }

    let mut key = None;
    if masked {
        let Some(bytes) = stream.get(at..at + 4) else {
            return (Verdict::Truncated, stream.len());
        };
        key = Some([bytes[0], bytes[1], bytes[2], bytes[3]]);
        at += 4;
    }
    let length = usize::try_from(stated).unwrap_or(usize::MAX);
    let Some(body) = stream.get(at..at.saturating_add(length)) else {
        return (Verdict::Truncated, stream.len());
    };
    let payload = body
        .iter()
        .enumerate()
        .map(|(i, &byte)| key.map_or(byte, |key| byte ^ key[i % 4]))
        .collect();
    (
        Verdict::Frame {
            fin,
            opcode,
            payload,
        },
        at + length,
    )
}

/// A stream handed out in the reads [`crate::splits::pieces`] cut it into, one read call taking
/// from one piece at most, with a count of the bytes handed out. An empty piece is skipped, since a
/// read that returns zero is the end of a stream. Nothing here ends in an error or a timeout.
pub struct Reads<'a> {
    pieces: std::collections::VecDeque<&'a [u8]>,
    taken: usize,
}

impl<'a> Reads<'a> {
    pub fn new(pieces: Vec<&'a [u8]>) -> Self {
        Self {
            pieces: pieces
                .into_iter()
                .filter(|piece| !piece.is_empty())
                .collect(),
            taken: 0,
        }
    }

    /// How many bytes have been handed out.
    pub fn taken(&self) -> usize {
        self.taken
    }
}

impl std::io::Read for Reads<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Some(piece) = self.pieces.front_mut() else {
            return Ok(0);
        };
        let n = piece.len().min(buf.len());
        buf[..n].copy_from_slice(&piece[..n]);
        *piece = &piece[n..];
        if piece.is_empty() {
            self.pieces.pop_front();
        }
        self.taken += n;
        Ok(n)
    }
}

/// Which limit a stated length is made to sit next to.
#[derive(Arbitrary, Debug, Clone, Copy)]
pub enum Cap {
    Message,
    Frame,
    /// The cap the reader is given for the message.
    Room,
}

/// The length a frame states, which need not be how much it carries.
#[derive(Arbitrary, Debug, Clone, Copy)]
pub enum Claim {
    /// The payload's length, in the shortest form.
    Exact,
    /// The seven bits of the second byte as given, with no length field after them even where
    /// they are 126 or 127.
    Code(u8),
    Ext16(u16),
    Ext64(u64),
    /// A whole number of mebibytes, from none to nineteen.
    Mib(u8),
    /// A cap and a few bytes either side of it.
    Around {
        cap: Cap,
        delta: i16,
    },
}

/// One frame's fields. Nothing says they are a frame the protocol allows.
#[derive(Arbitrary, Debug, Clone)]
pub struct Frame {
    pub fin: bool,
    /// Three bits, the reserved ones.
    pub rsv: u8,
    /// Four bits.
    pub opcode: u8,
    pub masked: bool,
    pub claim: Claim,
    pub key: [u8; 4],
    pub payload: Vec<u8>,
}

impl Frame {
    /// The bytes of the frame. `room_most` is the cap that [`Cap::Room`] sits next to. A masked
    /// frame's payload is masked on the way out, so the judge unmasks it back.
    pub fn encode(&self, room_most: u64) -> Vec<u8> {
        const MIB: u64 = 1 << 20;
        let (code, ext): (u8, Vec<u8>) = match self.claim {
            Claim::Exact => match self.payload.len() {
                0..=125 => (u8::try_from(self.payload.len()).unwrap_or(0), Vec::new()),
                126..=65535 => (
                    126,
                    u16::try_from(self.payload.len())
                        .unwrap_or(0)
                        .to_be_bytes()
                        .to_vec(),
                ),
                long => (127, u64::try_from(long).unwrap_or(0).to_be_bytes().to_vec()),
            },
            Claim::Code(code) => (code & 0x7F, Vec::new()),
            Claim::Ext16(n) => (126, n.to_be_bytes().to_vec()),
            Claim::Ext64(n) => (127, n.to_be_bytes().to_vec()),
            Claim::Mib(n) => (127, (u64::from(n % 20) * MIB).to_be_bytes().to_vec()),
            Claim::Around { cap, delta } => {
                let base = match cap {
                    Cap::Message => MAX_MESSAGE_BYTES,
                    Cap::Frame => MAX_FRAME_BYTES,
                    Cap::Room => room_most,
                };
                (
                    127,
                    base.saturating_add_signed(i64::from(delta))
                        .to_be_bytes()
                        .to_vec(),
                )
            }
        };
        let mut out = vec![
            (u8::from(self.fin) << 7) | ((self.rsv & 7) << 4) | (self.opcode & 0x0F),
            (u8::from(self.masked) << 7) | code,
        ];
        out.extend(ext);
        if self.masked {
            out.extend(self.key);
        }
        out.extend(self.payload.iter().enumerate().map(|(i, &byte)| {
            if self.masked {
                byte ^ self.key[i % 4]
            } else {
                byte
            }
        }));
        out
    }
}

/// What a head read from a stream must be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadVerdict {
    /// The bytes up to and including the first `\r\n\r\n`.
    Head(Vec<u8>),
    /// The first `\r\n\r\n` ends a head that is not UTF-8.
    NotUtf8,
    /// The stream ends before a head does.
    Eof,
    /// [`MAX_HEAD_BYTES`] bytes and no end of a head.
    TooLarge,
    /// Only a parser gives this.
    Unexpected(String),
}

/// What reading a head from `stream` must give, and how many bytes of it are read: up to the end of
/// the head and no further, and never more than [`MAX_HEAD_BYTES`], since what follows a head is
/// the frame stream (NET-16, `read_http_head`).
pub fn judge_head(stream: &[u8]) -> (HeadVerdict, usize) {
    let window = &stream[..stream.len().min(MAX_HEAD_BYTES)];
    let end = (0..window.len().saturating_sub(3))
        .find(|&at| &window[at..at + 4] == b"\r\n\r\n")
        .map(|at| at + 4);
    match end {
        Some(end) if std::str::from_utf8(&window[..end]).is_ok() => {
            (HeadVerdict::Head(window[..end].to_vec()), end)
        }
        Some(end) => (HeadVerdict::NotUtf8, end),
        None if stream.len() >= MAX_HEAD_BYTES => (HeadVerdict::TooLarge, MAX_HEAD_BYTES),
        None => (HeadVerdict::Eof, stream.len()),
    }
}

/// Whether an upgrade answer is accepted: status 101, `Sec-WebSocket-Accept` equal to `key`,
/// `Upgrade: websocket` and a `Connection` header that lists `upgrade` (RFC 6455 section 4.1).
/// Names, the `Upgrade` value and the `Connection` tokens are compared without case. `headers` are
/// the names and values as written, before any space around them is removed.
pub fn upgrade_accepted(status: &str, headers: &[(String, String)], key: &str) -> bool {
    let blank = |c: char| c == ' ' || c == '\t';
    let named = |wanted: &str, test: &dyn Fn(&str) -> bool| {
        headers.iter().any(|(name, value)| {
            name.trim_matches(blank).to_ascii_lowercase() == wanted && test(value)
        })
    };
    status.starts_with("HTTP/1.1 101")
        && named("sec-websocket-accept", &|value| {
            value.trim_matches(blank) == key
        })
        && named("upgrade", &|value| {
            value.trim_matches(blank).eq_ignore_ascii_case("websocket")
        })
        && named("connection", &|value| {
            value
                .split(',')
                .any(|token| token.trim_matches(blank).eq_ignore_ascii_case("upgrade"))
        })
}

/// A status line for an answer.
#[derive(Arbitrary, Debug, Clone)]
pub enum Status {
    Switching,
    Ok,
    Moved,
    Http10,
    Other(String),
}

impl Status {
    pub fn text(&self) -> String {
        match self {
            Self::Switching => "HTTP/1.1 101 Switching Protocols".to_string(),
            Self::Ok => "HTTP/1.1 200 OK".to_string(),
            Self::Moved => "HTTP/1.1 301 Moved Permanently".to_string(),
            Self::Http10 => "HTTP/1.0 101 Switching Protocols".to_string(),
            Self::Other(text) => line_safe(text),
        }
    }
}

/// A word of a `Connection` value.
#[derive(Arbitrary, Debug, Clone)]
pub enum Word {
    Upgrade,
    KeepAlive,
    Other(String),
}

/// A header's value.
#[derive(Arbitrary, Debug, Clone)]
pub enum Value {
    /// The key the client is owed.
    Key,
    Websocket,
    Upgrade,
    List(Vec<Word>),
    Text(String),
}

/// Whose name a header has.
#[derive(Arbitrary, Debug, Clone)]
pub enum Name {
    Accept,
    Upgrade,
    Connection,
    Other(String),
}

/// A header of an upgrade answer, with the spellings a server may use for it.
#[derive(Arbitrary, Debug, Clone)]
pub struct Header {
    pub name: Name,
    /// 0 as written, 1 lower case, 2 upper case.
    pub case: u8,
    pub padded: bool,
    pub space_before_colon: bool,
    pub value: Value,
}

/// Printable ASCII, tab and space, so that no trimming rule of Unicode is reached and no line ends.
fn line_safe(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ' || *c == '\t')
        .collect()
}

impl Header {
    /// The name and value as the answer writes them, without the padding.
    pub fn pair(&self) -> (String, String) {
        let name = match &self.name {
            Name::Accept => "Sec-WebSocket-Accept".to_string(),
            Name::Upgrade => "Upgrade".to_string(),
            Name::Connection => "Connection".to_string(),
            Name::Other(text) => text
                .chars()
                .filter(|c| c.is_ascii_graphic() && *c != ':')
                .collect(),
        };
        let name = match self.case % 3 {
            1 => name.to_ascii_lowercase(),
            2 => name.to_ascii_uppercase(),
            _ => name,
        };
        let value = match &self.value {
            Value::Key => ACCEPT_KEY.to_string(),
            Value::Websocket => "websocket".to_string(),
            Value::Upgrade => "Upgrade".to_string(),
            Value::List(words) => words
                .iter()
                .map(|word| match word {
                    Word::Upgrade => "upgrade".to_string(),
                    Word::KeepAlive => "keep-alive".to_string(),
                    Word::Other(text) => line_safe(text).replace(',', ""),
                })
                .collect::<Vec<_>>()
                .join(", "),
            Value::Text(text) => line_safe(text),
        };
        (name, value)
    }

    fn line(&self) -> String {
        let (name, value) = self.pair();
        let before = if self.space_before_colon { " " } else { "" };
        let (pad_start, pad_end) = if self.padded { (" ", "\t ") } else { ("", "") };
        format!("{name}{before}:{pad_start}{value}{pad_end}")
    }
}

/// An upgrade answer's head: the status line, the headers and the empty line.
pub fn encode_head(status: &Status, headers: &[Header]) -> Vec<u8> {
    let mut text = status.text();
    text.push_str("\r\n");
    for header in headers {
        text.push_str(&header.line());
        text.push_str("\r\n");
    }
    text.push_str("\r\n");
    text.into_bytes()
}

/// Whether [`encode_head`]'s answer is one to accept, by [`upgrade_accepted`].
pub fn answer_accepted(status: &Status, headers: &[Header]) -> bool {
    let pairs: Vec<(String, String)> = headers.iter().map(Header::pair).collect();
    upgrade_accepted(&status.text(), &pairs, ACCEPT_KEY)
}

/// A head one byte either side of the limit: a status line, one long header and, if `terminated`,
/// the end of the head, so that the head is `32 KiB + delta` bytes long.
pub fn oversize_head(delta: i8, terminated: bool, fill: u8) -> Vec<u8> {
    let prefix = b"HTTP/1.1 101 Switching Protocols\r\nx: ";
    let ending: &[u8] = if terminated { b"\r\n\r\n" } else { b"" };
    let total = MAX_HEAD_BYTES.saturating_add_signed(isize::from(delta));
    let fill_len = total.saturating_sub(prefix.len() + ending.len());
    let mut out = prefix.to_vec();
    out.extend(std::iter::repeat_n(b'a' + fill % 26, fill_len));
    out.extend_from_slice(ending);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The targets compare reading in pieces with reading whole, so the pieces have to give the
    /// bytes back in order, one piece to a call, and count what they gave.
    #[test]
    fn reads_hand_out_the_stream_in_its_pieces_and_count_it() {
        use std::io::Read;
        let mut reads = Reads::new(vec![b"ab", b"", b"cde"]);
        let mut buf = [0u8; 4];
        assert_eq!(reads.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], b"ab");
        assert_eq!(reads.read(&mut buf[..2]).unwrap(), 2);
        assert_eq!(&buf[..2], b"cd");
        assert_eq!(reads.taken(), 4);
        assert_eq!(reads.read(&mut buf).unwrap(), 1);
        assert_eq!(reads.read(&mut buf).unwrap(), 0);
        assert_eq!(reads.taken(), 5);
    }

    fn frame(opcode: u8, claim: Claim, payload: &[u8], masked: bool) -> Frame {
        Frame {
            fin: true,
            rsv: 0,
            opcode,
            masked,
            claim,
            key: [0x37, 0xfa, 0x21, 0x3d],
            payload: payload.to_vec(),
        }
    }

    /// RFC 6455 section 5.7: the unmasked text frame `Hello` is `81 05 48 65 6c 6c 6f`, and the
    /// masked one with key `37 fa 21 3d` is `81 85 37 fa 21 3d 7f 9f 4d 51 58`.
    #[test]
    fn the_rfc_examples_are_encoded_and_judged_as_written() {
        let plain = frame(1, Claim::Exact, b"Hello", false).encode(0);
        assert_eq!(plain, [0x81, 0x05, 0x48, 0x65, 0x6c, 0x6c, 0x6f]);
        let masked = frame(1, Claim::Exact, b"Hello", true).encode(0);
        assert_eq!(
            masked,
            [
                0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58
            ]
        );
        let hello = Verdict::Frame {
            fin: true,
            opcode: 1,
            payload: b"Hello".to_vec(),
        };
        assert_eq!(judge(&plain, false, 0, 100), (hello.clone(), 7));
        assert_eq!(judge(&masked, true, 0, 100), (hello, 11));
    }

    /// Section 5.7: a 256 byte binary frame states its length in two bytes, and a 65536 byte one in
    /// eight.
    #[test]
    fn the_length_fields_are_read_as_the_rfc_lays_them_out() {
        let mid = frame(2, Claim::Exact, &[7; 256], false).encode(0);
        assert_eq!(&mid[..4], [0x82, 0x7E, 0x01, 0x00]);
        assert_eq!(judge(&mid, false, 0, MAX_FRAME_BYTES).1, 260);
        let long = frame(2, Claim::Exact, &vec![7; 65536], false).encode(0);
        assert_eq!(&long[..10], [0x82, 0x7F, 0, 0, 0, 0, 0, 1, 0, 0]);
        assert_eq!(judge(&long, false, 0, MAX_FRAME_BYTES).1, 65546);
    }

    /// Each refusal is from the two header bytes, so the judge says it with the bytes it read being
    /// those two, before the length.
    #[test]
    fn a_header_refusal_reads_two_bytes() {
        for (bytes, from_client, why) in [
            (vec![0xC1, 0x00], false, Refusal::Reserved),
            (vec![0x81, 0x80], false, Refusal::MaskedFromServer),
            (vec![0x81, 0x00], true, Refusal::UnmaskedFromClient),
            (vec![0x83, 0x00], false, Refusal::ReservedOpcode),
            (vec![0x07, 0x7F], false, Refusal::ReservedOpcode),
            (vec![0x8B, 0x7E], false, Refusal::ReservedOpcode),
            (vec![0x8F, 0x80], true, Refusal::ReservedOpcode),
            (vec![0x09, 0x00], false, Refusal::FragmentedControl),
            (vec![0x89, 0x7E, 0x00, 0x7E], false, Refusal::LongControl),
            (vec![0x88, 0x7F], false, Refusal::LongControl),
        ] {
            assert_eq!(
                judge(&bytes, from_client, 0, 100),
                (Verdict::Refused(why), 2),
                "{bytes:?}"
            );
        }
    }

    /// A claim past a cap is refused once the length field is read and not before the mask or the
    /// payload, and a control frame is not counted against the message. A message of exactly the cap
    /// is read.
    #[test]
    fn a_claim_past_a_cap_is_refused_at_the_length_field() {
        let frame_cap = frame(2, Claim::Ext64(MAX_FRAME_BYTES + 1), &[], false).encode(0);
        assert_eq!(
            judge(&frame_cap, false, 0, u64::MAX),
            (Verdict::Refused(Refusal::FrameCap), 10)
        );
        let over = frame(2, Claim::Ext16(11), &[], false).encode(0);
        assert_eq!(
            judge(&over, false, 90, 100),
            (Verdict::Refused(Refusal::MessageCap), 4)
        );
        let exact = frame(2, Claim::Exact, &[1; 10], false).encode(0);
        assert!(matches!(
            judge(&exact, false, 90, 100),
            (Verdict::Frame { .. }, 12)
        ));
        let ping = frame(9, Claim::Exact, &[1; 10], false).encode(0);
        assert!(matches!(
            judge(&ping, false, 100, 100),
            (Verdict::Frame { .. }, 12)
        ));
    }

    /// A stream that ends inside a frame is truncated, and an empty one is the end.
    #[test]
    fn a_stream_that_ends_in_a_frame_is_truncated() {
        assert_eq!(judge(&[], false, 0, 9), (Verdict::Eof, 0));
        assert_eq!(judge(&[0x81], false, 0, 9), (Verdict::Truncated, 1));
        assert_eq!(
            judge(&[0x81, 0x7E, 0], false, 0, 9),
            (Verdict::Truncated, 3)
        );
        assert_eq!(
            judge(&[0x81, 0x05, 1, 2], false, 0, 9),
            (Verdict::Truncated, 4)
        );
    }

    /// The head ends at the first empty line, whatever follows, and not after 32 KiB.
    #[test]
    fn a_head_ends_at_the_first_empty_line_and_at_the_limit() {
        let stream = b"HTTP/1.1 101 x\r\n\r\nrest\r\n\r\n";
        assert_eq!(
            judge_head(stream),
            (HeadVerdict::Head(stream[..18].to_vec()), 18)
        );
        assert_eq!(judge_head(b"HTTP/1.1 101"), (HeadVerdict::Eof, 12));
        assert_eq!(judge_head(b"\xff\r\n\r\n"), (HeadVerdict::NotUtf8, 5));
        let at_limit = oversize_head(0, true, 0);
        assert_eq!(at_limit.len(), MAX_HEAD_BYTES);
        assert!(matches!(judge_head(&at_limit), (HeadVerdict::Head(_), n) if n == MAX_HEAD_BYTES));
        let past = oversize_head(1, true, 0);
        assert_eq!(judge_head(&past), (HeadVerdict::TooLarge, MAX_HEAD_BYTES));
        let unended = oversize_head(5, false, 0);
        assert_eq!(
            judge_head(&unended),
            (HeadVerdict::TooLarge, MAX_HEAD_BYTES)
        );
    }

    fn header(name: Name, value: Value) -> Header {
        Header {
            name,
            case: 0,
            padded: false,
            space_before_colon: false,
            value,
        }
    }

    /// The answer of RFC 6455 section 1.3 is accepted, and dropping any one of the three headers, or
    /// naming another protocol, is not.
    #[test]
    fn an_answer_needs_all_three_headers_and_a_101() {
        let all = vec![
            header(Name::Accept, Value::Key),
            header(Name::Upgrade, Value::Websocket),
            header(Name::Connection, Value::Upgrade),
        ];
        assert!(answer_accepted(&Status::Switching, &all));
        assert!(!answer_accepted(&Status::Ok, &all));
        assert!(!answer_accepted(&Status::Http10, &all));
        for skip in 0..3 {
            let mut fewer = all.clone();
            fewer.remove(skip);
            assert!(!answer_accepted(&Status::Switching, &fewer), "{skip}");
        }
        let mut list = all.clone();
        list[2] = header(
            Name::Connection,
            Value::List(vec![Word::KeepAlive, Word::Upgrade]),
        );
        list[2].case = 2;
        list[2].padded = true;
        list[2].space_before_colon = true;
        assert!(answer_accepted(&Status::Switching, &list));
        list[2] = header(Name::Connection, Value::List(vec![Word::KeepAlive]));
        assert!(!answer_accepted(&Status::Switching, &list));
    }

    /// The encoder writes the head the judge reads back: its end is the empty line, and its
    /// headers carry the padding and the spaces the encoding says.
    #[test]
    fn an_encoded_head_ends_at_its_empty_line() {
        let mut one = header(Name::Upgrade, Value::Websocket);
        one.padded = true;
        one.space_before_colon = true;
        let bytes = encode_head(&Status::Switching, &[one]);
        assert_eq!(
            bytes,
            b"HTTP/1.1 101 Switching Protocols\r\nUpgrade : websocket\t \r\n\r\n"
        );
        assert_eq!(judge_head(&bytes).1, bytes.len());
    }
}
