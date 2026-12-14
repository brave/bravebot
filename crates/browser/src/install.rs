//! Installing the native messaging host: one manifest where Brave reads it, and the one extension
//! id the host serves.
//!
//! Brave reads Chrome's per-user manifest directory on macOS and its own profile's on Linux. The
//! manifest names this program by its absolute path, so a copy moved after installing is installed
//! again.
//!
//! It also says how to declare the MCP server, one for every tool or one for each group of tools a
//! person names, since a server is granted and approved under its own alias.
//!
//! Details: <https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging>

use crate::paths::{self, EXTENSION};
use crate::relay;
use crate::tools;
use serde_json::json;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The host's name, which is also the manifest's file name without `.json`.
pub const HOST_NAME: &str = "com.brave.bravebot";

/// The id of the extension in `extension/`, which the `key` in its manifest fixes wherever it is
/// loaded from. `install` records this one where it is given none.
pub const EXTENSION_ID: &str = "fcjamhpiedeihbbbpndcjngkjaogfgep";

/// Where Brave's stable channel reads a per-user host manifest on this platform.
pub fn manifest_directory() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    Some(manifest_directory_for(
        cfg!(target_os = "macos"),
        Path::new(&home),
        config.as_deref(),
    ))
}

/// [`manifest_directory`] for a given platform, home and `XDG_CONFIG_HOME`.
///
/// On macOS Brave reads Chrome's directory rather than one of its own. On Linux it reads its own
/// profile's, under the configuration directory, which a relative `XDG_CONFIG_HOME` does not name.
fn manifest_directory_for(macos: bool, home: &Path, config: Option<&Path>) -> PathBuf {
    if macos {
        return home.join("Library/Application Support/Google/Chrome/NativeMessagingHosts");
    }
    let config = config
        .filter(|config| config.is_absolute())
        .map_or_else(|| home.join(".config"), Path::to_path_buf);
    config.join("BraveSoftware/Brave-Browser/NativeMessagingHosts")
}

/// Whether `id` is spelt as an extension id is: 32 letters from `a` to `p`.
pub fn is_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte))
}

/// The groups each preset of `--preset` declares a server for, by name. A preset names the groups
/// that have a tool.
pub const PRESETS: &[(&str, &[&str])] = &[
    ("off", &["platform"]),
    ("look", &["tabs-read", "history-read", "bookmarks-read"]),
    (
        "read",
        &["tabs-read", "history-read", "bookmarks-read", "page-read"],
    ),
    (
        "browse",
        &[
            "tabs-read",
            "history-read",
            "bookmarks-read",
            "page-read",
            "tabs-manage",
            "bookmarks-write",
            "navigate",
        ],
    ),
];

/// What the words after `install` ask for.
#[derive(Debug, PartialEq, Eq)]
pub struct Arguments<'a> {
    /// The directory for the manifest, where the platform's own is not wanted.
    pub manifests: Option<&'a str>,
    /// The groups to say how to declare a server for, from `--groups` or `--preset`, each once.
    /// Empty where neither was given, which is one server for every tool.
    pub groups: Vec<&'static str>,
    /// The extension id, where it is not the one in `extension/`.
    pub extension: Option<&'a str>,
}

/// Reads the words after `install`, or `None` for words it does not take, which are answered with
/// the usage and write nothing. A flag takes the word after it, so one at the end has no value and
/// is not taken, and a flag given twice, or both `--groups` and `--preset`, is ambiguous.
pub fn arguments<'a>(words: &[&'a str]) -> Option<Arguments<'a>> {
    let mut asked = Arguments {
        manifests: None,
        groups: Vec::new(),
        extension: None,
    };
    let mut chosen = false;
    let mut rest = words;
    while let [word, tail @ ..] = rest {
        rest = match (*word, tail) {
            ("--manifest-dir", [directory, tail @ ..]) if asked.manifests.is_none() => {
                asked.manifests = Some(*directory);
                tail
            }
            ("--groups", [list, tail @ ..]) if !chosen => {
                asked.groups = groups(list)?;
                chosen = true;
                tail
            }
            ("--preset", [name, tail @ ..]) if !chosen => {
                asked.groups = preset(name)?.to_vec();
                chosen = true;
                tail
            }
            // A word that starts like a flag is one this does not take, or one missing its value.
            (extension, tail) if !extension.starts_with('-') && asked.extension.is_none() => {
                asked.extension = Some(extension);
                tail
            }
            _ => return None,
        };
    }
    Some(asked)
}

/// The groups in a comma-separated list, each once, or `None` if any of them is not a group.
fn groups(list: &str) -> Option<Vec<&'static str>> {
    let mut groups = Vec::new();
    for id in list.split(',') {
        let group = tools::group(id)?;
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    Some(groups)
}

/// The groups of the preset of this name, if there is one.
fn preset(name: &str) -> Option<&'static [&'static str]> {
    PRESETS
        .iter()
        .find(|(preset, _)| *preset == name)
        .map(|(_, groups)| *groups)
}

/// What installing wrote, and the program the manifest names.
pub struct Installed {
    pub manifest: PathBuf,
    pub directory: PathBuf,
    pub program: PathBuf,
}

/// Records `extension` as the one the host serves and writes the manifest naming `program` into
/// `manifests`. Writes nothing where the id is not an extension id.
pub fn install(
    extension: &str,
    program: &Path,
    manifests: &Path,
    directory: &Path,
) -> io::Result<Installed> {
    if !is_extension_id(extension) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{extension:?} is not an extension id: that is 32 letters from a to p"),
        ));
    }
    let program = program.canonicalize()?;
    let manifest = json!({
        "name": HOST_NAME,
        "description": "BraveBot's relay to the Brave extension",
        "path": program,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{extension}/")],
    });

    paths::prepare(directory)?;
    paths::write_private(directory, EXTENSION, extension.as_bytes())?;

    std::fs::create_dir_all(manifests)?;
    let file = format!("{HOST_NAME}.json");
    let mut contents = serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?;
    contents.push(b'\n');
    let written = replace(manifests, &file, &contents)?;

    Ok(Installed {
        manifest: written,
        directory: directory.to_path_buf(),
        program,
    })
}

/// How many names [`create_staged_with`] tries before it gives up. A name's random component is not
/// one another process can compute, so a name that is taken was put there on purpose.
const STAGED_ATTEMPTS: usize = 16;

/// The name of a file staged in `directory` for `file`: a dot, `file`, 32 hexadecimal digits from the
/// operating system's random source, and `.tmp`. The process number and a count are not used, since
/// another process can read or guess them.
fn staged_name(directory: &Path, file: &str) -> PathBuf {
    use rand::RngCore;
    let mut random = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut random);
    let digits: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    directory.join(format!(".{file}.{digits}.tmp"))
}

/// Makes a file in `directory` that no other process had made, with `open`, and returns its name
/// with the file open for writing. `open` refuses a name that is taken, a link included, with
/// `AlreadyExists`, and a taken name is replaced by another up to [`STAGED_ATTEMPTS`] times before
/// the error is returned.
fn create_staged_with(
    directory: &Path,
    file: &str,
    open: impl Fn(&Path) -> io::Result<std::fs::File>,
) -> io::Result<(PathBuf, std::fs::File)> {
    let mut last = None;
    for _ in 0..STAGED_ATTEMPTS {
        let name = staged_name(directory, file);
        match open(&name) {
            Ok(opened) => return Ok((name, opened)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists)))
}

/// Writes `contents` to `directory/file` through a file staged beside it and renamed over it, so a
/// reader never sees half of the manifest. The staged file is created exclusively, so a link at its
/// name is never written through, and it is removed where the write or the rename fails. The
/// relay links no workspace crate, so this stands in for the agent's `home::replace`.
fn replace(directory: &Path, file: &str, contents: &[u8]) -> io::Result<PathBuf> {
    use std::io::Write;

    let (staged, mut opened) = create_staged_with(directory, file, |name| {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(name)
    })?;
    let written = directory.join(file);
    let placed = opened.write_all(contents).and_then(|()| {
        drop(opened);
        std::fs::rename(&staged, &written)
    });
    if let Err(error) = placed {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    Ok(written)
}

/// `word` as one word of a POSIX shell. A word of letters, digits and `_ - . / : , + @` is left as
/// it is. Any other is put in single quotes, with each `'` in it written `'\''`, so a space, a
/// quote, `$`, a backtick or a `~` at the start reaches the command as part of the word. The bytes
/// are copied as they are, since a name that is not UTF-8 is still the name the shell is given.
fn quoted(word: &OsStr) -> OsString {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"_-./:,+@".contains(byte);
    let bytes = word.as_bytes();
    if !bytes.is_empty() && bytes.iter().all(plain) {
        return word.to_os_string();
    }
    let mut quoted = OsString::from("'");
    for (at, part) in bytes.split(|byte| *byte == b'\'').enumerate() {
        if at > 0 {
            quoted.push("'\\''");
        }
        quoted.push(OsStr::from_bytes(part));
    }
    quoted.push("'");
    quoted
}

/// The arguments of a group's tools that take the number of an element a processor chose, which
/// `install` declares as taking a choice so that a processor can be asked to nominate the element
/// (SERVERS-22). Each is `chosen_number`, the schema's own argument for a number a processor chose,
/// and not `element_number`, which stays the argument for a number the person gave (BROWSER-29,
/// ROUTE-10). The relay links no workspace crate, so the pairs are written out here, and a test
/// holds them to the tools whose schema has `chosen_number`.
const CHOICES: &[(&str, &str, &str)] = &[
    ("input", "click_element", "chosen_number"),
    ("input", "type_text", "chosen_number"),
    ("input", "select_option", "chosen_number"),
];

/// The arguments of a group's tools a row of a plan's `apply` step may fill, with their kind, which
/// `install` declares with `--apply`: a bookmark's `url` copied from a list a read returned, a
/// folder's `title` the processor writes for the folder the call creates, and the `folder` a
/// bookmark moves to, taken from the row that made it or from a folder the list holds. A
/// bookmark's new title and a reading list entry's title are values the call sets, not names it
/// looks up, so they may be new text; every URL a call acts on is copied from a list
/// (`docs/design/manifest-apply.md`).
const APPLIES: &[(&str, &str, &str, &str)] = &[
    ("bookmarks-write", "create_bookmark_folder", "title", "new"),
    ("bookmarks-write", "move_bookmark", "url", "entry"),
    ("bookmarks-write", "move_bookmark", "folder", "row,entry"),
    ("bookmarks-write", "rename_bookmark", "url", "entry"),
    ("bookmarks-write", "rename_bookmark", "title", "new"),
    ("bookmarks-write", "add_reading_list_entry", "url", "entry"),
    (
        "bookmarks-write",
        "add_reading_list_entry",
        "title",
        "entry,new",
    ),
    ("tabs-manage", "pin_tab", "url", "entry"),
    ("tabs-manage", "group_tabs", "urls", "entries"),
    ("tabs-manage", "group_tabs", "title", "new"),
];

/// The tools of [`APPLIES`] whose calls `install` suggests a plan's approval may cover, with
/// `--plan-covers`: each acts only in this browser, deletes nothing, overwrites nothing its reply
/// does not record, and adds no address. `move_bookmark` says the folder a bookmark left and
/// `rename_bookmark` the title it replaced, so each can be undone by hand. `add_reading_list_entry`
/// adds an address, and `group_tabs` can empty a group, which the browser then removes, so neither
/// is suggested (`docs/design/manifest-apply.md`). The suggestion is a second line beside the
/// declaration, so no call runs on a plan's approval alone until the person declares it so.
const COVERED: &[(&str, &str)] = &[
    ("bookmarks-write", "create_bookmark_folder"),
    ("bookmarks-write", "move_bookmark"),
    ("bookmarks-write", "rename_bookmark"),
    ("tabs-manage", "pin_tab"),
];

impl Installed {
    /// The command that declares a server for `group` of the tools, or for every tool where there
    /// is none, to be pasted into a POSIX shell. A group's server has the alias `brave-<group>` and
    /// the others' is `brave`, so each is granted, approved and remembered apart. The declaration
    /// of a group that [`tools::Group::ask_every_call`] is set for also has `--ask-every-call`, and
    /// that of a group that [`tools::Group::asks_in_browser`] is set for also has `--tool-timeout`
    /// with the bound of [`relay::IN_BROWSER_TOOL_TIMEOUT`], which is above the wait of its server.
    /// The declaration of a group with tools in [`CHOICES`] also has a `--choice <tool>:<argument>`
    /// for each, after those, and one with tools in [`APPLIES`] an `--apply
    /// <tool>:<argument>=<kind>` for each. The directory and the program are quoted as [`quoted`]
    /// says, and the line is bytes, since either may be a name that is not UTF-8.
    pub fn declaration(&self, group: Option<&str>) -> OsString {
        self.line(group, false)
    }

    /// The tools of `group` in [`COVERED`], and the declaration [`Installed::declaration`] gives
    /// with a `--plan-covers <tool>` for each after its `--apply`s, or nothing where the group has
    /// none of them. The server for every tool has no `--apply`, so it is suggested none.
    pub fn covering(&self, group: &str) -> Option<(Vec<&'static str>, OsString)> {
        let tools: Vec<&'static str> = COVERED
            .iter()
            .filter(|(id, _)| *id == group)
            .map(|(_, tool)| *tool)
            .collect();
        (!tools.is_empty()).then(|| (tools, self.line(Some(group), true)))
    }

    /// The declaration of `group`, with its `--plan-covers` marks where `covered` says so.
    fn line(&self, group: Option<&str>, covered: bool) -> OsString {
        let choices: String = CHOICES
            .iter()
            .filter(|(id, ..)| Some(*id) == group)
            .map(|(_, tool, argument)| format!(" --choice {tool}:{argument}"))
            .chain(
                APPLIES
                    .iter()
                    .filter(|(id, ..)| Some(*id) == group)
                    .map(|(_, tool, argument, kind)| format!(" --apply {tool}:{argument}={kind}")),
            )
            .chain(
                COVERED
                    .iter()
                    .filter(|(id, _)| covered && Some(*id) == group)
                    .map(|(_, tool)| format!(" --plan-covers {tool}")),
            )
            .collect();
        let (alias, asked, bound, group) = match group {
            Some(group) => (
                format!("brave-{group}"),
                tools::asks_every_call(group),
                tools::asks_in_browser(Some(group)),
                format!(" --group {group}"),
            ),
            None => ("brave".to_string(), false, false, String::new()),
        };
        let asked = if asked { " --ask-every-call" } else { "" };
        let bound = if bound {
            format!(
                " --tool-timeout {}",
                relay::IN_BROWSER_TOOL_TIMEOUT.as_secs()
            )
        } else {
            String::new()
        };
        let mut line = OsString::from(format!(
            "bravebot mcp add {alias} -s user{asked}{bound}{choices} --dir "
        ));
        line.push(quoted(self.directory.as_os_str()));
        line.push(" -- ");
        line.push(quoted(self.program.as_os_str()));
        line.push(format!(" mcp{group}"));
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A manifest anywhere else is never read, so the location is the one Brave reads on each
    /// platform: Chrome's on macOS, and Brave's own profile's on Linux.
    #[test]
    fn the_manifest_goes_where_brave_reads_it() {
        let home = Path::new("/home/a-person");
        assert_eq!(
            manifest_directory_for(true, home, None),
            home.join("Library/Application Support/Google/Chrome/NativeMessagingHosts")
        );
        assert_eq!(
            manifest_directory_for(false, home, None),
            home.join(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts")
        );
        assert_eq!(
            manifest_directory_for(false, home, Some(Path::new("/xdg"))),
            Path::new("/xdg/BraveSoftware/Brave-Browser/NativeMessagingHosts")
        );
        assert_eq!(
            manifest_directory_for(false, home, Some(Path::new("relative"))),
            home.join(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts")
        );
    }

    /// Brave's ids are 32 letters from a to p, and nothing else is one.
    #[test]
    fn an_extension_id_is_32_letters_from_a_to_p() {
        assert!(is_extension_id("abcdefghijklmnopabcdefghijklmnop"));
        assert!(!is_extension_id("abcdefghijklmnopabcdefghijklmno"));
        assert!(!is_extension_id("abcdefghijklmnopabcdefghijklmnoq"));
        assert!(!is_extension_id("ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP"));
        assert!(!is_extension_id("abcdefghijklmnop/../../../../../"));
    }

    fn asked<'a>(words: &[&'a str]) -> Arguments<'a> {
        arguments(words).unwrap_or_else(|| panic!("{words:?} were not taken"))
    }

    /// With no flag the words are a directory for the manifest and an extension id, each optional,
    /// and no group, which is the one server for every tool.
    #[test]
    fn install_with_no_group_asks_for_the_one_server_of_every_tool() {
        let none = Arguments {
            manifests: None,
            groups: Vec::new(),
            extension: None,
        };
        assert_eq!(asked(&[]), none);
        assert_eq!(
            asked(&["--manifest-dir", "/m", "abcdefghijklmnopabcdefghijklmnop"]),
            Arguments {
                manifests: Some("/m"),
                extension: Some("abcdefghijklmnopabcdefghijklmnop"),
                ..none
            }
        );
    }

    /// `--groups` names groups in one comma-separated word, the flags may come in any order, and a
    /// group named twice is declared once, in the order it was first named.
    #[test]
    fn groups_are_read_from_one_word_in_any_order_and_each_is_kept_once() {
        let expected = Arguments {
            manifests: Some("/m"),
            groups: vec!["history-read", "tabs-read"],
            extension: None,
        };
        assert_eq!(
            asked(&[
                "--groups",
                "history-read,tabs-read,history-read",
                "--manifest-dir",
                "/m"
            ]),
            expected
        );
        assert_eq!(
            asked(&["--manifest-dir", "/m", "--groups", "history-read,tabs-read"]),
            expected
        );
        assert_eq!(asked(&["--groups", "remove-data"]).groups, ["remove-data"]);
    }

    /// A word `install` does not take is answered with the usage and writes nothing, so a group
    /// that is misspelt, a flag with no value and two flags that disagree each declare nothing
    /// where a person meant something.
    #[test]
    fn install_refuses_words_it_does_not_take() {
        let id = "abcdefghijklmnopabcdefghijklmnop";
        for words in [
            &["--groups"][..],
            &["--groups", "nope"],
            &["--groups", "tabs-read,nope"],
            &["--groups", "tabs-read,"],
            &["--groups", ","],
            &["--groups", ""],
            &["--groups", "Tabs-Read"],
            &["--groups", "--preset", "look"],
            &["--preset"],
            &["--preset", "nope"],
            &["--preset", "Look"],
            &["--preset", "look,read"],
            &["--groups", "tabs-read", "--preset", "look"],
            &["--preset", "look", "--groups", "tabs-read"],
            &["--groups", "tabs-read", "--groups", "history-read"],
            &["--preset", "look", "--preset", "read"],
            &["--manifest-dir"],
            &["--manifest-dir", "/a", "--manifest-dir", "/b"],
            &["--group", "tabs-read"],
            &["--unknown"],
            &[id, id],
            &["--groups", "tabs-read", "-"],
        ] {
            assert_eq!(arguments(words), None, "{words:?}");
        }
    }

    /// A preset names its groups exactly, so the lines printed for it are the ones its name
    /// promises, and each group it names is one a server can be started for and has a tool.
    #[test]
    fn a_preset_names_the_groups_that_have_a_tool() {
        let groups = |name| asked(&["--preset", name]).groups;
        assert_eq!(groups("off"), ["platform"]);
        assert_eq!(
            groups("look"),
            ["tabs-read", "history-read", "bookmarks-read"]
        );
        assert_eq!(
            groups("read"),
            ["tabs-read", "history-read", "bookmarks-read", "page-read"]
        );
        assert_eq!(
            groups("browse"),
            [
                "tabs-read",
                "history-read",
                "bookmarks-read",
                "page-read",
                "tabs-manage",
                "bookmarks-write",
                "navigate"
            ]
        );
        let names: Vec<&str> = PRESETS.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["off", "look", "read", "browse"]);
        for (name, groups) in PRESETS {
            for group in *groups {
                assert!(tools::group(group).is_some(), "{name}: {group}");
                assert!(
                    tools::offered(Some(group)).next().is_some(),
                    "{name}: {group} has no tool"
                );
            }
        }
    }

    /// A group's server has an alias of its own and is started for its group, and the server for
    /// every tool is declared as `brave` with no group word.
    #[test]
    fn a_declaration_names_the_group_in_the_alias_and_in_the_program_words() {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        assert_eq!(
            installed.declaration(None),
            "bravebot mcp add brave -s user --dir /d -- /p/bravebot-browser mcp"
        );
        assert_eq!(
            installed.declaration(Some("tabs-read")),
            "bravebot mcp add brave-tabs-read -s user --dir /d -- /p/bravebot-browser mcp \
             --group tabs-read"
        );
    }

    /// A name made of the characters a path usually has is printed as it is, and any other is one
    /// word in single quotes, so what a shell reads is the name and nothing it would act on: a
    /// space, a quote, `$`, a backtick, a `~` at the start, a newline. The empty name is a word
    /// too. A name that is not UTF-8 is copied byte for byte, and differs from the name its
    /// lossy rendering spells.
    #[test]
    fn a_name_is_one_shell_word_in_single_quotes_unless_it_is_made_of_plain_characters() {
        let word = |name: &[u8]| quoted(OsStr::from_bytes(name));
        for (name, written) in [
            (
                &b"/Users/me/.bravebot-browser"[..],
                &b"/Users/me/.bravebot-browser"[..],
            ),
            (b"/opt/a_b-c.d:e,f+g@h", b"/opt/a_b-c.d:e,f+g@h"),
            (b"-dir", b"-dir"),
            (b"", b"''"),
            (b"/with space/x", b"'/with space/x'"),
            (b"/it's/x", br"'/it'\''s/x'"),
            (b"'", br"''\'''"),
            (b"''", br"''\'''\'''"),
            (b"/a$b/$(c)", b"'/a$b/$(c)'"),
            (b"/`c`", b"'/`c`'"),
            (b"/a;b&c|d>e<f", b"'/a;b&c|d>e<f'"),
            (br#"/a"b\c"#, br#"'/a"b\c'"#),
            (b"~/x", b"'~/x'"),
            (b"=x", b"'=x'"),
            (b"#x", b"'#x'"),
            (b"/a*?[b]", b"'/a*?[b]'"),
            (b"/a\nb", b"'/a\nb'"),
            (b"/d\xff/x", b"'/d\xff/x'"),
            (b"/d\xef\xbf\xbd/x", b"'/d\xef\xbf\xbd/x'"),
        ] {
            assert_eq!(
                word(name).as_bytes(),
                written,
                "{:?}",
                String::from_utf8_lossy(name)
            );
        }
        assert_ne!(word(b"/d\xff/x"), word("/d\u{FFFD}/x".as_bytes()));
    }

    /// The directory and the program are the two words of a declaration that are paths, and each
    /// is quoted where it needs to be, with the rest of the line as it was.
    #[test]
    fn a_declaration_quotes_the_directory_and_the_program() {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/my dir/it's"),
            program: PathBuf::from("/Users/Jane Doe/$HOME/bravebot-browser"),
        };
        assert_eq!(
            installed.declaration(Some("cookies")),
            r"bravebot mcp add brave-cookies -s user --ask-every-call --dir '/my dir/it'\''s' -- '/Users/Jane Doe/$HOME/bravebot-browser' mcp --group cookies"
        );
        assert_eq!(
            installed.declaration(None),
            r"bravebot mcp add brave -s user --dir '/my dir/it'\''s' -- '/Users/Jane Doe/$HOME/bravebot-browser' mcp"
        );
        let raw = Installed {
            directory: PathBuf::from(OsStr::from_bytes(b"/d\xff")),
            ..installed
        };
        let line = raw.declaration(None);
        assert!(
            line.as_bytes().windows(5).any(|bytes| bytes == b"'/d\xff'"),
            "{line:?}"
        );
    }

    /// A group whose tools act on data a standing allowance should not cover is declared to ask
    /// about every call, with the flag before the `--` that starts the program, where `mcp add`
    /// reads its own flags.
    #[test]
    fn the_declaration_of_a_group_asked_every_call_says_so_before_the_program() {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        assert_eq!(
            installed.declaration(Some("remove-data")),
            "bravebot mcp add brave-remove-data -s user --ask-every-call --dir /d -- \
             /p/bravebot-browser mcp --group remove-data"
        );
        assert_eq!(
            installed.declaration(Some("cookies")),
            "bravebot mcp add brave-cookies -s user --ask-every-call --dir /d -- \
             /p/bravebot-browser mcp --group cookies"
        );
    }

    /// The group whose actions the person answers in a window of the browser is declared to ask
    /// about every call and with a bound on a call above the wait of its server, both before the
    /// `--`. Without the bound a call is held to the agent's default, which a change to it would
    /// move under the 90 seconds the server waits, and the agent would stop the server while it
    /// still waited for the person.
    #[test]
    fn the_declarations_of_scripts_the_input_groups_capture_trusted_console_trusted_upload_trusted_and_screen_ask_about_every_call_and_bound_a_call_above_the_servers_wait()
     {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        for group in [
            "scripts",
            "input-trusted",
            "capture-trusted",
            "console-trusted",
            "upload-trusted",
            "screen",
        ] {
            assert_eq!(
                installed.declaration(Some(group)),
                format!(
                    "bravebot mcp add brave-{group} -s user --ask-every-call --tool-timeout 120 \
                     --dir /d -- /p/bravebot-browser mcp --group {group}"
                )
                .as_str()
            );
        }
        for other in tools::ids().filter(|id| {
            ![
                "scripts",
                "input",
                "input-trusted",
                "capture-trusted",
                "console-trusted",
                "upload-trusted",
                "screen",
            ]
            .contains(id)
        }) {
            assert!(
                !installed
                    .declaration(Some(other))
                    .to_string_lossy()
                    .contains("--tool-timeout"),
                "{other}"
            );
        }
        assert!(
            !installed
                .declaration(None)
                .to_string_lossy()
                .contains("--tool-timeout")
        );
    }

    /// The `input` group is the one whose tools take the number of an element, so its declaration
    /// names the `chosen_number` of each of the three as taking a choice (SERVERS-22), after the
    /// flags that say every call is asked about and before the `--`. Every other declaration names
    /// none, `input-trusted` included, since its tools take a role and a name and no number. The
    /// regressions it rejects are a declaration with no pairs, one with a pair missing, and one
    /// that gives the pairs to a group that has no such argument.
    #[test]
    fn the_declaration_of_the_input_group_declares_the_chosen_number_of_its_three_tools_as_taking_a_choice()
     {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        assert_eq!(
            installed.declaration(Some("input")),
            "bravebot mcp add brave-input -s user --ask-every-call --tool-timeout 120 \
             --choice click_element:chosen_number --choice type_text:chosen_number \
             --choice select_option:chosen_number --dir /d -- /p/bravebot-browser mcp --group input"
        );
        for other in tools::ids().filter(|id| *id != "input") {
            assert!(
                !installed
                    .declaration(Some(other))
                    .to_string_lossy()
                    .contains("--choice"),
                "{other}"
            );
        }
        assert!(
            !installed
                .declaration(None)
                .to_string_lossy()
                .contains("--choice")
        );
    }

    /// SERVERS-26. No declaration `install` prints says a plan's approval covers a tool: that is
    /// suggested apart, as the same declaration with a `--plan-covers` for each tool of the group in
    /// [`COVERED`] after its `--apply`s, and only for a group that has such a tool. The regressions
    /// it rejects are a printed declaration that covers a tool nobody chose to cover, a suggestion
    /// that differs from the declaration in more than its marks, and one for a tool that adds an
    /// address or can remove a group.
    #[test]
    fn what_a_plans_approval_may_cover_is_suggested_apart_from_the_declaration() {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        for group in tools::ids() {
            let declared = installed.declaration(Some(group));
            assert!(
                !declared.to_string_lossy().contains("--plan-covers"),
                "{group}"
            );
            let Some((tools, line)) = installed.covering(group) else {
                assert!(
                    !["bookmarks-write", "tabs-manage"].contains(&group),
                    "{group}"
                );
                continue;
            };
            let marks: String = tools
                .iter()
                .map(|tool| format!(" --plan-covers {tool}"))
                .collect();
            let declared = declared.to_string_lossy();
            let (before, after) = declared.split_once(" --dir ").expect("a --dir");
            assert_eq!(
                line.to_string_lossy(),
                format!("{before}{marks} --dir {after}")
            );
        }
        assert_eq!(
            installed
                .covering("bookmarks-write")
                .map(|(tools, _)| tools),
            Some(vec![
                "create_bookmark_folder",
                "move_bookmark",
                "rename_bookmark"
            ])
        );
        assert_eq!(
            installed.covering("tabs-manage").map(|(tools, _)| tools),
            Some(vec!["pin_tab"])
        );
    }

    /// The `bookmarks-write` declaration lets a row of an apply step fill a folder's title as new
    /// text, a bookmark's URL from a list and the folder it moves to from the row that made it, and
    /// no other declaration names any. Each named argument is one its tool's schema takes, and the
    /// group does not ask every call, which a server whose rows are approved as one list must not.
    #[test]
    fn the_declaration_of_bookmarks_write_names_the_arguments_a_row_may_fill() {
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        assert_eq!(
            installed.declaration(Some("bookmarks-write")),
            "bravebot mcp add brave-bookmarks-write -s user \
             --apply create_bookmark_folder:title=new --apply move_bookmark:url=entry \
             --apply move_bookmark:folder=row,entry --apply rename_bookmark:url=entry \
             --apply rename_bookmark:title=new --apply add_reading_list_entry:url=entry \
             --apply add_reading_list_entry:title=entry,new --dir /d -- \
             /p/bravebot-browser mcp --group \
             bookmarks-write"
        );
        assert_eq!(
            installed.declaration(Some("tabs-manage")),
            "bravebot mcp add brave-tabs-manage -s user --apply pin_tab:url=entry \
             --apply group_tabs:urls=entries --apply group_tabs:title=new --dir /d -- \
             /p/bravebot-browser mcp --group tabs-manage"
        );
        for other in tools::ids().filter(|id| !["bookmarks-write", "tabs-manage"].contains(id)) {
            assert!(
                !installed
                    .declaration(Some(other))
                    .to_string_lossy()
                    .contains("--apply"),
                "{other}"
            );
        }
        for (group, tool, argument, _) in APPLIES {
            assert!(!tools::asks_every_call(group), "{group}");
            let listed = tools::TOOLS
                .iter()
                .find(|listed| listed.name == *tool && listed.group == *group)
                .expect("a tool of the group")
                .listed();
            assert!(
                listed["inputSchema"]["properties"].get(*argument).is_some(),
                "{tool}:{argument}"
            );
        }
    }

    /// The pairs `install` declares are the arguments the relay's schemas call `chosen_number`,
    /// in the group that holds the tool, and a group that declares a choice is asked about every
    /// call. The regressions it rejects are a tool that takes a chosen number and is left out
    /// of the declaration, and a pair that names a tool or a group the table does not have.
    #[test]
    fn the_declared_choices_are_the_tools_whose_schema_takes_a_chosen_number() {
        let mut taking: Vec<(&str, &str, &str)> = tools::TOOLS
            .iter()
            .filter(|tool| {
                tool.listed()["inputSchema"]["properties"]
                    .get("chosen_number")
                    .is_some()
            })
            .map(|tool| (tool.group, tool.name, "chosen_number"))
            .collect();
        let mut declared = CHOICES.to_vec();
        taking.sort();
        declared.sort();
        assert_eq!(declared, taking);
        for (group, ..) in CHOICES {
            assert!(tools::asks_every_call(group), "{group}");
        }
    }

    /// ROUTE-11: no declaration names an argument of `run_script` as taking a choice, so the one
    /// number a processor's answer can supply never reaches the code or the address of a script.
    /// Every pair in the table is the `chosen_number` of a tool of a group that is not `scripts`,
    /// and the declaration of `scripts` has no `--choice`. The regression it rejects is a row such
    /// as `("scripts", "run_script", "code")` or `("scripts", "run_script", "url")`, which
    /// would let a page steer a processor's number into the text the person approves as a whole.
    #[test]
    fn the_declared_choices_name_no_tool_of_scripts_and_no_argument_that_holds_code_or_an_address()
    {
        for (group, tool, argument) in CHOICES {
            assert_ne!(*group, "scripts", "{tool}");
            assert_ne!(*tool, "run_script", "{group}");
            assert_eq!(*argument, "chosen_number", "{group}:{tool}");
        }
        let installed = Installed {
            manifest: PathBuf::from("/m/com.brave.bravebot.json"),
            directory: PathBuf::from("/d"),
            program: PathBuf::from("/p/bravebot-browser"),
        };
        assert!(
            !installed
                .declaration(Some("scripts"))
                .to_string_lossy()
                .contains("--choice")
        );
    }

    /// A preset is a set of groups a person turns on together, and a group that acts on a page,
    /// deletes data or reads cookies is a choice of its own (BROWSER-20), so no preset prints the
    /// declaration of a group that is asked about every call, `input` among them.
    #[test]
    fn no_preset_names_a_group_that_is_asked_about_every_call() {
        for (name, groups) in PRESETS {
            for group in *groups {
                assert!(!tools::asks_every_call(group), "{name}: {group}");
                assert_ne!(*group, "scripts", "{name}");
                assert_ne!(*group, "input", "{name}");
                assert_ne!(*group, "input-trusted", "{name}");
                assert_ne!(*group, "capture-trusted", "{name}");
                assert_ne!(*group, "console-trusted", "{name}");
                assert_ne!(*group, "upload-trusted", "{name}");
                assert_ne!(*group, "screen", "{name}");
            }
        }
        assert!(tools::asks_every_call("scripts"));
        assert!(tools::asks_every_call("input"));
        assert!(tools::asks_every_call("input-trusted"));
        assert!(tools::asks_every_call("capture-trusted"));
        assert!(tools::asks_every_call("console-trusted"));
        assert!(tools::asks_every_call("upload-trusted"));
        assert!(tools::asks_every_call("screen"));
    }

    const ID: &str = "abcdefghijklmnopabcdefghijklmnop";

    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A program that can write the manifests directory can plant a link at a staged name computed
    /// from the process number. The write goes to a name made exclusively and is renamed over the
    /// manifest, so the file the link leads to keeps what it held, a link that leads to nothing leads
    /// to nothing afterwards, and nothing is left beside the manifest. The regressions it rejects are
    /// a staged file opened with truncation at that name, which writes the manifest into the victim,
    /// and one opened exclusively at that name, which fails the install.
    #[test]
    fn a_manifest_is_not_written_through_a_link_at_a_name_from_the_process_number() {
        let scratch = tempfile::tempdir().unwrap();
        let manifests = scratch.path().join("manifests");
        std::fs::create_dir(&manifests).unwrap();
        let victim = scratch.path().join("victim");
        std::fs::write(&victim, "keep").unwrap();
        let dangling = scratch.path().join("not-there");
        let planted = manifests.join(format!(".{HOST_NAME}.json.{}", std::process::id()));
        let program = scratch.path().join("bravebot-browser");
        std::fs::write(&program, "").unwrap();
        let directory = scratch.path().join("relay");

        for target in [&victim, &dangling] {
            std::os::unix::fs::symlink(target, &planted).unwrap();
            let installed = install(ID, &program, &manifests, &directory).unwrap();
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
            assert!(
                !dangling.exists(),
                "a link at the staged name was written through"
            );
            let text = std::fs::read_to_string(&installed.manifest).unwrap();
            let read: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(read["name"], HOST_NAME);
            assert_eq!(
                read["allowed_origins"],
                serde_json::json!([format!("chrome-extension://{ID}/")])
            );
            std::fs::remove_file(&planted).unwrap();
            assert_eq!(names(&manifests), [format!("{HOST_NAME}.json")]);
        }
    }

    /// Where the manifest cannot be put in place, nothing is left beside it: a name the rename
    /// cannot replace stands as the manifest, and the staged file is removed. The regression it
    /// rejects is a failed rename that leaves the staged file in the directory Brave reads.
    #[test]
    fn a_failed_replacement_leaves_no_staged_file() {
        let manifests = tempfile::tempdir().unwrap();
        let manifest = manifests.path().join(format!("{HOST_NAME}.json"));
        std::fs::create_dir(&manifest).unwrap();
        assert!(replace(manifests.path(), &format!("{HOST_NAME}.json"), b"{}").is_err());
        assert_eq!(names(manifests.path()), [format!("{HOST_NAME}.json")]);
        assert!(manifest.is_dir());
    }

    /// A name that is taken is replaced by another up to a bound, and then the write fails. The
    /// regressions it rejects are a writer that tries once, which one planted name defeats, and one
    /// that tries without end.
    #[test]
    fn a_taken_staged_name_is_replaced_by_another_up_to_a_bound() {
        use std::cell::Cell;
        let directory = tempfile::tempdir().unwrap();
        let taken = || io::Error::from(io::ErrorKind::AlreadyExists);

        let calls = Cell::new(0);
        let (name, _) = create_staged_with(directory.path(), "m.json", |name| {
            calls.set(calls.get() + 1);
            if calls.get() < STAGED_ATTEMPTS {
                return Err(taken());
            }
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(name)
        })
        .unwrap();
        assert_eq!(calls.get(), STAGED_ATTEMPTS);
        assert!(name.exists());

        calls.set(0);
        let failed = create_staged_with(directory.path(), "m.json", |_| {
            calls.set(calls.get() + 1);
            Err(taken())
        })
        .unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(calls.get(), STAGED_ATTEMPTS);

        calls.set(0);
        let other = create_staged_with(directory.path(), "m.json", |_| {
            calls.set(calls.get() + 1);
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert_eq!(other.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(calls.get(), 1);
    }

    /// The staged name has 32 hexadecimal digits that differ from one name to the next, where the
    /// process number, which another process can read, would repeat. The regressions it rejects are
    /// a name made from the process number or a fixed word.
    #[test]
    fn a_staged_name_is_not_derived_from_the_process_number() {
        let directory = Path::new("/m");
        let first = staged_name(directory, "m.json");
        let second = staged_name(directory, "m.json");
        assert_ne!(first, second);
        for name in [first, second] {
            let name = name.file_name().unwrap().to_str().unwrap().to_string();
            let digits = name
                .strip_prefix(".m.json.")
                .and_then(|rest| rest.strip_suffix(".tmp"));
            assert!(digits.is_some(), "{name}");
            let digits = digits.unwrap();
            assert_eq!(digits.len(), 32, "{name}");
            assert!(
                digits.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "{name}"
            );
        }
    }
}
