//! Whether a PDF needs a password to open, from its bytes alone.
//!
//! The answer is a function of the bytes and nothing else: no file is opened, nothing is sent and
//! the result holds no byte of the file. The caller may ask only about bytes whose label is trusted
//! (a file the person dropped, or a path they vouched for), because a refusal decided by a file's
//! content is a branch on that content (LABEL-5).
//!
//! A PDF needs a password only when it has a Standard security handler whose stored user value does
//! not validate against the empty user password, by the algorithms of ISO 32000-1 (revisions 2 to 4:
//! algorithms 2, 4 and 5, with RC4 or AESV2 key derivation, which is the same) and ISO 32000-2
//! (revisions 5 and 6: SHA-256, and for 6 the hardened hash of algorithm 2.B). A file that has no
//! `/Encrypt`, that restricts permissions only (the empty password opens it), or that this module
//! cannot read or does not support (another handler, another revision, an encryption dictionary in
//! a compressed object stream, a key length it does not derive, a damaged or truncated file) needs
//! no password as far as this module can tell, so it is carried and the endpoint decides.
//!
//! Every number read from the file is bounded before it is used. An offset into the file is a
//! position this module advances itself, one byte at a time, and is always at most the file's
//! length. An integer is read digit by digit with checked arithmetic and at most 18 digits. A
//! string, a name, an array, a dictionary and the nesting of one inside another each have a fixed
//! limit. The hardened hash's round count is read from the data it computes and is capped at
//! [`MAX_HARDENED_ROUNDS`]. No slice or index in this module uses a value from the file unchecked.

use aes::Aes128;
use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::NoPadding};
use md5::Md5;
use rc4::consts::{U5, U16};
use rc4::{Key, KeyInit, Rc4, StreamCipher};
use sha2::{Digest, Sha256, Sha384, Sha512};

#[cfg(test)]
mod tests;

/// The padding string of ISO 32000-1 algorithm 2.
const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// The most bytes a string in the encryption dictionary or the `/ID` may hold.
const MAX_STRING: usize = 1024;
/// The most bytes a name may hold.
const MAX_NAME: usize = 64;
/// The most entries an array or a dictionary may hold.
const MAX_ITEMS: usize = 64;
/// The deepest nesting of arrays and dictionaries read.
const MAX_DEPTH: u8 = 6;
/// The most `/ID` arrays tried, latest first.
const MAX_IDS: usize = 8;
/// The most places a name or an object header is looked for, latest first.
const MAX_CANDIDATES: usize = 64;
/// The most rounds of the hardened hash. The rule in ISO 32000-2 ends it by round 288 at the latest,
/// since the last byte of a block is at most 255.
const MAX_HARDENED_ROUNDS: usize = 320;
/// The rounds of the hardened hash that always run.
const MIN_HARDENED_ROUNDS: usize = 64;

/// Whether `bytes` are a PDF that cannot be opened without a password.
///
/// `false` for anything else, including a file this module cannot read.
#[must_use]
pub fn needs_a_password(bytes: &[u8]) -> bool {
    locked(bytes) == Some(true)
}

fn locked(bytes: &[u8]) -> Option<bool> {
    let dictionary = encrypt_dictionary(bytes)?;
    let params = Params::read(&dictionary)?;
    if params.revision >= 5 {
        return Some(!params.opens_with_empty_password(&[])?);
    }
    // The first string of `/ID` is part of the key. A file with more than one trailer can hold
    // more than one, so the file needs a password only where none of them opens it.
    for id in ids(bytes)? {
        if params.opens_with_empty_password(&id)? {
            return Some(false);
        }
    }
    Some(true)
}

/// The values of the Standard security handler's dictionary this module uses.
struct Params {
    revision: u8,
    owner: Vec<u8>,
    user: Vec<u8>,
    permissions: u32,
    key_len: usize,
    encrypt_metadata: bool,
}

impl Params {
    fn read(dictionary: &Dict) -> Option<Self> {
        match get(dictionary, b"Filter")? {
            Value::Name(name) if name == b"Standard" => {}
            _ => return None,
        }
        let version = int(dictionary, b"V")?;
        let revision = int(dictionary, b"R")?;
        let length = match get(dictionary, b"Length") {
            Some(Value::Int(bits)) => Some(*bits),
            None => None,
            Some(_) => return None,
        };
        let key_len = match (version, revision) {
            (1, 2) => 5,
            (2, 3) => match length.unwrap_or(40) {
                40 => 5,
                128 => 16,
                _ => return None,
            },
            (4, 4) => match length {
                None | Some(128) => 16,
                Some(_) => return None,
            },
            (5, 5 | 6) => 0,
            _ => return None,
        };
        let owner = string(dictionary, b"O").unwrap_or_default().to_vec();
        let user = string(dictionary, b"U")?.to_vec();
        let (owner_min, user_min) = if revision >= 5 { (0, 48) } else { (32, 32) };
        if owner.len() < owner_min || user.len() < user_min {
            return None;
        }
        let encrypt_metadata = match get(dictionary, b"EncryptMetadata") {
            Some(Value::Bool(flag)) => *flag,
            None => true,
            Some(_) => return None,
        };
        Some(Self {
            revision: u8::try_from(revision).ok()?,
            owner,
            user,
            permissions: u32::try_from(int(dictionary, b"P")? & 0xFFFF_FFFF).ok()?,
            key_len,
            encrypt_metadata,
        })
    }

    /// Whether the stored user value validates against the empty user password. `id` is the first
    /// string of the file's `/ID`, which only revisions 2 to 4 use.
    fn opens_with_empty_password(&self, id: &[u8]) -> Option<bool> {
        match self.revision {
            2..=4 => self.opens_with_empty_password_rc4(id),
            5 => {
                let (hash, salt) = self.user_hash_and_validation_salt()?;
                Some(Sha256::digest(salt).as_slice() == hash)
            }
            6 => {
                let (hash, salt) = self.user_hash_and_validation_salt()?;
                Some(hardened_hash(&[], salt)? == hash)
            }
            _ => None,
        }
    }

    fn user_hash_and_validation_salt(&self) -> Option<(&[u8], &[u8])> {
        let (hash, rest) = self.user.get(..48)?.split_at_checked(32)?;
        Some((hash, rest.get(..8)?))
    }

    /// ISO 32000-1 algorithm 2 (the key), then algorithm 4 (revision 2) or 5 (revisions 3 and 4).
    fn opens_with_empty_password_rc4(&self, id: &[u8]) -> Option<bool> {
        let n = self.key_len;
        // MD5 is what the PDF standard specifies for this key, and it protects nothing here.
        // nosemgrep: rust.lang.security.insecure-hashes.insecure-hashes
        let mut hash = Md5::new();
        hash.update(PAD);
        hash.update(self.owner.get(..32)?);
        hash.update(self.permissions.to_le_bytes());
        hash.update(id);
        if self.revision >= 4 && !self.encrypt_metadata {
            hash.update([0xFF; 4]);
        }
        let mut key = hash.finalize().get(..n)?.to_vec();
        if self.revision >= 3 {
            for _ in 0..50 {
                key = Md5::digest(&key).get(..n)?.to_vec();
            }
        }
        if self.revision == 2 {
            let mut value = PAD.to_vec();
            rc4(&key, &mut value)?;
            return Some(Some(value.as_slice()) == self.user.get(..32));
        }
        // nosemgrep: rust.lang.security.insecure-hashes.insecure-hashes
        let mut value = Md5::new()
            .chain_update(PAD)
            .chain_update(id)
            .finalize()
            .to_vec();
        for round in 0..20_u8 {
            let round_key: Vec<u8> = key.iter().map(|byte| byte ^ round).collect();
            rc4(&round_key, &mut value)?;
        }
        Some(Some(value.as_slice()) == self.user.get(..16))
    }
}

/// RC4 over `data` with a key of 5 or 16 bytes, the two lengths a PDF's key has in practice.
fn rc4(key: &[u8], data: &mut [u8]) -> Option<()> {
    match key.len() {
        5 => Rc4::<U5>::new(Key::<U5>::from_slice(key)).apply_keystream(data),
        16 => Rc4::<U16>::new(Key::<U16>::from_slice(key)).apply_keystream(data),
        _ => return None,
    }
    Some(())
}

/// ISO 32000-2 algorithm 2.B with an empty password and no user data: the hash of the validation
/// salt that revision 6 stores in the user value.
fn hardened_hash(password: &[u8], salt: &[u8]) -> Option<[u8; 32]> {
    let mut input = password.to_vec();
    input.extend_from_slice(salt);
    let mut k = Sha256::digest(&input).to_vec();
    let mut last = 0_u8;
    for round in 0..MAX_HARDENED_ROUNDS {
        if round >= MIN_HARDENED_ROUNDS && usize::from(last).saturating_add(32) <= round {
            return k.get(..32)?.try_into().ok();
        }
        let mut unit = password.to_vec();
        unit.extend_from_slice(&k);
        let mut block = unit.repeat(64);
        let len = block.len();
        let encrypted = cbc::Encryptor::<Aes128>::new_from_slices(k.get(..16)?, k.get(16..32)?)
            .ok()?
            .encrypt_padded_mut::<NoPadding>(&mut block, len)
            .ok()?;
        last = *encrypted.last()?;
        let selector: u32 = encrypted
            .get(..16)?
            .iter()
            .map(|byte| u32::from(*byte))
            .sum();
        k = match selector % 3 {
            0 => Sha256::digest(encrypted).to_vec(),
            1 => Sha384::digest(encrypted).to_vec(),
            _ => Sha512::digest(encrypted).to_vec(),
        };
    }
    None
}

type Dict = Vec<(Vec<u8>, Value)>;

/// The few kinds of object this module reads. Anything else is `Other`.
#[derive(Debug, PartialEq)]
enum Value {
    Int(i64),
    Bool(bool),
    Str(Vec<u8>),
    Name(Vec<u8>),
    Array(Vec<Value>),
    Dict(Dict),
    Ref(u32, u32),
    Other,
}

fn get<'a>(dictionary: &'a Dict, key: &[u8]) -> Option<&'a Value> {
    dictionary
        .iter()
        .rev()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

fn int(dictionary: &Dict, key: &[u8]) -> Option<i64> {
    match get(dictionary, key)? {
        Value::Int(n) => Some(*n),
        _ => None,
    }
}

fn string<'a>(dictionary: &'a Dict, key: &[u8]) -> Option<&'a [u8]> {
    match get(dictionary, key)? {
        Value::Str(bytes) => Some(bytes),
        _ => None,
    }
}

/// The start of the last match of `needle` that begins before `end`.
fn rfind(haystack: &[u8], needle: &[u8], end: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack
        .get(..end)?
        .windows(needle.len())
        .rposition(|window| window == needle)
}

/// The dictionary the last `/Encrypt` names: written in place, or the object it references. An
/// object inside a compressed object stream has no `N G obj` header, so it is not found.
fn encrypt_dictionary(bytes: &[u8]) -> Option<Dict> {
    let name = b"/Encrypt";
    let mut end = bytes.len();
    for _ in 0..MAX_CANDIDATES {
        let at = rfind(bytes, name, end)?;
        end = at;
        let mut cursor = Cursor::at(bytes, at.saturating_add(name.len()));
        // `/EncryptMetadata` begins with the same eight bytes.
        if cursor.peek().is_some_and(is_regular) {
            continue;
        }
        return match cursor.parse_value(0)? {
            Value::Dict(dictionary) => Some(dictionary),
            Value::Ref(number, generation) => object_dictionary(bytes, number, generation),
            _ => None,
        };
    }
    None
}

fn object_dictionary(bytes: &[u8], number: u32, generation: u32) -> Option<Dict> {
    let header = format!("{number} {generation} obj").into_bytes();
    let mut end = bytes.len();
    for _ in 0..MAX_CANDIDATES {
        let at = rfind(bytes, &header, end)?;
        end = at;
        // "12 0 obj" ends in "2 0 obj".
        let before = at.checked_sub(1).and_then(|index| bytes.get(index));
        if before.is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let mut cursor = Cursor::at(bytes, at.saturating_add(header.len()));
        return match cursor.parse_value(0)? {
            Value::Dict(dictionary) => Some(dictionary),
            _ => None,
        };
    }
    None
}

/// The first string of each `/ID` array in the file, latest first. None where there is none.
fn ids(bytes: &[u8]) -> Option<Vec<Vec<u8>>> {
    let name = b"/ID";
    let mut found = Vec::new();
    let mut end = bytes.len();
    // Attempts are counted as well as finds, so a file full of `/ID` text that is not an array
    // costs a bounded number of parses.
    for _ in 0..MAX_CANDIDATES {
        if found.len() >= MAX_IDS {
            break;
        }
        let Some(at) = rfind(bytes, name, end) else {
            break;
        };
        end = at;
        let mut cursor = Cursor::at(bytes, at.saturating_add(name.len()));
        if cursor.peek().is_some_and(is_regular) {
            continue;
        }
        if let Some(Value::Array(items)) = cursor.parse_value(0)
            && let Some(Value::Str(first)) = items.into_iter().next()
        {
            found.push(first);
        }
    }
    if found.is_empty() { None } else { Some(found) }
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn is_regular(byte: u8) -> bool {
    !is_whitespace(byte) && !is_delimiter(byte)
}

/// A non-negative or signed integer of at most 18 digits, and nothing else.
fn parse_int(token: &[u8]) -> Option<i64> {
    let (negative, digits) = match token.split_first()? {
        (b'-', rest) => (true, rest),
        (b'+', rest) => (false, rest),
        _ => (false, token),
    };
    if digits.is_empty() || digits.len() > 18 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut value: i64 = 0;
    for digit in digits {
        value = value
            .checked_mul(10)?
            .checked_add(i64::from(digit.checked_sub(b'0')?))?;
    }
    Some(if negative { -value } else { value })
}

/// A position in the file. It only moves forward, a byte at a time or past a token, and never
/// beyond the end.
struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Cursor<'a> {
    fn at(bytes: &'a [u8], position: usize) -> Self {
        Self {
            bytes,
            position: position.min(bytes.len()),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn peek_second(&self) -> Option<u8> {
        self.bytes.get(self.position.saturating_add(1)).copied()
    }

    fn bump(&mut self) {
        self.position = self.position.saturating_add(1).min(self.bytes.len());
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.peek() {
            if is_whitespace(byte) {
                self.bump();
            } else if byte == b'%' {
                while self.peek().is_some_and(|c| c != b'\n' && c != b'\r') {
                    self.bump();
                }
            } else {
                break;
            }
        }
    }

    fn token(&mut self) -> &'a [u8] {
        let start = self.position;
        while self.peek().is_some_and(is_regular) {
            self.bump();
        }
        self.bytes.get(start..self.position).unwrap_or_default()
    }

    /// Reads one object, and consumes at least one byte or returns `None`.
    fn parse_value(&mut self, depth: u8) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.skip_whitespace();
        match self.peek()? {
            b'<' if self.peek_second() == Some(b'<') => self.dictionary(depth),
            b'<' => self.hex_string().map(Value::Str),
            b'(' => self.literal_string().map(Value::Str),
            b'/' => self.name().map(Value::Name),
            b'[' => self.array(depth),
            b'0'..=b'9' | b'+' | b'-' | b'.' => self.number_or_reference(),
            _ => match self.token() {
                b"true" => Some(Value::Bool(true)),
                b"false" => Some(Value::Bool(false)),
                b"" => None,
                _ => Some(Value::Other),
            },
        }
    }

    fn dictionary(&mut self, depth: u8) -> Option<Value> {
        self.bump();
        self.bump();
        let mut entries = Vec::new();
        loop {
            self.skip_whitespace();
            if self.peek() == Some(b'>') && self.peek_second() == Some(b'>') {
                self.bump();
                self.bump();
                return Some(Value::Dict(entries));
            }
            if self.peek()? != b'/' {
                return None;
            }
            let key = self.name()?;
            let value = self.parse_value(depth.saturating_add(1))?;
            entries.push((key, value));
            if entries.len() > MAX_ITEMS {
                return None;
            }
        }
    }

    fn array(&mut self, depth: u8) -> Option<Value> {
        self.bump();
        let mut items = Vec::new();
        loop {
            self.skip_whitespace();
            if self.peek()? == b']' {
                self.bump();
                return Some(Value::Array(items));
            }
            items.push(self.parse_value(depth.saturating_add(1))?);
            if items.len() > MAX_ITEMS {
                return None;
            }
        }
    }

    fn name(&mut self) -> Option<Vec<u8>> {
        self.bump();
        let token = self.token();
        if token.len() > MAX_NAME {
            return None;
        }
        Some(token.to_vec())
    }

    fn hex_string(&mut self) -> Option<Vec<u8>> {
        self.bump();
        let mut out = Vec::new();
        let mut high: Option<u8> = None;
        loop {
            let byte = self.peek()?;
            self.bump();
            let nibble = match byte {
                b'>' => {
                    if let Some(high) = high {
                        out.push(high << 4);
                    }
                    return Some(out);
                }
                c if is_whitespace(c) => continue,
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return None,
            };
            match high.take() {
                Some(high) => out.push((high << 4) | nibble),
                None => high = Some(nibble),
            }
            if out.len() > MAX_STRING {
                return None;
            }
        }
    }

    fn literal_string(&mut self) -> Option<Vec<u8>> {
        self.bump();
        let mut out = Vec::new();
        let mut open: u32 = 0;
        loop {
            let byte = self.peek()?;
            self.bump();
            match byte {
                b'(' => {
                    open = open.saturating_add(1);
                    out.push(byte);
                }
                b')' if open == 0 => return Some(out),
                b')' => {
                    open = open.saturating_sub(1);
                    out.push(byte);
                }
                b'\\' => {
                    let escaped = self.peek()?;
                    self.bump();
                    match escaped {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut value = u32::from(escaped - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(digit @ b'0'..=b'7') => {
                                        value = value * 8 + u32::from(digit - b'0');
                                        self.bump();
                                    }
                                    _ => break,
                                }
                            }
                            out.push(u8::try_from(value & 0xFF).ok()?);
                        }
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.bump();
                            }
                        }
                        b'\n' => {}
                        other => out.push(other),
                    }
                }
                b'\r' => {
                    if self.peek() == Some(b'\n') {
                        self.bump();
                    }
                    out.push(b'\n');
                }
                _ => out.push(byte),
            }
            if out.len() > MAX_STRING {
                return None;
            }
        }
    }

    fn number_or_reference(&mut self) -> Option<Value> {
        let token = self.token();
        let number = parse_int(token);
        let Some(number) = number else {
            return if token.is_empty() {
                None
            } else {
                Some(Value::Other)
            };
        };
        if token.iter().all(u8::is_ascii_digit) {
            let after_number = self.position;
            if let Some(reference) = self.reference_tail(number) {
                return Some(reference);
            }
            self.position = after_number;
        }
        Some(Value::Int(number))
    }

    /// What follows `N` in `N G R`.
    fn reference_tail(&mut self, number: i64) -> Option<Value> {
        self.skip_whitespace();
        let generation_token = self.token();
        if !generation_token.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let generation = parse_int(generation_token)?;
        self.skip_whitespace();
        if self.peek() != Some(b'R') {
            return None;
        }
        self.bump();
        if self.peek().is_some_and(is_regular) {
            return None;
        }
        Some(Value::Ref(
            u32::try_from(number).ok()?,
            u32::try_from(generation).ok()?,
        ))
    }
}
