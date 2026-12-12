//! `bravebot --handle-uri <link>`: the program a `bravebot://open` link starts (LINK-1).
//!
//! The link comes from outside the machine: any page can offer one. So the reading here is strict
//! and has no way of being asked for more than a directory and some words. What the words are is
//! never looked at: they are carried to the box as a paste is, and the only decisions made here are
//! about the link's own shape and about which directory the session may start in.

use bravebot_core::spelling::is_network_path;
use bravebot_filetype::network_path::is_network_path as path_is_network_path;
use bravebot_i18n::t;
use std::path::{Path, PathBuf};

/// The most of a link read. An operating system hands a handler what the page gave it, and a link
/// longer than the least any of them passes along has been cut somewhere already.
pub(crate) const MAX_BYTES: usize = 8 * 1024;

/// What a link asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Link {
    /// The directory it named, which is a request and not yet where the session starts.
    pub(crate) dir: Option<PathBuf>,
    /// The words for the box, as the link wrote them.
    pub(crate) prompt: Option<String>,
}

/// Why a link is not read at all.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Not `bravebot://open`, with nothing but a query after it.
    NotALink,
    /// Longer than [`MAX_BYTES`].
    TooLong,
    /// A parameter other than `dir` and `prompt`, or one given twice. Not named in the message: the
    /// name is the link's own text.
    Parameter,
    /// A percent escape that is not two hex digits, bytes that are not UTF-8, or a NUL.
    Encoding,
    /// A `dir` that is not an absolute path.
    Directory,
    /// A `dir` that is a network or device path (`\\host\share`, `//host/share`, `\\?\UNC\...`,
    /// `\\.\...`). Told from its text, on every host, before any file-system call, since on
    /// Windows a call on one connects to the host it names. Not named in the message: the path is
    /// the link's own text.
    NetworkPath,
}

impl Refused {
    pub(crate) fn said(&self) -> String {
        match self {
            Refused::NotALink => t!(deep_link_not_a_link).to_string(),
            Refused::TooLong => t!(deep_link_too_long, limit = MAX_BYTES),
            Refused::Parameter => t!(deep_link_parameter).to_string(),
            Refused::Encoding => t!(deep_link_encoding).to_string(),
            Refused::Directory => t!(deep_link_directory).to_string(),
            Refused::NetworkPath => t!(deep_link_network_path).to_string(),
        }
    }
}

/// The link `text` is, or why it is none.
///
/// Only `dir` and `prompt` are read. Anything else is refused rather than ignored, so a link that
/// asked for a mode, a tool or `--dangerously-skip-permissions` starts nothing at all instead of a
/// session that quietly dropped the part that mattered.
pub(crate) fn parse(text: &str) -> Result<Link, Refused> {
    if text.len() > MAX_BYTES {
        return Err(Refused::TooLong);
    }
    let rest = strip_prefix_ignoring_case(text, "bravebot://open").ok_or(Refused::NotALink)?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let query = match rest {
        "" => "",
        _ => rest.strip_prefix('?').ok_or(Refused::NotALink)?,
    };
    let mut link = Link {
        dir: None,
        prompt: None,
    };
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "dir" if link.dir.is_none() => {
                let text = decode(value)?;
                // Read from the text, before a `Path` is made of it and before any call on it: on
                // Windows `is_dir` and `canonicalize` of `\\host\share` connect to the host, and
                // `Path` knows those prefixes only where it is compiled for Windows (LINK-3).
                if is_network_path(&text) {
                    return Err(Refused::NetworkPath);
                }
                let dir = PathBuf::from(text);
                if !dir.is_absolute() {
                    return Err(Refused::Directory);
                }
                link.dir = Some(dir);
            }
            "prompt" if link.prompt.is_none() => link.prompt = Some(decode(value)?),
            _ => return Err(Refused::Parameter),
        }
    }
    Ok(link)
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// `value` with its percent escapes resolved, `+` read as a space as a form writes it.
fn decode(value: &str) -> Result<String, Refused> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let pair = bytes.get(index + 1..index + 3).ok_or(Refused::Encoding)?;
                // Checked here, since `from_str_radix` takes a leading `+` and `%+1` would be a byte.
                if !pair.iter().all(u8::is_ascii_hexdigit) {
                    return Err(Refused::Encoding);
                }
                let pair = std::str::from_utf8(pair).map_err(|_| Refused::Encoding)?;
                out.push(u8::from_str_radix(pair, 16).map_err(|_| Refused::Encoding)?);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    if out.contains(&0) {
        return Err(Refused::Encoding);
    }
    String::from_utf8(out).map_err(|_| Refused::Encoding)
}

/// Where the session starts, and the sentence that says so where it is not where the link asked.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) start_in: Option<PathBuf>,
    pub(crate) note: Option<String>,
}

/// Where a session opened by `asked` starts (LINK-3).
///
/// In the directory the link named only where `listed` says a person already vouched for it, which
/// is the answer a session there would have kept ([`bravebot_agent::trusted::honoured`]) and not
/// something the link can supply. Otherwise the person's home directory, with a note, since a link
/// that named a place nobody trusted would otherwise open a session in the one directory the page
/// chose. A link naming no directory starts in the home directory and says nothing, since a
/// handler run from a shell would otherwise load the settings and instructions of wherever it was.
///
/// A network or device path is never asked about: neither `listed` nor the file system is called
/// for it, so it goes home with the note. [`parse`] refuses one before this is reached, and this
/// holds for a caller that did not come through it. For any other directory `listed` is asked
/// first, so `place` itself makes no file-system call on one nobody vouched for. What `listed`
/// does is its own: [`bravebot_agent::trusted::honoured`] resolves the directory to find the record
/// of an answer about it, which is a call on a directory of this machine, and a link to a directory
/// that nobody vouched for is not started in.
pub(crate) fn place(
    asked: Option<&Path>,
    home: Option<&Path>,
    listed: impl FnOnce(&Path) -> bool,
) -> Placement {
    place_with(asked, home, listed, Path::is_dir)
}

/// [`place`] with the directory probe supplied, so a test can count the calls that reach the file
/// system. `is_dir` is the only file-system call `place` makes of its own.
fn place_with(
    asked: Option<&Path>,
    home: Option<&Path>,
    listed: impl FnOnce(&Path) -> bool,
    is_dir: impl FnOnce(&Path) -> bool,
) -> Placement {
    let Some(asked) = asked else {
        return Placement {
            start_in: home.map(Path::to_path_buf),
            note: None,
        };
    };
    if !path_is_network_path(asked) && listed(asked) && is_dir(asked) {
        return Placement {
            start_in: Some(asked.to_path_buf()),
            note: None,
        };
    }
    Placement {
        start_in: home.map(Path::to_path_buf),
        // Debug-escaped, since the path is the link's own text and may hold a control character.
        note: Some(t!(deep_link_started_in_home, dir = format!("{asked:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(text: &str) -> String {
        parse(text).unwrap().prompt.unwrap()
    }

    /// LINK-1: the directory and the prompt come out as the link wrote them, decoded.
    #[test]
    fn a_link_gives_its_directory_and_its_prompt_decoded() {
        let link =
            parse("bravebot://open?dir=%2Fsrv%2Fmy%20app&prompt=fix+the+test%0Aplease").unwrap();
        assert_eq!(link.dir, Some(PathBuf::from("/srv/my app")));
        assert_eq!(link.prompt.as_deref(), Some("fix the test\nplease"));
        assert_eq!(
            parse("BraveBot://Open/").unwrap(),
            Link {
                dir: None,
                prompt: None
            }
        );
        assert_eq!(prompt("bravebot://open?prompt=%E2%9C%93"), "✓");
    }

    /// LINK-2: a parameter that is not `dir` or `prompt`, or one given twice, refuses the whole link,
    /// so a mode, a tool or the flag that skips permissions cannot ride along and be dropped.
    #[test]
    fn a_link_asking_for_anything_else_is_refused_whole() {
        for text in [
            "bravebot://open?prompt=hi&mode=bypass",
            "bravebot://open?dangerously-skip-permissions=1",
            "bravebot://open?tool=run&prompt=hi",
            "bravebot://open?prompt=hi&prompt=again",
            "bravebot://open?dir=/a&dir=/b",
            "bravebot://open?%70rompt=hi",
            "bravebot://open?model=x",
        ] {
            assert_eq!(parse(text), Err(Refused::Parameter), "{text}");
        }
    }

    /// LINK-1: only the one address is a link.
    #[test]
    fn only_bravebot_open_is_a_link() {
        for text in [
            "https://open?prompt=hi",
            "bravebot://opens?prompt=hi",
            "bravebot://open/extra?prompt=hi",
            "bravebot://open#prompt=hi",
            "bravebot:open?prompt=hi",
            "",
            "-p",
        ] {
            assert_eq!(parse(text), Err(Refused::NotALink), "{text}");
        }
    }

    /// LINK-1: bad escapes, bytes that are not text and a NUL are refused, and so is a length past
    /// the cap.
    #[test]
    fn a_link_that_does_not_decode_to_text_is_refused() {
        for text in [
            "bravebot://open?prompt=%",
            "bravebot://open?prompt=%4",
            "bravebot://open?prompt=%zz",
            "bravebot://open?prompt=%+1",
            "bravebot://open?prompt=%-1",
            "bravebot://open?prompt=%ff",
            "bravebot://open?prompt=a%00b",
        ] {
            assert_eq!(parse(text), Err(Refused::Encoding), "{text}");
        }
        let long = format!("bravebot://open?prompt={}", "a".repeat(MAX_BYTES));
        assert_eq!(parse(&long), Err(Refused::TooLong));
        let at_the_cap = format!("bravebot://open?prompt={}", "a".repeat(MAX_BYTES - 23));
        assert!(parse(&at_the_cap).is_ok());
    }

    /// LINK-3: a relative directory names nothing the link could know about, so it is refused.
    #[test]
    fn a_relative_directory_is_refused() {
        for text in [
            "bravebot://open?dir=src",
            "bravebot://open?dir=",
            "bravebot://open?dir=..%2F..",
        ] {
            assert_eq!(parse(text), Err(Refused::Directory), "{text}");
        }
    }

    /// LINK-3: a `dir` that is a share, a verbatim share or a device path is refused with the link,
    /// read from its text so the answer is the same on every host, whatever separators it mixes and
    /// however the percent escapes spell them. A directory on this machine is not one of them: the
    /// verbatim form of a drive and an ordinary absolute path are not refused as a network path.
    #[test]
    fn a_network_path_as_the_directory_is_refused_from_its_text() {
        for dir in [
            "%5C%5Chost%5Cshare%5Cx",
            "%5C%5C192.0.2.55%5Cshare%5Cx",
            "%2F%2Fhost%2Fshare%2Fx",
            "%5C%2Fhost%5Cshare",
            "%2F%5Chost%2Fshare",
            "%5C%5C%3F%5CUNC%5Chost%5Cshare%5Cx",
            "%5C%5C%3F%5Cunc%5Chost%5Cshare%5Cx",
            "%5C%5C.%5Cpipe%5Cx",
            "%5C%5C.%5CC%3A%5Cother",
            "%5C%5Clocalhost%5CC%24%5Cwork",
            "%5C%3F%3F%5CUNC%5Chost%5Cshare",
        ] {
            let text = format!("bravebot://open?prompt=hi&dir={dir}");
            assert_eq!(parse(&text), Err(Refused::NetworkPath), "{text}");
        }
        // Not told to be a network path: the verbatim form of a drive and a drive path are
        // directories on this machine. Where the host does not read them as absolute they are
        // refused as that, and where it does they are kept.
        for dir in ["%5C%5C%3F%5CC%3A%5Cwork", "C%3A%5Cwork", "%2Fsrv%2Fapp"] {
            let text = format!("bravebot://open?dir={dir}");
            assert_ne!(parse(&text), Err(Refused::NetworkPath), "{text}");
        }
        // A directory that is absolute on the host is kept, so a host that read it as a network
        // path or as not absolute would refuse every directory.
        let dir = if cfg!(windows) {
            "C%3A%5Csrv%5Capp"
        } else {
            "%2Fsrv%2Fapp"
        };
        assert!(parse(&format!("bravebot://open?dir={dir}")).is_ok());
    }

    /// LINK-1, LINK-3: the refusal of a network path names its kind and differs from the refusal of
    /// a relative directory. That the refusal does not repeat the path, which is the sender's text,
    /// is pinned by `a_link_that_asks_for_more_or_is_switched_off_starts_nothing` in `running.rs`,
    /// which checks that stderr holds no `attacker-host`.
    #[test]
    fn the_refusal_of_a_network_path_names_its_kind_and_differs_from_a_relative_directory() {
        let said = Refused::NetworkPath.said();
        assert_ne!(said, Refused::Directory.said());
        assert!(said.contains("network"), "{said}");
    }

    /// LINK-3: `place` asks `listed` about a directory before it looks at the file system itself,
    /// so it makes no call on a directory nobody vouched for. A directory that is not there is
    /// still answered with the home directory and the note after `listed` said yes.
    #[test]
    fn the_list_of_vouched_directories_is_asked_before_the_directory_is_looked_at() {
        let home = Path::new("/home/person");
        let missing = Path::new("/no/such/directory/anywhere");
        let asked = std::cell::Cell::new(false);
        let placed = place(Some(missing), Some(home), |_| {
            asked.set(true);
            true
        });
        assert!(
            asked.get(),
            "a directory was looked at before `listed` was asked"
        );
        assert_eq!(placed.start_in.as_deref(), Some(home));
        assert!(placed.note.is_some());
    }

    /// LINK-3: `place` asks neither `listed` nor the file system about a network path, so it cannot
    /// make a Windows host connect to the machine the path names. The calls are counted through the
    /// probes `place_with` takes, so a refusal that still reached either one fails here whether or not
    /// the call would have stalled or failed promptly. An ordinary directory is the control: both
    /// probes are called for it, so a `place` that never called them would not pass.
    ///
    /// The failure this rejects is the text check moved after, or removed from, the `listed` call or
    /// the directory probe.
    #[test]
    fn a_network_path_is_not_looked_at_or_listed_by_place() {
        use std::cell::Cell;

        let home = Path::new("/home/person");
        let probed = |asked: &Path| {
            let listed = Cell::new(0);
            let looked_at = Cell::new(0);
            let placed = place_with(
                Some(asked),
                Some(home),
                |_| {
                    listed.set(listed.get() + 1);
                    true
                },
                |_| {
                    looked_at.set(looked_at.get() + 1);
                    true
                },
            );
            (placed, listed.get(), looked_at.get())
        };

        let (control, listed, looked_at) = probed(Path::new("/srv/app"));
        assert_eq!(control.start_in.as_deref(), Some(Path::new("/srv/app")));
        assert_eq!((listed, looked_at), (1, 1), "the control was not probed");

        for share in [
            r"\\192.0.2.55\share\x",
            r"\\.\pipe\x",
            r"\\?\UNC\host\share",
            r"\??\UNC\host\share",
        ] {
            let (placed, listed, looked_at) = probed(Path::new(share));
            assert_eq!(
                (listed, looked_at),
                (0, 0),
                "{share}: `listed` or the file system was asked about a share"
            );
            assert_eq!(placed.start_in.as_deref(), Some(home), "{share}");
            assert!(placed.note.is_some(), "{share}");
        }
    }

    /// LINK-3, PATH-003: a directory whose name is not text is passed to both probes and returned as
    /// the name it has, and not as a rendering of it. `/srv/app-\xff` and `/srv/app-\u{FFFD}` are two
    /// directories, so a `place` that rebuilt the path from its lossy text would hand the probes, or
    /// return, the other one.
    ///
    /// The failure this rejects: the path rebuilt from `to_string_lossy` before it reaches `listed`,
    /// the directory probe or the placement.
    #[cfg(unix)]
    #[test]
    fn a_directory_whose_name_is_not_text_reaches_the_probes_and_the_placement_as_it_is() {
        use std::cell::RefCell;
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::path::PathBuf;

        let not_text = Path::new(OsStr::from_bytes(b"/srv/app-\xff"));
        let lookalike = Path::new("/srv/app-\u{FFFD}");
        assert_ne!(not_text, lookalike, "the pair is one name");
        let home = Path::new("/home/person");

        for asked in [not_text, lookalike] {
            let listed_with = RefCell::new(Vec::<PathBuf>::new());
            let looked_at_with = RefCell::new(Vec::<PathBuf>::new());
            let placed = place_with(
                Some(asked),
                Some(home),
                |path| {
                    listed_with.borrow_mut().push(path.to_path_buf());
                    true
                },
                |path| {
                    looked_at_with.borrow_mut().push(path.to_path_buf());
                    true
                },
            );
            assert_eq!(*listed_with.borrow(), [asked.to_path_buf()], "{asked:?}");
            assert_eq!(*looked_at_with.borrow(), [asked.to_path_buf()], "{asked:?}");
            assert_eq!(placed.start_in.as_deref(), Some(asked), "{asked:?}");
        }
    }

    /// LINK-3: `//` before a real directory is an ordinary directory to a host that separates with
    /// `/` alone and a network path to the text check, so `place` sends it home on that host even
    /// where `listed` says yes. This shows the refusal is made from the text and not by the host.
    #[cfg(unix)]
    #[test]
    fn a_real_directory_spelled_with_two_leading_separators_is_not_entered() {
        let home = Path::new("/home/person");
        let real = format!("/{}", env!("CARGO_MANIFEST_DIR"));
        assert!(Path::new(&real).is_dir(), "{real} is not a directory here");
        let placed = place(Some(Path::new(&real)), Some(home), |_| true);
        assert_eq!(
            placed.start_in.as_deref(),
            Some(home),
            "{real} was entered as a directory"
        );
        assert!(placed.note.is_some());
    }

    /// LINK-3: the link cannot make a directory trusted. The only thing that puts it in the
    /// session's way is an answer a person already gave, asked here through `listed`.
    #[test]
    fn a_directory_nobody_vouched_for_starts_in_home_and_says_so() {
        let home = Path::new("/home/person");
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let listed = place(Some(&here), Some(home), |_| true);
        assert_eq!(listed.start_in.as_deref(), Some(here.as_path()));
        assert_eq!(listed.note, None);

        assert_eq!(
            place(None, Some(home), |_| false),
            Placement {
                start_in: Some(home.to_path_buf()),
                note: None
            },
            "a link naming no directory did not start in home"
        );

        let unlisted = place(Some(&here), Some(home), |_| false);
        assert_eq!(unlisted.start_in.as_deref(), Some(home));
        assert!(unlisted.note.is_some(), "the move to home went unsaid");

        let missing = Path::new("/no/such/directory/anywhere");
        let gone = place(Some(missing), Some(home), |_| true);
        assert_eq!(
            gone.start_in.as_deref(),
            Some(home),
            "a directory that is not there was entered"
        );
        assert!(gone.note.is_some());
    }

    /// LINK-3: a path with a control character is said escaped, not written to the transcript raw.
    #[test]
    fn the_note_does_not_carry_a_control_character_raw() {
        let said = place(Some(Path::new("/a\u{1b}[2Jb")), None, |_| false)
            .note
            .unwrap();
        assert!(!said.contains('\u{1b}'), "{said:?}");
    }
}
