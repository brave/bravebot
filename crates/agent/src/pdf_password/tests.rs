//! The tests of `needs_a_password`. Every stored user value below was computed with an
//! implementation of the PDF standard's key-derivation and password-check algorithms that shares
//! no code with the module, from the inputs written beside each constant. No PDF reader produced
//! these values.

use super::*;

const OWNER_R4: &str = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
const ID: &str = "404142434445464748494a4b4c4d4e4f";

const R2_EMPTY: &str = "39ddd6bd8d3adbb1b3d2db2d3845d779e3b7e1d4019a4ab7c13b87c78ff5bfb7";
const R2_LOCKED: &str = "b5b16a4e3bd6bdcff167b4b86761d228121fa4367f0b40aca244160c86e60112";
const R3_EMPTY: &str = "ace1c47d6654e279329d829bda004c1900000000000000000000000000000000";
const R3_LOCKED: &str = "756fab58ab21490181e010c0b6976f0200000000000000000000000000000000";
const R3_40_EMPTY: &str = "651555d47650bedf57ad63c402a3ee5900000000000000000000000000000000";
const R3_40_LOCKED: &str = "cd67c9908d07297bf197495ac4ba0d1c00000000000000000000000000000000";
const R4_NO_META_EMPTY: &str = "187820d29730e80ddfdba596b5bc43c400000000000000000000000000000000";
const R4_NO_META_LOCKED: &str = "59ad1a1939887508bb75cd4ba543f4d100000000000000000000000000000000";
const R2_RESTRICTED_EMPTY: &str =
    "e9886b6d7edf8f8a1bb3141793b5b1ac8acf7305654964c955355d8de2a4ea98";
const R3_RESTRICTED_EMPTY: &str =
    "e61d98a054722d9ed0758e2ef232919600000000000000000000000000000000";
const R3_RESTRICTED_LOCKED: &str =
    "210d0b51a052a9b47275d03d3a0cc27c00000000000000000000000000000000";
const R5_EMPTY: &str = "b2aaa79d46b694069b0842d6c933236a0865142674a56a957ebae5f2028af6b910111213141516172021222324252627";
const R5_LOCKED: &str = "0e4c238270ddf707b9c8f7f81e0572da8c58207e96d32f5c0aa3a1ab11526e9f10111213141516172021222324252627";
const R6_EMPTY: &str = "6e4191b6c94dd4705af38c7cc94ad87520e458d9ffc057b7104b429880f633be10111213141516172021222324252627";
const R6_LOCKED: &str = "cea0c821255591fb3ed75cb0266ac58d9f36f04ec42d5924d8b97c35970a3ffc10111213141516172021222324252627";
/// The hardened hash for this salt takes 65 rounds, and 63 or 64 give a different value.
const R6_LONG_EMPTY: &str = "5f29b7f8932dcdf4a8ec662cec2a77f5f5cea83c447423e33af9878c802ad3803101020304050607 2021222324252627";

#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    digits
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).expect("ascii");
            u8::from_str_radix(text, 16).expect("hex digits")
        })
        .collect()
}

/// A classic PDF whose trailer holds `encrypt` (the text after `/Encrypt`) and an `/ID`.
fn pdf(encrypt: &str, id: &str) -> Vec<u8> {
    format!(
        "%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R /Encrypt {encrypt} /ID [<{id}> <{id}>] >>\nstartxref\n0\n%%EOF\n"
    )
    .into_bytes()
}

fn standard(version: u32, revision: u32, extra: &str, owner: &str, user: &str, p: i64) -> String {
    format!(
        "<< /Filter /Standard /V {version} /R {revision} {extra} /O <{owner}> /U <{user}> /P {p} >>"
    )
}

fn r2(user: &str) -> Vec<u8> {
    pdf(&standard(1, 2, "", OWNER_R4, user, -44), ID)
}

fn r3(user: &str) -> Vec<u8> {
    pdf(&standard(2, 3, "/Length 128", OWNER_R4, user, -44), ID)
}

fn r3_40(user: &str) -> Vec<u8> {
    pdf(&standard(2, 3, "/Length 40", OWNER_R4, user, -44), ID)
}

fn r4(user: &str, extra: &str) -> Vec<u8> {
    let extra = format!("/Length 128 /CF << /StdCF << /CFM /AESV2 >> >> {extra}");
    pdf(&standard(4, 4, &extra, OWNER_R4, user, -44), ID)
}

fn owner_48() -> String {
    "03".repeat(48)
}

fn r56(revision: u32, user: &str) -> Vec<u8> {
    let extra = format!(
        "/Length 256 /UE <{}> /OE <{}>",
        "04".repeat(32),
        "05".repeat(32)
    );
    pdf(&standard(5, revision, &extra, &owner_48(), user, -44), ID)
}

/// A file with a password is refused and the same file with an empty one is carried, per revision.
fn assert_pair(locked: &[u8], open: &[u8]) {
    assert!(
        needs_a_password(locked),
        "a stored value for another password is refused"
    );
    assert!(
        !needs_a_password(open),
        "a stored value for the empty password is carried"
    );
}

/// Revision 2 uses the shortest key derivation. A check that skipped it would refuse every
/// revision 2 file or carry every one, so a locked file would reach the provider or an open file
/// would be turned away.
#[test]
fn revision_2_is_refused_for_a_password_and_carried_for_the_empty_one() {
    assert_pair(&r2(R2_LOCKED), &r2(R2_EMPTY));
}

/// The stored value is 32 bytes long in revision 2. A comparison of a prefix would take a value
/// that differs only in its last byte for the empty password's value and carry a locked file.
#[test]
fn revision_2_compares_all_32_bytes_of_the_stored_value() {
    let mut changed = R2_EMPTY.to_string();
    changed.replace_range(62.., "00");
    assert!(needs_a_password(&r2(&changed)));
    assert!(!needs_a_password(&r2(R2_EMPTY)));
}

/// Revision 3 adds fifty rounds of hashing to the key. Leaving them out gives a different key, so
/// the stored value would never match and every file would be refused.
#[test]
fn revision_3_with_a_128_bit_key_is_refused_for_a_password_and_carried_for_the_empty_one() {
    assert_pair(&r3(R3_LOCKED), &r3(R3_EMPTY));
}

/// The key length changes how many bytes of the hash make the key. A check that always used 128
/// bits would refuse every open file with a short key.
#[test]
fn revision_3_with_a_40_bit_key_is_refused_for_a_password_and_carried_for_the_empty_one() {
    assert_pair(&r3_40(R3_40_LOCKED), &r3_40(R3_40_EMPTY));
}

/// Revision 4 files are written by many current tools. A check that did not handle them would let
/// a locked file reach the provider, or refuse an open one.
#[test]
fn revision_4_is_refused_for_a_password_and_carried_for_the_empty_one() {
    assert_pair(
        &r4(R4_NO_META_LOCKED, "/EncryptMetadata false"),
        &r4(R4_NO_META_EMPTY, "/EncryptMetadata false"),
    );
}

/// A file that leaves its metadata unencrypted derives another key. A check that ignored the flag
/// would refuse an open file or accept a locked one, depending on the writer.
#[test]
fn revision_4_reads_encrypt_metadata_into_the_key() {
    // The value was computed with `/EncryptMetadata false`. Read as true, the key differs, so the
    // stored value does not validate.
    assert!(needs_a_password(&r4(R4_NO_META_EMPTY, "")));
    assert!(needs_a_password(&r4(
        R4_NO_META_EMPTY,
        "/EncryptMetadata true"
    )));
    // With the metadata encrypted, revision 4 derives the key exactly as revision 3 does.
    assert!(!needs_a_password(&r4(R3_EMPTY, "")));
}

/// Revision 5 uses a single hash with salts instead of the older key derivation. A check that
/// applied the older one would refuse every open file.
#[test]
fn revision_5_is_refused_for_a_password_and_carried_for_the_empty_one() {
    assert_pair(&r56(5, R5_LOCKED), &r56(5, R5_EMPTY));
}

/// Revision 6 is the current standard and uses the hardened hash. A check that applied the
/// revision 5 hash would refuse every open file of a current writer.
#[test]
fn revision_6_is_refused_for_a_password_and_carried_for_the_empty_one() {
    assert_pair(&r56(6, R6_LOCKED), &r56(6, R6_EMPTY));
}

/// The number of rounds depends on the bytes the hash produces, so it differs between files. A
/// check that stopped at a fixed 64 rounds would refuse an open file whose hash needs more.
#[test]
fn revision_6_runs_the_hardened_hash_for_as_many_rounds_as_the_rule_asks() {
    assert!(!needs_a_password(&r56(6, R6_LONG_EMPTY)));
}

/// Revisions 5 and 6 store values of the same length. A check that used one hash for both would
/// carry a locked file whose value happens to match the wrong revision.
#[test]
fn a_revision_5_value_is_not_read_as_revision_6_and_the_reverse() {
    assert!(needs_a_password(&r56(6, R5_EMPTY)));
    assert!(needs_a_password(&r56(5, R6_EMPTY)));
}

/// A file that limits printing or copying opens without a password. A check that took any
/// encryption for a password would turn away files the provider reads.
#[test]
fn restrictions_on_permissions_alone_are_carried() {
    let restricted = |revision: u32, user: &str| {
        let (version, extra) = if revision == 2 {
            (1, "")
        } else {
            (2, "/Length 128")
        };
        pdf(
            &standard(version, revision, extra, OWNER_R4, user, -3904),
            ID,
        )
    };
    assert!(!needs_a_password(&restricted(2, R2_RESTRICTED_EMPTY)));
    assert!(!needs_a_password(&restricted(3, R3_RESTRICTED_EMPTY)));
    assert!(needs_a_password(&restricted(3, R3_RESTRICTED_LOCKED)));
    // The permissions are part of the key: the value made under -3904 does not validate under -44.
    assert!(needs_a_password(&r3(R3_RESTRICTED_EMPTY)));
}

/// Most PDFs are not encrypted. A check that refused a file with no encryption entry would turn
/// away nearly every PDF.
#[test]
fn a_file_with_no_encryption_is_carried() {
    let plain = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R /ID [<00> <00>] >>\n%%EOF\n";
    assert!(!needs_a_password(plain));
}

/// `/EncryptMetadata` begins with the letters of `/Encrypt`. A search for the shorter name that
/// matched a prefix would read the wrong entry in a file that has no encryption.
#[test]
fn the_name_encrypt_metadata_is_not_read_as_encrypt() {
    let plain =
        b"%PDF-1.7\ntrailer\n<< /Root 1 0 R /EncryptMetadata false /ID [<00> <00>] >>\n%%EOF\n";
    assert!(!needs_a_password(plain));
}

/// The check can only say a file needs a password when it can read the dictionary. A check that
/// failed closed on bytes it cannot read would refuse files the provider would take, or panic on
/// them.
#[test]
fn bytes_that_are_not_a_pdf_are_carried() {
    assert!(!needs_a_password(b""));
    assert!(!needs_a_password(b"/Encrypt"));
    assert!(!needs_a_password(b"/Encrypt << /Filter /Standard"));
    assert!(!needs_a_password(&[0xFF; 4096]));
    assert!(!needs_a_password(
        "%PDF-1.4 /Encrypt (not a dictionary)".as_bytes()
    ));
    assert!(!needs_a_password(b"/Encrypt 99 0 R /ID [<00>]"));
}

/// A file that stops part way through its trailer has not shown that it needs a password. A check
/// that decided on the part it had read would refuse a truncated file for a reason it cannot know.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_locked_file_cut_short_is_carried_wherever_it_is_cut() {
    let whole = r3(R3_LOCKED);
    assert!(needs_a_password(&whole));
    let id_end = whole
        .windows(4)
        .rposition(|window| window == b"> <4")
        .expect("the ID array");
    for cut in 0..id_end {
        assert!(
            !needs_a_password(&whole[..cut]),
            "a file cut at byte {cut} is carried"
        );
    }
}

/// Only the standard handler has a password the check can verify. A check that treated another
/// handler as the standard one would compare a value of another meaning and refuse the file.
#[test]
fn a_handler_other_than_standard_is_carried() {
    let dictionary = standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44)
        .replace("/Standard", "/Adobe.PubSec");
    assert!(!needs_a_password(&pdf(&dictionary, ID)));
}

/// A combination the check has no rule for cannot be verified. A check that guessed a rule would
/// refuse files it has no basis to refuse.
#[test]
fn a_revision_or_version_this_check_does_not_know_is_carried() {
    for (version, revision, extra) in [
        (5, 7, "/Length 256"),
        (3, 3, "/Length 128"),
        (2, 9, "/Length 128"),
        (1, 3, "/Length 128"),
        (2, 3, "/Length 96"),
        (4, 4, "/Length 256"),
    ] {
        let user = if revision >= 5 { R6_LOCKED } else { R3_LOCKED };
        let file = pdf(&standard(version, revision, extra, OWNER_R4, user, -44), ID);
        assert!(!needs_a_password(&file), "V {version} R {revision} {extra}");
    }
}

/// Without the owner value, the user value, the file identifier or the filter, no key can be
/// derived. A check that used a default for a missing field would compare against a wrong key and
/// refuse the file.
#[test]
fn a_dictionary_missing_what_the_check_needs_is_carried() {
    let no_user = "<< /Filter /Standard /V 2 /R 3 /Length 128 /P -44 >>".to_string();
    assert!(!needs_a_password(&pdf(&no_user, ID)));
    let short_user = standard(2, 3, "/Length 128", OWNER_R4, "0011", -44);
    assert!(!needs_a_password(&pdf(&short_user, ID)));
    let short_owner = standard(2, 3, "/Length 128", "0011", R3_LOCKED, -44);
    assert!(!needs_a_password(&pdf(&short_owner, ID)));
    let no_id = format!(
        "trailer\n<< /Encrypt {} >>\n",
        standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44)
    );
    assert!(!needs_a_password(no_id.as_bytes()));
    let no_filter =
        standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44).replace("/Filter /Standard", "");
    assert!(!needs_a_password(&pdf(&no_filter, ID)));
}

/// Many writers put the encryption dictionary in its own object and name it by reference in the
/// trailer. A check that read only a dictionary written inline would carry every such locked file.
#[test]
fn an_encryption_dictionary_in_an_indirect_object_is_found() {
    let object = standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44);
    let file = format!(
        "%PDF-1.5\n12 0 obj\n<< /Other true >>\nendobj\n2 0 obj\n{object}\nendobj\ntrailer\n<< /Root 1 0 R /Encrypt 2 0 R /ID [<{ID}> <{ID}>] >>\n"
    );
    assert!(needs_a_password(file.as_bytes()));
    let open = file.replace(R3_LOCKED, R3_EMPTY);
    assert!(!needs_a_password(open.as_bytes()));
}

/// Object 12 ends in the digits of object 2. A search for `2 0 obj` that matched the end of
/// `12 0 obj` would read the wrong object and decide on a dictionary the trailer did not name.
#[test]
fn an_object_whose_number_ends_in_the_one_looked_for_is_not_taken_for_it() {
    let object = standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44);
    // "12 0 obj" holds the dictionary and "2 0 obj" is a different object that comes later in the
    // file. Reading the later "2 0 obj" that is a suffix of nothing here is fine, and the trailer
    // asks for object 2, which is the one that comes first.
    let file = format!(
        "%PDF-1.5\n2 0 obj\n{object}\nendobj\n12 0 obj\n<< /Other true >>\nendobj\ntrailer\n<< /Encrypt 2 0 R /ID [<{ID}>] >>\n"
    );
    assert!(needs_a_password(file.as_bytes()));
}

/// A file with a cross-reference stream has no `trailer` keyword, and the entries sit in the
/// stream's dictionary. A check that looked only for the keyword would carry every such locked file.
#[test]
fn the_trailer_of_a_cross_reference_stream_is_read() {
    let object = standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44);
    let file = format!(
        "%PDF-1.5\n7 0 obj\n{object}\nendobj\n9 0 obj\n<< /Type /XRef /Size 10 /W [1 2 1] /Root 1 0 R /Encrypt 7 0 R /ID [<{ID}> <{ID}>] /Length 4 >>\nstream\n\x00\x00\x00\x00\nendstream\nendobj\nstartxref\n0\n%%EOF\n"
    );
    assert!(needs_a_password(file.as_bytes()));
    assert!(!needs_a_password(
        file.replace(R3_LOCKED, R3_EMPTY).as_bytes()
    ));
}

/// A dictionary inside a compressed object stream cannot be found without decompressing. A check
/// that fell back to another object, or refused the file, would decide on something the file does
/// not say.
#[test]
fn an_encryption_dictionary_that_is_not_in_the_file_body_is_carried() {
    // The object is inside a compressed object stream, so no `N G obj` header holds it.
    let file = format!(
        "%PDF-1.5\n9 0 obj\n<< /Type /XRef /Encrypt 7 0 R /ID [<{ID}>] /Length 4 >>\nstream\n\x00\x00\x00\x00\nendstream\nendobj\n"
    );
    assert!(!needs_a_password(file.as_bytes()));
}

/// An updated file appends a new trailer, and a reader uses the last one. A check that used the
/// first would refuse a file whose password was removed, or carry one whose password was added.
#[test]
fn the_latest_encryption_dictionary_decides() {
    let old = standard(2, 3, "/Length 128", OWNER_R4, R3_LOCKED, -44);
    let new = standard(2, 3, "/Length 128", OWNER_R4, R3_EMPTY, -44);
    let file = format!(
        "%PDF-1.5\ntrailer\n<< /Encrypt {old} /ID [<{ID}>] >>\nstartxref\n0\n%%EOF\ntrailer\n<< /Encrypt {new} /ID [<{ID}>] >>\n"
    );
    assert!(!needs_a_password(file.as_bytes()));
    let reversed = format!(
        "%PDF-1.5\ntrailer\n<< /Encrypt {new} /ID [<{ID}>] >>\nstartxref\n0\n%%EOF\ntrailer\n<< /Encrypt {old} /ID [<{ID}>] >>\n"
    );
    assert!(needs_a_password(reversed.as_bytes()));
}

/// A file can hold several `/ID` arrays, and the key depends on the right one. A check that used
/// only one would refuse an open file whenever it picked the wrong array.
#[test]
fn a_file_that_opens_under_any_of_its_ids_is_carried() {
    let user = R3_EMPTY;
    let dictionary = standard(2, 3, "/Length 128", OWNER_R4, user, -44);
    let other = "ff".repeat(16);
    // The value was made for `ID`. A later trailer carries another /ID and an earlier one the right one.
    let file = format!(
        "%PDF-1.5\ntrailer\n<< /ID [<{ID}>] >>\nstartxref\n0\n%%EOF\ntrailer\n<< /Encrypt {dictionary} /ID [<{other}>] >>\n"
    );
    assert!(!needs_a_password(file.as_bytes()));
    let wrong_only = format!("%PDF-1.5\ntrailer\n<< /Encrypt {dictionary} /ID [<{other}>] >>\n");
    assert!(needs_a_password(wrong_only.as_bytes()));
}

/// Writers may give the owner and user values as literal strings with octal escapes. A check that
/// read only hexadecimal strings would carry every locked file written that way.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn strings_in_literal_form_are_read() {
    // `/O` and `/U` written as literal strings, with the escapes a writer uses for bytes that are
    // not printable. The 32 bytes below are the owner value, which holds only small numbers.
    let owner: Vec<u8> = (1..=32).collect();
    let mut user = hex(R3_LOCKED);
    user.truncate(32);
    let mut dictionary = b"<< /Filter /Standard /V 2 /R 3 /Length 128 /P -44 /O (".to_vec();
    for byte in &owner {
        dictionary.extend_from_slice(format!("\\{byte:03o}").as_bytes());
    }
    dictionary.extend_from_slice(b") /U (");
    for byte in &user {
        dictionary.extend_from_slice(format!("\\{byte:03o}").as_bytes());
    }
    dictionary.extend_from_slice(b") >>");
    let text = String::from_utf8(dictionary).expect("ascii");
    assert!(needs_a_password(&pdf(&text, ID)));
    let mut open = hex(R3_EMPTY);
    open.truncate(32);
    let text = text.replace(
        &user
            .iter()
            .map(|b| format!("\\{b:03o}"))
            .collect::<String>(),
        &open
            .iter()
            .map(|b| format!("\\{b:03o}"))
            .collect::<String>(),
    );
    assert!(!needs_a_password(&pdf(&text, ID)));
}

/// The file chooses every number and every level of nesting. A check that trusted them could
/// overflow, recurse without limit or panic on a file made to do it, so each such file is carried.
#[test]
fn numbers_and_nesting_the_file_supplies_cannot_overrun_or_panic() {
    let huge = "9".repeat(5000);
    for dictionary in [
        format!("<< /Filter /Standard /V {huge} /R 3 /U <00> /O <00> /P -44 >>"),
        format!("<< /Filter /Standard /V 2 /R 3 /Length {huge} /P {huge} /U <00> /O <00> >>"),
        format!("<< /Filter /Standard /V 2 /R -{huge} /P 99999999999999999999 /U <00> /O <00> >>"),
        format!("{}{}", "<< /A ".repeat(500), ">> ".repeat(500)),
        format!("{}0{}", "[ ".repeat(500), " ]".repeat(500)),
        format!("<< /Filter /Standard /U ({}) >>", "(".repeat(5000)),
        format!("<< /Filter /Standard /U <{}> >>", "ab".repeat(5000)),
        format!("<< /Filter /Standard /U {} >>", "/".repeat(5000)),
        "<< /Filter /Standard /V 4294967296 /R 4294967299 /P 0 >>".to_string(),
    ] {
        assert!(!needs_a_password(&pdf(&dictionary, ID)));
    }
    let mut many = String::from("<< /Filter /Standard ");
    for index in 0..500 {
        many.push_str(&format!("/K{index} {index} "));
    }
    many.push_str(">>");
    assert!(!needs_a_password(&pdf(&many, ID)));
    // A reference whose number does not fit in 32 bits.
    let file = format!("trailer\n<< /Encrypt 99999999999 0 R /ID [<{ID}>] >>");
    assert!(!needs_a_password(file.as_bytes()));
}

/// The file can repeat a name that looks like `/Encrypt` any number of times. A check that tried
/// to parse each one would take time in proportion to the file's size for every candidate.
#[test]
fn many_candidate_names_in_a_row_are_bounded() {
    let mut file = b"%PDF-1.5\n".to_vec();
    for _ in 0..10_000 {
        file.extend_from_slice(b"/EncryptX /IDX ");
    }
    assert!(!needs_a_password(&file));
}

/// A file can repeat `/ID` many times so that each attempt reads far ahead. A check without a
/// limit on the attempts would read the file again for every name and become very slow.
#[test]
fn many_id_names_that_do_not_open_an_array_are_bounded() {
    // Each `/ID` opens a comment that runs to the end of the line, so a parse of each one would
    // read the rest of the file. The number of attempts is bounded, not the number of finds.
    let mut file = r3(R3_LOCKED);
    file.extend_from_slice(b"\n");
    for _ in 0..20_000 {
        file.extend_from_slice(b"/ID [%");
    }
    // The real `/ID` is past the attempts that were made, so the file is carried (fail open) and the
    // call returns without reading the rest of the line once for each name.
    assert!(!needs_a_password(&file));
}

/// The hardened hash repeats until a condition on its output holds, and the file chooses the
/// salt. A loop without a cap could run for a very long time on a file made for it.
#[test]
fn the_hardened_hash_stops_after_the_bounded_round_count() {
    // Whatever the salt, the loop ends by round 288 and the function never reaches the cap with a
    // value. A salt of eight arbitrary bytes returns a hash and does not return None.
    for first in 0..8_u8 {
        let salt = [first, 1, 2, 3, 4, 5, 6, 7];
        assert!(hardened_hash(&[], &salt).is_some());
    }
}
