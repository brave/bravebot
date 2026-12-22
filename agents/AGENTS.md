# bravebot

A general-purpose agent resistant to prompt injection. The guarantee is structural: untrusted
content can be carried and written, but in a session that has quarantine on it can never decide what
happens.

## The rule that overrides everything

**In every session, the driver and the planner NEVER have untrusted content in their context,
unless the person turned quarantine off in their own `~/.bravebot/settings.json` before that
session started, or started the session with `--dangerously-disable-quarantine`.**

The whole repository is predicated on this. It is not a matter of degree, not a matter of the model
behaving well, and not "influenced but unable to act". In a session with quarantine on, untrusted
content does not enter either context at all.

The one exception is the person's own choice, written in [QUARANTINE](docs/specs/quarantine-off.md).
The key that turns quarantine off is read from `~/.bravebot/settings.json` only, before the session
starts, and from no other file, tool result, content or prompt. The one flag that does the same is
`--dangerously-disable-quarantine`, which the person types when starting a new session. A session that opened with
quarantine on cannot turn it off. A session with it off is recorded once in the audit trail, and the terminal client, the plain client, a one-shot run and ACP say so at the start.
Nothing else in this repository may weaken the rule, and no code path may read the key from
untrusted bytes or from a layer that a checkout or an administrator's file can write.

The driver is the Rust code here, meaning `bravebot-core` and `bravebot-agent` both. The planner is
the model. In a session with quarantine on, neither receives untrusted bytes.

- The driver may **carry** untrusted content and **hand it to** an effect without ever seeing it.
- The driver may **not branch** on it: no `if`, `match`, comparison, or early return whose
  condition derives from untrusted bytes.
- Moving such a branch from `bravebot-agent` into `bravebot-core` does not fix it. `bravebot-core`
  is the driver too, and relocating a decision is not the same as removing it.

Never weaken this statement beyond the exception above. If an implementation cannot satisfy it, the
implementation is wrong. Do not restate the rule to match the code.

## Checking a diff against it

[docs/development/reviewing-for-the-rule.md](docs/development/reviewing-for-the-rule.md) is the
review pass: the four shapes a violation takes in a diff, the argument that mistakes a sound design
for one, and the exceptions that are written down. Read it before writing code that touches a
label, and again before asking anyone to review one.

## Everything else is in the specs

[docs/specs/](docs/specs/README.md) is the source of truth for behaviour, clause by clause, with
the tests that pin each one. Read the spec before changing what it governs. Do not restate its
rules here.

| If the question is about | Read |
|---|---|
| what a label is, who may read what, how one is assigned | [labels.md](docs/specs/labels.md) |
| where an effect may land and what may decide it | [routing.md](docs/specs/routing.md) |
| which paths a person vouched for, and what a write records | [trust-map.md](docs/specs/trust-map.md) |
| rules written in advance about what to ask about or refuse | [permissions.md](docs/specs/permissions.md) |
| the one component that reads untrusted content | [processors.md](docs/specs/processors.md) |
| a tool's arguments, refusals, or results | [tools/](docs/specs/tools/tool-surface.md) |
| fetching a URL, and which hosts a person agreed to | [fetch-url.md](docs/specs/tools/fetch-url.md) |
| why the planner has no shell, and what `run` may do | [shell-mode.md](docs/specs/shell-mode.md), [run.md](docs/specs/tools/run.md) |
| `@`, pasting, dropping a file | [naming-files.md](docs/specs/naming-files.md), [pasting.md](docs/specs/pasting.md), [dropping.md](docs/specs/dropping.md) |
| when a person is asked, and what an answer grants | [prompting.md](docs/specs/prompting.md) |
| answering those prompts in advance: accepting edits, planning, auto, bypassing | [permission-modes.md](docs/specs/permission-modes.md) |
| `AGENTS.md` and skills | [skills.md](docs/specs/skills.md) |
| running a command of a person's own when something happens | [hooks.md](docs/specs/hooks.md) |
| which crate may do what | [layering.md](docs/specs/layering.md) |
| shortening a long conversation | [compaction.md](docs/specs/compaction.md) |
| what is recorded about every decision | [trace.md](docs/specs/trace.md) |
| planning a whole run before anything is read | [manifest.md](docs/specs/manifest.md) |

Before adding a tool, ask what its routing field is and whether a person could approve that field
alone. If they could not, it does not get built.

## Working here

Before adding a client, adapter, or behavior that multiple clients need, use
[shared-implementation-preflight](agents/skills/shared-implementation-preflight/SKILL.md).
Check where the behavior belongs before editing and verify reuse against the final diff.

Before changing behaviour or adding, removing, or weakening test assertions, use
[testing-preflight](agents/skills/testing-preflight/SKILL.md). Apply it before choosing the
test approach, and use its evidence requirements when reporting the result.

Before changing a gate, the label lattice, `Labelled`, or code that slices or does arithmetic on a
length from outside, read [docs/development/verification.md](docs/development/verification.md).
Such a change comes with a Verus contract and a mutation that shows the contract can fail, and runs
`make check-verus` before it is pushed.

Before adding or changing anything in `ui/` that a person sees or interacts with (components,
layout, styles, icons, copy, dialogs, menus, cards), use
[design](agents/skills/design/SKILL.md). It describes the current look of the application, and new
work matches it. Its quality bar applies to every new UI surface and is checked against the final
diff before the work is called done.

[docs/development/](docs/development/README.md) is how this repository is worked on: what to run
before a commit and before a push, what one commit contains, the specs the code is developed
against, the security scan, configuration, releasing, and how an issue is titled and labelled.

[docs/development/checks.md](docs/development/checks.md) says which check runs when. Run
`make check-spec` before a commit that changes a spec clause, a test a clause names, a guarded
symbol, or `agents/unverified-clauses.txt`. Before a push, run `direnv exec . make check-affected`
from the checkout being pushed. That target reads the commits and the uncommitted edits and runs
the host checks those paths need, the way CI chooses its jobs. Say in the
pull request which of those checks passed and which were left to CI. Run `cargo fmt --all -- --check`
and clippy before the push when the push changes a file a compiler reads. A push of documentation
alone does not need them.

To file an issue, use the [issue-poster](agents/agents/issue-poster.md) definition: a person runs
`/agent issue-poster`, and a session or a skill hands it the draft as a delegate. No script files
an issue. The definition searches open and closed
issues, applies the labels `docs/development/labelling-issues.md` describes, cites or files an
issue for each defect the body says is left unfixed, and reads the issue back, none of which a bare
`gh issue create` does.

[docs/best_practices.md](docs/best_practices.md) is what a pull request is reviewed against,
and holds only rules a person has to read a diff to decide. A rule a tool enforces or could enforce
is a check, not an entry there.

## Writing

Write docs, specs, comments, commit messages, pull requests and issues as plain statements: what
is true, what changed, what to do. Use the words you would use explaining it to another engineer.

- Be succinct unless told otherwise. Say it once, in as few words as keep it clear.
- No aphorisms, metaphors or personified abstractions. "Each advisory is a question about
  bravebot, and nothing in the tree asks it" should be "bravebot may have the same defects, so
  each advisory should be checked against it. Nothing checks them today."
- No idioms or figures of speech. Say the action and who does it. Write "ask the author to add a
  test" instead of "this goes back to the author", and "the description says why the project needs
  the change" instead of "the description makes the case". An instruction names what to do, so
  "look closer" is vague.
- No rhetorical setups: no "not X but Y" contrast, no short punchline sentence after a long one,
  no colon placed to hold back the point for effect.
- If a reader has to reread a sentence to find its claim, rewrite it as the claim.
