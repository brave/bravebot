# Signing in to Gemini with a Google account, without the Google Cloud CLI

Route 2 of [#4683](https://github.com/brave/bravebot/issues/4683), built under
[#4706](https://github.com/brave/bravebot/issues/4706). This page records the reasoning. The behaviour,
clause by clause, is in the Google sign-in spec, [google-sign-in.md](../specs/google-sign-in.md).

## What exists

Route 1: `bravebot auth login google` can run `gcloud auth application-default login`, record a
`google-vertex` block that names a project and no key, and a turn sends the token
`gcloud auth application-default print-access-token` gives as a bearer to a Google Vertex host
([BACKEND-65](../specs/backends.md#BACKEND-65), [BACKEND-74](../specs/backends.md#BACKEND-74),
[BACKEND-75](../specs/backends.md#BACKEND-75)). bravebot stores no Google credential on this route.

Route 2: `auth login google` also signs in with OAuth and PKCE on a loopback redirect, with a client the
person gives, and keeps the result in `google-account.json` in the state directory. A turn uses a held
sign-in first and the Google Cloud CLI otherwise.

`auth login google` asks for the client only where it applies, from two facts about the machine and never from
content: where `gcloud` is on `PATH` and no sign-in file is held it runs the Google Cloud CLI route with its own
steps and asks no client question; where `gcloud` is not on `PATH` it asks for the client id first and refuses an
empty answer; where a sign-in file is held it offers the stored client, and nothing typed signs in again under it.
The cost is that a person with `gcloud` installed and no stored sign-in cannot reach route 2 through this command.
Asking everyone would add a step to the route most people have, which
[usability.md](../best-practices/usability.md) (USE-001) counts against a change.

## The OAuth client

The program does not ship an OAuth client. A person creates a Desktop-type OAuth client in their own Google
Cloud project and gives its id at the prompt, and its secret if the client has one. Nothing else supplies a
client: no setting, variable, model or workspace names one. A client registered by Brave, and the client of
another program, were not taken. A Brave client would put a verification and a consent page that names Brave
on the project, and another program's client would present bravebot to Google as that program.

## What the route does

- **OAuth with PKCE on a loopback redirect.** The program opens Google's authorize page, receives the code
  and its `state` on a listener on `127.0.0.1`, checks `state`, exchanges the code with the PKCE verifier
  and receives an access token and a refresh token. A reply with no refresh token, or a grant that lacks the
  requested scope, ends the sign-in. This is the flow [connectors.md](connectors.md#credentials) describes as
  `pkce-loopback`.
- **One scope.** The request asks for the `cloud-platform` scope and no other.
- **The sign-in is one file.** `google-account.json` holds the tokens and the client, as `xai-account.json`
  does for the xAI sign-in ([XAI-5](../specs/xai-sign-in.md#XAI-5)) and `chatgpt-account.json` for the ChatGPT
  sign-in ([CHATGPT-6](../specs/chatgpt-sign-in.md#CHATGPT-6)): private to the account, written beside the
  file and renamed over it, and in no settings layer, `provider` block or environment variable. The access
  token is replaced using the refresh token before it expires, and a refusal as no longer valid ends the
  sign-in.
- **The access token goes only to the Google hosts compiled in.** It is sent to the Vertex host the project
  and location build, over https, and to no other host. A `baseURL` that names another host, or a block with an
  `authorization` header of its own, is sent a key or nothing, as it is for the CLI's token in
  [BACKEND-65](../specs/backends.md#BACKEND-65). The refresh token and the code go to Google's token host
  alone. The destination is a constant of the program and not a value from settings, a model or the
  workspace, which is what [ROUTE-2](../specs/routing.md#ROUTE-2) requires of a routing field.
- **The untrusted-content rule applies.** The token, the code and the account answer are carried and written,
  and no branch of the driver is decided by them ([AGENTS.md](../../agents/AGENTS.md)).

## Open points

- Whether Google's terms allow a program to use an OAuth client that a person created in their own project
  is unconfirmed. This repository does not settle it, and nobody has read the terms for this use.
- The desktop window draws no Google row. Signing in, checking and signing out of this way is done with the
  command line.
- The client secret, where the client has one, is kept in `google-account.json` beside the tokens, since the
  renewal presents it again.

The Known costs bullet in [backends.md](../specs/backends.md#known-costs) records these.
