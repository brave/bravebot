//! Prompt files: `~/.bravebot/prompts/<name>.md`, expanded into the box by `/name args` (CMD-17).
//!
//! The expansion writes text into the box and sends nothing, so what is sent is a line a person
//! saw. A project's own `<workspace>/prompts/<name>.md` is read too, but only where the trust map
//! vouches for that `prompts` directory, the vouch a skill directory needs (SKILL-4); where it does
//! not, the workspace directory is not read and a line that names a file only there is a prompt as
//! typed. Where a name is in both directories, the workspace's file wins, a project's own shadowing
//! the person's the way a project's own skill shadows a global one of the same name. No name is
//! listed from disk. A name is looked up when Enter is pressed on a line that starts with it, and
//! the file a project's directory holds is asked about again at that press: a vouch for the
//! directory is not a vouch for a file a turn has written since.

use std::io::Read;
use std::path::{Path, PathBuf};

use bravebot_agent::Workspace;
use bravebot_agent::skills::{body_after_frontmatter, declarations};
use bravebot_core::label::Integrity;
use bravebot_core::trust::TrustStore;

/// The directory inside the user's own `~/.bravebot`, and inside a workspace, that holds the files.
const DIRECTORY: &str = "prompts";

/// The only extension a prompt file has.
const EXTENSION: &str = "md";

/// The most a file may hold, so a mistaken link cannot put a log into the box.
pub const LIMIT: u64 = 64 * 1024;

/// Where the person's prompt files live, or `None` where the platform names no home.
pub fn directory() -> Option<PathBuf> {
    bravebot_agent::home::directory().map(|home| home.join(DIRECTORY))
}

/// A project's own prompt directory and the trust map in force for the files in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    directory: PathBuf,
    trust: TrustStore,
}

impl Project {
    /// Where a project's own prompt files live, where the trust map vouches for that directory, and
    /// `None` where it does not.
    ///
    /// The directory is checked by name alone, before anything inside it is read, for the reason a
    /// skill directory is checked that way (SKILL-4): a name inside an unvouched directory is
    /// content too, and must not reach a notice or a lookup before the directory itself is
    /// trusted. The map is carried with it because that check is not the last one: see
    /// [`Project::vouches_for`].
    pub fn vouched_for(workspace: &Workspace, trust: &TrustStore) -> Option<Self> {
        trust.is_trusted(DIRECTORY).then(|| Self {
            directory: workspace.root().join(DIRECTORY),
            trust: trust.clone(),
        })
    }

    /// Whether this is the directory of `workspace` with `trust` in force, which is how a caller
    /// settling it every pass asks whether anything has changed without cloning the map.
    pub fn is_for(&self, workspace: &Workspace, trust: &TrustStore) -> bool {
        self.directory == workspace.root().join(DIRECTORY) && &self.trust == trust
    }

    /// This directory, with `trust` in force instead of the map it was built with.
    ///
    /// For the press that expands a line while a turn runs: the settled clone is from before the
    /// turn began, but a turn may have written untrusted bytes to a file in this directory since,
    /// and the pass that would notice is `settle_between_frames`, which a running turn does not
    /// reach. The caller asks the turn's own map instead of waiting for the next settle.
    #[must_use]
    pub fn with_trust(&self, trust: TrustStore) -> Self {
        Self {
            directory: self.directory.clone(),
            trust,
        }
    }

    /// Where `file` sits in this directory, and `None` where no file of that name is there, which
    /// is when the person's own directory answers the name instead.
    pub fn file_named(&self, file: &str) -> Option<PathBuf> {
        let path = self.directory.join(file);
        // Before `metadata` follows a link at `prompts/<name>.md` (or at `prompts`) to a share: on
        // Windows that connects to its host, and the target is the repository's to choose.
        if bravebot_filetype::network_path::reaches_a_network_path(&path, |link| {
            std::fs::read_link(link).ok()
        }) {
            return None;
        }
        std::fs::metadata(&path)
            .is_ok_and(|metadata| metadata.is_file())
            .then_some(path)
    }

    /// Whether the trust map vouches for `file` in this directory, by the weakest rule bearing on
    /// it, which is how a file beside a project's skill is judged (SKILL-4). `path` is where
    /// `file_named` found it.
    ///
    /// Asked at the press that expands a line, and not once for the directory: a turn that writes
    /// untrusted bytes to `prompts/<name>.md` records a rule about that file and leaves the rule
    /// about the directory as it was, so a directory vouched for at startup can hold a file nobody
    /// vouches for now.
    ///
    /// A link is a path the lookup would otherwise never compare: `path` is asked about under its
    /// own name, but a link there is content that decides where the read actually lands, the same
    /// as a host or a path read out of a decision, and is followed only after the map has been
    /// asked about where it leads. Where `path` is a link, the map is asked again about the
    /// resolved path, so a link under a vouched name cannot answer for bytes the map distrusts or
    /// that sit outside the directory entirely.
    fn vouches_for(&self, file: &str, path: &Path) -> bool {
        if self.trust.integrity_beneath(&format!("{DIRECTORY}/{file}")) != Some(Integrity::Trusted)
        {
            return false;
        }
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let Ok(resolved) = std::fs::canonicalize(path) else {
                    return false;
                };
                // A landing whose name is not text is refused before the map is asked: it takes
                // `&str`, and a lossy rendering would let the map answer about a different path,
                // one spelled with the replacement character, than the one the link leads to
                // (PATH-001).
                let Some(resolved) = resolved.to_str() else {
                    return false;
                };
                self.trust.integrity_beneath(resolved) == Some(Integrity::Trusted)
            }
            Ok(_) => true,
            Err(_) => false,
        }
    }
}

/// What a line turns out to be, once its first word has been looked up.
#[derive(Debug, PartialEq, Eq)]
pub enum Expansion {
    /// No file is named by the line, so it is a prompt and is sent as typed.
    NotOne,
    /// The text that replaces the line in the box.
    Expanded(String),
    /// The text that replaces the line in the box, and the model the file names, which the model
    /// picker opens on. Nothing is chosen until the person presses Enter in the picker.
    ExpandedForModel { text: String, model: String },
    /// A file is named and cannot be used. The line stays as typed and nothing is sent. `path` is
    /// the file that was looked up, which a note names, so a refusal says which of the two
    /// directories the name was answered from.
    Refused {
        name: String,
        path: PathBuf,
        why: Why,
    },
}

/// Why a named file was not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Not a regular file, not readable, or not text.
    Unreadable,
    /// Longer than [`LIMIT`].
    TooLarge,
    /// Nothing but front matter and blank lines.
    Empty,
    /// The `agent` key is not one word.
    AgentNotAName,
    /// The `model` key is not one word.
    ModelNotAName,
    /// Both `agent` and `model` are named. The box holds one form, so neither is used.
    AgentAndModel,
    /// The text would begin with a word a command claims, so the next Enter would carry out a
    /// command that came out of a file (CMD-1).
    BeginsWithACommand,
    /// A file in a project's own directory the trust map no longer vouches for, which a turn that
    /// wrote untrusted bytes there is what leaves. The person's own file of the same name is not
    /// read in its place: a name that answered to the project a moment ago does not quietly
    /// answer to somewhere else.
    NotVouchedFor,
}

/// Look the line's first word up in `directory` and expand the file it names.
///
/// `line` is what the box held with any folded paste put back to its words. `project` is a
/// project's own prompt directory, where the trust map vouches for it, and is tried first: a
/// name in both directories is the project's file, a project's own shadowing the person's the
/// way a project's own skill shadows a global one.
pub fn expand(directory: &Path, project: Option<&Project>, line: &str) -> Expansion {
    let Some((name, arguments)) = split(line) else {
        return Expansion::NotOne;
    };
    let file = format!("{name}.{EXTENSION}");
    let path = match project.and_then(|project| project.file_named(&file)) {
        // Asked of the map in force at this press rather than of the vouch that named the
        // directory, so a file a turn has written to since is refused and not read.
        Some(path) if project.is_some_and(|project| project.vouches_for(&file, &path)) => path,
        Some(path) => return refused(name, path, Why::NotVouchedFor),
        None => directory.join(&file),
    };
    let refused = |why| refused(name, path.clone(), why);
    // Checked before opening: opening a pipe blocks until something writes to it. A path that
    // cannot be examined at all (no directory, a name too long for the platform) names no file,
    // so the line is a prompt like any other.
    let Ok(metadata) = std::fs::metadata(&path) else {
        return Expansion::NotOne;
    };
    if !metadata.is_file() {
        return refused(Why::Unreadable);
    }
    let mut bytes = Vec::new();
    let read =
        std::fs::File::open(&path).and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes));
    if read.is_err() {
        return refused(Why::Unreadable);
    }
    if bytes.len() as u64 > LIMIT {
        return refused(Why::TooLarge);
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return refused(Why::Unreadable);
    };

    let body = substitute(body_after_frontmatter(&text), arguments);
    let body = body.trim();
    if body.is_empty() {
        return refused(Why::Empty);
    }
    let declared = declarations(&text);
    let key = |key: &str| {
        declared
            .as_ref()
            .and_then(|declared| declared.get(key).cloned())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    match (key("agent"), key("model")) {
        (Some(_), Some(_)) => refused(Why::AgentAndModel),
        (None, None) if begins_with_a_command(body) => refused(Why::BeginsWithACommand),
        (None, None) => Expansion::Expanded(body.to_string()),
        (Some(agent), None) if is_one_word(&agent) => Expansion::Expanded(format!(
            "{} {agent} {body}",
            crate::command_table::AGENT_COMMAND
        )),
        (Some(_), None) => refused(Why::AgentNotAName),
        // The body stays the text of the box, so it is held to the same rule as one with no key.
        (None, Some(_)) if begins_with_a_command(body) => refused(Why::BeginsWithACommand),
        (None, Some(model)) if is_one_word(&model) => Expansion::ExpandedForModel {
            text: body.to_string(),
            model,
        },
        (None, Some(_)) => refused(Why::ModelNotAName),
    }
}

fn refused(name: &str, path: PathBuf, why: Why) -> Expansion {
    Expansion::Refused {
        name: name.to_string(),
        path,
        why,
    }
}

/// The name a line starts with and what follows it, or `None` where the first word cannot name a
/// file.
///
/// A name is letters, digits, `-` and `_`, so it cannot climb out of the directory or name a
/// hidden file. A word a command claims is never a name: `/init the project` is a prompt (CMD-2),
/// and it stays one however `init.md` reads.
fn split(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (name, arguments) = rest.split_at(end);
    let well_formed = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    (well_formed && !claimed_by_a_command(name)).then(|| (name, arguments.trim()))
}

fn claimed_by_a_command(word: &str) -> bool {
    crate::command_table::commands()
        .iter()
        .any(|command| command.name.strip_prefix('/') == Some(word))
}

fn begins_with_a_command(text: &str) -> bool {
    text.strip_prefix('/').is_some_and(|rest| {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        claimed_by_a_command(&rest[..end])
    })
}

fn is_one_word(word: &str) -> bool {
    !word.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// `$ARGUMENTS` becomes everything after the name, and `$1` to `$9` the whitespace-separated words
/// of it, or nothing where the line has fewer.
///
/// One pass over the template, so text that came from the line is never read for another `$`.
fn substitute(template: &str, arguments: &str) -> String {
    let words: Vec<&str> = arguments.split_whitespace().collect();
    let mut out = String::with_capacity(template.len() + arguments.len());
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some(tail) = after.strip_prefix("ARGUMENTS") {
            out.push_str(arguments);
            rest = tail;
        } else if let Some(digit) = after.chars().next().filter(|c| ('1'..='9').contains(c)) {
            let place = digit as usize - '1' as usize;
            out.push_str(words.get(place).copied().unwrap_or(""));
            rest = &after[1..];
        } else {
            out.push('$');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A prompt file in a project's own directory is not looked up through a link whose target is a
    /// network path. The target is `//<a real file>`, which a Unix host reads as that file, so a
    /// lookup that follows the link before reading its target finds the file and one that reads the
    /// target first does not. The same layout with a local target is found, so the refusal is the
    /// target's.
    #[cfg(unix)]
    #[test]
    fn a_prompt_file_that_is_a_link_to_a_network_path_is_not_looked_up() {
        let (project, root) = project("prompt-files-network-link", &[("real.md", "text")], &[]);
        let real = root.join(DIRECTORY).join("real.md");
        let prompts = root.join(DIRECTORY);
        std::os::unix::fs::symlink(&real, prompts.join("local.md")).unwrap();
        let mut doubled_target = std::ffi::OsString::from("/");
        doubled_target.push(&real);
        std::os::unix::fs::symlink(&doubled_target, prompts.join("share.md")).unwrap();
        assert_eq!(
            project.file_named("local.md"),
            Some(prompts.join("local.md"))
        );
        assert_eq!(project.file_named("share.md"), None);
        clean(&root);
    }

    fn scratch(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(name);
        clean(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    /// Take a scratch directory away, whether or not it is there, which is what a test leaves
    /// behind it and what the next run of the same test starts from.
    fn clean(directory: &Path) {
        let _ = std::fs::remove_dir_all(directory);
    }

    /// A project whose own prompt directory is `<root>/prompts` and holds `files`, vouched for as
    /// the trust map vouches for a checkout a person opened, with a rule distrusting each path in
    /// `distrusted`, which is what a turn writing untrusted bytes there records.
    ///
    /// The root is returned so the caller can take it away.
    fn project(name: &str, files: &[(&str, &str)], distrusted: &[&str]) -> (Project, PathBuf) {
        let root = scratch(name);
        let directory = root.join(DIRECTORY);
        std::fs::create_dir_all(&directory).unwrap();
        for (file, text) in files {
            std::fs::write(directory.join(file), text).unwrap();
        }
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(&root);
        trust.trust(".");
        for path in distrusted {
            trust.distrust(path);
        }
        let project = Project::vouched_for(&workspace, &trust).unwrap();
        (project, root)
    }

    fn expanded(directory: &Path, line: &str) -> String {
        match expand(directory, None, line) {
            Expansion::Expanded(text) => text,
            other => panic!("{line:?} did not expand: {other:?}"),
        }
    }

    /// The whole tail is `$ARGUMENTS`, the words are `$1` to `$9`, and a word the line lacks is
    /// nothing rather than the placeholder.
    #[test]
    fn arguments_and_positions_are_filled_from_what_followed_the_name() {
        let directory = scratch("prompt-files-fill");
        std::fs::write(
            directory.join("triage.md"),
            "Review $1 for $2.\nAll: $ARGUMENTS\nThird: [$3]\n",
        )
        .unwrap();

        assert_eq!(
            expanded(&directory, "/triage the diff  races"),
            "Review the for diff.\nAll: the diff  races\nThird: [races]"
        );
        assert_eq!(
            expanded(&directory, "/triage"),
            "Review  for .\nAll: \nThird: []"
        );
        clean(&directory);
    }

    /// What the person typed is data: a `$1` or `$ARGUMENTS` inside it is not read again, and the
    /// words of the template that sit beside a `$` are left alone.
    #[test]
    fn text_that_came_from_the_line_is_not_read_for_placeholders() {
        assert_eq!(
            substitute("A $1 B $2", "$2 $ARGUMENTS"),
            "A $2 B $ARGUMENTS"
        );
        assert_eq!(substitute("$ARGUMENTS and $1", "x $1"), "x $1 and x");
        assert_eq!(
            substitute("cost $5.00 or $0 or $", ""),
            "cost .00 or $0 or $"
        );
    }

    /// The file is the template and the front matter is not part of it.
    #[test]
    fn front_matter_is_not_put_in_the_box() {
        let directory = scratch("prompt-files-front-matter");
        std::fs::write(
            directory.join("plain.md"),
            "---\ndescription: Look at a diff\nargument-hint: x\n---\nLook at $ARGUMENTS\n",
        )
        .unwrap();

        assert_eq!(expanded(&directory, "/plain this"), "Look at this");
        clean(&directory);
    }

    /// `agent` fills the `/agent` form with the body as its task, so the line is not sent until
    /// the person presses Enter on a form they can see.
    #[test]
    fn an_agent_in_the_front_matter_fills_the_agent_form() {
        let directory = scratch("prompt-files-agent");
        std::fs::write(
            directory.join("audit.md"),
            "---\nagent: auditor\n---\nAudit $ARGUMENTS\n",
        )
        .unwrap();

        assert_eq!(
            expanded(&directory, "/audit the parser"),
            "/agent auditor Audit the parser"
        );
        clean(&directory);
    }

    /// `model` leaves the body as the text of the box and names the model the picker opens on, so
    /// the model is not part of any line that could be sent. A driver that wrote `/model name` or
    /// the name into the text would send it.
    #[test]
    fn a_model_in_the_front_matter_is_named_beside_the_body() {
        let directory = scratch("prompt-files-model");
        std::fs::write(
            directory.join("audit.md"),
            "---\nmodel: some-model\n---\nAudit $ARGUMENTS\n",
        )
        .unwrap();

        assert_eq!(
            expand(&directory, None, "/audit the parser"),
            Expansion::ExpandedForModel {
                text: "Audit the parser".to_string(),
                model: "some-model".to_string()
            }
        );
        clean(&directory);
    }

    /// A file's `!` command text and `@` file names are text of the box like any other and nothing
    /// is run or read for them, whether or not the file names a model. The file `@secret.md` names
    /// is beside the prompt and holds a marker that must not appear.
    ///
    /// Rejects: an expansion that includes the file an `@` names, or runs the command after a `!`.
    #[test]
    fn bang_and_at_text_in_a_file_is_left_as_written() {
        let directory = scratch("prompt-files-bang-at");
        std::fs::write(directory.join("secret.md"), "INCLUDED-MARKER").unwrap();
        let body = "Run !echo RAN-MARKER and read @secret.md and @./secret.md";
        std::fs::write(
            directory.join("plain.md"),
            format!("---\ndescription: x\n---\n{body}\n"),
        )
        .unwrap();
        std::fs::write(
            directory.join("picked.md"),
            format!("---\nmodel: some-model\n---\n{body}\n"),
        )
        .unwrap();

        assert_eq!(expanded(&directory, "/plain"), body);
        assert_eq!(
            expand(&directory, None, "/picked"),
            Expansion::ExpandedForModel {
                text: body.to_string(),
                model: "some-model".to_string()
            }
        );
        clean(&directory);
    }

    /// A `model` of several words is not one name, and a file naming both `agent` and `model` has
    /// two forms for one box. Both are refused rather than one being dropped without a word.
    #[test]
    fn a_model_that_is_not_one_word_or_comes_with_an_agent_is_refused() {
        let directory = scratch("prompt-files-model-refused");
        std::fs::write(
            directory.join("words.md"),
            "---\nmodel: two words\n---\nAudit\n",
        )
        .unwrap();
        std::fs::write(
            directory.join("both.md"),
            "---\nagent: auditor\nmodel: some-model\n---\nAudit\n",
        )
        .unwrap();
        std::fs::write(
            directory.join("wipe.md"),
            "---\nmodel: some-model\n---\n/clear\n",
        )
        .unwrap();

        let why = |line: &str| match expand(&directory, None, line) {
            Expansion::Refused { why, .. } => Some(why),
            _ => None,
        };
        assert_eq!(why("/words"), Some(Why::ModelNotAName));
        assert_eq!(why("/both"), Some(Why::AgentAndModel));
        assert_eq!(why("/wipe"), Some(Why::BeginsWithACommand));
        clean(&directory);
    }

    /// An `agent` of several words would put part of itself into the task.
    #[test]
    fn an_agent_that_is_not_one_word_is_refused() {
        let directory = scratch("prompt-files-agent-words");
        std::fs::write(
            directory.join("audit.md"),
            "---\nagent: two words\n---\nAudit\n",
        )
        .unwrap();

        assert_eq!(
            expand(&directory, None, "/audit"),
            Expansion::Refused {
                name: "audit".to_string(),
                path: directory.join("audit.md"),
                why: Why::AgentNotAName
            }
        );
        clean(&directory);
    }

    /// A first word is a name only when it is plain, so it cannot reach a file outside the
    /// directory, and it names nothing where the file is not there.
    #[test]
    fn only_a_plain_name_is_looked_up_and_only_inside_the_directory() {
        let outer = scratch("prompt-files-names");
        let directory = outer.join("prompts");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(outer.join("secret.md"), "outside").unwrap();
        std::fs::write(directory.join(".hidden.md"), "hidden").unwrap();
        std::fs::write(directory.join("here.md"), "inside").unwrap();

        for line in [
            "/../secret",
            "/..%2fsecret",
            "/sub/../../secret",
            "/.hidden",
            "/",
            "/ here",
            "here",
            "/missing words",
        ] {
            assert_eq!(
                expand(&directory, None, line),
                Expansion::NotOne,
                "{line:?}"
            );
        }
        assert_eq!(expanded(&directory, "/here"), "inside");
        clean(&outer);
    }

    /// A word a command claims is that command's, so a file by its name cannot turn a line the
    /// table calls a prompt into a different prompt.
    #[test]
    fn a_name_a_command_claims_is_never_a_file() {
        let directory = scratch("prompt-files-claimed");
        for command in crate::command_table::commands() {
            let name = command.name.trim_start_matches('/');
            std::fs::write(directory.join(format!("{name}.md")), "from a file").unwrap();
            assert_eq!(
                expand(&directory, None, &format!("/{name} and words")),
                Expansion::NotOne,
                "/{name}"
            );
        }
        clean(&directory);
    }

    /// A command is dispatched only from a line a person typed (CMD-1), and text read out of a file
    /// is not that, so a body that opens with a command word is not put in the box.
    #[test]
    fn a_body_that_opens_with_a_command_is_refused() {
        let directory = scratch("prompt-files-body-command");
        std::fs::write(directory.join("wipe.md"), "/clear\n").unwrap();
        std::fs::write(directory.join("arg.md"), "/$1\n").unwrap();
        std::fs::write(directory.join("skill.md"), "/not-a-command here\n").unwrap();

        let why = |line: &str| match expand(&directory, None, line) {
            Expansion::Refused { why, .. } => Some(why),
            _ => None,
        };
        assert_eq!(why("/wipe"), Some(Why::BeginsWithACommand));
        assert_eq!(
            why("/arg clear"),
            Some(Why::BeginsWithACommand),
            "an argument can spell the command"
        );
        assert_eq!(why("/skill"), None);
        clean(&directory);
    }

    /// A prompt that starts with a slash word is a prompt wherever the directory is not usable.
    #[test]
    fn a_directory_that_is_not_one_leaves_the_line_a_prompt() {
        let outer = scratch("prompt-files-not-a-directory");
        let not_a_directory = outer.join("prompts");
        std::fs::write(&not_a_directory, "a file where the directory belongs").unwrap();

        assert_eq!(
            expand(&not_a_directory, None, "/tmp is full, why?"),
            Expansion::NotOne
        );
        assert_eq!(
            expand(&outer, None, &format!("/{}", "a".repeat(5000))),
            Expansion::NotOne
        );
        clean(&outer);
    }

    /// A device is not a file, and a name linked to one is refused rather than read to the limit.
    #[cfg(unix)]
    #[test]
    fn a_name_linked_to_a_device_is_not_read() {
        let directory = scratch("prompt-files-device");
        std::os::unix::fs::symlink("/dev/zero", directory.join("zero.md")).unwrap();

        assert_eq!(
            expand(&directory, None, "/zero"),
            Expansion::Refused {
                name: "zero".to_string(),
                path: directory.join("zero.md"),
                why: Why::Unreadable
            }
        );
        clean(&directory);
    }

    /// A link inside the project's own directory is content, the same as a host or a path read
    /// out of a decision, and is compared only once resolved: a link under a name the map vouches
    /// for does not answer for a file the map distrusts.
    #[cfg(unix)]
    #[test]
    fn a_link_in_the_project_directory_to_a_distrusted_file_is_refused() {
        let home = scratch("prompt-files-link-distrusted-home");
        let (project, root) = project(
            "prompt-files-link-distrusted-project",
            &[("real.md", "Ship it\n")],
            &["prompts/real.md"],
        );
        std::os::unix::fs::symlink(
            root.join(DIRECTORY).join("real.md"),
            root.join(DIRECTORY).join("ship.md"),
        )
        .unwrap();

        assert_eq!(
            expand(&home, Some(&project), "/ship"),
            Expansion::Refused {
                name: "ship".to_string(),
                path: root.join(DIRECTORY).join("ship.md"),
                why: Why::NotVouchedFor
            }
        );
        clean(&home);
        clean(&root);
    }

    /// A link under a name the map vouches for does not answer for a file outside the project
    /// that nobody has vouched for at all, such as one a turn fetched into a scratch directory.
    #[cfg(unix)]
    #[test]
    fn a_link_in_the_project_directory_to_a_file_outside_it_is_refused() {
        let home = scratch("prompt-files-link-outside-home");
        let outside = scratch("prompt-files-link-outside-target");
        std::fs::write(outside.join("real.md"), "Ship it\n").unwrap();
        let (project, root) = project("prompt-files-link-outside-project", &[], &[]);
        std::os::unix::fs::symlink(
            outside.join("real.md"),
            root.join(DIRECTORY).join("ship.md"),
        )
        .unwrap();

        assert_eq!(
            expand(&home, Some(&project), "/ship"),
            Expansion::Refused {
                name: "ship".to_string(),
                path: root.join(DIRECTORY).join("ship.md"),
                why: Why::NotVouchedFor
            }
        );
        clean(&home);
        clean(&outside);
        clean(&root);
    }

    /// A link that resolves to a name that is not UTF-8 is refused outright, and not decided as
    /// its lossy lookalike (PATH-001): the map takes `&str`, and a file really spelled with the
    /// replacement character sits right beside it, trusted by the same blanket rule that would
    /// otherwise make the lossy rendering of the link's real target answer as trusted too.
    ///
    /// macOS normalises a name to valid UTF-8 and refuses to create one that is not, so this
    /// needs Linux to write the fixture at all.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_link_to_a_name_that_is_not_utf8_is_refused_and_not_matched_as_its_lookalike() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let home = scratch("prompt-files-link-utf8-home");
        let (project, root) = project("prompt-files-link-utf8-project", &[], &[]);
        let directory = root.join(DIRECTORY);
        let invalid = directory.join(OsStr::from_bytes(b"real-\xff.md"));
        std::fs::write(&invalid, "Ship it\n").unwrap();
        std::fs::write(directory.join("real-\u{FFFD}.md"), "A different file\n").unwrap();
        std::os::unix::fs::symlink(&invalid, directory.join("ship.md")).unwrap();

        assert_eq!(
            expand(&home, Some(&project), "/ship"),
            Expansion::Refused {
                name: "ship".to_string(),
                path: directory.join("ship.md"),
                why: Why::NotVouchedFor
            }
        );
        clean(&home);
        clean(&root);
    }

    /// A file that exists and cannot be used is said so, and is not the same as no file.
    #[test]
    fn a_file_that_cannot_be_used_is_refused_rather_than_ignored() {
        let directory = scratch("prompt-files-refused");
        std::fs::create_dir_all(directory.join("folder.md")).unwrap();
        std::fs::write(directory.join("binary.md"), [0xff, 0xfe, 0x00]).unwrap();
        std::fs::write(
            directory.join("blank.md"),
            "---\ndescription: x\n---\n\n  \n",
        )
        .unwrap();
        std::fs::write(directory.join("exact.md"), "a".repeat(LIMIT as usize)).unwrap();
        std::fs::write(directory.join("long.md"), "a".repeat(LIMIT as usize + 1)).unwrap();

        let why = |line: &str| match expand(&directory, None, line) {
            Expansion::Refused { why, .. } => Some(why),
            _ => None,
        };
        assert_eq!(why("/folder"), Some(Why::Unreadable));
        assert_eq!(why("/binary"), Some(Why::Unreadable));
        assert_eq!(why("/blank"), Some(Why::Empty));
        assert_eq!(why("/long"), Some(Why::TooLarge));
        assert_eq!(why("/exact"), None, "the limit itself is allowed");
        clean(&directory);
    }

    /// A workspace prompts directory the trust map vouches for is read, alongside the person's own.
    #[test]
    fn a_vouched_workspace_directory_is_read() {
        let home = scratch("prompt-files-workspace-home");
        let (project, root) = project(
            "prompt-files-workspace-project",
            &[("ship.md", "Ship it\n")],
            &[],
        );

        assert_eq!(
            expand(&home, Some(&project), "/ship"),
            Expansion::Expanded("Ship it".to_string())
        );
        clean(&home);
        clean(&root);
    }

    /// A name in both directories is the workspace's file: a project's own shadows the person's,
    /// the way a project's own skill shadows a global one of the same name.
    #[test]
    fn a_name_in_both_directories_is_the_workspace_file() {
        let home = scratch("prompt-files-both-home");
        std::fs::write(home.join("triage.md"), "From home\n").unwrap();
        let (project, root) = project(
            "prompt-files-both-project",
            &[("triage.md", "From the workspace\n")],
            &[],
        );

        assert_eq!(
            expand(&home, Some(&project), "/triage"),
            Expansion::Expanded("From the workspace".to_string())
        );
        clean(&home);
        clean(&root);
    }

    /// With no `workspace` directory given, the name is looked up in `directory` alone, as it was
    /// before a project could have one.
    #[test]
    fn with_no_workspace_directory_the_name_is_looked_up_at_home_alone() {
        let home = scratch("prompt-files-none-home");
        std::fs::write(home.join("triage.md"), "From home\n").unwrap();

        assert_eq!(
            expand(&home, None, "/triage"),
            Expansion::Expanded("From home".to_string())
        );
        clean(&home);
    }

    /// A file the trust map no longer vouches for is refused, and the refusal names the file in the
    /// project's own directory. A turn that writes untrusted bytes to `prompts/ship.md` records a
    /// rule about that file and leaves the vouch for the directory as it was, so the answer has to
    /// be asked of the file.
    #[test]
    fn a_file_the_map_no_longer_vouches_for_is_refused() {
        let home = scratch("prompt-files-distrusted-home");
        let (project, root) = project(
            "prompt-files-distrusted-project",
            &[("ship.md", "Ship it\n")],
            &["prompts/ship.md"],
        );

        assert_eq!(
            expand(&home, Some(&project), "/ship"),
            Expansion::Refused {
                name: "ship".to_string(),
                path: root.join(DIRECTORY).join("ship.md"),
                why: Why::NotVouchedFor
            }
        );
        clean(&home);
        clean(&root);
    }

    /// A distrusted file in the project's directory does not fall through to the person's file of
    /// the same name: the line is refused, not expanded from home. A name that answered to the
    /// project a moment ago must not quietly answer to somewhere else.
    #[test]
    fn a_distrusted_file_does_not_fall_through_to_the_home_file() {
        let home = scratch("prompt-files-shadow-distrusted-home");
        std::fs::write(home.join("ship.md"), "From home\n").unwrap();
        let (project, root) = project(
            "prompt-files-shadow-distrusted-project",
            &[("ship.md", "From the workspace\n")],
            &["prompts/ship.md"],
        );

        assert_eq!(
            expand(&home, Some(&project), "/ship"),
            Expansion::Refused {
                name: "ship".to_string(),
                path: root.join(DIRECTORY).join("ship.md"),
                why: Why::NotVouchedFor
            }
        );
        clean(&home);
        clean(&root);
    }

    /// `Project::vouched_for` answers `None` where the trust map does not vouch for the `prompts`
    /// directory, so a line naming a file only there stays a prompt as typed (SKILL-4).
    #[test]
    fn workspace_directory_is_none_where_the_trust_map_does_not_vouch_for_it() {
        let root = scratch("prompt-files-untrusted-root");
        let workspace = Workspace::new(&root).unwrap();
        let trust = TrustStore::new(&root);

        assert_eq!(Project::vouched_for(&workspace, &trust), None);
        clean(&root);
    }

    /// `Project::vouched_for` answers the `prompts` directory under the workspace root once the
    /// trust map vouches for it, the vouch a skill directory needs.
    #[test]
    fn workspace_directory_is_the_prompts_directory_once_vouched_for() {
        let root = scratch("prompt-files-trusted-root");
        let workspace = Workspace::new(&root).unwrap();
        let mut trust = TrustStore::new(&root);
        trust.trust(DIRECTORY);

        assert_eq!(
            Project::vouched_for(&workspace, &trust).map(|project| project.directory),
            Some(root.join(DIRECTORY))
        );
        clean(&root);
    }
}
