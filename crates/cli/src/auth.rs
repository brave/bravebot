//! `bravebot auth`: every way this program signs in to a model service, from one command.
//!
//! Each way is a flow that already exists, run by the same function its own command runs, so the
//! two cannot drift apart. What this adds is the list: a person who has not read the documentation
//! learns from it which ways there are and which are already signed in.

use crate::exit::{Ending, fail};
use crate::plain::Prompting;
use crate::progress::{printable, printable_lines};
use bravebot_agent::accounts::BedrockSwitch as Switch;
#[cfg(test)]
use bravebot_agent::accounts::write_keys;
use bravebot_agent::accounts::{
    self, BedrockCheck, GoogleCheck, ListError, Offer, aws_accounts, bedrock_config,
};
use bravebot_agent::backend::Backend;
#[cfg(test)]
use bravebot_agent::backend::CredentialError;
use bravebot_agent::confirm::Decision;
use bravebot_agent::gcloud::{self, GcloudError, Signed};
use bravebot_agent::home;
use bravebot_agent::key_entry;
use bravebot_config::bedrock::Tier;
use bravebot_config::import::{Destination, Unwritable};
use bravebot_config::keys::{self, Keys};
use bravebot_config::provider::{GOOGLE_VERTEX_ID, Provider, known_ids};
use bravebot_config::{Config, ConfigError, Managed, Secret, Settings, env_var};
use bravebot_i18n::t;
use bravebot_skus::google as google_own;
use bravebot_tui::inline_select::{SelectOption, SelectOutcome, SelectPrompt, select_inline};
use std::fmt::Display;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

/// How long the list of ways waits for the Google Cloud CLI to say whether it gives a token, so a
/// CLI that hangs delays the list by this and no more.
const GOOGLE_LIST_WAIT: Duration = Duration::from_secs(5);

/// How long `auth status` waits for the same answer before it says the CLI did not answer.
const GOOGLE_STATUS_WAIT: Duration = Duration::from_secs(20);

/// A way to sign in, in the order the list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Brave,
    Bedrock,
    Import,
    Gateway,
    ChatGpt,
    Xai,
    Google,
}

impl Way {
    const ALL: [Way; 7] = [
        Way::Brave,
        Way::Bedrock,
        Way::Import,
        Way::Gateway,
        Way::ChatGpt,
        Way::Xai,
        Way::Google,
    ];

    /// The word that names this way on the command line. Not translated, because a script types it.
    fn name(self) -> &'static str {
        match self {
            Way::Brave => "brave",
            Way::Bedrock => "bedrock",
            Way::Import => "import",
            Way::Gateway => "gateway",
            Way::ChatGpt => "chatgpt",
            Way::Xai => "xai",
            Way::Google => "google",
        }
    }

    fn named(word: &str) -> Option<Way> {
        Way::ALL
            .into_iter()
            .find(|way| way.name().eq_ignore_ascii_case(word))
    }

    /// What the list says this way is. The gateway line names the services bravebot knows, read
    /// from the same table a session reaches them by, and Vertex AI, which has no row in it.
    fn description(self) -> String {
        match self {
            Way::Brave => t!(auth_way_brave).to_string(),
            Way::Bedrock => t!(auth_way_bedrock).to_string(),
            Way::Import => t!(auth_way_import).to_string(),
            Way::Gateway => t!(auth_way_gateway, services = services()),
            Way::ChatGpt => t!(auth_way_chatgpt).to_string(),
            Way::Xai => t!(auth_way_xai).to_string(),
            Way::Google => t!(auth_way_google).to_string(),
        }
    }
}

/// The services a key can be stored for where no block names them, as the gateway line says them:
/// each known id, then Vertex AI with the name a person looking for Gemini knows it by.
fn services() -> String {
    let vertex = format!("{GOOGLE_VERTEX_ID} ({})", t!(auth_service_google_vertex));
    let mut said: Vec<String> = known_ids().map(printable).collect();
    said.push(vertex);
    said.join(", ")
}

/// Whether stdin and stderr are both terminals, as `import-providers` asks for them: a question on
/// a redirected stream is one nobody read.
fn at_a_terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// Run `bravebot auth <command>`.
pub(crate) fn command(args: &[String]) -> ExitCode {
    match args.split_first() {
        Some((command, rest)) if command == "login" => login(rest),
        Some((command, rest)) if command == "logout" => logout(rest),
        Some((command, rest)) if command == "status" => status(rest),
        Some((other, _)) => {
            refused_with_the_forms(t!(auth_unknown_command, command = printable(other)))
        }
        None => refused_with_the_forms(t!(auth_needs_a_command)),
    }
}

/// A refusal of the command itself, with every form it could have taken under it.
fn refused_with_the_forms(message: impl std::fmt::Display) -> ExitCode {
    let mut said = message.to_string();
    said.push('\n');
    said.push_str(t!(auth_forms_heading));
    for form in [
        "bravebot auth login",
        "bravebot auth login brave",
        "bravebot auth login bedrock",
        "bravebot auth login import",
        "bravebot auth login gateway [id]",
        "bravebot auth login chatgpt",
        "bravebot auth login xai",
        "bravebot auth login google",
        "bravebot auth logout brave",
        "bravebot auth logout gateway [id]",
        "bravebot auth logout chatgpt",
        "bravebot auth logout xai",
        "bravebot auth logout google",
        "bravebot auth status [brave|bedrock|gateway [id]|chatgpt|xai|google]",
    ] {
        said.push_str("\n  ");
        said.push_str(form);
    }
    fail(Ending::Argument, said)
}

/// `bravebot auth login [way]`: the way named, or the list and a question where none is.
fn login(args: &[String]) -> ExitCode {
    // No incognito check of its own: the Brave key, the import and a gateway key are refused by the
    // checks their own code makes, and an AWS session is the AWS CLI's, which a session in that mode signs
    // in to as well.
    if let Some((word, rest)) = args.split_first() {
        return match Way::named(word) {
            Some(way) => sign_in(way, rest),
            None => refused_with_the_forms(t!(auth_unknown_way, way = printable(word))),
        };
    }
    // Both ends, as `import-providers` asks for them: a question on a redirected stream is one
    // nobody read, and a pipe on stdin would be answering for them.
    if !at_a_terminal() {
        return refused_with_the_forms(t!(auth_needs_a_terminal));
    }
    let directory = home::directory();
    // Compute each way's held status once so a fallback to line-based prompting does not probe
    // external tools (such as Google Cloud CLI's five-second check) a second time.
    let statuses: Vec<Option<String>> = Way::ALL
        .into_iter()
        .map(|way| held(way, directory.as_deref()))
        .collect();
    let options: Vec<SelectOption> = Way::ALL
        .into_iter()
        .zip(statuses.iter())
        .map(|(way, badge)| SelectOption {
            label: way.name().to_string(),
            description: way.description(),
            badge: badge.clone(),
        })
        .collect();
    let prompt = SelectPrompt {
        title: t!(auth_ways_heading),
        subtitle: None,
        options: &options,
        initial: 0,
        footer: t!(inline_select_keys),
    };
    match select_inline(&prompt) {
        SelectOutcome::Selected(idx) => return sign_in(Way::ALL[idx], &[]),
        SelectOutcome::Cancelled => return ExitCode::SUCCESS,
        SelectOutcome::Unavailable => {}
    }

    // Fallback for dumb terminals or where raw mode cannot be entered.
    // Scoped, so the lock on stdin is released before the way runs: `import-providers` takes its
    // own, and a second lock on stdin from the same thread waits forever.
    let picked = {
        let mut asking = Prompting::new(std::io::stdin().lock(), std::io::stderr());
        picked(&mut asking, &|way| {
            Way::ALL
                .iter()
                .position(|listed| *listed == way)
                .and_then(|idx| statuses.get(idx).cloned().flatten())
        })
    };
    match picked {
        Ok(Some((way, rest))) => sign_in(way, &rest),
        Ok(None) => ExitCode::SUCCESS,
        Err(refused) => fail(Ending::Argument, refused),
    }
}

/// The way picked with the arguments it runs with, `None` where nothing was, or the refusal of an
/// answer that names no way.
type Picked = Result<Option<(Way, Vec<String>)>, String>;

/// List the ways, ask which, and return what was picked.
///
/// What a way already holds is shown beside it. Repeating one is harmless: an AWS session that is
/// still good is left alone, and an import says when it has nothing new.
fn picked<R: BufRead, W: Write>(
    asking: &mut Prompting<R, W>,
    held: &dyn Fn(Way) -> Option<String>,
) -> Picked {
    asking.say(t!(auth_ways_heading));
    for (number, way) in (1..).zip(Way::ALL) {
        let description = match held(way) {
            Some(status) => t!(
                auth_way_held,
                description = way.description(),
                status = status
            ),
            None => way.description(),
        };
        asking.say(&format!("  {number}. {:<9}{description}", way.name()));
    }

    let answer = match asking.answer(t!(auth_which_way)) {
        Some(answer) if !answer.is_empty() => answer,
        _ => return Ok(None),
    };
    let way = crate::plain::numbered_row(&answer, &Way::ALL)
        .copied()
        .or_else(|| Way::named(&answer));
    match way {
        Some(way) => Ok(Some((way, Vec::new()))),
        None => Err(t!(auth_not_a_listed_way, answer = printable(&answer))),
    }
}

/// What a way already holds, as the list shows it, or `None` where it holds nothing.
///
/// Never the credential: an AWS account is reported only as signed in. `directory` is the state
/// directory the keys are kept in, where there is one.
fn held(way: Way, directory: Option<&Path>) -> Option<String> {
    match way {
        Way::Brave => accounts::brave(home::directory().as_deref())
            .standing
            .usable()
            .then(|| t!(auth_signed_in).to_string()),
        Way::Bedrock => {
            let config = bedrock_config(&Settings::load(), &Managed::load()).ok()?;
            let accounts = aws_accounts(&config, inherited_profile().as_deref());
            (!accounts.is_empty()
                && accounts
                    .into_iter()
                    .all(|(_, account)| Backend::signed_in_to(account)))
            .then(|| t!(auth_signed_in).to_string())
        }
        // An import writes settings and holds nothing of its own, so it is never signed in.
        Way::Import => None,
        Way::ChatGpt => match crate::chatgpt::standing() {
            crate::chatgpt::Standing::SignedIn { .. } => Some(t!(auth_signed_in).to_string()),
            crate::chatgpt::Standing::Unusable(_) => Some(t!(chatgpt_held_unusable).to_string()),
            _ => None,
        },
        Way::Xai => match xai() {
            // What `status` says of it, so the list does not say less: when the access token expires
            // and the host each token is sent to.
            standing @ Standing::SignedIn(_) => Some(standing.said()),
            Standing::Unusable(_) => Some(t!(xai_held_unusable).to_string()),
            _ => None,
        },
        // The sign-in file of bravebot's own decides first, as it does for a turn (GOOGLE-10), and the
        // CLI is asked only where none is held: where a project is configured that the CLI signs in,
        // with a time limit and no browser, so a list drawn on a machine that never used Google
        // starts nothing.
        Way::Google => google_listed(accounts::google_account_loaded(), || {
            google_held(accounts::google_cloud_now(GOOGLE_LIST_WAIT))
        }),
        // The ids alone. Which host each key goes to is the provider block's to say.
        Way::Gateway => gateways_held(Keys::read(directory?)),
    }
}

/// What the Google line of the list says where the sign-in file of bravebot's own is `own`: that a
/// sign-in is held, without asking the Google Cloud CLI, or that the file cannot be read, which a
/// turn also does not fall back from (GOOGLE-10). `cli` is called only where no file is held. The
/// file is classified by [`accounts::account`], as `auth status` and a turn do.
fn google_listed(own: accounts::Loaded, cli: impl FnOnce() -> Option<String>) -> Option<String> {
    match accounts::account(accounts::Way::Google, own).standing {
        accounts::Standing::SignedIn(_) => Some(t!(auth_signed_in).to_string()),
        accounts::Standing::Unusable(_) => Some(t!(google_held_unusable).to_string()),
        _ => cli(),
    }
}

/// What the Google line of the list says: that the Google Cloud CLI's sign-in is usable, and nothing
/// where it is not or was not asked, since a list says what is held and `auth status google` says
/// why something is not.
fn google_held(row: accounts::Row) -> Option<String> {
    worded(row)
        .1
        .usable()
        .then(|| t!(auth_signed_in).to_string())
}

/// What the gateway line of the list says of the keys stored: every id one is stored for, whether or
/// not a provider block names it.
fn gateways_held(stored: Result<Keys, keys::Unreadable>) -> Option<String> {
    match stored {
        Ok(stored) if stored.is_empty() => None,
        Ok(stored) => Some(t!(auth_gateway_held, ids = listed(stored.ids()))),
        Err(keys::Unreadable) => Some(t!(auth_gateway_held_unreadable).to_string()),
    }
}

/// Run one way directly with no extra arguments, used by first-run onboarding.
pub(crate) fn run_way(way: Way) {
    let _status = sign_in(way, &[]);
}

/// Run one way with the arguments that followed its name.
fn sign_in(way: Way, rest: &[String]) -> ExitCode {
    match way {
        Way::Brave | Way::Bedrock | Way::Import | Way::ChatGpt | Way::Xai | Way::Google
            if !rest.is_empty() =>
        {
            unexpected(way, &rest[0])
        }
        Way::Brave => crate::brave::login(),
        Way::Bedrock => bedrock(),
        Way::Import => crate::import::providers(&[]),
        Way::ChatGpt => crate::chatgpt::login(),
        Way::Xai => crate::xai::login(),
        Way::Google => google(),
        Way::Gateway => match rest {
            [flag, ..] if flag.starts_with('-') => fail(
                Ending::Argument,
                t!(cli_unknown_option, flag = printable(option_name(flag))),
            ),
            // Not repeated back: a word after the id is most likely the key, and a refusal that
            // printed it would put it on the screen as well as in the shell's history.
            [id, _, ..] => fail(
                Ending::Argument,
                t!(auth_gateway_key_argument, id = printable(id)),
            ),
            _ => gateway(rest.first().map(String::as_str)),
        },
    }
}

/// An option without the value after its `=`, which for `--key=` is the key.
fn option_name(flag: &str) -> &str {
    flag.split_once('=').map_or(flag, |(name, _)| name)
}

/// The refusal of a word after a way that takes no more.
fn unexpected(way: Way, argument: &str) -> ExitCode {
    fail(
        Ending::Argument,
        t!(
            auth_unexpected_argument,
            command = format!("bravebot auth login {}", way.name()),
            argument = printable(argument)
        ),
    )
}

/// The refusal of a word after a gateway's id. Not repeated, as for `login`: it is most likely
/// the key.
fn unexpected_gateway_word(verb: &str) -> ExitCode {
    fail(
        Ending::Argument,
        t!(
            auth_gateway_extra_word,
            command = format!("bravebot auth {verb} gateway")
        ),
    )
}

/// Sign in to every AWS account the configuration names, where it has no usable session.
///
/// The sign-in a session would make before its first turn (BACKEND-9), made now, so the URL and
/// the code are on a terminal somebody is looking at for that purpose.
///
/// Picking this way is the opt-in [`env_var::USE_BEDROCK`] states, so the accounts are the ones
/// [`bedrock_config`] reads, and it is recorded in the person's own settings file once the account
/// it turns on is signed in.
fn bedrock() -> ExitCode {
    let settings = Settings::load();
    let managed = Managed::load();
    let switch = accounts::bedrock_switch_now(&settings, &managed);
    let config = match bedrock_config(&settings, &managed) {
        Ok(config) => config,
        Err(problem) => return fail(Ending::Configuration, drawn_problem(&problem)),
    };
    let accounts = aws_accounts(&config, inherited_profile().as_deref());
    if accounts.is_empty() {
        return fail(
            Ending::Configuration,
            match switch {
                Switch::PinnedOff => t!(
                    auth_bedrock_pinned_off,
                    path = managed_path(),
                    switch = env_var::USE_BEDROCK
                ),
                Switch::Off => t!(auth_bedrock_off, switch = env_var::USE_BEDROCK),
                _ => no_aws_account(),
            },
        );
    }
    // Every account, past one that fails: each is a session of its own, and a profile that cannot
    // sign in says nothing about the next.
    let mut ending = ExitCode::SUCCESS;
    let mut switched_on = false;
    for (profile, account) in accounts {
        let signed_in = match Backend::sign_in_to(account, |line| println!("{line}")) {
            Err(failure) => Err(drawn(&failure)),
            // Asked again, because `aws sso login` can finish for a profile whose credentials still
            // cannot be exported, and the export is what a turn signs with.
            Ok(()) if !Backend::signed_in_to(account) => Err(t!(auth_aws_still_signed_out).into()),
            Ok(()) => Ok(()),
        };
        if signed_in.is_ok()
            && config
                .bedrock
                .as_ref()
                .is_some_and(|tier| std::ptr::eq(tier, account))
        {
            switched_on = true;
        }
        let profile = profile.as_deref().map(printable);
        match (signed_in, profile) {
            (Ok(()), Some(profile)) => {
                println!("{}", t!(auth_aws_profile_signed_in, profile = profile));
            }
            (Ok(()), None) => println!("{}", t!(auth_aws_default_signed_in)),
            (Err(failure), Some(profile)) => {
                ending = fail(
                    Ending::Failed,
                    t!(
                        auth_aws_profile_failed,
                        profile = profile,
                        failure = failure
                    ),
                );
            }
            (Err(failure), None) => {
                ending = fail(
                    Ending::Failed,
                    t!(auth_aws_default_failed, failure = failure),
                );
            }
        }
    }
    // An account a provider block names is used without the switch, so only the tier variables'
    // account signing in is a reason to record it.
    if !switched_on {
        return ending;
    }
    match switch {
        Switch::Pinned | Switch::PinnedOff | Switch::Off => {}
        Switch::Overruled => eprintln!(
            "{}",
            t!(auth_bedrock_overruled, switch = env_var::USE_BEDROCK)
        ),
        // INCOG-7: a session that leaves nothing behind records nothing either.
        Switch::Recordable if bravebot_core::incognito::engaged() => eprintln!(
            "{}",
            t!(
                auth_bedrock_not_recorded_incognito,
                switch = env_var::USE_BEDROCK
            )
        ),
        Switch::Recordable => {
            if let Err(problem) = record() {
                ending = fail(
                    Ending::Failed,
                    t!(
                        auth_bedrock_not_recorded,
                        switch = env_var::USE_BEDROCK,
                        problem = problem
                    ),
                );
            }
        }
    }
    ending
}

/// Set [`env_var::USE_BEDROCK`] to 1 in the person's own settings file, which is what every session
/// reads and the lowest layer, so a project file that turns Bedrock off still does.
///
/// A value the person wrote there is theirs, so the file is written only where it names nothing.
fn record() -> Result<(), String> {
    use accounts::{BedrockNotRecorded, BedrockRecorded};
    let Some(directory) = home::writable() else {
        return Err(t!(import_no_home).to_string());
    };
    let file = bravebot_config::user_settings_file(&directory);
    let shown = printable(&file.display().to_string());
    match accounts::record_bedrock(&directory) {
        Ok(BedrockRecorded::Already) => Ok(()),
        Ok(BedrockRecorded::Left) => {
            eprintln!(
                "{}",
                t!(
                    auth_bedrock_left,
                    file = shown,
                    switch = env_var::USE_BEDROCK
                )
            );
            Ok(())
        }
        Ok(BedrockRecorded::Written) => {
            println!(
                "{}",
                t!(
                    auth_bedrock_recorded,
                    file = shown,
                    switch = env_var::USE_BEDROCK
                )
            );
            Ok(())
        }
        Err(BedrockNotRecorded::Unwritable(why)) => Err(unrecordable(why, &file)),
        Err(BedrockNotRecorded::EnvNotABlock) => {
            Err(t!(auth_bedrock_env_not_a_block, file = shown))
        }
        Err(BedrockNotRecorded::Refused(problem)) => {
            Err(t!(import_not_written, file = shown, problem = problem))
        }
    }
}

fn unrecordable(why: Unwritable, file: &Path) -> String {
    let file = printable(&file.display().to_string());
    match why {
        Unwritable::NotADocument => t!(mcp_settings_not_a_document, path = file),
        Unwritable::TooLarge => t!(mcp_settings_too_large, path = file),
        Unwritable::Changed => t!(auth_bedrock_settings_changed, file = file),
    }
}

pub(crate) use bravebot_agent::accounts::inherited_profile;

/// A path made printable, since a path may hold control characters a terminal would act on.
fn shown(path: &Path) -> String {
    printable(&path.display().to_string())
}

/// The words of a failure of the AWS CLI or of the check after it, drawn. They carry the first line
/// the CLI wrote, which a profile or an environment variable can shape (LAYER-3).
fn drawn(failure: &dyn std::fmt::Display) -> String {
    printable_lines(&failure.to_string())
}

fn managed_path() -> String {
    shown(&bravebot_config::managed_file())
}

/// The refusal of an id that is not offered: the ids that are, and where the machine-level layer
/// names the gateways, the file that does, since that is why no known service is among them.
fn not_offered<'i>(ids: impl Iterator<Item = &'i str>, managed: bool) -> String {
    let ids = listed(ids);
    match managed {
        true => t!(
            auth_gateway_not_configured_managed,
            path = managed_path(),
            ids = ids
        ),
        false => t!(auth_gateway_not_configured, ids = ids),
    }
}

/// The line over the list of what a key can be stored for, which names the machine-level file where
/// that file names the gateways.
fn offers_heading(managed: &Managed) -> String {
    match managed.gateways() {
        Some(_) => t!(auth_gateways_heading_managed, path = managed_path()),
        None => t!(auth_gateways_heading).to_string(),
    }
}

/// What the gateway sign-in is handed besides the questions and the key.
struct Task<'a> {
    /// The gateways the configuration names, with the Bedrock accounts among them.
    providers: &'a [Provider],
    managed: &'a Managed,
    named: Option<&'a str>,
    /// Whether stdin and stderr are both terminals.
    terminal: bool,
    /// The state directory, `None` where nothing may be written.
    directory: Option<&'a Path>,
    lookup: &'a dyn Fn(&str) -> Option<String>,
}

/// Store a key for a service a key can be stored for, typed at the terminal with nothing drawn.
///
/// Never taken from the command line (CRED-24), where every process on the machine can read it and
/// the shell keeps it in its history. Every check that needs no answer is made before the key is
/// asked for, so nobody types a key only to be told it cannot be kept.
fn gateway(named: Option<&str>) -> ExitCode {
    // INCOG-7: a session that leaves nothing behind stores no key either.
    if bravebot_core::incognito::engaged() {
        return fail(Ending::Failed, t!(auth_gateway_not_while_incognito));
    }
    let config = Config::from_env();
    let providers = match key_entry::configured_gateways(&config) {
        Ok(providers) => providers.to_vec(),
        Err(problem) => return fail(Ending::Configuration, drawn_problem(problem)),
    };
    let managed = Managed::load();
    let directory = home::writable();
    let task = Task {
        providers: &providers,
        managed: &managed,
        named,
        // Both ends, as `import-providers` asks for them.
        terminal: at_a_terminal(),
        directory: directory.as_deref(),
        lookup: &|name| std::env::var(name).ok(),
    };
    sign_in_gateway_with_mode(
        &task,
        true,
        || Prompting::new(std::io::stdin().lock(), std::io::stderr()),
        bravebot_tui::hidden::read,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
    .code()
}

/// A configuration complaint as the terminal gets it. It can quote an endpoint value an environment
/// variable or a settings file chose, so its control characters are drawn as pictures (LAYER-3).
fn drawn_problem(problem: &ConfigError) -> String {
    crate::progress::printable_lines(&t!(cli_configuration_problem, problem = problem))
}

/// One line to a stream. A failed write is ignored, since stdout and stderr are the only places one
/// could be reported.
fn tell(to: &mut impl Write, line: impl Display) {
    writeln!(to, "{line}").unwrap_or_default();
}

fn refused(err: &mut impl Write, ending: Ending, message: impl Display) -> Ending {
    tell(err, ending.told(message));
    ending
}

/// What was answered about the service the key is for.
enum Asked<'a> {
    Nothing,
    /// A key is typed: none was stored, or it is to be replaced.
    Type(Offer<'a>),
    /// The key stored is kept.
    Keep(Offer<'a>),
}

/// What the checks that need no answer found.
struct Ready<'a> {
    managed: &'a Managed,
    offers: Vec<Offer<'a>>,
    named: Option<usize>,
    directory: &'a Path,
    stored: Keys,
}

/// The checks that need no answer, each of which refuses before anything is asked. They are
/// [`key_entry`]'s, with the terminal's own check between the offer and the place it is stored.
fn ready<'a>(task: &Task<'a>, err: &mut impl Write) -> Result<Ready<'a>, Ending> {
    let (offers, named) = match key_entry::gateway_offers(task.providers, task.managed, task.named)
    {
        Ok(found) => found,
        Err(refusal) => return Err(gateway_refused(err, task, refusal)),
    };
    if !task.terminal {
        return Err(refused(
            err,
            Ending::Argument,
            t!(auth_gateway_needs_a_terminal),
        ));
    }
    let (directory, stored) = match key_entry::gateway_place(task.directory) {
        Ok(place) => place,
        Err(refusal) => return Err(gateway_refused(err, task, refusal)),
    };
    Ok(Ready {
        managed: task.managed,
        offers,
        named,
        directory,
        stored,
    })
}

/// A refusal of [`key_entry`]'s, as the terminal words it.
fn gateway_refused(err: &mut impl Write, task: &Task<'_>, refusal: key_entry::Refusal) -> Ending {
    use key_entry::Refusal;
    match refusal {
        Refusal::NoneOffered => refused(
            err,
            Ending::Configuration,
            t!(auth_gateway_none_configured, path = managed_path()),
        ),
        // Not repeated back either: a word naming no gateway may be the key, typed where the id goes
        // by somebody who took it for the argument.
        Refusal::NotOffered(ids) => refused(
            err,
            Ending::Argument,
            not_offered(
                ids.iter().map(String::as_str),
                task.managed.gateways().is_some(),
            ),
        ),
        Refusal::Nowhere => refused(err, Ending::Failed, t!(auth_gateway_no_home)),
        Refusal::KeysUnreadable => refused(
            err,
            Ending::Failed,
            t!(
                auth_gateway_keys_unreadable,
                path = shown(&task.directory.map(keys::file).unwrap_or_default())
            ),
        ),
        Refusal::Incognito
        | Refusal::Misconfigured
        | Refusal::BraveUnreadable
        | Refusal::NeedsProject
        | Refusal::CannotRecord(_) => {
            unreachable!("not a refusal of the offers or of the place a gateway key is stored")
        }
    }
}

/// Shared presentation data for one gateway offer, used by both the inline selector and the
/// numbered fallback list.
struct GatewayDisplay {
    id: String,
    host: String,
    vertex_note: Option<&'static str>,
    stored_note: Option<&'static str>,
}

fn gateway_display(offer: &Offer<'_>, stored: &Keys) -> GatewayDisplay {
    GatewayDisplay {
        id: printable(offer.id()),
        host: printable(&offer.provider.host_in(|name| std::env::var(name).ok())),
        vertex_note: offer
            .provider
            .is_google_vertex()
            .then(|| t!(auth_service_google_vertex)),
        stored_note: stored.get(offer.id()).map(|_| t!(auth_gateway_key_stored)),
    }
}

/// Ask which service the key is for and, where one is stored for it, whether to replace it.
///
/// A service whose block has to be recorded is checked before the question about replacing a key,
/// so nobody answers it and is then told the sign-in cannot be finished. Vertex AI, whose block
/// states a project and a location, is checked before those are asked for, and again with them.
fn asked<'a, R: BufRead, W: Write>(
    ready: &Ready<'a>,
    settings: &Path,
    interactive: bool,
    open_questions: impl FnOnce() -> Prompting<R, W>,
    err: &mut impl Write,
) -> Result<Asked<'a>, Ending> {
    let named = ready.named.and_then(|at| ready.offers.get(at));
    let heading = offers_heading(ready.managed);
    let inline_picked = if interactive && named.is_none() && ready.offers.len() > 1 {
        let options: Vec<SelectOption> = ready
            .offers
            .iter()
            .map(|offer| {
                let row = gateway_display(offer, &ready.stored);
                let mut description = row.host;
                if let Some(note) = row.vertex_note {
                    description.push_str(&format!(" ({note})"));
                }
                SelectOption {
                    label: row.id,
                    description,
                    badge: row.stored_note.map(str::to_string),
                }
            })
            .collect();
        let prompt = SelectPrompt {
            title: &heading,
            subtitle: None,
            options: &options,
            initial: 0,
            footer: t!(inline_select_keys),
        };
        match select_inline(&prompt) {
            SelectOutcome::Selected(idx) => Some(&ready.offers[idx]),
            SelectOutcome::Cancelled => return Ok(Asked::Nothing),
            SelectOutcome::Unavailable => None,
        }
    } else {
        None
    };

    let mut asking = open_questions();
    let picked = match inline_picked {
        Some(offer) => offer,
        None => match which_gateway(&mut asking, &ready.offers, named, &ready.stored, &heading) {
            Ok(Some(offer)) => offer,
            Ok(None) => return Ok(Asked::Nothing),
            Err(refusal) => return Err(refused(err, Ending::Argument, refusal)),
        },
    };
    let offer = if picked.takes_a_project() {
        cannot_record(err, picked, settings)?;
        match vertex_offer(&mut asking, err)? {
            Some(offer) => offer,
            None => return Ok(Asked::Nothing),
        }
    } else {
        picked.clone()
    };
    if offer.unconfigured {
        cannot_record(err, &offer, settings)?;
    }
    Ok(match replaced(&mut asking, &offer, &ready.stored) {
        true => Asked::Type(offer),
        false => Asked::Keep(offer),
    })
}

/// The refusal to go on where the block `offer` needs cannot be recorded, which is said before a key
/// is asked for.
fn cannot_record(err: &mut impl Write, offer: &Offer<'_>, settings: &Path) -> Result<(), Ending> {
    match with_block(offer, settings) {
        Ok(_) => Ok(()),
        Err(problem) => Err(refused(
            err,
            Ending::Failed,
            t!(
                auth_gateway_cannot_record,
                id = printable(offer.id()),
                problem = problem
            ),
        )),
    }
}

/// Ask for the project and location Vertex AI is reached with, and return the offer they name.
///
/// No project is express mode, which needs the key alone, so the location is asked for only where
/// a project is given. A value an endpoint cannot be built from ends the command with the argument
/// status before a key is asked for and names which answer was refused, never its text. The end of
/// the input answers nothing, which is not the same as answering that there is no project.
fn vertex_offer<R: BufRead, W: Write>(
    asking: &mut Prompting<R, W>,
    err: &mut impl Write,
) -> Result<Option<Offer<'static>>, Ending> {
    let Some(project) = asking.answer(t!(auth_vertex_project_question)) else {
        return Ok(None);
    };
    let location = match project.is_empty() || key_entry::check_vertex_project(&project).is_err() {
        true => String::new(),
        false => match asking.answer(t!(auth_vertex_location_question)) {
            Some(location) => location,
            None => return Ok(None),
        },
    };
    match key_entry::google_vertex_offer(&project, &location) {
        Ok(offer) => Ok(Some(offer)),
        Err(key_entry::VertexFault::Project) => Err(refused(
            err,
            Ending::Argument,
            t!(auth_vertex_project_refused),
        )),
        Err(key_entry::VertexFault::Location) => Err(refused(
            err,
            Ending::Argument,
            t!(auth_vertex_location_refused),
        )),
    }
}

/// The sign-in of `bravebot auth login gateway`, over the places it reads and writes, so a test
/// runs the whole of it: the pick, the key, where it is stored and the block that names its id.
///
/// `open_questions` is called for the questions and what it returns is let go before the key is
/// read, so the lock on stdin is released before the terminal is read for the key.
#[cfg(test)]
fn sign_in_gateway<R: BufRead, W: Write>(
    task: &Task<'_>,
    open_questions: impl FnOnce() -> Prompting<R, W>,
    read_key: impl FnOnce(&str) -> std::io::Result<Option<Secret>>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    sign_in_gateway_with_mode(task, false, open_questions, read_key, out, err)
}

fn sign_in_gateway_with_mode<R: BufRead, W: Write>(
    task: &Task<'_>,
    interactive: bool,
    open_questions: impl FnOnce() -> Prompting<R, W>,
    read_key: impl FnOnce(&str) -> std::io::Result<Option<Secret>>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    let ready = match ready(task, err) {
        Ok(ready) => ready,
        Err(ending) => return ending,
    };
    let settings = bravebot_config::user_settings_file(ready.directory);
    let offer = match asked(&ready, &settings, interactive, open_questions, err) {
        Ok(Asked::Type(offer)) => offer,
        Ok(Asked::Keep(offer)) => {
            return record_kept(&offer, ready.directory, &settings, out, err);
        }
        Ok(Asked::Nothing) => return Ending::Done,
        Err(ending) => return ending,
    };

    // BACKEND-16 reads a variable before a stored key, so one set here is what a session sends, and
    // that is said before the key is typed rather than after it is kept.
    if let Some(variable) =
        key_entry::variable_in_force(&offer.provider, |name| (task.lookup)(name))
    {
        tell(err, t!(auth_gateway_variable_wins, variable = variable));
    }
    let question = t!(
        auth_gateway_key_question,
        id = printable(offer.id()),
        host = printable(&offer.provider.host_in(|name| std::env::var(name).ok()))
    );
    let key = match read_key(&question) {
        Ok(Some(key)) => key,
        Ok(None) => {
            tell(err, t!(auth_gateway_nothing_stored));
            return record_kept(&offer, ready.directory, &settings, out, err);
        }
        Err(error) => {
            return refused(
                err,
                Ending::Failed,
                t!(auth_gateway_not_read, error = error.to_string()),
            );
        }
    };
    store_key(&offer, key, &ready, &settings, out, err)
}

/// Store the key typed for `offer`, then record the block that names its id where one is needed.
fn store_key(
    offer: &Offer<'_>,
    key: Secret,
    ready: &Ready<'_>,
    settings: &Path,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    let path = keys::file(ready.directory);
    match key_entry::store_gateway_key(ready.directory, offer.id(), key) {
        Ok(()) => {}
        Err(key_entry::StoreError::KeysUnreadable) => {
            return refused(
                err,
                Ending::Failed,
                t!(auth_gateway_keys_unreadable, path = shown(&path)),
            );
        }
        Err(key_entry::StoreError::NotStored(error)) => {
            return refused(
                err,
                Ending::Failed,
                t!(
                    auth_gateway_not_stored,
                    path = shown(&path),
                    error = printable(&error.to_string())
                ),
            );
        }
    }
    // Said once the block is recorded where one is needed, since until then no session sends the key.
    if offer.unconfigured
        && let Err(problem) = record_block(offer, settings)
    {
        return not_recorded(err, offer, settings, problem);
    }
    let (id, host) = (
        printable(offer.id()),
        printable(&offer.provider.host_in(|name| std::env::var(name).ok())),
    );
    tell(
        out,
        match (offer.unconfigured, offer.provider.written_in_entry()) {
            (false, true) => t!(
                auth_gateway_stored,
                id = id,
                path = shown(&path),
                host = host
            ),
            // Configured by the environment alone, so no block is recorded: one would replace what
            // the variables configure.
            (false, false) => t!(
                auth_gateway_stored_from_environment,
                id = id,
                path = shown(&path),
                host = host,
                variable = listed(offer.provider.env.iter().map(String::as_str)),
                project = env_var::GOOGLE_CLOUD_PROJECT
            ),
            (true, _) => t!(
                auth_gateway_stored_and_recorded,
                id = id,
                path = shown(&path),
                file = shown(settings),
                host = host
            ),
        },
    );
    Ending::Done
}

/// The person's settings with a block naming `offer`'s id added, or what stops one being added.
///
/// A file that names the id already is not added to, whether it names a block or something a block
/// is not: the entry a gateway needs is the person's to write there.
fn with_block(offer: &Offer<'_>, settings: &Path) -> Result<Destination, String> {
    key_entry::with_block(offer, settings).map_err(|failed| block_refused(failed, offer, settings))
}

fn block_refused(failed: key_entry::BlockError, offer: &Offer<'_>, settings: &Path) -> String {
    match failed {
        key_entry::BlockError::Unwritable(why) => unrecordable(why, settings),
        key_entry::BlockError::NamesTheId => t!(
            auth_gateway_entry_not_a_service,
            file = shown(settings),
            id = printable(offer.id())
        ),
    }
}

/// Record the block that names `offer`'s id, which is `"provider": {"<id>": {}}` for a known service,
/// the reading that reaches the host compiled in for the id and names no variable and no key, and
/// for Vertex AI the entry stating the project and location its host is built from.
fn record_block(offer: &Offer<'_>, settings: &Path) -> Result<(), String> {
    crate::import::write(&with_block(offer, settings)?, unrecordable)
}

fn recorded(offer: &Offer<'_>, settings: &Path) -> String {
    t!(
        auth_gateway_recorded,
        file = shown(settings),
        id = printable(offer.id()),
        host = printable(&offer.provider.host_in(|name| std::env::var(name).ok()))
    )
}

/// The failure to record a block for a key that is stored, which leaves the key as it is, names the
/// entry to add by hand and never repeats the key.
fn not_recorded(
    err: &mut impl Write,
    offer: &Offer<'_>,
    settings: &Path,
    problem: String,
) -> Ending {
    refused(
        err,
        Ending::Failed,
        t!(
            auth_gateway_not_recorded,
            id = printable(offer.id()),
            entry = format!(
                r#""provider": {{"{}": {}}}"#,
                printable(offer.id()),
                offer.entry_text()
            ),
            file = shown(settings),
            problem = problem
        ),
    )
}

/// Record the block for a key that was already stored, where no block names its id.
///
/// A key stored for a known id that no block names is sent by no session, so keeping it, or
/// replacing it and not typing another, still records the block, which leaves nothing to add by
/// hand. Nothing is recorded for an id no key is stored for.
fn record_kept(
    offer: &Offer<'_>,
    directory: &Path,
    settings: &Path,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    if !offer.unconfigured {
        return Ending::Done;
    }
    // Read again, since another command may have forgotten the key meanwhile.
    match Keys::read(directory) {
        Ok(stored) if stored.get(offer.id()).is_some() => {}
        Ok(_) => return Ending::Done,
        Err(keys::Unreadable) => {
            return refused(
                err,
                Ending::Failed,
                t!(
                    auth_gateway_keys_unreadable,
                    path = shown(&keys::file(directory))
                ),
            );
        }
    }
    match record_block(offer, settings) {
        Ok(()) => {
            tell(out, recorded(offer, settings));
            Ending::Done
        }
        Err(problem) => not_recorded(err, offer, settings, problem),
    }
}

/// What the Google sign-in is handed besides the questions and the login.
struct GoogleTask<'a> {
    /// INCOG-7: the sign-in records a block, which a session that leaves nothing behind does not.
    incognito: bool,
    /// The gateways the configuration names, which include the Vertex AI service the environment
    /// names where no block does.
    providers: &'a [Provider],
    managed: &'a Managed,
    /// Whether stdin and stderr are both terminals.
    terminal: bool,
    /// Whether the Google Cloud CLI is on the usable part of `PATH`.
    installed: bool,
    /// What the sign-in file of bravebot's own holds, which decides whether the client is asked for.
    own: OwnFile,
    /// The state directory, `None` where nothing may be written.
    directory: Option<&'a Path>,
    /// Where a variable the configuration reads is looked up.
    lookup: &'a dyn Fn(&str) -> Option<String>,
}

/// What `google-account.json` is on this machine, a fact about the file and not a branch on what a
/// reply or a page said: the client in it is the person's own, written by a sign-in they made.
enum OwnFile {
    /// No sign-in is held.
    Nothing,
    /// A sign-in is held, made under this client.
    Client(google_own::Client),
    /// A file is held that cannot be read or holds a client this version does not take.
    Unusable,
}

impl OwnFile {
    /// The file as a turn would find it now.
    fn read() -> Self {
        match google_own::Account::load() {
            Ok(Some(account)) => account.client().map_or(OwnFile::Unusable, OwnFile::Client),
            Ok(None) | Err(google_own::AccountError::Nowhere { .. }) => OwnFile::Nothing,
            Err(_) => OwnFile::Unusable,
        }
    }
}

/// The block a Google sign-in adds, with the project typed for it.
struct Added {
    /// The settings as they were read before the login, which the write is refused to change.
    destination: Destination,
    project: String,
    offer: Offer<'static>,
}

/// What recording the sign-in does to the person's settings.
enum Recording {
    /// No block names `google-vertex`, so the block of this sign-in is added to the settings as they
    /// were read before the login, and the write is refused where they changed since.
    Add(Box<Added>),
    /// A block or the environment already configures `google-vertex` so that a session sends it the
    /// Google Cloud CLI's token.
    Already,
    /// A block or the environment configures `google-vertex` another way, which is the person's.
    Left,
}

/// `bravebot auth login google`: sign in to Google with the Google Cloud CLI, which is the sign-in a
/// session makes before a turn (BACKEND-65), and record the project the requests go to.
fn google() -> ExitCode {
    let config = Config::from_env();
    let providers = match key_entry::configured_gateways(&config) {
        Ok(providers) => providers.to_vec(),
        Err(problem) => return fail(Ending::Configuration, drawn_problem(problem)),
    };
    let managed = Managed::load();
    let directory = home::writable();
    let task = GoogleTask {
        incognito: bravebot_core::incognito::engaged(),
        providers: &providers,
        managed: &managed,
        // Both ends, as `import-providers` asks for them.
        terminal: at_a_terminal(),
        installed: gcloud::is_installed(),
        own: OwnFile::read(),
        directory: directory.as_deref(),
        lookup: &|name| std::env::var(name).ok(),
    };
    choose_google_sign_in(
        &task,
        || Prompting::new(std::io::stdin().lock(), std::io::stderr()),
        bravebot_tui::hidden::read,
        own_google_sign_in,
        |say| gcloud::sign_in_checked(say),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
    .code()
}

/// The sign-in of bravebot's own, in a browser, under `client`.
fn own_google_sign_in(
    client: &google_own::Client,
) -> Result<google_own::SignedIn, google_own::SignInError> {
    google_own::sign_in(
        &google_own::Hosts::compiled_in(),
        client,
        bravebot_net::Transport::shared().agent_config_builder(),
        &google_own::Limits::default(),
        &google_own::Pages {
            done: t!(chatgpt_page_done),
            not_found: t!(chatgpt_page_not_found),
        },
        &std::sync::atomic::AtomicBool::new(false),
        announce_google,
    )
}

/// Show the address and the port, then ask for the browser. The address is written first, whether
/// or not a browser can be opened, and the sign-in waits for the browser either way.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a terminal that cannot be flushed has nobody to tell, and the browser is asked either way"
)]
fn announce_google(announcement: &google_own::Announcement<'_>) {
    let mut shown = std::io::stderr();
    tell(&mut shown, t!(auth_google_open_this));
    tell(&mut shown, announcement.url);
    tell(&mut shown, t!(chatgpt_waiting, port = announcement.port));
    let _ = shown.flush();
    bravebot_tui::opener::open_address(announcement.url);
}

/// `bravebot auth login google`: the person's own OAuth client, or the Google Cloud CLI where none
/// is given.
///
/// The refusals that need no answer come first, in the order of [`refusals_before_asking`]. The
/// client is asked for only where it applies, from facts about this machine and never from
/// untrusted bytes:
///
/// - Where a usable Google Cloud CLI is installed and no sign-in file is held, the client is not
///   asked for and the Google Cloud CLI route runs with its own steps.
/// - Where no usable CLI is installed, the client id is asked for first with a plain question, and
///   an empty answer is refused, since nothing else is left to sign in with.
/// - Where a sign-in file is held, its client is offered: nothing typed signs in again under it, and
///   another id replaces it. A file that cannot be read has no client to offer, so the id is asked
///   for as where no CLI is installed.
///
/// The client secret, where an id is typed, is read with nothing drawn as it is typed. Both are only
/// ever typed: no setting, variable, model or workspace names a client. Where the id is refused,
/// nothing is started and nothing is recorded.
fn choose_google_sign_in<R: BufRead, W: Write>(
    task: &GoogleTask<'_>,
    mut open_questions: impl FnMut() -> Prompting<R, W>,
    read_secret: impl FnOnce(&str) -> std::io::Result<Option<Secret>>,
    own_login: impl FnOnce(&google_own::Client) -> Result<google_own::SignedIn, google_own::SignInError>,
    cli_login: impl FnOnce(&mut dyn FnMut(String)) -> Result<Signed, GcloudError>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    let (existing, directory) = match refusals_before_asking(task, err) {
        Ok(found) => found,
        Err(ending) => return ending,
    };
    if matches!(task.own, OwnFile::Nothing) && task.installed {
        return sign_in_google(task, open_questions, cli_login, out, err);
    }
    // The lock on stdin is let go before the secret is read, as the gateway key's is.
    let answered = {
        let mut asking = open_questions();
        match &task.own {
            OwnFile::Client(stored) => {
                let id = printable(stored.id());
                asking.say(&match stored.secret() {
                    Some(_) => t!(auth_google_client_held, id = id),
                    None => t!(auth_google_client_held_no_secret, id = id),
                });
                asking.answer(t!(auth_google_client_keep_question))
            }
            OwnFile::Nothing | OwnFile::Unusable => asking.answer(t!(auth_google_client_question)),
        }
    };
    let Some(id) = answered else {
        return Ending::Done;
    };
    let client = match (id.is_empty(), &task.own) {
        (true, OwnFile::Client(stored)) => stored.clone(),
        (true, OwnFile::Unusable) => {
            return refused(err, Ending::Failed, t!(auth_google_file_needs_client));
        }
        (true, OwnFile::Nothing) => {
            return refused(err, Ending::Failed, t!(auth_google_no_client_no_cli));
        }
        (false, _) => {
            let secret = match read_secret(t!(auth_google_secret_question)) {
                Ok(secret) => secret,
                Err(error) => {
                    return refused(
                        err,
                        Ending::Failed,
                        t!(auth_google_secret_not_read, error = error.to_string()),
                    );
                }
            };
            match google_own::Client::new(&id, secret.as_ref().map(Secret::expose)) {
                Ok(client) => client,
                Err(google_own::NotAClient::Id) => {
                    return refused(err, Ending::Argument, t!(auth_google_client_id_refused));
                }
                Err(google_own::NotAClient::Secret) => {
                    return refused(err, Ending::Argument, t!(auth_google_client_secret_refused));
                }
            }
        }
    };
    let settings = bravebot_config::user_settings_file(directory);
    let recording = match recording_for(task, existing, &settings, open_questions, err) {
        Ok(recording) => recording,
        Err(ending) => return ending,
    };
    match own_login(&client) {
        Ok(signed) => tell(
            out,
            t!(
                auth_google_own_signed_in,
                expires = signed.expires,
                path = crate::progress::printable_path(&signed.stored_in)
            ),
        ),
        Err(stopped) => return refused(err, Ending::Failed, said_of_google_sign_in(&stopped)),
    }
    record_google(recording, &settings, true, out, err)
}

/// The sentence for why the sign-in stopped, chosen from the step and the class of a status. None
/// quotes a reply, a request or a callback.
fn said_of_google_sign_in(stopped: &google_own::SignInError) -> String {
    use google_own::SignInError;
    let class = |class: &google_own::Class| match class {
        google_own::Class::Refused => t!(chatgpt_class_refused),
        google_own::Class::RateLimited => t!(chatgpt_class_rate_limited),
        google_own::Class::Unavailable => t!(chatgpt_class_unavailable),
        google_own::Class::Incomplete => t!(chatgpt_class_incomplete),
        google_own::Class::Transport => t!(chatgpt_class_transport),
    };
    match stopped {
        SignInError::Listener => t!(chatgpt_failed_listener).into(),
        SignInError::TimedOut => t!(chatgpt_failed_timed_out).into(),
        SignInError::NoCode => t!(auth_google_own_failed_no_code).into(),
        SignInError::Exchange(failed) => {
            t!(auth_google_own_failed_exchange, reason = class(failed))
        }
        SignInError::NoScope => t!(auth_google_own_failed_no_scope).into(),
        SignInError::NoRefreshToken => t!(auth_google_own_failed_no_refresh_token).into(),
        SignInError::Clock => t!(auth_google_own_failed_clock).into(),
        SignInError::Store(failure) => said_of_google_account(failure),
        SignInError::Cancelled => t!(chatgpt_failed_cancelled).into(),
    }
}

/// The sentence for why the stored Google sign-in could not be read, written or removed.
fn said_of_google_account(failure: &google_own::AccountError) -> String {
    use google_own::{AccountError, Defect};
    match failure {
        AccountError::Nowhere { detail } => {
            t!(google_account_nowhere, detail = printable(detail))
        }
        AccountError::Unusable { detail } => {
            t!(google_account_unusable, detail = printable(detail))
        }
        AccountError::Malformed(defect) => t!(
            google_account_malformed,
            defect = match defect {
                Defect::Empty => t!(chatgpt_defect_empty),
                Defect::NotJson => t!(chatgpt_defect_not_json),
                Defect::OtherVersion => t!(chatgpt_defect_other_version),
                Defect::MissingField => t!(chatgpt_defect_missing_field),
                Defect::NoExpiry => t!(chatgpt_defect_no_expiry),
            }
        ),
        AccountError::Unwritable { detail } => {
            t!(google_account_unwritable, detail = printable(detail))
        }
    }
}

/// The block a Google sign-in adds where no block or variable configures the service, or the
/// ending of the command where the project is not given, is refused, or the file cannot take the block.
///
/// Asked once the checks that need no answer are made, and the lock on stdin is let go before the
/// login starts. The rule the endpoint is built under holds the project, so one this accepts is one
/// a session can reach.
fn block_to_add<R: BufRead, W: Write>(
    open_questions: impl FnOnce() -> Prompting<R, W>,
    settings: &Path,
    err: &mut impl Write,
) -> Result<Recording, Ending> {
    let answered = open_questions().answer(t!(auth_google_project_question));
    let project = match answered {
        Some(project) if !project.is_empty() => project,
        _ => return Err(Ending::Done),
    };
    let Ok(offer) = key_entry::google_cloud_offer(&project, "") else {
        return Err(refused(
            err,
            Ending::Argument,
            t!(auth_google_project_refused),
        ));
    };
    match with_block(&offer, settings) {
        Ok(destination) => Ok(Recording::Add(Box::new(Added {
            destination,
            project,
            offer,
        }))),
        Err(problem) => Err(refused(
            err,
            Ending::Failed,
            t!(auth_google_cannot_record, problem = problem),
        )),
    }
}

/// The sign-in of `bravebot auth login google`, over the places it reads and writes, so a test runs
/// the whole of it: the project, the login and the block that names the project.
///
/// Every check that needs no answer is made before the project is asked for, and the project is
/// checked before the login starts, so a refusal starts no program and writes nothing. Where a block
/// or the environment already configures the service the project is not asked for, since nothing
/// would use it: the login runs and the result is worded from that configuration. The lines
/// the Google Cloud CLI writes are untrusted, so they are drawn before they are shown, and nothing
/// else it printed is repeated.
fn sign_in_google<R: BufRead, W: Write>(
    task: &GoogleTask<'_>,
    open_questions: impl FnOnce() -> Prompting<R, W>,
    login: impl FnOnce(&mut dyn FnMut(String)) -> Result<Signed, GcloudError>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    let (existing, directory) = match refusals_before_asking(task, err) {
        Ok(found) => found,
        Err(ending) => return ending,
    };
    if !task.installed {
        return refused(err, Ending::Failed, t!(auth_google_not_installed));
    }

    let settings = bravebot_config::user_settings_file(directory);
    let recording = match recording_for(task, existing, &settings, open_questions, err) {
        Ok(recording) => recording,
        Err(ending) => return ending,
    };

    let signed = {
        let mut show = |line: String| tell(&mut *out, printable(&line));
        login(&mut show)
    };
    match signed {
        Ok(Signed::Already) => tell(out, t!(auth_google_already_signed_in)),
        Ok(Signed::Now) => tell(out, t!(auth_google_signed_in)),
        // Not quoted: what the CLI printed can hold a token, a path or an account.
        Err(GcloudError::NotInstalled) => {
            return refused(err, Ending::Failed, t!(auth_google_not_installed));
        }
        Err(GcloudError::Refused { .. }) => {
            return refused(err, Ending::Failed, t!(auth_google_failed));
        }
    }

    record_google(recording, &settings, false, out, err)
}

/// The refusals every Google sign-in makes before anything is asked, in this order: an incognito
/// session, a machine-level layer that names other gateways, no terminal, and no state directory.
/// Whether the Google Cloud CLI is installed is not one of them, since a sign-in with a client of
/// the person's own needs no CLI.
///
/// The block that already names `google-vertex` and the state directory are what it returns.
fn refusals_before_asking<'a>(
    task: &GoogleTask<'a>,
    err: &mut impl Write,
) -> Result<(Option<&'a Provider>, &'a Path), Ending> {
    if task.incognito {
        return Err(refused(
            err,
            Ending::Failed,
            t!(auth_google_not_while_incognito),
        ));
    }
    let existing = task
        .providers
        .iter()
        .find(|provider| provider.is_google_vertex());
    // The layer replaces the blocks a person wrote, so one recorded in the person's file is not read.
    if existing.is_none() && task.managed.gateways().is_some() {
        return Err(refused(
            err,
            Ending::Configuration,
            t!(auth_google_managed, path = managed_path()),
        ));
    }
    if !task.terminal {
        return Err(refused(
            err,
            Ending::Argument,
            t!(auth_google_needs_a_terminal),
        ));
    }
    let Some(directory) = task.directory else {
        return Err(refused(err, Ending::Failed, t!(import_no_home)));
    };
    Ok((existing, directory))
}

/// What recording the sign-in does, asking for the project only where no block or variable names
/// one.
fn recording_for<R: BufRead, W: Write>(
    task: &GoogleTask<'_>,
    existing: Option<&Provider>,
    settings: &Path,
    open_questions: impl FnOnce() -> Prompting<R, W>,
    err: &mut impl Write,
) -> Result<Recording, Ending> {
    match existing {
        // The block or the variable is the person's and names its own project, so a project typed
        // here would be written nowhere and passed to nothing.
        Some(block) if block.needs_google_cloud_token(task.lookup) => Ok(Recording::Already),
        Some(_) => Ok(Recording::Left),
        None => block_to_add(open_questions, settings, err),
    }
}

/// Write the block of `recording` and say so, once the sign-in has worked. `own` is whether the
/// sign-in was the program's own, which the sentences say, since they otherwise name the Google
/// Cloud CLI.
fn record_google(
    recording: Recording,
    settings: &Path,
    own: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    match recording {
        Recording::Already if own => tell(out, t!(auth_google_own_already_recorded)),
        Recording::Already => tell(out, t!(auth_google_already_recorded)),
        Recording::Left => tell(out, t!(auth_google_left)),
        Recording::Add(added) => {
            let Added {
                destination,
                project,
                offer,
            } = *added;
            match crate::import::write(&destination, unrecordable) {
                Ok(()) => tell(
                    out,
                    t!(
                        auth_google_recorded,
                        file = shown(settings),
                        project = printable(&project),
                        host = printable(&offer.provider.host_in(|name| std::env::var(name).ok()))
                    ),
                ),
                Err(problem) => {
                    return refused(
                        err,
                        Ending::Failed,
                        t!(
                            auth_google_not_recorded,
                            entry = format!(
                                r#""provider": {{"{}": {}}}"#,
                                printable(offer.id()),
                                offer.entry_text()
                            ),
                            file = shown(settings),
                            problem = problem
                        ),
                    );
                }
            }
        }
    }
    Ending::Done
}

/// The service the key is for, `None` where nothing was picked, or the refusal of an answer that
/// names none of those listed.
///
/// One offered, or one named, is not asked about.
fn which_gateway<'o, 'c, R: BufRead, W: Write>(
    asking: &mut Prompting<R, W>,
    offers: &'o [Offer<'c>],
    named: Option<&'o Offer<'c>>,
    stored: &Keys,
    heading: &str,
) -> Result<Option<&'o Offer<'c>>, String> {
    let offer = match (named, offers) {
        (Some(named), _) => named,
        (None, [only]) => only,
        (None, _) => {
            asking.say(heading);
            // In characters, which is what the padding counts; an id is free text in settings.
            let width = offers.iter().map(|offer| offer.id().chars().count()).max();
            for (number, offer) in (1..).zip(offers) {
                let row = gateway_display(offer, stored);
                let held = row
                    .stored_note
                    .map_or_else(String::new, |note| format!(" ({note})"));
                let named = row
                    .vertex_note
                    .map_or_else(String::new, |note| format!(" ({note})"));
                asking.say(&format!(
                    "  {number}. {:<width$}  {}{held}{named}",
                    row.id,
                    row.host,
                    width = width.unwrap_or(0)
                ));
            }
            let answer = match asking.answer(t!(auth_which_gateway)) {
                Some(answer) if !answer.is_empty() => answer,
                _ => return Ok(None),
            };
            let picked = crate::plain::numbered_row(&answer, offers)
                .or_else(|| offers.iter().find(|offer| offer.id() == answer));
            match picked {
                Some(offer) => offer,
                None => {
                    return Err(t!(auth_not_a_listed_gateway, answer = printable(&answer)));
                }
            }
        }
    };
    Ok(Some(offer))
}

/// Whether a key is to be typed for `offer`: where one is stored already, only on a yes, because
/// the one replaced is gone once the file is written.
fn replaced<R: BufRead, W: Write>(
    asking: &mut Prompting<R, W>,
    offer: &Offer<'_>,
    stored: &Keys,
) -> bool {
    if stored.get(offer.id()).is_none() {
        return true;
    }
    let id = printable(offer.id());
    asking.say(&match offer.unconfigured {
        false => t!(auth_gateway_key_held, id = id),
        true => t!(auth_gateway_key_held_unrecorded, id = id),
    });
    asking.ask(&[], t!(auth_gateway_replace)) == Decision::Approve
}

/// How one sign-in stands, as `bravebot auth status` reports it.
///
/// Every text in it is a count or a fixed sentence: nothing here is built from a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    /// Usable now.
    SignedIn(String),
    /// Nothing is there, or what was there has lapsed, and signing in fixes it.
    NotSignedIn(String),
    /// Something is there and signing in again would not make it usable.
    Unusable(String),
    /// The configuration cannot be read, so the question has no answer.
    Misconfigured(String),
}

impl Standing {
    fn usable(&self) -> bool {
        matches!(self, Standing::SignedIn(_))
    }

    fn said(&self) -> String {
        match self {
            Standing::SignedIn(detail) => t!(auth_status_signed_in, detail = detail),
            Standing::NotSignedIn(detail) => t!(auth_status_not_signed_in, detail = detail),
            Standing::Unusable(detail) | Standing::Misconfigured(detail) => {
                t!(auth_status_unusable, detail = detail)
            }
        }
    }
}

/// One sign-in with the name it is reported under: a way, and the account or gateway under it.
type Line = (String, Standing);

/// `bravebot auth status [way]`: one line per sign-in, and an exit status that says whether it is
/// usable.
///
/// Reads what a turn reads and writes nothing. With a way named, every sign-in under it has to be
/// usable. With none named, one is enough, since nobody holds all of them and a script asking
/// whether bravebot can run is asking about the set.
fn status(args: &[String]) -> ExitCode {
    let Some((word, rest)) = args.split_first() else {
        return report(
            &[
                Way::Brave,
                Way::Bedrock,
                Way::Gateway,
                Way::ChatGpt,
                Way::Xai,
                Way::Google,
            ],
            None,
            false,
        );
    };
    if word.starts_with('-') {
        return fail(
            Ending::Argument,
            t!(cli_unknown_option, flag = printable(option_name(word))),
        );
    }
    let Some(way) = Way::named(word) else {
        return refused_with_the_forms(t!(auth_unknown_way, way = printable(word)));
    };
    if way == Way::Import {
        return fail(Ending::Argument, t!(auth_status_import));
    }
    let takes = usize::from(way == Way::Gateway);
    if let Some(flag) = rest.iter().find(|word| word.starts_with('-')) {
        return fail(
            Ending::Argument,
            t!(cli_unknown_option, flag = printable(option_name(flag))),
        );
    }
    if way == Way::Gateway && rest.len() > takes {
        return unexpected_gateway_word("status");
    }
    if let Some(extra) = rest.get(takes) {
        return fail(
            Ending::Argument,
            t!(
                auth_unexpected_argument,
                command = format!("bravebot auth status {}", way.name()),
                argument = printable(extra)
            ),
        );
    }
    report(&[way], rest.first().map(String::as_str), true)
}

/// Print the standing of each of `ways`, then end as [`verdict`] says.
fn report(ways: &[Way], gateway_id: Option<&str>, named: bool) -> ExitCode {
    let which = match ways {
        [Way::Brave] => accounts::Which::Brave,
        [Way::Bedrock] => accounts::Which::Bedrock,
        [Way::Gateway] => accounts::Which::Gateways(gateway_id.map(str::to_string)),
        [Way::ChatGpt] => accounts::Which::ChatGpt,
        [Way::Xai] => accounts::Which::Xai,
        [Way::Google] => accounts::Which::EveryGoogle,
        _ => accounts::Which::All,
    };
    // No time limit for AWS, so a slow AWS CLI is waited for as a turn would wait for it. The Google
    // Cloud CLI is asked for a token and never to sign in, and a CLI that hangs is said not to have
    // answered.
    let inputs = accounts::Inputs::read(
        BedrockCheck::Check {
            timeout: std::time::Duration::MAX,
        },
        GoogleCheck::Check {
            timeout: GOOGLE_STATUS_WAIT,
        },
    );
    let lines: Vec<Line> = match accounts::list(inputs, which) {
        Ok(rows) => rows.into_iter().map(worded).collect(),
        Err(refused) => {
            let (ending, refusal) = refusal(refused);
            return fail(ending, refusal);
        }
    };
    for (name, standing) in &lines {
        println!("{name}: {}", standing.said());
    }
    match verdict(&lines, named) {
        Ending::Done => ExitCode::SUCCESS,
        ending => fail(
            ending,
            if named {
                t!(auth_status_not_all_usable)
            } else {
                t!(auth_status_none_usable)
            },
        ),
    }
}

/// How the run ends: done where the sign-ins asked about are usable, else the ending CLI-6 gives
/// the failure. A configuration that could not be read is that ending, and anything else is a
/// plain failure.
fn verdict(lines: &[Line], named: bool) -> Ending {
    let usable = if named {
        lines.iter().all(|(_, standing)| standing.usable())
    } else {
        lines.iter().any(|(_, standing)| standing.usable())
    };
    if usable {
        Ending::Done
    } else if lines
        .iter()
        .any(|(_, standing)| matches!(standing, Standing::Misconfigured(_)))
    {
        Ending::Configuration
    } else {
        Ending::Failed
    }
}

/// The xAI sign-in as the list and `status` say it, read from the file a turn would read.
fn xai() -> Standing {
    worded(accounts::account(
        accounts::Way::Xai,
        accounts::xai_loaded(),
    ))
    .1
}

/// A row in the words `status` prints it in, under the name it is reported under.
///
/// Every text in it is a count, a fixed sentence or an id: nothing here is built from a credential,
/// and the AWS CLI's own text is not copied, since it names accounts and roles.
fn worded(row: accounts::Row) -> Line {
    use accounts::{Held, Way as Of, Why};
    let name = match &row.way {
        Of::Brave => "brave".to_string(),
        Of::Bedrock { profile: None } => "bedrock".to_string(),
        Of::Bedrock {
            profile: Some(profile),
        } => format!("bedrock {}", printable(profile)),
        Of::Gateway { id } => format!("gateway {}", printable(id)),
        Of::Gateways => "gateway".to_string(),
        Of::ChatGpt => "chatgpt".to_string(),
        Of::Xai => "xai".to_string(),
        Of::Google | Of::GoogleCloud => "google".to_string(),
    };
    let id = match &row.way {
        Of::Gateway { id } => printable(id),
        _ => String::new(),
    };
    let held = |held: Held| -> String {
        match (held, &row.way) {
            (Held::KeyStored, Of::Brave) => t!(auth_status_brave_held).into(),
            (Held::KeyStored, _) => t!(doctor_gateway_token_stored).into(),
            (Held::KeyFromEnvironment, _) => t!(doctor_gateway_token).into(),
            (Held::KeyFromFile, _) => t!(doctor_gateway_token_key_file).into(),
            (Held::KeyNotNeeded, _) => t!(doctor_gateway_token_not_needed).into(),
            (Held::Account { expires }, Of::Xai) => t!(auth_status_xai_expires, expires = expires),
            (Held::Account { expires }, Of::Google) => {
                t!(auth_status_google_account_expires, expires = expires)
            }
            (Held::Account { expires }, _) => t!(auth_status_chatgpt_expires, expires = expires),
            (Held::AwsSession, _) => t!(auth_status_bedrock_good).into(),
            (Held::GoogleCloudToken, _) => t!(auth_status_google_good).into(),
        }
    };
    let why = |why: Why| -> String {
        match (why, &row.way) {
            (Why::Nowhere, Of::Brave) => t!(auth_status_brave_nowhere).into(),
            (Why::Nowhere, Of::Xai) => t!(auth_status_xai_nowhere).into(),
            (Why::Nowhere, Of::Google) => t!(auth_status_google_account_nowhere).into(),
            (Why::NothingStored, Of::Google) => t!(auth_status_google_account_none).into(),
            (Why::Google(failure), _) => said_of_google_account(&failure),
            (Why::Nowhere, _) => t!(auth_status_chatgpt_nowhere).into(),
            (Why::NothingStored, Of::Brave) => t!(auth_status_brave_none).into(),
            (Why::NothingStored, Of::ChatGpt) => t!(auth_status_chatgpt_none).into(),
            (Why::NothingStored, Of::Xai) => t!(auth_status_xai_none).into(),
            (Why::NothingStored, _) => t!(auth_status_gateway_none).into(),
            (Why::BraveUnreadable { path }, _) => {
                t!(brave_key_unreadable, path = shown(&path)).to_string()
            }
            (Why::ChatGpt(failure), _) => crate::chatgpt::said_of_account(&failure),
            (Why::Xai(failure), _) => crate::xai::said_of_account(&failure),
            (Why::BedrockLapsed, _) => t!(auth_status_bedrock_lapsed).into(),
            (Why::BedrockNoProfile, _) => t!(auth_status_bedrock_no_profile).into(),
            (Why::BedrockNoCli, _) => t!(auth_status_bedrock_no_cli).into(),
            // A skipped check is not reached: `status` always asks. Said as the nearest sentence this
            // catalog has.
            (Why::BedrockUndecodable | Why::BedrockTimedOut | Why::NotChecked, _) => {
                t!(auth_status_bedrock_undecodable).into()
            }
            (Why::NoAwsAccount, _) => no_aws_account(),
            (Why::GatewayNoneConfigured, _) => {
                t!(auth_gateway_none_configured, path = managed_path())
            }
            (Why::GatewayNoneStored, _) => t!(auth_status_gateway_none_stored, id = id),
            (Why::GatewayUnrecorded, _) => t!(auth_status_gateway_unrecorded, id = id),
            (Why::GatewayAbsent, _) => t!(doctor_gateway_token_absent, id = id),
            (Why::GatewayKeyFileUnusable(fault), _) => t!(
                auth_status_gateway_key_file_unusable,
                reason = bravebot_agent::backend::key_file_fault_said(fault),
                id = id
            ),
            (Why::KeysUnreadable, _) => t!(auth_gateway_held_unreadable).into(),
            (Why::GoogleCloudNoProject, _) => t!(auth_status_google_no_project).into(),
            (Why::GoogleCloudLapsed, _) => t!(auth_status_google_lapsed).into(),
            (Why::GoogleCloudNoCli, _) => t!(auth_status_google_no_cli).into(),
            (Why::GoogleCloudTimedOut, _) => t!(auth_status_google_timed_out).into(),
        }
    };
    let standing = match row.standing {
        accounts::Standing::SignedIn(found) => Standing::SignedIn(held(found)),
        accounts::Standing::NotSignedIn(found) => Standing::NotSignedIn(why(found)),
        accounts::Standing::Unusable(found) => Standing::Unusable(why(found)),
        accounts::Standing::Misconfigured(problem) => {
            Standing::Misconfigured(printable(&problem.to_string()))
        }
    };
    (name, standing)
}

/// The refusal of a gateway named to `status`, as `auth login gateway` refuses it.
fn refusal(refused: ListError) -> (Ending, String) {
    match refused {
        ListError::NoneConfigured => (
            Ending::Configuration,
            t!(auth_gateway_none_configured, path = managed_path()),
        ),
        // Not repeated back, as in `auth login gateway`: the word may be a key.
        ListError::NotOffered { offered, managed } => (
            Ending::Argument,
            not_offered(offered.iter().map(String::as_str), managed),
        ),
    }
}

/// Each AWS account the configuration names, asked whether its session gives credentials.
#[cfg(test)]
fn bedrock_standings(
    config: Result<Config, ConfigError>,
    inherited: Option<&str>,
    session: impl Fn(Option<&str>) -> Result<(), CredentialError>,
) -> Vec<Line> {
    accounts::bedrock(config, inherited, |profile| {
        accounts::Asked::Answered(session(profile))
    })
    .into_iter()
    .map(worded)
    .collect()
}

/// Each gateway a provider block names, or the one `named`, with whether a turn would find a key
/// for it, and where; a refusal where the id is one `auth login gateway` does not offer.
#[cfg(test)]
fn gateway_standings(
    config: Result<Config, ConfigError>,
    managed: &Managed,
    stored: &Result<Keys, keys::Unreadable>,
    named: Option<&str>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Vec<Line>, (Ending, String)> {
    accounts::gateways(config, managed, stored, named, lookup)
        .map(|rows| rows.into_iter().map(worded).collect())
        .map_err(refusal)
}

/// Several names on one line, in the order given.
fn listed<'n>(names: impl Iterator<Item = &'n str>) -> String {
    names.map(printable).collect::<Vec<_>>().join(", ")
}

/// What `auth` says where no AWS account is configured: no valid region, and no tier naming a
/// model, so the region is among the settings to make.
///
/// One place for it, since `auth login bedrock` and `auth status` each say it and would otherwise
/// build the arguments twice.
fn no_aws_account() -> String {
    t!(
        auth_no_aws_account,
        region = env_var::AWS_REGION,
        tiers = listed(Tier::ALL.into_iter().map(Tier::env_var))
    )
    .to_string()
}

/// What is said where the Bedrock switch is on, the region is valid and no tier names a model.
///
/// Only the model is missing, so the region is not among the settings it asks for. One place for
/// it, since a one-shot run, a session start, an import and `doctor` each say it
/// ([BACKEND-39](../../../docs/specs/backends.md#BACKEND-39)).
pub(crate) fn no_bedrock_model() -> String {
    t!(
        bedrock_no_tier_model,
        tiers = listed(Tier::ALL.into_iter().map(Tier::env_var))
    )
    .to_string()
}

/// `bravebot auth logout <way>`. The Brave key, a gateway, ChatGPT and xAI keep a credential of their
/// own, so they are the ways signed out of here; Google takes out the block its sign-in recorded and
/// leaves the Google Cloud CLI's own credentials; the other two say where what they left is kept.
fn logout(args: &[String]) -> ExitCode {
    let Some((word, rest)) = args.split_first() else {
        return refused_with_the_forms(t!(auth_logout_needs_a_way));
    };
    let Some(way) = Way::named(word) else {
        return refused_with_the_forms(t!(auth_unknown_way, way = printable(word)));
    };
    let extra = match (way, rest) {
        (_, [flag, ..]) if flag.starts_with('-') => {
            return fail(
                Ending::Argument,
                t!(cli_unknown_option, flag = printable(option_name(flag))),
            );
        }
        (Way::Gateway, [_, _, ..]) => return unexpected_gateway_word("logout"),
        (Way::Gateway, _) => None,
        (_, extra) => extra.first(),
    };
    if let Some(extra) = extra {
        return fail(
            Ending::Argument,
            t!(
                auth_unexpected_argument,
                command = format!("bravebot auth logout {}", way.name()),
                argument = printable(extra)
            ),
        );
    }
    match way {
        Way::Brave => crate::brave::logout(),
        Way::Bedrock => fail(Ending::Argument, t!(auth_logout_bedrock)),
        Way::Import => fail(Ending::Argument, t!(auth_logout_import)),
        Way::Gateway => forget_gateway(rest.first().map(String::as_str)),
        Way::ChatGpt => crate::chatgpt::logout(),
        Way::Xai => crate::xai::logout(),
        Way::Google => google_logout(),
    }
}

/// `bravebot auth logout google`: take out the block `auth login google` recorded, then offer to end
/// the Google Cloud CLI's own sign-in.
///
/// Allowed in an incognito session, as the other logouts are: it removes what an earlier sign-in
/// recorded and adds nothing. The CLI's credentials are ended only on a yes typed at a terminal.
fn google_logout() -> ExitCode {
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    // The sign-in of bravebot's own: the copy kept here, which ends nothing at Google.
    match accounts::forget(&accounts::Way::Google, None) {
        Ok(forgot) if forgot.was_there => tell(&mut out, t!(google_account_forgotten)),
        Ok(_) => {}
        Err(accounts::ForgetError::Account(refused)) => {
            return fail(Ending::Failed, said_of_google_account(&refused));
        }
        Err(other) => unreachable!("the Google account is only ever not removed: {other:?}"),
    }
    let ending = forget_google(home::directory().as_deref(), &mut out, &mut err);
    if ending != Ending::Done {
        return ending.code();
    }
    // Both ends, as the sign-in asks for them: with no terminal nobody is there to say yes.
    let askable = at_a_terminal();
    revoke_google(
        askable && gcloud::is_installed(),
        || Prompting::new(std::io::stdin().lock(), std::io::stderr()),
        gcloud::revoke,
        &mut out,
        &mut err,
    )
    .code()
}

/// The question that ends the Google Cloud CLI's sign-in, over the places it reads and writes so a
/// test runs the whole of it.
///
/// Nothing is asked where `askable` is false, and `revoke` runs only on a yes: the credentials are
/// shared with every program on the machine that reads them, and the end of the input, an empty
/// answer and any other word leave them in place. What the CLI writes while it revokes is not
/// shown, and a failure says it in fixed words.
fn revoke_google<R: BufRead, W: Write>(
    askable: bool,
    open_questions: impl FnOnce() -> Prompting<R, W>,
    revoke: impl FnOnce() -> Result<(), GcloudError>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Ending {
    if !askable {
        return Ending::Done;
    }
    let decision = open_questions().ask(&[], t!(auth_logout_google_revoke_question));
    if decision != Decision::Approve {
        tell(out, t!(auth_logout_google_revoke_declined));
        return Ending::Done;
    }
    match revoke() {
        Ok(()) => {
            tell(out, t!(auth_logout_google_revoked));
            Ending::Done
        }
        Err(_) => refused(err, Ending::Failed, t!(auth_logout_google_revoke_failed)),
    }
}

/// What `logout google` does in `directory`, over the streams it writes to, so a test runs the whole
/// of it.
///
/// The block is taken out only where it is still as sign-in writes it and no key is stored for the
/// id, since a key stored for it is sent to that block. Nothing the Google Cloud CLI keeps is touched:
/// the sentence says so and names how to end it, which [`revoke_google`] offers.
fn forget_google(directory: Option<&Path>, out: &mut impl Write, err: &mut impl Write) -> Ending {
    use key_entry::GoogleBlock;
    let Some(directory) = directory else {
        tell(out, t!(auth_logout_google_nothing));
        return Ending::Done;
    };
    let settings = bravebot_config::user_settings_file(directory);
    let key_stored = match Keys::read(directory) {
        Ok(stored) => stored.get(GOOGLE_VERTEX_ID).is_some(),
        Err(keys::Unreadable) => {
            return refused(
                err,
                Ending::Failed,
                t!(
                    auth_gateway_keys_unreadable,
                    path = shown(&keys::file(directory))
                ),
            );
        }
    };
    match key_entry::forget_google_block(&settings, key_stored) {
        Ok(GoogleBlock::Removed) => {
            tell(out, t!(auth_logout_google_removed, file = shown(&settings)))
        }
        Ok(GoogleBlock::NotThere) => tell(out, t!(auth_logout_google_nothing)),
        Ok(GoogleBlock::Left) => tell(
            out,
            t!(auth_logout_google_not_ours, file = shown(&settings)),
        ),
        Ok(GoogleBlock::LeftForTheKey) => tell(out, t!(auth_logout_google_key_stored)),
        Err(accounts::SettingsNotWritten::Unwritable(why)) => {
            return refused(err, Ending::Failed, unrecordable(why, &settings));
        }
        Err(accounts::SettingsNotWritten::Refused(problem)) => {
            return refused(
                err,
                Ending::Failed,
                t!(
                    import_not_written,
                    file = shown(&settings),
                    problem = printable(&problem)
                ),
            );
        }
    }
    Ending::Done
}

/// Forget the key stored for a gateway, which ends nothing at the service that issued it.
fn forget_gateway(named: Option<&str>) -> ExitCode {
    let Some(directory) = home::directory() else {
        return fail(Ending::Failed, t!(auth_logout_gateway_none));
    };
    let path = keys::file(&directory);
    let unreadable = || {
        fail(
            Ending::Failed,
            t!(auth_gateway_keys_unreadable, path = shown(&path)),
        )
    };
    let Ok(stored) = Keys::read(&directory) else {
        return unreadable();
    };
    let id = match forgotten(&stored, named) {
        Ok(id) => id,
        Err(refused) => return fail(Ending::Argument, refused),
    };
    let way = accounts::Way::Gateway { id: id.clone() };
    let host = match accounts::forget(&way, Some(&directory)) {
        Ok(forgot) => forgot.host,
        Err(accounts::ForgetError::NotRemoved { error, .. }) => {
            return fail(
                Ending::Failed,
                t!(
                    auth_logout_gateway_not_written,
                    path = shown(&path),
                    error = printable(&error.to_string())
                ),
            );
        }
        Err(_) => return unreadable(),
    };
    let id = printable(&id);
    match host {
        Some(host) => println!(
            "{}",
            t!(
                auth_logout_gateway_forgotten,
                id = id,
                host = printable(&host)
            )
        ),
        None => println!("{}", t!(auth_logout_gateway_forgotten_elsewhere, id = id)),
    }
    ExitCode::SUCCESS
}

/// The id whose key is forgotten: the one named, or the only one stored where none is.
///
/// Never a guess among several, because the one forgotten cannot be had back without going to the
/// service for a new key.
fn forgotten(stored: &Keys, named: Option<&str>) -> Result<String, String> {
    if stored.is_empty() {
        return Err(t!(auth_logout_gateway_none).to_string());
    }
    let mut ids = stored.ids();
    match (named, ids.next(), ids.next()) {
        (Some(id), _, _) if stored.get(id).is_some() => Ok(id.to_string()),
        (Some(id), _, _) => Err(t!(
            auth_logout_gateway_not_stored,
            id = printable(id),
            ids = listed(stored.ids())
        )),
        (None, Some(only), None) => Ok(only.to_string()),
        (None, _, _) => Err(t!(auth_logout_gateway_which, ids = listed(stored.ids()))),
    }
}

/// Golden lines of `auth status` and of the `auth login` list for the Brave key, Bedrock and the
/// gateways, so moving how they are found cannot change what a person reads.
#[cfg(test)]
mod golden {
    use super::*;
    use bravebot_config::brave_key;

    fn said(lines: Vec<Line>) -> Vec<String> {
        lines
            .into_iter()
            .map(|(name, standing)| format!("{name}: {}", standing.said()))
            .collect()
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        path
    }

    pub(super) fn brave_lines(directory: Option<&Path>) -> Vec<String> {
        said(vec![worded(accounts::brave(directory))])
    }

    pub(super) fn bedrock_lines(
        config: Result<Config, ConfigError>,
        inherited: Option<&str>,
        session: impl Fn(Option<&str>) -> Result<(), CredentialError>,
    ) -> Vec<String> {
        said(bedrock_standings(config, inherited, session))
    }

    pub(super) fn gateway_lines(
        config: Result<Config, ConfigError>,
        managed: &Managed,
        stored: &Result<Keys, keys::Unreadable>,
        named: Option<&str>,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Vec<String>, (Ending, String)> {
        gateway_standings(config, managed, stored, named, lookup).map(said)
    }

    pub(super) fn gateway_held_in(directory: Option<&Path>) -> Option<String> {
        held(Way::Gateway, directory)
    }

    fn keys_for(ids: &[&str]) -> Keys {
        let mut stored = Keys::default();
        for id in ids {
            stored.insert(id, Secret::new("placeholder-gateway-key".to_string()));
        }
        stored
    }

    fn gateways(settings: &str, stored: &Result<Keys, keys::Unreadable>) -> Config {
        let mut config = Config::from_lookup(|name| match name {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-east-1".into()),
            _ => None,
        })
        .expect("a configuration");
        config.providers = Settings::parse(settings).providers().to_vec();
        for provider in &mut config.providers {
            provider.stored_key = stored
                .as_ref()
                .ok()
                .and_then(|stored| stored.get(&provider.id).cloned());
        }
        config
    }

    fn bedrock_accounts() -> Config {
        let mut config = Config::from_lookup(|name| match name {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-east-1".into()),
            env_var::AWS_PROFILE => Some("work".into()),
            _ => None,
        })
        .expect("an AWS account");
        config.providers = Settings::parse(
            r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-west-2", "profile": "other"}}}}"#,
        )
        .providers()
        .to_vec();
        config
    }

    const SETTINGS: &str = r#"{"provider": {
        "openrouter": {"env": ["OPENROUTER_API_KEY"],
            "options": {"baseURL": "https://openrouter.example/api/v1"}},
        "work": {"env": ["WORK_KEY"], "options": {"baseURL": "https://gateway.work.example/v1"}},
        "local": {"options": {"baseURL": "http://127.0.0.1:8080/v1"}}
    }}"#;

    pub(super) fn all_lines() -> Vec<String> {
        let mut out = Vec::new();
        let state = scratch("cli-auth-golden-brave");
        out.extend(brave_lines(Some(&state)));
        std::fs::write(brave_key::file(&state), "not a key file").expect("spoil");
        let place = state.display().to_string();
        out.extend(
            brave_lines(Some(&state))
                .into_iter()
                .map(|line| line.replace(&place, "<state>")),
        );
        std::fs::write(
            brave_key::file(&state),
            brave_key::to_text(&Secret::new("placeholder-brave".to_string())).expose(),
        )
        .expect("store");
        out.extend(brave_lines(Some(&state)));
        out.extend(brave_lines(None));

        out.extend(bedrock_lines(
            Err(ConfigError::Empty("BRAVEBOT_EXAMPLE")),
            None,
            |_| Ok(()),
        ));
        let mut none = bedrock_accounts();
        none.bedrock = None;
        none.providers.clear();
        out.extend(bedrock_lines(Ok(none), None, |_| Ok(())));
        for failure in [
            || Ok(()),
            || Err(CredentialError::Refused { detail: "x".into() }),
            || Err(CredentialError::NotInstalled),
            || {
                Err(CredentialError::NoSuchProfile {
                    profile: "other".into(),
                    available: Vec::new(),
                })
            },
            || Err(CredentialError::Undecodable { detail: "x".into() }),
        ] {
            out.extend(bedrock_lines(
                Ok(bedrock_accounts()),
                None,
                |profile| match profile {
                    Some("other") => failure(),
                    _ => Ok(()),
                },
            ));
        }

        let none = Managed::default();
        let nothing = Ok(Keys::default());
        let lookup = |name: &str| (name == "OPENROUTER_API_KEY").then(|| "sk-from-env".to_string());
        let case = |out: &mut Vec<String>,
                    settings: &str,
                    stored: Result<Keys, keys::Unreadable>,
                    named: Option<&str>| {
            match gateway_lines(
                Ok(gateways(settings, &stored)),
                &none,
                &stored,
                named,
                lookup,
            ) {
                Ok(lines) => out.extend(lines),
                Err((ending, refusal)) => out.push(format!("refused {ending:?}: {refusal}")),
            }
        };
        out.extend(
            gateway_lines(
                Err(ConfigError::Empty("BRAVEBOT_EXAMPLE")),
                &none,
                &nothing,
                None,
                lookup,
            )
            .expect("lines"),
        );
        case(&mut out, "", Ok(Keys::default()), None);
        case(&mut out, "", Err(keys::Unreadable), None);
        case(&mut out, "", Ok(Keys::default()), Some("openai"));
        case(&mut out, "", Ok(keys_for(&["openai"])), Some("openai"));
        case(&mut out, SETTINGS, Ok(Keys::default()), None);
        case(
            &mut out,
            SETTINGS,
            Ok(keys_for(&["work", "anthropic"])),
            None,
        );
        case(&mut out, SETTINGS, Err(keys::Unreadable), None);
        case(&mut out, SETTINGS, Ok(Keys::default()), Some("nosuch"));
        case(&mut out, SETTINGS, Ok(Keys::default()), Some("work"));

        let pinned = scratch("cli-auth-golden-managed");
        for (name, text) in [
            (
                "corp",
                r#"{"provider": {"corp": {"options": {"baseURL": "https://corp.example/v1"}}}}"#,
            ),
            ("empty", r#"{"provider": {}}"#),
        ] {
            let file = pinned.join(format!("{name}.json"));
            std::fs::write(&file, text).expect("a machine-level file");
            let managed = Managed::at(&file);
            let mut config = gateways("", &nothing);
            config.providers = managed.gateways().unwrap_or_default().to_vec();
            for named in [None, Some("corp"), Some("openai")] {
                match gateway_lines(Ok(config.clone()), &managed, &nothing, named, lookup) {
                    Ok(lines) => out.extend(lines),
                    Err((ending, refusal)) => out.push(format!("refused {ending:?}: {refusal}")),
                }
            }
        }

        let state = scratch("cli-auth-golden-held");
        out.push(format!("held none: {:?}", gateway_held_in(None)));
        out.push(format!("held empty: {:?}", gateway_held_in(Some(&state))));
        write_keys(&state, &keys_for(&["openai", "work"])).expect("stored");
        out.push(format!("held two: {:?}", gateway_held_in(Some(&state))));
        std::fs::write(keys::file(&state), "not keys").expect("spoil");
        out.push(format!("held spoilt: {:?}", gateway_held_in(Some(&state))));
        out
    }

    const EXPECTED: &[&str] = &[
        "brave: not signed in: no premium key is stored; run bravebot auth login brave",
        "brave: unusable: the premium key file <state>/brave-key.json cannot be read, so it is left as it is; delete it to store a key again",
        "brave: signed in: a premium key is stored and is sent to Brave's premium service alone",
        "brave: not signed in: this machine has nowhere to keep a key, so none is stored",
        "bedrock: unusable: BRAVEBOT_EXAMPLE is set but empty",
        "bedrock: not signed in: no AWS account is configured for Bedrock: set AWS_REGION and a model in one of ANTHROPIC_DEFAULT_OPUS_MODEL, ANTHROPIC_DEFAULT_SONNET_MODEL, ANTHROPIC_DEFAULT_HAIKU_MODEL, or run bravebot auth login import where Claude Code or opencode uses one",
        "bedrock work: signed in: the AWS session gives credentials to sign a request with",
        "bedrock other: signed in: the AWS session gives credentials to sign a request with",
        "bedrock work: signed in: the AWS session gives credentials to sign a request with",
        "bedrock other: not signed in: the AWS session has lapsed: run `bravebot auth login bedrock`",
        "bedrock work: signed in: the AWS session gives credentials to sign a request with",
        "bedrock other: unusable: the AWS CLI is not installed, and Bedrock credentials come from it",
        "bedrock work: signed in: the AWS session gives credentials to sign a request with",
        "bedrock other: unusable: the AWS CLI has no profile by this name: name one it has in settings",
        "bedrock work: signed in: the AWS session gives credentials to sign a request with",
        "bedrock other: unusable: the AWS CLI answered with something that is not a credential",
        "gateway: unusable: BRAVEBOT_EXAMPLE is set but empty",
        "gateway: not signed in: no gateway key is stored; run bravebot auth login gateway",
        "gateway: unusable: the file of gateway keys cannot be read",
        "gateway openai: not signed in: no key is stored for openai; run bravebot auth login gateway openai",
        "gateway openai: not signed in: a key is stored for openai and no provider block names it, so no session sends it; run bravebot auth login gateway openai to record the block",
        "gateway local: signed in: none needed (the block names none)",
        "gateway openrouter: signed in: found (never printed)",
        "gateway work: not signed in: none found (set a variable its `env` names, or run bravebot auth login gateway work)",
        "gateway local: signed in: none needed (the block names none)",
        "gateway openrouter: signed in: found (never printed)",
        "gateway work: signed in: stored by bravebot auth login gateway (never printed)",
        "gateway anthropic: not signed in: a key is stored for anthropic and no provider block names it, so no session sends it; run bravebot auth login gateway anthropic to record the block",
        "gateway local: signed in: none needed (the block names none)",
        "gateway openrouter: signed in: found (never printed)",
        "gateway work: unusable: the file of gateway keys cannot be read",
        "refused Argument: that is not the id of a gateway a key can be stored for; they are local, openrouter, work, openai, anthropic, deepseek, fireworks-ai, moonshotai, huggingface, zai, nebius, baseten, google-vertex",
        "gateway work: not signed in: none found (set a variable its `env` names, or run bravebot auth login gateway work)",
        "gateway corp: signed in: none needed (the block names none)",
        "gateway corp: signed in: none needed (the block names none)",
        "refused Argument: that is not the id of one of the gateways <managed> names for every user of this machine, which are the only ones a key can be stored for; they are corp",
        "gateway: not signed in: <managed> names the gateways for every user of this machine and names none, so there is no gateway to store a key for",
        "refused Configuration: <managed> names the gateways for every user of this machine and names none, so there is no gateway to store a key for",
        "refused Configuration: <managed> names the gateways for every user of this machine and names none, so there is no gateway to store a key for",
        "held none: None",
        "held empty: None",
        r#"held two: Some("a key stored for openai, work")"#,
        r#"held spoilt: Some("the file of gateway keys cannot be read")"#,
    ];

    /// CLI-23: what `auth status` prints for the Brave key, each AWS account and each gateway, and
    /// what the list says a gateway holds, line for line.
    #[test]
    fn the_status_lines_for_brave_bedrock_and_the_gateways_are_unchanged() {
        let managed = managed_path().to_string();
        let lines: Vec<String> = all_lines()
            .into_iter()
            .map(|line| line.replace(&managed, "<managed>"))
            .collect();
        assert_eq!(lines, EXPECTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_agent::accounts::bedrock_switch as switch;
    use bravebot_agent::accounts::offered;
    use bravebot_config::provider::{Credential, Source};
    use std::borrow::Cow;
    use std::path::PathBuf;

    /// What the list said and what was picked, for `answers` typed in turn.
    fn asked(answers: &str, held: &dyn Fn(Way) -> Option<String>) -> (String, Picked) {
        let mut said = Vec::new();
        let picked = {
            let mut asking = Prompting::new(answers.as_bytes(), &mut said);
            picked(&mut asking, held)
        };
        (String::from_utf8(said).expect("utf-8"), picked)
    }

    fn nothing_held(_: Way) -> Option<String> {
        None
    }

    fn gateway_held(way: Way) -> Option<String> {
        (way == Way::Gateway).then(|| "a key held for openai".to_string())
    }

    /// CLI-18: every way is on the list by the word that names it, and only one that holds
    /// something says what it holds.
    #[test]
    fn every_way_is_listed_and_only_a_held_one_says_what_it_holds() {
        let (said, _) = asked("\n", &gateway_held);

        let lines: Vec<&str> = said.lines().collect();
        for (number, way) in (1..).zip(Way::ALL) {
            let line = lines
                .iter()
                .find(|line| line.starts_with(&format!("  {number}. {}", way.name())))
                .unwrap_or_else(|| panic!("{} is not listed: {said}", way.name()));
            assert_eq!(
                line.contains("a key held for openai"),
                way == Way::Gateway,
                "{} says the wrong thing about what it holds: {line}",
                way.name()
            );
        }
    }

    /// CLI-18: the gateway line says a key is a way to sign in to the services bravebot knows, and
    /// names each from the table a session reaches them by, so a service added there is on the line.
    #[test]
    fn the_gateway_line_names_every_service_bravebot_knows() {
        let (said, _) = asked("\n", &nothing_held);
        let line = said
            .lines()
            .find(|line| line.starts_with("  4. gateway"))
            .unwrap_or_else(|| panic!("gateway is not listed: {said}"));
        assert!(known_ids().count() > 0);
        for id in known_ids() {
            assert!(line.contains(id), "{id} is not on the gateway line: {line}");
        }
        assert!(line.contains("provider block"), "{line}");
    }

    /// CLI-18: what the gateway line says is held is every id a key is stored for in the state
    /// directory, read from the file as the list reads it with no configuration consulted, so a key
    /// stored for a known service that no block names is shown, and nothing stored shows nothing.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_gateway_line_shows_a_key_stored_for_a_service_no_block_names() {
        let scratch = Scratch::new("cli-auth-held-line");
        let directory = scratch.0.join("state");
        let held_in = |directory: &Path| held(Way::Gateway, Some(directory));

        std::fs::create_dir_all(&directory).expect("a state directory");
        assert_eq!(held_in(&directory), None, "nothing is stored");
        assert_eq!(
            held(Way::Gateway, None),
            None,
            "there is no state directory"
        );

        write_keys(&directory, &placeholder_keys(&["openai", "anthropic"])).expect("stored");
        let line = held_in(&directory).expect("keys are held");
        assert!(
            line.contains("openai") && line.contains("anthropic"),
            "{line}"
        );
        assert!(!line.contains("placeholder-gateway-key"), "{line}");
        write_keys(&directory, &placeholder_keys(&[GOOGLE_VERTEX_ID])).expect("stored");
        let line = held_in(&directory).expect("a key is held for Vertex AI");
        assert!(line.contains(GOOGLE_VERTEX_ID), "{line}");
        write_keys(&directory, &placeholder_keys(&["openai", "anthropic"])).expect("stored");
        assert!(
            !directory.join("settings.json").exists(),
            "the line was read with a block written"
        );

        std::fs::write(keys::file(&directory), "not a file of keys").expect("spoil the keys");
        assert!(
            held_in(&directory)
                .expect("said")
                .contains("cannot be read")
        );
    }

    /// CLI-18: a way is picked by its number or by its name, nothing typed picks nothing, and an
    /// answer naming no way listed is refused rather than guessed at.
    #[test]
    fn a_way_is_picked_by_its_number_or_its_name() {
        for (answers, expected) in [
            ("1\n", Some(Way::Brave)),
            ("2\n", Some(Way::Bedrock)),
            ("3\n", Some(Way::Import)),
            ("4\n", Some(Way::Gateway)),
            ("5\n", Some(Way::ChatGpt)),
            ("6\n", Some(Way::Xai)),
            ("7\n", Some(Way::Google)),
            ("brave\n", Some(Way::Brave)),
            ("bedrock\n", Some(Way::Bedrock)),
            ("gateway\n", Some(Way::Gateway)),
            ("ChatGPT\n", Some(Way::ChatGpt)),
            ("XAI\n", Some(Way::Xai)),
            ("Google\n", Some(Way::Google)),
            ("  import  \n", Some(Way::Import)),
            ("Bedrock\n", Some(Way::Bedrock)),
            ("\n", None),
            ("", None),
        ] {
            let (said, picked) = asked(answers, &nothing_held);
            assert_eq!(
                picked.map(|picked| picked.map(|(way, _)| way)),
                Ok(expected),
                "{answers:?}: {said}"
            );
        }
        for refused in ["0\n", "8\n", "aws\n", "leo\n", "gemini\n"] {
            let (said, picked) = asked(refused, &nothing_held);
            let complaint = picked.expect_err(refused);
            assert!(
                complaint.contains(refused.trim()),
                "{refused:?} was refused without being named: {complaint} {said}"
            );
        }
    }

    /// CLI-18: what a way holds is asked once, so the list shows the state of the sign-in it names
    /// and a line that looked twice could disagree with itself.
    #[test]
    fn what_each_way_holds_is_asked_once() {
        let looked = std::cell::Cell::new(0);
        let counted = |way| {
            looked.set(looked.get() + 1);
            gateway_held(way)
        };
        let (said, picked) = asked("\n", &counted);
        assert_eq!(picked, Ok(None), "{said}");
        assert_eq!(looked.get(), Way::ALL.len(), "a way was looked at twice");
    }

    /// The tier variables' account on `profile`, beside an `amazon-bedrock` block on
    /// `block_profile`, or on none.
    fn two_accounts(profile: &str, block_profile: Option<&str>) -> Config {
        let mut config = Config::from_lookup(|name| match name {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-east-1".into()),
            env_var::AWS_PROFILE => Some(profile.into()),
            _ => None,
        })
        .expect("an AWS account");
        let profile =
            block_profile.map_or(String::new(), |named| format!(r#", "profile": "{named}""#));
        config.providers = bravebot_config::Settings::parse(&format!(
            r#"{{"provider": {{"amazon-bedrock": {{
                "options": {{"region": "us-west-2"{profile}}}}}}}}}"#
        ))
        .providers()
        .to_vec();
        config
    }

    /// CLI-18: the session is the profile's, so a block on the profile the tier variables named is
    /// signed in to once, and so is a block naming none where `AWS_PROFILE` names that one, since
    /// the `aws` it starts inherits it. A block on another profile is signed in to as well.
    #[test]
    fn each_aws_profile_is_signed_in_to_once() {
        let signed_in = |config: &Config, inherited| -> Vec<(Option<String>, String)> {
            aws_accounts(config, inherited)
                .into_iter()
                .map(|(profile, account)| (profile, account.region.clone()))
                .collect()
        };
        let work = || Some("work".to_string());
        assert_eq!(
            signed_in(&two_accounts("work", Some("work")), None),
            [(work(), "us-east-1".to_string())]
        );
        assert_eq!(
            signed_in(&two_accounts("work", None), Some("work")),
            [(work(), "us-east-1".to_string())]
        );
        assert_eq!(
            signed_in(&two_accounts("work", Some("home")), None),
            [
                (work(), "us-east-1".to_string()),
                (Some("home".to_string()), "us-west-2".to_string())
            ]
        );
        assert_eq!(
            signed_in(&two_accounts("work", None), None),
            [
                (work(), "us-east-1".to_string()),
                (None, "us-west-2".to_string())
            ]
        );
    }

    /// CLI-18: the switch is recordable where nothing ranked above the person's own file turns it
    /// off, and the place that answers is the one `Config` ranks first: a machine-level pin over an
    /// export, and an export over a settings file, a blank one included.
    #[test]
    fn the_switch_is_recordable_where_nothing_ranked_above_the_persons_file_turns_it_off() {
        for (pinned, exported, recorded, expected) in [
            (None, None, None, Switch::Recordable),
            (None, Some("1"), None, Switch::Recordable),
            (None, Some(" 1 "), None, Switch::Recordable),
            (None, None, Some("1"), Switch::Recordable),
            (None, Some("1"), Some("1"), Switch::Recordable),
            (Some("1"), None, None, Switch::Pinned),
            (Some("1"), Some("0"), Some("0"), Switch::Pinned),
            (None, Some("1"), Some("0"), Switch::Overruled),
            (None, None, Some("0"), Switch::Off),
            (None, Some("0"), None, Switch::Off),
            (None, Some(""), Some("1"), Switch::Off),
            (None, Some("0"), Some("1"), Switch::Off),
            (Some("0"), Some("1"), Some("1"), Switch::PinnedOff),
            (Some("0"), None, None, Switch::PinnedOff),
        ] {
            assert_eq!(
                switch(pinned, exported, recorded),
                expected,
                "pinned {pinned:?}, exported {exported:?}, recorded {recorded:?}"
            );
        }
    }

    /// The gateways two provider blocks configure, and a Bedrock block, which is not one.
    fn two_gateways() -> Vec<Provider> {
        bravebot_config::Settings::parse(
            r#"{"provider": {
                "openrouter": {"env": ["OPENROUTER_API_KEY"],
                    "options": {"baseURL": "https://openrouter.example/api/v1"}},
                "work": {"options": {"baseURL": "https://gateway.work.example/v1"}}
            }}"#,
        )
        .providers()
        .to_vec()
    }

    /// The gateways `providers` configure, as the sign-in offers them.
    fn blocks(providers: &[Provider]) -> Vec<Offer<'_>> {
        providers
            .iter()
            .map(|provider| Offer {
                provider: Cow::Borrowed(provider),
                unconfigured: false,
                entry: serde_json::Map::new(),
            })
            .collect()
    }

    /// What the gateway question said and which id a key is to be typed for, for `answers` typed in
    /// turn: `None` where nothing was picked or a key held is kept.
    fn gateway_asked(
        answers: &str,
        gateways: &[Provider],
        named: Option<&str>,
        stored: &Keys,
    ) -> (String, Result<Option<String>, String>) {
        let offers = blocks(gateways);
        let named = named.and_then(|id| offers.iter().find(|offer| offer.id() == id));
        let mut said = Vec::new();
        let picked = {
            let mut asking = Prompting::new(answers.as_bytes(), &mut said);
            which_gateway(
                &mut asking,
                &offers,
                named,
                stored,
                t!(auth_gateways_heading),
            )
            .map(|picked| picked.filter(|offer| replaced(&mut asking, offer, stored)))
        };
        let picked = picked.map(|picked| picked.map(|offer| offer.id().to_string()));
        (String::from_utf8(said).expect("utf-8"), picked)
    }

    fn placeholder_keys(ids: &[&str]) -> Keys {
        let mut stored = Keys::default();
        for id in ids {
            stored.insert(id, bravebot_config::Secret::new("placeholder-gateway-key"));
        }
        stored
    }

    /// CLI-18: where several gateways are configured, each is listed by its id with the host its
    /// key goes to, and one is picked by its number or its id. An answer naming none is refused.
    #[test]
    fn a_gateway_is_picked_by_its_number_or_its_id() {
        let gateways = two_gateways();
        let nothing = Keys::default();
        for (answers, expected) in [
            ("1\n", Some("openrouter")),
            ("2\n", Some("work")),
            ("work\n", Some("work")),
            ("\n", None),
            ("", None),
        ] {
            let (said, picked) = gateway_asked(answers, &gateways, None, &nothing);
            assert_eq!(
                picked,
                Ok(expected.map(str::to_string)),
                "{answers:?}: {said}"
            );
            assert!(said.contains("openrouter.example"), "{said}");
            assert!(said.contains("gateway.work.example"), "{said}");
        }
        for refused in ["0\n", "3\n", "elsewhere\n"] {
            let (said, picked) = gateway_asked(refused, &gateways, None, &nothing);
            let complaint = picked.expect_err(refused);
            assert!(complaint.contains(refused.trim()), "{complaint} {said}");
        }
    }

    /// CLI-18: the hosts line up two spaces from the longest id whatever it is written in, since an
    /// id is free text in settings and a width counted in bytes pads past a character that takes
    /// more than one.
    #[test]
    fn the_padding_counts_an_id_in_characters() {
        let gateways = bravebot_config::Settings::parse(
            r#"{"provider": {
                "café": {"options": {"baseURL": "https://cafe.example/v1"}},
                "cafe": {"options": {"baseURL": "https://other.example/v1"}}
            }}"#,
        )
        .providers()
        .to_vec();
        let (said, _) = gateway_asked("", &gateways, None, &Keys::default());
        let column = |host: &str| {
            said.lines()
                .find_map(|line| line.find(host).map(|at| line[..at].chars().count()))
                .unwrap_or_else(|| panic!("{host} is not listed: {said}"))
        };
        assert_eq!(column("cafe.example"), column("other.example"), "{said}");
        assert!(
            said.lines()
                .any(|line| line.ends_with("café  cafe.example")),
            "{said}"
        );
    }

    /// CLI-18: one gateway configured, or one named on the command line, is not asked about.
    #[test]
    fn one_gateway_or_a_named_one_is_not_asked_about() {
        let gateways = two_gateways();
        let (said, picked) = gateway_asked("", &gateways[1..], None, &Keys::default());
        assert_eq!(picked, Ok(Some("work".to_string())));
        assert!(said.is_empty(), "one gateway was asked about: {said}");

        let (said, picked) = gateway_asked("", &gateways, Some("openrouter"), &Keys::default());
        assert_eq!(picked, Ok(Some("openrouter".to_string())));
        assert!(said.is_empty(), "a named gateway was asked about: {said}");
    }

    /// CLI-18: the key a gateway already holds is replaced only on a yes, since the file is
    /// rewritten and the one replaced is gone. The list says which hold one.
    #[test]
    fn a_stored_key_is_replaced_only_when_asked_to() {
        let gateways = two_gateways();
        let stored = placeholder_keys(&["work"]);

        let (said, picked) = gateway_asked("", &gateways, Some("work"), &stored);
        assert_eq!(picked, Ok(None), "{said}");
        let (said, picked) = gateway_asked("y\n", &gateways, Some("work"), &stored);
        assert_eq!(picked, Ok(Some("work".to_string())), "{said}");

        let (said, _) = gateway_asked("\n", &gateways, None, &stored);
        let listed = |id: &str| {
            said.lines()
                .find(|line| line.contains(id) && line.contains(". "))
                .unwrap_or_else(|| panic!("{id} is not listed: {said}"))
                .contains(t!(auth_gateway_key_stored))
        };
        assert!(listed("work"), "{said}");
        assert!(!listed("openrouter"), "{said}");
        assert!(!said.contains("placeholder-gateway-key"), "{said}");
    }

    /// CLI-18: logout forgets the key named, or the only one stored, and never guesses among
    /// several, since a key forgotten has to be issued again.
    #[test]
    fn the_key_forgotten_is_the_one_named_or_the_only_one() {
        let one = placeholder_keys(&["work"]);
        assert_eq!(forgotten(&one, None), Ok("work".to_string()));
        assert_eq!(forgotten(&one, Some("work")), Ok("work".to_string()));
        let refused = forgotten(&one, Some("openrouter")).expect_err("not stored");
        assert!(
            refused.contains("openrouter") && refused.contains("work"),
            "{refused}"
        );

        let two = placeholder_keys(&["openrouter", "work"]);
        assert_eq!(
            forgotten(&two, Some("openrouter")),
            Ok("openrouter".to_string())
        );
        let refused = forgotten(&two, None).expect_err("a guess among two");
        assert!(
            refused.contains("openrouter") && refused.contains("work"),
            "{refused}"
        );

        assert!(forgotten(&Keys::default(), None).is_err());
    }

    /// CLI-18: a configuration that lacks only the Brave credentials names no gateway, which is the
    /// state of a person who holds a key and nothing else, so the sign-in offers the known services
    /// to it. Any other fault in the configuration is still refused.
    #[test]
    fn a_configuration_lacking_only_credentials_names_no_gateway_and_another_fault_is_refused() {
        assert!(
            matches!(Config::from_lookup(|_| None), Err(ConfigError::Missing(_))),
            "a configuration with nothing in it is no longer one that lacks credentials"
        );
        for lacking in [
            ConfigError::Missing("SERVICES_KEY_AICHAT"),
            ConfigError::Empty("SERVICES_KEY_AICHAT"),
        ] {
            assert_eq!(
                key_entry::configured_gateways(&Err(lacking)).map(<[Provider]>::len),
                Ok(0)
            );
        }
        let invalid = || ConfigError::InvalidEndpoint {
            value: "ftp://elsewhere".to_string(),
        };
        assert_eq!(
            key_entry::configured_gateways(&Err(invalid())).map(<[Provider]>::len),
            Err(&invalid())
        );
        let config = configured(TWO_GATEWAYS_WITH_A_KNOWN_ID, &Managed::default());
        let config = Ok(config);
        let found = key_entry::configured_gateways(&config).expect("readable");
        let ids: Vec<&str> = found.iter().map(|provider| provider.id.as_str()).collect();
        assert_eq!(ids, ["openrouter", "work"]);
    }

    /// CLI-18: forgetting a key names the host it still works at: the one its block states, the one
    /// compiled in for a known service no block names, and none for an id that is neither.
    #[test]
    fn a_forgotten_key_names_the_host_it_still_works_at() {
        let configuration = Ok(configured(
            TWO_GATEWAYS_WITH_A_KNOWN_ID,
            &Managed::default(),
        ));
        let host = |id: &str| accounts::host_a_key_works_at(&configuration, id);
        assert_eq!(host("work").as_deref(), Some("gateway.work.example"));
        assert_eq!(host("openrouter").as_deref(), Some("openrouter.example"));
        assert_eq!(host("openai").as_deref(), Some("api.openai.com"));
        assert_eq!(host("anthropic").as_deref(), Some("api.anthropic.com"));
        assert_eq!(host("taken-out"), None);

        let unreadable = Err(ConfigError::Missing("SERVICES_KEY_AICHAT"));
        assert_eq!(
            accounts::host_a_key_works_at(&unreadable, "openai").as_deref(),
            Some("api.openai.com")
        );
        assert_eq!(accounts::host_a_key_works_at(&unreadable, "work"), None);
    }

    /// BACKEND-16: a variable the block names is sent before a stored key, so the sign-in names one
    /// that is set. A variable set to space is not, as it is not where the token is read.
    #[test]
    fn a_set_variable_is_named_as_the_one_sent_instead() {
        let gateways = two_gateways();
        let openrouter = &gateways[0];
        let set = |value: &'static str| {
            move |name: &str| (name == "OPENROUTER_API_KEY").then(|| value.to_string())
        };
        assert_eq!(
            key_entry::variable_in_force(openrouter, set("a-placeholder")),
            Some("OPENROUTER_API_KEY")
        );
        assert_eq!(key_entry::variable_in_force(openrouter, set("  ")), None);
        assert_eq!(key_entry::variable_in_force(openrouter, |_| None), None);
        assert_eq!(
            key_entry::variable_in_force(&gateways[1], set("a-placeholder")),
            None
        );
    }

    /// The placeholder typed as a key. Never a real one.
    const A_TYPED_KEY: &str = "sk-test-placeholder-not-a-key";

    /// A placeholder already stored for an id, which a typed key replaces.
    const AN_OLD_KEY: &str = "sk-test-old-placeholder-not-a-key";

    /// A placeholder the process has exported under the name a block gives for its credential.
    const AN_EXPORTED_KEY: &str = "sk-test-exported-placeholder-not-a-key";

    /// What a run of the sign-in is given, besides the state directory it makes.
    #[derive(Default)]
    struct Given<'a> {
        /// The person's own settings file, which the configuration is read from too.
        settings: Option<&'a str>,
        /// The file of stored keys.
        keys: Option<&'a str>,
        /// The machine-level file.
        managed: Option<&'a str>,
        /// The id typed after `gateway`.
        named: Option<&'a str>,
        /// What is typed to the questions, a line each.
        answers: &'a str,
        /// What is typed when the key is asked for, `None` for Escape.
        typed: Option<&'a str>,
        /// Something that happens while the key is typed.
        meanwhile: Option<&'a dyn Fn(&Path)>,
        /// Variables the process has exported.
        exported: &'a [(&'a str, &'a str)],
        /// Stdin or stderr is not a terminal.
        no_terminal: bool,
    }

    /// What a run said and left behind. Holds the scratch directory until it is dropped.
    struct Run {
        ending: Ending,
        out: String,
        err: String,
        asked: String,
        /// The question the key was asked with, where it was asked.
        key_question: Option<String>,
        directory: PathBuf,
        _scratch: Scratch,
    }

    impl Run {
        fn settings(&self) -> PathBuf {
            bravebot_config::user_settings_file(&self.directory)
        }

        fn settings_text(&self) -> Option<String> {
            std::fs::read_to_string(self.settings()).ok()
        }

        fn keys(&self) -> Keys {
            Keys::read(&self.directory).expect("a file of keys")
        }

        /// Nothing the run printed, asked or wrote into settings holds a key typed or stored.
        fn holds_no_key(&self) {
            let settings = self.settings_text().unwrap_or_default();
            for (stream, text) in [
                ("stdout", &self.out),
                ("stderr", &self.err),
                ("questions", &self.asked),
                ("settings", &settings),
            ] {
                for key in [A_TYPED_KEY, AN_OLD_KEY, AN_EXPORTED_KEY] {
                    assert!(!text.contains(key), "{stream} holds a key: {text}");
                }
            }
            if let Some(question) = &self.key_question {
                assert!(!question.contains(A_TYPED_KEY), "{question}");
            }
        }
    }

    /// The configuration a session started with `settings` and `managed` would read, as far as the
    /// sign-in looks at it: the gateways, which the managed layer replaces where it names any.
    fn configured(settings: &str, managed: &Managed) -> Config {
        let mut config = Config::from_lookup(|name| match name {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-east-1".into()),
            _ => None,
        })
        .expect("a configuration");
        config.providers = match managed.gateways() {
            Some(gateways) => gateways.to_vec(),
            None => Settings::parse(settings).providers().to_vec(),
        };
        config
    }

    /// Run the whole sign-in with no terminal: the pick, the key, where it is stored and the block
    /// that names its id.
    fn sign_in(name: &str, given: Given<'_>) -> Run {
        let scratch = Scratch::new(name);
        let directory = scratch.0.join("state");
        std::fs::create_dir_all(&directory).expect("a state directory");
        if let Some(text) = given.settings {
            std::fs::write(bravebot_config::user_settings_file(&directory), text)
                .expect("settings");
        }
        if let Some(text) = given.keys {
            std::fs::write(keys::file(&directory), text).expect("keys");
        }
        let managed = match given.managed {
            Some(text) => {
                let file = scratch.0.join("managed.json");
                std::fs::write(&file, text).expect("a machine-level file");
                Managed::at(&file)
            }
            None => Managed::default(),
        };
        let exported = |name: &str| {
            given
                .exported
                .iter()
                .find(|(exported, _)| *exported == name)
                .map(|(_, value)| value.to_string())
        };
        // The gateways a session would read, which include the Vertex AI service the environment
        // names where no block does.
        let providers = bravebot_config::gateways(
            &Settings::parse(given.settings.unwrap_or("")),
            &managed,
            &exported,
        );
        let task = Task {
            providers: &providers,
            managed: &managed,
            named: given.named,
            terminal: !given.no_terminal,
            directory: Some(&directory),
            lookup: &exported,
        };
        let (mut out, mut err, mut asked) = (Vec::new(), Vec::new(), Vec::new());
        let mut key_question = None;
        let ending = sign_in_gateway(
            &task,
            || Prompting::new(given.answers.as_bytes(), &mut asked),
            |question| {
                key_question = Some(question.to_string());
                if let Some(meanwhile) = given.meanwhile {
                    meanwhile(&directory);
                }
                Ok(given.typed.map(Secret::new))
            },
            &mut out,
            &mut err,
        );
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8");
        Run {
            ending,
            out: text(out),
            err: text(err),
            asked: text(asked),
            key_question,
            directory: directory.clone(),
            _scratch: scratch,
        }
    }

    /// The listed rows of a question, as `(id, host)`.
    fn rows(asked: &str) -> Vec<(String, String)> {
        asked
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                words.next()?.strip_suffix('.')?.parse::<usize>().ok()?;
                Some((words.next()?.to_string(), words.next()?.to_string()))
            })
            .collect()
    }

    /// CLI-18 and BACKEND-17: a known service no block names is offered with the host a session
    /// sends it to, the key typed for it is stored under its id, and the settings file the sign-in
    /// leaves holds exactly the entry that makes a session send it. Picked by id, by number, or named.
    #[test]
    fn a_known_service_no_block_names_is_listed_and_its_key_is_stored_and_its_block_recorded() {
        let number = known_ids().position(|id| id == "openai").expect("known") + 1;
        let by_number = format!("{number}\n");
        for (how, named, answers) in [
            ("by id", None, "openai\n"),
            ("by number", None, by_number.as_str()),
            ("named", Some("openai"), ""),
        ] {
            let run = sign_in(
                "cli-auth-known-recorded",
                Given {
                    named,
                    answers,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            run.holds_no_key();

            if named.is_none() {
                let listed = rows(&run.asked);
                let mut hosts: Vec<(String, String)> = known_ids()
                    .map(|id| {
                        let host = Provider::known(id).expect("known").host().to_string();
                        (id.to_string(), host)
                    })
                    .collect();
                hosts.push((
                    GOOGLE_VERTEX_ID.to_string(),
                    "aiplatform.googleapis.com".to_string(),
                ));
                assert_eq!(listed, hosts, "{how}: {}", run.asked);
            } else {
                assert!(run.asked.is_empty(), "a named service was asked about");
            }

            let stored = run.keys();
            assert_eq!(stored.ids().collect::<Vec<_>>(), ["openai"], "{how}");
            assert_eq!(
                stored.get("openai").map(Secret::expose),
                Some(A_TYPED_KEY),
                "{how}"
            );

            let written = run.settings_text().expect("the settings file was written");
            let value: serde_json::Value = serde_json::from_str(&written).expect("json");
            assert_eq!(
                value,
                serde_json::json!({"provider": {"openai": {}}}),
                "{how}: {written}"
            );
            // Through the reader a session uses: the entry is the service at the host compiled in,
            // and the key stored for its id is the credential it finds.
            let mut read = Settings::parse(&written).providers().to_vec();
            assert_eq!(read.len(), 1, "{how}: {written}");
            let mut openai = read.remove(0);
            assert_eq!(openai.id, "openai");
            assert_eq!(openai.host(), "api.openai.com", "{how}");
            assert_eq!(
                openai.base_url,
                Provider::known("openai").expect("known").base_url
            );
            openai.stored_key = stored.get("openai").cloned();
            match openai.credential_and_source(|_| None) {
                (Credential::Token(token), Some(Source::Stored)) => {
                    assert_eq!(token.expose(), A_TYPED_KEY, "{how}");
                }
                _ => panic!("{how}: the stored key is not the credential of the recorded block"),
            }

            assert!(run.out.contains("api.openai.com"), "{how}: {}", run.out);
            assert!(run.out.contains("settings.json"), "{how}: {}", run.out);
            assert_eq!(run.out.lines().count(), 1, "{how}: {}", run.out);
            let question = run.key_question.as_deref().expect("the key was asked for");
            assert!(
                question.contains("openai") && question.contains("api.openai.com"),
                "{question}"
            );
        }
    }

    /// CLI-18 and BACKEND-17: the gateways configured come first, a known service some block names
    /// is not listed again, and the one that is listed keeps the host its block states.
    #[test]
    fn the_configured_gateways_are_listed_first_and_a_known_id_is_listed_once_with_its_blocks_host()
    {
        let config = configured(TWO_GATEWAYS_WITH_A_KNOWN_ID, &Managed::default());
        let offers = offered(&config.providers, &Managed::default());
        let listed: Vec<(&str, &str, bool)> = offers
            .iter()
            .map(|offer| (offer.id(), offer.provider.host(), offer.unconfigured))
            .collect();
        let known: Vec<(String, String)> = known_ids()
            .filter(|id| *id != "openrouter")
            .map(|id| {
                let host = Provider::known(id).expect("known").host().to_string();
                (id.to_string(), host)
            })
            .collect();
        let mut expected = vec![
            ("openrouter", "openrouter.example", false),
            ("work", "gateway.work.example", false),
        ];
        expected.extend(
            known
                .iter()
                .map(|(id, host)| (id.as_str(), host.as_str(), true)),
        );
        expected.push((GOOGLE_VERTEX_ID, "aiplatform.googleapis.com", true));
        assert_eq!(listed, expected);
    }

    /// Two gateways in a settings file, one of them under a known id and stating its own host.
    const TWO_GATEWAYS_WITH_A_KNOWN_ID: &str = r#"{"provider": {
        "openrouter": {"env": ["OPENROUTER_API_KEY"],
            "options": {"baseURL": "https://openrouter.example/api/v1"}},
        "work": {"options": {"baseURL": "https://gateway.work.example/v1"}}
    }}"#;

    /// CLI-18: Google Vertex AI is on the gateway line under the name a person looking for Gemini
    /// knows it by, and it is a service the table of known ids does not hold, so the line has to add
    /// it. Without it, nothing on the list says Gemini can be signed in to here.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn the_gateway_line_names_gemini_on_google_vertex_ai() {
        let (said, _) = asked("\n", &nothing_held);
        let line = said
            .lines()
            .find(|line| line.starts_with("  4. gateway"))
            .unwrap_or_else(|| panic!("gateway is not listed: {said}"));
        assert!(known_ids().all(|id| id != GOOGLE_VERTEX_ID));
        assert!(line.contains(GOOGLE_VERTEX_ID), "{line}");
        assert!(line.contains("Gemini"), "{line}");
        assert!(line.contains("Google Vertex AI"), "{line}");
    }

    /// CLI-18 and BACKEND-58: with no project, Google Vertex AI is signed in to in express mode. The key
    /// typed is stored under its id, the settings file holds the entry that reads as express mode and
    /// nothing else, and read back as a session reads it the key is the credential and the host is
    /// the express one. Picked by id, by number, or named. Nothing asks for a location, which express
    /// mode does not read.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn google_vertex_with_no_project_is_stored_with_the_express_block() {
        let number = known_ids().count() + 1;
        let by_number = format!("{number}\n\n");
        for (how, named, answers) in [
            ("by id", None, "google-vertex\n\n"),
            ("by number", None, by_number.as_str()),
            ("named", Some("google-vertex"), "\n"),
        ] {
            let run = sign_in(
                "cli-auth-vertex-express",
                Given {
                    named,
                    answers,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            run.holds_no_key();
            assert!(
                run.asked.contains(t!(auth_vertex_project_question))
                    && !run.asked.contains(t!(auth_vertex_location_question)),
                "{how}: express mode asked for a location, or no project was asked for: {}",
                run.asked
            );

            let stored = run.keys();
            assert_eq!(
                stored.ids().collect::<Vec<_>>(),
                [GOOGLE_VERTEX_ID],
                "{how}"
            );
            let written = run.settings_text().expect("the settings file was written");
            let value: serde_json::Value = serde_json::from_str(&written).expect("json");
            assert_eq!(
                value,
                serde_json::json!({"provider": {"google-vertex": {}}}),
                "{how}: {written}"
            );
            let mut read = Settings::parse(&written).providers().to_vec();
            assert_eq!(read.len(), 1, "{how}: {written}");
            let mut vertex = read.remove(0);
            assert_eq!(
                vertex.base_url, "https://aiplatform.googleapis.com/v1",
                "{how}"
            );
            assert_eq!(
                vertex.protocol(),
                bravebot_config::provider::Protocol::GenerateContent,
                "{how}"
            );
            vertex.stored_key = stored.get(GOOGLE_VERTEX_ID).cloned();
            match vertex.credential_and_source(|_| None) {
                (Credential::Token(token), Some(Source::Stored)) => {
                    assert_eq!(token.expose(), A_TYPED_KEY, "{how}");
                }
                _ => panic!("{how}: the stored key is not the credential of the recorded block"),
            }
            let question = run.key_question.as_deref().expect("the key was asked for");
            assert!(
                question.contains(GOOGLE_VERTEX_ID)
                    && question.contains("aiplatform.googleapis.com"),
                "{question}"
            );
            assert!(
                run.out.contains("aiplatform.googleapis.com"),
                "{how}: {}",
                run.out
            );
        }
    }

    /// CLI-18: only Google Vertex AI is asked for a project, and only where no block names it. Any
    /// other service is asked nothing beyond the pick, and a block that names Vertex AI already holds
    /// its project, so asking again would ask for what the person wrote down.
    #[test]
    fn no_project_is_asked_for_beside_another_service_or_a_block_naming_vertex_ai() {
        let run = sign_in(
            "cli-auth-vertex-not-asked-openai",
            Given {
                answers: "openai\n",
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert!(
            !run.asked.contains(t!(auth_vertex_project_question)),
            "{}",
            run.asked
        );
        assert_eq!(run.keys().ids().collect::<Vec<_>>(), ["openai"]);

        let settings =
            r#"{"provider": {"google-vertex": {"options": {"project": "example-project-1"}}}}"#;
        let run = sign_in(
            "cli-auth-vertex-not-asked-block",
            Given {
                settings: Some(settings),
                named: Some(GOOGLE_VERTEX_ID),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert!(run.asked.is_empty(), "{}", run.asked);
        assert_eq!(run.settings_text().as_deref(), Some(settings));
        assert_eq!(
            run.keys().get(GOOGLE_VERTEX_ID).map(Secret::expose),
            Some(A_TYPED_KEY)
        );
        assert!(
            run.out.contains("aiplatform.googleapis.com") && !run.out.contains("settings.json"),
            "{}",
            run.out
        );
    }

    /// CLI-18 and BACKEND-49: a project the endpoint cannot be built from, or a location likewise,
    /// ends the command with the argument status before the key is asked for. Nothing is stored or
    /// recorded, the location is not asked for after a refused project, and the value refused is not
    /// repeated.
    #[test]
    fn a_project_or_location_vertex_ai_cannot_be_reached_with_is_refused_before_the_key() {
        for (answers, location_asked, refused) in [
            ("google-vertex\na/b\n", false, "a/b"),
            ("google-vertex\n-project\n", false, "-project"),
            ("google-vertex\nexample-project-1\nUS\n", true, "US"),
            ("google-vertex\nexample-project-1\nus/1\n", true, "us/1"),
        ] {
            let run = sign_in(
                "cli-auth-vertex-refused",
                Given {
                    answers,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Argument, "{answers:?}: {}", run.err);
            assert_eq!(run.key_question, None, "{answers:?}: the key was asked for");
            assert!(
                !keys::file(&run.directory).exists(),
                "{answers:?}: a key was stored"
            );
            assert_eq!(
                run.settings_text(),
                None,
                "{answers:?}: settings were written"
            );
            assert_eq!(
                run.asked.contains(t!(auth_vertex_location_question)),
                location_asked,
                "{answers:?}: {}",
                run.asked
            );
            assert!(
                !run.err.contains(refused),
                "{answers:?} repeated the value: {}",
                run.err
            );
            assert!(run.out.is_empty(), "{answers:?}: {}", run.out);
            run.holds_no_key();
        }
    }

    /// CLI-18: the end of the input at either question answers nothing, which is not the answer
    /// that there is no project or that the location is `global`. A sign-in cut off at the project
    /// question or at the location question stores no key and records no block, where reading it
    /// as express mode or as `global` would go on to ask for a key and record the block.
    #[test]
    fn the_input_ending_at_the_project_question_stores_and_records_nothing() {
        for (at, answers) in [
            ("the project", "google-vertex\n"),
            ("the location", "google-vertex\nexample-project-1\n"),
        ] {
            let run = sign_in(
                "cli-auth-vertex-input-ends",
                Given {
                    answers,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{at}: {}", run.err);
            assert_eq!(run.key_question, None, "{at}: the key was asked for");
            assert!(
                !keys::file(&run.directory).exists(),
                "{at}: a key was stored"
            );
            assert_eq!(run.settings_text(), None, "{at}: settings were written");
        }
    }

    /// CLI-18: a block naming Google Vertex AI, as the record makes it, states the project and the
    /// location typed, and `global` where none was, so the file says where requests go. Read back as a
    /// session reads it the key stored is the credential and the host is the one the question named.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn google_vertex_with_a_project_is_recorded_with_its_project_and_location() {
        for (answers, location, host) in [
            (
                "google-vertex\nexample-project-1\nus-central1\n",
                "us-central1",
                "us-central1-aiplatform.googleapis.com",
            ),
            (
                "google-vertex\nexample-project-1\n\n",
                "global",
                "aiplatform.googleapis.com",
            ),
        ] {
            let run = sign_in(
                "cli-auth-vertex-project",
                Given {
                    answers,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{answers:?}: {}", run.err);
            run.holds_no_key();
            let written = run.settings_text().expect("the settings file was written");
            let value: serde_json::Value = serde_json::from_str(&written).expect("json");
            assert_eq!(
                value,
                serde_json::json!({"provider": {"google-vertex": {
                    "options": {"project": "example-project-1", "location": location}
                }}}),
                "{answers:?}: {written}"
            );
            let stored = run.keys();
            let mut read = Settings::parse(&written).providers().to_vec();
            assert_eq!(read.len(), 1, "{answers:?}: {written}");
            let mut vertex = read.remove(0);
            assert_eq!(vertex.host(), host, "{answers:?}");
            assert_eq!(
                vertex.protocol(),
                bravebot_config::provider::Protocol::ChatCompletions,
                "{answers:?}"
            );
            vertex.stored_key = stored.get(GOOGLE_VERTEX_ID).cloned();
            assert!(
                matches!(
                    vertex.credential_and_source(|_| None),
                    (Credential::Token(_), Some(Source::Stored))
                ),
                "{answers:?}: the stored key is not the credential of the recorded block"
            );
            let question = run.key_question.as_deref().expect("the key was asked for");
            assert!(question.contains(host), "{answers:?}: {question}");
        }
    }

    /// CLI-18, BACKEND-50: where the environment configures Google Vertex AI and no block names it, it is
    /// offered as a gateway that is configured already. No project or location is asked for and no block
    /// is recorded, since a block would replace the route the variables name. The key is stored, the
    /// host the question names is the one the environment builds, and a variable holding a key is
    /// said to be sent in its place.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn google_vertex_the_environment_configures_is_stored_a_key_and_given_no_block() {
        for (how, exported, host, variable_wins) in [
            (
                "a key",
                &[("GOOGLE_API_KEY", AN_EXPORTED_KEY)][..],
                "aiplatform.googleapis.com",
                true,
            ),
            (
                "a project and a location",
                &[
                    ("GOOGLE_CLOUD_PROJECT", "example-project-1"),
                    ("VERTEX_LOCATION", "us-east5"),
                ][..],
                "us-east5-aiplatform.googleapis.com",
                false,
            ),
        ] {
            let run = sign_in(
                "cli-auth-vertex-environment",
                Given {
                    named: Some(GOOGLE_VERTEX_ID),
                    exported,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            run.holds_no_key();
            assert!(run.asked.is_empty(), "{how}: {}", run.asked);
            assert_eq!(
                run.keys().ids().collect::<Vec<_>>(),
                [GOOGLE_VERTEX_ID],
                "{how}"
            );
            assert_eq!(run.settings_text(), None, "{how}: a block was recorded");
            let question = run.key_question.as_deref().expect("the key was asked for");
            assert!(question.contains(host), "{how}: {question}");
            assert!(
                run.out.contains(host)
                    && run.out.contains("environment")
                    && !run.out.contains("settings.json"),
                "{how}: {}",
                run.out
            );
            assert_eq!(
                run.err.contains(&*t!(
                    auth_gateway_variable_wins,
                    variable = "GOOGLE_API_KEY"
                )),
                variable_wins,
                "{how}: {}",
                run.err
            );
            assert!(
                run.out.contains(&*t!(
                    auth_gateway_stored_from_environment,
                    id = GOOGLE_VERTEX_ID,
                    path = shown(&keys::file(&run.directory)),
                    host = host,
                    variable = "GOOGLE_API_KEY",
                    project = env_var::GOOGLE_CLOUD_PROJECT
                )),
                "{how}: {}",
                run.out
            );
        }
    }

    /// CLI-18: an entry that names Google Vertex AI and configures no service, or a `provider` that is
    /// not a block, cannot take the block, so that is said before a project is asked for, as it is
    /// before replacing a key is asked about. Nothing is stored or recorded.
    #[test]
    fn an_entry_that_configures_no_vertex_service_is_refused_before_a_project_is_asked_for() {
        for settings in [
            r#"{"provider": {"google-vertex": {"options": {"project": "a/b"}}}}"#,
            r#"{"provider": {"google-vertex": null}}"#,
            r#"{"provider": {"google-vertex": "https://elsewhere.example.invalid/v1"}}"#,
            r#"{"provider": []}"#,
            "not a settings document",
        ] {
            let run = sign_in(
                "cli-auth-vertex-entry-not-a-service",
                Given {
                    settings: Some(settings),
                    named: Some(GOOGLE_VERTEX_ID),
                    answers: "example-project-1\nus-central1\n",
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Failed, "{settings}: {}", run.err);
            assert!(
                !run.asked.contains(t!(auth_vertex_project_question)),
                "{settings}: the project was asked for: {}",
                run.asked
            );
            assert_eq!(run.key_question, None, "{settings}: the key was asked for");
            assert!(
                !keys::file(&run.directory).exists(),
                "{settings}: a key was stored"
            );
            assert_eq!(run.settings_text().as_deref(), Some(settings));
            assert!(run.err.contains("settings.json"), "{settings}: {}", run.err);
            run.holds_no_key();
        }
    }

    /// CLI-18: a file of keys that cannot be read is refused before a project is asked for, and the
    /// file is left as it is.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_unreadable_file_of_keys_is_refused_before_a_vertex_project_is_asked_for() {
        let run = sign_in(
            "cli-auth-vertex-keys-unreadable",
            Given {
                keys: Some("not a file of keys"),
                named: Some(GOOGLE_VERTEX_ID),
                answers: "example-project-1\n\n",
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Failed, "{}", run.err);
        assert!(run.asked.is_empty(), "{}", run.asked);
        assert_eq!(run.key_question, None);
        assert_eq!(run.settings_text(), None);
        assert_eq!(
            std::fs::read_to_string(keys::file(&run.directory)).expect("the file"),
            "not a file of keys"
        );
    }

    /// CLI-18 and INCOG-7: where the machine-level layer names the gateways, Google Vertex AI is not
    /// offered, whether or not the environment would configure it, since a block recorded in the
    /// person's file would not be read. The id is refused as one that is not offered, and not repeated.
    #[test]
    fn google_vertex_is_not_offered_where_the_machine_level_layer_names_the_gateways() {
        let corp = r#"{"provider": {"corp": {"options": {"baseURL": "https://corp.example/v1"}}}}"#;
        for exported in [
            &[][..],
            &[("GOOGLE_API_KEY", AN_EXPORTED_KEY)][..],
            &[("GOOGLE_CLOUD_PROJECT", "example-project-1")][..],
        ] {
            let run = sign_in(
                "cli-auth-vertex-managed",
                Given {
                    managed: Some(corp),
                    named: Some(GOOGLE_VERTEX_ID),
                    exported,
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Argument, "{exported:?}: {}", run.err);
            assert!(run.err.contains("corp"), "{exported:?}: {}", run.err);
            assert!(
                !run.err.contains(GOOGLE_VERTEX_ID),
                "{exported:?}: the id was repeated: {}",
                run.err
            );
            assert!(run.asked.is_empty(), "{exported:?}: {}", run.asked);
            assert_eq!(run.key_question, None);
            assert!(!keys::file(&run.directory).exists());
            assert_eq!(run.settings_text(), None);
            run.holds_no_key();
        }

        let run = sign_in(
            "cli-auth-vertex-managed-none",
            Given {
                managed: Some(r#"{"provider": {}}"#),
                named: Some(GOOGLE_VERTEX_ID),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Configuration, "{}", run.err);
        assert_eq!(run.key_question, None);
        assert!(!keys::file(&run.directory).exists());
    }

    /// CLI-18: a key already stored for Google Vertex AI is replaced only on a yes. Answering no, or
    /// then typing nothing, keeps it and still records the block the project and location typed
    /// state, and a yes with a key typed replaces it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_key_stored_for_google_vertex_is_replaced_only_on_a_yes_and_its_block_is_recorded() {
        let stored = r#"{"gateways": {"google-vertex": "sk-test-old-placeholder-not-a-key"}}"#;
        let express = serde_json::json!({"provider": {"google-vertex": {}}});
        let project = serde_json::json!({"provider": {"google-vertex": {
            "options": {"project": "example-project-1", "location": "us-central1"}
        }}});
        for (how, answers, typed, kept, block) in [
            ("kept, no project", "\nn\n", None, true, &express),
            (
                "kept, a project",
                "example-project-1\nus-central1\nn\n",
                None,
                true,
                &project,
            ),
            (
                "replaced",
                "example-project-1\nus-central1\ny\n",
                Some(A_TYPED_KEY),
                false,
                &project,
            ),
            (
                "stopped at the key",
                "example-project-1\nus-central1\ny\n",
                None,
                true,
                &project,
            ),
        ] {
            let run = sign_in(
                "cli-auth-vertex-orphan",
                Given {
                    keys: Some(stored),
                    named: Some(GOOGLE_VERTEX_ID),
                    answers,
                    typed,
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            run.holds_no_key();
            let expected = if kept { AN_OLD_KEY } else { A_TYPED_KEY };
            assert_eq!(
                run.keys().get(GOOGLE_VERTEX_ID).map(Secret::expose),
                Some(expected),
                "{how}"
            );
            let written = run.settings_text().unwrap_or_default();
            let value: serde_json::Value = serde_json::from_str(&written).expect("json");
            assert_eq!(&value, block, "{how}: {written}");
            assert!(
                run.asked.contains(t!(auth_gateway_replace)),
                "{how}: {}",
                run.asked
            );
        }
    }

    /// CLI-18: a block with the id picked is the gateway, whatever the table says of the id: its key
    /// is stored, the settings file is left byte for byte as it was, and nothing is said of a block.
    #[test]
    fn a_block_with_the_same_id_keeps_its_host_and_nothing_is_recorded() {
        let settings = r#"{"provider": {"openai": {"options": {"baseURL": "https://proxy.example.invalid/v1"}}}}"#;
        let run = sign_in(
            "cli-auth-known-with-a-block",
            Given {
                settings: Some(settings),
                answers: "openai\n",
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        run.holds_no_key();

        let listed = rows(&run.asked);
        let openai: Vec<&(String, String)> =
            listed.iter().filter(|(id, _)| id == "openai").collect();
        assert_eq!(
            openai,
            [&("openai".to_string(), "proxy.example.invalid".to_string())],
            "{}",
            run.asked
        );
        assert_eq!(run.settings_text().as_deref(), Some(settings));
        assert_eq!(
            run.keys().get("openai").map(Secret::expose),
            Some(A_TYPED_KEY)
        );
        assert!(run.out.contains("proxy.example.invalid"), "{}", run.out);
        assert_eq!(run.out.lines().count(), 1, "{}", run.out);
    }

    /// CLI-18: a settings file that names the id as something that is not a block, or has a
    /// `provider` that is not a block of entries, cannot take the block, so the key is not asked
    /// for, nothing is stored and the file is left as it is. The words say what the file holds.
    #[test]
    fn a_file_that_names_the_id_as_no_service_is_refused_before_the_key_is_asked_for() {
        for (settings, id) in [
            (r#"{"provider": {"openai": null}}"#, "openai"),
            (
                r#"{"provider": {"openai": "https://api.openai.com/v1"}}"#,
                "openai",
            ),
            (r#"{"provider": []}"#, "openai"),
            (r#"{"provider": "none"}"#, "openrouter"),
            (
                r#"{"provider": {"anthropic": {"npm": "@ai-sdk/openai-compatible"}}}"#,
                "anthropic",
            ),
        ] {
            let run = sign_in(
                "cli-auth-known-not-a-service",
                Given {
                    settings: Some(settings),
                    named: Some(id),
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Failed, "{settings}: {}", run.err);
            assert_eq!(run.key_question, None, "{settings}: the key was asked for");
            assert!(
                !keys::file(&run.directory).exists(),
                "{settings}: a key was stored"
            );
            assert_eq!(run.settings_text().as_deref(), Some(settings));
            assert!(
                run.err.contains("settings.json") && run.err.contains(id),
                "{settings}: {}",
                run.err
            );
            assert!(run.out.is_empty(), "{settings}: {}", run.out);
            run.holds_no_key();
        }
    }

    /// CLI-18: a settings file that cannot be added to is refused before the key is asked for,
    /// writing nothing, where the id is one the file does not configure. Where it is, as a gateway
    /// the machine-level layer names is, the file is not needed and the key is stored.
    #[test]
    fn an_unwritable_settings_file_is_refused_before_the_key_is_asked_for() {
        let too_large = format!(r#"{{"theme": "{}"}}"#, "x".repeat(70 * 1024));
        for (settings, said) in [
            (
                "not a settings document",
                "does not hold a settings document",
            ),
            (too_large.as_str(), "past what bravebot reads"),
        ] {
            let run = sign_in(
                "cli-auth-known-unwritable",
                Given {
                    settings: Some(settings),
                    answers: "openai\n",
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Failed, "{}", run.err);
            assert_eq!(run.key_question, None, "the key was asked for");
            assert!(!keys::file(&run.directory).exists(), "a key was stored");
            assert_eq!(run.settings_text().as_deref(), Some(settings));
            assert!(run.err.contains(said), "{}", run.err);
            run.holds_no_key();
        }

        let run = sign_in(
            "cli-auth-managed-with-unwritable-settings",
            Given {
                settings: Some("not a settings document"),
                managed: Some(
                    r#"{"provider": {"corp": {"options": {"baseURL": "https://corp.example/v1"}}}}"#,
                ),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert_eq!(
            run.keys().get("corp").map(Secret::expose),
            Some(A_TYPED_KEY)
        );
        assert_eq!(
            run.settings_text().as_deref(),
            Some("not a settings document")
        );
    }

    /// CLI-18 and BACKEND-38: where the machine-level layer names gateways only those are offered,
    /// since a block recorded in the person's file would not be read, so a known id is refused by
    /// the words of an id that is not offered. Where it names none, there is nothing to offer.
    #[test]
    fn no_known_service_is_offered_where_the_machine_level_layer_names_the_gateways() {
        let corp = r#"{"provider": {"corp": {"options": {"baseURL": "https://corp.example/v1"}}}}"#;
        let run = sign_in(
            "cli-auth-managed-names-gateways",
            Given {
                managed: Some(corp),
                named: Some("openai"),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Argument, "{}", run.err);
        assert!(run.err.contains("corp"), "{}", run.err);
        assert!(
            !run.err.contains("openai"),
            "the id was repeated: {}",
            run.err
        );
        assert!(
            run.err
                .contains(&bravebot_config::managed_file().display().to_string()),
            "the refusal does not say the machine-level file names the gateways: {}",
            run.err
        );
        assert_eq!(run.key_question, None);
        assert!(!keys::file(&run.directory).exists());

        let scratch = Scratch::new("cli-auth-managed-offers");
        let file = scratch.0.join("managed.json");
        std::fs::write(&file, corp).expect("a machine-level file");
        let managed = Managed::at(&file);
        let config = configured("", &managed);
        let offers = offered(&config.providers, &managed);
        let ids: Vec<&str> = offers.iter().map(Offer::id).collect();
        assert_eq!(
            ids,
            ["corp"],
            "a known id was offered beside the pinned gateways"
        );

        let run = sign_in(
            "cli-auth-managed-names-none",
            Given {
                managed: Some(r#"{"provider": {}}"#),
                named: Some("openai"),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Configuration, "{}", run.err);
        assert!(
            run.err
                .contains(&bravebot_config::managed_file().display().to_string()),
            "{}",
            run.err
        );
        assert_eq!(run.key_question, None);
        assert!(!keys::file(&run.directory).exists());
    }

    /// CLI-18: a key stored for a known id that no block names is sent by no session, so a sign-in
    /// that keeps it, replaces it or stops at the key still records the block, and a sign-in that
    /// picked nothing records nothing.
    #[test]
    fn a_stored_key_no_block_names_gets_its_block_whichever_way_replacing_it_is_answered() {
        let stored = r#"{"gateways": {"openai": "sk-test-old-placeholder-not-a-key"}}"#;
        let recorded = serde_json::json!({"provider": {"openai": {}}});
        for (how, answers, typed, kept) in [
            ("kept", "openai\nn\n", None, true),
            ("replaced", "openai\ny\n", Some(A_TYPED_KEY), false),
            ("stopped at the key", "openai\ny\n", None, true),
        ] {
            let run = sign_in(
                "cli-auth-known-orphan",
                Given {
                    keys: Some(stored),
                    answers,
                    typed,
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            run.holds_no_key();
            let expected = if kept { AN_OLD_KEY } else { A_TYPED_KEY };
            assert_eq!(
                run.keys().get("openai").map(Secret::expose),
                Some(expected),
                "{how}"
            );
            let written = run.settings_text().unwrap_or_default();
            let value: serde_json::Value = serde_json::from_str(&written).expect("json");
            assert_eq!(value, recorded, "{how}: {written}");
            assert!(run.out.contains("settings.json"), "{how}: {}", run.out);
            assert!(
                run.asked.contains("no provider block names it"),
                "{how}: the question did not say the key is sent by no session: {}",
                run.asked
            );
        }

        let run = sign_in(
            "cli-auth-known-orphan-named",
            Given {
                keys: Some(stored),
                named: Some("openai"),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert!(
            run.settings_text().is_some(),
            "the end of the input kept the key unrecorded"
        );

        let run = sign_in(
            "cli-auth-known-orphan-nothing-picked",
            Given {
                keys: Some(stored),
                answers: "\n",
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert_eq!(
            run.settings_text(),
            None,
            "a block was recorded for no pick"
        );
    }

    /// CLI-18: a key stored with no block to send it is a sign-in the person has to finish by hand,
    /// so the failure names the entry to add, and is not told as a success.
    #[test]
    fn a_block_that_cannot_be_recorded_after_the_key_leaves_it_stored_and_names_the_entry() {
        for (how, written) in [
            ("not a settings document", "not json"),
            ("the id as no service", r#"{"provider": {"openai": null}}"#),
        ] {
            let spoil = |directory: &Path| {
                std::fs::write(bravebot_config::user_settings_file(directory), written)
                    .expect("spoil the settings");
            };
            let run = sign_in(
                "cli-auth-known-record-fails",
                Given {
                    named: Some("openai"),
                    typed: Some(A_TYPED_KEY),
                    meanwhile: Some(&spoil),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Failed, "{how}: {}", run.err);
            assert_eq!(
                run.keys().get("openai").map(Secret::expose),
                Some(A_TYPED_KEY),
                "{how}: the key was not left stored"
            );
            assert!(
                run.err.contains(r#""provider": {"openai": {}}"#)
                    && run.err.contains("settings.json"),
                "{how}: {}",
                run.err
            );
            assert!(run.out.is_empty(), "{how}: said it worked: {}", run.out);
            run.holds_no_key();
        }
    }

    /// CRED-24: a word typed where the id goes may be the key, so refusing it must not repeat it. A
    /// missing terminal is found before anything is read or written, so nothing is left behind.
    #[test]
    fn a_word_naming_no_offered_service_is_not_repeated_and_no_terminal_writes_nothing() {
        let run = sign_in(
            "cli-auth-known-key-as-id",
            Given {
                named: Some(A_TYPED_KEY),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Argument);
        for id in known_ids() {
            assert!(run.err.contains(id), "{id} is not named: {}", run.err);
        }
        assert!(
            !run.err
                .contains(&bravebot_config::managed_file().display().to_string()),
            "the refusal names a machine-level file where none names gateways: {}",
            run.err
        );
        run.holds_no_key();
        assert_eq!(run.key_question, None);

        let run = sign_in(
            "cli-auth-known-no-terminal",
            Given {
                named: Some("openai"),
                typed: Some(A_TYPED_KEY),
                no_terminal: true,
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Argument, "{}", run.err);
        assert!(run.err.contains("terminal"), "{}", run.err);
        assert_eq!(run.key_question, None);
        assert!(!keys::file(&run.directory).exists());
        assert_eq!(run.settings_text(), None);
    }

    /// The standings `auth status gateway` prints, as `(name, said)`, for the keys `stored` and the
    /// provider blocks `settings` writes. A stored key is attached to the block of its id as the
    /// configuration does.
    fn standings(
        settings: &str,
        managed: &Managed,
        stored: &Result<Keys, keys::Unreadable>,
        named: Option<&str>,
    ) -> Result<Vec<(String, String)>, (Ending, String)> {
        let mut config = configured(settings, managed);
        for provider in &mut config.providers {
            provider.stored_key = stored
                .as_ref()
                .ok()
                .and_then(|stored| stored.get(&provider.id).cloned());
        }
        gateway_standings(Ok(config), managed, stored, named, |_| None).map(|lines| {
            lines
                .into_iter()
                .map(|(name, standing)| (name, standing.said()))
                .collect()
        })
    }

    /// CLI-23: a known service no block names is never signed in, since a turn sends it nothing,
    /// whether or not a key is stored for it.
    #[test]
    fn a_known_service_no_block_names_is_not_signed_in_whether_or_not_a_key_is_stored() {
        let none = Managed::default();
        let nothing = Ok(Keys::default());
        let lines = standings("", &none, &nothing, Some("openai")).expect("asked about");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].0, "gateway openai");
        assert!(
            lines[0]
                .1
                .starts_with("not signed in: no key is stored for openai")
                && lines[0].1.contains("bravebot auth login gateway openai"),
            "{lines:?}"
        );

        let held = Ok(placeholder_keys(&["openai"]));
        let lines = standings("", &none, &held, Some("openai")).expect("asked about");
        assert!(
            lines[0]
                .1
                .starts_with("not signed in: a key is stored for openai")
                && lines[0].1.contains("no provider block names it"),
            "{lines:?}"
        );
        assert!(!lines[0].1.contains("placeholder-gateway-key"), "{lines:?}");

        let lines = standings("", &none, &Err(keys::Unreadable), Some("openai")).expect("asked");
        assert!(lines[0].1.starts_with("unusable: "), "{lines:?}");

        // A block that names the id is the gateway, and the stored key is found for it.
        let with_a_block = r#"{"provider": {"openai": {"options": {"baseURL": "https://proxy.example.invalid/v1"}}}}"#;
        let lines = standings(with_a_block, &none, &held, Some("openai")).expect("asked");
        assert!(lines[0].1.starts_with("signed in: stored by"), "{lines:?}");
    }

    /// CLI-23: with no name, the gateways in force are asked about and so is a key stored for a known
    /// service no block names, which a turn does not send. The other known services are left out,
    /// since nobody holds a key for all of them and a named way has to be usable throughout.
    #[test]
    fn without_a_name_a_known_service_is_asked_about_only_where_a_key_is_stored_for_it() {
        let none = Managed::default();
        let names = |lines: Vec<(String, String)>| -> Vec<String> {
            lines.into_iter().map(|(name, _)| name).collect()
        };

        let lines = standings(
            TWO_GATEWAYS_WITH_A_KNOWN_ID,
            &none,
            &Ok(Keys::default()),
            None,
        )
        .expect("asked about");
        assert_eq!(names(lines), ["gateway openrouter", "gateway work"]);

        let lines = standings(
            TWO_GATEWAYS_WITH_A_KNOWN_ID,
            &none,
            &Ok(placeholder_keys(&["anthropic"])),
            None,
        )
        .expect("asked about");
        assert_eq!(
            names(lines),
            ["gateway openrouter", "gateway work", "gateway anthropic"]
        );

        let lines = standings("", &none, &Ok(Keys::default()), None).expect("asked about");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].0, "gateway");
        assert!(
            lines[0]
                .1
                .starts_with("not signed in: no gateway key is stored"),
            "{lines:?}"
        );
        let lines = standings("", &none, &Err(keys::Unreadable), None).expect("asked about");
        assert!(lines[0].1.starts_with("unusable: "), "{lines:?}");
    }

    /// CLI-23: an id the sign-in does not offer is refused with the ids it does, without being
    /// repeated. A known service is not one where the machine-level layer names the gateways, and
    /// where it names none there is no gateway to ask about.
    #[test]
    fn status_refuses_an_id_the_sign_in_does_not_offer_and_names_the_ids_it_does() {
        let nothing = Ok(Keys::default());
        let (ending, said) =
            standings("", &Managed::default(), &nothing, Some(A_TYPED_KEY)).expect_err("refused");
        assert_eq!(ending, Ending::Argument);
        for id in known_ids() {
            assert!(said.contains(id), "{id} is not named: {said}");
        }
        assert!(!said.contains(A_TYPED_KEY), "{said}");
        let file = bravebot_config::managed_file().display().to_string();
        assert!(
            !said.contains(&file),
            "the refusal names a machine-level file where none names gateways: {said}"
        );

        let scratch = Scratch::new("cli-auth-status-managed");
        let managed_of = |name: &str, text: &str| {
            let file = scratch.0.join(name);
            std::fs::write(&file, text).expect("a machine-level file");
            Managed::at(&file)
        };
        let corp = managed_of(
            "corp.json",
            r#"{"provider": {"corp": {"options": {"baseURL": "https://corp.example/v1"}}}}"#,
        );
        let (ending, said) = standings("", &corp, &nothing, Some("openai")).expect_err("refused");
        assert_eq!(ending, Ending::Argument);
        assert!(said.contains("corp") && !said.contains("openai"), "{said}");
        assert!(
            said.contains(&file),
            "the refusal does not say the machine-level file names the gateways: {said}"
        );
        let lines = standings("", &corp, &nothing, None).expect("asked about");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].0, "gateway corp");

        let empty = managed_of("empty.json", r#"{"provider": {}}"#);
        let (ending, said) = standings("", &empty, &nothing, Some("openai")).expect_err("refused");
        assert_eq!(ending, Ending::Configuration);
        assert!(
            said.contains(&bravebot_config::managed_file().display().to_string()),
            "{said}"
        );
        let lines = standings("", &empty, &nothing, None).expect("asked about");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].1.starts_with("not signed in: "), "{lines:?}");
    }

    /// CLI-18: a settings file that cannot take the entry is refused before the question about
    /// replacing a key stored for the id, so nobody answers it and is then refused. The key stays
    /// as it was.
    #[test]
    fn a_file_that_cannot_take_the_entry_is_refused_before_replacing_a_key_is_asked_about() {
        let stored = r#"{"gateways": {"openai": "sk-test-old-placeholder-not-a-key"}}"#;
        for settings in [
            "not a settings document",
            r#"{"provider": {"openai": null}}"#,
        ] {
            let run = sign_in(
                "cli-auth-known-refused-before-replacing",
                Given {
                    settings: Some(settings),
                    keys: Some(stored),
                    answers: "openai\ny\n",
                    typed: Some(A_TYPED_KEY),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Failed, "{settings}: {}", run.err);
            assert!(
                !run.asked.contains("Replace it?") && !run.asked.contains("already stored"),
                "{settings}: the question about replacing the key was asked: {}",
                run.asked
            );
            assert_eq!(run.key_question, None, "{settings}");
            assert_eq!(
                run.keys().get("openai").map(Secret::expose),
                Some(AN_OLD_KEY),
                "{settings}"
            );
            assert_eq!(run.settings_text().as_deref(), Some(settings));
            run.holds_no_key();
        }
    }

    /// CLI-18: where the file spoils between the question about replacing a key and the end, the
    /// key already stored is not changed and the person is told to add the entry, as for a new key.
    #[test]
    fn a_block_that_cannot_be_recorded_for_a_key_already_stored_fails_and_names_the_entry() {
        let stored = r#"{"gateways": {"openai": "sk-test-old-placeholder-not-a-key"}}"#;
        for (how, written) in [
            ("not a settings document", "not json"),
            ("the id as no service", r#"{"provider": {"openai": null}}"#),
        ] {
            let spoil = |directory: &Path| {
                std::fs::write(bravebot_config::user_settings_file(directory), written)
                    .expect("spoil the settings");
            };
            let run = sign_in(
                "cli-auth-known-kept-record-fails",
                Given {
                    keys: Some(stored),
                    answers: "openai\ny\n",
                    typed: None,
                    meanwhile: Some(&spoil),
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Failed, "{how}: {}", run.err);
            assert_eq!(
                run.keys().get("openai").map(Secret::expose),
                Some(AN_OLD_KEY),
                "{how}: the key stored was changed"
            );
            assert!(
                run.err.contains(r#""provider": {"openai": {}}"#)
                    && run.err.contains("settings.json"),
                "{how}: {}",
                run.err
            );
            assert!(run.out.is_empty(), "{how}: said it worked: {}", run.out);
            run.holds_no_key();
        }
    }

    /// CLI-18: a configured gateway's block is the person's, so keeping its key records nothing and
    /// touches no file.
    #[test]
    fn a_configured_gateway_with_a_kept_key_ends_well_and_records_nothing() {
        let settings = r#"{"provider": {"work": {"options": {"baseURL": "https://gateway.work.example/v1"}}}}"#;
        let stored = r#"{"gateways": {"work": "sk-test-old-placeholder-not-a-key"}}"#;
        for (how, answers) in [("kept", "n\n"), ("replaced, then nothing typed", "y\n")] {
            let run = sign_in(
                "cli-auth-configured-kept",
                Given {
                    settings: Some(settings),
                    keys: Some(stored),
                    named: Some("work"),
                    answers,
                    typed: None,
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            assert!(run.out.is_empty(), "{how}: {}", run.out);
            assert!(
                !run.err.contains("provider") && !run.err.contains("settings.json"),
                "{how}: said something of a block: {}",
                run.err
            );
            assert_eq!(run.settings_text().as_deref(), Some(settings), "{how}");
            assert_eq!(
                run.keys().get("work").map(Secret::expose),
                Some(AN_OLD_KEY),
                "{how}"
            );
            run.holds_no_key();
        }
    }

    /// BACKEND-16: a variable the block names outranks a stored key, so the person is told before
    /// typing one that it would not be sent. The variable is named and its value never shown.
    #[test]
    fn a_variable_the_block_names_is_said_to_win_before_the_key_is_typed() {
        let settings = r#"{"provider": {"work": {"env": ["WORK_API_KEY"],
            "options": {"baseURL": "https://gateway.work.example/v1"}}}}"#;
        let set = [("WORK_API_KEY", AN_EXPORTED_KEY)];
        for (exported, said) in [(&set[..], true), (&[][..], false)] {
            let run = sign_in(
                "cli-auth-variable-wins",
                Given {
                    settings: Some(settings),
                    named: Some("work"),
                    typed: Some(A_TYPED_KEY),
                    exported,
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{}", run.err);
            assert_eq!(
                run.err.contains("WORK_API_KEY is set"),
                said,
                "the notice is wrong where the variable is {}: {}",
                if said { "set" } else { "not set" },
                run.err
            );
            assert!(run.key_question.is_some(), "the key was not asked for");
            run.holds_no_key();
        }
    }

    /// BACKEND-38: a person who finds no known service on the list is told which file decided that.
    #[test]
    fn the_list_names_the_machine_level_file_where_it_names_the_gateways() {
        let file = bravebot_config::managed_file().display().to_string();
        let corp = r#"{"provider": {
            "corp": {"options": {"baseURL": "https://corp.example/v1"}},
            "other": {"options": {"baseURL": "https://other.example/v1"}}}}"#;

        let run = sign_in(
            "cli-auth-managed-list",
            Given {
                managed: Some(corp),
                answers: "\n",
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert!(run.asked.contains(&file), "{}", run.asked);
        let ids: Vec<String> = rows(&run.asked).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["corp", "other"], "{}", run.asked);

        let plain = sign_in(
            "cli-auth-plain-list",
            Given {
                answers: "\n",
                ..Given::default()
            },
        );
        assert!(
            plain.asked.contains("Services a key can be stored for:")
                && !plain.asked.contains(&file),
            "{}",
            plain.asked
        );
    }

    /// CLI-18: an entry is recorded for a key that is stored, so stopping at the key prompt with none
    /// stored leaves the settings as they were, or absent.
    #[test]
    fn stopping_at_the_key_with_none_stored_records_no_block() {
        for (how, settings) in [
            ("no settings file", None),
            ("a settings file", Some(r#"{"theme": "dark"}"#)),
        ] {
            let run = sign_in(
                "cli-auth-known-stopped-at-the-key",
                Given {
                    settings,
                    named: Some("openai"),
                    typed: None,
                    ..Given::default()
                },
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            assert_eq!(run.settings_text().as_deref(), settings, "{how}");
            assert!(
                !keys::file(&run.directory).exists(),
                "{how}: a key was stored"
            );
            assert!(run.out.is_empty(), "{how}: {}", run.out);
            assert!(!run.err.contains("provider"), "{how}: {}", run.err);
        }
    }

    /// LAYER-3: what the AWS CLI wrote about a failed sign-in is printed after the profile name, and
    /// a control character in it is drawn as its picture, a bidirectional control as its code point.
    #[test]
    fn the_aws_failure_a_sign_in_prints_is_drawn() {
        let said = drawn(&CredentialError::Refused {
            detail: "denied\u{1b}[31m\u{202e}red".into(),
        });
        assert!(said.contains("denied"), "{said:?}");
        assert!(
            !said.chars().any(|c| c == '\u{1b}' || c == '\u{202e}'),
            "{said:?}"
        );
        assert!(said.contains("U+202E"), "{said:?}");
    }

    /// CLI-18: a file of keys that cannot be read once the key is not typed is a failure, as it is
    /// everywhere else the file is read, and not a sign-in that ended well.
    #[test]
    fn a_file_of_keys_that_cannot_be_read_when_no_key_is_typed_ends_as_a_failure() {
        let spoil = |directory: &Path| {
            std::fs::write(keys::file(directory), "not a file of keys").expect("spoil the keys");
        };
        let run = sign_in(
            "cli-auth-known-keys-spoiled",
            Given {
                named: Some("openai"),
                typed: None,
                meanwhile: Some(&spoil),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Failed, "{}", run.err);
        assert!(
            run.err.contains("is not a file of keys bravebot wrote"),
            "{}",
            run.err
        );
        assert_eq!(run.settings_text(), None, "a block was recorded");
        assert_eq!(
            std::fs::read_to_string(keys::file(&run.directory)).expect("the keys"),
            "not a file of keys"
        );
    }

    /// LAYER-3: the path of the file of keys is named by a state directory a checkout may have chosen,
    /// so the refusal that names it and the line that says where a key went draw a control character
    /// as its picture and a bidirectional control as its code point.
    #[test]
    fn a_key_file_path_with_control_characters_is_drawn_where_it_is_named() {
        let odd = "odd\u{1b}[31m\u{202e}dir";
        let acts = |text: &str| text.chars().any(|c| c == '\u{1b}' || c == '\u{202e}');

        let refused = sign_in(
            odd,
            Given {
                named: Some("openai"),
                keys: Some("not a file of keys"),
                ..Given::default()
            },
        );
        assert_eq!(refused.ending, Ending::Failed, "{}", refused.err);
        assert!(refused.err.contains("odd"), "{:?}", refused.err);
        assert!(!acts(&refused.err), "{:?}", refused.err);
        assert!(refused.err.contains("U+202E"), "{:?}", refused.err);

        let stored = sign_in(
            odd,
            Given {
                named: Some("openai"),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(stored.ending, Ending::Done, "{}", stored.err);
        assert!(stored.out.contains("odd"), "{:?}", stored.out);
        assert!(!acts(&stored.out) && !acts(&stored.err), "{:?}", stored.out);
        assert!(stored.out.contains("U+202E"), "{:?}", stored.out);
    }

    /// LAYER-3: a key stored for a known service no block names is recorded without a key being
    /// typed. The file of keys is read again first, and where it can no longer be read the refusal
    /// names its path, which a state directory a checkout chose may fill with control characters.
    ///
    /// Rejects the second read's refusal naming the path as the file system spells it.
    #[test]
    fn the_path_named_when_a_kept_key_cannot_be_read_again_is_drawn() {
        let odd = "kept\u{1b}[31m\u{202e}dir";
        let spoil = |directory: &Path| {
            std::fs::write(keys::file(directory), "not a file of keys").expect("spoil the keys");
        };
        let run = sign_in(
            odd,
            Given {
                named: Some("openai"),
                typed: None,
                meanwhile: Some(&spoil),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Failed, "{}", run.err);
        assert!(run.err.contains("kept"), "{:?}", run.err);
        assert!(
            !run.err.chars().any(|c| c == '\u{1b}' || c == '\u{202e}'),
            "{:?}",
            run.err
        );
        assert!(run.err.contains("U+202E"), "{:?}", run.err);
    }

    /// LAYER-3: the ids the list of ways shows beside the gateway line come from the file of keys,
    /// which a state directory a checkout chose can fill with any text, so each is drawn.
    ///
    /// Rejects joining the ids as they are stored.
    #[test]
    fn the_ids_a_stored_key_is_held_for_are_drawn_on_the_list_of_ways() {
        let mut stored = Keys::default();
        stored.insert(
            "odd\u{1b}[31m\u{202e}id",
            Secret::new("placeholder-gateway-key"),
        );
        stored.insert("plain", Secret::new("placeholder-gateway-key"));

        let said = gateways_held(Ok(stored)).expect("a line for the keys held");

        assert!(said.contains("plain"), "{said:?}");
        assert!(said.contains("odd"), "{said:?}");
        assert!(
            !said.chars().any(|c| c == '\u{1b}' || c == '\u{202e}'),
            "{said:?}"
        );
        assert!(said.contains("U+202E"), "{said:?}");
    }

    /// LAYER-3: the name a row is reported under and the words of its standing hold a gateway id,
    /// an AWS profile, a configuration problem and a path, each of which a checkout can choose, so
    /// `status` and the list draw them.
    ///
    /// Rejects a row worded from any of those as it was read.
    #[test]
    fn a_row_is_worded_with_what_a_checkout_chose_drawn() {
        use bravebot_agent::accounts::{Row, Standing as Of, Way as For, Why};
        let odd = "odd\u{1b}[31m\u{202e}name";
        let acts = |text: &str| text.chars().any(|c| c == '\u{1b}' || c == '\u{202e}');
        let row = |way, standing| Row {
            way,
            standing,
            stored: false,
        };
        let rows = [
            row(
                For::Gateway { id: odd.into() },
                Of::NotSignedIn(Why::GatewayAbsent),
            ),
            row(
                For::Gateway { id: odd.into() },
                Of::NotSignedIn(Why::GatewayNoneStored),
            ),
            row(
                For::Gateway { id: odd.into() },
                Of::NotSignedIn(Why::GatewayUnrecorded),
            ),
            row(
                For::Bedrock {
                    profile: Some(odd.into()),
                },
                Of::NotSignedIn(Why::BedrockLapsed),
            ),
            row(
                For::Gateway { id: "work".into() },
                Of::Misconfigured(ConfigError::InvalidEndpoint { value: odd.into() }),
            ),
            row(
                For::Brave,
                Of::NotSignedIn(Why::BraveUnreadable {
                    path: PathBuf::from(odd),
                }),
            ),
        ];
        for row in rows {
            let described = format!("{row:?}");
            let (name, standing) = worded(row);
            let said = format!("{name}: {}", standing.said());
            assert!(said.contains("odd"), "{described}: {said:?}");
            assert!(!acts(&said), "{described}: {said:?}");
            assert!(said.contains("U+202E"), "{described}: {said:?}");
        }
    }

    /// A key read from the file a block's `options.keyFile` names is said as that, and a file that
    /// gives no key is said with the reason and the remedy and with neither the path nor any text of
    /// the file. Storing a key is named, since a stored key is read before the file. The regressions
    /// it rejects are saying a key from a file in the words of a variable or of nothing, and wording
    /// the row from anything the file held.
    #[test]
    fn a_key_file_is_said_as_the_source_and_a_file_that_gives_no_key_is_said_with_its_reason() {
        use bravebot_agent::accounts::{Held as Has, Row, Standing as Of, Way as For, Why};
        use bravebot_config::provider::KeyFileFault;
        let row = |standing| Row {
            way: For::Gateway { id: "work".into() },
            standing,
            stored: false,
        };
        let (_, from_file) = worded(row(Of::SignedIn(Has::KeyFromFile)));
        let (_, from_variable) = worded(row(Of::SignedIn(Has::KeyFromEnvironment)));
        assert!(
            from_file.said().contains("options.keyFile"),
            "{}",
            from_file.said()
        );
        assert_ne!(from_file.said(), from_variable.said());

        let mut sentences = Vec::new();
        for fault in [
            KeyFileFault::NotAbsolute,
            KeyFileFault::Unreadable,
            KeyFileFault::TooLarge,
            KeyFileFault::Empty,
            KeyFileFault::NotAKey,
        ] {
            let (_, said) = worded(row(Of::NotSignedIn(Why::GatewayKeyFileUnusable(fault))));
            let said = said.said();
            assert!(said.contains("options.keyFile"), "{said}");
            assert!(said.contains("auth login gateway work"), "{said}");
            assert!(
                !sentences.contains(&said),
                "two faults share a sentence: {said}"
            );
            sentences.push(said);
        }
    }

    /// CLI-18: a settings file under the size bravebot reads can be taken past it by the entry, which
    /// is found before the key is asked for.
    #[test]
    fn a_file_the_entry_would_take_past_the_size_bravebot_reads_is_refused_before_the_key() {
        // The reader takes no file past 64 KiB, and the entry is written with the file's own
        // content re-indented, so this one is under the limit and the result is not.
        let limit = 64 * 1024;
        let settings = format!(r#"{{"pad": "{}"}}"#, "x".repeat(limit - 20));
        assert!(settings.len() < limit, "the file is already past the limit");
        let run = sign_in(
            "cli-auth-known-takes-the-file-past-the-limit",
            Given {
                settings: Some(&settings),
                named: Some("openai"),
                typed: Some(A_TYPED_KEY),
                ..Given::default()
            },
        );
        assert_eq!(run.ending, Ending::Failed, "{}", run.err);
        assert_eq!(run.key_question, None, "the key was asked for");
        assert!(!keys::file(&run.directory).exists(), "a key was stored");
        assert_eq!(run.settings_text().as_deref(), Some(settings.as_str()));
        assert!(run.err.contains("past what bravebot reads"), "{}", run.err);
    }

    /// CLI-18 and CLI-23's Google sign-in: what the Google way is given besides the project typed.
    #[derive(Default)]
    struct GoogleGiven<'a> {
        /// The person's own settings file, which the configuration is read from too.
        settings: Option<&'a str>,
        /// The machine-level file.
        managed: Option<&'a str>,
        /// What is typed to the project question, a line each.
        answers: &'a str,
        /// Variables the process has exported.
        exported: &'a [(&'a str, &'a str)],
        /// Stdin or stderr is not a terminal.
        no_terminal: bool,
        /// No Google Cloud CLI is on the usable part of `PATH`.
        not_installed: bool,
        incognito: bool,
        /// Text another program writes to the settings file while the login runs.
        during_login: Option<&'a str>,
    }

    /// What the stand-in for the Google Cloud CLI does when the sign-in starts it.
    enum Login {
        /// Writes these lines and ends with a token given from then on.
        Signs(&'static [&'static str]),
        /// A token was given before any login, so no browser is opened.
        HadAToken,
        /// Writes these lines and ends without a token.
        Fails(&'static [&'static str]),
    }

    /// What a run of the Google sign-in said and left behind.
    struct GoogleRun {
        ending: Ending,
        out: String,
        err: String,
        asked: String,
        /// How many times the stand-in was started.
        started: usize,
        /// Whether the settings file existed when the stand-in was started.
        settings_before_login: Option<bool>,
        directory: PathBuf,
        _scratch: Scratch,
    }

    impl GoogleRun {
        fn settings_text(&self) -> Option<String> {
            std::fs::read_to_string(bravebot_config::user_settings_file(&self.directory)).ok()
        }
    }

    /// Run the whole Google sign-in with no terminal and a stand-in for the Google Cloud CLI: the
    /// project, the login and the block that names the project.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the fixture is built at the call and read here"
    )]
    fn google_in(name: &str, given: GoogleGiven<'_>, login: &Login) -> GoogleRun {
        let scratch = Scratch::new(name);
        let directory = scratch.0.join("state");
        std::fs::create_dir_all(&directory).expect("a state directory");
        if let Some(text) = given.settings {
            std::fs::write(bravebot_config::user_settings_file(&directory), text)
                .expect("settings");
        }
        let managed = match given.managed {
            Some(text) => {
                let file = scratch.0.join("managed.json");
                std::fs::write(&file, text).expect("a machine-level file");
                Managed::at(&file)
            }
            None => Managed::default(),
        };
        let exported = |name: &str| {
            given
                .exported
                .iter()
                .find(|(exported, _)| *exported == name)
                .map(|(_, value)| value.to_string())
        };
        let providers = bravebot_config::gateways(
            &Settings::parse(given.settings.unwrap_or("")),
            &managed,
            &exported,
        );
        let task = GoogleTask {
            incognito: given.incognito,
            providers: &providers,
            managed: &managed,
            terminal: !given.no_terminal,
            installed: !given.not_installed,
            own: OwnFile::Nothing,
            directory: Some(&directory),
            lookup: &exported,
        };
        let (mut out, mut err, mut asked) = (Vec::new(), Vec::new(), Vec::new());
        let mut started = 0;
        let mut settings_before_login = None;
        let ending = sign_in_google(
            &task,
            || Prompting::new(given.answers.as_bytes(), &mut asked),
            |say| {
                started += 1;
                settings_before_login =
                    Some(bravebot_config::user_settings_file(&directory).exists());
                if let Some(text) = given.during_login {
                    std::fs::write(bravebot_config::user_settings_file(&directory), text)
                        .expect("an edit during the login");
                }
                match login {
                    Login::Signs(lines) => {
                        lines.iter().for_each(|line| say((*line).to_string()));
                        Ok(Signed::Now)
                    }
                    Login::HadAToken => Ok(Signed::Already),
                    Login::Fails(lines) => {
                        lines.iter().for_each(|line| say((*line).to_string()));
                        Err(GcloudError::Refused {
                            detail: "placeholder-gcloud-detail".to_string(),
                        })
                    }
                }
            },
            &mut out,
            &mut err,
        );
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8");
        GoogleRun {
            ending,
            out: text(out),
            err: text(err),
            asked: text(asked),
            started,
            settings_before_login,
            directory: directory.clone(),
            _scratch: scratch,
        }
    }

    const A_PROJECT: &str = "example-project-1";

    /// A configuration whose `google-vertex` block names a project and no key.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_project_config() -> Config {
        let mut config = Config::from_lookup(|name| match name {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-east-1".into()),
            _ => None,
        })
        .expect("a configuration");
        config.providers = Settings::parse(&format!(
            r#"{{"provider": {{"google-vertex": {{"options": {{"project": "{A_PROJECT}"}}}}}}}}"#
        ))
        .providers()
        .to_vec();
        config
    }

    /// The Google way is listed by its number and its word, and its line names Google and Gemini and
    /// says the Google Cloud CLI signs in. The list is asked with nothing held injected, so the line
    /// says nothing is held; what the CLI's answer makes `google_held` say is checked below from the
    /// row each answer gives, and CLI-18 says the real list asks the CLI for a token.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn the_google_way_is_listed_by_number_and_word_and_names_gemini_and_the_cli() {
        let (said, _) = asked("\n", &nothing_held);
        let number = Way::ALL
            .iter()
            .position(|way| *way == Way::Google)
            .expect("listed")
            + 1;
        let line = said
            .lines()
            .find(|line| line.starts_with(&format!("  {number}. google")))
            .unwrap_or_else(|| panic!("google is not listed by its number and word: {said}"));
        for word in ["Google", "Gemini", "Google Cloud CLI"] {
            assert!(line.contains(word), "{word} is not on the line: {line}");
        }
        assert!(!line.contains("signed in)"), "{line}");
        assert_eq!(
            google_held(accounts::google_cloud(
                &Ok(a_project_config()),
                |_| None,
                || { accounts::GoogleAsked::Answered(Ok(())) }
            )),
            Some("signed in".to_string()),
            "a project the CLI signs in, with a token, is held"
        );
        for (how, asked) in [
            (
                "lapsed",
                accounts::GoogleAsked::Answered(Err(GcloudError::Refused {
                    detail: String::new(),
                })),
            ),
            (
                "missing",
                accounts::GoogleAsked::Answered(Err(GcloudError::NotInstalled)),
            ),
            ("hanging", accounts::GoogleAsked::TimedOut),
        ] {
            assert_eq!(
                google_held(accounts::google_cloud(
                    &Ok(a_project_config()),
                    |_| None,
                    || asked
                )),
                None,
                "{how} is held"
            );
        }
        assert_eq!(
            google_held(accounts::google_cloud(
                &Err(ConfigError::Missing("a variable")),
                |_| None,
                || panic!("no project is named, so the CLI is not asked")
            )),
            None
        );
        for answer in [
            format!("{number}\n"),
            "google\n".to_string(),
            "GOOGLE\n".to_string(),
        ] {
            let (said, picked) = asked(&answer, &nothing_held);
            assert_eq!(
                picked.map(|picked| picked.map(|(way, _)| way)),
                Ok(Some(Way::Google)),
                "{answer:?}: {said}"
            );
        }
    }

    /// CLI-18 and BACKEND-65: the sign-in records `provider.google-vertex` with the project and
    /// `global`, and no `env`, `apiKey`, `keyFile` or `baseURL`, once the login has ended. Read
    /// back as a session reads it, the block takes the Google Cloud CLI's token and a key stored for
    /// the id is not what authenticates it. The login is started after the project is asked for
    /// and before the file is written.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_google_sign_in_records_the_project_block_after_the_login_and_keeps_no_key() {
        let run = google_in(
            "cli-auth-google-records",
            GoogleGiven {
                answers: &format!("{A_PROJECT}\n"),
                settings: Some(r#"{"model": "opus"}"#),
                ..GoogleGiven::default()
            },
            &Login::Signs(&["Go to the following link in your browser:"]),
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert_eq!(run.started, 1);
        assert_eq!(
            run.settings_before_login,
            Some(true),
            "the settings file was there before the login"
        );
        assert!(
            run.asked.contains(t!(auth_google_project_question)),
            "{}",
            run.asked
        );
        assert!(run.out.contains("Go to the following link"), "{}", run.out);
        let written = run.settings_text().expect("the settings file");
        let value: serde_json::Value = serde_json::from_str(&written).expect("json");
        assert_eq!(
            value,
            serde_json::json!({
                "model": "opus",
                "provider": {"google-vertex": {
                    "options": {"project": A_PROJECT, "location": "global"}
                }}
            }),
            "{written}"
        );
        assert!(!keys::file(&run.directory).exists(), "a key was stored");
        let read = Settings::parse(&written).providers().to_vec();
        assert_eq!(read.len(), 1, "{written}");
        assert_eq!(read[0].host(), "aiplatform.googleapis.com");
        assert!(
            read[0].needs_google_cloud_token(|_| None),
            "a session would not ask the Google Cloud CLI for a token"
        );
        assert!(
            run.out.contains(A_PROJECT) && run.out.contains("settings.json"),
            "{}",
            run.out
        );
    }

    /// CLI-18: the login is asked for once, before the settings file exists, so a sign-in that
    /// ends without a token has recorded nothing. The login's own failure text is not quoted, and
    /// the command exits with the failure status.
    #[test]
    fn a_failed_google_sign_in_records_nothing_and_quotes_nothing_the_cli_wrote() {
        let run = google_in(
            "cli-auth-google-fails",
            GoogleGiven {
                answers: &format!("{A_PROJECT}\n"),
                ..GoogleGiven::default()
            },
            &Login::Fails(&["ERROR: cancelled"]),
        );
        assert_eq!(run.ending, Ending::Failed, "{}", run.err);
        assert_eq!(run.started, 1);
        assert_eq!(run.settings_before_login, Some(false));
        assert_eq!(run.settings_text(), None, "settings were written");
        assert!(!keys::file(&run.directory).exists());
        assert!(run.err.contains("did not complete"), "{}", run.err);
        for stream in [&run.err, &run.asked] {
            assert!(!stream.contains("placeholder-gcloud-detail"), "{stream}");
        }
    }

    /// BACKEND-9 and LAYER-3: each line the Google Cloud CLI writes is shown as it arrives with
    /// its control characters drawn, so what it wrote cannot move the cursor or forge the lines
    /// around it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn each_line_the_google_cli_writes_is_shown_with_its_control_characters_drawn() {
        let run = google_in(
            "cli-auth-google-lines",
            GoogleGiven {
                answers: &format!("{A_PROJECT}\n"),
                ..GoogleGiven::default()
            },
            &Login::Signs(&[
                "first https://accounts.example.invalid/\u{1b}[2J",
                "second\u{7}line",
            ]),
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert!(
            run.out.contains("first https://accounts.example.invalid/"),
            "{}",
            run.out
        );
        assert!(run.out.contains("second"), "{}", run.out);
        assert!(
            !run.out.contains('\u{1b}') && !run.out.contains('\u{7}'),
            "{:?}",
            run.out
        );
        assert!(
            run.out.find("first").expect("first") < run.out.find("second").expect("second"),
            "{}",
            run.out
        );
    }

    /// CLI-18 and BACKEND-49: a project the endpoint cannot be built from is refused with the
    /// argument status before the Google Cloud CLI starts and before anything is written, by the
    /// rule the endpoint is built under, and the value is not repeated. Nothing typed starts nothing.
    #[test]
    fn a_project_an_endpoint_cannot_be_built_from_is_refused_before_the_cli_starts() {
        for project in [
            "a/b",
            "-project",
            "my project",
            "p@q",
            "p?x",
            "p#x",
            "p\u{e9}",
        ] {
            let run = google_in(
                "cli-auth-google-bad-project",
                GoogleGiven {
                    answers: &format!("{project}\n"),
                    ..GoogleGiven::default()
                },
                &Login::Signs(&[]),
            );
            assert_eq!(run.ending, Ending::Argument, "{project:?}: {}", run.err);
            assert_eq!(run.started, 0, "{project:?}: the CLI was started");
            assert_eq!(
                run.settings_text(),
                None,
                "{project:?}: settings were written"
            );
            assert!(
                !run.err.contains(project),
                "{project:?} was repeated: {}",
                run.err
            );
        }
        let run = google_in(
            "cli-auth-google-no-project",
            GoogleGiven {
                answers: "\n",
                ..GoogleGiven::default()
            },
            &Login::Signs(&[]),
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert_eq!(run.started, 0);
        assert_eq!(run.settings_text(), None);
        let run = google_in(
            "cli-auth-google-input-ends",
            GoogleGiven::default(),
            &Login::Signs(&[]),
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert_eq!(run.started, 0);
    }

    /// CLI-18: every check that needs no answer refuses before the project is asked for and before
    /// the Google Cloud CLI starts: no terminal and an incognito session with their own statuses,
    /// a missing Google Cloud CLI naming how to get it, and a machine-level file that names
    /// gateways and none of them google-vertex.
    #[test]
    fn the_google_sign_in_refuses_before_asking_or_starting_anything() {
        let managed = r#"{"provider": {"work": {"options": {"baseURL": "https://gateway.work.example/v1"}}}}"#;
        for (how, given, ending, said) in [
            (
                "no terminal",
                GoogleGiven {
                    no_terminal: true,
                    ..GoogleGiven::default()
                },
                Ending::Argument,
                "needs a terminal",
            ),
            (
                "incognito",
                GoogleGiven {
                    incognito: true,
                    ..GoogleGiven::default()
                },
                Ending::Failed,
                "incognito",
            ),
            (
                "no gcloud",
                GoogleGiven {
                    not_installed: true,
                    ..GoogleGiven::default()
                },
                Ending::Failed,
                "cloud.google.com/sdk/docs/install",
            ),
            (
                "managed gateways",
                GoogleGiven {
                    managed: Some(managed),
                    ..GoogleGiven::default()
                },
                Ending::Configuration,
                "every user of this machine",
            ),
        ] {
            let run = google_in(
                "cli-auth-google-refused",
                GoogleGiven {
                    answers: &format!("{A_PROJECT}\n"),
                    ..given
                },
                &Login::Signs(&[]),
            );
            assert_eq!(run.ending, ending, "{how}: {}", run.err);
            assert!(run.err.contains(said), "{how}: {}", run.err);
            assert_eq!(run.started, 0, "{how}: the CLI was started");
            assert!(
                run.asked.is_empty(),
                "{how}: a question was put: {}",
                run.asked
            );
            assert_eq!(run.settings_text(), None, "{how}: settings were written");
        }
    }

    /// CLI-18: a token the Google Cloud CLI already gives is no reason to open a browser, and the
    /// command says so, still asks for the project and records the block.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_google_cli_that_already_gives_a_token_opens_no_browser_and_still_records() {
        let run = google_in(
            "cli-auth-google-already",
            GoogleGiven {
                answers: &format!("{A_PROJECT}\n"),
                ..GoogleGiven::default()
            },
            &Login::HadAToken,
        );
        assert_eq!(run.ending, Ending::Done, "{}", run.err);
        assert!(run.out.contains("no browser was opened"), "{}", run.out);
        assert!(run.settings_text().expect("recorded").contains(A_PROJECT));
    }

    /// CLI-18 and BACKEND-74: a block naming google-vertex is the person's. Where nothing resolves a
    /// key and the block states no `authorization` or `x-goog-api-key` header, so that a session sends
    /// the Google Cloud CLI's token, the command says so, whatever project or location the block
    /// names and whether a block or `GOOGLE_CLOUD_PROJECT` names it. A block naming a key that
    /// resolves, a key exported for the environment's route, and a block whose `baseURL` is another
    /// host are left as they are and said to be left. The Google Cloud CLI is still signed in and
    /// nothing is written. The regression it rejects is wording the result from the project typed,
    /// which reads the same project at another location as recorded and another project as left.
    #[test]
    fn a_google_vertex_block_already_there_is_left_as_it_is() {
        let same = format!(
            r#"{{"provider": {{"google-vertex": {{"options": {{"project": "{A_PROJECT}"}}}}}}}}"#
        );
        let other =
            r#"{"provider": {"google-vertex": {"options": {"project": "another-project"}}}}"#;
        let elsewhere = format!(
            r#"{{"provider": {{"google-vertex": {{"options": {{"project": "{A_PROJECT}", "location": "us-east5"}}}}}}}}"#
        );
        let keyed = format!(
            r#"{{"provider": {{"google-vertex": {{"env": ["A_VERTEX_KEY"], "options": {{"project": "{A_PROJECT}"}}}}}}}}"#
        );
        let proxied = format!(
            r#"{{"provider": {{"google-vertex": {{"options": {{"project": "{A_PROJECT}", "baseURL": "https://gateway.work.example/v1"}}}}}}}}"#
        );
        for (how, settings, exported, takes_the_token) in [
            ("a project", same.as_str(), &[][..], true),
            ("another project", other, &[][..], true),
            (
                "a project at another location",
                elsewhere.as_str(),
                &[][..],
                true,
            ),
            (
                "a key variable that is not set",
                keyed.as_str(),
                &[][..],
                true,
            ),
            (
                "a key a variable gives",
                keyed.as_str(),
                &[("A_VERTEX_KEY", AN_EXPORTED_KEY)][..],
                false,
            ),
            (
                "a host that is not Google's",
                proxied.as_str(),
                &[][..],
                false,
            ),
            (
                "the environment naming a project",
                "{}",
                &[("GOOGLE_CLOUD_PROJECT", A_PROJECT)][..],
                true,
            ),
            (
                "the environment naming a project and a key",
                "{}",
                &[
                    ("GOOGLE_CLOUD_PROJECT", A_PROJECT),
                    ("GOOGLE_API_KEY", AN_EXPORTED_KEY),
                ][..],
                false,
            ),
        ] {
            let run = google_in(
                "cli-auth-google-existing",
                GoogleGiven {
                    settings: Some(settings),
                    exported,
                    ..GoogleGiven::default()
                },
                &Login::Signs(&[]),
            );
            let (said, not_said) = if takes_the_token {
                (t!(auth_google_already_recorded), t!(auth_google_left))
            } else {
                (t!(auth_google_left), t!(auth_google_already_recorded))
            };
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            assert_eq!(run.started, 1, "{how}");
            assert!(run.out.contains(said), "{how}: {}", run.out);
            assert!(!run.out.contains(not_said), "{how}: {}", run.out);
            assert_eq!(
                run.settings_text().as_deref(),
                Some(settings),
                "{how}: the settings were written"
            );
        }
    }

    /// CLI-18 and BACKEND-74: where a block or the environment already configures google-vertex, no
    /// project is asked for, so what is typed there is never read: the command goes to the login with
    /// the input empty, and a line that is not a project id is not refused. The regression it rejects
    /// is asking for the project anyway, which ends the command without signing in on nothing
    /// typed and refuses an answer that would not have been used.
    #[test]
    fn a_google_vertex_configuration_already_there_is_signed_in_with_no_project_asked() {
        let block = format!(
            r#"{{"provider": {{"google-vertex": {{"options": {{"project": "{A_PROJECT}"}}}}}}}}"#
        );
        for (how, settings, exported, answers) in [
            ("a block and nothing typed", block.as_str(), &[][..], ""),
            (
                "a block and an answer that is no project",
                block.as_str(),
                &[][..],
                "a/b\n",
            ),
            (
                "the environment and nothing typed",
                "{}",
                &[("GOOGLE_CLOUD_PROJECT", A_PROJECT)][..],
                "",
            ),
        ] {
            let run = google_in(
                "cli-auth-google-no-question",
                GoogleGiven {
                    answers,
                    settings: Some(settings),
                    exported,
                    ..GoogleGiven::default()
                },
                &Login::Signs(&[]),
            );
            assert_eq!(run.ending, Ending::Done, "{how}: {}", run.err);
            assert!(
                run.asked.is_empty(),
                "{how}: a question was put: {}",
                run.asked
            );
            assert_eq!(run.started, 1, "{how}: the login did not run");
            assert!(
                run.out.contains(t!(auth_google_signed_in)),
                "{how}: {}",
                run.out
            );
            assert!(run.err.is_empty(), "{how}: {}", run.err);
        }
    }

    /// CLI-18: a settings file the block cannot be added to is found before the Google Cloud CLI
    /// starts, so nobody signs in in a browser to be told the project cannot be recorded. A file that
    /// holds a settings document and cannot be written afterwards is said with the entry to add.
    #[test]
    fn a_settings_file_that_cannot_take_the_block_is_found_before_the_cli_starts() {
        for (how, settings) in [
            ("not a document", "[1, 2]"),
            (
                "an entry that configures nothing",
                r#"{"provider": {"google-vertex": 5}}"#,
            ),
        ] {
            let run = google_in(
                "cli-auth-google-unrecordable",
                GoogleGiven {
                    answers: &format!("{A_PROJECT}\n"),
                    settings: Some(settings),
                    ..GoogleGiven::default()
                },
                &Login::Signs(&[]),
            );
            assert_eq!(run.ending, Ending::Failed, "{how}: {}", run.err);
            assert_eq!(run.started, 0, "{how}: the CLI was started");
            assert_eq!(run.settings_text().as_deref(), Some(settings), "{how}");
        }
    }

    /// BACKEND-74: the settings file is kept as it was read before the login. An edit made while the
    /// browser sign-in runs is refused at the write, the file keeps what the other program wrote, and
    /// the command says it could not record the block. The regression it rejects: a write that reads
    /// the file again after the login, which merges the block into what was written meanwhile.
    #[test]
    fn a_settings_file_edited_while_the_google_login_runs_is_refused_and_left_as_written() {
        let edited = r#"{"model": "another-model"}"#;
        let run = google_in(
            "cli-auth-google-edited-meanwhile",
            GoogleGiven {
                answers: &format!("{A_PROJECT}\n"),
                settings: Some(r#"{"model": "opus"}"#),
                during_login: Some(edited),
                ..GoogleGiven::default()
            },
            &Login::Signs(&[]),
        );
        assert_eq!(run.ending, Ending::Failed, "{}", run.err);
        assert_eq!(run.started, 1);
        assert_eq!(run.settings_text().as_deref(), Some(edited));
        assert!(
            run.err.contains(&*t!(
                auth_bedrock_settings_changed,
                file = shown(&bravebot_config::user_settings_file(&run.directory))
            )),
            "{}",
            run.err
        );
    }

    /// A directory of its own under the target directory, removed when the test ends.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/test-scratch")
                .join(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create scratch");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// CLI-18: what `logout google` says and does in a state directory. It takes out the block
    /// sign-in recorded and says the Google Cloud CLI's own sign-in is untouched and how it is ended,
    /// says so where there is nothing to take out, and leaves a block that is not as sign-in writes it,
    /// or one a stored key is sent to, saying that it did. The regression it rejects is a logout that
    /// removes any `google-vertex` block, or that says nothing about what the CLI keeps.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn logging_out_of_google_removes_the_recorded_block_and_says_the_cli_sign_in_stays() {
        let recorded = r#"{"model": "opus", "provider": {"google-vertex": {"options": {"project": "example-project-1", "location": "global"}}}}"#;
        let persons = r#"{"provider": {"google-vertex": {"env": ["A_VERTEX_KEY"], "options": {"project": "example-project-1"}}}}"#;
        let logout = |name: &str, settings: Option<&str>, keys: bool| {
            let scratch = Scratch::new(name);
            let directory = scratch.0.join("state");
            std::fs::create_dir_all(&directory).expect("a state directory");
            let file = bravebot_config::user_settings_file(&directory);
            if let Some(text) = settings {
                std::fs::write(&file, text).expect("settings");
            }
            if keys {
                write_keys(&directory, &placeholder_keys(&["google-vertex"])).expect("keys");
            }
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let ending = forget_google(Some(&directory), &mut out, &mut err);
            let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8");
            (
                ending,
                text(out),
                text(err),
                std::fs::read_to_string(&file).ok(),
            )
        };

        let (ending, out, err, left) = logout("cli-auth-google-logout", Some(recorded), false);
        assert_eq!(ending, Ending::Done, "{err}");
        assert!(
            out.contains("no longer names a google-vertex project"),
            "{out}"
        );
        assert!(
            out.contains("gcloud auth application-default revoke"),
            "{out}"
        );
        let value: serde_json::Value =
            serde_json::from_str(&left.expect("the settings file")).expect("json");
        assert_eq!(value, serde_json::json!({"model": "opus", "provider": {}}));

        let (ending, out, _, left) = logout("cli-auth-google-logout-none", None, false);
        assert_eq!(ending, Ending::Done);
        assert!(out.contains("nothing was removed"), "{out}");
        assert!(out.contains("revoke"), "{out}");
        assert_eq!(left, None, "a settings file was made");

        let (ending, out, _, left) = logout("cli-auth-google-logout-persons", Some(persons), false);
        assert_eq!(ending, Ending::Done);
        assert!(out.contains("was left as it is"), "{out}");
        assert_eq!(left.as_deref(), Some(persons));

        let (ending, out, _, left) = logout("cli-auth-google-logout-key", Some(recorded), true);
        assert_eq!(ending, Ending::Done);
        assert!(out.contains("a key is stored"), "{out}");
        assert_eq!(left.as_deref(), Some(recorded));

        let (ending, out, err, _) = logout("cli-auth-google-logout-spoilt", Some("[1]"), false);
        assert_eq!(ending, Ending::Failed, "{out}{err}");
        assert!(out.is_empty(), "{out}");

        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(forget_google(None, &mut out, &mut err), Ending::Done);
        assert!(
            String::from_utf8(out)
                .expect("utf-8")
                .contains("nothing was removed")
        );
    }

    /// CLI-18: the question that ends the Google Cloud CLI's own sign-in. Only a yes runs the revoke,
    /// so the end of the input, an empty line and any other word leave credentials that every program
    /// on the machine reads in place; nothing is asked where nobody can answer; and a failed revoke
    /// says so in fixed words without what the CLI wrote. The regression it rejects is a logout that
    /// revokes without a yes, or that reads the end of the input as one.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_cli_sign_in_is_ended_only_on_a_yes_typed_at_a_terminal() {
        let run = |askable: bool, typed: &str, revoke: Result<(), GcloudError>| {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let mut asked = Vec::new();
            let mut revoked = 0;
            let ending = revoke_google(
                askable,
                || Prompting::new(std::io::Cursor::new(typed.as_bytes().to_vec()), &mut asked),
                || {
                    revoked += 1;
                    revoke
                },
                &mut out,
                &mut err,
            );
            let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8");
            (
                ending,
                text(out),
                text(err),
                String::from_utf8(asked).expect("utf-8"),
                revoked,
            )
        };

        let (ending, out, err, asked, revoked) = run(true, "y\n", Ok(()));
        assert_eq!(ending, Ending::Done, "{err}");
        assert_eq!(revoked, 1);
        assert!(
            asked.contains("End the Google Cloud CLI's sign-in"),
            "{asked}"
        );
        assert!(out.contains("were revoked"), "{out}");

        for typed in ["", "\n", "n\n", "maybe\n"] {
            let (ending, out, _, asked, revoked) = run(true, typed, Ok(()));
            assert_eq!(ending, Ending::Done, "{typed:?}");
            assert_eq!(revoked, 0, "{typed:?} revoked the sign-in");
            assert!(
                asked.contains("End the Google Cloud CLI's sign-in"),
                "{typed:?}"
            );
            assert!(out.contains("left in place"), "{typed:?}: {out}");
        }

        let (ending, out, err, asked, revoked) = run(false, "y\n", Ok(()));
        assert_eq!(ending, Ending::Done);
        assert_eq!(
            (revoked, out.as_str(), err.as_str(), asked.as_str()),
            (0, "", "", "")
        );

        let (ending, out, err, _, revoked) = run(
            true,
            "y\n",
            Err(GcloudError::Refused {
                detail: "placeholder-cli-detail".to_string(),
            }),
        );
        assert_eq!(ending, Ending::Failed);
        assert_eq!(revoked, 1);
        assert!(err.contains("did not complete"), "{err}");
        assert!(
            !format!("{out}{err}").contains("placeholder-cli-detail"),
            "{out}{err}"
        );
    }

    /// CLI-23: each standing of the Google Cloud CLI's sign-in is one fixed sentence on a line named
    /// `google`, that names `bravebot auth login google` where signing in is the remedy and carries
    /// nothing the CLI wrote. The regression it rejects is a line that quotes the CLI's refusal, which
    /// can name an account, a path or hold a token.
    #[test]
    fn a_google_line_is_a_fixed_sentence_naming_the_remedy_and_nothing_the_cli_wrote() {
        use bravebot_agent::accounts::{Held as Has, Row, Standing as Of, Way as For, Why};
        let said = |standing| {
            let (name, standing) = worded(Row {
                way: For::GoogleCloud,
                standing,
                stored: false,
            });
            format!("{name}: {}", standing.said())
        };
        let good = said(Of::SignedIn(Has::GoogleCloudToken));
        let lapsed = said(Of::NotSignedIn(Why::GoogleCloudLapsed));
        let no_project = said(Of::NotSignedIn(Why::GoogleCloudNoProject));
        let no_cli = said(Of::Unusable(Why::GoogleCloudNoCli));
        let timed_out = said(Of::Unusable(Why::GoogleCloudTimedOut));
        assert!(good.starts_with("google: signed in: "), "{good}");
        assert!(lapsed.starts_with("google: not signed in: "), "{lapsed}");
        assert!(
            no_project.starts_with("google: not signed in: "),
            "{no_project}"
        );
        assert!(no_cli.starts_with("google: unusable: "), "{no_cli}");
        assert!(timed_out.starts_with("google: unusable: "), "{timed_out}");
        for remedy in [&lapsed, &no_project] {
            assert!(remedy.contains("bravebot auth login google"), "{remedy}");
        }
        for line in [&good, &no_cli, &timed_out] {
            assert!(!line.contains("auth login"), "{line}");
        }
        assert!(no_cli.contains("gcloud"), "{no_cli}");
        let mut all = [good, lapsed, no_project, no_cli, timed_out];
        all.sort();
        let mut distinct = all.to_vec();
        distinct.dedup();
        assert_eq!(distinct.len(), all.len(), "two standings share a sentence");
    }

    /// CLI-18 and STATE-1: the keys are written where the configuration reads them, readable by this
    /// account alone, with no temporary left beside them, and forgetting the last one removes the file.
    #[test]
    fn stored_keys_are_written_private_and_read_back() {
        let scratch = Scratch::new("cli-auth-gateway-keys");
        let directory = scratch.0.join("state");

        write_keys(&directory, &placeholder_keys(&["work"])).expect("stored");
        let read = Keys::read(&directory).expect("a file of keys");
        assert_eq!(
            read.get("work").map(bravebot_config::Secret::expose),
            Some("placeholder-gateway-key")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(keys::file(&directory))
                .expect("the file")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{mode:o}");
        }
        let left: Vec<_> = std::fs::read_dir(&directory)
            .expect("the directory")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(left, [keys::FILE], "a temporary was left beside the keys");

        write_keys(&directory, &Keys::default()).expect("forgotten");
        assert!(!keys::file(&directory).exists(), "an empty file was left");
        write_keys(&directory, &Keys::default()).expect("nothing to remove is not a failure");
    }

    fn line(standing: Standing) -> Line {
        ("way".to_string(), standing)
    }

    /// CLI-23: a way named has to be usable throughout, and with none named one usable sign-in is
    /// enough. A configuration that could not be read is its own ending, but only where nothing
    /// asked about is usable.
    #[test]
    fn the_verdict_asks_all_of_a_named_way_and_any_of_the_rest() {
        let good = || line(Standing::SignedIn("good".into()));
        let absent = || line(Standing::NotSignedIn("absent".into()));
        let unusable = || line(Standing::Unusable("broken".into()));
        let misconfigured = || line(Standing::Misconfigured("unreadable".into()));

        assert_eq!(verdict(&[good(), absent()], false), Ending::Done);
        assert_eq!(verdict(&[good(), absent()], true), Ending::Failed);
        assert_eq!(verdict(&[good(), good()], true), Ending::Done);
        assert_eq!(verdict(&[absent(), unusable()], false), Ending::Failed);
        assert_eq!(verdict(&[], false), Ending::Failed);
        assert_eq!(
            verdict(&[absent(), misconfigured()], false),
            Ending::Configuration
        );
        assert_eq!(verdict(&[good(), misconfigured()], false), Ending::Done);
        assert_eq!(
            verdict(&[good(), misconfigured()], true),
            Ending::Configuration
        );
    }

    /// How one AWS account's line stands where its session answers `session`.
    fn bedrock_standing(session: Result<(), CredentialError>) -> Standing {
        let answer = std::cell::RefCell::new(Some(session));
        let mut lines = bedrock_standings(Ok(two_accounts("work", Some("work"))), None, |_| {
            answer.borrow_mut().take().expect("asked once")
        });
        assert_eq!(lines.len(), 1);
        lines.remove(0).1
    }

    /// CLI-23: an AWS session that lapsed is one signing in fixes; a missing CLI or an unknown
    /// profile is not, and says so rather than sending somebody to sign in.
    #[test]
    fn a_lapsed_aws_session_is_not_signed_in_and_a_missing_cli_is_unusable() {
        assert!(bedrock_standing(Ok(())).usable());
        let lapsed = CredentialError::Refused {
            detail: "expired".into(),
        };
        assert!(matches!(
            bedrock_standing(Err(lapsed)),
            Standing::NotSignedIn(_)
        ));
        for other in [
            CredentialError::NotInstalled,
            CredentialError::NoSuchProfile {
                profile: "work".into(),
                available: Vec::new(),
            },
            CredentialError::Undecodable {
                detail: "odd".into(),
            },
        ] {
            assert!(
                matches!(bedrock_standing(Err(other)), Standing::Unusable(_)),
                "a fault signing in cannot fix was reported as one it can"
            );
        }
    }

    /// CLI-23: a line carries none of the text the AWS CLI chose, which names accounts and roles and
    /// lists profiles that embed an account id.
    #[test]
    fn a_bedrock_line_carries_nothing_the_aws_cli_wrote() {
        let account = "1234".repeat(3);
        let account = account.as_str();
        for failure in [
            CredentialError::Refused {
                detail: format!("AccessDenied: arn:aws:sts::{account}:assumed-role/x"),
            },
            CredentialError::NoSuchProfile {
                profile: "work".into(),
                available: vec![format!("AdministratorAccess-{account}")],
            },
            CredentialError::Undecodable {
                detail: account.into(),
            },
        ] {
            let line = match bedrock_standing(Err(failure)) {
                Standing::NotSignedIn(text) | Standing::Unusable(text) => text,
                _ => panic!("a failure was reported as usable"),
            };
            assert!(!line.contains(account), "{line}");
        }
    }
}
