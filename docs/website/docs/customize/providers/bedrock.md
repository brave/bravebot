---
sidebar_position: 4
title: AWS Bedrock
description: Configure AWS Bedrock models and extra model names, sign in to AWS, handle replies without tool calls and understand the assumed context window.
---

# Reaching a model through AWS Bedrock

Set these variables to reach models through your own AWS account. They are read from your own
settings file, the file `--settings` names and the environment, and from no project or
local file: `bravebot doctor` reports a checkout's file that names one, and the name decides nothing.

| Variable | What it sets |
|---|---|
| `BRAVEBOT_USE_BEDROCK` | turns the backend on; `bravebot auth login bedrock` sets it in your settings file |
| `AWS_REGION` | which region to reach Bedrock in (**required** once it is on) |
| `AWS_PROFILE` | which profile names the credentials to sign with (optional) |
| `AWS_BEARER_TOKEN_BEDROCK` | a Bedrock API key to send in place of a signature (optional) |
| `ANTHROPIC_DEFAULT_OPUS_MODEL` | the model the Opus tier names |
| `ANTHROPIC_DEFAULT_SONNET_MODEL` | the model the Sonnet tier names |
| `ANTHROPIC_DEFAULT_HAIKU_MODEL` | the model the Haiku tier names |

Three services can answer a request: the aichat endpoint Brave runs, AWS Bedrock through your own
AWS account, and an [OpenAI-compatible gateway](openai-compatible.md) you
configured. Every build can reach Brave; the other two are what you configure.

`AWS_REGION` is spelled as AWS spells a region: lowercase letters, digits and `-`, such as
`us-west-2`. A value with any other character is read as no region, and Bedrock is not configured.
`bravebot doctor` names such a region as written, and says where it was written: the environment,
the `env` block of a settings file (with the file's path), the machine-level file, or the
`amazon-bedrock` entry under `provider`. A region from `AWS_REGION` is named only while
`BRAVEBOT_USE_BEDROCK` is on; the `amazon-bedrock` entry is named whenever it is in force.

Each tier takes either a model id or an inference-profile ARN. With `AWS_PROFILE` unset the AWS CLI
resolves credentials as it would for any other command, which is what a machine on instance
credentials already relies on.

### Using a Bedrock API key instead of the AWS CLI

Where `AWS_BEARER_TOKEN_BEDROCK` is set in the environment, in the `env` block of your own settings file or
in the `env` block of the file `--settings` names,
a request carries it as `Authorization: Bearer <key>` in place of a signature. No `aws` is run and no
sign-in is asked for, so a machine with no AWS CLI can reach Bedrock. The key does not turn Bedrock
on: `BRAVEBOT_USE_BEDROCK` and `AWS_REGION` are still needed. It is read from your own files and the
environment and from no project or local file, an administrator's machine-level file cannot pin it,
and it is withheld from every program bravebot starts. `bravebot doctor` and `bravebot auth status`
say that a key is set and never what it is. The key stays live at AWS until you delete it or make it
inactive in the AWS console for the IAM user it belongs to; unsetting the variable ends only this
machine's use of it. `bravebot import` offers to write a key Claude Code or opencode held, on a
question of its own.

The issue that asked for this reports that AWS documents a Bedrock API key as an `Authorization: Bearer`
header usable for Bedrock and Bedrock Runtime actions such as Converse and InvokeModel, and not for
InvokeModelWithBidirectionalStream or for Bedrock Agents. bravebot uses Converse, so the limit would not
affect it. bravebot has not checked this against AWS's documentation.

**Any model your account can reach, whoever makes it.** A request is built in the body Bedrock
states for every provider it hosts rather than in one provider's own, so a tier can name a Claude,
an OpenAI, a Nova or a Llama model, or an inference profile standing for one, and nothing here has
to work out which provider is behind it. Nothing local checks the name you set, and Bedrock refuses
one your account cannot reach.

**The tier words stay `opus`, `sonnet` and `haiku`.** They name a slot in your configuration rather
than a model family, so a tier is whichever model you pointed it at.

**A tier you do not name is left out rather than guessed at.** An ARN cannot be derived from a model
name. Set one tier and one tier is offered.

**Configuring Bedrock takes nothing away from Brave.** Both rosters are offered together in `/model`,
so this adds models rather than replacing them. It also does not move the default: what answers when
nobody has chosen stays what it was.

**The model names the service.** A request goes to whichever service offers the model it names, and
nothing else participates: not which configuration is present, not which service answered last.
Bedrock refuses a model it does not recognise rather than substituting one, and the aichat endpoint has
never heard of an inference-profile ARN.

Your tiers sit under a heading reading `Bedrock, your my-profile AWS profile`, or
`Bedrock, your AWS account` with no profile set. The profile is named because it is what decides which
credentials sign the request, and because Brave serves part of its own roster through Bedrock too.
Every configured tier is marked free: premium means Brave's premium service, and reaching a model through
your own account does not involve it.

A request names one model and gets it or an error.

If one service cannot say what it offers, the models known from your configuration alone are still
offered; a choice is refused only when nothing is left to choose. That is the position somebody
offline is most likely to be in.

### Naming more than three models

The tier variables name three models. A `provider` block keyed `amazon-bedrock` names as many as
your file lists, each under the id a request sends:

```json
{
  "provider": {
    "amazon-bedrock": {
      "options": { "region": "us-west-2", "profile": "my-profile" },
      "models": {
        "openai.gpt-5.6-sol": {},
        "arn:aws:bedrock:us-west-2:…:application-inference-profile/abc": {
          "name": "Sol on Bedrock",
          "limit": { "context": 1050000, "output": 128000 }
        }
      }
    }
  }
}
```

`options.region` is **required**, for the reason `AWS_REGION` is: a guessed region is a request that
fails somewhere far from the mistake. An entry without one, or with one spelled other than the way
`AWS_REGION` is, configures no service at all, and `bravebot doctor` names a refused one.
`options.profile` picks which credentials sign, exactly as `AWS_PROFILE` does, and is optional on the
same terms.
`options.endpoint`, or `options.baseURL` where there is no `endpoint`, names the host requests go to
in place of `bedrock-runtime.<region>.amazonaws.com`, for an interface VPC endpoint or an in-house
proxy:

```json
"options": {
  "region": "us-west-2",
  "endpoint": "https://vpce-0abc.bedrock-runtime.us-west-2.vpce.amazonaws.com"
}
```

A port of `443` is dropped from the host that is used, and a port that is `0`, empty or above 65535 is
refused. The value is an `https` host with an optional port and nothing after it. A value that is not `https`,
writes a user name or password, writes a path, a query or a fragment, or has a host or port that cannot
be read, configures no service at all, and `bravebot doctor` names the rule it breaks without printing
the value. The region is still required, since it names the scope the request is signed for. The host
is read only from your own settings file, the file `--settings` names and the machine-level file, and
from no project or local file and from no environment variable, since it decides where your signed
requests and Bedrock API key are sent.
`bravebot doctor` names the host in its `ends` line. The tier variables above have no equivalent. bravebot
has not checked that AWS accepts a signature scoped to the region on a host that is not a regional one:
a VPC endpoint with private DNS reaches the regional name, and a proxy has to forward the request
unchanged or sign it again.
`options.serviceTier` asks for a processing tier, `default`, `flex` or `priority`, and every request to
the entry then carries it. `reserved` is not accepted, since it needs a reservation the entry has no way
to state. A value that is none of the three leaves the entry in use with no tier, and `bravebot doctor`
names the text written. Like the host, it is read only from your own settings file, the file
`--settings` names and the machine-level file, since it decides what you are billed. If the service
refuses the tier, the request is sent again without it, before any other field is given up, and the tier
is left out for the rest of that bravebot process, which `/status` says on its `Service tier` row. That
row is drawn only for an entry that states a tier. The tier variables above have no equivalent.
`options.maxRetries`, `options.retryWindowMs` and `options.idleTimeoutMs` state how many times a
request is sent again, for how long after its first failure a failed connection is sent again, and
how long a reply may go quiet, as they do for a
[gateway](openai-compatible.md#retries-and-a-reply-gone-quiet). Models the tier variables alone name
have no block to state them in, so `BRAVEBOT_BEDROCK_MAX_RETRIES` and `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS`
state the count and the gap for them, in your own `env` block or the environment and never in a
project or local file. They are held to the bounds the entry is: a count of at most 7, where `0` sends
each request once, and a gap of at most 600000 milliseconds, where `0` and a value that is not a whole
number state nothing. There is no variable for the window, so where neither is stated they keep the
defaults: two retries, five minutes for a failed
connection and two minutes of quiet, or five retries after a throttle that carried no wait. A
throttled request waits
as long as the service asked for with a `Retry-After`, never less than the usual pause, and a wait
longer than two minutes ends the request at once instead of being sat through. A throttled request
that carried no wait is sent again up to five times where you state no count, after waits of 8, 16,
32, 64 and 120 seconds. A `maxRetries` or `BRAVEBOT_BEDROCK_MAX_RETRIES` you state replaces that count
as it replaces the other one.

**Credentials for this entry.** Bedrock takes a signature over the request, or a Bedrock API key sent as a
bearer token, so this entry reads neither `env` nor `options.apiKey`. Which AWS credentials sign
comes from the profile, resolved at the moment a request needs it. Where `AWS_BEARER_TOKEN_BEDROCK` is
set ([above](#using-a-bedrock-api-key-instead-of-the-aws-cli)), an entry sends that key in place of a
signature, as the tier variables' account does, and the entry has no key of its own to name.

**This adds to the tier variables rather than replacing them.** A name either of them offers reaches
your account, and everything else on the page above holds unchanged: the models are offered in
`/model` alongside Brave's roster, the default does not move, and each is marked free.

A model named this way has no tier, so its picker row carries the `name` you gave it and falls back
to the id where you gave none. Write one: an inference-profile ARN is not a name anybody reads. A
model named here is also chosen by that id exactly as written, without the gateway's
[`id/name` prefix](openai-compatible.md#naming-one) in front of it.

`limit.context` states that model's window, which is worth setting here because the figure otherwise
assumed is [deliberately low](#the-assumed-context-window). Following opencode, it needs `output`
beside it or it is not read, and `output` is itself
[how far a reply may run](../configuration.md#how-long-a-reply-may-run).

### Signing in

Where AWS has no usable session, the sign-in happens **before the turn starts**, and only for the
service the next request will actually go to. A turn served entirely by Brave never stops to
authenticate against AWS. The URL and code the AWS CLI prints appear line by line where you are
already reading, because collected up and printed at the end they would arrive once the code had
stopped working.

A session can expire in the middle of a turn. Where the credentials for the turn's next request are
refused before anything is sent, the terminal interface and `bravebot --plain` hold the turn and ask
whether to run `aws sso login` again, naming the command. A yes runs it, shows the URL and code as
they are written, and sends the same request again. A no, or a sign-in that fails, ends the turn
saying how to sign in. In the terminal interface, Ctrl-C ends a sign-in that is waiting. No
permission mode answers this question, and it opens no browser before you answer. The sign-in before a
turn starts, described above, still runs without asking.

A turn is not held by the desktop app, a one-shot run or an ACP editor, or for a delegate's request.
There `aws sso login` runs without showing what it prints, and a turn it cannot mend ends with the
refusal. A request that was signed and then refused by the service ends the turn in every client. Sign
in again (the desktop app has a Sign in button under Accounts), then send the message again.

Credentials are resolved by running the AWS CLI, which is the tool you already sign in with. It holds
short-lived keys that expire during a session. `aws sso logout` clears them, and it takes no option to
narrow itself: it removes every cached token, so other tools sharing that cache need a fresh
`aws sso login` afterwards. The CLI is looked up only in directories a program the agent runs cannot
write ([why](../../security/security.md)), so an `aws` found only under the session's directory reads
as not installed.

### Replies that send no tools

`/recap`, `/btw`, `/handoff` and the summary a [compaction](../../using/context.md) writes send the
model no tools. Bedrock refuses a request whose earlier messages call a tool when none is declared, so
these used to fail with a 400 once the conversation had used a tool. The calls and results already in the
conversation are sent as text instead, as `[call <id>: <name> <arguments>]` and
`[result of call <id>]`.

### The assumed context window

Every configured tier is assumed to have a 131,072-token window. Nothing at AWS reports a context
window, and an inference-profile ARN does not say which model it resolves to, so one deliberately low
figure stands in for all of them. Being wrong upward would stop the shortening of a conversation
altogether: every round asks, no round qualifies, and the session runs to exhaustion. Set
`BRAVEBOT_CONTEXT_BUDGET` if you know your model's real window and want to use it, or state it per
model with [`limit.context`](#naming-more-than-three-models).
