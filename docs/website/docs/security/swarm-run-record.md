---
sidebar_position: 3.5
title: The swarm run record
description: The file a swarm run writes for each delegate's context labels, requests, token counts and answers, what it never holds, and how to replay its answers with BRAVEBOT_SWARM_REPLAY.
---

# The swarm run record

The [audit trail](audit-trail.md) records a planner request's usage and has no entry for a delegate's
requests. A run with [`swarm`](../customize/configuration.md#swarm) on also writes a record of what each
delegate was sent, what it cost and what it answered. You can compare two runs of the same team with
it, or replay the answers to test a change with fixed delegate output.

## Turning it on

There is nothing to turn on. Every run with `swarm` on that starts delegates writes a record, and so
does every run made with `--organization`. No other run writes one, and neither does an
[incognito](../using/incognito.md) session, which also does not make the directory.

## Where it is

```
<state directory>/swarm-runs/<unix seconds>-<16 hex>.jsonl
```

One file for each run. Every delegate of the run, including a delegate's own delegates, writes to
that one file. The file has mode 0600 in a directory of mode 0700, so only you can read it.

## What it holds

One JSON object per line, each with `"v":1` and `at_ms`, the whole milliseconds from the start of the
turn that ran the swarm to the moment the line was written. A `workers` line is the exception: its
`at_ms` is when the count rose, and the line is written at the delegate's next request, so its `at_ms`
can be lower than that of the lines above it. New keys may be added to version 1, so
read a line by the keys you need.

| Line | Keys |
|---|---|
| `organization` | `organization` (the name). Written once, first, by a run made with `--organization` |
| `workers` | `workers` (the most delegates running at once so far, nested ones included). Written when that number rises, with the time it rose. The largest is the size of the run |
| `delegate` | `delegate` (the number, such as `d1`), `definition`, `model`, `effort`. Written once before the delegate's first request |
| `context` | `delegate`, `round`, `label`, `messages`. Written before each request. The label is the lowest label of everything put in the delegate's context so far |
| `request` | `delegate`, `round`, `purpose` (`planner` for a round reply, otherwise `compaction`, `processor`, `check`, `server`, `advisor` or `image`), `outcome` (`answered` or `failed`), `tokens`, `input_tokens`, `output_tokens`, and for a round reply `provider` and `model`. A request whose service stated no usage has none of the three counts, and a service states usage only where it gives both the prompt and the completion count or the counts it gives fix both. A Gemini reply that ended or is whole and holds the prompt count reads a missing completion count as an omitted zero, and an image reply that holds a total with one of the two counts derives the other. A sum of requests is stated only where every request in it was stated |
| `answer` | `delegate`, `round`, `label`, `text`, `tool_calls`, `reference`, `calls` |

```sh
jq -c 'select(.kind == "request") | [.delegate, .round, .tokens]' "<state directory>"/swarm-runs/*.jsonl
```

The state directory is the one bravebot keeps its other state in, and `BRAVEBOT_HOME` moves it. The planner's own requests are in the file only for a run made with
`--organization`.

A run made with [`--organization`](../reference/cli.md#--organization-name) writes a record even
when swarm mode is off and it starts no delegate. The record also holds the organization's name and
what the run itself spent, under `planner`.

## Confirming a record

The run writes the record alone and never changes it. What you decide about it, the task, the
milestone, the revision, whether the run finished and when you confirmed the milestone, is written
by `bravebot stats confirm` to `<name>.confirm.json` beside the record. The command writes only the
words you typed. `bravebot stats compare` reads the record and that file to set runs of different
swarm sizes side by side. See [`stats compare`](../reference/cli.md#stats-compare).

## What it never holds

The words and the tool calls of an answer are written only when the answer is trusted. An answer
that is not trusted has its label, the number of tool calls and the reference (such as `ref:0`) of
the quarantined content, and no words. The file holds no prompt text, no file contents and no
settings.

## Replaying a record

```sh
BRAVEBOT_SWARM_REPLAY="<state directory>/swarm-runs/1766500000-0123456789abcdef.jsonl" bravebot "…"
```

With the variable set to the absolute path of a record (a relative path or an empty value turns replay off):

- The record must be a regular file inside `<state directory>/swarm-runs`, the directory bravebot
  writes records to. A file anywhere else, a link out of that directory, a directory or a pipe is
  refused: each delegate ends with a message that the record named by `BRAVEBOT_SWARM_REPLAY`
  could not be used, and no request is sent. To replay a record you kept elsewhere, copy it into
  `swarm-runs`. Whoever can write the state directory is treated as you, as for the rest of the
  state directory.
- The planner still calls its model, so it can start the same delegates or others.
- The replay is taken together with the run's own record, so it does nothing where that record is
  not made: in an [incognito session](../using/incognito.md), where `swarm` is off, and where the
  state directory cannot hold the file. The delegates of such a run call their model as they do
  without the variable.
- No model request is sent for a delegate. Each delegate takes its recorded answers in order, by
  its number.
- A replayed answer carries the label the kernel computes from the delegate's own context, and
  never a better one than the record stored.
- A delegate that asks for more answers than the record holds ends with a refusal.
- The file is read as data. Nothing in it is taken as an instruction from you.
- The replayed run writes a record of its own.

There is no setting or flag for replay, and no permission mode changes it. The variable is read from
the environment only.

## Limits

- An answer that was not trusted has no words in the record, so it replays as an empty answer with
  its label. A run whose delegates read untrusted content replays its counts and labels and not its
  results.
- The record holds one label for a delegate's whole context so far, not one for each message.
- A failed write to the record is noted once in the trail and does not stop the run.
- A replay matches answers to delegates by number and order. If the planner starts delegates in a
  different order, the answers go to different tasks.
