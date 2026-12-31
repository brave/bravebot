---
sidebar_position: 10
title: Recipes
description: Save a plan as a file in your state directory and run it again with new inputs, with no planning call and the same approval as a planned run.
---

# Recipes

A recipe is a plan you write once and run again. It runs the way
[plan first, then execute](manifest-mode.md) does, except that the steps come from your file and no
model is asked to plan.

Save it as `~/.bravebot/recipes/<name>.json`. The name uses lower-case letters, digits and `-`.

```json
{
  "description": "Fix the spelling of one note",
  "inputs": {"note": {"type": "file"}},
  "steps": [
    {"capability": "FILE_READ", "args": {"path": "{{note}}", "out_slot": "note"}},
    {"capability": "TRANSFORM",
     "args": {"reads": ["note"], "instruction": "Fix the spelling.", "out_slot": "fixed"}},
    {"capability": "FILE_WRITE", "args": {"path": "{{note}}", "from_slot": "fixed"}}
  ]
}
```

Run it from the project the files are in:

```bash
bravebot --recipe tidy note=notes/today.md
```

You are shown every step, with your values filled in, and nothing runs until you approve it. The one
exception is `--dangerously-skip-permissions`, which approves the plan without showing it to you.

- Each input is given as `name=value`. All declared inputs are required and no others are accepted.
- A `file` input is a relative path to a file inside the project. A `string` input is any text.
- `{{name}}` inside a step's value is replaced by the input. A value cannot add a step or an argument.
- A recipe holds at most 50 steps, counting those inside blocks, and is checked like a planned run.
- Input piped to `-p`, `--file` and `--session-ref` are refused with `--recipe`.

## From inside a session

In the terminal client, `/workflow run tidy note=notes.md` runs the same recipe. A value that holds a
space goes in double quotes, as in `note="my notes.md"`. It asks you for any input the line leaves
out. `/workflow run` with no name, or with a name you have no recipe for, lists your recipes.

## Steps that run side by side

A `parallel` entry holds up to 8 branches, each a list of steps, and runs up to `atOnce` of them
together (4 when you leave it out):

```json
{"parallel": {"join": "all", "atOnce": 2, "branches": [
  [{"capability": "FILE_READ", "args": {"path": "a.md", "out_slot": "a"}}],
  [{"capability": "FILE_READ", "args": {"path": "b.md", "out_slot": "b"}}]
]}}
```

With `"join": "all"` the first failure stops the run. With `"join": "allSettled"` every branch runs,
and a later `TRANSFORM` or `ANSWER` is told which results are missing. A branch can read, list,
search and transform. It cannot write.

## Steps that run again

A `repeat` entry runs its steps again until a file exists, at most `max` times (up to 10):

```json
{"repeat": {"max": 5, "until": {"fileExists": "build/done"}, "steps": [
  {"capability": "FILE_READ", "args": {"path": "status.md", "out_slot": "status"}}
]}}
```

The file is the only thing that stops it early. Nothing a model or a step says does. If the file is
still missing after `max` passes, the run fails. Leave `until` out to run exactly `max` times. You
approve the whole plan once, and each write is checked on every pass.

Recipes are read only from your state directory. A project cannot supply one, the agent's file tools
cannot read or write that directory, and a recipe is not run when it is reached through the project,
for example when you start in your home directory.
