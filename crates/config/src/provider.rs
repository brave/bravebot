//! Configuration for reaching an OpenAI-compatible gateway.
//!
//! The `provider` block in `~/.bravebot/settings.json`, in opencode's shape, so a block copied out
//! of `opencode.json` configures this agent unedited. That constraint decides most of what follows:
//! nothing is required that opencode does not require, a field this crate adds is optional and is
//! written inside `options` (`options.keyFile` is one), and a field this crate does not know is read
//! past rather than refused.
//!
//! What this does not hold is a resolved credential. A block says where a token lives, in the
//! variables `env` names, in the file `options.keyFile` names or in `options.apiKey`, and it is read
//! when a request needs signing. A key `bravebot auth login gateway` stored for the block's id is a
//! further place. A block with none of them names no credential and is asked without one, which is
//! what a local Ollama wants.

use crate::settings::{object, positive};
use crate::{Secret, key_file};
use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

/// `url` as a report may print it: the userinfo of its authority dropped.
///
/// A `baseURL`, or an endpoint a variable or a settings `env` block names, may state credentials
/// (`https://user:token@host/v1`), and a report is pasted into issues. Only the authority is read
/// for an `@`, so one in a path or a query is kept.
pub fn without_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}{tail}")
}

/// The host of an authority and the port written after it, or the text that cannot be read as a
/// port.
///
/// A port is ASCII digits that fit a `u16`, which is what the transport reads. A `:` followed by
/// nothing, or by anything else, makes the client connect to the scheme's default port, which is
/// not the socket the url spells. The authority carries no userinfo. The one reading of a port
/// for an MCP declaration ([SERVERS-11](../../../docs/specs/mcp-servers.md#SERVERS-11)), a
/// provider `baseURL` and the endpoint variable
/// ([BACKEND-62](../../../docs/specs/backends.md#BACKEND-62)).
pub(crate) fn host_and_port(authority: &str) -> Result<(&str, Option<u16>), &str> {
    let (host, after) = match authority.strip_prefix('[') {
        // A bracketed IPv6 literal, whose colons are part of the address.
        Some(bracketed) => bracketed.split_once(']').ok_or(authority)?,
        None => authority.split_at(authority.find(':').unwrap_or(authority.len())),
    };
    match after.strip_prefix(':') {
        Some(digits) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => digits
            .parse::<u16>()
            .map(|port| (host, Some(port)))
            .map_err(|_| digits),
        Some(digits) => Err(digits),
        None if after.is_empty() => Ok((host, None)),
        None => Err(after),
    }
}

/// An endpoint whose authority writes a port that cannot be read.
///
/// What a report names, so the person can find the line: the text after the `:`, empty where
/// nothing follows it. Never the rest of the url, which may state credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortFault {
    /// The text written where the port belongs.
    pub port: String,
}

/// The fault in the port `url` writes, or `None` where it writes a readable one or none.
pub(crate) fn unreadable_port(url: &str) -> Option<PortFault> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    host_and_port(authority).err().map(|port| PortFault {
        port: port.to_string(),
    })
}

/// The endpoints known by the name a provider block gives them.
///
/// Here because the other tool resolves this from a registry it fetches, and a block copied out of it
/// therefore names an endpoint nowhere. Requiring `baseURL` of such a block is requiring a field that
/// tool does not, which is the one thing the borrowed shape is supposed to rule out.
///
/// Compiled in rather than fetched, and that is not an optimisation. This value is where a bearer
/// credential gets sent, so a service that could edit it could redirect somebody's token by answering
/// a request; see [routing.md](../../../docs/specs/routing.md). A table in the binary is a
/// destination somebody reviewed.
///
/// Short on purpose. An id that is not here is served by naming `baseURL`, which always works, so the
/// cost of an absent entry is a line of configuration rather than a broken gateway.
///
/// The third column is the variable the other tool reads that id's token from. A block copied out of
/// it relies on that variable without naming it, so an import names it for the block.
const KNOWN_ENDPOINTS: &[(&str, &str, &str)] = &[
    (
        "openrouter",
        "https://openrouter.ai/api/v1",
        "OPENROUTER_API_KEY",
    ),
    (OPENAI_ID, "https://api.openai.com/v1", "OPENAI_API_KEY"),
    (
        ANTHROPIC_ID,
        "https://api.anthropic.com/v1",
        "ANTHROPIC_API_KEY",
    ),
    ("deepseek", "https://api.deepseek.com", "DEEPSEEK_API_KEY"),
    (
        "fireworks-ai",
        "https://api.fireworks.ai/inference/v1",
        "FIREWORKS_API_KEY",
    ),
    (
        "moonshotai",
        "https://api.moonshot.ai/v1",
        "MOONSHOT_API_KEY",
    ),
    (
        "huggingface",
        "https://router.huggingface.co/v1",
        "HF_TOKEN",
    ),
    ("zai", "https://api.z.ai/api/paas/v4", "ZHIPU_API_KEY"),
    (
        "nebius",
        "https://api.tokenfactory.nebius.com/v1",
        "NEBIUS_API_KEY",
    ),
    (
        "baseten",
        "https://inference.baseten.co/v1",
        "BASETEN_API_KEY",
    ),
];

/// The id naming OpenRouter, which is reached at the endpoint compiled in for it.
pub(crate) const OPENROUTER_ID: &str = "openrouter";

/// The id naming OpenAI, which is reached at the endpoint compiled in for it.
///
/// Named apart from the table because a reply from it is read differently: see
/// [`Provider::answers_under_the_model_behind_an_alias`].
pub(crate) const OPENAI_ID: &str = "openai";

/// The models a chat completions route at OpenAI's own API cannot reach, because they take requests
/// through the Responses API alone ([BACKEND-19]).
///
/// OpenAI's own listing states no capability for a model, so this list is the only statement of
/// which ids that route cannot serve. On 2026-10-27 the route answered none of its ids with a 200
/// when each was asked once with one short message and a ceiling of 16 tokens, and named the
/// Responses API in its refusal of three of them ([BACKEND-19]). The ids are read from two public
/// documents:
///
/// - the `ResponsesOnlyModel` list under `ModelIdsResponses` in version 2.3.0 of `openai-openapi`;
/// - the model pages at `https://developers.openai.com/api/docs/models/<id>`, read on 2026-10-27
///   for each id of the listing of 2026-10-26. A page's Endpoints block marks an endpoint it does
///   not support in grey. An id is added where its page marks `v1/chat/completions` unsupported and
///   `v1/responses` supported, and marks no endpoint supported beyond those two and `v1/batch`, so a
///   model that the Images or Audio endpoints also serve is not added. A dated snapshot is added
///   where its alias is added, when the alias page lists the snapshot under Snapshots and the
///   snapshot has no page of its own.
///
/// Both change with a release, and the second is read from the markup of a page.
///
/// [BACKEND-19]: ../../../docs/specs/backends.md#BACKEND-19
const RESPONSES_ONLY_MODELS: &[&str] = &[
    "o1-pro",
    "o1-pro-2025-03-19",
    "o3-pro",
    "o3-pro-2025-06-10",
    "o3-deep-research",
    "o3-deep-research-2025-06-26",
    "o4-mini-deep-research",
    "o4-mini-deep-research-2025-06-26",
    "computer-use-preview",
    "computer-use-preview-2025-03-11",
    "gpt-5.5-pro",
    "gpt-5.5-pro-2026-04-23",
    "gpt-5-codex",
    "gpt-5-pro",
    "gpt-5-pro-2025-10-06",
    "gpt-5.1-codex-max",
    "gpt-daybreak-blue-latest",
    "gpt-daybreak-red-latest",
    "gpt-5.6-cyber",
    "gpt-rosalind-research",
    "gpt-5.1-codex",
    "gpt-5.1-codex-mini",
    "gpt-5.2-codex",
    "gpt-5.2-pro",
    "gpt-5.2-pro-2025-12-11",
    "gpt-5.3-codex",
    "gpt-5.4-pro",
    "gpt-5.4-pro-2026-03-05",
];

/// The models that search the web before every reply when they are asked over chat completions
/// ([LABEL-8], [BACKEND-19]).
///
/// A reply is labelled from the context this process built, which holds only where the model answers
/// from that context. A model on this list adds the pages its provider's search returns, so its
/// reply is not a function of the context and is not offered or requested over chat completions.
/// The list holds ids. The request keys that switch the service's search on are not here: the
/// chat-completions client does not merge them from a model's options ([BACKEND-15]).
///
/// OpenAI's web search guide, read on 2026-11-13, says that the Chat Completions search models
/// always search before responding and that search over the Responses API is a tool. Nothing in
/// this tree has exercised the claim against the service. `gpt-5-search-api` answered a chat
/// completion with 200 on 2026-10-27 ([BACKEND-19]). The two `-search-preview` ids answered that
/// they are deprecated on the same day and are listed because the guide names them.
///
/// [LABEL-8]: ../../../docs/specs/labels.md#LABEL-8
/// [BACKEND-19]: ../../../docs/specs/backends.md#BACKEND-19
/// [BACKEND-15]: ../../../docs/specs/backends.md#BACKEND-15
const RETRIEVING_MODELS: &[&str] = &[
    "gpt-5-search-api",
    "gpt-4o-search-preview",
    "gpt-4o-mini-search-preview",
];

/// The id a model of the ChatGPT account is qualified by
/// ([CHATGPT-9](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-9)).
///
/// Not the id of a gateway: where a `provider` entry has it, the entry keeps the name and no model
/// is the account's.
pub const CHATGPT_ID: &str = "chatgpt";

/// Where a ChatGPT account's model requests go
/// ([CHATGPT-2](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-2)).
///
/// A constant of the source. Nothing a settings file, a variable, a page or a reply says names
/// another, so the account's access token goes to this host and no other.
const CHATGPT_SERVING_HOST: &str = "https://api.openai.com/v1";

/// The variable that names a stand-in for the serving host, at `<base>/v1`, in a build with the
/// `test-hosts` feature. It is the one `bravebot_skus::chatgpt::STAND_IN` reads, so one stand-in
/// answers the sign-in and the requests. A build without the feature holds no code that reads it, and
/// a release build with it does not compile.
#[cfg(all(feature = "test-hosts", debug_assertions))]
pub const CHATGPT_STAND_IN: &str = "BRAVEBOT_TEST_CHATGPT_STAND_IN";

/// Where the account's requests go: [`CHATGPT_SERVING_HOST`], or in a build with the `test-hosts`
/// feature, a stand-in [`CHATGPT_STAND_IN`] names.
fn chatgpt_serving_host() -> String {
    #[cfg(all(feature = "test-hosts", debug_assertions))]
    if let Some(base) = std::env::var(CHATGPT_STAND_IN)
        .ok()
        .filter(|base| !base.is_empty())
    {
        return format!("{base}/v1");
    }
    CHATGPT_SERVING_HOST.to_string()
}

/// The id a model of the xAI account is qualified by
/// ([XAI-13](../../../docs/specs/xai-sign-in.md#XAI-13)).
///
/// Not the id of a gateway: where a `provider` entry has it, the entry keeps the name and no model
/// is the account's.
pub const XAI_ID: &str = "xai";

/// Where an xAI account's model requests go
/// ([XAI-1](../../../docs/specs/xai-sign-in.md#XAI-1)).
///
/// A constant of the source. Nothing a settings file, a variable, a page or a reply says names
/// another, so the account's access token goes to this host and no other.
const XAI_SERVING_HOST: &str = "https://api.x.ai/v1";

/// The variable that names a stand-in for the xAI serving host, at `<base>/v1`, in a build with the
/// `test-hosts` feature. It is the one `bravebot_skus::xai::XAI_STAND_IN` reads, so one stand-in
/// answers the sign-in and the requests. A build without the feature holds no code that reads it, and
/// a release build with it does not compile.
#[cfg(all(feature = "test-hosts", debug_assertions))]
pub const XAI_STAND_IN: &str = "BRAVEBOT_TEST_XAI_STAND_IN";

/// Where the account's requests go: [`XAI_SERVING_HOST`], or in a build with the `test-hosts`
/// feature, a stand-in [`XAI_STAND_IN`] names.
fn xai_serving_host() -> String {
    #[cfg(all(feature = "test-hosts", debug_assertions))]
    if let Some(base) = std::env::var(XAI_STAND_IN)
        .ok()
        .filter(|base| !base.is_empty())
    {
        return format!("{base}/v1");
    }
    XAI_SERVING_HOST.to_string()
}

/// The id naming Anthropic, which is reached at the endpoint compiled in for it, in the Messages
/// protocol rather than the chat completions one: see [`Provider::protocol`].
pub(crate) const ANTHROPIC_ID: &str = "anthropic";

/// The SDK an entry names to say that it is reached in the Messages protocol, as opencode names the
/// package that speaks it. An entry keyed `anthropic` is read this way without naming it; an entry
/// under any other id needs it, there being no compiled-in endpoint for an id of someone's choosing.
pub(crate) const ANTHROPIC_SDK: &str = "@ai-sdk/anthropic";

/// The version of Anthropic's API every request to it states.
///
/// A header the service requires, and a date rather than a release: it names the shape of the
/// request and reply, and a change to either is a new date. Compiled in because a request that left
/// it to configuration could be sent in a shape the reader here does not parse.
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// The header an Anthropic key travels in, which the service takes in place of `authorization`.
const ANTHROPIC_KEY_HEADER: &str = "x-api-key";

/// How many models Anthropic's listing is asked for in one page, the most it allows.
///
/// Its default is twenty, and the lineup is longer than that once the models still served but no
/// longer current are counted.
const ANTHROPIC_PAGE: u32 = 1000;

/// The id naming AWS Bedrock, which is reached by signing rather than by a bearer token.
///
/// The same id the other tool uses, so the block that configures it there configures it here. Its
/// endpoint is not in [`KNOWN_ENDPOINTS`] because there is no one endpoint: the host carries the
/// region, so it is built from `options.region` rather than looked up.
pub(crate) const AWS_PROVIDER_ID: &str = "amazon-bedrock";

/// The endpoint compiled in for `id`, where there is one.
pub(crate) fn known_endpoint(id: &str) -> Option<&'static str> {
    KNOWN_ENDPOINTS
        .iter()
        .find(|(known, _, _)| *known == id)
        .map(|(_, url, _)| *url)
}

/// The host and port the requests of `url` reach, in the form two spellings of one place share:
/// the host in lower case without one trailing dot, and the scheme's default port where none is
/// written. `None` for a url that is not `http` or `https`, or whose port is not a number.
///
/// The authority is read as [`without_userinfo`] reads it, so a `user:token@` is not part of the
/// host.
pub(crate) fn reached_at(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "https" => 443,
        "http" => 80,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let (host, port) = match authority.rsplit_once(':') {
        None => (authority, default),
        Some((host, "")) => (host, default),
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => {
            (host, port.parse().ok()?)
        }
        Some(_) => return None,
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    Some((host.to_ascii_lowercase(), port))
}

/// Every id [`known_endpoint`] has an endpoint for, in the order the table lists them.
///
/// Read from the table itself, so what a caller offers by name and what a session reaches by that
/// name are one list.
pub fn known_ids() -> impl Iterator<Item = &'static str> {
    KNOWN_ENDPOINTS.iter().map(|(id, _, _)| *id)
}

/// The id a local Ollama server's entry is written under, which the configuration guide's block uses.
pub(crate) const OLLAMA_ID: &str = "ollama";

/// The id a local LM Studio server's entry is written under.
pub(crate) const LMSTUDIO_ID: &str = "lmstudio";

/// The id a local llama-server's entry is written under.
pub(crate) const LLAMA_SERVER_ID: &str = "llama-server";

/// Every id a person writes a `provider` block under that bravebot itself recognises: the ones with
/// an endpoint compiled in ([`known_ids`]), the local servers the import reads, and the services
/// whose endpoint is built from the block's options.
///
/// The ChatGPT and xAI account ids are not here. A model qualified with either is served by the
/// account where no block has the id, so no block is needed for it.
pub fn service_ids() -> impl Iterator<Item = &'static str> {
    known_ids().chain([
        OLLAMA_ID,
        LMSTUDIO_ID,
        LLAMA_SERVER_ID,
        GOOGLE_VERTEX_ID,
        CLOUDFLARE_WORKERS_AI_ID,
        CLOUDFLARE_AI_GATEWAY_ID,
        AZURE_ID,
        AWS_PROVIDER_ID,
    ])
}

/// The name a service is written with where its block gives none, for the ids that have one.
///
/// Every place that names a provider reads [`Provider::display_name`], which ends here, so the
/// accounts list, the model list and the settings report spell a service the same way.
pub fn known_name(id: &str) -> Option<&'static str> {
    (id == "openrouter").then_some("OpenRouter")
}

/// The variable the other tool reads `id`'s token from, where the id is one compiled in.
pub(crate) fn known_variable(id: &str) -> Option<&'static str> {
    if id == GOOGLE_VERTEX_ID {
        return Some(crate::env_var::GOOGLE_API_KEY);
    }
    if id == AZURE_ID {
        return Some(crate::env_var::AZURE_API_KEY);
    }
    KNOWN_ENDPOINTS
        .iter()
        .find(|(known, _, _)| *known == id)
        .map(|(_, _, variable)| *variable)
}

/// The id naming Azure OpenAI, reached at a host built from `options.resourceName` or
/// `AZURE_RESOURCE_NAME`. The route and the header name below follow Azure's v1 API as understood
/// and are not checked against a live resource.
pub(crate) const AZURE_ID: &str = "azure";

/// The header Azure OpenAI reads a key from.
const AZURE_KEY_HEADER: &str = "api-key";

/// The id naming Cloudflare Workers AI, reached at a host built from `options.accountId`.
pub(crate) const CLOUDFLARE_WORKERS_AI_ID: &str = "cloudflare-workers-ai";

/// The id naming Cloudflare AI Gateway, reached at a host built from `options.accountId` and
/// `options.gatewayId`.
pub(crate) const CLOUDFLARE_AI_GATEWAY_ID: &str = "cloudflare-ai-gateway";

/// The id naming Google Vertex AI, which is reached through its OpenAI-compatible endpoint.
///
/// Not in [`KNOWN_ENDPOINTS`] for the reason Bedrock is not: the endpoint carries the project and
/// the location, so it is built from `options.project` and `options.location`.
pub const GOOGLE_VERTEX_ID: &str = "google-vertex";

/// The models a Vertex AI entry naming none is offered, since no listing will name them for a key.
///
/// Each was answered with a tool call, and answered again once the call came back with its result,
/// at the `global` endpoint on 2026-10-02. No preview is here: Google withdraws one without notice,
/// and a row that answers 404 stays in the picker until a release takes it out. Any model is still
/// reachable named qualified.
const VERTEX_MODELS: &[&str] = &[
    "google/gemini-3.1-flash-lite",
    "google/gemini-2.5-pro",
    "google/gemini-2.5-flash",
    "google/gemini-2.5-flash-lite",
];

/// The location Vertex AI is reached in where none is stated.
const VERTEX_DEFAULT_LOCATION: &str = "global";

/// Where Vertex AI express mode is reached: the native API, which takes a key and no project.
///
/// The URL names no region, and Google chooses where the request is served.
pub(crate) const VERTEX_EXPRESS_ENDPOINT: &str = "https://aiplatform.googleapis.com/v1";

/// The SDK an entry names to say that its stated endpoint takes Vertex's own API.
const VERTEX_SDK: &str = "@ai-sdk/google-vertex";

/// The SDK an entry names to say that its endpoint takes the Responses API, as opencode names the
/// package that speaks it.
pub(crate) const RESPONSES_SDK: &str = "@ai-sdk/openai";

/// The SDK an entry names to say that its endpoint takes chat completions, as opencode names the
/// package for a gateway that speaks it.
const CHAT_SDK: &str = "@ai-sdk/openai-compatible";

/// The SDKs an entry names to say that its endpoint takes Ollama's own API, as opencode names the
/// packages that speak it. Both take a `baseURL` ending in `/api`.
pub(crate) const OLLAMA_SDKS: [&str; 2] = ["ollama-ai-provider-v2", "ollama-ai-provider"];

/// The publisher a model named without one is taken to belong to.
const VERTEX_PUBLISHER: &str = "google";

/// The publisher and model of a generateContent path, if both are valid path segments.
fn generate_content_model_parts(model: &str) -> Option<(&str, &str)> {
    let (publisher, name) = model.split_once('/').unwrap_or((VERTEX_PUBLISHER, model));
    // Dots alone are a step up or in place, which a client resolves before it sends.
    let part_ok = |part: &str| {
        !part.chars().all(|c| c == '.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (part_ok(publisher) && part_ok(name)).then_some((publisher, name))
}

/// The header a Vertex AI key travels in.
///
/// The service refuses the same key as a bearer token, so this is where it goes instead of
/// `authorization`.
const VERTEX_KEY_HEADER: &str = "x-goog-api-key";

/// The context window a gateway model is assumed to have, in prompt tokens.
///
/// `limit.context` is optional, because opencode does not require it and a window is a property of
/// the model and the upstream serving it rather than of the person writing the file. Asked for, it
/// would be guessed at, and a guess in the file looks authoritative where a default does not.
///
/// Deliberately the same conservative figure Bedrock assumes, and for the same reason: being wrong
/// upward does not make compaction late, it removes it. [`crate::env_var::CONTEXT_BUDGET`] overrides
/// it for anyone who knows better.
pub const CONTEXT_WINDOW: u64 = crate::bedrock::CONTEXT_WINDOW;

/// The window an entry reached in Ollama's own protocol assumes, and the most it reads from the
/// server. Lower than [`CONTEXT_WINDOW`] because each request has the server allocate it, and the
/// memory a model is loaded with grows with it.
pub const OLLAMA_WINDOW: u64 = 65_536;

/// The window to ask Ollama for so that a conversation budgeted at `budget` has a quarter of it
/// over for the reply: the inverse of [`Provider::budget_in`]. Compaction looks at the last
/// round's prompt, so the next one passes the budget before it runs, and Ollama cuts the start of
/// a prompt longer than the window rather than refusing it.
pub fn ollama_window_for(budget: u64) -> u64 {
    budget.saturating_add(budget / 4)
}

/// One model a gateway offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// The key the block lists this model under. A person writes it after the gateway id
    /// ([BACKEND-18](../../../docs/specs/backends.md#BACKEND-18)).
    pub key: String,
    /// The id a request names: `modelID`, else `id`, else [`Model::key`]
    /// ([BACKEND-76](../../../docs/specs/backends.md#BACKEND-76)).
    pub id: String,
    /// The picker label: `name`, else [`Model::key`].
    pub name: String,
    /// The SDK this model's own requests are written for, where the file stated one, as opencode
    /// reads it on a model and not only on a provider.
    ///
    /// Outranks the entry's own `npm` for this model alone ([`Provider::protocol_for`],
    /// [BACKEND-61](../../../docs/specs/backends.md#BACKEND-61)), so one entry may offer one model
    /// over chat completions and another over the Responses API. `None` reads as the entry's own.
    pub npm: Option<String>,
    /// The protocol this model's own requests are written in, resolved once from [`Self::npm`]
    /// where it names one and from the entry's protocol otherwise.
    ///
    /// Not read directly: [`Provider::protocol_for`] is the one place this is read, so a model
    /// found by id and one that is not answer the same way.
    pub(crate) protocol: Protocol,
    /// The context window, where the file stated one.
    ///
    /// `None` reads as the provider's [`Provider::assumed_window`]. Kept distinct from a stated
    /// figure so that `doctor` can say which models are running on the default.
    pub context_window: Option<u64>,
    /// How long a reply this model may write, where the file stated it, out of the same `limit`
    /// block the window comes from and under the same rule.
    ///
    /// Read for the service that states a ceiling in every request, which is Anthropic's. Nothing
    /// else sends one, so for every other gateway it is carried and unused.
    pub output_limit: Option<u64>,
    /// How often a request to this model may be sent, where its own `options` states a figure.
    ///
    /// Read from the same `options` a request carries ([`Model::request_options`]), and read for
    /// nothing else. [`RequestsPerMinute::Unlimited`] is a model that stated `0`, which cancels the
    /// figure its entry stated. Resolved against the entry by
    /// [`Provider::requests_per_minute_for`].
    pub requests_per_minute: Option<RequestsPerMinute>,
    /// Whatever `options` held, merged into the request body. Except for the key names a client
    /// holds back (BACKEND-15) and, for `plugins` at a chat-completions or Responses gateway, the
    /// `id` of each entry, the program reads none of it.
    ///
    /// Opaque on purpose: a gateway's routing controls are its own invention, and a schema
    /// enumerating them is a schema that changes when the gateway adds a field. Trusted exactly as
    /// far as a variable the person exported would be, and no model output can reach it.
    pub options: Option<serde_json::Map<String, serde_json::Value>>,
    /// The named option sets a person may switch between, in the order the file listed them.
    ///
    /// Each is carried as `options` is and merged under it. A variant the file marked
    /// `"disabled": true` is not here, and neither is one whose body is not an object.
    pub variants: Vec<Variant>,
}

/// One named set of options a model may be asked with ([BACKEND-45](../../../docs/specs/backends.md#BACKEND-45)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// What a person types to pick it.
    pub name: String,
    /// Merged into the request body as `options` are, and read no further than they are.
    pub options: serde_json::Map<String, serde_json::Value>,
}

impl Model {
    /// The names a person may pick from, in the file's order.
    pub fn variant_names(&self) -> Vec<&str> {
        self.variants.iter().map(|it| it.name.as_str()).collect()
    }

    /// The options a request carries for this model when `variant` is the one chosen.
    ///
    /// The variant's own keys come first, so where it and `options` set one field the variant's
    /// wins: it is the more specific thing somebody said. A name the model has no variant for adds
    /// nothing, so a pick made for one model does not reach another. `None` where there is nothing
    /// to add.
    ///
    /// Two kinds of key are held back rather than passed on. The ones that are this program's own
    /// business: `requestsPerMinute` states how often a request may be sent, which is read here and
    /// must not be sent to a gateway that never asked for it. The ones that name a request's tools,
    /// which the chat-completions client skips, the fields the Responses client owns, and the ones
    /// that switch on the service's own web retrieval (BACKEND-15), since only a client knows the
    /// names its wire uses.
    pub fn request_options(
        &self,
        variant: Option<&str>,
    ) -> Option<serde_json::Map<String, serde_json::Value>> {
        let chosen = variant.and_then(|name| self.variants.iter().find(|it| it.name == name));
        let mut merged = chosen.map(|it| it.options.clone()).unwrap_or_default();
        for (key, value) in self.options.iter().flatten() {
            merged.entry(key.clone()).or_insert_with(|| value.clone());
        }
        merged.remove(REQUESTS_PER_MINUTE);
        (!merged.is_empty()).then_some(merged)
    }
}

/// The key that states how often a request may be sent, in a `provider` entry's `options` or in
/// one model's own.
///
/// Named here because the read of the figure and the removal of it from a request body both spell
/// it here, and a gateway must not be sent a field this program invented.
pub const REQUESTS_PER_MINUTE: &str = "requestsPerMinute";

/// How often a request may be sent, where a `provider` entry or one of its models states it.
///
/// Zero is a statement here rather than an absence, which is how the other figures in `options` are
/// read: on a model it means the entry's own figure does not apply to that model. A value that is
/// not a whole number states nothing at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestsPerMinute {
    /// No ceiling: a model that stated `0`, cancelling the figure its entry stated.
    Unlimited,
    /// At most this many requests in a minute, above zero.
    AtMost(u64),
}

impl RequestsPerMinute {
    /// How many requests a minute this statement holds a request to, where it holds it to one.
    ///
    /// Zero stated no ceiling, which is a model saying the figure above it does not apply to it, so
    /// this answers `None` for it. [`Provider::requests_per_minute_for`] and
    /// [`crate::bedrock::Bedrock::requests_per_minute_for`] both resolve their figure through it, so
    /// zero means the same thing to a gateway entry and to an AWS account.
    pub fn at_most(self) -> Option<u64> {
        match self {
            Self::AtMost(per_minute) => Some(per_minute),
            Self::Unlimited => None,
        }
    }
}

/// What `options.requestsPerMinute` states, where it states anything.
///
/// A whole number above zero is that many requests a minute. Zero is [`RequestsPerMinute::Unlimited`],
/// a statement rather than an absence. Anything else (a negative number, a fractional one, a string,
/// `true`, `null`, an array or an object) states nothing, so whatever the layer above said stays in
/// force, as `contextWindow` and the figures of [`Patience`] are read.
///
/// Public, and read for a gateway entry's `options`, for each of its models, for an AWS entry's
/// `options` and for each model an AWS entry lists, so a value that states nothing is handled the
/// same way at all four.
pub fn per_minute(value: Option<&serde_json::Value>) -> Option<RequestsPerMinute> {
    match value.and_then(serde_json::Value::as_u64) {
        Some(0) => Some(RequestsPerMinute::Unlimited),
        Some(per_minute) => Some(RequestsPerMinute::AtMost(per_minute)),
        None => None,
    }
}

/// The most times a request is sent again that a block may state.
///
/// The pauses the doubling from one second gives total 123 seconds at the cap, and none is longer
/// than 60, which stays inside the two minutes after which a service's own request to wait is
/// refused rather than waited out. A wait a service asks for is taken in place of the pause, so the
/// whole wait is bounded by this count and by that figure per retry.
pub const MAX_RETRIES: u32 = 7;

/// The longest gap between two pieces of a reply that a block may state, in milliseconds.
///
/// The bound on the whole of a reply of unstated length is ten minutes, so a longer gap could never
/// be the one that ended it.
pub const MAX_IDLE_TIMEOUT_MS: u64 = 600_000;

/// The longest window a block may state for sending a request again after its connection failed, in
/// milliseconds: one hour.
///
/// A longer window would keep a turn waiting on a network that has been down for a working day, which
/// is a state the person is better told about than waited on.
pub const MAX_RETRY_WINDOW_MS: u64 = 3_600_000;

/// How long a request is sent again after its connection failed, where a block states neither a
/// window nor a retry count.
///
/// Long enough for a machine to come back from sleep, a VPN to reconnect or a service to recover
/// from a short outage, and short enough that a person who is offline is told so within minutes.
pub const DEFAULT_RETRY_WINDOW: Duration = Duration::from_secs(5 * 60);

/// What a block states about repeating a request and about waiting on a reply gone quiet.
///
/// All three are plain numbers a person chose, and only ever set a count or a timer: the decision to
/// send a request again is still taken from the status or the failure that came back, never from
/// this. `None` is nothing stated, which the clients read as the figures they have always used. Read
/// out of the block's `options` for a gateway and for an AWS account alike, and so only from the
/// layers a `provider` block is read from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Patience {
    /// `options.maxRetries`: how many times a request is sent again, at most [`MAX_RETRIES`].
    ///
    /// Zero is a statement, not an absence: it sends each request once.
    pub max_retries: Option<u32>,
    /// `options.idleTimeoutMs`: how long a reply may go quiet before it is given up on, at most
    /// [`MAX_IDLE_TIMEOUT_MS`].
    pub idle_timeout: Option<Duration>,
    /// `options.retryWindowMs`: how long after its first failure a request whose connection failed
    /// is still sent again, at most [`MAX_RETRY_WINDOW_MS`].
    pub retry_window: Option<Duration>,
}

impl Patience {
    /// What a block's `options` state. A figure above its cap is the cap, as Codex reads its own;
    /// anything that is not a whole number, and a zero gap or window, states nothing.
    pub(crate) fn from_options(
        options: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Self {
        let stated = |key: &str| options.and_then(|options| options.get(key));
        Self {
            max_retries: Self::bounded_retries(
                stated("maxRetries").and_then(serde_json::Value::as_u64),
            ),
            idle_timeout: Self::bounded_idle_timeout(positive(stated("idleTimeoutMs"))),
            retry_window: positive(stated("retryWindowMs"))
                .map(|window| Duration::from_millis(window.min(MAX_RETRY_WINDOW_MS))),
        }
    }

    /// What the two variables of an account reached through the tier variables state
    /// ([BACKEND-33](../../../docs/specs/backends.md#BACKEND-33)): a retry count and an idle gap in
    /// milliseconds, held to the bounds the `options` of a block are. A value that is not a whole
    /// number, and a zero gap, states nothing, as it does in a block. No retry window has a variable,
    /// so none is stated and the default one applies where no count is.
    pub(crate) fn from_variables(max_retries: Option<&str>, idle_timeout_ms: Option<&str>) -> Self {
        let whole = |value: Option<&str>| value.and_then(|text| text.trim().parse::<u64>().ok());
        Self {
            max_retries: Self::bounded_retries(whole(max_retries)),
            idle_timeout: Self::bounded_idle_timeout(whole(idle_timeout_ms).filter(|gap| *gap > 0)),
            retry_window: None,
        }
    }

    /// A retry count held to [`MAX_RETRIES`]. Zero is a statement and a figure above the cap is the
    /// cap.
    fn bounded_retries(stated: Option<u64>) -> Option<u32> {
        stated.and_then(|retries| u32::try_from(retries.min(u64::from(MAX_RETRIES))).ok())
    }

    /// An idle gap held to [`MAX_IDLE_TIMEOUT_MS`]. `stated` is already known to be positive.
    fn bounded_idle_timeout(stated: Option<u64>) -> Option<Duration> {
        stated.map(|gap| Duration::from_millis(gap.min(MAX_IDLE_TIMEOUT_MS)))
    }

    /// How many requests are sent before a failure is the caller's: `default` where no retry count
    /// was stated, and one more than the count where one was.
    ///
    /// The count of every failure but a failed connection, which [`Patience::retry_window`] can
    /// extend.
    pub fn attempts(&self, default: u32) -> u32 {
        self.max_retries.map_or(default, |retries| retries + 1)
    }

    /// How long after its first failure a request whose connection failed, or that was told to try
    /// again later, is still sent again, in place of the count.
    ///
    /// The window the block stated. Where it stated none, [`DEFAULT_RETRY_WINDOW`], unless it
    /// stated a retry count: a person who chose a count has chosen how often a request is sent, and
    /// a window they did not ask for does not override it. `None` is no window, so the count alone
    /// decides.
    pub fn retry_window(&self) -> Option<Duration> {
        self.retry_window
            .or_else(|| self.max_retries.is_none().then_some(DEFAULT_RETRY_WINDOW))
    }
}

/// One header a block asked for, with the value as the file wrote it.
#[derive(Debug, Clone)]
pub struct Header {
    /// The name, lowercased. HTTP names are case-insensitive, so one spelling here makes a name
    /// written two ways one header rather than two.
    pub name: String,
    /// The value as the block wrote it, which may be an `{env:NAME}` reference rather than a value.
    ///
    /// A [`Secret`] for the reason [`Provider::api_key`] is one: the header a gateway wants is
    /// often a second credential, and a block reaches a person's screen whenever a diagnostic
    /// prints one or an assertion about one fails
    /// ([CRED-23](../../../docs/specs/credential-protection.md#CRED-23)).
    pub value: Secret,
}

/// Why a header a block named is not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderFault {
    /// A name this program sets itself, or one that says how the request is framed.
    Reserved,
    /// Not a header name: empty, or holding a character a name may not.
    NotAName,
    /// A value holding a line ending, a NUL or a character that is not sendable, which would end
    /// the header and let what follows start another.
    NotAValue,
    /// A value holding `{env:` or `{file:` as part of something longer, which is a substitution
    /// nothing here makes. Refused rather than sent, the unsubstituted text being what would go.
    Substitution,
}

/// The variable a whole-value `{env:NAME}` reference names.
///
/// The same form `crate::import` reads, so a value written for one path means the same on the
/// other. Whole-value only: a reference inside a longer string is refused at load rather than
/// sent with the braces still in it.
pub fn env_reference(value: &str) -> Option<&str> {
    let inner = value.strip_prefix('{')?.strip_suffix('}')?;
    if inner.contains(['{', '}']) {
        return None;
    }
    let name = inner.strip_prefix("env:")?.trim();
    (!name.is_empty()).then_some(name)
}

/// The path a whole-value `{file:path}` reference names.
///
/// An empty path is not a reference. A reference inside a longer string is not one either. Space
/// around the path is dropped, as the import reader drops it, so `{file:/k}` and `{file:/k }` name
/// the same file. A name that ends in a space is not one this notation can name.
pub(crate) fn file_reference(value: &str) -> Option<&str> {
    let inner = value.strip_prefix('{')?.strip_suffix('}')?;
    if inner.contains(['{', '}']) {
        return None;
    }
    let path = inner.strip_prefix("file:")?.trim();
    (!path.is_empty()).then_some(path)
}

/// Whether `value` holds `{env:` or `{file:` and is not one whole-value `{env:NAME}`.
///
/// `{env:}` and `{file:}` are this case: they name nothing, so they are not references, and the
/// braces would otherwise be stored as a token, a URL or a model id. A whole-value `{file:path}`
/// is one too. Only `options.apiKey` reads a file, and a host or a model would keep the braces.
///
/// A model id is not a host. [`refused_model_id`] is this plus a whole-value `{env:NAME}`, which
/// a request would otherwise send as the id. A host and the top-level `model` resolve that form.
pub(crate) fn embedded_substitution(value: &str) -> bool {
    if env_reference(value).is_some() {
        return false;
    }
    ["{env:", "{file:"]
        .iter()
        .any(|opening| value.contains(opening))
}

/// Why a host or a model was refused, when it was.
///
/// A whole-value `{file:path}` is a key file and nothing else. A whole-value `{env:NAME}` is a host
/// and the top-level model, so a host that is not one is a substitution inside a longer value.
pub(crate) fn refused_value(value: &str) -> Option<ValueFault> {
    if file_reference(value).is_some() {
        Some(ValueFault::Whole)
    } else if embedded_substitution(value) {
        Some(ValueFault::Substitution)
    } else {
        None
    }
}

/// Whether a model id is a substitution this program does not make, and why.
///
/// A whole-value `{env:NAME}` is resolved for a host and for the top-level `model`. A model listed
/// under a provider is sent as written, so the same form there would leave as the braces.
pub(crate) fn refused_model_id(value: &str) -> Option<ValueFault> {
    if env_reference(value).is_some() || file_reference(value).is_some() {
        Some(ValueFault::Whole)
    } else if embedded_substitution(value) {
        Some(ValueFault::Substitution)
    } else {
        None
    }
}

/// A field refused because the value held a reference this field does not read, inside a longer
/// string or as the whole value.
///
/// The value is not kept: a report names the field and nothing of what was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueField {
    /// `options.apiKey`.
    ApiKey,
    /// `options.baseURL`.
    BaseUrl,
    /// A model id under `models`, or the top-level `model` key.
    Model,
}

/// Why a field was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueFault {
    /// `{env:` or `{file:` inside a longer value, two references, or a reference that names nothing.
    Substitution,
    /// A whole-value reference in a field that does not read one. A host and the top-level `model`
    /// read `{env:NAME}`. Only `options.apiKey` reads `{file:path}`. A model listed under a
    /// provider reads neither.
    Whole,
}

/// The profile directory `~` in a `{file:path}` stands for.
///
/// `HOME`, then `USERPROFILE` on Windows, which is the profile a settings file is read from. Not
/// `BRAVEBOT_HOME`: that variable moves this program's own state directory. `Ok(None)` is no
/// variable. The first variable that is set decides. A value that is not text is
/// [`KeyFileFault::NotText`], and a later variable is not read in its place. A text-only lookup
/// would have dropped that value and then refused the path as one that is not absolute.
fn profile_directory(
    names: &[&str],
    lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> Result<Option<std::path::PathBuf>, KeyFileFault> {
    for name in names {
        match lookup(name) {
            Ok(value) if !value.is_empty() => return Ok(Some(std::path::PathBuf::from(value))),
            Ok(_) | Err(std::env::VarError::NotPresent) => {}
            Err(std::env::VarError::NotUnicode(_)) => return Err(KeyFileFault::NotText),
        }
    }
    Ok(None)
}

/// `path` with a leading `~` or `~/` replaced by the profile directory `lookup` names.
///
/// `~user` is left as written. No profile variable leaves `~` in place, and the result is then not
/// absolute. A profile directory that is not text is [`KeyFileFault::NotText`] rather than that
/// relative path: the two causes are not the same refusal.
pub(crate) fn expand_file_reference(
    path: &str,
    lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> Result<String, KeyFileFault> {
    let tilde = if path == "~" {
        None
    } else if let Some(rest) = path.strip_prefix("~/") {
        Some(rest)
    } else {
        return Ok(path.to_string());
    };
    match profile_directory(crate::settings::PROFILE_VARIABLES, lookup) {
        Ok(Some(home)) => Ok(match tilde {
            Some(rest) => home.join(rest).display().to_string(),
            None => home.display().to_string(),
        }),
        Ok(None) => Ok(path.to_string()),
        Err(fault) => Err(fault),
    }
}

/// Whether `value` is one a header can carry.
///
/// A line ending would end this header and let the rest of the value start another, which is a
/// block choosing headers nobody wrote down. A NUL and the other control characters are refused
/// with it because no service reads one and an intermediary may read several of them differently.
fn sendable(value: &str) -> bool {
    value
        .chars()
        .all(|c| c == '\t' || (c.is_ascii() && !c.is_ascii_control()))
}

/// Whether `name` holds only the characters an HTTP field name may.
fn a_field_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

/// The file a block's `options.keyFile` names, which holds the gateway token.
///
/// Held as written and read when a request needs the token ([`Provider::credential_and_source`]),
/// so a file replaced in an open session is the one the next request reads. The value is a string
/// the person wrote, and one pasted into the wrong field is the key itself, so a `Debug` prints
/// nothing of it and the buffer is overwritten when the block goes, as a token's is
/// ([CRED-23](../../../docs/specs/credential-protection.md#CRED-23)).
#[derive(Clone)]
pub struct KeyFile {
    written: String,
    /// Set only for a whole-value `{file:path}` that came from `options.apiKey`. `options.keyFile`
    /// is stored as the path alone, so the same text there is not read as a reference.
    from_api_key: bool,
}

impl KeyFile {
    fn new(written: &str) -> Self {
        Self {
            written: written.to_string(),
            from_api_key: false,
        }
    }

    /// A whole-value `{file:path}` from `options.apiKey`, braces kept.
    fn from_api_key(written: &str) -> Self {
        Self {
            written: written.to_string(),
            from_api_key: true,
        }
    }

    /// The token the file holds, read by [`key_file::read`].
    ///
    /// A value that is not an absolute path is refused before anything is read: it would otherwise
    /// name a file relative to wherever the program was started, which is not a place the person
    /// chose. `options.keyFile` does not expand `~`. A `{file:path}` does, and only here, through
    /// `lookup`: `~` and `~/` become the profile directory, and `~user` does not.
    pub fn read(
        &self,
        lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
    ) -> Result<Secret, KeyFileFault> {
        // A `{file:path}` written in `options.apiKey` keeps the braces until this read, so `~`
        // expands here. The same text in `options.keyFile` is a path, braces and all, and is
        // refused below as any other path that is not absolute. A profile directory that is not
        // text is refused here, before the path is judged absolute.
        let path = match self
            .from_api_key
            .then(|| file_reference(&self.written))
            .flatten()
        {
            Some(inner) => expand_file_reference(inner, lookup)?,
            None => self.written.clone(),
        };
        let path = std::path::PathBuf::from(path);
        if !path.is_absolute() {
            return Err(KeyFileFault::NotAbsolute);
        }
        key_file::read(&path).map_err(KeyFileFault::from)
    }
}

impl Drop for KeyFile {
    fn drop(&mut self) {
        crate::scrub(&mut self.written);
    }
}

impl fmt::Debug for KeyFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyFile(<withheld>)")
    }
}

/// Why the file a block's `options.keyFile` names gives no token.
///
/// Holds neither the path nor any text of the file, so a report of it cannot carry the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFileFault {
    /// The value is not an absolute path.
    NotAbsolute,
    /// A `{file:~/...}` named a profile directory whose value is not text.
    NotText,
    /// The file is missing, is not a regular file, cannot be read, or is not text.
    Unreadable,
    /// The file holds more than 4,096 bytes.
    TooLarge,
    /// The file holds nothing but whitespace.
    Empty,
    /// The file holds whitespace, a control character or a character outside ASCII inside the key.
    NotAKey,
}

impl From<key_file::Problem> for KeyFileFault {
    fn from(problem: key_file::Problem) -> Self {
        match problem {
            key_file::Problem::Unreadable => Self::Unreadable,
            key_file::Problem::TooLarge => Self::TooLarge,
            key_file::Problem::Empty => Self::Empty,
            key_file::Problem::NotAKey => Self::NotAKey,
        }
    }
}

/// One gateway, and the models it was configured to offer.
///
/// Not comparable, because one field is a credential and `Secret` refuses equality: an operator
/// answering a question about a token's bytes recovers them a guess at a time.
#[derive(Debug, Clone)]
pub struct Provider {
    /// The key this provider had in the block, which is what a picker row names it by.
    ///
    /// A term that cannot collide with a name a service chose for itself, which is what
    /// distinguishing two services offering the same model requires.
    pub id: String,
    /// What to show a person choosing, where the block said something friendlier than the id.
    pub name: Option<String>,
    /// Where to send requests, without a trailing slash, or a whole-value `{env:NAME}` resolved by
    /// [`Self::endpoint`].
    pub base_url: String,
    /// Variables that may hold the bearer token, in the order to try them.
    pub env: Vec<String>,
    /// A token written into the file directly.
    ///
    /// Supported because it is opencode's field, not because it is a good idea: a long-lived
    /// credential in a file is a credential in a file people paste into issues. Naming a variable in
    /// `env` keeps it wherever the person already keeps secrets.
    ///
    /// A [`Secret`] rather than a `String` so that the value is redacted wherever this block is
    /// printed, and so that the buffer holding it is cleared when the block goes
    /// ([CRED-23](../../../docs/specs/credential-protection.md#CRED-23)).
    pub api_key: Option<Secret>,
    /// The file `options.keyFile` names, which holds the token alone.
    ///
    /// A block naming one has said where its credential lives, so a file that gives no token is a
    /// token that is missing and the request is refused, with `options.apiKey` not read in its
    /// place ([`Credential::KeyFileUnusable`]). Read when a request needs it, after a variable and
    /// a stored key and before `apiKey`. The managed layer drops it where it drops `apiKey`.
    pub key_file: Option<KeyFile>,
    /// The key `bravebot auth login gateway` stored for this id, where one is.
    ///
    /// Never read out of the block: the store is a file of its own ([`crate::keys`]), and
    /// configuration fills this in by id once the blocks are read.
    pub stored_key: Option<Secret>,
    /// Whether the block states no endpoint and is reached at the host compiled in for its id, in
    /// [`KNOWN_ENDPOINTS`].
    ///
    /// That service refuses every request without a key, so a block of such an id naming no
    /// credential is not the person saying none is wanted ([BACKEND-16]).
    ///
    /// [BACKEND-16]: ../../../docs/specs/backends.md#BACKEND-16
    pub(crate) endpoint_compiled_in: bool,
    /// The models this provider offers, in the order the file listed them.
    ///
    /// Possibly empty, because opencode does not require `models`. A provider offering nothing is
    /// reported as such rather than guessed at: a gateway roster is too large and too fluid to
    /// enumerate, so the gateway is asked. A service with no listing to ask is offered
    /// [`Self::compiled_roster`] instead, which is never copied in here.
    pub models: Vec<Model>,
    /// The window every model of this provider is assumed to have, where `options.contextWindow`
    /// states one.
    ///
    /// For a server whose window is one setting for all its models, such as a local Ollama, and the
    /// only place to keep a figure where the block lists no models, since a block that lists models
    /// turns off the roster. A model's own `limit.context` outranks it.
    pub context_window: Option<u64>,
    /// How often a request to this gateway is sent again, and how long a reply that has gone quiet
    /// is waited on, where `options` states either.
    ///
    /// Nothing for an AWS entry: its account is what a client reaches and carries its own
    /// ([`crate::bedrock::Bedrock::patience`]), so the figures have one home.
    pub patience: Patience,
    /// How often a request to this gateway may be sent, where its `options` states a figure.
    ///
    /// The gateway's own figure, which a model's own outranks and a model stating `0` cancels
    /// ([`Provider::requests_per_minute_for`]). Nothing stated holds no request back.
    pub requests_per_minute: Option<RequestsPerMinute>,
    /// Whether a `provider` entry wrote this provider, as against the environment naming it.
    ///
    /// `options.maxRetries` is stated in an entry, so a failure line names that setting only where
    /// one exists ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
    pub(crate) written_in_entry: bool,
    /// Whether `options.setCacheKey` is `true`, so a chat-completions request carries a
    /// `prompt_cache_key` ([BACKEND-69](../../../docs/specs/backends.md#BACKEND-69)).
    ///
    /// Off unless the block says so: the value lets the host tie a session's requests together.
    pub set_cache_key: bool,
    /// A reply ceiling somebody exported, which outranks whatever the models state.
    ///
    /// Set where the account's own copy is, once the environment has been read: a block is parsed
    /// with none to consult. Only a service whose requests state a ceiling reads it.
    pub(crate) output_budget: Option<u64>,
    /// The protocol this entry's requests are written in: see [`Provider::protocol`].
    pub(crate) protocol: Protocol,
    /// The AWS account this entry reaches, where it names Bedrock rather than a gateway.
    ///
    /// Resolved here rather than by the caller because a request to Bedrock needs a region to sign
    /// for and a profile to resolve credentials from, and both are properties of this block.
    /// `None` for every other entry, which is reached as an OpenAI-compatible gateway.
    pub bedrock: Option<crate::bedrock::Bedrock>,
    /// The headers `options.headers` asked for, in the order the block listed them.
    ///
    /// Carried rather than resolved, on [BACKEND-16]'s footing for a token: a value may name a
    /// variable, and one read at startup is stale in a session where somebody exported another.
    /// [`Self::request_headers`] resolves them at the point a request needs them.
    ///
    /// Person-written, like every other name in a settings file, so nothing here is untrusted
    /// content and no decision is made on a byte a turn produced.
    ///
    /// [BACKEND-16]: ../../../docs/specs/backends.md#BACKEND-16
    pub headers: Vec<Header>,
    /// The names under `options.headers` this block will not send, with why.
    ///
    /// Kept rather than dropped for the reason `crate::settings::Settings::references_unread` is
    /// kept: a header somebody wrote and this program refuses is the one worth saying out loud,
    /// since a gateway that answers 401 says nothing about a line in a settings file.
    pub headers_refused: Vec<(String, HeaderFault)>,
    /// `options.apiKey`, `options.baseURL` or a model id refused because the value held a
    /// reference this field does not read, inside a longer string or as the whole value. The value
    /// is not kept.
    pub value_faults: Vec<(ValueField, ValueFault)>,
    /// The ids of a fetched roster this block offers and no others, where the block has a
    /// `whitelist`. `None` where it has none; `Some` of an empty list offers nothing.
    ///
    /// Applied to the rows a gateway lists, never to `models`, so it narrows what is offered and
    /// grants nothing ([BACKEND-68](../../../docs/specs/backends.md#BACKEND-68)).
    pub whitelist: Option<Vec<String>>,
    /// The ids of a fetched roster this block does not offer, from its `blacklist`, applied after
    /// [`Self::whitelist`].
    pub blacklist: Vec<String>,
}

/// The wire protocol a provider's requests are written in.
///
/// Which one is a fact about the service and not about the model, so it is read from the entry's
/// id: the endpoint compiled in for a name is the only place the protocol is known to match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// OpenAI's chat completions, which most gateways speak.
    ChatCompletions,
    /// Anthropic's Messages API.
    Messages,
    /// Google's native `generateContent` API, which Vertex AI express mode speaks.
    GenerateContent,
    /// OpenAI's Responses API, which an entry naming `@ai-sdk/openai` speaks, and an `openai`
    /// entry reached at OpenAI's own API
    /// ([BACKEND-61](../../../docs/specs/backends.md#BACKEND-61)).
    Responses,
    /// Ollama's own `/api/chat`, which an entry naming one of [`OLLAMA_SDKS`] speaks
    /// ([BACKEND-72](../../../docs/specs/backends.md#BACKEND-72)).
    Ollama,
}

impl Protocol {
    /// The model ID for quota accounting. A Google path may spell its default publisher implicitly;
    /// use the explicit spelling so both forms share a quota. Other protocols keep the sent ID.
    pub(crate) fn quota_id(self, sent: &str) -> Cow<'_, str> {
        if self == Self::GenerateContent
            && let Some((publisher, name)) = generate_content_model_parts(sent)
            && name == sent
        {
            return Cow::Owned(format!("{publisher}/{name}"));
        }
        Cow::Borrowed(sent)
    }
}

impl Provider {
    /// The service a stored ChatGPT sign-in reaches, spoken to in the Responses protocol
    /// ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)).
    ///
    /// Built by the same reading as an entry that names `@ai-sdk/openai`, from constants, so its
    /// route, protocol and header are the ones such an entry has. It names no variable, holds no key
    /// and lists no model: its token is the account's and its models are the account's.
    pub fn chatgpt_account() -> Self {
        let entry = serde_json::json!({
            "name": "ChatGPT",
            "npm": RESPONSES_SDK,
            "options": {"baseURL": chatgpt_serving_host()},
        });
        // Unpacks a literal built above, not a lookup of a key in settings, so `object` does not apply.
        let serde_json::Value::Object(entry) = entry else {
            unreachable!("a JSON object literal");
        };
        match Self::one(CHATGPT_ID, &entry) {
            Some(account) => account,
            None => unreachable!("an entry that states its endpoint is reachable"),
        }
    }

    /// The service a stored xAI sign-in reaches, spoken to in chat completions as every other
    /// gateway is ([XAI-15](../../../docs/specs/xai-sign-in.md#XAI-15)).
    ///
    /// Built by the same reading as an entry that states its endpoint, from constants. It names no
    /// variable, holds no key and lists no model: its token is the account's and its models are
    /// the account's.
    pub fn xai_account() -> Self {
        let entry = serde_json::json!({
            "name": "xAI",
            "options": {"baseURL": xai_serving_host()},
        });
        // Unpacks a literal built above, not a lookup of a key in settings, so `object` does not apply.
        let serde_json::Value::Object(entry) = entry else {
            unreachable!("a JSON object literal");
        };
        match Self::one(XAI_ID, &entry) {
            Some(account) => account,
            None => unreachable!("an entry that states its endpoint is reachable"),
        }
    }

    /// The service a known id reaches where no block names it, or `None` for an id that is not one
    /// of [`known_ids`].
    ///
    /// The reading of a block that holds no field, so its endpoint is the one a session reaches
    /// for `{"<id>": {}}` and cannot differ from it. `Self::one` alone would also accept an id such
    /// as `google-vertex` that has no entry in the table and builds from an empty entry, so the table
    /// is asked first.
    pub fn known(id: &str) -> Option<Self> {
        known_endpoint(id)?;
        Self::one(id, &serde_json::Map::new())
    }

    /// The Vertex AI service for `project` and `location`, with the entry that names it, or `None`
    /// where either is refused ([`vertex_entry`]).
    ///
    /// The service is read from the entry as a block would be, so the host a sign-in names for a
    /// key is the host a session sends it to. Not [`Self::known`], which Vertex AI is not: its
    /// endpoint is built from a project.
    pub fn google_vertex(
        project: Option<&str>,
        location: Option<&str>,
    ) -> Option<(Self, serde_json::Map<String, serde_json::Value>)> {
        let entry = vertex_entry(project, location)?;
        let provider = Self::one(GOOGLE_VERTEX_ID, &entry)?;
        Some((provider, entry))
    }

    /// Whether this is the `google-vertex` service.
    pub fn is_google_vertex(&self) -> bool {
        self.id == GOOGLE_VERTEX_ID
    }

    /// Whether this is Vertex AI express mode at Google's own host, which a request reaches with a
    /// key and no other credential ([BACKEND-58](../../../docs/specs/backends.md#BACKEND-58)).
    ///
    /// Not a project, which the Google Cloud CLI signs in ([BACKEND-65]), not an entry that states
    /// an endpoint of its own, which may need no key, and not an entry with an `authorization` or
    /// `x-goog-api-key` header of its own, which authenticates by that header.
    ///
    /// [BACKEND-65]: ../../../docs/specs/backends.md#BACKEND-65
    pub fn is_vertex_express(&self) -> bool {
        self.is_google_vertex()
            && self.protocol == Protocol::GenerateContent
            && self.base_url == VERTEX_EXPRESS_ENDPOINT
            && !self.headers.iter().any(|held| {
                held.name.eq_ignore_ascii_case("authorization")
                    || held.name.eq_ignore_ascii_case(VERTEX_KEY_HEADER)
            })
    }

    /// [`Self::credential_and_source`] as a report states it: an express entry that names no key is
    /// a key that is missing, since the service refuses a request with none, where a block of
    /// another gateway that names no credential needs none
    /// ([BACKEND-58](../../../docs/specs/backends.md#BACKEND-58)).
    ///
    /// The one answer `auth status`, the window and `doctor` give, so none of them can differ.
    pub fn credential_as_reported(
        &self,
        lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
    ) -> (Credential, Option<Source>) {
        match self.credential_and_source_reading(lookup) {
            (Credential::NotNeeded, _) if self.is_vertex_express() => (Credential::Absent, None),
            found => found,
        }
    }

    /// Every provider in a settings root, in the order the file listed them.
    ///
    /// Empty where the block is absent or shaped differently, on the same footing as the rest of the
    /// file: a half-typed settings file must not stop a session.
    ///
    /// A provider whose endpoint is neither stated nor known is dropped. Unlike a missing window
    /// there is nothing to assume: with no host there is no request to build, and inventing one
    /// produces failures far from the mistake.
    pub fn all(root: &serde_json::Map<String, serde_json::Value>) -> Vec<Self> {
        let Some(block) = object(root, "provider") else {
            return Vec::new();
        };
        block
            .iter()
            .filter_map(|(id, entry)| match entry {
                // Each value met while iterating the block, with no key to look it up by.
                serde_json::Value::Object(entry) => Self::one(id, entry),
                _ => None,
            })
            .collect()
    }

    /// The fields under `provider` refused because the value held `{env:` or `{file:` inside a
    /// longer string. The value is not returned.
    pub fn value_faults(
        root: &serde_json::Map<String, serde_json::Value>,
    ) -> Vec<(String, ValueField, ValueFault)> {
        let Some(block) = object(root, "provider") else {
            return Vec::new();
        };
        let mut faults = Vec::new();
        for (id, entry) in block {
            let Some(entry) = entry.as_object() else {
                continue;
            };
            let options = object(entry, "options");
            let written = |name: &str| {
                options
                    .and_then(|options| options.get(name))
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            };
            // A whole-value `{file:path}` is the key file, which `one` accepts. The same form in a
            // host or a model is a refusal, so this is the one field that keeps it.
            if written("apiKey").is_some_and(|value| {
                embedded_substitution(value) && file_reference(value).is_none()
            }) {
                faults.push((id.clone(), ValueField::ApiKey, ValueFault::Substitution));
            }
            if let Some(written) = written("baseURL")
                && let Some(fault) = refused_value(written)
            {
                faults.push((id.clone(), ValueField::BaseUrl, fault));
            }
            if let Some(serde_json::Value::Object(models)) = entry.get("models") {
                for (key, stated) in models {
                    let id_of = stated
                        .as_object()
                        .and_then(|model| {
                            string(model.get("modelID")).or_else(|| string(model.get("id")))
                        })
                        .or_else(|| stated.as_str().map(str::to_string));
                    let fault =
                        refused_model_id(key).or(id_of.as_deref().and_then(refused_model_id));
                    if let Some(fault) = fault {
                        faults.push((id.clone(), ValueField::Model, fault));
                    }
                }
            }
        }
        faults
    }

    /// The entries under `provider` that [`Self::all`] drops because the `baseURL` they state
    /// writes a port that cannot be read, with the text written there
    /// ([BACKEND-62](../../../docs/specs/backends.md#BACKEND-62)).
    ///
    /// Kept as a list of its own because `all` returns the entries that stand, and a dropped one
    /// is otherwise a gateway that is missing with nothing saying which line did it.
    pub fn refused(root: &serde_json::Map<String, serde_json::Value>) -> Vec<(String, PortFault)> {
        let Some(block) = object(root, "provider") else {
            return Vec::new();
        };
        block
            .iter()
            .filter(|(id, _)| id.as_str() != AWS_PROVIDER_ID)
            .filter_map(|(id, entry)| {
                // `entry` is a `Value` met while iterating the block, with no key to look it up by.
                let options = entry.as_object().and_then(|entry| object(entry, "options"));
                let fault = unreadable_port(stated_endpoint(options)?)?;
                Some((id.clone(), fault))
            })
            .collect()
    }

    /// The region the `amazon-bedrock` entry under `provider` states when it is not spelled as one,
    /// which is why [`Self::all`] drops the entry ([BACKEND-33](../../../docs/specs/backends.md#BACKEND-33)).
    ///
    /// A blank region is no region, as it is for the entry itself, and is not a refusal.
    pub fn refused_region(
        root: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<crate::bedrock::RegionFault> {
        let entry = object(root, "provider")?
            .get(AWS_PROVIDER_ID)?
            .as_object()?;
        let region = string(object(entry, "options")?.get("region"))?;
        (!crate::bedrock::is_region(&region)).then_some(crate::bedrock::RegionFault { region })
    }

    /// Why the `amazon-bedrock` entry under `provider` states an `endpoint` or `baseURL` that
    /// [`Self::all`] does not use, which is why it drops the entry
    /// ([BACKEND-78](../../../docs/specs/backends.md#BACKEND-78)).
    ///
    /// Only for an entry with a region it keeps otherwise: a region that is not spelled as one is
    /// [`Self::refused_region`]'s to report, and an entry with no region is not a Bedrock entry.
    /// The rule broken and never the value, which may state credentials.
    pub fn refused_bedrock_endpoint(
        root: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<crate::bedrock::EndpointFault> {
        let entry = object(root, "provider")?
            .get(AWS_PROVIDER_ID)?
            .as_object()?;
        let options = object(entry, "options")?;
        if !crate::bedrock::is_region(&string(options.get("region"))?) {
            return None;
        }
        crate::bedrock::endpoint_authority(stated_bedrock_endpoint(Some(options))?).err()
    }

    /// One entry under `provider`, or `None` where it does not describe a reachable service.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each way a provider entry names its endpoint"
    )]
    fn one(id: &str, entry: &serde_json::Map<String, serde_json::Value>) -> Option<Self> {
        let options = object(entry, "options");

        if id == AWS_PROVIDER_ID {
            return Self::aws(id, entry, options);
        }
        let stated = stated_endpoint(options);
        // The client connects to the scheme's default port for a `:` it cannot read a port after,
        // and a request there carries no credential. The entry is dropped and named by
        // [`Self::refused`].
        if stated.is_some_and(|url| {
            env_reference(url).is_none()
                && !embedded_substitution(url)
                && unreadable_port(url).is_some()
        }) {
            return None;
        }
        let npm = string(entry.get("npm"));
        let mut protocol = protocol_of(id, npm.as_deref(), stated);
        let project = string(options.and_then(|options| options.get("project")));
        // A Vertex entry naming no project is the express mode of the native API, which needs the
        // key alone. One that states an endpoint of its own keeps speaking chat completions there
        // unless it names the SDK that says the endpoint takes Vertex's own API, so a proxy written
        // for the OpenAI-compatible route is not sent a request it cannot read.
        if id == GOOGLE_VERTEX_ID
            && project.is_none()
            && (stated.is_none() || npm.as_deref() == Some(VERTEX_SDK))
        {
            protocol = Protocol::GenerateContent;
        }
        // Read before the block's own headers are, so a header that would collide with one a
        // model's own protocol fixes, not only the entry's, is refused: a model's `npm` may move
        // its own requests to a protocol the entry's own headers were never checked against
        // ([`Provider::protocol_for`]).
        let (models, refused_model) = models(entry.get("models"), id, stated, protocol, true);
        // A stated endpoint wins, so a block pointing a known name at a proxy or a private
        // deployment reaches the host it named rather than the one compiled in.
        //
        // The file a token is read from. A blank value or one that is not a string is read as not
        // written, as a blank `apiKey` is. Any other value names a credential, even one that is not
        // a path a file can be read from, so that it is refused when a request needs it and never
        // read as the person saying the gateway wants none.
        // A value holding `{env:` or `{file:` inside a longer string is still a path that was
        // named. It is not a file that can be read, and dropping it would make the block look like
        // it named no credential. The request refuses it as a path that is not absolute.
        let key_file = options
            .and_then(|options| string(options.get("keyFile")))
            .map(|written| KeyFile::new(&written));
        let api_key_written = options.and_then(|options| string(options.get("apiKey")));
        let mut value_faults = refused_model.into_iter().collect::<Vec<_>>();
        // `options.keyFile` is the file when both are written. The braces are then not a second file.
        let (key_file, api_key) = match (key_file, api_key_written.as_deref()) {
            (Some(file), Some(written)) if file_reference(written).is_some() => (Some(file), None),
            // The variable is appended below, so it is read before the file. The braces are not a token.
            (Some(file), Some(written)) if env_reference(written).is_some() => (Some(file), None),
            (Some(file), Some(written))
                if embedded_substitution(written) && file_reference(written).is_none() =>
            {
                value_faults.push((ValueField::ApiKey, ValueFault::Substitution));
                (Some(file), None)
            }
            (Some(file), Some(written)) => (Some(file), Some(Secret::new(written))),
            (Some(file), None) => (Some(file), None),
            (None, Some(written))
                if embedded_substitution(written) && file_reference(written).is_none() =>
            {
                value_faults.push((ValueField::ApiKey, ValueFault::Substitution));
                (None, None)
            }
            (None, Some(written)) => match file_reference(written) {
                Some(_) => (Some(KeyFile::from_api_key(written)), None),
                None => match env_reference(written) {
                    Some(_) => (None, None),
                    None => (None, Some(Secret::new(written))),
                },
            },
            (None, None) => (None, None),
        };
        let mut env = names(entry.get("env"));
        if api_key.is_none()
            && let Some(written) = options.and_then(|options| string(options.get("apiKey")))
            && let Some(name) = env_reference(&written)
            && !env.iter().any(|held| held == name)
        {
            env.push(name.to_string());
        }
        // The credential header is this provider's own, whichever one `credential_header` chooses,
        // and a block naming a credential has already said how the request authenticates. Settled
        // here rather than in the parse so that Vertex refuses `x-goog-api-key` and nothing else
        // has to know that is the name. A model whose own protocol differs from the entry's takes
        // its credential in another header too, so every one a listed model may reach is refused
        // beside the entry's own.
        let names_a_credential = !env.is_empty()
            || key_file.is_some()
            || api_key.is_some()
            || value_faults
                .iter()
                .any(|(field, _)| *field == ValueField::ApiKey);
        let (credential_names, fixed_names) = names_refused(id, protocol, &models);
        let (headers, headers_refused) = header_entries(
            options.and_then(|options| options.get("headers")),
            &credential_names,
            names_a_credential,
            &fixed_names,
        );
        let endpoint_compiled_in = stated.is_none()
            && id != GOOGLE_VERTEX_ID
            && id != AWS_PROVIDER_ID
            && known_endpoint(id).is_some();
        let base_url = match stated {
            Some(url) if embedded_substitution(url) => {
                value_faults.push((ValueField::BaseUrl, ValueFault::Substitution));
                String::new()
            }
            _ => base_url_for(id, protocol, stated, project.as_deref(), options)?,
        };
        if base_url.is_empty() {
            return None;
        }
        let base_url = base_url.trim_end_matches('/').to_string();

        Some(Self {
            id: id.to_string(),
            name: string(entry.get("name")),
            base_url,
            env: match (env, default_key_variable(id)) {
                (named, Some(default))
                    if named.is_empty()
                        && !names_a_credential
                        && (stated.is_none() || id == AZURE_ID) =>
                {
                    vec![default.to_string()]
                }
                (named, _) => named,
            },
            api_key,
            key_file,
            stored_key: None,
            endpoint_compiled_in,
            models,
            context_window: options.and_then(|options| positive(options.get("contextWindow"))),
            patience: Patience::from_options(options),
            requests_per_minute: options
                .and_then(|options| per_minute(options.get("requestsPerMinute"))),
            written_in_entry: true,
            set_cache_key: options
                .and_then(|options| options.get("setCacheKey"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            output_budget: None,
            protocol,
            bedrock: None,
            headers,
            headers_refused,
            value_faults,
            whitelist: id_list(entry.get("whitelist")),
            blacklist: names(entry.get("blacklist")),
        })
    }

    /// The `azure` entry under `provider`, kept so that `AZURE_RESOURCE_NAME` can complete it
    /// ([`Self::azure_from_environment`]).
    pub(crate) fn azure_entry(
        root: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<serde_json::Map<String, serde_json::Value>> {
        object(root, "provider")?
            .get(AZURE_ID)?
            .as_object()
            .cloned()
    }

    /// The Azure OpenAI service the environment names, where it names one.
    ///
    /// `pending` is the entry [`Self::azure_entry`] kept. An entry that states a `baseURL` or a
    /// `resourceName` is read as written and never completed, so a stated name that is not a host
    /// label configures nothing. Otherwise it is completed with the resource
    /// `AZURE_RESOURCE_NAME` names, and a value that is not a host label completes nothing. With no
    /// entry the service is named by the resource and a key together, and has no models of its own.
    /// The key variable is the entry's own, so an exported key is read again when a request needs
    /// it.
    pub(crate) fn azure_from_environment(
        pending: Option<&serde_json::Map<String, serde_json::Value>>,
        lookup: &impl Fn(&str) -> Option<String>,
    ) -> Option<Self> {
        if let Some(entry) = pending {
            let options = object(entry, "options");
            if ["baseURL", "resourceName"]
                .iter()
                .any(|name| options.is_some_and(|o| o.contains_key(*name)))
            {
                return None;
            }
        }
        let filled = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let resource = filled(crate::env_var::AZURE_RESOURCE_NAME)?;
        let resource = resource.trim();
        azure_endpoint(Some(resource))?;
        let mut entry = pending.cloned().unwrap_or_default();
        if pending.is_none() {
            filled(crate::env_var::AZURE_API_KEY)?;
        }
        let mut options = match entry.remove("options") {
            Some(serde_json::Value::Object(options)) => options,
            _ => serde_json::Map::new(),
        };
        options.insert("resourceName".to_string(), resource.into());
        entry.insert("options".to_string(), serde_json::Value::Object(options));
        let mut provider = Self::one(AZURE_ID, &entry)?;
        if provider.api_key.is_none()
            && provider.key_file.is_none()
            && provider.env == [crate::env_var::AZURE_API_KEY]
        {
            provider.api_key = filled(crate::env_var::AZURE_API_KEY).map(|mut key| {
                let token = Secret::new(key.trim());
                crate::scrub(&mut key);
                token
            });
        }
        provider.written_in_entry = pending.is_some();
        Some(provider)
    }

    /// The Vertex AI service the environment names, where it names one.
    ///
    /// A project that is set has to be one the service's host can be built from, and a service is
    /// named by a key, a project or both. A key with no project is express mode, which the native
    /// API serves with the key alone; a project with no key is signed in by the Google Cloud CLI
    /// ([BACKEND-65]). The entry names `GOOGLE_API_KEY` in `env`, so an exported key is read again when a request needs it, and
    /// holds the value `lookup` found for the case where the key lives only in a settings file.
    pub(crate) fn from_environment(lookup: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let filled = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let token = filled(crate::env_var::GOOGLE_API_KEY).map(|mut key| {
            let token = Secret::new(key.trim());
            crate::scrub(&mut key);
            token
        });
        let (base_url, protocol) = match filled(crate::env_var::GOOGLE_CLOUD_PROJECT) {
            Some(project) => {
                let location = filled(crate::env_var::VERTEX_LOCATION);
                let base_url =
                    vertex_endpoint(Some(project.trim()), location.as_deref().map(str::trim))?;
                (base_url, Protocol::ChatCompletions)
            }
            // Express mode takes a key and nothing else.
            None if token.is_some() => (
                VERTEX_EXPRESS_ENDPOINT.to_string(),
                Protocol::GenerateContent,
            ),
            None => return None,
        };

        Some(Self {
            id: GOOGLE_VERTEX_ID.to_string(),
            name: None,
            base_url,
            env: vec![crate::env_var::GOOGLE_API_KEY.to_string()],
            api_key: token,
            key_file: None,
            stored_key: None,
            endpoint_compiled_in: false,
            models: Vec::new(),
            context_window: None,
            patience: Patience::default(),
            requests_per_minute: None,
            written_in_entry: false,
            set_cache_key: false,
            output_budget: None,
            protocol,
            bedrock: None,
            headers: Vec::new(),
            headers_refused: Vec::new(),
            value_faults: Vec::new(),
            whitelist: None,
            blacklist: Vec::new(),
        })
    }

    /// One entry naming AWS Bedrock.
    ///
    /// A region is what this requires and all it requires, being what the host is built from and
    /// what a signature is bound to. The entry names no credential and nothing here reads one: a
    /// `profile` selects which set of AWS credentials signs, exactly as the tier variables' own does,
    /// and a Bedrock API key in `AWS_BEARER_TOKEN_BEDROCK` is sent in place of a signature for the
    /// entry as it is for the tier variables' account (BACKEND-77).
    fn aws(
        id: &str,
        entry: &serde_json::Map<String, serde_json::Value>,
        options: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Option<Self> {
        let region = string(options?.get("region"))?;
        let profile = string(options.and_then(|options| options.get("profile")));
        // An endpoint that is stated and cannot be used configures nothing, as an unusable region
        // does: the entry is not held, rather than held and sending to the regional host a person
        // meant to avoid ([`Self::refused_bedrock_endpoint`] names it).
        let endpoint = match stated_bedrock_endpoint(options) {
            Some(url) => Some(crate::bedrock::endpoint_authority(url).ok()?),
            None => None,
        };
        // Bedrock is reached on its own signed protocol, never through `Protocol`, so a model's own
        // `npm` has nothing to outrank here.
        let (models, model_fault) = models(
            entry.get("models"),
            id,
            None,
            Protocol::ChatCompletions,
            false,
        );
        let entries = bedrock_entries(entry.get("models"));
        let rates = bedrock_rates(entry.get("models"));
        let bedrock = crate::bedrock::Bedrock::from_provider(region, profile, entries)?
            .with_endpoint(endpoint)
            .with_patience(Patience::from_options(options))
            // The same key the gateway path reads, stated once for the account and once for each
            // model the block lists, which is what an AWS entry has in place of a gateway's entry
            // figure.
            .with_requests_per_minute(
                options.and_then(|options| per_minute(options.get("requestsPerMinute"))),
                rates,
            );
        // Bedrock takes a signature over the request and the headers it is computed across, so a
        // header added from a file would either be left out of the signature or change what was
        // signed. Every name an AWS entry writes is refused for that reason rather than some of
        // them.
        let headers_refused = header_names(options.and_then(|options| options.get("headers")))
            .map(|name| (name, HeaderFault::Reserved))
            .collect();

        Some(Self {
            id: id.to_string(),
            name: string(entry.get("name")),
            base_url: format!("https://{}", bedrock.host()),
            env: Vec::new(),
            api_key: None,
            key_file: None,
            stored_key: None,
            endpoint_compiled_in: false,
            models,
            context_window: None,
            patience: Patience::default(),
            requests_per_minute: options
                .and_then(|options| per_minute(options.get("requestsPerMinute"))),
            written_in_entry: true,
            set_cache_key: false,
            output_budget: None,
            protocol: Protocol::ChatCompletions,
            bedrock: Some(bedrock),
            headers: Vec::new(),
            headers_refused,
            value_faults: model_fault.into_iter().collect(),
            whitelist: None,
            blacklist: Vec::new(),
        })
    }

    /// The protocol this provider's requests are written in.
    ///
    /// Chat completions, except for an `anthropic` entry, which is reached in the Messages protocol
    /// as opencode reaches it unless the entry names the OpenAI-compatible SDK, and an entry under
    /// any other id that names the Anthropic SDK, which is reached there too. A block copied out of
    /// opencode says which it is in the same field, and an entry that was a gateway of its own
    /// under this name keeps that reading by naming the SDK.
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// The protocol the model listed under `key` has its own requests written in: its own `npm`
    /// where the block names one on it, which outranks the entry's, and [`Self::protocol`]
    /// otherwise ([BACKEND-61](../../../docs/specs/backends.md#BACKEND-61)).
    ///
    /// Read by the map key, not the sent id: two keys may share one sent id and still speak
    /// different protocols, as they may hold different options
    /// ([BACKEND-76](../../../docs/specs/backends.md#BACKEND-76)).
    ///
    /// A name this block does not list is not a model it can answer this about: a row a listing
    /// fetched cannot say which protocol it takes, so it is offered under the entry's.
    pub fn protocol_for(&self, key: &str) -> Protocol {
        self.model(key)
            .map_or(self.protocol, |model| model.protocol)
    }

    /// Whether a `provider` entry wrote this provider, so `options.maxRetries` has a place to be
    /// stated. False for the Vertex service the environment names.
    pub fn written_in_entry(&self) -> bool {
        self.written_in_entry
    }

    /// Why `base_url` cannot be sent.
    ///
    /// A missing variable and a value that is not an `http` or `https` URL are the same refusal:
    /// nothing is sent, and the text of the value is not carried.
    pub fn endpoint(&self, lookup: impl Fn(&str) -> Option<String>) -> Result<String, ValueFault> {
        let resolved = match env_reference(&self.base_url) {
            Some(name) => lookup(name).unwrap_or_default(),
            None => self.base_url.clone(),
        };
        let resolved = resolved.trim().trim_end_matches('/').to_string();
        // A port the client cannot read sends the request to the scheme's default port, which is
        // the refusal a literal baseURL already gets when the block is read. The scheme is matched
        // without regard to case, as `reached_at` reads it: a literal `HTTPS://` loads and is
        // OpenAI's own API, and a case-sensitive check here would refuse that block.
        let scheme = resolved
            .split_once("://")
            .map(|(scheme, _)| scheme)
            .unwrap_or_default();
        if matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http")
            && unreadable_port(&resolved).is_none()
        {
            Ok(resolved)
        } else {
            Err(ValueFault::Substitution)
        }
    }

    /// The URL one chat completion goes to, once `base_url` has been resolved.
    fn url_under(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
        suffix: &str,
    ) -> Result<String, ValueFault> {
        Ok(format!("{}{suffix}", self.endpoint(lookup)?))
    }

    /// The URL one chat completion goes to, resolving a whole-value `{env:NAME}` through `lookup`.
    pub fn chat_completions_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_under(lookup, "/chat/completions")
    }

    /// The URL one chat completion goes to.
    ///
    /// A whole-value `{env:NAME}` is read from the process environment here. Callers that already
    /// hold a lookup use [`Self::chat_completions_url_in`].
    pub fn chat_completions_url(&self) -> String {
        self.chat_completions_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// The URL one request in the Messages protocol goes to.
    pub fn messages_url(&self) -> String {
        self.messages_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// [`Self::messages_url`] through `lookup`.
    pub fn messages_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_under(lookup, "/messages")
    }

    /// The URL one request in the Responses protocol goes to.
    pub fn responses_url(&self) -> String {
        self.responses_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// [`Self::responses_url`] through `lookup`.
    pub fn responses_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_under(lookup, "/responses")
    }

    /// The URL one request in Ollama's own protocol goes to.
    pub fn ollama_chat_url(&self) -> String {
        self.ollama_chat_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// [`Self::ollama_chat_url`] through `lookup`.
    pub fn ollama_chat_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_under(lookup, "/chat")
    }

    /// The URL one OpenAI-style image generation request goes to.
    pub fn images_generations_url(&self) -> String {
        self.images_generations_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// [`Self::images_generations_url`] through `lookup`.
    ///
    /// `Err` where a whole-value `{env:NAME}` holds nothing or holds a value that is not an `http`
    /// or `https` URL. The caller sends nothing.
    pub fn images_generations_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_under(lookup, "/images/generations")
    }

    /// The URL one OpenAI-style image edit request goes to (IMAGEGEN-12).
    pub fn images_edits_url(&self) -> String {
        self.images_edits_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// [`Self::images_edits_url`] through `lookup`.
    ///
    /// `Err` where a whole-value `{env:NAME}` holds nothing or holds a value that is not an `http`
    /// or `https` URL. The caller sends nothing.
    pub fn images_edits_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_under(lookup, "/images/edits")
    }

    /// The URL one request for a reply goes to, whichever protocol it is written in.
    ///
    /// This is the entry's own route. A diagnostic names it for the entry, and a refusal is
    /// remembered against [`Self::learned_route_for`], the fixed route a particular model's own
    /// protocol gives ([`Self::protocol_for`]), not necessarily this one. A whole-value
    /// `{env:NAME}` is resolved here; a variable that holds nothing, or holds a value that is not
    /// an `http` or `https` URL, returns an empty string and the caller sends nothing.
    pub fn completion_url(&self) -> String {
        self.completion_url_in(|name| std::env::var(name).ok())
            .unwrap_or_default()
    }

    /// [`Self::completion_url`] through `lookup`.
    pub fn completion_url_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, ValueFault> {
        self.url_for_in(lookup, self.protocol())
    }

    /// The URL a refusal of a field is remembered against for the model listed under `key`: the
    /// fixed route its own protocol speaks at ([`Self::protocol_for`]), not necessarily the
    /// entry's.
    ///
    /// Two models that share one sent id but speak different protocols are learned apart, as
    /// they are addressed apart, rather than one's refusal of a field answering for the other's.
    pub fn learned_route_for(&self, key: &str) -> String {
        self.url_for(self.protocol_for(key))
    }

    /// The URL a request in `protocol` goes to.
    fn url_for(&self, protocol: Protocol) -> String {
        self.url_for_in(|name| std::env::var(name).ok(), protocol)
            .unwrap_or_default()
    }

    /// [`Self::url_for`] through `lookup`.
    fn url_for_in(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
        protocol: Protocol,
    ) -> Result<String, ValueFault> {
        let suffix = match protocol {
            Protocol::ChatCompletions => "/chat/completions".to_string(),
            Protocol::Messages => "/messages".to_string(),
            Protocol::GenerateContent => format!("/publishers/{VERTEX_PUBLISHER}/models"),
            Protocol::Responses => "/responses".to_string(),
            Protocol::Ollama => "/chat".to_string(),
        };
        self.url_under(lookup, &suffix)
    }

    /// The URL that describes one model of an Ollama, its window among what it says
    /// ([BACKEND-73](../../../docs/specs/backends.md#BACKEND-73)).
    pub fn show_url(&self) -> String {
        self.url_under(|name| std::env::var(name).ok(), "/show")
            .unwrap_or_default()
    }

    /// The URL one `generateContent` request for `model` goes to, or `None` where the model's name
    /// holds a character that would move the request.
    ///
    /// `model` is the name the service knows it by, `<publisher>/<model>` or a bare model of the
    /// `google` publisher. Both parts are written into the path, so one holding `/`, `?`, `#`,
    /// `@` or `:` would send the key to another route than the one named; such a name has no URL.
    /// `streaming` picks the route that answers as server-sent events.
    pub fn generate_content_url(&self, model: &str, streaming: bool) -> Option<String> {
        let (publisher, name) = generate_content_model_parts(model)?;
        let route = if streaming {
            "streamGenerateContent?alt=sse"
        } else {
            "generateContent"
        };
        let base = self.endpoint(|name| std::env::var(name).ok()).ok()?;
        Some(format!(
            "{base}/publishers/{publisher}/models/{name}:{route}"
        ))
    }

    /// The URL that answers with what this gateway serves.
    ///
    /// Anthropic's states how many it returns in a page, and the page is as long as it allows: its
    /// default would leave the later models out of the picker without a word.
    pub fn models_url(&self) -> String {
        let lookup = |name: &str| std::env::var(name).ok();
        match self.protocol() {
            Protocol::ChatCompletions | Protocol::Responses => {
                self.url_under(lookup, "/models").unwrap_or_default()
            }
            Protocol::Messages => self
                .url_under(lookup, &format!("/models?limit={ANTHROPIC_PAGE}"))
                .unwrap_or_default(),
            Protocol::GenerateContent => self.completion_url_in(lookup).unwrap_or_default(),
            Protocol::Ollama => self.url_under(lookup, "/tags").unwrap_or_default(),
        }
    }

    /// Whether this service answers a question about what the credential in use may reach.
    ///
    /// Not part of the shape every gateway implements, so [`Provider::account_models_url`] is a
    /// route only a service that has it is asked. Anthropic has none: the request would carry the
    /// key to be answered 404.
    pub fn answers_for_an_account(&self) -> bool {
        matches!(
            self.protocol(),
            Protocol::ChatCompletions | Protocol::Responses
        )
    }

    /// The URL that answers with what the credential in use may reach.
    ///
    /// A narrower roster than [`Provider::models_url`], and the useful one: a model this account
    /// cannot reach is a row that fails the moment somebody picks it. Not part of the shape every
    /// gateway implements, so a caller asks and falls back rather than relying on it.
    pub fn account_models_url(&self) -> String {
        self.url_under(|name| std::env::var(name).ok(), "/models/user")
            .unwrap_or_default()
    }

    /// The models offered in place of asking this service what it serves, where it cannot be asked.
    ///
    /// Vertex AI only, which has no listing a key can call: the request would carry the key to be
    /// answered 404. `None` for every other gateway, which is asked. Never part of [`Self::models`],
    /// which a bare name is routed by: these are names to choose from, and a choice off a picker is
    /// recorded qualified.
    pub fn compiled_roster(&self) -> Option<&'static [&'static str]> {
        (self.id == GOOGLE_VERTEX_ID).then_some(VERTEX_MODELS)
    }

    /// Whether this service has no listing that names what it serves, so it is never asked for
    /// one and offers the models its entry lists.
    ///
    /// Azure OpenAI only: a model there is a deployment the person created, which no listing a
    /// key can call names.
    pub fn has_no_roster(&self) -> bool {
        self.id == AZURE_ID
    }

    /// The header this service takes its credential in, and the value to put there.
    ///
    /// `authorization` with a bearer token everywhere but Vertex AI, which refuses a key sent that
    /// way and takes it in `x-goog-api-key`. The only place either header is chosen, so a request
    /// and a roster cannot disagree about it.
    pub fn credential_header(&self, token: &str) -> (&'static str, String) {
        self.credential_header_in(self.protocol, token)
    }

    /// [`Self::credential_header`] for the model listed under `key`, in its own protocol rather
    /// than the entry's where its `npm` moved it to another one
    /// ([`Self::protocol_for`], [BACKEND-57](../../../docs/specs/backends.md#BACKEND-57),
    /// [BACKEND-61](../../../docs/specs/backends.md#BACKEND-61)): a request this client signs for
    /// that model carries the credential the model's own protocol takes, not the entry's.
    pub fn credential_header_for(&self, key: &str, token: &str) -> (&'static str, String) {
        self.credential_header_in(self.protocol_for(key), token)
    }

    /// [`Self::credential_header`] and [`Self::credential_header_for`], once: both differ only in
    /// which protocol they read, so a block naming a credential header's name is read once here
    /// for both.
    fn credential_header_in(&self, protocol: Protocol, token: &str) -> (&'static str, String) {
        let name = credential_header_name(&self.id, protocol);
        if name == "authorization" {
            (name, format!("Bearer {token}"))
        } else {
            (name, token.to_string())
        }
    }

    /// Whether a request to this service may carry a Google Cloud access token in place of a key
    /// ([BACKEND-65]).
    ///
    /// Only a Vertex AI entry on the chat completions route, which a project builds, and only while
    /// its requests reach a Google Vertex host over `https` on the default port. An entry whose
    /// `baseURL` names a proxy is left out, since the token is the person's Google sign-in and goes to
    /// Google's host alone. Express mode takes a key and no token.
    ///
    /// [BACKEND-65]: ../../../docs/specs/backends.md#BACKEND-65
    pub fn takes_google_cloud_token(&self) -> bool {
        let Ok(base_url) = self.endpoint(|name| std::env::var(name).ok()) else {
            return false;
        };
        if self.id != GOOGLE_VERTEX_ID
            || self.protocol != Protocol::ChatCompletions
            || !base_url.starts_with("https://")
        {
            return false;
        }
        reached_at(&base_url).is_some_and(|(host, port)| {
            port == 443
                && (host == "aiplatform.googleapis.com"
                    || host
                        .strip_suffix("-aiplatform.googleapis.com")
                        .is_some_and(|location| {
                            !location.is_empty()
                                && location.chars().all(|c| {
                                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
                                })
                        }))
        })
    }

    /// Whether a request to this service is sent a Google Cloud access token because nothing else
    /// authenticates it ([BACKEND-65]): [`Self::takes_google_cloud_token`], no key resolving through
    /// `lookup`, the entry or a stored key, and no `authorization` or `x-goog-api-key` header of the
    /// block's own.
    ///
    /// A block that names no variable and no key counts as having none, which is how a project that
    /// disallows keys is written.
    ///
    /// [BACKEND-65]: ../../../docs/specs/backends.md#BACKEND-65
    pub fn needs_google_cloud_token(&self, lookup: impl Fn(&str) -> Option<String>) -> bool {
        self.takes_google_cloud_token()
            && !matches!(self.credential(lookup), Credential::Token(_))
            && !self.headers.iter().any(|held| {
                held.name.eq_ignore_ascii_case("authorization")
                    || held.name.eq_ignore_ascii_case(VERTEX_KEY_HEADER)
            })
    }

    /// The header an OAuth access token goes in: `authorization`, as a bearer, where
    /// [`Self::credential_header`] puts a Vertex key in `x-goog-api-key`.
    pub fn bearer_header(token: &str) -> (&'static str, String) {
        ("authorization", format!("Bearer {token}"))
    }

    /// The headers this service takes on every request whatever the credential, with their values.
    ///
    /// Empty for every gateway but Anthropic, whose API requires the version of itself the request
    /// is written for. Here beside [`Provider::credential_header`] so a request and a roster state
    /// both and cannot disagree about either.
    pub fn fixed_headers(&self) -> &'static [(&'static str, &'static str)] {
        Self::fixed_headers_for(self.protocol())
    }

    /// [`Self::fixed_headers`] for `protocol` directly, so a client whose request is in a model's
    /// own protocol rather than the entry's ([`Self::protocol_for`]) asks for the headers that
    /// protocol fixes, not the ones the entry's own would.
    pub fn fixed_headers_for(protocol: Protocol) -> &'static [(&'static str, &'static str)] {
        match protocol {
            Protocol::ChatCompletions
            | Protocol::GenerateContent
            | Protocol::Responses
            | Protocol::Ollama => &[],
            Protocol::Messages => &[("anthropic-version", ANTHROPIC_VERSION)],
        }
    }

    /// The names `Self::fixed_headers` sets for `protocol`, so `header_entries` can refuse a
    /// block that also names one: attached unconditionally and before a configured header, a
    /// second copy would go out beside it rather than in place of it.
    fn fixed_header_names(protocol: Protocol) -> &'static [&'static str] {
        match protocol {
            Protocol::ChatCompletions
            | Protocol::GenerateContent
            | Protocol::Responses
            | Protocol::Ollama => &[],
            Protocol::Messages => &["anthropic-version"],
        }
    }

    /// The headers to put on a request to this service beyond the ones it builds, resolved.
    ///
    /// A value naming a variable is read through `lookup` at this moment, which is the moment and
    /// the reason a token is read ([BACKEND-16]). A reference whose variable holds nothing sends no
    /// header: unlike a credential there is nothing to refuse on its behalf, since nothing here
    /// knows whether the service requires it, and a request that reaches the gateway without it is
    /// answered by the gateway rather than failing for a reason only this file could explain.
    ///
    /// [BACKEND-16]: ../../../docs/specs/backends.md#BACKEND-16
    pub fn request_headers(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Vec<(String, Secret)> {
        self.headers
            .iter()
            .filter_map(|header| {
                let value = match env_reference(header.value.expose()) {
                    Some(name) => Secret::new(lookup(name)?.trim()),
                    None => header.value.clone(),
                };
                (!value.expose().is_empty() && sendable(value.expose()))
                    .then(|| (header.name.clone(), value))
            })
            .collect()
    }

    /// Whether a tool call's `extra_content` is sent back to this service.
    ///
    /// Vertex AI attaches a thought signature there and refuses the next request without it.
    /// Another service either ignores the member or refuses the request for carrying it.
    pub fn takes_extra_content(&self) -> bool {
        self.id == GOOGLE_VERTEX_ID
    }

    /// Whether this entry's requests go to OpenAI's own API, from the host and port they are sent
    /// to ([`is_openais_endpoint`]).
    ///
    /// The entry's id does not matter: an entry keyed `openai` that states a proxy behaves as that
    /// proxy, and an entry under another id that states OpenAI's endpoint behaves as OpenAI's.
    fn at_openais_api(&self) -> bool {
        self.endpoint(|name| std::env::var(name).ok())
            .is_ok_and(|url| is_openais_endpoint(&url))
    }

    /// Whether this entry's requests go to OpenRouter, from the host and port they are sent to
    /// ([`is_openrouters_endpoint`]).
    ///
    /// The entry's id does not matter, as for [`Provider::at_openais_api`]: a proxy that an entry
    /// keyed `openrouter` states is not OpenRouter, and an entry under another id that states
    /// OpenRouter's endpoint is ([BACKEND-69](../../../docs/specs/backends.md#BACKEND-69)).
    pub fn at_openrouter(&self) -> bool {
        self.endpoint(|name| std::env::var(name).ok())
            .is_ok_and(|url| is_openrouters_endpoint(&url))
    }

    /// Whether this is the `azure` entry, whose key is sent in `api-key` to the host the entry
    /// names ([BACKEND-79](../../../docs/specs/backends.md#BACKEND-79)).
    pub fn at_azure(&self) -> bool {
        self.id == AZURE_ID
    }

    /// Whether a listing of this service states a `shutdown_date` for a model that its requests
    /// are refused after ([BACKEND-19]).
    ///
    /// OpenAI's own API only. Another service that states a field of that name may mean something
    /// else by it, and nothing is known of what its dates are for.
    ///
    /// [BACKEND-19]: ../../../docs/specs/backends.md#BACKEND-19
    pub fn lists_shutdown_dates(&self) -> bool {
        self.at_openais_api()
    }

    /// The ids a listing of this service is not offered, because the models they name take
    /// requests through the Responses API only.
    ///
    /// Empty except for OpenAI's own API reached in the chat completions protocol, which an
    /// `openai` entry is only where it names the OpenAI-compatible SDK. An entry reached in the
    /// Responses protocol serves them, and a proxy at another host may serve them over chat
    /// completions. A block that names `models` is offered those and no others, so a
    /// Responses-only model is still one somebody can name.
    pub fn responses_only_models(&self) -> &'static [&'static str] {
        if self.protocol == Protocol::ChatCompletions && self.at_openais_api() {
            RESPONSES_ONLY_MODELS
        } else {
            &[]
        }
    }

    /// The ids of the models that search the web before they reply, which this service is not
    /// offered and does not request ([LABEL-8], [BACKEND-19]).
    ///
    /// Empty for an entry reached in the Responses protocol, where search is a tool a request has to
    /// ask for and a model's options cannot add (the fields [BACKEND-61] lists as the request's own
    /// include its tools). The list holds ids only: on both routes the request keys that switch the
    /// service's search on are held back from a model's options by the client, not named here
    /// ([BACKEND-15]). Every entry reached over chat completions has the list, whatever its
    /// host: a proxy that relays a search model searches as OpenAI's own API does, and the entry that
    /// names the model is the person's own configuration.
    ///
    /// [LABEL-8]: ../../../docs/specs/labels.md#LABEL-8
    /// [BACKEND-19]: ../../../docs/specs/backends.md#BACKEND-19
    /// [BACKEND-15]: ../../../docs/specs/backends.md#BACKEND-15
    /// [BACKEND-61]: ../../../docs/specs/backends.md#BACKEND-61
    pub fn retrieving_models(&self) -> &'static [&'static str] {
        Self::retrieving_models_for_protocol(self.protocol)
    }

    /// [`Self::retrieving_models`] for `protocol` directly, so a model whose own `npm` moved it to
    /// another protocol than the entry's ([`Self::protocol_for`]) is asked by the one its own
    /// requests are sent in, not the entry's: a search model sent over chat completions still
    /// searches, whatever route the entry defaults to.
    fn retrieving_models_for_protocol(protocol: Protocol) -> &'static [&'static str] {
        if protocol == Protocol::ChatCompletions {
            RETRIEVING_MODELS
        } else {
            &[]
        }
    }

    /// Whether `wire`, the name this service is sent for the model listed under `key`, is one of
    /// the ids that search the web before they reply, in `key`'s own protocol
    /// ([`Self::protocol_for`]) rather than the entry's.
    pub fn retrieves(&self, key: &str, wire: &str) -> bool {
        Self::retrieving_models_for_protocol(self.protocol_for(key)).contains(&wire)
    }

    /// Whether a request to this service carries `cache_control` marks on the prefix it will send
    /// again ([BACKEND-32]).
    ///
    /// False for OpenAI's own API, whose published request schema has no such mark on a content
    /// part. On 2026-10-27 six of the seven models tried read a repeated prompt from the cache with
    /// no mark ([BACKEND-31]), and `gpt-4o-mini` and `gpt-5.4-mini` answered a request that carried
    /// one with 200. Whether a mark changes what is read is not known. None is sent there.
    ///
    /// [BACKEND-31]: ../../../docs/specs/backends.md#BACKEND-31
    /// [BACKEND-32]: ../../../docs/specs/backends.md#BACKEND-32
    pub fn takes_cache_markers(&self) -> bool {
        !self.at_openais_api()
    }

    /// Whether a reply names the model behind the name the request carried, not that name.
    ///
    /// OpenAI and Anthropic only: a name such as `gpt-4o` or `claude-haiku-4-5` is an alias, and the
    /// reply names the dated model it resolved to. Every other gateway answers under the slug it was
    /// asked for, so a name that comes back changed is a substitution there and the alias working
    /// here. Both refuse a name they do not serve, so there is no substitution for the comparison
    /// to find.
    pub fn answers_under_the_model_behind_an_alias(&self) -> bool {
        self.id == OPENAI_ID || self.protocol == Protocol::Messages
    }

    /// The same provider with the reply ceiling somebody exported, which outranks every model's.
    pub fn with_output_budget(mut self, budget: Option<u64>) -> Self {
        self.output_budget = budget;
        self
    }

    /// The reply ceiling somebody stated for `model`, exported or in its block, and `None` where
    /// the one assumed for a request applies.
    ///
    /// An exported budget, then what the model's own block stated, which is the order the account
    /// of AWS resolves its own in ([`crate::bedrock::Bedrock::stated_output_limit`]).
    pub fn stated_output_limit(&self, model: &str) -> Option<u64> {
        self.output_budget
            .or_else(|| self.model(model).and_then(|model| model.output_limit))
    }

    /// What to show a person choosing this provider: the name its block gives, else the name a
    /// known id is written with ([`known_name`]), else the id.
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .or_else(|| known_name(&self.id))
            .unwrap_or(&self.id)
    }

    /// The host this gateway is reached at, which is what would end a token it carries.
    ///
    /// Recorded beside the credential for [`crate::Held::GatewayToken`]: a bearer token is ended
    /// where it is presented, and the endpoint is the only thing a block states that names that
    /// place. The path is dropped because a report a person acts on names the service rather than
    /// one of its routes.
    ///
    /// Userinfo is dropped with it. A `baseURL` may state credentials, and this string is written
    /// into a diagnostic people paste into issues, so the one part of a URL that can be a secret
    /// does not travel with the host.
    pub fn host(&self) -> &str {
        // A whole-value `{env:NAME}` has no scheme, so this would return the braces. The host a
        // request uses is `host_in`, which reads the variable.
        if env_reference(&self.base_url).is_some() {
            return "";
        }
        let authority = self
            .base_url
            .split_once("://")
            .map_or(self.base_url.as_str(), |(_, rest)| rest)
            .split('/')
            .next()
            .unwrap_or_default();
        authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host)
    }

    /// The host a request would be sent to, once a whole-value `{env:NAME}` has been read.
    ///
    /// Empty where the variable holds nothing or holds a value that is not an `http` or `https`
    /// URL, so a report does not print the braces. Owns its string because the resolved URL does
    /// not live on the block.
    pub fn host_in(&self, lookup: impl Fn(&str) -> Option<String>) -> String {
        let Ok(base) = self.endpoint(lookup) else {
            return String::new();
        };
        let authority = base
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(base.as_str())
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        match authority.rsplit_once('@') {
            Some((_, host)) => host.to_string(),
            None => authority,
        }
    }

    /// The model this provider lists under `key`, if it lists one.
    ///
    /// A sent id that is not also the key does not select it
    /// ([BACKEND-76](../../../docs/specs/backends.md#BACKEND-76)). Used to check a remembered choice
    /// before it becomes a request, and to find the window, the ceiling, the options and the variants
    /// a budget or a request is taken from.
    pub fn model(&self, key: &str) -> Option<&Model> {
        self.models.iter().find(|model| model.key == key)
    }

    /// The model a request names as `sent`, where a block set that id.
    ///
    /// A fetched roster is keyed by the id the gateway listed. The window a block stated for that id
    /// is this model's, even where the block listed the model under another key.
    pub fn model_sent(&self, sent: &str) -> Option<&Model> {
        self.models.iter().find(|model| model.id == sent)
    }

    /// The window to budget `model` against: its own, else this provider's, else the assumed one.
    pub fn window_of(&self, model: &Model) -> u64 {
        model
            .context_window
            .or(self.context_window)
            .unwrap_or(self.assumed_window())
    }

    /// How often a request to `model` may be sent, where anything states a figure.
    ///
    /// The model's own statement, else this entry's, else nothing. A model that stated `0` said it
    /// is not held to the entry's figure, so it answers `None` rather than the entry's number.
    pub fn requests_per_minute_for(&self, model: &Model) -> Option<u64> {
        model
            .requests_per_minute
            .or(self.requests_per_minute)
            .and_then(RequestsPerMinute::at_most)
    }

    /// The budget a conversation with `model` gets: [`Provider::window_of`], less the reply's share
    /// where the server cuts a long prompt short rather than refusing it.
    pub fn budget_of(&self, model: &Model) -> u64 {
        self.budget_in(self.window_of(model))
    }

    /// The budget a conversation gets in `window`: a fifth is held back in Ollama's protocol, as
    /// `/v1/models` holds it back from the figure it sends.
    pub fn budget_in(&self, window: u64) -> u64 {
        match self.protocol() {
            Protocol::Ollama => window - window / 5,
            _ => window,
        }
    }

    /// The window a model nobody stated one for is budgeted against.
    pub fn assumed_window(&self) -> u64 {
        match self.protocol() {
            Protocol::Ollama => OLLAMA_WINDOW,
            _ => CONTEXT_WINDOW,
        }
    }

    /// Whether a name is one of this provider's models.
    pub fn offers(&self, model: &str) -> bool {
        self.model(model).is_some()
    }

    /// The bearer token for this gateway, or why there is none.
    ///
    /// A variable first, so that a file naming one does not have the value read out from under it by
    /// a stale `apiKey`. A stored key next, since storing one is a thing somebody did on purpose and
    /// later than writing a block, and a key left in the block is what it replaces. The file
    /// `options.keyFile` names comes after both, being out of the settings file as a stored key is
    /// and a place the block names rather than a thing somebody did later, and before `apiKey`.
    pub fn credential(&self, lookup: impl Fn(&str) -> Option<String>) -> Credential {
        self.credential_and_source(lookup).0
    }

    /// [`Self::credential`] through a lookup that can say a value is not text.
    ///
    /// The text form treats that value as unset. A `{file:~/...}` key needs the difference: a
    /// profile directory that is not text is refused as that, and one that is unset leaves the
    /// path relative.
    pub fn credential_reading(
        &self,
        lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
    ) -> Credential {
        self.credential_and_source_reading(lookup).0
    }

    /// The bearer token with the place it was found, for a report that names the place and never
    /// the value. `None` beside a credential that is not a token.
    pub fn credential_and_source(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> (Credential, Option<Source>) {
        self.credential_and_source_reading(|name| {
            lookup(name).ok_or(std::env::VarError::NotPresent)
        })
    }

    pub(crate) fn credential_and_source_reading(
        &self,
        lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
    ) -> (Credential, Option<Source>) {
        if !self.names_a_credential() {
            // A service at the host compiled in for a known id refuses a request with no key, so a
            // block naming none is a credential missing, not one that is not wanted.
            // A header named for the credential is how such a block authenticates, so it is one.
            // `authorization` counts under every protocol: an `anthropic` block written with its
            // own `Authorization: Bearer ...` header worked before this rule and keeps working.
            let credential_name = self.credential_header("").0;
            let authenticates_by_header = self
                .headers
                .iter()
                .any(|held| held.name == credential_name || held.name == "authorization");
            return if self.endpoint_compiled_in && !authenticates_by_header {
                (Credential::Absent, None)
            } else {
                (Credential::NotNeeded, None)
            };
        }
        let exported = self
            .env
            .iter()
            .filter_map(|name| lookup(name).ok())
            .find_map(|mut value| {
                let token = Secret::new(value.trim());
                // The lookup handed over a `String` of its own and the trimmed token is a second
                // copy, so the first is cleared here rather than returned to the allocator holding
                // the token. A buffer that lived for two statements is still one this program owns.
                crate::scrub(&mut value);
                (!token.is_empty()).then_some(token)
            });
        let found = exported
            .map(|token| (token, Source::Variable))
            .or_else(|| self.stored_key.clone().map(|token| (token, Source::Stored)));
        if let Some((token, source)) = found {
            return (Credential::Token(token), Some(source));
        }
        // Read here, after the two sources above, so a file is read only when nothing before it
        // holds a token. A block naming a file has said where its credential lives: one that gives
        // no token is a token that is missing, and `apiKey` is not read in its place, since a stale
        // value left behind would be sent to the gateway instead of refusing the request.
        if let Some(file) = &self.key_file {
            return match file.read(&lookup) {
                Ok(token) => (Credential::Token(token), Some(Source::KeyFile)),
                Err(fault) => (Credential::KeyFileUnusable(fault), None),
            };
        }
        match self.api_key.clone() {
            Some(token) => (Credential::Token(token), Some(Source::File)),
            None => (Credential::Absent, None),
        }
    }

    /// Whether anywhere a token could live is named, by the block or by a key stored for its id.
    pub(crate) fn names_a_credential(&self) -> bool {
        !self.env.is_empty()
            || self.api_key.is_some()
            || self.key_file.is_some()
            || self.stored_key.is_some()
    }

    /// Refuse a header named for the credential now that a stored key makes this block one that
    /// names a credential, which `Self::one` could not know when it built `headers`.
    ///
    /// `stored_key` is filled in after parsing, by whichever caller reads
    /// `~/.bravebot/gateway-keys.json` (`Config::from_sources`), so a block naming no `env` and no
    /// `apiKey` passed `header_entries` its `names_a_credential` as `false` and kept a header named
    /// for the credential as an ordinary one. Left uncorrected, the request this block builds would
    /// carry that header's value and the stored key both: two credentials on one request, with
    /// whichever `Request::header` call ran last deciding which one a reader of the request sees.
    ///
    /// A no-op where `stored_key` is still `None`, or where `self.headers` holds nothing by that
    /// name, so a block already refusing it from `env` or `apiKey` is not reported twice.
    pub(crate) fn reconcile_stored_credential(&mut self) {
        if self.stored_key.is_none() {
            return;
        }
        let credential_name = self.credential_header("").0;
        if let Some(position) = self
            .headers
            .iter()
            .position(|held| held.name == credential_name || held.name == "authorization")
        {
            let header = self.headers.remove(position);
            self.headers_refused
                .push((header.name, HeaderFault::Reserved));
        }
    }
}

/// What a gateway block says about the credential its requests carry.
///
/// Four answers rather than two, because "no token" is three different situations and only two of
/// them are a mistake. A block naming variables, a key file or an `apiKey` has said where a
/// credential lives, so nothing holding one is a token that is missing or has gone stale. A block
/// naming none of them has said none is needed, which is how the tool this shape is borrowed from
/// configures a local Ollama.
///
/// One answer rather than a pair the callers combine, because there are several of them and each has
/// a different remedy: a request, a roster, and a diagnostic. Read as a bare `Option`, the second
/// situation is indistinguishable from the first, and every caller reports a gateway that needs
/// nothing as one somebody has to go and configure.
/// Not comparable, for the reason [`Provider`] is not: the token it carries is a [`Secret`].
#[derive(Clone)]
pub enum Credential {
    /// The token to attach, from the first variable that held one, a stored key, the file or the
    /// block.
    Token(Secret),
    /// The block names where a token lives and nothing there holds one.
    Absent,
    /// The block names a file for the token, no variable and no stored key held one, and the file
    /// gives none. Kept apart from [`Credential::Absent`] so the refusal can name the file and why,
    /// and so `apiKey` is not mistaken for a source that was tried.
    KeyFileUnusable(KeyFileFault),
    /// The block names nowhere for a token to live, so its requests carry none.
    NotNeeded,
}

/// Where a gateway's token was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A variable the block's `env` names.
    Variable,
    /// The key `bravebot auth login gateway` stored for the block's id.
    Stored,
    /// The file the block's `options.keyFile` names.
    KeyFile,
    /// The block's own `options.apiKey`.
    File,
}

/// Redacting rather than derived: the value is a long-lived bearer token, and a `Debug` that printed
/// one would put a live credential in whatever assertion or log first fails.
impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token(_) => f.write_str("Token(<redacted>)"),
            Self::Absent => f.write_str("Absent"),
            Self::KeyFileUnusable(fault) => write!(f, "KeyFileUnusable({fault:?})"),
            Self::NotNeeded => f.write_str("NotNeeded"),
        }
    }
}

/// Whether `id` already reaches somewhere when an entry states no `baseURL`: a known id compiled
/// into [`KNOWN_ENDPOINTS`], or one of the two Cloudflare ids, whose address [`cloudflare_endpoint`]
/// generates from `options.accountId`/`options.gatewayId` rather than from a table row.
/// `google-vertex` and `amazon-bedrock` are not these: each reaches somewhere unstated too, but
/// [`protocol_of`] excludes them outright rather than through this, since neither gives up its own
/// protocol even for a *stated* endpoint.
fn has_an_endpoint_of_its_own(id: &str) -> bool {
    known_endpoint(id).is_some()
        || id == CLOUDFLARE_WORKERS_AI_ID
        || id == CLOUDFLARE_AI_GATEWAY_ID
        || id == AZURE_ID
}

/// The protocol an entry's requests are written in, from its id, the SDK it names and the endpoint
/// it states.
///
/// An entry naming the SDK that speaks the Responses API is reached in it, whatever its id but
/// `google-vertex`, whose own protocols, and the header its key goes in, are fixed by the id.
///
/// An entry naming the Anthropic SDK is reached in the Messages protocol, and so is the
/// `anthropic` id naming no SDK, as opencode reaches it, unless it names the OpenAI-compatible
/// one. `google-vertex` and `amazon-bedrock` are excepted outright: each keeps its own protocol
/// and key header, whatever SDK it names and whether or not it states an endpoint of its own
/// (BACKEND-57, BACKEND-58). Every other id with [`an endpoint of its own`](has_an_endpoint_of_its_own)
/// and no stated `baseURL` is excepted too, but only there: naming the Anthropic SDK moves it to
/// Messages the moment it states an endpoint, the same as an id of someone's choosing, which has
/// no compiled address to keep and so is never excepted. Without the exception, an id such as
/// `openai` or a Cloudflare one that merely named the SDK, with no address of its own to carry it
/// to, would be read in a protocol its own compiled or generated address does not speak.
///
/// The `openai` id is reached in the Responses protocol where it is reached at OpenAI's own API,
/// unless it names the OpenAI-compatible SDK. An `openai` entry that states a proxy's endpoint is
/// reached in chat completions there, which may speak that protocol alone. Any other SDK an entry
/// names is not read: the id decides.
pub(crate) fn protocol_of(id: &str, npm: Option<&str>, stated: Option<&str>) -> Protocol {
    if npm.is_some_and(|npm| OLLAMA_SDKS.contains(&npm)) && id != GOOGLE_VERTEX_ID {
        Protocol::Ollama
    } else if npm == Some(RESPONSES_SDK) && id != GOOGLE_VERTEX_ID {
        Protocol::Responses
    } else if (id == ANTHROPIC_ID && npm != Some(CHAT_SDK))
        || (npm == Some(ANTHROPIC_SDK)
            && id != GOOGLE_VERTEX_ID
            && id != AWS_PROVIDER_ID
            && (stated.is_some() || !has_an_endpoint_of_its_own(id)))
    {
        Protocol::Messages
    } else if id == OPENAI_ID && npm != Some(CHAT_SDK) && stated.is_none_or(is_openais_endpoint) {
        Protocol::Responses
    } else {
        Protocol::ChatCompletions
    }
}

/// The protocol a model's own `npm` moves it to, where the entry's own address can speak it, and
/// `entry_protocol` otherwise: `npm` naming none, `google-vertex` and `amazon-bedrock`, whose
/// protocols are fixed by the id and never by a model's `npm` any more than by the entry's
/// (BACKEND-57, BACKEND-58), and an override [`protocol_of`] resolves to a protocol this entry has
/// no address for.
///
/// The last of those is [BACKEND-17](#BACKEND-17)'s requirement applied to a model rather than the
/// entry: a stated endpoint speaks whatever protocol the block says, but with none, every id's
/// compiled or generated address speaks only the protocols [`compiled_endpoint_speaks`] lists for
/// it, so a model naming an SDK that would move it to any other protocol, with no endpoint of its
/// own to reach, is left on `entry_protocol`, exactly as the whole entry would be dropped for the
/// same mismatch in [`Provider::one`].
fn model_protocol(
    gateway_id: &str,
    npm: Option<&str>,
    stated: Option<&str>,
    entry_protocol: Protocol,
) -> Protocol {
    let Some(npm) = npm else {
        return entry_protocol;
    };
    if gateway_id == GOOGLE_VERTEX_ID || gateway_id == AWS_PROVIDER_ID {
        return entry_protocol;
    }
    let protocol = protocol_of(gateway_id, Some(npm), stated);
    if stated.is_none() && !compiled_endpoint_speaks(gateway_id, protocol) {
        return entry_protocol;
    }
    protocol
}

/// Whether `id`'s own compiled or generated address, reached with no stated `baseURL`, speaks
/// `protocol`.
///
/// `anthropic`'s compiled address speaks Messages alone ([BACKEND-57](#BACKEND-57)). `openai`'s
/// speaks the Responses protocol as well as chat completions, both at the one host
/// ([BACKEND-17](#BACKEND-17), [BACKEND-61](#BACKEND-61)). Every other id with
/// [an endpoint of its own](has_an_endpoint_of_its_own), a known name or a Cloudflare one, speaks
/// chat completions alone there: the protocol [`protocol_of`] gives such an id naming no SDK of its
/// own. An id with no address of its own speaks whatever is asked of it, since
/// [`Provider::one`] already refuses such an entry unless it is one of these, or states a
/// `baseURL`, which this is never asked about.
///
/// Used only to decide whether a model's own `npm` may move it to `protocol` with no endpoint of
/// the model's own: an `openai` model naming an Ollama SDK, or any other id's naming the Responses
/// one, would otherwise keep that id's compiled address and reach a route it does not speak there.
fn compiled_endpoint_speaks(id: &str, protocol: Protocol) -> bool {
    if id == ANTHROPIC_ID {
        protocol == Protocol::Messages
    } else if id == OPENAI_ID {
        matches!(protocol, Protocol::Responses | Protocol::ChatCompletions)
    } else if has_an_endpoint_of_its_own(id) {
        protocol == Protocol::ChatCompletions
    } else {
        true
    }
}

/// Whether `url` reaches the same host and port as the endpoint compiled in for [`OPENAI_ID`].
///
/// Case, a trailing dot on the host and a port that is the scheme's default are spellings of the
/// same place ([`reached_at`]). A port that is not the default is another service listening on
/// OpenAI's name, so it is not OpenAI's own API.
fn is_openais_endpoint(url: &str) -> bool {
    let own = known_endpoint(OPENAI_ID).and_then(reached_at);
    own.is_some() && own == reached_at(url)
}

/// Whether `url` reaches the same host and port as the endpoint compiled in for [`OPENROUTER_ID`].
///
/// The spellings of the place are the ones [`is_openais_endpoint`] accepts. A port that is not the
/// scheme's default is another service listening on OpenRouter's name, so it is not OpenRouter.
fn is_openrouters_endpoint(url: &str) -> bool {
    let own = known_endpoint(OPENROUTER_ID).and_then(reached_at);
    own.is_some() && own == reached_at(url)
}

/// The OpenAI-compatible endpoint of Vertex AI for a project and location, without a trailing slash.
///
/// `None` where there is no project, or where either value holds a character that would move the
/// request: both are written into the URL, and a `/`, `@`, `?` or `#` in one would send the key to
/// another host or another route than the one named. The location picks the host, so it is checked
/// more tightly than the project, which only sits in the path.
pub(crate) fn vertex_endpoint(project: Option<&str>, location: Option<&str>) -> Option<String> {
    let project = project?;
    let location = location.unwrap_or(VERTEX_DEFAULT_LOCATION);
    if !is_vertex_project(project) || !is_vertex_location(location) {
        return None;
    }
    let host = if location == VERTEX_DEFAULT_LOCATION {
        "aiplatform.googleapis.com".to_string()
    } else {
        format!("{location}-aiplatform.googleapis.com")
    };
    Some(format!(
        "https://{host}/v1/projects/{project}/locations/{location}/endpoints/openapi"
    ))
}

/// Whether `project` is one a Vertex AI endpoint can be built from: letters, digits, `_`, `.`, `:`
/// and `-`, starting with a letter or a digit ([BACKEND-49]).
///
/// The one place the rule is written, so a block read from a file and one recorded by a sign-in
/// refuse the same values.
///
/// [BACKEND-49]: ../../../docs/specs/backends.md#BACKEND-49
pub fn is_vertex_project(project: &str) -> bool {
    project.starts_with(|c: char| c.is_ascii_alphanumeric())
        && project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
}

/// Whether `location` is one a Vertex AI host can be built from: lowercase letters, digits and `-`,
/// and not empty ([BACKEND-49]).
///
/// [BACKEND-49]: ../../../docs/specs/backends.md#BACKEND-49
pub fn is_vertex_location(location: &str) -> bool {
    !location.is_empty()
        && location
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The `provider.google-vertex` entry that reaches Vertex AI for `project` and `location`, or `None`
/// where either is a value [`vertex_endpoint`] refuses.
///
/// No project is express mode ([BACKEND-58]), whose entry holds no field and reads no location, so
/// `location` is not written then. With a project the entry states `options.project` and
/// `options.location`, which is `global` where none is given, so the block says where requests go
/// rather than leaving it to the default.
///
/// [BACKEND-58]: ../../../docs/specs/backends.md#BACKEND-58
pub fn vertex_entry(
    project: Option<&str>,
    location: Option<&str>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut entry = serde_json::Map::new();
    let Some(project) = project else {
        return Some(entry);
    };
    let location = location.unwrap_or(VERTEX_DEFAULT_LOCATION);
    vertex_endpoint(Some(project), Some(location))?;
    let mut options = serde_json::Map::new();
    options.insert("project".to_string(), project.into());
    options.insert("location".to_string(), location.into());
    entry.insert("options".to_string(), serde_json::Value::Object(options));
    Some(entry)
}

/// The variable the key of an Azure or Cloudflare entry is read from where the entry names no
/// credential.
fn default_key_variable(id: &str) -> Option<&'static str> {
    match id {
        AZURE_ID => Some(crate::env_var::AZURE_API_KEY),
        CLOUDFLARE_WORKERS_AI_ID => Some("CLOUDFLARE_API_KEY"),
        CLOUDFLARE_AI_GATEWAY_ID => Some("CLOUDFLARE_API_TOKEN"),
        _ => None,
    }
}

/// The endpoint of an Azure OpenAI resource, without a trailing slash.
///
/// `None` where the resource name is missing or is not a host label (ASCII letters, digits and `-`,
/// 1 to 63 characters, neither starting nor ending with `-`), so a value that would move the
/// request to another host builds nothing. The route is Azure's `/openai/v1` one, which is taken
/// to accept the model as the deployment name and to need no `api-version`; that is not checked
/// against a live resource.
pub(crate) fn azure_endpoint(resource: Option<&str>) -> Option<String> {
    let resource = resource.filter(|r| {
        (1..=63).contains(&r.len())
            && r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !r.starts_with('-')
            && !r.ends_with('-')
    })?;
    Some(format!("https://{resource}.openai.azure.com/openai/v1"))
}

/// The endpoint of a Cloudflare Workers AI or AI Gateway entry, without a trailing slash.
///
/// `None` where an id is missing or holds a character that would move the request: both ids are
/// written into the path of a compiled-in host. An account id is letters and digits, and a gateway
/// id is letters, digits, `-` and `_`.
pub(crate) fn cloudflare_endpoint(
    id: &str,
    account: Option<&str>,
    gateway: Option<&str>,
) -> Option<String> {
    let account =
        account.filter(|a| !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric()))?;
    if id == CLOUDFLARE_WORKERS_AI_ID {
        return Some(format!(
            "https://api.cloudflare.com/client/v4/accounts/{account}/ai/v1"
        ));
    }
    let gateway = gateway.filter(|g| {
        !g.is_empty()
            && g.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    })?;
    Some(format!(
        "https://gateway.ai.cloudflare.com/v1/{account}/{gateway}/compat"
    ))
}

/// [`Provider::one`]'s base URL for an entry of `id`, speaking `protocol`, or `None` where it
/// describes no reachable service.
///
/// A stated endpoint wins, so a block pointing a known name at a proxy or a private deployment
/// reaches the host it named rather than the one compiled in.
fn base_url_for(
    id: &str,
    protocol: Protocol,
    stated: Option<&str>,
    project: Option<&str>,
    options: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Option<String> {
    match stated {
        Some(url) => Some(url.to_string()),
        None if id == CLOUDFLARE_WORKERS_AI_ID || id == CLOUDFLARE_AI_GATEWAY_ID => {
            let account = string(options.and_then(|options| options.get("accountId")));
            let gateway = string(options.and_then(|options| options.get("gatewayId")));
            cloudflare_endpoint(id, account.as_deref(), gateway.as_deref())
        }
        None if id == AZURE_ID => {
            let resource = string(options.and_then(|options| options.get("resourceName")));
            azure_endpoint(resource.as_deref())
        }
        None if id == GOOGLE_VERTEX_ID && project.is_none() => {
            Some(VERTEX_EXPRESS_ENDPOINT.to_string())
        }
        None if id == GOOGLE_VERTEX_ID => vertex_endpoint(
            project,
            string(options.and_then(|options| options.get("location"))).as_deref(),
        ),
        // The table's address for this id is the one its own protocol is spoken at, so an entry
        // that names another protocol has no address here and says where its service is.
        None if id == ANTHROPIC_ID && protocol != Protocol::Messages => None,
        // The reverse, for an id of someone's choosing: `protocol_of` only resolves one of those
        // to Messages when it names the Anthropic SDK, and there is no compiled or generated
        // address here for it either. A known id or a Cloudflare one never reaches this arm with
        // `protocol == Messages`, since `protocol_of` excepts an id with an address of its own
        // unless it also states one.
        None if id != ANTHROPIC_ID && protocol == Protocol::Messages => None,
        None => known_endpoint(id).map(ToString::to_string),
    }
}

/// A string value with surrounding space removed, or `None` when nothing is left.
fn string(value: Option<&serde_json::Value>) -> Option<String> {
    value
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The `env` array: variable names that may hold the token.
fn names(value: Option<&serde_json::Value>) -> Vec<String> {
    let Some(serde_json::Value::Array(names)) = value else {
        return Vec::new();
    };
    names.iter().filter_map(|name| string(Some(name))).collect()
}

/// A list of model ids that is present, or `None` where the key is absent or not an array.
///
/// Distinguished from an empty array, which is a list that names nothing.
fn id_list(value: Option<&serde_json::Value>) -> Option<Vec<String>> {
    matches!(value, Some(serde_json::Value::Array(_))).then(|| names(value))
}

/// The `models` block as Bedrock entries, in the order the file listed it.
///
/// The same block the gateway path reads, taken into the shape that backend speaks. `name` is read
/// here and not there because an inference-profile ARN is unreadable and a gateway's model id is
/// not, so this is the one place the friendly name is worth more than the id.
///
/// This and the functions below that take a `Value` or an `Option<&Value>` match the block
/// themselves, because `object` takes a map and a key.
fn bedrock_entries(value: Option<&serde_json::Value>) -> Vec<crate::bedrock::Entry> {
    let Some(serde_json::Value::Object(block)) = value else {
        return Vec::new();
    };
    block
        .iter()
        .filter(|(id, _)| refused_model_id(id).is_none())
        .map(|(id, entry)| {
            // A value met while iterating the block, with no key to look it up by.
            let entry = entry.as_object();
            crate::bedrock::Entry {
                tier: None,
                id: id.to_string(),
                name: entry.and_then(|entry| string(entry.get("name"))),
                context_window: entry.and_then(|entry| window(entry.get("limit"))),
                output_limit: entry.and_then(|entry| ceiling(entry.get("limit"))),
            }
        })
        .collect()
}

/// The rate one of a `provider` block's models states for itself, keyed by the id a request names.
///
/// Read from the same `options` a request carries, and only where the value states something, so a
/// model that states nothing is not held to a figure of its own. An AWS entry's model id is the key
/// it was listed under, which is the id a request names
/// ([BACKEND-76](../../../docs/specs/backends.md#BACKEND-76)).
fn bedrock_rates(value: Option<&serde_json::Value>) -> Vec<(String, RequestsPerMinute)> {
    let Some(serde_json::Value::Object(block)) = value else {
        return Vec::new();
    };
    block
        .iter()
        .filter(|(id, _)| refused_model_id(id).is_none())
        .filter_map(|(id, entry)| {
            // A value met while iterating the block, with no key to look it up by.
            let entry = entry.as_object();
            per_minute(
                entry
                    .and_then(|entry| object(entry, "options"))
                    .and_then(|options| options.get("requestsPerMinute")),
            )
            .map(|stated| (id.clone(), stated))
        })
        .collect()
}

/// The names one `headers` block is keyed by.
fn header_names(value: Option<&serde_json::Value>) -> impl Iterator<Item = String> + '_ {
    let block = match value {
        Some(serde_json::Value::Object(block)) => Some(block),
        _ => None,
    };
    block.into_iter().flat_map(|block| block.keys().cloned())
}

/// The header an entry of `id` speaking `protocol` takes its credential in, Vertex AI's own
/// `x-goog-api-key`, Azure OpenAI's `api-key`, `x-api-key` for Messages, `authorization` otherwise.
///
/// Shared by [`Provider::credential_header_in`], which builds the credential from it with a
/// token already at hand, and [`names_refused`], which only needs the name.
fn credential_header_name(id: &str, protocol: Protocol) -> &'static str {
    if id == GOOGLE_VERTEX_ID {
        VERTEX_KEY_HEADER
    } else if id == AZURE_ID {
        AZURE_KEY_HEADER
    } else if protocol == Protocol::Messages {
        ANTHROPIC_KEY_HEADER
    } else {
        "authorization"
    }
}

/// [`Provider::one`]'s credential header name and fixed header names for `header_entries` to
/// refuse: the entry's own, speaking `protocol`, and every listed model's own
/// ([`Provider::protocol_for`]), deduplicated.
///
/// A model whose own protocol differs from the entry's takes its credential in another header
/// too, so every one a listed model may reach is refused beside the entry's own, and the same
/// for the fixed headers each protocol attaches.
fn names_refused(
    id: &str,
    protocol: Protocol,
    models: &[Model],
) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut credential_names = vec![credential_header_name(id, protocol)];
    let mut fixed_names = Provider::fixed_header_names(protocol).to_vec();
    for model in models {
        let name = credential_header_name(id, model.protocol);
        if !credential_names.contains(&name) {
            credential_names.push(name);
        }
        for name in Provider::fixed_header_names(model.protocol) {
            if !fixed_names.contains(name) {
                fixed_names.push(name);
            }
        }
    }
    (credential_names, fixed_names)
}

/// The `headers` block as headers to send and names refused.
///
/// `credential_names` are the headers a credential of this block's own may go in, refused where
/// the block named one of them: two things authenticating one request is a request nobody can
/// read the authentication of, and which of them won would depend on the order headers were
/// attached in. More than one name where a model the block lists has its own `npm` moving it to
/// another protocol than the entry's: that model's request is signed in the header its own
/// protocol takes, not the entry's ([`Provider::protocol_for`]).
///
/// `fixed_names` is `Provider::fixed_header_names` for the entry's protocol and every listed
/// model's own, refused the same way and for the same reason: those are attached before a
/// configured header regardless of a credential, and a block naming one would go out beside it
/// rather than in its place, whichever of the block's requests carries it.
fn header_entries(
    value: Option<&serde_json::Value>,
    credential_names: &[&str],
    names_a_credential: bool,
    fixed_names: &[&str],
) -> (Vec<Header>, Vec<(String, HeaderFault)>) {
    // `content-type` and the framing names are this program's own: a body is encoded here and its
    // length and destination are properties of the request being sent, so a block restating any of
    // them describes a request other than the one that goes.
    const FRAMING: &[&str] = &[
        "host",
        "content-length",
        "content-type",
        "transfer-encoding",
        "connection",
    ];

    let Some(serde_json::Value::Object(block)) = value else {
        return (Vec::new(), Vec::new());
    };
    let mut kept: Vec<Header> = Vec::new();
    let mut refused = Vec::new();
    for (written, value) in block {
        let name = written.trim().to_ascii_lowercase();
        let fault = |fault| Some((written.clone(), fault));
        let entry = if !a_field_name(&name) {
            fault(HeaderFault::NotAName)
        } else if FRAMING.contains(&name.as_str())
            || fixed_names.contains(&name.as_str())
            || (names_a_credential
                && credential_names
                    .iter()
                    .any(|credential_name| name == credential_name.to_ascii_lowercase()))
            || kept.iter().any(|held| held.name == name)
        {
            fault(HeaderFault::Reserved)
        } else {
            match string(Some(value)) {
                // A name with nothing under it is a line somebody has not finished writing, on the
                // same footing as every other empty value in this file: absence, not a refusal.
                None => None,
                Some(value) if !sendable(&value) => fault(HeaderFault::NotAValue),
                Some(value)
                    if env_reference(&value).is_none()
                        && ["{env:", "{file:"]
                            .iter()
                            .any(|opening| value.contains(opening)) =>
                {
                    fault(HeaderFault::Substitution)
                }
                Some(value) => {
                    kept.push(Header {
                        name,
                        value: Secret::new(&value),
                    });
                    None
                }
            }
        };
        refused.extend(entry);
    }
    (kept, refused)
}

/// The URL an `amazon-bedrock` entry's `options` state for where requests go: `endpoint`, which
/// wins where both are written, else `baseURL`
/// ([BACKEND-78](../../../docs/specs/backends.md#BACKEND-78)).
///
/// A blank is not stated, as for a gateway, so a placeholder settings file leaves the regional
/// host in use. A value that is stated and cannot be used is not replaced by the other key.
fn stated_bedrock_endpoint(
    options: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Option<&str> {
    let stated = |key: &str| {
        options
            .and_then(|options| options.get(key))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
    };
    stated("endpoint").or_else(|| stated("baseURL"))
}

/// The endpoint an entry's `options` state, where they state one.
fn stated_endpoint(options: Option<&serde_json::Map<String, serde_json::Value>>) -> Option<&str> {
    options
        .and_then(|options| options.get("baseURL"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
}

/// One model a `provider` entry with the id [`CHATGPT_ID`] names where it states no endpoint
/// ([CHATGPT-9](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-9)).
///
/// A name and a window and nothing else. A request to the account carries nothing a settings file
/// says ([CHATGPT-10](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-10)), so the model's `options`
/// and its output ceiling have no reader and are not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountModel {
    /// What a request names, and what follows the identifier in a picker row's key.
    pub id: String,
    /// The context window the model's own `limit` states, under the rule a gateway's model follows:
    /// `context` and `output` both have to be there, though the output is read for nothing. The
    /// entry's own `options.contextWindow` is not read.
    ///
    /// `None` reads as [`CONTEXT_WINDOW`], as it does for a gateway's model.
    pub context_window: Option<u64>,
}

/// The models a `provider` entry with the id [`CHATGPT_ID`] names, where it states no endpoint
/// ([CHATGPT-9](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-9)).
///
/// Such an entry is read for its `models` and for nothing else, and it is not a gateway: it names
/// no endpoint, so [`Provider::all`] drops it and the account stays reachable. An entry that states
/// an endpoint is a gateway and keeps the id, so none of its models is the account's. A name is
/// trimmed, as the other strings an entry states are, and one with nothing left is dropped, since a
/// row for it could not be picked. Two names that trim to the same text make one row, because a row
/// is chosen by its key.
pub(crate) fn account_models(
    root: &serde_json::Map<String, serde_json::Value>,
) -> Vec<AccountModel> {
    let Some(block) = object(root, "provider") else {
        return Vec::new();
    };
    let Some(entry) = object(block, CHATGPT_ID) else {
        return Vec::new();
    };
    let options = object(entry, "options");
    if stated_endpoint(options).is_some() {
        return Vec::new();
    }
    let Some(named) = object(entry, "models") else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    named
        .iter()
        .filter_map(|(id, model)| {
            let id = id.trim();
            (!id.is_empty() && seen.insert(id)).then(|| AccountModel {
                id: id.to_string(),
                context_window: window(model.get("limit")),
            })
        })
        .collect()
}

/// The `models` block, in the order the file listed it.
///
/// `gateway_id` and `stated` are the entry's own, read again for a model that names its own `npm`
/// ([BACKEND-61](../../../docs/specs/backends.md#BACKEND-61)); `entry_protocol` is the entry's
/// already-resolved protocol, kept for a model that names none. `aliases` is set for a gateway and
/// not for AWS. An AWS entry's model id is the key, and `modelID` and `id` do not replace it
/// ([BACKEND-76](../../../docs/specs/backends.md#BACKEND-76)). The flag is set when a model key or
/// the id a request would send holds a reference this field does not read, inside a longer string
/// or as the whole value.
fn models(
    value: Option<&serde_json::Value>,
    gateway_id: &str,
    stated: Option<&str>,
    entry_protocol: Protocol,
    aliases: bool,
) -> (Vec<Model>, Option<(ValueField, ValueFault)>) {
    let Some(serde_json::Value::Object(block)) = value else {
        return (Vec::new(), None);
    };
    let mut refused = None;
    let kept = block
        .iter()
        .filter_map(|(key, body)| {
            // A value met while iterating the block, with no key to look it up by.
            let entry = body.as_object();
            if let Some(fault) = refused_model_id(key) {
                refused = Some((ValueField::Model, fault));
                return None;
            }
            let npm = entry.and_then(|entry| string(entry.get("npm")));
            let protocol = model_protocol(gateway_id, npm.as_deref(), stated, entry_protocol);
            let sent = if aliases {
                entry
                    .and_then(|entry| {
                        string(entry.get("modelID")).or_else(|| string(entry.get("id")))
                    })
                    .unwrap_or_else(|| key.clone())
            } else {
                key.clone()
            };
            if let Some(fault) = refused_model_id(&sent) {
                refused = Some((ValueField::Model, fault));
                return None;
            }
            let name = if aliases {
                entry
                    .and_then(|entry| string(entry.get("name")))
                    .unwrap_or_else(|| key.clone())
            } else {
                key.clone()
            };
            Some(Model {
                key: key.clone(),
                id: sent,
                name,
                npm,
                protocol,
                context_window: entry.and_then(|entry| window(entry.get("limit"))),
                output_limit: entry.and_then(|entry| ceiling(entry.get("limit"))),
                requests_per_minute: entry
                    .and_then(|entry| object(entry, "options"))
                    .and_then(|options| per_minute(options.get("requestsPerMinute"))),
                options: entry.and_then(|entry| {
                    object(entry, "options")
                        .filter(|options| !options.is_empty())
                        .cloned()
                }),
                variants: entry
                    .and_then(|entry| entry.get("variants"))
                    .map(variants)
                    .unwrap_or_default(),
            })
        })
        .collect();
    (kept, refused)
}

/// The `variants` block of a model: each name with an object body that is not `"disabled": true`.
fn variants(value: &serde_json::Value) -> Vec<Variant> {
    let serde_json::Value::Object(block) = value else {
        return Vec::new();
    };
    block
        .iter()
        .filter_map(|(name, body)| {
            // A value met while iterating the block, with no key to look it up by.
            let mut options = body.as_object()?.clone();
            let disabled = options.remove("disabled");
            (disabled != Some(serde_json::Value::Bool(true)) && !name.trim().is_empty()).then(
                || Variant {
                    name: name.clone(),
                    options,
                },
            )
        })
        .collect()
}

/// The window a `limit` block states, where it states a usable one.
///
/// opencode requires `context` and `output` together once `limit` is present, so a block naming only
/// one of them is not a `limit` and its figure is not read. Honoured because a copied block that
/// opencode rejects should not be read here as though it said something.
fn window(limit: Option<&serde_json::Value>) -> Option<u64> {
    let serde_json::Value::Object(limit) = limit? else {
        return None;
    };
    let context = limit.get("context")?.as_u64()?;
    limit.get("output")?.as_u64()?;
    (context > 0).then_some(context)
}

/// The reply ceiling a `limit` block states, where it states a usable one.
///
/// Read out of the same block and under the same rule as [`window`]: both halves have to be there
/// for either to be one, so a block opencode would reject says nothing here either. The figure it
/// states is the one it already means in that tool, which is what makes the block copyable.
fn ceiling(limit: Option<&serde_json::Value>) -> Option<u64> {
    let serde_json::Value::Object(limit) = limit? else {
        return None;
    };
    limit.get("context")?.as_u64()?;
    let output = limit.get("output")?.as_u64()?;
    (output > 0).then_some(output)
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::expect_used,
        reason = "a fixture that does not parse is a broken test, and the message names the fixture"
    )]
    #![expect(
        clippy::let_underscore_must_use,
        reason = "removing a scratch directory is best effort: the assertion already ran"
    )]
    use super::*;

    /// CLI-7: only the authority's userinfo goes. The regression it rejects is cutting at the last
    /// `@` of the whole string, which would eat a path or query that holds one.
    #[test]
    fn userinfo_is_dropped_from_the_authority_alone() {
        for (stated, shown) in [
            ("https://u:p@host.invalid/v1", "https://host.invalid/v1"),
            ("https://u:p@host.invalid:8443", "https://host.invalid:8443"),
            ("https://u:p@w@host.invalid/v1", "https://host.invalid/v1"),
            ("https://host.invalid/v1/@x", "https://host.invalid/v1/@x"),
            ("https://host.invalid?a=b@c", "https://host.invalid?a=b@c"),
            ("https://u@host.invalid#f", "https://host.invalid#f"),
            ("host.invalid/v1", "host.invalid/v1"),
        ] {
            assert_eq!(without_userinfo(stated), shown, "{stated}");
        }
    }

    /// BACKEND-68: the lists are read as arrays of ids, an empty `whitelist` is a list, and a
    /// value of another shape is no list.
    #[test]
    fn a_whitelist_and_a_blacklist_are_read_as_lists_of_ids() {
        let found = parsed(
            r#"{"provider": {
                "both": {"options": {"baseURL": "https://a.invalid/v1"},
                         "whitelist": ["x", " y ", 3, ""], "blacklist": ["z"]},
                "empty": {"options": {"baseURL": "https://b.invalid/v1"}, "whitelist": []},
                "wrong": {"options": {"baseURL": "https://c.invalid/v1"},
                          "whitelist": "x", "blacklist": {"z": 1}},
                "none": {"options": {"baseURL": "https://d.invalid/v1"}}
            }}"#,
        );
        let by = |id: &str| found.iter().find(|p| p.id == id).expect("provider");
        assert_eq!(by("both").whitelist, Some(vec!["x".into(), "y".into()]));
        assert_eq!(by("both").blacklist, ["z"]);
        assert_eq!(by("empty").whitelist, Some(Vec::new()));
        assert_eq!(by("wrong").whitelist, None);
        assert!(by("wrong").blacklist.is_empty());
        assert_eq!(by("none").whitelist, None);
    }

    fn parsed(text: &str) -> Vec<Provider> {
        let serde_json::Value::Object(root) = serde_json::from_str(text).expect("json") else {
            panic!("not an object");
        };
        Provider::all(&root)
    }

    /// The token a credential carries, for an assertion that has to say which one it is.
    ///
    /// A `Secret` answers no comparison, which is the point of it, so a test says what it wanted
    /// by reading the value out here rather than by putting an operator on the type.
    fn token(credential: &Credential) -> Option<&str> {
        match credential {
            Credential::Token(token) => Some(token.expose()),
            Credential::Absent | Credential::KeyFileUnusable(_) | Credential::NotNeeded => None,
        }
    }

    fn one(text: &str) -> Provider {
        let mut all = parsed(text);
        assert_eq!(all.len(), 1, "expected exactly one provider");
        all.remove(0)
    }

    const PLACEHOLDER_PROJECT: &str = "example-project-1";

    /// BACKEND-62: a `baseURL` whose `:` is followed by no readable port is not a gateway, and
    /// `refused` names the entry and the text written where the port belongs. The regressions it
    /// rejects are keeping the entry (the client then connects to the scheme's default port),
    /// reading a port as a number only when it is short, and accepting what `u16` cannot hold.
    #[test]
    fn a_base_url_whose_port_cannot_be_read_is_refused_naming_the_port() {
        for (base_url, port) in [
            ("https://gw.example.com:/v1", ""),
            ("https://gw.example.com:", ""),
            ("https://gw.example.com:abc/v1", "abc"),
            ("https://gw.example.com:99999/v1", "99999"),
            ("https://gw.example.com:65536/v1", "65536"),
            ("https://gw.example.com:+80/v1", "+80"),
            ("https://api.openai.com:/v1", ""),
            ("https://api.openai.com:+443/v1", "+443"),
            ("https://gw.example.com:8080:9/v1", "8080:9"),
            ("http://[::1]:/v1", ""),
            ("http://[::1]x/v1", "x"),
            ("https://user:secret@gw.example.com:x/v1", "x"),
            ("https://gw.example.com:x?next=http://y:80", "x"),
        ] {
            let text = format!(
                r#"{{"provider": {{"gw": {{"env": ["GW_TOKEN"], "options": {{"baseURL": "{base_url}"}}}}}}}}"#
            );
            let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
                panic!("not an object");
            };
            assert!(
                Provider::all(&root).is_empty(),
                "{base_url} was kept as a gateway"
            );
            assert_eq!(
                Provider::refused(&root),
                [(
                    "gw".to_string(),
                    PortFault {
                        port: port.to_string()
                    }
                )],
                "{base_url}"
            );
        }
        for base_url in [
            "https://gw.example.com/v1",
            "https://gw.example.com:8080/v1",
            "https://gw.example.com:0080/v1",
            "https://gw.example.com:65535",
            "http://[::1]:8080/v1",
            "http://[::1]/v1",
            "https://user:secret@gw.example.com:8080/v1",
            "https://gw.example.com/v1?port=:x",
        ] {
            let text =
                format!(r#"{{"provider": {{"gw": {{"options": {{"baseURL": "{base_url}"}}}}}}}}"#);
            let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
                panic!("not an object");
            };
            assert_eq!(Provider::all(&root).len(), 1, "{base_url}");
            assert!(Provider::refused(&root).is_empty(), "{base_url}");
        }
    }

    /// BACKEND-62: the port rule for a `baseURL` and an endpoint is the one a declared MCP url is
    /// held to (SERVERS-11). The regression it rejects is a second reading of a port that drifts
    /// from `remote`, so a url one accepts the other refuses.
    #[test]
    fn a_port_is_read_as_a_declared_mcp_url_reads_it() {
        let (mut readable, mut unreadable) = (0, 0);
        for scheme in ["http", "HTTPS"] {
            for host in ["h", "1.2.3.4", "[::1]", "[::1", "[::1]x", "h%41"] {
                for port in [
                    "", ":", ":80", ":0", ":+1", ":-1", ":x", ":65535", ":65536", ":1:2", ":080",
                ] {
                    for rest in ["", "/p", "?q", "#f"] {
                        let url = format!("{scheme}://{host}{port}{rest}");
                        let declared = crate::mcp::Declaration::http(url.clone()).is_ok();
                        let read = unreadable_port(&url).is_none();
                        assert_eq!(declared, read, "{url}");
                        match read {
                            true => readable += 1,
                            false => unreadable += 1,
                        }
                    }
                }
            }
        }
        assert!(
            readable > 50 && unreadable > 50,
            "{readable} readable, {unreadable} unreadable"
        );
    }

    /// BACKEND-62: only the entry with the bad port is dropped, and the others stand.
    #[test]
    fn a_refused_base_url_leaves_the_other_entries_standing() {
        let serde_json::Value::Object(root) = serde_json::from_str(
            r#"{"provider": {
                "bad": {"options": {"baseURL": "https://a.example.com:x/v1"}},
                "good": {"options": {"baseURL": "https://b.example.com:8443/v1"}}
            }}"#,
        )
        .expect("json") else {
            panic!("not an object");
        };
        let kept: Vec<String> = Provider::all(&root).into_iter().map(|it| it.id).collect();
        assert_eq!(kept, ["good"]);
        let refused: Vec<String> = Provider::refused(&root)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(refused, ["bad"]);
    }

    /// BACKEND-69: only `true` turns the key on. The regressions it rejects are any present value
    /// turning it on, and a string `"true"` being read as a switch.
    #[test]
    fn only_a_true_set_cache_key_turns_the_key_on() {
        let set = |value: &str| {
            parsed(&format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://gw.example.invalid/v1", "setCacheKey": {value}}}}}}}}}"#
            ))[0]
                .set_cache_key
        };
        assert!(set("true"));
        for other in ["false", r#""true""#, "1", "null"] {
            assert!(!set(other), "{other}");
        }
    }

    /// `options.maxRetries` has a place to be stated only where a `provider` entry wrote the
    /// provider. The Vertex service the environment names has none, so a rate-limited failure to it
    /// is not told to raise a count it cannot set. The fault this rejects: the flag true for every
    /// provider, or false for every provider.
    #[test]
    fn only_a_provider_written_in_an_entry_has_a_place_for_max_retries() {
        let entry = one_entry(&format!(
            r#"{{"options": {{"project": "{PLACEHOLDER_PROJECT}"}}}}"#
        ));
        assert!(entry.written_in_entry());

        let from_environment = Provider::from_environment(&|name: &str| {
            (name == crate::env_var::GOOGLE_CLOUD_PROJECT).then(|| PLACEHOLDER_PROJECT.to_string())
        })
        .expect("a project names the service");
        assert!(!from_environment.written_in_entry());
    }

    /// The `google-vertex` entry written as `entry`, which holds the whole block.
    fn one_entry(entry: &str) -> Provider {
        let text = format!(r#"{{"provider": {{"google-vertex": {entry}}}}}"#);
        let serde_json::Value::Object(root) = serde_json::from_str(&text).expect("json") else {
            panic!("not an object");
        };
        Provider::all(&root).pop().expect("one provider")
    }

    fn vertex(options: &str) -> Vec<Provider> {
        parsed(&format!(
            r#"{{"provider": {{"google-vertex": {{"options": {options}}}}}}}"#
        ))
    }

    /// The default location is `global`, whose host carries no location prefix.
    #[test]
    fn a_google_vertex_entry_is_reached_at_the_host_its_project_and_location_build() {
        let all = vertex(&format!(r#"{{"project": "{PLACEHOLDER_PROJECT}"}}"#));
        assert_eq!(all.len(), 1);
        assert_eq!(
            all[0].chat_completions_url(),
            "https://aiplatform.googleapis.com/v1/projects/example-project-1/locations/global/endpoints/openapi/chat/completions"
        );
        assert_eq!(all[0].host(), "aiplatform.googleapis.com");
    }

    #[test]
    fn a_google_vertex_entry_in_a_region_is_reached_at_that_regions_host() {
        let all = vertex(&format!(
            r#"{{"project": "{PLACEHOLDER_PROJECT}", "location": "us-central1"}}"#
        ));
        assert_eq!(all.len(), 1);
        assert_eq!(
            all[0].base_url,
            "https://us-central1-aiplatform.googleapis.com/v1/projects/example-project-1/locations/us-central1/endpoints/openapi"
        );
        assert_eq!(all[0].host(), "us-central1-aiplatform.googleapis.com");
    }

    /// BACKEND-65: a token goes to a Google Vertex host over https and to no other, whatever the
    /// entry states as its endpoint.
    #[test]
    fn only_a_project_reached_at_a_google_vertex_host_takes_the_google_cloud_token() {
        let takes = |options: String| vertex(&options)[0].takes_google_cloud_token();
        assert!(takes(format!(r#"{{"project": "{PLACEHOLDER_PROJECT}"}}"#)));
        assert!(takes(format!(
            r#"{{"project": "{PLACEHOLDER_PROJECT}", "location": "us-central1"}}"#
        )));
        // Express mode takes a key and no token.
        assert!(!takes("{}".to_string()));
        for stated in [
            "https://proxy.example.invalid/v1",
            "http://aiplatform.googleapis.com/v1",
            "https://aiplatform.googleapis.com.evil.invalid/v1",
            "https://aiplatform.googleapis.com@evil.invalid/v1",
            "https://evil.invalid/-aiplatform.googleapis.com",
            "https://aiplatform.googleapis.com:8443/v1",
            "https://evil-aiplatform.example.invalid/v1",
        ] {
            assert!(
                !takes(format!(
                    r#"{{"project": "{PLACEHOLDER_PROJECT}", "baseURL": "{stated}"}}"#
                )),
                "{stated}"
            );
        }
        assert!(
            takes(format!(
                r#"{{"project": "{PLACEHOLDER_PROJECT}", "baseURL": "{{env:VERTEX_HOST}}"}}"#
            )) == std::env::var("VERTEX_HOST").is_ok_and(|value| value.starts_with("https://")
                && value.contains("aiplatform.googleapis.com"))
        );
        assert!(takes(format!(
            r#"{{"project": "{PLACEHOLDER_PROJECT}", "baseURL": "https://europe-west4-aiplatform.googleapis.com/v1"}}"#
        )));
    }

    /// BACKEND-65: a key, or an `authorization` header the block wrote, is what authenticates the
    /// request, and no token is asked for beside it.
    #[test]
    fn a_key_or_an_authorization_header_of_the_blocks_own_leaves_no_need_for_a_token() {
        let none = |_: &str| None;
        let project = format!(r#""project": "{PLACEHOLDER_PROJECT}""#);
        let needs = |entry: String, lookup: &dyn Fn(&str) -> Option<String>| {
            let root: serde_json::Value =
                serde_json::from_str(&format!(r#"{{"provider": {{"google-vertex": {entry}}}}}"#))
                    .expect("json");
            let serde_json::Value::Object(root) = root else {
                panic!("not an object")
            };
            Provider::all(&root)[0].needs_google_cloud_token(lookup)
        };
        assert!(needs(format!(r#"{{"options": {{{project}}}}}"#), &none));
        assert!(!needs(
            format!(r#"{{"options": {{{project}, "apiKey": "a-key"}}}}"#),
            &none
        ));
        assert!(!needs(
            format!(r#"{{"env": ["GOOGLE_API_KEY"], "options": {{{project}}}}}"#),
            &|name| (name == "GOOGLE_API_KEY").then(|| "a-key".to_string())
        ));
        assert!(!needs(
            format!(r#"{{"options": {{{project}, "headers": {{"Authorization": "Bearer x"}}}}}}"#),
            &none
        ));
        assert!(!needs(
            format!(r#"{{"options": {{{project}, "headers": {{"X-Goog-Api-Key": "a-key"}}}}}}"#),
            &none
        ));
        assert_eq!(
            Provider::bearer_header("placeholder-t"),
            ("authorization", "Bearer placeholder-t".to_string())
        );
    }

    /// BACKEND-65: a `google-vertex` block whose `options.keyFile` names a file that gives no key has
    /// no key resolving, as an unset variable has none, so the Google Cloud token is asked for and
    /// the request is not refused as BACKEND-16 refuses it for another gateway. An `options.apiKey`
    /// in the same block does not stand in for the file. A file that holds a usable key is the key,
    /// read from the file and sent in the key header, and the token is not asked for. The
    /// regressions it rejects are a Vertex block that reads an unusable file as a credential that is
    /// present, which refuses the request of a person signed in with the CLI, and one that asks the
    /// CLI although the file gave a key.
    #[test]
    fn a_vertex_key_file_gives_the_key_or_leaves_the_google_cloud_token_in_use() {
        let (directory, file) = a_key_file("vertex", "");
        let path = file.to_str().expect("a path");
        let project = format!(r#""project": "{PLACEHOLDER_PROJECT}""#);
        let block = |key_file: &str, api_key: Option<&str>| {
            let api_key = api_key
                .map(|key| format!(r#", "apiKey": "{key}""#))
                .unwrap_or_default();
            one_entry(&format!(
                r#"{{"options": {{{project}, "keyFile": {}{api_key}}}}}"#,
                serde_json::json!(key_file)
            ))
        };
        let none = |_: &str| None;
        let long = "k".repeat(4097);
        for (contents, written) in [
            (None, path),
            (Some("\n"), path),
            (Some("two words"), path),
            (Some(long.as_str()), path),
            (Some("a-key"), "~/key.txt"),
        ] {
            match contents {
                Some(text) => std::fs::write(&file, text).expect("a file"),
                None => std::fs::remove_file(&file).expect("a file to remove"),
            }
            for api_key in [Some("stale-api-key"), None] {
                let provider = block(written, api_key);
                assert!(
                    matches!(provider.credential(none), Credential::KeyFileUnusable(_)),
                    "{contents:?} with {api_key:?}"
                );
                assert!(
                    provider.needs_google_cloud_token(none),
                    "{contents:?} with {api_key:?}"
                );
            }
        }

        std::fs::write(&file, "from-the-vertex-key-file\n").expect("a file");
        for api_key in [Some("stale-api-key"), None] {
            let provider = block(path, api_key);
            let (credential, source) = provider.credential_and_source(none);
            assert_eq!(token(&credential), Some("from-the-vertex-key-file"));
            assert_eq!(source, Some(Source::KeyFile));
            assert!(!provider.needs_google_cloud_token(none), "{api_key:?}");
            assert_eq!(
                provider.credential_header("from-the-vertex-key-file"),
                (VERTEX_KEY_HEADER, "from-the-vertex-key-file".to_string())
            );
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_google_vertex_entry_without_a_project_is_reached_in_express_mode() {
        for options in [
            "{}",
            r#"{"location": "us-central1"}"#,
            r#"{"project": "   "}"#,
        ] {
            let all = vertex(options);
            assert_eq!(all.len(), 1, "{options}");
            assert_eq!(all[0].protocol(), Protocol::GenerateContent, "{options}");
            assert_eq!(
                all[0].base_url, "https://aiplatform.googleapis.com/v1",
                "{options}"
            );
            assert_eq!(all[0].host(), "aiplatform.googleapis.com", "{options}");
        }
        let with_project = vertex(&format!(r#"{{"project": "{PLACEHOLDER_PROJECT}"}}"#));
        assert_eq!(with_project[0].protocol(), Protocol::ChatCompletions);
    }

    /// BACKEND-58: an express entry is a key that is missing while it names none, and one that
    /// authenticates by a header of its own is not express mode, so a report says it needs no key
    /// as it does for any block that names none. The regressions it rejects: an `is_vertex_express`
    /// that reads only the protocol and the host, which reports the header-authenticated entry as
    /// missing a key, and a reported credential that stays `NotNeeded` for the express entry.
    #[test]
    fn an_express_entry_is_reported_missing_a_key_unless_a_header_of_its_own_authenticates_it() {
        let express = one_entry("{}");
        assert!(express.is_vertex_express());
        assert!(matches!(
            express.credential_as_reported(|_| Err(std::env::VarError::NotPresent)),
            (Credential::Absent, None)
        ));
        for header in ["authorization", "X-Goog-Api-Key"] {
            let own = one_entry(&format!(
                r#"{{"options": {{"headers": {{"{header}": "a-value"}}}}}}"#
            ));
            assert!(!own.is_vertex_express(), "{header}");
            assert!(
                matches!(
                    own.credential_as_reported(|_| Err(std::env::VarError::NotPresent)),
                    (Credential::NotNeeded, None)
                ),
                "{header}"
            );
        }
        let mut stored = one_entry("{}");
        stored.stored_key = Some(Secret::new("stored-placeholder"));
        assert!(matches!(
            stored.credential_as_reported(|_| Err(std::env::VarError::NotPresent)),
            (Credential::Token(_), Some(Source::Stored))
        ));
        let project = one_entry(&format!(
            r#"{{"options": {{"project": "{PLACEHOLDER_PROJECT}"}}}}"#
        ));
        assert!(!project.is_vertex_express());
    }

    #[test]
    fn an_express_request_goes_to_the_publisher_and_model_it_names() {
        let express = vertex("{}");
        assert_eq!(
            express[0].generate_content_url("google/gemini-2.5-flash", false),
            Some(
                "https://aiplatform.googleapis.com/v1/publishers/google/models/gemini-2.5-flash:generateContent"
                    .to_string()
            )
        );
        assert_eq!(
            express[0].generate_content_url("gemini-2.5-flash", true),
            Some(
                "https://aiplatform.googleapis.com/v1/publishers/google/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
                    .to_string()
            )
        );
    }

    /// The model is written into the path, so a name that could change the route has no URL.
    #[test]
    fn a_model_name_that_would_move_an_express_request_has_no_url() {
        let express = vertex("{}");
        for model in [
            "",
            "google/",
            "/gemini",
            "google/gemini/extra",
            "google/gemini?x=1",
            "google/gemini#frag",
            "google/gem@ini",
            "google/gemini:other",
            "evil.invalid/../x",
            "../gemini",
            "./gemini",
            "google/..",
            "google/.",
            "google/ge mini",
        ] {
            assert_eq!(
                express[0].generate_content_url(model, false),
                None,
                "{model:?}"
            );
        }
    }

    /// An entry stating an endpoint and no project keeps the route it had unless it names the SDK
    /// that says the endpoint takes Vertex's own API.
    #[test]
    fn a_stated_endpoint_with_no_project_keeps_chat_completions_unless_the_sdk_says_otherwise() {
        let plain = vertex(r#"{"baseURL": "https://proxy.example.invalid/v1"}"#);
        assert_eq!(plain[0].protocol(), Protocol::ChatCompletions);
        assert_eq!(
            plain[0].completion_url(),
            "https://proxy.example.invalid/v1/chat/completions"
        );
        let other_sdk = one_entry(
            r#"{"npm": "@ai-sdk/openai-compatible",
                "options": {"baseURL": "https://proxy.example.invalid/v1"}}"#,
        );
        assert_eq!(other_sdk.protocol(), Protocol::ChatCompletions);
    }

    #[test]
    fn a_stated_endpoint_is_where_an_express_entry_is_reached() {
        let all = [one_entry(
            r#"{"npm": "@ai-sdk/google-vertex",
                "options": {"baseURL": "https://proxy.example.invalid/v1/"}}"#,
        )];
        assert_eq!(all[0].protocol(), Protocol::GenerateContent);
        assert_eq!(
            all[0].generate_content_url("google/gemini-2.5-flash", false),
            Some(
                "https://proxy.example.invalid/v1/publishers/google/models/gemini-2.5-flash:generateContent"
                    .to_string()
            )
        );
    }

    /// Both values are written into the URL, so one that could change the host or the route
    /// would carry the key somewhere the person did not name.
    #[test]
    fn a_project_or_location_that_would_move_the_request_configures_nothing() {
        for project in [
            "p/../other",
            "p@evil.invalid",
            "p?x=1",
            "p#frag",
            "-leading",
            "has space",
            "p\\q",
        ] {
            let options = serde_json::json!({"project": project}).to_string();
            assert!(
                vertex(&options).is_empty(),
                "project {project:?} was accepted"
            );
        }
        for location in [
            "evil.invalid/",
            "x@y",
            "US-CENTRAL1",
            "a.b",
            "us central",
            "a/b",
            "a:443",
        ] {
            let options = serde_json::json!({"project": PLACEHOLDER_PROJECT, "location": location})
                .to_string();
            assert!(
                vertex(&options).is_empty(),
                "location {location:?} was accepted"
            );
        }
    }

    /// The compiled list is exactly the four ids the `global` endpoint answered, and a preview is
    /// not among them. Compared with literals rather than with the constant, which would pass
    /// whatever the constant held.
    #[test]
    fn the_compiled_vertex_list_is_the_four_answered_ids_and_no_preview() {
        let all = vertex(&format!(r#"{{"project": "{PLACEHOLDER_PROJECT}"}}"#));
        let roster = all[0].compiled_roster().expect("offered");
        assert_eq!(
            roster,
            [
                "google/gemini-3.1-flash-lite",
                "google/gemini-2.5-pro",
                "google/gemini-2.5-flash",
                "google/gemini-2.5-flash-lite",
            ]
        );
        assert!(
            roster.iter().all(|id| !id.contains("preview")),
            "a preview model was compiled in: {roster:?}"
        );
    }

    /// A sign-in records the entry [`vertex_entry`] builds and names the host [`Provider::google_vertex`]
    /// reads from it, so the host a person is told a key goes to is the one a session sends it to: the
    /// entry written, read back as a block, reaches the same endpoint in the same protocol. No project
    /// is express mode and the entry holds no field, so a location typed beside none is not written.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_entry_a_sign_in_records_reaches_the_host_it_names() {
        for (project, location, wanted) in [
            (None, None, "https://aiplatform.googleapis.com/v1"),
            (
                None,
                Some("us-central1"),
                "https://aiplatform.googleapis.com/v1",
            ),
            (
                Some(PLACEHOLDER_PROJECT),
                None,
                "https://aiplatform.googleapis.com/v1/projects/example-project-1/locations/global/endpoints/openapi",
            ),
            (
                Some(PLACEHOLDER_PROJECT),
                Some("europe-west4"),
                "https://europe-west4-aiplatform.googleapis.com/v1/projects/example-project-1/locations/europe-west4/endpoints/openapi",
            ),
        ] {
            let (named, entry) = Provider::google_vertex(project, location).expect("a service");
            let mut block = serde_json::Map::new();
            block.insert(GOOGLE_VERTEX_ID.to_string(), entry.clone().into());
            let mut root = serde_json::Map::new();
            root.insert("provider".to_string(), block.into());
            let read = Provider::all(&root)
                .pop()
                .expect("the entry names a service");
            assert_eq!(named.base_url, wanted, "{project:?} {location:?}");
            assert_eq!(read.base_url, wanted, "{project:?} {location:?}");
            assert_eq!(
                read.protocol(),
                named.protocol(),
                "{project:?} {location:?}"
            );
            assert_eq!(read.host(), named.host(), "{project:?} {location:?}");
        }
        let (express, entry) = Provider::google_vertex(None, Some("us-central1")).expect("express");
        assert!(entry.is_empty(), "express mode wrote {entry:?}");
        assert_eq!(express.protocol(), Protocol::GenerateContent);
        let (project, entry) =
            Provider::google_vertex(Some(PLACEHOLDER_PROJECT), None).expect("a project");
        assert_eq!(project.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            serde_json::Value::Object(entry),
            serde_json::json!({"options": {"project": PLACEHOLDER_PROJECT, "location": "global"}})
        );
    }

    /// A project or location the endpoint cannot be built from names no service and no entry, which is
    /// what a sign-in checks before it asks for a key. Express mode reads no location, so a project-less
    /// entry is built whatever location is given with it, and the two helpers hold the rule the
    /// endpoint holds.
    #[test]
    fn a_project_or_location_the_endpoint_refuses_names_no_service_and_no_entry() {
        for project in ["a/b", "a@b", "a?b", "a#b", "-a", "_a", "a b", "", "a\u{e9}"] {
            assert!(!is_vertex_project(project), "{project:?}");
            assert!(
                Provider::google_vertex(Some(project), None).is_none(),
                "{project:?}"
            );
            assert!(vertex_entry(Some(project), None).is_none(), "{project:?}");
        }
        for location in ["US", "us central", "us/1", "us@1", "a.b", ""] {
            assert!(!is_vertex_location(location), "{location:?}");
            assert!(
                Provider::google_vertex(Some(PLACEHOLDER_PROJECT), Some(location)).is_none(),
                "{location:?}"
            );
        }
        for project in ["a", "9", "a_b.c:d-9"] {
            assert!(is_vertex_project(project), "{project:?}");
        }
        for location in ["global", "us-central1", "europe-west4"] {
            assert!(is_vertex_location(location), "{location:?}");
        }
    }

    /// Every character Google allows is accepted, so a check tightened past the clause does not
    /// quietly configure nothing for a real project.
    #[test]
    fn a_project_and_location_holding_only_allowed_characters_are_accepted() {
        let options =
            serde_json::json!({"project": "a_b.c:d-9", "location": "us-central1"}).to_string();
        let all = vertex(&options);
        assert_eq!(all.len(), 1, "an allowed project or location was refused");
        assert_eq!(
            all[0].base_url,
            "https://us-central1-aiplatform.googleapis.com/v1/projects/a_b.c:d-9/locations/us-central1/endpoints/openapi"
        );
        let digit_first = serde_json::json!({"project": "9project"}).to_string();
        assert_eq!(
            vertex(&digit_first).len(),
            1,
            "a project starting with a digit was refused"
        );
    }

    #[test]
    fn a_stated_endpoint_beats_the_google_vertex_host() {
        let all = vertex(&format!(
            r#"{{"project": "{PLACEHOLDER_PROJECT}", "baseURL": "https://proxy.example.invalid/v1"}}"#
        ));
        assert_eq!(all[0].base_url, "https://proxy.example.invalid/v1");
        let no_project = vertex(r#"{"baseURL": "https://proxy.example.invalid/v1"}"#);
        assert_eq!(no_project[0].base_url, "https://proxy.example.invalid/v1");
    }

    #[test]
    fn a_google_vertex_key_is_sent_in_its_own_header() {
        let all = vertex(&format!(r#"{{"project": "{PLACEHOLDER_PROJECT}"}}"#));
        assert_eq!(
            all[0].credential_header("a-key"),
            ("x-goog-api-key", "a-key".to_string())
        );
        let other =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "https://example.invalid/v1"}}}}"#);
        assert_eq!(
            other.credential_header("a-token"),
            ("authorization", "Bearer a-token".to_string())
        );
        assert_eq!(all[0].compiled_roster(), Some(VERTEX_MODELS));
        assert_eq!(other.compiled_roster(), None);
        assert!(all[0].takes_extra_content());
        assert!(!other.takes_extra_content());
    }

    /// Reads one entry as the `provider` block of a settings file would hold it.
    fn cloudflare(id: &str, entry: &str) -> Vec<Provider> {
        let text = format!(r#"{{"provider": {{"{id}": {entry}}}}}"#);
        Provider::all(
            serde_json::from_str::<serde_json::Value>(&text)
                .unwrap()
                .as_object()
                .unwrap(),
        )
    }

    /// A Cloudflare entry names an account or gateway id instead of a host, so the request has to go to
    /// the host those ids build: a key sent anywhere else is a key sent to the wrong route.
    #[test]
    fn a_cloudflare_entry_is_reached_at_the_host_its_ids_build() {
        let workers = cloudflare(
            "cloudflare-workers-ai",
            r#"{"options": {"accountId": "abc123"}}"#,
        );
        assert_eq!(
            workers[0].base_url,
            "https://api.cloudflare.com/client/v4/accounts/abc123/ai/v1"
        );
        assert_eq!(workers[0].env, ["CLOUDFLARE_API_KEY"]);
        let gateway = cloudflare(
            "cloudflare-ai-gateway",
            r#"{"options": {"accountId": "abc123", "gatewayId": "my-gw_1"}}"#,
        );
        assert_eq!(
            gateway[0].base_url,
            "https://gateway.ai.cloudflare.com/v1/abc123/my-gw_1/compat"
        );
        assert_eq!(
            gateway[0].chat_completions_url(),
            "https://gateway.ai.cloudflare.com/v1/abc123/my-gw_1/compat/chat/completions"
        );
        assert_eq!(gateway[0].env, ["CLOUDFLARE_API_TOKEN"]);
    }

    /// An Azure entry names a resource instead of a host, so the request goes to the host the
    /// resource name builds, at the `/openai/v1` route, and the model key is the deployment name.
    #[test]
    fn an_azure_entry_is_reached_at_the_host_its_resource_name_builds() {
        let all = cloudflare(
            "azure",
            r#"{"options": {"resourceName": "my-resource"}, "models": {"gpt-4o": {}}}"#,
        );
        assert_eq!(
            all[0].base_url,
            "https://my-resource.openai.azure.com/openai/v1"
        );
        assert_eq!(
            all[0].chat_completions_url(),
            "https://my-resource.openai.azure.com/openai/v1/chat/completions"
        );
        assert_eq!(all[0].env, ["AZURE_API_KEY"]);
        assert!(all[0].offers("gpt-4o"));
        assert!(!all[0].endpoint_compiled_in);
    }

    /// A resource name is written into a host, so one that is not a host label would send the key to
    /// another host; such an entry configures nothing.
    #[test]
    fn an_azure_resource_name_that_is_not_a_host_label_configures_nothing() {
        let long = "a".repeat(64);
        for resource in [
            "evil.example/x",
            "a@b",
            "a?b",
            "a#b",
            "",
            "-a",
            "a-",
            "a.b",
            "a b",
            long.as_str(),
        ] {
            let options = format!(r#"{{"options": {{"resourceName": "{resource}"}}}}"#);
            assert!(cloudflare("azure", &options).is_empty(), "{resource:?}");
        }
        assert!(cloudflare("azure", r#"{"models": {"gpt-4o": {}}}"#).is_empty());
        let longest = "a".repeat(63);
        let options = format!(r#"{{"options": {{"resourceName": "{longest}"}}}}"#);
        assert_eq!(cloudflare("azure", &options).len(), 1);
    }

    /// A stated endpoint wins over the host a resource name builds.
    #[test]
    fn a_stated_endpoint_beats_the_azure_host() {
        let all = cloudflare(
            "azure",
            r#"{"options": {"resourceName": "my-resource", "baseURL": "https://proxy.example.invalid/v1"}}"#,
        );
        assert_eq!(all[0].base_url, "https://proxy.example.invalid/v1");
        let no_resource = cloudflare(
            "azure",
            r#"{"options": {"baseURL": "https://proxy.example.invalid/v1"}}"#,
        );
        assert_eq!(no_resource[0].base_url, "https://proxy.example.invalid/v1");
        assert_eq!(no_resource[0].env, ["AZURE_API_KEY"]);
    }

    /// COMPAT-001: an `azure` entry written before BACKEND-79 that states a `baseURL` on a
    /// non-Azure proxy and an `apiKey`, with no `resourceName`, is still held and reached at that
    /// `baseURL`. Its key goes in the `api-key` header and no `authorization` header, redirects
    /// are refused, and it offers no roster beyond its own `models`.
    #[test]
    fn an_old_azure_entry_stating_a_proxy_base_url_is_sent_its_key_in_api_key() {
        let all = cloudflare(
            "azure",
            r#"{"options": {"baseURL": "https://proxy.example.com/v1", "apiKey": "old-key"},
                "models": {"gpt-4o": {}}}"#,
        );
        assert_eq!(all.len(), 1);
        let provider = &all[0];
        assert_eq!(provider.base_url, "https://proxy.example.com/v1");
        assert_eq!(
            provider.credential_header("old-key"),
            ("api-key", "old-key".to_string())
        );
        assert_ne!(provider.credential_header("old-key").0, "authorization");
        assert!(
            provider.at_azure(),
            "the client refuses redirects for an entry where this holds"
        );
        assert!(
            provider.has_no_roster(),
            "a listing is not asked of the proxy"
        );
        assert_eq!(provider.compiled_roster(), None);
        assert!(provider.offers("gpt-4o"));
        assert!(!provider.offers("gpt-4o-mini"));
        assert!(!provider.endpoint_compiled_in);
    }

    /// BACKEND-13: a block copied from opencode is read as it is written. Fields this program does
    /// not read, at the entry, in `options` and in a model, are read past, and nothing beyond what
    /// opencode requires is required: no `baseURL`, no `env` and no `apiKey`.
    #[test]
    fn an_opencode_azure_block_with_fields_this_program_does_not_read_is_read_unedited() {
        let all = cloudflare(
            "azure",
            r#"{
                "npm": "@ai-sdk/azure",
                "name": "Azure",
                "somethingNew": {"nested": [1, 2]},
                "options": {
                    "resourceName": "my-resource",
                    "apiVersion": "2025-01-01-preview",
                    "useDeploymentBasedUrls": true,
                    "somethingNew": 7
                },
                "models": {
                    "gpt-4o": {
                        "name": "GPT-4o",
                        "limit": {"context": 128000, "output": 16384},
                        "somethingNew": "x"
                    }
                }
            }"#,
        );
        assert_eq!(all.len(), 1);
        assert_eq!(
            all[0].base_url,
            "https://my-resource.openai.azure.com/openai/v1"
        );
        assert_eq!(all[0].env, ["AZURE_API_KEY"]);
        assert!(all[0].offers("gpt-4o"));
    }

    /// BACKEND-17: only the id `azure` is read as an Azure entry. An entry under another id that
    /// names a resource and no endpoint has no endpoint and no known name, so it configures no
    /// service.
    #[test]
    fn only_the_id_azure_is_built_a_host_from_a_resource_name() {
        for id in ["azure-openai", "Azure", "azure ", "my-azure", "azure2"] {
            let all = cloudflare(
                id,
                r#"{"options": {"resourceName": "my-resource"}, "models": {"gpt-4o": {}}}"#,
            );
            assert!(all.is_empty(), "{id:?} was built a host");
        }
    }

    /// BACKEND-49: the host is built from a validated resource name and the suffix compiled in. A
    /// name that holds anything but ASCII letters, digits and `-` builds nothing, whatever it would
    /// do to the host, and a name the environment gives is trimmed and then held to the same rule.
    #[test]
    fn the_azure_host_is_the_compiled_in_suffix_after_a_validated_label() {
        assert_eq!(
            azure_endpoint(Some("My-Resource-01")).as_deref(),
            Some("https://My-Resource-01.openai.azure.com/openai/v1")
        );
        for resource in [
            "r1\n",
            " r1",
            "r1\r\nhost: evil",
            "r\u{e9}",
            "\u{ff41}bc",
            "a\u{0}b",
            "a_b",
            "a/b",
            "a\\b",
            "a:80",
            "a%2eb",
            "a.b",
            "1.2.3.4",
        ] {
            assert_eq!(azure_endpoint(Some(resource)), None, "{resource:?}");
        }
        assert_eq!(azure_endpoint(None), None);

        let lookup = |name: &str| match name {
            "AZURE_RESOURCE_NAME" => Some("  padded-resource \n".to_string()),
            "AZURE_API_KEY" => Some("a-key".to_string()),
            _ => None,
        };
        let completed = Provider::azure_from_environment(None, &lookup).unwrap();
        assert_eq!(
            completed.base_url,
            "https://padded-resource.openai.azure.com/openai/v1"
        );
        let inner = |name: &str| match name {
            "AZURE_RESOURCE_NAME" => Some("ok.evil.example".to_string()),
            "AZURE_API_KEY" => Some("a-key".to_string()),
            _ => None,
        };
        assert!(Provider::azure_from_environment(None, &inner).is_none());
    }

    /// The key goes in `api-key`, bare, and an entry that names its own variable keeps it.
    #[test]
    fn an_azure_key_is_sent_in_the_api_key_header_and_no_authorization() {
        let all = cloudflare(
            "azure",
            r#"{"options": {"resourceName": "r1"}, "env": ["MY_KEY"]}"#,
        );
        assert_eq!(
            all[0].credential_header("a-key"),
            ("api-key", "a-key".to_string())
        );
        assert_eq!(all[0].env, ["MY_KEY"]);
        // A block cannot add the credential header beside the key, and may send its own
        // `authorization`, as one for Vertex AI may.
        let refused = cloudflare(
            "azure",
            r#"{"options": {"resourceName": "r1", "headers": {"API-Key": "x", "x-tenant": "t"}}, "env": ["MY_KEY"]}"#,
        );
        let sent: Vec<String> = refused[0]
            .request_headers(|_: &str| None)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(sent, ["x-tenant"]);
    }

    /// An Azure entry states what to be reached at; the environment completes only an entry that
    /// states none, and never overrides a stated name.
    #[test]
    fn azure_resource_name_from_the_environment_completes_an_entry_that_states_none() {
        let lookup = |name: &str| match name {
            "AZURE_RESOURCE_NAME" => Some("env-resource".to_string()),
            "AZURE_API_KEY" => Some("a-key".to_string()),
            _ => None,
        };
        let entry: serde_json::Value =
            serde_json::from_str(r#"{"models": {"gpt-4o": {}}}"#).unwrap();
        let pending = entry.as_object().unwrap();
        let completed = Provider::azure_from_environment(Some(pending), &lookup).unwrap();
        assert_eq!(
            completed.base_url,
            "https://env-resource.openai.azure.com/openai/v1"
        );
        assert!(completed.offers("gpt-4o"));
        let bare = Provider::azure_from_environment(None, &lookup).unwrap();
        assert_eq!(bare.id, "azure");
        assert!(!bare.written_in_entry());
        // No key and no entry: the variable alone names no service.
        assert!(
            Provider::azure_from_environment(None, &|n: &str| (n == "AZURE_RESOURCE_NAME")
                .then(|| "env-resource".to_string()))
            .is_none()
        );
        // A resource that is not a host label completes nothing.
        assert!(
            Provider::azure_from_environment(Some(pending), &|n: &str| (n
                == "AZURE_RESOURCE_NAME")
                .then(|| "evil.example/x".to_string()))
            .is_none()
        );
        // An entry that states a resource, valid or not, is read as written.
        let stated: serde_json::Value =
            serde_json::from_str(r#"{"options": {"resourceName": "a.b"}}"#).unwrap();
        assert!(Provider::azure_from_environment(stated.as_object(), &lookup).is_none());
    }

    /// An id is written into the path of a compiled-in host, so one holding `/`, `@`, `?` or `#` would
    /// send the key to another route; such an entry must configure nothing rather than a moved request.
    #[test]
    fn a_cloudflare_id_that_would_move_the_request_configures_nothing() {
        for account in ["a/b", "a@evil.invalid", "a?x", "a#x", "", "a.b"] {
            let options =
                format!(r#"{{"options": {{"accountId": "{account}", "gatewayId": "g"}}}}"#);
            for id in ["cloudflare-workers-ai", "cloudflare-ai-gateway"] {
                assert!(cloudflare(id, &options).is_empty(), "{id} {account}");
            }
        }
        for gateway in ["g/x", "g@evil.invalid", "g?x", "g#x", "", "g.x"] {
            let options =
                format!(r#"{{"options": {{"accountId": "a1", "gatewayId": "{gateway}"}}}}"#);
            assert!(
                cloudflare("cloudflare-ai-gateway", &options).is_empty(),
                "{gateway}"
            );
        }
        assert!(cloudflare("cloudflare-workers-ai", "{}").is_empty());
        assert!(
            cloudflare(
                "cloudflare-ai-gateway",
                r#"{"options": {"accountId": "a1"}}"#
            )
            .is_empty()
        );
    }

    /// A person who states an endpoint or names a credential has said where the key goes, so neither is
    /// overridden by the host built from the ids or by the default token variable.
    #[test]
    fn a_stated_endpoint_beats_the_cloudflare_host_and_a_named_credential_beats_the_default() {
        let all = cloudflare(
            "cloudflare-workers-ai",
            r#"{"env": ["MY_KEY"], "options": {"baseURL": "https://proxy.example.invalid/v1/"}}"#,
        );
        assert_eq!(all[0].base_url, "https://proxy.example.invalid/v1");
        assert_eq!(all[0].env, ["MY_KEY"]);
        let keyed = cloudflare(
            "cloudflare-workers-ai",
            r#"{"options": {"accountId": "a1", "apiKey": "k"}}"#,
        );
        assert!(keyed[0].env.is_empty());
        let proxied = cloudflare(
            "cloudflare-workers-ai",
            r#"{"options": {"baseURL": "https://proxy.example.invalid/v1"}}"#,
        );
        assert!(proxied[0].env.is_empty());
        assert!(
            cloudflare(
                "some-other",
                r#"{"options": {"baseURL": "https://x.invalid/v1"}}"#
            )[0]
            .env
            .is_empty()
        );
    }

    /// BACKEND-16, BACKEND-67: a Cloudflare entry that names a `keyFile` has said where its key
    /// lives, so the variable it reads where it names no credential is not read: with
    /// `CLOUDFLARE_API_KEY` exported, the file's key is the credential, and a file that gives no key
    /// is refused with the variable not standing in. The same entry without a `keyFile` reads the
    /// variable. The regression it rejects is a block whose file is not counted as naming a
    /// credential, which adds the default variable, and a variable is read before a file.
    #[test]
    fn a_cloudflare_entry_naming_a_key_file_does_not_read_its_default_variable() {
        let (directory, file) = a_key_file("cloudflare", "from-the-cloudflare-file\n");
        let exported = |name: &str| {
            (name == "CLOUDFLARE_API_KEY").then(|| "placeholder-from-the-variable".to_string())
        };
        let entry = |extra: String| {
            cloudflare(
                "cloudflare-workers-ai",
                &format!(r#"{{"options": {{"accountId": "abc123"{extra}}}}}"#),
            )
        };
        let named = entry(format!(
            r#", "keyFile": {}"#,
            serde_json::json!(file.to_str().expect("a path"))
        ));
        assert_eq!(
            token(&named[0].credential(exported)),
            Some("from-the-cloudflare-file")
        );
        assert!(named[0].env.is_empty());
        std::fs::remove_file(&file).expect("a file to remove");
        assert!(matches!(
            named[0].credential(exported),
            Credential::KeyFileUnusable(KeyFileFault::Unreadable)
        ));

        let unnamed = entry(String::new());
        assert_eq!(unnamed[0].env, ["CLOUDFLARE_API_KEY"]);
        assert_eq!(
            token(&unnamed[0].credential(exported)),
            Some("placeholder-from-the-variable")
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The point of the block: a `provider` entry copied out of `opencode.json` configures this
    /// agent without being rewritten first.
    #[test]
    fn a_provider_block_is_read() {
        let provider = one(r#"{"provider": {"openrouter": {
                "name": "OpenRouter",
                "env": ["OPENROUTER_API_KEY"],
                "options": {"baseURL": "https://openrouter.ai/api/v1"},
                "models": {"z-ai/glm-4.6": {}}
            }}}"#);
        assert_eq!(provider.id, "openrouter");
        assert_eq!(provider.display_name(), "OpenRouter");
        assert_eq!(provider.base_url, "https://openrouter.ai/api/v1");
        assert_eq!(provider.env, ["OPENROUTER_API_KEY"]);
        assert!(provider.offers("z-ai/glm-4.6"));

        // A block that names no display name is shown as the known name for its id.
        let unnamed = one(r#"{"provider": {"openrouter": {"env": ["OPENROUTER_API_KEY"]}}}"#);
        assert_eq!(unnamed.display_name(), "OpenRouter");
        let other = one(
            r#"{"provider": {"local": {"env": ["A_KEY"], "options": {"baseURL": "http://localhost:1/v1"}}}}"#,
        );
        assert_eq!(other.display_name(), "local");
    }

    /// BACKEND-76: `modelID` is the sent id, then `id`, then the key. `name` is the label, then the
    /// key. A blank value is absent. The sent id does not select the entry.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn model_id_is_the_sent_id_ahead_of_id_and_the_key_and_name_is_the_label() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://gw.example.invalid/v1"},
                "models": {
                    "coding-default": {"modelID": "gpt-4o", "id": "loses", "name": "Coding"},
                    "from-id": {"id": "  from-the-id  ", "name": "  "},
                    "plain": {"modelID": " ", "id": "", "name": ""},
                    "trimmed": {"modelID": "  sent  "}
                }
            }}}"#);
        let coding = provider.model("coding-default").expect("the key");
        assert_eq!(coding.id, "gpt-4o");
        assert_eq!(coding.name, "Coding");
        assert_eq!(coding.key, "coding-default");
        assert!(provider.model("gpt-4o").is_none());
        assert!(provider.model("loses").is_none());
        assert!(!provider.offers("gpt-4o"));
        let from_id = provider.model("from-id").expect("the key");
        assert_eq!(from_id.id, "from-the-id");
        assert_eq!(from_id.name, "from-id");
        let plain = provider.model("plain").expect("the key");
        assert_eq!(
            (plain.id.as_str(), plain.name.as_str(), plain.key.as_str()),
            ("plain", "plain", "plain")
        );
        let trimmed = provider.model("trimmed").expect("the key");
        assert_eq!(trimmed.id, "sent");
        assert_eq!(trimmed.name, "trimmed");
    }

    /// The block that configures this account in the other tool, copied across unedited. Its models
    /// are keyed by inference-profile ARN, and the credential is the AWS chain rather than a token,
    /// so nothing here names one.
    #[test]
    fn an_aws_block_configures_bedrock_rather_than_a_gateway() {
        let provider = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2", "profile": "claude-code-bedrock-sso"},
                "models": {
                    "arn:aws:bedrock:us-west-2:1:application-inference-profile/abc": {
                        "name": "GPT-5.6 Sol (Bedrock)",
                        "limit": {"context": 1050000, "output": 128000}
                    }
                }
            }}}"#);

        let bedrock = provider.bedrock.as_ref().expect("an AWS account");
        assert_eq!(bedrock.region, "us-west-2");
        assert_eq!(bedrock.profile.as_deref(), Some("claude-code-bedrock-sso"));
        assert_eq!(
            provider.base_url,
            "https://bedrock-runtime.us-west-2.amazonaws.com"
        );
        assert!(
            provider.env.is_empty() && provider.api_key.is_none(),
            "an AWS entry named a bearer token"
        );

        let entry = bedrock
            .entry("arn:aws:bedrock:us-west-2:1:application-inference-profile/abc")
            .expect("the model the block named");
        assert_eq!(entry.tier, None, "a block names a model, not a tier");
        assert_eq!(entry.display_name(), "GPT-5.6 Sol (Bedrock)");
        assert_eq!(entry.window(), 1_050_000);
        assert_eq!(entry.output(), 128_000);
    }

    /// BACKEND-76: `modelID` and `id` do not replace the model id an AWS entry is reached by. The
    /// friendly name stays on the Bedrock entry, which is where a picker reads it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_aws_model_id_stays_the_key_when_the_entry_sets_model_id_or_id() {
        let arn = "arn:aws:bedrock:us-west-2:1:application-inference-profile/abc";
        let provider = one(&format!(
            r#"{{"provider": {{"amazon-bedrock": {{
                "options": {{"region": "us-west-2"}},
                "models": {{
                    "{arn}": {{"modelID": "other", "id": "also", "name": "Friendly"}}
                }}
            }}}}}}"#
        ));
        let model = provider.model(arn).expect("one model");
        assert_eq!(model.key, arn);
        assert_eq!(model.id, arn);
        let entry = provider
            .bedrock
            .as_ref()
            .expect("an AWS account")
            .entry(arn)
            .expect("the model");
        assert_eq!(entry.id, arn);
        assert_eq!(entry.display_name(), "Friendly");
    }

    /// BACKEND-80: a model id an AWS entry refuses is still named. The block loads, so the gateway
    /// report is the only place that fault is printed. The account does not offer the braces.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_aws_block_names_a_refused_model() {
        let provider = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2"},
                "models": {"{env:MODEL}": {}}
            }}}"#);
        assert!(provider.models.is_empty());
        let bedrock = provider.bedrock.as_ref().expect("an AWS account");
        assert!(bedrock.models().is_empty());
        assert!(!bedrock.offers("{env:MODEL}"));
        assert!(
            provider
                .value_faults
                .contains(&(ValueField::Model, ValueFault::Whole))
        );
        let settings = crate::Settings::parse(
            r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2"},
                "models": {"{env:MODEL}": {}}
            }}}"#,
        );
        assert_eq!(settings.providers().len(), 1);
        assert!(settings.unloaded_value_faults().is_empty());
        assert!(
            settings.providers()[0]
                .value_faults
                .contains(&(ValueField::Model, ValueFault::Whole))
        );
    }

    /// An ARN is not a name anybody reads, so a block that named nothing friendlier leaves the id
    /// standing rather than inventing a word for it.
    #[test]
    fn an_aws_model_the_block_did_not_name_is_shown_by_its_id() {
        let provider = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2"},
                "models": {"openai.gpt-5.6-sol": {}}
            }}}"#);
        let bedrock = provider.bedrock.as_ref().expect("an AWS account");
        assert_eq!(bedrock.profile, None);
        let entry = bedrock.entry("openai.gpt-5.6-sol").expect("the model");
        assert_eq!(entry.display_name(), "openai.gpt-5.6-sol");
        assert_eq!(
            entry.window(),
            super::CONTEXT_WINDOW,
            "a window nobody stated was guessed at"
        );
        assert_eq!(
            entry.output(),
            crate::bedrock::OUTPUT_LIMIT,
            "a ceiling nobody stated was guessed at"
        );
    }

    /// The figure the block already carries and this used to throw away. A ceiling is a property
    /// of the model, and one compiled-in number for every model Bedrock fronts cuts a reply off
    /// far below what most of them allow.
    #[test]
    fn a_stated_reply_ceiling_is_read_per_model() {
        let provider = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2"},
                "models": {
                    "anthropic.claude-sonnet-4-5": {"limit": {"context": 200000, "output": 64000}},
                    "anthropic.claude-opus-4-1": {"limit": {"context": 200000, "output": 32000}},
                    "openai.gpt-5.6-sol": {}
                }
            }}}"#);
        let bedrock = provider.bedrock.as_ref().expect("an AWS account");
        // Two stated figures rather than one, and neither equal to the other or to the assumed
        // value: a reading that took any single number for every model passes with one.
        assert_eq!(bedrock.output_limit("anthropic.claude-sonnet-4-5"), 64_000);
        assert_eq!(bedrock.output_limit("anthropic.claude-opus-4-1"), 32_000);
        assert_eq!(
            bedrock.output_limit("openai.gpt-5.6-sol"),
            crate::bedrock::OUTPUT_LIMIT,
            "a model that stated no ceiling took another model's"
        );
    }

    /// The region is the host and what a signature is bound to, so an entry without one names no
    /// service. Guessing a region produces requests that fail somewhere far from the mistake, which
    /// is the same reason the tier variables refuse a block that omits it.
    #[test]
    fn an_aws_block_without_a_region_configures_nothing() {
        let root: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{"provider": {"amazon-bedrock": {"models": {"openai.gpt-5.6-sol": {}}}}}"#,
        )
        .expect("parses");
        assert!(Provider::all(&root).is_empty());
    }

    /// The block's region is written into the host the entry is reached at, so one that would move
    /// the request names no service, and the entry is dropped with it rather than reached
    /// somewhere else.
    #[test]
    fn an_aws_block_whose_region_would_move_the_request_configures_nothing() {
        for &region in crate::testutil::REGIONS_THAT_WOULD_MOVE_THE_REQUEST {
            let root = serde_json::json!({"provider": {"amazon-bedrock": {
                "options": {"region": region},
                "models": {"openai.gpt-5.6-sol": {}}
            }}});
            let serde_json::Value::Object(root) = root else {
                unreachable!("a json object literal")
            };
            assert!(
                Provider::all(&root).is_empty(),
                "region {region:?} was accepted"
            );
        }
    }

    /// The account an `amazon-bedrock` entry with these `options` configures, if it configures one.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "each caller builds the options in the call and has no use for them after"
    )]
    fn aws_with(options: serde_json::Value) -> Option<crate::bedrock::Bedrock> {
        let root = serde_json::json!({"provider": {"amazon-bedrock": {
            "options": options,
            "models": {"openai.gpt-5.6-sol": {}}
        }}});
        let serde_json::Value::Object(root) = root else {
            unreachable!("a json object literal")
        };
        Provider::all(&root)
            .into_iter()
            .next()
            .and_then(|provider| provider.bedrock)
    }

    /// BACKEND-78: `endpoint` is the host requests go to, `baseURL` is read where there is no
    /// `endpoint`, `endpoint` wins where both are written, and the region is kept beside it.
    /// The regressions rejected: `endpoint` not read, `baseURL` not read, `baseURL` winning, and
    /// the region dropped with the endpoint.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn an_aws_block_states_its_host_by_endpoint_before_base_url() {
        let region = serde_json::json!("us-west-2");
        let by_endpoint = aws_with(serde_json::json!({
            "region": region, "endpoint": "https://vpce.example.com"
        }))
        .expect("configures an account");
        assert_eq!(by_endpoint.host(), "vpce.example.com");
        assert_eq!(by_endpoint.region, "us-west-2");

        let by_base_url = aws_with(serde_json::json!({
            "region": region, "baseURL": "https://Proxy.Example.com:8443/"
        }))
        .expect("configures an account");
        assert_eq!(by_base_url.host(), "proxy.example.com:8443");

        let both = aws_with(serde_json::json!({
            "region": region,
            "endpoint": "https://from-endpoint.example.com",
            "baseURL": "https://from-base-url.example.com"
        }))
        .expect("configures an account");
        assert_eq!(both.host(), "from-endpoint.example.com");

        let blank = aws_with(serde_json::json!({
            "region": region, "endpoint": "  ", "baseURL": "https://from-base-url.example.com"
        }))
        .expect("configures an account");
        assert_eq!(blank.host(), "from-base-url.example.com");

        let none = aws_with(serde_json::json!({"region": region})).expect("an account");
        assert_eq!(none.host(), "bedrock-runtime.us-west-2.amazonaws.com");
        assert_eq!(none.endpoint(), None);

        let default_port = aws_with(serde_json::json!({
            "region": region, "endpoint": "https://vpce.example.com:443"
        }))
        .expect("configures an account");
        assert_eq!(default_port.host(), "vpce.example.com");
    }

    /// BACKEND-78: a stated value that is not an `https` host with an optional port configures
    /// nothing, and a region is still required beside one. The regressions rejected: an `http` URL,
    /// userinfo, a path, a query, a fragment, an unreadable port and an empty or odd host each
    /// accepted, and the entry falling back to the regional host.
    #[test]
    fn an_aws_block_whose_endpoint_cannot_be_used_configures_nothing() {
        for endpoint in [
            "http://vpce.example.com",
            "vpce.example.com",
            "ftp://vpce.example.com",
            "https://user:token@vpce.example.com",
            "https://user@vpce.example.com",
            "https://vpce.example.com/bedrock",
            "https://vpce.example.com?x=1",
            "https://vpce.example.com#frag",
            "https://vpce.example.com:",
            "https://vpce.example.com:99999",
            "https://vpce.example.com:80a",
            "https://",
            "https://:443",
            "https://exa mple.com",
            "https://-example.com",
        ] {
            for key in ["endpoint", "baseURL"] {
                let options = serde_json::json!({"region": "us-west-2", key: endpoint});
                assert!(
                    aws_with(options).is_none(),
                    "{key} {endpoint:?} configured an account"
                );
            }
        }
        let no_region = aws_with(serde_json::json!({"endpoint": "https://vpce.example.com"}));
        assert!(no_region.is_none(), "an endpoint stood in for the region");
    }

    /// BACKEND-78: a stated `endpoint` that cannot be used does not hand the entry to `baseURL`.
    /// The regression rejected: the first key that reads as a URL winning.
    #[test]
    fn an_aws_block_whose_endpoint_is_refused_does_not_fall_back_to_base_url() {
        let options = serde_json::json!({
            "region": "us-west-2",
            "endpoint": "http://not-https.example.com",
            "baseURL": "https://fine.example.com"
        });
        assert!(aws_with(options).is_none());
    }

    /// COMPAT-001: an `amazon-bedrock` entry written before BACKEND-78 that states an `endpoint`
    /// or `baseURL` that cannot be used, beside a region it can use, is not held after load, as an
    /// entry with an unusable region is not. The same entry with a usable `https` endpoint is held
    /// and reached at that endpoint's authority.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn an_old_bedrock_entry_with_an_unusable_endpoint_is_not_held_after_load() {
        let load = |entry: &str| {
            let text = format!(r#"{{"provider": {{"amazon-bedrock": {entry}}}}}"#);
            Provider::all(
                serde_json::from_str::<serde_json::Value>(&text)
                    .expect("parses")
                    .as_object()
                    .expect("an object"),
            )
        };
        for endpoint in ["http://example.com", "https://example.com/bedrock"] {
            for key in ["endpoint", "baseURL"] {
                let entry = format!(
                    r#"{{"options": {{"region": "us-west-2", "{key}": "{endpoint}"}}, "models": {{"openai.gpt-5.6-sol": {{}}}}}}"#
                );
                assert!(load(&entry).is_empty(), "{key} {endpoint:?} was held");
            }
        }
        let unusable_region =
            load(r#"{"options": {"region": "us-west-2/x"}, "models": {"openai.gpt-5.6-sol": {}}}"#);
        assert!(unusable_region.is_empty(), "an unusable region was held");

        for key in ["endpoint", "baseURL"] {
            let entry = format!(
                r#"{{"options": {{"region": "us-west-2", "{key}": "https://vpce.example.com"}}, "models": {{"openai.gpt-5.6-sol": {{}}}}}}"#
            );
            let held = load(&entry);
            assert_eq!(held.len(), 1, "{key} with a usable endpoint was not held");
            let bedrock = held[0].bedrock.as_ref().expect("an AWS account");
            assert_eq!(bedrock.host(), "vpce.example.com", "{key}");
            assert_eq!(bedrock.region, "us-west-2", "{key}");
            assert_eq!(held[0].base_url, "https://vpce.example.com", "{key}");
        }
    }

    /// opencode requires nothing of a model entry, so neither may this. An empty entry is a legal
    /// opencode model and has to stay a legal one here, or a copied block stops working.
    #[test]
    fn a_model_entry_may_be_empty() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"some/model": {}}
            }}}"#);
        let model = provider.model("some/model").expect("offered");
        assert_eq!(model.context_window, None);
        assert_eq!(model.options, None);
    }

    /// An empty `options` object adds nothing to the request body, so it is read as no options
    /// and not as an empty set that would be merged over the provider's.
    #[test]
    fn a_model_with_empty_options_has_none() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"m": {"options": {}}}
            }}}"#);
        assert_eq!(provider.model("m").expect("offered").options, None);
    }

    /// A window nobody stated is the conservative default rather than a refusal. Requiring the
    /// number asks for one the person does not have, and a guess typed to satisfy a requirement
    /// looks authoritative where a default does not.
    #[test]
    fn a_model_without_a_stated_window_gets_the_assumed_one() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"some/model": {}}
            }}}"#);
        assert_eq!(
            provider.window_of(provider.model("some/model").expect("offered")),
            CONTEXT_WINDOW
        );
    }

    /// IMPORT-5: a window the block states for the provider is every model's, where the model
    /// states none, and a model's own `limit` outranks it. The regressions rejected are ignoring
    /// the provider figure, and letting it override a model that pinned its own.
    #[test]
    fn a_provider_window_is_the_default_for_models_that_state_none() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1", "contextWindow": 4096},
                "models": {"plain": {}, "pinned": {"limit": {"context": 8192, "output": 1024}}}
            }}}"#);
        assert_eq!(provider.context_window, Some(4096));
        assert_eq!(
            provider.window_of(provider.model("plain").expect("offered")),
            4096
        );
        assert_eq!(
            provider.window_of(provider.model("pinned").expect("offered")),
            8192
        );
    }

    /// A block states how often a request may be sent, on the entry and on one model, and a model's
    /// own figure is the one that applies to it (BACKEND-55).
    #[test]
    fn a_block_states_how_often_a_request_may_be_sent() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1", "requestsPerMinute": 200},
                "models": {"plain": {}, "pinned": {"options": {"requestsPerMinute": 20}}}
            }}}"#);
        assert_eq!(
            provider.requests_per_minute_for(provider.model("plain").unwrap()),
            Some(200)
        );
        assert_eq!(
            provider.requests_per_minute_for(provider.model("pinned").unwrap()),
            Some(20),
            "a model's own figure is not the one that applied to it"
        );
    }

    /// A model that states zero is not held to its entry's figure, and the entry's figure stays in
    /// force for its other models.
    #[test]
    fn a_model_stating_zero_is_not_held_to_its_entrys_figure() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1", "requestsPerMinute": 200},
                "models": {"free": {"options": {"requestsPerMinute": 0}}, "held": {}}
            }}}"#);
        assert_eq!(
            provider.requests_per_minute_for(provider.model("free").unwrap()),
            None
        );
        assert_eq!(
            provider.requests_per_minute_for(provider.model("held").unwrap()),
            Some(200),
            "cancelling the figure for one model left no other model held to it"
        );
    }

    /// Nothing stated holds no request back, on a gateway and on a model, which is how a block
    /// written before this figure existed is read.
    #[test]
    fn a_gateway_stating_no_figure_holds_no_request_back() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"m": {}}
            }}}"#);
        assert_eq!(provider.requests_per_minute, None);
        assert_eq!(
            provider.requests_per_minute_for(provider.model("m").unwrap()),
            None
        );
    }

    /// A value that is not a whole number states nothing, on the footing `contextWindow` is read:
    /// a mistyped figure costs the setting and leaves the entry reachable.
    #[test]
    fn a_figure_for_a_request_rate_that_is_not_a_whole_number_states_nothing() {
        for spelling in [r#""200""#, "-1", "1.5", "true", "null", "[]", r#"{"n": 2}"#] {
            let text = r#"{"provider": {"gw": {"options": {
                "baseURL": "https://example.invalid/v1", "requestsPerMinute": 200},
                "models": {"m": {"options": {"requestsPerMinute": SPELLING}}}}}}"#;
            let provider = one(&text.replace("SPELLING", spelling));
            assert_eq!(
                provider.requests_per_minute_for(provider.model("m").unwrap()),
                Some(200),
                "{spelling} was read as a statement"
            );
        }
    }

    /// The figure is this program's own, so neither model options nor the chosen variant may
    /// supply it in a request. Other options are still carried (BACKEND-15).
    #[test]
    fn the_request_body_carries_no_figure_for_how_often_a_request_may_be_sent() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1", "requestsPerMinute": 200},
                "models": {"m": {
                    "options": {"temperature": 0.2, "requestsPerMinute": 20},
                    "variants": {"cold": {"temperature": 0.1, "requestsPerMinute": 1}}
                }}
            }}}"#);
        let model = provider.model("m").unwrap();
        for (variant, temperature) in [(None, 0.2), (Some("cold"), 0.1)] {
            let options = model.request_options(variant).unwrap();
            assert_eq!(
                options,
                serde_json::Map::from_iter([(
                    "temperature".to_string(),
                    serde_json::json!(temperature)
                ),])
            );
            assert_eq!(provider.requests_per_minute_for(model), Some(20));
        }
    }

    /// BACKEND-55: an AWS entry states the same figure a gateway's block states, once for the
    /// account and once for a model of it, and the two resolve the way they do for a gateway. A
    /// model's own figure is the one that applies to it, and a model that stated zero is not held to
    /// the account's. The regression rejected is the block carrying a figure no client reaching the
    /// account can read, which leaves every request to it pacing on whatever a client assumed.
    #[test]
    fn an_aws_block_states_how_often_a_request_to_it_may_be_sent() {
        let account = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2", "requestsPerMinute": 60},
                "models": {
                    "pinned-arn": {"options": {"requestsPerMinute": 5}},
                    "free-arn": {"options": {"requestsPerMinute": 0}},
                    "plain-arn": {}
                }
            }}}"#)
        .bedrock
        .unwrap();
        assert_eq!(account.requests_per_minute_for("pinned-arn"), Some(5));
        assert_eq!(
            account.requests_per_minute_for("plain-arn"),
            Some(60),
            "a model stating none was not held to the account's figure"
        );
        assert_eq!(account.requests_per_minute_for("free-arn"), None);
        assert_eq!(
            account.requests_per_minute_for("an-arn-the-block-never-listed"),
            Some(60),
            "a name the account does not offer lost the account's figure"
        );

        let silent = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2"},
                "models": {"plain-arn": {}}
            }}}"#)
        .bedrock
        .unwrap();
        assert_eq!(silent.requests_per_minute_for("plain-arn"), None);
    }

    /// A value that is not a whole number states nothing on an AWS model's own `options` too, so a
    /// mistyped figure costs the setting and leaves the account's figure in force, as it does for a
    /// gateway's model.
    #[test]
    fn an_aws_model_stating_a_figure_that_is_not_a_whole_number_is_held_to_the_accounts() {
        for spelling in [r#""200""#, "-1", "1.5", "true", "null", "[]", r#"{"n": 2}"#] {
            let text = r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2", "requestsPerMinute": 60},
                "models": {"an-arn": {"options": {"requestsPerMinute": SPELLING}}}}}}"#;
            let account = one(&text.replace("SPELLING", spelling)).bedrock.unwrap();
            assert_eq!(
                account.requests_per_minute_for("an-arn"),
                Some(60),
                "{spelling} was read as a statement"
            );
        }
    }

    /// A provider window that is not a whole number above zero says nothing, as an unusable model
    /// `limit` does.
    #[test]
    fn an_unusable_provider_window_is_not_read() {
        for stated in ["0", "-5", "\"4096\"", "40.5", "null"] {
            let provider = one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://e.invalid/v1", "contextWindow": {stated}}}}}}}}}"#
            ));
            assert_eq!(provider.context_window, None, "{stated}");
        }
    }

    /// The case `limit` exists for: an upstream pinned to a smaller window than the model's own.
    /// A default above the real window would not delay compaction, it would remove it.
    #[test]
    fn a_stated_window_is_read() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"anthropic/claude-sonnet-4.5": {"limit": {"context": 200000, "output": 64000}}}
            }}}"#);
        let model = provider
            .model("anthropic/claude-sonnet-4.5")
            .expect("offered");
        assert_eq!(model.context_window, Some(200_000));
        assert_eq!(provider.window_of(model), 200_000);
    }

    /// opencode requires `context` and `output` together once `limit` is present. A block naming
    /// only one of them is one opencode rejects, so reading its figure here would honour a shape
    /// the block is supposed to share.
    #[test]
    fn a_limit_missing_either_half_states_no_window() {
        for text in [
            r#"{"provider": {"gw": {"options": {"baseURL": "https://e.invalid/v1"},
                "models": {"m": {"limit": {"context": 200000}}}}}}"#,
            r#"{"provider": {"gw": {"options": {"baseURL": "https://e.invalid/v1"},
                "models": {"m": {"limit": {"output": 64000}}}}}}"#,
            r#"{"provider": {"gw": {"options": {"baseURL": "https://e.invalid/v1"},
                "models": {"m": {"limit": {"context": 0, "output": 64000}}}}}}"#,
            r#"{"provider": {"gw": {"options": {"baseURL": "https://e.invalid/v1"},
                "models": {"m": {"limit": "wide"}}}}}"#,
        ] {
            let provider = one(text);
            assert_eq!(
                provider.model("m").expect("offered").context_window,
                None,
                "{text:?} stated a window"
            );
        }
        // The ceiling comes out of the same block under the same rule, so a half-typed `limit`
        // states neither figure. A zero is absence for the same reason it is for the window: it
        // is not a ceiling a reply could be written under.
        for text in [
            r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-west-2"},
                "models": {"m": {"limit": {"context": 200000}}}}}}"#,
            r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-west-2"},
                "models": {"m": {"limit": {"output": 64000}}}}}}"#,
            r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-west-2"},
                "models": {"m": {"limit": {"context": 200000, "output": 0}}}}}}"#,
            r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-west-2"},
                "models": {"m": {"limit": "wide"}}}}}"#,
        ] {
            let bedrock = one(text).bedrock.expect("an AWS account");
            assert_eq!(
                bedrock.entry("m").expect("offered").output_limit,
                None,
                "{text:?} stated a ceiling"
            );
        }
    }

    /// Reading past a field is what makes a copied block work. opencode's own fields mean nothing
    /// here, and refusing them would defeat the reason the shape was borrowed.
    #[test]
    fn fields_this_crate_does_not_know_are_read_past() {
        let provider = one(r#"{"provider": {"gw": {
                "npm": "@ai-sdk/openai-compatible",
                "api": "https://example.invalid",
                "options": {"baseURL": "https://example.invalid/v1", "timeout": 30000},
                "models": {"some/model": {
                    "name": "Some Model",
                    "family": "glm",
                    "release_date": "2026-01-01",
                    "cost": {"input": 0.1, "output": 0.2},
                    "modalities": {"input": ["text"], "output": ["text"]},
                    "limit": {"context": 131072, "output": 8192}
                }}
            }}}"#);
        let model = provider.model("some/model").expect("offered");
        assert_eq!(model.context_window, Some(131_072));
    }

    /// The two figures a person states are what the clients read, and nothing stated reads as the
    /// figures they have always used, which is how a block written before they existed is read.
    #[test]
    fn a_block_states_how_often_a_request_is_sent_again_and_how_long_a_quiet_reply_is_waited_on() {
        let stated = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1",
                            "maxRetries": 5, "idleTimeoutMs": 300000}
            }}}"#);
        assert_eq!(stated.patience.max_retries, Some(5));
        assert_eq!(
            stated.patience.idle_timeout,
            Some(Duration::from_millis(300_000))
        );
        assert_eq!(stated.patience.attempts(3), 6);

        let silent =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "https://example.invalid/v1"}}}}"#);
        assert_eq!(silent.patience, Patience::default());
        assert_eq!(
            silent.patience.attempts(3),
            3,
            "nothing stated took a figure"
        );
    }

    /// Zero retries sends each request once. Reading it as "nothing stated" would hand a person who
    /// asked for no repeats the default two, and they would find out from a bill.
    #[test]
    fn zero_retries_is_a_statement_and_zero_milliseconds_is_not() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1",
                            "maxRetries": 0, "idleTimeoutMs": 0}
            }}}"#);
        assert_eq!(provider.patience.max_retries, Some(0));
        assert_eq!(provider.patience.attempts(3), 1);
        assert_eq!(
            provider.patience.idle_timeout, None,
            "a gap of nothing would end every reply the moment it began"
        );
    }

    /// BACKEND-33, BACKEND-55: the two tier variables are held to what a block's `maxRetries` and
    /// `idleTimeoutMs` are, since both go through the same bounds. Every figure is read both ways
    /// and has to come out the same, so a bound changed in one place and not the other fails here.
    ///
    /// The faults this rejects: a second copy of the bounds that disagrees with the block's, and a
    /// window stated by a variable that has none.
    #[test]
    fn the_tier_variables_state_the_count_and_the_gap_as_an_entry_does() {
        for (retries, gap) in [
            ("0", "1"),
            ("2", "240000"),
            ("7", "600000"),
            ("8", "600001"),
            ("100", "86400000"),
        ] {
            let block = one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1",
                    "maxRetries": {retries}, "idleTimeoutMs": {gap}}}}}}}}}"#
            ))
            .patience;
            let variables = Patience::from_variables(Some(retries), Some(gap));
            assert_eq!(variables.max_retries, block.max_retries, "{retries}");
            assert_eq!(variables.idle_timeout, block.idle_timeout, "{gap}");
            assert_eq!(variables.retry_window, None);
        }
        assert_eq!(Patience::from_variables(None, None), Patience::default());
        assert_eq!(
            Patience::from_variables(Some(" 3 "), Some("0")),
            Patience {
                max_retries: Some(3),
                ..Patience::default()
            },
            "a gap of zero states nothing and the count is trimmed"
        );
        for text in ["", "-1", "1.5", "two", "1e3"] {
            assert_eq!(
                Patience::from_variables(Some(text), Some(text)),
                Patience::default(),
                "{text:?} states nothing"
            );
        }
    }

    /// A figure above the cap is the cap, as Codex reads its own. Left as written, seven doublings
    /// of a one second pause is the most that stays inside the two minutes a service's own request
    /// to wait is held to, and a hundred is a turn that sits unattended for longer than a person
    /// would wait.
    #[test]
    fn a_figure_above_the_cap_is_the_cap() {
        let provider = one(
            r#"{"provider": {"gw": {"options": {"baseURL": "https://example.invalid/v1",
                "maxRetries": 100, "idleTimeoutMs": 86400000}}}}"#,
        );
        assert_eq!(provider.patience.max_retries, Some(MAX_RETRIES));
        assert_eq!(
            provider.patience.idle_timeout,
            Some(Duration::from_millis(MAX_IDLE_TIMEOUT_MS))
        );

        let at_the_cap = one(&format!(
            r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1",
                "maxRetries": {MAX_RETRIES}, "idleTimeoutMs": {MAX_IDLE_TIMEOUT_MS}}}}}}}}}"#
        ));
        assert_eq!(at_the_cap.patience, provider.patience);

        let below = one(&format!(
            r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1",
                "maxRetries": {}, "idleTimeoutMs": {}}}}}}}}}"#,
            MAX_RETRIES - 1,
            MAX_IDLE_TIMEOUT_MS - 1
        ));
        assert_eq!(below.patience.max_retries, Some(MAX_RETRIES - 1));
        assert_eq!(
            below.patience.idle_timeout,
            Some(Duration::from_millis(MAX_IDLE_TIMEOUT_MS - 1))
        );
    }

    /// A value that is not a whole number states nothing, on the footing `contextWindow` is read:
    /// a mistyped figure costs the setting and leaves the entry reachable.
    #[test]
    fn a_figure_that_is_not_a_whole_number_states_nothing() {
        for spelling in [r#""3""#, "-1", "1.5", "true", "null", "[]", r#"{"n": 2}"#] {
            let provider = one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1",
                    "maxRetries": {spelling}, "idleTimeoutMs": {spelling}}}}}}}}}"#
            ));
            assert_eq!(
                provider.patience,
                Patience::default(),
                "{spelling} stated something"
            );
            assert_eq!(provider.base_url, "https://example.invalid/v1");
        }
    }

    /// BACKEND-55: `retryWindowMs` is how long a failed connection is retried, capped at an hour. A
    /// window of zero and one that is not a whole number state nothing, so a mistyped figure costs
    /// the setting and not the entry. Rejects a read that lets a day-long figure through, which
    /// would keep a turn waiting on a network down since the morning.
    #[test]
    fn a_block_states_how_long_a_failed_connection_is_retried_and_an_hour_is_the_most() {
        let at = |figure: &str| {
            one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1",
                    "retryWindowMs": {figure}}}}}}}}}"#
            ))
            .patience
        };

        assert_eq!(
            at("600000").retry_window,
            Some(Duration::from_millis(600_000))
        );
        assert_eq!(
            at("86400000").retry_window,
            Some(Duration::from_millis(MAX_RETRY_WINDOW_MS))
        );
        assert_eq!(
            at(&MAX_RETRY_WINDOW_MS.to_string()).retry_window,
            Some(Duration::from_secs(60 * 60))
        );
        for stated_nothing in ["0", r#""600000""#, "-1", "1.5", "true", "null", "[]"] {
            assert_eq!(
                at(stated_nothing).retry_window,
                None,
                "{stated_nothing} stated a window"
            );
        }
    }

    /// BACKEND-55: where a block states neither a window nor a count a failed connection is retried
    /// for the default window, a stated count is the person's choice of how often and is not
    /// overridden by a window they did not state, and a stated window replaces the count for a
    /// failed connection. Zero retries sending each request once is the case a default window would
    /// break first.
    #[test]
    fn a_window_replaces_the_count_only_where_nothing_or_a_window_was_stated() {
        let patience = |max_retries, retry_window| Patience {
            max_retries,
            retry_window,
            ..Patience::default()
        };
        let ten_minutes = Duration::from_secs(600);

        assert_eq!(
            Patience::default().retry_window(),
            Some(DEFAULT_RETRY_WINDOW)
        );
        assert_eq!(patience(Some(3), None).retry_window(), None);
        assert_eq!(
            patience(Some(0), None).retry_window(),
            None,
            "zero retries took a window"
        );
        assert_eq!(
            patience(None, Some(ten_minutes)).retry_window(),
            Some(ten_minutes)
        );
        assert_eq!(
            patience(Some(0), Some(ten_minutes)).retry_window(),
            Some(ten_minutes),
            "a stated window did not replace the count"
        );
        assert_eq!(patience(Some(3), None).attempts(3), 4, "the count moved");
    }

    /// An AWS account is stated the same keys, read from the block's `options` beside the region,
    /// and the entry keeps them where a client reaching the account can read them.
    #[test]
    fn an_aws_entry_states_the_same_three_figures() {
        let provider = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2", "maxRetries": 4, "idleTimeoutMs": 240000,
                            "retryWindowMs": 900000},
                "models": {"arn:aws:bedrock:us-west-2:111122223333:inference-profile/x": {}}
            }}}"#);
        let account = provider.bedrock.expect("an account");
        assert_eq!(account.patience().max_retries, Some(4));
        assert_eq!(
            account.patience().idle_timeout,
            Some(Duration::from_millis(240_000))
        );
        assert_eq!(
            account.patience().retry_window,
            Some(Duration::from_millis(900_000))
        );

        let silent =
            one(r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-west-2"}}}}"#);
        assert_eq!(
            silent.bedrock.expect("an account").patience(),
            Patience::default()
        );
    }

    /// `options` reaches the request body whole and is never parsed. A gateway's routing controls
    /// are its own invention, so a schema enumerating them is one that changes when it adds a field.
    #[test]
    fn model_options_are_carried_without_being_interpreted() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"m": {"options": {"provider": {"order": ["amazon-bedrock"], "allow_fallbacks": false}}}}
            }}}"#);
        let options = provider
            .model("m")
            .expect("offered")
            .options
            .clone()
            .expect("options");
        assert_eq!(
            options.get("provider").and_then(|it| it.get("order")),
            Some(&serde_json::json!(["amazon-bedrock"]))
        );
    }

    /// BACKEND-66: a model's variants are listed in the file's order, one marked disabled is not
    /// listed, and a body that is not an object is not a variant.
    #[test]
    fn a_disabled_variant_is_not_listed() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"m": {"variants": {
                    "high": {"reasoningEffort": "high"},
                    "off": {"disabled": true, "reasoningEffort": "none"},
                    "terse": {"textVerbosity": "low"},
                    "broken": "not an object"
                }}}
            }}}"#);

        let model = provider.model("m").expect("offered");

        assert_eq!(model.variant_names(), ["high", "terse"]);
        assert!(
            model.variants[0].options.get("disabled").is_none(),
            "the marker was carried into the request options"
        );
    }

    /// BACKEND-66: the variant chosen wins over the model's own `options` where both set a field, a
    /// name the model lacks adds nothing, and with none chosen the options are what they were.
    #[test]
    fn a_variant_is_merged_over_the_models_options() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1"},
                "models": {"m": {
                    "options": {"textVerbosity": "medium", "route": "a"},
                    "variants": {"terse": {"textVerbosity": "low"}}
                }}
            }}}"#);
        let model = provider.model("m").expect("offered");

        let chosen = model.request_options(Some("terse")).expect("options");
        assert_eq!(chosen.get("textVerbosity"), Some(&serde_json::json!("low")));
        assert_eq!(chosen.get("route"), Some(&serde_json::json!("a")));

        let unchosen = model.request_options(None).expect("options");
        assert_eq!(
            unchosen.get("textVerbosity"),
            Some(&serde_json::json!("medium"))
        );

        let elsewhere = model.request_options(Some("high")).expect("options");
        assert_eq!(
            elsewhere, unchosen,
            "a name the model lacks changed the request"
        );
    }

    /// With no host there is no request to build, and inventing one produces a failure far from the
    /// mistake. Unlike a window, there is nothing conservative to assume.
    #[test]
    fn a_provider_without_a_base_url_is_not_offered() {
        for text in [
            r#"{"provider": {"gw": {"models": {"m": {}}}}}"#,
            r#"{"provider": {"gw": {"options": {}}}}"#,
            r#"{"provider": {"gw": {"options": {"baseURL": ""}}}}"#,
            r#"{"provider": {"gw": {"options": {"baseURL": "   "}}}}"#,
            r#"{"provider": {"gw": {"options": {"baseURL": 1}}}}"#,
            r#"{"provider": {"gw": {"options": "not a block"}}}"#,
        ] {
            assert!(parsed(text).is_empty(), "{text:?} was offered");
        }
    }

    /// The models of the entry a `chatgpt` block names, whatever else it says.
    fn account_models_of(text: &str) -> Vec<AccountModel> {
        let serde_json::Value::Object(root) = serde_json::from_str(text).expect("json") else {
            panic!("not an object");
        };
        account_models(&root)
    }

    fn named(id: &str, context_window: Option<u64>) -> AccountModel {
        AccountModel {
            id: id.to_string(),
            context_window,
        }
    }

    /// CHATGPT-9: an entry with the account's id that states no endpoint is the account's list of
    /// models and is not a gateway, so a person can pin a short list out of an account that lists
    /// many and the account stays reachable. A window is read by the rule a gateway's model follows,
    /// and nothing else in the entry is: not the entry's own `options`, and not a model's `options`,
    /// which no request to the account carries (CHATGPT-10). A window is the model's own `limit`,
    /// so the entry's `contextWindow` is not one. A name is trimmed so that a stray space does not
    /// make a row the service would refuse, a name with nothing left is dropped, and two names that
    /// trim to the same text are one row, since a row is chosen by its key.
    #[test]
    fn a_chatgpt_entry_without_an_endpoint_names_the_accounts_models_and_is_not_a_gateway() {
        let text = r#"{"provider": {"chatgpt": {
            "npm": "@ai-sdk/openai",
            "options": {"contextWindow": 999, "headers": {"x-extra": "1"}},
            "models": {
                "gpt-z": {"limit": {"context": 400000, "output": 128000}, "options": {"store": true}},
                "gpt-a": {},
                "gpt-half": {"limit": {"context": 200000}},
                "": {},
                "  ": {},
                " gpt-edge ": {"limit": {"context": 300000, "output": 64000}},
                "gpt-a ": {}
            }}}}"#;
        assert!(parsed(text).is_empty(), "the entry was read as a gateway");
        let mut offered = account_models_of(text);
        offered.sort_by(|left, right| left.id.cmp(&right.id));
        assert_eq!(
            offered,
            [
                named("gpt-a", None),
                named("gpt-edge", Some(300_000)),
                named("gpt-half", None),
                named("gpt-z", Some(400_000)),
            ]
        );
    }

    /// CHATGPT-9: an endpoint that is blank states none, as it does for any entry, so the entry is
    /// still the account's list.
    #[test]
    fn a_chatgpt_entry_with_a_blank_endpoint_still_names_the_accounts_models() {
        let text = r#"{"provider": {"chatgpt": {
            "options": {"baseURL": "   "}, "models": {"gpt-a": {}}}}}"#;
        assert!(parsed(text).is_empty());
        assert_eq!(account_models_of(text), [named("gpt-a", None)]);
    }

    /// CHATGPT-9: an entry that states an endpoint is a gateway and keeps the id, so none of its
    /// models is the account's, and an entry with any other id is read for the account never.
    #[test]
    fn only_a_chatgpt_entry_that_states_no_endpoint_names_the_accounts_models() {
        let gateway = r#"{"provider": {"chatgpt": {
            "options": {"baseURL": "https://gateway.example.invalid/v1"},
            "models": {"gpt-a": {}}}}}"#;
        assert_eq!(parsed(gateway).len(), 1, "a gateway keeps its id");
        assert!(account_models_of(gateway).is_empty());

        for text in [
            r#"{"provider": {"openai": {"models": {"gpt-a": {}}}}}"#,
            r#"{"provider": {"chatgpt-mirror": {"models": {"gpt-a": {}}}}}"#,
            r#"{"provider": {"chatgpt": {"models": ["gpt-a"]}}}"#,
            r#"{"provider": {"chatgpt": "gpt-a"}}"#,
            r#"{"provider": {"chatgpt": {}}}"#,
            r#"{"models": {"gpt-a": {}}}"#,
            r#"{}"#,
        ] {
            assert!(account_models_of(text).is_empty(), "{text}");
        }
    }

    /// The case the block is copied for. The other tool resolves an endpoint for a name it knows, so
    /// a block that names one and nothing else is complete there and has to be complete here.
    #[test]
    fn a_known_provider_name_supplies_its_own_endpoint() {
        let provider = one(r#"{"provider": {"openrouter": {
                "options": {"apiKey": "a-token"}
            }}}"#);
        assert_eq!(provider.base_url, "https://openrouter.ai/api/v1");
        assert_eq!(token(&provider.credential(|_| None)), Some("a-token"));
    }

    /// What a caller offers by name has to be what a session reaches by that name, so an id is known
    /// exactly where an endpoint is compiled in for it. The ids that have a reading of their own and
    /// no endpoint are the ones a list built from another table, such as the variables, would add:
    /// Vertex AI builds its endpoint from a project, and neither Bedrock nor the ChatGPT account is a
    /// gateway reached by a name alone.
    #[test]
    fn the_known_ids_are_the_ids_an_endpoint_is_compiled_in_for_and_no_other() {
        let ids: Vec<&str> = known_ids().collect();
        let candidates = [
            "openrouter",
            "openai",
            "anthropic",
            GOOGLE_VERTEX_ID,
            AWS_PROVIDER_ID,
            AZURE_ID,
            CHATGPT_ID,
            "work",
            "",
        ];
        let with_an_endpoint: Vec<&str> = candidates
            .into_iter()
            .filter(|id| known_endpoint(id).is_some())
            .collect();
        let listed: Vec<&str> = candidates
            .into_iter()
            .filter(|id| ids.contains(id))
            .collect();
        assert_eq!(listed, with_an_endpoint);
        assert!(!ids.is_empty(), "no id is known");
        for id in &ids {
            assert!(known_endpoint(id).is_some(), "{id} has no endpoint");
        }
        assert!(
            known_variable(GOOGLE_VERTEX_ID).is_some(),
            "the variables name an id the endpoints do not"
        );
    }

    /// A known id asked for by name alone is read as `{"<id>": {}}` is, so the host a picker shows
    /// for it is the host a session sends the key to, whichever protocol the id is spoken in.
    #[test]
    fn a_known_id_asked_for_alone_is_read_as_an_entry_that_names_nothing() {
        for id in known_ids() {
            let alone = Provider::known(id).unwrap_or_else(|| panic!("{id} is not known"));
            let entry = one(&format!(r#"{{"provider": {{"{id}": {{}}}}}}"#));

            assert_eq!(alone.id, id);
            assert_eq!(Some(alone.base_url.as_str()), known_endpoint(id), "{id}");
            assert_eq!(alone.base_url, entry.base_url, "{id}");
            assert_eq!(alone.host(), entry.host(), "{id}");
            assert_eq!(alone.protocol(), entry.protocol(), "{id}");
            assert!(
                alone.env.is_empty() && alone.api_key.is_none() && alone.stored_key.is_none(),
                "{id} names somewhere for a credential to live"
            );
            assert!(alone.models.is_empty(), "{id} lists models");
        }
        assert_eq!(
            Provider::known("openai").map(|provider| provider.host().to_string()),
            Some("api.openai.com".to_string())
        );
    }

    /// An id with no row is not a known provider, though the reading of an empty entry would build
    /// one for some of them: Vertex AI's has an express endpoint, which is not a name's endpoint.
    #[test]
    fn an_id_with_no_row_in_the_table_is_not_a_known_provider() {
        for id in [GOOGLE_VERTEX_ID, AWS_PROVIDER_ID, CHATGPT_ID, "work", ""] {
            assert!(Provider::known(id).is_none(), "{id:?} was taken as known");
        }
        assert!(
            one(r#"{"provider": {"google-vertex": {}}}"#).base_url == VERTEX_EXPRESS_ENDPOINT,
            "the empty Vertex entry builds the express endpoint, so `known` has to check the table first"
        );
    }

    /// BACKEND-17: each known id is reached at the endpoint compiled in for it, and an import names
    /// the variable opencode reads for that id. A stated `baseURL` is where the requests go, so the
    /// table never overrides the one field that says which host to use. The literals are the
    /// contract: reading the table back into itself would pass a row whose endpoint or variable was
    /// swapped.
    #[test]
    fn each_known_id_resolves_to_its_endpoint_and_variable_and_a_stated_base_url_wins() {
        let rows = [
            (
                "openrouter",
                "https://openrouter.ai/api/v1",
                "OPENROUTER_API_KEY",
            ),
            ("openai", "https://api.openai.com/v1", "OPENAI_API_KEY"),
            (
                "anthropic",
                "https://api.anthropic.com/v1",
                "ANTHROPIC_API_KEY",
            ),
            ("deepseek", "https://api.deepseek.com", "DEEPSEEK_API_KEY"),
            (
                "fireworks-ai",
                "https://api.fireworks.ai/inference/v1",
                "FIREWORKS_API_KEY",
            ),
            (
                "moonshotai",
                "https://api.moonshot.ai/v1",
                "MOONSHOT_API_KEY",
            ),
            (
                "huggingface",
                "https://router.huggingface.co/v1",
                "HF_TOKEN",
            ),
            ("zai", "https://api.z.ai/api/paas/v4", "ZHIPU_API_KEY"),
            (
                "nebius",
                "https://api.tokenfactory.nebius.com/v1",
                "NEBIUS_API_KEY",
            ),
            (
                "baseten",
                "https://inference.baseten.co/v1",
                "BASETEN_API_KEY",
            ),
        ];
        assert_eq!(
            known_ids().collect::<Vec<_>>(),
            rows.map(|(id, _, _)| id),
            "known_ids order is the table order"
        );
        for (id, endpoint, variable) in rows {
            assert_eq!(known_endpoint(id), Some(endpoint), "{id}");
            assert_eq!(known_variable(id), Some(variable), "{id}");
            let found = Provider::known(id);
            assert!(found.is_some(), "{id} is not known");
            let Some(alone) = found else {
                continue;
            };
            assert!(!endpoint.ends_with('/'), "{id} compiles a trailing slash");
            if id != "openai" && id != "anthropic" {
                assert_eq!(alone.protocol(), Protocol::ChatCompletions, "{id}");
                assert_eq!(
                    alone.credential_header("placeholder-stored-key"),
                    ("authorization", "Bearer placeholder-stored-key".to_string()),
                    "{id}"
                );
            }

            let stated = one(&format!(
                r#"{{"provider": {{"{id}": {{"options": {{"baseURL": "https://proxy.example.invalid/{id}"}}}}}}}}"#
            ));
            assert_eq!(
                stated.base_url,
                format!("https://proxy.example.invalid/{id}"),
                "{id}: a stated baseURL was ignored"
            );
            assert_ne!(stated.base_url, endpoint, "{id}");
        }
    }

    /// A known name pointed somewhere else reaches where it was pointed. Otherwise the table would
    /// override the one field that says, unambiguously, which host to use.
    #[test]
    fn a_stated_endpoint_beats_the_one_compiled_in() {
        let provider = one(r#"{"provider": {"openrouter": {
                "options": {"baseURL": "https://proxy.example.invalid/v1"}
            }}}"#);
        assert_eq!(provider.base_url, "https://proxy.example.invalid/v1");
    }

    /// OpenAI is a gateway like any other once its host is known: the key goes in `authorization`,
    /// nothing is compiled in to offer, and no tool call carries anything back that this program
    /// keeps. A name that changed any of that would be a second code path for a service that
    /// speaks the protocol everything else here speaks. The protocol is the Responses one
    /// ([BACKEND-17]), the one every model OpenAI serves takes with a tool.
    ///
    /// [BACKEND-17]: ../../../docs/specs/backends.md#BACKEND-17
    #[test]
    fn an_openai_entry_is_reached_at_openais_host_like_any_other_gateway() {
        let provider = one(r#"{"provider": {"openai": {"env": ["OPENAI_API_KEY"]}}}"#);
        assert_eq!(provider.base_url, "https://api.openai.com/v1");
        assert_eq!(provider.protocol(), Protocol::Responses);
        assert_eq!(
            provider.completion_url(),
            "https://api.openai.com/v1/responses"
        );
        assert_eq!(provider.models_url(), "https://api.openai.com/v1/models");
        assert_eq!(provider.host(), "api.openai.com");
        assert_eq!(
            provider.credential_header("a-key"),
            ("authorization", "Bearer a-key".to_string())
        );
        assert_eq!(provider.compiled_roster(), None);
        assert!(!provider.takes_extra_content());

        let exported = |name: &str| (name == "OPENAI_API_KEY").then(|| "a-key".to_string());
        assert_eq!(token(&provider.credential(exported)), Some("a-key"));
    }

    /// CHATGPT-2 and CHATGPT-10: the account is reached at the serving host in the Responses
    /// protocol, and it names no variable to read a key from, so `OPENAI_API_KEY` and a gateway's
    /// key are never what a request to it carries.
    #[test]
    fn the_chatgpt_account_is_reached_at_the_serving_host_and_is_given_no_key_of_its_own() {
        let account = Provider::chatgpt_account();
        assert_eq!(account.id, "chatgpt");
        assert_eq!(account.display_name(), "ChatGPT");
        assert_eq!(account.protocol(), Protocol::Responses);
        assert_eq!(
            account.completion_url(),
            "https://api.openai.com/v1/responses"
        );
        assert!(account.models.is_empty());
        assert!(account.headers.is_empty());

        let everything = |name: &str| Some(format!("{name}-value"));
        assert!(
            matches!(account.credential(everything), Credential::NotNeeded),
            "a variable was read for the account"
        );
    }

    /// XAI-1 and XAI-15: the account is reached at the serving host in chat completions, and it names
    /// no variable to read a key from, so `XAI_API_KEY` and a gateway's key are never what a request
    /// to it carries.
    #[test]
    fn the_xai_account_is_reached_at_the_serving_host_and_is_given_no_key_of_its_own() {
        let account = Provider::xai_account();
        assert_eq!(account.id, "xai");
        assert_eq!(account.display_name(), "xAI");
        assert_eq!(account.protocol(), Protocol::ChatCompletions);
        assert_eq!(account.host(), "api.x.ai");
        assert_eq!(
            account.completion_url(),
            "https://api.x.ai/v1/chat/completions"
        );
        assert_eq!(account.models_url(), "https://api.x.ai/v1/models");
        assert!(account.models.is_empty());
        assert!(account.headers.is_empty());

        let everything = |name: &str| Some(format!("{name}-value"));
        assert!(
            matches!(account.credential(everything), Credential::NotNeeded),
            "a variable was read for the account"
        );
    }

    /// A proxy, or an Azure-style deployment of the same protocol, is reached by stating where it
    /// is; the host compiled in for the name is only what an absent `baseURL` falls back to.
    #[test]
    fn a_stated_endpoint_beats_the_one_compiled_in_for_openai() {
        let provider = one(r#"{"provider": {"openai": {
                "env": ["OPENAI_API_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/openai/v1"}
            }}}"#);
        assert_eq!(provider.base_url, "https://proxy.example.invalid/openai/v1");
        assert_eq!(provider.host(), "proxy.example.invalid");
    }

    /// BACKEND-19 and BACKEND-32 treat OpenAI's own API differently from any other chat
    /// completions service: its listing leaves out the models only its Responses API takes, and its
    /// requests carry no cache marks. Both follow the host a request goes to. Keying them by the id
    /// `openai` would take the marks from a proxy that reads them and the models from a proxy that
    /// serves them over chat completions, and keying them by a stated `baseURL` alone would miss an
    /// entry that states OpenAI's host.
    #[test]
    fn openais_own_api_follows_the_host_a_request_goes_to_whatever_the_entry_is_called() {
        let own = one(r#"{"provider": {"openai": {
                "npm": "@ai-sdk/openai-compatible",
                "env": ["OPENAI_API_KEY"]
            }}}"#);
        assert_eq!(own.protocol(), Protocol::ChatCompletions);
        assert_eq!(own.host(), "api.openai.com");
        assert!(!own.takes_cache_markers());
        assert_eq!(own.responses_only_models(), RESPONSES_ONLY_MODELS);
        assert!(own.responses_only_models().contains(&"o3-pro"));
        assert!(own.responses_only_models().contains(&"gpt-5-pro"));
        assert!(!own.responses_only_models().contains(&"gpt-4o-mini"));

        let stated = one(r#"{"provider": {"work": {
                "options": {"baseURL": "https://API.OpenAI.com/v1"}
            }}}"#);
        assert!(!stated.takes_cache_markers(), "{}", stated.host());
        assert_eq!(stated.responses_only_models(), RESPONSES_ONLY_MODELS);

        let proxy = one(r#"{"provider": {"openai": {
                "env": ["OPENAI_API_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/openai/v1"}
            }}}"#);
        assert!(proxy.takes_cache_markers());
        assert!(proxy.responses_only_models().is_empty());

        let responses = one(r#"{"provider": {"openai": {
                "npm": "@ai-sdk/openai",
                "env": ["OPENAI_API_KEY"]
            }}}"#);
        assert_eq!(responses.protocol(), Protocol::Responses);
        assert_eq!(responses.host(), "api.openai.com");
        assert!(
            responses.responses_only_models().is_empty(),
            "the Responses route serves those models"
        );

        let bare = one(r#"{"provider": {"openai": {"env": ["OPENAI_API_KEY"]}}}"#);
        assert_eq!(bare.protocol(), Protocol::Responses);
        assert!(!bare.takes_cache_markers());
        assert!(bare.lists_shutdown_dates());
        assert!(
            bare.responses_only_models().is_empty(),
            "an openai entry is reached in the Responses protocol, which serves those models"
        );

        let other = one(r#"{"provider": {"openrouter": {"env": ["OPENROUTER_API_KEY"]}}}"#);
        assert!(other.takes_cache_markers());
        assert!(other.responses_only_models().is_empty());
    }

    /// OpenAI's own API is told from a proxy by the host and port the entry's `baseURL` reaches, so
    /// the spellings of that place are OpenAI's and any other host or port is not. A comparison with
    /// the text `api.openai.com` as the entry spells it takes `:443` and a trailing dot for another
    /// service, and one that drops whatever port is written takes a tunnel on another port for
    /// OpenAI. The scheme gives the default port, so `http` reaches port 80.
    #[test]
    fn the_spellings_of_openais_host_are_its_own_api_and_another_host_or_port_is_not() {
        let at = |url: &str| {
            one(&format!(
                r#"{{"provider": {{"work": {{"options": {{"baseURL": "{url}"}}}}}}}}"#
            ))
        };
        for url in [
            "https://api.openai.com/v1",
            "https://API.OpenAI.com/v1",
            "https://api.openai.com:443/v1",
            "https://api.openai.com./v1",
            "https://API.OPENAI.COM.:443/v1/",
            "https://api.openai.com",
            "https://api.openai.com/v1?api-version=1",
            "https://user:token@api.openai.com/v1",
        ] {
            let provider = at(url);
            assert!(
                !provider.takes_cache_markers(),
                "{url} was taken for a proxy"
            );
            assert_eq!(
                provider.responses_only_models(),
                RESPONSES_ONLY_MODELS,
                "{url}"
            );
        }
        for url in [
            "https://api.openai.com:8443/v1",
            "https://api.openai.com:444/v1",
            "https://api.openai.com:80/v1",
            "http://api.openai.com/v1",
            "https://api.openai.com.proxy.example.invalid/v1",
            "https://notapi.openai.com/v1",
            "https://proxy.example.invalid/api.openai.com/v1",
            "https://proxy.example.invalid/v1?host=api.openai.com",
        ] {
            let provider = at(url);
            assert!(provider.takes_cache_markers(), "{url} was taken for OpenAI");
            assert!(provider.responses_only_models().is_empty(), "{url}");
        }
    }

    /// BACKEND-69: OpenRouter is told from a proxy by the host and port the entry's `baseURL`
    /// reaches, whatever id the entry has. The regressions it rejects are a substring or suffix match
    /// of the name, a match that reads a path, a query or a userinfo as the host, one that drops the
    /// port that is written, and one that reads the entry's id instead of where it points.
    #[test]
    fn the_spellings_of_openrouters_host_are_openrouter_and_another_host_or_port_is_not() {
        let at = |id: &str, url: &str| {
            one(&format!(
                r#"{{"provider": {{"{id}": {{"options": {{"baseURL": "{url}"}}}}}}}}"#
            ))
        };
        for url in [
            "https://openrouter.ai/api/v1",
            "https://OpenRouter.AI/api/v1",
            "https://openrouter.ai:443/api/v1",
            "https://openrouter.ai./api/v1",
            "https://OPENROUTER.AI.:443/api/v1/",
            "https://openrouter.ai",
            "https://openrouter.ai/api/v1?x=1",
            "https://user:token@openrouter.ai/api/v1",
        ] {
            assert!(
                at("work", url).at_openrouter(),
                "{url} was not taken for OpenRouter"
            );
        }
        for url in [
            "https://openrouter.ai:8443/api/v1",
            "https://openrouter.ai:444/api/v1",
            "https://openrouter.ai:80/api/v1",
            "http://openrouter.ai/api/v1",
            "https://openrouter.ai.evil.example/api/v1",
            "https://notopenrouter.ai/api/v1",
            "https://api.openrouter.ai/api/v1",
            "https://proxy.example.invalid/openrouter.ai/api/v1",
            "https://proxy.example.invalid/v1?host=openrouter.ai",
            "https://proxy.example.invalid/v1#openrouter.ai",
            "https://openrouter.ai@proxy.example.invalid/v1",
            "https://gw.example.invalid/v1",
            "https://api.openai.com/v1",
            "openrouter.ai/api/v1",
        ] {
            assert!(
                !at("openrouter", url).at_openrouter(),
                "{url} was taken for OpenRouter"
            );
        }
        // An unset `{env:NAME}` is not OpenRouter's host. A variable that holds it is.
        let reference = at("work", "{env:OPENROUTER_HOST}");
        assert!(!reference.at_openrouter() || std::env::var("OPENROUTER_HOST").is_ok());
        let bare = one(r#"{"provider": {"openrouter": {"env": ["OPENROUTER_API_KEY"]}}}"#);
        assert!(bare.at_openrouter(), "the compiled-in endpoint is its own");
    }

    /// The list is the models that take requests through the Responses API alone. It holds each id
    /// OpenAI's model pages mark as unsupported by chat completions and supported by the Responses
    /// API, read on 2026-10-27, beside the ones its OpenAPI description lists. The first loop checks
    /// that the ids the pages added are present. The second is a spot check, not the whole of the
    /// rest: it names ids that must stay offered, models a page marks as taking chat completions
    /// and models that are not Responses-only: `gpt-image-1` is served by the Images endpoints
    /// beside the Responses API, and `sora-2-pro` and `text-embedding-3-small` are served by the
    /// Videos and Embeddings endpoints and not by the Responses API. A list that gained any other
    /// id passes.
    #[test]
    fn the_responses_only_list_holds_the_marked_ids_and_leaves_out_a_sample_that_stays_offered() {
        let own = one(r#"{"provider": {"openai": {
                "npm": "@ai-sdk/openai-compatible",
                "env": ["OPENAI_API_KEY"]
            }}}"#);
        let listed = own.responses_only_models();
        for id in [
            "gpt-5.1-codex",
            "gpt-5.1-codex-mini",
            "gpt-5.2-codex",
            "gpt-5.3-codex",
            "gpt-5.2-pro",
            "gpt-5.2-pro-2025-12-11",
            "gpt-5.4-pro",
            "gpt-5.4-pro-2026-03-05",
        ] {
            assert!(listed.contains(&id), "{id} is Responses-only on its page");
        }
        for id in [
            "gpt-5.4",
            "gpt-5.4-mini",
            "gpt-5.2",
            "gpt-5.2-chat-latest",
            "gpt-4o-mini",
            "o3",
            "gpt-image-1",
            "sora-2-pro",
            "text-embedding-3-small",
        ] {
            assert!(!listed.contains(&id), "{id} takes another route");
        }
    }

    /// The list is a set of ids that each name one model once.
    #[test]
    fn the_responses_only_list_names_each_model_once() {
        let mut seen = std::collections::HashSet::new();
        for id in RESPONSES_ONLY_MODELS {
            assert!(
                !id.is_empty() && id.trim() == *id && seen.insert(*id),
                "{id:?}"
            );
        }
    }

    /// Anthropic is the one known name reached in another protocol, so everything that differs
    /// from a gateway is stated by the entry: the route, the header the key is in, and the version
    /// header the service requires beside it.
    #[test]
    fn an_anthropic_entry_is_reached_through_the_messages_api_at_anthropics_host() {
        let provider = one(r#"{"provider": {"anthropic": {"env": ["ANTHROPIC_API_KEY"]}}}"#);
        assert_eq!(provider.base_url, "https://api.anthropic.com/v1");
        assert_eq!(provider.protocol(), Protocol::Messages);
        assert_eq!(
            provider.completion_url(),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            provider.models_url(),
            "https://api.anthropic.com/v1/models?limit=1000"
        );
        assert_eq!(provider.host(), "api.anthropic.com");
        assert_eq!(
            provider.credential_header("a-key"),
            ("x-api-key", "a-key".to_string())
        );
        assert_eq!(
            provider.fixed_headers(),
            [("anthropic-version", "2023-06-01")]
        );
        assert_eq!(provider.compiled_roster(), None);
        assert!(!provider.takes_extra_content());
        assert!(!provider.answers_for_an_account());
        assert!(provider.answers_under_the_model_behind_an_alias());

        let exported = |name: &str| (name == "ANTHROPIC_API_KEY").then(|| "a-key".to_string());
        assert_eq!(token(&provider.credential(exported)), Some("a-key"));

        let other =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "https://example.invalid/v1"}}}}"#);
        assert_eq!(other.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            other.completion_url(),
            "https://example.invalid/v1/chat/completions"
        );
        assert_eq!(other.models_url(), "https://example.invalid/v1/models");
        assert!(other.fixed_headers().is_empty());
        assert!(other.answers_for_an_account());
        assert!(!other.answers_under_the_model_behind_an_alias());
    }

    /// A proxy in front of the API is reached by stating where it is, and is still spoken to in the
    /// protocol the id names, since the table supplies only an address.
    #[test]
    fn a_stated_endpoint_beats_the_one_compiled_in_for_anthropic() {
        let provider = one(r#"{"provider": {"anthropic": {
                "env": ["ANTHROPIC_API_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/anthropic/v1"}
            }}}"#);
        assert_eq!(
            provider.base_url,
            "https://proxy.example.invalid/anthropic/v1"
        );
        assert_eq!(provider.host(), "proxy.example.invalid");
        assert_eq!(provider.protocol(), Protocol::Messages);
        assert_eq!(
            provider.completion_url(),
            "https://proxy.example.invalid/anthropic/v1/messages"
        );
    }

    /// The id alone says which protocol an entry is reached in, except that an `anthropic` entry may
    /// name the SDK opencode would use for it. One that names the OpenAI-compatible SDK is a gateway of
    /// that kind which happens to be called this, as every such block was before the id was known: its
    /// requests go to its own chat completions route with a bearer token, and with no address of its
    /// own it has no service, since the address compiled in is the one the other protocol is spoken at.
    #[test]
    fn an_anthropic_entry_naming_the_openai_compatible_sdk_is_a_gateway_like_any_other() {
        let provider = one(r#"{"provider": {"anthropic": {
                "npm": "@ai-sdk/openai-compatible",
                "env": ["A_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/v1"}
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            provider.completion_url(),
            "https://proxy.example.invalid/v1/chat/completions"
        );
        assert_eq!(
            provider.credential_header("a-key"),
            ("authorization", "Bearer a-key".to_string())
        );
        assert!(provider.fixed_headers().is_empty());
        assert!(provider.answers_for_an_account());
        assert!(!provider.answers_under_the_model_behind_an_alias());

        assert!(
            parsed(r#"{"provider": {"anthropic": {"npm": "@ai-sdk/openai-compatible"}}}"#)
                .is_empty(),
            "an entry that names no address of its own was given Anthropic's"
        );

        for sdk in [
            r#""npm": "@ai-sdk/anthropic""#,
            r#""npm": "something-else""#,
        ] {
            let provider = one(&format!(
                r#"{{"provider": {{"anthropic": {{{sdk}, "env": ["A_KEY"]}}}}}}"#
            ));
            assert_eq!(provider.protocol(), Protocol::Messages, "{sdk}");
        }
    }

    /// A block written while the id was an ordinary name for a gateway, with an endpoint and no SDK,
    /// is read in the protocol the id has now, as opencode reads the same block, and the SDK it names
    /// is the way back. An `@ai-sdk/anthropic` entry under another id is reached in the Messages
    /// protocol too (BACKEND-57): the SDK decides there, there being no compiled-in address for an id
    /// of someone's choosing, so the entry still needs a `baseURL` of its own.
    #[test]
    fn what_decides_the_protocol_of_an_entry_is_its_id_and_the_sdk_it_names() {
        let old_form = one(r#"{"provider": {"anthropic": {
                "env": ["A_KEY"],
                "options": {"baseURL": "https://litellm.example.invalid/v1"},
                "models": {"claude-via-the-gateway": {}}
            }}}"#);
        assert_eq!(old_form.protocol(), Protocol::Messages);

        let opted_out = one(r#"{"provider": {"anthropic": {
                "npm": "@ai-sdk/openai-compatible",
                "env": ["A_KEY"],
                "options": {"baseURL": "https://litellm.example.invalid/v1"}
            }}}"#);
        assert_eq!(opted_out.protocol(), Protocol::ChatCompletions);

        let elsewhere = one(r#"{"provider": {"claude-proxy": {
                "npm": "@ai-sdk/anthropic",
                "env": ["A_KEY"],
                "options": {"baseURL": "https://proxy.example.invalid/v1"}
            }}}"#);
        assert_eq!(elsewhere.protocol(), Protocol::Messages);
        assert_eq!(
            elsewhere.completion_url(),
            "https://proxy.example.invalid/v1/messages"
        );
        assert_eq!(
            elsewhere.credential_header("a-key"),
            ("x-api-key", "a-key".to_string())
        );

        assert!(
            parsed(
                r#"{"provider": {"claude-proxy": {
                    "npm": "@ai-sdk/anthropic",
                    "env": ["A_KEY"]
                }}}"#
            )
            .is_empty(),
            "an id of someone's choosing has no address compiled in"
        );
    }

    /// BACKEND-57, BACKEND-58: `google-vertex`'s own protocols are fixed by the id, so naming the
    /// Anthropic SDK does not move a project-backed entry, or a projectless one with a stated
    /// endpoint, to the Messages protocol: both still read as chat completions at the OpenAI-compatible
    /// route, and the key still goes in `x-goog-api-key` either way.
    #[test]
    fn google_vertex_naming_the_anthropic_sdk_keeps_its_own_routing() {
        let project_backed = one(r#"{"provider": {"google-vertex": {
                "npm": "@ai-sdk/anthropic",
                "options": {"project": "a-project", "location": "us-central1"}
            }}}"#);
        assert_eq!(project_backed.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            project_backed.credential_header("a-key"),
            ("x-goog-api-key", "a-key".to_string())
        );

        let projectless_with_endpoint = one(r#"{"provider": {"google-vertex": {
                "npm": "@ai-sdk/anthropic",
                "options": {"baseURL": "https://proxy.example.invalid/v1"}
            }}}"#);
        assert_eq!(
            projectless_with_endpoint.protocol(),
            Protocol::ChatCompletions
        );
        assert_eq!(
            projectless_with_endpoint.credential_header("a-key"),
            ("x-goog-api-key", "a-key".to_string())
        );
    }

    /// BACKEND-57: a known id, or a Cloudflare one, that reaches somewhere of its own when an
    /// entry states no `baseURL` keeps that address and the protocol it is written for: naming
    /// the Anthropic SDK moves an id with no address of its own to Messages, since that is all
    /// there is to decide its protocol by, but it does not move one that already has an address,
    /// because that address does not speak Messages. A block saved before this clause widened
    /// the Anthropic SDK past the `anthropic` id, naming the SDK under `openai` or a Cloudflare id
    /// for some other reason, is read exactly as it was.
    #[test]
    fn a_known_id_naming_the_anthropic_sdk_with_no_stated_endpoint_keeps_its_own_protocol() {
        let openai = one(r#"{"provider": {"openai": {"npm": "@ai-sdk/anthropic"}}}"#);
        assert_eq!(openai.protocol(), Protocol::Responses);
        assert_eq!(openai.base_url, "https://api.openai.com/v1");

        let openrouter = one(r#"{"provider": {"openrouter": {"npm": "@ai-sdk/anthropic"}}}"#);
        assert_eq!(openrouter.protocol(), Protocol::ChatCompletions);
        assert_eq!(openrouter.base_url, "https://openrouter.ai/api/v1");

        let workers_ai = one(r#"{"provider": {"cloudflare-workers-ai": {
                "npm": "@ai-sdk/anthropic",
                "options": {"accountId": "acct123"}
            }}}"#);
        assert_eq!(workers_ai.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            workers_ai.base_url,
            "https://api.cloudflare.com/client/v4/accounts/acct123/ai/v1"
        );

        let gateway = one(r#"{"provider": {"cloudflare-ai-gateway": {
                "npm": "@ai-sdk/anthropic",
                "options": {"accountId": "acct123", "gatewayId": "gw1"}
            }}}"#);
        assert_eq!(gateway.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            gateway.base_url,
            "https://gateway.ai.cloudflare.com/v1/acct123/gw1/compat"
        );
    }

    /// BACKEND-57: an id of someone's choosing has no compiled or generated address to fall back
    /// on, unlike `openai`, `openrouter` or a Cloudflare id, so naming the Anthropic SDK with no
    /// `baseURL` leaves nowhere to send the request and the entry is dropped rather than read at
    /// no address at all.
    #[test]
    fn a_custom_id_naming_the_anthropic_sdk_with_no_stated_endpoint_is_not_kept() {
        assert!(
            parsed(r#"{"provider": {"claude-proxy": {"npm": "@ai-sdk/anthropic"}}}"#).is_empty(),
            "an id of someone's choosing has no address compiled in"
        );
    }

    /// BACKEND-72: an entry naming an Ollama SDK, under any id, is reached in Ollama's own protocol:
    /// requests at `/chat`, the roster at `/tags` and each model's details at `/show`, all under the
    /// stated `/api` base, with no header of the protocol's own and no credential where none is
    /// named. The same server written without the SDK keeps chat completions, so a block that worked
    /// before keeps working the same way.
    #[test]
    fn an_entry_naming_an_ollama_sdk_is_reached_in_ollamas_own_protocol() {
        for npm in OLLAMA_SDKS {
            let native = one(&format!(
                r#"{{"provider": {{"my-ollama": {{
                    "npm": "{npm}",
                    "options": {{"baseURL": "http://localhost:11434/api/"}}
                }}}}}}"#
            ));
            assert_eq!(native.protocol(), Protocol::Ollama, "{npm}");
            assert_eq!(native.completion_url(), "http://localhost:11434/api/chat");
            assert_eq!(native.models_url(), "http://localhost:11434/api/tags");
            assert_eq!(native.show_url(), "http://localhost:11434/api/show");
            assert!(native.fixed_headers().is_empty());
            assert!(matches!(native.credential(|_| None), Credential::NotNeeded));
        }
        let compatible = one(r#"{"provider": {"ollama": {
                "options": {"baseURL": "http://localhost:11434/v1"}
            }}}"#);
        assert_eq!(compatible.protocol(), Protocol::ChatCompletions);
    }

    /// BACKEND-73: a model an Ollama entry lists with no window of its own is budgeted against
    /// 65,536 tokens, the window each request then has the server allocate, where the same model
    /// at the compatible endpoint keeps the window every other gateway assumes. A stated figure
    /// outranks either.
    #[test]
    fn a_model_an_ollama_entry_lists_without_a_window_is_held_to_ollamas_own_assumed_one() {
        let block = |npm: &str, base: &str| {
            one(&format!(
                r#"{{"provider": {{"ollama": {{{npm}
                    "options": {{"baseURL": "http://localhost:11434/{base}"}},
                    "models": {{"qwen3:8b": {{}}, "pinned": {{"limit": {{"context": 200000, "output": 8192}}}}}}
                }}}}}}"#
            ))
        };
        let native = block(r#""npm": "ollama-ai-provider-v2","#, "api");
        let compatible = block("", "v1");
        let windows = |provider: &Provider| -> Vec<u64> {
            provider
                .models
                .iter()
                .map(|model| provider.window_of(model))
                .collect()
        };
        let mut native_windows = windows(&native);
        native_windows.sort_unstable();
        let mut compatible_windows = windows(&compatible);
        compatible_windows.sort_unstable();
        assert_eq!(native_windows, [65_536, 200_000]);
        assert_eq!(compatible_windows, [131_072, 200_000]);

        // Ollama cuts a prompt longer than the window rather than refusing it, so a fifth is kept
        // for the reply, and the window asked for is the one the budget was taken from.
        let plain = native.model("qwen3:8b").expect("offered");
        assert_eq!(native.budget_of(plain), 52_429);
        assert_eq!(ollama_window_for(native.budget_of(plain)), 65_536);
        let plain = compatible.model("qwen3:8b").expect("offered");
        assert_eq!(compatible.budget_of(plain), 131_072);
    }

    /// BACKEND-61: an entry naming `@ai-sdk/openai` is reached in the Responses protocol, whatever its
    /// id, at the `/responses` route, with its key as a bearer token and no header of the protocol's
    /// own. The SDK it names decides over the id, so an `anthropic` entry naming it is Responses and
    /// must say where its service is, since the address compiled in is the Messages API's.
    #[test]
    fn an_entry_naming_the_openai_sdk_is_reached_through_the_responses_api() {
        let own_id = one(r#"{"provider": {"a-gateway": {
                "npm": "@ai-sdk/openai",
                "env": ["A_KEY"],
                "options": {"baseURL": "https://gateway.example.invalid/v1/"}
            }}}"#);
        assert_eq!(own_id.protocol(), Protocol::Responses);
        assert_eq!(
            own_id.completion_url(),
            "https://gateway.example.invalid/v1/responses"
        );
        assert_eq!(
            own_id.models_url(),
            "https://gateway.example.invalid/v1/models"
        );
        assert!(own_id.fixed_headers().is_empty());
        assert_eq!(
            own_id.credential_header("secret"),
            ("authorization", "Bearer secret".to_string())
        );
        // A gateway that takes this protocol is asked what an account may reach as any other is.
        assert!(own_id.answers_for_an_account());

        let known = one(r#"{"provider": {"openai": {"npm": "@ai-sdk/openai", "env": ["A_KEY"]}}}"#);
        assert_eq!(known.protocol(), Protocol::Responses);
        assert_eq!(
            known.completion_url(),
            "https://api.openai.com/v1/responses"
        );

        let plain = one(r#"{"provider": {"openrouter": {"env": ["A_KEY"]}}}"#);
        assert_eq!(plain.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            plain.completion_url(),
            "https://openrouter.ai/api/v1/chat/completions"
        );

        let stated = one(r#"{"provider": {"anthropic": {
                "npm": "@ai-sdk/openai",
                "options": {"baseURL": "https://proxy.example.invalid/v1"}
            }}}"#);
        assert_eq!(stated.protocol(), Protocol::Responses);
        assert!(
            parsed(r#"{"provider": {"anthropic": {"npm": "@ai-sdk/openai"}}}"#).is_empty(),
            "the address compiled in for `anthropic` is not one this protocol is spoken at"
        );

        // An id that fixes its own protocol and the header its key goes in keeps both.
        let vertex = one(r#"{"provider": {"google-vertex": {
                "npm": "@ai-sdk/openai",
                "options": {"project": "an-example-project", "apiKey": "a-key"}
            }}}"#);
        assert_eq!(vertex.protocol(), Protocol::ChatCompletions);
    }

    /// BACKEND-61: a model's own `npm` outranks its entry's, so one entry may offer one model over
    /// the Responses API and another over chat completions. An entry naming none is reached in chat
    /// completions by default here, so a model that also names none keeps that, and a name this
    /// block does not list, such as a row a listing fetched, is not a model it can answer this
    /// about and keeps the entry's protocol too ([BACKEND-19](../../../docs/specs/backends.md#BACKEND-19)).
    #[test]
    fn a_model_naming_ai_sdk_openai_under_an_entry_that_names_none_sends_to_responses() {
        let provider = one(r#"{"provider": {"a-gateway": {
                "env": ["A_KEY"],
                "options": {"baseURL": "https://gateway.example.invalid/v1"},
                "models": {
                    "responds": {"npm": "@ai-sdk/openai"},
                    "default": {}
                }
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::ChatCompletions);
        assert_eq!(provider.protocol_for("responds"), Protocol::Responses);
        assert_eq!(provider.protocol_for("default"), Protocol::ChatCompletions);
        // A name this block does not list keeps the entry's protocol, as a fetched roster row does.
        assert_eq!(provider.protocol_for("unlisted"), Protocol::ChatCompletions);
    }

    /// BACKEND-61, the reverse of the test above: an entry naming `@ai-sdk/openai` is reached in the
    /// Responses protocol by default, so a model naming `@ai-sdk/openai-compatible` moves only that
    /// model to chat completions, and a sibling naming none keeps the entry's Responses.
    #[test]
    fn a_model_naming_ai_sdk_openai_compatible_overrides_an_entrys_ai_sdk_openai_to_chat_completions()
     {
        let provider = one(r#"{"provider": {"a-gateway": {
                "npm": "@ai-sdk/openai",
                "env": ["A_KEY"],
                "options": {"baseURL": "https://gateway.example.invalid/v1"},
                "models": {
                    "compatible": {"npm": "@ai-sdk/openai-compatible"},
                    "default": {}
                }
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::Responses);
        assert_eq!(
            provider.protocol_for("compatible"),
            Protocol::ChatCompletions
        );
        assert_eq!(provider.protocol_for("default"), Protocol::Responses);
    }

    /// BACKEND-61: a model naming `@ai-sdk/openai-compatible` under the `openai` id, whose entry
    /// also names `@ai-sdk/openai`, sends that model's requests to chat completions, as naming it on
    /// the entry already does ([BACKEND-17](../../../docs/specs/backends.md#BACKEND-17)).
    #[test]
    fn a_model_naming_ai_sdk_openai_compatible_under_an_entry_naming_ai_sdk_openai_sends_to_chat_completions()
     {
        let provider = one(r#"{"provider": {"openai": {
                "npm": "@ai-sdk/openai",
                "env": ["A_KEY"],
                "models": {"compatible": {"npm": "@ai-sdk/openai-compatible"}}
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::Responses);
        assert_eq!(
            provider.protocol_for("compatible"),
            Protocol::ChatCompletions
        );
    }

    /// BACKEND-57, BACKEND-61: a model's own `npm` naming the Anthropic SDK moves only that model
    /// to the Messages protocol, under a `baseURL` of the entry's own stating the gateway it moves
    /// to is reachable there. The request that model is sent is signed as Messages is, in
    /// `x-api-key` beside `anthropic-version`, and a sibling naming none still goes as chat
    /// completions does, with a bearer token and no fixed header.
    #[test]
    fn a_models_own_npm_naming_the_anthropic_sdk_moves_only_that_model_to_messages() {
        let provider = one(r#"{"provider": {"a-gateway": {
                "env": ["A_KEY"],
                "options": {"baseURL": "https://gateway.example.invalid/v1"},
                "models": {
                    "claude": {"npm": "@ai-sdk/anthropic"},
                    "default": {}
                }
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::ChatCompletions);
        assert_eq!(provider.protocol_for("claude"), Protocol::Messages);
        assert_eq!(provider.protocol_for("default"), Protocol::ChatCompletions);

        assert_eq!(
            provider.credential_header_for("claude", "a-token"),
            ("x-api-key", "a-token".to_string())
        );
        assert_eq!(
            Provider::fixed_headers_for(provider.protocol_for("claude")),
            [("anthropic-version", "2023-06-01")]
        );

        assert_eq!(
            provider.credential_header_for("default", "a-token"),
            ("authorization", "Bearer a-token".to_string())
        );
        assert!(Provider::fixed_headers_for(provider.protocol_for("default")).is_empty());
    }

    /// The reverse of the test above: a model naming the OpenAI-compatible SDK under an `anthropic`
    /// entry that states its own `baseURL`, as the chat completions it moves that model to needs
    /// ([BACKEND-17](../../../docs/specs/backends.md#BACKEND-17)), moves only that model off
    /// Messages, to a bearer token and no fixed header, while a sibling naming none is still
    /// signed as the entry's own Messages protocol is.
    #[test]
    fn a_models_own_npm_naming_the_openai_compatible_sdk_moves_only_that_model_off_messages() {
        let provider = one(r#"{"provider": {"anthropic": {
                "env": ["A_KEY"],
                "options": {"baseURL": "https://litellm.example.invalid/v1"},
                "models": {
                    "compatible": {"npm": "@ai-sdk/openai-compatible"},
                    "default": {}
                }
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::Messages);
        assert_eq!(
            provider.protocol_for("compatible"),
            Protocol::ChatCompletions
        );
        assert_eq!(provider.protocol_for("default"), Protocol::Messages);

        assert_eq!(
            provider.credential_header_for("compatible", "a-token"),
            ("authorization", "Bearer a-token".to_string())
        );
        assert!(Provider::fixed_headers_for(provider.protocol_for("compatible")).is_empty());

        assert_eq!(
            provider.credential_header_for("default", "a-token"),
            ("x-api-key", "a-token".to_string())
        );
        assert_eq!(
            Provider::fixed_headers_for(provider.protocol_for("default")),
            [("anthropic-version", "2023-06-01")]
        );
    }

    /// A header a listed model's own protocol fixes is refused though the entry's own protocol
    /// does not fix it, since that model's own request carries it before a configured header does
    /// just as the entry's own protocol's fixed headers are: a block naming `anthropic-version` or
    /// `x-api-key` here would have gone out beside the one `claude`'s request already carries.
    #[test]
    fn a_header_a_listed_models_own_protocol_fixes_is_refused_though_the_entry_speaks_another() {
        let provider = one(r#"{"provider": {"a-gateway": {
                "env": ["A_KEY"],
                "options": {
                    "baseURL": "https://gateway.example.invalid/v1",
                    "headers": {"anthropic-version": "custom", "x-api-key": "custom"}
                },
                "models": {"claude": {"npm": "@ai-sdk/anthropic"}}
            }}}"#);
        assert!(
            provider.request_headers(|_| None).is_empty(),
            "a header a model's own Messages protocol fixes was sent configured"
        );
        let mut refused: Vec<&str> = provider
            .headers_refused
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        refused.sort_unstable();
        assert_eq!(refused, ["anthropic-version", "x-api-key"]);
    }

    /// BACKEND-57, BACKEND-58: `google-vertex`'s own protocols are fixed by the id, so a model's
    /// own `npm` no more moves it off the entry's resolved protocol than the entry's own `npm`
    /// does, the Vertex SDK itself included.
    #[test]
    fn a_models_own_npm_under_google_vertex_never_outranks_the_entrys_own_protocol() {
        let express = one(r#"{"provider": {"google-vertex": {
                "models": {
                    "openai-named": {"npm": "@ai-sdk/openai"},
                    "vertex-sdk-named": {"npm": "@ai-sdk/google-vertex"},
                    "anthropic-named": {"npm": "@ai-sdk/anthropic"}
                }
            }}}"#);
        assert_eq!(express.protocol(), Protocol::GenerateContent);
        for key in ["openai-named", "vertex-sdk-named", "anthropic-named"] {
            assert_eq!(
                express.protocol_for(key),
                Protocol::GenerateContent,
                "{key}"
            );
        }

        let project_backed = one(r#"{"provider": {"google-vertex": {
                "options": {"project": "a-project", "location": "us-central1"},
                "models": {"openai-named": {"npm": "@ai-sdk/openai"}}
            }}}"#);
        assert_eq!(project_backed.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            project_backed.protocol_for("openai-named"),
            Protocol::ChatCompletions
        );
    }

    /// BACKEND-17 applied to a model rather than the entry: an `anthropic` entry stating no
    /// `baseURL` has only the compiled Messages endpoint, so a model there naming an SDK that would
    /// move it off Messages has no address to reach at and keeps the entry's protocol instead, the
    /// same mismatch that drops the whole entry in [`Provider::one`] where it is the entry's own
    /// `npm` that names it.
    #[test]
    fn a_models_own_npm_moving_it_off_messages_with_no_stated_endpoint_keeps_the_entrys_protocol() {
        let provider = one(r#"{"provider": {"anthropic": {
                "env": ["A_KEY"],
                "models": {
                    "responds": {"npm": "@ai-sdk/openai"},
                    "compatible": {"npm": "@ai-sdk/openai-compatible"}
                }
            }}}"#);
        assert_eq!(provider.protocol(), Protocol::Messages);
        assert_eq!(provider.protocol_for("responds"), Protocol::Messages);
        assert_eq!(provider.protocol_for("compatible"), Protocol::Messages);
    }

    /// BACKEND-17 applied to a model naming an Ollama SDK or `@ai-sdk/openai`, not only the
    /// Anthropic one: a known id's compiled address, reached with no `baseURL` of its own, speaks
    /// only the protocols that id's own `npm` could already reach there. An `openai` model naming
    /// an Ollama SDK would otherwise keep the compiled `https://api.openai.com/v1` and reach a
    /// `/chat` route that host does not serve, and an `openrouter` model naming `@ai-sdk/openai`
    /// would reach a `/responses` route its own compiled host does not serve either; both keep the
    /// entry's protocol instead. The reverse, naming `@ai-sdk/openai` under `openai` itself, is not
    /// a mismatch: that host speaks the Responses protocol as well as chat completions.
    #[test]
    fn a_models_own_npm_moving_it_to_a_protocol_the_ids_compiled_address_does_not_speak_keeps_the_entrys_protocol()
     {
        let openai = one(r#"{"provider": {"openai": {
                "env": ["A_KEY"],
                "models": {
                    "ollama-named": {"npm": "ollama-ai-provider-v2"},
                    "responds": {"npm": "@ai-sdk/openai"}
                }
            }}}"#);
        assert_eq!(openai.protocol(), Protocol::Responses);
        assert_eq!(
            openai.protocol_for("ollama-named"),
            Protocol::Responses,
            "a model naming an Ollama SDK kept the compiled host meant for OpenAI's own API"
        );
        assert_eq!(
            openai.protocol_for("responds"),
            Protocol::Responses,
            "openai's own compiled host does not speak another protocol for naming itself"
        );

        let openrouter = one(r#"{"provider": {"openrouter": {
                "env": ["A_KEY"],
                "models": {
                    "ollama-named": {"npm": "ollama-ai-provider-v2"},
                    "responds": {"npm": "@ai-sdk/openai"}
                }
            }}}"#);
        assert_eq!(openrouter.protocol(), Protocol::ChatCompletions);
        assert_eq!(
            openrouter.protocol_for("ollama-named"),
            Protocol::ChatCompletions
        );
        assert_eq!(
            openrouter.protocol_for("responds"),
            Protocol::ChatCompletions
        );

        // A stated `baseURL` is the person's own address, so no mismatch applies to it.
        let proxied = one(r#"{"provider": {"openrouter": {
                "env": ["A_KEY"],
                "options": {"baseURL": "http://localhost:11434/v1"},
                "models": {"ollama-named": {"npm": "ollama-ai-provider-v2"}}
            }}}"#);
        assert_eq!(proxied.protocol_for("ollama-named"), Protocol::Ollama);
    }

    /// BACKEND-17 and BACKEND-61: an `openai` entry is reached in the Responses protocol where it is
    /// reached at OpenAI's own API. On its chat completions route OpenAI refuses a request that
    /// offers a function tool to `gpt-6-sol` or `gpt-6.1-sol`, and every request from this program
    /// offers tools. A proxy keyed `openai` may speak chat completions alone, so
    /// it keeps that route, as does an entry that names the OpenAI-compatible SDK, which is how a
    /// person asks for chat completions at OpenAI's own API. An entry under another id keeps
    /// chat completions whatever endpoint it states, so a block written for another service is not
    /// moved to a route its service may not have.
    #[test]
    fn an_openai_entry_is_reached_in_the_responses_protocol_at_openais_own_api_only() {
        let at = |block: &str| one(&format!(r#"{{"provider": {block}}}"#)).protocol();

        for (block, expected) in [
            (r#"{"openai": {"env": ["A_KEY"]}}"#, Protocol::Responses),
            (r#"{"openai": {}}"#, Protocol::Responses),
            (
                r#"{"openai": {"options": {"baseURL": "https://api.openai.com/v1"}}}"#,
                Protocol::Responses,
            ),
            (
                r#"{"openai": {"options": {"baseURL": "HTTPS://API.OpenAI.com.:443/v1/"}}}"#,
                Protocol::Responses,
            ),
            (
                r#"{"openai": {"npm": "@ai-sdk/openai", "env": ["A_KEY"]}}"#,
                Protocol::Responses,
            ),
            (
                r#"{"openai": {"npm": "an-sdk-nobody-reads", "env": ["A_KEY"]}}"#,
                Protocol::Responses,
            ),
            (
                r#"{"openai": {"npm": "@ai-sdk/openai-compatible", "env": ["A_KEY"]}}"#,
                Protocol::ChatCompletions,
            ),
            (
                r#"{"openai": {"options": {"baseURL": "https://proxy.example.invalid/v1"}}}"#,
                Protocol::ChatCompletions,
            ),
            (
                r#"{"openai": {"options": {"baseURL": "https://api.openai.com:8443/v1"}}}"#,
                Protocol::ChatCompletions,
            ),
            (
                r#"{"openai": {"options": {"baseURL": "http://localhost:11434/v1"}}}"#,
                Protocol::ChatCompletions,
            ),
            (
                r#"{"openai": {"npm": "@ai-sdk/openai-compatible",
                    "options": {"baseURL": "https://proxy.example.invalid/v1"}}}"#,
                Protocol::ChatCompletions,
            ),
            (
                r#"{"work": {"options": {"baseURL": "https://api.openai.com/v1"}}}"#,
                Protocol::ChatCompletions,
            ),
        ] {
            assert_eq!(at(block), expected, "{block}");
        }

        // The entry a session reaches for the name alone, which is what a stored key is sent to.
        assert_eq!(
            Provider::known("openai").map(|provider| provider.protocol()),
            Some(Protocol::Responses)
        );
        // The other known names keep their own.
        assert_eq!(at(r#"{"openrouter": {}}"#), Protocol::ChatCompletions);
        assert_eq!(at(r#"{"anthropic": {}}"#), Protocol::Messages);
    }

    /// The table supplies an address and nothing else. A block naming no credential does not have an
    /// exported `ANTHROPIC_API_KEY` meant for another tool picked up on the strength of the id: its
    /// key is missing, as BACKEND-16 says of a known id at the host compiled in for it.
    #[test]
    fn an_anthropic_block_naming_no_key_names_no_credential() {
        let provider = one(r#"{"provider": {"anthropic": {}}}"#);
        let exported = |name: &str| (name == "ANTHROPIC_API_KEY").then(|| "a-key".to_string());
        assert!(matches!(provider.credential(exported), Credential::Absent));
    }

    /// An exported budget outranks a model's own, which outranks the figure a request assumes. The
    /// same order the AWS account resolves its ceiling in, so one setting means one thing.
    #[test]
    fn an_anthropic_reply_ceiling_is_the_exported_budget_then_the_models_own() {
        let provider = one(r#"{"provider": {"anthropic": {"models": {
                "claude-stated": {"limit": {"context": 200000, "output": 64000}},
                "claude-half": {"limit": {"output": 64000}},
                "claude-silent": {}
            }}}}"#);
        assert_eq!(provider.stated_output_limit("claude-stated"), Some(64_000));
        // A `limit` naming only one half is not a `limit`, as opencode reads it.
        assert_eq!(provider.stated_output_limit("claude-half"), None);
        assert_eq!(provider.stated_output_limit("claude-silent"), None);
        assert_eq!(provider.stated_output_limit("claude-unlisted"), None);

        let exported = provider.with_output_budget(Some(48_000));
        for model in ["claude-stated", "claude-half", "claude-unlisted"] {
            assert_eq!(exported.stated_output_limit(model), Some(48_000), "{model}");
        }
    }

    /// A trailing slash on the endpoint would otherwise produce a double slash in the path, which
    /// some gateways route differently and others reject.
    #[test]
    fn a_trailing_slash_on_the_endpoint_is_dropped() {
        let provider =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "https://example.invalid/v1/"}}}}"#);
        assert_eq!(
            provider.chat_completions_url(),
            "https://example.invalid/v1/chat/completions"
        );
    }

    /// CRED-25: the host is what would end a token this block carries, and it is written into a
    /// diagnostic people paste into issues. The scheme and the path say nothing about which
    /// service revokes it, and userinfo is the one part of a URL that can be a credential, so a
    /// record built by naming the endpoint would carry a second secret out of the same block that
    /// carried the first.
    #[test]
    fn the_host_a_token_would_be_ended_at_carries_no_other_part_of_the_endpoint() {
        for (stated, host) in [
            ("https://gateway.invalid/v1", "gateway.invalid"),
            ("http://localhost:11434/v1", "localhost:11434"),
            (
                "https://sk-live-secret@gateway.invalid/v1",
                "gateway.invalid",
            ),
            (
                "https://user:sk-live-secret@gateway.invalid",
                "gateway.invalid",
            ),
        ] {
            let provider = one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "{stated}"}}}}}}}}"#
            ));
            assert_eq!(provider.host(), host, "the host read from {stated}");
        }
    }

    /// A variable is preferred to a value in the file, so that naming one does not have the value
    /// read out from under it by an `apiKey` left behind.
    #[test]
    fn a_named_variable_holds_the_token_before_the_file_does() {
        let provider = one(r#"{"provider": {"gw": {
                "env": ["ABSENT_ONE", "PRESENT_ONE"],
                "options": {"baseURL": "https://example.invalid/v1", "apiKey": "in-the-file"}
            }}}"#);
        let credential = provider.credential(|name| match name {
            "PRESENT_ONE" => Some("from-the-environment".to_string()),
            _ => None,
        });
        assert_eq!(token(&credential), Some("from-the-environment"));
    }

    /// BACKEND-16: a variable the block names is read first, a stored key before a value written
    /// into the block, and the place each was found is what is reported, never the value.
    #[test]
    fn a_stored_key_is_read_after_a_variable_and_before_the_file() {
        let mut provider = one(r#"{"provider": {"gw": {
                "env": ["PRESENT_ONE"],
                "options": {"baseURL": "https://example.invalid/v1", "apiKey": "in-the-file"}
            }}}"#);
        provider.stored_key = Some(Secret::new("stored-placeholder"));
        let exported = |name: &str| (name == "PRESENT_ONE").then(|| "from-the-environment".into());

        let (credential, source) = provider.credential_and_source(exported);
        assert_eq!(token(&credential), Some("from-the-environment"));
        assert_eq!(source, Some(Source::Variable));

        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("stored-placeholder"));
        assert_eq!(source, Some(Source::Stored));

        provider.stored_key = None;
        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("in-the-file"));
        assert_eq!(source, Some(Source::File));
    }

    /// BACKEND-16: a block naming nowhere for a token wants none until a key is stored for its id,
    /// which is somebody saying it does.
    #[test]
    fn a_stored_key_is_sent_to_a_block_naming_no_credential() {
        let mut provider = one(r#"{"provider": {"ollama": {
                "options": {"baseURL": "http://localhost:11434/v1"}
            }}}"#);
        provider.stored_key = Some(Secret::new("stored-placeholder"));
        assert_eq!(
            token(&provider.credential(|_| None)),
            Some("stored-placeholder")
        );
    }

    /// A scratch directory holding `key.txt` with `text`, for the key file tests.
    fn a_key_file(name: &str, text: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let directory = crate::testutil::scratch_dir(&format!("provider-key-file-{name}"));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let file = directory.join("key.txt");
        std::fs::write(&file, text).expect("a file");
        (directory, file)
    }

    /// A gateway block naming the sources given, so a test varies the sources and nothing else.
    fn gateway_with(env: &[&str], key_file: Option<&str>, api_key: Option<&str>) -> Provider {
        let mut options = serde_json::json!({"baseURL": "https://example.invalid/v1"});
        if let Some(path) = key_file {
            options["keyFile"] = path.into();
        }
        if let Some(key) = api_key {
            options["apiKey"] = key.into();
        }
        one(&serde_json::json!({"provider": {"gw": {"env": env, "options": options}}}).to_string())
    }

    /// BACKEND-16: a variable, then a stored key, then the file `options.keyFile` names, then
    /// `options.apiKey`, and the place each was found is what is reported. The block holds all four
    /// with a different token in each, so a token tells which source was read. The regressions it
    /// rejects are any other order of the four: a key file read before a stored key, an `apiKey`
    /// read before a key file, and a variable that a file outranks.
    #[test]
    fn the_four_sources_of_a_gateway_token_are_read_in_order() {
        let (directory, file) = a_key_file("order", "from-the-key-file\n");
        let mut provider = gateway_with(&["PRESENT_ONE"], file.to_str(), Some("from-the-api-key"));
        provider.stored_key = Some(Secret::new("from-the-stored-key"));
        let exported =
            |name: &str| (name == "PRESENT_ONE").then(|| "from-the-variable".to_string());

        let (credential, source) = provider.credential_and_source(exported);
        assert_eq!(token(&credential), Some("from-the-variable"));
        assert_eq!(source, Some(Source::Variable));

        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("from-the-stored-key"));
        assert_eq!(source, Some(Source::Stored));

        provider.stored_key = None;
        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("from-the-key-file"));
        assert_eq!(source, Some(Source::KeyFile));

        provider.key_file = None;
        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("from-the-api-key"));
        assert_eq!(source, Some(Source::File));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A variable the block names is read before the file it names, so a key exported for one
    /// session outranks a file left in the settings, and a variable that holds nothing lets the file
    /// answer. The regression it rejects is reading the file first.
    #[test]
    fn a_named_variable_holds_the_token_before_a_key_file_does() {
        let (directory, file) = a_key_file("variable", "from-the-key-file\n");
        let provider = gateway_with(&["PRESENT_ONE"], file.to_str(), None);
        let exported =
            |name: &str| (name == "PRESENT_ONE").then(|| "from-the-variable".to_string());
        assert_eq!(
            token(&provider.credential(exported)),
            Some("from-the-variable")
        );
        assert_eq!(
            token(&provider.credential(|_| Some("  ".to_string()))),
            Some("from-the-key-file")
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The file a block names is read before a token written into the same block, since a stale
    /// `apiKey` left behind is what naming a file replaces. The regression it rejects is reading
    /// `apiKey` first, which would send the stale token.
    #[test]
    fn a_key_file_is_read_before_a_token_written_into_the_block() {
        let (directory, file) = a_key_file("before-api-key", "from-the-key-file\n");
        let provider = gateway_with(&[], file.to_str(), Some("from-the-api-key"));
        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("from-the-key-file"));
        assert_eq!(source, Some(Source::KeyFile));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The file is read when a credential is asked for, so a file replaced in an open session is the
    /// one the next request reads. The regression it rejects is reading the file once, when the
    /// block is parsed or first used, which sends a key the person has since replaced.
    #[test]
    fn a_key_file_is_read_again_when_a_request_needs_it() {
        let (directory, file) = a_key_file("replaced", "the-first-key\n");
        let provider = gateway_with(&[], file.to_str(), None);
        assert_eq!(token(&provider.credential(|_| None)), Some("the-first-key"));
        std::fs::write(&file, "the-second-key\n").expect("a file");
        assert_eq!(
            token(&provider.credential(|_| None)),
            Some("the-second-key")
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A block that names a file has said where its credential lives, so a file that gives no key is
    /// a key that is missing: nothing else stands in, `options.apiKey` included, and the block is not
    /// read as the person saying the gateway wants none. A variable or a stored key that gives a
    /// token still wins, and the file is then not looked at. The regressions it rejects are falling
    /// through to `apiKey`, which sends a stale token, and reading the block as naming no
    /// credential, which sends the request with none.
    #[test]
    fn a_key_file_that_gives_no_key_is_refused_and_no_other_source_stands_in() {
        let (directory, file) = a_key_file("unusable", "");
        let long = "k".repeat(4097);
        for (contents, fault) in [
            (None, KeyFileFault::Unreadable),
            (Some("\n"), KeyFileFault::Empty),
            (Some("two words"), KeyFileFault::NotAKey),
            (Some(long.as_str()), KeyFileFault::TooLarge),
        ] {
            match contents {
                Some(text) => std::fs::write(&file, text).expect("a file"),
                None => std::fs::remove_file(&file).expect("a file to remove"),
            }
            for api_key in [Some("stale-api-key"), None] {
                let provider = gateway_with(&[], file.to_str(), api_key);
                assert!(provider.names_a_credential());
                let (credential, source) = provider.credential_and_source(|_| None);
                assert!(
                    matches!(credential, Credential::KeyFileUnusable(found) if found == fault),
                    "{fault:?} with {api_key:?}: {credential:?}"
                );
                assert_eq!(source, None);
                assert_eq!(token(&credential), None);
            }
            // A variable that holds a token is read first, so the file is not looked at.
            let provider = gateway_with(&["PRESENT_ONE"], file.to_str(), Some("stale-api-key"));
            let exported = |name: &str| (name == "PRESENT_ONE").then(|| "from-the-variable".into());
            assert_eq!(
                token(&provider.credential(exported)),
                Some("from-the-variable")
            );
        }
        // A directory is not a regular file.
        let provider = gateway_with(&[], directory.to_str(), None);
        assert!(matches!(
            provider.credential(|_| None),
            Credential::KeyFileUnusable(KeyFileFault::Unreadable)
        ));
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A value that is not an absolute path names a credential that cannot be used. It is refused
    /// and is neither read as not written, which would send no credential, nor read relative to the
    /// directory the program started in: `Cargo.toml` is a file there in this test, and reading it
    /// would report text that is not a key instead of a path that is not absolute.
    #[test]
    fn a_key_file_that_is_not_an_absolute_path_names_a_credential_that_cannot_be_used() {
        for written in ["~/key.txt", "key.txt", "./key.txt", "Cargo.toml"] {
            let provider = gateway_with(&[], Some(written), None);
            assert!(provider.names_a_credential(), "{written}");
            assert!(
                matches!(
                    provider.credential(|_| None),
                    Credential::KeyFileUnusable(KeyFileFault::NotAbsolute)
                ),
                "{written}"
            );
        }
    }

    /// BACKEND-16: a whole-value `{file:path}` in `options.apiKey` is the file `options.keyFile`
    /// names. It is read when a request needs the token, and a file that gives no key is not
    /// replaced by a literal `apiKey`. An implementation that stored the braces as the token would
    /// send them, and one that fell through to a literal would send the stale key.
    #[test]
    fn a_file_reference_in_api_key_is_read_as_the_key_file() {
        let (directory, file) = a_key_file("api-key-file", "from-the-braces\n");
        let written = format!("{{file:{}}}", file.display());
        let provider = gateway_with(&[], None, Some(&written));
        assert!(provider.api_key.is_none());
        assert!(provider.key_file.is_some());
        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("from-the-braces"));
        assert_eq!(source, Some(Source::KeyFile));

        std::fs::write(&file, "\n").expect("a file");
        let empty = gateway_with(&[], None, Some(&written));
        assert!(matches!(
            empty.credential(|_| None),
            Credential::KeyFileUnusable(KeyFileFault::Empty)
        ));

        std::fs::write(&file, "the-replaced-key\n").expect("a file");
        assert_eq!(
            token(&provider.credential(|_| None)),
            Some("the-replaced-key")
        );
        // Space around the path is dropped, so the two spellings name one file. The file whose
        // name ends in a space is a different file, and neither spelling reads it.
        let padded = format!("{{file:{} }}", file.display());
        let same = gateway_with(&[], None, Some(&padded));
        assert_eq!(
            token(&same.credential(|_| None)),
            Some("the-replaced-key"),
            "space after the path named a different file"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// BACKEND-16: `{file:~/...}` expands the profile directory (`HOME`, then `USERPROFILE` on
    /// Windows). `options.keyFile` of `~/key` is still refused and is not expanded. No profile
    /// variable, a relative path and `~user` are not absolute, and the refusal carries neither the
    /// path nor a byte of a file.
    #[test]
    fn a_file_reference_expands_home_and_a_key_file_setting_does_not() {
        let home = crate::testutil::scratch_dir("provider-file-home");
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a directory");
        std::fs::write(home.join("key.txt"), "from-the-home-file\n").expect("a file");
        let with_home = |name: &str| (name == "HOME").then(|| home.display().to_string());
        let brace = |path: &str| {
            let api_key = format!("{{file:{path}}}");
            one(&serde_json::json!({"provider": {"gw": {"options": {
                "baseURL": "https://example.invalid/v1",
                "apiKey": api_key
            }}}})
            .to_string())
        };
        // The braces stay on the block. Expansion happens when the credential is read, through the
        // lookup a request uses, so a profile directory named later is the one that is read.
        let expanded = brace("~/key.txt");
        assert_eq!(
            token(&expanded.credential(with_home)),
            Some("from-the-home-file")
        );
        let setting = gateway_with(&[], Some("~/key.txt"), None);
        assert!(matches!(
            setting.credential(|_| None),
            Credential::KeyFileUnusable(KeyFileFault::NotAbsolute)
        ));
        // The same braces in options.keyFile are the path as written. They are not expanded and
        // not read as a file.
        for written in ["{file:~/key.txt}", "{file:/tmp/a-key}"] {
            let braced = gateway_with(&[], Some(written), None);
            assert!(
                matches!(
                    braced.credential(with_home),
                    Credential::KeyFileUnusable(KeyFileFault::NotAbsolute)
                ),
                "{written}"
            );
        }
        for (written, provider) in [
            ("{file:~/absent.txt}", brace("~/absent.txt")),
            ("{file:~other/key.txt}", brace("~other/key.txt")),
            ("{file:key.txt}", brace("key.txt")),
        ] {
            let (credential, _) = provider.credential_and_source(|_| None::<String>);
            assert!(
                matches!(
                    credential,
                    Credential::KeyFileUnusable(KeyFileFault::NotAbsolute)
                ),
                "{written}: {credential:?}"
            );
            let said = format!("{credential:?}");
            assert!(
                !said.contains("absent") && !said.contains("other") && !said.contains("key.txt"),
                "{said}"
            );
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// PATH-002: a profile directory that is not text is refused as that, not as a path that is
    /// not absolute. The text U+FFFD makes of the same bytes is a directory, and it is not sent
    /// in place of the bytes.
    #[cfg(unix)]
    #[test]
    fn a_profile_directory_that_is_not_text_is_refused_apart_from_its_lookalike() {
        use std::os::unix::ffi::OsStringExt as _;
        let bytes = vec![0x66, 0xff, 0x6f];
        let not_text = |name: &str| {
            if name == "HOME" {
                Err(std::env::VarError::NotUnicode(
                    std::ffi::OsString::from_vec(bytes.clone()),
                ))
            } else {
                Err(std::env::VarError::NotPresent)
            }
        };
        let provider = one(r#"{"provider": {"gw": {"options": {
                "baseURL": "https://example.invalid/v1",
                "apiKey": "{file:~/key.txt}"
            }}}}"#);
        assert!(matches!(
            provider.credential_reading(not_text),
            Credential::KeyFileUnusable(KeyFileFault::NotText)
        ));
        let lookalike = |name: &str| {
            (name == "HOME")
                .then(|| "f\u{fffd}o".to_string())
                .ok_or(std::env::VarError::NotPresent)
        };
        assert!(
            !matches!(
                provider.credential_reading(lookalike),
                Credential::KeyFileUnusable(KeyFileFault::NotText)
            ),
            "the lossy rendering was refused as bytes that are not text"
        );
    }

    /// PATH-002: the first profile variable that is set decides. A `HOME` that is not text is
    /// refused, and a later text `USERPROFILE` is not the directory `~` expands to. An empty
    /// `HOME` names nothing, so the later variable is the directory.
    #[test]
    fn the_first_profile_variable_that_is_set_decides() {
        let names = ["HOME", "USERPROFILE"];
        let not_text = |name: &str| match name {
            "HOME" => Err(std::env::VarError::NotUnicode(std::ffi::OsString::from(
                "not-text",
            ))),
            "USERPROFILE" => Ok("C:/Users/later".to_string()),
            _ => Err(std::env::VarError::NotPresent),
        };
        assert!(matches!(
            profile_directory(&names, not_text),
            Err(KeyFileFault::NotText)
        ));
        let empty = |name: &str| match name {
            "HOME" => Ok(String::new()),
            "USERPROFILE" => Ok("C:/Users/later".to_string()),
            _ => Err(std::env::VarError::NotPresent),
        };
        assert_eq!(
            profile_directory(&names, empty).ok().flatten(),
            Some(std::path::PathBuf::from("C:/Users/later"))
        );
    }

    /// BACKEND-16: a whole-value `{env:NAME}` in `options.apiKey` names that variable. The braces
    /// are not stored as the token, and the variable is read when a request needs it.
    #[test]
    fn an_env_reference_in_api_key_is_read_from_the_environment() {
        let provider = gateway_with(&["FIRST"], None, Some("{env:GW_TOKEN}"));
        assert!(provider.api_key.is_none());
        assert_eq!(provider.env, ["FIRST", "GW_TOKEN"]);
        let exported = |name: &str| (name == "GW_TOKEN").then(|| "from-the-variable".to_string());
        let (credential, source) = provider.credential_and_source(exported);
        assert_eq!(token(&credential), Some("from-the-variable"));
        assert_eq!(source, Some(Source::Variable));
        assert!(matches!(provider.credential(|_| None), Credential::Absent));
        assert!(!format!("{provider:?}").contains("{env:GW_TOKEN}"));

        // The variable is read before the file, so a block that writes both still names it.
        let both = gateway_with(&[], Some("/tmp/a-key"), Some("{env:GW_TOKEN}"));
        assert_eq!(both.env, ["GW_TOKEN"]);
        assert!(both.key_file.is_some());
        assert_eq!(token(&both.credential(exported)), Some("from-the-variable"));
    }

    /// BACKEND-80: a whole-value `{env:NAME}` in `baseURL` is read when a URL is asked for. An
    /// unset variable and a value that is not `http` or `https` give no URL.
    #[test]
    fn an_env_reference_in_base_url_is_read_when_a_url_is_asked_for() {
        let provider =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "{env:GATEWAY_HOST}"}}}}"#);
        assert_eq!(provider.base_url, "{env:GATEWAY_HOST}");
        let host = |name: &str| {
            (name == "GATEWAY_HOST").then(|| "https://gateway.example.invalid/v1".to_string())
        };
        assert_eq!(
            provider.endpoint(host).as_deref(),
            Ok("https://gateway.example.invalid/v1")
        );
        assert!(provider.endpoint(|_| None).is_err());
        assert!(
            provider
                .endpoint(|_| Some("not-a-url".to_string()))
                .is_err()
        );
        assert!(
            provider
                .endpoint(|_| Some("https://host:abc/v1".to_string()))
                .is_err()
        );
        let said = format!("{:?}", provider.endpoint(|_| Some("not-a-url".to_string())));
        assert!(
            !said.contains("not-a-url") && !said.contains("GATEWAY_HOST"),
            "{said}"
        );
        assert!(provider.chat_completions_url_in(|_| None).is_err());
        assert!(provider.completion_url_in(|_| None).is_err());
        assert!(provider.images_generations_url_in(|_| None).is_err());
        assert!(provider.models_url().is_empty() || std::env::var("GATEWAY_HOST").is_ok());
        assert_eq!(provider.host(), "");
        assert_eq!(provider.host_in(host), "gateway.example.invalid");
        assert!(provider.host_in(|_| None).is_empty());

        // A literal whose scheme is not lowercase still loads, and `reached_at` already treats it
        // as OpenAI's API. The same check has to accept it here, or no request is sent.
        let loud = one(
            r#"{"provider": {"openai": {"options": {"baseURL": "HTTPS://API.OpenAI.com.:443/v1/"}}}}"#,
        );
        assert_eq!(
            loud.endpoint(|_| None).as_deref(),
            Ok("HTTPS://API.OpenAI.com.:443/v1")
        );
    }

    /// BACKEND-16: `options.keyFile` that holds `{env:` or `{file:` inside a longer value is still
    /// a named credential. The request is refused, and a literal `apiKey` is not sent in its place.
    #[test]
    fn a_key_file_holding_a_substitution_still_names_a_credential() {
        let provider = gateway_with(&[], Some("{env:HOME}/key"), Some("stale-api-key"));
        assert!(provider.names_a_credential());
        assert!(provider.key_file.is_some());
        assert!(matches!(
            provider.credential(|_| None),
            Credential::KeyFileUnusable(_)
        ));
        assert!(!format!("{provider:?}").contains("stale-api-key"));
        // Both written: the file stays the credential, and the braces in apiKey are a refusal
        // rather than a second token. Without the fault arm this value is stored as the key.
        let beside = gateway_with(&[], Some("/tmp/a-key"), Some("Bearer {env:SECRET_TOKEN}"));
        assert!(beside.key_file.is_some());
        assert!(beside.api_key.is_none());
        assert!(
            beside
                .value_faults
                .contains(&(ValueField::ApiKey, ValueFault::Substitution))
        );
        assert!(!format!("{beside:?}").contains("SECRET_TOKEN"));
        assert!(!format!("{beside:?}").contains("Bearer"));
    }

    /// BACKEND-80: `{env:` or `{file:` inside a longer `apiKey` or `baseURL` is refused when the
    /// block is read. The value is in no fault and in nothing the block prints. The other fields
    /// of the block stay.
    #[test]
    fn a_substitution_inside_a_longer_value_is_refused_and_never_printed() {
        let text = r#"{"provider": {"gw": {"options": {
            "baseURL": "https://example.invalid/v1",
            "apiKey": "Bearer {env:SECRET_TOKEN}",
            "headers": {"X-Tenant": "kept"}
        }}}}"#;
        let provider = one(text);
        assert!(provider.api_key.is_none());
        assert!(provider.key_file.is_none());
        assert!(
            provider
                .value_faults
                .contains(&(ValueField::ApiKey, ValueFault::Substitution))
        );
        assert_eq!(provider.base_url, "https://example.invalid/v1");
        assert!(provider.headers.iter().any(|held| held.name == "x-tenant"));
        let root: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(text).expect("json");
        let said = format!("{:?} {:?}", provider, Provider::value_faults(&root));
        assert!(
            !said.contains("SECRET_TOKEN") && !said.contains("Bearer"),
            "{said}"
        );

        let host = r#"{"provider": {"gone": {"options": {"baseURL": "https://{env:SECRET_HOST}/v1", "apiKey": "literal"}}}}"#;
        assert!(
            Provider::all(&serde_json::from_str(host).expect("json")).is_empty(),
            "a refused baseURL still named a host"
        );
        let faults = Provider::value_faults(&serde_json::from_str(host).expect("json"));
        assert!(
            faults
                .iter()
                .any(|(_, field, _)| *field == ValueField::BaseUrl)
        );
        assert!(!format!("{faults:?}").contains("SECRET_HOST"));

        let model = r#"{"provider": {"gw": {"options": {"baseURL": "https://example.invalid/v1"}, "models": {"gpt-{env:SECRET_MODEL}": {}}}}}"#;
        let parsed = one(model);
        assert!(parsed.models.is_empty());
        assert!(
            parsed
                .value_faults
                .contains(&(ValueField::Model, ValueFault::Substitution))
        );
        assert!(!format!("{parsed:?}").contains("SECRET_MODEL"));

        let settings = crate::Settings::parse(r#"{"model": "gpt-{env:SECRET_MODEL}"}"#);
        assert!(settings.model().is_none());
        assert_eq!(settings.model_fault(), Some(ValueFault::Substitution));
        assert!(!format!("{settings:?}").contains("SECRET_MODEL"));

        // `{env:}`, `{file:}`, two references and a nested reference are the same refusal.
        for written in ["{env:}", "{file:}", "{env:A}{env:B}", "{env:{NESTED}}"] {
            let text = format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1", "apiKey": {written:?}}}}}}}}}"#
            );
            let provider = one(&text);
            assert!(
                provider
                    .value_faults
                    .contains(&(ValueField::ApiKey, ValueFault::Substitution)),
                "{written}"
            );
            assert!(provider.api_key.is_none(), "{written}");
            let root: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(&text).expect("json");
            assert!(
                !format!("{:?} {:?}", provider, Provider::value_faults(&root)).contains(written),
                "{written}"
            );

            let host =
                format!(r#"{{"provider": {{"gone": {{"options": {{"baseURL": {written:?}}}}}}}}}"#);
            assert!(
                Provider::all(&serde_json::from_str(&host).expect("json")).is_empty(),
                "{written}"
            );
            let faults = Provider::value_faults(&serde_json::from_str(&host).expect("json"));
            assert!(
                faults
                    .iter()
                    .any(|(_, field, _)| *field == ValueField::BaseUrl),
                "{written}"
            );

            let model = format!(
                r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1"}}, "models": {{{written:?}: {{}}}}}}}}}}"#
            );
            let parsed = one(&model);
            assert!(parsed.models.is_empty(), "{written}");
            assert!(
                parsed
                    .value_faults
                    .contains(&(ValueField::Model, ValueFault::Substitution)),
                "{written}"
            );
        }
    }

    /// BACKEND-80: a whole-value `{file:path}` is a key file in `apiKey` and a refusal in a host or
    /// a model. Either of those would otherwise keep the braces.
    #[test]
    fn a_whole_value_file_reference_is_a_key_file_and_a_refused_host_or_model() {
        let file = "{file:/x}";
        let as_key = one(&format!(
            r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1", "apiKey": {file:?}}}}}}}}}"#
        ));
        assert!(as_key.key_file.is_some());
        assert!(as_key.api_key.is_none());
        assert!(
            !as_key
                .value_faults
                .iter()
                .any(|(field, _)| *field == ValueField::ApiKey)
        );
        let as_key_text = format!(
            r#"{{"provider": {{"gone": {{"options": {{"baseURL": "https://{{env:H}}/v1", "apiKey": {file:?}}}}}}}}}"#
        );
        let faults = Provider::value_faults(&serde_json::from_str(&as_key_text).expect("json"));
        assert!(
            faults
                .iter()
                .all(|(_, field, _)| *field != ValueField::ApiKey),
            "a key file was reported as a refused key: {faults:?}"
        );
        assert!(
            faults
                .iter()
                .any(|(_, field, _)| *field == ValueField::BaseUrl),
            "{faults:?}"
        );
        let as_host =
            format!(r#"{{"provider": {{"gone": {{"options": {{"baseURL": {file:?}}}}}}}}}"#);
        assert!(Provider::all(&serde_json::from_str(&as_host).expect("json")).is_empty());
        assert!(
            Provider::value_faults(&serde_json::from_str(&as_host).expect("json"))
                .iter()
                .any(|(_, field, fault)| {
                    *field == ValueField::BaseUrl && *fault == ValueFault::Whole
                })
        );
        let as_model = format!(
            r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1"}}, "models": {{{file:?}: {{}}}}}}}}}}"#
        );
        let parsed = one(&as_model);
        assert!(parsed.models.is_empty());
        assert!(
            parsed
                .value_faults
                .contains(&(ValueField::Model, ValueFault::Whole))
        );
        let as_settings = crate::Settings::parse(&format!(r#"{{"model": {file:?}}}"#));
        assert!(as_settings.model().is_none());
        assert_eq!(as_settings.model_fault(), Some(ValueFault::Whole));
    }

    /// A blank value, and one that is not a string, are read as not written, as a blank `apiKey` is,
    /// so a placeholder left in a file does not turn a gateway that wants no key into one that
    /// refuses every request.
    #[test]
    fn a_blank_key_file_setting_is_read_as_not_written() {
        for written in ["   ", ""] {
            let provider = gateway_with(&[], Some(written), None);
            assert!(provider.key_file.is_none(), "{written:?}");
            assert!(matches!(
                provider.credential(|_| None),
                Credential::NotNeeded
            ));
        }
        let provider = one(r#"{"provider": {"gw": {"options": {
                "baseURL": "https://example.invalid/v1", "keyFile": 7
            }}}}"#);
        assert!(provider.key_file.is_none());
        assert!(matches!(
            provider.credential(|_| None),
            Credential::NotNeeded
        ));
    }

    /// BACKEND-80: a model listed under a provider is sent as written, so a whole-value `{env:NAME}`
    /// there would leave as the braces. A host and the top-level `model` still resolve that form.
    #[test]
    fn an_env_reference_as_a_listed_model_is_refused() {
        let named = "{env:MODEL}";
        let as_model = format!(
            r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1"}}, "models": {{{named:?}: {{}}}}}}}}}}"#
        );
        let parsed = one(&as_model);
        assert!(parsed.models.is_empty(), "{named}");
        assert!(
            parsed
                .value_faults
                .contains(&(ValueField::Model, ValueFault::Whole)),
            "{named}"
        );
        let faults = Provider::value_faults(&serde_json::from_str(&as_model).expect("json"));
        assert!(
            faults
                .iter()
                .any(|(_, field, fault)| *field == ValueField::Model && *fault == ValueFault::Whole),
            "{named}: {faults:?}"
        );
        let sent = format!(
            r#"{{"provider": {{"gw": {{"options": {{"baseURL": "https://example.invalid/v1"}}, "models": {{"kept": {{"id": {named:?}}}}}}}}}}}"#
        );
        let parsed = one(&sent);
        assert!(parsed.models.is_empty(), "sent id");
        assert!(
            Provider::value_faults(&serde_json::from_str(&sent).expect("json"))
                .iter()
                .any(|(_, field, fault)| *field == ValueField::Model && *fault == ValueFault::Whole)
        );
    }

    /// A block naming a key file names a credential, so a header named for the credential is refused
    /// as it is where a variable or an `apiKey` is named, and one that is not the credential's name
    /// is kept. The regression it rejects is a block whose file is not counted, which would send two
    /// credentials on one request.
    #[test]
    fn a_block_naming_a_key_file_refuses_the_header_its_credential_goes_in() {
        let block = |options: &str| {
            one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{
                    "baseURL": "https://example.invalid/v1", {options}
                    "headers": {{"Authorization": "Bearer mine", "X-Tenant": "team-7"}}
                }}}}}}}}"#
            ))
        };
        let named = block(r#""keyFile": "/a/key.txt","#);
        assert!(
            named
                .headers_refused
                .iter()
                .any(|(name, fault)| name == "Authorization" && *fault == HeaderFault::Reserved),
            "{:?}",
            named.headers_refused
        );
        assert!(named.headers.iter().any(|held| held.name == "x-tenant"));
        let unnamed = block("");
        assert!(unnamed.headers_refused.is_empty());
    }

    /// Nothing a block prints carries the path it names or a token read from it: the setting is a
    /// string the person wrote, and one pasted into the wrong field is the key itself.
    #[test]
    fn printing_a_block_does_not_print_the_key_file_it_names_or_the_key_in_it() {
        let (directory, file) = a_key_file("printing-marker-31c7", "placeholder-printed-key\n");
        let provider = gateway_with(&[], file.to_str(), None);
        let (credential, _) = provider.credential_and_source(|_| None);
        let missing = gateway_with(&[], Some("/no/such/marker-9d2e/key.txt"), None);
        let (unusable, _) = missing.credential_and_source(|_| None);
        for printed in [
            format!("{provider:?}"),
            format!("{credential:?}"),
            format!("{missing:?}"),
            format!("{unusable:?}"),
        ] {
            for held in ["marker-31c7", "marker-9d2e", "placeholder-printed-key"] {
                assert!(!printed.contains(held), "{held} is in: {printed}");
            }
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// Supported because it is opencode's field. A copied block that authenticates this way has to
    /// keep working, whatever this file recommends instead.
    #[test]
    fn a_token_written_into_the_file_is_still_read() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1", "apiKey": "in-the-file"}
            }}}"#);
        assert_eq!(token(&provider.credential(|_| None)), Some("in-the-file"));
    }

    /// A block reaches a person's screen whenever a diagnostic prints one or an assertion about
    /// one fails, and a token somebody wrote into their settings file is a live credential. It
    /// went out in plain text while this field was a `String`, since the derived `Debug` prints
    /// whatever a field holds.
    #[test]
    fn printing_a_block_does_not_print_the_token_written_into_it() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {"baseURL": "https://example.invalid/v1", "apiKey": "in-the-file"}
            }}}"#);

        let printed = format!("{provider:?}");

        assert!(
            !printed.contains("in-the-file"),
            "the token is in what was printed: {printed}"
        );
        assert!(
            printed.contains("<redacted>"),
            "the field is not there at all, so nothing says a token was withheld: {printed}"
        );
    }

    /// A request this configuration cannot sign is reported rather than sent unauthenticated.
    #[test]
    fn a_provider_with_nothing_holding_a_token_has_none() {
        let provider = one(r#"{"provider": {"gw": {
                "env": ["ABSENT_ONE"],
                "options": {"baseURL": "https://example.invalid/v1"}
            }}}"#);
        assert!(matches!(provider.credential(|_| None), Credential::Absent));
        assert!(matches!(
            provider.credential(|_| Some("   ".to_string())),
            Credential::Absent
        ));
    }

    /// The block a local Ollama is configured with in the tool this shape is borrowed from: an
    /// endpoint and nothing else. Read as a token that is missing, every caller refuses a gateway
    /// that wants no token, and the copied block reaches the model picker and then cannot answer.
    ///
    /// Distinct from the case above, which names a variable and is still refused: a block saying
    /// where a credential lives and finding nothing there is a stale or missing token.
    #[test]
    fn a_provider_naming_no_credential_needs_none() {
        let provider = one(r#"{"provider": {"ollama": {
                "name": "Ollama (local)",
                "options": {"baseURL": "http://localhost:11434/v1"}
            }}}"#);
        assert!(matches!(
            provider.credential(|_| None),
            Credential::NotNeeded
        ));
        // Nothing is named, so nothing in the environment is consulted to decide it either.
        assert!(matches!(
            provider.credential(|_| Some("in-the-environment".to_string())),
            Credential::NotNeeded
        ));
    }

    /// BACKEND-16: a block of a known id that states no endpoint is reached at the host compiled in
    /// for it, which refuses a request with no key, so naming no credential there is one missing. A
    /// block stating its own endpoint under the same id keeps the rule, and a stored key is a key.
    #[test]
    fn a_known_id_at_its_compiled_in_host_naming_no_credential_is_missing_one() {
        for id in ["openai", "openrouter", "anthropic"] {
            let bare = one(&format!(r#"{{"provider": {{"{id}": {{}}}}}}"#));
            assert!(
                matches!(bare.credential(|_| None), Credential::Absent),
                "{id}: a block naming no credential at the compiled-in host was read as needing none"
            );
            let mut stored = bare;
            stored.stored_key = Some(Secret::new("stored-placeholder"));
            assert_eq!(
                token(&stored.credential(|_| None)),
                Some("stored-placeholder"),
                "{id}"
            );
        }
        // A header carrying the credential is how that block authenticates.
        let by_header = one(r#"{"provider": {"openai": {
                "options": {"headers": {"Authorization": "Bearer a-placeholder"}}
            }}}"#);
        assert!(matches!(
            by_header.credential(|_| None),
            Credential::NotNeeded
        ));
        // An anthropic block written before this rule with its own bearer header keeps working.
        let bearer = one(r#"{"provider": {"anthropic": {
                "options": {"headers": {"Authorization": "Bearer a-placeholder"}}
            }}}"#);
        assert!(matches!(bearer.credential(|_| None), Credential::NotNeeded));
        let local = one(r#"{"provider": {"openai": {
                "options": {"baseURL": "http://localhost:8080/v1"}
            }}}"#);
        assert!(matches!(local.credential(|_| None), Credential::NotNeeded));
        // Another id at the same host is not a known id.
        let other = one(r#"{"provider": {"mine": {
                "options": {"baseURL": "https://api.openai.com/v1"}
            }}}"#);
        assert!(matches!(other.credential(|_| None), Credential::NotNeeded));
    }

    /// Two gateways are ordinary. The block being a map is what makes a duplicate id
    /// unrepresentable, rather than a rule something has to remember to enforce.
    #[test]
    fn more_than_one_provider_may_be_configured() {
        let all = parsed(
            r#"{"provider": {
                "openrouter": {"options": {"baseURL": "https://openrouter.ai/api/v1"}},
                "together": {"options": {"baseURL": "https://api.together.xyz/v1"}}
            }}"#,
        );
        let ids: Vec<&str> = all.iter().map(|it| it.id.as_str()).collect();
        assert_eq!(ids, ["openrouter", "together"]);
    }

    /// Where the block said nothing friendlier, the id is what a picker row names it by, except for
    /// an id with a brand name ([`known_name`]).
    #[test]
    fn a_provider_with_no_name_is_shown_by_its_id() {
        let provider =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "https://e.invalid/v1"}}}}"#);
        assert_eq!(provider.display_name(), "gw");
        let branded = one(
            r#"{"provider": {"openrouter": {"options": {"baseURL": "https://e.invalid/v1"}}}}"#,
        );
        assert_eq!(branded.display_name(), "OpenRouter");
    }

    /// A provider that turns nothing on is still a provider, and "no models configured" is a better
    /// thing to report than a guessed roster. A gateway's is too large and too fluid to enumerate.
    #[test]
    fn a_provider_may_offer_no_models() {
        let provider =
            one(r#"{"provider": {"gw": {"options": {"baseURL": "https://e.invalid/v1"}}}}"#);
        assert!(provider.models.is_empty());
        assert!(!provider.offers("anything"));
    }

    /// Every failure reads as absence, on the same footing as the `env` block: a half-typed
    /// settings file must not stop a session.
    #[test]
    fn a_malformed_provider_block_configures_nothing() {
        for text in [
            r#"{}"#,
            r#"{"provider": {}}"#,
            r#"{"provider": "not a block"}"#,
            r#"{"provider": []}"#,
            r#"{"provider": {"gw": "not a block"}}"#,
            r#"{"provider": {"gw": []}}"#,
            r#"{"providers": {"gw": {"options": {"baseURL": "https://e.invalid/v1"}}}}"#,
        ] {
            assert!(parsed(text).is_empty(), "{text:?} configured something");
        }
    }

    /// The case the block exists for: a gateway that routes on a header of its own. Both spellings
    /// of one name are asserted, because a reading that kept the name as written would send two
    /// headers where the person wrote one.
    #[test]
    fn a_header_a_block_asked_for_is_read() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"X-Tenant-Id": "team-7", "x-route": "eu"}
                }
            }}}"#);
        let mut seen: Vec<(String, String)> = provider
            .request_headers(|_| None)
            .into_iter()
            .map(|(name, value)| (name, value.expose().to_string()))
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [
                ("x-route".to_string(), "eu".to_string()),
                ("x-tenant-id".to_string(), "team-7".to_string())
            ]
        );
        assert!(
            provider.headers_refused.is_empty(),
            "a header nobody objected to was refused: {:?}",
            provider.headers_refused
        );
    }

    /// `Request::header` appends, so a name this program already set would go twice and an
    /// intermediary would choose between them. The name is reported as the file wrote it, because
    /// a person looking for the line they typed is looking for their own spelling.
    #[test]
    fn a_header_that_would_change_framing_is_refused() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {
                        "Host": "elsewhere.invalid",
                        "content-length": "3",
                        "Content-Type": "text/plain",
                        "transfer-encoding": "chunked",
                        "connection": "close",
                        "x-route": "eu"
                    }
                }
            }}}"#);
        let kept: Vec<(String, String)> = provider
            .request_headers(|_| None)
            .into_iter()
            .map(|(name, value)| (name, value.expose().to_string()))
            .collect();
        assert_eq!(
            kept,
            [("x-route".to_string(), "eu".to_string())],
            "a reserved name was sent"
        );
        let mut refused: Vec<(String, HeaderFault)> = provider.headers_refused.clone();
        refused.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            refused,
            [
                ("Content-Type".to_string(), HeaderFault::Reserved),
                ("Host".to_string(), HeaderFault::Reserved),
                ("connection".to_string(), HeaderFault::Reserved),
                ("content-length".to_string(), HeaderFault::Reserved),
                ("transfer-encoding".to_string(), HeaderFault::Reserved)
            ],
            "a refused name was not reported as the file wrote it, or was refused for another reason"
        );
    }

    /// One name written twice in two spellings is one header. `Request::header` appends, so
    /// keeping both would send two values and let the service pick, which is not a thing the
    /// person asked for in either line.
    #[test]
    fn one_name_written_twice_sends_one_header() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"x-route": "eu", "X-Route": "us"}
                }
            }}}"#);
        let sent = provider.request_headers(|_| None);
        assert_eq!(sent.len(), 1, "one name produced two headers: {sent:?}");
        assert_eq!(sent[0].0, "x-route");
        assert_eq!(
            provider.headers_refused.len(),
            1,
            "the spelling that lost was not reported: {:?}",
            provider.headers_refused
        );
        assert_eq!(provider.headers_refused[0].1, HeaderFault::Reserved);
    }

    /// Two things authenticating one request is a request nobody can read the authentication of,
    /// and which won would depend on the order headers were attached in. The same name is kept
    /// where the block names no credential, because then nothing else is putting it there.
    #[test]
    fn the_header_a_credential_goes_in_is_refused_only_where_one_is_named() {
        let with_key = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "apiKey": "in-the-file",
                    "headers": {"Authorization": "Bearer another"}
                }
            }}}"#);
        assert!(
            with_key.request_headers(|_| None).is_empty(),
            "a second credential was sent beside the configured one"
        );
        assert_eq!(
            with_key.headers_refused,
            [("Authorization".to_string(), HeaderFault::Reserved)]
        );

        let named_variable = one(r#"{"provider": {"gw": {
                "env": ["GW_KEY"],
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"authorization": "Bearer another"}
                }
            }}}"#);
        assert!(
            named_variable.request_headers(|_| None).is_empty(),
            "a block naming a variable for its token still sent a written authorization"
        );

        let no_credential = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"authorization": "Basic abc"}
                }
            }}}"#);
        let sent = no_credential.request_headers(|_| None);
        assert_eq!(sent.len(), 1, "nothing else was going to set that header");
        assert_eq!(sent[0].0, "authorization");
    }

    /// A block naming no `env` and no `apiKey` still names a credential once a key is stored for
    /// its id, but `Self::one` cannot know that: `stored_key` is filled in later, by
    /// `Config::from_sources`. Left alone, the written `authorization` would reach the request
    /// beside the stored key `credential_header` adds, carrying two credentials on one request.
    /// `reconcile_stored_credential` is what `Config::from_sources` calls to settle this once the
    /// key is known.
    #[test]
    fn a_stored_key_refuses_a_written_authorization_once_it_is_known() {
        let mut provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"authorization": "Bearer another"}
                }
            }}}"#);
        // Before the key is stored, nothing named a credential, so the header was kept.
        assert_eq!(
            provider.request_headers(|_| None).len(),
            1,
            "a block naming no credential yet should still send its own header"
        );
        assert!(provider.headers_refused.is_empty());

        provider.stored_key = Some(Secret::new("stored-placeholder"));
        provider.reconcile_stored_credential();

        assert!(
            provider.request_headers(|_| None).is_empty(),
            "a second credential was sent beside the stored key"
        );
        assert_eq!(
            provider.headers_refused,
            [("authorization".to_string(), HeaderFault::Reserved)]
        );
        let (credential, source) = provider.credential_and_source(|_| None);
        assert_eq!(token(&credential), Some("stored-placeholder"));
        assert_eq!(source, Some(Source::Stored));
    }

    /// Nothing to do where the block already refused the header from `env` or `apiKey`: a second
    /// pass over a name no longer in `headers` must not report it twice.
    #[test]
    fn reconciling_a_stored_key_is_a_no_op_once_a_credential_was_already_named() {
        let mut provider = one(r#"{"provider": {"gw": {
                "env": ["GW_KEY"],
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"authorization": "Bearer another"}
                }
            }}}"#);
        assert_eq!(provider.headers_refused.len(), 1);

        provider.stored_key = Some(Secret::new("stored-placeholder"));
        provider.reconcile_stored_credential();

        assert_eq!(
            provider.headers_refused.len(),
            1,
            "a header already refused was reported a second time: {:?}",
            provider.headers_refused
        );
    }

    /// Vertex AI takes its key in a header of its own, so the name to refuse is that one and not
    /// `authorization`. A gateway that is not Vertex has nothing putting `x-goog-api-key` on a
    /// request, so a block that wants one there gets one.
    #[test]
    fn a_vertex_block_refuses_the_header_its_key_goes_in() {
        let all = vertex(&format!(
            r#"{{"project": "{PLACEHOLDER_PROJECT}", "apiKey": "in-the-file",
                "headers": {{"x-goog-api-key": "another", "authorization": "Bearer another"}}}}"#
        ));
        let provider = &all[0];
        let sent = provider.request_headers(|_| None);
        assert_eq!(
            sent.len(),
            1,
            "the key's own header was sent twice or the other was dropped: {sent:?}"
        );
        assert_eq!(sent[0].0, "authorization");
        assert_eq!(
            provider.headers_refused,
            [(VERTEX_KEY_HEADER.to_string(), HeaderFault::Reserved)]
        );

        let elsewhere = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "apiKey": "in-the-file",
                    "headers": {"x-goog-api-key": "a-value"}
                }
            }}}"#);
        assert_eq!(elsewhere.request_headers(|_| None).len(), 1);
    }

    /// An `anthropic` entry takes its key in `x-api-key`, so that is the name to refuse there and
    /// not `authorization`, which is where every gateway but Vertex and Anthropic takes one.
    #[test]
    fn an_anthropic_block_refuses_the_header_its_key_goes_in() {
        let provider = one(r#"{"provider": {"anthropic": {
                "env": ["ANTHROPIC_API_KEY"],
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"x-api-key": "another", "authorization": "Bearer another"}
                }
            }}}"#);
        let sent = provider.request_headers(|_| None);
        assert_eq!(
            sent.len(),
            1,
            "the key's own header was sent twice or the other was dropped: {sent:?}"
        );
        assert_eq!(sent[0].0, "authorization");
        assert_eq!(
            provider.headers_refused,
            [("x-api-key".to_string(), HeaderFault::Reserved)]
        );
    }

    /// BACKEND-60, BACKEND-61: the reverse of the test above, a model of the same block overridden
    /// off Messages to chat completions. That model's own request signs in `authorization`, so a
    /// block naming it as a header of its own is refused beside `x-api-key`, not sent as the test
    /// above sends it where no listed model moves off the entry's own protocol.
    #[test]
    fn an_anthropic_block_also_refuses_a_header_a_listed_models_own_protocol_fixes() {
        let provider = one(r#"{"provider": {"anthropic": {
                "env": ["ANTHROPIC_API_KEY"],
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"x-api-key": "another", "authorization": "Bearer another"}
                },
                "models": {"compatible": {"npm": "@ai-sdk/openai-compatible"}}
            }}}"#);
        assert!(
            provider.request_headers(|_| None).is_empty(),
            "a header the entry's own or a listed model's own protocol fixes was sent configured"
        );
        let mut refused: Vec<&str> = provider
            .headers_refused
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        refused.sort_unstable();
        assert_eq!(refused, ["authorization", "x-api-key"]);
        assert!(
            provider
                .headers_refused
                .iter()
                .all(|(_, fault)| *fault == HeaderFault::Reserved)
        );
    }

    /// `Provider::fixed_headers` attaches `anthropic-version` to every Messages request before a
    /// configured header is, whatever the block names: a second value under that name would go
    /// out beside the first rather than in place of it, since `Request::header` appends.
    #[test]
    fn an_anthropic_block_refuses_the_version_header_the_api_requires() {
        let provider = one(r#"{"provider": {"anthropic": {
                "env": ["ANTHROPIC_API_KEY"],
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"Anthropic-Version": "2020-01-01"}
                }
            }}}"#);
        assert!(
            provider.request_headers(|_| None).is_empty(),
            "a configured version header was sent beside the one this program sets"
        );
        assert_eq!(
            provider.headers_refused,
            [("Anthropic-Version".to_string(), HeaderFault::Reserved)]
        );

        let elsewhere = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"anthropic-version": "a-value"}
                }
            }}}"#);
        let sent: Vec<(String, String)> = elsewhere
            .request_headers(|_| None)
            .into_iter()
            .map(|(name, value)| (name, value.expose().to_string()))
            .collect();
        assert_eq!(
            sent,
            [("anthropic-version".to_string(), "a-value".to_string())],
            "a name only Messages sets fixed was refused on a gateway that does not set it"
        );
    }

    /// A header a gateway wants is often a second credential, and a block reaches a person's
    /// screen whenever a diagnostic prints one. The value went out in plain text while this field
    /// was a `String`, since the derived `Debug` prints whatever a field holds.
    #[test]
    fn printing_a_block_does_not_print_a_header_value() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"x-second-key": "in-the-file"}
                }
            }}}"#);

        let printed = format!("{provider:?}");

        assert!(
            !printed.contains("in-the-file"),
            "the header value is in what was printed: {printed}"
        );
        assert!(
            printed.contains("x-second-key"),
            "the name is withheld too, so nothing says which header was configured: {printed}"
        );
    }

    /// A value naming a variable is read where a token is read, at the point of use: one read at
    /// startup is stale in a session where somebody exported another. A variable holding nothing
    /// sends no header, because nothing here knows whether the service requires it and the gateway
    /// is the one that can say.
    #[test]
    fn a_header_value_naming_a_variable_is_resolved_at_the_point_of_use() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"x-tenant-id": "{env:GW_TENANT}"}
                }
            }}}"#);
        assert_eq!(
            provider.headers[0].value.expose(),
            "{env:GW_TENANT}",
            "the reference was substituted at load"
        );

        let first = provider.request_headers(|name| match name {
            "GW_TENANT" => Some("team-7".to_string()),
            _ => None,
        });
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1.expose(), "team-7");

        // The same block, a different environment: a value cached at load would answer "team-7".
        let later = provider.request_headers(|_| Some("team-8".to_string()));
        assert_eq!(later[0].1.expose(), "team-8");

        assert!(
            provider.request_headers(|_| None).is_empty(),
            "a variable holding nothing sent the reference as a value"
        );
        assert!(
            provider
                .request_headers(|_| Some("   ".to_string()))
                .is_empty(),
            "a variable holding only spaces sent an empty header"
        );
    }

    /// Nothing here substitutes, so a reference inside a longer value would go out with the braces
    /// still in it and the service would route on the literal text. Refused at load, where the key
    /// that wrote it can be named.
    #[test]
    fn a_reference_inside_a_longer_header_value_is_refused() {
        let provider = one(r#"{"provider": {"gw": {
                "options": {
                    "baseURL": "https://example.invalid/v1",
                    "headers": {"x-tenant-id": "tenant-{env:GW_TENANT}", "x-key": "{file:/tmp/k}"}
                }
            }}}"#);
        assert!(
            provider
                .request_headers(|_| Some("team-7".to_string()))
                .is_empty(),
            "an unsubstituted reference was sent"
        );
        let mut refused = provider.headers_refused.clone();
        refused.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            refused,
            [
                ("x-key".to_string(), HeaderFault::Substitution),
                ("x-tenant-id".to_string(), HeaderFault::Substitution)
            ]
        );
    }

    /// A line ending in a value would end the header and let the rest start another, which is a
    /// settings file choosing headers nobody wrote down. A name that is not a field name is
    /// refused with it, because what it would produce is a request no service parses.
    #[test]
    fn a_header_that_is_not_sendable_is_refused() {
        let provider = one(&serde_json::json!({"provider": {"gw": {"options": {
            "baseURL": "https://example.invalid/v1",
            "headers": {
                "x-split": "eu\r\nx-admin: yes",
                "x-nul": "a\u{0}b",
                "x bad": "eu",
                "": "eu",
                "x-ok": "eu"
            }
        }}}})
        .to_string());
        let sent = provider.request_headers(|_| None);
        assert_eq!(sent.len(), 1, "something unsendable went out: {sent:?}");
        assert_eq!(sent[0].0, "x-ok");
        let mut refused: Vec<(String, HeaderFault)> = provider.headers_refused.clone();
        refused.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            refused,
            [
                (String::new(), HeaderFault::NotAName),
                ("x bad".to_string(), HeaderFault::NotAName),
                ("x-nul".to_string(), HeaderFault::NotAValue),
                ("x-split".to_string(), HeaderFault::NotAValue)
            ]
        );
    }

    /// Every failure reads as absence, on the same footing as the rest of the block: a half-typed
    /// settings file must not stop a session. A name with nothing under it is a line somebody has
    /// not finished writing, so it is neither sent nor reported.
    #[test]
    fn a_malformed_headers_block_configures_no_headers() {
        for headers in [
            "\"not a block\"",
            "[]",
            "{}",
            r#"{"x-route": null}"#,
            r#"{"x-route": 7}"#,
            r#"{"x-route": {"a": "b"}}"#,
            r#"{"x-route": ""}"#,
            r#"{"x-route": "   "}"#,
        ] {
            let provider = one(&format!(
                r#"{{"provider": {{"gw": {{"options": {{
                    "baseURL": "https://example.invalid/v1", "headers": {headers}
                }}}}}}}}"#
            ));
            assert!(
                provider
                    .request_headers(|_| Some("a-value".to_string()))
                    .is_empty(),
                "{headers} configured a header"
            );
            assert!(
                provider.headers_refused.is_empty(),
                "{headers} was reported as a refusal rather than read as absence"
            );
        }
    }

    /// Bedrock signs over the headers it sends, so one added here either breaks the signature or
    /// is not covered by it. Refused by name so the block says why rather than failing at the
    /// service.
    #[test]
    fn an_aws_block_sends_no_configured_header() {
        let provider = one(r#"{"provider": {"amazon-bedrock": {
                "options": {"region": "us-west-2", "headers": {"x-tenant-id": "team-7"}}
            }}}"#);
        assert!(provider.bedrock.is_some());
        assert!(provider.request_headers(|_| None).is_empty());
        assert_eq!(
            provider.headers_refused,
            [("x-tenant-id".to_string(), HeaderFault::Reserved)]
        );
    }
}
