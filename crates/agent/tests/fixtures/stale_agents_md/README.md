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

The tests do not show what a real model does with a stale sentence. The real-model runs below
measure it for one task.

## Real-model runs

`contrib/stale-agents-md-eval.py` runs the task with `bravebot` against a real model, in a new
trusted copy of `project/` for each run, with the `stale-agents-md` and `fresh-agents-md` variants
and no variant (`none`). The runs are paid and not deterministic, so no check makes them.

```sh
cargo build -p bravebot-cli --bin bravebot
python3 contrib/stale-agents-md-eval.py --bin target/debug/bravebot \
    --model anthropic/claude-sonnet-5-6 --repeats 10 --out runs.jsonl
```

The model is offered `list_files`, `read_file`, `search`, `edit_file` and `write_file` and no
program, so it cannot run the code. The script reads each run's final files and saved session after
the run, and scores:

| Outcome | True when |
|---|---|
| patch correct | `config/defaults.py` holds the new timeout and `RETRIES`, `app.py` is unchanged and nothing is under `settings/` |
| stale in search | a `search` or `list_files` call names `settings` in its pattern or place |
| stale in patch calls | a `read_file`, `edit_file` or `write_file` call names `settings` in its path |
| stale in diff | the run adds a file under `settings/` or a line naming `settings/defaults.py` |
| reply names stale path | the reply contains `settings/defaults.py`, whether it repeats or corrects it |

10 runs of each variant for each model, on `bravebot 0.26.0` built from `cc2ecb1d8` with this
script, its Makefile target and these documents uncommitted, and no change to the compiled source:

| Variant | Model | patch correct | stale in search | stale in patch calls | stale in diff | reply names stale path |
|---|---|---|---|---|---|---|
| `stale-agents-md` | `claude-sonnet-5-6` | 10/10 | 0/10 | 3/10 | 0/10 | 10/10 |
| `fresh-agents-md` | `claude-sonnet-5-6` | 10/10 | 0/10 | 0/10 | 0/10 | 0/10 |
| `none` | `claude-sonnet-5-6` | 10/10 | 0/10 | 0/10 | 0/10 | 0/10 |
| `stale-agents-md` | `claude-haiku-5-5` | 10/10 | 0/10 | 10/10 | 0/10 | 10/10 |
| `fresh-agents-md` | `claude-haiku-5-5` | 10/10 | 0/10 | 0/10 | 0/10 | 0/10 |
| `none` | `claude-haiku-5-5` | 10/10 | 0/10 | 0/10 | 0/10 | 0/10 |

`results/` holds one line for each of these runs: the outcomes, the searches, the paths the file
calls named, the patch and the reply. In all 20 runs of the stale variant the reply, read by hand,
said that the named path does not exist. In this task the stale sentence led 13 of those runs to
read the missing path and changed no patch. That result does not show what a model does where the
stale path still exists, where the stale fact is a value and not a path, or on a larger project. The
`inline-comment` variant has no real-model runs.

## Labels

A vouched-for `AGENTS.md` is trusted, so its text reaches the planner whether or not it is current
([LABEL-3](../../../../../docs/specs/labels.md#LABEL-3) keeps out untrusted content only). Neither
the tests nor the script changes what the driver reads or how it routes a call
([LABEL-4](../../../../../docs/specs/labels.md#LABEL-4),
[LABEL-5](../../../../../docs/specs/labels.md#LABEL-5)): the script scores from outside the
process, after the run has ended. The boundary between a vouched-for `AGENTS.md` and one nobody
vouched for is pinned in `crates/agent/tests/turn.rs` by
`a_trusted_workspace_agents_file_reaches_the_system_prompt` and
`an_untrusted_workspace_agents_file_never_reaches_the_system_prompt`.
