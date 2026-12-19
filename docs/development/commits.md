# Commits and pull requests

**One change per commit, with its tests in that same commit.** A commit is the unit somebody reads,
reverts, and bisects on, so it has to stand up alone: the change, the tests that pin it, and any
documentation the change makes wrong if it lands without it. Tests that arrive a commit later say
the behaviour went in unverified, and a bisect that lands between the two hits a revision passing
for the wrong reason.

Keep them small. If the message needs an "and" to describe what the commit does, it is usually two
commits. Every commit must leave the tree building and passing, since that is the whole of what
makes a history worth bisecting.

For behaviour or test changes, the pull request's testing summary must answer: **Which plausible
regression do the new or changed tests reject?** Name the relevant tests and distinguish an
observed failure on broken code from coverage inferred by reading the test. Include checks not
run and any gaps; a passing test count alone does not answer the question. Follow the
[testing-preflight skill](../../agents/skills/testing-preflight/SKILL.md) for the evidence needed.

A spec clause ships with the work it describes, in that same commit. [spec-enforced-development.md](spec-enforced-development.md) says what
that means and what it costs to do otherwise.

**Close a GitHub issue from the commit and the pull request that finish it.** Where the change fully
resolves the issue, use GitHub's closing syntax (`Closes #123`, `Fixes #123`) so that merging closes
it. Where the change is only part of what the issue asks for, name it without the keyword (`Part of
#123`): an issue closed while the rest of it is outstanding is worse than one left open.

## Opening the pull request

The pull request belongs on `brave/bravebot`. A bare `gh pr create` targets whatever repository
`gh` resolves from the clone, so in a clone of a fork it opens the pull request on the fork. Check
which case applies before running it:

```sh
git remote get-url origin
```

- `origin` is `brave/bravebot` (a direct clone): push the branch, then run
  `gh pr create --base main` from it.
- `origin` is a fork: push the branch to the fork, then run
  `gh pr create --repo brave/bravebot --head <fork-owner>:<branch> --base main`, where
  `<fork-owner>` is the account in the `origin` URL.

A worker that was handed a branch to push does not open the pull request unless its brief says to.
It reports the branch, and whoever owns the pull request opens it with the command above.

**The session tells the planner how its pull request link is set.** A session shows its pull request in
the info panel and the desktop sidebar only once its link is set. Nothing reads the address
`gh pr create` prints ([PANEL-18](../specs/info-panel.md#PANEL-18)). Where the session holds no link
of that kind, the result of a `gh pr create`, `gh issue create` or `pr-fix.py open` that exits
cleanly says so, and says that a later command naming the number sets the link. Follow it right
after the creation: run `gh pr view <number> --repo brave/bravebot`, with the number from the address
`gh` printed. That call names the pull request in its own arguments, so the session takes it as its
link, and it reads the pull request back to check the title and base. A link the person gave with
`/pr`, `--pr` or `set_link` is never replaced. The same applies to `gh issue create` and
`gh issue view`. Check the link in the panel afterwards, and say so in the reply if it is not the
pull request just opened.

**A defect the change finds and does not fix has an issue, and the description cites it.** A defect
is another call site, platform or program with the same weakness as the one the change fixes, or
another defect found while making it. File the issue first, with the
[issue-poster](../../agents/agents/issue-poster.md) definition, so that its number exists when the
body is written, and write the number where the body mentions the defect
([GAP-001](../best-practices/gaps.md#GAP-001)). A defect that a spec records as accepted under
Known costs is cited as that entry and has no issue. The body has no line or section for this. A
change that finds no defect says nothing about it, and a feature, test or improvement the change
leaves out is a sentence in the description with no issue. No check reads it, so the reviewer reads
the description for statements of this kind.

**No co-attribution markers for Claude Code or other tools**, in a commit message or a pull request
body.

**Never use an em-dash.** Not in documentation, commit messages, the README, code comments, pull
requests, or anywhere else. Reword instead: a comma, a colon, a semicolon, parentheses, or two
sentences will always do the job.

**Never write about your own process.** Not in a commit message, a pull request, a spec, a comment
or a reply. A correction of an earlier claim, or an account of what was guessed, assumed or
checked, tells a later reader nothing about the code, because they did not see the conversation it
came from. State what is true about the code in the present tense, as though for the first time.
Where a correction matters, the corrected fact is all of it: write "an absent store reports
nothing and the turn spends no subscription", and leave out that an earlier claim said otherwise.

`make check-narration` fails a pull request whose commit messages, title, body or added lines
contain one of a fixed list of first-person phrases. It does not catch a paraphrase, so the rule
applies past the list.
