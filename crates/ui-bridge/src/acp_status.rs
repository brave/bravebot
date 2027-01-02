//! What an editor is told about signing in: `auth/status` and `auth/status_update` (ACP-27).
//!
//! One thread for the connection reads how each way of reaching a model service stands, so no check
//! runs on the request loop. Everything it sends is built from closed enums and catalog words: no
//! value read from a credential, a service or the AWS and Google CLIs is held here, so none can be
//! sent.

use bravebot_agent::accounts::{
    self, BedrockCheck, GOOGLE_STATUS_WAIT, GoogleCheck, Held, InFlight, Standing, Way, Which, Why,
};
use bravebot_agent::backend::{Backend, Serving};
use bravebot_config::{Config, Serves};
use bravebot_i18n::t;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How often the connection's thread reads what can be read without running a program, and how
/// often it also asks the AWS and Google Cloud CLIs.
#[derive(Clone, Copy)]
pub(crate) struct Intervals {
    pub(crate) local: Duration,
    pub(crate) cli: Duration,
}

impl Default for Intervals {
    fn default() -> Self {
        Self {
            local: Duration::from_secs(10),
            cli: Duration::from_secs(60),
        }
    }
}

/// Whether a session under the default configuration can start without signing in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Authenticated,
    Unauthenticated,
    NotRequired,
    Unknown,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Authenticated => "authenticated",
            Self::Unauthenticated => "unauthenticated",
            Self::NotRequired => "not_required",
            Self::Unknown => "unknown",
        }
    }
}

/// An entry of `accounts`: one for each way of signing in, however many accounts it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Brave,
    Bedrock,
    Gateway,
    ChatGpt,
    Xai,
    Google,
}

impl Kind {
    const ALL: [Self; 6] = [
        Self::Brave,
        Self::Bedrock,
        Self::Gateway,
        Self::ChatGpt,
        Self::Xai,
        Self::Google,
    ];

    fn of(way: &Way) -> Self {
        match way {
            Way::Brave => Self::Brave,
            Way::Bedrock { .. } => Self::Bedrock,
            Way::Gateway { .. } | Way::Gateways => Self::Gateway,
            Way::ChatGpt => Self::ChatGpt,
            Way::Xai => Self::Xai,
            Way::Google | Way::GoogleCloud => Self::Google,
        }
    }

    /// The name the authentication method for the same way has (ACP-15).
    fn label(self) -> String {
        match self {
            Self::Brave => t!(acp_auth_name_brave),
            Self::Bedrock => t!(acp_auth_name_bedrock),
            Self::Gateway => t!(acp_auth_name_gateway),
            Self::ChatGpt => t!(acp_auth_name_chatgpt),
            Self::Xai => t!(acp_auth_name_xai),
            Self::Google => t!(acp_auth_name_google),
        }
        .to_string()
    }
}

/// One complete answer. Two are compared to tell whether anything changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    state: State,
    /// The ways that are signed in, each with whether it serves the default model.
    accounts: Vec<(Kind, bool)>,
}

impl Snapshot {
    /// What is answered where nothing has been read.
    pub(crate) fn unread() -> Self {
        Self {
            state: State::Unknown,
            accounts: Vec::new(),
        }
    }

    pub(crate) fn wire(&self) -> Value {
        let accounts: Vec<Value> = self
            .accounts
            .iter()
            .map(|(kind, active)| json!({ "label": kind.label(), "active": active }))
            .collect();
        json!({ "state": self.state.name(), "accounts": accounts })
    }
}

/// A [`Standing`] with everything it carries dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Usable,
    NotNeeded,
    Absent,
    Unknown,
    /// A CLI has to be asked and this reading did not ask it.
    NotAsked,
}

fn class(standing: &Standing) -> Class {
    match standing {
        Standing::SignedIn(held) => match held {
            Held::KeyStored
            | Held::KeyFromEnvironment
            | Held::KeyFromFile
            | Held::Account { .. }
            | Held::AwsSession
            | Held::BedrockApiKey
            | Held::GoogleCloudToken => Class::Usable,
            Held::KeyNotNeeded => Class::NotNeeded,
        },
        Standing::NotSignedIn(Why::NotChecked) => Class::NotAsked,
        Standing::NotSignedIn(_) => Class::Absent,
        Standing::Unusable(_) | Standing::Misconfigured(_) => Class::Unknown,
    }
}

/// What decides `state`: the configuration alone, or how the way serving the default model stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Decides {
    Settled(State),
    Way(Way),
    /// A model of Brave's with no premium key and no other service taking it (BACKEND-39).
    NoBraveKey,
}

/// One look at the configuration and at every way.
#[derive(Clone, Debug)]
struct Reading {
    default: Decides,
    rows: Vec<(Way, Class)>,
}

/// What is kept from one reading to the next: what the CLIs last said.
#[derive(Default)]
struct Asked(Vec<(Way, Class)>);

impl Asked {
    fn said(&self, way: &Way) -> Option<Class> {
        self.0
            .iter()
            .find(|(asked, _)| asked == way)
            .map(|(_, class)| *class)
    }

    /// Whether `reading` left unasked a way no CLI has been asked about.
    fn lacks(&self, reading: &Reading) -> bool {
        reading
            .rows
            .iter()
            .any(|(way, class)| *class == Class::NotAsked && self.said(way).is_none())
    }

    /// The answer `reading` gives, with each way it did not ask about standing as the CLI last
    /// said, and unknown where it never has.
    fn snapshot(&mut self, reading: Reading) -> Snapshot {
        let rows: Vec<(Way, Class)> = reading
            .rows
            .into_iter()
            .map(|(way, class)| {
                let class = match class {
                    Class::NotAsked => self.said(&way).unwrap_or(Class::Unknown),
                    said => said,
                };
                (way, class)
            })
            .collect();
        self.0.clone_from(&rows);
        let of = |wanted: &Way| {
            rows.iter()
                .find(|(way, _)| way == wanted)
                .map_or(Class::Unknown, |(_, class)| *class)
        };
        let state = match &reading.default {
            Decides::Settled(state) => *state,
            Decides::Way(way) => match of(way) {
                Class::Usable => State::Authenticated,
                Class::NotNeeded => State::NotRequired,
                Class::Absent => State::Unauthenticated,
                Class::Unknown | Class::NotAsked => State::Unknown,
            },
            // Without a key the requests go to the free endpoint, which asks for no sign-in.
            Decides::NoBraveKey => match of(&Way::Brave) {
                Class::Unknown => State::Unknown,
                _ => State::NotRequired,
            },
        };
        let accounts = Kind::ALL
            .into_iter()
            .filter(|kind| {
                rows.iter()
                    .any(|(way, class)| Kind::of(way) == *kind && *class == Class::Usable)
            })
            .map(|kind| {
                let active = matches!(&reading.default, Decides::Way(way)
                    if Kind::of(way) == kind && of(way) == Class::Usable);
                (kind, active)
            })
            .collect();
        Snapshot { state, accounts }
    }
}

/// What serves the model a new session would use under the person's own settings, and no
/// project's.
fn default_of(settings: Option<&Path>) -> Decides {
    let Ok(config) = crate::settings::config(None, settings) else {
        return Decides::Settled(State::Unknown);
    };
    let layers = crate::settings::layers(None, settings);
    let model = crate::models::in_force(&config, &layers, None)
        .0
        .unwrap_or_else(|| config.default_model.clone());
    match crate::models::serving(&config, &model) {
        Serving::Refused { .. } => Decides::Settled(State::Unknown),
        Serving::Unconfigured { .. } | Serving::BedrockWithoutAModel => {
            Decides::Settled(State::Unauthenticated)
        }
        // A build that names no endpoint has no free one to send to.
        Serving::NothingConfigured { .. } if config.endpoint.trim().is_empty() => {
            Decides::Settled(State::Unauthenticated)
        }
        Serving::NothingConfigured { .. } => Decides::NoBraveKey,
        Serving::Configured => served_by(&config, &model),
    }
}

fn served_by(config: &Config, model: &str) -> Decides {
    match config.serves(model) {
        Serves::Bedrock(account) => Decides::Way(Way::Bedrock {
            profile: account.profile.clone().or_else(accounts::inherited_profile),
        }),
        Serves::Gateway(route) => {
            let token = route
                .provider
                .needs_google_cloud_token(|name| std::env::var(name).ok());
            Decides::Way(if !token {
                Way::Gateway {
                    id: route.provider.id.clone(),
                }
            } else if bravebot_agent::google::holds_account() {
                // A turn uses bravebot's own Google sign-in wherever one is stored.
                Way::Google
            } else {
                Way::GoogleCloud
            })
        }
        Serves::Chatgpt(_) => Decides::Way(Way::ChatGpt),
        Serves::Xai(_) => Decides::Way(Way::Xai),
        Serves::Aichat if bravebot_agent::PremiumKey::held(config).is_some() => {
            Decides::Way(Way::Brave)
        }
        Serves::Aichat if config.endpoint.trim().is_empty() => Decides::Settled(State::Unknown),
        Serves::Aichat => Decides::Settled(State::NotRequired),
    }
}

/// The programs started here that have not answered. Nothing can end one that never does, so
/// another is not started beside it. `aws` is counted apart from the set `authenticate` uses: a
/// reading under way would otherwise make that answer as though the check had timed out.
#[derive(Default)]
struct Running {
    aws: InFlight,
    google: Arc<AtomicBool>,
}

/// Read from this machine, asking the AWS and Google Cloud CLIs only where `cli` is set.
fn read(settings: Option<&Path>, cli: bool, running: &Running) -> Reading {
    let bedrock = if cli {
        BedrockCheck::Check {
            timeout: crate::accounts::BEDROCK_TIMEOUT,
        }
    } else {
        BedrockCheck::Skip
    };
    let google = if cli && !running.google.load(Ordering::SeqCst) {
        GoogleCheck::Check {
            timeout: GOOGLE_STATUS_WAIT,
        }
    } else {
        GoogleCheck::Skip
    };
    let mut inputs = crate::accounts::read_inputs(None, settings, bedrock, google);
    inputs.in_flight = Arc::clone(&running.aws);
    inputs.session = Arc::new(Backend::session_now_of);
    let session = Arc::clone(&inputs.google_session);
    let asking = Arc::clone(&running.google);
    inputs.google_session = Arc::new(move || {
        asking.store(true, Ordering::SeqCst);
        let answered = session();
        asking.store(false, Ordering::SeqCst);
        answered
    });
    let rows = accounts::list(inputs, Which::All).map_or_else(
        |_| Vec::new(),
        |rows| {
            rows.into_iter()
                .map(|row| (row.way, class(&row.standing)))
                .collect()
        },
    );
    Reading {
        default: default_of(settings),
        rows,
    }
}

/// Where the connection's thread puts what it read.
pub(crate) trait Connection {
    /// How many `auth/status` requests are waiting.
    fn waiting(&self) -> usize;
    /// Answer the first `answering` of them with `snapshot`, and send it as an update where it
    /// answers none and differs from the one held. Returns false once the editor has gone.
    fn publish(&self, snapshot: Snapshot, answering: usize) -> bool;
}

/// Read until the sender of `woken` is dropped or the editor has gone.
///
/// A wake is sent when `auth/status` is asked and after `authenticate`. Every wake that has arrived
/// by the start of a reading is served by that one reading.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the thread that runs it owns what it reads"
)]
pub(crate) fn watch(
    settings: Option<PathBuf>,
    intervals: Intervals,
    woken: &Receiver<()>,
    connection: &impl Connection,
) {
    let running = Running::default();
    observe(intervals, woken, connection, |cli| {
        read(settings.as_deref(), cli, &running)
    });
}

fn observe(
    intervals: Intervals,
    woken: &Receiver<()>,
    connection: &impl Connection,
    mut read: impl FnMut(bool) -> Reading,
) {
    let mut asked = Asked::default();
    let mut cli = true;
    let mut cli_asked = Instant::now();
    loop {
        let answering = connection.waiting();
        let mut reading = read(cli);
        if !cli && asked.lacks(&reading) {
            cli = true;
            reading = read(cli);
        }
        if cli {
            cli_asked = Instant::now();
        }
        if !connection.publish(asked.snapshot(reading), answering) {
            return;
        }
        cli = match woken.recv_timeout(intervals.local) {
            Ok(_) => {
                while woken.try_recv().is_ok() {}
                true
            }
            Err(RecvTimeoutError::Timeout) => cli_asked.elapsed() >= intervals.cli,
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn aws() -> Way {
        Way::Bedrock {
            profile: Some("profile-marker".to_string()),
        }
    }

    fn gateway() -> Way {
        Way::Gateway {
            id: "gateway-marker".to_string(),
        }
    }

    fn reading(default: Decides, rows: &[(Way, Class)]) -> Reading {
        Reading {
            default,
            rows: rows.to_vec(),
        }
    }

    /// ACP-27: every way a check can end has one class, so an AWS CLI that did not answer is
    /// `unknown` to the editor and never signed out.
    #[test]
    fn each_standing_is_one_fixed_class() {
        for held in [
            Held::KeyStored,
            Held::KeyFromEnvironment,
            Held::KeyFromFile,
            Held::Account {
                expires: "2030-01-01T00:00:00Z".to_string(),
            },
            Held::AwsSession,
            Held::BedrockApiKey,
            Held::GoogleCloudToken,
        ] {
            assert_eq!(class(&Standing::SignedIn(held)), Class::Usable);
        }
        assert_eq!(
            class(&Standing::SignedIn(Held::KeyNotNeeded)),
            Class::NotNeeded
        );
        for why in [
            Why::Nowhere,
            Why::NothingStored,
            Why::BedrockLapsed,
            Why::GatewayAbsent,
            Why::GoogleCloudLapsed,
        ] {
            assert_eq!(class(&Standing::NotSignedIn(why)), Class::Absent);
        }
        assert_eq!(
            class(&Standing::NotSignedIn(Why::NotChecked)),
            Class::NotAsked
        );
        for why in [
            Why::BedrockTimedOut,
            Why::BedrockNoCli,
            Why::KeysUnreadable,
            Why::GoogleCloudTimedOut,
        ] {
            assert_eq!(class(&Standing::Unusable(why)), Class::Unknown);
        }
    }

    /// ACP-27: `state` says whether a session under the default model can start, so an editor that
    /// read another way's sign-in would offer no sign-in where one is needed.
    #[test]
    fn the_state_is_that_of_the_way_serving_the_default_model() {
        for (class, state) in [
            (Class::Usable, "authenticated"),
            (Class::NotNeeded, "not_required"),
            (Class::Absent, "unauthenticated"),
            (Class::Unknown, "unknown"),
            (Class::NotAsked, "unknown"),
        ] {
            // A sign-in for another way, which must not decide the state.
            let snapshot = Asked::default().snapshot(reading(
                Decides::Way(gateway()),
                &[(gateway(), class), (Way::ChatGpt, Class::Usable)],
            ));
            assert_eq!(snapshot.wire()["state"], state, "{class:?}");
        }
        let missing = Asked::default().snapshot(reading(Decides::Way(Way::Xai), &[]));
        assert_eq!(missing.state, State::Unknown);
        for (class, state) in [
            (Class::Absent, State::NotRequired),
            (Class::Usable, State::NotRequired),
            (Class::Unknown, State::Unknown),
        ] {
            let snapshot =
                Asked::default().snapshot(reading(Decides::NoBraveKey, &[(Way::Brave, class)]));
            assert_eq!(snapshot.state, state, "{class:?}");
        }
    }

    /// ACP-27: an entry holds a fixed label and a flag, so no profile or provider id reaches the
    /// editor, and two accounts of one way are not listed twice.
    #[test]
    fn accounts_are_the_signed_in_ways_once_each_under_fixed_labels() {
        let other_aws = Way::Bedrock { profile: None };
        let snapshot = Asked::default().snapshot(reading(
            Decides::Way(aws()),
            &[
                (Way::Brave, Class::Absent),
                (other_aws, Class::Usable),
                (aws(), Class::Usable),
                (gateway(), Class::NotNeeded),
                (Way::ChatGpt, Class::Usable),
                (Way::Xai, Class::Unknown),
                (Way::Google, Class::Usable),
                (Way::GoogleCloud, Class::Usable),
            ],
        ));
        assert_eq!(
            snapshot.wire(),
            json!({"state": "authenticated", "accounts": [
                {"label": "Amazon Bedrock", "active": true},
                {"label": "ChatGPT account", "active": false},
                {"label": "Google Vertex AI", "active": false},
            ]})
        );
        assert!(!snapshot.wire().to_string().contains("marker"));
    }

    /// ACP-27: `active` marks the way serving the default model. A signed-in profile the default
    /// does not use, marked active, would contradict `unauthenticated`.
    #[test]
    fn the_account_serving_the_default_model_is_the_one_marked_active() {
        // The default's AWS profile has lapsed and another is signed in: listed, and not active.
        let snapshot = Asked::default().snapshot(reading(
            Decides::Way(aws()),
            &[
                (aws(), Class::Absent),
                (Way::Bedrock { profile: None }, Class::Usable),
            ],
        ));
        assert_eq!(snapshot.state, State::Unauthenticated);
        assert_eq!(snapshot.accounts, [(Kind::Bedrock, false)]);
    }

    /// ACP-27: most readings start no CLI, so one must keep the CLI's last answer or the editor is
    /// told the state changed at every tick.
    #[test]
    fn a_way_not_asked_about_stands_as_the_cli_last_said() {
        let mut asked = Asked::default();
        let unasked = reading(Decides::Way(aws()), &[(aws(), Class::NotAsked)]);
        assert!(asked.lacks(&unasked));
        let first = asked.snapshot(reading(Decides::Way(aws()), &[(aws(), Class::Usable)]));
        assert!(!asked.lacks(&unasked));
        assert_eq!(asked.snapshot(unasked.clone()), first);
        assert_eq!(asked.snapshot(unasked), first);
    }

    /// Records what was published, and ends after `left` readings.
    struct Published {
        snapshots: RefCell<Vec<Snapshot>>,
        left: usize,
    }

    impl Connection for Published {
        fn waiting(&self) -> usize {
            0
        }

        fn publish(&self, snapshot: Snapshot, _: usize) -> bool {
            self.snapshots.borrow_mut().push(snapshot);
            self.snapshots.borrow().len() < self.left
        }
    }

    /// Run the loop for `readings` publications and return whether each reading asked the CLIs.
    fn asked_the_cli(intervals: Intervals, wakes: usize, readings: usize) -> Vec<bool> {
        let (wake, woken) = std::sync::mpsc::channel();
        for _ in 0..wakes {
            wake.send(()).unwrap();
        }
        let connection = Published {
            snapshots: RefCell::new(Vec::new()),
            left: readings,
        };
        let mut cli_of = Vec::new();
        observe(intervals, &woken, &connection, |cli| {
            cli_of.push(cli);
            let class = if cli { Class::Usable } else { Class::NotAsked };
            reading(Decides::Way(aws()), &[(aws(), class)])
        });
        let snapshots = connection.snapshots.borrow();
        assert!(
            snapshots
                .iter()
                .all(|held| held.state == State::Authenticated)
        );
        cli_of
    }

    /// ACP-27: the AWS and Google Cloud CLIs are programs started on the person's machine, so they
    /// are asked once a period and not at every reading.
    #[test]
    fn a_tick_asks_no_cli_until_the_longer_period_has_passed() {
        let short = Duration::from_millis(1);
        let never = Duration::from_secs(3600);
        let ticks = Intervals {
            local: short,
            cli: never,
        };
        assert_eq!(asked_the_cli(ticks, 0, 4), [true, false, false, false]);
        let due = Intervals {
            local: short,
            cli: Duration::ZERO,
        };
        assert_eq!(asked_the_cli(due, 0, 3), [true, true, true]);
    }

    /// ACP-27: an editor may ask often, and one reading for the requests waiting together keeps
    /// that from starting the CLIs once for each.
    #[test]
    fn wakes_waiting_together_are_served_by_one_reading() {
        let intervals = Intervals {
            local: Duration::from_millis(1),
            cli: Duration::from_secs(3600),
        };
        // The first reading, one for the five wakes, then ticks.
        assert_eq!(asked_the_cli(intervals, 5, 4), [true, true, false, false]);
    }

    /// ACP-27: `accounts` lists what is signed in, so a lapsed or unreadable way listed there
    /// would tell the editor that no sign-in is needed.
    #[test]
    fn a_lapsed_or_unreadable_way_is_not_listed() {
        let lapsed = Standing::NotSignedIn(Why::BedrockLapsed);
        let unread = class(&Standing::Unusable(Why::GoogleCloudNoCli));
        let snapshot = Asked::default().snapshot(reading(
            Decides::Way(aws()),
            &[(aws(), class(&lapsed)), (Way::GoogleCloud, unread)],
        ));
        assert_eq!(
            snapshot.wire(),
            json!({"state": "unauthenticated", "accounts": []})
        );
    }
}
