# contrib

Tools that are useful for working on bravebot but are not part of it. Nothing here is built or
shipped, and nothing in `crates/` depends on any of it. One is run by CI: `measure-flakes.py`, on a
weekly schedule, since what it measures takes many runs of an unchanged tree.

## token-bench

Compares the tokens bravebot, Claude Code, Codex and a plain OpenAI-compatible agent loop spend on
the same tasks, model and cache settings, and ranks them. `bench.py run` runs the scenarios,
`bench.py report --plot DIR` prints the ranking and draws the plots (matplotlib), and
`bench.py --selftest` checks the usage parsers and the scoring against output captured from the
tools. [contrib/token-bench/README.md](token-bench/README.md) says how usage is normalised, how the
score is computed, and how to compare models and routes such as Bedrock and OpenRouter.

```sh
contrib/token-bench/bench.py --selftest
contrib/token-bench/bench.py run --config contrib/token-bench/contestants.example.json
```

A run spends tokens on every contestant's account, so it is not part of any check. Its output goes
to `contrib/token-bench/results/`, which git ignores.

## stale-agents-md-eval.py

Runs the stale `AGENTS.md` task with `bravebot` against a real model, once for each variant and
repeat, and prints the rate of each outcome. Every run is a paid model call, so no check makes one.
`make check-stale-eval-selftest` holds the runner and scorer against a stand-in `bravebot`.
[The fixtures README](../crates/agent/tests/fixtures/stale_agents_md/README.md) holds the scoring
rules and the recorded runs.

## review-ready.py

Lists the open pull requests a reviewer can pick up now, and waits for the ones GitHub has not yet
computed as mergeable.

A pull request is listed when it is mergeable, is not a draft, has every check passed, skipped or
neutral, has an approval as the latest review by every `REVIEWER`, has no latest review by anyone that
requests changes, and is not in the merge queue. The read asks GitHub for `-is:queued`, since `gh`
has no field for queue membership, so a pull request already queued for merge is neither listed nor
waited for. Only the latest run of each check counts: a run cancelled because a newer run of
the workflow started stays on the commit, and the pull request page hides it. After main moves,
GitHub reports `mergeable` as `UNKNOWN` for every open pull
request until each has been read, so a single read drops approved, passing pull requests without
saying so. A pull request that would be listed if it were `MERGEABLE` is pending: the list is read
again every 3 seconds for up to `WAIT` seconds (30 by default) while any is pending, and stderr
names them (`waiting for 2 pull requests GitHub has not computed as mergeable (UNKNOWN): #3, #4`).
A draft, unapproved, failing or conflicting pull request is never waited for. The pull requests are
printed as `<url>  <title>` on stdout once, after the last read, in the order they have waited: the
one waiting longest first and the most recent last. A pull request waits from the last of the
reviewers' approvals, or from when it was opened if that has no time, and a tie goes by number. Any still
`UNKNOWN` when the wait ends are named on stderr as missing from the list. A failure of `gh` exits 1.

A listed pull request is eligible for the merge queue when at least two people's latest review is an
approval and none of its review threads is unresolved. `--eligible-file PATH` (`ELIGIBLE_FILE=PATH`)
writes the eligible ones to `PATH` as `<url>  <title>` lines, an empty file when there are none, and
leaves stdout as it was. `--enqueue` (`ENQUEUE=1`) prints no list and runs `gh pr merge` for each
eligible pull request with `--match-head-commit` set to the head that was read, so a push after the
read is not queued, and with no merge strategy, so the queue and its checks decide the merge. It
prints the `<url>  <title>` of each one queued, names each one `gh` refused on stderr, tries the
rest, and exits 1 if any was refused. A pull request with more than 100 review threads is not
eligible, since the count is not known. If the threads of any candidate cannot be read, nothing is
queued and the run exits 1.

```sh
make review-ready                            # or contrib/review-ready.py
make review-ready REPO=owner/name REVIEWER="login-1 login-2" LIMIT=1000 WAIT=60
make review-ready ELIGIBLE_FILE=/tmp/eligible.txt
make review-ready ENQUEUE=1
```

`--interval` sets the seconds between reads. `REVIEWER` is a space-separated list, and `--reviewer`
can be repeated. Both default to `netzenbot-reviewer` and `netzenbot-reviewer-2`, and every one of them
has to approve. `make check-scripts` runs `review-ready-selftest.py`,
which serves scripted reads from a stand-in `gh` and runs the script and the make target against it.

## review-ready-menubar

A macOS menu bar app that shows the list `make review-ready` prints. The icon shows how many pull
requests are listed, and choosing one in the menu opens it in the browser. The menu keeps the order
the make target prints: longest waiting at the top, most recent last.

Below the list is "Add N eligible to merge queue", where N is how many listed pull requests are
eligible as described under `review-ready.py`. Each refresh passes `ELIGIBLE_FILE` to the make target
to count them. With none, the item reads "Add 0 eligible to merge queue" and is disabled. Choosing it
runs `make review-ready ENQUEUE=1`, which reads the pull requests again and queues the eligible ones
at that moment, then refreshes the menu and shows "Added N to the merge queue". A pull request GitHub
refuses is named in the menu as an error, which stays until the next add or Refresh Now, and the others
are still queued.

```sh
contrib/review-ready-menubar/install.sh [--interval SECONDS] [--reviewer LOGIN]... [--make-args ARGS] [--login] [--dir DIRECTORY]
contrib/review-ready-menubar/install.sh --uninstall
```

`install.sh` builds `ReviewReadyMenu.swift` with `swiftc` (Xcode or the Command Line Tools) into
`~/Applications/ReviewReadyMenu.app` and starts it. The app runs `make review-ready` in the checkout
the script is in, so `gh` has to be signed in. A menu bar app gets launchd's minimal `PATH`, so the
app searches the directories `install.sh` finds `gh` and `python3` in, then `/opt/homebrew/bin`,
`/usr/local/bin` and the system directories. Run `install.sh` again after moving either one.
`--reviewer` names a login that has to approve and can be repeated. The app passes all of them to
make as the one argument `REVIEWER="a b"`, as `REVIEWER` is read by `make review-ready`; without it the
make target's default list applies. `--make-args` adds make arguments, split on spaces with no quote
handling, so an argument cannot hold a space and `--make-args "REVIEWER='a b'"` reaches make as
`REVIEWER='a` and `b'`. `--interval` sets the seconds between
refreshes (300 by default, never under 30), `--login` installs a LaunchAgent that starts the app at
login, and `--dir` changes where the app is put. `--uninstall` stops the app and removes it, the
LaunchAgent and the cache.

The list is cached in `~/Library/Caches/bravebot-review-ready/cache.json` and read at launch, so the
menu has content before the first refresh finishes. It is refreshed on the interval, after the Mac
wakes and on Refresh Now. A failed refresh keeps the cached list and adds `!` to the icon. A refresh
that ends with pull requests still not computed as mergeable shows `review-ready.py`'s `incomplete:`
line in the menu. Nothing in CI builds this app.

## alien-wallpaper

An animated macOS desktop background drawn with Core Graphics: the bravebot bots march across a nebula
sky with three layers of stars, a ringed planet and a planet horizon. The orange mascot at the bottom
leads its shots at the formation, bots burst into tiles when hit, a mothership crosses the top now and
then, and a cleared wave returns in new colours. One window per screen sits at desktop level under
the icons, on every Space, and ignores the mouse. It pauses while the desktop is covered or the
displays sleep. A menu bar item pauses and quits it.

```sh
contrib/alien-wallpaper/install.sh [--fps N] [--login] [--dir DIRECTORY]
contrib/alien-wallpaper/install.sh --uninstall
```

`install.sh` builds `AlienWallpaper.swift` with `swiftc` into `~/Applications/AlienWallpaper.app` and
starts it. `--login` installs a LaunchAgent that starts it at login. `--snapshot FILE.png [--seconds N]
[--size WxH]` on the binary renders one frame to a PNG. Nothing in CI builds this app.

## linux-install-check.sh

Installs the CLI from the published apt and dnf repositories in a clean container of each release the
[install page](../docs/website/docs/install.md#debian-ubuntu-and-fedora-packages) names (`debian:12`,
`debian:13`, `ubuntu:22.04`, `ubuntu:24.04`, `ubuntu:26.04` and the Fedora release the page names), on
amd64 and arm64, and removes it. It reads the page's apt and dnf blocks and runs them as root, then
checks the key's fingerprint, that `apt update` shows no `NO_PUBKEY`, `not signed` or `Architectures`
warning, that `bravebot --version` runs and that the package removes. Each image and architecture
prints `PASS`, `FAIL` or `SKIP`. With no `docker` or `podman`, or with no qemu binfmt for the other
architecture, it skips and exits 0, and a cell that runs and fails exits 1.

```sh
make linux-install-check                      # or contrib/linux-install-check.sh
make linux-install-check IMAGES="ubuntu:24.04"
contrib/linux-install-check.sh --dry-run      # print the script each image runs, with no runtime
```

It needs a container runtime and the network, so no `check-*` target and no workflow runs it.
`docs/development/releasing.md` describes it under
[the apt and dnf repositories](../docs/development/releasing.md#the-apt-and-dnf-repositories).

## check-toolchain.py

Answers whether clippy on this machine knows the lints CI will fail on.

CI installs whatever stable is on the day it runs, and clippy gains lints with every release, so a
host a few releases behind passes a lint CI fails. Nothing in a diff shows this, and the first
report of it is a red build on code that was checked before it was pushed.

Rust ships every six weeks and rustc states its own release date, so the gap is measurable without
asking the network what stable is today. Anything under a release old passes silently.

```sh
make check-toolchain          # or contrib/check-toolchain.py
```

`make check` runs it last and fails on it, since that target's claim is that passing it means CI
passes. It compiles nothing. `--warn` prints the same thing and exits zero, and
`BRAVEBOT_ALLOW_STALE_TOOLCHAIN=1` skips it, for a host that cannot have the newer toolchain.

`make check-linux` is the way to run CI's fmt, clippy and tests on current stable regardless of
what the host has.

## check-locales.py

Holds every message catalog to the record of what it is missing.

A translation with fewer messages than `en-US.ftl` builds, and what it lacks is shown in English.
That is deliberate, and [the spec](../docs/specs/localization.md) gives the reason: a catalog nobody
could use until it was finished would never be started. The cost is that a message can ship
untranslated with nothing saying so, and eleven did. The build script counts the gap, but it prints
a warning, and a warning is silent on a cached build and does not fail a job that passed.

So the gap is not what this gates on. An unrecorded gap is.
[untranslated-messages.txt](untranslated-messages.txt) lists what each catalog is knowingly
missing, and the check fails while the file and the catalogs disagree in either direction: a gap
nobody wrote down, and a line for a gap that is no longer there. The second matters as much as the
first, or the file becomes a graveyard that permits the next one. The same shape as
`agents/unverified-clauses.txt` and `make check-spec`.

```sh
make check-locales        # or contrib/check-locales.py
make locales              # the same count as a report, which no gap it finds makes fail
make write-untranslated   # rewrite the record after translating something
```

`make check-all` runs it and CI has a job for it. It compiles nothing and needs no toolchain.

A line at column zero that is neither blank, a comment, nor a message is an error rather than
something skipped: the parser is hand written against the subset of Fluent in
[locales/README.md](../crates/i18n/locales/README.md), and one that quietly matches nothing would
report every catalog complete forever. `--selftest` checks the parse and the verdict against inputs
whose answer is known, and reads no catalog; `make check-locales` runs it first, for the same reason.

## check-refused-locations.py

Fails while a function under `crates/` calls a credential predicate (`inside_a_credential_location`,
`inside_a_credential_location_for`, `outside_every_credential_location`, `credential_spellings`,
`credential_spellings_for` or `credential_rows`) and no persistence predicate
(`inside_a_persistence_location`, `persistence_locations`, `persistence_spellings` or
`clear_of_every_refused_location`), and `EXCEPTIONS` in the script does not list it.

A path a person or the model names is judged against the credential locations and the persistence
locations, and several functions make that judgement. One that tests the first set and not the
second accepts a name that leads to a persistence location, which another function refuses. An
entry in `EXCEPTIONS` gives the reason: the issue that tracks the difference, or that the function
judges a read. The script fails an entry whose function no longer has that shape, and an entry
whose reason names no issue and does not say the function judges a read. It reads the text of each
file before its inline test module, so a test is not flagged.

```sh
make check-refused-locations   # or contrib/check-refused-locations.py
```

`make check` runs it and CI has a job for it. It compiles nothing and needs no toolchain. It cannot
find a judge that calls neither family, cannot tell that both are applied to the same path, and
cannot find a name stored to be judged again, which
[PATH-009](../docs/best-practices/paths.md#PATH-009) leaves to a reviewer. `--selftest` checks it
against text that holds each shape and reads no file under `crates/`; `make check-refused-locations`
runs it first.

## check-code-selectors.py

Fails while a call of `programs::start` or `programs::start_against` does not state
`CodeSelectors`, or a variable in a `CODE_SELECTORS` list, in `crates/sandbox/src/programs.rs`,
`crates/agent/src/gcloud.rs`, `crates/bedrock/src/credentials.rs`,
`crates/cli/src/push_identity.rs`, `crates/tui/src/opener.rs`, `crates/tui/src/powershell.rs` or
`crates/agent/src/usability.rs`,
lacks a test.

A program bravebot starts for itself is started with the person's environment, and the programs
can read variables that choose code to run, such as `CLOUDSDK_PYTHON` and `AWS_CONFIG_FILE`.
`start` takes `CodeSelectors::Kept`, which leaves the environment as set, or
`CodeSelectors::Checked(&NAME)`, which takes off each variable in the generic `CODE_SELECTORS`
table in `crates/sandbox/src/programs.rs`, each `GIT_CONFIG_` variable and the names in `NAME`
when the value names a path a stage may write. This requires every call of `start` and
`start_against` in `crates/**/*.rs` to write one of the two at the call, and a `//` comment with
every `Kept` outside a test. For each name in a list, it requires an
`assert!(withheld("NAME", ...))` (or `checked`) and an `assert!(!withheld("NAME", ...))` in the test
module of the same file. A loop over the whole table counts for every name in it. A loop that
keeps every value fails the first, and one that removes every value fails the second. A name of
the `Options` kind has no value to keep and needs only the first. A list may take an entry from
`selectors::` in `crates/sandbox/src/programs.rs`, which this script reads as the variable the
constant is named for.

```sh
make check-code-selectors   # or contrib/check-code-selectors.py
```

`make check` runs it and CI has a job for it. It compiles nothing and needs no toolchain. It also
reads `LOADER_PREFIXES` and `HOST_VARIABLES`, which
[checks.md](../docs/development/checks.md) describes. It cannot
tell that the list is complete: a variable the launcher reads that is not listed is found by
reading the launcher, which [PATH-008](../docs/best-practices/paths.md#PATH-008) asks a reviewer to
do. `--selftest` checks the parse and the verdict against inputs whose answer is known and reads no
source file; `make check-code-selectors` runs it first.

## check-lint-increase.py

Fails a change that adds sites of a clippy lint the tree has hundreds of.

`make check` runs clippy with `-D warnings`, so a lint is on only where the tree has no site of it.
Others, such as `let_underscore_must_use`, `string_slice` and the numeric casts, report hundreds of
sites in the existing code, and turning one on would need every site fixed or marked in the same
change. This runs clippy over every target at the merge base and at the checkout, and fails when a
lint reports more sites in a crate than it did at the base. Every target, not only the libraries
and binaries, since these lints are allow by default and this is the only place any of them is
counted: a `#[cfg(test)]` block, an integration test, an example, a bench or a `test-support` file
compiles only for tests and would otherwise add any number of sites unseen. Nothing is recorded in
the tree, so no list falls behind the code. Both runs use one toolchain on one host, so a clippy
release that finds more sites, and code that only another platform compiles, change both counts
alike.

`allow_attributes` is counted too, with far fewer sites: an `#[allow]` that remains is one that
`unsafe_code` or `dead_code` needs on a platform where the lint does not fire, since an `#[expect]`
there would fail the other platform's build. A new one is written `#[expect(lint, reason = "...")]`,
or, where it has to stay an `#[allow]`, marked `#[expect(clippy::allow_attributes, reason = "...")]`.

A site that is right is marked where it is with `#[expect(clippy::lint, reason = "...")]`, which
clippy does not report. A lint that reaches zero belongs in `[workspace.lints.clippy]`, which then
refuses the first new site on its own.

```sh
make check-lint-increase          # or contrib/check-lint-increase.py
```

`make check` runs it after clippy, and CI runs it on pull requests. It compiles the workspace
twice; measured locally with the dependencies already built, a clean clippy run over the tests,
examples and benches as well as the libraries and binaries takes about thirty-five seconds against
about twenty for the libraries and binaries alone, and a second run with nothing changed is near
instant either way. It skips a change that touches nothing under `crates/` or the manifests.
`--base REF` compares with another commit, and `BASE_SHA` sets it for CI. `--selftest` checks the
verdict on known inputs and runs clippy on none of them.

## check-versions.py

Holds every file that states this repository's version to the one in the workspace manifest.

[RELEASE-1](../docs/specs/releases.md) says one version names a release and every file that
repeats it agrees, and what held that was a refusal in the tagging path comparing two files. The
front end under `ui/` arrived from another repository at 0.1.0 while this workspace was at 0.9.0,
and nothing anywhere said so: the application is packaged from its own manifest, so the version
left behind is an app bundle naming a release that was never made.

A refusal at the tag reports that on release day. This reports it in the pull request that caused
it, which is why CI has a job for it and why `make bump-version` runs it over its own work before
committing. These files state a version: the workspace manifest, the published wrapper's manifest, the
application's manifest, the unpublished SDK's manifest and `Cargo.lock`. pnpm's lockfiles do not record the version of the project
they lock, so they are not read.

```sh
make check-versions       # or contrib/check-versions.py
```

`make check` runs it too. It compiles nothing and needs no toolchain. `docs/website` is not in
scope: it is a documentation site whose package version names nothing anybody installs.

`--set <version>` is the writing half, and `make bump-version` is the only thing that calls it:
it puts a version into the two JSON files, or into none of them where one of them could not be
written back as it was found. Reading and writing are the same file so that a bump and a check
cannot disagree about where a version is stated. Cargo's two are cargo's, rewritten by the bump
target itself.

`--selftest` checks both halves against trees whose answer is known and reads no tree;
`make check-versions` runs it first, because a version check that reads one of the manifests
passes on this tree today and would have passed on the tree that shipped the front end at 0.1.0.
`--root` points it at another tree, which is what the selftest uses.

## check-deny-reasons.py

Fails an exception in `.config/deny.toml` that has no `reason`, and a licence exception that has no comment.

cargo-deny makes `reason` optional on an advisory to ignore, a duplicate to skip and a crate to ban,
and accepts a bare string in place of the table. An ignored advisory is one the binary ships with
anyway, so an entry with no reason gives a reviewer nothing to agree to. It reads `[advisories]
ignore` and `[bans]` `skip`, `skip-tree` and `deny`. cargo-deny rejects a `reason` on a licence
exception, so for `[licenses]` `exceptions` it reads a comment on the entry's line or the line above
it, or above its `[[licenses.exceptions]]` header where the entry is a table of its own. Whether a
reason is good is still a review question (DEP-001).

```sh
make check-deps           # runs it before building cargo-deny
contrib/check-deny-reasons.py
```

`--selftest` checks the verdict on inputs whose answer is known and reads no file. CI reaches it
through the Dependency policy job.

## check-patched-crates.py

Checks the crates in `[patch.crates-io]` as the crates.io crates they are copies of. Cargo reads a
patched crate as a path crate, so cargo-deny looks up no advisory, unmaintained notice or yank for it.

It reads the patched crates from the root `Cargo.toml`, runs `cargo metadata` as cargo-deny reads the
graph, gives each patched crate the crates.io source it has upstream and runs `cargo-deny check
advisories` over the result with `.config/deny.toml`, without changing `Cargo.toml`, `Cargo.lock` or
anything else in the tree. A patch with no package in the graph fails. It then unpacks the published
`.crate` whose sha256 `third_party/README.md` records, and fails on a file that differs, is only in the
copy or is only in the crate where `third_party/published-differences.toml` does not list it, on a list
entry that matches nothing, and on a file the README section and the list do not both name. The
`.crate` comes from Cargo's registry cache, or from static.crates.io unless `--offline` is set.

```sh
make check-deps           # runs the selftest and the check with the cargo-deny it builds
contrib/check-patched-crates.py --deny ~/.cache/bravebot-deny/bin/cargo-deny
```

`--selftest --deny <cargo-deny>` runs its cases offline against fixture crates, a fixture advisory
database and a fixture crates.io index in a scratch `CARGO_HOME`. The classifier gives a change to the
script the `deps` area, and a change under `third_party/` every area.

GitHub's dependency graph and Renovate's vulnerability alerts are outside this repository: the graph
does not list these crates, `brave/renovate-config` turns vulnerability alerts off and
`.github/renovate.json` turns Renovate off for ratatui-image. This check covers the advisories and
yanks of the patched crates for this repository's CI only.

## check-narration.py

Fails a change that narrates its writer's own process.

Reads the commit messages a change adds, the pull request title and body where `PR_TITLE` and
`PR_BODY` are set, and every line the change adds, and fails on a first-person phrase from a fixed
list: a correction of an earlier claim, or an account of what was guessed, assumed or checked. The
rule is in [commits.md](../docs/development/commits.md). A paraphrase passes, so a reviewer still
reads for it, and nothing allows a hit: the sentence is reworded to state what is true about the
code. This file is the one path not read, since it lists the phrases.

```sh
make check-narration            # this branch against its merge base with upstream/main or origin/main
make check-narration BASE=<ref> # or against another ref
```

In CI it reads the pull request's commits, from the base to the tip of the branch, and the diff of
the merge commit against the base. Locally it reads the branch's commits, its uncommitted edits
and its untracked files. The
[narration workflow](../.github/workflows/narration.yml) is separate from `ci.yml` so that editing
a title or body runs this alone. `--selftest` builds a repository and checks what each source
contributes; `make check-narration` runs it first.

## affected-checks.py

Says which checks a change needs, from the paths it touches. CI's `Affected checks` job runs it on
each pull request, and the heavier jobs in `ci.yml` and `dependencies.yml` read its answer, so a
change to a skill's prose no longer waits on three cargo runs, two desktop builds and six
cross-builds, none of which read a byte of it.

A job skipped by its condition reports success, so every doubt resolves toward running: a path no
rule names needs everything, a change to the workflows, the Makefile or this file needs
everything, anything but a pull request needs everything, and a job runs unless this answered
`false`, which a failed run of it never does.

```sh
make check-affected              # the host checks this branch needs, and runs them
make check-affected-containers   # the Docker ones
contrib/affected-checks.py       # print the host targets and why, and run nothing
```

`--base <ref>` measures from somewhere other than `upstream/main`, or `origin/main` without an
upstream remote; `make` takes it as `BASE=<ref>`. `--selftest` holds every rule, the answer for a
real merge and a move out of `crates/`, and each workflow condition reading the answer, and
`make check-scripts` runs it.

## measure-flakes.py

Names every test that does not agree with itself, and how often.

[checks.md](../docs/development/checks.md) says a failure that does not reproduce is a flake and to
carry on rather than chase it, which is sound only if somebody knows which tests actually do that.
Nothing measured it, so the answer was a shrug. Some tests here stand up a real server on an
ephemeral port, and some spawn a program they have just written, and those are the ones that lose a
run.

One build, that build run N times, and a table of the tests whose outcome changed, worst rate first,
each with the panic it produced so that one cause across five tests reads as one thing.

```sh
contrib/measure-flakes.py --runs 30
contrib/measure-flakes.py --runs 30 --test-threads 4   # what make check-linux caps the suite to
```

Nothing fails over a rate. A job that goes red for a known two percent flake is a job people learn
to ignore, which is the problem this exists for, so a rate is reported and never gated on.

`--file-issues OWNER/REPO` opens one issue per flaky test, titled `Flaky test: <name>` and labelled
`flaky-test`, saying the rate, the parallelism it was measured at and what the failure said. A test
that already has an issue under that title gets nothing, whoever opened it, so a weekly run adds
only what is new instead of filing the same test every Monday. `--assign LOGIN` puts that login on
every issue the run opens: nothing here is triaged, so an issue naming nobody waits until a person
notices it and assigns it by hand. The workflow passes `netzenbot`; a run by hand assigns nobody
unless it says otherwise.
`--dry-run` prints what it would send and sends nothing; `--issue-limit` bounds how many one run may
open, since the first measurement of a suite nobody has measured could otherwise arrive as twenty
issues at once. The exit code is still not a verdict on
the tests: it is nonzero when the measurement did not happen, or when an issue that was meant to be
filed was not, because a filer that has quietly stopped working looks exactly like a suite that
stopped being flaky.

`--save FILE` writes what was measured, and `--load FILE` files issues from that file and runs
nothing else. The workflow measures in one job that holds no token, because cargo runs every build
script and proc macro in `Cargo.lock` and the child environment would otherwise carry it, and files
from another job that holds `issues: write` and runs only `gh` (#2789). The script drops `GH_TOKEN`
and `GITHUB_TOKEN` from the environment it gives cargo as well.

`--summary FILE` appends the same report to a file, which is how the weekly
[Test determinism](../.github/workflows/test-determinism.yml) workflow puts it in a job summary.
That workflow names both thread counts rather than leaving either to cargo, since a hosted runner
has four cores and cargo's default there is already the cap: four threads and sixteen. Sixteen on a
four core runner is those cores oversubscribed rather than a stand-in for a sixteen core machine, so
what the legs differ by is the cost of oversubscription. Only the wider leg files issues, since both
legs measure the same tests and both filing would race to open two issues for one flake.

Every report says how many CPUs the machine had and which failure rate that many runs could actually
have seen, because neither is recoverable afterwards and both decide what the numbers mean. Thirty
runs cannot account for a test that loses one run in twenty, and a quiet runner will not reproduce a
race that needs a machine with something else on it, so a report naming nothing bounds the flakiness
rather than ruling it out.

`--selftest` checks the parsing against output whose answer is known and runs no tests. It is a job
of its own in that workflow, which is also what a pull request touching this file runs, and the
thing to run after touching a regular expression here: a parser that matches nothing reports a clean
suite forever.

## measure-mutants.py

Names the changes to the code that no test notices.

A passing suite says every assertion held, and not that the assertions would fail if the code were
wrong. [TS-003](../docs/best-practices/tests.md#TS-003) asks for that proof of a new test, one fault
at a time by hand. [cargo-mutants](https://mutants.rs) does it for a crate: it changes one thing, such
as a `<` to a `<=` or a function body to `true`, runs the tests, and reports each change they did not
fail on as missed.

The report is the product. It gives the share of tested changes that made a test fail, the files with
the most missed changes, and the functions with the most, each with its lines and the change that
survived. Nothing fails over a score, because a job that goes red over a list is one people learn to
ignore. Only a measurement that did not happen fails: cargo-mutants exiting for a usage error or
because the suite fails before anything is changed, or a report of fewer shards than were run.

```sh
cargo install --locked cargo-mutants@27.1.0
contrib/measure-mutants.py run --package bravebot-core --shard 0/6 --save shard-0.json
contrib/measure-mutants.py run --package bravebot-core --save one-file.json -- --file crates/core/src/canonical.rs
contrib/measure-mutants.py report shard-*.json --shards 6 --summary summary.md
```

`bravebot-core` has about three thousand changes, two to five seconds each, so the
[Mutation testing](../.github/workflows/mutation-testing.yml) workflow cuts it into six shards,
measures each in a job that holds no grant and no secret, and joins them in a job that runs no cargo.
It runs on Sundays and by hand, and its pull request trigger runs only `--selftest`. Timeouts are
changes that make the code loop; they are counted apart and left out of the score. A change in the
list is one of three things: a test that is missing, an assertion too loose to fail, or code whose
behaviour does not matter, such as a `<` in a loop bound that only changes how many times a no-op runs.
Only the first two are fixed. `agents/skills/security-audit` treats `run` as it does a cargo build,
so a job that holds a token cannot start one.

## drive_tui.py

Drives the terminal interface from a script, so the parts of it that a unit test cannot reach can
be exercised anyway.

Most of the interface is wiring: a key press becomes an `Action`, the action calls into the agent,
and what comes back is drawn. The tests under `crates/tui` cover each of those pieces on its own,
and every interface bug found so far has been in the joins between them rather than in the pieces.
`/compact` shipped once with no capability to reach the model and was refused every time it was
used; the context gauge read nothing at all for a while; a summary came back and the planner
disbelieved it. None of those is visible from `cargo test`, and all three are obvious within one
scripted session.

### Running one

A script is one step per line: how long to wait, then the keys to send.

```
# Answer the trust prompt, hold four short exchanges, then summarise them.
10   y
90   say one\r
90   say two\r
90   say three\r
90   say four\r
90   /compact\r
90   what did I ask you first\r
10   /exit\r
```

```sh
cargo build
cd /tmp/scratch
contrib/drive_tui.py session.txt --squash -- target/debug/bravebot
```

The command to run goes after `--`. `-` in place of the script file reads the script from stdin.

A step's number is a timeout rather than a sleep. While a turn runs the spinner animates several
times a second, so the stream is never quiet, and the step ends as soon as it goes still. Give
each step longer than the slowest reply you expect and the script will still run at the speed of
the model.

A step that types keys ends only once the interface has written something after its last key and
then gone still. An interface that is busy writes nothing, and the next step's keys typed then
would wait on the terminal beside this step's and be read with them, which the interface does not
take as a press. A step whose keys draw nothing ends after `--answer` seconds (default 5) or its
timeout, whichever is sooner. An interface busy for longer than that without drawing can still be
sent the next step's keys while it is busy; raise `--answer` for such a script. The first step is
typed once the program has drawn something and gone still, or after `--settle` seconds (default 5)
if it draws nothing.

Any output after a step's last key counts as the interface's answer to it. An interface that
redraws as soon as a key arrives, for example to clear its input box after Enter, and then works
without drawing for longer than `--quiet` is sent the next step's keys while it is busy. The
driver cannot tell that redraw from the screen drawn once the work is done. For such an interface,
raise `--quiet` above the time the work takes, or have the interface draw while it works, as a
spinner does.

Before a step's last key, the driver reads what the earlier keys drew until the interface has been
quiet for 0.3 seconds, for at most 2 seconds, and that output does not count. An interface that is
still drawing after 2 seconds, or that draws an earlier key more than 0.3 seconds late, can still
end the step while it is busy.

### Asserting against the output

Pass `--squash`, and search for text with the spaces taken out:

```sh
contrib/drive_tui.py session.txt --squash -- target/debug/bravebot | grep -o 'summarised[0-9]*earlier'
```

This is not a terminal emulator. Escape sequences are stripped rather than interpreted, so the
characters come out in the right order and the wrong shape: a sentence the interface wrapped
across two lines arrives with a box border through the middle of it. `--squash` removes the
whitespace and the box drawing so a substring check can be trusted. `--raw FILE` keeps the
untouched capture if you want to look at what really happened.

### What it needs

A backend, like any other session. Either the configured one, or a local
[aichat](https://github.com/brave/aichat) with `BRAVE_AI_CHAT_ENDPOINT` pointed at it:

```sh
BRAVE_AI_CHAT_ENDPOINT=http://127.0.0.1:8000 contrib/drive_tui.py session.txt -- target/debug/bravebot
```

`BRAVEBOT_CONTEXT_BUDGET` is worth setting low when the thing being tested is compaction, since the
default is a hundred thousand tokens and a scripted session will not reach it.

Sessions it runs are real: they are written to `~/.bravebot/sessions` like any other, and a script that
approves a write will write the file. Run it somewhere disposable.

## terminal-screenshot.py

Turns a raw capture back into the screen a person would have seen, as text.

`--squash` is for a substring check and is unreadable as a picture: the interface draws by moving
the cursor and overwriting cells, so the bytes it wrote are not the frame it painted. Replaying
those bytes against a grid of the same size gives the frame itself, which is what a bug report
needs. A reader can act on a screen; nobody can act on a paragraph describing one.

```sh
contrib/drive_tui.py session.txt --raw capture.txt -- target/debug/bravebot
contrib/terminal-screenshot.py capture.txt
```

`--cols` and `--rows` default to the 120x40 `drive_tui.py` runs at and must match the capture
otherwise, since a frame laid out for one width replayed at another is wrong in a way that still
looks like a screen. Colour is dropped, so the output survives being quoted and searched.

The title push (`CSI 22;0t`), written before the interface's first title, and the title pop
(`CSI 23;0t`), written when it hands the terminal back, change no cell and are accepted. Every
other window operation is still named, since a resize or a move changes what the screen is.

Anything it does not model is named on stderr rather than dropped, and `--strict` exits non-zero on
one, which is the flag to use before pasting a screen into an issue. `--selftest` checks the replay
against captures whose screen is known and renders nothing; `make check-spec` runs it, because the
[check-spec skill](../agents/skills/check-spec/SKILL.md) pastes what this prints into issue bodies.

### A question asked beside a running turn

An answer landing beside a running turn does not open the view: the turn's own view stays on the
screen, and a line above the running indicator names the key that opens the answer instead
(WATCH-19 in [watching.md](../docs/specs/watching.md)). The row itself is drawn only once that key
is pressed. The chord `session.bindings().watch_name()` names (`Ctrl-L` by default) opens a list
where several rows are waiting, and the one row itself where only one is
(`crates/tui/src/state/watching.rs`'s `open_watching`), so a session with only this one aside opens
straight onto its own exchange.

Capturing this needs a backend that holds the turn's own reply back, since the capture has to be
taken while the turn is still running. The configured backend and a plain local `aichat` both
answer as soon as they can, so a stand-in that reads the request and parks rather than answering is
what the session needs for this one script. `contrib/hold-a-turn.py` is a runnable one: it never
answers a request whose last message is the prompt below, answers everything else, including
`/btw`'s own request, at once, and prints the endpoint it is listening on
(`crates/ui-bridge/tests/asking_aside.rs`'s `stub_service` speaks the same protocol, for the Rust
side's own tests).

```
# Answer the trust prompt, start a turn the stand-in holds forever, ask /btw beside it, and open
# the aside with the chord that follows it.
10   y
8    tell me something that takes a while\r
5    /btw why does fetch_page give up so soon\r
5    \x0c
15
```

```sh
contrib/hold-a-turn.py > endpoint.txt &
backend=$!
until [ -s endpoint.txt ]; do sleep 0.1; done
home=$(mktemp -d)
HOME="$home" BRAVEBOT_DEFAULT_MODEL=stub-model BRAVE_AI_CHAT_ENDPOINT="$(cat endpoint.txt)" \
  contrib/drive_tui.py session.txt --raw capture.txt --cols 100 --rows 22 -- target/debug/bravebot
contrib/terminal-screenshot.py capture.txt --cols 100 --rows 22 --strict
kill "$backend"
```

A fresh `HOME`, since a saved `/model` pick in the person's own settings file ranks above
`BRAVEBOT_DEFAULT_MODEL` (`resolve_model` in `crates/config/src/lib.rs`) and would otherwise reach a
model the stand-in does not list and cannot hold.

```
⏺ a question asked beside the work
  the answer, which the conversation has not read
  you asked
> why does fetch_page give up so soon

⏺ Nobody asked it to retry.















  aside  ·  kept  ·  q closes
```
