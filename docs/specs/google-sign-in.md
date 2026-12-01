---
id: GOOGLE
title: Signing in to Google with an OAuth client of the person's own
status: proposed
governs:
  - crates/cli/src/auth.rs
  - crates/cli/src/doctor.rs
  - crates/config/src/lib.rs
  - crates/agent/src/google.rs
  - crates/agent/src/accounts.rs
  - crates/agent/src/backend.rs
  - crates/skus/src/google/mod.rs
  - crates/skus/src/google/account.rs
  - crates/skus/src/google/authorize.rs
  - crates/skus/src/google/exchange.rs
  - crates/skus/src/google/renew.rs
documented-by:
  - docs/website/docs/customize/providers/google-vertex.md
  - docs/website/docs/customize/signing-in.md
  - docs/website/docs/reference/cli.md
---

## Scope

A person who reaches Gemini on Vertex AI with a project and no key can sign in without the Google Cloud CLI.
The person registers a Desktop OAuth client in their own Google Cloud project and gives bravebot its client
id, and its client secret where the client has one. The program opens Google's authorization page in a
browser, receives one callback on `127.0.0.1`, exchanges the code for tokens with PKCE, and stores them. This
is the OAuth 2.0 authorization code grant with a loopback redirect.

The program ships no client id and no client secret. The examples in this spec use
`test-client.apps.googleusercontent.com`, which names no real client. Whether Google's terms allow a program to
use a client its user registered is unconfirmed ([Known costs](#known-costs)), and no clause says that they do.

This spec covers the sign-in, the file it is kept in, the renewal of the access token, the request a turn
makes with it, the commands, and what the other places that list credentials say about it. Signing in through
the Google Cloud CLI is [backends.md](backends.md#BACKEND-65), and it is still the route where no sign-in of
bravebot's own is held ([GOOGLE-10](#GOOGLE-10)). The code that listens for the callback and writes the file is
shared with [chatgpt-sign-in.md](chatgpt-sign-in.md) and [xai-sign-in.md](xai-sign-in.md).

The rule that untrusted content never reaches the driver or the planner is [AGENTS.md](../../agents/AGENTS.md),
and [GOOGLE-9](#GOOGLE-9) checks this flow against it. Where each part lives is [layering.md](layering.md).

## Clauses

<a id="GOOGLE-1"></a>
### GOOGLE-1: the sign-in is one authorization code grant with PKCE, received on the loopback address

`bravebot auth login google` binds `127.0.0.1` only, on a port the operating system chooses, and builds the
redirect address `http://127.0.0.1:<port>/auth/callback`. It opens the authorization page with these nine
parameters and no others: `response_type=code`, `client_id`, `redirect_uri`,
`scope=https://www.googleapis.com/auth/cloud-platform`, `code_challenge`, `code_challenge_method=S256`,
`state`, `access_type=offline` and `prompt=consent`. The challenge is the hash of a verifier that is not in the
address. Each sign-in generates its own verifier and `state`, and every value is percent-encoded.

Only the first request that is a `GET` of `/auth/callback` carrying this sign-in's `state` is the callback.
Every other request is answered and ignored, and the wait goes on. The wait ends at five minutes, or when the
caller's stop is set. A callback with no code ends the sign-in. The listener closes after the first callback.

**Why.** A listener on all interfaces takes a callback from the network. A callback with another `state` was
not started by this sign-in. A verifier that is not in the address cannot be taken from a browser's history.
A sign-in with no limit holds a port open for as long as the terminal does.

`verified-by: bravebot_skus::google::authorize::the_request_carries_the_listed_parameters_under_the_persons_client`
`verified-by: bravebot_skus::google::authorize::the_challenge_is_the_hash_of_the_verifier_and_the_verifier_is_not_in_the_url`
`verified-by: bravebot_skus::google::authorize::each_sign_in_generates_its_own_verifier_and_state`
`verified-by: bravebot_skus::google::authorize::the_values_are_percent_encoded_in_the_url`
`verified-by: bravebot_skus::google::tests::a_callback_with_another_state_is_not_the_callback`
`verified-by: bravebot_skus::google::tests::a_browser_that_never_returns_times_out`
`verified-by: bravebot_skus::google::tests::a_callback_without_a_code_ends_the_sign_in`
`verified-by: bravebot_skus::google::tests::a_stop_ends_the_sign_in_with_nothing_stored`
`verified-by: bravebot_skus::chatgpt::listener::the_listener_is_bound_to_the_loopback_address_only`
`verified-by: bravebot_skus::chatgpt::listener::a_request_that_is_not_the_callback_is_answered_and_ignored_and_the_wait_goes_on`
`verified-by: bravebot_skus::chatgpt::listener::only_the_first_callback_is_served`

<a id="GOOGLE-2"></a>
### GOOGLE-2: a grant with no refresh token or without the scope is not stored

The sign-in stores a grant only where the reply holds a refresh token and lists
`https://www.googleapis.com/auth/cloud-platform` as a whole word of its `scope`. A reply with no refresh token
ends the sign-in as one that could not be renewed, and a reply without the scope ends it as one a request
would be turned away on. Nothing is stored in either case. The lifetime the reply states is held between five
minutes and a day, and a reply that states none is taken as an hour. A clock that reads before 1970, read
before anything is opened and again where the reply arrives, ends the sign-in with nothing stored.

**Why.** A sign-in stored without a refresh token ends with its access token, and a token without the scope
is sent on every turn and refused on every turn. A lifetime of one second has the token replaced and the
refresh token presented on every request, and a lifetime of the largest number has the token never replaced
by the clock.

`verified-by: bravebot_skus::google::exchange::a_reply_gives_the_tokens_the_lifetime_and_whether_the_scope_was_granted`
`verified-by: bravebot_skus::google::exchange::the_scope_is_granted_only_where_the_reply_lists_it_as_a_word`
`verified-by: bravebot_skus::google::exchange::a_reply_may_hold_no_refresh_token_and_one_that_is_present_must_be_usable`
`verified-by: bravebot_skus::google::exchange::a_lifetime_is_held_between_five_minutes_and_a_day_and_must_be_a_count`
`verified-by: bravebot_skus::google::exchange::a_reply_that_is_not_the_recorded_shape_is_incomplete`
`verified-by: bravebot_skus::google::tests::a_grant_that_cannot_be_used_is_not_stored_and_names_its_step`
`verified-by: bravebot_skus::google::tests::a_clock_that_reads_no_time_ends_the_sign_in_with_nothing_stored`

<a id="GOOGLE-3"></a>
### GOOGLE-3: the endpoints are constants of the program and no request follows a redirect

Two destinations are used, each a constant of `bravebot-skus`: the authorization page
`https://accounts.google.com/o/oauth2/v2/auth` and the token endpoint `https://oauth2.googleapis.com/token`.
The scope is a constant too. A page, a reply, a model, a settings file at any layer, an environment variable
and a redirect name none of them. A destination is routing, and routing is never derived from content
([ROUTE-2](routing.md#ROUTE-2)). The code and the refresh token are sent to the token endpoint and to no
other. A redirect in answer to the exchange or to a refresh is a failure, and nothing is sent to the address
it names.

**Why.** A redirect re-sends the request, and with it the code or the refresh token, to a host nobody compiled
in.

`verified-by: bravebot_skus::google::tests::the_compiled_in_destinations_scope_and_bounds_are_the_stated_ones`
`verified-by: bravebot_skus::google::tests::a_redirect_in_answer_to_the_exchange_is_not_followed`
`verified-by: bravebot_skus::google::renew::a_redirect_in_answer_to_a_refresh_is_not_followed_and_the_sign_in_is_left_alone`

<a id="GOOGLE-4"></a>
### GOOGLE-4: the client is typed by the person and kept beside the token

The client id, and the client secret where there is one, are typed at the prompt of `auth login google`. The
secret is read with nothing drawn as it is typed, and an empty answer means the client has none. The sign-in
stores the client in `google-account.json` with the tokens, and a refresh presents the client the sign-in was
made under. A client with no secret sends none and stores none. No setting at any layer, no environment
variable, no `provider` block, no model and no workspace file holds or names a client id or secret. A client
value is one printable word of bounded length, and a value that is not is refused before anything starts.
Nothing secret is in a refusal or in the debug form of a value.

**Why.** A checkout's file or a model naming the client would choose whose project a person's sign-in is made
under. The refresh token is only usable with the client that issued it, so the client has to be kept where the
token is.

`verified-by: bravebot_skus::google::tests::a_sign_in_exchanges_the_code_under_the_persons_client_and_stores_the_account`
`verified-by: bravebot_skus::google::tests::a_client_with_no_secret_sends_none_and_stores_none`
`verified-by: bravebot_skus::google::tests::the_renewer_presents_the_client_the_sign_in_stored`
`verified-by: bravebot_skus::google::account::a_client_value_is_one_printable_word_of_bounded_length`
`verified-by: bravebot_skus::google::account::nothing_secret_is_printed_by_a_refusal_or_the_debug_form`
`verified-by: bravebot_cli::google_sign_in::a_sign_in_with_a_client_of_the_persons_own_is_stored_with_the_client`

<a id="GOOGLE-5"></a>
### GOOGLE-5: the file is the owner's alone, written whole, and written under a lock

The sign-in is `google-account.json` in the state directory. It holds a version, `access_token`,
`refresh_token`, `expires_at`, `client_id` and, where the client has one, `client_secret`. Its mode is `0600`,
and so is its replacement. A write goes to a temporary file that replaces the old one, so a write that stops
part way leaves the last good file and no temporary. A read-modify-write of the file holds the lock
`google-account.lock`, so two processes that renew at once do not each replace the other's refresh token. No
file is no sign-in. A file that cannot be used is an error that names its defect, and is not taken for an
absent sign-in. A second sign-in replaces the first. The file and the claim it is written under belong to
this sign-in and to no other.

**Why.** A file readable by others is a credential for them. A half-written file loses the refresh token, and
the person has to sign in again.

`verified-by: bravebot_skus::google::account::a_stored_sign_in_is_read_back_field_for_field`
`verified-by: bravebot_skus::google::account::the_file_holds_the_named_fields_and_a_client_with_no_secret_has_no_secret_field`
`verified-by: bravebot_skus::google::account::no_file_is_no_sign_in`
`verified-by: bravebot_skus::google::account::a_file_that_cannot_be_used_is_an_error_naming_its_defect_and_not_an_absent_sign_in`
`verified-by: bravebot_skus::google::account::the_file_is_readable_by_its_owner_alone_and_so_is_its_replacement`
`verified-by: bravebot_skus::google::account::a_write_that_stops_part_way_leaves_the_last_good_file_and_no_temporary`
`verified-by: bravebot_skus::google::account::a_second_sign_in_replaces_the_first_and_forgetting_removes_it`
`verified-by: bravebot_skus::google::account::the_file_and_the_claim_are_this_sign_ins_own`
`verified-by: bravebot_agent::home::a_directory_named_in_the_environment_is_the_state_directory_in_every_crate`

<a id="GOOGLE-6"></a>
### GOOGLE-6: the access token is replaced before it expires, and only an ended grant ends the sign-in

A token with more than a minute left is used and nothing is asked. Otherwise the stored refresh token is
presented to the token endpoint under the stored client, and the reply is written to the file. A reply that
holds no refresh token keeps the one presented. A refusal with status 400 or 401 and the code `invalid_grant`
means the grant is ended: the file is removed and the turn is told the sign-in has ended. Every other refusal,
a rate limit, an unavailable service, an incomplete reply and a transport failure leave the file as it is, and
the next request asks again. No file is not signed in.

**Why.** Removing the file on any failure would end a person's sign-in on a network error. Keeping it after
`invalid_grant` would ask again on every request with a token Google will not accept.

`verified-by: bravebot_skus::google::renew::a_token_with_more_than_a_minute_left_is_used_and_nothing_is_asked`
`verified-by: bravebot_skus::google::renew::a_refresh_presents_the_stored_refresh_token_under_the_stored_client_and_writes_the_reply`
`verified-by: bravebot_skus::google::renew::a_reply_with_no_refresh_token_keeps_the_one_presented`
`verified-by: bravebot_skus::google::renew::a_refresh_refused_as_ended_removes_the_sign_in_and_any_other_leaves_it`
`verified-by: bravebot_skus::google::renew::no_stored_sign_in_is_not_signed_in`
`verified-by: bravebot_agent::google::each_failure_is_one_closed_value_and_the_remedy_names_the_command`

<a id="GOOGLE-7"></a>
### GOOGLE-7: a test points the flow at a server of its own only in a build that does not ship

In a build with the `test-hosts` feature of `bravebot-skus`, with debug assertions on, the variable
`BRAVEBOT_TEST_GOOGLE_STAND_IN` names one server that stands in for both destinations of
[GOOGLE-3](#GOOGLE-3). A build without the feature holds no code that reads the variable, and a release build
with it does not compile. The two hosts are two constants, and the variable is read in one gated place. The
tests that hold the seam out of every build that ships hold this variable too, as
[xai-sign-in.md](xai-sign-in.md#XAI-1) states for its own.

**Why.** A variable that names where a refresh token goes would send a person's sign-in to whoever can set
it.

`verified-by: bravebot_cli::test_hosts_seam::the_google_hosts_are_two_constants_and_the_variable_that_names_a_stand_in_is_read_in_one_gated_place`
`verified-by: bravebot_cli::test_hosts_seam::a_test_seam_is_enabled_by_dev_dependencies_alone`
`verified-by: bravebot_cli::test_hosts_seam::no_build_or_release_command_passes_a_seam_or_all_features_but_the_lint_runs_by_name`

<a id="GOOGLE-8"></a>
### GOOGLE-8: the bearer goes only to the https Vertex host the project and location build

A turn sends the held access token as a bearer to the host that the entry's `project` and `location` build, and
only where that is an `https` Google Vertex host. A `baseURL` that names another host, and an entry that
carries an authorization header of its own, receive no held token. The access token is never put in the key
header of an express request.

**Why.** The entry is a settings file a checkout may have written. A token that follows a `baseURL` would go
to whoever wrote it.

`verified-by: bravebot_agent::backend::the_held_google_token_goes_to_the_vertex_host_the_project_and_location_build`
`verified-by: bravebot_agent::backend::the_held_google_token_never_goes_to_another_host_or_past_a_header_of_the_entrys_own`
`verified-by: bravebot_agent::backend::only_a_vertex_project_at_a_google_host_with_no_other_credential_is_given_the_cli_token`
`verified-by: bravebot_cli::google_bearer::a_turn_takes_its_google_token_from_the_stored_sign_in_and_otherwise_from_the_cli`

<a id="GOOGLE-9"></a>
### GOOGLE-9: nothing the flow reads from outside reaches the driver or the planner

The command's sign-in runs before any session, so no planner exists whose context it could enter. The renewal
runs inside a turn, in the same crate, and its outcome reaches the agent. Both read bytes this program did not
write: a callback from a browser and replies from Google's token endpoint. The crate compares and parses them
and hands none of them to a turn, a trace or a message to the planner. This is the argument
[CHATGPT-5](chatgpt-sign-in.md#CHATGPT-5) makes for its flow, checked against
[reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md):

- **A branch on untrusted bytes.** The comparisons are the `state` against the value generated here, a reply's
  status, the `invalid_grant` code of a refusal, whether the reply lists the scope and holds a refresh token.
  They decide this program's own sign-in. What crosses into the driver is a token, a number of seconds and a
  value of the closed set `SignInError`, `Class` or `GoogleFailure`, each chosen from the step that failed and
  the class of a status. No string taken from a reply is part of any of them. The access token, the code and
  the client's answers are carried to the request or the file and compared by nothing.
- **The same branch moved into the kernel.** None is moved. The code is in a crate that depends on neither
  `bravebot-core` nor `bravebot-agent`.
- **A `declassify` outside the gates.** The flow has none, since it holds no labelled value.
- **A `Labelled` built by hand.** The flow builds none.

Only the command starts the sign-in, and no other crate names it, which a scan of the source holds.

**Why.** A reply that decided which sentence a person reads, or which file is removed, by its own text would
let a server choose what the program does.

`verified-by: bravebot_cli::layering::the_google_sign_in_is_started_by_the_command_and_nothing_else`
`verified-by: bravebot_cli::layering::the_scan_for_the_google_sign_in_finds_each_way_to_name_it_and_not_a_read_of_the_file`
`verified-by: bravebot_agent::google::the_file_decides_the_route_and_not_the_token`
`verified-by: bravebot_skus::google::account::nothing_secret_is_printed_by_a_refusal_or_the_debug_form`

<a id="GOOGLE-10"></a>
### GOOGLE-10: a held usable sign-in is used first, and otherwise the Google Cloud CLI is asked as before

Where `google-account.json` is held, a turn takes its token from it and the Google Cloud CLI is not asked. The
file decides the route, and the token does not: a file that cannot be read is the sign-in's failure and no
other source is asked. Where no file is held, the token comes from the Google Cloud CLI as
[BACKEND-65](backends.md#BACKEND-65) states.

**Why.** Falling back to the CLI from a broken file would send a request as an account the person did not
choose, and say nothing of the file.

`verified-by: bravebot_agent::google::a_stored_sign_in_is_used_and_the_cli_is_not_asked`
`verified-by: bravebot_agent::google::with_no_stored_sign_in_the_cli_is_asked_as_before`
`verified-by: bravebot_agent::google::an_unreadable_file_is_the_sign_ins_failure_and_no_source_is_asked`
`verified-by: bravebot_agent::google::the_file_decides_the_route_and_not_the_token`
`verified-by: bravebot_cli::google_bearer::a_turn_takes_its_google_token_from_the_stored_sign_in_and_otherwise_from_the_cli`

<a id="GOOGLE-11"></a>
### GOOGLE-11: `auth login google` refuses in a fixed order, then asks for the client only where it applies

The command refuses, before it asks anything and with nothing started or recorded, in this order: an incognito
session ([INCOG-7](incognito.md#INCOG-7)), a machine-level layer that names other gateways, no terminal, and no
state directory. Whether the Google Cloud CLI is installed is not one of these refusals. It then decides
whether to ask for the OAuth client from two facts about the machine, whether a usable `gcloud` is on `PATH` and
whether `google-account.json` is held, and never from anything a reply, a page or a model said:

- Where `gcloud` is on `PATH` and no file is held, no client question is asked and the CLI sign-in of
  [BACKEND-74](backends.md#BACKEND-74) runs with its own steps.
- Where no usable `gcloud` is on `PATH` and no file is held, the client id is asked for first, and an empty answer
  is refused in words that name a client of the person's own and the CLI, with nothing started.
- Where a file is held, the command says which client it was made under (the id, and that the secret kept with it
  stays) and offers it. An empty answer signs in again under the stored client and asks for no secret. Another id
  replaces the stored client and is followed by the question for the secret. A file that cannot be read has no
  client to offer, so the id is asked for as where no file is held, and an empty answer is refused.

A given id is followed by the question for the secret, and by the project, before the browser opens. A client the
program does not take is refused with nothing started.

**Why.** Each refusal that needs no answer comes before a question, so a person is not asked for a client
that a refusal would then throw away. A person who can use the CLI route has the steps it had before, and is
not asked a question that does not apply to them (USE-001).

**Cost.** A person with `gcloud` on `PATH` and no held file cannot reach the own-client sign-in through
`auth login google`. They reach it where `gcloud` is not on `PATH` for the command, or after a sign-in file is held.

`verified-by: bravebot_cli::auth::the_google_sign_in_refuses_before_asking_or_starting_anything`
`verified-by: bravebot_cli::google_sign_in::no_client_and_no_cli_is_refused_with_nothing_started`
`verified-by: bravebot_cli::google_sign_in::a_held_sign_in_offers_its_client_and_nothing_typed_signs_in_under_it`
`verified-by: bravebot_cli::google_sign_in::a_held_sign_in_is_replaced_by_another_client_typed_at_the_offer`
`verified-by: bravebot_cli::google_sign_in::with_gcloud_and_no_sign_in_held_no_client_is_asked_for`
`verified-by: bravebot_cli::google_sign_in::a_sign_in_with_a_client_of_the_persons_own_is_stored_with_the_client`
`verified-by: bravebot_cli::running::auth_login_google_is_refused_without_a_terminal_and_while_incognito_before_the_cli_starts`

<a id="GOOGLE-12"></a>
### GOOGLE-12: `auth status google` is successful only where a usable sign-in is held

Where a sign-in file is held, `auth status google` lists the sign-in of bravebot's own and omits the Google
Cloud CLI row, and its exit status is 0 only if that sign-in is usable. Where none is held, the status is the
CLI's, as [CLI-23](cli.md#CLI-23) states. A held sign-in marks the Google line of the list of ways as held
without asking the CLI, and the CLI is asked only where no file is held. A file that cannot be read marks the
line as unreadable and does not fall back to the CLI. Where the file cannot be read, `auth status google` says
why it cannot, in the words the ChatGPT and xAI rows use, and not by naming the command that was run.

**Why.** A status that also asked the CLI could report success for an account a turn will not use.

`verified-by: bravebot_cli::google_sign_in::status_reports_the_held_sign_in_and_logout_removes_it`
`verified-by: bravebot_agent::accounts::a_held_google_sign_in_is_listed_without_the_cli_row`
`verified-by: bravebot_cli::google_sign_in::the_way_list_marks_a_held_sign_in_without_asking_gcloud`
`verified-by: bravebot_cli::google_sign_in::status_says_why_an_unreadable_sign_in_file_cannot_be_read`
`verified-by: bravebot_agent::accounts::the_google_cloud_sign_in_stands_as_the_cli_answers_and_only_where_a_turn_asks_it`

<a id="GOOGLE-13"></a>
### GOOGLE-13: `auth logout google` removes the file and ends nothing at Google

`auth logout google` removes `google-account.json` first, then does what [BACKEND-75](backends.md#BACKEND-75)
states for the recorded block and the Google Cloud CLI. It says that it ends nothing at Google, since the
refresh token keeps working for whoever holds a copy until the person removes the program's access on their
Google account's permissions page. A second logout is not an error and does not say it again.

**Why.** Saying the sign-in is ended where only a local copy is removed leaves a person believing that a
copied refresh token is dead.

`verified-by: bravebot_cli::google_sign_in::status_reports_the_held_sign_in_and_logout_removes_it`
`verified-by: bravebot_skus::google::account::a_second_sign_in_replaces_the_first_and_forgetting_removes_it`

<a id="GOOGLE-14"></a>
### GOOGLE-14: the credential record holds the sign-in as `Held::GoogleAccount`

`bravebot doctor` and the record in `bravebot-config` list the sign-in as `Held::GoogleAccount`, on the tier
Held, with the walk the ChatGPT and xAI sign-ins have: nothing decides each use, no bound is fixed before
issue, and the refresh token renews without authority. Its account of what would end it and what outlives
revoking say that `auth logout google` removes the file from this machine and ends nothing at Google, as
[CRED-25](credential-protection.md#CRED-25) requires. The record names the Google account's permissions page.

**Why.** A report that listed the sign-in with no account of what ends it would hide that a copy outlives the
file.

`verified-by: bravebot_config::lib::a_google_sign_in_is_held_renewed_unaided_and_listed_with_the_other_accounts`
`verified-by: bravebot_cli::doctor::every_held_credential_has_its_own_account_of_what_would_end_it`
`verified-by: bravebot_cli::doctor::what_survives_revoking_is_reported_for_exactly_the_credentials_that_have_one`
`verified-by: bravebot_cli::doctor::every_drop_has_its_own_account_of_the_condition_it_failed`
`verified-by: bravebot_cli::running::a_sign_in_that_cannot_be_forgotten_draws_its_path_as_pictures`

<a id="GOOGLE-15"></a>
### GOOGLE-15: a confined stage is refused the sign-in file and its lock

`google-account.json` and `google-account.lock` are credential files. A confined stage reads neither, no entry
in a settings file adds reach to either, and the base a stage runs on reads the session records and no other
file in the state directory ([SANDBOX-30](sandboxing.md#SANDBOX-30)).

**Why.** A stage runs programs a model chose. A readable refresh token is a credential for the person's Google
account.

`verified-by: bravebot_agent::confine::tests::a_stage_reads_the_machine_and_is_refused_the_credential_locations`
`verified-by: bravebot_sandbox::base::the_run_base_reads_the_session_records_and_no_other_file_in_the_state_directory`
`verified-by: bravebot_sandbox::rules::an_entry_that_adds_reach_inside_the_state_directory_is_refused`
`verified-by: bravebot_sandbox::rules::only_a_read_of_the_session_records_is_granted_in_the_state_directory`

<a id="GOOGLE-16"></a>
### GOOGLE-16: the desktop window shows no Google row and cannot sign out of it

The desktop window draws no row for Google, whether the sign-in is held, and offers no way to sign in to it or
out of it. The sign-in is made and ended at a terminal.

**Why.** Typing a client secret needs the terminal's hidden prompt, which the window has no equivalent of.

`verified-by: bravebot_ui_bridge::accounts::a_stored_google_account_draws_no_row_and_the_window_cannot_sign_out_of_it`

## Known costs

- Whether Google's terms allow a program to use an OAuth client a person registered is unconfirmed. This spec
  claims nothing about it. A person who signs in this way uses their own client under their own project, and
  decides for themselves.
- The desktop window has no Google row ([GOOGLE-16](#GOOGLE-16)). Signing in and out of Google needs a terminal.
- The client secret, where the client has one, is kept in `google-account.json` beside the refresh token
  ([GOOGLE-4](#GOOGLE-4)). The file is readable by its owner alone, and whoever can read it has both.
- A person with `gcloud` on `PATH` and no held file is not asked for a client by `auth login google`, so
  they cannot reach the own-client sign-in through it ([GOOGLE-11](#GOOGLE-11)). The question would add a step
  for everyone who uses the CLI route.
- Removing the file ends nothing at Google ([GOOGLE-13](#GOOGLE-13)). A copy of the refresh token keeps working
  until access is removed on the Google account's permissions page.
