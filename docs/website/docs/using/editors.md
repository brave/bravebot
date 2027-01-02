---
sidebar_position: 8
title: Using Brave Bot in an editor
description: Run Brave Bot through the Agent Client Protocol in an editor, send prompts and attachments, use multiple workspace roots, and handle approvals and permission settings.
---

# Using Brave Bot in an editor

`bravebot acp` runs a session for an editor that speaks the
[Agent Client Protocol](https://agentclientprotocol.com), such as Zed. The editor starts the
program, draws the conversation, and shows each question as an approval.

In Zed, declare it as a custom agent in your settings:

```json
{
  "agent_servers": {
    "Brave Bot": {
      "type": "custom",
      "command": "bravebot",
      "args": ["acp"]
    }
  }
}
```

This works with any installed copy of `bravebot`. The command reads the protocol on its standard
input and writes it on its standard output, so it prints nothing else there. It takes `--settings
<file>` and refuses `--dangerously-skip-permissions` and `--dangerously-bypass-approvals-and-sandbox`,
because an editor is always asked.

A build of the workspace also makes `bravebot-acp`, which runs the same server and takes the same
`--settings` option. Use `"command": "bravebot-acp"` with `"args": []` to start it instead. That program offers no way to sign in ([below](#signing-in-from-an-editor)).

## From the desktop app

The desktop app ships `bravebot-acp`, so an editor can start a session without the command-line
`bravebot` installed. The program is at:

| Platform | Path |
|---|---|
| macOS | `/Applications/Brave Bot.app/Contents/Resources/bravebot-acp` |
| Linux | `/opt/brave-bot/resources/bravebot-acp` |
| Windows, installed for you | `%LOCALAPPDATA%\BraveSoftware\Brave Bot Desktop\Application\bravebot-acp.exe` |
| Windows, installed for every user | `%ProgramFiles%\BraveSoftware\Brave Bot Desktop\Application\bravebot-acp.exe` |

In Zed, give the full path as the command and no arguments. On macOS:

```json
{
  "agent_servers": {
    "Brave Bot": {
      "type": "custom",
      "command": "/Applications/Brave Bot.app/Contents/Resources/bravebot-acp",
      "args": []
    }
  }
}
```

Sign in once in the desktop window before you start a session from the editor. `bravebot-acp`
offers the editor no authentication methods, and it uses the sign-in the desktop app stored, so a
prompt sent before you have signed in fails.

## Signing in from an editor

An editor that shows authentication methods lists one for each way `bravebot auth login` takes, each
by the word you would type after `auth login`:

| Method | What it signs in to |
|---|---|
| `brave` | Brave's premium service, with a key bravebot keeps |
| `bedrock` | Amazon Bedrock, with an AWS account |
| `import` | the model services Claude Code, opencode, Ollama, LM Studio or llama-server have |
| `gateway` | a model service, with a key bravebot keeps |
| `chatgpt` | a ChatGPT Plus or Pro account, in a browser |
| `xai` | an xAI SuperGrok subscription, with a code entered on any device |
| `google` | Gemini on Vertex AI |

An editor that can run a command in a terminal starts `bravebot acp --login <method>`
there, adding the two arguments to the command your settings give. That runs `bravebot auth login
<method>` and ends with its status, so the sign-in happens in a terminal you can see and the editor
never reads the key or the browser code. `bravebot acp --login` takes one of the words above and
nothing else. An editor that cannot run a command shows each method's description, which ends with
the command to type yourself, such as `bravebot auth login brave`.

When you choose a method, the editor asks the agent to authenticate with it. The agent does not sign
you in. It answers whether `bravebot auth status` finds that way signed in now, and it says no
with an error that names the command to run in a terminal. Run it, then choose the method again.
A word that is not one of the methods is refused, `leo` among them, and a refusal changes nothing.
The check reads your own settings, or the file `--settings` names, and never the project's. Nothing
it answers holds a key, token, account name or path.

Two ways are checked differently from `bravebot auth status`. `import` keeps no sign-in of its own,
so it answers yes where at least one model service key or Amazon Bedrock account is usable, which is
what an import writes. A key for Brave, or a ChatGPT, xAI or Google account made another way, does
not make it answer yes. `gateway` and `bedrock` answer yes only where every key, or every AWS account,
the configuration names is usable. The `bedrock` check asks the AWS CLI about every account at once
and waits up to 5 seconds, and the `google` check waits up to 20 seconds for the Google Cloud CLI. The
agent does not read the editor's other messages while it waits, so the editor sees no answer until the
check ends.

## What an editor is told about signing in

An editor can ask whether signing in is needed, and is told again when that changes, whichever of
`bravebot acp` and `bravebot-acp` it starts. The answer is about your default model, under your own
settings or the file `--settings` names:

- **authenticated**: what serves the model is signed in.
- **unauthenticated**: it is not, or the sign-in has lapsed.
- **not_required**: the model needs no sign-in, such as a local server with no key, or a Brave
  model with no premium key, where a prompt goes to the free service.
- **unknown**: it could not be told, for example because the AWS CLI did not answer.

With it comes a list of the ways that are signed in, by name, saying which one serves the default
model. It holds no key, token, expiry, account or profile name, address or model name.

A change you make elsewhere, such as `bravebot auth login` in a terminal, reaches an idle editor in
about 10 seconds. An AWS or Google Cloud session is asked about once a minute, so one that lapses
can take that long. Nothing is checked until the editor first asks. From then, while it stays
connected, `aws` or `gcloud` runs once a minute where your settings use them.

## Crash reports

Both programs send a crash report to Brave the next time they start after a panic, unless you turned
reports off. At your first prompt in a launch that is reporting, they say so once as a message in
the session: what a report holds and how to turn reports off. The message is the same one the
terminal and the desktop app show, and the three share one record, so a person told in one is not
told in another. Nothing is written to standard output outside the protocol, and a launch that is
not reporting says nothing. See [`crashReports`](../customize/configuration.md#crashreports).

## Model, mode and effort level

An editor that draws session options shows three selectors, and each is changed from the editor.

- **Mode** offers `ask`, `acceptEdits` and `plan`. It never offers `bypass` or `auto`, and a request
  for either is refused. An editor that reads `modes` and uses `session/set_mode` goes on working.
  Every change of the mode, including the one a plan's approval makes, is sent to the editor as a
  `current_mode_update` message, so its selector shows the mode the session is in. A change that did
  not come from the editor's own `session/set_config_option` request is also followed by a
  `config_option_update` message that lists the options again.
- **Model** offers the models of your roster for the session's directory, the list the desktop
  model picker shows. It is read once, when the session opens, and the option is left out where the
  roster could not be read. A model that is not in the list is refused.
- **Effort level** offers `default`, `low`, `medium`, `high`, `xhigh` and `max`, and is left out while
  the model the session is on reads no effort level. `default` leaves the level to your settings.

A model or an effort level picked in the editor applies to that session's next turn and every one
after it, and is recorded nowhere: it does not change the model or level the terminal and the desktop
app start with, as `/model session` and `/effort session` do not. A level picked here outranks the
level in your settings files for that session.

## Settings that were not read

Before the reply to your first prompt in a session, the editor shows a message for each key in your
settings that Brave Bot does not read, each key a settings file wrote twice, and a managed
`retrieval` value that pins nothing. Each message names the key and the file and never the value. They
are the same sentences `bravebot doctor` prints, which an editor has no terminal to run.

## What the editor can send

Text you type is a prompt, exactly as in the terminal, and a `/` word in it is text for the model,
not a command, unless you turned on [`acp.slashCommands`](#commands-in-the-editor). A picture you attach arrives as a pasted picture and a file you link arrives as a
dropped file. An embedded selection or other resource is refused, because it could only be carried
by putting its text in your words. MCP servers an editor lists are not started.

## Commands in the editor

Set `acp.slashCommands` to `true` in `~/.bravebot/settings.json`, or in the file `--settings` names,
to let the editor offer two commands. It is off by default. A file inside the project or the managed
file cannot turn it on, and `bravebot doctor` says so where one names it. See
[`acp.slashCommands`](../customize/configuration.md#acpslashcommands).

With it on, the editor lists `/compact` (which takes an optional focus after a space) and `/status`
once a session has opened. A prompt whose first text block starts with exactly one of those words
runs it in Brave Bot, and no model request is made for it. `/status` says the session's title, id,
directory, model, agent, permission mode, sandbox mode, turns and tokens. `/compact` shortens the
conversation and says what it kept. Each answer is a message in the conversation.

The text is trimmed first, as the terminal trims a line, so a leading space or a trailing newline
does not stop a command. Other words stay text for the model: `/statuses`, `/model`, `/add-dir`, `/status please`, and a
command word that is not at the start of the first text block. A command sent while a prompt is
running is refused as a second prompt is. Bypass stays unreachable from the editor.

## Sending a prompt again

An editor that lost the answer to a prompt can send it again without running it twice, if it put
an idempotency key on the prompt: `_meta["bravebot/idempotencyKey"]` in the `session/prompt`
parameters, holding 1 to 64 ASCII letters, digits, `-` or `_`, such as a UUID. The editor uses a new
key for each prompt you send, and the same key only to send that prompt again. Brave Bot says it
reads keys with `agentCapabilities._meta["bravebot/promptIdempotency"]` in its answer to
`initialize`.

Sent again while the turn runs, the prompt waits and both requests get the turn's answer. Sent again
afterwards, it gets the same answer at once, with the same `_meta["bravebot/messageId"]`. Neither
runs a turn, asks a question or repeats the conversation's messages. A prompt you stopped, or one
that failed, stays that way: to ask for the work again, send it with a new key. The same key with a
different prompt is refused.

Keys are kept while the program runs, up to 4096 in a session. After that a new key is refused and
you need a new session. Closing the editor ends the program and forgets them. The top-level
`idempotencyKey` of protocol version 2 is not read, since Brave Bot speaks version 1.

## Forking a session

An editor that shows a fork action can branch a conversation to try another approach. Brave Bot
says it can with `agentCapabilities.sessionCapabilities.fork`, and the editor asks with
`session/fork`. The new session holds the whole conversation of the one it came from, under the same
title, and what you say in either is not seen by the other. The editor is not sent the earlier
messages again.

The fork starts in `ask` mode, whatever mode the first session is in, with your answer to the trust
question for the directory and the commands you told it to remember. It does not take the model or
effort level you picked, an approval of a secret file, or the other workspace roots unless the editor
lists them again. Its spend starts at nothing.

You can fork a session this editor connection has open, once it has finished a prompt and while none
is running, in the same directory. The fork is saved with its first prompt.

## Several workspace roots

Where the editor has more than one workspace root, it sends one as the session's directory and
the rest in `session/new`'s, or `session/fork`'s, `additionalDirectories`. Each of those is opened the same way
`--add-dir` opens one on the command line: reachable for the session, but nothing in it is
vouched for, so a write there is still asked about as any write outside the session's directory
is. An entry that is not an absolute path to a directory that exists refuses the whole session
before it starts. So does any entry while [`permissions.readsStayInWorkspace`](../customize/configuration.md)
is set, since that key keeps the file tools inside the session's directory, and the refusal names
the key.

## Approvals

The first prompt in a directory asks whether to trust it, as the terminal does, and nothing runs
before you answer. After that, each write, command or fetch that the terminal would ask about is a
permission request in the editor with the same details. Only choosing an allow option approves.
Closing the request, an error, or no answer refuses it, and stopping the prompt refuses what is
waiting. A planner's own question is never shown as an approval.

An editor that cancels the prompt request itself, with ACP's `$/cancel_request` and that request's
id, stops the prompt as stopping it does: the turn ends, whatever was waiting is refused, and the
prompt is reported as cancelled. An editor that stops waiting and sends neither leaves the turn
running.

Where the editor says it can show forms (it advertises `elicitation.form` when it starts), a question the
planner asks you with `ask_user` is put as one form: a field for each question, a list to pick
from for a question with choices, a list you may tick several of where the question allows more
than one, and a text field for a question with none. The fields are optional, and one left empty
is a question you skipped. Accepting the form returns your choices and words to the planner as
they are. Declining or closing it, an error from the editor, stopping the prompt and closing the
editor give no answer, which the planner is told as it is where nobody could be asked. A
question you answered in the session is not put again, but one you did not answer is. A plan to
approve and the other questions that are not the planner's own are never put this way. Where the
editor does not show forms, the planner's question is declined.

Where the editor advertises `session.agents`, it is sent the agents the session has started each time
one starts or ends, as an `agents_update` holding the whole list: for each agent its `position` in
the list, its `id`, its `kind`, the task it was given, its state (`working`, `finished` or `failed`)
and the note bravebot wrote when it ended, with the counts `started` and `working`. An `id` can
be used again by a later agent, so `position` tells two entries apart. Neither is an address: an editor
cannot prompt, stop or answer for an agent. The update holds nothing an agent printed, and what an
agent says between its tool calls is not sent as a message. An editor that does not advertise it is
sent no `agents_update`.

The editor offers a standing allow only for a question that has something to record. A yes to the
trust question is kept: the option reads **Trust and remember** and the question names the file it is
written to, so later sessions started in that directory are not asked. Where a yes cannot be kept, the
option reads **Trust for this session** and the question says the answer cannot be kept here. A
refusal is never kept. See [Remembering the answer](../security/trust.md#remembering-the-answer).

Where the editor offers **Allow and remember** beside a command or an MCP tool call, the question
says what it grants. For a command, it trusts that exact command with those exact arguments in this
directory: it runs again without asking, side effects included, now and in later sessions, and what
it prints is trusted so the model reads it. For a tool call, every later call to that tool in this
project is allowed without asking again, with any arguments.

A host that a sandboxed `run` line reaches and that [`sandbox.network`](../security/sandbox.md#sandboxnetwork)
does not list is also asked about in the editor. An allow there is labelled as lasting the session and
writes no rule.

Text the model or a command produced and nobody vouched for is shown behind a bar down the left
side, as it is in the terminal. A question the editor integration has no lines for is refused
without being shown. A picture, an HTML tag with an attribute, and a `<script>` or `<style>` tag even with none, in a message is cut by a space, so the editor shows its
address and does not load it.

## What the editor draws for a finished call

When a write has landed, the editor is sent the file's text from before and after as a diff, under
the path as Brave Bot spells it, so a name that draws as another is visible. This holds whether you
approved the write or the mode `acceptEdits` answered it. The texts are the whole file, not the
condensed hunks the terminal draws, so the editor is sent more than the terminal showed. A write
that failed, was refused or changed
nothing sends no diff, and neither does one over a file that was not valid UTF-8 or one whose text
is over 256 KiB on either side. A file the
write created is a diff with no earlier text.

When a command has finished, the editor is sent what it printed, in the form the terminal shows it: each
line behind a bar with its control characters made visible, and a line saying how many were left out.
That holds for a failed command too. A command that printed nothing sends nothing. Nothing is
sent to the model by this, and no terminal is created in the editor.

## When a request is waiting to be sent again

When the model service refuses or drops a request and Brave Bot waits before sending it again, the
editor is sent a `session_info_update` whose `_meta["bravebot/retry"]` holds `attempt` (the attempt
that follows the wait), `nextRetryAt` (the UTC time of that attempt) and `givesUpAt` (the UTC time
Brave Bot stops trying, or `null` where the number of attempts and not a time decides). The times
are worked out from the program's own timers and clock and carry nothing the service wrote. Another
update follows if the next wait has other figures. When the wait ends, and before the prompt's
answer if the turn ends first, the update is sent again with `null`, and a client clears the
status. Where a sub-agent and the turn wait together, the status shown is that of one that still
waits, and `null` follows only when none does. A turn that never waits sends neither.

## Settings that approve for you

Whether you are asked is partly the editor's setting. If you configure the editor to allow every
permission request, or requests of one kind, it answers for you, including the trust question and
each later one, and Brave Bot cannot tell that from you choosing. The mode `acceptEdits` also
answers writes inside the directory before they reach the editor, so no question is put for them,
and the editor is still sent the diff once the write has landed. Leave both off in a directory you
have not read.
