---
id: RECLAIM
title: Provably-safe disk-space reclamation
status: normative
governs:
  - crates/session/src/reclaim.rs
  - crates/session/src/sessions.rs
  - crates/agent/src/scratch.rs
  - crates/cli/src/reclaim.rs
documented-by:
  - none (gap: user guide page for bravebot reclaim not yet written)
---

## Scope

`bravebot reclaim [--clean] [--kind targets|tmp|all] [--path <dir>] [--json]` scans and optionally
deletes disk space that can be proven safe to remove without losing local work: stale Rust
`target/` cache directories and stale bravebot-owned temporary scratch directories.

Session worktrees and delegate checkouts are out of scope for `bravebot reclaim`: they are kept
until the person removes them or the opening sweep takes an unlisted delegate checkout
([CHECKOUT-15](checkouts.md#CHECKOUT-15), [CHECKOUT-16](checkouts.md#CHECKOUT-16),
[WORKTREE-8](worktrees.md#WORKTREE-8)).

## Clauses

<a id="RECLAIM-1"></a>
### RECLAIM-1: dry-run by default, with explicit `--clean`, `--kind`, `--path` and `--json`

`bravebot reclaim` runs in dry-run mode unless `--clean` is passed. Dry-run scans candidates and
prints each reclaimable item (kind, printable path, size in bytes, and reason) and each kept item
(kind, printable path, and why it was kept), deleting nothing.

`--kind` accepts `targets`, `tmp`, or `all` (default `all`). `--path <dir>` names an explicit
directory to scan for Rust `target/` caches. `--json` prints a structured JSON report. Under
`--clean`, the command exits non-zero if any removal fails.

`verified-by: bravebot_session::reclaim::reclaim_dry_run_deletes_nothing_and_reports_targets_and_tmp`
`verified-by: bravebot_cli::reclaim::reclaim_cli_parses_flags_and_emits_json`

<a id="RECLAIM-2"></a>
### RECLAIM-2: `--clean` re-verifies every safety check before each removal and fails closed

Before deleting any item, `clean` re-runs every safety check for that item and holds any advisory
lock across the removal. If an item's state changed between `scan` and `clean`, it is skipped and
reported in `kept` with the reason rather than removed. Any removal error is reported in `failed`
and causes `bravebot reclaim --clean` to exit non-zero.

Live session checks resolve records through `sessions_root()` (honouring a chosen sessions root),
checking both the current project key and any earlier key without mutating the filesystem. When no
sessions root can be determined or a sessions directory cannot be read, reclaim fails closed and
keeps the candidate. On Linux, reclaim also inspects `/proc` file descriptors and working
directories of other processes and keeps any directory held open by a running process.

`verified-by: bravebot_session::reclaim::reclaim_re_verifies_before_deleting_on_clean_and_keeps_modified_target`
`verified-by: bravebot_session::reclaim::reclaim_keeps_target_when_sessions_root_missing_or_live_session_in_chosen_root`
`verified-by: bravebot_session::reclaim::reclaim_proc_check_detects_open_descriptor_inside_target`

<a id="RECLAIM-3"></a>
### RECLAIM-3: platforms without advisory directory locks keep candidates untouched

On platforms that lack Unix advisory directory locks and owner checks (Windows), `bravebot reclaim`
reports candidates as kept with `"no lock on this platform"` and deletes nothing. Session worktrees
and delegate checkouts are never removed by `bravebot reclaim` on any platform
([CHECKOUT-15](checkouts.md#CHECKOUT-15), [WORKTREE-8](worktrees.md#WORKTREE-8)).

`verified-by: bravebot_session::reclaim::reclaim_keeps_items_when_platform_lacks_locks`

<a id="RECLAIM-4"></a>
### RECLAIM-4: Rust `target/` caches require `CACHEDIR.TAG`, sibling `Cargo.toml`, age and no live session

A directory named `target` is reclaimable under `--kind targets` only when all of the following
hold:

- It is a plain directory owned by the current user, never a symlink.
- Its parent contains a plain `Cargo.toml` file (not a symlink).
- It contains a plain `CACHEDIR.TAG` file opened without following links whose first 43 bytes equal
  the standard `Signature: 8a477f597d28d172789f06886806bc55` header.
- Its newest inspected modification time is at least 3 days old. Inspection fails closed and keeps
  the directory if any entry is unreadable or the directory exceeds the entry inspection cap.
- No live session holds its enclosing project or checkout, and when inside `<state>/checkouts/` the
  checkout's advisory lock is acquired and held across removal.
- No active Cargo build holds a `.cargo-lock` advisory lock inside it (checked non-blockingly on
  Unix without following symlinks).
- No running process holds a working directory or open file descriptor inside it on Linux.

When `--path <dir>` is given, scanning is bounded to `<dir>` (depth 4, 20,000 directories). Without
`--path`, scanning walks up from the current directory to the nearest project root (`.git` or
`Cargo.toml`) and also checks `<state>/checkouts/`. Without `--path`, reclaim never walks `$HOME`
or any ancestor of `$HOME` unless that directory itself directly holds `.git` or `Cargo.toml`.

`verified-by: bravebot_session::reclaim::reclaim_targets_requires_cachedir_tag_cargo_toml_and_min_age`
`verified-by: bravebot_session::reclaim::reclaim_keeps_target_when_entry_cap_exceeded_fail_closed`
`verified-by: bravebot_session::reclaim::reclaim_handles_large_target_debug_deps_over_two_thousand_files`
`verified-by: bravebot_session::reclaim::reclaim_keeps_target_in_locked_checkout_and_removes_when_unlocked`
`verified-by: bravebot_session::reclaim::reclaim_keeps_target_when_cargo_lock_is_held`
`verified-by: bravebot_session::reclaim::reclaim_resolve_target_root_refuses_home_without_explicit_path`

<a id="RECLAIM-5"></a>
### RECLAIM-5: temporary directories require exact bravebot naming, ownership, advisory lock and age

A temporary directory is reclaimable under `--kind tmp` only when it sits in a bravebot temporary
root, its name matches an exact bravebot scratch directory pattern
(`bravebot-<kind>-<pid>-<stamp>-<n>`, where `<kind>` is `session`, `server`, or `checkouts` and
`<pid>`, `<stamp>`, `<n>` are ASCII digit segments), it is a plain directory owned by the current
user with `0700` permissions, its advisory `flock` is acquired without blocking (on Linux and
macOS), it has no live process referencing it on Linux, and its newest modification time is at least
3 days old. On Windows, `tmp` items are reported kept with `"no lock on this platform"`.

`verified-by: bravebot_session::reclaim::reclaim_tmp_only_removes_stale_abandoned_bravebot_dirs`
`verified-by: bravebot_session::reclaim::reclaim_keeps_items_when_platform_lacks_locks`

<a id="RECLAIM-6"></a>
### RECLAIM-6: standalone CLI maintenance scope, no symlink following, and no subprocesses

`bravebot reclaim` is a standalone CLI maintenance command that feeds no model and produces no
planner input (the inverse-mistake scope in
[reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md)). It inspects only filesystem
metadata, advisory locks, session record locks, `/proc` links on Linux, and the 43-byte
`CACHEDIR.TAG` signature header.

Reclaim never follows symlinks when scanning, validating, opening `CACHEDIR.TAG`, locking, or
removing directories, and starts no external subprocesses ([SANDBOX-30](sandboxing.md#SANDBOX-30)).

`verified-by: bravebot_session::reclaim::reclaim_never_follows_symlinks_for_targets_or_tmp`
