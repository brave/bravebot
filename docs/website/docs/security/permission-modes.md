---
sidebar_position: 2.1
title: Permission modes
description: Asking, accepting edits, plan, auto, accepting runs and bypass modes, their limits and unanswered prompts, desktop controls and how long a mode lasts.
---

# Permission modes

**Shift-Tab** walks the session through five modes, and through a sixth, accepting runs, while the
sandbox is off. The one in force is drawn under the input box. A mode is a standing answer to the [questions a session puts to you](permissions.md), given once
instead of one at a time.

| Mode | What it answers |
|---|---|
| **asking** | nothing: every write, run, command output and unvouched file is put to you |
| **accepting edits** | the write prompt, except for a write that would create a credential |
| **plan mode** | it refuses a write rather than asking about one |
| **auto** | the write prompt as accepting edits does, and a command the sandbox confines and the first fetch of a URL when a classifier allows it |
| **accepting runs** | only with the sandbox off: the write prompt as accepting edits does, and every command but a few; what a command prints stays quarantined |
| **bypassing** | every permission question, including the two that decide trust |

**Asking is where a session opens**, and it is what holds when nobody has chosen. Two choices of your
own open one in another mode: a flag on the line, and the `permissions.startInAuto` setting in your own
settings file, which opens it in auto ([below](#opening-a-session-in-auto)). The key comes round
to the first again, so no mode is one you cannot press your way out of, and it works while a turn
runs: the turn in flight follows it from its next question or tool call, and a diff already on your
screen does not have its question withdrawn from under you.

**A session started with `--dangerously-skip-permissions` says so when it stops bypassing.** The line
under the input box and `/status` name asking there, where a session started without the flag draws
nothing for it, including one that reached bypassing with the key. Nothing is printed in the
transcript when you press the key, except the one line about auto-vetting when the press enters
bypassing with it on ([Vetting](vetting.md)).

**Accepting edits stops at writes on purpose.** A write lands in a tree you can read afterwards and
`git diff` shows you all of it; a program runs with everything your own shell has, leaves no diff,
and what it prints is what the next round reads. A mode named for edits that also stopped asking
about programs would be granting the larger thing quietly. Apart from a protected path and a
credential, which are below, it accepts a write to any path the workspace reaches, since the prompt
was the only thing that would have shown you the path. A rule in the settings file is what narrows
that. Under the sandbox mode `read-only`
([confinement](security.md#confinement)) the agent's file tools write nothing, in this mode or in
bypassing.

**A write that would create a credential is still put to you.** A file that is one rare value and
nothing else is how a generated key reaches a tree, so a write the credential scan finds such a value
in is shown to you with what it found, under accepting edits as under asking. A rule or a vouched path
does not answer it. A value that announces itself as a credential is refused in every mode, before
any prompt. The prompt offers two answers that last longer than yes:

```
  y write it    a always this session    r remember it    n leave it alone    ctrl-c stop the turn
```

`a` stops the asking about that file for the rest of the session. `r` stops it for every session
begun in this directory, and is written where [remembered lines](permissions.md#remembering-a-line-past-the-session)
are, on the same terms. Both are about the file the write lands in, not the name the planner used, so
the same name after `/cd`, in another checkout or behind a link is asked about again. `a` ends at
`/cd`, `/clear` and `--resume`, and a delegate and a manifest run start without it. `r` is not offered
in an incognito session or for a file outside the directory. Both settle the secret only: a write a
rule asks about is still asked about. With nobody to ask, the write is refused unless the run is
bypassing, even where a rule allows it. A program that sends input lines and was started with
`--approve-input-lines` is asked in your place for such a write, one call at a time. The desktop
application and `--plain` offer yes and no only.

**A write to a protected path is still put to you.** The protected paths are any `.git`, `.bravebot`
or `.husky` component and the files `.gitmodules`, `.gitconfig` and `.pre-commit-config.yaml`
wherever they are. A file there is code that runs later with your own rights, such as a git hook the
next `git commit` starts. Accepting edits does not answer a write to one, and neither does an `allow`
rule or a vouched path. Only bypassing does, and where nobody can be asked the write is refused.
A `run` line that redirects with `>` or `>>` into a protected path is put to you in the same way,
whether it names the path or reaches it through a symbolic or hard link, including a link an earlier part of
the same line made. No rule, trusted directory or remembered line answers it, auto mode's classifier is not
asked, and your answer is not kept for later lines. A program that sends input lines, an editor and an unattended run are not offered it as a question to answer for good, and an
unattended run refuses it. Under bypassing it is approved unasked.
The file named with `--settings` is protected too, wherever it sits and even before it exists, because the next launch with the flag reads its `allow` rules, `sandbox.mode` and `run.network` as yours. On macOS a program a `run` starts cannot write it at all. On Linux and Windows nothing can hold one file back from a program that may write its directory, so a named file inside the working directory, or inside a directory opened with `--add-dir`, `/add-dir` or `--sandbox-allow-write`, is read as a checkout's file: it grants no `allow` rule, `sandbox.mode` or `run.network`, its `deny` and `ask` rules still apply, and `bravebot doctor` and the opening of the session say so. Keep the file outside those directories for it to grant.
Putting old bytes back with `/undo`, `/rewind` or `/hunks` is such a write: it is asked the same way,
and the desktop app, which has no question for it, refuses it.

**Plan mode refuses a write rather than asking**, whatever you would have answered, and the planner
is told so and why, so a run of refusals reads as a constraint to work inside rather than as a series
of mistakes. It refuses where the prompt would have been approved and equally where there would have
been no prompt: a path the trust map already covers, or one a rule allows, is refused too. Commands are
still asked about, because research is most of what planning is. It constrains the write tools rather
than making the turn incapable of changing anything: a command you approve may write whatever it likes.

A [manifest run](../using/manifest-mode.md) is refused from its frozen plan, before the plan is put to you,
where any step in it writes a file. A plan that writes nothing runs. The plan is where the mode has to
be answered, because a body the plan carried going to a path you vouched for raises no write prompt at
all, so a refusal that waited for one would let the whole run through. A run you move into plan mode
after approving its plan is refused at the step instead: a write step that has not run yet is refused
before any prompt, and a step that already ran is not undone.

:::note
**`defaultMode` in the settings file selects no mode.** The key is parsed so a file carrying it is not
rejected, and nothing is chosen from it: if you wrote `acceptEdits` there you get the prompts you would
have got without it. The command line, Shift-Tab and `permissions.startInAuto` are what choose a mode,
and the last chooses only auto.
:::

## Auto

Auto answers a write as accepting edits does, with the same two exceptions for a credential and a
protected path. It also lets a classifier answer two questions that asking puts to you: a `run`
command the sandbox confines, and the first question about fetching a URL. The classifier is one
request with no tools, sent to the session's own model. It is given the lines you typed and the
command, or the URL and its host. It is not given file contents, tool results or what a program
printed.

Only the single word `allow` answers the question. A reply that says anything else, a failed call
and a refused model leave the question with you, or refuse it where nobody can be asked. The
classifier can remove a question and never refuses one. It is not asked about a command that starts
with no sandbox profile, one that asks for a credential scope, a `loopback` or a toolchain list, one
that reads standard input from a reference, or one with a `git` stage, which may write a
repository's hooks and configuration and so is put to you as in asking. On Linux and Windows nothing
holds a `.git` back from a program that is not `git`, so the classifier can answer a command whose
program writes one there. It is not asked about `download_url`, a redirect to
another host, a delegate's questions, or any question once the planner's context has met something
untrusted. It is asked whether or not the planner's context holds private content, since the request
goes to the model the planner is already running on. The questions that stay with you in every mode, and the other
questions a mode may not answer, are put to you as in asking.

Shift-Tab reaches auto after plan mode and before bypassing, and a click on the mode under the input
box moves to it in the same way. `--auto` opens a one-shot run or a session in it, and is refused beside
`--dangerously-skip-permissions` or `--accept-edits`, and where the line starts neither. The
`permissions.startInAuto` setting opens a session in it (below). No other setting selects the mode,
`/plan` does not set it, a background session cannot be in it, and a recorded session does not
restore it. Each question put to the classifier is recorded in the
[audit trail](audit-trail.md) with the model, whether it was a `run` or a `fetch`, the word and the
cost, and the question is credited to the mode only where the word answered it. Each question costs
one model round trip.

### Opening a session in auto

```sh
bravebot --auto
```

```json
{ "permissions": { "startInAuto": true } }
```

`--auto` opens one session in auto. The setting, written in `~/.bravebot/settings.json` or in the file
`--settings` names, opens every interactive session in it, in the terminal and in the desktop
application. No other file can write it: a project or local file that names it has the key removed
and `bravebot doctor` and the desktop settings view name the file, and a copy in an administrator's
managed file is not read. A repository you cloned and a file you did not write cannot choose who
answers your prompts. A flag on the line wins over the setting, and a session an editor or a
local-host client opens, a one-shot run, a background session, a scheduled run and a trigger open as
they did before. The setting is described in [configuration](../customize/configuration.md#permissionsstartinauto).

Shift-Tab leaves auto. The next press goes to bypassing where it is reachable, or to accepting
runs first where the sandbox is off, and the one after to asking. Where a settings file made
bypassing unreachable that press goes to asking. The desktop application's shortcut does the same,
without the stop on accepting runs. `/bg` is refused from a session in auto, so a
session that opens there needs the key pressed first. An administrator has no key yet that stops a
person's own file from opening sessions in auto
([#3568](https://github.com/brave/bravebot/issues/3568)).

## Accepting runs

The mode for working with the sandbox off without being asked about every command. Under
`--sandbox off` or `/sandbox off` no command is confined, so neither a [trusted directory](trust.md)
nor auto's classifier answers one, and every other mode short of bypassing puts each command to you.
With the sandbox on, those two already answer the commands the sandbox holds, so the mode is not
offered.

Accepting runs approves every command without asking and writes as accepting edits does. A command
that feeds your own data to a program (`< file` or a reference), and one whose `>` lands on a
protected path such as `.git/hooks`, are still put to you. A `deny` rule still refuses. An `ask` rule
does not stop this mode, as it does not stop bypassing: write a `deny` rule for a command that must
never run.

It answers the command's question and nothing after it. A command approved this way is not vouched
for, so what it prints stays behind a reference and reading it is asked as in any other mode. Files
nobody vouched for stay behind a reference too, and fetches, requests to reach a path outside the
workspace, MCP servers and the questions a session opens with are put to you. That is the difference from bypassing, which shows the planner every file
and every output as trusted: here an instruction planted in a file or in a command's output does not
reach the planner unless you or a check release it.

To stop being asked about output as well, turn on [auto-vetting](vetting.md): a command that asks to
read what it printed then gets it back in the same result whenever the check finds nothing, and you
are asked only when the check objects.

Shift-Tab reaches it after auto and before bypassing, only while the sandbox is off. It comes after
auto because it starts commands with nobody asked, and bypassing stays the last press. Turning the
sandbox back on with `/sandbox` takes the session back to asking and says so. A click on the mode
under the input box reaches it as the key does, the desktop application does not offer it, no flag or setting
opens a session in it, `/bg` is refused from it, and a resumed session opens asking. The [audit trail](audit-trail.md) credits each
command it answered to the mode.

## Bypassing

```sh
bravebot --dangerously-skip-permissions
```

The flag opens the session in that mode, and it wins over `permissions.startInAuto`. Without it a
session opens asking, or in auto where the setting or `--auto` says so, and Shift-Tab reaches the
mode on the fourth press from asking, after plan mode and auto, and on the next press from auto, with one more press each where the sandbox is off and accepting runs is between. Nothing is asked when it gets there: the line under the
input box names it in colour, and one more press is back to asking. With auto-vetting on, the press
that enters it also prints one line in the transcript saying that a read a check does not pass is
refused and not asked about ([Vetting](vetting.md)); no other press prints anything. A settings file that sets
`permissions.bypassUnreachable` takes the mode off the key and refuses the flag.

The flag may go anywhere in the command line and composes with `-p`, `--resume`, `--continue`,
`--mode` and `--incognito` alike. A one-shot run has no key to press, so the flag is the whole of
what can say.

It answers the two questions that decide trust as well as the others, and those are the ones that
cost the most. Vouching is what decides whether a file's contents are shown to the planner or held
behind a reference, so in this mode every file the planner asks to read is shown to it, and a file
holding instructions rather than data is read as instructions. The [startup trust
question](trust.md) is not put either: the session starts with the rule a yes would have written,
since the tree becomes trusted a file at a time in any case. A directory your settings file asked for
is opened and vouched for without being put to you. So are the three questions about a server a
checkout asks for: whether to start it, whether to offer its tools, and whether to make a call to
one of them. Each is answered yes and none is written to the files that remember an answer, so a
later run without the flag asks. A remote server whose reply points somewhere else is still not
followed: a yes would rewrite your declaration to an address the server chose, so the hop is refused
without asking. See [MCP servers](../customize/mcp-servers.md#approving-one).

No mode answers the question about a [plugin's hook](../customize/plugins.md#a-plugins-hooks) or the
first use of a [plugin's server](../customize/plugins.md#a-plugins-servers), this one included. Only
your yes to that hook or that server does.

**The file tools reach any path your account can.** In this mode `read_file`, `write_file`, `edit_file`,
`list_files`, `search`, `repo_map`, `read_git`, `download_url`, a `run` directory and the target of
a redirection reach a path outside the workspace with no call to `request_path`, whatever the sandbox mode is,
and nothing is opened, trusted or carried by `--resume`: the reach ends when you leave bypass.
The paths a [`request_path`](../reference/tools.md#request_path) refuses are refused here too (the home
directory and the directories above it, `~/.ssh`, `~/.bravebot`, credential locations, and the places a write becomes code
that runs later), and so are your `denyRead` and `denyWrite` paths, `permissions.readsStayInWorkspace`, writes
under `read-only`, and everything in a workspace you have not trusted. A file the planner reads there is shown
to it as vouched, including one another account or program wrote, so instructions in it are read as instructions.
`/status` lists the directories reached.

**A `run` line may take a variable or a command for an environment assignment.** In this mode only,
`NAME=$VAR cmd`, `NAME=${VAR} cmd` and `NAME="$(other)" cmd` are accepted in the assignment prefix in
front of a program; everywhere else, and in every other mode, `$VAR`, `$(…)` and backticks are refused
as before. The plan, the trail and every message hold the text as written, and the value is looked up
only when the pipeline holding the step starts, before any of its stages is spawned. A variable
bravebot removes from every program, or that `run.scrubEnv`
names, is refused, as is one that is not set. The assignment has to be directly in front of the program: after
`env` the word is an argument, and the refusal says so. See [`run`](../reference/run-tool.md#an-assignment-can-take-a-variable-or-a-command-in-bypass-mode).

Starting a language server is answered only where the sandbox mode is `off`, which
`--dangerously-bypass-approvals-and-sandbox` sets. A server runs with no sandbox profile, so under any
other sandbox mode this mode would give it access no other program of the session has. There the
start is still put to you, and is refused where nobody can be asked, as in a one-shot run. Where this
mode answers it, the audit trail records the mode as the one that answered.

**No check runs where nothing would read its word.** A [vetting check](vetting.md) normally sits in front
of every prompt whose answer would promote quarantined content, and this is the one mode where those
prompts are answered without being shown to anybody. A check there would be a model call whose word
nobody reads, so it is not made. This is the only exemption, and `--vet` is what takes it back for the
two prompts that release one slot: with that flag the check's word is what answers in your place, and a
word that objects refuses. The vouch offer reads no word in this mode either way.

**Command output can come back in the result that ran it.** What a run prints is still quarantined in
this mode, but with no check asked for, `read_output` releases it without showing it to anybody. So a
run that sets [`read: true`](../reference/run-tool.md#reading-the-output-in-the-same-result) gets the
output at once, unless it is longer than one result may hold, and the audit trail records the release
as the mode's, as it would for `read_output`.
With `--vet` the check reads the output at the run, and `read` returns it in that result when the check
finds nothing, with the release recorded as the check's. Otherwise the output stays behind its
reference and nobody is asked until the planner calls `read_output`. The result for such a run says the
argument did not return the output.

What stays is the structural guarantee, that untrusted content cannot *decide* what happens. What
goes is the narrower protection of not showing the planner bytes nobody vouched for. **This is a mode
for a container with no network and nothing in it worth losing**, which is what its spelling is
for.

**A write that would create a credential is written.** Accepting edits puts it to you; here the flag
is your answer, as it is to every other question, and nothing is recorded for a later session. A
value that announces itself as a credential is still refused.

A run approved this way vouches for no program. The list of commands you said to stop asking about is
written into the session record and outlives the mode, so a record claiming you approved programs you
were never shown would be a standing permission nobody granted.

## Two things no mode answers

**A `deny` rule holds in every mode**, including the one that asks about nothing. It refuses before
there is a prompt, so there is nothing for a mode to answer. A flag that quietly undid a rule you
wrote down would take protection away at the moment you were relying on a mode to save keystrokes.

**A question the planner posed reaches you in every mode**, and so does a line you type unprompted.
Neither asks for consent: the first asks for information, and the second is you speaking. An answer
invented on your behalf is reported to the planner as your own words.

**The same call three times running is refused**, in every mode, bypassing included. When the
planner asks for a call whose tool and arguments equal those of the two calls before it, with no
different call between them, it does not run, and nobody is asked: a task you started and left does
not wait for you to come back to it. The planner is told the call was not run and what to do
instead, and a note under the turn names the tool and the count. Each further identical call is
refused in the same way. Only the tool name and the arguments are compared, never a result, so
polling the same `read_output` or running the same test again with no edit between is refused at the
third call, and a different call between two identical ones starts the count again. A `job_output`
call that waits with `wait_seconds` for a background job that is still running is not refused,
however often it is repeated. A `job_output` call with no `wait_seconds`, one that kills the job,
and one on a job that has ended are refused like any other call. A call that differs by one argument
each time is not caught. The trail records the round and the count, and nothing of the call. There
is no setting for the number.

## In the desktop application

The session controls menu beside the model in the composer offers asking, accepting edits, plan mode,
auto and bypassing in its Approvals group, and `⇧⌘M` (`Ctrl+Shift+M` on Windows and Linux) walks them
in that order, from bypassing back to asking. Nothing is asked when you enter bypassing; the button
shows the word Bypass in red for as long as it holds. The mode belongs to the open session. A session opens asking, or in auto where
`permissions.startInAuto` is `true` in your own settings file, a resumed one and a fork included. A change made while a turn
runs applies to the rest of that turn.

Bypassing in the desktop application skips the questions listed under [Bypassing](#bypassing):
writes, commands, reading command output, fetches, trusting files and the directory, and starting
and using requested MCP servers. So everything the planner reads is shown to it as trusted. These
are still put to you:

- a command that asks to run with no sandbox (`unconfined`)
- starting a language server
- a question the planner asks you, and a finished plan
- installing or updating a plugin in Settings

Bypassing does not approve a plugin's server: one you have not already approved does not start, and
you are not asked. A call to a server declared to ask on every call is still refused, with a notice
and no card, as it is in every mode of the desktop application; the terminal can ask about it. A plugin's hooks never run in the desktop application. A `deny` rule still refuses.

**Where bypassing is hidden.** With `permissions.bypassUnreachable` set in a settings file or the
managed file, or with locked mode on, bypassing is not in the menu and the shortcut goes from auto to
asking. If the key is added while a session is bypassing, the session goes back to asking when its
next turn or manifest run starts. Removing the key does not bring bypassing back until the session is
closed and opened again.

**Terminal only.** The desktop application takes no launch flags, so
`--dangerously-skip-permissions`, `--auto`, `--accept-edits` and
`--dangerously-bypass-approvals-and-sandbox` work only in the terminal. The sandbox mode `off` is
terminal-only too: the menu does not list it, and `off` in a settings file is read as
`workspace-write`. Accepting runs needs that mode, so it is not offered.

## A mode belongs to the sitting it was chosen in

A resumed session opens asking, or in auto where `--auto` or the setting says so, whatever the
session that wrote the record was doing when it ended. The mode is not written into the session
record. `--resume` with the flag opens in bypass, because the flag was given again, and `--resume`
with `--auto`, or with `permissions.startInAuto` set, opens in auto for the same reason.

The record does say whether bypass was on at any point of the sitting. Resuming such a session
without the flag restores neither its trust map nor the directories it opened, because the mode
answered for them, and the startup trust question is put again. A rule you made by hand in that
sitting is not kept either. Resuming with the flag again is answered by the mode as before.

A [delegate](../reference/tools.md#spawn_agent) inherits the mode of the turn that spawned it, since
a delegate is that turn's work done somewhere else. In bypass it has the reach above and is asked nothing. Its
programs are given the same writes the session's are, which holds on macOS and Linux with the sandbox mode `workspace-write` in
a trusted workspace. Under `strict` and on Windows each path is still requested, a delegate has no way to request one, and
a program of its that writes outside the session's directories fails. A delegate started
restricted keeps what it was started with: its kind (a `reader` writes nothing), a `tools:` line, a
`writes:` limit, a checkout (which keeps it out of the working directory and every other checkout), the
sandbox mode, and your `denyRead`, `denyWrite` and `permissions.readsStayInWorkspace`.
