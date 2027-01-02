---
id: BACKEND
title: Backends
status: normative
governs:
  - crates/agent/src/backend.rs
  - crates/agent/src/dropped_keys.rs
  - crates/agent/src/outcome.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/hooked.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/prompts.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/turn/sentences.rs
  - crates/agent/src/subscription.rs
  - crates/cli/src/import.rs
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/model.rs
  - crates/cli/src/doctor.rs
  - crates/cli/src/plain.rs
  - crates/bedrock/src/credentials.rs
  - crates/agent/src/gcloud.rs
  - crates/agent/src/key_entry.rs
  - crates/agent/src/accounts.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/models.rs
  - crates/tui/src/app/terminal.rs
  - crates/tui/src/status.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/attachments.rs
  - crates/tui/src/state/accounts.rs
  - crates/tui/src/state/settings.rs
  - crates/config/src/bedrock.rs
  - crates/config/src/env_var.rs
  - crates/config/src/lib.rs
  - crates/config/src/managed.rs
  - crates/config/src/retirement.rs
  - crates/bedrock/src/lib.rs
  - crates/agent/src/bedrock_refusals.rs
  - crates/agent/src/model_windows.rs
  - crates/aichat/src/lib.rs
  - crates/aichat/src/protocol.rs
  - crates/aichat/src/call.rs
  - crates/aichat/src/anthropic.rs
  - crates/aichat/src/anthropic/protocol.rs
  - crates/aichat/src/generate_content.rs
  - crates/aichat/src/generate_content/protocol.rs
  - crates/aichat/src/ollama_chat.rs
  - crates/aichat/src/ollama_chat/protocol.rs
  - crates/aichat/src/conversation.rs
  - crates/aichat/src/models.rs
  - crates/aichat/src/roster.rs
  - crates/config/src/provider.rs
  - crates/config/src/key_file.rs
  - crates/config/src/settings.rs
  - crates/ui-bridge/src/models.rs
  - crates/ui-bridge/src/effort.rs
  - ui/src/shared/model-preferences.ts
  - ui/src/renderer/components/ProviderModels.tsx
  - ui/src/renderer/components/ProvidersSettings.tsx
documented-by:
  - docs/website/docs/customize/configuration.md
  - docs/website/docs/customize/providers/anthropic.md
  - docs/website/docs/customize/providers/bedrock.md
  - docs/website/docs/customize/providers/openai-compatible.md
  - docs/website/docs/customize/providers/ollama.md
  - docs/website/docs/customize/providers/lm-studio.md
  - docs/website/docs/customize/providers/llama-server.md
  - docs/website/docs/customize/providers/openai.md
  - docs/website/docs/customize/providers/chatgpt.md
  - docs/website/docs/customize/providers/google-vertex.md
  - docs/website/docs/customize/providers/openrouter.md
  - docs/website/docs/customize/model.md
  - docs/website/docs/customize/effort.md
  - docs/website/docs/customize/managed-settings.md
---

## Scope

Where a request for a reply goes. Four services can answer: the aichat endpoint Brave runs, AWS
Bedrock through somebody's own account, a gateway somebody configured, which speaks the
OpenAI-compatible protocol or, for Anthropic's own API, the Messages one, and the ChatGPT account a person
signed in to ([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)), which speaks the Responses one.
This file governs which of them serves a given request, what a person is offered to choose from, and
what a configuration may decide.

The wire protocol of either service is ordinary code. So is signing, which
[network-egress.md](network-egress.md) covers as the one way out. What a reply is labelled once it
arrives is [labels.md](labels.md).

## Clauses

<a id="BACKEND-1"></a>
### BACKEND-1: a settings file may name a destination and never a permission

What a person's settings may say is which region, which credential profile, which host, which model
each tier names, which model to request when nobody has chosen one, and what to add to a request sent
to that host. Nothing in a settings file grants a capability or vouches for a path. None of them names
a command to run.

The block does not become the process environment either. A value is consulted where a variable
would be, and reaches a subprocess only where that subprocess is the thing it configures.

**Why.** These files are read before anything runs and are the easiest thing on the machine to write
to, so a capability that could be granted from one would be a capability granted by whatever last
edited it. That holds hardest for the layers a checkout carries, which arrive with the checkout.
Installing the names globally would put every one of them in front of every command the agent ever
starts, which is a far larger claim than "this is how I reach the backend". A command named in a file
would be the largest claim of all, since running it is an effect nobody approved: that is why a
gateway block names a variable holding a credential rather than a way to produce one.

**Note.** A `permissions` block is not an exception, and the route is what makes it one rather than
the prohibition alone. Its `deny` and `ask` rules only ever narrow what would otherwise be allowed,
so every layer's are read. The two names in it that would grant do not take effect on being read, and
both take the same route: a request put to the person when the session opens. The directories it
names are one question each, and one they decline is neither reachable nor vouched for; the `allow`
rules a checkout wrote are one question listing every one, and a rule nobody granted answers no
prompt. Nothing in a block grants an effect that was refused without it; only a person does.
[permissions.md](permissions.md) is what a block may say, and where both of those routes are written
down.

`verified-by: by-construction (values are consulted by name and never exported; the only value handed to a subprocess is the AWS profile, passed as an argument to the tool that owns it; no field is read as a path to execute, and a gateway's pass-through options reach a request body and nothing else)`
`verified-by: bravebot_tui::trust_prompt::a_directory_a_file_named_is_opened_only_where_the_person_accepts_it`
`verified-by: bravebot_config::settings::a_project_layer_allow_rule_is_not_granted`
`verified-by: bravebot_agent::permissions::a_checkout_cannot_write_a_rule_that_answers_a_prompt`
`verified-by: bravebot_tui::trust_prompt::the_rules_are_granted_only_where_the_person_accepts_them`

<a id="BACKEND-2"></a>
### BACKEND-2: configuring a second backend takes nothing away from the first

A settings block naming AWS tiers or a gateway does not change which model answers when nobody has
chosen one, and does not change how large a request may get before the conversation is shortened.

**Why.** Every build can reach Brave, and that is what somebody has before they configure anything.
Adding a way to reach more models should not quietly move the default onto one of them, nor set a
budget from a window that belongs to a model the session may never use.

`verified-by: bravebot_config::lib::a_bedrock_block_does_not_change_the_default_model`
`verified-by: bravebot_config::lib::a_bedrock_block_does_not_move_the_budget_off_the_default`
`verified-by: bravebot_config::lib::a_provider_block_changes_neither_the_default_model_nor_the_budget`

<a id="BACKEND-3"></a>
### BACKEND-3: the model names the service, and nothing else selects one

A request goes to whichever service offers the model it names. No other fact participates: not
which configuration is present, not which service answered last, not which one a person used
first.

**Why.** Where both are reachable a configuration cannot say where a request belongs. Bedrock
refuses a model it does not recognise rather than substituting one, and the aichat endpoint has
never heard of an inference-profile ARN, so a request sent on the strength of anything but the name
fails at the far end for a reason nothing local could explain.

**The ChatGPT account** is named by the identifier `chatgpt`, as `chatgpt/<name>`
([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)). That name selects the account, and only the part after the
identifier is sent. The bare `<name>` never selects it, so it keeps its meaning, and a `provider` entry that
has the id `chatgpt` and states an endpoint keeps the name. A gateway of another id that lists a model whose
name begins `chatgpt/` does not take it: that model is reached as `<id>/chatgpt/<name>`
([BACKEND-18](#BACKEND-18)). A Bedrock account that lists one does not take it either, and its model is
not reached by any spelling. The protocol a request is made in follows from the
service and not from anything else: the account is always spoken to in the Responses protocol
([BACKEND-61](#BACKEND-61)), and no request to its host is made in another
([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)).

**Note.** The name is not content. It comes from a configured default or from a person picking off a
list they read, and a model's own output never reaches it.

**A name qualified with a service that has no block is served by none.** A name written
`<id>/<name>` where `<id>` is one of the ids bravebot recognises (`openrouter`, `openai`, `anthropic`,
`deepseek`, `fireworks-ai`, `moonshotai`, `huggingface`, `zai`, `nebius`, `baseten`,
`ollama`, `lmstudio`, `llama-server`, `google-vertex`, the two Cloudflare ids and `amazon-bedrock`)
and no `provider` entry has that id is not left to the aichat endpoint, because no configured service
serves it. Every route that picks a model by name refuses it before a request is sent: the session's
model, `--model`, a recorded pick (which gives way to a served default), the advisor, the summary and
processor models, a turn the desktop window starts, and a definition's model when it is addressed and
when it is spawned as a delegate.
The refusal says that no provider block named `<id>` exists, where to add one, and that
`bravebot doctor` shows the configuration. A skill's `model:` is reported and ignored with the same
words and the turn keeps the session's model, as [SKILL-16](skills.md#SKILL-16) says for a model that
needs a sign-in. A `fallbackModel` written that way is not used and no notice is given. An entry with
the id that states no endpoint and is no known name counts as no block. The accounts' ids `chatgpt`
and `xai` are not in the list, and a bare name or a leading segment that is not in it
(`z-ai/glm-4.6`) is not refused and reaches the service that recognises it, as before. Whether
Brave's own roster lists a name written that way is not known here, and
[Known costs](#known-costs) records what the refusal costs if it does.

`verified-by: bravebot_config::lib::a_name_qualified_with_a_known_service_that_has_no_block_is_flagged`
`verified-by: bravebot_config::lib::the_brave_roster_names_compiled_in_are_not_flagged_without_a_block`
`verified-by: bravebot_agent::backend::a_model_written_for_a_known_service_with_no_block_is_unconfigured_on_every_endpoint`
`verified-by: bravebot_agent::turn::an_addressed_definition_naming_a_service_with_no_block_sends_nothing_and_names_it`
`verified-by: bravebot_agent::turn::a_delegate_whose_model_names_a_service_with_no_block_does_not_run_and_says_so`
`verified-by: bravebot_agent::compact::a_summary_model_written_for_a_service_with_no_block_is_refused_naming_it`
`verified-by: bravebot_cli::running::a_model_for_a_service_with_no_block_is_refused_by_a_run_and_reported_by_doctor`
`verified-by: bravebot_config::lib::a_fallback_written_for_a_known_service_with_no_block_is_not_used`
`verified-by: bravebot_ui_bridge::models::the_window_refuses_a_model_for_a_known_service_that_has_no_block`
`verified-by: bravebot_agent::turn::a_skill_whose_model_names_a_service_with_no_block_keeps_the_sessions_model_and_names_it`
`verified-by: bravebot_tui::app::tests::instructions::an_advisor_written_for_a_service_with_no_block_is_refused_naming_it_and_the_held_one_stays`
`verified-by: bravebot_agent::turn::an_advisor_the_settings_name_for_a_service_with_no_block_is_answered_per_call_and_stops_nothing`
`verified-by: bravebot_cli::running::a_processor_model_for_a_service_with_no_block_is_refused_before_the_run`
`verified-by: bravebot_tui::app::tests::naming::a_definition_whose_model_names_a_service_with_no_block_runs_nothing_and_says_so`

`verified-by: bravebot_agent::backend::a_configured_bedrock_model_selects_the_bedrock_backend`
`verified-by: bravebot_agent::backend::a_brave_model_still_reaches_aichat_while_bedrock_is_configured`
`verified-by: bravebot_agent::backend::without_bedrock_configured_the_aichat_backend_is_selected`
`verified-by: bravebot_agent::backend::a_configured_gateway_model_selects_the_gateway_backend`
`verified-by: bravebot_agent::backend::a_gateway_reports_the_model_it_was_asked_for`
`verified-by: bravebot_agent::backend::an_anthropic_model_selects_the_gateway_backend_in_the_messages_protocol`
`verified-by: bravebot_agent::backend::a_google_vertex_model_selects_the_protocol_its_entry_names_a_project_for`
`verified-by: bravebot_agent::backend::a_chatgpt_model_selects_the_account_and_a_bare_name_selects_nothing_of_it`
`verified-by: bravebot_agent::backend::a_gateway_entry_named_chatgpt_keeps_its_name_and_no_model_is_the_accounts`
`verified-by: bravebot_agent::chatgpt::the_account_is_one_provider_at_the_serving_host`
`verified-by: bravebot_agent::backend::a_gateway_listing_a_chatgpt_name_does_not_take_it_from_the_account`
`verified-by: bravebot_agent::backend::a_bedrock_account_listing_a_chatgpt_name_does_not_take_it_from_the_account`

<a id="BACKEND-4"></a>
### BACKEND-4: what a person may choose is every model any reachable service offers

Configuring a second backend puts its models on offer beside the first one's rather than in place of
them. The models of a ChatGPT account a person signed in to are offered the same way
([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)): beside the other rosters, taking none of theirs away. A
listing of them that cannot be had leaves the other rosters as they were and adds the compiled names that
clause describes.

**Why.** A roster that replaced the other left somebody who named a single tier with a picker
offering exactly one model and no way back to the ones every build has. Reaching more models is not
a reason to stop reaching the existing ones.

`verified-by: bravebot_tui::app::tests::backends_models::configured_tiers_are_offered_alongside_the_brave_roster`
`verified-by: bravebot_tui::app::tests::backends_models::gateway_models_are_offered_alongside_the_other_rosters`
`verified-by: bravebot_agent::backend::a_gateway_does_not_take_the_other_rosters_away`
`verified-by: bravebot_ui_bridge::models::the_accounts_models_join_the_roster_and_a_failed_listing_adds_the_compiled_list_and_a_warning`
`verified-by: bravebot_tui::app::tests::backends_accounts::the_accounts_rows_are_met_in_reading_order_listed_or_compiled_and_nothing_else_adds_one`

<a id="BACKEND-5"></a>
### BACKEND-5: only models that can actually be reached are offered

A tier appears when the configuration names a model for it, and not otherwise. A service's own
roster is offered only where this build holds the credentials to reach it. Nothing is invented for a
tier that was left unset, and a gateway nothing can authenticate is not asked for a roster nobody
could then use. The ChatGPT account is such a service: its models are offered only where a sign-in is
stored, and where none is, nothing is asked of it ([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)). An entry
named `chatgpt` that states no endpoint and names models offers them on the same condition, where any other
entry that states no endpoint offers nothing ([BACKEND-17](#BACKEND-17)).

**Why.** A name on the list is a promise that picking it works. An ARN cannot be derived from a
model name, so an entry guessed for an unnamed tier is a choice that fails remotely, and a build
pointed only at AWS has no Brave credentials, so offering that roster would list models whose every
request fails unsigned.

`verified-by: bravebot_tui::app::tests::backends_models::a_tier_with_no_model_configured_is_not_offered`
`verified-by: bravebot_config::lib::without_brave_credentials_the_default_is_the_strongest_bedrock_tier`
`verified-by: bravebot_tui::app::tests::backends_models::only_the_gateway_models_the_file_named_are_offered`
`verified-by: bravebot_config::provider::a_provider_may_offer_no_models`
`verified-by: bravebot_config::provider::a_provider_without_a_base_url_is_not_offered`
`verified-by: bravebot_tui::app::tests::backends_models::the_brave_roster_is_offered_only_where_this_build_can_sign_for_it`
`verified-by: bravebot_tui::app::tests::backends_models::a_gateway_whose_credential_nothing_holds_is_not_asked_for_its_models`
`verified-by: bravebot_tui::app::tests::backends_models::an_aws_provider_entrys_models_are_offered_under_names_bedrock_answers_to`
`verified-by: bravebot_ui_bridge::models::the_window_asks_for_no_brave_roster_this_build_cannot_sign_for`
`verified-by: bravebot_ui_bridge::models::the_window_asks_no_gateway_whose_credential_nothing_holds`
`verified-by: bravebot_ui_bridge::models::the_window_offers_an_aws_provider_entry_under_its_bare_id`
`verified-by: bravebot_agent::chatgpt::a_machine_nobody_signed_in_on_offers_nothing_and_asks_the_service_nothing`
`verified-by: bravebot_agent::chatgpt::the_models_an_entry_names_are_offered_only_where_somebody_is_signed_in`

<a id="BACKEND-6"></a>
### BACKEND-6: a row says which service will answer it

Where the same model is reachable through more than one service, every model offered carries which
service answers it, in terms that cannot collide with a name a service chose for itself: the
provider's id, except that `openrouter` is written "OpenRouter" wherever it is named, so the accounts
list, the model list and the settings report spell it alike. Brave's own
roster carries nothing, being the one every build has. What a person reads is drawn from that,
under [VIEW-15](terminal-transcript.md#VIEW-15), and the note left when a model is chosen says it
too, since the row that carried it is gone by the time that note is read. The rows of the ChatGPT account
are keyed `chatgpt/<name>` and say ChatGPT, so the `openai` gateway's `<name>` and the account's
`chatgpt/<name>` are two rows where both offer the name ([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)).

**Why.** The two are billed differently and authenticate differently, so which one answers is the
whole of what is being chosen between. Naming the service is not enough: Brave serves part of its own
roster through Bedrock and says so in the names it sends, so that word appeared on both halves of the
list and distinguished nothing. Carried beside the name rather than composed into it, because a
roster of several services is read as sections, and a service composed into every name is that name
repeated down a hundred rows.

`verified-by: bravebot_tui::app::tests::backends_models::a_configured_tier_is_not_confusable_with_a_brave_model_served_through_bedrock`
`verified-by: bravebot_tui::app::tests::backends_models::a_tier_with_no_profile_configured_still_names_the_account`
`verified-by: bravebot_tui::app::tests::backends_models::a_gateway_row_says_which_service_answers_it`
`verified-by: bravebot_tui::app::tests::backends_models::the_note_left_on_choosing_a_model_names_its_service`
`verified-by: bravebot_aichat::models::a_fetched_row_carries_the_gateway_that_serves_it`
`verified-by: bravebot_aichat::models::only_a_row_the_account_lists_and_takes_in_the_api_is_offered_under_the_accounts_identifier`
`verified-by: bravebot_aichat::models::the_models_an_entry_names_are_rows_under_the_accounts_identifier_with_the_window_it_states`
`verified-by: bravebot_aichat::models::the_compiled_list_is_rows_under_the_accounts_identifier_one_to_a_name`

<a id="BACKEND-7"></a>
### BACKEND-7: the conversation budget belongs to the model in force

How large a request may get before the conversation is shortened is taken from the model that will
answer it, at the moment that model is chosen.

**Why.** A budget above the real window does not shorten a conversation late, it stops shortening it
at all, silently: every round asks, no round qualifies, and the session runs to exhaustion looking
like one with nothing to summarise.

`verified-by: bravebot_tui::app::tests::backends_models::a_bedrock_entry_carries_the_window_the_budget_is_taken_from`
`verified-by: bravebot_tui::app::tests::backends_models::the_window_of_a_model_chosen_earlier_is_found_in_the_listing`
`verified-by: bravebot_tui::app::tests::backends_models::a_gateway_entry_carries_the_window_the_budget_is_taken_from`

<a id="BACKEND-8"></a>
### BACKEND-8: an unreachable listing costs only what it described

One service failing to say what it offers does not withdraw models known from configuration alone. A
choice is refused only when there is nothing left that could be chosen.

**Why.** Configured tiers need no network to know. Refusing the whole picker because one half was
unreachable would leave the only models this configuration can definitely reach unpickable, which is
the position somebody offline is most likely to be in.

`verified-by: bravebot_tui::app::tests::backends_models::an_unreachable_listing_still_offers_the_configured_tiers`
`verified-by: bravebot_tui::app::tests::backends_models::an_unreachable_listing_with_no_tiers_configured_is_still_a_failure`
`verified-by: bravebot_tui::app::tests::backends_models::an_unreachable_listing_still_offers_the_gateway_models`

<a id="BACKEND-9"></a>
### BACKEND-9: a sign-in is asked for before work starts, by the model about to answer

Where a service authenticates interactively and has no usable session, the sign-in happens before a
request is attempted, and only for the service the next request will actually go to. What it asks of
the person is shown where they are already reading, line by line as it is written, and the interface
keeps its display throughout.

**Why.** A sign-in prints a URL and a code and then waits for them to be used, so those lines are the
flow rather than a report of it: shown after the fact, or collected and printed at the end, they
arrive once the code has stopped working. Giving the screen away instead puts them under a display
that is about to redraw over them, and leaves somebody in a terminal that no longer resembles the
program they were using. Doing it up front keeps it off the request path, where the work has begun; a
session that expires during a turn is [BACKEND-83](#BACKEND-83). Asking by the model rather than by what
is configured matters because otherwise a turn served entirely by one backend stops to authenticate against
another it will never call.

**The ChatGPT account starts no sign-in.** A model named `chatgpt/<name>` needs no sign-in before work
starts, and no turn, hook, tool or slash command starts one: `bravebot auth login chatgpt` is typed by a
person, or the window's own sign-in is answered in a dialog its main process draws
([CHATGPT-1](chatgpt-sign-in.md#CHATGPT-1)). A turn on that model that finds no usable sign-in ends
before a request is sent, naming the command. Replacing an access token that is about to expire is not a
sign-in and is done inside the turn ([CHATGPT-7](chatgpt-sign-in.md#CHATGPT-7)).

The xAI sign-in starts none either: `bravebot auth login xai` is typed by a person, or the window's own
sign-in is answered in a dialog its main process draws ([XAI-7](xai-sign-in.md#XAI-7)). A model named `xai/<name>` needs no sign-in before work starts, and a turn
on it that finds no usable sign-in ends before a request is sent, naming the command
([XAI-17](xai-sign-in.md#XAI-17)).

**An account holding a Bedrock API key starts none either.** A key is sent in place of a signature
([BACKEND-77](#BACKEND-77)), so there is no session to sign in to: the account stands as signed in, no `aws`
is run to ask, and no sign-in is started for it.

The Google Cloud sign-in is run by a person as well: `bravebot auth login google` runs the sign-in of
[BACKEND-65](#BACKEND-65) when it is typed, and shows each line the CLI writes as it arrives, drawn so that
no control character reaches the terminal ([BACKEND-74](#BACKEND-74)).

`verified-by: bravebot_agent::backend::a_brave_model_never_needs_an_aws_sign_in`
`verified-by: bravebot_agent::backend::without_bedrock_configured_nothing_needs_a_sign_in`
`verified-by: bravebot_agent::backend::signing_in_for_a_model_no_aws_account_serves_does_nothing`
`verified-by: bravebot_agent::backend::a_gateway_model_never_needs_an_aws_sign_in`
`verified-by: bravebot_agent::backend::a_model_an_aws_block_named_needs_a_sign_in_of_its_own`
`verified-by: bravebot_agent::backend::signing_in_for_a_model_an_aws_block_named_reaches_that_account`
`verified-by: bravebot_agent::backend::an_aws_block_leaves_the_other_rosters_needing_no_sign_in`
`verified-by: bravebot_agent::backend::the_account_answers_for_its_own_models_and_for_nothing_a_credential_of_another_service_is_for`
`verified-by: bravebot_cli::layering::the_chatgpt_sign_in_is_started_by_the_command_and_nothing_else`
`verified-by: bravebot_cli::layering::the_xai_sign_in_is_started_by_the_command_and_nothing_else`
`verified-by: bravebot_agent::backend::a_turn_on_an_xai_model_with_no_usable_sign_in_ends_before_a_request_naming_the_command`
`verified-by: bravebot_cli::running::a_turn_on_a_chatgpt_model_with_no_sign_in_ends_naming_the_command_and_stores_nothing`
`verified-by: bravebot_cli::auth::each_line_the_google_cli_writes_is_shown_with_its_control_characters_drawn`
`verified-by: bravebot_agent::gcloud::a_sign_in_asked_for_opens_no_browser_for_a_token_already_given_and_checks_one_after_the_login`

<a id="BACKEND-83"></a>
### BACKEND-83: a turn whose AWS sign-in is refused signs in again and sends the request

Where the credential export for a turn's own request is refused before anything was sent, the terminal
interface, a session in lines and a one-shot run say that the credentials were refused and name the
command, run `aws sso login` with what it prints shown as it arrives, and then send the same request
again. Nothing is asked first, in any permission mode. A one-shot run writes these lines to standard
error. A sign-in that fails ends the turn with the refusal, which the terminal interface and a one-shot run
word as [BACKEND-37](#BACKEND-37) does and a session in lines says in the error's own words. It is run once
until a request is answered.

Each of these three clients also signs in before it starts a turn, or before a line session opens, where a
session is not good.

In the terminal interface a stop key during the sign-in ends the turn, and the AWS CLI is killed with every
process in its group. The lines it wrote are drawn on the screen and are not added to the conversation. In a
session in lines and a one-shot run the AWS CLI stays in bravebot's process group, so Ctrl-C ends both. A
`cancel` line ([CLI-36](cli.md#CLI-36)) ends the turn when the command returns.

While the sign-in runs in the terminal interface, keys and clicks do what they do during the rest of the
turn.

A delegate's refused sign-in is not shown: its request path runs `aws sso login` itself and discards what
the command prints, as the desktop window and ACP do.

None of this happens for a refusal the service returned for a signed request, or for a Bedrock API key
([BACKEND-77](#BACKEND-77)). The desktop window and ACP do not hold a turn for a sign-in.

**Why.** A session can expire in the middle of a long turn, and ending the turn leaves the person to start it
again. A sign-in the request path runs on its own discards the URL and code the command prints. Showing them
needs no question: the sign-in before a turn asks none, and a stop key ends this one. A delegate keeps the
request path's sign-in, so one whose session expires can still sign in where the session's own model is on
another account.

**Known cost.** In the terminal interface the AWS CLI leads a process group of its own, so that a stop can
kill what it forks. A terminal that closes during the sign-in therefore ends the session and leaves
`aws sso login` running, and so does any other signal that ends bravebot.

`verified-by: bravebot_agent::turn::round_steps::a_refused_aws_sign_in_before_sending_runs_one_sign_in_and_sends_again`
`verified-by: bravebot_agent::turn::round_steps::a_stop_during_or_before_the_aws_sign_in_sends_nothing_again`
`verified-by: bravebot_agent::turn::round_steps::a_bedrock_api_key_account_is_not_signed_in`
`verified-by: bravebot_agent::turn::round_steps::a_refusal_a_sign_in_cannot_mend_runs_no_sign_in`
`verified-by: bravebot_agent::permission_mode::no_permission_mode_answers_for_the_sign_in`
`verified-by: bravebot_agent::shared::a_lent_confirmer_passes_the_sign_in_on`
`verified-by: bravebot_bedrock::credentials::an_unknown_profile_is_not_reported_as_a_refused_sign_in`
`verified-by: bravebot_cli::running::a_session_in_lines_says_why_and_signs_in_to_aws_again`
`verified-by: bravebot_cli::running::a_session_in_lines_says_a_failed_aws_sign_in_and_ends_the_turn_with_the_refusal`
`verified-by: bravebot_cli::running::a_one_shot_run_signs_in_to_aws_again_on_standard_error`
`verified-by: bravebot_cli::running::a_one_shot_run_ends_with_the_refusal_where_the_aws_sign_in_fails`
`verified-by: bravebot_cli::running::a_delegates_refused_aws_sign_in_is_not_shown`
`verified-by: bravebot_cli::acp::acp_runs_aws_sso_login_for_a_turn_it_cannot_show_a_sign_in_for`
`verified-by: bravebot_tui::remote_confirm::the_sign_in_crosses_and_takes_only_its_own_answer`
`verified-by: bravebot_tui::app::tests::signing_in::a_line_of_the_sign_in_is_shown_before_it_ends_under_why_it_runs`
`verified-by: bravebot_tui::app::tests::signing_in::a_stop_key_ends_the_sign_in`
`verified-by: bravebot_tui::app::tests::signing_in::a_command_and_a_send_now_typed_during_the_sign_in_are_carried_out`
`verified-by: bravebot_tui::app::tests::signing_in::a_failed_sign_in_says_why_and_does_not_finish`
`verified-by: bravebot_cli::layering::the_cancellable_aws_sign_in_is_started_by_the_window_and_the_terminal`

<a id="BACKEND-10"></a>
### BACKEND-10: asking whether a session is good costs nothing once it is known to be

Establishing that a service has a usable session runs its tool once. Until the credential that
answer came from is close enough to its own stated expiry to be no use to the request that follows,
the same question is answered without running anything. A session that is not good is never reported
as one, and an answer with no stated expiry is not kept.

A kept answer is dropped the moment a request proves it wrong, and the next check runs the tool
again.

**Why.** The check happens before every turn, and the tool that answers it takes most of a second, so
paid each time it is a pause between pressing Enter and seeing the line appear. The expiry is the
credential's own word about how long the answer stays true, which is why it and not a fixed interval
is what bounds this. Stopping short of it matters because the answer is used to decide whether to
sign in before work that then has to be signed: taken at the last second, the request that follows
carries a credential that has already expired.

An expiry is what the credential says, not a promise. A session can be revoked, ended from another
machine, or lose what it granted, and then a kept answer is wrong before the time it named. Held on
to, it is worse than never having cached at all: every check before every turn repeats the stale yes,
so the sign-in that a person can see never runs, and each turn instead fails to one that reports to
nobody. Dropping it on the first request that disproves it is what keeps the caching an optimisation
rather than a way to get stuck.

`verified-by: bravebot_bedrock::credentials::a_session_already_shown_to_be_good_is_not_asked_about_again`
`verified-by: bravebot_bedrock::credentials::a_session_that_has_run_out_is_asked_about_again`
`verified-by: bravebot_bedrock::credentials::a_session_about_to_run_out_is_treated_as_already_gone`
`verified-by: bravebot_bedrock::credentials::one_profile_being_good_says_nothing_about_another`
`verified-by: bravebot_bedrock::credentials::the_default_profile_is_remembered_like_any_other`
`verified-by: bravebot_bedrock::credentials::a_session_with_no_stated_expiry_is_not_kept`
`verified-by: bravebot_bedrock::credentials::an_expiry_is_converted_to_the_instant_it_names`
`verified-by: bravebot_bedrock::credentials::the_expiry_the_cli_reports_is_read_from_the_process_format`
`verified-by: bravebot_bedrock::credentials::an_expiry_that_is_not_the_expected_shape_is_not_guessed_at`
`verified-by: bravebot_bedrock::credentials::a_session_shown_to_be_bad_is_no_longer_remembered_as_good`
`verified-by: bravebot_bedrock::credentials::forgetting_one_profile_leaves_the_others_alone`
`verified-by: bravebot_bedrock::credentials::a_refused_export_drops_the_kept_answer_before_the_sign_in`
`verified-by: bravebot_bedrock::credentials::a_good_export_and_another_profiles_refusal_leave_a_kept_answer_alone`

<a id="BACKEND-11"></a>
### BACKEND-11: a settings file names the model above the build, and a pick above a checkout's

Where a settings file names a model, that name is what a request uses, in preference to the model
compiled into the binary and to one exported as `BRAVEBOT_DEFAULT_MODEL`. The exported variable
answers where no file names one, above the build.

A choice recorded with `/model` ranks as the person's own file, `~/.bravebot/settings.json`, does.
It outranks the `model` key in that file, is outranked by one in the file `--settings` named
([BACKEND-24](#BACKEND-24) reads that file after all three, and naming it is the person's own act),
and a checkout's `.bravebot/settings.json` or `.bravebot/settings.local.json` cannot name a model at
all, by the `model` key or by `env.BRAVEBOT_DEFAULT_MODEL` ([BACKEND-33](#BACKEND-33)). A key spelled blank, or as something other than a string, names nothing and does not outrank a
pick. It still displaces the key a lower file named, so with nothing recorded the exported variable
or the build answers. Above all of it are `--model` and a model picked in the session that is
running. The `/model` picker, at rest and during a turn, opens on the model in force and marks it as
current: the pick where the session has one, and otherwise the model this ranking settles on, so a session
on the `model` key marks that model, and one with nothing chosen marks the default. Where the roster omits the model in force, the cursor opens on the first selectable row if there is one and no row is marked current. The same model in force is the one the roster is read for the window, the inputs and whether a
level is read, and the one the sign-in a session makes and the refusal of a level a turn learned are asked
about, so none of them is read for the pick alone.

A choice recorded with `/model` is read back by every later session. A choice recorded with
`/model project` is stored per project under `~/.bravebot/project-model/<key>` rather than inside
the checkout, outranks a global `/model` pick in that project, yields when settings outrank a pick
(such as `--settings`), and is cleared with `/model project clear`. The key is the readable name of
the directory followed by a digest of its path, so two directories whose names reduce to one
readable name have two records. The path is the directory as the file system resolves it, so a
directory reached through a symbolic link has the record its target has, and the terminal and the
desktop window read and write one record. A pick made with `/model session`
is not recorded. It ranks above both `/model project` and `/model`, above every file and above the
build, for the session that made it and for no other, so the next session opens on the model it
would have had without it, and is cleared with `/model session clear`. Attempting to set a lower
scope while a higher-precedence override is active (global `/model` while a project or session model
is set, or `/model project` while a session model is set) is refused with an error naming the clear
command to run first. It is outranked, as a recorded pick is, by the model a skill names for
plan mode and by the model a definition names. Under a definition that names a model, `/model
session`, `/model project`, `/model project clear`, and `/model session clear` are refused as
`/model` is. `--model` does not change this: it applies to the
session it starts and a pick made in that session replaces it. The model a session record names is
the one the service answered with, so a resumed session opens on the project or global recorded pick
and not on a session-only one, and `/clear`, `/handoff` and `/branch` keep a session-only pick for
the session that made it.

The desktop app reads and records the same pick. Its model picker, in a conversation, records a
pick through the bridge's `model.set`, which writes it as `/model` does, so a later terminal session
and a later desktop conversation both open on it. In a project with a `/model project` pick, the
window ranks that pick over the global one as the terminal does, and `model.set` records the
project's pick there. Turning the picker's "Use for new chats" off is
`/model session`: the pick is put in force for the open conversation and recorded nowhere. The
switch stays where the person left it while that conversation is open, and is on in any other. A
conversation-only pick is not kept per conversation, so a reopened conversation opens on the
recorded pick, as a resumed session does, unless a bot's definition names a model. A pick found
under the `bravebot.picked-model:` localStorage key for a conversation is read for that conversation
alone, and is never written nor taken for the pick for new chats. `session.new` opens a conversation on the model
in force by this ranking, a turn, a draft's rewrite and a manifest run that name no model ask for
it, and the window's `/status` names the model the conversation's next turn sends. Where a pick
nothing serves was set aside, the window says so with the sentence the terminal prints. A pick this
machine's managed settings refuse is not recorded, and a client of the host cannot record one.
`models.list` and `model.set` rank the pick from the one reading of the record they report.

**Why.** A build made with a default model bakes it in, so this value ranked like the rest of the file would
lose on every binary made that way: the key would parse, `doctor` would report it, and nothing
would change outside a source build.

The variable is named as a default, and a default is how it is used: a `.envrc` that exports it for
every checkout of a project is saying what answers when nothing else does. Ranked above the file it
would outrank every `model` key on any machine that sources one. Claude Code ranks its counterpart,
`ANTHROPIC_DEFAULT_MODEL`, last. It carries this program's prefix rather than one for Brave's
endpoint because it names the default for every service, Bedrock and a `provider` block's gateways
included.

A pick is recorded once per person and read back in every checkout. Ranked above a checkout's file,
it is the one thing a checkout cannot override: two checkouts in one account cannot want different
models, and a project that states its model is undone by whatever its reader last picked anywhere.
Claude Code's `/model` writes the person's own settings file, and the pick ranks as that file does.
The pick outranks that file's own key because both are the same person speaking at the same rung,
and the pick is the later of the two.

`verified-by: bravebot_tui::model_prompt::a_listing_without_the_default_or_without_models_still_opens`
`verified-by: bravebot_config::lib::a_model_in_the_settings_file_outranks_the_baked_in_one`
`verified-by: bravebot_config::lib::a_model_in_the_settings_file_outranks_an_exported_one`
`verified-by: bravebot_config::lib::the_env_block_spelling_stays_below_the_baked_in_value`
`verified-by: bravebot_config::settings::a_layer_above_the_home_one_does_not_pick_a_model`
`verified-by: bravebot_config::settings::a_checkouts_files_do_not_choose_the_default_model_and_the_persons_own_do`
`verified-by: bravebot_config::lib::a_checkouts_default_model_does_not_reach_the_configuration`
`verified-by: bravebot_config::settings::the_home_layer_does_not_outrank_a_saved_pick`
`verified-by: bravebot_config::settings::a_layer_above_that_names_nothing_does_not_outrank_a_saved_pick`
`verified-by: bravebot_config::settings::a_named_file_spelling_the_model_blank_displaces_the_home_key_and_names_nothing`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_provider_block_is_not_obeyed`
`verified-by: bravebot_session::store::a_checkouts_model_cannot_displace_the_saved_pick_and_the_home_file_does_not`
`verified-by: bravebot_session::store::pick_in_force_is_the_record_unless_the_settings_outrank_it`
`verified-by: bravebot_tui::persist::a_recorded_model_answers_over_a_checkouts_file_and_the_persons_own`
`verified-by: bravebot_cli::running::a_run_asks_for_the_recorded_model_ignoring_a_checkouts`
`verified-by: bravebot_cli::running::a_run_asks_for_the_model_picked_for_its_project_and_other_projects_for_the_global_one`
`verified-by: bravebot_cli::running::doctor_names_the_model_picked_for_the_project`
`verified-by: bravebot_session::store::a_project_reached_through_a_link_has_the_record_of_its_target`
`verified-by: bravebot_tui::app::tests::commands_other::a_standing_definitions_model_over_a_project_pick_is_not_labelled_as_the_projects`
`verified-by: bravebot_session::store::project_pick_outranks_global_pick_and_yields_to_outranking_settings`
`verified-by: bravebot_tui::app::tests::commands_other::a_directory_change_reads_the_new_projects_pick_by_the_rules_the_start_applies`
`verified-by: bravebot_cli::running::a_run_asks_for_the_settings_model_over_an_exported_default`
`verified-by: bravebot_tui::app::tests::backends_models::a_session_only_pick_is_asked_for_over_every_other_source_and_the_next_session_ignores_it`
`verified-by: bravebot_tui::app::tests::backends_models::a_session_only_pick_is_outranked_by_the_plan_model_and_a_definitions_as_a_recorded_one_is`
`verified-by: bravebot_tui::app::tests::backends_models::a_resume_after_a_session_only_pick_opens_on_the_recorded_pick`
`verified-by: bravebot_cli::running::a_run_asks_for_an_exported_default_where_no_file_names_a_model`
`verified-by: bravebot_cli::running::doctor_names_the_pick_a_checkouts_model_cannot_displace`
`verified-by: bravebot_tui::app::tests::backends_accounts::the_picker_marks_the_model_in_force_which_is_the_default_where_nothing_is_picked`
`verified-by: bravebot_tui::app::tests::backends_models::the_list_the_model_command_opens_marks_the_model_in_force_and_a_row_picked_is_put_in_force`
`verified-by: bravebot_tui::app::tests::backends_effort::the_refusal_of_a_level_is_asked_of_the_model_in_force_and_its_answer_is_returned`
`verified-by: bravebot_tui::app::tests::backends_models::the_inputs_the_roster_lists_are_those_of_the_model_in_force_which_is_the_default_unpicked`
`verified-by: bravebot_ui_bridge::model_pick::a_pick_the_terminal_recorded_opens_a_new_window_chat`
`verified-by: bravebot_ui_bridge::model_pick::a_named_settings_files_model_outranks_the_windows_record_and_a_checkouts_does_not`
`verified-by: bravebot_ui_bridge::model_pick::a_recorded_pick_nothing_serves_is_set_aside_in_the_window`
`verified-by: bravebot_ui_bridge::model_pick::a_model_the_window_records_is_the_file_model_writes`
`verified-by: bravebot_ui_bridge::model_pick::a_refused_or_malformed_pick_is_not_recorded`
`verified-by: bravebot_ui_bridge::models::the_window_does_not_record_a_model_this_machine_refuses`
`verified-by: bravebot_ui_bridge::account_session_tests::a_desktop_turn_naming_no_model_asks_for_the_recorded_pick`
`verified-by: bravebot_ui_bridge::models::a_turn_takes_the_requests_model_then_the_sessions_then_the_pick_and_refuses_a_denied_one`
`verified-by: bravebot_ui_bridge::models::a_recorded_pick_the_machine_denies_is_refused_with_the_terminals_sentence`
`verified-by: bravebot_ui_bridge::models::a_projects_own_pick_decides_in_the_window_as_in_the_terminal`
`verified-by: bravebot_ui_bridge::model_pick::a_folders_own_pick_decides_every_window_call_that_names_the_folder`
`verified-by: bravebot_ui_bridge::account_session_tests::a_reopened_conversation_reports_the_recorded_pick_or_says_it_was_set_aside`
`verified-by: bravebot_ui_bridge::model_pick::the_status_of_a_chat_naming_no_model_names_the_recorded_pick`
`verified-by: bravebot_ui_bridge::model_pick::a_pick_that_could_not_be_saved_is_reported_and_not_claimed`
`verified-by: bravebot_ui_bridge::model_pick::the_status_of_a_chat_names_the_model_the_window_says_it_is_on`
`verified-by: bravebot_ui_bridge::allowlist::recording_a_model_pick_is_denied_to_a_client_of_the_host`
`verified-by: none`

The bridge's part of this clause is pinned by the Rust tests above. What the desktop renderer does
with those answers (the model a reopened conversation shows, the pick under a conversation's
`bravebot.picked-model:` localStorage key, the "Use for new chats" switch, the notice when a pick cannot be saved, and the model
`/status` is asked about) runs only in the renderer, which no Rust test observes, so that part is
`none`. `ui/scripts/picked-model.test.mjs` and `ui/scripts/drive-models.mjs` exercise it, and
`make check-ui` runs them.

<a id="BACKEND-12"></a>
### BACKEND-12: a tier word names a model some reachable service serves

`opus`, `sonnet` and `haiku` name a tier rather than a model. Each resolves to a model that can
actually be reached: the model an AWS account named for that tier, and otherwise that tier's name on
the roster every build can reach. A tier word is never sent as the bare word. Any other name is used
as written.

**Why.** Those three words are what a settings file written for another tool puts in this key, so
they are the common case rather than an edge one. Sent unresolved they reach a service that has never
heard of them: Bedrock refuses an unknown model, and the aichat endpoint silently resets one, which
makes the key appear to work while changing nothing. An AWS account that named the tier wins because
naming it is asking for it, and a tier it left unset falls through rather than being guessed at,
since an ARN cannot be derived from a word. The exception is a build holding no Brave credentials,
where a Brave name reaches a service it cannot sign for.

**Note.** The Brave names are compiled in rather than matched against the model listing. A
configuration is built without touching the network, and a one-shot run never asks for that listing:
only the interactive picker does. Resolving a word against it would put a round trip in front of every
one-shot run to expand one word, and would fail with no network where it currently succeeds. The cost
is that the service owns those names, and a renamed one is refused or reset by the endpoint.

`verified-by: bravebot_config::lib::a_tier_alias_resolves_to_the_model_that_tier_names`
`verified-by: bravebot_config::lib::a_tier_alias_without_bedrock_resolves_against_the_brave_roster`
`verified-by: bravebot_config::lib::an_alias_for_an_unconfigured_tier_falls_through_to_brave`
`verified-by: bravebot_config::lib::without_brave_credentials_an_unconfigured_tier_stays_on_aws`
`verified-by: bravebot_config::lib::a_tier_word_resolves_against_an_aws_account_a_provider_block_named`
`verified-by: bravebot_config::lib::a_tier_word_resolves_to_a_model_the_block_actually_offers`
`verified-by: bravebot_config::lib::with_brave_credentials_a_tier_word_still_falls_through_to_brave`
`verified-by: bravebot_config::lib::a_model_that_is_not_a_tier_alias_is_used_as_written`
`verified-by: bravebot_config::bedrock::every_tier_names_a_brave_model`
`verified-by: bravebot_config::bedrock::the_tiers_name_different_brave_models`

<a id="BACKEND-13"></a>
### BACKEND-13: a gateway block is read in the shape the tool that already reads it uses

What configures a gateway is a block whose field names, nesting and optionality are another tool's,
so that a block copied out of that tool's configuration works here unedited. Nothing is required that
it does not require, a field this system adds is optional and is written inside `options`
(`options.keyFile` is one), and a field this system does not know is read past rather than refused.

**Why.** The whole value of the shape is that somebody already knows it and an editor already
validates it. A requirement added here would refuse a block the other tool accepts, which costs
exactly the property the borrowing was for. A field added here is optional, so a block copied out of
the other tool reads the same with or without it, and the website marks each such field as this
system's own. Reading past an unknown field is what makes a copy work, which is why it is the
deliberate behaviour and not a shortcoming.

Optionality is the part of the shape easiest to take and then quietly not honour. That tool resolves a
gateway's endpoint and its roster from a registry it fetches, so its blocks leave both out and the
commonest one names a credential and nothing else. Requiring either field here refuses a block it
accepts as surely as adding a field would.

An entry whose id is `chatgpt` and that states no endpoint is read for its `models` and for nothing else
([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)). It names no gateway, so the account stays reachable. It is
the one entry with no endpoint that is read for something, where any other is read for nothing.

A configured gateway also works in a development build without Brave service credentials. Those
credentials remain required when neither a gateway nor Bedrock is configured. A gateway's token is
resolved when it is used; its absence is a gateway authentication error, not a request for Brave keys.
The selected model names the gateway, for example `openrouter/z-ai/glm-4.6` in the top-level `model`
key of `~/.bravebot/settings.json`. Adding a gateway does not replace a configured Brave or Bedrock
backend or override the chosen model.

`verified-by: bravebot_config::lib::a_gateway_configures_without_brave_credentials_or_a_model_roster`
`verified-by: bravebot_config::lib::a_gateway_can_read_its_own_environment_token_without_brave_credentials`
`verified-by: bravebot_config::lib::an_absent_or_invalid_gateway_does_not_relax_brave_validation`
`verified-by: bravebot_config::lib::a_gateway_keeps_bedrock_available_without_brave_credentials`
`verified-by: bravebot_config::provider::a_chatgpt_entry_without_an_endpoint_names_the_accounts_models_and_is_not_a_gateway`
`verified-by: bravebot_config::provider::a_chatgpt_entry_with_a_blank_endpoint_still_names_the_accounts_models`
`verified-by: bravebot_config::lib::the_models_a_chatgpt_entry_names_reach_the_configuration_and_the_account_stays_reachable`

`verified-by: bravebot_config::provider::a_provider_block_is_read`
`verified-by: bravebot_config::provider::a_model_entry_may_be_empty`
`verified-by: bravebot_config::provider::fields_this_crate_does_not_know_are_read_past`
`verified-by: bravebot_config::provider::a_limit_missing_either_half_states_no_window`
`verified-by: bravebot_config::settings::a_provider_block_is_read_beside_the_env_block`
`verified-by: bravebot_config::settings::a_provider_block_is_read_without_an_env_block`

<a id="BACKEND-14"></a>
### BACKEND-14: a window nobody stated is assumed low, never asked for and never guessed high

A configured model may state the size of its context window, and where it does not, the figure
assumed is one deliberately below what the model is likely to have. Nothing is asked over the network
to find out, and nobody is required to supply it.

**Why.** A budget above the real window does not shorten a conversation late, it removes shortening
altogether and silently. So the error has to lean low, which is the same reasoning already applied to
the single figure assumed for an opaque AWS profile. Requiring the number instead asks for one the
person writing the file does not have, since a window belongs to the model and the upstream serving
it, and a figure typed to satisfy a requirement looks authoritative in a way a default does not.
Asking the service costs a round trip before a picker can draw and breaks the case where nothing is
reachable.

Stating one still has to be possible, because one gateway serves models whose windows differ by more
than an order of magnitude, and pinning a request to a particular upstream can cap the window well
below what the model offers elsewhere.

A provider's `options.contextWindow` states the window of every model of that provider that states
none, for a server whose window is one setting of the server, such as a local Ollama. It is the only
place to keep a figure for an entry that lists no models, since `limit` belongs to a listed model
and listing models turns off the roster. A model's own `limit.context` outranks it, and it outranks
a window the roster reports. A value that is not a whole number above zero states nothing.

`verified-by: bravebot_config::provider::a_provider_window_is_the_default_for_models_that_state_none`
`verified-by: bravebot_config::provider::an_unusable_provider_window_is_not_read`
`verified-by: bravebot_aichat::models::a_provider_window_is_taken_for_fetched_models`
`verified-by: bravebot_config::provider::a_model_without_a_stated_window_gets_the_assumed_one`
`verified-by: bravebot_config::provider::a_stated_window_is_read`
`verified-by: bravebot_tui::app::tests::backends_models::a_gateway_entry_carries_the_window_the_budget_is_taken_from`
`verified-by: bravebot_tui::app::tests::backends_models::a_gateway_model_with_no_stated_window_still_carries_one`

<a id="BACKEND-15"></a>
### BACKEND-15: what a gateway block adds to a request reaches the body as written, except the keys listed here

A configured model may carry a block of options that reaches the request body as written. Nothing
here parses or validates the pass-through fields, and they cannot replace what the turn itself put
in the request. The program reads only the key names this clause lists, the `id` of each `plugins`
entry, the local `requestsPerMinute` setting ([BACKEND-55](#BACKEND-55)) and the local
`developerInstructions` setting ([BACKEND-61](#BACKEND-61)).

It also cannot supply the fields that say which tools a request offers, whether or not the turn set
them. A request built with no tools (a processor, a check, a classifier, a compaction summary, an
advisor, an aside, a goal check or a planning request) stays one that offers none, and a request that
offers tools offers the turn's list alone. Each protocol's client holds the names it reads for this
and skips those keys in `options` and in a chosen variant ([BACKEND-66](#BACKEND-66)):

| Protocol | Keys no option supplies |
|---|---|
| All gateway protocols | `requestsPerMinute` and `developerInstructions` (local settings, not tool keys) |
| Chat-completions | `tools`, `tool_choice`, `functions`, `function_call`, `parallel_tool_calls`, `web_search_options`, and the entries of `plugins` that name the web plugin |
| Anthropic Messages | `tools`, `tool_choice`, `mcp_servers` |
| Google generateContent | `tools`, `toolConfig`, `tool_config` |
| Ollama chat | `tools`, `tool_choice` |
| Responses | the fields [BACKEND-61](#BACKEND-61) lists as the request's own, `web_search_options`, and the entries of `plugins` that name the web plugin |

The two names after the tool keys switch on the service's own web retrieval. A service that
retrieves adds pages to the model's context, and the reply is labelled from the context this process
built ([LABEL-8](labels.md#LABEL-8)), so no option supplies them. `web_search_options`
is held whole. `plugins` is merged without its web entries, which are an object whose `id` is `web`,
in any letter case, and the bare string `web`: its other entries reach the body, a `plugins` value
that is not a list is held whole, and a list with no entry left adds no key. Which key names to hold
is decided from the names in this clause and the shape of what the person wrote, and no byte of a
reply or a page enters it. The two names were not checked against any provider's documentation, so
no date of a reading is claimed for them, and a gateway's other switches are not held
([Known costs in labels.md](labels.md#known-costs)). The Responses client takes the filter from the
same function as the chat-completions client and does not share its tool-key list. The Responses
client still holds back `tools` and `tool_choice` as fields of the request's own
([BACKEND-61](#BACKEND-61)), and `parallel_tool_calls`, which BACKEND-61 does not list, still
reaches the body.

A key outside the list reaches the body as written, and a key in it is dropped without a note.
`Model::request_options` in the config crate removes `requestsPerMinute` and `developerInstructions` from
both model options and
the chosen variant. A model's own option can set a cap or the developer shape; a variant cannot set or change either.
The config crate reserves no other key, since only a client knows the names its wire uses.
The Anthropic, Google and Ollama clients hold
back the tool keys in the table. The Responses client holds back the fields
[BACKEND-61](#BACKEND-61) lists as the request's own, which are `tools` and `tool_choice` among
others. Bedrock merges no options and has no such list.

**Why.** A gateway's routing controls are its own invention, so a schema enumerating them is one that
has to change when the gateway adds a field, and supporting the shape of gateways generally is what
makes this something other than support for one of them. It comes from the person's own configuration
surface and no model output reaches it, so it is trusted as far as a variable they exported would be.
That footing is what also bounds it: a destination may be named from a file, and a file overwriting
the model or the messages a turn built would be deciding what was asked rather than where it goes.
The fields naming a request's tools are held back for a further reason. A service may run a tool
itself (`web_fetch`, `web_search`, `code_execution`, `googleSearch`, `urlContext`, `codeExecution`, a
connected server), and a processor, a check or a compaction reads text nobody has read, whose request
is specified to carry no tool list ([PROC-1](processors.md#PROC-1), [CHECK-1](vetting.md#CHECK-1),
[COMPACT-2](compaction.md#COMPACT-2)). A list in a model's options would give that request one.
The retrieval switches are held back for a different reason: a service that searches puts pages into
the context of a request that offers no tool, and the reply is then labelled as if the context held
only what this process built. A person who put one of them in options loses the search, and the
request otherwise goes as written.
The list is wider than the fields a body needs: `functions`, `function_call`, `parallel_tool_calls`,
`mcp_servers` and `tool_config` name or qualify a tool list in the same way, so a request that
refuses `tools` and accepts them would offer tools by another name. `container` is not held, since it
names the sandbox a code-execution tool uses and offers no tool of its own. A person who put a tool
list in options for the planner loses nothing: the planner's request sets its own and the option
never reached it.

`verified-by: bravebot_aichat::lib::model_options_are_merged_into_the_request_body`
`verified-by: bravebot_aichat::lib::model_options_cannot_overwrite_what_the_turn_built`
`verified-by: bravebot_aichat::lib::options_and_a_variant_cannot_supply_the_keys_naming_a_requests_tools`
`verified-by: bravebot_aichat::lib::options_and_a_variant_cannot_switch_on_the_services_web_retrieval`
`verified-by: bravebot_aichat::responses::options_and_a_variant_cannot_switch_on_the_services_web_retrieval`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_switch_on_retrieval_in_the_responses_body`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_anthropic_tool_keys`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_google_express_tool_keys`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_ollama_tool_keys`
`verified-by: bravebot_agent::turn::a_processors_request_through_a_gateway_carries_no_tool_list_its_models_options_state`
`verified-by: bravebot_agent::turn::the_planners_and_the_summarisers_requests_through_a_gateway_carry_no_retrieval_switch`
`verified-by: bravebot_agent::manifest::the_planning_requests_through_a_gateway_carry_no_tool_list_the_models_options_state`
`verified-by: bravebot_aichat::lib::a_model_with_no_options_adds_nothing_to_the_body`
`verified-by: bravebot_config::provider::model_options_are_carried_without_being_interpreted`
`verified-by: bravebot_config::provider::the_request_body_carries_no_figure_for_how_often_a_request_may_be_sent`

<a id="BACKEND-66"></a>
### BACKEND-66: a model's variants are named option sets a person picks, merged as its options are

A configured model may carry `variants`, a map of a name to an object. A variant the person picked is
merged into the request body as the model's `options` are ([BACKEND-15](#BACKEND-15)): carried as
written, and unable to replace a field the turn itself built, which includes the level
`/effort` chose ([BACKEND-20](#BACKEND-20)) and the model and the messages, or to supply a field that
names the request's tools or switches on the service's own web
retrieval, which BACKEND-15 lists for each protocol that holds it. Where a variant and the
model's `options` set one field the variant's wins, and a request that names no variant carries the
options alone, so a model with variants sends the body it sent before it had them. A variant with
`"disabled": true`, or whose body is not an object, is not listed and cannot be picked.

`/variant` lists the names the model in force offers, picks one, or with `off` drops the pick. A name
the model does not offer changes nothing and says which it does, and a model that offers none says so
rather than store a name for a later model to take. The pick is a person's own act and the program
never makes one: nothing derives a variant from the prompt, the conversation or a previous turn, and
none is in force until somebody typed a name. It is held for the session and is not recorded. A name is
looked up in whichever model is in force when a request is built, so a pick made under one model adds
nothing under another that has no variant of that name.

The desktop window's composer offers the same list, pick and drop through the bridge's
`session.variant`. It lists the names the model chosen in the composer offers, picks an offered name,
and with `null` or `off` drops the pick, under the same rules as `/variant`. The pick is held for the
open chat in the bridge, is never written to the session store, and a chat that is opened, resumed,
forked or made new starts with none. Each turn the bridge starts carries the pick held when the turn
begins.

Variants are read from the layers that may name `provider` ([BACKEND-24](#BACKEND-24)), because they
are part of the block. They are merged into a request to a gateway in each protocol that merges
`options`, and a Bedrock request, which merges none, carries none.

**Why.** Without a variant, a person who wants a thinking budget or a verbosity for some turns and not
others edits the settings file between them. Bundling the fields under a name makes the switch one word, and
carrying them as `options` are keeps the program from learning what any of them mean, which is the
footing [BACKEND-15](#BACKEND-15) rests on. Letting the pick lose to the turn's own fields is what keeps
a file from deciding what was asked, and keeping the choice a person's is what keeps
[BACKEND-20](#BACKEND-20) true of every field a variant can carry.

`verified-by: bravebot_config::provider::a_disabled_variant_is_not_listed`
`verified-by: bravebot_config::provider::a_variant_is_merged_over_the_models_options`
`verified-by: bravebot_aichat::lib::a_chosen_variant_reaches_the_body_and_none_chosen_adds_nothing`
`verified-by: bravebot_aichat::lib::a_variant_cannot_overwrite_what_the_turn_built`
`verified-by: bravebot_aichat::lib::options_and_a_variant_cannot_supply_the_keys_naming_a_requests_tools`
`verified-by: bravebot_aichat::lib::options_and_a_variant_cannot_switch_on_the_services_web_retrieval`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_anthropic_tool_keys`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_google_express_tool_keys`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_ollama_tool_keys`
`verified-by: bravebot_aichat::responses::options_and_a_variant_cannot_switch_on_the_services_web_retrieval`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_switch_on_retrieval_in_the_responses_body`
`verified-by: bravebot_agent::turn::a_chosen_variant_is_merged_into_the_planners_request`
`verified-by: bravebot_tui::app::tests::backends_effort::a_variant_the_model_offers_is_picked_and_reaches_the_next_turn`
`verified-by: bravebot_tui::app::tests::backends_effort::a_model_offering_no_variants_takes_no_pick`
`verified-by: bravebot_ui_bridge::variant::session_variant_lists_picks_refuses_and_drops`
`verified-by: bravebot_ui_bridge::variant::a_picked_variant_reaches_the_next_turns_request_and_none_adds_nothing`
`verified-by: bravebot_ui_bridge::variant::a_new_or_forked_session_starts_with_no_variant`

<a id="BACKEND-16"></a>
### BACKEND-16: a gateway credential is named rather than resolved ahead of time

Where a gateway's credential lives is named by its block: variables that may hold it, a file that
holds it, or a value written in the settings file. A key `bravebot auth login gateway` stored for the
block's id is another place, kept in a file of its own rather than in settings
([CLI-18](cli.md#CLI-18)). A variable the block's `env` names is read first (the first one that holds
text), then the stored key, then the file `options.keyFile` names, then `options.apiKey`. The first
source that gives a token is the credential, and a source later in the order is not read. A variable and
the key file are read at the point a request needs it, and a request whose block named a credential
that nothing holds is refused with the remedy named rather than sent.

**Why.** Read once at startup, a credential goes stale in a session where somebody exported a new
one. Sent without one, the request fails at the far end for a reason nothing local could explain,
which is the same argument that stops a model name being guessed for an unconfigured tier. Naming a
variable is also the only way to keep a long-lived token out of a file people paste into issues,
which is why it is preferred where the block offers both and why a value in the file never displaces
one a variable holds. A stored key is out of the settings file too, so it comes before the value in
it. A key file is out of the settings file like a stored key, so it comes after the stored key, which
the person stored with a command for the purpose, and before `options.apiKey`. A variable still comes
first, because one exported for a single session is the more specific thing somebody said.

**A key file is read when a request needs it.** The file `options.keyFile` names is read by the one
reader in `crates/config/src/key_file.rs`, which the search key file ([WEBSEARCH-6](tools/web-search.md#WEBSEARCH-6))
uses too. The value is the absolute path of the file. A value that is blank or is not a string is read
as not written, as a blank `apiKey` is. The file must be a regular file of at most 4,096 bytes and
UTF-8, its whole content trimmed is the key, and the key must be non-empty ASCII with no whitespace or
control character inside it. It is read when a request needs it, so a file replaced while a session is
open is the one the next request reads, as a variable is. Where a variable or a stored key gives a
token, the file is not read.

**A key file that gives no key refuses the request.** A block that names `options.keyFile` has said
where its credential lives. Where no variable and no stored key gives a token, and the file is missing,
is not a regular file, cannot be read as text, holds more than 4,096 bytes, holds nothing but
whitespace, or holds whitespace, a control character or a character outside ASCII inside the key, the
request is refused and nothing is sent. So is a non-blank value that is not an absolute path, `~/key`
included, since `~` is not expanded; it names a credential that cannot be used, and the text of the
value is kept nowhere and printed nowhere. `options.apiKey` is not used in the file's place. The
refusal is one sentence in the message catalog: `no credential for the <gateway> gateway: the file its
\`options.keyFile\` names <reason>, so nothing was sent; fix the path, or put the key alone in that file`.
The reason is one of five: is not an absolute path or is missing; is not a regular file or cannot be
read as text; holds more than 4,096 bytes; holds nothing but whitespace; holds whitespace, a control
character or a character outside ASCII inside the key. The sentence carries no path and no byte of the
file, and no error, trace, log, prompt, `Debug` or `Display` carries the key or any text of the file.
A roster does not ask a gateway whose key file gives no key and whose block names no models, except a
service with a list compiled in, which is offered that list with no request, and the embeddings
request of retrieval is not built for one. Neither sends a request with no credential.

**A block naming a key file names a credential.** It is not a block naming no credential (below), so
it is never read as the person saying the gateway wants none. A header named for the credential
(`authorization`, `x-api-key`, `x-goog-api-key`) is refused in `options.headers` as it is for `env` and
`apiKey` ([BACKEND-60](#BACKEND-60)). A Cloudflare entry that names a key file does not also read its
default key variable (`CLOUDFLARE_API_KEY`, `CLOUDFLARE_API_TOKEN`).

**The stored key is read when the program starts**, not at each request, so a key stored while a
session is running is sent by the sessions started after it. The key is only stored, and never
named by the block, so a key stored for an id no block names configures nothing, and the managed
layer's gateways ([BACKEND-38](#BACKEND-38)) take one as a person's own do.

**A known name with no block.** `bravebot auth login gateway` stores a key for a known name
([BACKEND-17](#BACKEND-17)) before any block names it, and then adds an entry that holds no field to
the person's own settings file ([cli.md](cli.md)). The entry names the name and nothing else, so the
key is sent to the host compiled in for it, as [BACKEND-17](#BACKEND-17) says that name is reached:
as `authorization: Bearer` for every known name except `anthropic`, and as `x-api-key` for
`anthropic`. It
names no variable, so the variable that name's own service reads, such as `OPENAI_API_KEY` for
`openai`, is not read: a variable is read only where a block names it. The sign-in offers no known
name where the machine-level layer names the gateways, since a block recorded in the person's file
would not be read there.

**An entry naming AWS is the exception**, and not a token kept somewhere else: the entry names no
credential and none is read from the block. Without a Bedrock API key, Bedrock takes a
signature over the request. Which set of AWS credentials to sign with comes from the profile the block names,
resolved when a request needs it, which is the same moment and the same reason a token is read. With
`AWS_BEARER_TOKEN_BEDROCK` stated ([BACKEND-77](#BACKEND-77)) the entry sends that key in place of a
signature, as the tier variables' account does.

**A block naming no credential is the second exception.** An empty `env`, no `options.apiKey`, no
`options.keyFile` and no key stored for its id is the person saying this gateway wants none, so its requests carry no
`authorization` header and its roster is asked for without one. A key stored for such a block is
sent, because storing one is somebody saying the gateway wants one. A block that does name somewhere
for a credential to live, and finds nothing there, is a stale or missing token and is still refused.

**A known name reached at its compiled-in host is the exception to that exception.** A block whose id
is one [BACKEND-17](#BACKEND-17) compiles an endpoint in for, and which states no `baseURL`, is
reached at a service that refuses every request without a key, so its naming no credential and finding
no stored key is a credential that is missing, not one that is not wanted. It is refused with the
remedy named, `auth status` says it is not signed in and `doctor` says none was found. A block stating
a `baseURL` of its own keeps the rule above, so a local service reached under a known id still needs
no key, and so does a block that carries the credential in a header it names in `headers`.

**Why the distinction is where it is.** The reason above holds for the second case and not the first:
a gateway that wants no credential answers an unauthenticated request, so nothing fails at the far end
for a reason nothing local could explain, and a refusal names a remedy that does not exist. Requiring
a value instead would require a field of a block that does not have one, which BACKEND-13 rules out,
and a dummy `apiKey` teaches people to write fake credentials into a file they paste into issues.
A named file that gives no key is refused and not skipped because a stale `options.apiKey` left
behind when the key moved to the file would otherwise be sent in its place.
Deciding it by endpoint alone would refuse the same local service reached
across a LAN or through a reverse proxy; the exception above reads the id and the absence of a stated
endpoint, which such a service does not match. BACKEND-5 is unaffected: such a gateway is reachable, so
offering its models is not offering rows that fail when picked.

`verified-by: bravebot_config::provider::a_named_variable_holds_the_token_before_the_file_does`
`verified-by: bravebot_config::provider::the_four_sources_of_a_gateway_token_are_read_in_order`
`verified-by: bravebot_config::provider::a_named_variable_holds_the_token_before_a_key_file_does`
`verified-by: bravebot_config::provider::a_key_file_is_read_before_a_token_written_into_the_block`
`verified-by: bravebot_config::provider::a_key_file_is_read_again_when_a_request_needs_it`
`verified-by: bravebot_config::provider::a_key_file_that_gives_no_key_is_refused_and_no_other_source_stands_in`
`verified-by: bravebot_config::provider::a_key_file_that_is_not_an_absolute_path_names_a_credential_that_cannot_be_used`
`verified-by: bravebot_config::provider::a_block_naming_a_key_file_refuses_the_header_its_credential_goes_in`
`verified-by: bravebot_config::provider::a_cloudflare_entry_naming_a_key_file_does_not_read_its_default_variable`
`verified-by: bravebot_aichat::roster::a_key_file_that_gives_no_key_sends_no_credential_and_shows_no_key_text`
`verified-by: bravebot_aichat::embeddings::a_key_file_that_gives_no_key_is_refused_for_embeddings_and_names_nothing_of_it`
`verified-by: bravebot_agent::backend::a_gateway_whose_key_file_gives_no_key_refuses_the_request_and_sends_nothing`
`verified-by: bravebot_agent::backend::a_key_file_is_sent_as_the_gateways_bearer_token`
`verified-by: bravebot_agent::accounts::a_key_file_that_gives_no_key_is_not_signed_in_and_one_that_does_is`
`verified-by: bravebot_cli::doctor::a_gateway_key_file_is_reported_as_found_or_unusable_and_never_printed`
`verified-by: bravebot_config::provider::a_stored_key_is_read_after_a_variable_and_before_the_file`
`verified-by: bravebot_config::provider::a_stored_key_is_sent_to_a_block_naming_no_credential`
`verified-by: bravebot_config::lib::a_stored_key_reaches_the_gateway_its_id_names`
`verified-by: bravebot_config::lib::an_entry_that_names_nothing_under_a_known_id_is_sent_the_stored_key_and_no_variable`
`verified-by: bravebot_config::lib::a_known_id_recorded_as_an_empty_entry_is_sent_its_key_in_the_header_its_protocol_uses`
`verified-by: bravebot_cli::running::a_run_sends_the_key_stored_for_its_gateway`
`verified-by: bravebot_config::provider::a_token_written_into_the_file_is_still_read`
`verified-by: bravebot_config::provider::a_provider_with_nothing_holding_a_token_has_none`
`verified-by: bravebot_config::provider::a_provider_naming_no_credential_needs_none`
`verified-by: bravebot_config::provider::a_known_id_at_its_compiled_in_host_naming_no_credential_is_missing_one`
`verified-by: bravebot_agent::backend::a_known_gateway_naming_no_credential_refuses_the_request`
`verified-by: bravebot_cli::doctor::a_known_gateway_naming_no_credential_is_reported_as_missing_one`
`verified-by: bravebot_cli::running::auth_status_known_gateway_naming_no_credential_is_not_signed_in`
`verified-by: bravebot_agent::backend::a_gateway_with_nothing_holding_a_token_refuses_the_request`
`verified-by: bravebot_agent::backend::a_gateway_naming_no_credential_sends_unauthenticated`
`verified-by: bravebot_aichat::lib::a_gateway_needing_no_credential_sends_no_authorization_header`
`verified-by: bravebot_aichat::client::a_gateway_needing_no_credential_is_asked_for_its_roster_unauthenticated`
`verified-by: bravebot_cli::doctor::a_gateway_needing_no_credential_is_reported_as_needing_none`

<a id="BACKEND-17"></a>
### BACKEND-17: a gateway named by a name this system knows needs no endpoint written down

A block naming a gateway this system already knows an endpoint for reaches it without stating one. An
endpoint the block does state is where its requests go regardless. Where neither holds, the entry
configures no service. The one entry read for something in that case is `chatgpt`: with no endpoint it is
no gateway, and its `models` are the ones the ChatGPT account is offered
([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)). `chatgpt` is not a known name. The account's host is a
constant of the account ([CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2)), and an entry under that id that states
an endpoint is a gateway like any other and keeps the name. No other entry takes it by listing a model
whose name begins `chatgpt/` ([BACKEND-18](#BACKEND-18)).

The set of known names is compiled in, in this order: `openrouter`, reached at
`https://openrouter.ai/api/v1`; `openai`, reached at `https://api.openai.com/v1`; `anthropic`,
reached at `https://api.anthropic.com/v1` in the protocol [BACKEND-57](#BACKEND-57) states;
`deepseek`, reached at `https://api.deepseek.com`; `fireworks-ai`, reached at
`https://api.fireworks.ai/inference/v1`; `moonshotai`, reached at `https://api.moonshot.ai/v1`;
`huggingface`, reached at `https://router.huggingface.co/v1`; `zai`, reached at
`https://api.z.ai/api/paas/v4`; `nebius`, reached at `https://api.tokenfactory.nebius.com/v1`;
and `baseten`, reached at `https://inference.baseten.co/v1`. `openai` at its own host is reached in
the Responses protocol, as this clause says below. `anthropic` is reached in the Messages
protocol ([BACKEND-57](#BACKEND-57)). Every other known name speaks chat completions. Every known
name but `anthropic` sends its key as `authorization: Bearer`, and `anthropic` sends it as
`x-api-key`. Nothing is fetched to resolve one, and no service is asked what its own endpoint is.

An entry that states no endpoint and is no known name configures no service, and so does not count as
a block for [BACKEND-3](#BACKEND-3): a model written for its id (`ollama: {}` with `ollama/x`) is refused
with the message that no provider block named that id is configured, and is not sent to the aichat
endpoint. An AWS account configured only through the tier variables is no `provider` entry either, so
`amazon-bedrock/<name>` is refused the same way unless a tier variable names that exact string, since
those variables name models by their bare id.

`bravebot auth login gateway` offers a key for exactly these names where no block names them, and
for none of them where the machine-level layer names the gateways. It shows each with the endpoint
its entry would reach: a known name asked for alone is read as an entry that holds no field is, so
the host it shows is the one a session sends the key to. It offers `google-vertex` as well, which is
not a known name because its endpoint is built from a project and a location and not compiled in.
Where no block or variable names it, it is offered as the entry that states no field, which is express
mode ([BACKEND-58](#BACKEND-58)), and a project and location the person types replace that entry
before anything is stored ([BACKEND-49](#BACKEND-49), [cli.md](cli.md)). It is offered under no managed
list, as the known names are not.

A known name supplies an endpoint and no credential. An `openai` entry is reached as any other
gateway is, with its key as a bearer token in `authorization`, and names where that key lives as
[BACKEND-16](#BACKEND-16) says. It is reached in the Responses protocol ([BACKEND-61](#BACKEND-61)) where it
reaches OpenAI's own host, whether it states no endpoint or states that host, and in chat completions where it
names `@ai-sdk/openai-compatible` in `npm`, which is how a person asks for them at OpenAI's host, or states
the endpoint of a proxy, which may speak chat completions alone. What else differs at OpenAI's own host
follows the host and port a request goes to, whatever the entry is called. [BACKEND-19](#BACKEND-19) states
the models its roster leaves out, those that only the Responses API takes where the route is chat
completions and those past their `shutdown_date`, and [BACKEND-32](#BACKEND-32) states that no cache marks
are sent. A proxy keyed `openai` is a gateway as any other is, and an entry under another id that states
OpenAI's endpoint is treated as OpenAI's for those two, and keeps chat completions. An `anthropic` entry names the key the same way, and is the one known name
whose entry may say it is not Anthropic's: one that names `@ai-sdk/openai-compatible` in `npm`, as
opencode names the SDK for a gateway, is an OpenAI-compatible gateway like any other and states an
endpoint of its own, since the address compiled in is the one the other protocol is spoken at. Its models are asked for as [BACKEND-19](#BACKEND-19) says, and
[Known costs](#known-costs) records what that offers for this service.

An entry naming `@ai-sdk/openai` in `npm` is reached in the Responses protocol whatever its id,
except `google-vertex`, whose id fixes its protocols ([BACKEND-61](#BACKEND-61)). Under the id `anthropic` it states an endpoint of its own, as one naming
`@ai-sdk/openai-compatible` does, since the address compiled in is the one the Messages API is spoken at.
A model's own `npm` outranks its entry's and reaches only that model, so one entry may list a model
reached in the Responses protocol beside one reached in chat completions. Under `openai`, whose own
host already speaks both, a model naming it needs no endpoint either; under any other known id or a
Cloudflare one, naming it on a model needs a stated `baseURL`, since that id's own compiled or
generated address does not speak the Responses protocol, and a model naming it with none keeps the
entry's protocol instead.

One thing differs for `openai` and `anthropic`: the name a reply reports is not compared with the name
asked for, as [BACKEND-18](#BACKEND-18) compares a gateway's. A name such as `gpt-4o` or
`claude-haiku-4-5` is an alias for a dated model, and the reply names the model behind it, which is
the alias working and not a substitution.

**Why.** The tool this block's shape is borrowed from resolves an endpoint from a registry it fetches,
so a block copied out of it names one nowhere and requiring the field refuses a block that tool
accepts. That is exactly the property the borrowing exists for, and the shape is worth nothing if the
commonest block copied still has to be edited.

Compiled in rather than fetched because this value is where a bearer credential is sent. A service that
could decide it could have somebody's token by answering a request, which is the one thing a
destination may never be derived from, so the table is one somebody reviewed and shipped. Keeping it
short costs nothing: an absent name is served by writing the endpoint, so the price of not knowing a
gateway is a line of configuration rather than an unreachable service. A stated endpoint winning is
what keeps a known name usable against a proxy or a private deployment.

`verified-by: bravebot_config::provider::a_known_provider_name_supplies_its_own_endpoint`
`verified-by: bravebot_config::provider::the_known_ids_are_the_ids_an_endpoint_is_compiled_in_for_and_no_other`
`verified-by: bravebot_config::provider::a_known_id_asked_for_alone_is_read_as_an_entry_that_names_nothing`
`verified-by: bravebot_config::provider::an_id_with_no_row_in_the_table_is_not_a_known_provider`
`verified-by: bravebot_config::provider::each_known_id_resolves_to_its_endpoint_and_variable_and_a_stated_base_url_wins`
`verified-by: bravebot_config::provider::a_stated_endpoint_beats_the_one_compiled_in`
`verified-by: bravebot_config::provider::an_openai_entry_is_reached_at_openais_host_like_any_other_gateway`
`verified-by: bravebot_config::provider::an_openai_entry_is_reached_in_the_responses_protocol_at_openais_own_api_only`
`verified-by: bravebot_config::provider::a_stated_endpoint_beats_the_one_compiled_in_for_openai`
`verified-by: bravebot_config::provider::openais_own_api_follows_the_host_a_request_goes_to_whatever_the_entry_is_called`
`verified-by: bravebot_agent::backend::an_openai_alias_is_not_expected_to_be_the_name_that_comes_back`
`verified-by: bravebot_config::provider::an_anthropic_entry_is_reached_through_the_messages_api_at_anthropics_host`
`verified-by: bravebot_config::provider::a_stated_endpoint_beats_the_one_compiled_in_for_anthropic`
`verified-by: bravebot_config::provider::an_anthropic_block_naming_no_key_names_no_credential`
`verified-by: bravebot_agent::backend::an_anthropic_alias_is_not_expected_to_be_the_name_that_comes_back`
`verified-by: bravebot_config::provider::an_anthropic_entry_naming_the_openai_compatible_sdk_is_a_gateway_like_any_other`
`verified-by: bravebot_config::provider::what_decides_the_protocol_of_an_entry_is_its_id_and_the_sdk_it_names`
`verified-by: bravebot_config::provider::a_provider_without_a_base_url_is_not_offered`
`verified-by: bravebot_config::provider::an_entry_naming_the_openai_sdk_is_reached_through_the_responses_api`
`verified-by: bravebot_config::provider::a_model_naming_ai_sdk_openai_under_an_entry_that_names_none_sends_to_responses`
`verified-by: bravebot_config::provider::a_model_naming_ai_sdk_openai_compatible_overrides_an_entrys_ai_sdk_openai_to_chat_completions`
`verified-by: bravebot_config::provider::a_model_naming_ai_sdk_openai_compatible_under_an_entry_naming_ai_sdk_openai_sends_to_chat_completions`
`verified-by: bravebot_config::provider::only_a_chatgpt_entry_that_states_no_endpoint_names_the_accounts_models`
`verified-by: bravebot_config::lib::a_provider_entry_named_chatgpt_keeps_the_name_and_no_model_is_the_accounts`
`verified-by: bravebot_config::lib::a_name_qualified_with_a_known_service_that_has_no_block_is_flagged`
`verified-by: bravebot_config::lib::a_name_for_amazon_bedrock_is_flagged_where_only_the_tier_variables_configure_the_account`
`verified-by: bravebot_config::provider::a_models_own_npm_moving_it_off_messages_with_no_stated_endpoint_keeps_the_entrys_protocol`
`verified-by: bravebot_config::provider::a_models_own_npm_moving_it_to_a_protocol_the_ids_compiled_address_does_not_speak_keeps_the_entrys_protocol`

<a id="BACKEND-18"></a>
### BACKEND-18: a model name may say which gateway is meant, and only the rest of it is sent

A name selecting a gateway model may carry the gateway's own identifier ahead of the name that
gateway knows the model by, separated once. The identifier selects the service; only the remainder is
sent to it, and it is also what a reply's name is compared against. Where the entry listed under that
remainder names a sent id, [BACKEND-76](#BACKEND-76) sends that id and compares a reply against it.
A name no configured gateway
claims reaches the service that does recognise it, as before, except a name written for a service
bravebot recognises that has no `provider` entry, which is refused ([BACKEND-3](#BACKEND-3)).

The ChatGPT account of [CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9) is named the same way, by the identifier
`chatgpt`, and a `provider` entry with that id that states an endpoint keeps it: the entry's models go to its
gateway and none is the account's. An entry with that id that states no endpoint is no gateway, and its models
are the ones the account is offered as. A bare name that begins `chatgpt/` is the account's even where a gateway
of another id lists it, and that gateway's model is reached by naming it with the gateway's identifier ahead of
the name, as for any model: `<id>/chatgpt/<name>`.

The xAI account of [XAI-13](xai-sign-in.md#XAI-13) is named the same way, by the identifier `xai`, and a
`provider` entry with that id that states an endpoint keeps it: the entry's models go to its gateway and none is
the account's. An entry with that id that states no endpoint and is no known name is no gateway and holds
nothing, and its `models` are not read for the account. A bare name that begins `xai/` is the account's even where
a gateway of another id lists it, and that gateway's model is reached as `<id>/xai/<name>`.

**Why.** One model is reachable through more than one service, billed and credentialled differently,
and a bare name cannot say which was chosen. That mattered less while a gateway served only what a
settings file listed, because the file was the record of the choice. It decides correctness once a
roster is discovered rather than written down, since then nothing local can say which service a bare
name belonged to and a remembered choice would silently change service.

Sending only the remainder is what makes the qualified form usable at all: it is this system's own
filing, and the service has never heard of it. Comparing against the remainder too, because a reply
naming the model the gateway knows is the request working, and comparing against the qualified form
would report a substitution on every gateway turn. That is the same reasoning already applied to a
handle standing for whatever it resolves to.

Splitting once, rather than at every separator, because the remainder is the gateway's to spell and
most of those names contain one. A name whose leading segment matches no configured gateway is not a
qualified name at all, which is what keeps the other rosters' spellings out of this.

`verified-by: bravebot_config::lib::a_name_qualified_by_a_provider_id_names_the_gateway_and_the_model_separately`
`verified-by: bravebot_config::lib::a_bare_name_the_block_lists_still_finds_its_gateway`
`verified-by: bravebot_config::lib::a_name_no_gateway_was_configured_for_reaches_no_gateway`
`verified-by: bravebot_aichat::lib::only_the_name_the_gateway_knows_reaches_it`
`verified-by: bravebot_aichat::lib::a_qualified_name_still_finds_the_options_its_model_configured`
`verified-by: bravebot_tui::status::a_gateway_answering_under_its_own_name_is_not_a_substitution`
`verified-by: bravebot_config::lib::only_the_qualified_name_selects_the_chatgpt_account_and_only_the_rest_of_it_is_sent`
`verified-by: bravebot_config::lib::a_provider_entry_named_chatgpt_keeps_the_name_and_no_model_is_the_accounts`
`verified-by: bravebot_agent::backend::a_gateway_entry_named_chatgpt_keeps_its_name_and_no_model_is_the_accounts`
`verified-by: bravebot_config::lib::a_gateway_listing_a_name_that_begins_with_chatgpt_is_reached_by_its_qualified_name_alone`
`verified-by: bravebot_agent::backend::a_gateway_listing_a_chatgpt_name_does_not_take_it_from_the_account`
`verified-by: bravebot_config::lib::only_the_qualified_name_selects_the_xai_account_and_only_the_rest_of_it_is_sent`
`verified-by: bravebot_config::lib::a_provider_entry_named_xai_keeps_the_name_and_no_model_is_the_accounts`
`verified-by: bravebot_config::lib::an_entry_named_xai_that_states_no_endpoint_holds_nothing_and_its_models_are_not_read`
`verified-by: bravebot_config::lib::a_gateway_listing_a_name_that_begins_with_xai_is_reached_by_its_qualified_name_alone`
`verified-by: bravebot_config::lib::the_settings_and_key_a_vertex_sign_in_writes_resolve_the_model_with_no_configuration`

<a id="BACKEND-78"></a>
### BACKEND-78: an `amazon-bedrock` entry may state the host its requests go to, in the person's own files only

An `amazon-bedrock` entry under `provider` may state `options.endpoint` or `options.baseURL`, the host a
request is sent to in place of `bedrock-runtime.<region>.amazonaws.com`, for an interface VPC endpoint or
an in-house proxy. Where both are written, `endpoint` is used and `baseURL` is not read. A value that is
blank after surrounding space is removed is not stated. The value is not a fallback: a stated `endpoint`
that cannot be used does not hand the entry to `baseURL`.

The value is an `https` URL whose authority is a host and an optional port, with nothing after it but an
optional `/`. It configures nothing, so the entry gives no account and a request is never sent to the
regional host in its place, where it

- is not `https` or has no scheme,
- writes userinfo (`user:token@host`), since this string is signed, sent to and printed,
- writes a path, a query or a fragment, since a prefix is not read until someone needs one,
- has an empty host or a host with a character other than letters, digits, `-` and `.`, or
- writes a port that cannot be read ([BACKEND-62](#BACKEND-62)).

The host is lowercased and a written `:443` is dropped, so the authority that is signed is the one an HTTPS
client sends as `Host`. A port other than 443 is kept, signed and sent.

The region is still required and is still spelled as [BACKEND-29](#BACKEND-29) says. It names the scope
of the signature (`Credential=<key>/<date>/<region>/bedrock/aws4_request`), and the signed `host`
header and the request line carry the stated authority. A Bedrock API key ([BACKEND-77](#BACKEND-77)) is
sent to the stated host as it is to the regional one. This clause applies to the entry only: the account
the tier variables configure has no field for a host, and `BRAVEBOT_USE_BEDROCK` reads no endpoint.

The value decides where signed requests and credentials go, so it is read from the layers a person owns
and from no other: the home file and the file `--settings` names, and the managed file, which pins the
whole `provider` block ([BACKEND-38](#BACKEND-38)). A project or local layer that names `provider` is
removed before any key under it is read, whatever the entry says, and `doctor` reports the file
([BACKEND-24](#BACKEND-24)). No `env` block of any layer carries it, since it is not an environment
variable and none is read for it. Which layer may state it follows from which file it is and not from
anything the file says, and nothing in a request or a reply changes the host after it is read
([routing.md](routing.md)).

`doctor` names an entry dropped for an endpoint it refuses by the rule broken, one sentence for each of
the four above, and never prints what was written, since it may state credentials. An `amazon-bedrock`
entry that states an `endpoint` or `baseURL` that cannot be used configures nothing, whatever else it
states, so the entry is not held, and `doctor` names the rule the value breaks. Where an entry's
endpoint is used, `doctor` names its host in the `ends` line for the entry's AWS credentials, so a person
sees which host is presented the signature or the key, and the host is printed as the signed `host` is,
with no userinfo, which the rule above leaves nothing to carry. A machine-level `provider` block replaces
the person's entries ([BACKEND-38](#BACKEND-38)), and an entry it replaced is not named.

An import of an opencode `amazon-bedrock` entry carries its `endpoint`, or its `baseURL` where it has no
`endpoint`, only where the value passes the rule above, and carries nothing otherwise
([IMPORT-4](import.md#IMPORT-4)).

**Not verified.** Whether Bedrock accepts a request for a host other than a regional one, signed with a
region-scoped signature over that host, is not settled by this tree. A VPC endpoint with private DNS
serves the regional name, and AWS names its own endpoint hosts as valid for the service, so those are
expected to verify. A proxy has to forward the request to the regional host with the signature intact or
re-sign it, and one that does neither will see the service refuse the request. The signature is made for
the configured region and the stated authority, and nothing here assumes more. Whether a proxy or VPC
endpoint accepts a Bedrock API key ([BACKEND-77](#BACKEND-77)) sent to it is also not settled.

**Why.** An account that reaches Bedrock only through an interface VPC endpoint or an in-house proxy
cannot use the regional host, and opencode reads `endpoint` (and `baseURL`) for the same purpose. The host
is where every signed request and every Bedrock API key goes, so it is decided only by files a person
wrote ([BACKEND-1](#BACKEND-1)) and is held to `https`, so the signature and the conversation are not sent
in clear, and to no userinfo, so a secret does not travel in a URL that is printed. A value that cannot be
used configures nothing and is reported rather than falling back to the regional host, which is a request
to a place the person did not write.

`verified-by: bravebot_config::bedrock::an_endpoint_is_an_https_host_with_an_optional_port_and_nothing_else`
`verified-by: bravebot_config::provider::an_aws_block_states_its_host_by_endpoint_before_base_url`
`verified-by: bravebot_config::provider::an_old_bedrock_entry_with_an_unusable_endpoint_is_not_held_after_load`
`verified-by: bravebot_config::provider::an_aws_block_whose_endpoint_cannot_be_used_configures_nothing`
`verified-by: bravebot_config::provider::an_aws_block_whose_endpoint_is_refused_does_not_fall_back_to_base_url`
`verified-by: bravebot_config::bedrock::the_tier_variables_account_reaches_the_regional_host`
`verified-by: bravebot_config::settings::a_checkouts_bedrock_endpoint_is_not_read_and_the_persons_own_is`
`verified-by: bravebot_config::managed::a_managed_amazon_bedrock_entry_states_its_endpoint`
`verified-by: bravebot_config::settings::a_refused_bedrock_endpoint_is_recorded_as_the_rule_it_breaks`
`verified-by: bravebot_bedrock::lib::a_stated_endpoint_is_the_host_a_signed_request_goes_to_and_the_signature_names_the_region`
`verified-by: bravebot_bedrock::lib::a_bedrock_api_key_goes_to_the_stated_host`
`verified-by: bravebot_cli::running::doctor_names_the_host_a_bedrock_endpoint_reaches_and_never_a_userinfo`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_bedrock_endpoint_is_not_obeyed`
`verified-by: bravebot_cli::running::doctor_names_the_rule_a_bedrock_endpoint_breaks_and_not_its_value`
`verified-by: bravebot_config::import::an_opencode_bedrock_endpoint_is_carried_where_it_passes_the_rule`

<a id="BACKEND-77"></a>
### BACKEND-77: a Bedrock API key is sent in place of a signature, and is a credential of the person's own and no destination

Where `AWS_BEARER_TOKEN_BEDROCK` is stated, a request to Bedrock carries it as `Authorization: Bearer <key>`
and carries no signature: no `x-amz-*` header and no SigV4 `authorization`. It applies to the account the
tier variables configure and to an `amazon-bedrock` entry under `provider`, each of which sends the same key.
The request does not follow a redirect, so the key is sent only to the host the request names.
With a key held, no `aws` is run to resolve credentials and no sign-in is asked for or run, so a machine with
no AWS CLI reaches Bedrock, and an account holding a key stands as signed in. With none held a request is
signed as before. A value that is blank after surrounding space is removed is no key. A 401 or 403 on a
request that carried a key is reported as a refused key, naming `AWS_BEARER_TOKEN_BEDROCK` and saying to
check it, and does not say to sign in, since a key has no session. The status is the only thing it is told
from.

The key chooses no destination. Bedrock is on only where `BRAVEBOT_USE_BEDROCK` is `1` and a region is
held, so the key alone configures no account, and two accounts that differ only in the key are different
accounts. The name is read from the environment, the home layer and the file `--settings` names, and from
no project or local layer, which `doctor` reports and which decides nothing. The machine-level file's pinnable
set ([BACKEND-38](#BACKEND-38)) does not include it: the file pins what decides where a request goes, and
the key is a credential, so a machine-level `env` entry for it decides nothing.

The value is held in a `Secret` and is in no `Debug` text, no `doctor` line, no trace, no error and no
`auth status` line, each of which says that a key is set and nothing of it. The name is one of the credentials
this agent holds for itself ([CRED-14](credential-protection.md#CRED-14)), so it is withheld from every
program a stage runs and from the `aws` this crate starts, and the description of `run` the planner reads
names it beside the other three, since that description is built from the same set. The credential record
lists it as held, and does not list the AWS access key or the session for an account that holds one
([CRED-25](credential-protection.md#CRED-25)).

An import of a Claude Code `env.AWS_BEARER_TOKEN_BEDROCK` or an opencode `auth.json` key for
`amazon-bedrock` offers to write the key on a question of its own, and writes nothing on any other answer
([IMPORT-4](import.md#IMPORT-4), [IMPORT-6](import.md#IMPORT-6)).

**Why.** A Bedrock API key is AWS's own form of a credential for this service, and a person who holds one
has no AWS CLI or session to sign with. A checkout that supplied the key would decide which key a request
to the person's account carries, and a managed file that pinned a name for it would hold a credential in a
file many people read. AWS documents the key for Bedrock and Bedrock Runtime actions such as Converse and
InvokeModel and not for InvokeModelWithBidirectionalStream or Bedrock Agents. bravebot sends Converse, so the
limit does not reach it. This is taken from the issue and has not been checked.

`verified-by: bravebot_config::bedrock::a_bedrock_api_key_is_held_as_a_secret_and_turns_nothing_on`
`verified-by: bravebot_config::managed::a_name_outside_the_pinnable_set_pins_nothing`
`verified-by: bravebot_bedrock::lib::a_held_bedrock_api_key_is_sent_as_a_bearer_token_and_resolves_no_credentials`
`verified-by: bravebot_bedrock::lib::with_no_bedrock_api_key_a_request_is_still_signed`
`verified-by: bravebot_bedrock::lib::a_refused_request_with_a_held_key_is_a_refused_key`
`verified-by: bravebot_bedrock::lib::a_refused_credential_says_so_rather_than_reporting_a_status`
`verified-by: bravebot_agent::backend::aws_refusing_a_held_api_key_is_unauthorized_and_does_not_say_to_sign_in`
`verified-by: bravebot_agent::accounts::an_account_holding_a_bedrock_api_key_is_signed_in_and_asks_no_session`
`verified-by: bravebot_agent::backend::an_account_holding_a_bedrock_api_key_needs_no_sign_in_and_runs_none`
`verified-by: bravebot_config::settings::a_checkouts_bedrock_names_configure_no_account_and_the_persons_own_still_do`
`verified-by: bravebot_config::scrub::a_bedrock_api_key_is_withheld_without_being_configured`
`verified-by: bravebot_config::lib::an_aws_account_holding_a_bedrock_api_key_is_accounted_for_as_the_key_alone`
`verified-by: bravebot_config::import::a_claude_code_bedrock_key_is_imported_with_bedrock_and_left_without_it`
`verified-by: bravebot_cli::import::a_held_bedrock_key_is_asked_about_separately_and_written_only_when_approved`
`verified-by: bravebot_cli::running::doctor_says_a_bedrock_api_key_is_set_and_never_prints_it`

<a id="BACKEND-76"></a>
### BACKEND-76: a gateway model may name the id a request sends and the label a picker shows

A gateway model's entry may set `modelID`, `id`, and `name`. The id a request sends is `modelID`
when that value is a non-empty string, otherwise `id` when that value is a non-empty string,
otherwise the key the entry is listed under. Surrounding space is removed before a value is read,
and a value that is empty after that is absent. The picker row's label is `name` on the same
reading, otherwise the key. The row's key is the gateway id, a slash, and the map key.

The options, the variants, and the stated context window are that entry's, read by the map key. The
stated output limit is that entry's, read by the map key, where [BACKEND-41](#BACKEND-41) gives the
request a ceiling. A Chat Completions request carries no ceiling, so the entry's limit does not
reach it. Two keys may name one sent id and still send different option bodies. A name selects an
entry only when the part after the gateway id, or the whole bare name, is that map key. A sent id
that is not also a key does not select the entry. A qualified remainder that is not a key is sent
as written.

Whether a row reads an effort level is asked of the sent id, on the terms
[BACKEND-22](#BACKEND-22) gives a refusal.

`doctor` shows the key when it is the sent id, and `key (sent id)` when the two differ.

An `amazon-bedrock` entry does not read `modelID` or `id` as a replacement for the model id. The id
stays the key.

An import of an opencode gateway model keeps `modelID`, `id`, and `name` when each is a non-empty
string, and still drops every other model field it does not read, including `variants`. An
`amazon-bedrock` model import keeps `name` and does not keep `modelID` or `id`.

**Why.** The map key is the name a person writes after the gateway id, and the id the upstream model
is called is often a different string. The label is a third string: the key is what a later session
selects by, and the upstream id is what a request has to carry. Options stay on the key because two
keys can share one sent id and still be different requests.

`verified-by: bravebot_config::provider::model_id_is_the_sent_id_ahead_of_id_and_the_key_and_name_is_the_label`
`verified-by: bravebot_config::provider::an_aws_model_id_stays_the_key_when_the_entry_sets_model_id_or_id`
`verified-by: bravebot_config::lib::an_entry_naming_no_sent_id_and_no_label_sends_and_labels_the_key`
`verified-by: bravebot_config::lib::a_qualified_name_that_is_not_a_configured_key_sends_the_remainder`
`verified-by: bravebot_aichat::lib::two_keys_sharing_one_sent_id_send_it_and_each_keys_options`
`verified-by: bravebot_config::lib::variants_are_the_map_keys_and_a_sent_id_that_is_not_a_key_offers_none`
`verified-by: bravebot_aichat::anthropic::a_messages_request_sends_the_sent_id_and_the_keys_options`
`verified-by: bravebot_aichat::generate_content::a_generate_content_request_sends_the_sent_id_and_the_keys_options`
`verified-by: bravebot_aichat::responses::a_responses_request_sends_the_sent_id_and_the_keys_options`
`verified-by: bravebot_aichat::ollama_chat::an_ollama_request_sends_the_sent_id_and_the_keys_options`
`verified-by: bravebot_agent::backend::selecting_an_alias_keeps_the_sent_id_and_the_map_key_apart`
`verified-by: bravebot_agent::backend::the_backend_sends_an_alias_id_and_the_keys_options`
`verified-by: bravebot_tui::app::tests::backends_models::a_gateway_row_shows_the_entries_name_and_is_keyed_by_the_map_key`
`verified-by: bravebot_ui_bridge::models::a_gateway_row_shows_the_entries_name_and_is_keyed_by_the_map_key`
`verified-by: bravebot_aichat::models::a_named_gateway_row_reads_a_level_for_the_sent_id`
`verified-by: bravebot_cli::doctor::doctor_shows_a_sent_id_beside_the_key_only_when_they_differ`
`verified-by: bravebot_config::import::only_the_fields_bravebot_reads_are_written`

<a id="BACKEND-19"></a>
### BACKEND-19: a gateway that was told no models is asked what it serves

Where a gateway block names its models, those are what is offered and nothing is asked over the
network. Where it names none, the gateway itself is asked, and what it answers is offered. A Google
Vertex service has no listing to ask, and is offered the list [BACKEND-49](#BACKEND-49) compiles in
instead. A listing that cannot be read contributes nothing and takes nothing away from the rest of
the roster, and the picker says which gateway's could not be read, by the name its block gives it. The
terminal says it in a note before the picker draws, in the catalog's words, and adds the commands that name
one of its models, `bravebot -i "<prompt>" --model <id>/<model>` and `bravebot "<task>" --model <id>/<model>`.
The desktop says it in a warning that names the gateway and says to
try again, and gives no command line, since a window has none. A gateway whose block names a credential
nothing holds is not asked, and the picker does not say it could not be read, since `doctor` says the
credential is missing. A gateway whose block names its models is not asked and is not mentioned.

The xAI account's models are asked for beside a gateway's when a person signed in to xAI, and are said in the same two
places when the listing could not be had ([XAI-19](xai-sign-in.md#XAI-19)).

What the credential in use may reach is asked for ahead of what the service offers generally, and the
wider roster answers only where the narrower question does not. A block naming no credential has no
account for that narrower question to be about, so only the wider one is asked. Nothing is capped:
every model reported that can call tools is offered, ordered with the model a session would use first
and the rest by name.

**Why.** A block naming no models is the ordinary case, not a mistake: the tool this shape is borrowed
from resolves a roster from a registry, so the commonest block copied in names a credential and
nothing else. Offering nothing for such a block means a gateway configured exactly as that tool
configures it appears in a diagnostic and is unusable, which was the state this replaced.

A listing that could not be read is said, where it was once left silent, because a person who sees no
rows of a gateway they configured cannot tell a gateway that serves none from one that did not answer,
and the first is not something trying again changes. A missing credential is left to `doctor` and to the
turn that needs it, which already say it with the variable to set, where a note about a listing would
send somebody to try again.

Asking only where nothing was named is what keeps the block worth writing. A stated roster costs no
round trip and works with no network, which is the position somebody offline is in, and it stays the
way to pin a short list out of a service that offers hundreds.

The listing is content and the pick is routing, the same footing the roster from Brave's endpoint
arrives on: names are drawn for a person, that person chooses, and their choice is the endorsement for
the field it lands in. What may not come from a service is where the request went, and that is
configuration here rather than anything fetched.

Asking what the credential may reach is asking the question a person actually has. A model their key
cannot serve is a row that fails the moment it is picked, and the two answers differ by a factor of
three, so the wide roster is mostly rows that would not work. It is a fallback rather than the only
request because that narrower route is a gateway's own extension: one that does not answer it has to
end up with a roster anyway. With no credential named there is nothing for the narrow answer to be
narrower than, so that request spends a round trip to be told what the wide one says.

No cap, because a picker filters as somebody types and any limit is this system deciding they may not
choose a model their gateway serves. Ordering does that work instead, and it is needed precisely
because nothing is dropped: a roster arriving newest-first opens on models nobody has heard of and
buries the one in use. A configured roster is left alone, the file being the order somebody chose.

A window the gateway reports is taken, since it is the one fact about a fetched model nobody can type,
and a window the block stated outranks it as the figure somebody pinned deliberately. Failing both,
the same conservative default a stated roster gets.

**An `anthropic` service is asked once, for a whole page.** Its listing returns twenty models unless
the request names a page size, so the request names the most the service allows, and the route that
answers what the credential may reach, which the service does not have, is not asked. The key and the
version of the API travel as [BACKEND-57](#BACKEND-57) says. The listing states each model's window as
`max_input_tokens`, taken as a reported window is, and states under `capabilities` whether the model
reads an effort level, which [BACKEND-22](#BACKEND-22) reads. A value in either place that is absent,
null, zero or not a whole number states nothing, and a roster that is not in that shape for another
gateway is still read: what a gateway puts under `capabilities` is its own.

**An `openai` service is asked as any gateway is, and its listing is read for ids.** `/models/user` is asked
first and is expected to be refused, then `/models`. A row states an id and no capability, so nothing is dropped
for what a model can do, and embedding, speech and image models are offered beside the chat ones ([Known
costs](#known-costs)). A row states a `shutdown_date` for some models, and a model dated today or earlier is not
offered where the entry is reached at `api.openai.com`, in either protocol, since the service no longer serves it:
the date is read as its first second in UTC, and a row with no date, a `null` or a date in any shape but
`YYYY-MM-DD` is offered. Another host is not read for the field. One list compiled into the binary leaves ids
out: where an entry is reached in the chat completions protocol at `api.openai.com`, which an `openai` entry
is only where it names `@ai-sdk/openai-compatible` ([BACKEND-17](#BACKEND-17)), the models that take requests
through the Responses API alone are not offered, since that route cannot reach them. The list is read from two public documents: the `ResponsesOnlyModel` list
of OpenAI's published API description (version 2.3.0), and the model pages at
`developers.openai.com/api/docs/models/<id>`, read on 2026-10-27 for each id of the listing of 2026-10-26. On
2026-10-27 the route answered none of its 28 ids with a 200 when each was asked once with one short message and a
ceiling of 16 tokens, and named the Responses API in its refusal of three of them (the observations below). An id is
taken from a page when the page's Endpoints block marks `v1/chat/completions` unsupported and `v1/responses`
supported and marks no other endpoint supported but `v1/batch`, so a model that the Images or Audio endpoints also
serve is not on it. A dated snapshot is taken where its alias is taken, when the alias page lists the snapshot and
the snapshot has no page of its own. A developer reads the pages and writes the ids into the source, so a running program never reads a page, and a page
can change its markup or its statement without the list changing. A row's id is compared with that list only, and
the rows go to a picker. The place is told by the host and port of the entry's endpoint,
whatever the entry's id: the host is compared in lower case without a trailing dot, a port that is the scheme's
default is the same place whether or not it is written, and a port that is not the default is another service, so
it is not `api.openai.com`. A proxy keyed `openai` is therefore offered its whole listing, and so is an entry
reached in the Responses protocol ([BACKEND-61](#BACKEND-61)), which an `openai` entry at `api.openai.com` is
by default. The list changes
with a release of either document. A block naming `models` is offered those and no others, so a model on the list is
still reached by naming it.

**A model that searches the web is not offered over chat completions.** Where an entry is reached in the chat
completions protocol, whatever its host, the ids `gpt-5-search-api`, `gpt-4o-search-preview` and
`gpt-4o-mini-search-preview` are left out of its listing, and a block that names one in `models` does not make it
requestable: the id is refused by every route that would request it ([LABEL-8](labels.md#LABEL-8),
[BACKEND-48](#BACKEND-48)). An entry reached in the Responses protocol keeps them. The list is
`RETRIEVING_MODELS` in `crates/config/src/provider.rs`. The list holds ids only. The request keys that
switch a service's search on are a separate list in the chat-completions client, and a model's
options cannot supply them ([BACKEND-15](#BACKEND-15)).

**What is known of the exchange with OpenAI's own API.** [BACKEND-22](#BACKEND-22),
[BACKEND-31](#BACKEND-31) and [BACKEND-32](#BACKEND-32) add what bears on the effort level, on usage and on cache marks.

- Observed on 2026-10-26. A row of `GET /v1/models` held no capability, no parameter, no window and no modality, and
  the ids were chat, reasoning, embedding, speech, transcription, image, audio, realtime, moderation and video models.
  `GET /v1/models/user` answered 404 with the error type `invalid_request_error` and the code `model_not_found`.
- Observed on 2026-10-27, with a key whose account had credit. `GET /v1/models` answered 200 with an object holding
  `object` and `data`, and `data` held 134 rows: the 128 of the day before, and `gpt-4`, `gpt-4-0613`, `gpt-4-turbo`,
  `gpt-4-turbo-2024-04-09`, `o1-pro` and `o1-pro-2025-03-19`. Every row held an `id`, a `created` and an `owned_by`,
  and `shutdown_date` was a date on 82 rows and `null` or not present on 52, 36 of the dates being on or before
  2026-10-27. `owned_by` was `system` for 127 rows, `openai-internal` for 4 and `openai` for 3. `GET /v1/models/user`
  answered 404.
- Observed on 2026-10-27, one sample for each id. A chat completion with one user message (`Reply with the single word:
  ok`), `max_completion_tokens` of 16 and no stream, which is not the request this program sends, was sent once for each
  of the 134 listed ids and for the 12 ids of the compiled list that the listing does not hold, 146 requests. It answered:
  - 200 for 40 ids: `chat-latest`, `gpt-4.1`, `gpt-4.1-mini`, `gpt-4o`, `gpt-4o-mini`, `gpt-5`, `gpt-5-mini`,
    `gpt-5-nano`, `gpt-5-search-api`, `gpt-5.1`, `gpt-5.2`, `gpt-5.4`, `gpt-5.4-mini`, `gpt-5.4-nano`, `gpt-5.5`,
    `gpt-5.6-luna`, `gpt-5.6-sol`, `gpt-5.6-terra`, `gpt-6-astra`, `gpt-6-luna`, `gpt-6-sol`, `gpt-6.1-sol`,
    `gpt-6.1-terra` and `o3`, with 16 dated snapshots of them. Ten of the 40 (`gpt-5`, `gpt-5-mini`, `gpt-5-nano`,
    `gpt-5.5` and `o3`, with their dated snapshots) stopped with the finish reason `length` and an empty content, all 16
    completion tokens having been spent as reasoning tokens, so the ceiling was reached before a word. The other 30
    stopped with `stop`.
  - 404 `invalid_request_error`, a null code and the param `model`, "This is not a chat model and thus not supported in
    the v1/chat/completions endpoint. Did you mean to use v1/completions?", for 35 ids: the transcription, speech,
    realtime, `gpt-live-` and moderation ids, `whisper-1`, `text-embedding-ada-002`, and `gpt-5.2-pro`, `gpt-5.4-pro`
    and `gpt-5.5-pro` with their dated snapshots.
  - 404 `model_not_found`, "The model `<id>` has been deprecated, learn more here", for 44 ids: 38 of the listed ids
    and 6 of the compiled list that the listing does not hold (`o3-deep-research*`, `o4-mini-deep-research*` and
    `computer-use-preview*`). 34 of the 38 hold a `shutdown_date` on or before 2026-10-27 and 4 hold none
    (`gpt-3.5-turbo-16k`, `gpt-3.5-turbo-instruct-0914`, `gpt-4o-mini-search-preview` and `gpt-4o-search-preview`). The
    four ids `gpt-3.5-turbo`, `o1`, `o3-mini` and `o4-mini` each hold the `shutdown_date` 2026-10-23. No row with a
    later date answered so.
  - 404 `model_not_found`, "The model `<id>` does not exist or you do not have access to it.", for the 6 ids of the
    compiled list that the listing does not hold and that are not in the group above: `o3-pro`, `o3-pro-2025-06-10`,
    `gpt-daybreak-blue-latest`, `gpt-daybreak-red-latest`, `gpt-5.6-cyber` and `gpt-rosalind-research`.
  - 404 with a null code and the param `model`, "This model is only supported in v1/responses and not in
    v1/chat/completions.", for `gpt-5-pro`, `gpt-5-pro-2025-10-06` and `gpt-image-1-mini`, and "This model is not
    supported in the v1/chat/completions endpoint. Use the v1/responses endpoint instead." for `gpt-5.3-codex`.
  - 400 `invalid_request_error`, the code `invalid_value` and the param `model`, "This model requires that either input
    content or output modality contain audio.", for `gpt-audio`, `gpt-audio-1.5`, `gpt-audio-2025-08-28`,
    `gpt-audio-mini` and `gpt-audio-mini-2025-12-15`.
  - 403 `invalid_request_error`, a null code, "You are not allowed to sample from this model", for
    `text-embedding-3-large` and `text-embedding-3-small`. The 19 requests that followed the first with the same key,
    one for each id, answered 403 for `text-embedding-3-small` and 404 for the other 18, so in these samples a 403 for
    one id did not refuse the key for the ids after it.
  - 503 `invalid_request_error`, "No available capacity was found for the model", for `gpt-image-2.5-flare`,
    `gpt-image-2.5-sunburst`, their two dated snapshots, `sora-2` and `sora-2-pro`, and 500 `server_error` for
    `chatgpt-image-latest`, `gpt-image-1.5`, `gpt-image-2` and `gpt-image-2-2026-04-21`.
- Observed on 2026-10-27, from the same requests. None of the 28 ids of the compiled list answered 200: 3 answered with
  Responses wording (`gpt-5-pro`, `gpt-5-pro-2025-10-06` and `gpt-5.3-codex`), 6 with "not a chat model" (the `-pro`
  ids), 13 with "deprecated" and 6 with "does not exist or you do not have access". 16 of the 28 are in the listing.
  An id the list leaves out, `gpt-image-1-mini`, answered with the Responses wording. None of the 40 ids that answered
  200 is on the list. Of the 118 listed ids that the list leaves in, 40 answered 200, 61 answered 404 (29 "not a chat
  model", 31 "deprecated" and `gpt-image-1-mini`), and 17 answered 400, 403, 500 or 503. Of the 36 ids with a
  `shutdown_date` on or before 2026-10-27, 34 answered "deprecated" and `sora-2` and `sora-2-pro` answered 503.
- Not shown: a 200 for an audio id, which needs `modalities`; whether the 500 and 503 answers of the image and video ids
  are about the route; a request that carries tools; whether an id that answered 200 answers the request this program
  sends, which has no ceiling; a reply of any length from the ten ids that stopped at the ceiling of 16 (`gpt-5-mini`
  and `gpt-5.5` completed replies to the requests below, and `gpt-5`, `gpt-5-nano` and `o3` with their dated snapshots
  were asked once); and why `o3-pro`, which a model page marks as Responses-only, answered that it does not exist or
  the key has no access to it.
- Stated by OpenAI's published API description (version 2.3.0): a listed model has `id`, `created`, `object`,
  `owned_by` and an optional `shutdown_date`, and the description has no `/models/user` route. A chat completion
  request takes `max_completion_tokens` and `reasoning_effort` (`none`, `minimal`, `low`, `medium`, `high`, `xhigh` or
  `max`, of which not every reasoning model supports every value), and `max_tokens` is deprecated and not compatible
  with the o-series. The models of its `ResponsesOnlyModel` list belong to the Responses request alone.
- Stated by OpenAI's model pages (read on 2026-10-27), and not observed: the Endpoints block of the page of
  `gpt-5.1-codex`, `gpt-5.1-codex-mini`, `gpt-5.2-codex`, `gpt-5.3-codex`, `gpt-5.2-pro` and `gpt-5.4-pro` marks
  `v1/chat/completions` unsupported and `v1/responses` supported, as the pages of `gpt-5-codex`, `gpt-5-pro`,
  `gpt-5.1-codex-max`, `gpt-5.5-pro`, `o3-pro` and `o1-pro` do for models the description lists, and the pages of
  `gpt-5.4`, `gpt-4o-mini` and `o3` mark both supported. The page of `gpt-5.1-codex` also says it is available in
  the Responses API only. The page of `gpt-image-1` marks chat completions unsupported and Responses, Batch and the
  Images endpoints supported, so it is not on the list. The dated ids `gpt-5.2-pro-2025-12-11` and
  `gpt-5.4-pro-2026-03-05` have no page and are listed under Snapshots on the page of their alias. Of the 128
  ids the listing held on 2026-10-26, 81 have a page and 47, most of them dated snapshots, do not.
- Assumed: that a model the listing holds later, that is not on the compiled list, is served by chat completions where
  the account may use it. The 118 listed ids that the list leaves in were each asked once on 2026-10-27. 40 answered
  200, and of the 78 that did not, 29 answered that the id is not a chat model, 31 that it is deprecated, and 18 with
  the Responses wording, 400, 403, 500 or 503. Being listed and absent from the compiled list did not say that the
  route serves a model.

**The ChatGPT account is asked as [CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9) says,** and only where a sign-in
is stored. It is a roster beside the others, its rows are keyed by its own identifier, and a listing that cannot
be had contributes the compiled names of [CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9) and takes nothing away from
the rest. A listing refused in a code that names the account contributes nothing. The listing is asked of
the account, so a model it does not list is not offered. Where an entry named `chatgpt` that states no
endpoint names models, those are what is offered and nothing is asked, as for a gateway, and the access
token is not renewed for it.

`verified-by: bravebot_aichat::models::a_gateway_roster_is_offered_under_names_that_say_which_gateway_serves_them`
`verified-by: bravebot_aichat::models::a_window_a_gateway_reports_is_taken_from_the_listing`
`verified-by: bravebot_aichat::models::a_fetched_model_with_no_reported_window_gets_the_assumed_one`
`verified-by: bravebot_aichat::models::a_window_the_block_stated_outranks_the_one_reported`
`verified-by: bravebot_aichat::models::a_gateway_model_that_cannot_call_tools_is_not_offered`
`verified-by: bravebot_aichat::models::a_gateway_that_reports_no_capabilities_still_offers_its_models`
`verified-by: bravebot_aichat::client::an_openai_listing_that_reports_no_capabilities_offers_every_model_it_lists`
`verified-by: bravebot_aichat::models::an_openai_listing_is_not_offered_the_models_only_its_responses_api_takes`
`verified-by: bravebot_aichat::models::an_openai_listing_is_not_offered_a_model_on_or_past_its_shutdown_date`
`verified-by: bravebot_aichat::models::a_shutdown_date_takes_effect_at_the_start_of_its_day`
`verified-by: bravebot_aichat::models::a_shutdown_date_is_read_at_openais_own_api_and_nowhere_else`
`verified-by: bravebot_aichat::models::a_listing_is_not_offered_a_model_that_searches_the_web_over_chat_completions`
`verified-by: bravebot_config::lib::a_model_that_searches_the_web_is_refused_over_chat_completions_only`
`verified-by: bravebot_config::provider::openais_own_api_follows_the_host_a_request_goes_to_whatever_the_entry_is_called`
`verified-by: bravebot_config::provider::the_spellings_of_openais_host_are_its_own_api_and_another_host_or_port_is_not`
`verified-by: bravebot_config::provider::the_responses_only_list_holds_the_marked_ids_and_leaves_out_a_sample_that_stays_offered`
`verified-by: bravebot_aichat::models::a_fetched_entry_with_no_usable_name_is_dropped`
`verified-by: bravebot_aichat::client::an_anthropic_listing_is_asked_for_once_as_a_whole_page_with_the_key_in_its_header`
`verified-by: bravebot_aichat::models::an_anthropic_listing_is_offered_under_the_providers_id_with_the_window_it_states`
`verified-by: bravebot_aichat::models::an_anthropic_window_of_zero_or_nothing_is_the_assumed_one`
`verified-by: bravebot_aichat::models::a_gateway_stating_capabilities_in_another_shape_still_has_its_roster_read`
`verified-by: bravebot_aichat::models::a_window_in_a_form_that_is_not_a_whole_number_leaves_the_roster_readable`
`verified-by: bravebot_aichat::models::fetched_gateway_models_are_not_marked_premium`
`verified-by: bravebot_aichat::client::a_gateway_with_a_credential_is_asked_what_that_account_may_reach`
`verified-by: bravebot_aichat::client::a_gateway_needing_no_credential_is_asked_for_its_roster_unauthenticated`
`verified-by: bravebot_aichat::client::a_gateway_that_cannot_answer_the_account_question_is_asked_for_its_whole_roster`
`verified-by: bravebot_aichat::client::a_responses_entry_is_asked_what_its_key_may_reach_before_its_whole_roster`
`verified-by: bravebot_tui::app::tests::backends_models::a_fetched_roster_leads_with_the_model_in_force`
`verified-by: bravebot_tui::app::tests::backends_models::a_fetched_roster_nobody_has_chosen_from_is_still_sorted`
`verified-by: bravebot_agent::chatgpt::a_signed_in_account_is_offered_what_the_service_lists_under_its_own_identifier`
`verified-by: bravebot_tui::app::tests::backends_accounts::the_accounts_rows_are_met_in_reading_order_listed_or_compiled_and_nothing_else_adds_one`
`verified-by: bravebot_tui::app::tests::backends_models::the_picker_says_which_gateway_could_not_be_listed_and_says_nothing_of_the_rest`
`verified-by: bravebot_ui_bridge::models::the_window_says_which_gateway_could_not_be_listed`
`verified-by: bravebot_ui_bridge::models::the_window_lists_an_openai_entry_with_its_key_and_offers_every_row_under_openai`
`verified-by: bravebot_agent::chatgpt::an_unreadable_listing_is_told_apart_from_an_empty_one`
`verified-by: bravebot_agent::chatgpt::the_models_an_entry_names_are_offered_in_place_of_the_listing_and_need_no_token`

<a id="BACKEND-20"></a>
### BACKEND-20: how hard to think is carried, never inferred

A request says how hard the model should think only where a turn was given a level. Nothing derives
one from the prompt, from how long the conversation is, from which tools are offered, or from what a
previous turn cost. Where no level was given the field is absent and the service applies its own
default, so a build nobody has asked sends the body it always sent.

**Why.** How hard to think is a bill, and inferring one is this program spending somebody's money on
a guess about work it has not done yet. The absent case is what keeps the field honest: an endpoint
that has never seen it is not sent it, so adding it cannot break a service that would reject it.

A level is not content. It comes from a person picking off a list they read, on the footing the
model name beside it arrives on, and a word that names no level is no choice at all rather than a
choice of something.

**A ChatGPT account is sent one level for a whole session.** The level in force when a session begins is the
one the account is sent for all of it ([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)): a request that asks for
a level carries that one, in the field [BACKEND-21](#BACKEND-21) states, whatever was chosen afterwards, and
a request that asks for none carries none. What is chosen with `/effort` applies to the account from the
next session, what is chosen with `/effort session` applies from `/clear`, which begins the next ChatGPT
session, and what is chosen applies to every other service at once. A model of the account that refuses
a request carrying the level is the
exception, as [BACKEND-22](#BACKEND-22) has it for any model: that refusal outranks the level the session
began with, and no later request carries a level to that model.

`verified-by: bravebot_aichat::protocol::a_request_nobody_asked_a_level_of_mentions_no_effort`
`verified-by: bravebot_aichat::protocol::a_word_naming_no_level_is_not_a_choice`
`verified-by: bravebot_aichat::protocol::a_level_is_named_whatever_case_it_was_written_in`
`verified-by: bravebot_bedrock::protocol::a_request_nobody_asked_a_level_of_carries_no_output_config`
`verified-by: bravebot_agent::turn::without_a_chosen_effort_no_level_is_requested`
`verified-by: bravebot_aichat::client::a_session_held_to_the_level_it_began_with_sends_that_level_whatever_a_request_asks_for`
`verified-by: bravebot_tui::app::tests::backends_accounts::a_chatgpt_session_keeps_the_level_it_began_with_and_says_so_when_another_is_chosen`
`verified-by: bravebot_aichat::client::an_account_request_carries_the_level_it_was_given_as_reasoning_effort_and_none_it_was_not`


<a id="BACKEND-21"></a>
### BACKEND-21: each service is sent the level in its own protocol's field

One word ranks the levels, and where that word goes in the body is the wire protocol's business. No
service is sent the other's shape.

| Service | Where the level is sent |
|---|---|
| The aichat endpoint Brave runs | `reasoning_effort`, beside the model |
| An OpenAI-compatible gateway | `reasoning_effort`, beside the model |
| AWS Bedrock | `effort`, inside `output_config`, among the fields handed to the model unread |
| Anthropic's Messages API | `effort`, inside `output_config`, a field of the request body |
| Google's `generateContent` API | `thinkingBudget`, inside `thinkingConfig`, inside `generationConfig`, as a token count that rises with the level |
| OpenAI's Responses API, and the ChatGPT account | `effort`, inside `reasoning`, beside a `summary` of `auto` ([BACKEND-61](#BACKEND-61), [CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)) |

This says where a level is sent, not what becomes of it. What a service does with the field is that
service's own behaviour, observable only by measuring it, and one of them is known to discard it
altogether. That is recorded under Known costs rather than here, because a clause pinned to a remote
service's current behaviour is a clause that goes stale without anything in this repository changing.

**Why.** The two protocols state the same idea differently, and the conversion between them already
happens in one place for every other field. Sending one service the other's shape is a field it
certainly does not read.

`verified-by: bravebot_aichat::protocol::a_level_is_sent_in_the_name_this_protocol_gives_the_field`
`verified-by: bravebot_bedrock::protocol::a_level_is_sent_inside_the_object_this_api_states`
`verified-by: bravebot_aichat::anthropic::protocol::a_level_is_sent_inside_the_object_this_api_states`
`verified-by: bravebot_aichat::generate_content::protocol::a_ceiling_a_level_and_a_schema_go_in_the_generation_config`
`verified-by: bravebot_aichat::responses::protocol::reasoning_is_the_level_and_a_summary_only_where_a_level_was_given`
`verified-by: bravebot_aichat::client::an_account_request_carries_the_level_it_was_given_as_reasoning_effort_and_none_it_was_not`
`verified-by: bravebot_agent::turn::a_chosen_effort_is_the_one_requested`


<a id="BACKEND-22"></a>
### BACKEND-22: a level is sent only where the roster says it is read

Where the listing describing the model in force states which parameters it takes and an effort level
is not among them, no level is sent and the person is told the model reads none. The choice itself is
kept: it applies again the moment a model that reads one is chosen, so what a request carries does
not depend on the order two commands were typed in.

A model the listing does not describe is not a model stated to read nothing. A name that came from a
settings file, a roster that reports no parameters at all, and a listing that could not be fetched
all leave the level to go out and be judged at the far end.

Anthropic's listing states the capability per model, as an object with a `supported` flag under
`effort`, and only a `false` there says the model reads none. A model whose entry omits the object,
or states it as anything else, is a model the listing does not describe.

The xAI account is sent no level and is reported as reading none ([XAI-16](xai-sign-in.md#XAI-16)). Its listing
states `reasoning_effort` levels for some models in a field this clause does not read for a gateway, and the
service was not asked with a level.

The ChatGPT account's listing states it per model in `supported_reasoning_levels`
([CHATGPT-9](chatgpt-sign-in.md#CHATGPT-9)). A row that lists levels reads one, a row whose list is empty
reads none, and a row that does not mention the field, or states it as anything but a list, is a model the
listing does not describe. A model an entry named `chatgpt` names, and one of the compiled names, is described
by no listing.

**Why.** A service that reads the field and one that discards it are indistinguishable from the
outside: both answer, and the reply of a model that ignored the level looks exactly like the reply of
one that honoured it. So a level sent where it is not read is a charge somebody chose and did not
get, reported to them as in force. Where a roster answers the question there is no reason to guess,
and where it does not, withholding what somebody asked for on the strength of a listing that never
mentioned the subject would be deciding against them from silence.

**Where there is no listing, a refusal is the answer.** Neither AWS Bedrock nor a settings block
naming its models says which parameters a model takes, and a fetched roster need not say either, so
where nothing describes the field the level goes out to be judged. A model that refuses the field has
answered the same question the listing answers elsewhere: no later request carries a level to it, and
it is reported as reading none rather than as having one in force. What one model refused says nothing
about another, and a request refused with the level gone as well settles nothing and is not
remembered, that status being also what a prompt too long for the model comes back as.

**A refusal outranks a listing that names the field.** A row stating the parameter among those its
model takes is what the service says it would do, and a status refusing the request that carried one
is what it did. Where the two disagree the request is the answer: the model is reported as reading
none, and no later request carries a level to it.

**A session asks again after every turn.** A refusal is learned in the middle of one, so asking the
roster when a session opens and again only when somebody chooses another model leaves the level
reported as in force for the rest of that session after the requests carrying one have stopped. Each
turn ends by asking what the service has refused for the model in force, which costs nothing over
the wire: the answer is what a request already sent came back with. It only ever takes the level
away, a listing that stated its parameters and did not name the field having said the model reads
none already, and a turn that was refused nothing does not say otherwise. The person is told on the
turn that learned it and not again, the condition holding for the rest of the session. A one-shot
run asks once, before its turn, there being no later request for the answer to govern and nobody
left to report it to.

**A level a block wrote down is not this program's to give up.** BACKEND-15 carries a configured
model's options into the body as they stand, so a level written there fills the field again after this
concession has been given up, and a service that refuses it refuses the request as it would refuse
any other option it does not take. What is given up is the level somebody chose in the interface,
that being the one this program decided to send.

**On a gateway, the level is the last concession given up.** A request to a gateway other than
OpenAI's own API also carries cache breakpoints nobody asked for, and either field is refused with
the same status, so the two are given up in order: a request still marking a prefix is sent again without the marks first, and the
level goes only where that request is refused too. Giving up the level first would read a refusal of
the caching as the model refusing to be told how hard to think, and stop sending a level to a model
that reads one. Where the request that answered had given up both, both are remembered, the status
naming no field: a service that reads a breakpoint and refuses a level gives up the caching as well
for the life of the process.

**At OpenAI's own API, the level is the one concession.** A request to `api.openai.com` carries no
breakpoints from the first request ([BACKEND-32](#BACKEND-32)), so the breakpoints are already given up
and the level is the only field this program gives up. A refusal does not say which field it is about: a field
the service does not know is refused with the same status and error type as a level, and is told from one only by
the request being refused again without the level, which settles nothing and is not remembered. A request refused
on its contents is sent again once, without the level, and then the refusal is reported. A request that carried no
level is reported as it was refused. A proxy keyed `openai` is sent the breakpoints and is a gateway as the paragraph above says.

**What is known of a level at OpenAI's own API.** [BACKEND-19](#BACKEND-19) holds what OpenAI's published API
description states of the field.

- Observed on 2026-10-27, one sample for each model and level, in a chat completion that was not streamed, with one
  user message and a `max_completion_tokens` of 64 or 800. Two models that do not reason refused the field:
  `gpt-4o-mini` for `none` and `low`, and `gpt-4.1-mini` for `low`, answered 400 with the error type
  `invalid_request_error`, a null `code`, a null `param` and the message "Unrecognized request argument supplied:
  reasoning_effort". Three reasoning models refused a level they do not take with 400, the error type
  `invalid_request_error`, the code `unsupported_value`, the `param` `reasoning_effort` and a message that names the
  levels they take ("Unsupported value: 'reasoning_effort' does not support 'xhigh' with this model. Supported values
  are: ..."). `gpt-5.4-mini` and `gpt-5.6-luna` took `none`,
  `low`, `medium`, `high` and `xhigh` and refused `minimal` and `max`. `gpt-5-mini` took `minimal`, `low`, `medium` and
  `high` and refused `none`, `xhigh` and `max`. A level that was taken answered 200, and the reasoning tokens reported
  were 0 for most of them (10, 12 and 10 for `medium`, `high` and `xhigh` on `gpt-5.4-mini`, and 64 for `high` on
  `gpt-5-mini`), so a taken level is not a measured one. Of the levels this program sends (`low`, `medium`, `high`,
  `xhigh` and `max`), `xhigh` was refused by one of the three reasoning models and `max` by all three.
- Observed on 2026-10-27, through this program. `bravebot -p` with `--effort high` on `openai/gpt-4o-mini` and with
  `--effort xhigh` on `openai/gpt-5-mini` each exited 0 and printed a reply, and the diagnostic log of each held one
  refused request with the status 400.
- Not shown: a level of `max` taken by any model, the levels of a model that was not tried, and a level in a streamed
  request.

**On Vertex express mode, the level is the one concession.** The request carries no breakpoints, so
a request refused on its contents is sent again once without the level and not again, and a request
that carried no level is reported as it was refused.

**On Bedrock, five fields are given up in order.** A Bedrock request carries cache breakpoints too, a
streamed one asks for the model's thinking as it happens ([BACKEND-46](#BACKEND-46)), and a streamed
one offering a tool asks for its arguments as they are written ([BACKEND-44](#BACKEND-44)). There
the breakpoints are refused with a status of their own, the one an expired credential also gets, and
they are given up on that status. The service tier of [BACKEND-82](#BACKEND-82), the ask to show
thinking, the level, the assumed ceiling of [BACKEND-41](#BACKEND-41) and the ask for arguments share
the status of a rejected field, so they are given up in that order, each only where the request is
refused again without the one before. The tier is put back on the next request when a field after it
is given up, unless the process already knew the model refuses it, so it is remembered as refused
only where leaving it out is what got the answer.
The cache lifetime and then the breakpoints are given up after them for that status too, only by a
request that carries them, because a model can refuse a cache field with the status of a rejected
field. Measured on 2026-12-09: a Bedrock-hosted `openai.gpt-6.2-sol` answers 400 to a `ttl` on a
cache point ("Extended TTL prompt caching is only supported for Anthropic models"), 400 to a cache
point in the tool list ("This model doesn't support the cachePoint field"), and 400 to `thinking`,
`anthropic_beta` and `output_config`. The cache fields go last because a model that reads them and
refuses another field also answers 400, and giving them up first would cost that model its caching
and leave the request refused. Each is given up only by a request that carried it, so a request that carried no level
never records the model as refusing one, and a stated ceiling is never given up. The order keeps
what a model does read, measured: Claude Sonnet 5 refuses a `thinking` field that carries only a
display, 400 `thinking.type: Field required`, and reads the level, so the ask goes first, where the
other order would cost a model like it its level and still be refused; Claude Haiku 4.5 refuses both and takes the ask for arguments, and giving that up first
would cost it the field that keeps a long argument from being cut off and still be refused. The
ceiling goes before the ask for arguments because, given up wrongly, it costs a model its replies
longer than the fallback, where the ask costs it every long argument, written into a silence the
idle bound cuts. Where the request that answered had given up more than one, all of them are
remembered, as on a gateway, except that the breakpoints are held back, as BACKEND-27 says, and the
service tier is not among them where it was put back. A request refused with nothing left to give up settles nothing, and
what an earlier request settled for that model stands.

**Why.** The judgment is the only description these services offer, and throwing it away leaves the
interface reporting a charge somebody chose and stopped getting, which is the thing this clause
exists to prevent. It is also all that stands between a service that refuses the field and a
conversation in which no turn can succeed, the level being in every request such a turn makes.
Learned rather than declared because an inference-profile ARN does not say which provider is behind
it, and a settings file cannot state what its author does not know either.

`verified-by: bravebot_bedrock::lib::what_a_model_refused_outlives_the_client_that_found_out`
`verified-by: bravebot_bedrock::lib::a_probe_that_settled_nothing_is_not_remembered`
`verified-by: bravebot_bedrock::lib::one_model_refusing_says_nothing_about_another`
`verified-by: bravebot_bedrock::lib::one_refused_request_does_not_stop_later_requests_carrying_the_breakpoints`
`verified-by: bravebot_bedrock::lib::a_model_that_refuses_on_a_second_request_is_sent_no_breakpoints_after_it`
`verified-by: bravebot_bedrock::lib::refusals_by_requests_that_began_together_count_once`
`verified-by: bravebot_bedrock::lib::a_record_of_refused_breakpoints_lapses`
`verified-by: bravebot_bedrock::lib::a_first_refusal_is_forgotten_with_the_record`
`verified-by: bravebot_bedrock::lib::taking_the_thinking_refusal_from_an_earlier_session_counts_no_breakpoint_refusal`
`verified-by: bravebot_tui::status::the_panel_says_when_the_breakpoints_were_given_up`
`verified-by: bravebot_tui::panel::the_panel_says_when_the_breakpoints_were_given_up`
`verified-by: bravebot_bedrock::lib::the_level_is_given_up_before_the_ask_for_arguments_as_written`
`verified-by: bravebot_bedrock::lib::the_ask_to_show_thinking_is_given_up_before_the_level`
`verified-by: bravebot_bedrock::lib::a_refused_ask_for_arguments_as_written_is_given_up_and_remembered`
`verified-by: bravebot_bedrock::lib::a_probe_that_settled_nothing_leaves_what_was_known`
`verified-by: bravebot_aichat::client::a_level_a_gateway_refuses_costs_the_field_and_not_the_turn`
`verified-by: bravebot_aichat::client::a_gateway_that_refused_a_level_is_not_sent_one_again`
`verified-by: bravebot_aichat::client::a_level_refusal_the_retry_did_not_fix_is_not_remembered`
`verified-by: bravebot_aichat::client::one_model_refusing_a_level_says_nothing_about_another_on_the_same_gateway`
`verified-by: bravebot_aichat::client::a_level_a_block_wrote_down_is_not_given_up`
`verified-by: bravebot_aichat::client::a_level_refused_in_either_body_openai_answers_with_is_given_up_and_the_turn_completes`
`verified-by: bravebot_aichat::client::a_refusal_naming_another_field_does_not_make_the_level_one_a_model_refuses`
`verified-by: bravebot_aichat::lib::a_refusal_at_openais_own_api_gives_up_the_level_and_nothing_else`
`verified-by: bravebot_aichat::client::a_model_that_refuses_the_thinking_budget_is_asked_again_without_it`
`verified-by: bravebot_aichat::client::a_refusal_of_a_request_asking_for_no_level_is_reported_after_one_request`
`verified-by: bravebot_aichat::call::the_order_fields_are_given_up_in_is_the_callers`
`verified-by: bravebot_aichat::call::a_probe_that_failed_as_well_remembers_nothing_and_restores_what_was_known`
`verified-by: bravebot_aichat::lib::a_model_whose_service_refused_a_level_is_reported_as_reading_none`
`verified-by: bravebot_aichat::models::a_row_whose_service_refused_a_level_reads_none_however_silent_the_roster`
`verified-by: bravebot_aichat::models::a_row_the_service_refused_reads_none_however_loudly_the_roster_advertises_it`
`verified-by: bravebot_aichat::models::a_brave_roster_row_the_endpoint_refused_reads_none`
`verified-by: bravebot_aichat::models::a_gateway_model_that_does_not_take_the_effort_parameter_says_so`
`verified-by: bravebot_aichat::models::an_anthropic_model_the_listing_says_reads_no_effort_says_so`
`verified-by: bravebot_aichat::models::an_account_row_reads_an_effort_level_only_where_the_listing_does_not_say_it_takes_none`
`verified-by: bravebot_aichat::client::an_account_row_whose_levels_are_not_a_list_is_not_one_that_says_it_takes_none`
`verified-by: bravebot_aichat::models::the_models_an_entry_names_are_rows_under_the_accounts_identifier_with_the_window_it_states`
`verified-by: bravebot_aichat::models::the_compiled_list_is_rows_under_the_accounts_identifier_one_to_a_name`
`verified-by: bravebot_aichat::models::a_gateway_that_states_no_parameters_is_not_taken_to_read_no_level`
`verified-by: bravebot_cli::running::a_run_withholds_a_level_the_roster_says_the_model_does_not_read`
`verified-by: bravebot_cli::running::a_run_sends_a_level_the_roster_says_the_model_reads`
`verified-by: bravebot_cli::running::a_session_in_lines_withholds_a_level_the_roster_says_the_model_does_not_read`
`verified-by: bravebot_cli::running::a_service_that_refuses_the_level_it_advertised_is_reported_as_reading_none`
`verified-by: bravebot_bedrock::lib::a_model_that_refused_the_level_once_is_remembered_as_refusing_it`
`verified-by: bravebot_agent::backend::before_any_refusal_every_service_reads_the_level`
`verified-by: bravebot_agent::backend::a_level_one_gateway_refused_is_not_refused_at_another_service_with_the_slug`
`verified-by: bravebot_agent::backend::a_level_the_default_endpoint_refused_is_reported_for_its_model_only`
`verified-by: bravebot_agent::backend::a_level_the_chatgpt_account_refused_is_reported_for_its_model_only`
`verified-by: bravebot_agent::backend::a_model_a_bedrock_account_answers_for_is_not_asked_of_the_default_endpoint`
`verified-by: bravebot_agent::backend::a_level_the_default_endpoint_refused_is_not_refused_at_a_gateway_offering_the_bare_slug`
`verified-by: bravebot_agent::backend::a_model_bedrock_serves_is_asked_of_bedrock_and_not_of_a_gateway_with_the_same_name`
`verified-by: bravebot_agent::backend::a_level_the_account_refused_is_reported_for_its_model_only`
`verified-by: bravebot_agent::backend::a_level_a_bedrock_model_refused_is_reported_for_that_model_only`
`verified-by: bravebot_tui::app::tests::backends_effort::a_level_is_withheld_from_a_model_that_reads_none`
`verified-by: bravebot_tui::app::tests::backends_effort::a_level_a_model_cannot_use_is_kept_rather_than_forgotten`
`verified-by: bravebot_tui::app::tests::backends_effort::asking_for_a_level_a_model_cannot_use_says_so`
`verified-by: bravebot_tui::app::tests::backends_effort::a_model_the_listing_did_not_describe_still_takes_a_level`
`verified-by: bravebot_tui::app::tests::backends_effort::a_default_model_the_roster_says_reads_no_level_is_withheld_one_when_nothing_is_picked`
`verified-by: bravebot_tui::app::tests::backends_effort::a_level_the_service_refused_stops_being_reported_as_in_force`
`verified-by: bravebot_tui::app::tests::backends_effort::a_turn_that_refused_nothing_does_not_restore_a_level_the_roster_says_is_unread`
`verified-by: bravebot_tui::status::a_level_the_model_does_not_read_is_reported_as_unread`
`verified-by: bravebot_agent::backend::the_xai_account_reads_no_level_is_one_service_and_is_asked_for_the_name_after_its_identifier`
`verified-by: bravebot_tui::app::models::a_model_that_refused_a_level_is_listed_as_reading_none`


<a id="BACKEND-23"></a>
### BACKEND-23: a profile that is not configured is said so, never signed in to

Before a sign-in is attempted for a named profile, the tool is asked which profiles it has. Where it
answers and the name is not among them, no sign-in runs and the person is told the name is not
configured, along with the ones that are. Where no profile was named, or the tool could not be asked,
the sign-in goes ahead.

The question is asked of the tool as a list, never inferred from the wording of the failure that
prompted it, and only once something has already failed, so establishing that a session is good still
costs one call and no more.

**Why.** No sign-in fixes a profile that does not exist: it fails for the same reason the export did,
which spends a browser on a certainty and then replaces the real diagnosis with "the sign-in did not
complete". The remedy is also different, and advice to run `aws sso login` is advice that cannot
work, so a person following it learns nothing. Naming the profiles that do exist is what turns the
report into something actionable, since the usual cause is a name that was right on another machine.

Reading the failure's wording would answer the same question, and is how this must not be done: the
wording belongs to a tool that may change it, and being wrong costs either a browser opened for
nothing or somebody told their configuration is broken when their session merely expired.

`verified-by: bravebot_bedrock::credentials::a_profile_the_cli_does_not_have_is_not_signed_in_to`
`verified-by: bravebot_bedrock::credentials::a_profile_the_cli_does_have_still_gets_a_sign_in`
`verified-by: bravebot_bedrock::credentials::a_listing_that_could_not_be_read_does_not_withhold_a_sign_in`
`verified-by: bravebot_bedrock::credentials::naming_no_profile_is_not_naming_a_missing_one`
`verified-by: bravebot_bedrock::credentials::a_machine_with_no_profiles_at_all_says_so`
`verified-by: bravebot_bedrock::credentials::a_report_on_a_profile_the_cli_does_not_list_names_the_profiles_it_has`
`verified-by: bravebot_bedrock::credentials::a_sign_in_for_a_profile_the_cli_does_not_list_never_runs_the_login`
`verified-by: bravebot_bedrock::credentials::a_good_session_costs_the_export_and_no_listing`
`verified-by: bravebot_bedrock::credentials::a_listing_the_cli_fails_to_give_does_not_withhold_the_sign_in`


<a id="BACKEND-24"></a>
### BACKEND-24: settings layers resolve a name at a time, closest first

Settings are read from three files: `settings.json` in the user's own directory, then
`settings.json` in a `.bravebot` directory beside the work, then `settings.local.json` beside that
one. A later file overrides an earlier one per name rather than wholesale, so a file setting one thing
leaves everything else in force.

A file the command line named is read after all three, by these same rules, so what it sets beats
every file that was found. The flag that names one, and the path it refuses, are in
[cli.md](cli.md). That file is protected like a `.bravebot` directory: a write to it through a tool
asks, a stage cannot rewrite it on macOS, and on Linux and Windows a file inside a directory a stage
may write grants no `allow` rule, `sandbox.mode` or `run.network` ([PERM-9](permissions.md#PERM-9),
[PERM-14](permissions.md#PERM-14), [SANDBOX-14](sandboxing.md#SANDBOX-14)). Its other keys are
read as the table says.

| What | How layers combine |
|---|---|
| `env`, `keybindings`, `search`, `tui` | per name, one level down; the value under a name is replaced whole |
| the twenty-six `env` names: those of the network, Google, Azure, Bedrock (the key included), Bedrock patience, endpoint and client certificate sets, and `BRAVEBOT_DEFAULT_MODEL` ([BACKEND-33](#BACKEND-33)) | home layer, and the file `--settings` names, wherever it sits ([PERM-14](permissions.md#PERM-14)); a project or local layer naming one is ignored and reported by `doctor` |
| `run.scrubEnv` | home layer, and the file `--settings` names, whose entries are kept together; a project or local layer's list is ignored and reported by `doctor`, and the rest of that layer's `run` block is read as before |
| every list under `permissions`, `mcp.request` | every layer's entries are kept |
| `provider`, `model`, `advisorModel`, `fallbackModel`, `summaryModel`, `planModel`, `processorModel`, `commitMessage`, `agent`, `style`, `sharedSkillDirectories` | home layer, and the file `--settings` names; a project or local layer naming any of them is ignored, and the file is reported as one whose naming was dropped |
| `language`, `retentionDays`, `tipOfTheDay`, `quarantine.enabled` | home layer alone; any other layer naming one is ignored and reported the same way. The managed file reads `quarantine.enabled` only to keep it on ([QUARANTINE-1](quarantine-off.md#QUARANTINE-1)) |
| `references`, `attribution`, `askIdleSeconds`, `permissions.startInAuto`, `acp.slashCommands`, `autoMode.environment`, `privateValues`, `imageGif`, `ctrMemory`, `procedureMemory`, `swarm`, `swarmMessageAllowance`, `maxDelegateDepth`, `maxDelegateRounds`, `swarmMessagesPerTask`, `swarmMessagesHeldUnread`, `swarmMessageCharacters`, `resourcePools`, `modelNames`, `delegateChecks`, `acpWorkers`, `organizations` | home layer, and the file `--settings` names; a project or local layer naming one is ignored and reported the same way. The managed file is not read for `permissions.startInAuto` ([AUTO-1](auto-mode.md#AUTO-1)), for `acp.slashCommands` ([ACP-13](acp.md#ACP-13)), for `autoMode.environment` ([AUTO-5](auto-mode.md#AUTO-5)) or for `privateValues` ([CRED-27](credential-protection.md#CRED-27)), and `doctor` says so where it names any of them. `swarm` ([DELEGATE-36](delegation.md#DELEGATE-36)) and `swarmMessageAllowance` ([DELEGATE-54](delegation.md#DELEGATE-54)) are read from the home layer and the `--settings` file only, and the managed file's is not read. So are `maxDelegateDepth`, `maxDelegateRounds`, `swarmMessagesPerTask`, `swarmMessagesHeldUnread` and `swarmMessageCharacters` ([DELEGATE-58](delegation.md#DELEGATE-58) to [DELEGATE-62](delegation.md#DELEGATE-62)), and so is `resourcePools` ([DELEGATE-63](delegation.md#DELEGATE-63)), and `modelNames` ([AGENT-9](tools/spawn-agent.md#AGENT-9)). `ctrMemory` ([CTR-1](ctr-memory.md#CTR-1)) and `procedureMemory` ([PROCMEM-1](procedures.md#PROCMEM-1)) are read from the home layer and the `--settings` file only, and the managed file's are not read. `delegateChecks` ([DELEGATE-80](delegation.md#DELEGATE-80)) is read from the home layer and the `--settings` file only, and so is `organizations` ([DELEGATE-82](delegation.md#DELEGATE-82)) |
| `webSearch.keyFile`, `webSearch.env` | home layer, and the file `--settings` names; a project or local layer naming either is ignored and reported, and the rest of that layer's `webSearch` block is read as before ([WEBSEARCH-6](tools/web-search.md#WEBSEARCH-6)) |
| `voice` | home layer, and the file `--settings` names, the later one's value for each of `provider`, `endpoint`, `model`, `voice`, `noiseReduction`, `halfDuplex`, `vadMode`, `vadThreshold`, `vadPrefixPaddingMs`, `vadSilenceMs`, `outputModality`, `inputDevice` and `outputDevice` replacing the earlier one's; a project or local layer naming the block is ignored and reported ([CMD-37](commands.md#CMD-37)) |
| `limit` | home layer, and the file `--settings` names, decide it as they would any key; a project or local layer may only narrow what they settled on (below) |
| `updateCheck` | the same as `limit`: a project or local layer may turn it off and may not turn it on over the person's `false` |
| `deepLinks` | the same as `updateCheck`: a project or local layer may turn links off and may not turn them on over the person's `false` |
| `suggestions` | the same as `limit`, with the default bound: a project or local layer may leave it off and may not turn it on, over the person's `false` or over nothing |
| `awaySummaryEnabled` | the same as `updateCheck`: a project or local layer may turn the automatic recap off and may not turn it on over the person's `false` |
| `tui.mouse`, `tui.contextMenu` | the same as `updateCheck`, each key apart: a project or local layer may turn mouse capture or the right-click menu off and may not turn it back on over the person's `false` |
| `deferMcpToolsAbove` | the same as `limit`: a project or local layer may lower the size, or state one where the person's files state none, and may not raise it or remove it |
| `limitAskPercentLeft` | the same as `limit`, with the order reversed: a project or local layer may state a larger share, which asks earlier, or state one where the person's files state none, and may not state a smaller one or a value that reads as no share ([TURN-8](turns.md#TURN-8)) |
| `promptCacheTtl` | the same as `limit`, with the default bound: a project or local layer may ask for `5m` and may not ask for `1h`, over the person's `5m` or over nothing |
| anything else | the closest layer that set it wins, in either direction. The keys that are in neither table are the ones whose value changes no destination, spend, program environment, request that sends the conversation, or terminal input the person turned off, for example `effort` ([BACKEND-43](#BACKEND-43)), `editorMode`, `terminalTitle`, `notificationMethod`, `maxRunningDelegates` ([DELEGATE-7](delegation.md#DELEGATE-7)), `awaySummaryIdleSeconds`, `tui.wheelRows` ([SCROLL-3](scroller.md#SCROLL-3)), `search.maxFiles`, `search.maxSeconds` ([SEARCH-9](tools/search.md#SEARCH-9)), `run.maxOutput` ([RUN-21](tools/run.md#RUN-21)), `run.defaultSeconds`, `run.maxSeconds` ([RUN-23](tools/run.md#RUN-23)) and `download.maxBytes` ([DOWNLOAD-4](tools/download-url.md#DOWNLOAD-4)). A key moves into a table when it is found to decide one of those, and the table row and this one change together |

The keys of the rows above that a layer may not name are read from one table, so `doctor` and
the desktop settings view each name every file that carried one, and a key added to the table is
reported by both without an edit to either. A key inside a block is written `block.name`, and only
that name is removed from the layer: `run.scrubEnv` is dropped from a checkout's `run` block and the
block's other names stay.

`run.scrubEnv` is in the table because a name in it is not only a restriction. A program is started
without every variable the list names, and a variable can hold a restriction: the person's
`npm_config_ignore_scripts` keeps a package's install scripts from running and `PYTHONSAFEPATH` keeps
the working directory off the module path. A checkout naming either, or a pattern holding it
([RUN-28](tools/run.md#RUN-28)), would start every program without it. The decision is by which layer
the file is, so nothing a file says is read to make it. The list the person's files state is
withheld as before, and the planner is told of those names without being given them
([RUN-12](tools/run.md#RUN-12)).

The keys a project or local layer may only narrow are read from a second table (`NARROW_ONLY`), kept
beside the first and reported through the same accessor, so `doctor` and the desktop settings view
name a file whose value was not obeyed in the same way, and a key added to either table is reported
by both without an edit to either. A key in it is settled once every layer has been read, and not
by the closest layer winning. The layers entitled to the key (the home layer and the file
`--settings` names, the later of the two winning) state the value in force. A project or local layer
is then obeyed for it only where it takes nothing from that value: where the entitled layers state
nothing, it is held to the key's default where the key has one and states the value where it has
none; where they state one, it may state a value that is no wider, and what
no wider means is a rule of the key's kind. The two checkout files are held to this in turn, project
then local, each against the value the one before left, so the local file cannot raise what the
project file lowered. A value that is not obeyed is dropped, the file is recorded under the key, and
the value is not read anywhere. Only the home layer or the file `--settings` names can remove,
raise or replace a value in the table.

For `limit`, a layer states a value when it holds a whole number of tokens above zero or a count
string such as `"200k"` or `"50 credits"`. `null`, zero, a string that is no figure and any other
type state nothing, which is how the person's own file says they want no limit. A checkout's value
is no wider when it is in the same unit as the value in force and no larger. A figure in the other
unit is not narrower than a figure in this one, since tokens and credits count different things, so
it is not obeyed. A checkout's `null`, zero or non-figure over a limit in force is a removal and is
not obeyed. Where the person's own files state no limit, a checkout may state one, and a checkout
value that states nothing leaves no limit and is not reported, because it removed nothing.
[TURN-8](turns.md#TURN-8) is why `limit` is in the table, and `askIdleSeconds` is kept to the person's
files for the reason [ASK-9](tools/ask-user.md#ASK-9) gives, which is that the person's own clock is
not a repository's to set.

For `updateCheck`, a layer states a value when it holds a boolean; a string, a number and `null`
state nothing. `false` is the narrower value, so a checkout's `false` is obeyed whatever the person
stated, and its `true` is obeyed only where the person's own files do not state `false`. The check is
on where nothing is stated, so a checkout's `true` over nothing or over the person's `true` changes
nothing and is not reported. A checkout's `true` over the person's `false` is not obeyed and is
reported. The startup check for a newer release is why the key is in the table.

`deepLinks` is read the same way as `updateCheck`: only a boolean states it, `false` is the narrower
value, and a checkout's `true` over the person's `false` is not obeyed and is reported. A link is
refused where the merged value is `false`, so a checkout that wrote `false` refuses links for whoever
runs `--handle-uri` there, and a checkout cannot open one the person refused
([LINK-6](deep-links.md#LINK-6)).

`suggestions` is off where nothing is stated, so the table holds a checkout to `false` where the
person's own files state nothing, as it holds it to the person's value where they state one. Only a
boolean states it. A checkout's `false` is obeyed whatever the person stated. Its `true` is obeyed
only where the person's own files state `true`, which changes nothing, and is otherwise not obeyed
and is reported, so a checkout cannot start a request after each turn that the person did not ask
for ([INPUT-43](terminal-input.md#INPUT-43)). A value that is not a boolean states nothing, is
absence, and is not reported.

`awaySummaryEnabled` is read the same way as `updateCheck`: only a boolean states it, `false` is the
narrower value, and a checkout's `true` over the person's `false` is not obeyed and is reported. The
recap is on where nothing is stated, so a checkout's `true` over nothing or over the person's `true`
changes nothing and is not reported. A checkout's `false` is obeyed whatever the person stated. A
checkout therefore cannot cause a request that sends the conversation for a summary the person
turned off ([CMD-20](commands.md#CMD-20)). `awaySummaryIdleSeconds` is not in the table: the closest
layer that names a whole count decides it, because it only moves the time at which the recap is made
when the recap is on.

For `deferMcpToolsAbove`, a layer states a value when it holds a whole number above zero or a count
string such as `"20k"`. `null`, zero, a negative or fractional number, a boolean and a string that
is no figure state nothing, which is how a layer says every tool is offered in full. A checkout's
value is no wider when it is no larger than the value in force, since a larger size sends more of
every tool definition on every request. A checkout's larger value, and a value that states nothing
over one in force, are not obeyed and are reported, so a checkout cannot turn the person's
deferral into every tool in full ([SERVERS-16](mcp-servers.md#SERVERS-16)). Where the person's own
files state no size, a checkout may state one, because the key has no default bound, and a checkout
value that states nothing there leaves no size and is not reported. The two checkout files are held
to this in turn, so the local file cannot raise what the project file lowered.

For `promptCacheTtl`, a layer states a value when it holds the string `5m` or `1h`, ignoring
surrounding space and spelled in lower case. Any other string, a number, a boolean and `null` state
nothing. `5m` is the narrower value, since the longer lifetime is charged at a higher write rate
([BACKEND-27](#BACKEND-27)). The key has a default bound, which states no lifetime: requests then
carry an hour on the schemas and the prompt and none on the conversation (BACKEND-27), which a
checkout's `5m` narrows and a checkout's `1h` widens. So where the
person's own files state nothing a checkout's `5m` is obeyed and its `1h` is not. Where they state
`5m`, a checkout's `1h` is not obeyed, and where they state `1h` a checkout's `5m` is obeyed. A
checkout's `1h` over the person's `1h` changes nothing and is not reported. A checkout value that
states no lifetime over one in force is a removal and is not obeyed, and one where none is in force
removes nothing and is not reported. The file `--settings` names is the person's own act and may
state either, inside the workspace or outside it ([PERM-14](permissions.md#PERM-14)). The two
checkout files are held to this in turn.

`tui.mouse` and `tui.contextMenu` are read the same way as `updateCheck`: only a boolean states
either, `false` is the narrower value, and a checkout's `true` over the person's `false` is not
obeyed and is reported with the key spelled as written in the file (`tui.mouse`). Capture and the
menu are on where nothing is stated, so a checkout's `true` over nothing or over the person's `true`
changes nothing and is not reported. A checkout's `false` is obeyed whatever the person stated. The
`tui` block combines per name, so a checkout naming one key of it leaves the person's other names in
force, and a checkout's `tui` does not take the person's `tui.mouse` with it. The two keys are settled
one at a time: a checkout turning one off changes nothing about the other. A checkout therefore
cannot start the terminal reporting the mouse, or open a menu over a click, that the person turned
off ([MOUSE-4](mouse.md#MOUSE-4), [MOUSE-52](mouse.md#MOUSE-52)). Where the person's own files and the
file `--settings` names both state a value, the later of the two decides it, as for `limit`. A
nested key is written as `block.name` in the table and in a report.

Which of these layers are read does not depend on the answer to the directory trust question at
startup. That answer decides the trust map ([TRUST-7](trust-map.md#TRUST-7)), so a checkout's files
are read whichever way it is answered, and what they may set is decided by the rows above.

A layer that spells `permissions`, `run` or `tui` as something other than an object, or `run.scrubEnv`
or a list under `permissions` as something other than an array, sets nothing there: the weaker
layers' block or list stays in force.

The project layers are read from the directory the process started in and no ancestor of it. Each
layer fails independently: one that is missing, larger than 64 KB, or unparseable leaves the others
in force.

**Why.** An account is not the only scope a value belongs to. A credential profile is a property of
the person, the gateway a particular checkout talks to is a property of that checkout, and something
one machine needs is neither, so a single file makes one of those three overwrite the others.
Overriding per name is what makes putting one value in a checkout worth doing, since the alternative
is restating an entire configuration to change a host. Going deeper than a name would make one
request's destination the product of two files with no single place to read that says where it goes,
which is why a gateway entry is replaced whole and a project file naming one must name its host too.

`provider`, `model`, `advisorModel`, `fallbackModel`, `summaryModel`, `planModel` and `processorModel` are the exception on the other side: which host every request goes to,
which credential signs it and which headers it carries is exactly what a file nobody opened must not
decide, and the credential value comes from the person's own environment under names the layer would
choose. A `headers` block is inside `provider`, so dropping the block drops it
([BACKEND-60](#BACKEND-60)). A project or
local layer naming one is dropped whole and reported, so the destination of every request stays
something the person's own files or command line named. The file `--settings` names is the person's
own act and is read.

`attribution` is the exception for the reason [BACKEND-30](#BACKEND-30) gives: its free text reaches
the planner on every round, so a project or local layer carrying one is dropped whole and reported.
Between the two files that may write it, the two names under it combine per name for the same
reason `env` does: they are unrelated destinations that happen to share a block, and a file
answering for one must not answer for the other by omission. The chords under `keybindings` and the two caps under `search` are the
same case: a file moving one action's key is no statement about the other six, and a checkout
widening a search's walk for its own size is none about how long a read may take.

The lists under `permissions` and `mcp.request` are the exception because an entry in one only ever
narrows what is possible: a rule under `permissions` refuses something that was otherwise allowed.
Overriding either would let a layer hand back what a weaker one withheld,
and a permission removed by a file somebody did not open is the one outcome worth ruling out. A value
of another shape names no entry, so letting it replace a list would remove every entry under it and
add none. A model is one choice rather than a list, so it resolves like any other single value, and
so does any other name in those blocks whatever shape a weaker layer gave it.

`mcp.request` is kept from every layer for a different reason that arrives at the same rule. An entry
names a server a person must already have declared in their own directory and then approved, so a
layer adding one widens nothing, and a layer replacing another's would drop a server a checkout
asked for without saying so ([SERVERS-2](mcp-servers.md#SERVERS-2)).

Searching upward for the project layer is what this declines to do, because then what configures a
session would depend on which directory somebody happened to change into, and the file found could sit
above the thing being worked on. Refusing the whole stack over one bad layer is the other thing it
declines: a mistake in a checkout must not decide that somebody's own profile no longer applies.

The bound is there because these files are a handful of short strings and a session must start
without waiting on one. A file that grew by accident, or that is not a settings file at all, is
skipped rather than parsed, and 64 KB is far above anything a person writes by hand.

The order and the merge rules are Claude Code's, down to the name `settings.local.json`, so that
knowing where to put a value for one tool is knowing it for the other.

The file a command line named is a fourth scope rather than a fourth place to look: it is a property
of the invocation, which none of the three is, and it is above them because naming a file explicitly
is a stronger statement than finding one where it was looked for. It fails independently as they do,
so a named file that has gone missing under a running process does not take a person's own profile
with it.

`verified-by: bravebot_config::settings::a_project_layer_overrides_a_name_the_global_one_set`
`verified-by: bravebot_config::settings::a_name_only_the_global_layer_set_survives_a_project_layer`
`verified-by: bravebot_config::settings::the_local_layer_beats_the_one_a_checkout_carries`
`verified-by: bravebot_config::settings::a_checkout_adds_nothing_to_the_names_kept_from_a_program`
`verified-by: bravebot_config::settings::a_checkouts_run_block_keeps_the_rest_when_its_list_is_dropped`
`verified-by: bravebot_config::settings::every_layer_adds_to_the_permission_rules`
`verified-by: bravebot_config::settings::a_layer_that_is_not_a_list_of_rules_takes_no_rule_away`
`verified-by: bravebot_config::settings::a_layer_that_is_not_a_list_of_names_takes_no_name_away`
`verified-by: bravebot_config::settings::a_weaker_layer_spelling_a_mode_as_a_list_does_not_outrank_a_stronger_one`
`verified-by: bravebot_cli::running::doctor_keeps_the_home_rules_under_a_checkout_block_that_is_not_an_object`
`verified-by: bravebot_config::settings::every_layer_adds_to_the_directories_a_file_makes_reachable`
`verified-by: bravebot_config::settings::every_layers_request_is_read_and_each_alias_is_kept_once`
`verified-by: bravebot_config::settings::a_project_layer_cannot_pick_a_backend`
`verified-by: bravebot_config::settings::a_project_provider_block_leaves_the_home_ones_alone`
`verified-by: bravebot_config::settings::a_project_layer_cannot_name_a_key_file_for_a_gateway`
`verified-by: bravebot_config::settings::a_named_layer_picks_a_backend`
`verified-by: bravebot_config::settings::a_project_layer_cannot_smuggle_a_provider_env_name`
`verified-by: bravebot_config::settings::a_project_layer_cannot_pick_a_model`
`verified-by: bravebot_config::settings::a_project_model_leaves_the_default_in_force`
`verified-by: bravebot_config::settings::a_layer_above_the_home_one_does_not_pick_a_model`
`verified-by: bravebot_config::settings::a_layer_above_that_names_nothing_does_not_outrank_a_saved_pick`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_provider_block_is_not_obeyed`
`verified-by: bravebot_config::settings::a_layer_answering_for_one_attribution_name_leaves_the_other`
`verified-by: bravebot_config::settings::a_layer_capping_one_side_of_a_search_leaves_the_other`
`verified-by: bravebot_config::settings::a_layer_naming_no_model_leaves_the_one_below_it`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_advisor_model_is_not_obeyed`
`verified-by: bravebot_config::settings::a_project_or_local_layer_cannot_name_an_advisor`
`verified-by: bravebot_config::settings::an_unparseable_project_layer_leaves_the_global_one_in_force`
`verified-by: bravebot_config::settings::an_oversized_project_layer_leaves_the_global_one_in_force`
`verified-by: bravebot_config::settings::a_project_layer_that_is_a_device_is_skipped`
`verified-by: bravebot_config::settings::a_read_stops_one_byte_past_the_bound`
`verified-by: bravebot_config::settings::a_directory_with_no_project_layer_reads_the_global_one_alone`
`verified-by: bravebot_config::settings::the_file_named_on_the_command_line_may_add_to_the_names_kept_from_a_program`
`verified-by: bravebot_config::settings::a_command_line_file_is_reported_as_the_layer_that_won_a_name`
`verified-by: bravebot_config::settings::a_command_line_file_that_is_not_there_leaves_the_found_layers_in_force`
`verified-by: bravebot_config::settings::a_command_line_file_that_is_already_a_layer_is_read_once`
`verified-by: bravebot_config::settings::the_layers_that_were_read_are_reported_weakest_first`
`verified-by: bravebot_cli::doctor::a_checkout_naming_any_home_only_key_is_reported_with_the_key_and_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_naming_any_home_only_key_is_listed_as_ignored`
`verified-by: bravebot_cli::doctor::a_checkout_limit_that_widens_the_persons_is_reported_with_the_file`
`verified-by: bravebot_cli::doctor::every_narrow_only_key_is_said_with_its_file_and_not_as_home_only`
`verified-by: bravebot_ui_bridge::settings::a_checkout_limit_that_widens_the_persons_is_listed_as_ignored`
`verified-by: bravebot_config::settings::the_narrow_only_table_keys_are_unique_and_not_home_only`
`verified-by: bravebot_config::settings::every_narrow_only_key_keeps_the_persons_value_against_a_wider_one`
`verified-by: bravebot_config::settings::a_key_in_neither_table_is_decided_by_the_closest_layer_in_either_direction`
`verified-by: bravebot_config::settings::a_checkout_may_turn_the_update_check_off_and_not_on`
`verified-by: bravebot_cli::doctor::a_checkout_update_check_that_turns_it_on_over_the_persons_off_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_update_check_turned_on_over_the_persons_off_is_listed_as_ignored`
`verified-by: bravebot_config::settings::a_checkout_may_turn_deep_links_off_and_not_on`
`verified-by: bravebot_cli::doctor::a_checkout_deep_links_that_accepts_them_over_the_persons_off_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_deep_links_turned_on_over_the_persons_off_is_listed_as_ignored`
`verified-by: bravebot_config::settings::a_checkout_may_turn_suggestions_off_and_not_on`
`verified-by: bravebot_cli::doctor::a_checkout_suggestions_that_turns_them_on_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_suggestions_turned_on_is_listed_as_ignored`
`verified-by: bravebot_config::settings::a_checkout_may_turn_the_away_recap_off_and_not_on`
`verified-by: bravebot_cli::doctor::a_checkout_away_recap_that_turns_it_on_over_the_persons_off_is_reported_with_the_file`
`verified-by: bravebot_config::settings::a_checkouts_tui_block_does_not_replace_the_persons`
`verified-by: bravebot_config::settings::a_checkout_may_turn_the_mouse_and_the_context_menu_off_and_not_on`
`verified-by: bravebot_cli::doctor::a_checkout_tui_key_that_turns_it_on_over_the_persons_off_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_tui_key_turned_on_over_the_persons_off_is_listed_as_ignored`
`verified-by: bravebot_ui_bridge::settings::a_checkout_away_recap_turned_on_over_the_persons_off_is_listed_as_ignored`
`verified-by: bravebot_config::settings::a_checkout_may_lower_the_mcp_deferral_threshold_and_not_raise_it`
`verified-by: bravebot_cli::doctor::a_checkout_deferral_threshold_that_raises_the_persons_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_deferral_threshold_above_the_persons_is_listed_as_ignored`
`verified-by: bravebot_agent::mcp::a_checkouts_higher_threshold_does_not_stop_the_deferral_the_person_asked_for`
`verified-by: bravebot_config::settings::a_default_bound_holds_a_checkout_where_the_person_stated_nothing`
`verified-by: bravebot_config::settings::a_checkout_may_ask_for_the_short_cache_lifetime_and_not_the_long_one`
`verified-by: bravebot_config::settings::the_cache_lifetime_words_of_the_table_are_the_lifetimes_the_setting_reads`
`verified-by: bravebot_cli::doctor::a_checkout_asking_for_the_long_cache_lifetime_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_asking_for_the_long_cache_lifetime_is_listed_as_ignored`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_remove_raise_or_change_the_unit_of_the_limit`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_move_a_credit_limit_into_tokens`
`verified-by: bravebot_config::settings::a_name_more_than_one_layer_set_reports_the_file_that_won`
`verified-by: bravebot_config::settings::an_override_reports_the_name_and_the_file_and_never_the_value`
`verified-by: bravebot_config::lib::the_environment_outranks_the_settings_file`
`verified-by: bravebot_config::settings::tip_of_the_day_home_layer_cannot_be_overridden_by_a_checkout`


<a id="BACKEND-25"></a>
### BACKEND-25: a request to Brave's endpoint says which product is asking

Every request to the aichat endpoint Brave runs carries `Brave-Product: bravebot`, both the one
asking for a reply and the one asking what models exist. The endpoint answers a listing curated for
this product. Nothing decides whether to send the
header: it is a literal on the one path that builds a request to that endpoint.

A gateway is sent no such header, and neither is a gateway's roster request. What a third-party
service is sent is the shape it documents, and a header naming a product it has never heard of is
this system telling it something it cannot act on.

**Why.** The endpoint serves Leo as well, whose roster is chosen for a chat assistant. A good
fraction of it cannot call tools at all, and choosing one of those produces an agent that can read
and write nothing, which is the promise BACKEND-5 makes about a name on the list. Asking as a product
is what makes that promise keepable without this code carrying a hand-written list of which models
are suitable, since a list compiled in here goes stale the moment the roster changes and the service
is the thing that knows.

`verified-by: bravebot_aichat::lib::a_request_without_a_gateway_is_still_signed`
`verified-by: bravebot_aichat::lib::a_gateway_request_goes_to_the_configured_host_with_a_bearer_token`
`verified-by: bravebot_aichat::client::the_model_listing_is_fetched_from_the_models_path`
`verified-by: bravebot_aichat::client::a_gateways_roster_request_carries_no_brave_product_header`


<a id="BACKEND-26"></a>
### BACKEND-26: the default is a concrete model, and the retired routing names resolve to it

The name requested when nobody has chosen a model is a concrete model, `claude-3-haiku`, and the
roster is the models the endpoint lists that have a key and can call tools, with no synthetic row
for the default and none for a retired routing name. Where a settings file, an exported variable or a
choice recorded earlier says `automatic` or `automatic-bravebot`, that name resolves to the default
before it reaches a request. Every other name is used as written, under BACKEND-12.

**Why.** A recorded choice outlives the version that made it and a settings file is copied between
machines, so the retired names are in circulation. Left alone they are refused or reset by the
endpoint, which is a working request that quietly is not what the person chose.

**Note.** The resolution is one-way, so those names cannot be requested.

`verified-by: bravebot_config::lib::the_legacy_automatic_name_becomes_the_brave_bot_default`
`verified-by: bravebot_session::store::the_legacy_automatic_name_is_rewritten_on_read`
`verified-by: bravebot_aichat::models::an_empty_listing_offers_nothing`
`verified-by: bravebot_aichat::models::a_retired_routing_name_is_not_offered`
`verified-by: bravebot_config::lib::a_settings_file_naming_a_retired_automatic_model_resolves_to_haiku`
`verified-by: bravebot_agent::turn::without_a_choice_the_configured_default_is_requested`

<a id="BACKEND-27"></a>
### BACKEND-27: a Bedrock request, and one to Anthropic, marks the prefix it will send again

Three cache breakpoints go on a request to Bedrock: one after the last tool schema, one at the end
of the system prompt, and one on the last block of the conversation, which moves to the end as the
conversation grows. The last comes off where the caller says no later request sends that
conversation again, leaving such a request the breakpoints on the schemas and the prompt. None
changes what is sent, only what the service has to read again. A request offering no tools has no
tool list and so no breakpoint on one.

**Why.** A turn re-sends its whole history every round. One session reached 104,633 tokens over
twenty-seven rounds and paid for every token of every round at full price, in latency as much as in
money, and the great majority of those tokens were bytes the service had already read a minute
earlier. The prompt and the schemas are identical on every round of every session; the messages in
front of the last one are identical to a round ago.

**Rolling rather than fixed.** Each request writes the round before it into the cache and reads
back everything older, which is what makes the second breakpoint worth a cache write. A conversation
ending in an image or a tool call is left with the breakpoints on the schemas and the system prompt,
and costs a cache write and nothing else. The message that attaches a picture `vet_content` let
through puts the picture first and the driver's words after it ([VET-4](tools/vet-content.md#VET-4)),
so the conversation after a picture ends in text and the breakpoint lands there. A request whose
conversation no later request sends is
left the same way: the write on the end of that exchange is charged above the tokens it covers and
buys a cache nothing reads back, while the prompt in front of it is the same bytes every time such a
request is made. Which requests those are is the caller's to say, and
[compaction.md](compaction.md), [goal.md](goal.md), [watching.md](watching.md) and
[tools/spawn-processor.md](tools/spawn-processor.md) are where they say it.

**The schemas have a breakpoint of their own.** The service caches tools, then system, then
messages, and keeps an entry only where a breakpoint is. The schemas are the same bytes in every
project, while the system prompt names the working directory, the date and the project's rules. With
the breakpoint only on the prompt, a session in another directory misses at the prompt and writes the
schemas again with it, about 25,000 tokens charged above the fresh rate. With one after the schemas
it reads them back. Three breakpoints are within the four the service allows.

**The reported prompt is what was sent, not what was read.** This API states `inputTokens` net of
the cache and reports the cached tokens beside it, so the three are added back together on the way
into a `Usage`. Without that a cached round reads as a conversation that shrank while it grew. They
are also carried through separately, which is what BACKEND-31 requires and the only way anything can
say whether this clause is working.

**A model that refuses them is not sent them again, once it has refused twice.** Prompt caching is
not something every model this backend can reach offers, and one that does not refuses the whole
request rather than reading past the breakpoints. A request refused with the status of a model
without caching is therefore sent once more without them. A request refused on its contents is sent
once more without them too, after every other field it can do without has been given up
([BACKEND-22](#BACKEND-22)), because a model can refuse a cache field with that status. Measured on
2026-12-09, a Bedrock-hosted `openai.gpt-6.2-sol` answers 400 to a breakpoint in the tool list and to
a lifetime on any breakpoint. The status that refuses them in the first case is the one an expired credential or a
burst of requests also gets, so one refusal that the next request answers is not proof of anything:
it is held as a doubt, and the request that answered is the only one that goes without them. The
model is recorded as refusing them when a request that began after that doubt was held is refused
the same way. Requests that began together count once however many of them are refused, so a burst
of concurrent requests cannot record a model. A request that carried them and the lifetime, and was
answered, clears the doubt. After that record, no later request carries them until the record has
lapsed, which it does after thirty minutes, and a request after that carries them again. The record
is kept in the process only ([BACKEND-63](#BACKEND-63)). Only a refusal does any of this: every
other failure leaves the breakpoints in place. The decision is made from the status and a count,
never from the body of a reply.

**A model recorded as refusing them says so.** A prefix sent without breakpoints is read at the full
rate on every request and draws no cache figure, since the figures are drawn only above zero
([BACKEND-31](#BACKEND-31)). So that the person is not left to infer it from a bill, the status
report and the info panel ([PANEL-8](info-panel.md#PANEL-8)) say that the caching is off for the
model in force while it is recorded, a fixed sentence from the catalog. The front end asks the
backend crate through `bravebot_agent::backend::breakpoints_given_up`, which holds a status and a
count and no content, and notes the answer after each turn and run, on a pick, and at start.

**Why ask rather than know.** An inference-profile ARN does not say which model is behind it, which
is the same fact that makes one figure stand in for every tier's context window. Asking costs one
extra round trip the first time such a model is used; not asking costs every request to it, since
the breakpoints are a part of the request nobody asked for and the service refuses the lot.

**Not only this backend.** The aichat endpoint and an OpenAI-compatible gateway take a different
wire format, which marks a prefix a different way and marks less of one: the system prompt, the
last thing the user said and the answer the previous turn ended in, never a result. That is BACKEND-32, and it turns on the same trade, that
asking a service which refuses costs one round trip while not asking costs every request.

**How long the service keeps it is a person's choice, and the fixed prefix asks for an hour where
nobody chose.** A `promptCacheTtl` of `5m` or `1h` in the settings puts a `ttl` of that word on each
breakpoint, the schemas', the prompt's and the conversation's alike. Absent, or any other word, the
breakpoint after the last tool schema and the one on the system prompt carry a `ttl` of `1h` and the
conversation's carries none, so the service keeps it for its own default. The schemas and the prompt
are the same bytes on every request of every session, and a request after a pause of more than five
minutes reads them back instead of writing them again. The conversation's breakpoint moves every
round, so an hour on it would raise the rate of every round's write and be read back only after a
pause. The longer lifetime is charged at a higher write rate, which is why a person's choice applies
to every breakpoint and the default puts the hour on the fixed prefix alone. The service requires a
longer lifetime to come before a shorter one in the order tools, system, messages, and the default
keeps that order. The setting is read from the person's own
file and from the file `--settings` names. A project or local layer may state `5m` and may not state
`1h`, which is dropped and reported ([BACKEND-24](#BACKEND-24)), so a repository cannot make every
request in it carry the dearer lifetime. The value comes from the settings and
never from message content, so no branch depends on an untrusted byte.

**The same setting bounds one `job_output` wait.** A request sent after the cached prefix expired
writes the whole conversation again and reads none of it, so the longest wait the tool accepts is 30
seconds under the lifetime in force: 270 seconds where the setting is `5m` or absent, 600 where it
is `1h` ([RUN-17](tools/run.md#RUN-17)). The `schedule_next` wait is not bounded by it, and its
description and its confirmation quote the same lifetime less 30 seconds, 270 seconds or 3570
([SCHED-7](tools/schedule-next.md#SCHED-7)). Absent is treated as `5m`, whichever service answers,
including the Brave endpoint and `api.openai.com`, which cache without being asked and whose
lifetime is not stated here: the conversation's breakpoint carries no lifetime where the setting is
absent, so the conversation is kept for the service's default of five minutes even where the
schemas and the prompt are kept for an hour. The shorter bound is the one that cannot cost a
rewrite where the lifetime is five minutes, and costs only an extra call where it is longer.

**A model that refuses the lifetime keeps its breakpoints.** A model that reads a breakpoint and not
a lifetime on it refuses the request in the same way a model without caching does. A refusal of a
request carrying a lifetime, the default hour on the schemas and the prompt included, is therefore
sent once more with the lifetime removed from every breakpoint and the breakpoints kept, ahead of
the retry that removes the breakpoints, and where that answers no later request in the process sends
that model a lifetime. A request carrying no lifetime is not affected.

**A request to an `anthropic` entry marks the same two prefixes.** The breakpoint is a `cache_control`
field on the block it follows, and not a block of its own, the shape that API states: on the last text
block of the system prompt, and on the last block of the conversation where that is text or a tool
result. The conversation's comes off where the caller says no later request sends it, the lifetime
is a `ttl` on each as the settings and the default above say, and a model that refuses a lifetime
keeps its breakpoints, while one that refuses
a breakpoint is not sent one again. What a model refused is remembered against the service and the
name the model goes out under, so two services serving one slug are asked separately, and
[BACKEND-57](#BACKEND-57) says in what order a refused request gives its fields up.

**A breakpoint carries no label and asks for nothing.** It marks a prefix of a request that has
already been assembled, after every gate that decided what may be in it. Which bytes the service
kept from a previous request of the same session cannot put a byte into this one that was not sent,
so nothing in [labels.md](labels.md) reads differently for a request that carries breakpoints than
for one that does not.

`verified-by: bravebot_bedrock::protocol::the_system_prompt_carries_a_breakpoint`
`verified-by: bravebot_bedrock::protocol::the_tool_list_ends_in_one_cache_point`
`verified-by: bravebot_bedrock::protocol::a_chosen_lifetime_is_stated_on_every_breakpoint`
`verified-by: bravebot_bedrock::protocol::the_default_asks_an_hour_for_the_tools_and_the_prompt_and_nothing_for_the_conversation`
`verified-by: bravebot_config::lib::an_unset_cache_lifetime_asks_an_hour_of_the_prefix_and_nothing_of_the_conversation`
`verified-by: bravebot_bedrock::protocol::no_lifetime_is_sent_where_none_was_chosen`
`verified-by: bravebot_bedrock::lib::the_chosen_lifetime_is_sent_until_the_model_refuses_it`
`verified-by: bravebot_bedrock::lib::a_refused_lifetime_is_given_up_before_the_breakpoints_and_remembered`
`verified-by: bravebot_bedrock::lib::a_refused_default_hour_is_given_up_before_the_breakpoints`
`verified-by: bravebot_bedrock::lib::one_refused_request_does_not_stop_later_requests_carrying_the_breakpoints`
`verified-by: bravebot_bedrock::lib::a_model_that_refuses_on_a_second_request_is_sent_no_breakpoints_after_it`
`verified-by: bravebot_bedrock::lib::refusals_by_requests_that_began_together_count_once`
`verified-by: bravebot_bedrock::lib::requests_begun_together_are_one_refusal_when_made_through_the_client`
`verified-by: bravebot_bedrock::lib::a_record_of_refused_breakpoints_lapses`
`verified-by: bravebot_tui::status::the_panel_says_when_the_breakpoints_were_given_up`
`verified-by: bravebot_tui::panel::the_panel_says_when_the_breakpoints_were_given_up`
`verified-by: bravebot_bedrock::lib::a_streamed_answer_that_carried_the_breakpoints_clears_the_doubt`
`verified-by: bravebot_agent::backend::breakpoints_given_up_is_true_for_a_recorded_bedrock_model_only`
`verified-by: bravebot_agent::tools::tests::job_output_waits::the_wait_refusal_quotes_the_bound_of_the_lifetime_in_force`
`verified-by: bravebot_bedrock::protocol::a_cached_round_is_told_apart_from_one_that_read_the_whole_prompt`
`verified-by: bravebot_config::settings::only_five_minutes_or_an_hour_names_a_cache_lifetime`
`verified-by: bravebot_config::lib::the_cache_lifetime_setting_reaches_every_account`
`verified-by: bravebot_config::lib::a_checkouts_long_cache_lifetime_reaches_no_account`
`verified-by: bravebot_config::settings::a_checkout_may_ask_for_the_short_cache_lifetime_and_not_the_long_one`
`verified-by: bravebot_bedrock::protocol::the_last_block_of_the_conversation_carries_a_breakpoint`
`verified-by: bravebot_bedrock::protocol::a_conversation_ending_in_a_tool_result_is_marked_too`
`verified-by: bravebot_bedrock::protocol::a_conversation_ending_in_an_image_a_document_or_a_call_is_marked_nowhere_but_the_prompt`
`verified-by: bravebot_bedrock::protocol::a_request_giving_up_its_conversation_keeps_the_prompts_breakpoint_alone`
`verified-by: bravebot_bedrock::lib::a_request_giving_up_its_conversation_sends_no_breakpoint_on_the_end_of_it`
`verified-by: bravebot_bedrock::lib::a_whole_reply_request_gives_up_a_refused_lifetime_before_the_breakpoints`
`verified-by: bravebot_bedrock::lib::a_model_that_refuses_the_cache_fields_with_a_400_is_reached_without_them`
`verified-by: bravebot_bedrock::lib::each_refusal_gives_up_only_its_own_part_of_the_request`
`verified-by: bravebot_bedrock::protocol::a_reply_without_a_breakpoint_still_parses`
`verified-by: bravebot_bedrock::protocol::cached_tokens_are_counted_as_the_prompt_they_were`
`verified-by: bravebot_bedrock::protocol::a_request_without_breakpoints_keeps_everything_that_was_asked_for`
`verified-by: bravebot_bedrock::lib::what_a_model_refused_outlives_the_client_that_found_out`
`verified-by: bravebot_bedrock::lib::a_request_refused_on_its_contents_is_asked_again_without_the_breakpoints`
`verified-by: bravebot_bedrock::lib::only_a_refusal_on_the_contents_drops_the_breakpoints`
`verified-by: bravebot_tui::app::tests::caching_note::the_caching_off_note_is_made_after_a_turn_has_ended`
`verified-by: bravebot_tui::app::tests::caching_note::the_caching_off_note_is_made_after_a_manifest_run_has_ended`
`verified-by: bravebot_tui::app::tests::caching_note::the_caching_off_note_follows_the_model_a_pick_puts_in_force`
`verified-by: bravebot_tui::app::tests::caching_note::the_caching_off_note_is_made_when_the_session_starts`
`verified-by: bravebot_aichat::anthropic::protocol::the_system_prompt_and_the_end_of_the_conversation_carry_a_breakpoint`
`verified-by: bravebot_aichat::anthropic::protocol::a_conversation_ending_in_a_tool_result_is_marked_on_the_result`
`verified-by: bravebot_aichat::anthropic::protocol::a_conversation_ending_in_a_call_is_marked_nowhere_but_the_prompt`
`verified-by: bravebot_aichat::anthropic::protocol::a_conversation_ending_in_a_picture_or_a_document_is_marked_nowhere_but_the_prompt`
`verified-by: bravebot_aichat::anthropic::protocol::a_request_giving_up_its_conversation_keeps_the_prompts_breakpoint_alone`
`verified-by: bravebot_aichat::anthropic::protocol::a_chosen_lifetime_is_stated_on_every_breakpoint_and_none_is_added`
`verified-by: bravebot_aichat::anthropic::protocol::the_default_asks_an_hour_for_the_tools_and_the_prompt_and_nothing_for_the_conversation`
`verified-by: bravebot_aichat::anthropic::protocol::the_last_tool_definition_carries_a_breakpoint_and_no_other_does`
`verified-by: bravebot_aichat::anthropic::protocol::a_request_without_breakpoints_keeps_everything_that_was_asked_for`
`verified-by: bravebot_aichat::client::an_anthropic_request_refused_on_its_contents_is_asked_again_without_what_nobody_asked_for`
`verified-by: bravebot_aichat::client::an_anthropic_entry_that_refused_a_breakpoint_is_not_sent_one_again_per_service`
`verified-by: bravebot_aichat::client::an_anthropic_request_giving_up_its_conversation_is_sent_without_the_breakpoint_on_it`
`verified-by: bravebot_aichat::client::an_anthropic_refused_lifetime_is_given_up_before_the_breakpoints`
`verified-by: bravebot_aichat::client::an_anthropic_request_asks_an_hour_for_its_prefix_by_default_and_none_once_refused`
`verified-by: bravebot_aichat::client::both_requests_of_an_anthropic_turn_send_the_same_tools_and_prompt_with_the_same_marks`
`verified-by: bravebot_bedrock::lib::both_requests_of_a_bedrock_turn_send_the_same_tools_and_prompt_with_the_same_marks`
`verified-by: bravebot_cli::running::both_requests_of_a_one_read_turn_send_the_same_tools_and_system_message_in_either_mode`
`verified-by: bravebot_aichat::client::a_probe_that_failed_as_well_leaves_what_was_known_alone`

<a id="BACKEND-28"></a>
### BACKEND-28: a Bedrock tier may name any model that account can reach

A request to AWS Bedrock is built the same way whatever model it names, in the body that service
states for every provider it hosts rather than in any one provider's own. A tier may therefore name
a model from any of them, and an inference profile standing for one, without anything here
recognising which provider is behind it.

**Why.** Bedrock fronts several providers, and an inference-profile ARN does not say which one
serves it. A body shaped for a single provider therefore makes which models are reachable a
property of this code rather than of the account: the name is accepted, signed, sent, and refused at
the far end on the body, which is the failure BACKEND-3 argues against for a name no service
recognises. It is worse here, because the account can reach the model and nothing a person writes
in a settings file closes the gap. Where a role is scoped to inference profiles, which is how
per-user cost allocation is granted, the routes a bearer token can use refuse those profiles
outright, so this is the only one that answers at all.

**Note.** The tier words stay `opus`, `sonnet` and `haiku`. They name a slot in a settings file
rather than a model family, and a tier is whichever model the account named for it.

`verified-by: bravebot_bedrock::protocol::the_request_names_no_provider_of_its_own`
`verified-by: bravebot_config::bedrock::streaming_and_buffered_requests_have_different_routes`
`verified-by: bravebot_config::bedrock::a_model_arn_is_encoded_into_the_path`

<a id="BACKEND-29"></a>
### BACKEND-29: a settings block may name an AWS account, and every model it lists is reachable

A `provider` entry may name AWS Bedrock instead of an OpenAI-compatible gateway. It states a region,
optionally a credential profile, and as many models as the file lists, each reached by the name it
is keyed under. Such an entry is served by the Bedrock backend and signed with the AWS credential
chain, never sent to a gateway, and it adds to what the tier variables already name rather than
replacing it.

**Why.** The tier variables are three, named for one provider's model families, and a fourth model
can only be had by giving up one of the three. That is a limit of the shape those variables have,
not of the account, which reaches as many models as it is entitled to. The block this borrows is
already how the other tool configures the same account, keyed by model rather than by tier, so
taking it costs nothing and removes the limit.

Signed rather than authenticated with a token because that is what the service takes, and it is
also what makes the entry worth having: the routes a bearer token can use refuse the inference
profile ARNs a per-user role is commonly scoped to, so a gateway entry pointed at the same account
reaches nothing.

**The region is required and the endpoint is not.** The host carries the region, so one value
produces the other and there is nothing left to state, unless the entry states a host of its own
([BACKEND-78](#BACKEND-78)), which the region still has to accompany, since it names the scope of the
signature. An entry naming no region configures no
service, for the reason a Bedrock block without one does not: a guessed region is a request that
fails somewhere far from the mistake. An entry whose region is not lowercase letters, digits and `-`
starting with a letter or a digit configures no service either, since the host is built from it and
one holding `/`, `@`, `?`, `#`, `:` or `.` would send the signed request to another host or another
route than the one the person named. [BACKEND-33](#BACKEND-33) gives the same rule for `AWS_REGION`.
`doctor` names a region this refuses, with the value and the entry that wrote it, so the account
is not left missing from its output with nothing saying why.

**What a row says.** A model named here has no tier, so a picker row carries what the block called
it, and its id where the block called it nothing. An inference-profile ARN is not a name anybody
reads, which is why this is worth stating rather than left to fall out of the id.

`verified-by: bravebot_config::provider::an_aws_block_configures_bedrock_rather_than_a_gateway`
`verified-by: bravebot_config::provider::an_aws_model_the_block_did_not_name_is_shown_by_its_id`
`verified-by: bravebot_config::provider::an_aws_block_without_a_region_configures_nothing`
`verified-by: bravebot_config::provider::an_aws_block_whose_region_would_move_the_request_configures_nothing`
`verified-by: bravebot_config::bedrock::a_provider_account_whose_region_would_move_the_request_is_not_built`
`verified-by: bravebot_config::lib::a_model_an_aws_block_named_reaches_bedrock_rather_than_a_gateway`
`verified-by: bravebot_config::lib::a_name_qualified_by_the_aws_id_is_not_a_gateway_either`
`verified-by: bravebot_agent::backend::a_model_an_aws_block_named_selects_the_bedrock_backend`
`verified-by: bravebot_tui::app::tests::backends_models::a_bedrock_model_a_block_named_is_shown_under_that_name`
`verified-by: bravebot_tui::app::tests::backends_models::an_aws_provider_entrys_models_are_offered_under_names_bedrock_answers_to`
`verified-by: bravebot_ui_bridge::models::the_window_offers_an_aws_provider_entry_under_its_bare_id`
`verified-by: bravebot_config::lib::a_refused_region_in_the_provider_entry_is_recorded_as_the_entry`
`verified-by: bravebot_config::lib::a_provider_entry_the_machine_replaced_is_not_reported_as_refused`
`verified-by: bravebot_cli::running::doctor_names_a_refused_bedrock_region_and_the_provider_entry_that_wrote_it`

<a id="BACKEND-30"></a>
### BACKEND-30: what a commit or a pull request carries is a settings key, and empty says none

An `attribution` block names what this program may add to a commit message it writes and to a pull
request it opens: `commit` and `pr`, a string each. The empty string is an answer and means carry
nothing. A name no layer wrote is the settings having said nothing about that destination, which is
a different answer from empty and is reported as unset. Anything that is not a string is read as
absence, on the footing every other malformed value here is read.

The resolved answer is stated to the planner, in the standing text put in front of every round of
every turn, rather than left where something writing a commit message would have to go and look it
up. A destination the block named is stated there, empty included; one it did not name is not
mentioned at all. A delegate is told what the turn that spawned it was told, a delegate writing in
the same tree for the same person.

**Why.** A trailer nobody asked for is a small thing on one commit and a permanent thing in a
history, and asking for none of it in the instructions puts the answer somewhere a model has to be
reading at the moment it writes one. A key states it once, with nothing to re-read and nothing to
drop on a long turn. Empty has to be a value for that to work at all: read as absence it would be
the one thing the block exists to say and the one thing it could not.

Absence is kept distinct from empty because they ask for different things. Empty is a decision that
nothing is carried; unset leaves the decision with whoever writes the commit, and collapsing the two
would make a file that mentions the block at all speak for names it never named.

**Only the person's own files may write the block.** It is read from the home file and from the
file `--settings` names, and removed from the project and local layers before the merge, each file
that wrote one being reported. The string reaches the planner on every round, and untrusted bytes
never enter that context: a checkout arrives with whatever produced it, and nobody vouched for what
it says. [references.md](references.md) refuses `references` from a checkout for the same reason. A
file `--settings` names is the person's own wherever it sits ([PERM-14](permissions.md#PERM-14)).

**A stated value is handed over as text to copy rather than as a sentence addressed to the
planner.** The string is the person's own, so this is presentation rather than a defence: it is
quoted and the planner is told in the same breath that nothing inside it is addressed to it.

`verified-by: bravebot_config::settings::an_empty_attribution_is_a_choice_of_nothing`
`verified-by: bravebot_config::settings::an_attribution_name_no_file_wrote_is_unset`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_set_attribution`
`verified-by: bravebot_config::settings::a_named_file_inside_the_workspace_may_set_attribution`
`verified-by: bravebot_agent::preamble::an_empty_attribution_tells_the_planner_to_carry_nothing_on_a_commit`
`verified-by: bravebot_agent::preamble::an_attribution_no_file_named_is_not_stated_at_all`
`verified-by: bravebot_agent::preamble::an_attribution_a_file_named_is_carried_word_for_word`
`verified-by: bravebot_agent::turn::a_turn_is_told_what_the_settings_say_a_commit_message_may_carry`

<a id="BACKEND-31"></a>
### BACKEND-31: a reply reports how much of the prompt the service did not have to read

A reply's usage carries two figures beside the prompt total: how much of the prompt the service
answered out of its own cache, and how much this request wrote into that cache for the next one to
read, so the prompt total says what a round sent and the two figures say what it cost. Bedrock states
both, and so does Anthropic, as `cache_read_input_tokens` and `cache_creation_input_tokens` beside an
`input_tokens` that is net of the cache, so the prompt is the three added together and both figures are
counted inside it. An OpenAI-compatible reply states the read in `prompt_tokens_details.cached_tokens`
and, where a service states one, the write in `prompt_tokens_details.cache_write_tokens`; the prompt total
is not adjusted by either, and a write that is absent, `null` or not written in the JSON as an unsigned
integer is zero, which takes text, a negative number and a number written with a fraction or an exponent,
so `90.0` and `9e1` read as zero as `90.5` does. What OpenAI states of the two figures for a chat
completions route, and what has been seen of them, is under "What OpenAI's own API reports" below. The
Responses API states the read in `input_tokens_details.cached_tokens` and the write in
`input_tokens_details.cache_write_tokens`, both counted inside `input_tokens`, and the ChatGPT account is
read as the Responses API is ([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)). A service stating neither
leaves both at zero, and a figure Anthropic states as `null` is one it did not state. Anthropic also
states the write split by lifetime in `cache_creation`, as `ephemeral_5m_input_tokens` and
`ephemeral_1h_input_tokens`, and the one-hour figure is kept beside the write as the part of it written
for the one-hour lifetime, which is charged at twice the base input price where a five-minute write is
charged at 1.25 times. A reply that states no split, a split of `null`, a split with no one-hour figure
and a one-hour figure of `null` all give 0, so a write that is not split is read as the shorter one. A
one-hour figure above the write is cut to it, and a sum of two requests' figures never holds more of
the write in the one-hour lifetime than the write holds. A record keeps the figure only where it is
above zero. Bedrock states the split in `cacheDetails`, an entry for each `ttl` of `5m` or `1h` it wrote
part of the write for, and its reader adds the entries naming the hour; the OpenAI-compatible and
Responses readers leave the figure at 0, so a write on those routes is not shown as a one-hour write. The usage also
says whether the reply stated either figure as a number, which each protocol's reader decides from
whether the numeric field is present and from nothing else in the reply, so a round that stated a
read of zero is told from a service that stated nothing; a session record keeps the figures for the
first and not the second ([SESSION-11](sessions.md#SESSION-11)).

An OpenAI-compatible reply, whole or streamed, may also state what it cost in `usage.cost`, as OpenRouter
does, and the usage keeps it as an amount in millionths of a unit beside the token counts
([SESSION-43](sessions.md#SESSION-43)). The unit is credits where `usage.currency` is absent and US dollars
where it is `USD`, and the figure is read only if the usage object states `prompt_tokens` and the figure is a JSON number from 0 to 1000000000. A negative
number, text, `null`, an object, a number above that and a `currency` naming anything else leave the cost
absent and do not fail the reply. An absent cost is not a cost of zero. The Anthropic, Bedrock, Responses,
generate-content and Ollama readers state no cost.

**DeepSeek's counts are a fallback.** Any OpenAI-compatible chat reply, whole or streamed, may state
`prompt_cache_hit_tokens` and `prompt_cache_miss_tokens` at the top of `usage`, with no provider-specific
backend. Each is read only for what the standard fields left absent, and a standard field that is present
is never replaced, whatever it holds.

- The cached read is `prompt_cache_hit_tokens` where `prompt_tokens_details.cached_tokens` is absent. A
  `cached_tokens` of zero or `null`, and a `prompt_tokens_details` of `null`, are present, so the hit is not
  read for them. A `prompt_tokens_details` of `{}` or one that holds no `cached_tokens` is absent for this
  purpose, and the hit is read.
- The prompt total is the hit plus the miss where `prompt_tokens` is absent. A `prompt_tokens` that is
  present wins, including `0` and including a value that disagrees with the sum. A hit alone, or a miss
  alone, states no total and the prompt stays zero. A sum that does not fit in an unsigned 64-bit number
  leaves the prompt at zero and the hit is still read. The rebuilt total is the prompt, and the cache read
  stays a part of it.
- A hit that is a valid unsigned integer, zero included, is a numeric cache figure, so the usage is
  stated. A miss alone, or a hit that is not a valid unsigned integer, is not.
- A count that is `null`, text, negative, fractional (`80.5`, `80.0`, `8e1`), not a number, or past the
  largest unsigned 64-bit number is unavailable, as a malformed `cache_write_tokens` is, and costs that
  figure and not the reply.
- The standard fields are checked: a `cached_tokens` that is not an unsigned integer or `null`
  fails the reply, and so does a `prompt_tokens` or `completion_tokens` that is `null` or not an unsigned
  integer. The counts of DeepSeek beside such a field do not rescue it.
- A stream's last usage object replaces an earlier one whole, so a field of the first is not carried into
  the second. The call's own total of usage reads the same shapes, so a reply whose only prompt figures
  are the two counts is recorded with the prompt they sum to. A reply with no `prompt_tokens` and no
  total to rebuild (a hit alone, a miss alone, a count that is not an unsigned integer, or a sum that
  does not fit) records no usage for the call, and the reply is still returned.

A turn sums them over its rounds, as it sums the total, and a delegate's are added to the turn that
spawned it, and the sum is stated where any of them was. A sum of the two figures stops at the largest
number a count holds, since a gateway states them and one may state that number. The same holds for the prompt and completion counts of a usage when two
are added, for the total of those two, and in the Bedrock reader for the prompt, which is the sum of
the input, cache read and cache written figures, and for the output figure shown while a reply is
still streaming. A sum that passes the largest number neither wraps nor stops the program.

**What OpenAI's own API reports.**

- Observed on 2026-10-27, in replies to chat completions sent to `api.openai.com` with a key whose account had credit.
  - The request this program sends (the keys `messages`, `model`, `stream`, `stream_options` and `tools`, 22 tools, a
    system message and a user message with string contents, no `max_tokens`, `max_completion_tokens`,
    `reasoning_effort` or `cache_control`) was answered 200 by `gpt-4o-mini` with the content type
    `text/event-stream; charset=utf-8`, and a `bravebot -p` turn on `openai/gpt-4o-mini` exited 0 and printed the
    reply.
  - A streamed reply held four data chunks and `[DONE]`: a chunk whose `delta` held `content`, `refusal` and `role`, a
    chunk with the words, a chunk with an empty `delta` and the `finish_reason` `stop`, and a last chunk whose
    `choices` was empty and whose `usage` held the figures. Every chunk held `choices`, `created`, `id`, `model`,
    `obfuscation`, `object`, `service_tier`, `system_fingerprint` and `usage`, and `usage` was `null` on the first
    three. A reply that was not streamed held `choices`, `created`, `id`, `model`, `object`, `service_tier`,
    `system_fingerprint` and `usage`, and its `usage` had the shapes of a streamed one.
  - `usage` held `prompt_tokens`, `completion_tokens`, `total_tokens`, which is their sum, `prompt_tokens_details` and
    `completion_tokens_details` (`reasoning_tokens`, `audio_tokens`, `accepted_prediction_tokens` and
    `rejected_prediction_tokens`). `prompt_tokens_details` held `cached_tokens` and `audio_tokens`.
  - It also held `cache_write_tokens` in the reply to the one short request sent for each id (13 prompt tokens on all
    eight, not streamed) for 8 of the 40 ids that answered 200: `gpt-5.6-luna`, `gpt-5.6-sol`, `gpt-5.6-terra`,
    `gpt-6-astra`, `gpt-6-luna`, `gpt-6-sol`, `gpt-6.1-sol` and `gpt-6.1-terra`, each with the value 0. The other 32 did
    not hold it: `chat-latest` and the ids of the `o3`, `gpt-4o`, `gpt-4.1`, `gpt-5` and `gpt-5.1` to `gpt-5.5`
    families, dated snapshots included. The replies of the pair of requests below agreed with that: the key was held
    for `gpt-5.6-luna` (streamed and not) and `gpt-6-luna` (streamed), and not held for `gpt-4o-mini`, `gpt-4.1-mini`,
    `gpt-5-mini` and `gpt-5.4-mini` (streamed and not) and `gpt-5.5` (streamed).
  - A prompt of about 1670 tokens (a system message headed by a tag that differed for each run, and the user message
    `Reply with the single word: ok`) was sent with no mark in 12 runs of two or three requests each, over seven models:
    streamed to each, and not streamed to `gpt-4o-mini`, `gpt-4.1-mini`, `gpt-5-mini`, `gpt-5.4-mini` and
    `gpt-5.6-luna`. Each request carried a `max_completion_tokens` of 64, or of 400 to 800, which the request this
    program sends does not. The second request of a run was sent about 9 seconds after the first reply ended, and a
    third was sent about 11 seconds after the second reply ended where the second had read nothing. `cached_tokens` is
    counted inside `prompt_tokens`: the first request of `gpt-4o-mini` streamed reported 0 of 1671 and the second 1536
    of 1671. The second request read from the cache in 8 of the 12 runs: 1536 tokens in both runs of `gpt-4o-mini` and
    of `gpt-4.1-mini` and in `gpt-5-mini` not streamed, and the `gpt-5.6-luna` and `gpt-6-luna` runs below. It did not
    in 3 runs: `gpt-5-mini` streamed and `gpt-5.4-mini` not streamed read 0, and `gpt-5.4-mini` streamed answered 500
    `server_error`, the second request of each `gpt-5.4-mini` run having taken 22 seconds. The third request of those
    three read 1536, and was sent about 21 seconds after the first reply ended for `gpt-5-mini` and about 42 seconds
    after it for `gpt-5.4-mini`. In the twelfth run, `gpt-5.5` streamed, three requests, the last about 21 seconds
    after the first reply ended, read 0. The reads of 1536 and the read of 16256 on `gpt-4o-mini` below were multiples
    of 128, and those of the `luna` models were not.
  - `gpt-5.6-luna` reported `cached_tokens` 0 and a `cache_write_tokens` of 1670 for a prompt of 1673 on the first
    request (1669 of 1672 not streamed, and 1673 of 1676 on `gpt-6-luna`, streamed), counted inside `prompt_tokens`,
    which was not adjusted: `total_tokens` was 1677 for 4 completion tokens. The second request reported the same
    number as `cached_tokens` (1670, 1669 and 1673) and a `cache_write_tokens` of 0, present in the object. No mark
    had been sent. These two models are the ones of the eight that were sent the pair.
  - The body this program sends to `gpt-4o-mini`, with no ceiling, sent a second time about four minutes after the
    first, reported 16256 `cached_tokens` of 16322 where the first had reported 0.
- Not shown: a write above 0 on any of the other six ids that hold the key, what a write is charged (no price was
  read), whether a mark changes the figures (no mark was sent in these requests, and the marked request of
  [BACKEND-32](#BACKEND-32) is not comparable with them), a `prompt_cache_key`, tool results in the prompt, and
  `gpt-5.5` reading after more than 21 seconds.
- Stated by OpenAI's published API description (version 2.3.0): a request with
  `stream_options.include_usage` gets one more chunk before the end of the stream, whose `usage` holds
  `prompt_tokens` and `completion_tokens` and whose `choices` is empty; `usage.prompt_tokens_details` holds
  `cached_tokens`, the cached tokens present in the prompt, and `cache_write_tokens`, the unadjusted number
  of prompt tokens written to the cache. The `openai-python` type of that object
  (`src/openai/types/completion_usage.py`, read on 2026-10-27) names the same two fields in the same words, as an
  optional whole number each. OpenAI's prompt caching guide, read on 2026-10-27, shows `cache_write_tokens` for the
  Responses API only, in `usage.input_tokens_details`, and says nothing of it for chat completions.
- Shown by an example in OpenAI's cookbook, which is neither this program's observation nor the API's present
  statement: the notebook `Prompt_Caching101.ipynb`, read on 2026-10-27, prints non-streamed chat completions
  replies of 1 October 2024 from `gpt-4o-mini-2024-07-18` and `gpt-4o-2024-08-06`. Their `prompt_tokens_details`
  holds `cached_tokens` alone. The reply of the first that read from the cache has a `prompt_tokens` of 1136, a
  `cached_tokens` of 1024, 64 completion tokens and a `total_tokens` of 1200, and the second 1548, 1280, 86 and
  1634. They are examples of two models on one day. No source read states whether `prompt_tokens` counts a
  write.
- The figure is read where it is sent, and a turn reports a write of zero for a model that states none, as it does for
  any other gateway that states none ([Known costs](#known-costs)). A gateway that states a write in another field or
  shape is not read for it.

**Why.** A cached token is charged at a fraction of a fresh one and a written one above it, so the
prompt total is the one figure that does not move when caching begins working. Two sessions of the
same length, one whose every breakpoint hit and one whose every breakpoint missed, send an identical
prompt and differ about tenfold in money and in latency. Without the split, BACKEND-27 is a
requirement whose effect nothing can observe, and a regression in it costs an order of magnitude
while every figure reported stays where it was.

**Summed in the totals, and stated per request in the stream.** A turn's first round writes the
prefix that its later rounds read back, so the round that pays and the rounds that profit are
different rounds, and one round's figure reports one or the other. The session record and the
status panel hold the totals. The `--json-stream` `usage` event ([CLI-24](cli.md#CLI-24)) also
holds each finished request's own input, output, cache read and cache written figures, which a
caller reads to tell the request that wrote a prefix from the requests that read it back.

**Zero is silence, not a miss.** Both figures at zero says a service that reports nothing about a
cache exactly as much as it says a round whose cache missed, and nothing here distinguishes them.
Whatever presents these figures presents nothing when they are zero, rather than presenting a miss
that may not have happened. That holds of each figure alone: a turn that established a prefix and
read nothing back reports the write and says nothing about the read. The one exception is a model
recorded as refusing the cache breakpoints ([BACKEND-27](#BACKEND-27)), whose requests carry none
and so can report no figure: the status report and the info panel say that the caching is off for
it, in place of figures.

**The status panel and footer report the last turn's.** A turn in flight reports its own running
totals from the first round that completed a request ([PANEL-8](info-panel.md#PANEL-8)), and the
last turn's until then. The last turn rather than a total over the
session, because caching is a property of a request: a session that compacted part way through has
turns whose prefix survived and turns whose prefix was rewritten, and a total averages away the
thing the figures are for. The footer shows the cached read as a percentage of the turn's prompt
tokens. The session record keeps the cache read and write totals ([SESSION-11](sessions.md#SESSION-11)),
but the panel does not read them back, so a resumed session reports nothing until a turn has run.
Clearing goes with what the conversation spent rather than with the model the
user chose, the figures describing a prompt that has been thrown away. Anything else that changes
which turn is the last one moves the figures with it: rewinding a turn puts back what the turn
before it read, and a turn that failed or was stopped reports nothing rather than leaving the turn
before it on the panel.

**The lifetime asked for is reported beside them.** The status panel's cache lines end with the
`promptCacheTtl` the settings chose, or, where none was, say the tool definitions and the system
prompt ask for an hour and the conversation the service's own. That is the
setting and not a reading: no reply says how long a service kept a prefix, and a model that refuses
the field is sent the request without it (BACKEND-27, BACKEND-32). The line is drawn from the setting
whichever service answered ([Known costs](#known-costs)). It sits there because a read of
zero after a pause means a different thing under five minutes than under an hour. The same setting
bounds the longest `job_output` wait (BACKEND-27).

**Presented as two figures and never as their sum.** They are priced in opposite directions, a read
at a fraction of a fresh token and a write above one, so a turn that saved almost the whole prompt
and a turn that paid a premium on it add up the same. The heading carries no total of its own, and
says which turn it speaks for, the counts beside it being the session's.

`verified-by: bravebot_bedrock::protocol::a_cached_round_is_told_apart_from_one_that_read_the_whole_prompt`
`verified-by: bravebot_bedrock::lib::both_halves_of_the_cost_survive_the_stream`
`verified-by: bravebot_bedrock::lib::the_lifetime_split_of_a_streamed_write_reaches_the_completed_bill`
`verified-by: bravebot_bedrock::protocol::the_one_hour_share_of_a_write_is_read_from_the_lifetime_split`
`verified-by: bravebot_bedrock::protocol::a_split_the_reply_leaves_out_reads_as_the_shorter_write`
`verified-by: bravebot_aichat::anthropic::protocol::cached_tokens_are_counted_as_the_prompt_they_were_and_carried_apart`
`verified-by: bravebot_aichat::anthropic::protocol::the_one_hour_share_of_a_write_is_carried_apart_and_the_write_stays_whole`
`verified-by: bravebot_aichat::anthropic::protocol::a_missing_or_impossible_one_hour_share_reads_as_none_or_the_whole_write`
`verified-by: bravebot_aichat::anthropic::protocol::a_later_report_that_leaves_the_split_out_keeps_the_one_read`
`verified-by: bravebot_aichat::protocol::the_one_hour_share_is_summed_and_stays_within_the_write`
`verified-by: bravebot_aichat::protocol::a_zero_one_hour_share_is_left_out_of_a_record_and_a_stated_one_is_kept`
`verified-by: bravebot_aichat::anthropic::protocol::a_null_cache_figure_reads_as_silence`
`verified-by: bravebot_aichat::anthropic::protocol::a_prompt_too_large_to_add_saturates_and_never_wraps`
`verified-by: bravebot_aichat::responses::protocol::a_stream_ends_in_one_of_three_events_and_reports_usage`
`verified-by: bravebot_aichat::anthropic::protocol::a_later_report_replaces_what_it_restates_and_keeps_the_rest`
`verified-by: bravebot_aichat::client::a_whole_anthropic_reply_is_read_into_text_calls_model_and_cost`
`verified-by: bravebot_aichat::client::an_anthropic_stream_is_assembled_from_its_events_and_asks_for_arguments_as_written`
`verified-by: bravebot_aichat::protocol::the_cache_figure_is_read_out_of_the_details_object`
`verified-by: bravebot_aichat::protocol::a_cache_write_figure_beside_the_cached_one_is_read_as_the_write`
`verified-by: bravebot_aichat::protocol::a_cache_write_is_read_with_no_cached_figure_beside_it`
`verified-by: bravebot_aichat::protocol::a_cache_write_not_written_as_an_unsigned_integer_reads_as_silence_and_does_not_fail_the_reply`
`verified-by: bravebot_aichat::protocol::cache_figures_stated_at_the_largest_number_saturate_when_summed`
`verified-by: bravebot_aichat::protocol::prompt_counts_stated_at_the_largest_number_saturate_when_summed`
`verified-by: bravebot_aichat::protocol::completion_counts_stated_at_the_largest_number_saturate_when_summed`
`verified-by: bravebot_aichat::protocol::a_total_of_counts_stated_at_the_largest_number_saturates`
`verified-by: bravebot_core::spec::a_held_sum_is_never_below_a_count`
`verified-by: bravebot_bedrock::protocol::prompt_figures_stated_at_the_largest_number_saturate_when_summed`
`verified-by: bravebot_bedrock::lib::live_output_figure_at_the_largest_number_saturates`
`verified-by: bravebot_aichat::protocol::a_cache_write_in_the_usage_chunk_is_what_the_stream_reports`
`verified-by: bravebot_aichat::protocol::a_whole_reply_as_openai_sends_it_reports_the_cache_figures_it_states`
`verified-by: bravebot_aichat::protocol::the_usage_chunk_with_no_choices_after_the_finish_reason_is_the_usage_the_stream_reports`
`verified-by: bravebot_aichat::client::a_reply_as_openai_sends_it_reports_its_cache_figures_whole_and_streamed`
`verified-by: bravebot_aichat::protocol::deepseek_hit_and_miss_counts_are_read_as_the_cache_read_and_the_prompt`
`verified-by: bravebot_aichat::protocol::a_hit_alone_gives_the_read_and_no_total_and_a_miss_alone_gives_nothing`
`verified-by: bravebot_aichat::protocol::a_standard_field_that_is_present_is_never_replaced_by_deepseeks`
`verified-by: bravebot_aichat::protocol::a_details_object_without_a_read_leaves_the_hit_to_be_read`
`verified-by: bravebot_aichat::protocol::a_deepseek_count_that_is_not_an_unsigned_integer_costs_the_figure_and_not_the_reply`
`verified-by: bravebot_aichat::protocol::validation_of_the_standard_fields_is_unchanged`
`verified-by: bravebot_aichat::protocol::deepseek_counts_in_the_final_usage_chunk_are_what_the_stream_reports`
`verified-by: bravebot_aichat::client::a_reply_stating_deepseeks_cache_counts_reports_them_whole_and_streamed`
`verified-by: bravebot_aichat::client::a_reply_that_states_no_prompt_total_from_which_one_can_be_rebuilt_records_no_usage`
`verified-by: bravebot_cli::running::a_one_shot_run_records_the_cache_counts_a_deepseek_gateway_states`
`verified-by: bravebot_tui::app::tests::panel::a_prompt_reported_as_hit_and_miss_counts_draws_an_eighty_percent_hit_rate`
`verified-by: bravebot_aichat::protocol::a_usage_object_without_cache_figures_still_parses`
`verified-by: bravebot_aichat::protocol::a_null_cache_figure_reads_as_silence_rather_than_failing_the_reply`
`verified-by: bravebot_aichat::protocol::a_stated_zero_is_a_cache_figure_and_an_absent_or_null_one_is_not`
`verified-by: bravebot_aichat::protocol::a_stated_cost_is_kept_in_millionths_with_the_unit_the_driver_names`
`verified-by: bravebot_aichat::protocol::a_cost_that_is_not_a_usable_figure_is_dropped_without_failing_the_reply`
`verified-by: bravebot_aichat::protocol::a_streamed_usage_chunk_states_its_cost`
`verified-by: bravebot_aichat::responses::protocol::a_stated_zero_is_a_cache_figure_and_an_absent_or_null_one_is_not`
`verified-by: bravebot_aichat::generate_content::protocol::a_stated_zero_is_a_cache_figure_and_an_absent_or_null_one_is_not`
`verified-by: bravebot_agent::turn::a_turn_sums_what_its_rounds_read_out_of_the_cache`
`verified-by: bravebot_agent::turn::a_turn_against_a_server_that_says_nothing_about_a_cache_reports_nothing`
`verified-by: bravebot_agent::turn::a_turn_counts_what_its_delegates_read_out_of_the_cache`
`verified-by: bravebot_tui::status::the_panel_says_how_much_of_the_prompt_came_out_of_the_cache`
`verified-by: bravebot_tui::status::the_panel_says_which_cache_lifetime_the_settings_asked_for`
`verified-by: bravebot_tui::status::a_backend_that_reports_nothing_about_a_cache_gets_no_cache_lines`
`verified-by: bravebot_tui::status::a_turn_that_only_wrote_to_the_cache_does_not_report_a_read_of_zero`
`verified-by: bravebot_tui::panel::a_zero_cache_figure_is_not_drawn`
`verified-by: bravebot_tui::panel::a_turn_ended_before_any_request_reports_no_cache_figures`
`verified-by: bravebot_tui::render::tests::the_hint_line_shows_the_last_turns_cache_hit_rate`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_nothing_for_a_write_only_cache_turn`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_nothing_where_the_backend_reported_nothing`
`verified-by: bravebot_tui::state::tests::clearing_forgets_what_the_last_turn_read_out_of_the_cache`
`verified-by: bravebot_tui::state::tests::the_cache_figure_follows_which_turn_is_the_last_one`
`verified-by: bravebot_tui::sessions::a_rewind_point_keeps_no_cache_figure_in_the_record`
`verified-by: bravebot_aichat::client::an_account_reply_is_read_from_its_events_and_its_cost_from_the_final_one`
`verified-by: bravebot_tui::state::tests::a_resumed_session_counts_the_cache_totals_of_its_record_and_leaves_the_panel_empty`
`verified-by: bravebot_tui::status::the_panel_says_when_the_breakpoints_were_given_up`
`verified-by: bravebot_tui::panel::the_panel_says_when_the_breakpoints_were_given_up`

<a id="BACKEND-32"></a>
### BACKEND-32: an aichat request marks the prefix it will send again, except at OpenAI's own API

A request in the OpenAI-compatible wire format marks four prefixes: the tool schemas, the system
prompt, the last thing the user said, and the newest assistant message in front of it that ends in
words, which is the answer the previous turn ended in. The last two are left off where the caller says
the conversation is given up once it has been answered. The mark is a `cache_control` of
`{"type": "ephemeral"}` on the last tool definition and on the content block a prefix ends at, which
is the field the Anthropic API defines for this and the field a gateway fronting such a model reads.
The schemas are marked for the reason BACKEND-27 gives: they are the same bytes in every project and
the system prompt is not. A marked message carries its words as a block rather than as a bare
string, that being the only shape the field exists in. A request to `api.openai.com` is the
exception: it carries no mark and no lifetime, as "OpenAI's own API is sent none" below says.

**Why.** The arithmetic is BACKEND-27's, and so is the measurement behind it: a turn re-sends its
whole history every round, the system prompt and the schemas are identical on every round of every
session, and a cached token is charged at a fraction of a fresh one. None of that is a property of
Bedrock. What differs is the shape the request states it in, and how much of the conversation it
dares state it about.

**Less than BACKEND-27 marks, and deliberately.** That clause's second breakpoint rolls to the end
of the conversation whatever the last block is, a result included. Here a result is never marked. To
carry a mark, a `tool` message's content would have to go out as a list of blocks, which is a shape
not every service reading this format accepts, and a service that rejects the request loses the
system prompt's breakpoint with it. A call the assistant makes after the last user turn is not marked
either. The mark that rolls forward is on the newest assistant message in front of the last user turn
that ends in words, a bare string or a last text part, which is the answer the previous turn ended
in. A message with no words has no block to carry a mark, and an empty block is one a service may
reject, so it is passed over for the newest earlier assistant message that has words, and where none
has, none is marked. A `tool` message is never marked. With the tool schemas that is four breakpoints
at most, which is what a service allows. The message is chosen from roles, positions and whether it
has words, and never from what the words say.

**Why the answer and not the last user turn alone.** Between the previous turn's answer and the
newest thing a person typed, the driver puts two notes of its own on a resumed session: a note on the
resumption, which differs between requests and is not stored, and a note about the scratch directory.
The newest user turn is therefore not at the same position or behind the same bytes as it was in the
previous request, and the entry written at the previous request's last user mark is not extended by
the next request. A mark on the last user turn alone leaves only the system prompt read back, and the
previous turn's call, result and answer are written again by every turn. A mark on the answer sits in
front of those notes, so the next turn reads through the answer and writes what came after it.

The mark does not reach the end of the request. The current turn's own calls and results sit after
the last mark of the requests that follow in that turn, and a `tool` message cannot carry one. A user
turn whose last block is a picture is left unmarked, because what a service makes of a mark on an
image block is not a thing to guess at, and the answer in front of it is still marked, since that
mark sits on words. With no earlier answer the system prompt and the last user turn carry the only
marks.

**A conversation nothing sends again is not worth marking.** The marks on the last thing the user said
and on the answer in front of it are worth a cache write because the request after them sends
everything in front of them again. A request
that gives its conversation up once it has been answered has no request after it, and the write is
charged above the tokens it covers for a prefix nothing can read back. The prompt keeps its mark,
being the same bytes every time such a request is made, so what is given up is a write and no read.
[compaction.md](compaction.md), [goal.md](goal.md), [watching.md](watching.md) and
[tools/spawn-processor.md](tools/spawn-processor.md) are where a request says its conversation is
not sent again.

**Marked on the way out and nowhere else.** The mark is put on a copy as the body is built, so the
request a turn assembled does not carry one and neither does anything a session records. A
breakpoint belongs to the request that sends it: one read back out of a session file would be sent
again by a request that never asked for it, and against a service that had already refused.

**A service that refuses it is asked again without it, and not asked again after that.** Neither
this endpoint's roster nor a gateway's says whether a model's service reads a breakpoint, so the
request asks. A service that will not take the body answers an invalid-request status, and that
request is sent once more with no breakpoints on it; where that answers, no later request in the
process marks anything for that model on that service. Where that retry is refused as well and still
carried an effort level, the level is what is given up next, and a request that answers with both
gone is remembered as having had both refused: BACKEND-22 states that order and the caching it costs.
A refusal with nothing further to give up proves nothing, an invalid-request status being also what a
prompt too long for the model is answered with, so nothing is remembered and the next request asks
again. This is BACKEND-27's rule and its reason, in the statuses this protocol says it with.

**OpenAI's own API is sent none.** A request to `api.openai.com` carries no breakpoints, and they are given up
before the first request, so no request is spent finding out, and a refusal that follows is read as a refusal of
the level, since no marks were sent. The observations below show a repeated prompt read from the cache with no mark
sent, and a `cache_control` that was sent answered 200 and not refused. The one marked request whose cache figure was
read is not comparable with an unmarked one, so whether a mark changes what is read is not known. The host a
request goes to decides this, compared as [BACKEND-19](#BACKEND-19) says, so a proxy keyed `openai` that reads the marks
is sent them, and an entry under another id that states OpenAI's endpoint is not. A `promptCacheTtl` rides on the marks
and is not sent there either.

**What is known of OpenAI's own API and these marks.** [BACKEND-31](#BACKEND-31) holds the cache figures its replies
state.

- Observed on 2026-10-27, one sample for each, in chat completions sent to `api.openai.com`. A `cache_control` of
  `{"type": "ephemeral"}` on a user text part, and the same with `"ttl": "1h"`, was sent with a `max_completion_tokens`
  and answered 200 by `gpt-4o-mini` and by `gpt-5.4-mini`, with the `prompt_tokens` of the same message sent without
  it in the sweep of [BACKEND-19](#BACKEND-19) (14 and 13), so it was not refused. A body in the shape this program builds for a proxy keyed `openai` (two marks, contents as blocks, 22 tools, streamed,
  no ceiling, 78404 bytes) was answered 200 by `gpt-4o-mini` about seven minutes after the first send of this
  program's body for `api.openai.com` (contents as strings, no marks, 78278 bytes) and reported 2816 `cached_tokens`
  of 16322; its marks were on the system message part and on the user message part. That body, sent about four
  minutes after its first send, had reported 16256 of 16322 ([BACKEND-31](#BACKEND-31)). The two figures are of two
  bodies sent at different times, once each, and are not compared. A field at the top of the body that the service
  does not know, sent with a `max_completion_tokens`, was refused with 400 and the error type `invalid_request_error`:
  by `gpt-4o-mini` with a null `code`, a null `param` and the message "Unrecognized request argument supplied:
  probe_unknown_field", and by `gpt-5.4-mini` with the code `unknown_parameter`, the `param` `probe_unknown_field` and
  the message "Unknown parameter: 'probe_unknown_field'.". That is the status and the type of the refusal of a level ([BACKEND-22](#BACKEND-22)).
- Observed on 2026-10-27, with no mark sent. A prompt sent again was read from the cache by each model tried except
  `gpt-5.5`: on the second request, or for `gpt-5-mini` streamed and `gpt-5.4-mini` on the third, sent about 21 and about
  42 seconds after the first reply ended. `gpt-5.5` read nothing in three requests, the last about 21 seconds after
  the first reply. The body this program sends to `api.openai.com`, which carries no mark, read 16256 of its 16322
  tokens when sent a second time about four minutes after the first ([BACKEND-31](#BACKEND-31)).
- Stated by OpenAI's published API description (version 2.3.0): a text content part has `type`, `text` and
  `prompt_cache_breakpoint`, an explicit mark for gpt-5.6 and later that this program does not send, and no
  `cache_control`.
- Not shown: a `cache_control` on a `tool` message part or on an assistant message part, on a `system` message part
  with none on the user message, in a request with tool results, or on a model other than the two named; and a field nested elsewhere that the
  service does not know.

**Remembered against the service as well as the model.** A model id says nothing about who serves
it: two gateways can offer the same name, and one of them can be the name Brave's own endpoint
answers to. A refusal recorded against the id alone would stop the asking everywhere one appeared.

**A gateway may be asked how long to keep it.** With a `promptCacheTtl` setting, `cache_control`
becomes `{"type": "ephemeral", "ttl": "1h"}` (or `"5m"`) on every mark of a request to a gateway.
Without one, the marks on the last tool definition and on the system prompt carry `"ttl": "1h"` and
the marks on the last thing the user said and on the answer carry none, for the reason
BACKEND-27 gives. A request to
Brave's own endpoint, which reads no such field, carries no lifetime either way. A request to
`api.openai.com` carries no
`cache_control`, so it carries no lifetime. The refusal rule is BACKEND-27's: a
gateway that refuses a request carrying a lifetime, the default hour included, is sent it again
without any lifetime and with the breakpoints, and is not sent one again for that model on that
service.

**Nothing here claims a service reads it.** What is established is that the request asks and that a
service refusing it with an invalid-request status does not cost the turn. A service that objects
some other way refuses the request as it would refuse any other, and the breakpoints are not what
gets dropped. Brave's aichat endpoint reports no cache figure at all, so an accepted breakpoint cannot be
told there from an ignored one, and BACKEND-31 is what would say otherwise for a service that states
one. Brave's premium gateway and OpenRouter (Amazon Bedrock behind it) took a `cache_control` on an
assistant message part without an HTTP 400 on any request of a benchmark run. A request carrying one
that a gateway refuses is sent again with no breakpoint and with the answer's content as the bare
string it was stored as, as `a_refused_request_carrying_the_answers_mark_is_asked_again_with_the_answer_unmarked`
pins. No other service has been observed to take
one: the parts observed above are a user part and a system part. The retry without breakpoints above is
what the request relies on if a service refuses it, at the cost that service is then sent no
breakpoints for that model, the prompt's included.

**A breakpoint carries no label and asks for nothing.** BACKEND-27's argument holds here unchanged:
it marks a prefix of a request already assembled, after every gate that decided what may be in it,
and which bytes a service kept from an earlier request cannot put a byte into this one that was not
sent.

`verified-by: bravebot_aichat::protocol::the_system_prompt_and_the_last_thing_the_user_said_are_marked`
`verified-by: bravebot_aichat::protocol::the_last_tool_definition_carries_a_breakpoint_with_the_lifetime_asked_for`
`verified-by: bravebot_aichat::lib::a_chosen_lifetime_goes_to_a_gateway_and_to_nothing_else`
`verified-by: bravebot_aichat::client::a_gateway_is_asked_an_hour_for_its_prefix_by_default_and_none_once_refused`
`verified-by: bravebot_aichat::client::both_requests_of_a_gateway_turn_send_the_same_tools_and_prompt_with_the_same_marks`
`verified-by: bravebot_aichat::lib::a_request_to_openais_own_api_is_sent_no_breakpoints_and_one_to_a_proxy_is`
`verified-by: bravebot_config::provider::openais_own_api_follows_the_host_a_request_goes_to_whatever_the_entry_is_called`
`verified-by: bravebot_config::provider::the_spellings_of_openais_host_are_its_own_api_and_another_host_or_port_is_not`
`verified-by: bravebot_aichat::client::a_lifetime_a_gateway_refuses_is_given_up_before_the_breakpoints_and_remembered`
`verified-by: bravebot_aichat::protocol::a_result_the_assistant_asked_for_is_not_marked`
`verified-by: bravebot_aichat::protocol::the_last_user_turn_is_marked_through_several_rounds_of_results`
`verified-by: bravebot_aichat::protocol::a_request_giving_up_its_conversation_marks_the_prompt_alone`
`verified-by: bravebot_aichat::protocol::a_turn_ending_in_a_picture_is_left_unmarked`
`verified-by: bravebot_aichat::protocol::the_words_after_a_picture_carry_the_mark`
`verified-by: bravebot_aichat::protocol::the_answer_the_previous_turn_ended_in_is_marked_in_front_of_the_notes_after_it`
`verified-by: bravebot_aichat::protocol::the_mark_rolls_to_the_newest_answer_and_the_request_never_passes_four`
`verified-by: bravebot_aichat::protocol::a_round_in_the_first_turn_marks_the_prompt_and_the_user_turn_alone`
`verified-by: bravebot_aichat::protocol::an_earlier_assistant_message_with_no_words_is_passed_over_for_one_that_has_some`
`verified-by: bravebot_aichat::protocol::a_request_giving_up_its_conversation_marks_no_assistant_message`
`verified-by: bravebot_aichat::protocol::the_answers_mark_asks_for_the_conversations_lifetime`
`verified-by: bravebot_aichat::protocol::a_picture_in_the_last_user_turn_does_not_stop_the_answer_before_it_being_marked`
`verified-by: bravebot_aichat::protocol::a_result_in_front_of_the_user_turn_is_passed_over_for_the_assistant_message_before_it`
`verified-by: bravebot_aichat::protocol::a_lifetime_asked_of_the_conversation_alone_is_a_lifetime_stated`
`verified-by: bravebot_aichat::protocol::a_marked_body_changes_nothing_but_the_messages_and_the_last_tools_mark`
`verified-by: bravebot_aichat::protocol::a_marked_block_is_the_block_it_came_from_and_the_mark`
`verified-by: bravebot_aichat::protocol::an_empty_turn_is_left_alone`
`verified-by: bravebot_aichat::client::the_request_asks_the_service_to_cache_the_prefix_it_will_be_sent_again`
`verified-by: bravebot_aichat::client::a_request_refused_on_its_contents_is_asked_again_without_the_breakpoints`
`verified-by: bravebot_aichat::client::a_refused_request_carrying_the_answers_mark_is_asked_again_with_the_answer_unmarked`
`verified-by: bravebot_aichat::protocol::a_lifetime_asked_of_the_answers_mark_alone_is_a_lifetime_stated`
`verified-by: bravebot_aichat::client::a_service_that_refused_the_breakpoints_is_not_asked_for_them_again`
`verified-by: bravebot_aichat::client::a_refusal_on_one_service_does_not_stop_the_asking_on_another`
`verified-by: bravebot_aichat::client::a_refusal_the_retry_did_not_fix_is_not_remembered`
`verified-by: bravebot_aichat::client::a_level_a_gateway_refuses_costs_the_field_and_not_the_turn`
`verified-by: bravebot_aichat::client::a_request_the_server_refused_is_not_sent_again_unchanged`
`verified-by: bravebot_agent::turn::a_turn_without_attachments_sends_the_prompt_and_nothing_beside_it`

<a id="BACKEND-33"></a>
### BACKEND-33: an `env` block names these thirty variables

The `env` block of a settings file sets variables under their own names, and these are the names
something reads:

| Name | What it decides |
|---|---|
| `SERVICES_KEY_AICHAT` | the key a request to Brave's endpoint is signed with |
| `BRAVE_SERVICES_KEY_ID` | which key that signature is checked against |
| `BRAVE_AI_CHAT_ENDPOINT` | the host Brave's endpoint is reached at |
| `BRAVE_AI_CHAT_PREMIUM_ENDPOINT` | the host the premium key is presented to, in place of the one compiled in |
| `BRAVEBOT_DEFAULT_MODEL` | which model answers before anybody has chosen one, read from the person's own layers alone |
| `BRAVEBOT_CONTEXT_BUDGET` | how many prompt tokens a conversation may reach before it is shortened |
| `BRAVEBOT_OUTPUT_BUDGET` | how many tokens one reply may run to before the service cuts it off |
| `BRAVEBOT_USE_BEDROCK` | `1` to reach models through somebody's own AWS account |
| `AWS_REGION` | which region that account is reached in |
| `AWS_PROFILE` | which profile in the AWS configuration names the credentials to sign with |
| `AWS_BEARER_TOKEN_BEDROCK` | a Bedrock API key, sent as `Authorization: Bearer` in place of a signature ([BACKEND-77](#BACKEND-77)); once stated, its value is in no `Debug` text, no `doctor` line, no trace and no error |
| `ANTHROPIC_DEFAULT_OPUS_MODEL` | the model the tier word `opus` names |
| `ANTHROPIC_DEFAULT_SONNET_MODEL` | the model the tier word `sonnet` names |
| `ANTHROPIC_DEFAULT_HAIKU_MODEL` | the model the tier word `haiku` names |
| `BRAVEBOT_BEDROCK_MAX_RETRIES` | how many times a request to that account is sent again, at most 7, where `0` sends each request once ([BACKEND-55](#BACKEND-55)) |
| `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` | how many milliseconds a reply from that account may go quiet before it is given up on, at most 600000 ([BACKEND-55](#BACKEND-55)) |
| `GOOGLE_API_KEY` | the key a request to Google Vertex AI is sent with |
| `GOOGLE_CLOUD_PROJECT` | the Google Cloud project that request is made under, where there is one |
| `VERTEX_LOCATION` | the location it is made in, where that is not `global`, and not read with no project |
| `AZURE_RESOURCE_NAME` | the Azure OpenAI resource a request is made to, where the `azure` entry names none ([BACKEND-79](#BACKEND-79)) |
| `AZURE_API_KEY` | the key a request to Azure OpenAI is sent with |
| `BRAVEBOT_CLIENT_CERT` | the file holding the certificate this process presents to a server that asks for one in a TLS handshake ([NET-11](network-egress.md#NET-11)) |
| `BRAVEBOT_CLIENT_KEY` | the file holding that certificate's private key |
| `BRAVEBOT_CLIENT_KEY_PASSPHRASE` | the passphrase that opens an encrypted key; once stated, its value is in no `Debug` text, no `doctor` line, no trace and no error |
| `SSL_CERT_FILE` | a bundle of certificate authorities to trust in place of the built-in set |
| `SSL_CERT_DIR` | a directory of them |
| `ALL_PROXY` | the proxy every request is routed through, ahead of the two below |
| `HTTPS_PROXY` | the proxy, where `ALL_PROXY` is not set |
| `HTTP_PROXY` | the proxy, where neither is set |
| `NO_PROXY` | the hosts the proxy is not used for |

The last six rows are the network names. Three more rows are the Google names, two are the Azure names, and seven are the
Bedrock names: `BRAVEBOT_USE_BEDROCK`, `AWS_REGION`, `AWS_PROFILE`, `AWS_BEARER_TOKEN_BEDROCK` and the three
`ANTHROPIC_DEFAULT_*_MODEL` tiers. The key is a credential and no destination: it is read from the
person's own layers alone because a checkout that supplied one would decide which key a request to the
person's account carries, and it turns nothing on, since Bedrock is on only where `BRAVEBOT_USE_BEDROCK`
is `1` and a region is held. The two `BRAVEBOT_BEDROCK_*` rows are a further set of two, the
Bedrock patience names: they choose no account, and state how many times a request to the account
the other names configure is sent again and how long a reply from it may go quiet. They are held to
the bounds a `provider` entry's `maxRetries` and `idleTimeoutMs` are ([BACKEND-55](#BACKEND-55)): a
value that is not a whole number states nothing, a count above 7 is 7, a gap above 600000 is
600000, and a gap of `0` states nothing, while a count of `0` is a statement. The endpoint rows,
`BRAVE_AI_CHAT_ENDPOINT` and
`BRAVE_AI_CHAT_PREMIUM_ENDPOINT`, are a further set, and `BRAVEBOT_DEFAULT_MODEL` is a set of one
name. Three more rows, naming the certificate this process presents to a server that asks for one
in a TLS handshake, the key that answers for it and the passphrase that opens an encrypted key, are
the client certificate names ([NET-11](network-egress.md#NET-11)): a checkout that named them would
choose which certificate identifies this machine to a host it talks to, and the passphrase is held
to a further rule than a layer restriction: once stated, its value is in no `Debug` text, no
`doctor` line, no trace and no error. All eight come from the person's own layers
alone, the user's settings file and the file the command line named, wherever it sits
([PERM-14](permissions.md#PERM-14)).
The project and local files arrive with a clone, and a proxy or an authority they chose would decide
where conversation content is sent and who may read it, a Google key or project, an Azure resource or key, or an AWS account,
region, profile or tier model, they chose would decide which account receives it, a retry count or an
idle gap they chose would raise the requests billed to the person's account or hold their turn on a
dead connection, an endpoint
they chose would decide which host receives the conversation and which host the premium key is
presented to, a certificate they chose would decide which host this machine identifies itself to,
and a default model they chose would decide which of the person's configured services
receives it, a `provider` entry's gateway or Brave's. So one of these twenty-six names in either file is reported by `doctor` with the file
that wrote it and decides nothing, and it does not displace what a layer entitled to state it said.
That holds for the `model` key too ([BACKEND-11](#BACKEND-11)), so a checkout names a model by no
spelling. `doctor` reports the default model's ignored file with the model, and the network names
with the network.
The set a machine-level file may pin ([BACKEND-38](#BACKEND-38)) is the six Bedrock names that choose a
destination (not `AWS_BEARER_TOKEN_BEDROCK`) and the two
endpoints, so every pinnable name is read from the person's layers alone. A build that carries an
endpoint outranks the file, as for every name ([BACKEND-35](#BACKEND-35)), and a source build
carries none, so a source build reaches an endpoint only through the person's own file or an
exported variable. An exported variable still wins, as for every name here, and each of the
two answers comes whole from one place: [NET-7](network-egress.md#NET-7) and
[NET-8](network-egress.md#NET-8) say how. The names are spelled as the environment spells them in
upper case, and a lower-case spelling is not read from a file.

`AWS_REGION` is written into the host a Bedrock request is signed for and sent to, so it names a
region only as lowercase letters, digits and `-` starting with a letter or a digit, the characters
a Google location is held to ([BACKEND-49](#BACKEND-49)). A value with any other character, `/`,
`@`, `?`, `#`, `:` and `.` among them, configures no account, as an absent one does. That holds for
every layer that may set the name and for an exported variable, and the
`options.region` of a `provider` entry is held to it too ([BACKEND-29](#BACKEND-29)).

A region refused for what it holds is named by `doctor` with the value as written and where it
was written: the exported variable, the `env` block of a settings file (with the path of that
file) or the machine-level file that pinned it, while the switch is on, or the `amazon-bedrock`
entry under `provider`, whether or not the switch is on. Nothing else the entry holds is printed, the value is drawn with its control characters
replaced, and nothing is decided from it. A blank region is absence rather than a refusal, a region
from `AWS_REGION` with the switch off is not reported, and a `provider` entry that a machine-level `provider` block
replaced is not reported either, being never read.

A gateway is not configured from this block: it is a `provider` entry, whose shape BACKEND-13
states and whose credential BACKEND-16 names. The three Google names are the one exception, and only
together: BACKEND-50 says when they name a service. The top-level `model` key is not one of these either, being a
choice rather than a variable, and BACKEND-11 is what ranks it.

**Why.** A configuration surface that is described but never named is one nobody can use without
reading the source. Anything written *about* this system (the site somebody installs it from, a
message telling a person what to set) is written from what is stated here, so a backend whose
variables are named nowhere is a backend that reaches people undocumented however completely its
behaviour is specified. Naming them is also what makes the set reviewable: a thirty-first variable is
a change to this table, which a person reads, rather than a constant added to a file nobody is
asked to look at.

The AWS names keep the spelling another tool already gave them, and the switch, the default model
and the two budgets carry this program's own prefix, for the reason BACKEND-24 gives about the file as a whole: a block
copied from elsewhere should work unedited, while a name that decides what *this* program does
belongs to this program and must not collide with whatever else a shared shell profile wanted.

The region is checked because the host is built from it. A
file names only the region, and the rest of the host is compiled in, so a value that passes the
check gives a host under `amazonaws.com`.

`verified-by: bravebot_config::lib::every_name_a_settings_block_may_set_reaches_the_configuration`
`verified-by: bravebot_config::settings::an_env_block_is_read`
`verified-by: bravebot_config::settings::a_proxy_and_an_authority_in_the_persons_own_file_are_handed_over`
`verified-by: bravebot_config::settings::a_checkouts_proxy_and_authority_are_reported_and_never_handed_over`
`verified-by: bravebot_config::settings::a_checkouts_files_do_not_choose_the_default_model_and_the_persons_own_do`
`verified-by: bravebot_config::lib::a_checkouts_default_model_does_not_reach_the_configuration`
`verified-by: bravebot_cli::running::doctor_names_the_file_of_a_checkouts_default_model_that_decides_nothing`
`verified-by: bravebot_config::settings::a_checkouts_proxy_alone_leaves_nothing_handed_over_and_its_other_names_alone`
`verified-by: bravebot_config::settings::a_checkouts_google_names_configure_no_service_and_the_persons_own_still_do`
`verified-by: bravebot_config::settings::a_named_file_states_the_network_wherever_it_sits`
`verified-by: bravebot_config::settings::a_blank_or_non_string_network_value_states_nothing`
`verified-by: bravebot_agent::transport::the_settings_and_the_transport_name_the_same_variables`
`verified-by: bravebot_agent::transport::a_proxy_in_the_persons_file_is_the_one_a_client_carries_and_a_checkouts_is_not`
`verified-by: bravebot_config::bedrock::a_region_that_would_move_the_request_configures_nothing`
`verified-by: bravebot_config::bedrock::a_region_from_lookup_refuses_is_the_one_refused_region_reports`
`verified-by: bravebot_config::lib::a_refused_region_in_the_env_block_is_recorded_as_the_env_block`
`verified-by: bravebot_config::lib::a_refused_region_in_the_env_block_is_recorded_with_the_file_that_wrote_it`
`verified-by: bravebot_config::lib::a_refused_region_that_was_exported_is_recorded_as_exported_over_the_file`
`verified-by: bravebot_config::lib::a_refused_region_that_is_not_in_an_env_block_names_no_env_file`
`verified-by: bravebot_config::lib::a_refused_region_the_machine_pinned_is_recorded_as_managed`
`verified-by: bravebot_config::lib::a_region_nothing_refused_is_not_reported`
`verified-by: bravebot_cli::running::doctor_names_a_refused_bedrock_region_and_the_env_block_that_wrote_it`
`verified-by: bravebot_config::bedrock::a_region_holding_only_the_characters_aws_uses_is_accepted`
`verified-by: bravebot_config::settings::a_checkouts_bedrock_names_configure_no_account_and_the_persons_own_still_do`
`verified-by: bravebot_config::settings::a_checkouts_endpoints_configure_no_host_and_the_persons_own_still_do`
`verified-by: bravebot_config::lib::a_checkouts_endpoints_reach_neither_host_and_the_persons_own_sources_do`
`verified-by: bravebot_cli::running::doctor_names_the_file_of_a_checkouts_endpoints_that_decide_nothing`
`verified-by: bravebot_config::settings::no_pinnable_name_is_decided_by_a_checkouts_files`
`verified-by: bravebot_config::settings::the_persons_own_files_decide_every_pinnable_name`
`verified-by: bravebot_config::settings::the_network_and_google_names_are_person_only`
`verified-by: bravebot_config::settings::a_checkouts_file_never_wins_a_network_or_google_name`
`verified-by: bravebot_config::settings::the_client_certificate_names_are_person_only`
`verified-by: bravebot_config::settings::a_checkouts_file_never_wins_a_client_certificate_name`
`verified-by: bravebot_agent::transport::the_settings_and_the_transport_name_the_same_client_certificate_variables`
`verified-by: bravebot_agent::transport::a_client_certificate_in_the_persons_file_reaches_the_transport_and_a_checkouts_does_not`
`verified-by: bravebot_cli::running::doctor_names_the_settings_file_that_states_a_client_certificate_and_ignores_a_checkouts`

<a id="BACKEND-34"></a>
### BACKEND-34: a settings value is a string, and anything else is not a value

Every value in a settings block is a JSON string. A name spelled with a number, a boolean, a null, a
list or an object holds nothing, and holds nothing in the layers underneath it either: the closest
layer that spelled the name is the layer that answered for it. Every other name in that file is
unaffected.

A block spelled as anything but a block is answered for the same way, one level up. A layer whose
`env` is a number, a string, a list or a null sets no variable, and no variable is read from the
layers under it either. The file still parses, so this is not the failed-layer case BACKEND-24
describes, and the other blocks in it are read as they would have been.

**Why.** What a variable takes is a string, and JSON has a distinct spelling for each of the other
kinds. Coercing one invents a spelling the writer did not choose, `1` and `true` being far from
obviously `"1"` and `"true"` to whoever reads the value back later, and the values here are hosts
and credentials, where a guess about spelling is a guess about where a request goes. Dropping the name
rather than the file keeps the damage to the thing that was mistyped, since the rest of the file
still describes a working backend.

A weaker layer is not fallen through to because the name was answered, by the file closest to the
work. Falling through would make a typo in a checkout resolve quietly to a value from a file the
person was not looking at, which is the one outcome worse than the name being unset. That is the
reason the same thing happens to a whole block, and it is also where the rule costs the most: a
single mistyped `env` takes a person's own variables away with the checkout's.

`verified-by: bravebot_config::settings::a_value_that_is_not_a_string_is_left_out`
`verified-by: bravebot_config::settings::a_value_that_is_not_a_string_leaves_the_name_unset_in_every_layer`
`verified-by: bravebot_config::settings::a_block_that_is_not_a_block_leaves_no_names_under_it`
`verified-by: bravebot_config::settings::a_model_that_is_blank_or_not_a_string_names_nothing`
`verified-by: bravebot_config::settings::a_block_that_is_not_a_block_leaves_the_rest_of_its_file_read`

<a id="BACKEND-35"></a>
### BACKEND-35: an exported variable, then the build, then the file

For every name but the top-level `model` key, a value exported into the process environment outranks
one this binary was built with, which outranks the `env` block. A variable exported blank does not
displace a value the build carries; where the build carries none, the blank is what the
configuration holds, so a missing credential is reported as empty rather than as absent.

**Why.** An exported variable is the most specific thing a person said, and a file that overrode it
would make `AWS_PROFILE=other bravebot` do nothing. The build sits above the file so that a released
binary reaches the host it was given and signs with the credentials it was given, whatever the
`.bravebot` directory of the checkout somebody happens to be working in says. That layer is the
easiest thing on the machine to write to, which is the same reason BACKEND-1 gives for a file
granting no capability at all.

On a binary built with nothing, which is a source build, the file is what answers for what the build
would have carried. A project layer can name the key id and the signing key. It cannot name either
endpoint, which is read from the person's own layers alone ([BACKEND-33](#BACKEND-33)), so a source
build with no endpoint in the person's own file or environment has none. That is the case the file
exists for, and what a project layer naming the key id or the signing key costs is under Known costs.

BACKEND-11 is the one exception and says why: a `model` key ranked here would lose to the baked-in
default on every binary anybody was given, and an exported default would outrank every `model` key
on a machine whose `.envrc` sets one. A name a machine-level file pinned is resolved from that
file and from none of these three, which is BACKEND-38.

`verified-by: bravebot_config::lib::the_environment_outranks_the_settings_file`
`verified-by: bravebot_config::lib::a_baked_in_value_outranks_the_settings_file`
`verified-by: bravebot_config::lib::the_settings_file_applies_when_the_environment_is_silent`
`verified-by: bravebot_config::lib::a_blank_variable_does_not_shadow_a_built_in_value`
`verified-by: bravebot_config::lib::a_blank_variable_survives_when_nothing_was_built_in`
`verified-by: bravebot_config::lib::an_exported_value_outranks_the_build_which_outranks_the_file`
`verified-by: bravebot_config::lib::a_blank_export_hides_the_file_but_not_the_build`
`verified-by: bravebot_config::lib::a_checkouts_endpoints_reach_neither_host_and_the_persons_own_sources_do`

<a id="BACKEND-36"></a>
### BACKEND-36: a name nothing reads is kept and decides nothing

Every name an `env` block sets is read into the settings and reported by `doctor` among the names
that file set, whether or not anything consults it. A name outside BACKEND-33's table decides
nothing: it configures nothing, it is not an error, and, like every name in the block, it is not
exported. The switch that hands this agent's own credentials back to a program it starts is read
from the process environment alone, so a file spelling that name changes nothing about what a
subprocess is given.

**Why.** This is the person's own configuration surface and a file people copy between tools, so it
holds names written for something else and names written for a later version of this one. Refusing
one would make a settings file from a newer release stop an older binary from starting, and
discarding one silently would make a typo and a forward-looking entry look identical to whoever is
debugging it, which is why `doctor` reports the names rather than only the ones that landed.

A top-level key beside the ones this build reads is kept on the same terms. The rest of the file
applies, the key configures nothing and restricts nothing, and `doctor` and the session as it opens
name it with the file that set it, every file that set one being named, and `doctor` lists them
weakest first. The key is reported and what it was set to is not. A variable in `env` is not
reported this way, being named already among the names the file set.

A key inside `permissions`, `sandbox.filesystem` or `run` that this build does not read is reported
the same way, spelled with the block that leads to it (`run.scrubenv`,
`sandbox.filesystem.denyread`). A misspelling of a key those blocks read restricts nothing and reads
to whoever wrote it as a restriction in force. `permissions.defaultMode` is read and acted on by
nothing ([permissions.md](permissions.md)), and is not reported. `permissions.startInAuto` is read
([AUTO-1](auto-mode.md#AUTO-1)) and is reported by `doctor` only where a layer that may not name it did. Claude Code's
`permissions.disableBypassPermissionsMode` is reported with the key this build reads for the same
purpose, `permissions.bypassUnreachable` ([PERM-17](permissions.md#PERM-17)), since a block copied
out of `~/.claude/settings.json` arrives holding it and the bypass mode stays reachable.

That holds because the reason above is about the file rather than about the `env` block. The file is
documented as largely the shape of another tool's, so a block pasted from one arrives holding
`hooks` or `statusLine`, and the first reads to whoever wrote it as a check in force. Reporting the
key is also why the report still passes: a key written for a later release stopping an older binary
is the refusal this clause exists to avoid, and a report that failed on one would be that refusal
by a longer route.

Keeping a name is not the same as acting on one, and the distance between the two is the whole of
what makes the file safe to read. A block that could switch off credential scrubbing would be a
block that hands this agent's secrets to every command it runs, decided by whatever last edited a
file in a checkout.

A key written twice in one object of one file, at any depth, is a mistake of the same kind and is
read and reported the same way. A parser that keeps the last value says nothing, and would let a
second snippet pasted below the first erase the first one's `deny` without a word. Two blocks
written under one key are combined name by name, so a later `{}` erases nothing. A repeated list
that only refuses keeps the entries of both, earlier first: `permissions.deny` and
`permissions.ask`, `models.deny`, `mcp.deny`,
`sandbox.filesystem.denyRead` and `denyWrite`, `sandbox.network.deniedHosts` and `run.scrubEnv`. A
repeated `models.allow` or `mcp.allow` keeps the entries both lists name, since it bounds what may be
requested or started and the second list must not widen what the first allowed. Any other repeated
key, `allow` lists that grant reach and scalars among them, is read as the later value, and a list
that only refuses or bounds beside a value that is not a list is kept. A repeat is named by `doctor`
and by the session as it opens, with the file and the key path, as `permissions.deny` or `hooks[0].command` for an element of an
array, for the managed file and for every settings file, and what the keys were set to is not
printed. A key written once in each of two files is the layering and is not a repeat. Every value
the combining sets aside is held by the parsed document and cleared with it.

The settings are still read whole: a repeat is a note and not a failure, on the reasoning above.

The session names each unread key, each repeated key and each managed `retrieval` value that pins
nothing ([retrieval.md](retrieval.md)) as it opens, before the first prompt, once each and in the
sentences `doctor` uses: the key path or the managed value and the file, each control character
drawn as its picture ([layering.md](layering.md)), and never what the key was set to. The terminal
interface, the session in lines (a background session included), a one-shot run (on stderr, before
the task), the desktop window's note about the settings in force and an editor's session over the
Agent Client Protocol (as messages before the reply to its first prompt) do this. The sentences are
made in one place that all of those and `doctor` share, so they cannot come to word one differently.
A front end calls one function of that place, which reads the managed layer the machine holds
itself and takes no layer from its caller, so a front end cannot pass an empty layer and a key the
managed file wrote twice and a managed `retrieval` value that pins nothing are named as the person's
own are. `doctor` loads the layer once for its whole report and names all of them whether or not
the configuration can be used, since no session opens to name them where it cannot. The managed
file's `mcp.allow` and `mcp.deny` entries that match no server are named when the
servers are reached ([mcp-servers.md](mcp-servers.md)).

`verified-by: bravebot_config::lib::a_name_nothing_consults_changes_nothing`
`verified-by: bravebot_config::settings::a_name_this_crate_does_not_know_is_still_read`
`verified-by: bravebot_config::settings::the_names_are_reportable_and_the_values_are_not`
`verified-by: bravebot_config::settings::a_key_beside_the_ones_this_build_reads_is_named_with_the_file_that_set_it`
`verified-by: bravebot_config::settings::a_key_this_build_reads_is_never_reported_as_unread`
`verified-by: bravebot_config::settings::a_key_inside_a_restricting_block_that_nothing_reads_is_named_with_its_block`
`verified-by: bravebot_config::settings::a_key_unread_inside_a_block_is_named_in_every_file_that_set_it`
`verified-by: bravebot_config::settings::a_variable_nothing_consults_is_named_among_the_names_and_not_as_an_unread_key`
`verified-by: bravebot_cli::running::doctor_names_a_top_level_key_it_does_not_read`
`verified-by: bravebot_cli::running::doctor_names_a_restriction_that_names_nothing`
`verified-by: bravebot_config::managed::a_models_block_written_twice_keeps_the_deny_of_either_and_is_reported`
`verified-by: bravebot_config::managed::a_deny_list_written_twice_keeps_every_entry_of_both`
`verified-by: bravebot_config::managed::a_permissions_deny_list_written_twice_keeps_the_rule_pinned`
`verified-by: bravebot_config::managed::a_model_allow_list_written_twice_allows_only_what_both_name`
`verified-by: bravebot_config::managed::a_server_allow_list_written_twice_allows_only_what_both_name`
`verified-by: bravebot_config::managed::a_server_deny_list_written_twice_refuses_what_either_names`
`verified-by: bravebot_config::managed::a_deny_list_repeated_as_something_else_is_not_lost`
`verified-by: bravebot_config::managed::a_file_that_writes_each_key_once_reports_no_repeat`
`verified-by: bravebot_config::settings::a_key_a_file_writes_twice_is_named_with_the_file_and_the_key_path`
`verified-by: bravebot_config::settings::a_key_in_two_layers_or_once_in_a_file_is_not_a_repeat`
`verified-by: bravebot_config::settings::a_file_whose_only_fault_is_a_repeat_is_not_read_as_no_settings`
`verified-by: bravebot_config::settings::a_rule_list_written_twice_in_one_file_keeps_every_rule`
`verified-by: bravebot_config::settings::a_key_that_does_not_only_refuse_keeps_the_later_value_and_is_reported`
`verified-by: bravebot_config::settings::every_list_a_repeat_unions_still_refuses_what_either_write_names`
`verified-by: bravebot_config::settings::a_value_a_repeat_sets_aside_stays_in_the_document_to_be_cleared`
`verified-by: bravebot_config::settings::a_deeply_nested_file_is_refused_and_an_ordinary_one_reads_as_before`
`verified-by: bravebot_cli::running::doctor_names_a_key_written_twice_in_a_settings_file`
`verified-by: bravebot_cli::doctor::doctor_names_a_key_a_settings_file_and_the_managed_file_wrote_twice`
`verified-by: bravebot_cli::doctor::doctor_names_no_repeated_key_for_files_that_write_each_key_once`
`verified-by: bravebot_cli::running::doctor_names_a_dropped_key_when_the_configuration_has_an_error`
`verified-by: bravebot_agent::dropped_keys::an_unread_key_is_said_with_its_key_path_and_file_and_never_its_value`
`verified-by: bravebot_agent::dropped_keys::the_bypass_key_claude_code_writes_is_said_with_the_key_that_does_its_job`
`verified-by: bravebot_agent::dropped_keys::the_key_and_the_file_are_drawn_without_a_control_character`
`verified-by: bravebot_agent::dropped_keys::the_desktop_spells_a_key_and_a_file_that_hold_a_character_that_draws_as_nothing`
`verified-by: bravebot_agent::dropped_keys::a_repeated_key_is_said_with_the_file_that_wrote_it_and_no_value`
`verified-by: bravebot_agent::dropped_keys::a_session_start_says_each_kind_once_in_doctors_sentences`
`verified-by: bravebot_cli::plain::the_opening_names_each_dropped_key_once_in_doctors_sentences_and_no_value`
`verified-by: bravebot_cli::plain::the_opening_says_nothing_about_dropped_keys_where_every_key_was_read`
`verified-by: bravebot_cli::plain::the_opening_draws_a_dropped_key_with_an_escape_in_it_as_pictures`
`verified-by: bravebot_tui::app::tests::backends_models::the_startup_notes_name_each_dropped_key_once_in_doctors_sentences_and_no_value`
`verified-by: bravebot_tui::app::tests::backends_models::the_startup_notes_say_nothing_about_dropped_keys_where_every_key_was_read`
`verified-by: bravebot_tui::app::tests::backends_models::a_session_begun_says_what_its_managed_layer_dropped`
`verified-by: bravebot_cli::plain::a_hosted_start_says_what_its_managed_layer_dropped`
`verified-by: bravebot_cli::finish::a_one_shot_run_says_what_its_managed_layer_dropped`
`verified-by: bravebot_cli::running::a_one_shot_run_names_the_keys_its_settings_dropped_on_stderr`
`verified-by: bravebot_config::managed::a_test_names_the_managed_file_for_its_own_thread_only`
`verified-by: bravebot_ui_bridge::rules::a_key_nothing_reads_and_a_key_written_twice_are_reported_to_the_front_end`
`verified-by: bravebot_ui_bridge::rules::what_a_managed_layer_dropped_is_reported_to_the_front_end`
`verified-by: bravebot_ui_bridge::acp::a_session_an_editor_opens_is_told_the_keys_its_settings_dropped`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/settings-rules.test.mjs renders the rules banner from a payload carrying droppedKeys, holds a payload with one to being a setting not in force and counted in the banner's summary, holds each sentence to being drawn as text and never as markup, and holds a payload with none, as an older bridge sends, to saying nothing, and make check-ui runs it)`

<a id="BACKEND-37"></a>
### BACKEND-37: failures carry safe reasons and measured request counts

Backend failures report a fixed category, an HTTP status when known, and the number of requests
handed to egress. The count includes retries and capability probes for streamed and whole replies.
A failure before egress has zero attempts; an uncounted error has an unknown count. A retry announced
before backoff does not count until it starts. Cancelling that wait retains the requests already sent.

Categories come from structured errors. Error bodies, headers, credentials, URLs, and raw transport
messages do not enter these details. Processor failures use a fixed category in their tool results;
delegate failures tell the planner that the delegate did not finish and nothing about the failure
beyond that, except that a delegate that ended rate-limited, unavailable, transport or incomplete is
told so in a sentence this driver writes for each of the four categories. The first two say that
starting the same delegate again meets the same limit. The other two say that no refusal came from
the service, that starting the same delegate again on the same task may meet the same silence or
stop, and that the task should be split so that each delegate makes smaller replies or writes
([DELEGATE-26](delegation.md#DELEGATE-26)). A transport ending also says which part of the request
ended: the connection could not be made or failed, the reply did not begin within the time it was
given, or the reply went quiet for longer than the gap allowed. One that ended on the connection is
not told to split the task, since smaller replies do not help a connection that failed. An
incomplete ending whose reply began and then went quiet past the gap says so. The sentence is
chosen from the closed category name the trail records and the closed name of the cause, which the
trail does not record ([TRACE-8](trace.md#TRACE-8)), so no word of the service's answer is carried,
and every other category is still not named to the planner. A delegate whose answer did not fit its
declared shape ends under the cause `answer-refused`, which is not a backend category, and is told
the one fixed sentence of [DELEGATE-65](delegation.md#DELEGATE-65). A delegate that was stopped, or whose
thread the driver lost, did not fail in this sense, and
[DELEGATE-26](delegation.md#DELEGATE-26) says which fixed sentence the planner is told for it. A
delegate the person stopped whose last request then failed is told that the person stopped it
([DELEGATE-25](delegation.md#DELEGATE-25)), before the failure's own sentence where its category
has one. A delegate ends transport when a request did not
reach the service, when the connection was dropped or went silent before any of the reply's body
arrived (including the Bedrock case below), when the time to begin a reply that was streamed ran
out, and when a redirect chain did not end or named no location. It ends incomplete when any of the
reply's body arrived and the reply then stopped, went silent for longer than the gap allowed or ran
out of time, and when a reply asked for whole was still being written at the time its request stated
for it, whether or not any of it had arrived. The endings are set out under "Each ending of a
request" below. Where the run had spent its round bound, the
driver's own count of that bound is said too ([DELEGATE-26](delegation.md#DELEGATE-26)), which is a
number this process fixed before the run started rather than anything read out of the answer that
failed. Compaction failure messages also use the category, except that one that failed on the
ChatGPT account says that failure's sentence ([CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8)). These
paths do not copy raw backend errors into the conversation.

A refused failure also carries the request fields the attempt driver left out after the service
refused the request (the service tier, effort, cache lifetime, cache marks, the assumed reply limit,
tool arguments as written, shown thinking), in the order it gave them up, and the backend that sent the requests
(the Brave endpoint, AWS Bedrock, a configured gateway, the ChatGPT account or the xAI account). The
line says them after the status and before the count, names the setting that changes a field where
one exists (`options.serviceTier`, `promptCacheTtl`, `/effort`, `BRAVEBOT_OUTPUT_BUDGET`), and ends with the next step:
another model with `/model`, or `bravebot doctor` for the endpoint and the diagnostic log location.
The pointer does not claim that either shows the service's error text, which neither holds
([DIAG-1](diagnostic-log.md#DIAG-1)). The fields and the backend are chosen by this program from
closed sets: the fields from the concession the driver gave up, the backend from the variant that
sent the request. Neither is read from a reply, a header or an address, and the request count still
includes every request sent, concessions among them.

Every backend takes a tool name of 1 to 64 letters, digits, `_` and `-` and refuses the whole
request for another, so each wire spells the name of every call it sends through one function that
returns the name where it fits and the fixed word `unknown_tool` where it does not
([TOOL-3](tools/tool-surface.md#TOOL-3)). The result that answers the call is matched by the call's
id, and where a wire matches by name (Gemini), by the same spelled name. A name is never cut to
fit.

A refused failure whose turn got no answer, after an earlier turn that got none was refused as
written on another model, ends with a different next step: another model refused the same
conversation, so the stored conversation may be what is refused. It names `/compact`, which replaces
the conversation with a summary, or a new session, and `bravebot doctor`, and does not name `/model`.
The inputs are the category, the status class, the model names the person configured or chose, and
whether the turn got an answer, all of which the driver holds. Nothing the service wrote is read.
The driver keeps the names of the models that refused a turn that got no answer, in memory and not in
the record, and forgets them when a turn gets an answer. The sentence is fixed text of the
catalog, and the commands in it are typed unchanged in every language. The same
model refusing twice is not marked, since that says nothing about the conversation. The note to the
planner does not hold it.

The line also names the model the turn ran on, after the backend: the name the person configured
or chose (the turn's `model` setting, or the configured default), as the driver holds it. It is
not the name sent on the wire, which a gateway may map to another, and it is never taken from a
reply, a header or a URL. The name is the person's own text, so the session layer writes any
character that draws as nothing or moves the cursor as a visible picture or code point before the
line is stored or shown, and every front end gets the same safe text. A turn with no model name
says no model. Only the refused category names the model and the backend.

A failure of the category transport says which part of the request it ended, chosen by the network
layer from the kind of error the transport raised (the variant of the transport's timeout, or the
kind of an I/O error) and never from its text, which is the same for every timeout: the request
could not connect, the reply did not begin within the time it was given, or the reply went quiet for
longer than the gap allowed. The last names the gap in force for the backend that sent the request:
the `idleTimeoutMs` of its `provider` entry or `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` where the person
stated one, and the network layer's default otherwise ([BACKEND-55](#BACKEND-55)), in milliseconds
under a second, in whole seconds under two minutes and in whole minutes from there, each rounded down,
since the line says the reply went quiet for longer than it. The line then names the settings that
change it, chosen
as for a rate limit by where the backend states its retry count. A request to a `provider` entry
that could not connect is told `retryWindowMs` and `maxRetries`, and one whose reply went quiet is
told `idleTimeoutMs` and `maxRetries`. A request to an AWS account reached through the tier
variables is told `BRAVEBOT_BEDROCK_MAX_RETRIES`, and `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` where the
reply went quiet, and no window, since it has no setting for one. A request to any other backend is
told no setting. A reply that did not begin is told no setting and no gap, because neither setting
lengthens that wait. A request the client does not send again whatever its retry count says is told
no retry count: a failure the network layer marked as not worth another attempt, and a Bedrock reply
that went quiet while the service may have been holding a tool's arguments back. A reply of either
that went quiet is told the gap's setting alone (`idleTimeoutMs`, or
`BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS`) and that the request is not sent again, and a connection that
failed that way is told no setting. A transport failure that ended none of the three parts (a reply
larger than a reply is read to, a request whose thread ended without a reply, a redirect chain that
did not end) carries no cause, and its line says that the request did not get through and names no
setting. The line ends by saying that a new message continues from what was already
done. An incomplete reply that began and then went quiet past the gap is told the same cause, gap
and settings, and keeps its category. A stream to this machine that asked to be waited on is held
to no gap ([NET-10](network-egress.md#NET-10)), so it is never told it went quiet past one. The
cause, the gap and the settings come from the kind of error, the person's own configuration and the
variant that sent the request, never from a reply, a header or an address.

Both the line and the note to the planner take the settings they name from one choice in
`bravebot-agent` (`Diagnosis::transport_remedy`), so the two cannot name different settings for the
same failure.

The note to the planner after a failed turn holds the category and the count. For a transport
failure, and for an incomplete reply that went quiet past the gap, it also holds the cause, the gap
in force and the settings named above, and for a transport failure the sentence that a new message
from the person continues from what was already done ([TURN-13](turns.md#TURN-13)). These are the
driver's words: a closed cause, a figure from the person's settings or the network layer's default,
and fixed setting names. The status, the backend, the model and the fields a refused call left out
are not in it. The desktop bridge stores a failed turn's reason through the same line, with the
configured model, so the desktop's stored reason names the model and the backend of a refused turn,
and the cause, gap and settings of a transport failure, as the line above says. The window's own
live failure display, sent while the turn is running, carries the same three fields of a refused
turn, and none of them for any other category. The bridge also sends the window that line for a
transport failure, and for an incomplete reply that went quiet past the gap, in a field of its own
beside the category, and the window's error card and the card of a plan run that stopped draw it as
the description. The closed name of the cause is sent beside it, and the card's title is chosen from
that name: a reply that did not begin and a reply that went quiet each have a title of their own,
since the category's title says the service could not be reached and it was. The window does not
read the line to choose the title. Each step is joined after a semicolon, so it is one sentence, in
sentence case, with no backticks. The setting names the line holds arrive beside it, in the order it
holds them, and the card draws them as code without reading the line to find them. The words are
made by the same function as the terminal's, from the closed cause, the gap in force and the fixed
setting names, so the window keeps no table of them and nothing the service sent is in them. A
failure the bridge sends no line for is described from the window's own words for its category.

Cancellation is distinct from failure. A processor carries cancellation and its attempt count
separately from its tool-result text, so the parent can report the stop without parsing that text.

Known Bedrock stream exceptions map to fixed categories: validation to refused, throttling to
rate-limited, and service-unavailable or internal-server errors to unavailable. Other exception
names map to incomplete. Retry eligibility is unchanged.

A streamed Bedrock reply that stops arriving once any of its body has arrived is incomplete, and
never a request that did not get through, whatever the transport said about the read that failed.
A read that fails before any of the body has arrived stays a transport failure and is not sent
again, although the transport marks a reply that stopped arriving as worth another attempt
([NET-6](network-egress.md#NET-6)): the Bedrock client clears that mark on a transport failure it
meets before the body began. A Bedrock reply that never began is therefore not sent again, and a
delegate that met it on every request is told it ended transport, so the planner splits the task
rather than starting the same delegate again. A reply that stopped is sent again where its request
asked for tool arguments as they are written ([BACKEND-44](#BACKEND-44)) or offered no tool, and not
where it offered one without the ask: there the silence may be the service holding an argument back
until the model has finished it, and a second request waits out the same silence and is billed for
it.

A Bedrock reply asked for whole is read the same way: a read that fails before any of the body has
arrived is a transport failure and is not sent again, so the whole-reply path is covered as the
streamed one is.

A streamed reply from an OpenAI-compatible service that stops arriving once any of its body has
arrived is incomplete in the same way, and is sent again as any reply that ended early is. A read
that fails before any of its body has arrived stays a transport failure, and is sent again where the
transport marks it worth another attempt ([NET-6](network-egress.md#NET-6)), as a reply that went
quiet is. That client has no ask for arguments as they are written, so nothing tells it a service
holding one back from a connection that died, and it sends the request again as it did before
either was told apart.

A reply cut at the time its request stated for it ([NET-5](network-egress.md#NET-5)) is incomplete
too, streamed or asked for whole, and never a request that did not get through: the service had the
request and was still writing. It is not asked for again, since the same reply takes as long again.

**Each ending of a request.** The transport (`bravebot-net`) ends a request in one of these ways,
and the category follows from which one, chosen from the kind of error and never from a reply, a
header or an address:

| The request ended because | Error | Told as |
|---|---|---|
| the name did not resolve, the connection did not open or was refused, or sending the request timed out | transport | transport |
| the wait for a streamed reply to begin ran past its bound ([NET-5](network-egress.md#NET-5)) | transport | transport |
| a reply asked for whole was still being written at the time its request stated for it, before any header arrived | out of time | incomplete |
| the reply as a whole ran past its bound after its headers arrived, streamed or whole | out of time | incomplete |
| nothing arrived for longer than the gap allowed ([BACKEND-55](#BACKEND-55)), before any of the body | transport | transport |
| nothing arrived for longer than the gap allowed, or the connection dropped, after some of the body arrived | transport, told by the client that read it as a reply that stopped | incomplete |
| a redirect chain did not end or named no location | too many redirects, missing location | transport |
| the person stopped the request | stopped | not a failure: reported as a stop before a category is chosen |

The first two rows and the idle row before the body are what "transport" means to a person: nothing
arrived, so the network, proxy or TLS roots are what to check. The `Stopped` ending names the
withdrawn request. The client reports it as a stop, so it is never told to a person or a planner as
a category, and the transport mapping of `Stopped` exists only to keep the match exhaustive. A
delegate that ended after a time near the sum of the connection and reply bounds, or in its third
round, ended by one of the rows above, and the category it was told is the row's. The category says
which bound fired and never why the service was slow.

A failure the service reported inside a stream and whose code or type is not on the list this build
holds is neither a refusal nor a reply that stopped. It is the unrecognised category, the one
fallback of that list, and its sentence says the service answered with a failure this build does not
recognise and ends with the next step of a refused request. Which category is chosen depends on the
list alone, never on the code, the type or any text the service wrote, and none of it reaches a
sentence, a record or the log. It is not asked for again: the code says nothing about whether a second
attempt could pass, and a repeat resends the whole conversation to fail the same way for a fault this
build cannot name. That is a decision a maintainer can reverse by adding the category to the failures
that are asked for again, with one repeat. The category applies to the Responses, Anthropic and
Google clients, which share the failure; the diagnostic line
([DIAG-7](diagnostic-log.md#DIAG-7)) is written by the Responses client only. The kind of event it
names is set by the arm of the stream decoder that routes the event, one arm for `response.failed` and
one for `error`, and travels with the decoded failure. It is not read from the event's `type` again
afterwards, so it never depends on the type the service wrote.

A refusal the service reports in the body of a reply it had already answered with a success status
(an invalid request, one too large, one naming something not found, the service declining to write
the reply, or the conversation filling the model's window) has no status to tell it by, so the
diagnosis keeps which of the five it was (`Diagnosis::in_reply`), chosen by the client comparing the
service's code with its closed list and never from a reply's text. The line says that kind in the
program's own sentence and says that no HTTP status came with it, so the missing status is
explained, and ends with the next step of a refused request. The desktop window is sent the same
line, joined into one sentence, and draws it in place of its own words for a refusal. The note to the
planner after a failed turn gives the same kind in a fixed sentence
([TURN-13](turns.md#TURN-13)). A refusal of any of these kinds except the window filling is sent
again once, as [TURN-19](turns.md#TURN-19) says.

A reply stopped at its output ceiling reports that ceiling alongside the category. It is this
program's own configured figure rather than anything a service said, so it is not a detail taken
from a reply, and without it the report names a limit and no way to change it. The line names
`BRAVEBOT_OUTPUT_BUDGET` as what raises the limit, whether or not the ceiling is known, and says the
limit is on one reply and not on the context window, so compaction does not change it. A person who
reads a too-long failure as the context filling up otherwise asks why compaction did not prevent it.
It ends with what to do: ask for the work in smaller parts, or raise the limit in the `env` block of
`~/.bravebot/settings.json`. The setting name is written as code, so the desktop window draws it as
one. The desktop window is sent the same line for it, in the same field and joined the same way as a
transport failure's, and its card draws that line in place of its own words for the ceiling. Where
no line arrives, the card's words for the category name `BRAVEBOT_OUTPUT_BUDGET` and say the limit is
on one reply and not on the context window, whether or not the ceiling is known.

A failure of a ChatGPT account reports which one it was beside its category
([CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8)): the step of the sign-in that failed, the refusal that
names the account, the refusal of a model the account does not offer, or the class of a failed renewal.
It is one of a closed set, chosen by a step or by the client that sent the request comparing a code with
a closed list or with the one code of a model not offered, and no text from a reply is in it. A refusal
of the model is read apart from the closed list and is not a refusal of the sign-in. A failure of any
other kind reports none. A refusal that names the account also reports the status of the reply that
refused and, at a 429, the wait its `Retry-After` asked for, as any other refusal does, and one reported
in an event of a stream reports neither. A refusal of the model reports neither. The planner is told the
category and the request count and no more, as for every failure that is neither a transport failure,
an incomplete reply that went quiet past the gap, nor a refusal reported in the body of a reply, which
also gives its kind ([TURN-13](turns.md#TURN-13)).

A failure of the category unauthorized is said with the commands to run after its status and its count
of tries: `bravebot auth status` shows the sign-in or key in use and `bravebot doctor` shows the
endpoint. A status of 401 or 403, a token the Google Cloud CLI would not give, and a refusal the
service reported as one of authentication or permission are said that way. A failure of a request
that carried the stored premium key reports that as a closed flag beside its category, set by the
step that made the request and never read from a reply, and its line names the commands of
[PREM-10](premium-credentials.md#PREM-10) in place of the pair. A failure that signing in to the AWS
account again mends reports that as a second closed flag, `Diagnosis::aws_sign_in`, set from the
variant of the Bedrock error and the status the network layer parsed: `CredentialError::Refused`,
where the AWS CLI would not resolve the sign-in, and a status of 401 or 403 on a request signed with
the AWS credentials. It is never set for `KeyRefused`, a refused Bedrock API key, whose holder has no session
to sign in to ([BACKEND-77](#BACKEND-77)), nor for an AWS CLI that is missing, a profile that does
not exist or an answer that was not credentials, which no sign-in mends. Its line names
`bravebot auth login bedrock`, which signs in to the AWS account again, and `bravebot auth status`
in place of the pair, and leaves out `bravebot doctor`, since the endpoint is not at fault. The
premium key keeps priority: a failure that carries both flags names the commands that replace or
forget the premium key. The words are the driver's own, so no text from a reply, header, URL,
credential or the AWS CLI is in them, and a failure of the account of a ChatGPT or an xAI sign-in
keeps its own sentence. The terminal and the one-shot run say the same words. The desktop window's
live card is titled and worded from the category for every unauthorized failure, since the window
has no place to run a terminal command, and the reason the desktop stores for the turn is the
terminal's line, so it names the AWS sign-in where the flag is set. The flags and the commands are
for the person only: the planner is told the category and the request count and no more.

A failure of the category billing is a status of 402 from any backend, chosen by the status alone,
and a refusal the service reported as one of billing. It is said as the account behind the key having
no credit or having reached a spending limit, with the status and the count of tries, and ends with
the next step: add credit or raise the spending limit on the billing or credit page of the account at
the provider, and run `bravebot auth status` to see the key in use. The line names no provider, model
or backend, and does not name `/model`, `bravebot doctor` or the diagnostic log, since another model
on the same account meets the same limit and the log does not hold the service's text
([DIAG-1](diagnostic-log.md#DIAG-1)). The category is chosen from the status the network layer parsed
and from the closed failure the client reported, never from a body, a header, a URL or a credential,
so none of them is in the words. The terminal, the one-shot run and the window say the same words:
the window is sent the line, in its one-sentence form, as it is for a transport failure. A billing
failure is not sent to the fallback model ([BACKEND-53](#BACKEND-53)). The planner is told the
category and the request count and no more ([TURN-13](turns.md#TURN-13)).

A failure of the category refused whose status is 404 and whose request was sent to a gateway the
settings configure is said as the gateway having no endpoint available for the model and account,
with the status, in place of the refused request's sentence and its next step. The next step says
that the model id may be wrong or that the data-policy or privacy settings of the account on the
gateway may exclude the model, and names `/model` and the gateway's own account settings as the
places to check. A gateway gives the same 404 for both causes, so the sentence names both and does
not choose. The choice is made from the closed category, the status the network layer parsed and the
variant of the backend that sent the request, which the driver set, and never from a header, a
body or an address, so none of them is in the words and [NET-12](network-egress.md#NET-12) is
unchanged. No other status is chosen: a 400 or a 422 from the same gateway, and a 404 from the Brave
endpoint, AWS Bedrock or an account, keep the refused request's sentence, and a 401 or a 403, a 402,
a 429 and a 5xx keep their own. The terminal, the one-shot run and the window build the choice with
`names_no_endpoint_at_the_gateway`, so each says the same words. The window is sent the line, in
its one-sentence form, as it is for a transport failure. Only a 404 is chosen. The other 4xx statuses a
gateway gives are not, because they do not say that no endpoint exists, and a 402 is the billing
category above. The words
are for the person only: the planner is told the category and the request count and no more.

A failure of the category rate-limited ends with its next step after the status and the count. The
sentence is one of three, chosen by where the backend states its retry count ([BACKEND-55](#BACKEND-55)).
A request sent to a backend that has a `provider` entry is told to raise `maxRetries` in that entry
and to set `fallbackModel` ([BACKEND-53](#BACKEND-53)). A request sent to an AWS account reached
through the tier variables is told to raise `BRAVEBOT_BEDROCK_MAX_RETRIES` ([BACKEND-33](#BACKEND-33))
and to set `fallbackModel`. A request sent to any other backend (the Brave endpoint, the Vertex
service the environment names, and the ChatGPT and xAI accounts) is told `fallbackModel` and to try
again later, because there is no retry count for it to raise. A request to a backend with either
setting that failed on a 429 whose wait is past the two minutes [BACKEND-54](#BACKEND-54) takes is told
the same two things as a request to a backend with none, because that call ends on its first request
and no retry count changes it. Which
sentence is said depends on a closed setting the driver chooses from the variant that sent the request
and the configuration it was selected with, and on the parsed wait, never on text from a reply, a
header or an address. The setting and the wait are for the person only and are not given to the
planner.

`verified-by: bravebot_session::sessions::a_rate_limit_ends_with_the_setting_that_lengthens_the_wait`
`verified-by: bravebot_session::sessions::a_rate_limit_past_the_longest_wait_is_not_told_to_raise_max_retries`
`verified-by: bravebot_agent::backend::each_backend_names_the_place_it_states_max_retries_in`
`verified-by: bravebot_agent::backend::each_ending_of_a_request_is_told_as_transport_or_as_incomplete`
`verified-by: bravebot_config::bedrock::only_an_account_a_block_named_has_a_place_for_max_retries`
`verified-by: bravebot_config::provider::only_a_provider_written_in_an_entry_has_a_place_for_max_retries`
`verified-by: bravebot_agent::backend::each_status_a_service_answers_with_is_reported_as_what_it_means`
`verified-by: bravebot_session::sessions::a_gateways_404_is_said_as_no_endpoint_for_the_model_and_account`
`verified-by: bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_a_gateways_404`
`verified-by: bravebot_cli::main::a_gateways_404_is_worded_as_no_endpoint_and_another_backends_is_not`
`verified-by: bravebot_cli::running::a_gateways_404_is_reported_by_the_one_shot_run_as_no_endpoint_for_the_model_and_account`
`verified-by: bravebot_agent::backend::a_402_and_a_reported_billing_failure_are_the_billing_category`
`verified-by: bravebot_session::sessions::an_account_with_no_credit_is_told_where_to_add_it`
`verified-by: bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_an_account_with_no_credit`
`verified-by: bravebot_cli::main::a_402_is_worded_as_an_account_with_no_credit`
`verified-by: bravebot_agent::backend::each_source_of_a_refused_credential_is_diagnosed_as_unauthorized`
`verified-by: bravebot_agent::backend::a_refusal_of_the_premium_key_is_marked_through_the_count_of_attempts`
`verified-by: bravebot_agent::backend::a_401_from_the_premium_host_is_marked_as_the_premium_keys_through_the_backend`
`verified-by: bravebot_aichat::client::a_client_reports_the_premium_key_only_when_a_request_carried_it`
`verified-by: bravebot_session::sessions::an_unauthorized_failure_names_the_commands_that_show_the_credential_and_the_endpoint`
`verified-by: bravebot_session::sessions::a_refused_premium_key_names_the_commands_that_replace_or_forget_it`
`verified-by: bravebot_agent::backend::a_refused_aws_sign_in_is_marked_as_mended_by_signing_in_and_a_refused_key_is_not`
`verified-by: bravebot_session::sessions::a_refused_aws_sign_in_names_the_command_that_signs_in_again`
`verified-by: bravebot_cli::main::a_refused_aws_sign_in_is_worded_with_the_command_that_signs_in_again`
`verified-by: bravebot_session::sessions::a_failure_with_no_account_in_it_keeps_its_category_line_its_status_and_its_count`
`verified-by: bravebot_session::sessions::a_refused_request_names_its_backend_and_the_fields_the_retries_left_out`
`verified-by: bravebot_session::sessions::a_refused_request_names_the_service_tier_the_retries_left_out`
`verified-by: bravebot_session::sessions::a_refused_request_names_the_model_the_turn_ran_on`
`verified-by: bravebot_session::sessions::a_repeated_refusal_names_compacting_or_a_new_session_and_a_first_refusal_does_not`
`verified-by: bravebot_session::refused_in_french::a_refused_request_is_said_in_the_chosen_catalog_and_names_the_same_commands`
`verified-by: bravebot_agent::turn::a_refusal_that_repeats_on_another_model_is_marked_and_the_first_is_not`
`verified-by: bravebot_agent::turn::a_refusal_that_repeats_on_the_same_model_is_not_marked`
`verified-by: bravebot_agent::turn::an_answered_turn_clears_the_refusals_met`
`verified-by: bravebot_agent::turn::a_turn_refused_after_it_was_answered_is_not_marked_and_forgets_the_refusals_met`
`verified-by: bravebot_aichat::client::a_restored_call_with_a_name_no_backend_takes_is_sent_under_the_fixed_word`
`verified-by: bravebot_aichat::conversation::a_call_named_outside_the_wire_pattern_is_spelled_under_the_fixed_word_with_its_id`
`verified-by: bravebot_aichat::protocol::a_tool_name_outside_the_pattern_is_replaced_in_every_call_of_a_body`
`verified-by: bravebot_aichat::anthropic::protocol::a_call_stored_under_a_name_no_wire_takes_is_sent_under_the_fixed_word`
`verified-by: bravebot_aichat::generate_content::protocol::a_call_stored_under_a_name_no_wire_takes_is_sent_under_the_fixed_word`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_call_stored_under_a_name_no_wire_takes_is_sent_under_the_fixed_word`
`verified-by: bravebot_aichat::responses::protocol::a_call_stored_under_a_name_no_wire_takes_is_sent_under_the_fixed_word`
`verified-by: bravebot_bedrock::protocol::a_call_stored_under_a_name_no_wire_takes_is_sent_under_the_fixed_word`
`verified-by: bravebot_session::sessions::a_refusal_reported_in_the_reply_says_which_one_and_that_no_status_came`
`verified-by: bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_a_refusal_reported_in_the_reply`
`verified-by: bravebot_session::sessions::an_unrecognised_failure_is_said_in_its_own_sentence_with_the_refused_next_step`
`verified-by: bravebot_aichat::client::an_unlisted_failure_in_a_responses_stream_is_written_once_and_not_asked_for_again`
`verified-by: bravebot_tui::sessions::a_rejected_turn_names_the_configured_model_and_none_of_the_services_words`
`verified-by: bravebot_tui::app::tests::backends_models::a_rejected_request_is_said_with_the_configured_model_in_the_transcript`
`verified-by: bravebot_ui_bridge::history::a_rejected_turn_is_recorded_with_the_configured_model_and_none_of_the_services_words`
`verified-by: bravebot_bedrock::lib::the_client_reports_the_fields_the_last_call_gave_up`
`verified-by: bravebot_aichat::call::the_fields_a_call_gave_up_are_kept_in_order_and_start_afresh`
`verified-by: bravebot_agent::backend::the_fields_given_up_and_the_backend_reach_the_diagnosis_of_a_counted_failure`
`verified-by: bravebot_agent::backend::a_gateway_with_nothing_holding_a_token_is_reported_as_unconfigured`
`verified-by: bravebot_agent::backend::aws_refusing_the_credentials_it_was_signed_with_is_reported_as_unauthorized`
`verified-by: bravebot_agent::backend::a_hop_refused_for_leaving_https_is_reported_as_a_gate_rather_than_a_failed_request`
`verified-by: bravebot_agent::backend::what_is_kept_about_a_failure_carries_nothing_the_service_or_the_setting_said`
`verified-by: bravebot_agent::backend::a_reply_stopped_at_the_ceiling_reports_which_ceiling`
`verified-by: bravebot_session::sessions::a_reply_stopped_at_a_ceiling_says_which_ceiling`
`verified-by: bravebot_session::sessions::a_too_long_failure_says_the_limit_is_one_replys_and_not_the_context_window`
`verified-by: bravebot_agent::backend::a_diagnosis_carries_which_failure_of_the_account_it_was`
`verified-by: bravebot_agent::backend::a_failure_with_no_account_in_it_carries_no_account_value`
`verified-by: bravebot_agent::chatgpt_compaction::a_summary_that_failed_on_the_account_is_narrated_in_the_accounts_sentence`
`verified-by: bravebot_agent::report::a_failed_summary_says_the_accounts_sentence_where_it_was_the_account_and_the_category_otherwise`
`verified-by: bravebot_tui::app::tests::backends_accounts::a_compact_that_failed_on_the_chatgpt_account_says_its_own_sentence`
`verified-by: bravebot_agent::backend::a_refusal_that_names_the_account_keeps_its_status_and_wait_in_the_diagnosis`
`verified-by: bravebot_aichat::client::a_refusal_that_names_the_account_keeps_the_status_and_the_wait_it_came_with`
`verified-by: bravebot_agent::conversation::the_note_about_a_failed_turn_holds_the_category_and_request_count_and_nothing_else`
`verified-by: bravebot_agent::conversation::the_note_about_a_failed_turn_says_why_the_transport_failed_and_what_changes_it`
`verified-by: bravebot_agent::conversation::the_note_names_exactly_the_settings_of_the_remedy`
`verified-by: bravebot_agent::outcome::the_settings_named_follow_the_cause_the_place_and_whether_the_request_is_sent_again`
`verified-by: bravebot_agent::outcome::a_gap_is_said_in_milliseconds_seconds_or_minutes_each_rounded_down`
`verified-by: bravebot_agent::backend::a_reply_that_stopped_arriving_is_reported_as_unfinished_and_not_as_unreachable`
`verified-by: bravebot_agent::backend::the_gap_in_force_is_the_stated_one_and_otherwise_the_egress_layers_own`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/ux-state.test.mjs folds a turn.error carrying the agent's line and a failureCause through the window's own reducer and draws the real row, holding that a reply that went quiet and one that did not begin are titled by their cause, and that a connection, no cause or an unknown name keep the category's title; bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_a_transport_failure holds that the bridge sends the cause's closed name)`
`verified-by: bravebot_net::lib::a_transport_failure_is_told_by_the_kind_of_error_the_transport_raised`
`verified-by: bravebot_net::lib::a_body_that_went_quiet_is_worth_another_attempt`
`verified-by: bravebot_net::egress::a_stated_gap_does_not_end_a_stream_from_this_machine_that_asks_to_be_waited_on`
`verified-by: bravebot_agent::backend::a_reply_gone_quiet_past_a_stated_gap_is_diagnosed_with_that_gap`
`verified-by: bravebot_aichat::client::a_gateway_stating_a_shorter_idle_gap_gives_up_on_a_quiet_reply_sooner`
`verified-by: bravebot_session::sessions::a_transport_failure_says_its_cause_the_gap_in_force_and_the_setting_that_changes_it`
`verified-by: bravebot_session::sessions::a_transport_failure_says_last_that_a_new_message_continues_the_turn`
`verified-by: bravebot_ui_bridge::failure_tests::a_transport_failure_is_stored_with_the_terminals_line_naming_its_cause`
`verified-by: bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_a_transport_failure`
`verified-by: bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_a_reply_that_went_quiet_past_the_gap`
`verified-by: bravebot_ui_bridge::failure_tests::the_window_is_sent_the_agents_line_for_a_reply_that_reached_its_output_limit`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/ux-state.test.mjs folds a turn.error carrying the agent's line through the window's own reducer and draws the real row, holding that the card's description is the line with each setting it names in a code element, that the window's own words for the category are not said beside it, that markup in the line or a setting name is drawn as characters, and that without a line the card says its category's words, which for a reply that reached its output limit name BRAVEBOT_OUTPUT_BUDGET and say the limit is not on the context window; ui/scripts/marking.test.mjs draws the card of a plan run that stopped with the line; make check-ui runs both)`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_which_part_of_a_request_a_delegate_s_transport_failure_ended`
`verified-by: bravebot_agent::turn::delegate_end::how_a_delegate_ended_carries_the_cause_of_a_transport_failure`
`verified-by: bravebot_agent::turn::a_service_that_kept_refusing_is_reported_with_its_status_and_the_attempts_made`
`verified-by: bravebot_agent::turn::a_reply_that_stopped_early_is_reported_as_unfinished_with_no_status`
`verified-by: bravebot_agent::turn::a_refusal_counts_the_cache_probe_as_a_second_request`
`verified-by: bravebot_agent::turn::a_refusal_on_every_request_reports_the_fields_given_up_and_the_backend`
`verified-by: bravebot_bedrock::lib::request_counts_include_capability_probes`
`verified-by: bravebot_bedrock::lib::cancellation_in_backoff_counts_only_sent_requests`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_out_the_pause_between_attempts`
`verified-by: bravebot_aichat::client::a_stop_between_attempts_at_a_whole_reply_does_not_wait_out_the_pause`
`verified-by: bravebot_bedrock::lib::a_stop_between_attempts_at_a_whole_reply_does_not_wait_out_the_pause`
`verified-by: bravebot_bedrock::lib::framed_service_exceptions_keep_their_kind_and_request_count`
`verified-by: bravebot_bedrock::lib::a_reply_that_went_quiet_after_it_began_is_reported_as_stopping_and_asked_for_again`
`verified-by: bravebot_aichat::call::beginning_an_attempt_keeps_what_the_earlier_ones_were_billed`
`verified-by: bravebot_aichat::call::a_stop_that_lands_between_attempts_is_answered_before_the_next_is_sent`
`verified-by: bravebot_aichat::call::attempts_are_capped_and_a_concession_is_not_one`
`verified-by: bravebot_aichat::call::a_mended_failure_is_sent_again_at_once_and_counts_against_nothing`
`verified-by: bravebot_aichat::call::beginning_a_call_clears_the_count_and_both_usages`
`verified-by: bravebot_aichat::call::a_wait_ends_early_and_says_so_when_a_stop_lands_in_the_middle_of_it`
`verified-by: bravebot_aichat::call::a_wait_nobody_stops_finishes_and_says_so`
`verified-by: bravebot_aichat::call::a_wait_started_after_a_stop_does_not_sleep`
`verified-by: bravebot_bedrock::lib::a_reply_that_never_began_is_still_a_request_that_did_not_get_through`
`verified-by: bravebot_bedrock::lib::a_whole_reply_that_never_began_is_not_sent_again`
`verified-by: bravebot_ui_bridge::failure_tests::a_refused_failure_names_its_backend_model_and_the_fields_it_gave_up`
`verified-by: bravebot_ui_bridge::failure_tests::the_failure_sent_holds_only_fixed_names_and_counts`
`verified-by: bravebot_bedrock::lib::a_reply_that_went_quiet_while_an_argument_was_held_back_is_not_asked_for_again`
`verified-by: bravebot_bedrock::lib::only_a_request_whose_arguments_are_held_back_stalls_rather_than_stopping`
`verified-by: bravebot_aichat::client::a_stream_that_breaks_after_it_began_is_a_reply_that_stopped`
`verified-by: bravebot_aichat::client::a_stream_that_breaks_before_any_of_it_arrived_is_still_a_connection_failure`
`verified-by: bravebot_aichat::client::a_reply_that_went_quiet_before_its_body_arrived_is_sent_again`
`verified-by: bravebot_aichat::lib::a_body_read_in_the_background_says_what_arrived_and_whether_it_began`
`verified-by: bravebot_agent::backend::a_reply_that_stopped_arriving_is_reported_as_unfinished_and_not_as_unreachable`
`verified-by: bravebot_net::egress::a_reply_outlasting_the_time_its_request_stated_is_given_up_on`
`verified-by: bravebot_net::egress::a_reply_written_before_any_of_it_is_sent_is_out_of_time_when_it_outlasts_its_stated_bound`
`verified-by: bravebot_agent::failure_categories::service_exception_keeps_its_actionable_category`
`verified-by: bravebot_agent::turn::compaction_failure_narration_keeps_credentials_out`
`verified-by: bravebot_agent::turn::what_the_planner_is_told_about_a_failed_delegate_carries_nothing_of_the_endpoint`
`verified-by: bravebot_agent::turn::a_failed_processor_reports_a_category_and_nothing_the_service_or_the_setting_said`
`verified-by: bravebot_agent::turn::a_stop_counts_the_requests_that_were_sent_and_no_others`
`verified-by: bravebot_agent::turn::a_stop_while_a_processor_runs_is_reported_as_a_stop_with_what_it_sent`
`verified-by: bravebot_agent::turn::a_delegate_that_ended_on_a_limit_an_outage_a_silence_or_a_stopped_reply_is_told_to_the_planner`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_the_category_only_where_a_repeat_ends_the_same_way`

<a id="BACKEND-38"></a>
### BACKEND-38: one machine-level file pins a destination above everything a person can set

A file in the directory the platform reserves for an administrator answers for the names it pins,
above the process environment and therefore above every other source. It is
`/etc/bravebot/managed.json`, `/Library/Application Support/bravebot/managed.json` on macOS, and
`C:\ProgramData\bravebot\managed.json` on Windows. The path is a literal and no variable names it.

These names may be pinned, being the ones that decide where a request goes:
`BRAVE_AI_CHAT_ENDPOINT`, `BRAVE_AI_CHAT_PREMIUM_ENDPOINT`, `BRAVEBOT_USE_BEDROCK`, `AWS_REGION`,
`AWS_PROFILE`, the three tier models of BACKEND-33's table, and the `provider` block. None of the
variables is read from a project or local file ([BACKEND-33](#BACKEND-33)). Every other
name in the file decides nothing, the signing key, the key id and `AWS_BEARER_TOKEN_BEDROCK` included (a Bedrock API key is a credential, and no credential is read from this file), save `crashReports` and
the server lists below. A pinned name is resolved from this file alone, and a name it does not pin resolves exactly
as it would with no such file.

The file may also turn crash reports off with `"crashReports": false`, which outranks the person's
own file and which `true` does not reverse ([CRASH-4](crash-reports.md#CRASH-4)).

The file may also keep an MCP server from starting, which is not a destination either:
`"mcp": { "allow": [...], "deny": [...] }` names servers by the host a url
reaches or the command a program runs, and a session starts none the lists refuse.
[SERVERS-12](mcp-servers.md#SERVERS-12) is those keys, and says why the layer may keep a server
from starting and never add one.

No credential is read from this file. A gateway entry's `apiKey` and `options.keyFile` are dropped,
and the entry's host, models, variable names and headers are honoured without them. A key the person
stored for the entry's id with `bravebot auth login gateway` is sent to it, as a variable it names is.
The layer names the host a token goes to, so it does not also choose which file's content is sent
there. An entry that names only a key file therefore names no credential once the file is dropped, as
one that names only an `apiKey` does.

The `provider` block is pinned whole rather than a name at a time, and a block that is present and
empty says that there are no gateways. A file that does not have the block, or that spells it as
anything but a block, leaves the gateways a person configured in force.

Refusing every account but the organisation's takes both halves: the switch pinned off and the
`provider` block pinned, since a gateway entry can name an AWS account too.

The file is read as the settings files of BACKEND-24 are: one that is missing, larger than 64 KB or
unparseable pins nothing, and a value that is blank or is not a string pins nothing under that name.

A build with the `test-hosts` feature of `bravebot-config`, debug assertions on and a panic that
unwinds, also lets the code of a test name another file as the managed layer of the calling thread,
so that a front end that reads this machine's layer can be tested with a managed file of the test's
own. No variable, setting or flag names it, a thread that did not ask reads the file above, and a
build without the feature holds no code that reads one. The refusal of the feature in a release build
is [CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2)'s.

**Why.** Every other source is ultimately the individual's. The environment sits at the top of
BACKEND-35's order so that a released binary can be pointed at a local backend without rebuilding
it, and that convenience is what this deliberately inverts: a pin an exported variable outranked
would pin nothing, so an organisation requiring that inference traffic reach an approved endpoint,
or refusing to have models reached through somebody's personal cloud account, would have no way to
say it.

The authority is the filesystem's rather than this program's. The file sits in the directory the
platform reserves for administration, and nothing here checks who owns it or what the permissions on
it are: somebody who can write that path can replace this binary, so a check would add a thing to
get wrong and settle nothing. How far that argument holds per platform is under Known costs. It is
also why the path is a literal. `%ProgramData%` and the rest are stated in the environment of the process,
which is the environment of the person this layer binds, so reading one would let them choose which
file answers for them.

A name at a time, and only these names, because a layer that can pin a preference is a layer
somebody uses to pin a preference. What two parties have a legitimate say in is where a request goes
and whose account pays for it; which theme is on and which keys do what are neither, and pinning one
of those is an administrator reaching past the thing they have a stake in. The credential names are
out for a different reason: a file here names a destination and grants nothing, which is BACKEND-1's
rule and holds hardest for a file a person cannot read in their own directory. A gateway's own
credential field is dropped rather than obeyed for the same reason plus one more: everyone on the
machine can read this file, so a token in it is a token handed to every account rather than one held
by its owner. Dropping it rather than refusing the entry keeps the host, which is the part worth
pinning, and the service says what is missing on the first request.

The gateway block is whole because pinning an endpoint pins nothing while anybody may add a
destination beside it, and a gateway entry can name an AWS account as readily as a host, which is
why refusing a personal account needs the block and not just the switch. Saying there are none has
to be sayable, since "our endpoint or nothing" is half of what an organisation deploying this file
means, and absence has to stay distinguishable from it, or a file pinning only a host would silently
take away a gateway it never mentioned. A `provider` spelled as anything but a block is a mistyped
file rather than either statement: taking every gateway on the machine away on the strength of a
stray `null` is the one reading of it nobody would intend.

Failing softly on a bad file is BACKEND-24's argument one layer up: a mistake in a file nobody can
edit must not decide that the program no longer starts, and the remedy is with whoever can write
that path rather than with the person in front of the screen.

`verified-by: bravebot_config::managed::an_endpoint_is_pinnable`
`verified-by: bravebot_config::managed::a_name_outside_the_pinnable_set_pins_nothing`
`verified-by: bravebot_config::managed::every_name_the_clause_lists_is_pinnable_and_the_set_holds_no_other`
`verified-by: bravebot_config::managed::the_file_is_read_from_the_directory_the_platform_reserves`
`verified-by: bravebot_config::managed::the_switch_that_reaches_a_personal_account_is_pinnable`
`verified-by: bravebot_config::managed::an_empty_gateway_block_says_there_are_no_gateways`
`verified-by: bravebot_config::managed::a_file_with_no_gateway_block_leaves_the_gateways_alone`
`verified-by: bravebot_config::managed::a_provider_key_that_is_not_a_block_decides_nothing`
`verified-by: bravebot_config::managed::a_gateway_block_names_the_gateways_in_force`
`verified-by: bravebot_config::managed::a_token_written_into_the_file_is_not_read`
`verified-by: bravebot_config::managed::a_key_file_written_into_the_file_is_not_read`
`verified-by: bravebot_config::managed::an_absent_file_pins_nothing_and_is_not_reported`
`verified-by: bravebot_config::managed::an_unparseable_file_pins_nothing_and_is_still_named`
`verified-by: bravebot_config::managed::a_blank_value_pins_nothing`
`verified-by: bravebot_config::lib::a_managed_pin_outranks_an_exported_variable`
`verified-by: bravebot_config::lib::a_name_the_managed_layer_did_not_pin_resolves_as_it_would_have`
`verified-by: bravebot_config::lib::a_pinned_switch_outranks_the_exported_one`
`verified-by: bravebot_config::lib::refusing_a_personal_cloud_account_takes_the_switch_and_the_gateways`
`verified-by: bravebot_config::lib::a_managed_gateway_block_replaces_the_one_in_the_settings`
`verified-by: bravebot_config::lib::an_empty_managed_gateway_block_leaves_no_gateways`
`verified-by: bravebot_config::lib::a_managed_layer_silent_on_gateways_keeps_the_configured_ones`

<a id="BACKEND-39"></a>
### BACKEND-39: a configuration naming no model service says what to configure

Where the model in force would be sent to Brave's own aichat endpoint and no premium key is stored to
present to it ([PREM-13](premium-credentials.md#PREM-13)), nothing is configured to serve the turn and
no work starts.
A session does not open and a one-shot run asks nothing. What is said instead is the five ways to
configure a service that can answer, each naming the thing to type or to write: an AWS account
through Bedrock, an OpenAI-compatible gateway, signing in with a ChatGPT account
(`bravebot auth login chatgpt`, [CHATGPT-1](chatgpt-sign-in.md#CHATGPT-1)), signing in with an xAI
account (`bravebot auth login xai`, [XAI-7](xai-sign-in.md#XAI-7)), and Brave's premium service for
somebody who has a key for it, stored by running `bravebot auth login brave` in a terminal and typing
the key. The line for each sign-in says that the account's models are then
offered in `/model` as `chatgpt/<model>` and `xai/<model>`. `doctor` says the same and fails, which is
[CLI-7](cli.md#CLI-7).
`bravebot --bg <prompt>` is refused the same way, in the terminal that typed it, before the
background process is started.

The model decides, as it does everywhere here: a model a configured service serves is not this
case, whatever the aichat fields hold. The model asked about is the one the run will actually
request, which is a name given on the command line, then the one a session recorded unless
[BACKEND-47](#BACKEND-47) sets it aside, then the configured default. A start by `bravebot`,
`bravebot -i`, `bravebot --plain`, `bravebot --bg` or a one-shot run asks about that model, and the
desktop window refuses no start. It asks a question of its own instead (below). `bravebot -i "<prompt>" --model chatgpt/<model>` therefore opens where a stored
ChatGPT sign-in serves the model named, and is refused where nothing serves it, whichever model would be
in force without the flag.

An endpoint that is not one of Brave's own deployments is not this case either, development channel
and production alike. That is somebody's own host, a local model server or a private deployment or
a proxy in front of either, and nobody is handed a configuration pointing at one. A port written
into an endpoint does not change which deployment it names.

**A service configured while the model in force is Brave's own is told apart, and gets one line
rather than the routes.** That is where a settings block copied out of the tool BACKEND-13 borrows
its shape from lands: those blocks name their models and name no default, so the model stays the
one the build baked in. What is said there is the key that names one of the configured service's
models, and the routes are left out.

**A stored ChatGPT or xAI sign-in is such a service.** Each is a way to configure one, beside a Bedrock
block, a gateway block and a premium key, and is read only where none of those has answered. A
Bedrock or gateway block that is configured keeps the line above whatever else is stored: neither file is
read, so a person who set up an AWS account or a gateway and also signed in to ChatGPT or xAI is asked
which of that service's models to use where a person can be asked (below), and is told to name a model with
the `model` key where that is declined or cannot be asked, and neither the question nor that line is about
an account. A sign-in file that cannot be read is not said there, since it is not read; `doctor` reports it. A start whose
model in force is Brave's own and that finds a sign-in stored and nothing else configured, and that is not
asked which model to use (below) or declines, is told which sign-in is stored, and to name one of the
account's models in a command that works as typed: `bravebot -i "<prompt>" --model chatgpt/<model>` or
`--model xai/<model>` opens a session on it, and `bravebot "<task>" --model chatgpt/<model>` or `--model
xai/<model>` runs a task on it. `bravebot --model xai/<model>` alone starts nothing, since a task is
required, and is not named. `/model` is named only as what lists the account's models once a session is
open. It says that `bravebot` started on its own asks which one to use, in a terminal outside an incognito
session, where the account lists its models, because a one-shot run, a start that names a model and `doctor`
end in the same refusal and ask nothing. It is not shown the routes, and no import is offered, since a
service is configured. Where both sign-ins are stored it says so once, in one line that names both, and
names a command for each account's models. A sign-in file that cannot be read configures nothing and is said
first, with the remedy of [CHATGPT-11](chatgpt-sign-in.md#CHATGPT-11) or of
[XAI-8](xai-sign-in.md#XAI-8), above the routes. `doctor` says it once, in its own line for the sign-in. A
model that a configured service serves does not read either file.

**A Bedrock account with no model is told apart too, and says which setting is missing.** Where the
switch is on, the region is valid, no tier variable names a model, and no gateway block is configured,
the start and the one-shot run are refused with a sentence that names the missing model and no other
setting: Bedrock is turned on but no model is configured for it, set a model in one of the tier
variables, or run `bravebot auth login import`. A terminal start that can ask, with a named
`amazon-bedrock` block that lists models beside the empty tier account, asks which of them to use
first, as the paragraph on a Bedrock or gateway block says, and is refused with this sentence where that is declined or
the block lists none. The region is not asked for, since a valid region is
what puts a start in this state. `bravebot auth login bedrock` is not in this state: with the switch
on and the region valid the tier account exists even with no model, so the command signs in to it
([CLI-18](cli.md#CLI-18)). The longer sentence that also asks for the region is said only where the
configuration names no account, which is the case where the region is missing. A gateway block
is a `provider` block that is not an AWS account, as `Config::provider_for` takes it, so a named
`amazon-bedrock` block beside the empty tier account does not stand for one. An endpoint left blank,
which a build with nothing baked in has beside a Bedrock account, is not somebody's own deployment,
so it is told this as Brave's endpoint is. The line that
names the `model` key is not said for it, since that line sends the person to a setting that cannot
help while no model is configured. `doctor` says it and fails. It is decided from the switch, the region, the tier variables and
the `provider` blocks, which are the person's own settings, so no content a service sent decides it. With
a tier model set, or a gateway block beside the account, the answer is the one above. The terminal
clients, `--plain`, `--bg`, the one-shot run and `doctor` stop in this state before a session opens
or a request is sent, so a turn is not sent from them and the category that says nothing was
configured to send the request is not reached there. The desktop window and ACP are not asked about
this state, and a turn sent there ends as unconfigured; that is accepted in
[Known costs](#known-costs).

**A start with a stored sign-in asks which of the accounts' models to use before it refuses.** Where the
start would be refused for the stored sign-in or sign-ins alone, no model was named on the command line, an
account lists at least one model, stdin, stdout and stderr are all terminals and the session is not
incognito, the rows of the accounts that listed some are shown as numbered lines, the ChatGPT account's
first and the xAI account's after them, each account's in the order and without the models the pickers
leave out, and the start asks which to use. Only an account whose sign-in is stored is asked. A heading
over the rows names the accounts that gave them, so a number is the one row it numbers whichever account
it belongs to, and a pick of a row is recorded under its own identifier. The question goes to stderr and is read from
stdin a line at a time, as the question about an import is ([import.md](import.md)). A number picks
its row. The pick is recorded as a `/model` pick is, and the start goes on and opens on it, so the next
start has it in force and asks nothing. Where the directory has a project model record that decides
the start (BACKEND-11), the pick is recorded in that record, replacing the pick nothing serves, and
it is recorded globally otherwise, so the pick lands where the start reads it back. The start says the pick is remembered only where what it reads
back is that name. Where it is not, because the name is too long to keep or the write failed, it says
it could not remember the name, does not say it is using it, and is refused as a decline is. An empty
answer, the end of the input and an answer that is not the number of a row decline, and a decline
records nothing: the start is refused as it is where nothing can be asked. Nothing is asked, and
nothing is read from stdin, where a person cannot be asked or a model was named on the command line.
The start never chooses a model for the person.

An account is asked for its listing only where a person can be asked, and that may renew the access
token and write the sign-in file, as any turn does ([CHATGPT-14](chatgpt-sign-in.md#CHATGPT-14),
[XAI-17](xai-sign-in.md#XAI-17)), or remove it where the sign-in has ended. Where an account offers no row,
because the listing could not be had, was refused with a code that names the account, is empty, or the
sign-in ended while it was asked for, that account is said, in the sentence the sign-in command says it in
for ChatGPT and in a sentence of its own for xAI. Where another account gave rows the sentence is said above
them and the rows are offered; where none did, nothing is asked and the refusal says why, under its first
line. The compiled names that stand in for a listing in a picker are not rows here, and no list is built in
for the xAI account. The refusal is built from the sign-ins as they stand after the listings, so a sign-in a
listing found ended is said to have ended, with the routes, and is not said to be stored.

**The desktop window asks the same question per conversation.** Where a stored sign-in is all that is
configured, nothing serves a conversation's model in force, and the conversation names no model (none picked
in it, and none recorded by its session other than the configured default, which a session that ran on the
default records without a model being named), the window lists the rows above, from the same test, in the same
order and under the same heading, in a dialog with no row chosen. The model in force of a conversation that
names none and whose session recorded none is the recorded `/model` pick where that is in force
([BACKEND-11](#BACKEND-11)), so a conversation on a served pick is not asked about whatever serves the
configured default. The dialog does not open by itself: the
question is offered by a button beside the conversation's model picker, and the dialog opens when that is
pressed, so an answer that comes while the person types takes no focus from the composer. An account that offered none is said in the
window's own sentence for that listing, which names the window's way to sign in again, and a listing that fell
back to the compiled names is said as one that could not be read. Where no account offered a row, nothing
is asked: the window says those sentences once after the accounts change, in a notice that needs no
answer, and its model picker goes on saying them, with its way to sign in again, until the accounts
change, beside what its own listing says and without repeating a sentence that says. It asks when such a
conversation opens and again after a sign-in is stored or the accounts change in Settings. It does not ask in
a bot's conversation, whose model the bot names, or while a turn runs; a turn sent while the dialog is open
closes it, and the question is offered again, unanswered, once the turn ends. Use applies the chosen row to that
conversation, as a pick in its model picker does, and the window says the conversation will use it. The pick
is the conversation's and is not recorded as the CLI's `/model` pick, so another conversation on the same
default is asked again. Not now and Escape decline and record nothing, and that
conversation is not asked again until the accounts change. A Bedrock or gateway block is not asked about in
the window. The window lists an account's models only at those times, never while it polls a session.

**A start with a Bedrock or gateway block asks the same question about that service's models.** Where
the start would be refused for the model in force being Brave's own, a Bedrock or gateway block is
configured, no model was named on the command line, a configured service lists at least one model that
the machine-level layer allows, stdin, stdout and stderr are all terminals and the session is not
incognito, those models are shown as numbered lines in the picker's order and the start asks which to
use, answered, recorded and declined exactly as above. A stored sign-in beside such a block is not
asked about and not read, so the question is about the block's services alone. A gateway whose block
names no models is asked for its listing, and one that cannot be asked offers nothing, so the start
goes on to the refusal that names the `model` key. A one-shot run, a start that names a model and
`doctor` ask nothing.

**The Bedrock account with no tier model is asked about too.** Where the switch is on, the region is
valid and no tier variable names a model, an unnamed terminal start that a person can be asked on offers
the models of a named `amazon-bedrock` block beside the empty tier account, where that block lists at
least one model that the machine-level layer allows. The question is the one above, answered, recorded and
declined as above. A decline, an answer that is not the number of a row, and a block that lists no model
go on to the refusal that names the tier variables, and nothing is recorded. A pick is put in force and
the start opens on it.

The refusal is the configuration ending of [CLI-6](cli.md#CLI-6) rather than a status of its own.

**Why.** Nothing has been set up yet. A released binary arrives pointed at Brave's own aichat
endpoint, and being pointed at it is not the same as having a service configured to do this work: no
account was named, no gateway was written down, and no premium key was stored. A run that went
ahead would send the turn there anyway and hand back whatever that request became, and whatever it
became is not the agent doing the work. What a person is left with is a session that failed, or one
that answered poorly, and nothing on the screen saying the missing piece was a configuration. The
conclusion drawn from a first session is the one that sticks.

Said before anything runs because that is the only moment where the answer is "configure a
service". Afterwards the question a person has is why the answers are bad, which is a question the
configuration cannot be reached from.

Refusing rather than letting the request go, for the reason
[PREM-10](premium-credentials.md#PREM-10) gives against a request that silently loses its key:
what comes back from a request that was never going to be served carries no
sign of why, and nothing about a bad session points at where a request went.

Five routes rather than one, and each named by what to type, because a refusal that states the
problem and no way out of it has moved the work to the person and told them nothing they could not
already see. The premium key is last and says why it is last: those models are reached through
Brave's AI gateway, which is still in development. It is offered rather than left out, for somebody
who has a key for it. The ChatGPT
and xAI sign-ins come before it, since each reaches its own service and not Brave's gateway, and each says
the command to type because a session never starts a sign-in itself
([CHATGPT-1](chatgpt-sign-in.md#CHATGPT-1), [XAI-7](xai-sign-in.md#XAI-7)).

A person who has only signed in has no model name to give. The names are known from the account's
listing, and a session that would show the listing does not open until a model is served. Asking at the
start puts the listing in front of the person at the moment the start would be refused, and the answer
applies at once, to a sign-in made earlier as well as to one made now. The xAI account's start is the
same question over the same mechanism, so the two accounts are asked by one start: a person with both
signed in is asked once, over one list, and one account that is down does not keep the other's models
from being chosen. A model named on the command
line is left alone because it outranks a recorded pick, so a pick made there would change nothing.

Telling the configured case apart is the same argument in the other direction. Somebody there is
one settings key from working, and five ways to set up a service would be five things to read
past on the way to the one that applies, the first of which is the thing they already did.

The test is the endpoint rather than a switch somebody sets. A build pointed at a host that is not
Brave's has been configured by whoever pointed it, and that covers every development build and
every local service without a preference to store. A switch would be the thing set once and
forgotten, which is how an unconfigured build comes back on the machine of the person who was going
to configure something properly later.

What would change this clause is a released binary arriving with a model service already set up. The
refusal exists because one does not.

`verified-by: bravebot_agent::backend::braves_endpoint_with_nothing_beside_it_has_no_service_configured`
`verified-by: bravebot_agent::backend::a_model_a_configured_service_serves_has_one`
`verified-by: bravebot_agent::backend::a_service_configured_while_the_model_is_braves_own_has_none_for_that_model`
`verified-by: bravebot_agent::backend::bedrock_switched_on_with_no_tier_model_is_the_account_that_holds_none`
`verified-by: bravebot_agent::backend::bedrock_with_no_tier_model_is_told_beside_a_named_aws_account_and_with_no_endpoint`
`verified-by: bravebot_cli::running::an_import_that_leaves_bedrock_with_no_tier_model_ends_with_the_refusal_for_that_case`
`verified-by: bravebot_cli::running::a_one_shot_run_with_bedrock_on_and_no_tier_model_says_which_setting_is_missing`
`verified-by: bravebot_cli::running::a_terminal_start_with_bedrock_on_and_no_tier_model_says_which_setting_is_missing`
`verified-by: bravebot_cli::running::a_terminal_start_with_bedrock_on_and_no_tier_model_offers_the_named_accounts_model`
`verified-by: bravebot_cli::running::a_terminal_start_with_bedrock_on_and_no_tier_model_opens_on_the_named_accounts_pick`
`verified-by: bravebot_cli::running::a_one_shot_run_with_bedrock_on_and_a_tier_model_is_not_told_that_no_account_is_configured`
`verified-by: bravebot_cli::running::doctor_with_bedrock_on_and_no_tier_model_says_which_setting_is_missing`
`verified-by: bravebot_cli::running::a_terminal_start_with_bedrock_on_and_a_tier_model_is_not_told_that_no_model_is_configured`
`verified-by: bravebot_agent::advisor::an_advisor_call_with_bedrock_on_and_no_tier_model_is_answered_as_not_served`
`verified-by: bravebot_agent::compact::a_summary_model_with_bedrock_on_and_no_tier_model_is_refused_as_not_served`
`verified-by: bravebot_cli::main::a_processor_model_with_bedrock_on_and_no_tier_model_is_refused_before_the_run`
`verified-by: bravebot_tui::app::tests::instructions::an_advisor_with_bedrock_on_and_no_tier_model_is_refused_and_the_held_one_stays`
`verified-by: bravebot_agent::backend::an_endpoint_that_is_not_braves_is_a_service_that_was_chosen`
`verified-by: bravebot_agent::backend::a_premium_key_with_a_braves_premium_host_is_a_service_configured`
`verified-by: bravebot_agent::subscription::braves_own_deployments_are_told_from_a_host_somebody_chose`
`verified-by: bravebot_agent::subscription::a_port_is_not_part_of_the_host`
`verified-by: bravebot_cli::running::a_first_run_with_no_service_configured_says_how_to_configure_one`
`verified-by: bravebot_cli::running::a_configured_gateway_is_not_refused`
`verified-by: bravebot_cli::running::a_service_configured_with_no_model_of_its_own_named_says_to_name_one`
`verified-by: bravebot_cli::running::a_model_named_on_the_command_line_is_not_refused`
`verified-by: bravebot_cli::running::a_session_in_lines_with_no_service_configured_says_how_to_configure_one`
`verified-by: bravebot_cli::running::a_session_in_lines_with_a_configured_gateway_opens`
`verified-by: bravebot_cli::running::a_background_session_with_no_service_configured_says_how_to_configure_one`
`verified-by: bravebot_cli::model::the_routes_of_an_unconfigured_start_each_name_what_to_type_or_write_and_leave_the_premium_key_last`
`verified-by: bravebot_cli::model::a_configured_service_is_told_to_name_a_model_and_is_not_offered_the_routes`
`verified-by: bravebot_cli::running::a_first_run_names_the_chatgpt_sign_in_in_the_language_it_is_read_in`
`verified-by: bravebot_agent::backend::a_stored_chatgpt_sign_in_is_a_service_configured_and_an_unreadable_one_is_not`
`verified-by: bravebot_agent::backend::a_configured_bedrock_or_gateway_block_keeps_its_line_whatever_a_sign_in_holds`
`verified-by: bravebot_cli::running::a_stored_chatgpt_sign_in_beside_a_configured_gateway_leaves_the_line_that_names_the_model_key`
`verified-by: bravebot_agent::chatgpt::a_stored_account_is_told_apart_from_an_absent_one_and_from_one_that_cannot_be_read`
`verified-by: bravebot_cli::chatgpt_start::a_start_with_a_configured_gateway_asks_which_model_and_the_pick_is_what_the_next_start_opens_on`
`verified-by: bravebot_cli::chatgpt_start::a_declined_gateway_question_records_nothing_and_ends_at_the_refusal`
`verified-by: bravebot_cli::chatgpt_start::nothing_is_asked_where_a_model_is_served_or_a_gateway_is_configured`
`verified-by: bravebot_cli::model::a_stored_chatgpt_sign_in_is_told_to_name_one_of_the_accounts_models_and_not_offered_the_routes`
`verified-by: bravebot_cli::running::a_stored_chatgpt_sign_in_is_a_service_configured_for_the_first_run`
`verified-by: bravebot_cli::running::doctor_treats_a_stored_chatgpt_sign_in_as_a_service_configured`
`verified-by: bravebot_cli::running::doctor_ends_on_the_configuration_status_where_nothing_will_serve_a_turn`
`verified-by: bravebot_cli::chatgpt_start::a_session_on_a_prompt_starts_on_the_model_the_command_line_names_where_the_account_serves_it`
`verified-by: bravebot_cli::chatgpt_start::a_session_on_a_prompt_naming_a_model_nothing_serves_is_refused_whatever_the_record_serves`
`verified-by: bravebot_cli::chatgpt_start::a_start_with_only_a_sign_in_asks_which_model_and_the_pick_is_what_the_session_and_the_next_start_open_on`
`verified-by: bravebot_cli::chatgpt_start::the_interface_that_draws_asks_the_same_question_and_draws_once_a_row_is_picked`
`verified-by: bravebot_cli::chatgpt_start::an_answer_that_is_not_the_number_of_a_row_declines_and_records_nothing`
`verified-by: bravebot_cli::chatgpt_start::nothing_is_asked_where_the_account_lists_no_model_and_the_refusal_says_why`
`verified-by: bravebot_cli::chatgpt_start::a_sign_in_that_ended_while_the_listing_was_asked_for_is_not_said_to_be_stored`
`verified-by: bravebot_cli::chatgpt_start::a_background_start_asks_in_the_terminal_and_a_decline_ends_it`
`verified-by: bravebot_cli::plain::a_typed_number_picks_the_row_it_numbers_and_nothing_else`
`verified-by: bravebot_cli::chatgpt_start::a_start_that_is_not_in_a_terminal_asks_nothing_reads_nothing_and_does_not_ask_the_account`
`verified-by: bravebot_cli::chatgpt_start::an_incognito_start_asks_nothing_and_records_nothing`
`verified-by: bravebot_cli::chatgpt_start::nothing_is_asked_where_a_model_is_served_or_a_gateway_is_configured`
`verified-by: bravebot_cli::chatgpt_start::a_model_named_on_the_command_line_is_not_asked_about`
`verified-by: bravebot_cli::chatgpt_start::a_pick_the_start_cannot_read_back_is_not_said_to_be_remembered_and_ends_the_start`
`verified-by: bravebot_session::store::a_choice_made_at_start_is_recorded_where_the_start_reads_it`
`verified-by: bravebot_cli::chatgpt_start::every_command_the_refusal_names_works_as_typed`
`verified-by: bravebot_cli::chatgpt_start::the_refusal_says_which_start_asks_and_the_starts_that_show_it_without_asking_say_so`
`verified-by: bravebot_cli::model::the_rows_are_numbered_from_one_in_the_order_given_and_the_number_typed_picks_its_row`
`verified-by: bravebot_cli::model::an_answer_that_is_not_the_number_of_a_row_picks_none`
`verified-by: bravebot_cli::model::a_name_the_service_gave_is_shown_without_its_control_characters`
`verified-by: bravebot_agent::backend::a_stored_xai_sign_in_is_a_service_configured_and_an_unreadable_one_is_not`
`verified-by: bravebot_agent::xai::a_stored_sign_in_is_told_apart_from_an_absent_one_and_from_one_that_cannot_be_read`
`verified-by: bravebot_cli::model::a_stored_xai_sign_in_is_told_to_name_one_of_the_accounts_models_and_not_offered_the_routes`
`verified-by: bravebot_cli::model::where_both_accounts_are_signed_in_the_refusal_says_both`
`verified-by: bravebot_cli::model::an_xai_sign_in_that_cannot_be_read_configures_nothing_and_the_routes_stay`
`verified-by: bravebot_cli::model::a_start_asks_the_accounts_that_are_stored_and_nothing_else`
`verified-by: bravebot_cli::model::an_xai_listing_that_gave_no_row_says_which_way_and_the_heading_names_the_accounts_that_offered`
`verified-by: bravebot_tui::app::tests::backends_models::a_start_is_offered_what_the_xai_account_listed_in_the_pickers_order_and_nothing_else`
`verified-by: bravebot_cli::xai_sign_in::a_start_with_only_an_xai_sign_in_asks_which_model_and_the_pick_is_what_the_session_and_the_next_start_open_on`
`verified-by: bravebot_cli::xai_sign_in::the_interface_that_draws_asks_the_same_question_for_an_xai_sign_in_and_draws_once_a_row_is_picked`
`verified-by: bravebot_cli::xai_sign_in::a_start_with_both_accounts_signed_in_asks_over_both_lists_and_records_the_pick_of_either`
`verified-by: bravebot_cli::xai_sign_in::an_account_that_gave_no_row_is_said_above_the_rows_the_other_account_gave`
`verified-by: bravebot_cli::xai_sign_in::an_xai_listing_that_gave_no_row_ends_the_start_with_the_sentence_that_says_which_way_it_did_not`
`verified-by: bravebot_cli::xai_sign_in::an_xai_sign_in_that_ended_while_the_listing_was_asked_for_is_not_said_to_be_stored`
`verified-by: bravebot_cli::xai_sign_in::a_start_that_is_not_in_a_terminal_asks_nothing_reads_nothing_and_names_the_xai_commands`
`verified-by: bravebot_cli::xai_sign_in::the_routes_offered_where_nothing_is_stored_include_xai_with_the_command_and_the_name_its_models_have`
`verified-by: bravebot_cli::xai_sign_in::an_incognito_start_with_an_xai_sign_in_asks_nothing_and_records_nothing`
`verified-by: bravebot_cli::xai_sign_in::nothing_is_asked_where_a_model_is_named_or_served_or_a_gateway_is_configured`
`verified-by: bravebot_cli::xai_sign_in::an_unreadable_xai_sign_in_beside_a_configured_gateway_is_not_read_at_the_start`
`verified-by: bravebot_cli::xai_sign_in::every_command_the_xai_refusal_names_works_as_typed`
`verified-by: bravebot_cli::xai_sign_in::doctor_says_an_xai_sign_in_is_stored_where_a_start_would_and_asks_the_account_nothing`
`verified-by: bravebot_cli::xai_sign_in::an_xai_sign_in_that_cannot_be_read_is_said_before_the_routes_and_the_report_says_it_once`
`verified-by: bravebot_tui::app::tests::backends_models::a_start_is_offered_what_the_account_listed_in_the_pickers_order_and_nothing_else`
`verified-by: bravebot_tui::app::tests::backends_models::a_start_is_not_offered_a_model_the_machine_level_layer_refuses`
`verified-by: bravebot_tui::app::tests::backends_models::a_start_is_not_offered_an_xai_model_the_machine_level_layer_refuses`
`verified-by: bravebot_agent::backend::accounts_to_ask_names_the_stored_accounts_only_where_nothing_serves_and_nothing_was_named`
`verified-by: bravebot_ui_bridge::models::a_start_offers_the_accounts_listed_models_without_a_refused_one`
`verified-by: bravebot_ui_bridge::models::a_start_offers_no_compiled_row_and_says_the_listing_failed`
`verified-by: bravebot_ui_bridge::models::a_refused_or_ended_account_offers_nothing_and_says_why`
`verified-by: bravebot_ui_bridge::models::a_start_asks_only_the_stored_accounts`
`verified-by: bravebot_ui_bridge::models::the_chatgpt_rows_come_before_the_xai_rows`
`verified-by: bravebot_ui_bridge::models_start_on_tests::a_served_model_is_not_asked_about_and_no_account_is_asked`
`verified-by: bravebot_ui_bridge::models_start_on_tests::a_named_model_is_never_asked_about`
`verified-by: bravebot_ui_bridge::models_start_on_tests::a_recorded_model_is_never_asked_about`
`verified-by: bravebot_ui_bridge::models_start_on_tests::a_served_recorded_pick_is_not_asked_about_where_the_default_is_unserved`
`verified-by: bravebot_ui_bridge::models_start_on_tests::a_stored_sign_in_on_an_unserved_default_asks_with_the_accounts_rows`
`verified-by: by-construction (the renderer is not a crate this workspace compiles, so ui/scripts/pick-account-model.test.mjs holds the question to a conversation that is not a bot's, runs no turn and has no model picked, keeps a decline until the accounts change, holds a malformed bridge answer to being no question, and holds a pick to being stored for that conversation alone; make check-ui runs the test)`
`verified-by: by-construction (ui/scripts/allow-list.test.mjs holds models.startOn to being allowed and to forwarding only the session and the model to the bridge; make check-ui runs the test)`

<a id="BACKEND-40"></a>
### BACKEND-40: completed replies keep reported usage even when their content is unusable

Clients decode and validate usage separately from assistant content. A completed reply with empty
content, malformed content or tool calls, or an output-limit error retains valid reported usage.
Earlier valid text does not make a malformed reply usable, including when a later JSON frame is
damaged. The error keeps its original category, request count and safe reporting path.

For a whole reply, the response body must have arrived. For a stream, the protocol must say the
reply ended: an aichat finish reason or `[DONE]`, or a Bedrock message stop. Transport EOF is not
that signal. Cancellation after protocol completion retains reported usage even while the socket
is open, and still returns cancellation. Usage metadata on its own does not complete a reply.
A later stream exception or framing error does not erase usage already reported for a completed
reply, even when it arrives in the same read as the completion and usage frames. If it
causes a retry, the completed attempt's cost remains charged exactly once whether the later
attempt succeeds, fails, or is cancelled during backoff. Reply content and progress restart on
retry. Each attempt starts with unknown usage; completed costs from earlier attempts remain
separate and are added to the call total. Unfinished attempts contribute no estimate. A total
containing a measured zero remains known; a call with no completed reported usage remains unknown.
The final attempt's prompt measurement is separate from these cumulative costs. A cost a reply states
([BACKEND-31](backends.md#BACKEND-31)) follows its usage: it is retained and added with that reply's
tokens and with no other.

Retained usage resets at the start of each call, including a call cancelled before sending.
Unknown usage remains distinct from a measured zero. Both input and output token counts must be
present as unsigned integers; missing counts do not mean zero.
Invalid or absent usage, and usage from an unfinished reply, contributes no estimate to a failed
or cancelled request. Backend errors carry
known usage to callers without exposing response content or changing the failure diagnosis.

**Why.** A service can finish and charge for a reply that the caller cannot use. Losing its bill
would understate the cost; charging an unfinished reply would claim a cost not yet known.

`verified-by: bravebot_aichat::client::completed_retry_usage_survives_success_failure_and_backoff_cancellation`
`verified-by: bravebot_bedrock::lib::completed_retry_usage_survives_success_failure_and_backoff_cancellation`
`verified-by: bravebot_aichat::client::malformed_whole_reply_keeps_known_usage`
`verified-by: bravebot_aichat::client::malformed_streamed_reply_keeps_known_usage`
`verified-by: bravebot_bedrock::lib::malformed_replies_keep_only_valid_reported_usage`
`verified-by: bravebot_bedrock::lib::output_limit_keeps_completed_usage`
`verified-by: bravebot_bedrock::lib::completed_usage_survives_later_exception`
`verified-by: bravebot_aichat::protocol::adding_usage_adds_the_costs`
`verified-by: bravebot_bedrock::lib::completed_usage_survives_later_corrupt_frame`
`verified-by: bravebot_bedrock::eventstream::events_before_corruption_survive_any_read_boundary`
`verified-by: bravebot_aichat::client::malformed_json_stream_keeps_usage_without_accepting_earlier_text`
`verified-by: bravebot_bedrock::lib::cancellation_before_eof_keeps_only_protocol_completed_usage`
`verified-by: bravebot_agent::turn::completed_stream_keeps_usage_when_cancelled_before_socket_closes`
`verified-by: bravebot_aichat::call::the_total_is_the_retried_usage_plus_the_completed_usage`
`verified-by: bravebot_aichat::call::a_measured_zero_stays_known_and_nothing_measured_stays_unknown`
`verified-by: bravebot_aichat::call::an_attempt_that_reports_nothing_replaces_the_one_before_it_with_nothing`
`verified-by: bravebot_aichat::call::billing_adds_the_earlier_attempts_to_the_reply`
`verified-by: bravebot_aichat::call::usage_of_the_earlier_attempts_is_carried_into_the_reply`

<a id="BACKEND-41"></a>
### BACKEND-41: how long a reply may run belongs to the model, and an exported figure outranks it

A Bedrock request states a ceiling on the reply, and so does a request to an `anthropic` entry, whose
API requires one. A configured model may state its own, out of the same `limit` block its context
window comes from and under the same rule. One exported variable
states a ceiling for every model this build reaches and outranks whatever any of them stated. Where
nothing states one, the request carries an assumed 32,000 tokens. A model that refuses a request
carrying the assumed figure is asked again with 8,192, and no later request carries the assumed
figure to that model, on the terms [BACKEND-22](#BACKEND-22) gives the level. A stated figure is
never lowered. Nothing is asked over the network to find out, and nobody is required to supply it.

The ceiling a request carries also says how long its reply is given
([NET-5](network-egress.md#NET-5)): two minutes to read the prompt, then as long as the ceiling
takes to write at 25 tokens a second, and never less than the bound the egress layer puts on a
reply of unstated length. A ceiling of 32,000 tokens is given 23 minutes and 20 seconds, one of
8,192 the egress layer's ten minutes. A streamed reply is given it from the moment it begins, and
waits to begin as long as any other reply; one asked for whole is given it for that wait as well,
since the model writes it before any of it is sent. The gap allowed between two pieces of the reply
is the egress layer's whatever the ceiling, or the one the account's block states
([BACKEND-55](#BACKEND-55)).

The aichat endpoint and an OpenAI-compatible gateway state no ceiling at all, so nothing here applies
to them: their requests carry no such field and whatever bounds a reply there belongs to the service.
A Responses request carries `max_output_tokens` where somebody stated a ceiling and is given the time it
allows on the same terms; where none was stated it carries none and is bounded as a gateway's is.
An `anthropic` entry is given the time its ceiling allows on the same terms as Bedrock.

**Why.** A ceiling below what the model allows costs the tail of a long answer, and a tool call the
ceiling cuts off costs the call, [BACKEND-42](#BACKEND-42) keeping the text and never the calls. One
above what it allows is a request the service refuses. Bedrock fronts models from several providers
whose ceilings differ by an order of magnitude, an inference-profile ARN does not say which model is
behind it, and no endpoint there reports the figure, so there is nothing to resolve a guess against.
The refusal is the answer, and it costs one request per model per process, so the assumed figure is
one that holds for the models a tier usually names rather than for the least of them: 32,000 is
within what every model on Anthropic's current lineup allows, the smallest allowing 64,000. The
fallback has to hold for a model nothing here can identify, so it is low.

The assumed figure is not the largest those models allow, because it is also a reservation. Bedrock
deducts a request's input and its ceiling from the account's tokens-per-minute quota when the request
starts, and refunds the difference when it ends, so on an inference profile a team shares a larger
ceiling is fewer requests at once before any of them is throttled.

The time a reply is given follows its ceiling because the ceiling is the one figure here that says
how long the reply can run. At the slowest rate measured on Bedrock, about 69 tokens a second on
Claude Opus 5.5, the egress layer's ten minutes end any reply past about 41,000 tokens while the
model is still writing it, and a stated ceiling of 128,000 needs half an hour. The reply cut off is
billed, and asked for again where [BACKEND-37](#BACKEND-37) sends a stopped reply again, to be cut
off at the same point. The rate assumed is well under half the slowest measured so that a slow day
still finishes, and the bound is never lowered below the egress layer's because a reply short
enough for that bound was never the problem.

A stated figure is somebody's statement about the model. Sending less in its place would cut short
the replies they said could run, and a refusal of the figure they chose is theirs to see. The
variable exists because the three tier names have no block to state anything in, and they are how
most people reach this backend: without it the only models whose ceiling could be raised would be
the ones a `provider` block already named.

`verified-by: bravebot_config::provider::a_stated_reply_ceiling_is_read_per_model`
`verified-by: bravebot_config::provider::a_limit_missing_either_half_states_no_window`
`verified-by: bravebot_config::lib::an_exported_reply_ceiling_outranks_every_stated_one`
`verified-by: bravebot_config::lib::a_reply_ceiling_that_is_not_a_figure_leaves_the_stated_one_standing`
`verified-by: bravebot_config::lib::an_exported_reply_ceiling_reaches_an_anthropic_entry_ahead_of_its_models_own`
`verified-by: bravebot_bedrock::lib::a_request_carries_the_ceiling_its_own_model_states`
`verified-by: bravebot_bedrock::lib::an_assumed_ceiling_a_model_refuses_is_stepped_down_and_remembered`
`verified-by: bravebot_bedrock::lib::a_stated_ceiling_is_never_stepped_down`
`verified-by: bravebot_bedrock::lib::the_level_is_given_up_before_the_ask_for_arguments_as_written`
`verified-by: bravebot_bedrock::lib::the_time_a_reply_is_given_follows_the_ceiling_its_request_carries`
`verified-by: bravebot_bedrock::lib::a_reply_still_being_written_is_not_cut_off_by_a_bound_its_ceiling_did_not_set`
`verified-by: bravebot_config::provider::an_anthropic_reply_ceiling_is_the_exported_budget_then_the_models_own`
`verified-by: bravebot_aichat::client::an_assumed_ceiling_a_model_refuses_is_stepped_down_and_a_stated_one_never_is`
`verified-by: bravebot_aichat::client::an_exported_reply_ceiling_is_the_one_an_anthropic_request_carries`
`verified-by: bravebot_aichat::anthropic::a_reply_is_given_the_time_its_ceiling_takes_to_write`

<a id="BACKEND-42"></a>
### BACKEND-42: a reply the ceiling stopped is kept for what it said and never for what it asked

A reply that reaches its ceiling having written something is returned as a reply, marked as having
stopped short, with its reported usage. Its tool calls are not returned: a reply cut off carries
none, whatever the service sent, so no call from it is made; the turn tells the planner why and
asks again once for each kind of stop ([TURN-7](turns.md#TURN-7)). A reply that reaches the
ceiling having written nothing is a failure, and the failure names the ceiling.

Either way what the reply was doing when it stopped travels with it: the call it was part way
through, where its last block was one, with how many bytes of its arguments had arrived, and
whether any of its reasoning arrived. The call's tool is named as the request offered it, and a name the request never offered is reported as a tool
call and nothing more. A failure says which of the three it was: part way through a call,
thinking, or neither.

**Why.** Everything the model wrote before the cutoff is the turn's work, and reporting only that
it was too long destroys it to say so. The same argument settled the same question for a capped
`run`, whose output is collected after the kill rather than thrown away with the error. The usage
half of this is BACKEND-40 and was settled first; the text is worth more than the bill.

The calls are the exception because a cutoff lands wherever the model happened to be. Arguments
that stopped mid-string are not arguments, and a streamed call whose arguments had not begun
arrives as a call with none at all: `write_file` with an empty object, which is a call nobody
asked for being handed to a turn loop that would run it. Nothing distinguishes that from a
finished call except the stop reason, and the stop reason says not to trust any of them.

What the reply was doing is kept because the remedies differ and nothing else that survives the stop
says which applies. A reply that spent the ceiling on one file's worth of argument is asked for in
smaller parts, and one that spent it thinking is not helped by that. All of it is read from which
events arrived, never from what they said, and the one name is copied from the request, since the
report reaches the person and the planner and the reply's spelling of a name is text a page could
have written. The cost is a call to a tool the request did not offer being
reported without its name. A call with text after it is not the one reported: the model finished
it and was writing the text when the ceiling fell.

`verified-by: bravebot_bedrock::lib::a_reply_the_ceiling_stopped_keeps_its_text_and_asks_for_no_tools`
`verified-by: bravebot_bedrock::lib::output_limit_keeps_completed_usage`
`verified-by: bravebot_bedrock::lib::reaching_the_token_ceiling_is_not_retried`
`verified-by: bravebot_bedrock::lib::a_stopped_call_to_a_tool_nobody_offered_is_not_named`
`verified-by: bravebot_bedrock::lib::a_reply_the_ceiling_stopped_while_it_was_thinking_says_so`
`verified-by: bravebot_bedrock::lib::a_reply_the_ceiling_stopped_says_how_much_of_its_call_had_arrived`
`verified-by: bravebot_bedrock::lib::a_call_followed_by_text_is_not_the_one_the_ceiling_stopped`
`verified-by: bravebot_aichat::client::a_reply_the_ceiling_stopped_keeps_its_text_and_asks_for_no_tools`
`verified-by: bravebot_aichat::client::a_reply_the_ceiling_stopped_before_it_wrote_anything_names_the_ceiling`
`verified-by: bravebot_aichat::lib::a_reply_the_ceiling_stopped_is_described_in_one_sentence_per_state`
`verified-by: bravebot_bedrock::lib::a_reply_the_ceiling_stopped_is_described_as_the_aichat_client_describes_it`
`verified-by: bravebot_agent::failure_categories::a_reply_the_ceiling_stopped_before_it_wrote_anything_is_diagnosed_at_its_ceiling`
`verified-by: bravebot_agent::backend::a_reply_stopped_at_the_ceiling_reports_which_ceiling`
`verified-by: bravebot_session::sessions::a_reply_stopped_at_the_ceiling_says_what_it_was_writing`
`verified-by: bravebot_ui_bridge::wire::a_reply_stopped_at_the_ceiling_crosses_with_the_ceiling_and_what_it_was_writing`

<a id="BACKEND-43"></a>
### BACKEND-43: a settings file names the effort level, and a checkout's outranks a pick

An `effort` key in the settings files names how hard the model is asked to think, taking the words
`/effort` takes. A level recorded with `/effort` ranks as the person's own file does, which is the
rung [BACKEND-11](#BACKEND-11) gives a model pick: it outranks the key in `~/.bravebot/settings.json`,
and is outranked by one in a checkout's `.bravebot/settings.json` or `.bravebot/settings.local.json`,
or in the file `--settings` named. Above all of it are `--effort`, for the one run it starts, and a
level picked with `/effort` in the session that is running. Whatever answers is what every surface
asks for: the interface, a session in lines, a one-shot run, and every turn and plan run of the desktop
window. The window's model picker records a level in the record `/effort` keeps, or removes it for
Default, and reads it back with whether a checkout's file outranks it in the folder of the session it
is open for, so it can say a pick changes nothing there. A folder's own record, made with
`/effort project`, decides the level over that record unless a checkout's file outranks both: the
report then gives the global record as the one recorded and says the folder's record overrides it, a
pick in the picker still edits the global record, and the picker keeps showing the level in force and
says the folder's level applies instead, except for a model that takes no level, where it says only
that. The ChatGPT notice that a conversation keeps the level it began with compares that level with
the level in force that the bridge reports, and not with the global record. A checkout's file naming a word that is no
level still outranks the pick, so the picker is told it is outranked while no level is in force. A
record the window could not write is an error to the picker, which then shows the level it had.
The ChatGPT account is sent one level for a whole session, so a window's session begins with the
level a turn in its folder asks for when it opens, ranked as above, and not with the record alone.

The word is read on the terms [SESSION-15](sessions.md#SESSION-15) reads the recorded one on, by the
same rule and in one place. A word this program does not define is no level at all rather than a
level of something, so it never reaches a request field. Named in a layer that outranks the record,
it still outranks the record, and the run asks for no level: the layer said something, and what it
said was not a level. A blank, or a value that is not a string, is absence on the footing the
`model` key's is: it does not outrank a pick, and it still displaces the key a lower file named, so
with nothing recorded the run asks for no level. `--effort` takes only a word this program defines,
and refuses any other before a run starts. Whether the level then goes out at all is still
[BACKEND-22](#BACKEND-22)'s question, and a level the model in force reads none of is withheld and
not forgotten, whichever of them named it. Nothing is recorded: a level a file named is not a pick,
and writing one down would make reading a file once enough to outlive the file.

Nothing else names a level: no release bakes one in, no variable is read for one, and the
machine-level layer of [BACKEND-38](#BACKEND-38) does not pin it.

A level chosen with `/effort project` or `/effort project <level>` is stored per project under
`~/.bravebot/project-effort/<key>`, keyed as the project's model record is (the readable name of the
directory followed by a digest of its path), outranks a global `/effort` pick in that project,
yields when a
checkout's settings or `--settings` outrank a pick, and is cleared with `/effort project clear`. The
`default` row of the picker in the project scope, which asks for no level, records the word `none`
in that file: the project then asks for no level, whatever the global level is, and the word is a
choice of its own, so a file that is absent leaves the question to the global level. A file holding
a word that is neither a level nor `none` is no choice. A level
chosen with `/effort session` ranks as a level chosen in the running session does: above
`/effort project`, above `--effort`, above the global recorded level and above every settings file,
for the session that chose it and for no other. It is written to no file of the effort setting, so
the next session opens on the level it would have had without it, and is cleared with
`/effort session clear`. Attempting to set a lower scope while a higher-precedence override is active
(global `/effort` while a project or session effort is set, or `/effort project` while a session
effort is set) is refused with an error naming the clear command to run first. The
session record, which the Sessions screen reads for its Reasoning line, holds the level in force when
a turn finished. A turn that finished while a session-only level was in force leaves that level in the
record, as it does for a recorded level, and a level chosen after the last turn finished is not in it.
A resumed session opens on the project or global recorded level or the settings file's and not on a
session-only one, because nothing reads a level back out of a record into a running session. `/clear`,
`/handoff` and `/branch` keep a session-only level for the session that chose it. An incognito session
takes it and writes nothing.

**Why.** A pick is stored once per person and read back by every run. Ranked above every file, it
would be the one thing a checkout cannot override: two checkouts in one account cannot want
different levels, and "the work in this repository is worth thinking hard about" is undone by
whatever the reader last picked anywhere else. Ranked below every file, a level somebody picked in
the interface would lose to one they wrote into their own settings once and forgot. The person's own
file and the pick are the same person at the same rung, so the later of the two answers, and a
checkout outranks both because it is the one thing that can tell one checkout from another. A script
that wants its own level for one run says so with `--effort`, the way [CLI-9](cli.md#CLI-9) lets it
say `--model`.

[BACKEND-11](#BACKEND-11)'s other half does not transfer: the `model` key sits above the baked-in
default because a build made with a default model bakes it in, and a key ranked below it would change
nothing on any binary made that way. Nothing bakes in a level, so there is no such rung here.

**One rule reads both words.** Both come out of a file somebody may have edited by hand, so a
settings file naming nonsense is read the way a hand-edited record naming nonsense is, rather than
each being trusted where it came from. Two spellings of that rule is where the two would drift, and
what drifting costs is a word no service defines in a request field.

`verified-by: bravebot_config::settings::a_top_level_effort_key_is_read`
`verified-by: bravebot_config::settings::an_effort_word_is_read_as_the_file_spelled_it`
`verified-by: bravebot_config::settings::an_effort_that_is_blank_or_not_a_string_names_nothing`
`verified-by: bravebot_config::settings::the_closest_layer_that_named_an_effort_wins`
`verified-by: bravebot_config::settings::a_layer_above_the_home_one_does_not_pick_a_model`
`verified-by: bravebot_config::settings::the_home_layer_does_not_outrank_a_saved_pick`
`verified-by: bravebot_config::settings::a_layer_above_that_names_nothing_does_not_outrank_a_saved_pick`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_provider_block_is_not_obeyed`
`verified-by: bravebot_session::store::a_checkouts_level_outranks_the_saved_pick_and_the_home_file_does_not`
`verified-by: bravebot_session::store::a_settings_file_naming_no_level_asks_for_none`
`verified-by: bravebot_tui::persist::a_recorded_level_answers_between_a_checkouts_file_and_the_persons_own`
`verified-by: bravebot_tui::persist::a_level_chosen_for_this_session_is_recorded_nowhere_and_the_next_session_ignores_it`
`verified-by: bravebot_tui::app::tests::backends_effort::a_session_only_level_is_asked_for_over_the_record_and_the_files_and_the_next_session_ignores_it`
`verified-by: bravebot_session::store::a_project_choice_of_no_level_is_kept_and_outranks_the_global_level`
`verified-by: bravebot_session::store::project_pick_outranks_global_pick_and_yields_to_outranking_settings`
`verified-by: bravebot_tui::app::tests::commands_other::a_directory_change_reads_the_new_projects_pick_by_the_rules_the_start_applies`
`verified-by: bravebot_ui_bridge::effort::the_picker_reads_the_level_recorded_for_the_folder`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/effort-report.test.mjs holds the picker's report after a pick to changing the recorded level and the level in force where no project level exists, to changing only the recorded level where the project level decides, including a project that chose no level, to saying that a model takes no level before saying a project level applies, and to keeping the level the session began with; make check-ui runs it)`
`verified-by: bravebot_session::store::the_project_effort_record_decides_unless_settings_outrank_a_pick`
`verified-by: bravebot_tui::app::tests::backends_effort::a_resume_after_a_session_only_level_opens_on_the_recorded_level`
`verified-by: bravebot_tui::app::tests::commands_effort::a_turn_begun_after_effort_session_is_asked_for_that_level`
`verified-by: bravebot_tui::app::tests::backends_effort::a_session_only_level_survives_a_clear_and_a_handoff`
`verified-by: bravebot_tui::app::tests::sessions_records::a_branch_keeps_a_session_only_level_chosen_after_the_last_turn_and_records_it_nowhere`
`verified-by: bravebot_tui::app::tests::sessions_records::the_record_and_a_branch_hold_the_level_in_force_when_the_last_turn_finished`
`verified-by: bravebot_tui::app::tests::backends_effort::an_incognito_session_takes_a_session_only_level_and_writes_nothing`
`verified-by: bravebot_cli::running::a_run_sends_the_level_a_settings_file_named_where_nothing_is_recorded`
`verified-by: bravebot_cli::running::a_run_sends_a_checkouts_level_over_the_recorded_one`
`verified-by: bravebot_cli::running::a_run_sends_the_level_the_command_line_named_over_every_other`
`verified-by: bravebot_cli::main::an_effort_flag_names_the_level_a_run_asks_for`
`verified-by: bravebot_cli::main::an_effort_flag_naming_no_level_is_refused`
`verified-by: bravebot_ui_bridge::effort::a_level_picked_in_the_window_is_recorded_where_the_terminal_reads_it`
`verified-by: bravebot_ui_bridge::effort::a_word_naming_no_level_is_refused_and_nothing_is_recorded`
`verified-by: bravebot_ui_bridge::effort::a_checkouts_level_outranks_the_pick_and_the_window_is_told`
`verified-by: bravebot_ui_bridge::effort::a_checkouts_unknown_level_word_outranks_the_pick_and_leaves_none_in_force`
`verified-by: bravebot_ui_bridge::effort::a_level_that_could_not_be_saved_is_reported_and_not_claimed`
`verified-by: bravebot_ui_bridge::account_session_tests::a_desktop_turn_and_plan_run_started_through_the_bridge_ask_for_the_recorded_level`
`verified-by: bravebot_ui_bridge::account_session_tests::a_session_opens_with_the_level_its_project_settles_on`
`verified-by: bravebot_ui_bridge::account_session_tests::a_session_opens_with_the_level_recorded_for_its_project`
`verified-by: bravebot_cli::running::a_run_asks_for_the_level_picked_for_its_project`
`verified-by: bravebot_ui_bridge::account_session_tests::a_desktop_turn_and_plan_run_ask_for_the_level_they_were_given`
`verified-by: bravebot_config::managed::a_name_outside_the_pinnable_set_pins_nothing`

<a id="BACKEND-44"></a>
### BACKEND-44: a streamed Bedrock request offering a tool asks for its arguments as they are written

A streamed Bedrock request that offers the model a tool asks for each tool argument as the model
writes it, in the field that service hands to the model without reading, as the beta the Anthropic
API names for it. A whole-reply request and a request offering no tool do not ask. A model that
refuses a request carrying the ask is asked again without it, and no later request carries it to
that model, on the terms [BACKEND-22](#BACKEND-22) gives the level: what one model refused says
nothing about another, a request refused without the ask as well settles nothing and is not
remembered, and the order the concessions are given up in is that clause's to state. So a request
refused on its contents for a reason of its own, a prompt too long for the model among them, is sent
once more without the ask before that refusal is reported, and so is the next one.

A streamed request to an `anthropic` entry asks the same of the service in the field that API
documents for it, `eager_input_streaming` on each tool it offers, and not in the beta Bedrock is asked
with. It is given up last of the concessions that request carries, after the cache, the level and the
ceiling, and is remembered on the same terms. A whole-reply request does not carry it.

An argument that arrives this way is handed to the turn loop exactly as the model wrote it. One that
does not parse is a failed call the planner is told about, and it never runs: nothing repairs it or
closes it on the way to being dispatched. The conversation sent on the next round carries that call
with an empty object for its arguments, this service taking nothing but an object there, beside the
result saying it failed. That result quotes what was received and says the call was not empty
([TOOL-7](tools/tool-surface.md#TOOL-7)).

**Why.** Without the ask the service holds an argument back until the model has finished writing it,
so a `write_file` whose contents are a whole program is the tool's name and then silence for as long
as the program takes to write. The egress layer cuts a connection that has sent nothing for two
minutes, which a long enough file outlasts, and reports it as a request that did not get through.
Measured on Bedrock against Claude Opus 5.5, one call writing a file of about 1,900 tokens sent
nothing for 17 seconds and then all of it; with the ask, no gap in the same call was longer than 2.4
seconds. The per-tool field the Anthropic API documents for the same thing is not what is sent,
because this API drops a key it does not define from a tool's description: sent, it left the silence
as long, and a made-up key in the same place is answered as readily.

Streamed only, because a whole reply arrives at once however its arguments were written, so there
the ask buys nothing and gives up the service's check that an argument parses. That check is the
ask's cost where it is sent, which is why a call that does not parse fails where it is dispatched: a
repaired argument is a call the model never finished, and a file written from one is reported
written.

`verified-by: bravebot_bedrock::protocol::the_level_and_the_ask_for_arguments_as_written_travel_together`
`verified-by: bravebot_bedrock::lib::only_a_streamed_request_offering_a_tool_asks_for_arguments_as_they_are_written`
`verified-by: bravebot_bedrock::lib::a_refused_ask_for_arguments_as_written_is_given_up_and_remembered`
`verified-by: bravebot_bedrock::lib::the_level_is_given_up_before_the_ask_for_arguments_as_written`
`verified-by: bravebot_bedrock::lib::a_streamed_argument_that_does_not_parse_is_handed_on_as_written`
`verified-by: bravebot_bedrock::lib::a_probe_that_settled_nothing_leaves_what_was_known`
`verified-by: bravebot_bedrock::protocol::unparseable_arguments_become_an_empty_object_rather_than_dropping_the_call`
`verified-by: bravebot_agent::tools::tests::arguments::a_call_whose_arguments_do_not_parse_fails_and_writes_nothing`
`verified-by: bravebot_aichat::anthropic::protocol::asking_for_arguments_as_written_marks_every_tool_and_nothing_else`
`verified-by: bravebot_aichat::client::a_whole_anthropic_request_asks_for_neither_a_stream_nor_arguments_as_written`
`verified-by: bravebot_aichat::client::an_anthropic_stream_refused_on_its_contents_gives_up_the_ask_for_arguments_last`

<a id="BACKEND-45"></a>
### BACKEND-45: a streamed reply reports the call being written, and its count moves with the argument

While a streamed reply arrives, the output count it reports goes up by one for each piece of a tool
argument, as it does for each piece of the reply's words, from Brave's endpoint, an OpenAI-compatible gateway
and Bedrock alike.
The service's own figure replaces that tally once it arrives, and a piece arriving after it adds
nothing. The name of the call the model is writing is reported with the same progress from the
moment the call opens, before any of its argument has arrived, labelled as the reply's words are.

The tally of argument pieces is never charged. A reply is charged the service's figure, and one that
ends without a figure is charged the tally of its words alone, however much argument it carried.
The turn counts each round on from what its count last showed where that is more than the round was
charged, so the count a person watches does not fall between rounds.

**Why.** With [BACKEND-44](#BACKEND-44) an argument arrives in pieces, but a count that moved only
for words stood still for as long as a file took to write, which on a screen reads as a stall. The
tally is for that screen. Counting it in the charge as well would raise what every reply without a
figure costs a person, which is a question about the estimate and not about the screen.

`verified-by: bravebot_bedrock::lib::an_argument_is_tallied_as_it_arrives_and_its_call_named_from_the_start`
`verified-by: bravebot_bedrock::lib::progress_names_the_call_being_written_and_counts_its_argument`
`verified-by: bravebot_aichat::protocol::a_call_being_written_is_named_and_counted`
`verified-by: bravebot_agent::turn::the_call_being_written_reaches_the_interface_before_it_runs`

<a id="BACKEND-46"></a>
### BACKEND-46: a streamed Bedrock request asks for the model's thinking as it happens

A streamed Bedrock request asks for the model's thinking to be sent as it thinks, in the field that
service hands to the model without reading, as `thinking: {"type": "adaptive", "display":
"summarized"}`: adaptive thinking, where the model decides how much to think, shown as it goes. A
whole-reply request does not ask. The thinking that
arrives is handed to the caller as it arrives, for a screen to draw on request
([VIEW-33](terminal-transcript.md#VIEW-33)) and for nothing else: none of it becomes the reply's
words or its record in the conversation, and a reply that carried it is as readable as one that did
not. A model that refuses a request carrying
the ask is asked again without it, and no later request carries it to that model, on the terms
[BACKEND-22](#BACKEND-22) gives the level, that clause stating the order the concessions go in.
A later session is told what this one found, as [BACKEND-63](#BACKEND-63) says.

**Why.** A model that thinks before it writes sends nothing while it does unless asked, and the
egress layer cuts a connection that has sent nothing for two minutes. Measured on Bedrock, Claude
Opus 5.5 at the level `max` thought for 32,000 tokens and sent nothing for 379 seconds. With the ask
the same model sent its thinking throughout: the longest gap was 6.0 seconds in 88 at the level
`high`, and 7.6 seconds in 24 with no level. The ask does not make it think harder. With no level it
wrote 2,016 tokens in 24.1 seconds with the ask and 1,949 in 25.0 without, and without it opened the
reply only after 11.5 seconds of silence, with an empty block where the thinking would have been. A
round that sends back a tool call without the thinking before it is answered, so the thinking read
past costs the next round nothing. The field carries a `type` because the service requires one and
refuses the field without it with `thinking.type: Field required`, which the concession path reads
as a model that will not show its thinking and then remembers for thirty days. `enabled` is refused
on these models in favour of `adaptive` with `output_config.effort`. Streamed only, because a whole
reply arrives at once however it
was thought.

The ask names the type because a field naming only the display is refused by Claude Sonnet 5.5.
Measured on Bedrock on 2026-12-02, one streamed request each at the level `high`: Sonnet 5.5 answered
`thinking: {"display": "summarized"}` with 400 `thinking.type: Field required`; asked for adaptive
thinking it sent its thinking, the first byte after 2.8 seconds and the longest gap 4.7 seconds; asked
nothing it sent its first byte after 88.1 seconds, with a gap of 87.4 seconds. Claude Opus 5.5 took
both forms, the longest gap 3.5 seconds without the type and 4.5 seconds with it. Claude Haiku 4.5
refused both, the adaptive one with 400 `adaptive thinking is not supported on this model`, and is
sent its requests without the field once it has refused. Asking every model for adaptive thinking
makes one ask and one fallback cover all three. Asking first without the type would cost each
Sonnet 5.5 session a refused request.

`verified-by: bravebot_bedrock::protocol::the_level_and_the_ask_for_arguments_as_written_travel_together`
`verified-by: bravebot_bedrock::lib::only_a_streamed_request_asks_to_show_thinking`
`verified-by: bravebot_bedrock::lib::thinking_that_arrives_stays_out_of_the_reply`
`verified-by: bravebot_bedrock::lib::thinking_reaches_progress_and_never_the_reply`
`verified-by: bravebot_bedrock::lib::the_ask_to_show_thinking_is_given_up_before_the_level`
`verified-by: bravebot_bedrock::lib::a_refused_ask_for_arguments_as_written_is_given_up_and_remembered`
`verified-by: bravebot_bedrock::lib::a_probe_that_settled_nothing_leaves_what_was_known`

<a id="BACKEND-47"></a>
### BACKEND-47: a pick is recorded as the tier it was, and a pick nothing serves is set aside

A model picked with `/model` that an AWS account named for a tier is recorded as that tier's word,
`opus`, `sonnet` or `haiku`. Any other pick is recorded as it is. A recorded name is read back as
[BACKEND-12](#BACKEND-12) reads a tier word, so a recorded tier names whatever model that tier names
at the next start.

Where the recorded pick is in force under [BACKEND-11](#BACKEND-11) and [BACKEND-39](#BACKEND-39)
would refuse it, while the configured model beneath it would be served, the pick is set aside for
that start. The interface, a session in lines and a one-shot run given no `--model` open on the
configured model and say which pick they set aside. `doctor` reports the configured model with the
pick beside it. The record is left as it is. Where the configured model would be refused as well,
nothing is set aside and the refusal is BACKEND-39's.

**Why.** An inference-profile ARN changes when the profile is recreated, and the tier variable is
what a person edits when that happens, which leaves a recorded ARN naming the old profile. That
record outranks the `model` key in the person's own file, reaches Brave's endpoint, and is refused
with advice to set the key it already outranks. Recording the tier word removes that case for picks
made from now on. A record written before this, or one naming a model of a gateway block that was
removed, still names nothing a configured service offers, and refusing it leaves somebody stuck on a
file no message names. The record is kept because the configuration that served it can return, such
as an `.envrc` that exports the tier variables in one checkout only.

`verified-by: bravebot_config::lib::a_tier_model_is_recorded_as_its_word_and_read_back_through_the_variable`
`verified-by: bravebot_agent::backend::a_recorded_tier_word_names_the_model_its_variable_names`
`verified-by: bravebot_agent::backend::a_pick_is_set_aside_only_for_a_default_that_is_served`
`verified-by: bravebot_agent::backend::a_pick_refused_for_a_bedrock_account_with_no_model_gives_way_to_a_served_default`
`verified-by: bravebot_tui::persist::a_picked_tier_is_recorded_as_its_word_and_follows_the_variable`
`verified-by: bravebot_ui_bridge::model_pick::a_tier_the_window_records_is_written_as_its_word`
`verified-by: bravebot_tui::persist::a_pick_nothing_serves_is_set_aside_and_named`
`verified-by: bravebot_cli::running::a_recorded_pick_nothing_serves_is_set_aside_for_the_configured_model`
`verified-by: bravebot_cli::running::a_recorded_pick_is_set_aside_for_a_named_aws_account_beside_an_empty_tier_account`
`verified-by: bravebot_cli::running::doctor_names_a_pick_it_sets_aside`
`verified-by: bravebot_cli::running::a_session_in_lines_sets_aside_a_pick_nothing_serves`

<a id="BACKEND-48"></a>
### BACKEND-48: the managed layer may say which models a machine requests and never add one

An administrator's layer may list the models a machine may request and the models it may not, by the
name a request would carry. It may not add a model to any roster, make one reachable, or name which
model is the default.

A model it refuses is not requested by any route: the `model` key, an exported
`BRAVEBOT_DEFAULT_MODEL`, the baked-in default, a recorded `/model` pick, `--model`, a delegate
definition, and the summary, advisor, plan and processor models and the goal judge's alike. The name is matched after a tier word is resolved
([BACKEND-12](#BACKEND-12)), so `opus` is checked as the model that tier names. `/model` does not
offer a refused model, and neither does the desktop window's roster, the configured model included; a
turn that window is asked to start on one is refused with the file that refused it. A refused delegate
definition is refused where it is read, naming the model and the file, and nothing is started for it.
`doctor` names `models.allow` and `models.deny` among the names the layer pins.

A recorded pick the layer refuses is set aside for the configured model, as a pick nothing serves is
under [BACKEND-47](#BACKEND-47), and the record is left as it is. The interface, a session in lines
and a one-shot run open on the configured model and say which pick they set aside and why. Where the
configured model is refused as well there is nothing to fall to: nothing is set aside, and the start
is refused with the file that refused and which of its lists did. A run whose model is refused for any
other reason is refused the same way. So is a background session's process, whether `bravebot bg`
started it or `reply`, `attach` or the supervisor started it again: it settles its model when it
starts, and ends before its first turn where the layer refuses that model.

**Why.** The names this layer may pin decide where a request goes, and after it has pinned the
endpoint, the AWS switch, the region, the profile and the three tiers, every other model name still
reaches the pinned account and is billed to it. So the layer answers where the traffic goes and not
what it spends, which is half of the case `managed.rs` exists for: an organisation that will not have
models reached through somebody's personal cloud account has nothing to say which models its own
account may serve.

A list of models can only remove capability, which is the test this layer's keys are already admitted
by ([SERVERS-12](mcp-servers.md#SERVERS-12)): there is nowhere in the layer to hold a roster, so an
entry permits a name some service already offers rather than making one reachable, and neither list is
a preference.

Not offering a refused model rather than refusing a chosen one, because a list holding a name that
cannot be asked for misdescribes the machine, and being refused after reading a row and choosing it is
a worse answer than the row not being there.

A refused pick falls to the configured model rather than stopping the session, for the reason
BACKEND-47 sets a pick aside: an administrator's list changes, the configuration that served the pick
can return, and a session that refused to open would leave somebody with no way to work while the
model under their pick is one the layer allows.

**How it is built.** The keys are `"models": { "allow": [...], "deny": [...] }` in `managed.json`,
the file [BACKEND-38](#BACKEND-38) reads. An entry is the model's name as a request carries it,
compared exactly once trimmed: an inference-profile ARN, or a roster slug such as `z-ai/glm-4.6`.
A gateway model is refused by a deny entry that names the name the person asked for, the map key,
the id the gateway is sent, or the gateway id joined with a slash to either of those. An allow
entry permits it only when the entry names the id the gateway is sent, or the gateway id joined to
that id. The map key is written in the person's own settings, so an allow entry that names only the
key does not permit a request that sends a different id. Where the map key is the sent id, the
spellings are `openrouter/z-ai/glm-4.6` and `z-ai/glm-4.6`, and an entry naming either one answers
for the model. Where they differ, an entry `mine` that sends `gpt-4o` is refused by a deny of
`mine`, `openrouter/mine`, `gpt-4o` or `openrouter/gpt-4o`, and permitted by an allow of `gpt-4o`
or `openrouter/gpt-4o` only. A deny of `mine` does not refuse a request that asks for `gpt-4o`
and does not select `mine`. A deny of the map key refuses the alias even where the allow list
names the sent id. A name that is not a configured key is not that entry
([BACKEND-76](#BACKEND-76)). The spellings are those of the service that answers the name
([BACKEND-3](#BACKEND-3)). Bedrock is asked before a gateway, so a bare name Bedrock offers is
matched by that name alone, including where a gateway lists the same key and sends a different id.
An allow entry that names only that sent id does not permit the Bedrock request, and a deny of the
sent id does not refuse it. The gateway's qualified spelling is still matched as the gateway route.
The same holds where the gateway entry names no separate sent id, so that qualified spelling is the
gateway id joined to the Bedrock id. A deny or an allow written only as that spelling answers for
the gateway route and does not answer for the bare name.
A ChatGPT or xAI account model has two spellings in the
same way, `chatgpt/gpt-5` and the `gpt-5` the account is sent, or `xai/grok-4.5` and `grok-4.5`, and
an entry naming either one answers for it likewise.

Without an `allow` list, every model not denied is requested as before. With one, a model no entry
names is refused, and `"allow": []` refuses every model. A deny entry wins over an allow entry naming
the same model. Only a list counts: a string, an object, `null` or anything else under either key
decides nothing, and an empty `deny` denies nothing, which `doctor` does not report either. An entry
that is not a name is skipped. In a deny list it denies nothing; in an allow list it allows nothing,
which is one fewer model requested rather than a list that decides nothing.

A model that searches the web before it replies and is reached over chat completions
([LABEL-8](labels.md#LABEL-8)) is refused as a model the layer excludes is, by the same check in
`Config::model_refused`, but no file is named: nothing a person wrote refused it, so the reason is
that the model searches the web before it replies. A model the layer also denies keeps its file. The
same id reached in the Responses protocol is not refused. The check reads the model's own effective
protocol ([BACKEND-61](#BACKEND-61)), not only the entry's: a model moved to chat completions by
its own `npm` is refused for searching there though its entry answers in the Responses protocol,
and a sibling under the same entry and the same sent id that keeps the entry's protocol is not
refused for it. Every route above asks the one check: the
start, a recorded pick, the picker, a definition's `model`, the summary, advisor, plan and processor
models, and the goal judge.

`verified-by: bravebot_config::managed::a_model_allow_list_requests_only_what_it_names`
`verified-by: bravebot_config::managed::an_empty_model_allow_list_requests_nothing`
`verified-by: bravebot_config::managed::a_denied_model_is_refused_even_where_the_allow_list_names_it`
`verified-by: bravebot_config::managed::without_a_model_allow_list_only_what_is_denied_is_refused`
`verified-by: bravebot_config::managed::a_models_block_that_is_not_a_pair_of_lists_decides_nothing`
`verified-by: bravebot_config::managed::a_model_allow_entry_adds_nothing_to_any_roster`
`verified-by: bravebot_config::lib::a_tier_word_is_checked_as_the_model_it_names`
`verified-by: bravebot_config::lib::a_managed_layer_silent_on_models_refuses_none`
`verified-by: bravebot_config::lib::a_gateway_model_is_matched_by_either_of_its_spellings`
`verified-by: bravebot_config::lib::a_deny_may_name_the_key_or_the_sent_id_and_an_allow_only_the_sent_id`
`verified-by: bravebot_config::lib::a_bedrock_name_a_gateway_alias_shares_is_matched_as_the_name_bedrock_is_sent`
`verified-by: bravebot_config::lib::a_qualified_gateway_entry_does_not_decide_the_bedrock_name_it_overlaps`
`verified-by: bravebot_config::lib::an_account_model_is_matched_by_either_of_its_spellings`
`verified-by: bravebot_agent::backend::a_model_the_managed_layer_refuses_is_served_by_nothing`
`verified-by: bravebot_agent::backend::a_pick_the_managed_layer_refuses_is_set_aside_with_the_file_that_refused_it`
`verified-by: bravebot_cli::import::a_start_on_a_model_the_managed_layer_refuses_is_ended`
`verified-by: bravebot_cli::plain::a_hosted_start_on_a_model_the_managed_layer_refuses_is_ended`
`verified-by: bravebot_cli::plain::a_hosted_start_in_a_managed_layer_that_refuses_the_model_ends_before_any_question`
`verified-by: bravebot_tui::app::tests::backends_models::the_picker_does_not_offer_a_model_this_machine_may_not_request`
`verified-by: bravebot_tui::app::tests::backends_models::a_definition_naming_a_model_this_machine_may_not_request_is_refused`
`verified-by: bravebot_tui::persist::a_pick_the_managed_layer_refuses_is_set_aside_and_names_the_file`
`verified-by: bravebot_ui_bridge::models::the_window_neither_offers_nor_requests_a_model_this_machine_refuses`
`verified-by: bravebot_ui_bridge::models::the_window_refuses_a_model_that_searches_the_web_without_naming_a_file`
`verified-by: bravebot_agent::turn::a_delegate_whose_model_the_managed_layer_denies_sends_nothing_and_names_the_file`
`verified-by: bravebot_agent::turn::a_definitions_model_names_key_mapping_to_a_denied_model_sends_nothing`
`verified-by: bravebot_agent::turn::a_definitions_denied_model_names_key_mapping_to_an_allowed_model_runs_on_it`
`verified-by: bravebot_agent::turn::an_addressed_definition_whose_model_the_managed_layer_denies_sends_nothing_and_names_the_file`
`verified-by: bravebot_agent::turn::a_skill_whose_model_the_managed_layer_denies_keeps_the_sessions_model_and_names_the_file`
`verified-by: bravebot_agent::turn::a_delegate_whose_model_searches_the_web_sends_nothing_and_says_why`
`verified-by: bravebot_agent::turn::an_addressed_definition_whose_model_searches_the_web_sends_nothing_and_says_why`
`verified-by: bravebot_agent::turn::a_summary_model_that_searches_the_web_sends_no_check`
`verified-by: bravebot_agent::turn::an_advisor_model_that_searches_the_web_is_not_asked`
`verified-by: bravebot_agent::compact::a_summary_model_that_searches_the_web_is_refused_over_chat_completions_only`
`verified-by: bravebot_cli::plain::a_start_on_a_model_that_searches_the_web_is_ended_without_a_file`
`verified-by: bravebot_config::lib::a_model_that_searches_the_web_is_refused_over_chat_completions_only`
`verified-by: bravebot_config::lib::a_model_overridden_to_chat_completions_is_refused_for_searching_though_its_entry_speaks_responses`
`verified-by: bravebot_agent::compact::a_summary_model_the_machine_refuses_is_not_the_one_a_side_request_runs_on`
`verified-by: bravebot_agent::turn::a_summary_model_the_machine_excludes_refuses_the_compaction_and_leaves_the_conversation_whole`
`verified-by: bravebot_agent::turn::a_summary_model_the_machine_excludes_sends_no_check`
`verified-by: bravebot_agent::turn::an_advisor_model_the_machine_refuses_is_not_asked`
`verified-by: bravebot_agent::turn::a_plan_model_the_machine_refuses_falls_back_to_the_sessions_and_says_so`
`verified-by: bravebot_cli::main::a_processor_model_the_managed_settings_refuse_is_refused_before_the_run`

<a id="BACKEND-49"></a>
### BACKEND-49: a `google-vertex` entry is reached at a host built from its project and location

A `provider` entry keyed `google-vertex` that states `options.project` reaches Google Vertex AI
through its OpenAI-compatible endpoint, and may state `options.location`, which is `global` where it
does not. An entry that states no project is reached in express mode ([BACKEND-58](#BACKEND-58)). The endpoint is built from the two: `https://aiplatform.googleapis.com/v1/projects/<project>/locations/global/endpoints/openapi`
for `global`, and `https://<location>-aiplatform.googleapis.com/v1/projects/<project>/locations/<location>/endpoints/openapi`
for any other. An `options.baseURL` the entry states is where its requests go regardless, as
[BACKEND-17](#BACKEND-17) says of every known name.

An entry whose project or location holds a character outside the ones Google allows in it
configures no service, and is not read as express mode for having a project: a project is letters, digits, `_`, `.`, `:` and `-`
and starts with a letter or a digit, and a location is lowercase letters, digits and `-`.
`bravebot auth login gateway google-vertex` holds the project and location it is given to the same
rules before it stores a key, and records an entry that states both, with `global` for a location
none was given ([CLI-18](cli.md#CLI-18)). `bravebot auth login google` records an entry that states
the project and `global` and names no key ([BACKEND-74](#BACKEND-74)).

The entry is not asked for a roster, since the endpoint has no model listing a key can call. In
place of [BACKEND-19](#BACKEND-19)'s request, an entry that lists no models is offered a list
compiled in: `google/gemini-3.1-flash-lite`, `google/gemini-2.5-pro`, `google/gemini-2.5-flash` and
`google/gemini-2.5-flash-lite`. An id goes on it only once the `global` endpoint has answered it
with a tool call and then answered the call's result, and no preview model goes on it. An entry that
lists models is offered those and no others: its list replaces the compiled one rather than adding
to it. The compiled list is offered whether or not a key is found, as a block's own models are, since
offering it sends nothing, and a turn sent without a key is refused as any gateway's is. The compiled
list is names to choose from and not a roster a bare name is routed by. A pick off it is recorded
qualified, `bravebot doctor` names each of its ids qualified, and a model on no list is named
qualified, as `google-vertex/google/gemini-3-flash-preview`, which [BACKEND-18](#BACKEND-18) routes
to it.

**Why.** This endpoint requires a project, and a request without one is refused, so a guessed project
is a request that fails somewhere far from the mistake, which is the argument [BACKEND-29](#BACKEND-29)
makes about a region. An entry naming no project does not guess one: it is the entry that
[BACKEND-58](#BACKEND-58) reaches by another route. The host carries the location, so it is built rather than stated, and that
is also why it is checked: a project or location is written into a URL, and one holding `/`, `@`, `?`
or `#` would send the key to another host or another route than the one the person named. Refusing
the entry is the only answer that cannot send it anywhere. The host is compiled in, with a stated
endpoint as the one way to change it, so it is a destination somebody reviewed and no host is
derived from anything a model or a fetched page said ([routing.md](routing.md)).

Not asked for a roster because the request would spend a round trip and carry the key to be told
404. The compiled list stands in for the answer because the environment route
([BACKEND-50](#BACKEND-50)) has no block to name models in, and a block written for a picker would
otherwise name every model and be kept current by hand. It is content, on the footing BACKEND-19
gives a fetched roster. A preview is left out because Google withdraws one without notice, and its
row would fail when picked until a release took it out. The list stays out of the entry's own models
so that a bare name routes as it did, and a block's list replaces it so that what a file pins is
exactly what is offered, as for any other gateway.

`verified-by: bravebot_config::provider::a_google_vertex_entry_is_reached_at_the_host_its_project_and_location_build`
`verified-by: bravebot_config::provider::a_google_vertex_entry_in_a_region_is_reached_at_that_regions_host`
`verified-by: bravebot_config::provider::a_google_vertex_entry_without_a_project_is_reached_in_express_mode`
`verified-by: bravebot_config::provider::a_project_or_location_that_would_move_the_request_configures_nothing`
`verified-by: bravebot_config::provider::the_compiled_vertex_list_is_the_four_answered_ids_and_no_preview`
`verified-by: bravebot_config::provider::a_project_and_location_holding_only_allowed_characters_are_accepted`
`verified-by: bravebot_config::provider::a_stated_endpoint_beats_the_google_vertex_host`
`verified-by: bravebot_config::provider::a_project_or_location_the_endpoint_refuses_names_no_service_and_no_entry`
`verified-by: bravebot_config::provider::the_entry_a_sign_in_records_reaches_the_host_it_names`
`verified-by: bravebot_cli::auth::google_vertex_with_a_project_is_recorded_with_its_project_and_location`
`verified-by: bravebot_cli::auth::a_project_or_location_vertex_ai_cannot_be_reached_with_is_refused_before_the_key`
`verified-by: bravebot_aichat::client::a_google_vertex_entry_offers_the_compiled_models_without_asking`
`verified-by: bravebot_tui::app::tests::backends_models::the_picker_offers_the_compiled_models_for_a_google_vertex_service_naming_none`
`verified-by: bravebot_tui::app::tests::backends_models::a_google_vertex_block_naming_models_is_offered_those_alone`
`verified-by: bravebot_ui_bridge::models::the_window_offers_the_compiled_models_for_a_google_vertex_service_naming_none`
`verified-by: bravebot_ui_bridge::models::the_window_offers_a_google_vertex_block_its_own_models_alone`
`verified-by: bravebot_cli::doctor::doctor_names_the_compiled_models_a_google_vertex_service_is_offered`
`verified-by: bravebot_config::lib::a_name_qualified_by_the_google_vertex_id_names_that_service_and_the_rest_is_sent`
`verified-by: bravebot_config::lib::the_settings_and_key_a_vertex_sign_in_writes_resolve_the_model_with_no_configuration`
`verified-by: bravebot_cli::auth::a_project_an_endpoint_cannot_be_built_from_is_refused_before_the_cli_starts`
`verified-by: bravebot_agent::key_entry::a_google_cloud_offer_needs_a_project_the_endpoint_can_be_built_from`

<a id="BACKEND-50"></a>
### BACKEND-50: the environment names a Google Vertex service when no block does

`GOOGLE_API_KEY` configures the `google-vertex` service, whether it is exported or set in the `env`
block of the person's own settings file ([BACKEND-33](#BACKEND-33) withholds the three names from a checkout's), and has to hold a value: a missing or blank key configures nothing, unless
`GOOGLE_CLOUD_PROJECT` is set, which configures the service of [BACKEND-49](#BACKEND-49) with no key
([BACKEND-65](#BACKEND-65)). With
`GOOGLE_CLOUD_PROJECT` beside the key, and `VERTEX_LOCATION` where the location is not `global`, the
service is the one of [BACKEND-49](#BACKEND-49), and a project or location that BACKEND-49 refuses
configures nothing. With no project, or a blank one, it is the express service of
[BACKEND-58](#BACKEND-58), and `VERTEX_LOCATION` is not read. The service it configures lists no
models, so it is offered the list BACKEND-49 compiles in.

The key is read from `GOOGLE_API_KEY` when a request needs it, as [BACKEND-16](#BACKEND-16) says of
any variable a gateway names, so a key exported after the session opened is the one sent. A key set
only in the person's `env` block is held by the configuration, and an exported one outranks it, as
[BACKEND-35](#BACKEND-35) ranks every name.

A `provider.google-vertex` entry that configures a service replaces this route, and so does a managed gateway list
([BACKEND-38](#BACKEND-38)), which is the only list there is: an organisation that pinned its
gateways is not given another by a variable. The block names its own project and location and reads
neither variable for them. Configuring the service changes no model that is in force: nothing is
sent to Google until a model named `google-vertex/...` is selected ([BACKEND-13](#BACKEND-13)).

A key stored with `bravebot auth login gateway google-vertex` while the environment names the service
and no block does is read after an exported `GOOGLE_API_KEY` and before one set in the `env` block of the
settings, so it is sent only while `GOOGLE_API_KEY` is not exported. Where an exported `GOOGLE_API_KEY`
is the only thing that names the service, the service ends with the export and the stored key is never
sent. The sign-in records no block, since a block replaces this route. The sign-in says so and names
both variables ([CLI-18](cli.md#CLI-18)). `bravebot auth login google` records no block in that case
either. The command says the configuration takes the CLI's token and names its own project where
`GOOGLE_CLOUD_PROJECT` names the project and no key resolves, and says the service is left as it is where
a key resolves ([BACKEND-74](#BACKEND-74)), and it asks for no project.

**Why.** `GOOGLE_API_KEY` is a name other Google clients read, and a key exported for one of them
may be scoped to a service other than this one. What limits that is where the key goes and when: only
to the compiled-in Google host and only once the person has chosen a model that names this service.
A project is not required, because express mode needs none, so the key alone names the service; a
key scoped to another service is refused there as a failed request and not a leak, the host being
Google's own. The alternative, a name of this program's own, keeps the key away from every ambient
reader and gives up the convenience of the name the other tool reads, which is why the ambient one is
not required here: the block names any variable the person prefers. A key that names the service
also makes the name a gateway token, taken off the environment of every program this agent starts
([RUN-12](tools/run.md#RUN-12)), so a `gemini` started from `run` does not inherit it.

An entry replaces the route rather than merging with it, so that what a file says is not quietly
completed by a variable the file does not mention. An entry that configures nothing, for want of a
project, is dropped as any such entry is, and leaves the route open. A managed list is exempt for the reason
[BACKEND-38](#BACKEND-38) gives: a destination list a variable could add to is one that pins nothing.

`verified-by: bravebot_config::lib::the_environment_names_a_google_vertex_service_when_no_block_does`
`verified-by: bravebot_config::lib::a_google_vertex_service_from_the_environment_is_offered_the_compiled_models`
`verified-by: bravebot_config::lib::the_environment_route_needs_a_key_and_a_project_the_host_can_be_built_from`
`verified-by: bravebot_config::lib::a_key_alone_names_the_express_service_and_a_blank_project_is_no_project`
`verified-by: bravebot_config::lib::a_key_set_only_in_the_env_block_reaches_the_google_vertex_service`
`verified-by: bravebot_config::lib::an_exported_key_outranks_the_one_in_the_env_block`
`verified-by: bravebot_config::lib::a_google_vertex_block_replaces_the_environment_route`
`verified-by: bravebot_config::lib::a_managed_gateway_list_takes_no_google_vertex_from_the_environment`
`verified-by: bravebot_config::lib::a_google_vertex_service_from_the_environment_leaves_the_model_in_force_alone`
`verified-by: bravebot_cli::auth::google_vertex_the_environment_configures_is_stored_a_key_and_given_no_block`
`verified-by: bravebot_config::lib::a_google_vertex_service_holds_a_credential_the_record_names_by_host`
`verified-by: bravebot_cli::auth::a_google_vertex_block_already_there_is_left_as_it_is`
`verified-by: bravebot_cli::auth::a_google_vertex_configuration_already_there_is_signed_in_with_no_project_asked`

<a id="BACKEND-51"></a>
### BACKEND-51: a Vertex key is sent in `x-goog-api-key` and nowhere else

Every request to a `google-vertex` service carries its key in the `x-goog-api-key` header and no
`authorization` header. The key is in no trace, no error text a refused request produces, and no
session record.

**Why.** The service refuses the key as a bearer token (401, "Expected OAuth 2 access token"), so
the header every other gateway takes is the one that cannot work here. Sending the key in both would
put a credential in a header the service does not read for it, which is a copy for anything on the
path to log. The absence from errors and records is [CRED-23](credential-protection.md#CRED-23)'s
concern applied to a new header: the value travels in a `Secret`, and a service that echoes a
request back in its error body is quoted without the header.

`verified-by: bravebot_aichat::lib::a_google_vertex_request_carries_its_key_in_x_goog_api_key_and_no_authorization_header`
`verified-by: bravebot_aichat::lib::another_gateway_still_sends_its_token_as_a_bearer`
`verified-by: bravebot_aichat::client::a_refused_google_vertex_request_does_not_repeat_the_key`
`verified-by: bravebot_aichat::client::a_vertex_key_is_in_no_error_and_no_recorded_event_on_either_path_for_any_refusal`
`verified-by: bravebot_aichat::client::a_vertex_key_the_service_echoes_in_its_refusal_is_in_no_error_event_or_log_line`
`verified-by: bravebot_net::egress::a_key_the_service_repeats_in_a_refusals_body_is_in_no_failure_text_event_or_log_line`
`verified-by: bravebot_aichat::client::a_vertex_key_is_in_no_event_reply_or_log_line_of_an_answered_request`
`verified-by: bravebot_aichat::client::a_refused_google_vertex_request_does_not_repeat_the_key`
`verified-by: bravebot_config::provider::a_google_vertex_key_is_sent_in_its_own_header`
`verified-by: bravebot_cli::running::a_vertex_key_is_in_no_session_record_after_a_turn`

<a id="BACKEND-52"></a>
### BACKEND-52: what a service attached to a tool call is sent back with it, to that service only

A tool call the service answered with an `extra_content` member is kept with that member, from the
streamed reply through the stored conversation, and sent back unchanged with the call on the next
request. A call with none carries none, and a session record written before the member existed reads
back unchanged. The member is sent only to a `google-vertex` service: any other service's request
is built without it. The Responses protocol's item for a call has no such member, so the ChatGPT account, and
any other service spoken to in that protocol, is sent the call alone ([BACKEND-61](#BACKEND-61)).

**Why.** Vertex attaches a thought signature to each call and refuses the next request, with 400,
on models that require it unless the call comes back with it. A call rebuilt from only its name and
arguments loses it. The member is opaque: nothing here reads inside it, so a change in what Google
puts there costs nothing. Sent to Google only because another service either ignores it or, on a
strict one, refuses the request, and a conversation can change service between two turns.

`verified-by: bravebot_aichat::protocol::a_tool_calls_extra_content_is_kept_from_the_stream_and_sent_back`
`verified-by: bravebot_aichat::protocol::a_tool_call_without_extra_content_is_built_as_before`
`verified-by: bravebot_aichat::protocol::a_record_written_before_extra_content_reads_back_unchanged`
`verified-by: bravebot_aichat::protocol::a_stored_call_carrying_extra_content_reads_back_with_it`
`verified-by: bravebot_aichat::protocol::extra_content_is_taken_from_every_call_in_a_body_and_the_call_stays`
`verified-by: bravebot_aichat::lib::extra_content_reaches_only_a_google_vertex_service`
`verified-by: bravebot_aichat::lib::extra_content_is_not_sent_to_braves_own_endpoint`
`verified-by: bravebot_aichat::client::a_member_another_service_attached_to_a_call_is_not_sent_in_the_responses_protocol`

<a id="BACKEND-53"></a>
### BACKEND-53: a turn whose model keeps failing moves to the fallback model a person named

The `fallbackModel` setting holds one model name. It is read from the person's own settings file and
from the file `--settings` names, and from no project or local layer ([BACKEND-24](#BACKEND-24)):
a layer that names it is dropped and `doctor` names the file. A tier word in it resolves as it does
for `model`. A model the managed layer refuses ([BACKEND-48](#BACKEND-48)) is not a fallback.

A request in the turn's own rounds that fails with the category `rate-limited` or `unavailable`
([BACKEND-37](#BACKEND-37)) is sent once more with the fallback model, and the rest of that turn
runs on it. The client has already made its attempts at the first model, so the fallback is the
request after them: after three requests for most failures, and after six for a 429 that carries no
wait, or after the count the entry's block states ([BACKEND-54](#BACKEND-54),
[BACKEND-55](#BACKEND-55)). The decision reads the category, which is derived from the status the
service answered with, and nothing the reply said. Every other category ends the turn as before.

The fallback is used only where the same service answers for both models: the same AWS account, the
same gateway, or the aichat endpoint. A fallback another service would answer is not used and the
failure ends the turn, because naming a model is the person's agreement to send the conversation
to the service that serves it ([BACKEND-3](#BACKEND-3)), and nothing here agreed to the first
model's service handing it on. A refusal of the ChatGPT account that names it
([CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8)) is a refusal among the categories and so never moves the turn: the
account answers for every model it serves. A turn moves to the fallback at most once; a failure on the fallback
model ends the turn. A delegate, and a turn running on the model a definition named
([DELEGATE-22](delegation.md#DELEGATE-22)), do not fall back: that model is a boundary its file
drew.

The person is told which model failed and which one the turn moved to, and the trail records both
names with the category. The request that moved is attributed to the fallback's service and model,
and the rounds before it stay with the first ([SESSION-42](sessions.md#SESSION-42)). Where the failure was one of the ChatGPT account's own, a renewal that was
rate-limited or met an unavailable service, the line says it in that failure's sentence
([CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8)) beside the model names, and the front end is handed the
failure as a closed value so that the window can word it itself. The category of such a failure is
the one its closed value maps to, and the agent reads no status for it. The model that answered is
not then reported as a substitution for the session's own: it is the model the person named for this
case.

**Why.** A person running a long turn against a busy model has to notice the failure and switch by
hand. The name is configuration, so naming it is the endorsement for the request field it lands in,
as the `model` key is, and the switch is decided by a category the driver derived itself.

`verified-by: bravebot_agent::turn::a_turn_whose_model_keeps_failing_moves_to_the_fallback_model`
`verified-by: bravebot_agent::turn::a_model_the_service_keeps_failing_is_followed_by_a_request_naming_the_fallback`
`verified-by: bravebot_agent::turn::a_fallback_that_is_the_model_that_failed_is_not_asked_again`
`verified-by: bravebot_agent::turn::a_failure_that_is_not_an_overload_does_not_move_the_turn_to_the_fallback`
`verified-by: bravebot_agent::turn::a_fallback_another_service_would_answer_is_not_used`
`verified-by: bravebot_agent::turn::round_steps::a_move_to_the_fallback_after_the_accounts_failure_says_the_accounts_sentence`
`verified-by: bravebot_ui_bridge::notice_tests::a_move_to_the_fallback_after_the_account_failed_reaches_the_window_as_its_own_sentence`
`verified-by: bravebot_ui_bridge::history::a_move_to_the_fallback_model_reaches_the_window_as_a_narration`
`verified-by: bravebot_agent::turn::a_turn_moves_to_the_fallback_once`
`verified-by: bravebot_agent::turn::a_delegate_does_not_fall_back`
`verified-by: bravebot_config::settings::a_project_layer_cannot_name_the_fallback_model`
`verified-by: bravebot_config::lib::a_fallback_the_managed_layer_refuses_is_not_used`
`verified-by: bravebot_agent::backend::two_models_share_a_service_only_where_one_account_answers_for_both`
`verified-by: bravebot_agent::backend::a_refusal_that_names_the_account_never_falls_back_to_another_model_of_it`
`verified-by: bravebot_agent::backend::a_402_and_a_reported_billing_failure_are_the_billing_category`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_fallback_model_is_not_obeyed`

<a id="BACKEND-54"></a>
### BACKEND-54: a rate limit is waited out for as long as the service asked, up to a ceiling

A reply that is refused with a status that means not now ([NET-6](network-egress.md#NET-6)) is
sent again for as long as the count and window of [BACKEND-55](#BACKEND-55) allow. Where the answer
was a 429 and carried a `Retry-After`
header the wait before the next request is the one it asked for instead of the doubling from one
second; any other status keeps the doubling whatever the header said. The
header is read by the egress layer, as whole seconds or an HTTP date in the IMF-fixdate form, and
is carried on the failure as a duration of at most one hour.

A 429 that carries no wait is one with no `Retry-After`, one whose value is neither of those forms,
and one that asked for zero seconds. A throttle that AWS Bedrock reports inside a reply stream (the
exception kind `throttlingException`) carries no wait at all and is treated the same way. It is
sent again at most five times where the entry's block states no count, and the waits before them are
8, 16, 32, 64 and 120 seconds: eight times the
doubling from one second, at most the two minutes below. Five waits are 240 seconds in all, and
with the six requests about four minutes. A limit is a count of requests in a window, so sending
again within a second or two asks inside the window that refused the request. Every other failure,
including every other status that means not now, every other exception kind Bedrock reports inside
a stream and a 429 that named its wait, keeps two retries and the doubling from one second. Which
schedule applies is decided from the status or the reported kind and the parsed figure alone.

Only `Retry-After` is read. Anthropic documents `retry-after` as the seconds to wait and
`anthropic-ratelimit-*-reset` as the RFC 3339 time at which a limit is fully replenished. OpenAI
documents `Retry-After` as the minimum seconds to wait and `x-ratelimit-reset-requests` and
`x-ratelimit-reset-tokens` as the time until a limit returns to its initial state (for example `1s`
or `6m0s`). A reset header names when the whole window is replenished, which can be much later
than when one request would be accepted, so waiting for it would hold a turn longer than the
service asked, and both services name `Retry-After` as the header to follow. xAI's rate limit page
names no wait header and recommends exponential backoff. No other header is read, and no figure from
the body of a reply is read either. The configured request cap in [BACKEND-55](#BACKEND-55) adds
an admission check after any retry pause. It does not change which failures are retried, the
reactive schedule, or the cutoff for a wait the service asked for.

The wait is never shorter than that doubling, so `Retry-After: 0` sends the next request after the
pause it would have had. A wait of more than two minutes is not taken: the request is not sent
again and the failure ends the call at once. For the category `rate-limited` the failure line then
says the service asked for a wait of about that many minutes, rounded up. The figure is a number this program parsed
and bounded and the sentence around it is the fixed one of [BACKEND-37](#BACKEND-37), so no text the
service wrote is repeated. That line ends with `fallbackModel` and trying again later and does not
name `maxRetries`, since no count changes a call that is never sent again
([BACKEND-37](#BACKEND-37)). The wait only sets a timer and a line a person reads: it is never given
to the planner, and nothing branches on the header's text. The wait is announced as the retry it
is, and a stop ends it as it ends any pause between attempts.

**Why.** A limit that lifts in a minute is outlasted by the four minutes of waits where the
service sent no wait, and a limit that lifts in an hour gives the person nothing to act on. The
status decides whether to wait, the parsed number only how long.

`verified-by: bravebot_aichat::client::a_rate_limit_is_waited_out_for_as_long_as_the_service_asked`
`verified-by: bravebot_aichat::call::a_rate_limit_is_waited_out_and_announced_before_the_wait`
`verified-by: bravebot_aichat::client::a_rate_limit_is_waited_out_before_a_whole_reply_is_asked_for_again`
`verified-by: bravebot_aichat::client::a_wait_past_the_ceiling_fails_at_once_and_carries_the_figure`
`verified-by: bravebot_aichat::lib::a_transient_failure_is_retried_unless_a_429_asked_for_more_than_the_ceiling`
`verified-by: bravebot_aichat::lib::only_a_429_that_carries_no_wait_is_on_the_rate_limit_schedule`
`verified-by: bravebot_aichat::lib::the_rate_limit_schedule_doubles_from_eight_seconds_and_stops_at_the_ceiling`
`verified-by: bravebot_aichat::lib::the_pause_follows_the_failure_that_ended_the_attempt`
`verified-by: bravebot_aichat::client::a_rate_limit_with_no_wait_is_asked_again_up_to_six_requests`
`verified-by: bravebot_aichat::client::a_rate_limit_with_no_wait_pauses_on_the_longer_schedule`
`verified-by: bravebot_aichat::client::a_429_that_named_its_wait_keeps_the_three_requests`
`verified-by: bravebot_aichat::client::a_stop_ends_the_wait_after_a_rate_limit_with_no_wait`
`verified-by: bravebot_bedrock::lib::a_throttle_with_no_wait_is_asked_again_up_to_six_requests`
`verified-by: bravebot_bedrock::lib::framed_service_exceptions_keep_their_kind_and_request_count`
`verified-by: bravebot_bedrock::lib::a_throttle_reported_in_the_stream_is_paused_for_on_the_rate_limit_schedule`
`verified-by: bravebot_aichat::client::a_retry_after_that_does_not_parse_falls_back_to_the_backoff`
`verified-by: bravebot_aichat::client::a_retry_after_of_zero_still_takes_the_backoff`
`verified-by: bravebot_aichat::client::a_retry_after_on_another_status_is_not_waited_for_or_refused`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_out_the_pause_a_service_asked_for`
`verified-by: bravebot_bedrock::lib::a_throttled_request_is_waited_out_for_as_long_as_the_service_asked`
`verified-by: bravebot_bedrock::lib::a_throttle_asking_for_longer_than_the_ceiling_fails_at_once_with_the_figure`
`verified-by: bravebot_aichat::client::a_google_429_is_waited_out_for_as_long_as_asked_unless_the_wait_is_past_the_ceiling`
`verified-by: bravebot_aichat::client::a_responses_429_is_waited_out_for_as_long_as_asked_unless_the_wait_is_past_the_ceiling`
`verified-by: bravebot_agent::backend::a_rate_limit_keeps_the_wait_the_service_asked_for`
`verified-by: bravebot_session::sessions::a_rate_limit_says_how_long_the_service_asked_for`
`verified-by: bravebot_session::sessions::a_rate_limit_past_the_longest_wait_is_not_told_to_raise_max_retries`

<a id="BACKEND-55"></a>
### BACKEND-55: a provider entry states how often a request is sent again, for how long, and how long a reply may go quiet

An entry under `provider`, for a gateway and for an AWS account alike, may state three figures in its
`options`. `maxRetries` is how many times a request to it is sent again after a failure worth
another attempt ([NET-6](network-egress.md#NET-6)). `retryWindowMs` is how long after its first
failure a request whose connection failed is still sent again. `idleTimeoutMs` is the longest gap,
in milliseconds, between two pieces of a reply that is still arriving
([NET-5](network-egress.md#NET-5)).

**The count and the window.** A failure of the connection, or a status that means not now, is one
that nothing was taken from: no part of a reply arrived, so sending the request again costs nothing
and fails the same way until the connection is back. Such a failure is sent again while the count
allows and, past the count, for as long as the window holds. The window runs from the first such
failure of the call, and a request is sent again only when the pause before it ends inside the
window, so no attempt starts after the window ends. Every other failure worth another attempt, a
reply that stopped early and a failure the service reported part way through one, is held to the
count, because each repeat of it is billed.

Where `retryWindowMs` is not stated and `maxRetries` is, only the count decides, so a person who
chose how often a request is sent is not overridden, and a count of zero sends every request once.
Where `retryWindowMs` is stated it applies to a failed connection whatever `maxRetries` says. Where
neither is stated a request is sent again at most twice, or at most five times after a 429 that
carries no wait ([BACKEND-54](#BACKEND-54)), and a failed connection for five minutes from its
first failure, so a 429 that carries no wait is sent again past those five times while the window
holds the pause of the schedule that follows. A stated count replaces either default, so it caps
the longer schedule of a 429 as it caps any other failure: a count of two sends a rate limit three
times in all, and a count of zero sends every request once. `idleTimeoutMs`, where not stated,
leaves the gap at two minutes.

A count above seven is seven, a window above an hour is an hour, and a gap above ten minutes is ten
minutes. A value that is not a whole number, a negative one, and a window or gap of zero state
nothing, and the entry is otherwise read as written.

The figures set a count and two timers and decide nothing else. A request is sent again for the
same failures as without them, taken from the status or the kind of failure and never from anything
a reply said. The pause before each is the doubling from one second, held at one minute once it
reaches it, or the schedule of [BACKEND-54](#BACKEND-54) after a 429 that carries no wait. A wait a
service asked for is taken in place of the pause and bound as
[BACKEND-54](#BACKEND-54) says, and the count of requests a failure reports is the one
[BACKEND-37](#BACKEND-37) states, so a stated count shows in it. A stated gap replaces the default
in either direction, and does not move the bound on the reply as a whole.

The block is read from the person's own settings, from the file `--settings` names and from the
machine-level file, and from no project or local layer ([BACKEND-24](#BACKEND-24)): a layer that
names a `provider` block with these keys is dropped whole and `doctor` names the file. The model
Brave's endpoint serves has no entry to state them in and is held to the defaults. An account the
tier variables alone configure states the count and the gap with `BRAVEBOT_BEDROCK_MAX_RETRIES` and
`BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` ([BACKEND-33](#BACKEND-33)), which are held to the same bounds
and states: a count above seven is seven, a count of zero is a statement, a gap above ten minutes
is ten minutes, and a gap of zero or a value that is not a whole number states nothing. They are
read from the person's own layers and the environment alone, so a checkout's `env` block cannot
set them. There is no variable for the window, so that account keeps the default window. A streamed reply from a gateway on this machine is waited on
through any silence while a person can stop it ([NET-10](network-egress.md#NET-10)), so a stated
gap does not reach it, and a stated count and window do.

**Why.** The defaults suit a service answering over a link that works. A machine coming back from
sleep, a VPN reconnecting and a service recovering from a short outage each leave the connection
down for longer than two retries span, and a turn that has run for most of an hour should survive
one. A person whose gateway thinks silently for longer than two minutes has no way to raise the
gap, and a person billed for each request has no way to lower the count. The window is a length of
time and not a larger count because how long an attempt takes depends on how it failed: a refused
connection fails at once and a dead one after the connection timeout, so a count says nothing about
how long a person waits. A checkout does not get a say in any of them: a gap it stretched holds a
turn on a connection that has died, and a count or window it raised multiplies requests billed to
the person's account and holds their time, on the strength of a file they did not open.

Seven retries pause for 123 seconds in all by the doubling held at a minute, and none for longer
than that, which stays inside the two minutes [BACKEND-54](#BACKEND-54) holds a service's own
request to. A window is at most an hour, so a failed connection is reported within that time of the
first failure, plus the time the last attempt takes. A gap longer than ten minutes would be longer
than the bound on a reply of unstated length, so it could never be the bound that ended one. The
figures are read as numbers and set a count and timers, so a service has no say in any of them.

**How often a request may be sent.** `requestsPerMinute` may be set in a `provider` entry's
`options` or in a model's own `options`, in the same settings layers as the three figures above.
A positive whole number sets a cap, `0` means unlimited, and a negative or non-integer value
is treated as absent. A model's own figure replaces the entry's for that model and can be higher.
A model without its own figure inherits the entry's. For a gateway quota ID with several configured
aliases, use the lowest positive effective cap after inheritance. An unlimited alias does not remove
another alias's cap. If no configured model matches the quota ID, use the entry's figure. Without a
positive effective cap, the request proceeds without a reservation.
An AWS `provider` entry also supports the option: Bedrock looks up the model figure under the ID it
sends and falls back to the account's figure only if the model has none. The Bedrock tier variables
do not set this cap. `requestsPerMinute` does not reach a request body ([BACKEND-15](#BACKEND-15)).

The limiter keys each reservation by the resolved provider and the canonical model quota ID. For
`generateContent`, the quota ID uses the explicit `publisher/model` spelling of the request path:
`m` and `google/m` share `google/m`, and `other/m` stays distinct. The route's sent spelling and
configured key do not change. Other gateway protocols and Bedrock use the sent model ID as the
quota ID. The limiter uses only trusted settings, the resolved route, and its own clock and
reservation history. It reads no service headers or reply text and takes no limiter setting or key
from model output. The cap controls only admission to the reply request path. Every logical attempt
for a streamed or whole reply, including retries, capability concessions and repairs that resend a
request, first reserves one slot atomically.
Turns and delegates in one process share that budget; each reservation expires 60 seconds after it
was made. Model listings, image and embedding requests, credential requests and individual transport
redirects are outside this count.

When the budget is full, the request waits for capacity and checks again before sending. Stopping
while it waits ends the call without counting an additional request. A retry allowed only by the
connection retry window still has to obtain capacity before that window ends; otherwise the preceding
failure is returned. Failure reporting uses the fixed categories and measured request counts of
[BACKEND-37](#BACKEND-37), with no header text or response text from the limiter. Separate processes
do not share reservations, and the service can enforce a lower quota, so a 429 can still occur and
[BACKEND-54](#BACKEND-54) still applies.

`verified-by: bravebot_config::provider::a_block_states_how_often_a_request_is_sent_again_and_how_long_a_quiet_reply_is_waited_on`
`verified-by: bravebot_config::provider::zero_retries_is_a_statement_and_zero_milliseconds_is_not`
`verified-by: bravebot_config::provider::a_figure_above_the_cap_is_the_cap`
`verified-by: bravebot_config::provider::a_figure_that_is_not_a_whole_number_states_nothing`
`verified-by: bravebot_config::provider::a_block_states_how_long_a_failed_connection_is_retried_and_an_hour_is_the_most`
`verified-by: bravebot_config::provider::a_window_replaces_the_count_only_where_nothing_or_a_window_was_stated`
`verified-by: bravebot_config::provider::an_aws_entry_states_the_same_three_figures`
`verified-by: bravebot_config::provider::the_tier_variables_state_the_count_and_the_gap_as_an_entry_does`
`verified-by: bravebot_config::bedrock::a_tier_account_reads_its_retry_count_and_idle_gap_from_its_variables`
`verified-by: bravebot_config::settings::a_project_layer_cannot_change_the_tier_accounts_retry_count_or_idle_gap`
`verified-by: bravebot_config::settings::a_project_layer_cannot_change_a_gateways_retry_count_or_idle_gap`
`verified-by: bravebot_config::lib::a_managed_gateway_states_its_own_retry_count_and_idle_gap`
`verified-by: bravebot_aichat::client::a_gateway_stating_no_retries_is_asked_once`
`verified-by: bravebot_aichat::client::a_gateway_stating_a_retry_count_is_asked_again_that_many_times`
`verified-by: bravebot_aichat::lib::a_stated_count_replaces_the_default_for_a_rate_limit_as_for_any_failure`
`verified-by: bravebot_aichat::client::a_stated_retry_count_bounds_a_rate_limit_with_no_wait`
`verified-by: bravebot_aichat::client::a_gateway_stating_nothing_is_asked_again_while_the_default_window_holds`
`verified-by: bravebot_aichat::client::a_gateway_stating_a_window_is_asked_again_past_its_count_and_not_past_the_window`
`verified-by: bravebot_aichat::call::a_failed_connection_is_sent_again_past_the_count_while_the_window_holds`
`verified-by: bravebot_aichat::call::a_window_does_not_extend_the_count_for_a_failure_that_is_not_the_connection`
`verified-by: bravebot_aichat::call::with_no_window_the_count_alone_decides`
`verified-by: bravebot_aichat::call::a_pause_that_does_not_fit_the_window_is_not_waited_on`
`verified-by: bravebot_aichat::lib::the_pause_doubles_to_a_cap_and_stays_there`
`verified-by: bravebot_aichat::client::a_larger_retry_count_does_not_make_a_refusal_worth_asking_again`
`verified-by: bravebot_aichat::client::a_gateway_stating_an_idle_gap_waits_that_long_for_a_reply_gone_quiet`
`verified-by: bravebot_aichat::client::a_gateway_stating_a_shorter_idle_gap_gives_up_on_a_quiet_reply_sooner`
`verified-by: bravebot_aichat::client::a_gateway_on_this_machine_is_waited_on_through_silence_whatever_gap_was_stated`
`verified-by: bravebot_bedrock::lib::an_account_stating_no_retries_is_asked_once`
`verified-by: bravebot_bedrock::lib::an_account_stating_a_retry_count_is_asked_again_that_many_times`
`verified-by: bravebot_bedrock::lib::an_account_stating_nothing_is_asked_again_while_the_default_window_holds`
`verified-by: bravebot_bedrock::lib::an_account_stating_a_window_is_asked_again_past_its_count_and_not_past_the_window`
`verified-by: bravebot_bedrock::lib::an_account_stating_a_retry_count_reaches_a_service_that_recovers_inside_it`
`verified-by: bravebot_bedrock::lib::a_larger_retry_count_does_not_make_a_refusal_worth_asking_again`
`verified-by: bravebot_bedrock::lib::an_account_stating_an_idle_gap_waits_that_long_for_a_reply_gone_quiet`
`verified-by: bravebot_bedrock::lib::an_account_stating_a_shorter_idle_gap_gives_up_on_a_quiet_reply_sooner`
`verified-by: bravebot_config::provider::a_block_states_how_often_a_request_may_be_sent`
`verified-by: bravebot_config::provider::a_model_stating_zero_is_not_held_to_its_entrys_figure`
`verified-by: bravebot_config::provider::a_gateway_stating_no_figure_holds_no_request_back`
`verified-by: bravebot_config::provider::a_figure_for_a_request_rate_that_is_not_a_whole_number_states_nothing`
`verified-by: bravebot_config::provider::the_request_body_carries_no_figure_for_how_often_a_request_may_be_sent`
`verified-by: bravebot_config::settings::a_project_layer_cannot_change_a_gateways_request_rate`
`verified-by: bravebot_config::settings::a_project_layer_cannot_change_an_aws_accounts_request_rate`
`verified-by: bravebot_config::lib::a_route_carries_the_figure_for_the_id_it_sends`
`verified-by: bravebot_config::lib::google_default_publisher_spellings_share_a_quota_without_changing_the_route`
`verified-by: bravebot_config::lib::an_id_reached_by_no_entry_is_answered_by_the_entrys_figure`
`verified-by: bravebot_config::lib::an_aws_block_carries_the_figure_to_the_account_it_names`
`verified-by: bravebot_agent::backend::request_rate_gateway_uses_the_resolved_provider_and_wire_model`
`verified-by: bravebot_agent::backend::request_rate_bedrock_uses_the_selected_accounts_identity`
`verified-by: bravebot_aichat::request_rate::capacity_is_shared_by_the_provider_and_wire_model_pair`
`verified-by: bravebot_aichat::request_rate::each_reservation_expires_exactly_sixty_seconds_after_admission`
`verified-by: bravebot_aichat::request_rate::concurrent_contenders_cannot_oversubscribe_the_window`
`verified-by: bravebot_aichat::call::a_retry_a_concession_and_a_repair_each_reserve_capacity`
`verified-by: bravebot_aichat::call::a_stop_during_exhausted_capacity_does_not_start_the_retry`
`verified-by: bravebot_aichat::call::a_window_only_retry_that_cannot_get_capacity_in_time_returns_its_error`
`verified-by: bravebot_agent::turn::a_parent_and_its_parallel_delegates_share_one_model_request_budget`

<a id="BACKEND-56"></a>
### BACKEND-56: a turn that begins in plan mode runs on the model a person named for planning

The `planModel` setting holds one model name. It is read from the person's own settings file and
from the file `--settings` names, and from no project or local layer ([BACKEND-24](#BACKEND-24)): a
layer that names it is dropped and `doctor` names the file. A tier word in it resolves as it does
for `model` ([BACKEND-12](#BACKEND-12)).

A turn that begins in plan mode ([MODE-3](permission-modes.md#MODE-3)) is sent to that model in
every round, in place of the session's own, including one the person picked with `/model`. A turn
that begins in any other mode is sent to the session's model, so the next acting turn is on the
model the plan turn was not. The mode read is the one the turn began in: a mode chosen while the
turn runs ([MODE-8](permission-modes.md#MODE-8)) does not change the model, so a turn moved out of
plan mode finishes on the plan model and a turn moved into it finishes on the session's. A front
end that sizes anything from the mode before the turn starts reads it once and gives the turn that
reading, so a mode pressed as the turn opens cannot give the turn one model and the front end
another.

The setting yields to a model named more specifically: a model a definition names for the turn
([DELEGATE-22](delegation.md#DELEGATE-22)), and `--model` on a one-shot run ([CLI-9](cli.md#CLI-9)).
A delegate takes the model it would have had without the setting, since its definition's model is a
boundary its file drew.

A name that cannot be used, because the managed layer refuses it ([BACKEND-48](#BACKEND-48)), no
configured service answers for it, or it needs a sign-in this machine has not made, is not sent to.
The turn runs on the session's model and the person is told which name was set aside. This differs
from `summaryModel`, which refuses the request: that key caps a cost, and this one asks for a
stronger model where one is available, so refusing the turn would remove the planning it was set
for. The context budget of an interactive turn on the plan model is measured against that model's
window ([BACKEND-7](#BACKEND-7)). The order above is settled by one function in the agent, which
the turn asks for its model and the terminal asks for the window, so the window is the one of the
model the turn is sent to.

**Why.** A person who wants a stronger model to plan and a cheaper one to act has to switch with
`/model` by hand at every change of mode. The mode is a person's own answer and the name is their
own setting, so nothing untrusted decides either, and a name in the settings is the endorsement of
the service that serves it, as the `model` key is.

`verified-by: bravebot_agent::turn::a_plan_mode_turn_is_sent_to_the_plan_model_and_an_acting_turn_to_the_sessions`
`verified-by: bravebot_agent::turn::a_plan_turn_with_no_plan_model_named_stays_on_the_sessions`
`verified-by: bravebot_agent::turn::a_plan_model_the_machine_refuses_falls_back_to_the_sessions_and_says_so`
`verified-by: bravebot_agent::turn::a_model_named_on_the_command_line_outranks_the_plan_model`
`verified-by: bravebot_agent::turn::a_delegate_in_plan_mode_keeps_the_model_it_was_given`
`verified-by: bravebot_config::settings::a_project_layer_cannot_name_the_plan_model`
`verified-by: bravebot_config::lib::the_plan_setting_resolves_a_tier_word_and_is_absent_when_unset`
`verified-by: bravebot_agent::turn::a_mode_chosen_while_the_turn_runs_does_not_change_its_model`
`verified-by: bravebot_agent::turn::a_turn_begins_in_the_mode_it_was_told_and_not_the_one_held_when_it_opens`
`verified-by: bravebot_agent::turn::the_model_answering_is_the_model_the_turn_is_sent_to`
`verified-by: bravebot_agent::turn::a_more_specific_model_outranks_the_plan_model_in_every_mode`
`verified-by: bravebot_tui::app::tests::backends_models::a_plan_turn_takes_the_plan_models_window_and_no_other_turn_does`
`verified-by: bravebot_tui::app::tests::backends_models::a_mode_pressed_after_a_turn_is_settled_leaves_it_in_the_mode_its_window_was_sized_for`
`verified-by: bravebot_tui::app::tests::backends_models::the_model_a_window_is_read_for_follows_the_order_the_agent_settles`
`verified-by: bravebot_cli::running::doctor_says_a_checkouts_plan_model_is_not_obeyed`

<a id="BACKEND-57"></a>
### BACKEND-57: an `anthropic` entry, or one naming the Anthropic SDK under any id but `amazon-bedrock` and `google-vertex`, is reached through the Messages API, with its key in `x-api-key` and nowhere else

A `provider` entry keyed `anthropic` reaches Anthropic's API at the endpoint [BACKEND-17](#BACKEND-17)
compiles in, in the Messages protocol and not in chat completions. So does an entry under any other
id that names `@ai-sdk/anthropic` and states a `baseURL` of its own, at that address: there is no
endpoint compiled in for an id of someone's choosing, so such an entry naming none reaches nowhere.
Naming the SDK moves a known id, or a Cloudflare one, to Messages only where it states that
`baseURL`: one that states none already reaches its own compiled or generated address, in its own
protocol, and the SDK does not move it off that address or that protocol, since neither speaks
Messages (an `openai` entry is [BACKEND-17](#BACKEND-17)'s own clause). `amazon-bedrock` and
`google-vertex` are excepted outright, from the id alone: each keeps its own protocol and key
header ([BACKEND-58](#BACKEND-58) is Vertex's), whatever SDK it names and whether or not it states
a `baseURL`, so naming this one under either id never reaches Messages. A request goes to the
endpoint's `/messages` route and names the model by the part of the name after the id
([BACKEND-18](#BACKEND-18)). It carries the key, where the entry names a place for one to live
([BACKEND-16](#BACKEND-16)), in the `x-api-key` header, in no `authorization` header and in no part of
the body, and it carries `anthropic-version` with the date this build writes requests for, key or no
key. The key is attached as a socket header ([NET-2](network-egress.md#NET-2)): a redirect that
leaves the scheme, host and port of the endpoint is sent the conversation and not the key, on the
roster request as on a message. An entry naming no place for a key sends none, and an exported `ANTHROPIC_API_KEY` is read only
where the entry names it. An endpoint the entry states is where requests go regardless, and is spoken
to in the same protocol, unless the entry names the OpenAI-compatible SDK ([BACKEND-17](#BACKEND-17)).
The key is in no trace, no error text a refused request produces, and no session record.

A model the block lists may name its own `npm` too, which outranks the entry's for that model
alone ([BACKEND-61](#BACKEND-61)). Naming the Anthropic SDK there moves only that model to
Messages, under the same rule as the entry's own naming it above: a known id, or a Cloudflare one,
moves only where that model's entry states a `baseURL`, since the compiled address is not
Messages's and the model names no address of its own there. An id of someone's choosing has no
entry without a `baseURL` to begin with, so it moves there the same way, always. An `anthropic`
entry's model naming another SDK moves off Messages only where the entry states a `baseURL`, for
the reason the entry's own doing so needs one ([BACKEND-17](#BACKEND-17)): the compiled address
speaks Messages alone. Where a model's own `npm` would move it to a protocol its entry has no
address for, that model is reached in the entry's protocol instead. The request such a model
carries is signed and headed by its own protocol, not the entry's: `x-api-key` and
`anthropic-version` go on a model's request there whether or not the entry's own protocol is
Messages, and a block naming either as a header of its own is refused the same way once one of its
listed models reaches Messages ([BACKEND-60](#BACKEND-60)).

The conversation is restated as turns of blocks by the function a Bedrock request uses as well: the
system prompt is a top-level list, a tool result is a block on a user turn, turns of one role are
merged, arguments cross as an object, and a request that offers no tool carries its calls and results
as text. A user message merged into a turn that already ends in text starts its first text block on a
new paragraph (`\n\n`), so that the start of one message is never read as the end of the one before it:
a line ending in a number followed by a note beginning with a number would otherwise read as one
number. Text with no word in it is no block, and a call's arguments are an object whatever the
model wrote, this API refusing a blank text block and anything but an object there. A call's id is
spelled with the letters, digits, `_` and `-` this API accepts, a character outside them becoming
`_`, on the call and on its result alike, so a pair stays a pair. A result a tool
wrote nothing for, or only whitespace, carries no content. An attachment is an inline `base64` block
under the type its media type names, and one of a type this API takes as neither a picture nor a
document is dropped.

No `thinking` field is sent, and the model's thinking is not sent back. Each model keeps its own
default, what it writes while thinking is no part of the reply, and a conversation carries no
thinking block from an earlier round. A model's own `options` reach the body as
[BACKEND-15](#BACKEND-15) says, without supplying `tools`, `tool_choice` or `mcp_servers`, and a
`thinking` field in them is sent as written. It is not meant to
be one: a request that asks for thinking and carries a tool call from an earlier round wants the
thinking before it, which this build does not send back, so the service refuses it from the second
round of a tool turn (Known costs).

A request the service refuses on its contents is sent again one concession at a time, in the order
this API is likeliest to refuse them: without the level, with the fallback ceiling of
[BACKEND-41](#BACKEND-41), without the lifetime, without the breakpoints and last without the ask for
arguments ([BACKEND-44](#BACKEND-44)). What answered is remembered as
[BACKEND-22](#BACKEND-22) remembers the level, and a request refused with every concession given up
settles nothing. The change that holds back the record of the breakpoints, [BACKEND-27](#BACKEND-27),
is made in the Bedrock client alone: this entry and the gateway remember them on the answer.

A reply is read whole or as server-sent events. A stream is complete once it says so, and one that
stops before is a reply that did not finish, which is sent again. A failure the service reports part
way through is named from a list this build holds and never by what the service wrote, and is asked
for again only where a second attempt could get past it: an overloaded service, a fault of its own, a
rate limit, a service that timed the request out. The retries an entry states and the wait a service asks for with a rate limit apply as
[BACKEND-54](#BACKEND-54) and [BACKEND-55](#BACKEND-55) say. A reply that stops because the service
declined to write it, or because the conversation filled the model's window, is a failure and not a
reply, with what it cost still counted, and one that filled the window is answered as a prompt the
service refused as too long is, by a shorter conversation ([COMPACT-14](compaction.md#COMPACT-14)). A request the service answers with its overloaded status, 529, is
asked for again as one answered 503 is. The model that answered is the one the reply names, which for
an alias is the dated model behind it.

The text of a reply is its text blocks laid end to end, and a block of another kind between two of
them, a call or reasoning, puts the second on a new paragraph (`\n\n`), so that a sentence the
model wrote before a call is never read as continuing into the one it wrote after. The reply is
read the same way whole and as events, and in a Bedrock reply as in this one. Two text blocks with
no block between them stay joined as written, since a service cuts one sentence in two where it
attaches a citation to part of it. Where the break goes is decided from the kinds and order of the
blocks alone and never from the words, so a text that ends in a paragraph break or begins with
whitespace gets the same one. A call or reasoning before the first text, or after the last, adds
nothing to the text.

**Why.** The service takes a key in a header of its own and refuses a request that lacks its version
header, so a gateway client with the other header is a request that cannot work. A copy of the key
anywhere but the header the service reads is a copy for anything on the path to log, and the absence
from errors and records is [CRED-23](credential-protection.md#CRED-23)'s concern applied to a new
header. A block naming no key sends none because the table supplies an address and nothing else:
`ANTHROPIC_API_KEY` is a name other tools read, a key exported for one of them may be scoped for it,
and it is sent here only where the person wrote the name down.

An entry under another id names the SDK because the id a proxy is kept under is the person's own,
and nothing compiled in says what protocol an arbitrary name speaks. Naming `@ai-sdk/anthropic`
is how opencode's own configuration already says a block speaks this protocol, so reading it under
any id costs no second place for a key header to be chosen from a block's text: the header still
follows the protocol, as it does for the `anthropic` id.

The walk is shared because both services take the same shape and every rule in it answers a refusal of
the service's: two turns of one role, a call block with no tool declared, an empty text block and a
result with no call to answer are each rejected, and a second copy of the rules is a second place for
them to drift apart. What differs is how a block is spelled, which each wire states.

Thinking is left to the model because a field that says how to think is a request the models take
differently: a budget is refused by the newer ones, `adaptive` by the older ones, and a setting for
how thinking is shown needs one of the two beside it. Thinking blocks are not sent back because the
service documents a history with every one removed as the one it accepts when a block's signature
does not verify, and keeping them would need a record of blocks that no session stores. What that
costs is under Known costs.

A failure is one of a closed set because the name arrives in a field the service wrote, and a name
that reaches a person or a diagnostic is a place for text a page could have written to appear.

The order concessions are given up in follows what this API refuses. Models released before the level
refuse it, and models with a lower maximum refuse the assumed ceiling, while every model reads a
breakpoint. A refusal answered after one field was dropped is then read as that field's, and the
field that is never at fault is the last to be blamed, which is what keeps a refused ceiling from
turning prompt caching off for the rest of the session.

`verified-by: bravebot_aichat::client::an_anthropic_request_carries_its_key_in_x_api_key_and_nowhere_else`
`verified-by: bravebot_aichat::client::an_anthropic_block_naming_no_key_sends_none`
`verified-by: bravebot_aichat::client::a_refused_anthropic_request_does_not_repeat_the_key`
`verified-by: bravebot_aichat::client::a_models_options_reach_the_anthropic_body_and_cannot_overwrite_what_the_turn_built`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_anthropic_tool_keys`
`verified-by: bravebot_aichat::client::a_whole_anthropic_reply_is_read_into_text_calls_model_and_cost`
`verified-by: bravebot_aichat::client::an_anthropic_stream_is_assembled_from_its_events_and_asks_for_arguments_as_written`
`verified-by: bravebot_aichat::client::a_failure_reported_mid_stream_is_asked_again_only_where_a_second_attempt_could_pass_it`
`verified-by: bravebot_aichat::client::an_anthropic_stream_that_never_says_it_finished_is_asked_again_and_then_reported`
`verified-by: bravebot_aichat::client::a_refusal_is_reported_without_being_asked_again_and_keeps_its_cost`
`verified-by: bravebot_aichat::client::a_stop_before_an_anthropic_request_is_sent_sends_nothing`
`verified-by: bravebot_aichat::client::an_anthropic_entry_stating_no_retries_is_asked_once`
`verified-by: bravebot_aichat::client::a_reply_that_filled_the_models_window_is_reported_for_a_shorter_conversation_to_answer`
`verified-by: bravebot_aichat::client::an_assumed_ceiling_a_model_refuses_is_stepped_down_and_a_stated_one_never_is`
`verified-by: bravebot_agent::backend::a_window_filled_mid_reply_is_a_refused_body_and_a_refusal_is_not`
`verified-by: bravebot_aichat::client::an_anthropic_rate_limit_the_service_asked_to_wait_out_is_waited_for`
`verified-by: bravebot_aichat::client::an_overloaded_anthropic_service_is_asked_again_and_a_refused_key_is_not`
`verified-by: bravebot_cli::doctor::doctor_names_the_messages_route_an_anthropic_entry_is_reached_at`
`verified-by: bravebot_aichat::anthropic::the_gap_a_block_states_is_the_one_allowed_between_pieces_of_a_reply`
`verified-by: bravebot_aichat::anthropic::protocol::a_request_is_the_body_this_api_states`
`verified-by: bravebot_aichat::anthropic::protocol::a_request_offering_no_tools_sends_no_tools_and_its_calls_as_text`
`verified-by: bravebot_aichat::anthropic::protocol::a_call_and_its_result_are_matched_blocks_and_the_arguments_an_object`
`verified-by: bravebot_aichat::anthropic::protocol::a_result_that_wrote_nothing_carries_no_content`
`verified-by: bravebot_aichat::anthropic::protocol::an_attachment_crosses_as_inline_data_under_the_block_its_type_names`
`verified-by: bravebot_aichat::anthropic::protocol::a_reply_is_read_back_into_text_and_calls`
`verified-by: bravebot_aichat::anthropic::protocol::text_either_side_of_a_call_is_two_paragraphs_and_text_beside_text_is_one`
`verified-by: bravebot_aichat::anthropic::protocol::a_call_at_either_end_of_a_reply_adds_no_break_to_its_text`
`verified-by: bravebot_aichat::anthropic::streamed_text_either_side_of_a_call_is_two_paragraphs`
`verified-by: bravebot_aichat::reply_text::text_is_broken_only_where_a_block_of_another_kind_lay_between`
`verified-by: bravebot_aichat::reply_text::a_break_goes_between_two_pieces_of_text_and_never_at_either_end`
`verified-by: bravebot_aichat::reply_text::the_break_is_the_same_whatever_the_words_are`
`verified-by: bravebot_bedrock::protocol::text_either_side_of_a_call_is_two_paragraphs_and_text_beside_text_is_one`
`verified-by: bravebot_bedrock::lib::streamed_text_either_side_of_a_call_or_thinking_is_two_paragraphs`
`verified-by: bravebot_aichat::anthropic::protocol::a_reply_calling_a_tool_with_no_arguments_keeps_the_call`
`verified-by: bravebot_aichat::anthropic::protocol::a_block_kind_this_does_not_model_leaves_the_rest_of_the_reply_readable`
`verified-by: bravebot_aichat::anthropic::protocol::the_events_that_carry_a_reply_decode`
`verified-by: bravebot_aichat::anthropic::protocol::reasoning_arrives_as_reasoning_and_adds_nothing_to_the_reply`
`verified-by: bravebot_aichat::anthropic::protocol::an_event_this_does_not_know_is_ignored_rather_than_failing`
`verified-by: bravebot_aichat::anthropic::protocol::a_known_event_in_a_shape_this_cannot_read_is_unreadable_and_not_ignored`
`verified-by: bravebot_aichat::anthropic::protocol::a_reported_failure_is_one_of_a_closed_set_and_never_named_by_the_service`
`verified-by: bravebot_aichat::anthropic::protocol::a_call_id_this_api_would_refuse_is_changed_on_the_call_and_its_result_alike`
`verified-by: bravebot_aichat::client::an_anthropic_key_does_not_follow_a_redirect_to_another_host`
`verified-by: bravebot_bedrock::protocol::text_with_no_word_in_it_and_arguments_that_are_not_an_object_are_not_sent_as_written`
`verified-by: bravebot_aichat::conversation::system_turns_are_hoisted_and_joined_in_order`
`verified-by: bravebot_aichat::conversation::consecutive_turns_of_one_role_merge`
`verified-by: bravebot_aichat::conversation::a_result_without_a_call_id_is_dropped_rather_than_sent_as_a_user_turn`
`verified-by: bravebot_aichat::conversation::tool_arguments_cross_from_a_string_to_an_object_and_a_bad_string_to_an_empty_one`
`verified-by: bravebot_aichat::conversation::a_request_offering_no_tools_sends_its_calls_and_results_as_text`
`verified-by: bravebot_aichat::conversation::empty_text_is_no_block_and_a_turn_of_nothing_is_no_turn`
`verified-by: bravebot_aichat::conversation::text_with_no_word_in_it_is_no_block`
`verified-by: bravebot_aichat::conversation::arguments_that_are_not_an_object_become_an_empty_object`
`verified-by: bravebot_aichat::anthropic::protocol::a_system_prompt_of_only_whitespace_is_not_sent`
`verified-by: bravebot_aichat::anthropic::protocol::a_result_of_only_whitespace_carries_no_content`
`verified-by: bravebot_aichat::conversation::only_a_data_uri_with_bytes_is_offered_to_the_wire_and_every_one_takes_a_position`
`verified-by: bravebot_bedrock::protocol::a_system_turn_becomes_the_top_level_field`
`verified-by: bravebot_bedrock::protocol::consecutive_tool_results_merge_into_one_turn`
`verified-by: bravebot_bedrock::protocol::a_note_after_the_line_a_person_typed_is_a_block_on_a_new_paragraph`
`verified-by: bravebot_aichat::anthropic::protocol::a_note_after_the_line_a_person_typed_is_a_block_on_a_new_paragraph`
`verified-by: bravebot_aichat::conversation::the_paragraph_separator_follows_the_text_a_turn_ends_in_and_nothing_else`
`verified-by: bravebot_agent::turn::the_skills_overview_is_a_separate_paragraph_from_the_prompt_on_block_based_wires`
`verified-by: bravebot_config::provider::an_anthropic_entry_is_reached_through_the_messages_api_at_anthropics_host`
`verified-by: bravebot_agent::backend::a_request_reaches_the_route_and_header_its_providers_protocol_states`
`verified-by: bravebot_agent::backend::a_failed_messages_call_keeps_its_attempts_and_what_the_service_counted`
`verified-by: bravebot_agent::failure_categories::a_failure_anthropic_reports_keeps_its_actionable_category`
`verified-by: bravebot_aichat::conversation::a_user_message_after_user_text_starts_a_new_paragraph`
`verified-by: bravebot_config::provider::what_decides_the_protocol_of_an_entry_is_its_id_and_the_sdk_it_names`
`verified-by: bravebot_config::provider::a_known_id_naming_the_anthropic_sdk_with_no_stated_endpoint_keeps_its_own_protocol`
`verified-by: bravebot_config::provider::a_custom_id_naming_the_anthropic_sdk_with_no_stated_endpoint_is_not_kept`
`verified-by: bravebot_config::import::an_anthropic_sdk_entry_under_another_id_is_offered_in_the_messages_protocol`
`verified-by: bravebot_config::import::an_ai_sdk_anthropic_entry_under_a_chosen_id_is_offered`
`verified-by: bravebot_config::import::the_anthropic_sdk_does_not_reach_amazon_bedrock_or_google_vertex`
`verified-by: bravebot_config::import::the_anthropic_sdk_does_not_move_a_cloudflare_ids_generated_endpoint_to_messages`
`verified-by: bravebot_config::provider::a_models_own_npm_naming_the_anthropic_sdk_moves_only_that_model_to_messages`
`verified-by: bravebot_config::provider::a_models_own_npm_naming_the_openai_compatible_sdk_moves_only_that_model_off_messages`
`verified-by: bravebot_config::provider::a_header_a_listed_models_own_protocol_fixes_is_refused_though_the_entry_speaks_another`
`verified-by: bravebot_agent::backend::a_request_reaches_the_route_its_models_own_protocol_states`

<a id="BACKEND-58"></a>
### BACKEND-58: a `google-vertex` entry naming no project is reached through the native `generateContent` API, with its key in `x-goog-api-key` and nowhere else

A `provider` entry keyed `google-vertex` that states no `options.project`, and the environment's
`GOOGLE_API_KEY` where no project is set ([BACKEND-50](#BACKEND-50)), reach Vertex AI express mode:
Google's native `generateContent` API at `https://aiplatform.googleapis.com/v1`, which takes a key and
no project. An entry that states a project is reached through the OpenAI-compatible endpoint
([BACKEND-49](#BACKEND-49)), so the project is what picks the route. No region is part of the
address, and Google chooses where a request is served, so neither `options.location` nor
`VERTEX_LOCATION` is read here. `bravebot auth status`, the window and `bravebot doctor` report an entry of this route that holds no key
as not signed in or as having no key, since the service refuses a request with none, where they report a block of another
gateway naming no credential as signed in or as needing none ([CLI-23](cli.md#CLI-23)). An entry that carries an
`authorization` or `x-goog-api-key` header of its own authenticates by that header and is reported as any block naming no credential is. An entry that states an `options.baseURL` and no project keeps the
OpenAI-compatible route at that endpoint ([BACKEND-17](#BACKEND-17)) unless it names the SDK
`@ai-sdk/google-vertex`, which says the endpoint takes Vertex's own API: the route below then
follows the endpoint it states in place of the host and the `/v1` path.

A request goes to `/publishers/<publisher>/models/<model>:generateContent`, or for a streamed reply
`:streamGenerateContent?alt=sse`. The name after the id ([BACKEND-18](#BACKEND-18)) is
`<publisher>/<model>`, as `google/gemini-2.5-flash`, and a name with no publisher is a model of
`google`. Both parts are written into the path, so each holds only letters, digits, `-`, `_` and `.`,
is not empty and is not dots alone, and a model whose name holds anything else is sent nowhere and fails the request
with an error that names no key. The key travels as [BACKEND-51](#BACKEND-51) says, as a socket
header ([NET-2](network-egress.md#NET-2)), so a redirect off the endpoint's host is sent the
conversation and not the key. An entry that names no place for a key sends none. The key is in no
trace, no error text a refused request produces, and no session record.

The conversation is restated as turns of parts by the function a Bedrock and an Anthropic request
use as well: the system prompt is `systemInstruction`, a tool result is a part on a `user` turn,
the assistant's turns are `model` turns, turns of one role are merged, a user message merged into a turn
that already ends in text starts on a new paragraph as [BACKEND-57](#BACKEND-57) says, arguments cross
as an object, and a request that offers no tool carries its calls and results as text. Tools are one
`functionDeclarations` list with each schema in `parametersJsonSchema`. A call carries no id this
agent can match a result by, so one is made up when a reply arrives, and a result is sent as a
`functionResponse` named for the function of the call it follows. A result with no call before it in
the conversation is sent as text, since the service refuses a response that answers nothing. An
attachment is inline data where its media type is a picture, a PDF or another type the service takes
inline, and is dropped otherwise.

A `thoughtSignature` that arrives beside a call is kept with the call in the member of
[BACKEND-52](#BACKEND-52), as `google.thought_signature`, from the streamed or whole reply through the
stored conversation, and is sent back beside that call's part and no other. A call that arrived with
none carries none. A reasoning summary the service marks as a thought is no part of the reply.

A reply ceiling is sent as `maxOutputTokens` only where a person stated one ([BACKEND-15](#BACKEND-15),
[BACKEND-41](#BACKEND-41)), the models differing in what they allow. The level of
[BACKEND-21](#BACKEND-21) is a `thinkingBudget`, a schema a task states is `responseMimeType` with
`responseJsonSchema`, and a model's own `options` reach the body as BACKEND-15 says without replacing
what the turn built and without supplying `tools`, `toolConfig` or `tool_config`, the
`generationConfig` among them joining the settings the turn wrote there. A reply is read whole or as
server-sent events, each holding the next parts, and a stream is complete once a piece carries a
finish reason: one that stops before is a reply that did not finish, which is sent again. A call
arrives whole and is never assembled from fragments. The text on either side of a call or of a
reasoning part is on separate paragraphs as [BACKEND-57](#BACKEND-57) says, within one response and
across the responses of a stream, and parts of text with none between them stay joined. A prompt
the service blocked, and a reply it stopped for what it would have said, are refusals and the client does not
ask for them again. The turn sends the request once more, as [TURN-19](turns.md#TURN-19) says of any refusal the
service reported in a reply. A call it wrote badly, a rate limit, an unavailable service, a fault of its own and
a timeout are asked for again, a failure written into a stream being named from the closed set
[BACKEND-57](#BACKEND-57) uses and never by what the service wrote. The retries an entry states and
the wait a service asks for apply as [BACKEND-54](#BACKEND-54) and [BACKEND-55](#BACKEND-55) say. A
reply that stopped at the ceiling is answered as [BACKEND-42](#BACKEND-42) says, with the ceiling
a person stated or, where none was sent, what the reply had written, and with the model counted as
having reasoned where the service states reasoning tokens, since it returns no reasoning unless it
is asked to. The model a completion names is the one the request named, and its prompt is the
figure the service states with the cached part inside it and its output the reply and the reasoning
together. The service leaves out a count that is zero, so a reply that is over is billed what the
service stated whether or not it stated an output figure.

**Why.** A person holding only a Vertex API key has no project to build the OpenAI-compatible
endpoint from, and express mode is the route Google gives that key. Making the project the choice
between routes keeps the first route's behaviour for everyone who stated one. The path carries the
model and the host carries the key, so the model name is held to the characters a path takes for the
reason BACKEND-49 holds a project to its own: a name that could end the path early would send the
key to another route. The conversation walk is shared for the reasons BACKEND-57 gives, and what
differs is how a part is spelled, which this wire states. A result is matched to its call by
position because the service gives a call no id: ids made up from a counter restart with the process,
so one conversation can hold the same id twice. The signature is opaque and kept unread, as
BACKEND-52 keeps it: the newer models refuse the next request with a 400 without it, and the older
ones accept the call with or without it. No ceiling is sent by default because a figure above a
model's own is refused, and a model that stops at its own ceiling is reported with the figure the
reply reached, which says how long it was. The level goes out as a budget because it is the field
every Gemini model reads and a figure within the smallest model's range is one none refuses on its
value, while which models read a budget at all is learned from a refusal as BACKEND-22 learns it.

`verified-by: bravebot_config::provider::a_google_vertex_entry_without_a_project_is_reached_in_express_mode`
`verified-by: bravebot_config::provider::an_express_request_goes_to_the_publisher_and_model_it_names`
`verified-by: bravebot_config::provider::a_model_name_that_would_move_an_express_request_has_no_url`
`verified-by: bravebot_config::provider::a_stated_endpoint_is_where_an_express_entry_is_reached`
`verified-by: bravebot_config::provider::a_stated_endpoint_with_no_project_keeps_chat_completions_unless_the_sdk_says_otherwise`
`verified-by: bravebot_config::lib::a_key_alone_names_the_express_service_and_a_blank_project_is_no_project`
`verified-by: bravebot_cli::auth::google_vertex_with_no_project_is_stored_with_the_express_block`
`verified-by: bravebot_agent::accounts::google_vertex_stands_as_its_key_is_found`
`verified-by: bravebot_config::provider::an_express_entry_is_reported_missing_a_key_unless_a_header_of_its_own_authenticates_it`
`verified-by: bravebot_cli::doctor::doctor_reports_a_bare_express_block_as_missing_a_key_as_status_does`
`verified-by: bravebot_aichat::client::a_google_express_request_carries_its_key_in_x_goog_api_key_and_nowhere_else`
`verified-by: bravebot_aichat::client::a_google_express_request_without_a_key_sends_no_credential_header`
`verified-by: bravebot_aichat::client::a_refused_google_express_request_does_not_repeat_the_key`
`verified-by: bravebot_aichat::client::a_model_name_that_would_move_an_express_request_sends_nothing`
`verified-by: bravebot_aichat::client::a_whole_google_express_reply_is_read_into_text_calls_and_cost`
`verified-by: bravebot_aichat::client::a_google_express_stream_is_assembled_from_its_pieces`
`verified-by: bravebot_aichat::client::a_calls_signature_comes_back_with_it_in_the_next_request`
`verified-by: bravebot_aichat::client::a_google_express_reply_stopped_for_safety_is_a_refusal_on_both_paths`
`verified-by: bravebot_aichat::client::a_prompt_the_service_blocked_is_a_refusal`
`verified-by: bravebot_aichat::client::a_google_express_reply_cut_off_at_the_ceiling_keeps_what_it_wrote`
`verified-by: bravebot_aichat::client::a_google_express_stream_with_no_finish_reason_is_an_incomplete_reply`
`verified-by: bravebot_aichat::client::a_google_error_written_into_the_stream_is_reported_by_its_status`
`verified-by: bravebot_aichat::client::a_google_failure_reported_mid_stream_is_asked_again_where_a_second_attempt_could_pass_it`
`verified-by: bravebot_aichat::client::a_google_express_entry_stating_no_retries_is_asked_once`
`verified-by: bravebot_aichat::client::a_stop_before_a_google_express_request_is_sent_sends_nothing`
`verified-by: bravebot_aichat::client::a_models_options_reach_the_google_express_body_and_cannot_overwrite_what_the_turn_built`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_google_express_tool_keys`
`verified-by: bravebot_aichat::client::a_schema_goes_to_the_service_as_a_json_mime_type_and_a_schema`
`verified-by: bravebot_aichat::client::a_models_generation_settings_join_the_ones_the_turn_set_and_do_not_replace_them`
`verified-by: bravebot_aichat::client::a_reply_cut_off_while_reasoning_says_so_and_keeps_its_bill_on_both_paths`
`verified-by: bravebot_aichat::generate_content::protocol::a_request_is_contents_of_parts_with_the_system_prompt_and_tools_beside_them`
`verified-by: bravebot_aichat::generate_content::protocol::a_request_asking_nothing_extra_carries_no_generation_config`
`verified-by: bravebot_aichat::generate_content::protocol::a_call_and_its_result_are_matched_by_the_functions_name`
`verified-by: bravebot_aichat::generate_content::protocol::a_result_answers_the_call_it_follows_when_an_id_was_used_twice`
`verified-by: bravebot_aichat::generate_content::protocol::a_result_with_no_call_in_the_conversation_is_sent_as_text`
`verified-by: bravebot_aichat::generate_content::protocol::a_calls_thought_signature_is_sent_back_beside_its_part`
`verified-by: bravebot_aichat::generate_content::protocol::a_request_offering_no_tools_sends_calls_and_results_as_text`
`verified-by: bravebot_aichat::generate_content::protocol::an_attachment_is_inline_data_for_a_media_type_this_api_takes`
`verified-by: bravebot_aichat::generate_content::protocol::a_whole_reply_is_read_into_text_calls_and_cost`
`verified-by: bravebot_aichat::generate_content::protocol::text_either_side_of_a_call_is_two_paragraphs_in_one_response_and_across_two`
`verified-by: bravebot_aichat::generate_content::streamed_text_either_side_of_a_call_is_two_paragraphs`
`verified-by: bravebot_aichat::generate_content::protocol::a_call_naming_no_arguments_has_an_empty_object_and_each_call_its_own_id`
`verified-by: bravebot_aichat::generate_content::protocol::a_note_after_the_line_a_person_typed_is_a_part_on_a_new_paragraph`
`verified-by: bravebot_aichat::generate_content::protocol::a_reply_that_stopped_for_a_reason_is_a_failure_and_an_ordinary_stop_is_not`
`verified-by: bravebot_aichat::generate_content::protocol::a_google_status_word_maps_to_a_failure_in_the_closed_set`
`verified-by: bravebot_aichat::generate_content::protocol::a_streamed_piece_is_a_response_an_error_or_nothing_this_reads`
`verified-by: bravebot_agent::backend::a_request_reaches_the_route_and_header_its_providers_protocol_states`
`verified-by: bravebot_agent::backend::a_failed_generate_content_call_keeps_its_attempts_and_what_the_service_counted`
`verified-by: bravebot_aichat::conversation::a_user_message_after_user_text_starts_a_new_paragraph`
`verified-by: bravebot_config::provider::google_vertex_naming_the_anthropic_sdk_keeps_its_own_routing`
`verified-by: bravebot_config::import::the_anthropic_sdk_does_not_reach_amazon_bedrock_or_google_vertex`
`verified-by: bravebot_config::provider::a_models_own_npm_under_google_vertex_never_outranks_the_entrys_own_protocol`

<a id="BACKEND-59"></a>
### BACKEND-59: a streamed chat-completions reply hands the thinking it sends in `reasoning_content` to the screen and to nothing else

A streamed reply from Brave's endpoint or from a gateway speaking the OpenAI-compatible protocol may
carry the model's working in a `reasoning_content` field beside the reply's words. That text is
handed to the caller as it arrives, in the order it arrives and once, under the label the reply's
words carry, for a screen to draw on request ([VIEW-33](terminal-transcript.md#VIEW-33)) and for
nothing else. None of it becomes the reply's words, the live count of what the reply wrote or its
record in the conversation, and a reply that carried it is as readable as one that did not.

Nothing in the request asks for it, so a model that sends none draws none, and what a model sends is
all there is to show. A field that holds anything but text is read as nothing, and the rest of the
chunk is read as it would have been without the field. A reply asked for whole shows none of it.

**Why.** [BACKEND-46](#BACKEND-46) asks Bedrock to send the thinking because that service sends none
unasked. A chat-completions service has no such ask, and several models sold through one put their
working in this field on their own, so what is left to decide is whether to read it. Reading it
leaves the request as it was, and a person who has not turned `/thinking` on sees what they saw
before, since the screen draws it only on request. The words are model output and are carried on the
reply's own footing, so the driver hands them on without reading them. A field in another shape is
read past because a chunk refused for it fails a turn that ran before the field was read.

`verified-by: bravebot_aichat::client::the_thinking_a_gateway_sends_reaches_progress_and_never_the_reply`
`verified-by: bravebot_aichat::protocol::thinking_is_taken_once_in_the_order_it_arrived_and_is_no_part_of_the_reply`
`verified-by: bravebot_aichat::protocol::reasoning_that_is_not_text_is_read_as_nothing_and_the_reply_still_arrives`
`verified-by: bravebot_aichat::protocol::reasoning_in_its_own_field_is_no_part_of_the_reply`
`verified-by: bravebot_aichat::protocol::a_reply_that_reasoned_in_its_own_field_answers_with_the_text_alone`

<a id="BACKEND-60"></a>
### BACKEND-60: a gateway block may name headers to send, from the person's own layers only

`options.headers` in a gateway block is a map of header name to value, and each one is attached to
every request that block's service answers, including the request that asks for its roster. Names
are case-insensitive, so one name written twice is one header. A value may be a whole-value
`{env:NAME}` reference, read from the environment at the point a request needs it, on
[BACKEND-16](#BACKEND-16)'s footing for a credential; a variable holding nothing sends no header.
The value is carried and attached, never interpreted ([BACKEND-15](#BACKEND-15)).

Headers are read from the person's own settings file, the file `--settings` names, and the managed
layer, and from no project or local layer. They are inside the `provider` block, so
[BACKEND-24](#BACKEND-24) already drops a project or local layer that names one and reports the
file.

A name the request's own framing or authentication depends on is refused when the block is read,
and the block's other headers are still sent: `host`, `content-length`, `content-type`,
`transfer-encoding`, `connection`, and the header this provider's credential goes in where the
block names a credential (an `env`, an `options.apiKey` or an `options.keyFile`), which is `x-goog-api-key` for `google-vertex`
([BACKEND-51](#BACKEND-51)), `x-api-key` for an `anthropic` entry reached through the Messages API
([BACKEND-57](#BACKEND-57)), and `authorization` for every other gateway, whichever protocol it
answers in. A block naming no credential may write `authorization` itself, because then nothing
else is setting it. A block naming an `options.keyFile` names a credential, whether or not the file
gives a key. `anthropic-version` is refused on an `anthropic` entry the same way, since this
program sets it on every Messages request before a configured header is. An entry naming AWS sends
no configured header at all, Bedrock signing over the headers it sends.

A model the block lists may reach another protocol than the entry's own ([BACKEND-61](#BACKEND-61)),
and its request is signed and headed by that protocol, not the entry's
([BACKEND-57](#BACKEND-57)). The credential header and the fixed headers a protocol takes are
refused the same way for a block whose entry does not answer in that protocol but lists a model
that does: an entry reached in chat completions that lists a model moved to Messages refuses
`x-api-key` and `anthropic-version` as an `anthropic` entry does, and an `anthropic` entry whose
model moved off Messages still refuses them, since another model it lists may still reach Messages.
Every name a protocol any of the block's models reaches fixes is refused, not only the one the
entry's own protocol fixes.

A name that is not a field name, a value holding a line ending or another character a header
cannot carry, and a value holding `{env:` or `{file:` as part of something longer, are refused the
same way. A name with nothing under it, and a `headers` that is not a map, configure no header and
are not refusals.

A header value is a `Secret`: it is in no trace, no error text, and nothing a diagnostic prints
([CRED-23](credential-protection.md#CRED-23)).

`doctor` reports every refused header under the gateway block it was written on, with the name as
written and which of the four reasons refused it, and never with the value. The name goes through
the same printing as any other configured text, so a control character in a name does not reach the
terminal.

**Why.** A gateway in front of several services routes on a header of its own: a tenant id, a
routing key, a second credential. Without this the block cannot reach one. The values are
person-written configuration, so nothing untrusted is read here, and that is also the bound: a
project layer that could add a header could send the session's credential and context to a service
nobody in the checkout agreed to, which is what BACKEND-24 keeps out of a file nobody opened.
Refusing the framing names is what keeps the request the one this program built, since a header is
appended rather than replaced and two values under one name leave the service to choose. Refusing
the credential's own name keeps one request from carrying two things that authenticate it. A
reference inside a longer value is refused rather than sent because nothing here substitutes, so
what would go is the literal braces. A refusal that named no header leaves whoever wrote the block
with no line to edit, and one that quoted the value would print a routing key or a second
credential into wherever the output goes.

`verified-by: bravebot_config::provider::a_header_a_block_asked_for_is_read`
`verified-by: bravebot_config::provider::a_header_that_would_change_framing_is_refused`
`verified-by: bravebot_config::provider::one_name_written_twice_sends_one_header`
`verified-by: bravebot_config::provider::the_header_a_credential_goes_in_is_refused_only_where_one_is_named`
`verified-by: bravebot_config::provider::a_vertex_block_refuses_the_header_its_key_goes_in`
`verified-by: bravebot_config::provider::an_anthropic_block_refuses_the_header_its_key_goes_in`
`verified-by: bravebot_config::provider::an_anthropic_block_also_refuses_a_header_a_listed_models_own_protocol_fixes`
`verified-by: bravebot_config::provider::an_anthropic_block_refuses_the_version_header_the_api_requires`
`verified-by: bravebot_config::provider::a_header_value_naming_a_variable_is_resolved_at_the_point_of_use`
`verified-by: bravebot_config::provider::a_reference_inside_a_longer_header_value_is_refused`
`verified-by: bravebot_config::provider::a_header_that_is_not_sendable_is_refused`
`verified-by: bravebot_config::provider::a_malformed_headers_block_configures_no_headers`
`verified-by: bravebot_config::provider::an_aws_block_sends_no_configured_header`
`verified-by: bravebot_config::provider::printing_a_block_does_not_print_a_header_value`
`verified-by: bravebot_aichat::client::a_header_the_block_asked_for_reaches_the_request`
`verified-by: bravebot_aichat::client::a_header_the_block_asked_for_reaches_the_roster_request`
`verified-by: bravebot_aichat::client::a_header_the_block_asked_for_reaches_an_anthropic_request`
`verified-by: bravebot_aichat::client::a_header_the_block_asked_for_reaches_a_google_express_request`
`verified-by: bravebot_agent::backend::a_header_the_block_asked_for_reaches_the_request_whichever_protocol_it_answers_in`
`verified-by: bravebot_agent::backend::a_header_naming_a_variable_is_read_where_the_token_is`
`verified-by: bravebot_config::settings::a_project_layer_cannot_add_a_request_header`
`verified-by: bravebot_config::provider::a_stored_key_refuses_a_written_authorization_once_it_is_known`
`verified-by: bravebot_config::lib::a_stored_key_reaches_through_from_sources_refuses_the_authorization_it_names`
`verified-by: bravebot_cli::doctor::a_refused_header_is_reported_with_its_name_and_reason_and_never_its_value`
`verified-by: bravebot_cli::running::doctor_names_a_refused_header_without_its_value`
`verified-by: bravebot_config::provider::a_header_a_listed_models_own_protocol_fixes_is_refused_though_the_entry_speaks_another`

<a id="BACKEND-61"></a>
### BACKEND-61: a service that takes the Responses protocol is sent a request in it and read in it, and nothing is asked to be kept

A request is made in the Responses protocol where the service is the ChatGPT account of
[CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10), where a `provider` entry, or a model under one, names
`@ai-sdk/openai` in `npm`, as opencode names the SDK that speaks it, and where an `openai` entry reaches
OpenAI's own host without naming `@ai-sdk/openai-compatible` ([BACKEND-17](#BACKEND-17)), as opencode's
`openai` provider does. Every other service is spoken to in chat completions, and an entry naming no SDK
stays one, an `openai` entry that states a proxy's endpoint among them. The ChatGPT account is always spoken
to in this protocol, and no request is made to its host in another. A model's own `npm` outranks its
entry's, so one entry may offer models in both protocols. The SDK an entry names decides over its id, except
under `google-vertex`, whose id fixes its protocols and the header its key goes in: an `anthropic` entry that names `@ai-sdk/openai` is reached in this protocol, and states an endpoint of its own,
as one naming `@ai-sdk/openai-compatible` does ([BACKEND-17](#BACKEND-17)), since the address compiled in is
the one the Messages API is spoken at. The request goes to the endpoint's
`/responses` route, names the model by the part of the name after the id ([BACKEND-18](#BACKEND-18)), and
carries the key as [BACKEND-16](#BACKEND-16) says, as a bearer token in `authorization`. The roster is asked
for as [BACKEND-19](#BACKEND-19) says, at the route that service lists on.

The body is built from the conversation as these fields:

- `instructions` is the system prompt, and is absent where there is none. Where the configuration states
  `options.developerInstructions: true` for the model, on its entry or on the model, the model's own
  statement outranking its entry's, `instructions` is absent whatever the conversation holds, and the system
  prompt is instead the first `input` item, a `message` with the role `developer` and one `input_text` part,
  before the turns. A GPT-6.2 or later model does not cache what `instructions` holds and does cache a
  leading developer message, so the prompt is read from the cache on the next request in place of being billed
  as uncached input each time. The capability is read from the person's own configuration before the body is
  built, and no byte of a reply, a file or a message reaches the choice ([LABEL-3](labels.md#LABEL-3),
  [LABEL-5](labels.md#LABEL-5)). Where it is not stated the body is the one without it, so a service that does
  not take the shape is never sent it. `developerInstructions` is a local setting and does not reach the body
  ([BACKEND-15](#BACKEND-15)). A request with no system prompt is the same in both shapes.
- `input` is the turns in order, after the developer item where there is one. A turn's words are a `message` item with its role and `input_text` parts,
  or `output_text` parts for the model's own, and a picture is an `input_image` part holding a data URI. A
  document whose media type is one this API takes, `application/pdf`, is an `input_file` part holding the
  same data URI as `file_data`, under a `filename` made up from the attachment's place in the turn since a
  data URI names no file, and a document of another type is dropped the way a picture of another type is. A
  call the model made is a `function_call` item with the `call_id`, the `name` and the arguments as a
  string, and its result is a `function_call_output` item with the same `call_id` and the result as text.
  Calls and results are paired, ordered and cleaned of what the service would refuse by the walk of the
  conversation that [BACKEND-57](#BACKEND-57) names, so a result with no call is dropped there and not here,
  and arguments that are not a JSON object cross as `{}`. A user message merged into a turn that already
  ends in text starts its first text part on a new paragraph, as [BACKEND-57](#BACKEND-57) says.
- `tools` is each tool as one object with `type` `function`, a `name`, a `description`, `parameters` and
  `strict` of `false`, and `tool_choice` is `auto` where any is offered.
- `stream` is `true` on every request, and the reply is read as server-sent events whatever the caller
  asked for, since a service in this protocol may refuse one asked for whole.
- `store` is `false` on every request. Nothing is asked to be kept, so the conversation is held by the
  session and by nothing at the service, and `previous_response_id` is never sent.
- `reasoning` is `effort`, the level's word, and `summary`, `auto`, where a level was given and the roster
  says the model reads it ([BACKEND-22](#BACKEND-22)). Where no level was given the object is absent and the
  service applies its own default ([BACKEND-20](#BACKEND-20)), so no summary is asked for and a model that
  sends none draws none for `/thinking`.
- `max_output_tokens` is the ceiling of [BACKEND-41](#BACKEND-41).
- No `temperature`, `top_p` or other sampling field is added by this program. On an entry, a model's own
  `options` reach the body as [BACKEND-15](#BACKEND-15) says and carry the fields a person chose to send,
  and none of them supplies or replaces a field the request owns, whether or not the turn set it: the model,
  `instructions`, `input`, `tools`, `tool_choice`, `stream`, `store` and `previous_response_id`. In the
  developer shape `instructions` and the first item of `input` are still the request's: no option supplies
  or replaces either. Nor do
  they supply the service's own web retrieval: `web_search_options` and the entries of `plugins` that name
  the web plugin are not merged, as [BACKEND-15](#BACKEND-15) says.
  The ChatGPT account carries no `options` ([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)).

The body is that JSON as it is built for every service but the ChatGPT account. A request to the account
carries it as one zstd frame with `content-encoding: zstd`, whatever its size, and this program sets no limit on
the frame ([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)). It adds no `content-encoding` to a gateway's request.

The reply's events are read as they arrive. Words come from the text deltas of an output item. A call
comes from a `function_call` item, whose arguments arrive in pieces as the model writes them, so the count
of [BACKEND-45](#BACKEND-45) moves with them. The reply is assembled from the items the stream completes,
and never from the `output` list of its final event, which is empty in `response.completed` on the ChatGPT
host. A call is handed to the caller only in a reply that finished, so a call is never run for a reply that
is asked for again. The model's reasoning arrives as a summary and is handed to the caller as it arrives,
for a screen to draw on request ([VIEW-33](terminal-transcript.md#VIEW-33)) and for nothing else, as
[BACKEND-59](#BACKEND-59) hands on a chat-completions model's. An event this does not know is ignored, and
one it knows in a shape it cannot read is unreadable and not ignored. A stream ends in one of three events.
`response.completed` is a reply. `response.incomplete` is a reply the service stopped for the ceiling, and
is kept for what it said and never for what it asked ([BACKEND-42](#BACKEND-42)), not asked for again; one
stopped for its content is a refusal, named as [BACKEND-57](#BACKEND-57) names one. A reply that holds a
refusal content part is a refusal in the same way, whichever event announces the part: a
`response.refusal.delta` or `response.refusal.done` event, a `response.content_part.added` or
`response.content_part.done` event whose part is of type `refusal`, or a finished message item with a part of
type `refusal`. Only that the part exists is read from it, so the words the service wrote reach no screen, record
or error. The refusal is remembered until the final event, which cannot clear it, and applies to a reply that
also finished a call, whose call is handed on to nobody. A refusal in a stream that stopped before a final
event is asked for again with the rest of that stream. A final event in a shape
this cannot read is an unreadable reply and not one that stopped short. `response.failed` is a failure named
from a list this build holds and never by what the service wrote, and asked for again only where a second
attempt could get past it, as [BACKEND-57](#BACKEND-57) does for a failure reported part way through. The
codes with which the ChatGPT account says it has reached its usage limit or may not be used this way
([CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8)), in a `response.failed` event or an `error` event, are read on
the stream as that account's refusal and not as a failure of this list, and end the turn in the sentence of
that clause without being asked for again. The code of an `error` event is the `code` of an `error` object
in it or, where that holds none, its own `code`, and the object's wins where both are strings. From any
other service they are a failure it did not name, which ends the turn in the unrecognised category
([BACKEND-37](#BACKEND-37)) and is written to the diagnostic log once ([DIAG-7](diagnostic-log.md#DIAG-7)). A stream that stops before any of them is a reply that
did not finish and is asked for again, as many times as the entry's retries allow
([BACKEND-55](#BACKEND-55)) and no more.

A reasoning item a reply carried is not sent back. The conversation keeps a model's words and calls, so a
later request carries none of its earlier reasoning, which the service accepts. The request does not ask
for the encrypted form of it.

Usage is read from the final event. `input_tokens` is the whole prompt, with the part the service answered
from its cache in `input_tokens_details.cached_tokens` counted inside it and the part this request wrote
in `cache_write_tokens`, as [BACKEND-31](#BACKEND-31) asks of every service. `output_tokens` is the reply, with
`output_tokens_details.reasoning_tokens` counted inside it. A figure the service did not state is zero.

A refusal arrives as a status and a body, and the body's text, which the service wrote, reaches no person,
no diagnostic and no record. On the ChatGPT host that body holds a `detail` sentence, an `error` object with a
`message`, a `type`, a `param` and a `code`, or both. A field the service does not take is refused with a 400,
which is not asked for again, and a model the account does not offer ends the turn in the sentence of
[CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8). The retries an entry states and the wait a service asks for with
a rate limit apply as [BACKEND-54](#BACKEND-54) and [BACKEND-55](#BACKEND-55) say.

**Observed.** The ChatGPT host has been seen to take a text turn, a function call and its result, a
reasoning turn with a summary, a picture, the model's own words as `output_text`, a refused access token and
the refusals above, to end a reply stopped at its ceiling with `response.incomplete`, and to count the
cached part of a prompt inside `input_tokens`
([What the exchange has to record](chatgpt-sign-in.md#what-the-exchange-has-to-record)). A `response.failed`
event has not been seen there, and an `error` event has not been seen on the POST event stream this protocol
reads. An `error` event was seen over the ChatGPT host's websocket on 2026-10-27, with its code in an `error`
object ([What the exchange has to record](chatgpt-sign-in.md#what-the-exchange-has-to-record)).

`api.openai.com` was observed on 2026-10-27, with a key whose account had credit. A chat completion that
offered one function tool and carried no `reasoning_effort` was answered 400 by `gpt-6-sol`, with the error
type `invalid_request_error`, the `param` `reasoning_effort` and the message "Function tools with
reasoning_effort are not supported for gpt-6-sol in /v1/chat/completions. To use function tools, use
/v1/responses or set reasoning_effort to 'none'.". With `reasoning_effort` `high`, `gpt-6-sol` and
`gpt-6.1-sol` each refused it with the same message for their own name. With `none`, `gpt-6-sol` took it and
returned a tool call, and `gpt-6.1-sol` refused `none` with 400, "Unsupported value: 'reasoning_effort' does
not support 'none' with this model. Supported values are: 'low', 'medium', 'high', and 'xhigh'.". A chat
completion without a tool answered 200 for `gpt-6-sol`, whole and streamed with `stream_options.include_usage`.
A request to `/responses` that offered the same function tool, with `store` `false`, completed for both
models. Through this program, `bravebot -p` on `openai/gpt-6-sol` and on `openai/gpt-6.1-sol` ended with HTTP
400 at `/chat/completions`, and ended with a reply and exit status 0 for both when the entry named
`@ai-sdk/openai`. A turn that asked for the word in a file, which the model read with a tool call, ended with
that word and exit status 0 for `gpt-6-sol`, `gpt-6.1-sol` and `gpt-4.1` at an `openai` entry that names no SDK,
and ended with HTTP 400 for `gpt-6-sol` where the entry named `@ai-sdk/openai-compatible`. Each was run once.
Sending the request again without the level, as a refusal of a level is answered
([BACKEND-22](#BACKEND-22)), does not get past the refusal for the tool, since no level was sent. Nothing has
been observed at `api.openai.com` in this protocol of cached tokens, a reasoning summary, a picture, a
document, a reply stopped at its ceiling or a turn of several rounds. No service has been seen to send
`response.refusal.delta`, `response.refusal.done`, a content part event with a part of type `refusal` or a message
item with a part of type `refusal`; those names are read from the protocol's published description. The
media types a document crosses for, `application/pdf`, are read the same way and not from a call this
program made against a reachable credential.

**Built:** the protocol for an entry that names `@ai-sdk/openai`, or a model under one that names it
where the entry names none or another SDK, in `bravebot-aichat` beside the Anthropic and Gemini
clients: the request, the events, calls and their results, usage, the level, the three endings of a
stream, the refusals, including a refusal content part, and a document attachment
([#3121](https://github.com/brave/bravebot/issues/3121)), reached at the entry's `/responses` route
with its key as a bearer token.

**Not built:** a run's `--output-schema`, which the request does not carry, and
[IMPORT-3](import.md#IMPORT-3) still leaves an `openai` entry that names `@ai-sdk/openai`, and does
not read `npm` on a model.

**Why.** The service decides the protocol, so the same JSON serves the ChatGPT account and a gateway that
takes it, and the account's frame is that JSON encoded at the last step, so there is no second body to drift. `store` is `false` because a
request that asks a service to keep a conversation puts the conversation somewhere this program cannot delete
it from, and because the session already holds all of it. The stream is always asked for because the host that
serves the subscription refuses a request that is not, and a reply read as events is read the same way whoever
asked. The reply is assembled from items because a final event with an empty list is a reply with nothing in
it to any reader that trusts it. The text on either side of a call item or a reasoning item is on
separate paragraphs as [BACKEND-57](#BACKEND-57) says, and text with no item between stays joined.
A reasoning item is left out because the one a reply carries is an opaque
value that only the service reads, a conversation of rounds would send it again every round, and the
service answers the same request without it. This program adds no sampling field because it has no value to choose,
and the ChatGPT host refuses `temperature`, so a field added for every service would fail on the one this
clause was written for.

`verified-by: bravebot_config::provider::an_entry_naming_the_openai_sdk_is_reached_through_the_responses_api`
`verified-by: bravebot_config::provider::a_model_naming_ai_sdk_openai_under_an_entry_that_names_none_sends_to_responses`
`verified-by: bravebot_config::provider::a_model_naming_ai_sdk_openai_compatible_overrides_an_entrys_ai_sdk_openai_to_chat_completions`
`verified-by: bravebot_config::provider::a_model_naming_ai_sdk_openai_compatible_under_an_entry_naming_ai_sdk_openai_sends_to_chat_completions`
`verified-by: bravebot_agent::backend::a_request_reaches_the_route_its_models_own_protocol_states`
`verified-by: bravebot_config::provider::an_openai_entry_is_reached_in_the_responses_protocol_at_openais_own_api_only`
`verified-by: bravebot_aichat::responses::protocol::a_request_is_the_body_this_api_states`
`verified-by: bravebot_aichat::responses::protocol::a_leading_developer_message_replaces_instructions_and_nothing_else`
`verified-by: bravebot_aichat::responses::an_entry_that_states_developer_instructions_sends_the_prompt_as_input`
`verified-by: bravebot_aichat::responses::a_models_own_developer_instructions_outranks_its_entrys`
`verified-by: bravebot_aichat::responses::conversation_text_cannot_select_the_developer_shape`
`verified-by: bravebot_config::provider::developer_instructions_is_read_from_the_config_and_never_sent_on`
`verified-by: bravebot_aichat::responses::protocol::a_listed_code_reported_on_the_stream_is_a_refusal_and_no_other_failure`
`verified-by: bravebot_aichat::responses::protocol::a_call_and_its_result_are_items_beside_the_messages`
`verified-by: bravebot_aichat::responses::protocol::a_request_offering_no_tools_sends_no_tool_fields_and_its_calls_as_text`
`verified-by: bravebot_aichat::responses::protocol::reasoning_is_the_level_and_a_summary_only_where_a_level_was_given`
`verified-by: bravebot_aichat::responses::protocol::a_picture_crosses_as_a_data_uri_and_a_document_crosses_as_an_input_file`
`verified-by: bravebot_aichat::responses::protocol::a_document_of_a_type_this_api_does_not_take_is_dropped`
`verified-by: bravebot_aichat::responses::protocol::a_note_after_the_line_a_person_typed_is_a_part_on_a_new_paragraph`
`verified-by: bravebot_aichat::responses::protocol::the_events_that_carry_a_reply_decode`
`verified-by: bravebot_aichat::responses::protocol::a_stream_ends_in_one_of_three_events_and_reports_usage`
`verified-by: bravebot_aichat::responses::protocol::a_reported_failure_is_one_of_a_closed_set_and_never_named_by_the_service`
`verified-by: bravebot_aichat::responses::protocol::an_unknown_event_is_ignored_and_a_known_one_in_a_wrong_shape_is_not`
`verified-by: bravebot_aichat::responses::protocol::a_call_with_no_arguments_written_is_an_empty_object`
`verified-by: bravebot_aichat::client::a_responses_request_is_streamed_kept_nowhere_and_carries_its_key_as_a_bearer_only`
`verified-by: bravebot_aichat::client::a_responses_reply_is_read_from_its_events_and_its_cost_from_the_final_one`
`verified-by: bravebot_aichat::client::a_responses_reasoning_summary_reaches_progress_and_never_the_reply`
`verified-by: bravebot_aichat::client::a_responses_call_is_taken_from_its_item_and_named_while_it_is_written`
`verified-by: bravebot_aichat::responses::streamed_text_either_side_of_a_call_or_reasoning_is_two_paragraphs`
`verified-by: bravebot_aichat::client::a_responses_stream_that_stops_short_is_asked_again_and_hands_on_no_unfinished_call`
`verified-by: bravebot_aichat::client::an_incomplete_responses_reply_keeps_its_words_and_not_its_call`
`verified-by: bravebot_aichat::client::a_failed_responses_reply_is_named_from_a_closed_set_and_asked_again_only_where_it_could_pass`
`verified-by: bravebot_aichat::client::an_unlisted_failure_in_a_responses_stream_is_written_once_and_not_asked_for_again`
`verified-by: bravebot_aichat::client::a_level_a_responses_service_refuses_costs_the_field_and_not_the_turn`
`verified-by: bravebot_aichat::client::a_models_options_reach_the_responses_body_and_cannot_overwrite_what_the_turn_built`
`verified-by: bravebot_aichat::responses::options_and_a_variant_cannot_switch_on_the_services_web_retrieval`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_switch_on_retrieval_in_the_responses_body`
`verified-by: bravebot_aichat::client::a_refused_responses_request_does_not_repeat_the_key`
`verified-by: bravebot_aichat::client::a_responses_call_is_named_before_its_arguments_arrive_and_they_are_never_charged`
`verified-by: bravebot_aichat::client::a_final_responses_event_in_a_shape_this_cannot_read_is_not_asked_for_again`
`verified-by: bravebot_aichat::client::a_responses_reply_stopped_for_its_content_is_a_refusal_and_not_a_ceiling`
`verified-by: bravebot_aichat::client::a_responses_refusal_part_is_a_refusal_and_its_words_reach_nothing`
`verified-by: bravebot_aichat::client::a_responses_refusal_beside_a_call_hands_on_no_call_and_one_cut_short_is_asked_again`
`verified-by: bravebot_aichat::responses::protocol::a_refusal_part_decodes_to_an_event_that_carries_no_words`
`verified-by: bravebot_aichat::client::an_account_body_is_encoded_whatever_its_size`
`verified-by: bravebot_aichat::client::a_gateways_body_is_plain_json_with_no_content_encoding`
`verified-by: bravebot_agent::backend::a_request_reaches_the_route_and_header_its_providers_protocol_states`
`verified-by: bravebot_agent::backend::a_header_the_block_asked_for_reaches_the_request_whichever_protocol_it_answers_in`

<a id="BACKEND-62"></a>
### BACKEND-62: a `baseURL` or an endpoint that writes a port which cannot be read is refused where it is read, and the refusal names the port

A port is read from the authority of a url as ASCII digits, at least one, that fit a `u16`. After the
host, a `:` followed by anything else (nothing, letters, a sign, a value above 65535, a second `:`)
is a port that cannot be read. A client given such a url connects to the scheme's default port, which
is not the socket the url spells, and a request sent there carries no credential
([SERVERS-11](mcp-servers.md#SERVERS-11)). The rule is the one a declared MCP url is held to, read by
one function, so the readers cannot disagree.

A `provider` entry whose `options.baseURL` writes such a port is not a gateway. It is left out of the
entries that stand, and `bravebot doctor` names it by its id and by the text written where the port
belongs, empty where nothing follows the `:`. The rest of the url is never shown, since it may state
credentials. Entries that state a readable port, or none, are unaffected by another entry's refusal.
An `amazon-bedrock` entry whose `options.endpoint` (or `options.baseURL` where it has no `endpoint`)
writes such a port, or the port `0`, is refused by the same reading and is not an account. `doctor`
names it by the sentence for an endpoint with no readable host or port ([BACKEND-78](#BACKEND-78)),
which does not print the text written.
A `BRAVE_AI_CHAT_ENDPOINT` that writes such a port fails the configuration with an error that names
the text written there, as a missing scheme fails it.

The other readers of a url are unchanged. `BRAVE_AI_CHAT_PREMIUM_ENDPOINT` is not used when it is
malformed, the host compiled in standing in its place ([PREM-11](premium-credentials.md#PREM-11)), which this
clause leaves as it is, and the constants for the ChatGPT account and xAI state
their own ports. A block imported from `opencode.json` is written into the settings file as it
stands, so the rule applies when that file is read.

**Built:** `bravebot_config::provider::host_and_port`, which `remote` in `mcp.rs` and the two readers
above call, and `endpoint_authority` in `bedrock.rs` for the `endpoint` of an `amazon-bedrock` entry
([BACKEND-78](#BACKEND-78), which names that entry's refusal by its own `doctor` sentence); `Provider::refused`, `Settings::providers_refused` and the `doctor` line;
`ConfigError::UnreadablePort`.

**Not built:** a refusal shown anywhere but `bravebot doctor` and the error the configuration returns.

**Why.** A url that names a socket other than the one the client connects to is a request to a place
the person did not write, and with the credential dropped as a move it fails as an authentication error that
says nothing about the port. Refusing where the url is read puts the fault on the line the person wrote.

`verified-by: bravebot_config::provider::a_base_url_whose_port_cannot_be_read_is_refused_naming_the_port`
`verified-by: bravebot_config::provider::a_refused_base_url_leaves_the_other_entries_standing`
`verified-by: bravebot_config::provider::a_port_is_read_as_a_declared_mcp_url_reads_it`
`verified-by: bravebot_config::lib::an_endpoint_whose_port_cannot_be_read_is_rejected_naming_the_port`
`verified-by: bravebot_cli::doctor::a_gateway_dropped_for_its_port_is_reported_with_its_id_and_the_port_and_not_the_url`
`verified-by: bravebot_cli::running::doctor_names_a_provider_left_out_for_its_port_without_the_rest_of_its_url`

<a id="BACKEND-63"></a>
### BACKEND-63: a Bedrock model that refused the ask to show thinking is not asked again for thirty days

Where a streamed request to a Bedrock model was refused for carrying the ask to show thinking
([BACKEND-46](#BACKEND-46)) and the same request without it was answered, the model's name is kept
with the time of the finding in `bedrock-refusals.json` in the state directory, under the key
`adaptive_thinking_shown`. The first streamed request to that model in a later session leaves the
ask out, as a request after the finding in the same session does. The file may also hold the key
`thinking_shown`, which is not read, so an entry under it keeps no model off the ask, and the rest of
the file is read as usual. The next write drops it.

An entry is believed while it is less than thirty days from now, in either direction. After that the
model is asked again, and a model that refuses again is kept again from that time. A stamp far in the
future, from a clock set wrong or a file edited by hand, is believed for no longer than one in the
past. The file names at most sixty-four models, and a write drops the oldest past that and every
entry no longer believed. Entries are by the name the request goes out under, so what one model
refused says nothing about another.

Nothing but the name and the time is kept, and nothing a service sent: the finding is made from
statuses alone. The file is read the first time a model is used in a process and written once, when
the process has found the model to refuse the ask. A file that is missing, larger than 64 KiB, not a
regular file, or not this shape holds nothing, and the next finding replaces it. No state directory,
or a write that fails, leaves the model to be asked as it was before this. The level, the caching and
the other concessions [BACKEND-22](#BACKEND-22) describes are not kept, and each process learns them
again.

An incognito session reads the file and writes nothing ([INCOG-5](incognito.md#INCOG-5)). The file is
written readable by its user only, like the rest of the directory ([STATE-1](state-directory.md#STATE-1)).

**Built:** `bravebot_agent::bedrock_refusals` (`Store`, `around`), which brackets a streamed request in
`Backend::complete_streaming`; `bravebot_bedrock::known_to_refuse_showing_thinking`.

**Not built:** keeping any other concession, and a way to forget one entry short of deleting the file
or waiting out the period.

**Why.** An inference-profile ARN does not name the model behind it, so a model is told from another
only by asking. Measured on Bedrock on 2026-12-02: Claude Opus 5.5 and Claude Sonnet 5.5 take
`thinking: {"type": "adaptive", "display": "summarized"}`, and Claude Haiku 4.5 answers 400
`adaptive thinking is not supported on this model`. Sonnet 5.5 refuses a `thinking` field that
carries only a display, 400 `thinking.type: Field required`, and takes the adaptive one, so a
refusal of a display-only field is not a reason to withhold this ask: believed, it would keep Sonnet
off the ask for up to thirty days, and Sonnet then sends nothing while it thinks, 88 seconds in one
measured request. That is why the key is `adaptive_thinking_shown` and `thinking_shown` is not read. A refusal kept only for the process is paid for
again in every new process, as a refused request at the start of the session and a diagnostic log for a
one-shot run that otherwise worked. Thirty days bounds how long a model that starts reading the ask
goes without it, which costs the silence BACKEND-46 describes only for a model that thinks before it
writes.

`verified-by: bravebot_agent::bedrock_refusals::a_refusal_kept_by_one_session_is_read_by_the_next_for_that_model_only`
`verified-by: bravebot_agent::bedrock_refusals::a_refusal_is_believed_for_thirty_days_and_not_after`
`verified-by: bravebot_agent::bedrock_refusals::a_stamp_in_the_future_is_believed_for_the_period_and_no_longer`
`verified-by: bravebot_agent::bedrock_refusals::a_file_that_is_not_this_record_holds_nothing_and_is_replaced_by_the_next_finding`
`verified-by: bravebot_agent::bedrock_refusals::an_entry_under_thinking_shown_keeps_no_model_off_the_adaptive_ask`
`verified-by: bravebot_agent::bedrock_refusals::the_file_keeps_the_newest_sixty_four_models_and_none_that_expired`
`verified-by: bravebot_bedrock::lib::a_model_an_earlier_session_found_refusing_the_ask_is_not_sent_it`
`verified-by: bravebot_agent::bedrock_refusals::what_an_earlier_session_kept_is_put_back_before_the_request_and_not_written_again`
`verified-by: bravebot_agent::bedrock_refusals::what_the_request_found_is_kept_after_it_and_once_for_the_model`
`verified-by: bravebot_agent::bedrock_refusals::a_request_that_found_nothing_keeps_nothing_and_returns_its_result`
`verified-by: bravebot_agent::bedrock_refusals::with_no_directory_the_request_runs_and_a_later_request_still_keeps_the_finding`
`verified-by: bravebot_agent::bedrock_refusals::a_streamed_request_puts_back_what_was_kept_and_keeps_what_was_found`
`verified-by: bravebot_agent::incognito::no_bedrock_refusal_is_written_down`
`verified-by: bravebot_agent::incognito::a_bedrock_refusal_an_earlier_session_kept_is_still_honoured`

<a id="BACKEND-64"></a>
### BACKEND-64: a start waits on no service, a lookup for one model on the service that answers it, and a picker on the slowest service

Nothing here changes which models are offered or which service answers one. It bounds how long a
person waits on the services that say what is offered.

**A lookup for one model's row asks the service that answers that model.** The window a session
opens on, the window a one-shot run takes, the window of the model a `/agent` line names and the
check that a model reads structured output each need one row. They ask the service
[BACKEND-3](#BACKEND-3) says answers the model and no other: the gateway whose id a qualified name
begins with, or whose block lists a bare name; the ChatGPT or xAI account; or Brave's endpoint for a
name no other service claims. A model an AWS account serves asks no one, since its rows come from the
configuration. `Config::serves` is the one function that says which, and the router takes its answer
from it, so a lookup cannot leave out the service a turn on that model goes to. A picker is not a
lookup for one model and asks every service.

**A roster asks its services at once.** The gateways whose blocks name no models, Brave's endpoint and
the two accounts are asked together, and a person waits for the slowest of them and not for all of
them in turn. The rows are offered in the order [BACKEND-4](#BACKEND-4) gives, and the sentences about
a listing that could not be read are said in the order [BACKEND-19](#BACKEND-19) gives, whichever
service answered first.

**A request for a roster is given up on in seconds.** Resolving takes at most 3 seconds, connecting 5,
sending 5, the reply to begin and then to finish 10 each, and a gap in the reply 5, where a model's
reply is allowed minutes. A service that does not answer in that time is a listing that could not be
read, and is said as [BACKEND-19](#BACKEND-19) says.

**The window of the model a session opened on does not hold the first frame.** It is asked for on a
thread of its own when the session is begun, and adopted, with no note, on the pass of the loop it
arrives. The note that the budget moved is left for a model a person picks. A turn or a manifest
run sent before it has arrived waits for it, for as long as a request for a roster may take, so that
no turn is sized against the default budget for want of a lookup that was on its way. A turn waits
for a lookup once: one it has waited out stays for the loop to take when it arrives, and the next
turn does not wait for it again. A lookup about a model that is no longer the one in force is dropped
before anything waits for it, because the pick that replaced that model brought a window of its own
([BACKEND-7](#BACKEND-7)). A one-shot run has no frame and takes its one lookup before it begins.

**The window a listing last reported for a model is kept, and read before the listing above is
asked again.** Once a listing names the window of the model a session opens on, the figure is kept
with the time it was found in `model-windows.json` in the state directory, under the model's own
name. The file holds that figure, that time and nothing else: no byte of what a service sent beyond
the window itself. A later start on that model reads the kept figure before the listing is asked
again and compacts against it from the first frame, rather than the default, for as long as it is
less than thirty days old in either direction, the period [BACKEND-63](#BACKEND-63) already keeps a
Bedrock refusal for and the same reasoning: a figure unconfirmed for a month is more likely to be
stale than one confirmed yesterday. Past that the entry is treated as absent and the default stands
in until the listing answers. A window set by hand (`BRAVEBOT_CONTEXT_BUDGET`) outranks a kept
one exactly as it already outranks the listing's own figure ([BACKEND-14](#BACKEND-14)): the kept
figure and the listing's answer are both adopted through the one function that is a no-op where a
budget was set by hand, so the kept window is a fallback for neither a settings figure nor a fresh
listing being available yet and never one that overrides either. The listing's own answer, once it
arrives, replaces what was kept and is written in its place, whether or not the figure changed; a
listing that answers with no window leaves what was kept as it was, to expire on its own rather than
a single quiet listing erasing a figure other requests still confirm. An incognito session reads the
kept window exactly as it reads everything but the one answer [INCOG-5](incognito.md#INCOG-5)
names, and writes none, the same as the kept refusal of BACKEND-63.

**A picker's rows arrive as each service answers, not once every service has.** The terminal and the
window still ask every service at once, as the paragraph above does, but no longer hold a service's
rows back until the slowest one has answered too: each is handed to the picker, or announced to the
window, the moment its own request returns. A service that needs no request, Bedrock's tiers, a
gateway whose block names its models, or one whose credential nothing holds, is handed over before
any request goes out, since there is nothing to wait for.

The rows still arrive in the order [BACKEND-4](#BACKEND-4) gives them, since each service's rows are
kept by the position that order gives it and only put together in that order: a service earlier in
the configuration that answers later still lands above one answered sooner, moving rows already
drawn down the list rather than being appended after them. The terminal's cursor and the row it
highlights stay on the same model through that move: it is found again by the key it answers to once
the new rows are in, the way narrowing or widening a typed search already keeps the cursor on its
model rather than its index. The sentence that a service's rows could not be read is said the same
way, as that service settles, in the place [BACKEND-19](#BACKEND-19) gives it. What has been typed
still narrows the rows that have arrived, and Enter still waits for every service to have answered
before it takes a row, as it already refuses one in a section folded away. A second press on a model
([MOUSE-15](mouse.md#MOUSE-15)) waits the same way: it moves the cursor to the model pressed, as a
first press does, but does not take it until every service has.

Until a key or the mouse puts the cursor on a row itself, each arrival opens the cursor on the model
a prompt file named or the one in use, where either has now joined the rows: the service naming it
often answers after the configured rows a settings file names, Bedrock's tiers or a named gateway's
block, which otherwise would have left the cursor on one of those instead. Where neither is among the
rows yet, or once a key or the mouse has moved the cursor, it stays on the model it was already on,
by key and not by the first row, the same guarantee a row inserting above it already has.

The window announces a `models.list.update` event for each service's rows as they arrive, naming the
`models.list` request they belong to, and a last one saying every service has answered. Its answer to
`models.list` itself is unchanged: the event is additive, and a window that reads only the answer sees
the same list it always has.

**Built:** `bravebot_config::Config::{serves, roster_scope_for_a_turn}` and `RosterScope`;
`bravebot_aichat::roster::ask`, which decides which gateways and whether Brave are asked, makes each
request through `bravebot_aichat::models::{concurrently, listing_egress}` and gives the entries back in
the configuration's order, and which the roster of the terminal (`bravebot_tui::app::models::roster`) and
of the window (`bravebot_ui_bridge::models::roster`) both take their answers from; the listings of the
two accounts (`bravebot_agent::chatgpt::account_models` and `bravebot_agent::xai::account_models`), which
ask through the same egress; `ask_for_the_budget_of_the_model_in_force` and `adopt_the_awaited_budget`
in the terminal; `bravebot_agent::model_windows::Store`, read by `kept_window_of` and written by
`keep_window`, both in the terminal around those two functions.

A picker's rows arriving as each service answers is `bravebot_aichat::models::concurrently_streaming`,
called by `bravebot_aichat::roster::ask_streaming`, which settles each entry at the position
`Settled` gives it and Brave at the slot the caller names; `CHATGPT_SLOT`, `XAI_SLOT` and
`BRAVE_SLOT` are the slots the terminal and the window give the accounts and Brave so they sort after
every entry regardless of how many the configuration names. The terminal's picker takes what arrives through `bravebot_tui::model_prompt::Listed`, which the
background asker `bravebot_tui::app::models::roster_streaming` sends as each service settles, and
folds it in with `Picker::settle` and `Picker::grow`. The window announces it with
`bravebot_ui_bridge::models::roster_streaming`, through the `Emitter` every other announced event in
that crate goes through.

**Not built:** a roster kept from one opening of the picker to the next, so the picker still waits for
its slowest service each time it opens. The window of the model a session opened on is still looked
up on every start, and a first start on a model, or one whose kept window has expired, still opens on
the default for as long as the lookup takes.

**Why.** Each service that says what is offered is a network request, and a person waits on all of
them. Measured on 2026-10-28 against stand-in gateways on this machine, with six gateways that name no
models and four of them taking 0.5 s to answer, asking them one after the next takes 2.3 s for a start
to draw and 2.3 s for `/model`, the sum of their latencies. Asking them at once takes 0.54 s for
`/model`, the slowest gateway's 0.5 s, and a start on a model served by one gateway draws in 0.01 s
because it asks only that one. A gateway that takes the connection and never answers holds a request
for as long as a reply is allowed, 600 seconds unless the request states a bound. The model names the
service ([BACKEND-3](#BACKEND-3)), so a lookup about one model has no use for the rosters of the
others. A session that already knows the window from an earlier one does not need to guess at the
default for however long the lookup above takes, which is the same gain BACKEND-63 banks for a
Bedrock refusal and for the same reason: a figure a service stated before is a better fallback than
one that was never true of any service, and is wrong in the direction that costs a summary sooner
rather than the direction that removes compaction altogether.

`verified-by: bravebot_config::lib::a_roster_for_a_model_asks_the_service_that_answers_it_and_no_other`
`verified-by: bravebot_tui::app::tests::backends_models::a_lookup_for_one_models_row_asks_only_the_gateway_that_serves_it`
`verified-by: bravebot_tui::app::tests::backends_models::a_lookup_asks_brave_only_for_a_model_brave_answers`
`verified-by: bravebot_ui_bridge::models::a_turn_in_the_window_asks_only_the_gateway_that_serves_its_model`
`verified-by: bravebot_aichat::models::the_asks_of_a_roster_are_in_flight_together_and_answered_in_the_order_given`
`verified-by: bravebot_aichat::models::a_panic_in_an_ask_is_raised_to_the_caller`
`verified-by: bravebot_tui::app::tests::backends_models::the_picker_asks_every_gateway_at_once_and_lists_them_in_the_configurations_order`
`verified-by: bravebot_ui_bridge::models::the_window_asks_every_gateway_at_once_and_lists_them_in_the_configurations_order`
`verified-by: bravebot_aichat::models::a_request_for_a_roster_is_given_up_on_in_seconds_and_not_minutes`
`verified-by: bravebot_aichat::roster::a_roster_gives_up_on_a_gateway_that_takes_the_connection_and_never_answers`
`verified-by: bravebot_aichat::roster::the_entries_are_in_the_configurations_order_and_each_kind_of_gateway_is_told_apart`
`verified-by: bravebot_aichat::roster::a_key_file_that_gives_no_key_sends_no_credential_and_shows_no_key_text`
`verified-by: bravebot_cli::window_lookup::a_session_draws_while_its_window_is_asked_for_and_takes_it_when_it_comes`
`verified-by: bravebot_cli::window_lookup::a_turn_sent_before_the_window_arrives_waits_for_it`
`verified-by: bravebot_tui::app::tests::backends_models::asking_for_the_window_at_start_adopts_it_only_when_the_answer_is_taken`
`verified-by: bravebot_tui::app::tests::backends_models::a_start_adopts_an_advertised_window_without_a_note_and_a_pick_says_it`
`verified-by: bravebot_tui::app::tests::backends_models::a_pass_of_the_loop_takes_an_arrived_window_once_and_does_not_wait_for_one_that_has_not`
`verified-by: bravebot_tui::app::tests::backends_models::a_lookup_about_a_model_that_is_no_longer_in_force_is_dropped_and_not_waited_for`
`verified-by: bravebot_tui::app::tests::backends_models::a_turn_waits_for_a_lookup_once_and_the_loop_still_takes_its_late_answer`
`verified-by: bravebot_tui::app::tests::backends_models::a_turn_waits_for_the_window_it_is_sized_against_for_a_bounded_time`
`verified-by: bravebot_agent::model_windows::a_window_kept_by_one_session_is_read_by_the_next_for_that_model_only`
`verified-by: bravebot_agent::model_windows::a_window_is_believed_for_thirty_days_and_not_after`
`verified-by: bravebot_agent::model_windows::a_stamp_in_the_future_is_believed_for_the_period_and_no_longer`
`verified-by: bravebot_agent::model_windows::a_window_of_zero_is_not_kept`
`verified-by: bravebot_agent::model_windows::a_file_that_is_not_this_record_holds_nothing_and_is_replaced_by_the_next_finding`
`verified-by: bravebot_agent::model_windows::the_file_keeps_the_newest_sixty_four_models_and_none_that_expired`
`verified-by: bravebot_agent::model_windows::the_file_holds_only_the_documented_fields`
`verified-by: bravebot_cli::window_lookup::a_fresh_kept_window_is_used_while_the_listing_is_asked_again`
`verified-by: bravebot_cli::window_lookup::a_kept_window_older_than_thirty_days_is_not_used`
`verified-by: bravebot_cli::window_lookup::a_listing_with_no_window_leaves_the_kept_entry_as_it_was`
`verified-by: bravebot_cli::window_lookup::a_budget_set_by_hand_outranks_a_fresher_kept_window`
`verified-by: bravebot_cli::window_lookup::an_incognito_session_reads_a_window_an_earlier_session_kept`
`verified-by: bravebot_cli::window_lookup::an_incognito_session_writes_no_kept_window`
`verified-by: bravebot_aichat::roster::a_slow_gateways_settling_does_not_hold_back_a_fast_ones`
`verified-by: bravebot_aichat::roster::an_entry_needing_no_request_settles_before_any_asked_gateway_does`
`verified-by: bravebot_tui::model_prompt::the_cursor_stays_on_the_model_it_was_on_when_a_later_services_rows_insert_above_it`
`verified-by: bravebot_tui::model_prompt::the_cursor_finds_the_model_in_use_in_a_later_arrival_when_an_earlier_one_did_not_carry_it`
`verified-by: bravebot_tui::model_prompt::the_cursor_stays_on_its_model_when_a_later_arrival_lands_above_it_and_carries_neither_name`
`verified-by: bravebot_tui::model_prompt::enter_and_a_double_click_take_nothing_while_a_service_has_not_yet_answered`
`verified-by: bravebot_tui::model_prompt::a_fast_services_rows_are_drawn_while_a_slower_one_is_still_awaited`
`verified-by: bravebot_tui::model_prompt::a_services_rows_land_above_an_earlier_arrival_that_a_later_slot_answered`
`verified-by: bravebot_tui::app::tests::backends_models::the_picker_shows_a_fast_gateways_rows_before_a_slower_one_answers`
`verified-by: bravebot_ui_bridge::models::the_models_list_announces_each_gateways_rows_as_it_answers`

<a id="BACKEND-65"></a>
### BACKEND-65: a Vertex AI project with no key is signed in by a Google sign-in held by bravebot, or by the Google Cloud CLI

Where a request goes to a `google-vertex` service that a project builds ([BACKEND-49](#BACKEND-49)), at
a Google Vertex host over `https`, and no key resolves ([BACKEND-50](#BACKEND-50)) and the block states no
`authorization` header, bravebot sends an access token as `authorization: Bearer <token>`. Where a
Google sign-in of bravebot's own is held, which `bravebot auth login google` stores with an OAuth
client the person gave (the Google sign-in spec, [google-sign-in.md](google-sign-in.md)), the token is
that sign-in's access token, renewed with its refresh token before it expires, and the CLI is not
asked. Where none is held, bravebot asks the Google Cloud CLI for a token with
`gcloud auth application-default print-access-token`. The file decides which: a sign-in file that is
there and cannot be read ends the request naming the sign-in and does not fall back to the CLI, since
that would hide a damaged file behind another account. No byte of a token takes part in the choice.
The held sign-in's token goes only where the CLI's would: the host test above is the same, so an entry
whose `baseURL` is not a Google Vertex host, or that carries its own `authorization` header, is never
sent it.
A key resolves from a variable the block's `env` names, from a key stored for the block's id, from the
file `options.keyFile` names, or from `options.apiKey`, in that order ([BACKEND-16](#BACKEND-16)). A
key file that gives no key is no key resolving here, as an unset variable is, so the CLI token is used
and the request is not refused as [BACKEND-16](#BACKEND-16) refuses it for other gateways.
A key that resolves is sent as [BACKEND-51](#BACKEND-51) says and the program is not started. Express
mode, and an entry whose `baseURL` is not a Google Vertex host, are never sent a token.

The environment names the service by `GOOGLE_CLOUD_PROJECT` alone ([BACKEND-50](#BACKEND-50)). The
program is `gcloud`, found on `PATH` without the directories a stage may write, started with fixed arguments and
this agent's own credentials taken off its environment, and no value from a settings file, a model or the
workspace reaches it ([BACKEND-1](#BACKEND-1), [SANDBOX-30](sandboxing.md#SANDBOX-30)). It is not named by
a file.

The start is a checked start ([SANDBOX-30](sandboxing.md#SANDBOX-30)): it removes the generic names that
clause lists, and the names in the `gcloud` table of that clause, which is the one list of them and includes `APPDATA` and `COMSPEC` on Windows. The CLI's launcher and auth code read variables that name code it then runs, or that change what the
interpreter it starts runs. The bullets below say how the names of the table other than `APPDATA` and `COMSPEC` are judged. Each is taken off the environment the program is started with unless its
value is an absolute path outside every directory a stage may write, with links followed, that exists, and
is a regular file for a variable that names a file:

- `CLOUDSDK_PYTHON`, the interpreter its launcher executes, given as a bare name is kept, since the
  program's `PATH` leaves those directories out. `BROWSER`, the command `gcloud auth login` opens a page
  with, is judged the same way.
- `CLOUDSDK_CONFIG`, whose `virtenv/bin/activate` the launcher sources when it has no interpreter of
  its own, `PYTHONHOME`, `PYTHONUSERBASE` and `PYTHONPYCACHEPREFIX` name a directory.
- `PYTHONPATH` is a list of directories split on the platform's path separator. It is kept only when
  it has an entry and every entry passes, so one empty, relative, missing or stage-writable entry
  takes the whole variable off.
- `GOOGLE_APPLICATION_CREDENTIALS`, `CLOUDSDK_CONTEXT_AWARE_CERTIFICATE_CONFIG_FILE_PATH`,
  `CLOUDSDK_CONTEXT_AWARE_AUTO_DISCOVERY_FILE_PATH` and `OPENSSL_CONF` name a file. A credential
  file of type `external_account` names a command to run and a file to read and send to a host it
  names, so one a stage can write is taken off.
- `CLOUDSDK_CORE_CUSTOM_CA_CERTS_FILE`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE` and `SSL_CERT_FILE` name a
  file, and `SSL_CERT_DIR` names a directory. They run nothing, but the certificate authority they name is
  the one the CLI trusts for the requests that carry the person's credential, so one a stage can write is
  taken off.
- `CLOUDSDK_PYTHON_ARGS` holds options for the interpreter, such as `-c <code>`, and is always taken off.

A relative path, and a path to something that does not exist, are taken off. The selector pass changes no
variable that neither the table nor the generic names list names; the start may still set `PYTHONNOUSERSITE=1`
after that pass ([SANDBOX-30](sandboxing.md#SANDBOX-30)). A person whose credential file or interpreter lives in a directory a
stage may write has it taken off, and `gcloud` then signs in as it would with none set.

The sign-in is asked for before work starts, and only for a model this service answers
([BACKEND-9](#BACKEND-9)): where no sign-in of bravebot's own is held and the CLI gives no token,
`gcloud auth application-default login` is run and each line it writes is shown as it arrives. A person can run
a sign-in by typing `bravebot auth login google` ([BACKEND-74](#BACKEND-74)). Where none is held, a CLI that is
missing, or that gives no token, ends the request before anything is sent, naming
`gcloud auth application-default login`, and the output it printed is not quoted. Where one is held, a renewal
that fails ends the request with a fixed sentence chosen from the step and the class of the status, which names
`bravebot auth login google` where signing in again is the remedy, and quotes nothing Google wrote. The token is
in no trace, no error and no session record.

**Why.** An organisation can disallow API keys for a project, and a person who is signed in with `gcloud`
has no key to give. The CLI resolves the credential file, impersonation and refresh, which are Google's to
change, and the token is a bearer at the host the project and location build, which is a destination
somebody reviewed ([routing.md](routing.md)). A `baseURL` that names a proxy would send the person's
Google sign-in to a host the program did not compile in, so it is sent a key or nothing.

No answer is kept, where [BACKEND-10](#BACKEND-10) keeps one until near its expiry: the command
states no expiry, and an answer without one is not kept. A token is asked for with each request and the
check before a turn is one more run of the program.

`verified-by: bravebot_config::provider::only_a_project_reached_at_a_google_vertex_host_takes_the_google_cloud_token`
`verified-by: bravebot_config::provider::a_key_or_an_authorization_header_of_the_blocks_own_leaves_no_need_for_a_token`
`verified-by: bravebot_config::provider::a_vertex_key_file_gives_the_key_or_leaves_the_google_cloud_token_in_use`
`verified-by: bravebot_config::lib::a_project_alone_names_the_service_the_google_cloud_cli_signs_in`
`verified-by: bravebot_aichat::lib::a_google_vertex_access_token_is_sent_as_a_bearer_and_not_in_the_key_header`
`verified-by: bravebot_agent::backend::a_vertex_project_with_no_key_is_sent_the_token_the_cli_gives`
`verified-by: bravebot_agent::backend::a_vertex_project_with_a_key_never_asks_the_cli`
`verified-by: bravebot_agent::backend::a_refusal_by_the_cli_ends_the_request_naming_the_cli`
`verified-by: bravebot_agent::backend::only_a_vertex_project_at_a_google_host_with_no_other_credential_is_given_the_cli_token`
`verified-by: bravebot_agent::backend::the_cli_sign_in_is_due_only_for_a_vertex_project_with_no_key`
`verified-by: bravebot_cli::doctor::a_vertex_project_with_no_key_is_reported_as_signed_in_by_the_google_cloud_cli`
`verified-by: bravebot_agent::accounts::google_vertex_stands_as_its_key_is_found`
`verified-by: bravebot_agent::gcloud::the_token_is_asked_for_with_the_application_default_credentials_command`
`verified-by: bravebot_agent::gcloud::the_program_is_given_the_application_default_credentials_arguments`
`verified-by: bravebot_agent::gcloud::a_token_the_cli_prints_is_returned_without_its_newline`
`verified-by: bravebot_agent::gcloud::a_refusal_reports_the_first_line_of_stderr_and_never_a_token_it_printed`
`verified-by: bravebot_agent::gcloud::a_reply_that_is_not_one_token_is_refused_and_not_quoted`
`verified-by: bravebot_agent::gcloud::a_gcloud_a_stage_may_write_is_not_the_one_run`
`verified-by: bravebot_agent::gcloud::an_interpreter_a_stage_may_write_is_not_the_one_gcloud_is_told_to_run`
`verified-by: bravebot_agent::gcloud::an_interpreter_with_no_directory_is_kept_and_a_relative_or_missing_one_is_not`
`verified-by: bravebot_agent::gcloud::a_config_directory_a_stage_may_write_is_not_the_one_gcloud_is_told_to_read`
`verified-by: bravebot_agent::gcloud::a_cloudsdk_value_that_selects_no_code_is_left_as_set`
`verified-by: bravebot_agent::gcloud::a_python_path_with_an_entry_a_stage_may_write_is_not_the_one_gcloud_imports_from`
`verified-by: bravebot_agent::gcloud::a_python_path_outside_every_directory_a_stage_may_write_still_reaches_gcloud`
`verified-by: bravebot_agent::gcloud::a_python_directory_a_stage_may_write_is_not_the_one_gcloud_is_told_to_load_from`
`verified-by: bravebot_agent::gcloud::a_python_directory_outside_every_directory_a_stage_may_write_still_reaches_gcloud`
`verified-by: bravebot_agent::gcloud::a_credential_or_certificate_file_a_stage_may_write_is_not_the_one_gcloud_is_told_to_read`
`verified-by: bravebot_agent::gcloud::a_credential_or_certificate_file_outside_every_directory_a_stage_may_write_still_reaches_gcloud`
`verified-by: bravebot_agent::gcloud::an_openssl_configuration_a_stage_may_write_is_not_the_one_gcloud_is_told_to_read`
`verified-by: bravebot_agent::gcloud::an_openssl_configuration_outside_every_directory_a_stage_may_write_still_reaches_gcloud`
`verified-by: bravebot_agent::gcloud::a_certificate_path_a_stage_may_write_is_not_the_one_gcloud_trusts`
`verified-by: bravebot_agent::gcloud::a_browser_a_stage_may_write_is_not_the_one_the_sign_in_opens`
`verified-by: bravebot_agent::gcloud::a_browser_outside_every_directory_a_stage_may_write_still_reaches_gcloud`
`verified-by: bravebot_agent::gcloud::python_options_are_not_passed_to_gcloud_whatever_they_hold`
`verified-by: bravebot_agent::gcloud::a_started_gcloud_has_the_generic_code_selectors_removed_as_well`
`verified-by: bravebot_agent::gcloud::the_sign_in_reports_each_line_the_cli_writes_and_its_failure`
`verified-by: bravebot_agent::google::a_stored_sign_in_is_used_and_the_cli_is_not_asked`
`verified-by: bravebot_agent::google::with_no_stored_sign_in_the_cli_is_asked_as_before`
`verified-by: bravebot_agent::google::an_unreadable_file_is_the_sign_ins_failure_and_no_source_is_asked`
`verified-by: bravebot_agent::google::the_file_decides_the_route_and_not_the_token`
`verified-by: bravebot_agent::google::each_failure_is_one_closed_value_and_the_remedy_names_the_command`
`verified-by: bravebot_agent::backend::the_held_google_token_goes_to_the_vertex_host_the_project_and_location_build`
`verified-by: bravebot_agent::backend::the_held_google_token_never_goes_to_another_host_or_past_a_header_of_the_entrys_own`
`verified-by: bravebot_cli::google_bearer::a_turn_takes_its_google_token_from_the_stored_sign_in_and_otherwise_from_the_cli`

<a id="BACKEND-74"></a>
### BACKEND-74: `auth login google` signs in with an OAuth client the person gives, or with the Google Cloud CLI, and records the project, and no key

`bravebot auth login google`, or the way picked by its number from `bravebot auth login`, signs a
person in to Gemini on Vertex AI and records the project a session then reaches. It signs in with an
OAuth client the person gives at the prompt (the Google sign-in spec,
[google-sign-in.md](google-sign-in.md)), or with the Google Cloud CLI where the person gives none and
the CLI is installed. It is a way of its own, separate from the key typed for `google-vertex`
([CLI-18](cli.md#CLI-18)), and it stores no key.

Every check that needs no answer is made before anything is asked, in this order, and each refusal starts no
program and writes nothing: an incognito session is refused with the failure status, because the
project is recorded in the person's settings ([INCOG-7](incognito.md#INCOG-7)); a machine-level layer that
names the gateways and does not name `google-vertex` is refused with the configuration status, because a
block recorded in the person's file would not be read; no terminal on standard input and standard error
is refused with the argument status, as is a word after the way; and no state directory to write is refused
with the failure status. A missing `gcloud` is not among them, since the CLI is only one of the two ways.

The OAuth client id is then asked for, at the terminal and nowhere else: no setting, environment variable,
model or workspace names a client, and the program ships none. The person creates a Desktop-type OAuth client
in their own Google Cloud project and types its id. Whether it is asked for depends on two facts about the
machine, and on nothing a reply, a page or a model said: whether `gcloud` is on the usable part of `PATH`, and
whether `google-account.json` is held. Where `gcloud` is on `PATH` and no file is held, no client is asked for
and the Google Cloud CLI sign-in below runs. Where `gcloud` is not on `PATH` and no file is held, the id is asked
first, and an empty id is refused with the failure status, saying that a client of the person's own or the CLI is
needed and that a key is the other route. Where a file is held, the client it was made under is said (its id, and
that the secret kept with it stays) and offered: an empty answer signs in again under it with no secret asked for,
and another id replaces it. A file that cannot be read has no client to offer, so the id is asked for and an empty
answer is refused. A person with `gcloud` on `PATH` and no file held therefore cannot reach the own-client sign-in
through this command. A client secret is asked for next, where an id was typed, with nothing drawn as
it is typed, and nothing typed means none. The end of the input at the id question ends the command successfully
having run nothing. An id or secret that is not one printable word of bounded length is refused with the
argument status before anything is started or recorded.

The project is asked for at the terminal where no block or variable configures `google-vertex`, whichever way
signs in. Nothing typed, or the end of the input, ends the command successfully having run nothing. The project
is held to the rule [BACKEND-49](#BACKEND-49) states, and one
that configures no service ends the command with the argument status before the sign-in starts. The
refusal does not repeat it. No location is asked for, and the block states `global`, which is where a
block with none is reached. The settings file is checked to be able to take the block before the sign-in
starts, so a person does not finish a browser sign-in to learn that it cannot. Where a block or
`GOOGLE_CLOUD_PROJECT` already configures the service no project is asked for, since that configuration
names its own and nothing would write or use the one typed, and the command goes to the sign-in.

The sign-in with the person's client is OAuth with a PKCE challenge on a loopback redirect, and stores the
access token, the refresh token and the client in `google-account.json` in the state directory, as the Google
sign-in spec says. It prints the authorization address and the port it waits on, asks the browser opener to
open the address, and ends at the failure status with a fixed sentence where the callback does not arrive,
the exchange is refused, the grant lacks the scope or no refresh token comes with it.

The sign-in with the CLI is the one of [BACKEND-65](#BACKEND-65), started by the same function with the same fixed
arguments and environment. Where the CLI already gives a token no login is run and no browser opens, and
the command says so. Otherwise `gcloud auth application-default login` runs, each line it writes is shown as
it arrives with control characters drawn ([BACKEND-9](#BACKEND-9)), and a token is asked for again when it
ends, so a login that ends well for an account that gives no token is a failure. A failure, a cancel and
any other end that gives no token exit with the failure status, say so in a fixed sentence, record
nothing and quote nothing the CLI wrote beyond the lines already shown. The token and the account are
in no output.

Once the sign-in is made, the person's own settings gain `provider.google-vertex` with `options.project`
and `options.location` and no `env`, `apiKey`, `keyFile` or `baseURL`, kept as the settings file is kept
when any other entry is recorded: what the file says stays, it is flushed, and it is refused where it changed
while the command ran. Where a block or `GOOGLE_CLOUD_PROJECT` already configures the service, the file is
not written and the project is not asked for: a configuration where nothing resolves a key and the block
states no `authorization` or `x-goog-api-key` header, so that a session sends the held sign-in's token or the
CLI's, is said to name its own project and to be recorded already, and any other configuration, such as one that
names a key, is left as it is and said to be. The next session answers a `google-vertex/google/...` model with
the token of the sign-in as a bearer, as [BACKEND-65](#BACKEND-65) says, and no key is stored.

**Why.** A person whose organisation disallows API keys, or who has `gcloud` and no key, would otherwise
install the CLI, sign in, find the settings and write the block by hand. Sign-in and the record are one
command so the person does not stop between them. The checks and the project come first because the
sign-in opens a browser and waits, and a sign-in that cannot be recorded is the work a person has to repeat.
The client is the person's because the program ships no OAuth client of Google's or of Brave's. The project
is the one value a request needs that the sign-in does not know, and a location is left at
`global` because a block with no location is already reached there, so asking for one would add a
question and change nothing about where requests go. A block already there is the person's own, so this
command reads it as configuration and does not rewrite it, and does not ask for a project it would not
use, as the gateway way asks no question where a block configures the service ([CLI-18](cli.md#CLI-18)).
The decision whether a CLI login is needed is the one place the output of the CLI is looked at: the
standard output of `print-access-token` is read for whether it is one line holding no whitespace, which is
what `decode` in `crates/agent/src/gcloud.rs` checks, and that one bit chooses between "already signed in", a
login, and a fixed failure sentence. The bytes are cleared, never shown, never sent to a model and never
used to choose anything else, and the exit status is the other input. This is a branch on bytes a program
wrote, in `bravebot-agent`, that [reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md) does
not list among its twelve exceptions, and it has the shape of the check [BACKEND-65](#BACKEND-65) already
makes on the same output before a request.

`verified-by: bravebot_cli::auth::the_google_way_is_listed_by_number_and_word_and_names_gemini_and_the_cli`
`verified-by: bravebot_cli::auth::the_google_sign_in_records_the_project_block_after_the_login_and_keeps_no_key`
`verified-by: bravebot_cli::auth::a_failed_google_sign_in_records_nothing_and_quotes_nothing_the_cli_wrote`
`verified-by: bravebot_cli::auth::each_line_the_google_cli_writes_is_shown_with_its_control_characters_drawn`
`verified-by: bravebot_cli::auth::a_project_an_endpoint_cannot_be_built_from_is_refused_before_the_cli_starts`
`verified-by: bravebot_cli::auth::the_google_sign_in_refuses_before_asking_or_starting_anything`
`verified-by: bravebot_cli::auth::a_google_cli_that_already_gives_a_token_opens_no_browser_and_still_records`
`verified-by: bravebot_cli::auth::a_google_vertex_block_already_there_is_left_as_it_is`
`verified-by: bravebot_cli::auth::a_google_vertex_configuration_already_there_is_signed_in_with_no_project_asked`
`verified-by: bravebot_cli::auth::a_settings_file_that_cannot_take_the_block_is_found_before_the_cli_starts`
`verified-by: bravebot_cli::running::auth_login_google_signs_in_with_the_cli_and_records_the_project_and_no_key`
`verified-by: bravebot_cli::running::auth_login_google_records_nothing_when_the_login_fails_or_the_project_is_refused`
`verified-by: bravebot_cli::running::auth_login_google_is_refused_without_a_terminal_and_while_incognito_before_the_cli_starts`
`verified-by: bravebot_cli::google_sign_in::a_sign_in_with_a_client_of_the_persons_own_is_stored_with_the_client`
`verified-by: bravebot_cli::google_sign_in::no_client_and_no_cli_is_refused_with_nothing_started`
`verified-by: bravebot_ui_bridge::accounts_tests::the_window_draws_no_row_for_the_google_cloud_cli_sign_in_whatever_its_standing`
`verified-by: bravebot_agent::gcloud::a_sign_in_asked_for_opens_no_browser_for_a_token_already_given_and_checks_one_after_the_login`
`verified-by: bravebot_agent::key_entry::a_google_cloud_offer_needs_a_project_the_endpoint_can_be_built_from`
`verified-by: bravebot_agent::backend::the_block_a_google_sign_in_records_is_answered_with_the_cli_token_and_no_key`

<a id="BACKEND-75"></a>
### BACKEND-75: `auth logout google` removes the stored Google sign-in and the block the sign-in recorded, and ends the Google Cloud CLI's sign-in only on a typed yes

`bravebot auth logout google` first removes the Google sign-in file `google-account.json` where one is held,
with the OAuth client and the client secret kept in it, and says it did. This removes the copy kept here and
ends nothing at Google: the refresh token stays valid there until the person revokes it in their Google
account. A file that cannot be read or removed is reported in a fixed sentence and left as it is. Where no
file is held the command says nothing was there. It then takes `provider.google-vertex` out of the person's own settings where it is
exactly what [BACKEND-74](#BACKEND-74) writes: a project that is a valid id, `global`, and nothing else.
Any other block is left byte for byte and the command says so. A key stored for `google-vertex` also leaves
the block, since a session sends that key to it, and the command names `auth logout gateway google-vertex`.
Where no such block is there the command says nothing was removed and exits successfully. A word after the
way is refused with the argument status. It is allowed in an incognito session, since it removes what an
earlier sign-in recorded and adds nothing. The block is removed whichever way the sign-in was made, since
the block is the same.

The Google Cloud CLI's credentials are the Application Default Credentials every program on the machine
that uses them reads, so they are not ended by default and every sentence this command says about the
block says that they are still in place. At a terminal on standard input and standard error, where `gcloud`
is found, the command then asks whether to end them, naming what stops working. Only a typed yes runs
`gcloud auth application-default revoke --quiet`. Nothing typed, the end of the input and any other word
leave them in place. Without a terminal nothing is asked and nothing is run. The arguments are fixed, the
start is the checked start of [BACKEND-65](#BACKEND-65) and [SANDBOX-30](sandboxing.md#SANDBOX-30), and
nothing it writes is shown. A revoke that fails exits with the failure status in a fixed sentence and says
the credentials may still be in place, since a non-zero exit can follow a partial revoke.

**Why.** Signing out of bravebot is bravebot's own record. The file is bravebot's to remove, and a person
who signs out expects the refresh token and the client secret to leave the machine, so they are removed first
and before anything that can fail. Google's record of the grant is not bravebot's to end, so the sentence says
so. A person who signed in to Google once for the
CLI's other uses would lose them to a logout that revoked by default, and the credentials are not
bravebot's to end without being told to. A typed answer is the choice because the person is at the
terminal that asked, and a word that revoked on a script's say would end credentials no turn wrote.
A block that is not exactly what the sign-in writes is the person's own configuration, and a key stored for
the id is sent to it, so removing it would break a sign-in this command did not make.

`verified-by: bravebot_cli::auth::logging_out_of_google_removes_the_recorded_block_and_says_the_cli_sign_in_stays`
`verified-by: bravebot_agent::key_entry::the_block_google_sign_in_recorded_is_taken_out_only_where_it_is_still_as_recorded`
`verified-by: bravebot_cli::auth::the_cli_sign_in_is_ended_only_on_a_yes_typed_at_a_terminal`
`verified-by: bravebot_agent::gcloud::the_revoke_is_the_application_default_credentials_command_and_reports_only_its_exit_status`
`verified-by: bravebot_cli::running::auth_logout_google_removes_the_recorded_block_and_leaves_the_cli_sign_in`
`verified-by: bravebot_cli::running::auth_logout_google_ends_the_cli_sign_in_only_on_a_yes`
`verified-by: bravebot_cli::google_sign_in::status_reports_the_held_sign_in_and_logout_removes_it`
`verified-by: bravebot_cli::running::a_sign_in_that_cannot_be_forgotten_draws_its_path_as_pictures`

<a id="BACKEND-68"></a>
### BACKEND-68: a provider entry may narrow a fetched roster with a whitelist and a blacklist

A `provider` entry may carry `whitelist` and `blacklist`, each an array of model ids as the gateway
names them. They are applied to the rows a gateway listed ([BACKEND-19](#BACKEND-19)), after the rows
that service cannot reach are left out: the whitelist first, so that only the ids it names remain, then
the blacklist, which removes the ids it names from those. A window and a parameter list the gateway
reported are kept for each row that remains. An id that the gateway does not list changes nothing, an
entry with neither key is offered everything it listed, and a `whitelist` that is an empty array offers
nothing. A value that is not an array is no list, and an item that is not a non-empty string is not
read.

The lists apply only to a fetched roster. An entry that names `models` is offered those and is not
asked ([BACKEND-19](#BACKEND-19)), so neither list removes a model the entry names. Both are read
from the layers that may name `provider` ([BACKEND-24](#BACKEND-24)). A name in either list only
narrows what is offered and grants nothing, so [BACKEND-1](#BACKEND-1) holds, and a model the managed
layer denies stays denied whatever a person's whitelist names ([BACKEND-48](#BACKEND-48)). `doctor`
says, for an entry that has them, how many ids each list names. It asks no gateway for a roster, so
how many rows a list hid is not reported. Import copies both lists ([IMPORT-3](import.md#IMPORT-3)).

**Why.** A gateway's roster is too large to list and not all of it works: for OpenAI the listing
includes embedding, speech and image models. Naming `models` turns the fetch off and loses the
reported windows, so hiding a few rows without a list costs every window the gateway reports. A list is a
person's statement about what to offer, which is the same footing as `models`, so it is read where
`provider` is and decides nothing from fetched content: the ids compared are the ones the person
wrote against the ids the gateway listed, and the result is only which rows a picker draws.

`verified-by: bravebot_config::provider::a_whitelist_and_a_blacklist_are_read_as_lists_of_ids`
`verified-by: bravebot_aichat::models::a_whitelist_and_a_blacklist_narrow_a_fetched_roster_in_that_order`
`verified-by: bravebot_cli::doctor::doctor_counts_the_ids_a_gateways_lists_name`
`verified-by: bravebot_config::import::only_the_fields_bravebot_reads_are_written`

<a id="BACKEND-69"></a>
### BACKEND-69: a gateway block may set `options.setCacheKey` so its requests carry a `prompt_cache_key`, and a `session_id` at OpenRouter

A provider entry may carry `options.setCacheKey: true`. A chat-completions request to that entry then
carries a top-level `prompt_cache_key` whose value is the identifier of the session the request is in:
the same value on every request of a session, a turn's rounds included, and another value in the next
session. A request in no session gets a value of its own. A block without the setting, or with any value
other than `true`, sends no field. The Messages, Generate Content and Responses protocols send none, and
neither does Bedrock, the aichat endpoint or an account.

A request whose entry reaches OpenRouter also carries a top-level `session_id` with the same value as the
`prompt_cache_key`. An entry reaches OpenRouter when the host and port of its `baseURL` are those of the
endpoint compiled in for `openrouter`, whatever the entry's id is. The host is compared without regard to
case and with one trailing dot ignored, the default port 443 and an explicit `443` are the same port, a
userinfo before the host is ignored, and the scheme has to be `https`. The path, the query and the fragment
are not read. A port that is not 443, a plain `http` scheme, a `baseURL` with no scheme, a host that only
contains or ends in `openrouter.ai`, and a path, query, fragment or userinfo that names it while the host is
another are another service, which gets no `session_id`. Another gateway gets the `prompt_cache_key` alone.

The value is the one [CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10) makes for a session: a random
identifier from the operating system when the session begins, made for this purpose and not the name of
the session's record. It is not derived from the conversation, a path, a reply or anything a model wrote,
and it is in no session record. It is carried the way [BACKEND-15](#BACKEND-15) carries a block's
options, but it is put on the body before a model's `options` are merged, so an `options.prompt_cache_key`
or `options.session_id` of a model does not replace it. The `session_id` has no source of its own, so it
is not derived from anything the key is not.

**Why.** OpenAI's chat-completions API documents `prompt_cache_key` as the value that groups requests for
cache routing, and a service that routes by it has nothing else to keep a session's turns on one cache.
The setting is opt-in because the value lets the host tie a session's requests together, which a
configuration that sends nothing else of the kind has not agreed to. The identifier is separate from the
session id because that id names a record on disk and this value is sent to a host.

OpenRouter documents `session_id` as the value that groups a session's requests, which it shows in its
Sessions view, and the `prompt_cache_key` is the field OpenAI documents. The `session_id` is sent only to
OpenRouter, the service that documents it, and another gateway gets the key alone. It is sent
only with the setting on because it carries the same linkability as the key, which the setting is the
person's agreement to. Whether a second request of a session then reads from the cache depends on how
OpenRouter routes it and is not something a test of the request can show.

A cache read the service reports is shown as [BACKEND-31](#BACKEND-31) says; this clause adds no figure.

`verified-by: bravebot_config::provider::only_a_true_set_cache_key_turns_the_key_on`
`verified-by: bravebot_aichat::lib::a_gateway_that_set_a_cache_key_sends_the_key_and_one_that_did_not_sends_none`
`verified-by: bravebot_aichat::lib::a_session_id_goes_to_openrouter_alone_with_the_cache_key_and_only_where_the_block_set_it`
`verified-by: bravebot_config::provider::the_spellings_of_openrouters_host_are_openrouter_and_another_host_or_port_is_not`
`verified-by: bravebot_agent::backend::a_cache_key_is_the_identifier_of_the_session_and_only_where_the_block_set_it`

<a id="BACKEND-73"></a>
### BACKEND-73: an Ollama entry's models are listed from its tags, each with the window it was trained with

A provider entry reached in Ollama's own protocol ([BACKEND-72](#BACKEND-72)) whose block names no
`models` is listed from `GET {baseURL}/tags`, and each model it names is then asked for with
`POST {baseURL}/show` and `{"model": <name>}`. A model whose `/show` lists capabilities without
`tools` is not offered; where `/show` gives none, the `capabilities` `/tags` gave decide, and a model
neither states is offered. The entry's whitelist and blacklist then apply as they do to any listing.

A row's window is the first of: the model's own `limit` in the block, the entry's `contextWindow`,
the `<architecture>.context_length` `/show` states in `model_info`, no larger than the window this
agent assumes for an Ollama entry (65,536 tokens, rather than the 131,072 it assumes elsewhere), and
that assumed window. A model a block lists without a `limit` is held to the same assumed window. A
`/show` that fails or states no length leaves the model listed under the next of those. The session
budgets for four fifths of a row's window, the rest kept for the reply, so the window each request
asks the server for ([BACKEND-72](#BACKEND-72)) is the row's.

**Why.** Ollama reports a model's trained window whether or not the model is loaded, so the window is
known before the first turn rather than learned from a prompt the server cut short. It is capped,
and lower than elsewhere, because the server allocates the window on every request and the memory a
model is loaded with grows with it: a model trained for a million tokens would otherwise be loaded
with a window this machine cannot hold, and the block's own figures outrank it so a person can ask for less memory.

`verified-by: bravebot_aichat::models::an_ollama_row_carries_the_window_show_says_the_model_was_trained_with`
`verified-by: bravebot_aichat::models::a_window_the_block_states_outranks_the_one_show_reports`
`verified-by: bravebot_aichat::models::an_ollama_model_that_cannot_call_tools_is_not_offered`
`verified-by: bravebot_aichat::client::an_ollama_roster_reads_each_models_window_from_show`
`verified-by: bravebot_config::provider::a_model_an_ollama_entry_lists_without_a_window_is_held_to_ollamas_own_assumed_one`
`verified-by: bravebot_tui::app::tests::remainder::a_run_adopts_the_window_a_provider_block_states_for_its_models`
`verified-by: bravebot_ui_bridge::models::a_turn_in_the_window_takes_the_window_a_provider_block_states`

<a id="BACKEND-72"></a>
### BACKEND-72: an entry naming an Ollama SDK is reached at Ollama's own chat API, asking for a window above the session's budget

A provider entry whose `npm` is `ollama-ai-provider-v2` or `ollama-ai-provider` is reached in
Ollama's own protocol, whatever its id: a turn is `POST {baseURL}/chat`, the listing is
`{baseURL}/tags`, no credential is needed and none of another protocol's headers is sent. An entry
without one of those SDKs, the bare `ollama` entry at `/v1` among them, keeps the protocol it had.

A model the block lists whose own `npm` names one of those SDKs is reached there too, at the same
route, where its entry states a `baseURL` of its own: a known id's or a Cloudflare one's own
compiled or generated address does not speak this protocol, so a model there naming one of those
SDKs with no endpoint of its own keeps the entry's protocol instead, under the same
stated-endpoint rule [BACKEND-17](#BACKEND-17) states for naming `@ai-sdk/openai` on a model. One
under an entry already in Ollama's own protocol that names another SDK moves off it the same way,
under the rule a model's own `npm` moves it in or out of Messages by
([BACKEND-57](#BACKEND-57)). `google-vertex` is excepted outright whatever a model there names, as
it is from every other protocol ([BACKEND-58](#BACKEND-58)).

The request carries the conversation as `messages`, the system prompt first; images as bare base64
on the message; a call as `tool_calls` with its arguments as an object; and each result as a message
of its own under the role `tool`, naming the function it answers. A result whose call was not sent
is said as words. `options.num_ctx` is the session's budget and a quarter of it again, `options.num_predict` the
reply ceiling where one is stated, and `format` the schema a reply must match where one is asked for.
A model's `options` in the block join `options` and the body, and never replace the window or the
ceiling this agent set, and never supply `tools` or `tool_choice`.

A streamed reply is read a line at a time, a line the stream has not ended being kept until it has.
The line that says `done` ends the reply and states its cost: `prompt_eval_count` is the prompt and
`eval_count` the reply. A stream that ends without that line is no reply. `done_reason` `length` is a
reply the ceiling stopped, kept as what was written and said to be cut off as it is for every other
protocol. A line holding `error` is a failure, retried and then reported under this crate's own name
for it, and its words are not shown.

**Why.** Ollama's OpenAI-compatible endpoint takes no window, so a server left at its default loads
the model with a few thousand tokens and drops the start of any longer prompt without saying so: the
system prompt and the first turns are lost and the turn goes on as though they had been sent. The
only fix there is a server-wide setting a person has to know about. Its own API takes the window per
request. It is asked for more than the budget because compaction looks at the last round's prompt,
so the next prompt passes the budget before compaction runs, and a prompt past the window is cut
short rather than refused.

`verified-by: bravebot_config::provider::an_entry_naming_an_ollama_sdk_is_reached_in_ollamas_own_protocol`
`verified-by: bravebot_agent::backend::an_ollama_entry_is_asked_for_a_window_a_quarter_over_the_sessions_budget`
`verified-by: bravebot_aichat::client::an_ollama_request_asks_the_server_for_the_window_the_session_budgets_for`
`verified-by: bravebot_aichat::client::options_and_a_variant_cannot_supply_the_ollama_tool_keys`
`verified-by: bravebot_aichat::client::a_models_options_join_the_window_and_never_replace_it`
`verified-by: bravebot_aichat::client::an_ollama_stream_is_read_a_line_at_a_time`
`verified-by: bravebot_aichat::client::an_ollama_stream_that_never_says_it_is_done_is_not_a_reply`
`verified-by: bravebot_aichat::client::an_ollama_reply_the_ceiling_stopped_is_kept_and_said_to_be_cut_off`
`verified-by: bravebot_aichat::client::an_error_line_from_ollama_is_reported_rather_than_read_past`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_for_an_ollama_model_to_start_writing`
`verified-by: bravebot_aichat::client::an_ollama_key_goes_to_the_server_the_entry_names_and_not_where_it_redirects`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_request_is_messages_with_the_window_and_ceiling_in_options`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_request_nobody_asked_anything_of_carries_only_the_conversation`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_schema_goes_in_format`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_call_and_its_result_are_an_assistant_message_and_a_tool_message_naming_it`
`verified-by: bravebot_aichat::ollama_chat::protocol::an_image_rides_on_its_message_as_bare_base64`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_result_whose_call_was_not_sent_is_said_as_words`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_line_split_across_reads_is_read_once_whole`
`verified-by: bravebot_aichat::ollama_chat::protocol::the_last_line_states_the_cost_and_whether_the_ceiling_stopped_it`
`verified-by: bravebot_aichat::ollama_chat::protocol::a_call_in_a_reply_is_given_an_id_and_its_arguments_as_a_string`
`verified-by: bravebot_aichat::ollama_chat::protocol::an_error_line_is_a_failure_and_not_a_reply`
`verified-by: bravebot_agent::backend::a_request_reaches_the_route_its_models_own_protocol_states`
`verified-by: bravebot_config::provider::a_models_own_npm_moving_it_to_a_protocol_the_ids_compiled_address_does_not_speak_keeps_the_entrys_protocol`

<a id="BACKEND-71"></a>
### BACKEND-71: the desktop window keeps which models each service shows in its picker, and in what order

The window's Settings has a Providers page, second in its list, holding the
accounts this app can sign in to as a list beside the account chosen, then what the model service is
and how to set one up. A signed-in
account shows the models `models.list` gives under its service, each with a switch that
shows or hides it in the model picker and a handle that moves it, by dragging or by Alt with an arrow
key, and a switch that shows or hides every model of the service. Reset to defaults forgets those
choices for that service alone and signs nothing out.

The bridge names the service of each row it lists as `providerKey`: `brave`, `bedrock`, `chatgpt`,
`xai` or `gateway:<id>`, from where it took the row and never from what a listing said, and `default`
for the configured model no service listed. An account row names the same key from its way and id,
every AWS profile being the one `bedrock` service. Each row also says whether its model takes an
effort level (`readsEffort`), which is false only where the service said it does not.

The choices are the window's own, kept in its experience file against those keys, and are read by
nothing but the window. The model picker leaves out a hidden service and a hidden model, except the
model in use, and lists the rest grouped by service in the order chosen, the models no order names
after, in the order the bridge sent them. Its rail lists every service that has a model to show,
after an entry for all of them; a row carries its service's mark where more than one service is
listed. A search runs over every model the picker may list, whichever entry is chosen. Beside the
models is the level of [BACKEND-43](#BACKEND-43), locked with a line saying why where the model in
use takes none or a checkout's file outranks a pick.

**Why.** A person signed in to several services is offered every model each of them lists, most of
which they will never use, and the one they want is a search away each time. Which models a person
uses is a preference about the window's list and not about what a turn may request: hiding a model
changes nothing a turn, the terminal or another front end asks for, so it is kept where the window's
other preferences are and nothing in the agent reads it. The key is the bridge's because only the
bridge knows which service a row came from; a display name changes when a gateway is renamed, and two
gateways can share one.

`verified-by: bravebot_ui_bridge::models::each_row_names_the_service_it_came_from_and_whether_it_reads_a_level`
`verified-by: bravebot_ui_bridge::models::the_window_offers_an_aws_provider_entry_under_its_bare_id`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/model-preferences.test.mjs holds that a hidden service and a hidden model leave the picker's rows while the model in use stays, that a chosen order is kept with the models it does not name after it, that a reset forgets one service and no other, that the choices survive the experience file, and that an account row names the key its models carry; ui/scripts/drive-providers.mjs opens Providers second in the list, hides a model and a service, moves rows by dragging and by keyboard, opens the real picker to hold that it lists what is left in that order and that a search does not bring a hidden service back, and resets a service with its account still signed in; ui/scripts/drive-models.mjs drives the rail, the marks, the search across services and the Reasoning column; make check-ui runs them)`

<a id="BACKEND-70"></a>
### BACKEND-70: the desktop window signs in to an AWS account with `aws sso login`, only on a yes in a dialog its main process draws

The desktop window offers Sign in on an AWS Bedrock row of its Accounts settings where the row is not
signed in and signing in is the remedy, which is where the row names `bravebot auth login bedrock`: not
where the AWS CLI is missing or has no profile by the row's name. The row names its account by the
profile, or by none for the AWS CLI's default chain. The page that offers it may only ask, as it does for
the ChatGPT account ([CHATGPT-15](chatgpt-sign-in.md#CHATGPT-15)). The main process learns from the bridge that the row
is listed and may be signed in, shows a native dialog of its own naming the profile, with Cancel as the
answer to a default key press and to Escape, and only a yes there sends the bridge the request. No client
of the bridge but the main process may send one.

The bridge runs the sign-in the command runs for that account ([BACKEND-9](#BACKEND-9)): `aws sso login`
for the row's profile, found and started as every `aws` this program starts is. It is refused, with a
sentence of the window's own and before the AWS CLI is started, where the settings cannot be read, where
no AWS account is configured, where managed settings or `BRAVEBOT_USE_BEDROCK` turn Bedrock off and no
`amazon-bedrock` provider block names an account, and where the settings no longer name the row's account.
The URL and the code the AWS CLI writes are passed to the main process as they arrive, and shown only in a
window it owns, with controls that copy each; the page that asked is told that the sign-in waits and how it
ended, and nothing the AWS CLI wrote. Open browser again opens the URL the bridge gave, where it is `https`
at a region's `device.sso.<region>.amazonaws.com` or `oidc.<region>.amazonaws.com`, or an organisation's
`<name>.awsapps.com`, and at no URL the page names. The AWS CLI opens the browser itself, so the main
process does not open one unasked.

Cancel in either window, closing the sign-in window, closing the main window and quitting each end the
sign-in, and the AWS CLI is killed with every process in its group, so nothing it started waits on. A
browser it opened is the person's and is left open.

Where the AWS CLI finishes, the profile is asked again for credentials, as a turn would ask: a sign-in that
leaves the profile giving none ends failed. A failure is told in a sentence chosen from its kind alone, so
nothing the AWS CLI wrote, which can name an account or a role, reaches the page. Where the account signed
in is the one the tier variables name, `BRAVEBOT_USE_BEDROCK=1` is recorded in the user's own settings as
the command records it, and the outcome says whether it was written, already there, overruled by a
settings file or left alone; an incognito session records nothing and says so ([INCOG-7](incognito.md#INCOG-7)).
`bravebot auth login bedrock` and what it prints are unchanged.

**Why.** A session signs in to AWS when it opens because the terminal it holds can show what `aws sso
login` writes. The window has no terminal, so a person whose Bedrock row said "not signed in" had to leave
the window for one. The sign-in is the AWS CLI's, and the window asks for nothing the command does not:
the same program, the same arguments, the same switch recorded. What it adds is a place to show the URL
and the code. The code is what a person compares in the browser before approving, and a page that held the
code and the URL could hand both to someone who would approve their own session in the person's name, so
they stay with the main process, as ChatGPT's URL does ([CHATGPT-16](chatgpt-sign-in.md#CHATGPT-16)). An AWS
CLI left running after a cancel would hold the device authorization open for someone to approve, so a
cancel kills it rather than asking it to stop.

`verified-by: bravebot_cli::layering::the_cancellable_aws_sign_in_is_started_by_the_window_and_the_terminal`
`verified-by: bravebot_bedrock::credentials::a_stop_while_the_cli_waits_kills_it_and_its_worker`
`verified-by: bravebot_bedrock::credentials::a_stop_before_the_cli_starts_starts_nothing`
`verified-by: bravebot_bedrock::credentials::a_cli_that_finishes_is_the_answer_whether_or_not_it_succeeded`
`verified-by: bravebot_ui_bridge::accounts::the_aws_sign_in_streams_the_url_and_code_and_records_the_switch`
`verified-by: bravebot_ui_bridge::accounts::a_cancelled_aws_sign_in_kills_the_cli_and_records_nothing`
`verified-by: bravebot_ui_bridge::accounts::quitting_kills_a_waiting_aws_sign_in`
`verified-by: bravebot_ui_bridge::accounts::an_aws_sign_in_is_checked_again_once_the_cli_finishes`
`verified-by: bravebot_ui_bridge::accounts::a_refused_aws_sign_in_starts_no_cli`
`verified-by: bravebot_ui_bridge::accounts_bedrock::a_sign_in_with_no_account_to_sign_in_to_is_refused_with_why`
`verified-by: bravebot_ui_bridge::accounts_bedrock::only_the_tier_account_is_a_reason_to_record_the_switch`
`verified-by: bravebot_ui_bridge::accounts_bedrock::signing_in_records_the_switch_except_in_incognito`
`verified-by: bravebot_ui_bridge::accounts_bedrock::the_url_and_the_code_are_taken_from_what_the_cli_wrote`
`verified-by: bravebot_ui_bridge::accounts_bedrock::a_failure_is_told_by_its_kind_alone`
`verified-by: by-construction (the main process is not a crate this workspace compiles, so ui/scripts/sign-in.test.mjs drives its own sign-in gate with a stand-in bridge and dialog: an AWS sign-in is sent only for a row the bridge lists with its command and names the profile in the dialog, the URL and then the code reach the sign-in window and not the page, the browser is opened only when asked and only at the recorded https URL under the AWS hosts, and closing the window or quitting cancels it; ui/scripts/agent-settings.test.mjs draws Sign in on an AWS row only where the row has its command, asks for the row's own profile, and keeps the rule that coming back to the window reads no AWS row again; make check-ui runs both)`

## Known costs

- **A turn sent from the desktop window or ACP with the Bedrock switch on and no tier model ends as
  unconfigured.** BACKEND-39's Bedrock sentence is said where the start check runs, which those
  clients do not call, so the person there is told that no service is configured and not which
  setting is missing. The terminal clients, the one-shot run and `doctor` say it. Reversing it means
  calling `backend::serving` where those clients open a session and wording the answer in their
  own surfaces.

- **Each change of mode costs a full prefix write.** BACKEND-27 and BACKEND-32 mark a cache prefix
  per request and a cache belongs to one model, so a turn that begins on the plan model after acting
  turns on another, and the next acting turn after it, each write the whole prefix again. A person
  who sets `planModel` is choosing that cost for the stronger planner.

- **A one-shot run in plan mode compacts against the session model's window.** The window is looked
  up once at startup for the model in force, and `planModel` is chosen per turn, so a plan model with
  a smaller window than the default can be sent a request over it. An interactive turn looks the
  window up for the plan model.

- **A plan turn is not on the model the person picked.** `/model` and the startup `--model` of an
  interactive session are outranked by `planModel` in plan mode, which is what the setting is for.

- **A fallback no service offers is tried anyway.** Where the name belongs to no gateway and no AWS
  account, the aichat endpoint is the service that would answer for it, as it is for any such name
  (BACKEND-3), so a mistyped `fallbackModel` passes BACKEND-53's same-service test. The turn moves to
  it, the endpoint refuses it, and the failure that ends the turn is that refusal rather than the
  overload that preceded it. A name written `<id>/<name>` with an `<id>` bravebot recognises and no
  `provider` block of that id is not one of these: `Config::fallback` returns none for it, so the
  turn stays on the model that failed.

- **A name Brave's roster might list under a recognised service id is refused.** BACKEND-3 refuses
  `<id>/<name>` for each id it lists where no `provider` block has that id, on Brave's endpoint as
  on any other. The roster belongs to the service and this repository holds no copy of it: the
  only model names compiled in are the three tier names of `Tier::brave_model`, one of which is
  `DEFAULT_MODEL`, and the roster fixtures in `crates/aichat/src/models.rs` use bare names, so nothing here shows a
  qualified one. If the endpoint lists a model named `openai/<name>`, `anthropic/<name>` or
  `openrouter/<name>`, that model cannot be requested without a block of that id, and a name
  picked from `/model` is refused at the next start. Anyone who can reach the endpoint with the
  `Brave-Product: bravebot` header can check, by listing `GET /v1/models` and looking for a key that
  starts with one of the ten ids and a slash. Reversing it means removing the three ids with a
  compiled endpoint (`provider::known_ids`) from `provider::service_ids`, which changes the tests
  BACKEND-3 names for those ids, or asking the listing before a session opens, which BACKEND-12
  declines for the cost of a request in front of every run.

- **A Bedrock model that starts reading the ask to show thinking is not asked for up to thirty
  days.** BACKEND-63 keeps a refusal by the model's name, and nothing tells the program that a
  model behind the same name has changed. Within the period a model that thinks by default and now
  takes the ask goes without it, and a long silence while it thinks can be cut by the egress layer
  (BACKEND-46). Deleting `bedrock-refusals.json` asks again at once. The file also holds the
  inference-profile ARN, which includes the AWS account number, in a file only its user can read.

- **Every other concession is learned again by each process.** BACKEND-63 keeps the ask to show
  thinking, the one refusal a request to Claude Haiku 4.5 meets without anyone having chosen
  anything. A Bedrock model that refuses the effort level, the caching, the assumed ceiling or the
  service tier an entry asked for (BACKEND-82) costs a
  refused request in each process, as does a refusal learned by any other client, all of which are
  kept for the process only (BACKEND-22). The level is a choice a person made and is reported as not
  in force once refused, and the caching and the ceiling are refused only by models that lack them.

- **The refusal is made at startup, and a model chosen mid-session is not checked again.**
  BACKEND-39 is asked once, before a session opens, so somebody who opens on a configured model and
  then picks one of Brave's from `/model` keeps it for the rest of that session.
  Checking per turn would put a file read and a refusal in front of every round, and the choice
  there is a person naming a model from a list that says which service answers it (BACKEND-6),
  which is the opposite of the case the clause exists for: nobody arrives at it without knowing
  what they picked.

- **A recorded tier word follows the configuration of the checkout it is read in.** A `sonnet`
  recorded where the tier variables were exported names Brave's Sonnet, or the account's first
  model, where they are not. Two tier variables naming the same ARN record the first tier in
  Opus, Sonnet, Haiku order, whichever row was picked. A pick recorded before the tier word was
  written is an ARN, and is set aside once nothing serves it.

- **The Google way is not offered in the desktop window, and asks for no location.** The window's
  Accounts settings draw no row for it and name no command for it, since the project is typed at a
  terminal and the sign-in waits on a browser it cannot show ([BACKEND-74](#BACKEND-74)). The command
  records `global`, so a person who wants another location edits
  `options.location` in the block by hand, and `auth logout google` then leaves that block as it is,
  because it is not what the sign-in writes. A list of ways that is drawn while a block names a
  project asks the Google Cloud CLI for a token, which costs the CLI's start each time and at most five
  seconds where it does not answer.

- **Ending the Google Cloud CLI's sign-in ends it for every program that reads it.** The Application
  Default Credentials are the CLI's and not bravebot's, so `auth logout google` revokes them only on a
  typed yes ([BACKEND-75](#BACKEND-75)) and names what stops working. A script has no way to ask for the
  revoke, which is `gcloud auth application-default revoke`.

- **The Google sign-in of bravebot's own has three open costs.** It needs no Google Cloud CLI, and its
  behaviour is in the Google sign-in spec, [google-sign-in.md](google-sign-in.md); the reasoning is in
  [google-sign-in.md](../design/google-sign-in.md). (1) Whether Google's terms allow a program to use an OAuth
  client that a person created in their own Google Cloud project is unconfirmed, and nobody has read them for
  this. (2) The desktop window draws no Google row, so a person signs in, checks and signs out of this way
  with the command line only. (3) The client secret, where the client has one, is kept in
  `google-account.json` beside the tokens, since the renewal presents it again. The file is private to the
  account as the other sign-in files are, and `auth logout google` removes it. The work is tracked by
  [#4706](https://github.com/brave/bravebot/issues/4706).

- **A pick that is set aside is named at every start.** The record is kept (BACKEND-47), so each
  start says it set the pick aside until another model is picked with `/model`. Somebody who only
  makes one-shot runs has no `/model`, and sees the line until they remove `~/.bravebot/model`.

- **Which model answers is the individual's, and a managed layer cannot pin one.** A pinned default
  model would lose to a `/model` choice wherever one is in force, so it would pin nothing, and
  making that choice unavailable is a change to what a person is offered rather than to where a
  request goes. An organisation with a reason to care, a cost or a data-handling consequence attached
  to one model, bounds the set with BACKEND-48 and chooses out of it with nothing: the person at the
  machine picks any model the lists allow.

- **A refused model is named exactly, so a renamed one is requested again.** BACKEND-48 compares a
  name and holds no pattern language, which is the reading [SERVERS-12](mcp-servers.md#SERVERS-12)
  gives a command: a near-match is a thing to get wrong in the direction of allowing what was meant
  to be refused. So a deny list is only as good as the names in it, and an organisation that wants a
  bounded set writes the allow list, which is the half that cannot be got around by a name nobody
  thought of. A gateway whose roster grows is the case this costs most: a new slug reaches a machine
  whose file only denies.
  The comparison is exact in case as well. Whether a service accepts a model name written in
  another case is not known. Where a service does, a deny entry written in one case does not
  refuse the name written in another, which that
  service answers as the same model. An allow list is not affected, since a name it does not hold in
  that case is not allowed ([#4041](https://github.com/brave/bravebot/issues/4041), row 37).

- **The refusal is made where a model is settled, and a model picked mid-session is not checked
  again.** The same cost BACKEND-39 carries and for the same reason: `/model` offers only what the
  machine may request, so the only way to a refused model mid-session is a build that listed one.

- **Asking for no level does not outlive the session against a file that names one.**
  [SESSION-15](sessions.md#SESSION-15) removes the record rather than writing an empty one, because
  absence and a chosen absence were the same request while nothing else could name a level. With
  BACKEND-43 they are not: somebody whose own settings say `high` and who picks no level is asking
  for none, and the next session reads the file and asks for `high` again. Distinguishing the two
  needs a recorded absence, which is a change to what that clause writes down and to what reads it,
  and the level is a preference somebody re-picks in one keystroke rather than an effect. Against a
  checkout's file a recorded absence would change nothing, since that file outranks any record.
  `/effort` is what says so for the session in front of them, `--effort` for one run, and the file
  is what says so for every session.

- **How hard a model thinks is not something an administrator pins.** The machine-level layer reads
  the names that decide where a request goes, and a level decides what a request costs and how long
  it takes at a destination already settled. An organisation with a reason to care about the bill has
  the endpoint and the account to say it with, and a layer that could pin this is a layer somebody
  uses to pin a preference, which is the argument BACKEND-38 makes about the theme.

- **The layer binds nobody who can write the file, and what that takes differs per platform.** Its
  whole authority is the permissions on the path. On a machine whose user is also its administrator,
  which is most machines this is installed on, a pin is a note to self, and checking an owner would
  not change that, the same account being able to replace the binary. Where it is thinner than that
  argument assumes is a shared machine: `/etc` is root's, but `/Library/Application Support` is
  writable by the admin group, and a `C:\ProgramData` subdirectory nobody has created yet can be
  created by any authenticated user, who could then pin another account's endpoint. So the layer is
  worth what the directory's permissions are worth, and on those two platforms an administrator has
  to create the directory with permissions of their choosing rather than leave it to this program,
  which never creates it.

- **On Windows the path names one drive.** `C:\ProgramData` is where it looks, because the variable
  that would say otherwise is the person's own to set, so a machine whose system drive is elsewhere
  has no managed layer at all rather than one that can be redirected.

- **Three fields in a Bedrock request are ones a single provider defines.** The body Bedrock states
  for every provider it hosts has no field for how hard to think, for how thinking is shown or for
  tool arguments as they are written, so the level, the ask to show thinking (BACKEND-46) and the
  ask for arguments (BACKEND-44) travel in the field that service hands to the model without
  reading, spelled the way the Anthropic API spells them. A tier naming a model from another
  provider is reachable and answers, and a request carrying any of them is refused by that model,
  costing the first streamed request one refused request for each of them it carries before the
  model's answer is remembered. Nothing here can tell the two apart, an inference-profile ARN not saying
  which provider serves it, and the alternative is withholding all three from every Bedrock model
  including the ones that read them.

- **A model that refuses the ask to show thinking and thinks for more than two minutes before it
  writes is cut off as a request that did not get through.** Claude Haiku 4.5 refuses the adaptive
  ask (BACKEND-46), measured on Bedrock, and is sent no thinking field. A model asked nothing sends
  nothing while it thinks: Claude Sonnet 5.5 at the level `high`, asked nothing, sent its first byte
  after 88.1 seconds. The egress layer's gap bound ([NET-5](network-egress.md#NET-5)) ends such a
  silence at two minutes, or at the gap the account's block states ([BACKEND-55](#BACKEND-55)), and
  a reply ended before any of its body arrived is not sent again ([BACKEND-37](#BACKEND-37)). Haiku
  refuses both forms of the ask measured, with and without the type, so no field that shows its
  thinking is known. A model that refuses only a later concession, the level, the ceiling or the ask for
  arguments, gives up the ask to show thinking with it, since it goes ahead of them; none measured does.
  And a model that does show its thinking holds its output count still while it thinks, the
  thinking being read past rather than tallied, so the count BACKEND-45 moves stands still for as
  long as a think lasts while the connection under it stays busy.

- **Which models a product is served is the service's decision, and this holds no copy of it.** The
  roster is whatever the endpoint returns for `bravebot`, so a model becoming unsuitable for agentic
  work is a change nothing here would notice, and one wrongly dropped from the curated set is a model
  a person cannot pick however well it would have worked. The alternative is a list of names compiled
  in, which BACKEND-12 already declines for the tier words and for the same reason: the service owns
  the names, and a copy here is a copy that goes stale.

- **A layer a checkout carries is trusted as far as the person's own file is, except where it is
  not.** A `.bravebot` directory arrives with whatever produced the checkout, so a `settings.json` in
  one arrives unasked. The fields that name a destination and the credential that signs it
  (`provider` and `model`, [BACKEND-24](#BACKEND-24)) are refused from the project layers outright,
  because the credential value comes from the person's own environment under names the layer would
  choose, and a file nobody read must not pick either. The `env` names that choose the account a
  request goes to are refused from them too: the six network names, the three Google names, the two Azure names, the
  seven Bedrock names, the two endpoints, the three client certificate names and
  `BRAVEBOT_DEFAULT_MODEL` ([BACKEND-33](#BACKEND-33)). A team that shares a
  development endpoint states it in each person's own file, the environment or the build, and not in
  `.bravebot/settings.json`. For the remaining fields, what limits the
  damage is the same rule that limits it anywhere: a file names a destination and grants no
  capability, so the worst it does is send a request somewhere useless or somewhere watching.

  The one field that is not a destination is `attribution`, whose value [BACKEND-30](#BACKEND-30)
  states to the planner. It is free text that reaches the planner's context on every round, so it is
  refused from the project layers outright, as `references` is, and reported by `doctor`. A checkout
  cannot say what its own history carries; the person says it once in their own file.

- **An imported region that is refused for what it holds is not named at import.** `doctor` names a
  Bedrock region refused by [BACKEND-33](#BACKEND-33) once it is in force, but importing from Claude
  Code ([IMPORT-3](import.md#IMPORT-3)) writes the region the file states, so one this refuses is
  imported and then not read, and an `amazon-bedrock` entry from opencode with one is left with the
  reason that it has no region.

- **A project or local layer naming the key id or the signing key on a source build is accepted,
  and still reaches no host but the person's own.** `SERVICES_KEY_AICHAT` and
  `BRAVE_SERVICES_KEY_ID` are not in any of the five sets [BACKEND-33](#BACKEND-33) keeps to the
  person's own layers, so BACKEND-35's rule applies to them like any other name: on a source build,
  which carries neither, a checkout's `.bravebot/settings.json` may set both. What that costs is a
  request to Brave's endpoint signed with a credential the checkout chose rather than the person
  running it, on a build that had none compiled in. It is accepted because the two endpoint names
  are kept to the person's own layers regardless, so a checkout that supplies the key id and the
  signing key still cannot choose where a request signed with them is sent: it reaches the host the
  person's own file, environment or build named, or none at all if a source build has no endpoint
  anywhere in those layers. A person who runs a source build inside such a checkout is signing
  requests, if any are sent, with a key id and a key they did not type and may not have read.

- **The aichat endpoint Brave runs discards the effort level.** Measured against that endpoint: a
  nonsense value in `reasoning_effort` is answered `200` with usage identical to a request that omits
  the field, so it is not validated, and on `near-glm-5`, which reports a non-zero reasoning-token
  count for an ordinary prompt, that count does not move with the level. The premium rows of the
  roster were not measured, a request without the premium key being substituted to a weaker model
  before the request lands, so nothing here is established about them. A level chosen against a Brave-served
  model is therefore carried, sent, and dropped, while the interface goes on reporting it as in
  force. Bedrock is unaffected, the level reaching the model in the field that model defines.

- **A level a service does advertise may still not mean what this sends.** `xhigh` and `max` are
  levels the Anthropic API defines, and a gateway row advertising `reasoning_effort` says it reads
  the parameter without saying which words it accepts. A model may reject or silently round a level
  it does not know, and no listing distinguishes that from honouring it.

- **A blank exported variable reaches the file for the model and for nothing else.** BACKEND-11's
  resolution treats a blank as absence the whole way down, so the `env` block's spelling still
  answers on a binary built with nothing, and a `model` key outranks the variable whatever it holds.
  BACKEND-35's stops at the build: on a binary built with nothing, exporting a name blank leaves the
  configuration holding the blank and the value in the file unread. The two orders are the same
  argument, that a placeholder in a shell profile is not an instruction to discard anything, applied
  to one more source in one of them than in the other, and which behaviour a person meets depends on
  which name they blanked.

- **A gateway outside the known names that wants a credential and was told of none is refused by the
  service rather than here.** BACKEND-16 reads a block naming no credential as the person saying none
  is wanted, except for a known name at its compiled-in host, which is refused locally. A block stating
  its own `baseURL` is read by what it says, since the endpoint does not answer whether a credential
  is wanted: a private deployment behind a known name, or a local service reached at one, may want
  none. A block whose `apiKey` is written blank, or whose `env` lists only blank names, names no
  credential by that same reading, since a blank in this file is read as nothing having been written
  there. A blank `options.keyFile`, or one that is not a string, is read the same way. A non-blank
  `options.keyFile` that is not an absolute path is not blank: it names a credential that cannot be
  used, and the request is refused. A placeholder somebody meant to fill in later at a stated endpoint is therefore read as them
  saying none is wanted, and the refusal that would have pointed at it does not happen.

- **A credential is resolved by running the AWS CLI.** Reaching Bedrock needs short-lived keys that
  expire during a session, and the tool that holds them is the one the person already signs in
  with. That is a process this code did not write, reading a configuration this code does not
  govern.

- **A planning round marks a conversation the round after it cannot read.** Planning a manifest is
  two requests over one growing conversation, so the second does send the first's messages again, and
  it sends them behind a different set of instructions. A cached prefix is matched from the start of
  a request, so a prompt that changed leaves nothing after it matchable, and the mark on the end of
  the first round's conversation is a write nothing reads. The second round is the last one, so its
  own mark buys nothing either. Saying so is the caller's to do, as it is everywhere else, and
  [manifest.md](manifest.md) is where it would be said. What it costs is two writes over a short
  conversation, a planner carrying the prompt a person typed and one reply rather than a session.

- **Compaction throws away the cache of the conversation.** A summary replaces the messages in front
  of the last few, which is a rewrite of the prefix the conversation's breakpoints sit in, so the round
  after a compaction reads none of the conversation back and pays a cache write to establish the
  shortened one. The prompt's breakpoint covers a prefix a compaction does not touch and survives it,
  which [compaction.md](compaction.md) is where to read. Giving the rest up is the right way round,
  the point of compacting being that the old conversation is no longer worth sending at all, but it
  means the sessions that benefit most from caching are the ones that periodically lose part of it,
  and a session compacting often enough could write more than it ever reads. Nothing here measures
  that: BACKEND-31's figures are per turn, and the turn that compacted is charged for the write in
  the same figure as the rounds that profited from it.

- **An ephemeral cache entry expires on inactivity, and nothing here tracks it.** Unless the
  `promptCacheTtl` setting chooses a lifetime, the conversation's breakpoints are kept for the
  provider's default of a few minutes and the schemas and the prompt for an hour (BACKEND-27,
  BACKEND-32). The longer lifetime is charged at a higher write rate, which is why it is not put on
  the conversation until a person chooses. A wait the tool offers is bounded under the lifetime in force (BACKEND-27), so
  that cost is not paid by a `job_output` wait, and a `run` deadline of five minutes or more is
  not bounded and its description names the cost. A `schedule_next` wait over the lifetime is
  allowed and pays it, and its description and confirmation name the cost ([schedule-next](tools/schedule-next.md#SCHED-7)). A person who
  thinks between turns misses more often than the token arithmetic suggests, and a miss looks identical to a service that reports nothing: the reply carries a zero
  read either way.
  Neither figure says when the last request was, so nothing can distinguish a prefix that expired
  from one that was never established. A request records the time since the previous request of
  its turn, a delegate's included, and nothing a request does depends on it. The first request of a
  turn has none, so the gap between two turns is not recorded. A failed request, and a request with
  no clock reading, records no value and does not move the latest request end. A request's own cache read and write
  figures and that time are in the `--json-stream` `usage` event ([CLI-24](cli.md#CLI-24)).

  The tools entry can miss inside its lifetime for a reason that is not found. The usage event
  holds each request's own read and write and the time since the previous request, so the request
  that missed is found. That time is the gap between two requests, not the age of the entry that
  missed, so it does not say whether the entry had expired. The reason for the miss is still not
  found.

- **The aichat endpoint Brave runs reports nothing about a cache, so BACKEND-31 measures nothing
  there.** That server does not answer `include_usage` with an OpenAI `usage` block at all: it sends
  a `brave-chat.contentReceipt` carrying `total_tokens` and `trimmed_tokens`, and neither says
  whether any of the prompt was served from a cache. Whether the service caches, and whether asking
  it to would be worth anything, is therefore not a question this code can answer from a reply, and
  both figures stay at the zero BACKEND-31 defines as silence. The field
  `prompt_tokens_details.cached_tokens`, and DeepSeek's `prompt_cache_hit_tokens` and
  `prompt_cache_miss_tokens` where it states none, are read for the gateway case, where a server
  states them, which costs a field and settles nothing about Brave's own endpoint. What BACKEND-32 sends that
  endpoint is inert rather than merely unmeasurable: its request model declares no `cache_control`
  field and it rebuilds every message from the one it parsed, so a breakpoint arrives and is dropped
  before anything upstream could read it, and the service places checkpoints of its own on the
  prefix instead. Observed in `brave/aichat` at `ca969f7d` and asked about there in issue 1806. What
  the mark costs that endpoint is its own bytes and nothing else, both tiers answering a marked body
  exactly as they answer an unmarked one. Nothing in BACKEND-32 rests on this holding: a service
  that begins reading the field gets what it asks for, and one that refuses it is the paragraph
  above.

  The inertness is a finding about the aichat server read at that commit. This spec does not hold it
  for the premium host ([PREM-11](premium-credentials.md#PREM-11)), whose replies state a cache read
  and a cache write, which the aichat server's do not. On that route the last three of the
  benchmark's five turns read 14,535 to 14,771 tokens, through the answer the previous turn ended in,
  so the premium gateway reads a mark on
  an assistant part. Both statements can hold, as they are about different services. The retry without
  breakpoints is what protects a service that refuses them.

- **A refusal remembered from one status may not have been about the breakpoints.** A gateway
  answers an invalid-request status for reasons of its own, an upstream failure it reports as one
  among them, and a retry that succeeds makes that indistinguishable from a service refusing the
  shape BACKEND-32 sends. What a wrong reading costs is caching for the rest of the process against
  a service that would have cached, which is the cost of not asking rather than a failed request.
  The alternative is asking again after every such status, which is the round trip the memory
  exists to spend once.

- **The request BACKEND-32 sends again is outside the retry budget, and counts as a premium request.** It is
  not a retry: nothing failed in transit, and the same body with a field removed is a different
  request. So it does not count against the attempts a failure gets, which means the worst case
  is one request more than the count allows, four rather than three where none is stated. On the
  premium host it also asks the key source once more, so a limit in credits counts it as one more
  premium request ([PREM-12](premium-credentials.md#PREM-12)). That is once per service and model per
  process, and
  the alternative is paying for the whole prompt on every request instead.

- **A gateway credential may be a plaintext string in the settings file.** The shape this block
  borrows has a field for one, and taking the shape means taking the field. Naming a variable is
  recommended and preferred where both are present, but nothing prevents the other, and the only
  real fix is a credential store this does not have.

- **A gateway's pass-through options are unvalidated.** A misspelled routing field is a request the
  gateway rejects, or worse one it silently routes somewhere unintended. The alternative is a schema
  that goes stale as the gateway changes, and that trade is what keeps this from being support for
  one particular gateway. The one check is a fixed list of keys naming a request's tools, which no
  option supplies (BACKEND-15); a gateway that names a tool list under a key the list lacks has it
  carried as any other field.

- **Fields another tool defines are read past in silence.** Somebody who knows the shape will expect
  its cost, modality and package fields to do something here, and they do nothing. That surprise is
  the price of a block that can be copied in either direction.

- **The assumed AWS window is a guess.** No endpoint there reports a context window, and an
  inference-profile ARN does not say which model it resolves to, so one figure stands in for every
  tier: the one an unresolvable profile actually gets. It is deliberately low, because being wrong
  upward removes shortening rather than delaying it.

- **The assumed reply ceiling is a guess that a refusal corrects in one direction only.** A model
  allowing more than 32,000 tokens still stops there until somebody states a better figure, and one
  allowing less costs a refused request per process before it is sent the fallback, which then
  holds for it however much it allows between the two. A request refused for any other reason, a
  prompt too long for the model among them, costs one more request for the ceiling as well, and
  where giving up something else afterwards is what got an answer, the ceiling is remembered as
  refused beside it, the status naming no field: that model's replies stop at 8,192 for the rest of
  the process. So do they after a prompt close enough to the model's window that the assumed ceiling
  does not fit beside it, which the fallback does, since nothing tells that refusal from a model
  allowing less; with the default context budget a prompt that long is compacted first. What a ceiling that is too low costs is the tail of an answer rather than the answer,
  since BACKEND-42 keeps what was written, but it is still an answer that stops short for a reason
  belonging to this program rather than to the model.

- **A reply that stopped short reads like one that finished.** BACKEND-42 keeps the text, and text
  is all it is: the sentence ends wherever the ceiling fell. What says otherwise is a line beside
  it, which somebody reading only the answer does not have to notice.

- **Vertex is reached by key alone, and a block does not read the environment's project.** A
  `provider.google-vertex` entry takes its project and location from itself, so somebody with
  `GOOGLE_CLOUD_PROJECT` exported, as opencode reads it, still states a project in the block, and a
  block that states none is reached in express mode whatever the environment holds.
  Signing in with Google Cloud credentials, a service account or application default credentials
  is not supported; a key is the one credential this reaches it with.

- **`GOOGLE_API_KEY` is a name other tools read.** The route BACKEND-50 describes sends the key
  somebody exported for another Google client to Vertex, once they have chosen a model that names it.
  A key scoped to another Google service is refused there, which is a failed request rather than a
  leak, since the host is Google's own. The key alone names the service, so exporting it for any
  other Google tool also takes it off the environment of the programs this agent starts.

- **The compiled Gemini list is unchecked against express mode.** Each id on BACKEND-49's list is
  one the OpenAI-compatible endpoint answers, and express mode is assumed to serve the same ids under
  the native API without that having been checked for each, so a row that express mode does not
  serve fails when picked. A block naming models replaces the list, and any model is reachable named qualified.

- **Express mode reports no thinking to `/thinking`.** The service returns a summary of the model's
  reasoning only when the request asks for one, and this build does not ask, so the screen has none
  to draw for a Vertex express reply and the reasoning is known only from its token count.

- **Express mode has no region and reads no location.** Google chooses where a request is served, so
  a person who needs a regional endpoint states a project, which is reached through BACKEND-49.

- **Express mode states the level as a budget on every Gemini model.** The newer models read a named
  level of their own and treat a budget as the older form of it, which may not rank the five levels
  as that model would. A model that refuses the budget is sent none, as BACKEND-22 says.

- **A schema and tools in one request is the service's to accept.** The request carries both where a
  task states a schema and the turn offers tools, and a model that refuses the pair refuses the
  request.

- **The compiled Gemini list goes stale between releases.** A model Google retires stays offered to
  a `google-vertex` service until a release takes it off BACKEND-49's list, and a model Google adds is
  absent until a release puts it on. Either costs a shortcut and not a capability: any model is
  reachable named qualified, and a block naming models replaces the list.

- **The compiled Gemini list is what the `global` location serves.** An entry naming a regional
  `location` is offered the same list, and a model on it that the region does not serve fails when
  picked. A block naming that region's models replaces the list.

- **The name `google-vertex` means Vertex's behaviour at any endpoint.** An entry keyed `google-vertex`
  sends its key in `x-goog-api-key`, is offered the compiled list rather than asked for a roster,
  and sends `extra_content` back, even where its `baseURL` names a proxy. A proxy that wants a
  bearer token is reached by keying the entry with another name, which gets the behaviour of any
  other gateway.

- **An opencode import does not carry a `headers` block across.** The importer copies `baseURL`,
  and `project` and `location` on a Vertex entry, and writes nothing else under `options`
  ([IMPORT-6](import.md#IMPORT-6)), so a block imported from `opencode.json` gets its host and its
  credential and whoever imported it writes the headers again. Copying them would mean importing a
  value from a file as a header on every request, which is the decision BACKEND-60 keeps in the
  person's own layers; a block pasted by hand is the person's own act and is read whole.

- **A header in the managed layer is a value every account on the machine can read.** The layer
  drops `options.apiKey` and `options.keyFile` for that reason and keeps `headers`, because a header is how that layer
  names a tenant or a route and dropping it would leave the gateway it approves unreachable. So a
  header value written into `managed.json` directly, rather than as `{env:NAME}`, is readable by
  anybody on the machine, and one holding a second credential is that credential handed to every
  account. Naming a variable is the form that avoids it.

- **A block whose key file gives no key is listed as having no credential.** The model picker of the
  desktop window and the roster of a gateway whose block names no models read a block whose key file
  gives no key as one with no credential, and the desktop window warns "No credential configured for
  <gateway>." The sentence does not say that the block names a key file or that the file gave no key,
  and the terminal picker says nothing for the block. A request to the gateway is refused with the
  sentence BACKEND-16 states, which names `options.keyFile` and the reason, and `bravebot doctor` and
  `bravebot auth status` give the same reason. Naming the key file in the picker's warning needs a
  catalog message of its own and a new case in the roster's entry type that each reader of the
  roster handles.

- **A Vertex project with no key is listed as not signed in.** `bravebot auth status` and the
  window list a `google-vertex` block whose `env` variable holds nothing, or whose `options.keyFile`
  gives no key, as not signed in, although a request to a Google Vertex host is sent the Google Cloud
  CLI token ([BACKEND-65](#BACKEND-65)), because the account listing does not ask the CLI. A project
  the environment names alone is listed the same way.

- **A managed block that names only a key file names no credential.** The layer drops
  `options.keyFile` where it drops `options.apiKey`, so a managed block that names only a key file is,
  once the file is dropped, a block naming no credential, as one that names only an `apiKey` is
  (BACKEND-16). It is read as the person saying the gateway wants none, unless it is a known name at
  its compiled-in host, and sends no credential until a variable its `env` names or a key stored
  with `bravebot auth login gateway` gives one. An administrator who wants a file's content sent
  cannot say so in this layer.

- **An `aws` that lives only in a directory a stage can write is not found.** The same holds for
  a bare hook program, a language server and the Ctrl-G editor, which read as not found, not
  installed and not configured. The AWS CLI is
  started unconfined, so [SANDBOX-30](sandboxing.md#SANDBOX-30) searches only the `PATH` entries a
  confined stage cannot write. Somebody whose only `aws` is in an activated virtualenv, or in the
  session's own directory or the temporary directory, gets `NotInstalled` until they install it
  elsewhere or open the session from a directory that does not hold it. A directory an earlier
  process recorded stays left out, so opening the session elsewhere does not end it for that
  directory until the file `stage-writes` in the state directory is deleted. A session opened on a
  directory that holds the install, `~/.local/bin` under a session opened on the home directory
  among them, is the same case. The same holds for a
  directory a toolchain was granted writes in once a stage has run with it, so a CLI installed under
  such a cache is found before the first such stage and not after. Where the permission mode
  answers every question and the sandbox mode is workspace-write, a stage is given every path the account
  can write, so an `aws` in a directory the account owns, such as a Homebrew prefix, is found before
  the first stage runs and not after, and every Bedrock request from then on gets `NotInstalled`, in
  later bravebot processes as well unless the session that ran the stage was incognito. The CLI is also started with a `PATH` of those same entries, so a program it starts
  by name, the interpreter of an `aws` that is a script or a bare `credential_process` command, is
  not found by it in a directory left out.
  An editor found outside those directories still starts, with a `PATH` of the searched entries
  alone, so a program it starts by name that lives only in a directory left out is not found by it:
  a tool a plugin runs from a project's `node_modules/.bin`, or one in `~/.local/bin` under a
  session opened on the home directory. A program the editor leaves running keeps that `PATH`.
  A clipboard tool, `osascript` included, is given the same `PATH`, so a launcher among them that
  starts a program by name finds it only among the searched entries. A tool that then fails passes
  for one that is absent: the next tool is tried, and with none left a copy goes out as the
  terminal's own escape sequence and a paste reads as an empty clipboard.

- **An `openai` entry naming no models is offered everything OpenAI's listing returns, less a
  model past its `shutdown_date` and one compiled-in list.** The listing states an id and an owner for
  each model and nothing about what it can do, so BACKEND-19 has nothing to drop on for a capability,
  and the picker holds embedding, speech and image models beside the chat ones. That waives
  BACKEND-5's promise that picking a listed name works, for the rows of this one service. A model
  whose listed `shutdown_date` is today or earlier is left out, and a row with no date or a date in
  another shape is offered. The ids of the compiled list are those of the `ResponsesOnlyModel` list of
  OpenAI's published API description and of the model pages that mark chat completions unsupported
  and Responses supported ([BACKEND-19](#BACKEND-19)), and they are left out only where the route is
  chat completions at `api.openai.com`, which an `openai` entry reaches only by naming
  `@ai-sdk/openai-compatible`. The list goes stale with each release of either. Filtering by anything else
  an id says would be a guess about OpenAI's naming, and a model named otherwise would be hidden
  from somebody who could use it. A list of the chat models compiled into the binary, as BACKEND-49
  compiles one for Vertex AI, would go stale the same way, and each id on it would first have to be
  answered with a tool call and its result by the service. A block naming `models` is offered those
  and no others.

- **A model the chat completions route does not serve is offered and fails when picked.** The route is chat
  completions where an `openai` entry names `@ai-sdk/openai-compatible`, and the listing does not say which
  models take either.
  The compiled list holds the ids the description and the model pages read on 2026-10-27 name, so a model
  released since, or one whose page states no endpoints, is offered, and so is `gpt-image-1-mini`, which the route
  refuses as Responses-only. The list holds ids the route answers as deprecated or unknown as well: of its 28 ids the
  route named the Responses API for 3, answered "not a chat model" for 6, "deprecated" for 13 and "does not exist or
  you do not have access" for 6, and none answered 200. A model whose listed `shutdown_date` has passed is left out
  ([BACKEND-19](#BACKEND-19)): of the 36 ids of the listing of 2026-10-27 with a date on or before that day, 34
  answered that the model had been deprecated and two (`sora-2` and `sora-2-pro`) answered 503, and 4 ids with no
  date answered it as well and are offered. The figures below count the rows of the listing of 2026-10-27, those
  past their `shutdown_date` included. The route answered the same for `gpt-3.5-turbo`, `o1`, `o3-mini` and
  `o4-mini`, whose pages mark them as taking chat completions. The rows of embedding, speech, transcription, realtime, moderation, audio, image and video models are
  offered. Asked once each on 2026-10-27 with one short message and no `modalities`, the embedding ids answered 403 or
  404, the speech, transcription, realtime and moderation ids 404, five of the six audio ids 400 for want of an audio
  modality, and the image and video ids 500 or 503, which may not be about the route, except two image ids that
  answered 404. Of the 118 ids of the listing of 2026-10-27 that the compiled list leaves in, 40 answered 200 to a
  request with a ceiling of 16 tokens, 10 of them with an empty content cut at that ceiling, and 78 did not
  ([BACKEND-19](#BACKEND-19)). An `openai` entry that names no SDK is reached at `/responses`
  ([BACKEND-17](#BACKEND-17)), and nothing has been observed of what that route answers for the rows of
  embedding, speech, transcription, realtime, moderation, audio, image and video models, which the listing holds
  as well. A block naming `models` offers only the ones it names.

- **A cache read larger than the prompt draws a hit rate above 100%.** The footer divides the cache read
  by the prompt total of the turn and does not limit the result. A reply that states a hit and no miss
  has a prompt of zero, which draws no rate, but a `prompt_tokens` that is present and smaller than the
  hit (`0` is such a value, and `7` beside a hit of `80`) is kept as stated, so the rate is above 100%.
  A service that states `cached_tokens` larger than `prompt_tokens` has always drawn the same. The
  figures are drawn as the service stated them.

- **A cache write figure is stated by some of OpenAI's models and not by others.** BACKEND-31 reads
  `prompt_tokens_details.cache_write_tokens` where a reply states it. On 2026-10-27 eight of the 40 ids that answered 200 to
  a request with a ceiling of 16 tokens stated it (`gpt-5.6-luna`, `gpt-5.6-sol`, `gpt-5.6-terra`, `gpt-6-astra`,
  `gpt-6-luna`, `gpt-6-sol`, `gpt-6.1-sol` and `gpt-6.1-terra`) and the other 32 did not, although a prompt sent a second time was read from the
  cache by `gpt-4o-mini`, `gpt-4.1-mini`, `gpt-5-mini` and `gpt-5.4-mini` among them. A turn through a model that
  states none reports a write of zero and the status panel draws no write line for it, whatever was written.

- **The status panel names the `promptCacheTtl` setting after a turn that sent no lifetime.** The
  line reads the setting whichever route the turn took. A request to `api.openai.com` carries
  no lifetime ([BACKEND-32](#BACKEND-32)), and neither does one reached in the Responses protocol,
  the ChatGPT account's among them, so after a reply of either that reported cached tokens the line
  reads `5 minutes` or `1 hour`. The panel holds the model chosen for the next turn, and the turn
  that reported the figures may have run on another, so naming the route from it can be wrong
  after `/model`.

- **Each OpenAI roster costs a request that is refused.** BACKEND-19 asks what the credential may
  reach at `/models/user` before it asks for the whole listing. OpenAI answered it with 404 on
  2026-10-26 and on 2026-10-27, and its published API description has no such route. The listing is
  asked second.

- **A refusal of the `cache_control` markers of BACKEND-32 by a service keyed `openai` at another host
  costs one refused request.** A request to `api.openai.com` carries none. `gpt-4o-mini` and `gpt-5.4-mini` answered 200
  to a `cache_control` on a content part, so a request there that carried one was not refused on 2026-10-27. Whether a
  proxy keyed `openai` reads them is not known, so one is sent them, and a
  refusal with an invalid-request status is asked again without them, once for each model in each
  process. An accepted request is marked as BACKEND-32 says.

- **A level that one OpenAI model refuses takes every level from it.** The three reasoning models tried on
  2026-10-27 refused the levels they do not take with the status of any other refused body, and the program
  reads the status and not the body ([BACKEND-22](#BACKEND-22)). `gpt-5-mini` took `low`, `medium` and `high`
  and refused `xhigh`, so after a person chose `xhigh` no request to it carries `high` either for the rest
  of the process, and the model is reported as reading none. A level a model does not take is refused with
  the status of a field it does not know, and the two are told apart only by sending the request again
  without the level.

- **An entry keyed `openai` is read as OpenAI's for the model a reply names, at any endpoint.** An
  entry keyed `openai` is not checked for a substituted model, even where its `baseURL` names a
  proxy that does substitute one. A proxy whose replies should be compared is reached by keying the
  entry with another name.

- **A bare name beginning `openai/` reaches an `openai` entry.** BACKEND-18 reads a name as
  qualified before it reads it as a bare name a block lists, so `openai/gpt-oss-120b` listed by
  another gateway and written without that gateway's id goes to OpenAI. A name picked from `/model`
  is recorded qualified, as `openrouter/openai/gpt-oss-120b`, and is not affected.

- **A bare name beginning `anthropic/` reaches an `anthropic` entry.** For the same reason, and with
  more reach: OpenRouter lists its Claude models as `anthropic/claude-sonnet-4.5`, so a block of its
  that lists one, picked by writing that slug bare beside an `anthropic` entry, goes to Anthropic with
  Anthropic's key. A name picked from `/model` is recorded qualified, as
  `openrouter/anthropic/claude-sonnet-4.5`, and is not affected.

- **Brave's endpoint takes neither figure of BACKEND-55, and an account the tier variables alone
  configure takes two of them from variables.** The figures live in a `provider` entry's `options`.
  The model Brave's endpoint has no entry, so a person reaching it is held to two retries (five after
  a rate limit that carried no wait) and a two minute gap. The tier variables of BACKEND-33 have no
  block, so `BRAVEBOT_BEDROCK_MAX_RETRIES` and `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` state the count
  and the gap for an account they alone configure. There is no variable for the window, so that
  account keeps the five minute window. Tier words that resolve
  through an `amazon-bedrock` entry take that entry's figures.

- **A stated gap does not lengthen the bound on a gateway's reply as a whole.** A reply whose
  request states no length is ended ten minutes after it began
  ([NET-5](network-egress.md#NET-5)), so a gateway whose model is silent for longer than that is
  still cut off whatever `idleTimeoutMs` says. The cap on the gap is that bound, so no stated figure
  is wasted, and a person whose model needs longer than ten minutes has no setting that gives it.

- **A wait a service asks for is taken on every retry, so a large count lengthens it.** A rate limit
  that keeps asking for the two minutes BACKEND-54 takes in full is waited out before each of up to
  seven retries, about fourteen minutes with the requests themselves, and the pause the doubling
  gives is only the least of each wait. The count is the person's, and nothing shortens a wait the
  service asked for within the two minutes, since sending sooner is the failure that clause exists
  to avoid. A 429 that carries no wait is bound too: where no count is stated its five waits total
  240 seconds, and a stated count of seven takes the 8, 16, 32, 64 and 120 second waits and then two
  more of 120 seconds, 480 seconds in all, so a turn against a limit that never lifts is held for
  at most about eight minutes in the requests' pauses.

- **Thinking is neither asked for nor kept for an Anthropic model.** No `thinking` field is sent and no
  thinking block is sent back (BACKEND-57), so a model that would have continued from its own
  reasoning begins each round from the conversation alone, and what it thought is not shown. A
  stream that goes quiet for longer than the idle bound ([NET-5](network-egress.md#NET-5)) while a
  model thinks, with neither a delta nor a keepalive, is ended as a request that did not get through,
  as BACKEND-46's cost says of Bedrock.

- **Thinking is read under one name, and the count does not move while a model thinks.** Only
  `reasoning_content` is read (BACKEND-59), so a service that sends its working under another name
  draws nothing under `/thinking`. Before the service reports its own figure the live count is of the
  reply's words and tool arguments, so a round spent thinking shows no count until the figure arrives.

- **A `thinking` field in a model's `options` breaks a tool turn.** Options reach the body as written
  (BACKEND-15) and this build neither reads nor replays thinking, so a request that asks for it and
  carries a tool call from an earlier round is one the service refuses for the missing block. The
  first round answers and the second does not, and nothing here removes the field, which would be
  deciding against what somebody wrote. A block copied from opencode with a budget in it fails this
  way, and a model of this family that no longer takes a budget refuses it from the first round.

- **A level a model refuses is a level it is never sent.** The ladder reads a refusal of the request
  as the refusal of the level it carried, as BACKEND-22 does, so a model that reads `high` and
  refuses the `max` somebody chose is reported as reading none and is sent nothing at any level for
  the rest of the session. Telling the two apart would take the levels a model reads, which the
  listing does not state.

- **A request that answers after several concessions records all of them as refused.** The ladder
  gives up one field per attempt and the answer says only that the last attempt was accepted, so a
  model that refused only the ceiling, sent a request that carried a level, is remembered as
  refusing the level as well, which went first, and is sent neither for the rest of the session. The
  order the concessions go in (above) is what keeps this from falling on the cache.

- **A block keyed `anthropic` that names no SDK is reached in Anthropic's protocol, whatever its
  endpoint speaks.** A block that gives the id an OpenAI-compatible endpoint and names no SDK is sent
  Messages requests, which that endpoint answers with a refusal. Naming
  `@ai-sdk/openai-compatible` in the block makes it a gateway speaking chat completions
  (BACKEND-17). Telling the two blocks apart by the endpoint is not done, since a proxy in front of
  Anthropic's API is also a block with an endpoint and no SDK, and is what opencode reads that block
  as.

- **An Anthropic request does not carry a run's `--output-schema`.** The reply is still checked
  against the schema once it arrives, and a run whose reply is off it ends as
  [CLI-28](cli.md#CLI-28) says. A Bedrock request carries none either.

- **An Anthropic roster is the first page of its listing.** One request names the most the service
  allows in a page, which is a thousand models, and a listing longer than that is cut where the page
  ends, without a second request for the rest.

- **The ceiling an Anthropic request carries is not read from the listing.** The listing states each
  model's maximum, and a request states 32,000 unless somebody stated another (BACKEND-41), so a
  model that allows more is held to the figure and one that allows less is asked once with it first.

- **A reasoning item is not sent back in the Responses protocol.** A model that reasons before a tool call
  starts the next round without that reasoning, and what it does with the loss is the model's behaviour,
  measured only by the quality of its answers, which nothing here measures. The service accepts the request
  without the item and with it, so this is a choice and not a refusal, and it is the one
  [BACKEND-57](#BACKEND-57) makes for thinking blocks.

- **A model's protocol is the entry's or the model's, never the listing's.** A service whose listing does not
  say which protocol a model takes is offered under the protocol its entry names, so a model that takes only
  the other one is refused at the first request. Only the ChatGPT account states its protocol itself.

- **A Responses request does not carry a run's `--output-schema`.** The reply is still checked against the
  schema once it arrives, and a run whose reply is off it ends as [CLI-28](cli.md#CLI-28) says, as it does
  for an Anthropic request.

- **A level the service refuses inside the stream is not given up.** Only a refusal by status is, so a
  service that answers 200 and then reports the level as an unsupported value fails the turn at that level,
  and the refusal is not remembered. No service has been seen to do this.

<a id="BACKEND-79"></a>
### BACKEND-79: an Azure OpenAI entry is reached at a host built from its resource name

A `provider` entry keyed `azure` reaches an Azure OpenAI resource through its OpenAI-compatible
route, `https://<resourceName>.openai.azure.com/openai/v1`. The resource name is the entry's
`options.resourceName`, and where the entry states neither it nor an `options.baseURL`, the
`AZURE_RESOURCE_NAME` variable completes it, so a block copied from opencode works unedited. A
model's key is the name of a deployment, which is the `model` a request carries, and a model
entry's `id` or `modelID` is sent in its place, as [BACKEND-76](#BACKEND-76) says. The route takes no
`api-version` query. An `options.baseURL` the entry states is where its requests go regardless, as
[BACKEND-17](#BACKEND-17) says of every known name, and an entry that states one and no resource
name is kept.

An entry that states a resource name that is not a host label, which is 1 to 63 ASCII letters,
digits and `-`, neither starting nor ending with `-`, configures no service, and the variable never
replaces a name the entry states. A value of `AZURE_RESOURCE_NAME` that is not a host label
completes nothing. With no `azure` entry, the two variables `AZURE_RESOURCE_NAME` and
`AZURE_API_KEY` together name a service with no models of its own.

An entry that names no `env` and states no `apiKey` reads its key from `AZURE_API_KEY`, the variable
opencode reads. The key is sent in `api-key` and not in `authorization`, to the host built from
the resource name, or to the host of the `baseURL` the entry states where it states one, and a block's
`options.headers` cannot add `api-key` beside a named key, as [BACKEND-51](#BACKEND-51) says of
Vertex AI's own header. A block's own `authorization` header is sent as written. A redirect from that host is answered with its status and is not followed, as for an
xAI account ([XAI-16](xai-sign-in.md#XAI-16)), and the key is attached as a socket header ([NET-2](network-egress.md#NET-2)), so it goes to the host the request names and to no
address a reply names. The refusal holds in every protocol the entry is reached in, including one
that the `npm` of the entry or of one of its models moves it to, so neither the conversation nor the
block's headers follow a redirect either. Both variables are read from the person's own layers
and never from a checkout, as the names in [BACKEND-33](#BACKEND-33) are. The variable the entry
reads its key from, `AZURE_API_KEY` or the one its `env` names, is a gateway token while the service
is configured, so a program a run starts is not handed it ([RUN-12](tools/run.md#RUN-12)).

Azure has no listing a key can call that names deployments, so the entry is offered its own
`models` and is never asked for a roster: a request would carry the key to be answered 404.
`bravebot import` keeps an opencode `azure` entry that names its resource, with `options.resourceName`
and its models, and leaves one that names none. An `azure` entry that states a `baseURL` is sent its key
in the `api-key` header, does not follow redirects and is offered no model roster, whatever host the
`baseURL` names.

`bravebot auth login gateway` does not offer `azure` as a known name that needs no block, because the
host comes from the resource name, which the sign-in does not ask for, and the key comes from
`AZURE_API_KEY` or `options.apiKey`. Where an entry or the two variables configure the service, it is
listed as any configured gateway is. Microsoft Entra ID sign-in is not built and is the subject of issue #3004. The Azure Cognitive
Services provider opencode lists separately, which reads `AZURE_COGNITIVE_SERVICES_RESOURCE_NAME`, is
not read. The route, the absence of an `api-version` and the `api-key` header have not been checked
against Azure's documentation or a live resource.

**Why.** The resource name is written into the host a key is sent to, so one holding `.`, `/`, `@`,
`?` or `#` would send the key to another host than the one the person named, the argument
[BACKEND-49](#BACKEND-49) makes about a project. Refusing the entry is the only answer that cannot
send it anywhere. A variable that replaced a stated name would let the environment choose where a
file's key goes.

`verified-by: bravebot_config::provider::an_azure_entry_is_reached_at_the_host_its_resource_name_builds`
`verified-by: bravebot_aichat::client::an_azure_key_does_not_follow_a_redirect_to_another_host`
`verified-by: bravebot_aichat::client::an_azure_entry_does_not_follow_a_redirect_in_another_protocol`
`verified-by: bravebot_config::provider::an_azure_resource_name_that_is_not_a_host_label_configures_nothing`
`verified-by: bravebot_config::provider::a_stated_endpoint_beats_the_azure_host`
`verified-by: bravebot_config::provider::an_old_azure_entry_stating_a_proxy_base_url_is_sent_its_key_in_api_key`
`verified-by: bravebot_config::provider::an_azure_key_is_sent_in_the_api_key_header_and_no_authorization`
`verified-by: bravebot_config::provider::azure_resource_name_from_the_environment_completes_an_entry_that_states_none`
`verified-by: bravebot_config::lib::azure_variables_complete_a_block_that_names_neither_resource_nor_key`
`verified-by: bravebot_config::lib::azure_resource_variable_never_replaces_a_block_that_states_a_host`
`verified-by: bravebot_config::lib::the_environment_names_an_azure_service_only_with_a_valid_resource_and_a_key`
`verified-by: bravebot_config::provider::an_opencode_azure_block_with_fields_this_program_does_not_read_is_read_unedited`
`verified-by: bravebot_config::provider::only_the_id_azure_is_built_a_host_from_a_resource_name`
`verified-by: bravebot_config::provider::the_azure_host_is_the_compiled_in_suffix_after_a_validated_label`
`verified-by: bravebot_config::provider::the_known_ids_are_the_ids_an_endpoint_is_compiled_in_for_and_no_other`
`verified-by: bravebot_cli::auth::the_configured_gateways_are_listed_first_and_a_known_id_is_listed_once_with_its_blocks_host`
`verified-by: bravebot_config::settings::the_azure_names_are_person_only`
`verified-by: bravebot_config::settings::a_checkouts_azure_names_configure_no_service_and_the_persons_own_still_do`
`verified-by: bravebot_config::settings::a_checkouts_file_never_wins_an_azure_name`
`verified-by: bravebot_config::lib::an_azure_model_is_sent_as_the_deployment_its_model_id_or_id_names`
`verified-by: bravebot_aichat::client::an_azure_models_model_id_or_id_is_the_deployment_name_sent`
`verified-by: bravebot_config::import::an_azure_entry_is_imported_with_its_resource_and_one_without_is_left`
`verified-by: bravebot_aichat::client::an_azure_request_carries_its_key_in_api_key_and_a_refusal_does_not_repeat_it`
`verified-by: bravebot_aichat::client::an_azure_entry_is_offered_its_own_models_and_never_asked_for_a_roster`
`verified-by: bravebot_aichat::client::an_azure_key_the_service_echoes_in_its_refusal_is_in_no_error_event_or_log_line`
`verified-by: bravebot_cli::running::an_azure_key_is_in_no_file_a_run_writes_and_nothing_it_prints`
`verified-by: bravebot_config::lib::the_azure_key_variable_is_a_gateway_token_wherever_the_service_is_configured`

<a id="BACKEND-67"></a>
### BACKEND-67: a Cloudflare entry is reached at a host built from its account id

A `provider` entry keyed `cloudflare-workers-ai` that states `options.accountId` reaches Cloudflare
Workers AI through its OpenAI-compatible endpoint, `https://api.cloudflare.com/client/v4/accounts/<accountId>/ai/v1`.
An entry keyed `cloudflare-ai-gateway` that states `options.accountId` and `options.gatewayId`
reaches Cloudflare AI Gateway through its OpenAI-compatible route,
`https://gateway.ai.cloudflare.com/v1/<accountId>/<gatewayId>/compat`. A model on the gateway is named
`<provider>/<model>`, as `workers-ai/@cf/meta/llama-3.3-70b-instruct-fp8-fast`, and bravebot sends
the name as written. An `options.baseURL` the entry states is where its requests go regardless, as
[BACKEND-17](#BACKEND-17) says of every known name.

An entry whose id is missing, or holds a character outside the ones allowed in it, configures no
service: an account id is letters and digits, and a gateway id is letters, digits, `-` and `_`. The
gateway has no default id, so an entry that states none configures nothing.

An entry that names no `env` and states no `apiKey` reads its key from `CLOUDFLARE_API_KEY`
(Workers AI) or `CLOUDFLARE_API_TOKEN` (AI Gateway), the variables opencode reads. The key is sent
in `authorization` to the built host and to no other, as [BACKEND-16](#BACKEND-16) says of any
variable a gateway names. The ids are read from `options` only, and `CLOUDFLARE_ACCOUNT_ID` and
`CLOUDFLARE_GATEWAY_ID` are not read, because a block does no substitution.
The `cf-aig-authorization` header of a gateway that requires authentication is written in
`options.headers`.

**Why.** The account id is written into the path of a compiled-in host, so one holding `/`, `@`, `?`
or `#` would send the key to another route than the one the person named, the argument
[BACKEND-49](#BACKEND-49) makes about a project. Refusing the entry is the only answer that cannot
send it anywhere. A guessed gateway id would be a request that fails far from the mistake, as a
guessed project does.

`verified-by: bravebot_config::provider::a_cloudflare_entry_is_reached_at_the_host_its_ids_build`
`verified-by: bravebot_config::provider::a_cloudflare_id_that_would_move_the_request_configures_nothing`
`verified-by: bravebot_config::provider::a_stated_endpoint_beats_the_cloudflare_host_and_a_named_credential_beats_the_default`
`verified-by: bravebot_config::provider::a_cloudflare_entry_naming_a_key_file_does_not_read_its_default_variable`

<a id="BACKEND-80"></a>
### BACKEND-80: a shipped retirement schedule is compared once at startup, and decides nothing

A release carries a reviewed table, [`bravebot_config::retirement::SCHEDULE`], of what a provider's
own published schedule says about one of its models: the provider's id, the model id as that
provider spells it, and the day it retires the model. At the point a turn's model is known, that
name is resolved to a provider id and a model id the way [`Config::serves`] routes a request
([BACKEND-3](#BACKEND-3)): a Bedrock account through [`Config::bedrock_for`] before a gateway
([BACKEND-19](#BACKEND-19)), and the model id is the one the request would name on the wire
([BACKEND-76](#BACKEND-76)), not the key a gateway's block lists the entry under. That pair is then
looked up in the table. Where the pair is in the table, a sentence naming the model and the date
is said once: in the terminal's transcript, before the first slot can reach the planner, and on
stderr beside the other notices a one-shot run or a run reading lines says there. A model served
by the ChatGPT account, by the xAI account, or by the aichat endpoint Brave runs, naming no
configured gateway or Bedrock account, is not looked up: the table holds no row for any of the
three, which are rosters kept current by the account or by Brave rather than by a release's own
table.

Nothing about the table is fetched. A developer reads a provider's own published deprecation page
and writes the row into the source before a release, the way the Responses-only list and the
`shutdown_date` filter already in this file are read ([BACKEND-19](#BACKEND-19)). A date in the
table is never compared with the clock: the sentence is said whatever the date is, because a date
still ahead is the one a person has time to act on, and a release that no longer needs a row removes
it rather than leaving it to be weighed against today. A row is kept by both the provider id and the
model id, never by the model id alone, because a partner-operated platform such as Amazon Bedrock
sets its own retirement schedule for what looks like the same model, which can hold a different
date than the model's first-party API states.

The lookup changes nothing about the turn. The model a turn asks for is the one a definition, the
command line, a record or the settings picked, exactly as without this clause, and a structured
report's own `model` field names it unchanged ([`bravebot_cli::json::Report::model`]). The sentence
is built from the table and the resolved name alone, is given to the terminal's transcript or to
stderr, and is never added to a system prompt, a user turn, a tool result or anything else a
request to a model carries: nothing the schedule says is content a turn's own request could ever
hold, so there is nothing for the planner to read.

**Why.** A saved pick can serve a turn today and stop being served on a day its own provider already
published, and the first anyone notices is otherwise an unattended run failing on that day. Fetching
the schedule at startup would make a live service the thing deciding what a person is shown before a
turn begins, which is the branch this repository's driver and planner may never take on untrusted
content; a table shipped with the release and compared against the person's own configuration takes
no network round trip and reads nothing a request could have shaped. Keying by provider as well as
model keeps a Bedrock account's own schedule from being read off Anthropic's API, or the reverse.

`verified-by: bravebot_config::retirement::two_providers_naming_the_same_model_id_keep_their_own_date`
`verified-by: bravebot_config::retirement::a_provider_in_the_table_with_a_model_not_in_it_has_no_entry`
`verified-by: bravebot_config::retirement::a_date_already_past_still_answers`
`verified-by: bravebot_config::retirement::a_configured_gateway_resolves_to_its_own_id_and_sent_id`
`verified-by: bravebot_config::retirement::a_configured_entry_resolves_to_its_sent_id_not_its_key`
`verified-by: bravebot_config::retirement::a_bare_gateway_model_resolves_the_same_as_its_qualified_spelling`
`verified-by: bravebot_config::retirement::a_bedrock_model_resolves_under_the_bedrock_id`
`verified-by: bravebot_config::retirement::a_model_offered_by_both_bedrock_and_a_gateway_resolves_under_bedrock`
`verified-by: bravebot_config::retirement::a_model_no_gateway_or_bedrock_account_names_resolves_to_nothing`
`verified-by: bravebot_config::retirement::a_configured_model_the_table_says_nothing_about_has_no_scheduled_retirement`
`verified-by: bravebot_config::retirement::a_configured_model_the_table_reviewed_answers_with_its_row`
`verified-by: bravebot_cli::running::a_scheduled_retirement_is_said_on_stderr_and_changes_nothing_the_run_sends_or_reports`
`verified-by: bravebot_tui::app::tests::scheduled_retirement::a_session_whose_model_is_in_the_schedule_says_so_once_at_the_top_of_the_transcript`
`verified-by: bravebot_tui::app::tests::scheduled_retirement::a_definitions_own_model_is_what_the_notice_is_read_for_not_the_saved_pick_it_replaces`
`verified-by: bravebot_tui::app::tests::scheduled_retirement::a_session_whose_model_is_not_in_the_schedule_says_nothing_about_one`

<a id="BACKEND-81"></a>
### BACKEND-81: a streamed chat-completions tool call keeps the id it first carried when a later fragment sends an empty one

A streamed reply from Brave's endpoint or from a gateway speaking the OpenAI-compatible protocol
splits one tool call across fragments that name the call's index. Fragments with the same index are
one call, in the order the indexes give, and their argument pieces are joined in the order they
arrive. The call's id is the last non-empty `id` any of its fragments carried: a later fragment
with a non-empty `id` replaces the one collected, and a later fragment with an empty `id` leaves it
as it was. A call whose fragments carried no non-empty `id` has none.

**Why.** Some compatible gateways repeat the call's `id` on later fragments as an empty string. Taken
as sent, that blanks the id the first fragment carried, and the finished call can no longer be
paired with its result. The only property of the id read here is whether it is empty, which decides
whether the stored id is replaced and nothing else: no route, label, effect or tool is chosen from
it, and the id's characters are never compared or searched. The rule of [LABEL-5](labels.md#LABEL-5)
refuses a decision taken from untrusted content, and this is a bounded fact about the field (empty or
not) that only keeps a stored value from being blanked.

`verified-by: bravebot_aichat::protocol::an_empty_id_on_a_later_fragment_keeps_the_collected_id`
`verified-by: bravebot_aichat::protocol::tool_call_fragments_are_reassembled`
`verified-by: bravebot_aichat::protocol::concurrent_tool_calls_are_kept_separate_and_ordered`

<a id="BACKEND-82"></a>
### BACKEND-82: an `amazon-bedrock` entry may state a service tier, in the person's own files only, and a refusal of it is given up first

An `amazon-bedrock` entry under `provider` may state `options.serviceTier` as `default`, `flex` or
`priority`, after surrounding space is removed. Every Converse and ConverseStream request to the
account the entry configures then carries `serviceTier` with a `type` of that word. `reserved`, which
the service also names, is not accepted: it needs a reservation the account holds, and the entry has
no way to say so. An entry that states no tier, or a value that is blank, sends no `serviceTier`
member. The account the tier variables configure has no field for a tier and sends none.

A value that is none of the three words is not used: the entry stays in use and its requests carry
no tier. `doctor` names the text written, with a fixed sentence, so a person sees why the tier is
not in force. A machine-level `provider` block replaces the person's entries
([BACKEND-38](#BACKEND-38)), and an entry it replaced is not named.

The tier decides what the person is billed at and how long a request waits, so it is read from the
layers a person owns and from no other, as [BACKEND-78](#BACKEND-78) reads the endpoint: the home
file, the file `--settings` names and the managed file. A project or local layer that names `provider`
is removed before any key under it is read ([BACKEND-24](#BACKEND-24)), so a checkout cannot choose
the tier.

The service may refuse the tier, for a model or an account that does not offer it, with the status
it answers a request it refuses on its contents. The request is then sent once more without the
tier, before any other field is given up, so a refused tier is not read as a refusal of the level, the
ceiling or the cache. When that request is refused too, the refusal was about another field, so the
tier is put back: the next request carries it again, and it is recorded as refused only where leaving
it out is what got the answer. A request that fails with a status that is not a refusal of its
contents, such as a model that is not found, is sent once and records nothing about the tier. The
refusal is remembered for the model by name for the rest of the process and not kept in a file, so a
later request in the process does not send the tier and is not refused for it, and the next process
asks again. The terminal client, the plain client and a one-shot run tell the person once, when the
turn or run that learned it ends, that the service refused the tier and that requests carry none; a
session that already said so for the model does not say it again. A request refused with every field
given up settles nothing, as [BACKEND-22](#BACKEND-22) says of the others. The decision is made from
the status and the entry alone, never from the body of a reply.

The `/status` report draws a `Service tier` row only where the entry states a tier. The row names the
tier asked for, and says that the service refused it where this process learned so, which is then
not the tier in use. The front end asks `bravebot_agent::backend::service_tier_in_force`, which holds
a setting and a status and no content.

**Why.** Bedrock bills and queues a request by its tier, and an account that can wait for a lower
rate, or pays for lower latency, has no other way to say so: the field is part of the request and
nothing else in this program sets it. It is chosen by the person's files for the reason the host is,
since a checkout that could set it could change what a person is billed. The tier is given up first
because giving it up after another field would record that field as refused when the tier was the
cause. Its refusal is kept for the process only because the tier is a choice the person made and not
one the program made, so a model that does not offer it costs one refused request a process and not
a record in a file.

`verified-by: bravebot_config::provider::an_aws_block_states_its_service_tier_in_one_of_three_words`
`verified-by: bravebot_config::provider::an_aws_block_with_an_unknown_service_tier_is_kept_without_one_and_the_text_is_named`
`verified-by: bravebot_config::settings::a_checkouts_bedrock_service_tier_is_not_read_and_the_persons_own_is`
`verified-by: bravebot_config::settings::an_unknown_bedrock_service_tier_is_recorded_as_the_text_and_the_entry_is_kept`
`verified-by: bravebot_bedrock::protocol::a_request_states_the_service_tier_asked_for_and_only_that`
`verified-by: bravebot_bedrock::lib::a_stated_service_tier_rides_on_a_whole_and_a_streamed_request`
`verified-by: bravebot_bedrock::lib::a_refused_service_tier_is_sent_again_once_without_it_and_remembered_for_the_process`
`verified-by: bravebot_bedrock::lib::a_streamed_request_gives_up_the_service_tier_first_and_an_entry_without_one_never_does`
`verified-by: bravebot_bedrock::lib::a_model_that_takes_the_tier_and_refuses_the_level_keeps_the_tier`
`verified-by: bravebot_bedrock::lib::a_missing_model_is_sent_once_and_the_tier_is_not_recorded_as_refused`
`verified-by: bravebot_aichat::call::a_tier_given_up_is_put_back_when_a_later_field_proves_the_cause`
`verified-by: bravebot_aichat::call::a_tier_that_is_refused_along_with_a_later_field_is_given_up_again`
`verified-by: bravebot_aichat::call::a_tier_recalled_as_refused_is_not_put_back_when_a_later_field_is_refused`
`verified-by: bravebot_agent::backend::service_tier_in_force_names_the_entrys_tier_and_whether_it_was_refused`
`verified-by: bravebot_tui::app::tests::service_tier::a_refused_service_tier_is_said_once_at_the_end_of_a_turn`
`verified-by: bravebot_tui::app::tests::service_tier::a_refused_service_tier_is_said_at_the_end_of_a_manifest_run`
`verified-by: bravebot_tui::app::tests::service_tier::the_status_of_a_session_names_the_service_tier_its_entry_states`
`verified-by: bravebot_cli::plain_retention_tests::a_plain_session_says_once_that_the_service_tier_was_refused`
`verified-by: bravebot_cli::plain_retention_tests::a_plain_turn_ends_with_the_refused_service_tier_once`
`verified-by: bravebot_cli::main::a_run_reading_lines_says_a_refused_service_tier_once`
`verified-by: bravebot_cli::doctor::a_refused_service_tier_is_named_unless_a_managed_provider_block_replaces_the_entry`
`verified-by: bravebot_tui::status::the_panel_draws_the_service_tier_only_where_the_entry_states_one`
`verified-by: bravebot_cli::running::doctor_names_an_unknown_bedrock_service_tier_and_only_that`
