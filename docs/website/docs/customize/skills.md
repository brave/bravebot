---
sidebar_position: 2
title: Skills
description: Create SKILL.md files, describe and load skills, invoke them with slash commands, keep a skill applied, choose its model, include sibling files, evaluate skills and control trust.
---

# Skills

A skill is instructions you wrote for a kind of task. Put one in
`~/.bravebot/skills/<name>/SKILL.md` and it is available in every project; put it in
`<workspace>/.bravebot/skills/<name>/SKILL.md` and it belongs to that project. A project's
`.claude/skills` and `.agents/skills` are read too, so a skill written for another agent works
here as it is.

```markdown
---
name: commit-style
description: How commit messages are written here. Use before writing one.
---

Write the subject in the imperative. Explain why in the body, never what.
```

## The file

One `SKILL.md`, with `name` and `description` in front matter. Both keys are required, and a file
missing either is skipped with a note saying so. `argument-hint` is drawn after the skill's name
in the box to say what it takes, as in `argument-hint: '[low|high] <pr#>'`, and is never shown to
the planner. A key nothing here reads stops nothing, so a skill written for another agent works
here; `bravebot doctor` lists such keys, so a line you expected to do something and that does
nothing is somewhere you can find it. A file with no front matter is not a skill. The file must be
spelled exactly `SKILL.md`: on a volume that does not tell upper and lower case apart, a directory
holding `skill.md` is still not a skill, and it is not listed or loaded.

A value may wrap over the lines indented beneath it, however the file spells the wrap: folded or
literal with `>` or `|`, quoted and carried over, or plain text continued. A folded value is
joined with spaces; a literal one keeps the newlines it asked for.

## Running a skill on its own model

Two more keys, both optional:

```yaml
name: release-notes
description: Turn a range of commits into release notes. Use when cutting a release.
model: haiku
effort: low
```

`model` is resolved the way the `model` settings key is, `opus`, `sonnet` and `haiku` included.
`effort` is one of `low`, `medium`, `high`, `xhigh` and `max`. Leave either out and the session's own
choice stands.

Both take effect from the moment the skill is loaded, for the rest of that turn, and **they replace
a model you chose for the session**, including one picked with `/model`. The session says so when
it happens, so you see when a skill moves a turn onto a dearer model. On a model of a ChatGPT account the
skill's `effort` changes nothing, since a session there keeps the level it began with, and the session
says so.

A skill does not replace a model that a definition named. When you address a definition that names
a model, or a delegate's definition names one, a skill loaded in that turn keeps the definition's
model and the session says so. The skill's `effort` still applies. Where `--model` on the command
line took the place of the definition's model, a skill's model replaces the command line's, as it
would with no definition addressed.

If the service answers a skill's rounds with a different model than the one the skill named, which
it does for a misspelt name or a premium model with no premium key stored, the session says so.

A value that cannot be used is reported and the skill still loads, on whatever the session was
already running: a level spelled some other way, or a model needing a sign-in this machine has not
made.

## Only the name and description reach the prompt

The body waits until the planner asks for it with `load_skill`, so a directory of long skills does
not crowd out the task. The **description is what the planner decides from**. Write it to say
*when* to use the skill rather than what it contains:

```yaml
description: How commit messages are written here. Use before writing one.
```

not

```yaml
description: Notes about commits.
```

Only a skill built into bravebot itself, such as the one that paces a `/loop` tick, is listed by
default. A skill of your own or a project's is not: the planner finds it by calling
`search_skills` with a word or phrase, which matches it by name or description and returns it in
full, then loads it with `load_skill` the same way. The one exception is a definition's own
`skills:` line: naming skills there already makes a short, deliberate list, so those are listed
directly.

The first turn of a session that has one to name also says how many such skills there are and
what each is called, so the planner can tell whether searching could find anything before it
tries. Just the names, never a description: a description is what `search_skills` is for. Said
once, not on every turn, since repeating it would cost what listing them outright did.

A description nobody wrote to be long is still returned in full, never cut, however it is found.
Where one is long enough to be worth saying so, past 1,024 characters, the session tells you a
count of how many are, never which ones.

## Naming a skill after a slash

Type `/` and the skills this session has are listed beneath the commands, each with its description
and where it was found: `(project)`, `(user)` or `(built-in)`. After other words, as in
`this is /release-no`, the list holds skills alone. Tab takes the highlighted one and writes
`/release-notes ` into the line. Enter on a half-typed name does the same. Enter on a name typed in full
sends the line, unless you moved onto another row with the arrows first. A word that is already a command in full still lists the skills
whose names extend it, so `/pr` shows `pr-fix` as well as the `/pr` command.

A name typed in full is drawn in the prompt's colour, so you can see it was recognised. With a space
after it, the skill's `argument-hint` appears dimly where the argument goes, and goes as soon as you
type.

The line is still a prompt, sent as you typed it. The planner is told that a prompt naming a skill as
`/name` is you asking for it, and it loads the skill with `load_skill` the way it loads any other, so
a skill you named is loaded and recorded exactly as one it picked for itself. A skill that only you
can load, described [below](#a-skill-only-you-can-load), is the exception: the turn loads it for you.

The list is the set the planner is offered, plus any skill [only you can load](#a-skill-only-you-can-load):
a skill in a project you have not trusted is never listed, just as it is never shown to the planner. No skill is a slash command, so one whose
name a command already claims, such as `loop`, is not listed, and nothing is completed after a
command's own word or in [shell mode](../using/shell-mode.md).

## Keeping a skill applied

`/mode <skill>` keeps a skill applied to every turn until `/mode off`, instead of naming it in each
prompt. See [`/mode`](../reference/commands.md#mode-skill--off) for what it takes and how it is shown.
Its instructions are put in the system prompt each turn, so they are not repeated in the
conversation, and they are read again from the trusted source at the start of each turn.

## A skill only you can load

A skill for a step with side effects, such as a release or a deploy, should run only when you ask
for it. Add `disable-model-invocation: true` to its front matter:

```yaml
name: release
description: Tag the release and publish it.
disable-model-invocation: true
```

The planner is not told the skill exists. Neither its name nor its description is in the system
prompt, and a `load_skill` call for it is refused as it is for a name that matches nothing, even in
a turn where you named it. You load
it by naming it in the line you type, as in `tag and publish /release`. The turn then hands the
planner the skill's instructions after your line, with the names of the files beside it, and the
planner makes no call. The `model` and `effort` the skill names apply from the first request. The
session tells you the skill was loaded, since no tool call is drawn for it.

Only a word of your own line that is `/release` names the skill, with any quotes, brackets or sentence
punctuation around it, so `run /release.` and `run (/release)` work and `/Release`, `/releases` and
`release` do not. Naming the skill without the slash loads nothing, and you are told to type
`/release`. A task a delegate was given, a line bravebot composed itself and text inside a file
or a tool result never name one, and a delegate cannot load such a skill, even where its
definition's `skills` line names it.

`true`, in any case, keeps the skill from the planner, and `false` leaves it as it was. A trailing
`# comment` is ignored. Any other value is read as `true` and the session tells you, because a
misspelling that left a skill with side effects open to the planner would expose the skill the key
was written to protect. The list after a slash still shows the skill, marked `(only you)`, since it
is where you find the name to type.

A name works under an addressed definition whatever its `skills` line lists, and in a line you pasted
text into: the word is compared with the names, not read for what the sentence means. A name works in a
line you send as a prompt. One typed while a turn is running is read as words by
the planner and loads nothing, and a loop that names the skill supplies it again on every tick. For
a skill in `~/.bravebot/skills`, the planner can read the files beside it only in the turn that named
it, so a later turn that needs one asks you to name the skill again. A
word `/release` anywhere in the line names the skill, including a line that says not to run it, so
the instructions reach the planner with the words "Apply them as that line asks" and the session
tells you the skill was loaded.

If a long conversation is compacted after you named such a skill, the skill is sent again in its own
words, and a skill too long to be sent whole says that only you can have the rest loaded again.

## Loading

`load_skill` takes a name, and the name selects from the set found before the turn started. It is
never a path: a name holding `../` or an absolute path matches nothing and the call is refused, since
there is no lookup for it to reach. A name merely close to a real one is refused too rather than
guessed at, because guessing would load instructions nobody asked for.

## Built-in help sections

`bravebot-help` carries the documentation of the running version. Loading it returns an index with
one line per page: its exact name, title, topics and size. Sizes count Unicode scalar values in the
whole page body, including whitespace and Markdown but excluding frontmatter and the tool-result
wrapper. They are not byte or token counts; a combined visible character may contain more than one
scalar value. For a page of more than 12000 characters the size is more than its bare name loads,
and the index also gives the number of its sections.

There are two routes to part of a page. The bare page name decides the first. A page of 12000
characters or fewer loads whole. A longer page loads as an outline: its opening text and one line
per section with the section's size and its name, `<page>#<section>`. The section name is the
heading lowercased, with each run of characters other than letters and digits written as one
hyphen and `-2`, `-3` added to a heading that repeats, as in
`bravebot-help/reference/commands#request`. A section is a `##` heading, or a `###` heading where
the page has no `##` heading, with everything under it up to the next one. Loading that name
returns the section alone. A section is not split further, so no section is longer than 12000
characters.

The second route works for any page. The planner loads a page's headings, for example
`bravebot-help/using/sessions::headings`, then copies an exact section name from the result into
`load_skill`. Section names have the form `<page>::section:<number>:<heading>`. The number is the
heading's one-based position in the whole page, so headings with the same text have different
names. The number and heading must both match, including case and inline Markdown; a near match
is refused. Heading lists omit fenced examples and indented code. This route reaches headings at
any level, including those nested inside a section of the outline.

A section keeps its literal Markdown, its nested headings and examples, and ends before the next
heading at the same or higher level. These selectors
work only for published built-in help pages, not skills you write or the spec pages: load
`bravebot-help/specs` and a listed spec page for clause headings, without clause bodies. Replacing
`bravebot-help` with a skill of your own removes all the built-in page and section routes too.
Loading built-in help grants no access to files or directories.

## Files beside the skill

A skill is a directory, so it can keep a `reference.md` or a `scripts/` folder next to its
`SKILL.md` and say in the body when to read them. When the skill is loaded the result ends with the
directory and the names of the regular files beneath it, found before the turn started. The planner
reads one with `read_file`, naming the directory and the file.

For a skill in `~/.bravebot/skills` that read is allowed once the skill has been loaded, for the rest
of the turn, and the file is trusted as the skill is: it is your own directory. Nothing else there
opens up: a write is refused, a path that climbs out of the skill's directory or leaves it through a
link is refused, and a setting that keeps the file tools inside the project still does. A link that
stays inside the skill's directory still reads; one that lands in a directory you added with
`/add-dir` or in the session's scratch directory is refused, so a file from there is never read
under the skill's trust. A skill in a
project is read through the trust map like any other file of the project, so a file you have not
vouched for is not named, and one a `deny` rule covers is not named either. A link in the skill's
directory is never listed. Directories that are generated (`__pycache__`, `node_modules`) and compiled
`.pyc` files are left out of the list too, so a skill whose scripts have been run still names its real
files. Running a script kept there is not part of this; `run` has its own gate.

## Evaluating a skill

`bravebot skill eval <name>` gives a skill a number. It runs the skill's saved cases with the skill
and again with the skill taken out of the catalogue, grades both, and prints `WITH`, `W/OUT` and the
difference. Run it before and after changing a description or a body to see whether the change
helped, and read the counts under each case to see whether the planner searched for the skill and
loaded it. A skill nobody finds shows as runs that never loaded it.

A case is a JSON file in an `evals` directory beside the `SKILL.md`:

```json
{
  "prompt": "Sort the imports in src/main.rs",
  "repeats": 3,
  "graders": [
    { "check": { "tool_called": "edit_file" }, "weight": 2 },
    { "check": { "tool_not_called": "run" } },
    { "check": { "rounds_at_most": 8 } },
    { "check": { "skill_loaded": true } }
  ]
}
```

`repeats` is 3 where left out and at most 20. `weight` is 1 where left out. A key that is not
listed here makes the file refused, so a misspelt grader cannot leave a case that checks nothing. A
run scores the weight of the graders that passed over the weight of all of them, and a case is the
mean over its runs. The checks read what bravebot recorded of the run, the tools it called and the
rounds it made, and never the reply. A `rubric` check gives a model with no tools the run and your
text and asks it three times; it passes when two answers say it is met. An answer is counted only
where bravebot may read it. A run whose conversation holds untrusted content has no score for that
check, and the report says how many runs were left out that way.

The cases are read with the trust of the skill: a case file in a project you have not vouched for is
counted and never read. A skill only you can load is refused, since both arms would be the same. A
skill in a plugin is not evaluated. The reference for the command is
[`skill eval`](../reference/cli.md#skill-eval).

## Trust

| Source | Trusted because |
|---|---|
| `~/.bravebot/skills/<name>/SKILL.md` | it is your own directory: provenance, never the trust map |
| `~/.agents/skills/<name>/SKILL.md`, `~/.claude/skills/<name>/SKILL.md` | only if you say yes when asked, or name the directory in `sharedSkillDirectories`; then provenance, as for `~/.bravebot/skills` |
| `<workspace>/.bravebot/skills/<name>/SKILL.md` | you vouched for the directory |
| `<workspace>/.claude/skills/<name>/SKILL.md` | you vouched for the directory |
| `<workspace>/.agents/skills/<name>/SKILL.md` | you vouched for the directory |

Each project skills directory is checked for trust **before it is enumerated at all**, because a
directory name is content too. A source that fails the gate is dropped entirely, and what was skipped
is counted rather than named. See [Instructions](instructions.md#trust).

Where the working directory is your home directory or a directory holding it, or you opened such a
directory with `/add-dir`, `~/.bravebot/skills` is inside the session's reach and a turn can write
to it. So it can where the way to a skill goes through the project, for example when
`~/.bravebot/skills` links into a dotfiles repository you are working in. Those skills are then not
read as your own. In a session started in your home directory they are read through the trust map
as `<workspace>/.bravebot/skills`. From a directory above it, they are read that way once the
session has read or written something under your home directory, as any directory's
`.bravebot/skills` is. Where nothing reads them, you are told how many were not loaded.

A project skill replaces a global one of the same name, and one in `.bravebot/skills` replaces one
of the same name in `.claude/skills` or `.agents/skills`. A skill in `~/.bravebot/skills` replaces one
of the same name in a shared directory that is read. A skill from a [plugin](plugins.md) is the least
specific source: any other source of the same name replaces it.

To read the skills you keep for another agent, answer yes when bravebot asks. A session in the
terminal or the desktop app asks once about each of the two directories that exists, after you have
answered for the workspace, and keeps a yes or a no in `~/.bravebot/shared-skills.jsonl`. Remove a
directory's lines from that file to be asked again. If a link makes the two the same directory, you
are asked once and the answer is kept for both. A resumed session, a one-shot run, the line mode,
a safe session and `--dangerously-skip-permissions` ask nothing; the first three still read a
directory you said yes to earlier.

To answer in advance, list the directories in `~/.bravebot/settings.json`:

```json
{ "sharedSkillDirectories": ["~/.agents/skills", "~/.claude/skills"] }
```

With the key present it alone decides, so an empty list reads neither directory and nothing is asked.
`bravebot doctor` says when a directory exists and is left alone. The
key is read from your own settings file and from the file `--settings` names, and a project's
settings file cannot set it.

A project skill that a `deny` [rule](configuration.md#permissions) covers, under the name it was
found by or the file it links to, is not offered, and you are told it was left out.

A few skills are written into bravebot itself rather than found on disk. They pass no trust gate and
are offered in every session, including one in a directory nobody trusts, because there is no file and
no directory behind them. They are the least specific source, so a skill of your own with the same
name shadows one. The skill that tells a
[`/loop`](../reference/commands.md#loop-interval-prompt) tick how to pace itself is one,
and `bravebot-help` is another: it carries these documentation pages, so asking how to use bravebot
is answered from the version you are running. Its index describes each page's topics and size;
the planner loads headings and then only the sections the question needs. It also carries the
heading of every clause of the specifications, one page for each spec, for a question about exactly
what bravebot does.
[`/help <question>`](../reference/commands.md#help-question) asks for it by name.

:::caution
A skill downloaded into `~/.bravebot/skills` is trusted exactly as far as a config file you pasted
is. The name, the description and the body all go to the model as instructions, and nothing
downstream second-guesses it, because everything downstream is built to trust what you vouched for.
Read one before installing it.
:::
