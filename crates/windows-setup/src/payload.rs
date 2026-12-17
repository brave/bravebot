//! Reads the payload: the files the setup program installs, which a release appends to the setup
//! program itself.
//!
//! contrib/sign-windows-app.py writes the installer as the setup program's executable, the one the
//! cross-build makes of main.rs, then the payload, then zero to seven bytes of padding and a
//! trailer, and signs the result. Signing appends the certificate table, so the setup program finds
//! the trailer in the 64 bytes before the table its PE header points at, or at the end of the file
//! when it is unsigned:
//!
//! | Trailer field | Size |
//! | --- | --- |
//! | `BBSETUP\0` | 8 |
//! | format version, 1 | u32 |
//! | compression: 0 stored, 1 raw DEFLATE | u32 |
//! | offset of the payload in the file | u64 |
//! | length of the payload | u64 |
//! | SHA-256 of the payload | 32 |
//!
//! The trailer's SHA-256 is also in the setup program's section `.bbsetup`, where the script writes
//! it before signing. The setup program refuses a payload whose hash differs from the one there.
//! Windows maps the section into memory when the program starts, and nothing can change it there.
//! The file the program started from can change, though: it can be renamed while the program runs,
//! and another file put in its place. This matters for an install for the machine, which runs as an
//! administrator after UAC checked the signature of a file in a directory that others may write.
//!
//! Every integer is little-endian. Uncompressed, the payload is a list of files, each a u16 length,
//! that many bytes of name in UTF-8 with `/` between the parts, a u64 size and that many bytes, and
//! the list ends with a length of zero. Nothing else is in it: no directories, links or modes.
//!
//! A release installer is compressed, since it is what a person downloads. An update payload can be
//! stored, so that the files are in it byte for byte and a binary diff against the last release
//! finds them.

use crate::Error;
use flate2::bufread::DeflateDecoder;
use sha2::{Digest, Sha256};
use std::io::{self, BufReader, Read, Seek, SeekFrom};

const MAGIC: &[u8; 8] = b"BBSETUP\0";
const FORMAT_VERSION: u32 = 1;
pub const TRAILER_LEN: usize = 64;
const MAX_NAME_LEN: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    Stored,
    Deflate,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Trailer {
    pub compression: Compression,
    pub offset: u64,
    pub length: u64,
    pub sha256: [u8; 32],
}

/// Read the payload of `file`, an executable with a payload as above, and hand each file in it to
/// `visit` with its name and contents. `sha256` is the hash from the section `.bbsetup`. Whatever
/// `visit` was handed is only to be kept if this then returns `Ok`: only then has the whole payload
/// been read and found to have that hash.
pub fn read<F, V>(file: &mut F, sha256: &[u8; 32], mut visit: V) -> Result<(), Error>
where
    F: Read + Seek,
    V: FnMut(&str, &mut dyn Read) -> Result<(), Error>,
{
    if *sha256 == [0; 32] {
        return Err(Error::new(
            "this program carries no payload: run the installer a release built",
        ));
    }
    let trailer = find_trailer(file)?;
    if trailer.sha256 != *sha256 {
        return Err(Error::new(
            "the payload is not the one this program was built with: its file changed after it started",
        ));
    }
    file.seek(SeekFrom::Start(trailer.offset))?;
    let mut hashing = Hashing {
        inner: file.take(trailer.length),
        hasher: Sha256::new(),
    };
    let goes_on = match trailer.compression {
        Compression::Stored => {
            read_entries(&mut hashing, &mut visit)?;
            hashing.read(&mut [0])? != 0
        }
        Compression::Deflate => {
            let mut decoder = DeflateDecoder::new(BufReader::new(&mut hashing));
            read_entries(&mut decoder, &mut visit)?;
            decoder.read(&mut [0])? != 0
        }
    };
    if goes_on {
        return Err(Error::new("the payload goes on after its last file"));
    }
    io::copy(&mut hashing, &mut io::sink())?;
    if hashing.hasher.finalize().as_slice() != trailer.sha256 {
        return Err(Error::new(
            "the payload does not have the hash its trailer says: the download may be damaged",
        ));
    }
    Ok(())
}

/// Finds the trailer of `file`. It is the last thing before the certificate table the PE header
/// points at, or the last thing in the file when there is no table.
pub fn find_trailer<F: Read + Seek>(file: &mut F) -> Result<Trailer, Error> {
    let length = file.seek(SeekFrom::End(0))?;
    let end = match certificate_table(file)? {
        Some((offset, size))
            if offset
                .checked_add(size)
                .is_some_and(|table_end| table_end <= length) =>
        {
            offset
        }
        Some(_) => {
            return Err(Error::new(
                "the certificate table goes past the end of the file",
            ));
        }
        None => length,
    };
    let start = end.checked_sub(TRAILER_LEN as u64).ok_or_else(|| {
        Error::new("this program carries no payload: run the installer a release built")
    })?;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = [0u8; TRAILER_LEN];
    file.read_exact(&mut bytes)?;
    let result = parse_trailer(&bytes, start)?;
    Ok(result)
}

fn parse_trailer(bytes: &[u8; TRAILER_LEN], start: u64) -> Result<Trailer, Error> {
    if &bytes[..8] != MAGIC {
        return Err(Error::new(
            "this program carries no payload: run the installer a release built",
        ));
    }
    let version = u32::from_le_bytes(array(&bytes[8..12]));
    if version != FORMAT_VERSION {
        return Err(Error::new(format!(
            "the payload has format {version}, and this program reads {FORMAT_VERSION}"
        )));
    }
    let compression = match u32::from_le_bytes(array(&bytes[12..16])) {
        0 => Compression::Stored,
        1 => Compression::Deflate,
        other => {
            return Err(Error::new(format!(
                "the payload is compressed with method {other}, which this program does not know"
            )));
        }
    };
    let offset = u64::from_le_bytes(array(&bytes[16..24]));
    let length = u64::from_le_bytes(array(&bytes[24..32]));
    let payload_end = offset
        .checked_add(length)
        .filter(|payload_end| *payload_end <= start);
    if payload_end.is_none_or(|payload_end| start - payload_end >= 8) {
        return Err(Error::new(
            "the payload's trailer does not describe where the payload is",
        ));
    }
    let result = Trailer {
        compression,
        offset,
        length,
        sha256: array(&bytes[32..64]),
    };
    Ok(result)
}

/// Returns the offset and size of the certificate table in the header of the PE image `file`, if it
/// has one. Signing appends the table and points the header's security directory at it.
fn certificate_table<F: Read + Seek>(file: &mut F) -> Result<Option<(u64, u64)>, Error> {
    let not_pe = || Error::new("this program is not a PE image");
    file.seek(SeekFrom::Start(0x3c))?;
    let pe = u64::from(read_u32(file)?);
    file.seek(SeekFrom::Start(pe))?;
    if read_u32(file)? != u32::from_le_bytes(*b"PE\0\0") {
        return Err(not_pe());
    }
    let optional = pe + 4 + 20;
    file.seek(SeekFrom::Start(optional))?;
    // The count of data directories and where they start differ between PE32 and PE32+.
    let (count_at, directories_at) = match read_u16(file)? {
        0x10b => (92, 96),
        0x20b => (108, 112),
        _ => return Err(not_pe()),
    };
    file.seek(SeekFrom::Start(optional + count_at))?;
    if read_u32(file)? < 5 {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(optional + directories_at + 4 * 8))?;
    let offset = u64::from(read_u32(file)?);
    let size = u64::from(read_u32(file)?);
    let result = (size != 0).then_some((offset, size));
    Ok(result)
}

fn read_entries<R, V>(reader: &mut R, visit: &mut V) -> Result<(), Error>
where
    R: Read,
    V: FnMut(&str, &mut dyn Read) -> Result<(), Error>,
{
    loop {
        let name_len = usize::from(read_u16(reader)?);
        if name_len == 0 {
            return Ok(());
        }
        if name_len > MAX_NAME_LEN {
            return Err(Error::new(format!(
                "the payload names a file with {name_len} bytes"
            )));
        }
        let mut name = vec![0u8; name_len];
        reader.read_exact(&mut name)?;
        let name = String::from_utf8(name)
            .map_err(|_| Error::new("the payload names a file in something other than UTF-8"))?;
        check_name(&name)?;
        let size = read_u64(reader)?;
        let mut contents = reader.by_ref().take(size);
        visit(&name, &mut contents)?;
        io::copy(&mut contents, &mut io::sink())?;
        if contents.limit() != 0 {
            return Err(Error::new(format!("the payload ends inside {name}")));
        }
    }
}

/// Windows opens these names as a device, whatever extension follows them, and so it does the names
/// `COM` and `LPT` with one of `PORT_NUMBERS` after them.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
const PORT_NUMBERS: [&str; 12] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "\u{b9}", "\u{b2}", "\u{b3}",
];

/// A name in the payload names a file inside the directory it is installed into, on any Windows
/// volume, so it is held to what NTFS and the Win32 path rules accept, minus anything that would
/// mean something other than a plain file: no drive, stream, device or parent.
pub fn check_name(name: &str) -> Result<(), Error> {
    let refused = || {
        Error::new(format!(
            "the payload holds {name:?}, which is not a name for a file inside the app"
        ))
    };
    for part in name.split('/') {
        let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
        let port = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"));
        let is_device = DEVICES.contains(&stem.as_str())
            || port.is_some_and(|number| PORT_NUMBERS.contains(&number));
        let has_forbidden = part
            .chars()
            .any(|character| character.is_control() || "\\:*?\"<>|".contains(character));
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || has_forbidden
            || is_device
        {
            return Err(refused());
        }
    }
    Ok(())
}

struct Hashing<R> {
    inner: io::Take<R>,
    hasher: Sha256,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let result = self.inner.read(buffer)?;
        self.hasher.update(&buffer[..result]);
        Ok(result)
    }
}

fn read_u16(reader: &mut impl Read) -> io::Result<u16> {
    let mut bytes = [0u8; 2];
    reader.read_exact(&mut bytes)?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32(reader: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0u8; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64(reader: &mut impl Read) -> io::Result<u64> {
    let mut bytes = [0u8; 8];
    reader.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut result = [0u8; N];
    result.copy_from_slice(bytes);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression as Level;
    use flate2::write::DeflateEncoder;
    use std::io::{Cursor, Write};

    #[test]
    fn reads_every_file_of_a_compressed_payload_in_order() {
        let files = [
            ("app/Brave Bot.exe", b"MZ app".as_slice()),
            ("launcher.exe", b"MZ launcher"),
            ("setup.exe", b""),
        ];
        let executable = setup_program(&files, Compression::Deflate, None);
        assert_eq!(
            files
                .iter()
                .map(|(name, contents)| (name.to_string(), contents.to_vec()))
                .collect::<Vec<_>>(),
            read_all(executable).unwrap()
        );
    }

    #[test]
    fn reads_a_stored_payload() {
        let files = [("app/resources/app.asar", b"asar".as_slice())];
        let executable = setup_program(&files, Compression::Stored, None);
        assert_eq!(
            vec![("app/resources/app.asar".to_string(), b"asar".to_vec())],
            read_all(executable).unwrap()
        );
    }

    #[test]
    fn finds_the_trailer_before_the_certificate_table_of_a_signed_program() {
        let files = [("launcher.exe", b"MZ".as_slice())];
        let executable = setup_program(
            &files,
            Compression::Deflate,
            Some(b"a certificate table, 8-aligned".as_slice()),
        );
        assert_eq!(1, read_all(executable).unwrap().len());
    }

    #[test]
    fn refuses_a_program_without_a_payload() {
        let error = read_all(pe_header(0, 0)).unwrap_err();
        assert!(error.to_string().contains("carries no payload"), "{error}");
    }

    #[test]
    fn refuses_a_payload_whose_hash_differs() {
        let mut executable = setup_program(
            &[("launcher.exe", b"MZ launcher".as_slice())],
            Compression::Stored,
            None,
        );
        let trailer = find_trailer(&mut Cursor::new(&executable)).unwrap();
        executable[usize::try_from(trailer.offset).unwrap() + 4] ^= 1;
        let error = read_all(executable).unwrap_err();
        assert!(error.to_string().contains("damaged"), "{error}");
    }

    #[test]
    fn refuses_a_payload_other_than_the_one_the_program_was_built_with() {
        let files = [("launcher.exe", b"MZ launcher".as_slice())];
        let built_with = setup_program(&files, Compression::Stored, None);
        let sha256 = find_trailer(&mut Cursor::new(&built_with)).unwrap().sha256;
        let other = setup_program(
            &[("launcher.exe", b"MZ another launcher".as_slice())],
            Compression::Stored,
            None,
        );
        let error = read_all_with(other, &sha256).unwrap_err();
        assert!(error.to_string().contains("not the one"), "{error}");
    }

    #[test]
    fn refuses_to_read_without_the_hash_of_a_release() {
        let executable = setup_program(
            &[("launcher.exe", b"MZ".as_slice())],
            Compression::Stored,
            None,
        );
        let error = read_all_with(executable, &[0; 32]).unwrap_err();
        assert!(error.to_string().contains("carries no payload"), "{error}");
    }

    #[test]
    fn refuses_a_trailer_that_points_outside_the_file() {
        let mut executable = setup_program(
            &[("launcher.exe", b"MZ".as_slice())],
            Compression::Stored,
            None,
        );
        let trailer = executable.len() - TRAILER_LEN;
        executable[trailer + 24..trailer + 32].copy_from_slice(&u64::MAX.to_le_bytes());
        let error = read_all(executable).unwrap_err();
        assert!(error.to_string().contains("does not describe"), "{error}");
    }

    #[test]
    fn refuses_a_certificate_table_past_the_end_of_the_file() {
        let mut executable = setup_program(
            &[("launcher.exe", b"MZ".as_slice())],
            Compression::Stored,
            None,
        );
        let end = u32::try_from(executable.len()).unwrap();
        let header = pe_header(end - 8, 16);
        executable[..header.len()].copy_from_slice(&header);
        let error = read_all(executable).unwrap_err();
        assert!(
            error.to_string().contains("past the end of the file"),
            "{error}"
        );
    }

    #[test]
    fn refuses_a_payload_that_goes_on_after_its_last_file() {
        for compression in [Compression::Stored, Compression::Deflate] {
            let mut archive = entry(b"launcher.exe", 2, b"MZ");
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.push(0);
            let executable = setup_program_of(archive, compression, None);
            let error = read_all(executable).unwrap_err();
            assert!(
                error.to_string().contains("goes on after its last file"),
                "{compression:?}: {error}"
            );
        }
    }

    #[test]
    fn refuses_a_payload_that_ends_inside_a_file() {
        let executable = setup_program_of(
            entry(b"launcher.exe", 100, b"MZ"),
            Compression::Stored,
            None,
        );
        let error = read_all(executable).unwrap_err();
        assert!(
            error.to_string().contains("ends inside launcher.exe"),
            "{error}"
        );
    }

    #[test]
    fn refuses_a_format_or_compression_it_does_not_know() {
        for (at, expected) in [(8, "has format 7"), (12, "with method 7")] {
            let mut executable = setup_program(
                &[("launcher.exe", b"MZ".as_slice())],
                Compression::Stored,
                None,
            );
            let trailer = executable.len() - TRAILER_LEN;
            executable[trailer + at..trailer + at + 4].copy_from_slice(&7u32.to_le_bytes());
            let error = read_all(executable).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn refuses_eight_bytes_of_padding_before_the_trailer() {
        let mut executable = setup_program(
            &[("launcher.exe", b"MZ".as_slice())],
            Compression::Stored,
            None,
        );
        let trailer = executable.len() - TRAILER_LEN;
        executable.splice(trailer..trailer, [0; 8]);
        let error = read_all(executable).unwrap_err();
        assert!(error.to_string().contains("does not describe"), "{error}");
    }

    #[test]
    fn refuses_a_name_that_is_too_long_or_not_utf_8() {
        let long = vec![b'a'; MAX_NAME_LEN + 1];
        for (name, expected) in [
            (long.as_slice(), "with 1025 bytes"),
            (b"app/\xff".as_slice(), "other than UTF-8"),
        ] {
            let mut archive = entry(name, 0, b"");
            archive.extend_from_slice(&0u16.to_le_bytes());
            let executable = setup_program_of(archive, Compression::Stored, None);
            let error = read_all(executable).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn refuses_names_that_are_not_plain_files_inside_the_app() {
        for name in [
            "",
            "/app",
            "app/",
            "app//x",
            "../x",
            "app/../x",
            "app/./x",
            "C:/x",
            "app/x:stream",
            "app\\x",
            "app/nul",
            "app/NUL.txt",
            "app/com1",
            "app/Lpt9.dll",
            "app/conin$",
            "app/CONOUT$.log",
            "app/com\u{b9}",
            "app/LPT\u{b3}.dll",
            "app/x.",
            "app/x ",
            "app/\u{1b}x",
            "app/x?",
        ] {
            assert!(check_name(name).is_err(), "{name:?} passed");
        }
        for name in [
            "app/Brave Bot.exe",
            "app/locales/en-US.pak",
            "app/com0",
            "app/COM10",
            "app/com\u{b4}",
            "app/conin",
            "app/console.log",
            "app/.x",
        ] {
            assert!(check_name(name).is_ok(), "{name:?} was refused");
        }
    }

    /// Reads `executable` as a setup program does whose section holds the hash in its trailer.
    fn read_all(executable: Vec<u8>) -> Result<Vec<(String, Vec<u8>)>, Error> {
        let sha256 = find_trailer(&mut Cursor::new(&executable))?.sha256;
        read_all_with(executable, &sha256)
    }

    fn read_all_with(
        executable: Vec<u8>,
        sha256: &[u8; 32],
    ) -> Result<Vec<(String, Vec<u8>)>, Error> {
        let mut result = Vec::new();
        read(&mut Cursor::new(executable), sha256, |name, contents| {
            let mut bytes = Vec::new();
            contents.read_to_end(&mut bytes)?;
            result.push((name.to_string(), bytes));
            Ok(())
        })?;
        Ok(result)
    }

    /// Builds what contrib/sign-windows-app.py writes, around a stand-in for the setup program.
    fn setup_program(
        files: &[(&str, &[u8])],
        compression: Compression,
        certificate_table: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut archive = Vec::new();
        for (name, contents) in files {
            archive.extend(entry(name.as_bytes(), contents.len() as u64, contents));
        }
        archive.extend_from_slice(&0u16.to_le_bytes());
        setup_program_of(archive, compression, certificate_table)
    }

    /// Builds an entry of an archive, which says it holds `size` bytes, whatever `contents` holds.
    fn entry(name: &[u8], size: u64, contents: &[u8]) -> Vec<u8> {
        let mut result = Vec::new();
        result.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        result.extend_from_slice(name);
        result.extend_from_slice(&size.to_le_bytes());
        result.extend_from_slice(contents);
        result
    }

    /// Builds a setup program as above, with `archive` as it is.
    fn setup_program_of(
        archive: Vec<u8>,
        compression: Compression,
        certificate_table: Option<&[u8]>,
    ) -> Vec<u8> {
        let payload = match compression {
            Compression::Stored => archive,
            Compression::Deflate => {
                let mut encoder = DeflateEncoder::new(Vec::new(), Level::best());
                encoder.write_all(&archive).unwrap();
                encoder.finish().unwrap()
            }
        };
        let mut result = pe_header(0, 0);
        let offset = result.len() as u64;
        result.extend_from_slice(&payload);
        while !(result.len() + TRAILER_LEN).is_multiple_of(8) {
            result.push(0);
        }
        result.extend_from_slice(MAGIC);
        result.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        result.extend_from_slice(&u32::from(compression == Compression::Deflate).to_le_bytes());
        result.extend_from_slice(&offset.to_le_bytes());
        result.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        result.extend_from_slice(&Sha256::digest(&payload));
        if let Some(table) = certificate_table {
            let at = u32::try_from(result.len()).unwrap();
            result.extend_from_slice(table);
            let header = pe_header(at, u32::try_from(table.len()).unwrap());
            result[..header.len()].copy_from_slice(&header);
        }
        result
    }

    /// Builds a DOS header that points at a PE32+ header with all sixteen data directories, and
    /// sets the security one to `offset` and `size`.
    fn pe_header(offset: u32, size: u32) -> Vec<u8> {
        let mut result = vec![0u8; 0x80];
        result[..2].copy_from_slice(b"MZ");
        result[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        result.extend_from_slice(b"PE\0\0");
        result.extend_from_slice(&[0u8; 20]);
        let mut optional = vec![0u8; 112 + 16 * 8];
        optional[..2].copy_from_slice(&0x20bu16.to_le_bytes());
        optional[108..112].copy_from_slice(&16u32.to_le_bytes());
        optional[144..148].copy_from_slice(&offset.to_le_bytes());
        optional[148..152].copy_from_slice(&size.to_le_bytes());
        result.extend_from_slice(&optional);
        result
    }
}
