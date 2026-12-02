//! What a trust says about names an NTFS volume holds apart, and what a refusal says about every
//! name it joins (TRUST-2, #4002).
//!
//! The map folds case with [`fold_simple`] for a trust, and with that and [`fold_case`] for a
//! refusal, and is told only whether the volume folds. Which characters the volume joins is the
//! volume's own table, so each test asks it: a file is made for every character below U+10000 and a
//! character whose file already exists is read back to say which character made it. A control
//! requires the volume to open `\u{e9}` as `\u{c9}`, so a table that joins nothing is a
//! measurement and not a probe that sees no fold outside ASCII. The tests run on Windows only, which
//! is where CI measures NTFS (`Awkward names on Windows`).

#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../test-support/volume_folds.rs"]
mod volume_folds;

use bravebot_agent::workspace::{Workspace, trust_store};
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Integrity;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::trust::{TrustStore, fold_simple};
use bravebot_core::value::Labelled;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Each character the volume opens as another, with the lowest-numbered character it was found to be
/// the same file as.
fn volume_classes() -> &'static BTreeMap<char, char> {
    static CLASSES: OnceLock<BTreeMap<char, char>> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let classes = volume_folds::classes_the_volume_opens_as_one_file(directory.path());
        let mut sizes: BTreeMap<char, usize> = BTreeMap::new();
        for first in classes.values() {
            *sizes.entry(*first).or_default() += 1;
        }
        println!(
            "the volume opens {} characters below U+10000 as another one, in {} classes of at most {} characters",
            classes.len(),
            sizes.len(),
            sizes.values().max().copied().unwrap_or(0)
        );
        classes
    })
}

fn the_volume_joins(one: char, other: char) -> bool {
    let classes = volume_classes();
    matches!((classes.get(&one), classes.get(&other)), (Some(a), Some(b)) if a == b)
}

/// The control of every test here: the volume opens `a` as `A` and `\u{e9}` as `\u{c9}`.
fn the_volume_folds_beyond_ascii() {
    assert!(
        the_volume_joins('a', 'A') && the_volume_joins('\u{e9}', '\u{c9}'),
        "the volume does not open a as A and e acute as E acute, so this is not the NTFS fold the test measures"
    );
}

fn routing() -> Routing {
    let mut routing = Routing::new();
    routing.insert_trusted("task", "read a file");
    routing
}

/// A trust written for one name decides a file with another name that the volume does not open as
/// the first: `\u{17f}rc/a.md` is a file of its own on NTFS, and a trust of `src/a.md` labels a read
/// of it trusted, though nobody vouched for it. This is the cost TRUST-2 records for the three
/// characters the one-letter fold joins with an ASCII letter and NTFS does not.
///
/// A change that makes a trust compare names as NTFS does fails this test, and has to change the
/// Known cost in TRUST-2 with it.
#[test]
fn a_trust_for_one_name_labels_a_file_ntfs_holds_apart_from_it_as_trusted() {
    the_volume_folds_beyond_ascii();
    for (vouched, lookalike, character) in [
        ("src/a.md", "\u{17f}rc/a.md", "U+017F"),
        ("inc/a.md", "\u{131}nc/a.md", "U+0131"),
        ("kit/a.md", "\u{212a}it/a.md", "U+212A"),
    ] {
        let directory = tempfile::tempdir().expect("a temporary directory");
        for (name, text) in [(vouched, "vouched"), (lookalike, "not vouched")] {
            let path = directory.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(directory.path().join(vouched)).unwrap(),
            "vouched",
            "{character}: the volume opened {lookalike} as {vouched}, so they are one name here"
        );
        let workspace = Workspace::new(directory.path()).expect("workspace");
        let mut trust = trust_store(workspace.root());
        assert!(
            trust.folds_case(),
            "the map was not told the volume folds case"
        );
        trust.trust(vouched);

        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing(),
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .expect("policy")
        .with_trust(trust);
        let read = workspace
            .read(&mut policy, &Labelled::trusted(lookalike.to_string()))
            .unwrap_or_else(|error| panic!("{character}: {lookalike} did not open: {error}"));
        assert_eq!(
            read.label().integrity,
            Integrity::Trusted,
            "{character}: a trust of {vouched} no longer decides the file {lookalike}, which the volume holds apart; if the fold was narrowed on purpose, edit the Known cost in TRUST-2 and this test with it"
        );
        assert!(policy.finish());
    }
}

/// Every pair of characters NTFS opens as one file is one name to a refusal: a distrust about one
/// decides the other, whichever of the two it was written for. A pair the volume joins and the map
/// does not would read a refused file as trusted under the other spelling.
#[test]
fn a_refusal_about_one_name_decides_every_name_ntfs_joins_with_it() {
    the_volume_folds_beyond_ascii();
    let classes = volume_classes();
    assert!(
        classes.len() > 1000,
        "the volume joins only {} characters",
        classes.len()
    );
    let mut asked = 0;
    for (&one, &first) in classes {
        if first == one {
            continue;
        }
        for (written, named) in [(first, one), (one, first)] {
            let mut map = TrustStore::new("/work").folding_case(true);
            map.trust(".");
            map.distrust(&format!("d/{written}"));
            asked += 1;
            assert_eq!(
                map.integrity_of(&format!("d/{named}")),
                Some(Integrity::Untrusted),
                "the volume opens U+{:04X} as U+{:04X} and a refusal of one was not read for the other",
                written as u32,
                named as u32,
            );
        }
    }
    println!("a refusal was asked about {asked} ordered pairs the volume joins");
}

/// The pairs below U+10000 that the trust fold joins and NTFS holds apart, so a trust for one
/// decides a file nobody vouched for. The ones with an ASCII letter are the three characters of
/// the program word probe (`program_word_fold`), and are pinned. The others are printed: their
/// number follows the volume's table, which the Windows version that formatted it fixes.
///
/// A fold that joins one more ASCII letter adds to the pinned list and fails here until the Known
/// cost names it.
#[test]
fn the_trust_fold_joins_exactly_three_non_ascii_characters_with_ascii_letters_ntfs_holds_apart() {
    the_volume_folds_beyond_ascii();
    assert_eq!(
        volume_folds::letters_the_volume_folds_to_ascii(),
        [],
        "the volume opens a character outside ASCII as an ASCII letter"
    );
    let mut ascii_gaps = Vec::new();
    let mut other_gaps = Vec::new();
    for members in volume_folds::groups_joined_by(fold_simple).values() {
        for (index, &one) in members.iter().enumerate() {
            for &other in &members[index + 1..] {
                let (low, high) = (one.min(other), one.max(other));
                if high as u32 > 0xFFFF || the_volume_joins(low, high) {
                    continue;
                }
                match low.is_ascii() {
                    true => ascii_gaps.push((low, high)),
                    false => other_gaps.push((low, high)),
                }
            }
        }
    }
    ascii_gaps.sort_unstable();
    println!("the trust fold joins with an ASCII letter and the volume does not: {ascii_gaps:?}");
    println!(
        "the trust fold joins {} pairs of other characters below U+10000 that the volume does not: {other_gaps:?}",
        other_gaps.len()
    );
    assert_eq!(
        ascii_gaps,
        [
            ('I', '\u{131}'),
            ('K', '\u{212a}'),
            ('S', '\u{17f}'),
            ('i', '\u{131}'),
            ('k', '\u{212a}'),
            ('s', '\u{17f}'),
        ],
        "the ASCII letters the trust fold joins with a character the volume holds apart"
    );
}
