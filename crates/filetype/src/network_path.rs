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

use std::path::{Component, Path, PathBuf};

/// The most links followed by hand on the way to one path before it is taken to be a cycle, which is
/// the limit Linux puts on resolving one path.
const MOST_LINKS: usize = 40;

fn is_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

/// Whether `text` begins with a drive letter and its colon, and then ends or goes on at a
/// separator.
fn starts_at_a_drive(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|letter| letter.is_ascii_alphabetic())
        && chars.next() == Some(':')
        && chars.next().is_none_or(is_separator)
}

/// Whether `path` names a share on another machine or a device, read from its text alone, so the
/// answer is the same on every host.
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
pub fn is_network_path(path: &str) -> bool {
    if let Some(rest) = path
        .strip_prefix(is_separator)
        .and_then(|rest| rest.strip_prefix(is_separator))
    {
        let verbatim_drive = rest
            .strip_prefix('?')
            .and_then(|tail| tail.strip_prefix(is_separator))
            .is_some_and(starts_at_a_drive);
        return !verbatim_drive;
    }
    path.strip_prefix(is_separator)
        .and_then(|rest| rest.strip_prefix("??"))
        .and_then(|rest| rest.strip_prefix(is_separator))
        .is_some_and(|tail| !starts_at_a_drive(tail))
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
/// The text of a target is read as it is, so a target that is not UTF-8 is judged by its lossy
/// rendering. Only its start matters, and a start that is a separator is ASCII, so a name that is
/// not text neither hides a network path nor is taken for one.
pub fn reaches_a_network_path(
    path: &Path,
    mut read_link: impl FnMut(&Path) -> Option<PathBuf>,
) -> bool {
    if is_network_path(&path.to_string_lossy()) {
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
                        if followed > MOST_LINKS || is_network_path(&target.to_string_lossy()) {
                            return true;
                        }
                        pending.extend(steps(&target));
                    }
                    None => at = entry,
                }
            }
            Some(Component::ParentDir) => {
                at.pop();
            }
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
}
