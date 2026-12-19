# third_party

Crates kept in the tree because bravebot changes them or must control what they start. Each is
listed in `[patch.crates-io]` in the root `Cargo.toml` and excluded from `[workspace] members`, so
the workspace lints, `cargo fmt --all` and `cargo clippy --workspace` do not apply to it.
`make check-reviewdog` does not count findings in these crates either; the organization's required
`security` check still scans them ([checks.md](../docs/development/checks.md)).

## crossterm

crossterm 0.29.0 from crates.io (MIT, `third_party/crossterm/LICENSE`), checksum
`d8b9f2e4c67f833b660cdb0a3523065869fb35570177239812ed4c905aeff87b`.

Differences from the published crate:

- `Cargo.toml` has no `[[example]]` targets and no `[dev-dependencies]`. These files of the
  published crate are not copied: `.cargo_vcs_info.json`, `.github`, `.gitignore`, `.travis.yml`,
  `CHANGELOG.md`, `Cargo.lock`, `Cargo.toml.orig`, `docs` and `examples`.
- `src/terminal/sys/unix.rs`: `size()` returns the error of the window-size query, and `tput_value`
  and `tput_size`, which started `tput` by bare name, are removed (SANDBOX-30, #3802). A stray pair
  of parentheses that rustc warns about is dropped from `window_size()`. The keyboard query returns
  the error of any poll that fails, where the published query polls again. An event reader
  that could not be set up fails every poll at once, so the published query never ends; on macOS
  that is a process whose stdin is not a terminal while `/dev/tty` is. A resize whose window-size
  query fails now ends the query too.
- `src/cursor/sys/unix.rs`: the cursor position query returns the error of a poll that fails, as
  the keyboard query above does.
- `src/event.rs`, `src/event/read.rs`, `src/terminal/sys/*.rs`: `push_input()` hands input another
  reader took off the terminal to the event queue ahead of what is still unread, as bytes on Unix
  and as `INPUT_RECORD`s on Windows, and returns how much of it was no event.
  `supports_keyboard_enhancement_within()` gives the keyboard query a timeout in place of the fixed
  two seconds. On Windows the event reader shares the mouse buttons it last saw held with
  `push_input()`, so a mouse record handed back is read as the console reader would read it. This
  is what keeps keys typed while the terminal is asked about itself at startup (INPUT-52, #3846).
  `src/event/source.rs`, `src/event/source/windows.rs` and `src/event/sys/windows/parse.rs` carry
  those mouse buttons between the readers, and `src/terminal.rs` and `src/terminal/sys.rs` export
  `supports_keyboard_enhancement_within()`.
- `src/event/source/unix/mio.rs`: after a tty read that completes no event, the read loop asks the
  tty how many bytes are queued (`FIONREAD`) and leaves for the outer poll where there are none.
  The published loop reads again, and the tty is a blocking descriptor, so that read waits for the
  next byte past the caller's timeout (INPUT-53, #3847).
- `src/event/sys/unix/parse.rs`, `src/event.rs`, `src/event/source/unix/mio.rs`,
  `src/event/source/unix/tty.rs`: an application program command, `ESC _ ... ESC \`, such as a
  terminal's late reply to the Kitty graphics query, is consumed whole as `InternalEvent::Ignored`,
  which the parser callers and `push_input()` drop, where the published parser reads it as Alt+_
  and the keys after it. A command with no `ESC \` within 4096 bytes is read as Alt+_ and then the
  bytes after `ESC _` as keys. One function, `parse_input()`, turns bytes into events for both
  readers and `push_input()` (INPUT-54, #4772).

To update it, replace `src/` and `Cargo.toml` with those of the new release, apply the changes
listed above and in the commits that touch `third_party/crossterm/src`, and run `make check-deps`.
That target unpacks the published `.crate` whose checksum is recorded above, and fails on a file
that differs from it or is not copied and that `published-differences.toml` does not list. It
also fails when that list and the "Differences" section above name different files, so change the
checksum, the version and both lists together.

## ratatui-image

ratatui-image 11.1.0 from crates.io (MIT, `third_party/ratatui-image/LICENSE`), checksum
`9593d10c61ec2007f429d1fafc4f4a19fecdbae4d06b531a2d505227fb82f5ea`.

Differences from the published crate:

- `Cargo.toml` has no `[[bin]]`, `[[example]]` or `[[bench]]` targets and no `[dev-dependencies]`.
  These files of the published crate are not copied: `.cargo_vcs_info.json`, `.envrc`, `.github`,
  `.gitignore`, `CHANGELOG.md`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `Cargo.lock`,
  `Cargo.toml.orig`, `Makefile.toml`, `README.tpl`, `benches`, `examples`, `flake.lock`,
  `flake.nix`, `release-plz.toml`, `screenshot-tests.nix`, `showcase.gif` and `src/bin`.
- `src/picker.rs`: `detect_tmux_and_outer_protocol_from_env()` no longer starts
  `tmux set -p allow-passthrough on`, which the published crate ran by bare name with the whole
  environment when `TERM` starts with `tmux` or `TERM_PROGRAM` is `tmux` (SANDBOX-30, #3853). The
  detection of tmux and the wrapping of graphics sequences for it are unchanged. Without that
  command, tmux drops the sequences until the person sets `allow-passthrough` themselves.
- `src/picker.rs`, `src/picker/cap_parser.rs`: `Picker::from_query_stdio_keeping_input()` reads
  the replies to its queries on the calling thread, stops at the timeout, and returns what it read
  that is not part of a reply: bytes on Unix, and on Windows the console's input records, read
  only while the console holds some, through a `CONIN$` handle it closes when it is done. The
  published crate read on a thread of its own on Windows, discarded everything else it read and
  left that handle open (INPUT-52, #3846).

To update it, replace `src/` and `Cargo.toml` with those of the new release, apply the changes
listed above, check that the crate's source starts no program (`grep -rn Command src build.rs`), and run
`make check-deps`. That target compares the crate with the published `.crate` whose checksum is
recorded above in the same way as for crossterm: the checksum, the version and the lists in
`published-differences.toml` and in the section above change together. A raise needs the dependency audit of
[DEP-001](../docs/best-practices/dependencies.md).
