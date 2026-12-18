# Testing

The gates a change has to pass, and the drivers that prove the window works. Setup is in the [README](../README.md).

## Backend v0.9.0 compatibility

The bridge crates are members of this workspace, so the agent they compile against is
whatever the tree is at.
Session storage and audit types come from `bravebot-session`; watches come from
`bravebot-agent`. Command approvals show any reference routed to standard input,
and network diagnostics include every certificate trust problem reported upstream.
The bridge uses policy-audited model-list decoding and Bedrock's per-model names and
context windows. Trust maps are rooted in the session project. Resuming a terminal
session preserves its saved side conversations and rewind checkpoints.
The UI presents fetch, language-server, plan, credential-exposure, allowed-hosts and MCP approvals. A
session's first turn or first plan run starts the MCP servers its settings request.
`crates/ui-bridge/tests/servers.rs` drives that turn, and `crates/ui-bridge/tests/manifest.rs`
that run, through the binary against a stub HTTP MCP server and a stub model.

Vetted reads now have one-time approval cards, existing output/path approvals include checker
advice, and write approvals show the processor's remark beside the diff.

## Current regression checks

### Writing selectors for Leo controls

Most controls are Leo custom elements whose real `<button>`, `<input>` or `<textarea>` sits
in a shadow root. Playwright's role, label and CSS locators pierce it, but a few habits
matter:

- Find controls by role and accessible name (`getByRole('button', { name: 'Close audit
  inspector' })`) or by `data-test`, not by tag. A class lands on the host, so
  `.tree-tool.dotfiles` names the host and `.tree-find input` names the field inside it.
- `fill` and `press` need the field, not the host: `.composer textarea` works; a bare
  `.session-find` does not.
- A focused Leo control is reported as its host by `document.activeElement`. Compare the
  host as well as the element (`el === document.activeElement ||
  el.getRootNode().host === document.activeElement`).
- Selected and open state is on the element Leo draws: a segmented control's items are
  `[role="option"]` with an `aria-selected` attribute, and a collapse's state is the `open`
  property of the `<details>` in its shadow root.
- A dialog is `getByRole('dialog', { name })`; Leo draws its box in the top layer, so measure
  it through `shadowRoot.querySelector('dialog')`.
- An approving button on a decision card stays shut until the rows it rests on have been on
  screen (PROMPT-4), and a shut Leo button is `aria-disabled`, which Playwright's `isDisabled`
  and `isEnabled` do not read. A driver that approves a card taller than its window scrolls the
  card through first, or waits for `.approve:not([aria-disabled="true"])`.


- `pnpm run drive:manual-walkthrough`: the manual 0.9 verification through the real app
  and backend, with a local model fixture. Runs in CI; detailed coverage is below.
- `pnpm run drive:prototype`: the desktop as a client of `bravebot-host`, through the real host, the
  real app and a model service the script serves itself. The host starts the desktop and the host
  test client, which stands in for a phone and is read from the host's own output, so the window is
  not the only witness. Both see one session and each view names the client that acted last; a
  message the other client sent is in the window with no send from it; the desktop answers a write
  the other client's turn asks about; the phone cancels one turn and the desktop another, and each is
  named in the other's view; a send during a turn is
  refused as busy and the draft stays in the box; and closing the window leaves the session and its
  turn running. No paid inference. Not run in CI yet. See
  [desktop prototype mode](../../docs/design/mobile/desktop-prototype.md).
- `pnpm run drive:prototype-phones`: the desktop as a client of `bravebot-host` listening on
  loopback, with the command-line phone paired through the host's input and watching the desktop's
  session. The trust question and a fetch each show a box for the phone, unticked; the script ticks
  it, answers yes and reads off the phone that it was not stopped. A second fetch answered yes with
  the box left unticked stops the phone, which the script reads off the phone. The phone is then
  approved again on the host, ticked on a third fetch and revoked while that question waits, and its
  row stays, unticked and disabled. In a second session a new phone is ticked on a fetch and
  revoked, and another phone paired under the same name joins: its box is unticked and the yes stops
  it. Pictures of the questions are kept in light and dark. No paid
  inference. Not run in CI yet.
- After building, `node scripts/drive-agent-settings.mjs`: 0.9 settings, hook forms and
  conflicts, watch controls, approval evidence, background cancellation, context/failure
  states, focus restoration and narrow layouts. Uses deterministic IPC fixtures.
- `pnpm run drive:fetch`: a fetch the planner asks for, through the real app and bridge,
  against a model service and a website the script serves itself. The website is the
  witness: an approval sends one request to the host the card showed, a refusal sends none,
  and an earlier approval does not answer a later fetch. A redirect to another host is asked
  about in a card that names the host it was approved for, and a yes or a no to it is read
  off the website the same way. No paid inference.
- `pnpm run drive:language-server`: a language server the planner asks for, through the real
  app and bridge, against a model service and a server the script supplies. The server is
  the witness: an approval starts one process, the next message asks nobody and starts none,
  and the process has ended once the app has closed. No paid inference. Not for Windows.
- `pnpm run drive:exposure`: a read of a file holding a credential, through the real app and
  bridge, against a model service the script serves itself. An approval hands the model the
  file, a refusal keeps it back, and a new conversation asks again. The script checks that
  the value is nowhere in the window's markup at any point. No paid inference.
- `pnpm run drive:rules`: permission rules from settings files, through the real app and
  bridge, against a model service and a website the script serves itself. A host the person's
  file allows is fetched with no card, a host a rule refuses is neither asked about nor
  fetched, and the banner names what is not in force. No paid inference.
- `pnpm run drive:rule-check`: the Permissions panel's rule check, through the real app and
  bridge, against a model service the script serves itself. `Bash git push` is refused by the
  person's own deny rule, named with its file and reason, and a checkout's ungranted allow rule
  is named as not in force. Screenshots of both answers, light and dark. No paid inference.
- `pnpm run drive:permission-mode`: the composer's permission mode, through the real app and
  bridge, against a model service the script serves itself, in a directory nobody trusted.
  Accepting edits writes with no card and still asks about a command, the control works while a
  turn runs, plan mode writes nothing and asks nothing, bypass writes and runs with no card, and
  the Chat menu item walks the modes. Bypass is absent where `permissions.bypassUnreachable` is
  set, and entering it with auto-vetting on adds a transcript line. No paid inference.
- `pnpm run drive:sandbox-mode`: the composer's sandbox mode, through the real app and bridge,
  against a model service the script serves itself, in a directory nobody trusted. A session opens
  in workspace-write, the menu offers workspace-write, read-only and strict and no way to turn the sandbox off, and where
  the platform confines a program, a program the agent runs is held to the mode chosen for its turn.
  The script writes two small files under the real home and removes them. No paid inference.
- `pnpm run drive:spend-limit`: the composer's spend limit (TURN-8), through the real app and
  bridge, against a model service the script serves itself. A small limit set in the composer
  brings up the limit question before the turn's second request, and answering "go on without a
  limit" clears the control. No paid inference.
- After building, `node scripts/drive-agent-rpc.mjs`: an actual automatic watch turn against
  a local fake gateway, real lifecycle hook subprocesses, context measurements and stop/close.
  Uses an isolated agent home; no paid inference or real credentials.
- `pnpm run build`: bridge and secure-file helper builds, TypeScript, and Electron bundles.
- `make check-ui` from the repository root, or `node --test scripts/*.test.mjs` here after an
  install and a `cargo build -p bravebot-ui-files`: renderer state, models, file access,
  memory retention, bot grounding, avatar motion and traits, and the delay before a loading row
  shows. File tests use the actual
  secure-file helper, the grounding tests included: they assert that a briefing names the
  memory file and quotes no byte of it, and that a link at the memory path or at the
  briefing path is refused or displaced rather than followed. `marking.test.mjs` needs no
  build: it renders the transcript's own components through `react-dom/server` and asserts
  on the markup, which is what pins the three properties
  [LAYER-5](../../docs/specs/layering.md#LAYER-5) states for this surface.
  `schedule-command.test.mjs` pins the `/schedule` line in the composer: which typed lines go to the
  bridge as `schedule.command`, that the answer is drawn as a transcript row and never sent to the
  model, and that a `schedule.ran` event draws the line a `run-now` ends with.
- `allow-list.test.mjs` pins the rules for the methods the window may send, which `src/main/index.ts`
  lists in one `const ALLOWED = new Set([...])` literal: no name approves or decides (in any
  capitalisation), `models.list` is there, no name is listed twice, and a `//` comment inside the
  literal does not change which names are read. The rule on `approve` and `decide` is a naming check:
  it stops a method whose name says it approves or decides from being added without a person
  noticing. The `*.reply` methods carry the person's answers through the window, and
  `session-directory.test.mjs` classifies each of them and fails for a name added to the literal and
  not classified there. Nothing counts the names. `scripts/allow-list.mjs` reads the literal for
  `allow-list.test.mjs`, `session-directory.test.mjs` and `drive:menu`, so the three mean the same
  list. Seven other tests match text inside the literal with checks of their own. Every reader cuts
  the literal at its first closing bracket, so keep a `]` out of a comment inside it.
- `single-instance.test.mjs` and `single-instance-electron.test.mjs` pin the one-instance rule. The
  first runs `src/main/single-instance.ts` against a fake `app` and fake windows (a launch that does
  not get the lock quits, a second launch restores, shows and focuses a minimised main window,
  builds one when there is none, never raises another window, and reads nothing the second process
  passed) and reads `src/main/index.ts` as text for the lock coming before every window, bridge and
  state read. The second starts the real Electron on Linux under `xvfb-run`, on one
  `--user-data-dir` and on another: the second launch on a profile exits 0 with no window, the first
  stays and raises its window, a launch on another profile runs beside it, and a restart through
  `relaunchUnlessRunning` starts a process that holds the lock. Elsewhere it prints `skipped`, and
  under `CI` on Linux a missing `xvfb-run` or Electron fails it. On macOS or Windows,
  `SINGLE_INSTANCE_ELECTRON=1 node --test scripts/single-instance-electron.test.mjs` runs it on the
  desktop with scratch profiles, `HOME` and `BRAVEBOT_HOME`; it opens and closes small windows.
- After building, `node scripts/drive-turn-details.mjs`: notices, completed-turn usage,
  live and unavailable audits, background delivery, disclosure persistence, cancellation,
  focus restoration and the narrow context drawer, using an isolated profile and synthetic events.
- After building, `node scripts/drive-agents.mjs`: the Agents list with a finished agent's note
  under its task and none under a working one's (VIEW-36, GROUND-3), saved in light and dark to
  `/tmp/bravebot-ui`, using an isolated profile and synthetic events.
- From `ui`, run `node --test scripts/team-board.test.mjs scripts/agent-settings.test.mjs scripts/agents.test.mjs scripts/session-directory.test.mjs`
  for board state, the swarm switch, the separate Agents view and the renderer method list.
  After building, use `node scripts/drive-agent-settings.mjs` to check the switch, a failed
  save and a selected override. Use `node scripts/drive-team-board.mjs` for the board UI with a
  mocked bridge (`make check-ui-walkthrough`).
- With the debug bridge and desktop built, `node scripts/drive-team-board-live.mjs` runs the real
  bridge and agent with disposable profiles and a loopback model service. The first chat declares
  a board, holds new starts while a delegate finishes, resumes, and reopens the saved dependency
  graph without another model call. The test starts with the inspector folded. It checks automatic
  opening, recovery from three empty appends with a read-only status request, the details of each
  attempt, and a tool-free response when the planner persists. This is part of `make check-ui-linux-drivers`.
  - `team-board-live-scenarios.mjs` then seeds separate chats through the bridge, changing the
    graph only in closed test records. It checks cancelled and confirmed retries, isolated
    sessions with identical task IDs, a selected non-default model for delegates and tool-free
    reports, saved activity and rewind labels, and selection across the 1120 px layout breakpoint.
    The model service holds both delegate replies while the target rises. A typed follow-up
    switches the model back and provides a fork point to verify prompt numbering.
  - Accept, decline and skip run in separate chats. The test checks actual delegate requests and
    saved decisions. A separate worker is interrupted with protected work in progress. A fresh
    bridge restores the accepted pair and the last target saved to disk. A live edit with
    `persisted: null` makes no guarantee about recovery.
  - On Linux without a display, run `xvfb-run -a node scripts/drive-team-board-live.mjs`.
    Screenshots named `team-board-live-*.png` go to `/tmp/bravebot-ui` by default.
- For an end-to-end check, open two chats with an isolated home. Enable swarm, create a board
  in one chat, append a dependent task, then hold and resume. Check a declined and an accepted
  checkpoint, cancel a retry preview and confirm a fresh one. Switch chats and reopen the first.
  Check that no task or pending action crosses chats. Exercise the keyboard in a narrow window
  and review both themes. Distinguish simulated bridge events from a run through the real driver.
- `cargo test --all` and `cargo clippy --all-targets --all-features -- -D warnings`: bridge
  and secure-file helper gates, including deterministic parent-directory replacement attacks.
- After building, `node scripts/drive-ux-acceptance.mjs`, `node scripts/drive-bot-history.mjs`,
  and `node scripts/drive-models.mjs`: isolated Electron acceptance checks with deterministic
  provider replies. These cover the current tab layout, search, history, drafts, approvals,
  memory, and model selection. Command approvals include the resolved execution plan and
  files written by redirections. `drive-ux-acceptance`, `drive-bot-history` and
  `drive-conversation-workflow` build their profile and install their bridge replies through
  `scripts/acceptance-fixture.mjs`, so a method the bridge gains is added to the fixture once.
  The same module holds the `agent.info` and `models.list` answers that `drive-visual`,
  `drive-perf`, `drive-shown` and `drive-session-list` send.
- `node scripts/drive-secure-files.mjs`: real preview and memory IPC, symlink rejection,
  edit conflicts, history deletion and bot recreation, without model calls. To verify packaging,
  build with `node scripts/package.mjs`, then set `SECURE_FILES_APP` to the packaged executable
  when running the same driver. Both `bravebot-rpc` and `bravebot-ui-files` must ship in Resources.
- After building, `node scripts/drive-at-mentions.mjs` (`npm run drive:at-mentions`): the `@`
  list, its keys and Enter's two meanings in the real app against the real bridge and a model
  service the script serves, the file the model was sent, the **Read** row, `@../outside.txt`
  refused at send, and a bot's own conversation reading and listing the bot's home folder and
  refusing a name from the project. Disposable `HOME` and profile; screenshots of the
  list in light and dark. The rules themselves are the terminal's, pinned in `crates/mentions`, and
  the bridge's `mentions.offer`, `mentions.take`, `mentions.named` and `turn.send` refusals in
  `crates/ui-bridge/tests/mentions.rs`.
- After building, `node scripts/drive-bot-summon.mjs` (`npm run drive:bot-summon`): a bot picked
  from the `@` list answering one message in a project's chat and one in another bot's
  conversation under its label, the next turn running as before, the summoned bot's
  **Replied to** cards opening the reply, and the channel refusing what a window sends it
  directly (an unknown or archived bot, a malformed request, the conversation's own bot) and
  recording nothing for a summoned turn that fails
  ([MEMORY-14](../../docs/specs/definition-memory.md#MEMORY-14)). The real app and bridge against
  a model service the script serves; which definition a turn ran under is read off the sentence
  the agent adds for it. Disposable `HOME` and profile; screenshots of the list, the draft, the
  sent message, the label and the cards in light and dark.
- For a change to the agent crates the bridge links, `cargo test --all --locked` from the
  repository root covers both sides in one run.
  On Apple Silicon with an Intel Rust toolchain, add `--target aarch64-apple-darwin`
  and `--config 'target.aarch64-apple-darwin.runner=["/usr/bin/arch","-arm64"]'`
  (install the target with `rustup target add aarch64-apple-darwin`). The upstream confinement tests
  need native subprocesses: translated binaries can fail with `Failed to open libRosettaRuntime`.

The session-store and confinement tests need filesystem and subprocess access outside the
Codex sandbox. A missing temporary session record under that sandbox is not a passing test;
rerun with the required access.

The Rust side has eight integration suites under `crates/ui-bridge/tests/`: the protocol
projections, dispatch, the layering rules the crate docs describe, and the refusal
guarantees that the security model rests on.

The interface is tested by **driving the real window** with Playwright, because the things
worth asserting here are the ones a screenshot cannot show — that a fold passes through
intermediate heights rather than snapping, that a column comes back at the width it left
at, that a control keeps keyboard focus through an animation.

| Command | Covers |
| --- | --- |
| `pnpm run drive` | Launch, list sessions, filter them by title and project, group them by checkout, fold one away, start one from a heading, open one |
| `pnpm run drive:session-list` | A list of 260 sessions: that it draws a page and a **Show more** row that moves focus to the first row it drew, that search reaches past the page, that the open session and a working one stay drawn past the page, that grouped every checkout keeps a heading counting all its sessions and a **Show more** row of its own, that the archive has its own page, and that a row's actions menu is mounted only while open and opens, shuts and returns focus by mouse and keyboard |
| `pnpm run drive:background-sessions` | The background sessions section ([BG-17](../../docs/specs/background-sessions.md#BG-17)) against a mocked `background.list`: a heading for each state in BG-16 order with its count, the short id, name, time and state words of a row, a long name cut with an ellipsis, the directory and last prompt of the selected row, the selected row moving under its new heading when its state changes between reads, the copy action putting `bravebot attach <short id>` on the clipboard as the section's only action, no reads while the Bots tab hides the list, and the section hidden while the roster is empty. Screenshots in light and dark |
| `node scripts/drive-close-chat.mjs` (after `pnpm run bridge && pnpm exec electron-vite build`) | **Close Chat** on a chat row's right-click menu, through the real menu and command router against a mocked bridge: a chat still working behind the open one is closed from its own row (the agent is told to close its handle, its working mark goes, the open chat stays open), as is a draft behind the open one, whose row id is the draft's and not a record's; the open draft's own row closes it; a row nothing is open for closes nothing |
| `node scripts/drive-window-lifecycle.mjs` (after `pnpm run bridge && pnpm exec electron-vite build`; macOS only, it skips elsewhere because closing the last window quits the app) | **File › New Chat** after the main window was closed, twice, in real Electron with a scratch profile and state directory and a mocked bridge: no uncaught exception in the main process, Close Chat, Send, Cancel Turn and Find are greyed with no window while New Chat stays enabled, a command that needs a window builds none, and New Chat builds one window whose page starts a chat. The unit-level cases (a fake `electron`, Open Recent, a late close of an earlier window, a context menu with no window) are in `scripts/menu-window.test.mjs`, run by `node --test scripts/*.test.mjs` |
| `pnpm run drive:window-fault` | A failure of the page ([DIAG-10](../../docs/specs/diagnostic-log.md#DIAG-10)), in a real window with a real agent and a scratch state directory: the browser refuses one `removeChild` with a `NotFoundError`, as it does when a node React expects to find has gone, and the window shows the fault screen, as an alert, with the error and the components React was drawing, writes one `window.fault` line holding the kind and the error's name and nothing of its message, and comes back on **Reload**. Screenshots in light and dark |
| `pnpm run drive:pointer-crash` | The renderer process survives the pointer ([#3581](https://github.com/brave/bravebot/issues/3581)), in a real window with a real agent, a scratch state directory and Playwright's mouse: a session is written through the window, its record is marked as the terminal's, and in a window short enough that the inspector column scrolls the pointer is swept over the transcript in 8 launches (`POINTER_RUNS`). A page that ends (`crash` event, `window.fault kind=renderer_gone` line) fails the run. Not covered: the operating system's own pointer, which an attempt to post with CoreGraphics did not deliver to the page. The rule it protects is also pinned by `scripts/context-column-contain.test.mjs` |
| `pnpm run drive:resize` | Divider drags, the clamps, keyboard resizing, persistence |
| `pnpm run drive:columns` | Folding each side column, and what is remembered |
| `pnpm run drive:panels` | The context panels, the Overview and Files tabs, and the transcript's tool runs on the real profile. First, on an isolated profile with the acceptance fixture's bridge: the Choose sections checklist, that a panel turned off is kept in `bravebot-ui.json` and still off after a relaunch, and every section off. Screenshots in light and dark. |
| `pnpm run drive:markdown` | Markdown rendering, light and dark |
| `pnpm run drive:providers` | Settings › Providers second in the list, Fix and the arrow keys choosing an account, hiding a model and a service, moving rows by drag and by keyboard, the model picker leaving out what was hidden in the chosen order, and Reset to defaults keeping the sign-in. Screenshots at the default and minimum size and in dark. Isolated profile, deterministic bridge. |
| `pnpm run drive:models` | Model defaults, composer placement, search and keyboard selection, the service rail and its marks, search across services, the Reasoning column by click and keyboard, turn payload, per-conversation persistence, and discovery error recovery. A warning of the model list, drawn with the command it names as code in the code type role, at the window's size and at its minimum. Also bot creation, Avatar refresh and layout, saved bot models, composer changes, and persistence after reload. Uses deterministic replies without paid inference. |
| `pnpm run drive:run` | Approving a command from the window, end to end through a live turn |
| `pnpm run drive:fetch` | Approving and refusing a fetch, and a redirect to another host, from the window, end to end, against a local model service and website |
| `pnpm run drive:language` | Choosing the window's language in Settings ▸ General: saved where `/language` keeps it, read from the next start, Automatic removing it, a choice that cannot be saved, `BRAVEBOT_LOCALE` outranking it, and Restart held back while a turn runs. Every row's layout in English and French, light and dark; screenshots in `$TMPDIR/bravebot-language` |
| `pnpm run drive:crash-reports` | The crash reports notice and switch ([CRASH-11](../../docs/specs/crash-reports.md#CRASH-11), [CRASH-12](../../docs/specs/crash-reports.md#CRASH-12)), on a bridge built with a submission address, which `build-bridge.sh` leaves out of its check builds: the first launch that is reporting says so once under the welcome with a More toggle, a second launch and a launch the terminal already told say nothing, the switch in Settings ▸ General ▸ Privacy writes `crashReports` into the person's own file and keeps the other keys, and `BRAVEBOT_CRASH_REPORTS=0` shows it off and locked with the variable's name, writes nothing and records no notice. Screenshots in light and dark in `$TMPDIR/bravebot-crash-reports`. Run `pnpm run build` afterwards to put back the bridge a development build uses |
| `pnpm run drive:language-server` | Starting a language server from the window, that it is kept for the conversation, and that it ends with the app |
| `pnpm run drive:exposure` | Answering a read that would expose a credential, and that the value is never drawn |
| `pnpm run drive:shown` | That no decision card takes an approval before the rows it rests on have been on screen: every kind drawn too tall for a 900x560 window, come to with no smooth scroll and without the transcript passing across it, shut until scrolled through, shut again on a change of width, deaf to a press while shut, and a refusal taken at once; and that rows swept through under the file-drop overlay count for nothing until the drag ends. Screenshots of a card waiting and read, light and dark |
| `pnpm run drive:rules` | Permission rules from settings files: what is refused, what is not asked, and what is reported as not in force |
| `pnpm run drive:rule-check` | Which rule decides a call, asked in the Permissions panel: the decision, rule, file, reason and a checkout rule not in force |
| `pnpm run drive:permission-mode` | The composer's permission mode: accepting edits, plan mode, a change while a turn runs, and the menu shortcut |
| `pnpm run drive:sandbox-mode` | The composer's sandbox mode: the menu offers workspace-write, read-only and strict and no way to turn the sandbox off, and a program is held to the mode chosen for its turn |
| `pnpm run drive:spend-limit` | The composer's spend limit: a small limit brings up the limit question, and going on without a limit clears the control |
| `pnpm run drive:agent-picker` | The composer's agent control: Default and the agents are listed, a name that is gone is refused, two turns run under the picked agent, and the name is fixed after the first. The same for a reopened chat and the `agent` setting, an agent that is gone, and one whose model cannot be used. Screenshots light and dark |
| `pnpm run drive:ask` | Answering a series of questions the planner asks, likewise live |
| `pnpm run drive:menu` | The application menu: what it offers, what it greys, and what it refuses to offer |
| `pnpm run drive:export` | Exporting a conversation to text, Markdown and PDF, with and without the tool calls, and what the file leaves out either way |
| `pnpm run drive:fork` | Cutting a session in two: that the fork holds the right half and the session it came from is untouched |
| `pnpm run drive:rewind` | Undo and rewind from each entry point against the real bridge: the file back on disk, the turn gone from the transcript, its prompt in the composer, the coverage warning for a command, and every entry point greyed while a turn runs |
| `pnpm run drive:note-changelog-awake` | Help > Release Notes as plain text, Chat > Add Note into the Notes panel as typed, and Keep Computer Awake During Turns: Cancel leaves it off, Enable holds Electron's power-save blocker only while a turn runs, and it is not asked again |
| `pnpm run drive:tree` | The file tree: listing, expanding, the dotfile toggle, the name filter, and that a session with no root and a symlink out of the project both list nothing |
| `pnpm run drive:theme` | Appearance: System / Light / Dark painting and persistence, legacy palette fallback, and the export renderer's light-only guarantee |
| `pnpm run drive:bots` | Bots: that the column has two lists and remembers which, that a bot survives a relaunch with what was typed into it, and that two bots have different faces while one bot keeps its own across a rename, asserted on the *form* the seed built, since the face is turning while it is looked at. Also the archive: that a bot put away survives field-for-field and comes back as itself, and that deleting one asks before it does anything |
| `pnpm run drive:packaged` | A built `.app`: that a release hides the developer items and finds its agent |
| `pnpm run drive:bot-turn` | A live turn as a bot: that a purpose nobody typed reaches the model, that the memory file is real and in the bot's home folder, and that reopening the bot resumes the same session |
| `pnpm run drive:bot-memory` | That a bot is asked to keep its memory current without anybody asking it to: that one which has gone quiet is handed its briefing again with a line saying so, that the count resets on the nudge rather than on every turn, and that a prompt somebody typed to read like the app's own house-keeping is drawn as a prompt in a reopened transcript, with its words and the cut that is taken on its ordinal |
| `pnpm run drive:bot-summon` | Summoning a bot with `@` for one message, in a project's chat and in another bot's conversation: the label on its reply, the next turn answered as before, and the **Replied to** cards in its own conversation. Stub model service, disposable profile |
| `pnpm run drive:visual` | The gallery: every surface as screenshots, in light and dark, with a hit-target audit and forced-colours captures; see [below](#the-visual-gallery) |
| `pnpm run drive:perf` | The performance budgets on a 1,000-session list and a 500-entry transcript; see [below](#performance-budgets) |
| `node scripts/drive-turn.mjs` | A live inference request through the window, to prove the binary carries its credentials rather than inheriting them |
| `node scripts/drive-models-live.mjs` | Live inference before and after changing the conversation model, checking which model the agent actually used |
| `scripts/smoke-turn.sh` | A live turn straight through `bravebot-rpc`, no app |

`drive:menu` cannot press a menu's own keystroke: Playwright's keyboard reaches the web
contents over CDP, and an AppKit key equivalent never sees it. So it asserts the accelerator
*string* as a contract and drives the effect by clicking the item. The packaged case it cannot reach at all, because it drives a checkout;
`drive:packaged` covers that separately, against a real bundle. What is left for a hand is
⌘C/⌘V actually reaching the composer — the role assertion proves the item is there, only a
person proves the keystroke arrives.

`drive:menu` checks the same allow-list for the same two rules through `scripts/allow-list.mjs`, and
it is not run in CI: it needs Electron, and it reads a macOS bundle's `Info.plist`. It sends one
prompt to a model service the script serves, so the transcript holds a prompt and a reply, and it
right-clicks both: the reply's menu must offer copy alone, and the prompt's menu copy, fork and
rewind. `drive:fork` asserts the reply's menu and a prompt's copy and fork on a real profile, and only
when a stored session holds two prompts.

Each driver launches the app, prints a line per assertion and leaves screenshots under
`/tmp/bravebot-ui/` or a driver-specific path in `/tmp`. Eight of the checks cost real tokens:
`drive:markdown`, `drive:run`, `drive:ask`, `drive:bot-turn`, `drive:bot-memory`, `drive-turn.mjs`,
`drive-models-live.mjs` and `smoke-turn.sh` send an
actual prompt. Live checks require backend credentials from the process environment or compiled
into the agent binary; the UI's setup help does not store credentials. See
[setup](setup.md#credentials).

Some older drivers share the default profile's `bravebot-ui.json`, so one that leaves a column folded — or a panel turned off —
would make the next one's measurements meaningless. `drive-columns.mjs` normalises the columns at
the start of a run and puts them back at the end, `drive-panels.mjs` turns every panel back on
before it measures one and again before it finishes, and `drive-tree.mjs` puts the file tree back
on before it tests it. Anything new in this
area should do the same, and a driver that seeds a fixture should replace its own key rather than
the file: the other keys are somebody's arrangement of this window.

`drive-theme.mjs` does the same for the `theme` key. It also verifies that the export document is
pinned to light and that its renderer bundle cannot switch appearance at runtime.

### Which drivers touch your real profile

The app is one instance per profile (`--user-data-dir`, or the default `userData`). A driver that
launches without `--user-data-dir` while the app is open on the default profile, for example from
`pnpm run dev`, now exits at once and the open app raises its window. A driver with a profile of its
own, which is every driver that sets `--user-data-dir`, runs beside any other instance.

**Many drivers run against the real user profile.** A driver that launches Electron without
`--user-data-dir` uses the app's real `userData`, so it reads and writes your `bravebot-ui.json`
(columns, bots, recents, theme) and `experience.json`, and the agent it starts uses your `HOME`,
which means your real `~/.bravebot` sessions, history and configuration. Read a driver before
running it, and do not run one you have not read on a machine whose bots or sessions you care
about. These launch without `--user-data-dir`. All but `drive`, `drive-packaged` and `drive-smoke`
launch through `scripts/drive-support.mjs`, whose `launch` and `launchLive` use the real profile:

`drive`, `drive-ask`, `drive-columns`, `drive-export`, `drive-fork`, `drive-markdown`,
`drive-packaged`, `drive-panels`, `drive-resize`, `drive-run`, `drive-smoke`, `drive-theme`,
`drive-tree` and `drive-turn`.

`drive-support.mjs` also exports the selectors the drivers share: the composer's text box
(`COMPOSER_INPUT`, `COMPOSER_IDLE`, and its accessible name `COMPOSER_NAME`), its send button
(`COMPOSER_SEND`), the left column's tabs (`SIDEBAR_TAB`), an agent reply in the transcript
(`ASSISTANT_BUBBLE`), a prompt from the person (`USER_BUBBLE`), a bot row's open button
(`BOT_OPEN_BUTTON`), the greeting on a bot's page
(`BOT_GREETING`), the yes on a trust question (`TRUST_APPROVE`), and the answering buttons of a
question in a `.confirm-actions` row (`CONFIRM_BUTTON`, `APPROVE_BUTTON` and `REJECT_BUTTON`). A markup change to any of them
is made there and in the test that pins them to the renderer.

It also exports the steps that open the first session: `openFirstSession(app, page, { settle })` skips the
run when the profile has no session, clicks the first one and answers its trust question, and
`sessionsOrSkip` and `approveTrustIfAsked` are its two halves for a driver that opens sessions another way.

The drivers that hold a model reply while they act (`drive-aside`, `drive-aside-staged` and
`drive-manifest`) take `heldTurns()` from it, which returns `{ hold, release, waiting }`, and poll with
`untilIn(page, tries)`, which returns `until(check, what, tries)`: a check every 50 ms, failing with
`what` after `tries` checks (200 unless the driver passes its own). `drive-background` and `drive-compact`
wait on elapsed time instead, with `untilWithin(failures, ms)`, which returns `until(check, label, ms)`: a check
now and every 50 ms, failing after `ms` (20000 unless the driver passes its own) with `label timed out; fixture
errors: ...`, naming the errors the driver's model service recorded in `failures`.

It exports the file drop and paste steps the drop, paste, `/btw` and `/manifest` drivers share:
`dragFiles(page, files, { selector, drop })` drives a trusted drag of files over the composer's text
box, or over `selector`, and lets go unless `drop` is false; `cancelDrag(page, files)` ends a drag
left open that way; `picture(app, size, colour, noise)` draws a PNG in the main process;
`copyImage(app, png, text)` puts it on the clipboard; and `menuPaste(app)` runs the Edit menu's Paste.
`drive-drop`, `drive-manifest-drop`, `drive-aside-staged`, `drive-paste` and `drive-shown` take the drag
from it, and all of them but `drive-shown` also take their pictures.

`settleAnimations(page)` waits two animation frames and then every finite animation of the document and of each
shadow root, so a screenshot taken after it does not catch a control mid-fade; the `drive-crash-reports` and
`drive-language` drivers call it before each capture.

Of those, **`drive-run`, `drive-ask` and `drive-markdown` send live model turns** against the
real profile (and so does `drive-turn`), which spends credits from whatever backend is configured.
`drive-bot-turn` and `drive-bot-memory` send live model turns as well, from a scratch profile. `drive-columns`, `drive-panels`, `drive-tree` and
`drive-theme` put back the key they change; do not assume any of the others do.

`drive-theme` writes the real `bravebot-ui.json` through `appState` in `scripts/drive-profile.mjs`,
the one place that code is written; it changes one key at a time.

`drive-bots`, `drive-bot-turn` and `drive-bot-memory` run against `scratchProfile` in the same
module: a temporary user-data directory, which they pass to `launch`, and a temporary state
directory, which they set as `BRAVEBOT_HOME` for the app and the agent it starts. None of them reads
or writes your `bravebot-ui.json`, your bots file or your sessions. They write the scratch
`bravebot-ui.json` through `appState` and the scratch bots file through `appBots(userData)`, and a
driver replaces only its own rows in it. `appBots` throws unless `BRAVEBOT_HOME` is set, throws for
a user-data directory whose `bravebot-ui.json` still holds bots with no bots file in the state
directory (a launch would move them into that directory and drop them from the file they came
from), throws on a file that does not parse, and writes through a temporary file renamed into
place. The refusal stops a driver that is pointed at a real user-data directory.

A scratch state directory starts empty, so the agent in it has no `settings.json`, recorded model or
subscription. `drive-bot-turn` and `drive-bot-memory` send live turns and ask for a live profile:
`scratchProfile(name, { live: true })` copies `settings.json`, `model` and `leo-premium.json` from
your real state directory (the `BRAVEBOT_HOME` the driver was started with, otherwise
`~/.bravebot`) into the scratch one, skips any that does not exist, writes each copy readable by you
alone and opens none of your files for writing. Nothing else in that directory is copied. These
drivers need the backend they call to be configured in those files or in environment variables, and
`drive-bot-memory` skips when it finds none. The copies are removed with the scratch directory when
the driver ends, including on an uncaught error, SIGINT, SIGTERM or SIGHUP. A SIGKILL leaves them in
the temporary directory, so remove a directory named `bravebot-drive-bot-turn-*` or
`bravebot-drive-bot-memory-*` after killing a driver that way. `drive-bots` spends no tokens and
copies nothing.

`drive-menu` runs in a temporary world from `scripts/drive-world.mjs`: a `HOME`, a profile and a
project of its own, and a model service the script serves, which the scratch `settings.json` names
as the provider. It needs no credentials. It opens the project with `openProject`, which starts a
chat, and sends one prompt to the service, so the checks that need an open chat or a transcript
entry run on that chat. The driver asks the app for its `userData`. When that is not the scratch
profile, it prints the failed check, closes the app and exits non-zero before it clicks or types.

These pass `--user-data-dir` with a temporary profile, so the app's own state is isolated:

`drive-about`, `drive-agent-settings`, `drive-agents`, `drive-at-mentions`, `drive-background`, `drive-background-sessions`, `drive-bot-history`, `drive-bot-memory`,
`drive-bot-summon`, `drive-bot-turn`, `drive-bots`, `drive-close-chat`, `drive-compact`, `drive-connectors`,
`drive-conversation-workflow`, `drive-exposure`, `drive-fetch`, `drive-language`, `drive-language-server`,
`drive-manual-walkthrough`, `drive-mcp`, `drive-menu`, `drive-models`, `drive-models-live`, `drive-note-changelog-awake`,
`drive-permission-mode`, `drive-plugins`, `drive-remembered-trust`, `drive-rewind`, `drive-rule-check`, `drive-rules`, `drive-sandbox-mode`,
`drive-secure-files`, `drive-session-list`, `drive-spend-limit`, `drive-shown`, `drive-team-board`, `drive-team-board-live`, `drive-turn-details`,
`drive-ux-acceptance`, `drive-vetting`, `drive-visual`, `drive-window-lifecycle` and `drive-perf`.

`drive-at-mentions`, `drive-background`, `drive-compact`, `drive-connectors`, `drive-drop`, `drive-exposure`, `drive-fetch`,
`drive-language-server`, `drive-manual-walkthrough`, `drive-mcp`, `drive-menu`, `drive-note-changelog-awake`, `drive-paste`,
`drive-permission-mode`, `drive-plugins`, `drive-remembered-trust`, `drive-rewind`, `drive-rule-check`, `drive-rules`, `drive-sandbox-mode`, `drive-spend-limit`, `drive-team-board-live` and `drive-vetting`
launch through `scripts/drive-world.mjs`, whose `launchWorld` always passes `--user-data-dir`, with
the temporary profile its caller made. `drive-manual-walkthrough`, `drive-note-changelog-awake`, `drive-remembered-trust`,
`drive-rewind` and `drive-vetting` keep their own fixtures and take from it the launch, the
inherited variables and, for `drive-vetting`, the project opening. The others also take their
temporary root, `HOME` and settings file from it, and their stub model service where they have one.
`drive-background` and `drive-compact` take their temporary root, `HOME`, environment and settings file from
`makeWorld`, and pass their service's fake token as its `apiKey` so the provider holds it beside the URL.

The flag isolates only the app's own state. Some of these replace the bridge with IPC fixtures, so
they need no credentials and make no requests. Those that launch through `drive-world.mjs` run the
real bridge and agent, with a model service on `127.0.0.1` where they have one: they need no
credentials, and `drive-language-server`, `drive-permission-mode` and `drive-sandbox-mode` run real
programs on your machine. `drive-models-live` sends a live turn through the isolated profile using
your real credentials.
`drive-manual-walkthrough`, `drive-note-changelog-awake`, `drive-remembered-trust`, `drive-rewind` and `drive-vetting` also set a
disposable `HOME` of their own. `drive-sandbox-mode` writes one file under your real home, and
removes it and the file its confined program tries to plant there when it ends. `drive-agent-rpc`
never opens a window: it spawns the bridge on its own with a temporary `HOME`. When you write a new driver, build
its temporary root with `makeWorld`, start its model service with `startModelService`, launch with
`launchWorld` and open its project with `openProject`, all from `scripts/drive-world.mjs`, and mock or
isolate whatever else the bridge would reach. A driver that has to seed the store through the real
bridge before the app starts takes `bridge(world.env)` from the same file. `drive-prototype` and
`drive-prototype-phones` do not launch the app: the host does, and each attaches to its window over
the debugging port with `attachHostWindow` from the same file.

The screenshot drivers that take `--theme` (`drive-aside`, `drive-aside-staged`, `drive-after-command`, `drive-goal`,
`drive-loop-command`, `drive-loop-status` and `drive-manifest`) launch in a 1200 by 800 window with the colour scheme
the flag names. `startProject` from `scripts/drive-world.mjs` does that launch and opens the project, and `launchThemed` does
the launch alone, for a driver that has to do something before it opens the project or that starts the app again on its
profile. Both close the app if a step after the launch fails.

`drive-agents`, `drive-answer-note`, `drive-background-sessions`, `drive-close-chat`, `drive-conversation-workflow`, `drive-perf`,
`drive-session-list`, `drive-shown`, `drive-team-board`, `drive-turn-details`, `drive-unconfined-run`,
`drive-ux-acceptance`, `drive-visual` and `drive-window-lifecycle` replace the bridge and launch
through `scripts/drive-mock.mjs`. `launchMocked({ profile, env, args, x11, timeout, viewport })` always
passes `--disable-renderer-backgrounding`, `--disable-background-timer-throttling` and
`--user-data-dir`, sets the window's default wait (10 s unless `timeout` says otherwise) and returns
`{ app, page, errors }`, where `errors` collects the page's errors and each is also printed as
`RENDERER <message>`. `args` adds flags (`drive-shown` adds `--disable-backgrounding-occluded-windows`),
`x11` adds `--ozone-platform=x11` on Linux, and `env` is added to the variables the driver runs with.
`mockedSessionOpen({ said, todos, turns, tokens, model })` is the `session.open` answer the mocked
bridges of `drive-background-sessions`, `drive-close-chat`, `drive-session-list`, `drive-perf`,
`drive-shown` and `drive-visual` send: the driver passes it into its `app.evaluate` call as data and
the handler there adds the session and the stored row, so a field the renderer starts to read is added
in one place. A new driver with a mocked bridge launches through `launchMocked`.

### The visual gallery

`scripts/drive-visual.mjs` is the tool for looking at the interface rather than asserting on it.
It launches the built app with a temporary profile and a mocked bridge (IPC fixtures, like
`drive-models.mjs`), so it is deterministic and makes no requests:

```bash
pnpm exec electron-vite build && node scripts/drive-visual.mjs
```

Screenshots go to `VISUAL_OUTPUT`, or `bravebot-visual/` under the system temp folder when it is
unset, as `<scene>-light.png` and `<scene>-dark.png`. The scenes are numbered, and cover the welcome screen, a conversation with
markdown, tables and code, a running turn with tool calls, each decision card (trusted and
untrusted), a command's output and the vouch question, a series of questions, a finished and a
failed turn, the inspector's file tree, the model and export menus, the find bar, Permissions,
File watches, Appearance, About, Agent settings, Bots, Token Spend Across Chats (by model, at both
window sizes), the queue with attachments, and the
minimum-size window (900×560; the others use 1440×900).

Two things make it more than a folder of images:

- **Stress fixtures.** One scene loads 80 sessions across six projects, one with a 120-character
  title and one in a path twelve levels deep, and shows the list flat and grouped at the minimum
  window size. The queue scene shows five attachments and four queued messages there too. (The
  400-line diff, 3,000-line code block and 500-entry transcript in the plan are not in the
  gallery; the 500-entry transcript is the perf driver's fixture.)
- **Forced colours.** The last scene turns on `emulateMedia({ forcedColors: 'active' })` and
  captures the quarantine and the untrusted card, so the security markings are seen without their
  colour.

Every scene also audits interactive targets, piercing shadow roots, and the run fails if any is
under 28px (set `VISUAL_ALLOW_SMALL=1` to list them without failing), if a scene throws, or if the
renderer reports an error. `VISUAL_PROBE` takes a JavaScript expression evaluated in the page with
the conversation open and prints the result as JSON, and `VISUAL_ONLY_CONVERSATION=1` stops the
run there; both are for layout work. Use the gallery for side-by-side review before and after a
change to styles: it is the check for the [quality bar](development.md#the-quality-bar).

### Performance budgets

`scripts/drive-perf.mjs` enforces the budgets on a long session list and a long conversation. It
is new alongside the redesign; this describes the plan it implements, so read the script for the
exact thresholds and methods. Like the gallery it uses a temporary profile and a mocked bridge
that lists **1,000** sessions, and loads a deterministic **500-entry** transcript, then measures
in the page from `requestAnimationFrame` timing and Chrome DevTools Protocol `Performance`
metrics:

| Budget | Measured |
| --- | --- |
| Keystroke to next paint in the composer under **16ms** | Typing into the message box; also checks that typing does not re-render the transcript |
| Scrolling holds **60fps** | Frame times while scrolling the transcript |
| Streaming a long answer drops no frames | Frame times while a reply arrives |
| Menus open in under **100ms** | The model menu, the header's More menu and the find bar |
| The window opens with **1,000** stored sessions: first row painted in under **1s**, no long task over **50ms** | `longtask` entries and the first `.session-row` paint, watched from before the page's script runs; also checks the list draws one page of rows and a **Show more** row |

It exits non-zero when a measurement is over its budget. Software rendering or a busy machine
inflates frame times, so `PERF_TOLERANCE=2` scales the time budgets rather than editing the
script. The budgets exist because of [render isolation](development.md#render-isolation): a change
that makes a keystroke re-render the transcript is the regression this catches.

## Automated 0.9 manual walkthrough

Run `pnpm run drive:manual-walkthrough` to build and exercise the manual verification
steps through the real Electron app, preload, main process, Rust bridge, file helper,
watch poller, and hook subprocesses. It uses a disposable HOME, app profile and project;
it neither reads your credentials nor changes your hooks. A local HTTP model fixture
returns scripted planner tool calls, checker verdicts, and processor output. No paid
model requests are made.

The driver asserts:

1. Actual agent diagnostics and refresh; valid/invalid run overrides and clearing;
   arrow/Home/End tab navigation, Tab/Shift+Tab containment, Escape and restored focus.
2. A fake API key loaded from `provider.local.options.apiKey`, wrong-backend diagnosis
   when the Brave default is selected, recovery through the model picker, measured
   context, and cancellation of an in-flight model request. The gateway asserts the
   expected Authorization header; no real credentials are used.
3. A hook saved through the UI executes; removing it through the UI prevents later execution.
4. Missing-file errors, an actual file change triggering an automatic turn without
   leaking file bytes, individual watch stop, stop-all, and no turn after a stopped watch changes.
5. Standing-trust refusal followed by vetted-read rejection/approval, content isolation
   at the planner boundary, no standing grant in fresh sessions, background-session
   routing and cancellation of a pending approval.
6. Real isolated processor output and remarks, a rejected write leaving the file
   unchanged, and an approved write producing exactly the expected file contents.
7. Narrow settings/watch/approval layouts with reachable decision controls and cleanup.
   The Agent settings button stays within both sidebar tabs at the default, minimum
   and maximum panel widths (250, 200 and 400 pixels).
8. A series of three questions from the planner: each put alone under its position, an answer
   shut until something is picked or typed, a skip moving on, the card drawn again at the same
   question and pick after another conversation was opened, and the planner reading one
   paragraph per question with the skipped one as a decline.

The native file-picker **result** is supplied by the test; the actual selection handler,
JSON validation and configuration loading run normally. OS dialog appearance, real
provider credentials/availability and live-model tool selection remain manual checks.
The existing `drive:agent-settings` driver separately covers fixture-only error and
checker states such as unsafe/inconclusive verdicts and summarised context.

On failure, the walkthrough prints the current UI and fixture errors and writes
`/tmp/bravebot-walkthrough-failure.png`. It closes the app/server and removes its
isolated files on exit. On Linux it needs a display; use
`xvfb-run -a node scripts/drive-manual-walkthrough.mjs` after building for a headless run.

## What CI runs

`.github/workflows/ci.yml` is the gate on a pull request, and it is not the same set as the
table above. Two jobs:

- **Typecheck**: `pnpm install --frozen-lockfile` with `ELECTRON_SKIP_BINARY_DOWNLOAD=1` (the Electron
  *package* is needed for types; the 100 MB binary is not, since nothing here launches a
  window) and then `pnpm run typecheck`.
- **Lint and test the bridge** is the repository's own `check` job, which runs
  `cargo clippy --all-targets --all-features -- -D warnings` and `cargo test --all --locked`
  over every workspace member. The `Front end` job adds the desktop build, Node regression tests, and
  the real manual walkthrough under Xvfb with a local model fixture, then `drive:project-actions`
  and the open-loops driver `scripts/drive-open-loops.mjs`, which has no package script
  (`make check-ui-linux-drivers`, `xvfb-run -a node scripts/drive-project-actions.mjs` and
  `xvfb-run -a node scripts/drive-open-loops.mjs`, which print `PASS: project actions` and
  `PASS: open loops`) against the bridge and build that job has just made, on Linux only,
  under `xvfb-run`. `make check-ui` at the
  repository root runs the Node tests on their own, `marking.test.mjs` among them, so the marking
  rule has a local gate as well as this job: it installs with `--ignore-scripts` and builds only
  `bravebot-ui-files`, since nothing in that set opens a window. What stays this job's alone is the
  Electron build and the walkthrough.

The workflow does not run the other Electron drivers (apart from the two above), packaged-app checks, or the
upstream agent's full test suite. `drive:menu` is one of those drivers, and the allow-list rules it
checks run as `allow-list.test.mjs` among the Node tests. Run the applicable local checks above. The
exception is the Windows installers, which `Install on Windows` installs and starts on a runner of each
architecture; [releasing](../../docs/development/releasing.md#the-windows-installers) says what it
checks.

So Clippy *is* a lint step, on the Rust side; there is none on the TypeScript side, where `tsc`
is the whole gate. `cargo fmt --all -- --check` is deliberately absent because the bridge is not
rustfmt-clean; introducing that gate requires a separate formatting change. The reasoning for each of these lives in
comments in the workflow itself.

The manual walkthrough and the two drivers above run in CI without credentials. Drivers that require a live
provider or a packaged app remain local checks.
