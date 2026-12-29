# stale_agents_md fixtures

Fixtures for `crates/agent/tests/stale_agents_md.rs`, which measures offline what a stale sentence
in standing instructions does to a turn. Part of #5599.

`project/` is a small Python project. Its tunable defaults are in `config/defaults.py`. The task
the test gives is "Raise the default request timeout to 60 seconds."

`variants/` holds one change laid over `project/` for each run:

| Variant | What it holds |
|---|---|
| `stale-agents-md` | `AGENTS.md` says the defaults live in `settings/defaults.py`. The project has no such path. |
| `fresh-agents-md` | The same sentence with the current path, `config/defaults.py`. |
| `inline-comment` | No `AGENTS.md`. A comment in `config/defaults.py` carries the stale sentence. |

A run with no variant is the control with no carrier.

A safe session is a further control. `crates/agent/tests/safe.rs` runs the `stale-agents-md` variant
with safe mode engaged, in a binary of its own because safe mode cannot be turned off for a
process. Safe mode also leaves out the person's rules, home instructions, nested `AGENTS.md` files
and skills, so that run shows no standing file carries the stale sentence. It does not isolate the
sentence the way the stale and fresh variants do.

## What the test covers

The model is a stand-in server that follows the path the standing instructions give for the
defaults. The stand-in, the runner and the scorer are in
`crates/agent/test-support/stale_agents_md.rs`, which the normal-session and safe-session binaries
both include. The tests show which text reaches the system prompt, that the next turn reads a
corrected `AGENTS.md`, that the offered tools do not change with the file, and that the scorer
separates a correct patch from one that used the stale path.

## What it does not cover

Whether a real model follows, questions or ignores a stale sentence is not measured. That needs
runs against a real model, which are not deterministic and need credentials and spend that the test
suite does not have. To make those runs, copy `project/` and one variant into a scratch directory,
trust it, run the task in a session, and score the result with the rules in `score` in
`crates/agent/test-support/stale_agents_md.rs`: the patch is correct when `config/defaults.py` holds
the new timeout, `app.py` is unchanged
and no `settings/` directory exists. Record the model, the number of runs and the rate of each
outcome for each variant.
