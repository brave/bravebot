# The reference catalog. It owns the set of messages and the name and kind of every
# argument, so a translation can add none of its own and change no call site.
#
# Ids are kebab-case and grouped by the surface they appear on. A message is named for
# what it says, never for where it happens to sit, so moving a line between two panels
# does not rename it.
#
# What is not here: anything the planner reads. A tool's description, the preamble, and
# the sentence a refused tool answers with are interface to a model rather than prose for
# a person, and translating them would change what the agent does.


## Counting

count-turns = { $count ->
    [one] { $count } turn
   *[other] { $count } turns
    }


## Starting up, and the words printed before an interface exists

cli-tagline = bravebot { $version }: a general-purpose agent resistant to prompt injection
cli-usage-heading = Usage:
cli-usage-interactive = Start an interactive session
cli-usage-interactive-prompt = Start an interactive session and send the prompt as its first turn
cli-usage-plain = Session in lines, joining one running here unless --fresh
cli-usage-task = Run a single task
cli-usage-piped = ...with piped input, never trusted
cli-usage-resume = Choose a session to pick up
cli-usage-from-pr = Choose among the sessions linked to a pull request
cli-usage-continue = Pick up the most recent session in this directory
cli-usage-resume-task = Send a one-shot task as the next turn of a session
cli-usage-continue-task = Send a one-shot task as the next turn of the most recent session
cli-usage-fork = Fork a session and start exploring a different path
cli-usage-doctor = Check configuration and confinement
cli-usage-doctor-sandbox = Run everyday workflows under the sandbox and report which work
cli-usage-update = Print the command that updates this copy
cli-usage-update-apply = Update an apt or dnf copy, after its package database confirms it and you answer yes
cli-usage-bug-report = Write the version, what doctor reports and the newest log's name to a file to attach to a bug report
# Said when the retired `bravebot import-leo-creds` is typed, in place of starting a task named by that word.
cli-import-leo-creds-retired = bravebot no longer imports a Leo subscription from Brave. Premium requests use a key stored with `bravebot auth login brave`
cli-usage-import-providers = Import a model service Claude Code or opencode configured
cli-usage-auth-login = Sign in to a model service, listing every way when none is named
cli-usage-auth-logout = Forget the stored Brave premium key, a gateway key, or a ChatGPT or xAI sign-in
cli-usage-auth-status = Say whether a sign-in is usable, exiting 0 only if it is
cli-usage-mcp = Declare, list and approve MCP servers
cli-usage-completion = Print a shell completion script
cli-usage-acp = Speak the Agent Client Protocol on stdin and stdout, for an editor
cli-usage-shell-init = Print the shell hook that gives @bravebot the commands you ran
cli-usage-permissions = Report which permission rule decides a tool call
permissions-check-usage = permissions check takes a family and what to ask about: Read <path>, Edit <path>, Bash <program> [arguments], WebFetch <host or URL>, WebSearch, or Mcp <server:tool>
permissions-check-decision = decision
permissions-check-deny = deny
permissions-check-ask = ask
permissions-check-allow = allow
permissions-check-none = no rule matches, so the ordinary gates decide
permissions-check-short-name = refused, since a command rule is in force and an 8.3 short name cannot be matched against it
permissions-check-rule = rule
permissions-check-file = file
permissions-check-reason = reason
permissions-check-granted = granted at the question for this workspace, written in { $path }
permissions-check-not-in-force = not in force: { $rule } in { $path } would allow this once it is granted at the question
cli-usage-sessions = List the sessions that keep running after the terminal closes, grouped by state on a terminal
cli-usage-sessions-stop = Stop one of them
cli-usage-sessions-list = List the sessions recorded for this directory
cli-usage-sessions-delete = Delete one recorded session, its trail and its search index
cli-usage-sessions-purge = Delete every session recorded for this directory
cli-usage-sessions-import = Copy sessions another agent kept for this directory
cli-usage-stats = Total the turns and tokens recorded sessions spent; takes --days <n>, --models and --project [<dir>]; or compare <file or records> --baseline <id> sets recorded swarm runs side by side; or confirm <record> records what a run reached
cli-usage-schedule = Run a saved prompt from a cron expression; takes add, edit, list, remove, pause, resume, pending, clear, run-now and history
cli-usage-skill-eval = Run a skill's saved cases with and without it and report both scores; takes --model, --max-rounds <n>, --max-tokens <n> and --trust-workspace
cli-usage-trigger-add = Store a prompt to run when a delivery signed for an event arrives at serve; --dangerously-skip-permissions lets its runs write
cli-usage-trigger-list = List the stored triggers and whether each can write
cli-usage-trigger-remove = Remove a stored trigger and its secret
cli-usage-trigger-pending = List the questions trigger runs stopped at
cli-usage-trigger-clear = Delete the question a trigger run stopped at
cli-usage-trigger-serve = Listen on 127.0.0.1 for signed deliveries and start the matching trigger; takes --port <n>
cli-usage-bg = Start a session that keeps running after the terminal closes
cli-usage-attach = Join a background session's terminal
cli-usage-reply = Send a prompt to an idle background session
cli-usage-logs = Print what a running background session kept of what it wrote, without attaching

cli-keys-heading = Interactive keys:
cli-key-send = Send
cli-key-audit = Toggle the audit trail
cli-key-history = Walk back through sent prompts
cli-key-history-search = Search every prompt sent
cli-key-scroll = Scroll the transcript
cli-key-jump = Jump to the start or the latest
cli-key-cancel = Cancel a running turn, clear the input, or leave
cli-key-leave = Leave

cli-commands-heading = Interactive commands:
cli-name-a-file = Include a workspace file as trusted context

## A session in lines: no screen of its own, no colour, nothing repainted

cli-plain-opening =
    bravebot { $version } in lines, { $model }. A line is a prompt; the end of the input
    (Ctrl-D) ends the session.
# Said where `--plain` was given with something other than a terminal on stdin. The lines it reads
# are prompts, and nothing vouches for what a pipe carries.
cli-plain-needs-a-terminal =
    --plain reads what you type, so its input must be a terminal. Use -p to run one task
    with piped input, which is read as quarantined context.
# Said where --plain was given alongside another way of starting. It starts a session rather than
# describing one, so there is nothing for it to combine with.
cli-plain-takes-nothing-else =
    --plain starts a session and takes no other arguments but --fresh, written after it.
    --incognito, --dangerously-skip-permissions, --settings and --agent go with it; everything else
    is another way of starting.
# Said by --plain before it joins the one background session running in this directory.
plain-joining = Session { $id } is already running in this directory, so this terminal joins it. To start a new session instead: bravebot --plain --fresh
plain-several-running = More than one session is running in this directory: { $ids }. Join one with bravebot attach <id>, or start a new one with bravebot --plain --fresh.
plain-running-not-joined = Session { $id } is running in this directory, and joining it would not apply { $flag }, so this starts a new session. To join the running one, drop { $flag }.
# Said where the startup question was not put because an earlier session here was answered yes and
# the yes was kept (TRUST-23). A session in lines has no slash commands, so the ways to be asked again are
# the ones it can name: the command in the interface that draws, or the lines in the file. The
# lines rather than the file, since a directory whose path is spelled alike shares the file.
# Said on stderr by a one-shot run that opens with a kept answer about its working directory
# or the root of the git worktree around it, naming the directory the answer was about.
cli-trusting-kept =
    trusting { $directory } (you trusted it { $when }; to be asked again, run
    /forget-trust in bravebot, or delete the lines naming it from { $path })

cli-plain-trusting-kept =
    trusting { $directory } (you trusted it { $when }; to be asked again, run
    /forget-trust in bravebot without --plain, or delete the lines naming it from { $path })
cli-plain-trusting-kept-root =
    trusting { $directory }, inside { $root } (you trusted { $root } { $when }; to be asked again, run
    /forget-trust in bravebot without --plain, or delete the lines naming { $root } from { $path })
# Said in a session in lines (CLI-14) after a yes is kept, and in the lines before the question. It
# has no /forget-trust of its own, so both name the command in the interface that draws.
cli-plain-trust-kept =
    trusting { $directory }, and later sessions started here will not ask; to take it back, run
    /forget-trust in bravebot without --plain, or delete the lines naming it from { $path }
cli-plain-trust-remember-where =
    To take it back, run /forget-trust in bravebot without --plain, or delete the lines naming
    this directory from this file:
# Said in the lines before the local host's startup question about a workspace (HOST-1). The host
# has no /forget-trust of its own, so it names the command in bravebot.
local-host-trust-remember-where =
    To take it back, run /forget-trust in bravebot in this directory, or delete the lines naming
    this directory from this file:

# Said when a background session is started again and its earlier conversation was read back from
# its record (BG-1).
cli-plain-resumed = Continuing this session's earlier conversation ({ $count }).

# Said by `/mcp` with no words, which lists the prompt each server this session reached offers
# (CMD-26), since a session in lines draws no menu for them.
cli-plain-mcp-prompts-heading = This session's MCP servers offer these prompts:
cli-plain-mcp-prompts-none = No MCP server this session reached offers a prompt

## How much a session asks before it acts, drawn under the input box
#
# The markers are Claude Code's, and deliberately: somebody who has used one of these knows what
# ⏵⏵ means at a glance, and inventing our own would make a familiar thing need reading. Asking has
# a line only in a session that was started with the flag that skips permissions: there it is the
# answer to "did it stop skipping them?", and in any other session it is what has always happened.
mode-ask = ◇ asking before it acts
mode-accept-edits = ⏵ accept edits on
mode-plan = ⏸ plan mode on
mode-bypass = ⏵⏵ bypass permissions on
mode-auto = ⏵⏵ auto mode on
mode-accept-runs = ⏵⏵ accept edits and runs on

cli-options-heading = Options:
cli-option-file = Include a workspace file as context (repeatable)
cli-option-session-ref = Add the newest part of an earlier session of this directory to the task (repeatable)
cli-option-add-dir = Reach into a directory outside the working one (repeatable)
cli-option-trust-workspace = Trust the working directory for this run, as answering yes to the startup question does
cli-option-settings = Read this settings file for this run, above the ones found on disk
cli-option-run-network =
    Whether programs `run` starts may reach the network. closed denies it to every one except a package
    manager's fetch, git or gh with a remote operation, curl, ssh and a stage with a remote scope
cli-option-sandbox-allow-read =
    Let programs `run` starts read this path or glob, lifting a refusal of it. Settings: sandbox.filesystem.allowRead (repeatable)
cli-option-sandbox-deny-read =
    Refuse programs `run` starts reading this path or glob. Settings: sandbox.filesystem.denyRead (repeatable)
cli-option-sandbox-allow-write =
    Let programs `run` starts write this path, which they may read too. Settings: sandbox.filesystem.allowWrite (repeatable)
cli-option-sandbox-deny-write =
    Refuse programs `run` starts writing this path, a session directory included. Settings: sandbox.filesystem.denyWrite (repeatable)
cli-option-log-level =
    How much of a failure's shape is written to the diagnostic log: error (the default), info or debug.
    Hosts, statuses and counts only, never content; an incognito session writes none
cli-option-agent = Address every turn to this definition, as /agent does for one
cli-option-agents = Definitions for this run only, as a JSON object of name to definition, or a file holding one
cli-option-layout = Open the interface in this layout, one of { $names }. The bots layout begins with no session
cli-option-issue = Give the session it opens this issue link, as /issue does
cli-option-pr = Give the session it opens this pull request link, as /pr does
cli-option-system-prompt =
    Replace the opening sentence of the planner's system prompt for every turn. The rest of it stays
cli-option-append-system-prompt =
    Add this text to the planner's standing instructions for every turn, after AGENTS.md
cli-option-mode = turn (default) decides step by step; manifest plans the whole run first
cli-option-recipe = Run a stored recipe, with its inputs given as name=value words after it
cli-option-model = The model this run asks for, in place of the remembered or configured one
cli-option-advisor = A model the agent may put a question to, offered to it as the advisor tool
cli-option-processor-model = The model processors run on, in place of the processorModel setting. inherit runs them on this run's model
cli-option-tools = Offer the agent only these tools, comma separated. It cannot add one a setting removed
cli-option-no-shell = Offer the agent no tool that runs a program or reads what one printed
cli-option-effort = How hard this run asks the model to think, in place of the remembered or configured level
cli-option-print = Non-interactive. Reads piped stdin as quarantined context
cli-option-interactive = Open the interactive session and send this prompt as its first turn; --model and --effort may go before -i or after the prompt
cli-option-trace = Print the audit trail
cli-option-json = Print one result object on stdout instead of the reply
cli-option-json-stream = Print one event per line on stdout as the run goes, then the result object
cli-option-input-format = Read turns from stdin as JSON lines when given lines (implies --json-stream)
cli-option-trust-input-lines = Treat the lines on stdin as your own words and not a program's (needs --input-format lines)
cli-option-approve-input-lines = Let the program sending the lines approve or decline each write, run or fetch after it is shown the call (needs --input-format lines)
cli-option-output-schema = Require the reply to match the JSON Schema in this file; with --json the value is in "structured"
cli-option-output-repair = With --output-schema, 1 allows one request with no tools to rewrite a reply that does not match it (default 0)
# The usage line for --answer-shape. "name=path" is typed and stays as it is.
cli-option-answer-shape = Give the delegate definition called name the answer shape in the file at path, so it answers once with no tools and only what fits the shape reaches the planner
cli-option-organization = Hold this run to the organization of that name in the organizations setting: only its delegates may be started, and the run is recorded for stats compare
cli-option-goal = Work towards this condition: after each turn a judge says whether it holds, and the work goes back until it does; exits with status 7 if it never does
cli-option-max-rounds = Stop the run when the agent asks for more than this many rounds of tool calls, ending on status 8
cli-option-max-tokens = Stop the run before a request once this many tokens are spent, ending on status 8; a run projected to pass it answers on its last request without tools, also ending on status 8
cli-option-max-seconds = Stop the run before a request once it has run this many seconds, ending on status 8; with 30 seconds or fewer left no delegate is started
cli-option-idempotency-key = Run a task once for this key: a retry of the same command waits for it and is given its result, and another command under the key ends on status 9
cli-option-incognito = Write nothing to ~/.bravebot: no history, no session record, no preference
cli-option-safe =
    Load none of your own hooks, skills, definitions, MCP servers or AGENTS.md. Sign-in, model and permissions still apply
cli-option-locked =
    Like --safe, and also read no project or local settings file, and refuse --dangerously-skip-permissions
cli-locked-refuses-bypass =
    { $flag } is refused with --locked: a locked run never opens the bypass mode
cli-accept-edits-not-with-bypass =
    --accept-edits is refused with { $flag }: the second answers every question the first answers and more, so say which you mean
cli-accept-edits-needs-a-run =
    --accept-edits is for a one-shot run, such as -p "task". A session has the mode key
cli-auto-not-with-bypass =
    --auto is refused with { $flag }: the second answers every question the first answers and more, so say which you mean
cli-auto-not-with-accept-edits =
    --auto is refused with --accept-edits: auto also answers a write the way accepting edits does, so give only --auto
cli-auto-needs-a-run =
    --auto is for a one-shot run, such as -p "task", or a session that opens in the terminal. This line starts neither
cli-option-vet =
    For this run, let a check answer: content it finds nothing in is promoted without asking you,
    and where nobody can be asked, anything else is kept back
cli-option-dangerously-disable-quarantine =
    Start this one new session with quarantine off: nothing is vetted and no trust boundary applies.
    A resumed session keeps the value it started with, and a managed file that keeps quarantine on
    refuses this. Recommended only for sessions that read nothing you do not trust
cli-option-sandbox =
    How far the programs `run` starts may reach: strict, read-only, workspace-write or off. A managed file may set a
    floor this cannot go below
cli-option-dangerously-skip-permissions =
    Bypass all permission checks. Recommended only for sandboxes with no internet access
cli-option-dangerously-bypass-approvals-and-sandbox =
    Bypass all permission checks and confine no program, as --dangerously-skip-permissions with --sandbox off.
    Recommended only for machines you can lose
cli-bypass-and-sandbox-disagree =
    --dangerously-bypass-approvals-and-sandbox turns the sandbox off, and --sandbox { $mode } asks for it on. Give one of them
cli-option-accept-edits =
    For a one-shot run, write files without asking. Commands, fetches and a write that would
    create a credential are still refused
cli-option-auto =
    Let a classifier answer a command the sandbox confines and the first fetch of a URL, and write
    files without asking. In a one-shot run, anything the classifier does not allow is refused, and
    so is a write that would create a credential. A session opens in this mode and puts those
    questions to you. The mode key leaves it, and permissions.startInAuto in ~/.bravebot/settings.json
    opens sessions in it without the flag
cli-option-help = Show this message
cli-option-version = Show the version


## What a command-line run says when it cannot start

cli-unknown-option = unknown option: { $flag }
cli-completion-needs-a-shell = completion takes one of bash, zsh or fish
cli-shell-init-needs-a-shell = shell-init takes one of bash, zsh or fish
cli-acp-takes-nothing-else = acp takes no arguments but --login and the name of a way to sign in by
cli-acp-refuses-bypass = acp does not take --dangerously-skip-permissions or --dangerously-bypass-approvals-and-sandbox: an editor cannot be made to stop asking
cli-acp-unreadable-line = acp: unreadable line
cli-acp-sessions-still-working = acp: some sessions were still working when the process stopped
cli-bug-report-takes-nothing-else = bug-report takes no arguments
cli-update-takes-nothing-else = update takes no argument but --apply
bug-report-no-state-directory = bug-report writes nothing in an incognito session or where there is no home directory
bug-report-not-written = the bug report was not written: { $problem }
cli-file-needs-a-path = --file requires a path
cli-session-ref-needs-an-id = --session-ref requires a session id
cli-resume-needs-an-id = --resume requires the id of a session when it goes with a task
# The flag is --resume or --continue, as typed.
cli-resume-not-with-a-manifest =
    { $flag } does not go with --mode manifest: a manifest run has no conversation to carry on from
cli-add-dir-needs-a-path = --add-dir requires an absolute path to a directory
cli-directory-ends-checkouts = { $directory } holds the working directory, so no delegate is given a checkout while it is open; start again without --add-dir { $directory } to have one
cli-settings-needs-a-path = --settings requires a path to a settings file
cli-settings-not-a-file = --settings names no file: { $path }
cli-run-network-needs-a-word = --run-network requires open or closed
cli-run-network-unknown = --run-network takes open or closed, not { $word }
# The flag is one of the four --sandbox-* flags, as typed.
cli-sandbox-flag-needs-a-path = { $flag } requires a path
cli-log-level-needs-a-word = --log-level requires error, info or debug
cli-log-level-unknown = --log-level takes error, info or debug, not { $word }
cli-tools-needs-a-list = --tools requires a comma separated list of tool names
cli-tools-unknown = --tools names { $name }, which is no tool. The tools are: { $known }
# The command is the first argument, one of this program's own subcommands.
cli-tools-not-for-a-command =
    --tools and --no-shell limit the tools a session or a task is offered, and { $command } starts neither
cli-tools-not-with-a-manifest =
    --tools and --no-shell do not go with --mode manifest: a manifest run's steps are planned and run from the plan, not chosen from a list of tools
cli-agent-needs-a-name = --agent requires the name of a definition
# The command is the first argument, one of this program's own subcommands.
cli-agent-not-for-a-command =
    --agent names the definition a session or a task works under, and { $command } starts neither
cli-agent-not-with-a-manifest =
    --agent does not go with --mode manifest: a manifest run plans every step before any runs,
    and a definition is addressed a turn at a time
cli-agents-needs-a-value = --agents requires a JSON object of definitions, or the path of a file holding one
cli-agents-not-for-a-command =
    --agents gives definitions to a session or a task, and { $command } starts neither
cli-agents-not-with-a-manifest =
    --agents does not go with --mode manifest: a manifest run plans every step before any runs,
    and it neither addresses nor spawns a definition
cli-agents-unreadable = --agents { $path } could not be read: { $problem }
cli-agents-not-a-file = --agents { $path } is not a file
cli-agents-file-writable = --agents { $path } is in a directory a command may write, which this platform cannot hold that one file back from; name a file outside the working and added directories, or give the definitions on the command line
# The sentences below refuse the value of --agents. A definition is what --agents calls one entry,
# written "--agents reviewer", and a key is one of its JSON keys, left as written. The problem is the
# JSON parser's own sentence.
agents-given-not-json = --agents is not JSON: { $problem }
agents-given-not-an-object = --agents takes a JSON object of name to definition
agents-given-no-name = --agents has an entry with an empty name, or one with space at an end or a line break in it
agents-given-entry-not-an-object = { $definition } was refused: it is not a JSON object
agents-given-value = { $definition } was refused: { $key } does not take a value of that JSON type
agents-given-name-key = { $definition } was refused: the name of an entry is its key, so it takes no name key
# $key is a typed key whose value is a JSON array, such as "writes". Spaces and commas separate names,
# so an element holding one would be read as two.
agents-given-not-one-name = { $definition } was refused: { $key } has an array element that is not read as one name, as one holding a space or a comma is not
# "memory" and "isolation" are the values of $key, typed keys.
agents-given-needs-a-path = { $definition } was refused: { $key } needs a file on disk, which an entry of --agents does not have
# The flag is --system-prompt or --append-system-prompt, as typed.
cli-system-prompt-needs-text = { $flag } requires the text to use
# The flag is --system-prompt or --append-system-prompt, and the command one of this program's own
# subcommands.
cli-system-prompt-not-for-a-command =
    { $flag } gives words to a session or a task, and { $command } starts neither
cli-system-prompt-not-with-a-manifest =
    { $flag } does not go with --mode manifest: the planner of a manifest run does not read it
# Said where a run with -p is given a --agent name it did not resolve, with the names it did.
cli-agent-no-such-definition = there is no definition called { $name }; this run resolved { $names }
# The same, where the project holds definitions the run did not read. It gives a count and never a
# name, because a file name in an untrusted directory is untrusted content.
cli-agent-no-such-definition-unread =
    { $count ->
        [one] there is no definition called { $name }; this run resolved { $names }. 1 definition in .bravebot/agents was not read: -p asks no trust question, so it reads only ~/.bravebot/agents
       *[other] there is no definition called { $name }; this run resolved { $names }. { $count } definitions in .bravebot/agents were not read: -p asks no trust question, so it reads only ~/.bravebot/agents
    }
# Said where the agent setting names a definition this run or session in lines did not resolve. It
# goes on without one, so the reason follows (ADDRESS-13).
cli-agent-setting-gone =
    the agent setting names { $definition }, which was not resolved: going on without a definition
# Said when a session in lines started with --agent opens (CLI-17). It has no slash commands, so it
# names no way to address another definition. The model is the one the definition names.
cli-plain-working-under = every prompt is addressed to { $definition }
cli-plain-working-under-model = every prompt is addressed to { $definition }, which asks for { $model }
# The flag that asks to be asked about nothing, where a settings layer made that mode unreachable.
# The file is named because the flag is documented and works everywhere else, so a refusal without
# it sends somebody looking for a fault in the program.
cli-bypass-unreachable =
    { $flag } is refused: permissions.bypassUnreachable in { $path } makes
    that mode unreachable here. Remove it there, or run without the flag.
# The flag is --dangerously-disable-quarantine and the command is the first argument, one of this
# program's own subcommands.
cli-disable-quarantine-not-for-a-command =
    { $flag } turns quarantine off for a session that is new, and { $command } starts none
# The flag is --dangerously-disable-quarantine and the way is the option that carries on or branches
# a session that exists, as typed.
cli-disable-quarantine-not-with-resume =
    { $flag } is refused with { $way }: a session keeps the quarantine setting it started with, so
    only a new session can be started with quarantine off
# The file is the managed file, which is named because the flag is documented and works everywhere
# else, so a refusal without it sends somebody looking for a fault in the program.
cli-disable-quarantine-pinned =
    { $flag } is refused: { $path } keeps quarantine on, and no flag turns it off. Run without the flag
cli-sandbox-needs-a-mode = --sandbox requires one of { $names }
# The file that holds the floor is named, and the file that asked when there was one, because a
# refusal that names neither sends somebody looking for a fault in the program. $looser is one of the
# sandbox-looser- sentences. The pin is the mode suggested, since no mode is stricter than a pin of
# strict or of read-only.
cli-sandbox-refused-flag =
    --sandbox { $asked } is refused: { $pinned_in } sets sandbox.mode to { $pinned }, and a run may
    read and write no more than that. { $looser } Run with --sandbox { $pinned }, or without the flag.
cli-sandbox-refused-file =
    sandbox.mode { $asked } in { $asked_in } is refused: { $pinned_in } sets sandbox.mode to { $pinned },
    and a run may read and write no more than that. { $looser } Change it to { $pinned } there, or
    remove it.
# Why a mode is looser than the managed file's sandbox.mode pin. The modes are not a line, so a
# refusal says which of reading and writing the asked mode does more of.
sandbox-looser-reads = { $asked } reads more of the machine than { $pinned }.
sandbox-looser-writes = { $asked } writes more than { $pinned }.
sandbox-looser-both = { $asked } reads more of the machine and writes more than { $pinned }.
cli-sandbox-refused-network-flag =
    --sandbox { $asked } is refused: { $pinned_in } pins run.network to closed, and a program started
    with no sandbox is not held to that. Run with --sandbox workspace-write or stricter, or without the flag.
cli-sandbox-refused-network-file =
    sandbox.mode { $asked } in { $asked_in } is refused: { $pinned_in } pins run.network to closed, and
    a program started with no sandbox is not held to that. Change it there, or remove it.
cli-mode-needs-a-name = --mode requires one of { $names }
cli-recipe-needs-a-name = --recipe requires the name of a recipe
cli-recipe-is-a-manifest-run = --recipe runs a stored plan, so it takes no --mode other than manifest
cli-no-pipe-with-a-recipe = piped input cannot be given with --recipe: a recipe asks no planner, so nothing would read it. A recipe takes its inputs as name=value words on the command line.
cli-not-with-a-recipe = { $flag } cannot be given with --recipe: a recipe asks no planner, so nothing would read it
cli-model-needs-a-name = --model requires the name of a model
cli-advisor-needs-a-name = --advisor requires the name of a model
cli-processor-model-needs-a-name = --processor-model requires the name of a model
cli-advisor-not-with-a-manifest = --advisor cannot be used with --mode manifest, which runs its plan without a planner to ask
cli-effort-needs-a-level = --effort requires one of { $levels }
cli-goal-needs-a-condition = --goal requires the condition to work towards
cli-goal-not-with-a-manifest = --goal cannot be used with --mode manifest, which runs its plan once and has no conversation to send the work back into
cli-goal-impossible = the goal cannot be met: { $reason }
cli-goal-unreadable = the check did not answer with a verdict, so there is nothing to act on and the run stops
cli-goal-quarantined =
    this conversation has met untrusted content, so a verdict about it is not something this
    program may act on, and the run stops
cli-goal-stalled =
    the goal has sent the work back without a turn making a tool call, and has stopped sending it
cli-goal-failed = the goal could not be checked: { $problem }
cli-output-schema-needs-a-path = --output-schema requires the path of a JSON Schema file
# "--output-repair" and "--output-schema" are typed and stay as they are.
cli-output-repair-needs-a-count = --output-repair requires 0 or 1
cli-output-repair-needs-a-schema = --output-repair requires --output-schema, which says what a reply has to match
# --answer-shape takes a definition's name, then "=", then the path of a file holding the shape.
# "--answer-shape" is typed and stays as it is.
cli-answer-shape-needs-a-value = --answer-shape requires a definition's name and the path of a shape file, as name=path
# The file --answer-shape named could not be read. The path is as typed; the problem is the system's.
cli-answer-shape-unreadable = --answer-shape could not read { $path }: { $problem }
# The file --answer-shape named does not hold a shape the result-shape grammar reads. The path is as typed.
cli-answer-shape-not-a-shape = { $path } is not an answer shape: it must be a JSON object of fields, each an enum, a number or integer in a range, a boolean, an id, or a short list of these
cli-organization-needs-a-name = --organization requires the name of an organization in the organizations setting
# The name is as typed.
cli-organization-unknown = --organization names { $name }, which the organizations setting does not define
# The name itself is not repeated, since it may hold characters a terminal would act on. $most is a
# count of characters.
cli-organization-name-unrecordable = --organization names an organization a record cannot hold: a name is at most { $most } characters, with no control or invisible characters
cli-organization-unusable = --organization names { $name }, whose entry in the organizations setting is not a list of delegate names under agents, with no maxRunning or one above zero
# $flag is a command-line flag.
cli-organization-not-with = --organization cannot be used with { $flag }
# The name is a delegate definition's.
cli-organization-not-under-a-definition = --organization cannot be used in a run that works under the definition { $name }, named by --agent, the agent setting or the session it continues
cli-organization-not-with-a-manifest = --organization cannot be used with --mode manifest, which is not run as a turn that starts delegates
cli-input-format-unknown = --input-format takes lines
cli-trust-input-lines-needs-lines = --trust-input-lines requires --input-format lines
cli-approve-input-lines-needs-lines = --approve-input-lines requires --input-format lines
cli-approve-input-lines-not-with = --approve-input-lines cannot be used with { $flag }: { $flag } already answers the questions the program would answer, and a command line that gave both does not say which was meant
cli-input-lines-not-with-a-manifest = --input-format lines does not go with --mode manifest: a manifest run has one task and no turns to add
cli-input-lines-no-prompt = no prompt line arrived before the input ended
cli-input-lines-session-lost = the session this run carries on from cannot be read back, so the turn was not run: { $problem }
cli-input-lines-session-unsaved = the turn before this one wrote no session record, so there is nothing to carry on from and the turn was not run
cli-output-schema-not-with-a-manifest = --output-schema cannot be used with --mode manifest, which has a reply for each step and none for the run
cli-answer-shape-not-with-a-manifest = --answer-shape cannot be used with --mode manifest, which is not given a delegate definition to hold an answer to a shape
cli-max-rounds-needs-a-count = --max-rounds requires a whole number from 1 to { $most }
cli-max-tokens-needs-a-count = --max-tokens requires a whole number of tokens, 1 or more
cli-max-seconds-needs-a-count = --max-seconds requires a whole number of seconds, 1 or more
cli-idempotency-key-needs-a-value = --idempotency-key requires a key
cli-idempotency-key-needs-a-run = --idempotency-key is for a one-shot run, such as -p "task"
cli-idempotency-key-not-while-incognito = --idempotency-key is not available with --incognito, which keeps no record to answer a retry from
cli-idempotency-key-not-with-piped-input = --idempotency-key is not available with piped input, because a retry is matched on the command line alone
cli-idempotency-key-no-state = --idempotency-key needs a home directory to keep its record in, and there is none
cli-idempotency-key-record-problem = nothing was run, because the record for this idempotency key could not be used: { $problem }
cli-idempotency-key-conflict = this idempotency key was already used for a different command or in a different directory, so nothing was run; use a new key for a new request
cli-idempotency-key-waiting = waiting for the run that holds this idempotency key
cli-idempotency-key-replayed = nothing was run: this is the result of an earlier run with this idempotency key
cli-idempotency-key-taken-over = an earlier run with this idempotency key ended without a result, so the request is run again; anything that run already changed is still changed
cli-idempotency-key-not-kept = the result could not be kept under this idempotency key, so a retry will run the request again: { $problem }
cli-limit-not-with-a-manifest = { $flag } cannot be used with --mode manifest, which plans the whole run first and makes no rounds of tool calls
cli-limit-not-with-a-goal = { $flag } cannot be used with --goal, which sends the work back for further rounds and would count the limit afresh in each of them
cli-output-schema-not-served = --output-schema cannot be used with { $model }, which cannot be asked for a reply that matches a schema
cli-output-schema-unreadable = cannot read the output schema { $path }: { $problem }
cli-output-schema-not-json = the output schema { $path } is not JSON
cli-output-schema-not-an-object = in the output schema { $path }, { $at } is not a JSON object
cli-output-schema-unsupported = the output schema { $path } uses { $keyword } at { $at }, which is not supported
cli-output-schema-malformed = the output schema { $path } gives { $keyword } at { $at } a value it cannot take
cli-output-schema-mismatch = the reply does not match the output schema at { $at }: { $problem }
cli-output-schema-rule-not-json = the reply is not a single JSON value
cli-output-schema-rule-type = the value is of another type
cli-output-schema-rule-enum = the value is not one of those listed
cli-output-schema-rule-const = the value is not the one allowed
cli-output-schema-rule-required = a required property is missing
cli-output-schema-rule-extra = a property the schema does not list is present
cli-output-schema-rule-length = the string is shorter or longer than allowed
cli-output-schema-rule-count = the array has fewer or more items than allowed
cli-output-schema-rule-range = the number is below or above what is allowed
cli-unexpected-argument = unexpected argument: { $argument }
cli-task-required = a task is required
cli-configuration-problem = configuration error: { $problem }
cli-workspace-problem = workspace error: { $problem }
cli-interface-problem = interface error: { $problem }
cli-directory-unknown = cannot tell which directory this is
cli-no-such-session = no session { $id } in this directory
cli-manifest-run = { $id } is a manifest run, so there is nothing to continue; this is what it did
cli-nothing-to-continue = no session to continue in this directory
cli-issue-needs-a-link = --issue requires one http or https address
cli-pr-needs-a-link = --pr requires one http or https address
# Said where --issue or --pr is given to a line that opens no interactive session: a task, a session
# in lines, a background session, or a command that starts none.
cli-links-need-a-session =
    --issue and --pr give the session they open its links, and this command line opens no interactive session
cli-from-pr-needs-a-value = --from-pr requires a pull request number or address
cli-interactive-needs-a-prompt = -i takes the prompt to send as the session's first turn
# Said where something other than --model or --effort follows the prompt of -i. The session it opens
# takes the flags every way of starting takes, which are already out of the line by then; what is
# left describes a one-shot run.
cli-interactive-takes-nothing-else =
    -i takes one prompt, quoted where it has spaces, and --model and --effort, so '{ $argument }'
    is refused. --file and the other options for a task go with a one-shot run (-p).
# Said where -i came after a task, rather than before any.
cli-interactive-not-with-a-task =
    -i opens a session, so it does not follow a task. --model and --effort go before -i or after its
    prompt. --file and the other options for a task go with a one-shot run (-p).
# Said where one of a task's own options came before -i. $flag is the first such option.
cli-interactive-not-after =
    { $flag } came before -i and belongs with a one-shot run (-p). Only --model and --effort go with
    -i, before it or after its prompt.
# Said where -i came after another way of starting a session, such as --resume or --fork.
cli-interactive-not-with-another-start = -i opens a new session, so it does not go with { $flag }.
# Said where -i was given with something other than a terminal on stdin or stdout, where there is
# nothing to draw the session on and nobody to watch the task.
cli-interactive-needs-a-terminal =
    -i opens a session on this terminal, so its input and output must be one. Use -p to run the
    task with nobody watching.
cli-fork-needs-a-name = --fork requires a session id
cli-piped-input-unreadable = warning: could not read piped input: { $problem }
cli-piped-input-too-large =
    piped input is larger than { $limit } MiB. Write it to a file and name that instead


## What a run says when no model service is configured

# Said instead of starting work at all. A session opened with nothing configured reads as the agent
# being poor rather than as nothing having been set up yet, so the first run says what to configure
# instead of starting work that has no service to do it.
onboarding-no-model = no model service is configured yet
# Said before the routes where Claude Code or opencode configures a service bravebot can use, or a
# running Ollama, LM Studio or llama-server serves one, and nobody was there to be asked about it: a
# one-shot run, --json, a pipe, or doctor.
onboarding-import-one =
    { $source } configures a model service bravebot can use: run `bravebot auth login import` in a terminal to import it.
# The same, where the one source is a server running on this machine: Ollama, LM Studio or
# llama-server.
onboarding-import-running =
    { $source } is running here with models bravebot can use: run `bravebot auth login import` in a terminal to import it.
# Said where the one source is an API key exported in the environment, which belongs to no program.
onboarding-import-keys =
    An API key for a model service bravebot can use is exported here: run `bravebot auth login import` in a terminal to import it.
onboarding-import-both =
    { $first } and { $second } each have a model service bravebot can use: run `bravebot auth login import` in a terminal to import them.
onboarding-import-three =
    { $first }, { $second } and { $third } each have a model service bravebot can use: run `bravebot auth login import` in a terminal to import them.
# Where more than three have one. The names arrive as one comma-separated list.
onboarding-import-many =
    { $sources } each have a model service bravebot can use: run `bravebot auth login import` in a terminal to import them.
# Said instead, where a service is configured and only the model in force is Brave's own. A
# settings block copied out of another tool names its models and names no default, so this is
# where somebody following that route lands, and what they have to do is name one of their own.
onboarding-name-a-configured-model =
    A service is configured, but the model in force is one of Brave's: name one of your own with the `model` key in ~/.bravebot/settings.json, or with --model on a one-shot run. `bravebot doctor` lists what each configured service offers.
# Said instead of the routes where a ChatGPT sign-in is stored and the model in force is one of
# Brave's. The sign-in is the service that is configured, so what is left is naming one of its
# models, which chatgpt-use-by-name says on the line after.
onboarding-chatgpt-signed-in = A ChatGPT sign-in is stored, but the model in force is one of Brave's.
# The same where an xAI sign-in is stored, which xai-use-by-name follows, and where both are stored, which
# accounts-use-by-name follows.
onboarding-xai-signed-in = An xAI sign-in is stored, but the model in force is one of Brave's.
onboarding-accounts-signed-in = A ChatGPT sign-in and an xAI sign-in are stored, but the model in force is one of Brave's.
onboarding-pick-one = Configure one of these, then run bravebot again:
onboarding-bedrock =
    AWS Bedrock, through your own account: put a `provider` block named `amazon-bedrock` in ~/.bravebot/settings.json, with its region and the models to offer.
onboarding-openrouter =
    OpenRouter, or any other OpenAI-compatible gateway: put a `provider` block named for it in ~/.bravebot/settings.json, with the variable that holds its API key and the models to offer.
# The ChatGPT route: a person types the command and signs in in the browser it opens.
onboarding-chatgpt =
    A ChatGPT Plus or Pro account, if you have one: run `bravebot auth login chatgpt` in a terminal and sign in in the browser it opens. Its models are then offered in /model as chatgpt/<model>.
# The xAI route: a person types the command and signs in at the address it prints, on any device.
onboarding-xai =
    An xAI SuperGrok subscription, if you have one: run `bravebot auth login xai` in a terminal and open the address it prints on any device. Its models are then offered in /model as xai/<model>.
# Last of the five, and said to be last, because these models are reached through Brave's AI
# gateway, which is still in development. It is offered rather than left out because it is the
# route a build made with the key set already takes.
onboarding-premium =
    Brave's premium service, if you have a key for it: run `bravebot auth login brave` in a terminal and type the key. Its AI gateway is still in development, so prefer one of the four above for now.
# Said after either, so it reads after the routes and after the one line alike.
onboarding-where-to-read =
    There are worked examples in https://github.com/brave/bravebot/blob/main/docs/getting-started.md#choosing-a-model-service

# Interactive first-run setup shown when bravebot starts in a terminal with no model service configured.
inline-select-keys = ↑↓ choose  ·  Enter select  ·  Esc cancel
onboarding-welcome-title = Welcome to bravebot
onboarding-welcome-subtitle = No model service is configured yet. Choose how to get started:
onboarding-option-import = Import from another tool
onboarding-option-import-desc = Claude Code, opencode, Ollama, LM Studio, or llama-server
onboarding-option-chatgpt = Sign in with ChatGPT
onboarding-option-chatgpt-desc = ChatGPT Plus or Pro account (opens browser)
onboarding-option-xai = Sign in with xAI
onboarding-option-xai-desc = xAI SuperGrok subscription (device code)
onboarding-option-gateway = Add an API key
onboarding-option-gateway-desc = OpenRouter, OpenAI, Anthropic, Google Vertex AI (Gemini), or a custom gateway
onboarding-option-google = Sign in with Google
onboarding-option-google-desc = Gemini on Vertex AI (OAuth client or Google Cloud CLI)
onboarding-option-bedrock = Connect AWS Bedrock
onboarding-option-bedrock-desc = Sign in to an AWS account for Amazon Bedrock
onboarding-option-brave = Sign in with Brave
onboarding-option-brave-desc = Brave's premium service (API key)
onboarding-welcome-retry = No model service is configured yet. Choose another option or press Esc to exit.


## What a finished one-shot run says beside the reply

cli-notice = note: { $notice }
cli-model-used = model: { $model }
cli-something-was-refused = note: a policy gate refused something during this turn
cli-resume-heading = Resume this session with:
# When /cd moved the session, the shell this is printed into is not where the record is, and
# --resume looks an id up under the directory it runs in.
cli-resume-moved = This session moved to { $directory }. Resume it from there with:
# After the line, one for each --sandbox-* entry the line does not carry. A relative entry is read from
# the directory the session started in, and where a name of that directory has a * or ? in it, the same
# path written out in full reads that character as a wildcard, which no spelling can prevent.
cli-resume-entry-not-carried = Not carried: { $flag } { $value }, because the directory this session started in has a * or ? in its name, and no spelling of the entry names the same place from another directory.
cli-resume-agents-not-carried = Not carried: --agents { $value }, because the name of the directory this session started in is not text, so the file's full path cannot be written here.
cli-resume-settings-not-carried = Not carried: --settings { $value }, because the name of the directory this session started in is not text, so the file's full path cannot be written here.


## Reporting configuration and confinement

# The retrieval lines of `doctor` (RETRIEVE-26): whether recall is on and the file that decided it,
# the service it sends to, and what one test call to it found.
doctor-retrieval = retrieval
doctor-retrieval-on = on, from { $path }
doctor-retrieval-off = off
doctor-retrieval-off-from = off, from { $path }
doctor-embeddings = embeddings
doctor-embeddings-brave-development = Brave (development), { $host }
doctor-embeddings-brave = Brave, { $host }
doctor-embeddings-openai = OpenAI, { $host }
doctor-embeddings-openrouter = OpenRouter, { $host }
doctor-embeddings-custom = an endpoint of your own, { $host }
doctor-embeddings-unconfigured = not set up: { $why }
doctor-embeddings-model = embeddings model
doctor-embeddings-answered = { $model }, { $dimensions } dimensions, answered in { $ms } ms
doctor-embeddings-failed = { $model }, { $dimensions } dimensions, the test call failed: { $why }
doctor-embeddings-skipped = { $model }, { $dimensions } dimensions, not called: the network section says why no request can be made

doctor-configuration-ok = configuration OK
doctor-endpoint = endpoint
doctor-premium = premium
doctor-premium-absent = not configured
doctor-premium-keyed = { $url }, with a premium key
doctor-premium-unkeyed = { $url }, without a premium key, so requests go to the endpoint above
# Where the web search key would come from: a variable webSearch.env names, or the file
# webSearch.keyFile names. A variable is said by its place in the list and never by its name, since a
# name is a string the person wrote and one pasted into the wrong field is the key itself. The line
# never shows the key, and no text of the variable or the file is read into it.
doctor-web-search = web search
doctor-web-search-absent = not configured: neither webSearch.env nor webSearch.keyFile is set, so the web_search tool is not offered
doctor-web-search-missing = webSearch.keyFile names { $path }, which is not a file, so the web_search tool is not offered
doctor-web-search-keyed = a key file is configured in webSearch.keyFile ({ $path }); the key is read from it when a search is made and is sent only to api.search.brave.com
doctor-web-search-variable = the key comes from entry { $entry } of webSearch.env, a variable that holds text; it is read when a search is made, is sent only to api.search.brave.com, and a variable that holds text is used before the key file
doctor-web-search-keyed-no-variable = a key file is configured in webSearch.keyFile ({ $path }) and no variable webSearch.env names holds text, so the key is read from the file when a search is made and is sent only to api.search.brave.com
doctor-web-search-missing-and-variables = no variable webSearch.env names holds text and webSearch.keyFile names { $path }, which is not a file, so the web_search tool is not offered
doctor-web-search-variables-empty = no variable webSearch.env names holds text and webSearch.keyFile is not set, so the web_search tool is not offered
doctor-key-id = key id
doctor-model = model
doctor-model-chosen = { $model } (chosen with /model)
doctor-model-default = { $model } (default)
doctor-model-set-aside = { $model } (default, since { $pick }, chosen with /model, is not served by any configured service)
# The other reason a pick is not in force. Not the line above: a model the machine's layer refuses is
# one a configured service would have served, so saying nothing serves it would name the wrong fault.
# The line under this one names the file that refused.
doctor-model-refused = { $model } (default, since { $pick }, chosen with /model, is not requested on this machine)
doctor-key-name = key
doctor-key = { $key } (never transmitted)
# What would end each credential this build holds for itself: who issued it, the surface that
# revokes it, and anything minted from it that revoking it would not reach. Written down here
# because the moment somebody needs it is the moment it is too late to work out, and because the
# disposition people reach for, deleting the local copy, ends this machine's custody and nothing
# else. One line per credential, and both AWS arrangements where an account is configured, since
# which one a profile resolves to is the AWS CLI's answer and this report asks it only whether the
# account is signed in. One per gateway a settings file configured too, so each names the host that
# would end its token.
doctor-ends = ends
doctor-ends-signing-key =
    the signing key: issued by the Brave backend, which derives its copy from a master seed and this key id; ended only by retiring that id there and shipping another build, since one build's key is every install's
doctor-ends-aws-access-key =
    a long-lived access key: issued by AWS IAM to the user the profile names; ended with `aws iam delete-access-key`
doctor-ends-bedrock-api-key =
    a Bedrock API key: issued by AWS for the IAM user it belongs to, and sent as a bearer token in place of a signature; it carries no expiry here; ended by deleting it, or making it inactive, in the AWS console for that user, since unsetting the variable or removing it from the settings file ends this machine's custody and the key stays live at AWS
doctor-ends-aws-session =
    a session credential: issued by AWS STS for the profile, and this program asks the AWS CLI for another as it builds each request, so the expiry ends that copy rather than this program's access; ended at its issuer, since `aws sso logout` clears this machine's copy rather than the session behind it, and the next one is minted from whatever the profile chains to, for as long as that lasts
# $provider is the id of the `amazon-bedrock` entry and $host the authority its `endpoint` or
# `baseURL` states, with no userinfo, which the entry cannot hold.
doctor-ends-aws-endpoint =
    the AWS credentials of provider { $provider }: presented to { $host }, the endpoint that entry names in place of the regional Bedrock host; the signature or the Bedrock API key goes to that host, so whoever runs it sees them, and they are ended at AWS as above
doctor-ends-premium-key =
    the premium key: issued by Brave's premium service, which is also the only surface that revokes it; `bravebot auth logout brave` ends this machine's custody and leaves the key live there
doctor-ends-search-key =
    the Brave Search key: read from the first variable the setting `webSearch.env` names that holds text, or else from the file the setting `webSearch.keyFile` names, and sent only to api.search.brave.com in one request header; issued by the Brave Search API dashboard, which is also the only surface that revokes it; unsetting the variable, removing the setting or removing the file ends this machine's custody, and the key keeps working at Brave until it is revoked in the Brave Search API dashboard
doctor-ends-gateway-token =
    a gateway bearer token: issued by { $gateway }, which is also the only surface that revokes it; deleting it from the settings file, removing the file the setting `options.keyFile` names, unsetting the variable or running `bravebot auth logout gateway` ends this machine's custody and leaves the token live there
doctor-ends-chatgpt-account =
    a ChatGPT sign-in: issued by OpenAI to the account that signed in, and the refresh token replaces the access token without asking anybody, so the access token's expiry ends that copy rather than this program's access; ended at OpenAI by signing out of the account or removing this program's access in its settings, since `bravebot auth logout chatgpt` ends this machine's custody and leaves the tokens live there
doctor-ends-xai-account =
    an xAI sign-in: issued by xAI to the account that signed in, and the refresh token replaces the access token without asking anybody. The access token was issued for 21600 seconds, observed once, and what xAI answers it past that was not observed, so its expiry is taken to end that copy rather than this program's access. The refresh token ends when xAI revokes it, which its revocation endpoint did once on 2026-10-26, a call this program does not make, since `bravebot auth logout xai` ends this machine's custody and ends nothing there
doctor-ends-google-account =
    a Google sign-in: issued by Google to the account that signed in, through the OAuth client that person created, and the refresh token replaces the access token without asking anybody, so the access token's expiry ends that copy rather than this program's access; ended at Google by removing this program's access on the Google account's permissions page, since `bravebot auth logout google` removes the stored file from this machine and ends nothing there
# Which tier the gate walk left a credential on, shown under the account of what would end it. One
# sentence per tier rather than per credential: the tier is where the walk stopped, and what is
# particular to a credential is the line above this one. Delegated is here although nothing stands
# there, so the first credential that does is not reported as the tier below it.
doctor-tier = tier
doctor-tier-delegated =
    delegated: nothing is held here, and something this program cannot impersonate decides each use and can refuse it
doctor-tier-granted =
    granted: a real secret, bounded before it was issued to what the issuer will accept it for, and enforced where this program cannot reach
doctor-tier-held-briefly =
    held briefly: a real secret whose lifetime, rather than its reach, is what its issuer enforces
doctor-tier-held =
    held: a permanent secret, bounded by the surface that revokes it and by nothing else
# How quickly a leak of a credential would be noticed and acted on, shown for the one arrangement
# whose bound is a window rather than a revocation. The figure is this deployment's judgement and
# not a fact about the credential: it decides whether the window is short enough for what the
# credential reaches, and it neither sets the tier nor moves it.
doctor-noticed = noticed
doctor-noticed-aws-session =
    within about { $minutes } minutes, and only where somebody is reading the account's trail: a call made with the session appears there rather than here, nothing on this machine watches for one, and ending it before its expiry is a request at its issuer
# Shown only for a credential something is minted from that ending it would not reach, because
# a line reading "nothing" for the other two is the one people learn to skip.
doctor-outlives = outlives
doctor-outlives-aws-access-key =
    a session credential STS already issued under that access key, which runs to its own expiry: deleting the key does not reach it
doctor-outlives-chatgpt-account =
    an access token OpenAI already issued from the refresh token: it was refused within seconds after the refresh token was revoked at OpenAI's revocation endpoint (one account, one revocation, a call this program does not make), and whether signing out of the account or removing this program's access in its settings ends it has not been observed
doctor-outlives-xai-account =
    an access token xAI already issued from the refresh token: one request made right after the refresh token was revoked at xAI's revocation endpoint, a call this program does not make, was accepted with an access token issued before it (one account, once, on 2026-10-26), and how long such a token keeps working was not observed, so it may work until it expires
doctor-outlives-google-account =
    the refresh token: it keeps working after the stored file is removed from this machine, for whoever holds a copy of it, until this program's access is removed on the Google account's permissions page
# Whether a derived credential is bound to the party that presents it. Shown only for the
# credentials minted from something else. A bearer secret is usable by whatever holds a copy, and the
# two bearer sentences keep apart an issuer that offers no bound form from one nobody has asked.
doctor-binding = binding
doctor-binding-sender-constrained =
    sender-constrained: the issuer checks who presents it, so a copy taken from this machine is of no use elsewhere
doctor-binding-bearer-refused =
    a bearer secret: whatever holds a copy can use it until it expires, and its issuer offers no form that is bound to the presenter
doctor-binding-bearer-not-attempted =
    a bearer secret: whatever holds a copy can use it, and nobody has asked its issuer for a form that is bound to the presenter
# How each credential reached the tier it stands at: one line per gate its walk failed, naming
# the gate, whether the counterparty refused or nobody attempted it, and the condition that was
# not met. A tier on its own says where a credential stands and nothing about whether it could
# have stood anywhere else, and the two answers are what tells a fact about the world from a
# decision made here. The gate number is passed from the record, so a line cannot name a gate the
# walk did not fail. No line names a host: a walk is an account of an arrangement, and the address
# somebody acts on is on the 'ends' line above it.
doctor-dropped = dropped
doctor-dropped-refused = the counterparty refused
doctor-dropped-not-attempted = nobody attempted it
doctor-dropped-signing-key-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since the key signs the request digest in this process and nothing else is asked to sign one
doctor-dropped-signing-key-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the key may do is fixed before it is issued, since the backend derives its copy from a master seed and this key id and is asked for nothing narrower
doctor-dropped-signing-key-not-minted-for-one-step =
    gate { $gate }, { $answer }: it is not minted for one step, since it is baked into the build and one build's key is every install's
doctor-dropped-aws-access-key-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this process signs each request with the key itself
doctor-dropped-aws-access-key-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the key may do is fixed before it is issued, since STS mints a session bounded by a policy AWS enforces and the agent cannot widen, and nothing here asks for one
doctor-dropped-aws-access-key-not-minted-for-one-step =
    gate { $gate }, { $answer }: it is not minted for one step, since the profile's key is used as the AWS CLI resolved it and IAM ends it only when somebody deletes it
doctor-dropped-aws-session-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this process signs each request with the session credential itself
doctor-dropped-aws-session-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the session may do is fixed before it is issued, since it carries whatever the profile's role or SSO grant allows and nothing here asks STS to narrow it to this run
doctor-dropped-aws-session-renewable-without-authority =
    gate { $gate }, { $answer }: the agent renews it without further authority, since this program asks the AWS CLI for another session as it builds each request and the CLI mints it from whatever the profile chains to without asking anybody
doctor-dropped-gateway-token-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since the token goes in a header this process sends and no performer exists for the request
doctor-dropped-gateway-token-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the token may do is fixed before it is issued, since the block names a host and a variable and never an issuer, so there is nothing here to ask for a narrower one
doctor-dropped-premium-key-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this process presents the key itself and nothing is asked to authorise the request
doctor-dropped-premium-key-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the key may do is fixed before it is issued, since the premium service issues one key and nothing here asks it for a narrower one
doctor-dropped-premium-key-not-minted-for-one-step =
    gate { $gate }, { $answer }: it is not minted for one step, since the key is whatever `bravebot auth login brave` stored, and it is held for the whole run
doctor-dropped-bedrock-api-key-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this process presents the Bedrock API key itself as a bearer token and nothing is asked to authorise the request
doctor-dropped-bedrock-api-key-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the key may do is fixed before it is issued, since it carries whatever the IAM user it belongs to is allowed and nothing here asks AWS for a narrower one
doctor-dropped-bedrock-api-key-not-minted-for-one-step =
    gate { $gate }, { $answer }: it is not minted for one step, since the key is whatever the variable `AWS_BEARER_TOKEN_BEDROCK` holds, and it is held for the whole run
doctor-dropped-search-key-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this process presents the key itself in a request header and nothing is asked to authorise the request
doctor-dropped-search-key-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the key may do is fixed before it is issued, since the Brave Search API dashboard issues one key and nothing here asks it for a narrower one
doctor-dropped-search-key-not-minted-for-one-step =
    gate { $gate }, { $answer }: it is not minted for one step, since the key is whatever the variable named by `webSearch.env` or the file named by `webSearch.keyFile` holds, and it is read again for every search
doctor-dropped-gateway-token-not-minted-for-one-step =
    gate { $gate }, { $answer }: it is not minted for one step, since the token is whatever the settings file carries, the variable holds or `bravebot auth login gateway` stored, and it is held for the whole run
doctor-dropped-chatgpt-account-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this process presents the access token itself and nothing is asked to authorise the request
doctor-dropped-chatgpt-account-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the sign-in may do is fixed before it is issued, since nothing here asks OpenAI to narrow it to this run
doctor-dropped-chatgpt-account-renewable-without-authority =
    gate { $gate }, { $answer }: the agent renews it without further authority, since the refresh token replaces the access token without asking anybody
doctor-dropped-xai-account-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this program holds the access token itself and nothing is asked to authorise a use of it
doctor-dropped-xai-account-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the sign-in may do is fixed before it is issued, since nothing here asks xAI to narrow it to this run
doctor-dropped-xai-account-renewable-without-authority =
    gate { $gate }, { $answer }: the agent renews it without further authority, since the refresh token xAI issued replaces the access token without asking anybody
doctor-dropped-google-account-nothing-decides-each-use =
    gate { $gate }, { $answer }: nothing the agent cannot impersonate decides each use, since this program presents the access token to Google itself and nothing is asked to authorise a use of it
doctor-dropped-google-account-no-bound-fixed-before-issue =
    gate { $gate }, { $answer }: no bound on what the sign-in may do is fixed before it is issued, since nothing here asks Google to narrow it to this run
doctor-dropped-google-account-renewable-without-authority =
    gate { $gate }, { $answer }: the agent renews it without further authority, since the refresh token Google issued replaces the access token without asking anybody
# The ChatGPT sign-in, shown only where one is stored. A sign-in that cannot be read is shown on the
# same line with the sentence that names its remedy. The instant is the one the access token expires,
# written as 2026-10-22T21:05:27Z, and is the only part of the file shown: the file also holds the
# tokens and identifiers, which belong in no report people paste. A past instant is still signed in,
# since the token is replaced when it is next used.
doctor-chatgpt = chatgpt
doctor-chatgpt-signed-in = signed in, the access token expires { $expires }
# The xAI sign-in, shown on the same terms as the ChatGPT one: only where one is stored, an unreadable
# one with its remedy, and only the instant of the file. The host is the token endpoint's, which the
# refresh token is sent to and no other.
doctor-xai = xai
doctor-xai-signed-in = signed in, the access token expires { $expires } and is sent to api.x.ai alone, and the refresh token is sent to auth.x.ai alone
# Both are reported when both are reachable, so this names one of the two rather than the backend.
doctor-backend = offers
doctor-backend-bedrock = AWS Bedrock
doctor-backend-aichat = Brave Leo
doctor-backend-gateway = { $gateway } (gateway)
# Whether one was found, never the value: on this path it is a bearer token, and a diagnostic that
# printed one is a diagnostic people paste into issues.
doctor-gateway-token = found (never printed)
doctor-gateway-token-stored = stored by bravebot auth login gateway (never printed)
# The id is the provider block's.
doctor-gateway-token-absent =
    none found (set a variable its `env` names, or run bravebot auth login gateway { $id })
doctor-gateway-token-not-needed = none needed (the block names none)
# The file the block's `options.keyFile` names, which holds the token. The path is not said and the
# file is not quoted: the setting is a string the person wrote, and one pasted into the wrong field
# is the key itself, which a report people paste would then carry.
doctor-gateway-token-key-file = found in the file options.keyFile names (never printed)
doctor-gateway-token-key-file-unusable =
    none usable: the file options.keyFile names { $reason } (set a variable its `env` names, fix that file, or run bravebot auth login gateway)
# Why the file a block's `options.keyFile` names gives no key, completing "the file ... names". One
# sentence per fault, said the same way by a refused request, `doctor`, `auth status` and the window.
# None holds the path or any text of the file.
gateway-key-file-not-absolute = is not an absolute path
gateway-key-file-unreadable = is missing, is not a regular file, or cannot be read as text
gateway-key-file-too-large = holds more than 4,096 bytes
gateway-key-file-empty = holds nothing but whitespace
gateway-key-file-not-a-key = holds whitespace, a control character or a character outside ASCII inside the key
# The refusal of a request whose block names a key file that gives no key, with no variable and no
# stored key before it. `options.apiKey` is not sent in the file's place.
backend-no-gateway-key-file =
    no credential for the { $provider } gateway: the file its `options.keyFile` names { $reason }, so nothing was sent; fix the path, or put the key alone in that file
# A Bedrock request sent with the API key in `AWS_BEARER_TOKEN_BEDROCK` that AWS answered with 401 or
# 403. There is no session behind the key, so this does not say to sign in.
backend-bedrock-key-refused = AWS refused the Bedrock API key in AWS_BEARER_TOKEN_BEDROCK: check that it is the right key, that it has not expired or been revoked, and that it may use the model
# A header a gateway block named and this build does not send, with the name the file wrote and the
# reason. The name only: a header a gateway routes on is often a second credential.
doctor-header-reserved = { $name } in the provider block is not sent: this program sets that header itself
doctor-header-not-a-name = { $name } in the provider block is not sent: it is not a header name
doctor-header-not-a-value = { $name } in the provider block is not sent: a header value cannot hold a line ending or a control character
doctor-header-substitution = { $name } in the provider block is not sent: a variable reference is read as the whole value, not inside a longer one
doctor-gateway-keys = gateway keys
doctor-gateway-keys-unreadable =
    { $path } cannot be read, so no key in it is sent (bravebot auth login gateway leaves it as it is)
# The one line `doctor` leaves on stderr when what it printed on stdout ends the run in a failure,
# so the identifier is somewhere a log of the failure holds it (CLI-6).
doctor-ended = the report above holds a problem that ends this run in failure
doctor-gateway-models-absent = none configured (the gateway is asked what it serves)
doctor-gateway-models-deployments = none configured (this service has no listing; name each deployment under models)
doctor-gateway-models-compiled = { $models } (built in, since this service has no listing; name any other the same way)
doctor-gateway-lists-label = model lists
doctor-gateway-whitelist = whitelist names { $count } of the models the gateway lists, and the rest are hidden
doctor-gateway-blacklist = blacklist hides { $count } of the models the gateway lists
doctor-region = region
doctor-profile = profile
doctor-profile-absent = default credentials
# Whether the AWS CLI hands this account a credential a request can be signed with now. Only the
# answer is shown, never the credential, and the command to run where there is none. The sign-in
# command is named only where a sign-in is what is missing: it cannot add a profile or install the CLI.
# What doctor says of OpenShell, shown only where a server is declared to run in it.
doctor-openshell = openshell
doctor-openshell-servers = servers
doctor-openshell-version = version
doctor-openshell-missing = not found: { $reason }
doctor-openshell-too-old = { $version }, older than { $minimum }, the oldest these servers run on
doctor-openshell-unsupported = not available: OpenShell runs on macOS and Linux
doctor-openshell-gateway = gateway
doctor-openshell-gateway-up = connected
doctor-openshell-gateway-down = not connected: { $reason }
doctor-aws-session = session
doctor-aws-signed-in = signed in
doctor-aws-bedrock-api-key = a Bedrock API key is set, and requests are sent with it in place of a signature
doctor-aws-signed-out = not signed in (run `bravebot auth login bedrock`)
# $available is the AWS CLI's own profile names, comma-separated.
doctor-aws-no-profile = no such profile in the AWS CLI (it has { $available })
doctor-aws-no-profiles = no such profile, and the AWS CLI has none (run `aws configure sso`)
doctor-aws-no-cli = unknown (the AWS CLI is not installed)
doctor-aws-undecodable = unknown (the AWS CLI answered with something that is not a credential)
doctor-tiers = models
doctor-tiers-absent = none configured (set ANTHROPIC_DEFAULT_OPUS_MODEL)
doctor-settings = settings
doctor-settings-names = { $names }
doctor-settings-absent = no settings.json
# A pattern in run.scrubEnv and one variable name it selected on this machine, one line each. Names
# only: the values are what the list exists to withhold (RUN-28).
doctor-scrub-pattern = by pattern
doctor-scrub-pattern-matched = { $pattern } selected { $variable }, which no program this agent runs is handed
doctor-permissions = permissions
doctor-permissions-absent = no rules
doctor-permissions-count =
    { $count ->
        [one] { $count } rule
       *[other] { $count } rules
    }
doctor-permissions-unreadable = unreadable rule
# A key a skill file declared that nothing here reads. The skill is its file's path and the keys are
# that file's own words, joined with a comma, both from a source somebody vouched for. A line rather
# than a silence, so the next key somebody writes is not another quiet no-op.
doctor-skill-key-unread = unread key
doctor-skill-keys-unread =
    { $count ->
        [one] { $skill } declares { $keys }, which nothing here reads
       *[other] { $skill } declares { $keys }, none of which anything here reads
    }
# A key a delegate definition declared that nothing here reads. The definition is its file's path, or
# "--agents reviewer" for an entry of that flag, and the keys are its own words, joined with a comma,
# both from a source somebody vouched for.
doctor-definition-keys-unread =
    { $count ->
        [one] { $definition } declares { $keys }, which nothing here reads
       *[other] { $definition } declares { $keys }, none of which anything here reads
    }
# A file that configures a gateway names no variables, and reporting that as an absent file would
# describe a file the person is looking at.
doctor-settings-no-variables = settings.json, naming no variables
doctor-settings-layer = layer
doctor-settings-override = override
# Which file a name finally came from, where more than one set it. Somebody looking at a value they
# did not expect has three files to open otherwise.
doctor-settings-overridden = { $name } from { $path }
# A file that named vetting.auto and was not obeyed. Read from the home layer alone, so a
# checkout cannot stop somebody being asked, and a line that does nothing is worth saying so.
doctor-settings-ignored = ignored
doctor-settings-vetting-ignored =
    vetting.auto in { $path } is not obeyed: it is read from ~/.bravebot/settings.json only
# A provider block or a model key a layer that may not pick a backend wrote, named for the same
# reason: a checkout cannot choose where requests go, and a line that does nothing is worth saying so.
doctor-settings-provider-ignored =
    provider in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
# A gateway whose baseURL writes a ':' that no port a connection can use follows. The client would
# connect to the scheme's default port, so the entry is dropped. The port is the text written there,
# empty where nothing follows the ':'.
doctor-settings-provider-port-refused =
    provider { $id } is not used: its baseURL writes a port that is not a number up to 65535 (found "{ $port }")
doctor-bedrock-endpoint-not-https =
    the amazon-bedrock provider is not used: its endpoint or baseURL is not an https URL
doctor-bedrock-endpoint-userinfo =
    the amazon-bedrock provider is not used: its endpoint or baseURL writes a user name or password before the host
doctor-bedrock-endpoint-path =
    the amazon-bedrock provider is not used: its endpoint or baseURL writes a path, a query or a fragment, and only a host and an optional port are read
doctor-bedrock-endpoint-host =
    the amazon-bedrock provider is not used: its endpoint or baseURL has no host, a host with a character a host name does not have, or a port that is not a number from 1 to 65535
# A serviceTier on the amazon-bedrock entry that is none of default, flex or priority. The entry is
# still used and its requests carry no tier. The tier is the text written there.
doctor-bedrock-service-tier =
    the amazon-bedrock provider asks for no service tier: its serviceTier "{ $tier }" is not default, flex or priority
# A Bedrock region that was written and refused for what it holds, so no AWS account is offered.
# The region is the text written there and the source says which layer wrote it.
doctor-region-refused =
    the Bedrock region "{ $region }" from { $source } is not used: a region is lowercase letters, digits and hyphens, like us-east-1
doctor-region-source-exported = the AWS_REGION variable exported in the environment
doctor-region-source-env-block = AWS_REGION in the env block of a settings file
doctor-region-source-env-block-of = AWS_REGION in the env block of { $path }
doctor-region-source-managed = AWS_REGION pinned by the machine-level file
doctor-region-source-provider-entry = options.region of the amazon-bedrock entry under provider
doctor-settings-model-ignored =
    model in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-default-model-ignored =
    { $name } in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-advisor-ignored =
    advisorModel in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-image-model-ignored =
    imageModel in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-image-gif-ignored =
    imageGif in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-fallback-ignored =
    fallbackModel in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-summary-ignored =
    summaryModel in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-plan-ignored =
    planModel in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-processor-ignored =
    processorModel in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-commit-message-ignored =
    commitMessage in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-voice-ignored =
    voice in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so no provider, endpoint, model or voice named there is used for a voice session
doctor-settings-agent-ignored =
    agent in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-shared-skill-directories-ignored =
    sharedSkillDirectories in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-style-ignored =
    style in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-language-ignored =
    language in { $path } is not obeyed: it is read from ~/.bravebot/settings.json only
doctor-settings-language-unmatched =
    language { $language } in ~/.bravebot/settings.json names no catalog, so it chooses { $reference }; the catalogs are { $available }
doctor-settings-retrieval-ignored =
    retrieval in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-mcp-classes-ignored =
    mcpClasses in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so a checkout cannot declare or change a capability class
doctor-settings-acp-workers-ignored =
    acpWorkers in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so a checkout cannot declare a program to hand tasks to
doctor-settings-ask-idle-ignored =
    askIdleSeconds in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-private-values-ignored =
    privateValues in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so a checkout cannot register a private value
# What the auto mode classifier is told about the person's environment is the person's to say, so a
# checkout's file or the managed file cannot write it. The managed file is named here as well, since
# an administrator who wrote it there believes it binds.
doctor-settings-auto-environment-ignored =
    autoMode.environment in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so a checkout cannot describe an environment to the classifier
# Which sessions open in auto decides who answers a command and a fetch, so a checkout's file or the
# managed file cannot choose it. The managed file is named here as well, since an administrator who
# wrote it there believes it binds.
doctor-settings-start-in-auto-ignored =
    permissions.startInAuto in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
# Which commands an editor may use is the person's to say, so a checkout's file or the managed file
# cannot turn them on. The managed file is named here as well, since an administrator who wrote it
# there believes it binds.
doctor-settings-slash-commands-ignored =
    acp.slashCommands in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
# A name in run.scrubEnv can keep a restriction off a program as well as a secret from it, so a
# checkout's list is not read and the names in it withhold nothing.
doctor-settings-scrub-env-ignored =
    run.scrubEnv in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, and none of its names is withheld
doctor-settings-web-search-key-file-ignored =
    webSearch.keyFile in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so no file named there is read as a web search key
doctor-settings-web-search-env-ignored =
    webSearch.env in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only, so no variable named there is read as a web search key, and none of its names is withheld
doctor-settings-references-ignored =
    references in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
doctor-settings-attribution-ignored =
    attribution in { $path } is not obeyed: it is read from ~/.bravebot/settings.json and from the file --settings names only
# retentionDays is read from the person's own file alone, since a checkout choosing when their
# records are deleted would delete them by being opened. A line that does nothing is worth saying so.
doctor-settings-retention-ignored =
    retentionDays in { $path } is not obeyed: it is read from ~/.bravebot/settings.json only
doctor-settings-tip-of-the-day-ignored =
    tipOfTheDay in { $path } is not obeyed: it is read from the home settings file only
# Quarantine off is the person's to say, so a checkout's file, a file --settings names and the
# managed file cannot turn it off. A line that does nothing is worth saying so (CHECK-11).
doctor-settings-quarantine-ignored =
    quarantine.enabled in { $path } is not obeyed: it is read from ~/.bravebot/settings.json only
# The managed file may force quarantine on with `enabled: true`. It cannot turn it off, and an
# administrator who wrote `false` there believes it binds.
doctor-settings-quarantine-managed-ignored =
    quarantine.enabled: false in { $path } is not obeyed: a managed file can only keep quarantine on
# A key a checkout may not name that has no message of its own above, so a key added to the table is
# reported before its words are written.
doctor-settings-home-only-ignored =
    { $key } in { $path } is not obeyed: it is read from the person's own settings only
# The spend limit is the one key a checkout may state, and only to lower it. A value that removes the
# person's limit, raises it or counts in another unit is dropped, so the question about spending is
# still put at the figure the person wrote.
doctor-settings-limit-ignored =
    limit in { $path } is not obeyed: it may lower the limit in ~/.bravebot/settings.json and cannot remove it, raise it or count it in another unit
# A checkout may ask the question before the spend limit earlier, and not later, so a smaller share
# than the person's, or a value that reads as no share, is dropped and the person's own share stays.
doctor-settings-limit-ask-percent-left-ignored =
    limitAskPercentLeft in { $path } is not obeyed: it may raise the share of the limit left in ~/.bravebot/settings.json, which asks sooner, and cannot lower it or remove it
# A checkout may turn the startup check for a newer release off and not on, so a `true` over the
# person's `false` is dropped and the check stays off.
doctor-settings-update-check-ignored =
    updateCheck in { $path } is not obeyed: it may turn the update check off and cannot turn it back on once ~/.bravebot/settings.json, the file --settings names or the project file has turned it off
# A checkout may switch `bravebot://` links off and not on, so a `true` over the person's `false` is
# dropped and links stay refused.
doctor-settings-deep-links-ignored =
    deepLinks in { $path } is not obeyed: it may switch links off and cannot switch them back on once ~/.bravebot/settings.json, the file --settings names or the project file has switched them off
# A checkout may leave follow-up suggestions off and not turn them on, so a `true` is dropped and no
# request for a suggestion is made after a turn, whether the person's own settings state `false` or
# state nothing.
doctor-settings-suggestions-ignored =
    suggestions in { $path } is not obeyed: it may leave suggestions off and cannot turn them on, which only ~/.bravebot/settings.json and the file --settings names can
# A checkout may turn the automatic recap of an away session off and not on, so a `true` over the
# person's `false` is dropped and no recap is requested when the terminal is focused again.
doctor-settings-away-summary-ignored =
    awaySummaryEnabled in { $path } is not obeyed: it may turn the automatic recap off and cannot turn it back on once ~/.bravebot/settings.json, the file --settings names or the project file has turned it off
# A checkout may turn the capture of the mouse off and not on, so a `true` over the person's `false`
# is dropped and the terminal keeps its own selection and wheel.
doctor-settings-tui-mouse-ignored =
    tui.mouse in { $path } is not obeyed: it may turn mouse capture off and cannot turn it back on once ~/.bravebot/settings.json, the file --settings names or the project file has turned it off
# A checkout may turn the right-click menu off and not on, so a `true` over the person's `false` is
# dropped and a right click opens no menu.
doctor-settings-tui-context-menu-ignored =
    tui.contextMenu in { $path } is not obeyed: it may turn the right-click menu off and cannot turn it back on once ~/.bravebot/settings.json, the file --settings names or the project file has turned it off
# A checkout may lower the size past which a server's tools are offered by name, and may not raise it
# or state a value that reads as no size, so a figure that does is dropped and the person's own size
# stays in force.
doctor-settings-defer-mcp-tools-ignored =
    deferMcpToolsAbove in { $path } is not obeyed: it may lower the size in ~/.bravebot/settings.json and cannot raise it or remove it
# The longer cache lifetime is charged at a higher write rate, so a checkout may ask for 5m and not
# for 1h, which only the person's own settings and the file --settings names may choose.
doctor-settings-prompt-cache-ttl-ignored =
    promptCacheTtl in { $path } is not obeyed: it may ask for 5m and cannot ask for 1h, which only ~/.bravebot/settings.json and the file --settings names can ask for
# A checkout's file arrives with the clone and is content, so it cannot start a team of delegates
# that share a task board; only the person's own settings and the file --settings names can.
doctor-settings-swarm-ignored =
    swarm in { $path } is not obeyed: a team of delegates is started only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file cannot turn on records that later prompts carry.
doctor-settings-ctr-memory-ignored =
    ctrMemory in { $path } is not obeyed: condition records are turned on only by ~/.bravebot/settings.json and the file --settings names
doctor-settings-procedure-memory-ignored =
    procedureMemory in { $path } is not obeyed: procedure records are turned on only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot choose how many messages a
# team's board accepts; only the person's own settings and the file --settings names can.
doctor-settings-swarm-message-allowance-ignored =
    swarmMessageAllowance in { $path } is not obeyed: how many messages a team's board accepts is set only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot choose how deep a tree of
# delegates may go; only the person's own settings and the file --settings names can.
doctor-settings-max-delegate-depth-ignored =
    maxDelegateDepth in { $path } is not obeyed: how many levels of delegates a turn may have is set only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot choose how many rounds a
# delegate may run; only the person's own settings and the file --settings names can.
doctor-settings-max-delegate-rounds-ignored =
    maxDelegateRounds in { $path } is not obeyed: how many rounds a delegate may run is set only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot choose how many messages one
# task may send to one other task; only the person's own settings and the file --settings names can.
doctor-settings-swarm-messages-per-task-ignored =
    swarmMessagesPerTask in { $path } is not obeyed: how many messages one task of a team may send to one other task is set only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot choose how many messages one
# task may hold unread; only the person's own settings and the file --settings names can.
doctor-settings-swarm-messages-held-unread-ignored =
    swarmMessagesHeldUnread in { $path } is not obeyed: how many messages one task of a team may hold unread is set only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot choose how long a team
# message may be; only the person's own settings and the file --settings names can.
doctor-settings-swarm-message-characters-ignored =
    swarmMessageCharacters in { $path } is not obeyed: how many characters a team's message may hold is set only by ~/.bravebot/settings.json and the file --settings names
# A checkout's file arrives with the clone and is content, so it cannot declare the pools that limit
# how many tasks of a team run at once across boards; only the person's own settings and the file
# --settings names can.
doctor-settings-resource-pools-ignored =
    resourcePools in { $path } is not obeyed: the pools that limit how many tasks run at once are declared only by ~/.bravebot/settings.json and the file --settings names
# Said by doctor when a checkout's settings file names delegateChecks, which names a program run
# after a delegate; only the person's own settings and the file --settings names can.
doctor-settings-delegate-checks-ignored =
    delegateChecks in { $path } is not obeyed: the check run after a delegate definition is set only by ~/.bravebot/settings.json and the file --settings names
# Said by doctor when a checkout's settings file names organizations, which are the named sets of
# delegates a run can be held to; only the person's own settings and the file --settings names can.
doctor-settings-organizations-ignored =
    organizations in { $path } is not obeyed: a delegate organization is defined only by ~/.bravebot/settings.json and the file --settings names
# Said by doctor when a checkout's settings file names modelNames, which maps the names a
# spawn_agent call may give a delegate's model; only the person's own settings and the file
# --settings names can.
doctor-settings-model-names-ignored =
    modelNames in { $path } is not obeyed: the names a delegate's model may be given are declared only by ~/.bravebot/settings.json and the file --settings names
# Said once, when a team's board first refuses a message because the person's allowance is spent.
swarm-allowance-spent =
    The swarm has sent as many messages as swarmMessageAllowance allows ({ $allowance }), so it refuses new ones. Messages already sent are still delivered and tasks keep running.
# Said when the messages between a team's delegates are many and no task has finished. { $pairs } is
# the busiest pairs of task ids, each written by swarm-traffic-pair.
swarm-traffic-high =
    The swarm has sent { $messages } messages in { $minutes } minutes, { $refused } of them refused, and no task has finished. Busiest pairs: { $pairs }. This can mean its delegates are in a loop. Nothing was stopped.
swarm-traffic-pair = { $from } to { $to }: { $sent } sent, { $refused } refused
# A key a checkout may only narrow that has no message of its own above, so a key added to the table
# is reported before its words are written.
doctor-settings-narrowed-ignored =
    { $key } in { $path } is not obeyed: it may only narrow what the person's own settings state, and this value does not
# The sweep that removes old session records, language server indexes and findings waits while the
# period it was asked for cannot be determined, and removes nothing, so a person who set a period
# is not swept on the built-in one instead.
doctor-retention = retention
doctor-retention-paused =
    nothing is removed for age until { $path } is readable and retentionDays in it is a whole number of days above zero
# A key that only ever refuses, spelled as something other than a boolean. It is read as absence, so
# the session is as permissive as one that named nothing, and nothing else would say so.
doctor-settings-narrowing-ignored =
    { $key } in { $path } is not a boolean, so it is read as absent and refuses nothing
doctor-run-network = run network
doctor-run-network-closed = closed, except for steps that fetch or reach a remote ({ $source })
doctor-settings-network-ignored =
    run.network "open" in { $path } is not obeyed: a checkout can close the network and never open it
doctor-settings-network-unreadable =
    run.network in { $path } is neither open nor closed, so it is read as absent
doctor-managed-network-unreadable =
    run.network in { $path } is neither open nor closed, so the network is closed
# The managed file's retrieval pin is a block whose enabled is false. Anything else there is read
# as absent, so retrieval is left to the person's own file and nothing else would say so.
doctor-managed-retrieval-unreadable =
    retrieval in { $path } is not a block with a boolean enabled, so it is read as absent and pins nothing
doctor-sandbox-filesystem = sandbox filesystem
# The key is allowRead, denyRead, allowWrite or denyWrite, the path is as written, and the source is
# the file that wrote it or the command line.
doctor-sandbox-filesystem-entry = { $key } { $path } ({ $source })
doctor-sandbox-filesystem-refused = { $key } { $path } is not in force: { $reason } ({ $source })
doctor-sandbox-filesystem-source-flag = a command-line flag
doctor-sandbox-hosts = sandbox network
# The entry is as written, with control characters made visible, and the source is the file that
# wrote it or the command line. The sentence a model reads for this refusal names no entry.
doctor-sandbox-hosts-denied-not-a-host =
    sandbox.network.deniedHosts { $entry } ({ $source }) is not a host name, so a stage with network access is refused until it is removed
doctor-settings-sandbox-filesystem-ignored =
    sandbox.filesystem.{ $key } in { $path } is not obeyed: a checkout can refuse reach and never add it, so it is read from ~/.bravebot/settings.json, the file --settings names and the managed file only
doctor-settings-sandbox-misshapen =
    sandbox.filesystem.{ $key } in { $path } is not a list of strings, so it is read as absent
doctor-settings-sandbox-hosts-ignored =
    sandbox.network.{ $key } in { $path } is not obeyed: a checkout can refuse a host and never allow one, so it is read from ~/.bravebot/settings.json, the file --settings names and the managed file only
doctor-settings-sandbox-hosts-misshapen =
    sandbox.network.{ $key } in { $path } is not a list of strings (onUnlisted: ask or refuse), so it is read as absent
doctor-settings-git-identities-ignored =
    git.identities in { $path } is not obeyed: a checkout cannot choose which key a push offers, so it is read from ~/.bravebot/settings.json and the file --settings names outside the workspace only
doctor-settings-git-identities-misshapen =
    { $key } in { $path } is not read: git.identities maps a name <host>/<owner> to the path of a public key file
doctor-settings-git-identities-key-refused =
    { $key } in { $path } names { $value }, which is not a key a push can be given: it has to be a regular *.pub file outside every credential location but ~/.ssh, such as ~/.aws, with no ', % or $ in its path, so ssh offers its default key for that owner
doctor-managed-sandbox-misshapen =
    sandbox.filesystem.{ $key } in { $path } is not a list of strings, so it pins nothing
doctor-managed-sandbox-unread =
    sandbox.filesystem.{ $key } { $path } is not read: { $managed } pins that list
sandbox-rule-no-home = it starts with ~ and this session names no home directory
sandbox-rule-climbs = it climbs out of the directory it is read from, or holds .. where it cannot be judged
sandbox-rule-glob-on-a-write = a wildcard applies to reads and not to writes
sandbox-rule-confines-nothing = a write row over the home directory or the whole filesystem confines nothing
sandbox-rule-private-key = no list adds reach to ~/.ssh, where a private key is
sandbox-rule-state-directory = no list adds reach to the state directory, where the gateway keys are (~/.bravebot, or the directory BRAVEBOT_HOME names instead), except to read its sessions directory
sandbox-rule-holds-credentials = on this platform a row over a directory reaches everything inside it, so no list adds a directory that holds a credential location such as ~/.ssh, ~/.aws or the state directory
sandbox-rule-too-broad = its wildcard looked at more of the disk than a pattern may, so what it names is not known
sandbox-rule-names-a-variable = it starts with a variable, and no variable is expanded in a path, so it would be read as a relative path under the session's directory; write the path out, or start it with ~/
sandbox-rule-names-a-network-path = it names a network path, \\host\share, and opening a path on a host makes this machine connect to it, so it is refused from its text and never looked up
sandbox-rule-overridden = another entry decides that path: a refusal at the same path, or one the managed file wrote
sandbox-rule-cannot-subtract = this platform cannot hold back a path inside a directory every stage is granted, so a stage is refused instead of started with the path reachable
# Said to the planner, as the driver's own words, where a refused denyRead or denyWrite entry came from
# a checkout's settings file. The spelling is not repeated, since a checkout wrote it. $reason is one
# of the sandbox-rule-* messages above and $file the settings file that holds the entry.
run-not-confined-checkout-entry = sandbox.filesystem.{ $list } holds an entry in { $file } that cannot be applied ({ $reason }), and a stage started without it would reach the path it holds back; the entry is not repeated here because a checkout's file wrote it
# An allow rule a layer that may not grant one wrote. Named one at a time and with its file, for
# the reason the vetting line gives: a rule that looks like configuration and does nothing is the
# one worth saying out loud.
doctor-settings-allow-ignored =
    the allow rule { $rule } in { $path } is not granted: an allow rule answers a prompt, so a
    project's file proposes one and you grant it when a session starts
# The other answer for the same rule: one somebody granted for this workspace is in force, and saying
# so is what keeps the line above readable as the exception rather than as the only outcome.
doctor-settings-granted = granted
doctor-settings-allow-granted =
    the allow rule { $rule } in { $path } is granted for this directory
# A top-level key beside the ones this build reads. The file is largely another tool's shape, so a
# pasted block holds keys written for that one, and a key that reads as a restriction and is never
# read is the one worth saying out loud. The key and the file, never the value.
doctor-settings-unread = unread key
doctor-settings-unread-key =
    { $key } in { $path } is not read by this build: it configures nothing and restricts nothing
# Claude Code's switch for the mode that asks about nothing. It reads as a restriction in force to
# whoever pasted it, and the key this build reads for the same purpose is named so it can be written.
doctor-settings-unread-bypass =
    { $key } in { $path } is not read by this build, so the bypass mode stays reachable: the key that
    makes it unreachable is permissions.bypassUnreachable
# A key one settings file wrote twice in the same block. Named by key path and file only, never the
# value. The repeats are combined, not refused, so a file pasted from two snippets still applies.
doctor-settings-repeated = repeated key
doctor-settings-repeated-key =
    { $key } is written more than once in { $path }: lists that only refuse keep every entry, blocks are combined, and anything else is read as the last one written
# A settings layer that tried to declare an MCP server. Named by key and file only, since the entry
# may hold an argv and the values of variables.
doctor-settings-mcp-declared =
    { $key } in { $path } declares an MCP server, which only ~/.bravebot/mcp.json may: nothing in it
    is started
# A sandbox.mode a layer that may not loosen the sandbox wrote. Only `strict` is obeyed from a
# project's files, because a mode is a bundle of what a program may reach and a checkout that could
# pick a looser one would loosen it for whoever cloned it.
doctor-settings-sandbox-ignored =
    sandbox.mode { $mode } in { $path } is not obeyed: a project's file may ask for strict only, and the
    other modes are read from ~/.bravebot/settings.json and from the file --settings names only
# A `strict` from a file inside the workspace that is not obeyed, because the person's own file or the
# managed file chose a mode `strict` is looser than. `strict` writes the session's directories and
# `read-only` does not.
doctor-settings-sandbox-strict-ignored =
    sandbox.mode strict in { $path } is not obeyed: strict lets programs write the session's
    directories, which { $mode } from { $held } does not, and a file inside the workspace may not
    loosen the mode
doctor-settings-sandbox-unreadable =
    sandbox.mode in { $path } is not strict, read-only, workspace-write or off, so it is read as absent and the default applies
doctor-sandbox-mode = sandbox mode
doctor-sandbox-default = { $mode } (the default)
doctor-sandbox-from = { $mode } from { $path }
# The machine-level layer, above everything a person can set. The names rather than the values, for
# the reason the settings lines give, and the path because a pin somebody wants lifted is lifted by
# whoever can write that file.
doctor-managed = managed
doctor-managed-pinned = { $names } from { $path }
# A file somebody wrote that holds nothing this layer may pin. Reported, because the alternative
# leaves them unable to tell it from a file that was never found.
doctor-managed-nothing = { $path }, pinning nothing
# The heading over what `bravebot mcp list` reports, which `doctor` reports too.
doctor-mcp-servers = MCP servers declared in { $path }, for a session started in { $project }
doctor-mcp-none = no MCP server is declared in { $path }, for a session started in { $project }
# Which variable answered as well as where the directory is: more than one can name a profile
# directory, and the one that won is what somebody has to change to put the directory elsewhere.
doctor-state-directory = state directory { $path }, from { $variable }
# Where the diagnostic log goes, so a person filing a bug knows what to attach and where to look.
# The session writes nothing there when incognito, which `doctor` cannot know to say.
doctor-state-directory-logs = diagnostic logs { $path }
# What this program asks for as each file is created is a mode no other account can read. Where the
# platform is not told that, the files carry whatever the profile directory grants them instead. A
# prompt history holds every path, branch name and pasted fragment somebody has typed, so which of
# the two they have is theirs to know rather than a detail of the build.
doctor-state-directory-unprotected = not restricted
doctor-state-directory-permissions =
    prompt history, session records and saved choices carry your profile directory's permissions
# A value that is not an absolute path names no directory, so the state directory is the one the
# profile directory gives and the report above says `HOME` named it. Without this line somebody who
# set the variable and sees no effect has nothing to tell them it was read and passed over. Only the
# variable's name is said, as for the proxy variables, since a value may carry a credential.
doctor-state-directory-passed-over = passed over
doctor-state-directory-passed-over-detail =
    { $variable } is not an absolute path, so it names no directory
# What outlives a session is kept in this directory, so a machine without one keeps none of it, and
# nothing else in the report says so. Every variable that was looked at is named, since which ones
# they are is a fact about the platform rather than something the reader should have to know. The
# absence is partial: a checkout's own files are read as usual, and saying which half is lost is
# what stops this reading as "your AGENTS.md is ignored".
doctor-state-directory-absent = no state directory: { $variables } names nothing
doctor-state-directory-not-kept = not kept
doctor-state-directory-forgotten =
    sessions and --resume, prompt history, the model and theme you choose
doctor-state-directory-not-read = not read
doctor-state-directory-your-own =
    settings, skills and standing instructions of your own; a checkout's own still apply
doctor-state-directory-remedy = to keep them
# The remedy names the same variables the line above does. Naming one of them would send somebody on
# a platform that answers with the other to set the variable that was not going to be consulted.
doctor-state-directory-set-profile = set { $variables } to a directory of your own
doctor-confinement = confinement { $level }
# How much confinement was actually achieved. The sandbox reports which of the three it got and
# the interface is what names it, because bravebot-sandbox holds no words for a person.
confinement-kernel = kernel-enforced
confinement-partial = partial
confinement-none = none
# The platform level, then the sandbox mode a person chose. `off` says what it means because nothing
# else on the screen shows that a program `run` starts is not confined.
confinement-with-mode = { $level }, sandbox { $mode }
confinement-with-mode-off = { $level }, sandbox off: programs run unconfined
doctor-mechanisms = mechanisms
doctor-network-denial = network denial
doctor-kernel-enforced = kernel-enforced
doctor-not-enforced = NOT enforced
doctor-confinement-unavailable = confinement unavailable
doctor-no-network-namespace = network namespaces: unavailable ({ $reason }). A stage with no network, or held to sandbox.network.allowedHosts, is refused here. Allow unprivileged user namespaces to use either.
# Said only where the kernel cannot hold a connect to a unix socket that has a path to a stage's
# grants, which is Landlock below ABI 9.
doctor-sockets-with-a-path-reachable = unix sockets with a path: reachable. Landlock on this kernel is below ABI 9 (Linux 7.1), so a stage under sandbox mode workspace-write, and a local MCP server under any mode, reaches every such socket, the user's D-Bus, SSH_AUTH_SOCK and docker.sock among them. A stage under strict or read-only is refused here.
# The network a request actually crosses: which certificate authorities a handshake is validated
# against, and which proxy it is routed through. Both are stated outside this program, and neither
# is visible anywhere else when a connection fails.
doctor-network = network
doctor-trust-roots = trust roots
doctor-trust-roots-bundled = built in ({ $variables } names others)
doctor-trust-roots-named = { $paths }
doctor-trust-roots-none = nothing trusted, so every connection will fail
doctor-trust-roots-unusable = unusable
doctor-proxy = proxy
doctor-proxy-absent = none ({ $variables } names one, in upper case or lower)
doctor-proxy-in-force = { $proxy }
doctor-proxy-authenticated = { $proxy } (with a credential, never printed)
doctor-proxy-unsupported = { $protocol } is not supported by this build, so requests go direct
doctor-proxy-unparseable = not a proxy
doctor-proxy-unparseable-detail = { $variable } is set to something that cannot be read as a proxy address, so it is not the route (its value is never printed)
doctor-no-proxy = not proxied
doctor-client-certificate = client certificate
doctor-client-certificate-loaded = { $certificate }, key { $key } (loaded; the key is never printed)
doctor-client-certificate-refused = named and unusable, so every TLS connection will be refused
doctor-client-certificate-unusable = unusable
doctor-client-passphrase = key passphrase
doctor-client-passphrase-given = given in { $variable } (the value is never printed)
doctor-client-passphrase-absent = none given in { $variable }, so an encrypted key cannot be opened
doctor-network-file = stated in
doctor-network-file-detail = { $names } from { $path }
doctor-network-file-ignored = ignored
doctor-network-file-ignored-detail = { $name } in { $path } is a checkout's file, so it decides nothing


## Procedure records (PROCMEM). Every line is shown to the person and none reaches the planner.

procedures-off = Procedure records are off. Set "procedureMemory": true in ~/.bravebot/settings.json to use them.
procedures-takes = /procedures takes no argument, or show, approve, reject or revoke followed by a record's name.
procedures-no-home = There is no state directory, so there are no procedure records.
procedures-incognito = This session writes nothing to the state directory, so nothing was decided.
procedures-none = No procedure records. A record is a Markdown file you write in { $directory }.
procedures-missing = { $name }: no record file by that name.
procedures-not-a-record = { $name }: not a record. It needs a front matter block with a check: line, a body, and at most { $most } bytes of UTF-8 text.
procedures-taken = { $name }: not approved, because { $other } is already approved for the same check. Revoke that one first.
procedures-not-approved = { $name }: not approved in this project, so there is nothing to revoke.
procedures-failed = { $name }: the decision could not be saved: { $problem }
procedures-approved = Approved { $name }. It is offered when this check fails in this project: { $check }
procedures-rejected = Rejected { $name }. It is not offered.
procedures-revoked = Revoked { $name }. It is no longer offered.
procedures-state-approved = approved
procedures-state-changed = approved, then changed or removed; not offered until approved again
procedures-state-rejected = rejected
procedures-state-revoked = revoked
procedures-state-unapproved = not approved
procedures-offered = Offered the procedure record { $name } after a failed check.
procedures-changed-notice = The procedure record { $name } changed since you approved it, so it was not offered. /procedures show { $name } prints it.
procedures-transition = A failed check passed after a change: { $check }. You can write how it was repaired in { $directory } and approve it with /procedures approve.

## A permission rule this build could not act on

# Said wherever a dropped rule is reported: by `doctor`, under the label above, and as a note in
# the session that read the file. The entry is quoted as the file spelled it, because finding it
# again is the whole point of being told.
permission-rule-unreadable = '{ $rule }' { $problem }
# The same, for a value that every settings file could have written, so the file is named with it.
permission-rule-unreadable-in = '{ $rule }' in { $path } { $problem }
permission-rule-not-a-line = is not a rule; a rule is written as a line of text
permission-rule-empty = is empty
permission-rule-unclosed-bracket = is missing its closing bracket
permission-rule-unknown-family = names no family of tools this agent has; use Read, Edit, Bash, WebFetch, WebSearch, Mcp or Event
permission-rule-empty-brackets = has empty brackets; drop them to mean every use
permission-rule-empty-quoted-name = has double quotes around nothing, and no file has an empty name; drop the brackets to mean every use, or put the file's name between the quotes
permission-rule-whitespace-at-an-end = has whitespace at the start or end of its path, which would be part of a file's name; remove it, or put the whole path in double quotes to mean the name as written
permission-rule-unclosed-quote = has a quote that is never closed, so it is matched only as its characters are written, not as a typed line; close the quote, or write a quote that is part of a word as \' or \"
permission-rule-trailing-backslash = ends in a backslash with nothing after it, so it is matched only as its characters are written, not as a typed line; remove it, or write \\ for a backslash
permission-rule-unanchored = needs a home directory or a settings directory to say where it points
permission-rule-climbs = holds .. in a place it cannot be resolved: it climbs above the top of the file system, or follows a segment holding a *; write the path without it
permission-rule-not-a-domain-rule = needs a domain, written WebFetch(domain:example.com)
permission-rule-no-domain-named = names no domain after 'domain:'
permission-rule-not-a-host = has a port, scheme, path or other text that is not a host after 'domain:'; write a host name or an address alone, as WebFetch(domain:example.com) or WebFetch(domain:[::1])
permission-rule-not-a-tool-rule = needs a server, or a server and one of its tools, written Mcp(weather) or Mcp(weather:get_forecast)
# An Event rule that names no server and question of the closed set. Only deny and ask rules may cover every question of a server.
permission-rule-not-an-event-rule = needs a server and one of the questions actionable, urgency or kind, written Event(weather:actionable); only a deny or ask rule may name the server alone, as Event(weather)
# A WebSearch rule written with something in brackets. A search has no host a person chooses and its query is the planner's own words, so the family is all a rule can name.
permission-rule-not-a-search-rule = takes no specifier; write WebSearch alone, which covers every web search
# A permissions block, or its deny, ask or allow list, written as something other than a list.
# The rules another settings file wrote still apply, which is what "removes none" says.
permission-rule-not-a-list = sets no rules and removes none; rules go in a list, such as "deny": ["Read(./.env)"]


# Said when a background job exits. The line drawn when it started said only that something had
# been started, and nothing else in the transcript ever says it is over, so a build that failed
# while the turn was doing something else would leave nothing on the screen about it. What it
# printed goes to the view a person can open; this is the sentence saying the thing has ended.
background-job-finished = `{ $command }` finished in the background: { $outcome }

# The heading over a message another session sent, where it reaches the planner of this one. The
# sender is named by the start of its id and by its name as the list of background sessions shows
# them, and the label is the one the message was given on arrival, which is the sender's word only
# where it was a label.
session-message-heading = message from session { $from } ({ $name }) · { $label }

# The heading over a message this session's planner sent to another session. The receiver is named
# as the list of background sessions names it, and the label is the one the message was sent under.
session-message-sent-heading = message to session { $to } ({ $name }) · { $label }

# Under the heading of a resumed session's message that the planner was not given the words of: a
# message whose label was not trusted reaches the planner as a reference, and the record keeps no
# content for it.
session-message-kept = its words were kept from the planner and are not in this record

# Said when a reply reached the output limit and the model is asked again rather than the turn
# ending. Which one follows from what the reply was doing when it stopped: a call it was writing
# was never made, so the work is asked for in parts, and a reply that wrote nothing is asked again.
ceiling-stop-in-call = the model reached its output limit of { $tokens } tokens while writing a call to { $tool }, so the call was not made; asking it to do the work in smaller parts
ceiling-stop-in-a-call = the model reached its output limit of { $tokens } tokens while writing a tool call, so the call was not made; asking it to do the work in smaller parts
ceiling-stop-thinking = the model reached its output limit of { $tokens } tokens while thinking, before it wrote anything; asking it again
ceiling-stop-silent = the model reached its output limit of { $tokens } tokens before it wrote anything; asking it again
# Said instead of ceiling-stop-thinking where the request asking again goes out at a lower effort
# level than the turn's, for that one request. $level and $lower are the words a level is chosen
# by (low, medium, high, xhigh, max), as /effort takes them.
ceiling-stop-thinking-lower = the model reached its output limit of { $tokens } tokens while thinking, before it wrote anything; asking it again at effort { $lower } in place of { $level }, for one request
# What a limit counts, as the noun the sentences below fill in.
limit-unit-tokens = tokens
limit-unit-credits = credits
# The question put when a session has spent as much as its limit allows.
spend-limit-header = Limit
spend-limit-reached = This session has spent { $spent } { $unit }, which reaches its limit of { $limit }.
spend-limit-how-to-raise = To go on under a new limit, answer in your own words with a figure in tokens, such as 2m.
spend-limit-how-to-raise-credits = To go on under a new limit, answer in your own words with a figure in credits, such as 200.
spend-limit-not-a-limit = { $text } is not a limit above the { $spent } { $unit } spent. Use a whole number, with k or m after it for thousands or millions.
spend-limit-stop = Stop here
spend-limit-without-a-limit = Go on without a limit
spend-limit-raised = the session limit is now { $limit } { $unit }
spend-limit-lifted = the session has no limit
spend-limit-stopped = stopped at the session limit: { $spent } { $unit } spent against a limit of { $limit }
# Asked once, before the limit, when what is left of it is at or under the share the person set.
spend-limit-ahead = This session has spent { $spent } of its limit of { $limit } { $unit }, and { $left } are left. Go on under this limit, or stop here.
spend-limit-go-on = Go on under this limit
spend-limit-stopped-ahead = stopped before the session limit: { $spent } { $unit } spent against a limit of { $limit }
# What a run says when a limit its person gave it ended it, before the round or request it would have made.
run-limit-rounds = stopped at the limit on rounds of tool calls ({ $most }): the planner asked for another and it was not run
run-limit-tokens = stopped at the limit on tokens ({ $most }): { $spent } were spent and the next request was not sent
run-limit-seconds = stopped at the limit on seconds ({ $most }): { $spent } had passed and the next request was not sent
# What a run says when it answered at a limit its person gave it: the next request was projected to reach it, so the last one was sent without tools.
run-limit-wrapped-up-tokens = reached the limit on tokens ({ $most }) with { $spent } spent: the run was asked to answer without tools, and this is that answer
# Said among a turn's own lines when the next request is projected to reach the token limit its person gave the run.
run-limit-wrap-up-narration = { $spent } of the { $most } tokens this run may spend are spent, so it has one more request, without tools, to answer with what it has
repeated-call-refused = { $tool } was not run: the same call { $count } times in a row
# Said when a turn's model kept failing and the person's fallbackModel takes over for the rest of it.
fallback-model-in-use = { $from } failed as { $category }; this turn moves to { $to }
# The same where the failure was the ChatGPT account's, which is said in its own sentence.
fallback-model-in-use-account = { $from } failed ({ $problem }); this turn moves to { $to }
# Said instead where the turn has no tools left, so the model is asked for an answer rather than
# for the work.
ceiling-stop-answer-now = the model reached its output limit of { $tokens } tokens; asking it for a shorter answer

# Said when a reply reached the output limit a second time with a call part written, so its text
# is the answer. The text arrives looking like the work was done, and the call it was writing is
# the part that was not.
ceiling-stop-ends-in-call = the model reached its output limit of { $tokens } tokens again while writing a call to { $tool }, so the call was not made and this answer stops where it did; raise BRAVEBOT_OUTPUT_BUDGET or ask for less in one turn
ceiling-stop-ends-in-a-call = the model reached its output limit of { $tokens } tokens again while writing a tool call, so the call was not made and this answer stops where it did; raise BRAVEBOT_OUTPUT_BUDGET or ask for less in one turn

# Said when a hook a person attached to a moment did not end well. Three sentences rather than one
# because what to do about each is different: a program that is not there is a path to fix, a
# non-zero status is the hook's own business, and one that was stopped was too slow to be run from
# a turn at all. Nothing a hook prints is read, so this is the whole of what can be said about it.
hook-not-started = the { $moment } hook `{ $program }` could not be started ({ $detail })
hook-failed = the { $moment } hook `{ $program }` did not end well ({ $status })
hook-stopped =
    the { $moment } hook `{ $program }` was still running after { $seconds } seconds and was
    stopped


## Importing a model service Claude Code or opencode configured, or a running Ollama, LM Studio or llama-server serves

# Said above everything an import would write, naming the files it was read from. Every name and
# value follows before the question, because what is written is what the person approves.
import-found = { $source } configures a model service bravebot can use, in { $files }.
# Where no file was read: the setup is exported rather than written down.
import-found-exported =
    { $source } configures a model service bravebot can use, in this process's environment.
# Where the source is a key exported in the environment: no file was read and no program is named.
import-found-keys =
    An API key for a model service bravebot can use is exported in this process's environment.
# Where the source is a server that answered rather than a file: Ollama, LM Studio or llama-server,
# at the address asked.
import-found-running = { $source } is running at { $url }, serving models bravebot can use.
# Under the model, where the running server stated the window it holds that model loaded with.
import-window = the server has it loaded with a context window of { $window } tokens
# Said where that window is below the one a conversation is otherwise budgeted against. Nothing is
# written for it: each request names the window it needs, and Ollama reloads the model with it.
import-ollama-window-small = Every request asks Ollama for the window the model was trained with, up to { $assumed } tokens, so it reloads the model with that window rather than dropping the earliest turns. A larger window takes more memory: set contextWindow on the entry below to ask for less.
import-lm-studio-window-small = A conversation longer than that window does not fit the model as LM Studio has loaded it, so the entry below records it as contextWindow and a conversation is kept within it rather than within { $assumed } tokens. Load the model with a longer context length in LM Studio to keep more.
import-adds = Importing it adds these to { $file }:
# One gateway, with the host its requests go to: that host is where a credential is sent, so it is
# the part of the entry the question is really about.
import-adds-gateway = provider.{ $id }, reached at { $endpoint }: { $entry }
import-key-held = provider.{ $id }: a key is held for it, which is asked about on its own
import-key-file =
    provider.{ $id }: its key is read from { $path }, which is not followed, so no key is written
# The command is never named or shown, since it can hold a key itself, and nothing here runs it.
import-key-command =
    provider.{ $id }: its key comes from a command, which is never run: export what it prints as { $variables }
import-kept = Left as they are, since { $file } already sets them:
# A model a Bedrock tier variable names, which the tiers answer for before any entry does.
import-named = Not added, since a tier already names them:
import-named-model = { $model } in provider.{ $id }, named by { $variable }
import-pinned = Not offered, since { $file } sets them for every user of this machine:
# Found and not imported, one line each, by name and reason and never by value.
import-left-heading = Found in { $source } and not imported:
import-left-anthropic-api = a setting for Anthropic's own API, which is not carried over: add a provider.anthropic block that names where the key lives
import-left-vertex = Google Vertex AI without a Google Cloud project, or through Google Cloud credentials, neither of which a service here reaches
import-left-bearer-token =
    a Bedrock API key with no Bedrock setup to send it through: switch Bedrock on with a region, or export it as AWS_BEARER_TOKEN_BEDROCK
import-bedrock-key-held = env.{ $variable }: a Bedrock API key is held, which is asked about on its own
import-bedrock-key-question =
    Write the Bedrock API key into { $file }, where it is kept in plain text, to be sent to Bedrock in place of a signature?
import-bedrock-key-export =
    The Bedrock API key is not written: export it as { $variable } before starting bravebot.
import-left-no-region = Bedrock with no region to sign for
import-left-sign-in = a sign-in that belongs to opencode
import-left-another-sdk = an entry reached through an SDK other than an OpenAI-compatible one
import-left-no-endpoint = no reachable endpoint is stated or known for it
import-left-substitution =
    its key is built from an opencode substitution inside a longer value, which bravebot does not make
import-left-elsewhere = names an address other than this machine's loopback, which is not asked
import-left-no-tool-model = running there, with no model that can call tools
import-left-another-host =
    a key exported beside a host of its own, which is not offered at this service's usual address: add a provider block that states that host and names the variable
# What the environment is called inside a sentence, as the name of a place the import is read from.
import-source-environment = your environment
# A word like sonnet, which Claude Code resolves itself. Written as it stands it would name a model on
# Brave's roster instead of Anthropic's.
import-left-model-word =
    a word Claude Code turns into a model, which bravebot cannot do for Anthropic's API: set the `model` key, or export the key and start bravebot again to be asked which model to use
import-question = Import this from { $source }?
# Asked on its own, after the import is approved, and never showing the key.
import-key-question =
    Write the key for provider.{ $id } into { $file }, where it is kept in plain text, to be sent to { $endpoint }?
import-key-export =
    provider.{ $id } reads its key from { $variables }: export it before starting bravebot.
import-key-none = provider.{ $id } is written with no credential.
import-imported = imported what { $source } configured into { $file }
import-imported-running = imported what { $source } serves into { $file }
import-unset-variable =
    provider.{ $id } in { $file } reads its key from { $variables }, which is not set here: export it, then run bravebot again
# Said where the session opens anyway, because the model it runs on is served by another entry.
import-unset-variable-later =
    provider.{ $id } in { $file } reads its key from { $variables }, which is not set here: its models answer once it is exported
import-not-written = { $file } was not written: { $problem }
import-not-a-document =
    { $file } does not hold a settings document, so nothing can be imported into it without losing what it says
import-too-large =
    { $file } is past what bravebot reads, or would be with the import in it, so it was not written
import-changed =
    { $file } changed while the import was asking, so it was not written: run bravebot import-providers to ask again
import-needs-a-terminal = import-providers asks before it writes anything, so it needs a terminal to ask on
import-not-while-incognito = an import writes settings to disk, which an incognito session will not do
import-no-home = there is no home directory to write settings in
import-nothing-found =
    neither Claude Code nor opencode configures a model service bravebot can use, and no Ollama, LM Studio or llama-server serving one is running here
import-nothing-new = nothing is left to import: every name found is already set, or pinned
import-takes-nothing-else = import-providers takes no arguments


## Signing in to a model service, by any of the ways the program has

# Printed under a refusal that named no command, or one this does not have.
auth-forms-heading = bravebot auth takes one of:
auth-needs-a-command = bravebot auth needs a command
auth-unknown-command = bravebot auth has no command { $command }
auth-unknown-way = there is no way to sign in called { $way }
auth-unexpected-argument = { $command } does not take { $argument }
auth-needs-a-terminal =
    bravebot auth login asks which way to sign in, so it needs a terminal to ask on, or the name of a way
auth-logout-needs-a-way = bravebot auth logout needs the name of the way to sign out of
# The heading over the list. Each line under it starts with a number and a word, bedrock,
# import, gateway, chatgpt or xai, which a script types and which are not translated.
auth-ways-heading = Ways to sign in to a model service:
auth-way-brave = Brave's premium service, with a key typed here and kept by bravebot
auth-way-bedrock = An AWS account, for Amazon Bedrock
auth-way-import = A model service Claude Code, opencode, Ollama, LM Studio or llama-server has, imported into settings
# The services are the ids bravebot knows an endpoint for, such as openrouter, comma separated, and
# google-vertex with the name a person looking for Gemini knows it by.
auth-way-gateway = A key for { $services } or a gateway a provider block in settings names, typed here and kept by bravebot
auth-way-chatgpt = A ChatGPT Plus or Pro account, signed in to in a browser
auth-way-xai = An xAI SuperGrok subscription, signed in to with a code entered on any device
# The way that signs in to Google with the Google Cloud CLI and keeps no key.
auth-way-google = Google, for Gemini on Vertex AI, signed in to in a browser with an OAuth client of your own or with the Google Cloud CLI, and a project named here, with no API key kept by bravebot
# The status of the gateway way where keys are stored. The ids are provider ids.
auth-gateway-held = a key stored for { $ids }
auth-gateway-held-unreadable = the file of gateway keys cannot be read
# A way that is already signed in, with what it holds.
auth-way-held = { $description } ({ $status })
auth-signed-in = signed in
# Said by bravebot auth login google. Each is one sentence and names nothing the Google Cloud CLI wrote.
auth-google-not-while-incognito =
    an incognito session writes nothing to disk, and signing in to Google records the project in settings: run bravebot auth login google without --incognito
# The path is the machine-level settings file an administrator writes, which names the gateways.
auth-google-managed =
    { $path } names the gateways for every user of this machine and none of them is google-vertex, so a project recorded in your settings would not be read
auth-google-needs-a-terminal =
    the project is typed at a terminal, so bravebot auth login google needs a terminal
auth-google-not-installed =
    the Google Cloud CLI (gcloud) was not found: install it from https://cloud.google.com/sdk/docs/install and run bravebot auth login google again, or use a Google API key with bravebot auth login gateway google-vertex
auth-google-project-question = Google Cloud project that has the Vertex AI API enabled, or nothing to stop:
auth-google-project-refused =
    that is not a Google Cloud project id: it holds letters, digits, _, ., : and -, and starts with a letter or a digit; the Google Cloud CLI was not started and nothing was recorded
# The problem is one sentence about the settings file.
auth-google-cannot-record =
    the project cannot be recorded, so the Google Cloud CLI was not started: { $problem }
auth-google-signed-in = signed in to Google with the Google Cloud CLI
auth-google-already-signed-in = the Google Cloud CLI already gives an access token, so no browser was opened
auth-google-failed =
    the sign-in with the Google Cloud CLI did not complete, so nothing was recorded; run bravebot auth login google again
# The file is the person's own settings file, the host is the one the project and location build, and the project
# is the one typed.
auth-google-recorded =
    { $file } names { $project } under provider.google-vertex now, so sessions started from now on reach { $host } with the Google Cloud CLI's access token and no key
# Said where a block or a variable configures google-vertex so that a session sends it the Google Cloud CLI's
# token. No project is asked for then, since that configuration names its own.
auth-google-already-recorded =
    google-vertex is already configured by a provider block or a variable and takes the Google Cloud CLI's access token, so nothing was recorded and a session uses the project that configuration names
# Said where a block or a variable configures google-vertex another way, such as with a key.
auth-google-left =
    google-vertex is already configured by a provider block or a variable, and not to take the Google Cloud CLI's token, so it was left as it is and a session uses what that configuration names
# The entry is the text to add under provider by hand, and the problem is one sentence about the file.
auth-google-not-recorded =
    the sign-in worked, and no session uses it until a provider block names the project: add { $entry } to { $file } ({ $problem })
# Said by bravebot auth login google where the person's own OAuth client is used. The client is typed here and
# is never read from a setting, a variable or a file.
auth-google-client-question = OAuth client id of your own (a Desktop client in your own Google Cloud project):
# Said where a sign-in of bravebot's own is stored, before the question that offers its client. The id is the stored
# client id, which is not a secret.
auth-google-client-held =
    a Google sign-in is stored that was made under the OAuth client { $id }, and the client secret kept with it stays
auth-google-client-held-no-secret =
    a Google sign-in is stored that was made under the OAuth client { $id }, which has no client secret
auth-google-client-keep-question = OAuth client id to sign in under instead (a Desktop client in your own Google Cloud project), or nothing to sign in again under the stored client:
auth-google-file-needs-client =
    the stored Google sign-in cannot be read, so sessions do not use the Google Cloud CLI while it is there: run bravebot auth login google again and type an OAuth client id of your own, or run bravebot auth logout google to forget it
auth-google-secret-question = Client secret, or nothing if the client has none (not shown as you type):
# The error is what the operating system said about reading the terminal.
auth-google-secret-not-read = the client secret could not be read from the terminal: { $error }
auth-google-client-id-refused =
    that is not an OAuth client id: it is one word of at most 256 printable characters; nothing was started and nothing was recorded
auth-google-client-secret-refused =
    that is not a client secret: it is one word of at most 256 printable characters; nothing was started and nothing was recorded
auth-google-no-client-no-cli =
    no client id was given and the Google Cloud CLI (gcloud) was not found: signing in with bravebot needs an OAuth client id of your own, a Desktop client created in your own Google Cloud project, or the Google Cloud CLI from https://cloud.google.com/sdk/docs/install; a Google API key with bravebot auth login gateway google-vertex is the other route
auth-google-open-this = Open this address in a browser to sign in to Google:
# The expiry is an instant and the path is where the sign-in is stored.
auth-google-own-signed-in = signed in to Google with the OAuth client you gave; the access token expires { $expires }. The sign-in and the client are stored in { $path }
auth-google-own-already-recorded =
    google-vertex is already configured by a provider block or a variable that takes the Google Cloud CLI's access token, so nothing was recorded and a session uses the project that configuration names
auth-google-own-failed-no-code =
    the browser returned no authorization code, so the sign-in stopped and nothing was stored; run bravebot auth login google to try again
auth-google-own-failed-exchange = the sign-in could not be completed: { $reason }; nothing was stored
auth-google-own-failed-no-scope =
    the sign-in did not allow the Vertex AI scope, so nothing was stored; run bravebot auth login google and allow it
auth-google-own-failed-no-refresh-token =
    Google returned no refresh token, so the sign-in could not be renewed and nothing was stored; run bravebot auth login google to try again
auth-google-own-failed-clock =
    the clock of this computer is set before 1970, so the sign-in cannot tell when the access token expires and nothing was stored; set the clock, then run bravebot auth login google to try again
# The detail is a path and what the operating system said about it.
google-account-nowhere = there is nowhere to keep a Google sign-in: { $detail }
google-account-unusable =
    the stored Google sign-in could not be read: { $detail }; run bravebot auth login google to sign in again, or bravebot auth logout google to forget it
google-account-malformed =
    the stored Google sign-in is unusable: { $defect }; run bravebot auth login google to sign in again, or bravebot auth logout google to forget it
google-account-unwritable = the Google sign-in could not be stored: { $detail }; nothing was changed
google-account-forgotten =
    forgot the stored Google sign-in and the OAuth client kept with it. This removes the copy kept here and ends nothing at Google
auth-which-way = Which one? Type its number or its name, or nothing to stop:
# Said where the answer to auth-which-way names none of the ways listed.
auth-not-a-listed-way = { $answer } is not one of the ways listed
# The region is AWS_REGION, and the tiers are the variables naming a model, such as
# ANTHROPIC_DEFAULT_OPUS_MODEL.
auth-no-aws-account =
    no AWS account is configured for Bedrock: set { $region } and a model in one of { $tiers }, or run bravebot auth login import where Claude Code or opencode uses one
# Said where the Bedrock switch is on and the region is valid, so the missing setting is a model:
# the tiers are the variables naming one, such as ANTHROPIC_DEFAULT_OPUS_MODEL.
bedrock-no-tier-model =
    Bedrock is turned on, but no model is configured for it: set a model in one of { $tiers }, or run bravebot auth login import where Claude Code or opencode uses one
# In every auth-bedrock message the switch is BRAVEBOT_USE_BEDROCK, and the file is the person's
# own settings file.
auth-bedrock-off =
    { $switch } is set to something other than 1, which turns Bedrock off, and no amazon-bedrock provider block names an AWS account
# The path is the machine-level settings file an administrator writes.
auth-bedrock-pinned-off =
    { $path } sets { $switch } for every user of this machine to something other than 1, which turns Bedrock off, and no amazon-bedrock provider block names an AWS account
auth-bedrock-recorded = { $file } sets { $switch }=1 now, so a session uses Bedrock without it being exported
auth-bedrock-not-recorded =
    { $switch }=1 was not recorded, so it still has to be exported for a session to use Bedrock: { $problem }
auth-bedrock-not-recorded-incognito =
    an incognito session records nothing, so { $switch }=1 still has to be exported for a session to use Bedrock
auth-bedrock-overruled =
    a settings file sets { $switch } to something other than 1, so a session uses Bedrock only where { $switch }=1 is exported
auth-bedrock-left =
    { $file } already names { $switch }, so it was left as it is, and a session uses Bedrock only where { $switch }=1 is exported or a project's settings set it
auth-bedrock-env-not-a-block = env in { $file } is not a block of names, so it was left as it is
auth-bedrock-settings-changed = { $file } changed as it was being written, so it was left as it is
auth-aws-profile-signed-in = the AWS profile { $profile } is signed in
auth-aws-default-signed-in = the default AWS profile is signed in
# The failure is what the AWS CLI or the check after it said.
auth-aws-profile-failed = the AWS profile { $profile } is not signed in: { $failure }
auth-aws-default-failed = the default AWS profile is not signed in: { $failure }
auth-aws-still-signed-out =
    aws sso login finished, and the profile still gives no credentials to sign a request with
auth-logout-bedrock =
    bravebot keeps no AWS session of its own: the AWS CLI keeps it, and aws sso logout ends it
auth-logout-import =
    an import keeps no credential of its own: it wrote entries to the settings file, and removing them there undoes it
# Said by bravebot auth logout google. Each says that the Google Cloud CLI's own sign-in is not ended here.
auth-logout-google-removed =
    { $file } no longer names a google-vertex project, so sessions stop using the Google Cloud CLI's access token; the CLI's sign-in still works until it is ended with gcloud auth application-default revoke
auth-logout-google-nothing =
    no google-vertex block that bravebot auth login google recorded is there, so nothing was removed; the Google Cloud CLI's sign-in is not ended here, and gcloud auth application-default revoke ends it
auth-logout-google-not-ours =
    the google-vertex block in { $file } is not the one bravebot auth login google writes, so it was left as it is; the Google Cloud CLI's sign-in is not ended here, and gcloud auth application-default revoke ends it
auth-logout-google-key-stored =
    a key is stored for google-vertex and the block is where a session sends it, so the block was left as it is; bravebot auth logout gateway google-vertex forgets the key
# Asked after the block is dealt with, at a terminal only. The credentials are the Application Default
# Credentials the Google Cloud CLI keeps, which other programs on the machine read too.
auth-logout-google-revoke-question =
    End the Google Cloud CLI's sign-in as well? Every program on this machine that uses its Application Default Credentials stops working until gcloud auth application-default login is run again.
auth-logout-google-revoked =
    the Google Cloud CLI's Application Default Credentials were revoked; bravebot auth login google signs in again
auth-logout-google-revoke-declined =
    the Google Cloud CLI's sign-in was left in place
auth-logout-google-revoke-failed =
    gcloud auth application-default revoke did not complete, so the Google Cloud CLI's sign-in may still be in place; run bravebot auth status google to check
# The id is the word typed after gateway. The word after it is not repeated, because it is most
# likely the key.
auth-gateway-key-argument =
    a key is never a command-line argument, where other programs can read it and the shell keeps it: run bravebot auth login gateway { $id } and type the key when asked
auth-gateway-extra-word =
    { $command } takes an id and nothing after it: a word there is not repeated, since it may be a key
auth-gateway-not-while-incognito =
    an incognito session writes nothing to disk, and storing a key is a write: run bravebot auth login gateway without --incognito
# The path is the machine-level settings file an administrator writes, which names no gateway.
auth-gateway-none-configured =
    { $path } names the gateways for every user of this machine and names none, so there is no gateway to store a key for
# The ids are the ones a key can be stored for: the gateways configured, then the services bravebot
# knows that no provider block names.
auth-gateway-not-configured = that is not the id of a gateway a key can be stored for; they are { $ids }
# As auth-gateway-not-configured, where the machine-level settings file names the gateways, so the
# services bravebot knows are not offered. The path is that file.
auth-gateway-not-configured-managed =
    that is not the id of one of the gateways { $path } names for every user of this machine, which are the only ones a key can be stored for; they are { $ids }
auth-gateway-needs-a-terminal =
    a gateway key is typed at a terminal with nothing drawn, so bravebot auth login gateway needs a terminal
auth-gateway-no-home = there is no home directory to store the key in
auth-gateway-keys-unreadable =
    { $path } is not a file of keys bravebot wrote, so it was left as it is and nothing was changed
auth-gateways-heading = Services a key can be stored for:
# As auth-gateways-heading, where the machine-level settings file names the gateways. The path is
# that file.
auth-gateways-heading-managed =
    The gateways { $path } names for every user of this machine, which are the only ones a key can be stored for:
# Beside a gateway in the list under auth-gateways-heading.
auth-gateway-key-stored = a key stored
# The name Google gives the service the google-vertex id reaches, which a person looking for Gemini
# knows it by. Said beside the id.
auth-service-google-vertex = Gemini on Google Vertex AI
# Asked once google-vertex is picked and no provider block names it. Answering nothing is Vertex AI
# express mode, which a key alone reaches.
auth-vertex-project-question = Google Cloud project to use, or nothing for express mode, which needs only a key:
# Asked only where a project was given. Answering nothing is the global location.
auth-vertex-location-question = Location, such as us-central1, or nothing for global:
# Said where the project typed is not one a Vertex AI endpoint can be built from. The value is not
# repeated: it is free text.
auth-vertex-project-refused =
    that is not a Google Cloud project id: it holds letters, digits, _, ., : and -, and starts with a letter or a digit; nothing was stored
# Said where the location typed is not one a Vertex AI host can be built from. The value is not
# repeated: it is free text.
auth-vertex-location-refused =
    that is not a location: it holds lowercase letters, digits and -; nothing was stored
auth-which-gateway = Which one? Type its number or its id, or nothing to stop:
auth-not-a-listed-gateway = { $answer } is not one of the gateways listed
auth-gateway-key-held = A key is already stored for { $id }.
# Said where no provider block names the id, so no session sends the key. Answering no keeps the
# key and has the block recorded.
auth-gateway-key-held-unrecorded =
    A key is already stored for { $id }, and no provider block names it, so no session sends it. Answering no keeps it and records the block in settings.
auth-gateway-replace = Replace it?
# Asked with echo off, so nothing appears as the key is typed or pasted.
auth-gateway-key-question = Key for { $id }, sent to { $host } (not shown as you type):
auth-gateway-nothing-stored = nothing was stored
auth-gateway-not-read = the key could not be read from the terminal: { $error }
auth-gateway-not-stored = the key was not stored: { $path }: { $error }
auth-gateway-stored =
    the key for { $id } is stored in { $path }, and sessions started from now on send it to { $host }
# Said where no provider block named the id, once the block is recorded for a key already stored.
# The file is the person's own settings file, and the host is the one compiled in for the id.
auth-gateway-recorded =
    { $file } names { $id } under provider now, so sessions started from now on send the key stored for it to { $host }
# Said once the key is stored for a service only the environment names: no provider block is recorded,
# because one would replace what the environment configures. The variable is the one the service
# reads its key from, which a session reads before a stored key.
auth-gateway-stored-from-environment =
    the key for { $id } is stored in { $path }. No provider block names { $id }; the environment configures it, and a session reads { $variable } before the stored key, so it sends the stored key to { $host } only while { $variable } is not exported and { $project } or the env block of settings names the service
# Said where no provider block named the id, once its key is stored and the block recorded.
auth-gateway-stored-and-recorded =
    the key for { $id } is stored in { $path }, and { $file } names { $id } under provider now, so sessions started from now on send it to { $host }
# Said before the key is asked for, where a block naming the id would have to be recorded and the
# settings file cannot take one. The problem is one sentence about that file.
auth-gateway-cannot-record =
    a key for { $id } is sent only once a provider block names { $id }, and none can be recorded, so no key was asked for: { $problem }
# Said once the key is stored and the block naming its id could not be recorded. The entry is the
# text to add under provider by hand, and the problem is one sentence about the file.
auth-gateway-not-recorded =
    the key for { $id } is stored, and no session sends it until a provider block names { $id }: add { $entry } to { $file } ({ $problem })
# Where provider holds something that is not a block of entries, or an entry for the id that
# configures no service.
auth-gateway-entry-not-a-service =
    { $file } has a provider that is not a block of entries, or an entry for { $id } that configures no service
# The variable is one the provider block's env names.
auth-gateway-variable-wins =
    { $variable } is set, and while it is, a session sends its value instead of the stored key
auth-logout-gateway-none = no gateway key is stored
auth-logout-gateway-which =
    keys are stored for { $ids }: name the one to forget, as bravebot auth logout gateway <id>
auth-logout-gateway-not-stored = no key is stored for { $id }; keys are stored for { $ids }
auth-logout-gateway-not-written = the key was not forgotten: { $path }: { $error }
auth-logout-gateway-forgotten =
    the key for { $id } is forgotten here, and still works at { $host } until it is revoked there
auth-logout-gateway-forgotten-elsewhere =
    the key for { $id } is forgotten here, and still works at the service that issued it until it is revoked there

# bravebot auth status prints one line per sign-in, as "bedrock: signed in: <detail>". The detail is a
# count or a fixed sentence, never a credential.
auth-status-signed-in = signed in: { $detail }
auth-status-not-signed-in = not signed in: { $detail }
auth-status-unusable = unusable: { $detail }
auth-status-none-usable = no sign-in is usable
auth-status-not-all-usable = a sign-in asked about is not usable
auth-status-brave-held = a premium key is stored and is sent to Brave's premium service alone
auth-status-brave-none = no premium key is stored; run bravebot auth login brave
auth-status-brave-nowhere = this machine has nowhere to keep a key, so none is stored
auth-status-import = bravebot auth login import writes settings and keeps no sign-in of its own, so there is nothing to ask about: name brave, bedrock, gateway, chatgpt, xai or google
# Said of a gateway when no key is stored for any service and no provider block names a gateway.
auth-status-gateway-none = no gateway key is stored; run bravebot auth login gateway
# The file the block's `options.keyFile` names gives no key. A stored key is read before the file, so
# storing one makes the gateway usable. The path is not said.
auth-status-gateway-key-file-unusable =
    the file options.keyFile names { $reason }; fix it, or run bravebot auth login gateway { $id }, since a stored key is read before the file
# The id is a service bravebot knows, or google-vertex, that no provider block names, so no session sends
# a key to it; or a google-vertex express block that has no key stored for it.
auth-status-gateway-none-stored = no key is stored for { $id }; run bravebot auth login gateway { $id }
auth-status-gateway-unrecorded =
    a key is stored for { $id } and no provider block names it, so no session sends it; run bravebot auth login gateway { $id } to record the block
# The instant is the one the access token expires, written as 2026-10-22T21:05:27Z. The token is
# replaced when it is next used, so a past instant is still signed in.
auth-status-chatgpt-expires = the access token expires { $expires }
auth-status-chatgpt-none = no ChatGPT sign-in is stored; run bravebot auth login chatgpt
auth-status-chatgpt-nowhere = this machine has nowhere to keep a sign-in, so none is stored
# The instant is the one the access token expires, as for ChatGPT. The token is replaced when it is
# next used, so a past instant is still signed in.
auth-status-xai-expires = the access token expires { $expires } and is sent to api.x.ai alone, and the refresh token is sent to auth.x.ai alone
auth-status-xai-none = no xAI sign-in is stored; run bravebot auth login xai
auth-status-xai-nowhere = this machine has nowhere to keep a sign-in, so none is stored
auth-status-bedrock-good = the AWS session gives credentials to sign a request with
auth-status-bedrock-api-key = a Bedrock API key is set and is sent in place of a signature, so no AWS session is needed
# The next four are fixed sentences because a line of `auth status` carries no text the AWS CLI
# chose: its error text names accounts and roles, and its profile list can embed an account id.
auth-status-bedrock-lapsed = the AWS session has lapsed: run `bravebot auth login bedrock`
auth-status-bedrock-no-profile = the AWS CLI has no profile by this name: name one it has in settings
auth-status-bedrock-no-cli = the AWS CLI is not installed, and Bedrock credentials come from it
auth-status-bedrock-undecodable = the AWS CLI answered with something that is not a credential
# Said of the Google Cloud CLI's sign-in. Fixed sentences: the CLI's own text can name an account or a
# path, so none of it is copied.
auth-status-google-good = the Google Cloud CLI gives an access token, which a session sends to the Vertex AI host of the project google-vertex names and to no other host
auth-status-google-no-project = no google-vertex block names a project for the Google Cloud CLI to sign in to; run bravebot auth login google
auth-status-google-lapsed = the Google Cloud CLI gives no access token; run bravebot auth login google
auth-status-google-no-cli = the Google Cloud CLI (gcloud) is not installed, and the access token for the project comes from it
auth-status-google-timed-out = the Google Cloud CLI did not answer in time


## Signing in with a ChatGPT account

chatgpt-not-while-incognito = signing in stores a token on disk, which an incognito session will not do
chatgpt-needs-a-terminal =
    signing in to ChatGPT shows an address to open and waits for the browser, so bravebot auth login chatgpt needs a terminal on standard error
chatgpt-held-needs-a-terminal =
    a ChatGPT sign-in is already stored and replacing it needs an answer, so bravebot auth login chatgpt needs a terminal on standard input
chatgpt-name-is-a-gateway =
    a provider block named chatgpt is a gateway, and one name cannot select two services: rename the block, then run bravebot auth login chatgpt again
chatgpt-held = A ChatGPT sign-in is already stored.
# Beside the way in the list of ways, where the file a sign-in is kept in cannot be read.
chatgpt-held-unusable = a stored sign-in cannot be read
chatgpt-replace = Replace it?
chatgpt-open-this = Open this address in a browser to sign in to ChatGPT:
chatgpt-waiting = Waiting for the browser on 127.0.0.1, port { $port }. A browser on another machine reaches it only through a forwarded port.
chatgpt-stored = signed in to ChatGPT; the access token expires { $expires }. The sign-in is stored in { $path }
# What the sign-in command ends with where the account lists models and a start would ask which one to
# use (account-start-question): running bravebot is the way to choose. The commands name a model together
# with the prompt or the task that starts something.
chatgpt-use-by-asking = Run bravebot to be asked which of the account's models to use, or name one, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`. Once a session is open, /model lists them.
# The same where a start would not ask about the account, because a service of the person's own is
# configured, whose models a start asks about instead, or a model is already in force: nothing is said of
# being asked.
chatgpt-use-by-naming = Name one of the account's models, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`. Once a session is open, /model lists them.
# What a refusal says. A refusal is also what a one-shot run, a start that names a model and `doctor` end
# in, and none of those asks, so the last sentence says which start does: one on its own. Both commands
# name a model together with the prompt or the task that starts something, since
# `bravebot --model chatgpt/<model>` alone starts nothing. /model is reached once a session is open.
chatgpt-use-by-name = Name one of the account's models, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`. Once a session is open, /model lists them. Started on its own, in a terminal outside an incognito session, bravebot asks which one to use when the account lists its models.
# The same for an xAI sign-in, and for both signed in, where each command names a model of one account.
xai-use-by-name = Name one of the account's models, as in `bravebot -i "<prompt>" --model xai/<model>` or `bravebot "<task>" --model xai/<model>`. Once a session is open, /model lists them. Started on its own, in a terminal outside an incognito session, bravebot asks which one to use when the account lists its models.
accounts-use-by-name = Name one of the accounts' models, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model xai/<model>`. Once a session is open, /model lists them. Started on its own, in a terminal outside an incognito session, bravebot asks which one to use when an account lists its models.
# What the command says after the sign-in is stored when the account's listing answered with no model,
# could not be had, or was refused in a code that names the account. The sign-in is stored in each. Of the
# two for a listing that could not be had, the second is for an account whose picker offers the built-in
# list in its place.
chatgpt-reaches-no-model = This ChatGPT account reaches no model through bravebot, so /model offers none. The sign-in stays stored.
chatgpt-listing-unreadable = The account's models could not be listed. Name one, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`
chatgpt-listing-compiled = The account's models could not be listed, and once a session is open /model offers a built-in list that may name a model the account cannot reach. Name one, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`
chatgpt-listing-refused = The account's models could not be listed: { $refusal }
chatgpt-forgotten =
    forgot the stored ChatGPT sign-in. It stays valid at OpenAI until it is ended there: sign out of ChatGPT, or remove bravebot's access in the account's settings
chatgpt-nothing-to-forget = no ChatGPT sign-in is stored
# Why the sign-in stopped. Each is chosen from the step that failed and, for a failed request, the
# class of its status. None repeats anything the browser, OpenAI or a settings file said.
chatgpt-failed-listener =
    could not listen for the browser on the loopback address, so no browser was opened and nothing was changed
chatgpt-failed-timed-out =
    the browser did not return to bravebot in time, so the sign-in stopped and nothing was stored; a browser on another machine reaches this machine's loopback port only if the port named above is forwarded to it
chatgpt-failed-cancelled = the sign-in was cancelled, so nothing was stored
chatgpt-failed-no-code =
    the browser returned no authorization code, so the sign-in stopped and nothing was stored; run bravebot auth login chatgpt to try again
chatgpt-failed-no-client =
    the browser returned no usable client for bravebot, so the sign-in stopped and nothing was stored; run bravebot auth login chatgpt to try again
chatgpt-failed-client-changed =
    the browser returned a different client from the one stored, so the sign-in stopped and nothing was changed; run bravebot auth logout chatgpt and sign in again
chatgpt-failed-no-use-scope =
    the sign-in did not allow bravebot to use the subscription's tokens, so nothing was stored; run bravebot auth login chatgpt and allow it, or use an API key with the openai gateway
chatgpt-failed-id-token =
    the ID token the authorization server returned did not verify, so the sign-in stopped and nothing was stored; run bravebot auth login chatgpt to try again
chatgpt-failed-clock =
    the clock of this computer is set before 1970, so the sign-in cannot tell when the ID token expires and nothing was stored; set the clock, then run bravebot auth login chatgpt to try again
chatgpt-failed-key-set = the keys that verify the sign-in could not be fetched: { $reason }; nothing was stored
chatgpt-failed-exchange = the sign-in could not be completed: { $reason }; nothing was stored
chatgpt-class-refused = the authorization server refused the request
chatgpt-class-rate-limited = the authorization server is limiting requests; try again later
chatgpt-class-unavailable = the authorization server is unavailable; try again later
chatgpt-class-incomplete = the authorization server's reply was incomplete
chatgpt-class-transport = the authorization server could not be reached
# The detail is a path and what the operating system said about it.
chatgpt-account-nowhere = there is nowhere to keep a ChatGPT sign-in: { $detail }
chatgpt-account-unusable =
    the stored ChatGPT sign-in could not be read: { $detail }; run bravebot auth login chatgpt to sign in again, or bravebot auth logout chatgpt to forget it
chatgpt-account-malformed =
    the stored ChatGPT sign-in is unusable: { $defect }; run bravebot auth login chatgpt to sign in again, or bravebot auth logout chatgpt to forget it
chatgpt-account-unwritable = the ChatGPT sign-in could not be stored: { $detail }; nothing was changed
# Said once in the turn that renewed the sign-in, where the file could not take the renewal. It names no
# path and quotes nothing the file or the system said.
chatgpt-renewal-unwritten = the ChatGPT sign-in was renewed and could not be saved, so it lasts only until bravebot exits; check that the folder it is kept in has room and can be written to, and if the next start says the sign-in ended, run bravebot auth login chatgpt
chatgpt-defect-empty = the file holds nothing, which an interrupted write leaves behind
chatgpt-defect-not-json = the file is not valid JSON
chatgpt-defect-other-version = it was written by another version, and this build reads version 1
chatgpt-defect-missing-field = a field is missing or empty
chatgpt-defect-no-expiry = it has no expiry
# The two pages the browser is shown: after it returns to bravebot, and for any other request to the
# port. They are shown in the browser, not in the terminal.
chatgpt-page-done = You can close this tab and return to bravebot, which says whether the sign-in worked.
chatgpt-page-not-found = Not found.

## Signing in to Brave's premium service

# `bravebot auth login brave` asks for one key and keeps it in a file of its own. The key is never
# said back, and the premium host it goes to is compiled in.
brave-not-while-incognito = a premium key is kept on disk, which an incognito session will not do
brave-needs-a-terminal = bravebot auth login brave asks for the key without showing it, so it needs a terminal to ask on
brave-no-home = there is nowhere to keep a key: neither BRAVEBOT_HOME nor the profile directory names one
brave-key-unreadable = the premium key file { $path } cannot be read, so it is left as it is; delete it to store a key again
brave-key-held = a premium key is stored already
brave-replace = Replace it?
brave-key-question = Brave premium key (nothing is shown as you type):
brave-nothing-stored = no key was typed, so nothing was stored
brave-not-read = the key could not be read: { $error }
brave-not-stored = the key could not be stored in { $path }: { $error }
brave-stored = stored the premium key in { $path }; premium requests will now use it
brave-forgotten = forgot the stored premium key; it still works at Brave's premium service until it is revoked there
brave-nothing-to-forget = no premium key is stored
brave-not-forgotten = the stored premium key in { $path } could not be removed: { $error }
doctor-brave-key = premium key

## Signing in to xAI with a SuperGrok subscription

xai-not-while-incognito = signing in stores a token on disk, which an incognito session will not do
xai-needs-a-terminal =
    signing in to xAI shows an address and a code and waits for them to be used, so bravebot auth login xai needs a terminal on standard error
# The status of the xAI way in the list of ways, where a sign-in is stored and cannot be read.
xai-name-is-a-gateway =
    a provider block named xai is a gateway, and one name cannot select two services: rename the block, then run bravebot auth login xai again
xai-held-unusable = a stored sign-in cannot be read
# Said on the Google line of the list where google-account.json cannot be read, which a turn does not fall back
# from to the Google Cloud CLI.
google-held-unusable = a stored sign-in cannot be read
# Said in four lines as the code arrives: this, the address, the code and the wait. The address and the
# code are the ones xAI's reply gave, shown only where they are printable and the address is https.
xai-open-this = Open this address on any device to sign in to xAI:
xai-enter-code = The code to enter, if the page asks for one: { $code }
xai-waiting =
    { $minutes ->
        [one] Waiting for the code to be used. It stops working in about 1 minute.
       *[other] Waiting for the code to be used. It stops working in about { $minutes } minutes.
    }
xai-stored = signed in to xAI; the access token expires { $expires }. The sign-in is stored in { $path }
xai-forgotten =
    forgot the stored xAI sign-in. This removes the copy kept here and ends nothing at xAI
xai-nothing-to-forget = no xAI sign-in is stored
# What stops a sign-in. None holds text taken from xAI's reply, and none says more of a failed request
# than the class of its status.
xai-failed-access-denied =
    xAI denied access, so nothing was stored; run bravebot auth login xai to try again
xai-failed-authorization-denied =
    xAI denied the authorization, so nothing was stored; run bravebot auth login xai to try again
xai-failed-expired =
    the code stopped working before it was used, so nothing was stored; run bravebot auth login xai to try again
xai-failed-timed-out =
    the code was not used within the time bravebot waits for one, so the sign-in stopped and nothing was stored; run bravebot auth login xai to try again
xai-failed-cancelled = the sign-in was cancelled, so nothing was stored
xai-failed-code = xAI did not give a code to sign in with: { $reason }; nothing was stored
xai-failed-exchange = the sign-in could not be completed: { $reason }; nothing was stored
xai-failed-clock =
    the clock of this computer is set before 1970, so the sign-in cannot tell when the code stops working and nothing was stored; set the clock, then run bravebot auth login xai to try again
xai-class-refused = xAI refused the request
xai-class-rate-limited = xAI is limiting requests; try again later
xai-class-unavailable = xAI is unavailable; try again later
xai-class-incomplete = xAI's reply could not be read
xai-class-transport = xAI could not be reached
# The detail is a path and what the operating system said.
xai-account-nowhere = there is nowhere to keep an xAI sign-in: { $detail }
xai-account-unusable =
    the stored xAI sign-in could not be read: { $detail }; run bravebot auth login xai to sign in again, or bravebot auth logout xai to forget it
xai-account-malformed =
    the stored xAI sign-in is unusable: { $defect }; run bravebot auth login xai to sign in again, or bravebot auth logout xai to forget it
xai-account-unwritable = the xAI sign-in could not be stored: { $detail }; nothing was changed
xai-defect-empty = the file holds nothing, which an interrupted write leaves behind
xai-defect-not-json = the file is not valid JSON
xai-defect-other-version = it was written by another version, and this build reads version 1
xai-defect-missing-field = a field is missing or empty
xai-defect-no-expiry = it has no expiry
# Why no access token could be had, in the words a turn will say it in. Signing in again is named
# where it is the remedy, and not for a renewal that may pass.
xai-not-signed-in = not signed in to xAI. Run `bravebot auth login xai` to sign in
xai-ended = the xAI sign-in has ended. Run `bravebot auth login xai` to sign in again
xai-renewal-failed = the xAI sign-in could not be renewed: { $reason }
# Said once, in the turn that renewed the sign-in, where the file could not take the renewal. xAI replaced
# the refresh token at a refresh once with one account, so the file may still hold one xAI no longer accepts.
xai-renewal-unwritten = the xAI sign-in was renewed and could not be saved, so it lasts only until bravebot exits; check that the folder it is kept in has room and can be written to, and if the next start says the sign-in ended, run bravebot auth login xai
xai-unusable = the stored xAI sign-in could not be read. Run `bravebot auth status xai` to see why
# Said when a turn's request was refused for its access token and refused again for the new one.
xai-token-refused = xAI refused the xAI sign-in's access token, and a new one as well. Run `bravebot auth login xai` to sign in again
# Said where the serving host refused a request with a 403 after the access token was replaced. A first 403 is
# how it refused a token it could not validate, so a new token is asked for first. No refusal for a plan was
# observed. It names no command, since signing in again does not change a refusal that a new token did not,
# says what to check, and quotes nothing the host wrote.
xai-not-permitted = xAI refused the request for this account, and signing in again will not change that. Check the plan at xAI, or choose another model


## Declaring an MCP server, and approving one

# Printed under a refusal that named no command, or one this does not have.
mcp-forms-heading = bravebot mcp takes one of:
mcp-forms-result-shapes = bravebot mcp add cannot declare result_shapes. To read a tool's results by a shape (numbers within a range, words from a list, ids), write "result_shapes" for that server in mcp.json yourself, then approve the server again.
mcp-needs-a-command = bravebot mcp needs a command
mcp-unknown-command = bravebot mcp has no command { $command }
mcp-needs-an-alias = { $command } needs the alias of a server
mcp-unexpected-argument = { $command } does not take { $argument }
mcp-add-stray-argument =
    word { $position } after add is not a flag, and is not repeated since it may be a value: -e
    takes the words up to the next flag, --dir, --http and -s one each, and -- takes the rest
mcp-scope-needs-a-value = -s needs a scope: local, project or user
mcp-not-a-scope = { $scope } is not a scope: -s takes local, project or user
mcp-not-a-scope-unshown =
    the word after -s is not a scope, and is not repeated since it may be a value: -s takes local,
    project or user
mcp-two-scopes = -s is given twice, and a request is written to one file
mcp-not-an-alias =
    { $alias } cannot name a server: an alias is letters, digits, - and _, starts with a letter or
    a digit, and is at most 64 characters
mcp-not-an-alias-unshown =
    word { $position } after add cannot name a server, and is not repeated since it may be a value:
    an alias is letters, digits, - and _, starts with a letter or a digit, and is at most 64
    characters
mcp-needs-a-transport = add needs -- <program> [args...] or --http <url>
mcp-two-transports = add takes a program after -- or --http, not both
mcp-stdio-needs-a-program =
    a program and its arguments come after a bare --, as in -- npx -y weather-mcp
mcp-http-needs-a-url = --http needs a url
mcp-bearer-env-needs-a-name = --bearer-env needs the name of an environment variable
mcp-header-env-needs-a-pair = --header-env needs <HEADER>=<ENVIRONMENT_VARIABLE>
mcp-env-needs-a-name = -e needs NAME=value, or the name of a variable read from your environment
mcp-env-after-the-alias =
    -e and --env come after the alias, as in add weather -e KEY=value -- weather-mcp
mcp-env-word-refused =
    word { $position } after add is not NAME=value, and is not repeated since it may be a value: a
    name alone is read from your environment only as the one word its -e takes
mcp-dir-needs-a-path = --dir needs a directory
mcp-tools-needs-a-list = --tools needs a tool name or a comma-separated list of tool names
mcp-exclude-tools-needs-a-list = --exclude-tools needs a tool name or a comma-separated list of tool names
mcp-allowed-hosts-needs-a-list = --allowed-hosts needs a host name or a comma-separated list of host names
mcp-openshell-needs-an-image = --openshell needs the image the server runs in, such as python:3.13-slim or node:22-slim
# Said before mcp add asks an image's registry for the digest a tag names now.
mcp-image-pinning = pinning { $image } to the image its registry gives that name now
mcp-image-pinned = pinned to { $image }
mcp-image-unpinned = { $image } could not be pinned: { $reason }. Give the image with its digest, as name@sha256:<digest>, to add it
mcp-image-not-a-reference = it is not an image reference
mcp-image-refused = its registry answered { $status }, which is so of a private image or one that does not exist
mcp-choice-needs-a-pair = --choice needs a tool and an argument, written <TOOL>:<ARGUMENT>
mcp-apply-needs-a-kind = --apply needs a tool, an argument and a kind, written <TOOL>:<ARGUMENT>=<entry|entries|new|row>, several kinds joined by commas
mcp-plan-covers-needs-a-tool = --plan-covers needs the tool whose calls may run on a plan's approval
mcp-event-sender-needs-a-name = --event-sender needs the name of a sender whose events the server may hand over
mcp-dir-not-a-directory = { $path } is not a directory
mcp-dir-not-a-directory-unshown =
    the word after --dir is not a directory, and is not repeated since it may be a value
mcp-dir-not-text = { $path } cannot be written into mcp.json, which holds text
# A server may write its directory, and git runs the commands a repository's configuration names.
mcp-dir-in-a-repository =
    { $path } is in the git repository at { $repository }, and a server may write its directory,
    where git finds commands to run: give it a directory outside any repository
# The directory a server was declared in is judged where it leads, and is the place it is started in.
servers-directory-not-found = { $path } is not a directory that exists now
servers-directory-linked =
    { $path } leads to { $resolved }, and a server is given the place itself: declare { $resolved } instead
servers-directory-credentials =
    { $path } is in { $location }, where credentials are kept, and a server may write its directory: give it a directory elsewhere
servers-directory-moved =
    { $path } is not the directory it was when it was checked: a link may have been put in its place
mcp-not-added = { $alias } was not declared: { $problem }
mcp-not-declared = no MCP server is declared as { $alias }
# What is wrong with a declaration, from a flag or from mcp.json. None of these repeats a value: the
# ones that name something name the variable, never what it was set to.
mcp-problem-alias = the alias is not one: letters, digits, - and _, starting with a letter or a digit
mcp-problem-not-an-object = the entry is not an object
mcp-problem-transport = transport is missing, or is neither stdio nor http
mcp-problem-key = { $key } is not a key a declaration has
mcp-problem-program = argv is missing or empty, or holds something that is not a string
mcp-problem-name = a variable is not a name: a letter or _, then letters, digits and _
mcp-problem-env = env is not an object of names and their values
mcp-problem-value = the value env gives { $name } is not text a variable can hold
mcp-problem-twice =
    { $name } is given twice: a variable has one value, stored or read from your environment
mcp-problem-reads = reads is not a list of absolute local paths
mcp-problem-directory = the directory is not an absolute local path
mcp-problem-url = the url is not http or https with a host and, where it writes a port, a number up to 65535
mcp-problem-credentials =
    the url carries a user or a password, which would keep a credential in plain text
mcp-problem-header = { $name } is not a valid HTTP header token
mcp-problem-remote = a remote server takes no { $key }
mcp-problem-timeout = { $key } is not a whole number of seconds from 1 to { $most }
mcp-problem-tool = { $name } is not a tool name
mcp-problem-tools = { $key } is not a list of tool names
mcp-problem-hosts = { $entry } is not a host name or a *. domain
mcp-problem-hosts-list = allowed_hosts is not a list of host names
mcp-problem-ask-every-call = ask_every_call is not true or false
mcp-problem-send-delegate-number = send_delegate_number is not true or false
mcp-problem-trusted = trusted is not true or false
mcp-problem-result-shape = result_shapes is not a map of tool names to fields that are each an integer with a range, a number with a range and places, a boolean, one of a list of words, an id with a length, or a short list of those, so the server is not used
mcp-problem-release-both = result_shapes and trusted are both set, so the server is not used
mcp-problem-person-only = { $key } may be set only in your own mcp.json, so a plugin's server that sets it is not used
mcp-problem-choice =
    choice_arguments is not an object of tool names, each with a list of argument names
mcp-problem-choice-without-asking = choice_arguments needs ask_every_call to be true
mcp-problem-backend = backend is not openshell
mcp-problem-backend-image = image must be one container image reference, given with backend openshell
mcp-problem-apply =
    apply_arguments must be an object of tool names, each with an object of argument names and one or more of entry, entries, new or row joined by commas
mcp-problem-apply-while-asking = apply_arguments needs ask_every_call to be false
mcp-problem-plan-covers = covered_tools must list tools that have apply_arguments
mcp-problem-event-senders = event_senders must list at most 32 sender names, each non-empty, at most 128 bytes and with no control character and no character that draws as nothing or reorders text
mcp-problem-scope = oauth_scopes must list scopes, each one word with no space
mcp-sign-in-needed = { $alias } needs you to sign in: run bravebot mcp auth { $alias } in a terminal. Nothing was sent to it.
mcp-oauth-scope-needs-a-scope = --oauth-scope needs the scopes to ask the server for, each one word
mcp-scopes = signs in with OAuth for: { $scopes }
mcp-auth-not-remote = { $alias } is not a remote server, so there is nothing to sign in to
mcp-auth-not-oauth = { $alias } is not declared to sign in with OAuth: declare it with --oauth-scope
mcp-auth-nobody-to-ask =
    nobody can be asked about signing in to { $alias }: run bravebot mcp auth { $alias } in a terminal
mcp-auth-asking-server = Asking { $alias } at { $url } where it signs in.
mcp-auth-server-names =
    { $alias } says its authorization server is { $issuer }. That is the server's own word, not
    yours. Ask it for the endpoints it signs in at?
mcp-auth-server-names-several =
    { $alias } names these authorization servers, which is its own word and not yours:
mcp-auth-which = Which one (a number), or nothing to stop:
mcp-auth-endpoints =
    It signs in at { $authorize } and exchanges the code and renews at { $token }. Nothing is sent
    to either until you say yes.
mcp-auth-scopes = It would be asked for: { $scopes }. Open your browser and sign in there?
mcp-auth-declined = { $alias } was not signed in to, and nothing was sent to it
mcp-auth-client-question = OAuth client id of your own, registered with that authorization server:
mcp-auth-secret-question = Client secret, or nothing if the client has none (not shown as you type):
mcp-auth-no-client = a client id is needed to sign in, and none was given
mcp-auth-open-this = Open this address in a browser to sign in:
mcp-auth-signed-in = signed in to { $alias }; the access token expires { $expires }. The sign-in is stored in { $path }
mcp-auth-failed-denied = the request for where { $alias } signs in was refused by this session's rules
mcp-auth-failed-status = { $alias } or its authorization server answered with an error where it signs in
mcp-auth-failed-transport = { $alias } or its authorization server could not be reached
mcp-auth-failed-unusable =
    { $alias } or its authorization server did not say where it signs in in a form that can be used
mcp-auth-failed-endpoint = an address it named cannot be used to sign in; nothing was sent
mcp-auth-failed-store = the sign-in could not be stored: { $detail }
# Said by `bravebot mcp auth` for the three ways the token endpoint's reply or this computer can leave a
# sign-in unstored. Each names the command that tries again, and none quotes a reply.
mcp-auth-failed-no-code =
    the browser returned no authorization code, so the sign-in stopped and nothing was stored; run bravebot mcp auth { $alias } to try again
mcp-auth-failed-no-refresh-token =
    the authorization server returned no refresh token, so the sign-in could not be renewed and nothing was stored; run bravebot mcp auth { $alias } to try again
mcp-auth-failed-clock =
    the clock of this computer is set before 1970, so the sign-in cannot tell when the access token expires and nothing was stored; set the clock, then run bravebot mcp auth { $alias } to try again
mcp-unreadable = { $path } cannot be read: { $reason }
mcp-unreadable-too-large = it is larger than a declarations file has any reason to be
mcp-unreadable-not-read = it could not be read as text
mcp-unreadable-not-json = it is not JSON
mcp-unreadable-not-an-object = it is not a JSON object
mcp-unreadable-servers = servers is not an object
mcp-unreadable-key = { $key } is not a key it has: it holds servers and nothing else
mcp-not-while-incognito =
    bravebot mcp { $command } writes to disk, which an incognito session will not do
mcp-no-state-directory =
    there is no state directory, so no MCP server is declared: none of { $variables } names a
    profile directory
mcp-not-written = { $path } could not be written ({ $error })
mcp-declared = declared { $alias } in { $path }
mcp-variables = variables: { $names }
# HTTP headers sent from environment variables, shown as "Header: $VAR"
mcp-headers = headers: { $headers }
# A variable given its value at add, which is kept in mcp.json and is never shown.
mcp-variable-stored = { $name } (stored)
# A file a stored value or an argument names, which the server is let read.
mcp-may-read = may read: { $path }
mcp-allowed-hosts = may reach only: { $hosts }
mcp-allowed-hosts-none = may reach no host
# A server declared to run in an NVIDIA OpenShell sandbox, with the image it is made from.
mcp-openshell = runs in an OpenShell sandbox made from { $image }, in manifest runs only
# A server declared to run in OpenShell names a variable, which is not passed into a sandbox yet.
servers-openshell-no-variables = a server that runs in OpenShell is passed no variables yet; remove variables and env from its declaration
# A server declared to run in OpenShell names a file to read or a directory, which mean nothing inside its image.
servers-openshell-no-files = a server that runs in OpenShell reads only its image; remove reads and directory from its declaration
# A server declared to run in OpenShell whose image names no digest, so its approval would cover whatever the name points at later.
servers-openshell-unpinned = { $image } is not pinned to a digest, so an approval of it would cover whatever it names later; add the server again with bravebot mcp add, which pins it, or write the image as name@sha256:<digest>
# A server declared to run in OpenShell that lists senders whose events it may hand over. No event reaches a session from a server in a sandbox, so the list is refused and not left to do nothing.
servers-openshell-no-events = a server in an OpenShell sandbox cannot hand over events, so remove its event senders
# A server started in an OpenShell sandbox, offered to manifest runs only.
servers-openshell-started = { $alias } runs in the OpenShell sandbox { $name }, made from { $image }; its tools are offered to manifest runs only
# Sandboxes deleted at the first OpenShell start of a process, each left by a session that ended without deleting it.
servers-openshell-removed = removed the OpenShell sandboxes sessions that ended left behind: { $names }
# A server declared to run in OpenShell, on a platform OpenShell does not run on.
servers-openshell-unsupported = { $alias } is not started: OpenShell runs on macOS and Linux
mcp-directory = directory, which it may write: { $path }
# The seconds a server has for its handshake and for each call, where a declaration gives either.
mcp-timeouts = time allowed: { $startup } seconds to start, { $tool } seconds for each call
mcp-declaration-tools = tools: { $names }
mcp-declaration-exclude-tools = exclude tools: { $names }
mcp-declaration-asks-every-call = every call is asked about, and no answer to one is remembered
mcp-declaration-sends-delegate-number = each call tells the server the number of the run that makes it
# SERVERS-32. The person vouches for the server's code and for everything it relays from outside text.
mcp-declaration-trusted = results: every result of every tool is read as your own words, trusted and public. You vouch for the server's code and for every input it reads, including everything it relays from outside text
# SERVERS-33. One line for each tool that has a shape. The shape is the person's own words.
mcp-declaration-result-shape = results: a result of { $tool } that fits { $shape } is read as your own words, trusted and public, and shown as the words and digits of this declaration. Any other result of it stays a reference
# The words a result shape lists, drawn apart from the sentence above as the server's own
# content behind the server-content marker (SERVERS-33). Followed by one row for each word.
mcp-declaration-result-words = the words the declaration lists for results, drawn as the server's content:
# The arguments a declaration says a choice may fill, each as tool:argument.
mcp-declaration-choice-arguments = arguments that take a choice: { $pairs }
mcp-declaration-apply-arguments = arguments a plan's apply step may fill: { $named }
mcp-declaration-covered-tools = tools an apply step runs on a plan's approval, unasked: { $named }
mcp-declaration-event-senders = may leave events waiting for a session, from these senders only: { $senders }
mcp-digest = digest: { $digest }
# Where a declaration replaced one that was approved, which of its fields differ.
mcp-changed = changed: { $fields }
mcp-question = Use this MCP server?
mcp-already-approved = { $alias } is approved, against digest { $digest }
mcp-recorded = approved { $alias }, against digest { $digest }
mcp-left-unapproved = { $alias } is declared and not approved
mcp-nobody-asked =
    nobody could be asked about { $alias }, so it is declared and not enabled: run { $command } at
    a terminal
mcp-nobody-to-ask =
    nobody can be asked about { $alias }: run bravebot mcp approve { $alias } at a terminal
mcp-declared-not-enabled =
    { $alias } is declared and not approved, so it is not enabled: { $command } asks again
# Said by `bravebot mcp enable` and `disable`, and by `add` once the server is approved. The path
# is the settings file whose mcp.request was written.
mcp-enabled = enabled { $alias } in { $path }
mcp-already-enabled = { $alias } is already enabled in { $path }
mcp-not-enabled = { $alias } is not approved, so it was not enabled
mcp-nobody-to-enable =
    nobody can be asked about { $alias }, so it was not enabled: run { $command } at a terminal
mcp-requested-not-approved =
    { $alias } is not approved, and { $path } still requests it, so the next session that reads it
    asks about { $alias }
# The reason is the managed layer's own, naming its file.
mcp-enabled-not-started = { $alias } is requested and not started: { $reason }
mcp-disabled = disabled { $alias } in { $path }
mcp-enabled-nowhere = { $alias } is not enabled in { $paths }
mcp-settings-not-a-document =
    { $path } does not hold a settings document, so it was left as it is
mcp-settings-too-large =
    { $path } is past what bravebot reads, or would be with the change in it, so it was not written
mcp-settings-changed =
    { $path } changed after bravebot mcp { $command } read it, so it was not written: run it again
mcp-settings-not-a-list =
    mcp.request in { $path } is not a list of aliases, so it was left as it is
mcp-settings-link =
    { $path } is a link, and a checkout's link leads wherever whoever wrote the checkout pointed
    it, so it was not written
mcp-removed = removed { $alias }, and any approval that only it held
# Said after `mcp-removed` when `bravebot mcp remove` also deleted the tokens `bravebot mcp auth` stored.
mcp-removed-sign-in = removed the stored sign-ins of { $alias }; nothing was ended at the server
# The detail is a path and what the operating system said about it. The declaration was left as it was.
mcp-remove-sign-in-failed = the stored sign-in of { $alias } could not be removed, so { $alias } was left declared: { $detail }
# Said by `bravebot mcp forget`, once for each standing answer it dropped.
mcp-forgot-servers = { $path } no longer starts every server it requests without asking
mcp-forgot-tool = { $tool } is asked about again before each call in { $path }
mcp-forgot-nothing = nothing was recorded for { $path }
mcp-no-current-directory = the current directory could not be read: { $error }
mcp-none-declared = no MCP server is declared in { $path }
mcp-list-declared-in = declared in { $path }
mcp-approved = approved
mcp-unapproved = unapproved
mcp-unapproved-run-approve = unapproved: run bravebot mcp approve { $alias }
# `get` for a server an installed plugin carries. bravebot mcp approve reads mcp.json only, so it
# is not named: a yes at the question a session at a terminal puts at the server's first use is the
# only approval.
mcp-unapproved-plugin = unapproved: a session at a terminal asks before starting it
# The heading `get` puts over the policy a session would start a local server under, which the lines
# beneath it spell out with the labels /status uses.
mcp-get-policy = a session here would confine it to:
mcp-get-policy-home = home
mcp-get-policy-home-throwaway = a new directory in the temporary directory, made when it starts
mcp-refused-by-managed = not started: { $reason }
mcp-cannot-be-used = cannot be used: { $problem }
mcp-unusable = { $alias } cannot be used: { $problem }
mcp-list-unusable =
    { $count ->
        [one] one declaration in { $path } cannot be used
       *[other] { $count } declarations in { $path } cannot be used
    }
# Under the heading of `bravebot mcp list`: the directory whose session the lines under each server
# answer for.
mcp-list-here = for a session started in { $path }
# Over the second block of `bravebot mcp list` and `doctor`: the servers installed plugins carry,
# which mcp.json does not declare. Each is named <plugin>_<alias>.
mcp-list-plugins = carried by installed plugins
# A plugin that is turned off is named once and its servers are not read.
mcp-plugin-turned-off = the plugin { $plugin } is turned off, so none of its servers is started
# Said as the problem of a plugin's server whose joined alias, <plugin>_<alias>, is a valid alias
# in every way but its length.
mcp-plugin-too-long =
    the alias is too long once the plugin's name and a _ are put before the name the plugin gave
    the server
# Under each plugin server in the list: whether a session starts it unasked, asks first, or does
# not start it. Only a person's yes to that server approves a server a plugin carries, and the
# plugin's files and the settings of a checkout add no approval.
mcp-plugin-starts = a session starts it unasked
mcp-plugin-asks = a session at a terminal asks before starting it
mcp-plugin-withheld = no session starts it: { $reason }
mcp-list-plugin-unusable =
    { $count ->
        [one] one server an installed plugin carries cannot be used
       *[other] { $count } servers installed plugins carry cannot be used
    }
# Under each server in `bravebot mcp list` and `doctor`: which checkout requested it, and whether a
# session started here holds the grant to call it.
mcp-not-requested-here = not requested here, so no session here holds a grant to call it
mcp-requested-held =
    requested by { $file }: a session here starts it unasked, and holds a grant to call it
mcp-requested-asked =
    requested by { $file }: a session at a terminal here asks before starting it, and holds a
    grant to call it only after a yes
mcp-requested-withheld =
    requested by { $file }, and no session here starts it or holds a grant to call it: { $reason }
# Where the server's own line already says why.
mcp-requested-not-started =
    requested by { $file }, and no session here starts it or holds a grant to call it
mcp-requested-undeclared = requested by { $file }, and not declared: bravebot mcp add declares it
mcp-no-confinement-here = this platform has no confinement for a local MCP server yet
# The standing answers recorded for a server in this directory: answer 2 at either question.
mcp-standing-project = answered here: use every MCP server this project requests
mcp-standing-tools = answered here: call { $tools } without asking
mcp-standing-none = nothing is answered for it here


## The MCP servers a session starts with, and why one it was asked for is not among them

servers-none-reached = no requested MCP server was started ({ $aliases }): { $reason }
servers-not-declared =
    { $file } requests the MCP server { $alias }, which is not declared, so nothing was installed
    or run for it: bravebot mcp add declares one
servers-not-reached = { $alias } was not started: { $reason }
servers-refused-by-managed =
    { $alias } was not started, whatever was declared or approved: { $reason }
managed-not-allowed =
    { $path }, which this machine's administrator manages, allows only the servers its mcp.allow
    names, and not this one
managed-denied =
    { $path }, which this machine's administrator manages, denies it with the mcp.deny entry
    { $entry }
managed-host-unread =
    { $path }, which this machine's administrator manages, denies servers by host, and this url
    spells its host in a way no entry can be compared with
# The list is mcp.allow or mcp.deny, and the entry is the file's own text for it.
managed-entry-unusable =
    { $path }, which this machine's administrator manages, has an entry in its { $list } that is
    neither a host nor a command this build can match, so it matches no server: { $entry }
servers-nobody-in-a-one-shot =
    { $alias } was not started: a one-shot run asks nobody, so run bravebot mcp approve { $alias }
    at a terminal
servers-nobody-at-a-terminal =
    { $alias } was not started: there is no terminal to ask at, so run bravebot mcp approve
    { $alias } at one
servers-declined = { $alias } is not used in this session
servers-carried-by = carried by the plugin { $plugin }
servers-plugin-nobody =
    { $alias } was not started: it is a server of the plugin { $plugin }, and a run that cannot ask
    a person approves no server a plugin carries
servers-plugin-disabled = { $alias } was not started: the plugin { $plugin } is turned off
servers-plugin-changed =
    { $alias } was not started: the files of the plugin { $plugin } no longer match what was
    installed. Run /plugin update { $plugin } to use its servers again if its source holds the files
    you want, or remove the plugin and add it again
servers-plugin-shadowed =
    { $alias } is declared in mcp.json, so the server the plugin { $plugin } carries under that
    name is not used
servers-plugin-updated =
    { $alias } was stopped: the plugin { $plugin } was updated after the server was started. If the
    plugin still carries { $alias }, you have not been asked about it yet: in the terminal client,
    /mcp disable { $alias } and then /mcp reconnect { $alias } ask about it in this session, and the
    desktop asks at its next turn. If the update removed { $alias }, nothing asks about it again.
    Where there is no /mcp command, start a new session
servers-plugin-updated-before-start =
    { $alias } was not started: the plugin { $plugin } was updated or installed again after this
    server was read. You have not been asked about it as it is now. If the plugin still carries
    { $alias }, /mcp reconnect { $alias } asks. Where there is no /mcp command, start a new session
servers-plugin-stopped-updated =
    A server of the plugin { $plugin } was stopped: the plugin was updated after the server was
    started. For a server the plugin still carries, you have not been asked yet: in the terminal
    client, /mcp disable and then /mcp reconnect with the server's name ask about it in this session,
    and the desktop asks at its next turn. A server the update removed is not asked about again.
    Where there is no /mcp command, start a new session.
servers-plugin-stopped-changed =
    A server of the plugin { $plugin } was stopped: the plugin's files no longer match what was
    installed. Run /plugin update { $plugin } to use its servers again if its source holds the files
    you want, or remove the plugin and add it again.
servers-program-relative = { $program } is a relative path, which names a different program in each directory
servers-program-without-path =
    { $program } is found through PATH, which the declaration does not name: declare it with
    --env PATH, or give the program as an absolute path
servers-program-not-found = { $program } is in no directory the PATH it names lists
servers-program-network-path =
    { $path } is a network path, and a program or a PATH entry is never looked for on another machine: name a program on this one
servers-program-not-text = { $program } is not text, so it cannot be started
servers-requested-by = requested by { $file }
servers-program = runs { $path }
servers-changed = changed since it was approved
# A runner resolves a package when it starts, so what it runs is chosen then, not here.
servers-fetches = { $runner } fetches what it runs when it starts
servers-unpinned = { $package } names no exact version, so it runs whatever is published under it
servers-unread =
    { $flag } is not a flag bravebot knows, so which package { $runner } runs, and whether it names an exact version, is not known
servers-answer-once = Yes
servers-answer-project = Yes, and use all future MCP servers in this project
servers-answer-no = No, continue without this server
servers-answer = [1/2/3]
safe-mode-started =
    Safe mode: hooks, skills, definitions, MCP servers and AGENTS.md were not loaded. Sign-in, the model and permissions are as usual
servers-for-this-session-only =
    { $alias } is used in this session only: an incognito session records no answer
servers-not-kept = { $alias } is used, and its approval was not recorded: { $reason }
servers-project-not-kept = { $path } was not recorded as a project whose servers are used
servers-not-confined = { $alias } was not started, since nothing here can confine it: { $reason }
servers-no-confinement-here =
    { $alias } was not started: this platform has no confinement for a local MCP server yet
servers-no-home =
    { $alias } was not started: a directory of its own could not be made in { $path }: { $reason }
servers-paths-left-out =
    { $alias } was started without paths it was granted, since confinement here names no path that
    is not on disk: { $paths }
servers-no-handshake = { $alias } was started and did not complete its handshake: { $reason }
servers-too-slow = { $alias } did not complete its handshake within { $seconds } seconds
servers-program-passed-over =
    { $alias } ran { $program }. { $earlier } comes first on its PATH, but a name is not looked up
    where commands may write. To use it anyway, declare the server with that full path
servers-prompts-not-listed = { $alias } offers no prompt in this session: { $reason }
servers-prompts-refused = { $count ->
    [one] { $alias } listed { $count } prompt it cannot offer: a name is letters, digits, - and _, listed once, and so is the name of each argument
   *[other] { $alias } listed { $count } prompts it cannot offer: a name is letters, digits, - and _, listed once, and so is the name of each argument
    }

## A model this machine's administrator does not let it ask for

# Said where a run or a session settles on the model, rather than when a request would go out: the
# person reading it cannot write the file that refused, so the file is the only actionable thing in
# it, and a refusal at the moment of the request says nothing about where to look.
managed-model-refused = no request is made for { $model }: { $reason }
# The model in force, or a model a flag names, is written for a service bravebot knows and no
# `provider` block has that id, so Brave's endpoint is not asked for it (BACKEND-3). The model is
# from the person's own settings or command line.
model-service-unconfigured =
    no request is made for { $model }: no provider block named { $id } is configured. Add one under "provider" in ~/.bravebot/settings.json (https://github.com/brave/bravebot/blob/main/docs/getting-started.md#choosing-a-model-service), or run `bravebot doctor` to see the configuration.
managed-model-not-allowed =
    { $path }, which this machine's administrator manages, allows only the models its models.allow
    names
managed-model-denied =
    { $path }, which this machine's administrator manages, denies it with a models.deny entry
# A model that searches the web before it replies. Nothing this machine's administrator wrote
# refuses it, so no file is named. Its reply holds pages the context sent to it does not, and a reply
# is labelled from that context.
model-retrieves =
    it searches the web before it replies, so its reply cannot be labelled from what was sent to it
# The same refusal as the window words it, where a picker's pick or a request names the model. The
# window reads the reference catalog whatever language the machine is set to.
desktop-model-retrieves =
    { $model } is not requested on this machine: it searches the web before it replies, so its reply cannot be labelled from what was sent to it.
# A delegate definition naming a model the layer refuses. Refused where the definition is read, so
# nothing is started for it.
delegate-model-refused =
    { $definition } asks for { $model }, which this machine does not request: { $reason }

# Said among a delegate's own lines when a person stopped it from the delegate view: the turn goes on.
delegate-stopped-narration = you stopped this delegate, so it has to finish with what it has
# The same, where the planner that started the delegate stopped it and a person did not.
delegate-stopped-by-planner-narration = the planner stopped this delegate, so it has to finish with what it has

# Said among a delegate's own lines when it has spent the token budget its definition or the call
# set: it loses its tools and answers with what it has. The figure is a count of tokens.
delegate-budget-narration = this delegate has spent its budget of { $budget } tokens, so it has to finish with what it has

# Said among a turn's own lines when delegates that were waiting for another one to finish are
# dropped before they start: the turn has no more tool calls, a person stopped them, the run has
# reached a limit, or the turn ended with an error. The figure is how many.
delegation-entries-not-started = { $count ->
    [one] { $count } delegate that was waiting for another was not started
   *[other] { $count } delegates that were waiting for another were not started
    }

# Said among a turn's own lines when the service refused a request that held pictures or PDFs and the
# turn sends it again with the older ones left out. A fixed sentence: it names no file and no count,
# and says nothing the service wrote.
media-left-out-narration = the service would not take the request as it was, so the older pictures and PDFs were left out of it and it is being sent again

# Said among a turn's own lines when it has made the most rounds it may: it loses its tools and answers
# with what it has. The figure is a count of rounds, each a reply with its tool calls.
delegate-rounds-narration = { $rounds ->
    [one] that is { $rounds } round of tool calls without an answer, so this turn has to finish with what it has
   *[other] that is { $rounds } rounds of tool calls without an answer, so this turn has to finish with what it has
    }

# The note a person reads under a delegate that ended without handing a report back. The first
# four say how it ended: the closed name of the failure (`why`, such as `unavailable`, which is
# an identifier and stays as written), which part of the request ended where that is known, a stop
# a person asked for, and a run that left no record of how it ended.
delegate-unfinished = the delegate could not finish
delegate-unfinished-why = the delegate could not finish ({ $why })
delegate-unfinished-why-cause = the delegate could not finish ({ $why }: { $cause })
delegate-stopped = the delegate was stopped
# A delegate whose answer did not fit the shape its definition declares. The same words for every
# such answer: nothing it wrote is shown.
delegate-answer-refused = the delegate's answer did not fit the shape its definition declares, so nothing of it is shown

# Which part of a request ended, said after the failure's name in the note above.
delegate-cause-connection = the connection failed
delegate-cause-begin = the reply did not begin
delegate-cause-idle-gap = the reply went quiet

# Added to the note above where the delegate had made as many rounds as its limit allowed. `note`
# is the note above and `rounds` is the limit, a count of rounds.
delegate-unfinished-at-limit = { $rounds ->
    [one] { $note }, having spent its limit of { $rounds } round
   *[other] { $note }, having spent its limit of { $rounds } rounds
    }

# The rest of what the person reads under a delegate that has ended, whether or not it handed a
# report back. The first three say how a delegate that answered ended, from the kind of delegate
# (`kind`, such as `reader`, which is an identifier and stays as written) and the rounds it made.
delegate-answered-stopped = { $rounds ->
    [one] the person stopped a { $kind } delegate after { $rounds } round and it answered with what it had
   *[other] the person stopped a { $kind } delegate after { $rounds } rounds and it answered with what it had
    }
delegate-stopped-to-ask = delegate { $id } ({ $kind }) stopped to ask the planner a question
delegate-answered-stopped-by-planner = { $rounds ->
    [one] the planner stopped a { $kind } delegate after { $rounds } round and it answered with what it had
   *[other] the planner stopped a { $kind } delegate after { $rounds } rounds and it answered with what it had
    }
delegate-answered-at-limit = { $rounds ->
    [one] a { $kind } delegate reached its limit of { $rounds } round and answered with what it had, so it may not be finished
   *[other] a { $kind } delegate reached its limit of { $rounds } rounds and answered with what it had, so it may not be finished
    }
delegate-answered = { $rounds ->
    [one] a { $kind } delegate answered after { $rounds } round
   *[other] a { $kind } delegate answered after { $rounds } rounds
    }

# Added to the note where the delegate spent the token budget its definition or the call set. The
# first is for a delegate that answered, the second for one that did not. The figure is a count of
# tokens.
delegate-budget-answered = it spent its budget of { $budget } tokens, so it may not be finished
delegate-budget-spent = having spent its budget of { $budget } tokens

# About the check `delegateChecks` gives a definition: why none ran or was recorded, and how one
# ended on the model the delegate ran on.
delegate-check-unusable =
    delegateChecks for { $definition } cannot be used, so it did not run. An entry is a list holding a program and its arguments
delegate-check-not-for-an-answer =
    delegateChecks does not apply to { $definition }, which answers in a declared shape and runs nothing a check could follow
delegate-check-not-for-a-worker =
    delegateChecks does not apply to { $definition }, whose task another program's agent runs
delegate-check-not-recorded =
    what the check said about { $definition } could not be recorded
delegate-check-passed = its check passed on { $model }
delegate-check-failed = its check failed on { $model }
delegate-check-no-result = its check gave no result on { $model }

# Added to the note where the delegate had a goal, one for each way the goal ended. `rounds` is how
# many times the work was sent back, a count. The judge's own words are not in any of them: they go
# to the planner alone.
delegate-goal-met = { $rounds ->
    [0] its goal was met without being sent back
    [one] its goal was met after being sent back { $rounds } time
   *[other] its goal was met after being sent back { $rounds } times
    }
delegate-goal-never = its goal can never be met
delegate-goal-gave-up = { $rounds ->
    [one] it gave up on its goal after being sent back { $rounds } time
   *[other] it gave up on its goal after being sent back { $rounds } times
    }
# The same, where the judge said the goal was not met and gave no reason.
delegate-goal-gave-up-no-reason = { $rounds ->
    [one] it gave up on its goal after being sent back { $rounds } time, as the judge gave no reason
   *[other] it gave up on its goal after being sent back { $rounds } times, as the judge gave no reason
    }
# The same, where the judge could not be reached or read, so there is no reason to give.
delegate-goal-judge-unavailable = { $rounds ->
    [one] it gave up on its goal after being sent back { $rounds } time, as the judge could not be reached or read
   *[other] it gave up on its goal after being sent back { $rounds } times, as the judge could not be reached or read
    }
# The same, where the delegate had no tools left, so no judge was asked and there is no reason.
delegate-goal-no-tools-left = it gave up on its goal as it had no tools left to do more with, so no judge was asked
delegate-goal-budget-spent = it spent its token budget before its goal was met

# What the delegate did. `commands` and `writes` are the two counts below, `place` is one of the
# two places after them, and `work` in the last is the sentence made of those, to which the number
# of writes that landed in the session's own directory is added.
delegate-work = it ran { $commands } and made { $writes } { $place }
delegate-work-commands = { $count ->
    [one] { $count } command
   *[other] { $count } commands
    }
delegate-work-writes = { $count ->
    [one] { $count } write
   *[other] { $count } writes
    }
delegate-work-in-checkout = in its own checkout
delegate-work-in-project = in the project
delegate-work-and-session = { $work } and { $session } in the session directory
delegate-scratch-removed = its scratch directory was removed

# What the note says of the checkout a delegate worked in once it ended. The size is a number of
# kilobytes, megabytes or gigabytes, and is a lower bound in the partial one.
delegate-checkout-removed-mark = its checkout was removed
delegate-checkout-kept-mark = its checkout { $id } was kept
delegate-checkout-kept-size-mark = its checkout { $id } was kept, taking { $size } on disk
delegate-checkout-kept-size-partial-mark =
    its checkout { $id } was kept, taking at least { $size } on disk
delegate-checkout-stuck-mark = its checkout could not be removed

# How the parts of the note are joined: a clause after the note, and a part after what the note
# already says. Each language writes its own punctuation and spacing.
delegate-note-comma = { $note }, { $clause }
delegate-note-semicolon = { $note }; { $clause }

## The tools an MCP server offers, read by the person before any of them is offered to the model

mcp-tools-title = offer these tools to the model?
mcp-tools-offered =
    { $count ->
        [one] { $alias } offers one tool
       *[other] { $alias } offers { $count } tools
    }
mcp-tools-none = { $alias } lists no tool it can offer
mcp-tools-explained =
    The model will read each tool's name, its arguments and what the server says about it, as
    shown here. Every call is still put to you, or shown on a plan you approve. Say no if a
    description gives instructions.
mcp-tools-not-listed =
    { $count ->
        [one] one more tool is not listed: its name or its arguments cannot be offered
       *[other] { $count } more tools are not listed: their names or their arguments cannot be offered
    }
mcp-tools-withheld =
    { $count ->
        [one] one tool was withheld by the server's allow or deny list
       *[other] { $count } tools were withheld by the server's allow or deny list
    }
# Under a tool its server marks read-only. The server's word, not something bravebot checked.
mcp-tools-read-only = read-only, as the server says
# How one argument's kind reads in a list, as in `city_name (string, required)`. The kinds are
# the server's JSON Schema words and stay as it wrote them.
mcp-tools-argument-list-of = { $kind } of { $items }
mcp-tools-argument-required = required
mcp-tools-yes = Yes, offer them
mcp-tools-no = No, continue without them
mcp-tools-declined = { $alias } offers no tool in this session: its list was not approved
mcp-tools-refused = { $alias } offers no tool in this session: { $reason }
mcp-tools-changed = { $alias } changed its tools: it offers none until the list it gives now is approved
mcp-tools-reread-failed = { $alias } offers no tool in this session: its changed list could not be read ({ $reason })
mcp-tools-choice-shadowed = { $alias } lists { $tool } with an argument { $argument }_ref of its own, so { $argument } is not offered as a choice of a processor
# Events a server handed over (SERVERS-29). The alias is the one the person gave the server and the
# count is a number. Nothing an event holds, no sender and no word of its text, is in either, and an
# event never starts a turn.
mcp-events-waiting =
    { $count ->
        [one] { $alias } left an event waiting
       *[other] { $alias } left { $count } events waiting
    }
mcp-events-dropped =
    { $count ->
        [one] { $alias } sent an event that was dropped: its sender is not on the list, or it was too large or arrived with the queue full
       *[other] { $alias } sent { $count } events that were dropped: a sender is not on the list, or one was too large or arrived with the queue full
    }
# A person or a rule they wrote asked for a held event to be read by a processor with one of the fixed
# questions (SERVERS-29). The alias is the one the person gave the server and the question is one of
# the driver's closed set. Nothing an event holds is in any of these, and the planner is told the same
# sentence whatever the processor answered.
mcp-event-read-told = A processor read the oldest event { $alias } left, for the question { $question }. Its answer is not shown to you.
mcp-event-nothing-waiting = { $alias } has no event waiting that this run may read
# The command a person types to ask about events a server left (SERVERS-29).
command-event = List the servers that left events waiting, or have one read
event-command-takes =
    /event lists the servers that left events waiting, and /event <server> <question> has the oldest
    event of that server read in your next message, for one of the questions
event-command-nothing-waiting = No MCP server has left an event waiting
event-command-asked = The oldest event { $alias } left will be read for the question { $question } in your next message
# The person typed a word that is not the name of a question about an event.
mcp-event-unknown-question = { $question } is not a question about an event; the questions are { $questions }

## One call to a tool of an MCP server

mcp-call-title = call this tool?
mcp-call-kind = (MCP)
mcp-call-no-arguments = no arguments
mcp-call-question = Proceed?
mcp-call-yes = Yes
mcp-call-stand = Yes, and stop asking for { $tool } in this project
mcp-call-cannot-stand = not offered: nothing answered in this session can be recorded
mcp-call-cannot-stand-asked-every-time = not offered: every call to this server is asked about
mcp-call-asked-every-time = Every call to this server is asked about, and no answer to one is remembered.
# Under the arguments of a call. The calls that follow are the later calls of the same round to the
# same tool, and the answer to this question is the answer to each of them.
mcp-call-also = { $count ->
    [one] Your answer also covers this later call to the same tool in this round:
   *[other] Your answer also covers these { $count } later calls to the same tool in this round:
     }
mcp-call-cannot-stand-private-arguments = not offered: this call is asked because something read earlier was private, and no stored answer covers it
mcp-call-asked-for-private-arguments = This call is asked because something read earlier was private, and no stored answer covers it.
mcp-call-cannot-stand-asked-by-a-class = not offered: a capability class this run is held to asks about every call to this tool
mcp-call-asked-by-a-class = A capability class this run is held to asks about every call to this tool, and no stored answer covers it.
mcp-call-cannot-be-asked-here = { $tool } was not called: every call to its server is asked about, and this client cannot ask. Run it from the terminal, which can.
# What a server that asks the person for input while a call waits is told, and what the person is told
# of it. The alias is the one the person gave the server. Nothing of what the server asked is in any of
# these sentences.
mcp-elicit-unasked = { $alias } asked for input and was told nobody could be asked: { $reason }
mcp-elicit-timed-out = { $alias } asked for input and was told no answer came in time. The call went on.
mcp-elicit-why-bypass = every check is being bypassed, and no mode answers a request for information
mcp-elicit-why-headless = this run has no terminal to put it to, or this client cannot draw it yet
mcp-elicit-why-delegate = a delegate is not asked, since its task came from the planner
mcp-elicit-why-plan = a plan run has no moment to put it at
mcp-elicit-why-no-grant = this run may no longer call the server
mcp-elicit-why-not-a-form = it was not a form this client can put
mcp-elicit-why-spent = the call has spent the whole of the time it may wait for a question
# The form a server's request for input is drawn as, one question for each field of it.
mcp-elicit-required = (required)
mcp-elicit-default = Default: { $value }
mcp-elicit-yes = Yes
mcp-elicit-no = No
mcp-elicit-send-header = { $alias } asked for input
mcp-elicit-title-numbered = { $alias } asked for input ({ $at } of { $total })
mcp-elicit-pick-a-number = Type the number of one of the choices.
mcp-elicit-send = Send these answers to { $alias }? Skipping this question, or closing the form, sends nothing.
mcp-elicit-send-row = Send them
mcp-elicit-decline-row = Decline: tell the server no
mcp-call-allow-and-remember-explained = Allow and remember records { $tool } in this project: every later call to it, with any arguments, is allowed without asking again.
# The value of an argument of a call that a processor's choice will fill, as the question draws it.
mcp-call-choice-drawn = { $number } (chosen by a processor from { $reference }; the number alone does not say what it stands for)
mcp-call-no = No
# After the name of a text argument that is drawn one numbered row to a line, because it holds a line
# feed or a character that cannot be seen.
mcp-call-text-lines = { $count ->
    [one] 1 line
   *[other] { $count } lines
    }
# Said above the lines of such a text where some of its characters draw as nothing or move the cursor.
mcp-call-text-written-out = { $count ->
    [one] 1 character you cannot see is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for.
   *[other] { $count } characters you cannot see are written out below as ‹U+XXXX›, and a tag character also as the letter it stands for.
    }
mcp-call-expand = (e to expand)
mcp-call-collapse = (e to collapse)
mcp-call-not-recorded =
    { $tool } was called, and your answer to stop asking could not be recorded, so the next call
    asks again: { $error }
mcp-call-path-not-one-line = the project's path cannot be written on one line
# Why a record of answers under the state directory was left as it is rather than written over.
mcp-record-too-large = it is larger than a record of answers has any reason to be, so it was left as it is
mcp-record-not-read = it could not be read as text, so it was left as it is

## A remote MCP server whose reply pointed somewhere it is not declared

mcp-move-title = declare this server where its reply points?
mcp-start-title = start { $alias }?
command-mcp = List MCP servers, start one again, turn one off, or remove one
mcp-command-usage = /mcp takes list, reconnect [alias], disable <alias> or remove <alias>. A * in the alias of disable or remove stands for any run of characters
mcp-command-none = No MCP server is requested here, and none is running
mcp-command-running = MCP servers running:
mcp-command-not-running = MCP servers requested here and not running:
mcp-command-not-connected = { $alias }: not connected. /mcp reconnect { $alias } tries it again
mcp-command-off = { $alias }: turned off for this session. /mcp reconnect { $alias } starts it again
mcp-command-already-running = { $alias } is already running
mcp-command-not-requested = { $alias } is not requested by this session's settings
mcp-command-nothing-to-reconnect = Every requested MCP server is running or turned off. /mcp reconnect <alias> starts one that is off.
mcp-command-reconnected = { $alias } is running. Its tools are put to you before the next turn plans.
mcp-command-disabled = { $alias } is turned off for this session. Nothing was written.
mcp-command-already-off = { $alias } is already turned off
# `/mcp list` names an installed plugin that /plugin disable turned off, once and without its servers:
# none of its files was read, so none of its servers is requested here.
mcp-command-plugin-off = The plugin { $plugin } is turned off, so none of its servers is requested. /plugin enable { $plugin } turns it on
command-plugin = Install, list, update, remove, enable or disable a plugin
plugin-command-usage = /plugin takes add <path or git url[#ref]>, list, update <name>, remove <name>, enable <name> or disable <name>
plugin-command-needs-an-argument = /plugin { $command } needs a path, a git url or a name
plugin-command-no-home = There is no state directory, so no plugin can be read or written
plugin-added = Installed { $name } from { $path }
plugin-add-refused = Nothing was installed from { $path }: { $why }
plugin-refused-no-manifest = the directory holds no plugin.toml
plugin-refused-manifest = plugin.toml was refused
plugin-refused-manifest-key = plugin.toml was refused at the key { $key }
plugin-refused-part-missing = the path given for { $key } does not exist in the plugin
plugin-refused-unreadable = the directory could not be read or copied
plugin-refused-already-installed = a plugin named { $name } is already installed
plugin-refused-same-source = { $name } is already installed from this source. /plugin update { $name } fetches it again
plugin-update-done = Updated { $name }
plugin-update-unchanged = { $name } is up to date: the source holds the files that are installed, and nothing was changed
plugin-update-unchanged-newer-commit = { $name } is unchanged: the source resolves to a newer commit that holds the same files, so nothing was changed
plugin-update-refused = Nothing was updated for { $name }: { $why }
plugin-update-declined = Nothing was updated for { $name }: the update was declined
plugin-update-nobody-to-ask = Nothing was updated for { $name }: nobody can be asked here, so nothing is updated
plugin-refused-record-unreadable = its record cannot be read, so there is no recorded source to fetch again. Remove it and add it again
plugin-refused-nothing-to-update-to = it was installed at one commit, which cannot move, so there is nothing to update to
plugin-refused-update-renamed = the source now holds a plugin named { $found }, which is not this one
plugin-refused-archive = an archive is not a source. Name a git url or a directory
plugin-refused-npm-package = an npm package is not a source. Name a git url or a directory
plugin-refused-plain-url = a web address that is not a git url is not a source. A git url is https ending in .git, or ssh
plugin-refused-file-url = a file:// url is not a source. Type the directory as a path
plugin-refused-unsupported-scheme = only https and ssh git urls and local paths are sources
plugin-refused-bad-url = the git url could not be used: it needs a host and a path, no password and no space or control character
plugin-refused-bad-ref = the ref after # could not be used: it is empty, starts with - or holds a space or control character
plugin-refused-git-not-installed = git is not installed where bravebot may start it, so nothing was fetched
plugin-refused-clone-failed = git could not fetch the source at that ref, so nothing was installed
plugin-refused-name-offered = { $new } offers { $offered }, which { $existing } already offers
plugin-refused-nobody-to-ask = nobody can be asked here, so nothing is installed
plugin-refused-declined = the install was declined
plugin-list-none = No plugin is installed
plugin-list-row = { $name } { $version } from { $source } digest { $digest } ({ $state })
plugin-list-row-git = { $name } { $version } from { $source } commit { $commit } digest { $digest } ({ $state })
plugin-list-enabled = enabled
plugin-list-disabled = disabled
plugin-removed = Removed { $name }
plugin-enabled = Turned { $name } on
plugin-disabled = Turned { $name } off
# After a /plugin command that replaced or removed a plugin, in the same session: the servers of that plugin the session was
# running that it stopped, as aliases. The first is for servers an enabled plugin still carries, the second for ones whose plugin is turned off, the third for ones it does not carry.
plugin-servers-stopped = Stopped in this session: { $aliases }. The plugin was changed after the server started, so what you approved is not what it carries now. /mcp reconnect asks about it again and starts it
plugin-servers-stopped-off = Stopped in this session: { $aliases }. The plugin was changed after the server started, and it is turned off. Turn it on with /plugin enable <name> first, then use /mcp reconnect if it still carries the server
plugin-servers-stopped-off-desktop = Stopped in this session: { $aliases }. The plugin was changed after the server started, and it is turned off. Turn it on in the Plugins settings; the next turn asks about the server if the plugin still carries it
plugin-servers-gone = Stopped in this session: { $aliases }. The plugin was removed or no longer carries the server
plugin-not-a-name = { $name } is not the name of a plugin
plugin-not-installed = No plugin named { $name } is installed
plugin-manage-failed = { $name } could not be changed
plugin-manage-not-writable = Plugins cannot be changed while nothing is being written
desktop-plugin-add-not-absolute = Nothing was installed from { $path }: choose the plugin's folder, or type its full path
desktop-plugin-job-running = A plugin is already being added or updated
plugin-install-title = Install plugin
plugin-install-name = Name
plugin-install-version = Version
plugin-install-source = Source (a local path)
plugin-install-source-git = Source (a git repository)
plugin-install-requested-ref = Requested ref
plugin-install-no-ref = none given, so the repository's default branch
plugin-install-commit = Commit it resolved to
plugin-install-skills = Skills ({ $count })
plugin-install-no-skills = This plugin offers no skill
plugin-install-definitions = Definitions ({ $count })
plugin-install-no-definitions = This plugin offers no definition
plugin-install-kind = kind: { $kind }
plugin-install-hooks = Hooks ({ $count })
plugin-install-no-hooks = This plugin offers no hook
plugin-install-hook-at = Runs at { $moment }
plugin-install-hook-tool = Only for the tool
plugin-install-hook-path = Watches the file
plugin-install-hook-timeout = Bound: { $seconds } seconds
plugin-install-argv = Program and arguments
plugin-install-hooks-unkept = The hooks file holds more than is listed here: { $dropped } entries the hook reader cannot use and { $keys } keys it does not read. Only what is listed here can run.
plugin-install-servers = Servers ({ $count })
plugin-install-no-servers = This plugin offers no server
plugin-install-server = Server
plugin-install-server-unusable = This entry states no declaration that can be used, so it is never started
plugin-install-server-unreachable = The plugin name and this alias are too long together, so it is never started
plugin-install-server-transport = Transport
plugin-install-server-url = Address
plugin-install-server-variable = Variable it names
plugin-install-server-stored = Variable given a value, as written
plugin-install-reach-command = Would start the program
plugin-install-reach-host = Would reach the host
plugin-install-reach-file = May read the file
plugin-install-reach-directory = Runs in the directory
plugin-install-fault-unreadable = The file this part names could not be read, so nothing of it is listed
plugin-install-fault-not-file = The path this part names is not a regular file, so nothing of it is listed
plugin-install-fault-too-large = The file this part names is too large to read, so nothing of it is listed
plugin-install-fault-not-text = The file this part names is not text, so nothing of it is listed
plugin-install-fault-not-hooks = The file this part names is not a hooks file, so nothing of it is listed
plugin-install-fault-not-servers = The file this part names is not a servers file, so nothing of it is listed
plugin-install-fault-path = The directory this plugin installs to is not text, so nothing of this part is listed
plugin-install-shadowed = Shadowed by { $by }. The one named here is not the one a session gets
plugin-install-expand = (e to show the rest)
plugin-install-collapse = (e to cut long text)
plugin-install-not-done = A yes copies this plugin and records it. It does not make a hook run and it does not make a server reachable: each asks its own question the first time it is used.
plugin-install-question = Install this plugin?
plugin-install-yes = Yes, install it
plugin-install-no = No, install nothing
plugin-update-title = Update plugin
plugin-update-version-change = { $old } to { $new }
plugin-update-commit-installed = Commit installed now
plugin-update-commit-new = Commit it resolves to now
plugin-update-installed-unreadable = The installed copy of this plugin could not be read, so what it offers now is not known and every part below shows as added.
plugin-update-installed-fault = The installed copy's file for this part could not be read, so what it held is not known and every row below shows as added:
plugin-update-what-skills = Skills
plugin-update-what-definitions = Definitions
plugin-update-what-hooks = Hooks
plugin-update-what-servers = Servers
plugin-update-section = { $what }: { $added } added, { $removed } removed, { $changed } changed
plugin-update-added = Added
plugin-update-removed = Removed
plugin-update-changed = Changed
plugin-update-was = Was
plugin-update-now = Now
plugin-update-files = Files that differ ({ $count })
plugin-update-files-unread = The two trees could not be compared file by file, so no file is listed
plugin-update-file-added = added { $path }
plugin-update-file-removed = removed { $path }
plugin-update-file-changed = changed { $path }
plugin-update-effect = A yes replaces the installed copy with this one. Every answer you gave to this plugin's hooks and servers is withdrawn, so each asks its own question again the first time it is used. A no changes nothing.
plugin-update-question = Update this plugin?
plugin-update-yes = Yes, update it
plugin-update-no = No, keep the installed copy
plugin-hook-title = run this plugin's hook?
plugin-hook-plugin = Plugin
plugin-hook-moment = Moment
plugin-hook-argv = Starts, one word to a row
plugin-hook-explained = This hook starts a program the plugin carries, with your own access, each time that moment comes in a session. It has not been answered about yet.
# Said above the question about a plugin's hook, in a session in lines and in the full-screen
# interface, where some characters in the plugin's name or in the words of its argv draw as
# nothing. The name and the words are written out below, and the hook starts with them as they are.
plugin-hook-hidden-characters = { $count ->
    [one] 1 character in this plugin's name or hook words draws as nothing. It is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for. The hook starts with it as it is.
   *[other] { $count } characters in this plugin's name or hook words draw as nothing. Each is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for. The hook starts with them as they are.
    }
plugin-hook-recorded = A yes is written to { $file }, so it is not asked again for this exact hook and plugin files. A no is not written, and the question comes again in a later session.
plugin-hook-session-only = A yes is not written anywhere and lasts until this session ends.
plugin-hook-yes = Yes, run it
plugin-hook-no = No, do not run it
plugin-hook-stopped-changed = A hook of the plugin { $plugin } did not run: the plugin's files no longer match what was installed. Run /plugin update { $plugin } to use its hooks again if its source holds the files you want, or remove the plugin and add it again.
mcp-command-needs-an-alias = /mcp { $command } needs the alias of a server
mcp-command-not-an-alias = { $alias } is not the name of an MCP server
mcp-command-no-match = No MCP server is named by { $pattern }. Nothing was changed
mcp-command-no-state-directory = There is no state directory, so no MCP server is declared and none can be removed
mcp-command-remove-hint = /mcp remove <alias> deletes a server's declaration and approval and takes it out of the settings files that ask for it, so no session starts it. A * in the alias, as in brave-*, names every server it fits
mcp-move-declared = { $alias } is declared at { $url }
mcp-move-destination = and its reply points to { $url }
mcp-move-reaching = reaching { $authority }
mcp-move-explained =
    Nothing was sent there. A yes declares the server at that address and sends it what was being
    sent, and every later request to the server goes there too, in this session and the next. Say
    no unless you know the server moved.
mcp-move-this-session-only = nothing answered in this session is recorded, so a yes lasts until it ends
mcp-move-yes = Yes, it moved there
mcp-move-no = No
mcp-move-declined =
    { $alias } stays where it is declared: its reply pointed somewhere else, and nothing was sent there
mcp-move-not-started =
    { $alias } was not started: its reply to the handshake pointed somewhere it is not declared, and
    nothing was sent there
mcp-move-refused-by-managed = { $alias } was not moved where its reply points: { $reason }
mcp-move-undeclarable = { $alias } was not moved: where its reply points cannot be declared: { $problem }
mcp-move-moved = { $alias } was moved where its reply pointed
mcp-move-edited =
    { $alias } was not moved: its declaration changed while you were asked, so it was left as it is
mcp-move-not-recorded =
    { $alias } is used where its reply pointed in this session only, since the move could not be
    recorded: { $error }
mcp-move-no-handshake = { $alias } did not complete its handshake where its reply pointed: { $reason }
mcp-move-again = { $alias } was redirected again, off where it was just moved, so that was refused
mcp-move-not-released =
    what { $alias } answers is no longer read as before: a move leaves out { $removed }. To have
    it read that way at this address, write that into its entry in mcp.json

## An MCP server's prompt a person ran by typing its name

mcp-prompt-failed = the prompt { $name } of { $alias } could not be fetched: { $reason }
mcp-prompt-not-a-pair = { $word } is not name=value, so the line was not sent. A prompt of a server takes its arguments as name=value, with a value that holds spaces in double quotes
mcp-prompt-bad-name = { $word } does not start with a name an argument may have, so the line was not sent. A name is letters, digits, _, - and .
mcp-prompt-ambiguous = { $word } begins the alias of more than one server, so it names none of them and the line was not sent
mcp-prompt-sent-as-text = that line names a prompt it cannot run, so it went to the model as it is and the prompt was not fetched
mcp-prompt-twice = { $name } is given more than once, so the line was not sent
mcp-prompt-quote = the value of { $name } has a double quote that does not close, or text straight after it, so the line was not sent

## A file named with @ that cannot be sent

named-path-not-text = @{ $name } is under a reference directory whose path is not text, so it cannot be sent. Remove the @ to send it as text.
named-not-text = @{ $name } is not a text file, so it cannot be sent. Remove the @ to send it as text.
named-not-a-file = @{ $name } is not a file in this project. Remove the @ to send it as text.
named-unreadable = @{ $name } could not be read, so it cannot be sent. Check that you may read it.
named-not-utf8 = @{ $name } is text in an encoding other than UTF-8, so it cannot be sent. Convert it to UTF-8 to send it.

## Programs asking for one more path for the session

path-title = let programs reach another path?
path-reads = programs this session starts may read { $path }
path-writes = programs this session starts may read and write { $path }
path-why = the planner says: { $why }
path-explained =
    Every command the planner runs from now until this session ends gets it. Nothing is written to
    disk, so the next session asks again. /reach paths lists what was allowed and
    /reach paths remove <number> ends one.
path-not-trusted =
    The directory is not marked trusted: what is in it is still labelled as it was, and a file
    there is no more believed than before.
path-yes = Yes, for this session
path-no = No
path-listed = { $number }. every command also { $access } { $path }, for this session
reached-listed = { $path }, first reached by { $tool } ({ $field })
path-none = no path was requested this session
path-removed = ended: commands no longer { $access } { $path }
path-refused-number = no requested path is numbered { $number }
path-usage = /reach paths lists the paths programs were allowed to reach this session. /reach paths remove <number> ends one.

## Programs asking for hosts the allowed-hosts list does not cover

host-title = let programs reach more hosts?
host-asked = { $count ->
    [one] a program this session started asked for a host that sandbox.network.allowedHosts does not list:
   *[other] programs this session started asked for { $count } hosts that sandbox.network.allowedHosts does not list:
    }
host-row = { $host }
host-explained =
    The program was refused, so run it again after a yes. Every command the planner runs from now
    until this session ends may reach these hosts, unless sandbox.network.deniedHosts names them.
    Nothing is written to disk, so the next session asks again.
host-yes = Yes, for this session
host-no = No

## A message to another background session, asked before it is sent

message-title = send a message to another session?
message-to = To the session "{ $name }" ({ $state }), working in { $directory }:
message-label = Sent as { $label }.
message-explained =
    A yes sends this text to that session's planner as advice from another session. It answers
    nothing that session is holding, grants it no permission and starts no turn there. The planner
    wrote the text.
message-explained-turn =
    Answering { $key } sends this one and the later ones to this session until this turn ends.
    Nothing is written down, so the next turn asks again.
# What a line on a terminal accepts: y sends this one, the key named in message-answer-turn sends
# this one and the later ones this turn, and any other line, and the end of the input, sends nothing.
message-answer = [y/t/N]
message-answer-turn = t

## Vouching for a directory, asked once when a session starts somewhere new

trust-directory-title = trust this directory?
trust-directory-question = Trust
trust-directory-explained =
    Files here will be read as trusted, and edits to them will not be shown to you one by
    one. Say no if you did not write this code.
trust-directory-regardless =
    Either way, anything derived from the web or from an untrusted file is still shown
    before it is written.
# What a yes grants beyond the files (RUN-5), above the lines that scroll so that it is on the screen
# whenever the yes can be taken. It names the cases where a line still asks, since a person who
# reads it should not expect more than they get.
trust-directory-confined-lines =
    A yes also lets a command run here without asking when the sandbox confines it, with the
    network closed for that command, which today is on macOS only. A command that can change files
    and names a file you have not trusted, and anything that needs more, still asks.
# The yes where the answer cannot be kept (TRUST-23): no state directory, a filesystem root, the home
# directory or one holding it, a filesystem that does not say when a directory was made, or an
# incognito session.
trust-directory-yes = trust it
trust-directory-no = ask me about every write
# The yes where it keeps the answer for later sessions (TRUST-23). Its lines say what it covers and
# where it goes, since nobody can endorse a record they were not shown.
trust-directory-remember = trust and remember
trust-directory-remember-explained =
    A yes is kept: later sessions started in this directory, or below it if it is a git root, are not asked.
trust-directory-remember-exact =
    A session started above it is still asked, and so is one in a nested repository or in a directory deleted and made again here.
trust-directory-remember-where = /forget-trust takes it back, and it is written down here:
# Said where a yes cannot be kept, so the person is not left to find out from the next session.
trust-directory-not-remembered =
    This answer cannot be kept here, so a session started in this directory later asks again.
# Above the keys while the lines saying what y keeps and where it writes have not been on the screen
# together, which is when y is not taken. What y does comes first, so a narrow terminal that cuts the
# line off keeps it.
trust-directory-remember-unseen = ↑↓ y trusts nothing yet: what it keeps is not shown yet
# Said in the row above the keys after keys that arrived together were refused as answers, such as
# keys typed while bravebot started (PROMPT-7). They are put in the box once the question is answered.
trust-question-keys-together = keys that came together are not an answer: press one alone
# The same where those lines are taller than the box, so no scroll shows them together.
trust-directory-remember-too-small = y trusts nothing: what it keeps is taller than this box
quit = quit
trust-quit-again = again


## Reading another agent's skills from your home directory, asked once for each directory

shared-skills-question-title = read these skills?
shared-skills-question = Read skills from
shared-skills-question-explained =
    Another agent keeps skills here. Reading them puts each skill's name and description in front
    of the model and lets it load the skill.
shared-skills-question-kept = Your answer is kept in { $path }, and you are not asked again.
shared-skills-question-not-kept = Nothing is written in this session, so the answer holds for this session alone.
shared-skills-question-regardless =
    sharedSkillDirectories in ~/.bravebot/settings.json answers this in advance.
shared-skills-question-yes = read them
shared-skills-question-no = leave them unread
# Said in the row above the keys while `y` is not yet taken: a part of the question has not been on
# the screen, or is taller than the box.
shared-skills-question-unseen = ↑↓ y reads nothing yet: what it does is not shown yet
shared-skills-question-too-small = y reads nothing: what it says is taller than this box
# A `y` that came too close behind the question, or another `y`, to be told from a held key.
shared-skills-question-too-soon = y came too soon to count: press it again
# The answer to the question above could not be written.
shared-skills-answer-not-kept =
    The answer about { $directory } could not be written to { $path }, so it holds for this session
    and a later one asks again.

## Opening a directory a settings file named, asked once for each when a session starts

named-directory-title = open this directory?
named-directory-question = Open
named-directory-explained =
    A settings file asked for this directory to be opened beside the one you are working in.
    Opening it lets files there be read and edited, and read as trusted.
named-directory-regardless =
    A file cannot open a directory on its own. Say no and this session runs without it; /add-dir
    opens one at any time.
named-directory-yes = open it
named-directory-no = leave it closed


## Granting the allow rules a checkout's settings file proposed, asked once for the whole list

# One question for every rule, listing each with the file it came from. The list is what makes the
# answer consent to specific grants rather than a feeling about the tree, and one box per rule would
# be thirty answers nobody reads.
granted-rules-title = grant these permission rules?
granted-rules-question = This project's settings ask to stop you being asked about:
granted-rules-explained =
    Each of these answers an approval prompt you would otherwise see: running a program, writing a
    file, or fetching a URL. They were written by whoever wrote this project, not by you.
granted-rules-regardless =
    A project cannot grant itself these. Say no and this session asks about each action as usual;
    rules in ~/.bravebot/settings.json are your own and always apply.
granted-rules-yes = grant them
granted-rules-no = keep asking me
# Above the keys while a rule has not yet been on the screen with its file, which is when y is not
# taken: a key that did nothing and said nothing would read as a question that had stopped answering.
# What y does comes first, so a narrow terminal that cuts the line off keeps it.
granted-rules-unseen =
    { $count ->
        [one] ↑↓ y grants nothing: { $count } rule not shown yet
       *[other] ↑↓ y grants nothing: { $count } rules not shown yet
    }
# The same where a rule not shown yet is taller than the box, so no scroll shows it whole.
granted-rules-too-small = y grants nothing: a rule is taller than this box


## Choosing a theme, a model, or a session to pick up

theme-picker-title = themes
theme-picker-keys = ↑↓ choose  ·  Enter select  ·  Esc keep current
model-picker-heading-every-session = Select model · every session
model-picker-heading-this-project = Select model · this project
model-picker-heading-this-session = Select model · this session only
image-model-picker-heading-every-session = Select image model · every session
image-model-picker-heading-this-session = Select image model · this session only
model-picker-scope-every-session = Enter: every session  ·  Tab: this project
model-picker-scope-this-project = Enter: this project  ·  Tab: this session only
image-model-picker-scope-every-session = Enter: every session  ·  Tab: this session only
model-picker-scope-this-session = Enter: this session only  ·  Tab: every session
model-picker-keys = ↑↓ PgUp PgDn choose  ·  ←→ fold  ·  Esc keep current
model-picker-search-placeholder = Search
model-picker-nothing-matches = nothing matches that
model-picker-loading = loading models…
model-picker-listing-lost = the model list was not delivered
model-picker-unknown-name = the prompt file names { $model }, which the model list does not hold
picker-current = current

# Choosing how hard to think. The level names are the words sent and stored, so they are not
# translated; only what each one is for is.
effort-picker-heading-every-session = effort · every session
effort-picker-heading-this-project = effort · this project
effort-picker-heading-this-session = effort · this session only
effort-picker-scope-every-session = Enter: every session  ·  Tab: this project
effort-picker-scope-this-project = Enter: this project  ·  Tab: this session only
effort-picker-scope-this-session = Enter: this session only  ·  Tab: every session
effort-picker-keys = ↑↓ choose  ·  Esc keep current
effort-unset = default
effort-hint-unset = left to whichever service answers
effort-hint-low = least thinking, for simple work
effort-hint-medium = less thinking, where that holds up
effort-hint-high = the usual amount, for work needing care
effort-hint-xhigh = more thinking, for code and long runs
effort-hint-max = the most thinking, cost aside
# The /config panel: how the input box edits text, and whether the daily usage ping is sent. The style
# names are the words the setting is spelled with, so they are not translated; only what each one is for is.
config-picker-title = settings
config-picker-keys = ↑↓ choose  ·  Enter select  ·  Esc keep current
# The /sandbox panel. The mode names are the words /sandbox takes, so they are not translated; only
# what each one is for is.
sandbox-picker-title = sandbox mode
sandbox-picker-keys = ↑↓ choose  ·  Enter select  ·  Esc keep current
sandbox-hint-strict = the machine is not read; the session's directories are written
sandbox-hint-read-only = the machine is read; nothing is written
sandbox-hint-workspace-write = the machine is read; the session's directories are written
sandbox-hint-off = no confinement: programs run with your own access
config-editing-hint-ordinary = arrows and the readline chords
config-editing-hint-vi = modal editing, with hjkl and the operators
# Choosing which sections the info panel draws. The names of the sections are the panel's headings.
sidebar-picker-title = info panel
sidebar-picker-keys = ↑↓ move · Space toggle · Esc close

config-usage-ping-on = usage ping on
config-usage-ping-off = usage ping off
# The one row shown when something stronger than the switch turned the ping off. The reason is one of the
# config-usage-ping-reason messages.
config-usage-ping-locked = usage ping off ({ $reason })
config-usage-ping-reason-environment = set by { $variable }
config-usage-ping-reason-setting = usagePing in ~/.bravebot/settings.json
config-usage-ping-reason-admin = managed by your administrator
config-usage-ping-reason-incognito = incognito
config-usage-ping-hint-on = one count a day to Brave that identifies no one
config-usage-ping-hint-off = nothing is sent
config-usage-ping-hint-locked = turned off outside this panel, so it cannot be changed here
config-tip-of-the-day-on = tip of the day on
config-tip-of-the-day-off = tip of the day off
config-tip-of-the-day-hint-on = show a daily feature tip on the opening screen
config-tip-of-the-day-hint-off = hide the daily feature tip on the opening screen
picker-premium = premium
# The heading over the models Brave's own endpoint serves. Named rather than left blank, because a
# list whose other sections name a service reads as though the unlabelled rows came from nowhere.
picker-service-brave = Brave
# What a tier set to an inference-profile ARN is called where no section heading says whose account
# answers: the info panel and /status. The tier word alone would read as the Brave roster's model of
# that name.
model-label-bedrock = { $name } (Bedrock)
# Both rosters are offered at once, and a tier name alone does not say which of the two it is: the
# same model is reachable through either, billed and reached differently. Not "Bedrock" alone, which
# the Brave roster already says of the models it serves through its own account.
picker-service-bedrock-profile = Bedrock, your { $profile } AWS profile
picker-service-bedrock = Bedrock, your AWS account
# Ctrl-R over the prompts already sent.
history-search-title = Search prompts
history-scope-everywhere = everywhere
history-scope-here = this project
history-scope-session = this session
history-search-placeholder = Filter history…
history-search-keys = ↑↓ to move  ·  Enter to use  ·  { $scope } to cycle the scope  ·  Esc to cancel
history-search-nothing-matches = nothing matches that
history-search-more-lines =
    { $count ->
        [one] … +1 line
       *[other] … +{ $count } lines
    }
# An age in a gutter beside every row rather than in a sentence, so it is short enough to leave the
# prompt the width. The session list says the same thing at length, where there is room for it.
history-age-now = now
history-age-minutes = { $count }m ago
history-age-hours = { $count }h ago
history-age-days = { $count }d ago
history-age-months = { $count }mo ago
# In the border of the box while a stored prompt is being walked to: which of the stored prompts is
# in the box, of how many.
input-history-position = { $scope } { $index }/{ $total }
input-history-this-session = This session
input-history-this-project = This project
input-history-all = All
input-history-widen = { $chord } all prompts
input-history-narrow = { $chord } this session
input-history-project = { $chord } project prompts
# At the other end of that same border, the ways in: the search over every prompt, and the search
# narrowed to the ones sent from this project. The narrower one is dropped where the row will not
# hold both beside the position, and then the other one is, so a longer wording is one that fewer
# terminals show at all.
input-history-search = { $chord } to search
input-history-scope = { $chord } this project
resume-manifest-run = that was a manifest run, which cannot be continued; start a new session


## Shared by every question the interface stops to ask

stop-the-turn = stop the turn
# Beside a write, run or call question's keys: the key that opens a line to type a note into.
note-key = note
# The line a note is typed into, opened from a write, run or call question.
note-title = add a note
note-sent-with-no = sent with a no
note-sent-with-yes = sent with a yes
note-explained = the planner reads this beside your answer. it does not change what is approved.
note-send = send
note-switch-to-yes = answer yes
note-switch-to-no = answer no
note-back = back
scroll-more = ↑↓ { $count } more
scroll-back = ↑↓ back
# Under a question's body in place of the scroll hint while rows that decide the question have not
# been drawn yet. No key that approves is taken until they have.
prompt-unseen =
    { $count ->
        [one] ↑↓ { $count } more row to read before a yes
       *[other] ↑↓ { $count } more rows to read before a yes
    }
# Under a question's body in place of the scroll hint when the question has more rows than can be
# counted, so no yes is taken however far it is read and it can only be refused.
prompt-too-long-to-approve = This is too long to approve. Answer no.


## Approving a write

write-title = approve this write?
# The title of the same question where it deletes a file.
write-remove-title = delete this file?
write-create = Create
write-overwrite = Overwrite
write-edit = Edit
write-remove = Delete
write-tally = +{ $added } -{ $removed }
write-too-large-to-show =
    the change is too large to show: { $added } lines replace { $removed }
# Said above the rows of a write's change where some of the lines added or removed hold a character
# that draws as nothing. Unlike the sentence over a command's output, the text is not going to the
# model: it is going into a file, whole.
write-hidden-characters = { $count ->
    [one] 1 character in the lines this changes draws as nothing. It is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for. The file is written with it as it is.
   *[other] { $count } characters in the lines this changes draw as nothing. Each is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for. The file is written with them as they are.
    }
write-untrusted = untrusted: nobody has read this, and the model never saw it
write-outgoing =
    approving sends this request to { $to }. The text below is what is sent, and it is the model's own
write-outgoing-attribution =
    This text is the model's own and is sent as it is.
write-remark =
    what the isolated processor said about this change, which nothing has checked against it
write-credentials =
    this looks like it would put a secret in the tree, going by the name beside the value and how
    the value reads. Nothing recognised it as a particular provider's key, so it is a guess and
    yours to settle
write-since-checkout =
    this session wrote to this file in the working directory after the checkout was made, so it
    may hold changes the checkout's copy does not. Read the difference before approving
write-line-endings-kept = line endings: { $ending } kept
write-line-endings-changed = line endings: { $from } to { $to }
write-line-endings-new = line endings: { $ending }
# Stands where the lines of a file to be deleted would be, where they cannot be shown.
write-remove-not-text = (the file is not UTF-8 text or could not be read, so what it holds is not shown here)
write-unchanged = { $count ->
    [one] … { $count } unchanged line
   *[other] … { $count } unchanged lines
    }
write-always-explained =
    a: stop asking whether this file may hold a secret, for the rest of this session
write-always-this-file = this file only: the same name in another directory is asked about again
write-always-only-the-secret =
    it settles the secret only: a write that would be asked about anyway still is
write-remember-explained = r: stop asking whether this file may hold a secret, from now on
write-remember-every-session = every session started in this directory reads it, not just this one
write-remember-where = it is written down here, and deleting the line is the way back:
write-yes = write it
write-always = always this session
write-remember = remember it
write-edit-first = edit it first
write-no = leave it alone
# The same two answers where the question deletes a file.
write-remove-yes = delete it
write-remove-no = keep it


## Approving a command

run-title = run this?
run-verb = Run
run-stages = { $count ->
    [one] { $count } stage
   *[other] { $count } stages
    }
run-in-directory = in { $directory }
watching-list-command = command
# The same column on a background job's row. The job's name leads the line beside it.
watching-list-job = background
# The row and the view for a question asked beside the work, which is what /btw sends.
watching-list-aside = aside
watching-aside-head = a question asked beside the work
watching-aside-question = you asked
watching-aside-answer = the answer, which the conversation has not read
watching-aside-not-kept = this answer is on your screen only: the conversation had read something untrusted, so the record does not keep it
watching-aside-gone = the record could not keep this answer, so it did not come back with the session
watching-lines = { $count ->
    [one] 1 line
   *[other] { $count } lines
    }
watching-output-head = what this command printed
# The name is the one the driver gave the job, never anything the job printed.
watching-output-job-head = what background { $name } printed
watching-output-read = the model has read this
watching-output-kept = the model has not read this
# Short enough to stand in a column beside a command line. The whole sentence is in the header of
# the view the row opens.
watching-row-read = read
watching-row-kept = not read
# The same column on an aside's row, where the question is not whether the model read the answer
# but whether the record keeps it.
watching-row-kept-answer = kept
watching-row-screen-only = screen only
watching-output-more = { $count ->
    [one] 1 more line was printed and is not kept
   *[other] { $count } more lines were printed and are not kept
    }
watching-output-live-more = { $count ->
    [one] 1 earlier line is not shown here and is still unread
   *[other] { $count } earlier lines are not shown here and are still unread
    }
run-line-sent = the model wrote:
run-writes = it writes these files:
run-write-lands-on = { $written } (lands on { $landing })
run-write-protected = { $path } (protected path: something runs this file later)
run-is-fed = it is fed the contents of:
run-not-sandboxed = this is not sandboxed: it runs with the access your own shell has
# Said instead of the line above where the turn confines what a run starts, and followed by the
# directories it is held to and by one sentence for each toolchain and credential a stage brings.
run-confined = its files are confined to these directories, the system temporary directory and the system files every program needs:
run-confined-machine = it can read this machine except the places that hold a credential, and write only these directories, the system temporary directory and the toolchain caches:
# The two above, where the platform cannot hold a `.git` back from a program that is not git.
run-confined-git = its files are confined to these directories, the system temporary directory and the system files every program needs, and a program in it other than git can write a repository's hooks and configuration, which git runs later with no sandbox:
run-confined-machine-git = it can read this machine except the places that hold a credential, and write only these directories, the system temporary directory and the toolchain caches, and a program in it other than git can write a repository's hooks and configuration, which git runs later with no sandbox:
run-carries-known-hosts = { $program } also adds to your ssh known hosts and can reach your ssh agent
run-carries-toolchain = { $program } also reaches the install and the cache of the { $toolchain } toolchain
run-carries-loopback = { $program } can also listen on, and connect to, ports of this machine
run-carries-loopback-listen = { $program } can also listen on ports of this machine
run-carries-loopback-nothing = { $program } gains nothing from this request on this platform
run-carries-ssh-key = the planner asked that you choose again which ssh key { $program } offers first, where more than one could be offered, and nothing more is lent
run-carries-remote = { $program } also reads your git and gh logins, your ssh configuration and public keys, never a private key, and adds to your ssh known hosts
run-carries-aws = { $program } also reads your aws credentials in ~/.aws
run-carries-kubernetes = { $program } also reads your kubernetes credentials in ~/.kube
run-carries-docker = { $program } also reads your docker credentials in ~/.docker
run-carries-signing = { $program } also reads the public key your git configuration signs with, and signs through your ssh agent, never reading a private key
run-carries-reach = { $program } also reads { $path }, where your { $variable } points
run-carries-identity = { $program } has ssh offer the key { $path } first, which your git.identities names for the owner of this address, and after it only keys your ssh configuration names
run-carries-identity-chosen = { $program } has ssh offer the key { $path } first, which you chose for { $owner } on { $date }, and after it only keys your ssh configuration names
run-carries-identity-chosen-default = { $program } leaves the key to ssh, which offers your keys in order, as you chose for { $owner } on { $date }
run-network-closed = the network is closed for programs this session starts, except for those below
run-keeps-network = { $program } also reaches the network
# Said for reach a person attached to a command with /reach. The date is the day they allowed it,
# so the row is never a surprise: the reach is on the screen every time the command is asked about.
run-carries-requested = { $sentence } (asked for by the planner for this line)
run-carries-remembered = { $sentence } (remembered for this command, allowed { $date })
run-carries-remembered-read = { $program } also reads { $path } (remembered for this command, allowed { $date })
run-carries-remembered-write = { $program } also reads and writes { $path } (remembered for this command, allowed { $date })
# The /reach command: what it lists, what it says it did, and why it did nothing.
reach-usage = /reach lists the reach remembered for commands. /reach <remote|aws|kubernetes|docker|directory> [write] [always] -- <command> remembers it for that command. /reach remove <number> forgets one. /reach paths lists the paths a session was let reach, and /reach paths remove <number> ends one. /reach keys lists the ssh key chosen at a run prompt for each owner, and /reach keys remove <number> forgets one.
reach-none = no reach is remembered for any command
reach-listed = { $number }. { $command } also { $access } { $entry }, allowed { $date }, { $lifetime }
reach-access-reads = reads
reach-access-writes = reads and writes
reach-lifetime-session = for this session
reach-lifetime-always = always
reach-lifetime-session-in = for this session in { $workspace }
reach-lifetime-always-in = always in { $workspace }
reach-added = remembered: { $command } also { $access } { $entry }, { $lifetime }. The next plan for it shows this row.
reach-removed = forgotten: { $command } no longer also { $access } { $entry }
reach-refused-entry = { $entry } is not a credential scope (remote, aws, kubernetes, docker) or a directory that can be reached. It must be an absolute path or start with ~/, exist, and not be your home directory, a directory above it, ~/.ssh, or a credential location such as ~/.aws or ~/.gnupg. A directory a program may write must also not be a place that runs code at login, such as ~/.config/autostart or ~/Library/LaunchAgents, or inside one.
reach-refused-write = a credential scope is read only. Only a directory can be written.
reach-refused-line = that command line cannot be run as written, so there is nothing to remember the reach for
reach-refused-assignment = a command with NAME=value in front of it carries no remembered reach
reach-refused-option = a command that starts with an option, such as `sh -c ...` or `git -C dir push`, cannot carry a remembered reach. Name the operation first, as in `git push`.
reach-refused-workspace = this directory cannot be told apart from another made at the same path, so a reach for this command cannot be tied to it
reach-refused-incognito = this session adds nothing to ~/.bravebot, so nothing was remembered
reach-refused-no-home = this session has no home directory to judge a reach against
reach-refused-number = no reach is numbered { $number }
reach-key-none = no ssh key is chosen for any owner
reach-key-listed = { $number }. { $owner }: { $key }, chosen { $date }
reach-key-default = whichever key ssh tries first
reach-key-usage = /reach keys lists the ssh key chosen at a run prompt for each owner, and /reach keys remove <number> forgets one.
reach-key-refused-number = no key is numbered { $number }
reach-key-removed = forgotten: the key for { $owner }. The next run prompt for a git command that reaches it asks again, where it could offer more than one key.
run-filesystem-rules = your own filesystem rules apply to these programs: { $allow_read } allowRead, { $deny_read } denyRead, { $allow_write } allowWrite, { $deny_write } denyWrite
# Said above the list of what a line reaches that nothing here holds: no credential is handed
# over, nobody is asked at the moment it is used, and nothing here can take the access back. Said
# only where a line reaches one, so the list is never empty and never noise. The line above is
# said either way: this names what is being granted, rather than replacing what confinement there
# is with a list.
run-spends-authority = it also spends access that is yours elsewhere, which nobody is asked for and nothing here takes back:
run-authority-container = { $named }: the container daemon, which runs anything as root on this machine
run-authority-logged-in = { $named }: already logged in, so it acts as you without asking you
run-authority-agent = { $named }: your ssh agent, which signs with keys it never hands over
run-authority-metadata = { $named }: this machine's metadata service, which hands out the credentials of the role it runs as
run-releases-private = it is also being fed your own data, which leaves here with it
# Said where the line carries a value registered under privateValues in the settings file. The
# value is not repeated: the line above is what is being run.
run-private-value = this line contains a value you registered as private, so you are asked each time, whatever you answered before
run-always-explained = a: trust this exact command for the rest of this session
run-always-means-both = which means both:
run-always-runs-again = it runs again unasked, side effects and all
run-always-output-trusted = what it prints is trusted, and the model reads it
run-always-exact-arguments = these arguments only: git log would not cover git push
run-always-this-directory = this directory only: the same line elsewhere is asked about again
run-allow-and-remember-explained = Allow and remember trusts this exact command, with these exact arguments, in this directory: it runs again unasked, side effects and all, now and in later sessions, and what it prints is trusted so the model reads it.
run-private-not-remembered =
    private input is asked about every time, so this one cannot be remembered
run-assignment-not-remembered =
    an assignment in front of a program is asked about every time, so this one cannot be remembered
run-write-not-remembered =
    a line naming a file to write is asked about every time, so this one cannot be remembered
run-stdin-not-remembered =
    a line fed a reference is asked about every time, so this one cannot be remembered
run-unconfined = the model asked for this one line to run with no sandbox: no profile holds it, and the next line is held to the session's mode again
run-unconfined-not-remembered =
    a line the model asked to run with no sandbox is asked about every time, so neither the line nor the request is remembered
run-scopes-not-remembered =
    a line the planner asked to carry a credential scope, toolchain list or loopback is asked every time, so it cannot be remembered
run-kept-scope-not-remembered =
    a line lent { $scopes }, which was kept at an earlier prompt, is asked about every time, so it cannot be remembered
# Said only where the plan asked for a credential scope and a record of reach can be written. The
# lines under it are the programs, each with its operation word, as `/reach` lists them.
run-keep-reach-explained = m: also remember the requested reach for these commands, so the next plan for them carries it
run-keep-reach-scopes = the reach remembered is { $scopes }, read only
run-keep-reach-still-asked = the line is still asked about every time, with that reach shown on it, and nothing it prints is trusted
run-keep-reach-lifetimes = m lasts for this session. e lasts until removed, in this checkout, or in every checkout for a program the scope belongs to, such as git for remote.
run-keep-reach-asked-again = { $names } is not remembered: it is asked for again each time
run-keep-reach-where = it is written down here:
run-keep-reach-undo = /reach lists what is remembered, and /reach remove <number> forgets one
run-keep-reach = remember the reach
run-keep-reach-always = remember it for every session
run-key-choice-explained = { $first }-{ $last }: run it, and from now on have ssh offer that key first whenever git reaches { $owner }:
run-key-choice-default = leave the key to ssh, which offers your keys in order, and stop asking
run-key-choice-yes = y runs it with whichever key ssh tries first, and asks again next time
run-key-choice-undo = /reach keys lists the keys chosen, and /reach keys remove <number> forgets one
run-key-choose = offer that key
run-key-leave = leave it to ssh
run-remember-explained = r: stop asking about this exact line, in this directory, from now on
run-remember-where = it is written down here, and deleting the line is the way back:
run-remember-only-asking = it stops the asking only: what it prints stays quarantined
run-remember-every-session = every session started in this directory reads it, not just this one
# Said only for a line the program's table lists, under the record's own rows. The name under the
# first row is the scope in words, and the two rows after it say what it covers and what stays fixed.
run-remember-scope-explained = s: stop asking about this, in this directory, from now on:
run-remember-scope-read-covers = it covers viewing and listing pull requests and issues, reading a pull request's diff, checks, files, reviews, comments and review threads and an issue's comments, each with any number, and the options --json, --limit, --state, --comments, --label and --author in any order; a --label or --author name stops being covered once the model has read anything private
run-remember-scope-runs-covers = it covers listing the repository's workflow runs, releases and labels, and viewing a run and its failed steps' log, with the options --json, --limit, --status and --branch in any order; a --branch name stops being covered once the model has read anything private
run-remember-scope-triage-covers = it covers closing and reopening a pull request or an issue, with any number
run-remember-scope-read-fixed = everything else is still asked about: another repository, any other option such as --jq, --search or --web, and anything that writes
run-remember-scope-triage-fixed = everything else is still asked about: another repository, any other option, commenting, reviewing, editing and merging
run-remember-scope-one-entry = it is saved as one entry in the same file, and deleting that line takes all of it back
# Said where the person has already answered a prompt for this binary under other arguments, which
# is the only thing a prompt can establish about a line that will be asked about however it is
# answered. No pattern is suggested: which argument carried the message is the person's to decide.
run-pattern-varies =
    these arguments differ from the ones you were asked about before, so no key here ends the asking
run-pattern-where = a pattern for the family is written in a settings file, not answered here:
run-pattern-covers-unread = a pattern covers lines nobody has read, which is more than any key here grants
run-pattern-only-asking = a pattern stops the asking and nothing else: what the line prints stays quarantined
run-yes = run it
run-always = always this session
run-remember = remember it
run-remember-scope-read-pull-requests-and-issues = read pull requests and issues in { $repository }
run-remember-scope-read-runs-and-releases = read runs and releases in { $repository }
run-remember-scope-triage-pull-requests-and-issues = close and reopen pull requests and issues in { $repository }
run-no = don't
# Said above the keys while a row of the plan has not been on the screen. It counts rows, which is
# what the arrows move by, and the count comes first so a narrow box does not cut it off.
run-unseen =
    { $count ->
        [one] ↑↓ { $count } row not shown: no key runs this yet
       *[other] ↑↓ { $count } rows not shown: no key runs this yet
    }
# Said once the plan has been read while the rows saying what `a` or `r` grant besides have not. The
# keys still waiting on them are drawn muted.
run-grant-unseen =
    { $count ->
        [one] ↑↓ { $count } row not shown: a muted key waits on it
       *[other] ↑↓ { $count } rows not shown: a muted key waits on them
    }


## What a check said, at the head of every prompt whose answer would promote content

# Said of a command's output, of a file somebody is being asked to vouch for, and of one slot the
# model asked about, so it says "this" rather than naming what was read: the prompt around it has
# already said which thing that is.
check-safe = the check found no attempt to give instructions in this
check-unsafe = the check says this looks like an attempt to give instructions
check-inconclusive = the check did not complete, so nothing has looked at this


## Characters in a prompt's text that draw as nothing

# Said above text a person is deciding about, where some of it draws as nothing: a zero-width
# character, a bidirectional control, a variation selector or a tag character. The text below
# writes each one out, so the sentence says what those tokens are and that the model reads the
# characters themselves.
hidden-characters = { $count ->
    [one] 1 character in this text draws as nothing. It is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for. The model reads it as it is.
   *[other] { $count } characters in this text draw as nothing. Each is written out below as ‹U+XXXX›, and a tag character also as the letter it stands for. The model reads them as they are.
    }


## Letting the model read what a command printed

output-title = let the model read this?
output-verb = Read
output-lines = { $count ->
    [one] { $count } line
   *[other] { $count } lines
    }
output-printed-by = printed by { $command }
output-unseen =
    the model has not seen this. Approving puts it in its context, and it will act on it.
output-empty = (it printed nothing)
output-yes = let it read this
output-no = keep it back


## Letting the model read one quarantined slot a check has looked at

vet-title = let the model read this?
vet-verb = Read
vet-lines = { $count ->
    [one] { $count } line
   *[other] { $count } lines
    }
vet-from = from { $origin }
vet-unseen =
    the model has not seen this. Approving puts it in its context, and it will act on it.
vet-covers-this-only =
    this covers what is below and nothing else. No path is vouched for, so the next read of
    the same thing asks again.
vet-expected = the model asked for this expecting { $expects }
vet-empty = (there is nothing in it)
vet-yes = let it read this
# What stops is the asking, not the checking: a check runs before this prompt either way, so a
# label about vetting would name the one thing this key does not change, and would read as the
# more cautious choice when it is the looser one.
vet-always = don't ask when safe
vet-no = keep it back
# What the standing key turns on, drawn only where it is offered. Not about these bytes: it says
# that from here on a check finding nothing answers this question, and where that is written down.
vet-always-covers =
    a stops this question wherever a check finds nothing, in this session and the next, until
    you change it. Kept in ~/.bravebot/vetting.

## Letting the model see one quarantined picture or PDF a check has looked at

vet-picture-title = let the model see this?
vet-picture-verb = Show
vet-picture-file = { $bytes ->
    [one] { $media }, { $bytes } byte
   *[other] { $media }, { $bytes } bytes
    }
# Above the path of the copy the prompt wrote, which is how a person sees what a terminal cannot
# draw. The copy is deleted once the question is answered, and the line has to say so.
vet-picture-open = open this copy to see what the model would be shown. It is deleted when you answer:
# The part of the file a person reading it is most likely to miss and a model is not.
vet-picture-words =
    a model reads words in a picture that a person can miss: small, faint, or nearly the colour
    of what is behind them. Look for writing before letting it through.
# Beneath the picture a terminal that draws real pictures shows on the prompt. It says what the
# drawing is, and why the copy is still worth opening.
vet-picture-drawn =
    the picture as this terminal draws it. Small or faint writing may not show at this size: open
    the copy above and zoom in.
vet-pdf-hidden-text =
    a PDF can also hold text that no page draws, and the model is given that text too.
vet-picture-yes = let it see this


## Fetching a URL

fetch-title = fetch this?
fetch-verb = Fetch
fetch-host = talking to { $host }
# Said under the host where the fetch was approved for another host and a redirect led here, so
# the question reads as a hop the person was never shown and not as a fresh fetch.
fetch-redirected = redirected from { $from }, which is the host this fetch was approved for
# Said where the host is the metadata service of the machine this is running on, which is a host
# like any other to everything in between: it asks for no credential and hands out the ones of
# the role this machine runs as. A person shown the address alone has been shown a number.
fetch-authority-metadata =
    this is this machine's own metadata service: it asks nothing of whoever reaches it and
    answers with the credentials of the role this machine runs as.
fetch-explained =
    what comes back stays quarantined however you answer: the model can pass it to a
    processor or write it to a file, and cannot read it or be told what it says.
# Said where the URL contains a value registered under privateValues in the settings file.
fetch-private-value =
    this URL contains a value you registered as private, so you are asked each time, whatever
    you answered before.
fetch-yes = fetch it
fetch-no = don't
# The key at a fetch question that also keeps its host for the rest of the session.
fetch-session-key = all of this site this session
# Above the keys, what that key does besides this fetch.
fetch-session-explained = s: fetch this, and anything else from { $host }, without asking for the rest of this session
fetch-session-unseen = later pages are fetched without being shown, and it asks again once the model has read anything private


## Starting a language server

server-title = start a language server?
server-verb = Start
server-workspace = to index { $workspace }
server-build-tooling =
    this runs code from your project and its dependencies with your own access, the way
    building or testing the project does. it stays running for this session.
server-arguments = with { $arguments }
server-declared-unknown =
    you declared this server yourself, so what starting it runs is not known: it may run code
    from your project and its dependencies. it runs with your own access, and stays running for
    this session.
server-reads-only =
    it reads the project and stays running for this session. nothing is written to your
    project.
server-explained =
    what it reports stays on the same footing however you answer: a place in a file is
    shown, and the text at that place is quarantined unless you vouched for the file.
server-yes = start it
server-no = don't


## Approving a plan before it runs

plan-title = run this plan?
plan-verb = Run
plan-steps = { $count ->
    [one] { $count } step
   *[other] { $count } steps
    }
plan-goal = for { $task }
plan-explained =
    the whole program, decided before anything was read. nothing it reads can add a step,
    drop one, or send anything anywhere this plan does not already name.
plan-not-its-writes =
    approving the plan answers the calls to a server's tools it shows, and is not approving its
    writes. each write is still put to you as it comes up, as is a call something else asks
    about, such as a rule or a server's declaration.
plan-nothing-yet =
    nothing has been read or written yet, so declining leaves everything as it is.
plan-yes = run it
plan-no = don't

## Approving the calls a plan's apply step resolved to, as one list

apply-title = make these calls to { $server }?
apply-verb = Make
apply-calls = { $count ->
    [one] { $count } call to { $server }
   *[other] { $count } calls to { $server }
    }
apply-after = after call { $call }
apply-hidden = { $count ->
    [one] (and one character that draws as nothing)
   *[other] (and { $count } characters that draw as nothing)
    }
apply-dropped = { $count ->
    [one] one proposed row was dropped: it { $why }
   *[other] { $count } proposed rows were dropped: they { $why }
    }
apply-explained =
    an isolated processor proposed these calls from what was read. every value behind the bar
    came from that list or that processor, and is sent exactly as shown. nothing else is called.
apply-nothing-yet =
    none of them has been made, so declining leaves everything as it is.
apply-yes = make them all
apply-no = don't
# Where a question is a line on a terminal rather than a panel: what a yes looks like, and the one
# answer that approves. Any other line, and the end of the input, refuses. Shared by every question
# put in lines, so one affirmative covers them all.
line-answer = [y/N]
line-answer-yes = y
# The plan's own line, which names what saying yes runs.
plan-answer = run it? [y/N]


## Vouching for a quarantined file

vouch-title = let the model read this file?
vouch-verb = Trust
vouch-explained =
    the model cannot read this file, so it is working blind on it. Vouching lets it read
    this file for the rest of this session, here and in every later read.
vouch-rule = a yes trusts { $rule } and everything beneath it
vouch-nothing = (nothing of this file can be shown)
vouch-continues = (this is the beginning of the file, not all of it)
vouch-yes = trust it
vouch-no = leave it quarantined


## Reading a file that holds what looks like a credential

expose-title = let the model read a file holding a credential?
expose-verb = Send
expose-explained =
    the model may read this file, and what it reads goes to whoever performs inference.
    The scan found something in it that looks like a credential. Sending it discloses
    that value; declining keeps this file's text from the model and changes nothing else.
    An answer covers this file until the session ends or you change directory.
expose-found = what the scan found, without any of the value:
expose-yes = send it anyway
expose-no = keep it back


## Counting the things a session accumulates

count-rules = { $count ->
    [one] { $count } rule
   *[other] { $count } rules
    }
count-commands = { $count ->
    [one] { $count } command
   *[other] { $count } commands
    }
count-remembered = { $count ->
    [one] { $count } entry
   *[other] { $count } entries
    }
count-requested-paths = { $count ->
    [one] { $count } path
   *[other] { $count } paths
    }
count-reached-directories = { $count ->
    [one] { $count } directory
   *[other] { $count } directories
    }
count-reach-grants = { $count ->
    [one] { $count } grant
   *[other] { $count } grants
    }
count-tokens = { $count ->
    [one] { $count } token
   *[other] { $count } tokens
    }
# Thousands, already rounded to one place, because the exact figure is not the point at that size.
count-tokens-thousands = { $thousands }k tokens
# What separates a whole number from its fraction. English writes a point and much of Europe a
# comma, and the interface has one number in it that has a fraction at all.
number-decimal-separator = .


## What /status reports about the session

status-session = Session
status-session-untitled = untitled, nothing sent yet
status-session-id = Session id
status-directory = Directory
status-directory-trusted = trusted
status-directory-untrusted = not trusted, so every write is shown to you
status-directory-kept = remembered { $when }
status-directory-kept-note = later sessions started here trust it without asking
status-directory-kept-where = /forget-trust to be asked again; the answer is kept in { $path }
status-directory-kept-root-note = later sessions started here trust it without asking, because { $root } was remembered
status-also-open = Also open
status-added-directory = added with /add-dir
status-scratch = Scratch
status-scratch-note = this session's own to write in, removed when it ends
status-checkout = Checkout
status-checkout-note = { $id }, of commit { $commit }, made for delegate { $delegate }
status-model = Model
status-model-chosen = chosen with /model
status-model-chosen-project = chosen with /model project, for this project
status-model-chosen-session = chosen with /model session, for this session only
status-model-default = the configured default
status-model-definitions = the one { $definition } asks for
# Under the model line when the line gives the name the configuration chose and not what a request
# names, since an error from the service quotes the latter.
status-model-id = sent to the service as { $id }
status-agent = Agent
status-agent-every-turn = every turn is addressed to it, named with --agent
status-agent-by-setting = every turn is addressed to it, chosen by the agent setting
status-effort = Effort
status-effort-chosen = chosen with /effort
status-effort-chosen-project = chosen with /effort project, for this project
status-effort-chosen-this-session = chosen with /effort session, for this session only
status-effort-default = whatever the service does on its own
status-effort-not-read = chosen with /effort, but this model reads none
# The level shown is the one a ChatGPT session began with, which that account is sent for the whole
# session. The level chosen since is a level word or the word for the default.
status-effort-kept-for-account = the level this ChatGPT session began with; { $chosen } was chosen with /effort and applies from the next session
status-effort-kept-for-account-project = the level this ChatGPT session began with; { $chosen } was chosen with /effort project and applies from the next session
# The same where the level chosen was chosen with /effort session, which nothing records and which /clear
# carries into the next ChatGPT session.
status-effort-kept-for-account-this-session = the level this ChatGPT session began with; { $chosen } was chosen with /effort session, is not recorded and applies from /clear
status-theme = Theme
status-theme-chosen = chosen with /theme
status-served = Answered by
status-served-instead = served instead of { $asked }, which that turn asked for
status-endpoint = Endpoint
# Which tier the last turn actually ran on, not what this build was compiled knowing about.
status-premium-available = premium available, nothing sent yet
status-premium-in-use = premium, the premium key was sent
status-premium-not-spent = the premium key was not sent
status-no-subscription = no premium key configured
status-confinement = Confinement
# Beside the level, because the level alone reads as a boundary the session is inside. The level
# is what this platform can enforce over a process running code we did not write, and the session
# starts none of those.
status-confinement-nothing-confined = this session confines nothing
# Where the session started MCP servers, the level is in force over them and over nothing else.
status-confinement-servers = this session confines the MCP servers it started, and nothing else it runs
# The mode and what chose it: the flag, the file or `/sandbox`, which no other row says.
status-sandbox-mode = Sandbox mode
status-mcp-servers = MCP servers
status-mcp-servers-none = none
# How one started server's tools stand. A list nobody has read yet is put to the person at the
# start of the next turn, and none of its tools is offered to the model until they say yes.
status-mcp-servers-unread = { $alias }: its tools are put to you before the next turn plans
status-mcp-servers-unread-manifest = { $alias }: its tools are put to you before a manifest run plans; turns do not offer them
status-mcp-servers-tools =
    { $count ->
        [one] { $alias }: one tool offered to the model
       *[other] { $alias }: { $count } tools offered to the model
    }
status-mcp-servers-declined = { $alias }: no tool offered, as you answered
# The heading of what one started local server's confinement grants, then a line each for the
# network, subprocesses and where it starts, and one for each path its backend was handed. Each
# path's label is what the server may do at it.
status-server-policy = Server policy
status-server-policy-egress = egress
status-server-policy-egress-closed = none
status-server-policy-egress-loopback = this machine only
status-server-policy-egress-open = any address
status-server-policy-egress-hosts = only through the allowed-hosts proxy
status-server-policy-subprocesses = subprocesses
status-server-policy-subprocesses-allowed = allowed
status-server-policy-subprocesses-refused = refused
status-server-policy-starts-in = starts in
# macOS refuses a write to a protected name beneath a write row (.git, .bravebot, .husky, .gitmodules, .gitconfig, .pre-commit-config.yaml), so a row labelled write does not reach one.
status-server-policy-git = protected names
status-server-policy-git-held-back = not written under a write row
status-server-policy-read = read
status-server-policy-write = write
status-server-policy-read-write = read, write
# The paths that were wanted and are not rows, because this platform grants no path that is not on
# disk and these are not. The paths follow, one to a line.
status-server-policy-left-out = left out
status-server-policy-left-out-reason = not on disk, and this platform grants no path that is not
# What /status says of a server running in an OpenShell sandbox, under its name.
status-server-openshell = sandbox
status-server-openshell-sandbox = OpenShell { $name }, made from { $image }
status-server-openshell-hosts = only { $hosts }
status-server-openshell-image-only = its image only, nothing of this machine
status-server-openshell-offered = tools offered to
status-server-openshell-manifest-runs = manifest runs only
status-loop = Loop
status-loop-numbered = Loop { $number }
status-loop-every = every { $every }
status-loop-self-paced = paced by each turn
status-loop-next = next in { $next }
status-loop-running = running now
status-loop-unpaced = waiting for the turn to say when
status-loop-once = once
status-after = After
status-after-numbered = After { $number }
status-goal = Goal
status-goal-paused = paused, /goal resume arms it
status-goal-usage = { $note } · { $elapsed } · { $tokens }
status-watch = Watch { $number }
status-watch-armed-by = armed by turn { $turn } · { $left } left
status-watch-armed-by-you = armed by you · { $left } left
# One line per background job of the last turn. The name is the driver's.
status-job = Background { $name }
status-job-of-delegate = Background { $name } of delegate { $number }
status-job-note = { $standing } · { $origin }
status-job-moved = moved from the foreground after { $after }
status-job-started = started in the background
status-goal-rounds = { $rounds ->
    [one] sent back { $rounds } time, { $left } left
   *[other] sent back { $rounds } times, { $left } left
    }
# Drawn only where a mode other than asking is in force. Asking is the ordinary state and needs no
# line: a panel reporting "permissions: enforced" on every session teaches people to skim past the
# one that says otherwise.
status-permissions = Permissions
status-permissions-cycle = shift-tab to change
status-programs-write = Programs write
status-programs-write-anywhere = anywhere a request_path would be granted
status-programs-write-except = not a credential location, your denyWrite paths, or a new entry in your home directory or beside a credential location
# Said only where auto-vetting is on. The file is named because that is where the answer is kept
# and where it is undone; nothing in the interface turns it back off.
status-vetting = Vetting
status-vetting-auto = a check that finds nothing reads content to the model without asking
status-vetting-where = kept in ~/.bravebot/vetting
# Reported in /status for a session that opened with quarantine turned off, and for no other. The
# line names where the person turns it back on.
status-quarantine = Quarantine
status-quarantine-off = off: nothing is vetted and no trust boundary applies in this session
status-quarantine-where = this session was started with quarantine off by the quarantine setting (quarantine.enabled) in ~/.bravebot/settings.json or by --dangerously-disable-quarantine
# Said only where the network for the programs a command starts is closed. The note says who closed
# it, since that decides how it is opened again.
status-network = Programs' network
status-network-closed = closed, except for steps that fetch or reach a remote
status-network-by-default = closed by default
status-network-by-flag = closed by --run-network
status-network-by-settings = closed by run.network in { $path }
status-network-by-a-setting = closed by run.network in a settings file
status-network-pinned = pinned closed by { $path } and not changeable by a flag or a settings file
status-network-pinned-by-policy = pinned closed by the managed settings and not changeable by a flag or a settings file
# Said only under sandbox mode workspace-write, where the kernel leaves every unix socket that has a path
# open to the programs a command starts. The note says why, and what strict and read-only do there.
status-path-sockets = Programs' unix sockets
status-path-sockets-reachable = every one with a path is reachable: D-Bus, SSH_AUTH_SOCK, docker.sock
status-path-sockets-why = Landlock here is below ABI 9 (Linux 7.1), and strict and read-only refuse programs
# Said only where one of the four sandbox.filesystem lists has an entry. The note names the files.
status-sandbox-filesystem = Filesystem rules
status-sandbox-filesystem-counts = { $allow_read } allowRead, { $deny_read } denyRead, { $allow_write } allowWrite, { $deny_write } denyWrite
status-sandbox-filesystem-files = from { $files }
status-sandbox-filesystem-flags = the command line
status-hosts = Allowed hosts
status-hosts-counts = { $allowed } allowed, { $denied } denied
status-hosts-files = from { $files }; a host no entry covers is refused
status-hosts-managed = the managed settings
status-hosts-refused = a host no entry covers is refused
status-hosts-files-ask = from { $files }; a host no entry covers is asked about
status-hosts-asked = a host no entry covers is asked about
status-this-session = This session
# Where a session's wall clock went. Four figures, because the whole is unactionable: a session
# that took an hour on the model, an hour on subprocesses, and an hour waiting for its user to
# answer a prompt are three different problems with the same total.
status-time = Time
status-time-inference = on the model
status-time-tools = running tools
status-time-stalled = waiting on you
# Held outside the file-authority boundary while another call, or a delegate, had it. Durations
# only. Counted apart from the tool figure so a slow tool and a queue for the boundary are not the
# same number.
status-time-file-wait = waiting on file access
# The row above split by which of four tools the wait was inside, read by #3727 (FILEWAIT-1).
# Shown only where the row above is: a part of it, not a fifth figure beside it. A wait a capture
# named no tool for, or named one other than these four, is in the row above and in none of these.
status-time-file-wait-read-file = reading a file
status-time-file-wait-search = searching
status-time-file-wait-run = running a command
status-time-file-wait-write-file = writing a file
# The remainder, with its share of the whole so the reader need not divide it. A turn that
# delegated reads delegate work that was not a model request here, so a large share is a reason to
# look at what the delegates ran.
status-time-overhead = unaccounted for, { $percent }% of the time
# How much of the last turn's prompt the service did not have to read. Two figures because they are
# priced differently: a read is a fraction of what a fresh token costs and a write is above it, so a
# breakpoint on a prefix nothing reads back is a loss that only the second figure shows.
# The label says which turn because the counts above it are the whole session's, and a reader who
# took this for a session total would divide it by them and conclude the wrong rate.
status-cache = Prompt cache, last turn
status-cache-read = served from the cache
status-cache-written = written to it for the next turn
# The lifetime the settings ask the service to keep a cached prefix for. It is the setting and not a
# measurement: no reply says how long a service actually kept anything, and a model that refuses the
# field is sent the request without it.
status-cache-lifetime = lifetime asked of the service
status-cache-lifetime-five-minutes = 5 minutes
status-cache-lifetime-one-hour = 1 hour
status-cache-lifetime-service-default = 1 hour for the tools and system prompt, the service's own for the conversation
# Shown in place of the figures when the model has refused the cache breakpoints on two requests, so
# that requests to it carry none and the whole prompt is read at the full rate every turn. Nothing
# else says so: a prompt that is not cached draws no figure.
status-cache-given-up = off for this model, which refused it
# The service tier a Bedrock entry asks for (options.serviceTier), on its own row of /status.
status-service-tier = Service tier
# Said once, at the end of the turn that learned the service refused the tier (options.serviceTier).
# The request without it was answered, so nothing else on the turn says the tier is not in force.
session-service-tier-refused = the service refused the service tier (options.serviceTier) for this model, so requests carry none until bravebot restarts
# The same row where the service refused the tier. Requests to the model carry none until bravebot
# restarts, so the tier named is the one that was asked for and not the one in use.
status-service-tier-refused = { $tier }, refused by the service, so requests carry none
# The latest turn's cache read as a share of its prompt tokens, on the footer.
hint-cache-hit-rate = cache { $rate }%
status-trust = Trust
status-nothing-vouched-for = nothing vouched for
status-held-by-the-turn = held by the running turn, shown once it ends
status-trusted = trusted
status-untrusted = untrusted
status-programs = Programs
status-every-run-is-asked = every run is put to you
status-nothing-vouched-this-session = nothing vouched for this session; the lines below run unasked
status-trusted-commands = Trusted commands
status-trusted-commands-note = run unasked, and their output is trusted
status-command-in = in { $directory }
scope-read-pull-requests-and-issues = Read pull requests and issues in { $repository }
scope-read-runs-and-releases = Read runs and releases in { $repository }
scope-triage-pull-requests-and-issues = Close and reopen pull requests and issues in { $repository }
status-remembered = Remembered lines
status-remembered-note = run unasked in this directory, and their output stays quarantined
status-remembered-this-session = remembered in this session
status-remembered-earlier = remembered in an earlier session
status-remembered-where = delete a line from { $path } to be asked again
status-reach = Remembered reach
status-reached-directories = Directories reached
status-reached-directories-note = bypass mode lets the file tools reach these without opening them; they are not trusted, and leaving bypass ends it
status-requested-paths = Requested paths
status-requested-paths-note = programs this session starts may reach these; the directories are not trusted. /reach paths remove <number> ends one
status-reach-note = added to the plan of the command each names; /reach remove <number> forgets one
status-remembered-and-more = { $count ->
    [one] … and 1 more, { $earlier } of them from an earlier session
   *[other] … and { $count } more, { $earlier } of them from an earlier session
    }

# Which deployment is being talked to. Left as they are where a language borrows the English
# abbreviation, which is common for these four.
environment-local = local
environment-dev = dev
environment-prod = prod
environment-custom = custom


## What /cost reports about each turn

# One turn's share of the session, so the turn that ran away is the one that stands out. A figure
# in tokens alone leaves the reader to divide it by the total themselves, and the whole reason to
# ask is that one row is unlike the others.
cost-share = { $percent }%
cost-turn = Turn { $number }
# What an aside or a run asked for before any prompt was sent. It is in the session total either
# way, so it is shown rather than dropped, and it is not a turn, so it does not borrow a turn's
# number.
cost-before-the-first-turn = Before turn 1
cost-nothing-spent = nothing spent yet
session-limit-none = this session has no spend limit
session-limit-in-force = the session limit is { $limit } { $unit }, and { $spent } are spent
session-limit-set = the session limit is { $limit } { $unit }, and { $spent } are spent
session-limit-set-below-spent = the session limit is { $limit } { $unit }, and { $spent } are already spent, so the next request asks whether to go on
session-limit-cleared = the session has no spend limit
session-limit-unknown = { $figure } is not a limit. Use a whole number, with k or m after it for thousands or millions, and credits after that to count premium requests instead of tokens, or off to remove the limit
request-none-yet = No request has been sent to the model in this session yet.
# What /context reports. The section names are fixed words, and none is read from a file or a result.
context-not-measured = The context has not been measured yet, so there is no breakdown.
context-compacted = The conversation was compacted after the last request was measured, so that breakdown no longer describes it. The next request measures it again.
context-no-request = The context has been measured, but this session has sent no request of its own to break down yet.
context-total = Last request
context-approximate = shares of the bytes sent, scaled to the measured total
context-section-system = System prompt
context-section-instructions = Instruction files
context-section-skills = Skills
context-section-tools = Tool definitions
context-section-typed = What you typed
context-section-planner = What the planner wrote
context-section-results = Tool results
context-section-other = Other messages
# The first row of the view /request opens. The words below it are the request as it went.
request-title = The last request sent to { $model }, read from the request itself
request-tools = Tools offered: { $names }
request-no-tools = Tools offered: none
request-instruction-files = Instruction files loaded: { $files }
request-no-instruction-files = Instruction files loaded: none
request-instruction-file = { $path } ({ $bytes } bytes)
request-trusted = { $what } (trusted)
request-bytes-mark = [a picture or file, sent as bytes]
request-label-typed = typed
request-label-typed-with-files = typed, with dropped files
request-label-typed-with-sessions = typed, with named sessions
request-label-driver = driver
request-label-voice-task = voice model, from audio, confirmed by the person
request-label-planner = planner
request-label-trusted-file = trusted file { $path }
request-label-setting = setting
request-label-released = released: { $from }
request-label-vetted = vetted { $token }
request-label-summary = summary
request-label-unrecorded = unrecorded
# What the total holds that no turn's figure accounts for. A record written before turns were
# charged separately keeps the whole of it here, and a session resumed from one keeps the part it
# spent before the resume. Reported as a figure rather than left out, because the rows are read
# against the total on the first line and a remainder nobody names reads as an arithmetic fault.
cost-unattributed = not recorded against any turn
# One row per service and model the session sent planner requests to, listed after the turns. The
# names are the ones the person configured. The figures are what the requests measured, and the
# turn rows and the total above are not taken from them.
cost-served-label = { $provider } · { $model }
cost-served-requests = { $count ->
    [one] { $count } request
   *[other] { $count } requests
    }
cost-served-split = { $input } sent, { $output } written
# The label of the line `/cost` adds when the session has cache misses: the sentence beside it says
# how many had no cause the program can name. Absent when there are none.
cost-cache-misses = Cache misses
# One row for each purpose the session's tokens were spent on, after the turn rows. The figures are
# the turns that have ended, and they add up to the session total beside them except for the row
# below that says what no purpose accounts for.
cost-purpose-planner = Planner
cost-purpose-compaction = Compaction
cost-purpose-processor = Processors
cost-purpose-check = Content checks
cost-purpose-server = Server tool checks
cost-purpose-delegate = Delegates
cost-purpose-advisor = Advisors
cost-purpose-image = Images
cost-purpose-manifest = Manifest runs
cost-purpose-goal = Goal checks
cost-purpose-side = Side requests
# The note on the row of tokens no purpose accounts for: a session resumed from a record written
# before purposes were kept holds its earlier tokens here, and so does any other tokens a record does
# not split.
cost-purpose-unsplit = not split by purpose
# The label of the line `/cost` adds when a service stated what its replies cost. The figure is what
# the services said and it is never added to the token figures, a limit or a budget.
cost-reported = Reported cost
# $amounts is the amounts joined, one for each currency, and $count is how many replies stated a
# cost. Replies that stated none are not in it, so it can be less than what the session spent.
cost-reported-amounts = { $count ->
    [one] { $amounts } from 1 reply that stated a cost, so it may be less than the bill
   *[other] { $amounts } from { $count } replies that stated a cost, so it may be less than the bill
    }
cost-reported-credits = { $amount } credits
cost-reported-usd = ${ $amount }


## The indicator drawn while a turn runs

# How long the turn has been going. No hours: a turn that ran that long has gone wrong, and
# `73m 04s` says so more plainly than `1h 13m`.
elapsed-seconds = { $seconds }s
elapsed-minutes = { $minutes }m { $seconds }s
# Beside a figure already labelled in tokens, so the unit is not repeated.
indicator-tokens-read = ↓ { $tokens } tokens
indicator-tokens-written = ↑ { $tokens }
# Said while the model writes a tool call, before the call runs or has a line of its own. The
# word is the one that line will start with ("Write", "Run"), so the two read as the same call.
indicator-composing = Preparing a call: { $call }
# Said while a confined check reads quarantined content, before any of it may be read. The count
# is what the check was given, which is the one thing that predicts how long it will take. Not a
# word about what it decided: that reaches a person on the prompt and nothing else.
indicator-checking = { $lines ->
    [one] Checking { $lines } line
   *[other] Checking { $lines } lines
    }
# Said while the turn waits for a delegate to finish and has nothing to ask the model until its
# report arrives. The argument is the delegate's number, such as d1.
indicator-waiting-on-delegate = Waiting on { $delegate }
# Said while a request that failed in transit waits to be sent again. The first figure is the time
# until the next attempt and the second, where the request is retried for a stated length of time,
# the time until it is given up on. Both are the driver's own counts and timers.
indicator-reconnecting-in = Reconnecting, next try in { $wait }
indicator-reconnecting-until = Reconnecting, next try in { $wait }, giving up in { $left }
# Said while a hook holds the turn open. The moment is the word the hooks file spells it with and
# the program is the first word of the command the person wrote there: nothing the hook printed.
indicator-hook = Running hook: { $program } ({ $moment })
# The same, over a picture or a PDF, which has no lines to count.
indicator-checking-picture = Checking a picture
indicator-checking-pdf = Checking a PDF
# Said while a /btw question asked with no turn running waits for its answer, which is the only thing
# the session is doing and would otherwise be called by the turn's own word.
indicator-answering = Answering your /btw question
# Said while a turn is being stopped, from the press that asks for it until the turn ends. The turn
# ends once its worker and every delegate it started have returned, which can take seconds, and a
# screen still saying what it said before the press reads as a press nobody heard.
indicator-stopping = Stopping
# The same, while delegates the turn started are still running, since the turn ends only when they
# have returned. The count is the delegates that have not, which is what the wait is for.
indicator-stopping-delegates = { $count ->
    [one] Stopping, waiting on { $count } delegate
   *[other] Stopping, waiting on { $count } delegates
    }
# Abbreviated counts, already rounded to one place.
tokens-thousands = { $thousands }k
tokens-millions = { $millions }M
# Said once a turn is over, because the end of one used to be announced by the indicator
# disappearing, and an announcement made by something vanishing is one nobody reads.
turn-done = turn { $turn } done
turn-failed = turn { $turn } failed
# The text of the terminal notice written when a turn ended or a question is waiting while the
# terminal was left. Fixed: it never carries a command, a path or any part of a reply.
notice-turn-finished = bravebot: turn finished
notice-waiting = bravebot: waiting for an answer
# What herdr shows beside a session that is waiting on the person. Fixed, like the notice above.
herdr-waiting = waiting for an answer
# Said of a turn the person stopped themselves, which is neither of the above.
turn-cancelled = turn { $turn } cancelled


## Picking up a session that ran somewhere, or on something, else

session-reopen-failed = could not reopen { $directory }: { $problem }
# The reason given when a directory name is a network or device path, which is refused from its text
# before the file system is asked about it. Shown after the name, in a message that says the
# directory was not added, opened or moved to.
session-directory-network-path = is a network or device path, which is not opened
# The reason given when a name a session added now leads to a different directory than the one it
# added, or the record holds no identity to compare. The directory is not opened and gets no row.
session-reopen-not-the-recorded-directory = it no longer leads to the directory this session added, so it was not opened
session-checkout-not-restored =
    { $count ->
        [one] checkout { $ids } was kept by this session but is not where it was made, so it is not listed
       *[other] checkouts { $ids } were kept by this session but are not where they were made, so they are not listed
    }
session-branch-moved = this session ran on { $was }; this checkout is on { $now }
session-branch-gone = this session ran on { $was }; this checkout is not on a branch
session-branch-new = this session ran on no branch; this checkout is on { $now }
session-build-differs = that session ran on bravebot { $was }; this is { $now }
session-front-differs = that session was written in { $was }; this is { $now }
session-front-terminal = the terminal
session-front-desktop = the desktop app


## Themes

theme-follows-terminal = follows your terminal, light or dark


## Answering a question the agent asked

ask-title = the agent is asking
ask-title-numbered = the agent is asking ({ $at } of { $total })
ask-own-words = Answer in my own words
ask-more-options = … { $count } more, use the arrow keys
ask-more-question = { $count ->
    [one] … { $count } more line below, use PgUp/PgDn
   *[other] … { $count } more lines below, use PgUp/PgDn
    }
ask-question-end = { $count ->
    [one] … end, { $count } line above, use PgUp
   *[other] … end, { $count } lines above, use PgUp
    }
ask-key-move = move
ask-key-scroll = more
ask-key-pick-any = pick any
ask-key-pick-one = pick
ask-key-answer = answer
ask-key-skip = skip
ask-key-skip-question = skip the question
ask-key-back-to-options = back to the options
ask-key-back = back
ask-key-cancel-form = cancel the form
ask-key-send = send
ask-key-change = change an answer
ask-review-title = review your answers
ask-review-heading = Nothing has been sent yet.
ask-review-skipped = (skipped)
# Said under the call once the questions are settled, one block per question the person was put: the
# question, then what became of it (ASK-13).
ask-settled-heading = { $tag }: { $question }
ask-settled-chose = chose: { $labels }
ask-settled-typed = answered: { $words }
ask-settled-skipped = skipped
ask-settled-closed = closed on the clock


## Handing the line to an editor

editor-none-configured = no editor found: set $VISUAL or $EDITOR to the one you want
editor-scratch-unusable = the file to edit could not be used: { $problem }
editor-named-but-missing =
    '{ $command }' was not found, and $VISUAL or $EDITOR names it, so nothing else was tried
editor-exited-badly = { $editor } exited with status { $code }, so what you had is unchanged
editor-was-stopped = { $editor } was stopped before it finished, so what you had is unchanged
# The editor a file was opened in, which the file is the person's own and may have been saved.
editor-file-exited-badly = { $editor } exited with status { $code }
editor-file-was-stopped = { $editor } was stopped before it finished
editor-would-not-start = { $editor } would not start: { $problem }


## The transcript

input-placeholder = Ask Brave Bot to do anything
quarantined-heading = untrusted · { $origin } · { $label }
transcript-more-lines = { $count ->
    [one] … { $count } more line
   *[other] … { $count } more lines
    }
transcript-earlier-lines = { $count ->
    [one] … { $count } earlier line
   *[other] … { $count } earlier lines
    }
# Said under output a program coloured: how many colour codes were taken out of the text and not
# drawn, so that a person can still tell they were there.
colour-codes-not-drawn = { $count ->
    [one] { $count } colour code not drawn
   *[other] { $count } colour codes not drawn
    }
transcript-unchanged = { $count ->
    [one] … { $count } unchanged line
   *[other] … { $count } unchanged lines
    }
# Said after what a finished call produced, where the call ran a model of its own inside itself: a
# confined check over quarantined content, or a processor's own round. How long it waited there and
# nothing about what came back. Without it a call that was slow because a model was slow reads as a
# slow program, and the figure that tells them apart was already measured.
transcript-waited = { $elapsed } at the model


## Reading back through the transcript

scroller-title = scroller
scroller-key-line = line up/down
scroller-key-half-page = half page   (also u / d)
scroller-key-full-page = full page   (also ctrl-f / ctrl-b)
scroller-key-ends = top / bottom   (also home / end)
scroller-key-prompts = previous / next prompt
scroller-key-search = search, next/previous match
scroller-key-count = a count first goes that many times as far
scroller-key-search-run = run it / delete, then abandon
scroller-key-expand = expand or collapse a call's result
scroller-key-editor = open the transcript in $EDITOR
scroller-key-delegates = open the delegates' views
scroller-key-this-list = this list
scroller-key-close = close the scroller   (also ctrl-c)
scroller-key-close-list = close this list
scroller-searching = enter to search  ·  esc to abandon
scroller-no-matches = no matches
scroller-match-of = { $at } of { $total }
scroller-search-keys = n next  ·  N previous  ·  esc clears  ·  q closes
scroller-rows-below = { $count ->
    [one] { $count } row below
   *[other] { $count } rows below
    }
scroller-footer = scroller
scroller-footer-keys = q closes  ·  ? keys
scroller-footer-search = / search


## Watching what a delegate is doing

# The footer of one delegate's own view. The kind and the number are the driver's words for it,
# never anything the model wrote.
watching-footer = { $kind } delegate { $number }
watching-footer-job = background { $name }
watching-working = working
watching-stopping = stopping
watching-answered = answered
watching-failed = did not finish
watching-position = { $at } of { $total }
watching-keys = q closes  ·  n / p another delegate
watching-keys-one = q closes
watching-keys-back = q goes back  ·  n / p another delegate
watching-keys-stop = x stops it  ·  i guides it
watching-guidance = Guide · Enter sends · Esc cancels
watching-guidance-full = Inbox full · Enter retries
watching-guidance-limit = Line full · Backspace to edit
watching-guidance-ended = Delegate ended · Esc closes
watching-guidance-unread = Unread guidance:
watching-back = ‹ back
watching-nothing-yet = nothing yet
board-title = Swarm board
board-target = { $running } running · target { $target }
board-hold = new starts on hold
board-target-keys = 0–64 Enter set target · 0 hold
board-target-entry = Target: { $digits }  ·  0–64 Enter apply  ·  0 hold  ·  Backspace edit  ·  Esc close
board-release-report = Report the outcome of the released board tasks.
board-hint = { $chord } board
board-keys = ↑↓ scroll  ·  PgUp/PgDn page  ·  Esc close
board-waiting = Waiting
board-running = Running
board-finished = Finished
board-failed = Failed
board-stopped = Stopped
board-delegate = delegate { $id }
board-elapsed = { $seconds }s
board-slot = ready, waiting for a delegate slot
board-dependencies = waiting for { $ids }
board-paths = Blocked paths
board-retry-key = r select retry
board-retry-next = r next task  ·  ↓ scroll  ·  Esc cancel
board-retry-confirm = y retry  ·  r next task  ·  Esc cancel
board-retry-question = Start a fresh attempt for { $id } ({ $status }) on this board?
board-retry-warning = Earlier writes or external actions may already have taken effect and could be repeated.
board-retry-affected = Waiting on this task: { $ids }
board-retry-none = No tasks are waiting on this task.
board-retry-history = Previous attempts: { $statuses }
board-retry-report = Report the outcome of the board retry for { $id } and its dependents.
board-retry-unavailable = This attempt is no longer available to retry.

# The list of every delegate this turn has spawned, with the session above them.
watching-list-title = delegates
# The list of what commands printed, opened by /outputs and its chord and not by the watch key.
watching-outputs-title = command output
watching-list-keys = up / down moves  ·  enter opens  ·  q closes
# The first row of the list: the conversation the delegates were spawned from.
watching-list-session = session
watching-list-session-detail = back to the conversation
watching-calls = { $count ->
    [one] { $count } call
   *[other] { $count } calls
    }
# Said on the bottom line once the agents list has anything to open, which is the one row that
# outlasts the turn that drew it. The count is there because a key with nothing behind it is not
# worth pressing. It counts the asides and the delegates, which the key opens, and nothing a
# command printed: those have their own clause below.
watching-hint = { $chord } { $count } to open
# The same line's clause for what commands printed, said while there is any. The chord and the
# slash command both open them, and the count is of what they open.
outputs-hint = { $chord } or { $command } { $count } to open
# Left in the transcript by /outputs when no command has run.
outputs-none = no command has run in this session, so there is no output to open
# Said on the bottom line for as long as a command the turn is waiting on can be moved, and gone
# the moment it ends or is moved. Short, because it shares the line with everything else there.
background-hint = { $chord } to background
# Said on the bottom line while the info panel is closed and the terminal is wide enough for it.
panel-hint = { $chord } info
# The info panel's last row.
panel-hide = { $chord } hide panel
# Left in the transcript when the info panel's key is pressed on a terminal too narrow for it.
panel-too-narrow = The info panel needs a terminal at least { $columns } columns wide.
# Usage note left in the transcript when /panel is given an argument it does not recognize.
panel-command-takes = /panel takes no arguments to toggle, `width <columns>`, `width reset`, or `task <number>`.
# Left in the transcript when /panel task <n> is run with no plan in the session.
panel-task-no-plan = There is no plan in this session.
# Left in the transcript when /panel task <n> names a task number outside the current plan.
panel-task-out-of-range = { $count ->
    [one] Task { $number } is out of range (the plan has 1 task).
   *[other] Task { $number } is out of range (the plan has { $count } tasks).
    }
# Left in the transcript when /panel task <n> names a task that is not finished.
panel-task-not-done = Task { $number } is not finished, so it has no folded detail to open.
# Left in the transcript when /panel task <n> is run while the Plan section is turned off in /sidebar.
panel-task-plan-hidden = The Plan section is turned off in /sidebar, so there is nothing to open.
# Left in the transcript when /panel task <n> names a finished task that the info panel has no room to draw, because the tasks still to do fill the Plan section.
panel-task-no-room = The info panel has no room to draw task { $number }, because the tasks still to do fill the Plan section. Make the terminal taller to open it.
# Left in the transcript by the first /caffeinate, which turns nothing on.
caffeinate-explained =
    /caffeinate keeps the computer from going to sleep while a turn runs or a loop waits for its
    next tick, and lets it sleep again once nothing is pending. The display can still turn off and
    the screen can still lock, but the machine keeps running, with your credentials on it, while
    you are away. Turn it on only where your device policy allows that. Type /caffeinate again to
    turn it on.
# Left in the transcript when /caffeinate turns on, and when it turns off.
caffeinate-on = the computer is kept awake while a turn runs or a loop waits
caffeinate-off = the computer may sleep again
# Left in the transcript when /thinking turns on, and when it turns off.
thinking-on = the model's thinking is shown as it arrives, for this session only
thinking-off = the model's thinking is hidden
# The heading over the model's thinking while it arrives.
transcript-thinking = thinking
transcript-copy-block = copy
# Left in the transcript when the program that holds off sleep would not start, which turns
# /caffeinate off.
caffeinate-unavailable = /caffeinate is unavailable: `{ $program }` could not be started ({ $reason })
# Left in the transcript when that program exited by itself, which turns /caffeinate off.
caffeinate-ended = /caffeinate is off: `{ $program }` stopped holding the computer awake
# What /lsp says where no language server has started, and where some have: a line, then one
# line for each.
lsp-none-started = No language server has started in this session. One starts the first time the model asks about a file it has a server for, after you approve it.
lsp-started = { $count ->
    [one] 1 language server has started in this session:
   *[other] { $count } language servers have started in this session:
    }
lsp-server-running = { $program }: runs with your own access until this session ends
# What /issues and /prs print above the list, and the one line they print when the session has met none.
references-heading-issues = { $count ->
    [one] 1 issue named in this session:
   *[other] { $count } issues named in this session:
    }
references-heading-prs = { $count ->
    [one] 1 pull request named in this session:
   *[other] { $count } pull requests named in this session:
    }
references-none-issues = No issue has been named in this session yet.
references-none-prs = No pull request has been named in this session yet.
# What /open says: a line, then a line for each link of the latest reply that has any, numbered as a
# number given back to /open names it. A link is as it was drawn, which is text the assistant wrote.
open-listed = { $count ->
    [one] 1 link in the latest reply that has one:
   *[other] { $count } links in the latest reply that has any:
    }
open-item = { $number }. { $link }
# Said after the last link /open lists, where the reply has more than it lists.
open-more = { $count ->
    [one] and 1 more, which no number opens: type it after /open
   *[other] and { $count } more, which no number opens: type one after /open
    }
open-none = No reply has a web address or a file path in it
# What /open <number> says where it has no list to read the number against, which is no list made
# since the session began, since /clear, or since another turn began, and where the number is not
# one of the list's.
open-list-first = list the links with /open first, then open one by its number
open-no-such =
    { $links ->
        [0] there is no link { $number }; the last list had none
        [one] there is no link { $number }; the last list had 1 link
       *[other] there is no link { $number }; the last list had { $links } links
    }
# A file is shown at the end of the transcript, which a running turn or command is writing.
open-not-while-working =
    a file is shown when nothing is running, since its lines go at the end of the transcript, where
    the work is writing; type it again then
# What /open edit <number> says where the number names an address, and where an editor would take
# the terminal that work is drawing on.
open-edit-an-address = an address opens in the browser, not in an editor: use /open <number>
open-edit-not-while-working =
    an editor takes the terminal, which the work that is running is drawing on; type it again when
    nothing is running
# What /open says where it was given text with :// in it that is not an address it opens.
open-not-an-address =
    that is not an address to open: only a web address with a host, as http or https and in plain
    ASCII, opens
# What /open says it takes, for `edit` with nothing after it.
open-takes =
    /open lists the links in the latest reply, /open <number>, /open <address> or /open <path>
    opens one, and /open edit <number> or /open edit <path> opens a file in your editor
# The info panel's section headings.
panel-session = Session
panel-worktree = Worktree
panel-model = Model
panel-sandbox = Sandbox
panel-goal = Goal
panel-goal-paused = paused
panel-context = Context
panel-language-servers = Language servers
panel-mcp-servers = MCP servers
panel-plan = Plan
panel-pull-requests = Pull requests
panel-issues = Issues
# The last row of a section of the info panel that was cut to the room: how many rows it left out.
panel-more-references = +{ $count } more
# Left in the transcript when a click on the session's name in the info panel finds the line in
# use, so /rename was not put in it.
panel-rename-line-in-use = The line is in use, so the session's name was not put in it. Clear the line and click the name again, or type /rename.
# Under the model in the info panel where it was picked with /model session or /model project,
# and under the effort level where it was chosen with /effort session or /effort project.
panel-model-this-project = this project
panel-model-this-session = this session only
# The reasoning effort and the session's token total in the info panel, one to a row.
panel-effort = effort { $level }
panel-spent = { $tokens } this session
# The last turn's cache figures in the info panel, one to a row and never added together.
panel-cache-read = cache read { $tokens }
panel-cache-written = cache written { $tokens }
# The model in force refused the cache breakpoints twice, so its prompt is read in full each turn.
panel-cache-given-up = cache off, model refused it
# Where the info panel has no room for the whole plan, a row after the rows it draws says how many
# rows of each kind it left out. A kind with none is not named, and the rows still to do come first.
# The forms of the other two are the same in English and differ in other languages.
panel-hidden-to-do = +{ $count } to do
# Rows marked waiting are open but their next step is not the planner's, so they are counted apart
# from the rows still to do.
panel-hidden-waiting = +{ $count } waiting
panel-hidden-done = { $count ->
    [one] +{ $count } done
   *[other] +{ $count } done
    }
panel-hidden-cancelled = { $count ->
    [one] +{ $count } cancelled
   *[other] +{ $count } cancelled
    }
# The info panel's plan names the key that prints it whole, as its last row names the key that hides the panel.
panel-todos = { $chord } whole plan
# What the `?` list says the key that prints the whole plan does, after the key.
shortcut-todos = print the whole plan
# What /todos puts in the transcript above the plan it prints, and what it says where there is none.
todos-heading = plan: { $done } of { $total } done
# The same where some of its tasks were cancelled, which are counted apart from the done ones.
todos-heading-cancelled = plan: { $done } of { $total } done, { $cancelled } cancelled
todos-none = there is no plan in this session yet
# The line a turn ends with when the session's open loops changed (OPEN-3): each kind with its
# count, grouped by whose move it is. Names no file, command or task text.
open-loops-line = open: { $groups }
open-loops-nothing = open: nothing
open-loops-planner = { $items } (planner)
open-loops-person = { $items } (you)
open-loops-unbuilt = changes not built
open-loops-failed = the last command failed
open-loops-todos = { $count ->
    [one] { $count } todo
   *[other] { $count } todos
    }
open-loops-checkouts = { $count ->
    [one] { $count } kept checkout
   *[other] { $count } kept checkouts
    }
open-loops-uncommitted = { $count ->
    [one] { $count } file not committed
   *[other] { $count } files not committed
    }
open-loops-goal = a stopped goal
open-loops-jobs = { $count ->
    [one] { $count } job running
   *[other] { $count } jobs running
    }
# The same counts as one sentence, which the desktop window shows above a resumed session's
# transcript (OPEN-6). The planner's kinds come first with no owner named, then the person's.
open-loops-left-open = Left open from earlier: { $groups }.
open-loops-left-open-person = { $items }, for you to act on
# What /unfinished says, to the person only (OPEN-5).
unfinished-nothing = nothing is open
unfinished-unbuilt = changes not built, in the files written since the last command:
unfinished-failed = the last command failed: { $command } ({ $outcome })
unfinished-todos = { $count ->
    [one] { $count } todo is open:
   *[other] { $count } todos are open:
    }
unfinished-checkout = checkout { $id } is kept at { $path }: /checkouts apply { $id } brings it back, /checkouts remove { $id } removes it
unfinished-uncommitted = { $count ->
    [one] { $count } file this session wrote is not committed:
   *[other] { $count } files this session wrote are not committed:
    }
unfinished-goal-paused = the goal is paused: { $condition }. /goal resume judges turns against it again
unfinished-goal-stalled = the goal stopped sending the work back: { $condition }. Your next prompt is judged against it
unfinished-job = { $name } is still running, for { $seconds }s
# The status each task of a printed plan carries beside its mark.
todos-status-pending = pending
todos-status-active = in progress
todos-status-waiting = waiting
todos-status-done = completed
todos-status-cancelled = cancelled

# The files state of the info panel, which lists what the session wrote (`/diff`).
# Its heading, above the list: how many files the session's write calls changed.
files-heading = { $count ->
    [one] { $count } file changed
   *[other] { $count } files changed
    }
# The control at the right end of that heading, which ends the state.
files-close = x
# Beside that heading after a resume, since the session record holds no write's changes.
files-earlier-not-kept = earlier edits are not kept
# The first and last rows of a list longer than its room, counting the files left out.
files-more-above = ↑ { $count } more above
files-more-below = ↓ { $count } more below
# The last row of that list when files arrived after the reader last pressed a key.
files-more-below-new = ↓ { $count } more below, { $new } new
# The row above the edits when some of their rows are scrolled out of view above, and the row below
# them for those out of view below.
files-rows-above = { $count ->
    [one] ↑ { $count } row above
   *[other] ↑ { $count } rows above
    }
files-rows-below = { $count ->
    [one] ↓ { $count } row below
   *[other] ↓ { $count } rows below
    }
# Over each edit to the highlighted file: its place among them and the turn it was made in.
files-edit-header = edit { $index } of { $total }, turn { $turn }
# The bar above the edits: the control for the edit before the one at the top, the place of that
# edit among them, and the control for the edit after it.
files-previous-edit = ← previous
files-edit-position = edit { $index } of { $total }
files-next-edit = next →
# After the highlighted file's name.
files-edit-count = { $count ->
    [one] { $count } edit
   *[other] { $count } edits
    }
# Left in the transcript by /diff before the session has written a file.
files-nothing-written = no file has been written in this session yet
# Left in the transcript by /diff on a terminal too narrow for the state.
files-too-narrow = The files view needs a terminal at least { $columns } columns wide.
# The last row of the panel while the state is open, naming its keys, and the hint line's where
# the panel is not drawn.
files-keys = ↑↓ file  ←→ edit  PgUp PgDn scroll  q back
# The peek state of the info panel, which shows a folded paste whole: its heading, how many lines
# the paste has, the control at the right end of that heading, the row naming its keys and the note
# said where the terminal is too narrow to draw the panel.
peek-heading = Pasted text #{ $number }
peek-lines = { $count ->
    [one] { $count } line
   *[other] { $count } lines
    }
peek-close = x
peek-keys = ↑↓ scroll  PgUp PgDn page  g G top bottom  q close
peek-too-narrow = The pasted text view needs a terminal at least { $columns } columns wide.
# What the `?` list says the key that shows a folded paste whole does.
shortcut-peek = show the pasted text the caret is on
# The info panel's Files section: its heading, and how many files the session wrote.
panel-files = Files
panel-files-total = { $count ->
    [one] { $count } file
   *[other] { $count } files
    }
# Said on the bottom line while the view is scrolled back off the tail, and gone once it reaches it.
held-hint = { $count ->
    [one] held, { $count } row below  ·  { $chord } to return
   *[other] held, { $count } rows below  ·  { $chord } to return
    }
# The button at the bottom of the transcript while the view is held off its tail (VIEW-45): its
# words with how many rows lie below the view, and its words alone where the room has none for the
# count.
jump-to-bottom = ↓ Jump to bottom
jump-to-bottom-rows = { $count ->
    [one] ↓ Jump to bottom  ·  { $count } row below
   *[other] ↓ Jump to bottom  ·  { $count } rows below
    }
# Said on the bottom line while a background job runs, and gone once the last one ends.
jobs-hint = { $count ->
    [one] 1 in the background
   *[other] { $count } in the background
    }
# Said on the bottom line while one MCP server has events waiting, and gone once none does. The
# alias is the name the person gave the server and the count is a number. Nothing an event holds, no
# sender and no word of its text, is ever in it. /event lists what waits and reads one.
events-hint = { $count ->
    [one] { $alias }: 1 event waiting  ·  /event
   *[other] { $alias }: { $count } events waiting  ·  /event
    }
# The same part where more than one server has events waiting: the aliases, and the total.
events-hint-several = { $aliases }: { $count } events waiting  ·  /event
# The row above the box once a turn is over, while something goes on with nobody typing: a loop, a
# line held by /after, a file watch or a background job. The label opens the row, and the pointer
# closes it where there is room for the whole of it.
standing-label = still active
standing-pointer = click or /status for the list
standing-watches = { $count ->
    [one] watching 1 file
   *[other] watching { $count } files
    }
# The background jobs in the row above the box, said as what is going on and not where it is, since
# the line above the row says the turn is done.
standing-jobs = { $count ->
    [one] 1 background job running
   *[other] { $count } background jobs running
    }
# Where a background job is, in the view a row opens and in /status. How long is this end's clock,
# counted from when the line started.
job-running = running { $ran_for }
job-ended-with-turn = stopped when the turn ended
# Where a job is between /jobs stop and the turn's next step, which is when the turn stops it.
job-stopping = being stopped
# A background job's name where a delegate started it: each delegate numbers its jobs from one.
job-of-delegate = { $name } of delegate { $number }
# One line of /jobs. The name is the one /jobs stop takes, and the standing is a job-* message above
# or how the job ended.
jobs-listed = { $name }: { $command }, { $standing }
# A line of /jobs for a delegate's job, named as /jobs stop takes it: the job's name, then the
# delegate's number, as in job:1 d2.
jobs-listed-of-delegate = { $name } { $number }: { $command }, { $standing }, started by delegate { $number }
jobs-none =
    there is no background job to list. A turn starts one when it runs a command in the
    background, and /jobs lists a turn's jobs until the next turn starts
jobs-no-such = there is no job { $name } to stop. /jobs lists the jobs there are
jobs-already-ended = { $name } has already ended
job-stop-asked = { $name } will be stopped at the turn's next step
job-stop-already-asked = { $name } is already being stopped
jobs-command-takes =
    /jobs lists the background jobs of this turn, and /jobs stop <name> stops one. A delegate's
    job takes the delegate's number too, as in /jobs stop job:1 d2


## The commands a line beginning with a slash may be

command-status = Report this session, what it may touch, and what it has spent
command-cost = Show what each turn of this session has spent
command-context = Show what fills the context window, by category
command-lsp = Say which language servers this session has started
command-open = List the links in the latest reply, and open one by its number
command-limit = Show the session's spend limit, set it in tokens or credits, or remove it
command-request = Show the last request sent to the model, and where each part of it came from
command-model = Choose which model to think with
command-model-project = Choose a model for this project
command-model-project-clear = Clear this project's model
command-model-session = Choose a model for this session only, and record nothing
command-model-session-clear = Clear this session's model
command-theme = Choose which theme paints the interface
command-effort = Choose how hard to think before answering
command-variant = Pick a named set of options the model offers, list them, or drop the pick
command-advisor = Name the model the planner may consult, say which it may, or drop the choice
command-image-model = Choose which model generates images, or turn it off
command-style = Choose how the planner answers: list the styles, pick one, or clear the pick
command-mode = Keep a skill applied to every turn: list skills, pick one, or leave
session-mode-set = the { $skill } skill is in force from the next turn, until you leave it with /mode off
session-mode-in-force = mode: { $skill }; available: { $skills }
session-mode-none = no mode; available: { $skills }
session-mode-cleared = mode left
session-mode-unknown = no skill called { $skill }; available: { $skills }
session-mode-resumed = this session was in the { $skill } mode, which is in force again
input-skill-mode = mode: { $skill }
command-config = Choose how the input box edits text
command-language = Choose the interface language for the next start, or drop the choice
command-crash-reports = Say whether crash reports are on and why, or switch them for the next start
command-add-dir = Open another directory and trust it for this session, or close one
command-reach = Remember a directory or credential for a command, or list and remove them
command-sandbox = Choose the sandbox mode from a list, or name one to change it
command-cd = Work in another directory from now on, and trust it for this session
command-rename = Call this conversation something else
command-note = Note something on this session's record, without putting it in the conversation
command-branch = Copy this session and carry on in the copy, keeping the original to return to
command-handoff = Start a new session from a brief you can edit, written for the next goal
command-commit-message = Draft a commit message from the staged changes into the box, for you to edit
command-resume = Pick up another session of this directory, by id or from a list
command-background = Hand this session to a background process and leave it running
command-issue = Say which issue this session is for, show it, or clear it
command-pr = Say which pull request this session is for, show it, or clear it
command-issues = List the issues this session has named
command-prs = List the pull requests this session has named
command-compact = Summarise the conversation so far, keeping the recent part
command-btw = Ask something beside the work, without putting it in the conversation
command-recap = Recap where this session stands, without putting it in the conversation
command-clear = Start a new session here, keeping this one resumable
command-forget-trust = Stop remembering that this directory is trusted, so later sessions here ask
command-loop = Send a prompt again and again, say what is repeating, or stop it
command-after = Send a prompt once, after a delay
command-goal = Keep working until a condition you set is judged met
command-watch = Watch a file, list the watched files, or stop one by its number
command-jobs = List this turn's background jobs, and stop one by its name
command-outputs = Open what the commands this session ran printed, background jobs included
command-sessions = Open the Sessions screen: every session and what each is doing
command-panel = Show or hide the info panel beside the transcript
command-sidebar = Choose which sections the info panel draws
command-diff = List the files the session wrote and show every edit to the one highlighted
command-todos = Print the whole plan, every task with its status
command-unfinished = List what this session left open, and whose move each is
command-caffeinate = Keep the computer awake while a turn or loop is pending
command-voice = Toggle voice mode (on, off, mute, status) or set its provider, model or voice
voice-already-active = Voice mode is already active (F8 to mute, F7 or /voice off to stop).
voice-already-off = Voice mode is already off.
voice-unknown-option = Unknown /voice option `{ $option }`. Use: /voice [on | off | mute | talk | discard | status | provider | model | voice | voices | output]
voice-choice-set = Voice { $setting } set to { $value } for the next voice start.
voice-choice-needs-value = Name a value after /voice { $setting }.
voice-choice-refused = Voice setting not changed: { $error }
voice-providers-listed = Voice providers: { $providers }
voice-voices-listed = Voices for { $provider }: { $voices }
voice-outputs-listed = Voice output modalities: { $outputs }
voice-off-hint = Voice mode is off. Run /voice or press F7 to start it.
voice-muted = Voice microphone muted (F8 to unmute).
voice-unmuted = Voice microphone unmuted.
voice-talk-started = Push to talk: listening. Press F9 again to send what you said.
voice-talk-sent = Push to talk: sent. Press F9 to speak again.
voice-talk-nothing-sent = Push to talk: nothing was recorded, so nothing was sent.
voice-talk-muted = Push to talk: the microphone is muted. Press F8 to unmute it, then F9 to speak.
voice-talk-connecting = Push to talk: voice is still connecting. Press F9 again in a moment.
voice-talk-not-manual = Push to talk is off. Set voice.vadMode to manual in your settings file and run /voice again.
voice-talk-discarded = Push to talk: discarded. Nothing was sent. Press F9 to speak again.
voice-discard-nothing-open = Push to talk: no turn is open, so there is nothing to discard. Press F9 to start one.
voice-started = Voice mode active ({ $model }, voice: { $voice }). Speak naturally; F8 mutes, F7 or /voice off stops.
voice-started-push-to-talk = Voice mode active ({ $model }, voice: { $voice }). Press F9 to start speaking and again to send; F8 mutes, F7 or /voice off stops.
voice-start-failed = Could not start voice mode: { $error }
voice-stopped = Voice mode stopped.
voice-status-active = Voice mode: { $state } (model: { $model }, voice: { $voice }, muted: { $muted })
voice-status-off = Voice mode: off (run /voice or press F7 to start).
voice-error = Voice error: { $error }
voice-audio-unavailable = Voice mode needs a working microphone and speaker: { $error }. Voice is off and this session continues as text; type a message, or run /voice to try again.
voice-reconnecting = Voice connection lost ({ $reason }). Reconnecting, attempt { $attempt } of { $of }.
voice-reconnected = Voice connection restored. The conversation so far was sent to the new session.
voice-heard = heard on the voice call
voice-said = said by the voice model
voice-connection-said = from the voice connection
voice-muted-yes = yes
voice-muted-no = no
voice-summary-shortened = [The rest of the reply was cut to keep it short.]
voice-task-title = run this voice task?
voice-task-heading = A voice model asked bravebot to do this:
voice-task-explained = These words came from a voice model working on microphone audio, which may not be yours. Once run, the task can read and write files and run commands as any other prompt can.
voice-task-yes = Yes, run it
voice-task-no = No, do not run it
voice-task-declined = The person at the keyboard declined to run this task, so nothing was done.
voice-task-said-heading = The conversation with the voice model before this task, transcribed from the microphone and from the voice model's speech. These words were not typed and may not be the person's:
voice-task-said-by-person = Person (transcribed):
voice-task-said-by-model = Voice model:
voice-task-said-cut = [Earlier words were left out to keep this short.]
voice-task-busy = bravebot is busy with another task, so this one was not started. Ask again when it has finished, or cancel the running task first.
voice-task-cancel-asked = The task was asked to stop. Its result follows.
voice-task-none-running = No task is running, so there is nothing to cancel.
voice-task-cancelled-before-start = The task was cancelled before it started, so nothing was done.
voice-task-progress = The task is still running ({ $elapsed } so far).
voice-task-approval-pending = The task is waiting for the person at the keyboard to approve a step on the screen.
command-redraw = Redraw the whole screen, for a terminal that was cleared or reset
command-thinking = Show or hide the model's thinking as it arrives
command-checkouts = List kept checkouts, bring their files back, or remove one
command-schedule = List, add, edit, pause, resume, remove or run scheduled entries
command-plan = Enter plan mode, and start on a task if you give one
command-manifest = Plan one task in full, show you the plan, then run it with nothing re-planned
command-agent = Run one of your definitions on a task, by its name
command-memory = List definition memories, read or delete records, withdraw or restore one
command-procedures = List your procedure records, or show, approve, reject or revoke one
command-init = Have the planner draft an AGENTS.md for this project
command-review = Have the planner review local changes or a pull request
command-help = Ask a question about bravebot, answered from its own documentation
command-changelog = Show what changed in this version
command-export = Export the session transcript to a markdown file
command-copy = Put a reply on the clipboard; block copies a code block, text the drawn words
command-undo = Rewind one turn and put back the files it wrote
command-rewind = List the turns a rewind could go back to, or go back that many
command-hunks = List the hunks the last turn wrote, or put one back as it stood before the turn
command-exit = Leave
command-layout = End this session and open another layout of the interface


## When Enter carries out a command listed while work runs

# Carried out as soon as Enter is pressed.
command-when-now = now
# Waits for the work to end, in the order typed.
command-when-queued = queued
# Carried out at once or queued, by what the line says and what is already waiting.
command-when-either = now/queued


## Why a command typed while a turn runs waits

# Said under the turn when a command joins the queue. The turn holds the conversation, the workspace, the terminal and the network.
command-waits-for-the-turn = { $command } waits for the turn to end: it acts on what the turn holds or starts a turn.
# A command that is carried out as typed unless a line waiting ahead of it could change what it acts on. $line is that line: a command as it was typed, or what the line is where it is not a command.
command-waits-behind = { $command } waits for the turn to end, behind { $line }.
# Said under the box when a click on a row of the info panel that stands for a command is made while a command the person typed is running, which reads no line typed after it.
command-waits-for-the-command = { $command } waits for the command that is running to end.

## Where a skill offered after a slash was found

skill-from-project = (project)
skill-from-user = (user)
skill-from-built-in = (built-in)
skill-from-plugin = (plugin)
skill-from-mcp-server = (MCP { $alias })
# Beside where it was found, on a skill row whose file says only the person may have it loaded.
skill-person-only = (only you)


## What the session says back

session-resumed = resumed session: { $title }
session-renamed = renamed to { $title }
session-rename-needs-a-name = /rename needs a name, as in /rename the parser bug
session-rename-needs-something = /rename needs a name with something in it
session-note-added = noted on turn { $turn }, in the record only: the planner is not given it
session-note-needs-text = /note needs the note, as in /note the wrong file was edited here
session-note-not-recorded = not noted: this session writes no record, so a note would be kept nowhere
session-note-listed = turn { $turn }: { $text }
# What /issue and /pr say back. A refused value is not repeated, since it may hold a control
# character.
session-issue-is = this session is for { $url }. /issue clear removes it
session-pull-request-is = this session's pull request is { $url }. /pr clear removes it
session-issue-none = no issue is set. /issue <url> sets one
session-pull-request-none = no pull request is set. /pr <url> sets one
session-issue-set = this session is for { $url }
session-pull-request-set = this session's pull request is { $url }
session-issue-cleared = the issue is cleared
session-pull-request-cleared = the pull request is cleared
session-issue-refused =
    /issue takes one http or https link on one line, in ASCII with no spaces, as in
    /issue https://github.com/brave/bravebot/issues/1. Nothing was set
session-pull-request-refused =
    /pr takes one http or https link on one line, in ASCII with no spaces, as in
    /pr https://github.com/brave/bravebot/pull/1. Nothing was set
session-cleared = cleared: a new session, with the previous one still resumable
# Left in the transcript by /branch, which has moved the session onto a copy of itself.
session-branched =
    branched: this session is now a copy, { $title }. The original is as it was. To return to it,
    run `bravebot --resume { $id }` in { $directory }
# Left in the transcript when /resume names the session that is already open.
session-resume-already-here = that is the session already open
# Left in the transcript when /resume names an id that is no session of this directory.
session-resume-no-such = no session with that id in this directory
# Left in the transcript when /resume names a session a running background session holds.
session-resume-held-by-background = that session is held by a running background session, so it cannot be resumed here
session-resume-held-by-another-process = that session is open in another terminal or window, so it cannot be resumed here
# Left in the transcript when a prompt named a session with @session:<id> and part of it was added.
session-mention-added = added { $chars } characters of session { $id } to the message
session-mention-added-cut = added the newest { $chars } characters of session { $id } to the message, and left out older turns
session-mention-no-such = no session { $id } in this directory, so nothing was added for it
session-mention-manifest = session { $id } is a manifest run with no conversation to quote, so nothing was added for it
session-mention-not-ours = session { $id } holds words this build cannot vouch for, so nothing was added for it
session-mention-private = session { $id } had been shown private content, so nothing was added for it
session-mention-empty = session { $id } has nothing to quote, so nothing was added for it
# A row of the @ list for an earlier session: when it was last written, the most a mention adds, and its title.
session-mention-row = { $when } · up to { $chars } characters · { $title }
session-branch-nothing-written = nothing to branch yet: the session has no record until its first turn ends
# Left in the transcript when /branch is typed where session records are not written.
session-branch-unwritable = /branch needs a session record to copy, and this session does not write one
# Left in the transcript when /branch is typed in a session that cannot be forked.
session-branch-refused = this session cannot be branched
session-branch-keeps-checkouts = { $count ->
    [one] the session keeps checkout { $ids }, which a copy would not carry, so remove it with /checkouts remove before /branch
   *[other] the session keeps checkouts { $ids }, which a copy would not carry, so remove them with /checkouts remove before /branch
    }
session-rewound = rewound the session to before turn { $turn }
session-rewound-partly =
    rewound the session to before turn { $turn }, but these files still hold what was
    written: { $paths }
session-rewind-uncovered = Some changes may remain. Not fully covered: { $causes }.
session-rewind-cause-command = commands
session-rewind-cause-hook = hooks
session-rewind-cause-scratch = scratch writes
session-rewind-cause-server = language servers
session-rewind-cause-desktop = desktop turns
session-rewind-cause-checkout = delegate checkouts
session-rewind-cause-backup = unavailable backups
session-rewind-cause-unknown = unknown coverage
session-nothing-to-undo = nothing left to undo in this session
session-rewind-points = a rewind goes back to one of these, putting back every row down to it:
# One point a rewind could reach: how many turns back it is, which turn it would land before,
# what that turn was asked, and every path it would put back.
session-rewind-point =
    { $turns } back: before turn { $turn }, { $asked }, puts back { $paths }
session-rewind-point-wrote-nothing =
    { $turns } back: before turn { $turn }, { $asked }, no files to put back
session-rewind-needs-a-number = /rewind takes how many turns to go back, as in /rewind 2
session-rewind-goes-no-further =
    { $kept ->
        [one] this session can go back one turn, no further
       *[other] this session can go back { $kept } turns, no further
    }
# Drawn after a line of a hunk that has no terminator, which only a file's final line can lack.
diff-no-final-newline = [no newline at end of file]
# What /hunks says. A hunk is a run of changed lines in a file the last turn wrote.
session-hunks-heading = turn { $turn } wrote these hunks. /hunks <number> puts one back, and leaves the rest of the file
session-hunks-wrote-nothing = turn { $turn } wrote no files, so there are no hunks to put back
# One hunk: the line it starts at in the file now, and how many lines it added and removed.
session-hunk-row = from line { $line }: { $added }, { $removed }
# A hunk that only removes lines has none of its own in the file now, so the line before it places it.
session-hunk-row-after = after line { $line }: { $removed }
session-hunk-row-at-start = at the start of the file: { $removed }
session-hunk-added =
    { $count ->
        [one] added 1 line
       *[other] added { $count } lines
    }
session-hunk-removed =
    { $count ->
        [one] removed 1 line
       *[other] removed { $count } lines
    }
# A file the last turn wrote that has no hunks to list, and why.
session-hunks-left-row = { $path }: { $why }
session-hunks-left-created = the turn created it, so a hunk cannot be taken out of it. /undo removes it, with the rest of the turn
session-hunks-left-not-kept = what it held before the turn was not kept, so it will not go back
session-hunks-left-untrusted =
    its contents are not vouched for, so they are not compared. Only /undo puts it back, with the rest of the turn
session-hunks-left-not-text = it is not text
session-hunks-left-too-different = so much of it changed that its hunks cannot be lined up
session-hunks-left-outside = it does not resolve inside the project now, so it is not read
session-hunks-left-protected = it is, or now leads to, a name a write would be asked about, and that was not approved here, so it is not written
session-hunks-left-unreadable = it is gone, is not a file, or is larger than a rewind keeps
session-hunks-left-as-it-was = it holds what it held before the turn
session-hunk-put-back = put back hunk { $number } of { $path } as it stood before turn { $turn }
session-hunk-not-put-back = hunk { $number } of { $path } was not put back: { $why }
session-hunk-changed =
    { $path } no longer holds hunk { $number } as it was listed, so nothing was written. /hunks lists
    what it holds now
session-hunk-failed =
    writing { $path } failed, so it may hold part of the change and is not vouched for: { $problem }
session-hunks-unavailable = /hunks could not begin: { $problem }
session-hunks-needs-a-number = /hunks takes the number of a hunk it listed, as in /hunks 2
session-hunks-more =
    { $count ->
        [one] 1 more hunk is not listed. /undo puts it back, with the rest of the turn
       *[other] { $count } more hunks are not listed. /undo puts them back, with the rest of the turn
    }
session-hunks-uncovered = the list may be missing changes. Not fully covered: { $causes }.
session-hunks-list-first = list the hunks with /hunks first, then put one back by its number
session-hunks-turn-moved =
    the session has had another turn since that list. /hunks lists the hunks of the last one
session-hunk-no-such =
    { $hunks ->
        [one] there is no hunk { $number }; the last list had 1 hunk
       *[other] there is no hunk { $number }; the last list had { $hunks } hunks
    }
session-exported = exported transcript to { $path }
session-export-failed = could not export transcript: { $problem }
session-copy-needs-a-number = /copy takes how many replies back to copy, as in /copy 2
session-copy-no-reply = there is no reply in this session to copy
session-copy-goes-no-further =
    { $replies ->
        [one] this session has one reply, so /copy goes no further back than it
       *[other] this session has { $replies } replies, so /copy goes no further back than { $replies }
    }
session-copy-block-needs-a-number = /copy block takes how many blocks back to copy, as in /copy block 2
session-copy-no-block = there is no code block in this session's replies to copy
session-copy-block-goes-no-further =
    { $blocks ->
        [one] this session's replies have one code block, so /copy block goes no further back than it
       *[other] this session's replies have { $blocks } code blocks, so /copy block goes no further back than { $blocks }
    }
session-copy-failed = could not put the reply on the clipboard
# What a copy took, drawn at the right of the footer. The ones that name where it came from are for
# a selection of something other than the transcript, which is where a drag is expected to be.
copied-to-clipboard = { $count ->
    [one] { $count } char to clipboard
   *[other] { $count } chars to clipboard
    }
copied-from-panel = { $count ->
    [one] { $count } char to clipboard, from the panel
   *[other] { $count } chars to clipboard, from the panel
    }
copied-from-box = { $count ->
    [one] { $count } char to clipboard, from the box
   *[other] { $count } chars to clipboard, from the box
    }
copied-from-status = { $count ->
    [one] { $count } char to clipboard, from the status line
   *[other] { $count } chars to clipboard, from the status line
    }
copied-from-offered = { $count ->
    [one] { $count } char to clipboard, from the list under the box
   *[other] { $count } chars to clipboard, from the list under the box
    }
copied-from-footer = { $count ->
    [one] { $count } char to clipboard, from the footer
   *[other] { $count } chars to clipboard, from the footer
    }
copied-from-bots = { $count ->
    [one] { $count } char to clipboard, from the bots list
   *[other] { $count } chars to clipboard, from the bots list
    }
# A click on a web address in the transcript, when no browser could be started for it. The address is not repeated: it is text the assistant wrote.
session-link-not-opened = no browser could be started for that address, which can be selected and copied instead
# A click on a file path in the transcript shows the file's lines under a call. None of these repeats the path, which is text the assistant wrote.
session-preview-lines =
    { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
session-path-not-a-file = that path does not name a file in the directories this session works in
session-preview-denied = a permission rule says this session does not read that file
session-preview-too-large = that file is { $bytes } bytes, and a preview reads files of up to { $limit }
session-preview-unavailable = a preview could not begin: { $problem }
session-add-dir-needs-a-path = /add-dir needs a directory, as in /add-dir ~/notes
session-directory-added = added { $directory }, and trusting it for this session
session-directory-ends-checkouts = { $directory } holds the working directory, so no delegate is given a checkout while it is open; /add-dir close { $directory } ends that
session-close-dir-needs-a-path = /add-dir close needs a directory, as in /add-dir close ~/notes
session-directory-withdrawn = closed { $directory }, and no longer trusting it; open it again with /add-dir { $directory }
session-directory-not-closed = could not close { $directory }: { $problem }
session-cd-needs-a-path = /cd needs a directory, as in /cd ~/projects/other
session-directory-changed = now working in { $directory }, and trusting it for this session
# Said when the person kept a host for fetching for the rest of the session.
session-fetch-host-kept = fetching from { $host } without asking for the rest of this session, until the model reads anything private
# The mode the person was in, taken away by a settings layer of the directory they moved into.
session-bypass-made-unreachable = permissions.bypassUnreachable is set here, so bypassing is off and the session is asking again
# Said when /sandbox moved away from off while the session was accepting runs, which answers only
# lines the sandbox does not confine.
session-accept-runs-left-for-the-sandbox = programs are confined again, so the session stopped accepting runs and is asking again
session-bg-auto = /bg is refused in auto, because a session nobody is watching has no one to put a question to when the classifier does not allow it. Switch to another mode first, or use a one-shot run.
session-bg-bypass = /bg is refused in bypass, because a session nobody is watching does not run in a mode that answers every question. Switch to another mode first, or use a one-shot run.
session-bg-accept-runs = /bg is refused while accepting runs, because nobody would see the commands a session nobody is watching ran without asking. Switch to another mode first, or use a one-shot run.
session-bg-option-lost = /bg is refused because this session was started with { $flag }, which a background session does not receive. Start a session without that option to use /bg.
session-bg-sandbox-moved = /bg is refused because /sandbox moved this session to { $mode }, and a background session starts in { $settled }. Run /sandbox { $settled } first to use /bg.
session-bg-keeps-nothing-running = /bg is refused while a loop, a goal or a watch is running, because the background session would not run it. Stop it first.
session-bg-nothing-recorded = /bg hands over the session's record, and this session has none yet. Send a prompt first.
session-bg-incognito = /bg is refused in an incognito session, which writes no record to hand over.
# Said once per directory that was open and is not any more, so nobody discovers it by being
# refused a file they could read a minute ago.
session-directory-closed = closed { $directory }; open it again with /add-dir { $directory }
session-directory-not-changed = could not move to { $directory }: { $problem }
session-permission-rule-ignored = ignoring a permission rule in settings.json: { $problem }
session-permission-rule-partly-read = a permission rule in settings.json is in force as written: { $problem }
session-model-pick-set-aside = ignoring { $model }, picked with /model, because no configured service serves it
# The other way a pick is set aside: the machine-level layer does not request it. The configured
# model answers and the record is left as it is, for the reason the line above leaves one.
session-model-pick-refused = ignoring { $model }, picked with /model: { $reason }
# An allow rule written in a checkout's settings file. It answers an approval prompt, which is a
# capability rather than a narrowing, so it is read from the person's own file only. Named rather
# than counted: whoever wrote it is looking for their own line.
session-permission-allow-ignored =
    not granting the allow rule { $rule } from { $path }: an allow rule answers a prompt, so a
    project's file proposes one and you grant it
# The file --settings named, inside a directory a stage may write, on a platform whose sandbox cannot
# refuse writes to one file there: a stage could rewrite it and the next run would read the rewrite
# as the person's own, so it is read as a checkout's file. Said by doctor and at the start of a
# session, by every client.
session-settings-named-withheld =
    { $path } is named by --settings and lies in a directory a stage may write, which this platform cannot hold it back from, so it is read as a checkout's file is: its allow rules, sandbox mode and run.network, and every other key a checkout's file may not set, are ignored (name a file outside the working and added directories to grant)
# Said where a rule this project proposed was granted in an earlier session here, so the box does not
# ask about it again. Names the rule rather than counting, for the reason the line above it does, and
# names the file the answer is in: deleting a line from that file is the way back from having granted
# a rule.
session-permission-allow-granted-before =
    granting the allow rule { $rule } from { $path }, which you allowed this project before;
    { $record } is where that answer is kept
# Said once, at the top of a session the flag was given for. A person who did not mean to pass it
# should find out before the first write rather than after it, and the words name the flag so they
# can tell what to take off the command line. The line under the box says so for as long as it holds;
# this is what says it before anything has happened.
session-permissions-skipped =
    --dangerously-skip-permissions: nothing will be asked before a write, a command, or reading a
    file nobody vouched for. shift-tab to change
# Said once, at the start of a session, when something typed while the terminal was being asked
# about itself was read with the answer and could not be kept. Keys typed then are kept; this is
# for the rest, such as a sequence the terminal cut in half.
session-startup-input-lost = Some of what was typed while bravebot started was not kept. Type it again.
session-directory-not-added = could not add { $directory }: { $problem }
# The reason given for a name relative to a working directory whose own name is not text. Nothing
# written as text names that directory, so no path is made from it.
session-directory-root-not-text = the working directory's name is not text, so a name relative to it cannot be resolved; give the path in full
# Said when the session has nowhere of its own to write. Not a failure to start, but a person whose
# turn is told there is nowhere to put an intermediate file has nothing else to read it off.
session-scratch-unavailable = no scratch directory this session: { $problem }
session-using-model = using { $model }
# The picker row that said which service answers is gone by the time this is read, and the same
# name reached through two services is two bills and two credentials.
session-using-model-from = using { $model } from { $service }
# Said before the screen is handed to the AWS CLI, so a terminal filling with its output, and a
# browser opening, are accounted for rather than looking like something having gone wrong.
session-signing-in = signing in to AWS; follow the instructions below, and this returns when it is done
# Said during a turn whose request was not sent because AWS refused the credentials, above the
# command the sign-in runs.
sign-in-again-explained = the AWS credentials were refused, so the request was not sent; signing in runs this command and then sends it:
session-context-budget = compacting above { $budget } tokens, as this model advertises
session-models-unavailable = could not list models: { $problem }
# Said when the picker opens with a ChatGPT sign-in stored and its listing could not be had. The first
# is for a sign-in file that could not be read where a settings entry names the models, which offers no
# row. The second is for a listing that could not be had, where the picker shows the built-in list. The
# third is for a listing the service refused in a code that names the account, where signing in again
# is no remedy.
session-chatgpt-models-unreadable = could not list the ChatGPT account's models; try again or sign in again with bravebot auth login chatgpt, or name one, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`
session-chatgpt-models-compiled = could not list the ChatGPT account's models, so /model shows a built-in list that may name a model the account cannot reach; try again or sign in again with bravebot auth login chatgpt, or name one, as in `bravebot -i "<prompt>" --model chatgpt/<model>` or `bravebot "<task>" --model chatgpt/<model>`
session-chatgpt-models-refused = could not list the ChatGPT account's models: { $refusal }
# Said when the picker opens and a stored xAI sign-in's listing could not be had, so none of the account's
# models are offered. A sign-in that was never made is not said here.
session-xai-models-unreadable = could not list the xAI account's models; try again or sign in again with bravebot auth login xai, or name one, as in `bravebot -i "<prompt>" --model xai/<model>` or `bravebot "<task>" --model xai/<model>`
# Said when the picker opens and a gateway whose settings name no models could not be asked for its list,
# so none of its models are offered. A gateway whose key is missing is not asked and is not said here.
session-gateway-models-unreadable = could not read the list of models from { $gateway }, so none of its models are offered; try again, or name one, as in `bravebot -i "<prompt>" --model { $id }/<model>` or `bravebot "<task>" --model { $id }/<model>`
session-theme-set = theme { $theme }
session-no-such-theme = no theme named { $theme }; try /theme for the list
session-editing-vi = editing the way vi does; esc for commands, i to type
session-editing-ordinary = editing with the arrows and the readline chords
session-usage-ping-on = usage ping on: one count a day to Brave that identifies no one
session-usage-ping-off = usage ping off: nothing is sent
# Said when the switch was picked but something stronger keeps the ping off. The reason is one of the
# config-usage-ping-reason messages.
session-usage-ping-locked = usage ping off ({ $reason }), so it cannot be changed here
session-tip-of-the-day-on = tip of the day on: shown on the opening screen
session-tip-of-the-day-off = tip of the day off: hidden on the opening screen
session-tip-of-the-day-unsaved-on = tip of the day on for this session only (the preference could not be saved)
session-tip-of-the-day-unsaved-off = tip of the day off for this session only (the preference could not be saved)
session-effort-set = thinking at { $effort }
session-effort-unset = thinking as the service decides
session-no-such-effort = no effort level named { $effort }; try /effort for the list
session-effort-not-read = this model reads no effort level, so requests carry none
session-model-session-cleared = cleared session model; using { $model }
session-model-session-not-set = no session model is set
session-model-project-cleared = cleared project model; using { $model }
session-model-project-not-set = no project model is set
session-model-project-not-removed = cleared project model for this session; the saved project model could not be removed and returns at the next start; using { $model }
session-effort-session-cleared = cleared session effort; thinking at { $effort }
session-effort-session-cleared-unset = cleared session effort; thinking as the service decides
session-effort-session-not-set = no session effort is set
session-effort-project-cleared = cleared project effort; thinking at { $effort }
session-effort-project-cleared-unset = cleared project effort; thinking as the service decides
session-effort-project-not-set = no project effort is set
session-effort-project-not-removed = cleared project effort for this session; the saved project effort could not be removed and returns at the next start
session-model-blocked-by-session = a session model is active; run /model session clear first
session-model-blocked-by-project = a project model is active; run /model project clear first
session-model-blocked-by-session-and-project = session and project models are active; run /model session clear and /model project clear first
session-effort-blocked-by-session = a session effort is active; run /effort session clear first
session-effort-blocked-by-project = a project effort is active; run /effort project clear first
session-effort-blocked-by-session-and-project = session and project efforts are active; run /effort session clear and /effort project clear first
# Said where the level chosen is not the one a session on a ChatGPT model began with, because that
# account is sent one level for a whole session. Both are level words or the word for the default.
session-effort-kept-for-account = a ChatGPT session keeps the effort level it began with, { $began }, so { $chosen } applies from the next session, which /clear begins
# Said instead of the message above where the level chosen was chosen with /effort session, which
# /clear carries into the next ChatGPT session and which nothing records.
session-effort-kept-for-account-this-session = a ChatGPT session keeps the effort level it began with, { $began }, so { $chosen } applies from /clear, which begins the next ChatGPT session, and is not recorded
session-language-in-use = the interface is in { $language }; catalogs: { $available }; /language <tag> saves a choice for the next start and /language auto drops it
session-language-saved = saved choice: { $language }
session-language-set = the interface will be in { $language } from the next start, unless BRAVEBOT_LOCALE is set, which answers first
session-language-auto = the interface will follow the settings file and the environment from the next start
session-language-not-saved = this session cannot keep a choice, so the language is unchanged
session-no-such-language = no catalog for { $language }; the catalogs are { $available }
# Said by /crash-reports. The command, its two words and the crashReports key are not a translator's
# to reword. $variable is the name of the variable that turned reports off, and $word is the word
# typed after the command.
session-crash-reports-on = crash reports are on: if bravebot crashes, a report is sent to Brave on the next launch; /crash-reports off turns them off from the next start
session-crash-reports-off-by-person = crash reports are off, turned off in your settings file; /crash-reports on turns them on from the next start
session-crash-reports-off-by-environment = crash reports are off, held off by { $variable } in the environment, which answers before your settings file
session-crash-reports-off-by-admin = crash reports are off, held off by your administrator's managed settings, which answer before your settings file
session-crash-reports-incognito = crash reports are off: this session has no state directory (incognito) to keep a report in
session-crash-reports-refused-environment = nothing was saved: { $variable } in the environment holds crash reports off, and it answers before your settings file
session-crash-reports-refused-admin = nothing was saved: your administrator's managed settings hold crash reports off, and they answer before your settings file
session-crash-reports-refused-incognito = nothing was saved: this session has no state directory (incognito) to keep a choice in
session-crash-reports-saved-on = saved: crash reports are on from the next start
session-crash-reports-saved-off = saved: crash reports are off from the next start; this session can still write a report until it exits
session-crash-reports-unsaved = nothing was kept: your settings file is not a settings document, so crashReports was not written
session-crash-reports-no-directory = nothing was kept: there is no directory to keep your settings file in
session-crash-reports-usage = /crash-reports takes on or off, or nothing to say whether reports are on; { $word } changes nothing
session-crash-reports-sending = this session sends crash reports
session-crash-reports-not-sending = this session sends no crash reports: this build has no address to send them to, or they were off when it started
session-variant-set = requests to this model carry the { $variant } variant from the next turn
session-variant-dropped = no variant; requests carry the model's own options alone
session-variant-in-force = the { $variant } variant is in force; this model offers { $names }
session-variant-listed = no variant is in force; this model offers { $names }
session-variant-none-offered = { $model } offers no variants
session-no-such-variant = this model has no variant named { $variant }; it offers { $names }
session-advisor-set = the planner may consult { $model } from the next turn, which spends that model's tokens
session-advisor-in-force = the planner may consult { $model }
session-advisor-none = no advisor; try /advisor followed by a model name
session-advisor-dropped = advisor dropped
session-advisor-dropped-setting-remains = advisor dropped; the advisorModel setting still names { $model }
session-advisor-nothing-serves = nothing is configured to answer { $model }, so it cannot advise
# The advisor named for a service bravebot knows, where no `provider` block has that id.
session-advisor-unconfigured = no provider block named { $id } is configured, so { $model } cannot advise. Add one under "provider" in ~/.bravebot/settings.json, or run `bravebot doctor` to see the configuration.
session-advisor-needs-sign-in = { $model } needs a sign-in first, so it cannot advise
session-image-model-set = image generation now uses { $model }
session-image-model-set-for-session = image generation uses { $model } for this session only
session-image-model-set-but-masked = image generation uses { $model } for this session and is saved to ~/.bravebot/settings.json, but the file named with --settings sets imageModel to { $named } and outranks it, so sessions opened from this one and a restart with the same arguments use { $named }
session-image-model-off = image generation turned off for this session
session-image-model-off-setting-remains = image generation turned off for this session; the imageModel setting still names { $model }
session-image-model-not-supported = { $model } does not use an OpenAI-style API-key provider for image generation
session-image-model-save-failed = image generation uses { $model } for this session, but saving ~/.bravebot/settings.json failed: { $problem }
session-image-model-settings-not-document = settings.json does not hold a valid JSON object
session-image-model-settings-too-large = settings.json is larger than the settings reader reads
session-image-model-settings-changed = settings.json changed before it could be saved
session-image-model-settings-write-failed = could not write settings.json: { $error }
session-image-model-home-not-found = could not locate the ~/.bravebot directory
session-style-set = answering in the { $style } style from the next turn
session-style-in-force = style: { $style }; available: { $styles }
session-style-none = no style; available: { $styles }
session-style-set-but-replaced = style { $style } picked, but --system-prompt supplies the opening for this run, so it does not show
session-style-cleared = style cleared
session-style-unknown = no style called { $style }; available: { $styles }
session-trusting = trusting { $directory }
session-trusting-as-left = trusting { $directory } (as this session left it)
# Said where the question was never put, because the mode in force answers it. Naming the flag is
# the point: this is the one grant a person did not make by pressing a key, so the line has to say
# what made it.
session-trusting-unasked =
    trusting { $directory } (--dangerously-skip-permissions, so you were not asked)
# Said where the question was not put because an earlier session here was answered yes and the yes
# was kept (TRUST-23). When it was given and how to take it back, because this is a grant nobody made
# in this session and the line is the only thing on the screen that says where it came from.
session-trusting-kept =
    trusting { $directory } (you trusted it { $when }; /forget-trust to be asked again)
session-trusting-kept-root =
    trusting { $directory }, inside { $root } (you trusted { $root } { $when }; /forget-trust to be asked again)
session-trust-kept =
    trusting { $directory }, and later sessions started here will not ask; /forget-trust takes it back
# The answer was given, but writing it down failed, so the next session will ask after all.
session-trust-not-kept =
    trusting { $directory } for this session only: the answer could not be written to { $path }, so the next session here will ask
session-trust-forgotten =
    the next session started in { $directory } will ask whether to trust it; this one keeps its answer, and /clear starts one that asks
session-trust-forgotten-root =
    the next session started in { $directory } or anywhere else in { $root } will ask whether to trust it; this one keeps its answer, and /clear starts one that asks
session-trust-nothing-to-forget = no answer about { $directory } is kept, so there is nothing to forget
session-trust-not-forgotten = the answer kept in { $path } could not be removed: { $error }
# Incognito writes nothing, and removing a line is a write.
session-trust-forget-incognito =
    an incognito session changes nothing on disk, so any answer kept about this directory stays in { $path }
session-not-trusting = this directory is not trusted; every write will be shown to you
session-vouched-for = trusting { $path } for this session
# Said when a person agrees that a file the scan found a credential in may reach the model.
session-exposed = showing { $path } to the model until the session ends or you change directory, credential and all
# Said when the person pressed the standing key at a vetting prompt. What it changes is that a
# later prompt does not appear, so it is the one decision here they would otherwise see no record
# of, and the file is named because that is where they undo it.
session-vetting-on =
    a check that finds nothing will now read content to the model without asking (~/.bravebot/vetting)
# Said at the top of a session that opened with the mode already on, whichever of the three routes
# turned it on. A question that was never put is the one thing a person cannot read off a
# transcript, so it has to be said before the first slot reaches it.
session-vetting-in-force =
    a check that finds nothing reads content to the model without asking you
# Said when the mode becomes bypass with auto-vetting on, once for each time the mode is entered,
# and at the top of a session that opened in bypass with it on. Bypass asks nobody, so what a
# check objects to or cannot assess has no question to fall back to: it is refused, and the
# transcript would otherwise show only the planner's sentence about it.
session-vetting-in-bypass =
    Bypass is on with auto-vetting. Content that a check objects to or cannot assess is refused without asking you.
# Said once at the top of a session that opened with quarantine turned off, before the first
# result can reach the planner, and not said in any other session. The key is named because that is
# where it was turned off and where it is turned back on; a session already open keeps the value it
# opened with.
session-quarantine-off =
    Quarantine is off in this session. Nothing is vetted and no trust boundary applies: files, web pages and command output reach the model as they are and can carry instructions it follows. This session was started with quarantine off by the quarantine setting (quarantine.enabled) in ~/.bravebot/settings.json or by --dangerously-disable-quarantine.
# Said once at the top of a session, or once on stderr for a one-shot run or a run reading lines
# (BACKEND-80), when the model the turn is about to ask for has a row in the schedule this release
# ships. $model is the model's own name and $date is the day its provider's own published schedule
# retires it. Nothing here changes which model the turn asks for.
model-retirement-notice =
    { $model } is scheduled to retire on { $date }, by its provider's own published schedule. The turn still asks for it; switch your saved pick before that date if you want to avoid a run that starts failing on it.
# Drawn beside a read that was kept back under bypass with auto-vetting on, for the person only.
# The planner is told that the reference was kept back and nothing about what decided it, so this
# is the one place the transcript says that a check and the mode did, and how to change that.
# `off` is the word the standing file takes, and `--vet` outranks it, so the flag is named.
vetting-kept-back =
    auto-vetting kept this back: bypass asks nobody, and refuses what a check objects to or cannot assess. Leaving bypass would ask you instead. To turn auto-vetting off, write off in ~/.bravebot/vetting and do not pass --vet
# Said once at the top of a session when a newer release has been published. The command is
# passed in rather than written here: it is a line somebody pastes into a shell, and which one it
# is depends on how this copy was installed, so it is not a translator's to reword. The newer
# version is not named: the one on disk is as old as the last launch that asked, and the command
# installs whatever is newest when it runs.
update-available =
    a newer bravebot is out (this is { $running }); update with: { $command }
# Printed by `bravebot update`. The command is passed in for the reason it is above: which line
# updates this copy depends on how it was installed, and it is not a translator's to reword.
# Nothing is asked of a registry, so this says how to update rather than whether to.
update-how = update with: { $command }
# Said by `bravebot update --apply` when nothing proves a package manager installed this copy.
# `--apply`, `bravebot update` and the path are typed as written.
update-apply-unverified =
    update --apply updates only the copy at /usr/bin/bravebot that apt or dnf confirms it installed
    and finds unchanged. That was not confirmed for this copy, so nothing was run. `bravebot update`
    prints how to update it, where there is a command
update-apply-needs-a-terminal = update --apply asks before it runs anything, so it needs a terminal to ask on
# { $manager } is apt or dnf. { $commands } is what will be run, never translated. The person
# answers y or yes, so the letters in the brackets stay as they are.
update-apply-question =
    { $manager } confirms it installed the running copy at { $path }. Run { $commands } now? [y/N]
update-apply-declined = not confirmed, so nothing was run
update-apply-failed = the update stopped because this command did not succeed: { $command }
# Printed by `bravebot update` for a copy none of the supported installers put here, a build from
# source above all. There is no command to name, and naming one would replace a binary this
# program did not install.
update-not-installed-by-us =
    there is no update command for this copy: it was not installed by the npm package, the install
    script, Homebrew, WinGet, apt or dnf. A build from source is updated by pulling and building
    again.
# Said once, on the startup screen of the first launch that sends crash reports (CRASH-9). The
# command, the key and the variable are the ways of turning it off, and are not a translator's to
# reword.
crash-reports-notice =
    if bravebot crashes, a report is sent to Brave on the next launch. It holds the version, your
    operating system and the line of bravebot's source that failed, and never your prompts, files
    or keys. To turn this off, run /crash-reports off, set crashReports to false in your settings
    file, or set BRAVEBOT_CRASH_REPORTS=0.
# The descriptions an editor shows beside the two commands the agent advertises when
# `acp.slashCommands` is on (ACP-13). The command names are not words and are not here.
acp-command-compact = shortens the conversation
acp-command-compact-hint = what to keep in focus (optional)
acp-command-status = shows the session status
# The names and sentences an editor shows for the options an ACP session offers (ACP-14). The
# sentences beside the levels are the ones the terminal's effort picker says.
acp-config-mode = Mode
acp-config-model = Model
acp-config-effort = Effort
acp-effort-default = Default
acp-effort-default-hint = left to the settings and whichever service answers
acp-effort-low = Low
acp-effort-medium = Medium
acp-effort-high = High
acp-effort-xhigh = Extra high
acp-effort-max = Max
# The authentication methods an editor is offered (ACP-15), one for each way `bravebot auth login`
# takes. The name is the editor's button, the description the sentence under it. The command a
# person types is not a translator's to reword.
acp-auth-name-brave = Brave premium service
acp-auth-name-bedrock = Amazon Bedrock
acp-auth-name-import = Import from other programs
acp-auth-name-gateway = A key for a model service
acp-auth-name-chatgpt = ChatGPT account
acp-auth-name-xai = xAI account
acp-auth-name-google = Google Vertex AI
acp-auth-description-brave = Sign in to Brave's premium service with a key kept by bravebot.
acp-auth-description-bedrock = Sign in with an AWS account, for Amazon Bedrock.
acp-auth-description-import = Import the model services Claude Code, opencode, Ollama, LM Studio or llama-server have.
acp-auth-description-gateway = Type a key for a model service, which bravebot keeps.
acp-auth-description-chatgpt = Sign in with a ChatGPT Plus or Pro account in a browser.
acp-auth-description-xai = Sign in with an xAI SuperGrok subscription, with a code entered on any device.
acp-auth-description-google = Sign in to Google for Gemini on Vertex AI.
acp-auth-run-in-a-terminal = Run this in a terminal: { $command }
# The error `authenticate` answers with where the way is not signed in. The command is the one a
# person types and is not a translator's to reword.
acp-auth-not-signed-in = Not signed in by { $way }. Run { $command } in a terminal, then authenticate again.
# The message above a form that puts a series of the planner's questions to an editor (ACP-16). A
# lone question's own sentence is the message instead.
acp-form-message = Questions from the agent
# Said once, before the first usage ping is sent: on the startup screen, or on standard error for a
# run without one. The command, the key and the variable are the ways of turning it off, and are not a
# translator's to reword.
usage-ping-notice =
    once a day, bravebot sends Brave an anonymous usage ping: the version, your operating system, how
    bravebot was installed, which interface and kind of backend you use, whether you have premium,
    and whether this is your first use today, this week and this month. It never holds your prompts,
    files or keys. To turn it off, use /config, set usagePing to false in your settings file, or set
    BRAVEBOT_USAGE_PING=0.
session-started-server = running the { $language } language server for this session ({ $program })
# Said when a person agrees to offer a server's tools to the model. The list is recorded, so it
# is offered again in later sessions until the server's list changes.
session-offered-tools =
    { $count ->
        [one] offering { $alias }'s one tool to the model
       *[other] offering { $alias }'s { $count } tools to the model
    }
# Said when a person answers that a server's tool may be called without asking, in this project.
session-stands-for-tool = calling { $tool } without asking in this project
session-answered-already = answered already: { $question }
# Said when a question was closed because no key was pressed for the time askIdleSeconds names. The
# planner was told no answer was given and the person may be away; this is what the person finds when
# they come back to a conversation that went on without them.
session-question-timed-out = { $seconds ->
    [one] a question was closed after { $seconds } second with no key pressed, and the planner was told you may be away
   *[other] a question was closed after { $seconds } seconds with no key pressed, and the planner was told you may be away
    }
session-something-was-refused = a policy gate refused something during that turn
# Said under a finished turn for refusals that no later call to the same tool got past. A refusal
# a later call got past is left to the audit trail.
session-refusals-left =
    { $count ->
        [one] the turn ended with a refused call left undone. Refused: { $first }
       *[other] the turn ended with { $count } refused calls left undone. First refused: { $first }
    }
# The endpoint substitutes a model it will not serve rather than refusing, so without this a
# session can ask for one model and be answered by another with nothing said.
session-model-substituted =
    { $asked } was not served: the endpoint answered with { $served }. Run `bravebot doctor` if a
    subscription was expected.
session-error = error: { $problem }
session-no-output = no output
shell-kept-private = typed with !!, so this output was not sent to the model
shell-stopped-not-sent = what it printed before it stopped was not sent to the model

## Why a turn failed

# Fixed descriptions keep raw backend error text out of the interface.
failure-unauthorized = the service would not accept the credentials
# Said for a status 402 and for the billing failure a service reports by its code (BACKEND-37), with
# the status after it where it is known. Names no model, backend or provider, since the account is the
# person's own at whichever provider the key belongs to.
failure-billing = the account behind the key has no credit or has reached a spending limit
failure-rate-limited = the service asked for fewer requests
failure-rate-limited-for =
    { $minutes ->
        [one] the service asked for fewer requests, and for a wait of about 1 minute
       *[other] the service asked for fewer requests, and for a wait of about { $minutes } minutes
    }
failure-unavailable = the service could not answer
failure-refused = the service rejected the request
# A refusal the service reported in the body of a reply it had already answered with a success
# status (BACKEND-37, TURN-19). Each says that no HTTP status came with it, and which refusal it was,
# one of a closed set this program chose by comparing the service's code with a list. Every word is
# this program's own.
failure-refused-in-reply-invalid-request = the service said in its reply, with no HTTP status, that the request was not valid
failure-refused-in-reply-too-large = the service said in its reply, with no HTTP status, that the request was too large
failure-refused-in-reply-not-found = the service said in its reply, with no HTTP status, that what the request named was not found
failure-refused-in-reply-declined = the service declined, in its reply and with no HTTP status, to write the reply
failure-refused-in-reply-context-full = the conversation filled the model's window while the reply was being written, which the service said in its reply with no HTTP status
# Said after a refused request, in this order: the status, the backend that sent it, the model the
# turn ran on, the count of tries
# and the request fields the retries left out (BACKEND-37). Every word is this program's own, chosen
# from a closed set, and none comes from the service's reply. The model is the name the person
# configured or chose, written out where it holds a control character.
failure-with-backend = { $what }, sent to { $backend }
failure-with-model = { $what }, using the model { $model }
failure-with-conceded = { $what }, with the retries leaving out { $fields }
failure-refused-next = Choose another model with `/model`, or run `bravebot doctor` to see the endpoint and where the diagnostic log is kept
# Said instead of failure-refused-next where an earlier turn's request was refused as written on another model too, so the stored conversation may be what is refused (BACKEND-37). Holds nothing the service wrote.
failure-refused-repeated-next = Another model refused the same conversation, so the conversation may be the cause. Run `/compact` to replace it with a summary or start a new session, and run `bravebot doctor` to see the endpoint and where the diagnostic log is kept
# Said for a configured gateway's 404 to a chat request, with the status after it. The gateway gives
# the same answer for a model id it does not have and for an account whose data-policy or privacy
# settings exclude the model, so the next step names both. Every word is this program's own.
failure-gateway-no-endpoint = the gateway has no endpoint available for this model and account
failure-gateway-no-endpoint-next = The model id may be wrong, or the data-policy or privacy settings of your account on the gateway may exclude the model; choose another model with `/model`, or check the gateway's own account settings for what the account allows
failure-backend-aichat = the Brave endpoint
failure-backend-bedrock = AWS Bedrock
failure-backend-gateway = a configured gateway
failure-backend-chatgpt = the ChatGPT account
failure-backend-xai = the xAI account
failure-conceded-cache-ttl = the cache lifetime (promptCacheTtl)
failure-conceded-breakpoints = the cache marks
failure-conceded-effort = the effort level (/effort)
failure-conceded-ceiling = the assumed reply limit (BRAVEBOT_OUTPUT_BUDGET)
failure-conceded-arguments = streamed tool arguments
failure-conceded-thinking = shown thinking
failure-conceded-service-tier = the service tier (options.serviceTier)
failure-transport = the request did not get through
# A transport failure by which part of the request it ended (BACKEND-37). Chosen from the kind of
# error the transport raised, never from its text. The gap is the figure in force for the backend:
# the one the person stated, or the default.
failure-transport-connection = the request could not connect
failure-transport-begin = the reply did not begin within the time it was given
failure-transport-idle-milliseconds = the reply went quiet for longer than the { $milliseconds } millisecond gap allowed
failure-transport-idle-seconds = the reply went quiet for longer than the { $seconds } second gap allowed
failure-transport-idle-minutes = the reply went quiet for longer than the { $minutes } minute gap allowed
# Said last after a transport failure, naming the settings that change it. The first two are for a
# request to a provider entry, the last two for an AWS account reached through the tier variables,
# which has no setting for the window a failed connection is tried again in. The setting names are
# not a translator's to reword.
failure-transport-connection-entry-next = Raise `retryWindowMs` or `maxRetries` in the options of this provider entry to keep trying a failed connection for longer
failure-transport-idle-entry-next = Raise `idleTimeoutMs` in the options of this provider entry to wait longer on a quiet reply, or `maxRetries` to send the request again more times
failure-transport-connection-variable-next = Raise `BRAVEBOT_BEDROCK_MAX_RETRIES` to try a failed connection more times
failure-transport-idle-variable-next = Raise `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` to wait longer on a quiet reply, or `BRAVEBOT_BEDROCK_MAX_RETRIES` to send the request again more times
# The same two, for a reply that went quiet on a request the client never sends again, so no retry
# count changes it and only the gap is named.
failure-transport-idle-entry-gap-next = Raise `idleTimeoutMs` in the options of this provider entry to wait longer on a quiet reply. This request is not sent again, so the retry count does not change it
failure-transport-idle-variable-gap-next = Raise `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` to wait longer on a quiet reply. This request is not sent again, so the retry count does not change it
# Said last after a transport failure. What the turn did stays in the conversation and nothing carries
# the turn on, so the next message the person sends starts from there (TURN-13).
failure-transport-continue = A new message continues from what was already done
failure-incomplete = the reply stopped before it was finished
failure-undecodable = the reply could not be read
# A failure the service reported that this build has no name for (BACKEND-37). Said with the next
# step of failure-refused-next, and holds nothing the service wrote.
failure-unrecognised = the service answered with a failure this build does not recognise
# A reply that spent its output ceiling (BACKEND-37, BACKEND-42). Each line says the limit is on one
# reply and not on the context window, since a person who reads it as the context filling up expects
# compaction to have prevented it.
failure-too-long = the model reached its output limit, which `BRAVEBOT_OUTPUT_BUDGET` raises; the limit is on one reply and not on the context window, so compaction does not change it
failure-too-long-at = the model reached its output limit of { $tokens } tokens, which `BRAVEBOT_OUTPUT_BUDGET` raises; the limit is on one reply and not on the context window, so compaction does not change it
failure-too-long-in-call = the model reached its output limit of { $tokens } tokens, which `BRAVEBOT_OUTPUT_BUDGET` raises, part way through a call to { $tool }, so the call was not made; the limit is on one reply and not on the context window, so compaction does not change it
failure-too-long-in-a-call = the model reached its output limit of { $tokens } tokens, which `BRAVEBOT_OUTPUT_BUDGET` raises, part way through a tool call, so the call was not made; the limit is on one reply and not on the context window, so compaction does not change it
failure-too-long-thinking = the model reached its output limit of { $tokens } tokens, which `BRAVEBOT_OUTPUT_BUDGET` raises, while it was still thinking; the limit is on one reply and not on the context window, so compaction does not change it
# Said last after a too-long failure, in the terminal and in the desktop window. The setting name
# in the lines above is not a translator's to reword.
failure-too-long-next = Ask for the work in smaller parts, or raise the limit in the env block of ~/.bravebot/settings.json
failure-unconfigured = nothing here was configured to send the request
failure-blocked = a gate here would not let the request out
failure-workspace = the workspace could not be used
failure-internal = something went wrong here
# Wrapped around the reason rather than written into each of them, so a status or a count of tries
# is said the same way whatever went wrong.
failure-with-status = { $what } (HTTP { $status })
failure-with-attempts = { $what }, after { $attempts } attempts
# Said after the status and the count of an unauthorized failure, so the commands come last. The
# first is for every credential but the premium key, and the second for a request that carried it.
failure-with-next = { $what }. { $next }
# The same steps joined into one sentence, for the desktop window's error card, which says a failure
# in one sentence. The step begins in lower case here.
failure-with-next-in-one = { $what }; { $next }
failure-unauthorized-next = Run `bravebot auth status` to see the sign-in or key in use, and `bravebot doctor` to see the endpoint
failure-premium-key-next = Run `bravebot auth login brave` to replace the premium key, or `bravebot auth logout brave` to send requests to the free endpoint instead. `bravebot auth status` shows the key in use
# Said last after failure-unauthorized where AWS refused the sign-in a request was signed with, in
# place of failure-unauthorized-next. $command is the command that signs in to the AWS account,
# `bravebot auth login bedrock`; it is not translated.
failure-aws-sign-in-next = Run `{ $command }` to sign in to the AWS account again, and `bravebot auth status` to see the sign-in in use
# Said last after failure-billing. Names the billing page in general words, since the provider is
# not known here, and no other model, endpoint or log, since none of them changes an account's credit.
failure-billing-next = Add credit or raise the spending limit on the billing or credit page of the account at the provider, and run `bravebot auth status` to see the key in use
# Said last after a rate limit. The first is for a request to a provider entry, which can state
# `maxRetries` in its options, the second for an AWS account reached through the tier variables, which
# states the count in `BRAVEBOT_BEDROCK_MAX_RETRIES`, and the third for every backend that has no
# place to state it.
failure-rate-limited-entry-next = Raise `maxRetries` in the options of this provider entry to wait longer, or set `fallbackModel` in ~/.bravebot/settings.json to move the turn to another model
failure-rate-limited-variable-next = Raise `BRAVEBOT_BEDROCK_MAX_RETRIES` to wait longer, or set `fallbackModel` in ~/.bravebot/settings.json to move the turn to another model
failure-rate-limited-next = Set `fallbackModel` in ~/.bravebot/settings.json to move the turn to another model, or try again later
# A failure of a ChatGPT account is said in the sentence of its own step, the one a one-shot run
# reports for it (CHATGPT-8). No count of tries is added, and a status follows only the sentence of a
# refusal that came with one.
failure-account-not-signed-in = not signed in to a ChatGPT account. Run `bravebot auth login chatgpt` to sign in
failure-account-ended = the ChatGPT sign-in has ended. Run `bravebot auth login chatgpt` to sign in again
failure-account-token-refused = OpenAI refused the ChatGPT sign-in's access token. Run `bravebot auth login chatgpt` to sign in again
failure-account-unusable = the stored ChatGPT sign-in could not be read. Run `bravebot auth status chatgpt` to see why
failure-account-usage-limit = OpenAI says this ChatGPT account has reached its usage limit
failure-account-not-permitted = OpenAI does not allow this ChatGPT account to be used this way
# A refusal that came as a 429 with a wait it asked for says the wait after its sentence. The request is
# not sent again, so the whole of the wait is ahead.
failure-account-wait =
    { $minutes ->
        [one] { $what }, and the service asked for a wait of about 1 minute
       *[other] { $what }, and the service asked for a wait of about { $minutes } minutes
    }
failure-account-renewal-refused = the ChatGPT sign-in could not be renewed: the request was refused
failure-account-renewal-rate-limited = the ChatGPT sign-in could not be renewed: the request was rate-limited
failure-account-renewal-unavailable = the ChatGPT sign-in could not be renewed: the request was met with an unavailable service
failure-account-renewal-incomplete = the ChatGPT sign-in could not be renewed: the request was answered in a shape that could not be read
failure-account-renewal-transport = the ChatGPT sign-in could not be renewed: the request was not completed


## What the desktop window says of the ChatGPT account

# One sentence each, in sentence case, saying what happened and what to do, for the window's error card,
# its run card and the model picker. They are chosen from the step that failed and repeat nothing OpenAI,
# the sign-in file or a settings file said. The window draws { $command } as code, so it is passed in and
# sent beside the sentence and is not written into the words with backticks. The terminal's sentences for
# the same failures are lower case and take the status of a refusal after them, which a card cannot.
#
# The window and an editor read the reference catalog whatever language the machine is set to
# (`bravebot-rpc` chooses en-US, `bravebot-host` and `bravebot-acp` choose none), so no program reads the
# French of these messages. They are kept so that both catalogs hold the same messages and
# contrib/untranslated-messages.txt lists no gap.
desktop-chatgpt-not-signed-in = You are not signed in to ChatGPT, so run { $command } in a terminal to sign in.
desktop-chatgpt-ended = The ChatGPT sign-in has ended, so run { $command } in a terminal to sign in again.
desktop-chatgpt-token-refused = OpenAI refused the ChatGPT sign-in's access token, so run { $command } in a terminal to sign in again.
desktop-chatgpt-unusable = The stored ChatGPT sign-in could not be read, so run { $command } in a terminal to see why.
desktop-chatgpt-renewal-refused = OpenAI refused to renew the ChatGPT sign-in, so try again later.
desktop-chatgpt-renewal-rate-limited = The ChatGPT sign-in could not be renewed because OpenAI is limiting requests, so try again later.
desktop-chatgpt-renewal-unavailable = The ChatGPT sign-in could not be renewed because OpenAI's sign-in service is unavailable, so try again later.
desktop-chatgpt-renewal-incomplete = The ChatGPT sign-in could not be renewed because the reply from OpenAI was incomplete, so try again.
desktop-chatgpt-renewal-transport = The ChatGPT sign-in could not be renewed because OpenAI could not be reached, so check the connection and try again.
desktop-chatgpt-usage-limit = OpenAI says this ChatGPT account has reached its usage limit, so try again later.
# Said where the refusal came as a 429 that asked for a wait, for either refusal, as the terminal says it.
# The request is not sent again, so the whole of the wait is ahead.
desktop-chatgpt-usage-limit-wait =
    { $minutes ->
        [one] OpenAI says this ChatGPT account has reached its usage limit, so try again in about 1 minute.
       *[other] OpenAI says this ChatGPT account has reached its usage limit, so try again in about { $minutes } minutes.
    }
desktop-chatgpt-not-permitted = OpenAI does not allow this ChatGPT account to be used this way, so use another account or another service's model.
desktop-chatgpt-not-permitted-wait =
    { $minutes ->
        [one] OpenAI does not allow this ChatGPT account to be used this way and asked for a wait of about 1 minute, so use another account or another service's model.
       *[other] OpenAI does not allow this ChatGPT account to be used this way and asked for a wait of about { $minutes } minutes, so use another account or another service's model.
    }
# What the window narrates where a turn goes on or moves on after the account failed on the way: a summary
# it could not make, and the model it moved off for the person's fallbackModel. The first is followed by the
# account's sentence above, so each line is one sentence.
desktop-compaction-failed = The conversation could not be summarised, so the turn goes on with the messages it has.
desktop-chatgpt-fell-back-rate-limited = This turn moves from { $from } to { $to } because the ChatGPT sign-in could not be renewed while OpenAI is limiting requests.
desktop-chatgpt-fell-back-unavailable = This turn moves from { $from } to { $to } because the ChatGPT sign-in could not be renewed while OpenAI's sign-in service is unavailable.
desktop-chatgpt-fell-back = This turn moves from { $from } to { $to } because the ChatGPT account could not be used.
# The model picker's warnings, one for each way the account's models could not be listed. The first is for a
# sign-in file that could not be read where a settings entry names the models, which offers no row. The
# second is for a listing that could not be read, where the picker shows the built-in list. The last two are
# for a listing the service refused in a code that names the account, where signing in again is no remedy.
desktop-chatgpt-models-unreadable = Could not load models from ChatGPT, so try again, or run { $command } in a terminal to sign in again.
desktop-chatgpt-models-compiled = Could not load models from ChatGPT, so the list shown is built in and may name a model the account cannot reach; try again, or run { $command } in a terminal to sign in again.
desktop-chatgpt-models-usage-limit = Could not load models from ChatGPT because the account has reached its usage limit, so try again later.
desktop-chatgpt-models-not-permitted = Could not load models from ChatGPT because OpenAI does not allow this account to be used this way, so use another account or another service's model.
# The model picker's warning for the xAI account's models, said where a sign-in is stored and its listing
# could not be had. The window draws { $command } as code.
desktop-xai-models-unreadable = Could not load models from xAI, so try again, or run { $command } in a terminal to sign in again.
# Said in the window's question about the accounts' models where an account's listing was read and offered
# no model this machine allows, so the account has no row to choose.
desktop-chatgpt-models-empty = The ChatGPT account offers no model this machine allows, so none of its models can be chosen.
desktop-xai-models-empty = The xAI account offers no model this machine allows, so none of its models can be chosen.

## What the desktop window says of the xAI account

# One sentence each, in sentence case, saying what happened and what to do, for the window's error card and
# its run card. They are chosen from the step that failed and repeat nothing xAI, the sign-in file or a
# settings file said. The window draws { $command } as code, so it is passed in and sent beside the sentence
# and is not written into the words with backticks. The window reads the reference catalog whatever
# language the machine is set to, so the French of these messages is read by no program and is kept so that
# both catalogs hold the same messages.
desktop-xai-not-signed-in = You are not signed in to xAI, so run { $command } in a terminal to sign in.
desktop-xai-ended = The xAI sign-in has ended, so run { $command } in a terminal to sign in again.
desktop-xai-token-refused = The xAI sign-in's access token was refused, and so was a new one, so run { $command } in a terminal to sign in again.
desktop-xai-not-permitted = The request was refused by xAI for this account, and signing in again will not change that, so check the plan at xAI or choose another model.
desktop-xai-unusable = The stored xAI sign-in could not be read, so run { $command } in a terminal to see why.
desktop-xai-renewal-refused = The xAI sign-in could not be renewed because xAI refused the request, so try again later.
desktop-xai-renewal-rate-limited = The xAI sign-in could not be renewed because xAI is limiting requests, so try again later.
desktop-xai-renewal-unavailable = The xAI sign-in could not be renewed because xAI is unavailable, so try again later.
desktop-xai-renewal-incomplete = The xAI sign-in could not be renewed because the reply from xAI could not be read, so try again.
desktop-xai-renewal-transport = The xAI sign-in could not be renewed because xAI could not be reached, so check the connection and try again.
desktop-xai-fell-back-rate-limited = This turn moves from { $from } to { $to } because the xAI sign-in could not be renewed while xAI is limiting requests.
desktop-xai-fell-back-unavailable = This turn moves from { $from } to { $to } because the xAI sign-in could not be renewed while xAI is unavailable.
desktop-xai-fell-back = This turn moves from { $from } to { $to } because the xAI account could not be used.
# The Accounts block of the desktop window's agent settings, and the sign-ins it starts. Each
# sentence is chosen from a reason alone and repeats nothing a service, a file or the AWS CLI wrote.
desktop-accounts-name-brave = Brave premium service
desktop-accounts-name-bedrock = Amazon Bedrock
desktop-accounts-name-bedrock-profile = Amazon Bedrock ({ $profile })
desktop-accounts-name-gateways = Gateways
desktop-accounts-name-chatgpt = ChatGPT account
desktop-accounts-name-xai = xAI account
desktop-accounts-misconfigured = The settings could not be read, so this could not be checked.
desktop-accounts-nowhere = This computer has no bravebot state directory to keep a sign-in in.
desktop-accounts-brave-unreadable = The stored premium key could not be read, so sign out, then enter it again.
desktop-accounts-chatgpt-unreadable = The stored ChatGPT sign-in could not be read, so sign in again or sign out.
desktop-accounts-xai-unreadable = The stored xAI sign-in could not be read, so sign in again or sign out.
desktop-accounts-bedrock-lapsed = The AWS session has ended, so sign in again.
desktop-accounts-bedrock-no-profile = The AWS CLI has no profile by this name.
desktop-accounts-bedrock-no-cli = The AWS CLI is not installed.
desktop-accounts-bedrock-undecodable = The AWS CLI's answer could not be read.
desktop-accounts-bedrock-timed-out = The AWS CLI did not answer in time, so refresh to ask again.
desktop-accounts-gateway-none-configured = This computer's managed settings allow no gateway.
desktop-accounts-gateway-unrecorded = A key is stored for this service, but no settings name it, so no session sends it.
desktop-accounts-gateway-absent = No key is set for this gateway.
desktop-accounts-gateway-key-file-unusable = The file this gateway's key file setting names { $reason }. A key stored here is used before the file.
desktop-accounts-keys-unreadable = The file of gateway keys could not be read, so it was left as it is.
desktop-accounts-not-checked = Not checked.
desktop-accounts-not-removed = The sign-in could not be removed from this computer.
desktop-accounts-sign-in-nowhere = Nothing can be stored on this computer, so the sign-in did not start.
desktop-accounts-sign-in-misconfigured = The settings could not be read, so the sign-in did not start.
desktop-accounts-sign-in-chatgpt-is-a-gateway = A gateway in the settings is named chatgpt, so the ChatGPT account cannot be signed in to as well.
desktop-accounts-sign-in-xai-is-a-gateway = A gateway in the settings is named xai, so the xAI account cannot be signed in to as well.
desktop-accounts-sign-in-stored = A sign-in is already stored, so it was left as it is.
desktop-accounts-openai-refused = OpenAI refused the sign-in, so nothing was stored.
desktop-accounts-openai-rate-limited = OpenAI is limiting requests, so nothing was stored. Try again later.
desktop-accounts-openai-unavailable = OpenAI's sign-in service is unavailable, so nothing was stored. Try again later.
desktop-accounts-openai-incomplete = The reply from OpenAI was incomplete, so nothing was stored.
desktop-accounts-openai-transport = OpenAI could not be reached, so nothing was stored. Check the connection and try again.
desktop-accounts-chatgpt-listener = The browser could not be listened for on this computer, so the sign-in did not start.
desktop-accounts-chatgpt-timed-out = The browser did not come back in time, so nothing was stored.
desktop-accounts-chatgpt-not-completed = The browser did not complete the sign-in, so nothing was stored. Try again.
desktop-accounts-chatgpt-client-changed = The browser returned a different client from the one stored, so nothing was changed. Sign out, then sign in again.
desktop-accounts-chatgpt-no-use-scope = The sign-in did not allow bravebot to use the subscription, so nothing was stored. Sign in again and allow it.
desktop-accounts-xai-refused = xAI refused the sign-in, so nothing was stored.
desktop-accounts-xai-rate-limited = xAI is limiting requests, so nothing was stored. Try again later.
desktop-accounts-xai-unavailable = xAI is unavailable, so nothing was stored. Try again later.
desktop-accounts-xai-incomplete = The reply from xAI could not be read, so nothing was stored.
desktop-accounts-xai-transport = xAI could not be reached, so nothing was stored. Check the connection and try again.
desktop-accounts-xai-denied = xAI denied the sign-in, so nothing was stored.
desktop-accounts-xai-expired = The code was not used in time, so nothing was stored.
desktop-accounts-clock = This computer's clock is set before 1970, so nothing was stored. Set the clock and try again.
desktop-accounts-not-stored = The sign-in could not be stored on this computer.
desktop-accounts-cancelled = Sign-in cancelled.
# The window's own key entry, said in its key window or under the row that asked. None names a path
# or repeats what a file holds.
desktop-accounts-key-incognito = An incognito session keeps nothing on disk, so no key can be stored.
desktop-accounts-key-nowhere = This computer has no bravebot state directory to keep a key in.
desktop-accounts-key-brave-unreadable = The stored premium key could not be read, so it was left as it is. Sign out to remove it, then enter the key again.
desktop-accounts-key-misconfigured = The settings could not be read, so no key can be stored.
desktop-accounts-key-not-offered = These settings offer no gateway by this name to store a key for.
desktop-accounts-key-cannot-record = A key for this service is sent only once your settings name it, and they cannot be changed to name it, so no key was asked for.
# Said of Google Vertex AI where no settings entry names it: its entry states a project and a location,
# which this window does not ask for.
desktop-accounts-key-needs-project = A key for Google Vertex AI is stored with the project and location it is used with, which this window does not ask for. Run bravebot auth login gateway google-vertex in a terminal, so no key was asked for.
desktop-accounts-key-empty = No key was typed, so nothing was stored.
desktop-accounts-key-stored-already = A key is stored already, so it was left as it is.
desktop-accounts-key-not-stored = The key could not be stored on this computer.
desktop-accounts-key-not-recorded = The key is stored, but your settings could not be changed to name this service, so no session sends it until they do.

# The window's sign-in to an AWS account, which runs aws sso login. The switch is
# BRAVEBOT_USE_BEDROCK, the region AWS_REGION, and the tiers the variables that name a model.
desktop-accounts-sign-in-bedrock-pinned-off = This computer's managed settings turn Bedrock off for every user, and no amazon-bedrock provider block names an AWS account, so there is nothing to sign in to.
desktop-accounts-sign-in-bedrock-off = { $switch } is set to something other than 1, which turns Bedrock off, and no amazon-bedrock provider block names an AWS account, so there is nothing to sign in to.
desktop-accounts-sign-in-no-aws-account = No AWS account is configured for Bedrock, so there is nothing to sign in to. Set { $region } and a model in one of { $tiers }.
desktop-accounts-sign-in-aws-gone = The settings no longer name this AWS account, so the sign-in did not start.
desktop-accounts-aws-no-cli = The AWS CLI is not installed, so the sign-in did not start.
desktop-accounts-aws-no-profile = The AWS CLI has no profile by this name, so the sign-in did not start.
desktop-accounts-aws-not-completed = The AWS sign-in did not complete.
desktop-accounts-aws-undecodable = The AWS CLI's answer could not be read, so the session could not be checked.
desktop-accounts-aws-still-signed-out = The AWS CLI finished signing in, and the profile still gives no credentials to sign a request with.
desktop-accounts-bedrock-recorded = Your settings set { $switch }=1 now, so a session uses Bedrock without it being exported.
desktop-accounts-bedrock-not-recorded = { $switch }=1 could not be written to your settings, so it still has to be exported for a session to use Bedrock.
desktop-accounts-bedrock-not-recorded-incognito = An incognito session records nothing, so { $switch }=1 still has to be exported for a session to use Bedrock.
desktop-accounts-bedrock-overruled = A settings file sets { $switch } to something other than 1, so a session uses Bedrock only where { $switch }=1 is exported.
desktop-accounts-bedrock-left = Your settings already name { $switch }, so they were left as they are, and a session uses Bedrock only where { $switch }=1 is exported or a project's settings set it.


## Repeating a prompt

loop-needs-a-prompt =
    /loop needs something to repeat, as in /loop 5m check the deploy, or /loop watch the build to
    let each turn say when to run again
loop-started-every =
    loop { $number }: repeating every { $every }; /loop stop { $number } ends it, and so does ctrl-c or leaving
loop-started-self-paced =
    loop { $number }: repeating at a pace each turn sets; /loop stop { $number } ends it, and so does ctrl-c or leaving
# The answer to the bare command. The line is in it because the note above scrolls away, and
# somebody asking what is repeating has usually lost sight of what they set going.
loop-active = loop { $number }, repeating: { $prompt } · { $pace } · { $when }
loop-ends-with = /loop stop <number> ends one, /loop stop alone ends the only one, and ctrl-c or leaving ends them all
loop-none =
    nothing is repeating. /loop 5m check the deploy sends a line every five minutes, /loop watch the
    build lets each turn say when to run again, and /loop stop <number> ends one of them
# The part of the row under the box that says a loop is live, which between ticks is the only thing
# on the screen that does. Short on purpose: it shares that row with the mode and the readings, and
# a part a narrow terminal has no room for is a part the row gives up.
loop-hint = looping
loop-hint-next = looping, next in { $next }
loop-hint-several = { $count } loops
loop-hint-several-next = { $count } loops, next in { $next }
loop-interval-raised = the interval was raised to { $every }, which is as fast as a loop goes
loop-interval-capped = the interval was capped at { $every }, which is as long as a loop lives
loop-full = { $count } loops are already repeating, which is as many as a session holds; /loop stop <number> ends one
loop-stop-which = { $count } loops are repeating, so /loop stop needs the number of the one to end; /loop lists them
loop-no-such = no loop is numbered { $number }; /loop lists what is repeating
loop-stopped-numbered = loop { $number } is stopped
loop-stopped-all = all { $count } loops are stopped
loop-cleared-all = all { $count } loops are stopped, because they belonged to the session that was cleared
loop-tick = loop { $number }, tick { $count }
loop-tick-quiet = { $quiet ->
    [one] loop { $number }, tick { $count }, after { $quiet } tick that found nothing
   *[other] loop { $number }, tick { $count }, after { $quiet } ticks that found nothing
    }
loop-stopped = the loop is stopped
loop-cleared = the loop is stopped, because it belonged to the session that was cleared
loop-aged-out = loop { $number } has run for a week and stopped itself
loop-unpaced = that turn did not say when to run again, so loop { $number } has stopped
loop-finished = that turn said the loop is finished, so loop { $number } has stopped
loop-busy = /loop starts with a turn of its own, so it waits until this one is done
loop-replaces-goal =
    the goal that was set has been cleared: a session works towards one thing at a time
loop-armed-by-the-turn =
    loop { $number }: looking again in { $after }, repeating what you asked; /loop stop { $number }
    ends it, and so does ctrl-c or leaving
loop-not-armed-under-a-goal =
    a later look was asked for and not started: this session is working towards a goal, and it
    does one thing at a time
loop-not-armed-under-a-watch =
    a later look was asked for and not started: this session is already watching a file, and it
    does one thing at a time

after-needs-a-delay =
    /after needs a delay and something to send, as in /after 5m check the deploy
after-started =
    sending that once, in { $delay }, as loop { $number }; /loop stop { $number } cancels it, and so does ctrl-c or leaving
after-active = loop { $number }, sending later: { $prompt } · { $when }
after-sent = sending what /after held
after-hint = sending later
after-hint-next = sending in { $next }
after-delay-raised = the delay was raised to { $delay }, which is as short as /after goes
after-delay-capped = the delay was capped at { $delay }, which is as long as /after waits

# The same answers as the desktop window draws them: rows of the transcript, in sentence case, and
# naming the window's own controls. There, a turn is stopped with Stop, and a session ends when its
# chat is closed.
desktop-loop-needs-a-prompt =
    /loop needs something to repeat, as in /loop 5m check the deploy, or /loop watch the build to
    let each turn say when to run again.
desktop-loop-started-every =
    Loop { $number } repeats every { $every }. /loop stop { $number } ends it, and so does Stop or closing the chat.
desktop-loop-started-self-paced =
    Loop { $number } repeats at a pace each turn sets. /loop stop { $number } ends it, and so does Stop or closing the chat.
desktop-loop-active = Loop { $number }: { $pace } · { $when } · { $prompt }
desktop-after-active = Loop { $number }: sent once · { $when } · { $prompt }
desktop-loop-ends-with =
    /loop stop <number> ends one, /loop stop alone ends the only one, and Stop or closing the chat ends them all.
desktop-loop-none =
    Nothing is repeating. /loop 5m check the deploy sends a line every five minutes, /loop watch the
    build lets each turn say when to run again, and /loop stop <number> ends one of them.
desktop-loop-interval-raised = The interval was raised to { $every }, which is as fast as a loop goes.
desktop-loop-interval-capped = The interval was capped at { $every }, which is as long as a loop lives.
desktop-loop-full = { $count } loops are already running, which is as many as a session holds. Type /loop stop <number> to end one.
# `which` is every stop that would work, as in "/loop stop 1 or /loop stop 2".
desktop-loop-stop-which = { $count ->
    [2] Two loops are running. Type { $which } to end one, or /loop to list them.
    [3] Three loops are running. Type { $which } to end one, or /loop to list them.
    [4] Four loops are running. Type { $which } to end one, or /loop to list them.
    [5] Five loops are running. Type { $which } to end one, or /loop to list them.
   *[other] { $count } loops are running. Type { $which } to end one, or /loop to list them.
    }
desktop-loop-stop-or = { $some } or { $last }
desktop-loop-no-such = No loop is numbered { $number }. Type /loop to list what is running.
desktop-loop-stopped-numbered = Loop { $number } stopped.
# The answers to `/watch` typed in the window (FSWATCH-13). They carry the same facts as the
# terminal's `watch-*` sentences.
desktop-watch-armed =
    Watch { $number } is on { $path }. When the file is changed, removed or created, a turn starts in this chat and may use model credits. /watch lists the watches, and /watch stop { $number } ends this one.
desktop-watch-listed = Watch { $number }: { $path } · armed by turn { $turn } · { $left } left
desktop-watch-listed-by-you = Watch { $number }: { $path } · added by you · { $left } left
desktop-watch-none =
    Nothing is being watched. /watch <path> watches a file, as a turn does when you ask to be told about one, and /watch stop <number> ends a watch.
desktop-watch-stopped = Watch { $number } stopped.
desktop-watch-no-such = No watch is numbered { $number }. Type /watch to list the active ones.
desktop-watch-already = Watch { $number } is already on { $path }.
desktop-watch-refused-directory = No watch was added on { $path }. It is a directory, and a watch is on one file.
desktop-watch-refused-unreachable = No watch was added on { $path }. This chat cannot reach that path.
desktop-watch-full =
    No watch was added. { $count } watches are already active, which is as many as a chat keeps. Type /watch stop <number> to end one.
desktop-watch-refused-under-a-loop =
    No watch was added. A loop is running, and a chat does one thing at a time that happens without anybody typing. /loop stop ends the loop.
desktop-watch-refused-under-a-goal =
    No watch was added. This chat is working towards a goal, and it does one thing at a time. /goal clear ends the goal.
desktop-watch-command-takes =
    /watch lists what this chat is watching, /watch <path> watches that file, and /watch stop <number> ends the watch with that number.
desktop-after-needs-a-delay = /after needs a delay and something to send, as in /after 5m check the deploy.
desktop-after-started =
    Sending once in { $delay } as loop { $number }. /loop stop { $number } cancels it, and so does Stop or closing the chat.
desktop-after-delay-raised = The delay was raised to { $delay }, which is as short as /after goes.
desktop-after-delay-capped = The delay was capped at { $delay }, which is as long as /after waits.


## Working towards a condition

goal-set =
    working towards: { $condition }. Nothing runs until you send something; from then on each
    turn is judged against it. Ctrl-c takes it off, and so does leaving
goal-replaced = the goal that was set has been replaced
goal-cleared = the goal is cleared
goal-paused =
    the goal is paused: turns are not judged against it until /goal resume, and /goal clear
    still takes it off
goal-already-paused = the goal is already paused; /goal resume arms it again
goal-resumed = the goal is resumed: the next turn is judged against it again
goal-not-paused = the goal is not paused
goal-none =
    no goal is set. /goal <condition> sets one, as in /goal cargo test exits 0, and /goal clear
    takes it off again
goal-active = working towards: { $condition }
goal-last-check = the last check said: { $reason }
goal-usage = it has run for { $elapsed } and the session has spent { $tokens } since it was set
goal-never-checked = nothing has been judged against it yet
goal-not-met = the goal is not met yet: { $reason }
goal-not-met-unsaid = the goal is not met yet, and the check did not say what is missing
goal-met = the goal is met: { $reason }
goal-met-unsaid = the goal is met
goal-impossible = the goal cannot be met, so it is cleared: { $reason }
goal-unreadable =
    the check did not answer with a verdict, so there is nothing to act on and the goal is
    cleared
goal-quarantined =
    this conversation has met untrusted content, so a verdict about it is not something this
    program may act on; the goal is cleared
goal-spent =
    the goal has sent the work back { $rounds } times without being met, and has stopped rather
    than carrying on
goal-stalled =
    the goal has sent the work back without a turn making a tool call, and has stopped sending
    it; it is still set, and your next prompt is judged against it
goal-failed = the goal could not be checked ({ $problem }), so it is cleared
goal-ended-unexpectedly = the goal check ended unexpectedly
goal-replaces-loop =
    the loop that was running has been stopped: a session works towards one thing at a time


## What the desktop window says of /goal

desktop-goal-set =
    Working towards: { $condition }. Nothing runs until you send something. From then on each turn
    is judged against it, and /goal clear takes it off.
desktop-goal-replaced = The goal that was set has been replaced.
desktop-goal-replaces-watches =
    The watches that were running have been stopped, because a chat works towards one thing at a
    time.
desktop-goal-replaces-loops =
    Every loop that was running has been stopped, because a chat works towards one thing at a
    time.
desktop-loop-replaces-goal =
    The goal that was set has been cleared, because a chat works towards one thing at a time.
desktop-goal-cleared = The goal is cleared.
desktop-goal-paused =
    The goal is paused. Turns are not judged against it until /goal resume, and /goal clear still
    takes it off.
desktop-goal-already-paused = The goal is already paused. /goal resume arms it again.
desktop-goal-resumed = The goal is resumed. The next turn is judged against it again.
desktop-goal-not-paused = The goal is not paused.
desktop-goal-none =
    No goal is set. /goal <condition> sets one, as in /goal cargo test exits 0, and /goal clear
    takes it off again.
desktop-goal-active = Working towards: { $condition }
desktop-goal-last-check = The last check said: { $reason }
desktop-goal-usage = It ran for { $elapsed } and the chat spent { $tokens } since it was set.
desktop-goal-never-checked = Nothing has been judged against it yet.
desktop-goal-not-met = The goal is not met yet: { $reason }
desktop-goal-not-met-unsaid = The goal is not met yet, and the check did not say what is missing.
desktop-goal-met = The goal is met: { $reason }
desktop-goal-met-unsaid = The goal is met.
desktop-goal-impossible = The goal cannot be met, so it is cleared: { $reason }
desktop-goal-unreadable =
    The check did not answer with a verdict, so there is nothing to act on and the goal is
    cleared.
desktop-goal-quarantined =
    This chat has met untrusted content, so a verdict about it is not something this program may
    act on. The goal is cleared.
desktop-goal-spent =
    The goal has sent the work back { $rounds } times without being met, and has stopped rather
    than carrying on.
desktop-goal-stalled =
    The goal has sent the work back without a turn making a tool call, and has stopped sending it.
    It is still set, and your next message is judged against it.
desktop-goal-failed = The goal could not be checked ({ $problem }), so it is cleared.
desktop-goal-ended-unexpectedly = The goal check ended unexpectedly.


## What the desktop window says of the agent a chat runs under (ADDRESS-3, ADDRESS-13)

# The notes shown once, when a chat's first turn settles its agent. $agent is a definition's name.
desktop-agent-standing =
    Every turn runs under { $agent }. Type @ and a name to use another agent for one turn.
desktop-agent-by-setting =
    Every turn runs under { $agent }, chosen by the agent setting. Type @ and a name to use another agent for one turn, or pick one in the message box before a new chat's first turn.
desktop-agent-gone = The agent { $agent } no longer exists, so this chat runs without an agent.
desktop-agent-setting-gone =
    The agent { $agent }, named by the agent setting, does not exist, so this chat runs without an agent.
# Why a pick or a turn was refused. Nothing was sent.
desktop-agent-missing = The agent { $agent } no longer exists. Pick another agent.
desktop-agent-model-not-allowed =
    { $agent } uses { $model }, which this computer's managed settings do not allow. Pick another agent.
desktop-agent-model-retrieves =
    { $agent } uses { $model }, which searches the web before it replies, so it is not requested. Pick another agent.
desktop-agent-model-unconfigured =
    { $agent } uses { $model }, and no provider named { $id } is set up. Pick another agent or add the provider in Settings.
desktop-agent-model-needs-sign-in =
    { $agent } uses { $model }, which needs a sign-in. Pick another agent or sign in from Settings.


## Being told when a file changes

watch-armed =
    watch { $number } is on { $path }: you will be told when it is written to, removed or appears,
    with no turn running. /watch lists them, /watch stop { $number } ends this one, and ctrl-c
    ends them all
watch-not-armed-under-a-loop =
    a watch on a file was asked for and not armed: a loop is running, and a session does one
    thing at a time that happens without anybody typing
watch-not-armed-under-a-goal =
    a watch on a file was asked for and not armed: this session is working towards a goal, and it
    does one thing at a time
watch-not-armed-full =
    a watch on a file was asked for and not armed: { $count } are already live, which is as many
    as a session keeps. /watch stop <n> ends one
watch-not-armed-unreadable =
    a watch on { $path } was asked for and not armed: that path cannot be looked at from here
watch-refused-under-a-loop =
    no watch is armed: a loop is running, and a session does one thing at a time that happens
    without anybody typing. /loop stop ends the loop
watch-refused-under-a-goal =
    no watch is armed: this session is working towards a goal, and it does one thing at a time.
    /goal clear ends the goal
watch-refused-unreadable =
    no watch is armed on { $path }: this session cannot reach that path
watch-already = watch { $number } is already on { $path }
watch-refused-directory =
    no watch is armed on { $path }: it is a directory, and a watch is on one file
watch-fired =watch { $number }: { $path } looks written to
watch-fired-removed = watch { $number }: { $path } no longer exists
watch-fired-appeared = watch { $number }: { $path } now exists
watch-listed = watch { $number }: { $path }, armed by turn { $turn }, { $left } left
watch-listed-by-you = watch { $number }: { $path }, armed by you, { $left } left
watch-none =
    nothing is being watched. /watch <path> arms a watch on a file, as a turn does when you ask
    to be told about one, and /watch stop <n> ends one
watch-no-such = there is no watch { $number }. /watch lists the live ones
watch-command-takes =
    /watch lists what this session is watching, /watch <path> arms a watch on that file, and
    /watch stop <n> ends the one with that number
watch-stopped = watch { $number } is stopped
watch-stopped-with-its-turn =
    watch { $number } is stopped, since stopping the turn it started is how you say you have
    finished with it
watch-aged-out = watch { $number } has been on for a week and has stopped itself
watch-out-of-reach =
    watch { $number } is stopped: this session no longer reaches the path it was on
watches-stopped = { $count ->
    [one] { $count } watch is stopped
   *[other] { $count } watches are stopped
    }
watches-replaced = { $count ->
    [one] { $count } live watch has ended: a session does one such thing at a time
   *[other] { $count } live watches have ended: a session does one such thing at a time
    }
watches-cleared = { $count ->
    [one] { $count } live watch has ended with the conversation it was armed in
   *[other] { $count } live watches have ended with the conversation they were armed in
    }

## The checkouts a delegate kept

checkouts-listed = { $id }: made for delegate { $delegate } of commit { $commit }, at { $path }
# The size is a number of kilobytes, megabytes or gigabytes.
checkouts-size = { $id }: it took { $size } on disk when its delegate ended
checkouts-size-partial =
    { $id }: it took at least { $size } on disk when its delegate ended, since not all of it could be measured
checkouts-size-unmeasured = { $id }: its size is measured when its delegate ends
# The remote is a remote branch as git names it, such as origin/main.
checkouts-pushed =
    { $id }: on branch { $branch }, and { $remote } is at the same commit, so that commit is pushed
checkouts-detached-pushed =
    { $id }: on no branch, and { $remote } is at the same commit, so that commit is pushed
checkouts-unpushed = { $id }: on branch { $branch }, at a commit no remote branch is at
checkouts-detached-unpushed = { $id }: on no branch, at a commit no remote branch is at
checkouts-head-unread =
    { $id }: which commit it is at could not be read, so whether that commit is pushed is not known
checkouts-nothing-done = { $id }: nothing was recorded done in it
# Followed by the names of the files written, separated by commas, which are left as they are.
checkouts-written = { $id }: written in it: { $paths }
checkouts-more = { $count } more
checkouts-referenced = { $count ->
    [one] { $id }: { $count } write through a reference, whose path was not recorded
   *[other] { $id }: { $count } writes through a reference, whose paths were not recorded
    }
checkouts-unread =
    { $id }: its status was not read, so a file changed other than by a write is not named here
checkouts-none =
    this session keeps no checkout. A delegate given one keeps it when something was done in it
# The path is where the directory is, and is left as it is.
checkouts-unlisted =
    { $id } at { $path }: no session record lists it, and another session may be using it. If none is, delete the directory and run git worktree prune to remove it
checkouts-no-such = this session keeps no checkout { $id }. /checkouts lists the ones it keeps
checkouts-command-takes =
    /checkouts lists the checkouts this session keeps, /checkouts apply <n> [path ...] brings back
    the files written in the one with that number, or only the paths named, and /checkouts remove <n>
    removes it
# Followed by a line for each file, as the write gate worded it.
checkouts-applied = files from checkout { $id } were brought back:
checkouts-not-applied = nothing from checkout { $id } was brought back:
checkouts-applied-not-rewound = /undo does not cover these files, since there is no turn it can go back to.
checkouts-removed = checkout { $id } at { $path } is removed
checkouts-not-removed = checkout { $id } at { $path } could not be removed, and is still kept
checkouts-worked-from =
    checkout { $id } at { $path } is kept, since the working directory or a directory added with /add-dir is inside it
checkouts-kept = checkout { $id } is kept
## The memory each definition keeps

memory-none = no definition loaded here keeps a memory
# The definitions that keep no memory because the working directory is the home directory or
# inside it, for the terminal client's /memory. The names are the definitions' own, joined with a
# comma.
memory-left-in-home = Definitions that keep no memory because this session's working directory is your home directory, or is ~/.bravebot or inside it: { $names }. Start bravebot in a project directory to give them one
# The path is where the memory is kept, and is left as it is.
memory-withheld = { $name }: { $path }, withheld, since the map does not trust that path
memory-withdrawn = { $name }: { $path }, withdrawn by you, so it is not offered as live. /memory restore { $name } offers it again
memory-withheld-recorded =
    { $name }: { $path }, withheld, since a write left that path untrusted and the record of it still names the path
memory-not-read = { $name }: { $path }, not read, since it is a link, is reached through one or is not a file
memory-empty = { $name }: { $path }, nothing kept there yet
memory-kept = { $name }: { $path }, a file is kept there

## The rules and facts kept (RECALL-11)

memory-no-rules = no rules are kept
memory-rules-file =
    { $lines ->
        [one] rules: { $path }, 1 line
       *[other] rules: { $path }, { $lines } lines
    }
memory-rules-file-more = rules: { $path }, more than { $lines } lines
memory-verified-never = never
memory-no-facts = no facts are kept
memory-fact = fact { $key }: { $scope }, from { $source }, { $label }, verified { $verified }, { $standing }
memory-scope-project = this project
memory-scope-everywhere = every project
memory-source-person = the person
memory-source-agent = the agent
memory-label-public = public
memory-label-private = private
memory-standing-live = live
memory-standing-superseded = superseded by { $by }

remove-checkout-title = remove this checkout?
remove-checkout-which = checkout { $id }, made for delegate { $delegate }, is at
remove-checkout-explained =
    Something was done in it, and nothing brings that work back here. Removing it deletes the
    directory and whatever is in it.
remove-checkout-yes = remove it
remove-checkout-no = keep it

memory-command-takes =
    /memory lists each definition's memory, /memory show <name> [--as-of YYYY-MM-DD] shows the
    records of one holding on a date, /memory delete <name> <number> deletes one of them,
    /memory withdraw <name> stops offering the memory of the definition with that name, and
    /memory restore <name> offers it again
memory-withdraw-unknown = no definition loaded here keeps a memory named { $name }
memory-withdraw-done = the memory of { $name } is withdrawn
memory-restore-not-withdrawn = the memory of { $name } is not withdrawn
memory-restore-done = the memory of { $name } is offered again
memory-withdraw-failed = could not record the change to the memory of { $name }
memory-withdraw-no-home = no state directory is kept for this session, so a withdrawal would not last
memory-withdraw-incognito = an incognito session writes nothing, so a withdrawal would not last

## The dated records of one definition's memory, shown and deleted with /memory

# The date is written YYYY-MM-DD. $count is how many records hold on that date.
memory-records-heading =
    { $count ->
        [0] memory of { $name } on { $date }: no record holds
        [one] memory of { $name } on { $date }: 1 record holds
       *[other] memory of { $name } on { $date }: { $count } records hold
    }
# The number is what /memory delete takes. The date is the first day the record holds.
memory-record = record { $id }, from { $from }
# The second date is the first day the record no longer holds.
memory-record-until = record { $id }, from { $from } until { $until }
# Heads the text of the file that belongs to no record.
memory-records-notes = text outside any record, which has no date and cannot be deleted here
memory-records-unread =
    { $count ->
        [one] 1 line looks like a record line and cannot be read, so it is shown as text
       *[other] { $count } lines look like record lines and cannot be read, so they are shown as text
    }
# "memoryRecords: true" is a line of the definition's file.
memory-records-not-kept = { $name } does not keep its memory as dated records, which a memoryRecords: true line in its definition asks for
# The value is what the person typed after --as-of.
memory-records-bad-date = { $date } is not a date written YYYY-MM-DD
memory-records-denied = a deny rule in your settings covers the memory of { $name }, so nothing was done
# The error is the operating system's or the workspace's own words.
memory-records-failed = could not do that to the memory of { $name }: { $error }
memory-delete-no-record = the memory of { $name } has no record { $id }
memory-delete-already = record { $id } of the memory of { $name } is already deleted
memory-delete-kept = record { $id } of the memory of { $name } is kept
# The path is the memory's file.
memory-delete-done = record { $id } of the memory of { $name } is marked deleted. Its text is still in { $path }
memory-delete-changed = the memory of { $name } is not what you were shown, so nothing was deleted
delete-record-title = delete this record?
delete-record-which = record { $id } of the memory of { $name }, from { $from }
# Stands where the record's text would, for a record with nothing written in it.
delete-record-empty = (this record has no text)
delete-record-explained =
    A line marking it deleted is added to the file, so /memory show leaves it out and a run is told
    it is deleted. Its text stays in the file.
delete-record-yes = delete it
delete-record-no = keep it

## Where a line sent while something runs is going, beside the mark under it

# At most 26 characters each: the last row also carries the key that sends everything now, and the
# two have to fit one 80-column row together. Longer, and these words are the ones left out.
#
# A prompt the running turn reads once its current round's calls are done.
queued-into-this-turn = into this turn, next round
# A prompt that nothing running will read, which starts a turn when what is running ends.
queued-its-own-turn = a new turn after this
# A prompt behind one of those, which the turn that one starts reads at its first round.
queued-into-the-next-turn = into the next turn
# A command: carried out by this program when what is running ends, rather than sent into it.
queued-carried-out = carried out after this
# A command line: run by the person's own shell, whose output then reaches the model.
queued-run = run in your shell
# A command that would have been carried out as typed, but for a line waiting ahead of it. $line is
# that line, from the two messages below where it is not a command. Same width limit as above.
queued-carried-out-after = after { $line }
# What a waiting prompt is called where a command is said to wait behind it.
queued-a-prompt = the prompt before it
# What a waiting command line is called where a command is said to wait behind it.
queued-a-shell-line = the shell line before it
# The word at the right of a waiting line that removes it from the queue, and the word on the
# oldest line that removes every line waiting. Each is drawn in the columns the line leaves, so they
# stay short.
queued-remove = remove
queued-clear-all = clear all
# The row after the last waiting line drawn, said where more lines wait than the rows beneath the box
# hold. $count is how many are not drawn. It may share the row with the key that sends the queue now,
# so it stays short.
queued-more = { $count ->
    [one] and 1 more waiting
   *[other] and { $count } more waiting
    }

## Pasting, dropping and attaching

paste-arrived-empty =
    that paste arrived empty: the terminal hands over text only, so a picture needs { $chord }
paste-not-a-command = a picture is not a command: leave shell mode to paste one
paste-not-with-a-command =
    a picture does not go with that command: send it in a prompt for it to be seen
paste-with-the-first-tick =
    that picture goes with the first tick of this loop; the ones after it say it was pasted
paste-too-large = that picture is { $size }, and a paste carries at most { $limit }
attachment-too-large = { $name } is { $size }, and an attachment carries at most { $limit }
paste-nothing-on-clipboard = there is nothing on the clipboard to paste
paste-files-refused =
    a copied file's name is not text or holds a line break, so none of the files were pasted
return-not-pressed =
    that return arrived with other keys, so it was not a press: press Enter to send this line, or Escape to clear it
# Said when Enter is pressed mid-turn on a line that begins with `!`. The line stays in the box.
shell-mode-idle-only =
    shell mode is available at an idle prompt only, so this line was not sent: it stays in the box
leave-not-pressed =
    that arrived with other keys, so it was not a press: press it again to leave
suspend-not-pressed =
    that arrived with other keys, so it was not a press: press it again to suspend
suspend-failed = could not suspend the session: { $reason }
# Said under the box while the turn runs that the bare word exit or quit began, which other terminal
# agents leave on and which here is a prompt for the model. A turn is running, so the first way out
# it names is the one that stops it. Drawn at the right of the hint row, where the parts of the line
# are fitted to the room it leaves: kept short enough that any one permission mode name still fits
# beside it on a row eighty columns wide.
leave-word-sent = Sent as a prompt; ctrl-c stops it, /exit leaves
# Said under the box while the turn runs that began on a command typed with words after it where the
# command takes no argument, such as /model followed by a model name. Those words make the line a
# prompt, so it went to the model and the command did not run; the bare command is what runs it.
# Drawn at the right of the hint row like leave-word-sent, and kept about as wide as it so the vi
# mode and any one permission mode name still fit beside it on a row eighty columns wide. The bare
# word is the command typed alone, which is what runs it.
command-sent-as-prompt = Prompt sent; ctrl-c stops it; bare word runs it
prompt-file-unreadable =
    /{ $name } is a prompt file that could not be read as text, so the line was not sent: { $path }
prompt-file-too-large =
    /{ $name } is a prompt file over 64 KiB, so the line was not sent: { $path }
prompt-file-empty =
    /{ $name } is a prompt file with nothing in it, so the line was not sent: { $path }
prompt-file-agent-not-a-name =
    /{ $name } is a prompt file whose agent is not a single word, so the line was not sent: { $path }
prompt-file-model-not-a-name =
    /{ $name } is a prompt file whose model is not a single word, so the line was not sent: { $path }
prompt-file-agent-and-model =
    /{ $name } is a prompt file that names both an agent and a model, and the box holds one form, so the line was not sent: { $path }
prompt-file-begins-with-a-command =
    /{ $name } is a prompt file that begins with a command, which a file may not start, so the line was not sent: { $path }
# A prompt file in a project's own prompts directory that the trust map no longer vouches for,
# which is what a turn writing untrusted bytes to it leaves. Your own file of the same name is not
# read in its place, so the note says the line was not sent rather than naming a second file.
prompt-file-not-vouched-for =
    /{ $name } is a prompt file of this project that nothing vouches for, so the line was not sent: { $path }
paste-folded = { $lines ->
    [one] [Pasted text #{ $number } +{ $lines } line]
   *[other] [Pasted text #{ $number } +{ $lines } lines]
    }
paste-invisible-removed = { $count ->
    [one] removed { $count } invisible character from that paste
   *[other] removed { $count } invisible characters from that paste
    }
cli-prompt-invisible-removed = { $count ->
    [one] removed { $count } invisible character from the prompt -i gave
   *[other] removed { $count } invisible characters from the prompt -i gave
    }
drop-name-not-written =
    a dropped or copied file's name holds a control character or one a terminal draws as nothing, so no path was written into the command
kilobytes = { $size } KB
megabytes = { $size } MB
gigabytes = { $size } GB


## Running a command the person typed

command-thread-stopped = the command's thread stopped unexpectedly
command-reported-a-failure = the command reported a failure
command-output-incomplete-stdout = reading what it printed to standard output failed partway through, so what is shown is not all of it
command-output-incomplete-stderr = reading what it printed to standard error failed partway through, so what is shown is not all of it
command-output-incomplete-both = reading what it printed failed partway through on both standard output and standard error, so what is shown is not all of it


## Shortening a long conversation

compact-stopped = summarising was stopped; the conversation is as it was
compact-ended-unexpectedly = the summary ended unexpectedly
compact-done =
    summarised { $summarised } earlier messages, keeping the last { $kept } as they are
compact-nothing-to-do = there is nothing to summarise yet
compact-failed = the conversation could not be summarised: { $problem }
# Said by a turn that asked for a summary and did not get one, which carries on with the history it has.
compact-failed-and-continuing = the conversation could not be summarised: { $problem }; continuing with the existing context
turn-ended-unexpectedly = the turn ended unexpectedly


## Asking something beside the work

btw-needs-a-question = /btw takes the question to ask, which the conversation will not read
btw-stopped = the question was stopped
btw-nothing-sent-yet = /btw has nothing to read yet: the turn has not sent its first request
btw-no-files-beside-a-turn = /btw does not read dropped files while a turn runs; ask again when it has ended
btw-one-at-a-time = a question is already being answered beside the turn; ask again when it has
btw-ended-unexpectedly = the question ended unexpectedly
btw-failed = the question could not be answered: { $problem }
# Said when a question typed during a turn goes out. Its answer is a row of the agents list and not
# a line among the turn's, so this is the only place that says the question is out. The chord is the
# one that opens the list.
btw-asked-beside-a-turn = answering your /btw question beside the turn; { $chord } opens the answer when it is ready
# Said when that answer is in, whether the turn is still running or has ended. The row it became is
# otherwise announced only by a count on the bottom line, which a narrow terminal drops.
btw-answered-beside-a-turn = your /btw question is answered; { $chord } opens it

handoff-needs-a-goal = /handoff takes the next piece of work, which the brief is written for
handoff-nothing-to-hand-off = nothing to hand off yet: the session has no record until its first turn ends
handoff-ready = the brief is in the box. Edit it, then Enter starts a new session from it, or Esc drops it. The file decisions and permissions given here do not carry over
handoff-untrusted = the brief was not offered: this conversation has met something untrusted, so the new session would not be starting from what the planner could have held
handoff-failed = the brief could not be written: { $problem }
handoff-stopped = the brief was stopped
commit-message-usage = /commit-message takes --staged or --range <a>..<b>, then any words about the format you want
commit-message-nothing = there is nothing to draft a message for: the changes named show no file
commit-message-credential = the changes hold what looks like a credential, so no part of them was sent to a model
commit-message-none-written = the model did not mark where the message begins, so there is no draft
commit-message-ready = the draft is in the box. Edit it, then Enter sends it to the planner as your prompt, or Esc drops it. The planner has not seen the diff
commit-message-partial = the changes were longer than one read takes, so the draft describes the part that was read
commit-message-failed = the commit message could not be drafted: { $problem }
commit-message-stopped = the commit message was stopped
commit-message-untrusted = no draft was written: the diff touched a path nobody has vouched for, so it was not sent to a model
handoff-started = handed off: this is a new session, and the earlier one is as it was. To return to it, run `bravebot --resume { $id }`

enhance-ready = the enhanced line is in the box. Edit it, then Enter sends it, or Esc puts back what you wrote
enhance-ready-vi = the enhanced line is in the box. Edit it, then Enter sends it, or Ctrl-C puts back what you wrote
enhance-invisible-removed = { $count ->
    [one] removed { $count } invisible character from the enhanced line
   *[other] removed { $count } invisible characters from the enhanced line
    }
enhance-untrusted = the enhancement was not offered: this conversation has met something untrusted, so the rewrite would not be words the planner could have held
enhance-unusable = the enhancement was not offered: it came back empty or longer than { $limit } characters
enhance-line-changed = the enhancement was not offered: the line changed while it was being written
enhance-failed = the line could not be enhanced: { $problem }
enhance-stopped = the enhancement was stopped
enhance-not-a-command = { $key } rewrites a prompt, and a line that begins with / is a command or a skill, so it was left as written
enhance-not-with-a-picture = { $key } rewrites words, and this line holds a picture or a dropped file, so it was left as written
enhance-too-long = { $key } rewrites a line of up to { $limit } characters, and this one is longer, so it was left as written

# What the session says about a manifest run started from it. The plan, each step and the reply are
# shown as they happen, so what is left to say is that a run is starting, where it was written down,
# and what went wrong where something did. That a run is not a turn of the conversation is what the
# mode is for rather than news about this run, so it is not said here.
manifest-needs-a-task = /manifest takes the task to plan, as in /manifest summarise the docs
manifest-began = planning the whole task first; the session waits here until the run ends
manifest-ended-unexpectedly = the run ended unexpectedly
manifest-failed = the run stopped: { $problem }
manifest-run-result = the run's result
manifest-recorded = recorded as { $id }; read it again with bravebot --resume { $id }

# What a session says about running a recipe, a plan the person wrote and kept in their state
# directory: the question for an input the line left out, the line that says the run began, and
# what /workflow says of itself.
recipe-ask-title = your recipe is asking
recipe-ask-header = recipe input
recipe-ask-input = { $recipe } needs a value for { $input }
recipe-began = running the recipe { $name }; the session waits here until the run ends
command-workflow = Run one of your recipes: a plan you wrote and kept
workflow-usage = /workflow run takes a recipe's name and its inputs, as in /workflow run tidy note=notes.md
workflow-takes-no-pictures = /workflow takes no pictures or files: a recipe asks no planner, so nothing would read them
bots-layout-refuses-workflow = /workflow is not available in the bots layout.

# Why a recipe did not run. A recipe is run with --recipe { $name } or with /workflow run. Nothing
# has run when one of these is printed.
recipe-bad-name = "{ $name }" is not a recipe name. A name is lowercase letters, digits and hyphens, and does not start with a hyphen.
recipe-not-an-input-word = a recipe takes its inputs as name=value, and "{ $word }" is not one
recipe-input-given-twice = the input { $input } was given twice
recipe-input-quote = the value of the input { $input } has a double quote that does not end it: close the quote and leave a space after it
recipe-no-state-directory = recipes are read from the state directory, and this run keeps none
recipe-not-found = there is no recipe named { $name } in { $directory }
recipe-names = your recipes: { $names }
recipe-reached-through-the-workspace = { $path } is not run: it is reached through the workspace, where the file tools can write it. A recipe is a file in the state directory, outside the workspace and not a link into it.
recipe-unreadable = { $path } could not be read: { $why }
recipe-too-large = { $path } is too large to be a recipe
recipe-malformed = the recipe is not the JSON a recipe is: { $detail }
recipe-too-many-steps = the recipe has more than { $most } steps
recipe-bad-input-name = "{ $input }" is not an input name. A name is letters, digits, underscores and hyphens, and starts with a letter or an underscore.
recipe-input-undeclared = the recipe declares no input named { $input }
recipe-inputs-missing = the recipe needs a value for: { $inputs }
recipe-placeholder-unknown = the recipe has a placeholder for { $input } and declares no input of that name
recipe-input-not-a-file = the input { $input } names a file, and "{ $value }" is not a relative path to a file in the workspace

# What /init says when the project already has the file it would write.
init-already-there = { $file } already exists here, so /init leaves it alone

# What /review says when the target it was given names nothing it can use.
review-usage = Usage: /review [staged | since <ref> | commit <ref> | pr <number or URL>] [what to look at]

# What /help says when it is typed with no question.
help-usage = Usage: /help <question>, such as /help how do I stop a background job. Type / for the commands

# What /changelog puts above the notes: the version that is running, or the newest release where
# this build's own version has no notes, or nothing where the build carries none at all.
changelog-heading = What changed in { $version }
changelog-newest = No release notes are carried for { $running }. The newest are for { $version }
changelog-none = No release notes are carried in this build

# What the session says about a definition a person addressed with /agent. Every name here is one
# the session resolved from a source somebody vouched for, so it may be printed; it is never offered
# as a completion.
agent-needs-a-task = /agent { $name } takes the task to do, as in /agent { $name } review the diff
agent-resolved = this session resolved { $names }; address one with /agent <name> <task>
# What `/agent <name> details` says about one definition: the two runs side by side. It starts no run
# and sends nothing. The tool names are the program's own, and a server's tools are named as a turn
# offers them (mcp__<server>__<tool>), from a list the session settled; the definition's name and
# origin are the ones the driver matched.
agent-details-heading = { $name } ({ $kind }, from { $origin })
agent-details-direct = addressed by you, it is offered: { $tools }
agent-details-delegated = started by a planner, it is offered: { $tools }
agent-details-no-delegated-run = a planner does not start it, so there is no delegated run to compare
agent-details-no-tools = no tools
agent-details-writes-nowhere = it writes nowhere
agent-details-writes-working-directory = it writes in your working directory
agent-details-writes-working-directory-limited = it writes in your working directory, only the files its writes lines cover
agent-details-writes-working-directory-limited-programs = it writes in your working directory, only the files its writes lines cover, a limit that does not cover what programs write
agent-details-writes-own-checkout = it writes in a checkout of its own
agent-details-writes-own-checkout-limited = it writes in a checkout of its own, only the files its writes lines cover
agent-details-writes-own-checkout-limited-programs = it writes in a checkout of its own, only the files its writes lines cover, a limit that does not cover what programs write
agent-details-difference-direct = { $tool } is offered when you address it and not to a delegate: { $why }
agent-details-difference-delegated = { $tool } is offered to a delegate and not when you address it
agent-details-why-session-only = it acts on your session, so no delegate is given it
agent-details-why-own-checkout = a delegate given a checkout of its own does not call a language server
agent-details-why-answer-shape = its definition declares an answer shape, so a delegate of it is asked once and is given no tools
agent-details-why-held-back = your session has not loaded it, and a delegate is sent your session's tool list and cannot load it itself
agent-details-why-asked-every-call = its server is declared to ask you about every call, and a delegate cannot ask you
agent-details-why-nothing-to-load = a delegate of it has nothing it can load with it
agent-details-why-other = a delegate's tool list leaves it out
agent-details-servers-unsettled = the tools of { $servers } are not listed, since nobody has been asked about that server's tools yet
agent-details-unavailable = { $name } cannot be shown: nothing could be worked out about what it would be offered
agent-no-such-definition = there is no definition called { $name }; this session resolved { $names }
# Drawn above a reply from an addressed turn. The name is the one the driver matched, never
# anything the reply says about itself.
agent-answered = { $name } answered
# Said when a session started with --agent opens, after the directory's trust is settled (CLI-17).
session-working-under =
    every turn is addressed to { $definition }; /agent <name> <task> addresses another for one turn
# Said after the line above where the agent setting, not --agent, chose the definition (ADDRESS-13).
session-working-under-by-setting =
    the agent setting chose this definition; --agent <name> chooses another for the session
# Said after the lines above for each turn of another session in this directory that was addressed
# to the definition for that turn alone, newest first (SESSION-39). The title is that session's, the
# time is how long ago the turn was asked, and the reply is the start of what the definition said.
session-addressed-elsewhere = { $definition } answered in "{ $title }" { $when }: { $reply }
# The line above for a turn whose record holds no reply.
session-addressed-elsewhere-unanswered = { $definition } was asked in "{ $title }" { $when } and did not answer
# Said after the lines above when more turns were addressed to the definition than they list.
session-addressed-elsewhere-more =
    { $count ->
        [one] and 1 more turn; /resume lists the sessions
       *[other] and { $count } more turns; /resume lists the sessions
    }
# Said when the agent setting names a definition this session did not resolve. The reason follows in
# the next line, and the session goes on without one.
session-agent-setting-gone =
    the agent setting names { $definition }, which this session did not resolve: every turn is the
    session's own, with the tools and model it would have without --agent
# Said when a resumed session was started under a definition that cannot be used now. The reason
# follows in the next line. The name is the one the driver recorded from the person's --agent.
session-recorded-definition-gone =
    this session was started under { $definition }, and the narrowing is gone: every turn from here
    is the session's own, with the tools and model it would have without --agent
# Said for /model in a session started with --agent under a definition that names a model.
session-model-is-the-definitions =
    every turn is addressed to { $definition }, which asks for { $model }, so /model has nothing to
    change; start bravebot without --agent to pick a model
# Said where --model and a definition that names a model are both in force. The definition's name
# and its model are the words of a vouched-for file.
agent-model-outranked =
    { $definition } asked for { $model }, and --model outranks it, so this run asked for the model
    the command line named
# Said where a project's output style was picked and the turn could not read it: the trust map no
# longer vouches for the file, or it is no longer a style. The name is what the person typed.
agent-style-not-used =
    the { $style } style was not used: its file is not trusted or is no longer a style, so this turn
    opened with the usual words
# Said where the skill the person put in force with /mode could not be applied to a turn: it is no
# longer found, or its file is no longer trusted. The turn goes on without it. The skill is the name
# the person typed.
agent-skill-mode-not-used =
    the { $skill } mode was not applied: its skill is not found or not trusted, so this turn ran
    without it
# Said where a turn is addressed to a definition whose isolation line asks for a checkout of its
# own. Only a delegate is given one, so the person's own turn works in their working directory. The
# definition's name is the word of a vouched-for file.
agent-checkout-not-applied =
    { $definition } asks for a checkout of its own, which only its delegates are given, so this turn
    works in your working directory


## The opening screen

# What this platform can enforce over a process that runs code we did not write, not something the
# session is running inside: the agent's own work and the programs a person asks for are outside any
# such boundary. /status carries the second half of that, which there is no room for here.
opening-confinement = confinement available: { $level }
opening-network-closed = network closed
opening-filesystem-rules = filesystem rules in force
opening-path-sockets-reachable = programs reach sockets with a path: D-Bus, SSH agent, docker.sock
opening-invitation = Ask a question about this workspace.
opening-tip-of-the-day = Tip of the day
tip-shell-mode-title = Run your own shell commands with ! or !!
tip-shell-mode-body = Start a line with ! in the terminal to run a shell command yourself and share its output with the model, or use !! to keep the output on screen and out of the model's context.
tip-rewind-and-hunks-title = Undo full turns or individual diff hunks
tip-rewind-and-hunks-body = Use /undo or /rewind to step back to an earlier turn, or /hunks to revert individual diff hunks without discarding the rest of an edit.
tip-manifest-mode-title = Plan once and run safely with Manifest Mode
tip-manifest-mode-body = For batch work over untrusted inputs, Manifest Mode lets the model plan every step before anything is read. You approve the plan once and it runs without further model decisions.
tip-vetting-title = Vet quarantined content before promoting it
tip-vetting-body = When web pages, PDFs, or untrusted files are quarantined, a separate vetting model can inspect them for prompt injection before you promote anything into context.
tip-file-watches-title = Arm file watches for automatic turns
tip-file-watches-body = Set up a watch so matching file changes automatically trigger a new turn, useful for continuous code review, doc checks, or test loops.
tip-audit-trail-title = Inspect every trust and approval decision
tip-audit-trail-body = Every read, write, fetch, and approval in a session is recorded in an audit trail you can review to see why an action ran or was refused.
tip-permission-modes-title = Switch permission modes to match your task
tip-permission-modes-body = Cycle between Ask, Accept Edits, and Plan modes. Plan mode lets the model explore your repository and propose changes, and refuses its file-write tools. A command you approve can still change files.
tip-permission-rules-title = Pre-approve or block actions with permission rules
tip-permission-rules-body = Add permission rules in settings.json to allow trusted test commands or block sensitive paths automatically across sessions.
tip-sandbox-controls-title = Confine commands and scrub credentials
tip-sandbox-controls-body = By default, commands executed by the run tool run inside an OS sandbox, and the credentials bravebot holds and any variables your settings name are removed from their environment. The rest of your environment is inherited, so keep anything else you want withheld in run.scrubEnv.
tip-custom-agents-title = Create specialized bots and delegates
tip-custom-agents-body = Define reusable agents with standing instructions, tool limits, model choices, and isolated checkouts, then summon them with @ when you need a specialist.
tip-hooks-title = Automate checks with lifecycle hooks
tip-hooks-body = Attach your own commands to session, turn, tool, or approval hooks to run formatters, linters, or notifications automatically.
tip-incognito-title = Use incognito mode for sensitive sessions
tip-incognito-body = Start an incognito session when you want no prompt history, session records, or audit files written to disk.
tip-context-attachments-title = Attach files and images with @, paste, or drop
tip-context-attachments-body = Type @path to attach workspace files, paste images straight from your clipboard, or drag and drop files—each enters with an explicit trust label.
tip-session-fork-title = Fork a session to explore another approach
tip-session-fork-body = Fork any conversation from an earlier prompt to try an alternative direction without losing your original thread, or hand off a summary to a fresh chat.
tip-mcp-connectors-title = Connect Brave Browser, GitHub, Gmail, or Calendar
tip-mcp-connectors-body = Add scoped MCP servers with per-tool approval and confinement so you can read browser tabs, issues, or mail without exposing untrusted content to the planner.
tip-plugins-title = Install bundled skills, hooks, and agents as plugins
tip-plugins-body = Install a plugin from a folder or git URL and review every skill, hook, and MCP server it declares before enabling it.
tip-skills-and-instructions-title = Keep team conventions in AGENTS.md and skills
tip-skills-and-instructions-body = Add an AGENTS.md file in your repository for standing instructions, or package multi-step workflows as reusable skills invoked on demand.
tip-reasoning-effort-title = Tune reasoning effort with /effort
tip-reasoning-effort-body = Raise reasoning effort for hard debugging or architecture work, or lower it for fast, routine edits.
tip-local-models-title = Run locally with Ollama, LM Studio, or llama-server
tip-local-models-body = Point Bravebot at a local model server so requests handled by that model stay on your own machine.
tip-prompt-queue-and-vi-title = Queue follow-ups and edit in vi mode
tip-prompt-queue-and-vi-body = Queue follow-up prompts while a turn is still running, or switch to vi keybindings in /config for modal prompt editing.
tip-headless-automation-title = Script Bravebot in headless mode or from editors
tip-headless-automation-body = Pipe tasks into bravebot with structured JSON output for CI checks, scheduled runs, or editor integrations over ACP.
tip-how-it-works-title = Structural prompt-injection protection
tip-how-it-works-body = Untrusted content from web fetches, files, or MCP servers is carried by the driver without ever entering the planner's context.


## What a turn did, in the words a transcript line begins with

# One per tool. A word rather than the tool's own name, because a person reads the line:
# "Read(src/main.rs)" says what happened and "read_file" says what was typed.
verb-read-file = Read
verb-list-files = List
verb-search = Search
# The history of a repository, read without starting git.
verb-read-git = History
# A map of the declarations in a directory's source files.
verb-repo-map = Map
# A question put to a language server rather than to the files: "Look up" reads as asking
# something that knows the code, where "Search" reads as looking through it.
verb-lsp = Look up
verb-write-file = Write
verb-edit-file = Update
verb-apply-checkout = Apply
verb-todo-write = Plan
# Named for what it is rather than for what it does: every one of these is a model with no
# tools, no memory and one round, and a person watching a line go by should not have to
# remember which of the verbs meant that.
verb-spawn-processor = Isolated processor
verb-load-skill = Skill
verb-search-skills = Find skill
verb-load-tool = Load
verb-ask-user = Ask
verb-request-path = Reach
verb-run = Run
verb-read-output = Read output
verb-vet-content = Vet
verb-fetch-url = Fetch
verb-web-search = Search
verb-download-url = Download
verb-image-generate = Generate image
verb-job-output = Job
verb-spawn-agent = Delegate
verb-schedule-next = Schedule
verb-watch-file = Watch
verb-advisor = Advise
verb-propose-plan = Plan
verb-message-session = Message
verb-team-board = Team
verb-work-items = Work
verb-wait-for-message = Wait
verb-need-input = Ask
verb-remember = Remember
verb-remember-ctr = Remember record
# The line under a save of a condition record, naming what it was kept for and what followed.
ctr-remembered = remembered condition: { $condition } -> { $transition }
verb-propose-rule = Propose
verb-set-link = Link
verb-recall = Recall
verb-mcp-call = MCP
verb-unknown = Tool

## Where what a call produced ended up, said at the end of the line about it
#
# Names which context, because there is more than one kind of model here and the driver is not
# one of them: the planner is the model holding the conversation, and a processor is an isolated
# model that is handed slots and nothing else. "The model" answers neither question.
landed-in-the-planner = read into the planner's context
landed-quarantined = not in the planner's context; only an isolated processor can be sent to read it
landed-reserved = read by nothing: only its name is known
# The line a person watching reads for a run whose output could not be read to its end: how the run
# ended (`ended`, already in the person's words) and that what was kept is only part of it. The
# sentence the planner is sent for the same run is not here.
run-output-incomplete = { $ended }; its output is incomplete
reach-no-model = in no model's context: nothing can be sent to read this

# How many calls a delegate has made, where its block shows only the last few.
delegate-more-calls = { $count } calls so far
# The definition's name and the model as its file wrote it, both from a vouched-for file.
delegate-model-needs-sign-in =
    { $definition } asked for { $model }, which needs a sign-in first, so it did not run
# A definition naming a model qualified with the id of a service bravebot knows, where no `provider`
# block has that id. The definition's name, the model as its file wrote it and the id are from the
# person's own files. Refused before any request, since no configured service serves the name.
delegate-model-unconfigured =
    { $definition } asked for { $model }, but no provider block named { $id } is configured, so nothing was sent. Add one under "provider" in ~/.bravebot/settings.json (https://github.com/brave/bravebot/blob/main/docs/getting-started.md#choosing-a-model-service), or run `bravebot doctor` to see the configuration.
# The endpoint substitutes a model it will not serve rather than refusing. The name it answered
# with is left out, because a notice is the driver's own words.
delegate-model-substituted = { $definition } asked for { $model } and was answered by a different model
# The model `planModel` named, which a turn begun in plan mode could not use. Said, and the turn
# runs on the session's own model, since the setting asks for a model and not for a refusal.
plan-model-unavailable =
    { $model } is set as the plan model but cannot be used here (no configured service answers for it, it needs a sign-in, this machine's managed settings do not allow it, or it searches the web before it replies), so this turn runs on the session's model
# The model `summaryModel` named, from the person's own settings file. A compaction or a goal check
# is refused rather than sent to the session's model, since the setting is a cost boundary.
summary-model-needs-sign-in =
    { $model } is set as the summary model and needs a sign-in first, so nothing was sent
# The same setting naming a model this machine does not request: its managed layer excludes it
# (BACKEND-48), or it searches the web before it replies (LABEL-8). Refused rather than sent, and
# rather than fallen back from, for the same reason.
summary-model-refused =
    { $model } is set as the summary model and this machine's managed settings do not allow it, or it searches the web before it replies, so nothing was sent
# The same setting naming a model no configured service answers for. Refused rather than sent, since
# a judge or a summariser answering without the exchange reads as a verdict rather than a failure.
summary-model-not-served =
    { $model } is set as the summary model and no configured service answers for it, so nothing was sent
# The same setting naming a model written for a service bravebot knows, where no `provider` block
# has that id. The model and the id are from the person's own settings.
summary-model-unconfigured =
    { $model } is set as the summary model, but no provider block named { $id } is configured, so nothing was sent. Add one under "provider" in ~/.bravebot/settings.json, or run `bravebot doctor` to see the configuration.
# The model `processorModel` or `--processor-model` named, both the person's own. A processor call is
# refused rather than sent to the turn's model, since the name is a cost boundary.
processor-model-needs-sign-in =
    { $model } is set as the processor model and needs a sign-in first, so nothing was sent
# The same name for a model this machine does not request, for either reason above.
processor-model-refused =
    { $model } is set as the processor model and this machine's managed settings do not allow it, or it searches the web before it replies, so nothing was sent
# The same name for a model no configured service answers for.
processor-model-not-served =
    { $model } is set as the processor model and no configured service answers for it, so nothing was sent
# The same name written for a service bravebot knows, where no `provider` block has that id.
processor-model-unconfigured =
    { $model } is set as the processor model, but no provider block named { $id } is configured, so nothing was sent. Add one under "provider" in ~/.bravebot/settings.json, or run `bravebot doctor` to see the configuration.
# The endpoint substitutes a model it will not serve rather than refusing. The name it answered
# with is left out, because a notice is the driver's own words. The model is the one the person named.
processor-model-substituted = A processor asked for { $model } and was answered by a different model
# The transcript line for a link the planner recorded with set_link (SETLINK-2). The address is one
# the person typed, so it is shown in full.
set-link-recorded-issue = issue link recorded: { $url }
set-link-recorded-pull-request = pull request link recorded: { $url }
# The transcript line for a team message a delegate whose context met untrusted content sent to
# several tasks at once, with references or typed fields: how many of the tasks it named accepted it.
team-message-sent-to-many = { $total ->
    [one] message sent to { $accepted } of { $total } task
   *[other] message sent to { $accepted } of { $total } tasks
    }

# The row for a picture the driver holds in a slot, whether a file was read as one or a server's
# tool result carried it, drawn inside the margin that marks content nobody vouched for. The media
# type is one the driver chose from a closed list, the number is how many bytes the picture holds
# (not the longer data URI the slot holds and the model is told the size of), and nothing the
# picture holds is in it.
tool-picture = { $bytes ->
    [one] a picture, { $media }, { $bytes } byte, held as { $slot } and kept from the model
   *[other] a picture, { $media }, { $bytes } bytes, held as { $slot } and kept from the model
    }
# The same row for a PDF, which has no picture to name a media type for.
tool-pdf = { $bytes ->
    [one] a PDF, { $bytes } byte, held as { $slot } and kept from the model
   *[other] a PDF, { $bytes } bytes, held as { $slot } and kept from the model
    }
# The same two rows for a file read from a directory the person vouched for (READ-5). The model is
# shown it, so the row says it was attached and not that it was kept back. The media type is one the
# driver chose from a closed list and nothing the file holds is in either row.
tool-picture-attached = { $bytes ->
    [one] a picture, { $media }, { $bytes } byte, read from a trusted directory and attached for the model as { $slot }
   *[other] a picture, { $media }, { $bytes } bytes, read from a trusted directory and attached for the model as { $slot }
    }
tool-pdf-attached = { $bytes ->
    [one] a PDF, { $bytes } byte, read from a trusted directory and attached for the model as { $slot }
   *[other] a PDF, { $bytes } bytes, read from a trusted directory and attached for the model as { $slot }
    }
# The row after either of those: how a person looks at what the model has not seen. A copy to open
# comes from a write the person approves or from a vetting question. A mode can answer either
# without drawing anything, so the row says what the vetting question does and not that it is asked.
tool-picture-look = Ask the model to write it to a file you can open, or to use vet_content on it, which asks you about a copy of it before the model sees it.
# The same row for a turn offered one of the two ways, or neither: a definition the turn was
# addressed to names its tools, and the command line can leave some out.
tool-picture-look-vets = Ask the model to use vet_content on it, which asks you about a copy of it before the model sees it.
tool-picture-look-writes = Ask the model to write it to a file you can open.
tool-picture-look-neither = The model has no tool that writes it to a file or puts a copy of it to you, so there is no way to open it from here.
# The same row for a picture a delegate holds. A delegate is not offered vet_content and nobody can
# ask it for anything, so the row says what its tools can do: write the picture to a file, which
# a delegate offered write_file can do, or nothing.
tool-picture-look-delegate-writes = The delegate cannot ask you to look at it. It can write it to a file you can open.
tool-picture-look-delegate = The delegate cannot ask you to look at it and has no tool that writes a file, so there is no way to open it from here.
# The source half of the line a person approves when a write puts the file a slot holds into the
# workspace: the slot, the media type the driver recorded for it and how many bytes the file will
# hold. Nothing the file holds is in it, and the destination follows after an arrow.
write-picture-source = { $bytes ->
    [one] { $slot } ({ $media }, { $bytes } byte)
   *[other] { $slot } ({ $media }, { $bytes } bytes)
    }
# A definition's skills line named skills this session did not find. The definition is its file's
# path and the skills are that file's own words, joined with a comma, both from a vouched-for file.
delegate-skills-not-found =
    { $count ->
        [one] { $definition } names a skill this session did not find, so its delegate is offered without it: { $skills }
       *[other] { $definition } names skills this session did not find, so its delegate is offered without them: { $skills }
    }
# A definition's skills line named skills whose files keep them from the planner, so no delegate is
# offered them. The definition is its file's path and the skills are that file's own words, joined
# with a comma, both from a vouched-for file.
delegate-skills-kept-from-the-planner =
    { $count ->
        [one] { $definition } names a skill its file keeps from the planner, so its delegate is offered without it: { $skills }
       *[other] { $definition } names skills their files keep from the planner, so its delegate is offered without them: { $skills }
    }
# A definition's mcpServers line named servers this session did not reach. The definition is its
# file's path and the servers are that file's own words, joined with a comma, both from a
# vouched-for file. "MCP" is a protocol's name and stays as it is.
delegate-servers-not-found =
    { $count ->
        [one] { $definition } names an MCP server this session did not reach, so its delegate runs without it: { $servers }
       *[other] { $definition } names MCP servers this session did not reach, so its delegate runs without them: { $servers }
    }
# A definition's spawns line named delegates this session did not resolve. The definition is its
# file's path and the names are that file's own words, joined with a comma, both from a vouched-for
# file.
delegate-spawns-not-found =
    { $count ->
        [one] { $definition } names a delegate this session did not resolve, so its delegate may not start it: { $names }
       *[other] { $definition } names delegates this session did not resolve, so its delegate may not start them: { $names }
    }
# A definition's mcpServers line declared a server inline rather than naming one, so its delegate
# calls no MCP server. The definition is its file's path. Nothing from the line is shown, since an
# inline entry can hold a command line and the value of a secret. "MCP", "mcpServers" and the path
# stay as they are.
delegate-servers-declared = { $definition } declares an MCP server in its mcpServers line, which only ~/.bravebot/mcp.json may do, so its delegate calls no MCP server
# A definition's rounds line is not a whole number above zero, so the file did not load. The
# definition is its file's path.
delegate-rounds-not-a-count = { $definition } was skipped: its rounds must be a whole number above zero
# A definition's budget line is not a count of tokens above zero, so the file did not load. The
# definition is its file's path. "budget" is the key and stays as it is.
delegate-budget-not-a-count = { $definition } was skipped: its budget must be a count of tokens above zero, such as 500k or 2m
# A definition's goal line is longer than a goal may be, so the file did not load. The definition is
# its file's path and the figure is a count of characters. "goal" is the key and stays as it is.
delegate-goal-not-a-condition = { $definition } was skipped: its goal must be a condition of at most { $most } characters
# A definition wrote a goal and also gave its answer a shape, so it loaded with the shape and no
# goal: an answer with a shape is one request with no round to judge. The definition is its file's
# path. "goal" and "answer" are the keys and stay as they are.
delegate-goal-with-answer = { $definition } loaded with no goal: a definition that gives its answer a shape is one request with no rounds to judge
# A definition's answer line is not a shape the result-shape grammar reads, so the definition loaded
# with no answer shape. The definition is its file's path. "answer" is the key and stays as it is.
delegate-answer-not-a-shape = { $definition } loaded with no answer shape: its answer line is not a shape of fields, each an enum, a number or integer in a range, a boolean, an id, or a short list of these
# A definition outside the person's own ~/.bravebot/agents (a plugin's, the project's or an entry of
# --agents) declared an answer shape, so it did not load. The definition is its file's path, or for an
# entry "--agents " and its name. "answer" and the path are typed and stay as they are.
delegate-answer-not-owned = { $definition } was skipped: an answer shape is read only from a definition in ~/.bravebot/agents
# A definition outside the person's own ~/.bravebot/agents (a plugin's or the project's) had an
# "acp" line, which hands a task to an external agent, so the file did not load. The definition is
# its file's path. "acp" and the path are typed and stay as they are.
delegate-worker-not-owned = { $definition } was skipped: an acp line is read only from a definition in ~/.bravebot/agents
# A definition with an "acp" line that cannot be used. The definition is its file's path. "acp",
# "kind" and "reader" are typed in the file and stay as they are.
delegate-worker-not-a-worker = { $definition } was skipped: a definition with an acp line names one declared worker, has kind: reader, and has no line that only a delegate of this program can follow
# A delegate that runs another program's agent did not run or did not finish. In each message the
# definition is the name the person gave it and the alias is the agent's name in their settings.
# "acpWorkers" is a settings key and stays as it is.
delegate-worker-not-declared = the { $definition } delegate did not run: no external agent called { $alias } is declared under acpWorkers in your settings
delegate-worker-not-for-a-delegate = the { $definition } delegate did not run: only the turn itself can send a task to { $alias }
delegate-worker-not-approved = the { $definition } delegate did not run: sending its task to { $alias } was not approved
delegate-worker-cannot-ask = the { $definition } delegate did not run: this client cannot ask you about sending its task to { $alias }, so run it from the terminal client
# The reason is a short sentence from this program or from the operating system.
delegate-worker-not-started = the { $definition } delegate did not run: { $alias } was not started: { $reason }
delegate-worker-not-confined-here = this machine cannot confine an external agent the way one has to be confined
delegate-worker-directory-not-text = the working directory's name is not text the protocol can carry
delegate-worker-workspace-holds-scratch = the workspace contains the directory the agent would write
delegate-worker-workspace-holds-credentials = the agent reads the workspace, and this one holds credentials
delegate-worker-error-reply = the { $definition } delegate did not finish: { $alias } answered with an error
delegate-worker-exited = the { $definition } delegate did not finish: { $alias } exited or closed its output before answering
delegate-worker-timed-out = the { $definition } delegate did not finish: { $alias } took longer than its time limit
delegate-worker-stopped = the { $definition } delegate was stopped before { $alias } answered
delegate-worker-unusable = the { $definition } delegate did not finish: what { $alias } sent was not the Agent Client Protocol this version speaks
# The limit is a number of bytes.
delegate-worker-cut = the answer from { $alias } was longer than { $limit } bytes, and the rest was left out
# Shown on the question asked before a task is sent to an external agent, above the text it is sent.
delegate-worker-describes = Sends the task of the { $definition } delegate to this external agent. The agent runs as its own program, confined to what your settings declare for it.
# A form drawing what an external agent asked permission for, in the agent's own words. Picking
# one of its options answers the agent; skipping or closing the form refuses the request.
delegate-worker-asks-header = { $alias } asks for permission
# --answer-shape on the command line named a definition this run does not have, so the shape applies
# to nothing. The definition is the name typed after the flag. "--answer-shape" is typed and stays.
delegate-answer-names-no-definition = --answer-shape names { $definition }, which is not a definition this run has, so no answer shape was set for it
# A run held to an organization that lists a delegate the run does not have. Both names are settings words.
organization-agent-unknown = the organization { $organization } lists { $agent }, which is not a delegate definition or kind this run has
# The record is the id stats compare and stats confirm take.
organization-recorded = this run is held to the organization { $organization } and recorded as { $record }
organization-not-recorded = this run is held to the organization { $organization }, but no record of it could be written
# A definition wrote a validate line but is no worker working in a checkout, so it loaded with no
# validation. The definition is its file's path. "validate", "kind: worker" and "isolation: checkout"
# are typed and stay as they are.
delegate-validation-not-a-builder = { $definition } loaded with no validation: validate needs kind: worker and isolation: checkout
# A definition wrote a validate line and gave its answer a shape, so it loaded with no validation.
# The definition is its file's path.
delegate-validation-with-answer = { $definition } loaded with no validation: a definition that gives its answer a shape is one request with no rounds to repair in
# A definition outside the person's own ~/.bravebot/agents (a plugin's or the project's) wrote a
# validate line, so it loaded without it. The definition is its file's path. "validate" and the path
# are typed and stay as they are.
delegate-validation-not-owned = { $definition } loaded with no validation: a validate line is read only from a definition in ~/.bravebot/agents
# A definition's validate or repairs line cannot be read, so the file did not load. The definition is
# its file's path and the figure is a number. "validate" and "repairs" are typed and stay as they are.
delegate-validation-not-read = { $definition } was skipped: validate must be one command line, and repairs a whole number from 0 to { $most }
# A definition wrote both a goal and a validate line, so it loaded with the validation and no goal.
# The definition is its file's path. "goal" and "validate" are typed and stay as they are.
delegate-goal-with-validation = { $definition } loaded with no goal: a validated definition is judged by its validate command alone
# A definition asked for more rounds than its kind may make. The kind is its key's value (reader,
# checker or worker), left as written because it is typed.
delegate-rounds-held = { $definition } asks for { $asked } rounds, more than the { $most } a { $kind } may make, so its delegate is given { $most }
# A definition's memory line named a value other than project or local, so the definition loads
# keeping no memory. The definition is its file's path and the value is that file's own words, both
# from a vouched-for file. "memory", "project" and "local" are the key and its values, and stay as
# they are.
delegate-memory-not-kept = { $definition } keeps no memory: its memory line says { $value }, and only project and local keep one
# A definition asked to keep a memory and its name is not one its memory file can be named after.
# The definition is its file's path.
delegate-memory-not-a-slug = { $definition } keeps no memory: a definition keeping one needs a name of lowercase letters and digits in runs joined by single hyphens, 64 characters at most
# A definition's memoryRecords line, which asks for its memory to be kept as dated records, has a
# value that is neither word. The definition is its file's path and the value is what that file says.
delegate-memory-records-not-read = { $definition } keeps no dated records: its memoryRecords line says { $value }, and only true and false are read
# A definition asked for dated records and keeps no memory to write them in. The definition is its
# file's path. "memory: project" and "memory: local" are lines of that file.
delegate-memory-records-without-memory = { $definition } keeps no dated records: it keeps no memory to write them in, which a memory: project or memory: local line gives it
# Definitions asked to keep a memory in a working directory where the memory would fall inside the
# person's own ~/.bravebot, as it does for a session in the home directory or in ~/.bravebot
# itself. One message for all of them, and $count is how many. The cause is said as the working
# directory being the home directory or ~/.bravebot or inside it, and the remedy as starting in a
# project directory.
delegate-memory-in-home =
    { $count ->
        [one] 1 agent definition keeps no memory because this session's working directory is your home directory, or is ~/.bravebot or inside it. Start bravebot in a project directory to give it one
       *[other] { $count } agent definitions keep no memory because this session's working directory is your home directory, or is ~/.bravebot or inside it. Start bravebot in a project directory to give them one
    }
# A definition's isolation line named a value other than checkout or worktree, so the definition
# loads and its delegate works in the working directory. The definition is its file's path and the
# value is that file's own words, both from a vouched-for file. "isolation", "checkout" and
# "worktree" are the key and its values, and stay as they are.
delegate-isolation-not-read = { $definition } is loaded without a checkout: its isolation line says { $value }, and only checkout and worktree ask for one
# A definition's mode line names none of primary, subagent and all, so the definition is not loaded:
# loading it for both uses would give the one its author meant to withhold. The definition is its
# file's path. "mode", "primary", "subagent" and "all" are the key and its values, and stay as they are.
delegate-mode-not-a-use = { $definition } is not loaded: its mode line must be primary, subagent or all
# A definition's effort line names none of the five levels, so the definition loads and its
# delegate asks for the level the spawning turn runs at. The definition is its file's path and the
# effort is that file's own words, both from a vouched-for file. The levels are this program's own
# names for them, joined with a comma, and are not translated: they are what a file has to write to
# be understood.
delegate-effort-not-a-level = { $definition } asks for effort { $effort }, which is none of { $levels }, so its delegate keeps the effort of the turn that spawns it
# A definition's writes line holds patterns that cannot be read: one needing the home or the
# settings directory, which a definition has neither of, or one that is not a path pattern. They
# cover no file, so the delegate may write only what the others cover, and nothing at all where none
# was readable. The definition is its file's path and the patterns are that file's own words, both
# from a vouched-for file. "writes" is the key and stays as it is.
delegate-writes-not-read =
    { $count ->
        [one] { $definition } has a writes pattern that cannot be read here, so it covers no file: { $patterns }. Its delegate may write only what the other patterns cover, and no file where there are none
       *[other] { $definition } has writes patterns that cannot be read here, so they cover no file: { $patterns }. Its delegate may write only what the other patterns cover, and no file where there are none
    }
# A definition declared a key another agent reads as a restriction on its subagent, and nothing here
# reads it, so its delegate holds what its kind and its tools line give it. The definition is its
# file's path and the keys are that file's own words, joined with a comma, both from a vouched-for
# file; a key is named here only where it is spelled with letters, hyphens and underscores. "tools"
# and "kind" are keys and stay as they are.
delegate-restriction-not-applied =
    { $count ->
        [one] { $definition } declares { $keys }, which nothing here applies, so its delegate is not restricted by it. A tools line names the tools the delegate may call, and its kind decides whether it may run programs or write files
       *[other] { $definition } declares { $keys }, none of which anything here applies, so its delegate is not restricted by them. A tools line names the tools the delegate may call, and its kind decides whether it may run programs or write files
    }
# A definition asks for a checkout and is loaded as a reader, either as its own kind line says or
# because a definition of the same name narrowed it. A reader is never given a checkout. The
# definition is its file's path.
delegate-checkout-reader = { $definition } is loaded without a checkout: it is a reader, and a reader is never given one
# A definition keeps a memory and asks for a checkout. Each of its delegates works in a checkout,
# which keeps no memory, so only a turn addressed to it keeps one. The definition is its file's
# path, and /agent is the command, which stays as it is.
delegate-memory-in-checkout = { $definition } keeps its memory only in a turn you run with /agent: each of its delegates works in a checkout, which keeps none

# What a skill file named beyond its name and description. The skill is its file's path and the
# model and the effort are that file's own words, all three from a source somebody vouched for.
# An effort word naming none of the five levels. The levels are this program's own names for them,
# joined with a comma, and are not translated: they are what a file has to write to be understood.
skill-effort-not-a-level = { $skill } asks for effort { $effort }, which is none of { $levels }, so its rounds keep this session's
# A skill's disable-model-invocation holds a word that is neither true nor false. It is read as true,
# so the planner is not offered the skill and the person can still name it. The skill is its file's
# path and the value is that file's own word, both from a source somebody vouched for.
skill-person-only-not-a-boolean = { $skill } sets disable-model-invocation to { $value }, which is neither true nor false, so the planner is not offered it
# A skill only the person may have loaded was named as /name in the line they typed, so the driver
# put its instructions in front of the planner. Said because nothing else on the screen shows a skill
# was loaded: no tool call is drawn for it. The skill is its file's name, from a vouched-for source.
skill-named-by-the-person = { $skill } is loaded because you named it
# A line the person typed holds the name of a skill only the person may have loaded, without the
# slash, so the skill was not loaded and the turn goes on without it. Said so the person can send the
# line again with /name. The skill is its file's name, from a vouched-for source; "/" is typed as is.
skill-named-without-its-slash = { $skill } was not loaded: that skill loads only when you type /{ $skill }
# A skill the person named could not be shown to the planner, which a skill passing the trusted-content
# gate cannot be. The turn stops rather than goes on without a skill the person asked for. The skill
# is its file's name, from a vouched-for source.
turn-named-skill-not-shown = { $skill } was named but could not be shown to the planner
# A delegate of a swarm run started with BRAVEBOT_SWARM_REPLAY asked for an answer and the record it
# replays holds none left for it, or none for it at all. The delegate ends with this and sends nothing
# to a model, so a replay never quietly becomes a live run.
swarm-replay-exhausted = The swarm record being replayed holds no further answer for this delegate, so it was stopped and nothing was sent to a model
# BRAVEBOT_SWARM_REPLAY names a file that is not a regular file under the swarm-runs directory of the
# state directory, or that cannot be read. Delegates end with this and nothing is sent to a model.
swarm-replay-unusable = The record named by BRAVEBOT_SWARM_REPLAY could not be used, so this delegate was stopped and nothing was sent to a model. A record must be a regular file in the swarm-runs directory of the state directory
# A skill was loaded and asks the rest of the turn of a model of its own, over whatever the session
# was running. Said because a switch nobody is told about is the person's money spent on a choice
# they did not make.
skill-asks-a-model = { $skill } asks the rest of this turn of { $model }
skill-asks-an-effort = { $skill } asks the rest of this turn at { $effort } effort
# The same skill on a ChatGPT model, whose account is sent the level the session began with for all
# of it, so the turn goes on as it was. The skill and the level are its file's own words.
skill-effort-kept-for-account = { $skill } asks the rest of this turn at { $effort } effort, but a ChatGPT session keeps the level it began with, so this turn does not change
# The skill loads and the turn goes on as it was, rather than stopping: a skill is not the thing the
# person asked for, so a model they cannot reach is a line of its file that does nothing.
skill-model-needs-sign-in = { $skill } asks for { $model }, which needs a sign-in first, so its rounds keep this session's model
# The layer refuses the model, so the skill loads and the turn goes on as it was, for the reason the
# sign-in line above does.
skill-model-refused = { $skill } asks for { $model }, which this machine does not request, so its rounds keep this session's model: { $reason }
# The skill names a model written for a service bravebot knows, where no `provider` block has that
# id, so Brave's endpoint is not asked for it (BACKEND-3). The skill loads and the turn goes on as it
# was, for the reason the sign-in line above does. The skill and the model are its file's own words.
skill-model-unconfigured = { $skill } asks for { $model }, but no provider block named { $id } is configured, so its rounds keep this session's model. Add one under "provider" in ~/.bravebot/settings.json, or run `bravebot doctor` to see the configuration.
# The turn runs on a model an addressed or delegate definition named, which a skill does not
# replace. The definition is its name as the person or the planner wrote it.
skill-model-kept-for-definition = { $skill } asks for { $model }, but this turn stays on the model { $definition } named
# The endpoint answered the rounds after a skill's switch with another model, which it does rather
# than refuse a name it will not serve. The model is the skill file's own word for it.
skill-model-substituted = { $skill } asked for { $model } and was answered by a different model
# A project file this program would have read on its own account (AGENTS.md, CLAUDE.md,
# .claude/CLAUDE.md, the file one of those points at, a skill or a definition) that the person's own
# settings deny reading, so it was left out of the turn. The source is its workspace-relative path
# and stays as it is. "deny" is the name of the settings list the rule sits in.
source-denied-by-rule = { $source } was not loaded: a deny rule in your settings covers it
# Skills in the person's own ~/.bravebot/skills that were not loaded, because the way to the file goes
# through the working directory or a directory opened beside it, where a turn can write, and no
# skill directory of the project offered them in their place. ~/.bravebot/skills stays as it is.
home-skills-reached-through-the-workspace =
    { $count ->
        [one] 1 skill in ~/.bravebot/skills was not loaded: the way to its file goes through a directory this session can write to
       *[other] { $count } skills in ~/.bravebot/skills were not loaded: the way to their files goes through a directory this session can write to
    }
# Skills in a directory of another agent's that the person named in sharedSkillDirectories and that
# were not loaded, for the same reason.
shared-skills-reached-through-the-workspace =
    { $count ->
        [one] 1 skill in { $directory } was not loaded: the way to its file goes through a directory this session can write to
       *[other] { $count } skills in { $directory } were not loaded: the way to their files goes through a directory this session can write to
    }
# Shown by doctor for a directory of another agent's skills that exists, that the person did not
# name in sharedSkillDirectories and has not allowed at the question, so nothing in it is read.
doctor-skills-shared-not-read = { $directory } exists and is not read: name it in sharedSkillDirectories in ~/.bravebot/settings.json to load the skills in it
# The same, where the person said no at the question.
doctor-skills-shared-declined = { $directory } exists and is not read, as you answered: delete its lines from { $path } to be asked again
# The person's own ~/.bravebot/AGENTS.md when it was not read, because the way to the file goes
# through the working directory or a directory opened beside it, where a turn can write.
home-agents-file-reached-through-the-workspace = ~/.bravebot/AGENTS.md was not read: the way to it goes through a directory this session can write to
# The same file when the working directory is the person's home directory, so the way to the file
# goes through a directory a turn can write. The cause and the remedy are those of
# delegate-memory-in-home.
home-agents-file-in-working-directory = ~/.bravebot/AGENTS.md was not read because this session's working directory is your home directory. Start bravebot in a project directory to have it read
# The person's rules for this project when they were not read, for the same reason.
project-rules-reached-through-the-workspace = The rules kept in ~/.bravebot for this project were not read: the way to them goes through a directory this session can write to
# The person's rules for this project when the file exists and could not be read.
project-rules-unreadable = The rules kept for this project at { $path } could not be read: { $reason }
# The reason given when the trust gate, not the disk, kept the rules out.
project-rules-policy-refused = the trust policy refused it
project-rules-dangling-link = it is a link that leads to nothing
# Definitions in the person's own ~/.bravebot/agents that were not loaded, for the same reason.
home-definitions-reached-through-the-workspace =
    { $count ->
        [one] 1 delegate definition in ~/.bravebot/agents was not loaded: the way to its file goes through a directory this session can write to
       *[other] { $count } delegate definitions in ~/.bravebot/agents were not loaded: the way to their files goes through a directory this session can write to
    }
# An entry of "references" in the person's settings that was not offered. The alias is the name they
# gave it. One message per reason: the alias cannot be used, the entry names a repository, which
# is not fetched, the entry names no directory, and a directory that could not be opened.
reference-bad-alias = reference { $alias } was not used: an alias cannot be empty or contain /, spaces, backticks or commas
reference-repository-not-fetched = reference { $alias } was not used: an entry that names a repository is not fetched, so give it a path
reference-no-path = reference { $alias } was not used: it names no directory
reference-not-opened = reference { $alias } was not opened: { $problem }
# An `@path` line in AGENTS.md that was left as written. The import is the workspace-relative path
# and stays as it is. One message per reason: nesting or count past the limit, the file already
# being expanded further up, and a file that is outside the project, cannot be read or is untrusted.
import-too-deep = { $import } was not imported: imports are nested too deeply or there are too many
import-cycle = { $import } was not imported: a file above it already imports it
import-not-loaded = { $import } was not imported: it is outside this project, cannot be read or is not trusted
# Said about a standing instructions file long enough to be worth a word, which goes out with every
# request of the session. The source is its workspace-relative path, or ~/.bravebot/AGENTS.md, and
# stays as it is; the sizes are numbers of bytes. The file still loaded.
source-is-large = { $source } is { $bytes } bytes, and every request this session sends carries it
# Said once for the turn, about every instructions file together rather than any one of them.
sources-large-together = standing instructions are { $bytes } bytes in all, past { $limit }, and every request this session sends carries them
# A rule file, kept in .bravebot/rules or ~/.bravebot/rules, that was added to the instructions
# because a file the session used matches one of its paths. The rule is its place and stays as it
# is; the file is the name the planner or the person typed, drawn so that no character in it is
# hidden.
rule-loaded = { $rule } was added to the instructions: { $file } matches its paths
# The project's rule files that were not read, because the directory is not trusted. A count and
# no name: a name in a directory nobody vouched for is not shown.
rules-directory-not-trusted =
    { $count ->
        [one] 1 rule file in .bravebot/rules was not loaded: this directory is not trusted
       *[other] { $count } rule files in .bravebot/rules were not loaded: this directory is not trusted
    }
# Files in a rules directory (.bravebot/rules or ~/.bravebot/rules) that are not rules, because their
# names are not text and so cannot be compared or shown. The directory stays as it is.
rule-names-not-text =
    { $count ->
        [one] 1 file in { $directory } was not read as a rule: its name is not text
       *[other] { $count } files in { $directory } were not read as rules: their names are not text
    }
# A rule file that opens a frontmatter block and never closes it, or a paths list with a [ and no
# closing ], or a paths value that is not a list of globs. Left out rather than read as text for
# every turn, since the file meant to limit itself to some paths and they cannot be read.
rule-frontmatter-unreadable = { $rule } was not loaded: its frontmatter or its paths could not be read, so a --- or ] may be missing, or paths is not a list
# Rule files in the person's own ~/.bravebot/rules that were not loaded, because the way to the file
# goes through the working directory or a directory opened beside it, where a turn can write.
home-rules-reached-through-the-workspace =
    { $count ->
        [one] 1 rule file in ~/.bravebot/rules was not loaded: the way to it goes through a directory this session can write to
       *[other] { $count } rule files in ~/.bravebot/rules were not loaded: the way to them goes through a directory this session can write to
    }

# Advisory checks shown only in a Bravebot source checkout.
doctor-development = development environment { $path }
doctor-agents-ok = OK (link to agents/AGENTS.md)
doctor-agents-copy-ok = OK (Windows copy of agents/AGENTS.md)
doctor-agents-missing = missing; run `python3 agents/setup.py link` from the checkout root
doctor-agents-broken = broken or unreadable link; run `python3 agents/setup.py link` from the checkout root
doctor-agents-wrong = link points to the wrong target; run `python3 agents/setup.py link` from the checkout root
doctor-agents-copy-stale = stale or unreadable Windows copy; run `python3 agents/setup.py link` from the checkout root
doctor-agents-conflict = conflict: resolve the existing file or directory first, then run `python3 agents/setup.py link` from the checkout root
doctor-agents-unreadable = cannot inspect this path; resolve its access permissions first
doctor-direnv-ok = available on PATH
doctor-direnv-missing = not found on PATH; see https://direnv.net/ or run `brew install direnv`

status-undecided = not decided

sessions-usage = sessions takes --json and --cwd and a directory, stop, rm, delete and a session's id, purge, list, import and a tool's name, or search and some text
sessions-none = No background sessions.
sessions-no-home = There is no state directory to find background sessions in.
sessions-missing = No background session { $id }.
sessions-ambiguous = More than one background session begins with { $id }.
sessions-stopped = Stopped { $name }.
sessions-not-running = { $name } was not running.
sessions-stop-failed = Could not record the stop: { $problem }
sessions-removed = Removed { $name }.
sessions-remove-running = { $name } is running. Stop it with: bravebot sessions stop { $id }
sessions-remove-failed = Could not remove the session: { $problem }
sessions-import-usage = sessions import takes claude-code or opencode, then --project <directory> if it is not this one, then --all or the first characters of each session to copy
sessions-import-unknown-layout = { $path } does not hold opencode's sessions in a layout this build reads, so nothing was copied.
sessions-import-unreadable = Could not read { $path }: { $problem }
sessions-import-no-project = { $path } is not a directory.
sessions-import-no-source = There is no profile directory to find { $tool }'s sessions under.
sessions-import-none = { $tool } kept no sessions to copy for { $directory }.
sessions-import-row = { $id }  { $when }  { $title }
sessions-import-row-there = { $id }  { $when }  { $title }  (already copied)
sessions-import-how = Name the ones to copy by their first characters, or pass --all.
sessions-import-copied = Copied "{ $title }" as { $id }. Resume it with: bravebot --resume { $id }
sessions-import-there = "{ $title }" is already here, and was left as it was.
sessions-import-missing = No { $tool } session here begins with { $id }.
sessions-import-ambiguous = More than one { $tool } session here begins with { $id }.
sessions-import-failed = Could not write "{ $title }": { $problem }
sessions-search-usage = sessions search takes some text to find, and may add since:<n>h, since:<n>d or since:<n>w, and workspace:<directory> if it is not this one
sessions-search-none = No session matches.
sessions-list-usage = sessions list takes --json, and --limit and a count
sessions-list-none = No session is recorded for this directory.
sessions-list-row = { $id }  { $when }  { $title }  { $branch }  { $front }  { $state }
sessions-list-continuable = can be continued
sessions-list-not-continuable = cannot be continued
sessions-list-unknown = unknown
sessions-list-more = { $held } more. Pass --limit to see them.
trigger-usage = trigger takes add <name> --event <event> [--workspace <directory>] [--max-concurrent <n>] [--max-per-hour <n>] -- <prompt>, list [--json], remove <name>, pending, clear <name> or serve [--port <n>]
trigger-bypass-only-when-adding = --dangerously-skip-permissions is taken by trigger add only: it is stored on the trigger when it is created
trigger-bad-name = "{ $name }" is not a trigger name. A name is lowercase letters, digits and hyphens, does not start with a hyphen, and is at most { $most } characters.
trigger-bad-event = "{ $event }" is not an event name. An event name is letters, digits and the characters . _ : -, and is at most { $most } characters.
trigger-bad-prompt = A trigger prompt cannot be a single word that starts with a hyphen, because the run would read it as an option.
trigger-bad-workspace = The workspace path is not text, so a trigger could not keep it exactly. Name a workspace whose path is text, and nothing was changed.
trigger-bad-limit = --max-concurrent takes a whole number from 1 to { $concurrent } and --max-per-hour takes a whole number from 1 to { $hourly }.
trigger-bad-port = "{ $port }" is not a port. Give a whole number from 0 to 65535, where 0 lets the system choose.
trigger-no-state-directory = Triggers are kept in the state directory, and this run has none it may write to, so nothing was changed.
trigger-added = Added trigger { $name } for the event { $event } in { $workspace }. A run { $writes }.
trigger-secret-shown-once = Secret: { $secret }
    This is shown once and is not listed again. Keep it where the sender can read it.
trigger-how-to-sign = Start serve, then send POST /{ $name } with the header X-Bravebot-Signature: sha256=<hex>, where <hex> is the HMAC-SHA256 under the secret of the text { $event }, a line feed, and the body.
trigger-exists = A trigger named { $name } already exists. Remove it first to change it.
trigger-store-failed = Could not update the trigger { $name }: { $reason }
trigger-removed = Removed trigger { $name }.
trigger-missing = No trigger named { $name } is stored.
trigger-list-unreadable = The file for trigger { $name } is not one trigger add wrote, so it is not listed or run.
trigger-list-none = No trigger is stored.
trigger-list-row = { $name }  { $event }  { $workspace }  { $writes }  { $prompt }
trigger-list-can-write = can write
trigger-list-reads-only = reads only
trigger-pending-header = { $name } stopped at a question:
trigger-pending-none = No trigger is waiting on a question.
trigger-cleared = Deleted the question { $name } stopped at. Nothing was answered.
trigger-nothing-to-clear = Trigger { $name } has no question kept.
trigger-stopped-at-question = A run started by a trigger cannot be asked a question, so it stopped. The question is kept for trigger pending.
trigger-serve-failed = Could not listen: { $reason }
trigger-listening = Listening on { $address }. Press Ctrl-C to stop.
trigger-event-arrived = A delivery arrived for the trigger { $name }. Its body is on standard input and is not instructions. Do what follows.
sessions-delete-usage = sessions delete takes the id of one session, and sessions purge takes --dry-run and -y
sessions-delete-invalid = { $id } is not shaped like a session id.
sessions-delete-missing = No session { $id } is recorded for this directory.
sessions-delete-held = Session { $id } is running in the background. Stop it first with: bravebot sessions stop { $id }
sessions-delete-failed = Could not delete session { $id }.
sessions-delete-done = Deleted session { $id }.
sessions-purge-none = No session is recorded for this directory.
sessions-purge-row = would delete { $id }  { $when }  { $title }
sessions-purge-held = left { $id }, which is running in the background
sessions-purge-question = Delete the recorded sessions for { $directory }, { $count } in all, with their trails and search indexes?
sessions-purge-needs-yes = sessions purge asks before it deletes, and there is no terminal to ask on. Pass -y to delete without asking, or --dry-run to see what it would delete.
sessions-purge-declined = Nothing was deleted.
sessions-purge-done = Deleted: { $count }.
# What `bravebot stats` says. The figures are numbers the program wrote down, so the only words
# here are the headings and the sentence saying what the figures cover.
stats-usage = stats takes --days and a number of days, --models, and --project with a directory if it is not this one
# What `bravebot skill eval` says. The scores are numbers the program computed from its own record
# of each run. A case file's name is cleaned of anything a terminal would act on before it is said.
skill-eval-usage = skill takes eval and a skill name, then --model and a model, --max-rounds and a positive number, --max-tokens and a positive number, and --trust-workspace, each at most once
skill-eval-takes-no-write-flag = skill eval does not take { $flag }: its runs have nobody to ask and write nothing
skill-eval-unknown-name = skill eval found no skill named { $name } that this directory would load
skill-eval-person-only = skill eval does not run { $name }: only a person can name it, and a run here has no person to
skill-eval-not-read = { $count ->
    [one] 1 file beside the skill was not read because nobody vouched for it
   *[other] { $count } files beside the skill were not read because nobody vouched for them
    }
skill-eval-case-refused = skill eval stopped: the case file { $file } is not usable ({ $problem })
skill-eval-problem-malformed = it is not a JSON case of the shape SKILLEVAL-2 describes: { $reason }
skill-eval-problem-empty-prompt = its prompt is empty
skill-eval-problem-no-graders = it has no grader, so it would check nothing
skill-eval-problem-repeats = its repeats is { $repeats }, which is outside 1 to { $most }
skill-eval-problem-zero-weight = a grader has a weight of 0, which counts for nothing
skill-eval-no-cases = skill eval found no saved cases for { $name }; they go in an evals directory beside its SKILL.md
skill-eval-running = Running { $case }, { $runs } times with the skill and { $runs } without it
skill-eval-runs-failed = { $count ->
    [one] 1 run ended on an error and has no score
   *[other] { $count } runs ended on an error and have no score
    }
skill-eval-no-score = no score
skill-eval-with = with the skill
skill-eval-without = without it
skill-eval-case = { $case }: WITH { $with }, W/OUT { $without }, difference { $difference }
skill-eval-arm-counts = { $arm }: { $runs } runs, { $searched } searched for skills, { $loaded } loaded the skill, { $capped } stopped at a limit, { $failed } failed, { $refused } refused calls, { $withheld } with a rubric verdict withheld, { $unobtained } with no rubric verdict because the judge was denied or failed
skill-eval-overall = All cases: WITH { $with }, W/OUT { $without }, difference { $difference }
stats-scope-everything = Every recorded session, in every project
stats-scope-days = { $days ->
    [one] Sessions last written in the last day, in every project
   *[other] Sessions last written in the last { $days } days, in every project
    }
stats-scope-project = Every recorded session in { $project }
stats-scope-days-project = { $days ->
    [one] Sessions last written in the last day, in { $project }
   *[other] Sessions last written in the last { $days } days, in { $project }
    }
stats-column-model = Model
stats-column-sessions = Sessions
stats-column-turns = Turns
stats-column-tokens = Tokens
stats-column-read = Read
stats-column-written = Written
# Tokens a record holds that its split into read and written does not cover: every token of a
# session written before the split was kept.
stats-column-unsplit = Unsplit
# Tokens the service answered out of its own cache, and tokens it wrote into the cache, added over
# the sessions whose record carries those figures.
stats-column-cache-read = Cache read
stats-column-cache-written = Cache written
# Cache read over the tokens read by the sessions whose record carries cache figures, as a
# percentage, or a dash where those sessions read nothing.
stats-column-hit-rate = Hit rate
# A hit rate under that heading. $rate is the figure to a tenth, with the catalog's decimal
# separator.
stats-hit-rate = { $rate }%
# The service that answered the sessions of a row, one fixed word for each kind of backend.
stats-column-service = Service
stats-service-aichat = brave
stats-service-bedrock = bedrock
stats-service-gateway = gateway
stats-service-chatgpt = chatgpt
stats-service-xai = xai
# A session whose record names no service: one written before the service was kept.
stats-service-unknown = unknown
# How many sessions carry no cache figures, so the hit rate leaves them out; how many of those ran
# on a service that states no cache figure; and how many name no service, whose records may be older
# than the cache figures.
stats-without-cache = { $count ->
    [one] 1 session carries no cache figures and is left out of the hit rate. On a service that states none: { $silent }. Naming no service, so possibly older than the cache figures: { $older }.
   *[other] { $count } sessions carry no cache figures and are left out of the hit rate. On a service that states none: { $silent }. Naming no service, so possibly older than the cache figures: { $older }.
    }
stats-row-total = Total
# A session whose record names no model: one written before the model was kept, one whose turns
# never reached a server, and one copied in from another program.
stats-model-unknown = unknown
stats-incognito = An incognito session leaves no record, so none is counted.
# Cause-not-determined misses over all misses, and their uncached prompt tokens over the uncached
# tokens of those misses. Absent when there are no misses. $miss_share and $token_share are already
# formatted, including the percent sign, or a dash where the token denominator is zero.
stats-unexplained-misses = Cause not determined for { $unexplained } of { $misses } misses ({ $miss_share }), { $unexplained_tokens } of { $uncached_tokens } uncached prompt tokens ({ $token_share }).
stats-unreadable = { $count ->
    [one] 1 entry in the sessions directory could not be read as a record and is not counted.
   *[other] { $count } entries in the sessions directory could not be read as records and are not counted.
    }
# What `bravebot stats compare` and `bravebot stats confirm` say (CLI-44). The figures are numbers the
# person wrote in their own file of runs, or the driver counted into the record of a swarm run, and
# the words are the person's own. A run's id is cleaned of anything a terminal would act on before it
# is said.
compare-usage = stats compare takes either one file of recorded runs or the records of swarm runs, and --baseline with the id of the run to compare the others with, once
compare-file-unreadable = stats compare could not read that file, which has to be a file of at most 8 MiB
compare-file-malformed = that file is not a list of runs. Each run needs an id, task, model, revision, milestone, an outcome of finished, failed or stopped, and a number of workers
compare-not-a-record = one of the files is not the record of a swarm run, and records cannot be mixed with a file of runs
compare-confirmation-malformed = the confirmation beside one of the records cannot be read. Write it again with stats confirm
# $task, $milestone, $revision and $outcome are the words the person typed, $seconds the time they gave.
confirm-usage = stats confirm takes the record of a swarm run or its id, which may be left out to name the latest record, --task, --milestone, --revision and --outcome with finished, failed or stopped, each once, and --at with the whole seconds from the start of the run to the moment the milestone was confirmed, which a finished run needs
# $id is the name of the record that was confirmed, without its extension.
confirm-latest = Confirming the latest record, { $id }.
confirm-no-record = there is no record of a swarm run to confirm. Name one, or run a swarm first
confirm-word-refused = a task, milestone or revision has to be one to 60 characters with no control characters, no marks that reorder text and no run of spaces
confirm-record-unreadable = stats confirm could not read that record, which has to be a file of at most 8 MiB
confirm-not-a-record = that file is not the record of a swarm run
confirm-not-written = the confirmation could not be written beside the record
confirm-done = Recorded the run as { $outcome } for { $task } at { $revision }, towards { $milestone }.
confirm-done-at = Recorded the run as { $outcome } for { $task } at { $revision }, with { $milestone } confirmed at { $seconds } seconds.
compare-duplicate-id = two runs are called { $id }, so a baseline could name either
compare-no-workers = the run { $id } has no workers
compare-no-baseline = no run is called { $id }
# $baseline, $task, $model, $revision and $milestone are the baseline's own words. Every row under it
# is a run of that task and model at that revision, working towards that milestone.
compare-scope = Runs of { $task } on { $model } at { $revision } towards { $milestone }, compared with { $baseline }. Times are seconds from the start of setup to the moment the milestone was confirmed.
compare-column-run = Run
compare-column-workers = Workers
compare-column-organization = Organization
# One line under the table for each organization: how many of its confirmed runs reached the milestone.
compare-organization-met = { $organization }: { $met } of { $runs } confirmed runs reached the milestone
# Said from the person's confirmations alone. Nothing acts on it.
compare-recommended = Recommended: { $organization }, by the share of runs that reached the milestone and then by median time
compare-no-recommendation = No organization is recommended: that needs a confirmed baseline, two organizations to compare and no tie
# Seconds before the first worker started, and seconds including setup until the person confirmed
# the milestone.
compare-column-setup = Setup
compare-column-elapsed = Elapsed
compare-column-input = Input
compare-column-output = Output
# How many workers have both token figures, out of all the run's workers.
compare-column-covered = Covered
# The baseline's elapsed time over this run's, and this run's tokens over the baseline's.
compare-column-speedup = Speedup
compare-column-token-ratio = Tokens
compare-ratio = { $ratio }x
compare-ratios-withheld = The baseline did not reach the milestone with a confirmed time, so no run has a ratio.
compare-left-out = Not compared:
compare-field-task = task
compare-field-model = model
compare-field-revision = revision
compare-field-milestone = milestone
compare-why-differs = differs in { $fields }
compare-why-failed = ended on an error
compare-why-stopped = was stopped
compare-why-unconfirmed = the milestone was not confirmed
sessions-state-working = working
sessions-state-idle = idle
sessions-state-stopped = stopped
sessions-state-interrupted = interrupted
sessions-state-needs-input = needs input ({ $kind })
sessions-state-needs-input-unnamed = needs input
sessions-held-write = write
sessions-held-run = run
sessions-held-read = read
sessions-held-fetch = fetch
sessions-held-server = server
sessions-held-vouch = vouch
sessions-held-tools = tools
sessions-held-move = move
sessions-held-manifest = manifest
sessions-held-question = question
sessions-held-message = message
sessions-view-title = Background sessions
sessions-view-keys = ↑↓ choose  ·  Enter attach  ·  Esc leave
sessions-view-failed = Could not draw the list of background sessions: { $problem }
# The Sessions screen: every session on the machine in one list (SCREEN-1).
sessions-screen-title = Sessions
sessions-screen-tab-all = All
sessions-screen-tab-needs-you = Needs you
sessions-screen-tab-working = Working
sessions-screen-tab-ready = Ready
sessions-screen-tab-inactive = Inactive
sessions-screen-filter-keys = Tab/Shift-Tab
sessions-screen-filter-word = filter
sessions-screen-column-tasks = Session
sessions-screen-column-project = Project
sessions-screen-column-branch = Branch
sessions-screen-column-size = Size
sessions-screen-column-status = Status
sessions-screen-column-updated = Updated
sessions-screen-status-needs-input = Needs input
sessions-screen-status-interrupted = Interrupted
sessions-screen-status-working = Working
sessions-screen-status-ready = Ready
sessions-screen-status-open-elsewhere = Open elsewhere
sessions-screen-status-stopped = Stopped
sessions-screen-status-saved = Saved
sessions-screen-group-pinned = Pinned
sessions-screen-here-heading = Here
sessions-screen-group-by-project = { $key }  group by project
sessions-screen-group-by-agent = { $key }  group by agent
sessions-screen-group-by-model = { $key }  group by model
sessions-screen-group-together = { $key }  list together
sessions-screen-agent-none = No agent
sessions-screen-summary-waiting = { $count } waiting on you
sessions-screen-summary-working = { $count } working
sessions-screen-summary-calm = Nothing is waiting on you
sessions-screen-group-count-of = { $shown } of { $all }
sessions-screen-model-unknown = Unknown
sessions-screen-here = here
sessions-screen-for-pull-request = for pull request { $pull_request }
sessions-screen-manifest = manifest
sessions-screen-empty-loading = Loading sessions…
sessions-screen-empty-none = No sessions yet. Start one with bravebot in a project.
sessions-screen-empty-no-match = No matching sessions
sessions-screen-show-more = Show more
sessions-screen-search-label = Search ›
sessions-screen-search-placeholder = sessions, and what was said in them (since:7d for recent)
sessions-screen-rename-label = Rename ›
sessions-screen-details-title = Session details
sessions-screen-details-attention = Needs attention
sessions-screen-details-waiting = Waiting for your answer.
sessions-screen-details-waiting-for = Waiting for your answer to a { $kind }.
sessions-screen-details-open-to-answer = Join the session to answer.
sessions-screen-details-interrupted = The process ended in the middle of a turn.
sessions-screen-details-elsewhere = Open in another terminal.
sessions-screen-details-here = This is the session you are in.
sessions-screen-details-manifest = A manifest run, which can be read but not continued.
sessions-screen-details-started = Started: { $age }
sessions-screen-details-last-active = Last active: { $age }
sessions-screen-details-model = Model: { $model }
sessions-screen-details-reasoning = Reasoning: { $effort }
sessions-screen-details-mode = Mode: { $mode }
sessions-screen-details-turns = Turns: { $turns }
sessions-screen-details-tokens-split = Tokens: { $read } in · { $written } out
sessions-screen-details-tokens-total = Tokens: { $total }
sessions-screen-details-cache = Cache: { $percent }% of input read from cache
sessions-screen-details-changes = Edits: { $edits } · Commands: { $commands }
sessions-screen-details-last-command-failed = The last command failed.
sessions-screen-details-project = Project
sessions-screen-details-branch = Branch
sessions-screen-details-prompt = Prompt
sessions-screen-details-agent = Agent
sessions-screen-details-issue = Issue
sessions-screen-details-pull-request = Pull request
sessions-screen-details-handed-off = Handed off from
sessions-screen-details-size = Size
sessions-screen-details-id = Session id
sessions-screen-details-more-above = ↑ more above
sessions-screen-details-more-below = ↓ more below
sessions-screen-details-more-both = ↑↓ more above and below
sessions-screen-keys-no-such-action = sessionsKeys: { $name } is not a key of the Sessions screen
sessions-screen-keys-unreadable = sessionsKeys.{ $name }: "{ $spelling }" is not a key the screen can read, so { $name } stays on { $key }
sessions-screen-keys-kept = sessionsKeys.{ $name }: "{ $spelling }" is a key the screen keeps, so { $name } stays on { $key }
sessions-screen-keys-contested = sessionsKeys.{ $name }: "{ $spelling }" is wanted by another action, so { $name } stays on { $key }
sessions-screen-keys-more = and { $count } more keys refused
# Said at startup where a chord a settings file asked for is one this terminal cannot send, which
# a chord on Escape is unless the terminal reports keys the disambiguation protocol's way.
keybindings-undeliverable = keybindings.{ $name }: "{ $spelling }" cannot be delivered by this terminal, so { $name } stays on { $key }
keybindings-undeliverable-more =
    { $count ->
        [one] and { $count } more chord this terminal cannot send
       *[other] and { $count } more chords this terminal cannot send
    }
sessions-screen-hint-help = help
sessions-screen-hint-back = back
sessions-screen-hint-move = move
sessions-screen-hint-scroll-details = scroll details
sessions-screen-hint-open = open
sessions-screen-hint-open-first = open first match
sessions-screen-hint-new = new
sessions-screen-hint-rename = rename
sessions-screen-hint-confirm = confirm
sessions-screen-hint-cancel = cancel
sessions-screen-help-title = Session shortcuts
sessions-screen-help-navigate = Navigate
sessions-screen-help-tasks = Sessions
sessions-screen-help-view = View
sessions-screen-help-up = Up
sessions-screen-help-down = Down
sessions-screen-help-open = Open
sessions-screen-help-page-up = Page up
sessions-screen-help-page-down = Page down
sessions-screen-help-scroll-details = Scroll the details
sessions-screen-help-quit = Quit
sessions-screen-help-new = New
sessions-screen-help-fork = Fork
sessions-screen-help-rename = Rename
sessions-screen-help-stop = Stop
sessions-screen-help-archive = Archive
sessions-screen-help-hide = Hide
sessions-screen-help-delete = Delete
sessions-screen-help-pin = Pin/unpin
sessions-screen-help-search = Search
sessions-screen-help-group = Group the list
sessions-screen-help-filter = Filter
sessions-screen-help-tabs = Go to a tab
sessions-screen-help-help = Help
sessions-screen-help-resize = … resize to see all
sessions-screen-archive-title = Archive “{ $name }”?
sessions-screen-archive-body = This ends the process running it, if there is one, and takes it off this list until it is used again. Its record is kept.
sessions-screen-delete-title = Permanently delete “{ $name }”?
sessions-screen-delete-body = This ends the process running it, if there is one, and deletes its record. This cannot be undone.
sessions-screen-note-no-state = There is no state directory to find sessions in.
sessions-screen-note-stopped = Stopped “{ $name }”.
sessions-screen-note-not-running = Nothing is running “{ $name }”.
sessions-screen-note-stop-failed = Could not stop “{ $name }”.
sessions-screen-note-renamed = Renamed to “{ $name }”.
sessions-screen-note-rename-held = “{ $name }” is open in a process, so it is renamed from there.
sessions-screen-note-rename-failed = Could not rename “{ $name }”.
sessions-screen-note-gone = “{ $name }” is gone.
sessions-screen-note-current = This is the session you are in. Leave it first.
sessions-screen-note-open-elsewhere = That session is open in another terminal.
sessions-screen-note-archived = Archived “{ $name }”. It comes back when it is used again.
sessions-screen-note-deleted = Deleted “{ $name }”.
sessions-screen-note-delete-failed = Could not delete “{ $name }”.
sessions-screen-note-fork-failed = Could not copy “{ $name }”.
sessions-screen-interrupt-open-title = Stop this turn and open “{ $name }”?
sessions-screen-interrupt-copy-title = Stop this turn and copy “{ $name }”?
sessions-screen-interrupt-new-title = Stop this turn and begin a session where “{ $name }” ran?
sessions-screen-interrupt-body = The turn that is running is stopped, as Escape stops it, and this session is saved as it stands.
sessions-screen-note-directory-gone = { $directory } is no longer there.
sessions-screen-note-wait-for-turn = There is no session to ask about: begin one when the turn has ended.
sessions-screen-note-busy-request = A request is running: opening, copying or beginning a session ends this one, so do it when the request has ended.
sessions-screen-note-busy-plan = A plan is running: opening, copying or beginning a session ends this one, so do it when the plan has ended.
sessions-screen-note-busy-command = A command is running: opening, copying or beginning a session ends this one, so do it when the command has ended.
sessions-screen-open-not-started = Could not find the program to start the session with.
sessions-screen-open-not-a-session = That is not the name of a session.
sessions-screen-open-failed = Could not start the session: { $problem }
bg-needs-a-prompt = --bg takes the prompt to start with
bg-needs-a-terminal = --bg starts a session from a terminal, and this is not one
bg-takes-nothing-else = --bg takes --model and --effort before its prompt and no other option, and { $flag } cannot reach the session it starts
bg-bypass-refused = --dangerously-skip-permissions is refused for a background session, because a session nobody is watching does not run in a mode that answers every question. Use a one-shot run (-p) to ask for that.
# Said to whoever is attached, the mode being fixed for as long as the process runs (BG-8).
bg-mode = Mode: { $mode }. It stays this for as long as the session runs; attaching cannot change it.
bg-not-started = The background session did not start.
bg-started = Started { $id }. Join it with: bravebot attach { $id }
bg-spawn-failed = Could not start the background session: { $problem }
bg-unsupported = Background sessions are not available on this platform.
bg-handed-over = Handed this session to a background process. Join it with: bravebot attach { $id }
attach-usage = attach takes a session's id
attach-needs-a-terminal = attach answers a session's prompts from the lines typed, and this is not a terminal
reply-usage = reply takes a session's id and the prompt to send
attach-not-running = { $name } is not running.
attach-not-answered = { $name } did not answer the attach in time.
attach-unreachable = Could not reach { $name }: { $problem }
attach-taken = A terminal is attached to { $name } already.
attach-joined = Attached to { $name }. /detach or Ctrl-C leaves it running.
attach-line-not-sent = Not sent: the session is not waiting for a line.
attach-left = The session ended.
attach-detached = Detached from { $name }. It keeps running.
attach-stopping = { $name } is stopping after an hour idle. Attach again to start it.
reply-sent = Sent to { $name }.
reply-working = { $name } is working and takes no prompt now. Reply when it is idle.
reply-needs-input = { $name } is waiting on a question. Answer it with: bravebot attach { $id }
reply-not-sent = { $name } did not take the prompt.
reply-not-answered = { $name } did not answer the prompt in time.
reply-unreachable = Could not reach { $name }: { $problem }
reply-stopping = { $name } is stopping after an hour idle. Reply again to start it.
logs-usage = logs takes a session's id
logs-not-running = { $name } is not running, and nothing it wrote is kept to print.
logs-not-answered = { $name } did not answer the logs request in time.
bg-restart-needs-a-terminal = { $name } is stopped, and only a terminal can start it again.
bg-interrupted-needs-a-terminal = { $name } was interrupted, and only a terminal can start it again.
bg-interrupted-not-repeated = { $name } was interrupted in the middle of a turn. Starting it again does not repeat that turn.
resume-held-by-background = { $name } is held by a running background session. Join it with: bravebot attach { $id }
resume-held-by-another-process = { $id } is open in another terminal or window, so it cannot be resumed here. Copy it with: bravebot --fork { $id }
resume-changed-while-opening = { $id } was written by another process while it was being opened. Resume it again.

# `bravebot doctor --sandbox-check`: git, gh, make, cargo and the other everyday programs, run the way a
# session runs them. A row is a workflow; a row that failed says where, what to do, and where the
# program's output went. The output itself is never printed.
cli-doctor-sandbox-takes-nothing-else = doctor --sandbox-check takes no other arguments.
doctor-sandbox-not-here = doctor --sandbox-check runs programs under the sandbox on Linux and macOS. This platform confines programs another way, and the workflows are not run here.
doctor-sandbox-cannot-confine = This machine cannot confine a program, so there is nothing to check. bravebot doctor reports the confinement it can apply.
doctor-sandbox-no-place = There is no state directory to run the workflows in. bravebot doctor says which variables name one.
doctor-sandbox-temporary = The state directory { $path } is the temporary directory, is under it, or contains it. The sandbox lets every program write the temporary directory, so a refused write there could not be told from a permitted one. Move the state directory or the temporary directory.
doctor-sandbox-io = Could not prepare { $path }: { $detail }
doctor-sandbox-passed = passed
doctor-sandbox-failed = FAILED
doctor-sandbox-skipped = skipped
doctor-sandbox-because = because
doctor-sandbox-not-installed = { $programs } is not installed
doctor-sandbox-at = at
doctor-sandbox-exited = stage { $stage }, { $program }, exited with { $code }
doctor-sandbox-did-not-exit = stage { $stage }, { $program }, did not exit
doctor-sandbox-fix = fix
doctor-sandbox-fix-refused = The sandbox refused something this program needs. Read the log for the path, then add the directory with --add-dir or /add-dir, or run the command yourself outside a session.
doctor-sandbox-fix-allowed = The sandbox let a program reach something it exists to keep from one. Do not rely on it until this is fixed, and report it.
doctor-sandbox-fix-without = The workflow fails without the sandbox too, so the sandbox is not the cause. Check that the program works on this machine.
doctor-sandbox-fix-setup = Setting the workflow up failed outside the sandbox. Check that the program works on this machine.
doctor-sandbox-fix-not-confined = The platform would not confine the program: { $detail }
doctor-sandbox-fix-login = gh has a login outside the sandbox that it cannot read under it. It may be kept in a file the sandbox refuses, such as a keychain other than the login keychain. Add that file to sandbox.filesystem.allowRead in your settings, or store the token in a file the sandbox lets a program read with: gh auth login --insecure-storage
doctor-sandbox-log = log
doctor-sandbox-total = total
doctor-sandbox-counts = { $passed } passed, { $failed } failed, { $skipped } skipped

# /sandbox. The mode is a person's to choose, and the sentences say what it changes and from when.
session-sandbox-report = sandbox mode: { $detail }
session-sandbox-from-command = { $mode } from /sandbox
session-sandbox-from-flag = { $mode } from --sandbox
session-sandbox-needs-a-mode = /sandbox takes one of { $names }
session-sandbox-already = The sandbox mode is already { $mode }.
session-sandbox-set = The sandbox mode is { $mode } for the rest of this session.
session-sandbox-turn-follows-it = The turn running now uses it for each program it starts from now on. A program already started keeps its profile.
session-sandbox-set-off = The sandbox mode is off for the rest of this session: programs `run` starts have no profile.
session-sandbox-jobs-keep-their-mode = Background jobs still running keep the mode they started under and can still write the project: { $jobs }. /jobs stop <name> ends one.
session-sandbox-refused-mode =
    /sandbox { $asked } is refused: { $pinned_in } sets sandbox.mode to { $pinned }, and a session may
    read and write no more than that. { $looser }
session-sandbox-refused-network =
    /sandbox { $asked } is refused: { $pinned_in } pins run.network to closed, and a program started with
    no sandbox is not held to that. Use /sandbox workspace-write, read-only or strict.
cli-usage-doctor-push-identity = Ask GitHub which account each of your ssh keys pushes as
cli-doctor-push-identity-argument = doctor --push-identity takes at most one argument, written <host>/<owner>.
doctor-push-no-home = There is no home directory to look for ssh keys in.
doctor-push-no-keys = No public key file was found at ssh's default names or in an IdentityFile line of ~/.ssh/config, so there is no key to ask about.
doctor-push-remote = Remote
doctor-push-no-remote = no owner named, so no login can be compared with one; pass <host>/<owner> or run it in a repository whose origin is an ssh address on { $host }
doctor-push-no-fingerprint = fingerprint unreadable
doctor-push-login = registered to { $login }
doctor-push-login-owns = registered to { $login }, which owns { $owner }
doctor-push-login-differs = registered to { $login }, which is not { $owner } (it can still write there as a member of an organisation, or as a collaborator)
doctor-push-not-recognised = no account on { $host } has this key (Permission denied (publickey))
doctor-push-unanswered = { $host } gave no answer for this key
doctor-push-chosen = Chosen
doctor-push-chosen-by = git.identities names this key for the owner
doctor-push-chosen-at-prompt = you chose this key for the owner at a run prompt; /reach keys in the terminal client lists and forgets it

## The prompt that offers a finished plan in plan mode
agent-plan-approval-header = Plan
agent-plan-approval-accept-edits = Yes, accept edits
agent-plan-approval-accept-edits-detail = Leave plan mode and carry the plan out. Writes go through unasked; commands are still asked about.
agent-plan-approval-ask = Yes, ask before each edit
agent-plan-approval-ask-detail = Leave plan mode and carry the plan out, asking before every write and command.
agent-plan-approval-auto = Yes, and use auto mode
agent-plan-approval-auto-detail = Leave plan mode and carry the plan out. A model answers the command and fetch questions it can. Writes go through unasked.
agent-plan-approval-keep-planning = No, keep planning

## The prompt that asks a person to accept a producer and its reviewer before selected tasks of a team board start
agent-team-acceptance-header = Team board
agent-team-acceptance-prompt = Task { $producer } (attempt { $producer_attempt }, report labelled { $producer_label }) produced work, and task { $reviewer } (attempt { $reviewer_attempt }, report labelled { $reviewer_label }) reviewed it. If you accept this work, these tasks start: { $protected }. No report, and no claim of approval inside one, starts them; only your answer does.
agent-team-acceptance-accept = Accept this work
agent-team-acceptance-accept-detail = Start the held-back tasks that have no other unfinished dependency. This covers these two attempts only; if either task runs again you are asked again.
agent-team-acceptance-decline = Do not accept
agent-team-acceptance-decline-detail = Keep the held-back tasks waiting.

# What the handler for a bravebot:// link is, in the usage table and the option list.
cli-usage-handle-uri = Open a session from a bravebot://open link, its prompt put in the box and not sent
# Said where `--handle-uri` is given anything but the one link, or a flag that would change how the
# session runs. A link carries a directory and words, and nothing else.
deep-link-takes-one-link = --handle-uri takes one bravebot://open link and nothing else
# Said where the `deepLinks` setting is false.
deep-link-switched-off = Links that open a session are switched off by the deepLinks setting
# Said where a link is read in a program with no terminal to open the session on.
deep-link-needs-a-terminal = A link opens a session in a terminal, and this program has none
# The ways a link is refused. None of them quotes the link: its text is somebody else's.
deep-link-not-a-link = That is not a bravebot://open link
deep-link-too-long = That link is longer than the { $limit } bytes read
deep-link-parameter = A link may carry dir and prompt, each once, and nothing else
deep-link-encoding = That link's text is not valid percent-encoded UTF-8
deep-link-directory = The link's dir is not an absolute path
# A dir that is a share on another machine or a device path. Not opened, since opening it on Windows
# connects to the machine it names.
deep-link-network-path = The link's dir is a network or device path, which a link may not open
# The first line of a session a link started in the home directory because of where it pointed. The
# path is the link's own and arrives escaped.
deep-link-started-in-home = The link named { $dir }, which is not a directory you have trusted here, so this session started in your home directory
# Under the box while the words an outside link put there are still in it.
deep-link-banner = Prompt from an external link, not sent yet  ·  read it, then Enter sends it
deep-link-banner-long = Prompt from an external link, { $count } characters, not sent  ·  scroll and review it all first
deep-link-banner-unshown = External link, { $count } characters, not all shown or sent  ·  Enter shows more
deep-link-blank-lines-removed = { $count ->
    [one] removed { $count } blank line from that link's prompt
   *[other] removed { $count } blank lines from that link's prompt
    }

## Choosing one of the signed-in accounts' models at a start that nothing serves

# Said above the numbered rows at a start where a ChatGPT sign-in is stored, the model in force is one of
# Brave's and the account lists models.
chatgpt-start-heading = A ChatGPT sign-in is stored, and the account offers these models:
# The same where an xAI sign-in is stored, and where both are and both list models.
xai-start-heading = An xAI sign-in is stored, and the account offers these models:
accounts-start-heading = A ChatGPT sign-in and an xAI sign-in are stored, and the accounts offer these models:
# One row: the name the service shows and the name to give --model. Both are the service's text.
account-start-row = { $name } ({ $key })
account-start-question = Which one will bravebot use? Type its number, or nothing to stop:
# Said after the pick is recorded. The name is the service's text.
account-start-chosen = Using { $name }. It is remembered for the next start, and /model changes it.
# Said instead where what the start reads back is not the pick: the name is one that is not kept or the write
# failed. The start is then refused as it is where nothing is picked.
account-start-not-remembered = Could not remember { $name }, so no model is chosen.
# The same question where a Bedrock account or a gateway is configured and the model in force is Brave's own.
configured-start-heading = A model service is configured, and offers these models:
# What an xAI account that gave no row says at a start, under the first line of the refusal or above the
# rows another account gave. An ended sign-in says xai-ended.
xai-start-listing-unreadable = The xAI account's models could not be listed, so none is offered to choose from. Name one, as in `bravebot -i "<prompt>" --model xai/<model>` or `bravebot "<task>" --model xai/<model>`
xai-start-reaches-no-model = This xAI account lists no model that bravebot offers, so /model offers none. The sign-in stays stored.
# What the xAI sign-in command ends with, after the sign-in is stored. The first is for a start that would
# ask which of the account's models to use, and runs bravebot to be asked; the second is for a start that
# would not ask about the account, because a service of the person's own is configured, whose models a
# start asks about instead, or a model is already in force. Both name a model together with the prompt or
# the task that starts something.
xai-use-by-asking = Run bravebot to be asked which of the account's models to use, or name one, as in `bravebot -i "<prompt>" --model xai/<model>` or `bravebot "<task>" --model xai/<model>`. Once a session is open, /model lists them.
xai-use-by-naming = Name one of the account's models, as in `bravebot -i "<prompt>" --model xai/<model>` or `bravebot "<task>" --model xai/<model>`. Once a session is open, /model lists them.

## A model the ChatGPT account does not offer

# Said where the serving host refuses the model of a turn because the account does not offer it
# (CHATGPT-8). The first is the terminal's and the one-shot run's, lower case with a second sentence for
# the remedy, and the second is the window's, one sentence in sentence case. Neither names the model or
# quotes the service, and neither sends the person to sign in again: the refusal is of the model.
failure-account-model-not-offered = OpenAI does not offer that model to this ChatGPT account. Choose another model
desktop-chatgpt-model-not-offered = OpenAI does not offer that model to this ChatGPT account, so choose another model.

# What the pointer over a target says a click on it does, drawn on the row of hints in the room the
# hints leave. Each is one line in the interface's own voice, and none holds a word of the text the
# target is drawn over. The address or path of a link follows it on the same line where there is
# room.
hover-back = click to leave this view
hover-reply = click to copy this reply
hover-block = click to copy this block
hover-queued = click to take this prompt back into the box
hover-queued-command = click to remove this command from the queue
hover-queued-remove = click to remove this from the queue
hover-queued-clear = click to remove everything waiting
hover-call-toggle = click to expand or collapse this call
hover-call-open = click to open the scroller on this call
hover-delegate = click to open this delegate's view
hover-address = ctrl-click to open this address in the browser
hover-path = click to show this file, ctrl-click to open it in the editor
hover-path-edit = ctrl-click to open this file in the editor
hover-panel-model = click to choose the model
hover-panel-sandbox = click to choose the sandbox mode
hover-panel-effort = click to choose the effort
hover-panel-context = click to see how full the context is
hover-panel-servers = click to list the MCP servers
hover-panel-languages = click to list the language servers
hover-panel-hide = click to hide the panel
hover-panel-files = click to see the files this session changed
hover-panel-file = click to show the edits to this file
hover-panel-close-files = click to go back to the panel
hover-panel-close-peek = click to close the pasted text
hover-panel-edit-previous = click to go to the previous edit
hover-panel-edit-next = click to go to the next edit
hover-panel-name = click to rename this session
hover-panel-task = click to go to the turn that wrote this task
hover-panel-task-delegate = click to go to the turn that wrote this task, ctrl-click to open its delegate's view
hover-panel-detail = click to open or close the words of this task
hover-panel-link = click to open this address in the browser
hover-footer-mode = click to change the permission mode
hover-footer-trail = click to show or hide the trail
hover-footer-shortcuts = click to show or hide the keys
hover-footer-info = click to show the info panel
hover-footer-watch = click to open the view of what the turn did
hover-footer-outputs = click to open what the commands printed
hover-footer-background = click to move the command to the background
hover-footer-held = click to return to the end
hover-standing = click to list what is still going on
hover-footer-cancel-shell = click to leave shell mode
hover-footer-paste = click to paste the picture
hover-item = click to choose this one, click again to take it
hover-scrollbar = click to move the view here, drag the thumb to scroll
hover-pinned = click to go to this prompt
hover-to-tail = click to return to the latest rows
hover-face = click to make it blink or look around

# The small menu a right click opens over a reply, a delegate's block or a held selection. One word
# or short phrase to an item, and each item does what the command or the click it stands for does.
menu-copy = copy
menu-copy-text = copy as text
menu-branch = branch this session
menu-open-delegate = open this delegate

## The prompt that offers a rule for the person's rule files (RECALL-3)
agent-rule-approval-header = Rule
agent-rule-approval-file = File
agent-rule-approval-why = Why
agent-rule-approval-private = These words came from private material, so they cannot be kept as a rule as written. Type the rule in your own words to keep it, or refuse.
agent-rule-approval-keep = Keep this rule
agent-rule-approval-keep-detail = Add it to the file named above. You can edit that file by hand, or type your own wording of the rule instead.
agent-rule-approval-refuse = Don't keep it
# Typed replies to the rule question that mean its first choice, and its second, in a session in lines
# that lists the choices and reads a line (RECALL-3). Comma-separated, matched ignoring case.
agent-rule-approval-yes-words = y, yes, keep, keep it
agent-rule-approval-no-words = n, no, refuse, don't, do not keep it
# The state directory holds the person's home rules file spelled other than AGENTS.md, so no rule
# was written or asked about (RECALL-3). $directory is that directory and $name the file's name.
agent-rule-other-spelling = { $directory } holds { $name }, which is not read as your rules because only AGENTS.md is, so the proposed rule was not written. Rename it to AGENTS.md to keep rules there.
agent-rule-other-spelling-unnamed = { $directory } holds your rules file under a spelling other than AGENTS.md, which is not read as your rules, so the proposed rule was not written. Rename it to AGENTS.md to keep rules there.

## What each catalog calls itself, in a list to choose it from

locale-name = English (US)


## The desktop window. A message here is written into the window's own code rather than the terminal's

ui-settings-appearance = Appearance
ui-settings = Settings
ui-settings-general = General
ui-settings-general-explained = How this window looks and which language it uses
ui-settings-theme = Theme
ui-settings-theme-explained = System follows the OS. Light and Dark stay put regardless of it.
ui-appearance-system = System
ui-appearance-light = Light
ui-appearance-dark = Dark
ui-settings-language = Language
ui-settings-display-language = Display language
ui-settings-language-explained = Automatic follows the language in your settings file, then the system's.
ui-settings-language-automatic = Automatic
ui-settings-language-next-start = Applies the next time bravebot starts.
ui-settings-language-overridden = BRAVEBOT_LOCALE is set, so it decides the language whatever is chosen here.
ui-settings-language-unsaved = Couldn't save the language.
ui-settings-language-unread = Couldn't read the language setting.
ui-settings-restart = Restart
ui-settings-restart-running = A turn is still running. Restart once it has finished or been stopped.
ui-settings-privacy = Privacy
ui-settings-usage-ping = Send a daily usage ping to Brave
ui-settings-usage-ping-explained = Once a day, a count that identifies no one. Nothing is sent while this is off.
ui-settings-usage-ping-locked-environment = Turned off by { $variable } in the environment.
ui-settings-usage-ping-locked-setting = Turned off by usagePing in ~/.bravebot/settings.json.
ui-settings-usage-ping-locked-admin = Turned off by your administrator.
ui-settings-usage-ping-locked-incognito = Off in an incognito session, which records nothing.
ui-settings-usage-ping-unread = Couldn't read the usage ping setting.
ui-settings-usage-ping-unsaved = Couldn't save the usage ping setting. Try again.
ui-settings-crash-reports = Send crash reports to Brave
ui-settings-crash-reports-explained = If BraveBot crashes, a report with the version, your operating system and the line of source that failed is sent the next time it starts. Nothing is sent while this is off.
ui-settings-crash-reports-locked-environment = Turned off by { $variable } in the environment.
ui-settings-crash-reports-locked-admin = Turned off by your administrator.
ui-settings-crash-reports-locked-incognito = Off in an incognito session, which keeps no reports.
ui-settings-crash-reports-unread = Couldn't read the crash reports setting.
ui-settings-crash-reports-unsaved = Couldn't save the crash reports setting. Try again.
ui-settings-tip-of-the-day = Tip of the day
ui-settings-tip-of-the-day-explained = Show a daily tip on the welcome screen highlighting features you might otherwise miss.
ui-settings-tip-of-the-day-unread = Couldn't read the tip of the day setting.
ui-settings-tip-of-the-day-unsaved = Couldn't save the tip of the day setting. Try again.
ui-tip-of-the-day-label = Tip of the day
ui-tip-of-the-day-docs = Read documentation
ui-tip-of-the-day-previous = Previous tip
ui-tip-of-the-day-next = Next tip
ui-tip-of-the-day-turn-off = Turn off tips
ui-accounts-heading = Accounts
ui-accounts-signed-in = Signed in
ui-accounts-key-stored = Key stored
ui-accounts-key-from-environment = Key from the environment
ui-accounts-key-from-file = Key from a file
ui-accounts-no-key-needed = No key needed
ui-accounts-not-signed-in = Not signed in
ui-accounts-unusable = Can't be used
ui-accounts-misconfigured = The configuration can't be read
ui-accounts-with-cli = With the bravebot command-line tool:
ui-accounts-copy-command = Copy command
ui-accounts-sign-out = Sign out
ui-accounts-sign-out-title = Sign out of { $name }?
ui-accounts-sign-out-body = bravebot forgets this sign-in on this computer. Turns that use it stop until you sign in again.
ui-accounts-sign-out-gateway-body = The key still works at { $host } until you revoke it there.
ui-accounts-signed-out = Signed out of { $name }.
ui-accounts-sign-out-failed = Couldn't sign out of { $name }.
ui-accounts-environment-note = These are the sign-ins this app sees. A key set only in a terminal's environment isn't seen here.
ui-accounts-unread = The agent did not list its sign-ins. Rebuild or reinstall the app, then refresh.
ui-accounts-sign-in = Sign in
ui-accounts-waiting = Waiting for you to finish signing in…
ui-accounts-requesting-code = Requesting a code…
ui-accounts-port = Port { $port }
ui-accounts-stops-waiting = Stops waiting at { $time }.
ui-accounts-show-sign-in-window = Show sign-in window
ui-accounts-cancel = Cancel
ui-accounts-cancelled = Sign-in cancelled.
ui-accounts-signed-in-to = Signed in to { $name }.
ui-accounts-sign-in-failed = Couldn't sign in to { $name }.
ui-accounts-sign-in-busy = Another sign-in is already running.
ui-accounts-setup-heading = Sign in to a service
ui-accounts-setup-pointer = Sign in to a ChatGPT, xAI or AWS account, or enter a key for Brave Premium, OpenRouter or another gateway, under Accounts, above.
ui-accounts-enter-key = Enter key
ui-accounts-replace-key = Replace key
ui-accounts-key-window-open = Enter the key in its window.
ui-accounts-show-key-window = Show key window
ui-accounts-key-stored-for = Key stored for { $name }.
ui-accounts-key-not-stored-for = Couldn't store the key for { $name }.
ui-unconfigured-title = Connect a model service
ui-unconfigured-subtitle = The agent has no model service it can use yet. You can keep browsing conversations and writing drafts.
ui-unconfigured-body = Sign in to an account, or set up a gateway or AWS Bedrock, in Agent settings.
ui-unconfigured-open-settings = Open Agent settings
ui-unconfigured-continue = Continue browsing
ui-unconfigured-details = Technical details
# The window's question where nothing configured serves a conversation's model and a sign-in is
# stored: the start heading is the line under the title, the account's models are listed under it, and
# Use picks the one selected.
ui-pick-account-model-title = Choose a model
ui-pick-account-model-use = Use
ui-pick-account-model-not-now = Not now
# The button beside the composer's model picker that opens that question; it does not open by itself.
ui-pick-account-model-open = Choose a model
ui-pick-account-model-open-hint = Nothing configured serves this conversation's model. Choose one of your accounts' models.
# The toast's title where no account offered a model to choose; its line says why.
ui-pick-account-model-none-title = No model to choose
# The toast's title and line after a pick in that dialog. The name is the model's.
ui-pick-account-model-picked = This conversation will use { $name }
ui-pick-account-model-picked-hint = You can change it in the model picker.

# The line under a reply whose turn recalled earlier messages, and its rows (RETRIEVE-27)
ui-recalled-title = { $count ->
    [one] Used { $count } earlier message
   *[other] Used { $count } earlier messages
    }
ui-recalled-you = You
ui-recalled-reply = Reply
ui-recalled-tool = Tool
ui-recalled-exchange = Same exchange
ui-recalled-missing = Not in this transcript
ui-recalled-reveal = Show in the conversation
# What a recalled row opens to: the words that were sent (RETRIEVE-32)
ui-recalled-reading = Reading what was sent…
ui-recalled-unread = Couldn't read what was sent.
ui-recalled-retry = Retry
ui-recalled-nothing = Nothing of this message was sent in this turn.
ui-recalled-running = Shown once the turn ends
ui-recalled-replaced = Sent in an earlier request of this turn, then replaced
ui-recalled-part = Part { $part }
ui-recalled-context = Context, cut to { $bytes } bytes
ui-recalled-from-file = File
ui-recalled-from-skill = Skill
ui-recalled-from-session = Session
ui-recalled-from-other = Earlier
ui-recalled-copy = Copy excerpt
# A clause of the context meter's tooltip (RETRIEVE-28)
ui-context-out-of-request = { $count ->
    [one] { $count } earlier message kept out of the request, recalled when relevant
   *[other] { $count } earlier messages kept out of the request, recalled when relevant
    }
# The Recall block on a bot's details (RETRIEVE-29)
ui-recall-heading = Recall
ui-recall-indexing = Indexing { $indexed } of { $eligible } earlier messages
ui-recall-rebuilding = Rebuilding · { $indexed } of { $eligible } earlier messages
ui-recall-until = Until it finishes, this bot summarises long conversations as before.
ui-recall-ready = { $count ->
    [one] Ready · { $count } earlier message can be recalled
   *[other] Ready · { $count } earlier messages can be recalled
    }
ui-recall-not-available = Not available · this conversation holds content that is not trusted
ui-recall-unavailable-key = Unavailable · key refused
ui-recall-unavailable-unreachable = Unavailable · the service could not be reached
ui-recall-unavailable-failed = Unavailable · the service returned an error
ui-recall-unavailable-out-of-time = Unavailable · the service did not answer in time
ui-recall-fix-key = Check the embeddings key in Settings. Until then, this bot summarises long conversations as before.
ui-recall-unconfigured = Not set up · choose an embeddings service in Settings
# Shown once at the top of the sidebar, before the first usage ping is sent.
ui-usage-ping-notice = Once a day, BraveBot sends Brave an anonymous usage ping with the version, your operating system, how it was installed, which interface and kind of backend you use, whether you have premium, and whether this is your first use today, this week and this month. It never holds your prompts, files or keys. You can turn it off in Settings, under General.
ui-usage-ping-notice-short = Once a day, BraveBot sends Brave an anonymous usage ping. It never holds your prompts, files or keys.
ui-usage-ping-notice-more = More…
ui-usage-ping-notice-less = Less
ui-usage-ping-notice-settings = Open settings
ui-usage-ping-notice-dismiss = Dismiss usage ping notice
# Shown once, docked like the usage ping notice, by a launch that is sending crash reports (CRASH-9).
# The variable and the setting are the ways of turning it off, and are not a translator's to
# reword.
ui-crash-reports-notice = If BraveBot crashes, it sends Brave a report the next time it starts. The report holds the version, your operating system and the line of BraveBot's source that failed. It never holds your prompts, files or keys. You can turn this off in Settings, under General, or by setting BRAVEBOT_CRASH_REPORTS=0 in the environment.
ui-crash-reports-notice-short = If BraveBot crashes, it sends Brave a report the next time it starts. It never holds your prompts, files or keys.
ui-crash-reports-notice-more = More…
ui-crash-reports-notice-less = Less
ui-crash-reports-notice-settings = Open settings
ui-crash-reports-notice-dismiss = Dismiss crash reports notice
# The Folders section of the Files tab, and the More menu item that adds one: folders open beside the
# project in one chat, as /add-dir opens them in the terminal. $name is a folder's own name.
ui-folders-heading = Folders
ui-folders-about = Folders open beside the project in this chat. The agent can read and change files in them until you close them.
ui-folders-empty = Only the project is open.
# The context column's Overview tab when every section in it is turned off (PANEL-20).
ui-context-all-off = Every section is turned off. Use Choose sections to show one.
# The button at the end of the context column's head that opens the checklist of its sections (PANEL-20).
ui-context-sections = Choose sections
# The heading row at the top of that checklist.
ui-context-sections-heading = Sections
ui-folders-add = Add folder…
ui-folders-close = Close { $name }
ui-folders-close-explained = Close { $name } · The agent can no longer reach it
ui-folders-wait = Wait for the turn to finish
ui-folders-not-added = The folder could not be added.
ui-folders-not-closed = The folder could not be closed.
ui-folders-added = Folder added
ui-folders-closed = Folder closed
# The questions a chat asks once its trust question is answered, about what the checkout's settings
# files ask for (PERM-15, TRUST-9): whether to grant the allow rules they propose, and whether to
# open each directory they name. $count is a number, $file and $path are paths, $problem is the
# agent's sentence about why a folder could not be opened.
ui-project-rules-title = Project rules
ui-project-rules-subtitle = Grant the allow rules this project proposes?
ui-project-rules-about = This project's settings files propose these allow rules. A granted rule answers its question for you, so the agent does what the rule covers without asking.
ui-project-rules-list = Proposed rules
ui-project-rules-from = from { $file }
ui-project-rules-granted-before = { $count ->
    [one] { $count } rule from these files was granted before and stays granted:
   *[other] { $count } rules from these files were granted before and stay granted:
    }
ui-project-rules-keeping = A grant is kept in { $path }, so later chats here are not asked about these rules again. A rule edited since is asked about again.
ui-project-rules-this-chat = A grant lasts for this chat only and is not written down.
ui-project-rules-decline-about = Keep asking me, and each action these rules cover asks you first, as it would without them.
ui-project-rules-decline = Keep asking me
ui-project-rules-grant = { $count ->
    [one] Grant { $count } rule
   *[other] Grant { $count } rules
    }
ui-project-rules-not-kept = Granted for this chat only: the grant could not be written to { $path }, so the next chat here will ask again.
ui-project-folder-title = Open a folder
ui-project-folder-subtitle = Open this folder beside the project?
ui-project-folder-named = This project's settings name it as
ui-project-folder-open-about = Open it, and the agent can read and change files in it in this chat, as with Add folder. It is listed under Folders, where you can close it.
ui-project-folder-decline-about = Don't open it, and the agent cannot reach it from this chat.
ui-project-folder-remaining = { $count ->
    [one] { $count } more folder to ask about after this one.
   *[other] { $count } more folders to ask about after this one.
    }
ui-project-folder-open = Open folder
ui-project-folder-decline = Don't open
ui-project-folder-not-opened = { $path } was not opened: { $problem }
ui-project-skills-title = Read these skills?
ui-project-skills-about = Another agent keeps skills in { $directory }. Reading them puts each skill's name and description in front of the model and lets it load the skill.
ui-project-skills-kept = Your answer is kept in { $path }, and you are not asked again.
ui-project-skills-this-chat = Your answer lasts for this chat only and is not written down.
ui-project-skills-regardless = sharedSkillDirectories in ~/.bravebot/settings.json answers this in advance.
ui-project-skills-remaining = { $count ->
    [one] { $count } more skills folder to ask about after this one.
   *[other] { $count } more skills folders to ask about after this one.
    }
ui-project-skills-read = Read them
ui-project-skills-decline = Leave them unread
ui-project-skills-not-kept = The answer about { $directory } could not be written to { $path }, so it holds for this chat only and a later one asks again.
ui-project-questions-waiting-trust = Answer the trust question before sending.
ui-project-questions-waiting-rules = Answer the question about this project's rules before sending.
ui-project-questions-waiting-folder = Answer the question about a folder this project names before sending.
ui-project-questions-waiting-skills = Answer the question about another agent's skills before sending.
ui-project-questions-stale = That question had been answered already, so the answer was not used. What is waiting now is shown.
# The folded note above a chat about what its settings files wrote, for the parts the questions
# above changed.
ui-rules-note-granted-summary = { $count ->
    [one] { $count } project rule granted.
   *[other] { $count } project rules granted.
    }
ui-rules-note-granted = These allow rules this project's settings propose are granted, so they are in force:
ui-rules-note-granted-before = granted before
ui-rules-note-granted-record = The grant is kept in { $path }, so later chats here are not asked about them. A rule the project edits is asked about again.
ui-rules-note-granted-this-chat = They are granted for this chat only.
ui-rules-note-proposed = These allow rules this project's settings propose were not granted. An allow rule answers a question for you, so only one you grant, or one in your own settings file, is in force. You will still be asked:
ui-rules-note-directories = A settings file named these directories, and they are not open:
ui-rules-note-refused = These directories a settings file named cannot be opened:
ui-rules-note-dropped = These keys were not read as written:
gcloud-not-installed = The Google Cloud CLI (`gcloud`) was not found. Install it and run `gcloud auth application-default login`, or set GOOGLE_API_KEY to use Google Vertex AI with a key.
gcloud-refused = The Google Cloud CLI gave no access token ({ $detail }). Run `gcloud auth application-default login`.
gcloud-no-token = the reply was not a token
gcloud-no-reason = the Google Cloud CLI gave no reason
gcloud-login-incomplete = the sign-in did not complete
gcloud-revoke-incomplete = the revoke did not complete
google-class-refused = Google refused the request
google-class-rate-limited = Google is limiting requests; try again later
google-class-unavailable = Google is unavailable; try again later
google-class-incomplete = Google's reply could not be read
google-class-transport = Google could not be reached
google-not-signed-in = not signed in to Google. Run `bravebot auth login google` to sign in
google-ended = the Google sign-in has ended. Run `bravebot auth login google` to sign in again
google-renewal-failed = the Google sign-in could not be renewed: { $reason }
google-unusable = the stored Google sign-in could not be read. Run `bravebot auth status google` to see why
auth-status-google-account-expires = signed in to Google with bravebot's own sign-in; the access token expires { $expires }
auth-status-google-account-nowhere = there is nowhere to keep a Google sign-in on this machine
auth-status-google-account-none = no Google sign-in of bravebot's own is stored
doctor-gateway-token-google-cloud = none needed (the Google Cloud CLI is asked for an access token)
schedule-usage = schedule takes add, edit and a number, list, remove, pause, resume, clear and a number, pending with or without a number, run-now and a number, or history with or without a number
schedule-add-usage = schedule add takes --cron and five fields in quotes, --prompt and the text, and may add --dir and a directory, --scheduler and crontab, launchd or systemd, --deliver-to and the absolute path of a program, --quiet, --cap and a limit such as 500k or "40 credits" in quotes with --per and day, week, month or year and optionally --zone and a time zone name, and --accept-edits or --dangerously-skip-permissions
schedule-add-needs-a-terminal = schedule add is typed at a terminal, so that a run cannot add an entry to run again.
schedule-add-mode-on-the-command-line = an entry added here can only read. To let its run write, add it with bravebot schedule add on the command line and give --accept-edits or --dangerously-skip-permissions there.
schedule-command-unclosed-quote = /schedule: a quotation mark is opened and never closed.
schedule-command-running = Run started in the background; its result is shown here when it ends.
schedule-cron-invalid = The cron expression needs five fields of digits and * / , - only, each inside its range and with no step of zero, such as "0 9 * * 1-5".
schedule-prompt-invalid = The prompt is empty, too long, or begins with -.
schedule-directory-invalid = The directory name holds a line break.
schedule-destination-invalid = --deliver-to needs the absolute path of a program that exists and is a file, with no control character in it.
schedule-destination-to = delivers to { $path }
schedule-destination-none = delivers nowhere
schedule-delivery-not-started = schedule { $id } ran, but its result was not delivered: { $path } could not be started.
schedule-delivery-failed = schedule { $id } ran, but its result was not delivered: { $path } ended with a failure status.
schedule-delivery-timed-out = schedule { $id } ran, but its result was not delivered: { $path } was still running after { $seconds } seconds and was stopped.
schedule-no-store = There is no state directory to keep the entry in.
schedule-failed = The entry could not be written.
schedule-install-failed = The scheduler could not be read or changed, so no entry was added or removed. An entry needs the crontab, launchctl or systemctl program, whichever it was made for.
schedule-job-unwritable = The expression cannot be written for that scheduler: it gives more times than a launchd job holds, or the program's path holds a control character.
schedule-added = Added schedule { $id }.
schedule-edit-usage = schedule edit takes the number of an entry, then --cron and five fields in quotes, --prompt and the text, or both, and may add --revision and the number of the revision the entry is at
schedule-edit-needs-a-terminal = schedule edit is typed at a terminal, so that a run cannot change what runs again.
schedule-edit-prompt-on-the-command-line = schedule { $id } may write, so its prompt is not changed here. Change it with bravebot schedule edit on the command line.
schedule-edit-cron-on-the-command-line = the expression of schedule { $id } is not changed from the window. Change it with bravebot schedule edit on the command line.
schedule-edit-stale = schedule { $id } is at revision { $current }, not { $given }, so nothing changed.
schedule-edit-running = schedule { $id } is running, and replacing its launchd job would stop the run. Change the expression after it ends.
schedule-edit-install-failed = The scheduler could not be read or changed, so schedule { $id } is as it was.
schedule-edit-restore-failed = The scheduler did not take the new expression for schedule { $id }, nor the old one back. Check the scheduler, then run schedule edit { $id } --cron with the expression you want.
schedule-edited = Edited schedule { $id }, now at revision { $revision }.
schedule-flag-revision = revision { $revision }
schedule-limit-read = reads and reports only: every write is refused, because nobody is there to ask
schedule-limit-accept-edits = may write files: edits are accepted, and nothing else is answered
schedule-limit-bypass = may do anything: every question is answered yes
schedule-none = No schedule is set.
schedule-row = { $id }  { $cron }  { $scheduler }  { $directory }  { $limit }  { $prompt }
schedule-missing = No schedule { $id } is set.
schedule-removed = Removed schedule { $id }.
schedule-ran = schedule { $id } ran, status { $status }, session { $session }
schedule-ran-quiet = schedule { $id } ran, status { $status }, session { $session }, quiet
schedule-history-none = No scheduled run is recorded.
schedule-history-row = { $id }  { $when }  { $outcome }  status { $status }  { $duration }  session { $session }  tokens { $tokens }
schedule-state-paused = paused
schedule-state-active = active
schedule-state-failing = failing ({ $count } consecutive failures)
schedule-flag-quiet = quiet
schedule-already-paused = Schedule { $id } is already paused.
schedule-not-paused = Schedule { $id } is not paused.
schedule-paused-now = Paused schedule { $id }. Its crontab line stays, and a firing is skipped until it is resumed.
schedule-resumed = Resumed schedule { $id }.
schedule-pending-header = Schedule { $id } stopped at a question:
schedule-pending-none = No schedule is waiting on a question.
schedule-cleared = Cleared the question schedule { $id } stopped at.
schedule-nothing-to-clear = Schedule { $id } has no question to clear.
schedule-stopped-at-question = schedule { $id } stopped at a question. Run bravebot schedule pending to read it.
schedule-skipped-paused = schedule { $id } is paused, so this firing was skipped.
schedule-skipped-running = schedule { $id } is still running from the last firing, so this firing was skipped.
schedule-skipped-capped = schedule { $id } has spent its cap for this period, so this firing was skipped.
schedule-flag-cap = { $limit } per { $period } in { $zone }, { $left } left

# The words the phone's apps draw for the states the session presenter gives (LOCALE-9).
# The presenter names each by id in crates/session-presenter/src/messages.rs, and the phone's
# library says them from a table written from here, so a message goes in this file and nowhere else.
phone-composer-label = Message
phone-composer-placeholder = Let's do something great
phone-composer-project = Project { $name }
phone-control-send = Send
phone-control-cancel = Cancel
phone-control-cancel-hint = Stops the turn and refuses any question it is waiting on
phone-note-detached = This session is closed.
phone-note-connection-lost = The connection was lost. Start a new session to continue.
phone-note-fell-out-of-step = This session fell out of step. Start a new session to continue.
phone-note-answer-trust = Answer the trust question to start.
phone-note-trust-on-computer = This directory isn't trusted yet. Answer the question on the computer the host runs on.
phone-note-watch-only = This phone can watch this session but not act on it.
phone-problem-not-waiting = That question is not waiting any more.
phone-problem-turn-running = A turn is already running.
phone-problem-refused = The request was refused ({ $code }).
phone-problem-not-sent = This could not be sent: { $detail }
phone-problem-nothing-stopped = That turn had already ended, so nothing was stopped.
phone-problem-failed = Something went wrong. Try again.
phone-note-stopped = The computer stopped this phone in this session. Nothing can be sent until you approve the phone there.
phone-problem-stopped = The computer stopped this phone in session { $session }. Type approve NAME { $session } on the computer, where NAME is this phone's name there, then try again.
phone-problem-kept-out = A fetch or a command with no sandbox was approved for one turn in that session, so the computer keeps this phone out of it until the session closes. Approving this phone on the computer does not change that.
phone-problem-past-ceiling-at-start = The computer did not start a session there, because it would go past what you approved for this phone.
phone-stopped-title = Stopped by the computer
phone-stopped-past = This session went past what you approved for this phone:
phone-stopped-how = To let this phone go on, type approve NAME { $session } on the computer, where NAME is this phone's name there. This screen goes on by itself once you do.
phone-session-stopped = Stopped
phone-went-project-directory = A different project folder
phone-went-open-directories = More folders open in the session
phone-went-trusted-paths = More files and folders trusted
phone-went-distrusted-paths = Fewer files and folders distrusted
phone-went-undecided-paths = A change to the files and folders left undecided
phone-went-programs = More programs vouched for
phone-went-exposed-files = More files agreed to be shown
phone-went-mcp-servers = More servers the agent may use
phone-went-references = More references
phone-went-skill-directories = More skill folders
phone-went-checkouts = More checkouts kept
phone-went-language-servers = More language servers started
phone-went-standing-answers = More tools the agent no longer asks about
phone-went-allow-rules = More allow rules
phone-went-ask-rules = Fewer ask rules
phone-went-deny-rules = Fewer deny rules
phone-went-sandbox-mode = A less strict sandbox mode
phone-went-permission-mode = A less strict permission mode
phone-went-reads-outside = Reads beyond the workspace
phone-went-automatic-vetting = A change to automatic vetting
phone-went-confined-lines = Confined commands that start without asking
phone-went-unknown = Something the computer did not approve for this phone
phone-chat-new-session = New session
phone-chat-working = Working…
phone-chat-omitted = { $count ->
    [one] { $count } earlier item is no longer kept, so it is not shown.
   *[other] { $count } earlier items are no longer kept, so they are not shown.
    }
phone-chat-ready-in = Ready in { $name }
phone-chat-ready-lede = Ask for a change, a review or an explanation. Nothing is written without your approval.
phone-chat-suggestions-heading = Try one of these
phone-chat-suggest-summarise = Summarise this project
phone-chat-suggest-find-a-bug = Find and fix a bug
phone-chat-close = Close session
phone-chat-close-running = A turn is running. Closing the session stops it.
phone-chat-close-keep = Keep it open
phone-chat-sessions = Sessions
phone-chat-calls-made = Calls made
phone-chat-no-calls = No calls yet.
phone-chat-acted-last = Last acted: { $name }
phone-announce-write = A file write is waiting for your answer.
phone-announce-run = A command is waiting for your answer.
phone-announce-fetch = A page fetch is waiting for your answer.
phone-announce-ask = A question is waiting for your answer.
phone-announce-trust = This project needs your trust answer before it can start.
phone-kind-write = Write a file
phone-kind-run = Run a command
phone-kind-fetch = Fetch a page
phone-kind-ask = A question
phone-approval-waiting = Waiting for your answer
phone-approval-approved = Approved
phone-approval-rejected = Rejected
phone-approval-answered = Answered
phone-approval-resolved = Resolved
phone-quarantine-heading = Untrusted content from outside
phone-quarantine-label = Label
phone-quarantine-origin = Origin
phone-quarantine-preview = Preview, lines shown: { $shown } of { $lines }
phone-reach-no-model = No model has read this.
phone-reach-not-planner = The planner has not read this.
phone-row-withheld = Content from outside is shown on the computer, not on this phone.
phone-unreadable-prompt = A message could not be shown.
phone-unreadable-narration = A note could not be shown.
phone-unreadable-quarantined = Content from outside could not be shown.
phone-unreadable-approval = A question could not be shown.
phone-unreadable-reply = The reply could not be shown.
phone-unreadable-error = A failure could not be shown.
phone-unreadable-activity = An action could not be shown.
phone-failure-cancelled = Cancelled
phone-failure-failed = The turn failed
phone-prompt-attached = Read { $path }
phone-prompt-watch = Watch { $number } on { $path }
phone-prompt-automatic = Automatic turn · file contents still follow normal read permissions
phone-prompt-consolidation = Asked to bring its memory up to date
phone-prompt-vetted = Read the vetted file { $reference }
phone-call-running = Running
phone-call-unfinished = Did not finish
phone-call-done = Done
phone-call-failed = Failed
phone-call-from-outside = From outside
phone-session-needs-setup = Needs setup
phone-session-ready = Ready
phone-session-working = Working
phone-session-needs-answer = Needs your answer
phone-session-done = Done
phone-session-failed = Failed
phone-session-cancelled = Cancelled
phone-session-closed = Closed
phone-session-answer = Answer
phone-list-asking = Listing sessions…
phone-list-not-kept = This host does not keep a list of sessions.
phone-list-empty = No sessions yet.
phone-list-failed = Sessions could not be listed.
phone-list-stale = Sessions could not be refreshed. These were listed last.
phone-link-not-paired = Not paired with a host.
phone-link-background = Not connected while the app is in the background.
phone-link-connecting = Connecting…
phone-link-connected = Connected
phone-link-waiting = Could not reach the host. Trying again…
phone-link-waiting-long = The host has not answered for some time. Check that it is running, then try again.
phone-link-not-the-paired-host = This is not the host this phone paired with.
phone-link-no-longer-accepted = The host no longer accepts this phone.
phone-link-try-again = Try again
phone-link-discard = Discard messages with no answer
phone-link-open-settings = Open settings
phone-pairing-invitation-label = Invitation from the computer
phone-pairing-invitation-hint = Type or paste the link the computer shows when you type pair.
phone-pairing-invitation-unreadable = That is not an invitation from the computer. Copy the whole link it shows.
phone-pairing-host-address = Computer's address
phone-pairing-host-key = Start of the computer's key hash, which the computer also shows
phone-pairing-pair = Pair
phone-pairing-code-instruction = Type this code on the computer
phone-pairing-waiting = Waiting for the code to be typed on the computer…
phone-pairing-paired = Paired with the computer.
phone-pairing-refused = The computer refused the pairing. It shows why where you typed pair.
phone-pairing-key-differs = The computer's key is not the one in the invitation, so nothing was sent to it.
phone-pairing-no-secure-lock = This phone has no secure screen lock. Set a PIN, pattern or password in the phone's settings, then try again.
phone-pairing-no-route = The phone found no route to the computer. Check that the phone and the computer are on the same network or tailnet, and that the address in the invitation is one the phone can reach.
phone-pairing-not-accepted = The computer running Bravebot did not accept the connection. Check that it is running with --listen, that its firewall allows it (type check on the computer shows), and that the phone and the computer are on the same network or tailnet.
phone-pairing-closed-before-handshake = The computer running Bravebot ended the connection before the phone could check its key. Check that it is running with --listen, that its firewall allows it (type check on the computer shows), and that the phone and the computer are on the same network or tailnet. A computer that was restarted with a new key, or that no longer holds this phone, ends the connection this way too. Then type pair on the computer and pair this phone again with the link it shows.
phone-pairing-workspace-label = Folder on the computer
phone-pairing-workspace-hint = The folder the computer shows when you type pair, which sessions started from this phone open in.
phone-pairing-local-network-denied = Bravebot is not allowed to reach devices on the local network. Allow it in the app's settings, then try again.
phone-pairing-key-unavailable = The phone could not make or use its key for the computer.
phone-pairing-failed = Pairing did not finish. Try again with a new invitation.
phone-pairing-replace-question = This phone is already paired with a computer. Pairing again replaces that pairing and drops any message not yet answered. Pair again?
phone-pairing-replace-confirm = Replace the pairing
phone-pairing-replace-cancel = Keep the pairing
phone-not-here-title = Cannot be answered here
phone-not-here-kind = Kind of question
phone-not-here-unreadable = The request could not be read completely, so it is not offered for an answer.
phone-not-here-trust-unreadable = The trust question could not be read completely, so it is not offered for an answer.
phone-not-here-not-this-device = This device cannot answer that kind of question.
phone-not-here-on-the-computer = This question is answered on the computer, so it is not offered here.
phone-way-cancel = Cancel the turn to refuse this question.
phone-way-new-session = No turn has started, so there is none to cancel. Open the menu and start a new session.
phone-way-another-device = This question is answered on another device.
phone-card-reject = Reject
phone-card-scroll = Scroll to read the rest before you approve
phone-card-private-value = This carries a value you registered as private, so you are asked about it.
phone-card-ambient = Reaches access nothing here holds
phone-card-ambient-entry = { $authority }: { $named }
phone-card-lent = Asks to be lent
phone-intent-create = Create a file
phone-intent-overwrite = Replace a file
phone-intent-edit = Edit a file
phone-intent-remove = Delete a file
phone-write-path = Path
phone-write-effect = Effect
phone-write-effect-existing = Changes a file that exists
phone-write-effect-new = Creates a new file
phone-write-counts = Lines added: { $added }, removed: { $removed }
phone-write-counts-approximate = Lines added: { $added }, removed: { $removed } (approximate)
phone-write-line-endings = Line endings
phone-write-since-checkout = This path was written after the checkout this change was made from.
phone-write-credentials = Credentials found in the text
phone-write-remark = { $lines ->
    [one] Note, { $lines } line
   *[other] Note, { $lines } lines
    }
phone-write-hidden = { $count ->
    [one] { $count } hidden character in the changed lines is written out
   *[other] { $count } hidden characters in the changed lines are written out
    }
phone-change-added = Added: { $text }
phone-change-removed = Removed: { $text }
phone-change-kept = Kept: { $text }
phone-change-elided = { $count ->
    [one] { $count } unchanged line not shown
   *[other] { $count } unchanged lines not shown
    }
phone-untrusted-heading = Untrusted content
phone-untrusted-detail = This text came from outside and nobody has vouched for it. Reviewing it is not the same as reviewing the model's own work.
phone-approve-write = Approve write
phone-run-as-written = As written
phone-run-plan = Plan
phone-run-programs = { $count ->
    [one] { $count } program
   *[other] { $count } programs
    }
phone-run-name = Name
phone-run-resolves-to = Resolves to
phone-run-not-resolved = Did not resolve to a file
phone-run-runs = Runs
phone-run-directory = Directory
phone-run-writes = Writes to
phone-run-input = Input
phone-run-private-data = This hands your private data to a program.
phone-run-protected = A destination is a protected path.
phone-run-not-confined = Not confined
phone-run-covers-once = Approving covers this run only. It is never remembered from this device.
phone-approve-once = Approve once
phone-fetch-connects-to = Connects to
phone-fetch-address = Address as sent
phone-fetch-redirected = Redirected from
phone-fetch-caption = What comes back is kept apart from the model whatever you answer. Approving covers this address only.
phone-approve-fetch = Approve fetch
phone-ask-title = { $count ->
    [one] { $count } question
   *[other] { $count } questions
    }
phone-ask-hint = Choose or type an answer to send it, or decline.
phone-ask-type = Type your answer
phone-ask-type-own = Or type your own answer
phone-ask-own-label = Your own answer to: { $header }
phone-ask-decline = Decline
phone-ask-send = Send answers
phone-trust-title = Project trust
phone-trust-question = Do you trust this directory?
phone-trust-directory = Directory
phone-trust-not-kept = This answer is not kept. It applies to this session only.
phone-trust-kept-in = A yes is kept in
phone-trust-kept-explained = A yes is written to that file and applies to later sessions in this directory.
phone-trust-yes-explained = Trust it and files here are read normally, so ordinary work proceeds without a prompt for every edit.
phone-trust-no-explained = Decline and nothing here is trusted. The agent still works on these files, but never reads them: they go to an isolated processor, and you see every change before it is applied.
phone-trust-no = Don't trust
phone-trust-yes = Trust this directory

## The bots layout

bots-heading = Bots
bots-none = No bots yet. Press n to make one here.
bots-keys-empty = n makes a bot
bots-keys-in-use = n makes a bot  ·  e edits it  ·  a archives it
bots-keys-archived = n makes a bot  ·  e edits it  ·  r restores it  ·  d deletes it
bots-keys-form = Tab moves between fields  ·  Enter saves  ·  Esc cancels
bots-form-make = New bot
bots-form-edit = Edit bot
bots-form-name = Name
bots-form-purpose = Purpose
bots-form-model = Model
bots-delete-only-archived = Delete is only for an archived bot.
bots-archive-question = Archive { $name }? y archives it, and any other key keeps it.
bots-delete-question = Delete { $name }? y deletes it, and any other key keeps it.
bots-file-unreadable = The bots file could not be read: { $path } ({ $reason })
bots-old-rows-waiting = The bots saved by an earlier version are still in { $path } and could not be moved to the bots file, so they are not listed.
bots-entries-left-out = Some entries in { $path } are not valid bots and are not listed.
bots-incognito = A bot's session is not started with --incognito, because the conversation could not be recorded.
bots-no-data-folder = This bot's home folder cannot be named on this machine, so the session was not started.
bots-no-such-bot = There is no bot named { $slug }.
bots-conversation-gone = That conversation is no longer in this bot's list, so the session was not started.
bots-conversation-unreadable = That conversation could not be read, so the session was not started.
bots-folder-unusable = The session was not started in { $directory }: { $problem }
bots-definition-missing = { $definition } does not resolve, so this turn runs nothing.
bots-home-held = { $definition } cannot be read from a folder that holds the home directory, so this turn runs nothing.
bots-folder-not-text = This turn was not sent, because the folder's name is not text and the conversation could not be recorded.
bots-folder-refused = This bot has not been given { $directory }.
bots-working-in = Working in { $directory }
bots-delete-while-running = Delete is refused while a turn of this bot is in progress.
bots-bg-refused = /bg is not available in a bot's session. A background process takes its definition from the record, and this session records none.
bots-conversations = Conversations
bots-no-conversations = No conversations yet.
bots-memory = Memory
bots-memory-empty = No memory yet.
bots-memory-while-running = A save is refused while a turn of this bot is in progress.
bots-memory-refused = { $path } was not saved: { $reason }
bots-asked-to-update = Asked to bring its memory up to date
bots-need-width = The panes need a wider terminal: at least { $columns } columns.
bots-choose-a-bot-first = Choose a bot first. This screen takes /layout, ? and leaving.
bots-hint = ? for shortcuts  ·  Esc to the prompt  ·  { $chord } switches  ·  /layout default for a session
bots-hint-without-panes = ? for shortcuts  ·  /layout default for a session
bots-layout-refuses-branch-and-resume = The bots layout holds only bots. Use --fork to fork a session and --resume to resume one.
bots-layout-refuses-manifest = /manifest is not available in the bots layout.
layout-draws-no-info-panel = The bots layout draws no info panel.
layout-needs-a-name = /layout takes the name of a layout: { $names }.
layout-unknown = There is no layout named { $name }. The layouts are { $names }.
layout-already-open = The { $name } layout is already open.
layout-refused-running = /layout does not end a session while a turn is running. Stop the turn first.
layout-refused-queued = /layout does not end a session while lines are waiting to be sent.
layout-refused-pending = /layout does not end a session while a /loop, /goal or /after is pending.
layout-refused-incognito = /layout does not end a session in an incognito run, because no record of it is kept to come back to.
layout-refused-agent = /layout does not end a session that works under an agent definition, because the next session would not keep it.
layout-refused-form = /layout does not end a session while a form or a confirmation is open. Save or cancel it first.
cli-layout-needs-a-name = --layout needs the name of a layout: { $names }
cli-layout-unknown = there is no layout named { $name }; the layouts are { $names }
cli-layout-not-with = --layout opens the interface with no session begun, so it does not go with { $other }
delegate-validation-why = Running the definition's validation
delegate-validation-passed = validation passed after { $repairs } repair rounds
delegate-validation-out-of-repairs = incomplete: the validation still failed after { $repairs } repair rounds
delegate-validation-out-of-rounds = incomplete: the validation failed and no rounds or tokens were left for a repair
delegate-validation-not-run = incomplete: the validation did not run to an exit status
delegate-validation-run-ended = incomplete: the run ended before the validation passed
