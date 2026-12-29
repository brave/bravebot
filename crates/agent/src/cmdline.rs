//! The grammar of a command line the planner writes.
//!
//! The planner spells a command the way a person would, and this module is the only thing that
//! ever reads that spelling. It parses the line into a syntax tree, and that tree is what the rest
//! of the compile works from. No shell is started at any point, and no part of the line is ever
//! concatenated back into a string that something else parses.
//!
//! # Why parsing here is not the trap that parsing a shell string is
//!
//! The objection to a shell string is not that it contains dangerous characters. It is that a
//! parser reading one is *predicting* what some other program will do with it, and losing that
//! race means a person approved one thing and another ran. Nothing here predicts anything: no
//! shell will ever see the line, this module is its only reader, and what comes out of it is the
//! whole of what happens.
//!
//! # The grammar is closed
//!
//! [`parse`] accepts exactly the constructs listed on it and refuses everything else, naming the
//! span that caused the refusal. A refusal returns an error and produces no tree, so there is no
//! partial plan for a caller to run: the type is the guarantee. There is no degraded mode and no
//! fallback to a real shell, because a compiler that can be made to give up and hand the string to
//! one is a shell with extra steps.
//!
//! The refusals are not a filter over text that looks dangerous. They are the constructs whose
//! meaning is not in the line. `$(date)` and `$HOME` both stand for something that has to be
//! worked out somewhere else, so a person shown the line has not been shown the plan. Quoting
//! makes every one of them ordinary text, because a quoted `$` is a dollar sign and nothing more.

use bravebot_core::command::{
    Expansion, Joiner, Plan, Route, Step, Steps, ValuePart, is_the_null_device,
};
use std::fmt;
use std::path::{Path, PathBuf};

/// Where in the line something is, as a byte range.
///
/// Byte offsets rather than character positions, so a span indexes the line directly and a caller
/// wanting the text can slice it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

/// Whether a line may carry a value that is worked out when its step starts.
///
/// [`Expansions::Refused`] is every mode but bypass, and is the grammar as it has always been.
/// [`Expansions::Assignments`] is bypass mode alone, and admits `$NAME`, `${NAME}` and `$(cmd)` in
/// the value of a `NAME=value` written in front of a program, and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expansions {
    Refused,
    Assignments,
}

impl Expansions {
    /// What a line may carry in `mode`: [`Expansions::Assignments`] under bypass and
    /// [`Expansions::Refused`] in every other mode (CMDLINE-17). The compiler, the refusal text
    /// and the `run` description all ask this, so none of them can disagree about which mode
    /// admits the forms.
    pub fn of(mode: crate::PermissionMode) -> Self {
        if mode == crate::PermissionMode::Bypass {
            Self::Assignments
        } else {
            Self::Refused
        }
    }
}

/// One part of a word.
///
/// A word is a sequence of these rather than a string, because quoting decides meaning and the
/// distinction has to survive parsing: `*` is a pattern and `'*'` is an asterisk, and by the time
/// either is a `String` there is no telling them apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Characters standing for themselves. Anything quoted arrives here whatever it was.
    Text(String),
    /// An unquoted `*`: any run of characters within one path segment.
    Any,
    /// An unquoted `?`: one character.
    One,
    /// An unquoted `**`: any run of characters, across segment boundaries.
    Tree,
    /// An unquoted `[…]`, holding what was between the brackets.
    Class(String),
    /// An unquoted `{a,b}`, holding one piece list per alternative.
    Alternatives(Vec<Vec<Piece>>),
    /// An unquoted `{1..9}`.
    ///
    /// `width` is the number of digits to pad each number to, and is zero where the endpoints were
    /// not padded.
    Range { from: i64, to: i64, width: usize },
    /// A leading unquoted `~`.
    Home,
    /// `$NAME` or `${NAME}` in the value of an assignment in front of a program. Only produced
    /// under [`Expansions::Assignments`], and only the name is held.
    Variable(String),
    /// `$(source)` in the value of an assignment in front of a program, with the text between the
    /// parentheses and the byte offset in the line where that text begins. Only produced under
    /// [`Expansions::Assignments`].
    Substitution { source: String, offset: usize },
}

/// One word of a command: its program, an operand, or a redirection's target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub pieces: Vec<Piece>,
    pub span: Span,
}

impl Word {
    /// The text this word is, where it is text and nothing else.
    ///
    /// `None` for a word carrying a pattern, a brace expression or a `~`, because those stand for
    /// something the compile works out later and there is no text they already are.
    pub fn literal(&self) -> Option<String> {
        let mut out = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => out.push_str(text),
                _ => return None,
            }
        }
        Some(out)
    }
}

/// `NAME=literal` in front of a command's program.
///
/// The value is a `String` rather than a [`Word`] because it has to be literal: a value that
/// expanded would put something in the environment that the endorsed plan did not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub name: String,
    /// The value where it is literal text, and empty where `computed` holds it.
    pub value: String,
    /// The value as text, variables and substitutions, where it is not all literal. Only under
    /// [`Expansions::Assignments`]; holds sources and never a value.
    pub computed: Option<Vec<Piece>>,
    pub span: Span,
}

/// Where one of a command's streams goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redirection {
    /// `> file`, or `>> file` when appending.
    Stdout { target: Word, append: bool },
    /// `< file`.
    Stdin { target: Word },
    /// `2> file`, or `2>> file` when appending.
    Stderr { target: Word, append: bool },
    /// `&> file`: both streams into one file.
    Both { target: Word },
    /// `2>&1`: standard error joins standard output, touching no file.
    StderrToStdout,
}

/// One command: its environment, its program and operands, and its redirections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub assignments: Vec<Assignment>,
    /// The program first, then its operands.
    pub words: Vec<Word>,
    pub redirections: Vec<Redirection>,
    pub span: Span,
    /// The `|`, `||`, `;` or `&&` that started this command where it was written directly onto
    /// the end of the previous word, as in `--format=%h|%an`. Such a character is often meant as
    /// part of that word, so a program word that cannot be found, or is a pattern, after one
    /// says to quote it.
    pub glued_after: Option<&'static str>,
}

impl Command {
    /// The word naming the program.
    pub fn program(&self) -> &Word {
        // A command with no words is a syntax error and never reaches a caller, so the first word
        // is always there.
        &self.words[0]
    }
}

/// A parsed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// One command on its own.
    Command(Command),
    /// Commands joined by `|`, each feeding the next. Always two or more.
    Pipeline(Vec<Command>),
    /// Two nodes joined by `&&`, `||` or `;`.
    Join {
        left: Box<Node>,
        joiner: Joiner,
        right: Box<Node>,
    },
    /// `( … )`, which groups for sequencing and starts no subshell.
    Group(Box<Node>),
}

/// Why a line will not compile.
///
/// Carries the offending text as well as its span, because the error travels without the line and
/// a reader who cannot see what was refused cannot fix it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub span: Span,
    pub text: String,
    pub reason: Reason,
}

/// Why a line will not run: the compiler would not have it, or a rule covers one of its steps.
///
/// Two kinds rather than one, because what the planner is owed differs. A compile refusal names a
/// span to rewrite. A rule is a decision the person made in advance, so there is nothing to
/// rewrite and retrying is not the answer, which is what the caller says on this arm and only on
/// this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// The line does not compile.
    Compile(Refused),
    /// A `deny` rule in the settings file covers a step of the line.
    Rule(bravebot_core::policy::Denial),
}

impl From<Refused> for Stopped {
    fn from(refused: Refused) -> Self {
        Self::Compile(refused)
    }
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(refused) => refused.fmt(f),
            Self::Rule(denial) => denial.fmt(f),
        }
    }
}

/// What was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// `$(…)` or a backtick.
    CommandSubstitution,
    /// `<(…)` or `>(…)`.
    ProcessSubstitution,
    /// `$VAR` or `${…}`.
    Variable,
    /// `$?`.
    ExitStatus,
    /// `$$`, `$@`, `$*`, `$#`, `$-` or `$!`.
    SpecialParameter,
    /// `$'…'` or `$"…"`.
    DollarQuote,
    /// `$((…))`.
    Arithmetic,
    /// A bare `&`.
    Background,
    /// `<<` or `<<<`.
    HereDocument,
    /// A word in command position that would reintroduce interpretation.
    Interpreter(&'static str),
    /// A `cd`, `pushd`, `popd` or `export` in command position: it sets state in a shell, which no
    /// step of a plan has, and the refusal points at the `directory` argument and at `NAME=value`.
    ShellState(&'static str),
    /// A shell builtin in command position that acts on the shell running it (`ulimit`, `umask`,
    /// `unset`, `alias`, `unalias`, `hash`, `wait`). A host may ship a program of the name that
    /// exits zero and changes nothing for the steps after it. The refusal says so and points at
    /// `sh -c`, which has the builtin and the steps that need it in one process.
    ShellBuiltin(&'static str),
    /// A reserved word that opens a control structure.
    ControlFlow(&'static str),
    /// An unquoted `!`.
    HistoryExpansion,
    /// An unquoted `(` or `)` written onto the end of an argument.
    Parenthesis(char),
    /// A descriptor duplication other than `2>&1`.
    Descriptor,
    /// A redirection numbered anything but 2.
    IoNumber,
    /// `~` followed by something other than `/`.
    NamedHome,
    /// A quote or a bracket that is never closed.
    Unclosed(char),
    /// A `NAME=` whose value is not literal text.
    AssignmentValue,
    /// A `$NAME` naming a variable that is withheld from programs this agent starts.
    WithheldVariable(String),
    /// A word standing for more arguments than a person can be shown at one prompt.
    TooMany { found: usize, cap: usize },
    /// A word whose patterns matched more names than a person can be shown at one prompt. It
    /// carries the cap and no count: how many names a pattern matched is read from a directory
    /// nobody may have vouched for, and the sentence reaches the planner ([CMDLINE-4]).
    ///
    /// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
    TooManyMatched { cap: usize },
    /// A walk that read more directories than the ceiling allows.
    TooDeep { cap: usize },
    /// A pattern that would have produced, or descended into, a name that is not valid UTF-8.
    /// An operand is text end to end, and a lossy rendering of such a name is a name another file
    /// can hold, so the line is refused and nothing is dropped or substituted. It carries no name
    /// and no count, because it is read from a directory nobody may have vouched for and the
    /// sentence reaches the planner ([CMDLINE-4]).
    ///
    /// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
    NameNotText,
    /// A `~` standing for a home directory whose path is not valid UTF-8. An operand is text end
    /// to end, and the lossy rendering of such a path is the spelling of another directory, so
    /// the line is refused and nothing is substituted for it. The refusal is one fixed sentence
    /// that spells no byte of the home ([CMDLINE-4]).
    ///
    /// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
    HomeNotText,
    /// A `~` where this user has no home directory.
    NoHome,
    /// A program word standing for more or less than one thing, or for whatever a pattern matches,
    /// where no separator was written directly onto the end of the previous word.
    /// [`Reason::NotOneProgramAfter`] is the refusal where one was.
    NotOneProgram,
    /// A program word standing for more or less than one thing, in a command that an unquoted
    /// `|`, `||`, `;` or `&&` started where the character was written directly onto the end of
    /// the previous word. It carries that separator, because an argument such as
    /// `--format=%h|%G?` is read as two commands until it is quoted.
    NotOneProgramAfter(&'static str),
    /// A program name nothing on `$PATH` matches.
    NotFound,
    /// A program name nothing on `$PATH` matches, in a command that an unquoted `|`, `||`, `;` or
    /// `&&` started where the character was written directly onto the end of the previous word.
    /// It carries that separator, because an argument such as `--format=%h|%an` is read as two
    /// commands until it is quoted.
    NotFoundAfter(&'static str),
    /// A program named by a path where nothing runnable is.
    NotAtPath,
    /// A redirection target that is not exactly one file, with the operator that was read as the
    /// redirection. A `<` or `>` written inside an argument is read as one, so the refusal names
    /// it and says to quote the argument.
    NotOnePath(&'static str),
    /// A redirection operator followed by nothing a target can be: the end of the line, a `|`, a
    /// `;`, an `&&`, a `||` or a `)`. It carries the operator that was read. A `<` or `>` written
    /// inside an argument is read as one, so the refusal names it and says to quote the argument.
    NoTarget(&'static str),
    /// An invocation that would want a terminal, with what to do instead.
    Interactive(&'static str),
    /// An editor in command position. Worded apart from the other interactive refusals because it
    /// names `edit_file`, which a turn's list may not hold: [`Refused::said`] leaves it out then.
    Editor,
    /// More commands in one line than a plan can put to a person at once.
    TooManySteps { cap: usize },
    /// Groups nested deeper than the grammar goes.
    TooNested { cap: usize },
    /// A line carrying more text than any prompt a person could be shown. It carries the length
    /// of the line and the cap. The refusal has no offset: the text it points at does not exist,
    /// and a place in the line is not what the planner has to change. [`Refused::said`] names
    /// `write_file` and `edit_file` only where the turn's list holds them.
    TooLong { cap: usize, length: usize },
    /// Anything the shape of the line gets wrong.
    Syntax(&'static str),
}

/// The refusal of a shell builtin in command position: what it does stays in the shell that runs
/// it, and the whole line goes inside `sh -c`. `ulimit` and `umask` get an example each, and
/// `alias` and `unalias` are told to write the command out.
fn write_shell_builtin(f: &mut fmt::Formatter<'_>, word: &str) -> fmt::Result {
    write!(
        f,
        "`{word}` is a shell builtin, and what it does stays in the shell process that runs it. Each step of a line is a separate program started on its own, so a `{word}` step would change nothing for the steps after it, and a program of that name on the host runs it in a shell of its own. "
    )?;
    f.write_str(match word {
        "ulimit" => {
            "To run a program under a limit, write the whole line as `sh -c '... ulimit ...'`, for example `sh -c 'ulimit -n 10240 && cargo test'`, which is approved as one line. To read a limit, use `sh -c 'ulimit -a'`"
        }
        "umask" => {
            "To run a program under a file creation mask, write the whole line as `sh -c '... umask ...'`, for example `sh -c 'umask 077 && touch f'`, which is approved as one line. To read the mask, use `sh -c 'umask'`"
        }
        "alias" | "unalias" => {
            "An alias defined in one step is not seen by the other steps, and the host shell does not expand aliases in a non-interactive script, so write the command out instead"
        }
        _ => {
            "It only means something between commands of one shell. Where a script needs it, write the whole script as `sh -c '...'`, which is approved as one line"
        }
    })
}

/// The sentence for a word whose braces stand for `found` arguments, more than the `cap`.
fn write_too_many(f: &mut fmt::Formatter<'_>, found: usize, cap: usize) -> fmt::Result {
    write!(
        f,
        "stands for {found} arguments, and at most {cap} can be put to a person at one prompt"
    )
}

/// The sentence for a word whose patterns matched more than `cap` names. It carries the cap and
/// no count ([CMDLINE-4]).
///
/// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
fn write_too_many_matched(f: &mut fmt::Formatter<'_>, cap: usize) -> fmt::Result {
    write!(
        f,
        "stands for more than the {cap} arguments that can be put to a person at one prompt. Name a narrower pattern"
    )
}

/// The sentence for a pattern that would read more than `cap` directories.
fn write_too_deep(f: &mut fmt::Formatter<'_>, cap: usize) -> fmt::Result {
    write!(
        f,
        "would read more than {cap} directories to work out what it matches. Name a narrower pattern"
    )
}

/// The sentence for a pattern that matches a file name that is not valid UTF-8.
fn write_name_not_text(f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(
        "matches a file name that is not valid UTF-8, and a plan holds names as text, so no operand could stand for that file. Write a pattern that does not match it",
    )
}

/// The sentence for a refusal of a construct whose meaning is worked out somewhere other than the
/// line: a person shown the line has not been shown the plan, and there is nothing in the line to
/// quote back. Each is one fixed sentence, written as a constant so the `Display` match stays short.
const COMMAND_SUBSTITUTION: &str = "a command whose text is computed is a destination nobody saw. Write the value out, or pass the text as one literal argument in single quotes, as when handing a script to `sh -c`";
const PROCESS_SUBSTITUTION: &str =
    "process substitution names a file descriptor nobody named. Use a pipe, or a file";
const VARIABLE: &str = "the value is not in the line, so the plan would not be in the line. Write the value out, put a literal `$` in single quotes or write it as `\\$`, or pass the whole script as one literal argument in single quotes, as when handing a script to `sh -c`";
const EXIT_STATUS: &str = "the exit status of an earlier step is not in the line, so the plan would not be in the line. The result of a run already says how each step ended. To pass the characters `$?` to a program, put them in single quotes";
const SPECIAL_PARAMETER: &str = "no shell holds parameters between the steps of a line, so there is no value for this to stand for. To pass the text to a program, write it inside single quotes as one argument";
const DOLLAR_QUOTE: &str = "a quote after a `$` asks a shell to read escapes in the text, and escapes are not read here. Write the text in plain quotes, and where it holds a newline, take the text from a file or from standard input";
const ARITHMETIC: &str = "arithmetic is a language, and a language needs an interpreter. To hand the text to one, pass it as one literal argument in single quotes, as when handing a script to `sh -c`";
const BACKGROUND: &str = "backgrounding is a parameter of the call rather than a token in the line";
const HERE_DOCUMENT: &str = "a here-document is content wearing the shape of syntax. Put the content in a file, or on standard input";

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CommandSubstitution => f.write_str(COMMAND_SUBSTITUTION),
            Self::ProcessSubstitution => f.write_str(PROCESS_SUBSTITUTION),
            Self::Variable => f.write_str(VARIABLE),
            Self::ExitStatus => f.write_str(EXIT_STATUS),
            Self::SpecialParameter => f.write_str(SPECIAL_PARAMETER),
            Self::DollarQuote => f.write_str(DOLLAR_QUOTE),
            Self::Arithmetic => f.write_str(ARITHMETIC),
            Self::Background => f.write_str(BACKGROUND),
            Self::HereDocument => f.write_str(HERE_DOCUMENT),
            Self::Interpreter(word) => write!(
                f,
                "`{word}` reintroduces interpretation by name. Run the program you mean instead"
            ),
            Self::ShellState(word) => write!(
                f,
                "`{word}` sets state in a shell, and no shell holds state between the steps of a line or between calls, so it would change nothing for the steps after it. To run a line in another directory, name it in the `directory` argument of the call. To set a variable, write `NAME=value` in front of the program that needs it"
            ),
            Self::ShellBuiltin(word) => write_shell_builtin(f, word),
            Self::ControlFlow(word) => {
                write!(f, "`{word}` opens a control structure, and control flow is a program")
            }
            Self::HistoryExpansion => f.write_str(
                "an unquoted `!` is history expansion. Quote it where you mean the character",
            ),
            Self::Parenthesis(c) => write!(
                f,
                "an unquoted `{c}` is grouping. Quote the whole argument where you mean the character"
            ),
            Self::Descriptor => {
                f.write_str("`2>&1` is the only descriptor duplication this grammar has")
            }
            Self::IoNumber => f.write_str("only standard error may be redirected by number"),
            Self::NamedHome => {
                f.write_str("`~` is understood on its own or before a `/`, and not otherwise")
            }
            Self::Unclosed(c) => write!(f, "`{c}` is never closed"),
            Self::AssignmentValue => f.write_str(
                "an assignment's value must be literal text, so that the plan shows what the program will see. In bypass mode only, `NAME=$VAR cmd`, `NAME=${VAR} cmd` and `NAME=\"$(cmd)\" cmd` are accepted in the assignment prefix in front of a program, and nowhere else",
            ),
            Self::WithheldVariable(name) => write!(
                f,
                "`{name}` is withheld from the programs this agent starts, so its value cannot be put in a command's environment"
            ),
            Self::TooMany { found, cap } => write_too_many(f, *found, *cap),
            Self::TooManyMatched { cap } => write_too_many_matched(f, *cap),
            Self::TooDeep { cap } => write_too_deep(f, *cap),
            Self::NameNotText => write_name_not_text(f),
            Self::HomeNotText => f.write_str(
                "stands for this user's home directory, and that path is not valid UTF-8, so no operand could stand for it. Write the path out instead of `~`",
            ),
            Self::NoHome => f.write_str("this user has no home directory to stand for"),
            Self::NotOneProgram => f.write_str(
                "a step's program has to be one named thing, so that the plan can say what will run. A program worked out from what is on disk is a program that changes when the tree does",
            ),
            Self::NotOneProgramAfter(separator) => write!(
                f,
                "a step's program has to be one named thing, so that the plan can say what will run. A program worked out from what is on disk is a program that changes when the tree does. The unquoted `{separator}` written directly before it ends the previous command and starts this one. Where you mean the character as text, as in a `--format` argument, quote the whole argument"
            ),
            Self::NotFound => f.write_str(
                "is not a program that could be found. `$PATH` decides what a bare name means, and nothing on it matches",
            ),
            Self::NotFoundAfter(separator) => write!(
                f,
                "is not a program that could be found. `$PATH` decides what a bare name means, and nothing on it matches. The unquoted `{separator}` written directly before it ends the previous command and starts this one. Where you mean the character as text, as in a `--format` argument, quote the whole argument"
            ),
            Self::NotAtPath => f.write_str(
                "is not a program that could be found: nothing runnable is at that path. Every program in a line is found before any step runs, so if an earlier step in this line creates it, run that step on its own first",
            ),
            Self::NotOnePath(operator) => write!(
                f,
                "an unquoted `{operator}` is a redirection, and a redirection has to name exactly one file. A destination worked out from what is on disk is a destination that moves when the tree does. Where you mean the character as text, as in a `--format` argument, quote the whole argument"
            ),
            Self::NoTarget(operator) => write!(
                f,
                "a redirection with no target: an unquoted `{operator}` is a redirection, and it has to be followed by the one file it names. Where you mean the character as text, as in a `--format` argument, quote the whole argument"
            ),
            Self::Interactive(alternative) => f.write_str(alternative),
            Self::Editor => f.write_str(EDITOR_WITH_EDIT_FILE),
            Self::TooManySteps { cap } => write!(
                f,
                "a line may hold at most {cap} commands. A plan longer than that is a prompt nobody reads"
            ),
            Self::TooNested { cap } => {
                write!(f, "groups may be nested at most {cap} deep")
            }
            Self::TooLong { cap, length } => f.write_str(&too_long(*length, *cap, true, true)),
            Self::Syntax(detail) => f.write_str(detail),
        }
    }
}

impl Refused {
    /// The refusal as the planner is told it, naming `edit_file` only where `editing_offered`
    /// says the turn's list holds it, `write_file` only where `writing_offered` does, and the
    /// assignment form only where `expansions` says the mode accepts it (CMDLINE-17). What a list
    /// that holds both, in a mode that refuses every expansion, reads is what `Display` writes.
    ///
    /// The assignment form is added to every refused variable or substitution under
    /// [`Expansions::Assignments`], wherever it stood in the line, so nothing about the line
    /// beyond the reason and the mode decides the text. The sentence names the forms accepted in
    /// that position, so a word refused where it already stands (`FOO=$1 prog`) is not sent back
    /// to the same shape.
    pub fn said(
        &self,
        editing_offered: bool,
        writing_offered: bool,
        expansions: Expansions,
    ) -> String {
        match self.reason {
            Reason::Editor if !editing_offered => self.told(EDITOR_WITHOUT_EDIT_FILE),
            Reason::TooLong { cap, length } => {
                self.told(&too_long(length, cap, editing_offered, writing_offered))
            }
            Reason::Variable | Reason::CommandSubstitution
                if expansions == Expansions::Assignments =>
            {
                format!("{self}. {ASSIGNMENT_IN_FRONT}")
            }
            _ => self.to_string(),
        }
    }

    /// `reason` after where the line was refused: the text and its offset, only the offset where
    /// the span holds no text, and neither for a line that is too long.
    fn told(&self, reason: &str) -> String {
        if matches!(self.reason, Reason::TooLong { .. }) {
            reason.to_string()
        } else if self.text.is_empty() {
            format!("at offset {}: {reason}", self.span.start)
        } else {
            format!("`{}` at offset {}: {reason}", self.text, self.span.start)
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.told(&self.reason.to_string()))
    }
}

/// The sentence for a line of `length` bytes, more than the `cap`, with the way to a file named
/// by the tools the turn's list holds.
fn too_long(length: usize, cap: usize, editing: bool, writing: bool) -> String {
    let route = match (writing, editing) {
        (true, true) => {
            "Write the script or text to a file with `write_file` or `edit_file` and run that file instead"
        }
        (true, false) => {
            "Write the script or text to a file with `write_file` and run that file instead"
        }
        (false, true) => {
            "Put the script or text in a file, for example by editing one with `edit_file`, and run that file instead"
        }
        (false, false) => {
            "Shorten the line, or put the script or text in a file that a program in the line reads or runs"
        }
    };
    format!("the line is {length} bytes, longer than the {cap} bytes a line may hold. {route}")
}

impl std::error::Error for Refused {}

/// Added to the refusal of a variable or a substitution in a mode that accepts them in an
/// assignment in front of a program. It names the forms accepted there, since the refused word
/// may already stand in that position in a form that is not one of them (`$1`, `${NAME:-x}`).
/// `env NAME=value prog` is not that position: after `env` the word is an argument, so the
/// sentence says to leave `env` out.
const ASSIGNMENT_IN_FRONT: &str = "In this mode the value of a `NAME=value` written directly in front of the program may hold `$NAME`, `${NAME}` or `$(cmd)`, as `NAME=\"$(cmd)\" prog`. No other form of variable is accepted there (`$1` and `${NAME:-default}` are refused too), and none is accepted anywhere else. After `env` the same word is an argument and not an assignment, so write the assignment in front of the program without `env`";

/// What to do instead of opening an editor, for a list that holds `edit_file`.
const EDITOR_WITH_EDIT_FILE: &str = "an editor needs a terminal. Use `edit_file`, or a program that takes what it needs on the command line";

/// The same, for a list that does not.
const EDITOR_WITHOUT_EDIT_FILE: &str =
    "an editor needs a terminal. Use a program that takes what it needs on the command line";

/// How many commands one line may hold.
///
/// A reader has to take the whole plan in before answering for it, and a plan with hundreds of
/// steps in it is a prompt that grants everything. It also bounds the tree, so neither compiling
/// nor running a line can recurse further than this.
pub const MAX_STEPS: usize = 64;

/// How deeply `( … )` may nest.
pub const MAX_NESTING: usize = 16;

/// How many bytes one line may hold.
///
/// The bounds below are counted against a line that has already been read, and reading is the one
/// cost with no ceiling of its own: a line of a million braces is not a command, and every bound
/// that makes a long line answerable is cheaper to apply to one that never gets read. Twice what
/// the widest line a run writes today carries leaves room for a payload that is meant as output
/// while a line past it is refused before any of the other bounds are paid for.
pub const MAX_LINE: usize = 8192;

/// Words that would put an interpreter back in the plan.
const INTERPRETERS: [&str; 5] = ["eval", "source", ".", "exec", "trap"];

/// Words that set the working directory or the environment of a shell. Each step is started on its
/// own, so a program of one of these names would either not exist or change nothing for the steps
/// after it. The call's `directory` argument and `NAME=value` in front of a program are the
/// spellings a plan has for them.
const SHELL_STATE: [&str; 4] = ["cd", "pushd", "popd", "export"];

/// Shell builtins that act on the shell running them and have no argument or prefix of a plan to
/// stand for them. A host may ship a program of one of these names (macOS has `/usr/bin/ulimit`)
/// that runs the builtin in a shell of its own and exits zero, so the stage would succeed and
/// change nothing for the steps after it. They are refused in every form, a read such as
/// `ulimit -a` included, so the answer does not depend on whether the host has such a program.
const SHELL_BUILTINS: [&str; 7] = [
    "ulimit", "umask", "unset", "alias", "unalias", "hash", "wait",
];

/// Reserved words that open a control structure.
const CONTROL_FLOW: [&str; 5] = ["if", "while", "for", "case", "function"];

/// Parse a command line.
///
/// Accepted, and nothing else:
///
/// - a simple command, `word...`
/// - a pipeline, `cmd | cmd`
/// - sequencing with `&&`, `||` and `;`
/// - grouping with `( … )`, for sequencing, with no subshell of its own
/// - quoting with `'…'`, `"…"` and `\`
/// - redirection with `>`, `>>`, `<`, `2>`, `2>>`, `2>&1` and `&>`, to a literal target
/// - globs, `*`, `?`, `[…]` and `**`, in operand position
/// - brace expansion, `{a,b}` and `{1..9}`
/// - a leading `~`
/// - per-command environment, `NAME=literal cmd`
///
/// Everything else is a [`Refused`], and a refusal yields no tree at all.
pub fn parse(line: &str) -> Result<Node, Refused> {
    parse_with(line, Expansions::Refused)
}

/// [`parse`], with `expansions` saying whether the assignment prefix may hold a value that is
/// worked out when its step starts. Everything outside that prefix is refused either way.
pub fn parse_with(line: &str, expansions: Expansions) -> Result<Node, Refused> {
    // Trailing space is not part of anything, and trimming only the end leaves every offset in
    // the line where a caller would find it.
    let line = line.trim_end();
    if line.is_empty() {
        return Err(refuse(
            line,
            Span::new(0, 0),
            Reason::Syntax("there is nothing to run"),
        ));
    }
    if line.len() > MAX_LINE {
        return Err(refuse(
            line,
            Span::new(MAX_LINE, MAX_LINE),
            Reason::TooLong {
                cap: MAX_LINE,
                length: line.len(),
            },
        ));
    }
    let tokens = Scan::new(line, expansions).tokens()?;
    let mut parser = Parser {
        line,
        tokens,
        at: 0,
        commands: 0,
        nesting: 0,
    };
    let node = parser.sequence()?;
    if let Some(token) = parser.peek() {
        return Err(Refused {
            span: token.span(),
            text: token.text(),
            reason: Reason::Syntax("nothing this could belong to"),
        });
    }
    Ok(node)
}

/// One indivisible piece of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Word(Word),
    Pipe(Span),
    AndIf(Span),
    OrIf(Span),
    Semi(Span),
    Open(Span),
    Close(Span),
    Redirect(Op, Span),
}

/// A redirection operator, before its target has been read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Out,
    OutAppend,
    In,
    Err,
    ErrAppend,
    Both,
    ErrToOut,
}

impl Op {
    /// How the operator is written in a line.
    fn text(self) -> &'static str {
        match self {
            Self::Out => ">",
            Self::OutAppend => ">>",
            Self::In => "<",
            Self::Err => "2>",
            Self::ErrAppend => "2>>",
            Self::Both => "&>",
            Self::ErrToOut => "2>&1",
        }
    }
}

impl Tok {
    fn span(&self) -> Span {
        match self {
            Self::Word(word) => word.span,
            Self::Pipe(span)
            | Self::AndIf(span)
            | Self::OrIf(span)
            | Self::Semi(span)
            | Self::Open(span)
            | Self::Close(span)
            | Self::Redirect(_, span) => *span,
        }
    }

    /// How the token reads in an error, which is the operator itself or the word's own spelling.
    fn text(&self) -> String {
        match self {
            Self::Word(word) => word.literal().unwrap_or_else(|| "a pattern".to_string()),
            Self::Pipe(_) => "|".to_string(),
            Self::AndIf(_) => "&&".to_string(),
            Self::OrIf(_) => "||".to_string(),
            Self::Semi(_) => ";".to_string(),
            Self::Open(_) => "(".to_string(),
            Self::Close(_) => ")".to_string(),
            Self::Redirect(op, _) => op.text().to_string(),
        }
    }
}

/// Build a refusal, taking the offending text out of the line.
fn refuse(line: &str, span: Span, reason: Reason) -> Refused {
    Refused {
        span,
        text: line
            .get(span.start..span.end)
            .unwrap_or_default()
            .to_string(),
        reason,
    }
}

/// The text a run of pieces is, where they are all text.
fn literal_of(pieces: &[Piece]) -> Option<String> {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => out.push_str(text),
            _ => return None,
        }
    }
    Some(out)
}

/// Whether an unquoted character ends the word being scanned.
fn ends_word(c: char) -> bool {
    c.is_whitespace() || matches!(c, '|' | '&' | ';' | '(' | ')' | '<' | '>')
}

/// Whether `name` may stand to the left of a `=` in a per-command assignment.
fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The name and value pieces of `word`, where it has the shape of an assignment.
///
/// The value is returned unjudged: a value that is not literal text is a refusal rather than an
/// ordinary word, so the caller reports it instead of quietly running a different command.
fn split_assignment(word: &Word) -> Option<(String, Vec<Piece>)> {
    let Some(Piece::Text(first)) = word.pieces.first() else {
        return None;
    };
    let at = first.find('=')?;
    let name = &first[..at];
    if !is_name(name) {
        return None;
    }
    let mut value = Vec::new();
    let rest = &first[at + 1..];
    if !rest.is_empty() {
        value.push(Piece::Text(rest.to_string()));
    }
    value.extend(word.pieces[1..].iter().cloned());
    Some((name.to_string(), value))
}

/// Turning the line into tokens.
///
/// Quoting is resolved here rather than left for a later pass, because it is what decides whether
/// a character is syntax or text and every judgement after this depends on the answer.
struct Scan<'a> {
    line: &'a str,
    chars: Vec<(usize, char)>,
    at: usize,
    expansions: Expansions,
    /// Whether the word being scanned is a `NAME=value` in the assignment prefix of a command,
    /// the one place a value may be worked out at spawn. Only ever set under
    /// [`Expansions::Assignments`].
    assign_word: bool,
    /// How deep inside `{ … }` the scan is, which is what stops one brace from costing more than
    /// the line it is in.
    brace_depth: usize,
    /// Braces already read as far as they go, one bit per depth per position. An outer brace that
    /// gives up on its own reading meets the same `{` again as text, and reading it again there is
    /// what let a line that offered nothing cost the product of its braces.
    failed_braces: Vec<u64>,
}

impl<'a> Scan<'a> {
    fn new(line: &'a str, expansions: Expansions) -> Self {
        Self {
            chars: line.char_indices().collect(),
            failed_braces: vec![0; line.char_indices().count()],
            brace_depth: 0,
            at: 0,
            expansions,
            assign_word: false,
            line,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).map(|(_, c)| *c)
    }

    fn ahead(&self, n: usize) -> Option<char> {
        self.chars.get(self.at + n).map(|(_, c)| *c)
    }

    /// The byte offset of the character about to be read, or the end of the line.
    fn offset(&self) -> usize {
        self.chars
            .get(self.at)
            .map_or(self.line.len(), |(index, _)| *index)
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek();
        if next.is_some() {
            self.at += 1;
            #[cfg(test)]
            counted::read();
        }
        next
    }

    fn refuse(&self, span: Span, reason: Reason) -> Refused {
        refuse(self.line, span, reason)
    }

    fn tokens(mut self) -> Result<Vec<Tok>, Refused> {
        let mut out = Vec::new();
        // Whether every word since the last separator has been an assignment, which is where a
        // value may be computed, and whether the next word is a redirection's target.
        let mut prefix = true;
        let mut target = false;
        loop {
            // Every whitespace `ends_word` counts separates words here too, line breaks aside:
            // those are refused just below, as more than one line. A backslash before a line
            // break is no break at all: a shell removes both and reads the lines as one.
            loop {
                match self.peek() {
                    Some(c) if c.is_whitespace() && !matches!(c, '\n' | '\r') => {
                        self.bump();
                    }
                    Some('\\') if self.ahead(1) == Some('\n') => {
                        self.bump();
                        self.bump();
                    }
                    _ => break,
                }
            }
            let start = self.offset();
            let Some(c) = self.peek() else { break };
            let single = Span::new(start, start + c.len_utf8());
            let before = out.len();
            match c {
                // A line, not a script. A newline in a shell separates commands, and admitting it
                // would mean the thing being endorsed is no longer one line long.
                '\n' | '\r' => {
                    return Err(self.refuse(single, Reason::Syntax("a command line is one line")));
                }
                '|' => {
                    self.bump();
                    if self.peek() == Some('|') {
                        self.bump();
                        out.push(Tok::OrIf(Span::new(start, self.offset())));
                    } else {
                        out.push(Tok::Pipe(single));
                    }
                }
                '&' => {
                    self.bump();
                    match self.peek() {
                        Some('&') => {
                            self.bump();
                            out.push(Tok::AndIf(Span::new(start, self.offset())));
                        }
                        Some('>') => {
                            self.bump();
                            out.push(Tok::Redirect(Op::Both, Span::new(start, self.offset())));
                        }
                        _ => return Err(self.refuse(single, Reason::Background)),
                    }
                }
                ';' => {
                    self.bump();
                    out.push(Tok::Semi(single));
                }
                '(' => {
                    self.bump();
                    out.push(Tok::Open(single));
                }
                ')' => {
                    self.bump();
                    out.push(Tok::Close(single));
                }
                '<' => {
                    self.bump();
                    match self.peek() {
                        Some('<') => {
                            self.bump();
                            if self.peek() == Some('<') {
                                self.bump();
                            }
                            return Err(
                                self.refuse(Span::new(start, self.offset()), Reason::HereDocument)
                            );
                        }
                        Some('(') => {
                            self.bump();
                            return Err(self.refuse(
                                Span::new(start, self.offset()),
                                Reason::ProcessSubstitution,
                            ));
                        }
                        _ => out.push(Tok::Redirect(Op::In, single)),
                    }
                }
                '>' => {
                    self.bump();
                    match self.peek() {
                        Some('>') => {
                            self.bump();
                            out.push(Tok::Redirect(
                                Op::OutAppend,
                                Span::new(start, self.offset()),
                            ));
                        }
                        Some('(') => {
                            self.bump();
                            return Err(self.refuse(
                                Span::new(start, self.offset()),
                                Reason::ProcessSubstitution,
                            ));
                        }
                        Some('&') => {
                            self.bump();
                            return Err(
                                self.refuse(Span::new(start, self.offset()), Reason::Descriptor)
                            );
                        }
                        _ => out.push(Tok::Redirect(Op::Out, single)),
                    }
                }
                // A digit run touching a `<` or a `>` is a redirection's descriptor rather than
                // the start of a word, which is the one place a digit is syntax.
                c if c.is_ascii_digit() && self.is_io_number() => {
                    let token = self.io_redirect(start)?;
                    out.push(token);
                }
                _ => {
                    let shaped = self.starts_assignment();
                    self.assign_word =
                        self.expansions == Expansions::Assignments && prefix && !target && shaped;
                    let word = self.word();
                    self.assign_word = false;
                    out.push(Tok::Word(word?));
                    if target {
                        target = false;
                    } else {
                        prefix = prefix && shaped;
                    }
                }
            }
            if out.len() > before {
                match out.last() {
                    Some(
                        Tok::Pipe(_) | Tok::AndIf(_) | Tok::OrIf(_) | Tok::Semi(_) | Tok::Open(_),
                    ) => {
                        prefix = true;
                        target = false;
                    }
                    Some(Tok::Close(_)) => {
                        prefix = false;
                        target = false;
                    }
                    Some(Tok::Redirect(op, _)) => target = *op != Op::ErrToOut,
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    /// The offset ahead of the cursor, from `n`, past every backslash directly before a line break
    /// and that line break. A shell removes the pair before reading anything, so a lookahead that
    /// decides what a word is has to step over it too.
    fn past_joins(&self, mut n: usize) -> usize {
        while self.ahead(n) == Some('\\') && self.ahead(n + 1) == Some('\n') {
            n += 2;
        }
        n
    }

    /// Consume every backslash directly before a line break, and that line break, at the cursor.
    fn skip_joins(&mut self) {
        while self.peek() == Some('\\') && self.ahead(1) == Some('\n') {
            self.bump();
            self.bump();
        }
    }

    /// Whether the word at the cursor begins `NAME=`, as written, with nothing quoted in the name.
    /// A line continuation inside the name is not a character of it.
    fn starts_assignment(&self) -> bool {
        let mut n = self.past_joins(0);
        match self.ahead(n) {
            Some(c) if c.is_ascii_alphabetic() || c == '_' => n += 1,
            _ => return false,
        }
        loop {
            n = self.past_joins(n);
            if self
                .ahead(n)
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                n += 1;
            } else {
                break;
            }
        }
        self.ahead(n) == Some('=')
    }

    /// Whether the digits at the cursor are a redirection's descriptor. A line continuation between
    /// the digits, or between them and the operator, is not a character of the line.
    fn is_io_number(&self) -> bool {
        let mut ahead = 0;
        loop {
            ahead = self.past_joins(ahead);
            if self.ahead(ahead).is_some_and(|c| c.is_ascii_digit()) {
                ahead += 1;
            } else {
                break;
            }
        }
        matches!(self.ahead(ahead), Some('<' | '>'))
    }

    /// A redirection written with its descriptor, of which `2>`, `2>>` and `2>&1` are the whole set.
    fn io_redirect(&mut self, start: usize) -> Result<Tok, Refused> {
        let mut digits = String::new();
        loop {
            self.skip_joins();
            let Some(c) = self.peek().filter(char::is_ascii_digit) else {
                break;
            };
            digits.push(c);
            self.bump();
        }
        if digits != "2" || self.peek() != Some('>') {
            // Consumed so the span covers the operator the caller was reading, not the digits
            // alone, which on their own would read as an ordinary argument.
            self.bump();
            return Err(self.refuse(Span::new(start, self.offset()), Reason::IoNumber));
        }
        self.bump();
        match self.peek() {
            Some('>') => {
                self.bump();
                Ok(Tok::Redirect(
                    Op::ErrAppend,
                    Span::new(start, self.offset()),
                ))
            }
            Some('&') => {
                self.bump();
                if self.peek() == Some('1') {
                    self.bump();
                    return Ok(Tok::Redirect(Op::ErrToOut, Span::new(start, self.offset())));
                }
                Err(self.refuse(Span::new(start, self.offset()), Reason::Descriptor))
            }
            _ => Ok(Tok::Redirect(Op::Err, Span::new(start, self.offset()))),
        }
    }

    /// One word, with quoting resolved and patterns kept apart from text.
    fn word(&mut self) -> Result<Word, Refused> {
        let start = self.offset();
        let pieces = self.pieces(false)?;
        if self.offset() == start {
            // A word that read nothing cannot be, and letting one through would leave the scan
            // where it was, going round the same character forever.
            return Err(self.refuse(Span::new(start, start), Reason::Syntax("an empty word")));
        }
        Ok(Word {
            pieces,
            span: Span::new(start, self.offset()),
        })
    }

    /// The pieces of a word, stopping before whatever ends it.
    ///
    /// `in_brace` adds `,` and `}` to what ends it, which is how one alternative of a brace
    /// expression is read by the same code that reads a word.
    fn pieces(&mut self, in_brace: bool) -> Result<Vec<Piece>, Refused> {
        let mut pieces: Vec<Piece> = Vec::new();
        let mut text = String::new();
        let mut quoted = false;

        macro_rules! flush {
            () => {
                if !text.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut text)));
                }
            };
        }

        while let Some(c) = self.peek() {
            let start = self.offset();
            if ends_word(c) || (in_brace && matches!(c, ',' | '}')) {
                break;
            }
            match c {
                '\'' => {
                    quoted = true;
                    self.bump();
                    loop {
                        match self.bump() {
                            // A backslash is literal inside single quotes, so there is nothing to
                            // interpret and the run ends only at the next quote.
                            Some('\'') => break,
                            Some(c) => text.push(c),
                            None => {
                                return Err(self.refuse(
                                    Span::new(start, self.offset()),
                                    Reason::Unclosed('\''),
                                ));
                            }
                        }
                    }
                }
                '"' => {
                    quoted = true;
                    self.bump();
                    loop {
                        match self.peek() {
                            Some('"') => {
                                self.bump();
                                break;
                            }
                            // Expansion inside double quotes is still expansion, so the same
                            // refusal applies as outside them, except for the value of an
                            // assignment in front of a program where bypass mode allows it.
                            Some('$') if self.opens_expansion(true) => {
                                if let Some(piece) = self.assigned_expansion()? {
                                    flush!();
                                    pieces.push(piece);
                                    continue;
                                }
                                return Err(self.dollar());
                            }
                            Some('$') => {
                                text.push('$');
                                self.bump();
                            }
                            Some('`') => return Err(self.backtick()),
                            Some('\\') => {
                                self.bump();
                                match self.bump() {
                                    // A backslash before a line break joins the lines, which is
                                    // what a shell does inside double quotes.
                                    Some('\n') => {}
                                    Some(c @ ('"' | '\\' | '$' | '`')) => text.push(c),
                                    // A backslash before anything else is a backslash, which is
                                    // what a shell does inside double quotes.
                                    Some(c) => {
                                        text.push('\\');
                                        text.push(c);
                                    }
                                    None => {
                                        return Err(self.refuse(
                                            Span::new(start, self.offset()),
                                            Reason::Unclosed('"'),
                                        ));
                                    }
                                }
                            }
                            Some(c) => {
                                text.push(c);
                                self.bump();
                            }
                            None => {
                                return Err(self.refuse(
                                    Span::new(start, self.offset()),
                                    Reason::Unclosed('"'),
                                ));
                            }
                        }
                    }
                }
                '\\' => {
                    self.bump();
                    match self.bump() {
                        // A backslash before a line break joins the lines and leaves nothing in
                        // the word, as in a shell.
                        Some('\n') => {}
                        Some(c) => text.push(c),
                        None => {
                            return Err(self.refuse(
                                Span::new(start, self.offset()),
                                Reason::Syntax("a `\\` with nothing after it"),
                            ));
                        }
                    }
                }
                '$' if self.opens_expansion(false) => {
                    if let Some(piece) = self.assigned_expansion()? {
                        flush!();
                        pieces.push(piece);
                        continue;
                    }
                    return Err(self.dollar());
                }
                '$' => {
                    text.push('$');
                    self.bump();
                }
                '`' => return Err(self.backtick()),
                '!' => {
                    self.bump();
                    return Err(
                        self.refuse(Span::new(start, self.offset()), Reason::HistoryExpansion)
                    );
                }
                '*' => {
                    flush!();
                    let mut stars = 0;
                    while self.peek() == Some('*') {
                        self.bump();
                        stars += 1;
                    }
                    pieces.push(if stars > 1 { Piece::Tree } else { Piece::Any });
                }
                '?' => {
                    flush!();
                    self.bump();
                    pieces.push(Piece::One);
                }
                '[' => match self.class() {
                    Some(class) => {
                        flush!();
                        pieces.push(class);
                    }
                    // A bracket that opens nothing is a bracket, which is what a shell makes of
                    // it. There is one reading, so this is not a guess.
                    None => {
                        text.push('[');
                        self.bump();
                    }
                },
                '{' => match self.braces()? {
                    Some(braces) => {
                        flush!();
                        pieces.push(braces);
                    }
                    None => {
                        text.push('{');
                        self.bump();
                    }
                },
                '~' if pieces.is_empty() && text.is_empty() => {
                    self.bump();
                    self.skip_joins();
                    match self.peek() {
                        None | Some('/') => pieces.push(Piece::Home),
                        Some(c) if ends_word(c) => pieces.push(Piece::Home),
                        Some(c) => {
                            let end = self.offset() + c.len_utf8();
                            return Err(self.refuse(Span::new(start, end), Reason::NamedHome));
                        }
                    }
                }
                c => {
                    text.push(c);
                    self.bump();
                }
            }
        }

        flush!();
        // `''` is a real, empty argument, and it must not vanish: a command given one and a
        // command given none are different commands.
        if pieces.is_empty() && quoted {
            pieces.push(Piece::Text(String::new()));
        }
        Ok(pieces)
    }

    /// The `$NAME`, `${NAME}` or `$(source)` at the cursor, where the word is the value of an
    /// assignment in front of a program and the line was compiled to allow it. The cursor is left
    /// after it. `None` leaves the cursor where it was, and the caller refuses the `$` as ever.
    ///
    /// Only a plain name or a brace holding exactly one, and a single-parenthesis substitution:
    /// `$1`, `${X:-y}`, `${#X}`, `$((…))` and the rest are not this and stay refused.
    fn assigned_expansion(&mut self) -> Result<Option<Piece>, Refused> {
        if !self.assign_word || self.expansions != Expansions::Assignments {
            return Ok(None);
        }
        // A shell removes a line continuation before it reads the name, so `$HO\<newline>ME` is
        // `$HOME`. The name is built without the pairs, and the offset returned is past them.
        let name_at = |scan: &Self, from: usize| {
            let mut n = scan.past_joins(from);
            if !scan
                .ahead(n)
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            {
                return None;
            }
            let mut name = String::new();
            while let Some(c) = scan
                .ahead(n)
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                name.push(c);
                n = scan.past_joins(n + 1);
            }
            Some((name, n))
        };
        let first = self.past_joins(1);
        match self.ahead(first) {
            Some('{') => {
                let Some((name, n)) = name_at(self, first + 1) else {
                    return Ok(None);
                };
                if self.ahead(n) != Some('}') {
                    return Ok(None);
                }
                self.at += n + 1;
                Ok(Some(Piece::Variable(name)))
            }
            Some('(') if self.ahead(self.past_joins(first + 1)) != Some('(') => {
                let start = self.offset();
                self.at += first + 1;
                let from = self.offset();
                let mut depth = 1usize;
                loop {
                    let at = self.offset();
                    match self.bump() {
                        None => {
                            return Err(
                                self.refuse(Span::new(start, self.offset()), Reason::Unclosed('('))
                            );
                        }
                        Some('\\') => {
                            self.bump();
                        }
                        Some(quote @ ('\'' | '"')) => loop {
                            match self.bump() {
                                None => {
                                    return Err(self.refuse(
                                        Span::new(start, self.offset()),
                                        Reason::Unclosed(quote),
                                    ));
                                }
                                Some('\\') if quote == '"' => {
                                    self.bump();
                                }
                                Some(c) if c == quote => break,
                                Some(_) => {}
                            }
                        },
                        Some('(') => depth += 1,
                        Some(')') => {
                            depth -= 1;
                            if depth == 0 {
                                let source =
                                    self.line.get(from..at).unwrap_or_default().to_string();
                                return Ok(Some(Piece::Substitution {
                                    source,
                                    offset: from,
                                }));
                            }
                        }
                        Some(_) => {}
                    }
                }
            }
            _ => match name_at(self, first) {
                Some((name, n)) => {
                    self.at += n;
                    Ok(Some(Piece::Variable(name)))
                }
                None => Ok(None),
            },
        }
    }

    /// Whether the `$` at the cursor begins an expansion, as a POSIX shell reads it.
    ///
    /// A `$` followed by anything else, or by nothing, is an ordinary character and nothing is
    /// computed, so `grep -E "x$"` passes the anchor through. `$'…'` and `$"…"` are quoting forms
    /// outside double quotes, so they stay refused there; inside double quotes the quote after a
    /// `$` is just text (or the end of the string).
    fn opens_expansion(&self, in_double_quotes: bool) -> bool {
        // A shell removes a line continuation before it reads the `$`, so `$\<newline>HOME` is
        // `$HOME`.
        match self.ahead(self.past_joins(1)) {
            Some(c)
                if c.is_alphanumeric()
                    || matches!(c, '_' | '{' | '(' | '@' | '*' | '#' | '?' | '-' | '$' | '!') =>
            {
                true
            }
            Some('\'' | '"') => !in_double_quotes,
            _ => false,
        }
    }

    /// A refusal for the `$` at the cursor, naming what it opened.
    fn dollar(&mut self) -> Refused {
        let start = self.offset();
        let first = self.past_joins(1);
        let reason = match (self.ahead(first), self.ahead(self.past_joins(first + 1))) {
            (Some('('), Some('(')) => Reason::Arithmetic,
            (Some('('), _) => Reason::CommandSubstitution,
            (Some('?'), _) => Reason::ExitStatus,
            (Some('$' | '@' | '*' | '#' | '-' | '!'), _) => Reason::SpecialParameter,
            (Some('\'' | '"'), _) => Reason::DollarQuote,
            _ => Reason::Variable,
        };
        self.bump();
        self.skip_joins();
        // The span covers the whole construct where it can be found, so the message points at
        // `${HOME}` rather than at a dollar sign the reader has to go looking for.
        match self.peek() {
            Some('(') => self.take_until(')'),
            Some('{') => self.take_until('}'),
            Some('?' | '$' | '@' | '*' | '#' | '-' | '!') => {
                self.bump();
            }
            Some(quote @ ('\'' | '"')) => self.take_quoted(quote),
            _ => {
                while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    self.bump();
                }
            }
        }
        self.refuse(Span::new(start, self.offset()), reason)
    }

    /// Consume a quoted text opening at the cursor, up to and including its closing quote, or to
    /// the end of the line. A backslash keeps the character after it inside the text, so an
    /// escaped quote does not end it.
    fn take_quoted(&mut self, quote: char) {
        self.bump();
        while let Some(c) = self.bump() {
            if c == '\\' {
                self.bump();
            } else if c == quote {
                break;
            }
        }
    }

    /// A refusal for the backtick at the cursor.
    fn backtick(&mut self) -> Refused {
        let start = self.offset();
        self.bump();
        self.take_until('`');
        self.refuse(Span::new(start, self.offset()), Reason::CommandSubstitution)
    }

    /// Consume up to and including `close`, or to the end of the line.
    ///
    /// Only ever used to widen a span that is already a refusal, so an unbalanced construct
    /// running to the end of the line is the right answer rather than a further error.
    fn take_until(&mut self, close: char) {
        while let Some(c) = self.bump() {
            if c == close {
                break;
            }
        }
    }

    /// A `[…]` class, or nothing where the bracket opens no class.
    fn class(&mut self) -> Option<Piece> {
        let save = self.at;
        self.bump();
        let mut body = String::new();
        // A leading `!` or `^` negates, and a `]` straight after either is the character itself.
        if matches!(self.peek(), Some('!' | '^')) {
            body.push(self.bump()?);
        }
        if self.peek() == Some(']') {
            body.push(self.bump()?);
        }
        loop {
            match self.peek() {
                Some(']') => {
                    self.bump();
                    return Some(Piece::Class(body));
                }
                Some('\\') => {
                    self.bump();
                    match self.bump() {
                        // A backslash before a line break joins the lines and leaves nothing in
                        // the class, as in a word.
                        Some('\n') => {}
                        Some(c) => body.push(c),
                        None => break,
                    }
                }
                // Nothing that would have ended the word can be inside the brackets, and neither
                // can anything that would have been refused: falling back to a literal bracket
                // leaves the refusal to the ordinary path.
                Some(c) if ends_word(c) || matches!(c, '$' | '`') => break,
                Some(c) => {
                    body.push(c);
                    self.bump();
                }
                None => break,
            }
        }
        self.at = save;
        None
    }

    /// A `{a,b}` or `{1..9}`, or nothing where the brace opens neither.
    ///
    /// A brace is read at most once at a depth, and a brace deeper than `(` may nest stands for
    /// itself the way an unclosed one does: the literal reading is the only one that can be paid
    /// for, and it is what a shell makes of the line too.
    fn braces(&mut self) -> Result<Option<Piece>, Refused> {
        let save = self.at;
        self.brace_depth += 1;
        let found = if self.brace_depth > MAX_NESTING
            || self.failed_braces[save] & (1 << self.brace_depth) != 0
        {
            Ok(None)
        } else {
            let found = self.brace_group();
            if matches!(found, Ok(None)) {
                self.failed_braces[save] |= 1 << self.brace_depth;
            }
            found
        };
        self.brace_depth -= 1;
        found
    }

    /// A `{a,b}` or `{1..9}`, or nothing where the brace opens neither.
    ///
    /// A refusal from inside the braces stands rather than becoming a fallback, because the
    /// literal reading would reach the same construct and refuse it there.
    fn brace_group(&mut self) -> Result<Option<Piece>, Refused> {
        let save = self.at;
        self.bump();
        let mut alternatives = Vec::new();
        loop {
            alternatives.push(self.pieces(true)?);
            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                Some('}') => {
                    self.bump();
                    break;
                }
                _ => {
                    self.at = save;
                    return Ok(None);
                }
            }
        }

        if alternatives.len() == 1 {
            let range = literal_of(&alternatives[0]).and_then(|body| parse_range(&body));
            if let Some(piece) = range {
                return Ok(Some(piece));
            }
            // `{}` and `{x}` stand for themselves in a shell, and a single alternative is not a
            // choice, so there is nothing to expand.
            self.at = save;
            return Ok(None);
        }
        Ok(Some(Piece::Alternatives(alternatives)))
    }
}

/// `1..9` as a range, where that is what it is.
fn parse_range(body: &str) -> Option<Piece> {
    let (from, to) = body.split_once("..")?;
    let low: i64 = from.parse().ok()?;
    let high: i64 = to.parse().ok()?;
    // Padded endpoints mean padded output, which is what a person writing `{01..12}` is asking
    // for. Anything unpadded is plain.
    let padded = |text: &str| text.trim_start_matches('-').starts_with('0') && text.len() > 1;
    let width = if padded(from) || padded(to) {
        from.len().max(to.len())
    } else {
        0
    };
    Some(Piece::Range {
        from: low,
        to: high,
        width,
    })
}

/// Turning tokens into a tree.
struct Parser<'a> {
    line: &'a str,
    tokens: Vec<Tok>,
    at: usize,
    /// How many commands have been read, so that a line cannot grow past what a plan may hold.
    commands: usize,
    /// How deep inside `( … )` the parser is, which is also how deep the tree can get.
    nesting: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.at)
    }

    fn refuse(&self, span: Span, reason: Reason) -> Refused {
        refuse(self.line, span, reason)
    }

    /// The refusal for a `(`, or a `)` that closes no group, written straight onto the end of an
    /// argument or a redirection's target, as in `--format=%h(%G?)`. Such a character is meant as
    /// part of that word, and quoting the word is the repair. One after a space could equally be an
    /// attempt at a group, and one after the program's own name a definition or a call, so those
    /// keep the general refusal.
    fn parenthesis_in_argument(&self, program: &Word) -> Option<Refused> {
        let Some(Tok::Word(word)) = self.at.checked_sub(1).and_then(|at| self.tokens.get(at))
        else {
            return None;
        };
        let next = self.peek()?;
        let character = match next {
            Tok::Open(_) => '(',
            Tok::Close(_) if self.nesting == 0 => ')',
            _ => return None,
        };
        (word.span.end == next.span().start && word.span != program.span)
            .then(|| self.refuse(next.span(), Reason::Parenthesis(character)))
    }

    /// The separator that started the command about to be read, where it is written directly onto
    /// the end of the word before it, as in `--format=%h|%an`. A separator after a space is a
    /// pipeline or a sequence the writer meant, and one with nothing before it is a syntax error,
    /// so those are not this.
    fn separator_glued_to_a_word(&self) -> Option<&'static str> {
        let separator = self.at.checked_sub(1).and_then(|at| self.tokens.get(at))?;
        let text = match separator {
            Tok::Pipe(_) => "|",
            Tok::OrIf(_) => "||",
            Tok::AndIf(_) => "&&",
            Tok::Semi(_) => ";",
            _ => return None,
        };
        let Some(Tok::Word(word)) = self.at.checked_sub(2).and_then(|at| self.tokens.get(at))
        else {
            return None;
        };
        (word.span.end == separator.span().start).then_some(text)
    }

    /// The end of the line, for a span pointing at something that is not there.
    fn tail(&self) -> Span {
        Span::new(self.line.len(), self.line.len())
    }

    /// `and_or (';' and_or)*`, with a trailing `;` allowed.
    fn sequence(&mut self) -> Result<Node, Refused> {
        let mut left = self.and_or()?;
        while matches!(self.peek(), Some(Tok::Semi(_))) {
            self.at += 1;
            if matches!(self.peek(), None | Some(Tok::Close(_))) {
                break;
            }
            let right = self.and_or()?;
            left = Node::Join {
                left: Box::new(left),
                joiner: Joiner::Then,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    /// `element (('&&' | '||') element)*`, binding tighter than `;` and to the left.
    fn and_or(&mut self) -> Result<Node, Refused> {
        let mut left = self.element()?;
        loop {
            let joiner = match self.peek() {
                Some(Tok::AndIf(_)) => Joiner::And,
                Some(Tok::OrIf(_)) => Joiner::Or,
                _ => break,
            };
            self.at += 1;
            let right = self.element()?;
            left = Node::Join {
                left: Box::new(left),
                joiner,
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    /// A group or a pipeline.
    ///
    /// A group holds a sequence and cannot itself be a pipeline stage, which is what "for
    /// sequencing only" means: there is no list whose output has to be piped somewhere, so
    /// nothing here needs a subshell to hold one.
    fn element(&mut self) -> Result<Node, Refused> {
        if let Some(Tok::Open(span)) = self.peek() {
            let span = *span;
            self.at += 1;
            self.nesting += 1;
            if self.nesting > MAX_NESTING {
                return Err(self.refuse(span, Reason::TooNested { cap: MAX_NESTING }));
            }
            let inner = self.sequence()?;
            self.nesting -= 1;
            if !matches!(self.peek(), Some(Tok::Close(_))) {
                return Err(self.refuse(span, Reason::Unclosed('(')));
            }
            self.at += 1;
            return Ok(Node::Group(Box::new(inner)));
        }
        self.pipeline()
    }

    /// `command ('|' command)*`.
    fn pipeline(&mut self) -> Result<Node, Refused> {
        let mut stages = vec![self.command()?];
        while matches!(self.peek(), Some(Tok::Pipe(_))) {
            self.at += 1;
            stages.push(self.command()?);
        }
        if stages.len() == 1 {
            return Ok(Node::Command(stages.swap_remove(0)));
        }
        Ok(Node::Pipeline(stages))
    }

    /// `assignment* (word | redirection)+`, with at least one word among them.
    fn command(&mut self) -> Result<Command, Refused> {
        let start = self.peek().map_or(self.line.len(), |tok| tok.span().start);
        self.commands += 1;
        if self.commands > MAX_STEPS {
            return Err(self.refuse(
                Span::new(start, start),
                Reason::TooManySteps { cap: MAX_STEPS },
            ));
        }
        let glued_after = self.separator_glued_to_a_word();
        let mut assignments = Vec::new();
        let mut words: Vec<Word> = Vec::new();
        let mut redirections = Vec::new();
        let mut end = start;

        loop {
            match self.peek() {
                Some(Tok::Word(word)) => {
                    let word = word.clone();
                    self.at += 1;
                    end = word.span.end;
                    // Only in front of the program. `env FOO=bar cmd` passes an argument to `env`
                    // and is not this.
                    if words.is_empty()
                        && let Some((name, value)) = split_assignment(&word)
                    {
                        let (value, computed) = match literal_of(&value) {
                            Some(value) => (value, None),
                            // Only a scan that allowed it holds a variable or a substitution,
                            // and only beside text and one another: a pattern, a brace or a `~`
                            // in the value is refused as it always was.
                            None if value.iter().all(|piece| {
                                matches!(
                                    piece,
                                    Piece::Text(_)
                                        | Piece::Variable(_)
                                        | Piece::Substitution { .. }
                                )
                            }) =>
                            {
                                (String::new(), Some(value))
                            }
                            None => {
                                return Err(self.refuse(word.span, Reason::AssignmentValue));
                            }
                        };
                        assignments.push(Assignment {
                            name,
                            value,
                            computed,
                            span: word.span,
                        });
                        continue;
                    }
                    words.push(word);
                }
                Some(Tok::Redirect(op, span)) => {
                    let (op, span) = (*op, *span);
                    self.at += 1;
                    end = span.end;
                    if op == Op::ErrToOut {
                        redirections.push(Redirection::StderrToStdout);
                        continue;
                    }
                    let Some(Tok::Word(target)) = self.peek() else {
                        return Err(self.refuse(span, Reason::NoTarget(op.text())));
                    };
                    let target = target.clone();
                    self.at += 1;
                    end = target.span.end;
                    redirections.push(match op {
                        Op::Out => Redirection::Stdout {
                            target,
                            append: false,
                        },
                        Op::OutAppend => Redirection::Stdout {
                            target,
                            append: true,
                        },
                        Op::In => Redirection::Stdin { target },
                        Op::Err => Redirection::Stderr {
                            target,
                            append: false,
                        },
                        Op::ErrAppend => Redirection::Stderr {
                            target,
                            append: true,
                        },
                        Op::Both | Op::ErrToOut => Redirection::Both { target },
                    });
                }
                _ => break,
            }
        }

        if words.is_empty() {
            let span = if end > start {
                Span::new(start, end)
            } else {
                self.tail()
            };
            let reason = if assignments.is_empty() {
                Reason::Syntax("a command with no program")
            } else {
                // Nothing carries over between calls, so an assignment on its own could only ever
                // have set something for a command that is not there.
                Reason::Syntax("an assignment with nothing to run")
            };
            return Err(self.refuse(span, reason));
        }

        let program = &words[0];
        if let Some(name) = program.literal() {
            if let Some(found) = INTERPRETERS.iter().find(|word| **word == name) {
                return Err(self.refuse(program.span, Reason::Interpreter(found)));
            }
            if let Some(found) = SHELL_STATE.iter().find(|word| **word == name) {
                return Err(self.refuse(program.span, Reason::ShellState(found)));
            }
            if let Some(found) = SHELL_BUILTINS.iter().find(|word| **word == name) {
                return Err(self.refuse(program.span, Reason::ShellBuiltin(found)));
            }
            if let Some(found) = CONTROL_FLOW.iter().find(|word| **word == name) {
                return Err(self.refuse(program.span, Reason::ControlFlow(found)));
            }
        }
        if let Some(refused) = self.parenthesis_in_argument(program) {
            return Err(refused);
        }

        Ok(Command {
            assignments,
            words,
            redirections,
            span: Span::new(start, end),
            glued_after,
        })
    }
}

/// How many arguments one word may stand for.
///
/// A prompt long enough that nobody reads it is a prompt that grants everything and asks nothing,
/// so the bound is what a person can still take in rather than what a machine can produce.
pub const MAX_ARGUMENTS: usize = 100;

/// How many directories working out one pattern may read.
///
/// `**` over a large tree is a walk, and a walk with no ceiling holds the turn open while nothing
/// is shown. Reaching this is a refusal naming the ceiling, never a partial answer: a plan built
/// from half a walk is a plan that does not match the line.
pub const MAX_DIRECTORIES: usize = 4096;

/// What one word stands for.
///
/// Braces multiply, `~` becomes a path, and a pattern becomes the files it matches, sorted. A word
/// with no pattern in it stands for itself and touches no filesystem, so a target that does not
/// exist yet is still an argument.
///
/// `directory` is where the command will run, which is what a relative pattern is relative to.
pub fn expand(word: &Word, directory: &Path, home: Option<&Path>) -> Result<Vec<String>, Refused> {
    Ok(expand_marked(word, directory, home)?
        .into_iter()
        .map(|(argument, _)| argument)
        .collect())
}

/// [`expand`], with each argument paired with whether a pattern produced it.
///
/// `true` for a word that came from an unquoted pattern: a name [`walk`] found, and the pattern
/// itself where it matched nothing and is passed through as written. A word with no pattern and an
/// option carrying its value are `false`. Decided from the shape of the word, never from whether
/// the walk matched or from the names it returned, so the mark does not depend on what a directory
/// holds ([CMDLINE-4]).
///
/// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
fn expand_marked(
    word: &Word,
    directory: &Path,
    home: Option<&Path>,
) -> Result<Vec<(String, bool)>, Refused> {
    let refused = |reason| Refused {
        span: word.span,
        text: render(&word.pieces),
        reason,
    };

    // A value worked out at spawn belongs to an assignment and to nothing a word can be expanded
    // for: no scan puts one anywhere else, and this is the stop if one ever arrives.
    if word
        .pieces
        .iter()
        .any(|piece| matches!(piece, Piece::Variable(_) | Piece::Substitution { .. }))
    {
        return Err(refused(Reason::AssignmentValue));
    }

    // Counted before anything is built, so the bound limits the work rather than only the answer.
    let count = alternative_count(&word.pieces);
    if count > MAX_ARGUMENTS {
        return Err(refused(Reason::TooMany {
            found: count,
            cap: MAX_ARGUMENTS,
        }));
    }

    let mut out = Vec::new();
    for candidate in alternatives(&word.pieces) {
        let candidate = resolve_home(&candidate, home).map_err(refused)?;
        if !candidate.iter().any(is_pattern) || is_option_value(&candidate) {
            // Nothing to work out, so nothing is read. `> out.txt` names a file that does not
            // exist yet, and a pattern-free word must not be judged against what is on disk.
            // An option's value is the program's to match, so `--include=*.md` is no more a list
            // of files than `--include=foo` is.
            out.push((render(&candidate), false));
            continue;
        }
        let matched = walk(directory, &candidate).map_err(refused)?;
        if matched.is_empty() {
            // As a shell without failglob does, so `find . -name *.md` reaches `find` as written
            // when no file here matches. The plan shows the word the program receives. It is
            // marked as a pattern's word all the same, so that whether a name exists where the
            // pattern points does not decide whether the proof of a read is refused.
            out.push((render(&candidate), true));
            continue;
        }
        out.extend(matched.into_iter().map(|name| (name, true)));
    }

    // What the patterns matched comes from directories nobody may have vouched for, and the
    // refusal is told to the planner, so it states the cap and no count ([CMDLINE-4]).
    if out.len() > MAX_ARGUMENTS {
        return Err(refused(Reason::TooManyMatched { cap: MAX_ARGUMENTS }));
    }
    Ok(out)
}

/// Whether a word is an option carrying its value, such as `--include=*.md`.
///
/// It starts with a dash and names the option before an `=` that comes ahead of any pattern. The
/// whole word then stands for itself and is never looked up, so a file in the working directory
/// cannot change what the program receives. `-*.md` and `*=x` have no such name and stay patterns.
fn is_option_value(pieces: &[Piece]) -> bool {
    let Some(Piece::Text(first)) = pieces.first() else {
        return false;
    };
    let Some(name) = first
        .strip_prefix('-')
        .and_then(|rest| rest.split_once('='))
    else {
        return false;
    };
    name.0.trim_start_matches('-').chars().next().is_some()
}

/// Whether a piece stands for something that has to be looked up on disk.
fn is_pattern(piece: &Piece) -> bool {
    match piece {
        Piece::Any | Piece::One | Piece::Tree | Piece::Class(_) => true,
        // A pattern nested in braces is still a pattern, and `{a*,b}` carries none at the top
        // level. Answering no here would leave the rules that turn on this held by the arity
        // check further down instead of by the rule that means to hold them.
        Piece::Alternatives(branches) => branches.iter().flatten().any(is_pattern),
        Piece::Text(_) | Piece::Range { .. } | Piece::Home => false,
        // Neither is looked up on disk; the compile refuses one outside an assignment before a
        // walk could be asked about it.
        Piece::Variable(_) | Piece::Substitution { .. } => false,
    }
}

/// A word's pieces as the pattern they were written as.
///
/// The spelling a refusal quotes back, and the text a pattern-free word simply is.
fn render(pieces: &[Piece]) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::Any => out.push('*'),
            Piece::One => out.push('?'),
            Piece::Tree => out.push_str("**"),
            Piece::Class(body) => {
                out.push('[');
                out.push_str(body);
                out.push(']');
            }
            Piece::Alternatives(options) => {
                out.push('{');
                for (index, option) in options.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&render(option));
                }
                out.push('}');
            }
            Piece::Range { from, to, width } => {
                out.push('{');
                out.push_str(&pad(*from, *width));
                out.push_str("..");
                out.push_str(&pad(*to, *width));
                out.push('}');
            }
            Piece::Home => out.push('~'),
            Piece::Variable(name) => {
                out.push_str("${");
                out.push_str(name);
                out.push('}');
            }
            Piece::Substitution { source, .. } => {
                out.push_str("$(");
                out.push_str(source);
                out.push(')');
            }
        }
    }
    out
}

/// `n` as text, zero-padded to `width` where a padded range asked for it.
fn pad(n: i64, width: usize) -> String {
    if width == 0 {
        return n.to_string();
    }
    let digits = n.unsigned_abs().to_string();
    let sign = if n < 0 { 1 } else { 0 };
    let zeros = width.saturating_sub(digits.len() + sign);
    format!(
        "{}{}{}",
        if n < 0 { "-" } else { "" },
        "0".repeat(zeros),
        digits
    )
}

/// How many words the braces in `pieces` multiply out to.
///
/// Saturating, because the answer to an absurd range is only ever used to refuse it.
fn alternative_count(pieces: &[Piece]) -> usize {
    let mut total = 1usize;
    for piece in pieces {
        let factor = match piece {
            Piece::Alternatives(options) => options
                .iter()
                .map(|option| alternative_count(option))
                .fold(0usize, usize::saturating_add),
            Piece::Range { from, to, .. } => usize::try_from(from.abs_diff(*to))
                .unwrap_or(usize::MAX)
                .saturating_add(1),
            _ => 1,
        };
        total = total.saturating_mul(factor);
    }
    total
}

/// The words the braces in `pieces` stand for, in the order a reader would write them.
fn alternatives(pieces: &[Piece]) -> Vec<Vec<Piece>> {
    let mut out: Vec<Vec<Piece>> = vec![Vec::new()];
    for piece in pieces {
        match piece {
            Piece::Alternatives(options) => {
                let mut next = Vec::new();
                for base in &out {
                    for option in options {
                        for tail in alternatives(option) {
                            let mut one = base.clone();
                            one.extend(tail);
                            next.push(one);
                        }
                    }
                }
                out = next;
            }
            Piece::Range { from, to, width } => {
                // A descending range counts down, which is what somebody writing `{9..1}` asked
                // for.
                let numbers: Vec<i64> = if from <= to {
                    (*from..=*to).collect()
                } else {
                    (*to..=*from).rev().collect()
                };
                let mut next = Vec::new();
                for base in &out {
                    for n in &numbers {
                        let mut one = base.clone();
                        one.push(Piece::Text(pad(*n, *width)));
                        next.push(one);
                    }
                }
                out = next;
            }
            other => {
                for one in &mut out {
                    one.push(other.clone());
                }
            }
        }
    }
    out
}

/// `pieces` with a leading `~` replaced by the home directory it stands for.
///
/// A word that does not stand for the home is returned as it is, and is not judged against the
/// home at all, so a home that cannot be an operand refuses only a `~` ([CMDLINE-4]).
///
/// `Err(Reason::NoHome)` where this user has no home directory. `Err(Reason::HomeNotText)` where
/// the home's path is not valid UTF-8: an operand is text end to end, and the lossy rendering of
/// the path is the spelling of another directory, so refusing is the only answer that names the
/// home on disk. Nothing is read to decide either one.
///
/// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
fn resolve_home(pieces: &[Piece], home: Option<&Path>) -> Result<Vec<Piece>, Reason> {
    if !pieces.first().is_some_and(|piece| *piece == Piece::Home) {
        return Ok(pieces.to_vec());
    }
    let home = home
        .ok_or(Reason::NoHome)?
        .to_str()
        .ok_or(Reason::HomeNotText)?;
    let mut out = vec![Piece::Text(home.to_string())];
    out.extend(pieces[1..].iter().cloned());
    Ok(out)
}

/// One `/`-separated part of a pattern.
enum Part {
    /// Text, matching one name exactly and needing no directory read.
    Name(String),
    /// A pattern, matched against the names in one directory.
    Pattern(Vec<Piece>),
    /// `**`, standing for any number of directories.
    Tree,
}

/// Split a pattern into the parts a walk takes one at a time.
///
/// Empty parts are dropped, so `src/` and `a//b` mean what a reader means by them. Whether the
/// pattern was absolute is the caller's to notice, since a leading `/` is one of those empties.
fn parts(pieces: &[Piece]) -> Vec<Part> {
    let mut out: Vec<Vec<Piece>> = Vec::new();
    let mut current: Vec<Piece> = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                for (index, segment) in text.split('/').enumerate() {
                    if index > 0 {
                        out.push(std::mem::take(&mut current));
                    }
                    if !segment.is_empty() {
                        current.push(Piece::Text(segment.to_string()));
                    }
                }
            }
            other => current.push(other.clone()),
        }
    }
    out.push(current);

    out.into_iter()
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.len() == 1 && part[0] == Piece::Tree {
                return Part::Tree;
            }
            match literal_of(&part) {
                Some(name) => Part::Name(name),
                None => Part::Pattern(part),
            }
        })
        .collect()
}

/// The paths `pieces` matches, sorted.
///
/// Iterative rather than recursive, so a `**` over a deep tree cannot exhaust the stack. Symlinks
/// are stepped over the way the tree walk steps over them, which also settles what a cycle does.
fn walk(directory: &Path, pieces: &[Piece]) -> Result<Vec<String>, Reason> {
    walk_listing(directory, pieces, &entries)
}

/// [`walk`], reading each directory through `list`, so that a test can give the walk names that
/// a file system of this host cannot hold.
fn walk_listing(
    directory: &Path,
    pieces: &[Piece],
    list: &dyn Fn(&Path) -> Vec<Entry>,
) -> Result<Vec<String>, Reason> {
    let absolute = matches!(pieces.first(), Some(Piece::Text(text)) if text.starts_with('/'));
    let parts = parts(pieces);
    let base: PathBuf = if absolute {
        PathBuf::from("/")
    } else {
        directory.to_path_buf()
    };

    let mut found: Vec<String> = Vec::new();
    let mut read = 0usize;
    let mut pending: Vec<(String, usize)> = vec![(String::new(), 0)];

    while let Some((relative, index)) = pending.pop() {
        if index == parts.len() {
            found.push(if absolute {
                format!("/{relative}")
            } else {
                relative
            });
            continue;
        }
        match &parts[index] {
            // A name is either there or it is not, so nothing is enumerated to find out.
            Part::Name(name) => {
                let next = extend(&relative, name);
                if base.join(&next).symlink_metadata().is_ok() {
                    pending.push((next, index + 1));
                }
            }
            Part::Tree => {
                read += 1;
                if read > MAX_DIRECTORIES {
                    return Err(Reason::TooDeep {
                        cap: MAX_DIRECTORIES,
                    });
                }
                // `**` stands for no directories as readily as for several, so the rest of the
                // pattern is tried here as well as below.
                pending.push((relative.clone(), index + 1));
                for Entry { name, is_dir } in list(&base.join(&relative)) {
                    let skipped = |name: &str| {
                        !is_dir
                            || name.starts_with('.')
                            || bravebot_filetype::is_ignored_directory(name)
                    };
                    match name {
                        Name::Text(name) if skipped(&name) => {}
                        Name::Text(name) => pending.push((extend(&relative, &name), index)),
                        // The walk would descend into a directory it cannot spell. Skipping it
                        // would leave out files the pattern stands for, and the line is refused.
                        Name::NotText(shown) if skipped(&shown) => {}
                        Name::NotText(_) => return Err(Reason::NameNotText),
                    }
                }
            }
            Part::Pattern(part) => {
                read += 1;
                if read > MAX_DIRECTORIES {
                    return Err(Reason::TooDeep {
                        cap: MAX_DIRECTORIES,
                    });
                }
                let last = index + 1 == parts.len();
                for Entry { name, is_dir } in list(&base.join(&relative)) {
                    let (Name::Text(text) | Name::NotText(text)) = &name;
                    if !matches_name(part, text) || (!last && !is_dir) {
                        continue;
                    }
                    match name {
                        Name::Text(name) => pending.push((extend(&relative, &name), index + 1)),
                        // The rendering decided that the pattern reaches this entry, and nothing
                        // of it is kept: no operand is made from it, and it is not dropped.
                        Name::NotText(_) => return Err(Reason::NameNotText),
                    }
                }
            }
        }
    }

    // Sorted so that the same line compiles to the same plan every time. An endorsement is bound
    // to the plan, and a plan whose argument order came out of a directory read would not be.
    found.sort();
    found.dedup();
    Ok(found)
}

/// `relative` with `name` on the end.
fn extend(relative: &str, name: &str) -> String {
    if relative.is_empty() {
        name.to_string()
    } else {
        format!("{relative}/{name}")
    }
}

/// A directory entry's name.
enum Name {
    /// A name that is valid UTF-8, exactly as it is on disk.
    Text(String),
    /// A name that is not valid UTF-8. The string is its lossy rendering and is only ever compared
    /// with a pattern to decide a refusal. It is never kept as an operand, because another file
    /// can be named with it ([PATH-001]).
    ///
    /// [PATH-001]: ../../../docs/best-practices/paths.md
    NotText(String),
}

/// One entry of a directory.
struct Entry {
    name: Name,
    is_dir: bool,
}

/// The entries in `directory`.
///
/// A symlink is neither a file nor a directory here, and is left out: following one would reach
/// outside the tree being walked, and a link to an ancestor would make the walk endless.
fn entries(directory: &Path) -> Vec<Entry> {
    let Ok(reading) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in reading.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        out.push(Entry {
            name: name_of(entry.file_name()),
            is_dir: kind.is_dir(),
        });
    }
    out
}

/// `name` as the walk holds it: its text where it is UTF-8, and otherwise marked as not text.
fn name_of(name: std::ffi::OsString) -> Name {
    match name.into_string() {
        Ok(text) => Name::Text(text),
        Err(bytes) => Name::NotText(bytes.to_string_lossy().into_owned()),
    }
}

/// Whether one directory entry's name matches one part of a pattern.
fn matches_name(part: &[Piece], name: &str) -> bool {
    // A name beginning with a dot is matched only by a pattern that writes the dot, which is the
    // rule a shell uses and the reason `*` does not sweep up `.git`.
    if name.starts_with('.')
        && !matches!(part.first(), Some(Piece::Text(text)) if text.starts_with('.'))
    {
        return false;
    }
    matches_atoms(&atoms(part), name)
}

/// One character's worth of a pattern.
enum Atom<'a> {
    Char(char),
    /// `?`
    One,
    /// `[…]`
    Class(&'a str),
    /// `*`, and `**` where one appears inside a name rather than as a whole part.
    Star,
}

fn atoms(part: &[Piece]) -> Vec<Atom<'_>> {
    let mut out = Vec::new();
    for piece in part {
        match piece {
            Piece::Text(text) => out.extend(text.chars().map(Atom::Char)),
            Piece::One => out.push(Atom::One),
            Piece::Any | Piece::Tree => out.push(Atom::Star),
            Piece::Class(body) => out.push(Atom::Class(body)),
            // Braces are gone before a pattern is walked, and a `~` is a path by then.
            Piece::Alternatives(_)
            | Piece::Range { .. }
            | Piece::Home
            | Piece::Variable(_)
            | Piece::Substitution { .. } => {}
        }
    }
    out
}

/// Whether `name` matches `atoms`.
///
/// One pass forward with a single remembered `*`, so the work is the name's length times the
/// pattern's and a hostile pattern costs nothing unusual. Patterns arrive through a turn, and a
/// backtracking matcher would turn one into a way to hold the turn open.
fn matches_atoms(atoms: &[Atom<'_>], name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let mut at = 0;
    let mut into = 0;
    let mut star: Option<(usize, usize)> = None;

    while into < name.len() {
        let matched = match atoms.get(at) {
            Some(Atom::Star) => {
                star = Some((at + 1, into));
                at += 1;
                continue;
            }
            Some(Atom::Char(c)) => *c == name[into],
            Some(Atom::One) => true,
            Some(Atom::Class(body)) => class_matches(body, name[into]),
            None => false,
        };
        if matched {
            at += 1;
            into += 1;
            continue;
        }
        // Give the remembered `*` one more character and carry on from there.
        match star {
            Some((resume, from)) => {
                at = resume;
                into = from + 1;
                star = Some((resume, from + 1));
            }
            None => return false,
        }
    }

    while matches!(atoms.get(at), Some(Atom::Star)) {
        at += 1;
    }
    at == atoms.len()
}

/// Whether `c` is in the bracket expression `body`.
fn class_matches(body: &str, c: char) -> bool {
    let (negated, body) = match body.strip_prefix(['!', '^']) {
        Some(rest) => (true, rest),
        None => (false, body),
    };
    let chars: Vec<char> = body.chars().collect();
    let mut at = 0;
    let mut hit = false;
    while at < chars.len() {
        if at + 2 < chars.len() && chars[at + 1] == '-' {
            if chars[at] <= c && c <= chars[at + 2] {
                hit = true;
            }
            at += 3;
        } else {
            if chars[at] == c {
                hit = true;
            }
            at += 1;
        }
    }
    hit != negated
}

/// What the rules say about one step, asked with the name the line used and its argv.
///
/// A parameter rather than something the compiler reaches for, because `bravebot-core` is where a
/// rule is decided and this module is the one that knows the argv. It is an argument rather than
/// an option so that a caller has to say what the rules are, which is where the ordering this
/// exists for gets decided; a caller answering that nothing is ruled on is saying there are no
/// rules, which is what a test holding no settings file says.
/// [`bravebot_core::policy::Policy::before_command_rules`] is what the run tool passes, and
/// `Policy::before_plan_rules` rules on the compiled plan afterwards whatever is passed here.
pub type Rules<'r> = dyn FnMut(&str, &[String]) -> Result<(), bravebot_core::policy::Denial> + 'r;

/// Compile `line` into the plan that would run it in `directory`.
///
/// Every branch is compiled, whether or not it would be reached, so that a person answering one
/// question has been shown everything the line could do. Anything the compiler cannot fully
/// resolve is a refusal, and a refusal yields no plan.
///
/// `rules` is consulted for each step as soon as the step's name and argv are known and before
/// the name is looked up, so a denied line is refused by the rule rather than by whatever `$PATH`
/// had to say about it (PERM-7). It is the same ordering the interactive check below already has,
/// and for the same reason: the answer does not depend on what happens to be installed on this
/// machine.
pub fn compile(
    line: &str,
    directory: &Path,
    home: Option<&Path>,
    rules: &mut Rules<'_>,
) -> Result<Plan, Stopped> {
    compile_with(line, directory, home, rules, Expansions::Refused)
}

/// [`compile`], with `expansions` saying whether the assignment prefix may hold a variable or a
/// substitution. Only bypass mode passes [`Expansions::Assignments`].
pub fn compile_with(
    line: &str,
    directory: &Path,
    home: Option<&Path>,
    rules: &mut Rules<'_>,
    expansions: Expansions,
) -> Result<Plan, Stopped> {
    let node = parse_with(line, expansions)?;
    let mut compiler = Compiler {
        directory,
        home,
        rules,
        writes: Vec::new(),
        reads: Vec::new(),
    };
    let steps = compiler.node(&node)?;
    Ok(Plan {
        line: line.trim_end().to_string(),
        directory: directory.to_path_buf(),
        steps,
        writes: compiler.writes,
        reads: compiler.reads,
        stdin: None,
    })
}

/// The plan as the planner is told it, which is what a person is shown with each operand put back
/// as the line wrote it.
///
/// A pattern in the line is replaced by the names it matched when the line is compiled, and those
/// names come out of a directory nobody may have vouched for, so a sentence addressed to the planner
/// cannot spell them ([CMDLINE-4]). The program is named by the path the planner typed and not the
/// file a link leads to, for the same reason (RUN-2): where the name the line used is a relative
/// path, [`Plan::directory`] is where it landed and `told_directory` is the planner's own spelling
/// of that directory, `None` at the root, so the program word is respelled under `told_directory`
/// and not under the landing, exactly as a redirection's target already is.
/// A plan whose steps this walk cannot pair with the line's commands is told as the line itself,
/// which is the planner's own text.
///
/// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
pub fn display_as_written(plan: &Plan, told_directory: Option<&str>) -> String {
    // The plan was compiled from this line, so a value worked out at spawn is there to be read
    // past, whichever mode compiled it. Nothing here runs it.
    let Ok(node) = parse_with(&plan.line, Expansions::Assignments) else {
        return plan.line.clone();
    };
    let mut written = Vec::new();
    let mut targets = Vec::new();
    operands_as_written(&node, &mut written, &mut targets);
    plan.steps
        .display_with_operands(&written, &targets, &plan.directory, told_directory)
        .unwrap_or_else(|| plan.line.clone())
}

/// The plan with each pattern in the line left as the line wrote it, in place of the names it
/// matched, for a question about what the line could do that must not turn on a directory listing.
///
/// A word with no pattern stands for what it expands to, which reads nothing from disk. A plan
/// whose steps this walk cannot pair with the line's commands comes back as `None`, and the caller
/// answers for a plan nothing is known about. Not a plan to run.
pub fn plan_as_written(plan: &Plan, home: Option<&Path>) -> Option<Plan> {
    let node = parse_with(&plan.line, Expansions::Assignments).ok()?;
    let mut written = Vec::new();
    unexpanded_operands(&node, &plan.directory, home, &mut written)?;
    Some(Plan {
        steps: plan.steps.with_operands(&written)?,
        ..plan.clone()
    })
}

/// Each command's operands with a pattern kept as written, in the order the compiler builds its
/// steps. `None` where a word cannot be expanded.
fn unexpanded_operands(
    node: &Node,
    directory: &Path,
    home: Option<&Path>,
    out: &mut Vec<Vec<String>>,
) -> Option<()> {
    let command = |command: &Command, out: &mut Vec<Vec<String>>| -> Option<()> {
        let mut operands = Vec::new();
        for word in &command.words[1..] {
            match word.pieces.iter().any(is_pattern) {
                true => operands.push(render(&word.pieces)),
                false => operands.extend(expand(word, directory, home).ok()?),
            }
        }
        out.push(operands);
        Some(())
    };
    match node {
        Node::Command(one) => command(one, out),
        Node::Pipeline(commands) => commands.iter().try_for_each(|one| command(one, out)),
        Node::Join { left, right, .. } => {
            unexpanded_operands(left, directory, home, out)?;
            unexpanded_operands(right, directory, home, out)
        }
        Node::Group(inner) => unexpanded_operands(inner, directory, home, out),
    }
}

/// Each command's operands, and the files its redirections name, as the line spelled them, in the
/// order the compiler builds its steps. A redirection that names no file adds nothing to the second
/// list.
fn operands_as_written(node: &Node, out: &mut Vec<Vec<String>>, targets: &mut Vec<Vec<String>>) {
    let command =
        |command: &Command, out: &mut Vec<Vec<String>>, targets: &mut Vec<Vec<String>>| {
            out.push(
                command.words[1..]
                    .iter()
                    .map(|word| match word.pieces.iter().any(is_pattern) {
                        true => render(&word.pieces),
                        false => bravebot_core::command::quoted(&render(&word.pieces)),
                    })
                    .collect(),
            );
            targets.push(
                command
                    .redirections
                    .iter()
                    .filter_map(|redirection| match redirection {
                        Redirection::Stdout { target, .. }
                        | Redirection::Stdin { target }
                        | Redirection::Stderr { target, .. }
                        | Redirection::Both { target } => Some(target),
                        Redirection::StderrToStdout => None,
                    })
                    .map(|target| bravebot_core::command::quoted(&render(&target.pieces)))
                    .collect(),
            );
        };
    match node {
        Node::Command(one) => command(one, out, targets),
        Node::Pipeline(commands) => commands.iter().for_each(|one| command(one, out, targets)),
        Node::Join { left, right, .. } => {
            operands_as_written(left, out, targets);
            operands_as_written(right, out, targets);
        }
        Node::Group(inner) => operands_as_written(inner, out, targets),
    }
}

/// One compile in progress: where it runs, and what the plan has named so far.
struct Compiler<'a, 'r> {
    directory: &'a Path,
    home: Option<&'a Path>,
    rules: &'a mut Rules<'r>,
    writes: Vec<PathBuf>,
    reads: Vec<PathBuf>,
}

impl Compiler<'_, '_> {
    fn node(&mut self, node: &Node) -> Result<Steps, Stopped> {
        match node {
            Node::Command(command) => Ok(Steps::Pipeline(vec![self.step(command)?])),
            Node::Pipeline(commands) => {
                let mut steps = Vec::with_capacity(commands.len());
                for command in commands {
                    steps.push(self.step(command)?);
                }
                Ok(Steps::Pipeline(steps))
            }
            Node::Join {
                left,
                joiner,
                right,
            } => {
                let left = self.node(left)?;
                let right = self.node(right)?;
                Ok(Steps::Join {
                    left: Box::new(left),
                    joiner: *joiner,
                    right: Box::new(right),
                })
            }
            Node::Group(inner) => Ok(Steps::Group(Box::new(self.node(inner)?))),
        }
    }

    fn step(&mut self, command: &Command) -> Result<Step, Stopped> {
        let word = command.program();
        let one_program = || Refused {
            span: word.span,
            text: render(&word.pieces),
            // A separator written directly onto the end of the previous word is the likelier
            // cause, as in `--format=%h|%G?`, so the refusal names it and says to quote.
            reason: match command.glued_after {
                Some(separator) => Reason::NotOneProgramAfter(separator),
                None => Reason::NotOneProgram,
            },
        };
        // A pattern is refused even where it matches a single executable today, exactly as a
        // redirection target is: a program worked out from what is on disk is a program that
        // changes when the tree does.
        if word.pieces.iter().any(is_pattern) {
            return Err(one_program().into());
        }
        let expanded = expand(word, self.directory, self.home)?;
        let [program] = expanded.as_slice() else {
            return Err(one_program().into());
        };

        // Before the name is looked up, so that the answer does not depend on whether the editor
        // in question happens to be installed on this machine.
        if let Some(reason) = wants_a_terminal(program, command) {
            return Err(Refused {
                span: command.span,
                text: program.clone(),
                reason,
            }
            .into());
        }

        let mut args = Vec::new();
        let mut matched = Vec::new();
        for operand in &command.words[1..] {
            for (expanded, from_a_pattern) in expand_marked(operand, self.directory, self.home)? {
                // An operand naming the terminal device, judged after expansion so that a pattern
                // or a `~` working out to the device is caught as the plain spelling is. The
                // operand is quoted back rather than the program, since the program is usually an
                // ordinary one and the device is the word that has to change. Worded from the
                // operand the planner wrote, not the name a pattern matched in `/dev`, which
                // nobody vouched for (CMDLINE-4).
                if names_a_terminal(Path::new(&expanded)) {
                    return Err(Refused {
                        span: operand.span,
                        text: render(&operand.pieces),
                        reason: Reason::Interactive(TERMINAL_DEVICE),
                    }
                    .into());
                }
                args.push(expanded);
                matched.push(from_a_pattern);
            }
        }
        // Empty where no word came from a pattern, which is what a step built anywhere else
        // holds. A pattern that matched nothing is a word from a pattern, so it keeps the list.
        if !matched.contains(&true) {
            matched.clear();
        }

        // The argv is final here and the name has not been looked up yet, which is the one point
        // in the compile where the rules can be asked the question they are written about. A rule
        // names a line, so it needs the operands expanded; and PERM-7 puts its refusal before the
        // program is looked for, so it has to come before the lookup below. A line this refuses
        // never reaches `$PATH`, and the planner is told the rule rather than what this machine
        // happens to have installed.
        (self.rules)(program, &args).map_err(Stopped::Rule)?;

        // Which refusal is decided by the planner's own word, which is trusted: a path is looked
        // for where it points, so what `$PATH` holds says nothing about it.
        let crate::programs::Found {
            started_as,
            resolved,
        } = crate::programs::find(program, self.directory).ok_or_else(|| Refused {
            span: word.span,
            text: program.clone(),
            reason: if crate::programs::has_separator(program) {
                Reason::NotAtPath
            } else if let Some(separator) = command.glued_after {
                Reason::NotFoundAfter(separator)
            } else {
                Reason::NotFound
            },
        })?;

        let mut routes = Vec::new();
        for redirection in &command.redirections {
            routes.push(self.route(redirection)?);
        }

        // After the rules have judged the words the line wrote and the program is resolved, so the
        // option is part of the argv every later gate, key and prompt sees (CMDLINE-18).
        let hardened = puts_python_off_the_working_directory(&resolved, &args);
        if hardened {
            args.insert(0, bravebot_core::command::PYTHON_SAFE_PATH.to_string());
            if !matched.is_empty() {
                matched.insert(0, false);
            }
        }

        let mut environment = Vec::new();
        let mut expansions = Vec::new();
        for assignment in &command.assignments {
            match &assignment.computed {
                None => environment.push((assignment.name.clone(), assignment.value.clone())),
                Some(pieces) => expansions.push(self.expansion(assignment, pieces)?),
            }
        }

        Ok(Step {
            program: program.clone(),
            resolved,
            started_as,
            args,
            hardened,
            matched,
            environment,
            expansions,
            routes,
        })
    }

    /// An assignment whose value is worked out when its step starts, as its source.
    ///
    /// A variable the run withholds from programs is refused here, by name. A substitution is
    /// parsed and compiled as any line is, with its own redirections, rules and program lookup, and
    /// with expansions refused so that one inside it is the refusal it always was. Its steps run
    /// before the step that uses it. Nothing here reads a variable or runs anything.
    fn expansion(
        &mut self,
        assignment: &Assignment,
        pieces: &[Piece],
    ) -> Result<Expansion, Stopped> {
        let mut parts: Vec<ValuePart> = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Text(text) => match parts.last_mut() {
                    Some(ValuePart::Text(last)) => last.push_str(text),
                    _ => parts.push(ValuePart::Text(text.clone())),
                },
                Piece::Variable(name) => {
                    if bravebot_config::scrub::withheld()
                        .iter()
                        .any(|withheld| withheld.eq_ignore_ascii_case(name))
                    {
                        return Err(Refused {
                            span: assignment.span,
                            text: format!("${name}"),
                            reason: Reason::WithheldVariable(name.clone()),
                        }
                        .into());
                    }
                    parts.push(ValuePart::Variable(name.clone()));
                }
                Piece::Substitution { source, offset } => {
                    // The inner line's offsets are its own; the outer line's are what a reader can
                    // point at. That holds for a refusal compiling the inner line as much as for
                    // one parsing it.
                    let into_the_line = |inner: Refused| Refused {
                        span: Span::new(inner.span.start + offset, inner.span.end + offset),
                        ..inner
                    };
                    let node = parse_with(source, Expansions::Refused).map_err(into_the_line)?;
                    let steps = self.node(&node).map_err(|stopped| match stopped {
                        Stopped::Compile(inner) => Stopped::Compile(into_the_line(inner)),
                        rule @ Stopped::Rule(_) => rule,
                    })?;
                    parts.push(ValuePart::Substitution {
                        source: source.clone(),
                        steps: Box::new(steps),
                    });
                }
                _ => {
                    return Err(Refused {
                        span: assignment.span,
                        text: render(pieces),
                        reason: Reason::AssignmentValue,
                    }
                    .into());
                }
            }
        }
        Ok(Expansion {
            name: assignment.name.clone(),
            parts,
        })
    }

    /// One redirection, with its target recorded in the write set or the read set.
    fn route(&mut self, redirection: &Redirection) -> Result<Route, Refused> {
        Ok(match redirection {
            Redirection::Stdout { target, append } => Route::Stdout {
                path: self.writing(target, if *append { ">>" } else { ">" })?,
                append: *append,
            },
            Redirection::Stderr { target, append } => Route::Stderr {
                path: self.writing(target, if *append { "2>>" } else { "2>" })?,
                append: *append,
            },
            Redirection::Both { target } => Route::Both {
                path: self.writing(target, "&>")?,
            },
            Redirection::Stdin { target } => {
                let path = self.target(target, "<")?;
                self.reads.push(path.clone());
                Route::Stdin { path }
            }
            // A descriptor renamed touches no file, so there is nothing to put in either set and
            // nothing for a person to endorse beyond the step itself.
            Redirection::StderrToStdout => Route::StderrToStdout,
        })
    }

    fn writing(&mut self, target: &Word, operator: &'static str) -> Result<PathBuf, Refused> {
        let path = self.target(target, operator)?;
        // Discarding a stream writes no file, so there is no destination to confine or endorse.
        if !is_the_null_device(&path) {
            self.writes.push(path.clone());
        }
        Ok(path)
    }

    /// The one file a redirection names.
    ///
    /// A pattern is refused even where it happens to match a single file today. The plan has to
    /// say where the bytes go, and a destination worked out from what is on disk is a destination
    /// that changes when the tree does.
    fn target(&self, word: &Word, operator: &'static str) -> Result<PathBuf, Refused> {
        let refused = || Refused {
            span: word.span,
            text: render(&word.pieces),
            reason: Reason::NotOnePath(operator),
        };
        if word.pieces.iter().any(is_pattern) {
            return Err(refused());
        }
        let expanded = expand(word, self.directory, self.home)?;
        let [one] = expanded.as_slice() else {
            return Err(refused());
        };
        let path = Path::new(one);
        // The device keeps its spelling on Windows too, where `/dev/null` is not absolute.
        let path = if path.is_absolute() || is_the_null_device(path) {
            path.to_path_buf()
        } else {
            self.directory.join(path)
        };
        // A redirection is the other way a line reaches the terminal: reading from it takes the
        // person's keystrokes exactly as naming it as an operand would, and writing to it draws
        // over what they are reading.
        if names_a_terminal(&path) {
            return Err(Refused {
                span: word.span,
                text: render(&word.pieces),
                reason: Reason::Interactive(TERMINAL_DEVICE),
            });
        }
        Ok(path)
    }
}

/// Whether a step that starts `resolved` with `args` gets [`bravebot_core::command::PYTHON_SAFE_PATH`]
/// in front of its arguments (CMDLINE-18).
///
/// Decided from the name of the file the program resolved to and from the first argument the line
/// wrote, and from no byte of any file. The name is `python` followed by a version of 3.11 or later
/// (`python3.12`, `python3.13t`, `python4`), with `.exe` and `.com` read as the sandbox reads them.
/// A name that spells an earlier version is left alone, since those interpreters reject `-P` and the
/// line would fail where it ran before. A name that spells no version, or Python 3 with no minor
/// version (`python`, `python3`), is left alone as well: a link to an interpreter resolves to the versioned file, but a file with
/// that name is the interpreter itself, a stub or a shim, and which version it runs is not in the
/// name. A line whose first argument is already `-P` or `-I`, which implies it, is left as written.
fn puts_python_off_the_working_directory(resolved: &Path, args: &[String]) -> bool {
    let Some(name) = bravebot_sandbox::programs::program_name(resolved) else {
        return false;
    };
    let Some(version) = name.strip_prefix("python") else {
        return false;
    };
    let version = version.trim_end_matches(['t', 'd']);
    if !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    let mut parts = version.split('.');
    let supported = match (
        parts.next().map(str::parse::<u32>),
        parts.next().map(str::parse::<u32>),
    ) {
        (Some(Ok(major)), _) if major > 3 => true,
        (Some(Ok(3)), Some(Ok(minor))) => minor >= 11,
        _ => false,
    };
    supported && !matches!(args.first().map(String::as_str), Some("-P" | "-I"))
}

/// What to do instead, for an invocation that would want a terminal.
///
/// A convenience rather than a guarantee. Something interactive that is not named here reaches
/// the deadline and comes back with what it printed, which is the same outcome by a slower road,
/// so this list is allowed to be short and is not a safety property.
fn wants_a_terminal(program: &str, command: &Command) -> Option<Reason> {
    let name = Path::new(program)
        .file_name()?
        .to_string_lossy()
        .into_owned();
    let args: Vec<String> = command.words[1..]
        .iter()
        .filter_map(|word| word.literal())
        .collect();
    match name.as_str() {
        name if is_a_terminal_editor(name) => Some(Reason::Editor),
        "less" | "more" | "most" => Some(Reason::Interactive(
            "a pager needs a terminal. Narrow the output in the line instead, with `head`, `tail` or `sed -n`",
        )),
        "top" | "htop" | "btop" => Some(Reason::Interactive(
            "this draws over a terminal. Ask for one reading instead, such as `ps`",
        )),
        "git" => git_wants_a_terminal(&args, &command.assignments),
        _ => None,
    }
}

/// What to do instead of `git rebase -i`, naming each route that reaches the same result.
const INTERACTIVE_REBASE: &str = "`git rebase -i` opens an editor. Name the editor in the line: `GIT_SEQUENCE_EDITOR=<command> git rebase -i <base>`, where the command rewrites the todo file it is given. To fold fixup commits, run `git rebase --autosquash <base>` without `-i`. To change a commit's subject, commit `git commit --fixup=reword:<sha> -m <message>` and then run `git rebase --autosquash <base>`";

/// Whether `name` is a program that needs a terminal to edit a file.
fn is_a_terminal_editor(name: &str) -> bool {
    matches!(
        name,
        "vi" | "vim" | "nvim" | "emacs" | "nano" | "pico" | "ed" | "micro" | "helix" | "hx" | "kak"
    )
}

/// Whether a value given for an editor names one that runs without a terminal.
///
/// Empty names none, and so does a program of the list [`wants_a_terminal`] refuses on its own. The
/// value is the planner's own literal text; nothing on disk is read to decide.
fn names_an_editor_outright(value: &str) -> bool {
    let Some(program) = value.split_whitespace().next() else {
        return false;
    };
    Path::new(program)
        .file_name()
        .is_some_and(|name| !is_a_terminal_editor(&name.to_string_lossy()))
}

/// The editor settings a git line names outright: the value last assigned to each variable written
/// in front of it and the value last given to each key by `-c`.
struct GitEditors<'a> {
    assignments: &'a [Assignment],
    config: Vec<(&'a str, &'a str)>,
}

impl GitEditors<'_> {
    /// Whether the variable was assigned, and if so whether its last literal value names an
    /// editor. A value that is computed when the step starts is not one the plan shows, so it
    /// names none.
    fn variable(&self, name: &str) -> Option<bool> {
        self.assignments
            .iter()
            .rev()
            .find(|assignment| assignment.name == name)
            .map(|assignment| {
                assignment.computed.is_none() && names_an_editor_outright(&assignment.value)
            })
    }

    /// Whether `-c` set the key, and if so whether its last value names an editor. Git reads the
    /// key in either case.
    fn key(&self, key: &str) -> Option<bool> {
        self.config
            .iter()
            .rev()
            .find(|(given, _)| given.eq_ignore_ascii_case(key))
            .map(|(_, value)| names_an_editor_outright(value))
    }

    /// The editor of a commit message: the first setting given, in the order git reads them.
    fn message_editor(&self) -> bool {
        self.variable("GIT_EDITOR")
            .or_else(|| self.key("core.editor"))
            .unwrap_or(false)
    }

    /// The editor of the todo file of a rebase, which falls back to the editor of a message. A
    /// setting that is given and names nothing is the one git uses, so it is not skipped.
    fn todo_editor(&self) -> bool {
        self.variable("GIT_SEQUENCE_EDITOR")
            .or_else(|| self.key("sequence.editor"))
            .unwrap_or_else(|| self.message_editor())
    }
}

/// The subcommand of a git line and what `-c` set before it, skipping the options that take a value.
fn git_subcommand(args: &[String]) -> Option<(usize, Vec<(&str, &str)>)> {
    let mut config = Vec::new();
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        match arg.as_str() {
            "-c" => {
                let setting = args.get(at + 1)?;
                // A key with no `=` is a boolean true, which names no program.
                config.push(setting.split_once('=').unwrap_or((setting, "")));
                at += 2;
            }
            "-C" => at += 2,
            _ if arg.starts_with('-') => at += 1,
            _ => return Some((at, config)),
        }
    }
    None
}

fn git_wants_a_terminal(args: &[String], assignments: &[Assignment]) -> Option<Reason> {
    let (at, config) = git_subcommand(args)?;
    let editors = GitEditors {
        assignments,
        config,
    };
    let subcommand = &args[at];
    let args = &args[at + 1..];
    let has = |flags: &[&str]| args.iter().any(|arg| flags.contains(&arg.as_str()));
    match subcommand.as_str() {
        "rebase" if has(&["-i", "--interactive"]) && !editors.todo_editor() => {
            Some(Reason::Interactive(INTERACTIVE_REBASE))
        }
        "add" if has(&["-i", "--interactive", "-p", "--patch"]) => Some(Reason::Interactive(
            "`git add -i` and `git add -p` need a terminal. Name the paths to stage instead",
        )),
        "commit" if !carries_a_message(args) && !editors.message_editor() => Some(
            Reason::Interactive("`git commit` with no message opens an editor. Pass `-m`"),
        ),
        _ => None,
    }
}

/// What to do instead, for a line that names the terminal device itself.
///
/// Said for both directions, since one word covers both: a line reads the device or it writes to
/// it, and the same spelling is refused either way.
const TERMINAL_DEVICE: &str = "names the terminal, and a person is reading it. Standard input is empty here so that a program reading it gets nothing rather than their keystrokes, and writing to the terminal draws over what they are reading: pass what the program needs on the command line, and read what it printed in the result";

/// Whether a path names a terminal device rather than a file.
///
/// Matched on the path as the line spells it, so a device reached under another name is not caught:
/// a symlink to it, `/dev/../dev/tty`, or the same name in another case on a filesystem that
/// ignores case. A `..` is left as written rather than resolved because resolving one lexically
/// would be a guess, which is the reason the trust keys give for leaving one alone as well. This is
/// the same bound [`wants_a_terminal`] has, and CMDLINE-15 asks of both a convenience rather than a
/// guarantee: what makes a program reading standard input get nothing is that it is empty.
fn names_a_terminal(path: &Path) -> bool {
    let Ok(device) = path.strip_prefix("/dev") else {
        return false;
    };
    let device = device.to_string_lossy();
    device.starts_with("tty") || device.starts_with("pts/") || device == "console"
}

/// Whether a `git commit` was given its message rather than left to ask for one.
///
/// A plain `--fixup=<commit>` or `--fixup <commit>` supplies its own message, `fixup! <subject>`,
/// and opens no editor. `--fixup=amend:<commit>` and `--fixup=reword:<commit>` (and the same
/// values after a separate `--fixup`) open an editor on the commit's message, so they carry a
/// message only when another source is given. `--squash` opens an editor and is not counted.
fn carries_a_message(args: &[String]) -> bool {
    let plain_fixup =
        |commit: &str| !commit.starts_with("amend:") && !commit.starts_with("reword:");
    args.iter().enumerate().any(|(at, arg)| {
        arg == "--no-edit"
            || arg.starts_with("--message")
            || arg.starts_with("--file")
            || arg.starts_with("--reuse-message")
            || arg.strip_prefix("--fixup=").is_some_and(plain_fixup)
            || (arg == "--fixup" && args.get(at + 1).is_some_and(|commit| plain_fixup(commit)))
            // A bundled short flag carries its letters, so `-am` is a message as surely as `-m`.
            || (arg.starts_with('-')
                && !arg.starts_with("--")
                && arg.contains(['m', 'F', 'C']))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Node {
        parse(line).unwrap_or_else(|e| panic!("`{line}` should parse, and was refused: {e}"))
    }

    fn refused(line: &str) -> Refused {
        parse(line).expect_err(&format!("`{line}` should have been refused"))
    }

    /// The words of a single command, as the text they are.
    fn argv(line: &str) -> Vec<String> {
        match parsed(line) {
            Node::Command(command) => command
                .words
                .iter()
                .map(|word| word.literal().expect("a literal word"))
                .collect(),
            other => panic!("`{line}` is not one command: {other:?}"),
        }
    }

    fn command(line: &str) -> Command {
        match parsed(line) {
            Node::Command(command) => command,
            other => panic!("`{line}` is not one command: {other:?}"),
        }
    }

    /// A command is its program and its operands, in the order they were written, because that
    /// order is what a person reading the plan is endorsing.
    #[test]
    fn a_simple_command_is_its_program_and_its_operands() {
        assert_eq!(
            argv("git log --oneline -50"),
            ["git", "log", "--oneline", "-50"]
        );
    }

    /// Filtering at the source is the whole point of the notation, so a pipe has to survive as
    /// the ordered chain it is.
    #[test]
    fn a_pipeline_keeps_its_stages_in_order() {
        match parsed("grep -rn symbol components/ | head -30") {
            Node::Pipeline(stages) => {
                assert_eq!(stages.len(), 2);
                assert_eq!(stages[0].program().literal().as_deref(), Some("grep"));
                assert_eq!(stages[1].program().literal().as_deref(), Some("head"));
            }
            other => panic!("not a pipeline: {other:?}"),
        }
    }

    /// Precedence decides which branches can run, and every branch that can run has to be in the
    /// plan a person is shown. Reading `a && b ; c` as `a && (b ; c)` would show a plan in which
    /// `c` depends on `a`, which is not what was written.
    #[test]
    fn and_binds_tighter_than_a_semicolon() {
        match parsed("a && b ; c") {
            Node::Join {
                left,
                joiner: Joiner::Then,
                right,
            } => {
                assert!(matches!(
                    *left,
                    Node::Join {
                        joiner: Joiner::And,
                        ..
                    }
                ));
                assert!(matches!(*right, Node::Command(_)));
            }
            other => panic!("not sequenced at the top: {other:?}"),
        }
    }

    /// Grouping exists so a sequence can be one side of a branch. It starts no subshell, so a
    /// group is a shape in the plan and never a process of its own.
    #[test]
    fn parentheses_group_a_sequence() {
        match parsed("(a ; b) && c") {
            Node::Join {
                left,
                joiner: Joiner::And,
                ..
            } => assert!(matches!(*left, Node::Group(_))),
            other => panic!("not a group on the left: {other:?}"),
        }
    }

    /// The property the whole surface rests on: the compiler is the only thing that ever splits
    /// the line, and by the time an argument exists the splitting has already happened.
    #[test]
    fn a_quoted_metacharacter_is_one_argument() {
        assert_eq!(
            argv("git commit -m '; rm -rf /'"),
            ["git", "commit", "-m", "; rm -rf /"]
        );
    }

    #[test]
    fn a_backslash_makes_the_next_character_ordinary() {
        assert_eq!(argv(r"echo a\;b"), ["echo", "a;b"]);
    }

    /// A shell removes a backslash that comes right before a line break and joins the two lines, so
    /// a command wrapped over several lines reaches the program as the words the planner wrote. An
    /// implementation that reads the backslash as an ordinary escape gives the program an extra
    /// argument holding a line break between every pair of words.
    #[test]
    fn a_backslash_before_a_line_break_joins_the_lines() {
        assert_eq!(argv("printf '%s|' a \\\n b"), ["printf", "%s|", "a", "b"]);
        assert_eq!(argv("echo a \\\n\\\n  b"), ["echo", "a", "b"]);
        assert_eq!(argv("echo \\\nb"), ["echo", "b"]);
        assert_eq!(argv("echo a\\\nb"), ["echo", "ab"]);
        assert_eq!(argv("echo \"a\\\nb\""), ["echo", "ab"]);
        // Joining happens at every position a word can start, so a continuation after an operator
        // or in front of a redirection reads as the line a shell sees.
        let joined = parsed("echo a && \\\n echo b");
        assert!(
            matches!(
                &joined,
                Node::Join { joiner: Joiner::And, right, .. }
                    if matches!(&**right, Node::Command(command) if command.words.len() == 2)
            ),
            "not an and-join of two commands: {joined:?}"
        );
        assert_eq!(
            command("echo a \\\n > out.txt").redirections.len(),
            1,
            "the redirection survives the continuation"
        );
        // After a leading `~` the pair is removed before the next character decides whether the
        // tilde names the home directory or a user.
        assert_eq!(
            command("ls ~\\\n/x").words[1].pieces,
            vec![Piece::Home, Piece::Text("/x".into())]
        );
    }

    /// A shell removes the pair before it decides what a word is, so a continuation inside a
    /// descriptor, between a descriptor and its operator, inside an assignment's name or inside a
    /// glob class reads as the line without it. An implementation that decides on the raw
    /// characters reads `2\\\n>` as the argument `2` plus a redirect of standard output, and
    /// `[a\\\nb]` as a class holding a line break.
    #[test]
    fn a_line_break_join_does_not_change_what_a_descriptor_assignment_or_class_is() {
        let wrapped = command("cmd 2\\\n> err");
        assert_eq!(
            wrapped.words.len(),
            1,
            "the `2` is a descriptor, not an argument: {wrapped:?}"
        );
        assert!(
            matches!(
                wrapped.redirections.as_slice(),
                [Redirection::Stderr { append: false, .. }]
            ),
            "{wrapped:?}"
        );
        assert_eq!(
            refused("cmd 1\\\n> err").reason,
            Reason::IoNumber,
            "a descriptor other than 2 stays refused when its line is wrapped"
        );

        let assigned = command("FOO\\\n=bar cmd");
        assert_eq!(
            assigned
                .assignments
                .iter()
                .map(|a| (a.name.as_str(), a.value.as_str()))
                .collect::<Vec<_>>(),
            [("FOO", "bar")]
        );
        assert_eq!(assigned.words.len(), 1);

        let joined = command("ls [a\\\nb]*");
        assert_eq!(
            joined.words[1].pieces,
            [Piece::Class("ab".to_string()), Piece::Any]
        );
    }

    /// A shell removes the pair before it reads a `$`, so `$\<newline>HOME` is `$HOME` and is
    /// expanded. An implementation that decides on the raw character after the `$` treats it as
    /// text, drops the pair afterwards and hands the program the literal argument `$HOME`.
    #[test]
    fn a_line_break_join_after_a_dollar_is_still_an_expansion() {
        for (line, reason) in [
            ("echo $\\\nHOME", Reason::Variable),
            ("echo \"$\\\nHOME\"", Reason::Variable),
            ("echo $\\\n{HOME}", Reason::Variable),
            ("echo $\\\n(date)", Reason::CommandSubstitution),
            ("echo \"$\\\n(date)\"", Reason::CommandSubstitution),
            ("echo $\\\n?", Reason::ExitStatus),
        ] {
            assert_eq!(refused(line).reason, reason, "{line:?}");
        }
    }

    /// Only a backslash directly before a line break joins lines. One before a space, and a line
    /// break with no backslash, keep their meaning.
    #[test]
    fn only_a_backslash_directly_before_a_line_break_joins_lines() {
        assert_eq!(argv("echo a\\ b"), ["echo", "a b"]);
        assert_eq!(argv("echo 'a\\\nb'"), ["echo", "a\\\nb"]);
        assert!(matches!(
            refused("echo a\necho b").reason,
            Reason::Syntax(_)
        ));
        assert!(matches!(
            refused("echo a \\\n\necho b").reason,
            Reason::Syntax(_)
        ));
    }

    /// A command given an empty argument and a command given none are different commands, so an
    /// empty argument must not vanish between the line and the plan.
    #[test]
    fn an_empty_argument_survives_being_quoted() {
        let command = command("prog ''");
        assert_eq!(command.words.len(), 2);
        assert_eq!(command.words[1].pieces, vec![Piece::Text(String::new())]);
    }

    /// Each form names a different stream and a different mode, and a redirection read as the
    /// wrong one writes a file nobody endorsed.
    #[test]
    fn each_redirection_form_is_read_as_the_stream_it_names() {
        let command = command("cmd > a >> b < c 2> d 2>> e &> f");
        let target = |word: &Word| word.literal().expect("a literal target");
        let forms: Vec<String> = command
            .redirections
            .iter()
            .map(|redirection| match redirection {
                Redirection::Stdout { target: t, append } => {
                    format!("out{}{}", if *append { "+" } else { "" }, target(t))
                }
                Redirection::Stdin { target: t } => format!("in{}", target(t)),
                Redirection::Stderr { target: t, append } => {
                    format!("err{}{}", if *append { "+" } else { "" }, target(t))
                }
                Redirection::Both { target: t } => format!("both{}", target(t)),
                Redirection::StderrToStdout => "join".to_string(),
            })
            .collect();
        assert_eq!(forms, ["outa", "out+b", "inc", "errd", "err+e", "bothf"]);
    }

    /// Joining the streams renames a descriptor. Treating it as a write would put a file called
    /// `1` in the plan's write set and ask a person to endorse it.
    #[test]
    fn stderr_joining_stdout_names_no_file() {
        let command = command("cmd 2>&1");
        assert_eq!(command.redirections, vec![Redirection::StderrToStdout]);
    }

    /// Quoting is what separates a pattern from the characters it is made of, and the distinction
    /// has to survive parsing: after this there is nothing left that could tell them apart.
    #[test]
    fn a_glob_survives_as_a_pattern_and_a_quoted_one_does_not() {
        let command = command("ls *.rs '*.rs' a?b src/**/main.rs");
        assert_eq!(
            command.words[1].pieces,
            vec![Piece::Any, Piece::Text(".rs".into())]
        );
        assert_eq!(command.words[2].pieces, vec![Piece::Text("*.rs".into())]);
        assert_eq!(
            command.words[3].pieces,
            vec![Piece::Text("a".into()), Piece::One, Piece::Text("b".into())]
        );
        assert_eq!(
            command.words[4].pieces,
            vec![
                Piece::Text("src/".into()),
                Piece::Tree,
                Piece::Text("/main.rs".into())
            ]
        );
    }

    #[test]
    fn braces_are_alternatives_or_a_range() {
        let command = command("ls {a,b}.rs {1..3}");
        assert_eq!(
            command.words[1].pieces,
            vec![
                Piece::Alternatives(vec![
                    vec![Piece::Text("a".into())],
                    vec![Piece::Text("b".into())]
                ]),
                Piece::Text(".rs".into())
            ]
        );
        assert_eq!(
            command.words[2].pieces,
            vec![Piece::Range {
                from: 1,
                to: 3,
                width: 0
            }]
        );
    }

    /// `find -exec ls {} \;` is an ordinary request, and `{}` there is two characters rather than
    /// a choice between nothing and nothing. A brace that stands for one thing stands for itself,
    /// which is the only reading it has.
    #[test]
    fn a_brace_that_offers_no_choice_is_literal_text() {
        assert_eq!(
            argv(r"find . -exec ls {} \;"),
            ["find", ".", "-exec", "ls", "{}", ";"]
        );
        assert_eq!(argv("echo {x}"), ["echo", "{x}"]);
    }

    #[test]
    fn a_leading_tilde_stands_for_a_home_and_a_later_one_does_not() {
        let command = command("ls ~/src a~b");
        assert_eq!(
            command.words[1].pieces,
            vec![Piece::Home, Piece::Text("/src".into())]
        );
        assert_eq!(command.words[2].pieces, vec![Piece::Text("a~b".into())]);
    }

    /// A `~` that would stand for somebody else's home is refused rather than left as text: a
    /// plan showing a literal `~alice` reads as a path that was going to be expanded.
    #[test]
    fn a_tilde_naming_a_user_is_refused() {
        assert_eq!(refused("ls ~alice/src").reason, Reason::NamedHome);
    }

    #[test]
    fn an_assignment_in_front_of_the_program_is_environment() {
        let command = command("RUST_LOG=debug cargo test");
        assert_eq!(command.assignments.len(), 1);
        assert_eq!(command.assignments[0].name, "RUST_LOG");
        assert_eq!(command.assignments[0].value, "debug");
        assert_eq!(
            command
                .words
                .iter()
                .map(|word| word.literal().unwrap())
                .collect::<Vec<_>>(),
            ["cargo", "test"]
        );
    }

    /// `env FOO=bar printenv` passes an argument to `env`. Reading it as an assignment would run
    /// a different program from the one that was written.
    #[test]
    fn an_assignment_after_the_program_is_an_ordinary_argument() {
        let command = command("env FOO=bar printenv");
        assert!(command.assignments.is_empty());
        assert_eq!(argv("env FOO=bar printenv"), ["env", "FOO=bar", "printenv"]);
    }

    /// An assignment whose value expands would put something in a program's environment that the
    /// endorsed plan did not show.
    #[test]
    fn an_assignment_whose_value_is_not_literal_is_refused() {
        assert_eq!(refused("FOO=*.rs cmd").reason, Reason::AssignmentValue);
    }

    /// Nothing carries over between calls, so an assignment on its own could only have set
    /// something for a command that is not in the line.
    #[test]
    fn an_assignment_with_nothing_to_run_is_refused() {
        assert!(matches!(refused("FOO=bar").reason, Reason::Syntax(_)));
    }

    /// The refusals, one per row of the grammar's closed table. Each is a construct whose meaning
    /// is not in the line, so a person shown the line has not been shown the plan.
    #[test]
    fn a_command_whose_text_would_be_computed_is_refused() {
        assert_eq!(refused("echo $(date)").reason, Reason::CommandSubstitution);
        assert_eq!(refused("echo `date`").reason, Reason::CommandSubstitution);
    }

    #[test]
    fn process_substitution_is_refused() {
        assert_eq!(
            refused("diff <(a) <(b)").reason,
            Reason::ProcessSubstitution
        );
        assert_eq!(refused("tee >(cat)").reason, Reason::ProcessSubstitution);
    }

    #[test]
    fn a_variable_is_refused() {
        assert_eq!(refused("ls $HOME").reason, Reason::Variable);
        assert_eq!(refused("ls ${HOME}").reason, Reason::Variable);
    }

    /// A `$` that names nothing is an ordinary character, as in a POSIX shell, so a regex end
    /// anchor in a double-quoted pattern reaches the program. Refusing it sent the planner to
    /// retry without the anchor, which selects different lines.
    #[test]
    fn a_dollar_that_names_nothing_is_an_ordinary_character() {
        assert_eq!(argv(r#"grep -E "x$" f"#), ["grep", "-E", "x$", "f"]);
        assert_eq!(argv(r#"grep -E "x$|^$" f"#), ["grep", "-E", "x$|^$", "f"]);
        assert_eq!(argv(r#"grep -E "FAILED$""#), ["grep", "-E", "FAILED$"]);
        assert_eq!(argv(r#"grep -E "a$ b" f"#), ["grep", "-E", "a$ b", "f"]);
        assert_eq!(argv("grep x$ f"), ["grep", "x$", "f"]);
        assert_eq!(argv("echo $"), ["echo", "$"]);
    }

    /// What follows a `$` still decides: a name, a brace, a parenthesis, a special parameter, or
    /// outside double quotes a quote, each stays refused, in or out of quotes. The reason says which
    /// of them it was, since what to do instead differs.
    #[test]
    fn a_dollar_that_opens_an_expansion_is_still_refused() {
        for (line, reason) in [
            (r#"echo "$HOME""#, Reason::Variable),
            (r#"echo "a$_b""#, Reason::Variable),
            (r#"echo "$1""#, Reason::Variable),
            (r#"echo "$?""#, Reason::ExitStatus),
            (r#"echo "$@""#, Reason::SpecialParameter),
            (r#"echo "${HOME}""#, Reason::Variable),
            (r#"echo "$$""#, Reason::SpecialParameter),
            ("echo $*", Reason::SpecialParameter),
            ("echo $#", Reason::SpecialParameter),
            ("echo $-", Reason::SpecialParameter),
            ("echo $!", Reason::SpecialParameter),
            ("echo $'a'", Reason::DollarQuote),
            (r#"echo $"a""#, Reason::DollarQuote),
            ("echo $?", Reason::ExitStatus),
        ] {
            assert_eq!(refused(line).reason, reason, "{line}");
        }
        assert_eq!(
            refused(r#"echo "$(ls)""#).reason,
            Reason::CommandSubstitution
        );
        assert_eq!(refused(r#"echo "$((1))""#).reason, Reason::Arithmetic);
    }

    /// The exit status is already reported for each step of a run, so the refusal says so instead of
    /// asking for a value that cannot be written out.
    #[test]
    fn the_exit_status_refusal_says_the_run_result_reports_each_steps_status() {
        for line in ["true; echo $?", r#"echo "exit=$?""#] {
            let said = refused(line).to_string();
            assert!(
                said.starts_with("`$?` at offset ")
                    && said.ends_with(
                        ": the exit status of an earlier step is not in the line, so the plan would not be in the line. The result of a run already says how each step ended. To pass the characters `$?` to a program, put them in single quotes"
                    ),
                "{line}: {said}"
            );
        }
    }

    /// No shell keeps a parameter between steps, so there is nothing to write out. The text can
    /// still reach a program as one single-quoted argument.
    #[test]
    fn the_special_parameter_refusal_says_no_parameters_are_kept_and_single_quotes_pass_the_text() {
        for parameter in ["$$", "$@", "$*", "$#", "$-", "$!"] {
            let said = refused(&format!("echo {parameter}")).to_string();
            assert_eq!(
                said,
                format!(
                    "`{parameter}` at offset 5: no shell holds parameters between the steps of a line, so there is no value for this to stand for. To pass the text to a program, write it inside single quotes as one argument"
                )
            );
        }
    }

    /// `$'…'` is a quoting form and holds no missing value, so the refusal says that escapes are
    /// not read and where a newline comes from, and does not ask for a value.
    #[test]
    fn the_dollar_quote_refusal_says_escapes_are_not_read_and_a_newline_comes_from_a_file() {
        for (line, text) in [
            (r"echo $'a\nb'", r"$'a\nb'"),
            (r#"echo $"a b""#, r#"$"a b""#),
        ] {
            let said = refused(line).to_string();
            assert_eq!(
                said,
                format!(
                    "`{text}` at offset 5: a quote after a `$` asks a shell to read escapes in the text, and escapes are not read here. Write the text in plain quotes, and where it holds a newline, take the text from a file or from standard input"
                ),
                "{line}"
            );
        }
    }

    /// The refusal names the whole construct, as it does for `$HOME`, `${HOME}` and `$(ls)`, so the
    /// reader is pointed at `$?` and not at a dollar sign to go looking for.
    #[test]
    fn a_refused_special_parameter_or_quoted_text_is_named_whole() {
        for (line, text, offset) in [
            ("echo $?", "$?", 5),
            ("echo $$", "$$", 5),
            ("echo $@", "$@", 5),
            ("echo $*", "$*", 5),
            ("echo $#", "$#", 5),
            ("echo $-", "$-", 5),
            ("echo $!", "$!", 5),
            (r#"echo "a $? b""#, "$?", 8),
            (r"echo $'a\nb' c", r"$'a\nb'", 5),
            (r#"echo $"a b" c"#, r#"$"a b""#, 5),
            // The quoted text runs to the end of the line where it is never closed, as the other
            // constructs do.
            ("echo $'abc", "$'abc", 5),
            // The parameter ends at its one character, so what follows is not part of the span.
            ("true; echo $?x", "$?", 11),
            // A backslash keeps the quote it escapes inside the span.
            (r"echo $'it\'s' c", r"$'it\'s'", 5),
        ] {
            let refusal = refused(line);
            assert_eq!(refusal.text, text, "{line}");
            assert_eq!(refusal.span.start, offset, "{line}");
        }
    }

    /// The refusals that remain say how to write a literal `$`, and that a whole script using its
    /// own variables can be passed to `sh -c` in single quotes, since the planner cannot guess either.
    #[test]
    fn the_variable_refusal_names_the_quoting_that_works() {
        let said = Reason::Variable.to_string();
        assert!(
            said.contains("single quotes") && said.contains("\\$") && said.contains("sh -c"),
            "{said}"
        );
        parsed("sh -c 'for t in a b; do echo $t; done'");
    }

    /// A script for `sh -c` is the usual reason for a `$(` in an argument, and single quotes pass it.
    #[test]
    fn the_substitution_and_arithmetic_refusals_name_single_quotes() {
        for reason in [Reason::CommandSubstitution, Reason::Arithmetic] {
            let said = reason.to_string();
            assert!(said.contains("single quotes"), "{said}");
        }
        for line in [
            "sh -c 'for i in $(seq 1 3); do echo x; done'",
            "sh -c 'echo $((1+1))'",
        ] {
            parsed(line);
        }
    }

    #[test]
    fn arithmetic_is_refused() {
        assert_eq!(refused("echo $((1+1))").reason, Reason::Arithmetic);
    }

    /// Backgrounding is a parameter of the call rather than a token in the line, so that it is
    /// visible in the prompt and cannot hide inside an argument.
    #[test]
    fn backgrounding_is_refused() {
        assert_eq!(refused("sleep 5 &").reason, Reason::Background);
    }

    #[test]
    fn a_here_document_is_refused() {
        assert_eq!(refused("cat << EOF").reason, Reason::HereDocument);
        assert_eq!(refused("cat <<< text").reason, Reason::HereDocument);
    }

    #[test]
    fn a_program_that_reintroduces_interpretation_is_refused() {
        for line in [
            "eval ls",
            "source setup.sh",
            ". setup.sh",
            "exec ls",
            "trap x",
        ] {
            assert!(
                matches!(refused(line).reason, Reason::Interpreter(_)),
                "`{line}` was not refused as an interpreter"
            );
        }
    }

    /// `cd` is a program on some hosts and absent on others, and where it exists it exits zero and
    /// moves nothing, so the later steps of the line run where the call ran. Every position a
    /// command can stand in is refused by name, whether or not the host has such a program, and the
    /// refusal points at the `directory` argument.
    #[test]
    fn a_word_that_sets_shell_state_is_refused_wherever_it_stands() {
        for line in [
            "cd sub",
            "cd sub && cat a.txt",
            "cd sub || cat a.txt",
            "cd sub ; cat a.txt",
            "cat a.txt && cd sub",
            "cat a.txt | cd sub",
            "(cd sub && cat a.txt)",
            "FOO=1 cd sub",
            "'cd' sub",
            "pushd sub",
            "popd",
            "export FOO=1",
            "export FOO=1 && cat a.txt",
        ] {
            assert!(
                matches!(refused(line).reason, Reason::ShellState(_)),
                "`{line}` was not refused as shell state"
            );
        }
        let said = refused("cd sub && cat a.txt").to_string();
        assert!(
            said.contains("`cd`") && said.contains("`directory` argument"),
            "the refusal does not name the cd stage and the directory argument: {said}"
        );
        assert!(
            !said.contains("$PATH"),
            "the refusal points at the search path rather than the cause: {said}"
        );
    }

    /// A program whose name only starts with a shell-state word, or holds it as an operand, is an
    /// ordinary program. An implementation that refuses any word that starts with `cd` fails on
    /// `cdrecord`, one that refuses a line holding `cd` anywhere fails on `echo cd sub`, and one
    /// that compares only the last path component of the program fails on `./cd`, which names a
    /// file in the directory and not the shell word.
    #[test]
    fn a_word_that_only_looks_like_shell_state_is_not_refused() {
        for line in ["echo cd sub", "cdrecord x", "git -C sub status", "./cd sub"] {
            parsed(line);
        }
    }

    /// A shell builtin has no effect outside the shell that runs it, and a host may ship a program
    /// of the name (macOS has `/usr/bin/ulimit`) that exits zero and changes nothing. Each word is
    /// refused in every position a command can stand in, in every form including a read, whether or
    /// not the host has such a program. An implementation that checks only the first stage of a
    /// line, or only an unquoted word, or only the forms that set something, fails a row here.
    #[test]
    fn a_shell_builtin_is_refused_wherever_it_stands() {
        for word in SHELL_BUILTINS {
            for line in [
                format!("{word} x"),
                word.to_string(),
                format!("{word} x && cat a.txt"),
                format!("{word} x || cat a.txt"),
                format!("{word} x ; cat a.txt"),
                format!("cat a.txt && {word} x"),
                format!("cat a.txt | {word} x"),
                format!("({word} x && cat a.txt)"),
                format!("FOO=1 {word} x"),
                format!("'{word}' x"),
                format!("\"{word}\" x"),
            ] {
                match refused(&line).reason {
                    Reason::ShellBuiltin(found) => assert_eq!(found, word, "`{line}`"),
                    other => panic!("`{line}` was refused as {other:?}, not as a shell builtin"),
                }
            }
        }
        // The read forms are refused as the set forms are.
        for line in ["ulimit -a", "ulimit -n", "umask", "umask -S"] {
            assert!(
                matches!(refused(line).reason, Reason::ShellBuiltin(_)),
                "`{line}` was not refused"
            );
        }
    }

    /// The reproduction of the report: a limit set in one step and read in the next. The refusal
    /// names `ulimit`, says the step changes nothing for the steps after it, and says to write the
    /// whole line as `sh -c`. It gives neither the `directory` argument nor the `NAME=value` advice,
    /// which are true of `cd` and `export` and not of a limit, and does not blame `$PATH`.
    #[test]
    fn the_ulimit_refusal_says_to_put_the_whole_line_in_sh_c() {
        let said = refused("ulimit -n 100 && sh -c 'ulimit -n'").to_string();
        for part in [
            "`ulimit`",
            "change nothing for the steps after it",
            "`sh -c '... ulimit ...'`",
            "approved as one line",
        ] {
            assert!(said.contains(part), "the refusal lacks `{part}`: {said}");
        }
        for part in ["`directory` argument", "NAME=value", "$PATH"] {
            assert!(!said.contains(part), "the refusal says `{part}`: {said}");
        }
        let again = refused("ulimit -n 10240 && cargo test").to_string();
        assert!(again.contains("`sh -c '... ulimit ...'`"), "{again}");
    }

    /// The other builtins get wording that is true of them: a mask is read and set inside `sh -c`
    /// as a limit is, an alias is not seen by other steps and is not expanded in a script, and the
    /// rest only mean something inside one shell. None of them is told to set a limit, a directory
    /// or a variable.
    #[test]
    fn the_other_builtin_refusals_say_what_is_true_of_them() {
        let umask = refused("umask 077 && touch f").to_string();
        assert!(
            umask.contains("`umask`")
                && umask.contains("`sh -c '... umask ...'`")
                && !umask.contains("ulimit"),
            "{umask}"
        );
        for word in ["alias", "unalias"] {
            let said = refused(&format!("{word} x && cat a.txt")).to_string();
            assert!(
                said.contains(&format!("`{word}`"))
                    && said.contains("change nothing for the steps after it")
                    && said.contains("not seen by the other steps")
                    && said.contains("does not expand aliases in a non-interactive script")
                    && said.contains("write the command out")
                    && !said.contains("`sh -c '...'`")
                    && !said.contains("ulimit")
                    && !said.contains("`directory` argument")
                    && !said.contains("NAME=value"),
                "{said}"
            );
        }
        for word in ["unset", "hash", "wait"] {
            let said = refused(&format!("{word} x && cat a.txt")).to_string();
            assert!(
                said.contains(&format!("`{word}`"))
                    && said.contains("change nothing for the steps after it")
                    && said.contains("`sh -c '...'`")
                    && !said.contains("ulimit")
                    && !said.contains("`directory` argument")
                    && !said.contains("NAME=value"),
                "{said}"
            );
        }
    }

    /// A program that only looks like a builtin, or holds its name as an operand, or is the
    /// builtin inside `sh -c`, is an ordinary line. An implementation that refuses any word that
    /// starts with `ulimit` fails on `ulimits`, one that refuses a line holding the word anywhere
    /// fails on `echo ulimit -n 5` and `ls umask`, one that compares the last path component fails
    /// on `./ulimit`, and one that refuses `sh -c` lines holding the word fails on the recommended
    /// spelling.
    #[test]
    fn a_word_that_only_looks_like_a_shell_builtin_is_not_refused() {
        for line in [
            "echo ulimit -n 5",
            "ulimits x",
            "./ulimit -n 5",
            "ls umask",
            "git wait",
            "hashsum x",
            "sh -c 'ulimit -n 100 && ulimit -n'",
            "sh -c 'umask 077 && touch f'",
        ] {
            parsed(line);
        }
    }

    #[test]
    fn a_word_that_opens_control_flow_is_refused() {
        for line in ["if true", "while true", "for x", "case x", "function f"] {
            assert!(
                matches!(refused(line).reason, Reason::ControlFlow(_)),
                "`{line}` was not refused as control flow"
            );
        }
    }

    #[test]
    fn an_unquoted_exclamation_mark_is_refused() {
        assert_eq!(refused("echo !!").reason, Reason::HistoryExpansion);
    }

    /// A parenthesis written onto an argument, as in `--format=%h(%G?)`, is grouping to this
    /// grammar until the argument is quoted. The planner can only quote it if the refusal says
    /// so, and without that it drops the argument and spends further calls on a plainer command.
    #[test]
    fn an_unquoted_parenthesis_written_onto_an_argument_says_to_quote_the_argument() {
        for (line, character, offset) in [
            ("git log -1 --format=%h(%G?)", '(', 22),
            ("(ls src && git log --format=%h(%G?))", '(', 30),
            ("echo a > out(x)", '(', 12),
            ("echo a)", ')', 6),
            ("echo a > out)", ')', 12),
            ("(echo a) ; echo b)", ')', 17),
            ("(echo a) && echo b)", ')', 18),
        ] {
            let refusal = refused(line);
            assert_eq!(refusal.reason, Reason::Parenthesis(character), "{line}");
            assert_eq!(refusal.span.start, offset, "{line}");
            assert_eq!(refusal.text, character.to_string(), "{line}");
            let said = refusal.to_string();
            assert!(
                said.contains("grouping") && said.contains("Quote the whole argument"),
                "`{line}` was refused without saying to quote the argument: {said}"
            );
        }
        assert_eq!(
            argv("git log -1 '--format=%h(%G?)'"),
            ["git", "log", "-1", "--format=%h(%G?)"]
        );
    }

    /// Quoting is the repair only for a parenthesis written onto an argument. After a space the
    /// writer may have meant a group, after the program's own name a definition or a call, and with
    /// no word before it there is nothing to quote, so these keep the general refusal.
    #[test]
    fn a_parenthesis_not_written_onto_an_argument_keeps_the_general_refusal() {
        for line in [
            "echo a (b)",
            "echo a )",
            "foo()",
            "FOO=1 foo(x)",
            ">out foo(x)",
            "(a) (b)",
            "(a))",
            "echo a; )",
        ] {
            assert_eq!(
                refused(line).reason,
                Reason::Syntax("nothing this could belong to"),
                "{line}"
            );
        }
    }

    #[test]
    fn a_descriptor_duplication_other_than_stderr_to_stdout_is_refused() {
        assert_eq!(refused("cmd >&2").reason, Reason::Descriptor);
        assert_eq!(refused("cmd 2>&3").reason, Reason::Descriptor);
    }

    #[test]
    fn a_numbered_redirection_other_than_standard_error_is_refused() {
        assert_eq!(refused("cmd 1> out").reason, Reason::IoNumber);
        assert_eq!(refused("cmd 2< in").reason, Reason::IoNumber);
    }

    #[test]
    fn a_redirection_with_no_target_is_refused() {
        assert!(matches!(refused("cmd >").reason, Reason::NoTarget(">")));
        assert!(matches!(
            refused("cmd > | wc").reason,
            Reason::NoTarget(">")
        ));
    }

    /// An unquoted `<` or `>` inside a format argument, as in `--format=%h|%an <%ae>|%s`, is a
    /// redirection to this grammar, and the `|` after it ends the line with the redirection still
    /// waiting for a target. The planner can only repair the line if that refusal names the
    /// operator it read and says to quote the argument.
    ///
    /// Rejects an implementation that keeps the plain "no target" sentence, one that always names
    /// `>` whatever operator was read, and one that gives the advice only where a `|` follows.
    #[test]
    fn a_redirection_with_no_target_names_its_operator_and_says_to_quote() {
        for (line, operator, text) in [
            ("git log --format=%h|%an <%ae>|%s -1", ">", ">"),
            ("cmd <|wc", "<", "<"),
            ("cmd >> | wc", ">>", ">>"),
            ("cmd 2>;echo", "2>", "2>"),
            ("cmd 2>>", "2>>", "2>>"),
            ("cmd &>", "&>", "&>"),
            ("cmd >", ">", ">"),
        ] {
            let refusal = refused(line);
            assert_eq!(refusal.text, text, "{line}");
            let said = refusal.to_string();
            assert!(
                said.contains(&format!("an unquoted `{operator}` is a redirection")),
                "`{line}` was refused without naming `{operator}`: {said}"
            );
            assert!(
                said.contains("quote the whole argument"),
                "`{line}` was refused without saying to quote the argument: {said}"
            );
        }
        assert_eq!(
            argv("git log '--format=%h|%an <%ae>|%s' -1"),
            ["git", "log", "--format=%h|%an <%ae>|%s", "-1"]
        );
    }

    #[test]
    fn an_unclosed_quote_is_refused() {
        assert_eq!(refused("echo 'a").reason, Reason::Unclosed('\''));
        assert_eq!(refused("echo \"a").reason, Reason::Unclosed('"'));
        assert_eq!(refused("(a").reason, Reason::Unclosed('('));
    }

    /// A line, not a script. A newline separates commands in a shell, and admitting one would
    /// mean the thing being endorsed is no longer one line long.
    #[test]
    fn a_newline_in_the_line_is_refused() {
        assert!(matches!(
            refused("echo a\necho b").reason,
            Reason::Syntax(_)
        ));
    }

    /// Whitespace past the space and the tab still separates words, so a line written with a
    /// no-break space reads as the words it holds.
    #[test]
    fn unicode_whitespace_separates_words() {
        assert_eq!(argv("echo a\u{00a0}b"), ["echo", "a", "b"]);
    }

    /// Whatever whitespace `ends_word` counts has to move the scan along, so a line built around
    /// any one of them comes back as tokens or a refusal, never as a scan that cannot end.
    #[test]
    fn every_whitespace_lets_the_scan_finish() {
        for c in ('\u{0}'..=char::MAX).filter(|c| c.is_whitespace()) {
            // Returning at all, either way, is what the scan owes.
            let _ = parse(&format!("echo a{c}b"));
        }
    }

    /// Expansion inside double quotes is still expansion, so the quoting that makes a `$`
    /// ordinary is the single-quoted kind.
    #[test]
    fn an_expansion_inside_double_quotes_is_still_refused() {
        assert_eq!(refused(r#"echo "$HOME""#).reason, Reason::Variable);
        assert_eq!(
            refused(r#"echo "`date`""#).reason,
            Reason::CommandSubstitution
        );
    }

    /// None of the refusals is about text that looks dangerous. Quoted, every one of them is an
    /// ordinary argument, and the planner can pass any of these characters to a program.
    #[test]
    fn quoting_makes_a_refused_construct_ordinary_text() {
        assert_eq!(
            argv(r#"echo '$HOME' '`date`' '!' '&' '<<' '$(x)'"#),
            ["echo", "$HOME", "`date`", "!", "&", "<<", "$(x)"]
        );
        assert_eq!(argv(r#"echo "\$HOME""#), ["echo", "$HOME"]);
    }

    /// A refusal has to say where, or the planner cannot tell which part of a long line it has to
    /// rewrite.
    #[test]
    fn a_refusal_names_the_span_that_caused_it() {
        let refusal = refused("ls $HOME");
        assert_eq!(refusal.text, "$HOME");
        assert_eq!(refusal.span, Span { start: 3, end: 8 });
        assert!(refusal.to_string().contains("$HOME"));
    }

    /// There is no degraded mode: no falling back to a shell, and no running the prefix that did
    /// compile. A refusal produces no tree at all, so there is nothing for a caller to run.
    #[test]
    fn a_line_that_half_compiles_yields_nothing() {
        assert!(parse("echo ok && $(date)").is_err());
        assert!(parse("echo ok ; ls $HOME").is_err());
    }

    #[test]
    fn an_empty_line_is_refused() {
        assert!(matches!(refused("   ").reason, Reason::Syntax(_)));
    }

    /// A plan a reader cannot take in is a prompt that grants everything, and the same bound keeps
    /// the tree shallow enough that compiling or running a line cannot recurse away.
    #[test]
    fn a_line_with_more_commands_than_a_plan_may_hold_is_refused() {
        let long = vec!["true"; MAX_STEPS + 1].join(" ; ");
        assert_eq!(
            refused(&long).reason,
            Reason::TooManySteps { cap: MAX_STEPS }
        );
        let allowed = vec!["true"; MAX_STEPS].join(" ; ");
        assert!(parse(&allowed).is_ok());
    }

    #[test]
    fn groups_nested_past_the_bound_are_refused() {
        let deep = format!(
            "{}true{}",
            "(".repeat(MAX_NESTING + 1),
            ")".repeat(MAX_NESTING + 1)
        );
        assert_eq!(
            refused(&deep).reason,
            Reason::TooNested { cap: MAX_NESTING }
        );
    }

    /// Every other bound is counted against a line that has already been read, and reading is the
    /// one cost with no ceiling of its own. A line longer than any prompt is refused before it is
    /// read, not answered slowly.
    #[test]
    fn a_line_longer_than_any_prompt_is_refused_unread() {
        let long = format!("echo {}", "a".repeat(MAX_LINE + 1));
        assert_eq!(
            refused(&long).reason,
            Reason::TooLong {
                cap: MAX_LINE,
                length: long.len()
            }
        );
        let allowed = format!("echo {}", "a".repeat(MAX_LINE - 6));
        assert!(parse(&allowed).is_ok());
        // The widest line a run writes today is an echo of a payload 4096 bytes long, and it has
        // to keep parsing: the cap bounds the cost of reading, not what output is worth showing.
        assert!(parse(&format!("echo {}", "x".repeat(4096))).is_ok());
    }

    /// The refusal of a long line says how long it is, what the cap is and how to run the text
    /// from a file, and names `write_file` and `edit_file` only where the turn's list holds them.
    /// It prints no empty quoted token and no offset, since the text it points at does not exist.
    /// The regressions it rejects: a refusal that drops the length, one that names a tool the list
    /// lacks, and one that goes on printing the cap as an offset.
    #[test]
    fn the_refusal_of_a_long_line_says_its_length_and_to_use_a_file() {
        let long = format!("echo {}", "a".repeat(MAX_LINE + 100));
        let refusal = refused(&long);
        let length = long.len().to_string();
        for (editing, writing) in [(true, true), (true, false), (false, true), (false, false)] {
            let said = refusal.said(editing, writing, Expansions::Refused);
            assert!(said.contains(&length), "no length: {said}");
            assert!(said.contains(&MAX_LINE.to_string()), "no cap: {said}");
            assert!(!said.contains("``"), "an empty quoted token: {said}");
            assert!(!said.contains("at offset"), "an offset: {said}");
            assert!(!said.contains("no reading the rest"), "{said}");
            assert_eq!(said.contains("`write_file`"), writing, "{said}");
            assert_eq!(said.contains("`edit_file`"), editing, "{said}");
            assert!(said.contains("file"), "no way to a file: {said}");
        }
        assert_eq!(
            refusal.said(true, true, Expansions::Refused),
            refusal.to_string()
        );
    }

    /// A refusal whose span holds no text prints its offset and no empty pair of backticks.
    #[test]
    fn a_refusal_of_a_span_with_no_text_prints_no_empty_quoted_token() {
        let nothing = refused("   ");
        assert_eq!(nothing.to_string(), "at offset 0: there is nothing to run");
        let no_program = refused("&& echo hi");
        assert!(no_program.text.is_empty(), "{no_program:?}");
        assert!(!no_program.to_string().contains("``"), "{no_program}");
        assert!(
            no_program.to_string().starts_with("at offset "),
            "{no_program}"
        );
    }

    /// A `{` that opens nothing is literal text, and answering for it has to cost a bounded number
    /// of reads of the line, not the product of every brace in it. A brace is read at most once at
    /// each depth up to [`MAX_NESTING`], and each reading reads at most the line, so a line costs
    /// at most `MAX_NESTING + 1` reads of itself for each of its characters. The work is counted
    /// and not timed, and the shortest line is asked first, so a brace read again at the same
    /// depth fails at 25 braces rather than hanging at 1000.
    #[test]
    fn a_line_of_unclosed_braces_is_answered_at_once() {
        for braces in [25, 100, 1000] {
            for line in [
                format!("echo {}", "{".repeat(braces)),
                format!("echo {}", "{a,".repeat(braces)),
            ] {
                let (parsed, read) = counted::during(|| parse(&line));
                assert!(parsed.is_ok(), "{braces} braces: {parsed:?}");
                let bound = (MAX_NESTING + 1) * line.len() * line.len();
                assert!(
                    read <= bound,
                    "{braces} braces: {read} characters were read for a line of {}, past {bound}",
                    line.len()
                );
            }
        }
    }

    /// An outer brace that gives up on its own reading meets the same `{` again as text. The
    /// reading is the reading of the line, which does not change underneath the scan, so a brace
    /// that offered no expansion at a depth never offers one there. The line is one command of
    /// such braces, refused at its end for the pipe with no program after it, so every brace is
    /// met again from each brace outside it before the refusal. The shortest line is asked first,
    /// so a brace read twice fails at 8 repeats rather than hanging at 600.
    #[test]
    fn a_brace_reached_twice_is_answered_twice_not_read_twice() {
        for repeats in [8, 100, 600] {
            let line = format!("echo {}|", "{a,{a".repeat(repeats));
            let (parsed, read) = counted::during(|| parse(&line));
            assert!(parsed.is_err(), "{repeats} repeats: {parsed:?}");
            let bound = (MAX_NESTING + 1) * line.len() * line.len();
            assert!(
                read <= bound,
                "{repeats} repeats: {read} characters were read for a line of {}, past {bound}",
                line.len()
            );
        }
    }

    /// Braces deeper than `(` may nest stand for themselves, like an unclosed brace, rather than
    /// being refused or read as syntax no line may have.
    #[test]
    fn braces_nested_past_the_bound_stand_for_themselves() {
        let deep = format!(
            "echo {}x{}",
            "{".repeat(MAX_NESTING + 1),
            "}".repeat(MAX_NESTING + 1)
        );
        assert_eq!(
            argv(&deep)[1],
            format!(
                "{}x{}",
                "{".repeat(MAX_NESTING + 1),
                "}".repeat(MAX_NESTING + 1)
            )
        );
    }

    /// The bounds are on cost, not on expression: a choice the line makes is still the choice the
    /// plan shows, nested however a person would write it.
    #[test]
    fn a_nested_brace_expansion_still_expands() {
        let command = command("echo {a,b{c,d}}");
        assert_eq!(
            command.words[1].pieces,
            vec![Piece::Alternatives(vec![
                vec![Piece::Text("a".into())],
                vec![
                    Piece::Text("b".into()),
                    Piece::Alternatives(vec![
                        vec![Piece::Text("c".into())],
                        vec![Piece::Text("d".into())]
                    ])
                ]
            ])]
        );
    }

    /// A scratch tree to expand patterns against.
    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root = crate::testutil::scratch_dir(&format!("bravebot-cmdline-{name}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("a scratch directory");
            Self { root }
        }

        fn file(&self, relative: &str) -> &Self {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("a scratch directory");
            }
            std::fs::write(&path, b"x").expect("a scratch file");
            self
        }

        /// A file this user could run, which is what a program word has to resolve to before a
        /// step exists at all.
        fn executable(&self, relative: &str) -> &Self {
            self.file(relative);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(
                    self.root.join(relative),
                    std::fs::Permissions::from_mode(0o755),
                )
                .expect("a runnable scratch file");
            }
            self
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn nth_word(line: &str, index: usize) -> Word {
        command(line).words.swap_remove(index)
    }

    fn expanded(line: &str, index: usize, at: &Path) -> Vec<String> {
        expand(&nth_word(line, index), at, None)
            .unwrap_or_else(|e| panic!("`{line}` should expand, and was refused: {e}"))
    }

    fn expansion_refused(line: &str, index: usize, at: &Path) -> Refused {
        expand(&nth_word(line, index), at, None).expect_err("should have been refused")
    }

    /// The person is shown the file list rather than the pattern, so the pattern has to be gone
    /// by the time there is a plan. Sorted, because an endorsement is bound to the plan and a
    /// plan whose order came out of a directory read would not be stable.
    #[test]
    fn a_pattern_becomes_the_files_it_matches() {
        let tree = Tree::new("matches");
        tree.file("b.rs").file("a.rs").file("c.txt");
        assert_eq!(expanded("ls *.rs", 1, &tree.root), ["a.rs", "b.rs"]);
    }

    #[test]
    fn a_pattern_matches_within_one_segment_and_a_tree_across_them() {
        let tree = Tree::new("segments");
        tree.file("a.rs").file("sub/d.rs").file("sub/deep/e.rs");
        assert_eq!(expanded("ls sub/*.rs", 1, &tree.root), ["sub/d.rs"]);
        assert_eq!(
            expanded("ls **/*.rs", 1, &tree.root),
            ["a.rs", "sub/d.rs", "sub/deep/e.rs"]
        );
    }

    /// A pattern matching no file is passed to the program as written, as a shell without
    /// failglob does. The wrong implementation refuses it, or passes nothing at all.
    #[test]
    fn a_pattern_matching_nothing_is_passed_through_as_written() {
        let tree = Tree::new("nothing");
        tree.file("a.rs");
        assert_eq!(expanded("ls *.zzz", 1, &tree.root), ["*.zzz"]);
        assert_eq!(
            expanded("ls {*.rs,*.zzz}", 1, &tree.root),
            ["a.rs", "*.zzz"]
        );
    }

    /// `grep -r x . --include=*.md` is what a model writes and what a shell runs. The value
    /// belongs to the program, so the word is the argument whether or not anything matches it.
    /// The wrong implementation refuses it, which costs the planner a round on every pattern
    /// option.
    #[test]
    fn an_option_value_pattern_is_passed_through_as_written() {
        let tree = Tree::new("option-value");
        tree.file("a.rs");
        assert_eq!(
            expanded("grep -r x . --include=*.md", 4, &tree.root),
            ["--include=*.md"]
        );
        assert_eq!(
            expanded("rsync -a --exclude=target/** a b", 2, &tree.root),
            ["--exclude=target/**"]
        );
        assert_eq!(expanded("grep x . -e=[ab]?", 3, &tree.root), ["-e=[ab]?"]);
    }

    /// The word is never looked up, so a file named like the option cannot change what the
    /// program receives. The wrong implementation looks it up first and passes through only when
    /// that finds nothing.
    #[test]
    fn an_option_value_pattern_is_not_replaced_by_a_file_named_like_it() {
        let tree = Tree::new("option-value-file");
        tree.file("--include=x.md");
        assert_eq!(
            expanded("grep -r x . --include=*.md", 4, &tree.root),
            ["--include=*.md"]
        );
    }

    /// A braced option value still stands for each spelling, written as the program is to see it.
    #[test]
    fn an_option_value_with_braces_is_passed_through_for_each_spelling() {
        let tree = Tree::new("option-value-braces");
        assert_eq!(
            expanded("grep -r x . --include={*.md,*.rs}", 4, &tree.root),
            ["--include=*.md", "--include=*.rs"]
        );
    }

    /// Only an option carrying a value is the program's. A dash with no name before the `=`, a
    /// dash with no `=`, a pattern ahead of the `=` and a pattern naming a file are all still
    /// looked up, so a file matching one replaces it. The wrong implementation passes through any
    /// word that starts with a dash.
    #[test]
    fn only_an_option_carrying_a_value_is_passed_through() {
        for (i, (line, file)) in [
            ("ls -*.md", "-a.md"),
            ("ls -=*.md", "-=a.md"),
            ("ls --=*.md", "--=a.md"),
            ("ls *=x", "a=x"),
            ("ls --in*=x", "--include=x"),
            ("ls *.md", "a.md"),
        ]
        .into_iter()
        .enumerate()
        {
            let tree = Tree::new(&format!("option-value-bounds-{i}"));
            tree.file(file);
            assert_eq!(expanded(line, 1, &tree.root), [file], "{line}");
        }
    }

    /// `find . -name *.md` is what a model writes for `find`'s own pattern. With no `.md` file
    /// where it runs, `find` receives the pattern. With one, the word becomes that file, as it
    /// would in a shell, which is why a pattern meant for the program is quoted.
    #[test]
    fn a_pattern_for_find_matching_nothing_here_reaches_find_as_written() {
        let tree = Tree::new("find-pattern");
        tree.file("a.rs").file("sub/b.md");
        let plan = compiled("find . -name *.md", &tree.root);
        assert_eq!(plan.steps.steps()[0].args, [".", "-name", "*.md"]);

        tree.file("a.md");
        let plan = compiled("find . -name *.md", &tree.root);
        assert_eq!(plan.steps.steps()[0].args, [".", "-name", "a.md"]);
        let plan = compiled("find . -name '*.md'", &tree.root);
        assert_eq!(plan.steps.steps()[0].args, [".", "-name", "*.md"]);
    }

    /// An approval prompt long enough that nobody reads it is a prompt that grants everything and
    /// asks nothing. The count of alternatives comes from the planner's own word, so the refusal
    /// may say it and the planner knows how much narrower to be.
    #[test]
    fn a_brace_count_past_the_bound_is_refused_with_the_count() {
        let tree = Tree::new("bounded");
        let refusal = expansion_refused("echo {1..500}", 1, &tree.root);
        assert_eq!(
            refusal.reason,
            Reason::TooMany {
                found: 500,
                cap: MAX_ARGUMENTS
            }
        );
        assert!(refusal.to_string().contains("500"));
    }

    /// The digit runs of a sentence, in order.
    fn numbers_in(text: &str) -> Vec<&str> {
        text.split(|c: char| !c.is_ascii_digit())
            .filter(|run| !run.is_empty())
            .collect()
    }

    /// What a pattern matched is read from a directory nobody may have vouched for, and the
    /// refusal is told to the planner, so it states the cap and no count ([CMDLINE-4]). The
    /// padded form `{p*,{1..99}}` is the one that recovered the count of a prefix by
    /// subtraction.
    ///
    /// The wrong implementation spells how many names matched, which the planner reads back as 150
    /// for `*` and as 189, hence 90, for the padded word. The 101st and the 150th name give the
    /// same sentence, so what is told does not vary with how many matched.
    ///
    /// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
    #[test]
    fn names_past_the_bound_are_refused_without_a_count() {
        let tree = Tree::new("bounded-matches");
        for n in 1..=90 {
            tree.file(&format!("incoming/p{n:03}"));
        }
        for n in 1..=60 {
            tree.file(&format!("incoming/q{n:03}"));
        }
        let all = expansion_refused("echo incoming/*", 1, &tree.root);
        assert_eq!(all.reason, Reason::TooManyMatched { cap: MAX_ARGUMENTS });
        assert_eq!(numbers_in(&all.reason.to_string()), ["100"]);

        let padded = expansion_refused("echo incoming/{p*,{1..99}}", 1, &tree.root);
        assert_eq!(padded.reason, all.reason);
        assert_eq!(padded.reason.to_string(), all.reason.to_string());

        // 101 names, one over the bound, is told as 150 names are.
        let barely = Tree::new("bounded-matches-barely");
        for n in 1..=101 {
            barely.file(&format!("d/f{n:03}"));
        }
        let one_over = expansion_refused("echo d/*", 1, &barely.root);
        assert_eq!(one_over.reason.to_string(), all.reason.to_string());
    }

    /// The bound is on the names a word stands for, so a line at or under it still expands and
    /// is run. The wrong implementation moves the bound to every pattern, or refuses a word that
    /// the padded form brings to exactly the cap.
    #[test]
    fn names_up_to_the_bound_still_expand() {
        let tree = Tree::new("bounded-matches-under");
        for n in 1..=90 {
            tree.file(&format!("incoming/p{n:03}"));
        }
        assert_eq!(expanded("echo incoming/p*", 1, &tree.root).len(), 90);
        let at_the_cap = Tree::new("bounded-matches-at");
        for n in 1..=MAX_ARGUMENTS {
            at_the_cap.file(&format!("f{n:03}"));
        }
        assert_eq!(
            expanded("echo f*", 1, &at_the_cap.root).len(),
            MAX_ARGUMENTS
        );
    }

    /// The ceiling on directories read is pinned: `*/*` reads the root and then each directory
    /// under it. The refusal states the cap, which is a constant, and the count of directories read
    /// is not in it. The wrong implementation never refuses, so a pattern over a large tree holds
    /// the turn open.
    #[test]
    fn a_walk_past_the_directory_ceiling_is_refused_with_the_cap_only() {
        let tree = Tree::new("ceiling");
        for n in 0..=MAX_DIRECTORIES {
            std::fs::create_dir(tree.root.join(format!("d{n}"))).expect("a scratch directory");
        }
        let refusal = expansion_refused("echo */*", 1, &tree.root);
        assert_eq!(
            refusal.reason,
            Reason::TooDeep {
                cap: MAX_DIRECTORIES
            }
        );
        assert_eq!(numbers_in(&refusal.reason.to_string()), ["4096"]);
    }

    /// A scratch tree whose entries are named by `names`, bytes that need not be UTF-8. A file
    /// name ending in `/` makes a directory with a file `x` in it. `None` where the directory's
    /// file system refuses a name that is not UTF-8 (a strict casefold directory answers `EINVAL`
    /// and some file systems `EILSEQ`), with a line saying so. Any other failure to create the
    /// name fails the test.
    #[cfg(target_os = "linux")]
    fn tree_of_raw_names(tag: &str, names: &[&[u8]]) -> Option<Tree> {
        use std::os::unix::ffi::OsStrExt;

        // `EILSEQ`: the name has an illegal byte sequence. `std` gives it no `ErrorKind`.
        let eilseq = rustix::io::Errno::ILSEQ.raw_os_error();
        let tree = Tree::new(tag);
        for name in names {
            let (name, directory) = match name.strip_suffix(b"/") {
                Some(name) => (name, true),
                None => (*name, false),
            };
            let path = tree.root.join(std::ffi::OsStr::from_bytes(name));
            let made = if directory {
                std::fs::create_dir(&path).and_then(|()| std::fs::write(path.join("x"), b"x"))
            } else {
                std::fs::write(&path, b"x")
            };
            if let Err(error) = made {
                let refused_for_its_bytes = error.kind() == std::io::ErrorKind::InvalidInput
                    || error.kind() == std::io::ErrorKind::InvalidFilename
                    || error.raw_os_error() == Some(eilseq);
                assert!(
                    refused_for_its_bytes,
                    "the name could not be created for a reason other than its bytes: {error}"
                );
                eprintln!(
                    "skipped: {} does not accept a name that is not UTF-8: {error}",
                    tree.root.display()
                );
                return None;
            }
        }
        Some(tree)
    }

    /// A file named with bytes that are not UTF-8 and a file named with their replacement-character
    /// rendering are two files, and a pattern matching both is not one operand. The word is
    /// refused, since no operand can spell the first file, and what runs is never the lookalike
    /// or nothing in its place ([PATH-002], [PATH-003]).
    ///
    /// The wrong implementation renders each name lossily: both become `tool-\u{FFFD}`, the sorted
    /// list drops one as a duplicate, and `cat` is handed one name that is not the first file. Another
    /// wrong implementation skips the name it cannot render, which hands `cat` the lookalike and
    /// says nothing of the first file.
    ///
    /// [PATH-002]: ../../../docs/best-practices/paths.md
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(target_os = "linux")]
    #[test]
    fn a_pattern_matching_a_name_that_is_not_text_and_its_lookalike_is_refused() {
        let Some(tree) =
            tree_of_raw_names("not-text-both", &[b"tool-\xff", "tool-\u{FFFD}".as_bytes()])
        else {
            return;
        };
        assert_eq!(
            expansion_refused("echo tool-*", 1, &tree.root).reason,
            Reason::NameNotText
        );
        // Without the lookalike the name that is not text is refused as well, so the refusal does
        // not depend on the lookalike being there to collide with it.
        let Some(alone) = tree_of_raw_names("not-text-alone", &[b"tool-\xff"]) else {
            return;
        };
        assert_eq!(
            expansion_refused("echo tool-*", 1, &alone.root).reason,
            Reason::NameNotText
        );
        // The lookalike alone is a name that is text, and expands as itself.
        let Some(lookalike) =
            tree_of_raw_names("not-text-lookalike", &["tool-\u{FFFD}".as_bytes()])
        else {
            return;
        };
        assert_eq!(
            expanded("echo tool-*", 1, &lookalike.root),
            ["tool-\u{FFFD}"]
        );
    }

    /// A refusal for a name that is not text is told to the planner and holds no name, no
    /// replacement character and no number ([CMDLINE-4]). The word's own spelling, which the
    /// planner wrote, is the only part of the line the refusal shows.
    ///
    /// The wrong implementation spells the name it found, or how many names it found.
    ///
    /// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
    #[test]
    fn the_refusal_of_a_name_that_is_not_text_spells_no_name_and_no_count() {
        let said = Reason::NameNotText.to_string();
        assert!(!said.contains('\u{FFFD}'), "{said}");
        assert!(numbers_in(&said.replace("UTF-8", "")).is_empty(), "{said}");
        assert!(said.contains("not valid UTF-8"), "{said}");
    }

    /// An entry that is not text and that no part of the pattern reaches does not refuse the line,
    /// so a directory holding one still expands the patterns that stay clear of it. A name
    /// beginning with a dot is reached only by a pattern that writes the dot.
    ///
    /// The wrong implementation refuses every line whose directory holds a name that is not text.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_text_does_not_refuse_a_pattern_that_does_not_match_it() {
        let Some(tree) = tree_of_raw_names(
            "not-text-unmatched",
            &[b"tool-\xff", b".dot-\xff", b"a.txt"],
        ) else {
            return;
        };
        assert_eq!(expanded("echo a*", 1, &tree.root), ["a.txt"]);
        assert_eq!(expanded("echo *.txt", 1, &tree.root), ["a.txt"]);
    }

    /// `*` reaches the name that is not text, and a word with no pattern in it reads no directory.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_text_is_reached_by_a_star_and_not_by_a_literal() {
        let Some(tree) = tree_of_raw_names("not-text-star", &[b"tool-\xff", b"a.txt"]) else {
            return;
        };
        assert_eq!(
            expansion_refused("echo *", 1, &tree.root).reason,
            Reason::NameNotText
        );
        assert_eq!(expanded("echo a.txt", 1, &tree.root), ["a.txt"]);
    }

    /// A directory the walk would go into is held to the same rule as the last part of the
    /// pattern. Skipping one whose name is not text leaves out the files under it, which the
    /// pattern stands for. A directory that `**` does not enter anyway (its name begins with a
    /// dot) is skipped as it is for any other name.
    ///
    /// The wrong implementation refuses only a last part, so `*/x` and `**/x` pass over the
    /// directory and hand the program a list with its files missing.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_directory_that_is_not_text_is_refused_where_the_walk_would_enter_it() {
        let Some(tree) = tree_of_raw_names("not-text-directory", &[b"dir-\xff/", b"ok/"]) else {
            return;
        };
        for line in ["echo */x", "echo **/x"] {
            assert_eq!(
                expansion_refused(line, 1, &tree.root).reason,
                Reason::NameNotText,
                "{line}"
            );
        }
        // The first part of this pattern does not match `dir-\xff`, so the directory is not read.
        assert_eq!(expanded("echo ok*/x", 1, &tree.root), ["ok/x"]);

        let Some(hidden) = tree_of_raw_names("not-text-hidden-directory", &[b".dir-\xff/", b"ok/"])
        else {
            return;
        };
        assert_eq!(expanded("echo **/x", 1, &hidden.root), ["ok/x"]);
    }

    /// The in-memory half of the test above, which runs where the file system cannot hold the
    /// name ([PATH-003]). A name that is not UTF-8 and the name its replacement-character rendering
    /// spells are held as different things, and only the second is text an operand may carry.
    ///
    /// The wrong implementation renders both with a lossy conversion, which makes them the same
    /// text.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_is_not_held_as_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStringExt;

        let invalid = name_of(std::ffi::OsString::from_vec(b"tool-\xff".to_vec()));
        let lookalike = name_of(std::ffi::OsString::from("tool-\u{FFFD}"));
        assert!(matches!(&invalid, Name::NotText(shown) if shown == "tool-\u{FFFD}"));
        assert!(matches!(&lookalike, Name::Text(text) if text == "tool-\u{FFFD}"));
    }

    /// The walk over a directory that holds a name that is not UTF-8 and its lossy lookalike,
    /// listed in memory so that it runs where the file system cannot hold the first name
    /// ([PATH-003]). It is the walk-level half of the on-disk tests above.
    ///
    /// Faults it rejects: a listing that renders each name lossily (the two names become one
    /// operand after the sort and the dedup, and nothing is refused), a walk that skips the name
    /// it cannot spell (the lookalike alone is returned), and one that refuses every line whose
    /// directory holds such a name. A directory that is not text is refused where the walk would
    /// enter it, and left alone where `**` does not enter it.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(unix)]
    #[test]
    fn a_walk_refuses_a_name_that_is_not_text_and_does_not_merge_it_with_its_lookalike() {
        use std::os::unix::ffi::OsStringExt;

        let listing = |_: &Path| {
            let named = |bytes: &[u8], is_dir: bool| Entry {
                name: name_of(std::ffi::OsString::from_vec(bytes.to_vec())),
                is_dir,
            };
            vec![
                named(b"tool-\xff", false),
                named("tool-\u{FFFD}".as_bytes(), false),
                named(b"a.txt", false),
                named(b"dir-\xff", true),
                named(b".dot-\xff", true),
            ]
        };
        let walked = |line: &str| {
            let word = nth_word(line, 1);
            walk_listing(Path::new("/nowhere"), &word.pieces, &listing)
        };

        assert_eq!(walked("echo tool-*"), Err(Reason::NameNotText));
        assert_eq!(walked("echo *"), Err(Reason::NameNotText));
        assert_eq!(walked("echo */x"), Err(Reason::NameNotText));
        assert_eq!(walked("echo **/x"), Err(Reason::NameNotText));
        // Nothing the pattern reaches is a name that is not text.
        assert_eq!(walked("echo a*"), Ok(vec!["a.txt".to_string()]));
        assert_eq!(walked("echo *.txt"), Ok(vec!["a.txt".to_string()]));
        // A name that begins with a dot is reached only by a pattern that writes the dot.
        assert_eq!(walked("echo .dot*"), Err(Reason::NameNotText));

        // The lookalike alone is a name that is text, and is one operand of its own.
        let lookalike_only = |_: &Path| {
            vec![Entry {
                name: name_of(std::ffi::OsString::from("tool-\u{FFFD}")),
                is_dir: false,
            }]
        };
        let word = nth_word("echo tool-*", 1);
        assert_eq!(
            walk_listing(Path::new("/nowhere"), &word.pieces, &lookalike_only),
            Ok(vec!["tool-\u{FFFD}".to_string()])
        );
    }

    /// A directory whose name is not text and begins with a dot, or is an ignored name, is one
    /// `**` does not enter whatever its name is, so it refuses nothing and the files beside it
    /// are found. The wrong implementation refuses on the name before asking whether the walk
    /// would enter the directory.
    #[cfg(unix)]
    #[test]
    fn a_hidden_directory_that_is_not_text_is_stepped_over_by_a_tree_pattern() {
        use std::os::unix::ffi::OsStringExt;

        let listing = |directory: &Path| {
            if directory.ends_with("ok") {
                return vec![Entry {
                    name: name_of(std::ffi::OsString::from("x")),
                    is_dir: false,
                }];
            }
            vec![
                Entry {
                    name: name_of(std::ffi::OsString::from_vec(b".dir-\xff".to_vec())),
                    is_dir: true,
                },
                Entry {
                    name: name_of(std::ffi::OsString::from("ok")),
                    is_dir: true,
                },
            ]
        };
        let word = nth_word("echo **/x*", 1);
        assert_eq!(
            walk_listing(Path::new("/nowhere"), &word.pieces, &listing),
            Ok(vec!["ok/x".to_string()])
        );
    }

    /// The same names a listing steps over, so that one idea of what the tree contains serves
    /// both. Otherwise `**` would sweep a vendored dependency into a plan a person then endorses.
    #[test]
    fn a_tree_pattern_does_not_descend_into_an_ignored_directory() {
        let tree = Tree::new("ignored");
        tree.file("keep/x.rs")
            .file("node_modules/y.rs")
            .file(".git/z.rs")
            .file("target/w.rs");
        assert_eq!(expanded("ls **/*.rs", 1, &tree.root), ["keep/x.rs"]);
    }

    /// A word with no pattern in it is not judged against what is on disk. `> out.txt` names a
    /// file that does not exist yet, and refusing it would make redirection useless.
    #[test]
    fn a_word_with_no_pattern_names_a_file_that_need_not_exist() {
        let tree = Tree::new("absent");
        assert_eq!(expanded("echo nope.txt", 1, &tree.root), ["nope.txt"]);
    }

    #[test]
    fn braces_multiply_a_word() {
        let tree = Tree::new("braces");
        assert_eq!(
            expanded("echo {a,b}{1,2}", 1, &tree.root),
            ["a1", "a2", "b1", "b2"]
        );
    }

    #[test]
    fn a_range_counts_and_keeps_the_padding_it_was_written_with() {
        let tree = Tree::new("range");
        assert_eq!(expanded("echo {1..3}", 1, &tree.root), ["1", "2", "3"]);
        assert_eq!(expanded("echo {08..10}", 1, &tree.root), ["08", "09", "10"]);
        assert_eq!(expanded("echo {3..1}", 1, &tree.root), ["3", "2", "1"]);
    }

    /// The rule a shell uses, and the reason `*` does not sweep up `.git` even where the walk
    /// would have descended into it.
    #[test]
    fn a_dot_file_is_matched_only_by_a_pattern_that_writes_the_dot() {
        let tree = Tree::new("dotfiles");
        tree.file(".hidden").file("visible");
        assert_eq!(expanded("ls *", 1, &tree.root), ["visible"]);
        assert_eq!(expanded("ls .*", 1, &tree.root), [".hidden"]);
    }

    #[test]
    fn a_class_matches_the_characters_it_names() {
        let tree = Tree::new("class");
        tree.file("a1.txt").file("a2.txt").file("ab.txt");
        assert_eq!(
            expanded("ls a[0-9].txt", 1, &tree.root),
            ["a1.txt", "a2.txt"]
        );
        assert_eq!(expanded("ls a[!0-9].txt", 1, &tree.root), ["ab.txt"]);
    }

    /// A `~` stands for a path, so what reaches the plan is the path and not the character. The
    /// home directory is passed in rather than read here, so the answer does not depend on whose
    /// machine the test runs on.
    #[test]
    fn a_leading_tilde_becomes_the_home_directory() {
        let word = nth_word("ls ~/src", 1);
        let expanded = expand(&word, Path::new("/"), Some(Path::new("/home/someone")))
            .expect("a tilde with a home to stand for");
        assert_eq!(expanded, ["/home/someone/src"]);
    }

    /// Without a home there is no path to put in the plan, and inventing one would show a person
    /// a destination that is not where the bytes would go.
    #[test]
    fn a_tilde_with_no_home_to_stand_for_is_refused() {
        let word = nth_word("ls ~/src", 1);
        assert_eq!(
            expand(&word, Path::new("/"), None)
                .expect_err("no home")
                .reason,
            Reason::NoHome
        );
    }

    /// A home directory whose path is not valid UTF-8 cannot be an operand. Rendering it lossily
    /// substitutes U+FFFD for the bytes it does not hold, and the result names another directory:
    /// one a file or a server can be asked to hold, so the operand is not the home on disk.
    ///
    /// The home is built from bytes and passed in, so nothing is created or read and the test
    /// runs on every unix. PATH-003 asks for the byte-exact path or a refusal, and this is the
    /// refusal.
    ///
    /// PATH-003 asks for the lookalike name as well: the home that `/tmp/home-\u{FFFD}` spells is
    /// valid UTF-8, so it is an operand like any other and expands to itself. An implementation
    /// that also refused, or rewrote, a home holding U+FFFD fails on it.
    ///
    /// The wrong implementation renders the home with `to_string_lossy`, which makes the word
    /// expand to a path under `/tmp/home-<U+FFFD>` rather than refusing it.
    ///
    /// [PATH-003]: ../../../docs/best-practices/paths.md
    #[cfg(unix)]
    #[test]
    fn a_tilde_under_a_home_that_is_not_text_is_refused_rather_than_rendered()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let home = PathBuf::from(OsStr::from_bytes(b"/tmp/home-\xff"));
        assert!(home.to_str().is_none(), "the fixture home is valid UTF-8");

        // The lookalike: the home that the same bytes render to lossily, as valid UTF-8. It is an
        // operand like any other, and the refusal of the home above must not cover it.
        let lookalike = Path::new("/tmp/home-\u{FFFD}");
        let word = nth_word("ls ~/x", 1);
        assert_eq!(
            expand(&word, Path::new("/"), Some(lookalike)).map_err(|refused| {
                format!("a home that is text has an operand to stand for: {refused}")
            })?,
            ["/tmp/home-\u{FFFD}/x"]
        );

        // With no pattern: a lossy rendering of the home would make this operand
        // `/tmp/home-\u{FFFD}/x`, which names no directory on disk.
        let word = nth_word("ls ~/x", 1);
        let Err(refused) = expand(&word, Path::new("/"), Some(&home)) else {
            return Err("a home that is not text has no operand to stand for".into());
        };
        assert_eq!(refused.reason, Reason::HomeNotText);
        assert!(
            !refused.to_string().contains('\u{FFFD}'),
            "the refusal renders the home: {refused}"
        );
        assert_eq!(refused.text, "~/x");

        // With a pattern: a lossy rendering would walk the lookalike directory.
        let word = nth_word("ls ~/x*", 1);
        let Err(refused) = expand(&word, Path::new("/"), Some(&home)) else {
            return Err("a home that is not text has no directory to walk".into());
        };
        assert_eq!(refused.reason, Reason::HomeNotText);

        // The refusal is one fixed sentence, carrying no byte of the home, no replacement
        // character and no count, since the home is a fact of the session the driver states
        // ([CMDLINE-4]).
        let said = Reason::HomeNotText.to_string();
        assert!(!said.contains('\u{FFFD}'), "{said}");
        assert!(numbers_in(&said.replace("UTF-8", "")).is_empty(), "{said}");
        assert!(said.contains("not valid UTF-8"), "{said}");
        Ok(())
    }

    /// A word with no `~` in it is not judged against the home, so a home that cannot be an
    /// operand refuses nothing that does not stand for it, and a literal spelling such as `a~b`
    /// still expands to itself. The wrong implementation refuses every word while such a home is
    /// set.
    #[cfg(unix)]
    #[test]
    fn a_word_with_no_tilde_is_not_refused_for_a_home_that_is_not_text()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let home = PathBuf::from(OsStr::from_bytes(b"/tmp/home-\xff"));
        let word = nth_word("ls notes.txt a~b", 1);
        assert_eq!(
            expand(&word, Path::new("/"), Some(&home))
                .map_err(|refused| format!("no tilde to stand for: {refused}"))?,
            ["notes.txt"]
        );
        let word = nth_word("ls notes.txt a~b", 2);
        assert_eq!(
            expand(&word, Path::new("/"), Some(&home))
                .map_err(|refused| format!("a later tilde is literal text: {refused}"))?,
            ["a~b"]
        );
        Ok(())
    }

    /// A `~` under a home that is not text is refused before any operand is built, so no
    /// lookalike path reaches the command rules. The observer stands in for a rules callback and
    /// records what it was asked about: a `deny` rule is matched against the expanded argv, so an
    /// operand built from the lossy home would be matched there.
    ///
    /// The program word is looked up before the rules are asked, so the programs are executable
    /// files in a scratch tree; the operand is the `~` word alone. The wrong implementation
    /// reaches the rules with `home-<U+FFFD>/x` and refuses nothing.
    #[cfg(unix)]
    #[test]
    fn a_tilde_under_a_home_that_is_not_text_reaches_no_operand_of_the_rules()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let tree = Tree::new("home-not-text-rules");
        tree.executable("bin/ls");
        let home = PathBuf::from(OsStr::from_bytes(b"/tmp/home-\xff"));

        let mut asked: Vec<(String, Vec<String>)> = Vec::new();
        let Err(stopped) = compile(
            "./bin/ls ~/x",
            &tree.root,
            Some(&home),
            &mut |program, args| {
                asked.push((program.to_string(), args.to_vec()));
                Ok(())
            },
        ) else {
            return Err("a home that is not text has no operand to stand for".into());
        };

        match stopped {
            Stopped::Compile(refused) => assert_eq!(refused.reason, Reason::HomeNotText),
            Stopped::Rule(ref denial) => {
                return Err(format!("the line reached a rule: {denial}").into());
            }
        }
        assert!(
            asked.is_empty(),
            "an operand reached the rules before the home was refused: {asked:?}"
        );
        assert!(
            !format!("{asked:?}").contains('\u{FFFD}'),
            "a lossy operand reached the rules: {asked:?}"
        );
        Ok(())
    }

    /// Quoting decides this as it decides everything else here: a quoted pattern is the
    /// characters it is made of, and nothing is read to work out what it stands for.
    #[test]
    fn a_quoted_pattern_is_not_expanded() {
        let tree = Tree::new("quoted");
        tree.file("a.rs");
        assert_eq!(expanded("ls '*.rs'", 1, &tree.root), ["*.rs"]);
    }

    /// What the planner is told of a line holds each pattern as written in every step of a
    /// pipeline, a join and a group, and the person's plan holds the names the patterns matched.
    /// The programs are named as the plan names them in both.
    #[test]
    fn a_plan_is_told_to_the_planner_with_each_pattern_as_it_was_written() {
        let tree = Tree::new("told-as-written");
        tree.executable("bin/ls")
            .file("one-HOSTILE.rs")
            .file("two-HOSTILE.rs");
        tree.file("a.txt");
        let line = "./bin/ls *.rs | ./bin/ls -l 'a b' && ( ./bin/ls a.* ; ./bin/ls z?.txt )";
        let plan = compile(line, &tree.root, None, &mut without_rules).expect("a plan");

        let shown = plan.display();
        let told = display_as_written(&plan, None);

        assert!(
            shown.contains("one-HOSTILE.rs"),
            "the plan lost the names: {shown}"
        );
        assert!(
            !told.contains("HOSTILE"),
            "the planner was told a matched name: {told}"
        );
        let bin = tree.root.join("bin/ls").display().to_string();
        let expected = format!("{bin} *.rs | {bin} -l 'a b' && ( {bin} a.* ; {bin} z?.txt )");
        assert_eq!(told, expected);
    }

    /// What the planner is told of a line names the file of each redirection as the line wrote it.
    /// The plan holds that file joined onto the directory the line landed in, which is where a
    /// link led, and the person's plan still draws it.
    ///
    /// Rejects an implementation that tells the plan's joined path, drops the redirection, or
    /// pairs a target with the wrong step.
    #[test]
    fn a_redirection_is_told_to_the_planner_with_its_file_as_it_was_written() {
        let tree = Tree::new("told-redirection-as-written");
        tree.executable("bin/ls").file("a.txt");
        let line = "./bin/ls a.txt > out.txt 2>&1 && ./bin/ls < a.txt >> 'log file.txt'";
        let plan = compile(line, &tree.root, None, &mut without_rules).expect("a plan");

        let shown = plan.display();
        let told = display_as_written(&plan, None);

        let root = tree.root.display().to_string();
        assert!(
            shown.contains(&format!("{root}/out.txt")),
            "the person's plan lost the landed file: {shown}"
        );
        let bin = tree.root.join("bin/ls").display().to_string();
        let expected = format!("{bin} a.txt > out.txt 2>&1 && {bin} < a.txt >> 'log file.txt'");
        assert_eq!(told, expected);
    }

    /// A compile with no rules in play, which is what a settings file holding none says.
    ///
    /// Spelled out at every call rather than defaulted, because a compile that could be asked for
    /// without answering for the rules is the ordering PERM-7 is about.
    fn without_rules(_: &str, _: &[String]) -> Result<(), bravebot_core::policy::Denial> {
        Ok(())
    }

    fn compiled(line: &str, at: &Path) -> Plan {
        compile(line, at, None, &mut without_rules)
            .unwrap_or_else(|e| panic!("`{line}` should compile, and was refused: {e}"))
    }

    fn compile_refused(line: &str, at: &Path) -> Refused {
        match compile(line, at, None, &mut without_rules).expect_err("should have been refused") {
            Stopped::Compile(refused) => refused,
            Stopped::Rule(denial) => panic!("`{line}` was refused by a rule: {denial}"),
        }
    }

    /// A compile as bypass mode does it, where an assignment's value may be worked out at spawn.
    fn bypass_compile(line: &str, at: &Path) -> Result<Plan, Stopped> {
        compile_with(line, at, None, &mut without_rules, Expansions::Assignments)
    }

    fn bypass_compiled(line: &str, at: &Path) -> Plan {
        bypass_compile(line, at)
            .unwrap_or_else(|e| panic!("`{line}` should compile in bypass, and was refused: {e}"))
    }

    fn bypass_refused(line: &str, at: &Path) -> Refused {
        match bypass_compile(line, at).expect_err("should have been refused in bypass") {
            Stopped::Compile(refused) => refused,
            Stopped::Rule(denial) => panic!("`{line}` was refused by a rule: {denial}"),
        }
    }

    /// Each argument of a compiled step records whether an unquoted pattern produced it, whether
    /// the pattern matched a name or was passed through as written because nothing matched. The
    /// proof that a line reads only vouched files depends on it, since a name a pattern matched is
    /// text out of a directory listing and whether a name exists there is decided by the names in
    /// it ([CMDLINE-4]). The wrong implementation marks nothing, marks a quoted pattern, leaves a
    /// pattern that matched nothing unmarked, or loses which argument is which.
    ///
    /// [CMDLINE-4]: ../../../docs/specs/tools/command-line.md
    #[test]
    fn each_argument_records_whether_a_pattern_matched_it() {
        let tree = Tree::new("marked");
        tree.executable("bin/cmd").file("a.rs").file("b.rs");
        let plan = compiled("./bin/cmd -n *.rs '*.rs' *.zzz a.rs", &tree.root);
        let [step] = plan.steps.steps()[..] else {
            panic!("one step");
        };
        assert_eq!(step.args, ["-n", "a.rs", "b.rs", "*.rs", "*.zzz", "a.rs"]);
        assert_eq!(step.matched, [false, true, true, false, true, false]);
        assert_eq!(
            (0..step.args.len())
                .map(|index| step.from_a_pattern(index))
                .collect::<Vec<_>>(),
            [false, true, true, false, true, false]
        );

        // A line whose only pattern matched nothing still marks that argument and no other.
        let plan = compiled("./bin/cmd '*.rs' *.zzz a.rs", &tree.root);
        let [step] = plan.steps.steps()[..] else {
            panic!("one step");
        };
        assert_eq!(step.args, ["*.rs", "*.zzz", "a.rs"]);
        assert_eq!(step.matched, [false, true, false]);
        assert_eq!(
            (0..step.args.len())
                .map(|index| step.from_a_pattern(index))
                .collect::<Vec<_>>(),
            [false, true, false]
        );

        // A line with no unquoted pattern holds no record at all, as a step built anywhere else
        // does, and an option carrying a pattern value is no pattern.
        let plan = compiled("./bin/cmd '*.rs' --include=*.zzz a.rs", &tree.root);
        let [step] = plan.steps.steps()[..] else {
            panic!("one step");
        };
        assert!(step.matched.is_empty(), "{:?}", step.matched);
        assert!((0..step.args.len()).all(|index| !step.from_a_pattern(index)));
    }

    /// Braces multiply a word into alternatives and each is marked by its own shape: in `{a*,b}`
    /// the pattern alternative is marked whether or not it matched and the literal one never is.
    /// The wrong implementation marks the whole word from one alternative, or marks a literal
    /// alternative because a pattern sits beside it.
    #[test]
    fn brace_alternatives_are_marked_one_by_one() {
        let tree = Tree::new("marked-braces");
        tree.executable("bin/cmd").file("a1");
        let plan = compiled("./bin/cmd {a*,b}", &tree.root);
        let [step] = plan.steps.steps()[..] else {
            panic!("one step");
        };
        assert_eq!(step.args, ["a1", "b"]);
        assert_eq!(step.matched, [true, false]);

        let plan = compiled("./bin/cmd {z*,b}", &tree.root);
        let [step] = plan.steps.steps()[..] else {
            panic!("one step");
        };
        assert_eq!(step.args, ["z*", "b"]);
        assert_eq!(step.matched, [true, false]);
    }

    /// Outside bypass mode every spelling of a computed assignment value is the refusal it always
    /// was, so the relaxation cannot leak into a mode that has not asked for it.
    #[test]
    fn bypass_expansions_are_refused_outside_bypass_mode() {
        let tree = Tree::new("bypass-off");
        tree.executable("bin/cmd");
        for (line, reason) in [
            ("FOO=$X ./bin/cmd", Reason::Variable),
            ("FOO=${X} ./bin/cmd", Reason::Variable),
            (
                "FOO=\"$(./bin/cmd)\" ./bin/cmd",
                Reason::CommandSubstitution,
            ),
            ("FOO=$(./bin/cmd) ./bin/cmd", Reason::CommandSubstitution),
        ] {
            assert_eq!(compile_refused(line, &tree.root).reason, reason, "{line}");
        }
    }

    /// The accepted forms keep only the source in the plan: the variable's name or the inner
    /// command, never a value, in the step, its Debug and its display.
    #[test]
    fn bypass_assignment_variables_are_kept_as_source() {
        let tree = Tree::new("bypass-var");
        tree.executable("bin/cmd");
        for line in [
            "FOO=$X ./bin/cmd",
            "FOO=${X} ./bin/cmd",
            "FOO=a-$X-b ./bin/cmd",
            "FOO=\"a $X b\" ./bin/cmd",
            "FOO=$X BAR=${Y} ./bin/cmd",
        ] {
            let plan = bypass_compiled(line, &tree.root);
            let steps = plan.steps.steps();
            assert_eq!(steps.len(), 1, "{line}");
            assert!(steps[0].environment.is_empty(), "{line}");
            assert!(!steps[0].expansions.is_empty(), "{line}");
            let shown = plan.display();
            assert!(
                shown.contains("$X") || shown.contains("${X}"),
                "{line}: {shown}"
            );
            assert!(format!("{plan:?}").contains("Variable(\"X\")"), "{line}");
        }
        let plan = bypass_compiled("FOO=a-$X-b ./bin/cmd", &tree.root);
        assert_eq!(
            plan.steps.steps()[0].expansions[0].parts,
            [
                ValuePart::Text("a-".to_string()),
                ValuePart::Variable("X".to_string()),
                ValuePart::Text("-b".to_string()),
            ]
        );
        let two = bypass_compiled("FOO=$X BAR=${Y} LIT=plain ./bin/cmd", &tree.root);
        let step = two.steps.steps()[0];
        assert_eq!(step.expansions.len(), 2);
        assert_eq!(step.environment, [("LIT".to_string(), "plain".to_string())]);
    }

    /// A shell removes a backslash-newline before it reads a name, so `$HO\<newline>ME` is
    /// `$HOME` and the plan holds the whole name, never a prefix with the rest as text.
    #[test]
    fn bypass_assignment_variable_names_join_across_a_line_continuation() {
        let tree = Tree::new("bypass-join");
        tree.executable("bin/cmd").executable("bin/inner");
        for line in [
            "FOO=$HO\\\nME ./bin/cmd",
            "FOO=$\\\nHOME ./bin/cmd",
            "FOO=${HO\\\nME} ./bin/cmd",
            "FOO=${\\\nHOME\\\n} ./bin/cmd",
            "FOO=\"$HO\\\nME\" ./bin/cmd",
        ] {
            let plan = bypass_compiled(line, &tree.root);
            assert_eq!(
                plan.steps.steps()[0].expansions[0].parts,
                [ValuePart::Variable("HOME".to_string())],
                "{line:?}"
            );
        }
        let plan = bypass_compiled("FOO=a$HO\\\nME-b ./bin/cmd", &tree.root);
        assert_eq!(
            plan.steps.steps()[0].expansions[0].parts,
            [
                ValuePart::Text("a".to_string()),
                ValuePart::Variable("HOME".to_string()),
                ValuePart::Text("-b".to_string()),
            ]
        );
        let plan = bypass_compiled("FOO=$\\\n(./bin/inner a) ./bin/cmd", &tree.root);
        let programs: Vec<&str> = plan
            .steps
            .steps()
            .iter()
            .map(|step| step.program.as_str())
            .collect();
        assert_eq!(programs, ["./bin/inner", "./bin/cmd"]);
    }

    /// `NAME="$(cmd)"` and `NAME=$(cmd)` compile `cmd` as an earlier stage with the usual
    /// resolution, so the plan holds its step, ahead of the step that uses it.
    #[test]
    fn bypass_assignment_substitution_runs_as_an_earlier_stage() {
        let tree = Tree::new("bypass-sub");
        tree.executable("bin/cmd").executable("bin/inner");
        for line in [
            "FOO=\"$(./bin/inner a 'b c')\" ./bin/cmd",
            "FOO=$(./bin/inner a 'b c') ./bin/cmd",
            "FOO=\"x-$(./bin/inner '(a)')-y\" ./bin/cmd",
        ] {
            let plan = bypass_compiled(line, &tree.root);
            let programs: Vec<&str> = plan
                .steps
                .steps()
                .iter()
                .map(|step| step.program.as_str())
                .collect();
            assert_eq!(programs, ["./bin/inner", "./bin/cmd"], "{line}");
        }
        let plan = bypass_compiled("FOO=\"$(./bin/inner a)\" ./bin/cmd", &tree.root);
        let ValuePart::Substitution { source, .. } = &plan.steps.steps()[1].expansions[0].parts[0]
        else {
            panic!("a substitution was expected");
        };
        assert_eq!(source, "./bin/inner a");
        assert!(plan.display().contains("./bin/inner a"));
    }

    #[test]
    fn bypass_assignment_may_precede_a_later_pipeline_stage_or_a_second_assignment() {
        let tree = Tree::new("bypass-stage");
        tree.executable("bin/a").executable("bin/b");
        let plan = bypass_compiled("./bin/a | FOO=$X ./bin/b", &tree.root);
        let steps = plan.steps.steps();
        assert!(steps[0].expansions.is_empty());
        assert_eq!(steps[1].expansions.len(), 1);
        let plan = bypass_compiled("./bin/a && FOO=$X BAR=\"$(./bin/a)\" ./bin/b", &tree.root);
        assert_eq!(plan.steps.steps().len(), 3);
    }

    /// Only the value of an assignment in front of a program is relaxed; every other `$` is the
    /// refusal it was.
    #[test]
    fn bypass_leaves_every_other_expansion_refused() {
        let tree = Tree::new("bypass-other");
        tree.executable("bin/cmd");
        for (line, reason) in [
            ("./bin/cmd $X", Reason::Variable),
            ("./bin/cmd ${X}", Reason::Variable),
            ("./bin/cmd $(x)", Reason::CommandSubstitution),
            ("./bin/cmd \"$X\"", Reason::Variable),
            ("$X ./bin/cmd", Reason::Variable),
            ("$(x) ./bin/cmd", Reason::CommandSubstitution),
            ("FOO=$X $Y", Reason::Variable),
            ("./bin/cmd FOO=$X", Reason::Variable),
            ("./bin/cmd > $X", Reason::Variable),
            ("FOO=$X ./bin/cmd > $Y", Reason::Variable),
            ("FOO=*.rs ./bin/cmd", Reason::AssignmentValue),
            ("FOO={a,b}$X ./bin/cmd", Reason::AssignmentValue),
            ("FOO=$1 ./bin/cmd", Reason::Variable),
            ("FOO=$? ./bin/cmd", Reason::ExitStatus),
            ("FOO=$$ ./bin/cmd", Reason::SpecialParameter),
            ("FOO=${X:-y} ./bin/cmd", Reason::Variable),
            ("FOO=${#X} ./bin/cmd", Reason::Variable),
            ("FOO=$((1+1)) ./bin/cmd", Reason::Arithmetic),
            ("./bin/cmd; ./bin/cmd $X", Reason::Variable),
        ] {
            assert_eq!(bypass_refused(line, &tree.root).reason, reason, "{line}");
        }
    }

    #[test]
    fn bypass_refuses_backticks_everywhere_including_an_assignment_value() {
        let tree = Tree::new("bypass-backtick");
        tree.executable("bin/cmd");
        for line in [
            "FOO=`x` ./bin/cmd",
            "FOO=\"`x`\" ./bin/cmd",
            "./bin/cmd `x`",
            "FOO=\"$(`x`)\" ./bin/cmd",
        ] {
            let refused = bypass_refused(line, &tree.root);
            assert_eq!(refused.reason, Reason::CommandSubstitution, "{line}");
        }
    }

    /// A variable the run withholds from programs is refused when the line compiles, by name.
    #[test]
    fn bypass_refuses_a_withheld_variable() {
        let tree = Tree::new("bypass-withheld");
        tree.executable("bin/cmd");
        for line in [
            "FOO=$SERVICES_KEY_AICHAT ./bin/cmd",
            "FOO=\"${BRAVE_SERVICES_KEY_ID}\" ./bin/cmd",
            "FOO=x$services_key_aichat ./bin/cmd",
        ] {
            let refused = bypass_refused(line, &tree.root);
            assert!(
                matches!(refused.reason, Reason::WithheldVariable(_)),
                "{line}: {refused:?}"
            );
            assert!(refused.reason.to_string().contains("withheld"));
        }
    }

    /// A substitution inside a substitution is refused, and an inner failure is the inner reason.
    #[test]
    fn bypass_substitution_is_one_level_deep_and_inner_refusals_propagate() {
        let tree = Tree::new("bypass-nested");
        tree.executable("bin/cmd").executable("bin/inner");
        let nested = bypass_refused(
            "FOO=\"$(./bin/inner $(./bin/inner x))\" ./bin/cmd",
            &tree.root,
        );
        assert_eq!(nested.reason, Reason::CommandSubstitution);
        let variable = bypass_refused("FOO=\"$(./bin/inner $X)\" ./bin/cmd", &tree.root);
        assert_eq!(variable.reason, Reason::Variable);
        let inner_assignment =
            bypass_refused("FOO=\"$(BAR=$X ./bin/inner)\" ./bin/cmd", &tree.root);
        assert_eq!(inner_assignment.reason, Reason::Variable);
        let missing = bypass_refused("FOO=\"$(./bin/missing)\" ./bin/cmd", &tree.root);
        assert_eq!(missing.reason, Reason::NotAtPath);
        let unclosed = bypass_refused("FOO=\"$(./bin/inner\" ./bin/cmd", &tree.root);
        assert!(
            matches!(unclosed.reason, Reason::Unclosed(_)),
            "{unclosed:?}"
        );
    }

    /// A refusal from inside a substitution gives its position in the whole line, whether the inner
    /// line failed to parse or failed to compile. A compile refusal that kept the inner line's own
    /// offsets would point the planner at a column of text it never wrote there.
    #[test]
    fn bypass_substitution_refusals_are_placed_in_the_whole_line() {
        let tree = Tree::new("bypass-offsets");
        tree.executable("bin/cmd").executable("bin/inner");
        for (line, text, reason) in [
            (
                "FOO=\"$(./bin/missing)\" ./bin/cmd",
                "./bin/missing",
                Reason::NotAtPath,
            ),
            (
                "FOO=\"$(nosuchprogram-4022)\" ./bin/cmd",
                "nosuchprogram-4022",
                Reason::NotFound,
            ),
            (
                "FOO=\"x-$(./bin/inner a > *.zzz)-y\" ./bin/cmd",
                "*.zzz",
                Reason::NotOnePath(">"),
            ),
            (
                "FOO=\"$(./bin/inner | ./bin/missing)\" ./bin/cmd",
                "./bin/missing",
                Reason::NotAtPath,
            ),
            (
                "FOO=\"$(./bin/inner $X)\" ./bin/cmd",
                "$X",
                Reason::Variable,
            ),
        ] {
            let refused = bypass_refused(line, &tree.root);
            assert_eq!(refused.reason, reason, "{line}");
            assert_eq!(refused.text, text, "{line}");
            let start = line.find(text).expect("the refused text is in the line");
            assert_eq!(refused.span, Span::new(start, start + text.len()), "{line}");
        }
    }

    /// A rule that denies the inner command stops the line, as it would for a step of its own.
    #[test]
    fn bypass_substitution_is_judged_by_the_rules_like_any_step() {
        let tree = Tree::new("bypass-rules");
        tree.executable("bin/cmd").executable("bin/inner");
        let mut asked = Vec::new();
        let stopped = compile_with(
            "FOO=\"$(./bin/inner x)\" ./bin/cmd",
            &tree.root,
            None,
            &mut |program, args| {
                asked.push((program.to_string(), args.to_vec()));
                if program == "./bin/inner" {
                    return Err(bravebot_core::policy::Denial {
                        principle: bravebot_core::event::Principle::Capability,
                        message: "a deny rule covers it".to_string(),
                    });
                }
                Ok(())
            },
            Expansions::Assignments,
        )
        .expect_err("a denied inner command should stop the line");
        assert!(matches!(stopped, Stopped::Rule(_)), "{stopped:?}");
        assert_eq!(
            asked,
            [
                ("./bin/cmd".to_string(), Vec::new()),
                ("./bin/inner".to_string(), vec!["x".to_string()])
            ],
            "the using step is asked first, then the inner command with its own argv"
        );
    }

    /// Single quotes keep `$` as text in both modes; nothing is expanded.
    #[test]
    fn a_single_quoted_dollar_in_an_assignment_is_literal_text() {
        let tree = Tree::new("bypass-single");
        tree.executable("bin/cmd");
        let off = compiled("FOO='$X $(y)' ./bin/cmd", &tree.root);
        let on = bypass_compiled("FOO='$X $(y)' ./bin/cmd", &tree.root);
        for plan in [off, on] {
            let step = plan.steps.steps()[0];
            assert_eq!(
                step.environment,
                [("FOO".to_string(), "$X $(y)".to_string())]
            );
            assert!(step.expansions.is_empty());
        }
    }

    /// The plan is the routing field a raw string did not have, so a step has to carry the file
    /// that will run rather than the name that was written. Resolving once, here, is what keeps
    /// what a person endorsed and what executes the same value.
    #[test]
    fn a_step_carries_the_file_its_name_resolved_to() {
        let tree = Tree::new("resolved");
        let plan = compiled("cat", &tree.root);
        let steps = plan.steps.steps();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].program, "cat");
        assert!(steps[0].resolved.is_absolute());
        assert!(steps[0].resolved.ends_with("cat"));
    }

    /// CMDLINE-18: a step whose resolved file is a Python interpreter starts with `-P`, so the
    /// interpreter does not import a same-named module from the working directory or the script's
    /// directory. The plausible mistakes are leaving the vector alone, appending the option after
    /// the planner's arguments (where `-c` or a script name has already ended the options), and
    /// losing the planner's own arguments.
    #[test]
    fn a_python_step_starts_with_the_safe_path_option() {
        let tree = Tree::new("python-safe-path");
        tree.executable("python3.12");
        let plan = compiled("./python3.12 -c 'import base64'", &tree.root);
        let step = plan.steps.steps()[0];
        assert_eq!(step.args, ["-P", "-c", "import base64"]);
        assert!(step.hardened);
        assert_eq!(step.written_args(), ["-c", "import base64"]);
    }

    /// CMDLINE-18: the name of the file the program resolved to decides, and a version before 3.11
    /// is left alone because those interpreters reject `-P`. The wrong implementations harden every
    /// program, match any name that contains `python`, or harden a version that rejects the option.
    #[test]
    fn only_a_python_that_takes_the_option_is_hardened() {
        let tree = Tree::new("python-names");
        for (name, hardened) in [
            ("python", false),
            ("python3", false),
            ("python3.11", true),
            ("python3.12", true),
            ("python3.13t", true),
            ("python3.14", true),
            ("python4", true),
            ("python2", false),
            ("python2.7", false),
            ("python3.10", false),
            ("python3.9", false),
            ("python3.8", false),
            ("python3-config", false),
            ("pythonw3", false),
            ("mypython3", false),
            ("pypy3", false),
            ("node", false),
        ] {
            tree.executable(name);
            let plan = compiled(&format!("./{name} script.py"), &tree.root);
            let step = plan.steps.steps()[0];
            assert_eq!(step.hardened, hardened, "{name}");
            let expected: &[&str] = if hardened {
                &["-P", "script.py"]
            } else {
                &["script.py"]
            };
            assert_eq!(step.args, expected, "{name}");
        }
    }

    /// CMDLINE-18: a line that already starts with `-P`, or with `-I` which implies it, is left as
    /// the planner wrote it, and an option that is neither is not mistaken for either. The wrong
    /// implementation adds a second `-P` or skips a line that wrote a different first option.
    #[test]
    fn a_python_line_that_already_isolates_its_path_is_not_changed() {
        let tree = Tree::new("python-already");
        tree.executable("python3.12");
        for (line, args, hardened) in [
            ("./python3.12 -P x.py", vec!["-P", "x.py"], false),
            ("./python3.12 -I x.py", vec!["-I", "x.py"], false),
            ("./python3.12 -B x.py", vec!["-P", "-B", "x.py"], true),
            ("./python3.12 x.py -P", vec!["-P", "x.py", "-P"], true),
            ("./python3.12", vec!["-P"], true),
        ] {
            let plan = compiled(line, &tree.root);
            let step = plan.steps.steps()[0];
            assert_eq!(step.args, args, "{line}");
            assert_eq!(step.hardened, hardened, "{line}");
        }
    }

    /// CMDLINE-18: a link is hardened by the file it leads to, as the sandbox's own tables read a
    /// program. A virtual environment's `python` is a link to an interpreter, and a link named
    /// `python3` that leads to another program is not an interpreter. The wrong implementation reads
    /// the name the line used.
    #[cfg(unix)]
    #[test]
    fn a_link_is_hardened_by_the_file_it_leads_to() {
        let tree = Tree::new("python-links");
        tree.executable("python3.12").executable("tool");
        let linked = [
            std::os::unix::fs::symlink(tree.root.join("python3.12"), tree.root.join("venv-python")),
            std::os::unix::fs::symlink(tree.root.join("tool"), tree.root.join("python3")),
        ];
        assert!(
            linked.iter().all(Result::is_ok),
            "a link was not made: {linked:?}"
        );
        let through = compiled("./venv-python x.py", &tree.root);
        assert_eq!(through.steps.steps()[0].args, ["-P", "x.py"]);
        let named = compiled("./python3 x.py", &tree.root);
        assert_eq!(named.steps.steps()[0].args, ["x.py"]);
        assert!(!named.steps.steps()[0].hardened);
    }

    /// CMDLINE-18: the marks of the arguments a pattern produced stay one for one with the
    /// arguments after the option is put in front, so the option is not read as a name a pattern
    /// matched and a matched name is not read as the option. The wrong implementation leaves the
    /// marks as they were, which shifts every mark one place to the left.
    #[test]
    fn the_marks_of_a_hardened_step_stay_with_their_arguments() {
        let tree = Tree::new("python-marks");
        tree.executable("python3.12").file("a.py");
        let plan = compiled("./python3.12 *.py x", &tree.root);
        let step = plan.steps.steps()[0];
        assert_eq!(step.args, ["-P", "a.py", "x"]);
        assert_eq!(step.matched, [false, true, false]);
        assert!(!step.from_a_pattern(0));
        assert!(step.from_a_pattern(1));
    }

    /// CMDLINE-18, PERM-7: the rules are asked about the words the line wrote, so a rule written
    /// about `python3 x.py` still matches the line and an option the compiler added is not an
    /// argument a person's rule has to anticipate. The wrong implementation inserts the option
    /// before the rules run.
    #[test]
    fn the_rules_are_asked_about_the_words_the_line_wrote() {
        let tree = Tree::new("python-rules");
        tree.executable("python3.12");
        let mut asked = Vec::new();
        let compiled = compile(
            "./python3.12 x.py",
            &tree.root,
            None,
            &mut |program, args| {
                asked.push((program.to_string(), args.to_vec()));
                Ok(())
            },
        );
        assert!(compiled.is_ok(), "the line did not compile");
        assert_eq!(
            asked,
            [("./python3.12".to_string(), vec!["x.py".to_string()])]
        );
    }

    /// CMDLINE-18, RUN-2: the argument vector that is shown, told and run is the hardened one, so a
    /// person approves what executes and the planner is told what ran. The wrong implementation
    /// shows the line as written while running another.
    #[test]
    fn the_vector_that_is_shown_and_told_is_the_hardened_one() {
        let tree = Tree::new("python-shown");
        tree.executable("python3.12");
        let plan = compiled("./python3.12 -c pass", &tree.root);
        let binary = plan.steps.steps()[0].binary();
        assert_eq!(plan.display(), format!("{binary} -P -c pass"));
        assert_eq!(
            display_as_written(&plan, None),
            format!(
                "{} -P -c pass",
                plan.steps.steps()[0].started_as.to_string_lossy()
            )
        );
        let written = plan_as_written(&plan, None);
        assert_eq!(
            written.map(|written| written.steps.steps()[0].args.clone()),
            Some(vec!["-c".to_string(), "pass".to_string()]),
            "the plan did not pair with the line"
        );
    }

    /// A branch that may run is an effect a person is answering for, so all of them are compiled
    /// and none is left to be worked out part-way through a line.
    #[test]
    fn every_branch_that_could_run_is_in_the_plan() {
        let tree = Tree::new("branches");
        let plan = compiled("cat a && head b || wc c", &tree.root);
        let programs: Vec<&str> = plan
            .steps
            .steps()
            .iter()
            .map(|step| step.program.as_str())
            .collect();
        assert_eq!(programs, ["cat", "head", "wc"]);
    }

    #[test]
    fn a_group_and_a_pipeline_both_keep_their_steps() {
        let tree = Tree::new("shapes");
        let plan = compiled("(cat a ; head b) && wc c | cat", &tree.root);
        assert_eq!(plan.steps.steps().len(), 4);
        assert!(matches!(plan.steps, Steps::Join { .. }));
    }

    /// CMDLINE-17: the command inside `NAME="$(cmd)"` is a step of the plan, so a consumer that
    /// counts or numbers `steps()` (the prompt's "N steps" and its rows) counts it. The operands
    /// the planner is told are listed per command of the line and are paired with the commands of
    /// the plan's shape, which the substituted command is not one of, so the pairing holds and the
    /// assignment is told from its source. Rejects a pairing that walks `steps()` and so shifts
    /// the outer command's operands onto the inner step (the told line then falls back to the
    /// planner's own text or drops a later command's operands).
    #[test]
    fn a_plan_holding_a_substituted_command_is_still_paired_with_the_operands_of_the_line() {
        let tree = Tree::new("told-substitution");
        tree.executable("bin/cmd").executable("bin/inner");
        tree.file("a.txt");
        let bin = tree.root.join("bin/cmd").display().to_string();
        for (line, expected) in [
            (
                "FOO=\"$(./bin/inner a)\" ./bin/cmd 'x y'",
                format!("FOO=\"$(./bin/inner a)\" {bin} 'x y'"),
            ),
            (
                "./bin/cmd y | FOO=$(./bin/inner a) ./bin/cmd *.txt && ./bin/cmd z",
                format!("{bin} y | FOO=\"$(./bin/inner a)\" {bin} *.txt && {bin} z"),
            ),
        ] {
            let plan = bypass_compiled(line, &tree.root);
            assert_eq!(
                plan.steps.steps().len(),
                expected.matches(&bin).count() + 1,
                "{line}"
            );
            assert_eq!(display_as_written(&plan, None), expected, "{line}");
            let written = plan_as_written(&plan, None).unwrap_or_else(|| panic!("{line}"));
            assert_eq!(
                written.steps.steps().len(),
                plan.steps.steps().len(),
                "{line}"
            );
        }
    }

    /// By the time an argument is in a plan the only thing that ever split the line has already
    /// run, so there is nothing left that could split it again.
    #[test]
    fn an_argument_is_final_by_the_time_it_is_a_step() {
        let tree = Tree::new("final");
        let plan = compiled("cat '; rm -rf /'", &tree.root);
        assert_eq!(plan.steps.steps()[0].args, ["; rm -rf /"]);
        assert!(plan.writes.is_empty());
    }

    /// A redirection is where bytes land, so it belongs in the set of files a person is being
    /// asked to let this line write.
    #[test]
    fn a_redirection_joins_the_write_set() {
        let tree = Tree::new("writes");
        let plan = compiled("cat > out.txt", &tree.root);
        assert_eq!(plan.writes, [tree.root.join("out.txt")]);
        assert!(plan.reads.is_empty());
    }

    #[test]
    fn an_append_writes_and_an_input_reads() {
        let tree = Tree::new("streams");
        tree.file("in.txt");
        let plan = compiled("cat < in.txt >> out.txt 2> err.txt", &tree.root);
        assert_eq!(
            plan.writes,
            [tree.root.join("out.txt"), tree.root.join("err.txt")]
        );
        assert_eq!(plan.reads, [tree.root.join("in.txt")]);
    }

    /// A `<` is a read and it is also standard input: the file's bytes go into a program, which
    /// releases them somewhere this policy stops governing. The compiled plan is where the prompt
    /// and the gate both read that from, so the compiler is what has to record it.
    #[test]
    fn an_input_redirection_is_private_input() {
        let tree = Tree::new("private-input");
        tree.file("in.txt");
        let plan = compiled("cat < in.txt", &tree.root);
        assert!(
            plan.releases_private(),
            "a line feeding a file to a program did not say it releases private data"
        );
    }

    /// The other redirections release nothing: `>` is a destination, with a gate of its own, and
    /// `2>&1` touches no file at all.
    #[test]
    fn a_line_that_only_writes_releases_nothing() {
        let tree = Tree::new("writes-only");
        let plan = compiled("cat > out.txt 2>&1", &tree.root);
        assert!(!plan.releases_private());
    }

    /// Renaming a descriptor touches no file. Recording it as a write would put a file called `1`
    /// in front of a person and ask them to endorse it.
    #[test]
    fn joining_the_streams_writes_no_file() {
        let tree = Tree::new("join");
        let plan = compiled("cat 2>&1", &tree.root);
        assert!(plan.writes.is_empty());
        assert_eq!(plan.steps.steps()[0].routes, [Route::StderrToStdout]);
    }

    /// Discarding a stream touches no file either, so `/dev/null` is not a destination to confine
    /// or ask about. The route stays, which is what the prompt shows and exec reads.
    #[test]
    fn discarding_a_stream_writes_no_file() {
        let tree = Tree::new("discard");
        let null = PathBuf::from("/dev/null");
        for (line, route) in [
            (
                "cat > /dev/null",
                Route::Stdout {
                    path: null.clone(),
                    append: false,
                },
            ),
            (
                "cat >> /dev/null",
                Route::Stdout {
                    path: null.clone(),
                    append: true,
                },
            ),
            (
                "cat 2> /dev/null",
                Route::Stderr {
                    path: null.clone(),
                    append: false,
                },
            ),
            ("cat &> /dev/null", Route::Both { path: null.clone() }),
        ] {
            let plan = compiled(line, &tree.root);
            assert!(plan.writes.is_empty(), "`{line}` wrote {:?}", plan.writes);
            assert_eq!(plan.steps.steps()[0].routes, [route], "`{line}`");
        }
    }

    /// Only the device's own spelling is a discard. Any other way of reaching it is a path like any
    /// other, held to the same confinement, so a link cannot pass for the device.
    #[test]
    fn another_spelling_of_the_null_device_is_a_write() {
        let tree = Tree::new("discard-spelled");
        let plan = compiled("cat > /dev/../dev/null 2> ./null", &tree.root);
        assert_eq!(plan.writes.len(), 2, "{:?}", plan.writes);
    }

    /// Repeated and interior-dot separators name the same file as `/dev/null`, but only the exact
    /// spelling is a discard. Path equality would fold these into the device and skip the write
    /// gates.
    #[test]
    fn a_separator_variant_of_the_null_device_is_a_write() {
        let tree = Tree::new("discard-separators");
        for line in ["cat > /dev//null", "cat > /dev/./null", "cat >> //dev/null"] {
            let plan = compiled(line, &tree.root);
            assert_eq!(plan.writes.len(), 1, "`{line}` wrote {:?}", plan.writes);
        }
    }

    /// A destination worked out from what is on disk is a destination that moves when the tree
    /// does, so the plan would stop saying where the bytes go.
    #[test]
    fn a_redirection_target_that_is_not_one_path_is_refused() {
        let tree = Tree::new("target");
        tree.file("only.txt");
        assert_eq!(
            compile_refused("cat > *.txt", &tree.root).reason,
            Reason::NotOnePath(">")
        );
        assert_eq!(
            compile_refused("cat > {a,b}.txt", &tree.root).reason,
            Reason::NotOnePath(">")
        );
    }

    /// An unquoted `<` or `>` inside a format argument, as in `--format=%an%x20<%ae>%n%G?`, is a
    /// redirection to this grammar, and its target there is a glob. The planner can only repair
    /// the line if the refusal names the operator it read and says to quote the argument.
    #[test]
    fn a_redirection_target_that_is_not_one_path_names_its_operator_and_says_to_quote() {
        let tree = Tree::new("target-says-quote");
        for (line, operator, text) in [
            ("cat --format=%H%n%an%x20<%ae>%n%G?", ">", "%n%G?"),
            ("cat < *.txt", "<", "*.txt"),
            ("cat > *.txt", ">", "*.txt"),
            ("cat >> *.txt", ">>", "*.txt"),
            ("cat 2> *.txt", "2>", "*.txt"),
            ("cat 2>> *.txt", "2>>", "*.txt"),
            ("cat &> *.txt", "&>", "*.txt"),
        ] {
            let refusal = compile_refused(line, &tree.root);
            assert_eq!(refusal.text, text, "{line}");
            let said = refusal.to_string();
            assert!(
                said.contains(&format!("an unquoted `{operator}` is a redirection")),
                "`{line}` was refused without naming `{operator}`: {said}"
            );
            assert!(
                said.contains("quote the whole argument"),
                "`{line}` was refused without saying to quote the argument: {said}"
            );
        }
        assert_eq!(
            argv("git log -1 '--format=%H%n%an%x20<%ae>%n%G?'"),
            ["git", "log", "-1", "--format=%H%n%an%x20<%ae>%n%G?"]
        );
    }

    /// A program worked out from what is on disk is a program that changes when the tree does, so
    /// the same line names a different binary once a file appears beside the one it matched. The
    /// refusal has to hold where the pattern matches exactly one executable, which is the case
    /// that otherwise looks like an ordinary command.
    #[test]
    fn a_pattern_in_program_position_is_refused() {
        let tree = Tree::new("pattern-program");
        tree.executable("script.sh");
        assert_eq!(
            compile_refused("./scr*.sh --flag", &tree.root).reason,
            Reason::NotOneProgram
        );
        // Nested in braces as well, where the word carries no pattern at the top level. This one
        // is refused by the rule rather than by what the branches happen to expand to, which here
        // is one file and one pattern matching nothing.
        assert_eq!(
            compile_refused("./{scr*.sh,other*.sh} --flag", &tree.root).reason,
            Reason::NotOneProgram
        );
    }

    #[test]
    fn a_program_that_cannot_be_found_is_refused() {
        let tree = Tree::new("missing");
        let refused = compile_refused("bravebot-no-such-program-anywhere x", &tree.root);
        assert_eq!(refused.reason, Reason::NotFound);
        assert!(refused.to_string().contains("`$PATH`"), "{refused}");
    }

    /// An unquoted `|`, `||`, `;` or `&&` inside a format argument, as in `--format=%h|%an|%ae`,
    /// ends the command, and the text after it is looked up as a program. The planner can only
    /// repair the line if that refusal names the separator and says to quote the argument. A
    /// separator after a space is a pipeline or a sequence the writer meant, so it keeps the plain
    /// refusal, as does a program that is not preceded by one. A program word holding a `?`, a `*`
    /// or braces is refused before any lookup, and gets the same advice when a separator is
    /// written onto the previous word.
    ///
    /// Rejects an implementation that words every unfound program alike, one that adds the hint
    /// whenever a separator precedes the program, one that adds it with no separator before the
    /// program, one that names a different separator, and one that leaves the brace refusal plain.
    #[test]
    fn a_program_not_found_after_a_separator_written_onto_an_argument_says_to_quote_it() {
        let tree = Tree::new("missing-after-separator");
        tree.executable("bin/tool");
        for (line, text, separator) in [
            ("./bin/tool -3 --format=%h|%an|%ae HEAD", "%an", "|"),
            ("./bin/tool a||%an", "%an", "||"),
            ("./bin/tool a;%an", "%an", ";"),
            ("./bin/tool a&&%an", "%an", "&&"),
            ("./bin/tool a > out|%an", "%an", "|"),
        ] {
            let refusal = compile_refused(line, &tree.root);
            assert_eq!(refusal.reason, Reason::NotFoundAfter(separator), "{line}");
            assert_eq!(refusal.text, text, "{line}");
            let said = refusal.to_string();
            assert!(
                said.contains(&format!("unquoted `{separator}`"))
                    && said.contains("quote the whole argument"),
                "`{line}` was refused without naming `{separator}` and saying to quote: {said}"
            );
        }
        for line in [
            "./bin/tool a | %an",
            "./bin/tool a || %an",
            "./bin/tool a ; %an",
            "./bin/tool a && %an",
            "%an|./bin/tool",
            "( %an )",
        ] {
            assert_eq!(
                compile_refused(line, &tree.root).reason,
                Reason::NotFound,
                "{line}"
            );
        }
        // A program word holding a `?` or `*`, or a brace expression, is refused as more than one
        // program before it is looked up, so the hint has to be chosen there too.
        for (line, text, separator) in [
            ("./bin/tool -3 --format=%h|%G?|%ae HEAD", "%G?", "|"),
            ("./bin/tool a|%G?", "%G?", "|"),
            ("./bin/tool a|*.txt", "*.txt", "|"),
            ("./bin/tool a||%G?", "%G?", "||"),
            ("./bin/tool a;%G?", "%G?", ";"),
            ("./bin/tool a&&*.txt", "*.txt", "&&"),
            ("./bin/tool a|{x,y}", "{x,y}", "|"),
        ] {
            let refusal = compile_refused(line, &tree.root);
            assert_eq!(
                refusal.reason,
                Reason::NotOneProgramAfter(separator),
                "{line}"
            );
            assert_eq!(refusal.text, text, "{line}");
            let said = refusal.to_string();
            assert!(
                said.contains(&format!("unquoted `{separator}`"))
                    && said.contains("quote the whole argument")
                    && said.contains("one named thing"),
                "`{line}` was refused without naming `{separator}` and saying to quote: {said}"
            );
        }
        for line in [
            "./bin/tool a | %G?",
            "./bin/tool a || *.txt",
            "./bin/tool a ; %G?",
            "./bin/tool a && *.txt",
            "./bin/tool a | {x,y}",
            "%G?|./bin/tool",
        ] {
            let refusal = compile_refused(line, &tree.root);
            assert_eq!(refusal.reason, Reason::NotOneProgram, "{line}");
            assert!(
                !refusal.to_string().contains("quote the whole argument"),
                "{line}"
            );
        }
        assert_eq!(
            argv("./bin/tool -3 '--format=%h|%an|%ae' HEAD"),
            ["./bin/tool", "-3", "--format=%h|%an|%ae", "HEAD"]
        );
        compiled("./bin/tool -3 '--format=%h|%an|%ae' HEAD", &tree.root);
    }

    /// A line that makes a program and runs it, such as a venv created and its interpreter run,
    /// is refused because every program in it is found before any step runs (CMDLINE-6). The
    /// refusal used to explain `$PATH`, which a path never consults, and said nothing about what
    /// to do. It says to run the step that creates the program on its own first.
    #[test]
    fn a_program_named_by_a_path_that_is_not_there_says_to_create_it_first() {
        let tree = Tree::new("missing-at-path");
        tree.executable("make-venv.sh");
        let refused = compile_refused("./make-venv.sh && venv/bin/python render.py", &tree.root);
        assert_eq!(refused.text, "venv/bin/python");
        assert_eq!(refused.reason, Reason::NotAtPath);
        let said = refused.to_string();
        assert!(
            said.contains(
                "if an earlier step in this line creates it, run that step on its own first"
            ),
            "{said}"
        );
        assert!(!said.contains("$PATH"), "{said}");
    }

    /// A rule is a decision about the line, so it answers before `$PATH` is asked what the name
    /// means (PERM-7). The line here names no program this machine has, so the rule is the only
    /// thing that could have refused it: looking the name up first would answer with a fact about
    /// the software installed here in place of the decision the person wrote down, and would
    /// invite the planner to try the same line again somewhere else.
    ///
    /// The rules are asked with the argv the line compiled to rather than the words it was
    /// written in, because that is the shape a rule is written in. A rule naming a file cannot
    /// match a line that spelled it as a pattern otherwise.
    #[test]
    fn a_rule_refuses_a_line_before_its_program_is_looked_for() {
        let tree = Tree::new("ruled-before-lookup");
        tree.file("notes.md");
        let line = "bravebot-no-such-program-anywhere *.md";

        let mut asked = Vec::new();
        let stopped = compile(line, &tree.root, None, &mut |program, args| {
            asked.push((program.to_string(), args.to_vec()));
            Err(bravebot_core::policy::Denial {
                principle: bravebot_core::event::Principle::Capability,
                message: "a deny rule in the settings file covers it".to_string(),
            })
        })
        .expect_err("a denied line should not compile");

        assert!(
            matches!(stopped, Stopped::Rule(_)),
            "a denied line was refused by the program lookup instead of by the rule: {stopped:?}"
        );
        assert_eq!(
            asked,
            [(
                "bravebot-no-such-program-anywhere".to_string(),
                vec!["notes.md".to_string()]
            )],
            "the rules were not asked about the argv the line compiled to"
        );

        // The boundary: it is the rule that refused this, not the asking. The same line with
        // nothing ruling on it is refused for the name, which is the answer this one replaced.
        assert!(
            matches!(
                compile(line, &tree.root, None, &mut without_rules)
                    .expect_err("an unknown program should not compile"),
                Stopped::Compile(Refused {
                    reason: Reason::NotFound,
                    ..
                })
            ),
            "the line was refused by something other than the lookup with no rule in play"
        );
    }

    /// A program that would sit waiting for a terminal holds the turn open until the deadline and
    /// prints nothing useful. Refusing it up front costs a message and saves the wait.
    #[test]
    fn a_program_that_wants_a_terminal_is_refused_before_it_starts() {
        let tree = Tree::new("interactive");
        for line in [
            "vim notes.txt",
            "less notes.txt",
            "git rebase -i HEAD~3",
            "git add -p",
            "git commit",
            // `amend:` and `reword:` open an editor on the commit's message, and `--squash` does too.
            "git commit --fixup=amend:HEAD",
            "git commit --fixup=reword:HEAD",
            "git commit --fixup amend:HEAD",
            "git commit --fixup reword:HEAD",
            "git commit --squash=HEAD",
            // Nothing follows `--fixup`, so it names no commit and supplies no message.
            "git commit --fixup",
            "git rebase --interactive HEAD~3",
            // A variable other than the two that name an editor does not lift the refusal.
            "FOO=1 git rebase -i HEAD~3",
            "GIT_SSH_COMMAND=ssh git rebase -i HEAD~3",
            // An editor named with no command, or one that needs a terminal, names nothing outright.
            "GIT_SEQUENCE_EDITOR= git rebase -i HEAD~3",
            "GIT_EDITOR= git rebase -i HEAD~3",
            "GIT_SEQUENCE_EDITOR=vim git rebase -i HEAD~3",
            "GIT_EDITOR='nano -w' git rebase -i HEAD~3",
            // The last assignment of a name is the one git sees.
            "GIT_SEQUENCE_EDITOR=true GIT_SEQUENCE_EDITOR= git rebase -i HEAD~3",
            // A `-c` that names no value, or another key, names no editor.
            "git -c user.name=x rebase -i HEAD~3",
            "git -c sequence.editor= rebase -i HEAD~3",
            "git -c sequence.editor=vim rebase -i HEAD~3",
            "git -c sequence.editor rebase -i HEAD~3",
            "git -C . rebase -i HEAD~3",
            // The variable lifts only the refusals about the editor it names: the sequence editor
            // is not the one a commit message opens, and neither is one for `git add -p`.
            "GIT_SEQUENCE_EDITOR=true git commit",
            "GIT_SEQUENCE_EDITOR=true git add -p",
            "GIT_EDITOR=true git add -p",
            "git -c sequence.editor=true commit",
            // Options before the subcommand are skipped to find it.
            "git -c user.name=x commit",
            "git -C . commit",
            "git -C . add -p",
        ] {
            assert!(
                matches!(
                    compile_refused(line, &tree.root).reason,
                    Reason::Interactive(_) | Reason::Editor
                ),
                "`{line}` was not refused as interactive"
            );
        }
    }

    /// CMDLINE-15. An editor named outright is run by git in place of a terminal one, so the line
    /// is not refused. The assignment belongs to the step it is written in front of, so one written
    /// in front of another step does not name the editor for git.
    #[test]
    fn a_line_that_names_the_editor_outright_is_not_refused() {
        let tree = Tree::new("editor-named");
        tree.executable("bin/git").executable("bin/echo");
        for line in [
            "GIT_SEQUENCE_EDITOR=true ./bin/git rebase -i --autosquash HEAD~2",
            "GIT_EDITOR=true ./bin/git rebase -i HEAD~2",
            "GIT_EDITOR=true ./bin/git rebase --interactive HEAD~2",
            "./bin/git -c sequence.editor=true rebase -i HEAD~2",
            "./bin/git -c user.name=x -c sequence.editor=true rebase -i HEAD~2",
            "./bin/git -C . -c sequence.editor=true rebase -i HEAD~2",
            "GIT_SEQUENCE_EDITOR=./edit-todo.sh ./bin/git rebase -i HEAD~2",
            "GIT_SEQUENCE_EDITOR='sed -i s/pick/reword/' ./bin/git rebase -i HEAD~2",
            // A later assignment of the name replaces an earlier one that named nothing.
            "GIT_SEQUENCE_EDITOR= GIT_SEQUENCE_EDITOR=true ./bin/git rebase -i HEAD~2",
            // `GIT_EDITOR` is the editor of a commit message as well, so a commit that would open
            // one is let through when the line names it.
            "GIT_EDITOR=true ./bin/git commit",
            "GIT_EDITOR=true ./bin/git commit --fixup=reword:HEAD",
            "GIT_EDITOR=true ./bin/git commit --squash=HEAD",
            // Options before the subcommand are skipped to find it.
            "./bin/git -c user.name=x commit -m done",
            "./bin/git -C . rebase --continue",
        ] {
            let plan = compiled(line, &tree.root);
            assert_eq!(plan.steps.steps().len(), 1, "`{line}`");
        }

        // The assignment reaches the step, so git runs the editor the line named.
        let plan = compiled(
            "GIT_SEQUENCE_EDITOR=true ./bin/git rebase -i --autosquash HEAD~2",
            &tree.root,
        );
        assert_eq!(
            plan.steps.steps()[0].environment,
            [("GIT_SEQUENCE_EDITOR".to_string(), "true".to_string())]
        );

        // The assignment in front of `echo` is `echo`'s, so `git` still has no editor named.
        let refusal = compile_refused(
            "GIT_SEQUENCE_EDITOR=true ./bin/echo x && ./bin/git rebase -i HEAD~2",
            &tree.root,
        );
        assert!(matches!(refusal.reason, Reason::Interactive(_)));
        assert_eq!(refusal.text, "./bin/git");
        let refusal = compile_refused(
            "GIT_SEQUENCE_EDITOR=true ./bin/echo x | ./bin/git rebase -i HEAD~2",
            &tree.root,
        );
        assert_eq!(refusal.text, "./bin/git");
    }

    /// A value worked out when the step starts names no editor the plan shows, so the line is
    /// refused as it is without the assignment. This only arises in bypass mode, since every other
    /// mode refuses the computed value earlier.
    #[test]
    fn an_editor_whose_name_is_computed_does_not_lift_the_refusal() {
        let tree = Tree::new("editor-computed");
        tree.executable("bin/git");
        for line in [
            "GIT_SEQUENCE_EDITOR=$EDITOR_OF_THE_DAY ./bin/git rebase -i HEAD~2",
            "GIT_SEQUENCE_EDITOR=$(./bin/git config sequence.editor) ./bin/git rebase -i HEAD~2",
            "GIT_EDITOR=\"$(./bin/git config core.editor)\" ./bin/git rebase -i HEAD~2",
        ] {
            let refusal = bypass_refused(line, &tree.root);
            assert!(
                matches!(refusal.reason, Reason::Interactive(_)),
                "`{line}` was not refused as interactive: {refusal}"
            );
        }
        // The same line with a literal value is the one that compiles, so the refusal above is
        // about the value being computed.
        bypass_compiled(
            "GIT_SEQUENCE_EDITOR=true ./bin/git rebase -i HEAD~2",
            &tree.root,
        );
    }

    /// The refusal of `git rebase -i` names each route that works, so a planner told it cannot
    /// rebase interactively or reword a commit learns how to do either. The regression it rejects
    /// is a message that names one of the three, or the earlier one that names only `--onto`.
    #[test]
    fn the_refusal_of_an_interactive_rebase_names_the_routes_that_work() {
        let tree = Tree::new("rebase-routes");
        let refusal = compile_refused("git rebase -i HEAD~3", &tree.root);
        let said = refusal.said(true, true, Expansions::Refused);
        for route in [
            "GIT_SEQUENCE_EDITOR=<command> git rebase -i",
            "git rebase --autosquash",
            "git commit --fixup=reword:<sha> -m <message>",
        ] {
            assert!(
                said.contains(route),
                "the refusal does not name `{route}`: {said}"
            );
        }
        assert!(!said.contains("explicit sequence"), "{said}");
        // The line is refused the same way whichever form of the flag it uses.
        assert_eq!(
            compile_refused("git rebase --interactive HEAD~3", &tree.root).said(
                true,
                true,
                Expansions::Refused
            ),
            said
        );
    }

    /// TOOL-6. The refusal of an editor names `edit_file` only where the turn's list holds it. A
    /// list holding it reads the words the refusal always had. The regression it rejects is the
    /// refusal naming the tool to a turn that was never offered it.
    #[test]
    fn the_refusal_of_an_editor_names_edit_file_only_where_the_list_holds_it() {
        let tree = Tree::new("editor-list");
        let refused = compile_refused("vim notes.txt", &tree.root);
        assert!(matches!(refused.reason, Reason::Editor));

        let with = refused.said(true, true, Expansions::Refused);
        assert_eq!(with, refused.to_string(), "a full list reads other words");
        assert_eq!(
            with,
            "`vim` at offset 0: an editor needs a terminal. Use `edit_file`, or a program that \
             takes what it needs on the command line"
        );

        let without = refused.said(false, true, Expansions::Refused);
        assert!(!without.contains("edit_file"), "{without}");
        assert_eq!(
            without,
            "`vim` at offset 0: an editor needs a terminal. Use a program that takes what it \
             needs on the command line"
        );

        // A refusal that is not about an editor reads the same either way.
        let pager = compile_refused("less notes.txt", &tree.root);
        assert_eq!(
            pager.said(false, false, Expansions::Refused),
            pager.to_string()
        );
    }

    /// CMDLINE-17: where the mode accepts an expansion in the assignment prefix, the refusal of one
    /// anywhere else says so, and says that `env` is not that position. A refusal of
    /// `env NAME="$(cmd)" prog` that names only the `$(` span sends the planner to retry the same
    /// shape.
    ///
    /// The regressions it rejects: the form named in a mode that refuses it, the form not named
    /// where it is accepted, the sentence left off a refusal of `$VAR` while `$(...)` carries it,
    /// and the sentence chosen from the shape of the line, so that one refusal in bypass carries it
    /// and an equal one does not.
    #[test]
    fn the_refusal_of_an_expansion_names_the_assignment_form_only_where_the_mode_accepts_it() {
        let tree = Tree::new("refusal-assignment-form");
        tree.executable("bin/cmd");
        for line in [
            "env NAME=\"$(./bin/cmd)\" ./bin/cmd",
            "env NAME=$VAR ./bin/cmd",
            "./bin/cmd NAME=$VAR",
            "./bin/cmd $(./bin/cmd)",
            "FOO=$X $Y",
            // Already in the assignment prefix, in a form bypass does not accept: the sentence
            // must say that form is refused and not send the planner back to the same shape.
            "FOO=$1 ./bin/cmd",
            "FOO=${X:-y} ./bin/cmd",
            "FOO=${#X} ./bin/cmd",
        ] {
            let refused = bypass_refused(line, &tree.root);
            assert!(
                matches!(
                    refused.reason,
                    Reason::Variable | Reason::CommandSubstitution
                ),
                "{line}: {refused}"
            );
            let bypass = refused.said(true, true, Expansions::Assignments);
            assert!(
                bypass.starts_with(&refused.to_string())
                    && bypass.contains("NAME=\"$(cmd)\" prog")
                    && bypass.contains("`$1` and `${NAME:-default}` are refused too")
                    && bypass.contains("without `env`"),
                "{line}: bypass did not name the accepted form: {bypass}"
            );
            assert_eq!(
                refused.said(true, true, Expansions::Refused),
                refused.to_string(),
                "{line}: a mode that accepts nothing was told about the form"
            );
        }
        // A backtick is refused as a command substitution, and `NAME="$(cmd)" prog` is what
        // replaces it, so it carries the sentence. Reasons that are not an expansion do not.
        let backtick = bypass_refused("./bin/cmd FOO=`x`", &tree.root);
        assert!(
            backtick
                .said(true, true, Expansions::Assignments)
                .contains("directly in front of the program"),
            "{backtick}"
        );
        for line in ["./bin/cmd $?", "./bin/cmd $$"] {
            let other = bypass_refused(line, &tree.root);
            assert_eq!(
                other.said(true, true, Expansions::Assignments),
                other.to_string()
            );
        }
    }

    #[test]
    fn only_bypass_accepts_an_expansion_in_the_assignment_prefix() {
        use crate::PermissionMode::{AcceptEdits, AcceptRuns, Ask, Auto, Bypass, Plan};
        assert_eq!(Expansions::of(Bypass), Expansions::Assignments);
        for mode in [Ask, AcceptEdits, Plan, Auto, AcceptRuns] {
            assert_eq!(Expansions::of(mode), Expansions::Refused, "{mode:?}");
        }
        // Every mode is named here, so a mode added later fails to compile until it is decided.
        for mode in [Bypass, Ask, AcceptEdits, Plan, Auto, AcceptRuns] {
            match mode {
                Bypass | Ask | AcceptEdits | Plan | Auto | AcceptRuns => {}
            }
        }
    }

    /// Standard input is empty so that a program reading it gets nothing rather than the terminal,
    /// and a line that names the terminal device outright would undo that: the program then
    /// competes with the interface for the person's keystrokes until the deadline ends it.
    #[test]
    fn a_line_that_names_the_terminal_device_is_refused() {
        let tree = Tree::new("terminal-device");
        for line in [
            "cat < /dev/tty",
            "cat /dev/tty",
            "echo drawn > /dev/tty",
            "cat < /dev/console",
        ] {
            let refusal = compile_refused(line, &tree.root);
            assert!(
                matches!(refusal.reason, Reason::Interactive(_)),
                "`{line}` was not refused as interactive"
            );
            // The device is the word that has to change, so it is the one quoted back rather than
            // the program, which is usually an ordinary one.
            assert!(
                refusal.text.starts_with("/dev/"),
                "`{line}` was refused without naming the device: {refusal}"
            );
            // One message for a line that reads the device and a line that writes to it, since
            // both spellings are refused and neither remedy is the other's.
            let Reason::Interactive(said) = refusal.reason else {
                unreachable!("refused as interactive above");
            };
            assert!(
                said.contains("command line") && said.contains("draws over"),
                "`{line}` was refused without saying what to do instead: {said}"
            );
        }

        // A pattern is judged by what it worked out to, so an operand reaching the device that way
        // is refused as the plain spelling is. Guarded on the device, because the pattern is matched
        // against this machine's `/dev` and a build container need not have one.
        if Path::new("/dev/tty").exists() {
            let refusal = compile_refused("cat /dev/tt?", &tree.root);
            assert!(
                matches!(refusal.reason, Reason::Interactive(_)),
                "a pattern working out to the device was not refused"
            );
            // `/dev` is a directory nobody vouched for (CMDLINE-4): the refusal is decided from
            // the name the pattern matched there, but it is worded from the operand the planner
            // wrote, not the name read out of `/dev`, which could differ from it.
            assert_eq!(
                refusal.text, "/dev/tt?",
                "the refusal quoted the device name the pattern matched rather than the \
                 planner's own operand: {refusal}"
            );
        }
    }

    /// The list is a convenience, not a ban on the program: the same program doing something that
    /// needs no terminal is an ordinary request.
    #[test]
    fn the_same_program_without_the_interactive_part_is_not_refused() {
        let tree = Tree::new("noninteractive");
        for line in [
            "git rebase --continue",
            "git add .",
            "git commit -m done",
            // A plain fixup commit gets the message `fixup! <subject>` from git, in either spelling.
            "git commit -a --fixup=HEAD",
            "git commit --fixup HEAD",
            "git commit -a --fixup=0a1b2c3d",
            // `amend:` and `reword:` open an editor unless a message source is also given.
            "git commit --fixup=amend:HEAD -m x",
            "git commit --fixup=reword:HEAD --no-edit",
            "git commit --fixup amend:HEAD -m x",
            "git commit --fixup reword:HEAD --no-edit",
        ] {
            let refusal = compile(line, &tree.root, None, &mut without_rules);
            let interactive = matches!(
                refusal.as_ref().err(),
                Some(Stopped::Compile(Refused {
                    reason: Reason::Interactive(_),
                    ..
                }))
            );
            assert!(!interactive, "`{line}` was refused as interactive");
        }
    }

    /// An environment written in front of a step belongs to that step, so a plan shows what each
    /// program will see rather than something accumulated across the line.
    #[test]
    fn an_assignment_belongs_to_the_step_it_was_written_in_front_of() {
        let tree = Tree::new("environment");
        let plan = compiled("cat a | RUST_LOG=debug head -1", &tree.root);
        let steps = plan.steps.steps();
        assert!(steps[0].environment.is_empty());
        assert_eq!(
            steps[1].environment,
            [("RUST_LOG".to_string(), "debug".to_string())]
        );
    }

    /// The line is kept for a reader, and it is context rather than the thing endorsed: two
    /// spellings that compile alike are the same plan.
    #[test]
    fn the_line_is_kept_beside_the_plan_it_compiled_to() {
        let tree = Tree::new("spelling");
        let one = compiled("cat  'a b'", &tree.root);
        let other = compiled("cat \"a b\"", &tree.root);
        assert_eq!(one.steps, other.steps);
        assert_ne!(one.line, other.line);
    }
}

/// Counts the characters a scan reads, so a test can bound the work a line costs and not the time
/// it takes. A clock reading includes whatever else the machine was running, so a bound on elapsed
/// time fails under load on code that did no more work.
#[cfg(test)]
mod counted {
    use std::cell::Cell;

    thread_local! {
        static READ: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn read() {
        READ.set(READ.get() + 1);
    }

    /// Runs `body` and returns what it returned with the characters it read, counting from nothing
    /// on this thread.
    pub(super) fn during<R>(body: impl FnOnce() -> R) -> (R, usize) {
        READ.set(0);
        let result = body();
        (result, READ.get())
    }
}
