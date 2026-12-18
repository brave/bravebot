//! Reading a file dropped onto a line whose argument reaches a planner that cannot read.
//!
//! The point of these is not that a file can be read. It is where the read happens and on whose
//! authority: before the planner's policy exists, under one holding `FileRead` alone, with the path
//! fixed by the gesture. A planner asked a question holds `WebFetch` and nothing else, so a test
//! here that only checked the bytes came back would pass just as well against a read the planner
//! did itself, which is the thing that must never happen.

use bravebot_agent::attached::{self, Carried};
use bravebot_agent::turn::Attachment;
use bravebot_agent::workspace::Workspace;
use bravebot_core::capability::Capability;
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::trust::TrustStore;
use std::path::PathBuf;

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("bravebot-attached-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The two bytes a PNG starts with, which is all any of this reads.
const PIXELS: [u8; 2] = [0x89, 0x50];

fn dropped(path: &str) -> Vec<Attachment> {
    vec![Attachment {
        path: path.to_string(),
        media: "image/png".to_string(),
    }]
}

/// The bytes are what the request can hold, so a marker standing for a picture has to come back as
/// something a message can carry. A name would leave the planner told which file to look at and
/// unable to look at it, which is the whole defect for a request with no tools in it.
#[test]
fn a_dropped_picture_comes_back_as_the_bytes_a_request_can_hold() {
    let scratch = Scratch::new("carried");
    std::fs::write(scratch.path.join("shot.png"), PIXELS).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let carried = attached::read(
        &workspace,
        &dropped("shot.png"),
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect("a dropped picture is read");

    assert_eq!(
        carried,
        vec![Carried::Shown {
            path: "shot.png".to_string(),
            uri: "data:image/png;base64,iVA=".to_string(),
        }]
    );
}

/// Dropping the file is the grant, and the grant is recorded before the read: a rule on the file
/// beats whatever covers the directory around it (DROP-2). Asserted against a directory the person
/// declined, because that is the case a vouch recorded after the read, or not at all, gets wrong:
/// the bytes would come back described rather than shown and a picture would reach the planner as a
/// sentence about a picture.
#[test]
fn a_dropped_picture_is_shown_even_from_a_directory_nobody_vouched_for() {
    let scratch = Scratch::new("distrusted");
    std::fs::write(scratch.path.join("shot.png"), PIXELS).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let mut trust = TrustStore::new(&scratch.path);
    trust.distrust("");
    let mut sink = RecordingSink::new();

    let carried = attached::read(&workspace, &dropped("shot.png"), &mut trust, &mut sink)
        .expect("a dropped picture is read");

    assert!(
        matches!(carried.as_slice(), [Carried::Shown { .. }]),
        "the drop did not vouch for the file: {carried:?}"
    );
}

/// The read is gated and named in the trail, which is the property that makes doing it here rather
/// than in the planner worth anything. A read that reached the bytes without the gate would leave a
/// request carrying a picture that no line of the trail accounts for.
#[test]
fn reading_a_dropped_picture_is_gated_and_named_in_the_trail() {
    let scratch = Scratch::new("trail");
    std::fs::write(scratch.path.join("shot.png"), PIXELS).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    attached::read(
        &workspace,
        &dropped("shot.png"),
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect("a dropped picture is read");

    assert!(
        sink.events().iter().any(|event| matches!(
            event,
            Event::GatePassed { gate: "precommit", detail } if detail.contains("dropped_0")
        )),
        "the path was not precommitted before the read: {:?}",
        sink.events()
    );
    assert!(
        sink.events().iter().any(|event| matches!(
            event,
            Event::Observed {
                capability: Capability::FileRead,
                ..
            }
        )),
        "the read was not named in the trail: {:?}",
        sink.events()
    );
}

/// A drop comes from wherever somebody dragged it from, which is rarely inside the project
/// (DROP-3). Confining this read would refuse the ordinary case, and what makes reaching out sound
/// is that a gesture put the path there rather than where the file sits.
#[test]
fn a_picture_dropped_from_outside_the_workspace_is_read_all_the_same() {
    let elsewhere = Scratch::new("elsewhere");
    std::fs::write(elsewhere.path.join("shot.png"), PIXELS).unwrap();
    let scratch = Scratch::new("here");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let outside = elsewhere
        .path
        .join("shot.png")
        .to_string_lossy()
        .to_string();
    let carried = attached::read(
        &workspace,
        &dropped(&outside),
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect("a dropped picture is carried wherever it came from");

    assert!(
        matches!(carried.as_slice(), [Carried::Shown { .. }]),
        "a drop from outside the workspace was refused: {carried:?}"
    );
}

/// The request is not assembled from a file that could not be read. A failure swallowed here would
/// send the line with its marker still in it, which is the defect this whole path exists to end.
#[test]
fn a_picture_that_is_not_there_fails_rather_than_being_carried_as_nothing() {
    let scratch = Scratch::new("missing");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let error = attached::read(
        &workspace,
        &dropped("gone.png"),
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect_err("a file that is not there cannot be carried");

    assert!(
        error.to_string().contains("gone.png"),
        "the failure did not say which file: {error}"
    );
}

/// Every line is read through here and nearly none of them dropped anything, so the empty case is
/// the common one. A policy needs routing to precommit, so one begun for no files would be refused
/// and every question anybody asked would fail.
#[test]
fn a_line_that_dropped_nothing_reads_nothing_and_asks_nobody() {
    let scratch = Scratch::new("nothing");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let carried = attached::read(
        &workspace,
        &[],
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect("a line that dropped nothing is not a failure");

    assert!(carried.is_empty(), "something was carried: {carried:?}");
    assert!(
        sink.events().is_empty(),
        "a trail was written for a line that dropped nothing: {:?}",
        sink.events()
    );
}

/// The markers in a line number the files it named, so a planner reading `[Image #2]` counts to the
/// second part of the message. Out of order, it would be told about the wrong picture.
#[test]
fn two_dropped_pictures_come_back_in_the_order_their_markers_number_them() {
    let scratch = Scratch::new("two");
    std::fs::write(scratch.path.join("first.png"), PIXELS).unwrap();
    std::fs::write(scratch.path.join("second.png"), [0x89u8, 0x51]).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let carried = attached::read(
        &workspace,
        &[
            Attachment {
                path: "first.png".to_string(),
                media: "image/png".to_string(),
            },
            Attachment {
                path: "second.png".to_string(),
                media: "image/png".to_string(),
            },
        ],
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect("both are read");

    let paths: Vec<_> = carried
        .iter()
        .map(|one| match one {
            Carried::Shown { path, .. } | Carried::Described { path, .. } => path.as_str(),
        })
        .collect();
    assert_eq!(paths, ["first.png", "second.png"]);
}

/// The rule the drop recorded comes back with the bytes, because it is the person's rule and not
/// the request's: DROP-2 makes the file readable and editable for the rest of the session, and a
/// rule left inside the policy that recorded it goes when that policy finishes. Asserted against a
/// directory the person declined, so the rule can only have come from the drop, and the directory
/// is checked as well: a drop that trusted the tree around the file would pass the first assertion
/// while granting far more than the gesture did.
#[test]
fn a_drop_records_its_rule_in_the_callers_map() {
    let scratch = Scratch::new("outlives");
    std::fs::write(scratch.path.join("shot.png"), PIXELS).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let mut trust = TrustStore::new(&scratch.path);
    trust.distrust("");
    let mut sink = RecordingSink::new();

    attached::read(&workspace, &dropped("shot.png"), &mut trust, &mut sink)
        .expect("a dropped picture is read");

    assert!(
        trust.is_trusted("shot.png"),
        "the rule the drop recorded did not outlive the read: {:?}",
        trust.rules().collect::<Vec<_>>()
    );
    assert!(
        !trust.is_trusted(""),
        "the drop trusted the directory around the file: {:?}",
        trust.rules().collect::<Vec<_>>()
    );
}

/// A drop somewhere in the line that could not be read fails the request, and the rules the drops
/// before it recorded stay. Each one is a separate gesture and a separate grant: taking the first
/// back because a second file was moved between the drag and the Enter would leave the person
/// dragging a file they already dropped. The order is what makes this checkable, so the failing
/// drop is the second one.
#[test]
fn a_drop_before_one_that_could_not_be_read_keeps_its_rule() {
    let scratch = Scratch::new("half-read");
    std::fs::write(scratch.path.join("first.png"), PIXELS).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");

    let mut trust = TrustStore::new(&scratch.path);
    trust.distrust("");
    let mut sink = RecordingSink::new();

    attached::read(
        &workspace,
        &[
            Attachment {
                path: "first.png".to_string(),
                media: "image/png".to_string(),
            },
            Attachment {
                path: "gone.png".to_string(),
                media: "image/png".to_string(),
            },
        ],
        &mut trust,
        &mut sink,
    )
    .expect_err("a file that is not there cannot be carried");

    assert!(
        trust.is_trusted("first.png"),
        "the rule the first drop recorded went with the failure: {:?}",
        trust.rules().collect::<Vec<_>>()
    );
}

/// DROP-11. The path goes in a text part before the bytes, because the marker in the line is
/// `[Image #1]` and nothing else in the request says which file it stood for. Bytes alone leave a
/// planner that was told to look at a dropped file unable to name it or read it.
///
/// The order is asserted, not just the presence of both: a path after the bytes is a path attached
/// to whatever part follows, and on a line that dropped two files it would name the wrong one.
#[test]
fn a_dropped_picture_is_carried_with_its_path_named_before_the_bytes() {
    use bravebot_aichat::protocol::Part;

    let carried = Carried::Shown {
        path: "shot.png".to_string(),
        uri: "data:image/png;base64,iVA=".to_string(),
    };

    let parts = carried.parts();
    assert_eq!(
        parts.len(),
        2,
        "a shown drop is a path and its bytes: {parts:?}"
    );
    match &parts[0] {
        Part::Text { text } => assert_eq!(text, "Dropped file: shot.png"),
        other => panic!("the path did not come first: {other:?}"),
    }
    match &parts[1] {
        Part::ImageUrl { image_url } => {
            assert_eq!(image_url.url, "data:image/png;base64,iVA=")
        }
        other => panic!("the bytes did not follow the path: {other:?}"),
    }
}

/// DROP-11, the other half. A file the kernel would not show is one sentence, which already names
/// the path, so nothing adds a second mention of it and no part claims bytes that were withheld.
#[test]
fn a_withheld_drop_is_the_sentence_naming_it_and_no_bytes() {
    use bravebot_aichat::protocol::Part;

    let parts = Carried::Described {
        path: "shot.png".to_string(),
        said: "a picture, 2 bytes".to_string(),
    }
    .parts();

    assert_eq!(parts.len(), 1, "a withheld drop carried bytes: {parts:?}");
    match &parts[0] {
        Part::Text { text } => {
            assert_eq!(
                text,
                "shot.png could not be shown to you.\n\na picture, 2 bytes"
            );
            assert_eq!(
                text.matches("shot.png").count(),
                1,
                "the path is named twice: {text}"
            );
        }
        other => panic!("a withheld drop is a sentence: {other:?}"),
    }
}

/// A PNG of `width` by `height` that does not compress, so its length is close to its pixel count.
fn noise_png(width: u32, height: u32) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let picture = image::RgbImage::from_fn(width, height, |_, _| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        image::Rgb([bytes[0], bytes[3], bytes[6]])
    });
    let mut out = Vec::new();
    picture
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encode the picture");
    out
}

/// DROP-4. A picture over the attachment cap comes back shown, scaled to a PNG that a request can
/// hold, where it used to fail the turn.
#[test]
fn a_dropped_picture_over_the_cap_comes_back_shown_and_smaller() {
    use base64::Engine;
    let scratch = Scratch::new("over-the-cap");
    let bytes = noise_png(4000, 1000);
    assert!(bytes.len() > bravebot_agent::workspace::MAX_ATTACHMENT_BYTES);
    std::fs::write(scratch.path.join("big.png"), &bytes).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let carried = attached::read(
        &workspace,
        &dropped("big.png"),
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect("a picture over the cap is scaled and carried");

    let [Carried::Shown { uri, .. }] = carried.as_slice() else {
        panic!("the scaled picture was not shown: {carried:?}");
    };
    let (_, encoded) = uri.split_once(";base64,").expect("a base64 data URI");
    let scaled = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("valid base64");
    assert!(uri.starts_with("data:image/png;base64,"));
    assert!(scaled.len() < bytes.len());
    assert!(scaled.len() <= bravebot_agent::workspace::MAX_ATTACHMENT_BYTES);
    let decoded = image::load_from_memory(&scaled).expect("the carried bytes decode");
    assert_eq!(decoded.width(), bravebot_agent::picture::DOWNSCALED_SIDE);
}

/// A file over the cap that no decoder reads is still refused, and the turn does not go on without
/// it.
#[test]
fn a_dropped_picture_over_the_cap_that_will_not_decode_still_fails() {
    let scratch = Scratch::new("corrupt");
    let broken = vec![0u8; bravebot_agent::workspace::MAX_ATTACHMENT_BYTES + 1];
    std::fs::write(scratch.path.join("broken.png"), broken).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut sink = RecordingSink::new();

    let error = attached::read(
        &workspace,
        &dropped("broken.png"),
        &mut TrustStore::new(&scratch.path),
        &mut sink,
    )
    .expect_err("bytes that are no picture are not carried");

    assert!(
        error.to_string().contains("MiB"),
        "the failure did not name the limit: {error}"
    );
}

/// A dropped PDF that needs a password is refused while the line is being read, which is before the
/// request that would have carried it exists, so a side question or a manifest run fails with the
/// file named and nothing is sent in its place. The rule the drop recorded stays, as it does for any
/// other file that would not open.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_dropped_pdf_that_needs_a_password_is_refused_before_any_request_on_a_side_question() {
    let scratch = Scratch::new("locked-pdf");
    let locked = "%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R /Encrypt << /Filter /Standard /V 2 /R 3 /Length 128 /O <0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20> /U <756fab58ab21490181e010c0b6976f0200000000000000000000000000000000> /P -44 >> /ID [<404142434445464748494a4b4c4d4e4f> <404142434445464748494a4b4c4d4e4f>] >>\nstartxref\n0\n%%EOF\n";
    std::fs::write(scratch.path.join("locked.pdf"), locked).unwrap();
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let mut trust = TrustStore::new(&scratch.path);
    let mut sink = RecordingSink::new();

    let error = attached::read(
        &workspace,
        &[Attachment {
            path: "locked.pdf".to_string(),
            media: "application/pdf".to_string(),
        }],
        &mut trust,
        &mut sink,
    )
    .expect_err("a PDF that needs a password is not carried");

    let said = error.to_string();
    assert!(
        said.contains("locked.pdf"),
        "the failure did not say which file: {said}"
    );
    assert!(
        said.contains("needs a password"),
        "the failure did not say why: {said}"
    );
    assert!(
        trust.is_trusted("locked.pdf"),
        "the rule the drop recorded went with the failure: {:?}",
        trust.rules().collect::<Vec<_>>()
    );
}
