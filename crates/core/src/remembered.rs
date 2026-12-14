//! The command lines a person asked to be remembered past the session.
//!
//! A third standing answer at the run prompt, beside the vouched list in [`crate::programs`] and
//! the rules in [`crate::permissions`], and the only one that outlives the session that gave it.
//! What it grants is the smaller half of a vouch: a covered line runs without anybody being asked,
//! and what it prints carries the label it would have carried anyway, which is untrusted and
//! private. Nothing here raises a label, reads the trust map or writes one.
//!
//! # A line, not a pattern
//!
//! An entry holds the plan as it was approved, field by field: each step's name, the file that name
//! resolved to, each argument on its own, each environment assignment with its name and its value
//! apart, and where each stream went. A later plan is covered when every one of those is equal and
//! in no other case, so nothing in an entry has a spelling that means "any text" and no entry can
//! reach a second line. That is the whole difference from a rule in the settings file, which is
//! matched against one string in a language where a character means anything, and which is the way
//! to cover a family of lines on purpose.
//!
//! # The one exception: a scope
//!
//! A second answer, for a line the table in [`scopes`] lists, records a named group of lines: the
//! sub-commands the table puts in the group, each with one argument left as a number slot, on the
//! one repository the line named. `gh pr view 1081 --repo brave/bravebot` becomes `gh pr view
//! <number> --repo brave/bravebot` and the same for `gh pr diff`, `gh pr checks` and `gh issue
//! view`. The slot admits a decimal integer and nothing else, every other field is compared as
//! before, and a line the table does not list can only be recorded exact. The table is written by
//! hand and never built from anything a run printed ([RUN-20]).
//!
//! [RUN-20]: ../../../docs/specs/tools/run.md
//!
//! The joins are part of an entry too. `a && b`, `a | b` and `a ; b` run the same programs and are
//! three different lines, so the shape is recorded and compared rather than flattened away.
//!
//! # What is deliberately not in an entry
//!
//! The directory. The record is kept per directory by whoever holds it, and a line is only ever
//! recorded where it runs at the workspace root, so the directory is the file the entry sits in
//! rather than a field inside it.
//!
//! The label of anything fed to the first step. That is the policy's own [`crate::command::Plan`]
//! field rather than something the line says, so an entry cannot account for it and the gate asks
//! about private input before it consults this at all.
//!
//! # Files
//!
//! The same record holds the files a person agreed, at a write prompt, that a write may create a
//! credential in ([`FileEntry`]). A separate list with a separate key, so no line can cover a file
//! and no file can cover a line.
//!
//! This crate performs no I/O, so where the entries are kept and how they are spelled on disk is
//! `bravebot_agent::remembered`'s.

use crate::command::{Joiner, Plan, Route, Step, Steps, quoted};
use std::path::PathBuf;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// One argument of a remembered step: a value to be equal to, a slot a number fills, or a number
/// written between two fixed texts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub enum RememberedArg {
    /// This text and no other.
    Literal(String),
    /// Any decimal integer, spelled with digits only.
    Number,
    /// The number of a workflow run or a job, spelled with digits only, as [`is_id`] admits one.
    Id,
    /// `before`, then a decimal integer as [`Self::Number`] admits one, then `after`, as one
    /// argument, such as `repos/brave/bravebot/pulls/<number>/comments`.
    ///
    /// The number is read as the text between the two, so `before` and `after` are matched where
    /// they stand and the middle has to be digits alone: no `/`, no second number, no text of any
    /// other kind can fill it.
    NumberBetween { before: String, after: String },
}

impl RememberedArg {
    /// Whether `seen`, an argument of a step about to run, is what this one admits.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::arg_admits(*self, seen@),
    ))]
    fn admits(&self, seen: &str) -> bool {
        match self {
            Self::Literal(text) => crate::compare::same_text(text, seen),
            // Digits only, so a slot cannot admit a flag or a name.
            Self::Number => crate::compare::is_number(seen),
            // Digits only, as a number slot is, with a larger bound.
            Self::Id => crate::compare::is_id(seen),
            Self::NumberBetween { before, after } => {
                crate::compare::is_number_between(before, after, seen)
            }
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Literal(text) => quoted(text),
            // A literal `<number>` draws quoted, because it holds a `>`, so this cannot be spelled
            // by an argument.
            Self::Number => "<number>".to_string(),
            Self::Id => "<id>".to_string(),
            // Quoted as a whole around the marker, as a literal holding `<` and `>` would be.
            Self::NumberBetween { before, after } => quoted(&format!("{before}<number>{after}")),
        }
    }
}

/// Digits only and small enough to be a number of an issue or a pull request.
///
/// `str::parse` alone would accept a leading `+`, and a leading `-` would read as a flag.
pub fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u32>().is_ok()
}

/// Digits only and small enough to be the number of a workflow run or a job, which pass
/// [`is_number`]'s bound.
pub fn is_id(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u64>().is_ok()
}

/// A list of field names `gh --json` reads: names of ASCII letters, each followed by a comma but the
/// last. A field is a name `gh` looks up, so nothing here is read as a path, an expression or a flag.
pub fn is_field_list(text: &str) -> bool {
    !text.is_empty()
        && text
            .split(',')
            .all(|field| !field.is_empty() && field.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// A name the planner writes as an option's value, such as a label, a branch or a login: ASCII
/// letters, digits, `-`, `_`, `.` and `/`, not starting with `-`, and at most 100 bytes.
///
/// `gh` quotes such a value into a search, or passes it as one parameter of a request, on the
/// scope's repository. None of these characters closes a quotation or a group, and none of them
/// starts a qualifier, so the value cannot widen the request to another repository. A first `-`
/// would be read as a flag.
pub fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && !text.starts_with('-')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
}

/// What an option of a remembered step admits after its flag.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub enum OptionValue {
    /// Nothing: the flag is the whole option.
    Flag,
    /// This text and no other.
    Literal(String),
    /// A number as [`is_number`] admits one.
    Number,
    /// A number as [`is_id`] admits one.
    Id,
    /// A list of field names as [`is_field_list`] admits one.
    Fields,
    /// One of these texts and no other, such as the states `gh` lists by.
    OneOf(Vec<String>),
    /// A name the planner writes, as [`is_name`] admits one. A line that gives one is covered only
    /// while the planner's context is public, since the name is sent to the server (RUN-20).
    Name,
}

impl OptionValue {
    /// Whether the option takes the argument after its flag as its value.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::takes_value(*self),
    ))]
    fn takes_value(&self) -> bool {
        !matches!(self, Self::Flag)
    }

    /// Whether this admits a name the planner writes.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == (*self is Name),
    ))]
    fn is_name(&self) -> bool {
        matches!(self, Self::Name)
    }

    /// Whether `seen`, the argument after the flag, is a value this admits.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::value_admits(*self, seen@),
    ))]
    fn admits(&self, seen: &str) -> bool {
        match self {
            Self::Flag => false,
            Self::Literal(text) => crate::compare::same_text(text, seen),
            Self::Number => crate::compare::is_number(seen),
            Self::Id => crate::compare::is_id(seen),
            Self::Fields => {
                // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
                crate::compare::is_field_list(seen)
            }
            Self::OneOf(texts) => one_of(texts, seen),
            Self::Name => {
                // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
                crate::compare::is_name(seen)
            }
        }
    }

    fn display(&self) -> Option<String> {
        match self {
            Self::Flag => None,
            Self::Literal(text) => Some(quoted(text)),
            Self::Number => Some("<number>".to_string()),
            Self::Id => Some("<id>".to_string()),
            Self::Fields => Some("<fields>".to_string()),
            Self::Name => Some("<name>".to_string()),
            Self::OneOf(texts) => Some(
                texts
                    .iter()
                    .map(|text| quoted(text))
                    .collect::<Vec<_>>()
                    .join("|"),
            ),
        }
    }
}

/// Whether `seen` is one of `texts`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::one_of(texts@, seen@),
))]
fn one_of(texts: &[String], seen: &str) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= texts@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] texts@[k])@ != seen@,
        decreases texts.len() - at,
    ))]
    while at < texts.len() {
        if crate::compare::same_text(texts[at].as_str(), seen) {
            return true;
        }
        at += 1;
    }
    false
}

/// An option a remembered step may be given after its arguments, in any order with the others.
///
/// Each is used at most once. A `required` one has to be there, so a line without it is another
/// line, as `--repo` is for every scope that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct RememberedOption {
    /// The flag as `gh` spells it in full: `--json`, never `-q` or `--json=...`.
    pub flag: String,
    pub value: OptionValue,
    pub required: bool,
}

impl RememberedOption {
    fn display(&self) -> String {
        let drawn = match self.value.display() {
            Some(value) => format!("{} {value}", quoted(&self.flag)),
            None => quoted(&self.flag),
        };
        if self.required {
            drawn
        } else {
            format!("[{drawn}]")
        }
    }
}

/// One step of a remembered line, in the fields a person read at the prompt.
///
/// The name as well as the file it resolved to, because the name is what they read and a second
/// name for the same binary is a line they have not seen. Equality of both is what says the name
/// still resolves to the same binary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct RememberedStep {
    /// The name the line used.
    pub program: String,
    /// The file that name resolved to, absolute.
    ///
    /// The path, not a rendering of it. [RUN-19] covers a line only while the name still resolves to
    /// the same binary, and two binaries whose names differ only in bytes that are not valid UTF-8
    /// render to one string, so an entry holding a rendering would answer for both. How it is
    /// spelled in the file this record is kept in is [`crate::command::Spelling`].
    ///
    /// [RUN-19]: ../../../docs/specs/tools/run.md
    pub resolved: PathBuf,
    /// The path the step was started by, absolute and with no link in it followed.
    ///
    /// `python3` found through two entries in `$PATH` is one name and one file reached by two links,
    /// and a program can read which of them started it. So this path is held beside the name and
    /// the file.
    pub started_as: PathBuf,
    /// The arguments, in order, each its own value or a number slot.
    pub args: Vec<RememberedArg>,
    /// The options that may follow the arguments, in any order, each at most once. Empty for every
    /// line `r` records, which is then exactly its arguments; only a scope's lines hold any.
    pub options: Vec<RememberedOption>,
    /// `NAME=value` written in front of the program, each name and value its own value.
    ///
    /// Part of the key rather than left out of it: an assignment decides what a program loads
    /// before its own arguments are looked at, so an entry without it would cover the line the
    /// person read with anything at all put in front of it.
    ///
    /// Nothing this crate writes fills it, because a line carrying an assignment is asked about
    /// before this record is reached and [`crate::policy::Policy::may_remember`] refuses the key
    /// for one. It is keyed on anyway, for the entries that were not written here: the record is a
    /// file in the home directory, and one arriving with an assignment left out of it covers
    /// nothing rather than covering too much.
    pub environment: Vec<(String, String)>,
    /// Where this step's streams went.
    ///
    /// Part of the key for the reason the assignments are: sending the errors somewhere else makes
    /// a different line, and an entry made while two streams were merged must not cover the same
    /// program with them apart.
    pub routes: Vec<Route>,
}

impl RememberedStep {
    /// The step as it was approved.
    ///
    /// Destructured rather than read field by field, so that a field added to [`Step`] stops the
    /// build here instead of being left out of the entry. [`Self::matches`] compares the whole
    /// struct, so what this function copies across is exactly what the key is, and a field it
    /// silently skipped would be one an entry covers without having been answered for ([RUN-8]).
    ///
    /// [RUN-8]: ../../../docs/specs/tools/run.md
    pub fn of(step: &Step) -> Self {
        let Step {
            program,
            resolved,
            started_as,
            args,
            // Not part of the key: the entry holds the arguments the person approved, whichever a
            // pattern produced.
            matched: _,
            hardened: _,
            environment,
            // Not part of the key, and not storable: an entry has no field for a value worked out
            // at spawn. `matches` refuses any step that carries one, so an entry recorded from
            // such a step (which the gates refuse before this is reached) covers nothing.
            expansions: _,
            routes,
        } = step;
        Self {
            program: program.clone(),
            resolved: resolved.clone(),
            started_as: started_as.clone(),
            args: args.iter().cloned().map(RememberedArg::Literal).collect(),
            options: Vec::new(),
            environment: environment.clone(),
            routes: routes.clone(),
        }
    }

    /// Whether a step about to run is the one this entry holds.
    ///
    /// Every field [`Self::of`] carried across is part of the question. The arguments are compared
    /// one for one, a literal by equality and a slot by its kind, and whatever follows them is a list
    /// of the held options, each at most once and in any order, with every required one there.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::remembered_step_matches(*self, *step, true),
    ))]
    pub fn matches(&self, step: &Step) -> bool {
        self.matches_while(step, true)
    }

    /// [`Self::matches`] in a context that is `public` or not: an option that takes a name the
    /// planner writes is admitted only while the context is public, since the name goes to the
    /// server (RUN-20).
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::remembered_step_matches(*self, *step, public),
    ))]
    pub fn matches_while(&self, step: &Step, public: bool) -> bool {
        let Step {
            program,
            resolved,
            started_as,
            args,
            // An entry holds no record of which words a pattern produced, as [`Self::of`] says.
            matched: _,
            hardened: _,
            environment,
            expansions,
            routes,
        } = step;
        let Self {
            program: held_program,
            resolved: held_resolved,
            started_as: held_started_as,
            args: held_args,
            options: held_options,
            environment: held_environment,
            routes: held_routes,
        } = self;
        // An entry holds no expansion, so a step with one is a line nobody answered for.
        expansions.is_empty()
            && crate::compare::same_text(held_program, program)
            && crate::compare::same_path_buf(held_resolved, resolved)
            && crate::compare::same_path_buf(held_started_as, started_as)
            && crate::compare::same_environment(held_environment, environment)
            && crate::compare::same_routes(held_routes, routes)
            && held_args.len() <= args.len()
            && every_arg_admits(held_args, &args[..held_args.len()])
            && options_admit(held_options, &args[held_args.len()..], public)
    }

    /// The step as it was drawn at the prompt.
    ///
    /// The same rendering the prompt used, produced by the same code, because a reading back that
    /// spelled a line differently from the screen the person answered on would be describing
    /// something they have to translate before they can recognise it.
    pub fn display(&self) -> String {
        self.as_step().display_args(
            self.args
                .iter()
                .map(RememberedArg::display)
                .chain(self.options.iter().map(RememberedOption::display))
                .collect(),
        )
    }

    fn as_step(&self) -> Step {
        Step {
            program: self.program.clone(),
            resolved: self.resolved.clone(),
            started_as: self.started_as.clone(),
            args: Vec::new(),
            matched: Vec::new(),
            hardened: false,
            environment: self.environment.clone(),
            expansions: Vec::new(),
            routes: self.routes.clone(),
        }
    }
}

/// Whether each held argument admits the argument in the same place, and there are as many.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::args_admit(held@, seen@),
))]
fn every_arg_admits(held: &[RememberedArg], seen: &[String]) -> bool {
    if held.len() != seen.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            held.len() == seen.len(),
            at <= held.len(),
            forall|i: int| 0 <= i < at ==> crate::spec::arg_admits(#[trigger] held@[i], seen@[i]@),
        decreases held.len() - at,
    ))]
    while at < held.len() {
        if !held[at].admits(&seen[at]) {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether `seen` is a list of the held options, each at most once and in any order, with every
/// required one among them.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::options_admit(
            held@,
            Seq::new(held@.len(), |_i: int| false),
            seen@,
            0,
            public,
        ),
))]
fn options_admit(held: &[RememberedOption], seen: &[String], public: bool) -> bool {
    let mut used: Vec<bool> = Vec::new();
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            used@.len() <= held@.len(),
            forall|i: int| 0 <= i < used@.len() ==> !used@[i],
        decreases held.len() - used.len(),
    ))]
    while used.len() < held.len() {
        used.push(false);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(used@ =~= Seq::new(held@.len(), |_i: int| false));
    }
    options_admit_from(held, &mut used, seen, 0, public)
}

/// Whether `seen[from..]` is a list of the held options `used` leaves free, each at most once, with
/// every required one either among them or already `used`.
///
/// Tries each free option whose flag is the argument at `from`, so an order in which the options
/// are written never decides whether a line is covered. `used` is put back as it was found. An
/// option that takes a name is tried only where the context is `public`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        old(used)@.len() == held@.len(),
        from <= seen@.len(),
    ensures
        final(used)@ == old(used)@,
        r == crate::spec::options_admit(held@, old(used)@, seen@, from as int, public),
    decreases seen@.len() - from,
))]
fn options_admit_from(
    held: &[RememberedOption],
    used: &mut Vec<bool>,
    seen: &[String],
    from: usize,
    public: bool,
) -> bool {
    if from >= seen.len() {
        return every_required_used(held, used);
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= held@.len(),
            used@ == old(used)@,
            used@.len() == held@.len(),
            from < seen@.len(),
            forall|k: int| 0 <= k < at ==> !(#[trigger] crate::spec::names_option(
                held@, used@, seen@, from as int, k, public)
                && crate::spec::options_admit(
                    held@,
                    used@.update(k, true),
                    seen@,
                    from as int + crate::spec::option_width(held@, k),
                    public,
                )),
        decreases held.len() - at,
    ))]
    while at < held.len() {
        let takes = held[at].value.takes_value();
        let named = !used[at]
            && crate::compare::same_text(&held[at].flag, &seen[from])
            && (!takes || (from + 1 < seen.len() && held[at].value.admits(&seen[from + 1])))
            && (public || !held[at].value.is_name());
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(named == crate::spec::names_option(
                held@,
                used@,
                seen@,
                from as int,
                at as int,
                public,
            ));
        }
        if named {
            let next = if takes { from + 2 } else { from + 1 };
            used[at] = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(used@ =~= old(used)@.update(at as int, true));
            }
            let rest = options_admit_from(held, used, seen, next, public);
            used[at] = false;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(used@ =~= old(used)@);
            }
            if rest {
                return true;
            }
        }
        at += 1;
    }
    false
}

/// Whether every required option is one `used` marks.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        used@.len() == held@.len(),
    ensures
        r == crate::spec::every_required_used(held@, used@),
))]
fn every_required_used(held: &[RememberedOption], used: &[bool]) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= held@.len(),
            used@.len() == held@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] held@[k]).required ==> used@[k],
        decreases held.len() - at,
    ))]
    while at < held.len() {
        if held[at].required && !used[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether each held step matches the step in the same place, and there are as many.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::steps_match(held@, seen@, public),
))]
fn every_step_matches(held: &[RememberedStep], seen: &[Step], public: bool) -> bool {
    if held.len() != seen.len() {
        return false;
    }
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            held.len() == seen.len(),
            at <= held.len(),
            forall|i: int|
                0 <= i < at ==> crate::spec::remembered_step_matches(
                    #[trigger] held@[i],
                    seen@[i],
                    public,
                ),
        decreases held.len() - at,
    ))]
    while at < held.len() {
        if !held[at].matches_while(&seen[at], public) {
            return false;
        }
        at += 1;
    }
    true
}

/// How the steps of a remembered line are joined.
///
/// The same shape [`Steps`] has. Kept rather than flattened because two lines running the same
/// programs in different arrangements are two lines, and a person answered about one of them.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub enum Shape {
    /// Steps feeding one another, and a single step where the line had no pipe.
    Pipeline(Vec<RememberedStep>),
    /// Two of these joined by `&&`, `||` or `;`.
    Join {
        left: Box<Shape>,
        joiner: Joiner,
        right: Box<Shape>,
    },
    /// `( … )`, which groups and starts nothing of its own.
    Group(Box<Shape>),
}

// Written out rather than derived, for the reason `Steps`' is: a derived `Clone` calls itself
// through `Box<Shape>`, which Verus refuses as a cycle. No contract reads a clone.
impl Clone for Shape {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn clone(&self) -> Self {
        match self {
            Self::Pipeline(steps) => Self::Pipeline(steps.clone()),
            Self::Join {
                left,
                joiner,
                right,
            } => Self::Join {
                left: left.clone(),
                joiner: *joiner,
                right: right.clone(),
            },
            Self::Group(inner) => Self::Group(inner.clone()),
        }
    }
}

impl Shape {
    /// The shape as it was approved.
    pub fn of(steps: &Steps) -> Self {
        match steps {
            Steps::Pipeline(list) => Self::Pipeline(list.iter().map(RememberedStep::of).collect()),
            Steps::Join {
                left,
                joiner,
                right,
            } => Self::Join {
                left: Box::new(Self::of(left)),
                joiner: *joiner,
                right: Box::new(Self::of(right)),
            },
            Steps::Group(inner) => Self::Group(Box::new(Self::of(inner))),
        }
    }

    /// Whether the steps about to run are the ones this shape holds, joined the same way.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::shape_matches(*self, *steps, true),
    ))]
    pub fn matches(&self, steps: &Steps) -> bool {
        self.matches_while(steps, true)
    }

    /// [`Self::matches`] in a context that is `public` or not, as [`RememberedStep::matches_while`]
    /// reads it.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::shape_matches(*self, *steps, public),
        decreases self,
    ))]
    pub fn matches_while(&self, steps: &Steps, public: bool) -> bool {
        match (self, steps) {
            (Self::Pipeline(held), Steps::Pipeline(seen)) => every_step_matches(held, seen, public),
            (
                Self::Join {
                    left: held_left,
                    joiner: held_joiner,
                    right: held_right,
                },
                Steps::Join {
                    left,
                    joiner,
                    right,
                },
            ) => {
                let joined = *held_joiner == *joiner;
                joined
                    && held_left.matches_while(left, public)
                    && held_right.matches_while(right, public)
            }
            (Self::Group(held), Steps::Group(seen)) => held.matches_while(seen, public),
            _ => false,
        }
    }

    /// Every step this shape holds, in the order the line writes them.
    pub fn steps(&self) -> Vec<&RememberedStep> {
        let mut out = Vec::new();
        self.gather(&mut out);
        out
    }

    fn gather<'a>(&'a self, out: &mut Vec<&'a RememberedStep>) {
        match self {
            Self::Pipeline(list) => out.extend(list.iter()),
            Self::Join { left, right, .. } => {
                left.gather(out);
                right.gather(out);
            }
            Self::Group(inner) => inner.gather(out),
        }
    }

    /// The shape as it was drawn at the prompt.
    pub fn display(&self) -> String {
        match self {
            Self::Pipeline(steps) => steps
                .iter()
                .map(RememberedStep::display)
                .collect::<Vec<_>>()
                .join(" | "),
            Self::Join {
                left,
                joiner,
                right,
            } => {
                let joiner = match joiner {
                    Joiner::And => "&&",
                    Joiner::Or => "||",
                    Joiner::Then => ";",
                };
                format!("{} {joiner} {}", left.display(), right.display())
            }
            Self::Group(inner) => format!("( {} )", inner.display()),
        }
    }
}

/// One command line a person asked to be remembered past the session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct RememberedLine {
    /// What runs, and how the parts are joined.
    pub steps: Shape,
}

impl RememberedLine {
    /// The line a plan would be recorded as.
    pub fn of(plan: &Plan) -> Self {
        Self {
            steps: Shape::of(&plan.steps),
        }
    }

    /// Whether a plan about to run is the line this entry holds.
    ///
    /// Every field of every step, and the shape they are joined in. Nothing partial: a line
    /// matching in all but one argument is a different line, and this is the whole of what says so.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::shape_matches(self.steps, plan.steps, true),
    ))]
    pub fn covers(&self, plan: &Plan) -> bool {
        self.steps.matches(&plan.steps)
    }

    /// [`Self::covers`] in a context that is `public` or not.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::shape_matches(self.steps, plan.steps, public),
    ))]
    pub fn covers_while(&self, plan: &Plan, public: bool) -> bool {
        self.steps.matches_while(&plan.steps, public)
    }

    /// The line as it was drawn at the prompt.
    pub fn display(&self) -> String {
        self.steps.display()
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::some_line_covers_while(lines@, *plan, public),
))]
fn some_line_covers(lines: &[RememberedLine], plan: &Plan, public: bool) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= lines.len(),
            forall|i: int| 0 <= i < at ==> !crate::spec::shape_matches(
                #[trigger] lines@[i].steps,
                plan.steps,
                public,
            ),
        decreases lines.len() - at,
    ))]
    while at < lines.len() {
        if lines[at].covers_while(plan, public) {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (exists|i: int|
            0 <= i < entries@.len()
                && crate::spec::shape_matches(#[trigger] entries@[i].line.steps, plan.steps, public)),
))]
fn some_entry_covers(entries: &[Entry], plan: &Plan, public: bool) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= entries.len(),
            forall|i: int| 0 <= i < at ==> !crate::spec::shape_matches(
                #[trigger] entries@[i].line.steps,
                plan.steps,
                public,
            ),
        decreases entries.len() - at,
    ))]
    while at < entries.len() {
        if entries[at].line.covers_while(plan, public) {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (exists|i: int|
            0 <= i < scopes@.len()
                && crate::spec::some_line_covers_while(#[trigger] scopes@[i].scope.lines@, *plan, public)),
))]
fn some_scope_covers(scopes: &[ScopeEntry], plan: &Plan, public: bool) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= scopes.len(),
            forall|i: int| 0 <= i < at ==> !crate::spec::some_line_covers_while(
                #[trigger] scopes@[i].scope.lines@,
                *plan,
                public,
            ),
        decreases scopes.len() - at,
    ))]
    while at < scopes.len() {
        if scopes[at].scope.covers_while(plan, public) {
            return true;
        }
        at += 1;
    }
    false
}

/// One entry, and the session whose answer put it there.
///
/// The session is not part of the key and decides nothing. It is there because the reading back of
/// this record has to say which answers a person is still carrying from an earlier session, and a
/// flat list cannot tell them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct Entry {
    pub line: RememberedLine,
    /// The session the key was pressed in.
    pub answered_in: String,
}

/// A named group of lines a person answered for with one key ([RUN-20]).
///
/// What the table in [`scopes`] made of the line on the screen: each sub-command the table puts in
/// the group, as an ordinary line with its number free. Held as those lines and nothing smaller, so
/// what a later line is covered by is exactly what the record spells out, and a table that grows
/// later does not widen an answer already given.
///
/// [RUN-20]: ../../../docs/specs/tools/run.md
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct Scope {
    pub kind: scopes::Kind,
    /// The repository every line names, as the prompt wrote it. Said where the scope is read back
    /// and decides nothing: what covers a line is the lines.
    pub repository: String,
    pub lines: Vec<RememberedLine>,
}

impl Scope {
    /// Whether a plan about to run is one of the lines this scope holds.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::some_line_covers(self.lines@, *plan),
    ))]
    pub fn covers(&self, plan: &Plan) -> bool {
        self.covers_while(plan, true)
    }

    /// Whether a plan about to run is one of the lines this scope holds, in a context that is
    /// `public` or not. An option that takes a name the planner writes is admitted only while the
    /// context is public, since the name goes to the server (RUN-20).
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::some_line_covers_while(self.lines@, *plan, public),
    ))]
    pub fn covers_while(&self, plan: &Plan, public: bool) -> bool {
        some_line_covers(&self.lines, plan, public)
    }
}

/// One scope, and the session whose answer put it there.
///
/// The session decides nothing, as [`Entry::answered_in`] does not.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct ScopeEntry {
    pub scope: Scope,
    /// The session the key was pressed in.
    pub answered_in: String,
}

/// One file a person agreed, past the session, that a write may create a credential in
/// ([CRED-13]), and the session whose answer put it there.
///
/// The file is where a write lands, absolute, and is the whole key. Nothing about the value is in
/// it: the fingerprint that would name one is salted per process, and a value to compare against
/// is the credential itself.
///
/// [CRED-13]: ../../../docs/specs/credential-protection.md
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct FileEntry {
    pub file: PathBuf,
    /// The session the key was pressed in. Decides nothing, as [`Entry::answered_in`] does not.
    pub answered_in: String,
}

/// Every line remembered for one directory, and every file.
///
/// Read afresh wherever a run prompt would be drawn rather than once at the start, so a line
/// recorded a minute ago in another session is covered by this one. Empty is the ordinary state and
/// means every run asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(
    verus_keep_ghost,
    verus_verify,
    verifier::allow(autoderive_clone_without_spec)
)]
pub struct Remembered {
    entries: Vec<Entry>,
    scopes: Vec<ScopeEntry>,
    files: Vec<FileEntry>,
}

// What a contract may say about the record: its entries and its scopes, read as `spec_label_of` is
// for a labelled value.
#[cfg(verus_keep_ghost)]
verus! {
pub closed spec fn spec_entries(remembered: Remembered) -> Seq<Entry> {
    remembered.entries@
}

pub closed spec fn spec_scopes(remembered: Remembered) -> Seq<ScopeEntry> {
    remembered.scopes@
}
}

impl Remembered {
    /// Nothing is remembered.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an entry, as reading one more line of the record does.
    pub fn record(&mut self, line: RememberedLine, answered_in: impl Into<String>) {
        self.entries.push(Entry {
            line,
            answered_in: answered_in.into(),
        });
    }

    /// Add a scope, as reading one more record of the file does.
    pub fn record_scope(&mut self, scope: Scope, answered_in: impl Into<String>) {
        self.scopes.push(ScopeEntry {
            scope,
            answered_in: answered_in.into(),
        });
    }

    /// Whether some entry is this exact plan, or some scope holds a line that is.
    ///
    /// Answers whether to ask and nothing else. A caller that has not already refused a line
    /// releasing private data, naming a file to write, or running outside the root must not reach
    /// this: those are asked about whatever is recorded, and an entry cannot speak for them.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::remembered_covers(*self, *plan),
    ))]
    pub fn covers(&self, plan: &Plan) -> bool {
        let Self {
            entries,
            scopes,
            // A file a write may create a credential in, which says nothing about a line.
            files: _,
        } = self;
        some_entry_covers(entries, plan, true) || some_scope_covers(scopes, plan, true)
    }

    /// [`Self::covers`] in a context that is `public` or not. An entry `r` recorded holds no option
    /// and answers either way; a scope's line admits an option that takes a name the planner writes
    /// only while the context is public (RUN-20).
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == crate::spec::remembered_covers_while(*self, *plan, public),
    ))]
    pub fn covers_while(&self, plan: &Plan, public: bool) -> bool {
        let Self {
            entries,
            scopes,
            // A file a write may create a credential in, which says nothing about a line.
            files: _,
        } = self;
        some_entry_covers(entries, plan, public) || some_scope_covers(scopes, plan, public)
    }

    /// Every entry, in the order they were recorded. A line a scope holds is not one of them: it
    /// is read back through [`Self::scopes`], as the one item it was answered as.
    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    /// Every scope, in the order they were recorded.
    pub fn scopes(&self) -> impl Iterator<Item = &ScopeEntry> {
        self.scopes.iter()
    }

    /// The answers, which is what the run prompt's record is counted in: one for a line and one for
    /// a scope, however many lines the scope holds.
    pub fn len(&self) -> usize {
        self.entries.len() + self.scopes.len()
    }

    /// Whether no line or scope is remembered. Says nothing of the files.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.scopes.is_empty()
    }

    /// Add a file, as reading one more line of the record does.
    pub fn record_file(&mut self, file: impl Into<PathBuf>, answered_in: impl Into<String>) {
        self.files.push(FileEntry {
            file: file.into(),
            answered_in: answered_in.into(),
        });
    }

    /// Whether some entry is this exact file.
    ///
    /// Equality of the whole path and nothing looser: not a parent directory, not the same name
    /// under another root, and not a rendering of it.
    pub fn covers_file(&self, file: &std::path::Path) -> bool {
        self.files.iter().any(|entry| entry.file == file)
    }

    /// Every file, in the order they were recorded.
    pub fn files(&self) -> impl Iterator<Item = &FileEntry> {
        self.files.iter()
    }
}

impl FromIterator<Entry> for Remembered {
    fn from_iter<I: IntoIterator<Item = Entry>>(entries: I) -> Self {
        Self {
            entries: entries.into_iter().collect(),
            scopes: Vec::new(),
            files: Vec::new(),
        }
    }
}

/// The groups of lines a person may answer for with one key ([RUN-20]).
///
/// Written by hand, one entry at a time, as the options in [CMDLINE-8] are, and never built from
/// anything a run printed. An entry is a program and a list of parts: words that must be equal, a
/// decimal integer, the repository, or a number written between two fixed texts inside one argument
/// (an endpoint of `gh api`). The repository is the one the line on the screen named and stays a
/// literal in each line the scope expands to. Any flag an entry does not name makes the line one the
/// table does not list, and it can only be recorded exact.
///
/// Each entry was checked against `gh` 2.98's own option list: a read entry reads the object its
/// parts select and writes nothing, and a triage entry closes or reopens one, writing no text of its
/// own. No `gh api` entry names `-X`, `-f`, `-F` or `--input`, so each is a `GET`.
///
/// The sentences the prompt puts to the person for a group (`run-remember-scope-*` in the message
/// catalog) say what it holds, so a change to a group changes them too.
///
/// [RUN-20]: ../../../docs/specs/tools/run.md
/// [CMDLINE-8]: ../../../docs/specs/tools/command-line.md
pub mod scopes {
    #[cfg(verus_keep_ghost)]
    use vstd::prelude::*;

    use super::{
        OptionValue, RememberedArg, RememberedLine, RememberedOption, RememberedStep, Scope, Shape,
        is_field_list, is_id, is_name, is_number,
    };
    use crate::command::{Plan, Step, Steps};

    /// A group of the table.
    ///
    /// A name for the words the prompt and the reading back put to it, which live with the
    /// interface that draws them and not here.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(verus_keep_ghost, verus_verify)]
    pub enum Kind {
        /// Viewing and listing pull requests and issues, reading a pull request's diff, checks,
        /// files, reviews and comments, and an issue's comments, on one repository.
        ReadPullRequestsAndIssues,
        /// Listing a repository's workflow runs, releases and labels.
        ReadRunsAndReleases,
        /// Closing and reopening pull requests and issues.
        TriagePullRequestsAndIssues,
    }

    /// One part of an entry.
    #[derive(Clone, Copy)]
    enum Part {
        /// This word and no other.
        Word(&'static str),
        /// A decimal integer, as a slot admits one.
        Number,
        /// The number of a workflow run, which can be larger than a slot for a pull request admits.
        Id,
        /// `repos/`, the repository, `/`, then `before`, a decimal integer and `after`, as one
        /// argument.
        Endpoint {
            before: &'static str,
            after: &'static str,
        },
        /// `before`, then `https://github.com/`, the repository, `/pull/`, a decimal integer, then
        /// nothing, as one argument: a pull request's address, as the value of a GraphQL variable.
        PullRequestUrl { before: &'static str },
    }

    /// What an option of an entry admits after its flag.
    #[derive(Clone, Copy)]
    enum Takes {
        /// Nothing: the flag is the whole option.
        Flag,
        /// The repository the scope is bound to, as `OWNER/REPO`.
        Repository,
        /// A number as a slot admits one.
        Number,
        /// The number of a workflow run or a job.
        Id,
        /// A list of `gh --json` field names.
        Fields,
        /// One of these texts.
        OneOf(&'static [&'static str]),
        /// A name the planner writes: a label, a branch or a login.
        Name,
    }

    /// An option of an entry: its flag as `gh` spells it in full, what follows it, and whether a line
    /// must carry it.
    #[derive(Clone, Copy)]
    struct Opt {
        flag: &'static str,
        takes: Takes,
        required: bool,
    }

    /// One line of a group: the arguments it starts with, in order, and the options that may follow
    /// them in any order, each at most once.
    struct Member {
        kind: Kind,
        program: &'static str,
        parts: &'static [Part],
        options: &'static [Opt],
    }

    use Kind::TriagePullRequestsAndIssues as Triage;
    use Kind::{ReadPullRequestsAndIssues as Read, ReadRunsAndReleases as Runs};
    use Part::{Endpoint, Id, Number, PullRequestUrl, Word};

    const fn opt(flag: &'static str, takes: Takes) -> Opt {
        Opt {
            flag,
            takes,
            required: false,
        }
    }

    /// `--repo OWNER/REPO`, which every entry but a `gh api` one carries. `-R` and `--repo=` are
    /// other spellings and are in no scope.
    const REPO: Opt = Opt {
        flag: "--repo",
        takes: Takes::Repository,
        required: true,
    };
    const JSON: Opt = opt("--json", Takes::Fields);
    const LIMIT: Opt = opt("--limit", Takes::Number);
    const COMMENTS: Opt = opt("--comments", Takes::Flag);
    const PR_STATE: Opt = opt(
        "--state",
        Takes::OneOf(&["open", "closed", "merged", "all"]),
    );
    const ISSUE_STATE: Opt = opt("--state", Takes::OneOf(&["open", "closed", "all"]));
    // A name goes to the server inside a query `gh` quotes, or as one parameter of a request, on the
    // repository. A line giving one is covered only while the planner's context is public (RUN-20).
    const LABEL: Opt = opt("--label", Takes::Name);
    const AUTHOR: Opt = opt("--author", Takes::Name);
    const BRANCH: Opt = opt("--branch", Takes::Name);
    /// The statuses `gh run list --status` takes, as `gh` 2.98 lists them.
    const RUN_STATUS: Opt = opt(
        "--status",
        Takes::OneOf(&[
            "queued",
            "completed",
            "in_progress",
            "requested",
            "waiting",
            "pending",
            "action_required",
            "cancelled",
            "failure",
            "neutral",
            "skipped",
            "stale",
            "startup_failure",
            "success",
            "timed_out",
        ]),
    );

    const fn gh(kind: Kind, parts: &'static [Part], options: &'static [Opt]) -> Member {
        Member {
            kind,
            program: "gh",
            parts,
            options,
        }
    }

    /// The one GraphQL query in the table: the review threads of a pull request, each with whether
    /// it is resolved or outdated, its file and line, and its comments' ids, authors and text. It
    /// names no mutation and no subscription, and its one variable is the pull request's address.
    pub const REVIEW_THREADS: &str = "query=query($url:URI!){resource(url:$url){... on PullRequest{\
        reviewThreads(first:100){nodes{id isResolved isOutdated path line comments(first:100){\
        nodes{databaseId author{login} body}}}}}}}";

    const TABLE: &[Member] = &[
        // The four lines the group first held, first and in their order, so a record an earlier
        // build wrote reads back as the start of this group.
        gh(
            Read,
            &[Word("pr"), Word("view"), Number],
            &[REPO, JSON, COMMENTS],
        ),
        gh(Read, &[Word("pr"), Word("diff"), Number], &[REPO]),
        gh(Read, &[Word("pr"), Word("checks"), Number], &[REPO, JSON]),
        gh(
            Read,
            &[Word("issue"), Word("view"), Number],
            &[REPO, JSON, COMMENTS],
        ),
        gh(
            Read,
            &[Word("pr"), Word("list")],
            &[REPO, JSON, LIMIT, PR_STATE, LABEL, AUTHOR],
        ),
        gh(
            Read,
            &[Word("issue"), Word("list")],
            &[REPO, JSON, LIMIT, ISSUE_STATE, LABEL, AUTHOR],
        ),
        gh(Read, &[Word("pr"), Word("status")], &[REPO, JSON]),
        gh(
            Read,
            &[
                Word("api"),
                Endpoint {
                    before: "pulls/",
                    after: "",
                },
            ],
            &[],
        ),
        gh(
            Read,
            &[
                Word("api"),
                Endpoint {
                    before: "pulls/",
                    after: "/files",
                },
            ],
            &[],
        ),
        gh(
            Read,
            &[
                Word("api"),
                Endpoint {
                    before: "pulls/",
                    after: "/comments",
                },
            ],
            &[],
        ),
        gh(
            Read,
            &[
                Word("api"),
                Endpoint {
                    before: "pulls/",
                    after: "/reviews",
                },
            ],
            &[],
        ),
        gh(
            Read,
            &[
                Word("api"),
                Endpoint {
                    before: "issues/",
                    after: "",
                },
            ],
            &[],
        ),
        gh(
            Read,
            &[
                Word("api"),
                Endpoint {
                    before: "issues/",
                    after: "/comments",
                },
            ],
            &[],
        ),
        // `-f` sends each as a string, so neither is read as a file or a number, and the query names
        // no mutation. `-f` makes the request a `POST`, which is how GitHub reads any query. The
        // query is the first `-f` and the address the second, in that order, as the table writes
        // them; an option list would let a second `-f` stand in for either.
        gh(
            Read,
            &[
                Word("api"),
                Word("graphql"),
                Word("-f"),
                Word(REVIEW_THREADS),
                Word("-f"),
                PullRequestUrl { before: "url=" },
            ],
            &[],
        ),
        gh(
            Runs,
            &[Word("run"), Word("list")],
            &[REPO, JSON, LIMIT, BRANCH, RUN_STATUS],
        ),
        gh(Runs, &[Word("release"), Word("list")], &[REPO, JSON, LIMIT]),
        gh(Runs, &[Word("label"), Word("list")], &[REPO, JSON, LIMIT]),
        gh(
            Runs,
            &[Word("run"), Word("view"), Id],
            &[
                REPO,
                JSON,
                opt("--log-failed", Takes::Flag),
                opt("--job", Takes::Id),
            ],
        ),
        gh(Triage, &[Word("pr"), Word("close"), Number], &[REPO]),
        gh(Triage, &[Word("pr"), Word("reopen"), Number], &[REPO]),
        gh(Triage, &[Word("issue"), Word("close"), Number], &[REPO]),
        gh(Triage, &[Word("issue"), Word("reopen"), Number], &[REPO]),
    ];
    /// The argument `part` stands for on `repository`.
    fn arg_of(part: Part, repository: &str) -> RememberedArg {
        match part {
            Word(word) => RememberedArg::Literal(word.to_string()),
            Number => RememberedArg::Number,
            Id => RememberedArg::Id,
            Endpoint { before, after } => RememberedArg::NumberBetween {
                before: format!("repos/{repository}/{before}"),
                after: after.to_string(),
            },
            PullRequestUrl { before } => RememberedArg::NumberBetween {
                before: format!("{before}https://github.com/{repository}/pull/"),
                after: String::new(),
            },
        }
    }

    /// The option `opt` stands for on `repository`.
    fn option_of(opt: Opt, repository: &str) -> RememberedOption {
        RememberedOption {
            flag: opt.flag.to_string(),
            value: match opt.takes {
                Takes::Flag => OptionValue::Flag,
                Takes::Repository => OptionValue::Literal(repository.to_string()),
                Takes::Number => OptionValue::Number,
                Takes::Id => OptionValue::Id,
                Takes::Fields => OptionValue::Fields,
                Takes::OneOf(texts) => {
                    OptionValue::OneOf(texts.iter().map(|text| text.to_string()).collect())
                }
                Takes::Name => OptionValue::Name,
            },
            required: opt.required,
        }
    }

    /// The repository an argument names for `part`, where it fits the part, as `Some(None)` for a
    /// part that names none, and `None` where it does not fit.
    fn fits(part: Part, arg: &str) -> Option<Option<String>> {
        match part {
            Word(word) => (arg == word).then_some(None),
            Number => is_number(arg).then_some(None),
            Id => is_id(arg).then_some(None),
            Endpoint { before, after } => {
                let rest = arg.strip_prefix("repos/")?;
                let (owner, rest) = rest.split_once('/')?;
                let (name, rest) = rest.split_once('/')?;
                let repository = format!("{owner}/{name}");
                let number = rest.strip_prefix(before)?.strip_suffix(after)?;
                (is_repository(&repository) && is_number(number)).then_some(Some(repository))
            }
            PullRequestUrl { before } => {
                let rest = arg
                    .strip_prefix(before)?
                    .strip_prefix("https://github.com/")?;
                let (owner, rest) = rest.split_once('/')?;
                let (name, rest) = rest.split_once('/')?;
                let repository = format!("{owner}/{name}");
                let number = rest.strip_prefix("pull/")?;
                (is_repository(&repository) && is_number(number)).then_some(Some(repository))
            }
        }
    }

    /// The repository an option names, where the arguments at `at` are `opt`'s flag and a value
    /// it admits, with the number of arguments it takes.
    fn option_fits(opt: Opt, args: &[String], at: usize) -> Option<(Option<String>, usize)> {
        if args.get(at)? != opt.flag {
            return None;
        }
        let value = || args.get(at + 1).map(String::as_str);
        match opt.takes {
            Takes::Flag => Some((None, 1)),
            Takes::Repository => {
                let named = value()?;
                is_repository(named).then(|| (Some(named.to_string()), 2))
            }
            Takes::Number => is_number(value()?).then_some((None, 2)),
            Takes::Id => is_id(value()?).then_some((None, 2)),
            Takes::Fields => is_field_list(value()?).then_some((None, 2)),
            Takes::OneOf(texts) => texts.contains(&value()?).then_some((None, 2)),
            Takes::Name => is_name(value()?).then_some((None, 2)),
        }
    }

    /// The repository a line's arguments name where they are `member`'s parts, in order, then its
    /// options in any order, each at most once, with every required one among them.
    ///
    /// Every part and option names the same repository where it names one, and a member names it
    /// at least once.
    fn member_fits(member: &Member, args: &[String]) -> Option<String> {
        if member.parts.len() > args.len() {
            return None;
        }
        let mut named: Option<String> = None;
        let mut agree = |repository: Option<String>| match (repository, &named) {
            (Some(repository), Some(earlier)) if *earlier != repository => false,
            (Some(repository), _) => {
                named = Some(repository);
                true
            }
            (None, _) => true,
        };
        for (part, arg) in member.parts.iter().zip(args) {
            if !agree(fits(*part, arg)?) {
                return None;
            }
        }
        let mut used = vec![false; member.options.len()];
        let mut at = member.parts.len();
        while at < args.len() {
            let (index, (repository, width)) =
                member.options.iter().enumerate().find_map(|(index, opt)| {
                    (!used[index])
                        .then(|| option_fits(*opt, args, at))
                        .flatten()
                        .map(|fit| (index, fit))
                })?;
            if !agree(repository) {
                return None;
            }
            used[index] = true;
            at += width;
        }
        let every_required = member
            .options
            .iter()
            .zip(&used)
            .all(|(opt, used)| !opt.required || *used);
        every_required.then_some(())?;
        named
    }

    /// The scope a plan is in, with every line it expands to, where the plan is a line the table
    /// lists.
    ///
    /// `None` for a plan that is not one lone step, for a step that has an assignment or a route,
    /// and for one whose arguments are not exactly the parts of a member of the table. The binary
    /// every expanded line names is the one the line on the screen resolved to: the person read
    /// `gh`, and the group is the other lines of that `gh`.
    pub fn offered_for(plan: &Plan) -> Option<Scope> {
        let Steps::Pipeline(list) = &plan.steps else {
            return None;
        };
        let [step] = list.as_slice() else {
            return None;
        };
        let Step {
            program,
            resolved,
            started_as,
            args,
            matched: _,
            hardened: _,
            environment,
            expansions,
            routes,
        } = step;
        if !environment.is_empty() || !expansions.is_empty() || !routes.is_empty() {
            return None;
        }
        let (listed, repository) = TABLE.iter().find_map(|member| {
            (member.program == program)
                .then(|| member_fits(member, args))
                .flatten()
                .map(|repository| (member.kind, repository))
        })?;
        let lines = TABLE
            .iter()
            .filter(|member| member.kind == listed && member.program == program)
            .map(|member| RememberedLine {
                steps: Shape::Pipeline(vec![RememberedStep {
                    program: program.clone(),
                    resolved: resolved.clone(),
                    started_as: started_as.clone(),
                    args: member
                        .parts
                        .iter()
                        .map(|part| arg_of(*part, &repository))
                        .collect(),
                    options: member
                        .options
                        .iter()
                        .map(|opt| option_of(*opt, &repository))
                        .collect(),
                    environment: Vec::new(),
                    routes: Vec::new(),
                }]),
            })
            .collect();
        Some(Scope {
            kind: listed,
            repository,
            lines,
        })
    }

    /// Whether a scope read back from the record is what its name says: at least one line, and every
    /// line a member the table puts in its group, with its slots free, on its repository and nothing
    /// else.
    ///
    /// The lines are what covers, and the name and the repository are what the reading back says
    /// about them, so an entry whose lines are something else is read back as a grant it is not.
    /// It covers nothing instead. A group holding fewer members than the table lists now is whole:
    /// it is what the person answered for when a build with the smaller table asked.
    pub fn holds_only_its_group(scope: &Scope) -> bool {
        is_repository(&scope.repository)
            && !scope.lines.is_empty()
            && scope.lines.iter().all(|line| {
                let Shape::Pipeline(steps) = &line.steps else {
                    return false;
                };
                let [step] = steps.as_slice() else {
                    return false;
                };
                let RememberedStep {
                    program,
                    resolved: _,
                    started_as: _,
                    args,
                    options,
                    environment,
                    routes,
                } = step;
                environment.is_empty()
                    && routes.is_empty()
                    && TABLE.iter().any(|member| {
                        member.kind == scope.kind
                            && member.program == program
                            && (is_member_on(member, &scope.repository, args, options)
                                || is_earlier_member_on(member, &scope.repository, args, options))
                    })
            })
    }

    /// Whether `args` and `options` are what `member` stands for on `repository`.
    fn is_member_on(
        member: &Member,
        repository: &str,
        args: &[RememberedArg],
        options: &[RememberedOption],
    ) -> bool {
        member.parts.len() == args.len()
            && member.options.len() == options.len()
            && member
                .parts
                .iter()
                .zip(args)
                .all(|(part, arg)| arg_of(*part, repository) == *arg)
            && member
                .options
                .iter()
                .zip(options)
                .all(|(opt, option)| option_of(*opt, repository) == *option)
    }

    /// Whether `args` and `options` are what a build that knew no options recorded for `member` on
    /// `repository`: its parts, then `--repo` and the repository as two arguments, and no option.
    /// Such a line covers only what it covered when it was answered for, so it is read as it was.
    fn is_earlier_member_on(
        member: &Member,
        repository: &str,
        args: &[RememberedArg],
        options: &[RememberedOption],
    ) -> bool {
        let carries_repo = member.options.iter().any(|opt| opt.flag == REPO.flag);
        let earlier = member
            .parts
            .iter()
            .map(|part| arg_of(*part, repository))
            .chain(carries_repo.then(|| RememberedArg::Literal(REPO.flag.to_string())))
            .chain(carries_repo.then(|| RememberedArg::Literal(repository.to_string())));
        options.is_empty() && args.iter().cloned().eq(earlier)
    }

    /// `OWNER/REPO` and no other spelling: no host, no leading dash or dot, nothing a shell or a flag
    /// parser reads as more than a name.
    fn is_repository(text: &str) -> bool {
        let Some((owner, name)) = text.split_once('/') else {
            return false;
        };
        let part = |part: &str| {
            !part.is_empty()
                && !part.starts_with(['-', '.'])
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        part(owner) && part(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn step(program: &str, args: &[&str]) -> Step {
        Step {
            program: program.to_string(),
            resolved: PathBuf::from(format!("/usr/bin/{program}")),
            started_as: PathBuf::from(format!("/usr/bin/{program}")),
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            matched: Vec::new(),
            hardened: false,
            environment: Vec::new(),
            expansions: Vec::new(),
            routes: Vec::new(),
        }
    }

    fn plan_of(steps: Steps) -> Plan {
        Plan {
            line: String::new(),
            directory: PathBuf::from("/work"),
            steps,
            writes: Vec::new(),
            reads: Vec::new(),
            stdin: None,
        }
    }

    fn one(program: &str, args: &[&str]) -> Plan {
        plan_of(Steps::Pipeline(vec![step(program, args)]))
    }

    fn remembering(plan: &Plan) -> Remembered {
        let mut record = Remembered::new();
        record.record(RememberedLine::of(plan), "session-1");
        record
    }

    /// RUN-19: the state every directory starts in, and the one a record that cannot be read
    /// degrades to. Nothing is covered, so every run asks.
    #[test]
    fn an_empty_record_covers_nothing() {
        let record = Remembered::new();
        assert!(record.is_empty());
        assert!(!record.covers(&one("make", &["check"])));
    }

    /// RUN-19: the whole point. The same line in a later session runs without a prompt.
    #[test]
    fn the_line_that_was_recorded_is_covered() {
        let line = one("make", &["check"]);
        assert!(remembering(&line).covers(&line));
    }

    /// RUN-19: the arguments are each their own field, and nothing in an entry means "any text".
    /// `make check` says nothing about `make install`, and nothing about `make check -j4`.
    #[test]
    fn no_entry_reaches_a_second_argument_list() {
        let record = remembering(&one("make", &["check"]));
        for other in [
            one("make", &["install"]),
            one("make", &["check", "-j4"]),
            one("make", &[]),
            one("make", &["Check"]),
        ] {
            assert!(
                !record.covers(&other),
                "an entry for `make check` covered {}",
                other.display()
            );
        }
    }

    /// RUN-19: the name is recorded as well as the binary, because a name is what the person read
    /// and a second name for the same binary is a line they have not seen.
    #[test]
    fn a_second_name_for_the_same_binary_is_not_the_line_that_was_read() {
        let record = remembering(&one("make", &["check"]));
        let renamed = plan_of(Steps::Pipeline(vec![Step {
            program: "gmake".to_string(),
            resolved: PathBuf::from("/usr/bin/make"),
            started_as: PathBuf::from("/usr/bin/gmake"),
            args: vec!["check".to_string()],
            matched: Vec::new(),
            hardened: false,
            environment: Vec::new(),
            expansions: Vec::new(),
            routes: Vec::new(),
        }]));
        assert!(!record.covers(&renamed));
    }

    /// RUN-19: `$PATH` decides what a name means, so an answer must not follow a name onto a
    /// different binary. The same rule RUN-8 makes of a vouch, and it matters more here because
    /// the answer outlives the session.
    #[test]
    fn an_answer_does_not_follow_a_name_onto_a_different_binary() {
        let record = remembering(&one("make", &["check"]));
        let elsewhere = plan_of(Steps::Pipeline(vec![Step {
            program: "make".to_string(),
            resolved: PathBuf::from("/tmp/make"),
            started_as: PathBuf::from("/tmp/make"),
            args: vec!["check".to_string()],
            matched: Vec::new(),
            hardened: false,
            environment: Vec::new(),
            expansions: Vec::new(),
            routes: Vec::new(),
        }]));
        assert!(!record.covers(&elsewhere));
    }

    /// RUN-19: nor onto another path that starts the same binary, under the same name.
    #[test]
    fn an_answer_does_not_follow_a_binary_onto_another_path_it_is_started_by() {
        let record = remembering(&one("make", &["check"]));
        let through_a_link = plan_of(Steps::Pipeline(vec![Step {
            started_as: PathBuf::from("/opt/tools/make"),
            ..step("make", &["check"])
        }]));
        assert!(!record.covers(&through_a_link));
    }

    /// RUN-19: onto the binary's own bytes. `to_string_lossy` maps every byte that is not valid
    /// UTF-8 onto one replacement character, so an entry holding a rendering answered for every
    /// binary whose name renders that way, and this answer outlives the session that gave it.
    #[cfg(unix)]
    #[test]
    fn an_answer_does_not_follow_a_rendering_onto_a_different_binary() {
        let resolving_to = |last: u8| {
            use std::os::unix::ffi::OsStrExt;
            let mut bytes = b"/work/make-".to_vec();
            bytes.push(last);
            plan_of(Steps::Pipeline(vec![Step {
                resolved: PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)),
                ..step("make", &["check"])
            }]))
        };
        let record = remembering(&resolving_to(0xff));
        assert!(
            record.covers(&resolving_to(0xff)),
            "the line that was recorded was not covered"
        );
        assert!(
            !record.covers(&resolving_to(0xfe)),
            "an answer about one binary covered another that renders the same way"
        );
    }

    /// RUN-19: an assignment decides what a program loads before its own arguments are looked at,
    /// so it is part of the key. Without it the entry would cover the line the person read with
    /// anything at all put in front of it.
    #[test]
    fn an_environment_assignment_makes_a_different_line() {
        let record = remembering(&one("make", &["check"]));
        let assigned = plan_of(Steps::Pipeline(vec![Step {
            environment: vec![("LD_PRELOAD".to_string(), "/tmp/x.so".to_string())],
            ..step("make", &["check"])
        }]));
        assert!(!record.covers(&assigned));

        let record = remembering(&assigned);
        assert!(record.covers(&assigned), "the assignment was not recorded");
        assert!(
            !record.covers(&one("make", &["check"])),
            "an entry made with an assignment covered the line without it"
        );
    }

    /// A step as `step` builds it with `NAME=$VAR` written in front, the shape bypass mode compiles
    /// `TOKEN=$SECRET prog` to.
    fn expanding(program: &str, args: &[&str]) -> Step {
        Step {
            expansions: vec![crate::command::Expansion {
                name: "TOKEN".to_string(),
                parts: vec![crate::command::ValuePart::Variable("SECRET".to_string())],
            }],
            ..step(program, args)
        }
    }

    /// CMDLINE-17: an entry holds no expansion, and what one works out is a value nobody was shown,
    /// so a step carrying one is not the step that was recorded, and an entry made from one (which
    /// the gates refuse before this is reached) does not match it either.
    #[test]
    fn a_step_carrying_an_expansion_is_not_covered_by_an_entry() {
        let held = RememberedStep::of(&step("make", &["check"]));
        assert!(
            held.matches(&step("make", &["check"])),
            "the entry did not match the step it was recorded from"
        );
        assert!(
            !held.matches(&expanding("make", &["check"])),
            "an entry for `make check` matched the same step with an expansion in front"
        );

        let from_expanding = RememberedStep::of(&expanding("make", &["check"]));
        assert!(
            !from_expanding.matches(&expanding("make", &["check"])),
            "an entry made from a step with an expansion matched it"
        );
    }

    /// CMDLINE-17: the same through a whole line, so a recorded line and a scope cover the plain
    /// line and neither covers it with an expansion in front of any stage.
    #[test]
    fn a_line_carrying_an_expansion_is_covered_by_no_entry_and_no_scope() {
        let plain = plan_of(Steps::Pipeline(vec![
            step("git", &["log"]),
            step("head", &["-20"]),
        ]));
        let expanding_second = plan_of(Steps::Pipeline(vec![
            step("git", &["log"]),
            expanding("head", &["-20"]),
        ]));
        let record = remembering(&plain);
        assert!(record.covers(&plain), "the recorded line was not covered");
        assert!(
            !record.covers(&expanding_second),
            "an expansion in front of one stage of a recorded line was covered"
        );

        let scoped = scope(&view("1081"));
        let with_expansion = |number: &str| {
            plan_of(Steps::Pipeline(vec![expanding(
                "gh",
                &["pr", "view", number, "--repo", "brave/bravebot"],
            )]))
        };
        assert!(scoped.covers(&view("1082")), "the control was not covered");
        assert!(
            !scoped.covers(&with_expansion("1082")),
            "a scope covered a line carrying an expansion"
        );
    }

    /// CMDLINE-17: a line carrying an expansion is offered no scope, so the key that would record
    /// a group of lines is not drawn for it, however much it looks like a listed line.
    #[test]
    fn a_line_carrying_an_expansion_is_offered_no_scope() {
        assert!(
            scopes::offered_for(&view("1081")).is_some(),
            "the control line is in no scope"
        );
        let expanding_view = plan_of(Steps::Pipeline(vec![expanding(
            "gh",
            &["pr", "view", "1081", "--repo", "brave/bravebot"],
        )]));
        assert!(
            scopes::offered_for(&expanding_view).is_none(),
            "a line carrying an expansion was offered a scope"
        );
    }

    /// RUN-19: where the output went is part of the key, for the reason RUN-6 gives about a
    /// redirection being in neither the program nor the arguments.
    #[test]
    fn sending_the_streams_somewhere_else_makes_a_different_line() {
        let record = remembering(&one("make", &["check"]));
        let merged = plan_of(Steps::Pipeline(vec![Step {
            routes: vec![Route::StderrToStdout],
            ..step("make", &["check"])
        }]));
        assert!(!record.covers(&merged));

        let record = remembering(&merged);
        assert!(
            !record.covers(&one("make", &["check"])),
            "an entry made with the streams merged covered the same program with them apart"
        );
    }

    /// RUN-19, RUN-6: a line that discards its output is its own record. `r` at
    /// `make check > /dev/null` leaves the bare `make check` asked about, and a record made at the
    /// bare line does not cover the discarding one. Rejects a record keyed on the program and
    /// arguments alone, which is the shape the vouch key had before it held routes.
    #[test]
    fn discarding_the_output_makes_a_different_line() {
        let discarding = plan_of(Steps::Pipeline(vec![Step {
            routes: vec![Route::Stdout {
                path: "/dev/null".into(),
                append: false,
            }],
            ..step("make", &["check"])
        }]));
        let record = remembering(&discarding);
        assert!(
            record.covers(&discarding),
            "the control line is not covered"
        );
        assert!(
            !record.covers(&one("make", &["check"])),
            "a record made at a line that discarded its output covered the bare line"
        );

        let record = remembering(&one("make", &["check"]));
        assert!(
            !record.covers(&discarding),
            "a record made at the bare line covered the line that discards its output"
        );
    }

    /// RUN-19: a pipeline records every stage and is covered only where every stage is, the same
    /// requirement RUN-8 makes of a vouch.
    #[test]
    fn a_pipeline_is_covered_only_where_every_stage_is() {
        let line = plan_of(Steps::Pipeline(vec![
            step("git", &["log"]),
            step("head", &["-20"]),
        ]));
        let record = remembering(&line);
        assert!(record.covers(&line));
        for other in [
            plan_of(Steps::Pipeline(vec![step("git", &["log"])])),
            plan_of(Steps::Pipeline(vec![
                step("git", &["log"]),
                step("head", &["-40"]),
            ])),
            plan_of(Steps::Pipeline(vec![
                step("head", &["-20"]),
                step("git", &["log"]),
            ])),
        ] {
            assert!(!record.covers(&other), "{} was covered", other.display());
        }
    }

    /// RUN-19: two lines running the same programs in different arrangements are two lines, so the
    /// joins are recorded and compared rather than flattened away.
    #[test]
    fn how_the_steps_are_joined_is_part_of_the_line() {
        let joined = |joiner| {
            plan_of(Steps::Join {
                left: Box::new(Steps::Pipeline(vec![step("make", &["build"])])),
                joiner,
                right: Box::new(Steps::Pipeline(vec![step("make", &["check"])])),
            })
        };
        let record = remembering(&joined(Joiner::And));
        assert!(record.covers(&joined(Joiner::And)));
        assert!(!record.covers(&joined(Joiner::Or)));
        assert!(!record.covers(&joined(Joiner::Then)));
        assert!(!record.covers(&plan_of(Steps::Pipeline(vec![
            step("make", &["build"]),
            step("make", &["check"]),
        ]))));
    }

    /// RUN-19: the reading back has to say which answers came from an earlier session, so the
    /// entries carry the session the key was pressed in.
    #[test]
    fn an_entry_says_which_session_answered_it() {
        let mut record = Remembered::new();
        record.record(RememberedLine::of(&one("make", &["check"])), "yesterday");
        record.record(RememberedLine::of(&one("cargo", &["test"])), "today");
        let sessions: Vec<&str> = record
            .iter()
            .map(|entry| entry.answered_in.as_str())
            .collect();
        assert_eq!(sessions, ["yesterday", "today"]);
    }

    /// CRED-13: a file entry covers that file and nothing near it, and the two lists never answer
    /// for each other.
    #[test]
    fn a_file_entry_covers_that_file_only() {
        let mut record = Remembered::new();
        record.record_file("/work/config/master.key", "today");
        assert!(record.covers_file(std::path::Path::new("/work/config/master.key")));
        for other in [
            "/work/config",
            "/work/config/master.key.bak",
            "/other/config/master.key",
            "config/master.key",
        ] {
            assert!(
                !record.covers_file(std::path::Path::new(other)),
                "{other} was covered"
            );
        }
        assert!(record.is_empty(), "a file entry was counted as a line");
        assert!(!record.covers(&one("cat", &["/work/config/master.key"])));

        let lines = remembering(&one("make", &["check"]));
        assert!(!lines.covers_file(std::path::Path::new("/usr/bin/make")));
    }

    fn gh(args: &[&str]) -> Plan {
        one("gh", args)
    }

    fn view(number: &str) -> Plan {
        gh(&["pr", "view", number, "--repo", "brave/bravebot"])
    }

    /// The four lines the table lists, with `number` in the slot, on `repository`.
    fn listed(number: &str, repository: &str) -> [Plan; 4] {
        [
            gh(&["pr", "view", number, "--repo", repository]),
            gh(&["pr", "diff", number, "--repo", repository]),
            gh(&["pr", "checks", number, "--repo", repository]),
            gh(&["issue", "view", number, "--repo", repository]),
        ]
    }

    fn scope(plan: &Plan) -> Remembered {
        let mut record = Remembered::new();
        record.record_scope(
            scopes::offered_for(plan).expect("the table lists this line"),
            "session-1",
        );
        record
    }

    /// RUN-20: the exception. A scope recorded from one line covers each sub-command of its group on
    /// the same repository with any number, which is more than the sub-command that was on the
    /// screen.
    #[test]
    fn a_scope_covers_every_sub_command_of_its_group_with_any_number() {
        let record = scope(&view("1081"));
        for number in ["1081", "1082", "7"] {
            for plan in listed(number, "brave/bravebot") {
                assert!(record.covers(&plan), "{} was asked about", plan.line);
            }
        }
    }

    /// RUN-20: the same group whichever of its sub-commands was on the screen, so the answer does
    /// not depend on which one the model happened to ask for first.
    #[test]
    fn the_scope_is_the_same_whichever_sub_command_was_asked_about() {
        let from_view = scopes::offered_for(&view("1081")).expect("listed");
        assert_eq!(from_view.lines.len(), 14);
        for plan in listed("1", "brave/bravebot") {
            assert_eq!(scopes::offered_for(&plan).as_ref(), Some(&from_view));
        }
    }

    /// RUN-20: the number and the listed options are the only things free. Another repository, a
    /// sub-command that writes, a sub-command in another group, another program, an option the entry
    /// does not list, a second repository, a number moved past an option and a missing repository
    /// are each a line the person has not answered.
    #[test]
    fn a_scope_frees_the_number_and_nothing_else() {
        let record = scope(&view("1081"));
        for other in [
            gh(&["pr", "view", "1082", "--repo", "other/repo"]),
            gh(&["issue", "view", "1082", "--repo", "other/repo"]),
            gh(&["pr", "merge", "1082", "--repo", "brave/bravebot"]),
            // In another group, which a record of this one does not cover.
            gh(&["pr", "close", "1082", "--repo", "brave/bravebot"]),
            gh(&["issue", "close", "1082", "--repo", "brave/bravebot"]),
            gh(&["run", "list", "--repo", "brave/bravebot"]),
            gh(&["pr", "comment", "1082", "--repo", "brave/bravebot"]),
            gh(&["pr", "list", "--repo", "other/repo"]),
            gh(&["api", "repos/other/repo/pulls/1082/comments"]),
            gh(&[
                "api",
                "repos/brave/bravebot/pulls/1082/comments",
                "-f",
                "body=hi",
            ]),
            gh(&["pr", "view", "1082", "--repo", "brave/bravebot", "--web"]),
            gh(&["pr", "view", "1082", "--web", "--repo", "brave/bravebot"]),
            gh(&["pr", "view", "--repo", "brave/bravebot", "1082"]),
            gh(&["pr", "view", "1082"]),
            gh(&["pr", "view", "--repo", "brave/bravebot"]),
            gh(&["pr", "view", "1082", "1083", "--repo", "brave/bravebot"]),
            gh(&[
                "pr",
                "view",
                "1082",
                "--repo",
                "brave/bravebot",
                "--json",
                "body",
                "--jq",
                ".body",
            ]),
            gh(&[
                "pr",
                "view",
                "1082",
                "--repo",
                "brave/bravebot",
                "--repo",
                "brave/bravebot",
            ]),
            gh(&[
                "pr",
                "view",
                "1082",
                "--repo",
                "brave/bravebot",
                "--comments",
                "--comments",
            ]),
            gh(&[
                "pr",
                "view",
                "1082",
                "--repo",
                "brave/bravebot",
                "--template",
                "{{.body}}",
            ]),
            gh(&[
                "pr",
                "diff",
                "1082",
                "--repo",
                "brave/bravebot",
                "--json",
                "body",
            ]),
            one("hub", &["pr", "view", "1082", "--repo", "brave/bravebot"]),
        ] {
            assert!(!record.covers(&other), "{} was covered", other.line);
        }
    }

    /// RUN-20: what fills the slot is a decimal integer, in every sub-command of the group. Text, a
    /// signed number, a number with something after it, an empty argument and a number too large for
    /// either are asked about.
    #[test]
    fn the_slot_admits_a_decimal_integer_and_no_other_argument() {
        let record = scope(&view("1081"));
        for other in [
            "abc",
            "",
            "-1",
            "+1",
            "1e3",
            "0x10",
            "12 ",
            " 12",
            "1,2",
            "1.5",
            "１２",
            "99999999999999999999",
            "feature/branch",
            "https://github.com/brave/bravebot/pull/1",
        ] {
            for plan in listed(other, "brave/bravebot") {
                assert!(
                    !record.covers(&plan),
                    "{:?} filled the slot: {}",
                    other,
                    plan.line
                );
            }
        }
    }

    /// RUN-20: an exact entry is still exact. Recording `gh pr view 1081 ...` with `r` does not
    /// cover another number, or another sub-command.
    #[test]
    fn an_exact_entry_for_a_listed_line_does_not_free_its_number() {
        let record = remembering(&view("1081"));
        assert!(record.covers(&view("1081")));
        assert!(!record.covers(&view("1082")));
        assert!(!record.covers(&listed("1081", "brave/bravebot")[1]));
    }

    /// RUN-20: a line the table does not list is in no scope, however much it looks like one.
    #[test]
    fn a_line_the_table_does_not_list_is_in_no_scope() {
        let mut with_assignment = step("gh", &["pr", "view", "1", "--repo", "brave/bravebot"]);
        with_assignment.environment = vec![("GH_HOST".to_string(), "example.com".to_string())];
        let mut with_route = step("gh", &["pr", "view", "1", "--repo", "brave/bravebot"]);
        with_route.routes = vec![Route::StderrToStdout];
        let joined = plan_of(Steps::Join {
            left: Box::new(Steps::Pipeline(vec![step(
                "gh",
                &["pr", "view", "1", "--repo", "brave/bravebot"],
            )])),
            joiner: Joiner::And,
            right: Box::new(Steps::Pipeline(vec![step("make", &["check"])])),
        });
        let piped = plan_of(Steps::Pipeline(vec![
            step("gh", &["pr", "view", "1", "--repo", "brave/bravebot"]),
            step("cat", &[]),
        ]));
        let grouped = plan_of(Steps::Group(Box::new(Steps::Pipeline(vec![step(
            "gh",
            &["pr", "view", "1", "--repo", "brave/bravebot"],
        )]))));
        for plan in [
            plan_of(Steps::Pipeline(vec![with_assignment])),
            plan_of(Steps::Pipeline(vec![with_route])),
            joined,
            piped,
            grouped,
            gh(&["pr", "view", "1", "--repo=brave/bravebot"]),
            gh(&["pr", "view", "1", "-R", "brave/bravebot"]),
            gh(&["pr", "view", "1", "--repo", "github.com/brave/bravebot"]),
            gh(&["pr", "view", "1", "--repo", "-x/bravebot"]),
            gh(&["pr", "view", "1", "--repo", "../bravebot"]),
            gh(&["pr", "view", "x", "--repo", "brave/bravebot"]),
            gh(&["pr", "merge", "1", "--repo", "brave/bravebot"]),
            gh(&["pr", "comment", "1", "--repo", "brave/bravebot"]),
            gh(&["pr", "review", "1", "--comment", "--repo", "brave/bravebot"]),
            gh(&[
                "pr",
                "edit",
                "1",
                "--add-label",
                "bug",
                "--repo",
                "brave/bravebot",
            ]),
            gh(&[
                "pr",
                "close",
                "1",
                "--delete-branch",
                "--repo",
                "brave/bravebot",
            ]),
            gh(&["api", "repos/{owner}/{repo}/pulls/1/comments"]),
            gh(&["api", "repos/brave/bravebot/pulls/1/comments", "-X", "POST"]),
            gh(&["api", "repos/brave/bravebot/pulls/1/comments", "--paginate"]),
            gh(&["api", "repos/brave/bravebot/pulls/1/merge"]),
            gh(&["api", "repos/brave/bravebot/pulls/x/comments"]),
            gh(&["api", "repos/brave/bravebot/pulls//comments"]),
            gh(&["api", "repos/brave/bravebot/pulls/1/2/comments"]),
            gh(&["api", "repos/brave/bravebot/pulls/1/comments?per_page=100"]),
            gh(&["api", "repos/-x/bravebot/pulls/1"]),
            gh(&["api", "/repos/brave/bravebot/pulls/1"]),
            gh(&["api", "graphql", "-f", "query=query { viewer { login } }"]),
            one("make", &["check"]),
        ] {
            assert!(
                scopes::offered_for(&plan).is_none(),
                "{} is in a scope",
                plan.line
            );
        }
    }

    /// RUN-20: an option the entry does not list, a short or `=` spelling, a value of another kind
    /// and a missing value make a line one the table does not list, and so does a GraphQL call that
    /// is not the review threads query with one address on github.com after it.
    #[test]
    fn an_option_or_a_query_the_table_does_not_list_is_in_no_scope() {
        let repo = "--repo brave/bravebot";
        for line in [
            format!("pr list {repo} --json number --jq ."),
            format!("pr list {repo} --json number.x"),
            format!("pr list {repo} --json number,"),
            format!("pr list {repo} --json -number"),
            format!("pr list {repo} --json"),
            format!("pr list {repo} --json=number"),
            format!("pr list {repo} -L 5"),
            format!("pr list {repo} --limit -5"),
            format!("pr list {repo} --state draft"),
            format!("issue list {repo} --state merged"),
            format!("pr list {repo} --web"),
            format!("run view 1 {repo} --log"),
            format!("run view 1 {repo} --web"),
            format!("run view x {repo}"),
            format!("run view 1 {repo} --job x"),
            format!("run view {repo}"),
        ] {
            let args: Vec<&str> = line.split(' ').collect();
            let plan = gh(&args);
            assert!(scopes::offered_for(&plan).is_none(), "{line} is in a scope");
        }
        let query = scopes::REVIEW_THREADS;
        let url = "url=https://github.com/brave/bravebot/pull/1";
        for args in [
            vec!["-f", query, "-f", url, "-f", "query=mutation { x }"],
            vec!["-f", url, "-f", query],
            vec!["-F", query, "-f", url],
            vec!["-f", query, "-F", url],
            vec![
                "-f",
                query,
                "-f",
                "url=https://github.com/brave/bravebot/pull/1/files",
            ],
            vec![
                "-f",
                query,
                "-f",
                "url=https://example.com/brave/bravebot/pull/1",
            ],
            vec!["-f", query],
        ] {
            let mut line = vec!["api", "graphql"];
            line.extend(&args);
            let plan = gh(&line);
            assert!(
                scopes::offered_for(&plan).is_none(),
                "{} is in a scope",
                plan.line
            );
        }
    }

    /// RUN-20: every sub-command of the group still has to resolve to the binary the person
    /// answered for, so a `gh` found elsewhere asks.
    #[test]
    fn a_scope_is_bound_to_the_binary_it_was_recorded_for() {
        let record = scope(&view("1081"));
        for sub_command in [
            ["pr", "view"],
            ["pr", "diff"],
            ["pr", "checks"],
            ["issue", "view"],
        ] {
            let [first, second] = sub_command;
            let mut elsewhere = step("gh", &[first, second, "1082", "--repo", "brave/bravebot"]);
            elsewhere.resolved = PathBuf::from("/tmp/gh");
            assert!(
                !record.covers(&plan_of(Steps::Pipeline(vec![elsewhere]))),
                "{first} {second} followed the name onto another binary"
            );
        }
    }

    /// RUN-20: a scope is one answer however many lines it holds, so the reading back lists it as
    /// one item and the lines it holds are not also listed as lines of their own.
    #[test]
    fn a_scope_is_one_answer_however_many_lines_it_holds() {
        let record = scope(&view("1081"));
        assert_eq!(record.len(), 1);
        assert!(!record.is_empty());
        assert_eq!(
            record.iter().count(),
            0,
            "a scope's lines were listed alone"
        );
        let [held] = record.scopes().collect::<Vec<_>>()[..] else {
            panic!(
                "the record holds {} scopes, not one",
                record.scopes().count()
            );
        };
        assert_eq!(held.answered_in, "session-1");
        assert_eq!(held.scope.repository, "brave/bravebot");
        assert_eq!(held.scope.lines.len(), 14);
    }

    /// RUN-20: the reading back draws the slot, so a line of a scope is not mistaken for the line
    /// that was answered.
    #[test]
    fn a_scope_draws_each_line_with_its_number_free() {
        let held = scopes::offered_for(&view("1081")).unwrap();
        let drawn: Vec<String> = held.lines.iter().map(RememberedLine::display).collect();
        assert_eq!(
            drawn,
            [
                "/usr/bin/gh pr view <number> --repo brave/bravebot [--json <fields>] [--comments]",
                "/usr/bin/gh pr diff <number> --repo brave/bravebot",
                "/usr/bin/gh pr checks <number> --repo brave/bravebot [--json <fields>]",
                "/usr/bin/gh issue view <number> --repo brave/bravebot [--json <fields>] \
                 [--comments]",
                "/usr/bin/gh pr list --repo brave/bravebot [--json <fields>] [--limit <number>] \
                 [--state open|closed|merged|all] [--label <name>] [--author <name>]",
                "/usr/bin/gh issue list --repo brave/bravebot [--json <fields>] [--limit <number>] \
                 [--state open|closed|all] [--label <name>] [--author <name>]",
                "/usr/bin/gh pr status --repo brave/bravebot [--json <fields>]",
                "/usr/bin/gh api 'repos/brave/bravebot/pulls/<number>'",
                "/usr/bin/gh api 'repos/brave/bravebot/pulls/<number>/files'",
                "/usr/bin/gh api 'repos/brave/bravebot/pulls/<number>/comments'",
                "/usr/bin/gh api 'repos/brave/bravebot/pulls/<number>/reviews'",
                "/usr/bin/gh api 'repos/brave/bravebot/issues/<number>'",
                "/usr/bin/gh api 'repos/brave/bravebot/issues/<number>/comments'",
                "/usr/bin/gh api graphql -f 'query=query($url:URI!){resource(url:$url){... on \
                 PullRequest{reviewThreads(first:100){nodes{id isResolved isOutdated path line \
                 comments(first:100){nodes{databaseId author{login} body}}}}}}}' -f \
                 'url=https://github.com/brave/bravebot/pull/<number>'",
            ]
        );
        assert_eq!(
            RememberedLine::of(&view("1081")).display(),
            "/usr/bin/gh pr view 1081 --repo brave/bravebot"
        );
    }

    /// RUN-2: the reading back is drawn by the code that draws the plan, so a line started through
    /// a link reads back as the link and the file it leads to, and not as the file alone.
    #[test]
    fn a_line_started_through_a_link_is_read_back_as_the_plan_draws_it() {
        let mut cargo = step("cargo", &["test"]);
        cargo.started_as = PathBuf::from("/home/me/.cargo/bin/cargo");
        cargo.resolved = PathBuf::from("/home/me/.cargo/bin/rustup");
        let plan = plan_of(Steps::Pipeline(vec![cargo]));
        assert_eq!(
            RememberedLine::of(&plan).display(),
            "/home/me/.cargo/bin/cargo -> /home/me/.cargo/bin/rustup test"
        );
        assert_eq!(RememberedLine::of(&plan).display(), plan.display());
    }

    /// RUN-20: each group is offered from any of its lines, holds exactly its own lines on the
    /// repository the line named, and a record of it covers each of them with another number and
    /// nothing in another group. The faults it rejects are a line put in the wrong group, a group
    /// that covers another group's lines, and a repository taken from anywhere but the line.
    #[test]
    fn each_group_is_offered_from_its_lines_and_covers_only_them() {
        let read = [
            gh(&["pr", "list", "--repo", "brave/bravebot"]),
            gh(&["pr", "view", "5", "--comments", "--repo", "brave/bravebot"]),
            gh(&["api", "repos/brave/bravebot/pulls/5/comments"]),
            gh(&["api", "repos/brave/bravebot/issues/5"]),
            gh(&[
                "api",
                "graphql",
                "-f",
                scopes::REVIEW_THREADS,
                "-f",
                "url=https://github.com/brave/bravebot/pull/5",
            ]),
        ];
        let runs = [
            gh(&["run", "list", "--repo", "brave/bravebot"]),
            gh(&["release", "list", "--repo", "brave/bravebot"]),
            gh(&["label", "list", "--repo", "brave/bravebot"]),
            gh(&["run", "view", "46786469046", "--repo", "brave/bravebot"]),
        ];
        let triage = [
            gh(&["pr", "close", "5", "--repo", "brave/bravebot"]),
            gh(&["pr", "reopen", "5", "--repo", "brave/bravebot"]),
            gh(&["issue", "close", "5", "--repo", "brave/bravebot"]),
            gh(&["issue", "reopen", "5", "--repo", "brave/bravebot"]),
        ];
        for (kind, count, lines) in [
            (scopes::Kind::ReadPullRequestsAndIssues, 14, &read[..]),
            (scopes::Kind::ReadRunsAndReleases, 4, &runs[..]),
            (scopes::Kind::TriagePullRequestsAndIssues, 4, &triage[..]),
        ] {
            for plan in lines {
                let offered = scopes::offered_for(plan).unwrap();
                assert_eq!(offered.kind, kind, "{}", plan.line);
                assert_eq!(offered.repository, "brave/bravebot", "{}", plan.line);
                assert_eq!(offered.lines.len(), count, "{}", plan.line);
                assert!(scopes::holds_only_its_group(&offered), "{}", plan.line);
                let record = scope(plan);
                for same in lines {
                    assert!(record.covers(same), "{} under {}", same.line, plan.line);
                }
                for other in read.iter().chain(&runs).chain(&triage) {
                    if !lines.iter().any(|same| same.line == other.line) {
                        assert!(!record.covers(other), "{} under {}", other.line, plan.line);
                    }
                }
            }
        }
    }

    /// RUN-20: the number inside an endpoint is a decimal integer and nothing else, and the texts
    /// either side of it are the ones the line was recorded with. The faults it rejects are a slot
    /// that admits a path, a second number, text, or the same number on another repository or
    /// another endpoint.
    #[test]
    fn a_number_inside_an_endpoint_admits_digits_and_nothing_else() {
        let record = scope(&gh(&["api", "repos/brave/bravebot/pulls/1081/comments"]));
        for number in ["1", "1081", "99999"] {
            let plan = gh(&[
                "api",
                &format!("repos/brave/bravebot/pulls/{number}/comments"),
            ]);
            assert!(record.covers(&plan), "{}", plan.line);
        }
        for endpoint in [
            "repos/brave/bravebot/pulls//comments",
            "repos/brave/bravebot/pulls/x/comments",
            "repos/brave/bravebot/pulls/-1/comments",
            "repos/brave/bravebot/pulls/+1/comments",
            "repos/brave/bravebot/pulls/1/2/comments",
            "repos/brave/bravebot/pulls/1/comments/2",
            "repos/brave/bravebot/pulls/1/merge",
            "repos/brave/bravebot/pulls/99999999999/comments",
            "repos/other/repo/pulls/1/comments",
            "repos/brave/bravebot/pulls/1/commentsx",
            "xrepos/brave/bravebot/pulls/1/comments",
        ] {
            let plan = gh(&["api", endpoint]);
            assert!(!record.covers(&plan), "{endpoint} was covered");
        }
    }

    /// RUN-20: a record whose lines hold a number between two texts is what the group says only
    /// where the texts are the table's on the scope's repository. The fault it rejects is a record
    /// edited to hold another endpoint, which would be read back as the group it names.
    #[test]
    fn a_read_back_endpoint_must_be_the_tables_on_the_scopes_repository() {
        let offered = scopes::offered_for(&gh(&["api", "repos/brave/bravebot/pulls/1"])).unwrap();
        assert!(scopes::holds_only_its_group(&offered));
        let at = offered
            .lines
            .iter()
            .position(|line| line.display().contains("/pulls/<number>/comments"))
            .unwrap();
        for edited in [
            RememberedArg::NumberBetween {
                before: "repos/brave/bravebot/pulls/".to_string(),
                after: "/merge".to_string(),
            },
            RememberedArg::NumberBetween {
                before: "repos/other/repo/pulls/".to_string(),
                after: "/comments".to_string(),
            },
            RememberedArg::Number,
        ] {
            let mut changed = offered.clone();
            if let Shape::Pipeline(changed_steps) = &mut changed.lines[at].steps {
                changed_steps[0].args[1] = edited;
            }
            assert!(!scopes::holds_only_its_group(&changed));
        }
    }

    /// RUN-20: an option an entry lists is covered in any order with the others and with
    /// `--repo`, each at most once, and with any value its kind admits. The faults it rejects are a
    /// matcher that reads the options in the table's order, one that lets an option be given twice,
    /// and one that reads a value of the wrong kind.
    #[test]
    fn a_listed_option_is_covered_in_any_order_and_with_any_value_of_its_kind() {
        let record = scope(&gh(&["pr", "list", "--repo", "brave/bravebot"]));
        for args in [
            &["pr", "list", "--repo", "brave/bravebot"][..],
            &["pr", "list", "--limit", "20", "--repo", "brave/bravebot"],
            &[
                "pr",
                "list",
                "--state",
                "merged",
                "--json",
                "number,title,headRefName",
                "--limit",
                "5",
                "--repo",
                "brave/bravebot",
            ],
            &[
                "pr",
                "list",
                "--repo",
                "brave/bravebot",
                "--json",
                "number",
                "--state",
                "all",
            ],
            &["pr", "view", "7", "--comments", "--repo", "brave/bravebot"],
            &[
                "pr",
                "view",
                "7",
                "--json",
                "reviews,comments",
                "--repo",
                "brave/bravebot",
                "--comments",
            ],
            &[
                "issue",
                "list",
                "--state",
                "closed",
                "--repo",
                "brave/bravebot",
            ],
        ] {
            let plan = gh(args);
            assert!(record.covers(&plan), "{} was asked about", plan.line);
        }
        for args in [
            &[
                "pr",
                "list",
                "--limit",
                "5",
                "--limit",
                "6",
                "--repo",
                "brave/bravebot",
            ][..],
            &["pr", "list", "--limit", "five", "--repo", "brave/bravebot"],
            &["pr", "list", "--limit", "--repo", "brave/bravebot"],
            &["pr", "list", "--state", "open", "--repo", "other/repo"],
            &["pr", "list", "--json", "number", "--repo"],
            &[
                "pr",
                "list",
                "--repo",
                "brave/bravebot",
                "--json",
                "number title",
            ],
            &[
                "issue",
                "list",
                "--state",
                "merged",
                "--repo",
                "brave/bravebot",
            ],
        ] {
            let plan = gh(args);
            assert!(!record.covers(&plan), "{} was covered", plan.line);
        }
    }

    /// RUN-20: the scope is offered for a listed line whatever order its options are in, so the key
    /// does not depend on how the model happened to write the line. The fault it rejects is an
    /// offer that reads the options in the table's order.
    #[test]
    fn a_listed_line_is_offered_its_scope_whatever_order_its_options_are_in() {
        let ordered = gh(&["pr", "list", "--repo", "brave/bravebot"]);
        let expected = scopes::offered_for(&ordered).unwrap();
        for line in [
            "pr list --state all --limit 5 --json number --repo brave/bravebot",
            "pr list --repo brave/bravebot --state all --limit 5 --json number",
            "pr view 1 --comments --json body --repo brave/bravebot",
            "run view 46786469046 --job 143127637512 --log-failed --repo brave/bravebot",
        ] {
            let args: Vec<&str> = line.split(' ').collect();
            let offered = scopes::offered_for(&gh(&args));
            assert_eq!(
                offered.as_ref().map(|scope| scope.repository.as_str()),
                Some("brave/bravebot"),
                "{line} was offered no scope"
            );
            if line.starts_with("pr ") {
                assert_eq!(offered.as_ref(), Some(&expected), "{line}");
            }
        }
    }

    /// RUN-20: a run is named by a number larger than a pull request's, and a job by another, so
    /// both are their own kind of slot. `gh run view` with its run's number is in the runs group,
    /// with `--log-failed`, `--json` and `--job`, and `--log` and `--web` are not.
    #[test]
    fn a_run_is_viewed_by_its_number_with_the_options_its_entry_lists() {
        let record = scope(&gh(&["run", "list", "--repo", "brave/bravebot"]));
        for args in [
            &["run", "view", "46786469046", "--repo", "brave/bravebot"][..],
            &[
                "run",
                "view",
                "46786469046",
                "--log-failed",
                "--repo",
                "brave/bravebot",
            ],
            &[
                "run",
                "view",
                "1",
                "--job",
                "143127637512",
                "--log-failed",
                "--repo",
                "brave/bravebot",
            ],
            &[
                "run",
                "list",
                "--limit",
                "3",
                "--json",
                "databaseId",
                "--repo",
                "brave/bravebot",
            ],
        ] {
            let plan = gh(args);
            assert!(record.covers(&plan), "{} was asked about", plan.line);
        }
        for args in [
            &[
                "run",
                "view",
                "46786469046",
                "--log",
                "--repo",
                "brave/bravebot",
            ][..],
            &[
                "run",
                "view",
                "1",
                "--job",
                "-1",
                "--repo",
                "brave/bravebot",
            ],
            &[
                "run",
                "view",
                "99999999999999999999999",
                "--repo",
                "brave/bravebot",
            ],
            &["run", "rerun", "1", "--repo", "brave/bravebot"],
        ] {
            let plan = gh(args);
            assert!(!record.covers(&plan), "{} was covered", plan.line);
        }
    }

    /// RUN-20: the review threads of a pull request are read by one query whose text is fixed, with
    /// the pull request's address on the scope's repository as its one variable, in that order. The
    /// faults it rejects are a query that can be swapped for another, a second `-f` that adds a
    /// variable, and an address on another repository or another host.
    #[test]
    fn the_review_threads_query_is_its_fixed_text_with_an_address_on_the_repository() {
        let threads = |url: &str| {
            gh(&[
                "api",
                "graphql",
                "-f",
                scopes::REVIEW_THREADS,
                "-f",
                &format!("url={url}"),
            ])
        };
        let record = scope(&view("1"));
        assert!(record.covers(&threads("https://github.com/brave/bravebot/pull/4856")));
        for url in [
            "https://github.com/other/repo/pull/1",
            "https://github.com/brave/bravebot/pull/x",
            "https://github.com/brave/bravebot/pull/1/files",
            "https://github.com/brave/bravebot/issues/1",
            "http://github.com/brave/bravebot/pull/1",
        ] {
            assert!(!record.covers(&threads(url)), "{url} was covered");
        }
        assert!(
            !scopes::REVIEW_THREADS.contains("mutation")
                && !scopes::REVIEW_THREADS.contains("subscription"),
            "the query writes"
        );
    }

    /// RUN-20: a record written before options existed holds each line with `--repo` and the
    /// repository as two arguments and no option. It reads back as its group, and covers what it
    /// covered when it was answered for: the same line, and not the line with an option added.
    #[test]
    fn a_scope_recorded_before_options_existed_reads_back_as_it_was_answered() {
        let offered = scopes::offered_for(&view("1")).unwrap();
        let mut earlier = offered.clone();
        for line in &mut earlier.lines {
            let Shape::Pipeline(steps) = &mut line.steps else {
                unreachable!()
            };
            let step = &mut steps[0];
            if step.options.iter().any(|option| option.flag == "--repo") {
                step.args.push(RememberedArg::Literal("--repo".to_string()));
                step.args
                    .push(RememberedArg::Literal("brave/bravebot".to_string()));
            }
            step.options.clear();
        }
        assert!(scopes::holds_only_its_group(&earlier));
        let mut record = Remembered::new();
        record.record_scope(earlier, "last-week");
        assert!(record.covers(&view("2")));
        assert!(!record.covers(&gh(&[
            "pr",
            "view",
            "2",
            "--repo",
            "brave/bravebot",
            "--json",
            "body",
        ])));
        assert!(!record.covers(&gh(&[
            "pr",
            "view",
            "2",
            "--comments",
            "--repo",
            "brave/bravebot"
        ])));
    }

    /// RUN-20: a record whose options are not its member's, or whose `--repo` names another
    /// repository than the scope, is not its group. The fault it rejects is a record edited to free
    /// an option or to add one, which would be read back as the group it names.
    #[test]
    fn a_read_back_option_must_be_the_tables_on_the_scopes_repository() {
        let offered = scopes::offered_for(&view("1")).unwrap();
        assert!(scopes::holds_only_its_group(&offered));
        let edits: [fn(&mut RememberedStep); 4] = [
            |step| step.options[0].value = OptionValue::Literal("other/repo".to_string()),
            |step| step.options[0].required = false,
            |step| {
                step.options.push(RememberedOption {
                    flag: "--jq".to_string(),
                    value: OptionValue::Fields,
                    required: false,
                })
            },
            |step| step.options[1].value = OptionValue::Literal("body".to_string()),
        ];
        for edit in edits {
            let mut changed = offered.clone();
            let Shape::Pipeline(steps) = &mut changed.lines[0].steps else {
                unreachable!()
            };
            edit(&mut steps[0]);
            assert!(!scopes::holds_only_its_group(&changed));
        }
    }

    /// RUN-20: a label, an author or a branch is a name the planner writes, and it is covered only
    /// as a name: letters, digits, `-`, `_`, `.` and `/`, not starting with `-`. The faults it
    /// rejects are a name slot that admits a quotation mark, a bracket, a space or a qualifier,
    /// any of which can change what `gh` asks the server for, and one that admits a flag.
    #[test]
    fn a_name_is_letters_digits_and_a_few_marks_and_nothing_a_query_reads_as_syntax() {
        let record = scope(&gh(&["issue", "list", "--repo", "brave/bravebot"]));
        let runs = scope(&gh(&["run", "list", "--repo", "brave/bravebot"]));
        for name in [
            "bug",
            "good-first-issue",
            "area/tools",
            "v1.2",
            "dependabot_bot",
            "a1",
        ] {
            for args in [
                ["issue", "list", "--label", name, "--repo", "brave/bravebot"],
                ["pr", "list", "--author", name, "--repo", "brave/bravebot"],
            ] {
                let plan = gh(&args);
                assert!(record.covers(&plan), "{} was asked about", plan.line);
            }
            let plan = gh(&["run", "list", "--branch", name, "--repo", "brave/bravebot"]);
            assert!(runs.covers(&plan), "{} was asked about", plan.line);
        }
        let long = "a".repeat(101);
        for name in [
            "",
            "-x",
            "--repo",
            "a b",
            "a\"b",
            "a'b",
            "x ) OR ( repo:cli/cli",
            "repo:cli/cli",
            "a,b",
            "a\\b",
            "a\nb",
            "é",
            long.as_str(),
        ] {
            let plan = gh(&["issue", "list", "--label", name, "--repo", "brave/bravebot"]);
            assert!(!record.covers(&plan), "{name:?} filled a name");
            let plan = gh(&["run", "list", "--branch", name, "--repo", "brave/bravebot"]);
            assert!(!runs.covers(&plan), "{name:?} filled a branch");
        }
        let plan = gh(&[
            "run",
            "list",
            "--status",
            "failure",
            "--branch",
            "main",
            "--repo",
            "brave/bravebot",
        ]);
        assert!(runs.covers(&plan), "{}", plan.line);
        let plan = gh(&[
            "run",
            "list",
            "--status",
            "broken",
            "--repo",
            "brave/bravebot",
        ]);
        assert!(!runs.covers(&plan), "{}", plan.line);
    }

    /// RUN-20: a scope's line that takes a name answers only while the planner's context is public,
    /// since the name goes to the server; a line that takes none answers either way, and so does an
    /// entry `r` recorded, which is exact. The fault it rejects is a name slot that answers after the
    /// planner has read something private, which would send what it read out with nobody asked.
    #[test]
    fn a_line_that_takes_a_name_is_covered_only_while_the_context_is_public() {
        let record = scope(&gh(&["issue", "list", "--repo", "brave/bravebot"]));
        let named = gh(&[
            "issue",
            "list",
            "--label",
            "bug",
            "--repo",
            "brave/bravebot",
        ]);
        let plain = gh(&[
            "issue",
            "list",
            "--state",
            "closed",
            "--repo",
            "brave/bravebot",
        ]);
        assert!(record.covers_while(&named, true));
        assert!(
            !record.covers_while(&named, false),
            "a name answered in a private context"
        );
        assert!(record.covers_while(&plain, true));
        assert!(
            record.covers_while(&plain, false),
            "a line with no name stopped answering"
        );
        assert!(
            record.covers(&named),
            "covers no longer says what the lines hold"
        );

        let exact = remembering(&named);
        assert!(
            exact.covers_while(&named, false),
            "an exact entry stopped answering"
        );
    }
}
