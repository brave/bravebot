//! Whether the bytes of a name are a share on another machine or a device, read from the bytes
//! alone.
//!
//! A file of its own, so that one body decides and Verus proves it (VER-001). `bravebot-filetype`
//! includes it by path for `is_network_path`, which every caller asks, since that crate depends on
//! nothing. A name is judged by its encoded bytes: every byte the grammar names is ASCII, so a name
//! that is not UTF-8 is not given a rendering to be judged by, and the answer is the same on every
//! host.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
/// A byte a path separates its segments with in some spelling a host reads: a backslash or a
/// slash.
pub open spec fn is_separator(byte: u8) -> bool {
    byte == b'\\' || byte == b'/'
}

/// A byte a drive is named by: an ASCII letter.
pub open spec fn is_drive_letter(byte: u8) -> bool {
    (b'a' <= byte && byte <= b'z') || (b'A' <= byte && byte <= b'Z')
}

/// Whether `name` names a drive from offset `at`: a drive letter and a colon, and then either the
/// end of the name or a separator, so `C:`, `C:\work` and `C:/work` do and `C:work` does not.
pub open spec fn names_a_drive_at(name: Seq<u8>, at: int) -> bool {
    name.len() >= at + 2 && is_drive_letter(name[at]) && name[at + 1] == b':' && (name.len() == at
        + 2 || is_separator(name[at + 2]))
}

/// Whether `name` is the verbatim form of a drive, which the platform spells a directory on this
/// machine with: two separators, `?`, a separator, and then a drive (`\\?\C:\work`).
pub open spec fn is_a_verbatim_drive(name: Seq<u8>) -> bool {
    name.len() >= 4 && is_separator(name[0]) && is_separator(name[1]) && name[2] == b'?'
        && is_separator(name[3]) && names_a_drive_at(name, 4)
}

/// Whether `name` is the native form of a name that is not a drive: a separator, `??`, a
/// separator, and then anything but a drive (`\??\UNC\host\share`).
pub open spec fn is_a_native_device_name(name: Seq<u8>) -> bool {
    name.len() >= 4 && is_separator(name[0]) && name[1] == b'?' && name[2] == b'?'
        && is_separator(name[3]) && !names_a_drive_at(name, 4)
}

/// Whether a name is read as on another machine or a device, from its text alone: it starts with
/// two separators, each a backslash or a slash in any mix, except the verbatim form of a drive; or
/// it starts with the native `\??\` and what follows is not a drive. A drive path, a name from the
/// root of the current drive and a relative name are not.
pub open spec fn is_network_path(name: Seq<u8>) -> bool {
    if name.len() >= 2 && is_separator(name[0]) && is_separator(name[1]) {
        !is_a_verbatim_drive(name)
    } else {
        is_a_native_device_name(name)
    }
}
}

/// Whether `byte` separates the segments of a name in some spelling a host reads.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == is_separator(byte),
))]
fn is_separator_byte(byte: u8) -> bool {
    // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
    let backslash = byte == b'\\';
    backslash || byte == b'/'
}

/// Whether `byte` is an ASCII letter, which names a drive.
#[expect(
    clippy::manual_range_contains,
    reason = "Verus reads a comparison and not a range, and this function's contract is proved"
)]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == is_drive_letter(byte),
))]
fn is_drive_letter_byte(byte: u8) -> bool {
    (byte >= b'a' && byte <= b'z') || (byte >= b'A' && byte <= b'Z')
}

/// Whether `bytes` name a drive from offset `at`: a drive letter and its colon, and then the end or
/// a separator.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == names_a_drive_at(bytes@, at as int),
))]
fn names_a_drive_from(bytes: &[u8], at: usize) -> bool {
    if bytes.len() < 2 || at > bytes.len() - 2 {
        return false;
    }
    if !is_drive_letter_byte(bytes[at]) || bytes[at + 1] != b':' {
        return false;
    }
    at + 2 == bytes.len() || is_separator_byte(bytes[at + 2])
}

/// Whether `bytes` name a share on another machine or a device: they start with two separators,
/// each `\` or `/`, and are not the verbatim form of a drive (`\\?\C:\work`), or they start with the
/// native `\??\` and what follows is not a drive.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == is_network_path(bytes@),
))]
pub fn is_network_bytes(bytes: &[u8]) -> bool {
    if bytes.len() >= 2 && is_separator_byte(bytes[0]) && is_separator_byte(bytes[1]) {
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let verbatim_drive = bytes.len() >= 4
            && bytes[2] == b'?'
            && is_separator_byte(bytes[3])
            && names_a_drive_from(bytes, 4);
        return !verbatim_drive;
    }
    bytes.len() >= 4
        && is_separator_byte(bytes[0])
        && bytes[1] == b'?'
        && bytes[2] == b'?'
        && is_separator_byte(bytes[3])
        && !names_a_drive_from(bytes, 4)
}
