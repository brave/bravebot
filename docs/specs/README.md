# Specs

Each file in this directory is a mini-spec for one topic within the bravebot system.
Spec changes, additions, and removals are closely reviewed by humans.

If a mini-spec disagrees, that is a bug in the spec that should be fixed.

Specs have automation attached which verifies that there is coverage of functionality and also
that functionality matches specs. It drafts a bug for every problem it finds, showing what went
wrong rather than describing it, and a person reads the drafts and says which get posted.

## The specs

| Spec | Id | Clauses | Topic |
|---|---|---|---|
| [labels.md](labels.md) | `LABEL` | 10 | the lattice, taint, who may read what, and how a first label is assigned |
| [routing.md](routing.md) | `ROUTE` | 11 | where an effect may land and what may decide it |
| [trust-map.md](trust-map.md) | `TRUST` | 25 | which paths the user vouched for, what a write does to that record, and how long an answer lasts |
| [permissions.md](permissions.md) | `PERM` | 20 | rules written in advance about what to ask about and what to refuse |
| [processors.md](processors.md) | `PROC` | 17 | the one component that reads untrusted content, and what it may do with it |
| [vetting.md](vetting.md) | `CHECK` | 16 | checking quarantined content for an injection attempt before every prompt that would promote it, so a person deciding has a second opinion |
| [quarantine-off.md](quarantine-off.md) | `QUARANTINE` | 7 | a person turning quarantine off for the sessions they start: the key in the home settings file and the launch flag, a value fixed when the session starts, what the planner then receives and what stays in force, delegates, and how the session says so |
| [grounding.md](grounding.md) | `GROUND` | 7 | counting what a delegate or a goal's turns actually ran and wrote, and telling the planner and the goal judge |
| [delegation.md](delegation.md) | `DELEGATE` | 83 | a second planner, narrower than the first, and what crosses back from one |
| [remote-agents.md](remote-agents.md) | `REMOTE` | 14 | a delegate that runs elsewhere, reached over the A2A protocol: how a person declares one, what is asked before anything is sent, and how its reply is held (proposed, nothing built) |
| [addressing-a-definition.md](addressing-a-definition.md) | `ADDRESS` | 16 | running one of those definitions yourself, in place of describing the work and hoping the planner picks it |
| [definition-memory.md](definition-memory.md) | `MEMORY` | 17 | what a definition keeps between conversations, which checkout it works in, and the desktop's bots as definitions (the desktop's bots proposed, not built) |
| [bots.md](bots.md) | `BOT` | 18 | how the terminal gets the bots the GUI has: one set of rows both read and write, one module that holds the code, the writes a window cannot reach, where a turn runs, the memory view, and a second layout for bots (proposed, the memory view built, the consolidation turns built, a live terminal `/compact` not run) |
| [recipes.md](recipes.md) | `RECIPE` | 14 | a plan the person saved in their state directory, run as a manifest run with no planning call: where it is loaded from, its format, and how inputs are put into it |
| [recall.md](recall.md) | `RECALL` | 11 | what a person's sessions remember across projects: rules loaded in full every turn, facts ranked and recalled, and how neither lets untrusted content in (proposed: built, thresholds not yet measured on a bravebot store) |
| [ctr-memory.md](ctr-memory.md) | `CTR` | 8 | opt-in records of a condition, what followed and why: who may keep them, how duplicates and competing outcomes are kept, their labels and what a turn recalls |
| [procedures.md](procedures.md) | `PROCMEM` | 5 | opt-in records a person writes of how a failing check is repaired: what a record is, approval and revocation, when one is given to the planner, and the failed-then-passed signal |
| [checkouts.md](checkouts.md) | `CHECKOUT` | 24 | a delegate given a checkout of its own, so workers stop editing and building in one tree, and how its work comes back (partly built) |
| [worktrees.md](worktrees.md) | `WORKTREE` | 10 | a session working in a worktree the driver made for it: asking for one, its name, what the session keeps of it, resuming into it and leaving it (proposed, nothing built) |
| [turns.md](turns.md) | `TURN` | 19 | how long a turn may go on, what happens when it does not stop, what is said when it produces nothing, checks nothing or runs into its output ceiling, what a session does when it has spent its limit, what is done about the same call three times running (it is refused and nobody is asked), how the reads of one round are run together, what the note under a finished turn says about refusals, what is done about the planner's task list when a turn answers with tasks still open, what the planner is told when a turn ends in a failure, and what a limit a person gave a run does to it |
| [prompting.md](prompting.md) | `PROMPT` | 14 | every moment the system stops and puts something to a human, what an answer grants, and where each answer is kept |
| [permission-modes.md](permission-modes.md) | `MODE` | 15 | a standing answer to those prompts: accepting edits, planning, auto, accepting runs, or asking about nothing at all |
| [auto-mode.md](auto-mode.md) | `AUTO` | 10 | a fifth permission mode in which a classifier that reads only the person's typed lines and the action answers a confined run and the first fetch question, and every other question is asked (the setting that removes the mode from the ladder and from the desktop window's menu, and a model of its own, are not built) |
| [references.md](references.md) | `REFER` | 6 | directories outside the working one that a person declared in their settings, what declaring one grants, and what the planner is told (repository entries and `@alias` proposed, not built) |
| [naming-files.md](naming-files.md) | `NAME` | 14 | writing `@path` in a prompt: what it puts into the turn and what it vouches for |
| [pasting.md](pasting.md) | `PASTE` | 14 | what Ctrl-V puts into a turn, text, a picture or a copied file, and on what footing, and reading a folded paste whole in the info panel or the desktop's modal |
| [dropping.md](dropping.md) | `DROP` | 12 | what dragging a file onto a window puts into a turn, and on what footing |
| [deep-links.md](deep-links.md) | `LINK` | 6 | a `bravebot://open` link: what it may ask for, where it starts, and why its words are put in the box and not sent |
| [shell-mode.md](shell-mode.md) | `SHELL` | 8 | the `!` prompt: a line the user typed, and why the planner can never reach it |
| [shell-integration.md](shell-integration.md) | `SHELLINT` | 5 | `bravebot shell-init`: a hook that gives `@bravebot` the commands run in a terminal, as quarantined input |
| [skills.md](skills.md) | `SKILL` | 20 | `AGENTS.md` and skills: what a skill file is and what each source is trusted for, and what a skill kept as a mode adds to every turn |
| [skill-evals.md](skill-evals.md) | `SKILLEVAL` | 11 | `bravebot skill eval <name>`: a skill's saved cases run with the skill and without it, graded from the driver's own record of each run, and the two scores set side by side, an offline benchmark of accumulated approved rules and skills against a pinned suite, and an offline benchmark of conflicting trusted `AGENTS.md` instructions |
| [adaptive-adversarial-tests.md](adaptive-adversarial-tests.md) | `ADAPT` | 8 | a bounded, fixed-seed generator of hostile strings run through the policy functions for checks, processors, registered private values and release, and a table of counterexamples replayed on every run |
| [instructions.md](instructions.md) | `INSTR` | 18 | which instruction files are looked for, where, in what order, and where what they say ends up |
| [cli.md](cli.md) | `CLI` | 50 | running without the interactive interface: one-shot tasks, piped input, `doctor` and `auth`, and opening it on a task |
| [schedule.md](schedule.md) | `SCHEDULE` | 15 | what a stored `bravebot schedule` entry does with nobody there: pausing it, stopping at a question, skipping an overlapping firing, which expressions and flags it may hold, what `edit` replaces, where a run's result goes, `/schedule` in a session, opt-in quiet runs, bounded outcome history, 3-strikes escalation, and the desktop Schedules view |
| [manifest.md](manifest.md) | `MANIFEST` | 17 | plan the whole run first, then execute it with no model in the control path |
| [terminal-input.md](terminal-input.md) | `INPUT` | 55 | what the user types into: the box, the keys, and where a terminal's own limits show through |
| [commands.md](commands.md) | `CMD` | 40 | a line beginning with `/`: where one may come from, when a line is one, what it does to the line, which desktop menu items stand in for `/compact`, `/handoff`, `/bg`, `/clear`, `/branch` and `/resume`, what a slash word is offered, what `/copy` copies, what `/caffeinate` holds awake, what `/init` asks the planner to write, what `/review` asks the planner to review, what `/help` asks the planner to answer from the documentation, what `/changelog` shows, what `/todos` prints, what `/issues` and `/prs` list, what `/sidebar` opens, what `/redraw` repairs, how `/resume` leaves for another session, what `/request` opens, what `/context` divides, what `/lsp` says, what `/open` lists, what `/recap` asks for, when one is given unasked, what `/effort` shows and completes, what `/effort session` sets and records nothing, what `/sandbox`, `/limit`, `/review` and `/reach` show after the word, how a prompt file is expanded, how a line that starts with the word of an MCP server's prompt runs it, what `/mode` keeps applied, when a task a voice model hands over runs, where a voice session's provider, endpoint, model and voice come from, when an audio failure returns the session to text, and how `/best-of` runs one task on several models, and what a line typed during a voice session sends the voice model |
| [terminal-transcript.md](terminal-transcript.md) | `VIEW` | 47 | what is drawn back: the transcript, a resumed session, a fenced block in a reply, the token colour of a block and a write's hunks, the model and effort pickers' scopes, the prompt drawn above a view it has scrolled off, the button that returns a held view to its tail, and how content reaches the screen |
| [session-view.md](session-view.md) | `RPCVIEW` | 14 | the opt-in shared Rust view for fresh local bridge sessions and its bounded snapshot, the message id every send carries and the record and lookup of each send, the stdio TypeScript client that applies it, joins a session another client opened, settles a send whose connection was lost, which host client acted last, and the anonymous channel they speak over |
| [local-host.md](local-host.md) | `HOST` | 16 | the process that keeps a bridge's sessions while the programs that drive it come and go: who starts it, what a client may ask, where its records are, when a session is closed, that it has no name to be found by, stopping a connection held to a ceiling when a session goes past it, and the copy of a view such a connection is sent |
| [device-listener.md](device-listener.md) | `LISTEN` | 9 | how the host accepts a connection from a phone: the keys that name each end, which connection is closed with nothing sent, the limits before a connection is a device, and the check made before each line is answered, the QR code an invitation is shown as, how a phone is paired with an invitation and a code typed on the host, what a paired phone is answered, revoking a phone, a command-line phone for trying a host by hand, and ending a paired phone that goes quiet |
| [session-client.md](session-client.md) | `CLIENT` | 23 | the client of a bridge or host session in Rust that the phone apps link: framing, matching answers to requests, applying the view and recovering it from a snapshot, joining a session the host holds, the message id of every send with its lookup and one resend, a recorded session that plays only in a test build, the pin check, the phone's certificate, pairing, the heartbeat, why a request was refused, connecting only in the foreground, telling ended connections apart, joining sessions again, keeping a send across a restart of the app and keeping a stop the host tells until it sends the view again |
| [session-bindings.md](session-bindings.md) | `BIND` | 12 | the session client's bindings for the phone apps: objects that wrap the core's, payloads that cross whole, values that keep their meaning, deadlines on the platform's read queue, UniFFI's unsafe code kept in three modules, the Kotlin generated by the generator of the same release, the presenter that tells the platform each chat screen, the recorded session only a debug build carries, and the message that says each state, addresses that cross as numbers with the key hash start as the host speaks it, and the pairing screen as the presenter works it out |
| [session-wasm.md](session-wasm.md) | `WASM` | 7 | the session client's binding for WebAssembly: the client's objects as JavaScript objects, functions JavaScript hands over kept by number, deadlines as timers JavaScript runs, failures as named errors with the bridge's own message, and the generator of the module that loads it |
| [session-presenter.md](session-presenter.md) | `PRESENT` | 18 | what the phone's screens show: payloads that read completely or offer no answer, the view deciding where an answer goes, placeholders that keep their place, the marks for each character that could hide, reorder or forge what is shown, the person's own answers, the composer, when a card may be answered, a connection that may answer nothing, the rows as display models and as changes, the sessions list and the connection, the cards of the questions a phone answers, the screen states the apps' screenshot tests draw, a question card that sends what it shows, a drawer that shows the newest list and the newest pick, and the message that says each state, and the pairing screen's rules, including the question before a pairing is replaced, and a session the host stopped this phone for, told at once with what to do |
| [desktop-host-client.md](desktop-host-client.md) | `HOSTCLIENT` | 7 | the desktop started by the local host as one of its clients: when it is one, what its window draws from the shared view, what it may ask the host for, a refused send keeping its draft, closing the window closing no session, and offering the phones a yes would stop |
| [sdk.md](sdk.md) | `SDK` | 12 | the TypeScript and Python libraries that run the command line and read its event stream: the options they offer, the labels on what they send, and what they read of what comes back |
| [watching.md](watching.md) | `WATCH` | 26 | work done outside the transcript: a delegate's own lines, what a command printed, a question asked beside it, the mode Ctrl-L opens over the delegates and the questions, `/outputs` and Alt-L, which open it over what commands printed, and the row that says a session whose turn has ended is still active |
| [scroller.md](scroller.md) | `SCROLL` | 10 | reading back through what happened: the mode Ctrl-O opens over the transcript, and the keys inside it |
| [credential-protection.md](credential-protection.md) | `CRED` | 27 | where credentials come from, which of them may be held at all, what each tier owes, and asking before a run line or fetch URL carries a value the person registered as private |
| [premium-credentials.md](premium-credentials.md) | `PREM` | 9 | the key Brave's premium service authorises a request with: how a person stores it, where it is sent, what it is counted against and who may read it |
| [chatgpt-sign-in.md](chatgpt-sign-in.md) | `CHATGPT` | 17 | signing in to OpenAI with a ChatGPT account through a browser, from a typed command or the window's own sign-in, and offering the account's models in the picker (proposed, built and exercised against a real account; whether OpenAI's terms allow it is undecided, and what that account did not show is listed in the spec) |
| [xai-sign-in.md](xai-sign-in.md) | `XAI` | 22 | signing in to xAI with a SuperGrok subscription through a code a person enters on any device, from a typed command or the window's own sign-in, the file the tokens are kept in, replacing an access token before it expires, and how the account's models are named (proposed; the command, the turn's request and the account's models are built) |
| [google-sign-in.md](google-sign-in.md) | `GOOGLE` | 16 | signing in to Google for Vertex AI with an OAuth client of the person's own, through a browser and with no Google Cloud CLI, the file the tokens and the client are kept in, replacing the access token before it expires, and what the commands, the credential record and the sandbox say of it (proposed; the command and the turn's request are built; whether Google's terms allow a person's own client is unconfirmed) |
| [sandboxing.md](sandboxing.md) | `SANDBOX` | 36 | operating-system confinement for processes running code we did not write |
| [mcp.md](mcp.md) | `MCP` | 18 | tools that come from outside this repository, the prompts such a server offers a person, the events a listed server may leave, and what they are allowed to do |
| [mcp-servers.md](mcp-servers.md) | `SERVERS` | 34 | how a person declares one of those servers, what that declaration is trusted for, what is asked before a tool from one runs, and how a server an installed plugin carries is read and asked about |
| [connectors.md](connectors.md) | `CONNECTOR` | 21 | the installed definitions a connector call is made against, and the client that hands a credential authority one request and reads its one reply |
| [browser.md](browser.md) | `BROWSER` | 46 | reaching a Brave extension from a session: the relay between them, who starts each half, and how each trusts the other |
| [hooks.md](hooks.md) | `HOOK` | 11 | a command a person asked to have run when something happens, and the question before a plugin's hook first fires |
| [network-egress.md](network-egress.md) | `NET` | 16 | every request that leaves this process, and what comes back |
| [backends.md](backends.md) | `BACKEND` | 83 | which service answers a request, and what a person may choose between |
| [import.md](import.md) | `IMPORT` | 12 | a first start with nothing configured: what Claude Code and opencode set up, or a running Ollama, LM Studio or llama-server serves, and what of it may be copied here |
| [compaction.md](compaction.md) | `COMPACT` | 20 | shortening a long conversation into a summary of itself, in the request only |
| [retrieval.md](retrieval.md) | `RETRIEVE` | 23 | retrieving earlier excerpts of a long bot conversation instead of summarising it: the setting, what is embedded, the file the vectors are kept in, the request a retrieving turn sends, and what an administrator may pin |
| [loop.md](loop.md) | `LOOP` | 19 | sending a prompt again and again until somebody stops it, or once after a delay, and the measurement-only record of what each tick did |
| [triggers.md](triggers.md) | `TRIGGER` | 11 | `bravebot trigger`: a prompt registered under a name and an event, the loopback listener that starts it for a signed delivery, and what it is given and allowed |
| [goal.md](goal.md) | `GOAL` | 20 | one condition a person set, judged after every turn, until it holds |
| [open-loops.md](open-loops.md) | `OPEN` | 7 | proposed, nothing built: the unfinished business a session leaves, found by fixed rules, shown when it changes, and told to the planner |
| [file-watches.md](file-watches.md) | `FSWATCH` | 13 | a standing watch on one path, firing with no turn running to notice it |
| [sessions.md](sessions.md) | `SESSION` | 44 | what is kept between runs: the record of a session, the questions asked beside it, and the prompts a person typed |
| [commits.md](commits.md) | `COMMIT` | 11 | a commit of the files each turn wrote: which paths, what message, how git is started, and how `/undo` takes the commit back (proposed, nothing built) |
| [mouse.md](mouse.md) | `MOUSE` | 57 | dragging, double and triple clicking and shift-clicking to copy text: which cells a selection may take, how a wrapped line and a wide character copy, how a selection of the transcript stays on its text as the view scrolls and goes when the text under it changes, copies in full past the screen and scrolls the view when it is dragged outside it, Escape putting it away, and the notice of a copy naming the pane, clicking a call or a delegate in the scroller, clicking a delegate at the plain prompt and while work runs, leaving a delegate's view with a click, opening the scroller on a call at the plain prompt, copying a reply by its marker, copying a fenced block by its word, taking back a prompt waiting behind a turn, and clicking the name, the model, effort, context, MCP server, language server or plan row or the Files section of the info panel, the whole words of a finished task, the permission mode and the hints under the box, the panel's hide row, a place in the prompt box's text, the rows of the `/effort`, `/config`, `/theme`, `/model` and `/sidebar` pickers, of the history search, of the lists of sessions and of what is offered under the box, the wheel in them and a press outside them, a file of the list, the close control and the edit bar in the files state of the info panel and the wheel over that state, a folded paste's marker in the prompt box opening the peek state of the panel with its close control and wheel, and a web address with ctrl held and a file path, shown or opened in the editor with ctrl held, in the assistant's words, and the pull request and issue links of the info panel, that no mouse event answers a question, that a press on a panel drawn over the frame reaches nothing beneath it, the scrollbar beside the transcript, the prompt drawn above the view, the button at the bottom of the view, what a click acts on being found in one record the frame wrote, the target the pointer is over being held, the menu a right click opens, and a report past column 223 being the cell it names, with what a multiplexer has to forward |
| [info-panel.md](info-panel.md) | `PANEL` | 20 | telling many sessions apart: the terminal's title, the desktop window's title, the info panel, the issues and pull requests it lists, and the checklists that turn its sections on or off in the terminal and on the desktop |
| [files-mode.md](files-mode.md) | `FILES` | 10 | a state of the info panel that lists the files the session wrote and every edit to the highlighted one |
| [background-sessions.md](background-sessions.md) | `BG` | 20 | proposed, the roster, its list (grouped by state on a terminal) and stop, rm, `--bg`, `/bg`, attach, reply, logs and the supervisor that restarts an idle process and the desktop app's list built: sessions that keep running after the terminal closes, with a list, attach, reply, logs and rm |
| [sessions-screen.md](sessions-screen.md) | `SCREEN` | 17 | the Sessions screen: one list of every session on the machine, opened with Left over an empty box, `/sessions`, `/resume` or `--resume`, its status tabs, grouping, search, pins and the keys and clicks that open, copy, begin, stop, rename, archive and delete one |
| [session-messages.md](session-messages.md) | `MSG` | 12 | proposed, built: one background session sending text to another, put to a person and never starting a turn |
| [plugins.md](plugins.md) | `PLUGIN` | 13 | proposed, partly built (the install of skills, definitions, hooks and servers from a local path or a git URL and ref, the hook question and the server first-use question, list, update, remove, enable and disable): a bundle of skills, definitions, hooks and servers installed by one command a person types, and how it is updated, turned off and removed |
| [state-directory.md](state-directory.md) | `STATE` | 4 | `~/.bravebot`, and who on the machine may read what is written into it |
| [incognito.md](incognito.md) | `INCOG` | 8 | a session that runs normally and adds nothing to `~/.bravebot` |
| [diagnostic-log.md](diagnostic-log.md) | `DIAG` | 11 | a file of hosts, statuses, counts and fixed words, never content, for a person to attach to a bug report, and the bug report that names it, from the terminal or the desktop app, the level the desktop window sets, and a failure of the desktop window's page |
| [trace.md](trace.md) | `TRACE` | 14 | what is recorded about every decision the system makes, what that record may contain, and the view of the request a turn built |
| [localization.md](localization.md) | `LOCALE` | 9 | every word said to a person, which of them change with the reader's language, and the phone's words written once and said in Rust |
| [acp.md](acp.md) | `ACP` | 28 | an editor hosting a session over the Agent Client Protocol: what a prompt, an attachment and an answer may carry, what a failed turn says, the settings keys a new session names, how a waiting task is shown, what a finished write and command send the editor, the two commands an editor may run where the person turned them on, the model, mode and effort level an editor picks as the session's options, the ways to sign in it is offered as authentication methods, a compaction and the program's notices sent as such to a client that advertised them, what a usage update and the session's title send, the kind and the path a started call names, the retry status of a request waiting to be sent again, the session's agents sent as a list to a client that advertised them, the kind and spawning call of a delegate's call, what `$/cancel_request` stops, what `session/fork` copies, which lines are read as a message of the protocol at all, and what a prompt sent again under its idempotency key gets, and what it is told about whether signing in is needed |
| [external-workers.md](external-workers.md) | `WORKER` | 11 | a delegated task handed to another program over the Agent Client Protocol: what that program is offered, what is read of what it writes, how its answer is labelled, and how a request is ended |
| [layering.md](layering.md) | `LAYER` | 6 | which crate is allowed to do what |
| [releases.md](releases.md) | `RELEASE` | 22 | what names a version, what starts a release, and what an installer trusts about what it fetched |
| [updates.md](updates.md) | `UPDATE` | 12 | learning that a newer version is out, and the line or link that installs it |
| [crash-reports.md](crash-reports.md) | `CRASH` | 13 | what a panic tells the maintainers: the one file it leaves, what the file may hold, when and where it is sent, and how a person stops it |
| [herdr.md](herdr.md) | `HERDR` | 16 | telling herdr, a terminal runtime, what a session is doing and how to resume it |
| [usage-ping.md](usage-ping.md) | `PING` | 11 | the one request a day that counts a launch: the eleven fields it holds, when it is sent and from which launch, where it goes, and how a person or an administrator stops it |

## The tools

One spec per tool. [tools/tool-surface.md](tools/tool-surface.md) is the table of all of them and
the routing-versus-content split they share.

| Spec | Id | Clauses | Tool |
|---|---|---|---|
| [tools/tool-surface.md](tools/tool-surface.md) | `TOOL` | 8 | the surface every tool shares |
| [tools/read-file.md](tools/read-file.md) | `READ` | 12 | `read_file` |
| [tools/list-files.md](tools/list-files.md) | `LIST` | 8 | `list_files` |
| [tools/search.md](tools/search.md) | `SEARCH` | 16 | `search` |
| [tools/repo-map.md](tools/repo-map.md) | `MAP` | 6 | `repo_map` |
| [tools/read-git.md](tools/read-git.md) | `GIT` | 18 | `read_git` |
| [tools/lsp.md](tools/lsp.md) | `LSP` | 14 | `lsp` |
| [tools/write-file.md](tools/write-file.md) | `WRITE` | 10 | `write_file` |
| [tools/edit-file.md](tools/edit-file.md) | `EDIT` | 9 | `edit_file` |
| [tools/spawn-processor.md](tools/spawn-processor.md) | `SPAWN` | 7 | `spawn_processor` |
| [tools/spawn-agent.md](tools/spawn-agent.md) | `AGENT` | 13 | `spawn_agent` |
| [tools/run.md](tools/run.md) | `RUN` | 31 | `run` |
| [tools/command-line.md](tools/command-line.md) | `CMDLINE` | 18 | `run`'s command line, compiled rather than interpreted |
| [tools/read-output.md](tools/read-output.md) | `OUTPUT` | 6 | `read_output` |
| [tools/vet-content.md](tools/vet-content.md) | `VET` | 6 | `vet_content` |
| [tools/fetch-url.md](tools/fetch-url.md) | `FETCH` | 9 | `fetch_url` |
| [tools/web-search.md](tools/web-search.md) | `WEBSEARCH` | 10 | `web_search` |
| [tools/download-url.md](tools/download-url.md) | `DOWNLOAD` | 5 | `download_url` |
| [tools/image-generate.md](tools/image-generate.md) | `IMAGEGEN` | 12 | `image_generate` |
| [tools/load-skill.md](tools/load-skill.md) | `LOAD` | 5 | `load_skill` |
| [tools/search-skills.md](tools/search-skills.md) | `FINDSKILL` | 4 | `search_skills` |
| [tools/todo-write.md](tools/todo-write.md) | `TODO` | 4 | `todo_write` |
| [tools/team-board.md](tools/team-board.md) | `TEAMBOARD` | 12 | `team_board`, offered only with `swarm` on: a board of tasks the driver starts in dependency order |
| [tools/schedule-next.md](tools/schedule-next.md) | `SCHED` | 7 | `schedule_next` |
| [tools/watch-file.md](tools/watch-file.md) | `ARM` | 6 | `watch_file` |
| [tools/ask-user.md](tools/ask-user.md) | `ASK` | 13 | `ask_user` |
| [tools/request-path.md](tools/request-path.md) | `PATHREQ` | 7 | `request_path` |
| [tools/advisor.md](tools/advisor.md) | `ADVISOR` | 9 | `advisor` |
| [tools/remember.md](tools/remember.md) | `REMEMBER` | 3 | `remember` |
| [tools/remember-ctr.md](tools/remember-ctr.md) | `REMEMBERCTR` | 2 | `remember_ctr` |
| [tools/propose-rule.md](tools/propose-rule.md) | `RULE` | 3 | `propose_rule` |
| [tools/set-link.md](tools/set-link.md) | `SETLINK` | 3 | `set_link` |
| [tools/recall.md](tools/recall.md) | `RECALLTOOL` | 4 | `recall` |

Topics with no spec yet are ordinary code. Adding one is how a topic becomes review-required.

## Format

Front matter, then numbered clauses. Everything outside a clause is commentary and binds nobody.

- **`id`** is a short prefix. Clause ids are `PREFIX-N`, allocated in order and never reused and
  never renumbered, because a commit message, an issue, and a test name all point at one. A
  clause added mid-spec takes the next free id where it stands, so ids need not read in order
  down the file. A withdrawn clause stays, marked withdrawn, and says what replaced it.
  `make check-spec` holds a file to this against main, and fails a clause whose heading
  has moved to another id, since a renumbered id goes on resolving while naming a clause nobody
  cited. Improving a heading's wording is not that and costs nothing. A spec withdrawn and rewritten
  wholesale does renumber on purpose, and says so in
  [../../agents/renumbered-clauses.txt](../../agents/renumbered-clauses.txt), which is also where
  somebody following a citation of the old id is told where the clause went.
- **Every clause carries an anchor**, `<a id="PREFIX-N"></a>` on the line directly above its
  heading, so `labels.md#LABEL-3` is a link that keeps working. The anchor GitHub generates from
  a heading contains the title, so it breaks the moment somebody improves the wording, which is
  the moment an issue or a commit pointing at that clause most needs the link to survive.
- **`governs`** lists the paths this spec decides. A diff touching one of them is reviewed against
  this file. Anything under no spec's `governs` is ordinary code and reviewed as such.
  **Name the files, not the crate.** A pattern matching a directory wholesale puts a spec's name on
  every file that lands in it afterwards, which reads as review-required and is not: whoever added
  the file chose nothing, and nobody decided the spec reaches it. Enumerating costs a line when a
  module is added that the spec does decide, and that line is the decision being made where a
  reviewer sees it. The cost is the other way: a new module is under no spec until somebody adds it,
  so a file can sit ungoverned without anything saying so. That is the direction to fail in, because
  a spec claiming reach it has not been read against is worse than one that plainly has a gap.
  Where a pattern is already a glob, as `crates/*/Cargo.toml` is, what it matches is one file per
  crate that cannot be added without a crate being added.
- **`guards`** lists symbols whose every use is review-required. An entry may also pin where it is
  used, as a `sites:` list of `path: count` items, and the check fails when the tree and the list
  disagree in either direction. The count is how many times the symbol occurs in that file's code:
  two uses on one line are two, one call rustfmt wrapped across three lines is one, and a comment
  naming the symbol is not a use of it at all. The line defining the symbol counts as one of those
  occurrences. A method is counted where it is called on a receiver too, since `gate.open()` is how
  most call sites read; an associated function has no receiver, so `Labelled::new` counts its
  definition and every place the qualified name is written, and nothing besides. A qualified
  symbol has to be defined where its qualifier owns it, in an `impl` naming the type or, for
  `home::write_file`, at the margin of the module of that name: a method another type happens to
  spell the same way is not this one, and a guard whose qualifier defines nothing counts no uses
  at all rather than that type's. The count reads `.method(` on a
  receiver, `Type::method`, and `Type::<T>::method` and `<Type<T>>::method`, which carry the type's
  generics and are the same call. A name for the guarded type (`use Type as L`, `type L = Type`) fails
  `make check-spec` for every pinned guard whose qualifier is that type, since `L::method` is a call
  no count reads and the qualifier is not written for other reasons. An entry that says
  `every-spelling: yes` also fails `make check-spec` on any other spelling of its method: a use
  inside a `macro_rules!` body, which would count once however often the macro is invoked, and the
  method named in any form the count does not read. Only `Labelled::declassify` says so, since the
  bare name of most guards is a free function elsewhere. The count is of releases of the symbol, not of the decisions a caller
  then takes from what was released. A count rather than a line number, so moving a call inside a
  file changes nothing, while adding or removing one is an edit to this spec that a reviewer
  sees. `make check-spec` prints the number it found, which is the number to record.
  An entry that says `field: yes` guards a field of a struct instead of a method, as `Policy::fetch_hop`
  does. It has to pin `sites:`, and a `struct` of the qualifier has to declare the field, or the entry
  fails as missing. The count is of `.field` accesses that are not calls, in every file under `crates/`
  whether or not it spells the struct, and of struct patterns of the type or `Self` that bind the field
  (`let Type { field, .. } = value`, a `match` arm, a `for` loop pattern, a pattern nested in
  another): a read, a write, a clear, a clone and a binding each count once, and
  the declaration and a struct literal do not. A function added that reads
  the field raises its file's count, so `make check-spec` fails until the spec records it. `field: yes`
  and `every-spelling: yes` do not combine.
  Within one spec, either every entry pins its sites or none does: an unpinned entry beside pinned
  ones reads as though it were checked too.
- **`documented-by`** names the pages under `docs/website/docs/` that describe this spec to somebody
  using Brave Bot, written from the repository root the same way `governs` is, so one front matter
  never means two different things by a path. A decision per spec, not per clause: a page is written
  for a reader with a task, so it covers a topic and rarely lines up with a single clause.
  `none` is a valid answer and says why in brackets, in one of two forms the check leaves alone but a
  reader can grep for: `none (internal: ...)` for behaviour nobody using Brave Bot acts on, and
  `none (gap: ...)` for a page still owed, which is the site's backlog.
- **`verified-by:`** lines name the tests that pin a clause, as `crate::module::test_name`. The
  coverage check reads them, fails when a name does not resolve to a test that exists, and drafts a
  bug for any clause whose value is `none`. A pin is a line of its own, indented or not and with or
  without the backticks, or a cell of a table a clause carries; the token written inside a sentence
  pins nothing, for the same reason that a sentence about a clause is not the clause. `by-construction` is for a clause nothing can execute,
  such as a crate having no dependencies, and says in brackets what makes it hold. A file the
  bracket names by its path from a repository-root directory has to exist: the check fails a path
  that does not, so a test file that is renamed or deleted fails here and not only in the job that
  runs it. Write the path bare, because the reader of a `verified-by` line stops at a backtick. A
  test file the bracket relies on is also listed in the spec's `governs`, so a change to it
  re-reviews the spec.
  **A named test is a Rust test.** The check resolves a name against the `#[test]` functions in
  `crates/`, and against the Verus `proof fn`s in the crates `CRATES` in `contrib/check-verus.py`
  names, which `make check-verus` proves for every input. A test written in anything else cannot be
  cited however it is spelled. A clause about
  behaviour only another language implements therefore has two honest forms and no third: a Rust test
  that observes the behaviour from outside, which is what a clause about a separate process gets, or
  `verified-by: none`, which lands in [../../unverified-clauses.txt](../../unverified-clauses.txt)
  where the gap is a line in a diff. Citing a test the check cannot resolve is neither.
  A clause is still allowed to be about such behaviour: what the check decides is how a clause is
  pinned, not what one may say. What it means in practice is that the clause worth writing is the one
  stating the property this side can observe, since that is the one a test can hold to.

A clause is one rule, stated so that a reader can tell whether a given diff obeys it. If a clause
needs an "and" it is usually two clauses. A set of rules that reads best as a table is one clause with a
table in it, never a clause id per row: ids must be greppable one to a heading.

**Each spec stands alone.** A clause id is only ever cited inside its own file, where a reader can
scan for it. Never cite another spec's clause: somebody landing here first has no idea what
`TRUST-5` is, and chasing an id across files to understand one rule is how a set of small documents
becomes worse than one big one. Where a clause leans on something another spec owns, state the fact
plainly in a few words. "The same 'most specific wins' rule the trust map uses" costs a line and
needs no second tab.

**Point at documents, not at ids.** When a whole topic lives elsewhere, link the file by name:
`[trust-map.md](trust-map.md)`, not `` `TRUST` ``. A bare prefix means nothing to a first-time
reader, and it cannot be clicked.

**Clauses describe behaviour, not implementation.** Say what happens and why, never which function
or type does it. A clause naming a symbol becomes wrong the next time somebody renames one, and it
pins the code that exists rather than the behaviour the code owes. Identifiers belong in `governs`,
`guards` and `verified-by`, where tooling reads them and a rename is caught by the check rather
than by a reader noticing.
