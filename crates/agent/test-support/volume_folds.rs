//! What the volume a test runs on opens as one file, asked of the volume.
//!
//! A file is made under one name and the volume is asked to open another, so the answer is the
//! volume's own table and not one read in this tree. It differs between NTFS, APFS and a volume that
//! does not fold case. A test binary that includes this file reads the volume its temporary
//! directory is on.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a probe that unwraps fails at the line that did"
)]
#![expect(
    clippy::panic,
    reason = "a probe that cannot read the volume fails the test"
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

/// The characters outside ASCII that the volume opens as an ASCII letter, with the letter.
///
/// A file named for a letter opens by that name, which shows the probe reads what it wrote. A
/// volume that folds ASCII case also has to open `\u{c9}` as the file named `\u{e9}`, which shows
/// the probe sees a fold outside ASCII there, so finding no character is the volume's answer.
pub fn letters_the_volume_folds_to_ascii() -> Vec<(char, char)> {
    let directory = tempfile::tempdir().expect("a temporary directory");
    for letter in 'a'..='z' {
        fs::write(
            directory.path().join(letter.to_string()),
            letter.to_string(),
        )
        .expect("a file named for the letter");
    }
    assert_eq!(
        fs::read_to_string(directory.path().join("k")).expect("the file opens by its own name"),
        "k"
    );
    if fs::read_to_string(directory.path().join("K")).is_ok() {
        let control = tempfile::tempdir().expect("a temporary directory");
        fs::write(control.path().join("\u{e9}"), "e").expect("a file named for e acute");
        assert_eq!(
            fs::read_to_string(control.path().join("\u{c9}"))
                .ok()
                .as_deref(),
            Some("e"),
            "the volume folds ASCII case and does not open E acute as e acute, so the probe cannot see a fold outside ASCII"
        );
    }
    (0x80..=0xFFFF_u32)
        .filter_map(char::from_u32)
        .filter_map(|spelled| {
            let opened = fs::read_to_string(directory.path().join(spelled.to_string())).ok()?;
            let mut letters = opened.chars();
            match (letters.next(), letters.next()) {
                (Some(letter), None) => Some((spelled, letter)),
                _ => None,
            }
        })
        .collect()
}

/// A file is made in `directory` for every character from U+0020 to U+FFFF in order, leaving out the
/// characters no Windows volume allows in a name, `.` and space. A character whose file already
/// exists is read back to say which earlier character made it.
///
/// The result maps each character the volume opens as another to the lowest character of its class,
/// so two characters are one name on the volume where both are in the map with the same value. A
/// class has at least two characters, and every character of one is in the map.
pub fn classes_the_volume_opens_as_one_file(directory: &Path) -> BTreeMap<char, char> {
    let mut earlier_of: BTreeMap<char, char> = BTreeMap::new();
    for code in 0x20..=0xFFFF_u32 {
        let Some(letter) = char::from_u32(code) else {
            continue;
        };
        if "<>:\"/\\|?*. ".contains(letter) {
            continue;
        }
        let name = directory.join(letter.to_string());
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&name)
        {
            Ok(mut file) => file
                .write_all(letter.to_string().as_bytes())
                .expect("the file made for the probe is written"),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let made_by = fs::read_to_string(&name).expect("the existing file is read");
                let mut made_by = made_by.chars();
                match (made_by.next(), made_by.next()) {
                    (Some(earlier), None) => {
                        earlier_of.insert(letter, earlier);
                    }
                    _ => panic!("the file for {letter:?} holds more than the one character"),
                }
            }
            Err(error) => panic!("no file could be made for {letter:?}: {error}"),
        }
    }
    // Each character made after another it joins is below that one in the map, and the one it
    // joins was made first, so following the map to its end finds the character made first.
    let first_of = |mut letter: char| {
        while let Some(&earlier) = earlier_of.get(&letter) {
            letter = earlier;
        }
        letter
    };
    let mut classes = BTreeMap::new();
    for &letter in earlier_of.keys() {
        let first = first_of(letter);
        classes.insert(letter, first);
        classes.insert(first, first);
    }
    classes
}

/// The characters `fold` takes to one character, grouped by that character, for every character
/// with another in its group. Every scalar value from U+0020 is taken, so a character above U+FFFF
/// is in the group `fold` puts it in.
pub fn groups_joined_by(fold: fn(&str) -> String) -> BTreeMap<char, Vec<char>> {
    let mut groups: BTreeMap<char, Vec<char>> = BTreeMap::new();
    for letter in (0x20..=0x10FFFF_u32).filter_map(char::from_u32) {
        let folded = fold(&letter.to_string());
        let mut folded = folded.chars();
        if let (Some(only), None) = (folded.next(), folded.next()) {
            groups.entry(only).or_default().push(letter);
        }
    }
    groups.retain(|key, members| {
        if !members.contains(key) {
            members.push(*key);
        }
        members.len() > 1
    });
    groups
}
