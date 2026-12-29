# Paths

<!-- applicability: always -->

On Linux a path, a program name, an argument and an environment value are arbitrary bytes. What a
reviewer checks here, none of which a compiler or a lint can decide, is whether a conversion to
text sits on a display or on a decision. Most of the `to_string_lossy` calls in the tree are
display, which is correct, so a lint cannot tell the two apart. The same reviewer checks that a fix
to a name that got past a rule accounts for the other names the file has. It also checks that a
program bravebot starts itself is tested for the names it starts, and that a fix to one such program
accounts for the others [SANDBOX-30](../specs/sandboxing.md#SANDBOX-30) lists. For a program
bravebot starts for itself with the person's environment, it checks that each variable the program
reads to choose code to run is removed unless its value is a safe file, directory or program name.
It checks that each function that judges a path a person or the model named refuses the credential
locations and the persistence locations together, and that a name stored to be judged again is
pinned to its file or judged by the same set. It also checks that a fact about a filesystem that
decides how names compare is asked for the directory a name is looked up in.

---

<a id="PATH-001"></a>

## Carry a path, program, argument or environment value as an OS string until it is shown

**Text conversion is for display.** `to_string_lossy`, `to_str`, `String::from_utf8_lossy` and a
`format!` of a path replace every byte that is not UTF-8 with U+FFFD or drop the value, so two
different values become one string. A reviewer looks for one of these whose result is compared,
hashed, used as a key or a map entry, matched against a rule, written to a persisted file, passed to
`Command::new`, `Sandbox::command` or `Sandbox::spawn`, or turned into a filesystem grant. In each
of those the value stays a `Path`, `PathBuf`, `OsStr` or `OsString`, or a `Vec<u8>` where it has to
be stored.

```rust
// Wrong: two files whose names differ only in invalid bytes get the same key.
let key = resolved.to_string_lossy().into_owned();
approved.insert(key);

// Right: the key is the bytes of the path.
use std::os::unix::ffi::OsStrExt;
approved.insert(resolved.as_os_str().as_bytes().to_vec());
```

**Why:** an approval, a grant or a started program is decided by the string, so a lossy rendering
lets a different file be approved, granted or run than the one a person was shown.

---

<a id="PATH-002"></a>

## Where a boundary can only carry text, refuse a value that is not text first

**A boundary that takes `&str` or `String` refuses an `OsStr` that is not valid UTF-8, and does so
before the approval is asked for or the grant is made.** A conversion that substitutes a
replacement character, or drops the value (`filter_map(|v| v.to_str())`, `to_str()?` in a loop),
changes what the approval or grant covers without saying so. A reviewer looks for a loop or a
`filter_map` over paths, arguments or environment values that skips an entry it cannot convert, and
for a lossy conversion between the value a person approved and the value the boundary receives.

```rust
// Wrong: an argument that is not UTF-8 is dropped, so the command that starts has fewer
// arguments than the one that was approved.
let args: Vec<&str> = argv.iter().filter_map(|a| a.to_str()).collect();

// Right: the whole command is refused, and nothing was approved or granted.
let args = argv
    .iter()
    .map(|a| a.to_str().ok_or(Error::NotText))
    .collect::<Result<Vec<_>, _>>()?;
```

**Why:** a refusal is visible and the person can act on it, while a substituted or dropped value
makes the approval cover something other than what runs.

---

<a id="PATH-003"></a>

## A test for path-handling code uses a name that is not UTF-8 and its lossy lookalike

**A test for code that handles a path, program, argument or environment value includes two names
that differ only where a lossy rendering would make them equal.** One is a name that is not UTF-8,
and the other is the name that its replacement-character rendering spells. A test that uses only
valid UTF-8 passes with a lossy implementation. Build the names in memory with
`OsStrExt::from_bytes` (`std::os::unix::ffi`) so the test runs on macOS, whose file system cannot
hold the name. A test that needs the file on disk is Linux-only and says so with
`#[cfg(target_os = "linux")]`.

```rust
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

// The two names a lossy rendering would merge.
let invalid = OsStr::from_bytes(b"tool-\xff");
let lookalike = OsStr::new("tool-\u{FFFD}");
assert_ne!(key_for(invalid), key_for(lookalike));
```

**Why:** without both names, an assertion that two values are different cannot fail on the
implementation that merges them.

---

<a id="PATH-004"></a>

## A fix for a spelling that got past a rule goes through every other name for the file

**A change that fixes a path spelling that bypassed a rule lists the other names the filesystem
treats as the same file, and says for each whether the change handles it.** The list is the table
of spellings in [TRUST-2](../specs/trust-map.md#TRUST-2). A reviewer looks for the pull request to
go down its rows, to add a row for a name the table lacks, and to show a test for each row it
handles and the issue for each it leaves. A diff that fixes only the spelling that was reported
leaves the next one to be found by another report.

**Why:** a rule is read under the name a call used, and a filesystem gives one file more names than
any one report finds. A fix confined to the reported name closes one of them and says nothing about
the rest.

---

<a id="PATH-005"></a>

## A program bravebot starts itself names the tests that show it never runs a file a stage wrote

**A change that starts a program bravebot runs for itself names, for that program, the test that
shows a file in a directory [SANDBOX-30](../specs/sandboxing.md#SANDBOX-30) leaves out is not found
as the program, the test that shows the same for a name the program itself starts, the `PATH` the
program is given, and whether `own_credentials()` is removed from its environment
([CRED-14](../specs/credential-protection.md#CRED-14)).** `clippy.toml` refuses every call the
tree starts a program with, and a start goes through `bravebot_sandbox::programs::start`, which takes
a `Resolved`, what the program inherits, the `PATH` it is given and whether its code-selecting
variables are checked ([PATH-008](#PATH-008)). A reviewer reads what neither
can decide: that the constructor in the diff (`own_executable`, `written_in_source`,
`named_by_person`, `found_earlier`, `to_confine`) names who chose the program truthfully, and what
the program itself starts by name (SANDBOX-30).

The second test puts a directory SANDBOX-30 leaves out first on the `PATH` bravebot inherits and
plants an executable file in it under a name the program itself starts, such as the interpreter an
`env` shebang names. The planted file records that it ran and then runs the real one, which is
installed later on that `PATH`. The test starts the program through the function production uses,
and asserts both that the planted file did not run and that the program ran to its end. The first
test passes for a program whose own file is found safely and whose interpreter is not, so it is no
substitute for the second. The program is started with `SearchPath::Reduced`, or the names it starts
are passed as absolute paths, as the `/caffeinate` inhibitor's `cat` is. A start that is given
`SearchPath::Inherited`, such as a language server that runs the project's own interpreter on
purpose, has its description cite the issue or Known costs entry that records it, as
[GAP-001](gaps.md#GAP-001) says.

**Why:** the lint sees every start and no reason for it. A reason that says a program was resolved
when it was found by a walk of the caller's own, and a program started by another program, each
reach the same unconfined lookup, and each shipped before being asked about. A program whose own
file is found safely still runs a file a stage wrote when a name it looks up resolves in a
directory SANDBOX-30 leaves out.

---

<a id="PATH-006"></a>

## A fix to one program on the SANDBOX-30 list goes through the others on it

**A change that fixes how one program in [SANDBOX-30](../specs/sandboxing.md#SANDBOX-30) is found or
started lists each entry in the clause and says for each whether the change handles it.**
A reviewer looks for the description to cover every entry, with a test for each one the change
handles. A diff that fixes only the reported program leaves the others unchecked. A case the change
leaves is recorded as [GAP-001](gaps.md#GAP-001) says. [PATH-004](#PATH-004) states the same rule
for the spellings of a path.

**Why:** the programs on the list are started from different code, so a fix at one start does not
reach the others unless it is made in code they share. `may_be_run`, `Names` and the generic
`CODE_SELECTORS` table are in `crates/sandbox/src/programs.rs` for that reason, and a start states
its own names to `start` and does not copy the check.

---

<a id="PATH-007"></a>

## A step that turns a name into a key says which different files it joins

**A change to a step that turns a name into a key (trimming, case folding, a lossy rendering, a
normalisation) states which different files the step joins and why, and carries a test in which
two names that must stay different do.** The test makes both names in a directory, asks the volume
whether they are one file, and asserts two keys when it holds them apart. A step that joins files on
purpose says so in the clause that governs it, as a distrust joining canonically equivalent forms
does in [TRUST-2](../specs/trust-map.md#TRUST-2). [PATH-004](#PATH-004) covers one file with many
names; this covers many files with one key. The names to build the pairs from are `held_names()` in
`crates/agent/test-support/aliases.rs`: `AWKWARD_NAMES` and `WINDOWS_NAMES`, less what a Windows
host does not hold.

**Why:** a table of the names one file has cannot show a step that merges two files, because every
row in it is a pair the volume already opens as one. Each such step was found by a report after it
shipped, and an extra rule about the wrong file decides what the person never agreed to.

---

<a id="PATH-008"></a>

## A program's code-selecting variables are removed unless they name a safe file

**A diff that adds or changes the start of a program bravebot starts for itself, with the
person's environment, passes `CodeSelectors::Checked` with every variable the program's launcher
reads to choose code to run, or `CodeSelectors::Kept` with the reason.** A checked start removes
each such variable unless the value passes a check. The value passes when it is an absolute path
that exists outside every stage-writable directory, links followed, or, for a variable that names a
program, a bare program name, which the program finds on the reduced `PATH`. A variable that holds
a list of directories, such as `PYTHONPATH`, passes when every entry does, and one that holds
options for an interpreter, such as `CLOUDSDK_PYTHON_ARGS`, is removed whatever it holds. A start
may also remove a variable whatever it holds when no value of it is safe to keep, such as
`GIT_TEMPLATE_DIR` or `DEVELOPER_DIR` for the sandbox usability suite
([SANDBOX-21](../specs/sandboxing.md#SANDBOX-21)), and a prefix of such variables, such as
`DYLD_` and `LD_` for the `gh` that reads the stored login. A variable that only carries a
credential the program reads as data, such as `AWS_PROFILE` or an API token, stays. A file that can
name a command to run, such as `GOOGLE_APPLICATION_CREDENTIALS` for `gcloud`, whose
`external_account` type runs one, does not only carry a credential and is removed unless it
passes. A variable that names a directory the program reads configuration from counts as code when
the program runs files from that directory, even though the directory also holds
credentials ([BACKEND-65](../specs/backends.md#BACKEND-65)).

A list also names the variables that choose where a request carrying a credential goes, which run
no code. A program started with the person's access to a credential reads a service definition, an
endpoint or a certificate from a place a variable names, and a file a stage wrote there sends the
token to a host the stage chose. Such a variable that names a file or a directory is listed with
the same kinds and removed on the same test as a code selector. A variable that holds a URL in the
person's environment names no path a stage writes and is recorded as kept. The register in
[SANDBOX-30](../specs/sandboxing.md#SANDBOX-30) has a row for each such start and says which of
these variables its list removes, which it keeps and why, and which have not been checked and
under which issue. A diff that adds a credentialed start adds its row, and a diff that lists a
variable changes its row.

A program bravebot starts for itself is one the person and the project did not ask to run. A `run`
stage, a `run` command in the background, a hook, a language server and a line typed at the `!`
prompt run commands the person or the project chose, so they are kept starts. A start of
bravebot's own executable is not a start of another program, so it is kept too. A reviewer decides
the rest from what the start is for, and the diff says which it is when that is not plain. This
entry does not say that a start the diff does not touch complies. The generic table
(`CODE_SELECTORS` in `crates/sandbox/src/programs.rs`) is applied to every checked start, and a
program's own names are the `CODE_SELECTORS` list in `crates/agent/src/gcloud.rs`,
`crates/agent/src/usability.rs`, `crates/bedrock/src/credentials.rs`, `crates/cli/src/push_identity.rs`,
`crates/sandbox/src/openshell.rs`,
`crates/tui/src/opener.rs`, `crates/tui/src/powershell.rs` (which also holds `osascript`'s
`OSASCRIPT_CODE_SELECTORS`, `systemd-inhibit`'s `SYSTEMD_INHIBIT_CODE_SELECTORS` and `wl-copy`'s
`WL_COPY_CODE_SELECTORS`) or `crates/schedule/src/schedule.rs` (`SYSTEMCTL_CODE_SELECTORS`), so a diff that adds a start lists only the names its program reads that
the table does not hold, or passes `Checked(&[])` and records the gap as
[GAP-001](gaps.md#GAP-001) asks. A launcher that takes its handler from a list of commands, such as
`BROWSER`, is listed as `Names::Commands`: every entry must be one program, alone or followed by
` %s`, so a value with arguments or a second command is removed.

In a diff that adds or changes the start of a program bravebot starts for itself, a reviewer reads
the program's launcher and documentation for every variable that names an interpreter, a plugin or
module directory, a configuration directory it runs files from, or a wrapper to run first. Each one
is either in the generic table, listed in the start's own names with tests, or the diff says why the
program never reads it. For a start with the person's access to a credential, a reviewer also
reads the program's documentation for every variable that names a service definition, an endpoint,
a proxy or a certificate, and checks the program's row in the register in
[SANDBOX-30](../specs/sandboxing.md#SANDBOX-30) against it. A program that is a script found under another program's name (an asdf or pyenv
shim, an `aws` from pip or Homebrew) is a bash or Python program, so the names of the interpreter
and of the shell are in the generic table. Which names a program reads is recorded in SANDBOX-30 as
run or as read from source, with the version, and a name read from source alone is not described as run. A variable the launcher reads that is in neither breaks the rule. A
program's names are passed to `start` and the check stays in shared code ([PATH-006](#PATH-006)).

`make check-code-selectors` confirms that every call of `start` and `start_against` states
`CodeSelectors::Kept` with a comment or `CodeSelectors::Checked`, that a start passing
`CodeSelectors::Checked(&[])` has a comment and a row in the table of empty-list starts in
SANDBOX-30, and that every name in a
`CODE_SELECTORS` list (in `crates/sandbox/src/programs.rs`, `crates/agent/src/gcloud.rs`,
`crates/agent/src/usability.rs`, `crates/bedrock/src/credentials.rs`, `crates/cli/src/push_identity.rs`,
`crates/sandbox/src/openshell.rs`,
`crates/tui/src/opener.rs`, `crates/tui/src/powershell.rs` and `crates/schedule/src/schedule.rs`) has one test that removes
a value and one that keeps a value (an options variable needs only the first). It also reads
`LOADER_PREFIXES` and `HOST_VARIABLES` ([checks.md](../development/checks.md)) and applies the
loader prefixes to no other start. A reviewer confirms
the rest of these, and that the list is complete:

- A value inside a stage-writable directory is removed.
- A link from outside to inside such a directory is removed.
- A relative path and a path that does not exist are removed, except that a variable that names a
  program keeps a bare program name.
- An absolute path that exists outside every stage-writable directory is kept.
- A value that is not UTF-8 is judged as the bytes it is ([PATH-003](#PATH-003)).
- A variable the launcher does not read to choose code is left as set.

The variables of the five programs the sandbox usability suite starts (`make`, `cargo`, `npm`, `go`
and `python3`) are covered by a run of the real program with a planted helper. SANDBOX-30 records
the versions, the names that ran a helper and the names that did not. The run covers the names
found by reading each program's documentation and trying them on one macOS host and one Linux host.
A name that SANDBOX-30 records as read from documentation or source alone, and not run, is listed
from source. Of `FFLAGS`, `CGO_FFLAGS`, `GCC_EXEC_PREFIX` and `OPENSSL_ENGINES`, SANDBOX-30
records Linux runs for all four, and `OPENSSL_ENGINES` ran only through `ctypes` calling
`libcrypto`, since python's `ssl` and `hashlib` do not read it. A name that exists only on Linux or
Windows is listed from source without a run only where the text says so. The run does not show
that no other name or version selects code, so a reviewer still reads the launcher for each change
to the list. The configuration files those programs read are covered the same way: SANDBOX-30
records the files that ran a helper and the ones that ran nothing, and the suite removes the files
that ran one from the directories it chose, or sets the variable that switches the file off. SANDBOX-30
lists the hosts and the version of each program those files were run with: macOS and Linux (Ubuntu),
with one version of most programs on each and two of cargo, npm, go and python3 for the
variables. They were not run on Windows, where the suite starts no program, and the names of files
for Windows come from no run. A reviewer therefore also reads a program's documentation for the
files it reads when a workflow starts a new program or a new command of one, and for another
platform or version.

```rust
// Wrong: the variables are inherited as the person set them, so a value naming a file a stage
// wrote is run outside confinement. `program` is a `Resolved` from `Resolved::find`.
bravebot_sandbox::programs::start(
    &program,
    Inherits::Without(&own_credentials()),
    SearchPath::Reduced,
    CodeSelectors::Kept,
)

// Right: the same start, with each listed variable removed unless its value passes the check.
// `OWN` is the program's own `CODE_SELECTORS` list, such as the one `gcloud.rs` passes; the generic
// table is removed as well, by `programs::withhold_code_selectors_with`.
bravebot_sandbox::programs::start(
    &program,
    Inherits::Without(&own_credentials()),
    SearchPath::Reduced,
    CodeSelectors::Checked(&OWN),
)
```

**Why:** the sandbox confines what a stage runs. A program started outside it runs, with the
person's authority, whatever file a variable names as its interpreter or as a directory it sources
scripts from. The names are read from the program, so a reviewer who does not read the
launcher cannot tell that one is missing.

---

<a id="PATH-009"></a>

## Every judge of a stored or named path refuses the same locations, and a stored name is pinned to its file

**A diff that adds or changes a function that decides whether a directory, socket, file or
request a person or the model named may be granted to a stage tests the path against the
credential locations and the persistence locations, or says why a set does not apply.** The
functions that make this decision today are `judged_request` and `clear_of_every_refused_location`
in `crates/sandbox/src/rules.rs`, and `judged_directory` and `judged_socket` in
`crates/sandbox/src/scope.rs`. A new judge calls `clear_of_every_refused_location` and does not
list locations of its own. A judge that refuses fewer locations than the others accepts a name
that leads to the missing location, and the others never see it.

A name stored in a grant, a remembered answer, a session record or a setting is judged again when
it is used, and the file it named may be another file by then. A diff that stores a name to judge
later does one of two things:

- It stores the device and inode the name had when it was accepted, as `PathReach` does in
  `crates/agent/src/workspace/reach.rs`, and refuses the name at use when they differ.
- It judges the name at use with the same set of refused locations as at acceptance, and says in
  the clause or the comment why the pin is not needed, such as a file that cannot be replaced by
  a stage.

A reviewer asks of each stored name which of the two it does. A test relinks the stored name to
each refused location after acceptance, and asserts that the grant is refused. The locations to
build the links from are `persistence_locations(home)` and the credential rows, so a location
added to either table is tried without a change to the test.

`make check-refused-locations` fails for a function under `crates/` that calls a credential
predicate and no persistence predicate and is not listed, with the issue that tracks it or the
reason it judges a read, in `EXCEPTIONS` in `contrib/check-refused-locations.py`. It fails for a
listed function that no longer has that shape, so an entry is removed with its fix. It does not
find a judge that calls neither family of predicates, does not read that both are applied to the
same path, and does not find a stored name, so a reviewer reads those.

```rust
// Wrong: the credential locations only. A name relinked to ~/.config/autostart is accepted here
// and refused by judged_request, which refuses both sets.
if inside_a_credential_location(&canonical, home, moved) {
    return None;
}

// Right: the shared predicate, which holds both sets, so a location added to either table is
// refused here too.
if !clear_of_every_refused_location(&canonical, home, moved) {
    return None;
}
```

**Why:** four functions decide which locations are refused, and each one names its own. #2176 added
the credential check to `judged_directory` and did not add the persistence check that
`judged_request` and `judged_socket` have, until #5297 added it for a write. A remembered grant is
judged by name each time it is used, so a link made after the person agreed leads the next stage to
a location the first check would have refused ([#4821](https://github.com/brave/bravebot/issues/4821),
after #2914 and #3834 closed the same hole for `request_path`). A fix that closes the one judge
that was reported leaves the others that disagree with it.

---

<a id="PATH-010"></a>

## A fact about a filesystem that decides how names compare is asked for the directory a name is looked up in

**A change that reads a property of a filesystem to decide whether two names are one file (case
folding, Unicode normalisation) asks it for the directory the
name is looked up in, and does not take one answer for the workspace root and apply it to every name
below.** Case folding is kept per directory on ext4 and f2fs, so a directory below the root can
fold case while the root does not, and the root can fold while a directory below it does not. A
volume that folds as a whole (APFS, NTFS, FAT) gives the same answer in every directory, which is
why a probe tried only on those hosts looks complete.

A reviewer looks in the diff for:

- a function that takes a root and answers about names under it, such as
  `volume_case_folding(root)` in `crates/agent/src/workspace/volume.rs`, called with the workspace
  root for a path that is not the root;
- an answer stored under the root, in a `static`, a `OnceLock` or a field of a trust, permission or
  memory structure, and read back for a different directory;
- a rule, a trust key, a reservation or a record that compares two names with one flag for the
  whole path, where each segment can be looked up in a different directory.

The description lists every place that takes the answer (the workspace, each added directory, the
home directory, the directories of settings and memory files, a directory moved to with `/cd`, a
mount point below the root) and says for each whether it asks per directory. Where a directory
cannot be asked, a deny rule, an ask rule, a distrust and a reservation compare as if the names fold,
and a grant compares the bytes ([PERM-3](../specs/permissions.md#PERM-3),
[TRUST-2](../specs/trust-map.md#TRUST-2)). A fix for one place goes through the others the way
[PATH-004](#PATH-004) says.

The tests build both mixed layouts: a root that does not fold with a directory below it that does,
and a root that folds with a directory below it that does not. Each asserts that the two spellings
are one rule where the directory folds and two where it does not. A test that needs a filesystem the
CI host does not provide is named in the description with the job that runs it, since a test that
prints a skip line shows nothing about the code.

```text
Wrong: the case answer for the workspace root is read once and applied to D/.env, where D is a
       directory that folds case and the workspace root does not.

Right: the answer is read for each directory a name is looked up in (the root for D, D for .env),
       and the description lists the places that take it.
```

**Why:** a rule, a trust record and a reservation are keyed by a spelling, and the filesystem opens
the file by the name it folds. When the key was built with the root's answer, the same file has two
keys, a deny rule covers one of them, and the other reads the file.
