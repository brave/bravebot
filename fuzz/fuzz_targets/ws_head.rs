//! `bravebot_net::websocket::read_http_head` and `check_upgrade_response`: the head of the answer
//! to a WebSocket upgrade, read from a stream a peer controls.
//!
//! An input is raw bytes, or an answer built from a status and headers in the spellings a server may
//! use (case, space around the name and value, a `Connection` list), or a head one byte either side
//! of the 32 KiB limit, in each case followed by bytes that belong to the frame stream, and cut into
//! reads.
//!
//! Properties, and where each comes from:
//!
//! - Nothing panics: a panic ends a release build (`panic = "abort"`).
//! - The head is the bytes up to the first `\r\n\r\n` and no more of the stream is taken, since
//!   what follows is the frame stream (NET-16, doc comment of `read_http_head`). The reader never
//!   takes more than 32 KiB, and a stream of that size with no end of a head is refused as too
//!   large, one that ends first as ended, and a head that is not UTF-8 is refused.
//! - An answer is accepted if and only if it has a status of 101, the `Sec-WebSocket-Accept` the
//!   key gives, `Upgrade: websocket` and a `Connection` that lists `upgrade`, with the names, the
//!   `Upgrade` value and the tokens compared without case (RFC 6455 section 4.1, NET-16).
//! - Cutting the stream into reads changes neither the result nor the bytes taken.

#![no_main]
#![forbid(unsafe_code)]

use arbitrary::Arbitrary;
use bravebot_fuzz::splits::pieces;
use bravebot_fuzz::ws::{
    ACCEPT_KEY, HeadVerdict, Header, MAX_HEAD_BYTES, Reads, Status, answer_accepted, encode_head,
    judge_head, oversize_head,
};
use bravebot_net::websocket::{WsError, check_upgrade_response, read_http_head};
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
enum Input {
    Raw {
        bytes: Vec<u8>,
        cuts: Vec<u8>,
    },
    Answer {
        status: Status,
        headers: Vec<Header>,
        /// What follows the head: frame bytes, which are not the head's.
        after: Vec<u8>,
        cuts: Vec<u8>,
    },
    Size {
        delta: i8,
        terminated: bool,
        fill: u8,
        after: Vec<u8>,
        cuts: Vec<u8>,
    },
}

/// What the reader did with the stream, and how many bytes it took.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    verdict: HeadVerdict,
    taken: usize,
}

fn read(stream: &[u8], cuts: &[u8]) -> Outcome {
    let mut reads = Reads::new(pieces(stream, cuts));
    let verdict = match read_http_head(&mut reads) {
        Ok(head) => HeadVerdict::Head(head.into_bytes()),
        Err(WsError::Handshake(message)) => {
            if message.contains("EOF during") {
                HeadVerdict::Eof
            } else if message.contains("too large") {
                HeadVerdict::TooLarge
            } else if message.contains("non-UTF-8") {
                HeadVerdict::NotUtf8
            } else {
                HeadVerdict::Unexpected(message)
            }
        }
        Err(other) => HeadVerdict::Unexpected(other.to_string()),
    };
    Outcome {
        verdict,
        taken: reads.taken(),
    }
}

fuzz_target!(|input: Input| {
    let (stream, cuts, answer) = match input {
        Input::Raw { bytes, cuts } => (bytes, cuts, None),
        Input::Answer {
            status,
            headers,
            after,
            cuts,
        } => {
            let mut stream = encode_head(&status, &headers);
            let head = stream.clone();
            stream.extend(after);
            (
                stream,
                cuts,
                Some((head, answer_accepted(&status, &headers))),
            )
        }
        Input::Size {
            delta,
            terminated,
            fill,
            after,
            cuts,
        } => {
            let mut stream = oversize_head(delta, terminated, fill);
            stream.extend(after);
            (stream, cuts, None)
        }
    };

    let whole = read(&stream, &[]);
    let split = read(&stream, &cuts);
    assert_eq!(whole, split, "the reads changed what was read");
    assert!(whole.taken <= MAX_HEAD_BYTES, "took {} bytes", whole.taken);

    let (verdict, taken) = judge_head(&stream);
    assert_eq!(
        whole,
        Outcome {
            verdict: verdict.clone(),
            taken
        },
        "the reader and the judge of NET-16 disagree"
    );

    if let HeadVerdict::Head(head) = &verdict {
        let text = String::from_utf8_lossy(head);
        let accepted = check_upgrade_response(&text, ACCEPT_KEY).is_ok();
        if let Some((sent, wanted)) = answer {
            assert_eq!(&sent, head, "the head is not what the answer wrote");
            assert_eq!(
                accepted, wanted,
                "RFC 6455 section 4.1 and the check disagree about {text:?}"
            );
        }
    }
});
