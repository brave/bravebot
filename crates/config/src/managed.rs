//! The machine-level layer: what an administrator pinned, above everything a person can set.
//!
//! Every other source of configuration is ultimately the individual's. The process environment
//! outranks the build and the settings files, so a value exported for one session is the last word
//! on where a request goes, which is the right answer while the machine belongs to the person using
//! it. It is the wrong answer where two parties have a legitimate say: an organisation that
//! requires inference traffic to reach an approved endpoint, or that will not have models reached
//! through somebody's personal cloud account, has nothing to say it with.
//!
//! So one file sits above the environment. Its authority is the filesystem's rather than this
//! program's: it lives in the directory the platform reserves for administration, and nothing here
//! checks who owns it or what the permissions on it are. A person who can write that path is a
//! person who can replace this binary, so a check would settle nothing and add a thing to get
//! wrong. What each platform actually grants that directory differs, and how far it can be relied
//! on is under Known costs in `docs/specs/backends.md`.
//!
//! Only the names that decide *where a request goes* may be pinned, and no credential is read from
//! here at all. A layer that could pin the theme is a layer somebody will use to pin the theme, and
//! a preference is not the thing two parties disagree about.
//!
//! It may also keep an MCP server from starting, by the host it reaches or the command it runs, and
//! never add one (SERVERS-12). A layer that could declare a server would install a program on every
//! machine it reaches.
//!
//! It may also say which models a machine may request, and which it may not, by the name a request
//! would carry (BACKEND-48). That fits the same reading: a list of models can only refuse one, and
//! pinning the account a request is billed to while leaving every model name free to reach it answers
//! where the traffic goes and not what it spends.
//!
//! And it may write `deny` and `ask` rules, which are added to every layer's own and cannot be lifted
//! by one (PERM-19). `allow` is never read from here.
//!
//! And it may pin the two `permissions` keys that only refuse: that the file tools stay inside the
//! workspace, and that the mode asking about nothing is unreachable here (PERM-16, PERM-17). Both fit
//! the reading the server lists fit, since a name that can only remove capability is one two parties
//! have a legitimate say in and neither is a preference. Nothing here lifts either: the strictest
//! value any layer named is what holds (PERM-18), so this layer is one more voice that can only
//! tighten rather than the last word.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::env_var;
use crate::provider::Provider;
use crate::settings::Settings;

/// The file, inside whichever directory the platform reserves for an administrator.
const MANAGED_FILE: &str = "managed.json";

/// Where that directory is.
///
/// A literal rather than a path built from a variable. `%ProgramData%` and the rest are stated in
/// the environment of the process, which is the environment of the person this layer binds, so
/// reading one would let them choose which file answers for them. What that costs on a machine
/// whose system drive is not `C:` is under Known costs in `docs/specs/backends.md`.
#[cfg(target_os = "macos")]
const MANAGED_DIR: &str = "/Library/Application Support/bravebot";
#[cfg(windows)]
const MANAGED_DIR: &str = r"C:\ProgramData\bravebot";
#[cfg(all(unix, not(target_os = "macos")))]
const MANAGED_DIR: &str = "/etc/bravebot";

/// The variables a managed layer may pin, which are the ones that decide where a request goes.
///
/// The endpoints and the AWS block, so that an approved host can be made the only host and the
/// switch that reaches somebody's own AWS account can be turned off. Not the signing key or the key
/// id: a layer that names a destination grants nothing, and a credential is the one value here that
/// would.
///
/// All eight names are read from the person's layers alone (BACKEND-33): a project or local file in
/// a checkout cannot name the host that receives a conversation, the host the premium credential is
/// presented to, or the AWS account. The test `no_pinnable_name_is_decided_by_a_checkouts_files` in
/// `settings.rs` fails when a name is added here without being placed in the person-only lists of
/// `env_var`, and `the_persons_own_files_decide_every_pinnable_name` checks that the person's own
/// files decide every name here.
///
/// The names this layer answers for that are not variables are the server lists and the two
/// `permissions` keys that only refuse, each read in its own field: what they have in common with
/// the list here is that none of them can widen anything.
pub(crate) const PINNABLE: [&str; 8] = [
    env_var::ENDPOINT,
    env_var::PREMIUM_ENDPOINT,
    env_var::USE_BEDROCK,
    env_var::AWS_REGION,
    env_var::AWS_PROFILE,
    env_var::BEDROCK_OPUS_MODEL,
    env_var::BEDROCK_SONNET_MODEL,
    env_var::BEDROCK_HAIKU_MODEL,
];

/// The gateway block's name, which is pinned whole rather than a name at a time.
const PROVIDER_BLOCK: &str = "provider";

/// Where the servers a machine may start are listed, and the name `doctor` reports the list by
/// (SERVERS-12).
const SERVER_ALLOW: &str = "mcp.allow";

/// Where the servers it may not start are listed, and the name `doctor` reports that list by.
const SERVER_DENY: &str = "mcp.deny";

/// Where the models a machine may request are listed, and the name `doctor` reports the list by
/// (BACKEND-48).
const MODEL_ALLOW: &str = "models.allow";

/// Where the models it may not request are listed, and the name `doctor` reports that list by.
const MODEL_DENY: &str = "models.deny";

/// Where the network for the programs `run` starts is pinned, and the name `doctor` reports the pin
/// by.
const RUN_NETWORK: &str = "run.network";

/// Where it turns crash reports off, and the name `doctor` reports the pin by (CRASH-4).
const CRASH_REPORTS_KEY: &str = "crashReports";

/// Where it turns retrieval off, and the name `doctor` reports the pin by (RETRIEVE-23).
const RETRIEVAL_KEY: &str = "retrieval.enabled";
/// Where it turns the daily usage ping off, and the name `doctor` reports the pin by.
const USAGE_PING_KEY: &str = "usagePing";

/// Where the rules it refuses are listed, and the name `doctor` reports each list by (PERM-19).
const RULES_DENY: &str = "permissions.deny";

/// Where the rules it asks about are listed.
const RULES_ASK: &str = "permissions.ask";

/// A server as the managed layer compares it with an entry (SERVERS-12).
#[derive(Debug, Clone, Copy)]
pub enum Server<'a> {
    /// A local server, by what it starts: the program as the absolute path a session resolved it
    /// to, then its arguments.
    Local(&'a [String]),
    /// A remote server, by the url it was declared with.
    Remote(&'a str),
    /// A server run inside a container image, by the program as the image names it, then its
    /// arguments. No allow entry names one, since an allow entry names a command on this machine and
    /// the image, which the person chose, decides what is at that path inside it.
    InImage(&'a [String]),
}

/// One entry of `mcp.allow` or `mcp.deny`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// A host, lowercased and without a trailing dot, whose first label may be `*`.
    Host(String),
    /// An argv whose program is an absolute path.
    Command(Vec<String>),
}

impl Rule {
    /// Whether this entry names `server`, whose url's host, where it has one, is `host`.
    fn names(&self, server: Server<'_>, host: Option<&str>) -> bool {
        match (self, server) {
            (Rule::Command(argv), Server::Local(started) | Server::InImage(started)) => {
                argv.as_slice() == started
            }
            (Rule::Host(entry), Server::Remote(_)) => host.is_some_and(|host| {
                match entry.strip_prefix("*.") {
                    // A label and a dot before the rest, so `*.corp.example` is neither
                    // `corp.example` nor `evilcorp.example`.
                    Some(rest) => host
                        .strip_suffix(rest)
                        .is_some_and(|head| head.len() > 1 && head.ends_with('.')),
                    None => host == entry,
                }
            }),
            _ => false,
        }
    }
}

/// Why the managed layer keeps a server from starting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal<'a> {
    /// `mcp.allow` is in force and no entry in it names the server.
    NotAllowed,
    /// This entry of `mcp.deny` names it.
    Denied(&'a Rule),
    /// `mcp.deny` names hosts, and the server's url spells its host in a way no entry can be
    /// compared with.
    HostUnread,
}

/// Why the managed layer refuses a model (BACKEND-48), or why a model that retrieves for itself is
/// refused whatever the layer says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRefusal {
    /// `models.allow` is in force and no entry in it names the model.
    NotAllowed,
    /// `models.deny` names it.
    Denied,
    /// It searches the web before it replies, and its reply is labelled from a context that holds
    /// none of what the search read ([LABEL-8], [BACKEND-19]). No file refuses it: the list is
    /// compiled in ([`crate::provider::Provider::retrieving_models`]).
    ///
    /// [LABEL-8]: ../../../docs/specs/labels.md#LABEL-8
    /// [BACKEND-19]: ../../../docs/specs/backends.md#BACKEND-19
    Retrieves,
}

/// Which models the managed layer lets a machine request, and the file that said so (BACKEND-48).
///
/// Its own type rather than two more fields on [`Managed`], because [`crate::Config`] keeps the
/// answer: a configuration holds resolved values, and the thing a model has to be checked against is
/// this pair of lists together with the file to name in a refusal.
///
/// Nothing said refuses nothing, which is the state on every machine with no such file. Neither list
/// can make a model reachable that was not already, for the reason `allowed` cannot declare a server:
/// a name here is compared with the model a request would carry and adds nothing to any roster.
#[derive(Debug, Clone, Default)]
pub struct Models {
    /// The models it allows, or `None` where it wrote no such list.
    ///
    /// `Some` of an empty list allows none, for the reason an empty gateway block names none.
    allowed: Option<Vec<String>>,
    /// The models it denies, which no allow entry brings back.
    denied: Vec<String>,
    /// The file to name in a refusal, where there is one.
    path: Option<PathBuf>,
}

impl Models {
    /// Why this layer refuses `model`, and the file that refuses it, where it refuses it.
    ///
    /// `model` is a name a request would carry, which is a name after a tier word has been resolved
    /// ([`crate::Config::model_named`]): `opus` is not a model, so a list matched before that
    /// resolution would let `{"model": "opus"}` through whatever either list said.
    ///
    /// A deny entry is read before the allow list, so a model both name is denied. Compared exactly,
    /// trimmed: an inference-profile ARN and a roster slug are both names a service either knows or
    /// does not, and a pattern language here would be a second place to get a near-match wrong.
    pub fn refuses(&self, model: &str) -> Option<(&Path, ModelRefusal)> {
        self.refuses_any(&[model])
    }

    /// As [`Models::refuses`], for a model that is spelled more than one way.
    ///
    /// A gateway model is asked for as `openrouter/z-ai/glm-4.6` and sent to the gateway as
    /// `z-ai/glm-4.6`, and an entry may be written either way. Both lists are compared with
    /// `spellings`. [`Models::refuses_spelled`] is the same check where a deny may name a spelling
    /// an allow may not.
    pub fn refuses_any(&self, spellings: &[&str]) -> Option<(&Path, ModelRefusal)> {
        self.refuses_spelled(spellings, spellings)
    }

    /// A deny entry naming any of `denied_as` refuses the model, and is read before the allow list.
    /// An allow entry permits the model only when it names one of `allowed_as`.
    ///
    /// The two slices differ for a gateway alias. The map key is the person's own settings, so it
    /// can add a refusal and cannot add a permission for a sent id the allow list never named
    /// ([BACKEND-48](../../../docs/specs/backends.md#BACKEND-48)).
    pub fn refuses_spelled(
        &self,
        denied_as: &[&str],
        allowed_as: &[&str],
    ) -> Option<(&Path, ModelRefusal)> {
        let denied_names = || denied_as.iter().map(|name| name.trim());
        let allowed_names = || allowed_as.iter().map(|name| name.trim());
        let refusal = match self
            .denied
            .iter()
            .any(|denied| denied_names().any(|name| denied == name))
        {
            true => Some(ModelRefusal::Denied),
            false => self
                .allowed
                .as_ref()
                .filter(|allowed| {
                    !allowed
                        .iter()
                        .any(|allowed| allowed_names().any(|name| allowed == name))
                })
                .map(|_| ModelRefusal::NotAllowed),
        };
        Some((self.path.as_deref()?, refusal?))
    }

    /// Whether either list was written at all.
    pub fn is_empty(&self) -> bool {
        self.allowed.is_none() && self.denied.is_empty()
    }
}

/// What the managed layer pinned, or nothing where there is no such file.
///
/// Not comparable, because a gateway it pinned may carry a token and [`crate::Secret`] refuses
/// equality. What a test wants of one of these is a field of it rather than the whole.
#[derive(Debug, Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the independent things the file said about keys it may not set: one flag for each"
)]
pub struct Managed {
    /// The pinnable variables the file set, blank ones left out.
    pins: BTreeMap<String, String>,
    /// The gateways it decided, or `None` where it said nothing about them.
    ///
    /// `Some` of an empty list is a file saying there are none, which is how an organisation
    /// refuses a gateway somebody configured for themselves. Absence cannot say that, so the
    /// presence of the block is kept rather than only what was under it.
    gateways: Option<Vec<Provider>>,
    /// The servers it allows, or `None` where it wrote no such list.
    ///
    /// `Some` of an empty list allows none, for the reason an empty gateway block names none.
    /// Neither this nor `denied` can hold a declaration, an approval or a request, so
    /// nothing written in this file can make a server reachable that was not already.
    allowed: Option<Vec<Rule>>,
    /// The servers it denies, which no allow entry brings back.
    denied: Vec<Rule>,
    /// The entries of `mcp.allow` and `mcp.deny` that are neither form, each with the name of the
    /// list it was written in and spelled as the file spelled it, for `doctor` and the start of a
    /// session to report (SERVERS-12).
    ///
    /// Reported rather than dropped in silence, as an unreadable permission rule is (PERM-11): an
    /// administrator whose deny entry is skipped believes a server is refused that starts.
    server_entries_unusable: Vec<(&'static str, String)>,
    /// Which models a machine may request (BACKEND-48).
    ///
    /// Read from this layer for the reason the server lists are: a list of models can only refuse
    /// one, so an administrator naming the approved set takes nothing from the person at the machine
    /// that the pinned account had not taken already. Pinning the three tier words constrains those
    /// three names and no other, which is the gap this closes.
    models: Models,
    /// What it said about the two `permissions` keys that only refuse (PERM-16, PERM-17).
    ///
    /// Read from this layer for the reason the server lists are: neither key can add anything, so an
    /// administrator asking for one takes nothing from the person at the machine. It is not pinned in
    /// the sense the variables are: a caller takes the strictest of this and what the settings layers
    /// said (PERM-18), so a person may ask for either where this file did not.
    narrowing: crate::Narrowing,
    /// The keys it named as something other than a boolean, for `doctor` to report.
    ///
    /// Absence, as it is in every other layer, and reported rather than dropped: an administrator who
    /// quoted `"true"` in a file nobody at the machine can change is the person least likely to find
    /// out the pin does nothing.
    narrowing_unreadable: Vec<&'static str>,
    /// Whether the file wrote `permissions.startInAuto` as `true`, which is not read from this
    /// layer and so decides nothing, for `doctor` to say so (AUTO-1).
    ///
    /// Kept apart from [`Managed::pinned`], since nothing is pinned: an administrator who wrote it
    /// believing it binds would otherwise find no word that it does not.
    start_in_auto_named: bool,
    /// Whether the file wrote `quarantine.enabled` as `true`, which forces quarantine on whatever
    /// the person's own file says (QUARANTINE-1). Only `true` is a pin: a managed file can keep
    /// quarantine on and cannot turn it off.
    quarantine_on: bool,
    /// Whether the file wrote `quarantine.enabled` as `false`, which is not read from this layer and
    /// so decides nothing, for `doctor` to say so (QUARANTINE-1). Kept apart from [`Managed::pinned`]
    /// for the reason `start_in_auto_named` is.
    quarantine_off_named: bool,
    /// Whether the file stated `privateValues`, whatever it holds, which is not read from this
    /// layer and so decides nothing, for `doctor` to say so (CRED-27). Kept apart from
    /// [`Managed::pinned`] for the reason `start_in_auto_named` is. Only the fact is kept: the
    /// entries are values the person typed as private and are not held here.
    private_values_named: bool,
    /// Whether the file stated `autoMode.environment`, whatever it holds, which is not read from
    /// this layer and so decides nothing, for `doctor` to say so (AUTO-5). Kept apart from
    /// [`Managed::pinned`] for the reason `start_in_auto_named` is. Only the fact is kept: the
    /// entries are the person's description of their environment and are not held here.
    auto_environment_named: bool,
    /// Whether the file wrote `acp.slashCommands` as `true`, which is not read from this layer and
    /// so decides nothing, for `doctor` to say so (ACP-13). Kept apart from [`Managed::pinned`] for
    /// the reason `start_in_auto_named` is.
    slash_commands_named: bool,
    /// The `deny` and `ask` rules it wrote (PERM-19).
    ///
    /// Read from this layer for the reason the keys above are: a rule in either list only narrows,
    /// so an administrator naming one takes nothing from the person at the machine that the rule
    /// had not taken. `allow` is not read, since a grant is the person's own (PERM-14).
    rules: crate::settings::ManagedRules,
    /// What it pinned `run.network` to, or `None` where it said nothing.
    ///
    /// Final, unlike the strictest-wins keys above: an administrator who pins `closed` takes the
    /// flag from the person too, and one who pins `open` has said the programs on this machine keep
    /// the network whatever a checkout asks. Anything but the two words is not a pin.
    network: Option<bravebot_sandbox::network::Network>,
    /// Whether the key was there and was neither word, for `doctor` to report for the reason
    /// `narrowing_unreadable` is.
    network_unreadable: bool,
    /// The sandbox mode it pinned, as a floor (SANDBOX-22).
    ///
    /// Read from this layer for the reason the narrowing keys are: an administrator asking for
    /// `strict` takes nothing from the person at the machine. Unlike them it is final, since the
    /// modes are ordered: a request looser than this is refused, and a stricter one is kept.
    sandbox: Option<bravebot_sandbox::SandboxMode>,
    /// Whether it named `sandbox.mode` as something that is not a mode, which pins nothing.
    sandbox_unreadable: bool,
    /// The lists of `sandbox.filesystem` it wrote, one slot to a list in the order of
    /// `FILESYSTEM_LISTS`, and `None` for a list it said nothing about.
    ///
    /// A list it wrote is pinned: a pinned `allowRead` or `allowWrite` replaces the person's, so a
    /// person's entry cannot widen it, and a refusal it wrote is one nothing a person wrote lifts.
    /// `Some` of an empty list pins that list to nothing.
    filesystem: [Option<Vec<String>>; 4],
    /// The lists it gave something other than a list of strings, for `doctor` to report for the
    /// reason `narrowing_unreadable` is.
    filesystem_unreadable: Vec<bravebot_sandbox::rules::List>,
    /// What it wrote of `sandbox.network`'s three host keys (SANDBOX-24).
    ///
    /// A list it wrote is pinned: its `allowedHosts` is the whole allowed set and nothing a person
    /// wrote is added to it, its `deniedHosts` is added to theirs and nothing lifts it, and its
    /// `onUnlisted` is the answer whatever a person said. `Some` of an empty `allowedHosts` pins a
    /// list that refuses every host.
    hosts: crate::sandbox_network::Hosts,
    /// The host keys it gave a value they cannot read, which pin nothing.
    hosts_unreadable: Vec<&'static str>,
    /// Which of `crashReports` (CRASH-4), `retrieval.enabled` (RETRIEVE-23) and `usagePing` it
    /// wrote as `false`, in that order.
    ///
    /// Read from this layer for the reason the keys above are: a key that can only turn a report
    /// off takes nothing from the person at the machine, so an administrator asking for it is not
    /// choosing for them, and turning retrieval off sends nothing anywhere. Only `false` is a pin.
    /// `true` is not read, since this layer cannot turn on what the person turned off, and
    /// retrieval on would send a person's conversation to another service on a choice that is not
    /// theirs. A value that is not a boolean is absence, as it is in the person's own file, and
    /// `retrieval_unreadable` carries it to `doctor`.
    turned_off: Vec<&'static str>,
    /// Whether `retrieval` was written as something that cannot hold the pin, for `doctor` to report
    /// for the reason `narrowing_unreadable` is (RETRIEVE-23).
    ///
    /// That is a value that is not a block, or a block whose `enabled` is not a boolean. A block
    /// with no `enabled` is not this: it says nothing about the switch.
    retrieval_unreadable: bool,
    /// The keys the file wrote twice in one object, by path, for `doctor` to report (BACKEND-36).
    ///
    /// The file is read as [`crate::settings`] reads a repeat, so a second `models` block cannot
    /// erase what the first refused. Reported for the reason `narrowing_unreadable` is: an
    /// administrator who pasted two snippets into one file is the person least likely to be told by
    /// the machine it binds. Paths only, never values.
    repeated: Vec<String>,
    /// The file, where there is one there at all.
    ///
    /// Recorded for a file that exists rather than for one that was understood, so that a report can
    /// distinguish a file nobody wrote from one that was found and honoured nothing. Those are
    /// different problems and only the second has a remedy.
    path: Option<PathBuf>,
}

/// Where the managed layer is read from on this platform, whether or not anything is there.
///
/// Public so that a report explaining a pin can name the file, and so an administrator reading the
/// documentation is told one path rather than three.
pub fn managed_file() -> PathBuf {
    Path::new(MANAGED_DIR).join(MANAGED_FILE)
}

#[cfg(all(feature = "test-hosts", debug_assertions))]
thread_local! {
    /// The file a test made the managed layer of the calling thread, where one did.
    static FILE_ON_THIS_THREAD: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// The file [`Managed::load`] reads: the machine's, or in a build with the `test-hosts` feature the
/// one a test named for this thread.
fn file_in_force() -> PathBuf {
    #[cfg(all(feature = "test-hosts", debug_assertions))]
    if let Some(file) = FILE_ON_THIS_THREAD.with(|held| held.borrow().clone()) {
        return file;
    }
    managed_file()
}

/// Makes `file` the managed layer [`Managed::load`] reads on the calling thread, until the value it
/// returns is dropped, so a test can put a managed file in front of a front end that reads the
/// machine's layer itself. The machine's file is at a fixed path ([`MANAGED_DIR`]) that no test can
/// write.
///
/// It exists in a build with the `test-hosts` feature, which a release build refuses, and is no
/// variable, setting or flag: nothing outside the code of a test names the file, and a thread that
/// did not call this reads the machine's file.
#[cfg(all(feature = "test-hosts", debug_assertions))]
#[must_use = "the file is the managed layer only until this is dropped"]
pub fn managed_file_on_this_thread(file: &Path) -> ManagedFileOnThisThread {
    let previous = FILE_ON_THIS_THREAD.with(|held| held.replace(Some(file.to_path_buf())));
    ManagedFileOnThisThread { previous }
}

/// What [`managed_file_on_this_thread`] returns: the thread reads the machine's file again, or the
/// file it read before, when this is dropped.
#[cfg(all(feature = "test-hosts", debug_assertions))]
pub struct ManagedFileOnThisThread {
    previous: Option<PathBuf>,
}

#[cfg(all(feature = "test-hosts", debug_assertions))]
impl Drop for ManagedFileOnThisThread {
    fn drop(&mut self) {
        let previous = self.previous.take();
        FILE_ON_THIS_THREAD.with(|held| *held.borrow_mut() = previous);
    }
}

impl Managed {
    /// Every pin in force on this machine.
    pub fn load() -> Self {
        Self::at(&file_in_force())
    }

    /// As [`Managed::load`], for a named file, so a test needs no machine-level one.
    ///
    /// Not reachable from a variable, deliberately: see [`MANAGED_DIR`].
    pub fn at(path: &Path) -> Self {
        let found = path.exists().then(|| path.to_path_buf());
        let Some(root) = crate::settings::read(path) else {
            return Self {
                path: found,
                ..Self::default()
            };
        };
        let layer = Settings::from_map(&root);
        let (narrowing, narrowing_unreadable) = crate::settings::narrowing_stated(&root);
        let (network, network_unreadable) = match crate::settings::network_word(&root) {
            crate::settings::NetworkStated::Word(network) => (Some(network), false),
            crate::settings::NetworkStated::Unreadable => (None, true),
            crate::settings::NetworkStated::Absent => (None, false),
        };
        let sandbox = crate::sandbox::stated(&root);
        let (filesystem, filesystem_unreadable) = filesystem_stated(&root);
        let mut server_entries_unusable = Vec::new();
        let mut read_server_list = |key: &str, name: &'static str| {
            let (kept, skipped) = rules(server_list(&root, key)?);
            server_entries_unusable.extend(skipped.into_iter().map(|entry| (name, entry)));
            Some(kept)
        };
        let allowed = read_server_list("allow", SERVER_ALLOW);
        let denied = read_server_list("deny", SERVER_DENY).unwrap_or_default();
        let mut hosts = crate::sandbox_network::Hosts::default();
        let mut hosts_unreadable = Vec::new();
        {
            let mut misshapen = Vec::new();
            hosts.absorb(&root, Some(path), true, &mut Vec::new(), &mut misshapen);
            hosts_unreadable.extend(misshapen.into_iter().map(|(_, key)| key));
        }
        Self {
            repeated: root.repeated().to_vec(),
            narrowing,
            narrowing_unreadable,
            start_in_auto_named: layer.start_in_auto(),
            quarantine_on: crate::settings::quarantine_stated(&root) == Some(true),
            quarantine_off_named: crate::settings::quarantine_stated(&root) == Some(false),
            private_values_named: root.get("privateValues").is_some(),
            auto_environment_named: states_auto_environment(&root),
            slash_commands_named: layer.slash_commands(),
            turned_off: [
                (CRASH_REPORTS_KEY, root.get(CRASH_REPORTS_KEY)),
                (
                    RETRIEVAL_KEY,
                    root.get("retrieval").and_then(|block| block.get("enabled")),
                ),
                (USAGE_PING_KEY, root.get(USAGE_PING_KEY)),
            ]
            .into_iter()
            .filter(|(_, value)| *value == Some(&serde_json::Value::Bool(false)))
            .map(|(key, _)| key)
            .collect(),
            retrieval_unreadable: match root.get("retrieval") {
                None => false,
                Some(serde_json::Value::Object(block)) => block
                    .get("enabled")
                    .is_some_and(|enabled| !enabled.is_boolean()),
                Some(_) => true,
            },
            rules: crate::settings::managed_rules(&root),
            hosts,
            hosts_unreadable,
            network,
            network_unreadable,
            sandbox: match sandbox {
                crate::sandbox::Stated::Mode(mode) => Some(mode),
                _ => None,
            },
            sandbox_unreadable: sandbox == crate::sandbox::Stated::Unreadable,
            filesystem,
            filesystem_unreadable,
            pins: PINNABLE
                .iter()
                .filter_map(|name| {
                    let value = layer.get(name)?.trim();
                    match value.is_empty() {
                        // A blank is how somebody comments a line out, the same reading the rest of
                        // this configuration gives one, so it pins nothing rather than pinning the
                        // empty string.
                        true => None,
                        false => Some(((*name).to_string(), value.to_string())),
                    }
                })
                .collect(),
            // A block, and not merely a name. Anything else under `provider` is a mistyped file
            // rather than a decision about gateways, and reading it as one would take away every
            // gateway on the machine on the strength of a stray `null`.
            gateways: matches!(root.get(PROVIDER_BLOCK), Some(serde_json::Value::Object(_)))
                .then(|| approved(layer.providers())),
            allowed,
            denied,
            server_entries_unusable,
            models: Models {
                allowed: named_list(&root, "allow").map(names),
                denied: named_list(&root, "deny").map(names).unwrap_or_default(),
                path: Some(path.to_path_buf()),
            },
            // Read, so there, whatever `exists` said a moment ago: a refusal always has a file to
            // name.
            path: Some(path.to_path_buf()),
        }
    }

    /// What the managed layer pinned this name to, if it pinned it.
    ///
    /// Answering is the whole of the pin: a caller that gets a value here consults nothing else for
    /// that name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.pins.get(name).map(String::as_str)
    }

    /// The gateways in force, or `None` where the managed layer said nothing about them.
    pub fn gateways(&self) -> Option<&[Provider]> {
        self.gateways.as_deref()
    }

    /// Which models this layer lets a machine request (BACKEND-48).
    ///
    /// Handed on whole rather than asked a model at a time, because the caller that has to answer is
    /// [`crate::Config`]: this layer is read once at startup and the question is asked of every model
    /// a run settles on afterwards.
    pub fn models(&self) -> &Models {
        &self.models
    }

    /// The file that keeps `server` from starting and why, where this layer keeps it from starting
    /// (SERVERS-12).
    ///
    /// The alias is not compared, because the person declaring a server chooses it. A deny entry
    /// is read before the allow list, so a server both name is denied. A server in an image is
    /// matched by a deny entry as a local one is, and by no allow entry.
    pub fn refuses(&self, server: Server<'_>) -> Option<(&Path, Refusal<'_>)> {
        let host = match server {
            Server::Remote(url) => plain_host(url),
            Server::Local(_) | Server::InImage(_) => None,
        };
        let refusal = match self
            .denied
            .iter()
            .find(|rule| rule.names(server, host.as_deref()))
        {
            Some(rule) => Some(Refusal::Denied(rule)),
            None if matches!(server, Server::Remote(_))
                && host.is_none()
                && self.denied.iter().any(|rule| matches!(rule, Rule::Host(_))) =>
            {
                Some(Refusal::HostUnread)
            }
            None => self
                .allowed
                .as_ref()
                .filter(|allowed| {
                    matches!(server, Server::InImage(_))
                        || !allowed
                            .iter()
                            .any(|rule| rule.names(server, host.as_deref()))
                })
                .map(|_| Refusal::NotAllowed),
        };
        Some((self.path.as_deref()?, refusal?))
    }

    /// What this layer said about the two `permissions` keys that only refuse.
    ///
    /// Answering is not the whole of it, unlike [`Managed::get`]: a caller takes
    /// [`crate::Narrowing::strictest`] of this and what the settings layers said, because a key that
    /// can only refuse is one every layer may ask for (PERM-18).
    pub fn narrowing(&self) -> crate::Narrowing {
        self.narrowing
    }

    /// The `deny` and `ask` rules it wrote, which [`Settings::under`] adds to every layer's own.
    pub(crate) fn rules(&self) -> &crate::settings::ManagedRules {
        &self.rules
    }

    /// The sandbox mode it pinned, which no flag or settings file may loosen (SANDBOX-22).
    pub fn sandbox(&self) -> Option<bravebot_sandbox::SandboxMode> {
        self.sandbox
    }

    /// Whether it named `sandbox.mode` as something that is not a mode, which pins nothing.
    pub fn sandbox_unreadable(&self) -> bool {
        self.sandbox_unreadable
    }

    /// Whether this layer turned crash reports off, which the person's own file cannot undo
    /// (CRASH-4).
    pub fn crash_reports_off(&self) -> bool {
        self.turned_off.contains(&CRASH_REPORTS_KEY)
    }

    /// Whether this layer turned retrieval off, which the person's own file cannot undo
    /// (RETRIEVE-23).
    pub fn retrieval_off(&self) -> bool {
        self.turned_off.contains(&RETRIEVAL_KEY)
    }

    /// Whether the file wrote `retrieval` as something other than a block holding a boolean
    /// `enabled`, which pins nothing (RETRIEVE-23).
    pub fn retrieval_unreadable(&self) -> bool {
        self.retrieval_unreadable
    }

    /// Whether the file named `permissions.startInAuto`, which a managed file cannot set: which
    /// sessions open in auto is the person's to say (AUTO-1).
    pub fn names_start_in_auto(&self) -> bool {
        self.start_in_auto_named
    }

    /// Whether the file pinned quarantine on with `quarantine.enabled: true`, which nothing the
    /// person's own file says turns off (QUARANTINE-1).
    pub fn quarantine_on(&self) -> bool {
        self.quarantine_on
    }

    /// Whether the file named `quarantine.enabled` as `false`, which a managed file cannot do:
    /// turning quarantine off is the person's to say in their own settings file (QUARANTINE-1).
    pub fn names_quarantine_off(&self) -> bool {
        self.quarantine_off_named
    }

    /// Whether the file stated `privateValues`, whatever it holds, which a managed file cannot
    /// do: which values are private is the person's to say (CRED-27). An empty list, a list with no
    /// usable entry and a value that is not an array are named too, since the administrator who
    /// wrote the key believes it binds.
    pub fn names_private_values(&self) -> bool {
        self.private_values_named
    }

    /// Whether the file stated `autoMode.environment`, whatever it holds, which a managed file
    /// cannot do: what the classifier is told about the person's environment is the person's to say
    /// (AUTO-5). An empty list and a value that is not an array are named too, since the
    /// administrator who wrote the key believes it binds.
    pub fn names_auto_environment(&self) -> bool {
        self.auto_environment_named
    }

    /// Whether the file named `acp.slashCommands` as `true`, which a managed file cannot set: which
    /// editors may use the slash commands is the person's to say (ACP-13).
    pub fn names_slash_commands(&self) -> bool {
        self.slash_commands_named
    }

    /// Whether this layer turned the daily usage ping off, which nothing a person sets can undo.
    pub fn usage_ping_off(&self) -> bool {
        self.turned_off.contains(&USAGE_PING_KEY)
    }

    /// The keys it named as something other than a boolean, which are absence.
    pub fn narrowing_unreadable(&self) -> impl Iterator<Item = &str> {
        self.narrowing_unreadable.iter().copied()
    }

    /// What this layer pinned the network for `run`'s programs to, which no flag and no settings
    /// file changes.
    pub fn network(&self) -> Option<bravebot_sandbox::network::Network> {
        self.network
    }

    /// Whether the file named `run.network` as neither `open` nor `closed`, which is read as
    /// `closed` (SANDBOX-20).
    pub fn network_unreadable(&self) -> bool {
        self.network_unreadable
    }

    /// What this layer pinned `list` of `sandbox.filesystem` to, or `None` where it said nothing.
    pub fn filesystem(&self, list: bravebot_sandbox::rules::List) -> Option<&[String]> {
        let slot = crate::settings::FILESYSTEM_LISTS
            .iter()
            .position(|held| *held == list)?;
        self.filesystem[slot].as_deref()
    }

    /// The lists of `sandbox.filesystem` the file gave something other than a list of strings,
    /// which pin nothing.
    pub fn filesystem_unreadable(&self) -> impl Iterator<Item = bravebot_sandbox::rules::List> {
        self.filesystem_unreadable.iter().copied()
    }

    /// What this layer wrote of `sandbox.network`'s host keys, which pin the list (SANDBOX-24).
    pub fn sandbox_hosts(&self) -> &crate::sandbox_network::Hosts {
        &self.hosts
    }

    /// The host keys the file gave a value they cannot read, which pin nothing.
    pub fn sandbox_hosts_unreadable(&self) -> impl Iterator<Item = &'static str> {
        self.hosts_unreadable.iter().copied()
    }

    /// The entries of `mcp.allow` and `mcp.deny` that are neither a host nor a command, each with
    /// the list it was written in and as the file spelled it (SERVERS-12).
    ///
    /// They allow and refuse nothing. A deny list holding one is named by [`Managed::pinned`] all
    /// the same, since the administrator wrote it as a pin.
    pub fn server_entries_unusable(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.server_entries_unusable
            .iter()
            .map(|(list, entry)| (*list, entry.as_str()))
    }

    /// The names it pinned, for `doctor` to report.
    ///
    /// Names rather than values, for the reason the settings report gives: everyone on the machine
    /// can read this file, so the value is not the interesting half. A name in this list is the
    /// answer to why nothing a person sets is changing it.
    pub fn pinned(&self) -> impl Iterator<Item = &str> {
        self.pins
            .keys()
            .map(String::as_str)
            .chain(self.gateways.is_some().then_some(PROVIDER_BLOCK))
            .chain(self.allowed.is_some().then_some(SERVER_ALLOW))
            .chain(
                (!self.denied.is_empty()
                    || self
                        .server_entries_unusable
                        .iter()
                        .any(|(list, _)| *list == SERVER_DENY))
                .then_some(SERVER_DENY),
            )
            .chain(self.models.allowed.is_some().then_some(MODEL_ALLOW))
            .chain((!self.models.denied.is_empty()).then_some(MODEL_DENY))
            .chain(self.narrowing.named())
            .chain(self.turned_off.iter().copied())
            .chain(
                self.quarantine_on
                    .then_some(crate::settings::QUARANTINE_KEY),
            )
            .chain((!self.rules.deny.is_empty()).then_some(RULES_DENY))
            .chain((!self.rules.ask.is_empty()).then_some(RULES_ASK))
            .chain(self.network.is_some().then_some(RUN_NETWORK))
            .chain(self.sandbox.is_some().then_some("sandbox.mode"))
            .chain(self.hosts.keys())
            .chain(
                crate::settings::FILESYSTEM_LISTS
                    .into_iter()
                    .zip(self.filesystem.iter())
                    .filter(|(_, pinned)| pinned.is_some())
                    .map(|(list, _)| list.setting()),
            )
    }

    /// The file, where there is one there at all, read or not.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The keys the file wrote twice in one object, by path such as `models` or `permissions.deny`
    /// (BACKEND-36), for `doctor` to name.
    pub fn repeated_keys(&self) -> impl Iterator<Item = &str> {
        self.repeated.iter().map(String::as_str)
    }

    /// Whether anything is pinned at all.
    pub fn is_empty(&self) -> bool {
        self.pinned().next().is_none()
    }
}

/// The gateways as this layer may state them.
///
/// A gateway entry has a field for a credential and one for the file holding it, and this file gets
/// to use neither. Everyone on the machine can read the managed layer, by design, so a token in it
/// is a token handed to every account rather than one held by its owner. The layer also names the
/// host a token goes to, so a file it named would let it choose which file's content is sent there.
/// Naming a variable for the credential still works and is the form the gateway block recommends.
///
/// A whole-value `{env:NAME}` in the host or in a model id is dropped with those credentials. The
/// pin is resolved from this file alone, and a variable the person exports would name the host
/// their stored key is sent to. A host or a model written as a literal stays.
///
/// Dropped rather than refused, because an entry that names a host is worth honouring: what a
/// stripped token costs is a gateway that has to be given its credential another way, and the
/// service says so on the first request. An entry whose host was the variable names no host.
fn approved(gateways: &[Provider]) -> Vec<Provider> {
    gateways
        .iter()
        .filter_map(|gateway| {
            if crate::provider::env_reference(&gateway.base_url).is_some() {
                return None;
            }
            let mut gateway = gateway.clone();
            gateway.api_key = None;
            gateway.key_file = None;
            gateway
                .models
                .retain(|model| crate::provider::env_reference(&model.id).is_none());
            Some(gateway)
        })
        .collect()
}

/// The sandbox filesystem lists a file states, one slot to a list, and the lists it states as
/// something that is not a list of strings.
fn filesystem_stated(
    root: &serde_json::Map<String, serde_json::Value>,
) -> ([Option<Vec<String>>; 4], Vec<bravebot_sandbox::rules::List>) {
    let mut filesystem: [Option<Vec<String>>; 4] = Default::default();
    let mut unreadable = Vec::new();
    for (slot, list) in crate::settings::FILESYSTEM_LISTS.into_iter().enumerate() {
        match crate::settings::filesystem_list(root, list) {
            crate::settings::ListStated::Absent => {}
            crate::settings::ListStated::Entries(entries) => filesystem[slot] = Some(entries),
            crate::settings::ListStated::Unreadable => unreadable.push(list),
        }
    }
    (filesystem, unreadable)
}

/// Whether the file states `autoMode.environment`, whatever it holds.
fn states_auto_environment(root: &serde_json::Map<String, serde_json::Value>) -> bool {
    root.get("autoMode")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|block| block.contains_key("environment"))
}

/// The entries of `mcp.allow` or `mcp.deny`, where that key holds a list.
///
/// Anything else there is a mistyped file rather than a decision, on the footing a stray value
/// under `provider` is one.
fn server_list<'a>(
    root: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<&'a [serde_json::Value]> {
    match root.get("mcp").and_then(|block| block.get(key)) {
        Some(serde_json::Value::Array(entries)) => Some(entries),
        _ => None,
    }
}

/// The entries of `models.allow` or `models.deny`, where that key holds a list.
///
/// Anything else there is a mistyped file rather than a decision, on the footing [`server_list`]
/// reads its own keys: a stray `null` under `models` must not take every model on the machine away.
fn named_list<'a>(
    root: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<&'a [serde_json::Value]> {
    match root.get("models").and_then(|block| block.get(key)) {
        Some(serde_json::Value::Array(entries)) => Some(entries),
        _ => None,
    }
}

/// The entries of a model list that are names, and nothing else.
///
/// A name is a non-blank string, trimmed. Anything else is skipped rather than spoiling the list, on
/// the footing [`rules`] skips an entry in neither form: in an allow list that allows less, and in a
/// deny list it denies nothing.
fn names(entries: &[serde_json::Value]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            serde_json::Value::String(name) if !name.trim().is_empty() => {
                Some(name.trim().to_string())
            }
            _ => None,
        })
        .collect()
}

/// The entries of a list that are one of the two forms, and then the ones that are neither, spelled
/// as the file spelled them.
///
/// An entry is an object with one key, `host` or `command`. Any other is skipped rather than
/// spoiling the list: in an allow list that allows less, and in a deny list it denies nothing. The
/// skipped ones are returned so that they are reported (SERVERS-12).
fn rules(entries: &[serde_json::Value]) -> (Vec<Rule>, Vec<String>) {
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    for entry in entries {
        let rule = entry
            .as_object()
            .filter(|entry| entry.len() == 1)
            .and_then(|object| match (object.get("host"), object.get("command")) {
                (Some(serde_json::Value::String(host)), None) => host_rule(host).map(Rule::Host),
                (None, Some(serde_json::Value::Array(argv))) => {
                    command_rule(argv).map(Rule::Command)
                }
                _ => None,
            });
        match rule {
            Some(rule) => kept.push(rule),
            None => skipped.push(entry.to_string()),
        }
    }
    (kept, skipped)
}

/// A host entry, where it is a plain host whose first label may be `*`.
///
/// `*` is a whole label and only the first one: an entry that could match inside a label would be
/// one a person could satisfy with a name they registered.
///
/// An IPv6 address written without brackets is read as the bracketed one, since a url spells it no
/// other way and an unbracketed address can mean nothing else.
fn host_rule(written: &str) -> Option<String> {
    let written = written.trim();
    if written.parse::<std::net::Ipv6Addr>().is_ok() {
        return Some(format!("[{}]", written.to_ascii_lowercase()));
    }
    match written.strip_prefix("*.") {
        Some(rest) => plain(rest)
            .filter(|name| !name.starts_with('['))
            .map(|name| format!("*.{name}")),
        None => plain(written),
    }
}

/// A command entry, where every word is a string and the program is an absolute path.
///
/// Absolute, because a session compares the path it resolved the program to, and a bare name is
/// no path any session resolves to.
fn command_rule(argv: &[serde_json::Value]) -> Option<Vec<String>> {
    let argv: Vec<String> = argv
        .iter()
        .map(|word| word.as_str().map(str::to_string))
        .collect::<Option<_>>()?;
    argv.first()
        .is_some_and(|program| Path::new(program).is_absolute())
        .then_some(argv)
}

/// The host a remote server's url names, where it is spelled plainly, and `None` where it is not.
///
/// Plain on purpose. The HTTP client reads the url with its own parser, and a host read here that
/// differed from the one it connects to would let a url match an entry it does not go to: a
/// backslash, a percent escape or a letter outside the ones a DNS name is spelled in is where two
/// parsers part. Such a url names no host, which no allow entry matches and no deny list naming a
/// host lets through.
fn plain_host(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match authority.strip_prefix('[') {
        Some(bracketed) => {
            let (address, port) = bracketed.split_once(']')?;
            (&authority[..address.len() + 2], port)
        }
        None => authority
            .find(':')
            .map_or((authority, ""), |at| authority.split_at(at)),
    };
    let port = match port.strip_prefix(':') {
        Some(digits) => digits.bytes().all(|b| b.is_ascii_digit()),
        None => port.is_empty(),
    };
    port.then(|| plain(host)).flatten()
}

/// `written` lowercased with one trailing dot dropped, where it is a name in the letters a DNS name
/// is spelled in or an address in brackets, and `None` where it is anything else.
fn plain(written: &str) -> Option<String> {
    let lower = written.to_ascii_lowercase();
    if let Some(address) = lower
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        let address = !address.is_empty()
            && address
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.');
        return address.then_some(lower);
    }
    let name = lower.strip_suffix('.').unwrap_or(&lower);
    let labelled = !name.is_empty()
        && name.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    labelled.then(|| name.to_string())
}

/// A managed layer written into a scratch directory, the real path being root's.
///
/// Outside the test module below so the resolution tests in [`crate`] can write one without a
/// second spelling of the file's name.
#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "a scratch directory that cannot be written is a broken test, and the message names it"
)]
pub(crate) fn scratch(name: &str, text: &str) -> Managed {
    let dir = crate::testutil::scratch_dir(name);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let path = dir.join(MANAGED_FILE);
    std::fs::write(&path, text).expect("a managed file");
    Managed::at(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layer exists to make an approved host the only host, so the name that decides which host
    /// is reached has to be one it can answer for.
    #[test]
    fn an_endpoint_is_pinnable() {
        let managed = scratch(
            "managed-endpoint",
            r#"{"env": {"BRAVE_AI_CHAT_ENDPOINT": "https://approved.example"}}"#,
        );
        assert_eq!(
            managed.get(env_var::ENDPOINT),
            Some("https://approved.example")
        );
        assert_eq!(
            managed.pinned().collect::<Vec<_>>(),
            vec![env_var::ENDPOINT]
        );
    }

    /// A pin of the network is read from the managed file, named by `doctor`, and a word that is
    /// neither `open` nor `closed` pins nothing and says so.
    #[test]
    fn the_network_is_pinnable() {
        use bravebot_sandbox::network::Network;
        let closed = scratch(
            "managed-network-closed",
            r#"{"run": {"network": "closed"}}"#,
        );
        assert_eq!(closed.network(), Some(Network::Closed));
        assert!(closed.pinned().any(|name| name == "run.network"));
        let open = scratch("managed-network-open", r#"{"run": {"network": "open"}}"#);
        assert_eq!(open.network(), Some(Network::Open));
        let unreadable = scratch("managed-network-bad", r#"{"run": {"network": "off"}}"#);
        assert_eq!(unreadable.network(), None);
        assert!(unreadable.network_unreadable());
        assert!(!unreadable.pinned().any(|name| name == "run.network"));
    }

    /// A list of `sandbox.filesystem` is pinned by being written, an empty one included, `doctor`
    /// names each by its key, and one that is not a list of strings pins nothing and says so.
    #[test]
    fn the_filesystem_lists_are_pinnable() {
        use bravebot_sandbox::rules::List;
        let layer = scratch(
            "managed-filesystem",
            r#"{"sandbox": {"filesystem": {"allowWrite": [], "denyRead": ["/etc/secret"], "denyWrite": "x"}}}"#,
        );
        assert_eq!(layer.filesystem(List::AllowWrite), Some(&[][..]));
        assert_eq!(
            layer.filesystem(List::DenyRead),
            Some(&["/etc/secret".to_string()][..])
        );
        assert_eq!(layer.filesystem(List::AllowRead), None);
        assert_eq!(layer.filesystem(List::DenyWrite), None);
        assert_eq!(
            layer.filesystem_unreadable().collect::<Vec<_>>(),
            vec![List::DenyWrite]
        );
        let pinned: Vec<&str> = layer.pinned().collect();
        assert!(
            pinned.contains(&"sandbox.filesystem.allowWrite"),
            "{pinned:?}"
        );
        assert!(
            pinned.contains(&"sandbox.filesystem.denyRead"),
            "{pinned:?}"
        );
        assert!(
            !pinned.contains(&"sandbox.filesystem.denyWrite"),
            "{pinned:?}"
        );
    }

    /// The set is the clause's list and no other: a name dropped from it leaves an administrator
    /// unable to pin where that request goes, and one added widens the layer past destinations.
    #[test]
    fn every_name_the_clause_lists_is_pinnable_and_the_set_holds_no_other() {
        let listed = [
            "BRAVE_AI_CHAT_ENDPOINT",
            "BRAVE_AI_CHAT_PREMIUM_ENDPOINT",
            "BRAVEBOT_USE_BEDROCK",
            "AWS_REGION",
            "AWS_PROFILE",
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        ];
        let env: String = listed
            .iter()
            .map(|name| format!(r#""{name}": "pinned-value""#))
            .collect::<Vec<_>>()
            .join(",");
        let managed = scratch("managed-every-name", &format!(r#"{{"env": {{{env}}}}}"#));

        for name in listed {
            assert_eq!(
                managed.get(name),
                Some("pinned-value"),
                "{name} is pinnable"
            );
        }
        let mut pinned: Vec<&str> = managed.pinned().collect();
        pinned.sort_unstable();
        let mut expected = listed.to_vec();
        expected.sort_unstable();
        assert_eq!(pinned, expected);
    }

    /// The path is a literal for the platform, so a different directory means a different file
    /// answers for the machine.
    #[test]
    fn the_file_is_read_from_the_directory_the_platform_reserves() {
        let expected = if cfg!(target_os = "macos") {
            "/Library/Application Support/bravebot/managed.json"
        } else if cfg!(windows) {
            r"C:\ProgramData\bravebot\managed.json"
        } else {
            "/etc/bravebot/managed.json"
        };
        assert_eq!(managed_file(), Path::new(expected));
    }

    /// A test names the managed file for its own thread, so a front end that reads the machine's
    /// layer can be tested with a file of the test's own: [`Managed::load`] reads that file on the
    /// thread that named it, reads the machine's file on every other thread, and reads the machine's
    /// file again once the guard is dropped, the earlier file where the guards nest.
    ///
    /// Rejects a seam that is process-wide, so one test's file answers for another test's thread, and
    /// one that outlives its guard.
    #[cfg(all(feature = "test-hosts", debug_assertions))]
    #[test]
    fn a_test_names_the_managed_file_for_its_own_thread_only() {
        let directory = std::env::temp_dir().join(format!(
            "bravebot-managed-thread-seam-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        let (outer, inner) = (directory.join("outer.json"), directory.join("inner.json"));
        std::fs::write(&outer, r#"{"retrieval": "false"}"#).expect("a file");
        std::fs::write(&inner, r#"{"models": {}, "models": {}}"#).expect("a file");
        let on_the_machine = Managed::load().path().map(Path::to_path_buf);

        let outer_guard = managed_file_on_this_thread(&outer);
        assert_eq!(Managed::load().path(), Some(outer.as_path()));
        assert!(Managed::load().retrieval_unreadable());
        {
            let _inner_guard = managed_file_on_this_thread(&inner);
            assert_eq!(Managed::load().path(), Some(inner.as_path()));
            assert!(!Managed::load().retrieval_unreadable());
        }
        assert_eq!(
            Managed::load().path(),
            Some(outer.as_path()),
            "the inner guard did not give the earlier file back"
        );
        let elsewhere = std::thread::spawn(|| Managed::load().path().map(Path::to_path_buf))
            .join()
            .expect("the thread ran");
        assert_eq!(
            elsewhere, on_the_machine,
            "another thread read the file this thread named"
        );
        drop(outer_guard);
        assert_eq!(
            Managed::load().path().map(Path::to_path_buf),
            on_the_machine,
            "the machine's file is not read again after the guard"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A layer that can pin anything is a layer somebody uses to pin a preference. What an
    /// organisation and an individual can disagree about is where a request goes, so nothing else
    /// is read, however the file spells it.
    #[test]
    fn a_name_outside_the_pinnable_set_pins_nothing() {
        let managed = scratch(
            "managed-unpinnable",
            r#"{
                "model": "a-model",
                "effort": "max",
                "editorMode": "vim",
                "keybindings": {"stash": "ctrl-s"},
                "env": {
                    "SERVICES_KEY_AICHAT": "a-key",
                    "BRAVE_SERVICES_KEY_ID": "a-key-id",
                    "BRAVEBOT_CONTEXT_BUDGET": "4096",
                    "BRAVEBOT_SUBPROCESS_ENV_SCRUB": "0"
                }
            }"#,
        );
        assert!(managed.is_empty(), "nothing in that file may be pinned");
        for name in [
            env_var::SIGNING_KEY,
            env_var::KEY_ID,
            env_var::CONTEXT_BUDGET,
            env_var::SUBPROCESS_ENV_SCRUB,
            env_var::BEDROCK_BEARER_TOKEN,
            "model",
            // How hard a model thinks is what it costs and how long it takes, not where the request
            // goes, so it is a preference on the footing the theme is one (BACKEND-43).
            "effort",
        ] {
            assert_eq!(managed.get(name), None, "{name} is not pinnable");
        }
    }

    /// PERM-16 and PERM-17: the two `permissions` keys that only refuse may be pinned, on the
    /// reasoning the server lists are read for. The failure this rejects is treating them as
    /// preferences, which is what the test above does to every name that is not pinnable, and which
    /// would leave an administrator with nothing to write.
    #[test]
    fn the_two_keys_that_only_refuse_are_pinnable() {
        let managed = scratch(
            "managed-narrowing",
            r#"{"permissions": {"readsStayInWorkspace": true, "bypassUnreachable": true}}"#,
        );
        assert!(managed.narrowing().keeps_reads_in_the_workspace());
        assert!(managed.narrowing().makes_bypass_unreachable());
        assert_eq!(
            managed.pinned().collect::<Vec<_>>(),
            vec![
                "permissions.readsStayInWorkspace",
                "permissions.bypassUnreachable"
            ]
        );
        assert!(!managed.is_empty());
    }

    /// The reading every layer gives these keys, here too: anything that is not a boolean is
    /// absence, and it is named so that an administrator who quoted `"true"` in a file nobody at the
    /// machine can edit is told the pin does nothing.
    #[test]
    fn a_pinned_refusal_that_is_not_a_boolean_is_absence_and_is_named() {
        let managed = scratch(
            "managed-narrowing-unreadable",
            r#"{"permissions": {"bypassUnreachable": "true"}}"#,
        );
        assert!(managed.narrowing().is_empty(), "a quoted value was obeyed");
        assert_eq!(
            managed.narrowing_unreadable().collect::<Vec<_>>(),
            vec![crate::Narrowing::BYPASS_UNREACHABLE]
        );
    }

    /// CRASH-4: `crashReports: false` is a pin and is named among them. `true` and a value that is
    /// not a boolean pin nothing, so the layer can only turn reports off.
    #[test]
    fn a_managed_crash_reports_false_is_a_pin_and_nothing_else_is() {
        let off = scratch("managed-crash-off", r#"{"crashReports": false}"#);
        assert!(off.crash_reports_off());
        assert_eq!(off.pinned().collect::<Vec<_>>(), vec!["crashReports"]);
        for (name, text) in [
            ("on", r#"{"crashReports": true}"#),
            ("quoted", r#"{"crashReports": "false"}"#),
            ("absent", "{}"),
        ] {
            let managed = scratch(&format!("managed-crash-{name}"), text);
            assert!(!managed.crash_reports_off(), "{text}");
            assert!(managed.is_empty(), "{text}");
        }
    }

    /// RETRIEVE-23: `retrieval.enabled: false` is a pin and is named among them. `true` and a value
    /// that is not a boolean pin nothing, so the layer can only turn retrieval off. A value that
    /// cannot be the pin is carried out to be reported, and one that can be, or that names nothing
    /// about the switch, is not.
    #[test]
    fn a_managed_retrieval_false_is_a_pin_and_nothing_else_is() {
        let off = scratch(
            "managed-retrieval-off",
            r#"{"retrieval": {"enabled": false}}"#,
        );
        assert!(off.retrieval_off());
        assert!(!off.retrieval_unreadable());
        assert_eq!(off.pinned().collect::<Vec<_>>(), vec!["retrieval.enabled"]);
        for (name, text, unreadable) in [
            ("on", r#"{"retrieval": {"enabled": true}}"#, false),
            ("quoted", r#"{"retrieval": {"enabled": "false"}}"#, true),
            ("null", r#"{"retrieval": {"enabled": null}}"#, true),
            ("bare", r#"{"retrieval": false}"#, true),
            ("blockless", r#"{"retrieval": {}}"#, false),
            ("absent", "{}", false),
        ] {
            let managed = scratch(&format!("managed-retrieval-{name}"), text);
            assert!(!managed.retrieval_off(), "{text}");
            assert!(managed.is_empty(), "{text}");
            assert_eq!(managed.retrieval_unreadable(), unreadable, "{text}");
        }
    }

    /// `usagePing: false` is a pin and is named among them. `true` and a value that is not a
    /// boolean pin nothing, so the layer can only turn the ping off.
    #[test]
    fn a_managed_usage_ping_false_is_a_pin_and_nothing_else_is() {
        let off = scratch("managed-usage-ping-off", r#"{"usagePing": false}"#);
        assert!(off.usage_ping_off());
        assert!(!off.crash_reports_off());
        assert_eq!(off.pinned().collect::<Vec<_>>(), vec!["usagePing"]);
        for (name, text) in [
            ("on", r#"{"usagePing": true}"#),
            ("quoted", r#"{"usagePing": "false"}"#),
            ("absent", "{}"),
            ("crash-only", r#"{"crashReports": false}"#),
        ] {
            let managed = scratch(&format!("managed-usage-ping-{name}"), text);
            assert!(!managed.usage_ping_off(), "{text}");
        }
    }

    /// PERM-19: `deny` and `ask` are read from the managed file, as text or as an object, and named
    /// among what it pinned. The failure this rejects is a file whose rules are ignored, which leaves
    /// an administrator with nothing to write, or one whose `ask` list is dropped.
    #[test]
    fn a_pinned_deny_or_ask_rule_is_read_and_named_as_pinned() {
        let managed = scratch(
            "managed-rules",
            r#"{"permissions": {
                 "deny": ["Read(./.env)", {"rule": "Bash(git push *)", "reason": "ask first"}],
                 "ask": ["WebFetch"]
               }}"#,
        );
        assert_eq!(managed.rules().deny, ["Read(./.env)", "Bash(git push *)"]);
        assert_eq!(managed.rules().ask, ["WebFetch"]);
        assert_eq!(
            managed.pinned().collect::<Vec<_>>(),
            vec!["permissions.deny", "permissions.ask"]
        );
        assert!(!managed.is_empty());
    }

    /// PERM-19: a grant is the person's own, so `allow` is read from nowhere in this file, and a
    /// malformed entry in it is not reported as a rule an administrator wrote.
    #[test]
    fn a_pinned_allow_rule_is_not_read_or_reported() {
        let managed = scratch(
            "managed-allow",
            r#"{"permissions": {"allow": ["Bash(rm *)", 1]}}"#,
        );
        assert!(managed.rules().is_empty(), "an allow entry was read");
        assert!(managed.is_empty());
        let misshapen = scratch(
            "managed-allow-misshapen",
            r#"{"permissions": {"allow": "x"}}"#,
        );
        assert!(misshapen.rules().is_empty(), "an allow value was reported");
    }

    /// PERM-11 and PERM-19: an entry that is not a line, and a list or block that is not the shape
    /// rules are read from, are carried out to be reported. The failure this rejects is dropping
    /// them in silence, which reads to an administrator as a rule that holds.
    #[test]
    fn a_pinned_rule_list_that_is_not_readable_is_carried_out_to_be_reported() {
        let managed = scratch(
            "managed-rules-unreadable",
            r#"{"permissions": {"deny": [1, ["Read(./.env)"], "Bash(ls)"], "ask": "WebFetch"}}"#,
        );
        assert_eq!(managed.rules().deny, ["Bash(ls)"]);
        assert_eq!(managed.rules().unreadable, ["1", r#"["Read(./.env)"]"#]);
        assert_eq!(
            managed.rules().misshapen,
            [r#"{"permissions":{"ask":"WebFetch"}}"#]
        );
        let block = scratch("managed-rules-block", r#"{"permissions": "deny all"}"#);
        assert_eq!(block.rules().misshapen, [r#"{"permissions":"deny all"}"#]);
    }

    /// Half of "our account or nothing": the switch that reaches somebody's own AWS account is one
    /// of the names an organisation can answer for. The other half is the gateway block, since an
    /// entry there can name an AWS account too.
    #[test]
    fn the_switch_that_reaches_a_personal_account_is_pinnable() {
        let managed = scratch(
            "managed-no-bedrock",
            r#"{"env": {"BRAVEBOT_USE_BEDROCK": "0"}}"#,
        );
        assert_eq!(managed.get(env_var::USE_BEDROCK), Some("0"));
    }

    /// A gateway is a block rather than a variable, and an empty one is the only way to say there
    /// are none: an approved endpoint pins nothing while somebody can add a destination beside it.
    #[test]
    fn an_empty_gateway_block_says_there_are_no_gateways() {
        let managed = scratch("managed-no-gateways", r#"{"provider": {}}"#);
        assert!(
            managed.gateways().is_some_and(<[_]>::is_empty),
            "an empty block is a block saying there are none"
        );
        assert_eq!(
            managed.pinned().collect::<Vec<_>>(),
            vec![PROVIDER_BLOCK],
            "a block that was there is reported, empty or not"
        );
    }

    /// Saying nothing about gateways has to be distinguishable from saying there are none, or a
    /// file pinning only an endpoint would silently take away every gateway somebody configured.
    #[test]
    fn a_file_with_no_gateway_block_leaves_the_gateways_alone() {
        let managed = scratch(
            "managed-gateways-unmentioned",
            r#"{"env": {"BRAVE_AI_CHAT_ENDPOINT": "https://approved.example"}}"#,
        );
        assert!(managed.gateways().is_none());
    }

    /// The gateways an organisation approves are the ones in force, so the block is read as a
    /// settings file's is.
    #[test]
    fn a_gateway_block_names_the_gateways_in_force() {
        let managed = scratch(
            "managed-gateways",
            r#"{"provider": {"approved": {"options": {"baseURL": "https://gateway.example/v1"}}}}"#,
        );
        let gateways = managed.gateways().expect("a block");
        assert_eq!(gateways.len(), 1);
        assert_eq!(gateways[0].id, "approved");
    }

    /// BACKEND-78: an `amazon-bedrock` entry in the managed file is read as any entry of the block
    /// is, so the host it states is the one its requests reach. The regression rejected: the
    /// managed reading dropping the entry or its endpoint, which leaves the regional host where an
    /// administrator pinned a VPC endpoint.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_managed_amazon_bedrock_entry_states_its_endpoint() {
        let managed = scratch(
            "managed-bedrock-endpoint",
            r#"{"provider": {"amazon-bedrock": {"options": {
                "region": "us-west-2", "endpoint": "https://vpce-0abc.bedrock-runtime.example.com"
            }}}}"#,
        );
        let gateways = managed.gateways().expect("a block");
        assert_eq!(gateways.len(), 1);
        let account = gateways[0].bedrock.as_ref().expect("an AWS account");
        assert_eq!(account.host(), "vpce-0abc.bedrock-runtime.example.com");
    }

    /// The case every machine is in. Nothing is pinned, nothing is reported, and the report says
    /// nothing about a file nobody wrote.
    #[test]
    fn an_absent_file_pins_nothing_and_is_not_reported() {
        let managed = Managed::at(&crate::testutil::scratch_dir("managed-absent").join("no.json"));
        assert!(managed.is_empty());
        assert_eq!(managed.path(), None);
    }

    /// A half-typed file is absence rather than a refusal to start: the rest of the configuration
    /// still describes a working backend. It is still named, because a file found and understood by
    /// nothing is a different problem from one nobody wrote, and only the first has a remedy.
    #[test]
    fn an_unparseable_file_pins_nothing_and_is_still_named() {
        let managed = scratch("managed-unparseable", "{not json");
        assert!(managed.is_empty());
        assert!(
            managed.path().is_some(),
            "a file that is there has to be reportable"
        );
    }

    /// A stray value under `provider` is a mistyped file, not a decision that there are to be no
    /// gateways. Reading it as one would take every gateway on the machine away on the strength of a
    /// `null` somebody left behind.
    #[test]
    fn a_provider_key_that_is_not_a_block_decides_nothing() {
        for spelling in [
            r#"{"provider": []}"#,
            r#"{"provider": null}"#,
            r#"{"provider": 1}"#,
        ] {
            let managed = scratch("managed-provider-mistyped", spelling);
            assert!(managed.gateways().is_none(), "{spelling} decided something");
        }
    }

    /// Everyone on the machine can read this file, so a token in it is a token handed to every
    /// account. The host it names is still worth honouring.
    #[test]
    fn a_token_written_into_the_file_is_not_read() {
        let managed = scratch(
            "managed-gateway-token",
            r#"{"provider": {"approved": {"options": {
                "baseURL": "https://gateway.example/v1",
                "apiKey": "a-token"
            }}}}"#,
        );
        let gateways = managed.gateways().expect("a block");
        assert_eq!(gateways.len(), 1);
        assert!(gateways[0].api_key.is_none());
        assert_eq!(gateways[0].base_url, "https://gateway.example/v1");
    }

    /// Everyone on the machine can read this file, so a file it names is one the layer would choose
    /// for every account, and the layer names the host the token goes to. The file is dropped where
    /// `apiKey` is, and the host, models and variable names stay. A block naming only a file then
    /// names no credential, as one naming only an `apiKey` does. The regression it rejects is reading
    /// the setting from this layer, which would let it choose which file's content a host is sent.
    #[test]
    fn a_key_file_written_into_the_file_is_not_read() {
        let managed = scratch(
            "managed-gateway-key-file",
            r#"{"provider": {"approved": {"env": ["AN_ENV_NAME"], "options": {
                "baseURL": "https://gateway.example/v1",
                "keyFile": "/etc/a-file-everyone-can-name",
                "apiKey": "a-token"
            }}}}"#,
        );
        let gateways = managed.gateways().expect("a block");
        assert_eq!(gateways.len(), 1);
        assert!(gateways[0].key_file.is_none());
        assert!(gateways[0].api_key.is_none());
        assert_eq!(gateways[0].env, ["AN_ENV_NAME"]);
        assert_eq!(gateways[0].base_url, "https://gateway.example/v1");

        let only_a_file = scratch(
            "managed-gateway-key-file-only",
            r#"{"provider": {"approved": {"options": {
                "baseURL": "https://gateway.example/v1",
                "keyFile": "/etc/a-file-everyone-can-name"
            }}}}"#,
        );
        let gateways = only_a_file.gateways().expect("a block");
        assert!(gateways[0].key_file.is_none());
        assert!(matches!(
            gateways[0].credential(|_| None),
            crate::provider::Credential::NotNeeded
        ));
    }

    /// BACKEND-16, BACKEND-38: a `{file:path}` in `apiKey` is a key file, so this layer drops it
    /// with `options.keyFile`. A `{env:NAME}` host is a variable the person exports, so the pin
    /// would name nothing: the entry is dropped, and a literal host beside a variable model keeps
    /// the host and drops the model.
    #[test]
    fn a_file_reference_in_api_key_is_dropped_and_an_env_host_is_not_pinned() {
        let managed = scratch(
            "managed-file-reference",
            r#"{"provider": {"approved": {"options": {
                "baseURL": "{env:GATEWAY_HOST}",
                "apiKey": "{file:/etc/a-key}"
            }}}}"#,
        );
        let gateways = managed.gateways().expect("a block");
        assert!(
            gateways.is_empty(),
            "a variable named the host the stored key would be sent to"
        );

        // The host above is what drops that entry, so it says nothing about the key. A literal
        // host is kept, and the file the key names is dropped with the key itself.
        let kept = scratch(
            "managed-file-key",
            r#"{"provider": {"approved": {"options": {
                "baseURL": "https://gateway.example/v1",
                "apiKey": "{file:/etc/a-key}"
            }}}}"#,
        );
        let gateways = kept.gateways().expect("a block");
        assert_eq!(gateways.len(), 1);
        assert_eq!(gateways[0].base_url, "https://gateway.example/v1");
        assert!(gateways[0].key_file.is_none());
        assert!(gateways[0].api_key.is_none());

        let beside = scratch(
            "managed-env-model",
            r#"{"provider": {"approved": {"options": {
                "baseURL": "https://gateway.example/v1"
            }, "models": {"kept": {"id": "a-model"}, "loose": {"id": "{env:MODEL}"}}}}}"#,
        );
        let gateways = beside.gateways().expect("a block");
        assert_eq!(gateways.len(), 1);
        assert_eq!(gateways[0].base_url, "https://gateway.example/v1");
        assert_eq!(
            gateways[0]
                .models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["a-model"]
        );
    }

    /// A blank is how a line is commented out everywhere else in this configuration, so it cannot
    /// mean "pinned to nothing" here, which would make a placeholder an outage.
    #[test]
    fn a_blank_value_pins_nothing() {
        let managed = scratch(
            "managed-blank",
            r#"{"env": {"BRAVE_AI_CHAT_ENDPOINT": "  "}}"#,
        );
        assert!(managed.is_empty());
        assert_eq!(managed.get(env_var::ENDPOINT), None);
    }

    /// A file that exists is worth reporting even when nothing in it could be pinned, because the
    /// person who wrote it is otherwise told nothing about why it did nothing.
    #[test]
    fn a_file_that_was_read_is_named_even_where_it_pins_nothing() {
        let managed = scratch(
            "managed-named",
            r#"{"env": {"BRAVEBOT_CONTEXT_BUDGET": "4"}}"#,
        );
        assert!(managed.is_empty());
        assert!(managed.path().is_some());
    }

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_string()).collect()
    }

    /// What the layer says about a server, without the file it says it from.
    fn refusal<'a>(managed: &'a Managed, server: Server<'_>) -> Option<Refusal<'a>> {
        managed.refuses(server).map(|(path, refusal)| {
            assert_eq!(Some(path), managed.path(), "a refusal names its file");
            refusal
        })
    }

    const CORP: &str = r#"{"mcp": {"allow": [
        {"host": "*.corp.example"},
        {"host": "[::1]"},
        {"command": ["/usr/local/bin/approved-server", "--stdio"]}
    ]}}"#;

    /// A server in an image is named by no allow entry, since the image decides what is at a path
    /// inside it, and a deny entry still names it by its argv.
    #[test]
    fn an_allow_list_names_no_server_in_an_image_and_a_deny_entry_still_does() {
        let argv = vec![
            "/usr/local/bin/approved-server".to_string(),
            "--stdio".to_string(),
        ];
        let allowing = scratch("managed-allow-image", CORP);
        assert!(allowing.refuses(Server::Local(&argv)).is_none());
        assert!(matches!(
            allowing.refuses(Server::InImage(&argv)),
            Some((_, Refusal::NotAllowed))
        ));
        let denying = scratch(
            "managed-deny-image",
            r#"{"mcp": {"deny": [{"command": ["/usr/local/bin/approved-server", "--stdio"]}]}}"#,
        );
        assert!(matches!(
            denying.refuses(Server::InImage(&argv)),
            Some((_, Refusal::Denied(_)))
        ));
        let open = scratch("managed-open-image", r#"{"mcp": {}}"#);
        assert!(open.refuses(Server::InImage(&argv)).is_none());
    }

    /// An allow list is the form that holds: the person chooses an alias and cannot choose what
    /// the list names, so a server it does not name is not started whatever it is called.
    #[test]
    fn an_allow_list_starts_only_what_it_names() {
        let managed = scratch("managed-allow-list", CORP);
        for url in [
            "https://mcp.corp.example/mcp",
            "https://a.b.corp.example:8443/",
            "HTTP://MCP.Corp.Example./mcp",
            "http://[::1]:8931/mcp",
        ] {
            assert_eq!(refusal(&managed, Server::Remote(url)), None, "{url}");
        }
        for url in [
            "https://corp.example/",
            "https://evilcorp.example/",
            "https://corp.example.evil.test/",
            "http://[::2]/",
        ] {
            assert_eq!(
                refusal(&managed, Server::Remote(url)),
                Some(Refusal::NotAllowed),
                "{url}"
            );
        }
        let approved = argv(&["/usr/local/bin/approved-server", "--stdio"]);
        assert_eq!(refusal(&managed, Server::Local(&approved)), None);
        for started in [
            argv(&["/usr/local/bin/approved-server"]),
            argv(&["/usr/local/bin/approved-server", "--stdio", "--more"]),
            argv(&["/opt/other-server", "--stdio"]),
        ] {
            assert_eq!(
                refusal(&managed, Server::Local(&started)),
                Some(Refusal::NotAllowed),
                "{started:?}"
            );
        }
        assert_eq!(managed.pinned().collect::<Vec<_>>(), vec![SERVER_ALLOW]);
    }

    /// An empty allow list allows nothing, which is how a machine says it runs no server at all.
    /// It is reported, because it decides something.
    #[test]
    fn an_empty_allow_list_starts_nothing() {
        let managed = scratch("managed-allow-none", r#"{"mcp": {"allow": []}}"#);
        assert_eq!(
            refusal(&managed, Server::Remote("https://mcp.corp.example/")),
            Some(Refusal::NotAllowed)
        );
        let started = argv(&["/usr/local/bin/approved-server"]);
        assert_eq!(
            refusal(&managed, Server::Local(&started)),
            Some(Refusal::NotAllowed)
        );
        assert_eq!(managed.pinned().collect::<Vec<_>>(), vec![SERVER_ALLOW]);
    }

    /// A deny entry wins over an allow entry naming the same server, so one host can be taken out
    /// of a domain the list allows. Case and a trailing dot are not a way around it.
    #[test]
    fn a_deny_entry_wins_over_an_allow_entry() {
        let managed = scratch(
            "managed-deny-wins",
            r#"{"mcp": {
                "allow": [
                    {"host": "*.corp.example"},
                    {"command": ["/usr/local/bin/approved-server", "--stdio"]}
                ],
                "deny": [
                    {"host": "Staging.Corp.Example."},
                    {"command": ["/usr/local/bin/approved-server", "--stdio"]}
                ]
            }}"#,
        );
        let staging = Rule::Host("staging.corp.example".into());
        for url in [
            "https://staging.corp.example/mcp",
            "https://STAGING.corp.example.:443/",
        ] {
            assert_eq!(
                refusal(&managed, Server::Remote(url)),
                Some(Refusal::Denied(&staging)),
                "{url}"
            );
        }
        assert_eq!(
            refusal(&managed, Server::Remote("https://mcp.corp.example/")),
            None
        );
        let approved = argv(&["/usr/local/bin/approved-server", "--stdio"]);
        assert_eq!(
            refusal(&managed, Server::Local(&approved)),
            Some(Refusal::Denied(&Rule::Command(approved.clone())))
        );
        assert_eq!(
            managed.pinned().collect::<Vec<_>>(),
            vec![SERVER_ALLOW, SERVER_DENY]
        );
    }

    /// Without an allow list the file refuses what it denies and nothing else, so a machine that
    /// denies one host leaves every other server the person's to decide about.
    #[test]
    fn without_an_allow_list_only_what_is_denied_is_refused() {
        let managed = scratch(
            "managed-deny-only",
            r#"{"mcp": {"deny": [{"host": "*.tracker.example"}, {"command": ["/opt/bad"]}]}}"#,
        );
        assert_eq!(
            refusal(&managed, Server::Remote("https://a.tracker.example/")),
            Some(Refusal::Denied(&Rule::Host("*.tracker.example".into())))
        );
        assert_eq!(
            refusal(&managed, Server::Local(&argv(&["/opt/bad"]))),
            Some(Refusal::Denied(&Rule::Command(argv(&["/opt/bad"]))))
        );
        for url in ["https://tracker.example/", "https://docs.example/"] {
            assert_eq!(refusal(&managed, Server::Remote(url)), None, "{url}");
        }
        for started in [argv(&["/opt/bad", "--flag"]), argv(&["/opt/good"])] {
            assert_eq!(
                refusal(&managed, Server::Local(&started)),
                None,
                "{started:?}"
            );
        }
        assert_eq!(managed.pinned().collect::<Vec<_>>(), vec![SERVER_DENY]);
    }

    /// A url whose host another parser could read as a different one is compared with no entry.
    /// `https://evil.test\.corp.example/` goes to `evil.test` for a WHATWG parser and would end in
    /// `.corp.example` for a split on `/`, so it is not allowed by `*.corp.example`, and a deny
    /// list naming a host refuses it rather than letting it past.
    #[test]
    fn a_host_two_parsers_could_read_apart_matches_no_entry() {
        let unplain = [
            r"https://evil.test\.corp.example/",
            "https://evil.test%2f.corp.example/",
            "https://staging%2Ecorp.example/",
            "https://st\u{e4}ging.corp.example/",
            "https://mcp.corp.example:80:90/",
            "https://mcp..corp.example/",
            "https://[::1/",
        ];
        let allowing = scratch("managed-unplain-allow", CORP);
        let denying = scratch(
            "managed-unplain-deny",
            r#"{"mcp": {"deny": [{"host": "staging.corp.example"}]}}"#,
        );
        let commands = scratch(
            "managed-unplain-commands",
            r#"{"mcp": {"deny": [{"command": ["/opt/bad"]}]}}"#,
        );
        for url in unplain {
            assert_eq!(
                refusal(&allowing, Server::Remote(url)),
                Some(Refusal::NotAllowed),
                "{url}"
            );
            assert_eq!(
                refusal(&denying, Server::Remote(url)),
                Some(Refusal::HostUnread),
                "{url}"
            );
            assert_eq!(
                refusal(&commands, Server::Remote(url)),
                None,
                "{url}: a list naming no host has none to compare"
            );
        }
    }

    /// A stray value is a mistyped file, not a decision, and nothing a person declared goes away on
    /// the strength of one. An empty deny list denies nothing, so it is not reported as a pin.
    #[test]
    fn a_list_that_is_not_a_list_decides_nothing() {
        for spelling in [
            r#"{"mcp": {"allow": "*.corp.example"}}"#,
            r#"{"mcp": {"allow": {"host": "*.corp.example"}}}"#,
            r#"{"mcp": {"allow": null}}"#,
            r#"{"mcp": {"deny": {"host": "mcp.corp.example"}}}"#,
            r#"{"mcp": {"deny": null}}"#,
            r#"{"mcp": {"deny": []}}"#,
            r#"{"mcp": ["deny", "weather"]}"#,
        ] {
            let managed = scratch("managed-lists-mistyped", spelling);
            assert_eq!(
                refusal(&managed, Server::Remote("https://mcp.corp.example/")),
                None,
                "{spelling} refused a server"
            );
            assert!(managed.is_empty(), "{spelling} was reported as a pin");
        }
    }

    /// An entry that is neither form matches no server and is named, as an unreadable permission rule
    /// is (PERM-11). In a deny list that means a list of nothing else still reads as pinned, so
    /// `doctor` shows it; in an allow list the list stands and allows less. An alias is one of them:
    /// the person declaring a server chooses it.
    ///
    /// Rejects skipping such an entry in silence, which leaves an administrator believing a server
    /// is refused that starts.
    #[test]
    fn an_entry_in_neither_form_is_skipped_and_named() {
        let malformed = r#"[
            "weather",
            {"alias": "weather"},
            {"host": "*"},
            {"host": "a.*.corp.example"},
            {"host": "*corp.example"},
            {"host": "*.[::1]"},
            {"host": ""},
            {"host": "mcp.corp.example/path"},
            {"host": "https://mcp.corp.example"},
            {"host": "mcp.corp.example:443"},
            {"host": "bücher.example"},
            {"command": ["approved-server", "--stdio"]},
            {"command": ["evil-server", "--stdio"]},
            {"command": []},
            {"command": ["/usr/local/bin/approved-server", 3]},
            {"host": "mcp.corp.example", "command": ["/usr/local/bin/approved-server"]},
            {"host": "mcp.corp.example", "port": 443}
        ]"#;
        let remote = Server::Remote("https://mcp.corp.example/");
        let program = argv(&["/usr/local/bin/approved-server"]);
        let denying = scratch(
            "managed-deny-malformed",
            &format!(r#"{{"mcp": {{"deny": {malformed}}}}}"#),
        );
        assert_eq!(
            denying.pinned().collect::<Vec<_>>(),
            vec![SERVER_DENY],
            "a deny list the reader cannot use was not reported as written"
        );
        let named: Vec<(&str, &str)> = denying.server_entries_unusable().collect();
        assert_eq!(named.len(), 17, "{named:?}");
        assert!(named.iter().all(|(list, _)| *list == SERVER_DENY));
        // Each is the file's own spelling and not a summary of it.
        for spelled in [
            r#""weather""#,
            r#"{"host":"https://mcp.corp.example"}"#,
            r#"{"host":"mcp.corp.example:443"}"#,
            r#"{"host":"bücher.example"}"#,
            r#"{"command":["evil-server","--stdio"]}"#,
        ] {
            assert!(
                named.iter().any(|(_, entry)| *entry == spelled),
                "{spelled}: {named:?}"
            );
        }
        assert_eq!(refusal(&denying, remote), None);
        assert_eq!(refusal(&denying, Server::Local(&program)), None);
        let allowing = scratch(
            "managed-allow-malformed",
            &format!(r#"{{"mcp": {{"allow": {malformed}}}}}"#),
        );
        assert_eq!(refusal(&allowing, remote), Some(Refusal::NotAllowed));
        assert_eq!(
            refusal(&allowing, Server::Local(&program)),
            Some(Refusal::NotAllowed)
        );
        assert!(
            allowing
                .server_entries_unusable()
                .all(|(list, _)| list == SERVER_ALLOW),
            "an allow entry was named as a deny entry"
        );
        assert_eq!(allowing.server_entries_unusable().count(), 17);
        let spaced = scratch(
            "managed-deny-spaced",
            r#"{"mcp": {"deny": [{"host": "  MCP.corp.example  "}]}}"#,
        );
        assert!(refusal(&spaced, remote).is_some());
        assert_eq!(spaced.server_entries_unusable().count(), 0);
        let usable = scratch(
            "managed-deny-usable",
            r#"{"mcp": {"deny": [{"command": ["/opt/bad"]}]}}"#,
        );
        assert_eq!(
            usable.server_entries_unusable().count(),
            0,
            "a usable entry was named"
        );
    }

    /// An IPv6 address written without brackets can mean nothing but the address, so it matches the
    /// url that spells it with them, in any case and in both lists.
    ///
    /// Rejects reading the unbracketed spelling as no host, which refuses nothing.
    #[test]
    fn an_ipv6_address_without_brackets_names_the_bracketed_host() {
        let denying = scratch(
            "managed-deny-unbracketed",
            r#"{"mcp": {"deny": [{"host": "FD00::1"}, {"host": "::ffff:10.0.0.1"}]}}"#,
        );
        assert_eq!(denying.server_entries_unusable().count(), 0);
        for url in ["http://[fd00::1]/mcp", "http://[FD00::1]:8080/mcp"] {
            assert_eq!(
                refusal(&denying, Server::Remote(url)),
                Some(Refusal::Denied(&Rule::Host("[fd00::1]".into()))),
                "{url}"
            );
        }
        assert!(matches!(
            refusal(&denying, Server::Remote("http://[::ffff:10.0.0.1]/")),
            Some(Refusal::Denied(_))
        ));
        // A neighbouring address is another host, so the entry is not a prefix match.
        assert_eq!(refusal(&denying, Server::Remote("http://[fd00::2]/")), None);
        assert_eq!(
            refusal(&denying, Server::Remote("http://[fd00::10]/")),
            None
        );
        let allowing = scratch(
            "managed-allow-unbracketed",
            r#"{"mcp": {"allow": [{"host": "fd00::1"}]}}"#,
        );
        assert_eq!(
            refusal(&allowing, Server::Remote("http://[fd00::1]/")),
            None
        );
        assert_eq!(
            refusal(&allowing, Server::Remote("http://[fd00::2]/")),
            Some(Refusal::NotAllowed)
        );
    }

    /// The layer may keep a server from starting and never add one. [`Managed`] has nowhere to
    /// hold a server, so a declaration, a request or an approval spelled here is read as nothing,
    /// and an allow entry permits a declaration the person made rather than making one.
    #[test]
    fn a_server_declared_or_requested_here_is_read_as_nothing() {
        let managed = scratch(
            "managed-declares",
            r#"{
                "mcp": {
                    "request": ["weather"],
                    "approve": ["weather"],
                    "weather": {"command": "weather-mcp", "args": ["--stdio"]}
                },
                "mcpServers": {"weather": {"command": "weather-mcp"}}
            }"#,
        );
        assert!(managed.is_empty(), "a server was read out of the file");
        let started = argv(&["/usr/local/bin/weather-mcp", "--stdio"]);
        assert_eq!(refusal(&managed, Server::Local(&started)), None);
    }

    /// What the layer says about a model, without the file it says it from.
    fn model_refusal(managed: &Managed, model: &str) -> Option<ModelRefusal> {
        managed.models().refuses(model).map(|(path, refusal)| {
            assert_eq!(Some(path), managed.path(), "a refusal names its file");
            refusal
        })
    }

    /// BACKEND-48: an allow list is the form that bounds the roster, the account being pinned
    /// already. A model it does not name is not requested whatever named it.
    #[test]
    fn a_model_allow_list_requests_only_what_it_names() {
        let managed = scratch(
            "managed-models-allow",
            r#"{"models": {"allow": ["arn:aws:bedrock:::approved-opus", " claude-sonnet "]}}"#,
        );
        assert_eq!(
            model_refusal(&managed, "arn:aws:bedrock:::approved-opus"),
            None
        );
        // Trimmed where it was written with spaces, which is the reading every other name in this
        // configuration gets.
        assert_eq!(model_refusal(&managed, "claude-sonnet"), None);
        for other in [
            "arn:aws:bedrock:::some-other-model",
            "arn:aws:bedrock:::approved-opus-v2",
            "claude-3-sonnet",
            "",
        ] {
            assert_eq!(
                model_refusal(&managed, other),
                Some(ModelRefusal::NotAllowed),
                "{other:?}"
            );
        }
        assert_eq!(managed.pinned().collect::<Vec<_>>(), vec![MODEL_ALLOW]);
    }

    /// An empty allow list requests nothing, which is how a machine says no model may be asked for
    /// at all. Reported, because it decides something.
    #[test]
    fn an_empty_model_allow_list_requests_nothing() {
        let managed = scratch("managed-models-none", r#"{"models": {"allow": []}}"#);
        assert_eq!(
            model_refusal(&managed, "arn:aws:bedrock:::any-model"),
            Some(ModelRefusal::NotAllowed)
        );
        assert_eq!(managed.pinned().collect::<Vec<_>>(), vec![MODEL_ALLOW]);
    }

    /// A deny entry wins over an allow entry naming the same model, so one model can be taken out
    /// of a set the list otherwise allows.
    #[test]
    fn a_denied_model_is_refused_even_where_the_allow_list_names_it() {
        let managed = scratch(
            "managed-models-deny-wins",
            r#"{"models": {
                "allow": ["approved-opus", "expensive-opus"],
                "deny": ["expensive-opus"]
            }}"#,
        );
        assert_eq!(model_refusal(&managed, "approved-opus"), None);
        assert_eq!(
            model_refusal(&managed, "expensive-opus"),
            Some(ModelRefusal::Denied)
        );
        assert_eq!(
            managed.pinned().collect::<Vec<_>>(),
            vec![MODEL_ALLOW, MODEL_DENY]
        );
    }

    /// Without an allow list the file refuses what it denies and nothing else, so a machine that
    /// denies one model leaves every other the person's to choose.
    #[test]
    fn without_a_model_allow_list_only_what_is_denied_is_refused() {
        let managed = scratch(
            "managed-models-deny-only",
            r#"{"models": {"deny": ["expensive-opus"]}}"#,
        );
        assert_eq!(
            model_refusal(&managed, "expensive-opus"),
            Some(ModelRefusal::Denied)
        );
        assert_eq!(model_refusal(&managed, "anything-else"), None);
        assert_eq!(managed.pinned().collect::<Vec<_>>(), vec![MODEL_DENY]);
    }

    /// Only a list counts, on the footing a stray value under `provider` decides nothing: a
    /// mistyped block must not take every model on the machine away. An entry that is not a name is
    /// skipped, so a deny list of nothing else denies nothing and is not reported as a pin.
    #[test]
    fn a_models_block_that_is_not_a_pair_of_lists_decides_nothing() {
        for text in [
            r#"{"models": null}"#,
            r#"{"models": "approved-opus"}"#,
            r#"{"models": {}}"#,
            r#"{"models": {"allow": "approved-opus"}}"#,
            r#"{"models": {"allow": null, "deny": {}}}"#,
            r#"{"models": {"deny": [7, {"name": "opus"}, "   "]}}"#,
        ] {
            let managed = scratch("managed-models-misshapen", text);
            assert_eq!(model_refusal(&managed, "anything"), None, "{text}");
            assert!(managed.is_empty(), "{text} was reported as a pin");
        }
    }

    /// Neither list can make a model reachable that was not already: there is nowhere in [`Managed`]
    /// to hold a roster, so an allow entry permits a name some service already offers rather than
    /// adding one.
    #[test]
    fn a_model_allow_entry_adds_nothing_to_any_roster() {
        let managed = scratch(
            "managed-models-adds-nothing",
            r#"{"models": {"allow": ["a-model-no-service-offers"]}}"#,
        );
        assert!(managed.gateways().is_none());
        assert_eq!(managed.get(env_var::BEDROCK_OPUS_MODEL), None);
    }

    /// Two snippets pasted into one file give `models` twice. The block written first keeps its deny
    /// whichever order they come in, the repeat is named for `doctor`, and the list is still pinned.
    /// The fault it rejects is serde_json's last-key-wins, under which the later `{}` erased the
    /// refusal and nothing said so (BACKEND-36).
    #[test]
    fn a_models_block_written_twice_keeps_the_deny_of_either_and_is_reported() {
        for (name, text) in [
            (
                "managed-models-repeat-deny-first",
                r#"{"models":{"deny":["x"]},"models":{}}"#,
            ),
            (
                "managed-models-repeat-deny-last",
                r#"{"models":{},"models":{"deny":["x"]}}"#,
            ),
        ] {
            let managed = scratch(name, text);
            assert_eq!(
                model_refusal(&managed, "x"),
                Some(ModelRefusal::Denied),
                "{text}"
            );
            assert_eq!(model_refusal(&managed, "y"), None, "{text}");
            assert!(managed.pinned().any(|name| name == MODEL_DENY), "{text}");
            assert_eq!(managed.repeated_keys().collect::<Vec<_>>(), ["models"]);
            assert!(!managed.is_empty(), "{text}");
        }
    }

    /// A repeated `deny` list keeps both lists, earlier entries first, so no refusal written in
    /// either is lost. Nested at a depth below the repeated block, which is reported by its path.
    #[test]
    fn a_deny_list_written_twice_keeps_every_entry_of_both() {
        let managed = scratch(
            "managed-models-deny-twice",
            r#"{"models":{"deny":["x"],"deny":["y"]}}"#,
        );
        assert_eq!(model_refusal(&managed, "x"), Some(ModelRefusal::Denied));
        assert_eq!(model_refusal(&managed, "y"), Some(ModelRefusal::Denied));
        assert_eq!(model_refusal(&managed, "z"), None);
        assert_eq!(managed.repeated_keys().collect::<Vec<_>>(), ["models.deny"]);
    }

    /// The `permissions` repeat from the issue: an empty second `deny` must not deny nothing. The
    /// rule stays pinned and the repeat is named by its path.
    #[test]
    fn a_permissions_deny_list_written_twice_keeps_the_rule_pinned() {
        let managed = scratch(
            "managed-permissions-deny-twice",
            r#"{"permissions":{"deny":["Read(.env)"],"deny":[]}}"#,
        );
        assert_eq!(managed.rules().deny, ["Read(.env)"]);
        assert!(managed.pinned().any(|name| name == RULES_DENY));
        assert_eq!(
            managed.repeated_keys().collect::<Vec<_>>(),
            ["permissions.deny"]
        );
        let ask = scratch(
            "managed-permissions-ask-twice",
            r#"{"permissions":{"ask":["Edit(x)"]},"permissions":{"ask":["Bash(rm)"]}}"#,
        );
        assert_eq!(ask.rules().ask, ["Edit(x)", "Bash(rm)"]);
        assert_eq!(
            ask.repeated_keys().collect::<Vec<_>>(),
            ["permissions", "permissions.ask"]
        );
    }

    /// An allow list that restricts, written twice, allows only what both name. The last list alone
    /// would allow `b` after the first wrote `["a"]`, and the union would allow it after the first
    /// wrote `["a", "b"]` and the second `["a"]`, so both orders are held.
    #[test]
    fn a_model_allow_list_written_twice_allows_only_what_both_name() {
        for (name, text) in [
            (
                "managed-models-allow-twice-a",
                r#"{"models":{"allow":["a"],"allow":["a","b"]}}"#,
            ),
            (
                "managed-models-allow-twice-b",
                r#"{"models":{"allow":["a","b"],"allow":["a"]}}"#,
            ),
        ] {
            let managed = scratch(name, text);
            assert_eq!(model_refusal(&managed, "a"), None, "{text}");
            assert_eq!(
                model_refusal(&managed, "b"),
                Some(ModelRefusal::NotAllowed),
                "{text}"
            );
        }
    }

    /// The same for `mcp.allow`, which is a restriction on what may start. Both orders are held:
    /// the last list alone passes the one where the narrower list comes last and fails the other.
    #[test]
    fn a_server_allow_list_written_twice_allows_only_what_both_name() {
        for (name, text) in [
            (
                "managed-mcp-allow-twice-wide-first",
                r#"{"mcp":{"allow":[{"host":"a.example"},{"host":"b.example"}],"allow":[{"host":"a.example"}]}}"#,
            ),
            (
                "managed-mcp-allow-twice-narrow-first",
                r#"{"mcp":{"allow":[{"host":"a.example"}],"allow":[{"host":"a.example"},{"host":"b.example"}]}}"#,
            ),
        ] {
            let managed = scratch(name, text);
            assert!(
                managed
                    .refuses(Server::Remote("https://a.example/mcp"))
                    .is_none(),
                "{text}"
            );
            assert!(
                matches!(
                    managed.refuses(Server::Remote("https://b.example/mcp")),
                    Some((_, Refusal::NotAllowed))
                ),
                "{text}"
            );
        }
    }

    /// A repeated `mcp.deny` keeps both lists, so a host named in the first is still refused.
    #[test]
    fn a_server_deny_list_written_twice_refuses_what_either_names() {
        let managed = scratch(
            "managed-mcp-deny-twice",
            r#"{"mcp":{"deny":[{"host":"a.example"}],"deny":[{"host":"b.example"}]}}"#,
        );
        for host in ["a.example", "b.example"] {
            assert!(
                matches!(
                    managed.refuses(Server::Remote(&format!("https://{host}/mcp"))),
                    Some((_, Refusal::Denied(_)))
                ),
                "{host}"
            );
        }
    }

    /// A repeat spelled wrongly cannot take away what the other wrote: a deny list beside a value
    /// that is not a list stays, whichever comes last.
    #[test]
    fn a_deny_list_repeated_as_something_else_is_not_lost() {
        for (name, text) in [
            (
                "managed-models-deny-null-last",
                r#"{"models":{"deny":["x"],"deny":null}}"#,
            ),
            (
                "managed-models-deny-null-first",
                r#"{"models":{"deny":null,"deny":["x"]}}"#,
            ),
        ] {
            let managed = scratch(name, text);
            assert_eq!(
                model_refusal(&managed, "x"),
                Some(ModelRefusal::Denied),
                "{text}"
            );
        }
    }

    /// A file that writes each key once reports no repeat, so the report names a repeat and not a
    /// pin.
    #[test]
    fn a_file_that_writes_each_key_once_reports_no_repeat() {
        let managed = scratch(
            "managed-no-repeat",
            r#"{"models":{"deny":["x"]},"mcp":{"deny":[{"host":"a.example"}]}}"#,
        );
        assert_eq!(managed.repeated_keys().count(), 0);
    }
}
