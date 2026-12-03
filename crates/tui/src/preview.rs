//! Showing a person a picture back to themselves, in the terminal.
//!
//! Two places draw one. A picture pasted or dropped on the box used to be only a marker,
//! `[Image #1]`, and the person had to trust that it was the screenshot they meant; a thumbnail
//! under the box shows it. And a vetting prompt about a picture used to give only the path of a
//! copy to open; where the terminal draws real pictures, the prompt draws it too.
//!
//! What is drawn is always bytes a person is about to be asked about, or handed over themselves.
//! Nothing here decides anything and nothing decoded here goes anywhere but the screen.
//!
//! The terminal is asked what it can draw once, at start-up ([`sense`]). Where it cannot be asked,
//! or `NO_COLOR` is set, or the picture will not decode, there is no picture and the screen is what
//! it was before. Inside tmux that includes a tmux whose `allow-passthrough` is not on: bravebot
//! does not turn it on, because that would start `tmux` ([`sense`]).
//!
//! # Decoding a picture nobody vouched for
//!
//! The bytes behind a vetting prompt are attacker-owned, and this decodes them in this process,
//! which holds the keys. That is the exposure `docs/specs/tools/vet-content.md` (VET-4) declined
//! for stripping a picture, and it is taken here knowingly, so what limits it is:
//!
//! - only PNG and JPEG are compiled in, both by memory-safe decoders;
//! - the size is read from the header, and a picture over [`MAX_PIXELS_PER_SIDE`] a side or
//!   [`MAX_ALLOC_BYTES`] of memory is refused before anything is allocated for it;
//! - the work happens on a thread of its own, so a slow decode does not stop the interface, a panic
//!   in a decoder is a missing picture rather than a crash, and only [`MAX_IN_FLIGHT`] run at once.
//!
//! None of that isolates the process the way a confined child would. There is no such child here.

use crate::theme;
use bravebot_agent::workspace::MAX_ATTACHMENT_BYTES;
use image::ImageFormat;
use ratatui::Frame;
use ratatui::layout::{Rect, Size};
use ratatui_image::picker::cap_parser::QueryStdioOptions;
use ratatui_image::{Image, Resize, picker::Picker, picker::ProtocolType, protocol::Protocol};
use std::ffi::OsStr;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// The tallest a thumbnail under the input box is, in rows.
pub const ROWS: u16 = 6;

/// The widest a thumbnail under the input box is, in columns.
pub const COLUMNS: u16 = 24;

/// The widest and tallest picture that is decoded, in pixels.
///
/// A picture is decoded here to be drawn and its pixels are then thrown away, so a file declaring
/// an enormous canvas is refused rather than allocated. Generous for a screenshot of a large
/// display.
const MAX_PIXELS_PER_SIDE: u32 = 8192;

/// The most memory the decoder may ask for.
const MAX_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

/// How many pictures are being decoded at once. A person pasting a fifth while four are still
/// decoding gets no thumbnail for it, which costs nothing: the marker is in the line.
const MAX_IN_FLIGHT: usize = 4;

static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// What the terminal can draw, or `None` where nothing is to be drawn.
static PICKER: OnceLock<Option<Picker>> = OnceLock::new();

/// Ask the terminal what it can draw, once.
///
/// Called after the colour query has finished and before any event is read. That order is not
/// incidental: the picker writes its questions to the terminal and reads the answers straight
/// off the tty, so it must not overlap the background-colour query (which does the same) and it
/// must not run once the event loop is reading, which would take the replies as keystrokes. A
/// terminal that answered no earlier question is not asked, so its timeout is not spent
/// ([`picker_for`]). What the picker reads that is not a reply is a key typed meanwhile, and it is
/// handed to the event reader in the order it was typed; the picker reads on this thread and stops
/// at its timeout, so no reader of the terminal is left behind it. On Windows it reads the
/// console's input records on this thread too, taking only those the console already holds and
/// stopping at the timeout, and hands the records that are not part of a reply to crossterm's
/// event queue in the order they were read, so keys typed there are kept as they are on Unix.
///
/// No `tmux` is started, whatever `TERM` and `TERM_PROGRAM` hold. ratatui-image 11.1.0 ran
/// `tmux set -p allow-passthrough on` here when either named tmux, found through the `PATH` and with
/// the whole environment, and it did not go through `bravebot_sandbox::programs::start`
/// (SANDBOX-30). The copy in `third_party/ratatui-image` has that start removed. It still detects
/// tmux and wraps its queries and pictures for it, so inside tmux a picture is drawn only where the
/// person has set `allow-passthrough` themselves; tmux drops the sequences otherwise and the screen
/// is what it was without pictures.
pub fn sense(terminal_answers: bool) {
    PICKER.get_or_init(|| {
        picker_for(terminal_answers, || {
            let term_program = std::env::var_os("TERM_PROGRAM");
            let mut typed = Vec::new();
            let picker = Picker::from_query_stdio_keeping_input(
                query_options(term_program.as_deref()),
                &mut typed,
            );
            crate::input::hand_back(&typed);
            picker.ok()
        })
    });
}

/// The picker for this terminal, asking it with `query` only where asking can be answered.
///
/// A terminal that answered no earlier query is given what the query would fall back to after
/// waiting out its timeout, without the wait, which would come before the first frame (#3846).
fn picker_for(terminal_answers: bool, query: impl FnOnce() -> Option<Picker>) -> Option<Picker> {
    // The same request that stills the colours stills the pictures: a person who asked for a
    // plain terminal has not asked for graphics.
    if theme::no_color() {
        return None;
    }
    if !terminal_answers {
        return Some(Picker::without_query());
    }
    query()
}

/// What the terminal is asked, given the `TERM_PROGRAM` it set.
///
/// Apple's Terminal prints the text of the Kitty graphics query at the top of the screen instead
/// of ignoring it, and it draws no protocol that query could find, so it is not sent there. The
/// rest of the exchange is, because the last question in it is what ends the wait for a reply.
///
/// The wait is [`GRAPHICS_QUERY_BOUND`] rather than the picker's two seconds. On Windows the
/// keyboard query reads nothing from the console and always reports an answer, so the graphics
/// query is asked there even where the console answers nothing, and its wait is all the time
/// before the first frame (#3846).
fn query_options(term_program: Option<&OsStr>) -> QueryStdioOptions {
    let mut options = QueryStdioOptions {
        timeout: GRAPHICS_QUERY_BOUND,
        ..QueryStdioOptions::default()
    };
    if crate::apple_terminal(term_program) {
        options.blacklist_protocols.push(ProtocolType::Kitty);
    }
    options
}

/// How long the graphics query waits for a terminal that answers nothing: the bound the keyboard
/// query has (`app::terminal::KEYBOARD_QUERY_BOUND`). The query ends with the device status
/// request, which a terminal answers whatever it draws, so the bound is spent only where nothing
/// answers.
const GRAPHICS_QUERY_BOUND: std::time::Duration = std::time::Duration::from_millis(500);

fn picker() -> Option<&'static Picker> {
    PICKER.get()?.as_ref()
}

fn is_real(protocol: ProtocolType) -> bool {
    !matches!(protocol, ProtocolType::Halfblocks)
}

/// Whether a thumbnail is drawn, given what the terminal draws and whether it is one that cannot
/// draw 24-bit colour ([`crate::depth::limited`]).
///
/// A picture in half blocks there is a scatter of squares in the wrong colours, which is worse
/// than no picture: the marker `[Image #1]` is in the line either way. A real graphics protocol is
/// drawn wherever the terminal answered for one, and every other terminal keeps its half blocks.
fn draws_a_thumbnail(protocol: ProtocolType, limited: bool) -> bool {
    is_real(protocol) || !limited
}

/// Whether a vetting prompt draws a picture of this media type, given what the terminal draws.
///
/// Only a real graphics protocol. A picture drawn in blocks of colour is too coarse to show small
/// or faint writing, which is what a person looking at it is looking for, and a screen that
/// looked at the picture without being able to show it would be false assurance. A PDF is never
/// drawn: it holds pages, and text that no page draws.
pub fn draws_in_a_vetting_prompt(protocol: Option<ProtocolType>, media: &str) -> bool {
    protocol.is_some_and(is_real) && matches!(media, "image/png" | "image/jpeg")
}

/// Where the bytes of a picture come from.
pub enum Source {
    /// Bytes already in hand, a paste.
    Bytes(Vec<u8>),
    /// A file, read on the thread that decodes it.
    File(PathBuf),
}

/// How large a picture is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The small thumbnail under the input box.
    Thumbnail,
    /// Up to this many columns by rows, for a prompt that gives the picture a screen of its own.
    Within(u16, u16),
}

impl Fit {
    fn size(self) -> Size {
        match self {
            Self::Thumbnail => Size::new(COLUMNS, ROWS),
            Self::Within(columns, rows) => Size::new(columns, rows),
        }
    }
}

/// A picture ready to draw at a fixed size.
pub struct Thumb {
    protocol: Protocol,
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let size = self.protocol.size();
        write!(f, "Thumb({}x{})", size.width, size.height)
    }
}

impl Thumb {
    /// How many columns it takes.
    pub fn width(&self) -> u16 {
        self.protocol.size().width
    }

    /// How many rows it takes.
    pub fn height(&self) -> u16 {
        self.protocol.size().height
    }

    /// Draw it in `area`, which must be at least as large as [`Thumb::width`] by [`Thumb::height`].
    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        frame.render_widget(Image::new(&self.protocol), area);
    }
}

/// A picture being made ready to draw, or made and ready, or given up on.
#[derive(Debug)]
pub struct Preview {
    state: State,
}

#[derive(Debug)]
enum State {
    Decoding(Receiver<Option<Thumb>>),
    Ready(Thumb),
    Nothing,
}

/// Held for as long as a decode runs, so the count comes back down on every way out of the thread.
struct InFlight;

impl InFlight {
    fn take() -> Option<Self> {
        let before = IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
        if before >= MAX_IN_FLIGHT {
            IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(Self)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Preview {
    /// Start making a picture from `source`, or give up at once where the terminal draws none.
    pub fn start(source: Source, fit: Fit) -> Self {
        let Some(picker) = picker() else {
            return Self::nothing();
        };
        Self::start_for(picker.clone(), crate::depth::limited(), source, fit)
    }

    /// [`Preview::start`] for a terminal that `limited` says cannot draw 24-bit colour.
    pub(crate) fn start_for(picker: Picker, limited: bool, source: Source, fit: Fit) -> Self {
        if !draws_a_thumbnail(picker.protocol_type(), limited) {
            return Self::nothing();
        }
        Self::start_with(picker, source, fit)
    }

    pub(crate) fn start_with(picker: Picker, source: Source, fit: Fit) -> Self {
        let Some(slot) = InFlight::take() else {
            return Self::nothing();
        };
        let (sent, received) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("picture-preview".into())
            .spawn(move || {
                let _slot = slot;
                let _ = sent.send(make(&picker, source, fit));
            });
        match spawned {
            Ok(_) => Self {
                state: State::Decoding(received),
            },
            Err(_) => Self::nothing(),
        }
    }

    /// No picture, and none coming.
    pub fn nothing() -> Self {
        Self {
            state: State::Nothing,
        }
    }

    /// A picture made already, for a test that has no terminal to ask.
    #[cfg(test)]
    pub(crate) fn ready(thumb: Thumb) -> Self {
        Self {
            state: State::Ready(thumb),
        }
    }

    /// Take a finished decode, if there is one. True when that changed what can be drawn.
    ///
    /// A thread that ended without answering, which is what a panic in a decoder looks like from
    /// here, is a picture that will not come.
    pub fn settle(&mut self) -> bool {
        let State::Decoding(received) = &self.state else {
            return false;
        };
        match received.try_recv() {
            Ok(Some(thumb)) => {
                self.state = State::Ready(thumb);
                true
            }
            Ok(None) | Err(TryRecvError::Disconnected) => {
                self.state = State::Nothing;
                false
            }
            Err(TryRecvError::Empty) => false,
        }
    }

    /// Whether a decode is still running.
    pub fn is_pending(&self) -> bool {
        matches!(self.state, State::Decoding(_))
    }

    /// The picture, once it is ready.
    pub fn thumb(&self) -> Option<&Thumb> {
        match &self.state {
            State::Ready(thumb) => Some(thumb),
            _ => None,
        }
    }
}

fn make(picker: &Picker, source: Source, fit: Fit) -> Option<Thumb> {
    let bytes = match source {
        Source::Bytes(bytes) => bytes,
        Source::File(path) => {
            let length = std::fs::metadata(&path).ok()?.len();
            if length > MAX_ATTACHMENT_BYTES as u64 {
                return None;
            }
            std::fs::read(path).ok()?
        }
    };
    thumbnail_with(picker, &bytes, fit)
}

/// A picture of `bytes` at `fit`, or `None` where they are not a PNG or JPEG within the limits.
pub(crate) fn thumbnail_with(picker: &Picker, bytes: &[u8], fit: Fit) -> Option<Thumb> {
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return None;
    }
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(reader.format()?, ImageFormat::Png | ImageFormat::Jpeg) {
        return None;
    }
    // The canvas a file declares is read from its header, and judged, before a pixel is allocated.
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 || width > MAX_PIXELS_PER_SIDE || height > MAX_PIXELS_PER_SIDE {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PIXELS_PER_SIDE);
    limits.max_image_height = Some(MAX_PIXELS_PER_SIDE);
    limits.max_alloc = Some(MAX_ALLOC_BYTES);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let protocol = picker
        .new_protocol(decoded, fit.size(), Resize::Fit(None))
        .ok()?;
    Some(Thumb { protocol })
}

/// What the terminal draws, for the prompt deciding whether to draw a picture at all.
pub fn protocol() -> Option<ProtocolType> {
    picker().map(Picker::protocol_type)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A terminal that answered no earlier query is not asked the graphics question, whose
    /// unanswered wait was two of the seconds before the first frame (#3846). One that answered is.
    #[test]
    fn a_terminal_that_answered_nothing_is_not_asked_about_graphics() {
        if theme::no_color() {
            return;
        }
        let mut asked = false;
        assert!(
            picker_for(false, || {
                asked = true;
                None
            })
            .is_some()
        );
        assert!(
            !asked,
            "the graphics query was asked of a terminal that answers nothing"
        );
        assert!(
            picker_for(true, || {
                asked = true;
                None
            })
            .is_none()
        );
        assert!(asked, "a terminal that answers was not asked");
    }

    /// Keys typed while the capability query waits are read with its replies. They are kept in
    /// the order typed, the replies are still read, and what is read after the last reply is all
    /// keys. The reading is ratatui-image's, in `third_party`, tested here since that crate runs no
    /// tests of its own in this workspace.
    #[test]
    fn keys_read_around_the_picker_replies_are_kept_in_order() {
        use ratatui_image::picker::{Replies, cap_parser::Response};
        let mut replies = Replies::default();
        replies.take(b"ab\x1b[?62;4c");
        replies.take(b"x\x1b[");
        replies.take(b"0nyz");
        assert!(replies.done());
        let (responses, typed) = replies.finish();
        assert_eq!(responses, vec![Response::Sixel]);
        assert_eq!(typed, b"abxyz");
    }

    /// A terminal that answers nothing: every byte the picker read is a key.
    #[test]
    fn keys_read_when_no_picker_reply_comes_are_all_kept() {
        use ratatui_image::picker::Replies;
        let mut replies = Replies::default();
        replies.take(b"hello\r");
        assert!(!replies.done());
        let (responses, typed) = replies.finish();
        assert!(responses.is_empty());
        assert_eq!(typed, b"hello\r");
    }

    /// The Windows reader reads console records: a reply arrives as key events carrying its
    /// characters, typed keys around and among them. The records that are no part of a reply are
    /// kept in the order read, the release of a reply's character goes with the reply, and a key
    /// that carries no character or a record that is no key event is kept. Rejects a reader that
    /// keeps the releases of a reply's characters, hands back a key whose release came after a
    /// reply character's, drops records that carry no character, or reorders what it keeps.
    #[test]
    fn console_records_read_around_the_picker_replies_are_kept_in_order() {
        use ratatui_image::picker::{ConsoleReplies, cap_parser::Response};
        let mut replies = ConsoleReplies::default();
        let reply = |replies: &mut ConsoleReplies, text: &str| {
            for unit in text.encode_utf16() {
                replies.key(true, 0, unit);
                replies.key(false, 0, unit);
            }
        };
        let a = u16::from(b'a');
        replies.key(true, 0x41, a); // 0
        replies.key(false, 0x41, a); // 1
        reply(&mut replies, "\x1b[?62;4"); // 2..=15
        let c = u16::from(b'c');
        let x = u16::from(b'x');
        replies.key(true, 0, c); // 16, the reply's last character
        replies.key(true, 0x58, x); // 17, typed before that character's release
        replies.key(false, 0, c); // 18
        replies.key(false, 0x58, x); // 19
        reply(&mut replies, "\x1b[0n"); // 20..=27
        replies.key(true, 0x26, 0); // 28, the up arrow
        replies.key(false, 0x26, 0); // 29
        replies.other(); // 30, say a focus event
        replies.key(true, 0x59, u16::from(b'y')); // 31
        assert!(replies.done());
        let (responses, kept) = replies.finish();
        assert_eq!(responses, vec![Response::Sixel]);
        assert_eq!(kept, vec![0, 1, 17, 19, 28, 29, 30, 31]);
    }

    /// A console that answers nothing: every record the picker read is kept.
    #[test]
    fn console_records_read_when_no_picker_reply_comes_are_all_kept() {
        use ratatui_image::picker::ConsoleReplies;
        let mut replies = ConsoleReplies::default();
        for unit in "hi\r".encode_utf16() {
            replies.key(true, 0, unit);
            replies.key(false, 0, unit);
        }
        assert!(!replies.done());
        let (responses, kept) = replies.finish();
        assert!(responses.is_empty());
        assert_eq!(kept, (0..6).collect::<Vec<_>>());
    }

    /// A solid-colour PNG, built here so no fixture file is needed.
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 60, 60, 255]))
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("a PNG encodes");
        out
    }

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbImage::from_pixel(width, height, image::Rgb([20, 120, 200]))
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Jpeg)
            .expect("a JPEG encodes");
        out
    }

    /// A picker that draws with `protocol`, as if the terminal had said it could.
    pub(crate) fn drawing_with(protocol: ProtocolType) -> Picker {
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(protocol);
        picker
    }

    #[test]
    fn a_wide_picture_is_fitted_inside_the_box_it_is_given() {
        let picker = Picker::halfblocks();
        let thumb = thumbnail_with(&picker, &png(1200, 300), Fit::Thumbnail).expect("decodes");
        assert!(thumb.width() <= COLUMNS, "{} columns", thumb.width());
        assert!(thumb.height() <= ROWS, "{} rows", thumb.height());
        assert!(thumb.width() > 0 && thumb.height() > 0);

        let large = thumbnail_with(&picker, &png(1200, 300), Fit::Within(60, 20)).expect("decodes");
        assert!(large.width() > COLUMNS, "{} columns", large.width());
        assert!(large.width() <= 60 && large.height() <= 20);
    }

    /// A terminal that cannot draw 24-bit colour and draws no real picture is given no thumbnail,
    /// since half blocks there are the wrong colours. Rejects drawing them anyway, and also
    /// rejects withholding a real protocol or withholding half blocks from a terminal that draws
    /// colour.
    #[test]
    fn half_blocks_are_not_drawn_where_the_terminal_cannot_draw_their_colours() {
        assert!(!draws_a_thumbnail(ProtocolType::Halfblocks, true));
        assert!(draws_a_thumbnail(ProtocolType::Halfblocks, false));
        for real in [
            ProtocolType::Kitty,
            ProtocolType::Iterm2,
            ProtocolType::Sixel,
        ] {
            assert!(draws_a_thumbnail(real, true), "{real:?}");
            assert!(draws_a_thumbnail(real, false), "{real:?}");
        }
    }

    /// A preview started for such a terminal is not decoding and will not produce a picture,
    /// where one started for a terminal that draws colour is. Rejects a gate that is not on the
    /// path a pasted or dropped picture takes.
    #[test]
    fn a_preview_for_a_terminal_that_cannot_draw_block_colours_makes_no_picture() {
        let blocks = || Picker::halfblocks();
        let limited =
            Preview::start_for(blocks(), true, Source::Bytes(png(64, 64)), Fit::Thumbnail);
        assert!(!limited.is_pending() && limited.thumb().is_none());

        let plain = Preview::start_for(blocks(), false, Source::Bytes(png(64, 64)), Fit::Thumbnail);
        assert!(plain.is_pending());

        let real = Preview::start_for(
            drawing_with(ProtocolType::Kitty),
            true,
            Source::Bytes(png(64, 64)),
            Fit::Thumbnail,
        );
        assert!(real.is_pending());
    }

    #[test]
    fn a_jpeg_is_drawn_as_well() {
        let picker = Picker::halfblocks();
        assert!(thumbnail_with(&picker, &jpeg(300, 200), Fit::Thumbnail).is_some());
    }

    #[test]
    fn bytes_that_are_not_a_picture_give_no_thumbnail() {
        let picker = Picker::halfblocks();
        assert!(thumbnail_with(&picker, b"definitely not a picture", Fit::Thumbnail).is_none());
        assert!(thumbnail_with(&picker, &[], Fit::Thumbnail).is_none());
    }

    #[test]
    fn a_picture_declaring_a_huge_canvas_is_refused_before_it_is_allocated() {
        let picker = Picker::halfblocks();
        // 20000 x 1 is well past the per-side limit; a one-colour PNG of it is small on disk,
        // which is exactly the shape of file the limit is for.
        assert!(thumbnail_with(&picker, &png(20_000, 1), Fit::Thumbnail).is_none());
        assert!(thumbnail_with(&picker, &png(1, 20_000), Fit::Thumbnail).is_none());
        // Just inside the limit still draws.
        assert!(thumbnail_with(&picker, &png(MAX_PIXELS_PER_SIDE, 1), Fit::Thumbnail).is_some());
    }

    #[test]
    fn a_file_over_the_attachment_size_is_not_read_for_a_picture() {
        let picker = Picker::halfblocks();
        let big = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        assert!(thumbnail_with(&picker, &big, Fit::Thumbnail).is_none());
    }

    #[test]
    fn a_format_that_is_not_compiled_in_is_not_drawn() {
        let picker = Picker::halfblocks();
        assert!(thumbnail_with(&picker, b"GIF89a\x01\x00\x01\x00", Fit::Thumbnail).is_none());
    }

    #[test]
    fn only_a_real_graphics_protocol_draws_in_a_vetting_prompt() {
        for real in [
            ProtocolType::Kitty,
            ProtocolType::Iterm2,
            ProtocolType::Sixel,
        ] {
            assert!(
                draws_in_a_vetting_prompt(Some(real), "image/png"),
                "{real:?}"
            );
            assert!(
                draws_in_a_vetting_prompt(Some(real), "image/jpeg"),
                "{real:?}"
            );
        }
        assert!(!draws_in_a_vetting_prompt(
            Some(ProtocolType::Halfblocks),
            "image/png"
        ));
        assert!(!draws_in_a_vetting_prompt(None, "image/png"));
    }

    #[test]
    fn a_pdf_and_the_formats_not_compiled_in_are_never_drawn_in_a_vetting_prompt() {
        for media in ["application/pdf", "image/gif", "image/webp", ""] {
            assert!(
                !draws_in_a_vetting_prompt(Some(ProtocolType::Kitty), media),
                "{media}"
            );
        }
    }

    #[test]
    fn a_decode_that_panics_is_a_missing_picture_and_not_a_crash() {
        let (sent, received) = mpsc::channel::<Option<Thumb>>();
        let worker = std::thread::spawn(move || {
            let _sent = sent;
            panic!("a decoder gave way");
        });
        assert!(worker.join().is_err());
        let mut preview = Preview {
            state: State::Decoding(received),
        };
        assert!(preview.is_pending());
        assert!(!preview.settle());
        assert!(!preview.is_pending());
        assert!(preview.thumb().is_none());
    }

    /// What goes to the terminal for a given `TERM_PROGRAM`, as the picker writes it.
    fn query_for(term_program: Option<&str>) -> String {
        ratatui_image::picker::cap_parser::Parser::query(
            false,
            query_options(term_program.map(OsStr::new)),
        )
    }

    /// Apple's Terminal prints the Kitty query as text, so it is not sent there, while the question
    /// that ends the exchange still is. The terminals that answer it are asked as before.
    #[test]
    fn apple_terminal_is_not_sent_the_kitty_query_and_other_terminals_are() {
        let apple = query_for(Some("Apple_Terminal"));
        assert!(!apple.contains("_G"), "{apple:?}");
        assert!(apple.ends_with("\x1b[5n"), "{apple:?}");

        for other in [Some("iTerm.app"), Some("ghostty"), Some("WezTerm"), None] {
            let query = query_for(other);
            assert!(query.contains("\x1b_Gi=31,"), "{other:?}: {query:?}");
            assert!(query.ends_with("\x1b[5n"), "{other:?}: {query:?}");
        }
    }

    /// INPUT-52: the graphics query waits at most 500 ms for a terminal that answers nothing, as the
    /// keyboard query does. Rejects the picker's default two seconds, which on Windows, where the
    /// graphics query is always asked, came before every first frame on a console that answers
    /// nothing.
    #[test]
    fn the_graphics_query_waits_no_longer_than_the_keyboard_query() {
        for term_program in [Some("Apple_Terminal"), Some("iTerm.app"), None] {
            let options = query_options(term_program.map(OsStr::new));
            assert_eq!(
                options.timeout,
                std::time::Duration::from_millis(500),
                "{term_program:?}"
            );
        }
    }

    #[test]
    fn a_decode_that_finishes_is_taken_once_and_reported() {
        let picker = Picker::halfblocks();
        let mut preview = Preview::start_with(picker, Source::Bytes(png(64, 64)), Fit::Thumbnail);
        for _ in 0..500 {
            if preview.settle() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(preview.thumb().is_some(), "the decode never finished");
        assert!(!preview.settle(), "a settled preview reported a change");
    }

    #[test]
    fn a_file_that_will_not_decode_settles_to_nothing() {
        let picker = Picker::halfblocks();
        let mut preview = Preview::start_with(
            picker,
            Source::File(PathBuf::from("/nonexistent/bravebot-picture.png")),
            Fit::Thumbnail,
        );
        for _ in 0..500 {
            preview.settle();
            if !preview.is_pending() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!preview.is_pending() && preview.thumb().is_none());
    }
}
