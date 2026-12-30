---
sidebar_position: 4
title: The run tool
description: Run command grammar, directories, approvals and remembered commands, globbing, redirections, output trust and filtering, inherited environment, deadlines and background jobs.
---

# The run tool

Runs a command line. **You approve the compiled plan before anything runs.**

| Parameter | |
|---|---|
| `command` | one command line; a newline is refused, since this is a line and not a script |
| `directory` | where to run, inside the workspace or a directory you added ([below](#the-directory-carries-over-and-nothing-else-does)) |
| `deadline_seconds` | how long to wait, defaulting to 300 seconds ([below](#a-line-has-a-deadline)) |
| `background` | start the line and hand back a job name instead of waiting ([below](#leaving-a-pipeline-running)) |
| `stdin_ref` | a reference whose contents are fed to the first program ([below](#filtering-something-the-agent-may-not-read)) |
| `scopes` | credential scopes (`remote`, `aws`, `kubernetes`, `docker`, `signing`), toolchain lists (`cargo`, `node`, `python`, `go`, `maven`, `gradle`, `gh` and `jk`, the last two lending gh's cache and jk's lock file and no network), `loopback` and `ssh-key` to add to every stage, by name; accepted in `strict`, `read-only` and `workspace-write` modes (`standard` is the old name of the last), and asked about every time. A stage with a `NAME=value` assignment in front of its program gets none of them, and a line where every stage has one is refused before you are asked. Under `off`, and in a turn that confines none of its runs, the line already starts with no sandbox, so the request is checked for its shape and then ignored, and the line is put to you as any other line is. In a workspace you have not trusted it is refused in every mode. Under `read-only` the network stays closed and the `remote` scope lends nothing, so `git push` and `gh pr create` fail. `signing`, `loopback` and `ssh-key` are never remembered. On macOS `loopback` lends listening on a port of this machine, which a `cargo test` over tests that bind a port and a build through `sccache` need, and a connect to a port of this machine from a line that has no network access. It adds nothing to a connect from a line that has network access: a line with an open network connects to a port of this machine without it, and a line held to a host list connects to the list's proxy port alone with or without it, so asking for it there only costs you a question. Linux and Windows read no such request, so it changes nothing there, and you are still asked. `ssh-key` lends nothing: it only has you choose again which ssh key a `git push` offers its owner ([details](../customize/configuration.md#gitidentities)) |
| `read` | ask for the output in this result; honoured only when [bypassing with no screening](#reading-the-output-in-the-same-result) |

```
git log --oneline -50 | head -20
```

The line is **compiled, never interpreted**. No shell sees it at any point: bravebot's own grammar is
the only thing that reads it. What comes out is an ordered plan, each step a resolved binary and a
literal argument vector, together with every file the line would write. That plan is what runs. A
`;` or `|` inside quotes is part of an argument and stays part of it.

A name is looked up on `PATH`; a path is taken relative to the workspace.

**A requested scope follows the variable that moves its tool.** Where `scopes` names a credential
scope, each program the scope covers also reads the place its variable names, read only:
`GH_CONFIG_DIR` for `gh`, `GIT_CONFIG_GLOBAL` for `git`, `AWS_CONFIG_FILE` and
`AWS_SHARED_CREDENTIALS_FILE` for `aws`, each file `KUBECONFIG` lists for `kubectl`, and
`DOCKER_CONFIG` for `docker`. The fixed places stay. A value that is relative, holds `..`, is your
home directory or above it, or lies in `~/.ssh` is refused and the others still apply. The prompt
names each place taken this way, with the variable that named it.

**A program is started by the path its name was found by**, and a link on that path is not followed
first. That keeps `venv/bin/python` finding its virtual environment. The prompt shows the path and
the file it leads to, and your answer covers the file only when it is started by that same path.
A job's line as you see it and a remembered line name such a step the same way, as
`/home/me/.cargo/bin/cargo -> /home/me/.cargo/bin/rustup test`, so a `cargo` served by `rustup` does not
read as `rustup test`. A run's result, the account of a job that ended and the sentence for a job that
did not start name the program by the path alone, which is the path the planner typed. A program started
by its own file is shown by that file alone.
Just before the pipeline starts, each path is resolved again, and one that no longer leads to the
file you approved refuses the whole pipeline before any step runs.

An argument, an environment value or a redirection path that holds a control character, white space
other than a space, a character that draws as nothing or the blank braille pattern is drawn in single
quotes with each such character written as `\u{..}`, its code point in hex, and a backslash written
`\\`. Two lines that differ only in such a character therefore look different in the prompt, and an
argument made only of them still shows as an argument. Your answer applies to the arguments as they
are.

Every step's program is found when the line is compiled, before anything runs. A line therefore
cannot run a program an earlier step in it creates: `python3 -m venv v && v/bin/python x.py` is
refused, and the refusal says the step that creates the program has to run on its own first.

## The directory carries over, and nothing else does

A call may name a `directory` to run in, inside the workspace or inside a directory you added. Without
one, a line runs where the last one ran, and the first line of a turn runs at the workspace root. The
carrying lasts the turn: the next turn starts at the root again.

**Shell state does not carry.** `NAME=value` on one line has no effect on the next, because there is
no shell process between calls to hold it. A line that needs a variable set puts it on that line. A
directory is a routing field, shown at every prompt and endorsed with the plan, so carrying it is
visible; an environment that accumulated invisibly would change what a later plan does without
appearing in that plan.

**A `cd` step is refused.** `cd`, `pushd`, `popd` and `export` change a shell's state, and each step is
started on its own, so one of them would change nothing for the steps after it. A line that has one
is refused wherever it stands, before anything is asked or run, and the refusal says to name the
`directory` argument of the call to run elsewhere.

**A `ulimit` step is refused too.** `ulimit`, `umask`, `unset`, `alias`, `unalias`, `hash` and `wait`
are shell builtins whose effect stays in the shell that runs them. A host may have a program of the
name (macOS has `/usr/bin/ulimit`) that runs the builtin in a shell of its own and exits zero, so a
step of that name would run and change nothing for the steps after it. A line that has one is
refused in any form, `ulimit -a` and a bare `umask` included, wherever it stands, before anything is
asked or run. To run a program under a limit or a mask, write the whole line as
`sh -c '... ulimit ...'`, such as `sh -c 'ulimit -n 10240 && cargo test'`. That is one line and is
approved as one line. A limit or a mask is read the same way, inside `sh -c`.

A directory that is not the workspace root **is asked about**, and what the line prints is quarantined,
unless something you answered names that exact tree. A directory that does not exist is an error and
moves nothing, and a refused directory does not become the one the next line runs in. This holds for a
directory carried from the previous call as well as one named in the call: it is refused before the line
is compiled and before anyone is asked, and the carried directory goes back to the workspace root. The
directory is checked again just before the first stage starts, so one removed while the question waited is
reported as removed rather than as a program that could not be started.

A program named by a relative path that is not there is refused, and the refusal says where the path
was looked for: in the directory as the planner typed it, or at the workspace root. Where the call named
no directory and the line would have run in one an earlier call named, the refusal says the directory was
carried from that call and that passing `directory` changes it. A bare name is looked for on `PATH` and an
absolute path names its own place, so their refusals name no directory.

## What the grammar takes

| | |
|---|---|
| pipelines and sequencing | <code>\|</code>, `&&`, <code>\|\|</code>, `;`, and `( … )` to group |
| redirection | `>`, `>>`, `<`, `2>`, `2>>`, `2>&1`, `&>`, each naming one literal file |
| patterns | `*`, `?`, `[…]`, `**` |
| brace expansion | `{a,b}`, `{1..9}` |
| home | a leading `~`, and only a leading one |
| per-command environment | `NAME=literal cmd`; in [bypass mode](#an-assignment-can-take-a-variable-or-a-command-in-bypass-mode) only, the value may also be `$VAR`, `${VAR}` or `$(cmd)` |

A leading `~` is **your home directory**, the one `~/.bravebot` sits inside, and never that directory
itself: a home-relative path the planner writes names a file of your own rather than one among this
program's settings, credentials and session records. A `~` you type in the input box and a `~` the
planner writes stand for the same directory, and a machine naming no home refuses the `~` rather than
inventing one.

Everything else is refused, as an error naming the part of the line that caused it, and **a refusal
runs nothing**. There is no falling back to a shell and no running the prefix that did compile.

| Refused | Why |
|---|---|
| `$(…)`, backticks | a command whose text is computed is a destination nobody saw; inside double quotes it is still one. Bypass mode accepts `$(…)` as the value of an assignment in front of a program, never elsewhere, and never a backtick |
| `$VAR`, `${…}` | the value is not in the line, so the plan is not in the line. Bypass mode accepts them in the value of an assignment in front of a program, never elsewhere |
| `$?` | the exit status of an earlier step is not in the line; the result of a run already says how each step ended |
| `$$`, `$@`, `$*`, `$#`, `$-`, `$!` | no shell holds parameters between the steps of a line, so there is no value for them to stand for |
| `$'…'`, `$"…"` | escapes after a `$` quote are not read; a newline comes from a file or from standard input |
| `$((…))` | arithmetic needs an interpreter; inside double quotes it is still one |
| `<(…)`, `>(…)` | the same, plus a file descriptor nobody named |
| `&` | backgrounding is a parameter of a call, not a token in a line |
| `<<`, `<<<` | a here-document is content, not syntax |
| `eval`, `source`, `.`, `exec`, `trap` | they put an interpreter back in the plan |
| `cd`, `pushd`, `popd`, `export` | they change a shell's state, which no step has; name the `directory` of the call, or put `NAME=value` in front of the program |
| `ulimit`, `umask`, `unset`, `alias`, `unalias`, `hash`, `wait` | they act on the shell that runs them and change nothing for later steps; write the whole line as `sh -c '... ulimit ...'` |
| `if`, `while`, `for`, `case`, `function` | control flow is a program |
| `!` | history expansion is text you typed reaching a line the planner wrote |
| `(` or `)` written onto the end of an argument | grouping is syntax, so an argument that holds a parenthesis has to be quoted |
| a program that cannot be found, or is a pattern, after a `\|`, `\|\|`, `;` or `&&` written onto the end of an argument | the character ends the command, so an argument such as `--format=%h\|%an` or `--format=%h\|%G?` has to be quoted |
| a pattern in program position | a program worked out from what is on disk changes when the tree does |
| anything that would open `/dev/tty` | the terminal is not this program's to hand over |

In single quotes, every one of them is an ordinary argument: `'$HOME'` is six characters that reach the
program as one word. Double quotes settle none of the `$` forms, so `"$HOME"` and `"$?"` are refused. A
`$` followed by no name, brace, parenthesis, special parameter or quote is an ordinary character even
unquoted, so the end anchor in `grep -E "x$" file` reaches `grep` as written. To pass a literal `$` that comes
before a name, put it in single quotes or write `\$`.

### An assignment can take a variable or a command in bypass mode

Only in [bypass mode](../security/permission-modes.md), and only for the `NAME=value` words in front
of a program, a value may be `$VAR`, `${VAR}`, text around them (`NAME=a-$VAR-b`), or a command
substitution, `NAME="$(cmd)" prog` or `NAME=$(cmd) prog`. Several assignments may each have one, and a
later step of a pipeline may have its own. Everything else stays refused, in bypass mode too: a
variable or substitution as an argument or as the program, backticks (an assignment value included),
`$1`, `$?`, `${X:-y}` and the like, and `FOO=*.rs prog`. Outside bypass mode all of it is refused.

The assignment has to be written directly in front of the program. `env NAME="$(cmd)" prog` and
`prog NAME=$VAR` are refused, because after `env` or the program the same word is an argument and not
an assignment. In bypass mode the refusal says so, and the `run` description tells the model which
mode accepts these forms.

- **The plan shows the line's own words.** The plan, the trail and every message show `$X` or
  `$(cmd)` as written, never what they stood for. The value is looked up when that step starts and
  goes only into that program's environment.
- **`cmd` is a step of the plan.** It is compiled by the same rules as any other step, with the same
  resolved binary, permission checks and recorded reads and writes, and runs just before the step
  that uses it, in the same directory, under the same deadline and sandbox, with no standard input.
  It is one level deep: `$`, a substitution or a backtick inside it is refused. Trailing newlines of
  its output are dropped, and the output is not shown to the model. Nothing else is done to the
  output, and bravebot does not look at it: its length and its encoding do not refuse the line, so
  a long output or a byte that is not text reaches the program as it was printed. On Windows the
  value is text, so a byte sequence that is not valid UTF-8 arrives as U+FFFD. A value the system
  will not put in an environment, such as one holding a NUL byte or one larger than the system
  takes, fails the start of the step that would use it, with the system's words about that program
  and nothing of the value.
- **A withheld variable is refused.** The credentials bravebot removes from every step
  ([below](#what-a-program-is-handed)) and the names in `run.scrubEnv` cannot be read this way, and
  the removal is still applied after the assignment. A variable that is not set is refused too,
  naming the variable.
- **A failing `cmd` is reported by its source and its exit status.** What it printed is in the
  message neither for you nor for the model. A file that `cmd`'s own line could not open is named
  once, under the directory as the line wrote it.
- **The prompt counts `cmd` as a step.** The step count and rows in the approval prompt include it,
  in the order it runs.

## Your answer binds to the plan, not to the line

The prompt draws the plan: each step as the line wrote it, the binary that will actually run
underneath, the directory it runs in, and **every file the line would create or replace**, listed
rather than left to be worked out from the steps above. The line the planner wrote is shown above it
and marked as context. Compare the two to catch a compiler that read the line wrong, but the line is
not what you are agreeing to.

Two lines that compile alike are one thing to agree to. One approval cannot be reused for the same
steps joined differently, for the same steps writing somewhere else, or for the same steps in another
directory. A line that sends a stream to `/dev/null` or merges it with `2>&1` is covered by `a` only as written: the same program with the stream left alone is asked about again.

**Every branch is endorsed before anything runs.** `a && b` may run `b`, `a || b` may run `b`, and
`a ; b` will, so all of them are in the plan and all of them are approved up front. Nothing is put to
you part-way through a running line, where you could not tell what state the first half had left
behind.

## The answers, and how long each one lasts

```
  y run it    a always this session    r remember it    s read pull requests and issues in brave/bravebot    n don't    ctrl-c stop the turn
```

The `s` key appears only for a line of the form `gh pr view 1081 --repo brave/bravebot`, described below.

| Key | Lasts | Grants |
|---|---|---|
| `y` | this call | the line runs once |
| `a` | this session | the line runs unasked, **and** what it prints becomes readable |
| `r` | past the session | the line runs unasked, and what it prints stays quarantined |
| `s` | past the session | as `r`, for `gh pr view`, `gh pr diff`, `gh pr checks` and `gh issue view` on the same repository with any whole number |
| `n` | nothing | the line does not run |

`a` is [vouching](../security/permissions.md#vouching-for-a-command), and it is the only answer that
makes output readable, because that is an assertion about the command that only somebody looking at it
can make.

**`r` records that one exact command line** under `~/.bravebot`, keyed by the directory you were in.
Every session begun in that directory honours it from then on, including the one you pressed it in, and
the prompt shows what would be recorded and where before you agree. It stops the asking and nothing
else: a covered line still runs with its side effects, and what it prints is still quarantined. Press
`a` if you want to read the output.

What is recorded is the line and never a pattern: the program's name, the binary that name resolved
to, each argument as its own field, and where the output was sent. A later line is covered only when
every one of those is the same and the name still resolves to the same binary. Sending the errors
somewhere else makes a different line. Nothing in the record can mean "any text", so only one answer here can
reach a second line, and only as follows.

**`s` saves a scope.** For a line like `gh pr view 1081 --repo brave/bravebot`, the prompt offers `s`
beside `r`, and asks in words: "Read pull requests and issues in brave/bravebot". Answering it saves one
entry in the same file as `r`, holding `gh pr view`, `gh pr diff`, `gh pr checks` and `gh issue view` on
that repository with the number free, so another whole number of any of the four is not asked about.
Those four were checked by hand against what `gh` does and are listed in the source. The entry lists
as one item in `/status`, and deleting its line from the file takes all four back. Another repository,
`gh pr view abc`, any other flag such as `--web` or `--json`, any sub-command that writes, and any
line not in the list are asked about as before. The same lines `r` is withheld from are withheld from
`s`.

A record is read only where a prompt could have been drawn. A [one-shot run](../using/headless.md) reads
none, and puts a covered line where it puts every other one. A tick of a
[`/loop`](commands.md#loop-interval-prompt) does draw its prompts to a live session, so pressing `r`
and then leaving a loop running overnight grants more than pressing it and staying.

## `a` is withheld where an entry would cover a line you did not read

At four kinds of prompt the `a` key is not offered at all, and an answer given there vouches for
nothing. A vouched entry records a program and its exact arguments, so wherever the line's meaning sits
outside those, an entry would cover a line nobody was shown.

| Withheld for | Because an entry would otherwise cover |
|---|---|
| a line reading a file in, `< secrets.txt` | the same program fed any other file |
| a line writing a file, `> out.txt` | the same program with the redirection gone |
| a line carrying `NAME=value` | the same program under no assignment at all |
| a line fed a `stdin_ref` | the same program fed any other reference |

The assignment is the sharpest of the four: it decides what a program loads before its own arguments
are read, so `LD_PRELOAD=./evil.so git log` is asked about however often `git log` was vouched for, and
what it prints is quarantined.

**A known cost.** `NO_COLOR=1 cargo test` and `RUST_LOG=debug ./demo` are ordinary work, and they are
asked about every time, in this session and the next. The spelling that can be remembered puts the
assignment where you can read it in the argv: `env NO_COLOR=1 cargo test` is a program called `env`
with three arguments, so vouching for it covers that line and no other. What is refused is a line whose
meaning is not in its argv, not the setting of a variable.

## A line that only reads what you vouched for does not ask

`wc -l Cargo.toml` in a directory you trusted runs unasked, and its output comes back as text rather
than as a reference. It cannot write anything, and it reads one file you already answered about, so
there was nothing for a prompt to decide.

That holds where every step of the plan is one of the audited programs (`wc`, `head`, `tail`, `cut`,
`tr`, `grep`, `basename`, `dirname`, `pwd`, `ls`, `cat`, `uniq`, `diff`, `stat`, `du`, `rev`,
`comm`, `cmp`, `readlink`, `od`, `xxd`, and `md5sum`, `sha1sum`, `sha224sum`, `sha256sum`, `sha384sum`
and `sha512sum`), called with options that program's entry lists, and the
plan writes nothing and reads only paths the trust map answers for. The output's label is the map's
answer about what the line read. Where any path is one nobody vouched for, the output is untrusted and
private and the prompt stands, exactly as for every other run.

`uniq` is in the list because the entry refuses what writes: a second operand to `uniq` is the file
it writes, so it leaves the step unproven. `sort` is not in the list. It writes intermediate files in
the temporary directory and opens them again by name, which another program can replace, so a
`sort` line asks. `diff` compares two paths and `-r` is refused, since GNU `diff -r` follows a
link to a directory. `ls` and `du` with no path report on the directory the line runs in, so `ls -la`
is judged as `ls -la .`: it runs unasked where you trusted that whole directory and asks where anything
under it is untrusted. `stat` must name a path, because with none BSD `stat` reports on standard input.
`-L` and `-H` are refused because they follow a link to a place the line does not name.

A word an unquoted pattern produced counts as a path read only where the program reads that argument as
a file, whether the pattern matched a name or matched nothing and is passed as written. Where it sits as
an operand the program prints (`basename`'s or `dirname`'s), as grep's pattern, as an option or as an
option's value, the line is not proven: you are asked and the output is untrusted, so what a directory
holds does not decide whether you are asked. So `basename incoming/a*` asks whether or not a name in
`incoming/` begins with `a`, `basename 'incoming/a*'` (quoted, passed as written) does not, and
`cat src/*.rs` in a tree you vouched for still runs unasked. A matched name that starts with `-` is
read as an option and also stops the proof.

A program that resolves into a directory a plan could have written is not proven either: you are asked
and the output is untrusted. That covers a file under the working directory, the checkout that holds it
(the nearest ancestor with a `.git`), a directory you added with `/add-dir` or left with `/cd`, the
directory a delegate's checkout was made from, a directory a stage was let write with `request_path`, and
a relative `PATH` entry. So a bare `pwd` that resolves to `bin/pwd` in the checkout asks. A checkout at
your account home or at `/` puts every program under it in that set. A checkout marked only by `.hg` or
`.jj` is not in it.

A recursive search answers for the whole tree it walks, so `grep -r` takes its label from the
directory it was pointed at and everything beneath it, or from the directory the line runs in where it
names none. A directory you refused inside a project you
vouched for decides the answer about that project.

The audit is per option rather than per program, and an entry lists the options a call may use rather
than the ones to reject. A list to reject fails open: `-S` makes BSD `grep` follow every symlink it
meets while walking, and `grep -A 1 -r TODO` walks the working directory while appearing to name a
path. An option the entry does not list leaves the step unproven, so the line is asked about as usual.
`grep -e PATTERN` and `--regexp=PATTERN` are listed: with either, every operand is a file searched.
`--color` is listed only as `--color=never`, `--color=always` or `--color=auto`, since a bare
`--color` takes the next word as its value under one implementation and not the other.

BSD and GNU versions of `head`, `tail`, `wc`, `cut` and `grep` read a word after the first operand
differently: BSD opens it as a file, GNU takes it as an option. A word spelled like an option after an
operand therefore leaves the step unproven, so `grep -r TODO src -n` is asked about, and
`grep -r -n TODO src` is not.

Six other things leave a step unproven. Naming the program by path rather than by name, since a file
called `wc` in the directory the line runs in would otherwise answer as the audited one. A name that
resolves to a file inside the workspace, the checkout holding it, a directory you added or left
with `/cd`, or a directory a stage was granted to write, or one an earlier process recorded (and, for a delegate working in a checkout,
the directory the checkout was made from), for the same reason: a `PATH` entry in the project can
put one there. An environment assignment, which decides what a program loads before its own arguments are read,
and for the same reason `GREP_OPTIONS` inherited by `grep` from the environment `bravebot` was
started in, since grep reads options from it. A
redirection, which opens a file the argument list does not name; `2>&1` and a stream sent to `/dev/null`
(spelled exactly so) open no file, so `ls src 2>/dev/null` is still proven. And running anywhere but the
directory the trust map's rules are written against.

**`git` is not audited and will not be.** A repository's own config can define an alias that runs a
command and a pager that runs a command, so `git log` is an interpreter whose program is a file in the
tree being inspected. `sed` and `awk` are out for the same reason: their program is an argument, and
`awk` can reach the shell this design excludes. `jq` is an interpreter too, and can print any
environment variable. `rg` is out because the ignore files in the tree it walks decide what it reads;
use the `search` tool for that. All of these stay on the vouching road, where a person answers for
them.

**This is not an allowlist.** A program that is not audited is asked about, never refused. A `deny` or
`ask` rule you wrote still decides, because proof removes the default prompt and does not overrule a
rule you wrote down. Private input still asks.

## A confined line in a directory you trusted does not ask

Saying yes to the startup question ([trusted directories](../security/trust.md)), in the terminal or in the
desktop app, also lets a plain
line the sandbox holds run in that directory without asking. The question says so before you answer.
It does not apply to a directory you trusted before the question said it, and a session resumed from
such a record, `--trust-workspace` and a client that does not show the sentence do not grant it either: those keep asking until you answer a question
that says so.

A line runs unasked only where all of these hold:

- it starts in the directory you trusted, not below it and not in another worktree, each of which has an
  answer of its own;
- every stage runs confined, no stage keeps the network (a package manager's fetch, `git` or `gh` with a remote
  operation, `curl`, `ssh` or a credential scope), and the platform holds a repository's `.git` back
  from every stage, which today is macOS;
- no stage is `git`, and the line asks for no scope, toolchain list or `unconfined`, reads no private
  input, redirects nothing into a file (`2>/dev/null` and `2>&1` are fine) and starts with no `NAME=value`;
- no stage starts a file under a directory the session may write, and no stage is handed one as an
  argument where it is executable or the stage is an interpreter or wrapper (`sh`, `python3`, `node`, `env`
  and the like), including inside a `sh -c` string or an option's value. An argument is looked up whole,
  so a file name holding a space is found, and also as the words in it, read with the quoting a shell
  applies, so `sh "run script.sh"` and `sh -c "'run script.sh'"` name the file they run;
- no word in the line's own arguments names a file your trust map holds as untrusted, for example the
  fetched text copied over a trusted file by `cp fetched.md AGENTS.md`. The part of a word after its
  first `=` is read as a word too, so `--reference=fetched.md` and `dd if=fetched.md of=AGENTS.md` are
  looked at as the paths they name. For a word that starts with a single `-` and is longer than two
  characters, each suffix from the third character on is read as a word too, so `patch -ifetched.diff
  AGENTS.md` and `tar -xffetched.tar` are looked at as the paths `fetched.diff` and `fetched.tar` (and
  `ffetched.tar`). A word that starts with `--` has no suffixes. A word that climbs out of the
  directory with `..`, one the trust map
  says nothing about (a path outside the directory with no rule) and one whose names could not all be
  found count as untrusted, and a directory word counts as untrusted when any path under it is. A glob
  is checked under every name it matched. A line the audited table proves read-only, such as
  `cat /etc/hosts`, is not asked about under this condition, and its output keeps the label it had.
  A path inside a `sh -c` or `python3 -c` string, or a file `make` opens by itself, is not a word of the
  arguments, so a line that copies an untrusted file that way is not asked about. The same holds for a
  word a program decodes into a path by its own rule, such as `@fetched.tar` for `tar -cf`,
  `file:///root/fetched.xml` for `xmllint` and `@fetched.rsp` for `cc`: the word is looked up as written, so
  the path it decodes to does not make this condition fail, and the line can write the file's content into
  `AGENTS.md`. Another word naming an untrusted path, another condition above or a rule that says ask still
  makes the line a question. A line that fails this
  condition is asked about as the file tools are, and a refusal leaves the file and the map as they were.

Its output is untrusted and private, as for any line nobody vouched for. Such a line runs with the network
closed for that line, even where the session's network is open, which is the default: a plain command that needs
the network fails, and you are asked when it runs with `unconfined`. A program that finds its own files, such as `make` or
`cargo`, still runs whatever a stage wrote, held to the same sandbox. A command string is read for its
quoting and not expanded, so a name written with `$'...'`, a variable, a glob or a nested command string,
or an option's value that holds an `=` and is followed by another `=`, is not found, and the file it names runs unasked under the same sandbox.

A resumed session keeps the answer its own record holds, in the directory it was given in and no other: a record
resumed in a directory the project has moved to asks again.

To be asked about every line again, add `Bash(*)` to `permissions.ask` in a settings file. Any layer may
write it, and a checkout's file may too, since it only asks for more.

## Asking for no sandbox

A line is run with the sandbox first. A request to run a line with `unconfined: true` is accepted only
after a line in the same turn ran in the foreground with the sandbox and exited non-zero, or a line was
refused because the platform could not confine its program, and each such failure earns
one request. The failed line need not be the one the request names. A request made before any line
has failed or been refused that way is refused without asking you, and the planner is told to run
the same line in the foreground with the sandbox first. Where the refusal was a closed `run.network` this platform cannot
deny, the planner is told that a line with no sandbox, or the mode `off`, runs with the network
open. A request you decline keeps the one it earned, and accepting one spends it.

When a request for `unconfined` or `scopes` is refused, the model is told one sentence that does not
say which setting withheld it, and you are shown a note beside it naming each cause that held, so you
can tell which setting to change. The audit trail records the same causes.

**A program that was not started is not reported as a line that may have run.** Where a program could not be
confined, or could not be started because it is missing or the system refused it, the result says so. Where
nothing of the line had started, it says the line was not run. Otherwise it says the line stopped at a
program that was not started, and that the part before it may have run. For a program that could not be
confined, it also says that running the same line again is refused the same way until one of the routes it
names is taken: `unconfined: true`, and the sandbox mode `off`, each named only where the session would accept
it. A line left running in the background is told the same. A program inside a `$(...)` that is refused for
want of confinement is told this same way too: not started, the routes named, and the request earned. Only a
program inside a `$(...)` that could not be started at all, because it is missing or the system refused to
start it, is told in the older words: that the command substitution produced no value and the line may have
run in part, with no routes named, and the refusal earns no request for no sandbox.

A line stopped at its deadline or by you, a line that already ran with no sandbox, a line started
with `background: true`, a line moved to the background and a failure a delegate reported earn
nothing. A line whose own redirection leaves the workspace is the exception:
the sandbox refuses it before anything runs, so it is accepted without a failure, as
[described below](#a-redirection-is-a-write).

## Patterns become the files they match

Expansion happens against the tree at approval time, so what you read at the prompt is the file list
rather than the pattern. A pattern matching nothing is passed to the program as written, as a shell
does, so a pattern meant for the program, as in `find . -name '*.md'`, is quoted in case a file
matches it. An option that carries its value, such as `--include=*.md`, is always passed as written
and never looked up, so a file named like it cannot change what the program receives. A dash with
no option name before the `=`, a pattern ahead of the `=`, and a dash with no `=` are still patterns.

`**` steps over the directories a listing steps over, so it does not descend into
`.git` or `node_modules`.

**The names a pattern matched are for you, not the planner.** The prompt shows the expanded plan. The
planner is told the line as it wrote it, with the pattern, in a run's result, in a job's start and end,
and in an error. A refusal by a `deny` rule names the program and no operands.

A word a pattern produced counts as a file the line reads only where the program reads it as a file,
whether the pattern matched a name or matched nothing. `cat incoming/*` takes its label from what the
trust map says about `incoming/`. `basename incoming/*` may print the names, so the line is asked about
and its output is quarantined, and it is the same when nothing in `incoming/` matches, so the question
and the label do not tell whether a name exists. A line where a matched name starts with `-` is read as
an option and is asked about too. Quoting the pattern, as in `basename 'incoming/*'`, passes it as
written and keeps the line proven by what it reads.

Expansion is bounded in both directions: a word standing for more than 100 arguments is refused, and
the refusal says the cap and not how many names a pattern matched, because the planner may not learn
that from a directory nobody vouched for. The walk gives up after 4,096 directories. An approval prompt nobody reads grants
everything and asks nothing.

## A redirection is a write

`> out.txt` is a file this line creates or truncates. It appears in the plan's write set, it is shown
at the prompt, and it takes every rule a write takes: the permission rules, the trust map's answer
for that path, and the confinement that keeps a write inside the workspace. `>>` is a write, and
`2>&1` renames a stream and touches no file.

**A redirection outside the workspace is refused until you open its directory, or the line runs with no
sandbox.** bravebot, not the sandboxed program, opens the file a redirection names, so a destination
outside the workspace and the directories you opened is refused. The refusal gives the same remedy a
file tool's write to that path gets: open the directory the file is in, or the directory itself, with
`/add-dir` or `--add-dir`, with a warning where that directory holds the working directory. Once it is
open, the same line writes the file. No directory is offered for a credential location, for a path under
[`permissions.readsStayInWorkspace`](../customize/configuration.md), for a name that is not UTF-8, or where
a link carried the path out. In a run nobody can be asked in, such as a one-shot run, the planner is told
the remedy is none and to name the path it needs in its reply. A redirection written inside a shell's
command string, as in `sh -c 'echo hi >> file'`, is opened by the sandboxed shell, and the failure note says
to write it on the `run` line itself, where a refusal names the file. Where the session accepts it, the
planner is also told it can start the line with `unconfined: true`, as for a file you asked for such as
`create ../hello.txt with howdy`. You are asked about that
one line every time, the prompt lists the file and says the line runs with no sandbox, and no answer
to it is remembered. The same redirection runs without the argument under `--sandbox off`, where no
program is sandboxed. A delegate, the desktop app, and the `strict` and `read-only` modes do not
accept it, and neither does a directory you did not trust. The file tools stay inside the workspace
whatever you answer.

**`> /dev/null` discards, so it is not a write.** Sending a stream to `/dev/null` (with `>`, `>>`,
`2>`, `2>>` or `&>`) writes no file, so the path joins no write set and no write rule is asked about
it; the prompt still shows where the stream went. Only that exact spelling counts: `/dev/../dev/null`,
or a link to the device, is an ordinary path and is refused as one outside the workspace.

**A destination is checked again just before each open.** If an earlier part of the line left a link
that points outside the workspace and the directories you opened, the line stops there and names the
destination. This holds for a file the line opens a second time. The `deny` rules and a delegate's
`writes:` limit are asked again at each open too, so a link or hard link left at an approved name that
leads to a denied file stops the line. A file a `$(...)` assignment value cannot open is named once,
under the directory as the line wrote it. On a volume that folds case, a line
that redirects to one file under two spellings is refused as a second writer. On Windows a target that
reads as another file (a stream, a device such as `NUL`, a trailing dot or space, an 8.3 short name) is
refused before any rule is consulted, for a file read with `<` as for one written. A short name is
accepted only in the spelling of the open directory the target lands in. The message for `NUL` points to
`/dev/null`.

**A redirection also records what it wrote.** Where the line's output is untrusted, every file the line
opened for writing becomes untrusted under every name the file has, so a symbolic link or a hard link to it
does not leave it trusted. That is what stops a program's output being read back as
trusted. Where the output is trusted the map is left as it was, because `>>` keeps whatever the file
already held and vouching for a program answers for the program rather than for one file's contents, so
a line never raises a path's trust. What is recorded is what the line actually opened rather than the
write set, so a branch the line decided against leaves its destination alone.

A file a redirection made untrusted stays quarantined for every later reader, delegates included, until
it is vouched for or a whole write of trusted content replaces it. A `read_file` held back for that
reason says so. `edit_file` is refused while the file is quarantined, and `write_file` replaces the whole
file, so to add to a file and keep it readable, use `edit_file` rather than `>>`. The reason is kept for
the running session only: after a resume the file is still quarantined and the result may not say why.

The one direction has a cost: a file a vouched-for line overwrote stays untrusted until you say
otherwise, so reading it back is quarantined and costs a prompt.

**`< secrets.txt` is standard input, so that run asks every time.** The file's bytes go into a
program, which releases your data somewhere this policy stops governing, so a `<` meets the
private-input gate whatever the trust map says about the path, whatever you have vouched for, and
whatever a rule in the settings file allows. Any step's redirection counts, since a step in the middle
of a pipeline is handed the file the same way.

A target must compile to exactly one literal path. A pattern is refused even where it matches one
file today, because a destination worked out from what is on disk moves when the tree does, and the
plan would stop saying where the bytes go.

**A line that writes is put to you every time**, whatever you have vouched for and whatever you have
remembered. Vouching is keyed on a program and its arguments, and a destination is neither, so a
remembered command cannot pick one up unseen. Both redirections are among the prompts that
[offer no `a`](#a-is-withheld-where-an-entry-would-cover-a-line-you-did-not-read).

## Python does not import from the directory it runs in

When the program a line starts is a Python interpreter (`python`, `python3`, `python3.12` and the
file a link such as a virtual environment's `python` leads to), the plan starts its arguments with
`-P`. Python then leaves the script's directory, or the working directory for `-c` and `-m`, off its
module search path, so a file there named like a module the program imports does not run in place of
the module. The prompt, the trail and the text the agent is told show the arguments with `-P`, and an
answer you kept for the same line without it does not cover it, so you are asked once more.

A line that already starts with `-P` or `-I` is left as written, and so is a Python older than 3.11,
which does not take the option. A script that imports a module from its own directory needs
`env PYTHONPATH=. python3 script.py`, or the module packaged. A Python started by another program,
such as `sh -c 'python3 ...'` or `uv run`, is not changed.

When a step started this way exits non-zero, the agent is told that bravebot started python with
`-P` and that the script directory is not on the module path. It is told for any non-zero exit of
that step, because bravebot does not read what the step printed to decide.

## Something that wants a terminal is refused before it starts

`git rebase -i`, `git add -i`, an editor, a pager without `--no-pager`: refused when the line is
compiled, with the thing to do instead. `git rebase -i` is let through when the line names the editor
outright, as in `GIT_SEQUENCE_EDITOR=<command> git rebase -i <base>`, `GIT_EDITOR=<command>` or
`git -c sequence.editor=<command> rebase -i <base>`, with a literal command that needs no terminal.
`git rebase --autosquash <base>` without `-i` and `git commit --fixup=reword:<sha> -m <message>` need
no editor at all. `git commit` is refused when it gives no message, because git would open an editor
(unless the line names `GIT_EDITOR` or `-c core.editor`). `-m`, `-F`, `-C`, `--message`, `--file`,
`--reuse-message` or `--no-edit` lets
it through, and so does a plain `--fixup=<commit>` (or `--fixup <commit>`), since git writes the
`fixup!` message itself. `--fixup=amend:<commit>` and `--fixup=reword:<commit>` open an editor and
are refused unless a message option is also given. `--squash=<commit>` is refused. The list is a
convenience rather than a guarantee. Something
interactive that is not on it reaches [the deadline](#a-line-has-a-deadline) and comes back with
what it printed.

Standard input is empty unless the line redirects a file into it or the planner named a reference, so a
step that reads it gets nothing rather than the terminal.

## The output

| | Label |
|---|---|
| the plan (programs, arguments, and the files it writes) | `(T,pub)`, because a person approves the compiled plan |
| standard input | may be untrusted; a person approves when it is private |
| standard output and error | `(U,priv)`, quarantined |
| …for a line every step of which a person vouched for, fed nothing untrusted | `(T,priv)` |
| …for a line that asked for `unconfined` or `scopes` and was accepted | `(U,priv)`, whatever vouched for the same line without the request; the [audit trail](../security/audit-trail.md) states it |
| …for a line that [proves what it read](#a-line-that-only-reads-what-you-vouched-for-does-not-ask) | the trust map's answer about what it read, private |

**Output nobody vouched for is not shown to the planner.** It comes back as a reference, like a file
it may not read, and can be passed to `spawn_processor` or written to a file with `write_file`. It is
not capped, since none of it enters the conversation.

That result also tells the planner what would lift the quarantine, naming three things in the order
they apply: **this** result through [`read_output`](tools.md#read_output), the next one once a person has
vouched for every stage of the exact command, and a file through `read_file`. Only where a command
produced it, so a quarantined *read* carries no advice about vouching for a command nobody ran.
Without those a planner reads one quarantined result as proof that programs are unreadable and stops
running them, which is not what happened: the label is about who answered for the command.
Who answers `read_output` is said once, in the tool's own description, which is rebuilt for each
request from the current mode and screening, so a mode change mid-turn shows on the next request.
[Bypassing with no screening](../security/permission-modes.md#bypassing) tells the planner that the output
comes back as text it can read, since nobody is shown it. Screening ([`--vet`](../security/permission-modes.md#bypassing))
changes it in any mode: a check's word answers first, so the planner is told the output comes back as
text it can read or that it was kept back. Otherwise the planner is told you see the output and decide.
The description names neither the mode nor the check. A run's result carries only the reference, the
advice about vouching for the command (left out where a remembered line already stops the asking, and
left out where the mode answers runs without asking, as bypassing permissions does, since a run the mode
approved vouches for no program; the result then says that what was printed cannot be shown in this turn), and,
where the call passed `read: true` and the output did not come back, a note that the argument did not
return it.

A command that printed nothing, such as a `mkdir`, has nothing to keep back. The planner is told it
printed nothing, with no reference and no advice, and the transcript does not mark it as kept from
the planner. That is decided from the size of the output alone. The same holds when the call passed
`read: true`, or when the planner calls `read_output` on such a reference: no check is made, nobody
is asked and nothing is released for output that holds no bytes, and the result says the command
printed nothing.

**Every result says how the run ended**, in front of what the program printed: that every step
exited zero, which step did not and with what code, or that the line reached
[its deadline](#a-line-has-a-deadline) and either went on in the background or was stopped. This
holds for lines joined with `;` or `||`
too: a later step that succeeds does not hide an earlier failure. A step that `SIGPIPE` ended because
a later step of the same pipeline closed its input and exited zero, as `producer | head` does, is
not a failure: the result says the run exited 0 and that the step stopped because the next step
closed its input. Any other signal, and `SIGPIPE` with no later step that exited zero, is still
reported as a failure. A step on the left of a `||` that failed is handled when the right side then
ran and exited zero, as `printenv NAME || true` does: the result says the run exited 0 and names the
step, as in `step 1 exited 1 and the line went on after ||`, and no sandbox sentence follows. A
failure the line did not handle (`false ; echo done`, `false || false`, or a later failing step as
in `false || true ; false`) is still reported as one. A handled step still counts as a failed command
where the session records whether the last command failed. A step a signal ended is named by the signal's number and, where the system
names it, the name: `step 1 was ended by signal 9 (SIGKILL)`. It is said for quarantined output too,
where the planner holds a reference it may not read. The verdict is read off the processes and the
clock, never out of a byte the program printed, so it is structure exactly as a line count is and
puts nothing in the planner's context that a program chose.

**On macOS a failed `pgrep`, `pkill`, `killall`, `lsof` or `ps` is not an answer.** The sandbox
refuses listing processes, so those programs fail whether or not the program they look for is
running. The result says so, and says that a local service is found by connecting to its port, such
as `curl http://127.0.0.1:9222/json/version` for a browser started with
`--remote-debugging-port=9222`. The description of `run` also tells the planner to look for a
browser's debugging port before it asks you about quitting or relaunching the browser. That connect
needs no scope from a line with an open network and no host list. A line a host list holds to its
proxy reaches only the proxy's port of this machine, so the probe is refused there. On Windows a
container may reach a port of this machine only with a machine-wide loopback exemption, so the probe
may be refused there too. The planner may still ask you about the browser. See
[confinement](../security/security.md#confinement).

Output the planner **may** read comes back as text, capped at 16 KiB unless
[`run.maxOutput`](../customize/configuration.md#runmaxoutput) names another figure. Past the cap the
head and the tail are kept and the middle dropped, with a line in between saying how much went and
the byte it starts at. The cap is on what enters the conversation rather than on what the command
printed, and the whole of it stays available as a reference, which
[`read_output`](tools.md#read_output) reads back a page at a time without asking you.

The text the planner reads has its colour codes taken out: each complete `ESC [`, digits, `;` or `:`,
`m` sequence is removed, and the result ends with a sentence saying how many were, such as `14 colour
codes were taken out of this output.` Output with none gets no sentence, and every other escape is
left as it is. This is done after the cap has cut, so the byte a cut marker or a page names is a byte
of the reference, and the reference keeps the codes. It covers a `run` result, `read: true`,
`job_output`, the account of a job's end and a `read_output` page or search. Output the planner may
not read is neither changed nor counted.

## A creation that no session link follows

A `run` whose own words are `gh pr create`, `gh issue create` or `pr-fix.py open` and that exits with
status 0 gets one more sentence after the line saying how it ended, where the session holds no link of
that kind. It says the session's link is not read from the address the command printed and that a
later command naming the number, such as `gh pr view <number>`, sets it. The sentence depends only on
the words of the command, its exit status and whether the session holds a link of that kind, so it
is the same whatever the program printed. It is left out after a failed creation or a `--help`, in a
delegate, in a front end that keeps no links and in an [incognito](../using/incognito.md) session.
See [telling sessions apart](../using/sessions.md#telling-sessions-apart).

## Reading the output in the same result

`read: true` asks for what the line printed in the result that ran it. When you
[bypass permissions](../security/permission-modes.md#bypassing) and have not asked for screening,
`read_output` is always answered yes and nobody is shown anything, so the answer is given at once: the
output comes back as text the planner may read, with the same label and the same entry in the audit
trail that `read_output` would have written, and the reference it was kept under beside it. That saves
the model round a `read_output` call would have cost. Output longer than the
[`run.maxOutput`](../customize/configuration.md#runmaxoutput) cap is the exception: the planner asked
before it could see the size, so it gets the reference, which states the size, and is told the output
was too long for one result. It is told where the rest is too: `read_output` hands back the whole of
it, and a filter such as `tail` given the reference as `stdin_ref` reads part of it without the line
being run again.

In every other mode `read` changes nothing where you are asked: the output is quarantined as usual, and
you are asked only when the planner calls `read_output`. Where screening is asked for
([`--vet`](../security/permission-modes.md#bypassing)), the check reads the output at the run, and when
it finds nothing the output comes back in that result with the same label and audit entry
`read_output` would have written. When it does not, or cannot be made, the output stays behind its
reference, nobody is asked, and the result says the argument did not return it. Under bypass the
person is also told that auto-vetting kept the output back. The same holds for an
[agent definition](../customize/agents.md) whose `tools` leave out `read_output`. `read` must be
`true` or `false`, and it is refused beside `background: true`, since the result that starts a job
holds nothing the job has printed. [`job_output`](tools.md#job_output) takes `read` too: a look that
passes `read: true` gets the slice in its own result on the same terms, and the account of a job's
end does too where the job's latest look passed it. [`fetch_url`](tools.md#fetch_url), [`search`](tools.md#search),
[`list_files`](tools.md#list_files) and the tools of an
[MCP server](../customize/mcp-servers.md) take the same argument, described under
[Asking for the result in the same call](../security/vetting.md#asking-for-the-result-in-the-same-call).

## Filtering something the agent may not read

`stdin_ref` names a reference, and its contents are fed to the first program's standard input. That
is how `sed`, `awk`, `grep` or `jq` are run over a fetched page or a quarantined result: the agent
names the reference it was given, the bytes go into the program, and nothing along that path reads
them. The answer comes back quarantined the same way any other run's output does, so it can be
written to a file, handed to a processor, or shown to you with
[`read_output`](tools.md#read_output).

The run prompt names the reference beside the plan, because what a program is fed is as much a part
of what you are approving as what it runs. Where those bytes are **yours** (the output of an
earlier command, a file out of your workspace) feeding them to a program releases them somewhere
this policy stops governing, so the prompt says so and asks every time, whatever is on the vouched
list ([`a` is withheld](#a-is-withheld-where-an-entry-would-cover-a-line-you-did-not-read)).

**A line fed any reference is asked about every time, public page or not.** A vouched or remembered
entry records the program and its arguments and not what it was fed, so `python3 -` approved for
one fetched page would otherwise run unasked on the next. The prompt offers neither `a` nor `r` and
says why. A `permissions.allow` rule you wrote still decides such a line, and so does the audited
proof road when the line writes nothing and reads only paths you vouched for.

**Vouching for a filter does not make a page trustworthy.** A program prints what it was given, so
a line fed content nobody vouched for comes back quarantined even where every step of it is a
command you vouched for. Otherwise a single `a` at a `sed` prompt would be a way to read any
quarantined document as trusted text, which is the thing the split exists to prevent.

`stdin_ref` and a `<` redirection are two ways to fill one standard input, so a line may have one
or the other and not both, and a background line may have neither: nothing is waited for there and
nothing is fed either.

Output the planner may already read needs none of this to be narrowed: `read_output` takes a
[`pattern`](tools.md#read_output) over it and answers with the matching lines, so no second line is
run and nobody is asked.

## What a program is handed

A step gets the environment bravebot is running in, **less the credentials bravebot holds for itself**:
`SERVICES_KEY_AICHAT` and `BRAVE_SERVICES_KEY_ID`, the crash report address, `BACKTRACE_SUBMIT_URL`, a
Bedrock API key, `AWS_BEARER_TOKEN_BEDROCK`, which bravebot reads only from your own files and the
environment and sends only to Bedrock, and the passphrase that opens an encrypted client key for a
mutual-TLS handshake, `BRAVEBOT_CLIENT_KEY_PASSPHRASE`, which bravebot presents only to the host that
handshake is with. Every step, not only the
first, and removed rather than blanked, so a program that tells an unset variable from an empty one
sees what a machine that never held the credential sees. A `NAME=value` written in front of a program
does not bring one of the removed credentials back: the removal is applied again after the line's own
assignments. You approve the plan, the resolved binaries
and the directory. The environment is not among them.

The description of `run` tells the planner that these five are removed, and that the variables your
settings name as a gateway's token, as the Brave Search key or in `run.scrubEnv` are removed too,
without listing those. It
also says that a program reporting one of them unset says nothing about whether you have set it, so a
build that fails for want of one is not reported to you as a gap in your setup.

**The rest of your environment stays, and that is not an oversight.** `run aws s3 ls` and `run gh pr
list` are ordinary requests, and no rule matching variable names can tell one of those from an
exfiltration, so `AWS_PROFILE`, `GITHUB_TOKEN` and `NPM_TOKEN` are left where they are. What the run
prompt tells you about the remainder is the truth: a run has the access your own shell has. Name
anything of your own you want withheld in
[`run.scrubEnv`](../security/sandbox.md#runscrubenv), where an entry may be a pattern such as
`AWS_*`.

:::note
**This is not confinement.** A program that reaches the network is unpoliced and can send anything it
can read: a file, the workspace, a credential of your own. What closes here is the narrow part of the
gap, the credentials you could not have been shown at the prompt and had no way to withhold. Nothing
is established about what the program then does, and the label on its output is unaffected.
:::

A line you typed yourself in [shell mode](../using/shell-mode.md) is not this and keeps your whole
environment, since it is meant to behave as your own terminal does.

## A line has a deadline

Every line is given 300 seconds unless the call names its own. `deadline_seconds` raises or lowers
that, and is held between 1 and 600: a value outside those becomes the nearer of the two, and one that
is not a whole number of seconds is refused before anything runs. It has no effect with
`background: true`, which is not waited for at all.

**Both figures are yours to name.** `run.defaultSeconds` and `run.maxSeconds` in a settings file say
what a line with no deadline of its own gets and the most one may ask for; see
[configuration](../customize/configuration.md#rundefaultseconds-and-runmaxseconds). Raise the first
where your build takes longer than five minutes, so a line the agent did not think to put a deadline
on is not stopped partway through. A line that runs longer than your prompt cache lifetime (five
minutes unless `promptCacheTtl` says `1h`) makes the next request write the whole conversation to the
cache again, and the agent is told so, so it starts such a command in the background and watches it in
shorter waits. The agent is told whichever figures are in force, so a ceiling you
raise is one it knows it may ask for.

When the deadline runs out, what happens depends on the shape of the line. A line a job can hold, which
is one pipeline with no redirection, is **handed to the background** rather than stopped: the same
programs go on running, the call returns at once, and the agent reads what they printed with
[`job_output`](tools.md#job_output). A line no job can hold, because it is joined with `&&` or `||` or
sends a stream where a job would not read it, is **stopped**, and what it printed before that comes back
exactly as it would from a line that ended on its own, under the same label. Reaching the deadline ends a
run rather than failing it either way, so a program that never exits, like a server told to serve a page,
still gives you everything it printed. The result says which of the two happened.

If a line is stopped at the longest deadline a call may name, the result says that a longer deadline
is unavailable. If the work can run as one pipeline without redirections or supplied input, the agent
can use `background: true` for that pipeline. A build or test that may outlast the ceiling can start
in the background from the first if it meets those conditions.

On Linux and macOS each step leads a process group of its own. A stop asks the group to end first, so
the programs the step started are asked with it, and gives it two seconds to finish what it holds, such
as removing a `.git/index.lock`. Whatever is left after that is killed. A stop at the deadline or by you
can still leave lock files or partly written output behind, and the result says so, so check what the
line started. The step is not in the session's own process group: Ctrl-C at a one-shot run, a closed
terminal or a `SIGTERM` to a background session does not reach it, and a session ended that way leaves
the steps it was running.

Being cut short neither raises nor lowers the label on the output. Finishing inside the deadline says
nothing about what a program did.

See [Vouching for a command](../security/permissions.md#vouching-for-a-command) for what `a` grants.

## Leaving a pipeline running

`background: true` starts the line without waiting for it and hands back a job name, which
[`job_output`](tools.md#job_output) reads. This is for the program no deadline can serve: a
server told to serve serves, prints as it goes, and never exits, so waiting for one and killing it at
the limit leaves no moment at which it is up and can be talked to.

**Every gate is the one a foreground run passes, at the same point.** The rules, your approval, and
the label the output will carry are all settled before anything starts. Being left running is not a
reason to ask for less.

`deadline_seconds` does nothing here, since nothing is waited for.

Anything a job wrote to standard error is marked as such wherever it is reported, so an error message
is not read as though the program had printed it as output. [`/jobs`](commands.md#jobs-stop-name-delegate)
lists the jobs a turn has started and stops one.

Each look at a job with [`job_output`](tools.md#job_output) is a slice: the bytes the job printed since the
previous look, with the count of lines that begin in it. Earlier slices are in the earlier references the
result lists, which is every earlier look at the job, so a line printed before a slice is in one of those and not in the latest.

**One pipeline, and no redirection.** A line with `&&` or `||` decides where to go next by waiting on
the part before it, and nothing waits here; a redirection names a destination nothing is reading.
Both are refused rather than half-honoured. A redirection inside a `NAME="$(...)"` assignment value
counts too, so such a line cannot be started in the background.

**In the terminal interface a job outlives its turn.** The session owns the pipeline: a server
started in one turn is still running when you ask the next question, and the model is told at the
start of each turn which jobs are still going and under which names. A job ends when it exits, when
you or the model stops it, when you `/clear` the conversation, or when the session ends. `/branch` does
not end one: the copy is the same process, so the job keeps running under the sandbox profile it started
with and is listed and stopped from the copy. The copy forgets the path and host answers the job started
with, so a `run` started in the copy asks about them again, while the programs you vouched for come
across and are not asked about. A job that
finishes between turns is reported at the next turn's first round. `/jobs stop` between turns stops
the job at once, since no turn is there to read it. A stop still waiting when a turn ends is carried
out as the turn finishes, and repeating `/jobs stop` on a row that still reads `being stopped`, with no
turn running, carries it out too. A one-shot run (`-p`), an incognito session and
a delegate keep the older rule: the turn owns the pipeline and ending the turn kills it. The terminal
shows each job while it runs ([Moving a command to the
background](../using/interactive-mode.md#moving-a-command-to-the-background)).

## Moving a running command to the background

A line the turn is waiting on can be moved to the background by the person at the terminal, with the
key the hint line names (`ctrl-b` unless you [moved it](../using/interactive-mode.md#moving-a-key)).
Only the interactive terminal client has the key: one-shot mode and the desktop app wait as before.
In the terminal client, a message sent while the line runs also moves it once the line has run for
10 seconds, so the turn reads the message without waiting for the line to end.
The command is not stopped or started again. It becomes a job exactly as if it had been started with
`background: true`, and the agent's result for the call says the user moved it, after how many
seconds, and under which job name. Nothing it printed is in that result, including what it printed
before the move: [`job_output`](tools.md#job_output) returns it, in the first look at the job.

**Only a line a job can hold is offered.** That is one pipeline with no redirection, the same lines
`background: true` accepts. A redirection inside a `NAME="$(...)"` assignment value counts, so a
line with one is not offered. A line that reads its input from an earlier result and one a delegate is
running are waited for to the end, and the hint does not name the key while they run. A line that
asked for its output with `read: true` can be moved: the result for the call is then the move, and
[`job_output`](tools.md#job_output) returns the output.

**The deadline goes with the wait.** A moved line is not killed when its `deadline_seconds` would
have run out, because a deadline is how long the turn will wait and the turn is no longer waiting.

**The turn still owns it in one-shot mode and an incognito session.** Ending the turn
kills it, as it kills every job. In the terminal interface the session owns it instead, so it
outlives the turn exactly as one started with `background: true` does. Stopping the turn with Ctrl-C
at the moment of the press stops the command: a stop always wins over a move.

**The deadline moves a line without anybody pressing the key.** A line the key is offered for is
handed to the background when its `deadline_seconds` runs out, rather than stopped by it, so a build
nobody pressed the key for still finishes and can be read with [`job_output`](tools.md#job_output).
The key is the terminal client's; the deadline hands a line on wherever the line is one a job can
hold. A line fed with `stdin_ref` and a delegate's line are stopped at their deadline, because neither
is offered the handoff.

The audit trail records the move as a `handoff` entry naming the job and when it happened. A person's
move says the user moved the line, and the deadline's says it was handed to the background at the
deadline, so a command that went on without a deadline is told apart from an agent that decided not to
wait for one.
