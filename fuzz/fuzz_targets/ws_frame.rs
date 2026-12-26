//! `bravebot_net::websocket::read_frame_from`: the frames a WebSocket peer sends.
//!
//! An input is raw bytes, or frames built from fields that need not be a frame the protocol allows
//! (reserved bits, a reserved opcode, the wrong masking, a long or fragmented control frame, a length field that states
//! more than is sent or more than a cap), cut into reads. Each frame is read as a server reads a
//! client's or a client reads a server's, with a message cap and a count of bytes already held that
//! the input chooses. What it must give is decided by `bravebot_fuzz::ws::judge`, which follows
//! RFC 6455 sections 5.1, 5.2 and 5.5 and NET-16 and shares no code with the parser.
//!
//! Properties, and where each comes from:
//!
//! - Nothing panics: a panic ends a release build (`panic = "abort"`).
//! - A frame is refused for a reserved bit, for a reserved opcode, for the wrong masking, for a
//!   fragmented control frame
//!   or for a control frame that states over 125 bytes if and only if the judge says it is invalid
//!   (RFC 6455 sections 5.1, 5.2, 5.5; NET-16), with the cause the judge names, and a frame the
//!   judge accepts is returned with its payload unmasked.
//! - A frame that states more than 16 MiB, or a data frame that would take the message past the cap
//!   given, is refused from its length field (NET-16), and a refusal reads no more bytes than the
//!   judge says it needs, so no mask or payload byte is read for it.
//! - The allocation stays under a sixteenth of the frame limit, whatever a frame states: a payload
//!   is allocated as it arrives (NET-16, `read_payload`). The target registers the counting
//!   allocator and checks that it is registered.
//! - Cutting the stream into reads changes neither what is returned nor how many bytes are taken.

#![no_main]
#![forbid(unsafe_code)]

use arbitrary::Arbitrary;
use bravebot_fuzz::allocation::{Counting, counting, peak_growth};
use bravebot_fuzz::splits::pieces;
use bravebot_fuzz::ws::{
    Frame, MAX_FRAME_BYTES, MAX_MESSAGE_BYTES, Reads, Refusal, Verdict, judge,
};
use bravebot_net::websocket::{FramePeer, Room, WsError, read_frame_from};
use libfuzzer_sys::fuzz_target;
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most a stream may make the reader allocate: a sixteenth of the frame limit. A stream here is
/// a few kibibytes and a payload is read in pieces of 64 KiB, so a reader that follows what arrives
/// stays far below it, and one that allocates for a stated length of a few mebibytes goes past it.
const ALLOCATION_LIMIT: usize = MAX_FRAME_BYTES as usize / 16;

/// The most frames read from one stream.
const MOST_FRAMES: usize = 64;

#[derive(Arbitrary, Debug, Clone, Copy)]
enum Limit {
    Frame,
    Message,
    Small(u16),
    Any(u64),
}

#[derive(Arbitrary, Debug, Clone, Copy)]
enum Held {
    Nothing,
    Short(u16),
    /// Next to the cap, a few bytes either side.
    AtMost(i8),
    Any(u64),
}

#[derive(Arbitrary, Debug)]
enum Stream {
    Raw(Vec<u8>),
    Frames(Vec<Frame>),
}

#[derive(Arbitrary, Debug)]
struct Input {
    /// Whether the frames come from a client, which a server reads, and so must be masked.
    from_client: bool,
    limit: Limit,
    held: Held,
    stream: Stream,
    cuts: Vec<u8>,
}

/// What the reader did with one frame, and how many bytes of the stream it took.
#[derive(Debug, PartialEq, Eq)]
struct Step {
    verdict: Verdict,
    taken: usize,
}

fn verdict_of(result: Result<Option<(bool, u8, Vec<u8>)>, WsError>) -> Verdict {
    match result {
        Ok(Some((true, 0xFF, payload))) if payload.is_empty() => Verdict::Eof,
        Ok(Some((fin, opcode, payload))) => Verdict::Frame {
            fin,
            opcode,
            payload,
        },
        Ok(None) => Verdict::Unexpected("a timeout".to_string()),
        Err(WsError::Closed) => Verdict::Truncated,
        // A frame the protocol forbids ends the connection, so the reader reports it as a protocol
        // violation, which a voice session does not retry (NET-16). A size cap is an I/O refusal.
        Err(WsError::Protocol(message)) => {
            let causes = [
                ("reserved bits", Refusal::Reserved),
                ("masked frame from the server", Refusal::MaskedFromServer),
                (
                    "unmasked frame from the client",
                    Refusal::UnmaskedFromClient,
                ),
                ("fragmented control frame", Refusal::FragmentedControl),
                ("control frame longer than 125", Refusal::LongControl),
                ("reserved opcode", Refusal::ReservedOpcode),
            ];
            causes
                .into_iter()
                .find(|(text, _)| message.contains(text))
                .map_or(Verdict::Unexpected(message), |(_, cause)| {
                    Verdict::Refused(cause)
                })
        }
        Err(WsError::Io(message)) => {
            let causes = [
                ("frame exceeds size cap", Refusal::FrameCap),
                ("message exceeds size cap", Refusal::MessageCap),
            ];
            causes
                .into_iter()
                .find(|(text, _)| message.contains(text))
                .map_or(Verdict::Unexpected(message), |(_, cause)| {
                    Verdict::Refused(cause)
                })
        }
        Err(other) => Verdict::Unexpected(other.to_string()),
    }
}

/// Read frames from `stream` in the reads `cuts` makes of it, until one is not a frame.
fn read_all(stream: &[u8], cuts: &[u8], from_client: bool, room: Room) -> Vec<Step> {
    let peer = if from_client {
        FramePeer::Client
    } else {
        FramePeer::Server
    };
    let mut reads = Reads::new(pieces(stream, cuts));
    let mut steps = Vec::new();
    for _ in 0..MOST_FRAMES {
        let before = reads.taken();
        let verdict = verdict_of(read_frame_from(
            &mut reads,
            peer,
            false,
            Duration::from_secs(15),
            room,
        ));
        let taken = reads.taken() - before;
        let frame = matches!(verdict, Verdict::Frame { .. });
        steps.push(Step { verdict, taken });
        if !frame {
            break;
        }
    }
    steps
}

/// What the judge says reading the same frames must give.
fn expected(stream: &[u8], from_client: bool, room: Room) -> Vec<Step> {
    let (held, most) = (room.held as u64, room.most as u64);
    let mut rest = stream;
    let mut steps = Vec::new();
    for _ in 0..MOST_FRAMES {
        let (verdict, taken) = judge(rest, from_client, held, most);
        let frame = matches!(verdict, Verdict::Frame { .. });
        steps.push(Step { verdict, taken });
        if !frame {
            break;
        }
        rest = &rest[taken..];
    }
    steps
}

fuzz_target!(|input: Input| {
    // Without this a reader that allocates for a stated length passes, since the peak reads zero.
    assert!(
        counting(),
        "the counting allocator is not the global allocator"
    );

    let most = match input.limit {
        Limit::Frame => MAX_FRAME_BYTES,
        Limit::Message => MAX_MESSAGE_BYTES,
        Limit::Small(n) => u64::from(n),
        Limit::Any(n) => n,
    };
    let held = match input.held {
        Held::Nothing => 0,
        Held::Short(n) => u64::from(n),
        Held::AtMost(delta) => most
            .min(MAX_FRAME_BYTES)
            .saturating_add_signed(i64::from(delta)),
        Held::Any(n) => n,
    };
    let room = Room {
        held: usize::try_from(held).unwrap_or(usize::MAX),
        most: usize::try_from(most).unwrap_or(usize::MAX),
    };
    let stream = match &input.stream {
        Stream::Raw(bytes) => bytes.clone(),
        Stream::Frames(frames) => frames.iter().flat_map(|frame| frame.encode(most)).collect(),
    };

    let (whole, whole_peak) = peak_growth(|| read_all(&stream, &[], input.from_client, room));
    let (split, split_peak) =
        peak_growth(|| read_all(&stream, &input.cuts, input.from_client, room));
    assert_eq!(whole, split, "the reads changed what was read");
    for peak in [whole_peak, split_peak] {
        assert!(
            peak < ALLOCATION_LIMIT,
            "reading {} bytes made the reader allocate {peak}",
            stream.len()
        );
    }
    assert_eq!(
        whole,
        expected(&stream, input.from_client, room),
        "the reader and the judge of RFC 6455 and NET-16 disagree"
    );
});
