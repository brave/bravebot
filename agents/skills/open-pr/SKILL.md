---
name: open-pr
description:
  'Push the current branch and open a draft pull request for the commits already on it, in as few
  permission prompts as possible. Use when asked to open a PR or a draft PR for finished work. Not
  for fixing an existing pull request (use pr-fix) or for an issue with no branch yet.'
argument-hint: '[title]'
---

# Open a draft pull request

The work is already committed on a branch. Push it, open the draft, and stop. Each `run` line is a
prompt the person has to answer, so the steps below use two, or three when `read_git` declines.
Only the person's own settings can approve a line in advance.

## Steps

1. **Read the branch with `read_git`, which asks nothing.** `branches` names the current branch,
   `status` says whether the tree is clean, and `log` and `show` give the commits ahead of
   `origin/main`. Do not run `git` for any of this, unless `read_git` declines.

   - When `read_git` declines, including a linked worktree whose `.git` is a file, read the same
     facts with `run` and `git`.
   - On `main`, or with no commit ahead of `origin/main`: stop and say so.
   - Uncommitted or untracked files: leave them out, and name them in the reply.

2. **Push and create in one line.** The person sees both commands in one prompt, and the create runs
   only if the push succeeded:

   ```sh
   git push -u origin <branch> && gh pr create --draft --repo <owner/repo> --base main --title '<title>' --body '<body>'
   ```

   - Write the body inside the quotes, line breaks included. Do not write it to a file first: that is
     another prompt.
   - `<owner/repo>` is `brave/bravebot` for work on bravebot, and otherwise the repository the
     project's instructions or the person names. With neither, leave out `--repo`.
   - Run nothing before it to check the remote, the account or the sign-in. The line reports those
     failures itself. A project's own instructions that require such a check still apply.

3. **Link it.** Run `gh pr view <number> --repo <owner/repo>` with the number from the address `gh`
   printed, so the session takes the pull request as its link
   ([commits.md](../../../docs/development/commits.md#opening-the-pull-request)).

Do not fetch, rebase, amend, force-push, mark the pull request ready, or run the check suite unless
the person asked. CI runs the checks. Where the person did ask for a check, start it with `run` and
`background: true` and wait with `job_output`. Do not give it to a delegate, which `job_output`
cannot read.

## When a line does not run

- **The person refused it.** That is their answer. Do not send the line again or another spelling of
  it. End the turn with the branch, what is left to do, and the exact line.
- **The push failed with `Permission denied (publickey)`.** Stop and tell the person. A confined push
  signs through `ssh-agent` and never reads a private key
  ([SANDBOX-16](../../../docs/specs/sandboxing.md#SANDBOX-16)), so an agent holding no key fails
  this way, with `Load key ... Operation not permitted` above it. The person loads the key once with
  `ssh-add <key>` in their own terminal, then asks again. `git.identities` only chooses among keys
  the agent holds.
- **The push failed another way.** Report what git said. Do not push to another address, pass a
  credential helper, or put `-c` or an assignment in front of `git push`.
- **The push worked and the create failed.** Run only the part of the line after `&&`.

## The title and body

Follow [commits.md](../../../docs/development/commits.md) and the project's own instructions. Say
what changed and why in the present tense, which checks ran, which did not, and what was left out.
Write `Closes #n` only where the change finishes the issue, and `Part of #n` otherwise.
