//! Rules a person wrote down in advance about which actions to ask them about.
//!
//! The same three lists Claude Code keeps, with the same spellings, so a `permissions` block
//! copied out of `~/.claude/settings.json` governs this agent unedited. A rule is `Tool` or
//! `Tool(specifier)`, the lists are consulted deny, then ask, then allow, and the first match in
//! that order decides. See `docs/specs/permissions.md`.
//!
//! # What a rule may be about
//!
//! A specifier matches a **routing** field and nothing else: a path, or the argv of a stage.
//! Routing is `(T,pub)` before it reaches any gate, so matching on it is the driver deciding from
//! trusted input, which is what it is for. Nothing here is ever handed a file's contents, a
//! program's output, or anything else a turn observed. A rule that matched on those would be the
//! driver branching on untrusted bytes, whatever the rule said.
//!
//! # What an allow rule grants, and what it deliberately does not
//!
//! It answers a prompt, and that is all. It does **not** make a command's output trusted.
//! Pressing `a` at a run prompt grants those two things together, because a person looking at one
//! command can be asked to answer for both; a pattern like `curl *` covers commands nobody has
//! read, so it cannot carry the second claim. An allow rule that trusted output would let one
//! line in a settings file turn fetched bytes into routing, which is the whole thing the labels
//! exist to stop. So output keeps the label it would have had, and a rule only stops the asking.
//!
//! For the same reason an allow rule never answers the confidentiality question: a run that
//! releases the user's private data asks whatever the rules say, because vouching for a command
//! is not consenting to hand it that data.
//!
//! # Nothing here widens reach
//!
//! Rules decide what is asked about, never what is reachable. A path outside the workspace and
//! the directories the user opened is refused because it is out of reach, and no allow rule brings
//! it back: `additionalDirectories` is a separate statement, and one that asks for a directory
//! rather than opening it.

use crate::ambient::{CanonicalHost, canonical_host};
use crate::trust::{CaseSource, is_absolute_key};
use std::fmt;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The family of tools a rule names.
///
/// Claude Code's own spellings, which are categories rather than tool names there too: its docs
/// have `Edit(...)` covering every tool that edits a file and reject a path rule written for
/// `Write` or `Glob`. So these are not this agent's tool names, and `Bash` in particular names no
/// shell: the planner has none, and a rule matches the argv of a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// Every tool that reads a file or lists one: `read_file`, `list_files`, `search`.
    Read,
    /// Every tool that changes a file: `write_file`, `edit_file`.
    Edit,
    /// Running a program: every stage of a `run` pipeline.
    Bash,
    /// Fetching a URL: `fetch_url`, and every redirect hop it follows.
    WebFetch,
    /// Searching the web through the first-party search tool, `web_search`. A rule names the family
    /// and nothing else: a query is the planner's own words, and a rule matching words would be
    /// the driver deciding from content ([`Unreadable::NotASearchRule`]).
    WebSearch,
    /// Calling a tool of an MCP server a person declared, named `alias:tool`.
    Mcp,
    /// Having a processor read an event an MCP server handed over, asked one of the fixed
    /// questions of [`crate::processor::EventQuestion`]: named `alias:question`. A rule matches the
    /// server's alias and the question's name and nothing an event holds.
    Event,
}

impl Subject {
    /// The spelling accepted in a settings file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Edit => "Edit",
            Self::Bash => "Bash",
            Self::WebFetch => "WebFetch",
            Self::WebSearch => "WebSearch",
            Self::Mcp => "Mcp",
            Self::Event => "Event",
        }
    }

    /// The name in a rule, or `None` for anything this agent has no family for.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "Read" => Some(Self::Read),
            "Edit" => Some(Self::Edit),
            "Bash" => Some(Self::Bash),
            "WebFetch" => Some(Self::WebFetch),
            "WebSearch" => Some(Self::WebSearch),
            "Mcp" => Some(Self::Mcp),
            "Event" => Some(Self::Event),
            _ => None,
        }
    }

    /// Whether a specifier for this family is a path pattern rather than a command pattern.
    fn takes_a_path(self) -> bool {
        matches!(self, Self::Read | Self::Edit)
    }
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which list a rule came from, which is what it does when it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(verus_keep_ghost, verus_verify, derive(Structural))]
pub enum Ruling {
    /// The action is refused outright.
    Deny,
    /// A person is asked, whatever else would have answered.
    Ask,
    /// No prompt.
    Allow,
}

impl Ruling {
    /// The list's own name, for the audit trail.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deny => "deny",
            Self::Ask => "ask",
            Self::Allow => "allow",
        }
    }
}

impl fmt::Display for Ruling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What the rules had to say about one action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify, derive(Structural))]
pub enum Decision {
    /// A rule matched.
    Ruled(Ruling),
    /// Nothing matched, so the rules decide nothing and the ordinary gates do.
    Unmatched,
}

/// Where a relative pattern in a rule is anchored.
///
/// Supplied by the caller because resolving `~` and the directory a settings file sits in is I/O,
/// and this crate does none. Absent entries make the patterns that need them match nothing, which
/// is what a machine with no home directory should get.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Anchors {
    /// The user's home directory, for a `~/` pattern.
    pub home: Option<String>,
    /// The directory the settings file sits in, for a single-slash pattern.
    pub settings_dir: Option<String>,
    /// The workspace, as a full path, for a relative pattern holding a `..` that climbs out of it
    /// (PERM-3). Absent, such a pattern is kept as written, which is what a caller with no
    /// workspace to resolve against gets.
    pub workspace: Option<String>,
    /// Whether the host separates one segment of a path from the next with a backslash as well as
    /// with a slash. Supplied by the caller for the same reason the two directories are: this
    /// crate asks the host nothing, and the answer cannot be read off a pattern or a path, since a
    /// backslash is a legal filename byte where a slash is the only separator
    /// ([`crate::spelling`]).
    pub backslash_separates: bool,
    /// Whether the volume the paths live on holds two spellings that differ only in case as one
    /// file. Supplied by the caller because this crate asks the host nothing. False where the volume
    /// keeps them apart and where the caller cannot tell, which [`Anchors::case_unknown`] separates:
    /// folding reads a rule about `Docs` as also covering `docs`, which on a volume that keeps them
    /// apart is a different file.
    pub folds_case: bool,
    /// Whether the caller could not tell if the volume folds case. A rule in `deny` or `ask` is then
    /// read as it is on a volume that folds, since reading it byte for byte leaves a file open that
    /// the person wrote the rule to keep from the planner, and a rule in `allow` is read byte for
    /// byte, since folding it would grant a file nobody named (PERM-3). Not read where
    /// [`Anchors::folds_case`] is true.
    pub case_unknown: bool,
    /// Where the answer to whether a directory folds case comes from, one answer for every
    /// directory or one asked per directory. Defaults to a fixed answer that the volume keeps case.
    /// Where it is asked, patterns are stored as written and compared one segment at a time under
    /// the answer for the segment's directory, and [`Anchors::folds_case`] and
    /// [`Anchors::case_unknown`] are not read for matching a path. Where it is fixed, the two
    /// bools decide as before, and the fixed answer is not kept consistent with them.
    pub case: CaseSource,
}

impl Anchors {
    /// Anchors that resolve nothing, for a caller with no settings file.
    pub fn none() -> Self {
        Self::default()
    }

    /// These anchors with `case` as the source of the per-directory case answer.
    #[must_use]
    pub fn with_case_source(mut self, case: impl Into<CaseSource>) -> Self {
        self.case = case.into();
        self
    }

    /// Whether a rule in the list `ruling` names is read as on a volume that folds case: where the
    /// volume does, and for a rule that restricts where the caller could not tell.
    ///
    /// Never where the case source is asked per directory: the pattern is then kept as written and
    /// folded one segment at a time when it is matched ([`SegmentCase`]).
    fn folds_for(&self, ruling: Ruling) -> bool {
        if let CaseSource::Asked(_) = self.case {
            return false;
        }
        self.folds_case || (self.case_unknown && ruling != Ruling::Allow)
    }
}

/// What a specifier matches against.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pattern {
    /// Every use of the family, from a bare `Bash` or a `Bash(*)`.
    Everything,
    /// A path pattern, gitignore-shaped, against a workspace-relative path.
    Relative(PathPattern),
    /// A path pattern against an absolute path.
    Absolute(PathPattern),
    /// A command pattern, matched against one stage's argv.
    Command(CommandPattern),
    /// A host name, from a `domain:` specifier, matched against a URL's host and its subdomains.
    /// The second is the name's ASCII form ([`crate::punycode::to_ascii`]) where a label is outside
    /// ASCII, so the rule covers the host in either spelling.
    Domain(String, Option<String>),
    /// A host address, from a `domain:` specifier naming one, matched against that address alone.
    Address(std::net::IpAddr),
    /// Every tool of one server, from `Mcp(weather)` or `Mcp(weather:*)`.
    Server(String),
    /// One tool of one server, from `Mcp(weather:get_forecast)`.
    Tool(String, String),
}

/// A command specifier, in the readings a stage is matched against.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CommandPattern {
    /// The specifier's characters as written, a trailing `:*` read as ` *`. The only reading an
    /// `allow` rule has (PERM-5).
    written: String,
    /// The specifier read as a typed line is, so a quote, a backslash escape and a run of spaces
    /// mean what they mean in a line ([`typed_line`]). Only a `deny` or `ask` rule is matched
    /// against it, in addition to `written`, so a rule covers everything it covered before.
    /// `None` where it reads as `written` does, or for a rule no line can be read from, which an
    /// `allow` rule keeps as it was.
    typed: Option<String>,
}

impl CommandPattern {
    /// Whether this covers one stage.
    ///
    /// A rule that restricts is also matched with the program word of both sides in canonical
    /// form, so a program named in one Unicode spelling is covered in another, which a volume
    /// opens as the same file (PERM-5, PERM-7). Arguments are compared as written.
    fn covers(&self, stage: &Stage, restricting: bool) -> bool {
        if !restricting {
            return command_matches(&self.written, &stage.written, false);
        }
        std::iter::once(self.written.as_str())
            .chain(self.typed.as_deref())
            .any(|reading| {
                if command_matches(reading, &stage.written, true) {
                    return true;
                }
                let (program, rest) = reading.split_at(reading.find(' ').unwrap_or(reading.len()));
                if stage.canonical.is_none() && program.is_ascii() {
                    return false;
                }
                let canonical = format!("{}{rest}", crate::canonical::decompose(program));
                let stage = stage.canonical.as_deref().unwrap_or(&stage.written);
                command_matches(&canonical, stage, true)
            })
    }
}

/// A path pattern and whether it was written anchored.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PathPattern {
    /// Segments, `**` and `*` intact.
    segments: Vec<String>,
    /// Whether the pattern starts at a plain directory name, has more segments after it, and was
    /// not written from `./`, so it floats to any depth in a deny or ask rule (PERM-4).
    ///
    /// Claude Code's asymmetry: `Read(secrets/**)` as a deny rule catches a `secrets` directory at
    /// any depth, and the same pattern as an allow rule grants only the one at the top. A rule
    /// that restricts should cover the nested copy; a rule that grants should cover what it names.
    floats_when_restricting: bool,
    /// Whether the segments are names and `*` and `**` in them are ordinary characters, from a
    /// specifier written in double quotes (PERM-3). Such a pattern covers the one path it spells.
    literal: bool,
    /// Whether a literal pattern is a single name written without `./`, which matches at any depth
    /// in every list. A pattern with wildcards says the same with a leading `**` instead.
    anywhere: bool,
}

/// One rule: a family, and what of it the rule is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    subject: Subject,
    pattern: Pattern,
    /// The path pattern again under each other name its literal prefix reaches once the links in
    /// it are followed ([`Permissions::follow_links`]). Part of this rule rather than rules of
    /// their own, since they are one rule about one file and a report counts what was written.
    landed: Vec<Pattern>,
    /// The rule as the list spelled it, trimmed, for a report that names which rule decided.
    written: String,
    /// Why the person wrote it, where their own settings file said so (PERM-1).
    ///
    /// Display text and nothing else. Nothing here reads it, compares it, or matches on it: it is
    /// set after the rules are read, by whoever held the file, and is only ever handed to a report.
    /// A rule decides exactly what it decided before one was written.
    reason: Option<String>,
    /// Why a `deny` or `ask` `Bash` rule has no typed reading, so it is matched as written alone
    /// (PERM-5). Read only by [`Permissions::parse`], which reports it.
    typed_unreadable: Option<Unreadable>,
}

impl Rule {
    /// Read one rule, or say why it was not one.
    ///
    /// A rule nobody can act on is dropped rather than guessed at, and the text says which it was
    /// so `doctor` can name it. Guessing would be worse than ignoring: a misread deny rule reads
    /// as protection that is not there.
    ///
    /// The line is trimmed, and so is the specifier of every family but `Read` and `Edit`. A path
    /// specifier with whitespace at an end is not read at all: the whitespace is part of a file's
    /// name where a path is bytes and as likely padding inside the brackets, and a rule read either
    /// way would be about a file the person may not have meant ([`Unreadable::WhitespaceAtAnEnd`]).
    pub fn parse(text: &str, anchors: &Anchors) -> Result<Self, Rejected> {
        Self::parse_in(text, anchors, Ruling::Allow)
    }

    /// [`Rule::parse`] for a rule written in the list `ruling` names.
    ///
    /// A `Bash` rule in `deny` or `ask` is also read as a typed line is. One that no line can be
    /// read from, for a quote left open or a backslash with nothing after it, is kept and matched
    /// as its characters are written alone, so it protects what it did before the typed reading
    /// existed, and [`Rule::typed_unreadable`] says why it has no other reading (PERM-5, PERM-11).
    /// An `allow` rule is not read that way, so [`Rule::parse`] is the reading of that list.
    pub fn parse_in(text: &str, anchors: &Anchors, ruling: Ruling) -> Result<Self, Rejected> {
        // A rejection names the entry in the spelling the file used, not the trimmed text that was
        // read. Two lines that differ only in surrounding space are two entries somebody has to
        // find in their file, and a report that trimmed them names neither.
        Self::parse_trimmed(text.trim(), anchors, ruling)
            .map(|rule| Self {
                written: text.trim().to_string(),
                ..rule
            })
            .map_err(|rejected| Rejected {
                text: text.to_string(),
                ..rejected
            })
    }

    /// The rule as the list spelled it.
    pub fn written(&self) -> &str {
        &self.written
    }

    /// Why this rule is matched as written alone, where it is a `deny` or `ask` `Bash` rule that
    /// no typed line can be read from.
    pub fn typed_unreadable(&self) -> Option<Unreadable> {
        self.typed_unreadable
    }

    /// Why the person wrote it, or `None` where no reason of theirs is attached (PERM-1).
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// [`Rule::parse`] on text with its surrounding space already removed.
    fn parse_trimmed(text: &str, anchors: &Anchors, ruling: Ruling) -> Result<Self, Rejected> {
        if text.is_empty() {
            return Err(Rejected::new(text, Unreadable::Empty));
        }

        let (name, specifier) = match text.split_once('(') {
            None => (text, None),
            Some((name, rest)) => match rest.strip_suffix(')') {
                None => return Err(Rejected::new(text, Unreadable::UnclosedBracket)),
                Some(specifier) => (name.trim_end(), Some(specifier)),
            },
        };

        let Some(subject) = Subject::parse(name) else {
            return Err(Rejected::new(text, Unreadable::UnknownFamily));
        };

        let written = specifier;
        let specifier = specifier.map(str::trim);

        // A path specifier in double quotes is one name, taken as written (PERM-3). It is how a
        // name with whitespace at an end, a name of whitespace alone and a name holding a `*` are
        // spelled.
        let quoted = written
            .filter(|_| subject.takes_a_path())
            .and_then(quoted_name);
        if quoted == Some("") {
            return Err(Rejected::new(text, Unreadable::EmptyQuotedName));
        }

        // Whitespace at an end of a path specifier is part of a file's name where a path is bytes
        // (TRUST-2), and it is as likely padding inside the brackets. Read as the name, a deny rule
        // typed with padding covers a file nobody meant and the file it was for is left open. Read
        // as padding, a rule about a file named with whitespace covers the file without it. Neither
        // is a reading to guess at, so the rule is not read. The other families are words, where
        // padding says nothing.
        if subject.takes_a_path()
            && quoted.is_none()
            && specifier.is_some_and(|s| !s.is_empty())
            && written != specifier
        {
            return Err(Rejected::new(text, Unreadable::WhitespaceAtAnEnd));
        }

        // A rule that restricts is stored in the fold it is matched in, which is the folding one
        // wherever the caller could not tell (PERM-3).
        let anchors = &Anchors {
            folds_case: anchors.folds_for(ruling),
            ..anchors.clone()
        };
        let mut typed_unreadable = None;
        let pattern = match specifier {
            // A bare family name, and `(*)`, are the same rule and cover every use of it. Not for
            // an `Event` rule that grants: it has to name the server and the question (PERM-1).
            None | Some("*") if subject != Subject::Event || ruling != Ruling::Allow => {
                Pattern::Everything
            }
            None | Some("*") => {
                return Err(Rejected::new(text, Unreadable::NotAnEventRule));
            }
            Some("") => {
                return Err(Rejected::new(text, Unreadable::EmptyBrackets));
            }
            Some(specifier) if subject.takes_a_path() => {
                path_pattern(quoted.unwrap_or(specifier), anchors, quoted.is_some())
                    .map_err(|reason| Rejected::new(text, reason))?
            }
            Some(specifier) if subject == Subject::WebFetch => {
                // Claude Code's spelling, and the only one: a URL prefix would read as covering a
                // path, and a rule about a path on a host it does not also pin is not a rule
                // anybody could rely on.
                let Some(domain) = specifier.strip_prefix("domain:") else {
                    return Err(Rejected::new(text, Unreadable::NotADomainRule));
                };
                let domain = domain.trim().trim_start_matches('.');
                if domain.is_empty() {
                    return Err(Rejected::new(text, Unreadable::NoDomainNamed));
                }
                // The rule is put in the form the fetched host is put in (PERM-1), so a spelling
                // of the same host on either side is the same host.
                match canonical_host(domain) {
                    CanonicalHost::Address(address) => Pattern::Address(address),
                    CanonicalHost::Name(name) if is_host_name(&name) => {
                        let ascii = match name.is_ascii() {
                            true => None,
                            false => Some(
                                crate::punycode::to_ascii(&name)
                                    .ok_or_else(|| Rejected::new(text, Unreadable::NotAHost))?,
                            ),
                        };
                        Pattern::Domain(name, ascii)
                    }
                    CanonicalHost::Name(_) => {
                        return Err(Rejected::new(text, Unreadable::NotAHost));
                    }
                }
            }
            Some(specifier) if subject == Subject::Mcp => tool_pattern(specifier)
                .ok_or_else(|| Rejected::new(text, Unreadable::NotAToolRule))?,
            Some(specifier) if subject == Subject::Event => event_pattern(specifier, ruling)
                .ok_or_else(|| Rejected::new(text, Unreadable::NotAnEventRule))?,
            // Nothing in a search call is routing a rule could name: the host is fixed in source
            // and the query is the planner's own words. A rule that matched them would be the
            // driver deciding from content, so only the bare family is a rule.
            Some(_) if subject == Subject::WebSearch => {
                return Err(Rejected::new(text, Unreadable::NotASearchRule));
            }
            Some(specifier) => {
                let written = command_pattern(specifier);
                let typed = match typed_line(specifier) {
                    _ if ruling == Ruling::Allow => None,
                    Ok(line) => Some(typed_pattern(line)).filter(|typed| *typed != written),
                    Err(reason) => {
                        typed_unreadable = Some(reason);
                        None
                    }
                };
                Pattern::Command(CommandPattern { written, typed })
            }
        };

        Ok(Self {
            subject,
            pattern,
            landed: Vec::new(),
            written: String::new(),
            reason: None,
            typed_unreadable,
        })
    }

    pub fn subject(&self) -> Subject {
        self.subject
    }

    /// Add the spelling this rule's literal prefix lands on, where `land` names one that differs.
    ///
    /// The literal prefix is every segment before the first one holding a `*`, keyed as a gate holds
    /// a path: relative for a pattern about the workspace and in full for any other. A leading `**`
    /// also matches no segment, so the segments after it name a place at the anchor too: a bare
    /// name, read as `**/name`, is followed at the top of the workspace. A pattern that starts with
    /// any other star names no place. A prefix still holding `..` is left as written: a rule is
    /// resolved when it is read (PERM-3), and one kept as written had no workspace to resolve against.
    ///
    /// The spelling added is rooted where it landed and never floats: the name a link reaches is one
    /// place. Only the place the prefix names is followed, not the nested copies PERM-4 floats a
    /// written pattern to, since finding those is a walk of the tree.
    fn follow_links(
        &mut self,
        land: &impl Fn(&str) -> Option<String>,
        backslash_separates: bool,
        folds_case: bool,
        asked: Option<&CaseSource>,
    ) {
        let (pattern, absolute) = match &self.pattern {
            Pattern::Relative(pattern) => (pattern, false),
            Pattern::Absolute(pattern) => (pattern, true),
            Pattern::Everything
            | Pattern::Command(_)
            | Pattern::Domain(..)
            | Pattern::Address(_)
            | Pattern::Server(_)
            | Pattern::Tool(..) => return,
        };
        let from = usize::from(
            !pattern.literal && pattern.segments.first().is_some_and(|first| first == "**"),
        );
        let literal = from
            + pattern.segments[from..]
                .iter()
                .take_while(|segment| pattern.literal || !segment.contains('*'))
                .count();
        let prefix = &pattern.segments[from..literal];
        if prefix.is_empty() || prefix.iter().any(|segment| segment == "..") {
            return;
        }
        let key = match absolute {
            true => format!("/{}", prefix.join("/")),
            false => prefix.join("/"),
        };
        let Some(landing) = land(&key) else {
            return;
        };
        let landing = key_of(&landing, backslash_separates, folds_case);
        let lands_absolute = is_absolute_key(&landing);
        let mut segments = split(&landing);
        // Asked, the prefix is as written and the landing unfolded: they are the same place where
        // each segment is the same under the answer for its directory (a rule restricts).
        let same = match asked {
            None => segments == prefix,
            Some(source) => {
                let names: Vec<&str> = segments.iter().map(String::as_str).collect();
                let case = SegmentCase::asked(source, lands_absolute, true);
                names.len() == prefix.len()
                    && prefix
                        .iter()
                        .enumerate()
                        .all(|(at, segment)| case.covers(segment, &names, at, false))
            }
        };
        if lands_absolute == absolute && same {
            return;
        }
        segments.extend_from_slice(&pattern.segments[literal..]);
        let respelled = PathPattern {
            segments,
            floats_when_restricting: false,
            literal: pattern.literal,
            anywhere: false,
        };
        let respelled = match lands_absolute {
            true => Pattern::Absolute(respelled),
            false => Pattern::Relative(respelled),
        };
        if !self.landed.contains(&respelled) {
            self.landed.push(respelled);
        }
    }

    /// Add the same pattern under `to` for each absolute pattern this rule holds under `from`
    /// (CHECKOUT-9).
    ///
    /// Both are keyed segments. A pattern is under `from` where its first segments are `from`'s,
    /// written out: a wildcard in that stretch is a pattern about more than the one directory and
    /// is left to cover what it covers. The copy is part of this rule, as a spelling reached
    /// through a link is, and never floats.
    ///
    /// `restricting` is whether the rule is in the `deny` or `ask` list. Its segments are compared
    /// in the form every canonically equivalent spelling shares, so a rule written under one
    /// Unicode form of a directory is copied for a checkout of the other. Where `folds_case`, the
    /// comparison is also in the full case fold, which joins `class` with `cla\u{df}`, so its copy
    /// is made for every checkout it applies to. A rule that grants is compared as it is stored,
    /// in the fold that leaves such a letter alone and in the Unicode form written, since a copy of
    /// a grant under a checkout of another file would grant a place nobody approved.
    fn copy_beneath(
        &mut self,
        from: &[String],
        to: &[String],
        restricting: bool,
        folds_case: bool,
        asked: Option<&CaseSource>,
    ) {
        let copies: Vec<Pattern> = std::iter::once(&self.pattern)
            .chain(&self.landed)
            .filter_map(|pattern| match pattern {
                Pattern::Absolute(pattern)
                    if is_under(&pattern.segments, from, restricting, folds_case, asked) =>
                {
                    let mut segments = to.to_vec();
                    segments.extend_from_slice(&pattern.segments[from.len()..]);
                    Some(Pattern::Absolute(PathPattern {
                        segments,
                        floats_when_restricting: false,
                        literal: pattern.literal,
                        anywhere: false,
                    }))
                }
                _ => None,
            })
            .collect();
        for copy in copies {
            if copy != self.pattern && !self.landed.contains(&copy) {
                self.landed.push(copy);
            }
        }
    }

    /// Add the relative spelling of what this rule covers of the workspace, for a rule about a
    /// full path that names a place above the workspace (PERM-7).
    ///
    /// `workspace` is the segments of the workspace's full path, keyed as the rules are. The file
    /// tools ask about a project file by its workspace-relative name, so a rule on an ancestor of
    /// the workspace refuses nothing there unless it also holds the name the tools ask by. The
    /// copy is part of this rule and never floats.
    fn cover_workspace(
        &mut self,
        workspace: &[String],
        folds_case: bool,
        asked: Option<&CaseSource>,
    ) {
        let copies: Vec<Pattern> = std::iter::once(&self.pattern)
            .chain(&self.landed)
            .filter_map(|pattern| match pattern {
                Pattern::Absolute(pattern) => Some(pattern),
                _ => None,
            })
            .flat_map(|pattern| pattern.within_workspace(workspace, folds_case, asked))
            .map(Pattern::Relative)
            .collect();
        for copy in copies {
            if !self.landed.contains(&copy) {
                self.landed.push(copy);
            }
        }
    }

    /// Whether this rule covers reading or editing `path`.
    ///
    /// `path` is workspace-relative or absolute, as the gates hold it. `restricting` selects the
    /// depth a single-segment pattern is matched at, which differs between the lists.
    ///
    /// `path` arrives already folded where the volume folds case, and the pattern was stored folded
    /// the same way, so the comparison here is byte-exact either way.
    ///
    /// A rule that restricts is also matched by canonical equivalence (PERM-7): `canonical` is
    /// `path` in the one form every equivalent spelling of it shares, and a pattern is brought to
    /// that form too, so a rule spelled in one Unicode form of a name covers a file stored under
    /// another. A rule that grants is left as written, since over-covering there would grant a
    /// file nobody approved on a volume that keeps the two spellings apart.
    fn covers_path(
        &self,
        path: &str,
        canonical: &str,
        folds_case: bool,
        restricting: bool,
        asked: Option<&CaseSource>,
    ) -> bool {
        let absolute = is_absolute_key(path);
        let segments = segments_of(path);
        let canonical_segments = segments_of(canonical);
        let case = match asked {
            Some(source) => SegmentCase::asked(source, absolute, restricting),
            None => SegmentCase::exact(),
        };
        let covers = |pattern: &PathPattern, anchored: bool| {
            if anchored != absolute {
                return false;
            }
            if pattern.matches(&segments, restricting, &case) {
                return true;
            }
            // Asked, the comparator already reads canonical equivalence segment by segment.
            asked.is_none()
                && restricting
                && (!path.is_ascii() || !pattern.is_ascii())
                && pattern
                    .canonical(folds_case)
                    .matches(&canonical_segments, restricting, &case)
        };
        std::iter::once(&self.pattern)
            .chain(&self.landed)
            .any(|pattern| match pattern {
                Pattern::Everything => true,
                Pattern::Command(_)
                | Pattern::Domain(..)
                | Pattern::Address(_)
                | Pattern::Server(_)
                | Pattern::Tool(..) => false,
                Pattern::Relative(pattern) => covers(pattern, false),
                Pattern::Absolute(pattern) => covers(pattern, true),
            })
    }

    /// Whether this rule covers running one stage, `argv` its program word and arguments.
    ///
    /// `restricting` selects what a space in the pattern covers, which differs between the lists.
    fn covers_command(&self, stage: &Stage, restricting: bool) -> bool {
        match &self.pattern {
            Pattern::Everything => true,
            Pattern::Command(pattern) => pattern.covers(stage, restricting),
            Pattern::Relative(_)
            | Pattern::Absolute(_)
            | Pattern::Domain(..)
            | Pattern::Address(_)
            | Pattern::Server(_)
            | Pattern::Tool(..) => false,
        }
    }

    /// Whether this rule covers fetching from `host`, already in its one form.
    ///
    /// A rule for `example.com` covers `docs.example.com`, which is what a person writing one
    /// means, and never `notexample.com`: the boundary has to be a label boundary or a rule about
    /// one site would silently cover somebody else's. A rule for an address covers that address
    /// and nothing else, since an address has no subdomains. A rule on an international name
    /// covers the host spelled as written and spelled in its ASCII form.
    fn covers_host(&self, host: &CanonicalHost) -> bool {
        let under = |host: &str, domain: &str| {
            host == domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        };
        match (&self.pattern, host) {
            (Pattern::Everything, _) => true,
            (Pattern::Domain(domain, ascii), CanonicalHost::Name(host)) => {
                under(host, domain) || ascii.as_deref().is_some_and(|ascii| under(host, ascii))
            }
            (Pattern::Address(address), CanonicalHost::Address(host)) => address == host,
            (Pattern::Domain(..) | Pattern::Address(_), _) => false,
            (
                Pattern::Relative(_)
                | Pattern::Absolute(_)
                | Pattern::Command(_)
                | Pattern::Server(_)
                | Pattern::Tool(..),
                _,
            ) => false,
        }
    }

    /// Whether this rule covers calling `tool` of the server declared as `alias`.
    ///
    /// Both names compared whole and as written: an alias is a name a person typed, and a rule
    /// about `weather` that also covered `weather2` would be a rule about a server nobody named.
    fn covers_tool(&self, alias: &str, tool: &str) -> bool {
        match &self.pattern {
            Pattern::Everything => true,
            Pattern::Server(server) => server == alias,
            Pattern::Tool(server, word) => server == alias && word == tool,
            Pattern::Relative(_)
            | Pattern::Absolute(_)
            | Pattern::Command(_)
            | Pattern::Domain(..)
            | Pattern::Address(_) => false,
        }
    }
}

/// A rule that was not one, and what was wrong with it.
///
/// Carries the text so a report can name it. The text is whatever a settings file spelled, and the
/// project and local layers are a checkout's, so it can hold control characters. A front end that
/// writes it straight to a terminal pictures them first (LAYER-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub text: String,
    pub reason: Unreadable,
    /// The settings file the entry was written in, where whoever read it knew.
    pub file: Option<String>,
}

/// What was wrong with an entry of a permissions list, for whoever is going to say so.
///
/// Named rather than worded, because this is read by a person and what a person reads comes from a
/// catalog (LOCALE-1), which this crate has none of and prints nothing through. A front end turns
/// each of these into a sentence in the reader's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// Not a line of text at all: a number, or a rule nested one array too deep.
    NotALine,
    /// A line with nothing on it.
    Empty,
    /// An opening bracket and no closing one.
    UnclosedBracket,
    /// A family of tools this build does not have.
    UnknownFamily,
    /// `Read()`, which says nothing that `Read` alone does not.
    EmptyBrackets,
    /// `Read("")`, a quoted name with nothing in it. No file has an empty name, and the quotes
    /// are the spelling of a literal name, so the rule is not the bare family and is not read.
    EmptyQuotedName,
    /// A path specifier with whitespace at its start or end, as `Read(./a.md )` or `Read( .env )`.
    /// The whitespace is part of the name of a file that has it and is as likely padding, so
    /// neither reading is safe for a rule that refuses.
    WhitespaceAtAnEnd,
    /// A path rule in a run with no home or settings directory to resolve it against.
    Unanchored,
    /// A `Bash` rule in `deny` or `ask` with a quote that is never closed, as `Bash(sh -c "rm *)`.
    /// A line with one does not compile, so the rule has no typed reading. It is kept and matched
    /// as its characters are written ([`Unreadable::keeps_the_rule`]).
    UnclosedQuote,
    /// A `Bash` rule in `deny` or `ask` that ends in a backslash with nothing after it, kept the
    /// same way.
    TrailingBackslash,
    /// A path rule holding a `..` that cannot be resolved: one that climbs above the top of the
    /// file system, or that follows a segment holding a `*`, whose parent is not one place.
    Climbs,
    /// A `WebFetch` rule whose specifier does not begin `domain:`.
    NotADomainRule,
    /// `WebFetch(domain:)`, which names no host.
    NoDomainNamed,
    /// A `WebFetch` rule whose domain is neither an address nor a host name, as one holding a
    /// scheme, a port, a path, a space or an empty label. No fetched host is spelled that way, so
    /// the rule would cover nothing.
    NotAHost,
    /// An `Mcp` rule whose specifier is not `alias` or `alias:tool`.
    NotAToolRule,
    /// An `Event` rule whose specifier is not `alias:question` with a question of the closed set,
    /// or an `Event` rule that grants and names no question, as the bare family, `alias` or
    /// `alias:*`. Only a rule that restricts may cover every question of a server.
    NotAnEventRule,
    /// A `WebSearch` rule with a specifier, as `WebSearch(domain:example.com)` or
    /// `WebSearch(weather)`. A search has no host a person chooses and its query is content, so
    /// there is nothing a specifier could match.
    NotASearchRule,
    /// A value where a list of rules belongs, or the `permissions` block holding them, that is
    /// neither: `null`, a string, a list in place of the block.
    NotAList,
}

impl Unreadable {
    /// Whether the rule is still in force, matched as written, and the entry is a warning rather
    /// than a rule that was dropped (PERM-5).
    pub fn keeps_the_rule(self) -> bool {
        matches!(self, Self::UnclosedQuote | Self::TrailingBackslash)
    }
}

impl Rejected {
    fn new(text: &str, reason: Unreadable) -> Self {
        Self {
            text: text.to_string(),
            reason,
            file: None,
        }
    }

    /// An entry of a permissions list that was never a line, so [`Rule::parse`] never saw it.
    ///
    /// A rule is text, and a settings file is JSON, so an entry can be a number, a boolean, or a
    /// rule nested one array too deep, which is the ordinary way this key is mistyped. Whoever
    /// read the file has the spelling it used and hands it here, because the reason belongs to the
    /// rule language rather than to the reader, and because a rule that went missing between the
    /// file and the parser has to arrive in the same report as one the parser refused (PERM-11).
    pub fn not_a_line(text: &str) -> Self {
        Self::new(text, Unreadable::NotALine)
    }

    /// A list of rules, or the block that holds them, spelled as some other shape in `file`.
    ///
    /// Named with its file, unlike an entry inside a list: every layer can spell the same block,
    /// and the value alone does not say which of up to four files to open.
    pub fn not_a_list(text: &str, file: &str) -> Self {
        Self {
            file: Some(file.to_string()),
            ..Self::new(text, Unreadable::NotAList)
        }
    }
}

/// The three lists, and the directories a settings file made reachable.
///
/// Empty is the state every session starts in and means the rules decide nothing at all: every
/// gate behaves exactly as it did before a settings file existed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Permissions {
    deny: Vec<Rule>,
    ask: Vec<Rule>,
    allow: Vec<Rule>,
    /// The host's answer, kept from the anchors the rules were read with, because a path arrives
    /// at [`Permissions::for_path`] long after the file was parsed and has to be spelled the way
    /// the patterns were. Defaults to a slash being the only separator, which is what a caller
    /// that never named a host gets.
    backslash_separates: bool,
    /// The volume's answer, kept for the same reason: a path arrives folded or not according to
    /// the volume the rules were read for, and the patterns were stored the way it says.
    folds_case: bool,
    /// Whether the answer could not be had, kept from the anchors. The rules that restrict were
    /// stored folded and a path is folded for them, and the rules that grant were not.
    case_unknown: bool,
    /// The source of the per-directory case answer, kept from the anchors. Not read yet.
    case: CaseSource,
    /// Values the person registered as private, which a `run` line or a fetch URL may not carry
    /// without a question to the person (CRED-27). Empty unless a settings file the person wrote
    /// registered some.
    private_values: crate::private_values::PrivateValues,
    /// The person's own description of their environment, one entry each, which the classifier of
    /// the auto mode is shown beside the lines they typed (AUTO-5). Empty unless a settings file
    /// the person wrote listed some. Prose for a model to read: nothing in this struct, and no
    /// gate, reads an entry, and an entry allows, denies and asks nothing.
    auto_environment: Vec<String>,
    /// The capability classes the person declared (SERVERS-34). Read only where a delegate
    /// definition names one, and only to take a server's tools away or to ask about them.
    mcp_classes: Vec<crate::mcp_class::McpClass>,
}

impl Permissions {
    /// No rules.
    pub fn new() -> Self {
        Self::default()
    }

    /// These permissions carrying `entries` as the person's description of their environment for
    /// the classifier of the auto mode (AUTO-5). They change no rule.
    #[must_use]
    pub fn with_auto_environment(mut self, entries: Vec<String>) -> Self {
        self.auto_environment = entries;
        self
    }

    /// These permissions carrying the capability classes the person declared (SERVERS-34). They
    /// change no rule.
    #[must_use]
    pub fn with_mcp_classes(mut self, classes: Vec<crate::mcp_class::McpClass>) -> Self {
        self.mcp_classes = classes;
        self
    }

    /// The class declared as `name`, where one is.
    pub(crate) fn mcp_class(&self, name: &str) -> Option<&crate::mcp_class::McpClass> {
        self.mcp_classes.iter().find(|class| class.name() == name)
    }

    /// The person's description of their environment, one entry each.
    pub fn auto_environment(&self) -> &[String] {
        &self.auto_environment
    }

    /// These permissions holding `values` as the register of private values (CRED-27).
    #[must_use]
    pub fn with_private_values(mut self, values: crate::private_values::PrivateValues) -> Self {
        self.private_values = values;
        self
    }

    /// The register of private values.
    pub fn private_values(&self) -> &crate::private_values::PrivateValues {
        &self.private_values
    }

    /// Read three lists of rule text, keeping what parsed and reporting what did not.
    ///
    /// A file with one unreadable rule still gets the rest. Refusing the lot would mean a typo in
    /// an allow rule took away a deny rule's protection, which is the wrong way round.
    pub fn parse(
        deny: &[String],
        ask: &[String],
        allow: &[String],
        anchors: &Anchors,
    ) -> (Self, Vec<Rejected>) {
        let mut rejected = Vec::new();
        let mut read = |texts: &[String], ruling: Ruling| -> Vec<Rule> {
            texts
                .iter()
                .filter_map(|text| match Rule::parse_in(text, anchors, ruling) {
                    Ok(rule) => {
                        // Kept and in force as written, and said, since it is not read as a typed
                        // line is and its writer may have meant it to be (PERM-5).
                        if let Some(reason) = rule.typed_unreadable {
                            rejected.push(Rejected::new(text, reason));
                        }
                        Some(rule)
                    }
                    Err(problem) => {
                        rejected.push(problem);
                        None
                    }
                })
                .collect()
        };
        let permissions = Self {
            deny: read(deny, Ruling::Deny),
            ask: read(ask, Ruling::Ask),
            allow: read(allow, Ruling::Allow),
            backslash_separates: anchors.backslash_separates,
            folds_case: anchors.folds_case,
            case_unknown: anchors.case_unknown,
            case: anchors.case.clone(),
            private_values: crate::private_values::PrivateValues::default(),
            auto_environment: Vec::new(),
            mcp_classes: Vec::new(),
        };
        (permissions, rejected)
    }

    /// Whether the rules in `deny` and `ask` are matched as on a volume that folds case: where it
    /// does, and where the answer could not be had. The rules in `allow` follow `folds_case` alone.
    fn restrictions_fold(&self) -> bool {
        self.folds_case || self.case_unknown
    }

    /// The case source where it is asked per directory, which patterns are then compared under one
    /// segment at a time, and `None` where it is fixed and the two bools decide.
    fn asked(&self) -> Option<CaseSource> {
        match self.case {
            CaseSource::Asked(_) => Some(self.case.clone()),
            CaseSource::Fixed(_) => None,
        }
    }

    /// Attach to each rule the reason the person gave for writing it (PERM-1).
    ///
    /// `reason_of` is asked about every rule in turn, by the list it is in (`deny`, `ask` or
    /// `allow`) and the text it was written as, and answers with the reason or `None`. Asked rather
    /// than passed in alongside the lists because which file wrote an entry is not this crate's to
    /// know, and only the person's own file's reason is theirs to show.
    ///
    /// Nothing in this crate reads what comes back. It is stored on the rule, handed to a report,
    /// and never matched, compared or branched on, so this cannot change what any rule decides.
    pub fn explain(&mut self, reason_of: impl Fn(&str, &str) -> Option<String>) {
        for (list, rules) in [
            ("deny", &mut self.deny),
            ("ask", &mut self.ask),
            ("allow", &mut self.allow),
        ] {
            for rule in rules.iter_mut() {
                rule.reason = reason_of(list, &rule.written);
            }
        }
    }

    /// The paths a definition's `writes:` line lets a delegate edit, read as `Edit` patterns on the
    /// terms of this host (DELEGATE-28).
    ///
    /// A pattern is read as an allow rule would be and nothing more: it is never consulted for a
    /// grant, only asked whether a path is inside it, by [`Permissions::permits_edit`]. A pattern
    /// that needs the home directory or the settings directory to mean anything is rejected,
    /// since a definition is not a settings file and has neither to resolve it against. The host's
    /// separators and case folding are this value's own, so a limit is spelled as the rules it is
    /// held beside.
    pub fn edit_limit(&self, patterns: &[String]) -> (Self, Vec<Rejected>) {
        let anchors = Anchors {
            backslash_separates: self.backslash_separates,
            folds_case: self.folds_case,
            case: self.case.clone(),
            ..Anchors::none()
        };
        let mut rejected = Vec::new();
        let allow = patterns
            .iter()
            .filter_map(
                |pattern| match Rule::parse(&format!("Edit({pattern})"), &anchors) {
                    Ok(rule) => Some(rule),
                    Err(problem) => {
                        rejected.push(Rejected {
                            text: pattern.clone(),
                            ..problem
                        });
                        None
                    }
                },
            )
            .collect();
        let limit = Self {
            allow,
            backslash_separates: anchors.backslash_separates,
            folds_case: anchors.folds_case,
            case: anchors.case.clone(),
            ..Self::default()
        };
        (limit, rejected)
    }

    /// Whether `path` is inside a limit [`Permissions::edit_limit`] read.
    ///
    /// A limit with no pattern left contains nothing. A path holding a `..` segment is outside
    /// every limit, since `docs/../src/a.rs` matches `docs/**` as written and names a file that is
    /// not under it.
    pub fn permits_edit(&self, path: &str) -> bool {
        let keyed = key_of(path, self.backslash_separates, self.folds_case);
        if segments_of(&keyed).contains(&"..") {
            return false;
        }
        self.for_path(Subject::Edit, path) == Decision::Ruled(Ruling::Allow)
    }

    /// These rules less every one that is not about a server's tool.
    ///
    /// A manifest run reads no rule of the session's, except for a call to a server's tool, which a
    /// plan makes through the function a turn's call goes through (MANIFEST-15). A rule about a file,
    /// a command or a fetch is dropped here, so a plan's other steps are decided as they were.
    #[must_use]
    pub fn only_mcp(&self) -> Self {
        let kept = |rules: &[Rule]| -> Vec<Rule> {
            rules
                .iter()
                .filter(|rule| rule.subject() == Subject::Mcp)
                .cloned()
                .collect()
        };
        Self {
            deny: kept(&self.deny),
            ask: kept(&self.ask),
            allow: kept(&self.allow),
            ..self.clone()
        }
    }

    /// Whether any rule was written at all.
    pub fn is_empty(&self) -> bool {
        self.deny.is_empty() && self.ask.is_empty() && self.allow.is_empty()
    }

    /// Whether any `deny` rule is about reading or writing a path.
    pub fn denies_any_path(&self) -> bool {
        self.deny
            .iter()
            .any(|rule| matches!(rule.subject, Subject::Read | Subject::Edit))
    }

    /// Whether any `deny` rule is about reading a path.
    pub fn denies_any_read(&self) -> bool {
        self.deny.iter().any(|rule| rule.subject == Subject::Read)
    }

    /// How many rules are in force, for a report.
    pub fn len(&self) -> usize {
        self.deny.len() + self.ask.len() + self.allow.len()
    }

    /// Have every `deny` and `ask` path rule cover the name its literal prefix reaches as well as
    /// the name it was written with (PERM-7).
    ///
    /// `land` is given that prefix as a gate holds a path, relative for a rule about the workspace
    /// and in full for any other, and answers with the name a gate would hold the place it reaches
    /// by once every link on the way is followed, or `None` where no link is on the way or where
    /// that cannot be told. Asked of the
    /// caller because following a link is I/O and this crate does none.
    ///
    /// `allow` rules are left as written, since a grant covers only the spelling approved (PERM-7).
    pub fn follow_links(&mut self, land: impl Fn(&str) -> Option<String>) {
        let asked = self.asked();
        // Asked, nothing is stored or keyed folded: the comparator folds a segment where its
        // directory does.
        let (backslash_separates, folds_case) = (
            self.backslash_separates,
            asked.is_none() && self.restrictions_fold(),
        );
        for rule in self.deny.iter_mut().chain(self.ask.iter_mut()) {
            rule.follow_links(&land, backslash_separates, folds_case, asked.as_ref());
        }
    }

    /// Have every `deny` and `ask` path rule written about a place above the workspace cover what
    /// it covers of the workspace under the workspace-relative name as well (PERM-7).
    ///
    /// `workspace` is the workspace's full path as the host spells it. A rule that restricts covers
    /// what is under the place it names, so `Read(~/**)` in a session opened in `~/proj` covers
    /// every file of the workspace, which the file tools ask about by its relative name. A rule
    /// about the workspace itself or a place inside it is spelled relative by [`Self::follow_links`],
    /// and an `allow` rule is left as written, since a grant covers only the spelling approved.
    ///
    /// A name of the workspace that is not UTF-8 reaches here as its lossy rendering, which can
    /// only make a rule cover one more name, never fewer.
    pub fn cover_workspace(&mut self, workspace: &str) {
        // The rules that restrict are stored folded wherever the volume could not be asked, so the
        // workspace is keyed and compared the same way, as `follow_links` and `copy_beneath` do.
        let asked = self.asked();
        let (backslash_separates, folds_case) = (
            self.backslash_separates,
            asked.is_none() && self.restrictions_fold(),
        );
        let segments = split(&key_of(workspace, backslash_separates, folds_case));
        for rule in self.deny.iter_mut().chain(self.ask.iter_mut()) {
            rule.cover_workspace(&segments, folds_case, asked.as_ref());
        }
    }

    /// Have every path rule written about a place under `from` cover the same place under `to`
    /// as well (CHECKOUT-9), as [`crate::trust::TrustMap::copy_beneath`] does for the trust map.
    ///
    /// Both are full paths, spelled as a gate holds one. A relative pattern needs no copy, since it
    /// is held against the root of whichever workspace asks. A rule is copied with the list it is
    /// in, an allow rule included, since the checkout is the same tree. The rules are the delegate's
    /// own copy, so the copies go when the delegate does.
    pub fn copy_beneath(&mut self, from: &str, to: &str) {
        // Each list is keyed as its rules are stored: the rules that restrict in the fold they are
        // matched in, which is the folding one where the answer could not be had, and the rules
        // that grant in the one the volume's answer gives.
        let keyed = |folds_case: bool| {
            (
                split(&key_of(from, self.backslash_separates, folds_case)),
                split(&key_of(to, self.backslash_separates, folds_case)),
            )
        };
        let asked = self.asked();
        let unfolded = asked.is_some();
        let (restricting_from, restricting_to) = keyed(!unfolded && self.restrictions_fold());
        let (granting_from, granting_to) = keyed(!unfolded && self.folds_case);
        // A rule that restricts is matched in the full fold where the volume folds case, as
        // `TrustStore::copy_beneath` copies a refusal, and a grant in the fold it is stored in.
        let restricting_folds = !unfolded && self.restrictions_fold();
        let granting_folds = !unfolded && self.folds_case;
        let restricting = self.deny.iter_mut().chain(self.ask.iter_mut());
        for rule in restricting {
            rule.copy_beneath(
                &restricting_from,
                &restricting_to,
                true,
                restricting_folds,
                asked.as_ref(),
            );
        }
        for rule in &mut self.allow {
            rule.copy_beneath(
                &granting_from,
                &granting_to,
                false,
                granting_folds,
                asked.as_ref(),
            );
        }
    }

    /// What the rules say about reading or editing `path`.
    ///
    /// Spelled from `/` before anything is matched against it, which is how the patterns were read,
    /// and a name rooted at a drive letter is keyed the way the trust map keys it, so it reads as
    /// the full path it is (PERM-3), on its drive whichever case the letter was written in. Here
    /// rather than at each gate, so a path reaches the rules one way whichever gate it came through
    /// and a gate added later cannot be the one that forgot.
    pub fn for_path(&self, subject: Subject, path: &str) -> Decision {
        decision_of(self.rule_for_path(subject, path))
    }

    /// The rule that decides [`Permissions::for_path`], and which list it is in.
    pub fn rule_for_path(&self, subject: Subject, path: &str) -> Option<(Ruling, &Rule)> {
        // Asked per directory, the path is keyed but not folded and each segment is compared with
        // the pattern's under the answer for its own directory.
        if let CaseSource::Asked(_) = self.case {
            let path = key_of(path, self.backslash_separates, false);
            return self.deciding(|rule, restricts| {
                rule.subject == subject
                    && rule.covers_path(&path, "", false, restricts, Some(&self.case))
            });
        }
        // The path is spelled for each list as that list's rules are stored: folded for the rules
        // that restrict wherever the answer could not be had, and as the volume's answer gives for
        // the rules that grant.
        let spelled = |folds_case: bool| {
            let path = key_of(path, self.backslash_separates, folds_case);
            let canonical = crate::trust::canonical_form(&path, folds_case).into_owned();
            (path, canonical)
        };
        let granting = spelled(self.folds_case);
        let restricting = match self.restrictions_fold() == self.folds_case {
            true => granting.clone(),
            false => spelled(true),
        };
        self.deciding(|rule, restricts| {
            let ((path, canonical), folds_case) = match restricts {
                true => (&restricting, self.restrictions_fold()),
                false => (&granting, self.folds_case),
            };
            rule.subject == subject
                && rule.covers_path(path, canonical, folds_case, restricts, None)
        })
    }

    /// What the rules say about running one stage: its program word, then its arguments, each one
    /// word as the compiler split them.
    ///
    /// The words and not a line, because a line loses where one word ends. `"ls /x"`, one program
    /// word naming a script at `ls /x`, would read as `ls` given `/x` (PERM-5).
    pub fn for_command<S: AsRef<str>>(&self, argv: &[S]) -> Decision {
        decision_of(self.rule_for_command(argv))
    }

    /// The rule that decides [`Permissions::for_command`] for one stage.
    pub fn rule_for_command<S: AsRef<str>>(&self, argv: &[S]) -> Option<(Ruling, &Rule)> {
        let words: Vec<&str> = argv.iter().map(|word| word.as_ref()).collect();
        let argv = stage_of(&words);
        // The stage as run is the only one an `allow` rule is matched against, as written. A list
        // that restricts is also matched against what is left after each leading wrapper
        // (PERM-20), and against each of those with the program word read as a host that ignores
        // its dots, spaces, stream suffix and `.exe`, `.com`, `.cmd` or `.bat` reads it (PERM-5).
        let mut stages = vec![words.clone()];
        stages.extend(wrapped_commands(&words));
        let mut read_as: Vec<Stage> = Vec::new();
        for (at, stage) in stages.iter().enumerate() {
            if at > 0 {
                read_as.push(stage_of(stage));
            }
            if let Some((program, rest)) = stage.split_first()
                && let Some(bare) = without_suffixes(program)
            {
                let mut bare_stage = vec![bare];
                bare_stage.extend_from_slice(rest);
                read_as.push(stage_of(&bare_stage));
            }
        }
        self.deciding(|rule, restricting| {
            rule.subject == Subject::Bash
                && (rule.covers_command(&argv, restricting)
                    || (restricting
                        && read_as
                            .iter()
                            .any(|inner| rule.covers_command(inner, restricting))))
        })
    }

    /// What the rules say about fetching from `host`.
    ///
    /// The host alone, never the path or the query: those are where a URL carries what somebody
    /// asked for, and a rule matching on them would be answering a different question each time.
    pub fn for_host(&self, host: &str) -> Decision {
        decision_of(self.rule_for_host(host))
    }

    /// The rule that decides [`Permissions::for_host`].
    pub fn rule_for_host(&self, host: &str) -> Option<(Ruling, &Rule)> {
        // A URL may spell one host several ways: a trailing dot, brackets, an address in another
        // notation or inside IPv6. The host is put in the form the rule was put in.
        let host = canonical_host(host);
        self.deciding(|rule, _| rule.subject == Subject::WebFetch && rule.covers_host(&host))
    }

    /// What the rules say about a web search.
    ///
    /// The family alone: a search carries no routing field a rule could be written against, so one
    /// `WebSearch` rule covers every search ([`Subject::WebSearch`]).
    pub fn for_search(&self) -> Decision {
        decision_of(self.rule_for_search())
    }

    /// The rule that decides [`Permissions::for_search`].
    pub fn rule_for_search(&self) -> Option<(Ruling, &Rule)> {
        self.deciding(|rule, _| rule.subject == Subject::WebSearch)
    }

    /// What the rules say about calling `tool` of the server declared as `alias`.
    ///
    /// The two names and never the arguments: the names are what a person typed and what a
    /// person was shown in a list they vouched for, and the arguments are what the planner wrote,
    /// in part from what it read, so a rule matching them would be the driver branching on
    /// content. SERVERS-7.
    pub fn for_mcp(&self, alias: &str, tool: &str) -> Decision {
        decision_of(self.rule_for_mcp(alias, tool))
    }

    /// The rule that decides [`Permissions::for_mcp`].
    pub fn rule_for_mcp(&self, alias: &str, tool: &str) -> Option<(Ruling, &Rule)> {
        self.deciding(|rule, _| rule.subject == Subject::Mcp && rule.covers_tool(alias, tool))
    }

    /// What the rules say about having a processor read an event held for the server declared as
    /// `alias`, asked the question named `question`.
    ///
    /// The two names and nothing an event holds: a server's alias is what a person typed, and the
    /// question's name is one of a closed set the driver wrote. A rule naming another server, or
    /// another question, decides nothing here (PERM-1).
    pub fn for_event(&self, alias: &str, question: &str) -> Decision {
        decision_of(self.rule_for_event(alias, question))
    }

    /// The rule that decides [`Permissions::for_event`].
    pub fn rule_for_event(&self, alias: &str, question: &str) -> Option<(Ruling, &Rule)> {
        self.deciding(|rule, _| rule.subject == Subject::Event && rule.covers_tool(alias, question))
    }

    /// What the rules say about running a whole pipeline.
    ///
    /// Each stage is judged on its own and the strictest answer wins, which is the same rule
    /// Claude Code applies to a command joined by `&&` or `|`: a rule must match every part for
    /// the whole to be allowed, and matching any part is enough to restrict it. A pipeline is that
    /// shape by construction here, so there is no command string to split and no chance of
    /// splitting it differently from the shell.
    ///
    /// An empty pipeline is unmatched: there is nothing to have an opinion about.
    pub fn for_pipeline<S: AsRef<str>>(&self, stages: &[Vec<S>]) -> Decision {
        if stages.is_empty() {
            return Decision::Unmatched;
        }
        let each: Vec<Decision> = stages.iter().map(|argv| self.for_command(argv)).collect();
        pipeline_decision(&each)
    }

    /// Deny, then ask, then allow, first match wins.
    ///
    /// The order is the whole of the precedence, and specificity does not enter into it: a broad
    /// deny beats a narrow allow, so a deny rule cannot carry exceptions. That is what makes a
    /// deny rule readable as a statement about what will not happen.
    fn deciding(&self, matches: impl Fn(&Rule, bool) -> bool) -> Option<(Ruling, &Rule)> {
        let denied = self.deny.iter().find(|rule| matches(rule, true));
        let asked = self.ask.iter().find(|rule| matches(rule, true));
        let allowed = self.allow.iter().find(|rule| matches(rule, false));
        let ruling = ruling_of(denied.is_some(), asked.is_some(), allowed.is_some())?;
        let rule = match ruling {
            Ruling::Deny => denied,
            Ruling::Ask => asked,
            Ruling::Allow => allowed,
        }?;
        Some((ruling, rule))
    }
}

/// Which list decides, given which lists hold a rule that matches: deny, then ask, then allow.
///
/// The order is the whole of the precedence. A matching deny decides whatever else matches, and an
/// allow decides only where neither restricting list holds a match.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::ruling_of(denied, asked, allowed),
))]
fn ruling_of(denied: bool, asked: bool, allowed: bool) -> Option<Ruling> {
    if denied {
        return Some(Ruling::Deny);
    }
    if asked {
        return Some(Ruling::Ask);
    }
    if allowed {
        return Some(Ruling::Allow);
    }
    None
}

/// Whether `pattern` covers `path`: it names the path, or it restricts and names one of the path's
/// prefixes, starting from the empty prefix, which is the root the path is held under, so
/// `Read(./)` in `deny` covers every path under the workspace (PERM-3). A pattern that grants
/// covers the place it names and no more.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (spec_names_prefix(*pattern, path@, path@.len() as int, restricting, *case) || (
        restricting && exists|end: int|
            0 <= end < path@.len() && #[trigger] spec_names_prefix(
                *pattern,
                path@,
                end,
                restricting,
                *case,
            ))),
))]
fn names_it_or_above(
    pattern: &PathPattern,
    path: &[&str],
    restricting: bool,
    case: &SegmentCase,
) -> bool {
    if names_prefix(pattern, path, path.len(), restricting, case) {
        return true;
    }
    // A line of its own, so the mutations in verify/mutations.txt can rewrite it.
    let grants = !restricting;
    if grants {
        return false;
    }
    let mut end = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            end <= path.len(),
            restricting,
            forall|at: int|
                0 <= at < end ==> !#[trigger] spec_names_prefix(
                    *pattern,
                    path@,
                    at,
                    restricting,
                    *case,
                ),
        decreases path.len() - end,
    ))]
    while end < path.len() {
        if names_prefix(pattern, path, end, restricting, case) {
            return true;
        }
        end += 1;
    }
    false
}

// A path pattern and how its segments are compared, which Verus reads as opaque, and whether the
// pattern names a path's first `end` segments. `PathPattern::names` matches wildcards and case,
// which Verus does not read, so that is uninterpreted and `names_prefix` is assumed to answer it.
#[cfg(verus_keep_ghost)]
verus! {
#[verifier::external_type_specification]
#[verifier::external_body]
struct ExPathPattern(PathPattern);

#[verifier::external_type_specification]
#[verifier::external_body]
struct ExSegmentCase<'a>(SegmentCase<'a>);

uninterp spec fn spec_names_prefix(
    pattern: PathPattern,
    path: Seq<&str>,
    end: int,
    restricting: bool,
    case: SegmentCase,
) -> bool;
}

/// Whether `pattern` names the first `end` segments of `path`, which it slices to them.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        end <= path.len(),
    ensures
        r == spec_names_prefix(*pattern, path@, end as int, restricting, *case),
))]
fn names_prefix(
    pattern: &PathPattern,
    path: &[&str],
    end: usize,
    restricting: bool,
    case: &SegmentCase,
) -> bool {
    pattern.names(&path[..end], restricting, case)
}

/// What the rules say about a pipeline, from what they say about each stage.
///
/// Restricting any stage restricts the pipeline: an unwanted program in the middle is still an
/// unwanted program, and a deny anywhere beats an ask anywhere. Granting needs every stage granted:
/// one stage nobody wrote a rule for is a program nobody has answered for, and it is what the next
/// stage reads. An empty pipeline is unmatched.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::pipeline_decision(each@),
))]
fn pipeline_decision(each: &[Decision]) -> Decision {
    if each.is_empty() {
        return Decision::Unmatched;
    }
    let mut denied = false;
    let mut asked = false;
    let mut all_allowed = true;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= each.len(),
            denied == crate::spec::some_stage_is(
                each@.take(at as int),
                Decision::Ruled(Ruling::Deny),
            ),
            asked == crate::spec::some_stage_is(
                each@.take(at as int),
                Decision::Ruled(Ruling::Ask),
            ),
            all_allowed == crate::spec::every_stage_is(
                each@.take(at as int),
                Decision::Ruled(Ruling::Allow),
            ),
        decreases each.len() - at,
    ))]
    while at < each.len() {
        #[cfg(verus_keep_ghost)]
        proof! {
            crate::spec::a_stage_more_is_one_more_stage(each@, at as int);
        }
        let stage = each[at];
        denied = denied || stage == Decision::Ruled(Ruling::Deny);
        asked = asked || stage == Decision::Ruled(Ruling::Ask);
        all_allowed = all_allowed && stage == Decision::Ruled(Ruling::Allow);
        at += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(each@.take(each.len() as int) == each@);
    }
    if denied {
        return Decision::Ruled(Ruling::Deny);
    }
    if asked {
        return Decision::Ruled(Ruling::Ask);
    }
    if all_allowed {
        return Decision::Ruled(Ruling::Allow);
    }
    Decision::Unmatched
}

/// What a deciding rule, or the lack of one, comes to.
fn decision_of(deciding: Option<(Ruling, &Rule)>) -> Decision {
    match deciding {
        Some((ruling, _)) => Decision::Ruled(ruling),
        None => Decision::Unmatched,
    }
}

/// Whether `name`, a host in its one form ([`canonical_host`]), is a name a URL could hold.
///
/// Labels of letters, digits, `-` and `_`, none of them empty. A domain holding a scheme, a port,
/// a path, a space or a second trailing dot names no host a fetch reaches, so a rule spelled that
/// way would cover nothing and read as protection that is not there. A character outside ASCII is
/// kept where it is a letter or a digit ([`char::is_alphanumeric`]), so `bücher.example` is a
/// name, and the rule also covers its ASCII form `xn--bcher-kva.example`. Any other character
/// outside ASCII, such as a no-break space, an ideographic full stop (U+3002), a fullwidth colon
/// (U+FF1A) or a zero-width space, is no part of a name the rule could be compared in, so the
/// domain is not a host.
fn is_host_name(name: &str) -> bool {
    name.split('.').all(|label| {
        !label.is_empty()
            && label.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || c == '-'
                    || c == '_'
                    || (!c.is_ascii() && c.is_alphanumeric())
            })
    })
}

/// Read an `Mcp` specifier: `alias` for every tool of a server, `alias:tool` for one of them.
///
/// Each half is held to what an alias and a tool word may be, letters, digits, `-` and `_`, with
/// an alias starting on a letter or a digit. Anything else names nothing that could ever be
/// called, `weather:get_*` included, since the names are matched whole: kept, a deny rule like that
/// would read as protection that is not there, so it is refused where it is read.
fn tool_pattern(specifier: &str) -> Option<Pattern> {
    server_and_tool(specifier).map(|(server, tool)| match tool {
        None => Pattern::Server(server.to_string()),
        Some(tool) => Pattern::Tool(server.to_string(), tool.to_string()),
    })
}

/// Whether `text` is spelled as a server's tool word is, letters, digits, `-` and `_`.
pub(crate) fn is_a_tool_word(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// The server and the tool an `Mcp` specifier or a class entry names, with no tool for every tool
/// of the server, and `None` where it names neither.
pub(crate) fn server_and_tool(specifier: &str) -> Option<(&str, Option<&str>)> {
    let alias =
        |text: &str| is_a_tool_word(text) && text.starts_with(|c: char| c.is_ascii_alphanumeric());
    match specifier.split_once(':') {
        None => alias(specifier).then_some((specifier, None)),
        Some((server, "*")) => alias(server).then_some((server, None)),
        Some((server, tool)) => {
            (alias(server) && is_a_tool_word(tool)).then_some((server, Some(tool)))
        }
    }
}

/// Read an `Event` specifier: `alias:question`, with `question` one of the closed set of
/// [`crate::processor::EventQuestion`], and for a rule that restricts also `alias` and `alias:*`,
/// which cover every question of the server. A rule that grants has to name the question, so no
/// allow rule reads an event of a server for any question the driver may add later.
fn event_pattern(specifier: &str, ruling: Ruling) -> Option<Pattern> {
    match tool_pattern(specifier)? {
        Pattern::Tool(server, question) => crate::processor::EventQuestion::parse(&question)
            .map(|_| Pattern::Tool(server, question)),
        Pattern::Server(server) => (ruling != Ruling::Allow).then_some(Pattern::Server(server)),
        _ => None,
    }
}

/// Read a path specifier, resolving the anchor it was written with.
///
/// The four shapes Claude Code has, which differ only in where they start from:
/// `//x` the filesystem root, `~/x` the home directory, `/x` the directory the settings file sits
/// in, and `x` or `./x` the workspace. Where a backslash separates there is a fifth, `D:\x`, a full
/// path spelled the way the host spells one.
///
/// Spelled from `/` first, on the same terms as the path it will be matched against: somebody
/// writing a rule on a host that separates with a backslash writes the separator their own shell
/// and their own file manager use, and a pattern kept as they wrote it would be one segment while
/// the path it names is several. The anchors are read after the respelling, so `~\x` anchors where
/// `~/x` does. A path specifier alone: a command pattern is matched against argv, where a
/// backslash is an argument's own byte on every host.
///
/// A pattern is stored folded where the volume folds case, since the path arrives folded at match
/// time and both sides have to be in the one spelling.
///
/// A name rooted at a drive letter is keyed the way [`Permissions::for_path`] keys the path, both
/// as the directory a `~/` or `/` pattern is anchored at and as a specifier written without `//`,
/// since the host spells a full path that way and the path it names reads as one.
///
/// A `..` in the pattern is resolved here, against the place its anchor names, so a rule is held in
/// the form a call's path is (TRUST-10): `Read(../sib/.env)` in a session at `/home/someone/proj` is
/// the full path `/home/someone/sib/.env`. One that climbs above the top of the file system, or that
/// follows a segment holding a wildcard, whose parent is not one place, is reported
/// ([`Unreadable::Climbs`]). A relative pattern that climbs out of the workspace is kept as written
/// where the caller named no workspace, which only a caller whose rules decide nothing does.
fn path_pattern(specifier: &str, anchors: &Anchors, literal: bool) -> Result<Pattern, Unreadable> {
    use crate::spelling::{to_key, to_slash};
    let backslash_separates = anchors.backslash_separates;
    let rooted = |key: &str| {
        let key = fold(
            &drive_in_upper_case(key, backslash_separates),
            anchors.folds_case,
        );
        let pattern = PathPattern::rooted(&key, literal)?;
        // `D:/..` is `D:/` itself, so a `..` that takes out the drive names no place of this rule.
        let drive = split(&key).into_iter().next().filter(|first| {
            backslash_separates
                && matches!(first.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
        });
        match drive {
            Some(drive) if pattern.segments.first() != Some(&drive) => Err(Unreadable::Climbs),
            _ => Ok(Pattern::Absolute(pattern)),
        }
    };
    let specifier = &*to_slash(specifier, backslash_separates);
    if specifier.starts_with("//") {
        return rooted(&specifier[1..]);
    }
    if let Some(rest) = specifier.strip_prefix("~/") {
        let home = to_key(
            anchors.home.as_deref().ok_or(Unreadable::Unanchored)?,
            backslash_separates,
        );
        return rooted(&join(&home, rest));
    }
    if let Some(rest) = specifier.strip_prefix('/') {
        let base = to_key(
            anchors
                .settings_dir
                .as_deref()
                .ok_or(Unreadable::Unanchored)?,
            backslash_separates,
        );
        return rooted(&join(&base, rest));
    }
    let keyed = to_key(specifier, backslash_separates);
    if is_absolute_key(&keyed) {
        return rooted(&keyed);
    }
    // Decided on the specifier as written: `./x` says where it starts, and only a specifier with
    // no slash in it is a name that matches at any depth. A pattern holding `..` is not a name
    // either: it says where it starts as `./x` does.
    let dotted = specifier.strip_prefix("./");
    let rest = dotted.unwrap_or(specifier);
    let holds_dots = rest.split('/').any(|segment| segment == "..");
    let (climbs, below) = resolve_dots(split(&fold(rest, anchors.folds_case)), literal)?;
    let mut segments = vec!["..".to_string(); climbs];
    if climbs > 0
        && let Some(workspace) = anchors.workspace.as_deref()
    {
        return rooted(&join(&to_key(workspace, backslash_separates), rest));
    }
    segments.extend(below);
    Ok(Pattern::Relative(PathPattern::relative(
        &segments.join("/"),
        dotted.is_some() || holds_dots,
        literal,
    )))
}

/// `segments` with each `..` taken out together with the segment before it, and the number of `..`
/// that had nothing before them to take out, which climb out of wherever the pattern starts.
///
/// A `..` after a segment holding a wildcard is not resolvable, since the parent of `*` is not one
/// place, so the pattern is reported. In a quoted pattern a `*` is an ordinary character and the
/// segment is a name.
fn resolve_dots(segments: Vec<String>, literal: bool) -> Result<(usize, Vec<String>), Unreadable> {
    let mut kept: Vec<String> = Vec::new();
    let mut climbs = 0;
    for segment in segments {
        if segment != ".." {
            kept.push(segment);
            continue;
        }
        match kept.pop() {
            Some(parent) if !literal && parent.contains('*') => return Err(Unreadable::Climbs),
            Some(_) => {}
            None => climbs += 1,
        }
    }
    Ok((climbs, kept))
}

/// The name between the double quotes of a path specifier written as one, or `None` for a
/// specifier that is not (PERM-3). Quoted is a quote at each end of the specifier as written, so
/// padding outside the quotes leaves it unquoted. One pair is removed and what is inside is the
/// name, quotes included.
fn quoted_name(specifier: &str) -> Option<&str> {
    specifier
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
}

/// `path` spelled as the rules match one: `/`-separated, its drive letter in upper case, and folded
/// where the volume folds case. One spelling for a path a gate asks about and a name a link lands on.
fn key_of(path: &str, backslash_separates: bool, folds_case: bool) -> String {
    let keyed = crate::spelling::to_key(path, backslash_separates);
    fold(
        &drive_in_upper_case(&keyed, backslash_separates),
        folds_case,
    )
}

/// `key` with the drive letter it is rooted at in upper case, where a backslash separates.
///
/// That host never tells `d:` from `D:`, whatever it does with the rest of a name, so a rule and a
/// path that differ only there are about one drive. Where a slash is the only separator `/d:` is a
/// directory like any other, and its name is kept as written.
fn drive_in_upper_case(key: &str, backslash_separates: bool) -> std::borrow::Cow<'_, str> {
    let bytes = key.as_bytes();
    let rooted_at_a_lower_case_drive = backslash_separates
        && bytes.first() == Some(&b'/')
        && bytes.get(1).is_some_and(u8::is_ascii_lowercase)
        && bytes.get(2) == Some(&b':')
        && matches!(bytes.get(3), None | Some(b'/'));
    if !rooted_at_a_lower_case_drive {
        return std::borrow::Cow::Borrowed(key);
    }
    let mut folded = key.to_string();
    folded[1..2].make_ascii_uppercase();
    std::borrow::Cow::Owned(folded)
}

/// Join two path pieces with a single slash, whatever slashes they came with.
fn join(base: &str, rest: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        rest.trim_start_matches('/')
    )
}

impl PathPattern {
    /// A pattern that starts where it says it starts, so it never floats. One that climbs above
    /// the top of the file system names no place and is reported.
    fn rooted(pattern: &str, literal: bool) -> Result<Self, Unreadable> {
        let (climbs, segments) = resolve_dots(split(pattern), literal)?;
        if climbs > 0 {
            return Err(Unreadable::Climbs);
        }
        Ok(Self {
            segments,
            floats_when_restricting: false,
            literal,
            anywhere: false,
        })
    }

    /// A workspace-relative pattern.
    ///
    /// Two gitignore properties decide the depth. A pattern with no slash in it is a name and
    /// matches at any depth, in every list, so `Read(.env)` and `Read(**/.env)` are one rule. A
    /// pattern whose first segment is a plain name and which has more after it is the case Claude
    /// Code treats asymmetrically, and `floats_when_restricting` carries that.
    ///
    /// `dotted` is whether the specifier was written `./x`, which starts at the top of the
    /// workspace however many segments it has: it is not a name, so it neither floats to any depth
    /// nor reaches a nested copy where it restricts.
    fn relative(pattern: &str, dotted: bool, literal: bool) -> Self {
        let segments = split(pattern);
        let is_a_bare_name = segments.len() == 1 && !dotted;
        let starts_at_a_named_segment = segments
            .first()
            .is_some_and(|first| literal || (first != "**" && !first.contains('*')));
        Self {
            floats_when_restricting: !is_a_bare_name && !dotted && starts_at_a_named_segment,
            literal,
            anywhere: literal && is_a_bare_name,
            segments: if is_a_bare_name && !literal {
                // A name matches at any depth, which is a leading `**` and nothing else.
                let mut floated = vec!["**".to_string()];
                floated.extend(segments);
                floated
            } else {
                segments
            },
        }
    }

    fn is_ascii(&self) -> bool {
        self.segments.iter().all(|segment| segment.is_ascii())
    }

    /// This pattern with each segment in the form every canonically equivalent spelling shares,
    /// reached the way [`crate::trust::canonical_form`] reaches it for the path it is matched
    /// against. A `*` composes with nothing, so the segments keep their wildcards.
    fn canonical(&self, folds_case: bool) -> Self {
        Self {
            segments: self
                .segments
                .iter()
                .map(|segment| crate::trust::canonical_form(segment, folds_case).into_owned())
                .collect(),
            floats_when_restricting: self.floats_when_restricting,
            literal: self.literal,
            anywhere: self.anywhere,
        }
    }

    /// Whether this pattern covers `path`, already split into segments.
    ///
    /// A pattern that restricts covers what is under the place it names as well as the place, as a
    /// trailing `/**` does and as a walk that does not descend into a covered directory assumes
    /// (PERM-3). A pattern that grants covers the place it names and no more.
    ///
    /// The search for a covered ancestor starts at the empty prefix, which is the root the path is
    /// held under. A pattern with no segments names that root, so `Read(./)` and `Read(//)` cover
    /// every path under it and not the root alone.
    fn matches(&self, path: &[&str], restricting: bool, case: &SegmentCase) -> bool {
        names_it_or_above(self, path, restricting, case)
    }

    /// The patterns, spelled relative to the workspace, that cover the part of the workspace this
    /// absolute pattern covers, for a pattern whose literal prefix is shorter than the workspace's
    /// path (PERM-7).
    ///
    /// `workspace` is the segments of the workspace's full path, keyed as a path is matched. Each
    /// is taken against the pattern as a path's segments are, with `**` free to take any number of
    /// them. `~/**` in `~/proj` gives `**`, and `~/*/secrets/**` gives `secrets/**`. A pattern
    /// that restricts covers what is under the place it names, so one that has taken every segment
    /// it has while the workspace has segments left covers the whole workspace and gives `**`. A
    /// pattern the workspace's segments do not fit gives nothing. A pattern whose literal prefix
    /// reaches the workspace or goes below it gives nothing here: that is the place
    /// [`Rule::follow_links`] already spells relative to the workspace.
    fn within_workspace(
        &self,
        workspace: &[String],
        folds_case: bool,
        asked: Option<&CaseSource>,
    ) -> Vec<PathPattern> {
        let wild = |segment: &str| !self.literal && segment == "**";
        let literal_prefix = self
            .segments
            .iter()
            .take_while(|segment| self.literal || !segment.contains('*'))
            .count();
        if literal_prefix >= workspace.len() {
            return Vec::new();
        }
        // Names are compared as written and in the one form every canonically equivalent
        // spelling shares, since a rule that restricts is matched both ways.
        let names: Vec<&str> = workspace.iter().map(String::as_str).collect();
        let fits = |segment: &str, name: &str, at: usize| {
            if let Some(source) = asked {
                // The pattern is as written and the workspace unfolded: a segment fits where it
                // does under the answer for the directory the workspace's segment is in.
                return SegmentCase::asked(source, true, true).covers(
                    segment,
                    &names,
                    at,
                    !self.literal,
                );
            }
            let equal = |segment: &str, name: &str| match self.literal {
                true => segment == name,
                false => wildcard_matches(segment, name),
            };
            equal(segment, name)
                || equal(
                    &crate::trust::canonical_form(segment, folds_case),
                    &crate::trust::canonical_form(name, folds_case),
                )
        };
        // Positions in the segments, each the pattern left once the names so far are taken.
        let settled = |states: &[usize]| {
            let mut all = states.to_vec();
            let mut at = 0;
            while at < all.len() {
                let next = all[at] + 1;
                if self.segments.get(all[at]).is_some_and(|s| wild(s)) && !all.contains(&next) {
                    all.push(next);
                }
                at += 1;
            }
            all
        };
        let covers_everything = |states: &[usize]| settled(states).contains(&self.segments.len());
        let everything = || {
            vec![PathPattern {
                segments: vec!["**".to_string()],
                floats_when_restricting: false,
                literal: false,
                anywhere: false,
            }]
        };
        let mut states = vec![0];
        for (at, name) in workspace.iter().enumerate() {
            if covers_everything(&states) {
                return everything();
            }
            let mut next = Vec::new();
            for position in settled(&states) {
                let Some(segment) = self.segments.get(position) else {
                    continue;
                };
                let after = match wild(segment) {
                    true => position,
                    false if fits(segment, name, at) => position + 1,
                    false => continue,
                };
                if !next.contains(&after) {
                    next.push(after);
                }
            }
            if next.is_empty() {
                return Vec::new();
            }
            states = next;
        }
        if covers_everything(&states) {
            return everything();
        }
        states
            .into_iter()
            .map(|position| PathPattern {
                segments: self.segments[position..].to_vec(),
                floats_when_restricting: false,
                literal: self.literal,
                anywhere: false,
            })
            .collect()
    }

    /// Whether this pattern names `path` itself.
    fn names(&self, path: &[&str], restricting: bool, case: &SegmentCase) -> bool {
        if self.literal {
            let from = path.len().saturating_sub(self.segments.len());
            let ends_with = path.len() >= self.segments.len()
                && self
                    .segments
                    .iter()
                    .enumerate()
                    .all(|(at, name)| case.covers(name, path, from + at, false));
            let at_any_depth = self.anywhere || (restricting && self.floats_when_restricting);
            return ends_with && (at_any_depth || path.len() == self.segments.len());
        }
        if segments_match(&self.segments, path, case) {
            return true;
        }
        // A restricting rule also catches the nested copy of a directory it named.
        if restricting && self.floats_when_restricting {
            let mut floated = vec!["**".to_string()];
            floated.extend(self.segments.iter().cloned());
            return segments_match(&floated, path, case);
        }
        false
    }
}

/// Split a path or pattern into segments, dropping the empties a leading or doubled slash leaves.
fn split(text: &str) -> Vec<String> {
    text.split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .map(str::to_string)
        .collect()
}

/// The same, borrowing, for the path being tested.
fn segments_of(path: &str) -> Vec<&str> {
    path.split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect()
}

/// Fold a path or a pattern's letter case, one segment at a time, where `folds` says the volume
/// holds two spellings that differ only in case as one file.
///
/// There a planner's `.ENV` opens the same file as the `.env` a deny rule names, so both sides of
/// a match are folded before they are compared, upper case first as
/// [`fold_simple`](crate::trust::fold_simple) does. Folding segment-wise leaves the separators, and
/// with them the anchor and relative/absolute logic and the `*` and `**` semantics, exactly as
/// they were. Nothing is folded where the volume keeps the spellings apart, since there it would
/// make one rule cover another file.
///
/// A letter whose upper or lower case is more than one character, such as `ß`, is left as it is:
/// NTFS holds `claß.md` and `class.md` apart and APFS opens one as the other, and the rules are not
/// told which. The key is the one a grant is matched in, so a grant reaches only the spellings
/// [`fold_simple`](crate::trust::fold_simple) joins, which includes pairs NTFS holds apart
/// (TRUST-2, Known costs). A rule that restricts is also matched in the full fold
/// ([`Pattern::canonical`]), so it covers both spellings.
fn fold(path: &str, folds: bool) -> String {
    if !folds {
        return path.to_string();
    }
    path.split('/')
        .map(crate::trust::fold_simple)
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `segments` start with `from`. A rule that restricts compares each segment in the form
/// every canonically equivalent spelling shares, with case folded in full where `folds_case` says
/// so, as [`PathPattern::canonical`] does for a path (PERM-7). A rule that grants compares byte for
/// byte, since a grant is matched as written and a copy for a spelling it does not cover would
/// grant a place nobody approved.
///
/// Both are keyed, so each segment is already in the fold a grant is matched in, and the form is
/// taken from there as [`PathPattern::canonical`] takes it for a path.
fn is_under(
    segments: &[String],
    from: &[String],
    restricting: bool,
    folds_case: bool,
    asked: Option<&CaseSource>,
) -> bool {
    // Asked, both are as written and each segment of `from` is compared with the pattern's under
    // the answer for the directory above it (`from` is a full path).
    if let Some(source) = asked {
        let names: Vec<&str> = from.iter().map(String::as_str).collect();
        let case = SegmentCase::asked(source, true, restricting);
        return segments.len() >= from.len()
            && segments
                .iter()
                .enumerate()
                .take(from.len())
                .all(|(at, segment)| case.covers(segment, &names, at, false));
    }
    starts_under(segments, from, restricting, folds_case)
}

/// [`is_under`] where no source is asked: whether `segments` start with `from`, a segment that
/// restricts compared in its canonical form as well as its bytes, and one that grants in its bytes
/// alone.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::starts_under(segments@, from@, restricting, folds_case),
))]
fn starts_under(segments: &[String], from: &[String], restricting: bool, folds_case: bool) -> bool {
    if segments.len() < from.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= from.len(),
            from.len() <= segments.len(),
            forall|before: int| 0 <= before < at ==> crate::spec::same_segment(
                #[trigger] segments@[before]@,
                from@[before]@,
                restricting,
                folds_case,
            ),
        decreases from.len() - at,
    ))]
    while at < from.len() {
        let same = crate::compare::same_text(segments[at].as_str(), from[at].as_str());
        // A line of its own, so the mutations in verify/mutations.txt can rewrite it. Asked only
        // where the bytes differ, since the canonical form allocates and folds both spellings.
        let equivalent = !same && restricting && same_form(&segments[at], &from[at], folds_case);
        if !same && !equivalent {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether two segments share the canonical form [`crate::trust::canonical_form`] gives them.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::same_form(a@, b@, folds_case),
))]
fn same_form(a: &str, b: &str, folds_case: bool) -> bool {
    crate::trust::canonical_form(a, folds_case) == crate::trust::canonical_form(b, folds_case)
}

/// How one segment of a pattern is compared with one segment of a path.
///
/// Without a source the segments are compared byte for byte, which is what a path folded to match
/// a pattern stored folded needs (a fixed answer). With one, the pattern is as written and the
/// answer for the directory the path segment is looked up in decides whether a difference of case
/// alone is a difference.
#[derive(Clone, Copy)]
struct SegmentCase<'a> {
    source: Option<&'a CaseSource>,
    /// Whether the path is absolute, which is how the directory is spelled to the source.
    absolute: bool,
    /// Whether the rule is in `deny` or `ask`, which fold where the answer may fold, rather than
    /// in `allow`, which folds only where the answer is known to.
    restricting: bool,
}

impl<'a> SegmentCase<'a> {
    /// Segments compared byte for byte.
    fn exact() -> Self {
        Self {
            source: None,
            absolute: false,
            restricting: false,
        }
    }

    /// Segments compared under the answer `source` gives for each directory.
    fn asked(source: &'a CaseSource, absolute: bool, restricting: bool) -> Self {
        Self {
            source: Some(source),
            absolute,
            restricting,
        }
    }

    /// The directory `path[at]` is looked up in, as a path spells it to the source.
    fn directory(&self, path: &[&str], at: usize) -> String {
        let joined = path[..at].join("/");
        match self.absolute {
            true => format!("/{joined}"),
            false => joined,
        }
    }

    /// Whether the pattern segment `pattern` covers `path[at]`, where `wild` says a `*` in it
    /// stands for any text.
    ///
    /// Equal bytes match and nothing is asked. Otherwise the segments are compared folded, and
    /// only where that makes them equal is the source asked, once, about the directory of
    /// `path[at]`. A restricting rule also matches a canonically equivalent spelling without
    /// asking (PERM-7), and matches a case fold of it where the answer restricts. A rule that
    /// grants matches a fold of the one letter to one letter kind where the answer folds.
    fn covers(&self, pattern: &str, path: &[&str], at: usize, wild: bool) -> bool {
        let equal = |pattern: &str, text: &str| match wild {
            true => wildcard_matches(pattern, text),
            false => pattern == text,
        };
        let text = path[at];
        if equal(pattern, text) {
            return true;
        }
        let Some(source) = self.source else {
            return false;
        };
        if self.restricting {
            if !(pattern.is_ascii() && text.is_ascii())
                && equal(
                    &crate::trust::canonical_form(pattern, false),
                    &crate::trust::canonical_form(text, false),
                )
            {
                return true;
            }
            return equal(
                &crate::trust::canonical_form(pattern, true),
                &crate::trust::canonical_form(text, true),
            ) && source.folding_in(&self.directory(path, at)).restricts();
        }
        equal(
            &crate::trust::fold_simple(pattern),
            &crate::trust::fold_simple(text),
        ) && source.folding_in(&self.directory(path, at)).folds()
    }
}

/// Whether a pattern's segments cover a path's, with `**` crossing directories and `*` not.
///
/// Iterative, with one remembered `**` to fall back to, so a pattern full of stars costs time in
/// the length of the path rather than exponentially in the number of them. A pattern arrives from
/// a settings file, which is the user's own, but a matcher that can be made to hang is worth not
/// writing whoever supplies the input.
///
/// A trailing `**` matches the directory it hangs off as well as everything under it, which is
/// what makes `Edit(src/**)` cover `src` itself.
fn segments_match(pattern: &[String], path: &[&str], case: &SegmentCase) -> bool {
    let mut p = 0;
    let mut s = 0;
    // Where to resume from if a `**` turns out to have swallowed too little.
    let mut star: Option<(usize, usize)> = None;

    while s < path.len() {
        match pattern.get(p) {
            Some(segment) if segment == "**" => {
                star = Some((p, s));
                p += 1;
            }
            Some(segment) if case.covers(segment, path, s, true) => {
                p += 1;
                s += 1;
            }
            _ => match star {
                // Let the last `**` take one more segment and try again.
                Some((star_p, star_s)) => {
                    p = star_p + 1;
                    s = star_s + 1;
                    star = Some((star_p, s));
                }
                None => return false,
            },
        }
    }

    // Trailing `**`s match the nothing that is left, which is what makes `src/**` cover `src`.
    pattern[p..].iter().all(|segment| segment == "**")
}

/// Whether one pattern segment covers one path segment, `*` standing in for any text within it.
fn wildcard_matches(pattern: &str, text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    starred_matches(pattern, &text, |c, t| c == *t)
}

/// Whether `pattern` covers `text`, `*` standing in for any run of it and every other character
/// covering what `covers` says it does.
///
/// Two pointers with a single remembered star, for the same reason as [`segments_match`]: no
/// recursion, and no pattern that costs more than the product of the two lengths.
fn starred_matches<T>(pattern: &str, text: &[T], covers: impl Fn(char, &T) -> bool) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let mut p = 0;
    let mut t = 0;
    let mut star: Option<(usize, usize)> = None;

    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(c) if covers(*c, &text[t]) => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((star_p, star_t)) => {
                    p = star_p + 1;
                    t = star_t + 1;
                    star = Some((star_p, t));
                }
                None => return false,
            },
        }
    }

    pattern[p..].iter().all(|c| *c == '*')
}

/// Read a command specifier, normalising the one spelling that is a synonym.
///
/// `ls:*` is Claude Code's other way of writing a trailing wildcard, recognised only at the end:
/// a colon anywhere else is a literal, so `git:* push` matches a command with a colon in it and
/// not a git subcommand.
fn command_pattern(specifier: &str) -> String {
    match specifier.strip_suffix(":*") {
        Some(head) => format!("{head} *"),
        None => specifier.to_string(),
    }
}

/// A command specifier read as a typed line is, with its quoting resolved.
///
/// The rule is written the way a line is typed, and a stage's argv is what that line compiled to,
/// so `Bash(sh -c "*")` and `Bash(git\ push *)` are about the words `sh`, `-c` and anything, and
/// `git push` and anything. What is resolved is what the line compiler resolves
/// (`crates/agent/src/cmdline.rs`): whitespace outside quotes ends a word and a run of it is one
/// gap, single quotes keep every character, double quotes keep every character except that a
/// backslash before `"`, `\`, `$` or a backtick is that character, and a backslash outside quotes
/// is the character after it. The words are joined by one space, which in a rule that restricts
/// covers a gap and a space inside a word alike (PERM-5), so a quoted word holding a space is
/// covered whether the stage has it as one word or as two.
///
/// A `*` keeps its meaning wherever it stands, quoted or not: the rule covers more than the line
/// the quotes spelled, which is the direction a rule that restricts may err in (PERM-4). A
/// quote that is never closed and a backslash with nothing after it are what the line compiler
/// refuses, so no line is a reading of them.
fn typed_line(specifier: &str) -> Result<String, Unreadable> {
    let mut out = String::new();
    let mut chars = specifier.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next() {
                    Some('\'') => break,
                    Some(c) => out.push(c),
                    None => return Err(Unreadable::UnclosedQuote),
                }
            },
            '"' => loop {
                match chars.next() {
                    Some('"') => break,
                    Some('\\') => match chars.next() {
                        Some(c @ ('"' | '\\' | '$' | '`')) => out.push(c),
                        Some(c) => {
                            out.push('\\');
                            out.push(c);
                        }
                        None => return Err(Unreadable::UnclosedQuote),
                    },
                    Some(c) => out.push(c),
                    None => return Err(Unreadable::UnclosedQuote),
                }
            },
            '\\' => match chars.next() {
                Some(c) => out.push(c),
                None => return Err(Unreadable::TrailingBackslash),
            },
            c if c.is_whitespace() => {
                while chars.next_if(|next| next.is_whitespace()).is_some() {}
                out.push(' ');
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// [`command_pattern`] for a line [`typed_line`] read: a trailing `:*` is a trailing ` *`, with the
/// space a person typed before it taken as the same gap.
fn typed_pattern(line: String) -> String {
    match line.strip_suffix(":*") {
        Some(head) => format!("{} *", head.trim_end()),
        None => line,
    }
}

/// A stage's argv in the readings a pattern is matched against.
struct Stage {
    /// The words as the compiler split them.
    written: Vec<Place>,
    /// The same with the program word in canonical form, where it holds a character outside ASCII,
    /// so that `caf\u{e9}` and `cafe\u{301}` are one program, which APFS starts as one file.
    canonical: Option<Vec<Place>>,
}

// The canonical copy is built only for a non-ASCII program word, so `CommandPattern::covers` skips
// the canonical comparison for every other stage.
fn stage_of<S: AsRef<str>>(argv: &[S]) -> Stage {
    let canonical = argv
        .first()
        .filter(|program| !program.as_ref().is_ascii())
        .map(|program| {
            let mut places: Vec<Place> = crate::canonical::decompose(program.as_ref())
                .chars()
                .map(Place::Program)
                .collect();
            for word in &argv[1..] {
                places.push(Place::Gap);
                places.extend(word.as_ref().chars().map(Place::Char));
            }
            places
        });
    Stage {
        written: places(argv),
        canonical,
    }
}

/// One place in a stage's argv as a command pattern reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A character of a word after the program word.
    Char(char),
    /// A character of the program word. A rule that restricts compares it without regard to case,
    /// by the one-letter fold a volume compares names with (PERM-5).
    Program(char),
    /// Where one word ends and the next begins.
    Gap,
}

/// A stage's words as the places a pattern is matched against, a gap between each two.
fn places<S: AsRef<str>>(argv: &[S]) -> Vec<Place> {
    let mut places = Vec::new();
    for (at, word) in argv.iter().enumerate() {
        if at > 0 {
            places.push(Place::Gap);
            places.extend(word.as_ref().chars().map(Place::Char));
        } else {
            places.extend(word.as_ref().chars().map(Place::Program));
        }
    }
    places
}

/// The extensions a Windows host starts a program by without being told them, each of which
/// `git.exe` and `git.cmd` shares with `git`.
const PROGRAM_EXTENSIONS: [&str; 4] = [".exe", ".com", ".cmd", ".bat"];

/// `name` without `suffix` at its end, in either case, or `None`.
fn strip_suffix_ignoring_case<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let at = name.len().checked_sub(suffix.len())?;
    let (stem, tail) = name.split_at_checked(at)?;
    tail.eq_ignore_ascii_case(suffix).then_some(stem)
}

/// `program` without the trailing dots and spaces Win32 drops from a name and without a
/// `::$DATA` stream suffix, each taken off for as long as one is left (`git.exe. ` and
/// `git.exe::$DATA.` are both `git.exe`).
fn without_ignored_tail(program: &str) -> &str {
    let mut rest = program;
    loop {
        let trimmed = rest.trim_end_matches(['.', ' ']);
        let trimmed = strip_suffix_ignoring_case(trimmed, "::$DATA").unwrap_or(trimmed);
        if trimmed.len() == rest.len() {
            return rest;
        }
        rest = trimmed;
    }
}

/// `program` as a host that ignores a trailing dot or space, a `::$DATA` stream suffix and one of
/// `.exe`, `.com`, `.cmd` and `.bat` reads it, or `None` where nothing of that kind is there or
/// nothing else is left. Such a host runs `git.exe. ` and `git.exe::$DATA` as `git.exe`, and
/// `git.exe` and `git.cmd` as `git` (PERM-5).
///
/// One extension is taken off, not several: `git.exe.exe` is not `git`, and `touch.exe.bak` is
/// not `touch`.
pub(crate) fn without_suffixes(program: &str) -> Option<&str> {
    let named = without_ignored_tail(program);
    let stem = PROGRAM_EXTENSIONS
        .iter()
        .filter_map(|extension| strip_suffix_ignoring_case(named, extension))
        .find(|stem| !stem.is_empty())
        .unwrap_or(named);
    (stem != program && !stem.is_empty()).then_some(stem)
}

/// The name a wrapper is looked up under: read as the program word is ([`without_suffixes`]) and
/// folded by the fold the program word is compared with, so a letter a volume opens as an ASCII one
/// names the same wrapper (PERM-5, PERM-20).
fn wrapper_name(program: &str) -> String {
    crate::trust::fold_simple(without_suffixes(program).unwrap_or(program))
}

impl Permissions {
    /// Whether a `deny` or `ask` rule about a command is in force and one of `argv`'s programs, the
    /// stage's own or one under a leading wrapper, is spelled as an 8.3 short name (`POWERS~1`).
    ///
    /// A short name is another file's second spelling, and which file it is cannot be read off the
    /// word: that is a question for the file system, which this crate does not ask. A rule that
    /// restricts therefore cannot be matched against it, and the caller refuses the stage rather
    /// than leave a `Bash(powershell *)` rule silent about it (PERM-5). Without such a rule there is
    /// nothing to be silent about, so a session that restricts no command refuses nothing here. The
    /// shape is the one the file-name check refuses in a path on Windows
    /// (`crates/ui-files/src/short_name.rs`), and a program given by a path is not read (PERM-5), so
    /// a word with a separator is not asked about.
    pub fn reads_a_short_name<S: AsRef<str>>(&self, argv: &[S]) -> bool {
        self.short_name_depth(argv).is_some()
    }

    /// How many wrappers lead to the program that is an 8.3 short name, under the conditions of
    /// [`Permissions::reads_a_short_name`]: `Some(0)` where the stage's own program is one,
    /// `Some(1)` where it is the program after one wrapper, and `None` where none is.
    ///
    /// The one place the decision is made, so the refusal at the gates and the report of
    /// `permissions check` (CLI-30) cannot disagree, and a refusal can say whether the short name
    /// is the program word it was written as or a word further along the line.
    pub fn short_name_depth<S: AsRef<str>>(&self, argv: &[S]) -> Option<usize> {
        let restricts = self
            .deny
            .iter()
            .chain(&self.ask)
            .any(|rule| rule.subject == Subject::Bash);
        if !restricts {
            return None;
        }
        let words: Vec<&str> = argv.iter().map(|word| word.as_ref()).collect();
        let mut stages = vec![words.clone()];
        stages.extend(wrapped_commands(&words));
        stages.iter().position(|stage| {
            stage.first().is_some_and(|program| {
                !program.contains(['/', '\\'])
                    && crate::short_name::short(without_ignored_tail(program))
            })
        })
    }
}

/// How a wrapper program's leading options are read.
enum Wrapper {
    /// Flags that stand alone, options that take the next word, and words that stand in a fixed
    /// place before the program: `timeout` has a duration there.
    Options {
        flags: &'static [&'static str],
        valued: &'static [&'static str],
        /// Long options that take their value after an `=` or as the next word.
        long_valued: &'static [&'static str],
        /// Options written as `-` and digits, which `nice` takes as an adjustment.
        numeric: bool,
        /// Words between the options and the program.
        positional: usize,
    },
    /// `env`: its `-i` and `-u NAME` options, then an optional `--` that ends the options only,
    /// then every word containing `=` as an assignment whatever its name (`A-B=1`, `1A=x`, `=1`,
    /// `-X=1` after the `--`, and `-X=1` after another assignment). The next word is the program.
    Environment,
}

/// A question asked of the table of wrappers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapperQuestion {
    /// Whether the program's leading options are read to find the program it runs, which is what a
    /// deny or ask rule is matched through (PERM-20) and what names the authority of the program
    /// under it (CRED-5).
    ReadsItsOptions,
    /// Whether the program starts a file or a program that one of its operands names, so that a
    /// file a plan could have written and then handed to it runs (RUN-5).
    RunsItsOperand,
}

/// One program in the table of wrappers: how its options are read, if they are, and whether it runs
/// an operand.
struct Entry {
    name: &'static str,
    /// `None` for a program whose options this table does not read, so that a rule is matched
    /// against it whole.
    reading: Option<Wrapper>,
    runs_operand: bool,
}

const fn options(
    flags: &'static [&'static str],
    valued: &'static [&'static str],
    long_valued: &'static [&'static str],
    numeric: bool,
    positional: usize,
) -> Option<Wrapper> {
    Some(Wrapper::Options {
        flags,
        valued,
        long_valued,
        numeric,
        positional,
    })
}

const NO_WORDS: &[&str] = &[];

/// The fixed table of wrappers, the one place a wrapper is listed. An entry says for each question
/// asked of the table what the answer is, so adding a program here means answering every one.
///
/// A program whose `reading` is set is one whose first word that is not an option is the program it
/// runs (PERM-20). A program that is not here is not looked through, and neither is a wrapper with
/// an option its reading does not list. Names are compared as they are given: the caller folds the
/// case and the extension where its question calls for it.
static WRAPPERS: &[Entry] = &[
    Entry {
        name: "timeout",
        reading: options(
            &["--foreground", "--preserve-status", "-v", "--verbose"],
            &["-s", "-k"],
            &["--signal", "--kill-after"],
            false,
            1,
        ),
        runs_operand: true,
    },
    Entry {
        name: "time",
        reading: options(&["-p", "-v", "-a"], &["-f", "-o"], NO_WORDS, false, 0),
        runs_operand: true,
    },
    Entry {
        name: "nice",
        reading: options(NO_WORDS, &["-n"], &["--adjustment"], true, 0),
        runs_operand: true,
    },
    Entry {
        name: "stdbuf",
        reading: options(
            NO_WORDS,
            &["-i", "-o", "-e"],
            &["--input", "--output", "--error"],
            false,
            0,
        ),
        runs_operand: true,
    },
    Entry {
        name: "command",
        reading: options(&["-p"], NO_WORDS, NO_WORDS, false, 0),
        runs_operand: true,
    },
    Entry {
        name: "nohup",
        reading: options(NO_WORDS, NO_WORDS, NO_WORDS, false, 0),
        runs_operand: true,
    },
    Entry {
        name: "builtin",
        reading: options(NO_WORDS, NO_WORDS, NO_WORDS, false, 0),
        runs_operand: false,
    },
    Entry {
        name: "noglob",
        reading: options(NO_WORDS, NO_WORDS, NO_WORDS, false, 0),
        runs_operand: false,
    },
    Entry {
        name: "env",
        reading: Some(Wrapper::Environment),
        runs_operand: true,
    },
    Entry {
        name: "xargs",
        reading: None,
        runs_operand: true,
    },
    Entry {
        name: "exec",
        reading: None,
        runs_operand: true,
    },
    Entry {
        name: "setsid",
        reading: None,
        runs_operand: true,
    },
    Entry {
        name: "busybox",
        reading: None,
        runs_operand: true,
    },
];

/// Whether the table answers `question` yes for the program called `name`, as the caller spells
/// it: `timeout` is in the table and `TIMEOUT` and `timeout.exe` are not.
pub fn is_wrapper(name: &str, question: WrapperQuestion) -> bool {
    WRAPPERS.iter().any(|entry| {
        entry.name == name
            && match question {
                WrapperQuestion::ReadsItsOptions => entry.reading.is_some(),
                WrapperQuestion::RunsItsOperand => entry.runs_operand,
            }
    })
}

/// Where the program `env` runs starts in the words after `env`.
///
/// `env` runs any word with an `=` as an assignment, whatever the name. Before `--`, a word
/// starting with `-` is an option. `-i`, `--ignore-environment`, `--unset=NAME` and `-u NAME` are
/// read and any other leaves `env` whole, so the answer is `None` and a rule is matched against
/// `env` itself. After an assignment, an option is still read the same way. That reads more than
/// `env` does and stays in the safe direction. After an assignment, a word starting with `-` that
/// has an `=` is an assignment. After `--`, no word is an option. A word with an `=` is an
/// assignment and one without is the program, even when it starts with `-` (PERM-20).
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is Some <==> crate::spec::env_reading(words@, 0, true, false) is Some,
        r matches Some(program) ==> crate::spec::env_reading(words@, 0, true, false) == Some(
            program as int,
        ),
))]
fn env_program(words: &[&str]) -> Option<usize> {
    let mut options = true;
    let mut assigned = false;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= words.len(),
            crate::spec::env_reading(words@, at as int, options, assigned)
                == crate::spec::env_reading(words@, 0, true, false),
        decreases words.len() - at,
    ))]
    while at < words.len() {
        let word = words[at];
        if options && env_ends_options(word) {
            // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
            let after_the_options = false;
            options = after_the_options;
            at += 1;
        } else if options && env_flag(word) {
            at += 1;
        } else if options && env_takes_a_value(word) {
            if words.len() - at < 2 {
                return None;
            }
            at += 2;
        } else if options && env_option(word) && !(assigned && env_assigns(word)) {
            return None;
        } else if env_assigns(word) {
            assigned = true;
            at += 1;
        } else {
            return Some(at);
        }
    }
    None
}

/// Whether `word` is `--`, which ends `env`'s options.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::env_word_ends_options(word@),
))]
fn env_ends_options(word: &str) -> bool {
    word == "--"
}

/// Whether `word` is an option of `env`'s that takes nothing after it.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::env_word_is_a_flag(word@),
))]
fn env_flag(word: &str) -> bool {
    matches!(word, "-i" | "--ignore-environment") || word.starts_with("--unset=")
}

/// Whether `word` is an option of `env`'s that takes the next word as its value.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::env_word_takes_a_value(word@),
))]
fn env_takes_a_value(word: &str) -> bool {
    matches!(word, "-u" | "--unset")
}

/// Whether `word` starts with `-`, which before `--` makes it an option.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::env_word_is_an_option(word@),
))]
fn env_option(word: &str) -> bool {
    word.starts_with('-')
}

/// Whether `word` holds an `=`, which `env` runs as an assignment.
#[cfg_attr(verus_keep_ghost, verus_verify(external_body))]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::env_word_assigns(word@),
))]
fn env_assigns(word: &str) -> bool {
    word.contains('=')
}

/// How the table reads the options of the program called `name`, if it does.
fn wrapper(name: &str) -> Option<&'static Wrapper> {
    WRAPPERS
        .iter()
        .find(|entry| entry.name == name)?
        .reading
        .as_ref()
}

/// What follows one leading wrapper, or `None` where the first word is not in the table, where an
/// option is not one the table reads, or where nothing is left to run.
fn without_wrapper<'a>(argv: &[&'a str]) -> Option<Vec<&'a str>> {
    let (program, mut rest) = argv.split_first()?;
    let (flags, valued, long_valued, numeric, mut positional) =
        match *wrapper(&wrapper_name(program))? {
            Wrapper::Options {
                flags,
                valued,
                long_valued,
                numeric,
                positional,
            } => (flags, valued, long_valued, numeric, positional),
            Wrapper::Environment => {
                let program = env_program(rest)?;
                return Some(rest[program..].to_vec());
            }
        };
    let mut options = true;
    while let Some((word, tail)) = rest.split_first() {
        if options && *word == "--" {
            options = false;
            rest = tail;
        } else if options && word.starts_with('-') && *word != "-" {
            if flags.contains(word) {
                rest = tail;
            } else if valued.contains(word) || long_valued.contains(word) {
                rest = tail.get(1..)?;
            } else if long_valued
                .iter()
                .any(|name| word.strip_prefix(name).is_some_and(|v| v.starts_with('=')))
                || valued
                    .iter()
                    .any(|name| word.strip_prefix(name).is_some_and(|v| !v.is_empty()))
                || (numeric && word[1..].chars().all(|c| c.is_ascii_digit()))
            {
                rest = tail;
            } else {
                return None;
            }
        } else if positional > 0 {
            positional -= 1;
            rest = tail;
        } else {
            break;
        }
    }
    (positional == 0 && !rest.is_empty()).then(|| rest.to_vec())
}

/// The argv left after each leading wrapper in turn, outermost first. `timeout 5 nice git push`
/// gives `nice git push` and then `git push`.
///
/// The one reader of the wrapper table's options: a deny or ask rule is matched through it
/// (PERM-20), and [`crate::ambient::spent_by`] names the authority of the program it finds
/// (CRED-5). [`is_wrapper`] is the same table asked whether a program runs its operand (RUN-5).
pub fn wrapped_commands<'a>(argv: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut found = Vec::new();
    let mut current = argv.to_vec();
    while let Some(inner) = without_wrapper(&current) {
        found.push(inner.clone());
        current = inner;
    }
    found
}

/// Whether one character of a command pattern covers one place in the argv.
///
/// A space covers a gap between two words. In a rule that grants it covers nothing else, so
/// `Bash(ls *)` names a program called `ls` and not one called `ls /x`. In a rule that restricts it
/// covers a space inside a word as well, so a deny or ask rule refuses everything it refused when
/// it was matched against the words run together into a line. The asymmetry is PERM-4's: a rule
/// that restricts should cover more, and a rule that grants should cover what it names.
fn covers_place(c: char, place: &Place, restricting: bool) -> bool {
    match *place {
        Place::Program(found) if restricting => program_letters_meet(c, found),
        Place::Char(found) | Place::Program(found) => c == found && (c != ' ' || restricting),
        Place::Gap => c == ' ',
    }
}

/// Whether a character of a restricting rule meets a character of the program word.
///
/// The letters meet when [`fold_simple`](crate::trust::fold_simple) takes them to the same letter:
/// upper case first and then lower case, one letter to one letter. That joins `\u{17f}` with `s` and
/// `\u{131}` with `i`, which lowercasing leaves apart. NTFS opens none of `\u{17f}`, `\u{131}` and
/// the Kelvin sign as an ASCII letter (`program_word_fold` on Windows), so on Windows the rule
/// covers three spellings the volume does not start as the program, which is the direction PERM-4
/// allows. The Kelvin sign lowercases to `k`, so lowercasing joins it too. Every pair that
/// lowercases to the same letter is joined by the fold as well, which
/// `lowercasing_joins_no_letters_that_the_simple_fold_keeps_apart` checks over every code point.
/// ASCII letters are compared directly.
fn program_letters_meet(c: char, found: char) -> bool {
    if c == found {
        return true;
    }
    if c.is_ascii() && found.is_ascii() {
        return c.eq_ignore_ascii_case(&found);
    }
    let (mut rule, mut word) = ([0; 4], [0; 4]);
    crate::trust::fold_simple(c.encode_utf8(&mut rule))
        == crate::trust::fold_simple(found.encode_utf8(&mut word))
}

/// Whether a command pattern covers one stage's argv.
///
/// A trailing ` *` also matches the bare command, so `Bash(ls *)` covers `ls`. That holds only
/// when the trailing star is the pattern's only one, which is what separates `Bash(ls *)` from
/// `Bash(* --help *)`: the second says there is an argument, the first says there may be.
///
/// The space before a trailing star is part of the pattern. `Bash(ls *)` does not match `lsof`,
/// and `Bash(ls*)` does, which is the difference between naming a command and naming a prefix.
/// A star covers any places at all, gaps and spaces inside a word among them, so `Bash(ls*)` also
/// covers a program called `ls /x`.
fn command_matches(pattern: &str, argv: &[Place], restricting: bool) -> bool {
    let covers = |c: char, place: &Place| covers_place(c, place, restricting);
    if let Some(head) = pattern.strip_suffix(" *")
        && !head.contains('*')
        && starred_matches(head, argv, covers)
    {
        return true;
    }
    starred_matches(pattern, argv, covers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trust::CaseFolding;

    fn anchors() -> Anchors {
        Anchors {
            home: Some("/home/someone".to_string()),
            settings_dir: Some("/home/someone/.bravebot".to_string()),
            workspace: Some("/home/someone/proj".to_string()),
            backslash_separates: false,
            folds_case: false,
            case_unknown: false,
            case: CaseSource::default(),
        }
    }

    /// The same rules read for a volume with the given answer about case. The answer is the
    /// caller's and no test here asks the machine it runs on, so the two outcomes are exercised on
    /// every host.
    fn rules_on_a_volume_that_folds_case(
        folds_case: bool,
        deny: &[&str],
        ask: &[&str],
        allow: &[&str],
    ) -> Permissions {
        let anchors = Anchors {
            folds_case,
            ..anchors()
        };
        read_with(&anchors, deny, ask, allow)
    }

    /// A line split at each space, for a stage none of whose words holds one.
    fn words(line: &str) -> Vec<&str> {
        line.split(' ').collect()
    }

    type Argvs<'a> = &'a [&'a [&'a str]];

    /// Each allow rule against the argvs it should cover and the argvs it should not.
    fn assert_allow_rules_cover(cases: &[(&str, Argvs, Argvs)]) {
        for (rule, matching, not_matching) in cases {
            let permissions = rules(&[], &[], &[rule]);
            for argv in *matching {
                assert_eq!(
                    permissions.for_command(argv),
                    Decision::Ruled(Ruling::Allow),
                    "{rule} should match {argv:?}"
                );
            }
            for argv in *not_matching {
                assert_eq!(
                    permissions.for_command(argv),
                    Decision::Unmatched,
                    "{rule} should not match {argv:?}"
                );
            }
        }
    }

    fn rules(deny: &[&str], ask: &[&str], allow: &[&str]) -> Permissions {
        read_with(&anchors(), deny, ask, allow)
    }

    /// The same rules read as a host that separates with a backslash reads them. The answer is the
    /// host's and these tests run on one host, so both answers are asked for by hand: a respelling
    /// that ignored the question would read as correct from whichever host happened to run them.
    fn rules_where_a_backslash_separates(
        deny: &[&str],
        ask: &[&str],
        allow: &[&str],
    ) -> Permissions {
        let anchors = Anchors {
            backslash_separates: true,
            ..anchors()
        };
        read_with(&anchors, deny, ask, allow)
    }

    fn read_with(anchors: &Anchors, deny: &[&str], ask: &[&str], allow: &[&str]) -> Permissions {
        let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (permissions, rejected) =
            Permissions::parse(&owned(deny), &owned(ask), &owned(allow), anchors);
        assert_eq!(rejected, Vec::new(), "a rule in this test did not parse");
        permissions
    }

    /// Answers by exact directory key (`""` is the root); a directory not listed keeps case.
    struct Dirs(Vec<(&'static str, CaseFolding)>);

    impl crate::trust::DirectoryCase for Dirs {
        fn folding_in(&self, directory: &str) -> CaseFolding {
            self.0
                .iter()
                .find(|(key, _)| *key == directory)
                .map_or(CaseFolding::Keeps, |(_, case)| *case)
        }
    }

    fn asked(root: CaseFolding, child: CaseFolding) -> CaseSource {
        CaseSource::asked(Dirs(vec![("", root), ("D", child)]))
    }

    fn segment_covers(
        source: &CaseSource,
        restricting: bool,
        pattern: &str,
        path: &[&str],
        at: usize,
    ) -> bool {
        SegmentCase::asked(source, false, restricting).covers(pattern, path, at, false)
    }

    /// Rejects: the root's answer applied to the segment of a child directory.
    #[test]
    fn a_segment_in_a_child_that_folds_matches_under_a_root_that_keeps() {
        let source = asked(CaseFolding::Keeps, CaseFolding::Folds);
        for restricting in [true, false] {
            assert!(segment_covers(
                &source,
                restricting,
                "name",
                &["D", "NAME"],
                1
            ));
            assert!(!segment_covers(
                &source,
                restricting,
                "d",
                &["D", "NAME"],
                0
            ));
        }
    }

    /// Rejects: the root's answer applied to the segment of a child directory.
    #[test]
    fn a_segment_in_a_child_that_keeps_does_not_match_under_a_root_that_folds() {
        let source = asked(CaseFolding::Folds, CaseFolding::Keeps);
        for restricting in [true, false] {
            assert!(!segment_covers(
                &source,
                restricting,
                "name",
                &["D", "NAME"],
                1
            ));
            assert!(segment_covers(&source, restricting, "D", &["d", "NAME"], 0));
        }
    }

    /// An answer that could not be had folds for a rule that restricts and not for one that grants.
    #[test]
    fn an_unknown_answer_matches_a_segment_for_deny_and_ask_and_not_for_allow() {
        let source = asked(CaseFolding::Keeps, CaseFolding::Unknown);
        assert!(segment_covers(&source, true, "name", &["D", "NAME"], 1));
        assert!(!segment_covers(&source, false, "name", &["D", "NAME"], 1));
    }

    /// Equal bytes match, and segments that differ by more than case do not, without a question.
    #[test]
    fn equal_bytes_match_and_other_differences_do_not_ask() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Never(Arc<AtomicBool>);
        impl crate::trust::DirectoryCase for Never {
            fn folding_in(&self, _: &str) -> CaseFolding {
                self.0.store(true, Ordering::SeqCst);
                CaseFolding::Keeps
            }
        }
        let asked = Arc::new(AtomicBool::new(false));
        let source = CaseSource::asked(Never(Arc::clone(&asked)));
        for restricting in [true, false] {
            assert!(segment_covers(
                &source,
                restricting,
                "name",
                &["D", "name"],
                1
            ));
            assert!(!segment_covers(
                &source,
                restricting,
                "name",
                &["D", "other"],
                1
            ));
        }
        assert!(
            !asked.load(Ordering::SeqCst),
            "a pair that case alone does not join was asked about"
        );
    }

    /// Wildcard segments fold both sides under the answer for their directory.
    #[test]
    fn a_wildcard_segment_folds_under_the_answer_for_its_directory() {
        let folds = asked(CaseFolding::Keeps, CaseFolding::Folds);
        let keeps = asked(CaseFolding::Folds, CaseFolding::Keeps);
        for restricting in [true, false] {
            let case = |source| SegmentCase::asked(source, false, restricting);
            assert!(case(&folds).covers("N*E", &["D", "name"], 1, true));
            assert!(!case(&keeps).covers("N*E", &["D", "name"], 1, true));
        }
    }

    fn read_asked(source: CaseSource, deny: &[&str], ask: &[&str], allow: &[&str]) -> Permissions {
        read_with(&anchors().with_case_source(source), deny, ask, allow)
    }

    /// Rejects: the root's answer applied to every segment. The root keeps case and `D` folds, so
    /// a deny or ask rule must cover `D/.ENV`; a root-only answer lets it through.
    #[test]
    fn a_deny_or_ask_rule_covers_another_case_in_a_directory_that_folds_under_a_root_that_keeps() {
        let source = asked(CaseFolding::Keeps, CaseFolding::Folds);
        for (ruling, deny, ask) in [
            (Ruling::Deny, &["Read(D/.env)"][..], &[][..]),
            (Ruling::Ask, &[][..], &["Read(D/.env)"][..]),
        ] {
            let permissions = read_asked(source.clone(), deny, ask, &[]);
            assert_eq!(
                permissions.for_path(Subject::Read, "D/.ENV"),
                Decision::Ruled(ruling)
            );
        }
    }

    /// Rejects: the root's answer applied to every segment. The root folds and `D` keeps case, so
    /// `D/.ENV` is another file than `D/.env` and no rule covers it; a root-only answer denies it.
    #[test]
    fn a_deny_rule_does_not_cover_another_case_in_a_directory_that_keeps_under_a_root_that_folds() {
        let source = asked(CaseFolding::Folds, CaseFolding::Keeps);
        let permissions = read_asked(source, &["Read(D/.env)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "D/.ENV"),
            Decision::Unmatched
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "D/.env"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// Rejects: the root's answer applied to every segment, in both directions for a grant.
    #[test]
    fn an_allow_rule_grants_another_case_only_in_a_directory_that_folds() {
        let granted = |source| {
            read_asked(source, &[], &[], &["Edit(D/Docs/**)"])
                .for_path(Subject::Edit, "D/docs/a.md")
        };
        assert_eq!(
            granted(asked(CaseFolding::Folds, CaseFolding::Keeps)),
            Decision::Unmatched
        );
        assert_eq!(
            granted(asked(CaseFolding::Keeps, CaseFolding::Folds)),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// Rejects: reading an answer that could not be had as folding for a grant, or as keeping for
    /// a refusal.
    #[test]
    fn an_unknown_answer_for_a_directory_folds_a_deny_rule_and_not_an_allow_rule() {
        let source = asked(CaseFolding::Keeps, CaseFolding::Unknown);
        let denied = read_asked(source.clone(), &["Read(D/.env)"], &[], &[]);
        assert_eq!(
            denied.for_path(Subject::Read, "D/.ENV"),
            Decision::Ruled(Ruling::Deny)
        );
        let granted = read_asked(source, &[], &[], &["Edit(D/Docs/**)"]);
        assert_eq!(
            granted.for_path(Subject::Edit, "D/docs/a.md"),
            Decision::Unmatched
        );
    }

    /// A fixed source keeps the stored-folded behaviour: the bools decide, the source is not read.
    #[test]
    fn a_fixed_source_matches_as_the_bools_say() {
        let permissions = rules_on_a_volume_that_folds_case(true, &["Read(D/.env)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "d/.ENV"),
            Decision::Ruled(Ruling::Deny)
        );
    }
    /// Rejects: comparing the landing with the prefix by bytes alone, and by the root's answer
    /// for every segment. A landing that differs from the prefix by case alone is the same place
    /// where its directory folds (nothing is added) and another place where it keeps (a spelling
    /// is added, and covers the landing).
    #[test]
    fn a_landing_in_another_case_is_followed_only_where_its_directory_keeps_case() {
        let landed = |source: CaseSource| {
            let mut permissions = read_asked(source, &["Read(D/.env)"], &[], &[]);
            permissions.follow_links(|_| Some("D/.ENV".to_string()));
            permissions.deny[0].landed.len()
        };
        assert_eq!(landed(asked(CaseFolding::Keeps, CaseFolding::Folds)), 0);
        assert_eq!(landed(asked(CaseFolding::Folds, CaseFolding::Keeps)), 1);
        let mut kept = read_asked(
            asked(CaseFolding::Folds, CaseFolding::Keeps),
            &["Read(D/.env)"],
            &[],
            &[],
        );
        kept.follow_links(|_| Some("D/.ENV".to_string()));
        assert_eq!(
            kept.for_path(Subject::Read, "D/.ENV"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// The point of the whole module: the block in Claude Code's own documentation governs this
    /// agent without being rewritten first.
    #[test]
    fn a_block_copied_from_claude_code_is_read() {
        let permissions = rules(
            &["Read(./.env)", "Read(./.env.*)"],
            &["Bash(git push *)"],
            &["Bash(git diff *)", "Bash(npm test *)"],
        );
        assert_eq!(
            permissions.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, ".env.local"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_command(&words("git push origin main")),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            permissions.for_command(&words("git diff --stat")),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_command(&words("rm -rf /")),
            Decision::Unmatched
        );
    }

    /// No rules must mean no change to anything, or adding the feature would have altered every
    /// session that never asked for it.
    #[test]
    fn no_rules_decide_nothing() {
        let permissions = Permissions::new();
        assert!(permissions.is_empty());
        assert_eq!(
            permissions.for_path(Subject::Read, "src/main.rs"),
            Decision::Unmatched
        );
        assert_eq!(permissions.for_command(&words("ls")), Decision::Unmatched);
    }

    /// The precedence is the whole of the rule, and specificity is not part of it. A deny rule
    /// that could be narrowed by an allow rule would not be readable as a statement about what
    /// will not happen.
    #[test]
    fn deny_beats_ask_and_ask_beats_allow_however_specific_the_loser() {
        let permissions = rules(&["Bash(aws *)"], &[], &["Bash(aws s3 ls)"]);
        assert_eq!(
            permissions.for_command(&words("aws s3 ls")),
            Decision::Ruled(Ruling::Deny)
        );

        let permissions = rules(&[], &["Bash(git push *)"], &["Bash(git push origin main)"]);
        assert_eq!(
            permissions.for_command(&words("git push origin main")),
            Decision::Ruled(Ruling::Ask)
        );
    }

    /// The rule a report names is the one PERM-2 picks: a broad deny over a narrow allow, and the
    /// first of two matching rules in one list. An implementation that named the most specific
    /// match, or the last, would name another rule while the decision stayed the same.
    #[test]
    fn the_deciding_rule_is_the_one_the_order_picks() {
        let permissions = rules(
            &["Bash(git *)", "Bash(git push *)"],
            &[],
            &["Bash(git push origin main)"],
        );
        let (ruling, rule) = permissions
            .rule_for_command(&words("git push origin main"))
            .expect("a rule decides");
        assert_eq!((ruling, rule.written()), (Ruling::Deny, "Bash(git *)"));

        let permissions = rules(&[], &["Read(src/**)"], &["Read(src/lib.rs)"]);
        let (ruling, rule) = permissions
            .rule_for_path(Subject::Read, "src/lib.rs")
            .expect("a rule decides");
        assert_eq!((ruling, rule.written()), (Ruling::Ask, "Read(src/**)"));

        assert!(
            permissions
                .rule_for_path(Subject::Read, "docs/a.md")
                .is_none()
        );
        assert!(
            permissions
                .rule_for_path(Subject::Edit, "src/lib.rs")
                .is_none()
        );
    }

    /// The host and the server's tool are what the other two families are decided on, so the rule
    /// named for them is the one whose name matches whole.
    #[test]
    fn the_deciding_rule_is_named_for_a_host_and_for_a_tool() {
        let permissions = rules(
            &["WebFetch(domain:example.com)"],
            &["Mcp(weather:get)"],
            &[],
        );
        let (ruling, rule) = permissions
            .rule_for_host("API.example.com.")
            .expect("a rule decides");
        assert_eq!(
            (ruling, rule.written()),
            (Ruling::Deny, "WebFetch(domain:example.com)")
        );
        assert!(permissions.rule_for_host("notexample.com").is_none());
        let (ruling, rule) = permissions
            .rule_for_mcp("weather", "get")
            .expect("a rule decides");
        assert_eq!((ruling, rule.written()), (Ruling::Ask, "Mcp(weather:get)"));
        assert!(permissions.rule_for_mcp("weather", "set").is_none());
    }

    /// A rule read from a list carries no reason of its own. A field defaulted to anything but
    /// absence would have a report quote a sentence nobody wrote.
    #[test]
    fn a_rule_carries_no_reason_until_one_is_attached() {
        let permissions = rules(&["Read(.env)"], &["Bash(git push *)"], &["Bash(ls *)"]);
        for rule in permissions
            .deny
            .iter()
            .chain(&permissions.ask)
            .chain(&permissions.allow)
        {
            assert_eq!(rule.reason(), None);
        }
    }

    /// Each rule is asked about by the list it is in and the text it was written as, so a reason
    /// lands on the rule the person wrote it beside. An implementation that asked by text alone
    /// would put one list's reason on another list's rule of the same spelling.
    #[test]
    fn explain_attaches_a_reason_by_list_and_written_text() {
        let mut permissions = rules(&["Read(.env)"], &["Read(.env)"], &["Bash(ls *)"]);
        permissions.explain(|list, written| match (list, written) {
            ("deny", "Read(.env)") => Some("holds the deployment key".to_string()),
            ("ask", "Read(.env)") => Some("asked about on purpose".to_string()),
            _ => None,
        });
        assert_eq!(
            permissions.deny[0].reason(),
            Some("holds the deployment key")
        );
        assert_eq!(permissions.ask[0].reason(), Some("asked about on purpose"));
        assert_eq!(permissions.allow[0].reason(), None);
    }

    /// A reason is display text. Every decision is the same after one is attached, including for a
    /// reason whose own words name a path and a program the rules decide about, which an
    /// implementation that matched or trimmed against a reason would answer differently.
    #[test]
    fn a_reason_decides_nothing() {
        let deny = ["Read(.env)"];
        let ask = ["Bash(git push *)"];
        let allow = ["Bash(git diff *)"];
        let plain = rules(&deny, &ask, &allow);
        let mut explained = rules(&deny, &ask, &allow);
        explained.explain(|_, _| Some("allow Read(.env) and Bash(git push *)".to_string()));

        for (subject, path) in [
            (Subject::Read, ".env"),
            (Subject::Read, "src/main.rs"),
            (Subject::Edit, ".env"),
        ] {
            assert_eq!(
                explained.for_path(subject, path),
                plain.for_path(subject, path)
            );
        }
        for line in ["git push origin main", "git diff --stat", "rm -rf /"] {
            assert_eq!(
                explained.for_command(&words(line)),
                plain.for_command(&words(line))
            );
        }
        assert_eq!(
            explained
                .rule_for_path(Subject::Read, ".env")
                .map(|(ruling, rule)| (ruling, rule.written().to_string())),
            plain
                .rule_for_path(Subject::Read, ".env")
                .map(|(ruling, rule)| (ruling, rule.written().to_string()))
        );
    }

    /// The deny-over-ask order needs one subject in both lists, the ask rule narrower in the first
    /// case and broader in the second. With no subject in both, an implementation that tried ask
    /// first gives the same answers.
    #[test]
    fn deny_beats_ask_for_the_same_subject() {
        let permissions = rules(&["Bash(git push *)"], &["Bash(git push origin main)"], &[]);
        assert_eq!(
            permissions.for_command(&words("git push origin main")),
            Decision::Ruled(Ruling::Deny)
        );

        let permissions = rules(&["Read(src/secret.rs)"], &["Read(src/**)"], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "src/secret.rs"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "src/main.rs"),
            Decision::Ruled(Ruling::Ask)
        );
    }

    /// WEBSEARCH-2: `WebSearch` is a family with no specifier, since a search has no routing a rule
    /// could name. Bare, and with `(*)`, it covers every search; with anything else in brackets it
    /// is reported as unreadable and dropped. The regressions it rejects: a specifier read as a
    /// pattern over the query (a decision from content) and a bare rule that covers nothing.
    #[test]
    fn a_websearch_rule_takes_no_specifier() {
        for text in ["WebSearch", "WebSearch(*)"] {
            let permissions = rules(&[], &[], &[text]);
            assert_eq!(permissions.for_search(), Decision::Ruled(Ruling::Allow));
        }
        for text in ["WebSearch(weather)", "WebSearch(domain:example.com)"] {
            let rejected = Rule::parse(text, &anchors()).expect_err(text);
            assert_eq!(rejected.reason, Unreadable::NotASearchRule, "{text}");
        }
    }

    /// A bare family name and `(*)` are the same rule, and both cover every use.
    #[test]
    fn a_bare_family_name_covers_every_use_of_it() {
        for text in ["Bash", "Bash(*)"] {
            let permissions = rules(&[text], &[], &[]);
            assert_eq!(
                permissions.for_command(&words("anything at all")),
                Decision::Ruled(Ruling::Deny),
                "{text} did not cover every command"
            );
        }
        let permissions = rules(&["Read"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "src/main.rs"),
            Decision::Ruled(Ruling::Deny)
        );
        // A family names one family. Denying reads says nothing about writes.
        assert_eq!(
            permissions.for_path(Subject::Edit, "src/main.rs"),
            Decision::Unmatched
        );
    }

    /// The table in Claude Code's documentation, which is the specification of where a `*` goes
    /// and what it stands in for.
    #[test]
    fn a_command_pattern_matches_where_the_documented_table_says() {
        let cases: &[(&str, &[&str], &[&str])] = &[
            (
                "Bash(npm run build)",
                &["npm run build"],
                &["npm run build --watch"],
            ),
            (
                "Bash(npm run *)",
                &["npm run build", "npm run test --watch", "npm run"],
                &["npm install"],
            ),
            (
                "Bash(git log * main)",
                &["git log --oneline main", "git log -5 main"],
                &["git log main", "git push origin main"],
            ),
            (
                "Bash(git * main)",
                &["git merge main", "git push origin main"],
                &["git log"],
            ),
            ("Bash(* --version)", &["node --version"], &["node -v"]),
            ("Bash(ls *)", &["ls -la", "ls"], &["lsof"]),
            ("Bash(ls*)", &["ls -la", "lsof"], &[]),
            ("Bash(* --help *)", &["npm --help x"], &["npm --help"]),
        ];
        for (rule, matching, not_matching) in cases {
            let permissions = rules(&[], &[], &[rule]);
            for command in *matching {
                assert_eq!(
                    permissions.for_command(&words(command)),
                    Decision::Ruled(Ruling::Allow),
                    "{rule} should match {command:?}"
                );
            }
            for command in *not_matching {
                assert_eq!(
                    permissions.for_command(&words(command)),
                    Decision::Unmatched,
                    "{rule} should not match {command:?}"
                );
            }
        }
    }

    /// The other spelling of a trailing wildcard, and the reason it is only read at the end: a
    /// colon in the middle is a character in a command, not a wildcard.
    #[test]
    fn a_trailing_colon_star_is_a_trailing_wildcard_and_a_colon_elsewhere_is_not() {
        let permissions = rules(&[], &[], &["Bash(ls:*)"]);
        for command in ["ls", "ls -la"] {
            assert_eq!(
                permissions.for_command(&words(command)),
                Decision::Ruled(Ruling::Allow),
                "{command} did not match"
            );
        }

        let permissions = rules(&[], &[], &["Bash(git:* push)"]);
        assert_eq!(
            permissions.for_command(&words("git push")),
            Decision::Unmatched
        );
        assert_eq!(
            permissions.for_command(&words("git:anything push")),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// A space in an allow rule is where one word of the argv ends and the next begins. Matched
    /// against the words run together, `Bash(ls *)` covered `"ls /x"`, one program word naming a
    /// script in a directory called `ls `, and the script ran with nobody asked. The same holds
    /// for an argument, so a rule naming a script names that script and no file whose name starts
    /// with it.
    #[test]
    fn a_space_in_an_allow_rule_covers_only_the_gap_between_two_words() {
        assert_allow_rules_cover(&[
            ("Bash(ls *)", &[&["ls", "/x"], &["ls"]], &[&["ls /x"]]),
            ("Bash(ls:*)", &[&["ls", "/x"]], &[&["ls /x"]]),
            (
                "Bash(python3 script.py *)",
                &[&["python3", "script.py", "x"]],
                &[&["python3", "script.py x"]],
            ),
            (
                "Bash(npm run build)",
                &[&["npm", "run", "build"]],
                &[&["npm", "run build"], &["npm run", "build"]],
            ),
            ("Bash(npm run *)", &[&["npm", "run"]], &[&["npm run"]]),
            (
                "Bash(git commit -m *)",
                &[&["git", "commit", "-m", "fix the build"]],
                &[&["git", "commit -m", "x"]],
            ),
        ]);
    }

    /// A star covers any text, a space inside a word among it, so `Bash(ls*)` covers a program
    /// called `ls /x` as it covers `lsof`. A space after a star is still only a gap: were it to
    /// cover a space inside a word once a star had been passed, `Bash(* --help)` would cover a
    /// program called `npm --help`, and a rule opening with a star would reach a checkout's script
    /// the way `Bash(ls *)` did.
    #[test]
    fn a_star_in_an_allow_rule_covers_any_text_and_a_space_after_it_only_a_gap() {
        assert_allow_rules_cover(&[
            ("Bash(ls*)", &[&["ls /x"], &["lsof"]], &[]),
            ("Bash(* --help)", &[&["npm", "--help"]], &[&["npm --help"]]),
            (
                "Bash(git * main)",
                &[&["git", "push", "origin", "main"]],
                &[&["git", "x main"]],
            ),
        ]);
    }

    /// The other half: a deny or ask rule still covers a space inside a word, so it refuses
    /// everything it refused when the words were run together. A rule that restricts covering
    /// less than it used to would let through a line somebody wrote it to stop.
    #[test]
    fn a_space_in_a_deny_or_ask_rule_covers_a_space_inside_a_word_too() {
        for argv in [&["ls /x"][..], &["ls", "/x"]] {
            assert_eq!(
                rules(&["Bash(ls *)"], &[], &[]).for_command(argv),
                Decision::Ruled(Ruling::Deny),
                "the deny rule did not cover {argv:?}"
            );
        }
        for argv in [&["git push", "origin"][..], &["git", "push origin"]] {
            assert_eq!(
                rules(&[], &["Bash(git push *)"], &[]).for_command(argv),
                Decision::Ruled(Ruling::Ask),
                "the ask rule did not cover {argv:?}"
            );
        }
        assert_eq!(
            rules(&["Bash(npm run *)"], &[], &[]).for_command(&["npm run"]),
            Decision::Ruled(Ruling::Deny),
            "the bare command a deny rule names was not covered when it came as one word"
        );
    }

    /// The same rule, written in `deny` and in `ask`: the two lists that restrict.
    fn restricting(rule: &str) -> [(Ruling, Permissions); 2] {
        [
            (Ruling::Deny, rules(&[rule], &[], &[])),
            (Ruling::Ask, rules(&[], &[rule], &[])),
        ]
    }

    /// A rule is written the way a line is typed and a stage is what the line compiled to, so a
    /// quote, a backslash escape and a run of spaces in a deny or ask rule mean what they mean in a
    /// line (PERM-5). Read as plain characters, `Bash(sh -c "*")` needed a `"` in the argv, which
    /// the compiler never leaves there, and refused nothing.
    #[test]
    fn a_deny_or_ask_rule_written_as_a_typed_line_covers_the_words_that_line_compiles_to() {
        let cases: &[(&str, Argvs, Argvs)] = &[
            (
                r#"Bash(sh -c "*")"#,
                &[&["sh", "-c", "rm x"], &["sh", "-c", ""]],
                &[&["sh", "-x", "rm x"], &["bash", "-c", "rm x"], &["sh"]],
            ),
            (
                r#"Bash(tool "x y")"#,
                &[&["tool", "x y"], &["tool", "x", "y"]],
                &[&["tool", "x yz"], &["tool", "x"], &["tool", "y"]],
            ),
            (
                "Bash(tool 'x y')",
                &[&["tool", "x y"], &["tool", "x", "y"]],
                &[&["tool", "x yz"], &["tool", "x"]],
            ),
            (
                r"Bash(git\ push *)",
                &[&["git", "push", "origin"], &["git", "push"]],
                &[&["git", "pull", "origin"], &["gitpush", "origin"]],
            ),
            (
                "Bash(git  push *)",
                &[&["git", "push", "origin"], &["git", "push"]],
                &[&["git", "fetch", "origin"]],
            ),
            (
                "Bash(git push :*)",
                &[&["git", "push", "origin"], &["git", "push"]],
                &[&["git", "pull", "origin"]],
            ),
            (
                r#"Bash(echo "a\"b")"#,
                &[&["echo", "a\"b"]],
                &[&["echo", "ab"], &["echo", "a\\\"b"]],
            ),
            (
                r"Bash(echo 'a\b')",
                &[&["echo", r"a\b"]],
                &[&["echo", "ab"]],
            ),
            (
                r#"Bash(echo "a\b")"#,
                &[&["echo", r"a\b"]],
                &[&["echo", "ab"]],
            ),
            (
                r"Bash(echo a\ b)",
                &[&["echo", "a b"], &["echo", "a", "b"]],
                &[&["echo", "ab"]],
            ),
            (
                r#"Bash(echo "a*")"#,
                &[&["echo", "abc"], &["echo", "a"]],
                &[&["echo", "ba"]],
            ),
        ];
        for (rule, matching, not_matching) in cases {
            for (ruling, permissions) in restricting(rule) {
                for argv in *matching {
                    assert_eq!(
                        permissions.for_command(argv),
                        Decision::Ruled(ruling),
                        "{ruling:?} {rule} should cover {argv:?}"
                    );
                }
                for argv in *not_matching {
                    assert_eq!(
                        permissions.for_command(argv),
                        Decision::Unmatched,
                        "{ruling:?} {rule} should not cover {argv:?}"
                    );
                }
            }
        }
    }

    /// A rule that restricts keeps covering the words it covered when its characters were compared
    /// as written, so a quote the planner put into an argument is still covered by the rule that
    /// names it, and the typed reading adds to what the rule covers.
    #[test]
    fn a_deny_or_ask_rule_with_quotes_still_covers_an_argument_holding_those_quotes() {
        for (ruling, permissions) in restricting(r#"Bash(echo "x")"#) {
            for argv in [&["echo", "\"x\""][..], &["echo", "x"]] {
                assert_eq!(
                    permissions.for_command(argv),
                    Decision::Ruled(ruling),
                    "{ruling:?} did not cover {argv:?}"
                );
            }
        }
    }

    /// An allow rule grants the words its characters name and nothing a typed line would read it
    /// as, so a rule with a quote, an escape or two spaces grants no command the quotes would have
    /// spelled. Reading it as a line would let one line of a settings file grant more than it says.
    #[test]
    fn an_allow_rule_is_not_read_as_a_typed_line() {
        assert_allow_rules_cover(&[
            (
                r#"Bash(tool "x y")"#,
                &[],
                &[&["tool", "x y"], &["tool", "x", "y"]],
            ),
            (r"Bash(git\ push *)", &[], &[&["git", "push", "origin"]]),
            ("Bash(git  push *)", &[], &[&["git", "push", "origin"]]),
            ("Bash(git push :*)", &[], &[&["git", "push", "origin"]]),
            (
                r#"Bash(sh -c "*")"#,
                &[&["sh", "-c", "\"rm x\""]],
                &[&["sh", "-c", "rm x"]],
            ),
        ]);
    }

    /// A deny or ask rule no line can be read from, a quote never closed or a backslash with
    /// nothing after it, is kept and matches the argv its characters spell, as it did before a
    /// typed reading existed. It is named as a warning (PERM-5, PERM-11), and the rules beside it
    /// are kept. In `allow` the same text is a rule about those characters and is not named.
    #[test]
    fn a_deny_or_ask_rule_no_line_can_be_read_from_is_kept_as_written_and_named() {
        let cases = [
            (
                r#"Bash(sh -c "rm *)"#,
                Unreadable::UnclosedQuote,
                ["sh", "-c", "\"rm x"],
            ),
            (
                "Bash(sh -c 'rm *)",
                Unreadable::UnclosedQuote,
                ["sh", "-c", "'rm x"],
            ),
            (
                r#"Bash(echo "a\")"#,
                Unreadable::UnclosedQuote,
                ["echo", "\"a\\\"", ""],
            ),
            (
                r"Bash(echo a\)",
                Unreadable::TrailingBackslash,
                ["echo", "a\\", ""],
            ),
        ];
        for (written, reason, argv) in cases {
            assert!(reason.keeps_the_rule());
            let argv: Vec<&str> = argv.into_iter().filter(|word| !word.is_empty()).collect();
            let owned = [written.to_string(), "Bash(ls *)".to_string()];
            for (ruling, denied, asked) in [
                (Ruling::Deny, &owned[..], &[][..]),
                (Ruling::Ask, &[][..], &owned[..]),
            ] {
                let (permissions, rejected) = Permissions::parse(denied, asked, &[], &anchors());
                assert_eq!(rejected.len(), 1, "{written}");
                assert_eq!(rejected[0].reason, reason, "{written}");
                assert_eq!(rejected[0].text, written);
                assert_eq!(
                    permissions.for_command(&argv),
                    Decision::Ruled(ruling),
                    "{written} did not match the argv its characters spell"
                );
                assert_ne!(
                    permissions.for_command(&["ls", "x"]),
                    Decision::Unmatched,
                    "the rule beside {written} was dropped"
                );
            }
            let (permissions, rejected) =
                Permissions::parse(&[], &[], &[written.to_string()], &anchors());
            assert_eq!(rejected, Vec::new(), "{written} in allow");
            assert!(!permissions.is_empty());
        }
    }

    /// A program is one program under every spelling of its name that a volume opens as one file
    /// (PERM-5): on APFS `cafe` and a combining acute accent starts the file named `caf` and the
    /// precomposed letter. Both sides are put in the one form, so the rule covers the program in
    /// either spelling whichever one it is written in, in any case, and under a wrapper.
    #[test]
    fn a_deny_or_ask_rule_covers_a_program_in_every_canonical_spelling_of_its_name() {
        let nfc = "caf\u{e9}";
        let nfd = "cafe\u{301}";
        for rule in [format!("Bash({nfc} *)"), format!("Bash({nfd} *)")] {
            for (ruling, permissions) in restricting(&rule) {
                for argv in [
                    vec![nfc, "x"],
                    vec![nfd, "x"],
                    vec!["CAFE\u{301}", "x"],
                    vec!["CAF\u{c9}"],
                    vec!["timeout", "5", nfd, "x"],
                ] {
                    assert_eq!(
                        permissions.for_command(&argv),
                        Decision::Ruled(ruling),
                        "{ruling:?} {rule} did not cover {argv:?}"
                    );
                }
                for argv in [vec!["cafe", "x"], vec!["caf\u{e8}", "x"], vec!["x", nfd]] {
                    assert_eq!(
                        permissions.for_command(&argv),
                        Decision::Unmatched,
                        "{ruling:?} {rule} covered {argv:?}"
                    );
                }
            }
        }
    }

    /// Only the program word is put in canonical form: an argument is a name the program is handed
    /// and compared as written, as PERM-5 says of every word after it, and an allow rule is matched
    /// as written whatever it names.
    #[test]
    fn only_a_deny_or_ask_rules_program_word_is_compared_in_canonical_form() {
        for (ruling, permissions) in restricting("Bash(echo caf\u{e9})") {
            assert_eq!(
                permissions.for_command(&["echo", "caf\u{e9}"]),
                Decision::Ruled(ruling)
            );
            assert_eq!(
                permissions.for_command(&["echo", "cafe\u{301}"]),
                Decision::Unmatched
            );
        }
        assert_allow_rules_cover(&[(
            "Bash(caf\u{e9} *)",
            &[&["caf\u{e9}", "x"]],
            &[&["cafe\u{301}", "x"]],
        )]);
    }

    /// The shapes of the documented table, read as a deny or an ask rule: wherever the pattern puts
    /// the program word, the line's program word is compared without regard to case and with its
    /// suffixes taken off (PERM-5), and every later word is compared as written. The same lines
    /// are asked as the first stage and as a later stage, and an `allow` rule of the same shape
    /// grants none of the respelled ones.
    #[test]
    fn a_deny_or_ask_rule_of_each_documented_shape_reads_only_the_program_word_without_case() {
        let cases: &[(&str, &[&str], &[&str])] = &[
            (
                "Bash(npm run build)",
                &["NPM run build", "Npm.EXE run build", "npm.com run build"],
                &["npm RUN build", "NPM run Build", "NPM run build --watch"],
            ),
            (
                "Bash(npm run *)",
                &["NPM run", "NPM run test --watch", "npm.exe run"],
                &["NPM RUN build", "NPM install"],
            ),
            (
                "Bash(git log * main)",
                &["GIT log -5 main", "Git.exe log --oneline main"],
                &["GIT log -5 MAIN", "GIT log main"],
            ),
            (
                "Bash(* --version)",
                &["NODE --version", "node.exe --version"],
                &["NODE --VERSION", "NODE -v"],
            ),
            (
                "Bash(ls*)",
                &["LS -la", "LSOF", "Ls.exe -la"],
                &["echo LS", "xls"],
            ),
            ("Bash(ls *)", &["LS", "Ls -la"], &["LSOF", "xls"]),
        ];
        for (rule, matching, not_matching) in cases {
            for (permissions, expected) in [
                (rules(&[rule], &[], &[]), Ruling::Deny),
                (rules(&[], &[rule], &[]), Ruling::Ask),
            ] {
                for line in *matching {
                    assert_eq!(
                        permissions.for_command(&words(line)),
                        Decision::Ruled(expected),
                        "{rule} should match {line:?}"
                    );
                    assert_eq!(
                        permissions.for_pipeline(&[words("echo hi"), words(line)]),
                        Decision::Ruled(expected),
                        "{rule} should match {line:?} as a later stage"
                    );
                }
                for line in *not_matching {
                    assert_eq!(
                        permissions.for_command(&words(line)),
                        Decision::Unmatched,
                        "{rule} should not match {line:?}"
                    );
                    assert_eq!(
                        permissions.for_pipeline(&[words("echo hi"), words(line)]),
                        Decision::Unmatched,
                        "{rule} should not match {line:?} as a later stage"
                    );
                }
            }
            // A rule that opens with a star names no program, so it grants every spelling.
            if !rule.starts_with("Bash(*") {
                let allowing = rules(&[], &[], &[rule]);
                for line in *matching {
                    assert_eq!(
                        allowing.for_command(&words(line)),
                        Decision::Unmatched,
                        "an allow rule {rule} should not grant {line:?}"
                    );
                }
            }
        }
    }

    /// PERM-7. A rule typed from a keyboard is usually precomposed and a file may be stored
    /// decomposed, or the other way round; the rule is about the file, so either spelling of
    /// either side is covered, in a name, a tree, and a name under a directory.
    #[test]
    fn a_deny_or_ask_rule_covers_every_canonical_spelling_of_a_name() {
        let (nfc, nfd) = ("caf\u{e9}.md", "cafe\u{301}.md");
        for (written, asked) in [(nfc, nfd), (nfd, nfc), (nfc, nfc)] {
            let denied = rules(&[&format!("Read({written})")], &[], &[]);
            let asking = rules(&[], &[&format!("Edit({written})")], &[]);
            let tree = rules(
                &[&format!("Read({}/**)", written.trim_end_matches(".md"))],
                &[],
                &[],
            );
            assert_eq!(
                denied.for_path(Subject::Read, asked),
                Decision::Ruled(Ruling::Deny),
                "a deny rule {written:?} missed {asked:?}"
            );
            assert_eq!(
                denied.for_path(Subject::Read, &format!("docs/{asked}")),
                Decision::Ruled(Ruling::Deny)
            );
            assert_eq!(
                asking.for_path(Subject::Edit, asked),
                Decision::Ruled(Ruling::Ask),
                "an ask rule {written:?} missed {asked:?}"
            );
            assert_eq!(
                tree.for_path(
                    Subject::Read,
                    &format!("{}/a", asked.trim_end_matches(".md"))
                ),
                Decision::Ruled(Ruling::Deny)
            );
        }
        // Compatibility forms are not canonical equivalents.
        assert_eq!(
            rules(&["Read(\u{ff53}rc)"], &[], &[]).for_path(Subject::Read, "src"),
            Decision::Unmatched
        );
        assert_eq!(
            rules(&["Read(caf\u{e9}.md)"], &[], &[]).for_path(Subject::Read, "cafe.md"),
            Decision::Unmatched
        );
    }

    /// Whitespace at either end of a name is part of it where a path is bytes, so a rule about a
    /// name is not about the same name with whitespace at an end of it, and the path is matched as
    /// it was written (TRUST-2).
    #[test]
    fn a_rule_about_a_name_does_not_cover_the_name_with_whitespace_at_an_end() {
        let denied = rules(&["Read(.env)", "Read(secrets/**)"], &[], &[]);
        assert_eq!(
            denied.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
        for beneath in ["secrets/a", "secrets/ "] {
            assert_eq!(
                denied.for_path(Subject::Read, beneath),
                Decision::Ruled(Ruling::Deny),
                "a file named {beneath:?} is beneath `secrets`"
            );
        }
        for other in [".env ", " .env", ".env\u{a0}", "secrets /a"] {
            assert_eq!(
                denied.for_path(Subject::Read, other),
                Decision::Unmatched,
                "a rule about `.env` or `secrets` decided {other:?}"
            );
        }
    }

    /// A path specifier with whitespace at either end is not read, in any list and for both families
    /// that take a path (TRUST-2, PERM-11). Whitespace there is part of the name of a file that has
    /// it and as likely padding inside the brackets: read as the name, a deny rule typed with padding
    /// covers a file nobody meant, and trimmed, a rule about a file named with whitespace covers the
    /// file without it, an allow rule granting that file. The shapes are the names the awkward-names
    /// test cannot spell and the padded forms of a wildcard, an anchor and a tree, which a trimmed
    /// specifier reads as the blanket or anchored rule they were meant for.
    #[test]
    fn a_path_specifier_with_whitespace_at_an_end_is_reported_and_decides_nothing() {
        for whitespace in [" ", "\t", "\n", "\u{a0}", "\u{3000}"] {
            for family in ["Read", "Edit"] {
                for specifier in [
                    format!("./a.md{whitespace}"),
                    format!("a.md{whitespace}"),
                    format!("{whitespace}a.md"),
                    format!("{whitespace}.env{whitespace}"),
                    format!("./{whitespace}"),
                    format!("secrets/**{whitespace}"),
                    format!("{whitespace}*{whitespace}"),
                    format!("{whitespace}**"),
                    format!("{whitespace}~/.ssh/**"),
                    format!("{whitespace}//etc/**"),
                ] {
                    let written = format!("{family}({specifier})");
                    let rejected = Rule::parse(&written, &anchors()).expect_err(&written);
                    assert_eq!(
                        rejected.reason,
                        Unreadable::WhitespaceAtAnEnd,
                        "{written:?} was not reported for its whitespace"
                    );
                    assert_eq!(rejected.text, written);

                    let owned = vec![written.clone()];
                    let none: Vec<String> = Vec::new();
                    for (deny, ask, allow) in [
                        (&owned, &none, &none),
                        (&none, &owned, &none),
                        (&none, &none, &owned),
                    ] {
                        let (permissions, rejected) =
                            Permissions::parse(deny, ask, allow, &anchors());
                        assert_eq!(rejected.len(), 1, "{written:?} was not reported");
                        assert!(permissions.is_empty(), "{written:?} was kept");
                    }
                }
            }
        }
    }

    /// Whitespace between the first and last character of a path specifier is part of a name and
    /// nothing is wrong with it: a file called `my notes.md` has a rule, in every list. A name that
    /// starts with whitespace is written from `./` or `**/`, which put something in front of it, and
    /// is as much a name as the one without it.
    #[test]
    fn whitespace_inside_a_path_specifier_is_part_of_the_name() {
        for whitespace in [" ", "\t", "\u{a0}", "\u{3000}"] {
            for (written, named, without) in [
                (
                    format!("Read(./my{whitespace}notes.md)"),
                    format!("my{whitespace}notes.md"),
                    "mynotes.md",
                ),
                (
                    format!("Read(./{whitespace}a.md)"),
                    format!("{whitespace}a.md"),
                    "a.md",
                ),
                (
                    format!("Read(**/{whitespace}a.md)"),
                    format!("d/{whitespace}a.md"),
                    "d/a.md",
                ),
            ] {
                for (ruling, permissions) in [
                    (Ruling::Deny, rules(&[written.as_str()], &[], &[])),
                    (Ruling::Ask, rules(&[], &[written.as_str()], &[])),
                    (Ruling::Allow, rules(&[], &[], &[written.as_str()])),
                ] {
                    assert_eq!(
                        permissions.for_path(Subject::Read, &named),
                        Decision::Ruled(ruling),
                        "{written:?} ({ruling:?}) did not decide {named:?}"
                    );
                    assert_eq!(
                        permissions.for_path(Subject::Read, without),
                        Decision::Unmatched,
                        "{written:?} ({ruling:?}) decided the name without the whitespace"
                    );
                }
            }
        }
    }

    /// Brackets that hold nothing but whitespace say nothing that the bare family does not, so they
    /// are reported as empty brackets whatever whitespace is in them, as `Read()` is, and not as a
    /// path with whitespace at an end.
    #[test]
    fn brackets_holding_only_whitespace_are_empty_in_every_family() {
        for family in ["Read", "Edit", "Bash", "WebFetch", "WebSearch", "Mcp"] {
            for blank in ["", " ", "\t", "\n", "\u{a0}", "\u{3000}"] {
                let written = format!("{family}({blank})");
                let rejected = Rule::parse(&written, &anchors()).expect_err(&written);
                assert_eq!(
                    rejected.reason,
                    Unreadable::EmptyBrackets,
                    "{written:?} was not reported as empty"
                );
                assert_eq!(rejected.text, written);
            }
        }
    }

    /// A path specifier in double quotes is one name taken as written (PERM-3), in every list and
    /// for both families that take a path. It is the spelling of a name with whitespace at an end,
    /// a name of whitespace alone and a name holding a `*`: each is about that file and no other,
    /// where unquoted the same text is reported or is a wildcard.
    #[test]
    fn a_quoted_path_specifier_is_about_the_one_file_it_spells() {
        for (written, covered, not_covered) in [
            ("./a.md ", "a.md ", &["a.md", "a.md  ", " a.md"][..]),
            ("./a.md\u{a0}", "a.md\u{a0}", &["a.md", "a.md "][..]),
            ("./ ", " ", &["a", "  ", "\t"][..]),
            ("./\u{3000}", "\u{3000}", &[" ", "a"][..]),
            ("./*.md", "*.md", &["a.md", "b.md", "x*.md"][..]),
            ("./a*", "a*", &["a", "ab", "a*b"][..]),
            ("./**", "**", &["a", "d/a", "*"][..]),
            ("./d/*", "d/*", &["d/a", "e/d/*"][..]),
        ] {
            for family in ["Read", "Edit"] {
                let subject = if family == "Read" {
                    Subject::Read
                } else {
                    Subject::Edit
                };
                let text = format!("{family}(\"{written}\")");
                for (ruling, permissions) in [
                    (Ruling::Deny, rules(&[text.as_str()], &[], &[])),
                    (Ruling::Ask, rules(&[], &[text.as_str()], &[])),
                    (Ruling::Allow, rules(&[], &[], &[text.as_str()])),
                ] {
                    assert_eq!(
                        permissions.for_path(subject, covered),
                        Decision::Ruled(ruling),
                        "{text:?} ({ruling:?}) did not decide {covered:?}"
                    );
                    for other in not_covered {
                        assert_eq!(
                            permissions.for_path(subject, other),
                            Decision::Unmatched,
                            "{text:?} ({ruling:?}) decided {other:?}"
                        );
                    }
                }
            }
        }
    }

    /// A quoted name with no slash matches at any depth in every list, as an unquoted one does, and
    /// one written from `./` is the top of the workspace only (PERM-4).
    #[test]
    fn a_quoted_name_keeps_the_depth_an_unquoted_one_has() {
        let anywhere = rules(&["Read(\"*.md \")"], &[], &["Edit(\"*.md \")"]);
        for path in ["*.md ", "d/*.md ", "d/e/*.md "] {
            assert_eq!(
                anywhere.for_path(Subject::Read, path),
                Decision::Ruled(Ruling::Deny)
            );
            assert_eq!(
                anywhere.for_path(Subject::Edit, path),
                Decision::Ruled(Ruling::Allow)
            );
        }
        let top = rules(&["Read(\"./*.md \")"], &[], &["Edit(\"./*.md \")"]);
        assert_eq!(
            top.for_path(Subject::Read, "*.md "),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(top.for_path(Subject::Read, "d/*.md "), Decision::Unmatched);
        assert_eq!(top.for_path(Subject::Edit, "d/*.md "), Decision::Unmatched);
        // A directory named by a deny rule is the nested one too, and by an allow rule the top one.
        let directory = rules(&["Read(\"d*/x\")"], &[], &["Edit(\"d*/x\")"]);
        assert_eq!(
            directory.for_path(Subject::Read, "e/d*/x"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            directory.for_path(Subject::Edit, "e/d*/x"),
            Decision::Unmatched
        );
        assert_eq!(
            directory.for_path(Subject::Edit, "d*/x"),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// Only a specifier with a quote at each end is quoted, and padding outside the quotes is
    /// whitespace at an end. Quotes holding nothing are empty brackets. A quote at one end is part
    /// of a pattern as it was before, so no rule written without a pair of quotes changes meaning.
    #[test]
    fn a_quote_at_one_end_is_part_of_a_pattern_and_padding_outside_quotes_is_reported() {
        for written in ["Read( \"./a.md\")", "Edit(\"./a.md\" )"] {
            let rejected = Rule::parse(written, &anchors()).expect_err(written);
            assert_eq!(rejected.reason, Unreadable::WhitespaceAtAnEnd);
        }
        for written in ["Read(\"\")", "Edit(\"\")"] {
            let rejected = Rule::parse(written, &anchors()).expect_err(written);
            assert_eq!(rejected.reason, Unreadable::EmptyQuotedName, "{written}");
        }
        let rejected = Rule::parse("Read()", &anchors()).expect_err("empty");
        assert_eq!(rejected.reason, Unreadable::EmptyBrackets);
        let one_end = rules(&["Read(\"a*)", "Read(a*\")"], &[], &[]);
        assert_eq!(
            one_end.for_path(Subject::Read, "\"abc"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            one_end.for_path(Subject::Read, "abc\""),
            Decision::Ruled(Ruling::Deny)
        );
        // One more pair names a file whose name is itself quoted.
        let quoted_name = rules(&["Read(\"\"a\"\")"], &[], &[]);
        assert_eq!(
            quoted_name.for_path(Subject::Read, "\"a\""),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            quoted_name.for_path(Subject::Read, "a"),
            Decision::Unmatched
        );
        // The other families keep reading a quote as a character of the specifier.
        assert!(Rule::parse("Bash(\"ls\")", &anchors()).is_ok());
    }

    /// A lone quote is not a pair: it has a quote at one end only, so it is a pattern that names the
    /// file called `"`. An implementation that tests the first and last character separately sees
    /// the one quote as both ends and reads quotes holding nothing.
    #[test]
    fn a_lone_quote_is_a_pattern_for_the_file_called_a_quote() {
        let permissions = rules(&["Read(\")"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "\""),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "d/\""),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "a"),
            Decision::Unmatched
        );
        assert!(Rule::parse("Read(\")", &anchors()).is_ok());
    }

    /// One pair is removed and a quote in the middle of the name stays, so `"a"b"` is the file
    /// `a"b`. An implementation that removes every quote names `ab`, and one that refuses a quote
    /// inside the pair reports the rule; neither covers `a"b` alone.
    #[test]
    fn a_quote_inside_a_quoted_name_is_part_of_the_name() {
        let permissions = rules(&["Read(\"./a\"b\")"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "a\"b"),
            Decision::Ruled(Ruling::Deny)
        );
        for other in ["ab", "\"a\"b\"", "a\"", "b"] {
            assert_eq!(
                permissions.for_path(Subject::Read, other),
                Decision::Unmatched,
                "decided {other:?}"
            );
        }
    }

    /// A leading `**/` inside quotes is a segment called `**`, not the anchor that floats a pattern
    /// to any depth, so `"**/a"` is the file `a` in a directory called `**` and nothing else. An
    /// implementation that applies the `**/` anchor inside quotes covers `a` and `d/a` too.
    #[test]
    fn a_double_star_segment_inside_quotes_is_a_directory_called_that() {
        for (ruling, permissions) in [
            (Ruling::Deny, rules(&["Read(\"**/a\")"], &[], &[])),
            (Ruling::Allow, rules(&[], &[], &["Read(\"**/a\")"])),
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, "**/a"),
                Decision::Ruled(ruling)
            );
            for other in ["a", "d/a", "d/e/a", "x/a"] {
                assert_eq!(
                    permissions.for_path(Subject::Read, other),
                    Decision::Unmatched,
                    "{ruling:?} decided {other:?}"
                );
            }
        }
    }

    /// Where a backslash separates it is a separator inside quotes as it is outside them, since no
    /// file there has one in its name; where a slash is the only separator it is a byte of the name.
    #[test]
    fn a_backslash_inside_quotes_follows_the_hosts_separator() {
        let separating = rules_where_a_backslash_separates(&["Read(\"./d\\a \")"], &[], &[]);
        assert_eq!(
            separating.for_path(Subject::Read, "d/a "),
            Decision::Ruled(Ruling::Deny)
        );
        let ordinary = rules(&["Read(\"./d\\a \")"], &[], &[]);
        assert_eq!(
            ordinary.for_path(Subject::Read, "d\\a "),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            ordinary.for_path(Subject::Read, "d/a "),
            Decision::Unmatched
        );
    }

    /// Only a path is bytes. A command is words, a host is a name in lower case and a tool is an
    /// alias, so padding inside their brackets is dropped and the rule says what it says without it.
    #[test]
    fn padding_inside_the_brackets_of_a_command_host_or_tool_rule_is_dropped() {
        let permissions = rules(
            &["Bash( git push )", "WebFetch( domain:denied.test )"],
            &["Mcp( weather:get_alerts )"],
            &["Mcp(\tnews\u{a0})"],
        );
        assert_eq!(
            permissions.for_command(&["git", "push"]),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_host("denied.test"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_mcp("weather", "get_alerts"),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            permissions.for_mcp("news", "lookup"),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// A volume that folds case compares the two forms and the two cases together.
    #[test]
    fn a_canonical_spelling_is_covered_in_any_case_on_a_folding_volume() {
        let permissions =
            rules_on_a_volume_that_folds_case(true, &["Read(Caf\u{c9}/**)"], &[], &[]);
        for path in [
            "cafe\u{301}/a",
            "CAFE\u{301}/a",
            "caf\u{e9}/a",
            "CAF\u{c9}/a",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                Decision::Ruled(Ruling::Deny),
                "the rule missed {path:?}"
            );
        }
    }

    /// A grant stays as written, so it never reaches a file under a spelling nobody approved.
    #[test]
    fn an_allow_rule_is_matched_in_the_spelling_it_was_written_in() {
        let permissions = rules(&[], &[], &["Read(caf\u{e9}.md)"]);
        assert_eq!(
            permissions.for_path(Subject::Read, "caf\u{e9}.md"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "cafe\u{301}.md"),
            Decision::Unmatched
        );
    }

    /// Gitignore semantics: a specifier with no slash in it is a name and matches wherever it
    /// turns up, so the two spellings are one rule.
    #[test]
    fn a_bare_name_matches_at_any_depth_in_every_list() {
        for text in ["Read(.env)", "Read(**/.env)"] {
            let permissions = rules(&[text], &[], &[]);
            for path in [".env", "src/.env", "a/b/c/.env"] {
                assert_eq!(
                    permissions.for_path(Subject::Read, path),
                    Decision::Ruled(Ruling::Deny),
                    "{text} should cover {path}"
                );
            }
            assert_eq!(
                permissions.for_path(Subject::Read, "env"),
                Decision::Unmatched,
                "{text} should not cover a different name"
            );
        }
    }

    /// PERM-4: a bare name matches at any depth in `allow` as well as in `deny` and `ask`, which is
    /// where it differs from a pattern with a directory part: `Edit(src/**)` grants only the `src`
    /// at the top, and `Edit(notes.md)` grants a `notes.md` wherever it turns up. An implementation
    /// that floats a name only where it restricts leaves the nested copy out of `allow`.
    #[test]
    fn a_bare_name_matches_at_any_depth_in_allow_as_well_as_in_deny_and_ask() {
        for list in 0..3 {
            let rule = "Edit(notes.md)";
            let permissions = match list {
                0 => rules(&[rule], &[], &[]),
                1 => rules(&[], &[rule], &[]),
                _ => rules(&[], &[], &[rule]),
            };
            for path in ["notes.md", "docs/notes.md", "vendor/pkg/docs/notes.md"] {
                assert!(
                    matches!(
                        permissions.for_path(Subject::Edit, path),
                        Decision::Ruled(_)
                    ),
                    "list {list}: Edit(notes.md) missed {path}"
                );
            }
            assert_eq!(
                permissions.for_path(Subject::Edit, "docs/notes.txt"),
                Decision::Unmatched,
                "list {list}: Edit(notes.md) ruled a different name"
            );
        }
    }

    /// A volume that folds case opens `.ENV` when it is asked for `.env`, so a deny rule written
    /// in one spelling covers the other, whichever the planner writes.
    #[test]
    fn a_deny_rule_covers_the_case_spelling_a_folding_volume_would_open() {
        let permissions = rules_on_a_volume_that_folds_case(true, &["Read(.env)"], &[], &[]);
        for path in [".ENV", ".Env"] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                Decision::Ruled(Ruling::Deny),
                "{path} opens .env on this volume and was not covered"
            );
        }
        assert_eq!(
            permissions.for_path(Subject::Read, ".en v"),
            Decision::Unmatched
        );
    }

    /// The same folding across a tree: an anchored rule about `src` also covers `SRC`, whose
    /// segments reach the matcher lowered on both sides.
    #[test]
    fn a_tree_rule_covers_the_folded_spelling_of_its_path() {
        let permissions = rules_on_a_volume_that_folds_case(true, &["Read(src/**)"], &[], &[]);
        for path in ["src/x/y", "SRC/x/y", "Src/x/y", "\u{17f}rc/x/y"] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                Decision::Ruled(Ruling::Deny),
                "{path} was not covered"
            );
        }
    }

    /// A rule that grants is folded like one that restricts, because on a volume that folds the two
    /// spellings are one file.
    #[test]
    fn an_allow_rule_covers_the_folded_spelling_on_a_folding_volume() {
        let permissions = rules_on_a_volume_that_folds_case(true, &[], &[], &["Edit(Docs/**)"]);
        for path in ["Docs/a.md", "docs/a.md", "DOCS/a.md"] {
            assert_eq!(
                permissions.for_path(Subject::Edit, path),
                Decision::Ruled(Ruling::Allow),
                "{path} is the same file on this volume and was not granted"
            );
        }
    }

    /// The one-letter fold a grant is matched in joins `\u{17f}` with `s`, `\u{131}` with `i` and the
    /// Kelvin sign with `k`, which NTFS holds apart, so an allow rule for one name covers the other on
    /// a volume that folds case. A volume that does not fold case keeps them apart. This is the cost
    /// TRUST-2 records for a trust, read through the rules.
    #[test]
    fn an_allow_rule_covers_the_names_the_simple_fold_joins_where_the_volume_folds_case() {
        for (written, other) in [
            ("Edit(src/a.md)", "\u{17f}rc/a.md"),
            ("Edit(inc/a.md)", "\u{131}nc/a.md"),
            ("Edit(kit/a.md)", "\u{212a}it/a.md"),
        ] {
            let folding = rules_on_a_volume_that_folds_case(true, &[], &[], &[written]);
            assert_eq!(
                folding.for_path(Subject::Edit, other),
                Decision::Ruled(Ruling::Allow),
                "{written} no longer grants {other:?} on a volume that folds case"
            );
            let keeping = rules_on_a_volume_that_folds_case(false, &[], &[], &[written]);
            assert_eq!(
                keeping.for_path(Subject::Edit, other),
                Decision::Unmatched,
                "{written} grants {other:?} on a volume that keeps case"
            );
        }
    }

    /// NTFS holds `claß.md` and `class.md` apart and APFS opens one as the other, and the rules are
    /// not told which. A grant covers the spellings the one-letter fold joins and not the one only
    /// full case folding joins, so `Edit(claß.md)` never reaches a `class.md` that may be
    /// another file.
    #[test]
    fn an_allow_rule_does_not_reach_a_spelling_only_full_case_folding_joins() {
        for (written, same, other) in [
            (
                "Edit(cla\u{df}.md)",
                ["cla\u{df}.md", "CLA\u{df}.md"],
                "class.md",
            ),
            (
                "Edit(cla\u{df}.md)",
                ["cla\u{1e9e}.md", "Cla\u{df}.MD"],
                "CLASS.md",
            ),
            ("Edit(class.md)", ["class.md", "CLASS.md"], "cla\u{df}.md"),
            (
                "Edit(cla\u{df}/**)",
                ["cla\u{df}/a", "CLA\u{df}/a"],
                "class/a",
            ),
            (
                "Edit(a/cla\u{df}/**)",
                ["a/cla\u{df}/b", "A/CLA\u{df}/b"],
                "a/class/b",
            ),
        ] {
            let permissions = rules_on_a_volume_that_folds_case(true, &[], &[], &[written]);
            for path in same {
                assert_eq!(
                    permissions.for_path(Subject::Edit, path),
                    Decision::Ruled(Ruling::Allow),
                    "{written} should grant {path:?}"
                );
            }
            assert_eq!(
                permissions.for_path(Subject::Edit, other),
                Decision::Unmatched,
                "{written} granted {other:?}, which only full case folding joins to it"
            );
        }
    }

    /// The other polarities keep the full fold: a rule that restricts is read for the other
    /// spelling, because on a volume that opens one as the other a rule that missed it would leave
    /// the file open.
    #[test]
    fn a_deny_or_ask_rule_covers_a_spelling_only_full_case_folding_joins() {
        for (written, path) in [
            ("Read(cla\u{df}.md)", "class.md"),
            ("Read(class.md)", "cla\u{df}.md"),
            ("Read(class.md)", "CLA\u{df}.MD"),
            ("Read(cla\u{df}/**)", "class/a"),
            ("Read(class/**)", "cla\u{df}/a"),
            ("Read(a/cla\u{df}.md)", "a/class.md"),
        ] {
            for (ruling, permissions) in [
                (
                    Ruling::Deny,
                    rules_on_a_volume_that_folds_case(true, &[written], &[], &[]),
                ),
                (
                    Ruling::Ask,
                    rules_on_a_volume_that_folds_case(true, &[], &[written], &[]),
                ),
            ] {
                assert_eq!(
                    permissions.for_path(Subject::Read, path),
                    Decision::Ruled(ruling),
                    "{written} in the {ruling} list did not cover {path:?}"
                );
            }
        }
    }

    /// An allow rule does not undo a restriction of the spelling it does not reach, and a
    /// restriction of either spelling still decides both.
    #[test]
    fn a_deny_rule_decides_a_spelling_only_full_case_folding_joins_whatever_a_grant_says() {
        let permissions = rules_on_a_volume_that_folds_case(
            true,
            &["Edit(class.md)"],
            &[],
            &["Edit(cla\u{df}.md)"],
        );
        for path in ["class.md", "cla\u{df}.md"] {
            assert_eq!(
                permissions.for_path(Subject::Edit, path),
                Decision::Ruled(Ruling::Deny),
                "{path:?} was not refused"
            );
        }
    }

    /// On a volume that keeps `Docs` and `docs` apart they are two files, so a rule about one
    /// decides nothing about the other, in both polarities. Folding here would widen a grant to a
    /// file the person never named.
    #[test]
    fn a_rule_does_not_cover_a_case_variant_on_a_volume_that_keeps_them_apart() {
        let allowing = rules_on_a_volume_that_folds_case(false, &[], &[], &["Edit(Docs/**)"]);
        assert_eq!(
            allowing.for_path(Subject::Edit, "Docs/a.md"),
            Decision::Ruled(Ruling::Allow)
        );
        for path in ["docs/a.md", "DOCS/a.md"] {
            assert_eq!(
                allowing.for_path(Subject::Edit, path),
                Decision::Unmatched,
                "{path} is a different file on this volume and was granted"
            );
        }

        let denying = rules_on_a_volume_that_folds_case(false, &["Read(.env)"], &[], &[]);
        assert_eq!(
            denying.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            denying.for_path(Subject::Read, ".ENV"),
            Decision::Unmatched,
            ".ENV is a different file on this volume and was denied"
        );
    }

    /// Rules read with no answer about the volume compare bytes, which is what a caller that
    /// cannot tell gets: a probe that fails must not widen a rule.
    #[test]
    fn rules_read_without_an_answer_about_the_volume_compare_bytes() {
        let permissions = rules(&[], &[], &["Edit(Docs/**)"]);
        assert_eq!(
            permissions.for_path(Subject::Edit, "docs/a.md"),
            Decision::Unmatched
        );
        assert!(!Anchors::none().folds_case);
    }

    /// Rules read where the volume could not be asked.
    fn rules_where_the_volume_could_not_be_asked(
        deny: &[&str],
        ask: &[&str],
        allow: &[&str],
    ) -> Permissions {
        let anchors = Anchors {
            case_unknown: true,
            ..anchors()
        };
        read_with(&anchors, deny, ask, allow)
    }

    /// PERM-3. Where the caller could not tell whether the volume folds case, a rule that restricts
    /// is read as on a volume that folds: `Read(.env)` in `deny` or `ask` covers `.ENV`, since a
    /// file a folding volume opens under either spelling is otherwise left to the planner, and the
    /// extra file a refusal covers on a volume that does not fold grants nothing.
    #[test]
    fn a_deny_or_ask_rule_folds_case_where_the_volume_could_not_be_asked() {
        for (written, path) in [
            ("Read(.env)", ".ENV"),
            ("Read(src/**)", "SRC/x/y"),
            ("Read(Docs/**)", "docs/a.md"),
            ("Read(cla\u{df}.md)", "class.md"),
        ] {
            for (ruling, permissions) in [
                (
                    Ruling::Deny,
                    rules_where_the_volume_could_not_be_asked(&[written], &[], &[]),
                ),
                (
                    Ruling::Ask,
                    rules_where_the_volume_could_not_be_asked(&[], &[written], &[]),
                ),
            ] {
                assert_eq!(
                    permissions.for_path(Subject::Read, path),
                    Decision::Ruled(ruling),
                    "{written} in the {ruling} list did not cover {path:?}"
                );
            }
        }
    }

    /// PERM-3. The same unknown answer leaves a rule that grants as written, in the spelling it
    /// names and no other, so a failed probe never grants a file nobody named. A refusal beside it
    /// still wins over the grant for the spelling it covers.
    #[test]
    fn an_allow_rule_compares_bytes_where_the_volume_could_not_be_asked() {
        let permissions = rules_where_the_volume_could_not_be_asked(&[], &[], &["Edit(Docs/**)"]);
        assert_eq!(
            permissions.for_path(Subject::Edit, "Docs/a.md"),
            Decision::Ruled(Ruling::Allow)
        );
        for path in ["docs/a.md", "DOCS/a.md"] {
            assert_eq!(
                permissions.for_path(Subject::Edit, path),
                Decision::Unmatched,
                "{path} may be another file and was granted"
            );
        }

        let both = rules_where_the_volume_could_not_be_asked(
            &["Edit(secret.md)"],
            &[],
            &["Edit(Docs/**)"],
        );
        assert_eq!(
            both.for_path(Subject::Edit, "SECRET.md"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            both.for_path(Subject::Edit, "Docs/a.md"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            both.for_path(Subject::Edit, "docs/a.md"),
            Decision::Unmatched
        );
    }

    /// PERM-3, CHECKOUT-9. The copy of a rule for a checkout follows the list it is in: a refusal
    /// written with `Class` is copied under a checkout of `class` where the answer is unknown, and
    /// a grant is not.
    #[test]
    fn a_copy_for_a_checkout_folds_a_refusal_and_not_a_grant_where_the_volume_could_not_be_asked() {
        let mut permissions = rules_where_the_volume_could_not_be_asked(
            &["Read(//work/Class/secrets/**)"],
            &["Read(//work/Class/asked/**)"],
            &["Read(//work/Class/granted/**)"],
        );
        permissions.copy_beneath("/work/class", "/state/c1");
        for (path, decision) in [
            ("/state/c1/secrets/key", Decision::Ruled(Ruling::Deny)),
            ("/state/c1/asked/notes", Decision::Ruled(Ruling::Ask)),
            ("/state/c1/granted/file", Decision::Unmatched),
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                decision,
                "{path} was ruled wrongly under a copy for a checkout of /work/class"
            );
        }
    }

    /// The documented asymmetry, and the reason for it: a rule that restricts should cover the
    /// nested copy of what it named, in `deny` and in `ask`, and a rule that grants should cover
    /// what it named. An implementation that floats only the `deny` list leaves the nested copy
    /// unasked about.
    #[test]
    fn a_single_segment_directory_floats_when_it_restricts_and_not_when_it_grants() {
        for (list, ruling) in [("deny", Ruling::Deny), ("ask", Ruling::Ask)] {
            let rule = "Edit(src/**)";
            let restricting = match ruling {
                Ruling::Deny => rules(&[rule], &[], &[]),
                _ => rules(&[], &[rule], &[]),
            };
            assert_eq!(
                restricting.for_path(Subject::Edit, "src/app.ts"),
                Decision::Ruled(ruling),
                "list {list}: src/** missed the workspace's own src"
            );
            assert_eq!(
                restricting.for_path(Subject::Edit, "vendor/pkg/src/lib.js"),
                Decision::Ruled(ruling),
                "list {list}: src/** did not float to the nested copy"
            );
        }

        let allowing = rules(&[], &[], &["Edit(src/**)"]);
        assert_eq!(
            allowing.for_path(Subject::Edit, "src/app.ts"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            allowing.for_path(Subject::Edit, "vendor/pkg/src/lib.js"),
            Decision::Unmatched
        );
    }

    /// PERM-4: the floating is decided by where the pattern starts, a plain directory name, and not
    /// by how many segments follow it. `src/lib/**` has three segments and floats in `deny` and in
    /// `ask` to the `src/lib` under any directory, but only to a `src/lib` and not to a `lib` or
    /// to another child of `src`. In `allow` it grants the top `src/lib` alone, and the same
    /// pattern written from `./` stays at the top in all three lists. An implementation that
    /// floats only a two-segment pattern leaves the nested copy of `src/lib` unruled.
    #[test]
    fn a_relative_pattern_of_several_plain_segments_floats_when_it_restricts_and_not_when_it_grants()
     {
        for (list, ruling) in [("deny", Ruling::Deny), ("ask", Ruling::Ask)] {
            let rule = "Edit(src/lib/**)";
            let restricting = match ruling {
                Ruling::Deny => rules(&[rule], &[], &[]),
                _ => rules(&[], &[rule], &[]),
            };
            for path in ["src/lib/a.ts", "vendor/pkg/src/lib/a.js"] {
                assert_eq!(
                    restricting.for_path(Subject::Edit, path),
                    Decision::Ruled(ruling),
                    "list {list}: src/lib/** did not rule {path}"
                );
            }
            for path in ["vendor/pkg/src/other.js", "lib/a.ts"] {
                assert_eq!(
                    restricting.for_path(Subject::Edit, path),
                    Decision::Unmatched,
                    "list {list}: src/lib/** ruled {path}, which is not a src/lib"
                );
            }
        }

        let allowing = rules(&[], &[], &["Edit(src/lib/**)"]);
        assert_eq!(
            allowing.for_path(Subject::Edit, "src/lib/a.ts"),
            Decision::Ruled(Ruling::Allow),
            "allow: src/lib/** missed the workspace's own src/lib"
        );
        assert_eq!(
            allowing.for_path(Subject::Edit, "vendor/pkg/src/lib/a.js"),
            Decision::Unmatched,
            "allow: src/lib/** granted the nested copy"
        );

        for list in 0..3 {
            let rule = "Edit(./src/lib/**)";
            let anchored = match list {
                0 => rules(&[rule], &[], &[]),
                1 => rules(&[], &[rule], &[]),
                _ => rules(&[], &[], &[rule]),
            };
            assert!(
                matches!(
                    anchored.for_path(Subject::Edit, "src/lib/a.ts"),
                    Decision::Ruled(_)
                ),
                "list {list}: ./src/lib/** missed the workspace's own src/lib"
            );
            assert_eq!(
                anchored.for_path(Subject::Edit, "vendor/pkg/src/lib/a.js"),
                Decision::Unmatched,
                "list {list}: ./src/lib/** floated to a nested copy"
            );
        }
    }

    /// PERM-3: `./x` starts at the workspace, and only a specifier with no slash in it is a name
    /// that matches at any depth, so a one-segment `./x` is the top-level `x` in every list.
    #[test]
    fn a_dotted_single_segment_starts_at_the_workspace_in_every_list() {
        for list in 0..3 {
            let rule = "Edit(./notes.md)";
            let permissions = match list {
                0 => rules(&[rule], &[], &[]),
                1 => rules(&[], &[rule], &[]),
                _ => rules(&[], &[], &[rule]),
            };
            assert!(
                matches!(
                    permissions.for_path(Subject::Edit, "notes.md"),
                    Decision::Ruled(_)
                ),
                "list {list}: ./notes.md missed the workspace's own notes.md"
            );
            assert_eq!(
                permissions.for_path(Subject::Edit, "vendor/pkg/notes.md"),
                Decision::Unmatched,
                "list {list}: ./notes.md floated to a nested copy"
            );
        }
        // The undotted spelling is a name and still matches at any depth.
        assert_eq!(
            rules(&[], &[], &["Edit(notes.md)"]).for_path(Subject::Edit, "vendor/pkg/notes.md"),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// PERM-4: `./src/**` names the `src` at the top of the workspace in every list, so a deny or
    /// ask rule written that way does not reach the nested copy that `src/**` reaches. It is the
    /// spelling a `/x` rule from a checkout's settings file is read as (PERM-3), and there it pins
    /// the rule to one place.
    #[test]
    fn a_dotted_pattern_of_several_segments_stays_at_the_top_in_every_list() {
        for list in 0..3 {
            let rule = "Edit(./src/**)";
            let permissions = match list {
                0 => rules(&[rule], &[], &[]),
                1 => rules(&[], &[rule], &[]),
                _ => rules(&[], &[], &[rule]),
            };
            assert!(
                matches!(
                    permissions.for_path(Subject::Edit, "src/app.ts"),
                    Decision::Ruled(_)
                ),
                "list {list}: ./src/** missed the workspace's own src"
            );
            assert_eq!(
                permissions.for_path(Subject::Edit, "vendor/pkg/src/lib.js"),
                Decision::Unmatched,
                "list {list}: ./src/** floated to a nested copy"
            );
        }
    }

    /// PERM-4: a pattern naming a file under a plain directory, `a/b.md`, floats like a directory
    /// pattern does: in `deny` and in `ask` it covers the `a/b.md` under any directory, in `allow` it
    /// grants the one at the top, and written from `./` it stays at the top in all three lists. An
    /// implementation that floats a pattern only when its last segment is a glob leaves
    /// `vendor/a/b.md` unruled by a deny or ask rule.
    #[test]
    fn a_relative_pattern_naming_a_file_floats_when_it_restricts_and_not_when_it_grants() {
        for (list, ruling) in [("deny", Ruling::Deny), ("ask", Ruling::Ask)] {
            let rule = "Edit(a/b.md)";
            let restricting = match ruling {
                Ruling::Deny => rules(&[rule], &[], &[]),
                _ => rules(&[], &[rule], &[]),
            };
            for path in ["a/b.md", "vendor/a/b.md"] {
                assert_eq!(
                    restricting.for_path(Subject::Edit, path),
                    Decision::Ruled(ruling),
                    "list {list}: a/b.md did not rule {path}"
                );
            }
            for path in ["b.md", "vendor/b/b.md"] {
                assert_eq!(
                    restricting.for_path(Subject::Edit, path),
                    Decision::Unmatched,
                    "list {list}: a/b.md ruled {path}, which is not an a/b.md"
                );
            }
        }

        let allowing = rules(&[], &[], &["Edit(a/b.md)"]);
        assert_eq!(
            allowing.for_path(Subject::Edit, "a/b.md"),
            Decision::Ruled(Ruling::Allow),
            "allow: a/b.md missed the workspace's own a/b.md"
        );
        assert_eq!(
            allowing.for_path(Subject::Edit, "vendor/a/b.md"),
            Decision::Unmatched,
            "allow: a/b.md granted the nested copy"
        );

        for list in 0..3 {
            let rule = "Edit(./a/b.md)";
            let anchored = match list {
                0 => rules(&[rule], &[], &[]),
                1 => rules(&[], &[rule], &[]),
                _ => rules(&[], &[], &[rule]),
            };
            assert!(
                matches!(
                    anchored.for_path(Subject::Edit, "a/b.md"),
                    Decision::Ruled(_)
                ),
                "list {list}: ./a/b.md missed the workspace's own a/b.md"
            );
            assert_eq!(
                anchored.for_path(Subject::Edit, "vendor/a/b.md"),
                Decision::Unmatched,
                "list {list}: ./a/b.md floated to a nested copy"
            );
        }
    }

    /// PERM-4: a pattern whose first segment holds a `*` does not float, whatever follows it, in
    /// `deny` and in `ask` as in `allow`. `*/src/**` covers the `src` one directory down and not a
    /// `src` under two. An implementation that floats any pattern with a directory part reaches
    /// `a/b/src/x` as well.
    #[test]
    fn a_pattern_whose_first_segment_holds_a_star_does_not_float_in_any_list() {
        for list in 0..3 {
            let rule = "Edit(*/src/**)";
            let (permissions, ruling) = match list {
                0 => (rules(&[rule], &[], &[]), Ruling::Deny),
                1 => (rules(&[], &[rule], &[]), Ruling::Ask),
                _ => (rules(&[], &[], &[rule]), Ruling::Allow),
            };
            assert_eq!(
                permissions.for_path(Subject::Edit, "a/src/x"),
                Decision::Ruled(ruling),
                "list {list}: */src/** missed the src one directory down"
            );
            assert_eq!(
                permissions.for_path(Subject::Edit, "a/b/src/x"),
                Decision::Unmatched,
                "list {list}: */src/** floated to a src two directories down"
            );
        }
    }

    /// An anchored pattern means the place it names, in every list, which is how somebody pins a
    /// rule to one directory when the floating kind would have caught more.
    #[test]
    fn an_anchored_pattern_matches_only_where_it_is_anchored() {
        for list in 0..3 {
            let rule = "Edit(/src/**)";
            let permissions = match list {
                0 => rules(&[rule], &[], &[]),
                1 => rules(&[], &[rule], &[]),
                _ => rules(&[], &[], &[rule]),
            };
            // A single slash anchors at the settings file's own directory, which is not the
            // workspace: this is the trap Claude Code's documentation warns about.
            assert_eq!(
                permissions.for_path(Subject::Edit, "src/app.ts"),
                Decision::Unmatched,
                "list {list}: a settings-anchored rule matched a workspace path"
            );
            assert_eq!(
                permissions.for_path(Subject::Edit, "/home/someone/.bravebot/src/app.ts"),
                Decision::Ruled(match list {
                    0 => Ruling::Deny,
                    1 => Ruling::Ask,
                    _ => Ruling::Allow,
                }),
                "list {list}: a settings-anchored rule missed its own directory"
            );
        }
    }

    /// The four anchors, each pointing where its own leader says.
    #[test]
    fn each_anchor_points_where_its_leader_says() {
        let permissions = rules(
            &[
                "Read(//etc/shadow)",
                "Read(~/.ssh/**)",
                "Read(/kept/**)",
                "Read(./local/**)",
            ],
            &[],
            &[],
        );
        for path in [
            "/etc/shadow",
            "/home/someone/.ssh/id_rsa",
            "/home/someone/.bravebot/kept/thing",
            "local/thing",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                Decision::Ruled(Ruling::Deny),
                "{path} was not covered"
            );
        }
        // A single leading slash is not the filesystem root, which is the documented trap.
        assert_eq!(
            permissions.for_path(Subject::Read, "/kept/thing"),
            Decision::Unmatched
        );
    }

    /// A relative rule and an absolute one are about different paths, and neither reaches into
    /// the other's namespace. A pattern is matched against the path as a gate holds it, and a rule
    /// written one way says nothing about a path spelled the other.
    #[test]
    fn a_relative_rule_says_nothing_about_an_absolute_path() {
        let permissions = rules(&["Read(secrets/**)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "secrets/key"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/secrets/key"),
            Decision::Unmatched
        );
    }

    /// PERM-7: a `deny` or `ask` path rule is followed from the segments before its first `*`, keyed
    /// as a gate holds a path, and a name or a leading `**` from the segments after it. A pattern
    /// that starts with any other star, a rule that is not about a path and an `allow` rule have
    /// nothing to follow. A `..` is resolved when the rule is read (PERM-3), so `../up/**` is
    /// followed as the full path it names.
    #[test]
    fn a_restricting_path_rule_is_followed_from_the_segments_before_its_first_star() {
        let mut permissions = rules(
            &[
                "Read(linked/*/key)",
                "Read(.env)",
                "Read(*.log)",
                "Read(**/x)",
                "Read(../up/**)",
                "Read(//abs/dir/**)",
                "Read(~/notes.md)",
                "Bash(ls)",
            ],
            &["Edit(a/b.md)"],
            &["Read(granted/**)"],
        );
        let asked = std::cell::RefCell::new(Vec::new());
        permissions.follow_links(|prefix| {
            asked.borrow_mut().push(prefix.to_string());
            None
        });
        assert_eq!(
            asked.into_inner(),
            [
                "linked",
                ".env",
                "x",
                "/home/someone/up",
                "/abs/dir",
                "/home/someone/notes.md",
                "a/b.md"
            ],
            "a rule was followed from the wrong segments, or one with nothing to follow was asked about"
        );
    }

    /// Rejects: bytes only, and the root's answer for every segment. The workspace is
    /// `/home/Proj/x` and the rule names `/home/proj`, which differ by case alone in `/home`: the
    /// rule covers the workspace where `/home` folds, whatever the root says, and not where it keeps.
    #[test]
    fn a_rule_on_an_ancestor_in_another_case_covers_the_workspace_where_its_directory_folds() {
        let covered = |root, home| {
            let source = CaseSource::asked(Dirs(vec![("/", root), ("/home", home)]));
            let mut permissions = read_asked(source, &["Read(//home/proj/**)"], &[], &[]);
            permissions.cover_workspace("/home/Proj/x");
            permissions.for_path(Subject::Read, "src/a.rs")
        };
        assert_eq!(
            covered(CaseFolding::Keeps, CaseFolding::Folds),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            covered(CaseFolding::Folds, CaseFolding::Keeps),
            Decision::Unmatched
        );
    }

    /// PERM-7. A `deny` or `ask` rule about a place above the workspace covers the workspace under
    /// the relative name the file tools ask by, in the shapes that name an ancestor: `~/**`, `~/`,
    /// `~/*/` and `//` with the workspace at `/home/someone/proj`. A rule about the workspace's
    /// own place is not changed by this pass (it is spelled relative by the caller that follows
    /// links), so only the rule on an ancestor gains a spelling.
    #[test]
    fn a_rule_on_an_ancestor_of_the_workspace_covers_the_workspace_by_its_relative_name() {
        for rule in [
            "Read(~/**)",
            "Read(~/)",
            "Read(~)",
            "Read(~/*/**)",
            "Read(~/*)",
            "Read(//home/**)",
            "Read(//home/someone/**)",
            "Read(//**)",
            "Read(//)",
            "Read(**/proj/**)",
        ] {
            for (list, subject, ruling) in [
                (0, Subject::Read, Ruling::Deny),
                (1, Subject::Read, Ruling::Ask),
            ] {
                let written = [rule];
                let mut permissions = match list {
                    0 => rules(&written, &[], &[]),
                    _ => rules(&[], &written, &[]),
                };
                permissions.cover_workspace("/home/someone/proj");
                for path in ["secrets/canary.txt", "a", ".env"] {
                    let covered = permissions.for_path(subject, path) == Decision::Ruled(ruling);
                    // `Read(~)` is a file named `~` and `Read(**/proj/**)` is about a directory of
                    // that name inside the workspace, so neither is a rule about an ancestor.
                    let about_an_ancestor = !matches!(rule, "Read(~)" | "Read(**/proj/**)");
                    assert_eq!(
                        covered, about_an_ancestor,
                        "{rule} as {ruling} on {path} in a workspace below the home directory"
                    );
                }
            }
        }
    }

    /// PERM-7. A rule about a place that is not an ancestor of the workspace, a sibling, a
    /// descendant of it or a place whose name only starts as an ancestor's does, gains no relative
    /// spelling, and an `allow` rule on an ancestor is matched as written.
    #[test]
    fn a_rule_that_is_not_on_an_ancestor_of_the_workspace_gains_no_relative_name() {
        let mut permissions = rules(
            &[
                "Read(~/sibling/**)",
                "Read(~/pro/**)",
                "Read(~/proj-two/**)",
                "Read(~/proj/deeper/**)",
                "Read(//home/someone-else/**)",
            ],
            &["Edit(~/sibling/**)"],
            &["Read(~/**)"],
        );
        permissions.cover_workspace("/home/someone/proj");
        for path in ["secrets/canary.txt", "deeper/a", "sibling/a", "pro/a"] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                Decision::Unmatched,
                "{path} was covered by a rule that is not on an ancestor, or by the allow rule `~/**`"
            );
        }
        assert_eq!(
            permissions.for_path(Subject::Edit, "sibling/a"),
            Decision::Unmatched
        );
    }

    /// PERM-7. A `Read` rule on an ancestor stays one rule, and the relative name it adds is not a
    /// rule that floats: `Read(~/*/secrets/**)` in `~/proj` covers `secrets` at the top of the
    /// workspace and not a `secrets` nested in another directory.
    #[test]
    fn the_relative_name_of_a_rule_on_an_ancestor_is_covered_at_that_place_only() {
        let mut permissions = rules(&["Read(~/*/secrets/**)"], &[], &[]);
        permissions.cover_workspace("/home/someone/proj");
        assert_eq!(
            permissions.for_path(Subject::Read, "secrets/canary.txt"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "vendor/secrets/canary.txt"),
            Decision::Unmatched,
            "the relative spelling floated to every directory of that name"
        );
        assert_eq!(
            permissions.len(),
            1,
            "the added spelling was counted as a rule"
        );
    }

    /// PERM-7. Where the volume folds case, a rule on an ancestor written in another case still
    /// covers the workspace, and where it does not, the spelling is compared as written.
    #[test]
    fn a_rule_on_an_ancestor_is_matched_in_the_case_the_volume_folds() {
        for (folds_case, covered) in [(true, true), (false, false)] {
            let mut permissions = rules_on_a_volume_that_folds_case(
                folds_case,
                &["Read(//HOME/someone/**)"],
                &[],
                &[],
            );
            permissions.cover_workspace("/home/someone/proj");
            assert_eq!(
                permissions.for_path(Subject::Read, "a.txt") == Decision::Ruled(Ruling::Deny),
                covered,
                "folds_case {folds_case}"
            );
        }
    }

    /// PERM-7. A rule on an ancestor written in one Unicode form of a directory's name covers a
    /// workspace stored under another, as a rule about a file is.
    #[test]
    fn a_rule_on_an_ancestor_is_matched_by_canonical_equivalence() {
        let mut permissions = rules(&["Read(//home/caf\u{e9}/**)"], &[], &[]);
        permissions.cover_workspace("/home/cafe\u{301}/proj");
        assert_eq!(
            permissions.for_path(Subject::Read, "a.txt"),
            Decision::Ruled(Ruling::Deny)
        );
        let mut other = rules(&["Read(//home/caf\u{e9}/**)"], &[], &[]);
        other.cover_workspace("/home/cafe/proj");
        assert_eq!(
            other.for_path(Subject::Read, "a.txt"),
            Decision::Unmatched,
            "a different name was read as the same directory"
        );
    }

    /// PERM-3, PERM-7. Where the volume could not be asked about case, a `deny` rule on an
    /// ancestor of the workspace is stored folded, so the workspace is keyed folded too and the
    /// rule covers the workspace under the relative name the file tools ask by, as it covers the
    /// full path. A workspace at a mount root is in this state.
    #[test]
    fn a_deny_rule_on_an_ancestor_covers_the_workspace_by_its_relative_name_where_the_volume_could_not_be_asked()
     {
        let mut permissions =
            rules_where_the_volume_could_not_be_asked(&["Read(//Volumes/**)"], &[], &[]);
        permissions.cover_workspace("/Volumes/BravePoc");
        assert_eq!(
            permissions.for_path(Subject::Read, "/Volumes/BravePoc/secrets/.env"),
            Decision::Ruled(Ruling::Deny),
            "the rule stopped covering the full path of the file"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "secrets/.env"),
            Decision::Ruled(Ruling::Deny),
            "the rule on an ancestor did not cover the relative name of a file in the workspace"
        );
    }

    /// PERM-3, PERM-7. The same for an `ask` rule about writing: where the volume could not be
    /// asked, an `Edit` rule on an ancestor of the workspace asks for a write under the relative
    /// name as it does under the full path.
    #[test]
    fn an_ask_rule_on_an_ancestor_covers_the_workspace_by_its_relative_name_where_the_volume_could_not_be_asked()
     {
        let mut permissions =
            rules_where_the_volume_could_not_be_asked(&[], &["Edit(//Volumes/**)"], &[]);
        permissions.cover_workspace("/Volumes/BravePoc");
        assert_eq!(
            permissions.for_path(Subject::Edit, "/Volumes/BravePoc/secrets/.env"),
            Decision::Ruled(Ruling::Ask),
            "the rule stopped covering the full path of the file"
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "secrets/.env"),
            Decision::Ruled(Ruling::Ask),
            "the rule on an ancestor did not cover the relative name of a file in the workspace"
        );
    }

    /// PERM-3, PERM-7. Where the volume could not be asked, a rule on an ancestor written in
    /// another case than the workspace's name still covers the workspace under its relative name,
    /// as it does where the volume is known to fold case.
    #[test]
    fn a_rule_on_an_ancestor_in_another_case_covers_the_workspace_where_the_volume_could_not_be_asked()
     {
        for (written, subject, ruling) in [
            ("Read(//volumes/**)", Subject::Read, Ruling::Deny),
            ("Edit(//volumes/**)", Subject::Edit, Ruling::Ask),
        ] {
            let mut permissions = match ruling {
                Ruling::Deny => rules_where_the_volume_could_not_be_asked(&[written], &[], &[]),
                _ => rules_where_the_volume_could_not_be_asked(&[], &[written], &[]),
            };
            permissions.cover_workspace("/Volumes/BravePoc");
            assert_eq!(
                permissions.for_path(subject, "secrets/.env"),
                Decision::Ruled(ruling),
                "{written} in the {ruling} list did not cover the relative name of a file in a workspace spelled in another case"
            );
        }
    }

    /// PERM-3, PERM-7. Where the volume could not be asked, an `allow` rule on an ancestor of the
    /// workspace is still compared byte for byte and gains no relative name, so the fold the
    /// refusals are read in never widens a grant.
    #[test]
    fn an_allow_rule_on_an_ancestor_gains_no_relative_name_where_the_volume_could_not_be_asked() {
        for written in ["Edit(//Volumes/**)", "Edit(//volumes/**)"] {
            let mut permissions = rules_where_the_volume_could_not_be_asked(&[], &[], &[written]);
            permissions.cover_workspace("/Volumes/BravePoc");
            assert_eq!(
                permissions.for_path(Subject::Edit, "secrets/.env"),
                Decision::Unmatched,
                "{written} in the allow list granted a relative name"
            );
        }
        let permissions =
            rules_where_the_volume_could_not_be_asked(&[], &[], &["Edit(//Volumes/**)"]);
        assert_eq!(
            permissions.for_path(Subject::Edit, "/Volumes/BravePoc/secrets/.env"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "/volumes/BravePoc/secrets/.env"),
            Decision::Unmatched,
            "an allow rule was compared folded where the volume could not be asked"
        );
    }

    /// CHECKOUT-9. A rule about a full path under the working directory also covers the same
    /// place under the checkout, in every list. A rule about a place outside it, a pattern whose
    /// written-out stretch stops short of it, and a relative rule gain nothing, so the copy is not
    /// a widening of what the rule says.
    #[test]
    fn a_rule_under_the_working_directory_is_copied_to_the_checkout() {
        let mut permissions = rules(
            &["Read(//work/repo/secrets/key.pem)", "Edit(//work/repo/**)"],
            &["Read(//work/repo/ask/**)"],
            &["Read(//work/repo/granted/**)"],
        );
        permissions.copy_beneath("/work/repo", "/state/c1");
        for (subject, path, decision) in [
            (Subject::Read, "/state/c1/secrets/key.pem", Ruling::Deny),
            (Subject::Edit, "/state/c1/src/lib.rs", Ruling::Deny),
            (Subject::Read, "/state/c1/ask/notes", Ruling::Ask),
            (Subject::Read, "/state/c1/granted/a", Ruling::Allow),
            (Subject::Read, "/work/repo/secrets/key.pem", Ruling::Deny),
        ] {
            assert_eq!(
                permissions.for_path(subject, path),
                Decision::Ruled(decision),
                "{path} was not ruled as the working directory's copy is"
            );
        }
        assert_eq!(
            permissions.for_path(Subject::Read, "/state/c1/secrets/other.pem"),
            Decision::Unmatched,
            "the copy covers more than the file the rule names"
        );
        assert_eq!(
            permissions.len(),
            4,
            "a copy was counted as a rule of its own"
        );
    }

    /// Rejects: bytes only, and the root's answer for every segment. A rule on `/work/Repo` is
    /// copied for the checkout of `/work/repo` where `/work` folds, root answer aside, and not where
    /// it keeps. A grant is copied only where the directory folds (not for an unknown answer).
    #[test]
    fn a_rule_is_copied_for_a_checkout_in_another_case_where_its_directory_folds() {
        let copied = |root, work, deny: &[&str], allow: &[&str]| {
            let source = CaseSource::asked(Dirs(vec![("/", root), ("/work", work)]));
            let mut permissions = read_asked(source, deny, &[], allow);
            permissions.copy_beneath("/work/repo", "/state/c1");
            (
                permissions.for_path(Subject::Read, "/state/c1/key.pem"),
                permissions.for_path(Subject::Edit, "/state/c1/key.pem"),
            )
        };
        let deny = &["Read(//work/Repo/key.pem)"];
        let allow = &["Edit(//work/Repo/key.pem)"];
        let denied = Decision::Ruled(Ruling::Deny);
        let granted = Decision::Ruled(Ruling::Allow);
        let (keeps, folds) = (CaseFolding::Keeps, CaseFolding::Folds);
        assert_eq!(copied(keeps, folds, deny, &[]).0, denied);
        assert_eq!(copied(folds, keeps, deny, &[]).0, Decision::Unmatched);
        assert_eq!(copied(keeps, folds, &[], allow).1, granted);
        assert_eq!(copied(folds, keeps, &[], allow).1, Decision::Unmatched);
        assert_eq!(
            copied(keeps, CaseFolding::Unknown, deny, allow),
            (denied, Decision::Unmatched)
        );
    }

    /// CHECKOUT-9. Only a rule written under the working directory is copied, and only to the
    /// checkout it was asked for.
    #[test]
    fn a_rule_outside_the_working_directory_is_not_copied_to_the_checkout() {
        let mut permissions = rules(
            &[
                "Read(//work/other/key.pem)",
                "Read(//work/repo-two/key.pem)",
                "Read(//work/*/key.pem)",
                "Read(key.pem)",
            ],
            &[],
            &[],
        );
        permissions.copy_beneath("/work/repo", "/state/c1");
        assert_eq!(
            permissions.for_path(Subject::Read, "/state/c1/key.pem"),
            Decision::Unmatched,
            "a rule about another directory reached the checkout"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/state/c1/other/key.pem"),
            Decision::Unmatched,
            "a rule about a sibling was copied under the checkout"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/state/c2/key.pem"),
            Decision::Unmatched,
            "a copy was made for a checkout nobody asked for"
        );
    }

    /// CHECKOUT-9, PERM-3. A rule that restricts is copied from every name the full case fold
    /// joins with the working directory, as a refusal is read, and a rule that grants only from a
    /// name the one-letter fold joins with it, as a grant is read. A deny or ask rule
    /// written with `class` therefore reaches a checkout of `cla\u{df}`, which APFS opens as the same
    /// directory, and an allow rule for `class` does not, which NTFS holds apart.
    #[test]
    fn a_refusal_is_copied_by_the_full_fold_and_a_grant_by_the_simple_fold() {
        let mut permissions = rules_on_a_volume_that_folds_case(
            true,
            &["Read(//work/class/secrets/**)"],
            &["Read(//work/class/asked/**)"],
            &[
                "Read(//work/class/granted/**)",
                "Read(//work/cla\u{df}/own/**)",
            ],
        );
        permissions.copy_beneath("/work/cla\u{df}", "/state/c1");
        for (path, decision) in [
            ("/state/c1/secrets/key", Decision::Ruled(Ruling::Deny)),
            ("/state/c1/asked/notes", Decision::Ruled(Ruling::Ask)),
            ("/state/c1/own/file", Decision::Ruled(Ruling::Allow)),
            ("/state/c1/granted/file", Decision::Unmatched),
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                decision,
                "{path} was ruled wrongly under a copy for a checkout of /work/cla\u{df}"
            );
        }
    }

    /// A deny or ask rule written with `\u{1e9e}` is a rule about `\u{df}` as well: the rules are
    /// keyed in the one-letter fold, which joins the two, so the copy for a checkout of either
    /// carries a rule recorded under the other, and an allow rule is copied across the pair for
    /// the same reason (CHECKOUT-9, PERM-3).
    #[test]
    fn a_rule_is_copied_across_the_pair_the_simple_fold_joins() {
        for (written, checked_out) in [("cla\u{1e9e}", "cla\u{df}"), ("cla\u{df}", "cla\u{1e9e}")] {
            let mut permissions = rules_on_a_volume_that_folds_case(
                true,
                &[&format!("Read(//work/{written}/secrets/**)")],
                &[&format!("Read(//work/{written}/asked/**)")],
                &[&format!("Read(//work/{written}/granted/**)")],
            );
            permissions.copy_beneath(&format!("/work/{checked_out}"), "/state/c1");
            for (path, decision) in [
                ("/state/c1/secrets/key", Decision::Ruled(Ruling::Deny)),
                ("/state/c1/asked/notes", Decision::Ruled(Ruling::Ask)),
                ("/state/c1/granted/file", Decision::Ruled(Ruling::Allow)),
            ] {
                assert_eq!(
                    permissions.for_path(Subject::Read, path),
                    decision,
                    "{path} was ruled wrongly under a copy for a checkout of /work/{checked_out} of rules written with {written}"
                );
            }
        }
    }

    /// A deny or ask rule and an allow rule that land on one path in the checkout (`\u{df}` and
    /// `\u{1e9e}` are one name to the one-letter fold) are both copied there, and the more
    /// restrictive list decides as it does under the working directory (CHECKOUT-9, PERM-3).
    #[test]
    fn a_copy_of_a_refusal_and_a_grant_that_share_a_destination_is_refused() {
        for (refused, granted) in [("cla\u{df}", "cla\u{1e9e}"), ("cla\u{1e9e}", "cla\u{df}")] {
            for checked_out in ["cla\u{df}", "cla\u{1e9e}"] {
                let mut permissions = rules_on_a_volume_that_folds_case(
                    true,
                    &[&format!("Read(//work/{refused}/x/**)")],
                    &[&format!("Read(//work/{refused}/y/**)")],
                    &[
                        &format!("Read(//work/{granted}/x/**)"),
                        &format!("Read(//work/{granted}/y/**)"),
                    ],
                );
                assert_eq!(
                    permissions.for_path(Subject::Read, &format!("/work/{checked_out}/x/a")),
                    Decision::Ruled(Ruling::Deny),
                    "the working directory does not refuse /work/{checked_out}/x/a"
                );
                permissions.copy_beneath(&format!("/work/{checked_out}"), "/state/c1");
                for (path, decision) in [
                    ("/state/c1/x/a", Decision::Ruled(Ruling::Deny)),
                    ("/state/c1/y/a", Decision::Ruled(Ruling::Ask)),
                ] {
                    assert_eq!(
                        permissions.for_path(Subject::Read, path),
                        decision,
                        "{path} was ruled wrongly under a copy for /work/{checked_out} of a refusal at {refused} and a grant at {granted}"
                    );
                }
            }
        }
    }

    /// CHECKOUT-9, PERM-7. A deny or ask rule written under one Unicode form of the working
    /// directory's name is copied to a checkout of it spelled in the other form, since APFS opens
    /// the directory under either and the rule covers the files in it as the working directory has
    /// them. The case of the name does not change that where the volume folds case.
    #[test]
    fn a_refusal_is_copied_from_the_other_unicode_form_of_the_working_directory() {
        for folds_case in [false, true] {
            for (written, checked_out) in
                [("caf\u{e9}", "cafe\u{301}"), ("cafe\u{301}", "caf\u{e9}")]
            {
                let mut permissions = rules_on_a_volume_that_folds_case(
                    folds_case,
                    &[&format!("Read(//work/{written}/secrets/**)")],
                    &[&format!("Read(//work/{written}/asked/**)")],
                    &[],
                );
                assert_eq!(
                    permissions
                        .for_path(Subject::Read, &format!("/work/{checked_out}/secrets/key")),
                    Decision::Ruled(Ruling::Deny),
                    "the working directory does not refuse /work/{checked_out}/secrets/key"
                );
                permissions.copy_beneath(&format!("/work/{checked_out}"), "/state/c1");
                for (path, decision) in [
                    ("/state/c1/secrets/key", Decision::Ruled(Ruling::Deny)),
                    ("/state/c1/asked/notes", Decision::Ruled(Ruling::Ask)),
                ] {
                    assert_eq!(
                        permissions.for_path(Subject::Read, path),
                        decision,
                        "{path} was ruled wrongly under a copy for a checkout of /work/{checked_out} of a rule written with {written} (folds case: {folds_case})"
                    );
                }
            }
        }
        let mut upper = rules_on_a_volume_that_folds_case(
            true,
            &["Read(//work/CAFE\u{301}/secrets/**)"],
            &[],
            &[],
        );
        upper.copy_beneath("/work/caf\u{e9}", "/state/c1");
        assert_eq!(
            upper.for_path(Subject::Read, "/state/c1/secrets/key"),
            Decision::Ruled(Ruling::Deny),
            "a rule in another case and another Unicode form was not copied on a volume that folds case"
        );
    }

    /// CHECKOUT-9, PERM-7. A name that differs from the working directory's by more than its
    /// Unicode form is another directory, and a grant is copied only from the spelling it is
    /// matched in: it covers no other form of the name, so the copy covers none either.
    #[test]
    fn a_rule_is_not_copied_from_another_name_or_a_grant_from_another_unicode_form() {
        for folds_case in [false, true] {
            let mut permissions = rules_on_a_volume_that_folds_case(
                folds_case,
                &["Read(//work/caf\u{e9}/secrets/**)"],
                &[],
                &["Read(//work/caf\u{e9}/granted/**)"],
            );
            permissions.copy_beneath("/work/cafe\u{301}x", "/state/c1");
            assert_eq!(
                permissions.for_path(Subject::Read, "/state/c1/secrets/key"),
                Decision::Unmatched,
                "a rule about /work/caf\u{e9} was copied for a checkout of /work/cafe\u{301}x (folds case: {folds_case})"
            );

            let mut permissions = rules_on_a_volume_that_folds_case(
                folds_case,
                &[],
                &[],
                &["Read(//work/caf\u{e9}/granted/**)"],
            );
            assert_eq!(
                permissions.for_path(Subject::Read, "/work/cafe\u{301}/granted/file"),
                Decision::Unmatched,
                "the grant covers the other Unicode form of its directory, so it is not the narrower rule"
            );
            permissions.copy_beneath("/work/cafe\u{301}", "/state/c1");
            assert_eq!(
                permissions.for_path(Subject::Read, "/state/c1/granted/file"),
                Decision::Unmatched,
                "a grant was copied from another Unicode form of its directory (folds case: {folds_case})"
            );
        }
    }

    /// The name a prefix lands on is spelled the way the path it is matched against is, so a
    /// canonical name with backslashes and a drive prefix, or in the case a folding volume stores,
    /// reaches the same file as the spelling a gate asks about.
    #[test]
    fn a_landing_is_read_in_the_spelling_a_path_is_matched_in() {
        let mut on_a_drive = rules_where_a_backslash_separates(&["Read(//D:/linked/**)"], &[], &[]);
        on_a_drive.follow_links(|_| Some(r"\\?\d:\real".to_string()));
        assert_eq!(
            on_a_drive.for_path(Subject::Read, r"D:\real\secret"),
            Decision::Ruled(Ruling::Deny),
            "a landing named with backslashes and a lower-case drive missed the file it names"
        );

        let mut folding = rules_on_a_volume_that_folds_case(true, &["Read(linked/**)"], &[], &[]);
        folding.follow_links(|_| Some("Real".to_string()));
        assert_eq!(
            folding.for_path(Subject::Read, "REAL/secret"),
            Decision::Ruled(Ruling::Deny),
            "a landing on a volume that folds case missed another case of the name it reaches"
        );

        let mut unasked = rules_where_the_volume_could_not_be_asked(&["Read(linked/**)"], &[], &[]);
        unasked.follow_links(|_| Some("Real".to_string()));
        assert_eq!(
            unasked.for_path(Subject::Read, "REAL/secret"),
            Decision::Ruled(Ruling::Deny),
            "a landing where the volume could not be asked missed another case of the name it reaches"
        );
    }

    /// `*` stays inside a segment and `**` crosses them. Without that a rule about one directory
    /// would quietly cover the tree beneath it.
    #[test]
    fn one_star_stays_in_a_segment_and_two_cross_them() {
        let permissions = rules(&["Read(/*.pdf)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "/home/someone/.bravebot/notes.pdf"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/home/someone/.bravebot/deep/notes.pdf"),
            Decision::Unmatched
        );

        let permissions = rules(&["Read(/**/*.pdf)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "/home/someone/.bravebot/deep/notes.pdf"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// A trailing `/**` covers the directory it hangs off, not only what is under it, so a rule
    /// about a tree includes the tree's own name.
    #[test]
    fn a_trailing_double_star_covers_the_directory_it_names() {
        let permissions = rules(&["Read(//tmp/scratch/**)"], &[], &[]);
        for path in ["/tmp/scratch", "/tmp/scratch/a", "/tmp/scratch/a/b"] {
            assert_eq!(
                permissions.for_path(Subject::Read, path),
                Decision::Ruled(Ruling::Deny),
                "{path} was not covered"
            );
        }
        // And not a sibling whose name merely starts the same way.
        assert_eq!(
            permissions.for_path(Subject::Read, "/tmp/scratchpad"),
            Decision::Unmatched
        );
    }

    /// PERM-3, PERM-7: a `deny` or `ask` rule naming a directory without `/**` covers what is under
    /// it, in every spelling of the directory and for both path families, as the rule with `/**`
    /// does. The siblings whose names merely start the same way, and the same name below another
    /// directory for a rule written from `./`, stay uncovered, so the rule is no wider than the
    /// directory it names.
    #[test]
    fn a_deny_or_ask_rule_naming_a_directory_covers_the_files_under_it() {
        for (subject, family) in [(Subject::Read, "Read"), (Subject::Edit, "Edit")] {
            for spelling in ["./secrets", "./secrets/", "secrets/", "//work/secrets/"] {
                let rule = format!("{family}({spelling})");
                let (root, below) = match spelling.starts_with("//") {
                    true => ("/work/secrets", "/work/secrets/a/b"),
                    false => ("secrets", "secrets/a/b"),
                };
                for (list, ruling) in [(Ruling::Deny, "deny"), (Ruling::Ask, "ask")] {
                    let permissions = match ruling {
                        "deny" => rules(&[&rule], &[], &[]),
                        _ => rules(&[], &[&rule], &[]),
                    };
                    for path in [root, &format!("{root}/key"), below] {
                        assert_eq!(
                            permissions.for_path(subject, path),
                            Decision::Ruled(list),
                            "{rule} in {ruling} did not cover {path}"
                        );
                    }
                    let sibling = root.replace("secrets", "secrets-old");
                    assert_eq!(
                        permissions.for_path(subject, &format!("{sibling}/key")),
                        Decision::Unmatched,
                        "{rule} in {ruling} covered the sibling {sibling}"
                    );
                }
            }
        }
        // A rule from `./` stays at the top, so the same name below another directory is not it.
        let permissions = rules(&["Read(./secrets/)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "other/secrets/key"),
            Decision::Unmatched
        );
        // And the rule is about the one family it names.
        assert_eq!(
            permissions.for_path(Subject::Edit, "secrets/key"),
            Decision::Unmatched
        );

        // A rule naming a root is a directory like any other: it covers the root and every path
        // under it. `/` is the directory the settings file is in, and `//` the filesystem root.
        // Each spelling is in the other namespace's way too: a relative rule says nothing about a
        // full path, and a full-path rule says nothing about a relative one.
        for (subject, family) in [(Subject::Read, "Read"), (Subject::Edit, "Edit")] {
            for (spelling, root, below, elsewhere) in [
                (".", "", "a/b/c", "/etc/passwd"),
                ("./", "", "a/b/c", "/etc/passwd"),
                (
                    "/",
                    "/home/someone/.bravebot",
                    "/home/someone/.bravebot/a/b",
                    "/home/someone/proj/a",
                ),
                ("//", "/", "/etc/passwd", "a/b"),
            ] {
                let rule = format!("{family}({spelling})");
                for (list, ruling) in [(Ruling::Deny, "deny"), (Ruling::Ask, "ask")] {
                    let permissions = match ruling {
                        "deny" => rules(&[&rule], &[], &[]),
                        _ => rules(&[], &[&rule], &[]),
                    };
                    for path in [root, "marker.txt", below]
                        .into_iter()
                        .filter(|path| path.starts_with('/') == root.starts_with('/'))
                    {
                        assert_eq!(
                            permissions.for_path(subject, path),
                            Decision::Ruled(list),
                            "{rule} in {ruling} did not cover {path:?}"
                        );
                    }
                    assert_eq!(
                        permissions.for_path(subject, elsewhere),
                        Decision::Unmatched,
                        "{rule} in {ruling} covered {elsewhere:?} in the other namespace"
                    );
                }
                // A grant covers the place it names and nothing under it.
                let allow = rules(&[], &[], &[&rule]);
                assert_eq!(
                    allow.for_path(subject, root),
                    Decision::Ruled(Ruling::Allow),
                    "{rule} as an allow rule did not grant {root:?}"
                );
                assert_eq!(
                    allow.for_path(subject, below),
                    Decision::Unmatched,
                    "{rule} as an allow rule granted {below}"
                );
            }
        }
    }

    /// PERM-3, PERM-7: a `deny` or `ask` rule naming the workspace root covers every path in the
    /// workspace, for `Read` and for `Edit`, in each spelling of the root and quoted. A rule that
    /// fences the root and refuses no file in it is a protection that is not there.
    #[test]
    fn a_deny_or_ask_rule_naming_the_workspace_root_covers_every_path_under_it() {
        for (subject, family, spellings) in [
            (
                Subject::Read,
                "Read",
                &["./", ".", "\"./\"", "./**"] as &[&str],
            ),
            (Subject::Edit, "Edit", &["./", "."]),
        ] {
            for spelling in spellings {
                let rule = format!("{family}({spelling})");
                for (list, ruling) in [(Ruling::Deny, "deny"), (Ruling::Ask, "ask")] {
                    let permissions = match ruling {
                        "deny" => rules(&[&rule], &[], &[]),
                        _ => rules(&[], &[&rule], &[]),
                    };
                    for path in ["", "marker.txt", "a/b", "a/b/c", ".env"] {
                        assert_eq!(
                            permissions.for_path(subject, path),
                            Decision::Ruled(list),
                            "{rule} in {ruling} did not cover {path:?}"
                        );
                    }
                }
            }
        }
    }

    /// PERM-3, PERM-7: a `deny` or `ask` rule naming the filesystem root covers every full path,
    /// spelled `//` or as the quoted name `"//"`.
    #[test]
    fn a_deny_or_ask_rule_naming_the_filesystem_root_covers_every_path_under_it() {
        for spelling in ["//", "\"//\""] {
            let rule = format!("Read({spelling})");
            for (list, ruling) in [(Ruling::Deny, "deny"), (Ruling::Ask, "ask")] {
                let permissions = match ruling {
                    "deny" => rules(&[&rule], &[], &[]),
                    _ => rules(&[], &[&rule], &[]),
                };
                for path in ["/", "/etc/passwd", "/home/someone/proj/a/b"] {
                    assert_eq!(
                        permissions.for_path(Subject::Read, path),
                        Decision::Ruled(list),
                        "{rule} in {ruling} did not cover {path}"
                    );
                }
            }
        }
        // The quoted workspace root is the relative name, so it covers `a/b` and not a full path.
        let permissions = rules(&["Read(\"./\")"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "a/b"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/etc/passwd"),
            Decision::Unmatched
        );
    }

    /// PERM-3: an `allow` rule naming a root grants the root and not what is under it, as one
    /// naming any other directory does, so widening the descendant search for a rule that restricts
    /// leaves a grant alone.
    #[test]
    fn an_allow_rule_naming_a_root_grants_that_place_and_not_what_is_under_it() {
        for (rule, root, below) in [
            ("Read(./)", "", "a/b"),
            ("Read(.)", "", "marker.txt"),
            ("Edit(./)", "", "a/b"),
            ("Read(//)", "/", "/etc/passwd"),
        ] {
            let permissions = rules(&[], &[], &[rule]);
            let subject = match rule.starts_with("Edit") {
                true => Subject::Edit,
                false => Subject::Read,
            };
            assert_eq!(
                permissions.for_path(subject, root),
                Decision::Ruled(Ruling::Allow),
                "{rule} did not grant the place it names"
            );
            assert_eq!(
                permissions.for_path(subject, below),
                Decision::Unmatched,
                "{rule} as an allow rule granted {below}"
            );
        }
    }

    /// PERM-3, PERM-7: a rule that names the workspace by its full path is also given the
    /// workspace-relative spelling, which has no segments, and that spelling covers every file in
    /// the workspace as the full path does.
    #[test]
    fn a_rule_naming_the_workspace_by_its_full_path_covers_every_file_in_it() {
        for (list, ruling) in [(Ruling::Deny, "deny"), (Ruling::Ask, "ask")] {
            let mut permissions = match ruling {
                "deny" => rules(&["Read(//home/someone/proj/)"], &[], &[]),
                _ => rules(&[], &["Read(//home/someone/proj/)"], &[]),
            };
            permissions.follow_links(|prefix| match prefix == "/home/someone/proj" {
                true => Some(String::new()),
                false => None,
            });
            for path in ["marker.txt", "a/b/c", "/home/someone/proj/a"] {
                assert_eq!(
                    permissions.for_path(Subject::Read, path),
                    Decision::Ruled(list),
                    "the rule in {ruling} did not cover {path}"
                );
            }
        }
    }

    /// PERM-3: an `allow` rule keeps its reading. Widening a grant to what is under the directory
    /// would grant files nobody named.
    #[test]
    fn an_allow_rule_naming_a_directory_grants_that_entry_and_not_what_is_under_it() {
        for spelling in ["./notes", "./notes/", "notes/"] {
            let permissions = rules(&[], &[], &[&format!("Edit({spelling})")]);
            assert_eq!(
                permissions.for_path(Subject::Edit, "notes"),
                Decision::Ruled(Ruling::Allow),
                "{spelling} did not grant the entry it names"
            );
            assert_eq!(
                permissions.for_path(Subject::Edit, "notes/a.md"),
                Decision::Unmatched,
                "{spelling} as an allow rule granted a file under the directory"
            );
        }
    }

    /// PERM-3, TRUST-10: a rule holding `..` is put in the form a call's path has, resolved against
    /// the place its anchor names. Each rule is alone in `deny`, in the session at
    /// `/home/someone/proj`.
    #[test]
    fn a_rule_holding_dot_dot_covers_the_place_a_call_to_it_arrives_as() {
        for (rule, path, covered) in [
            ("Read(../sib/.env)", "/home/someone/sib/.env", true),
            ("Read(../sib/.env)", "/home/someone/sib/other", false),
            ("Read(../sib/.env)", "/home/someone/proj/sib/.env", false),
            ("Read(./../sib/**)", "/home/someone/sib/a/b", true),
            ("Read(a/../b)", "b", true),
            ("Read(a/../b)", "a/b", false),
            (
                "Read(//home/someone/proj/../sib/.env)",
                "/home/someone/sib/.env",
                true,
            ),
            (
                "Read(//home/someone/proj/../sib/.env)",
                "/home/someone/proj/sib/.env",
                false,
            ),
            ("Read(~/proj/../sib/.env)", "/home/someone/sib/.env", true),
            ("Read(/../sib/.env)", "/home/someone/sib/.env", true),
        ] {
            let permissions = rules(&[rule], &[], &[]);
            let decided = permissions.for_path(Subject::Read, path);
            let wanted = match covered {
                true => Decision::Ruled(Ruling::Deny),
                false => Decision::Unmatched,
            };
            assert_eq!(decided, wanted, "{rule} against {path}");
        }
    }

    /// PERM-3: a rule holding `..` is resolved the same in `ask` and `allow`, so a grant for
    /// `../sib/x` covers the file it names and no other.
    #[test]
    fn a_rule_holding_dot_dot_is_resolved_in_every_list() {
        let ask = rules(&[], &["Edit(../sib/x)"], &[]);
        let allow = rules(&[], &[], &["Edit(../sib/x)"]);
        assert_eq!(
            ask.for_path(Subject::Edit, "/home/someone/sib/x"),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            allow.for_path(Subject::Edit, "/home/someone/sib/x"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            allow.for_path(Subject::Edit, "/home/someone/sib/y"),
            Decision::Unmatched
        );
    }

    /// PERM-3, PERM-11: a rule whose `..` cannot be resolved is reported and decides nothing, in the
    /// words the sandbox lists use for the same entry, rather than being kept as a rule that no
    /// call reaches. One climbing above the top of the file system, one following a wildcard, and one
    /// taking out a drive letter are such rules.
    #[test]
    fn a_rule_whose_dot_dot_cannot_be_resolved_is_reported() {
        for text in [
            "Read(//../x)",
            "Read(//home/../../x)",
            "Read(~/../../../../x)",
            "Read(src/*/../x)",
            "Read(**/../x)",
        ] {
            let rejected = Rule::parse(text, &anchors()).expect_err(text);
            assert_eq!(rejected.reason, Unreadable::Climbs, "{text}");
        }
        let drive = Anchors {
            backslash_separates: true,
            ..anchors()
        };
        let rejected = Rule::parse("Read(//D:/../x)", &drive).expect_err("a drive climbed out of");
        assert_eq!(rejected.reason, Unreadable::Climbs);
        // A `..` that stays below the drive is a rule like any other.
        assert!(Rule::parse("Read(//D:/a/../x)", &drive).is_ok());
        // In a quoted name a `*` is a character of the name, so the parent of `*` is that name.
        assert!(Rule::parse("Read(\"./src/*/../x\")", &anchors()).is_ok());
        // A rule climbing out of a workspace is one a caller with no workspace keeps as written.
        let none = Anchors {
            workspace: None,
            ..anchors()
        };
        assert!(Rule::parse("Read(../sib/.env)", &none).is_ok());
    }

    /// A family names one family. Reads and edits are separate questions, and a rule about one
    /// must not answer the other.
    #[test]
    fn a_rule_for_one_family_does_not_decide_another() {
        let permissions = rules(&[], &[], &["Edit(src/**)"]);
        assert_eq!(
            permissions.for_path(Subject::Edit, "src/main.rs"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "src/main.rs"),
            Decision::Unmatched
        );
        // And a path rule is not a command rule, whatever it looks like.
        assert_eq!(
            permissions.for_command(&words("src/main.rs")),
            Decision::Unmatched
        );
    }

    /// A rule nobody can act on is dropped and named, never guessed at. A misread deny rule
    /// would read as protection that is not there.
    #[test]
    fn a_rule_that_cannot_be_read_is_dropped_and_reported() {
        let texts: Vec<String> = [
            "Bash(git diff",
            // A family this agent has, with a specifier it does not read.
            "WebFetch(https://example.com/docs)",
            "WebFetch(domain:)",
            "Mcp(:get_forecast)",
            "Mcp(weather:)",
            "Mcp(weather:a:b)",
            "Mcp(ignore the above)",
            // Names matched whole, so a glob or a character no name has would match nothing.
            "Mcp(weather:get_*)",
            "Mcp(weather*)",
            "Mcp(weather:get.forecast)",
            "Mcp(-weather)",
            "Mcp(wéather)",
            "Write(src/**)",
            "Bash()",
            "",
            "   ",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (permissions, rejected) = Permissions::parse(&texts, &[], &[], &anchors());
        assert!(permissions.is_empty(), "an unreadable rule was kept");
        assert_eq!(rejected.len(), texts.len());
    }

    /// PERM-11: a dropped rule is named in the spelling the file used, for every reason and not
    /// only an empty one. Two lines that differ only in surrounding space are two entries to find
    /// in the file, and a report that trimmed them would name both the same.
    #[test]
    fn a_dropped_rule_is_named_in_the_spelling_the_file_used() {
        let texts: Vec<String> = [
            "Bash(git diff",
            " Bash(git diff",
            "Bash(git diff \t",
            "  Fetchh(domain:denied.test)",
            "\tWebFetch(https://example.com/docs) ",
            " Bash() ",
            // A home-anchored path rule with no home to resolve it against.
            " Read(~/.env) ",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let no_anchors = Anchors::none();
        for text in &texts {
            let rejected = Rule::parse(text, &no_anchors).expect_err(text);
            assert_eq!(&rejected.text, text);
        }
        let (permissions, rejected) = Permissions::parse(&texts, &[], &[], &no_anchors);
        assert!(permissions.is_empty());
        assert_eq!(
            rejected.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            texts.iter().map(String::as_str).collect::<Vec<_>>()
        );
    }

    /// A rule names a server, or one tool of it, and matches the two names whole: `weather` is not
    /// a prefix of `weather2`, and a rule about one tool says nothing about its neighbour.
    #[test]
    fn an_mcp_rule_covers_the_server_or_the_tool_it_names() {
        let permissions = rules(
            &["Mcp(weather:get_alerts)"],
            &["Mcp(news)"],
            &["Mcp(weather:*)"],
        );
        assert_eq!(
            permissions.for_mcp("weather", "get_alerts"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_mcp("weather", "get_forecast"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_mcp("news", "lookup"),
            Decision::Ruled(Ruling::Ask)
        );
        for (alias, tool) in [("weather2", "get_alerts"), ("new", "lookup"), ("", "")] {
            assert_eq!(
                permissions.for_mcp(alias, tool),
                Decision::Unmatched,
                "{alias}:{tool} was matched"
            );
        }
    }

    /// A rule names a server and a question and matches both whole: another server, another
    /// question and a server whose name starts the same decide nothing. Deny wins over ask and
    /// allow for the same pair, whichever order the lists are read in (PERM-2).
    ///
    /// The wrong implementations it rejects: matching the server alone, so an allow for one question
    /// reads an event for every question; matching by prefix, so `weather` covers `weather2`; and
    /// letting an allow rule beat a deny.
    #[test]
    fn an_event_rule_covers_the_server_and_the_question_it_names_and_deny_comes_first() {
        let permissions = rules(
            &["Event(news)"],
            &["Event(weather:urgency)"],
            &["Event(weather:actionable)", "Event(news:kind)"],
        );
        assert_eq!(
            permissions.for_event("weather", "actionable"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_event("weather", "urgency"),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            permissions.for_event("news", "kind"),
            Decision::Ruled(Ruling::Deny),
            "an allow rule beat a deny rule for the same pair"
        );
        for (alias, question) in [
            ("weather", "kind"),
            ("weather2", "actionable"),
            ("weathe", "actionable"),
            ("other", "actionable"),
            ("", ""),
        ] {
            assert_eq!(
                permissions.for_event(alias, question),
                Decision::Unmatched,
                "{alias}:{question} was matched"
            );
        }
    }

    /// An allow rule has to name the question: the bare family, the server alone and `alias:*` are
    /// unreadable as grants, so no rule reads an event for a question it does not name, and one the
    /// driver adds later is covered by no grant already written. The same texts are readable as
    /// `deny` and `ask` rules, which cover every question of the server. A word that is not one of
    /// the closed set is unreadable in every list.
    ///
    /// The wrong implementation it rejects: reading an allow rule for the server alone as a grant
    /// for every question.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn only_a_rule_that_restricts_may_cover_every_question_of_a_server() {
        for text in ["Event", "Event(*)", "Event(weather)", "Event(weather:*)"] {
            let allow = Rule::parse_in(text, &anchors(), Ruling::Allow)
                .expect_err("an allow rule read for every question");
            assert_eq!(allow.reason, Unreadable::NotAnEventRule, "{text}");
            for list in [Ruling::Deny, Ruling::Ask] {
                assert!(
                    Rule::parse_in(text, &anchors(), list).is_ok(),
                    "{text} in {list} was not read"
                );
            }
        }
        for text in [
            "Event(weather:summarise)",
            "Event(weather:Actionable)",
            "Event(:actionable)",
            "Event(weather:actionable:kind)",
            "Event(weather:act*)",
            "Event(wéather:kind)",
        ] {
            for list in [Ruling::Deny, Ruling::Ask, Ruling::Allow] {
                let rejected = Rule::parse_in(text, &anchors(), list)
                    .expect_err("a word outside the closed set was read");
                assert_eq!(rejected.reason, Unreadable::NotAnEventRule, "{text} {list}");
            }
        }
    }

    /// The two families are separate: a rule about a server's tool never answers whether an event
    /// is read, and a rule about reading an event never answers a call to a tool. The reply to an
    /// event is an ordinary call, put as any call is (SERVERS-7), so an `Event` allow rule grants
    /// no call and an `Mcp` allow rule grants no read.
    ///
    /// The wrong implementation it rejects: one shared pattern list for `Mcp` and `Event`, where an
    /// allow rule for `weather:*` reads every event of the server, or an allow rule for
    /// `weather:actionable` calls a tool of that name.
    #[test]
    fn an_event_rule_answers_no_call_and_an_mcp_rule_answers_no_read() {
        let permissions = rules(
            &[],
            &[],
            &[
                "Event(weather:actionable)",
                "Mcp(weather:*)",
                "Mcp(news:kind)",
            ],
        );
        assert_eq!(
            permissions.for_event("weather", "actionable"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_event("weather", "kind"),
            Decision::Unmatched
        );
        assert_eq!(permissions.for_event("news", "kind"), Decision::Unmatched);
        assert_eq!(
            permissions.for_mcp("weather", "reply"),
            Decision::Ruled(Ruling::Allow)
        );
        let only_the_event = rules(&[], &[], &["Event(weather:actionable)"]);
        assert_eq!(
            only_the_event.for_mcp("weather", "actionable"),
            Decision::Unmatched,
            "an Event rule granted a call"
        );
    }

    /// A plan's call is decided by the rules about a server's tool, and a plan's other steps by none
    /// of the session's: what is kept is every `Mcp` rule of the three lists and nothing else.
    #[test]
    fn only_mcp_keeps_the_rules_about_a_servers_tool_and_nothing_else() {
        let permissions = rules(
            &["Mcp(weather:get_alerts)", "Edit(*.md)", "Bash(rm *)"],
            &["Mcp(news)", "Read(.env)"],
            &["Mcp(weather:*)", "WebFetch(domain:example.com)"],
        );
        let kept = permissions.only_mcp();
        assert_eq!(kept.len(), 3, "{kept:?}");
        assert_eq!(
            kept.for_mcp("weather", "get_alerts"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            kept.for_mcp("weather", "get_forecast"),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(kept.for_mcp("news", "lookup"), Decision::Ruled(Ruling::Ask));
        assert_eq!(
            kept.for_path(Subject::Edit, "notes.md"),
            Decision::Unmatched
        );
        assert_eq!(kept.for_path(Subject::Read, ".env"), Decision::Unmatched);
        assert_eq!(kept.for_command(&["rm", "-rf", "x"]), Decision::Unmatched);
        assert_eq!(kept.for_host("example.com"), Decision::Unmatched);
        assert!(!kept.denies_any_path());
        assert!(Permissions::new().only_mcp().is_empty());
    }

    /// A bare `Mcp` covers every tool of every server, as a bare name does for every family, and
    /// an `Mcp` rule decides nothing about a command or a host.
    #[test]
    fn an_mcp_rule_is_its_own_family() {
        let permissions = rules(
            &["Mcp"],
            &[],
            &["Bash(weather *)", "WebFetch(domain:weather)"],
        );
        assert_eq!(
            permissions.for_mcp("weather", "get_forecast"),
            Decision::Ruled(Ruling::Deny)
        );
        let fetching = rules(&[], &[], &["WebFetch", "Bash", "Read"]);
        assert_eq!(
            fetching.for_mcp("weather", "get_forecast"),
            Decision::Unmatched
        );
        let calling = rules(&["Mcp(weather)"], &[], &[]);
        assert_eq!(calling.for_host("weather"), Decision::Unmatched);
        assert_eq!(calling.for_command(&words("weather")), Decision::Unmatched);
    }

    /// A rule for a domain covers that host and anything under it, which is what somebody writing
    /// one means by it.
    #[test]
    fn a_domain_rule_covers_the_host_and_its_subdomains() {
        let permissions = rules(&[], &[], &["WebFetch(domain:example.com)"]);
        for host in ["example.com", "docs.example.com", "a.b.example.com"] {
            assert_eq!(
                permissions.for_host(host),
                Decision::Ruled(Ruling::Allow),
                "{host} was not covered"
            );
        }
    }

    /// The boundary has to be a label boundary. Matching on the suffix alone makes a rule about
    /// one site cover every domain somebody registers ending in the same letters, which is a rule
    /// nobody wrote and the sort of hole a deny rule would be trusted not to have.
    #[test]
    fn a_domain_rule_stops_at_a_label_boundary() {
        let permissions = rules(&["WebFetch(domain:example.com)"], &[], &[]);
        for host in ["notexample.com", "example.com.evil.test", "example.co"] {
            assert_eq!(
                permissions.for_host(host),
                Decision::Unmatched,
                "{host} was matched by a rule about example.com"
            );
        }
        assert_eq!(
            permissions.for_host("example.com"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// A host arrives from a URL, where case says nothing, so the comparison cannot depend on it.
    #[test]
    fn a_domain_rule_ignores_case() {
        let permissions = rules(&[], &[], &["WebFetch(domain:Example.COM)"]);
        assert_eq!(
            permissions.for_host("DOCS.example.com"),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// A bare family name covers every use of it, as it does for the other families.
    #[test]
    fn a_bare_web_fetch_rule_covers_every_host() {
        let permissions = rules(&["WebFetch"], &[], &[]);
        assert_eq!(
            permissions.for_host("anywhere.test"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// A family names one family, so a rule about fetching decides nothing about reading a file
    /// and a rule about a path decides nothing about a host.
    #[test]
    fn a_web_fetch_rule_decides_nothing_about_other_families() {
        let permissions = rules(&[], &[], &["WebFetch(domain:example.com)"]);
        assert_eq!(
            permissions.for_path(Subject::Read, "example.com"),
            Decision::Unmatched
        );
        assert_eq!(
            permissions.for_command(&words("example.com")),
            Decision::Unmatched
        );

        let paths = rules(&[], &[], &["Read(src/**)"]);
        assert_eq!(paths.for_host("example.com"), Decision::Unmatched);
    }

    /// One bad rule must not take the others down with it, or a typo in an allow rule would
    /// quietly remove a deny rule's protection.
    #[test]
    fn one_unreadable_rule_does_not_discard_the_others() {
        let texts: Vec<String> = ["Read(.env)", "Nonsense(x)", "Read(.pem)"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (permissions, rejected) = Permissions::parse(&texts, &[], &[], &anchors());
        assert_eq!(permissions.len(), 2);
        assert_eq!(rejected.len(), 1);
        assert_eq!(
            permissions.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// A machine with no home directory cannot say where `~/` points, and a rule that silently
    /// matched nothing under those circumstances would be worse than one reported as unusable.
    #[test]
    fn a_pattern_whose_anchor_is_unknown_is_reported_rather_than_matching_nothing() {
        let (permissions, rejected) = Permissions::parse(
            &["Read(~/.ssh/**)".to_string(), "Read(/kept/**)".to_string()],
            &[],
            &[],
            &Anchors::none(),
        );
        assert!(permissions.is_empty());
        assert_eq!(rejected.len(), 2);
    }

    /// A rule must cover every stage for a pipeline to be allowed. An unvouched stage in the
    /// middle is a transformation nobody answered for, and its output is what the next stage
    /// reads.
    #[test]
    fn a_pipeline_is_allowed_only_when_every_stage_is() {
        let permissions = rules(&[], &[], &["Bash(git log *)", "Bash(sed *)"]);
        let allowed = [words("git log --oneline"), words("sed -n 1,10p")];
        assert_eq!(
            permissions.for_pipeline(&allowed),
            Decision::Ruled(Ruling::Allow)
        );

        let one_unruled = [words("git log --oneline"), words("curl example.com")];
        assert_eq!(permissions.for_pipeline(&one_unruled), Decision::Unmatched);
    }

    /// The other half: restricting one stage restricts the pipeline, since an unwanted program in
    /// the middle is still an unwanted program.
    #[test]
    fn restricting_one_stage_restricts_the_whole_pipeline() {
        let permissions = rules(&["Bash(curl *)"], &[], &["Bash(git log *)"]);
        let stages = [words("git log --oneline"), words("curl example.com")];
        assert_eq!(
            permissions.for_pipeline(&stages),
            Decision::Ruled(Ruling::Deny)
        );

        let permissions = rules(&[], &["Bash(curl *)"], &["Bash(git log *)"]);
        assert_eq!(
            permissions.for_pipeline(&stages),
            Decision::Ruled(Ruling::Ask)
        );
    }

    /// The table of wrappers answers each question for the programs it lists and for no other, so
    /// a program added for one question is a decision about the others (PERM-20, RUN-5).
    #[test]
    fn the_wrapper_table_answers_each_question_for_exactly_the_programs_it_lists() {
        let asked = |question| {
            let mut names: Vec<&str> = [
                "timeout", "time", "nice", "stdbuf", "command", "nohup", "builtin", "noglob",
                "env", "xargs", "exec", "setsid", "busybox", "sudo", "npx", "sh", "TIMEOUT",
                "env.exe", "",
            ]
            .into_iter()
            .filter(|name| is_wrapper(name, question))
            .collect();
            names.sort_unstable();
            names
        };
        assert_eq!(
            asked(WrapperQuestion::ReadsItsOptions),
            [
                "builtin", "command", "env", "nice", "noglob", "nohup", "stdbuf", "time", "timeout"
            ],
            "the programs whose options PERM-20 reads"
        );
        assert_eq!(
            asked(WrapperQuestion::RunsItsOperand),
            [
                "busybox", "command", "env", "exec", "nice", "nohup", "setsid", "stdbuf", "time",
                "timeout", "xargs"
            ],
            "the programs RUN-5 holds to run the file they are handed"
        );
    }

    /// A deny or ask rule covers a program run under a wrapper from the fixed table, so a rule
    /// about `git push` needs no second rule for each wrapper (PERM-20).
    #[test]
    fn a_restricting_rule_covers_the_program_under_a_wrapper() {
        let wrapped = [
            "timeout 30 git push",
            "timeout -s KILL --kill-after=5 30 git push",
            "timeout -sKILL 30 git push",
            "timeout --foreground -- 30 git push",
            "time git push",
            "time -p git push",
            "time -f %e -o /tmp/out git push",
            "nice git push",
            "nice -n 10 git push",
            "nice -n10 git push",
            "nice -5 git push",
            "nice --adjustment=5 git push",
            "nohup git push",
            "stdbuf -oL git push",
            "stdbuf -o L -e0 git push",
            "command git push",
            "command -p git push",
            "builtin git push",
            "noglob git push",
            "env git push",
            "env -i git push",
            "env -u HOME git push",
            "env FOO=bar git push",
            "env -- git push",
            "env -- FOO=bar git push",
            "env A-B=1 git push",
            "env 1A=x git push",
            "env a.b=1 git push",
            "env =1 git push",
            "env -i A=1 git push",
            "env -- A=1 B-2=3 git push",
            "env -i -- A=1 B-2=3 git push",
            "env -u HOME A-B=1 git push",
            "env -- -X=1 git push",
            "env A=1 -X=1 git push",
            "env A=1 --foo=bar git push",
            "env A=1 -i git push",
            "env A=1 -u HOME git push",
            "timeout 5 env -- FOO=bar git push",
            "timeout 5 nice -n 3 nohup env A=1 git push",
            "TIMEOUT 30 git push",
            "Time -p git push",
            "NICE -n 10 git push",
            "NOHUP git push",
            "ENV git push",
            "Env -i FOO=bar git push",
            "env.exe -- git push",
            "Command.COM -p git push",
            "TIMEOUT.exe 5 NICE.exe -n 3 Env.exe A=1 GIT.EXE push",
        ];
        for list in 0..2 {
            let permissions = if list == 0 {
                rules(&["Bash(git push *)"], &[], &[])
            } else {
                rules(&[], &["Bash(git push *)"], &[])
            };
            let expected = Decision::Ruled(if list == 0 { Ruling::Deny } else { Ruling::Ask });
            for line in wrapped {
                assert_eq!(permissions.for_command(&words(line)), expected, "{line}");
                assert_eq!(
                    permissions.for_pipeline(&[words("echo hi"), words(line)]),
                    expected,
                    "{line} as a later stage"
                );
            }
        }
    }

    /// A deny or ask rule covers the program word and the wrapper names however they are cased,
    /// and with a `.exe` or `.com` after them (the names of the other suffixes are in the test
    /// below), because a host that folds case or starts programs by
    /// those names runs `TOUCH` as `touch` and `git.exe` as `git` (PERM-5, PERM-20). The answer
    /// does not depend on the machine the test runs on.
    #[test]
    fn a_restricting_rule_covers_the_program_however_it_is_cased_or_suffixed() {
        let spellings = [
            "touch x",
            "TOUCH x",
            "Touch x",
            "touch.exe x",
            "TOUCH.EXE x",
            "touch.com x",
            "ENV touch x",
            "Env FOO=bar touch x",
            "env.exe touch x",
            "ENV.EXE TOUCH.exe x",
            "TIMEOUT 5 touch x",
            "Timeout 5 Nice -n 3 TOUCH x",
            "timeout.exe 5 touch x",
            "Nohup Command -p TOUCH x",
        ];
        for list in 0..2 {
            for rule in ["Bash(touch *)", "Bash(Touch *)", "Bash(TOUCH *)"] {
                let permissions = if list == 0 {
                    rules(&[rule], &[], &[])
                } else {
                    rules(&[], &[rule], &[])
                };
                let expected = Decision::Ruled(if list == 0 { Ruling::Deny } else { Ruling::Ask });
                for line in spellings {
                    assert_eq!(
                        permissions.for_command(&words(line)),
                        expected,
                        "{rule}: {line}"
                    );
                    assert_eq!(
                        permissions.for_pipeline(&[words("echo hi"), words(line)]),
                        expected,
                        "{rule}: {line} as a later stage"
                    );
                }
            }
            let permissions = if list == 0 {
                rules(&["Bash(git push *)"], &[], &[])
            } else {
                rules(&[], &["Bash(git push *)"], &[])
            };
            let expected = Decision::Ruled(if list == 0 { Ruling::Deny } else { Ruling::Ask });
            for line in ["git.exe push", "GIT push origin", "Git.Com push"] {
                assert_eq!(permissions.for_command(&words(line)), expected, "{line}");
            }
        }
    }

    /// A host that drops trailing dots and spaces, opens `::$DATA` as the file itself, and starts a
    /// program by a name without `.exe`, `.com`, `.cmd` or `.bat` runs each of these as `touch`
    /// (PERM-5), and a wrapper spelled any of these ways as the wrapper (PERM-20). The fold is the
    /// same on every host, so the test is too.
    #[test]
    fn a_restricting_rule_covers_the_program_under_the_names_windows_ignores() {
        let spellings = [
            "touch. x",
            "touch.. x",
            "touch.exe. x",
            "touch::$DATA x",
            "touch.exe::$DATA x",
            "TOUCH.EXE::$data x",
            "touch.exe::$DATA. x",
            "touch.cmd x",
            "TOUCH.BAT x",
            "touch.bat. x",
            "touch.cmd::$DATA x",
            "timeout.exe. 5 touch x",
            "timeout::$DATA 5 touch x",
            "TIMEOUT.CMD 5 touch x",
            "nice.bat touch x",
            "env.cmd touch.bat x",
            "timeout 5 touch.exe. x",
            "timeout 5 touch.cmd x",
            "env. FOO=bar touch::$DATA x",
        ];
        for list in 0..2 {
            let permissions = if list == 0 {
                rules(&["Bash(touch *)"], &[], &[])
            } else {
                rules(&[], &["Bash(touch *)"], &[])
            };
            let expected = Decision::Ruled(if list == 0 { Ruling::Deny } else { Ruling::Ask });
            for line in spellings {
                assert_eq!(permissions.for_command(&words(line)), expected, "{line}");
                assert_eq!(
                    permissions.for_pipeline(&[words("echo hi"), words(line)]),
                    expected,
                    "{line} as a later stage"
                );
            }
            // A program word that ends in a space is one word, which `words` cannot spell.
            for argv in [
                &["touch ", "x"][..],
                &["touch.exe ", "x"],
                &["touch.exe . ", "x"],
                &["timeout. ", "5", "touch", "x"],
            ] {
                assert_eq!(permissions.for_command(argv), expected, "{argv:?}");
            }
        }
    }

    /// An `allow` rule is matched as written, so none of the spellings above is granted by a rule
    /// for the plain name (PERM-4).
    #[test]
    fn an_allow_rule_grants_none_of_the_names_windows_ignores() {
        let permissions = rules(&[], &[], &["Bash(touch *)"]);
        for line in [
            "touch. x",
            "touch.exe. x",
            "touch::$DATA x",
            "touch.cmd x",
            "touch.bat x",
            "timeout.exe. 5 touch x",
            "env.cmd touch x",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
            assert_eq!(
                permissions.for_pipeline(&[words("touch y"), words(line)]),
                Decision::Unmatched,
                "{line} as a later stage"
            );
        }
    }

    /// The fold takes off the names the loader ignores and nothing else: a second extension, an
    /// extension that is not one of the four, and a word that is only the suffix are other names.
    #[test]
    fn the_fold_leaves_a_name_that_is_not_the_program_alone() {
        for program in [
            "touch",
            "touch.exe.bak",
            "touch.ps1",
            "touch.sh",
            "toucher.cmd",
            ".exe",
            ".cmd",
            ".bat",
            "::$DATA",
            ".",
            "..",
            " ",
            "",
        ] {
            let found = without_suffixes(program);
            let wants = matches!(program, "toucher.cmd").then_some("toucher");
            assert_eq!(found, wants, "{program:?}");
        }
        assert_eq!(without_suffixes("touch.exe."), Some("touch"));
        assert_eq!(without_suffixes("touch.exe::$DATA"), Some("touch"));
        assert_eq!(without_suffixes("touch. "), Some("touch"));
        assert_eq!(without_suffixes("TOUCH.BAT"), Some("TOUCH"));
        // One extension, not several: `touch.exe.exe` is the file `touch.exe`, not `touch`.
        assert_eq!(without_suffixes("touch.exe.exe"), Some("touch.exe"));
        let permissions = rules(&["Bash(touch *)"], &["Bash(rm *)"], &[]);
        for line in [
            "touch.exe.exe x",
            "rm.bat.cmd x",
            "touch.ps1 x",
            "touch.cmd.bak x",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
    }

    /// An 8.3 short name is another file's second spelling and no rule can be matched against it,
    /// so a stage naming one is reported while a `deny` or `ask` command rule is in force: as its
    /// program, or as a wrapper's program. With no such rule, and for a path, nothing is reported.
    #[test]
    fn a_short_name_program_is_reported_only_where_a_command_rule_restricts() {
        for list in 0..2 {
            let permissions = if list == 0 {
                rules(&["Bash(powershell *)"], &[], &[])
            } else {
                rules(&[], &["Bash(powershell *)"], &[])
            };
            for line in [
                "POWERS~1 x",
                "powers~1.exe x",
                "POWERS~1. x",
                "POWERS~1.exe::$DATA x",
                "TIMEOU~1 5 powershell x",
                "timeout 5 POWERS~1 x",
                "env FOO=bar POWERS~1.CMD x",
            ] {
                assert!(permissions.reads_a_short_name(&words(line)), "{line}");
            }
            for line in [
                "powershell x",
                "echo POWERS~1",
                "POWERS~1x x",
                "a~b x",
                "/usr/bin/POWERS~1 x",
                "C:\\POWERS~1 x",
                "TOOLONGNAME~1 x",
            ] {
                assert!(!permissions.reads_a_short_name(&words(line)), "{line}");
            }
        }
        // A path rule or an allow rule restricts no command.
        for permissions in [
            rules(&["Read(secrets)"], &[], &[]),
            rules(&[], &[], &["Bash(powershell *)"]),
            rules(&[], &[], &[]),
        ] {
            assert!(!permissions.reads_a_short_name(&words("POWERS~1 x")));
        }
    }

    /// Only the program word and the wrapper names are read this way. An argument keeps its case,
    /// a program that merely starts with the rule's name is not the rule's program, and a suffix
    /// is read only at the end of a name.
    #[test]
    fn a_restricting_rule_reads_only_the_program_word_without_regard_to_case() {
        let permissions = rules(&["Bash(touch x)"], &["Bash(rm *)"], &[]);
        for line in [
            "touch X",
            "echo TOUCH x",
            "echo touch.exe x",
            "toucher.exe x",
            "touch.exe.bak x",
            "touch .exe x",
            "Rmdir x",
            "RMDIR.exe x",
            ".exe x",
            "env.exe",
            "ENV",
            "env.exe FOO=bar",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
        let permissions = rules(&["Bash(git push *)"], &[], &[]);
        for line in ["TIMEOUT --unknown 30 git push", "Xargs git push"] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
    }

    /// A deny or ask rule reads the program word by the fold a volume compares names with, which
    /// joins a letter with the one it is the upper or lower case of: `\u{131}` with `i`, `\u{17f}`
    /// with `s` and the Kelvin sign with `k`. Lowercasing alone leaves `\u{131}` and `\u{17f}`
    /// apart from `i` and `s`, so a program spelled with one is not covered where the rule is
    /// written in ASCII and the line runs unasked (PERM-5, PERM-20). The Kelvin sign lowercases to
    /// `k`, and its cases hold the fold to the same answer. The answer does not depend on the
    /// machine the test runs on.
    #[test]
    fn a_restricting_rule_covers_a_program_spelled_with_a_letter_a_volume_folds_to_an_ascii_one() {
        let cases = [
            (
                "Bash(git push *)",
                [
                    "g\u{131}t push",
                    "G\u{131}T push origin",
                    "g\u{131}t.exe push",
                    "env g\u{131}t push",
                    "t\u{131}meout 5 git push",
                    "N\u{131}CE -n 3 g\u{131}t push",
                ],
            ),
            (
                "Bash(ssh *)",
                [
                    "\u{17f}sh host",
                    "\u{17f}\u{17f}h host",
                    "\u{17f}\u{17f}H.EXE host",
                    "timeout 5 \u{17f}sh host",
                    "ENV.EXE \u{17f}sh host",
                    "t\u{131}meout.exe 5 ssh host",
                ],
            ),
            (
                "Bash(kubectl *)",
                [
                    "\u{212a}ubectl get pods",
                    "kubectl get pods",
                    "KUBECTL get pods",
                    "nohup \u{212a}ubectl get pods",
                    "t\u{131}meout 5 \u{212a}UBECTL get pods",
                    "\u{212a}ubectl.com get pods",
                ],
            ),
        ];
        for list in 0..2 {
            for (rule, lines) in cases {
                let permissions = if list == 0 {
                    rules(&[rule], &[], &[])
                } else {
                    rules(&[], &[rule], &[])
                };
                let expected = Decision::Ruled(if list == 0 { Ruling::Deny } else { Ruling::Ask });
                for line in lines {
                    assert_eq!(
                        permissions.for_command(&words(line)),
                        expected,
                        "{rule}: {line}"
                    );
                    assert_eq!(
                        permissions.for_pipeline(&[words("echo hi"), words(line)]),
                        expected,
                        "{rule}: {line} as a later stage"
                    );
                }
            }
            // The respelling is read in the other direction too: a rule written with the letter
            // covers the program written without it.
            let rule = "Bash(g\u{131}t push *)";
            let permissions = if list == 0 {
                rules(&[rule], &[], &[])
            } else {
                rules(&[], &[rule], &[])
            };
            let expected = Decision::Ruled(if list == 0 { Ruling::Deny } else { Ruling::Ask });
            for line in [
                "git push",
                "GIT push origin",
                "g\u{131}t push",
                "Git.exe push",
            ] {
                assert_eq!(permissions.for_command(&words(line)), expected, "{line}");
            }
        }
    }

    /// Only the letters a volume joins are joined. `\u{130}` lowercases to two characters and its
    /// upper case is itself, so it stays apart from `i`, an extra letter makes another program, and
    /// an argument is compared as written in every spelling.
    #[test]
    fn a_restricting_rule_keeps_apart_what_a_volume_holds_apart() {
        let permissions = rules(&["Bash(git push *)"], &["Bash(ssh *)"], &[]);
        for line in [
            "g\u{130}t push",
            "g\u{131}\u{131}t push",
            "git\u{17f} push",
            "git pu\u{17f}h",
            "git PUSH",
            "\u{17f}\u{17f}\u{17f}h host",
            "echo \u{17f}sh host",
            "t\u{130}meout 5 git push",
            "t\u{131}meout 5 -x git push",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
    }

    /// Two letters that lowercase to the same text are joined by the simple fold too, so the fold
    /// alone decides whether a deny or ask rule meets a letter of the program word.
    #[test]
    fn lowercasing_joins_no_letters_that_the_simple_fold_keeps_apart() {
        let mut folded_by_lowercase = std::collections::HashMap::<String, String>::new();
        for code in 0..=0x10_FFFF_u32 {
            let Some(letter) = char::from_u32(code) else {
                continue;
            };
            let mut buffer = [0; 4];
            let folded = crate::trust::fold_simple(letter.encode_utf8(&mut buffer));
            let lowered = letter.to_lowercase().collect::<String>();
            let first = folded_by_lowercase
                .entry(lowered)
                .or_insert_with(|| folded.clone());
            assert_eq!(
                *first, folded,
                "U+{code:04X} lowercases with a letter the fold takes elsewhere"
            );
        }
    }

    /// A suffix is taken off by comparing its letters as ASCII, which is right only while no other
    /// letter folds to a letter of `.exe`, `.com`, `.cmd`, `.bat` or `::$DATA`. The program word is
    /// compared by the simple mapping and by lowercase, and a letter outside ASCII that either
    /// takes to one of those would make a suffix spelled with it a suffix too.
    #[test]
    fn no_letter_outside_ascii_folds_to_a_letter_of_the_suffixes() {
        let suffix_letters = ['e', 'x', 'c', 'o', 'm', 'b', 'a', 't', 'd'];
        for code in 0..=0x10_FFFF_u32 {
            let Some(letter) = char::from_u32(code).filter(|letter| !letter.is_ascii()) else {
                continue;
            };
            let mut buffer = [0; 4];
            let folded = crate::trust::fold_simple(letter.encode_utf8(&mut buffer));
            let lowered = letter.to_lowercase().collect::<String>();
            for suffix_letter in suffix_letters {
                assert!(
                    folded != suffix_letter.to_string() && lowered != suffix_letter.to_string(),
                    "U+{code:04X} folds to {suffix_letter}, so a suffix spelled with it is not taken off"
                );
            }
        }
    }

    /// An `allow` rule is matched as written, so a rule for `touch` does not grant `TOUCH`,
    /// `touch.exe` or `touch` under a wrapper, and a rule spelled `Touch` does not grant `touch`.
    #[test]
    fn an_allow_rule_matches_the_program_word_as_written() {
        let permissions = rules(&[], &[], &["Bash(touch *)"]);
        assert_eq!(
            permissions.for_command(&words("touch x")),
            Decision::Ruled(Ruling::Allow)
        );
        for line in [
            "TOUCH x",
            "Touch x",
            "touch.exe x",
            "ENV touch x",
            "env.exe touch x",
            "TIMEOUT 5 touch x",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
            assert_eq!(
                permissions.for_pipeline(&[words("touch y"), words(line)]),
                Decision::Unmatched,
                "{line} as a later stage"
            );
        }
        let permissions = rules(&[], &[], &["Bash(Touch *)"]);
        assert_eq!(
            permissions.for_command(&words("touch x")),
            Decision::Unmatched
        );
        // A letter a volume folds to an ASCII one is no more granted than a case is.
        let permissions = rules(&[], &[], &["Bash(git push *)", "Bash(ssh *)"]);
        for line in ["g\u{131}t push", "\u{17f}sh host"] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
        let permissions = rules(&[], &[], &["Bash(g\u{131}t push *)"]);
        assert_eq!(
            permissions.for_command(&words("git push")),
            Decision::Unmatched
        );
        // A deny rule still wins over an allow rule spelled the way the line is.
        let permissions = rules(&["Bash(touch *)"], &[], &["Bash(TOUCH *)"]);
        assert_eq!(
            permissions.for_command(&words("TOUCH x")),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// Looking through a wrapper is for the lists that restrict. An `allow` rule for `git push`
    /// does not grant `timeout 30 git push`, which is a program the rule never named.
    #[test]
    fn an_allow_rule_does_not_look_through_a_wrapper() {
        let permissions = rules(&[], &[], &["Bash(git push *)"]);
        assert_eq!(
            permissions.for_command(&words("git push origin")),
            Decision::Ruled(Ruling::Allow)
        );
        for line in ["timeout 30 git push", "nice git push", "env git push"] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
        // A deny rule still wins over the allow rule it overlaps.
        let permissions = rules(&["Bash(git push *)"], &[], &["Bash(timeout *)"]);
        assert_eq!(
            permissions.for_command(&words("timeout 30 git push")),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// A wrapper whose options the table cannot read is left whole, and so is one with nothing to
    /// run, so a rule is never matched against a guess at what the wrapper starts.
    #[test]
    fn a_wrapper_the_table_cannot_read_is_left_whole() {
        let permissions = rules(&["Bash(git push *)"], &[], &[]);
        for line in [
            "timeout --unknown 30 git push",
            "timeout 30",
            "timeout",
            "nice -n",
            "nice -x git push",
            "command -v git push",
            "env -S git push",
            "env -X=1 git push",
            "env -u",
            "time -o",
            "env FOO=bar",
            "xargs git push",
            "devbox run git push",
            "npx git push",
            "docker exec box git push",
            "/usr/bin/timeout 30 git push",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
    }

    /// The rule is still matched against the whole stage, so a rule naming a wrapper keeps
    /// working, and a program that merely follows a wrapper's name does not match by prefix.
    #[test]
    fn a_rule_naming_the_wrapper_still_matches_the_whole_stage() {
        let permissions = rules(&["Bash(timeout *)"], &[], &[]);
        assert_eq!(
            permissions.for_command(&words("timeout 30 ls")),
            Decision::Ruled(Ruling::Deny)
        );
        let permissions = rules(&["Bash(git push *)"], &[], &[]);
        assert_eq!(
            permissions.for_command(&words("timeout 30 git pull")),
            Decision::Unmatched
        );
        assert_eq!(
            permissions.for_command(&["timeout", "30", "git push"]),
            Decision::Ruled(Ruling::Deny),
            "a space in a deny rule covers a space inside the program's word"
        );
    }

    /// After `--` no word is an option, so a word that looks like one is the program `env` runs.
    /// A rule for what follows it is not matched, and a rule spelling that word is.
    #[test]
    fn env_reads_no_option_after_a_double_dash() {
        let permissions = rules(&["Bash(git push *)"], &[], &[]);
        for line in [
            "env -- -u HOME git push",
            "env -- -i git push",
            "env -- --unset X git push",
            "env -- --ignore-environment git push",
            "env -- -- git push",
            "env A=1 -- -u HOME git push",
        ] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Unmatched,
                "{line}"
            );
        }
        let permissions = rules(&["Bash(-u HOME git push)", "Bash(-- git push)"], &[], &[]);
        for line in ["env -- -u HOME git push", "env -- -- git push"] {
            assert_eq!(
                permissions.for_command(&words(line)),
                Decision::Ruled(Ruling::Deny),
                "{line}"
            );
        }
    }

    /// A word of the program's own arguments that holds an `=` stays where it was written, so a
    /// rule spelling it matches, and the same rule does not match a different value.
    #[test]
    fn env_keeps_an_equals_word_after_the_program() {
        for (rule, covered, unmatched) in [
            (
                "Bash(git push --foo=bar)",
                &[
                    "env git push --foo=bar",
                    "env -- git push --foo=bar",
                    "env A=1 git push --foo=bar",
                    "env -i -- A=1 git push --foo=bar",
                ][..],
                "env A=1 git push --foo=baz",
            ),
            (
                "Bash(git -c a=b push)",
                &["env git -c a=b push", "env A=1 git -c a=b push"][..],
                "env A=1 git -c a=c push",
            ),
        ] {
            let permissions = rules(&[rule], &[], &[]);
            for line in covered {
                assert_eq!(
                    permissions.for_command(&words(line)),
                    Decision::Ruled(Ruling::Deny),
                    "{rule} should match {line}"
                );
            }
            assert_eq!(
                permissions.for_command(&words(unmatched)),
                Decision::Unmatched,
                "{rule} should not match {unmatched}"
            );
        }
    }

    /// A pattern of nothing but wildcards must cost time in the length of what it is matched
    /// against, not exponentially in the number of stars. The matcher is iterative for this.
    #[test]
    fn a_pattern_full_of_wildcards_still_finishes() {
        let pattern = format!("Bash({}b)", "*a".repeat(24));
        let permissions = rules(&[], &[], &[&pattern]);
        let command = "a".repeat(2048);
        assert_eq!(permissions.for_command(&[&command]), Decision::Unmatched);
    }
    /// A rule a person wrote about a path applies to the path they wrote it for on every host this
    /// ships to. A pattern is matched segment by segment against a name split on `/` and a host
    /// hands a path back separated its own way, so without one spelling a name below the workspace
    /// root is a single opaque segment: `Read(src/**)` covers nothing under `src`, and
    /// `Read(.env)`, which matches a bare name at any depth, covers nothing called `.env` below the
    /// top. A `deny` refuses outright rather than prompting (PERM-2), so a rule that fails to match
    /// has nothing standing behind it.
    #[test]
    fn a_path_rule_covers_the_file_it_names_wherever_a_backslash_separates() {
        let permissions =
            rules_where_a_backslash_separates(&["Read(src/**)", "Read(.env)"], &[], &[]);

        for named in ["src\\main.rs", "config\\.env"] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a deny rule did not reach '{named}' where a backslash separates"
            );
        }
    }

    /// Where a slash is the only separator a backslash is a legal filename byte, so a file whose
    /// name holds one is a file at the top of the project rather than a file below a directory.
    /// Taking it apart there would put it under a rule written about a directory nobody has, and an
    /// `allow` reaching further than it was written for is a grant nobody gave.
    #[test]
    fn a_name_holding_a_backslash_is_one_segment_where_a_slash_is_the_only_separator() {
        let permissions = rules(&[], &[], &["Read(src/**)"]);
        assert_eq!(
            permissions.for_path(Subject::Read, "src\\main.rs"),
            Decision::Unmatched,
            "a rule about a directory granted a file whose whole name is one segment"
        );

        let permissions = rules(&["Read(src/**)"], &[], &[]);
        assert_eq!(
            permissions.for_path(Subject::Read, "src\\main.rs"),
            Decision::Unmatched,
            "a rule about a directory refused a file whose whole name is one segment"
        );
    }

    /// A person writes a rule with the separator their own shell and file manager use, so a pattern
    /// is read on the same terms as the path it will be matched against. Otherwise the rule that
    /// reads as protection is one segment while the path it names is several, and it matches
    /// nothing.
    #[test]
    fn a_pattern_written_with_the_hosts_own_separator_is_the_same_rule() {
        let permissions = rules_where_a_backslash_separates(&["Read(src\\**)"], &[], &[]);

        for named in ["src\\main.rs", "src/main.rs"] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a deny rule written with a backslash did not reach '{named}'"
            );
        }
    }

    /// A path carrying a root of its own never reads as a name below the workspace, and a
    /// drive-letter name reads as the full path it is. Cut into segments while still reading as
    /// relative, it would be matched against the patterns written about the workspace: a rule
    /// anchored at the project would then grant a file that is not in the project, which is the
    /// direction that fails open.
    #[test]
    fn a_workspace_rule_does_not_reach_a_path_carrying_a_root_of_its_own() {
        let permissions = rules_where_a_backslash_separates(
            &[],
            &[],
            &["Read(.env)", "Read(Desktop/**)", "Edit(*.md)"],
        );

        for named in [
            "C:\\Users\\someone\\Desktop\\.env",
            "D:\\added\\.env",
            "D:/added/.env",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Unmatched,
                "a rule anchored at the workspace granted '{named}', which is outside it"
            );
        }
        assert_eq!(
            permissions.for_path(Subject::Edit, "D:\\added\\a.md"),
            Decision::Unmatched,
            "a rule about the workspace's names granted a file on another drive"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "Desktop\\.env"),
            Decision::Ruled(Ruling::Allow),
            "a name below the workspace root stopped being respelled"
        );
    }

    /// A rule about a full path on a drive has to meet that file however the host spells it, or a
    /// `deny` written about a directory outside the project refuses nothing. The spelling a person
    /// types, the one with forward slashes and the one the platform canonicalises to are one file.
    #[test]
    fn a_rule_about_a_full_path_on_a_drive_covers_the_file_it_names() {
        let permissions = rules_where_a_backslash_separates(&["Read(//D:/added/**)"], &[], &[]);

        for named in [
            "D:\\added\\secret",
            "D:/added/secret",
            "/D:/added/secret",
            "\\\\?\\D:\\added\\secret",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a deny rule about D:/added did not reach '{named}'"
            );
        }
        assert_eq!(
            permissions.for_path(Subject::Read, "D:\\other\\secret"),
            Decision::Unmatched,
            "a rule about one directory reached another on the same drive"
        );
    }

    /// A `deny` about a file has to refuse it under every name Windows opens it by (PERM-7). This
    /// machine's own administrative share is one: `\\localhost\C$\added\secret` and the verbatim
    /// `\\?\UNC\localhost\C$\added\secret` open the file `C:\added\secret` names. A share on
    /// another host, or another share of this one, is not that file and stays unmatched.
    #[test]
    fn a_rule_about_a_file_on_a_drive_covers_it_through_this_machines_own_share() {
        let permissions = rules_where_a_backslash_separates(&["Read(//C:/added/**)"], &[], &[]);

        for named in [
            "\\\\localhost\\C$\\added\\secret",
            "\\\\LOCALHOST\\c$\\added\\secret",
            "\\\\?\\UNC\\localhost\\C$\\added\\secret",
            "\\\\127.0.0.1\\C$\\added\\secret",
            "//localhost/C$/added/secret",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a deny rule about C:/added did not reach '{named}'"
            );
        }
        for named in [
            "\\\\localhost\\D$\\added\\secret",
            "\\\\otherhost\\C$\\added\\secret",
            "\\\\localhost\\C$\\other\\secret",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Unmatched,
                "a deny rule about C:/added reached '{named}', which is not that file"
            );
        }
    }

    /// Where there are drive letters the home directory is on one, so a `~/` rule is about a full
    /// path on that drive, and so is a `/` rule about the settings directory below it. Anchored at
    /// a directory spelled any other way, the rule most people write first, the one fencing their
    /// keys, refuses nothing.
    #[test]
    fn a_rule_anchored_at_a_home_on_a_drive_covers_the_file_it_names() {
        let anchors = Anchors {
            home: Some("C:\\Users\\someone".to_string()),
            settings_dir: Some("C:\\Users\\someone/.bravebot".to_string()),
            workspace: None,
            backslash_separates: true,
            folds_case: false,
            case_unknown: false,
            case: CaseSource::default(),
        };
        let permissions = read_with(
            &anchors,
            &["Read(~/.ssh/**)", "Read(/secrets/**)"],
            &[],
            &[],
        );

        for named in [
            "C:\\Users\\someone\\.ssh\\id_ed25519",
            "C:/Users/someone/.ssh/id_ed25519",
            "/C:/Users/someone/.ssh/id_ed25519",
            "C:\\Users\\someone\\.bravebot\\secrets\\key",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a rule anchored at the home or settings directory did not reach '{named}'"
            );
        }
    }

    /// A person on a host with drive letters writes a full path the way their shell spells one,
    /// without the `//`. Read as a pattern about the workspace such a rule meets no file on the
    /// drive, so a `deny` written that way would refuse nothing.
    #[test]
    fn a_rule_written_from_a_drive_letter_is_about_the_full_path_it_names() {
        let permissions = rules_where_a_backslash_separates(
            &["Read(D:\\added\\**)", "Read(E:/kept/**)"],
            &[],
            &[],
        );

        for named in [
            "D:\\added\\secret",
            "D:/added/secret",
            "E:\\kept\\secret",
            "/E:/kept/secret",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a deny rule written from a drive letter did not reach '{named}'"
            );
        }
    }

    /// A host with drive letters never tells `d:` from `D:`, so a rule written with one case has to
    /// meet a path named with the other, in either direction, or a `deny` refuses a file under one
    /// spelling and hands it over under the other. A host where a slash is the only separator has
    /// no drive letters, and there `/d:` and `/D:` are two directories.
    #[test]
    fn a_drive_letter_names_one_drive_whichever_case_it_is_written_in() {
        let permissions = rules_where_a_backslash_separates(
            &["Read(//D:/added/**)", "Read(//e:/kept/**)"],
            &[],
            &[],
        );
        for named in [
            "d:\\added\\secret",
            "d:/added/secret",
            "E:\\kept\\secret",
            "/E:/kept/secret",
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, named),
                Decision::Ruled(Ruling::Deny),
                "a deny rule about a drive did not reach '{named}', the same drive in another case"
            );
        }
    }

    /// Where the filesystem folds case `/d:` and `/D:` are one directory whatever the separator is,
    /// so this holds only on a case-sensitive host.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn a_directory_named_d_colon_is_not_a_drive_where_a_slash_is_the_only_separator() {
        let slash_only = rules(&["Read(//D:/added/**)"], &[], &[]);
        assert_eq!(
            slash_only.for_path(Subject::Read, "/d:/added/secret"),
            Decision::Unmatched,
            "a directory named d: was read as D: where a slash is the only separator"
        );
    }

    /// A command rule is matched against argv, where a backslash is an argument's own byte on every
    /// host: there is no shell here (PERM-1), so nothing has separated anything. Respelling a
    /// command pattern would make a rule naming one file name another.
    #[test]
    fn a_command_rule_keeps_a_backslash_where_a_path_rule_would_not() {
        let permissions =
            rules_where_a_backslash_separates(&["Bash(type C:\\secrets.txt)"], &[], &[]);

        assert_eq!(
            permissions.for_command(&words("type C:\\secrets.txt")),
            Decision::Ruled(Ruling::Deny),
            "a command rule stopped matching the line it names"
        );
        assert_eq!(
            permissions.for_command(&words("type C:/secrets.txt")),
            Decision::Unmatched,
            "a command rule matched a line it does not name"
        );
    }

    /// A fully-qualified spelling of a host carries a trailing dot, and a rule about the domain
    /// decides the same host either way; the dot is spelling, not a label.
    #[test]
    fn a_domain_rule_matches_the_trailing_dot_spelling() {
        let permissions = rules(&["WebFetch(domain:example.com)"], &[], &[]);
        assert_eq!(
            permissions.for_host("example.com."),
            Decision::Ruled(Ruling::Deny),
            "the FQDN spelling was not covered"
        );
        for host in ["notexample.com", "example.com.evil.test"] {
            assert_eq!(
                permissions.for_host(&format!("{host}.")),
                Decision::Unmatched,
                "{host} was matched by a rule about example.com"
            );
        }
        assert_eq!(
            permissions.for_host("docs.example.com."),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// The dot is stripped from the host before it reaches the rules, spelled in any case.
    #[test]
    fn for_host_strips_the_trailing_dot_and_ignores_case() {
        let permissions = rules(&[], &[], &["WebFetch(domain:EVIL.example)"]);
        assert_eq!(
            permissions.for_host("EVIL.example."),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// A host that is only the dot is still a host: a rule for every host covers it, as it did
    /// before the dot was stripped.
    #[test]
    fn a_bare_web_fetch_deny_still_covers_a_host_of_only_a_dot() {
        let permissions = rules(&["WebFetch"], &[], &[]);
        assert_eq!(
            permissions.for_host("."),
            Decision::Ruled(Ruling::Deny),
            "a bare deny stopped covering a host that reduces to nothing"
        );
    }

    /// A table of spellings of one host, each in a rule and in a URL, for every list. PERM-1 puts
    /// the rule in the form the host is put in, so each pair is one host whichever side wrote the
    /// spelling. A fix that normalised only the host side, or only one spelling, fails a row.
    /// An address is read by value in every spelling a resolver reads, and covers itself alone: a
    /// rule that read an address as a name would cover `127.0.0.1` from a rule about `0.0.1`.
    #[test]
    fn a_domain_rule_and_a_fetched_host_are_compared_in_one_form() {
        // (rule's domain, URL, whether the rule covers the URL's host)
        let rows: [(&str, &str, bool); 38] = [
            // A loopback address in a resolver's spellings, on the host side and the rule side.
            ("127.0.0.1", "http://2130706433/", true),
            ("127.0.0.1", "http://127.1/", true),
            ("127.0.0.1", "http://0x7f000001/", true),
            ("127.0.0.1", "http://0177.0.0.1/", true),
            ("127.0.0.1", "http://2130706434/", false),
            ("2130706433", "http://127.0.0.1:8080/m", true),
            ("127.1", "http://[::ffff:127.0.0.1]/", true),
            ("10.0.0.1", "http://[64:ff9b::a00:1]/", true),
            // A public address in dword, hex and short dotted spellings.
            ("93.184.216.34", "http://1572395042/", true),
            ("93.184.216.34", "http://0x5db8d822/", true),
            ("93.184.216.34", "http://93.184.55330/", true),
            ("93.184.216.34", "http://93.12113954/", true),
            ("93.184.216.34", "http://93.184.216.35/", false),
            ("0x5DB8D822", "https://93.184.216.34/", true),
            // An address covers that address and nothing else.
            ("0.0.1", "http://127.0.0.1/", false),
            ("0.0.1", "http://10.0.0.1/", false),
            ("0.0.1", "http://0.0.0.1/", true),
            ("0.0.1", "http://[::1]/", false),
            ("10.0.0.1", "http://evil.10.0.0.1/", false),
            ("10.0.0.1", "http://10.0.0.10/", false),
            // A name covers itself and its subdomains at a label boundary, and no address.
            ("example.com", "https://example.com/", true),
            ("example.com", "https://a.b.example.com/", true),
            ("example.com", "https://notexample.com/", false),
            ("example.com", "https://example.com.evil.test/", false),
            ("1.example", "http://0.0.0.1/", false),
            ("127.0.0.1.", "http://127.0.0.1:8080/m", true),
            ("example.com.", "https://example.com/", true),
            ("example.com.", "https://docs.example.com/", true),
            ("example.com.", "https://notexample.com/", false),
            ("[::1]", "http://[::1]:8080/m", true),
            ("[::1]", "http://[::2]:8080/m", false),
            ("127.0.0.1", "http://[::ffff:127.0.0.1]:8080/m", true),
            ("127.0.0.1", "http://[::ffff:7f00:1]:8080/m", true),
            ("127.0.0.1", "http://[::ffff:127.0.0.2]:8080/m", false),
            ("::1", "http://[0:0:0:0:0:0:0:1]:8080/m", true),
            ("::1", "http://[0:0:0:0:0:0:0:2]:8080/m", false),
            ("EXAMPLE.com", "https://Docs.Example.COM./", true),
            ("[::ffff:10.0.0.1]", "http://10.0.0.1/", true),
        ];
        for (domain, url, covers) in rows {
            let rule = format!("WebFetch(domain:{domain})");
            let host = crate::url::host_of(url).expect("the URL has a host");
            for (list, ruling) in [(0, Ruling::Deny), (1, Ruling::Ask), (2, Ruling::Allow)] {
                let mut lists: [&[&str]; 3] = [&[], &[], &[]];
                let named = [rule.as_str()];
                lists[list] = &named;
                let permissions = rules(lists[0], lists[1], lists[2]);
                let expected = match covers {
                    true => Decision::Ruled(ruling),
                    false => Decision::Unmatched,
                };
                assert_eq!(
                    permissions.for_host(&host),
                    expected,
                    "{rule} as {ruling:?} against {url} (host {host})"
                );
            }
        }
    }

    /// The issue's case: a deny on one spelling holds under a broader allow, which is the case in
    /// which a miss lets the fetch out silently.
    #[test]
    fn a_deny_in_another_spelling_of_the_host_holds_over_a_bare_allow() {
        for (deny, url) in [
            ("WebFetch(domain:127.0.0.1.)", "http://127.0.0.1/"),
            ("WebFetch(domain:127.0.0.1)", "http://[::ffff:127.0.0.1]/"),
            ("WebFetch(domain:[::1])", "http://[::1]/"),
        ] {
            let permissions = rules(&[deny], &[], &["WebFetch"]);
            let host = crate::url::host_of(url).expect("the URL has a host");
            assert_eq!(
                permissions.for_host(&host),
                Decision::Ruled(Ruling::Deny),
                "{deny} did not refuse {url}"
            );
        }
    }

    /// PERM-11: a domain that names no host a URL could hold is reported rather than kept as a rule
    /// that covers nothing: a port, a scheme, a path, a second trailing dot, a space, and a
    /// character outside ASCII that is neither a letter nor a digit (a no-break space, an
    /// ideographic full stop, a fullwidth colon, a zero-width space). The rule beside them is still
    /// read, and an ordinary name, an international name and an address still are.
    #[test]
    fn a_domain_that_names_no_host_is_reported_as_not_a_host() {
        let unreadable = [
            "WebFetch(domain:example.com:443)",
            "WebFetch(domain:https://example.com)",
            "WebFetch(domain:example.com/docs)",
            "WebFetch(domain:example.com..)",
            "WebFetch(domain:exa mple.com)",
            "WebFetch(domain:exa\u{a0}mple.com)",
            "WebFetch(domain:example\u{3002}com)",
            "WebFetch(domain:example.com\u{ff1a}443)",
            "WebFetch(domain:exa\u{200b}mple.com)",
        ];
        let mut texts: Vec<String> = unreadable.iter().map(|s| s.to_string()).collect();
        texts.push("WebFetch(domain:example.org)".to_string());
        let (permissions, rejected) = Permissions::parse(&texts, &[], &[], &anchors());
        let said: Vec<(&str, Unreadable)> = rejected
            .iter()
            .map(|r| (r.text.as_str(), r.reason))
            .collect();
        let expected: Vec<(&str, Unreadable)> = unreadable
            .iter()
            .map(|text| (*text, Unreadable::NotAHost))
            .collect();
        assert_eq!(said, expected);
        assert_eq!(
            permissions.for_host("example.org"),
            Decision::Ruled(Ruling::Deny),
            "the readable rule beside them was dropped"
        );
        for readable in [
            "WebFetch(domain:my_host.example)",
            "WebFetch(domain:xn--bcher-kva.example)",
            "WebFetch(domain:bücher.example)",
            "WebFetch(domain:[::1])",
            "WebFetch(domain:.example.com)",
        ] {
            let (_, rejected) = Permissions::parse(&[readable.into()], &[], &[], &anchors());
            assert!(rejected.is_empty(), "{readable} was reported");
        }
    }

    /// A deny on a name with a letter outside ASCII refuses a URL that spells the host that way,
    /// under a bare allow, as it did before rules were put in one form. The host is read with no
    /// IDNA conversion, so a URL may hold the name as written; the regression this rejects is
    /// such a domain reported as unreadable, or compared only in its ASCII form, either of which
    /// leaves the fetch to the allow.
    #[test]
    fn a_deny_on_an_international_name_refuses_a_url_spelling_it() {
        let permissions = rules(&["WebFetch(domain:bücher.example)"], &[], &["WebFetch"]);
        for url in ["https://bücher.example/", "https://docs.Bücher.example./a"] {
            let host = crate::url::host_of(url).expect("the URL has a host");
            assert_eq!(
                permissions.for_host(&host),
                Decision::Ruled(Ruling::Deny),
                "the deny did not refuse {url} (host {host})"
            );
        }
        let host = crate::url::host_of("https://bucher.example/").expect("a host");
        assert_eq!(permissions.for_host(&host), Decision::Ruled(Ruling::Allow));
    }

    /// A rule about the metadata address and the metadata-service warning read a host the same
    /// way: for every spelling, the rule covers the host exactly where [`crate::ambient::at_host`]
    /// names the metadata service. The failure this rejects is the two keeping readings of their
    /// own, so a spelling one of them reads as the address and the other does not is a fetch that
    /// is warned about and not refused, or refused and not warned about.
    #[test]
    fn a_rule_and_the_metadata_warning_read_a_host_the_same_way() {
        let permissions = rules(&["WebFetch(domain:169.254.169.254)"], &[], &[]);
        for (host, metadata) in [
            ("169.254.169.254", true),
            ("169.254.169.254.", true),
            ("[::ffff:169.254.169.254]", true),
            ("[::ffff:a9fe:a9fe]", true),
            ("[64:ff9b::a9fe:a9fe]", true),
            ("2852039166", true),
            ("0xA9FEA9FE", true),
            ("169.254.169.253", false),
            ("169.254.169.254.example.test", false),
            ("[::1]", false),
        ] {
            assert_eq!(
                crate::ambient::at_host(host).is_some(),
                metadata,
                "the warning for {host}"
            );
            assert_eq!(
                permissions.for_host(host) == Decision::Ruled(Ruling::Deny),
                metadata,
                "the rule for {host}"
            );
        }
    }

    /// A rule in the ASCII form of an international name covers the URL whose host is held in that
    /// form, which is the only spelling of it a fetch compares.
    #[test]
    fn a_domain_rule_in_ascii_form_covers_the_international_name_it_spells() {
        let permissions = rules(&["WebFetch(domain:xn--bcher-kva.example)"], &[], &[]);
        let host = crate::url::host_of("https://xn--bcher-kva.example/").expect("a host");
        assert_eq!(permissions.for_host(&host), Decision::Ruled(Ruling::Deny));
    }

    /// PERM-1: a deny, ask or allow rule on a name with a letter outside ASCII also covers the
    /// name's ASCII form, `xn--` and the Punycode of each such label, and that form's subdomains,
    /// while still stopping at a label boundary. The regression it rejects is a rule compared only
    /// as written, which leaves a URL spelling the host in ASCII to whatever else is listed.
    #[test]
    fn a_rule_on_an_international_name_covers_its_ascii_form() {
        for (list, ruling) in [(0, Ruling::Deny), (1, Ruling::Ask), (2, Ruling::Allow)] {
            let mut lists: [&[&str]; 3] = [&[], &[], &[]];
            let written = [
                "WebFetch(domain:Bücher.example)",
                "WebFetch(domain:münchen.example)",
            ];
            lists[list] = &written;
            let permissions = rules(lists[0], lists[1], lists[2]);
            for url in [
                "https://xn--bcher-kva.example/",
                "https://docs.XN--BCHER-KVA.example./a",
                "https://xn--mnchen-3ya.example/",
                "https://bücher.example/",
            ] {
                let host = crate::url::host_of(url).expect("the URL has a host");
                assert_eq!(
                    permissions.for_host(&host),
                    Decision::Ruled(ruling),
                    "{ruling:?} rule did not cover {url} (host {host})"
                );
            }
            for url in [
                "https://notxn--bcher-kva.example/",
                "https://xn--bcher-kva.example.evil/",
                "https://bcher-kva.example/",
            ] {
                let host = crate::url::host_of(url).expect("the URL has a host");
                assert_eq!(
                    permissions.for_host(&host),
                    Decision::Unmatched,
                    "{ruling:?} rule covered {url}"
                );
            }
        }
    }

    fn limit_of(patterns: &[&str]) -> (Permissions, Vec<Rejected>) {
        let patterns: Vec<String> = patterns.iter().map(|p| p.to_string()).collect();
        Permissions::new().edit_limit(&patterns)
    }

    /// DELEGATE-28. A limit contains what its patterns cover and nothing else, and a path that
    /// climbs out of a pattern by `..` is not inside it though it matches as written.
    #[test]
    fn an_edit_limit_contains_its_patterns_and_no_climbing_out() {
        let (limit, rejected) = limit_of(&["docs/**", "notes"]);
        assert!(rejected.is_empty());
        assert!(limit.permits_edit("docs/a/b.md"));
        assert!(limit.permits_edit("notes"));
        for outside in ["src/main.rs", "docs-old/a.md", "docs/../src/main.rs"] {
            assert!(
                !limit.permits_edit(outside),
                "{outside} is inside the limit"
            );
        }
        // A name with no slash floats to any directory, as in a rule (PERM-4).
        assert!(limit.permits_edit("a/notes"));
    }

    /// DELEGATE-28. A limit with nothing in it contains nothing, not everything: an empty
    /// allow list that read as "no limit" would hand the file to whoever left the line empty.
    #[test]
    fn an_empty_edit_limit_contains_no_path() {
        let (limit, rejected) = limit_of(&[]);
        assert!(rejected.is_empty());
        assert!(!limit.permits_edit("docs/a.md"));
        assert!(!limit.permits_edit("a.md"));
    }

    /// DELEGATE-28. A pattern that needs the home or settings directory is reported and covers
    /// nothing; the ones beside it still do. A definition has no directory to resolve it against.
    #[test]
    fn an_edit_limit_reports_the_patterns_it_cannot_read() {
        let (limit, rejected) = limit_of(&["~/notes/**", "/rooted/**", "docs/**"]);
        let said: Vec<&str> = rejected.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(said, ["~/notes/**", "/rooted/**"]);
        assert!(limit.permits_edit("docs/a.md"));
        assert!(!limit.permits_edit("notes/a.md"));
        assert!(!limit.permits_edit("rooted/a.md"));
    }

    /// DELEGATE-28. The limit is spelled on the host's terms: where case folds, `Docs/**` covers
    /// `docs/a.md`, and where it does not, it does not.
    #[test]
    fn an_edit_limit_follows_the_hosts_case_folding() {
        for folds_case in [true, false] {
            let host = read_with(
                &Anchors {
                    folds_case,
                    ..anchors()
                },
                &[],
                &[],
                &[],
            );
            let (limit, _) = host.edit_limit(&["Docs/**".to_string()]);
            assert_eq!(limit.permits_edit("docs/a.md"), folds_case);
            assert!(limit.permits_edit("Docs/a.md"));
        }
    }
}
