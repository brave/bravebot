---
sidebar_position: 8
title: Memory
description: Persistent planner rules and recalled facts, their storage under ~/.bravebot, inspection with /memory and behavior in incognito sessions.
---

# Memory

Bravebot keeps two kinds of thing for you across sessions, and treats them differently on purpose.

- **Rules** are instructions. Every rule is loaded in full, every turn, and is never dropped to save
  tokens or ranked against anything.
- **Facts** are things worth knowing. They are looked up when a question calls for one, and the few that
  match your prompt closely are put in front of the planner as background, not as instructions.

Both live under `~/.bravebot`, so both are trusted for sitting there, and neither is ever written from
content nobody vouched for.

## Rules

A rule comes from one of three layers, read in this order:

| Layer | File | Applies to |
|---|---|---|
| home | `~/.bravebot/AGENTS.md` | every project |
| per project | `~/.bravebot/projects/<id>/rules.md` | the project you are in |
| project | the project's own `AGENTS.md` | that project |

Where your file and the project's disagree, the project's wins, and the system prompt says so. The
project is named by its origin once you have vouched for the workspace, and by its path before. See
[Instructions](instructions.md) for how the files are found and sized.

A linked worktree or submodule whose `.git` file names its git directory by a network path (a share on
another machine), or whose git directory's `commondir` file names the common directory by one, is named
by its path and not followed, from the release after 0.25.0. This holds for a worktree whose `.git` file
points at an ordinary local directory as well, where only the `commondir` is refused. Rules and facts
kept for it under its origin are not deleted and are not read there. To keep them under the path, find
the directory the path names, then copy the origin's rules and facts to it if that one does not exist yet.
Other clones of the same repository still use the origin's directory, so it stays where it is, and the
steps below read neither the `.git` file nor the `commondir`:

1. In the checkout's top directory (the one that holds the `.git` file), on macOS or Linux, run
   the two lines below, or the same with `sha256sum` in place of `shasum -a 256` where `shasum` is
   not installed. The first keeps every byte of the path, including a newline at its end, and the
   second prints the first sixteen hex characters of its SHA-256, which is the name of the path's
   directory in the state directory's `projects` directory. Neither reads anything the `.git` file
   names. This recovery is not documented for Windows, where the name is the hash of the `\\?\C:\...`
   form of the checkout's path.

   ```sh
   p=$(pwd -P; echo x)
   printf %s "${p%??}" | shasum -a 256 | cut -c1-16
   ```

2. The state directory is `~/.bravebot`, or `$BRAVEBOT_HOME` where that is set. In its `projects`
   directory, the origin's directory is the one whose `id` file holds the origin written the way
   bravebot names a project: the remote URL with its scheme, any credentials and a trailing `.git`
   taken off, SSH syntax such as `git@github.com:brave/bravebot.git` read as a host and a path, and
   the host in lower case. `https://user@GitHub.com/brave/bravebot.git` and
   `git@github.com:brave/bravebot.git` both give `github.com/brave/bravebot`. `git remote get-url
   origin` prints the URL to start from.
3. If the directory from step 1 does not exist in that same `projects` directory, copy the origin's
   directory to that name (`cp -R`), leaving the origin's directory in place.
4. Replace the contents of the copy's `id` file with the checkout's path, as `pwd -P` prints it, so
   the directory is labelled with the path it is now read under and not with the origin.

The planner can propose a rule with [`propose_rule`](../reference/tools.md#propose_rule). You are
asked, shown the text, the file and the reason, and only your yes writes it. You can type your own
wording instead. Each rule is one line, `- <text> (<date>) why: <reason>`, and `/undo` takes it back.
You can also edit either file by hand.

A home rule is written only to a file spelled exactly `AGENTS.md`, the only spelling read as your
rules. Where `~/.bravebot` holds `agents.md` or another spelling instead, what happens depends on
the volume. On one that tells upper and lower case apart, `AGENTS.md` is made beside it and the rule
is written there. On one that does not, such as a default macOS volume, you are not asked, nothing
is written, and you are told to rename the file to `AGENTS.md`.

A rule is never promoted from a fact. If a fact deserves to be a rule, say so, or approve the planner's
proposal.

## Facts

A fact is one markdown file, `~/.bravebot/projects/<id>/facts/<key>.md` for one project or
`~/.bravebot/facts/<key>.md` for all of them, with a few lines of front matter at the top: who asked for
it (`source`), whether it is `public` or `private`, when it was saved and last verified, and the key
of any fact that replaced it. A fact holds one thing. You can write or edit them by hand; a file with
the front matter missing is read as an agent's, private fact.

The planner saves one with [`remember`](../reference/tools.md#remember) and looks one up with
[`recall`](../reference/tools.md#recall). Saving again under the same key replaces the text and
marks it verified today. A fact the planner learned from a private context is private, and reading
a private fact makes the rest of the turn private, so it cannot be sent to a public surface. A fact
you write by hand with `source: person` is never overwritten by the planner.

Before a turn that plans, your prompt is ranked against your facts, and up to three that match strongly
on at least two distinct words are put in the system prompt, each with its key and verified date, once
per session. A short prompt or a slash command injects nothing. Delegates are given no facts.

## Looking at what is kept

[`/memory`](../reference/commands.md#memory) lists the rule files and each fact, with its key, scope,
source, label, verified date and whether another replaced it. It never shows a fact's text.

## Incognito

An [incognito](../using/sessions.md#a-session-that-leaves-nothing-behind) session saves no fact, proposes no rule
and makes no project directory. It still reads your rules and facts, so it behaves as you configured.
