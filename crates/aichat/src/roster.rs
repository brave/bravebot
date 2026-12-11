//! Asking the services of a roster at once, and giving what they answer back in the order the
//! configuration lists them ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)).
//!
//! The terminal and the window build their rosters from this, so which gateways and whether Brave
//! are asked, the bound on each request and the order of the answers are written once. What a row is
//! called and how a service that could not be read is told to a person differ between them, and stay
//! with each.

use crate::models::{self, Model, concurrently, listing_egress};
use bravebot_config::bedrock::Bedrock;
use bravebot_config::provider::{Credential, Provider};
use bravebot_config::{Config, RosterScope};
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::Sink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_net::Egress;

/// What one entry of the configuration contributes to a roster.
#[derive(Debug)]
pub enum Entry<'config> {
    /// An AWS account, from the tier variables or from a `provider` entry that names AWS. It has no
    /// listing to ask, so its rows are the models the configuration names.
    Bedrock(&'config Bedrock),
    /// A gateway whose block names its models. It is offered those and asked nothing, which is what
    /// keeps a configured gateway working offline.
    Named(&'config Provider),
    /// A gateway whose block names no models and a credential nothing holds, with no list compiled in
    /// for it. It is not asked, since the listing would come back refused.
    NoCredential(&'config Provider),
    /// A gateway whose block names no models, which was asked: its rows, or why they could not be had.
    Asked(&'config Provider, Result<Vec<Model>, String>),
}

/// One request of a roster, made on a thread of its own.
type Ask<'asks> = Box<dyn FnOnce() -> Result<Vec<Model>, String> + Send + 'asks>;

/// What the services of a roster answered, other than the accounts.
#[derive(Debug)]
pub struct Roster<'config> {
    /// The AWS accounts and the gateways, in the order the configuration lists them: the account the
    /// tier variables name first, and then each `provider` entry. A gateway the scope leaves out is
    /// not here.
    pub entries: Vec<Entry<'config>>,
    /// Brave's listing, where the scope asks it and this build can sign for it.
    pub brave: Option<Result<Vec<Model>, String>>,
}

/// Ask the services `scope` names, each request at once, and run `meanwhile` on this thread while
/// they are in flight.
///
/// `sink` makes the trail a request is recorded in. It is called on the thread that makes the
/// request, since a trail is not shared between requests.
///
/// A gateway whose block names no models is asked, because the alternative is a gateway configured
/// exactly as the tool this block's shape came from configures it, offering nothing. A block that
/// names a credential nothing holds is not asked, and a service with a list compiled in needs none
/// to be offered it. A block naming no credential at all is asked unauthenticated: that is somebody
/// saying the gateway wants none, and it is the block a local Ollama is configured with.
///
/// Brave is asked where `scope` says to and this build can sign for it. A build from source pointed
/// only at Bedrock has blank Brave credentials, and asking with them would list a roster whose every
/// request then fails unsigned.
///
/// Every request is made through [`listing_egress`], which gives up on a service that does not
/// answer in seconds.
pub fn ask<'config, S: Sink, U>(
    config: &'config Config,
    scope: RosterScope<'_>,
    sink: &(impl Fn() -> S + Sync),
    meanwhile: impl FnOnce() -> U,
) -> (Roster<'config>, U) {
    // Where each answer goes, so the order does not depend on which request answered first.
    enum Place<'config> {
        Settled(Entry<'config>),
        Asked(&'config Provider),
    }
    let mut places = Vec::new();
    places.extend(
        config
            .bedrock
            .as_ref()
            .map(|bedrock| Place::Settled(Entry::Bedrock(bedrock))),
    );
    let mut asks: Vec<Ask<'_>> = Vec::new();
    for provider in &config.providers {
        if let Some(bedrock) = provider.bedrock.as_ref() {
            places.push(Place::Settled(Entry::Bedrock(bedrock)));
        } else if !provider.models.is_empty() || provider.has_no_roster() {
            places.push(Place::Settled(Entry::Named(provider)));
        } else if scope.asks_gateway(provider) {
            let credential = provider.credential(|name| std::env::var(name).ok());
            if matches!(
                credential,
                Credential::Absent | Credential::KeyFileUnusable(_)
            ) && provider.compiled_roster().is_none()
            {
                places.push(Place::Settled(Entry::NoCredential(provider)));
            } else {
                places.push(Place::Asked(provider));
                asks.push(Box::new(move || ask_gateway(sink, provider, &credential)));
            }
        }
    }
    let asks_brave = scope.brave && config.serves_aichat();
    if asks_brave {
        asks.push(Box::new(|| ask_brave(sink, config)));
    }

    let (answers, meanwhile) = concurrently(asks, meanwhile);

    // The gateways were put before Brave, so the answers are met in the order the places were.
    let mut answers = answers.into_iter();
    let unanswered = || Err(String::from("no answer"));
    let entries = places
        .into_iter()
        .map(|place| match place {
            Place::Settled(entry) => entry,
            Place::Asked(provider) => {
                Entry::Asked(provider, answers.next().unwrap_or_else(unanswered))
            }
        })
        .collect();
    let brave = asks_brave.then(|| answers.next().unwrap_or_else(unanswered));
    (Roster { entries, brave }, meanwhile)
}

/// What one place of the roster is, as [`ask_streaming`] settles it: an ordinary entry, at a
/// position among the gateways and Bedrock ([BACKEND-4](../../../docs/specs/backends.md#BACKEND-4)),
/// or Brave's own listing, which [`Roster`] already keeps apart from the entries.
#[derive(Debug)]
pub enum Settled<'config> {
    Entry(Entry<'config>),
    Brave(Result<Vec<Model>, String>),
}

/// Slots [`ask_streaming`] never numbers an entry with, so a caller that asks the accounts itself
/// (`ask_streaming` does not) can place their rows after every entry and still before Brave's,
/// which [`ask_streaming`] numbers at `BRAVE_SLOT` regardless of how many entries there are.
pub const CHATGPT_SLOT: usize = usize::MAX - 2;
pub const XAI_SLOT: usize = usize::MAX - 1;
pub const BRAVE_SLOT: usize = usize::MAX;

/// Ask the services `scope` names as [`ask`] does, calling `on_settle(slot, settled)` for each as it
/// answers rather than once every one of them has
/// ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)).
///
/// A place that needs no request, an account AWS serves, a gateway whose block names its models, or
/// one whose credential nothing holds, settles in the call that builds it, before this returns:
/// there is nothing to wait for. The gateways and Brave that are asked settle as their own request
/// answers, each at its own slot, so a picker can show a service's rows as they arrive rather than
/// once the slowest of them has. An entry settles at its position among the gateways and Bedrock,
/// `0..`, in the order [BACKEND-4](../../../docs/specs/backends.md#BACKEND-4) gives them; Brave
/// settles at `brave_slot`, which the caller chooses so it sorts after every entry and after
/// whatever slots it gives the accounts, which this function does not ask: [`CHATGPT_SLOT`] and
/// [`XAI_SLOT`] exist for that.
///
/// `on_settle` is called on the ask's own thread for a place that was asked, so it is called from
/// more than one thread at once where more than one request is in flight, and has to be safe for
/// that; [`crate::models::concurrently_streaming`] documents the same requirement, which this is
/// built on.
pub fn ask_streaming<'config, S: Sink, U>(
    config: &'config Config,
    scope: RosterScope<'_>,
    sink: &(impl Fn() -> S + Sync),
    brave_slot: usize,
    on_settle: &(impl Fn(usize, Settled<'config>) + Sync),
    meanwhile: impl FnOnce() -> U,
) -> U {
    let mut slot = 0usize;
    let mut asks: Vec<Box<dyn FnOnce() -> (usize, Settled<'config>) + Send + '_>> = Vec::new();

    if let Some(bedrock) = config.bedrock.as_ref() {
        on_settle(slot, Settled::Entry(Entry::Bedrock(bedrock)));
        slot += 1;
    }
    for provider in &config.providers {
        if let Some(bedrock) = provider.bedrock.as_ref() {
            on_settle(slot, Settled::Entry(Entry::Bedrock(bedrock)));
            slot += 1;
        } else if !provider.models.is_empty() {
            on_settle(slot, Settled::Entry(Entry::Named(provider)));
            slot += 1;
        } else if scope.asks_gateway(provider) {
            let credential = provider.credential(|name| std::env::var(name).ok());
            if matches!(
                credential,
                Credential::Absent | Credential::KeyFileUnusable(_)
            ) && provider.compiled_roster().is_none()
            {
                on_settle(slot, Settled::Entry(Entry::NoCredential(provider)));
            } else {
                let this_slot = slot;
                asks.push(Box::new(move || {
                    (
                        this_slot,
                        Settled::Entry(Entry::Asked(
                            provider,
                            ask_gateway(sink, provider, &credential),
                        )),
                    )
                }));
            }
            slot += 1;
        }
    }
    let asks_brave = scope.brave && config.serves_aichat();
    if asks_brave {
        asks.push(Box::new(move || {
            (brave_slot, Settled::Brave(ask_brave(sink, config)))
        }));
    }

    crate::models::concurrently_streaming(
        asks,
        &|_position, (slot, settled)| on_settle(slot, settled),
        meanwhile,
    )
}

/// Run a listing request under a policy that may fetch and nothing else.
///
/// A policy exists because `bravebot-net` is the only way out to the network and its gate takes one.
/// Routing is the listing itself: this is not a turn, nothing is read from the workspace, and no
/// model is involved, so there is no prompt to anchor it to. The caller names the destinations,
/// which come from configuration, and `request` makes the request under the policy.
fn within_policy<S: Sink, T>(
    sink: &impl Fn() -> S,
    routing: Routing,
    request: impl FnOnce(&mut Policy<'_, S>, &Egress) -> Result<T, crate::ChatError>,
) -> Result<T, String> {
    let mut sink = sink();
    let egress = listing_egress();
    Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::WebFetch]),
        &mut sink,
    )
    .map_err(|denial| denial.to_string())
    .and_then(|mut policy| request(&mut policy, &egress).map_err(|error| error.to_string()))
}

/// Ask one gateway what it offers.
///
/// What comes back names the gateway the same way a configured model from it does, so one service
/// does not appear twice under two names in the same list.
fn ask_gateway<S: Sink>(
    sink: &impl Fn() -> S,
    provider: &Provider,
    credential: &Credential,
) -> Result<Vec<Model>, String> {
    let token = bearer(credential);
    // Resolved beside the token, from the same environment, for the same reason: a value may name a
    // variable, and one read at startup is stale once somebody exports another.
    let headers = provider.request_headers(|name| std::env::var(name).ok());
    // A host variable that holds nothing, or holds a value that is not an http URL, names no
    // destination. Inserting the empty string would vouch for a request to nowhere.
    let models = provider.models_url();
    let account_models = provider.account_models_url();
    if models.is_empty() || account_models.is_empty() {
        return Err("the gateway host is unset".to_string());
    }
    // Both destinations are the gateway's own endpoint, which came from configuration. Nothing
    // fetched decides either, which is what makes asking a service for a list of names safe at all.
    let mut routing = Routing::new();
    routing.insert_trusted("models", models);
    routing.insert_trusted("account-models", account_models);
    within_policy(sink, routing, |policy, egress| {
        models::list_from_gateway(policy, provider, token, &headers, egress)
    })
}

/// The token a roster request is made with, where the block named one.
///
/// `None` is not an error here: a gateway configured without a credential is asked without one,
/// which is what a local Ollama wants. The listing reads `None` as a reason not to ask the
/// account-scoped route at all, since there is no account to scope an answer to. `Absent` and
/// `KeyFileUnusable` reach this only for a service with a compiled list, which is offered without a
/// request.
fn bearer(credential: &Credential) -> Option<&str> {
    match credential {
        Credential::Token(token) => Some(token.expose()),
        Credential::NotNeeded | Credential::Absent | Credential::KeyFileUnusable(_) => None,
    }
}

fn ask_brave<S: Sink>(sink: &impl Fn() -> S, config: &Config) -> Result<Vec<Model>, String> {
    let mut routing = Routing::new();
    routing.insert_trusted("models", config.models_url());
    within_policy(sink, routing, |policy, egress| {
        models::list(policy, config, egress)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_config::{Gateways, RosterAccounts};
    use bravebot_core::event::NullSink;
    use std::io::{BufRead, BufReader, Write};
    use std::time::{Duration, Instant};

    fn configured(providers: &str) -> Config {
        let mut config = Config::from_lookup(|key| {
            match key {
                "SERVICES_KEY_AICHAT" => Some("test-signing-key"),
                "BRAVE_SERVICES_KEY_ID" => Some("test-key-id"),
                "BRAVE_AI_CHAT_ENDPOINT" => Some("https://brave.example.invalid"),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured");
        config.providers =
            bravebot_config::Settings::parse(&format!(r#"{{"provider": {providers}}}"#))
                .providers()
                .to_vec();
        config
    }

    /// The one decision about a credential: which of the three states carries a bearer token into the
    /// listing. The header itself, and the account-first fallback the answer decides, belong to the
    /// listing.
    #[test]
    fn model_discovery_respects_all_three_credential_states() {
        assert_eq!(
            bearer(&Credential::Token(bravebot_config::Secret::new(
                "test-token"
            ))),
            Some("test-token")
        );
        // Asked without one rather than not asked, which is what a local Ollama wants.
        assert_eq!(bearer(&Credential::NotNeeded), None);
        assert_eq!(bearer(&Credential::Absent), None);
        // A key file that gives no key carries no token either.
        assert_eq!(
            bearer(&Credential::KeyFileUnusable(
                bravebot_config::provider::KeyFileFault::NotAKey
            )),
            None
        );
    }

    /// A server on this machine that answers every request with `reply` and sends each request's
    /// head to the receiver, so a request never made is told from one that was.
    fn a_server_that_records(reply: Vec<u8>) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        let (seen, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut head = String::new();
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    head.push_str(&line);
                    line.clear();
                }
                let _ = seen.send(head);
                let _ = stream.write_all(&reply);
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), received)
    }

    /// BACKEND-16, BACKEND-64: a gateway whose block names a key file that gives no key sends no
    /// credential and is not asked for its models, and nothing the roster holds shows the path or
    /// any text of the file. The entry is the no-credential entry, except for a service with a list
    /// compiled in (Vertex AI), which is offered that list with no request. A file that holds a key
    /// is the control: the same gateway is then asked, and the key is the only credential it carries.
    ///
    /// The regressions it rejects are a roster that asks a gateway with no credential when its key
    /// file gives none (a request is recorded), one that lists a Vertex block as having no
    /// credential although its list needs none, and a roster that holds the path or the file's text.
    #[test]
    fn a_key_file_that_gives_no_key_sends_no_credential_and_shows_no_key_text() {
        let directory = tempfile::Builder::new()
            .prefix("marker-8c41-")
            .tempdir()
            .expect("a scratch directory");
        let file = directory.path().join("key.txt");
        let key_file = file.to_str().expect("a path");
        let providers = |answers: &str| {
            serde_json::json!({
                "gw": {"options": {"baseURL": format!("{answers}/v1"), "keyFile": key_file}},
                "google-vertex": {"options": {"project": "example-project-1", "keyFile": key_file}},
            })
            .to_string()
        };
        let kinds = |roster: &Roster<'_>| -> Vec<String> {
            let mut kinds: Vec<String> = roster
                .entries
                .iter()
                .map(|entry| match entry {
                    Entry::NoCredential(provider) => format!("no credential {}", provider.id),
                    Entry::Asked(provider, Ok(rows)) if !rows.is_empty() => {
                        format!("answered {}", provider.id)
                    }
                    other => format!("{other:?}"),
                })
                .collect();
            kinds.sort();
            kinds
        };

        for contents in ["marker-text-2f9a two words", "  \n"] {
            std::fs::write(&file, contents).expect("a file");
            let (answers, received) = a_server_that_records(listing(&["m"]));
            let config = configured(&providers(&answers));
            let (roster, ()) = ask(&config, everything(), &|| NullSink, || ());
            assert_eq!(
                kinds(&roster),
                ["answered google-vertex", "no credential gw"],
                "{contents:?}"
            );
            assert!(
                received.recv_timeout(Duration::from_millis(300)).is_err(),
                "a request was sent although the key file gave no key: {contents:?}"
            );
            let shown = format!("{roster:?}");
            for held in ["marker-8c41", "marker-text-2f9a", "two words"] {
                assert!(!shown.contains(held), "{held} is in: {shown}");
            }
        }

        // The control: a file that holds a key makes the gateway one that is asked, with that key.
        std::fs::write(&file, "placeholder-roster-key\n").expect("a file");
        let (answers, received) = a_server_that_records(listing(&["m"]));
        let config = configured(&providers(&answers));
        let (roster, ()) = ask(&config, everything(), &|| NullSink, || ());
        assert_eq!(kinds(&roster), ["answered google-vertex", "answered gw"]);
        let heads: Vec<String> = received.try_iter().collect();
        assert!(!heads.is_empty(), "the gateway was not asked");
        assert!(
            heads.iter().all(|head| head
                .to_ascii_lowercase()
                .contains("authorization: bearer placeholder-roster-key")),
            "{heads:?}"
        );
        assert!(!format!("{roster:?}").contains("placeholder-roster-key"));
    }

    fn everything() -> RosterScope<'static> {
        RosterScope {
            accounts: RosterAccounts {
                chatgpt: false,
                xai: false,
            },
            gateways: Gateways::All,
            brave: false,
        }
    }

    fn listing(rows: &[&str]) -> Vec<u8> {
        let data: Vec<String> = rows
            .iter()
            .map(|id| format!(r#"{{"id": "{id}"}}"#))
            .collect();
        crate::stand_in::http(
            "200 OK",
            format!(r#"{{"data": [{}]}}"#, data.join(",")).as_bytes(),
        )
    }

    /// A server on this machine that takes every connection and never answers on it.
    fn a_server_that_never_answers() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let mut held = Vec::new();
            while let Ok((stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 2 {
                    line.clear();
                }
                held.push(reader);
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// BACKEND-64: a roster gives up on a gateway that takes the connection and never answers, in
    /// seconds, and the gateways that answered keep their rows.
    ///
    /// The request is made through the roster's own entry point, so the egress it uses is the one a
    /// terminal or a window gets. Asked through an egress with the default bounds, which allow a
    /// reply ten minutes, the roster would not return and the watchdog here ends the test. The wait
    /// is the reply bound itself, ten seconds.
    #[test]
    fn a_roster_gives_up_on_a_gateway_that_takes_the_connection_and_never_answers() {
        let healthy = crate::stand_in::serve_paths(vec![("/v1/models", listing(&["fine"]))]);
        let hung = a_server_that_never_answers();
        let config = configured(&format!(
            r#"{{"healthy": {{"options": {{"baseURL": "{healthy}/v1"}}}},
                "hung": {{"options": {{"baseURL": "{hung}/v1"}}}}}}"#
        ));
        let (done, finished) = std::sync::mpsc::channel();

        let began = Instant::now();
        std::thread::spawn(move || {
            let (roster, ()) = ask(&config, everything(), &|| NullSink, || ());
            let kinds: Vec<(String, bool)> = roster
                .entries
                .iter()
                .map(|entry| match entry {
                    Entry::Asked(provider, answer) => (provider.id.clone(), answer.is_ok()),
                    other => (format!("{other:?}"), false),
                })
                .collect();
            let _ = done.send(kinds);
        });
        let kinds = finished
            .recv_timeout(Duration::from_secs(40))
            .expect("the roster did not return, so a request is not bounded");

        assert!(
            began.elapsed() < Duration::from_secs(30),
            "{:?}",
            began.elapsed()
        );
        assert_eq!(
            kinds,
            [("healthy".to_string(), true), ("hung".to_string(), false)]
        );
    }

    /// BACKEND-77: a gateway whose `baseURL` is an unset `{env:NAME}` is not asked. The roster
    /// records the refusal, and the server the variable would have named receives nothing.
    #[test]
    fn an_unresolved_host_is_not_asked_for_its_models() {
        let (url, received) = a_server_that_records(listing(&["fine"]));
        let config = configured(&format!(
            r#"{{"gw": {{"options": {{"baseURL": "{{env:GATEWAY_HOST_UNSET}}"}}}}}}"#
        ));
        let (roster, ()) = ask(&config, everything(), &|| NullSink, || ());
        let said = format!("{roster:?}");
        assert!(
            said.contains("unset")
                || roster
                    .entries
                    .iter()
                    .any(|entry| matches!(entry, Entry::Asked(_, Err(_)))),
            "{said}"
        );
        assert!(
            received.try_recv().is_err(),
            "a roster request was sent to {url}"
        );
    }

    /// BACKEND-64: the entries come back in the order the configuration lists them, with each kind
    /// of gateway told apart: one that names its models, one whose credential nothing holds, one that
    /// is refused, and one that is asked and answers. A scope that names one gateway leaves the
    /// others that name no models out, and still offers the models a block names.
    ///
    /// The regressions it rejects are a gateway asked with a credential nothing holds, a gateway the
    /// scope leaves out that is asked or listed, a gateway that names its models that is asked, and
    /// entries in the order the answers came back, which here is the reverse of the configuration's
    /// since the refused one answers first.
    #[test]
    fn the_entries_are_in_the_configurations_order_and_each_kind_of_gateway_is_told_apart() {
        let answers = crate::stand_in::serve_paths(vec![("/v1/models", listing(&["m"]))]);
        let config = configured(&format!(
            r#"{{"a-named": {{"options": {{"baseURL": "http://127.0.0.1:1/v1"}},
                              "models": {{"m": {{}}}}}},
                "b-keyless": {{"env": ["BRAVEBOT_TEST_UNSET_ROSTER_KEY"],
                               "options": {{"baseURL": "http://127.0.0.1:1/v1"}}}},
                "c-refused": {{"options": {{"baseURL": "http://127.0.0.1:1/v1"}}}},
                "d-answers": {{"options": {{"baseURL": "{answers}/v1"}}}}}}"#
        ));
        let described = |scope| {
            let (roster, ()) = ask(&config, scope, &|| NullSink, || ());
            assert!(roster.brave.is_none());
            roster
                .entries
                .iter()
                .map(|entry| match entry {
                    Entry::Named(provider) => format!("named {}", provider.id),
                    Entry::NoCredential(provider) => format!("no credential {}", provider.id),
                    Entry::Asked(provider, Ok(rows)) => {
                        format!("answered {} {}", provider.id, rows.len())
                    }
                    Entry::Asked(provider, Err(_)) => format!("refused {}", provider.id),
                    Entry::Bedrock(_) => "bedrock".to_string(),
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(
            described(everything()),
            [
                "named a-named",
                "no credential b-keyless",
                "refused c-refused",
                "answered d-answers 1"
            ]
        );
        assert_eq!(
            described(RosterScope {
                gateways: Gateways::Only("d-answers"),
                ..everything()
            }),
            ["named a-named", "answered d-answers 1"]
        );
    }

    /// A server on this machine that waits `delay` before answering every connection with `reply`.
    fn a_server_that_answers_after(delay: Duration, reply: Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    line.clear();
                }
                std::thread::sleep(delay);
                stream.write_all(&reply).ok();
                stream.flush().ok();
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// BACKEND-64: a slow gateway does not hold back a fast one's settling. `ask_streaming` calls
    /// `on_settle` for the fast gateway's slot as soon as it answers, well before the slow one does,
    /// rather than once every gateway has.
    ///
    /// The regression this rejects is `on_settle` called only after every ask has joined, which
    /// is what a prior revision of this test caught: wrapping the calls in a buffer flushed after
    /// `ask_streaming` returns (restoring the old all-at-once shape) made both arrivals land
    /// together, within a millisecond of each other, rather than hundreds of milliseconds apart.
    #[test]
    fn a_slow_gateways_settling_does_not_hold_back_a_fast_ones() {
        let slow = a_server_that_answers_after(Duration::from_millis(250), listing(&["slow"]));
        let fast = crate::stand_in::serve_paths(vec![("/v1/models", listing(&["fast"]))]);
        let config = configured(&format!(
            r#"{{"a-slow": {{"options": {{"baseURL": "{slow}/v1"}}}},
                "b-fast": {{"options": {{"baseURL": "{fast}/v1"}}}}}}"#
        ));

        let (settled, arrivals) = std::sync::mpsc::channel();
        let began = Instant::now();
        ask_streaming(
            &config,
            everything(),
            &|| NullSink,
            usize::MAX,
            &|slot, _settled| {
                settled.send((slot, began.elapsed())).ok();
            },
            || (),
        );
        drop(settled);
        let arrivals: Vec<(usize, Duration)> = arrivals.into_iter().collect();
        let fast_at = arrivals
            .iter()
            .find(|(slot, _)| *slot == 1)
            .map(|(_, at)| *at)
            .unwrap();
        let slow_at = arrivals
            .iter()
            .find(|(slot, _)| *slot == 0)
            .map(|(_, at)| *at)
            .unwrap();
        assert!(
            fast_at < slow_at,
            "the fast gateway did not settle before the slow one: fast {fast_at:?}, slow {slow_at:?}"
        );
        assert!(
            slow_at - fast_at > Duration::from_millis(100),
            "the fast gateway's settling waited on the slow one: fast {fast_at:?}, slow {slow_at:?}"
        );
    }

    /// BACKEND-64: an entry that needs no request, here a gateway whose block names its models,
    /// settles before `ask_streaming` asks anything, so a picker shows it without waiting on a
    /// single gateway that does answer over the network.
    #[test]
    fn an_entry_needing_no_request_settles_before_any_asked_gateway_does() {
        let hung = a_server_that_never_answers();
        let config = configured(&format!(
            r#"{{"a-named": {{"options": {{"baseURL": "http://127.0.0.1:1/v1"}},
                              "models": {{"m": {{}}}}}},
                "b-hung": {{"options": {{"baseURL": "{hung}/v1"}}}}}}"#
        ));
        let (settled, arrivals) = std::sync::mpsc::channel();
        std::thread::spawn({
            let settled = settled.clone();
            move || {
                ask_streaming(
                    &config,
                    everything(),
                    &|| NullSink,
                    usize::MAX,
                    &|slot, s| {
                        settled.send((slot, format!("{s:?}"))).ok();
                    },
                    || (),
                );
            }
        });
        let (slot, described) = arrivals.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(slot, 0);
        assert!(described.contains("Named"), "{described}");
    }
}
