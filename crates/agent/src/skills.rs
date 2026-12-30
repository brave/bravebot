//! Skills: instructions the user keeps for a kind of task.
//!
//! A skill is one `SKILL.md` in a directory of its own, opening with frontmatter that names it
//! and says when it applies:
//!
//! ```text
//! ---
//! name: commit-style
//! description: How commit messages are written here. Use before writing one.
//! ---
//!
//! the body
//! ```
//!
//! Only a built-in's name and description reach the planner up front; the rest are found with
//! `search_skills` rather than listed, so a directory of many skills does not fill a context
//! that has room for the task instead. The body of any skill, however it was found, is read when
//! the planner asks for it by name.
//!
//! A file may also name the model its rounds are asked of and the effort they carry. Neither is
//! required, and neither is a reason to drop a skill: a value that cannot be used is reported and
//! the skill loads on whatever the session was already running.
//!
//! # What this module may and may not read
//!
//! Everything here parses **trusted** text. A caller reaches this only after
//! `Policy::read_trusted_content` has handed the bytes over, which it does for a file in the
//! user's own directory and refuses for anything else. That refusal is the whole design: a
//! skill's name and description go into the system prompt verbatim, so a skill nobody vouched
//! for is dropped entirely rather than quarantined. A reference in place of a name would be no
//! use to anyone, and a name from a file an attacker wrote would be untrusted content in the
//! planner's context.

use crate::shared_skills;
use crate::workspace::Workspace;
use crate::workspace::leads_to_a_network_path;
use bravebot_aichat::protocol::Effort;
use bravebot_core::capability::Capability;
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_i18n::t;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

/// What a `SKILL.md` declares about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frontmatter {
    /// What the planner calls the skill when it asks for the body.
    pub name: String,
    /// When to use it. This is what the planner decides from, so it says when rather than what.
    pub description: String,
    /// What follows the name when the skill is invoked, for an interface to show. `argument-hint`
    /// in the file, and absent when the file has none. Never advertised to the planner.
    pub argument_hint: Option<String>,
    /// The model its rounds are asked of, as the file wrote it, or nothing where it named none.
    ///
    /// Left as written rather than resolved here, the way a delegate definition's is: resolving an
    /// alias is configuration's business, and this module is given no configuration.
    pub model: Option<String>,
    /// The effort word its rounds carry, as the file wrote it, or nothing where it named none.
    ///
    /// The word rather than the level, so a word naming no level can be said back to whoever wrote
    /// it. [`runs_as`] is what turns one into a level.
    pub effort: Option<String>,
    /// What `disable-model-invocation` said, as the file wrote it, or nothing where it said none.
    ///
    /// The word rather than a flag, so a value that is neither `true` nor `false` can be said back
    /// to whoever wrote it. [`keeps_from_the_planner`] is what turns one into an answer.
    pub disable_model_invocation: Option<String>,
    /// Every key this does not read, in the order a sorted block declares them.
    ///
    /// Carried out rather than dropped: a key nothing reads is a line whose author believes it is
    /// in force, and the report `doctor` makes of these is the whole of what tells them otherwise.
    pub unread: Vec<String>,
}

/// Every key [`parse_frontmatter`] reads. Anything else is carried out on [`Frontmatter::unread`].
const READ: [&str; 6] = [
    "name",
    "description",
    "argument-hint",
    "model",
    "effort",
    "disable-model-invocation",
];

/// How a skill asks the rounds that follow it to run.
///
/// Both halves optional, and absence in either leaves the session's own choice in force. Kept
/// together because a skill naming one usually names the other, and because what they have in
/// common is that neither is a reason to drop a skill: an unusable value is reported and the skill
/// still loads, where a missing name or description makes it unchoosable.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunsAs {
    /// The model its rounds are asked of, as the file wrote it. Resolved where it is used.
    pub model: Option<String>,
    /// The effort level its rounds carry.
    pub effort: Option<Effort>,
}

impl RunsAs {
    /// Whether this asks for anything at all, which is what decides whether there is a switch.
    pub fn names_anything(&self) -> bool {
        self.model.is_some() || self.effort.is_some()
    }
}

/// The line that opens and closes a frontmatter block.
const MARKER: &str = "---";

/// Read the frontmatter at the top of a `SKILL.md`, if it has one.
///
/// Hand-written rather than a YAML dependency, per the conventions: this recognises `key: value`
/// on a line, and a value continued on the lines indented beneath it, and nothing else. There is
/// no parser to surprise us and nothing to backtrack. A key this does not read stops nothing: the
/// skill loads, which leaves room for a file written for another agent to work here too, and the
/// key is carried out on `unread` so a report can name it rather than leaving it a silent no-op.
///
/// `None` means "not a skill", and every caller drops the file on that answer. A half-declared
/// skill is included in that: a name with no description is one the planner cannot choose
/// between, and advertising it would be worse than leaving it out. Neither `model` nor `effort`
/// is in that: a skill with neither is choosable, so a value that cannot be used is reported and
/// the skill still loads.
pub fn parse_frontmatter(text: &str) -> Option<Frontmatter> {
    let declared = declarations(text)?;
    let name = declared.get("name").filter(|n| !n.is_empty())?;
    let description = declared.get("description").filter(|d| !d.is_empty())?;
    Some(Frontmatter {
        name: name.clone(),
        description: description.clone(),
        argument_hint: declared
            .get("argument-hint")
            .filter(|hint| !hint.is_empty())
            .cloned(),
        // `inherit` is how other agents' definitions name no model, so one ported from them keeps
        // meaning that rather than sending the word as a model name. The same rule a delegate
        // definition reads a model by, for the same reason.
        model: declared_word(&declared, "model")
            .filter(|model| !model.eq_ignore_ascii_case("inherit")),
        effort: declared_word(&declared, "effort"),
        disable_model_invocation: declared_word(&declared, "disable-model-invocation"),
        unread: declared
            .keys()
            .filter(|key| !READ.contains(&key.as_str()))
            .cloned()
            .collect(),
    })
}

/// One declared value with the whitespace off, or nothing where the key named nothing.
///
/// A blank value is absence rather than a choice of the empty string: `model:` with nothing after
/// it is a line somebody started and did not finish, and sending the empty string as a model name
/// would be answered by whatever the service substitutes.
fn declared_word(
    declared: &std::collections::BTreeMap<String, String>,
    key: &str,
) -> Option<String> {
    declared
        .get(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// What a skill asks its rounds to run as, and a notice for anything it asked for that cannot be.
///
/// The effort word is settled here because a level is one of five this program enumerates, and a
/// word naming none of them is a fact about the file that nothing downstream could recover: an
/// unrecognised word must not become a request field. The model is left as written, because whether
/// a name resolves is a question about this machine's configuration and this module has none.
///
/// A skill still loads either way. The notice names the file and the word it wrote, both of which
/// are safe to print: this is reached only for a source somebody vouched for.
fn runs_as(front: &Frontmatter, origin: &str, notices: &mut Vec<Notice>) -> RunsAs {
    let effort = match front.effort.as_deref() {
        None => None,
        Some(word) => match Effort::named(word) {
            Some(level) => Some(level),
            None => {
                notices.push(Notice::new(t!(
                    skill_effort_not_a_level,
                    skill = origin,
                    effort = word,
                    levels = Effort::ALL.map(Effort::as_str).join(", ")
                )));
                None
            }
        },
    };
    RunsAs {
        model: front.model.clone(),
        effort,
    }
}

/// Whether a skill is left out of what the planner is told and loads only when the person names it.
///
/// `disable-model-invocation: true` says so and `false` says it is not, in any case, quoted or not,
/// with a trailing `# comment` ignored as a YAML file would ignore it and a value that is only a
/// comment read as blank. A word that is neither is read as `true` and said back. The key exists to
/// keep a skill with side effects from being chosen by a model, so a misspelt value that left the
/// skill advertised would expose the skill the key was written to protect, and the person can still
/// name it. The notice names the file and the word it wrote, which are safe to print for the reason
/// [`runs_as`]'s are.
fn keeps_from_the_planner(front: &Frontmatter, origin: &str, notices: &mut Vec<Notice>) -> bool {
    let Some(written) = front.disable_model_invocation.as_deref() else {
        return false;
    };
    // A comment is a `#` that opens the value or follows whitespace, so a `#` inside a word is left
    // alone.
    let comment = written
        .char_indices()
        .find(|&(at, c)| c == '#' && (at == 0 || written[..at].ends_with(char::is_whitespace)));
    let value = comment.map_or(written, |(at, _)| &written[..at]).trim();
    if value.is_empty() {
        return false;
    }
    match unquoted(value) {
        word if word.eq_ignore_ascii_case("true") => true,
        word if word.eq_ignore_ascii_case("false") => false,
        _ => {
            notices.push(Notice::new(t!(
                skill_person_only_not_a_boolean,
                skill = origin,
                value = written
            )));
            true
        }
    }
}

/// Every `key: value` a frontmatter block declares, wrapped values joined.
///
/// The one dialect, so a delegate definition is read the way a skill is and a file written for
/// another agent parses the same either way. Keys nothing here looks for are returned rather than
/// dropped, and callers ignore what they do not want: a strict schema would refuse a file written
/// for a second agent, and being one directory two agents can read is the point.
///
/// `None` means "not frontmatter", and every caller drops the file on that answer.
pub fn declarations(text: &str) -> Option<std::collections::BTreeMap<String, String>> {
    // An unterminated block is not frontmatter that happens to run long: it is a file whose whole
    // contents would otherwise be read as declarations.
    let Block::Lines(block) = frontmatter_lines(text) else {
        return None;
    };

    let mut declared = std::collections::BTreeMap::new();

    let mut at = 0;
    while at < block.len() {
        let line = block[at];
        at += 1;

        // Taken whether or not this line declares anything we want. A continuation belongs to
        // the key above it however that key is spelled, and leaving one unconsumed is how a
        // wrapped sentence holding a colon becomes a key of its own.
        let end = continuation_end(&block, at);
        let wrapped = block[at..end].to_vec();
        at = end;

        let Some((key, first)) = line.split_once(':') else {
            continue;
        };
        // Last wins, as the pair of `let`s this replaced did. A file declaring a key twice is
        // malformed YAML rather than a shape to support, and reading the second is what every
        // caller here did before there was a map.
        declared.insert(key.trim().to_string(), value_of(first, &wrapped));
    }

    Some(declared)
}

/// What the top of a file holds between its two markers.
pub(crate) enum Block<'a> {
    /// The first line is not a marker, so the file has no frontmatter.
    Absent,
    /// The first line is a marker and no later line closes the block.
    Unclosed,
    /// The lines between the two markers.
    Lines(Vec<&'a str>),
}

/// The lines of the frontmatter block at the top of `text`, which is the one reading of where a
/// block starts and stops that every file with frontmatter shares.
pub(crate) fn frontmatter_lines(text: &str) -> Block<'_> {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some(MARKER) {
        return Block::Absent;
    }

    let mut block = Vec::new();
    for line in lines {
        if line.trim_end() == MARKER {
            return Block::Lines(block);
        }
        block.push(line);
    }
    Block::Unclosed
}

/// How many columns a line is indented by, which is what says whether it continues the one above.
pub(crate) fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The index one past the lines of `block` that continue the key on `block[at - 1]`.
///
/// A line continues the key above it when it is blank or indented deeper than the key's own line.
/// `declarations` and the definition rewriters in `agents` all read a key's lines by this one rule.
/// It looks only at whether a line is blank and how far it is indented, so it is the same for
/// lines that keep their line ending and lines that do not.
pub(crate) fn continuation_end(block: &[&str], at: usize) -> usize {
    let opened_at = indent_of(block[at - 1]);
    let mut end = at;
    while let Some(next) = block.get(end) {
        if !next.trim().is_empty() && indent_of(next) <= opened_at {
            break;
        }
        end += 1;
    }
    end
}

/// One value, from what followed the colon and the lines indented under it.
///
/// A description is a sentence long enough that people wrap it, and every way of wrapping one
/// ends up here: a folded or literal block introduced by `>` or `|`, a quoted scalar carried over
/// several lines, or plain text simply continued. Folded because that is what wrapping means:
/// the line breaks were the file's, not the sentence's, so they become spaces. A literal block
/// asked for its newlines and keeps them.
fn value_of(first: &str, wrapped: &[&str]) -> String {
    let first = first.trim();
    let (joiner, first) = match first {
        "|" | "|-" | "|+" => ("\n", ""),
        ">" | ">-" | ">+" => (" ", ""),
        _ => (" ", first),
    };

    let mut parts = Vec::new();
    if !first.is_empty() {
        parts.push(first);
    }
    if joiner == "\n" {
        // A blank line inside a literal block is one of the newlines it asked for. Those before
        // the first line and after the last belong to the file's layout and are dropped.
        let lines: Vec<&str> = wrapped.iter().map(|l| l.trim()).collect();
        let from = lines
            .iter()
            .position(|l| !l.is_empty())
            .unwrap_or(lines.len());
        let to = lines
            .iter()
            .rposition(|l| !l.is_empty())
            .map_or(from, |at| at + 1);
        parts.extend(&lines[from..to]);
    } else {
        parts.extend(wrapped.iter().map(|l| l.trim()).filter(|l| !l.is_empty()));
    }

    unquoted(&parts.join(joiner))
}

/// A quoted scalar without its quotes, and anything else unchanged.
///
/// The quotes are YAML's, put there so a value may open with a character that would otherwise
/// mean something. They are not part of what the planner is choosing from, and leaving them in
/// puts a stray apostrophe at each end of every description on the screen.
pub(crate) fn unquoted(value: &str) -> String {
    let opens = value.chars().next();
    let closes = value.chars().last();
    match (opens, closes) {
        (Some('\''), Some('\'')) if value.len() >= 2 => {
            value[1..value.len() - 1].replace("''", "'")
        }
        (Some('"'), Some('"')) if value.len() >= 2 => {
            value[1..value.len() - 1].replace("\\\"", "\"")
        }
        _ => value.to_string(),
    }
}

/// Everything after the frontmatter block, which is what the planner is given when it asks.
///
/// The frontmatter itself is left out because the planner has already been told the name and the
/// description; sending them again spends context on what it used to make the call.
pub fn body_after_frontmatter(text: &str) -> &str {
    let mut offset = 0;
    let mut lines = text.split_inclusive('\n');

    let Some(first) = lines.next() else {
        return "";
    };
    if first.trim_end() != MARKER {
        return text;
    }
    offset += first.len();

    for line in lines {
        offset += line.len();
        if line.trim_end() == MARKER {
            return text[offset..].trim_start_matches('\n');
        }
    }
    // No closing marker, so there was no frontmatter to strip.
    text
}

/// A skill the planner may ask for.
///
/// Deliberately not comparable: it holds a `Labelled`, which has no `PartialEq` precisely so
/// that content cannot be decided from by comparing it.
#[derive(Debug, Clone)]
pub struct Skill {
    /// What the planner names to load it.
    pub name: String,
    /// When to use it, which is what the planner decides from.
    pub description: String,
    /// What follows the name when it is invoked, for an interface to draw after the name. Not
    /// part of what the planner is advertised.
    pub argument_hint: Option<String>,
    /// Where it came from, for the audit trail and for what the user is told.
    pub origin: String,
    /// Which of the three places it came from, for an interface saying so beside its name.
    pub source: Source,
    /// The model and the effort its rounds run at, where its file named either.
    pub runs_as: RunsAs,
    /// The keys its file declared that nothing here reads, for a report a person asks for.
    pub unread: Vec<String>,
    /// Whether the planner is kept from it: neither its name nor its description is advertised, and
    /// it is loaded only for a turn whose line the person typed `/name` in (SKILL-20). An interface
    /// listing skills still draws it, saying so.
    pub person_only: bool,
    /// Where the skill's directory is named to the planner, as `load_skill` says it and a read
    /// spells it, for a skill that has one. A built-in is not a file and has none.
    pub directory: Option<String>,
    /// The regular files beneath that directory other than `SKILL.md`, by name relative to it,
    /// sorted. Found when the catalogue was resolved and never again, so the set is fixed before
    /// the turn begins (LOAD-4).
    pub files: Vec<String>,
    /// How many regular files beside `SKILL.md` the listing left out, because a deny rule or the
    /// trust map keeps them from the planner. Counted in the walk that made `files`, so a caller
    /// that reports it does not walk the directory again. Only a count: such a name is never held
    /// (SKILL-6).
    unlisted: usize,
    /// Where `directory` lands in the workspace when it is a symbolic link to another directory
    /// inside it, spelled as a read spells it. `None` where `directory` is not a link, or lands
    /// outside the workspace, or lands somewhere the trust map or a rule does not allow a name for:
    /// nothing outside the workspace is named (LOAD-4). A link whose landing is not named has no
    /// `files` either.
    pub landed: Option<String>,
    /// The directory on disk where a read may reach it once the skill is loaded, which is set only
    /// for the user's own skills: they are trusted by provenance (SKILL-3), so a read there takes
    /// its label from that and not from a map that has nothing to say about it. A project's skill
    /// is read through the trust map like any other file of the project and needs no reach.
    reach: Option<std::path::PathBuf>,
    /// The instructions themselves, still carrying the label they were read with.
    ///
    /// Kept labelled rather than as bare text so the planner is shown them through
    /// `Policy::present` like any other content. Nothing here re-labels: the value is the one
    /// the source produced, reshaped in the kernel to drop the frontmatter.
    body: Labelled<String>,
}

/// The places a skill can come from, least specific first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Written into this program.
    BuiltIn,
    /// The skills part of an installed, enabled plugin, `~/.bravebot/plugins/<name>/skills`. The
    /// least specific file source: any other source of the same name shadows it (PLUGIN-12).
    Plugin,
    /// The user's own directory, `~/.bravebot/skills`.
    Home,
    /// The project's own skill directories, which the trust map vouched for.
    Workspace,
}

impl Skill {
    /// How many files beside the skill the catalogue left out of [`Skill::files`], which are the
    /// ones a deny rule or the trust map keeps from the planner.
    pub fn unlisted(&self) -> usize {
        self.unlisted
    }

    /// The instructions, which reach the planner only when it asks for them by name.
    pub fn body(&self) -> &Labelled<String> {
        &self.body
    }

    /// The directory a read may reach beside this skill once it is loaded, for the user's own.
    pub fn reach(&self) -> Option<&Path> {
        self.reach.as_deref()
    }

    /// A skill whose body carries a label the gate holds back, which no catalogue produces: a skill
    /// file is read through `Policy::read_trusted_content`, so what it yields is trusted or is not
    /// a skill at all (SKILL-3). For a test of what a caller does when the gate shows the planner
    /// nothing of a skill it was handed.
    #[cfg(test)]
    pub(crate) fn untrusted_for_a_test(name: &str, body: &str) -> Self {
        Self {
            name: name.to_string(),
            description: "d".to_string(),
            argument_hint: None,
            origin: "SKILL.md".to_string(),
            directory: None,
            files: Vec::new(),
            unlisted: 0,
            landed: None,
            reach: None,
            source: Source::Home,
            runs_as: RunsAs::default(),
            unread: Vec::new(),
            person_only: true,
            body: Labelled::new(
                body.to_string(),
                bravebot_core::label::Label::untrusted_public(),
            ),
        }
    }
}

/// Why an `@path` import was not expanded.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ImportRefusal {
    /// Nested past the depth limit, or past the count limit for one instructions file.
    TooDeep,
    /// A file above it on the way down is already importing it.
    Cycle,
    /// Outside the project, unreadable, or not trusted.
    NotLoaded,
}

/// Something the user should be told about discovery, in words a person reads.
///
/// A skill that was skipped is worth a line: silence would read as "you have no skills" to
/// someone who just wrote one, and the reason is usually a typo in the frontmatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub message: String,
}

impl Notice {
    /// Build a notice from words the driver wrote.
    ///
    /// Public so the preamble can report a refusal of its own. The message is always the
    /// driver's own text, never content, which is what makes it safe to put on a screen.
    pub fn from_message(message: impl Into<String>) -> Self {
        Self::new(message)
    }

    /// That `origin` was left out because a `deny` rule covers it (PERM-7).
    ///
    /// Here rather than beside each source because the preamble's own words are the planner's and
    /// may not come from a catalog, and this sentence is the person's.
    pub(crate) fn denied_by_rule(origin: &str) -> Self {
        Self::new(t!(source_denied_by_rule, source = origin))
    }

    /// That an entry of the `references` block was not offered to the planner, and why (REFER-3).
    ///
    /// Here for the reason [`Notice::denied_by_rule`] is: the preamble's own words are the
    /// planner's, and this sentence is the person's.
    pub(crate) fn reference_not_used(
        alias: &str,
        problem: &crate::workspace::ReferenceProblem,
    ) -> Self {
        use crate::workspace::ReferenceProblem;
        use bravebot_config::ReferenceFault;
        Self::new(match problem {
            ReferenceProblem::Unusable(ReferenceFault::BadAlias) => {
                t!(reference_bad_alias, alias = alias)
            }
            ReferenceProblem::Unusable(ReferenceFault::RepositoryNotFetched) => {
                t!(reference_repository_not_fetched, alias = alias)
            }
            ReferenceProblem::Unusable(ReferenceFault::NoPath) => {
                t!(reference_no_path, alias = alias)
            }
            ReferenceProblem::NotOpened(problem) => {
                t!(reference_not_opened, alias = alias, problem = problem)
            }
        })
    }

    /// That some skills have a description long enough to be worth saying so (SKILL-18).
    ///
    /// A count, never a name, as [SKILL-6](SKILL-6) counts what it skips: naming one would put a
    /// name read out of a directory on a screen as though the planner had asked for it. Nothing
    /// is cut: `load_skill` and `search_skills` both return the description in full regardless.
    pub(crate) fn descriptions_are_long(n: usize) -> Self {
        if n == 1 {
            Self::new(format!(
                "1 skill has a description past {DESCRIPTION_WARN_CHARS} characters: it is not \
                 shortened, and reaches you in full"
            ))
        } else {
            Self::new(format!(
                "{n} skills have a description past {DESCRIPTION_WARN_CHARS} characters: none \
                 is shortened, and each reaches you in full"
            ))
        }
    }

    /// That an `@path` import in an instructions file was left as written, and why (INSTR-11).
    pub(crate) fn import_refused(import: &str, why: ImportRefusal) -> Self {
        Self::new(match why {
            ImportRefusal::TooDeep => t!(import_too_deep, import = import),
            ImportRefusal::Cycle => t!(import_cycle, import = import),
            ImportRefusal::NotLoaded => t!(import_not_loaded, import = import),
        })
    }

    /// That a standing instruction source is long enough to be worth saying so (INSTR-15).
    ///
    /// The file still loaded. `source` is a path from INSTR-1's fixed set and `bytes` is its
    /// length, so this names a file and a number and nothing the file holds.
    pub(crate) fn source_is_large(source: &str, bytes: usize) -> Self {
        Self::new(t!(source_is_large, source = source, bytes = bytes))
    }

    /// That the standing instructions together are long enough to be worth saying so (INSTR-15).
    ///
    /// Said once for the turn, at the source that crosses the line, since the total is one fact.
    pub(crate) fn sources_large_together(bytes: usize, limit: usize) -> Self {
        Self::new(t!(sources_large_together, bytes = bytes, limit = limit))
    }

    /// That a rule file was added to the instructions because a file the session used matches its
    /// paths (INSTR-16).
    ///
    /// Both are names, one a file in a rules directory and one a file the planner or the person
    /// typed, so both are drawn as [`crate::confirm::shown_name`] draws a name.
    pub(crate) fn rule_loaded(rule: &str, file: &str) -> Self {
        Self::new(t!(
            rule_loaded,
            rule = crate::confirm::shown_name(rule),
            file = crate::confirm::shown_name(file)
        ))
    }

    /// That `count` files in a rules directory are not rules, because their names are not text
    /// (INSTR-16). `directory` is one of the two places INSTR-1 gives.
    pub(crate) fn rule_names_not_text(directory: &str, count: usize) -> Self {
        Self::new(t!(
            rule_names_not_text,
            directory = directory,
            count = count
        ))
    }

    /// That the project's rule files were not read, because the directory is not trusted
    /// (INSTR-16). A count and no name, as [SKILL-6] has it: a name in a directory nobody vouched
    /// for is not the user's to read.
    ///
    /// [SKILL-6]: ../../../docs/specs/skills.md#SKILL-6
    pub(crate) fn rules_directory_not_trusted(count: usize) -> Self {
        Self::new(t!(rules_directory_not_trusted, count = count))
    }

    /// That a rule file was left out because its frontmatter has no closing marker, or its `paths`
    /// list no closing bracket (INSTR-16).
    pub(crate) fn rule_frontmatter_unreadable(rule: &str) -> Self {
        Self::new(t!(rule_frontmatter_unreadable, rule = rule))
    }

    /// That rule files in `~/.bravebot/rules` were not read, because the way to them goes through
    /// the workspace (INSTR-16, SKILL-3).
    pub(crate) fn home_rules_reached_through_the_workspace(count: usize) -> Self {
        Self::new(t!(home_rules_reached_through_the_workspace, count = count))
    }

    /// That `~/.bravebot/AGENTS.md` was not read, because the way to it goes through the workspace
    /// (SKILL-3).
    pub(crate) fn home_agents_file_reached_through_the_workspace() -> Self {
        Self::new(t!(home_agents_file_reached_through_the_workspace))
    }

    /// That `~/.bravebot/AGENTS.md` was not read, because the working directory is the home
    /// directory, with the cause and remedy the memory notice gives (SKILL-3).
    pub(crate) fn home_agents_file_in_working_directory() -> Self {
        Self::new(t!(home_agents_file_in_working_directory))
    }

    /// That the person's rules for the project were not read, for the same reason (RECALL-2).
    pub(crate) fn project_rules_reached_through_the_workspace() -> Self {
        Self::new(t!(project_rules_reached_through_the_workspace))
    }

    /// That the person's rules for the project exist and could not be read (RECALL-2). `reason` is
    /// the operating system's or the gate's, never anything the file holds.
    pub(crate) fn project_rules_unreadable(path: &str, reason: &str) -> Self {
        Self::new(t!(project_rules_unreadable, path = path, reason = reason))
    }

    /// The same, where the file is a link that leads to nothing (RECALL-2).
    pub(crate) fn project_rules_dangling(path: &str) -> Self {
        Self::new(t!(
            project_rules_unreadable,
            path = path,
            reason = t!(project_rules_dangling_link)
        ))
    }

    /// The same, where the trust gate refused the text rather than the disk failing (RECALL-2).
    pub(crate) fn project_rules_refused_by_policy(path: &str) -> Self {
        Self::new(t!(
            project_rules_unreadable,
            path = path,
            reason = t!(project_rules_policy_refused)
        ))
    }

    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// The skills available this turn, in the order they are offered to the planner.
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    entries: Vec<Skill>,
    /// Whether [`Catalogue::only`] narrowed this to a definition's own `skills:` line.
    ///
    /// A definition that named skills already made a short, deliberate list, which is not the
    /// crowding [SKILL-18](SKILL-18) exists for, so the whole of a curated catalogue is listed
    /// directly rather than held back to built-ins and left for `search_skills` to find.
    curated: bool,
}

impl Catalogue {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether [`Catalogue::only`] narrowed this to a definition's own `skills:` line.
    pub fn is_curated(&self) -> bool {
        self.curated
    }

    /// The names of every skill the default listing leaves out (SKILL-18): every skill but a
    /// built-in, or none at all where [`Catalogue::only`] already curated the whole list.
    ///
    /// Names only, in [SKILL-2](SKILL-2) order: a description is the cost `search_skills` exists
    /// to avoid paying up front, and a name is the only part cheap enough to give away for free.
    pub fn other_skill_names(&self) -> Vec<&str> {
        if self.curated {
            return Vec::new();
        }
        self.entries
            .iter()
            .filter(|skill| skill.source != Source::BuiltIn && !skill.person_only)
            .map(|skill| skill.name.as_str())
            .collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Skill> {
        self.entries.iter()
    }

    /// The skill by that name, or `None`.
    ///
    /// The planner selects from this set rather than naming a path, so whatever it asks for
    /// either matches something the driver enumerated or matches nothing at all. That is what
    /// keeps a proposed name from reaching the filesystem.
    pub fn get(&self, name: &str) -> Option<&Skill> {
        self.entries.iter().find(|s| s.name == name)
    }

    /// The skills of these names and no others, in the order they were found.
    ///
    /// A selection out of what was already found, so a name matching none of it adds nothing:
    /// what this can leave a planner with is a shorter list of the same skills.
    pub fn only(mut self, names: &[String]) -> Self {
        self.entries.retain(|skill| names.contains(&skill.name));
        self.curated = true;
        self
    }

    /// Every skill but the one of that name, in the order they were found.
    ///
    /// The baseline of a skill evaluation: `search_skills` no longer finds the skill and
    /// `load_skill` refuses it, because both read this catalogue. Unlike [`Catalogue::only`] it does
    /// not mark the catalogue as curated, so what is listed to the planner and what is left for
    /// `search_skills` stay as they were for every other skill. A name matching none of it removes
    /// nothing.
    pub fn without(mut self, name: &str) -> Self {
        self.entries.retain(|skill| skill.name != name);
        self
    }

    /// Add a skill, replacing one of the same name.
    ///
    /// Later wins, and discovery visits the home directory before the workspace, so a project's
    /// own skill shadows a global one. That is the same "most specific wins" the trust map uses.
    fn insert(&mut self, skill: Skill) {
        match self.entries.iter_mut().find(|s| s.name == skill.name) {
            Some(existing) => *existing = skill,
            None => self.entries.push(skill),
        }
    }

    /// The person-only skills a line the person typed names as `/name`, in the order they were found.
    ///
    /// `load_skill` refuses a person-only skill whether or not the person named it, so what this
    /// selects is supplied by the driver and never loaded by a call (SKILL-20).
    ///
    /// A word of the line is matched exactly, slash included, against the names found before the turn
    /// (LOAD-2), after the quotes, brackets and sentence punctuation around it are taken off, so
    /// `/name.`, `(/name)` and `` `/name` `` name the skill and `/Name`, `/nam`, `/names` and `name` do
    /// not. A name holding a space can never be named. What the line holds is compared with names the
    /// driver enumerated and is never read as one, so no file or tool result decides which skill is
    /// supplied: the caller passes the person's own line and nothing else
    /// ([`crate::turn::Task::typed_by_a_person`] says which lines those are).
    pub fn named_in(&self, line: &str) -> Vec<Skill> {
        let words = Self::words_of(line);
        self.entries
            .iter()
            .filter(|skill| skill.person_only)
            .filter(|skill| {
                let needle = format!("/{}", skill.name);
                words.iter().any(|word| word.contains(&needle.as_str()))
            })
            .cloned()
            .collect()
    }

    /// The person-only skills a line the person typed names by the bare name and not as `/name`, in
    /// the order they were found, so the person can be told the skill loads only as `/name`
    /// (SKILL-20).
    ///
    /// The words are split and trimmed as [`Catalogue::named_in`] splits and trims them, and a word
    /// equals the name exactly, so `Name`, a prefix and a longer name select nothing. A skill the same
    /// line names as `/name` is left out, since that line loads it. A name holding a space or a
    /// control character is left out, since nobody can type it as `/name`. What this selects loads
    /// nothing and reaches the planner by no route.
    pub fn named_bare_in(&self, line: &str) -> Vec<Skill> {
        let words = Self::words_of(line);
        self.entries
            .iter()
            .filter(|skill| skill.person_only)
            .filter(|skill| {
                !skill
                    .name
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control())
            })
            .filter(|skill| {
                let slashed = format!("/{}", skill.name);
                words.iter().any(|word| word.contains(&skill.name.as_str()))
                    && !words.iter().any(|word| word.contains(&slashed.as_str()))
            })
            .cloned()
            .collect()
    }

    /// Each word of a line once as written and once without the quotes, brackets and sentence
    /// punctuation around it, so a name that itself ends in punctuation is still named as it is
    /// spelt. The one split [`Catalogue::named_in`] and [`Catalogue::named_bare_in`] share.
    fn words_of(line: &str) -> Vec<[&str; 2]> {
        const BEFORE: &[char] = &[
            '(', '[', '{', '<', '"', '\'', '`', '\u{201c}', '\u{2018}', '\u{ab}',
        ];
        const AFTER: &[char] = &[
            ')', ']', '}', '>', '"', '\'', '`', '.', ',', ';', ':', '!', '?', '\u{201d}',
            '\u{2019}', '\u{bb}', '\u{2026}',
        ];
        line.split_whitespace()
            .map(|word| {
                [
                    word,
                    word.trim_start_matches(BEFORE).trim_end_matches(AFTER),
                ]
            })
            .collect()
    }

    /// The skills the planner may be given a name and description of, listed or found: every one
    /// but those kept from the planner. The one place that says which they are, so the lists and
    /// `search_skills` cannot disagree.
    fn offered(&self) -> impl Iterator<Item = &Skill> {
        self.entries.iter().filter(|skill| !skill.person_only)
    }

    /// Whether any skill is offered to the planner, listed or found with `search_skills`, which is
    /// what decides whether the system prompt has a section for skills at all.
    pub fn advertises_any(&self) -> bool {
        self.offered().next().is_some()
    }

    /// The lines that go in the system prompt: name and when to use it, one per skill.
    ///
    /// Never the body. By default only a built-in is listed: a skill of the user's own or the
    /// project's can number enough to fill a context that has room for the task instead, so
    /// those are found with [`Catalogue::search`] rather than listed. Past [`Catalogue::only`]
    /// narrowing this to a definition's own `skills:` line, every entry is listed, curated: a
    /// definition that named a handful of skills already made the short, deliberate list
    /// [SKILL-18](SKILL-18) exists to get to, and holding it back to built-ins would make a
    /// person wait on `search_skills` to find what their own definition already named.
    ///
    /// Never a person-only skill either, whose name and description are not the planner's to choose
    /// from.
    ///
    /// A description is never cut; [SKILL-18](SKILL-18) says what happens where one is long.
    pub fn describe_for_prompt(&self) -> String {
        let mut out = String::new();
        for skill in self
            .offered()
            .filter(|skill| self.curated || skill.source == Source::BuiltIn)
        {
            out.push_str(&prompt_line(&skill.name, &skill.description));
        }
        out
    }

    /// How many skills, of any source, have a description past [`DESCRIPTION_WARN_CHARS`]
    /// (SKILL-18).
    ///
    /// A count only: the driver compares a length, never a byte of what a description says, so
    /// it learns how many are long and not which ones.
    pub fn long_descriptions(&self) -> usize {
        self.entries
            .iter()
            .filter(|skill| skill.description.chars().count() > DESCRIPTION_WARN_CHARS)
            .count()
    }

    /// The skills whose name or description holds every word of `query`, in [SKILL-2] order.
    ///
    /// Matched case-insensitively and word by word: a query of several words asks for all of
    /// them, in whatever order they appear, which is looser than the exact name `load_skill`
    /// takes ([LOAD-2](tools/load-skill.md#LOAD-2)) and lets an approximate query still find
    /// something. A blank query matches nothing, since asking for nothing in particular is not a
    /// search.
    ///
    /// Bounded to [`SEARCH_RESULT_CAP`] so a broad query cannot return the whole catalogue in one
    /// call. The second member of the pair is how many further skills matched past the cap.
    pub fn search(&self, query: &str) -> (Vec<&Skill>, usize) {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return (Vec::new(), 0);
        }
        let matched: Vec<&Skill> = self
            .offered()
            .filter(|skill| {
                let haystack = format!("{} {}", skill.name, skill.description).to_lowercase();
                words.iter().all(|word| haystack.contains(word.as_str()))
            })
            .collect();
        let more = matched.len().saturating_sub(SEARCH_RESULT_CAP);
        (matched.into_iter().take(SEARCH_RESULT_CAP).collect(), more)
    }
}

/// One skill's line in the system prompt, or in a `search_skills` result.
pub(crate) fn prompt_line(name: &str, description: &str) -> String {
    format!("- {name}: {description}\n")
}

/// Past how many characters a description is long enough to be worth saying so, rather than
/// cutting it (SKILL-18).
///
/// A description says when to use a skill, and [SKILL-10] lets one wrap over as many lines as the
/// author writes. What is past this is the author explaining the skill rather than saying when to
/// load it, and the body is where that belongs, but a skill nobody vouched for the length of is
/// still carried in full: half an instruction a person meant to write is worse than paying for the
/// whole of it. Other agents warn in the same range: Cline at 1,024 characters for a description.
const DESCRIPTION_WARN_CHARS: usize = 1_024;

/// How many skills one `search_skills` call returns before the rest are left for a narrower
/// query (SKILL-18).
///
/// A broad query over a large directory could otherwise return the whole catalogue in one call,
/// which is the cost `search_skills` exists to avoid paying by default.
const SEARCH_RESULT_CAP: usize = 25;

/// A skill written into this program rather than found on a disk.
///
/// The name is a string literal here, which is what makes it different in kind from every other
/// skill. A name read out of a directory is content: it comes from whoever wrote the directory,
/// it may not be trusted, and it is why an untrusted skill is counted rather than named. A name
/// written here comes from this repository, cannot be added to or changed by anything a turn
/// does, and is the only kind that may also be a word the interface itself claims.
struct BuiltIn {
    name: &'static str,
    description: &'static str,
    body: &'static str,
}

/// The skills every session has, whatever is on the disk.
///
/// A description says when to load the skill, and the loop instructions apply where something else
/// is already supplying the repetition. Naming a watch request here would advertise them to a
/// session that is not a loop, where the account of a tick reads as an instruction to look once and
/// say what changed, and where the tool it offers for pacing the next tick is not in the table.
const BUILT_IN: [BuiltIn; 2] = [
    BuiltIn {
        name: "loop",
        description: "How a repeating turn works: what one tick is, what to do in it, and how to \
                      say when the next is due. Load it when this turn is a tick of a loop.",
        body: LOOP,
    },
    BuiltIn {
        name: WATCHING_SKILL,
        description: "How to answer a request about change: which technique fits a file and \
                      which a program, and what to say about the next look. Load it when asked \
                      to watch something or to say when it changes.",
        body: WATCHING,
    },
];

/// The name of the built-in skill that `run`'s description sends a request to watch something to
/// (RUN-18).
pub const WATCHING_SKILL: &str = "watching";

/// How a request to watch something is answered (RUN-18). Needed only in a turn asked to watch
/// something, and too long to send on every request, so `run`'s description names this skill and
/// the body says the rest once it is loaded.
///
/// It names no tool that arranges a later look, because which turn this is decides that and the
/// body is the same in every turn: `read_file`'s description says it for the turn it is in
/// (READ-6).
const WATCHING: &str = "\
A request to watch something, or to be told when it changes, is first a question about what is \
being watched, because a file and a program are watched by different means.

A file takes no command at all: read_file hands back a change token, and comparing the token from \
one look with the token from the next is the whole of the technique.

A program's own output is watched with run: start it with background: true and call job_output \
with wait_seconds, which is one call covering a window rather than a look per turn.

Neither reaches past this turn by itself: a background job is killed when the turn ends unless the \
account of its start says the session keeps it, and comparing a token needs a later look. So take \
the first look now. Where the later look comes from depends on the turn, and read_file's \
description says which: a turn that can arrange one arranges it itself at the end of the turn, \
rather than telling somebody to arrange it; inside a loop the next tick is the next look; and a \
turn nothing will ask again says plainly that no later look is coming.

Say which window you watched, or which looks you compared, rather than a time of day, which you \
have no clock for. Where the request is to watch something or to be told when it changes, and you \
have scheduled no further look, say that too. Any other request gets no sentence about a later \
look.
";

/// What the planner is told about the documentation skill, ending in the one condition it is for.
const HELP_DESCRIPTION: &str = "The documentation of this version of bravebot: its commands, \
                                keys, settings, modes and safety rules. Load it when the user \
                                asks a question about using bravebot itself.";

/// A skill made of text written into this program, which passes no gate and has no file.
fn built_in_skill(name: &str, description: &str, body: &str) -> Skill {
    Skill {
        name: name.to_string(),
        description: description.to_string(),
        argument_hint: None,
        // A string literal in this file, derived from nothing that arrived from anywhere. It
        // is trusted for being this program's own words, which is what the label says.
        body: Labelled::trusted(body.to_string()),
        origin: "built-in".to_string(),
        directory: None,
        files: Vec::new(),
        unlisted: 0,
        landed: None,
        reach: None,
        source: Source::BuiltIn,
        // A built-in is this program's own text, so there is no file to have named a model or
        // an effort and no key nothing reads: it runs as the session does.
        runs_as: RunsAs::default(),
        unread: Vec::new(),
        // Written into this program, so nothing in a file asked for it to be kept from anybody.
        person_only: false,
    }
}

/// What the planner is told about being inside a loop.
const LOOP: &str = "\
A loop repeats one prompt: the line the user typed when they started it. Every tick sends that \
same line again, unchanged, and nothing you do alters it. You are being asked the same question \
about a world that may have moved since the last time.

Each tick is a turn of its own in the same conversation, so what earlier ticks did is still \
there to read. Read it. A tick that repeats work the last one did has spent a request to learn \
nothing, and a tick that answers as though the question were new is the commonest way to waste \
one.

Do this tick's work, and only this tick's. A loop is not a way to ask for the whole job at once: \
if the line says to watch something, look at it as it is now and say what changed.

Keep the answer short. A tick that found nothing says so in a line rather than restating the \
situation, and somebody reading twenty of these should be able to see at a glance which one \
mattered.

There are two kinds of loop, and the turn you are in says which this is.

Where the user gave an interval, the timing is theirs. There is nothing for you to decide about \
it and no tool for it, so do not go looking for one and do not tell the user a tool is missing: \
the interval is already keeping time. Work the tick and answer.

Where they gave none, you are offered schedule_next, and the loop runs for exactly as long as \
you keep calling it with a wait. Call it once, at the end of the turn, after the work is done:

- delay_seconds from what you are actually waiting on rather than from a round number. Something \
  that takes ten minutes to change is not worth looking at in sixty seconds, and something that \
  changes hourly is not worth looking at in five minutes. The wait is held to between a second \
  and an hour, and it starts when this turn ends, so a whole turn separates two looks however \
  short you make it: asking for the floor buys you the pace of a turn, not the pace you named.
- noop true where this tick found nothing to do and changed nothing, false where something \
  happened worth keeping: an edit, a message, a finding. Runs of quiet ticks are counted and \
  shown to the user as a single line, so an honest noop is what keeps a long watch readable.
- reason in a few words, saying what you are waiting on. The user reads it.

Once there is nothing left to watch, call it with stop true instead of a delay_seconds, which \
ends the loop now. Say so in your answer rather than scheduling a tick to say it again. A turn \
that calls it with neither is woken once more after twenty minutes before the loop ends.

A turn that says no tool sets the pace is not offered schedule_next: work the tick and answer, and \
the loop ends with it.

Either kind stops when the user stops it. You never need to ask them to.
";

/// The directory holding skills, inside the user's own directory and inside a project.
const SKILLS: &str = "skills";
const WORKSPACE_SKILLS: &str = ".bravebot/skills";

/// The project directories holding skills, least specific first.
///
/// `.bravebot/skills` is read last, so a skill there shadows one of the same name under a
/// directory another agent keeps its skills in. That is the same "most specific wins" every other
/// source follows, and it leaves a project able to override one ported skill without moving the
/// rest. A project that keeps its skills for another agent offers them here without anybody
/// copying or symlinking each one, which is the same reason `CLAUDE.md` is read where `AGENTS.md`
/// is absent.
///
/// The project root only. Each name is relative to the root and holds no `..`, so there is no
/// search of parent directories and no nested skills directory, and the paths are string literals
/// in this file rather than anything read from a disk.
const WORKSPACE_SKILL_ROOTS: [&str; 3] = [".agents/skills", ".claude/skills", WORKSPACE_SKILLS];

/// The shared skill directories that are read because the person allowed them at the question
/// (INSTR-18), whether or not each still exists. Those the settings name are not among them.
pub fn shared_directories_allowed(workspace: &Workspace) -> Vec<&'static str> {
    let Some(profile) = workspace.profile_directory() else {
        return Vec::new();
    };
    shared_skills::ROOTS
        .into_iter()
        .filter(|root| {
            workspace.shared_skills().decision(profile, root) == shared_skills::Decision::Allowed
        })
        .collect()
}

/// Whether `directory`, one [`shared_directories_not_read`] gave, is unread because the person said
/// no at the question (INSTR-18), so `doctor` can say which file holds that answer.
pub fn shared_directory_declined(workspace: &Workspace, directory: &str) -> bool {
    workspace.profile_directory().is_some_and(|profile| {
        workspace.shared_skills().decision(profile, directory) == shared_skills::Decision::Declined
    })
}

/// The shared skill directories that exist in the person's home and that nothing is read from
/// (INSTR-17, INSTR-18).
///
/// Decided from a fixed set of paths, the person's own settings and their kept answers, never from
/// what a directory holds. `doctor` says so, since nothing else would tell a person who keeps
/// skills for another agent that this program found a directory and left it alone.
pub fn shared_directories_not_read(workspace: &Workspace) -> Vec<&'static str> {
    let Some(profile) = workspace.profile_directory() else {
        return Vec::new();
    };
    shared_skills::ROOTS
        .into_iter()
        .filter(|root| !workspace.shared_skills().decision(profile, root).reads())
        .filter(|root| {
            shared_skills::directory_of(profile, root).is_some_and(|directory| directory.is_dir())
        })
        .collect()
}

/// The one file that makes a directory a skill.
const SKILL_FILE: &str = "SKILL.md";

/// Find the skills available to this turn.
///
/// Sources are visited least specific first so the more specific shadows them: the user's own
/// directory, whose contents are trusted for being the user's own, and then the project's own
/// skill directories, whose contents are trusted only if the trust map says so.
///
/// A skill from a path nobody vouched for is **dropped, not quarantined**. Its name and its
/// description would go into the system prompt verbatim, so offering a reference in their place
/// would be no use to the planner, and offering the strings themselves would be untrusted
/// content in the planner's context. There is no third option, and dropping it is the one that
/// holds the rule.
pub fn discover<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    home: Option<&Path>,
) -> (Catalogue, Vec<Notice>) {
    discover_listing(policy, workspace, home, true)
}

/// [`discover`], with the files beside each skill listed only where `list_files` says so.
///
/// The listing walks every skill's directory and asks the rules and the trust map about each file in
/// it, and only `load_skill` reads the result. A caller that draws names and descriptions leaves it
/// out.
#[expect(
    clippy::too_many_lines,
    reason = "each source of skills is listed and traced here in the order they shadow one another"
)]
fn discover_listing<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    home: Option<&Path>,
    list_files: bool,
) -> (Catalogue, Vec<Notice>) {
    let mut catalogue = Catalogue::default();
    let mut notices = Vec::new();

    // First, so that a skill of the user's own with the same name shadows one of these, which is
    // the same "most specific wins" every other source follows. There is no gate to pass and
    // nothing to vouch for: this is the program's own text, not a source somebody supplied, so it
    // can neither be refused nor be missing, and there is never a notice about it.
    for built_in in BUILT_IN {
        catalogue.insert(built_in_skill(
            built_in.name,
            built_in.description,
            built_in.body,
        ));
    }
    // The documentation compiled into this program, offered the same way (SKILL-17).
    catalogue.insert(built_in_skill(
        crate::help::SKILL,
        HELP_DESCRIPTION,
        crate::help::body(),
    ));

    // The program's own skills above are not customizations and stay. Everything below is a file
    // somebody wrote.
    if bravebot_core::safe::engaged() {
        return (catalogue, notices);
    }

    let home_skills = home.map(|home| home.join(SKILLS));
    // The least specific file source, so read before every other one and shadowed by any of them
    // (PLUGIN-12). Only the skills part of an enabled plugin under the state directory, never a
    // plugin directory of the workspace (PLUGIN-5). Trusted as `~/.bravebot/skills` is, and no more.
    if let Some(home) = home {
        let mut from_plugins = Catalogue::default();
        for roots in crate::plugins::enabled_roots(home) {
            let Some(root) = roots.skills else {
                continue;
            };
            let label = format!("~/.bravebot/plugins/{}/skills", roots.plugin);
            discover_home(
                policy,
                workspace,
                &root,
                (&label, Source::Plugin),
                list_files,
                &mut from_plugins,
                &mut notices,
            );
        }
        // A name another source already has is not replaced: the built-ins are in the catalogue
        // already, and insertion replaces, so only the names still absent are taken.
        for skill in from_plugins.entries {
            if catalogue.get(&skill.name).is_none() {
                catalogue.insert(skill);
            }
        }
    }
    // Below `~/.bravebot/skills` in precedence, so read first, and only the ones the person named
    // or allowed. Not in a session without a home directory, which has nowhere for `~` to stand for.
    let mut passed: Vec<(&str, PathBuf, usize)> = Vec::new();
    if let Some(profile) = workspace.profile_directory() {
        for label in shared_skills::ROOTS {
            let Some(root) = shared_skills::directory_of(profile, label) else {
                continue;
            };
            let decision = workspace.shared_skills().decision(profile, label);
            // Traced only for a directory that is there: a line about one that is not would be in
            // every session of a person who has no other agent (INSTR-18).
            let present = root.is_dir();
            if !decision.reads() {
                if present {
                    policy.record_shared_skills(label, decision.said());
                }
                continue;
            }
            let (count, read) = discover_home(
                policy,
                workspace,
                &root,
                (label, Source::Home),
                list_files,
                &mut catalogue,
                &mut notices,
            );
            // After the read, so the line does not say a directory was read whose skills were
            // all passed over.
            if present {
                policy.record_shared_skills(
                    label,
                    match (count, read) {
                        (0, _) => decision.said(),
                        (_, 0) => "not read: reached through the working directory",
                        _ => "read in part: some skills are reached through the working directory",
                    },
                );
            }
            passed.push((label, root, count));
        }
    }
    if let Some(root) = &home_skills {
        let (count, _) = discover_home(
            policy,
            workspace,
            root,
            ("~/.bravebot/skills", Source::Home),
            list_files,
            &mut catalogue,
            &mut notices,
        );
        passed.push(("~/.bravebot/skills", root.clone(), count));
    }
    let read = discover_workspace(policy, workspace, list_files, &mut catalogue, &mut notices);
    // Not where the project's pass read the same directory, as it does in a session started in the
    // home directory: that pass has already said what it did with each of them (SKILL-6). Compared
    // by the directories alone, so no entry's name is held or compared.
    for (label, root, count) in passed {
        let read_as_the_projects =
            std::fs::canonicalize(root).is_ok_and(|root| read.contains(&root));
        if count == 0 || read_as_the_projects {
            continue;
        }
        notices.push(Notice::new(if label == "~/.bravebot/skills" {
            t!(home_skills_reached_through_the_workspace, count = count)
        } else {
            t!(
                shared_skills_reached_through_the_workspace,
                count = count,
                directory = label
            )
        }));
    }

    (catalogue, notices)
}

/// The set a turn starting now would resolve, for an interface offering the names as they are typed.
///
/// Read the way a turn reads it, through a policy holding only the read, so what the box offers is
/// what the planner would be offered: the same gate, the same trust map, the same rules, the same
/// shadowing. A skill its file keeps from the planner is in the set too and says so, since the box
/// is where a person finds the name to type (SKILL-20). An untrusted project's skills are dropped
/// here exactly as they are there, and so is a skill `permissions` denies reading, so no name the
/// turn would refuse is ever drawn.
pub fn resolved<S: Sink>(
    workspace: &Workspace,
    home: Option<&Path>,
    trust: bravebot_core::trust::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
    sink: &mut S,
) -> Catalogue {
    resolve(workspace, home, trust, permissions, sink, true)
}

/// [`resolved`] without the files beside each skill, for an interface that offers the names as they
/// are typed and never loads a skill.
///
/// Every other field is what [`resolved`] returns, so the same skills are offered. Reading the
/// files of every skill on each slash would make the list lag behind the keys.
pub fn offered<S: Sink>(
    workspace: &Workspace,
    home: Option<&Path>,
    trust: bravebot_core::trust::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
    sink: &mut S,
) -> Catalogue {
    resolve(workspace, home, trust, permissions, sink, false)
}

fn resolve<S: Sink>(
    workspace: &Workspace,
    home: Option<&Path>,
    trust: bravebot_core::trust::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
    sink: &mut S,
    list_files: bool,
) -> Catalogue {
    let Some(mut policy) = reading_policy(workspace, trust, permissions, sink) else {
        return Catalogue::default();
    };
    discover_listing(&mut policy, workspace, home, list_files).0
}

/// The policy that holds only the read, which is how a skill and the files beside it are read.
fn reading_policy<'s, S: Sink>(
    workspace: &Workspace,
    trust: bravebot_core::trust::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
    sink: &'s mut S,
) -> Option<Policy<'s, S>> {
    let mut routing = bravebot_core::policy::Routing::new();
    routing.insert_trusted("skills", WORKSPACE_SKILL_ROOTS.join(", "));
    let policy = Policy::begin(
        routing,
        bravebot_core::policy::ReleasePlan::new(),
        bravebot_core::capability::CapabilitySet::from_iter([Capability::FileRead]),
        sink,
    )
    .ok()?;
    Some(
        policy
            .with_trust(trust)
            .with_permissions(permissions)
            .with_root(workspace.root())
            .with_backslash_separates(crate::workspace::BACKSLASH_SEPARATES),
    )
}

/// The text of a file beside a skill's `SKILL.md`, read the way the skill itself was and gated the
/// same way, or `None` where it may not be read.
///
/// `relative` must be one of the names in [`Skill::files`], which the driver listed when the
/// catalogue was resolved, so a name that is not in that set reaches nothing. A user's own skill is
/// trusted by provenance (SKILL-3) and only a deny rule keeps a file of it. A project's file is read
/// through the trust map and is given up when its label is not trusted (SKILL-4), so the bytes of a
/// file nobody vouched for never leave this function.
pub fn read_beside<S: Sink>(
    skill: &Skill,
    relative: &str,
    workspace: &Workspace,
    trust: bravebot_core::trust::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
    sink: &mut S,
) -> Option<String> {
    if !skill.files.iter().any(|listed| listed == relative) {
        return None;
    }
    let mut policy = reading_policy(workspace, trust, permissions, sink)?;
    match (skill.source, &skill.reach, &skill.directory) {
        (Source::Home | Source::Plugin, Some(reach), _) => {
            let file = reach.join(relative);
            if workspace.rule_denies_reading(&policy, &file.to_string_lossy()) {
                return None;
            }
            let text = std::fs::read_to_string(&file).ok()?;
            let origin = format!("{}/{relative}", skill.origin);
            let labelled = policy.label_user_configuration(&origin, text);
            policy.read_trusted_content("skills", &labelled).ok()
        }
        (Source::Workspace, _, Some(directory)) => {
            let named = format!("{directory}/{relative}");
            if workspace.rule_denies_reading(&policy, &named) {
                return None;
            }
            let contents = workspace
                .read(&mut policy, &Labelled::trusted(named))
                .ok()?;
            if !contents.label().is_trusted() {
                return None;
            }
            policy.read_trusted_content("skills", &contents).ok()
        }
        _ => None,
    }
}

/// Skills from a directory of the person's own, `~/.bravebot/skills` or a shared one they named,
/// labelled from where they sit.
///
/// `label` is how the directory is spelled to the person and is one of a fixed set of strings, so
/// the origin of each skill is that spelling and the name of its directory.
///
/// Not a file the way to which goes through the workspace, as every one does where the working
/// directory is or holds the home directory. A turn can write there, so the trust map labels that
/// file, and labelling it from provenance as well would be laundering it (SKILL-3). How many were
/// passed over is returned for the caller to count, and then how many were not.
fn discover_home<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    root: &Path,
    (label, source): (&str, Source),
    list_files: bool,
    catalogue: &mut Catalogue,
    notices: &mut Vec<Notice>,
) -> (usize, usize) {
    let mut passed_over = 0;
    let mut tried = 0;
    if policy.before_capability(Capability::FileRead).is_err() {
        return (passed_over, tried);
    }

    for name in skill_directories(root) {
        let file = root.join(&name).join(SKILL_FILE);
        if goes_through_the_workspace(workspace, &file) {
            passed_over += 1;
            continue;
        }
        tried += 1;
        let origin = format!("{label}/{name}/{SKILL_FILE}");

        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };

        // Labelled here and gated below rather than used directly. The gate is the same one a
        // workspace skill passes through, so there is one way into the system prompt and it
        // refuses, and the trail records both halves.
        let labelled = policy.label_user_configuration(&origin, text);
        let Ok(text) = policy.read_trusted_content("skills", &labelled) else {
            continue;
        };

        match parse_frontmatter(&text) {
            Some(front) => {
                let body = policy.render_in_place("skills", &labelled, |whole| {
                    body_after_frontmatter(&whole).to_string()
                });
                let runs_as = runs_as(&front, &origin, notices);
                let person_only = keeps_from_the_planner(&front, &origin, notices);
                let directory = root.join(&name);
                // Trusted by provenance like the file beside them (SKILL-3), so only a deny rule
                // keeps one off the list.
                let listing = if list_files {
                    files_beside(&directory, |relative| {
                        let named = directory.join(relative);
                        !workspace.rule_denies_reading(policy, &named.to_string_lossy())
                    })
                } else {
                    Listing::default()
                };
                catalogue.insert(Skill {
                    name: front.name,
                    description: front.description,
                    argument_hint: front.argument_hint,
                    body,
                    origin,
                    directory: Some(format!("{label}/{name}")),
                    files: listing.files,
                    unlisted: listing.left_out,
                    landed: None,
                    reach: Some(directory),
                    source,
                    runs_as,
                    unread: front.unread,
                    person_only,
                });
            }
            None => notices.push(Notice::new(format!(
                "{origin} was skipped: it needs a name and a description in its frontmatter"
            ))),
        }
    }
    (passed_over, tried)
}

/// The most links followed on the way to one home skill before it is taken to go through the
/// workspace, which is the limit Linux puts on resolving one path.
const MAX_LINKS_TO_A_HOME_SKILL: usize = 40;

/// Whether `a` and `b` are the one directory, wherever each is spelled. False where either cannot be
/// found.
pub(crate) fn same_directory(a: &Path, b: &Path) -> bool {
    if leads_to_a_network_path(a) || leads_to_a_network_path(b) {
        return false;
    }
    std::fs::canonicalize(a)
        .ok()
        .zip(std::fs::canonicalize(b).ok())
        .is_some_and(|(a, b)| a == b)
}

/// Whether the way to `path` goes through a directory the workspace's file tools may write to.
///
/// Each entry on the way is compared where it sits, and each link is followed by hand, so a link
/// inside the workspace is found wherever it leads. A turn can change such a link, so where it
/// leads says nothing about who wrote what is there. An entry whose place cannot be resolved, and
/// a path with too many links, count as going through.
pub(crate) fn goes_through_the_workspace(workspace: &Workspace, path: &Path) -> bool {
    let steps = |path: &Path| -> Vec<PathBuf> {
        path.components()
            .rev()
            .map(|step| PathBuf::from(step.as_os_str()))
            .collect()
    };
    let Ok(path) = std::path::absolute(path) else {
        return true;
    };

    let mut pending = steps(&path);
    let mut at = PathBuf::new();
    let mut followed = 0;
    while let Some(step) = pending.pop() {
        match step.components().next() {
            Some(Component::Normal(name)) => {
                // `at` holds no link, so resolving it only spells it as the root is spelled.
                let Ok(parent) = std::fs::canonicalize(&at) else {
                    return true;
                };
                let entry = parent.join(name);
                if workspace.lands_in_reach(&entry) {
                    return true;
                }
                match std::fs::read_link(&entry) {
                    Ok(target) => {
                        followed += 1;
                        // A target that is a network path is not walked: asking about it connects.
                        if followed > MAX_LINKS_TO_A_HOME_SKILL
                            || bravebot_filetype::network_path::is_network_path(&target)
                        {
                            return true;
                        }
                        pending.extend(steps(&target));
                    }
                    Err(_) => at = entry,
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

/// Skills from a project's skill directories, labelled by the trust map.
///
/// Each root is visited in [`WORKSPACE_SKILL_ROOTS`] order, least specific first, so a skill in
/// `.bravebot/skills` replaces one of the same name found under another agent's directory.
///
/// Returns each of those directories that exists, resolved, whatever was done with what it holds.
fn discover_workspace<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    list_files: bool,
    catalogue: &mut Catalogue,
    notices: &mut Vec<Notice>,
) -> Vec<PathBuf> {
    // The skipped roots are held back rather than reported as each root is read, because the roots
    // are read least specific first and a more specific one later in the list may offer the same
    // skill. Reporting in place would tell a person a skill was not loaded while they can see that
    // it was: the layout `make init` creates in this repository symlinks the same skills into all
    // three, so with `.bravebot/skills` vouched for that notice would be wrong on every turn.
    let roots: Vec<String> = WORKSPACE_SKILL_ROOTS
        .iter()
        .map(|root| root.to_string())
        // After the root's, so a skill under a directory the session has worked in shadows the
        // project's of the same name, the deeper directory last (INSTR-14).
        .chain(
            workspace
                .touched_directories()
                .into_iter()
                .map(|directory| format!("{directory}/{WORKSPACE_SKILLS}")),
        )
        .collect();
    let mut skipped = Vec::new();
    for (position, root) in roots.iter().enumerate() {
        if is_an_unread_shared_directory(workspace, root) {
            continue;
        }
        if let Some(held) =
            discover_workspace_root(policy, workspace, root, list_files, catalogue, notices)
        {
            skipped.push((position, held));
        }
    }
    // Each project skill on the list, by the position of the root it came from and its directory
    // name. A built-in or a skill of the user's own is under no project root and covers nothing.
    let listed: Vec<(usize, &str)> = catalogue
        .iter()
        .filter(|skill| skill.source == Source::Workspace)
        .filter_map(|skill| {
            let (from, name) = skill.directory.as_deref()?.rsplit_once('/')?;
            Some((roots.iter().position(|root| root == from)?, name))
        })
        .collect();
    for (position, held) in skipped {
        let root = &roots[position];
        // Only a skill from a root read after this one could have replaced its skill, so one from a
        // less specific root covers nothing (INSTR-13).
        let offered: BTreeSet<&str> = listed
            .iter()
            .filter(|(from, _)| *from > position)
            .map(|(_, name)| *name)
            .collect();
        // Only names from the list are looked up in the untrusted root, so no name of its own is
        // held or compared (SKILL-4).
        let path = workspace.root().join(root);
        let covered = offered
            .iter()
            .filter(|name| is_skill_directory(&path.join(name)))
            .count();
        // Saturating because a case-insensitive filesystem answers for two spellings of one entry.
        let missing = held.saturating_sub(covered);
        if missing == 0 {
            continue;
        }
        let (count, verb) = counted(missing);
        notices.push(Notice::new(format!(
            "{count} in {root} {verb} not loaded: this directory is not trusted"
        )));
    }
    roots
        .iter()
        .filter_map(|root| {
            let root = workspace.root().join(root);
            // Before `canonicalize` follows a link at the root to a share (TRUST-18).
            match leads_to_a_network_path(&root) {
                true => None,
                false => std::fs::canonicalize(root).ok(),
            }
        })
        .collect()
}

/// Whether a project's skill root is a shared skill directory that neither the setting nor the
/// person's answer allows, as `.claude/skills` is in a session started in the home directory
/// (INSTR-18). The person's own `~/.bravebot/skills` stays readable where a shared directory is
/// linked to it.
fn is_an_unread_shared_directory(workspace: &Workspace, skills_root: &str) -> bool {
    let Some(profile) = workspace.profile_directory() else {
        return false;
    };
    let root = workspace.root().join(skills_root);
    if same_directory(&root, &profile.join(WORKSPACE_SKILLS)) {
        return false;
    }
    // The two can be one directory through a link, and then either name's yes reads it.
    let mut names = shared_skills::ROOTS
        .iter()
        .filter(|label| {
            shared_skills::directory_of(profile, label)
                .is_some_and(|shared| same_directory(&root, &shared))
        })
        .peekable();
    names.peek().is_some()
        && !names.any(|label| workspace.shared_skills().decision(profile, label).reads())
}

/// Skills from one of a project's skill directories, labelled by the trust map, or how many skill
/// directories it holds where the trust map does not vouch for it and it holds any.
fn discover_workspace_root<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    skills_root: &str,
    list_files: bool,
    catalogue: &mut Catalogue,
    notices: &mut Vec<Notice>,
) -> Option<usize> {
    let root = workspace.root().join(skills_root);

    // Checked before anything is enumerated, and checked on the label rather than on any
    // content. A directory name is content too: a skill directory in a project nobody vouched
    // for could be named to read like an instruction, and it would reach the user's screen in a
    // notice even if it never reached the prompt.
    if !policy.trusts_path(skills_root) {
        // Counted with no entry's name held, so the caller has nothing of this directory's to
        // compare, and only the count reaches a screen (SKILL-6).
        return Some(skill_entries(&root).count()).filter(|held| *held > 0);
    }

    let names = skill_directories(&root);

    // Counted rather than named, as the directory above is (SKILL-6). The directory is vouched
    // for, but a skill file inside it can still be distrusted, and the name of a directory a
    // turn that acted on untrusted content created is that content's to choose.
    let mut denied = 0;
    let mut distrusted = 0;

    for name in names {
        let relative = format!("{skills_root}/{name}/{SKILL_FILE}");

        if workspace.rule_denies_reading(policy, &relative) {
            denied += 1;
            continue;
        }
        let Ok(contents) = workspace.read(policy, &Labelled::trusted(relative.clone())) else {
            continue;
        };

        // Asked of the label before it is asked of the gate. The gate is still the only thing
        // that hands bytes over, and it still runs whenever this proceeds; what this avoids is
        // recording a denial for a condition that is ordinary and expected, which would mark
        // every turn in an untrusted directory as one where something was refused and teach the
        // user to ignore the times it means something.
        if !contents.label().is_trusted() {
            distrusted += 1;
            continue;
        }
        let Ok(text) = policy.read_trusted_content("skills", &contents) else {
            continue;
        };

        match parse_frontmatter(&text) {
            Some(front) => {
                let body = policy.render_in_place("skills", &contents, |whole| {
                    body_after_frontmatter(&whole).to_string()
                });
                let runs_as = runs_as(&front, &relative, notices);
                let person_only = keeps_from_the_planner(&front, &relative, notices);
                let directory = format!("{skills_root}/{name}");
                // Where a link at that name lands inside the workspace, so a planner told where the
                // files are kept is told a path a listing can show (LOAD-4).
                let landing =
                    landing_in_the_workspace(policy, workspace, &root.join(&name), &directory);
                // A file name is content, so each is asked of the rules and of the trust map as the
                // file itself would be before it is named (SKILL-4), under the name it is reached
                // by and under the one it lands on.
                // The files are listed from where the directory lands, so a landing nobody could
                // be asked about leaves nothing to name: judged under the link's name alone, the
                // names of a directory the person distrusts would be offered.
                let listing = if !list_files {
                    Listing::default()
                } else if matches!(landing, Landing::Withheld) {
                    // Nothing here may be named, so every file is left out and only counted.
                    files_beside(&root.join(&name), |_| false)
                } else {
                    files_beside(&root.join(&name), |beside| {
                        let allowed = |directory: &str| {
                            let named = format!("{directory}/{beside}");
                            !workspace.rule_denies_reading(policy, &named)
                                && policy.trusts_path(&named)
                        };
                        allowed(&directory)
                            && match &landing {
                                Landing::At(landed) => allowed(landed),
                                Landing::NotALink | Landing::Withheld => true,
                            }
                    })
                };
                let landed = match landing {
                    Landing::At(landed) => Some(landed),
                    Landing::NotALink | Landing::Withheld => None,
                };
                catalogue.insert(Skill {
                    name: front.name,
                    description: front.description,
                    argument_hint: front.argument_hint,
                    body,
                    origin: relative,
                    directory: Some(directory),
                    files: listing.files,
                    unlisted: listing.left_out,
                    landed,
                    reach: None,
                    source: Source::Workspace,
                    runs_as,
                    unread: front.unread,
                    person_only,
                });
            }
            None => notices.push(Notice::new(format!(
                "{relative} was skipped: it needs a name and a description in its frontmatter"
            ))),
        }
    }

    for (n, why) in [
        (distrusted, "the file is not trusted"),
        (denied, "a deny rule in your settings covers the file"),
    ] {
        if n > 0 {
            let (count, verb) = counted(n);
            notices.push(Notice::new(format!(
                "{count} in {skills_root} {verb} not loaded: {why}"
            )));
        }
    }
    None
}

/// Where a project skill's directory lands, for [`landing_in_the_workspace`].
enum Landing {
    /// The directory is the one it is found under, with no link to another place.
    NotALink,
    /// It lands somewhere that cannot be named: outside the workspace, in a directory whose name is
    /// not text or holds a control character, at the workspace root, or where a rule or the trust
    /// map does not let the planner read. The files under it are not named either, since they
    /// would be listed from there.
    Withheld,
    /// The workspace-relative path it lands on inside the workspace, which a read allows.
    At(String),
}

/// The workspace-relative path a skill directory lands on when the name it is found under is a
/// link, or has a link above it, to another directory inside the workspace. A path is named only
/// where a read of it would be allowed, and nothing outside the workspace is named at all
/// (LOAD-4). A landing that cannot be named is [`Landing::Withheld`], which is not the same as
/// [`Landing::NotALink`]: the files of a withheld landing are not named.
///
/// The rules and the trust map decide first about a landing. Only a path they let the planner read
/// is compared with the name the skill is found under, which is no landing, and searched for a
/// control character, which is the filter [`files_beside`] applies to the name of each file
/// (SKILL-4).
fn landing_in_the_workspace<S: Sink>(
    policy: &Policy<'_, S>,
    workspace: &Workspace,
    found_at: &Path,
    named: &str,
) -> Landing {
    // Whether a link is on the way is a fact about file types and no name is read for it, so it is
    // known before the rules or the map are asked about where the link lands.
    if !reached_through_a_link(workspace.root(), found_at) {
        return Landing::NotALink;
    }
    // A link whose target is a network path is not followed to ask where it lands (TRUST-18).
    if leads_to_a_network_path(found_at) {
        return Landing::Withheld;
    }
    let Ok(landed) = found_at.canonicalize() else {
        return Landing::Withheld;
    };
    // A landing whose name is not text is refused before the rules or the map are asked, because
    // both take text and a lossy rendering would give two different directories one string.
    // What follows is the rendering of a path that is text, so it loses nothing (PATH-001).
    let Some(Some(_)) = landed
        .strip_prefix(workspace.root())
        .ok()
        .map(|inside| inside.to_str())
    else {
        return Landing::Withheld;
    };
    let relative = workspace.relative_display(&landed);
    if workspace.rule_denies_reading(policy, &relative) || !policy.trusts_path(&relative) {
        return Landing::Withheld;
    }
    if relative == named {
        return Landing::NotALink;
    }
    if relative.is_empty() || relative.chars().any(char::is_control) {
        return Landing::Withheld;
    }
    Landing::At(relative)
}

/// Whether `found_at`, a path under `root`, is a symbolic link or has one among the directories
/// between `root` and it. Only each component's file type is read.
fn reached_through_a_link(root: &Path, found_at: &Path) -> bool {
    let Ok(below) = found_at.strip_prefix(root) else {
        return true;
    };
    let mut walked = root.to_path_buf();
    below.components().any(|component| {
        walked.push(component);
        std::fs::symlink_metadata(&walked).map_or(true, |meta| meta.file_type().is_symlink())
    })
}

/// The most files a skill's listing names, and the deepest a directory under it is searched.
///
/// The listing is part of what `load_skill` hands back, so an unbounded tree would be an unbounded
/// result.
const MAX_LISTED_FILES: usize = 200;
const MAX_LISTED_DEPTH: usize = 6;

/// The files [`files_beside`] found, and how many it left out.
#[derive(Debug, Default)]
struct Listing {
    /// The names kept, sorted and capped at [`MAX_LISTED_FILES`].
    files: Vec<String>,
    /// How many regular files `keep` refused. Only a count: such a name is never held (SKILL-6).
    left_out: usize,
}

/// The regular files beneath a skill's directory other than its `SKILL.md`, by name relative to it,
/// for the ones `keep` accepts, sorted so the same directory is described the same way every time.
/// The files `keep` refuses are counted in the same walk.
///
/// A link is left out whatever it points at, and the directory itself is searched where it lands, so
/// a link out of the directory is never followed and never named (LOAD-4). A name that is not text,
/// or that holds a control character, is left out as well: it would be written into a result a
/// planner reads, where a newline would start a line of its own. A directory `list_files` skips
/// (`__pycache__`, `node_modules`) and a compiled `.pyc` are left out too: they are generated, and
/// would fill the cap and become the first file offered as the example.
fn files_beside(directory: &Path, keep: impl Fn(&str) -> bool) -> Listing {
    if leads_to_a_network_path(directory) {
        return Listing::default();
    }
    let Ok(landed) = directory.canonicalize() else {
        return Listing::default();
    };
    let mut listing = Listing::default();
    collect_files(&landed, "", 0, &keep, &mut listing);
    listing.files.sort();
    listing.files.truncate(MAX_LISTED_FILES);
    listing
}

fn collect_files(
    directory: &Path,
    prefix: &str,
    depth: usize,
    keep: &impl Fn(&str) -> bool,
    found: &mut Listing,
) {
    if depth > MAX_LISTED_DEPTH || found.files.len() >= MAX_LISTED_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.chars().any(char::is_control) {
            continue;
        }
        let relative = format!("{prefix}{name}");
        if kind.is_dir() {
            if bravebot_filetype::is_ignored_directory(&name) {
                continue;
            }
            collect_files(
                &entry.path(),
                &format!("{relative}/"),
                depth + 1,
                keep,
                found,
            );
        } else if kind.is_file() && relative != SKILL_FILE && !name.ends_with(".pyc") {
            if keep(&relative) {
                found.files.push(relative);
            } else {
                found.left_out += 1;
            }
        }
        if found.files.len() >= MAX_LISTED_FILES {
            return;
        }
    }
}

/// A count of skills, and the verb that agrees with it, so a line does not read "1 skills were"
/// or "1 skill were".
fn counted(n: usize) -> (String, &'static str) {
    if n == 1 {
        ("1 skill".to_string(), "was")
    } else {
        (format!("{n} skills"), "were")
    }
}

/// The names of the directories under a skills root, sorted.
///
/// Sorted so a turn offers the same skills in the same order every time. An order that came from
/// the filesystem would vary by machine, which would make the prompt vary with it.
pub(crate) fn skill_directories(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = skill_entries(root)
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// The entries under a skills root that hold a skill, in whatever order the filesystem gives.
fn skill_entries(root: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    // Not listed where the root is, or leads to, a network path: on Windows the listing connects.
    let listed = match leads_to_a_network_path(root) {
        true => None,
        false => std::fs::read_dir(root).ok(),
    };
    listed
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| is_skill_directory(&entry.path()))
}

/// Whether `directory` holds a file spelled exactly `SKILL.md` (INSTR-1). Only a directory can have
/// one beneath it, so the one lookup also says it is a directory.
///
/// On a volume that folds case, `skill.md` opens as `SKILL.md`, so a lookup that only tried to open
/// the name would offer a differently spelled file as a skill. The directory's own listing is
/// compared with the fixed name and nothing a file holds is consulted.
fn is_skill_directory(directory: &Path) -> bool {
    if leads_to_a_network_path(directory) {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return false;
    };
    holds_skill_file(entries.flatten().map(|entry| entry.file_name()), || {
        let file = directory.join(SKILL_FILE);
        !leads_to_a_network_path(&file) && file.is_file()
    })
}

/// Whether `listed`, the entry names of a directory, includes `SKILL.md` byte for byte and `opens`,
/// which asks the volume whether that name is a file, agrees.
///
/// The decision is made on the names given, so a test can hand it a listing and an answer from the
/// volume that no case-sensitive host produces, such as `skill.md` listed while `SKILL.md` opens.
fn holds_skill_file(
    listed: impl IntoIterator<Item = std::ffi::OsString>,
    opens: impl FnOnce() -> bool,
) -> bool {
    crate::preamble::names_include(listed, SKILL_FILE) && opens()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `target` with a slash in front of it, built from the native name so a path that is not UTF-8
    /// stays the same path. The result is a network path to a Windows host and an ordinary path to
    /// a Unix one.
    #[cfg(unix)]
    fn doubled_of(target: &Path) -> std::ffi::OsString {
        let mut doubled = std::ffi::OsString::from("/");
        doubled.push(target);
        doubled
    }

    /// A home skill reached through a link whose target is a network path is taken to go through the
    /// workspace, so it is not read as the person's own, and one reached through a link to a local
    /// directory outside the workspace is not. The target is `//<a real directory>`, which a Unix
    /// host reads as that directory, so a walk that followed the link would find the directory
    /// outside the workspace and answer false, where one that reads the target first answers true.
    #[cfg(unix)]
    #[test]
    fn a_home_skill_reached_through_a_link_to_a_network_path_goes_through_the_workspace() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().join("project");
        let outside = base.path().join("outside");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(outside.join("real/one")).unwrap();
        let workspace = Workspace::new(&project).unwrap();
        let real = std::fs::canonicalize(outside.join("real")).unwrap();

        let plain = outside.join("plain");
        let doubled = outside.join("doubled");
        std::os::unix::fs::symlink(&real, &plain).unwrap();
        std::os::unix::fs::symlink(doubled_of(&real), &doubled).unwrap();

        assert!(!goes_through_the_workspace(&workspace, &plain.join("one")));
        assert!(goes_through_the_workspace(&workspace, &doubled.join("one")));
    }

    /// A project's skill root that is a link whose target is a network path is not resolved, so it is
    /// not among the directories the project's pass reports reading. The target is `//<a real
    /// directory>`, which a Unix host reads as that directory: a root resolved before its target is
    /// read is listed, and the same layout with a local target is the control.
    #[cfg(unix)]
    #[test]
    fn a_skill_root_that_is_a_link_to_a_network_path_is_not_resolved() {
        let base = tempfile::tempdir().unwrap();
        let project = base.path().join("project");
        let real = base.path().join("real");
        std::fs::create_dir_all(project.join(".agents")).unwrap();
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::create_dir_all(&real).unwrap();
        let real = std::fs::canonicalize(real).unwrap();
        std::os::unix::fs::symlink(&real, project.join(".claude/skills")).unwrap();
        std::os::unix::fs::symlink(doubled_of(&real), project.join(".agents/skills")).unwrap();
        let workspace = Workspace::new(&project).unwrap();

        let mut sink = bravebot_core::event::RecordingSink::new();
        let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
        trust.trust(".");
        let mut policy = reading_policy(
            &workspace,
            trust,
            bravebot_core::permissions::Permissions::new(),
            &mut sink,
        )
        .unwrap();
        let roots = discover_workspace(
            &mut policy,
            &workspace,
            false,
            &mut Catalogue::default(),
            &mut Vec::new(),
        );

        assert_eq!(
            roots,
            vec![real],
            "only the root that is a link to a local directory is resolved"
        );
    }

    /// A directory the skill loader lists, a file it asks about and the files it names beside a
    /// skill are not read through a link whose target is a network path (SKILL-4). The target is
    /// `//<a real directory>`, which a Unix host reads as that directory, so a loader that follows the
    /// link before reading its target finds the skill and one that reads the target first finds
    /// nothing. The same layout with a local target is found, so the refusal is the target's.
    #[cfg(unix)]
    #[test]
    fn a_skill_reached_through_a_link_to_a_network_path_is_not_read() {
        let base = tempfile::tempdir().unwrap();
        let real = base.path().join("real");
        std::fs::create_dir_all(real.join("one")).unwrap();
        std::fs::write(
            real.join("one").join(SKILL_FILE),
            "---\nname: one\ndescription: d\n---\n",
        )
        .unwrap();
        std::fs::write(real.join("one/reference.md"), "x").unwrap();

        // The root of the skills is the link.
        let plain_root = base.path().join("plain");
        let doubled_root = base.path().join("doubled");
        std::os::unix::fs::symlink(&real, &plain_root).unwrap();
        std::os::unix::fs::symlink(doubled_of(&real), &doubled_root).unwrap();
        assert_eq!(skill_directories(&plain_root), vec!["one"]);
        assert!(skill_directories(&doubled_root).is_empty());
        assert!(is_skill_directory(&plain_root.join("one")));
        assert!(!is_skill_directory(&doubled_root.join("one")));
        assert_eq!(
            files_beside(&plain_root.join("one"), |_| true).files,
            vec!["reference.md"]
        );
        assert!(
            files_beside(&doubled_root.join("one"), |_| true)
                .files
                .is_empty()
        );
        assert!(same_directory(&plain_root, &real));
        assert!(!same_directory(&doubled_root, &real));

        // The skill's own file is the link.
        let linked = base.path().join("linked");
        std::fs::create_dir_all(&linked).unwrap();
        std::os::unix::fs::symlink(real.join("one").join(SKILL_FILE), linked.join(SKILL_FILE))
            .unwrap();
        assert!(is_skill_directory(&linked));
        std::fs::remove_file(linked.join(SKILL_FILE)).unwrap();
        std::os::unix::fs::symlink(
            doubled_of(&real.join("one").join(SKILL_FILE)),
            linked.join(SKILL_FILE),
        )
        .unwrap();
        assert!(!is_skill_directory(&linked));
    }

    /// SKILL-1, INSTR-1: a directory is a skill directory only when its own entry is spelled
    /// `SKILL.md`, checked against real directories. Where the volume folds case `skill.md` opens as
    /// `SKILL.md`, so a lookup that only opens the name offers it as a skill. Where the volume tells
    /// the two names apart `skill.md` is not `SKILL.md` either way, so this test does not pin the
    /// lookup there: `a_listing_holding_skill_md_does_not_hold_the_skill_file` does, on any host.
    #[test]
    fn a_directory_holding_skill_md_in_another_case_is_not_a_skill_directory() {
        let root = crate::testutil::scratch_dir("skill-directory-cased");
        let _ = std::fs::remove_dir_all(&root);
        let lower = root.join("lower");
        let exact = root.join("exact");
        std::fs::create_dir_all(&lower).unwrap();
        std::fs::create_dir_all(&exact).unwrap();
        std::fs::write(
            lower.join("skill.md"),
            "---\nname: lower\ndescription: d\n---\n",
        )
        .unwrap();
        std::fs::write(
            exact.join(SKILL_FILE),
            "---\nname: exact\ndescription: d\n---\n",
        )
        .unwrap();
        assert!(!is_skill_directory(&lower));
        assert!(is_skill_directory(&exact));
        assert_eq!(skill_directories(&root), vec!["exact".to_string()]);
        assert_eq!(skill_entries(&root).count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn listing(names: &[&str]) -> Vec<std::ffi::OsString> {
        names.iter().map(std::ffi::OsString::from).collect()
    }

    /// SKILL-1, INSTR-1: a listing that holds `skill.md` does not hold the skill file, although the
    /// volume answers that `SKILL.md` opens, which is what a volume that folds case says. The answer
    /// is given here, so the test fails on any host for the fault it rejects: the open standing for
    /// the lookup, as `directory.join("SKILL.md").is_file()` does, with the listing not consulted.
    #[test]
    fn a_listing_holding_skill_md_does_not_hold_the_skill_file() {
        assert!(!holds_skill_file(listing(&["skill.md"]), || true));
        assert!(!holds_skill_file(
            listing(&["Skill.MD", "notes.md"]),
            || { true }
        ));
    }

    /// SKILL-1: a listing with neither spelling holds nothing, and an empty one holds nothing, even
    /// where the volume answers that the name opens.
    #[test]
    fn a_listing_without_the_skill_file_does_not_hold_it() {
        assert!(!holds_skill_file(
            listing(&["notes.md", "SKILL.md.bak"]),
            || { true }
        ));
        assert!(!holds_skill_file(listing(&[]), || true));
    }

    /// SKILL-1: a listing holding `SKILL.md` holds the skill file when the name is a file, with
    /// `skill.md` beside it or not, and does not when it is something else, such as a directory or a
    /// link to nothing. The fault this rejects is the listing alone standing for the lookup.
    #[test]
    fn a_listing_holding_skill_md_exactly_holds_the_skill_file_only_when_it_is_a_file() {
        assert!(holds_skill_file(listing(&["SKILL.md"]), || true));
        assert!(holds_skill_file(listing(&["skill.md", "SKILL.md"]), || {
            true
        }));
        assert!(!holds_skill_file(listing(&["SKILL.md"]), || false));
    }

    /// The planner chooses a skill from its name and description alone, so a file declaring only
    /// one of them offers nothing to choose on and must not be advertised at all.
    #[test]
    fn frontmatter_without_a_name_or_description_is_skipped() {
        assert_eq!(parse_frontmatter("---\nname: only\n---\nbody\n"), None);
        assert_eq!(
            parse_frontmatter("---\ndescription: only\n---\nbody\n"),
            None
        );
        assert_eq!(parse_frontmatter("---\nname:\ndescription: x\n---\n"), None);
    }

    /// An ordinary markdown file in a skills directory is not a skill. Treating one as a skill
    /// would put a heading in the system prompt as though the user had declared it.
    #[test]
    fn a_file_with_no_frontmatter_is_not_a_skill() {
        assert_eq!(parse_frontmatter("# notes\n\nsome prose\n"), None);
        assert_eq!(parse_frontmatter(""), None);
    }

    /// Without a closing marker there is no bounded block, and every line of the file would be
    /// read as a declaration. Refusing is the safe reading of an ambiguous file.
    #[test]
    fn an_unterminated_frontmatter_block_is_skipped_rather_than_swallowing_the_body() {
        let text = "---\nname: runaway\ndescription: never closed\n\nbody: text\n";
        assert_eq!(parse_frontmatter(text), None);
    }

    /// A file written for another agent may carry keys this does not know. Loading it anyway is
    /// what lets one skill directory serve more than one tool, and carrying the key out is what
    /// keeps it from being a line whose author is never told it did nothing.
    #[test]
    fn a_key_nothing_here_reads_does_not_stop_a_skill_and_is_carried_out() {
        let text = "---\nname: shared\nlicense: MPL-2.0\ndescription: works \
                    anyway\nargument-hint: '[x]'\n---\nbody\n";
        assert_eq!(
            parse_frontmatter(text),
            Some(Frontmatter {
                name: "shared".to_string(),
                description: "works anyway".to_string(),
                argument_hint: Some("[x]".to_string()),
                model: None,
                effort: None,
                disable_model_invocation: None,
                unread: vec!["license".to_string()],
            })
        );
    }

    /// The two keys beyond the name and the description, and neither of them counted as unread.
    /// A key read into a field and reported as unread at the same time would have `doctor` telling
    /// somebody their line does nothing while the turn was running on it.
    #[test]
    fn a_skill_reads_the_model_and_the_effort_it_names() {
        let parsed = parse_frontmatter(
            "---\nname: n\ndescription: d\nmodel: haiku\neffort: HIGH\n---\nbody\n",
        )
        .expect("parses");

        assert_eq!(parsed.model.as_deref(), Some("haiku"));
        assert_eq!(parsed.effort.as_deref(), Some("HIGH"));
        assert!(parsed.unread.is_empty(), "got: {:?}", parsed.unread);
    }

    /// A line somebody started and did not finish names nothing, and `inherit` is how another
    /// agent's file spells naming no model. Sending either as a model name would have the service
    /// answer with whatever it substitutes for a name it has never heard of.
    #[test]
    fn a_model_that_names_nothing_leaves_the_session_its_own() {
        for line in [
            "model:\n",
            "model: '   '\n",
            "model: inherit\n",
            "model: Inherit\n",
        ] {
            let parsed = parse_frontmatter(&format!("---\nname: n\ndescription: d\n{line}---\n"))
                .expect("parses");
            assert_eq!(parsed.model, None, "model line: {line:?}");
        }
    }

    /// The five words this program enumerates, in either case, and a word naming none of them.
    /// An unrecognised word must not become a request field, and the skill is still loaded, so the
    /// level has to come back as absence rather than as a guess.
    #[test]
    fn an_effort_word_that_names_no_level_leaves_the_session_its_own() {
        let level = |word: &str| {
            let front = parse_frontmatter(&format!(
                "---\nname: n\ndescription: d\neffort: {word}\n---\n"
            ))
            .expect("parses");
            let mut notices = Vec::new();
            let chosen = runs_as(&front, "SKILL.md", &mut notices);
            (chosen.effort, notices)
        };

        assert_eq!(level("max").0, Some(Effort::Max));
        assert_eq!(level("Low").0, Some(Effort::Low));
        for word in ["highest", "0.5", "none", "very high"] {
            let (chosen, notices) = level(word);
            assert_eq!(chosen, None, "'{word}' was read as a level");
            assert_eq!(notices.len(), 1, "'{word}' said nothing: {notices:?}");
            assert!(
                notices[0].message.contains(word) && notices[0].message.contains("SKILL.md"),
                "the notice names neither the word nor the file: {}",
                notices[0].message
            );
        }
        assert!(level("max").1.is_empty(), "a level said something");
    }

    /// A description is a sentence, and sentences contain colons. Splitting on the last one, or
    /// refusing the line, would mangle exactly the text the planner decides from.
    #[test]
    fn a_value_may_contain_the_separator() {
        let text = "---\nname: n\ndescription: use this: always\n---\n";
        let parsed = parse_frontmatter(text).expect("parses");
        assert_eq!(parsed.description, "use this: always");
    }

    /// A description says when to use a skill, so it runs to a sentence or two and people wrap
    /// it. Every real skill file in this repository does, and reading only the first line of one
    /// left the value empty and the skill silently dropped.
    #[test]
    fn a_value_wrapped_over_several_lines_is_one_value() {
        let text = "---\nname: n\ndescription:\n  'Check the specs, clause by clause. Runs the\n  \
                    mechanical pass. Triggers on: check spec, spec drift.'\nargument-hint: '[x]'\n---\n";
        let parsed = parse_frontmatter(text).expect("parses");
        assert_eq!(
            parsed.description,
            "Check the specs, clause by clause. Runs the mechanical pass. Triggers on: check \
             spec, spec drift."
        );
    }

    /// The hint is for the person typing the skill's name. A file without one has none, and an
    /// empty one is none rather than a blank drawn after the name.
    #[test]
    fn an_argument_hint_is_read_when_the_file_has_one() {
        let with =
            parse_frontmatter("---\nname: n\ndescription: d\nargument-hint: '[a] <b>'\n---\n")
                .expect("parses");
        assert_eq!(with.argument_hint.as_deref(), Some("[a] <b>"));
        let without = parse_frontmatter("---\nname: n\ndescription: d\n---\n").expect("parses");
        assert_eq!(without.argument_hint, None);
        let empty = parse_frontmatter("---\nname: n\ndescription: d\nargument-hint:\n---\n")
            .expect("parses");
        assert_eq!(empty.argument_hint, None);
    }

    /// A wrapped sentence contains colons, and a continuation line is not a declaration. Reading
    /// one as a key ends the value early and puts half a sentence in the prompt.
    #[test]
    fn a_continuation_line_holding_a_colon_does_not_start_a_new_key() {
        let text = "---\nname: n\ndescription: use it when\n  this holds: always\n---\n";
        let parsed = parse_frontmatter(text).expect("parses");
        assert_eq!(parsed.description, "use it when this holds: always");
    }

    /// The quotes are YAML's, put there so a value may open with a character that would otherwise
    /// mean something. Leaving them in shows the planner an apostrophe at each end.
    #[test]
    fn the_quotes_around_a_scalar_are_not_part_of_it() {
        let text = "---\nname: 'n'\ndescription: \"say when\"\n---\n";
        let parsed = parse_frontmatter(text).expect("parses");
        assert_eq!(parsed.name, "n");
        assert_eq!(parsed.description, "say when");
    }

    /// `>` folds and `|` keeps its newlines, which is the whole difference between the two and
    /// the only reason a file would choose one.
    #[test]
    fn a_folded_block_becomes_one_line_and_a_literal_block_keeps_its_own() {
        let folded = parse_frontmatter("---\nname: n\ndescription: >\n  one\n  two\n---\n");
        assert_eq!(folded.expect("parses").description, "one two");
        let literal = parse_frontmatter("---\nname: n\ndescription: |\n  one\n  two\n---\n");
        assert_eq!(literal.expect("parses").description, "one\ntwo");
    }

    /// A blank line inside a literal block is a newline the file asked for, so a paragraph break
    /// survives. Blank lines around the block are layout and do not add newlines to the value,
    /// and a folded block has no paragraph break to keep.
    #[test]
    fn a_blank_line_inside_a_literal_block_is_kept() {
        let literal =
            parse_frontmatter("---\nname: n\ndescription: |\n  one\n\n  two\n\nother: x\n---\n");
        assert_eq!(literal.expect("parses").description, "one\n\ntwo");
        let folded = parse_frontmatter("---\nname: n\ndescription: >\n  one\n\n  two\n---\n");
        assert_eq!(folded.expect("parses").description, "one two");
    }

    /// The rule the reader and the rewriters share: blank lines and lines indented deeper than the
    /// key continue it, a line at the key's own indent or shallower ends it, and so does the end of
    /// the block. Lines that keep their line ending give the same answer.
    #[test]
    fn a_key_continues_over_blank_and_deeper_lines_and_stops_at_the_next_key() {
        let block = ["a: >", "  one", "", "    two", "b: x", "  c", "d: y"];
        assert_eq!(continuation_end(&block, 1), 4);
        assert_eq!(continuation_end(&block, 5), 6);
        assert_eq!(continuation_end(&block, 7), 7);
        let kept = ["a:\n", "  one\n", "\n", "b:\n"];
        assert_eq!(continuation_end(&kept, 1), 3);
        let indented = ["  a: x\n", "  b: y\n", "    c\n"];
        assert_eq!(continuation_end(&indented, 1), 1);
    }

    /// The planner already has the name and the description. Sending them again spends context
    /// on what it used to make the call.
    #[test]
    fn the_body_is_everything_after_the_closing_marker() {
        let text = "---\nname: n\ndescription: d\n---\n\nline one\nline two\n";
        assert_eq!(body_after_frontmatter(text), "line one\nline two\n");
    }

    /// A body may itself contain a horizontal rule. Stripping at the last marker rather than the
    /// first would swallow the part of the skill above it.
    #[test]
    fn a_marker_inside_the_body_is_left_alone() {
        let text = "---\nname: n\ndescription: d\n---\nabove\n\n---\n\nbelow\n";
        assert_eq!(body_after_frontmatter(text), "above\n\n---\n\nbelow\n");
    }

    /// A file with no frontmatter is not a skill, but asking for its body must still return the
    /// file rather than nothing, since a caller uses this to decide what to show.
    #[test]
    fn a_file_without_frontmatter_is_all_body() {
        assert_eq!(body_after_frontmatter("just prose\n"), "just prose\n");
        assert_eq!(body_after_frontmatter(""), "");
    }

    /// A skill body is instructions this agent follows, so loading the nearest name to the one
    /// asked for puts a file nobody chose into the context. A miss is cheap by comparison: the
    /// planner is told there is no such skill and picks from the names it was advertised.
    #[test]
    fn a_name_one_character_off_selects_no_skill() {
        let mut catalogue = Catalogue::default();
        catalogue.insert(Skill {
            name: "commit-style".to_string(),
            description: "how commit messages are written here".to_string(),
            argument_hint: None,
            origin: "SKILL.md".to_string(),
            directory: None,
            files: Vec::new(),
            unlisted: 0,
            landed: None,
            reach: None,
            source: Source::Home,
            runs_as: RunsAs::default(),
            unread: Vec::new(),
            person_only: false,
            body: Labelled::trusted("sign them".to_string()),
        });

        assert!(
            catalogue.get("commit-style").is_some(),
            "the exact name missed"
        );
        // A character too many, a character too few, the other case, a prefix, and a name that
        // contains the real one. Every spelling a nearest-match lookup would answer.
        for near in [
            "commit-styles",
            "commit-styl",
            "Commit-Style",
            "commit",
            "the commit-style skill",
        ] {
            assert!(
                catalogue.get(near).is_none(),
                "'{near}' selected a skill nobody named"
            );
        }
    }

    fn skill_of(name: &str, description: &str, source: Source) -> Skill {
        Skill {
            name: name.to_string(),
            description: description.to_string(),
            argument_hint: None,
            origin: "SKILL.md".to_string(),
            directory: None,
            files: Vec::new(),
            unlisted: 0,
            landed: None,
            reach: None,
            source,
            runs_as: RunsAs::default(),
            unread: Vec::new(),
            person_only: false,
            body: Labelled::trusted("body".to_string()),
        }
    }

    /// The baseline arm of a skill evaluation: the named skill is neither found by
    /// `search_skills` nor selectable by `load_skill` (both read the catalogue), and every other
    /// skill is still there. Rejects a `without` that leaves the entry in, one that removes by
    /// description or prefix and so takes a neighbour with it, and one that clears the catalogue.
    #[test]
    fn without_removes_the_named_skill_and_only_that_one() {
        let mut catalogue = Catalogue::default();
        catalogue.insert(skill_of("alpha", "tidy the imports", Source::Home));
        catalogue.insert(skill_of(
            "alpha-two",
            "tidy the imports again",
            Source::Home,
        ));
        catalogue.insert(skill_of("beta", "write the changelog", Source::Home));

        let baseline = catalogue.clone().without("alpha");

        assert!(baseline.get("alpha").is_none(), "load_skill would find it");
        assert!(
            baseline.search("tidy").0.iter().all(|s| s.name != "alpha"),
            "search_skills would find it"
        );
        assert!(baseline.get("alpha-two").is_some(), "a neighbour went too");
        assert!(baseline.get("beta").is_some());
        assert_eq!(baseline.len(), 2);
        assert_eq!(
            catalogue.len(),
            3,
            "the catalogue it was made from changed, so the with-skill arm lost the skill"
        );
        assert_eq!(
            catalogue.clone().without("nothing-of-that-name").len(),
            3,
            "a name matching nothing removed something"
        );
    }

    /// The baseline is not a curated catalogue. `only` marks a catalogue curated, which lists every
    /// entry to the planner and stops `search_skills` being the way to the rest (SKILL-18), so a
    /// baseline built that way would differ from the with-skill arm in more than the one skill.
    /// Rejects a `without` written as `only` of the other names.
    #[test]
    fn without_leaves_the_catalogue_as_uncurated_as_it_was() {
        let mut catalogue = Catalogue::default();
        catalogue.insert(skill_of("built-in", "ships here", Source::BuiltIn));
        catalogue.insert(skill_of("alpha", "the skill under test", Source::Home));
        catalogue.insert(skill_of("beta", "another of the person's", Source::Home));

        let baseline = catalogue.clone().without("alpha");

        assert!(!baseline.is_curated());
        assert_eq!(
            baseline.describe_for_prompt(),
            catalogue.clone().describe_for_prompt(),
            "the listing the planner is given changed beyond the one skill"
        );
        assert_eq!(baseline.other_skill_names(), ["beta"]);
        assert!(
            baseline
                .search("another")
                .0
                .iter()
                .any(|s| s.name == "beta")
        );

        let curated = catalogue.only(&["alpha".to_string(), "beta".to_string()]);
        assert!(curated.without("alpha").is_curated(), "curation was undone");
    }
}
