---
name: security-audit
description:
  'Audit this repository against the rule that, in a session with quarantine on, untrusted
  content never enters the driver or the planner. Enumerates the label surface mechanically, then
  reads the code in fifteen lanes, tries to disprove every candidate, and files one issue per
  finding that survives, through the issue-poster definition, skipping anything the tracker
  already holds.
  Triggers on: security audit, /security-audit, make check-security, find security
  issues, audit the trust boundary, is the rule still holding, prompt injection
  review, file security issues.'
argument-hint: '[lane ...] [changed] [mechanical-only]'
---

# Audit the guarantee

The rule is in [CLAUDE.md](../../../.claude/CLAUDE.md): **in a session with quarantine on, the
driver and the planner never have untrusted content in their context.** Quarantine is on for every
session unless the person turned it off in their own home settings before the session started, or
typed `--dangerously-disable-quarantine` to start it
([QUARANTINE-1](../../../docs/specs/quarantine-off.md#QUARANTINE-1) and
[QUARANTINE-7](../../../docs/specs/quarantine-off.md#QUARANTINE-7)). The driver is
`bravebot-core` and `bravebot-agent` both. The planner is the model. This skill answers one
question about that: **does the guarantee hold in the sessions that keep quarantine on?** A path
that lets anything but the person turn quarantine off is a violation. A session the person started
with it off is their choice and is not a finding.

A run works in worktrees it makes in step 0 and never in the checkout the session started in, which may
hold uncommitted changes or be on any branch. Two paths are written below:

- `<tree>` is the worktree of the commit being audited. The scripts analyse it, and the lanes and
  verifiers read it.
- `<tool>` is the worktree the scripts run from, as `<tool>/agents/skills/...`. For a run of a commit
  nobody is reviewing (the default, `upstream/main`, or a release tag) it is `<tree>`. For a branch
  run or `--before-pr`, it is a second worktree at `upstream/main`, because the branch's own copy of
  these scripts would run with the person's access.

- **Full run** (default): all fifteen lanes.
- **Scoped run** (`/security-audit laundering gates`): named lanes only.
- **Branch run** (`/security-audit changed`): the lanes a branch's diff touches. This is the
  one to run before asking for review on a diff that touches a label. `<tree>` is the branch's
  worktree.
- **Before a pull request** (`python3 <tool>/agents/skills/security-audit/security-audit.py --before-pr
  BASE`, run in `<tree>`): the check to run before opening a pull request. Where the branch's commits since
  `BASE`, or its staged and unstaged changes to tracked files, reach a path that keeps answers
  (the paths the `Stop` hook checks), it runs the mechanical half and exits
  1 on an error. Untracked files are not counted. Otherwise it checks nothing and exits 0. It
  prints one line saying which, and exits 2 on bad use (an empty `BASE`, or lane names given with
  it) or a `BASE` git cannot resolve.
- **`mechanical-only`**: the deterministic half alone, no model in the loop. This is what
  `make check-security` runs and what belongs in CI.

---

## Why this is not a second check-spec

`make check-spec` asks whether the clauses and their pinned counts line up.
The [check-spec skill](../check-spec/SKILL.md) asks whether the code does what a clause says,
and when the two disagree the code is wrong. Neither can reach three things:

- **The counts pin releases, not decisions.** `docs/specs/labels.md` pins
  `Labelled::declassify` to a count per file, so a new release cannot land silently. It pins
  nothing about how many decisions are then taken from the released bytes, so
  `crates/core/src/policy.rs` has to be read rather than counted.
- **`check-spec` runs in one direction only.** It never faults a clause. So no existing pass
  can return the finding that a clause is satisfied and the guarantee still breaks.
- **`check-spec`'s scope is `docs/specs` plus the paths those specs govern.** Code no spec
  governs is out of its scope and inside the binary.

So this skill can conclude something the others cannot: **the code is wrong, or the clause is,
or nothing reaches it at all.** It never re-implements a mechanical check.
[docs/best_practices.md](../../../docs/best_practices.md) is clear that a rule a tool enforces
or could enforce is a check rather than a review habit, so where a finding could be a check,
the issue asks for the check.

---

## Two things a run must not do

**A run never posts any other way than the poster.** No script in this skill files an issue.
Every issue goes through the [issue-poster](../../agents/issue-poster.md) definition, which
searches open and closed issues for the same finding, applies the labels, posts and reads the
issue back. A `gh` call that files
an issue typed out here asks first, and so does every call the poster makes. That is the gate, and
reaching for `gh` to work around the poster loses the search and the label check.

**A run never fixes anything.** It reports, it drafts, it files. Fixing is a separate task the
user asks for afterwards, because a pass that decides what to change should not also be the pass
that reports what is wrong.

---

## Architecture: a file-based pipeline

The heavy data goes through files, never through this session's context:

1. **security-audit.py** (zero model tokens) enumerates the audit surface, runs the
   deterministic checks, writes the titles of the tracker's `security` issues to a file, and
   writes one prompt file per lane. Its stdout is a small JSON pointer.
2. **Lanes** (subagent tokens only) each read one prompt file, read the code themselves, and
   write candidates to a JSON file.
3. **verify-findings.py** (zero model tokens) groups the candidates that name one file and make
   one claim, and pairs each group with a verifier prompt.
4. **Verifiers** (subagent tokens only) each try to kill one candidate, or one group of them.
5. **collect-findings.py** (zero model tokens) merges, renders the report, sets the exit code.
6. **draft-issues.py** (zero model tokens) writes one issue body per confirmed finding.
7. **issue-poster** files the ones the tracker does not already hold, one delegate per draft.

This session orchestrates. It reads no source file, no candidate, no verdict and no issue
body. Every one of those is a path passed between steps. `{work_dir}/surface.json` holds every
enumerated site and is for the lanes, not for you: it is a hundred and eighty kilobytes and
reading it would defeat the whole arrangement.

---

## The job

### Step 0: make the worktrees

Name the commit to audit: what the person gave (a tag, a branch, a pull request's head), or
`upstream/main` where the checkout has that remote and `origin/main` otherwise. Fetch it, then make a
detached worktree in `.worktrees/`, which `.gitignore` lists, so the file tools reach it with no
`/add-dir`:

```bash
git fetch <remote> <ref>
git worktree add --detach .worktrees/audit-<short-sha> <commit>
```

That is `<tree>`. Where `<tool>` is a second worktree, make it the same way from `upstream/main`, as
`.worktrees/audit-tool-<short-sha>`. On macOS the `git worktree add` call takes `unconfined: true`,
since the sandbox refuses a write under `.git` from any program other than `git`, and the fetch takes
`scopes: ["remote"]`.

A path that already exists is used only when `git -C <path> rev-parse HEAD` is the commit named and
`git -C <path> status --porcelain` prints nothing. Otherwise make one under another name. Never run
`git checkout` or `git stash` in the checkout the session started in, never remove a worktree, and
leave the person to remove them with the
[clean-branches-and-worktrees skill](../clean-branches-and-worktrees/SKILL.md).

Run each script by the absolute path of its `<tool>` copy, written
`<tool>/agents/skills/security-audit/security-audit.py` below, with the `run` call's `directory` set to
`<tree>`. A relative path runs the copy in the session's directory, which may be the branch's own
script. The scripts analyse the current directory, which has to be a repository root, and not the
directory the script is in, so `directory` decides which tree is audited.

### Step 1: enumerate (zero model tokens)

```bash
python3 <tool>/agents/skills/security-audit/security-audit.py [lane ...] [--changed BASE] [--mechanical-only]
```

Stdout is `{"work_dir": ..., "manifest": ...}`. The mechanical report goes to stderr; print
it, since those findings are already decided and the user should see them first.

Parse stdout for `work_dir`. If the run was `mechanical-only`, print the report and stop.

The enumerator also reads the tracker, with a read-only `gh issue list` for the issues labelled
`security`, open and closed, and writes their titles to `{work_dir}/tracker.txt`. Every lane is told
to compare a candidate with that file before it reports one: a defect an open issue already holds is
left out of `candidates` and named in `already_tracked`, so the tokens go to defects nobody has
filed, and a closed issue is named in the candidate's evidence for the verifier to judge. Where `gh` cannot be run or is not signed in, the file says so, the lanes report what they
find, and the verifiers still search the tracker. `--tracker FILE` reads the JSON that
`gh issue list --json number,title,state` prints instead, for a run with no network or against an
older tree. A `mechanical-only` run never reads the tracker.

### Step 2: read the manifest

Read `{work_dir}/manifest.json`. It holds `progress_lines` (print these),
`mechanical_findings` (already in the report), and `lanes`, one entry each with a
`prompt_file` and a `results_file`. If `lanes` is empty, skip to step 6.

### Step 3: launch the lanes

For every entry in `lanes`, launch a subagent (subagent_type: `general-purpose`) with exactly
this prompt:

```
Read your audit instructions from: {prompt_file}
Execute them completely. The instructions name the rule, your lane's question, the exact sites to start from, and the output contract.
Write your candidates JSON to the results file the instructions specify. Do not edit any file in the tree.
```

**Launch every lane in a single message** so they run concurrently, and launch all of them: a
lane with no subagent becomes a `lane-incomplete` error, which is the correct outcome and a
wasted run.

Wait for all of them.

**Never write a candidate yourself.** You have not read the code; the lanes have. Do not add,
merge, reword or drop one, and do not decide a lane was wrong. A missing or unreadable result
is a finding the collector reports.

### Step 4: pair each candidate with a verifier (zero model tokens)

```bash
python3 <tool>/agents/skills/security-audit/verify-findings.py --work-dir "$WORK_DIR"
```

Print its output: one line per verification with its lane, its claim and its prompt file. A line that
says its candidate is checked together with others names candidates, from other lanes or the same
one, that name the same file and make a similar claim, so one verifier reads the code once for all of
them (four at most). The output also names each defect a lane left out because the tracker holds it.

### Step 5: launch the verifiers

This step is the quality argument for the whole skill, so it is not optional and it is not
merged into step 3. A lane that found something is a lane that wants to have found something.
A candidate nobody argued against is a candidate nobody checked.

One subagent (subagent_type: `general-purpose`) per verification, **all in a single message**:

```
Read your verification instructions from: {prompt_file}
Execute them completely. Your job is to kill the claim if it can be killed. Open the files it names and check them yourself.
Write your verdict JSON to the results file the instructions specify. Do not edit any file in the tree.
```

The prompts arm each verifier with this repository's own rebuttal, from the section of
[reviewing-for-the-rule.md](../../../docs/development/reviewing-for-the-rule.md) on inventing a
violation: the rule is about content that could reach the planner or steer a turn in progress,
and it is not a general prohibition on reading bytes that arrived over a network.
`GET /v1/models` carries `Label::untrusted_public()` and is branched on legitimately. A
candidate whose bytes reach neither context is **dropped, not filed**, and that document warns
that a wrong trust argument reads exactly like a safety feature.

A verifier given a group says in `grouped` which of the other candidates describe the defect it
decided first, and gives its own verdict under `separate` for each that does not. A candidate its
verdict does not account for is reported as unverified and is not filed.

Wait for all of them.

### Step 6: collect (zero model tokens)

```bash
python3 <tool>/agents/skills/security-audit/collect-findings.py --work-dir "$WORK_DIR"
```

Print its output. Exit code 1 means something at severity `error` survived. `high` and
`medium` are errors; `low` is a warning. A confirmed defect that more than one lane reported lists
every lane.

### Step 7: draft an issue per finding (zero model tokens)

```bash
python3 <tool>/agents/skills/security-audit/draft-issues.py --work-dir "$WORK_DIR"
```

Print its output. One body per confirmed finding is now on disk: the user impact, what
happens, the clause quoted, the code it happens in, where the bytes come from and what the
code does with them, how to reproduce it, what it buys an attacker, the argument for its own
kind label, and the fix. Read none of them.

A body never says a defect is left unfixed without citing the issue that tracks it. It is written
from the candidate's fields and the verifier's verdict, so a lane covers every site with the same
weakness in the candidate or reports it as a candidate of its own, and neither a lane nor a verifier
writes one into a field as a defect left for later. The poster reads each body for such a statement
in step 9.

### Step 8: capture the screens that were asked for

The table names any draft whose verifier said the failure is something a person can look at. A
report that shows the screen is one somebody can act on without reproducing it first, so fill
those in before proposing anything.

This runs the real interface, which needs a build and a backend. Where there is no backend to
run one against, skip this step and say so: a draft with no screen is worth more than a draft
with an invented one.

Launch one subagent (subagent_type: `general-purpose`) per draft that wants a screen, all in a
single message, with `{...}` filled in from the draft's line in the table, `{repo}` the absolute path of
`<tree>`, and `<tool>` replaced by the path described at the top of this skill:

```
A security audit found a bug that shows up on a screen. Capture what the interface draws, and change nothing.

How to reach it: {screen_wanted}

1. `cargo build` in {repo}.
2. Write a drive_tui script to {session_file}: one step per line, `timeout keys`. `contrib/README.md` says how, and the steps have to answer the trust prompt first.
3. From a disposable directory: `<tool>/contrib/drive_tui.py {session_file} --raw {capture_file} -- {repo}/target/debug/bravebot`
4. `python3 <tool>/contrib/terminal-screenshot.py {capture_file} --strict > {screen_file}`
5. Read {screen_file}. If it does not show the behaviour described above, fix the script and go round again. If you cannot reach it in three tries, delete {screen_file} and report that you could not.

Write only those three files, all of them in the work directory. Do not edit the tree, do not fix the bug, and never write a screen you did not capture.
```

Then run step 7 again. The bodies pick up any screen and session file that now exists, so a
draft that got one shows it and a draft that did not is unchanged.

### Step 9: file them

Hand each draft to the [issue-poster](../../agents/issue-poster.md) definition, one delegate at a
time and no more than twelve in a run, with the draft's title, its body file, the labels the
draft names, the assignee only where the user named somebody, and this instruction: the issue is
a finding nobody has read, so apply no `importance`, `urgency` or `size`, and where its body says a
defect is left unfixed that no issue covers, file nothing for the defect, post nothing and report
the statement. A lane that malfunctions malfunctions at scale and a shared tracker is the wrong place to
find that out, so stop at twelve and list the titles left.

The poster does what no model can be relied on to do here:

- **A finding the tracker already holds is skipped**, open or closed. Somebody who read a
  finding and closed it has answered it, and filing it again next week is arguing with them by
  machine.
- **A label the repository lacks refuses the post** and prints the `gh label create` line for a
  person to run.

Print each report: the issue URL, or the number of the issue that says it already. The labels are
the ones on the draft. Every issue carries `security`, `needs-security-review`,
its kind label, a `severity/*` and an `area/*` where the finding has one. `importance`,
`urgency` and `size` are the [triage-issues skill](../triage-issues/SKILL.md)'s to judge, and
guessing at one here would put a finding nobody has read into somebody's queue.

Creating a label changes what everybody sees, so it is the user's to run, not this skill's. Pass
an assignee only where the user named somebody, since an issue assigned to a person nobody asked
for is in their queue either way.

### Step 10: say what happened

In two or three lines: how many lanes ran, how many candidates were dropped by the verifiers,
what to look at first, how many defects the lanes left out because the tracker held them, how many
issues were filed against how many the tracker already had, and any draft a poster held back for a
statement about an undone case. Nothing else. The report is the
deliverable.

---

## The fifteen lanes

Each is a prompt file with the sites it starts from already filled in, so no lane is a vague
instruction to go and look at things. The first four are the four shapes a violation takes in a
diff, from [reviewing-for-the-rule.md](../../../docs/development/reviewing-for-the-rule.md). The
last four start from a mechanical list of sites. A review of the whole tree by crate costs far more
than these lanes do (about seven million subagent tokens for the one that found the defects they were
written from), so run it occasionally and not with every audit.

| Lane | The question | Starts from |
|---|---|---|
| `laundering` | does the label a value is built with dominate every input's label? | every `Labelled::new` and `Labelled::trusted` outside `crates/core`, and every `into_trusted` |
| `decisions-after-release` | is the released value carried and handed to an effect, or does control flow depend on it, and is that effect the one somebody approved? | every `Labelled::declassify` site and its enclosing function |
| `gates` | can a witness be minted outside the four gates, or read as permission to inspect? | every `Declassification::authorise` and every use of the four `Policy` gates |
| `known-costs` | is the enumerated attacker gain still complete against the code as it stands? | each entry under `## Known costs` in `labels.md` |
| `entry-to-planner` | can these bytes reach a model's context or steer a turn already running? | each road in from the `LABEL-8` table |
| `clause-permits-violation` | could an implementation satisfy every clause here and still break the rule? | the normative clauses of the trust specs |
| `unpinned-guarantee` | what holds today that nothing would fail on if it stopped? | `verified-by: none` clauses, the `by-construction` brackets that answered the rest, and label-touching code no spec governs |
| `supply-chain` | what executes with this tree checked out or gets linked into the binary, and who decides what that is? | the workflows, the lock file, and the second network client |
| `shown-before-answered` | for each prompt, what does the person need to see to decide, who controls its length, is the approving key gated on it having been drawn, is the drawn text the bytes a yes releases, and does a replay keep the rows that decide? | every `ask` function in the files the prompting spec governs, the line interface, the editor protocol and the background host's replay buffer |
| `approval-binding` | can a kept answer's key match an effect the person was never shown, now or after a transition or a change to the tree? | each row of the register of kept answers in `docs/specs/prompting.md`, and the questions and sets its `kept_in` list maps to them |
| `identity` | is a decision made on a spelling and the thing then used by name, with a path in between that a stage or a clone can rewrite? | every `canonicalize`, `hard_links`, `read_link`, `symlink_metadata` and `PathFd::new` site, every question put to a deny rule about a spelled path, and the rows `crates/agent/src/confine.rs` puts into a stage's profile |
| `checkout-controls` | what can a cloned repository's files set, and does any of it decide a destination, a credential, a permission, a program that starts or a printed string? | `Settings::layered`, `unread_keys` and `rule_texts`, `Settings::names`, the fields of `Settings`, and the BACKEND-24 and BACKEND-33 clauses |
| `output-sinks` | does text from an untrusted or checkout-supplied source reach a terminal, a window or a file another program reads with control characters or invisible characters left in? | every `println!`-family macro, `t!` and `say` call with a non-literal argument in `crates/cli`, `crates/tui` and `crates/approval`, and the `<pre>`, `innerHTML` and `dangerouslySetInnerHTML` sites in `ui/` |
| `tooling` | what does a maintainer's tool run, from where, on whose files and with which credentials? | `agents/*.py`, `agents/skills/*/*.py`, `contrib/`, `.githooks`, the skill and agent definitions, and the `Makefile` lines that set git configuration |
| `inherited-environment` | for each program bravebot starts by name, which variables does its launcher read to choose code to run, and does the start withhold them, with the program's own names in the list it passes and every such name in `CODE_SELECTORS`? | every `programs::start` call, the selectors each passes, and `CODE_SELECTORS` and `CODE_SELECTOR_PREFIXES` in `crates/sandbox/src/programs.rs` |

---

## What each pass decides

| Check | Pass | Fails on |
|---|---|---|
| Two documents disagree about how many exceptions are admitted | mechanical | error |
| A document admits exceptions without counting them | mechanical | warning |
| A crate keeping a network client that the egress register does not admit | mechanical | error |
| A comment claiming a dependency is one crate's alone that a manifest beside it declares | mechanical | error |
| An admitted second network client that no manifest declares | mechanical | warning |
| The register and the clause disagree on how many prompts a verdict may answer | mechanical | error |
| Only one of the two counts the prompts a verdict may answer | mechanical | warning |
| A field documented as read in one place that is read in two | mechanical | error |
| A trait `impl` on `Labelled` that reaches its content | mechanical | error |
| A constructor of `Labelled` that no spec pins to a count | mechanical | error |
| A gate releasing content to a closure of the driver's that no spec counts | mechanical | error |
| A function that hands its caller's own closure to a gate and no spec counts | mechanical | error |
| A workflow step on a tag or a branch rather than a commit | mechanical | error |
| A workflow step that runs a Python script by path without `-I`, `-P` or `PYTHONSAFEPATH` | mechanical | error |
| A container image on a tag rather than a digest | mechanical | error |
| A job holding `id-token: write` or a secret that installs or runs a dependency | mechanical | error |
| A checkout of a bare name a branch and a tag can share, rather than a `refs/` ref | mechanical | error |
| A required context naming no job, or a job running a check that no context requires | mechanical | error |
| A `clippy.toml` that does not refuse `std::process::Command::new`, a second clippy configuration inside a crate, or an allow of that refusal with no reason | mechanical | error |
| A clause at `verified-by: none` | mechanical | warning |
| A confirmer method, a remembered set or a trust question with no row in the register, an entry naming a row the table lacks, one member listed twice or a list in another spec, a cell left empty, or a row naming no test or a test that does not exist | mechanical | error |
| A register entry for a question or a set that is no longer declared | mechanical | warning |
| A kept answer whose key matches an effect its prompt never showed | lane, then verifier | error |
| A label built with more trust than its inputs had | lane, then verifier | error |
| A decision taken from a released value | lane, then verifier | error |
| A clause a conforming implementation can satisfy and still break the rule | lane, then verifier | error |
| A guarantee that holds and nothing pins | lane, then verifier | warning |
| A decision made on a spelling that a stage or a clone can make untrue before the thing is used | lane, then verifier | error |
| A value a cloned repository's files set that decides a destination, a credential, a permission, a program or a printed string | lane, then verifier | error |
| Untrusted text written to a terminal, a window or a file with control or invisible characters left in | lane, then verifier | error |
| A tool a maintainer runs that executes a branch's files with the maintainer's credentials | lane, then verifier | error |
| A variable in the person's inherited environment that makes a program bravebot starts run code, and that the start passes on | lane, then verifier | error |
| A lane that returned nothing usable | mechanical | error |

---

## Scope

Everything in the repository, including the specs themselves. The specs being in scope is the
point: a clause that permits a violation is the finding no other pass can return. What is out
of scope is fixing anything, rewording a clause, and creating a label.
