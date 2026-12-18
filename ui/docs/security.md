# Security boundaries

The UI uses the agent's existing library interfaces without modifying the pinned
upstream source. The bridge is a separate `bravebot-rpc` child process, speaking
newline-delimited JSON over pipes. Electron's main process manages its lifetime;
window close and app quit explicitly stop the bridge. A renderer-only crash does
not itself close the pipe: there is currently no `render-process-gone` handler, so
a pending decision may remain waiting until the window closes or the app quits.
A closed stdout alone also does not trigger shutdown in the current transport;
its write errors are ignored. Neither condition grants an approval.

## Renderer and IPC

The main window enables `contextIsolation` and `sandbox`, disables `nodeIntegration`
and `webviewTag`, and rejects in-window navigation. External links open through the
system browser. The preload exposes specific IPC operations and subscriptions,
not general Node or filesystem access. The main process allow-lists agent methods.
A link the main window opens goes to the system browser only when it is `http` or `https`.

**Swarm mode** is off by default. Enabling it allows teammates to exchange text without a
question per message. The desktop-only `settings.swarm.set` takes a boolean. The bridge chooses
the home settings file, preserves unrelated keys and refuses the change when a selected file
controls it. A project's settings cannot opt the person in. Running turns keep their configuration.

**Team board** uses a separate, session-scoped view of task ids, dependencies, status, attempts,
timing and scheduling state. Titles, instructions, reports and team messages stay out of this
view. The local desktop sends the board id and sequence when changing a target or requesting
a retry preview. Confirmation consumes the session's single-use preview. A stale selection
starts no work. Neither a target change nor a retry grants permission to run a command or write
a file. The transcript's existing question collects an acceptance decision.

The window may list sign-ins and sign out (`accounts.list`, `accounts.signOut`), but not sign in.
`accounts.signIn` and `accounts.cancelSignIn` are sent by the main process only. The page asks
for a sign-in by way, `chatgpt`, `xai` or `bedrock`, and for `bedrock` by the row's id, which must
be an AWS row `accounts.list` listed with a sign-in. The main process drops an ask from another
sender, from an unfocused window, naming a session that is not an id, while another ask or
sign-in is running or a key window is open or asked for, or within three seconds of a no, and
otherwise asks in its own dialog with Cancel as the default. Whether the sign-in replaces a stored
one is read from `accounts.list`, in the session the page named, not from the page; that list
asks the AWS command-line tool only for an AWS ask. The URL, address and code the bridge
announces stay in the main process: the page is told only that a sign-in started, its port and
how long it waits, and how it ended. They are shown in a separate sign-in window with its own
preload, sandboxed and isolated, which loads a fixed local page, cannot navigate or open windows,
and reaches four channels: read what to show, copy the address or code, open the browser, and
cancel; the main process also sends it the code once the AWS command-line tool writes it, and
what to show when it is brought back. The browser is opened only at the address the bridge
announced, and only where its origin is exactly `https://auth.openai.com` for ChatGPT or
`https://accounts.x.ai` for xAI, or, for AWS, where it is `https` with no user or port at a
region's `device.sso.<region>.amazonaws.com` or `oidc.<region>.amazonaws.com`, or an
organisation's `<name>.awsapps.com`. An AWS sign-in never opens the browser by itself: the AWS
command-line tool does. Closing the window or quitting cancels the sign-in.
`scripts/sign-in.test.mjs` holds this.

A Brave Premium or gateway key is typed in a key window the main process owns, never in the page.
`accounts.keyBefore` and `accounts.storeKey` are sent by the main process only. The page asks for
a key by way, `brave` or `gateway` with the gateway's id; the main process drops an ask from
another sender, from an unfocused window, naming a session that is not an id, for a row
`accounts.list` does not mark as taking a key, while another key window is open or a sign-in is
asked for or running, or within three seconds of a cancel. The list, `accounts.keyBefore` and
`accounts.storeKey` are each sent in the session the page named, and the list does not ask the
AWS command-line tool. It asks the bridge with `accounts.keyBefore` whether a key can be kept
before anything is typed, and a refusal is said on the page. Whether saving replaces a stored key
is what the bridge said is stored, not what the page said. The key window has its own preload,
sandboxed and isolated, which loads a fixed local page, cannot navigate or open windows, and
reaches four channels: read what to show, save the key, cancel, and say how tall the page is
drawn, which sizes the window within fixed bounds; it is also told what to show when it is
brought back. Save hands the key to the main process, which sends it to the bridge over the
bridge's standard input and keeps no copy; the page is told only that the key window opened and
how it ended. A refusal is said in the key window, which stays open. Closing it, the main window
closing or quitting stores nothing. `scripts/key-entry.test.mjs` holds this.

Project-file operations use a session handle and a relative path. Main-process
code resolves the session root and validates the path. Text previews and memory
operations use the descriptor-based `bravebot-ui-files` helper; directory listing
and opening files in an external app use separate validation in `src/main/files.ts`.
Opening hands the system a text, PDF, image, audio or video file that is not marked executable
at once, judged by the file a symbolic link resolves to. For any other
file the main process asks first, with Show in folder as the default button, and the renderer has
no call that answers the question. A program run under the sandbox can write a file the system
runs when it is opened (`.command` on macOS, `.desktop` on Linux, `.bat` or `.lnk` on Windows),
and opening it runs it outside the sandbox. Opening the same file from the file manager is not
asked about; [the sandboxing spec](../../docs/specs/sandboxing.md#programs-a-person-asked-for)
records that. The check reads the file's name and mode and no other metadata.
`scripts/open-in-app.test.mjs` holds this.
Every call to `shell.openExternal`, `shell.openPath` and `shell.showItemInFolder` in `src/main` goes
through `src/main/external-open.ts`, which deletes `BROWSER`, `GIO_LAUNCH_DESKTOP`, the four `XDG_`
directories, `XDG_CACHE_HOME`, `DBUS_SYSTEM_BUS_ADDRESS` and the GIO, GVfs, Qt and KDE names of `OPENER_SELECTORS` (eighteen in all,
the names in the opener's table in [SANDBOX-30](../../docs/specs/sandboxing.md#SANDBOX-30); the
terminal client's list in `crates/tui/src/opener.rs` has the same names and also `HOME`,
`XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS` and the eleven Windows names of the `rundll32` start, which the
Windows paragraph below covers)
from the main process environment first, because the opener Electron
starts reads them to choose the program it runs (`xdg-open` reads `BROWSER` only in its generic
path, and not under GNOME with `gio` installed, where it runs `gio open`)
([SANDBOX-30](../../docs/specs/sandboxing.md#SANDBOX-30)). `XDG_CURRENT_DESKTOP` and `XDG_MENU_PREFIX`, which `xdg-mime` joins to a file name without checking
it, are deleted only when their value contains a `/`, as in the terminal client (a value without one
stays inside the directory it is joined to, and `XDG_CURRENT_DESKTOP` also tells `xdg-open` which
desktop it is on). The other names are removed whatever they hold,
which is stricter than the terminal client's check of the value, and a bridge started after an open is
started without them. It does not delete `HOME`, which the application and the agent it starts
read. Without `HOME`, `gio` reads the account's passwd
home, which is the same directory whenever the real home is a place the sandbox let a program write.
On Windows `openExternal` and `openPath` also ask the agent about the eleven Windows names (`PATHEXT`,
`COMSPEC`, `SystemRoot`, `windir`, `ProgramFiles`, `ProgramW6432`, `ProgramFiles(x86)`, `LOCALAPPDATA`,
`APPDATA`, `USERPROFILE`, `PSModulePath`), because Electron's own start expands `%name%` in the command of a
registered handler from this process's environment. The names the agent lists are removed from the
environment until the call's promise settles (ten seconds at most) and then set again, since this process and
the agent need `SystemRoot` and `USERPROFILE`; `agentEnvironment` gives the agent and the file helper the
names while they are off. `scripts/external-open-electron-windows.test.mjs` holds this against Electron on
Windows and was run on Windows only (build 10.0.26200), not yet in CI. `showItemInFolder` is not covered on Windows
([SANDBOX-30](../../docs/specs/sandboxing.md#SANDBOX-30)).
`XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS` are where `gio open` finds the session bus. Electron
reaches the session bus through them and the agent's proxy socket directory is under
`XDG_RUNTIME_DIR`, so they are not deleted whatever they hold. Before each call the main process sends
the two values it holds to the agent (`opener.judge`), which applies the terminal client's check to
them, and deletes the ones the agent says lead to a socket a stage may write. When the agent cannot be
asked, or does not answer within five seconds, it deletes both. The deletion lasts for the whole run of
the application, so an agent started later has no `XDG_RUNTIME_DIR` and puts its proxy
socket in the temporary directory. Whether Electron's own session bus calls and the agent's proxy directory still
work after one of the two names is deleted was not run. For `HOME`, when a session was opened on the
home directory, on `~/.config` or on `~/.local/share/applications`, a `mimeapps.list` or a `.desktop`
file a program wrote there can still be read
([SANDBOX-30](../../docs/specs/sandboxing.md#SANDBOX-30) gives the reasons and what a
person can do; [#3904](https://github.com/brave/bravebot/issues/3904) is the issue for `HOME`).
`gio open` with `HOME` removed was run under a GNOME session (Ubuntu 25.10, GLib 2.86.0) and read
the account's passwd home. The opener through Electron under a GNOME session with a file manager on
the bus has not been run.
`scripts/external-open.test.mjs` holds this against a stub of `shell`, and
`scripts/external-open-electron.test.mjs` holds it against Electron itself on Linux, where the
launcher it starts is a script that records which of the eighteen names it was started with. The
Electron test has a case for `openExternal` and `openPath` and a case for `showItemInFolder`. Both
passed on Linux, and were not skipped, in CI run 43104226342 (the `Front end` job,
`make check-ui-build`, on `ubuntu-latest` with `xvfb`, `libgtk-3-0`, `libnss3` and
`libasound2t64` installed and Electron 44.9.3 downloaded by `postinstall`). On Linux
with `CI` set the test fails, rather than skips, when Electron or `xvfb-run` is missing. On Linux
`showItemInFolder` asks the session bus whether the portal or the file manager is running
(`platform_util_linux.cc`, `ShowItemHelper`, Electron 44.9.3). With neither, which is the case when
the test points `DBUS_SESSION_BUS_ADDRESS` at a missing socket, or when a call to either fails,
it calls `OpenParentFolderFallback`,
which runs `xdg-open` on the folder, so the case sees at least one start and the start carries the
environment of the main process. With a portal or file manager running, as in a desktop session, it
sends the path over D-Bus and starts no `xdg-open`, so the deletion has nothing to do there.
Both cases were also run on a Linux desktop (Ubuntu 25.10, Electron 44.9.3) and passed without
skipping: with the missing socket, `showItemInFolder` on Electron's own `shell` started `xdg-open`
once, with the argument `.` and all sixteen names then in the list set, and through `external-open.ts` it started it
once with none. The call against that desktop's own session bus, which has the file manager
registered, was not run, since the file manager would open a window for the person running it.
See [file access and retention](file-access-security.md) for the helper's guarantees
and limits. Do not assume every filesystem operation uses the helper.

File contents **do** cross IPC for previews and bot-memory editing. These operations
do not themselves send the contents to a model. A file reaches the agent as trusted
context in one of four ways, each ending in an explicit send:

- A native picker selection, which leaves a session-bound token.
- A name written with `@` in the prompt, as the terminal accepts one
  ([NAME-1](../../docs/specs/naming-files.md#NAME-1)). The renderer can name any file
  inside the folder the conversation runs in this way (its project, or a bot's home
  folder), and nothing outside it.
- A file a person dropped on the window. A drop is taken in the preload, not the page: only a
  drop event the browser marks trusted is read, the paths go from there to the main process,
  and the page is told an opaque grant id, the file's name and its kind. A page that dispatches
  its own drop event, even with File objects an earlier drop handed it, has nothing granted
  (DROP-12 in `docs/specs/dropping.md`).
- A picture a person pasted into the composer. The preload acts only on a paste event the
  browser marks trusted, inside the composer, and asks the main process to stage what is on the
  clipboard. The main process reads the operating system's clipboard itself, writes the picture
  out again as PNG, and asks the bridge whether it is over the cap (`pastes.check`, 10 MiB). A
  picture over the cap as it came off the clipboard is not decoded by Electron: its bytes go to the
  bridge's `pastes.scale`, which reads at most 64 MiB and scales it within the agent's decode
  limits. The main process stages the PNG the bridge returns, or refuses the paste with the
  bridge's note when the picture will not decode or is still over the cap. It keeps the staged
  bytes against an opaque grant id bound to the session. The page is told the id and a small drawing, never the bytes, and a page that
  dispatches its own paste event has nothing staged (PASTE-11 in `docs/specs/pasting.md`).
- Text a person pasted into the composer. The preload cancels a trusted text paste and sends its
  text to the main process, which asks the bridge's `pastes.clean` to remove the characters that
  draw as nothing, with the terminal's own function (PASTE-10). Only the cleaned text reaches the
  draft, and a bridge that does not answer has nothing pasted. A page that dispatches its own paste
  event has nothing cleaned or inserted.

The main process strips raw `files`, `dropped`, `attachments` and `images` from renderer turn requests
and composes `files` itself from the picker's tokens, each checked through the helper as
a regular text file by the agent's binary test. Drop ids (`drops`) become `dropped` for text
files and `attachments` for pictures and PDFs, each checked again when the message is sent,
and paste ids (`pastes`) become `images`, each an `image/png` whose bytes the main process holds.
The `@` names are not the renderer's to
list: at `turn.send` the bridge reads them back out of the prompt with the terminal's
rule (`bravebot-mentions`) and surveys each with the agent's own read of a named file,
which refuses `..`, an absolute path and a link leading out of the workspace, a missing
name, a directory and a binary file. A name that fails refuses the whole send with a
message naming it, before a turn starts. There is no cap on the number of files or on a
text file's size, matching the terminal. The completion list for a half-typed name
(`mentions.offer`) is the terminal's list of one directory at a time, and returns names
and kinds only. `mentions.take` writes a picked row into the draft the window sent and answers
the new draft and caret; it reads no file and applies no effect, so the pick it is given decides
nothing beyond the text of the person's own draft. Bot briefings are also composed by the main process.
Both lists are admitted as trusted context, so the only path a bot contributes is the
briefing, whose every byte the main process wrote from what somebody typed. A bot's memory
is neither named nor quoted in it: the briefing says where the memory is and the model reads
it under whatever the trust map says about that path. See
[how a purpose reaches the model](interface.md#how-a-purpose-reaches-the-model).

A bot's turn is sent only in a folder the agent confirmed its session runs in, and only when that
folder is the bot's home folder, one the native picker handed over in this run, or one the bot's
store records a conversation in. The main process records a folder only when a turn sent there
under that rule ends, so a window cannot widen the set by opening a session somewhere. Memory reads
and edits from the window name a folder from that recorded set and are refused for any other.

Deleting a conversation, deleting every conversation of a project (`session.purge`) and copying
Claude Code's sessions in (`session.import`) name a directory, and the main process holds them to
the folders a session may open in. A purge deletes only ids the renderer names, among the records
that directory wrote, and the main process forgets only those it named. An import copies only
names the bridge listed for that folder, matched exactly. The titles it lists are another
program's text and are drawn as plain text. A copy is this app's record from then on: deleting
the session in Claude Code does not remove it, and it goes only when deleted here.

A note added from the window (`session.note`) is written to the session's record and nowhere
else. It is not a prompt, is not queued and is not in what a turn is given, so it never reaches a
model ([SESSION-36](../../docs/specs/sessions.md#SESSION-36)). The window draws notes as plain text.
The host does not offer the method to its clients.

Keep Computer Awake During Turns holds Electron's `powerSaveBlocker` (`prevent-app-suspension`)
in the main process, only while the setting is on and a turn runs, and lets go when either ends,
when the window closes and when the app quits. The screen still locks, but the computer stays up
with whatever credentials it holds, so nothing is held until the person has agreed to a dialog that
says so; the main process ignores the setting without that agreement. The agreement is
`/caffeinate`'s, read and written through `caffeinate.confirmed` and `caffeinate.confirm`, which
only the main process sends and the host does not offer. It is off at every launch
([CMD-12](../../docs/specs/commands.md#CMD-12)).

## Decisions and refusal

The transcript presents write, command, command-output, path-vouch, fetch, language-server,
plan, credential-exposure, allowed-hosts and user-question requests. Replies must match both the pending request ID and its kind. Within a turn, an unknown
or consumed ID cannot approve another request. Clients discard pending questions
when a turn ends because IDs may recur in later turns. Malformed decisions decline;
question answers are checked against the offered choices.

Cancellation wakes pending questions and refuses them. Session close and bridge
shutdown also refuse outstanding questions. There is no timeout that grants approval.
These properties depend on both bridge refusal handling and Electron lifetime handling;
they are covered by the Rust refusal suites and Electron tests in [testing](testing.md).

A fetch approval is consent to one request to the host shown, which the card draws on a
line of its own as the agent read it out of the address. It trusts nothing that comes
back, which stays confined, and it is not remembered: the next fetch asks again.

A language-server approval starts one process for the conversation, with the person's own
access and unconfined. The card names the binary the server's name resolved to and the tree
it would index, and says so where starting it runs build tooling, since that is code from
the dependency tree running as the person. The bridge holds the servers a conversation
started and stops them when it closes. An approval is no claim about what a server reports:
a place in a file reaches the model and the text at it stays confined.

A plan approval is asked once per manifest run, before its first step. The card shows the
task and every step. An approval covers that plan only and does not approve its writes: each
write is still asked about when its step is reached. It answers the calls to a server's tools
the card shows, unless a rule, the server's declaration, plan mode or private data in the call
asks about one at its step. What a run releases for a screen can be
a file's text, so the window draws it as plain text in a marked container and never formats
it. A run is not part of the conversation and is left out of an export.

Permission rules from settings files decide whether a card appears at all. A `deny` rule
refuses before any card, and an `allow` rule in the person's own file answers one. An
`allow` rule a project's file wrote answers nothing, since it arrived with the project. The
window lists the rules in force and says which settings are not. Rules are not applied to a
plan run, and the plan card says so where the conversation holds a rule that narrows.

A credential-exposure approval is asked when the planner reads a trusted file that the scan
found a credential in. The card names the file and each finding, which is a kind, a place
and a mask. The value is not sent to the window, so it is never drawn. An approval sends the
file to the model and covers that file until the conversation closes. It is not saved and
does not change whether the file is trusted. A refusal keeps the file's text from the model.

An allowed-hosts approval is asked when a confined program asked the session proxy for hosts that
`sandbox.network.allowedHosts` does not list and `onUnlisted` is `ask`. The card lists each host,
which is checked to be a host name or an IP address before it is sent. A yes lets every later
command in the conversation reach those hosts unless `deniedHosts` names them. It is not saved.

MCP servers a project requests are started on a session's first turn or first plan run, after
the trust question, and only on a yes to a card that shows the whole declaration: what it runs or
reaches, the variables it receives (a stored value by name only), the files it may read, the
directory it may write, its digest, and a warning where its program fetches what it runs. A
second card shows the server's list of tools before any of it reaches the model. The tool
descriptions are the server's own text and are drawn as text inside a marked block, never as
the app's words. Every call is then put to the window with its arguments. The third answer on
the server and call cards ("use all future servers in this project", "stop asking for this
tool here") is a separate button, as on a command, and the call card does not offer it where
it cannot be recorded. The bridge also refuses a stand-alone "stop asking" the question did not
offer. A redirected remote server is put to the window with the host and port a yes would
reach.

The Connectors dialog declares and approves servers. Its forms write nothing; the agent resolves a
form and shows the declaration with its fingerprint, and only "Connect" on that review writes, and
only where the declaration still has that fingerprint. A stored token is written to
`~/.bravebot/mcp.json` and is never sent back to the window, so it is not drawn after it is typed.
The catalog's forms are plain data in `src/shared/connectors.ts`; nothing in them is trusted, and
every one goes through the same review. Each of these questions takes an answer of its own kind only, and every failure to
answer is a no.

Vetted-content approval releases only the displayed bytes once; it does not create a trust
rule for future reads. Checker verdicts are advisory. Checking already sends the content
to the backend before the approval; approving admits it to the planner. Processor remarks
are labelled untrusted and displayed beside the write diff. Neither kind of advice grants
authority. Cancellation invalidates pending vetted approvals as it does other requests.

Watch prompts contain only the watch number and the path chosen when it was armed, never
file contents. Watches reuse upstream's eight-file limit, seven-day expiry and cooldown,
and automatic turns retain the normal trust and approval gates. Closing a session drops
its watches; cancelling an automatic turn stops the watch that started it.

Hooks are the user's own commands in the agent home, shared with the CLI. They are edited
through a dedicated IPC API and saved with the descriptor-relative secure file helper,
which accepts only `hooks.json` for this operation. Saves check the previously read text,
refuse symlinks, and atomically replace the file. Hook commands use argument arrays;
no shell is added. Configuration diagnostics return credential presence, never tokens.
Settings overrides can only be selected through the native picker, and administrator
pins retain upstream precedence. Overrides configure model services; they do not enable
settings-file permission grants in this UI.

Command-output content is released for display so the person deciding can read it.
Only the agent's approved path admits it to the planner. Confined material is labelled
in the UI; showing it is not evidence that the planner read it.

A label chip is read only from a label's `{integrity, confidentiality}` words: `labelAxes` on a
quarantine, a request, a write's remark and a checker's reason, and `label` on an audit record.
It is never read from content, an origin or a preview, nor from the trail's short form
(`(T,pub)`), which only the agent's `Label::named` reads (SHARE-001); the bridge reads it there and
sends the words. Anything but an exact word reads as untrusted and private, axis by axis. The
chip's words and tooltips are fixed strings, it carries none of the field's text, and it is
neutral in every state so that trusted never reads as safe.

How it is labelled is this window's answer to
[LAYER-5](../../docs/specs/layering.md#LAYER-5), the rule that any surface showing released
content marks it. The mark here is structural rather than a margin: a quarantined preview sits in
a container the renderer draws, with a head saying `confined` and a foot saying what the content
cannot reach, and an untrusted write is marked on the card. Content reaches the tree as a text
child, so its own spelling of that chrome is drawn as characters. Nothing renders released content
as HTML (`dangerouslySetInnerHTML` appears nowhere and `rehype-raw` is not a dependency), and
nothing content renders makes the app fetch: an image is never an `<img>`, and no element drawn
around released content carries a `src`, a `srcset` or a `url(` in a style, so nothing leaves the
machine unless the person picks it. Following a link leaves the app only where a URL parser reads
its scheme as `http:`, `https:` or `mailto:`, since the main process answers a window-open by
handing the URL to the operating system; a relative path becomes a preview in this window instead,
and only where it stays inside the project. Markdown is applied to the assistant bubble and nowhere
else, so formatting is itself a statement about where the words came from.
`scripts/marking.test.mjs` is what holds all of that; see [testing](testing.md).

Not every write needs a prompt: the agent's integrity policy determines that, including for bot
memory.
See [memory write policy](interface.md#what-a-memory-write-is-actually-gated-on).

The bridge protocol and its implementation references are in
[phase-0-rpc-protocol.md](phase-0-rpc-protocol.md). File retention is local storage,
not encryption or a guarantee of secure erasure.
