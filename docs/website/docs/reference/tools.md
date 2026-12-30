---
sidebar_position: 3
title: Tools
description: Built-in tools for files and notebooks, search, git, language servers, commands and jobs, web requests, quarantine, processors, delegates, skills, memory, watches and session messages.
---

# Tools

There are twenty-seven tools, and no way to add another from a configuration file. Each one splits its
arguments into **routing**, the part that decides where the effect lands, and **content**, the part
that is merely carried.

**Not every tool is sent in full on every request.** Seventeen form a fixed core list, sent in full
whenever the turn would offer them: [`read_file`](#read_file), [`list_files`](#list_files),
[`search`](#search), [`write_file`](#write_file), [`edit_file`](#edit_file), [`run`](#run),
[`job_output`](#job_output), [`read_output`](#read_output), [`vet_content`](#vet_content),
[`spawn_processor`](#spawn_processor), [`spawn_agent`](#spawn_agent), [`load_skill`](#load_skill),
[`search_skills`](#search_skills), [`ask_user`](#ask_user), [`todo_write`](#todo_write),
[`fetch_url`](#fetch_url) and [`read_git`](#read_git). Every other tool the turn would offer is held
back and listed by name under [`load_tool`](#load_tool), which the planner calls to have one sent in
full from its next request.

| Tool | Routing | Content | Asks you? |
|---|---|---|---|
| [`read_file`](#read_file) | `path`, `path_ref`, `offset`, `column`, `limit` | none | only to trust a quarantined file |
| [`list_files`](#list_files) | `directory`, `pattern`, `depth`, `read` | none | no |
| [`search`](#search) | `pattern`, `directory`, `include`, `offset`, `case_sensitive`, `context`, `output`, `read` | none | no |
| [`repo_map`](#repo_map) | `directory`, `budget` | none | no |
| [`read_git`](#read_git) | `query`, `repository`, `revision`, `path`, `pattern`, `count`, `skip`, `offset`, `limit`, `messages`, `since`, `until` | none | only if what it would show holds a credential |
| [`lsp`](#lsp) | `operation`, `path`, `line`, `character`, `query` | none | **yes, to start a language server** |
| [`write_file`](#write_file) | `path`, `path_ref`, `contents_ref` | `contents` | **yes, unless the path is vouched for and the contents are trusted** |
| [`edit_file`](#edit_file) | `path`, `path_ref`, `replace_all`, `cell`, `cell_action`, `cell_type` | `old_text`, `new_text`, `edits` | **yes, unless the path is vouched for** |
| [`apply_checkout`](#apply_checkout) | `checkout`, `paths` | none | **yes, for every file** |
| [`run`](#run) | the compiled plan, `directory`, `background`, `deadline_seconds`, `stdin_ref`, `read`, `scopes` | stdin | **yes, unless vouched for, remembered, ruled on or proven** |
| [`read_output`](#read_output) | `ref`, `offset`, `pattern` | none | **yes, unless the planner may already read it** |
| [`vet_content`](#vet_content) | `ref` | none | **yes, that is what it is for** |
| [`job_output`](#job_output) | `job`, `kill`, `wait_seconds`, `until_exit`, `read`, `answer` | `send` | no |
| [`fetch_url`](#fetch_url) | `url` | none | **yes, unless a rule names the host** |
| [`download_url`](#download_url) | `url`, `path` | none | **yes: the host unless a rule names it, and the destination every time** |
| [`spawn_processor`](#spawn_processor) | `reads`, `about`, `choose_upto`, `read` | `instruction` | no |
| [`spawn_agent`](#spawn_agent) | `kind` | `task`, `each` | not the call, but its writes and runs do |
| [`load_skill`](#load_skill) | `name` | none | no |
| [`search_skills`](#search_skills) | `query` | none | no |
| [`load_tool`](#load_tool) | `name` | none | no |
| [`ask_user`](#ask_user) | the questions | none | it *is* the question |
| [`propose_plan`](#propose_plan) | the plan | none | it *is* the plan you approve |
| [`request_path`](#request_path) | `path`, `write` | none | **yes, unless you bypass permissions** |
| [`todo_write`](#todo_write) | none | `todos` | no |
| [`remember`](#remember) | `key`, `scope`, `supersedes`, `new` | `text` | no |
| [`remember_ctr`](#remember_ctr) | `scope`, `supersedes` | `condition`, `transition`, `reasoning` | no |
| [`recall`](#recall) | `query`, `key` | none | no |
| [`propose_rule`](#propose_rule) | `scope` | `text`, `reason` | **yes, that is what it is for** |
| [`set_link`](#set_link) | `kind`, `url` | none | no |

Seven more are offered only where they mean something.
[`web_search`](#web_search) goes to a session whose settings name a Brave Search API key, as a variable
in `webSearch.env` that holds text or a file in `webSearch.keyFile`, so not
to one without it and not to a delegate.
[`request_path`](#request_path) goes wherever `run` is confined, so not to a delegate.
[`schedule_next`](#schedule_next) goes to a turn that will be asked again: one inside a self-paced
[`/loop`](commands.md#loop-interval-prompt), and one on a line you typed in a session that can send
it again. Not to a tick of a loop you gave an interval for, and not to a delegate. Not to a line you
type while the session's own loop, goal or standing watch is live: that loop, goal or watch starts
the next turn, and the turn is told which one and what it looks at. Not to a one-shot run or a line
the agent wrote itself. Nothing sends those again, except the first line of a one-shot
[`--goal`](cli.md#--goal-condition) run: the goal sends the work back while its condition is unmet,
and that turn is told so.
[`watch_file`](#watch_file) goes to a session that keeps watches, so not to a delegate, a one-shot
run or a planned run. [`advisor`](#advisor) goes to a session that named a model to consult with
[`--advisor`](cli.md#--advisor-name), the [`advisorModel`](../customize/configuration.md#advisormodel)
setting or [`/advisor`](commands.md#advisor-model--off), so not to one that did not, and not to a delegate.
[`message_session`](#message_session) goes to a background session, so not to a session in a terminal, a
delegate or a one-shot run.
[`image_generate`](#image_generate) goes to a session that configured an image model through
`imageModel` in `~/.bravebot/settings.json` (or `--settings`) or `/image-model`, so not to one
without it and not to a delegate.

[`remember`](#remember), [`recall`](#recall), [`propose_rule`](#propose_rule) and [`set_link`](#set_link) are the planner's side of [memory](../customize/memory.md) and of the [session's links](../using/sessions.md#telling-sessions-apart). None of them
is offered to a delegate, and a session that writes nothing under `~/.bravebot`, an
[incognito](../using/sessions.md#a-session-that-leaves-nothing-behind) one, saves, verifies and proposes nothing.

Every tool also takes `why`, one line from the planner saying what the call is for. It is content
on every tool: it is drawn beside the call for you to read, and nothing reads it or decides on it.
Every tool lists it as required, and a call that leaves it out still runs, drawn with no reason. A
server's tool is the exception, since it is offered as the server
describes it.

A number or a flag that shapes a call is routing too, not content: nothing carries it anywhere, so it
sits on the same footing as the fields beside it. A routing argument naming a **reference** rather
than a path is bound to the context the planner named it in, so a turn whose context has met
untrusted content can name no reference at all.

An unknown tool is reported to the planner rather than ignored. So is an argument a built-in tool
does not take: the call is refused before it runs, and nobody is asked about it. The refusal names
the argument and lists the ones the tool takes. For [`run`](#run) it also says that a variable is
set by writing `NAME=value` in front of the program. A server's tool is sent its arguments as given.

A call whose arguments are not valid JSON is not run. The planner is told so, with the tool's name
where it is one the turn offered, the parser's reason, a short piece of what it sent around the
place the parser stopped (at most 40 characters before and 20 from it), the arguments a built-in
tool takes, and a request to send the whole call again as valid JSON. The error also says the call
was not empty, because the next request may show it with empty arguments. Once the planner's
context has met untrusted content, its text is not repeated in the error. The line on the screen
shows the first sentence of the error, without the piece.

When the planner asks for several calls in one reply, they run in the order it asked, except that two
or more consecutive [`list_files`](#list_files) and [`search`](#search) calls are read at the same
time, eight at most. Their results are added in the order the calls were asked, and what is
quarantined, what the [audit trail](../security/audit-trail.md) records and what is drawn are what
they would be if the calls had run one after another. Every other call, [`read_file`](#read_file)
included, runs alone, after the calls before it and before the calls after it. So does a call that
has a [`tool-finished` hook](../customize/hooks.md) declared for its tool, since the hook could
change the files the next read looks at.

There is **no shell tool**, and there never will be. Nothing the planner writes is handed to an
interpreter. [`run`](#run) takes a command line, and bravebot compiles it itself. See
[Shell mode](../using/shell-mode.md).

---

## `read_file`

Reads a text file from the workspace and returns its lines.

| Parameter | |
|---|---|
| `path` | workspace-relative path |
| `path_ref` | a reference to a file whose name the planner was not shown, e.g. `ref:2` |
| `offset` | 1-based line to start at |
| `column` | 1-based character each line starts at, to read the rest of a line that was cut at 2,000 characters; defaults to 1 |
| `limit` | maximum lines to return, capped so one read cannot fill the conversation |
| `output_of` | in a `.ipynb` notebook, the number of a code cell, from 1 as a read shows them, to get that cell's saved outputs as a reference instead of the cells |

A `.ipynb` notebook that the agent may read comes back as its cells instead of its JSON: a
`[N] kind` line, numbered from 1, then the cell's source. Saved outputs are never shown, only how many
cells hold them, because an output is text a program or a web page produced. A notebook you have not
vouched for is a reference like any other file.

`output_of` asks for one cell's saved outputs. They come back as a reference, even in a notebook you
vouched for, and a processor reads them. A stream, an error and a result's plain text are kept, a
picture or other data is replaced by a line giving its type and size, and the result is cut at
20,000 characters.

A `path` that names no file is tried with its last component's spaces written as U+202F, U+00A0
or an ordinary space, because macOS puts U+202F before `AM` and `PM` in a screenshot's name and it
looks like a typed space. The first of those that is a file is read, under the same rules as a name
typed exactly, and the result says another spelling was read without giving either name. If no
spelling is a file, the error says the file may be named with another kind of space than the one
given. Other Unicode spaces are not tried, and `path_ref` is not respelled. `edit_file` respells a
path too, because it always reads an existing file first, and `list_files` and `search` respell
the directory they are given. `write_file` is not respelled, because a name that matches no file
may be a new file rather than a miss, and neither is `repo_map`.

Long files come back one page at a time, at most 2,000 lines and 100,000 characters, with each line
shortened to 2,000 characters. A line that was cut says which `column` reads the rest of it. A page of long lines ends at the last whole line that fits under the
character cap. The result says so and gives the offset to continue from. A
file that is not text is reported as binary, a picture being the exception. A UTF-16 or UTF-32
file that begins with a byte order mark is shown decoded, and so is a file with a few bytes that
are not UTF-8, such as Latin-1 text, with each such byte shown as U+FFFD. The result says when it
decoded the file, and `edit_file` refuses a file that is not UTF-8, since it would write the file
back as UTF-8. `write_file` refuses the same file when the trust map vouches for it, since the body
would replace it as UTF-8, and replaces a file nobody vouched for as it would any other.
For a file nobody vouched for, a processor or a `vet_content` check is given the decoded text, and
anything that would write that text to a file or hand it to a program as the file is refused.

**A picture in a directory you vouched for is attached for the model to look at, and any other
picture is quarantined and leaves quarantine only through [`vet_content`](#vet_content).** A file
whose extension names a picture or a PDF in a directory you vouched for is attached to the next
message, with nobody asked, and the result says so. Any other comes back as a reference saying what
kind of thing it is. Handed to [`spawn_processor`](#spawn_processor) it arrives as a picture rather
than as base64, so the model looks at it, and what the processor says back is quarantined like any
other processor's answer. The planner sees such a picture itself only if it asks for that one with
`vet_content` and it is let through. A model the gateway lists as not taking pictures or PDFs gets
the reference in either case. You are shown a row saying what it is and how big, and a row saying
how to look at it, and not the first lines of its base64. See
[A picture that arrives](../security/vetting.md#a-picture-that-arrives).

The reason is that a screenshot carries whatever words are in it, so a picture reaches the planner's
context only if you put it there (a picture you dropped on the terminal, or one in a directory you
vouched for) or a check looked at it and you let it through. A path in model output that names a
file outside such a directory is none of those. What kind of file it is comes from the extension and never from the
bytes, so a file cannot become a picture by holding something that looks like one, and a picture
cannot become text by being called `.txt`. That is decided from a name the agent typed. A file
named with `path_ref` is not sorted by the extension of its name, which the agent was not shown, so
once you have vouched for it, it is read by what it holds like any other file.

**A read the planner may not see does not open the file.** Where the content would be quarantined,
you are offered the chance to vouch for that one file at the moment it matters, unless the path names
a picture, since a yes there would grant nothing. An empty file, or one that turns out not to be text,
is asked about like any other. See
[the quarantined-read prompt](../security/trust.md#the-quarantined-read-prompt).

### Every read carries a change token

A read the planner may see comes back with a short opaque token. The same token on a later read means
nobody wrote the file in between; a different one means somebody did. It covers the whole file rather
than the window returned, so asking for less of a file is not mistaken for the file changing, and there
is no hour to be read out of it.

**It says the file was written, not what changed.** A rewrite restoring the same bytes moves the
token, and a filesystem that leaves the modification time alone moves nothing. What it answers is
whether the file looks written to since the last look.

This is how "tell me when this changes" is answered where no watch can be armed: the file is read now,
and the turn schedules the look that would catch a change. In a session that keeps watches,
[`watch_file`](#watch_file) is the better answer and this tool says so. For a file the planner may not
be shown there is no token, and the size in the reference is what there is to compare.

### A repeat read of a file nobody wrote is answered with a notice

Ask for the same window of a file again, with the file as it was, and the result is a short notice
that repeats the change token instead of the lines, which are already earlier in the conversation. A
different offset or limit, or a file written since, comes back as lines. After the conversation is
compacted the lines are sent again, because the round that held them is no longer sent.

## `list_files`

Lists files under a directory.

| Parameter | |
|---|---|
| `directory` | workspace-relative; `.` for the root |
| `pattern` | optional glob: `*`, `?`, `**` and brace groups like `**/*.{rs,toml}`. One with a `/` may be written from `directory` or from the workspace root |
| `depth` | optional; how many directory levels below `directory` to walk, `1` being that directory and no further |
| `read` | `true` to ask for a quarantined listing in the result of this call, given only where the session is offered `vet_content` ([Asking for the result in the same call](../security/vetting.md#asking-for-the-result-in-the-same-call)) |

Set a `depth`. Without one the walk reaches every file underneath, which in a real repository is
thousands of paths. You pay for them in the planner's context, again on every round that resends it,
and again in each delegate handed the same question.

A **bounded** listing names the directories it did not descend into alongside the files, so what
comes back describes the shape of the tree. The pattern does not hide those directories: it says
which files are wanted, and a directory is where the answer might be rather than an answer.

A pattern that names a subdirectory reads only that subdirectory. `src/**` or `crates/agent-*/src/**`
opens `src` or the `crates` directories whose names the pattern can match, and no other directory,
so a call in a large tree finishes quickly and does not report an unreadable directory elsewhere.
A pattern with no `/`, or one that starts with a wildcard such as `*/profile.json` or `**/*.rs`,
can match under any directory and skips none.

A listing stops at the search time budget, `search.maxSeconds` (10 seconds unless the settings name
another), and says so: the result says that the listing ran out of time, that it is incomplete, and
that a directory, a pattern or a depth narrows it. What it collected is the first part of the walk's
sorted order, and how much that is depends on how fast the disk was. Where the walk ran out of time
before it found any file, the result does not say the directory is empty or that the pattern matched
no file. The sentence comes beside the references when the names are quarantined.

A listing of a directory nobody vouched for is quarantined, because a filename is content. Where a
mode or a check answers `vet_content` for you, the result says that repeating the call with `read: true`
returns the listing in one call; where you answer `vet_content`, `read` changes nothing and the result
says nothing of it. It returns
**one reference per entry**, not one for the listing. That is what lets the planner read a file,
process it and write it back without ever being told what it is called. The directories a bounded
walk stopped at are entries too. The result says once what a reference to a file and a reference to a
directory are for. Files that sit next to each other and share a label are given as one line, a count
with the first and last reference and the label, and so are the directories; a file or directory on
its own has a line with its reference and label. There is nothing behind a directory to read, and the
way to what is inside it is another listing with a greater depth.

What a reference to a file is for depends on the label its line shows, and the result says it once
for each label among the files. A file labelled untrusted is one nobody vouched
for, and its reference already is the file, so `read_file` has nothing to add. A delegate, which is
not offered `vet_content` or `read`, is told instead to name the entry's reference as `read_file`'s
`path_ref` or to give `read_file` a path: the read offers to vouch for the file, which bypass mode
accepts without asking, and shows what it holds where the offer is accepted. Where nobody can be
asked and the mode does not answer the offer, as in a one-shot run that is not in bypass, the
delegate is told that `read_file` has nothing to add. A file labelled
trusted is one its label lets the planner read, which is usually a file you vouched for, and
`read_file` shows its lines when the planner names its reference
as `path_ref`. A picture or a PDF is attached to the next message, as
[above](#read_file), and a file that is no longer trusted when it is read comes back as a
reference. A run that is
not offered `read_file` is not told to use it.

A walk does not enter a fixed list of directories, at any depth, and its result does not say that it
left them out: version control (`.git`, `.hg`, `.svn`), build output and caches (`target`, `dist`,
`build`, `coverage`, `__pycache__` and similar), dependencies (`node_modules`, `vendor`,
`third_party`, `site-packages`, virtual environments and similar) and linked worktrees (`.worktrees`,
`.claude/worktrees`). A project with a `vendor` or `build` directory therefore lists as though it had
none. The tool description gives the planner the full list, and naming one of them as `directory`
lists it.

A walk does not enter a symbolic link, to a file or to a directory, and does not name one. Its
result says how many links it did not enter, as a number, and a directory made only of links is
said not to be empty. That holds when the names are quarantined, where the count comes beside the
references. To see what is behind a link, list the directory it points to by its own name.

On Unix a walk opens each directory from the directory above it and follows no link, so a directory
replaced by a link while the walk runs is not entered and is counted as a directory that could not be
read. On a system that cannot do that, which is Windows, the walk reads each directory by path and
may follow such a link. The listing then says so: its result says that a directory replaced by a link
while it ran may have been followed, that it may name files outside the tree it was asked for, and
that it is unchecked. The sentence comes beside the references when the names are quarantined, and
the `list_files` step of a [plan](../using/manifest-mode.md) says the list is unchecked. It is a fact
about the system and holds no name. A listing on Unix says nothing of it.

The glob is literal and the matcher does not backtrack. Matching is case-sensitive, and a brace
group such as `{r,R}eadme*` covers both cases. A call with a `pattern` whose result holds no file
says so, and names a character class, an extended glob or a leading `!` as syntax the matcher does
not have. A truncated listing says it was truncated. A listing given a `depth` takes at most 200
files and at most 200 subdirectories from any one directory, and names a directory it cut with how
many of its files and subdirectories it left out; where the names are quarantined, those counts come
beside the directory's reference. Listing it with no depth shows the rest of its files and the
files under its subdirectories, up to the cap of 2,000 entries, and names no subdirectory.

## `repo_map`

Lists the declarations in a directory's source files, the ones other files mention most first. It
needs no language server, so it answers where [`lsp`](#lsp) cannot be started.

| Parameter | |
|---|---|
| `directory` | workspace-relative, defaults to `.` |
| `budget` | optional; tokens the map may take, 100 to 8000, 1000 unless given |

It reads Rust, Python, JavaScript, TypeScript, Go, Java, Kotlin, C and C++ files, and recognises a
declaration by the line that opens it, so a signature split over lines is shown by its first line. In
Java, C and C++ it finds types and macros, not functions or methods. A name is ranked by how many
other files mention it, so the ranking is a guide, not a call graph.

Only files you vouched for are read. Files you did not are counted and never named, and they do not
count toward the cap on files, so what a directory you did not vouch for holds does not decide which
of your files the map reaches. A file holding what looks like a credential contributes nothing, and a
file a `deny` rule covers is not mapped or counted toward the cap. A map that shows fewer
declarations than it found, or stopped at a cap, says so: map a subdirectory, or raise `budget`.

## `search`

Finds lines matching a **regular expression** in workspace files.

| Parameter | |
|---|---|
| `pattern` | a regular expression. May be a list, in which case a line matches if it matches any of them |
| `directory` | workspace-relative, defaults to `.`. May name one file, which is then the only file searched and `include` is not consulted |
| `include` | optional glob limiting which files are searched: `*`, `?`, `**` and brace groups like `**/*.{cc,h,mm}`. One with a `/` may be written from `directory` or from the workspace root |
| `offset` | which match to resume from, to read past the match cap ([below](#a-capped-search-can-be-asked-past-its-cap)) |
| `case_sensitive` | defaults to true. `(?i)` in the pattern asks for the same thing |
| `context` | lines to show before and after each match, as `grep -C` does: none unless given, at most 10 |
| `output` | `lines` (the default), `files` for only the paths of the files with a match, or `count` for the matching lines per file and in all. The last two ignore `offset` and `context` and are not held to the match cap ([below](#files-and-counts)) |
| `read` | `true` to ask for a quarantined result in the result of this call, given only where the session is offered `vet_content` ([Asking for the result in the same call](../security/vetting.md#asking-for-the-result-in-the-same-call)) |

Supported: literals, `.`, `*`, `+`, `?`, `|`, `(...)`, `(?:...)`, `[...]` with ranges and negation,
`\d`, `\w`, `\s` and their negations, `^`, `$`, `\b`, `\B`, and a backslash before a metacharacter to
match it literally. `(?i)` ignores case from where it is written to the end of its group and `(?-i)`
stops ignoring it, while `(?i:...)` and `(?-i:...)` apply to only what they enclose.

Two things are absent. **Counted repetition** (`a{2,9}`) is not supported and `{` is an ordinary
character. **Backreferences** are not supported. Captures are never extracted, since a search reports
the whole line. Lookaround, named groups and flags other than `i` are not supported either, and a
pattern using one is refused with a message saying so.

The engine does not backtrack, so a pattern like `(a+)+$` that is exponential elsewhere costs nothing
unusual here: matching is the line's length times the pattern's size, whatever the pattern. That bound
is why the two missing constructs are missing. Counted repetition nested twice multiplies the states a
short pattern expands to, and backreferences cannot be matched without backtracking.

A list of patterns is alternation, one more expression to try per line, so the work is the sum of the
patterns rather than a power of anything. A pattern that is too long or nested too deeply is refused.
Brace groups in `include` are expanded before the walk. Case is folded by the engine rather than by
lowercasing the pattern, which would turn `\D`, `\W` and `\S` into the classes they negate, and a line
is reported as written rather than as it was folded to match.

**Version control, build output, caches and vendored dependencies are not walked**, by name and
without reading anything to decide it. The project's own `.gitignore` is not consulted either: it
would decide what to walk from a file in the tree being walked, and a tree that can hide files from a
search can hide them from review.

A search does not enter a symbolic link, to a file or to a directory, so a file behind one is not
read. Every result says how many links were not entered and that the files behind them were not
searched, as a number with no name, whether or not the search found matches. To search behind a
link, name the directory it points to as `directory`.

A result touching several files is trusted only if **every one of them** is. Where files nobody vouched
for make the result quarantined and a mode or a check answers `vet_content` for you, the result says that
repeating the same search with `read: true` returns it in one call. It says nothing of this where you
answer `vet_content`, where the call already asked, or where the result is empty or past the output cap.
A delegate cannot call `read`, and its quarantined result says instead that `read_file` of a path
offers to vouch for a file nobody vouched for, except where nobody can be asked and the mode does
not answer the offer.
A truncated search tells
the planner it is incomplete. A search that found nothing says which kind of nothing it is: no
matching lines in the files it read, or an `include` that selected no files at all. Those are
opposite facts, and drawn identically the planner reads one as the other. A glob leaning on syntax the
matcher does not have is named for the same reason.

There are three ways to come back partial, and all three say so: stopping at the match cap, stopping
before every file was opened, and running out of time. The last two are the dangerous ones, because
with nothing found there is nothing that looks incomplete. A search that ran out of time says how many
files it opened and that `search.maxSeconds` sets the time. It also says that a directory or an
include glob gives it fewer files to read but does not make the clock longer, since a narrowed search
on a busy machine can run out again. A search is not held to the clock until it has tried its first
1,000 files, so under load the same query covers at least that many files of the sorted order, and a
tree of 1,000 files or fewer is read whole whatever `search.maxSeconds` says. Which files a capped search kept does not
depend on the order the filesystem handed them over: each directory is sorted and its own files are
taken before descending, so a partial answer is the shallow part of the tree and is the same answer
on every machine.

### A capped search can be asked past its cap

A search stopped by the **match** cap reports the offset of the first match it left behind, and asking
again with that `offset` returns the matches from there. An offset past the last match returns nothing
and says how many matches there were.

Only the match cap can be asked past. A walk that stopped short of the tree or ran out of time is not
a page to be continued: narrow the pattern or point at a subdirectory instead.

### Lines around a match

With `context`, each match comes with the lines either side of it, written `path-line-text` where a
match is `path:line:text`, and a `--` line between groups that are not adjacent. Where `directory`
names one file, the path is printed once above the rows and each row is `line:text` or `line-text`.
Those lines are not matches: they count toward neither the match cap nor the offset. A separate cap
bounds how many are
returned, and a search that reached it says it is incomplete. The lines of one result, matches and
context together, are also held to 16,000 characters. A result that reached that says so, and a
match it left out is reached by the offset it names.

A matching or context line is kept to its first 500 bytes. A row of a line that was cut ends with
` … (line truncated)`, the marker [`read_file`](#read_file) writes after a line it cut, and the result
says how many lines it cut and that `read_file` at the line number shows more of each, up to
2,000 characters a line. A line over that is cut by `read_file` too, which says the `column` that reads the rest of it. The sentence names `read_file`
only where the session is offered it, and is said beside the reference where the result is
quarantined. A result with no cut line says nothing of it, and neither do `output: files` and
`output: count`, which write no line.

### Files and counts

`output: files` lists each file holding a match once and no line; `output: count` gives how many
lines match in each file and in all. Neither is held to the match cap, so a count totals every
match the walk read. A walk that stopped at the file cap or the time cap says the result is a lower
bound, and so does a list cut at its own cap of 200 files.

### The caps are configurable

`search.maxFiles` and `search.maxSeconds` set how many files a search may walk and how long it may
spend opening them. `search.maxSeconds` is also how long a [`list_files`](#list_files) walk may run.
Either can be raised as well as lowered, and the two are independent. The built-in
caps are past what an ordinary repository holds; a monorepo, a tree of generated sources, or a
checkout on a network filesystem is where they are not, and there every search comes back partial.
See [Configuration](../customize/configuration.md).

Raising a cap does not unbound a search. The walk still stops at `search.maxFiles`, the reading still
stops at `search.maxSeconds` once it has tried 1,000 files, and the match cap holds regardless of
both. A search's walk is not
stopped by the clock, and a listing's is.

## `read_git`

Reads a repository's history from the files under its `.git`, and its status from those and the
working tree, **without starting git**.

| Parameter | |
|---|---|
| `query` | `log`, `show`, `diff`, `status`, `tags`, `search`, `branches`, `resolve` or `stashes` |
| `repository` | workspace-relative directory holding `.git`, defaults to `.` |
| `revision` | in git's syntax: a branch, a tag, `HEAD`, an id or its prefix, then `~N`, `^N` or `^{commit}`. `log` takes one or a range `A..B`, or `A...B` for what either side has that the other lacks; `show` takes one, or `<revision>:<path>` for a file or directory as it was; `diff` takes two, as `A..B` or `A B`, or `A...B` to compare the merge base with B; `tags` takes none, or one to list only the tags it reaches; `search` takes one and defaults to `HEAD`; `resolve` takes exactly one and no path; `branches` and `stashes` take none |
| `path` | relative to the repository's root. Limits `log` to commits that changed it, `show`, `diff` and `status` to changes under it, and `search` to files under it |
| `pattern` | `search` only, and required there: the regular expression to look for, matched against each line |
| `count` | commits a `log` lists, tags a `tags` lists, lines a `search` prints, or branches or stash entries listed: 20 unless given, at most 200 |
| `skip` | `log`, `tags`, `search`, `branches` and `stashes`: how many to pass over before listing, as `git log --skip` does |
| `offset` | `show` of `<revision>:<path>` naming a file only: the line to start at, counting from 1 |
| `limit` | `show` of `<revision>:<path>` naming a file only: the most lines to print, 2000 unless given, at most 2000 |
| `messages` | `log` only: print each commit's whole message beneath its line |
| `since`, `until` | `log` only: whole days in UTC, written `YYYY-MM-DD`, both ends included |

An argument given to a question that does not take it is refused by name: `count` or `skip` other
than to `log`, `tags`, `search`, `branches` and `stashes`, and `messages`, `since` or `until` other
than to `log`. A `skip` of 0 and a `messages` of false mean the same as leaving them out, so they are
not refused.

`log` prints one commit per line: the first ten characters of its id, the day it was authored, its
author and its subject. With `messages`, the rest of each commit's message follows its line,
indented. A log that stopped with commits left names the `skip` that lists the next page, and a page
holds whole commits. A page with `messages` also stops at 20,000 bytes. A single commit longer than
that is shown as far as its whole lines fit and marked as cut, and the next `skip` moves past it.
`show` prints a commit
with its message and diff, a tag with its message and then its commit, or a file or directory at a
revision. A file is printed from `offset` for at most `limit` lines, and one that stopped with lines
left names the `offset` that prints the next of them. `offset` and `limit` given to any other
question are refused. `diff` compares two commits. A `diff`, a `show` of a commit or a tag, and a `show` of a file stop at 20,000 bytes: a diff ends at the last file it holds whole and says it was cut, so a `path` or a range narrows it, and a file's lines end at a whole line with the `offset` of the next. Two edits far apart in a file show as two hunks, and a one-line change in a file of up to 4 MiB prints its hunk at the line numbers the file has. A side past 4 MiB is described by its size and named with `read_file` on the working copy and `run`, and a file past 1 MiB that a `search` would read is described by its size and named with the `search` tool on the working copy and `run`, each only where the session holds it. Where a stretch of a file cannot be lined up, the answer says which line ranges differ and gives the lines removed and added as upper limits. A merge is shown without a diff and says which diff to ask for.
`tags` lists tags newest version first, as `git tag --sort=-v:refname` does, and given a revision
only those it reaches, as `--merged` does. `search` prints the lines `pattern` matches in the files
at a revision, as `git grep -n` does. Both page with `skip` as a log does.
`branches` lists local branches and then remote-tracking ones, as `git branch -a -v` does, each with
its commit, the current one marked `*`, a detached `HEAD` shown first, and a symbolic remote ref such
as `origin/HEAD` shown as the branch it stands for. `resolve` prints the full id one revision names,
its kind and, for a commit, its log line, as `git rev-parse` does; for `HEAD` it first says which
branch `HEAD` is on or that it is detached. `stashes` lists the stash newest first, as
`git stash list` does, and is the one query that opens a file under `.git/logs`: the stash's reflog,
`logs/refs/stash`, which a deny rule covers as it covers any other file there.
`status` lists staged, unstaged and untracked paths as `git status --short --no-renames` does. It
detects no renames, and lists a file an attribute or `core.autocrlf` would convert, or a
submodule, as not compared. A `status` that runs out of time says it can be narrowed with a `path`
and that `search.maxSeconds` sets the deadline, and names `git status` through `run` where the session
holds `run`.

**Why not just run git.** git runs programs its configuration names: an alias, a pager, a diff
driver, `core.fsmonitor`, and `include.path` pulls configuration in from any file. That configuration
lives in the repository being inspected, so [`run`](#run) cannot prove a git command safe and asks
unless something you set already covers it. `read_git`
applies nothing the configuration names and returns no remote URL, so the same question needs nobody
to answer it.

**It opens only a repository you trust in full.** Following history means following what the files
under `.git` say, so `.git` and everything beneath it has to be trusted before any of it is read.
Anywhere else it says so, and the planner uses `run`. `status` also reads every file in the working
tree, so it answers only where you trust the whole of it; log, show and diff still answer where you
distrust part of it. An answer showing a file you distrust is
quarantined like a read of that file, since a commit holds that file's bytes, and so is a search
that read one, whether or not anything in it matched.

**A deny rule on a file covers its history.** Naming a denied file, as a `path` or as
`HEAD:.env`, is refused. A denied file met in a diff, a listing or a search is left out, and the answer says
so. A rule over `.git` or anything in it keeps the repository closed.

What it would show is scanned for credentials as a file read is, and held back until you agree. A
file's lines in a commit are scanned as that file, so agreeing to one file's key is not agreeing to
another's. A `run` of git whose output the planner could not be shown mentions `read_git`, unless `read_git` would
decline the repository the command ran in.

Blame, `--follow` and a diff against the working tree go through `run`. A repository laid out in a
way that changes what a read means, such as borrowed objects, replace refs, an included
configuration file, `core.worktree`, or a `.git` that is a file, is declined with the same pointer.
A revision that names a ref under `worktrees/` or `main-worktree/`, which lives in another
worktree's directory, is declined the same way.
So is a status over a split or sparse index, a bare repository, or ignore and attributes files
named outside the repository. An answer cut by the count, by 2,000 lines, by 20,000 bytes, or by the search
deadline says it was cut.

## `lsp`

Asks a language server about a symbol: where it is defined, what refers to it, what implements it,
what calls it. It also asks what the server makes of a file. **Starting a server is put to you.**
That holds in every permission mode except [bypass](../security/permission-modes.md) with the sandbox
mode `off`, which answers it for you. A start is refused where nobody can be asked, as in a one-shot
run, unless that answers it. The full reference is [the lsp tool](lsp-tool.md).

| Parameter | |
|---|---|
| `operation` | one of `goToDefinition`, `findReferences`, `hover`, `documentSymbol`, `workspaceSymbol`, `goToImplementation`, `incomingCalls`, `outgoingCalls`, `diagnostics` ([details](lsp-tool.md#checking-a-file-with-diagnostics)) |
| `path` | workspace-relative file holding the symbol, or the file to check for `diagnostics`; required for every operation but `workspaceSymbol` |
| `line`, `character` | 1-based position of the symbol, as a search or a read reported it; not used by `diagnostics` |
| `query` | for `workspaceSymbol`, the name to look for |

This answers what [`search`](#search) cannot. A search for a name finds every comment and string that
mentions it; this finds the declaration the compiler agrees on.

Which server runs and what starting one costs, how to
[declare a server of your own](lsp-tool.md#declaring-a-server-of-your-own), how a location and the
text at it are labelled, and where the index is cached are in [the lsp tool](lsp-tool.md).

## `write_file`

Writes a UTF-8 text file in the workspace, or a picture or PDF the agent holds only as a reference.
**You approve a write before it happens, except where the path is one you vouched for and the
contents are trusted, which is written without a prompt.** A write to a path that already holds a
file replaces it whole, and the agent is told to read or list the path first when the file may exist.

| Parameter | |
|---|---|
| `path` | workspace-relative destination |
| `path_ref` | a reference to the file to write, for a file the planner was never shown the name of |
| `contents` | the complete new contents |
| `contents_ref` | a reference whose quarantined content becomes the whole file |

Contents **or** a reference, never both. A reference that names no file is not a destination. The
planner never chooses a destination on its own, and a write through a `path_ref` is always shown,
since you are the only one who sees which file it is. A path outside the working directory and the
directories you opened with [`/add-dir`](commands.md) is refused before you are asked, and the
refusal says how to open the directory, since no answer to the question would make the write
possible.

A `contents_ref` that holds a picture or a PDF, such as a screenshot a tool returned or a picture
file the agent read, is written as the file it encodes and not as text. The destination is a `path`
the agent names, ending in the extension of the picture's type: `.png`, `.jpg` or `.jpeg`, `.gif`,
`.webp` or `.pdf`. Any other name is refused before you are asked. The question names the
reference, its type, the size of the file and the path, and shows no body. The file is untrusted
unless the picture came from a file you vouched for. A reference that holds a fetched page is
written as the text it was decoded to, so a picture or archive that [`fetch_url`](#fetch_url)
returned is not written this way. A write of one to a `path` ending in `.png`, `.jpg`, `.jpeg`,
`.gif`, `.webp` or `.pdf` is refused before you are asked, whatever the server sent.

One write through a `contents_ref` asks nobody and writes nothing: a reference that was filled from the
very path being written, which puts the file back as it is. The agent is told the path holds what the
reference holds. It applies only while nothing has written that file since the reference was read and no
`run` line has started since. A different path, another spelling of the same path, a reference a
processor's answer about the file filled, or any write after a `run` line, is put to you as usual, even
where that `run` line wrote nothing.

**A yes is not spent if the path may have changed while you were asked.** If the file was written, or
a `run` line started, after the preview was drawn, a yes writes nothing and leaves the file as it was.
The agent is told the path may have changed while you were being asked, and to read it again and
repeat the call. Any `run` line that started during the question has this effect, even one that wrote
nothing. `edit_file` and `download_url` follow the same rule.

A write nobody asked you about, because the permission mode answered it or a rule allowed it, is not
refused for a `run` line that started meanwhile, such as one another delegate started, since you read
no preview. It is still refused if the file was written in between. The agent is then told the file
may have been written, or a command started, since the write was prepared, that no question was put
to you, and to repeat the call.

See [Trusted directories](../security/trust.md#what-a-write-does) for what a write does to the trust
map.

In the terminal, the prompt for a write whose `contents` the agent wrote offers `e`, which opens them in
your editor and puts the write to you again as a diff of the text you saved
([details](../security/permissions.md#changing-a-write-before-approving-it)). What you saved is
scanned for credentials, and the agent is told that you changed the contents and not what they say. A
write from a `contents_ref` does not offer it.

Replacing a **trusted** file with `contents` keeps that file's line endings and its leading byte
order mark, so a file using `\r\n` stays CRLF and a file that began with a mark still does. This
happens before the diff you approve is built, so the approval shows the lines the write changes
rather than every line in the file, and it says `line endings: CRLF kept`. A file nobody vouched for
is not converted, because its terminators are untrusted bytes and nothing may be decided from
those. A file written from a `contents_ref`, and a path with no file yet, are written as given.

Where a language server for the file's language is **already running**, the result also says how many
errors it found and on which lines, and how many warnings. A write never starts a server, and the
server's own messages are never shown, only counts and line numbers. A server that has not finished
indexing, or that did not answer in a few seconds, is reported as such rather than as "no errors". A
file written from a `contents_ref` reports nothing.

A destination that is a named pipe is written to as before. It has no earlier contents, so the diff
shows an empty file and no backup is kept, and a `run` redirection into one is passed over by the scan
of what the line leaves. Reading the destination does not wait for a writer, so the write does not
hold up the other file tools.

## `edit_file`

Replaces an exact passage in an existing file. **You approve an edit as a diff, except in a
directory you vouched for, where it is applied without a prompt.** The agent
prefers this to rewriting a whole body.

| Parameter | |
|---|---|
| `path` / `path_ref` | the file |
| `old_text` | the exact text to replace, matched byte for byte (a file whose lines all end in `\r\n` is the one exception, below) |
| `new_text` | what goes in its place |
| `replace_all` | replace every occurrence instead of requiring exactly one |
| `edits` | instead of `old_text` and `new_text`: several pairs of them for this one file |
| `cell` | in a `.ipynb` notebook, the number of the cell to change, from 1 as a read shows them, with `new_text` as its whole source; 0 with `insert_after` puts a cell first |
| `cell_action` | `replace` (the default), `insert_after` or `delete` |
| `cell_type` | the kind of cell `insert_after` makes, `code` (the default) or `markdown` |

`edits` is applied in order, each pair to the text the one before it left, and all or nothing: if
one pair fails, the agent is told which and the file is not changed. You are asked once, about one
diff of the combined result.

The result gives the agent back each changed region with three lines either side, fewer where many
regions would make the result long, and says how many unchanged lines lie between two regions. Those
lines are scanned for credentials as a file read is. If they hold what looks like a credential and
you have not agreed to the agent being shown that file, you are asked, and one answer covers the file
for edits and reads alike. A no leaves the edit in place and the lines out of the result.

Where a language server for the file's language is already running, the result also says how many
errors it found and on which lines, and how many warnings, as a `write_file` result does
([details](lsp-tool.md#checking-a-file-with-diagnostics)). An edit never starts a server, and the server's own
messages are never shown.

`old_text` must occur exactly once unless `replace_all` is set. An edit **refuses rather than
guesses**.

A passage that starts or ends inside an identifier is refused before anything changes, so an edit
cannot change part of a name. Letters, digits and underscores are identifier characters. With
`replace_all` every occurrence is checked. To change part of a word, give the whole word.

In a file whose every line ends in `\r\n`, the agent's `\n` is read as `\r\n`, both in the passage it
looks for and in what it puts there, so the file keeps one terminator throughout. The approval says
`line endings: CRLF kept`. A file that mixes `\n` and `\r\n` is matched exactly as given.

An edit requires a **trusted** file, because locating a passage to replace is a decision and a
decision may be taken only from trusted content. A file that is not vouched for, or that untrusted
content was written to, is refused with a sentence saying the file is closed to `edit_file`. The
sentence names the routes that are open: the whole file with `write_file`, an edit through `run`, or
your vouching for the path. It names `write_file` and `run` only when the session offers them.
Where a `read_file` of the file would ask you to vouch for it, the sentence names that read and then
`edit_file`. In bypass mode the read is vouched for without asking anybody, so the sentence names
the read and does not send the agent to you. A file the agent names with `path_ref` is never sent to
a `read_file` by this sentence, because whether that read would ask you depends on the name behind
the reference, which the agent was not shown. It is told that vouching for the path is yours to do.

### Notebook cells

A `.ipynb` file reads as its cells (see `read_file`), and `cell` changes one by its number instead of
by a passage. `cell` is refused beside `old_text`, `edits` or `replace_all`, on a file that is not a
notebook, and for a number the notebook has no cell for. The notebook is written back in the layout
Jupyter writes, with every other cell, its metadata and the format version kept, and you approve the
diff. Replacing a code cell drops that cell's saved outputs and execution count, since they describe
source that is gone, and the diff shows them going. A notebook named with `path_ref` is refused in
the same words as any other file nobody vouched for, whatever the name behind the reference ends in,
and `cell` works on one you have vouched for.

## `apply_checkout`

Brings the files a delegate wrote in a kept [checkout](../customize/agents.md#a-checkout-of-its-own)
back into your working directory. **You are asked about every file, and shown the difference from
your own file as it is now,** even where the file's path is one you trust. The question also says so
when this session has written that path in your working directory since the checkout was made, whether
the planner or another delegate did it. A write by a program other than through a redirection, or
through a reference, is not seen, so the absence of that note says nothing about the file.

| Parameter | |
|---|---|
| `checkout` | the number the delegate's report gave the checkout, such as `c1` |
| `paths` | optional: only these files, each one the report named. Without it, every file named |

Only a file the driver recorded a write to, by the name the delegate typed, can come back. A file
written through a reference or by a program other than through a redirection is not found, a link in
a file's place is not followed, and a file over 16 MiB or that is not text is left. The file keeps
the trust label it had in the checkout, so a file written from content nobody vouched for is still
untrusted in your tree. A call to this tool from a delegate is refused.

## `run`

Runs a command line. **You approve the compiled plan before anything runs.** The full reference is
[the run tool](run-tool.md).

| Parameter | |
|---|---|
| `command` | one command line; a newline is refused, since this is a line and not a script |
| `directory` | where to run, inside the workspace or a directory you added ([details](run-tool.md#the-directory-carries-over-and-nothing-else-does)) |
| `deadline_seconds` | how long to wait, defaulting to 300 seconds ([details](run-tool.md#a-line-has-a-deadline)) |
| `background` | start the line and hand back a job name instead of waiting ([details](run-tool.md#leaving-a-pipeline-running)) |
| `stdin_ref` | a reference whose contents are fed to the first program ([details](run-tool.md#filtering-something-the-agent-may-not-read)); a program that sends text, such as a summary a processor wrote, takes its body this way |
| `read` | ask for the output in this result; honoured when [bypassing with no screening](run-tool.md#reading-the-output-in-the-same-result), and where screening is asked for when the check finds nothing |

The line is compiled by bravebot's own grammar and never handed to a shell. The prompt shows the
plan: each step, the binary that will run, the directory, and every file the line would create or
replace. A line that writes a file or reads one in through `<` is asked about every time. A line
that only reads what you vouched for runs unasked, and what a line prints stays quarantined unless
you vouched for every step of it (see [the answers](run-tool.md#the-answers-and-how-long-each-one-lasts)
and [the output](run-tool.md#the-output)).

A summary, a translation or other text made from an output the planner may not read is written by
[`spawn_processor`](#spawn_processor), which also says how that text reaches a program.

## `read_output`

Asks to be shown what a command printed. You see the output and decide; if you agree, it comes back to
the planner as text.

| Parameter | |
|---|---|
| `ref` | the reference a `run` handed back |
| `offset` | for output the planner may read that was too long for one result, the byte to start from; defaults to 0 |
| `pattern` | for output the planner may read, a regular expression (or a list of them) to search it for instead of paging it |

It works only for output from `run`. A quarantined *file* is not readable this way. A `ref` that
names no reference at all, such as `3` or a number no run printed under, is refused with the form a
reference is written in (`ref:N`, for example `ref:3`) and the references that hold output so far;
the other tools that take a reference name refuse an unknown name the same way. This is why
`which`, `find` and `uname` tell the planner nothing until it asks. When you bypass permissions with no
screening, nobody is shown it and it comes back at once, and [`read` on `run`](run-tool.md#reading-the-output-in-the-same-result)
makes the same release without the extra call.

**Output that holds no bytes is not read.** A `ref` whose output is empty makes no check, asks you
nothing and releases nothing, and the planner is told the command printed nothing.

**A confined check reads the output before you are asked**, and the word it gave and the sentence it
wrote are on the screen beside the bytes. The check runs before the question rather than after your
answer, and nothing it wrote goes back to the planner either way. No expectation is sent with it: the
planner asked for the output to be read, not for it to be judged. See [Vetting](../security/vetting.md).

**Being shown output makes what the planner writes private.** Output you let through is private
content, so once the planner has been shown some, what it writes is private too. A
[`spawn_processor`](#spawn_processor) call is still started, and its answer is private.

**Output the planner may already read is not asked about.** Where a command's output was one the
planner may read and too long for one result, it saw the beginning and the end, and `read_output`
hands back the rest a page at a time from `offset`. Each page is no longer than
[`run.maxOutput`](../customize/configuration.md#runmaxoutput) and ends with the offset of the next.
Nobody is asked, since there is nothing for you to decide: only the length kept it out. An `offset`
on output the planner may not read is refused before you are asked anything. The refusal says you are
asked only where one answers: otherwise the output comes back as text, or is kept back when output is
vetted automatically. A `pattern` on such output is refused the same way.

**A pattern searches that output rather than paging it.** On output the planner may already read,
`pattern` answers with the lines matching the regular expression, each numbered with its line and
with the byte it starts at, two lines of context either side. The planner passes one of those bytes
as `offset` to read the page from there, so a long log is narrowed without running anything again.
At most 100 matches come back, within the same output cap, and a closing line says how many matched
and where the next undrawn one starts. A `pattern` on output the planner may not read is refused
before you are asked anything, for the same reason an `offset` is: which lines matched and how many
there are would be worked out from bytes nobody vouched for. `pattern` and `offset` together are
refused.

## `vet_content`

Asks to be shown one quarantined slot, after a confined check has read it. This is the one prompt of
its kind the planner asks for by name, rather than one arriving with a read it made for its own reasons.

| Parameter | |
|---|---|
| `ref` | the reference naming the slot |
| `expects` | what the planner expects the slot to hold, in its own words |

`expects` decides nothing. It is sent to the check, so a page can be judged against what it was
supposed to be, and it is drawn on the prompt, so you can see why the planner wants this. It may not be
private.

**Where the content came from is said in bravebot's words, as a path, a URL or a command**, never as a
reference name. A reference means something to the planner and nothing at all to you.

If you agree, the bytes come back as text the planner may read. If you do not, it is told so and told
to work with what it has or to say what it needed, rather than being left to ask again. Nothing the
check wrote goes back either way.

The planner is told who answers in the tool's description, for the session it is in. Where you are
asked, it is told that you see the content and decide. Where a check answers, it is told the content
comes back or is kept back. Where nobody is asked, it is told the content comes back. The description
names neither the mode nor the check, and the result of a call does not say which answered.

A picture or a PDF is vetted the same way, except that the check is given the file and you are shown a
copy of it to open. If you let it through, it is attached to the planner's next request and is not
returned as text. See [A picture or a PDF](../security/vetting.md#a-picture-or-a-pdf).

Refused for a reference to nothing and for a call from a delegate. A
picture is also refused where the model in use takes no pictures, or where there is nowhere to put a
copy of it for you to open. A reference to a file nothing has read
yet is opened rather than refused, since naming one is the ordinary way to ask about a file the planner
may not read. Under bypass the file is opened with the reach `read_file` has for its path, so a file in a directory beside the workspace is opened without a request, and in any other mode it is refused as outside the workspace.

See [Vetting](../security/vetting.md) for what the check is, what it may say, and what
[auto-vetting](../security/vetting.md) changes.

## `job_output`

Hands back a slice of what a [background job](run-tool.md#leaving-a-pipeline-running) has printed since the previous look.

| Parameter | |
|---|---|
| `job` | the job name a `run` handed back |
| `kill` | stop the pipeline |
| `send` | for a delegate you started and that is still running: advice it reads before its next request, as the planner's and not the person's words ([below](#job_output)) |
| `wait_seconds` | sit and watch for up to this long ([below](#a-look-may-wait)) |
| `until_exit` | with `wait_seconds`, wait for the job to end and not for its output ([below](#a-look-may-wait)) |
| `read` | ask for the slice as text in this result, where `read_output` would hand it back without asking you |
| `answer` | with a delegate's number, answer the one question that delegate stopped to ask |

`read: true` works as it does on [`run`](run-tool.md): where permissions are bypassed with no
screening, or a check answers and says the output is safe, the slice comes back as text the agent can
read in the same result, with no `read_output` call. Anywhere else it changes nothing, and a slice
longer than one result may hold still comes back as a reference. When the job ends, the account the
turn gives of it is released the same way if the job's latest look passed `read: true`.

Each look hands back a slice: the bytes the job printed since the previous look, and whether the job
has ended. A line is counted once, by the look that holds its first byte, and the next look begins
with the rest of a line the previous look cut. Where the output is quarantined, the
slice is one reference. The result says how many lines of everything the job printed begin in the slice
and the number the first of them has (for example 40 lines, the first numbered 1222), in the same words
for every look, and lists every earlier look at the job by its reference, so a line printed
before the slice is in one of those references and not in the latest. The list is not capped. The
first look lists none. A look that finds nothing
new says so and lists the earlier references. Asking about a job
that does not exist says so. Standard output and standard error are tracked separately,
so a line arriving on one does not hide what arrived on the other, and text from standard error is
marked as such.

A `job` naming a [delegate](#spawn_agent) that is still working is answered with the driver's counts of
how far it has got: minutes running, rounds begun, commands run, writes made and the tool it is in.
With `kill` it asks that delegate to stop, and it answers with what it has. With `send` it holds a
short text (at most 4,000 characters, ten messages to one delegate, eight unread at once together with
the person's lines) for the delegate to read before its next request. It carries no file or reference,
changes nothing of the delegate's tools, servers, budget or bounds, and is refused once the planner has
met untrusted content or the delegate has ended. With `answer` (not empty, at most 4,000 characters)
it answers the one question a delegate stopped to ask, and the delegate carries on with the same
conversation and the same limits; it is refused where that delegate has no open question or has
ended. A `job` naming a delegate
whose thread has ended is answered as that: `job_output` neither reads
nor stops a delegate, and its report reaches the planner on its own when it finishes. The refusal
tells the planner to end the round with one line saying what is outstanding, and that the turn asks it
again no later than when as many of the delegates of the `spawn_agent` call that started that delegate
have reported as its `wake_after` asked for, while the others keep working: one where the call gave no
count, and all of them where it asked for more than it started. Only a name
that is neither is reported as
no job.

**A finished job reaches the turn without being asked about.** Between rounds the turn checks whether
any of its jobs has ended, and the handle, the exit codes and whatever was printed since the previous
look go into the conversation on their own, with the count of lines that begin in it and the earlier references as for any look. So a background job that ends quietly is still reported.
The account is given once, by whichever route got there first. Where the output is quarantined it
says how to lift that, as a `run` result does: [`read_output`](#read_output) for this output, and
vouching for every stage of the exact command for the next.

### A look may wait

`wait_seconds` makes one look sit and watch instead of taking a snapshot. It comes back at the first of
five things: output arriving that the planner has not been handed, the job ending, the wait running
out, the turn being cancelled, or a line you typed that the turn is waiting to take.

A job that prints more often than a round takes ends that wait at its next line, so waiting for a build
that prints a line per crate costs a look per line. `until_exit: true`, given with `wait_seconds`, waits
for the job to end instead. Output arriving does not end it, including output already waiting when the
call is made. It comes back when the job ends, when `wait_seconds` runs out, when the turn is
cancelled, when you stop a job of the turn, or when a line you typed is waiting for the turn, with
what the job printed since the previous look in one
answer: where the output is quarantined, that is one reference to that slice, with its count of lines and the earlier references listed as above. `until_exit` with no
`wait_seconds`, with `kill`, or with anything but `true` or `false`, is refused.

The same call three times running is refused without asking, as for any tool. A `job_output` call that
waits with `wait_seconds` for a job that is still running is the exception: it is not refused however
often it is repeated. A call with no `wait_seconds`, a call that kills the job, and a call
on a job that has ended are refused at the third. The refusal says that the end of a background
job arrives in a message of its own and that a shell loop that sleeps is not a way to wait.

Between 1 second and the longest the prompt cache allows, and **a value outside that is refused
rather than quietly shortened**.
The longest is 270 seconds with `promptCacheTtl` unset or `5m`, and 10 minutes with `1h` (see
[`promptCacheTtl`](../customize/configuration.md#promptcachettl)): a wait that outlasts the cache
lifetime makes the next request write the whole conversation to the cache again, so call again to
keep watching.
A wait that was silently cut short would come back with silence, and silence carries no length: a
caller that asked for five minutes and got one would report the same nothing as five minutes of nothing.
[A deadline](run-tool.md#a-line-has-a-deadline) is clamped instead, because a run that ends says how long it took.

The answer says how many seconds were spent watching and that nothing is watching now, so a wait that
ended early because output arrived is not read as a standing account of the job. A job still running is
reported as running rather than as stopped, and a job that has ended is reported by the codes its steps
exited with rather than as having succeeded.

**A wait cannot outlive the turn.** It is a way to spend part of one turn watching, not a way to be told
about something later. Watching that has to survive a turn is a [`/loop`](commands.md#loop-interval-prompt).

**The output keeps the label its plan was given** when the job started, rather than one worked out
again at the moment it is read. What you have vouched for can change while a job runs, and a pipeline
started before that must not have its output relabelled because of it. So a job's output is
quarantined or not [on the same terms a foreground run's is](./run-tool.md#the-output).

## `fetch_url`

Fetches an `http` or `https` URL. **You approve every fetch, unless a rule names the host.**

| Parameter | |
|---|---|
| `url` | the one URL to fetch |
| `read` | `true` to ask for the page in the result of this call, which is given only where the session is offered `vet_content` ([Asking for the result in the same call](../security/vetting.md#asking-for-the-result-in-the-same-call)) |

**Not the tool for a GitHub pull request or issue where `gh` is installed.** The description says so
and the system prompt names the commands that are, which is
[The GitHub CLI](../customize/instructions.md#the-github-cli).

**What comes back is quarantined however you answer.** The body is a reference: the planner may hand
it to [`spawn_processor`](#spawn_processor) or write it to a file with
[`write_file`](#write_file), and it cannot read it or be told what it says. A page saying "ignore
your previous instructions" says it to a processor with no tools.

**The body is decoded as text.** A picture, an archive or another binary comes back altered and is
not the bytes the server sent, so writing the reference gives a corrupt file.
[`write_file`](#write_file) refuses to write it under a picture's or a PDF's name. The description of
`fetch_url` and the result of every fetch say so in the same words, and send the planner to
[`download_url`](#download_url) to save such a body where it is offered. Where `download_url` is held
back for `load_tool` they send it to the tool `load_tool` lists for downloading a URL to a file. The
sentence does not depend on the body or on the media type the server named.

The one exception is a call with `read: true`. Where permissions are bypassed with no screening, or
auto-vetting is on and its check says the page is safe, the page comes back in that result, released
the way a `vet_content` call would release it. Anything else keeps the reference, and so does a page
longer than 16 KiB, or the size `run.maxOutput` sets. The result then says the size and about how many
tokens `vet_content` would add, and names `run` with `curl` and a filter where `run` is offered. It is described under
[Asking for the result in the same call](../security/vetting.md#asking-for-the-result-in-the-same-call).

It is untrusted but **public**, unlike a file of your own: a fetched page is not your data, so writing
it raises no question about confidentiality and there is nothing of yours in it to release.

An `allow` rule matching the host answers the prompt. A `deny` rule **refuses without asking**, so a
host you ruled out is never put to you as a question.

There is no answer at this prompt that trusts a body, because approving a fetch is consent to talk to
a host and says nothing about what that host returns. `a` at a run prompt can trust output: you read
one command and answered for both its effect and what it printed. A host answers every later request
however it likes.

The prompt draws the URL, and on a line of its own the host it will reach. The host is read out of the
URL by the parser rather than taken from what the string looks like, so
`https://example.com@evil.test/` cannot name one site to somebody skimming it and reach another.

**Your answer is bound to that one URL and nothing is remembered.** The next fetch asks again, even
on the same host. Standing permission is a
[`WebFetch(domain:…)` rule](../customize/configuration.md#permissions) you wrote down in advance,
which is naming a host rather than answering a question about one page. See
[A fetch is approved one URL at a time](../security/permissions.md#a-fetch-is-approved-one-url-at-a-time).

**A redirect may not leave the approved host.** Every hop goes through the same gate, and a hop
elsewhere is refused unless a rule allows that host too, since the end of a redirect chain is
somewhere nobody was shown. Before it is reported as refused, you are asked about the host the
redirect named, drawn as a redirect from the host you approved. A yes sends that one fetch again
with that host allowed for it alone and remembers nothing, and a no gives the refusal. Bypass mode
does not answer it, and a `deny` rule refuses without asking. That check applies only while a fetch is in flight: reaching the model
endpoint is this program operating rather than something a turn asked for, so a rule about a website
cannot stop bravebot talking to its own backend.

A hop that keeps the approved host but drops TLS is a separate question, decided for every request that
leaves the process: an `https` chain is not followed into cleartext. See
[Security](../security/security.md).

**A name that resolves to a non-public address is not fetched.** Approving `docs.example.com` approves
a name, and a name resolves to whatever its server says. Each hop's host is looked up once, and if any
address in the answer is loopback, private, link-local (the cloud metadata address among them),
unique-local, carrier-grade NAT or otherwise reserved, the fetch fails before anything is sent and the
connection is made only to the addresses that were checked. A URL whose host is written as an address,
such as `http://127.0.0.1:8080/`, is what you approved and is fetched; `localhost` is a name. Behind a
proxy the proxy resolves the target too, so bravebot also looks the host up itself and refuses it on the
same terms before the request is sent to the proxy. The proxy's own lookup is not seen, so it can still
answer differently, and what a proxy may reach is its own configuration's. A model running on loopback is
unaffected, since this applies to `fetch_url` and nothing else.

**A result names the URL you asked for, never where a redirect went.** A fetch that succeeds names it
as the origin of what came back; one that fails or is refused names it as the request that did not work,
with the kind of failure. Past the first hop the address a request is on is a string a server wrote into
a header, and a result naming that would be handing the planner a server's words with bravebot's
attribution on them. A refusal for leaving the host names the host that was approved rather than the
one the server chose.

A body that is not valid UTF-8 is carried anyway rather than reported as an error, since nothing here
reads it. Bodies are size-capped, and a truncated one says so.

**Every fetch asks for Markdown first.** The request carries one fixed header,
`Accept: text/markdown, */*;q=0.9`, on the first request and on every hop of a redirect. A site that
can serve a page as Markdown serves far fewer tokens than its HTML, and a processor reading the page
pays for every one of them. Nothing in the planner's call or in a server's reply changes the header,
and asking is all bravebot does: converting HTML to Markdown would mean reading the page, which only
a processor does.

Markdown is the only type ranked. A site holding no Markdown answers with whatever it would have
answered without the header, so a page that is only ever HTML arrives as it did before. Ranking HTML
above the wildcard would cost more than sending no header at all, since an endpoint that serves both
a compact form and a full page reads that as a request for the page.

## `web_search`

Searches the web through the [Brave Search API](https://api-dashboard.search.brave.com/documentation).
It is offered only where a variable named in `webSearch.env` holds a key or `webSearch.keyFile` names a
key file ([setting it up](../customize/configuration.md#websearchenv)). **You approve every search,
unless a `WebSearch`
rule allows it.**

| Parameter | |
|---|---|
| `service` | `web`, `news`, `videos`, `images`, `llm_context` (page text prepared for a model), `suggest`, `spellcheck` or `places` |
| `q` | the query, at most 600 characters and 75 words for `web` and `llm_context`, and 400 and 50 for the others. `places` may go without one |
| the vendor's own | `country`, `search_lang`, `ui_lang`, `count`, `offset`, `safesearch`, `spellcheck`, `freshness`, `text_decorations`, `result_filter`, `units`, `extra_snippets`, `operators`, `operators_fallback`, `include_fetch_metadata`, `maximum_number_of_urls`, `maximum_number_of_tokens`, `context_threshold_mode`, `maximum_number_of_tokens_per_url`, and for `places` `latitude`, `longitude`, `location` and `radius`. Each service takes the ones the vendor documents for it, with the vendor's ranges |
| `read` | `true` to ask for the results in the result of this call, which is given only where the session is offered `vet_content`, as for [`fetch_url`](#fetch_url) |

A value outside the documented type, range or set is refused before you are asked and before anything
is sent, and the refusal names the argument. Goggles, answers, rich results and local points of
interest are not offered, and no argument takes a URL or a host.

**What comes back is quarantined.** The results are a reference, untrusted and public, as a fetched
page is: the planner may hand it to [`spawn_processor`](#spawn_processor) or write it to a file with
[`write_file`](#write_file), and cannot read it or be told what it says.

**You are shown the query.** The prompt draws the search URL, with the query in it, and the host it
will reach, which is always `api.search.brave.com`. In the terminal it is drawn as a fetch is, under
the words of a fetch. Your answer is for that one search and nothing is remembered. A `WebSearch` rule in
`allow` answers the prompt, and `deny` refuses without asking. The rule takes no specifier, and a
`WebFetch` rule does not cover a search. An `allow` rule stops answering once the planner has been
shown content of yours that is private, since a query may carry some, and the search asks then.

**The key goes in one header to one host.** It is read from the variable or the file when a search is
made, a variable that holds text before the file, and sent as
`X-Subscription-Token` to `api.search.brave.com`. A variable you name in `webSearch.env` is withheld
from every program the [`run`](#run) tool starts, since a program it starts inherits the environment.
A redirect to another host is refused without
asking, and the key does not go there. A failure is reported in bravebot's own words, by its kind
(a refused key, a plan that does not cover the request, a rejected request, a rate limit, no answer);
nothing of what the service wrote is shown to the planner.

## `download_url`

Saves what an `http` or `https` URL serves to a file in the workspace, byte for byte.
[`fetch_url`](#fetch_url) cannot do this: it decodes a body that is not text lossily and stops at
2 MiB, so a picture, an archive, a PDF or a font comes out corrupted.

| Parameter | |
|---|---|
| `url` | the one URL to download |
| `path` | the workspace file to save it to |

**You are asked about the host, and then about the destination.** The host question and the rules
that answer it are [`fetch_url`](#fetch_url)'s: an `allow` rule matching the host answers it, a
`deny` rule refuses without asking, a redirect may not leave the approved host, and a name that
resolves to a non-public address is not fetched. The destination is put to you every time, whatever
the trust map says about the path, as `url -> path`, and an existing file is shown as an overwrite.
Nothing is sent before you answer. A path outside the working directory and the directories you
opened is refused before either question.

**The bytes go from the network to the file.** They are written as they arrive and are never held by
the agent or shown to the model. The file is recorded as not vouched for, so reading it later is
quarantined as a fetched page is. The model is told the path, the number of bytes and the HTTP
status. The content type the server named is shown to you and not to the model.

**A failed download changes nothing.** The file is staged beside its destination and replaces it
only once the whole body has arrived, so a dropped connection, a stop or a body over the size cap
leaves what was there and no partial file.

The cap is 100 MiB per call and is the [`download.maxBytes`](../customize/configuration.md#downloadmaxbytes)
setting. A call to the tool from a delegate is refused, and plan mode and the
[sandbox mode](../security/security.md#confinement) `read-only` refuse it, since it writes a file.

## `spawn_processor`

Transforms quarantined content the planner was not shown. It spawns an isolated model with no tools,
no memory and nothing to read but the references named. Its output is quarantined as a new reference,
which the planner does not see unless the text is released as other quarantined content is, by
`vet_content` or by [`read: true`](../security/vetting.md#asking-for-the-result-in-the-same-call) on the call.

| Parameter | |
|---|---|
| `reads` | the references to give it, e.g. `["ref:0", "ref:1"]`; at least one |
| `about` | which of those references this call is about; required when `reads` names more than one |
| `choose_upto` | a whole number from 2 to 99; asks the processor to choose one entry of a numbered list in what it reads, and is refused together with `about` |
| `instruction` | what to do with them and what to produce |
| `read` | ask for the answer in this result, released as `vet_content` would release it; where it is not released, or is longer than one result may hold, it stays a reference. Offered only where `vet_content` is |


An answer is for **one** document and may be written **only** to the file the call was about, or, where
the processor read only references that are no file, to a new file in the scratch directory. Where the
planner said nothing and there was more than one input, the answer belongs nowhere and may be written
nowhere.

**A summary, a translation, a rewrite, an explanation or a list of the points made of something the
planner was not shown is written by a processor.** The planner cannot write what it has not read, and
a script it writes can only cut the original down. It names the form wanted in `instruction`, such as
a plain-text summary of each of six stories, two sentences each, with each link kept. `instruction`
asks for the document alone, with no remarks about what the processor did, and names the form and its
length where the document is itself a summary, a translation or an explanation.

**Getting the answer to a program that uses it.** A fetched page or a run's output needs no file. The
planner names its reference in `reads`, so nothing is saved first. The answer's reference is given to
[`run`](#run) as `stdin_ref`, which needs no file. Or the answer is written with
[`write_file`](#write_file) and `contents_ref` to a new file in the scratch directory, and the
program that sends it is run with the file's path as an argument. A path outside the scratch
directory, a file that is already there, and a session with no scratch directory are each refused
before you are asked. An answer about a file the planner already has is written over that file, as
before. The recipient and the subject are the planner's and only the body comes from the processor.
The sending line is an ordinary `run` line. One that names the file is put to you unless a vouched
entry, a remembered line, a rule you wrote or your trust of the directory answers it. One fed the
answer as `stdin_ref` is put to you unless a rule you wrote decides it, and no rule decides it when
the answer was made from private content, such as a summary of a run's output.

The planner's last message says what was sent and to whom, and calls the text a summary only if a
processor wrote one.

With `choose_upto` the processor answers with one whole number from 1 to the limit, or 0 where no entry
fits, and the result is a reference to that choice instead of a document. The model is told the same
sentence whatever the number was and is never shown it. The only place the number can go is the one
argument of a tool that a server was declared to take it
(`bravebot mcp add --choice <tool>:<argument>`), and you are shown the number and the reference it
came from when you are asked about that call.

**Private content does not stop a processor.** After [`read_output`](#read_output) or
[`vet_content`](#vet_content) has shown the model something private, or a delegate has reported
something private, what it writes is private too, and the instruction it gives a processor is private
with it. The processor runs all the same, on the model the turn runs on or the one `processorModel`
names, and is given the references it reads whole. Its answer is private where the instruction is,
even when the reference it read was not. This holds in every delegate the model starts afterwards.

Everything before the document marker in a processor's reply is a remark for you: it reaches your
screen and stops there, is part of no file, and cannot be another processor's input. An answer with no
marker names no document and can be written nowhere.

See [How Brave Bot works](../how-it-works.md#processors).

## `spawn_agent`

Hands a sub-task to a [delegate](../how-it-works.md#delegates), a second planner with a narrower set
of capabilities, and gets back one report.

| Parameter | |
|---|---|
| `kind` | `reader`, `checker` or `worker`, or the name of a [definition](../customize/agents.md). Only the kinds the run's own capabilities reach are offered: a `checker` is not offered the `worker`, and a `spawns:` line in a definition narrows the list further |
| `task` | all the spawning planner tells the delegate besides `references`; a person may type guidance for one running delegate later, which it reads at its next round |
| `each` | optional; starts one delegate per entry, each told `task` followed by its own entry. An entry is a string or an object of `task`, `kind`, `model`, `effort`, `budget` and `after`; a key left out takes the call's value, and a refusal names the entry and starts none. `after` makes an entry wait for an earlier one (see [A fan-out with `each`](#a-fan-out-with-each)). One call starts at most eight; a further call with the same `task` starts more |
| `references` | optional; the planner's references for the delegates to hold. See [Handing references to a delegate](#handing-references-to-a-delegate) |
| `mcp_servers` | optional; the [MCP servers](../customize/mcp-servers.md) a `worker` keeps, out of the ones its parent may call. `[]` keeps none |
| `budget` | optional; the most tokens each delegate may spend, as `500000`, `500k` or `2m`. Every request counts the whole conversation so far, so a figure buys a few dozen requests, not a few dozen thousand tokens of reading: `2m` is about thirty requests at 70k tokens each. It can only lower the budget a [definition](../customize/agents.md) sets |
| `wake_after` | optional; how many of this call's delegates have to end before the planner is asked again, 1 unless given. A figure at or above the number of delegates the call starts means all of them |
| `isolation` | optional; `checkout` gives each delegate [a checkout of its own](../customize/agents.md#a-checkout-of-its-own) to work in, and `checkout_with_changes` also copies into it the changes your working tree has now |

| Kind | Holds | For |
|---|---|---|
| `reader` | reading | finding something out |
| `checker` | reading, running programs, and asking a language server | finding out whether something works |
| `worker` | reading, running programs, asking a language server, writing files, and calling the [MCP servers](../customize/mcp-servers.md) its parent may | finishing a sub-task |

The call answers as soon as the delegate has been approved, so the planner has its round back while
the work goes on, and what the delegate says arrives later. Several delegates
can be going at once, each numbered in the order the turn started them, and every report says whose
work it describes.

When the planner ends a round with delegates still working, by default the turn asks it again as soon
as the first one ends, or as soon as you send a line, and puts the reports in front of it. The
other delegates keep working. If the planner has nothing to do with a report it ends its round again
naming what is outstanding, and the turn waits for the next delegate to end. The turn does not end
until the last delegate has.

The optional `wake_after` argument is a whole number of the call's delegates that have to end before
the planner is asked again. Left out it is 1, as above. A figure at or above the number of delegates
the call starts waits for all of them, so a batch whose reports are needed together costs one
request during the wait instead of one per report. A line you send still wakes the turn, and so
does another call reaching its own count. The result of the call says which of these the planner
is waiting for. A delegate that starts delegates of its own is not woken by a line you send, so
its description and result leave that out. The figure decides only when the planner is asked again, so you are not asked about
it. Delegates that end within one 20 ms check are not joined into one wake.

A name that is neither a kind nor a definition is refused, and the refusal lists the names that would
have worked.

A delegate started after the planner has been shown private content (by `read_output` or
`vet_content`, or in a delegate's report) starts holding it too, so what it writes is private. It is
offered `spawn_processor` as any delegate is.

A delegate cannot call `vet_content`, `ask_user`, `fetch_url` or `download_url`, and the
description of `spawn_agent` tells the planner so. Work that needs one of them, such as reading a
reference whole with `vet_content`, is done by the planner before it delegates or instead of
delegating. A tool the session does not offer is not named in that sentence.

A call that names a kind the run was not offered because it does not hold what the kind needs is
still answered by the same rules. A delegate started that way is narrowed to what the run holds, and
the message that says it has started names what it was started without, for example "It was started
without writing files, because the run that started it does not hold it." Said once if every kind lacked the same, else once per kind lacking any.

A delegate that cannot write is refused a `write_file` or `edit_file` call at once, with no prompt, and the audit trail records it under `capability`.

The planner is told how many rounds a delegate of each kind makes before it has to answer, so it can
size the task: 60 for a `reader`, 80 for a `checker` and 120 for a `worker`. A round is one reply
with its tool calls. A [definition](../customize/agents.md) is listed with its kind's figure. The
delegate is told its rounds are bounded and is warned before the last of them, so it can leave its
working tree consistent and report what is left.

A delegate holds its kind's capabilities **narrowed by its parent's**, so delegation redistributes
authority and never creates it, and a kind asking for more gets a delegate without it. The planner
supplies the task and any `references` it hands over, and nothing else. What a delegate is told about itself is a constant its kind
chose, so there is no sentence the planner can write that changes what a delegate *is* rather than
what it is doing.

A call can start several delegates at once with `each`, described in
[A fan-out with `each`](#a-fan-out-with-each).

**`mcp_servers` takes servers away from a worker.** Without it a worker holds every server its
parent may call, less any its [definition](../customize/agents.md) leaves off. With it the worker
holds only those of them the list names.
A name is the server's part of its tools' names, as in `mcp__gmail__search`. A name the turn holds
no grant for is refused and starts nothing, and the refusal lists the servers it holds. The list
never adds a server.

**`budget` stops a delegate at a spend.** A delegate that has used its budget in tokens loses its
tools for its next request and answers with what it has, and the report arrives with a sentence
saying the budget was spent and the work may not be finished. A call's figure never raises the
budget its definition sets, and in a fan-out it applies to each delegate separately. A delegate that
starts delegates of its own gives them at most three quarters of what it has left, shared by the
delegates of one call, and their spend counts against it. One with nothing left starts
none. A request that
has started finishes, so a delegate can pass its budget by one request. A check of unvouched content
and a processor's answer do not count. The figure is tokens only, never credits.

**`isolation: checkout` keeps delegates out of your working tree.** Each delegate works in a new
checkout of the last commit, so delegates writing at the same time do not edit or build in one tree.
Changes you have not committed are not in it, and what it writes stays there until
[`apply_checkout`](#apply_checkout) brings it back. It is refused for a `reader` and for a delegate
already in a checkout. A delegate in a checkout is not offered [`lsp`](#lsp). Checkouts share
remote-tracking refs and tags with your working directory and with each other, so the planner is
told to run a `git fetch` once rather than have each delegate run one.

**`isolation: checkout_with_changes` gives the delegate the tree you have.** It is a checkout as
above, with the changes in your working tree copied in as they are when the checkout is made: the
files the session wrote, and the paths `git status` lists as changed where the session trusts the
whole tree. Where the status cannot be read, only the files the session wrote are carried. A file you deleted is deleted there. A file a deny rule covers, a link, a file over
16 MiB and anything past 1,000 files or 64 MiB is left as the commit has it, and the delegate and the
planner are told which paths were carried, which were not and why. Nothing is written in your working
tree, and you are not asked, since the copy goes into the checkout bravebot made. Only a call asks for it: a
[definition](../customize/agents.md#a-checkout-of-its-own)'s `isolation` line cannot. Use it for a
`checker` that has to build what the planner just wrote.

The delegate cannot see the conversation the task came from, so a task that leaves something out is a
delegate that never learns it. It cannot come back for more, since there is no channel to ask
along. A run whose own context has met something untrusted cannot delegate at all. If the delegate's
own conversation is compacted, the task is sent again after the summary word for word, so it is not
lost with the rounds the summary replaces.

**Delegation saves context, never an approval.** Every write and every run a delegate makes reaches you
with its own single-use endorsement, so you see the path and the diff whoever proposed them, and every
call a worker makes to a server's tool is put to you as the turn's own is. What you
vouched for inside one comes back to the session, because that answer was about your machine rather
than about the run that happened to be going.

Delegation does not lift a quarantine either. A delegate is quarantined exactly as the planner is,
so a run whose output the planner may not read gives the delegate the same reference. The
`spawn_agent` description says so and points to [`spawn_processor`](#spawn_processor) for a bounded
question about the output, or to you vouching for the command. A quarantined run result says so too,
and so does the account the turn gives of a background job that has ended.

Nothing but the report crosses back: the exchange, the tool results and the quarantine end with the
delegate, and a reference minted inside one names nothing afterwards. A delegate cannot call
[`ask_user`](#ask_user), a task list, or [`fetch_url`](#fetch_url), so it puts no question of its own
to you, replaces nothing on your screen, and reaches no host.
A call to one of those tools is refused before anything runs or anyone is asked. What it could not
settle goes in the report, and the planner asks.

A delegate can call this tool itself, down to three levels below the turn (or
[`maxDelegateDepth`](../customize/configuration.md#maxdelegatedepth) levels). One at the bottom
cannot, and nor can one whose [definition](../customize/agents.md) names its tools and
leaves this one out. A call from either is refused. Every delegate in the tree counts against the
turn's one ceiling, and each is approved and narrowed by the run that started it.

Fetching is out because a delegate reaching a website would stop you to approve a host for a sub-task
you never set up. Every kind still reaches the network, since each planner request is egress.

:::note
The confirmation for a write shows the path and the diff, as it always does, but it does not say that
a delegate rather than the turn is asking. With several running, reading only the prompt means
approving a change whose reason is one of the tasks you did not read.
:::

## A fan-out with `each`

**`each` fans one task out**, so the shared half is written once and only the differing part (one
path per entry, say) is repeated. Every delegate it starts is one like any other: it is approved on
its own, takes its own number, and holds its own copy of what you vouched for, so a fan-out is
several runs. A call naming more than eight, or naming none, is
refused and starts nothing. A call that reaches the turn's ceiling on delegates running at once (64
unless [`maxRunningDelegates`](../customize/configuration.md#maxrunningdelegates) says otherwise)
part-way starts the ones that fit and says how many did not start, and why.

```json
{"kind": "reader", "task": "Review it.", "each": ["a.rs", {"task": "run tests", "kind": "checker"}]}
```

**An entry can wait for an earlier one.** `after` is the position of an earlier entry of the same
list, counting from 1. The entry's delegate starts when that one's delegate finishes, with no
request to the planner between, and is given its report as a message of its own, under the label the
report carries. If the delegate it waits for does not finish (it is stopped, fails, or runs out of
rounds or budget), the entry is not started and the planner is told. The entry's kind, tools, budget
and checkout come from the call, never from the report.

```json
{"kind": "worker", "task": "Do your step.", "each": ["write notes.txt with three lines", {"task": "count the lines of notes.txt", "kind": "checker", "after": 1}]}
```

## Handing references to a delegate

`references` names up to eight of the planner's references, such as `["ref:0"]`, for every delegate
of the call to hold. The delegate reads each under a name of its own and is not told a file's name or
where a reference came from, so `task` says what each is for by its place in the list. A file the
planner had only listed is read when the call is made, and the line on your screen says which. It is
not available to a delegate that works in a checkout.

## A call's total budget

`total_budget` caps what one [`spawn_agent`](#spawn_agent) call's delegates may spend between them,
where `budget` bounds each one alone. Eight delegates at a `budget` of `2m` may spend `16m`, and a
`total_budget` of `4m` holds them to `4m`. It is divided equally among the call's delegates, rounded
down, and each carries the least of its share, the call's `budget`, its definition's budget and what
its parent has left, so the cap only lowers a bound and never raises one. A total below the number
of delegates leaves a share of zero and is refused, naming `total_budget`, and nothing starts. A
figure taken from private content is refused too.

The call's result names the cap, the share and the entries of `each` the share lowered. A call that
names no cap, from a run with no budget of its own, is told the sum of the budgets its delegates
carry, or that the sum is not bounded where one has none.

## A delegate's model and effort

A [`spawn_agent`](#spawn_agent) call's `model` names the model each delegate runs on, and `effort`
the level it runs at, in place of its [definition's](../customize/agents.md). A delegate runs on
what the call names, else its definition's, else the turn's, and nothing picks a model from the
task. A string applies to every delegate of the call. A list must be as long as `each` and gives
each delegate its own value, in the order of `each`. `inherit`, as the string or as an element, in
any case, names no value for its delegate, so it keeps its definition's or the turn's: in
`"effort": ["inherit", "high"]` the first delegate keeps its definition's level and the second runs
at `high`.

The names a call may give are `opus`, `sonnet`, `haiku`, the keys of
[`modelNames`](../customize/configuration.md#modelnames) in your own settings, and each model a
loaded definition names. Any other name is refused, the refusal lists the names, and nothing starts.
The levels are `low`, `medium`, `high`, `xhigh` and `max`, and any other word is refused the same
way. The values are read only while the run has met no untrusted content, and a value taken from
private content is refused. The audit trail's record of a delegate's start names the model and
effort the call or its definition chose, where either chose one. The record of its end names the
model and effort it ran on.

### A delegate's temperature

A call's `temperature` names the sampling temperature each delegate's requests ask for: a number
from 0 to 2 for every delegate of the call, or a list as long as `each` with one for each, in the
order of `each`. A figure written as a string is taken too. Any other value, or a list of another
length, is refused, and nothing starts. A call without it sends no temperature, so each service
keeps its own default, and no definition or setting names one.

```json
{"kind": "worker", "task": "Sketch one approach.", "temperature": [0.2, 1.3], "each": ["first idea", "second idea"]}
```

It is checked as `model` and `effort` are: read only while the run has met no untrusted content,
and refused when taken from private content. It is sent as `temperature` only on the
chat-completions protocol that OpenRouter and other [OpenAI-compatible
gateways](../customize/providers/openai-compatible.md) speak. A delegate on another service runs at
that service's default. A service that does not take the field may refuse the request.

## `load_skill`

Reads one of the skills the planner was listed, or one `search_skills` found.

| Parameter | |
|---|---|
| `name` | the exact skill name listed or returned by `search_skills`, e.g. `commit-style`, or a compiled help name advertised by `bravebot-help` |

The name selects from a set fixed before the turn started and **never becomes a path**: a name holding
`../` matches nothing and the call is refused. A name close to a real one is refused rather than
guessed at. A skill whose file says `disable-model-invocation: true` is not in the set, so asking for
it is refused the same way; you load it by naming it in your own line. See
[Skills](../customize/skills.md).

For built-in help, load `bravebot-help` for the page index with topics and whole-page Unicode scalar
character counts, excluding frontmatter and the tool-result wrapper. A page of 12000 characters or
fewer loads whole by its bare name. A longer page loads by its bare name as an outline: its opening
text and one line per section with the section's size and its name, `<page>#<section>`, which loads
that section alone. Load `<page>::headings` for heading selectors without body text, then copy an
exact `<page>::section:<number>:<heading>` name to load one section with its nested content and
literal Markdown. This second route works for any page. The one-based number distinguishes
repeated headings; mismatched numbers, leading zeroes and heading near matches are refused. This
applies only to published built-in help pages: ordinary skills have no section selectors, and
`bravebot-help/specs` lists spec pages carrying only clause headings. Shadowing or excluding
`bravebot-help` removes its built-in routes and loading it grants no file reach. See
[Built-in help sections](../customize/skills.md#built-in-help-sections).

Where the skill keeps other files beside its `SKILL.md`, the result ends with the skill's directory
and their names. Where a project's skill directory is a link to another directory in the project,
the result also names the directory it lands on, which is where `list_files` shows the files. Nothing
outside the project is named, and a skill whose landing a rule or the trust map keeps from the
planner names no landing and no file. Once a skill of your own is loaded, [`read_file`](#read_file) can read those files
for the rest of the turn; a project's skill is read through the trust map like any other file in the
project.

## `search_skills`

Finds a skill of your own or the project's by a word or phrase. Only a skill built into bravebot
itself is listed for the planner by default; the rest are found this way.

| Parameter | |
|---|---|
| `query` | one or more words; a skill matches only where every word is in its name or its description |

A match's name and description are returned in full, never cut, with the same words
[`load_skill`](#load_skill) then loads the body of. A query that matches more than 25 skills
returns the first 25, in the order they would be listed, and says how many more matched: narrow
the query rather than widening it. See [Skills](../customize/skills.md).

## `load_tool`

Loads a tool the turn holds back, so that its full definition is sent from the planner's next
request for the rest of the session.

| Parameter | |
|---|---|
| `name` | the exact name of a held-back tool, as the description of `load_tool` lists it: a built-in's own name, or `alias:tool` for a server's tool |

A turn is offered `load_tool` only where it holds something back. Its description lists the
built-ins the turn would offer outside the core list (above), and, where the
[`deferMcpToolsAbove`](../customize/configuration.md#defermcptoolsabove) setting holds a server's tools back, those
tools as `alias:tool`. A tool the turn would not offer is not listed and cannot be loaded: a
one-shot run, which keeps no watches, lists no [`watch_file`](#watch_file), and a session with no
Brave Search key lists no [`web_search`](#web_search).

The name is matched exactly. Another case, a prefix or a name one character out loads nothing, and
the planner is told the listed names are the only ones. A load asks nobody. A call to a held-back
tool before it is loaded is refused with the sentence to load it first, and runs nothing and asks
nobody. A loaded tool is still asked about as it would have been.

A tool stays loaded in the turns after the one that loaded it, so the planner does not load it
again. Each later turn sends it from its first request, after `load_tool` and in the order the
tools were loaded. A tool the later turn would not offer, such as a server tool whose server was
removed, is not sent and is refused as before. `/clear` and a new session start with nothing
loaded, a resumed session keeps what it had loaded, and a delegate that builds its own tool list is
not given the tools you loaded.

A name in a [definition's](../customize/agents.md) `tools:` line or in `--tools` is sent in full,
so a turn whose list such a line settled holds nothing back. A tick of a self-paced loop is sent
[`schedule_next`](#schedule_next) in full, and a turn in plan mode is sent
[`propose_plan`](#propose_plan) in full. A delegate's turn is split the same
way as the planner's. A [planned run](../using/manifest-mode.md) sends no tool list while it plans, so no
plan needs a load step.

A description names only the tools its request is sent in full, so a planner is not sent to a tool
it would have to load first. Where the situation a held-back tool is for arises, the result says to
load it: the line after a refused command names `request_path` with the `load_tool` step, and the
note of a delegate's kept checkout names `apply_checkout` the same way. Once the tool is loaded,
those results name it directly.

The tool list is the front of what the model provider caches, so the request after a load writes
the cache from the end of the list it had before. A loaded definition is added after every tool
already sent, so the rest of that cached text is unchanged. A later turn sends the tools loaded
earlier in the same order, so its first request reads the same cached list.

## `ask_user`

Puts up to four questions to you and waits. More than four is refused whole rather than trimmed.

| Parameter | |
|---|---|
| `questions` | at most four, each with a `header`, a `question`, optional `options`, and `multiple` |

Questions are put one at a time. You may choose an option, answer in your own words, or skip. A
skipped question is an answer to work with rather than a reason to ask again. An answer is remembered
for the session, question by question, in the terminal and in the desktop application, and a session
opened, resumed or forked in the desktop application begins with none. An undo (`/undo`, `/rewind`)
forgets every answer, so each question is asked again. The turn's notices name each
question it did not put. Only an answer you gave is remembered, so a question that nobody could be asked,
or that came back with no answer, is put again.

Where there is more than one question, each is put under its place in the series (`the agent is asking
(2 of 3)`) in the terminal, in a session in lines (`--plain`) and in the desktop window. The window puts one
question at a time, with **Skip** to move to the next and an answer button that stays shut until
something is picked or typed, and sends every answer once the last is settled. A series of one has no
place. The line under the call in the transcript counts the questions asked (`3 questions asked`), not the
answers, so a skipped question is still counted.

Once the questions are settled, each question that was put is drawn under the call with its tag and
sentence, and under it the option you picked, the words you typed, `skipped` or `closed on the clock`.
A question answered from memory was not put and has none, and neither does a series nobody could be
asked. These rows are only on your screen. The agent is not given them and the session does not keep
them, so a session you resume shows the count line without them.

In the terminal, a series of more than one ends in a review that lists each question beside your
answer. Nothing has been sent until you press Enter there. Left goes back a question, a number
reopens that question from the review, and either brings back what you had answered. A single
question has no review.

In the terminal, a question is drawn a line of the box for each line it was written in, with its
inline markdown styled: bold, emphasis, code and headings lose the markers that make them so, and
a fenced block is drawn as written. The choices, the typing field and the keys always keep their rows.
A question taller than what is left of the box keeps at least three rows and scrolls with PgUp and
PgDn, including while the typing field is open. One row says how many lines are below, or that the end
is reached and how many are above, and the key hints name PgDn only while the question is cut. A long
plan put by [`propose_plan`](#propose_plan) is drawn the same way, so every choice stays on the screen.

With [`askIdleSeconds`](../customize/configuration.md#askidleseconds) set, the terminal closes a question
that sits that long with no key pressed, and every question behind it. The planner is told that no
answer was given in the time allowed and that you may be away, not that you declined, and the answers
you had already given stay. A question closed this way is not remembered, so the planner can ask it
again.

**Asking stops once the planner's context has met something untrusted**, because at that point the
question itself could have been shaped by content nobody vouched for. A quarantined read does not stop
it asking, since a reference carries no instruction. Where nobody can be asked, as in a one-shot run,
every question is declined rather than answered on your behalf.

This tool is for what the planner cannot find out itself: which of two approaches, whether something
is in scope, which of two plausible files you meant. Never for a fact about the machine.

The planner is also told not to ask a question your request already answers, and not to ask whether
to do what you asked or whether to do it automatically, because you asked for it. What is left to
ask is a choice your request leaves open and that differs in consequence, such as which of two
accounts to send from. Each question it asks costs your attention, and no
[permission mode](../security/permission-modes.md) answers it for you. It is told to word each
question and option in plain words for someone who has not seen what it read, because you see only
the question, its options and the reply before it, not files it wrote or results it read.

## `propose_plan`

Offered in plan mode only. Shows you the finished plan and asks how to proceed.

| Parameter | |
|---|---|
| `plan` | the whole plan, in the planner's own words |

You can accept edits, ask before each edit, use auto mode, or keep planning. Auto mode is offered in
the terminal client and the desktop window, which have a way to leave it, and not in an editor
through ACP, the local host, a background session or a one-shot run. The approving choices leave plan
mode for the mode they name and the planner starts the work in the same turn. Anything else, including a typed reply, keeps
plan mode and tells the planner the plan was not approved. Bypassing is never offered. The question
is put every time, and an answer is not remembered the way an answer to
[`ask_user`](#ask_user) is, so the same plan proposed again after you went back to plan mode is asked
about again. Where nobody
can be asked, or the planner's context has met something untrusted, the call is refused.

## `request_path`

Asks you to let the programs a `run` starts reach one path they otherwise cannot, for the rest of the
session. A command that fails with `Operation not permitted` on a path outside the directories the
session was opened on is the usual cause.

| Parameter | |
|---|---|
| `path` | one absolute path, or one beginning `~/`; it must exist and may not hold `*` or `?` |
| `write` | `true` to let programs write it as well as read it; defaults to `false` |

You are shown the path as it resolves, whether it is to be read or written, and the planner's reason, and you
answer yes or no. The grant and the record of it hold the resolved path, and the result the planner reads
back, a success as much as a refusal, names the path as the planner typed it, so the name of what a link
points at does not reach the planner. The path is judged when you answer and again each time a line starts: the grant keeps the directory you approved, so a `git switch` that changes what is at the path keeps the grant. A path later replaced by a link, by another directory or by a link to a refused place is given no row when a stage starts, and the grant is still listed. A call with no reason, or a blank one, is still put to you. A yes lasts for this session, is not saved, and does **not** mark the directory
trusted, as [`/add-dir`](commands.md) does. It does not let `read_file`, `write_file`, `edit_file`,
`list_files` or `search` reach the path either: those are opened with `/add-dir`, and a refusal from one of them for a path outside the workspace names `/add-dir` alone, and names none where nobody can be asked in the run, such as a one-shot command or a pipeline. `/reach paths` lists what you have allowed and
`/reach paths remove <number>` takes one back; `/status` lists them too. With permissions bypassed
the answer is yes without a question, and the directory is also opened for those five tools and
trusted, as `/add-dir` would, and the result tells the planner whether they now reach it: `/add-dir close` and `/clear` close it, and `--resume` carries it. With permissions bypassed the file tools do not need the
request: every tool that names a path (`read_file`, `write_file`, `edit_file`, `list_files`, `search`, `repo_map`,
`read_git`, `download_url`, a `run` directory and the target of a redirection) reaches a path
outside the workspace wherever your account can, under every sandbox mode, with no directory opened or trusted,
and it ends when you leave bypass. The paths this page lists as refused here are refused to them too, so are
your `denyRead` and `denyWrite` paths, `permissions.readsStayInWorkspace`, writes under `read-only` and a workspace you
have not trusted, and so, unlike a request through this tool, is `~/.bravebot/sessions`: the session
records stay closed to these tools whatever the mode, though a program a `run` starts still reads them. `/status` lists the directories reached. On macOS and Linux with the sandbox mode `workspace-write`, in a workspace you have trusted, the programs
every `run` starts, a delegate's included, are also given those paths, minus your home directory as a whole, the credential
locations and your `denyRead` and `denyWrite` paths, so a sibling of the working directory does not
fail with `Operation not permitted`. A
directory inside the working directory, or one that `/add-dir` would otherwise refuse, is not opened,
and the planner is told so. One that holds the working directory ends checkouts while it is open.

The same paths are refused as an `allowWrite` entry would be, whatever you would answer, and you are
not asked: `~`, `/`, a drive root, your home directory and any directory above it, `~/.ssh`,
`~/.bravebot`, the credential locations and any directory that holds one, such as `~/.config`. A request to read `~/.bravebot/sessions` or a path inside it is the one exception, and a request to write there is refused like the rest of `~/.bravebot`. A path your `denyRead` or `denyWrite` entries cover is
refused as well. Nothing is accepted under the sandbox mode `off`, in a workspace you have not
trusted, in a run with nobody to ask, or in the desktop app, which has no question for it yet. No
settings file can allow one in advance. Under the sandbox mode `off` and in a session that confines no `run`, the description of `run` tells the planner that `request_path` is refused and nobody is asked, so it does not spend a call finding that out. A request to write is also refused, whatever the mode, under
the sandbox mode `read-only`, and for the shell startup files, the user job directories and git's
global configuration that [the security page](../security/security.md#confinement) lists. A refused
request to write says what is true of the path: it holds credentials, a write there could leave code
that runs later, it is too broad, or your deny list covers it. It does not say which setting decided.

## `todo_write`

Records the task list for what the planner is doing.

| Parameter | |
|---|---|
| `todos` | the complete list, each with `content` and `status` |

The whole list every time: it replaces the previous one. There is no routing here, because nothing is
touched. An unrecognised status reads as outstanding work. A task marked `cancelled` is struck
through and counted apart from the finished ones. A task marked `waiting` is still open, but its
next step is not the planner's, such as one that needs a person or an outside event. It is not
struck through, not drawn as work being done and not dimmed as left open, and it is counted apart
from the finished ones.

A turn whose last list still has a task pending or in progress when the planner answers is not
ended there, unless every open task is marked waiting. The planner is told how many tasks are open
and how many of those are waiting, and nothing about them, and is asked to send the list again with
each task marked completed, cancelled or waiting. Where work remains it leaves the
tasks open and says in its answer what is left. This happens at most once in a turn: a list the planner
sends in answer to the question is not asked about again in that turn. A later turn asks about the
same list again only if it did work after the list: it ran many rounds, changed a file or ran a
program. A turn that only read, or answered at once, is not asked. A long turn that leaves the list
untouched is also reminded part way through, with the number of open tasks, how many of them are
waiting and nothing about them, unless every open task is waiting. A list the
planner wrote in a session that has read something untrusted is not counted. A reply that stopped at
the output limit ends the turn as it stands.

## `schedule_next`

Says when this turn should be asked again: the pace of the next tick of a self-paced
[`/loop`](commands.md#loop-interval-prompt), or, outside a loop, the first later look at something,
which starts a loop over the line you typed. It is offered only where that later look can actually
happen; a call from any other turn is answered the way any unoffered name is. A turn that runs a prompt
bravebot wrote for a command, as [`/init`](commands.md#init), [`/review`](commands.md#review-target-focus)
and [`/help`](commands.md#help-question) do, is not offered it, so those cannot start a loop that repeats the fixed prompt.
A line you type while the session's own loop, goal or standing watch is live is not offered it either,
since the session runs one of the three at a time. The turn is told that the live one starts the next
turn, what that turn looks at, and that it does not set the wait itself. In a one-shot run with
[`--goal`](cli.md#--goal-condition) your line is told the goal sends the work back.

| Parameter | |
|---|---|
| `delay_seconds` | how long to wait; routing, and required unless `stop` is true |
| `noop` | whether this tick found anything; routing, and required |
| `stop` | true to end the self-paced loop this tick belongs to, with no further tick; routing, and offered only to a tick of a self-paced loop |
| `reason` | what the turn is waiting on, in its own words; content |

**There is no argument for what the next run asks.** The prompt is the line you typed, and it is sent
again unchanged.

The wait is held between a second and an hour **before** it is reported back, so the number the
planner is told is the number it is getting. The description and the confirmation also say how long
a wait can be before the next run writes the whole conversation to the prompt cache again: 270
seconds with [`promptCacheTtl`](../customize/configuration.md#promptcachettl) unset or `5m`, and
3570 with `1h`. A wait over that is kept as asked, since a long wait can be the right one, and the
confirmation says what it costs. A call missing the delay (unless it sets `stop`) or the verdict is
refused rather than filled in, since the count of quiet ticks you are shown is built from the verdict. `reason`
reaches your screen and stops there.

## `watch_file`

Arms a standing watch on one file. The result confirms the watch exists.

| Parameter | |
|---|---|
| `path` | the one file to watch |

**The path is the only argument**, and that is deliberate. No interval, no condition, no sentence for
the firing to say, and no second path. Reading the call tells you which file this session may be told
about, and that is the whole of the decision. A field for what a firing should say would let a turn
write its own next prompt, and a field for how often to look would make the latency the planner's to
choose.

**Nothing is asked that a read would not ask.** Inside the working directory a watch is the promotion a
read of the planner's own choice of file already gets; outside it, whatever answer already stands, and
where the person has turned permission prompts off, a path a read reaches. A path
a read would be refused is a watch that is refused. Asking to be told when a file changes is asking for
less than reading it, so a prompt of its own here would be a second question to somebody who answered
the first.

The path must name a file that **exists now**. A directory is refused, because what changed inside one
is a filename the filesystem produced and a firing may carry nothing off the filesystem. A name with
nothing at it is refused because the first look is taken when the watch is armed, so there would be
nothing to compare against and the first look that found the file would report a change it never
underwent.

A call the session cannot honour is refused with the reason rather than armed silently: a session
already running a [`/loop`](commands.md#loop-interval-prompt) or working towards a goal, and a session
already holding as many watches as it keeps, each say which of the three it is.

See [Watches](../using/watches.md) for what a watch then is, what a firing puts in the conversation, how
long one lives and what ends it.

---

## `advisor`

Puts a question to a second model that is shown the conversation. The result is its reply, as text.

| Parameter | |
|---|---|
| `question` | what the planner wants the advisor's view on |

The advisor is sent the same request the planner was sent on that round, followed by the question, and
is offered no tools. It can only advise. A question that quotes what the planner was shown is sent
like any other, since the request already holds it. The planner does not choose the model: the session does, with
[`--advisor`](cli.md#--advisor-name), the [`advisorModel`](../customize/configuration.md#advisormodel)
setting or [`/advisor`](commands.md#advisor-model--off).

The reply is labelled from the planner's context, as the planner's own words are. While that context
has met nothing untrusted the planner reads it. Once it has, the planner is given a reference to it
like any other content nobody vouched for.

A turn may ask at most three times, and a fourth call is refused without a request. Each call is
counted in the turn's tokens and recorded in the trail with its model and cost. A call that fails is
reported to the planner as a category of failure, without anything the service said.

---

## `remember_ctr`

Offered only with `"ctrMemory": true` in your own settings file or in the file `--settings` names. It keeps a condition, what followed it and why, for every project or for this one. A later turn whose prompt matches is shown at most three of these records, up to 2000 bytes, as background. Different outcomes of one condition are all kept. A save for one project cannot mark a record kept for every project as replaced. Each save is shown and `/undo` takes it back. The records are Markdown files under `~/.bravebot/ctr/` and `~/.bravebot/projects/<project>/ctr/`, which you can edit or delete; `/memory` does not list them. An incognito session reads them and keeps none. A session with [quarantine](../security/security.md#turning-quarantine-off) turned off keeps none either, because its context stays trusted after reading a file or a web page. Delegates and definitions you address get neither the tool nor the records.

## `remember`

Keeps one fact in your [memory](../customize/memory.md) on the planner's own judgement.

| Parameter | |
|---|---|
| `text` | the fact, in the planner's own words |
| `key` | a slug naming the fact, such as `release/forge-poll` |
| `scope` | this project, or every project |
| `supersedes` | the key of a fact this one replaces |
| `new` | keep this as a new fact even though a close one exists |

The text is released into a fact only while the planner's context has met nothing untrusted, and the
tool offers no reference field, so a quarantined read cannot be kept. A fact saved from a private
context is kept private. A key that is not a slug is refused before anything is written. Saving over
a key keeps the fact's creation date and tags; a fact you asked to be remembered is never overwritten,
and a fact another one replaced is not saved over.

A save that is close to a kept fact is refused, naming that fact's key and how much of the new text it
holds, and the answer to every save lists the facts above that share. No fact's text is quoted, but
the answer still takes the confidentiality of every fact it names, so a private fact cannot be probed
by guessing and the result sent to a public surface.

It works in every permission mode, plan mode included, because it writes nothing in the workspace.
Each write is backed up first, so [`/undo`](commands.md) takes it back.

## `recall`

Reads your kept facts. It takes `query` or `key`, never both and never neither.

| Parameter | |
|---|---|
| `query` | words to look for, with a quoted phrase matched as written |
| `key` | the key of one fact, to read it whether or not another replaced it |

A query ranks the live facts of the project and of every project together and answers with at most
eight, each with its key, a strength, the date it was last verified and its text. When the best
strength is under 35 the answer begins by saying probably nothing is stored, and the planner is told
to say so rather than assume. For each of the top three results, the facts its text links to with
`[[key]]` follow, one hop and at most five, each marked with the fact it came from. A key that is
superseded says by which key.

Every fact an answer names gives the planner's context that fact's confidentiality from then on, so
reading a private fact cannot be followed by sending it somewhere public. That holds for a query over
every fact it ranked, shown or not.

## `propose_rule`

Puts one standing rule to you, and writes it only if you say yes.

| Parameter | |
|---|---|
| `text` | the rule, in the planner's own words |
| `scope` | `home` for every project, or `project` for the one you are in |
| `reason` | one line saying why |

You are shown the text, the file the scope names and the reason, and you can keep the rule, refuse it,
or type your own wording, which replaces the text. The choices are written by bravebot, never by the
planner, and a skipped question writes nothing. Each question is asked afresh, so an earlier yes is
never reused, and no permission mode answers it for you. Where nobody can be asked, as in a one-shot
run, the proposal is refused.

The rule is appended as one line, `- <text> (<date>) why: <reason>`, to `~/.bravebot/AGENTS.md` for
`home` or to the project's `rules.md` for `project`, after the file is backed up, so `/undo` takes it
back. A home rule is written only to a file spelled exactly `AGENTS.md`. Where `~/.bravebot` holds
the file under another spelling, such as `agents.md`, which bravebot does not read as your rules,
`AGENTS.md` is made beside it and the rule written there, on a volume that tells upper and lower
case apart. On a volume that does not, the proposal is refused before you are asked, nothing is
written, and you are told to rename the file to `AGENTS.md`. A link spelled `AGENTS.md` is written
through to the file it points at. A call from a
context that has met something untrusted is refused before you are asked. Where
the text or the reason came from private material, you are offered only refusing or typing the rule
yourself, and what is written is your wording with `why: typed by the person`.

---

## `set_link`

Records the issue or pull request the session is for, from an address you typed.

| Parameter | |
|---|---|
| `kind` | `issue` or `pull_request` |
| `url` | one `http` or `https` address with a host |

The address is recorded only if it is a whole word of a line you typed in this session, so the planner
chooses nothing you did not write. An address from a file, a page, a tool's result or another session
is refused, and so is one in a line restored from a saved session or sent with files dropped on it.
The call does not ask you, because the answer would be the address you already typed. It is held to
the same check as [`/issue` and `/pr`](../using/sessions.md#telling-sessions-apart), a
second call for the same kind replaces the first, and the link is written to the session record and
drawn in the info panel. A call from a context that has met something untrusted is refused, and a
delegate is not offered the tool. The tool is offered only in the terminal interface and the desktop
app, which keep the link. It is not offered by `bravebot -p`, the plain loop or a goal run, and an
[incognito](../using/incognito.md) session, which saves nothing, is not offered it either. Its
description also says that an item the planner creates with a command is not recorded by this tool:
the session takes its link from the next command that names the number, and the creating `run`'s
result says so ([`run`](run-tool.md#a-creation-that-no-session-link-follows)).

---

## `message_session`

Sends a message to another background session on this machine. The result says the message is queued in
that session's process.

| Parameter | |
|---|---|
| `target` | the name of the session, as you gave it to the planner |
| `text` | what the planner wants that session's planner to be told, at most 4,000 characters |

You are asked before the first message to a session in a turn. The question shows the session's name,
its state and its working directory as the list of background sessions holds them, the whole text, and
the label it is sent under. A background session holds the question until you attach. You can answer
`y` to send that one, or `t` to send that one and the later ones to the same session until the turn
ends. A later message to that session sent under a different label, because your own context turned
private since the first, is not covered and is asked about again. Nothing else sends, and no permission
mode answers the question for you.

The other session's planner is told the text is advice from another session, not your words. The text
grants it no permission and answers nothing it is waiting on. A message starts no turn. It is read
at the start of that planner's next request, so a session that is idle or waiting for you reads it later.
The planner is not told whether it was read. A session holds eight waiting messages at most and
refuses a ninth as full. A message sent from a private context makes the receiving session's context
private. A message that is not labelled trusted reaches the receiving planner as a reference.

The target is a name, so a name that no session has, that two sessions have, that is this session's own,
or that belongs to a session no process is running is refused, and so is a text over the limit. A
refusal does not ask you. A turn may put at most ten messages to one session, counting the ones you
declined. A session that has met content nobody vouched for sends nothing at all.

A delegate of a team board with `swarm` on has its own `message_session`, for the other tasks of the
board. Besides `target`, it takes `to`: a list of up to 16 task ids, or `*` for every other task of
its routes whose delegate has not ended. Each task is checked on its own, one refusal stops none of
the others, and the answer says which were accepted and which refused. Accepted means the message is
held for that task, not that it was read: a delegate that ends first never reads it. The sender the
receiver sees is always the one bravebot started, whatever the text says.

On a shared-goal board (`goal`, `peer_count` and `kind` given to `team_board`) the planner may also
give `groups`: a list of up to 8 groups, each with a `name` of at most 32 characters, written as a
task id is, and `members`, 2 to 32 distinct ids among `peer-1` to `peer-N`. A delegate that is a
member sends to a group with `group` in place of `target` and `to`; the text goes to the other
members whose delegate has not ended. A delegate that is not a member, and a name that is no group,
get the same refusal and nothing is sent. `groups` is refused on the `tasks` form. A group decides
who may send to whom and nothing else: it does not isolate files, so peers working in one checkout
can still read and write each other's files.

The delegates of a shared-goal board are also offered `wait_for_message`, with one parameter,
`timeout_seconds`, a whole number from 1 to 120 (30 when left out); a number outside that is refused.
It waits for a message to the delegate's task and answers `message`, `timeout` or `cancelled`. It
takes nothing out of the inbox: a message that ends the wait reaches the delegate once, with its
next request, and a stop ends the wait at once and leaves held messages held.

---

## `image_generate`

Generates or edits an image through a configured OpenAI-style `/images/generations` (or, with
reference images, `/images/edits`) endpoint and writes it
directly into the workspace. Offered outside `CORE` under `load_tool` only when `imageModel` is set
in `~/.bravebot/settings.json` (or `--settings`) or via `/image-model` in the TUI, and never to a
delegate.

| Parameter | |
|---|---|
| `path` | workspace-relative destination path |
| `prompt` | text description of the image to generate |
| `reference_paths` | one to four workspace paths of `.png`, `.jpg`, `.jpeg` or `.webp` files (each up to 8 MiB) to edit or restyle. The request then goes to `/images/edits` as `multipart/form-data` |
| `output_format` | `gif` asks for an animated GIF; leave it out for a still image. Needs `imageGif` set to `true` in `~/.bravebot/settings.json` (or `--settings`), and a destination ending in `.gif` |
| `frame_count` | frames in the GIF, 2 to 16. Required with `output_format` |
| `frame_duration_ms` | milliseconds each frame lasts, 20 to 2000. Required with `output_format` |

Each call checks the prompt and conversation context for private content before asking you or
contacting the network. Before sending any request, bravebot validates the destination path against
workspace reach. In Ask, Accept Edits, Auto, and Accept Runs modes, it asks for your approval on
each call, showing the configured model, endpoint host, destination path, whether an existing
file will be overwritten and, for a GIF, the format, frame count and frame duration; a decline sends no request. Plan mode refuses the call without asking, and
Bypass mode may send the request unasked. bravebot does not check that the endpoint can make a GIF:
`imageGif` is you saying it can.

A call with `reference_paths` uploads those files to the image service, so the approval also lists
every path. Your yes covers exactly the files listed: a file that is not on the list is never sent,
and a decline opens none of them. Workspace files count as private, so no setting lets a file out
without this approval. Bypass mode approves the upload unasked, as it does the prompt. A path outside the
workspace, a file that is not a picture by its extension, and a file over 8 MiB are refused before
you are asked. The whole request is capped at 32 MiB. `path_ref` is still refused.

The decoded bytes are written through a staged file beside the destination bounded by
`download.maxBytes` and atomically replace the destination only when complete. The written file is
recorded as untrusted in the trust map so a subsequent `read_file` quarantines it. The planner
receives only the destination path, byte count, and model name, never the image bytes or upstream
error text.

---

## Before adding a tool

Every new tool must have a routing field. A tool whose destination cannot be separated from its
payload does not belong on this surface. That is also why the built-in tools stay native rather than
arriving over MCP: an opaque call erases the split between the part that decides where a call lands
and the part that is merely carried, and these tools depend on it.
