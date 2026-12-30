---
sidebar_position: 6.5
title: The TypeScript and Python SDKs
description: Run bravebot from a Node or Python program, read its events, and answer its questions by position.
---

# The TypeScript and Python SDKs

`packages/sdk` is a TypeScript library and `packages/sdk-python` is a Python one. Each starts the
`bravebot` command line and reads what it
writes. It is a thin wrapper over [`--json-stream`](../reference/cli.md#--json-stream) and
[`--input-format lines`](../reference/cli.md#--input-format-lines), so it can do what a person
typing those flags can do and nothing more. Both are in the repository, and neither is published
to npm or PyPI. The examples up to [Python](#python) are TypeScript, and the rules they describe
hold for both.

```ts
import { run, startSession } from '@brave/bravebot-sdk'

const { events, result } = await run('summarise what src/ does', { cwd: '/path/to/project' })
console.log(result.status, result.reply)
```

The library is not published, so a program uses it from a checkout. Build it once from a checkout of
this repository and add it to the program as a local dependency. It starts the `bravebot` that is on
the `PATH`, or the one named by the `command` option, so no build of bravebot is needed here.

```sh
pnpm --dir /path/to/bravebot/packages/sdk install --frozen-lockfile --ignore-scripts
pnpm --dir /path/to/bravebot/packages/sdk run build
pnpm add /path/to/bravebot/packages/sdk
```

`run` resolves with the events a run wrote and the result object that ended it. A run that ended
badly still resolves: `result.status`, `result.reason` and `result.refusals[].principle` say how,
and are fixed names a program can branch on. It rejects only when there is no result, such as when
the command cannot be started, the run is aborted, or a callback you gave throws. `stream` gives each event as it is written, and then the result once the process has ended with nothing written after it.

## A conversation

```ts
const session = startSession({ cwd: '/path/to/project' })
const first = await session.prompt('review the diff')
const second = await session.prompt('now fix what you found')
await session.close()
```

A session is one process with `--input-format lines`. Each `prompt` is a turn over the conversation
the last one left, and `stop` ends it. `nextTurn` gives turns in the order they end. `steer` reaches
the turn that is running only when the session was started with `trustInputLines`. Without it the
command line queues the text of a steer as a turn of its own, as it does a prompt, so `nextTurn`
gives that turn after the one that was running.

The command line decides whether a line is acceptable, an empty prompt for example. It writes an
`input_refused` event for the line, and `prompt` rejects with an `InputRefusedError` that names the
line and the reason. The session stays usable. A prompt whose line is refused leaves the result of any
earlier turn for `nextTurn`, including one that ended before the refusal arrived.

## Questions

```ts
const session = startSession({
  onQuestion: (event) => event.questions.map(() => [0]), // pick the first choice of each
})
```

A question the agent asks arrives as a `question` event, and the handler returns positions among its
choices: one array for each question, and an empty array to decline. There is no handler that
approves a write, a command or a fetch, and the command line refuses one that would ask.

Two costs of answering by position hold for a session. A later turn cannot work on a reference an
earlier turn made, since each turn is its own task. The agent is told that the user chose a position,
including when the program picked it.

## Whose words the lines are

The text of a prompt is a program's words. Unless the session is started with `trustInputLines`, the
agent is given a reference to the text and never the words, as it is for piped input. Pass
`trustInputLines: true` only when the lines are the words of the person who started the program.

Without it, a prompt is a turn with no prompt of its own, and the agent is given a reference to the
words, and the turn sends no empty message. A program that needs the agent to read its words passes
`trustInputLines`.

## What it does not offer

Options are a closed list, one for each flag the library passes. The library refuses any other
name, and a value that begins with `-` (a one-shot prompt included), before it starts anything. A
session prompt or steer is a JSON line that the command line never reads as a flag. The library has no option for
`--dangerously-skip-permissions`, `--accept-edits`, `--trust-workspace`, `--add-dir` or
`--settings`, and nothing that writes the trust map or vouches for a path.

The `reply`, `message` and a call's `target` are text that can come from outside the run. Treat them
as data to show or store, and do not run them or put them in a command.

No callback receives the content of a file, a fetched page or a tool result. `onEvent`, `onQuestion`,
`onError` and `onStderr` receive what the command line wrote, and the words of a prompt sent without
`trustInputLines` are never passed back to them.

## Python

`bravebot_sdk` needs Python 3.9 or later and nothing outside the standard library. It has no
packaging manifest, so put its directory on the module path of a checkout:

```sh
PYTHONPATH=/path/to/bravebot/packages/sdk-python python3 program.py
```

```python
from bravebot_sdk import run, start_session

turn = run("summarise what src/ does", cwd="/path/to/project")
print(turn.result["status"], turn.result["reply"])

with start_session(cwd="/path/to/project") as session:
    first = session.prompt("review the diff")
    second = session.prompt("now fix what you found")
```

The options are the same, in snake case: `trust_input_lines`, `answer_shapes`, `max_rounds`,
`on_question`. An event and a result are dictionaries holding what the command line wrote. `abort`
is a `threading.Event`, and the errors are `ArgumentError`, `ProtocolError`, `InputRefusedError`
and `ProcessError`.

The library is synchronous and has no `asyncio` form. It reads the output as it arrives and holds it in
memory. It handles it, and calls your
callbacks, only while you are inside `run`, the iterator of `stream`, `prompt`, `next_turn` or
`close`, and on the thread that called it. `send`, `steer`, `stop`, `answer` and `kill` may be
called from a callback or from another thread. Leaving a `with` block closes the session and waits
for its turns, and leaving it on an exception stops the process.

```python
session = start_session(on_question=lambda event: [[0] for _ in event["questions"]])
```

To build and test the libraries as a contributor, run `make check-sdk` from the repository root,
which also builds `bravebot`. The behaviour is
specified in [the SDK spec](https://github.com/brave/bravebot/blob/main/docs/specs/sdk.md).
