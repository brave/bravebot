//! Whether a name is a network path, and whether the way to a file leads through a link whose
//! target is one.
//!
//! On Windows a call on a network path (`\\host\share`) connects to the host it names, so a name
//! that is one is refused from its text before any call is made on it. A symbolic link or a junction
//! in a cloned repository holds such a name as its target, chosen by the repository's author, and
//! every call that follows the link reaches the host. [`reaches_a_network_path`] reads the target of
//! each link on the way to a path, one component at a time and without following any of them, so
//! the answer is known before a call that would follow them is made.
//!
//! Nothing here touches the file system. The caller supplies the one question that needs it, what a
//! link points at, so the walk is the same on every host and a test can give it any layout.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// The most links followed by hand on the way to one path before it is taken to be a cycle, which is
/// the limit Linux puts on resolving one path.
const MOST_LINKS: usize = 40;

fn is_separator(byte: u8) -> bool {
    byte == b'\\' || byte == b'/'
}

/// Whether `bytes` begin with a drive letter and its colon, and then end or go on at a separator.
fn starts_at_a_drive(bytes: &[u8]) -> bool {
    match bytes {
        [letter, b':', rest @ ..] => {
            letter.is_ascii_alphabetic() && rest.first().is_none_or(|&byte| is_separator(byte))
        }
        _ => false,
    }
}

/// Whether `path` names a share on another machine or a device, read from its encoded bytes alone,
/// so the answer is the same on every host. Every byte the grammar names is ASCII, so the bytes are
/// matched as they are and a name that is not UTF-8 is not given a rendering to be judged by.
///
/// A name is one when it starts with two separators, each `\` or `/`: a share (`\\host\share`,
/// `//host/share`), the verbatim form of one (`\\?\UNC\host\share`) and the device forms
/// (`\\.\UNC\host\share`, `\\.\pipe\x`), in any case. The same holds for the native form
/// `\??\UNC\host\share`. The verbatim form of a drive, `\\?\C:\work` and `\??\C:\work`, is the
/// platform's own spelling of a directory on this machine and is not one. A name rooted at a drive
/// letter (`C:\work`), at the current drive (`\work`) or relative to a drive (`C:work`) is not one
/// either, and neither is a relative name. A drive letter that the machine maps to a share cannot be
/// told from its text.
///
/// A host that separates with `/` alone reads `//x` as the ordinary path `/x`, and this answers
/// `true` for it all the same, so that a name is refused alike wherever it is read.
pub fn is_network_path(path: impl AsRef<OsStr>) -> bool {
    match path.as_ref().as_encoded_bytes() {
        [first, second, rest @ ..] if is_separator(*first) && is_separator(*second) => {
            let verbatim_drive = match rest {
                [b'?', separator, tail @ ..] if is_separator(*separator) => starts_at_a_drive(tail),
                _ => false,
            };
            !verbatim_drive
        }
        [first, b'?', b'?', separator, tail @ ..]
            if is_separator(*first) && is_separator(*separator) =>
        {
            !starts_at_a_drive(tail)
        }
        _ => false,
    }
}

/// Whether `path` is a network path ([`is_network_path`]) or the way to it goes through a link whose
/// target is one.
///
/// `read_link` answers what the link at a path points at, and `None` where the path is no link or
/// cannot be asked about. It is called only for a path whose every earlier link has been followed by
/// hand, so no call it makes passes through a link this has not read: the first link with a network
/// target ends the walk before anything is asked about that target. A target that names a local
/// path is followed, relative to the directory the link is in, so a chain of links is read to its
/// end. The walk keeps `..` where a link is not on the way, as the file system does.
///
/// A path that needs more than 40 links is answered `true`, since a cycle names nothing and a
/// caller that refuses is safe.
///
/// A path and a target are judged by their encoded bytes, and each component is asked about by its
/// own spelling, so a name that is not UTF-8 is neither merged with the name its lossy rendering
/// spells nor given a rendering to be judged by.
///
/// A relative path is walked from where the call that follows it starts. A `..` with nothing
/// before it to remove is kept, so the link at `../a` is asked about as `../a` and not as `a`.
pub fn reaches_a_network_path(
    path: &Path,
    mut read_link: impl FnMut(&Path) -> Option<PathBuf>,
) -> bool {
    if is_network_path(path) {
        return true;
    }
    let steps = |path: &Path| -> Vec<PathBuf> {
        path.components()
            .rev()
            .map(|step| PathBuf::from(step.as_os_str()))
            .collect()
    };
    let mut pending = steps(path);
    let mut at = PathBuf::new();
    let mut followed = 0;
    while let Some(step) = pending.pop() {
        match step.components().next() {
            Some(Component::Normal(name)) => {
                let entry = at.join(name);
                match read_link(&entry) {
                    Some(target) => {
                        followed += 1;
                        if followed > MOST_LINKS || is_network_path(&target) {
                            return true;
                        }
                        pending.extend(steps(&target));
                    }
                    None => at = entry,
                }
            }
            Some(Component::ParentDir) => match at.components().next_back() {
                Some(Component::Normal(_)) => {
                    at.pop();
                }
                // `/..` is `/`.
                Some(Component::RootDir | Component::Prefix(_)) => {}
                // Nothing to remove, so the file system reads it from where the path starts.
                Some(Component::CurDir | Component::ParentDir) | None => at.push(".."),
            },
            Some(Component::RootDir | Component::Prefix(_)) => at.push(&step),
            Some(Component::CurDir) | None => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A host's links as a table from a path to its target.
    fn links(table: &[(&str, &str)]) -> impl FnMut(&Path) -> Option<PathBuf> {
        let table: HashMap<PathBuf, PathBuf> = table
            .iter()
            .map(|(link, target)| (PathBuf::from(link), PathBuf::from(target)))
            .collect();
        move |path| table.get(path).cloned()
    }

    /// A repository chooses the text of a link's target, and on Windows a call on a share connects
    /// to its host, so every spelling of a share, a verbatim share and a device path is told from
    /// its text alone. The answer reads no host, so the table holds on each one.
    #[test]
    fn a_name_starting_with_two_separators_is_a_network_path() {
        for named in [
            r"\\host\share\x",
            "//host/share/x",
            r"\/host\share",
            r"/\host/share",
            r"\\192.0.2.55\share\x",
            r"\\?\UNC\host\share\x",
            r"\\?\unc\host\share\x",
            r"\\?\Unc/host/share",
            r"\\.\UNC\host\share\x",
            r"\\.\pipe\x",
            r"\\.\C:\other",
            r"\??\UNC\host\share\x",
            r"\\localhost\C$\work",
            r"\\",
            "//",
            r"\\?\C:work",
            "\\\\?\\UN\u{e9}\\host\\share",
        ] {
            assert!(is_network_path(named), "'{named}' was not told to be one");
        }
    }

    /// A directory on this machine is named by a drive letter, by the verbatim form of one that the
    /// platform resolves a name to, by a root, or relatively. Refusing any of them would end the
    /// use of an ordinary link, so none is a network path.
    #[test]
    fn a_name_on_this_machine_is_not_a_network_path() {
        for named in [
            "",
            "x",
            r"..\.git\modules\sub",
            "../shared",
            "/work/repo/skills",
            r"\work\repo",
            r"C:\work\repo",
            "C:/work/repo",
            r"C:work",
            r"\\?\C:\work\repo",
            r"\\?\c:\work",
            "//?/C:/work",
            r"\\?\C:",
            r"\??\C:\work",
            r"a\\b",
            "work//repo",
        ] {
            assert!(!is_network_path(named), "'{named}' was told to be one");
        }
    }

    /// A link at the end of a path, one in the middle of it, and one behind a chain of relative
    /// links each lead to the host their last target names. A walk that read only the last
    /// component, or only the first link, passes two of these.
    #[test]
    fn a_link_anywhere_on_the_way_to_a_network_path_is_found() {
        let layout = [
            ("/repo/skills/s", "//host/share/s"),
            ("/repo/linked", r"\\host\share"),
            ("/repo/a", "b"),
            ("/repo/b", "c/d"),
            ("/repo/c/d", r"\\?\UNC\host\share"),
        ];
        for path in [
            "/repo/skills/s",
            "/repo/skills/s/SKILL.md",
            "/repo/linked/x/y",
            "/repo/a",
            "/repo/a/file.md",
        ] {
            assert!(
                reaches_a_network_path(Path::new(path), links(&layout)),
                "{path} was not found to reach a network path"
            );
        }
    }

    /// A link to a local path, absolute or relative, and a path with no link are followed to their
    /// end and left alone. Refusing any of them would end the use of a layout `make init` makes.
    #[test]
    fn a_link_to_a_local_path_is_not_a_network_path() {
        let layout = [
            ("/repo/skills/s", "/repo/shared/s"),
            ("/repo/skills/t", "../shared/t"),
            ("/repo/skills/u", r"C:\work\u"),
            ("/repo/skills/v", r"\\?\C:\work\v"),
            ("/repo/chain", "skills/s"),
        ];
        for path in [
            "/repo/skills/s/SKILL.md",
            "/repo/skills/t",
            "/repo/skills/u",
            "/repo/skills/v",
            "/repo/chain/SKILL.md",
            "/repo/plain/file.md",
            "relative/file.md",
            "",
        ] {
            assert!(
                !reaches_a_network_path(Path::new(path), links(&layout)),
                "{path} was found to reach a network path"
            );
        }
    }

    /// A `..` after a link is read from where the link leads, not from where it sits, so the link at
    /// `/repo/in` to `/elsewhere/deep` and the path `/repo/in/../out` reach `/elsewhere/out`, which
    /// holds the link to the share. Read lexically it would be `/repo/out`, a plain name.
    #[test]
    fn a_dotdot_after_a_link_is_read_from_where_the_link_leads() {
        let layout = [
            ("/repo/in", "/elsewhere/deep"),
            ("/elsewhere/out", "//host/share"),
            ("/repo/out", "/repo/plain"),
        ];
        assert!(reaches_a_network_path(
            Path::new("/repo/in/../out"),
            links(&layout)
        ));
        assert!(!reaches_a_network_path(
            Path::new("/repo/out"),
            links(&layout)
        ));
    }

    /// The target of a link is not asked about before the link is read, and nothing past the first
    /// network target is: a walk that followed the target to ask about it would be the call that
    /// connects.
    #[test]
    fn nothing_is_asked_about_beyond_a_link_with_a_network_target() {
        let mut asked: Vec<PathBuf> = Vec::new();
        let layout = [("/repo/s", "//host/share"), ("//host/share/x", "/never")];
        let mut table = links(&layout);
        let found = reaches_a_network_path(Path::new("/repo/s/x/y"), |path| {
            asked.push(path.to_path_buf());
            table(path)
        });
        assert!(found);
        assert_eq!(
            asked,
            [PathBuf::from("/repo"), PathBuf::from("/repo/s")],
            "a path was asked about after the link that leads to a share"
        );
    }

    /// A cycle names nothing, so a caller that refuses it is safe, and the walk ends.
    #[test]
    fn a_cycle_of_links_is_refused() {
        let layout = [("/a", "/b"), ("/b", "/a")];
        assert!(reaches_a_network_path(Path::new("/a"), links(&layout)));
    }

    /// A name that is itself a network path is refused without any question to the file system.
    #[test]
    fn a_path_that_is_a_network_path_is_refused_before_any_link_is_read() {
        let mut asked = 0;
        let found = reaches_a_network_path(Path::new(r"\\host\share\x"), |_| {
            asked += 1;
            None
        });
        assert!(found);
        assert_eq!(asked, 0, "a link was read on the way to a share");
    }

    /// A relative path is asked about as it was given. A walk that dropped a `..` with nothing
    /// before it would ask about `link` for `../link`, which is a different entry, and clear a path
    /// that reaches a share. A `..` that follows a name still removes it.
    #[test]
    fn a_leading_dotdot_of_a_relative_path_is_kept() {
        let layout = [
            ("../link", "//host/share"),
            ("../../deep", r"\\host\share"),
            ("link", "/local"),
        ];
        for path in ["../link", "../link/x", "a/../../link/x", "../../deep/x"] {
            assert!(
                reaches_a_network_path(Path::new(path), links(&layout)),
                "{path} was not found to reach a network path"
            );
        }
        for path in ["a/../link/x", "../other/x", "./link", "/../link"] {
            assert!(
                !reaches_a_network_path(Path::new(path), links(&layout)),
                "{path} was found to reach a network path"
            );
        }
    }

    /// A name that is not UTF-8 and the name its lossy rendering spells are two entries, and the
    /// walk asks about each by its own spelling. The lookup is keyed on the exact path, so a walk
    /// that rendered the name as text would ask about the same entry for both and give one of them the
    /// other's answer.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_text_is_not_the_name_its_lossy_rendering_spells() {
        use std::os::unix::ffi::OsStrExt;

        let raw = Path::new(OsStr::from_bytes(b"/repo/d\xff"));
        let rendered = Path::new("/repo/d\u{fffd}");
        assert_eq!(raw.to_string_lossy(), rendered.to_string_lossy());
        assert_ne!(raw, rendered);

        let share = PathBuf::from("//host/share");
        let local = PathBuf::from("/local");
        let raw_is_the_share: HashMap<PathBuf, PathBuf> = HashMap::from([
            (raw.to_path_buf(), share.clone()),
            (rendered.to_path_buf(), local.clone()),
        ]);
        let rendered_is_the_share: HashMap<PathBuf, PathBuf> =
            HashMap::from([(raw.to_path_buf(), local), (rendered.to_path_buf(), share)]);
        let lookup = |table: &HashMap<PathBuf, PathBuf>| {
            let table = table.clone();
            move |link: &Path| table.get(link).cloned()
        };
        assert!(reaches_a_network_path(
            &raw.join("f"),
            lookup(&raw_is_the_share)
        ));
        assert!(!reaches_a_network_path(
            &rendered.join("f"),
            lookup(&raw_is_the_share)
        ));
        assert!(!reaches_a_network_path(
            &raw.join("f"),
            lookup(&rendered_is_the_share)
        ));
        assert!(reaches_a_network_path(
            &rendered.join("f"),
            lookup(&rendered_is_the_share)
        ));
    }

    /// A target and a path that are not UTF-8 are judged by their bytes: the two separators at the
    /// start decide, and the bytes after them do not.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_text_is_judged_by_its_bytes() {
        use std::os::unix::ffi::OsStrExt;

        assert!(is_network_path(OsStr::from_bytes(b"//\xffhost\\share")));
        assert!(is_network_path(OsStr::from_bytes(b"\\\\\xff")));
        assert!(!is_network_path(OsStr::from_bytes(b"\xff//host")));
        assert!(!is_network_path(OsStr::from_bytes(b"C:\\\xff")));
        assert!(!is_network_path(OsStr::from_bytes(b"\\\\?\\C:\\\xff")));

        let table = HashMap::from([(
            PathBuf::from("/repo/s"),
            PathBuf::from(OsStr::from_bytes(b"//\xffhost/share")),
        )]);
        assert!(reaches_a_network_path(Path::new("/repo/s/x"), |link| {
            table.get(link).cloned()
        }));
    }
}
