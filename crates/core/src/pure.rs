//! Programs whose output is a function of their input.
//!
//! Most of what [`crate::command`] runs is opaque: it might write, it might reach the network, and
//! nothing here can tell, so its output is untrusted and a person approves it. A few programs are
//! different. `wc -l` reading stdin cannot do anything except count lines, so its output is
//! determined by what went in, and a stage like that needs neither a prompt nor a pessimistic
//! label. Trusted input gives trusted output; untrusted input gives untrusted output.
//!
//! That is not a relabel and grants nothing. It is the same reasoning
//! [`crate::policy::Policy::label_model_output`] rests on, applied to a process instead of a model:
//! when the output is a function of the inputs, the output's first label is the meet of theirs.
//!
//! # Eligibility is about (program, argv), never a program alone
//!
//! The temptation is a list of trustworthy program names. That would be wrong, and wrong in a way
//! that fails open, because the two programs anyone would list first are the two that must never be
//! on it.
//!
//! `sed` and `awk` are not filters, they are interpreters, and the program they run is an argument:
//!
//! ```text
//! printf 'x\n' | sed 'w leaked.txt'          # writes a file
//! printf 'x\n' | awk '{system("...")}'       # runs an arbitrary command
//! ```
//!
//! Awk's `system()` reaches the shell this repository excludes, so admitting `awk` would undo the
//! exclusion sideways. Recognising a *safe* sed or awk script means parsing sed's and awk's
//! languages, which is the same trap as parsing a shell string: a parser racing an interpreter it
//! does not control. Neither is eligible, and neither ever becomes eligible.
//!
//! `sort` and `uniq` are ordinary filters with an output file (`sort -o`, and `uniq`'s second
//! operand). They are in the table because the allowlist refuses those shapes: `sort` lists no
//! option that writes or runs a program, and `uniq` admits one operand, so a second is refused.
//!
//! # What a proof establishes
//!
//! [`read_set`] answers with the paths a call reads, and a call it cannot account for gets no
//! answer at all. An answer is a claim that all four hold for that exact argv:
//!
//! 1. it writes no file;
//! 2. it executes nothing and starts no process;
//! 3. it opens no socket;
//! 4. every byte it reads comes from stdin or from a path in the answer.
//!
//! So `wc -l` answers with nothing, meaning stdin was its only input, and `wc -l Cargo.toml`
//! answers with that file. A caller takes the label from the answer: the meet over those paths and
//! over stdin, which is the ordinary rule for a derived value applied to a process.
//!
//! No answer is the conservative case and the default. A program not in [`FILTERS`] gets none, and
//! so do an option the entry does not list, an option written after an operand, an operand a
//! program has no reading for, and a recursive call naming no path.
//!
//! # The options are an allowlist, and that is the whole of why this is safe
//!
//! A list of *bad* options fails open. An option nobody thought of reads as harmless, and one of
//! them is `-S`, which makes BSD grep follow every symlink it meets while walking, so the tree read
//! is not the tree the answer names. An abbreviation fails open the same way: `--recursi` is not
//! `--recursive` to a matcher and is exactly `--recursive` to the program.
//!
//! So each entry lists the options it recognises, spelled exactly, and anything else refuses the
//! call. An option that takes a value says so, and its value is skipped whether it is attached or
//! is the next word, so it is never counted as an operand: `grep -A 1 -r TODO` walks the working
//! directory and names no path, and a count read as the pattern would have left `TODO` standing in
//! for the tree.
//!
//! # An option after an operand proves nothing
//!
//! GNU's option parser reads an option anywhere in argv. BSD `head`, `tail`, `wc` and `cut` stop
//! reading options at the first operand, and so does GNU with `POSIXLY_CORRECT` set, so a word
//! spelled like an option after it is a file: `head a.md -n secret.txt` prints `secret.txt` as
//! well as `a.md`. The two readings name different files, so a call with such a word proves
//! nothing. `-` alone is not such a word: both read it as an operand wherever it is written.
//!
//! What that operand names differs instead. GNU and BSD `cut` and `grep` read standard input for
//! it, while BSD `head`, `tail` and `wc` open a file called `-`, so for those three it is counted
//! as a path.
//!
//! # An option that supplies the instruction is excluded, not parsed
//!
//! Which operand is a file depends on how many of them the program was told to treat as its
//! instruction, and an option can supply that instruction instead: `grep -e pattern file` puts the
//! pattern behind `-e`, so counting operands no longer says which is which. Recognising that means
//! tracking what each option means rather than what it consumes, which is the option-parsing race
//! this module exists to avoid, so the option is excluded and the call proves nothing.
//!
//! # Resolve the program, do not trust the name
//!
//! A name is not a program. On the machine this was developed against, `grep` resolves to `ugrep`, a
//! different implementation with a far larger option surface. `$PATH` and shell aliases both decide
//! what a name means, so a caller must match on what the name resolved to and record it. This module
//! judges a resolved program; finding out what a name resolves to is the caller's job.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A program that reads stdin and the paths it is given, and does nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filter {
    /// The program's name, as resolved.
    pub program: &'static str,
    /// Every option a call may use. Anything else refuses the call.
    ///
    /// An allowlist rather than a list of bad options, because a list of bad options fails open:
    /// an option nobody thought of is read as harmless, and one of them is `-S`, which makes BSD
    /// grep follow symlinks out of the tree it was pointed at.
    pub flags: &'static [Flag],
    /// Options that must never appear in [`Filter::flags`], with the reason kept.
    ///
    /// Absence is what refuses them, so this list changes nothing. It is here because absence is
    /// easy to reverse by accident and says nothing about why, and because a test asserts the two
    /// lists stay disjoint.
    pub excluded: &'static [&'static str],
    /// How the program's parser reads a short option.
    pub spelling: Spelling,
    /// Whether `-20` is a count this program accepts.
    ///
    /// `head`, `tail` and `grep` all take a number that way, and it is a spelling rather than an
    /// option: there is no letter to look up.
    pub numeric: bool,
    /// How many non-flag arguments are *not* files.
    ///
    /// Operand meaning is per-program and cannot be generalised. `wc FILE` reads a file, while
    /// `grep PATTERN` takes a pattern and `tr SET1 SET2` takes two character sets. So each program
    /// says how many operands are part of its instruction, and anything beyond that count is a
    /// path.
    pub operands: usize,
    /// Whether an operand past [`Filter::operands`] is a file the program reads.
    ///
    /// True where the audit establishes that a trailing operand is an input path and nothing else,
    /// as with `wc FILE` and `grep PATTERN FILE`. False where the program has no reading for one at
    /// all: `tr` takes two character sets and reads only stdin, so a third operand is a call
    /// nothing here recognises rather than a file, and it proves nothing.
    pub reads_files: bool,
    /// Whether a file operand of `-` names standard input under every implementation.
    ///
    /// GNU reads standard input for it, and so do BSD `cut` and `grep`. BSD `head`, `tail` and `wc`
    /// open a file called `-`, so for them it stays in the answer as a path: the answer then covers
    /// the file one reads, and the caller's meet over stdin covers the stream the other reads.
    /// False for a program that reads no file, where a `-` past its instruction is an operand it
    /// has no reading for.
    pub dash_is_stdin: bool,
    /// What a call naming no path operand reads.
    ///
    /// Standard input for a filter such as `wc`. The working directory for `ls` and `du`, which
    /// both implementations report on when given no path, so `ls -la` reads what `ls -la .` reads.
    /// Nothing the answer can name for `stat`, which BSD points at its standard input's metadata
    /// and GNU refuses, so a call without a path proves nothing.
    pub with_no_path: WithNoPath,
    /// The most operands past [`Filter::operands`] a call may carry, counting a `-`.
    ///
    /// `uniq INPUT OUTPUT` writes its second operand, so the entry admits one. `diff` compares two.
    /// A `-` counts here although [`Filter::dash_is_stdin`] keeps it out of the answer, because
    /// `uniq - out` has an output operand in the position a path would have been left out of.
    pub most_paths: Option<usize>,
    /// The variables that change what the program reads or how it reads its arguments.
    ///
    /// A step whose program inherits one of them is not proven, because the audit is of the
    /// arguments on the line and the variable adds to them or changes their reading: BSD grep puts
    /// `GREP_OPTIONS` in front of its arguments, so `GREP_OPTIONS=-S` makes a walk follow links out
    /// of the tree the answer names. A variable that only changes how the output is drawn, such as
    /// a locale or a colour, is not listed, and neither is `POSIXLY_CORRECT`: it makes GNU stop
    /// reading options at the first operand, and [`reads`] already proves nothing from a call
    /// whose reading that would change.
    pub environment: &'static [&'static str],
}

/// How a program's parser reads a word that begins with one dash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spelling {
    /// As getopt does: letters may be bundled, and a value may be attached to its letter.
    Getopt,
    /// As one whole option, with its value as the next word. For a program whose parser is not
    /// getopt's: `xxd` reads `-ps` as one option and `-pu` as `-p` with the rest ignored, so a
    /// bundle or an attached value is a spelling the entry would have to guess at, and the call is
    /// refused.
    WholeWords,
}

/// What a call that names no path operand reads, as both implementations behind a name read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithNoPath {
    /// Standard input, which the caller's meet already covers.
    Stdin,
    /// The working directory, so the answer is the directory the line runs in, spelled `.`.
    WorkingDirectory,
    /// Nothing the answer can name, so such a call proves nothing.
    Refused,
}

/// One option a program in the table may be called with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// The exact spelling, `-c` or `--bytes`. Matched whole: an abbreviation of a long option is
    /// not this option, because deciding which option `--recursi` abbreviates is the option
    /// parsing this module refuses to do.
    pub spelling: &'static str,
    /// What it does to the proof.
    pub effect: Effect,
}

/// What one option does to what a call reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Changes nothing about what is read.
    Plain,
    /// Takes a value, which is part of the instruction and never a path.
    ///
    /// The value is skipped wherever it is written, attached or as the next argument, so it cannot
    /// be counted as an operand. A value counted as an operand is what makes `grep -A 1 -r x` look
    /// like a call naming a path when it names none.
    Takes,
    /// Makes the program read each path operand as a tree rather than as one file.
    ///
    /// The paths are the same paths, so the answer is unchanged and the caller's meet is taken over
    /// whole subtrees. A recursive call naming no path reads what [`Filter::with_no_path`] says,
    /// with standard input read as the working directory.
    Recursive,
    /// Takes a value that supplies the instruction in place of the first operands.
    ///
    /// `grep -e TODO notes.txt` puts the pattern behind `-e`, so no operand is the pattern and
    /// every operand is a path: with one given, the entry's [`Filter::operands`] count is zero. The
    /// value is skipped as [`Effect::Takes`] skips it. Only the value spellings are read, `-e VALUE`,
    /// `-eVALUE`, `--regexp VALUE` and `--regexp=VALUE`; inside a bundle (`-ie`) where the value sits
    /// would be a guess, so a bundle holding it is refused.
    Instruction,
    /// Takes one of a few fixed words, attached with `=` and never as the next word.
    ///
    /// For an option whose value is optional under one implementation: `--color` alone takes no
    /// value under GNU grep and BSD grep reads `--color=WHEN` only attached, so a separate word
    /// after it would be the value to one and the pattern to the other. Attached, every word listed
    /// is a setting of how the output is drawn and names nothing read.
    Word(&'static [&'static str]),
}

/// Shorthand for an option that changes nothing about what is read.
const fn plain(spelling: &'static str) -> Flag {
    Flag {
        spelling,
        effect: Effect::Plain,
    }
}

/// Shorthand for an option whose value is part of the instruction.
const fn takes(spelling: &'static str) -> Flag {
    Flag {
        spelling,
        effect: Effect::Takes,
    }
}

/// Shorthand for an option whose value supplies the instruction, as `grep -e` does.
const fn instruction(spelling: &'static str) -> Flag {
    Flag {
        spelling,
        effect: Effect::Instruction,
    }
}

/// Shorthand for an option taking one of `words`, attached with `=`.
const fn word(spelling: &'static str, words: &'static [&'static str]) -> Flag {
    Flag {
        spelling,
        effect: Effect::Word(words),
    }
}

/// When to draw a match in colour: the words GNU and BSD grep both take for `--color`.
const WHEN: &[&str] = &["never", "always", "auto"];

/// Every program eligible for label pass-through.
///
/// Short on purpose. Each entry is a claim that no argument can make the program write, execute, or
/// read anything but stdin and the paths it was given, and that claim was checked against the
/// program's own option list rather than assumed from what it is usually used for. The entry is
/// matched by the name a program resolved to and either the GNU or the BSD implementation may be
/// the one behind it, so an option is listed only where each one that accepts it reads the same
/// files for it and takes its value the same way. One that rejects it, as BSD `wc` rejects every
/// long option, reads nothing.
pub const FILTERS: &[Filter] = &[
    Filter {
        program: "wc",
        flags: &[
            plain("-c"),
            plain("-l"),
            plain("-m"),
            plain("-w"),
            plain("-L"),
            plain("--bytes"),
            plain("--chars"),
            plain("--lines"),
            plain("--words"),
            plain("--max-line-length"),
        ],
        // Names a file holding the names of more, so the files actually read would appear nowhere
        // in the answer.
        excluded: &["--files0-from"],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    Filter {
        program: "head",
        flags: &[
            takes("-c"),
            takes("-n"),
            plain("-q"),
            plain("-v"),
            takes("--bytes"),
            takes("--lines"),
            plain("--quiet"),
            plain("--silent"),
            plain("--verbose"),
        ],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: true,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    Filter {
        program: "tail",
        flags: &[
            takes("-c"),
            takes("-n"),
            plain("-q"),
            plain("-v"),
            takes("--bytes"),
            takes("--lines"),
            plain("--quiet"),
            plain("--silent"),
            plain("--verbose"),
        ],
        // Following never terminates, so a stage using it would never finish, and --pid waits on a
        // process this knows nothing about.
        excluded: &["-f", "-F", "--follow", "--retry", "--pid"],
        spelling: Spelling::Getopt,
        numeric: true,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    Filter {
        program: "cut",
        flags: &[
            takes("-b"),
            takes("-c"),
            takes("-f"),
            takes("-d"),
            plain("-s"),
            plain("-n"),
            takes("--bytes"),
            takes("--characters"),
            takes("--fields"),
            takes("--delimiter"),
            takes("--output-delimiter"),
            plain("--complement"),
            plain("--only-delimited"),
        ],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // SET1 and SET2 are character sets, not files. tr reads only stdin.
    Filter {
        program: "tr",
        flags: &[
            plain("-c"),
            plain("-C"),
            plain("-d"),
            plain("-s"),
            plain("-t"),
            plain("-u"),
            plain("--complement"),
            plain("--delete"),
            plain("--squeeze-repeats"),
            plain("--truncate-set1"),
        ],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 2,
        reads_files: false,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // The first operand is the pattern; anything after it is a path.
    Filter {
        program: "grep",
        flags: &[
            plain("-i"),
            plain("-v"),
            plain("-n"),
            plain("-c"),
            plain("-l"),
            plain("-L"),
            plain("-o"),
            plain("-q"),
            plain("-s"),
            plain("-h"),
            plain("-H"),
            plain("-w"),
            plain("-x"),
            plain("-a"),
            plain("-b"),
            plain("-E"),
            plain("-F"),
            plain("-G"),
            plain("-P"),
            plain("--ignore-case"),
            plain("--invert-match"),
            plain("--line-number"),
            plain("--count"),
            plain("--files-with-matches"),
            plain("--files-without-match"),
            plain("--only-matching"),
            plain("--quiet"),
            plain("--silent"),
            plain("--no-messages"),
            plain("--no-filename"),
            plain("--with-filename"),
            plain("--word-regexp"),
            plain("--line-regexp"),
            plain("--text"),
            plain("--byte-offset"),
            plain("--extended-regexp"),
            plain("--fixed-strings"),
            plain("--basic-regexp"),
            plain("--perl-regexp"),
            takes("-A"),
            takes("-B"),
            takes("-C"),
            takes("-m"),
            takes("--after-context"),
            takes("--before-context"),
            takes("--max-count"),
            // Both only narrow which of the named paths are read, so the answer still covers what
            // was read.
            takes("--include"),
            takes("--exclude"),
            // Supply the pattern, so every operand after them is a path. Given more than once,
            // each supplies another pattern and reads nothing.
            instruction("-e"),
            instruction("--regexp"),
            // Colour is how a match is drawn. Only the attached spelling is read: a bare --color
            // takes no value under GNU and none is optional under BSD.
            word("--color", WHEN),
            word("--colour", WHEN),
            Flag {
                spelling: "-r",
                effect: Effect::Recursive,
            },
            Flag {
                spelling: "--recursive",
                effect: Effect::Recursive,
            },
        ],
        excluded: &[
            // -f and --exclude-from name files of patterns that do not look like file operands:
            // `grep -f ~/.ssh/id_rsa` would read a key in as patterns while the answer named
            // nothing.
            "-f",
            "--file",
            "--exclude-from",
            // -R and -S follow symlinks while walking, so the tree read is not the tree the answer
            // names. -r walks the same paths without leaving them, under both implementations.
            "-R",
            "--dereference-recursive",
            "-S",
            // -d read makes grep read a directory as a file, and which of read, skip and recurse
            // it was given is in the value rather than in the option.
            "-d",
            "--directories",
            "-D",
            "--devices",
            // BSD gives --context an optional value, so a separate word after it is the pattern
            // there and the value under GNU. -C takes a required value under both.
            "--context",
        ],
        spelling: Spelling::Getopt,
        numeric: true,
        operands: 1,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        // BSD grep puts this in front of the arguments on the line.
        environment: &["GREP_OPTIONS"],
    },
    // Operates on the string it is given rather than on a file of that name.
    Filter {
        program: "basename",
        flags: &[plain("-a"), takes("-s")],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 2,
        reads_files: false,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    Filter {
        program: "dirname",
        flags: &[],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 1,
        reads_files: false,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // Takes no input at all: it reports the working directory, which the user established, so it
    // reads neither a path nor stdin.
    Filter {
        program: "pwd",
        flags: &[plain("-L"), plain("-P")],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: false,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // Reads each named path's directory entries and metadata, never a file's contents. With no path
    // it lists the working directory, which the answer cannot name. -L and -H follow links to a
    // target the answer does not name, and the options that take a value (--hide, -I, -w, -T) or
    // differ between GNU and BSD (-G, --color, -D) are left out.
    Filter {
        program: "ls",
        flags: &[
            plain("-1"),
            plain("-a"),
            plain("-A"),
            plain("-d"),
            plain("-F"),
            plain("-h"),
            plain("-i"),
            plain("-l"),
            plain("-n"),
            plain("-p"),
            plain("-r"),
            plain("-S"),
            plain("-t"),
            plain("--all"),
            plain("--almost-all"),
            plain("--directory"),
            plain("--reverse"),
            Flag {
                spelling: "-R",
                effect: Effect::Recursive,
            },
            Flag {
                spelling: "--recursive",
                effect: Effect::Recursive,
            },
        ],
        excluded: &[
            "-L",
            "-H",
            "--dereference",
            "--dereference-command-line",
            "--color",
        ],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::WorkingDirectory,
        most_paths: None,
        environment: &[],
    },
    Filter {
        program: "cat",
        flags: &[
            plain("-b"),
            plain("-e"),
            plain("-n"),
            plain("-s"),
            plain("-t"),
            plain("-u"),
            plain("-v"),
            plain("--number"),
            plain("--number-nonblank"),
            plain("--squeeze-blank"),
        ],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // Without -o, --output, --compress-program, -T, --temporary-directory, --files0-from or
    // --random-source, which write a file, run a program, or name a file of names. -S is left out
    // because the two implementations read its unit suffixes differently. The scratch files sort
    // spills to under TMPDIR hold bytes it was given and are named by the program, never by the call.
    Filter {
        program: "sort",
        flags: &[
            plain("-b"),
            plain("-c"),
            plain("-C"),
            plain("-d"),
            plain("-f"),
            plain("-g"),
            plain("-h"),
            plain("-i"),
            plain("-M"),
            plain("-m"),
            plain("-n"),
            plain("-r"),
            plain("-s"),
            plain("-u"),
            plain("-V"),
            plain("-z"),
            takes("-k"),
            takes("-t"),
            plain("--ignore-leading-blanks"),
            plain("--ignore-case"),
            plain("--numeric-sort"),
            plain("--reverse"),
            plain("--stable"),
            plain("--unique"),
            takes("--key"),
            takes("--field-separator"),
        ],
        excluded: &[
            "-o",
            "--output",
            "--compress-program",
            "-T",
            "--temporary-directory",
            "--files0-from",
            "--random-source",
            "-S",
            "--buffer-size",
        ],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // The second operand of `uniq INPUT OUTPUT` is a file it writes, so at most one operand is
    // admitted. -D, -w and -z exist under one implementation only and are left out.
    Filter {
        program: "uniq",
        flags: &[
            plain("-c"),
            plain("-d"),
            plain("-i"),
            plain("-u"),
            takes("-f"),
            takes("-s"),
        ],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: Some(1),
        environment: &[],
    },
    // Two paths compared, never a tree: GNU `-r` follows a link to a directory, -l pipes through
    // `pr`, and -X and --from-file name files of names. Both operands are read, so both are in the
    // answer. A directory operand compares the file of the same name inside it, which is a file
    // beneath a path the answer already names.
    Filter {
        program: "diff",
        flags: &[
            plain("-a"),
            plain("-b"),
            plain("-B"),
            plain("-c"),
            plain("-i"),
            plain("-p"),
            plain("-q"),
            plain("-s"),
            plain("-u"),
            plain("-w"),
            takes("-C"),
            takes("-L"),
            takes("-U"),
            plain("--brief"),
            plain("--ignore-case"),
            plain("--ignore-all-space"),
            plain("--ignore-space-change"),
            plain("--ignore-blank-lines"),
            plain("--text"),
        ],
        excluded: &[
            "-r",
            "--recursive",
            "-l",
            "--paginate",
            "-X",
            "--exclude-from",
            "--from-file",
            "--to-file",
        ],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: Some(2),
        environment: &[],
    },
    // Reports a path's metadata. GNU -c names a format and BSD has no -c, which then reads nothing.
    // -f is a format under BSD and a flag under GNU, and -t a time format under BSD and a flag under
    // GNU, so neither is listed. With no path BSD reports on standard input.
    Filter {
        program: "stat",
        flags: &[takes("-c"), takes("--format")],
        excluded: &["-f", "-t", "-L", "--dereference"],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Refused,
        most_paths: None,
        environment: &[],
    },
    // Walks each named path and reports sizes from metadata. With no path it walks the working
    // directory. -L and -H follow links out of the tree, and -X, --exclude-from and --files0-from
    // name files of names.
    Filter {
        program: "du",
        flags: &[
            plain("-a"),
            plain("-c"),
            plain("-h"),
            plain("-k"),
            plain("-m"),
            plain("-s"),
            plain("-x"),
            takes("-d"),
            plain("--summarize"),
            plain("--total"),
            plain("--human-readable"),
            takes("--max-depth"),
        ],
        excluded: &[
            "-L",
            "-H",
            "--dereference",
            "-X",
            "--exclude-from",
            "--files0-from",
        ],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::WorkingDirectory,
        most_paths: None,
        environment: &[],
    },
    // Prints each line of its input reversed. It takes no option under BSD and only --help and
    // --version under util-linux, which read nothing, so none is listed. BSD opens a file called
    // `-`, so it is a path here.
    Filter {
        program: "rev",
        flags: &[],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // Compares two sorted files line by line. Both implementations read `-` as standard input, and
    // each takes exactly two operands, so a call naming fewer is one neither reads and proves
    // nothing (`most_paths` and the count below). -i is BSD's and GNU's alike; GNU's long options
    // and --output-delimiter are left out because BSD has none of them.
    Filter {
        program: "comm",
        flags: &[plain("-1"), plain("-2"), plain("-3"), plain("-i")],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Refused,
        most_paths: Some(2),
        environment: &[],
    },
    // Compares two files byte by byte. A third and fourth operand are byte offsets under both
    // implementations, which this table has no reading for, so at most two operands are admitted,
    // and -i and -n, whose values are offsets and counts with suffixes the two read differently,
    // are left out.
    Filter {
        program: "cmp",
        flags: &[plain("-l"), plain("-s"), plain("-b")],
        excluded: &["-i", "--ignore-initial", "-n", "--bytes"],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Refused,
        most_paths: Some(2),
        environment: &[],
    },
    // Prints where a link leads, from the link's own metadata, and opens no file. -f follows every
    // link on the way to name a file the answer does not, and GNU and BSD differ on -e and -m, so
    // none of those is listed. With no path BSD reads nothing and GNU refuses.
    Filter {
        program: "readlink",
        flags: &[plain("-n")],
        excluded: &["-f", "-e", "-m", "--canonicalize"],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Refused,
        most_paths: None,
        environment: &[],
    },
    // Dumps the bytes it reads. An operand beginning with `+` is an offset into the input under
    // both implementations, which this table has no reading for, so a call holding one is refused
    // ([`offset_operand`]), and BSD opens a file called `-`, so `-` is a path. -A, -j, -N and -t
    // take a value; a type or address letter names nothing read. The single-letter formats (-a,
    // -b, -c, -d, -o, -x) are the ones both implementations read alike.
    Filter {
        program: "od",
        flags: &[
            plain("-a"),
            plain("-b"),
            plain("-c"),
            plain("-d"),
            plain("-o"),
            plain("-x"),
            plain("-v"),
            takes("-A"),
            takes("-j"),
            takes("-N"),
            takes("-t"),
        ],
        excluded: &[],
        spelling: Spelling::Getopt,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: false,
        with_no_path: WithNoPath::Stdin,
        most_paths: None,
        environment: &[],
    },
    // Dumps the bytes it reads as hexadecimal. The second operand is a file it writes, so at most
    // one is admitted, and -r turns a dump back into bytes and writes them, so it is left out with
    // the options that name a variable or colour the output from the environment. Its options are
    // single words spelled with one dash, and a value is the next word.
    Filter {
        program: "xxd",
        flags: &[
            plain("-a"),
            plain("-b"),
            plain("-d"),
            plain("-e"),
            plain("-p"),
            plain("-ps"),
            plain("-u"),
            takes("-c"),
            takes("-g"),
            takes("-l"),
            takes("-o"),
            takes("-s"),
        ],
        excluded: &["-r", "-revert", "-i", "-include", "-n", "-name", "-R"],
        spelling: Spelling::WholeWords,
        numeric: false,
        operands: 0,
        reads_files: true,
        dash_is_stdin: true,
        with_no_path: WithNoPath::Stdin,
        most_paths: Some(1),
        environment: &[],
    },
];

/// The programs that print a digest of each file they read, which take one entry each because
/// the table is keyed by name. `-c` and `--check` read a file of names and digests and open the
/// files it names, which the answer would not hold, so they are left out. The options listed are
/// the ones the macOS digest program and GNU coreutils both read, and both read `-` as standard
/// input.
const DIGESTS: [&str; 6] = [
    "md5sum",
    "sha1sum",
    "sha224sum",
    "sha256sum",
    "sha384sum",
    "sha512sum",
];

/// The entry every program of [`DIGESTS`] is read under.
const DIGEST: Filter = Filter {
    program: "md5sum",
    flags: &[
        plain("-b"),
        plain("-t"),
        plain("-z"),
        plain("--binary"),
        plain("--text"),
        plain("--tag"),
        plain("--zero"),
    ],
    excluded: &["-c", "--check"],
    spelling: Spelling::Getopt,
    numeric: false,
    operands: 0,
    reads_files: true,
    dash_is_stdin: true,
    with_no_path: WithNoPath::Stdin,
    most_paths: None,
    environment: &[],
};

/// Programs that must never be eligible, whatever their arguments.
///
/// Held explicitly rather than left absent so the reason survives, and so a test can assert they
/// stay out. Absence is easy to reverse by accident; a named exclusion is not.
///
/// `jq` is an interpreter like `sed` and `awk`: its program is an argument, and `env` and `$ENV`
/// read every variable the program inherits, so what it prints can hold a credential from the
/// environment. `rg` reads `.gitignore`, `.ignore` and `.rgignore` in each directory it walks, and
/// those files decide which of the files beneath them it searches, so what a call prints is decided
/// by files the line does not name; `--pre` runs a program on each file and `RIPGREP_CONFIG_PATH`
/// adds options the line does not show.
pub const NEVER: &[&str] = &[
    "sed", "awk", "gawk", "perl", "python", "python3", "ruby", "sh", "bash", "zsh", "tee", "dd",
    "xargs", "find", "jq", "rg",
];

/// The paths a resolved program with these arguments reads, or `None` where nothing here can say.
///
/// `Some(paths)` is a claim that the call writes no file, starts no process, opens no socket, and
/// reads nothing except stdin and the paths returned. `Some(&[])` says stdin was its only input.
///
/// Conservative by construction: an unknown program, an option the entry does not list, an option
/// written after an operand, an operand the program has no reading for, a call with more operands
/// than the entry admits, a call without the path the entry needs, and a recursive call naming no
/// path all answer `None`, and `None` means the caller keeps the opaque default.
pub fn read_set(program: &str, args: &[String]) -> Option<Vec<String>> {
    let reads = reads(program, args)?;
    let mut paths: Vec<String> = reads
        .positions
        .into_iter()
        .map(|at| args[at].clone())
        .collect();
    if reads.working_directory {
        paths.push(WORKING_DIRECTORY.to_string());
    }
    Some(paths)
}

/// How [`read_set`] spells the working directory where a call reads it without naming it.
pub const WORKING_DIRECTORY: &str = ".";

/// What a call reads besides standard input, as [`reads`] answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reads {
    /// The index in `args` of each argument read as a path, in order.
    pub positions: Vec<usize>,
    /// Whether the call reads the working directory without naming it, as `ls -la` and
    /// `grep -r TODO` do.
    pub working_directory: bool,
}

/// Where in `args` the paths of [`read_set`] are, and whether it also reads the working directory
/// it names nowhere, or `None` where [`read_set`] answers `None`.
///
/// Every other argument is part of the instruction or names standard input: an option, an option's
/// value, an operand the entry reads as an instruction such as grep's pattern, and a `-` the entry
/// reads as standard input. A caller that has to know which words are read as files, and which are
/// handed to the program as text it may print, asks this.
pub fn reads(program: &str, args: &[String]) -> Option<Reads> {
    // A path resolves to a file name; the table names programs.
    let name = program_name(program);

    if NEVER.contains(&name) {
        return None;
    }

    let filter = entry_for(name)?;

    // What the entry makes of each word, were it read as an option. Which of these readings stand
    // is decided by [`roles_of`] from the readings alone.
    let recognised: Vec<Option<Argument>> = args.iter().map(|arg| recognise(filter, arg)).collect();
    let roles = roles_of(&recognised)?;
    let Walked {
        operands: at,
        recursing,
        instructed,
    } = walk(&roles)?;
    // `walk` proves positions in `roles`, which holds one role per word of `args`. A position
    // with no word proves nothing rather than panicking.
    let operands: Vec<(usize, &str)> = at
        .into_iter()
        .map(|at| args.get(at).map(|arg| (at, arg.as_str())))
        .collect::<Option<_>>()?;
    let instruction_operands = if instructed { 0 } else { filter.operands };

    // The first `operands` of them are part of the instruction, such as grep's pattern or tr's
    // character sets. Beyond that they are paths, except a `-` the entry says names standard input:
    // the caller's meet covers that already, and it is not a file anybody vouched for.
    let paths: Vec<usize> = operands
        .iter()
        .skip(instruction_operands)
        .filter(|(_, operand)| !(filter.dash_is_stdin && *operand == "-"))
        .map(|(index, _)| *index)
        .collect();

    if !paths.is_empty() && !filter.reads_files {
        return None;
    }
    // A call naming no operand past its instruction reads what its entry says such a call reads.
    // A recursive one walks the working directory: BSD grep and GNU grep from 2.11 do, and an older
    // GNU grep reads standard input instead, which the caller's meet covers already, so answering
    // with the directory covers what either reads. A `-` is an operand here although it is left out
    // of the paths, so `grep -r TODO -` takes the branch below and proves nothing.
    let mut working_directory = false;
    if operands.len() <= instruction_operands {
        match (filter.with_no_path, recursing) {
            (WithNoPath::Refused, _) => return None,
            (WithNoPath::WorkingDirectory, _) | (WithNoPath::Stdin, true) => {
                working_directory = true;
            }
            (WithNoPath::Stdin, false) => {}
        }
    } else if recursing && paths.is_empty() {
        return None;
    }
    if offset_operand(name, &operands) {
        return None;
    }
    // Counted before a `-` is dropped: `uniq - out` names its output where an input would be.
    if filter
        .most_paths
        .is_some_and(|most| operands.len().saturating_sub(instruction_operands) > most)
    {
        return None;
    }

    Some(Reads {
        positions: paths,
        working_directory,
    })
}

/// The role of each word of a call, given what [`recognise`] makes of each word read as an
/// option, or `None` where a word whose recognition decides its role has no reading (CMDLINE-8).
///
/// The word after an option that takes the next word is its value, and what `recognise` made of
/// it is ignored. Past `--` a word is an operand however it is spelled, which is what the program
/// itself does: reading `-i` after one as an option would leave a file the program opens out of
/// the answer, and what `recognise` made of it is ignored too. Every other word has the role
/// `recognise` gives it, which is never [`Argument::Value`].
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is Some ==> crate::spec::roles_follow(recognised@, r->Some_0@),
        r is None ==> forall|other: Seq<Argument>| !crate::spec::roles_follow(
            recognised@,
            other,
        ),
))]
fn roles_of(recognised: &[Option<Argument>]) -> Option<Vec<Argument>> {
    let mut roles: Vec<Argument> = Vec::new();
    let mut ended = false;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= recognised.len(),
            roles.len() == at,
            crate::spec::roles_follow(recognised@.take(at as int), roles@),
            ended == crate::spec::ended_before(roles@, at as int),
        decreases recognised.len() - at,
    ))]
    while at < recognised.len() {
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let a_value = at > 0 && takes_next(roles[at - 1]);
        let role = if a_value {
            Argument::Value
        } else if ended {
            Argument::Operand
        } else {
            match recognised[at] {
                Some(Argument::Value) | None => {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert forall|other: Seq<Argument>| !crate::spec::roles_follow(
                            recognised@,
                            other,
                        ) by {
                            if crate::spec::roles_follow(recognised@, other) {
                                crate::spec::lemma_no_role_at(recognised@, roles@, other);
                            }
                        }
                    }
                    return None;
                }
                Some(role) => role,
            }
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            let pushed = roles@.push(role);
            assert(recognised@.take(at as int + 1).drop_last() =~= recognised@.take(at as int));
            assert(recognised@.take(at as int + 1)[at as int] == recognised@[at as int]);
            if at > 0 {
                assert(pushed[at as int - 1] == roles@[at as int - 1]);
            }
            crate::spec::lemma_ended_before_push(roles@, role);
            crate::spec::lemma_roles_follow_push(
                recognised@.take(at as int + 1),
                roles@,
                role,
            );
        }
        if role == Argument::EndOfFlags {
            ended = true;
        }
        roles.push(role);
        at += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(recognised@.take(at as int) =~= recognised@);
    }
    Some(roles)
}

/// What [`walk`] found in a call: where its operands are, and whether an option made the call
/// recursive or supplied the instruction.
#[cfg_attr(verus_keep_ghost, verus_verify)]
struct Walked {
    /// The index of each word read as an operand, in order.
    operands: Vec<usize>,
    /// Whether an option made the program read its path operands as trees.
    recursing: bool,
    /// Whether an option supplied the instruction, so no operand is part of it.
    instructed: bool,
}

/// The operands of a call whose words have the roles `roles`, or `None` where the call has no
/// reading the table can answer for (CMDLINE-8).
///
/// A call is refused where an option that takes the next word is the last word, since the program
/// refuses it too, and where an option follows an operand, since GNU reads it as an option and a
/// program that stops reading options at its first operand opens it as a file. `--` is one of
/// them: past an operand it names a file too. A value is a word only an option before it takes.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is Some <==> crate::spec::walkable(roles@),
        r is Some ==> r->Some_0.operands@ == crate::spec::operand_positions(roles@),
        r is Some ==> r->Some_0.recursing == crate::spec::some_role(roles@, Argument::Recursive),
        r is Some ==> r->Some_0.instructed == (
            crate::spec::some_role(roles@, Argument::Instruction)
                || crate::spec::some_role(roles@, Argument::InstructionInTheNextWord)),
))]
fn walk(roles: &[Argument]) -> Option<Walked> {
    let mut operands: Vec<usize> = Vec::new();
    let mut recursing = false;
    let mut instructed = false;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= roles.len(),
            crate::spec::walkable_to(roles@, at as int),
            operands@ == crate::spec::operand_positions(roles@.take(at as int)),
            (operands.len() > 0) == crate::spec::some_role(
                roles@.take(at as int),
                Argument::Operand,
            ),
            recursing == crate::spec::some_role(roles@.take(at as int), Argument::Recursive),
            instructed == (crate::spec::some_role(roles@.take(at as int), Argument::Instruction)
                || crate::spec::some_role(
                roles@.take(at as int),
                Argument::InstructionInTheNextWord,
            )),
        decreases roles.len() - at,
    ))]
    while at < roles.len() {
        let role = roles[at];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(roles@.take(at as int + 1).drop_last() =~= roles@.take(at as int));
            assert(roles@.take(at as int + 1).last() == role);
        }
        let takes_the_next_word = takes_next(role);
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let after_an_operand = !operands.is_empty() && is_an_option(role);
        if after_an_operand {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::readable_at(roles@, at as int));
            }
            return None;
        }
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let missing_its_value =
            takes_the_next_word && (at + 1 >= roles.len() || roles[at + 1] != Argument::Value);
        if missing_its_value {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::readable_at(roles@, at as int));
            }
            return None;
        }
        // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
        let stray_value = role == Argument::Value && (at == 0 || !takes_next(roles[at - 1]));
        if stray_value {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!crate::spec::readable_at(roles@, at as int));
            }
            return None;
        }
        if role == Argument::Recursive {
            recursing = true;
        }
        if role == Argument::Instruction || role == Argument::InstructionInTheNextWord {
            instructed = true;
        }
        if role == Argument::Operand {
            operands.push(at);
        }
        at += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(roles@.take(at as int) =~= roles@);
    }
    Some(Walked {
        operands,
        recursing,
        instructed,
    })
}

/// Whether `role` is an option that takes the next word as its value.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::takes_the_next_word(role),
))]
fn takes_next(role: Argument) -> bool {
    role == Argument::FlagTakingTheNextWord || role == Argument::InstructionInTheNextWord
}

/// Whether `role` is an option: `--` included, an operand and an option's value not.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::is_an_option(role),
))]
fn is_an_option(role: Argument) -> bool {
    role != Argument::Operand && role != Argument::Value
}

/// The variables [`Filter::environment`] names for this program, or `None` where the table has
/// no entry for it.
pub fn environment_of(program: &str) -> Option<&'static [&'static str]> {
    entry_for(program_name(program)).map(|filter| filter.environment)
}

/// Whether an operand of `od` may be an offset into its input rather than a file: one written
/// `+OFFSET`, which both implementations read so where it follows the files, and GNU reads so in
/// a second operand that begins with a digit as well. Either is a reading this table has none for.
/// No operand is parsed: any operand beginning with `+`, and any after the first beginning with an
/// ASCII digit, counts.
fn offset_operand(name: &str, operands: &[(usize, &str)]) -> bool {
    let firsts: Vec<Option<char>> = operands
        .iter()
        .map(|(_, operand)| operand.chars().next())
        .collect();
    name == "od" && may_be_an_offset(&firsts)
}

/// Whether, given the first character of each `od` operand in order, one of them may be an offset:
/// a `+` anywhere, or an ASCII digit after the first operand.
#[expect(
    clippy::manual_range_contains,
    reason = "Verus reads a comparison and not a range, and this function's contract is proved"
)]
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == crate::spec::may_be_an_offset(firsts@),
))]
fn may_be_an_offset(firsts: &[Option<char>]) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= firsts.len(),
            forall|i: int| 0 <= i < at ==> !crate::spec::offset_at(i, #[trigger] firsts@[i]),
        decreases firsts.len() - at,
    ))]
    while at < firsts.len() {
        if let Some(first) = firsts[at] {
            // A line of its own, so the mutation in verify/mutations.txt can rewrite it.
            let digit_after_the_first = at > 0 && first >= '0' && first <= '9';
            if first == '+' || digit_after_the_first {
                return true;
            }
        }
        at += 1;
    }
    false
}

/// The entry a program of this name is read under: its own in [`FILTERS`], or [`DIGEST`] for a
/// name in [`DIGESTS`].
fn entry_for(name: &str) -> Option<&'static Filter> {
    FILTERS
        .iter()
        .find(|filter| filter.program == name)
        .or_else(|| DIGESTS.contains(&name).then_some(&DIGEST))
}

/// The file name part of a program path, so `/usr/bin/wc` matches `wc`.
fn program_name(program: &str) -> &str {
    program
        .rsplit_once('/')
        .map(|(_, name)| name)
        .unwrap_or(program)
}

/// What one argument is to the program it was given to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify, derive(Structural))]
pub(crate) enum Argument {
    /// `--`, after which nothing is an option.
    EndOfFlags,
    /// An option that changes nothing about what is read.
    Flag,
    /// An option that makes the program read its path operands as trees.
    Recursive,
    /// An option whose value is the argument after it.
    FlagTakingTheNextWord,
    /// An option supplying the instruction, with its value attached.
    Instruction,
    /// An option supplying the instruction, whose value is the argument after it.
    InstructionInTheNextWord,
    /// A word that is not an option.
    Operand,
    /// The word after an option that takes the next word, which is that option's value. What
    /// [`recognise`] made of the word is ignored when its role is given. `recognise` never answers
    /// this.
    Value,
}

/// How one argument bears on the proof, or `None` where the entry does not recognise it.
fn recognise(filter: &Filter, arg: &str) -> Option<Argument> {
    if arg == "--" {
        return Some(Argument::EndOfFlags);
    }

    // `-` alone names standard input or a file called `-`, as [`Filter::dash_is_stdin`] says. An
    // operand rather than an option, because it occupies an operand's place: for a program whose
    // first operand is an instruction, reading it as an option
    // would make the next word the instruction and leave the file it actually reads out of the
    // answer.
    if arg == "-" || !arg.starts_with('-') {
        return Some(Argument::Operand);
    }

    if let Some(long) = arg.strip_prefix("--") {
        let (name, value_attached) = match long.split_once('=') {
            Some((name, _)) => (name, true),
            None => (long, false),
        };
        return match (effect_of(filter, &format!("--{name}"))?, value_attached) {
            (Effect::Takes, true) => Some(Argument::Flag),
            (Effect::Takes, false) => Some(Argument::FlagTakingTheNextWord),
            (Effect::Instruction, true) => Some(Argument::Instruction),
            (Effect::Instruction, false) => Some(Argument::InstructionInTheNextWord),
            // Only a listed word, and only attached: a separate word is the value to one
            // implementation and an operand to the other.
            (Effect::Word(words), true) => {
                let (_, value) = long.split_once('=')?;
                words.contains(&value).then_some(Argument::Flag)
            }
            // A value on an option that takes none is a spelling the entry does not describe.
            (_, true) => None,
            (Effect::Plain, false) => Some(Argument::Flag),
            (Effect::Recursive, false) => Some(Argument::Recursive),
            (Effect::Word(_), false) => None,
        };
    }

    let letters = &arg[1..];

    // A program that reads only whole words knows only the spellings it lists.
    if filter.spelling == Spelling::WholeWords {
        return match effect_of(filter, arg)? {
            Effect::Plain => Some(Argument::Flag),
            Effect::Takes => Some(Argument::FlagTakingTheNextWord),
            Effect::Recursive => Some(Argument::Recursive),
            Effect::Instruction => Some(Argument::InstructionInTheNextWord),
            // Read only attached with `=`, which a whole word is not.
            Effect::Word(_) => None,
        };
    }

    // `-20` is a count rather than an option: there is no letter in it to look up.
    if filter.numeric && letters.chars().all(|letter| letter.is_ascii_digit()) {
        return Some(Argument::Flag);
    }

    // The whole spelling first, so an option given its value as the next word is recognised before
    // the reading below gets to it.
    if let Some(effect) = effect_of(filter, arg) {
        return match effect {
            Effect::Plain => Some(Argument::Flag),
            Effect::Recursive => Some(Argument::Recursive),
            Effect::Takes => Some(Argument::FlagTakingTheNextWord),
            Effect::Instruction => Some(Argument::InstructionInTheNextWord),
            // No short option takes a fixed word.
            Effect::Word(_) => None,
        };
    }

    // `-d:` is `-d` with its value attached, which is a reading available only to an option that
    // takes one. `-eTODO` is `-e` with the pattern attached.
    let first = letters.chars().next()?;
    if letters.chars().count() > 1 {
        match effect_of(filter, &format!("-{first}")) {
            Some(Effect::Takes) => return Some(Argument::Flag),
            Some(Effect::Instruction) => return Some(Argument::Instruction),
            _ => {}
        }
    }

    // Otherwise every letter is an option of its own. One that takes a value cannot be read here:
    // where in the bundle its value sits would be a guess.
    let mut found = Argument::Flag;
    for letter in letters.chars() {
        match effect_of(filter, &format!("-{letter}"))? {
            Effect::Plain => {}
            Effect::Recursive => found = Argument::Recursive,
            Effect::Takes | Effect::Instruction | Effect::Word(_) => return None,
        }
    }
    Some(found)
}

/// What the entry says about one option, spelled exactly as it is matched.
fn effect_of(filter: &Filter, spelling: &str) -> Option<Effect> {
    filter
        .flags
        .iter()
        .find(|flag| flag.spelling == spelling)
        .map(|flag| flag.effect)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the program with these arguments names no path at all, so its output is a function
    /// of what was piped in.
    fn is_pure_filter(program: &str, args: &[String]) -> bool {
        read_set(program, args).is_some_and(|paths| paths.is_empty())
    }

    /// Every entry a name is read under: the table's own, and the one the digest programs share.
    fn every_entry() -> impl Iterator<Item = &'static Filter> {
        FILTERS.iter().chain(std::iter::once(&DIGEST))
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn a_plain_filter_reading_stdin_qualifies() {
        assert!(is_pure_filter("wc", &args(&["-l"])));
        assert!(is_pure_filter("head", &args(&["-20"])));
        assert!(is_pure_filter("cut", &args(&["-d:", "-f1"])));
        assert!(is_pure_filter("grep", &args(&["-i", "error"])));
    }

    /// A resolved absolute path is what a caller will have, so the table has to match on the file
    /// name rather than the whole path.
    #[test]
    fn a_resolved_path_matches_its_program_name() {
        assert!(is_pure_filter("/usr/bin/wc", &args(&["-l"])));
        assert!(!is_pure_filter("/usr/bin/sed", &args(&["s/a/b/"])));
    }

    /// A Windows path has no `/`, so its whole spelling is its name and the table, which is matched on
    /// the file name as written, names no program of that spelling. The answer is `None` on every
    /// host, so a step resolved to `C:\Windows\System32\wc.exe` keeps the opaque default and is
    /// asked about, and a Windows port has to add its own reading of the separator and the extension
    /// with a test of its own (CMDLINE-4). The extensionless and the `\\?\` spellings are there
    /// because a reader that only splits on `\` would match the first, and one that also drops
    /// `.exe` the rest. The controls show the same arguments are an answer for a Unix spelling.
    #[test]
    fn a_windows_path_is_not_in_the_table() {
        for program in [
            r"C:\Windows\System32\wc.exe",
            r"C:\Windows\System32\wc",
            r"\\?\C:\Windows\System32\wc.exe",
        ] {
            assert_eq!(read_set(program, &args(&["-l"])), None, "{program}");
            assert!(!is_pure_filter(program, &args(&["-l"])), "{program}");
        }
        assert!(is_pure_filter("/usr/bin/wc", &args(&["-l"])));
        assert!(is_pure_filter("wc", &args(&["-l"])));
    }

    /// The table grants an answer, so its program name is compared as written. A letter a volume may
    /// open as another (`\u{17f}` for `s`) is a different name here and keeps the opaque default,
    /// where a deny or ask rule folds it (PERM-5).
    #[test]
    fn a_program_spelled_with_a_folded_letter_is_not_in_the_table() {
        assert_eq!(read_set("sort", &args(&["-rn"])), Some(vec![]));
        assert_eq!(read_set("\u{17f}ort", &args(&["-rn"])), None);
        assert_eq!(read_set("/usr/bin/\u{17f}ort", &args(&["-rn"])), None);
        assert_eq!(read_set("Wc", &args(&["-l"])), None);
        assert_eq!(read_set("\u{212a}at", &args(&["a.md"])), None);
        assert_eq!(
            read_set("cat", &args(&["a.md"])),
            Some(vec!["a.md".to_string()])
        );
    }

    /// The most important test here. These are the two programs a reader would list first, and both
    /// can write files and run commands from an argument, so neither may ever qualify.
    #[test]
    fn interpreters_never_qualify_however_harmless_they_look() {
        for program in ["sed", "awk", "gawk"] {
            assert!(
                !is_pure_filter(program, &args(&[])),
                "{program} qualified with no arguments"
            );
            assert!(
                !is_pure_filter(program, &args(&["-n", "1p"])),
                "{program} qualified with innocuous-looking arguments"
            );
        }
    }

    /// `jq` reads every inherited variable through `env`, and `rg` lets ignore files in the tree
    /// decide what it searches and runs a program with `--pre`. Neither qualifies with any argument,
    /// and both are named in [`NEVER`], so an entry added for either later conflicts with the
    /// exclusion instead of replacing an absence.
    #[test]
    fn jq_and_rg_never_qualify() {
        for program in ["jq", "rg"] {
            assert!(NEVER.contains(&program), "{program} is not named in NEVER");
        }
        let calls: &[(&str, &[&str])] = &[
            ("jq", &["."]),
            ("jq", &[".name", "package.json"]),
            ("jq", &["env"]),
            ("rg", &["TODO"]),
            ("rg", &["TODO", "src"]),
            ("rg", &["--no-ignore", "--no-config", "TODO", "src"]),
            ("/opt/homebrew/bin/rg", &["TODO", "src"]),
        ];
        for (program, call) in calls {
            assert_eq!(
                read_set(program, &args(call)),
                None,
                "{program} {call:?} was proven"
            );
        }
    }

    /// Awk's `system()` reaches the shell this repository excludes, so admitting awk would undo that
    /// exclusion by another route.
    #[test]
    fn awk_cannot_qualify_even_though_it_looks_like_a_filter() {
        assert!(!is_pure_filter("awk", &args(&["{print $1}"])));
        assert!(!is_pure_filter("awk", &args(&["{system(\"rm -rf /\")}"])));
    }

    /// `sort` and `uniq` take an output file, `sort` through `-o` and `uniq` through a second
    /// operand. Each shape is refused by the entry, so the call is unproven however the file is
    /// spelled, and `tee` stays out of the table altogether.
    #[test]
    fn a_sort_or_uniq_call_that_names_an_output_file_proves_nothing() {
        let calls: &[(&str, &[&str])] = &[
            ("sort", &["-o", "out.txt", "in.txt"]),
            ("sort", &["-oout.txt", "in.txt"]),
            ("sort", &["--output=out.txt", "in.txt"]),
            ("sort", &["--output", "out.txt", "in.txt"]),
            ("sort", &["-ro", "out.txt", "in.txt"]),
            ("sort", &["--compress-program=sh", "in.txt"]),
            ("sort", &["-T", "/tmp", "in.txt"]),
            ("sort", &["--temporary-directory=/tmp", "in.txt"]),
            ("sort", &["--files0-from=list"]),
            ("sort", &["--out=out.txt", "in.txt"]),
            ("uniq", &["in.txt", "out.txt"]),
            ("uniq", &["-c", "in.txt", "out.txt"]),
            // A dash as the input leaves the second operand as the output file.
            ("uniq", &["-", "out.txt"]),
            ("uniq", &["in.txt", "-", "extra"]),
        ];
        for (program, call) in calls {
            assert_eq!(
                read_set(program, &args(call)),
                None,
                "{program} {call:?} was proven"
            );
        }
        assert!(!is_pure_filter("tee", &args(&["out.txt"])));
    }

    /// The point of adding them: the ordinary reading shapes answer with the paths they read.
    #[test]
    fn sort_and_uniq_reading_one_input_answer_with_it() {
        assert_eq!(read_set("sort", &args(&["-rn"])), Some(vec![]));
        assert_eq!(
            read_set(
                "sort",
                &args(&["-t", ",", "-k", "2,2", "-u", "rows.csv", "more.csv"])
            ),
            Some(vec!["rows.csv".to_string(), "more.csv".to_string()])
        );
        assert_eq!(read_set("uniq", &args(&["-c"])), Some(vec![]));
        assert_eq!(
            read_set("uniq", &args(&["-f", "1", "names.txt"])),
            Some(vec!["names.txt".to_string()])
        );
        // A second operand is an output position whatever it is spelled, `-` included.
        assert_eq!(read_set("uniq", &args(&["names.txt", "-"])), None);
    }

    /// `diff` compares two paths. A tree walk follows a link to a directory under GNU, and `-l`
    /// pipes the output through `pr`, so neither is listed.
    #[test]
    fn diff_compares_two_paths_and_never_walks_a_tree() {
        assert_eq!(
            read_set("diff", &args(&["-u", "a.txt", "b.txt"])),
            Some(vec!["a.txt".to_string(), "b.txt".to_string()])
        );
        assert_eq!(
            read_set(
                "diff",
                &args(&["-U", "5", "-L", "old", "-L", "new", "a", "b"])
            ),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        let calls: &[&[&str]] = &[
            &["-r", "a", "b"],
            &["-ru", "a", "b"],
            &["--recursive", "a", "b"],
            &["-l", "a", "b"],
            &["--paginate", "a", "b"],
            &["-X", "patterns", "a", "b"],
            &["--from-file=a", "b"],
            &["--to-file=a", "b"],
            &["a", "b", "c"],
        ];
        for call in calls {
            assert_eq!(
                read_set("diff", &args(call)),
                None,
                "diff {call:?} was proven"
            );
        }
    }

    /// `ls` and `du` report on what they are pointed at, and called with no path both
    /// implementations report on the working directory, so the answer names it. BSD `stat` with no
    /// path reports on standard input's metadata and GNU `stat` refuses, so that call proves
    /// nothing.
    #[test]
    fn a_reporting_program_with_no_path_reads_the_working_directory() {
        let here = Some(vec![WORKING_DIRECTORY.to_string()]);
        for program in ["ls", "du"] {
            assert_eq!(read_set(program, &args(&[])), here, "{program}");
        }
        assert_eq!(read_set("ls", &args(&["-la"])), here);
        assert_eq!(read_set("du", &args(&["-sh"])), here);
        assert_eq!(read_set("ls", &args(&["-la", "--"])), here);
        assert_eq!(read_set("stat", &args(&[])), None);
        assert_eq!(read_set("stat", &args(&["-c", "%s"])), None);
        assert_eq!(
            read_set("ls", &args(&["-la", "src"])),
            Some(vec!["src".to_string()])
        );
        assert_eq!(
            read_set("du", &args(&["-sh", "src", "docs"])),
            Some(vec!["src".to_string(), "docs".to_string()])
        );
        assert_eq!(
            read_set("stat", &args(&["-c", "%s", "Cargo.toml"])),
            Some(vec!["Cargo.toml".to_string()])
        );
        // A recursive listing with no path lists the working directory as a tree.
        assert_eq!(read_set("ls", &args(&["-R"])), here);
        assert_eq!(
            read_set("ls", &args(&["-R", "src"])),
            Some(vec!["src".to_string()])
        );
    }

    /// An option that follows a link to a target the answer does not name, or that reads a file of
    /// names, leaves the call unproven.
    #[test]
    fn a_reporting_program_following_links_or_reading_a_list_proves_nothing() {
        let calls: &[(&str, &[&str])] = &[
            ("ls", &["-L", "src"]),
            ("ls", &["-H", "src"]),
            ("ls", &["-lL", "src"]),
            ("ls", &["--dereference", "src"]),
            ("ls", &["--color", "src"]),
            ("stat", &["-L", "link"]),
            ("stat", &["-f", "%N", "link"]),
            ("stat", &["-t", "link"]),
            ("du", &["-L", "src"]),
            ("du", &["-H", "src"]),
            ("du", &["--files0-from=list"]),
            ("du", &["-X", "patterns", "src"]),
        ];
        for (program, call) in calls {
            assert_eq!(
                read_set(program, &args(call)),
                None,
                "{program} {call:?} was proven"
            );
        }
    }

    /// `cat` of a named file is the commonest read there is, and an option it does not list leaves
    /// the call unproven.
    #[test]
    fn cat_answers_with_the_files_it_reads() {
        assert_eq!(
            read_set("cat", &args(&["-n", "a.md", "b.md"])),
            Some(vec!["a.md".to_string(), "b.md".to_string()])
        );
        assert_eq!(
            read_set("cat", &args(&["-", "a.md"])),
            Some(vec!["a.md".to_string()])
        );
        assert_eq!(read_set("cat", &args(&["--no-such-option", "a.md"])), None);
        assert_eq!(read_set("cat", &args(&["a.md", "-n"])), None);
    }

    /// `rev`, `comm`, `cmp` and `readlink` read only the paths they are given. `comm` and `cmp`
    /// compare two and no more: `cmp`'s third and fourth operands are offsets, and an option whose
    /// value the two implementations read differently is refused. `readlink -f` follows every link
    /// on the way to a file the answer does not name.
    #[test]
    fn the_comparing_and_reversing_programs_answer_with_the_paths_they_read() {
        let two = Some(vec!["a.txt".to_string(), "b.txt".to_string()]);
        assert_eq!(read_set("rev", &args(&[])), Some(vec![]));
        assert_eq!(
            read_set("rev", &args(&["a.txt"])),
            Some(vec!["a.txt".to_string()])
        );
        assert_eq!(read_set("comm", &args(&["-12", "a.txt", "b.txt"])), two);
        assert_eq!(
            read_set("comm", &args(&["-3", "-", "b.txt"])),
            Some(vec!["b.txt".to_string()])
        );
        assert_eq!(read_set("cmp", &args(&["-s", "a.txt", "b.txt"])), two);
        assert_eq!(
            read_set("readlink", &args(&["-n", "link"])),
            Some(vec!["link".to_string()])
        );
        let refused: &[(&str, &[&str])] = &[
            ("rev", &["-0", "a.txt"]),
            ("comm", &[]),
            ("comm", &["a.txt", "b.txt", "c.txt"]),
            ("comm", &["--output-delimiter=,", "a.txt", "b.txt"]),
            ("cmp", &[]),
            ("cmp", &["a.txt", "b.txt", "10"]),
            ("cmp", &["-n", "4", "a.txt", "b.txt"]),
            ("cmp", &["-i", "4", "a.txt", "b.txt"]),
            ("readlink", &[]),
            ("readlink", &["-f", "link"]),
            ("readlink", &["-e", "link"]),
        ];
        for (program, call) in refused {
            assert_eq!(
                read_set(program, &args(call)),
                None,
                "{program} {call:?} was proven"
            );
        }
    }

    /// `od`, `xxd` and the digest programs read the paths they are given. An `od` operand written
    /// `+OFFSET`, or a second one beginning with a digit, is an offset into the input and proves
    /// nothing. `xxd`'s second operand is the file it writes and `-r` writes bytes back, so either
    /// proves nothing, and its options are read only as the whole words it lists. `-c` makes a
    /// digest program open every file a list names, so it proves nothing.
    #[test]
    fn the_dumping_and_digest_programs_answer_with_the_paths_they_read() {
        let one = Some(vec!["a.bin".to_string()]);
        assert_eq!(
            read_set("od", &args(&["-A", "x", "-t", "x1", "a.bin"])),
            one
        );
        assert_eq!(read_set("od", &args(&["-c", "-N", "16", "a.bin"])), one);
        assert_eq!(read_set("od", &args(&["-c"])), Some(vec![]));
        assert_eq!(
            read_set("od", &args(&["-"])),
            Some(vec!["-".to_string()]),
            "BSD od opens a file called -"
        );
        assert_eq!(read_set("xxd", &args(&["-l", "64", "a.bin"])), one);
        assert_eq!(read_set("xxd", &args(&["-ps", "a.bin"])), one);
        assert_eq!(read_set("xxd", &args(&["-"])), Some(vec![]));
        for program in [
            "md5sum",
            "sha1sum",
            "sha224sum",
            "sha256sum",
            "sha384sum",
            "sha512sum",
            "/sbin/sha512sum",
        ] {
            assert_eq!(
                read_set(program, &args(&["--tag", "a.bin", "b.bin"])),
                Some(vec!["a.bin".to_string(), "b.bin".to_string()]),
                "{program}"
            );
            assert_eq!(read_set(program, &args(&["-c", "sums"])), None, "{program}");
            assert_eq!(read_set(program, &args(&["--check", "sums"])), None);
        }
        let refused: &[(&str, &[&str])] = &[
            ("od", &["+16"]),
            ("od", &["+16", "a.bin"]),
            ("od", &["a.bin", "+16"]),
            ("od", &["a.bin", "16"]),
            ("od", &["-w", "a.bin"]),
            ("xxd", &["a.bin", "out.bin"]),
            ("xxd", &["-r", "dump.txt"]),
            ("xxd", &["-i", "a.bin"]),
            ("xxd", &["-pu", "a.bin"]),
            ("xxd", &["-l4", "a.bin"]),
            ("xxd", &["-R", "always", "a.bin"]),
            ("sha3sum", &["a.bin"]),
            ("md5", &["a.bin"]),
        ];
        for (program, call) in refused {
            assert_eq!(
                read_set(program, &args(call)),
                None,
                "{program} {call:?} was proven"
            );
        }
    }

    /// A shell is never a filter, whatever it is asked to do.
    #[test]
    fn shells_never_qualify() {
        for shell in ["sh", "bash", "zsh"] {
            assert!(!is_pure_filter(shell, &args(&["-c", "echo hi"])));
        }
    }

    /// An unrecognised program falls through to the opaque default rather than being guessed at.
    #[test]
    fn an_unknown_program_does_not_qualify() {
        assert!(!is_pure_filter("some-tool-nobody-listed", &args(&[])));
        assert!(!is_pure_filter("git", &args(&["log"])));
        assert!(!is_pure_filter("curl", &args(&["https://example.com"])));
    }

    /// A file operand is an input the label would not account for, so it disqualifies even a program
    /// that is otherwise eligible.
    #[test]
    fn a_file_operand_disqualifies_an_otherwise_pure_filter() {
        assert!(!is_pure_filter("head", &args(&["-1", "/etc/hosts"])));
        assert!(!is_pure_filter("wc", &args(&["-l", "secrets.txt"])));
        assert!(!is_pure_filter("grep", &args(&["error", "log.txt"])));
    }

    /// A bare `-` means stdin to GNU and to BSD `cut` and `grep`, so it stays out of their answer.
    /// BSD `head`, `tail` and `wc` open a file called `-`, and an answer without it would leave
    /// that file out.
    #[test]
    fn a_lone_dash_is_a_path_where_bsd_opens_a_file_by_that_name() {
        assert!(is_pure_filter("cut", &args(&["-c1-3", "-"])));
        assert!(is_pure_filter("grep", &args(&["TODO", "-"])));
        let calls: &[(&str, &[&str])] = &[
            ("head", &["-n", "1", "-"]),
            ("tail", &["-"]),
            ("wc", &["-l", "-"]),
        ];
        for (program, call) in calls {
            assert_eq!(
                read_set(program, &args(call)),
                Some(vec!["-".to_string()]),
                "{program} {call:?} left out the file BSD opens"
            );
        }
        // tr reads no file, so a `-` past its two sets is an operand it has no reading for.
        assert_eq!(read_set("tr", &args(&["a", "b", "-"])), None);
    }

    /// `grep -f` names a pattern file, so it reads from disk without looking like it does.
    #[test]
    fn grep_reading_a_pattern_file_does_not_qualify() {
        assert!(!is_pure_filter("grep", &args(&["-f", "patterns.txt"])));
        assert!(!is_pure_filter("grep", &args(&["--file=patterns.txt"])));
    }

    /// The hole adversarial testing found: `grep -r pattern` with no file operand does not read
    /// stdin at all. It recurses the working directory, so the output would be labelled from stdin
    /// while the data came from the filesystem.
    #[test]
    fn grep_recursing_the_filesystem_does_not_qualify() {
        assert!(!is_pure_filter("grep", &args(&["-r", "secret"])));
        assert!(!is_pure_filter("grep", &args(&["-R", "secret"])));
        assert!(!is_pure_filter("grep", &args(&["--recursive", "secret"])));
        // Bundled with another flag, it must still be caught.
        assert!(!is_pure_filter("grep", &args(&["-ir", "secret"])));
    }

    /// Directory traversal flags are the same hazard: they name inputs the label cannot account for.
    #[test]
    fn grep_directory_traversal_flags_do_not_qualify() {
        assert!(!is_pure_filter("grep", &args(&["-d", "recurse", "x"])));
        assert!(!is_pure_filter(
            "grep",
            &args(&["--directories=recurse", "x"])
        ));
    }

    /// An option bundled with others must still be looked up, or `-if` would slip past a check that
    /// only compared whole arguments.
    #[test]
    fn an_option_bundled_with_others_is_still_looked_up() {
        // -f names a pattern file, so it is excluded, and a bundle carrying it proves nothing.
        assert_eq!(read_set("grep", &args(&["-if", "patterns.txt"])), None);
        assert_eq!(read_set("tail", &args(&["-qf"])), None);
        // An option that takes a value cannot be read inside a bundle at all: where its value sits
        // would be a guess.
        assert_eq!(read_set("grep", &args(&["-iA", "3", "x"])), None);
    }

    /// Following a file never terminates, so a stage doing it would hang the turn.
    #[test]
    fn tail_following_a_file_does_not_qualify() {
        assert!(!is_pure_filter("tail", &args(&["-f"])));
        assert!(!is_pure_filter("tail", &args(&["-F"])));
        assert!(!is_pure_filter("tail", &args(&["--follow"])));
        // But an ordinary tail is fine.
        assert!(is_pure_filter("tail", &args(&["-5"])));
    }

    /// The string transforms take their input as arguments rather than reading files, so an operand
    /// is not a file for them.
    #[test]
    fn string_transforms_take_operands_rather_than_files() {
        assert!(is_pure_filter("basename", &args(&["/a/b/c.txt"])));
        assert!(is_pure_filter("dirname", &args(&["/a/b/c.txt"])));
        assert!(is_pure_filter("tr", &args(&["a-z", "A-Z"])));
    }

    /// An operand's meaning is per-program, so the count is what decides. grep's first operand is a
    /// pattern and its second is a file, and only the second disqualifies.
    #[test]
    fn a_pattern_is_an_instruction_but_a_second_operand_is_a_file() {
        assert!(is_pure_filter("grep", &args(&["error"])));
        assert!(!is_pure_filter("grep", &args(&["error", "log.txt"])));
    }

    /// The counts have to be exact in both directions, or a file would slip past as an instruction.
    #[test]
    fn an_operand_beyond_the_count_is_a_file() {
        // tr takes two sets and reads only stdin, so a third operand is a file.
        assert!(is_pure_filter("tr", &args(&["a-z", "A-Z"])));
        assert!(!is_pure_filter("tr", &args(&["a-z", "A-Z", "input.txt"])));

        // dirname takes one path.
        assert!(is_pure_filter("dirname", &args(&["/a/b"])));
        assert!(!is_pure_filter("dirname", &args(&["/a/b", "/c/d"])));
    }

    /// wc takes no operands at all: every one of them is a file it would read.
    #[test]
    fn a_program_with_no_operands_rejects_the_first_one() {
        assert!(is_pure_filter("wc", &args(&["-l"])));
        assert!(!is_pure_filter("wc", &args(&["anything"])));
    }

    /// Flags do not consume the operand budget, or `grep -i error` would look like two operands.
    #[test]
    fn flags_do_not_count_against_the_operand_budget() {
        assert!(is_pure_filter("grep", &args(&["-i", "-v", "error"])));
        assert!(!is_pure_filter(
            "grep",
            &args(&["-i", "-v", "error", "f.txt"])
        ));
    }

    /// `pwd` takes nothing and reports what the user established.
    #[test]
    fn pwd_qualifies() {
        assert!(is_pure_filter("pwd", &args(&[])));
        assert!(is_pure_filter("pwd", &args(&["-P"])));
    }

    /// The extension the proof road rests on: a named file is an input the answer accounts for
    /// rather than a reason to give up, so a caller can take the label from that file.
    #[test]
    fn a_named_file_is_the_answer_rather_than_a_refusal() {
        assert_eq!(
            read_set("wc", &args(&["-l", "Cargo.toml"])),
            Some(vec!["Cargo.toml".to_string()])
        );
        assert_eq!(
            read_set("grep", &args(&["error", "log.txt", "other.txt"])),
            Some(vec!["log.txt".to_string(), "other.txt".to_string()])
        );
        assert_eq!(read_set("grep", &args(&["-i", "error"])), Some(vec![]));
    }

    /// Recursion is provable once the paths it walks are named, which is what makes searching a
    /// large tree readable rather than opaque.
    #[test]
    fn a_recursive_search_answers_with_the_trees_it_walks() {
        assert_eq!(
            read_set("grep", &args(&["-r", "TODO", "src"])),
            Some(vec!["src".to_string()])
        );
        assert_eq!(
            read_set("grep", &args(&["--recursive", "TODO", "src", "docs"])),
            Some(vec!["src".to_string(), "docs".to_string()])
        );
    }

    /// A recursive call naming no path walks the working directory under BSD grep and GNU grep
    /// from 2.11, and reads standard input under an older GNU grep, which the caller's meet over
    /// standard input covers. So the answer names the working directory, and the label is taken
    /// from the whole tree. A `-` as the only operand reads standard input and walks nothing, and
    /// recursion over standard input is no reading this entry has, so that call proves nothing.
    #[test]
    fn recursion_naming_no_path_reads_the_working_directory() {
        let here = Some(vec![WORKING_DIRECTORY.to_string()]);
        assert_eq!(read_set("grep", &args(&["-r", "secret"])), here);
        assert_eq!(read_set("grep", &args(&["-ir", "secret"])), here);
        assert_eq!(read_set("grep", &args(&["-rn", "--", "-x"])), here);
        assert_eq!(read_set("grep", &args(&["-r", "secret", "-"])), None);
        // Without recursion a call naming no path reads standard input alone.
        assert_eq!(read_set("grep", &args(&["secret"])), Some(vec![]));
    }

    /// `-R` follows every symlink it meets, so the tree it reads is not the tree the answer names
    /// and a link inside a vouched-for directory would carry the label out of it.
    #[test]
    fn recursion_that_follows_symlinks_proves_nothing() {
        assert_eq!(read_set("grep", &args(&["-R", "TODO", "src"])), None);
        assert_eq!(
            read_set("grep", &args(&["--dereference-recursive", "TODO", "src"])),
            None
        );
    }

    /// `-e` supplies the pattern, so no operand is the pattern and every operand is a path. A
    /// reading that still took the first operand as the pattern would leave `log.txt` out of the
    /// answer, and the file grep searches would be read under a proof that never named it. Inside a
    /// bundle where its value sits would be a guess, so `-ie` proves nothing, and `-f`, which names
    /// a file of patterns, stays refused.
    #[test]
    fn a_flag_that_supplies_the_pattern_makes_every_operand_a_path() {
        let log = Some(vec!["log.txt".to_string()]);
        assert_eq!(read_set("grep", &args(&["-e", "error", "log.txt"])), log);
        assert_eq!(read_set("grep", &args(&["-eerror", "log.txt"])), log);
        assert_eq!(
            read_set("grep", &args(&["--regexp", "error", "log.txt"])),
            log
        );
        assert_eq!(read_set("grep", &args(&["--regexp=error", "log.txt"])), log);
        assert_eq!(
            read_set("grep", &args(&["-e", "a", "-e", "b", "log.txt", "x.md"])),
            Some(vec!["log.txt".to_string(), "x.md".to_string()])
        );
        // The pattern can be spelled like an option and is still the pattern.
        assert_eq!(read_set("grep", &args(&["-e", "-v", "log.txt"])), log);
        // Named no path, the call reads standard input, or the working directory recursing.
        assert_eq!(read_set("grep", &args(&["--regexp=error"])), Some(vec![]));
        assert_eq!(
            read_set("grep", &args(&["-r", "-e", "error"])),
            Some(vec![WORKING_DIRECTORY.to_string()])
        );
        assert_eq!(read_set("grep", &args(&["-ie", "error"])), None);
        assert_eq!(read_set("grep", &args(&["-e", "a", "-f", "pats"])), None);
    }

    /// `--color=WHEN` sets how a match is drawn and names nothing read. A bare `--color` takes no
    /// value under GNU and an optional one under BSD, so the word after it would be the pattern to
    /// one and the value to the other, and only the attached spellings of the three words both
    /// take are read.
    #[test]
    fn a_colour_option_is_read_only_with_a_listed_word_attached() {
        for when in ["never", "always", "auto"] {
            for option in ["--color", "--colour"] {
                assert_eq!(
                    read_set(
                        "grep",
                        &args(&[&format!("{option}={when}"), "TODO", "a.md"])
                    ),
                    Some(vec!["a.md".to_string()]),
                    "{option}={when}"
                );
            }
        }
        let calls: &[&[&str]] = &[
            &["--color", "TODO", "a.md"],
            &["--color", "never", "TODO", "a.md"],
            &["--color=", "TODO", "a.md"],
            &["--color=sometimes", "TODO", "a.md"],
            &["--colo=never", "TODO", "a.md"],
        ];
        for call in calls {
            assert_eq!(read_set("grep", &args(call)), None, "grep {call:?}");
        }
    }

    /// `--files0-from` names a file holding the names of more, so the files actually read would
    /// never appear in the answer.
    #[test]
    fn a_flag_naming_a_file_of_names_proves_nothing() {
        assert_eq!(read_set("wc", &args(&["--files0-from=list"])), None);
        assert_eq!(read_set("wc", &args(&["--files0-from", "list"])), None);
    }

    /// Past `--` the program treats every word as an operand, so reading one as a flag would leave
    /// a file it opens out of the answer.
    #[test]
    fn a_word_past_the_end_of_flags_marker_is_an_operand() {
        assert_eq!(
            read_set("grep", &args(&["--", "-i", "notes.txt"])),
            Some(vec!["notes.txt".to_string()])
        );
        assert_eq!(
            read_set("grep", &args(&["--", "pattern", "-i"])),
            Some(vec!["-i".to_string()])
        );
        // The pattern itself can be spelled like a flag, and then nothing is read from disk.
        assert_eq!(read_set("grep", &args(&["--", "-i"])), Some(vec![]));
    }

    /// A program with no reading for a path operand is not proven by being handed one: the call is
    /// one nothing here recognises rather than one that reads a file.
    #[test]
    fn an_operand_a_program_has_no_reading_for_proves_nothing() {
        assert_eq!(read_set("tr", &args(&["a-z", "A-Z", "input.txt"])), None);
        assert_eq!(read_set("dirname", &args(&["/a/b", "/c/d"])), None);
        assert_eq!(read_set("pwd", &args(&["anything"])), None);
    }

    /// The hole an option denylist leaves open. An option nobody listed as bad reads as harmless,
    /// so a call whose value shifts the operand count looks like one naming a path when it names
    /// none, and a recursive walk of the working directory answers as a walk of one directory.
    #[test]
    fn an_option_value_is_never_counted_as_a_path() {
        // `grep -A 1 -r x` walks the working directory and names nothing. Counting the 1 as the
        // pattern would leave x as the answer and the working directory unaccounted for.
        let here = Some(vec![WORKING_DIRECTORY.to_string()]);
        assert_eq!(read_set("grep", &args(&["-A", "1", "-r", "TODO"])), here);
        assert_eq!(read_set("grep", &args(&["-m", "5", "-r", "TODO"])), here);
        // The same value, where a path is named, must not appear in the answer.
        assert_eq!(
            read_set("head", &args(&["-n", "20", "notes.txt"])),
            Some(vec!["notes.txt".to_string()])
        );
        assert_eq!(
            read_set("cut", &args(&["-d", ",", "-f", "1", "rows.csv"])),
            Some(vec!["rows.csv".to_string()])
        );
    }

    /// BSD grep gives `--context` an optional value, so `grep --context TODO secret.txt` searches
    /// `secret.txt` for `TODO` there, while GNU takes `TODO` as the value and reads stdin. An
    /// answer taken from the GNU reading leaves out the file the BSD one prints.
    #[test]
    fn a_context_option_given_its_value_apart_proves_nothing() {
        assert_eq!(
            read_set("grep", &args(&["--context", "TODO", "secret.txt"])),
            None
        );
        // -C takes a required value under both, so a call spelled with it is still proven.
        assert_eq!(
            read_set("grep", &args(&["-C", "2", "TODO", "notes.txt"])),
            Some(vec!["notes.txt".to_string()])
        );
    }

    /// GNU reads an option anywhere in argv, while BSD `head`, `tail`, `wc` and `cut`, and GNU with
    /// `POSIXLY_CORRECT` set, stop reading options at the first operand and open every word after
    /// it as a file. Under the second reading each call below also prints `secret.txt` or a file
    /// named like the option, and an answer taken from the first reading leaves that file out.
    #[test]
    fn an_option_after_an_operand_proves_nothing() {
        let calls: &[(&str, &[&str])] = &[
            ("head", &["a.md", "-n", "secret.txt"]),
            ("tail", &["a.md", "-n", "secret.txt"]),
            ("cut", &["-c1-3", "a.md", "-c", "secret.txt"]),
            ("grep", &["TODO", "a.md", "-A", "secret.txt"]),
            ("wc", &["a.md", "-l"]),
            ("grep", &["TODO", "a.md", "-l"]),
            // Past an operand, `--` is a file name too.
            ("head", &["a.md", "--", "secret.txt"]),
            ("grep", &["TODO", "--", "-i"]),
        ];
        for (program, call) in calls {
            assert_eq!(
                read_set(program, &args(call)),
                None,
                "{program} {call:?} was proven"
            );
        }
    }

    /// An abbreviation of a long option is not that option. Deciding which option `--recursi`
    /// abbreviates is the option parsing this module refuses to do, and an entry that guessed would
    /// let every exclusion be spelled around.
    #[test]
    fn an_abbreviated_long_option_proves_nothing() {
        assert_eq!(read_set("grep", &args(&["--recursi", "TODO"])), None);
        assert_eq!(read_set("grep", &args(&["--rege=TODO"])), None);
        assert_eq!(read_set("wc", &args(&["--files0-f=list"])), None);
    }

    /// Each abbreviation below begins exactly one listed option, so a lookup that resolved it the
    /// way GNU `getopt_long` resolves a unique prefix would read it as that option and prove the
    /// call. The same call spelled in full is proven, so the two answers differ only by the
    /// spelling.
    #[test]
    fn an_abbreviation_of_a_listed_option_proves_nothing() {
        let calls: &[(&str, &[&str], &[&str])] = &[
            (
                "diff",
                &["--brief", "a.txt", "b.txt"],
                &["--brie", "a.txt", "b.txt"],
            ),
            ("du", &["--summarize", "dir"], &["--summar", "dir"]),
            ("du", &["--max-depth=1", "dir"], &["--max-dep=1", "dir"]),
            (
                "sort",
                &["--key", "1", "notes.txt"],
                &["--ke", "1", "notes.txt"],
            ),
            (
                "grep",
                &["--recursive", "TODO", "src"],
                &["--recursi", "TODO", "src"],
            ),
        ];
        for (program, full, abbreviated) in calls {
            assert!(
                read_set(program, &args(full)).is_some(),
                "{program} {full:?} was not proven"
            );
            assert_eq!(
                read_set(program, &args(abbreviated)),
                None,
                "{program} {abbreviated:?} was proven"
            );
        }
    }

    /// A value written on its option, as in `-f1` or `--key=1`, is part of that word, so the word
    /// after it is still a file the call reads. Skipping the next word for an attached value as
    /// well would leave `rows.csv` out of the answer, and a file nobody vouched for would be read
    /// under a proof that never named it. Each call is checked against the same call with the
    /// value given as the next word.
    #[test]
    fn an_option_value_attached_to_its_option_leaves_the_next_word_a_path() {
        // The last word of every call is the one file it reads.
        let calls: &[(&str, &[&str], &[&str])] = &[
            ("cut", &["-f1", "rows.csv"], &["-f", "1", "rows.csv"]),
            ("cut", &["-d,", "rows.csv"], &["-d", ",", "rows.csv"]),
            ("head", &["-n20", "notes.txt"], &["-n", "20", "notes.txt"]),
            (
                "sort",
                &["--key=1", "notes.txt"],
                &["--key", "1", "notes.txt"],
            ),
            (
                "du",
                &["--max-depth=1", "dir"],
                &["--max-depth", "1", "dir"],
            ),
            (
                "grep",
                &["--max-count=1", "TODO", "notes.txt"],
                &["--max-count", "1", "TODO", "notes.txt"],
            ),
        ];
        for (program, attached, apart) in calls {
            let expected = Some(vec![apart.last().unwrap().to_string()]);
            assert_eq!(
                read_set(program, &args(attached)),
                expected,
                "{program} {attached:?} did not name its file"
            );
            assert_eq!(
                read_set(program, &args(apart)),
                expected,
                "{program} {apart:?} did not name its file"
            );
        }
    }

    /// An option the entry does not list proves nothing, whatever it looks like. This is what makes
    /// the list an allowlist: `-S` makes one grep follow symlinks out of the tree it was pointed
    /// at, and nobody has to have thought of it.
    #[test]
    fn an_unlisted_option_proves_nothing() {
        assert_eq!(read_set("grep", &args(&["-S", "-r", "TODO", "src"])), None);
        assert_eq!(read_set("grep", &args(&["-rS", "TODO", "src"])), None);
        assert_eq!(read_set("wc", &args(&["--no-such-option"])), None);
    }

    /// `grep - file` gives the pattern as a dash, so the dash occupies the operand a pattern would
    /// have occupied. Reading it as an option would make the file the pattern and leave the file
    /// grep reads out of the answer entirely.
    #[test]
    fn a_dash_occupies_an_operands_place() {
        assert_eq!(
            read_set("grep", &args(&["-", "secret.txt"])),
            Some(vec!["secret.txt".to_string()])
        );
        // And where the dash is the input rather than the instruction, it names stdin and not a
        // file anybody vouched for.
        assert_eq!(read_set("grep", &args(&["pattern", "-"])), Some(vec![]));
    }

    /// grep names `GREP_OPTIONS`, which BSD grep reads as options, and no other entry names a
    /// variable, so a line of theirs is not asked about for what the shell it was started from
    /// sets. A program the table does not list has no entry to name anything.
    #[test]
    fn grep_names_grep_options_and_no_other_entry_names_a_variable() {
        for filter in every_entry() {
            let expected: &[&str] = if filter.program == "grep" {
                &["GREP_OPTIONS"]
            } else {
                &[]
            };
            assert_eq!(filter.environment, expected, "{}", filter.program);
        }
        assert_eq!(environment_of("/usr/bin/grep"), Some(&["GREP_OPTIONS"][..]));
        assert_eq!(environment_of("curl"), None);
    }

    /// Nothing may appear in both tables, or the answer would depend on which was consulted first.
    /// Every name a lookup admits is checked, so each name in [`DIGESTS`] is checked as well as
    /// the one [`DIGEST`] carries.
    #[test]
    fn the_tables_do_not_overlap() {
        let names = FILTERS.iter().map(|filter| filter.program).chain(DIGESTS);
        for name in names {
            assert!(
                !NEVER.contains(&name),
                "{name} is both eligible and forbidden"
            );
        }
    }

    /// Every spelling in an entry must look like an option, or it is describing a rule nothing can
    /// apply.
    #[test]
    fn every_spelling_looks_like_an_option() {
        for filter in every_entry() {
            for spelling in filter
                .flags
                .iter()
                .map(|flag| flag.spelling)
                .chain(filter.excluded.iter().copied())
            {
                assert!(
                    spelling.starts_with('-'),
                    "{}: '{spelling}' is not an option",
                    filter.program
                );
            }
        }
    }

    /// The load-bearing invariant of the two lists. An option in both would be recognised, so the
    /// reason written beside it in the exclusions would be describing behaviour the code does not
    /// have.
    #[test]
    fn no_option_is_both_listed_and_excluded() {
        for filter in every_entry() {
            for spelling in filter.excluded {
                assert!(
                    !filter.flags.iter().any(|flag| flag.spelling == *spelling),
                    "{}: '{spelling}' is both listed and excluded",
                    filter.program
                );
            }
        }
    }

    /// A recursive option on a program that has no path operand to walk describes a rule nothing
    /// can apply, since recursion naming no path is never proven.
    #[test]
    fn only_a_program_that_reads_files_recurses() {
        for filter in every_entry() {
            let recurses = filter
                .flags
                .iter()
                .any(|flag| flag.effect == Effect::Recursive);
            assert!(
                !recurses || filter.reads_files,
                "{} recurses but reads no path operand",
                filter.program
            );
        }
    }

    /// Every excluded option must be refused, which is what makes the list beside it a record of a
    /// decision rather than a comment.
    ///
    /// Asked of `recognise` itself as well as of a whole call, since a call can be refused for
    /// something else: `xxd` admits one operand, so a call with three trailing words is refused by
    /// the count whatever the option is. The whole call carries one operand, the fewest every entry
    /// that needs a path accepts, with the option's value, where it took one, before it.
    #[test]
    fn an_excluded_option_is_refused() {
        for filter in every_entry() {
            for spelling in filter.excluded {
                assert_eq!(
                    recognise(filter, spelling),
                    None,
                    "{}: '{spelling}' was recognised",
                    filter.program
                );
                for call in [args(&[spelling, "x"]), args(&[spelling, "1", "x"])] {
                    assert_eq!(
                        read_set(filter.program, &call),
                        None,
                        "{}: {call:?} was accepted",
                        filter.program
                    );
                }
            }
        }
    }

    /// The control for [`an_excluded_option_is_refused`]: each entry accepts a call of the shape
    /// that test refuses, with a listed option in place of the excluded one, so its refusals come
    /// from the option and not from the shape. An entry with no option to list, one that reads no
    /// file, and `comm` and `cmp`, which need two operands, are left out.
    #[test]
    fn a_listed_option_in_the_refused_shape_is_accepted() {
        for filter in every_entry() {
            if !filter.reads_files || matches!(filter.program, "comm" | "cmp") {
                continue;
            }
            let Some(flag) = filter
                .flags
                .iter()
                .find(|flag| flag.effect == Effect::Plain)
            else {
                continue;
            };
            let paths = filter.operands.max(1);
            let mut call = vec![flag.spelling];
            call.extend(std::iter::repeat_n("x", paths));
            assert!(
                read_set(filter.program, &args(&call)).is_some(),
                "{}: {call:?} was refused",
                filter.program
            );
        }
    }

    /// An option that takes a value, written last with no word after it, leaves the call
    /// incomplete, so it proves nothing: `xxd -l` would otherwise read as `xxd` reading standard
    /// input. The same option with its value after it is the control.
    #[test]
    fn an_option_missing_its_value_is_refused() {
        for filter in every_entry() {
            for flag in filter.flags {
                if !matches!(flag.effect, Effect::Takes | Effect::Instruction) {
                    continue;
                }
                let call = args(&[flag.spelling]);
                assert_eq!(
                    read_set(filter.program, &call),
                    None,
                    "{}: {call:?} was accepted",
                    filter.program
                );
            }
        }
        assert_eq!(read_set("xxd", &args(&["-l", "64"])), Some(vec![]));
        assert_eq!(read_set("grep", &args(&["-e", "TODO"])), Some(vec![]));
    }
}
