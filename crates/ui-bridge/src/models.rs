//! Model discovery uses the agent's clients and egress policy, never renderer-supplied URLs.

use crate::account_words::{self, Said};
use crate::emit::Emitter;
use crate::protocol::Event;
use bravebot_aichat::models::{Advertised, Model};
use bravebot_config::{Config, ModelRefusal, RosterScope, Settings};
use serde_json::{Value, json};

/// The rows every reachable service offers, for a window
/// ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)).
///
/// `emitter` announces `models.list.update` once for each service as it answers, carrying `request`
/// (the id of the `models.list` call this is part of) so a window that listens can draw a service's
/// rows the moment they arrive, well before this call returns them all at once for a window that
/// does not. The event is additive and changes nothing this already returns: a window reading only
/// the response sees the same catalogue it always has.
pub fn list(config: &Config, emitter: &Emitter, request: u64) -> Value {
    let (rows, warnings, origins) =
        roster_streaming(config, RosterScope::for_a_picker(), emitter, request);
    catalogue(config, rows, warnings, &origins)
}

/// Which service each row came from, by row key: `brave`, `bedrock`, `chatgpt`, `xai` or
/// `gateway:<id>` for a provider block or known service.
///
/// Named from where `roster` took the row and never from anything a listing said, so a window can
/// group rows under the account that offers them and keep a person's preferences about that account
/// against a key the account list names the same way. A row nothing here took (the configured
/// default put back by `catalogue`) has none, and is `default`.
type Origins = std::collections::HashMap<String, String>;

/// Record `origin` for every row from `from` onwards.
fn took(origins: &mut Origins, rows: &[Model], from: usize, origin: &str) {
    for row in &rows[from..] {
        origins
            .entry(row.key.clone())
            .or_insert_with(|| origin.to_string());
    }
}

/// Take the window of the model a turn will be answered by, the one `model` names or, where it names
/// none, the configured default, so the turn compacts against that model's budget and not the
/// default one (BACKEND-7, BACKEND-14, COMPACT-9).
///
/// Every turn builds its configuration afresh, so nothing carries over from an earlier model: the
/// budget is the default until this says otherwise. A model whose row states no window, or that no
/// row describes, or a listing that could not be fetched, leaves the default in place, except that the
/// compiled names of the ChatGPT account stand in for its listing and carry the assumed window.
pub fn adopt_window(config: &mut Config, model: Option<&str>) {
    let rows = roster(config, config.roster_scope_for_a_turn(model)).0;
    config.adopt_window_of_model_in_force(model, |in_force| {
        rows.iter()
            .find(|row| row.key == in_force)
            .and_then(|row| row.conversation_tokens)
    });
}

/// The rows every service this window reaches offers, and what could not be asked of the ones that
/// failed.
///
/// The warnings for the ChatGPT account are catalog messages (`account_words`), since
/// [CHATGPT-8](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8) and
/// [CHATGPT-9](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-9) word every sentence for that account
/// that way, with its command as an argument. The warnings for a gateway and for Brave are English
/// text built here. The window reads the reference catalog whatever language the machine is set to
/// ([LOCALE-7](../../../docs/specs/localization.md#LOCALE-7)), so a person reads the same words from
/// either.
fn roster(config: &Config, scope: RosterScope<'_>) -> (Vec<Model>, Vec<Said>, Origins) {
    use bravebot_aichat::roster::Entry;

    // Every request goes out at once, so what the window waits for is the slowest service and not
    // the sum, and the entries come back in the order the configuration lists them
    // ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)). The accounts are asked on this
    // thread while they are in flight: a unit test scripts them per thread.
    let (roster, (chatgpt, xai)) =
        bravebot_aichat::roster::ask(config, scope, &bravebot_session::audit::Trail::new, || {
            (
                scope.accounts.chatgpt.then(|| ask_the_account(config)),
                scope.accounts.xai.then(|| ask_the_xai_account(config)),
            )
        });
    let mut rows = Vec::new();
    let mut warnings = Vec::new();
    let mut origins = Origins::new();
    for entry in roster.entries {
        let from = rows.len();
        match entry {
            // An entry naming AWS is served by the Bedrock backend under the bare id it is keyed by,
            // and there is no listing to ask, so a block that named no models offers none.
            Entry::Bedrock(bedrock) => {
                rows.extend(bedrock_rows(bedrock));
                took(&mut origins, &rows, from, "bedrock");
            }
            Entry::Named(provider) => {
                rows.extend(named_rows(provider));
                took(
                    &mut origins,
                    &rows,
                    from,
                    &format!("gateway:{}", provider.id),
                );
            }
            Entry::NoCredential(provider) => warnings.push(Said::plain(format!(
                "No credential configured for {}.",
                provider.display_name()
            ))),
            Entry::Asked(provider, Ok(listed)) => {
                rows.extend(listed);
                took(
                    &mut origins,
                    &rows,
                    from,
                    &format!("gateway:{}", provider.id),
                );
            }
            Entry::Asked(provider, Err(_)) => warnings.push(Said::plain(format!(
                "Could not load models from {}. Try again.",
                provider.display_name()
            ))),
        }
    }
    // Additive like a gateway: a stored ChatGPT sign-in adds its models and takes none away, and so
    // does a stored xAI sign-in ([XAI-19](../../../docs/specs/xai-sign-in.md#XAI-19)).
    if let Some(account) = chatgpt {
        let from = rows.len();
        with_account(&mut rows, &mut warnings, account);
        took(&mut origins, &rows, from, "chatgpt");
    }
    if let Some(account) = xai {
        let from = rows.len();
        with_xai_account(&mut rows, &mut warnings, account);
        took(&mut origins, &rows, from, "xai");
    }
    match roster.brave {
        Some(Ok(listed)) => {
            let from = rows.len();
            rows.extend(listed);
            took(&mut origins, &rows, from, "brave");
        }
        Some(Err(_)) => warnings.push(Said::plain("Could not load Brave models. Try again.")),
        None => {}
    }
    (rows, warnings, origins)
}

/// What one place of the roster contributes as [`roster_streaming`] settles it: its rows, the
/// origin to file them under ([`Origins`]), and the warning to say instead where it could not be
/// read, in the same words [`roster`] already says them in.
fn settled_rows(settled: bravebot_aichat::roster::Settled<'_>) -> (Vec<Model>, String, Vec<Said>) {
    use bravebot_aichat::roster::{Entry, Settled};

    match settled {
        Settled::Entry(Entry::Bedrock(bedrock)) => {
            (bedrock_rows(bedrock), "bedrock".to_string(), Vec::new())
        }
        Settled::Entry(Entry::Named(provider)) => (
            named_rows(provider),
            format!("gateway:{}", provider.id),
            Vec::new(),
        ),
        Settled::Entry(Entry::NoCredential(provider)) => (
            Vec::new(),
            String::new(),
            vec![Said::plain(format!(
                "No credential configured for {}.",
                provider.display_name()
            ))],
        ),
        Settled::Entry(Entry::Asked(provider, Ok(listed))) => {
            (listed, format!("gateway:{}", provider.id), Vec::new())
        }
        Settled::Entry(Entry::Asked(provider, Err(_))) => (
            Vec::new(),
            String::new(),
            vec![Said::plain(format!(
                "Could not load models from {}. Try again.",
                provider.display_name()
            ))],
        ),
        Settled::Brave(Ok(listed)) => (listed, "brave".to_string(), Vec::new()),
        Settled::Brave(Err(_)) => (
            Vec::new(),
            String::new(),
            vec![Said::plain("Could not load Brave models. Try again.")],
        ),
    }
}

/// As [`roster`], announcing `models.list.update` through `emitter` for each service as it answers
/// rather than once every one of them has ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)).
///
/// Builds the same rows, warnings and origins `roster` does, kept by the slot
/// [`bravebot_aichat::roster::ask_streaming`] gives each service, so the final tuple is
/// [BACKEND-4]'s order regardless of which service answered first: the row order this hands to
/// [`catalogue`] does not change because of it, since `catalogue` sorts every row anyway, but the
/// warnings `catalogue` leaves in the order they arrived here would otherwise read in whatever order
/// the network answered.
///
/// [BACKEND-4]: ../../../docs/specs/backends.md#BACKEND-4
fn roster_streaming(
    config: &Config,
    scope: RosterScope<'_>,
    emitter: &Emitter,
    request: u64,
) -> (Vec<Model>, Vec<Said>, Origins) {
    use bravebot_aichat::roster::{BRAVE_SLOT, CHATGPT_SLOT, XAI_SLOT, ask_streaming};
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    type Gathered = (
        BTreeMap<usize, Vec<Model>>,
        BTreeMap<usize, Vec<Said>>,
        Origins,
    );
    let state: Mutex<Gathered> = Mutex::new((BTreeMap::new(), BTreeMap::new(), Origins::new()));

    let settle = |slot: usize, rows: Vec<Model>, origin: &str, warnings: Vec<Said>| {
        if !rows.is_empty() {
            emitter.send(Event::global(
                "models.list.update",
                json!({
                    "request": request,
                    "done": false,
                    "rows": rows.iter().cloned().map(|row| row_json(row, origin)).collect::<Vec<_>>(),
                }),
            ));
        }
        let mut state = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for row in &rows {
            state
                .2
                .entry(row.key.clone())
                .or_insert_with(|| origin.to_string());
        }
        if !rows.is_empty() {
            state.0.insert(slot, rows);
        }
        if !warnings.is_empty() {
            state.1.insert(slot, warnings);
        }
    };

    ask_streaming(
        config,
        scope,
        &bravebot_session::audit::Trail::new,
        BRAVE_SLOT,
        &|slot, settled| {
            let (rows, origin, warnings) = settled_rows(settled);
            settle(slot, rows, &origin, warnings);
        },
        || {
            if scope.accounts.chatgpt {
                let mut rows = Vec::new();
                let mut warnings = Vec::new();
                with_account(&mut rows, &mut warnings, ask_the_account(config));
                settle(CHATGPT_SLOT, rows, "chatgpt", warnings);
            }
            if scope.accounts.xai {
                let mut rows = Vec::new();
                let mut warnings = Vec::new();
                with_xai_account(&mut rows, &mut warnings, ask_the_xai_account(config));
                settle(XAI_SLOT, rows, "xai", warnings);
            }
        },
    );

    emitter.send(Event::global(
        "models.list.update",
        json!({ "request": request, "done": true }),
    ));

    let (chunks, warned, origins) = state
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rows = chunks.into_values().flatten().collect();
    let warnings = warned.into_values().flatten().collect();
    (rows, warnings, origins)
}

/// The rows of the models a gateway's block names, which it describes none of.
fn named_rows(provider: &bravebot_config::provider::Provider) -> Vec<Model> {
    bravebot_aichat::models::rows_for_named_models(provider)
}

/// What the ChatGPT account offers, asked of the serving host with the stored sign-in
/// ([CHATGPT-9](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-9)).
///
/// The one place this crate asks. A unit test never reaches the host, which is compiled in and would
/// be sent a stored sign-in's token from a machine that has one: it gets the answer it scripted on
/// its thread, or an account nobody signed in to, and can read how often it was asked.
fn ask_the_account(config: &Config) -> bravebot_agent::chatgpt::AccountModels {
    #[cfg(test)]
    {
        let _ = config;
        scripted_account::ask()
    }
    #[cfg(not(test))]
    {
        bravebot_agent::chatgpt::account_models(config, &mut bravebot_session::audit::Trail::new())
    }
}

/// What the xAI account offers, asked of the serving host with the stored sign-in
/// ([XAI-19](../../../docs/specs/xai-sign-in.md#XAI-19)).
///
/// The one place this crate asks, for the reason [`ask_the_account`] gives.
fn ask_the_xai_account(config: &Config) -> bravebot_agent::xai::AccountModels {
    #[cfg(test)]
    {
        let _ = config;
        scripted_xai::ask()
    }
    #[cfg(not(test))]
    {
        bravebot_agent::xai::account_models(config, &mut bravebot_session::audit::Trail::new())
    }
}

/// What serves `model` under `config`, reading the sign-in files to find out
/// ([BACKEND-39](../../../docs/specs/backends.md#BACKEND-39)).
///
/// A unit test gets the answer it scripted on its thread rather than one decided by the sign-in
/// files, keys and settings of whoever runs it, and can read which model it was asked about.
pub(crate) fn serving(config: &Config, model: &str) -> bravebot_agent::backend::Serving {
    #[cfg(test)]
    {
        let _ = config;
        scripted_serving::serve(model)
    }
    #[cfg(not(test))]
    {
        bravebot_agent::backend::serving(config, &bravebot_net::Egress::new(), model)
    }
}

/// Add what the xAI account offers to the rows, or say that its listing could not be had. A person who
/// never signed in is told nothing, and a listing that was read, empty or not, is not a failure.
fn with_xai_account(
    rows: &mut Vec<Model>,
    warnings: &mut Vec<Said>,
    account: bravebot_agent::xai::AccountModels,
) {
    warnings.extend(account_words::of_xai_listing(&account));
    match account {
        bravebot_agent::xai::AccountModels::Offered(models) => rows.extend(models),
        bravebot_agent::xai::AccountModels::Unlisted
        | bravebot_agent::xai::AccountModels::Absent => {}
    }
}

/// Add what the ChatGPT account offers (CHATGPT-9) to the rows, or say that its listing could not
/// be had.
///
/// Split from the request so it is testable without a server. A person who never signed in is told
/// nothing about it, and a listing that could not be had adds the compiled list and says so.
fn with_account(
    rows: &mut Vec<Model>,
    warnings: &mut Vec<Said>,
    account: bravebot_agent::chatgpt::AccountModels,
) {
    // The warning is the window's own sentence, chosen from how the listing failed and not from
    // anything the service said. A signed-out machine and a listing that was read have none.
    warnings.extend(account_words::of_listing(&account));
    match account {
        bravebot_agent::chatgpt::AccountModels::Offered(models)
        | bravebot_agent::chatgpt::AccountModels::Compiled(models) => rows.extend(models),
        bravebot_agent::chatgpt::AccountModels::Unreadable
        | bravebot_agent::chatgpt::AccountModels::Refused(_)
        | bravebot_agent::chatgpt::AccountModels::Absent => {}
    }
}

/// The rows an AWS account offers, keyed by the bare id the Bedrock backend is reached by.
fn bedrock_rows(bedrock: &bravebot_config::bedrock::Bedrock) -> Vec<Model> {
    bedrock
        .models()
        .iter()
        .map(|entry| Model {
            key: entry.id.clone(),
            display_name: entry.display_name().to_string(),
            premium: false,
            reads_effort: true,
            provider: Some("AWS Bedrock".into()),
            conversation_tokens: Some(entry.window()),
            // Bedrock has no listing, so nothing has described these models.
            advertised: Advertised::default(),
        })
        .collect()
}

/// The badges a picker draws, from what the service said about the model.
///
/// Words of this window's own, composed from the service's: `image` among what a model accepts
/// is a camera on the row, and what it produces is a different badge entirely. Nothing decides
/// anything on them.
fn badges(advertised: &Advertised) -> Vec<&'static str> {
    let input = |kind: &str| advertised.input_modalities.iter().any(|m| m == kind);
    let output = |kind: &str| advertised.output_modalities.iter().any(|m| m == kind);
    let parameter = |kind: &str| {
        advertised
            .parameters
            .as_ref()
            .is_some_and(|p| p.iter().any(|p| p == kind))
    };
    [
        (output("text"), "text"),
        (input("image"), "vision"),
        (output("image"), "image-output"),
        (input("audio"), "audio-input"),
        (output("audio"), "audio-output"),
        (input("video"), "video"),
        (input("file"), "files"),
        (parameter("tools"), "tools"),
        (parameter("reasoning"), "reasoning"),
        (parameter("structured_outputs"), "structured-output"),
    ]
    .into_iter()
    .filter_map(|(supported, badge)| supported.then_some(badge))
    .collect()
}

/// What the machine-level layer says about a model this window asked for, where it refuses it
/// (BACKEND-48).
///
/// `None` for the model means the configured one, which is what a request naming none asks for. In
/// English here rather than through a catalog, as the warnings of `roster` for a gateway and for Brave
/// are, except the refusal of a model that searches the web, which is the catalog message
/// `desktop-model-retrieves` and names no file. The file is the only actionable thing in the other
/// sentences: nobody using this window can write it.
pub fn refused(config: &Config, model: Option<&str>) -> Option<String> {
    let resolved;
    let asked = match model {
        Some(named) => named,
        None => {
            resolved = config.default_model_now();
            resolved.as_str()
        }
    };
    let (file, why) = config.model_refused(asked)?;
    let reason = match why {
        ModelRefusal::NotAllowed => "allows only the models its models.allow names",
        ModelRefusal::Denied => "denies it with a models.deny entry",
        // No file refused it, so there is none to name: the sentence is a catalog message.
        ModelRefusal::Retrieves => {
            return Some(bravebot_i18n::t!(desktop_model_retrieves, model = asked));
        }
    };
    let file = file?;
    Some(format!(
        "{asked} is not requested on this machine: {}, which this machine's administrator \
         manages, {reason}.",
        file.display()
    ))
}

/// What a model written for a service bravebot recognises says, where no `provider` block has that
/// id ([BACKEND-3](../../../docs/specs/backends.md#BACKEND-3)).
///
/// `None` for the model means the configured one, as for [`refused`]. The sentence is the catalog
/// message the terminal gives for the same name, and the name is the person's own configuration.
pub fn unconfigured(config: &Config, model: Option<&str>) -> Option<String> {
    let resolved;
    let asked = config.model_unmapped(match model {
        Some(named) => named,
        None => {
            resolved = config.default_model_now();
            resolved.as_str()
        }
    });
    let id = config.unconfigured_service(&asked)?;
    Some(bravebot_i18n::t!(
        model_service_unconfigured,
        model = asked.as_str(),
        id = id
    ))
}

/// The model the pick recorded with `/model` puts in force under `settings`, and the sentence the
/// terminal prints where the pick was set aside or refused
/// ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11),
/// [BACKEND-47](../../../docs/specs/backends.md#BACKEND-47)).
///
/// Ranked by [`bravebot_session::store::model_picks`], the ranking the terminal reads, so the two
/// cannot rank it differently: the pick recorded for `project` with `/model project` decides there
/// where it has one, and the global pick otherwise. No model where nothing was picked, where
/// `settings` outrank the pick, or where it was set aside, and the configured model answers in each
/// of those.
pub fn in_force(
    config: &Config,
    settings: &Settings,
    project: Option<&std::path::Path>,
) -> (Option<String>, Option<String>) {
    use bravebot_session::store;
    in_force_of(
        config,
        settings,
        project.and_then(store::load_project_model),
        store::load_model(),
    )
}

/// [`in_force`] for the project's pick `project_recorded` and the global pick `recorded`, already
/// read, so an answer that also names the recorded pick ranks the reading it names.
///
/// The sentence is [`bravebot_session::store::pick_said`]'s, with the name and the reason as they
/// are: the window draws them as text, not into a terminal.
fn in_force_of(
    config: &Config,
    settings: &Settings,
    project_recorded: Option<String>,
    recorded: Option<String>,
) -> (Option<String>, Option<String>) {
    use bravebot_agent::backend::Pick;
    use bravebot_session::store;
    let pick = store::model_picks(config, project_recorded, recorded, settings).into_deciding();
    let said = store::pick_said(&pick, str::to_string, str::to_string);
    match pick {
        Pick::InForce(model) => (Some(model), said),
        Pick::Absent | Pick::SetAside(_) | Pick::Refused { .. } => (None, said),
    }
}

/// Add to a `models.list` answer what it says about the pick recorded with `/model`: the name
/// recorded, the model it puts in force, whether the settings in force outrank it, and the sentence
/// of [`in_force`] as a warning with no command where the pick was set aside.
///
/// The name is the pick recorded for `project` where it has one, which decides there, and the
/// global pick otherwise. Each record is read once, and the model, the warning and the name all come
/// from that reading, so a write by the terminal between two reads cannot leave the answer naming
/// one pick and ranking another.
///
/// `defaultModel` stays the configured model, which answers wherever the pick puts none in force.
pub fn report_pick(
    catalogue: &mut Value,
    config: &Config,
    settings: &Settings,
    project: Option<&std::path::Path>,
) {
    use bravebot_session::store;
    let project_recorded = project.and_then(store::load_project_model);
    let global_recorded = store::load_model();
    let recorded = project_recorded.clone().or_else(|| global_recorded.clone());
    let (model, said) = in_force_of(config, settings, project_recorded, global_recorded);
    catalogue["recorded"] = json!(recorded);
    catalogue["inForce"] = json!(model);
    catalogue["outranked"] = json!(settings.model_outranks_a_pick());
    if let Some(said) = said {
        if let Some(warnings) = catalogue["warnings"].as_array_mut() {
            warnings.push(json!(said));
        }
        if let Some(commands) = catalogue["warningCommands"].as_array_mut() {
            commands.push(Value::Null);
        }
    }
}

/// The model a turn, an enhancement or a manifest run is asked on, and the configuration it runs under,
/// or the refusal of that model.
///
/// The request's model wins over the one the session recorded. When neither names one, the pick
/// recorded with `/model` is asked for where the settings do not outrank it and something serves it
/// ([`in_force`]), and otherwise the configured model is the one checked
/// ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)). A bot's model reaches here as the
/// request's, and a definition's model is put over this answer when the turn is built, so both
/// still outrank the pick.
///
/// The configuration is loaded for the session's project and the settings file the window selected,
/// and a failure to load it is `ErrorCode::Config`. The model is checked against that configuration
/// after it loads, and a refused one is a `bad_request` carrying the sentence of [`refused`], or of
/// [`unconfigured`] for a name written for a service that has no `provider` block.
pub fn chosen(
    requested: Option<String>,
    session_model: Option<&str>,
    project: &std::path::Path,
    selected: Option<&std::path::Path>,
) -> Result<(Option<String>, Config), crate::protocol::Failure> {
    let config = crate::settings::config(Some(project), selected)?;
    let model = choose(&config, requested, session_model, || {
        in_force(
            &config,
            &crate::settings::layers(Some(project), selected),
            Some(project),
        )
        .0
    })?;
    Ok((model, config))
}

/// `chosen` with the configuration already loaded. `pick` answers the pick in force, and is asked
/// only where neither the request nor the session names a model.
fn choose(
    config: &Config,
    requested: Option<String>,
    session_model: Option<&str>,
    pick: impl FnOnce() -> Option<String>,
) -> Result<Option<String>, crate::protocol::Failure> {
    let model = requested
        .or_else(|| session_model.map(str::to_string))
        .or_else(pick);
    // A model the machine-level layer refuses is not requested, whichever service would have
    // answered for it and whoever asked. The roster this window draws leaves such a model out, so
    // reaching here means the name came from somewhere else (BACKEND-48).
    if let Some(refused) = refused(config, model.as_deref()) {
        return Err(crate::protocol::Failure::bad_request(refused));
    }
    // A name written for a service with no block would reach Brave's endpoint, though no configured
    // service serves it, so no turn starts on it (BACKEND-3).
    if let Some(said) = unconfigured(config, model.as_deref()) {
        return Err(crate::protocol::Failure::bad_request(said));
    }
    Ok(model)
}

/// Record the model `model` names as the pick every later session opens on, as `/model` records it
/// ([BACKEND-11](../../../docs/specs/backends.md#BACKEND-11)), and answer the name recorded, the
/// model the pick puts in force under `settings`, and whether `settings` outrank it.
///
/// A name `selection` does not accept, a null one, and a name a turn would be refused on (the
/// sentences of [`refused`] and [`unconfigured`]) are a `bad_request`, and nothing is written. The
/// name is written by `store::record_model`, so a tier's model is recorded as the tier word
/// ([BACKEND-47](../../../docs/specs/backends.md#BACKEND-47)). Writing is best-effort, so the record
/// is read back and a record that does not hold the name asked for is a failure, which the picker
/// takes as not saved.
///
/// Where `project` has a pick of its own in force, the name is recorded as that project's pick, by
/// [`bravebot_session::store::record_model_where_it_decides`] as the terminal's `/model` does, since
/// the global pick does not decide there; it is recorded as the global pick otherwise.
pub fn record(
    request: &crate::protocol::Request,
    config: &Config,
    settings: &Settings,
    project: Option<&std::path::Path>,
) -> Result<Value, crate::protocol::Failure> {
    use crate::protocol::{ErrorCode, Failure};
    use bravebot_session::store;
    let model = selection(request.params.get("model"))?
        .ok_or_else(|| Failure::bad_request("model must be a non-empty model ID"))?;
    if let Some(refused) = refused(config, Some(&model)) {
        return Err(Failure::bad_request(refused));
    }
    if let Some(said) = unconfigured(config, Some(&model)) {
        return Err(Failure::bad_request(said));
    }
    // A name the record cannot hold (over its length limit) is refused before anything is written,
    // so it cannot overwrite the pick already recorded.
    let expected = store::parse_model(config.name_to_record(&model)).ok_or_else(|| {
        Failure::bad_request("model must be a non-empty model ID of at most 128 bytes")
    })?;
    // The store answers which record it wrote, so the record read back is the one written.
    let written = store::record_model_where_it_decides(config, project, settings, &model);
    let (project_recorded, global_recorded) = match written {
        Some(project) => (store::load_project_model(project), store::load_model()),
        None => (None, store::load_model()),
    };
    let recorded = project_recorded.clone().or_else(|| global_recorded.clone());
    if recorded.as_deref() != Some(expected.as_str()) {
        return Err(Failure::new(
            ErrorCode::Internal,
            "The model could not be saved. Check that ~/.bravebot can be written.",
        ));
    }
    // The model in force is ranked from the record just read back, not read again, so the answer
    // cannot name one pick and put another in force.
    Ok(json!({
        "inForce": in_force_of(config, settings, project_recorded, global_recorded).0,
        "recorded": recorded,
        "outranked": settings.model_outranks_a_pick(),
    }))
}

fn catalogue(config: &Config, rows: Vec<Model>, warnings: Vec<Said>, origins: &Origins) -> Value {
    let default = config.default_model.as_str();
    // Dropped before the default is put back, so a refused configured model is not offered either: a
    // row this window cannot start a turn on is a row that fails on being picked (BACKEND-48).
    let mut rows: Vec<Model> = rows
        .into_iter()
        .filter(|row| config.model_refused(&row.key).is_none())
        .collect();
    if config.model_refused(default).is_none() && !rows.iter().any(|row| row.key == default) {
        rows.push(Model {
            key: default.into(),
            display_name: default.into(),
            premium: false,
            reads_effort: true,
            provider: Some("Configured default".into()),
            conversation_tokens: None,
            // A name out of a settings file, which nothing has described.
            advertised: Advertised::default(),
        });
    }
    rows.sort_by(|a, b| {
        (a.key != default)
            .cmp(&(b.key != default))
            .then_with(|| a.provider.cmp(&b.provider))
            .then_with(|| {
                a.display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase())
            })
    });
    let mut seen = std::collections::HashSet::new();
    let rows: Vec<Value> = rows
        .into_iter()
        .filter(|row| seen.insert(row.key.clone()))
        .map(|row| {
            let from = origins
                .get(&row.key)
                .map_or("default", String::as_str)
                .to_string();
            row_json(row, &from)
        })
        .collect();
    // The sentences, and beside them the command each names, in the same order, so a window draws
    // the words that are a command as code without reading a sentence for them.
    let commands: Vec<Option<&str>> = warnings.iter().map(|said| said.command).collect();
    let warnings: Vec<&str> = warnings.iter().map(|said| said.sentence.as_str()).collect();
    json!({ "models": rows, "defaultModel": default, "warnings": warnings,
        "warningCommands": commands })
}

/// One row as a window reads it, with `origin` the service it came from (see [`Origins`]).
fn row_json(row: Model, origin: &str) -> Value {
    json!({ "id": row.key, "name": row.display_name,
    "provider": row.provider.unwrap_or_else(|| "Brave".into()),
    "providerKey": origin, "readsEffort": row.reads_effort,
    "premium": row.premium, "contextWindow": row.conversation_tokens,
    "capabilities": badges(&row.advertised) })
}

/// The models of the stored accounts that a conversation nothing serves offers to choose from
/// ([BACKEND-39](../../../docs/specs/backends.md#BACKEND-39)), as the terminal's start lists them.
///
/// Which rows, in what order, and the heading are [`bravebot_agent::backend::ToStartOn`]'s, which the
/// terminal's start reads too; only the JSON and the window's words are this function's. Only the
/// accounts `accounts` names are asked. The ChatGPT account's rows come first. Each account that gave
/// no row adds the window's sentence for why, with the command it names beside it, as `models.list`
/// does.
///
/// The answer `asks` where any account offered a row, with the heading that names the accounts that
/// did.
pub fn to_start_on(config: &Config, accounts: bravebot_agent::backend::StoredAccounts) -> Value {
    use bravebot_aichat::{AccountFailure, XaiFailure};
    let start = bravebot_agent::backend::ToStartOn::asked(
        config,
        accounts,
        || ask_the_account(config),
        || ask_the_xai_account(config),
    );
    let heading = start.heading();
    let mut rows = Vec::new();
    let mut warnings = Vec::new();
    {
        use bravebot_agent::chatgpt::AccountModels;
        match start.chatgpt {
            Some(Ok(models)) => {
                rows.extend(models.into_iter().map(|row| row_json(row, "chatgpt")));
            }
            Some(Err(AccountModels::Offered(_))) => warnings.push(account_words::Said::plain(
                bravebot_i18n::t!(desktop_chatgpt_models_empty),
            )),
            // A sign-in that was stored when the question was decided and is absent now was found
            // to have ended while its listing was asked for.
            Some(Err(AccountModels::Absent)) => {
                warnings.push(account_words::of_failure(AccountFailure::Ended));
            }
            // The question shows no built-in list, so a listing that fell back to one is said in the
            // window's words for a listing that could not be read.
            Some(Err(AccountModels::Compiled(_))) => {
                warnings.extend(account_words::of_listing(&AccountModels::Unreadable));
            }
            Some(Err(listing)) => warnings.extend(account_words::of_listing(&listing)),
            None => {}
        }
    }
    {
        use bravebot_agent::xai::AccountModels;
        match start.xai {
            Some(Ok(models)) => rows.extend(models.into_iter().map(|row| row_json(row, "xai"))),
            Some(Err(AccountModels::Offered(_))) => warnings.push(account_words::Said::plain(
                bravebot_i18n::t!(desktop_xai_models_empty),
            )),
            Some(Err(AccountModels::Absent)) => {
                warnings.push(account_words::of_failure(AccountFailure::Xai(
                    XaiFailure::Ended,
                )));
            }
            Some(Err(listing)) => warnings.extend(account_words::of_xai_listing(&listing)),
            None => {}
        }
    }
    let commands: Vec<Option<&str>> = warnings.iter().map(|said| said.command).collect();
    let warnings: Vec<&str> = warnings.iter().map(|said| said.sentence.as_str()).collect();
    let Some(heading) = heading else {
        return json!({ "asks": false, "warnings": warnings, "warningCommands": commands });
    };
    json!({ "asks": true, "heading": heading, "rows": rows, "warnings": warnings,
        "warningCommands": commands })
}

/// A missing model keeps the configured default; malformed input must not silently select it.
pub fn selection(value: Option<&Value>) -> Result<Option<String>, crate::protocol::Failure> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name))
            if !name.trim().is_empty()
                && name.len() <= 1024
                && !name.chars().any(char::is_control) =>
        {
            Ok(Some(name.trim().to_string()))
        }
        _ => Err(crate::protocol::Failure::bad_request(
            "model must be a non-empty model ID",
        )),
    }
}

/// What a unit test scripts for what serves a model, and which model it was last asked about.
#[cfg(test)]
pub(crate) mod scripted_serving {
    use bravebot_agent::backend::Serving;
    use std::cell::RefCell;

    thread_local! {
        static SERVING: RefCell<Option<Serving>> = const { RefCell::new(None) };
        static ONLY_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
        static ASKED_ABOUT: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// Answer the next ask on this thread with `serving`, and forget the model last asked about.
    pub(crate) fn script(serving: Serving) {
        SERVING.with(|held| *held.borrow_mut() = Some(serving));
        ONLY_FOR.with(|only| *only.borrow_mut() = None);
        ASKED_ABOUT.with(|asked| *asked.borrow_mut() = None);
    }

    /// As [`script`], where the next ask is about `model`; any other model is `Configured`.
    pub(crate) fn script_for(model: &str, serving: Serving) {
        script(serving);
        ONLY_FOR.with(|only| *only.borrow_mut() = Some(model.to_string()));
    }

    /// The model last asked about on this thread since [`script`], if any.
    pub(crate) fn asked_about() -> Option<String> {
        ASKED_ABOUT.with(|asked| asked.borrow().clone())
    }

    /// The scripted answer, or `Configured` where none is left.
    pub(super) fn serve(model: &str) -> Serving {
        ASKED_ABOUT.with(|asked| *asked.borrow_mut() = Some(model.to_string()));
        let scripted = SERVING.with(|held| held.borrow_mut().take());
        let only_for = ONLY_FOR.with(|only| only.borrow_mut().take());
        scripted
            .filter(|_| only_for.is_none_or(|only| only == model))
            .unwrap_or(Serving::Configured)
    }
}

/// What a unit test scripts for the xAI account's listing, and how often it was asked for.
#[cfg(test)]
mod scripted_xai {
    use bravebot_agent::xai::AccountModels;
    use bravebot_aichat::models::Model;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static OFFERED: RefCell<Option<Vec<Model>>> = const { RefCell::new(None) };
        static ANSWER: RefCell<Option<AccountModels>> = const { RefCell::new(None) };
        static ASKED: Cell<usize> = const { Cell::new(0) };
    }

    /// Answer the next ask on this thread with `listing`, and forget how often it was asked.
    pub(super) fn answer(listing: AccountModels) {
        ANSWER.with(|answer| *answer.borrow_mut() = Some(listing));
        ASKED.with(|asked| asked.set(0));
    }

    /// Offer `models` to whatever asks on this thread, and forget how often it was asked.
    pub(super) fn offer(models: Vec<Model>) {
        OFFERED.with(|offered| *offered.borrow_mut() = Some(models));
        ASKED.with(|asked| asked.set(0));
    }

    /// How often the account was asked on this thread since [`offer`], or since it began.
    pub(super) fn asked() -> usize {
        ASKED.with(Cell::get)
    }

    pub(super) fn ask() -> AccountModels {
        ASKED.with(|asked| asked.set(asked.get() + 1));
        if let Some(listing) = ANSWER.with(|answer| answer.borrow_mut().take()) {
            return listing;
        }
        OFFERED.with(|offered| match offered.borrow().as_ref() {
            Some(models) => AccountModels::Offered(models.clone()),
            None => AccountModels::Absent,
        })
    }
}

/// What a unit test scripts for the account's listing, and how often it was asked for.
#[cfg(test)]
pub(crate) mod scripted_account {
    use bravebot_agent::chatgpt::AccountModels;
    use bravebot_aichat::models::Model;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static OFFERED: RefCell<Option<Vec<Model>>> = const { RefCell::new(None) };
        static ANSWER: RefCell<Option<AccountModels>> = const { RefCell::new(None) };
        static ASKED: Cell<usize> = const { Cell::new(0) };
    }

    /// Answer the next ask on this thread with `listing`, and forget how often it was asked.
    pub(super) fn answer(listing: AccountModels) {
        ANSWER.with(|answer| *answer.borrow_mut() = Some(listing));
        ASKED.with(|asked| asked.set(0));
    }

    /// Offer `models` to whatever asks on this thread, and forget how often it was asked.
    pub(crate) fn offer(models: Vec<Model>) {
        OFFERED.with(|offered| *offered.borrow_mut() = Some(models));
        ASKED.with(|asked| asked.set(0));
    }

    /// How often the account was asked about on this thread since [`offer`], or since it began.
    pub(crate) fn asked() -> usize {
        ASKED.with(Cell::get)
    }

    pub(super) fn ask() -> AccountModels {
        ASKED.with(|asked| asked.set(asked.get() + 1));
        if let Some(listing) = ANSWER.with(|answer| answer.borrow_mut().take()) {
            return listing;
        }
        OFFERED.with(|offered| match offered.borrow().as_ref() {
            Some(models) => AccountModels::Offered(models.clone()),
            None => AccountModels::Absent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An emitter that reaches nobody, for a test that reads `list`'s return value rather than its
    /// `models.list.update` events.
    fn silent_emitter() -> Emitter {
        Emitter::new(Box::new(|_| {}))
    }

    /// [`list`] with a silent emitter and a request id of `0`, for a test that reads the return
    /// value and not the events.
    fn list(config: &Config) -> Value {
        super::list(config, &silent_emitter(), 0)
    }

    #[test]
    fn capabilities_distinguish_input_from_output() {
        let advertised = Advertised {
            input_modalities: ["text", "image", "audio", "video", "file"]
                .map(String::from)
                .into(),
            output_modalities: ["text", "audio"].map(String::from).into(),
            parameters: Some(
                ["tools", "reasoning", "structured_outputs"]
                    .map(String::from)
                    .into(),
            ),
        };
        assert_eq!(
            badges(&advertised),
            vec![
                "text",
                "vision",
                "audio-input",
                "audio-output",
                "video",
                "files",
                "tools",
                "reasoning",
                "structured-output"
            ]
        );
        // A model that draws pictures takes none, and a badge list that confused the two would
        // tell somebody they could hand it a screenshot.
        let image = Advertised {
            input_modalities: ["text"].map(String::from).into(),
            output_modalities: ["image"].map(String::from).into(),
            parameters: None,
        };
        assert_eq!(badges(&image), vec!["image-output"]);
    }

    /// A roster that described nothing gets no badges, which is different from a roster saying a
    /// model can do nothing: the row is still offered, and it is offered with nothing claimed
    /// about it either way.
    #[test]
    fn unknown_capabilities_stay_unknown() {
        assert!(badges(&Advertised::default()).is_empty());
        assert!(
            badges(&Advertised {
                parameters: Some(Vec::new()),
                ..Advertised::default()
            })
            .is_empty()
        );
    }

    /// A configuration whose model this window asks for, with whatever a managed file states over it.
    fn configured(default: &str, managed: Option<&str>) -> Config {
        let mut config = Config::from_lookup(|key| match key {
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://example.invalid".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("a-key-id".into()),
            "SERVICES_KEY_AICHAT" => Some("a-signing-key".into()),
            "BRAVEBOT_DEFAULT_MODEL" => Some(default.into()),
            _ => None,
        })
        .expect("configured");
        if let Some(text) = managed {
            // A directory of this call's own: the tests of this module run at once, and a fixed
            // file is one test reading the text another wrote.
            let directory = tempfile::tempdir().expect("a scratch directory");
            let path = directory.path().join("managed.json");
            std::fs::write(&path, text).expect("a managed file");
            config.models = bravebot_config::Managed::at(&path).models().clone();
        }
        config
    }

    fn account_row(key: &str) -> Model {
        Model {
            key: key.to_string(),
            display_name: key.to_string(),
            premium: false,
            reads_effort: true,
            provider: Some("ChatGPT".into()),
            conversation_tokens: Some(272_000),
            advertised: Advertised::default(),
        }
    }

    /// CHATGPT-9 in the window: the account's models are added beside the rows already there and
    /// take none away, a listing that could not be had adds the compiled list and says that it is
    /// one, a sign-in file that could not be read says so and adds nothing, and an account nobody
    /// signed in to is not mentioned. The row reaches the window under the account's name.
    #[test]
    fn the_accounts_models_join_the_roster_and_a_failed_listing_adds_the_compiled_list_and_a_warning()
     {
        use bravebot_agent::chatgpt::AccountModels;
        let elsewhere = Model {
            provider: Some("openrouter".into()),
            ..account_row("openrouter/z-ai/glm-4.6")
        };

        let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
        with_account(
            &mut rows,
            &mut warnings,
            AccountModels::Offered(vec![account_row("chatgpt/gpt-5.5")]),
        );
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["openrouter/z-ai/glm-4.6", "chatgpt/gpt-5.5"]);
        assert!(warnings.is_empty());

        let result = catalogue(
            &configured("the-configured-model", None),
            rows,
            warnings,
            &Origins::new(),
        );
        let row = result["models"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["id"] == "chatgpt/gpt-5.5")
            .expect("the account's row reached the window");
        assert_eq!(row["provider"], "ChatGPT");
        assert_eq!(row["contextWindow"], 272_000);

        // The warnings are the window's own sentences, in the catalog: one sentence in sentence case
        // that says what happened and what to do, with the command beside it for the window to draw
        // as code. Not the terminal's lower case sentence, which names `/model`.
        let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
        with_account(
            &mut rows,
            &mut warnings,
            AccountModels::Compiled(vec![account_row("chatgpt/gpt-5.5")]),
        );
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["openrouter/z-ai/glm-4.6", "chatgpt/gpt-5.5"]);
        assert_eq!(
            warnings,
            [Said::naming(
                "bravebot auth login chatgpt",
                "Could not load models from ChatGPT, so the list shown is built in and may name a model the account cannot reach; try again, or run bravebot auth login chatgpt in a terminal to sign in again."
            )]
        );

        let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
        with_account(&mut rows, &mut warnings, AccountModels::Unreadable);
        assert_eq!(rows, std::slice::from_ref(&elsewhere));
        assert_eq!(
            warnings,
            [Said::naming(
                "bravebot auth login chatgpt",
                "Could not load models from ChatGPT, so try again, or run bravebot auth login chatgpt in a terminal to sign in again."
            )],
            "no list was offered, so none is said to be"
        );

        // A listing refused for a code that names the account is told in the refusal's own sentence,
        // which is not the unreadable listing's and does not name signing in again.
        use bravebot_aichat::responses::protocol::Refusal;
        for (refusal, said) in [
            (
                Refusal::NotPermitted,
                "Could not load models from ChatGPT because OpenAI does not allow this account to be used this way, so use another account or another service's model.",
            ),
            (
                Refusal::UsageLimit,
                "Could not load models from ChatGPT because the account has reached its usage limit, so try again later.",
            ),
        ] {
            let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
            with_account(&mut rows, &mut warnings, AccountModels::Refused(refusal));
            assert_eq!(rows, std::slice::from_ref(&elsewhere));
            assert_eq!(warnings, [Said::plain(said)], "{refusal:?}");
        }

        // The command each warning names reaches the window beside its sentence, in the same order.
        let (mut rows, mut warnings) = (Vec::new(), Vec::new());
        with_account(&mut rows, &mut warnings, AccountModels::Unreadable);
        warnings.push(Said::plain("Could not load Brave models. Try again."));
        let result = catalogue(
            &configured("the-configured-model", None),
            rows,
            warnings,
            &Origins::new(),
        );
        assert_eq!(result["warnings"].as_array().map(Vec::len), Some(2));
        assert_eq!(
            result["warningCommands"],
            json!(["bravebot auth login chatgpt", null])
        );

        let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
        with_account(&mut rows, &mut warnings, AccountModels::Absent);
        assert_eq!(rows, [elsewhere]);
        assert!(warnings.is_empty());
    }

    fn xai_row(key: &str) -> Model {
        Model {
            key: key.to_string(),
            display_name: key.to_string(),
            premium: false,
            reads_effort: false,
            provider: Some("xAI".into()),
            conversation_tokens: Some(500_000),
            advertised: Advertised::default(),
        }
    }

    /// XAI-19 in the window: the xAI account's models are added beside the rows already there and take
    /// none away, and reach the window under the provider the listing files them under, which is all
    /// the desktop picker groups by, so the picker needs no knowledge of this service. A listing that
    /// could not be had adds nothing and warns once with the command that signs in, in the window's own
    /// sentence. An account nobody signed in to and a listing that was read are not mentioned.
    #[test]
    fn the_xai_accounts_models_join_the_roster_and_a_failed_listing_adds_none_and_a_warning() {
        use bravebot_agent::xai::AccountModels;
        let elsewhere = Model {
            provider: Some("openrouter".into()),
            ..account_row("openrouter/z-ai/glm-4.6")
        };

        let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
        with_xai_account(
            &mut rows,
            &mut warnings,
            AccountModels::Offered(vec![xai_row("xai/grok-4.5"), xai_row("xai/grok-4.6")]),
        );
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(
            keys,
            ["openrouter/z-ai/glm-4.6", "xai/grok-4.5", "xai/grok-4.6"]
        );
        assert!(warnings.is_empty());
        let result = catalogue(
            &configured("the-configured-model", None),
            rows,
            warnings,
            &Origins::new(),
        );
        let row = result["models"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["id"] == "xai/grok-4.5")
            .expect("the account's row reached the window");
        assert_eq!(row["provider"], "xAI");
        assert_eq!(row["contextWindow"], 500_000);

        let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
        with_xai_account(&mut rows, &mut warnings, AccountModels::Unlisted);
        assert_eq!(rows, std::slice::from_ref(&elsewhere));
        assert_eq!(
            warnings,
            [Said::naming(
                "bravebot auth login xai",
                "Could not load models from xAI, so try again, or run bravebot auth login xai in a terminal to sign in again."
            )]
        );
        let warned = catalogue(
            &configured("the-configured-model", None),
            Vec::new(),
            warnings,
            &Origins::new(),
        );
        assert_eq!(
            warned["warningCommands"],
            json!(["bravebot auth login xai"])
        );

        for listing in [AccountModels::Absent, AccountModels::Offered(Vec::new())] {
            let (mut rows, mut warnings) = (vec![elsewhere.clone()], Vec::new());
            with_xai_account(&mut rows, &mut warnings, listing);
            assert_eq!(rows, std::slice::from_ref(&elsewhere));
            assert!(warnings.is_empty());
        }
    }

    /// XAI-19 in the window: a turn on a model that is not the xAI account's sends the stored token
    /// nowhere, and one on its own model asks for its row and takes the window the listing states. The
    /// window is asked from a fresh configuration each time, as every turn builds one.
    #[test]
    fn a_turn_in_the_window_asks_the_xai_account_only_for_one_of_its_own_models() {
        let model_for = |model: Option<&str>| {
            let mut config = configured("the-configured-model", None);
            scripted_xai::offer(vec![xai_row("xai/grok-4.5")]);
            adopt_window(&mut config, model);
            (scripted_xai::asked(), config.context_budget)
        };

        for other in [None, Some("openrouter/z-ai/glm-4.6"), Some("xai")] {
            assert_eq!(model_for(other).0, 0, "{other:?} asked the account");
        }
        let (asked, budget) = model_for(Some("xai/grok-4.5"));
        assert_eq!(asked, 1);
        assert_eq!(budget, 500_000);
    }

    /// XAI-19: the window's model list asks the xAI account whatever model is configured, so a person who
    /// has not chosen one is shown the account's models.
    #[test]
    fn the_models_list_asks_the_xai_account_whatever_model_is_configured() {
        scripted_xai::offer(vec![xai_row("xai/grok-4.5")]);

        let listed = list(&configured("the-configured-model", None));

        assert_eq!(scripted_xai::asked(), 1);
        assert!(
            listed["models"]
                .as_array()
                .expect("rows")
                .iter()
                .any(|row| row["id"] == "xai/grok-4.5"),
            "{listed}"
        );
    }

    /// The window has no command line, so no warning it sends names the flag that names a model, and
    /// the command a warning does name is one that works as typed: the sign-in. The terminal's notes
    /// name `bravebot -i "<prompt>" --model <model>` and `bravebot "<task>" --model <model>`, which a
    /// window draws as nothing. Each listing that gave no row sends a warning, so the check below is
    /// made of something, and a listing that gave rows or belongs to nobody sends none. The regression
    /// it rejects is a warning that carries either form, or a bare `--model`, to a window that cannot
    /// use it.
    #[test]
    fn no_warning_the_window_sends_names_a_command_line_that_names_a_model() {
        use bravebot_agent::chatgpt::AccountModels;
        use bravebot_aichat::responses::protocol::Refusal;
        for (listing, warned) in [
            (AccountModels::Absent, false),
            (
                AccountModels::Offered(vec![account_row("chatgpt/gpt-5.5")]),
                false,
            ),
            (AccountModels::Unreadable, true),
            (
                AccountModels::Compiled(vec![account_row("chatgpt/gpt-5.5")]),
                true,
            ),
            (AccountModels::Refused(Refusal::NotPermitted), true),
            (AccountModels::Refused(Refusal::UsageLimit), true),
        ] {
            let (mut rows, mut warnings) = (Vec::new(), Vec::new());
            with_account(&mut rows, &mut warnings, listing);
            assert_eq!(!warnings.is_empty(), warned, "{warnings:?}");
            for said in &warnings {
                assert!(!said.sentence.contains("--model"), "{}", said.sentence);
                assert!(
                    said.command
                        .is_none_or(|command| command == "bravebot auth login chatgpt"),
                    "{:?}",
                    said.command
                );
            }
        }
    }

    /// CHATGPT-9 in the window: a turn on a model that is not the account's sends the stored token
    /// nowhere, whether the model is named for the turn or is the configured default, and a turn on
    /// one of the account's own models asks for its row and takes the window the listing states.
    /// The window is asked from a fresh configuration each time, as every turn builds one, so the
    /// budget it ends with is its own.
    #[test]
    fn a_turn_in_the_window_asks_the_account_only_for_one_of_its_own_models() {
        use scripted_account::{asked, offer};
        let listing = || {
            vec![Model {
                conversation_tokens: Some(65_536),
                ..account_row("chatgpt/gpt-5.5")
            }]
        };

        offer(listing());
        let mut named = a_config_with_a_gateway_stating_a_window(8_192);
        adopt_window(&mut named, Some("ollama/tiny"));
        assert_eq!(asked(), 0, "a turn named for a gateway's model asked");
        let mut unnamed = a_config_with_a_gateway_stating_a_window(8_192);
        adopt_window(&mut unnamed, None);
        assert_eq!(asked(), 0, "a turn on the configured default asked");
        assert_eq!(
            unnamed.context_budget, 8_192,
            "the gateway's window was lost"
        );

        offer(listing());
        let mut account = a_config_with_a_gateway_stating_a_window(8_192);
        adopt_window(&mut account, Some("chatgpt/gpt-5.5"));
        assert_eq!(asked(), 1, "a turn on the account's model did not ask");
        assert_eq!(account.context_budget, 65_536);

        // The configured default can be the account's own: a turn naming no model asks too.
        offer(listing());
        let mut by_default = a_config_with_a_gateway_stating_a_window(8_192);
        by_default.default_model = "chatgpt/gpt-5.5".into();
        adopt_window(&mut by_default, None);
        assert_eq!(asked(), 1, "a turn on an account default did not ask");
        assert_eq!(by_default.context_budget, 65_536);
    }

    /// CHATGPT-9 in the window: the model list asks the account whatever model is configured, since
    /// it is where a person who has yet to choose one finds it, and offers what it lists beside the
    /// rows already there. Run on a configuration whose default is a gateway's model.
    #[test]
    fn the_models_list_asks_the_account_whatever_model_is_configured() {
        use scripted_account::{asked, offer};
        let config = a_config_with_a_gateway_stating_a_window(8_192);
        offer(vec![account_row("chatgpt/gpt-5.5")]);

        let result = list(&config);

        assert_eq!(asked(), 1, "the list did not ask");
        let ids: Vec<&str> = result["models"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["id"].as_str().expect("an id"))
            .collect();
        assert!(ids.contains(&"chatgpt/gpt-5.5"), "{ids:?}");
        assert!(
            ids.contains(&"ollama/tiny"),
            "a row already there was taken away: {ids:?}"
        );
    }

    #[test]
    fn an_unavailable_listing_keeps_the_configured_default() {
        let result = catalogue(
            &configured("openrouter/anthropic/claude-haiku-4.5", None),
            Vec::new(),
            vec![Said::plain("offline")],
            &Origins::new(),
        );
        assert_eq!(result["models"][0]["id"], result["defaultModel"]);
        assert_eq!(result["warnings"][0], "offline");
    }

    /// BACKEND-48 in the window: the roster leaves out a model this machine may not request, the
    /// configured one included, and a turn asked for one is refused with the file that refused it.
    ///
    /// The configured model among them because `catalogue` puts it back when no listing described
    /// it, so a build that filtered only the listed rows would offer the one row that is certain to
    /// be there. A turn is checked as well as the roster, the window being able to name a model the
    /// roster never offered.
    #[test]
    fn the_window_neither_offers_nor_requests_a_model_this_machine_refuses() {
        let managed = r#"{"models": {"deny": ["denied-model", "the-configured-model"]}}"#;
        let config = configured("the-configured-model", Some(managed));
        let listed = |key: &str| Model {
            key: key.to_string(),
            display_name: key.to_string(),
            premium: false,
            reads_effort: true,
            provider: None,
            conversation_tokens: None,
            advertised: Advertised::default(),
        };

        let result = catalogue(
            &config,
            vec![listed("an-allowed-model"), listed("denied-model")],
            Vec::new(),
            &Origins::new(),
        );
        let offered: Vec<&str> = result["models"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["id"].as_str().expect("an id"))
            .collect();
        assert_eq!(offered, ["an-allowed-model"]);

        // A turn naming one, and a turn naming none, which asks for the configured model.
        for asked in [Some("denied-model"), None] {
            let refused = refused(&config, asked).expect("the turn was not refused");
            assert!(
                refused.contains("models.deny"),
                "the refusal did not say which list refused it: {refused}"
            );
        }
        assert_eq!(refused(&config, Some("an-allowed-model")), None);
    }

    /// A turn, an enhancement and a manifest run all take their model from `choose`: the request's own
    /// name over the session's, the session's over the pick in force, the pick over the configured
    /// one, and a refusal that is the `bad_request` of `refused` for whichever name won
    /// (BACKEND-11).
    ///
    /// A build that preferred the session's model to the request's would check, or start on, the wrong
    /// one. A build that checked only the requested name would let a refused session model through,
    /// and one that skipped the configured model would let a refused default start a turn. A build
    /// that ignored the pick would start every turn naming no model on the configured one.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[test]
    fn a_turn_takes_the_requests_model_then_the_sessions_then_the_pick_and_refuses_a_denied_one() {
        let managed = r#"{"models": {"deny": ["denied-model", "the-configured-model"]}}"#;
        let config = configured("the-configured-model", Some(managed));
        let open = configured("the-configured-model", None);
        let not_asked = || -> Option<String> { panic!("the pick was asked for") };

        // The request wins, and neither the session's model nor the pick is looked at when it is.
        assert_eq!(
            choose(
                &config,
                Some("an-allowed-model".into()),
                Some("denied-model"),
                not_asked
            )
            .unwrap(),
            Some("an-allowed-model".to_string())
        );
        // The session's model stands in for a request that names none, over the pick.
        assert_eq!(
            choose(&open, None, Some("a-session-model"), not_asked).unwrap(),
            Some("a-session-model".to_string())
        );
        // Neither names one: the pick in force is asked for.
        assert_eq!(
            choose(&open, None, None, || Some("a-picked-model".into())).unwrap(),
            Some("a-picked-model".to_string())
        );
        // No pick in force: the configured model is what is asked for, and it is checked.
        assert_eq!(choose(&open, None, None, || None).unwrap(), None);
        let failure =
            choose(&config, None, None, || None).expect_err("the configured model was not refused");
        assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
        assert_eq!(failure.message, refused(&config, None).expect("refused"));

        // A refused name is refused whether the request, the session or the pick gave it, with
        // `refused`'s text.
        for (requested, session, pick) in [
            (Some("denied-model"), None, None),
            (None, Some("denied-model"), None),
            (None, None, Some("denied-model")),
        ] {
            let failure = choose(&config, requested.map(str::to_string), session, || {
                pick.map(str::to_string)
            })
            .expect_err("a refused model was chosen");
            assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
            assert_eq!(
                failure.message,
                refused(&config, Some("denied-model")).expect("refused")
            );
        }
    }

    /// `model.set` refuses a model the machine's managed file refuses with the sentence of
    /// `refused`, and leaves the record as it was, so the window cannot record a pick that no turn
    /// would be allowed to ask for (BACKEND-48). An allowed one is recorded.
    ///
    /// In this file rather than in `tests/model_pick.rs` because the managed file is read from a
    /// fixed path a process cannot be pointed away from.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn the_window_does_not_record_a_model_this_machine_refuses() {
        if !crate::bridge::test_profile::in_isolated_profile() {
            return;
        }
        let managed = r#"{"models": {"deny": ["denied-model"]}}"#;
        let config = configured("the-configured-model", Some(managed));
        let settings = Settings::default();
        let set = |model: &str| {
            let line = json!({"id": 1, "method": "model.set", "params": {"model": model}});
            record(
                &crate::protocol::Request::parse(&line.to_string()).unwrap(),
                &config,
                &settings,
                None,
            )
        };

        set("an-allowed-model").expect("an allowed model was not recorded");
        let failure = set("denied-model").expect_err("a denied model was recorded");
        assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
        assert_eq!(
            failure.message,
            refused(&config, Some("denied-model")).expect("refused")
        );
        assert_eq!(
            bravebot_session::store::load_model().as_deref(),
            Some("an-allowed-model")
        );
    }

    /// A recorded pick the machine's managed file denies puts no model in force, and `in_force` and
    /// the catalogue both carry the terminal's `session_model_pick_refused` sentence naming it, the
    /// catalogue's as a warning naming no command (BACKEND-11, BACKEND-48). The regression it rejects
    /// is a window that reads the refused pick as in force, or drops it without saying why.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_recorded_pick_the_machine_denies_is_refused_with_the_terminals_sentence() {
        if !crate::bridge::test_profile::in_isolated_profile() {
            return;
        }
        let managed = r#"{"models": {"deny": ["denied-model"]}}"#;
        let config = configured("the-configured-model", Some(managed));
        let settings = Settings::default();
        bravebot_session::store::save_model("denied-model");
        let prefix = "ignoring denied-model, picked with /model: ";

        let (model, said) = in_force(&config, &settings, None);
        assert_eq!(model, None);
        let said = said.expect("no sentence named the refused pick");
        let why = said
            .strip_prefix(prefix)
            .expect("the sentence did not name the pick");
        // Why it was set aside: the managed file that denies it, named after the prefix, so a
        // shared formatter that dropped the reason leaves both consumers' sentences failing here.
        // `configured` writes the file in a scratch directory of its own, so only its name is known.
        assert!(
            why.contains("managed.json") && why.contains("denies it"),
            "the sentence did not say the managed file refused the pick: {said}"
        );

        let mut catalogue = json!({"warnings": [], "warningCommands": []});
        report_pick(&mut catalogue, &config, &settings, None);
        assert_eq!(catalogue["recorded"], "denied-model");
        assert_eq!(catalogue["inForce"], Value::Null);
        assert_eq!(catalogue["warnings"], json!([said]));
        assert_eq!(catalogue["warningCommands"], json!([null]));
    }

    /// In a project with a pick recorded by `/model project`, the window ranks that pick over the
    /// global one, as the terminal does there: `in_force` and `models.list` answer it, and
    /// `model.set` records the project's pick and leaves the global one as it was (BACKEND-11). In
    /// another project the global pick answers. The regressions it rejects are a window that ranks
    /// only the global pick, so a new desktop chat in that project opens on a model the terminal
    /// there does not, and a `model.set` that writes a global record the project never reads.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_projects_own_pick_decides_in_the_window_as_in_the_terminal() {
        if !crate::bridge::test_profile::in_isolated_profile() {
            return;
        }
        let config = configured("the-configured-model", None);
        let settings = Settings::default();
        let with_a_pick = tempfile::tempdir().expect("tempdir");
        let without = tempfile::tempdir().expect("tempdir");
        bravebot_session::store::save_model("global-pick");
        bravebot_session::store::save_project_model(with_a_pick.path(), "project-pick");

        assert_eq!(
            in_force(&config, &settings, Some(with_a_pick.path())).0,
            Some("project-pick".to_string())
        );
        assert_eq!(
            in_force(&config, &settings, Some(without.path())).0,
            Some("global-pick".to_string())
        );
        let mut catalogue = json!({"warnings": [], "warningCommands": []});
        report_pick(&mut catalogue, &config, &settings, Some(with_a_pick.path()));
        assert_eq!(catalogue["recorded"], "project-pick");
        assert_eq!(catalogue["inForce"], "project-pick");

        let line = json!({"id": 1, "method": "model.set", "params": {"model": "a-newer-pick"}});
        let answer = record(
            &crate::protocol::Request::parse(&line.to_string()).expect("request"),
            &config,
            &settings,
            Some(with_a_pick.path()),
        )
        .expect("the pick was not recorded");
        assert_eq!(answer["recorded"], "a-newer-pick");
        assert_eq!(answer["inForce"], "a-newer-pick");
        assert_eq!(
            bravebot_session::store::load_project_model(with_a_pick.path()).as_deref(),
            Some("a-newer-pick")
        );
        assert_eq!(
            bravebot_session::store::load_model().as_deref(),
            Some("global-pick")
        );
    }

    /// BACKEND-48, BACKEND-3, AGENT-9 in the window: the configured default is judged as it is
    /// sent, since the `model` setting is not read through `modelNames`. A denied default that is a
    /// key of the map is refused, and a default the map sends to a service with no block is not
    /// reported as that service's, nor is one written for that service reported clear. Rejects:
    /// `refused` or `unconfigured` mapping the default, which judges a model the turn never asks for.
    #[test]
    fn the_window_judges_the_configured_model_as_written_and_not_through_model_names() {
        let mut denied = configured("x", Some(r#"{"models": {"deny": ["x"]}}"#));
        denied.model_names.insert("x".into(), "y".into());
        assert!(
            refused(&denied, None).is_some(),
            "a denied default was checked as the model modelNames maps it to"
        );
        assert!(refused(&denied, Some("y")).is_none());

        let mut bare = configured("plain", None);
        bare.model_names.insert("plain".into(), "ollama/x".into());
        assert_eq!(unconfigured(&bare, None), None);

        let mut qualified = configured("ollama/x", None);
        qualified
            .model_names
            .insert("ollama/x".into(), "plain".into());
        assert!(
            unconfigured(&qualified, None).is_some_and(|said| said.contains("ollama/x")),
            "a default written for a service with no block was judged as the model modelNames maps it to"
        );
    }

    /// BACKEND-3 in the window: a turn naming a model for a service bravebot recognises that has no
    /// `provider` block is the `bad_request` of the catalog sentence that names the missing block,
    /// whether the request, the session or the configured default gave the name, and no turn starts.
    /// The same name with a block, a name with an unrecognised leading segment and a bare name are
    /// chosen as before.
    ///
    /// A `choose` that checks only the machine-level refusal returns the name, and the turn is sent
    /// to Brave's endpoint, which serves no model written that way.
    #[test]
    fn the_window_refuses_a_model_for_a_known_service_that_has_no_block() {
        let open = configured("the-configured-model", None);
        let sentence = unconfigured(&open, Some("ollama/x")).unwrap();
        assert!(
            sentence.contains("no provider block named ollama")
                && sentence.contains("ollama/x")
                && sentence.contains("bravebot doctor"),
            "the refusal did not name the model and the missing block: {sentence}"
        );

        for (requested, session) in [(Some("ollama/x"), None), (None, Some("ollama/x"))] {
            let failure =
                choose(&open, requested.map(str::to_string), session, || None).unwrap_err();
            assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
            assert_eq!(failure.message, sentence);
        }
        // Neither names one: the configured default is the one checked.
        let by_default = configured("ollama/x", None);
        let failure = choose(&by_default, None, None, || None).unwrap_err();
        assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
        assert_eq!(failure.message, sentence);

        // A block with the id keeps the name, and a name no service recognises is not refused.
        let with_block = a_config_with_a_gateway_stating_a_window(8_192);
        assert_eq!(
            choose(&with_block, Some("ollama/tiny".into()), None, || None).unwrap(),
            Some("ollama/tiny".to_string())
        );
        for name in ["z-ai/glm-4.6", "the-configured-model"] {
            assert_eq!(
                choose(&open, Some(name.into()), None, || None).unwrap(),
                Some(name.to_string())
            );
        }
    }

    /// BACKEND-48, LABEL-8 in the window: a model that searches the web, reached over chat
    /// completions, is refused with the catalog sentence that says so and names no file, a turn
    /// naming it fails as a `bad_request` carrying that sentence, and the roster leaves its row out
    /// and keeps the row of a neighbouring model that does not search.
    ///
    /// No file refused it, so `refused` has none to name. A build that read the file before matching
    /// the reason (`let file = file?;` above the `match`) returns `None` for it, and `choose` then
    /// lets a search model start a turn. A build that named a file would send somebody to a settings
    /// file nobody wrote it in.
    #[test]
    fn the_window_refuses_a_model_that_searches_the_web_without_naming_a_file() {
        let mut config = configured("openai/gpt-5.5", None);
        config.providers = bravebot_config::Settings::parse(
            r#"{"provider": {"openai": {"npm": "@ai-sdk/openai-compatible",
                "options": {"apiKey": "test-token"},
                "models": {"gpt-5-search-api": {}, "gpt-5.5": {}}}}}"#,
        )
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 1, "the block configured no service");

        let refusal = refused(&config, Some("openai/gpt-5-search-api"))
            .expect("a model that searches the web was not refused");
        assert!(
            refusal.contains("searches the web before it replies"),
            "the refusal did not say the model searches the web: {refusal}"
        );
        assert!(
            refusal.contains("openai/gpt-5-search-api"),
            "the refusal did not name the model: {refusal}"
        );
        for file_word in [
            "models.deny",
            "models.allow",
            "managed",
            ".json",
            "administrator",
        ] {
            assert!(
                !refusal.contains(file_word),
                "the refusal names a file or its owner ({file_word}): {refusal}"
            );
        }
        assert_eq!(refused(&config, Some("openai/gpt-5.5")), None);

        // A turn naming it, by the request or by the session, is the `bad_request` of that sentence.
        for (requested, session) in [
            (Some("openai/gpt-5-search-api"), None),
            (None, Some("openai/gpt-5-search-api")),
        ] {
            let failure = choose(&config, requested.map(str::to_string), session, || None)
                .expect_err("a model that searches the web was chosen");
            assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
            assert_eq!(failure.message, refusal);
        }
        assert_eq!(
            choose(&config, Some("openai/gpt-5.5".into()), None, || None).unwrap(),
            Some("openai/gpt-5.5".to_string())
        );

        let listed = |key: &str| Model {
            key: key.to_string(),
            display_name: key.to_string(),
            premium: false,
            reads_effort: true,
            provider: Some("openai".into()),
            conversation_tokens: None,
            advertised: Advertised::default(),
        };
        let result = catalogue(
            &config,
            vec![listed("openai/gpt-5-search-api"), listed("openai/gpt-5.5")],
            Vec::new(),
            &Origins::new(),
        );
        let offered: Vec<&str> = result["models"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["id"].as_str().expect("an id"))
            .collect();
        assert_eq!(offered, ["openai/gpt-5.5"]);
    }

    /// A configuration whose only service is a local gateway stating a window for its one model, and
    /// whose configured default is that model. No Brave credentials, so no listing costs a request.
    fn a_config_with_a_gateway_stating_a_window(window: u64) -> Config {
        use bravebot_config::env_var;

        let mut config = Config::from_lookup(|key| match key {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-west-2".into()),
            env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
            _ => None,
        })
        .expect("an account named on its own is a working configuration");
        config.providers = bravebot_config::Settings::parse(&format!(
            r#"{{"provider": {{"ollama": {{"options": {{"baseURL": "http://localhost:11434/v1"}},
                "models": {{"tiny": {{"limit": {{"context": {window}, "output": 2048}}}}}}}}}}}}"#
        ))
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 1, "the block configured no service");
        config.default_model = "ollama/tiny".into();
        config
    }

    /// Each row names the service it came from by a key the account list names the same way, so a
    /// window can keep a person's choices about one account (shown, hidden, in what order) against
    /// the rows that account offers. A key derived from the display name would move when a gateway is
    /// renamed, and two gateways sharing a display name would share one.
    #[test]
    fn each_row_names_the_service_it_came_from_and_whether_it_reads_a_level() {
        let mut config = a_config_with_a_gateway_stating_a_window(8_192);
        config.default_model = "a-model-nothing-lists".into();
        let result = list(&config);
        let key_of = |id: &str| {
            result["models"]
                .as_array()
                .expect("rows")
                .iter()
                .find(|row| row["id"] == id)
                .map(|row| (row["providerKey"].clone(), row["readsEffort"].clone()))
                .unwrap_or_else(|| panic!("no row {id}: {result}"))
        };
        assert_eq!(
            key_of("ollama/tiny"),
            (json!("gateway:ollama"), json!(true))
        );
        assert_eq!(
            key_of("a-model-nothing-lists"),
            (json!("default"), json!(true)),
            "the configured default put back is from no service"
        );

        // The accounts and Brave are tagged where their rows join, and a row the service says takes
        // no level says so.
        let mut origins = Origins::new();
        let (mut rows, mut warnings) = (Vec::new(), Vec::new());
        with_account(
            &mut rows,
            &mut warnings,
            bravebot_agent::chatgpt::AccountModels::Offered(vec![Model {
                reads_effort: false,
                ..account_row("chatgpt/gpt-5.5")
            }]),
        );
        took(&mut origins, &rows, 0, "chatgpt");
        let from = rows.len();
        rows.push(xai_row("xai/grok-4"));
        took(&mut origins, &rows, from, "xai");
        let result = catalogue(
            &configured("chatgpt/gpt-5.5", None),
            rows,
            warnings,
            &origins,
        );
        let rows = result["models"].as_array().expect("rows");
        assert_eq!(rows[0]["providerKey"], "chatgpt");
        assert_eq!(rows[0]["readsEffort"], false);
        assert_eq!(rows[1]["providerKey"], "xai");
    }

    /// BACKEND-76: the row is labelled with `name` and keyed by the map key, not by the id a request
    /// sends. An entry that sets no `name` is labelled with the key.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_gateway_row_shows_the_entries_name_and_is_keyed_by_the_map_key() {
        let provider = bravebot_config::Settings::parse(
            r#"{"provider": {"openrouter": {
                "options": {"baseURL": "https://openrouter.example.invalid/api/v1"},
                "models": {
                    "coding-default": {"modelID": "gpt-4o", "name": "Coding"},
                    "plain": {}
                }
            }}}"#,
        )
        .providers()
        .first()
        .expect("one provider")
        .clone();
        let rows = named_rows(&provider);
        let coding = rows
            .iter()
            .find(|row| row.key == "openrouter/coding-default")
            .expect("the named row");
        assert_eq!(coding.display_name, "Coding");
        assert!(coding.reads_effort);
        let plain = rows
            .iter()
            .find(|row| row.key == "openrouter/plain")
            .expect("the plain row");
        assert_eq!(plain.display_name, "plain");
        assert!(rows.iter().all(|row| !row.key.ends_with("gpt-4o")));
    }

    /// BACKEND-7, BACKEND-14 and COMPACT-9 in the window: every turn is built from a fresh
    /// configuration whose budget is the default, so the window of the model that answers is taken
    /// before it runs. A model named for the turn and the configured default, which a turn naming
    /// none asks for, each have their own.
    #[test]
    fn a_turn_in_the_window_compacts_against_the_window_of_the_model_that_answers() {
        let mut named = a_config_with_a_gateway_stating_a_window(8_192);
        adopt_window(&mut named, Some("ollama/tiny"));
        assert_eq!(named.context_budget, 8_192);
        assert!(!named.budget_is_guessed());

        let mut unnamed = a_config_with_a_gateway_stating_a_window(102_400);
        adopt_window(&mut unnamed, None);
        assert_eq!(unnamed.context_budget, 102_400);
    }

    /// IMPORT-5 in the window: a block that states a window for the provider and none for its model
    /// gives that model the provider's window. Read through the model alone, the default would stand.
    #[test]
    fn a_turn_in_the_window_takes_the_window_a_provider_block_states() {
        let mut config = a_config_with_a_gateway_stating_a_window(8_192);
        config.providers = bravebot_config::Settings::parse(
            r#"{"provider": {"ollama": {
                "options": {"baseURL": "http://localhost:11434/v1", "contextWindow": 65536},
                "models": {"tiny": {}}}}}"#,
        )
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 1, "the block configured no service");
        adopt_window(&mut config, Some("ollama/tiny"));
        assert_eq!(config.context_budget, 65_536);
        assert!(!config.budget_is_guessed());

        // In Ollama's own protocol a fifth is kept for the reply (BACKEND-73), since each request
        // asks the server for the window and a prompt past it is cut short rather than refused.
        config.providers = bravebot_config::Settings::parse(
            r#"{"provider": {"ollama": {"npm": "ollama-ai-provider-v2",
                "options": {"baseURL": "http://localhost:11434/api", "contextWindow": 65536},
                "models": {"tiny": {}}}}}"#,
        )
        .providers()
        .to_vec();
        adopt_window(&mut config, Some("ollama/tiny"));
        assert_eq!(config.context_budget, 52_429);
    }

    /// A model no roster describes states no window, so the default stands rather than the window
    /// of the configured default or of the first row.
    #[test]
    fn a_turn_in_the_window_on_a_model_no_roster_describes_keeps_the_default() {
        let mut config = a_config_with_a_gateway_stating_a_window(102_400);
        adopt_window(&mut config, Some("a-model-nothing-lists"));
        assert_eq!(
            config.context_budget,
            bravebot_config::DEFAULT_CONTEXT_BUDGET
        );
        assert!(config.budget_is_guessed());
    }

    /// A configuration that reaches Google Vertex through a block naming `models` where given. The
    /// Brave credentials are blank so no Brave roster is asked for. With a key, the key is in the
    /// block, so that it is found whatever this process has exported. Without one, the block names a
    /// variable nothing sets.
    fn a_config_with_google_vertex(key: Option<&str>, models: Option<&str>) -> Config {
        use bravebot_config::env_var;

        let credential = match key {
            Some(key) => {
                format!(r#""options": {{"project": "example-project-1", "apiKey": "{key}"}}"#)
            }
            None => r#""options": {"project": "example-project-1"},
                "env": ["BRAVEBOT_TEST_UNSET_VERTEX_KEY"]"#
                .to_string(),
        };
        let models = models
            .map(|models| format!(r#", "models": {models}"#))
            .unwrap_or_default();
        let mut config = Config::from_lookup(|key| match key {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-west-2".into()),
            env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
            _ => None,
        })
        .expect("an account named on its own is a working configuration");
        config.providers = bravebot_config::Settings::parse(&format!(
            r#"{{"provider": {{"google-vertex": {{{credential}{models}}}}}}}"#
        ))
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 1, "the block configured no service");
        config
    }

    /// The ids the window offers for the Google Vertex service.
    fn google_vertex_rows(config: &Config) -> Vec<String> {
        list(config)["models"]
            .as_array()
            .expect("rows")
            .iter()
            .filter_map(|row| row["id"].as_str())
            .filter(|id| id.starts_with("google-vertex/"))
            .map(str::to_string)
            .collect()
    }

    /// BACKEND-49 in the window: Vertex has no listing a key can call, so a service naming no models
    /// is offered the list compiled in. Offering it asks nothing, so a key that is not found keeps no
    /// row out, as it keeps out none of the models a block names.
    #[test]
    fn the_window_offers_the_compiled_models_for_a_google_vertex_service_naming_none() {
        for key in [Some("placeholder-key"), None] {
            let config = a_config_with_google_vertex(key, None);
            let compiled = config.providers[0]
                .compiled_roster()
                .expect("a compiled list");
            let mut expected: Vec<String> = compiled
                .iter()
                .map(|id| format!("google-vertex/{id}"))
                .collect();
            expected.sort();
            assert!(!expected.is_empty());
            assert_eq!(google_vertex_rows(&config), expected, "key {key:?}");
        }
    }

    /// BACKEND-49 in the window: a block naming models is offered those and no others. The one named
    /// is on no compiled list, so a window adding the two together would offer more than this row.
    #[test]
    fn the_window_offers_a_google_vertex_block_its_own_models_alone() {
        let config = a_config_with_google_vertex(
            Some("placeholder-key"),
            Some(r#"{"google/gemini-3-flash-preview": {}}"#),
        );
        assert_eq!(
            google_vertex_rows(&config),
            ["google-vertex/google/gemini-3-flash-preview"]
        );
    }

    /// BACKEND-29 in the window: an entry naming AWS is offered under the bare id the Bedrock backend
    /// routes, and is never asked as a gateway, so a block naming no models adds no row and no warning.
    #[test]
    fn the_window_offers_an_aws_provider_entry_under_its_bare_id() {
        use bravebot_config::env_var;

        let with = |models: &str| {
            let mut config = Config::from_lookup(|key| match key {
                env_var::USE_BEDROCK => Some("1".into()),
                env_var::AWS_REGION => Some("us-west-2".into()),
                env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
                _ => None,
            })
            .expect("an account named on its own is a working configuration");
            config.providers = bravebot_config::Settings::parse(&format!(
                r#"{{"provider": {{"amazon-bedrock": {{"options": {{"region": "us-east-1"}}{models}}}}}}}"#
            ))
            .providers()
            .to_vec();
            assert!(config.providers[0].bedrock.is_some());
            config
        };
        let ids = |config: &Config| -> Vec<String> {
            list(config)["models"]
                .as_array()
                .expect("rows")
                .iter()
                .filter_map(|row| row["id"].as_str().map(str::to_string))
                .collect()
        };
        let named = with(r#", "models": {"openai.gpt-5.6-sol": {}}"#);
        let row = list(&named)["models"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["id"] == "openai.gpt-5.6-sol")
            .cloned()
            .expect("the AWS entry's row");
        assert_eq!(
            row["providerKey"], "bedrock",
            "an AWS entry is the Bedrock account's, not a gateway's"
        );
        let listed = ids(&named);
        assert!(
            listed.contains(&"openai.gpt-5.6-sol".to_string()),
            "{listed:?}"
        );
        assert!(
            listed.iter().all(|id| !id.starts_with("amazon-bedrock/")),
            "{listed:?}"
        );
        let empty = with("");
        assert!(ids(&empty).iter().all(|id| id != "amazon-bedrock/"));
        assert_eq!(list(&empty)["warnings"], json!([]));
    }

    /// An account named by the tier variables alone, with whatever `extra` names besides.
    fn an_aws_account_and(extra: impl Fn(&str) -> Option<String>) -> Config {
        use bravebot_config::env_var;

        Config::from_lookup(|key| match key {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-west-2".into()),
            env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
            _ => extra(key),
        })
        .expect("an account named on its own is a working configuration")
    }

    /// BACKEND-5 in the window: a build pointed at AWS with the endpoint set and the Brave keys
    /// blank is not asked the unsigned listing. Its rows would fail unsigned when picked, and a
    /// warning to try again would point at a listing no retry makes usable.
    ///
    /// The endpoint is a port nothing listens on, so a window that asked would say it could not
    /// load the Brave models.
    #[test]
    fn the_window_asks_for_no_brave_roster_this_build_cannot_sign_for() {
        let config = an_aws_account_and(|key| {
            (key == bravebot_config::env_var::ENDPOINT).then(|| "http://127.0.0.1:1".into())
        });
        assert!(!config.serves_aichat());

        assert_eq!(list(&config)["warnings"], json!([]));
    }

    /// BACKEND-5 in the window: a gateway whose block names a credential nothing holds is not asked
    /// for its models, and the window says the credential is missing. A refused listing would say
    /// only that the models could not be loaded, which sends somebody to retry rather than to the
    /// key.
    ///
    /// The gateway is a port nothing listens on, so a window that asked would say it could not load
    /// the models.
    #[test]
    fn the_window_asks_no_gateway_whose_credential_nothing_holds() {
        let mut config = an_aws_account_and(|_| None);
        config.providers = bravebot_config::Settings::parse(
            r#"{"provider": {"local": {"options": {"baseURL": "http://127.0.0.1:1/v1"},
                "env": ["BRAVEBOT_TEST_UNSET_GATEWAY_KEY"]}}}"#,
        )
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 1, "the block configured no gateway");

        assert_eq!(
            list(&config)["warnings"],
            json!(["No credential configured for local."])
        );
    }

    /// BACKEND-19 in the window: a gateway that names no models and whose listing could not be read is
    /// said by the name its block gives it, in a warning that means what the terminal's note for the
    /// same gateway means, and a gateway whose key is missing is said as that and not as a listing
    /// that could not be read. A gateway that names its models is not asked and is not mentioned. The
    /// gateways are ports nothing listens on.
    ///
    /// The regressions it rejects are a warning that leaves out which gateway failed, one that tells
    /// a missing key as a listing to try again, and one gateway's failure taking another's rows with
    /// it.
    #[test]
    fn the_window_says_which_gateway_could_not_be_listed() {
        let mut config = an_aws_account_and(|_| None);
        config.providers = bravebot_config::Settings::parse(
            r#"{"provider": {
                "down": {"name": "Down Gateway", "options": {"baseURL": "http://127.0.0.1:1/v1"}},
                "keyless": {"name": "Keyless Gateway", "env": ["BRAVEBOT_TEST_UNSET_GATEWAY_KEY"],
                            "options": {"baseURL": "http://127.0.0.1:1/v1"}},
                "named": {"name": "Named Gateway", "options": {"baseURL": "http://127.0.0.1:1/v1"},
                          "models": {"m": {}}}
            }}"#,
        )
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 3, "a block configured no gateway");

        let listed = list(&config);
        let mut warnings: Vec<&str> = listed["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .map(|warning| warning.as_str().expect("a sentence"))
            .collect();
        warnings.sort_unstable();

        assert_eq!(
            warnings,
            [
                "Could not load models from Down Gateway. Try again.",
                "No credential configured for Keyless Gateway.",
            ]
        );
        assert_eq!(listed["warningCommands"], json!([null, null]));
        let ids: Vec<&str> = listed["models"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["id"].as_str().expect("an id"))
            .collect();
        assert!(ids.contains(&"named/m"), "{ids:?}");
        assert!(ids.contains(&"opus-arn"), "{ids:?}");
    }

    /// BACKEND-19 in the window: an entry keyed `openai` is asked as the shared listing asks any
    /// gateway, with the account route first and the key as a bearer token on both requests, and
    /// every row it lists is offered under `openai/` and the entry's name, embedding and speech
    /// models beside the chat ones.
    ///
    /// The stand-in is on a loopback address, so it is not `api.openai.com` and the models only
    /// OpenAI's Responses API takes are offered here, as they are by any proxy keyed `openai`. The
    /// filter that leaves them out follows the host and is pinned by the shared listing's own tests.
    ///
    /// The regressions it rejects are a window that sends the key on neither request or only on
    /// one, one that never asks the account route, and one that offers a row unqualified or drops
    /// the rows that are not chat models.
    #[test]
    fn the_window_lists_an_openai_entry_with_its_key_and_offers_every_row_under_openai() {
        use std::io::{BufRead, Write};

        const KEY: &str = "placeholder-openai-key-5d27a9";
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let (seen, asked) = std::sync::mpsc::channel::<(String, Option<String>)>();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut lines = std::io::BufReader::new(&stream)
                    .lines()
                    .map_while(Result::ok);
                let request = lines.next().unwrap_or_default();
                let path = request.split(' ').nth(1).unwrap_or_default().to_string();
                let authorization = lines.take_while(|line| !line.is_empty()).find_map(|line| {
                    line.strip_prefix("authorization: ")
                        .or_else(|| line.strip_prefix("Authorization: "))
                        .map(str::to_string)
                });
                let _ = seen.send((path.clone(), authorization));
                let (status, body) = if path.ends_with("/models/user") {
                    (
                        "404 Not Found",
                        r#"{"error":{"message":"no such route","type":"invalid_request_error","code":"model_not_found"}}"#,
                    )
                } else {
                    (
                        "200 OK",
                        r#"{"object":"list","data":[
                            {"id":"gpt-4o-mini","object":"model","created":1,"owned_by":"system"},
                            {"id":"text-embedding-3-small","object":"model","created":1,"owned_by":"system"},
                            {"id":"tts-1","object":"model","created":1,"owned_by":"openai-internal"},
                            {"id":"o3-pro","object":"model","created":1,"owned_by":"system"}]}"#,
                    )
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = (&stream).write_all(response.as_bytes());
                let _ = (&stream).flush();
            }
        });

        let mut config = an_aws_account_and(|_| None);
        config.providers = bravebot_config::Settings::parse(&format!(
            r#"{{"provider": {{"openai": {{"options": {{
                "baseURL": "http://127.0.0.1:{port}/v1", "apiKey": "{KEY}"}}}}}}}}"#
        ))
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 1, "the block configured no service");

        let listed = list(&config);

        // The stand-in records a request before it answers, so every request the listing made is in
        // the channel by the time it returns.
        let bearer = Some(format!("Bearer {KEY}"));
        assert_eq!(
            asked.try_iter().collect::<Vec<_>>(),
            [
                ("/v1/models/user".to_string(), bearer.clone()),
                ("/v1/models".to_string(), bearer)
            ]
        );

        let rows: Vec<(&str, &str)> = listed["models"]
            .as_array()
            .expect("rows")
            .iter()
            .filter(|row| row["provider"] == "openai")
            .map(|row| {
                (
                    row["id"].as_str().expect("an id"),
                    row["name"].as_str().expect("a name"),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("openai/gpt-4o-mini", "gpt-4o-mini"),
                ("openai/o3-pro", "o3-pro"),
                ("openai/text-embedding-3-small", "text-embedding-3-small"),
                ("openai/tts-1", "tts-1"),
            ]
        );
        assert_eq!(listed["warnings"], json!([]));
        assert!(
            !listed.to_string().contains(KEY),
            "the key is in the answer"
        );
    }

    /// The AWS tier `opus-arn` and two gateways, `one` and `two`, that name no models, at the
    /// addresses given.
    fn a_config_with_two_gateways_naming_no_models(one: &str, two: &str) -> Config {
        use bravebot_config::env_var;

        let mut config = Config::from_lookup(|key| match key {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-west-2".into()),
            env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
            _ => None,
        })
        .expect("an account named on its own is a working configuration");
        config.providers = bravebot_config::Settings::parse(&format!(
            r#"{{"provider": {{
                "one": {{"options": {{"baseURL": "{one}/v1"}}}},
                "two": {{"options": {{"baseURL": "{two}/v1"}}}}
            }}}}"#
        ))
        .providers()
        .to_vec();
        assert_eq!(config.providers.len(), 2, "a block configured no gateway");
        config
    }

    /// A loopback gateway listing the one model `id` with a window of 65,536 tokens. It answers only
    /// once `expected` requests to the gateways sharing `gate` are in flight at once, or after five
    /// seconds, so asking them one after the next fails a test and does not hang it. Each request
    /// it receives is reported on `met`, as true where the meeting was reached. `lag` is how long
    /// it then waits to answer.
    fn a_gateway_that_waits_for_its_peers(
        id: &'static str,
        gate: &std::sync::Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
        expected: usize,
        met: &std::sync::mpsc::Sender<bool>,
        lag: std::time::Duration,
    ) -> String {
        use std::io::{BufRead, BufReader, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", listener.local_addr().expect("an address"));
        let (gate, met) = (gate.clone(), met.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (gate, met) = (gate.clone(), met.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream);
                    let mut header = String::new();
                    while matches!(reader.read_line(&mut header), Ok(read) if read > 2) {
                        header.clear();
                    }
                    let (arrived, signal) = &*gate;
                    let mut here = arrived.lock().expect("the count");
                    *here += 1;
                    signal.notify_all();
                    let (count, waited) = signal
                        .wait_timeout_while(here, std::time::Duration::from_secs(5), |here| {
                            *here < expected
                        })
                        .expect("the count");
                    drop(count);
                    let _ = met.send(!waited.timed_out());
                    std::thread::sleep(lag);
                    let body =
                        format!(r#"{{"data": [{{"id": "{id}", "context_length": 65536}}]}}"#);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = reader.into_inner().write_all(response.as_bytes());
                });
            }
        });
        address
    }

    /// BACKEND-64 in the window: the models list asks every gateway at once, and offers their rows in
    /// the order the configuration lists them whichever answered first.
    ///
    /// Neither stand-in answers until the other has been asked, so a list that asks them one after
    /// the next fails by the first finding itself alone. The first lags, so the second answers first.
    #[test]
    fn the_window_asks_every_gateway_at_once_and_lists_them_in_the_configurations_order() {
        let gate = std::sync::Arc::new((std::sync::Mutex::new(0), std::sync::Condvar::new()));
        let (met, together) = std::sync::mpsc::channel();
        let one = a_gateway_that_waits_for_its_peers(
            "one-model",
            &gate,
            2,
            &met,
            std::time::Duration::from_millis(100),
        );
        let two = a_gateway_that_waits_for_its_peers(
            "two-model",
            &gate,
            2,
            &met,
            std::time::Duration::ZERO,
        );
        let config = a_config_with_two_gateways_naming_no_models(&one, &two);

        let listed = list(&config);

        assert_eq!(
            together.try_iter().collect::<Vec<_>>(),
            [true, true],
            "the gateways were asked one after the next"
        );
        let ids: Vec<&str> = listed["models"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["id"].as_str().expect("an id"))
            .collect();
        assert_eq!(ids, ["opus-arn", "one/one-model", "two/two-model"]);
        assert_eq!(listed["warnings"], json!([]));
    }

    /// BACKEND-64 in the window: `list` announces a `models.list.update` event for each gateway's
    /// rows as it answers, well before the slowest gateway does, rather than once every gateway has,
    /// and a final one saying so once every gateway has.
    ///
    /// The regression this rejects is an announcement held back until `list` is about to return,
    /// which is what a prior revision of this test caught: moving the `emitter.send` calls out of
    /// `settle` and into a loop run after `ask_streaming` joined every gateway made the fast
    /// gateway's event land at the same time as the slow one's, not hundreds of milliseconds before
    /// it.
    #[test]
    fn the_models_list_announces_each_gateways_rows_as_it_answers() {
        use std::io::{BufRead, BufReader, Write};

        fn a_gateway_that_answers_after(delay: std::time::Duration, id: &'static str) -> String {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut header = String::new();
                    while matches!(reader.read_line(&mut header), Ok(read) if read > 2) {
                        header.clear();
                    }
                    std::thread::sleep(delay);
                    let body = format!(r#"{{"data": [{{"id": "{id}"}}]}}"#);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).ok();
                    stream.flush().ok();
                }
            });
            address
        }

        let slow =
            a_gateway_that_answers_after(std::time::Duration::from_millis(250), "slow-model");
        let fast = a_gateway_that_answers_after(std::time::Duration::ZERO, "fast-model");
        let config = a_config_with_two_gateways_naming_no_models(&slow, &fast);

        let (seen, events) = std::sync::mpsc::channel();
        let began = std::time::Instant::now();
        let emitter = Emitter::new(Box::new(move |event: Event| {
            seen.send((event, began.elapsed())).ok();
        }));

        super::list(&config, &emitter, 7);

        let arrivals: Vec<(Value, std::time::Duration)> = events
            .try_iter()
            .map(|(event, at)| (event.data, at))
            .collect();
        let updates: Vec<&(Value, std::time::Duration)> = arrivals
            .iter()
            .filter(|(data, _)| data["request"] == 7)
            .collect();
        assert!(
            updates
                .iter()
                .all(|(data, _)| data["done"] != true || data.get("rows").is_none()),
            "a completion event carried rows: {updates:?}"
        );

        let fast_at = updates
            .iter()
            .find(|(data, _)| {
                data["rows"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|row| row["id"] == "two/fast-model"))
            })
            .map(|(_, at)| *at)
            .unwrap();
        let done_at = updates
            .iter()
            .find(|(data, _)| data["done"] == true)
            .map(|(_, at)| *at)
            .unwrap();

        assert!(
            done_at - fast_at > std::time::Duration::from_millis(100),
            "the fast gateway's announcement waited on the slow one: fast {fast_at:?}, done {done_at:?}"
        );
    }

    /// BACKEND-64 in the window: the window of the model a turn runs on is read from the gateway
    /// that serves that model alone. A turn on `two`'s model waits on `two`, takes its window, and
    /// never asks `one`.
    #[test]
    fn a_turn_in_the_window_asks_only_the_gateway_that_serves_its_model() {
        let gate = std::sync::Arc::new((std::sync::Mutex::new(0), std::sync::Condvar::new()));
        let (met, asked) = std::sync::mpsc::channel();
        // One request is all that may arrive, so a meeting of one is reached at once.
        let one = a_gateway_that_waits_for_its_peers(
            "one-model",
            &gate,
            1,
            &met,
            std::time::Duration::ZERO,
        );
        let two = a_gateway_that_waits_for_its_peers(
            "two-model",
            &gate,
            1,
            &met,
            std::time::Duration::ZERO,
        );
        let mut config = a_config_with_two_gateways_naming_no_models(&one, &two);
        assert_eq!(
            config.context_budget,
            bravebot_config::DEFAULT_CONTEXT_BUDGET
        );

        adopt_window(&mut config, Some("two/two-model"));

        assert_eq!(config.context_budget, 65_536);
        assert_eq!(
            asked.try_iter().count(),
            1,
            "a gateway that does not serve the model was asked"
        );
    }

    #[test]
    fn model_ids_are_validated_without_losing_provider_qualification() {
        assert_eq!(selection(None).unwrap(), None);
        assert_eq!(selection(Some(&Value::Null)).unwrap(), None);
        assert_eq!(
            selection(Some(&json!("openrouter/anthropic/claude-haiku-4.5"))).unwrap(),
            Some("openrouter/anthropic/claude-haiku-4.5".into())
        );
        for value in [
            json!(""),
            json!("  "),
            json!("bad\nmodel"),
            json!(42),
            json!({}),
            json!("a".repeat(1025)),
        ] {
            assert!(selection(Some(&value)).is_err());
        }
    }

    const CHATGPT_ONLY: bravebot_agent::backend::StoredAccounts =
        bravebot_agent::backend::StoredAccounts {
            chatgpt: true,
            xai: false,
        };

    fn ids(answer: &Value) -> Vec<&str> {
        answer["rows"]
            .as_array()
            .map(|rows| rows.iter().filter_map(|row| row["id"].as_str()).collect())
            .unwrap_or_default()
    }

    /// BACKEND-39 in the window: an offered listing gives its rows under the ChatGPT heading, in the
    /// shape `models.list` draws them, without a model the machine-level layer refuses.
    #[test]
    fn a_start_offers_the_accounts_listed_models_without_a_refused_one() {
        let managed = r#"{"models": {"deny": ["denied-model", "the-configured-model"]}}"#;
        let config = configured("the-configured-model", Some(managed));
        scripted_account::offer(vec![
            account_row("chatgpt/gpt-b"),
            account_row("denied-model"),
            account_row("chatgpt/gpt-a"),
        ]);
        let answer = to_start_on(&config, CHATGPT_ONLY);
        assert_eq!(scripted_account::asked(), 1);
        assert_eq!(answer["asks"], true);
        assert_eq!(
            answer["heading"],
            bravebot_i18n::t!(chatgpt_start_heading).to_string()
        );
        assert_eq!(ids(&answer), ["chatgpt/gpt-a", "chatgpt/gpt-b"]);
        let row = &answer["rows"][0];
        assert_eq!(row["provider"], "ChatGPT");
        assert_eq!(row["providerKey"], "chatgpt");
        assert_eq!(row["contextWindow"], 272_000);
        assert_eq!(answer["warnings"], json!([]));

        // Every row refused is no row at all, and nothing is asked.
        scripted_account::offer(vec![account_row("denied-model")]);
        let answer = to_start_on(&config, CHATGPT_ONLY);
        assert_eq!(answer["asks"], false);
        assert!(answer.get("rows").is_none());
    }

    /// A compiled list is not offered, as the terminal's start does not offer it: it may name a model
    /// the account cannot reach. The warning is the unreadable listing's, since no built-in list is
    /// shown.
    #[test]
    fn a_start_offers_no_compiled_row_and_says_the_listing_failed() {
        use bravebot_agent::chatgpt::AccountModels;
        scripted_account::answer(AccountModels::Compiled(vec![account_row("chatgpt/gpt-a")]));
        let answer = to_start_on(&configured("the-configured-model", None), CHATGPT_ONLY);
        assert_eq!(answer["asks"], false);
        assert_eq!(
            answer["warnings"],
            json!([bravebot_i18n::t!(
                desktop_chatgpt_models_unreadable,
                command = "bravebot auth login chatgpt"
            )
            .to_string()])
        );
        assert_eq!(
            answer["warningCommands"],
            json!(["bravebot auth login chatgpt"])
        );
    }

    /// A refused listing gives no row and the refusal's sentence, and a sign-in that ended while the
    /// listing was asked for says it ended with the command that signs in again.
    #[test]
    fn a_refused_or_ended_account_offers_nothing_and_says_why() {
        use bravebot_agent::chatgpt::AccountModels;
        use bravebot_aichat::responses::protocol::Refusal;
        let config = configured("the-configured-model", None);

        scripted_account::answer(AccountModels::Refused(Refusal::UsageLimit));
        let answer = to_start_on(&config, CHATGPT_ONLY);
        assert_eq!(answer["asks"], false);
        assert_eq!(
            answer["warnings"],
            json!([
                "Could not load models from ChatGPT because the account has reached its usage limit, so try again later."
            ])
        );
        assert_eq!(answer["warningCommands"], json!([null]));

        scripted_account::answer(AccountModels::Absent);
        let answer = to_start_on(&config, CHATGPT_ONLY);
        assert_eq!(answer["asks"], false);
        assert_eq!(
            answer["warnings"],
            json!([
                "The ChatGPT sign-in has ended, so run bravebot auth login chatgpt in a terminal to sign in again."
            ])
        );
        assert_eq!(
            answer["warningCommands"],
            json!(["bravebot auth login chatgpt"])
        );
    }

    /// An account whose listing offered nothing this machine allows says so, while the other
    /// account's rows are still offered; and either account empty alone asks nothing.
    #[test]
    fn an_empty_account_says_so_beside_the_other_accounts_rows() {
        let managed = r#"{"models": {"deny": ["denied-model"]}}"#;
        let config = configured("the-configured-model", Some(managed));
        let both = bravebot_agent::backend::StoredAccounts {
            chatgpt: true,
            xai: true,
        };
        let chatgpt_empty = bravebot_i18n::t!(desktop_chatgpt_models_empty).to_string();
        let xai_empty = bravebot_i18n::t!(desktop_xai_models_empty).to_string();

        scripted_account::offer(vec![account_row("denied-model")]);
        scripted_xai::offer(vec![xai_row("xai/grok-4.5")]);
        let answer = to_start_on(&config, both);
        assert_eq!(answer["asks"], true);
        assert_eq!(ids(&answer), ["xai/grok-4.5"]);
        assert_eq!(answer["warnings"], json!([chatgpt_empty]));
        assert_eq!(answer["warningCommands"], json!([null]));

        scripted_account::offer(vec![account_row("chatgpt/gpt-a")]);
        scripted_xai::offer(Vec::new());
        let answer = to_start_on(&config, both);
        assert_eq!(answer["asks"], true);
        assert_eq!(ids(&answer), ["chatgpt/gpt-a"]);
        assert_eq!(answer["warnings"], json!([xai_empty]));

        scripted_account::offer(Vec::new());
        let answer = to_start_on(&config, CHATGPT_ONLY);
        assert_eq!(answer["asks"], false);
        assert_eq!(answer["warnings"], json!([chatgpt_empty]));
    }

    /// An account that is not stored is not asked: where only ChatGPT's sign-in is, the xAI listing is
    /// never requested, and where neither is, nothing is.
    #[test]
    fn a_start_asks_only_the_stored_accounts() {
        let config = configured("the-configured-model", None);
        scripted_account::offer(vec![account_row("chatgpt/gpt-a")]);
        scripted_xai::offer(vec![xai_row("xai/grok-4.5")]);
        let answer = to_start_on(&config, CHATGPT_ONLY);
        assert_eq!(ids(&answer), ["chatgpt/gpt-a"]);
        assert_eq!(scripted_account::asked(), 1);
        assert_eq!(scripted_xai::asked(), 0);

        scripted_account::offer(vec![account_row("chatgpt/gpt-a")]);
        let answer = to_start_on(
            &config,
            bravebot_agent::backend::StoredAccounts {
                chatgpt: false,
                xai: true,
            },
        );
        assert_eq!(scripted_account::asked(), 0);
        assert_eq!(scripted_xai::asked(), 1);
        assert_eq!(ids(&answer), ["xai/grok-4.5"]);
        assert_eq!(
            answer["heading"],
            bravebot_i18n::t!(xai_start_heading).to_string()
        );
    }

    /// Both accounts' rows are offered under the heading that names both, ChatGPT's first, and an
    /// account that gave none says why above the other's rows.
    #[test]
    fn the_chatgpt_rows_come_before_the_xai_rows() {
        let config = configured("the-configured-model", None);
        let both = bravebot_agent::backend::StoredAccounts {
            chatgpt: true,
            xai: true,
        };
        scripted_account::offer(vec![account_row("chatgpt/zz-last-by-name")]);
        scripted_xai::offer(vec![xai_row("xai/aa-first-by-name")]);
        let answer = to_start_on(&config, both);
        assert_eq!(
            ids(&answer),
            ["chatgpt/zz-last-by-name", "xai/aa-first-by-name"]
        );
        assert_eq!(answer["rows"][1]["providerKey"], "xai");
        assert_eq!(
            answer["heading"],
            bravebot_i18n::t!(accounts_start_heading).to_string()
        );

        scripted_xai::answer(bravebot_agent::xai::AccountModels::Unlisted);
        let answer = to_start_on(&config, both);
        assert_eq!(answer["asks"], true);
        assert_eq!(ids(&answer), ["chatgpt/zz-last-by-name"]);
        assert_eq!(
            answer["heading"],
            bravebot_i18n::t!(chatgpt_start_heading).to_string()
        );
        assert_eq!(
            answer["warningCommands"],
            json!(["bravebot auth login xai"])
        );
    }
}
