//! Recognising a file dropped on the window.
//!
//! A terminal has no notion of a drop. What arrives is a bracketed paste of whatever the window
//! manager handed over, which is the path, so recognising one means looking at a paste and
//! deciding whether it is a path or prose. That decision is made here and nowhere else.
//!
//! Getting it wrong in one direction costs a paste: a paragraph that mentions a filename would
//! turn into an attachment and the words would vanish. So the test is deliberately strict, and a
//! paste is a drop only when **every** token in it names a file that exists. Prose containing a
//! real path stays prose, because prose has other words in it.
//!
//! Nothing here decides anything from the contents of a file. It reads names, which the user is
//! about to see on their own screen, and asks the filesystem whether they exist. What kind of file
//! each name is comes from `bravebot_filetype::by_name`, which the desktop window asks as well.

use bravebot_filetype::by_name::{Kind, kind_of};
use bravebot_filetype::network_path::{is_network_path, reaches_a_network_path};
use std::path::Path;

/// A file the user dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    /// The path as the filesystem names it, which is what the terminal handed over.
    pub path: String,
    pub kind: Kind,
}

/// Whether `path` names a file, asking `exists` only when its text is not a network path.
///
/// On Windows a call on `\\host\share\x` connects to the host it names, and the text of a paste is
/// chosen by whoever wrote it, so such a name is refused from its text on every host before any
/// call is made on it (DROP-7).
pub(crate) fn names_a_file(path: &str, exists: &impl Fn(&str) -> bool) -> bool {
    !is_network_path(path) && exists(path)
}

/// Whether the way to `path` leads to a network path: its text is one, or a link on the way has one
/// as its target. Reads each link one at a time and follows none of them.
fn leads_to_a_network_path(path: &str) -> bool {
    reaches_a_network_path(Path::new(path), |link| std::fs::read_link(link).ok())
}

/// Whether `path` names a regular file on this machine, which is the question a paste is asked
/// with. A network path, or one that goes through a link to one, is not asked about.
pub fn is_a_file(path: &str) -> bool {
    !leads_to_a_network_path(path) && Path::new(path).is_file()
}

/// The files a paste names, or nothing at all when the paste is not a drop.
///
/// `exists` answers whether a path names a file, taken as an argument so the decision can be
/// tested without touching a disk. It is not asked about a network path.
pub fn dropped_with(text: &str, exists: impl Fn(&str) -> bool) -> Vec<Dropped> {
    let tokens = tokenise(text);
    if tokens.is_empty() {
        return Vec::new();
    }

    // Every token or none. One word of prose is enough to make this a paste, and treating a
    // paragraph as a drop would silently swallow it.
    let mut found = Vec::new();
    for token in tokens {
        let path = unwrap_uri(&token);
        if !names_a_file(&path, &exists) {
            return Vec::new();
        }
        // An unrecognised type is still a drop, and the caller writes its path out. Refusing the
        // whole paste here would turn a dropped `.dmg` beside a dropped `.png` into prose.
        let kind = kind_of(&path);
        found.push((path, kind));
    }

    found
        .into_iter()
        .filter_map(|(path, kind)| kind.map(|kind| Dropped { path, kind }))
        .collect()
}

/// The paths a drop names, in the order they were dropped, whatever their type.
///
/// The caller needs the whole list, not just the attachable ones: an unsupported file has its path
/// written out where its marker would have gone, so the order has to survive.
pub fn paths(text: &str) -> Vec<String> {
    tokenise(text)
        .iter()
        .map(|token| unwrap_uri(token))
        .collect()
}

/// A path as one word of a shell line, so no character of the name is read as syntax.
///
/// A path of ordinary characters is written as it is. Any other is single-quoted, and each quote
/// and backslash in it is written outside the quotes, escaped: fish reads `\'` and `\\` as escapes
/// inside single quotes where a POSIX shell does not, so a backslash left inside would let a name
/// end the quoting early in one of them.
///
/// `=` and `%` are not ordinary here, though a POSIX shell reads them as letters inside a word: a
/// word holding `=` can be an assignment, zsh expands one starting with `=` to a program's path, and
/// fish expands `%self`.
pub fn shell_word(path: &str) -> String {
    let ordinary = |c: char| c.is_ascii_alphanumeric() || "_@+:,./-".contains(c);
    if !path.is_empty() && path.chars().all(ordinary) {
        return path.to_string();
    }

    let mut word = String::with_capacity(path.len() + 2);
    word.push('\'');
    for c in path.chars() {
        match c {
            '\'' => word.push_str(r"'\''"),
            '\\' => word.push_str(r"'\\'"),
            c => word.push(c),
        }
    }
    word.push('\'');
    word
}

/// The line a paste of `paths` would have been, so the drop handling reads them the way it reads
/// any other drop: each path is one word, quoted as [`shell_word`] quotes it and undone by the
/// same tokenising a pasted path goes through.
pub fn line_of(paths: &[String]) -> String {
    paths
        .iter()
        .map(|path| shell_word(path))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The paths a `text/uri-list` names, which is what a Linux file manager leaves on the clipboard
/// when a file is copied. GNOME's `x-special/gnome-copied-files` is the same list behind a `copy`
/// or `cut` line, which names nothing and is left out like any other line that is not a URI.
///
/// One URI per line, and a `#` line is a comment. A line that is not a URI for a file on this
/// machine, `file:///` or `file://localhost/`, names nothing a drop could take and is left out. A
/// name holding a newline arrives percent-encoded and decodes to the path it is, so the lines are
/// the files and nothing else.
///
/// `None` when a name does not decode to text. A name that is not UTF-8 has no spelling as a
/// `String`, and rendering it as one would be the name of another file, so the whole list is
/// refused rather than read with that file left out or renamed.
pub fn uri_list(text: &str) -> Option<Vec<String>> {
    let mut paths = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("file://") else {
            continue;
        };
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        if !rest.starts_with('/') {
            continue;
        }
        paths.push(percent_decoded_exactly(rest)?);
    }
    Some(paths)
}

/// Whether a paste is a drop at all, whether or not each file is a type we take.
///
/// Separate from [`dropped_with`] because the caller needs to know a drop happened even when
/// nothing in it was attachable: that is the case where the path is written out.
pub fn is_drop(text: &str, exists: impl Fn(&str) -> bool) -> bool {
    let tokens = tokenise(text);
    !tokens.is_empty()
        && tokens
            .iter()
            .all(|token| names_a_file(&unwrap_uri(token), &exists))
}

/// Split a dropped line into paths, undoing the quoting terminals apply.
///
/// Three forms, because three families of terminal do three different things: a backslash before
/// each awkward character, single quotes around the whole path, or double quotes.
fn tokenise(text: &str) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() || text.contains('\n') {
        // A drop is one line. Anything with a newline in it is a paste of something else.
        return Vec::new();
    }

    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut any = false;

    for character in text.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            any = true;
            continue;
        }
        match (quote, character) {
            (None, '\\') => escaped = true,
            (None, '\'' | '"') => {
                quote = Some(character);
                any = true;
            }
            (Some(open), c) if c == open => quote = None,
            (None, ' ' | '\t') => {
                if any {
                    tokens.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            (_, c) => {
                current.push(c);
                any = true;
            }
        }
    }

    // An unterminated quote or a trailing backslash is not something a terminal emits for a drop.
    if quote.is_some() || escaped {
        return Vec::new();
    }
    if any {
        tokens.push(current);
    }

    tokens
}

/// Turn a `file://` URI into a path, which is what some terminals hand over instead.
fn unwrap_uri(token: &str) -> String {
    let Some(rest) = token.strip_prefix("file://") else {
        return token.to_string();
    };

    // `file:///path` has an empty authority; anything else names a host we have no business
    // reaching for, so it is left alone and will simply fail to exist.
    let Some(path) = rest.strip_prefix('/') else {
        return token.to_string();
    };

    percent_decoded(&format!("/{path}"))
}

/// Undo percent-encoding, by hand rather than by dependency.
///
/// Anything that is not a well-formed escape is left exactly as it was: a literal `%` in a
/// filename is a real thing, and mangling it would name a file that does not exist. Text that
/// decodes to bytes that are not UTF-8 is left as it came.
fn percent_decoded(text: &str) -> String {
    percent_decoded_exactly(text).unwrap_or_else(|| text.to_string())
}

/// [`percent_decoded`], or `None` where the decoded bytes are not UTF-8.
fn percent_decoded_exactly(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }

    String::from_utf8(out).ok()
}

/// The name to give a task for a dropped file, or `None` for something that is not a file.
///
/// A drop hands over an absolute path, and it is nearly always `~/Downloads` or `~/Desktop`. That
/// is the case the feature exists for, so it is named as it is and carried: what makes an
/// attachment safe is that a person made the gesture, not where the file happens to sit.
///
/// A file inside the workspace is named relative to it instead. Not a restriction, a tidiness: the
/// trust map and everything a user reads are in workspace-relative terms, and an absolute path for
/// a file two directories away would be the odd one out.
pub fn name_for(root: &Path, path: &str) -> Option<String> {
    if leads_to_a_network_path(path) {
        return None;
    }
    let canonical = Path::new(path).canonicalize().ok()?;
    if !canonical.is_file() {
        return None;
    }

    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    if let Ok(relative) = canonical.strip_prefix(&root) {
        return Some(relative.to_string_lossy().to_string());
    }

    Some(canonical.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything exists, for the cases that are about parsing rather than about the filesystem.
    fn all(_: &str) -> bool {
        true
    }

    fn only(paths: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |candidate: &str| paths.contains(&candidate)
    }

    #[test]
    fn a_plain_path_is_a_drop() {
        let found = dropped_with("/tmp/shot.png", all);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "/tmp/shot.png");
        assert_eq!(found[0].kind, Kind::Attachment("image/png"));
    }

    /// macOS escapes the awkward characters rather than quoting the whole path.
    #[test]
    fn a_backslash_escaped_path_is_unescaped() {
        let found = dropped_with(r"/tmp/my\ shot.png", all);
        assert_eq!(found[0].path, "/tmp/my shot.png");
    }

    #[test]
    fn a_quoted_path_is_unquoted() {
        assert_eq!(
            dropped_with("'/tmp/my shot.png'", all)[0].path,
            "/tmp/my shot.png"
        );
        assert_eq!(
            dropped_with("\"/tmp/my shot.png\"", all)[0].path,
            "/tmp/my shot.png"
        );
    }

    /// Some terminals hand over a URI, percent-encoded, rather than a path.
    #[test]
    fn a_file_uri_becomes_a_path() {
        let found = dropped_with("file:///tmp/my%20shot.png", all);
        assert_eq!(found[0].path, "/tmp/my shot.png");
    }

    /// A percent that is not an escape is part of the name, and mangling it would name a file
    /// that does not exist.
    #[test]
    fn a_literal_percent_in_a_name_survives() {
        assert_eq!(percent_decoded("/tmp/100%.png"), "/tmp/100%.png");
        assert_eq!(percent_decoded("/tmp/a%zz.png"), "/tmp/a%zz.png");
    }

    /// An ordinary path reads on a shell line as it would have been typed, and every other one is a
    /// single quoted word with no quote or backslash left inside the quotes.
    #[test]
    fn a_path_is_quoted_for_the_shell_only_when_it_needs_to_be() {
        assert_eq!(
            shell_word("/tmp/a-b_c.d/e@f+g:h,i.png"),
            "/tmp/a-b_c.d/e@f+g:h,i.png"
        );
        assert_eq!(shell_word("=ls"), "'=ls'");
        assert_eq!(shell_word("a=b.png"), "'a=b.png'");
        assert_eq!(shell_word("%self"), "'%self'");
        assert_eq!(shell_word("/tmp/my shot.png"), "'/tmp/my shot.png'");
        assert_eq!(shell_word("/tmp/$(id);`id`.png"), "'/tmp/$(id);`id`.png'");
        assert_eq!(shell_word("/tmp/it's.png"), r"'/tmp/it'\''s.png'");
        assert_eq!(shell_word(r"/tmp/a\'b.png"), r"'/tmp/a'\\''\''b.png'");
        assert_eq!(shell_word("/tmp/é.png"), "'/tmp/é.png'");
    }

    #[test]
    fn several_files_dropped_at_once_are_all_taken() {
        let found = dropped_with("/tmp/a.png /tmp/b.pdf", all);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].kind, Kind::Attachment("application/pdf"));
    }

    /// The load-bearing test. A paragraph that happens to mention a real path must stay a
    /// paragraph: turning it into an attachment would swallow everything the user pasted.
    #[test]
    fn prose_mentioning_a_real_file_is_not_a_drop() {
        let exists = only(&["/tmp/shot.png"]);
        assert!(dropped_with("please look at /tmp/shot.png and tell me", &exists).is_empty());
        assert!(!is_drop(
            "please look at /tmp/shot.png and tell me",
            &exists
        ));
    }

    /// And a path that does not exist is somebody typing, not somebody dropping.
    #[test]
    fn a_path_that_names_nothing_is_not_a_drop() {
        let exists = only(&["/tmp/real.png"]);
        assert!(dropped_with("/tmp/imagined.png", &exists).is_empty());
    }

    /// Several paths where one is prose is still prose.
    #[test]
    fn one_word_of_prose_is_enough_to_make_it_a_paste() {
        let exists = only(&["/tmp/a.png", "/tmp/b.png"]);
        assert!(dropped_with("/tmp/a.png and /tmp/b.png", &exists).is_empty());
    }

    /// A pasted paragraph has newlines. A drop does not.
    #[test]
    fn a_multi_line_paste_is_never_a_drop() {
        assert!(dropped_with("/tmp/a.png\n/tmp/b.png", all).is_empty());
    }

    /// The behaviour asked for: an unsupported type is a drop, but nothing is attached, so the
    /// caller writes its path out the way it always did.
    #[test]
    fn an_unsupported_type_is_a_drop_that_attaches_nothing() {
        assert!(is_drop("/tmp/thing.dmg", all));
        assert!(dropped_with("/tmp/thing.dmg", all).is_empty());
        assert_eq!(kind_of("/tmp/thing.dmg"), None);
    }

    /// And an unsupported file beside a supported one does not spoil the supported one.
    #[test]
    fn an_unsupported_file_beside_a_supported_one_leaves_it_attachable() {
        let found = dropped_with("/tmp/a.png /tmp/b.dmg", all);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "/tmp/a.png");
    }

    /// An unterminated quote is not something a terminal emits, so it is a paste.
    #[test]
    fn an_unterminated_quote_is_not_a_drop() {
        assert!(dropped_with("'/tmp/a.png", all).is_empty());
    }

    #[test]
    fn an_empty_paste_is_not_a_drop() {
        assert!(dropped_with("", all).is_empty());
        assert!(dropped_with("   ", all).is_empty());
    }

    /// The names a copied file can carry that a drop's reading would take apart if they were not
    /// quoted: a space, quotes, a backslash, an escape that is not one, `=`, a command
    /// substitution, a leading dash and a name outside ASCII.
    const AWKWARD: &[&str] = &[
        "/tmp/my shot.png",
        "/tmp/it's.png",
        "/tmp/\"quoted\".png",
        r"/tmp/back\slash.png",
        "/tmp/100%41.png",
        "/tmp/a=b.png",
        "/tmp/$(touch pwned).png",
        "/tmp/-rf.png",
        "/tmp/caf\u{e9} \u{65e5}\u{672c}.png",
        "/tmp/ends with a space .png",
    ];

    /// The clipboard's paths are put to the drop handling as the line a paste of them would have
    /// been, and the handling reads back exactly the paths that were given, in order.
    #[test]
    fn the_line_of_paths_reads_back_as_those_paths() {
        let names: Vec<String> = AWKWARD.iter().map(|name| name.to_string()).collect();

        let line = line_of(&names);

        assert_eq!(paths(&line), names);
        assert!(is_drop(&line, all));
        assert!(!line.contains('\n'), "a drop is one line");
    }

    /// Each name on its own is one path and not several, which is what an unquoted space would
    /// make of it.
    #[test]
    fn a_path_with_a_space_is_one_word_of_the_line() {
        assert_eq!(
            paths(&line_of(&["/tmp/my shot.png".to_string()])),
            vec!["/tmp/my shot.png".to_string()]
        );
        assert_eq!(
            line_of(&["/tmp/a.png".to_string(), "/tmp/b.png".to_string()]),
            "/tmp/a.png /tmp/b.png"
        );
    }

    /// A Linux file manager's copy: comments and a CRLF line ending are not part of any path, and
    /// the URI is decoded the way a dropped one is.
    #[test]
    fn a_uri_list_names_the_files_it_lists() {
        let list = "# copied from a file manager\r\nfile:///tmp/a%20b.png\r\nfile:///tmp/c.txt\r\n";

        assert_eq!(
            uri_list(list),
            Some(vec!["/tmp/a b.png".to_string(), "/tmp/c.txt".to_string()])
        );
    }

    /// GNOME's type carries the same list behind a line saying whether the files were copied or cut.
    #[test]
    fn the_verb_line_of_a_gnome_copied_files_payload_is_not_a_path() {
        assert_eq!(
            uri_list("copy\nfile:///tmp/a%20b.png\nfile:///tmp/c.txt"),
            Some(vec!["/tmp/a b.png".to_string(), "/tmp/c.txt".to_string()])
        );
        assert_eq!(
            uri_list("cut\nfile:///tmp/a.png"),
            Some(vec!["/tmp/a.png".to_string()])
        );
    }

    /// A name holding a newline is percent-encoded in the list, so it stays one entry; it decodes to
    /// a name with a newline in it, which the clipboard reader then declines to take.
    #[test]
    fn a_name_holding_a_newline_stays_one_entry_of_a_uri_list() {
        assert_eq!(
            uri_list("file:///tmp/a%0A/etc/hosts\r\n"),
            Some(vec!["/tmp/a\n/etc/hosts".to_string()])
        );
    }

    /// `localhost` is the same machine as no host at all.
    #[test]
    fn a_uri_naming_localhost_is_a_file_on_this_machine() {
        assert_eq!(
            uri_list("file://localhost/tmp/a.png\nfile:///tmp/b.png"),
            Some(vec!["/tmp/a.png".to_string(), "/tmp/b.png".to_string()])
        );
    }

    /// A line that is not a URI for a file on this machine names nothing a drop could take: another
    /// scheme, another host, a host that only starts with `localhost` and a bare path.
    #[test]
    fn a_uri_list_line_that_is_not_a_local_file_names_nothing() {
        let list = "https://example.invalid/a.png\r\nfile://elsewhere/tmp/a.png\r\n\
                    file://localhostile/tmp/a.png\r\n/tmp/bare.png\r\n";

        assert_eq!(uri_list(list), Some(Vec::new()));
    }

    /// The spellings of one share that a paste can carry. On Windows a call on any of them connects
    /// to the host, and the text is whatever the page that was copied from chose, so none is a drop
    /// and none is asked about: a paste is told from its text before the file system is consulted.
    const NETWORK_PASTES: &[&str] = &[
        r"'\\host\share\x.png'",
        r#""\\host\share\x.png""#,
        "//host/share/x.png",
        "file:////host/share/x.png",
        "file:///%2F%2Fhost/share/x.png",
        r"'\\?\UNC\host\share\x.png'",
        r"'\\.\pipe\x'",
    ];

    /// What the file system was asked about, for a test that holds it to nothing but local names.
    fn asked_of(text: &str) -> (bool, Vec<Dropped>, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let exists = |path: &str| {
            asked.borrow_mut().push(path.to_string());
            true
        };
        let is = is_drop(text, exists);
        let found = dropped_with(text, exists);
        (is, found, asked.into_inner())
    }

    #[test]
    fn a_paste_naming_a_network_path_is_not_a_drop_and_the_file_system_is_not_asked() {
        for pasted in NETWORK_PASTES {
            let (is, found, asked) = asked_of(pasted);
            assert!(!is, "{pasted} was taken for a drop");
            assert!(found.is_empty(), "{pasted} was taken");
            assert!(asked.is_empty(), "{pasted} was asked about: {asked:?}");
        }
    }

    /// The same recorder on a local name is asked, so the empty answer above is the refusal and not
    /// a recorder that never records.
    #[test]
    fn a_local_name_is_asked_about_by_the_same_recorder() {
        let (is, found, asked) = asked_of("/tmp/shot.png");
        assert!(is);
        assert_eq!(found.len(), 1);
        assert_eq!(asked, vec!["/tmp/shot.png".to_string(); 2]);
    }

    /// One network word in a line of local ones is not a drop either, and it is the word that is
    /// not asked about: the local word before it is, since nothing says yet the line is refused.
    #[test]
    fn a_network_word_beside_a_local_one_is_never_asked_about() {
        let (is, found, asked) = asked_of(r"/tmp/a.png '\\host\share\x.png' /tmp/b.png");
        assert!(!is);
        assert!(found.is_empty());
        assert_eq!(asked, vec!["/tmp/a.png".to_string(); 2]);
    }

    /// A name a Unix host reads as a local file, with a second leading separator. It is a network
    /// path on Windows, so it names nothing here either, and a name that is not one still does.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the scratch directory is removed best-effort"
    )]
    #[test]
    fn a_name_with_two_leading_separators_is_refused_where_the_host_would_read_it_as_local() {
        let directory = crate::testutil::scratch_dir("dropped-network-name-for");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("shot.png"), b"x").unwrap();
        let local = directory.join("shot.png").to_string_lossy().into_owned();

        let named = name_for(&directory, &local);
        let doubled = name_for(&directory, &format!("/{local}"));

        let _ = std::fs::remove_dir_all(&directory);
        assert_eq!(named.as_deref(), Some("shot.png"));
        assert_eq!(doubled, None);
    }

    /// A link in a pasted path whose target is a network path is not followed: a repository chooses
    /// the target, and the call that follows a link on Windows connects to its host.
    #[cfg(unix)]
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the scratch directory is removed best-effort"
    )]
    #[test]
    fn a_path_through_a_link_to_a_network_path_is_not_followed() {
        let directory = crate::testutil::scratch_dir("dropped-network-link");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(directory.join("real")).unwrap();
        std::fs::write(directory.join("real/shot.png"), b"x").unwrap();
        let target = format!("/{}", directory.join("real").to_string_lossy());
        std::os::unix::fs::symlink(&target, directory.join("link")).unwrap();
        let through = directory
            .join("link/shot.png")
            .to_string_lossy()
            .into_owned();
        let beside = directory
            .join("real/shot.png")
            .to_string_lossy()
            .into_owned();

        let through_link = (is_a_file(&through), name_for(&directory, &through));
        let beside_link = (is_a_file(&beside), name_for(&directory, &beside));

        let _ = std::fs::remove_dir_all(&directory);
        assert_eq!(through_link, (false, None));
        assert_eq!(beside_link, (true, Some("real/shot.png".to_string())));
    }

    /// A name that is not UTF-8 refuses the whole list, and its lookalikes are other names. The
    /// percent-encoded byte `%FF` is a file that is not text; `%EF%BF%BD` is a file whose name holds
    /// the replacement character; `%25FF` is a file named `%FF`. A decoder that fell back to the
    /// undecoded text for the first would name the third, and the file beside it would be read.
    #[test]
    fn a_name_that_is_not_text_refuses_the_list_and_is_not_taken_for_its_lookalikes() {
        assert_eq!(uri_list("file:///tmp/ok.png\nfile:///tmp/a%FF.png"), None);
        assert_eq!(
            uri_list("file:///tmp/a%EF%BF%BD.png"),
            Some(vec!["/tmp/a\u{FFFD}.png".to_string()])
        );
        assert_eq!(
            uri_list("file:///tmp/a%25FF.png"),
            Some(vec!["/tmp/a%FF.png".to_string()])
        );
    }
}
