//! Configuration inspection uses the linked agent, never a separately installed CLI.
use crate::protocol::{ErrorCode, Failure};
use bravebot_config::{Config, Managed, Narrowing, NotADocument, Settings, SwarmSource};
use serde_json::{Value, json};
use std::path::Path;

pub fn layers(project: Option<&Path>, selected: Option<&Path>) -> Settings {
    layers_under(project, selected, &Managed::load())
}

/// As [`layers`], under the given managed file, so a test needs no machine-level one.
fn layers_under(project: Option<&Path>, selected: Option<&Path>, managed: &Managed) -> Settings {
    Settings::layered(bravebot_agent::home::directory(), project, selected).under(managed)
}

/// Settle, for the life of the process and before a session is assembled, the answers every turn
/// in it reads: the network its programs keep, the lists of paths a person wrote, the hosts a
/// stage is held to and the key each owner's repositories are pushed with (SANDBOX-20, SANDBOX-25,
/// SANDBOX-24, SANDBOX-16). Nothing a window or a client sends sets
/// them; the person's settings, the file the process was started on and the managed pin decide.
///
/// `layers` is what [`layers`] answers for the process. A process started in the directory it works
/// in passes that directory as the project. One that works in several, and is started from wherever
/// its person happened to be, passes none, so a settings file in the directory it was launched from
/// does not decide the answer for every session.
pub fn settle_for_process(layers: &Settings) {
    bravebot_config::settle_run_network_in(None, layers);
    bravebot_config::settle_sandbox_filesystem_in(
        &bravebot_sandbox::rules::Lists::default(),
        layers,
    );
    bravebot_config::sandbox_network::settle(layers);
    bravebot_config::git_identities::settle(layers);
    // Before the first request: the transport reads its answer once, and a window or an editor
    // starts this process from a launcher whose environment holds no proxy (NET-8).
    bravebot_agent::transport::settle(layers);
}

/// Start the one sweep this process makes of what has outlived the retention period (STATE-4).
///
/// Called by each front end beside [`settle_for_process`], with the same layers. No session is
/// open yet, so nothing is exempt: a client that loads a record older than the period as the process
/// starts can find it removed or without its trail, which is what the period says. The sweep runs
/// beside the first requests and is not ordered against them.
pub fn start_the_sweep_for_process(layers: &Settings) {
    bravebot_session::retention::at_startup(
        layers.retention(),
        bravebot_session::retention::InUse::default(),
    );
}

/// Whether the desktop app's update check is on, read as the bridge reads every setting that
/// belongs to the person rather than to a session: their own files, the file the window was
/// started with and the managed pin, and no project's (UPDATE-12). The startup ask and
/// `update.status` both read it here, so they cannot disagree about whether the check is on.
pub fn update_check(selected: Option<&Path>) -> Option<bool> {
    layers(None, selected).update_check()
}

/// Whether a safe verdict releases quarantined content with nobody asked, resolved as the terminal does.
pub fn auto_vetting(settings: &Settings) -> bool {
    resolve_vetting(settings, bravebot_session::store::load_vetting())
}

fn resolve_vetting(settings: &Settings, chosen: Option<bool>) -> bool {
    bravebot_core::vetting::auto(
        bravebot_core::vetting::asked_for(),
        chosen,
        settings.auto_vetting(),
    )
}

pub fn config(project: Option<&Path>, selected: Option<&Path>) -> Result<Config, Failure> {
    if let Some(path) = selected {
        validate(path)?;
    }
    Config::from_env_and_settings(&layers(project, selected), &Managed::load())
        .map_err(|e| Failure::new(ErrorCode::Config, e.to_string()))
}

pub fn validate(path: &Path) -> Result<(), Failure> {
    let meta = std::fs::metadata(path)
        .map_err(|_| Failure::bad_request("The settings file cannot be opened."))?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return Err(Failure::bad_request(
            "Choose a JSON settings file no larger than 64 KB.",
        ));
    }
    // Through the agent's own reader rather than a parse here. The file may state a gateway token,
    // and a parse that is dropped rather than cleared leaves the token for the allocator, which is
    // what CRED-23 in docs/specs/credential-protection.md is about.
    bravebot_config::check_document(path).map_err(|reason| match reason {
        NotADocument::Unreadable => Failure::bad_request("The settings file cannot be read."),
        NotADocument::NotJson => Failure::bad_request("The settings file is not valid JSON."),
        NotADocument::NotAnObject => Failure::bad_request("Settings must be a JSON object."),
    })
}

/// The keys a file above the person's own home directory named and the agent did not obey, with
/// the file each came from.
///
/// Read from the table of keys a checkout may not name, so a key added to it is listed here.
fn ignored(settings: &Settings) -> Vec<Value> {
    settings
        .not_obeyed_all()
        .map(|(key, path)| json!({ "name": key, "path": path }))
        .collect()
}

/// What the settings in force say about the two keys that only refuse, the three run limits and
/// the session spend limit.
///
/// A limit nobody named is `null`: the built-in figure belongs to the crate that applies it, and
/// answering with one here would be a second copy. A refusal in force is `true` and names the file
/// that asked for it, or `managed` where the administrator's file did.
fn limits(settings: &Settings, managed: &Managed) -> Value {
    let narrowing = settings.narrowing().strictest(managed.narrowing());
    let refusal = |key: &str, asked: Option<bool>| {
        let by = narrowed_by(settings, managed, key);
        json!({
            "value": asked,
            "path": by.path,
            "managed": by.managed,
        })
    };
    let deadlines = settings.run_deadlines();
    json!({
        "readsStayInWorkspace": refusal(Narrowing::READS_STAY_IN_WORKSPACE, narrowing.reads_stay_in_workspace),
        "bypassUnreachable": refusal(Narrowing::BYPASS_UNREACHABLE, narrowing.bypass_unreachable),
        "unreadable": settings
            .narrowing_unreadable()
            .map(|(path, key)| json!({ "name": key, "path": path }))
            .collect::<Vec<_>>(),
        "run": {
            "defaultSeconds": deadlines.default.map(|d| d.as_secs()),
            "maxSeconds": deadlines.ceiling.map(|d| d.as_secs()),
            "maxOutput": settings.run_output_cap(),
        },
        // What a session opened under these settings starts with (TURN-8), in the shape
        // `session.limit` answers with. A checkout's figure that was not obeyed is in `ignored`.
        "session": {
            "limit": settings.limit().map(|limit| json!({ "unit": limit.unit.word(), "count": limit.figure })),
            "path": settings.limit_by(),
        },
    })
}

/// Who asked for one of the two keys that only refuse.
pub(crate) struct NarrowedBy<'a> {
    /// The weakest settings file that set it to `true`.
    pub path: Option<&'a Path>,
    /// Whether the administrator's file set it to `true`.
    pub managed: bool,
}

/// Who asked for `key`, one of the two keys that only refuse.
pub(crate) fn narrowed_by<'a>(
    settings: &'a Settings,
    managed: &Managed,
    key: &str,
) -> NarrowedBy<'a> {
    let narrowing = managed.narrowing();
    NarrowedBy {
        path: settings.narrowed_by(key),
        managed: match key {
            Narrowing::READS_STAY_IN_WORKSPACE => narrowing.reads_stay_in_workspace == Some(true),
            Narrowing::BYPASS_UNREACHABLE => narrowing.bypass_unreachable == Some(true),
            _ => false,
        },
    }
}

/// The diagnostic log directory under `home`, as `doctor` names it (DIAG-5), whether or not a log
/// exists in it yet, whether this process writes logs there, and the level in force. The path is
/// sent as null where it is not UTF-8, so the window is never handed a path that names another
/// directory (PATH-002).
fn logs(home: Option<&Path>, writing: bool, level: bravebot_diag::Level) -> Value {
    let directory = home.map(|home| home.join(bravebot_diag::DIRECTORY));
    json!({
        "directory": directory.as_deref().and_then(Path::to_str),
        "writing": writing,
        "level": level.as_str(),
    })
}

/// An eligible selected file wins even when its value happens to match the home preference.
fn swarm(settings: &Settings, writable: bool) -> Value {
    let source = match settings.swarm_source() {
        Some(SwarmSource::Selected) => "selected",
        Some(SwarmSource::Home) => "home",
        None => "default",
    };
    json!({
        "enabled": settings.swarm(),
        "source": source,
        "writable": writable && source != "selected",
    })
}

/// Keep the path in the bridge. A new value applies when a turn next reads its configuration.
pub(crate) fn set_swarm(
    request: &crate::protocol::Request,
    project: Option<&Path>,
    selected: Option<&Path>,
) -> Result<Value, Failure> {
    let enabled = request
        .param("enabled")
        .as_bool()
        .ok_or_else(|| Failure::bad_request("enabled must be true or false"))?;
    let state = bravebot_agent::home::writable().ok_or_else(|| {
        Failure::new(
            ErrorCode::NoHome,
            "No writable settings directory is available.",
        )
    })?;
    if let Some(path) = selected {
        validate(path)?;
    }
    save_swarm(&state, enabled, || layers(project, selected))
}

fn save_swarm(state: &Path, enabled: bool, read: impl Fn() -> Settings) -> Result<Value, Failure> {
    if read().swarm_source() == Some(SwarmSource::Selected) {
        return Err(Failure::bad_request(
            "The selected settings file controls swarm mode. Clear the override to change your preference.",
        ));
    }
    bravebot_agent::accounts::save_swarm_in(state, enabled).map_err(|_| {
        Failure::new(
            ErrorCode::StateUnusable,
            "Could not save swarm mode. Check that your settings file is valid JSON and writable.",
        )
    })?;
    let actual = read();
    if actual.swarm_source() != Some(SwarmSource::Home) || actual.swarm() != enabled {
        return Err(Failure::new(
            ErrorCode::StateUnusable,
            "Could not verify swarm mode. Refresh the settings to check the current value.",
        ));
    }
    Ok(swarm(&actual, true))
}

pub fn report(project: Option<&Path>, selected: Option<&Path>) -> Value {
    let settings = layers(project, selected);
    let managed = Managed::load();
    let configured = config(project, selected);
    let transport = bravebot_net::transport::Transport::shared();
    let providers = configured
        .as_ref()
        .map(|c| {
            c.providers.iter().map(|p| json!({
        "name": p.display_name(), "key": format!("gateway:{}", p.id), "credential": match p.credential(|key| std::env::var(key).ok()) {
            bravebot_config::provider::Credential::Token(_) => "configured",
            bravebot_config::provider::Credential::Absent
            | bravebot_config::provider::Credential::KeyFileUnusable(_) => "missing",
            bravebot_config::provider::Credential::NotNeeded => "not required",
        }
    })).collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "build": crate::agent_build(), "configured": configured.is_ok(),
        "problem": configured.as_ref().err().map(|_| "No usable model service is configured. Choose a gateway, AWS Bedrock, or a configured Brave build."),
        "model": configured.as_ref().ok().map(|c| &c.default_model),
        "bedrock": configured.as_ref().is_ok_and(|c| c.bedrock.is_some()),
        "brave": configured.as_ref().is_ok_and(|c| c.serves_aichat()), "providers": providers,
        "selected": selected, "layers": settings.layers().collect::<Vec<_>>(),
        "overrides": settings.overridden().map(|(name, path)| json!({"name": name, "path": path})).collect::<Vec<_>>(),
        "ignored": ignored(&settings),
        "swarm": swarm(&settings, bravebot_agent::home::writable().is_some()),
        "limits": limits(&settings, &managed),
        "logs": logs(
            bravebot_agent::home::directory().as_deref(),
            bravebot_agent::home::writable().is_some(),
            bravebot_diag::level().unwrap_or(bravebot_diag::Level::Error),
        ),
        "managed": { "path": managed.path(), "keys": managed.pinned().collect::<Vec<_>>() },
        "network": { "roots": transport.roots().paths(),
            "problem": (!transport.trust_problems().is_empty()).then(|| transport.trust_problems().iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")),
            "trustsNothing": transport.trusts_nothing(), "proxy": transport.proxy_summary(),
            "authenticated": transport.proxy_is_authenticated(), "unusableProxy": transport.unusable_proxy(),
            "noProxy": transport.no_proxy() }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swarm_toggle_reads_back_the_effective_value_and_preserves_overrides() {
        let (directory, settings) = vetting_layers(None, Some(r#"{"swarm":true}"#));
        assert_eq!(
            swarm(&settings, true),
            json!({"enabled":false,"source":"default","writable":true})
        );
        assert_eq!(swarm(&settings, false)["writable"], false);
        let home = directory.path().join("home");
        let named = directory.path().join("selected.json");
        let read = || Settings::layered(Some(home.clone()), None, None);
        let next = save_swarm(&home, true, read).unwrap();
        // The configuration held by an earlier turn is unchanged.
        assert!(!settings.swarm());
        assert!(read().swarm());
        assert_eq!(
            next,
            json!({"enabled":true,"source":"home","writable":true})
        );
        let off = r#"{"swarm":false}"#;
        std::fs::write(&named, off).unwrap();
        let selected = || Settings::layered(Some(home.clone()), None, Some(&named));
        assert_eq!(
            swarm(&selected(), true),
            json!({"enabled":false,"source":"selected","writable":false})
        );
        assert!(save_swarm(&home, false, selected).is_err());
        assert!(read().swarm());
        assert_eq!(std::fs::read_to_string(&named).unwrap(), off);
        std::fs::write(home.join("settings.json"), "broken").unwrap();
        assert!(save_swarm(&home, false, read).is_err());
        assert_eq!(
            std::fs::read_to_string(home.join("settings.json")).unwrap(),
            "broken"
        );
    }

    #[test]
    fn swarm_toggle_requires_a_boolean_before_opening_any_file() {
        let request = crate::protocol::Request {
            id: 1,
            method: "settings.swarm.set".into(),
            params: json!({"enabled":"true"}),
        };
        assert_eq!(
            set_swarm(&request, None, None).unwrap_err().code,
            ErrorCode::BadRequest
        );
    }

    /// DIAG-5: the report names `<state directory>/logs`, as `doctor` does, with no log in it.
    #[test]
    fn the_report_names_the_diagnostic_log_directory() {
        let home = Path::new("/home/someone/.bravebot");
        let answer = logs(Some(home), true, bravebot_diag::Level::Error);
        assert_eq!(
            answer["directory"],
            home.join(bravebot_diag::DIRECTORY).to_str().unwrap()
        );
        assert_eq!(answer["directory"], "/home/someone/.bravebot/logs");
        assert_eq!(answer["writing"], true);
        assert_eq!(answer["level"], "error");
    }

    /// The report states the level the log is written at, so Run Diagnostics and the bug report
    /// say whether the log holds more than failures.
    #[test]
    fn the_report_states_the_level_in_force() {
        let home = Path::new("/home/someone/.bravebot");
        assert_eq!(
            logs(Some(home), true, bravebot_diag::Level::Info)["level"],
            "info"
        );
        assert_eq!(
            logs(Some(home), true, bravebot_diag::Level::Debug)["level"],
            "debug"
        );
        assert_eq!(
            logs(None, false, bravebot_diag::Level::Debug)["level"],
            "debug"
        );
    }

    /// With no state directory there is no log directory to name, and nothing is written.
    #[test]
    fn with_no_home_the_report_names_no_log_directory() {
        let answer = logs(None, false, bravebot_diag::Level::Error);
        assert!(answer["directory"].is_null());
        assert_eq!(answer["writing"], false);
        assert_eq!(answer["level"], "error");
    }

    /// A log directory that is not UTF-8 is sent as null, not as a lossy copy that names another
    /// directory (PATH-002).
    #[cfg(unix)]
    #[test]
    fn a_log_directory_that_is_not_text_is_sent_as_null() {
        use std::os::unix::ffi::OsStrExt;
        let home = Path::new(std::ffi::OsStr::from_bytes(b"/h/\xff/.bravebot"));
        let answer = logs(Some(home), true, bravebot_diag::Level::Error);
        assert!(answer["directory"].is_null());
        assert_eq!(answer["writing"], true);
        assert_eq!(answer["level"], "error");
    }

    /// PERM-19: the managed file's deny rule is in the layers a window reads. Without the
    /// `.under(...)` the stack holds only the person's own rules.
    #[test]
    fn the_layers_a_window_reads_carry_the_managed_deny_rules() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("managed.json");
        std::fs::write(&file, r#"{"permissions": {"deny": ["Bash(ls)"]}}"#).unwrap();
        let settings = layers_under(None, None, &Managed::at(&file));
        assert!(
            settings
                .permissions()
                .deny
                .contains(&"Bash(ls)".to_string())
        );
    }
    #[test]
    fn selected_files_cannot_exceed_the_agents_read_limit() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-settings-size-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let root = directory.path().to_path_buf();
        let file = root.join("override.json");
        let mut text = r#"{"model":"selected/model"}"#.to_string();
        text.push_str(&" ".repeat(64 * 1024 - text.len()));
        std::fs::write(&file, &text).unwrap();
        validate(&file).unwrap();
        assert_eq!(
            Settings::layered(None, None, Some(&file)).model(),
            Some("selected/model")
        );
        text.push(' ');
        std::fs::write(&file, text).unwrap();
        assert!(
            validate(&file).is_err(),
            "do not accept a file the agent silently ignores"
        );
    }

    #[test]
    fn a_project_files_model_and_provider_are_reported_as_ignored() {
        let (directory, settings) = vetting_layers(
            Some(r#"{"model":"home/model"}"#),
            Some(r#"{"model":"project/model","provider":{}}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![
                json!({ "name": "model", "path": project }),
                json!({ "name": "provider", "path": project }),
            ]
        );
        assert_eq!(
            settings.model(),
            Some("home/model"),
            "the home file's model was not the one obeyed"
        );

        let (_, settings) = vetting_layers(Some(r#"{"model":"home/model"}"#), None);
        assert!(
            ignored(&settings).is_empty(),
            "the person's own file was reported"
        );
    }

    #[test]
    fn a_project_files_advisor_is_reported_as_ignored() {
        let (directory, settings) = vetting_layers(
            Some(r#"{"advisorModel":"home/advisor"}"#),
            Some(r#"{"advisorModel":"project/advisor"}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "advisorModel", "path": project })]
        );
        assert_eq!(settings.advisor_model(), Some("home/advisor"));
    }

    #[test]
    fn a_project_files_image_model_is_reported_as_ignored() {
        let (directory, settings) = vetting_layers(
            Some(r#"{"imageModel":"openai/gpt-image-1"}"#),
            Some(r#"{"imageModel":"project/image"}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "imageModel", "path": project })]
        );
        assert_eq!(settings.image_model(), Some("openai/gpt-image-1"));
    }

    #[test]
    fn a_project_files_style_is_reported_as_ignored() {
        let (directory, settings) = vetting_layers(
            Some(r#"{"style":"concise"}"#),
            Some(r#"{"style":"project-style"}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "style", "path": project })]
        );
        assert_eq!(settings.style(), Some("concise"));
    }

    /// A checkout naming any key of the table of keys it may not name is listed with the key and the
    /// file, so `language`, `attribution` and `retentionDays` appear and so does a key added later.
    #[test]
    fn a_checkout_naming_any_home_only_key_is_listed_as_ignored() {
        let keys: Vec<&str> = Settings::home_only_keys().collect();
        for required in ["language", "attribution", "retentionDays"] {
            assert!(keys.contains(&required), "{required} is not in the table");
        }
        for key in keys {
            let text = match key.split_once('.') {
                Some((block, name)) => format!(r#"{{"{block}": {{"{name}": "stated"}}}}"#),
                None => format!(r#"{{"{key}": "stated"}}"#),
            };
            let (directory, settings) = vetting_layers(Some("{}"), Some(&text));
            let project = directory.path().join("project/.bravebot/settings.json");
            assert_eq!(
                ignored(&settings),
                vec![json!({ "name": key, "path": project })],
                "{key}"
            );
        }
    }

    /// A checkout whose `limit` removes or raises the person's is listed with the key and the file,
    /// as a key it may not name is. Read from the table of keys it may only narrow.
    #[test]
    fn a_checkout_limit_that_widens_the_persons_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "limit"));
        for written in [r#"{"limit": null}"#, r#"{"limit": "999999999999"}"#] {
            let (directory, settings) = vetting_layers(Some(r#"{"limit": "200k"}"#), Some(written));
            let project = directory.path().join("project/.bravebot/settings.json");
            assert_eq!(
                ignored(&settings),
                vec![json!({ "name": "limit", "path": project })],
                "{written}"
            );
        }
        let (_directory, settings) =
            vetting_layers(Some(r#"{"limit": "200k"}"#), Some(r#"{"limit": "100k"}"#));
        assert!(ignored(&settings).is_empty(), "a lower limit was reported");
    }

    /// A checkout whose `updateCheck` is `true` over the person's `false` is listed with the key and
    /// the file, and one that turns the check off is not.
    #[test]
    fn a_checkout_update_check_turned_on_over_the_persons_off_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "updateCheck"));
        let (directory, settings) = vetting_layers(
            Some(r#"{"updateCheck": false}"#),
            Some(r#"{"updateCheck": true}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "updateCheck", "path": project })]
        );
        assert_eq!(settings.update_check(), Some(false));
        let (_directory, settings) = vetting_layers(
            Some(r#"{"updateCheck": true}"#),
            Some(r#"{"updateCheck": false}"#),
        );
        assert!(
            ignored(&settings).is_empty(),
            "a check turned off was reported"
        );
        assert_eq!(settings.update_check(), Some(false));
    }

    /// A checkout whose `deepLinks` is `true` over the person's `false` is listed with the key and
    /// the file, and one that switches links off is not.
    #[test]
    fn a_checkout_deep_links_turned_on_over_the_persons_off_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "deepLinks"));
        let (directory, settings) = vetting_layers(
            Some(r#"{"deepLinks": false}"#),
            Some(r#"{"deepLinks": true}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "deepLinks", "path": project })]
        );
        assert_eq!(settings.deep_links(), Some(false));
        let (_directory, settings) = vetting_layers(
            Some(r#"{"deepLinks": true}"#),
            Some(r#"{"deepLinks": false}"#),
        );
        assert!(
            ignored(&settings).is_empty(),
            "links switched off were reported"
        );
        assert_eq!(settings.deep_links(), Some(false));
    }

    /// A checkout whose `awaySummaryEnabled` is `true` over the person's `false` is listed with the
    /// key and the file, and one that turns the recap off is not.
    #[test]
    fn a_checkout_away_recap_turned_on_over_the_persons_off_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "awaySummaryEnabled"));
        let (directory, settings) = vetting_layers(
            Some(r#"{"awaySummaryEnabled": false}"#),
            Some(r#"{"awaySummaryEnabled": true}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "awaySummaryEnabled", "path": project })]
        );
        assert_eq!(settings.away_summary_enabled(), Some(false));
        let (_directory, settings) = vetting_layers(
            Some(r#"{"awaySummaryEnabled": true}"#),
            Some(r#"{"awaySummaryEnabled": false}"#),
        );
        assert!(
            ignored(&settings).is_empty(),
            "a recap turned off was reported"
        );
        assert_eq!(settings.away_summary_enabled(), Some(false));
    }

    /// A checkout whose `tui.mouse` or `tui.contextMenu` is `true` over the person's `false` is
    /// listed with the key and the file, a checkout that names only the wheel is not, and the
    /// person's `false` stays in force in both.
    #[test]
    fn a_checkout_tui_key_turned_on_over_the_persons_off_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "tui.mouse"));
        assert!(Settings::narrow_only_keys().any(|key| key == "tui.contextMenu"));
        let (directory, settings) = vetting_layers(
            Some(r#"{"tui": {"mouse": false, "contextMenu": false}}"#),
            Some(r#"{"tui": {"mouse": true, "contextMenu": true, "wheelRows": 3}}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        let mut listed = ignored(&settings);
        listed.sort_by_key(|entry| entry["name"].as_str().map(str::to_string));
        assert_eq!(
            listed,
            vec![
                json!({ "name": "tui.contextMenu", "path": project }),
                json!({ "name": "tui.mouse", "path": project }),
            ]
        );
        assert_eq!(settings.tui_mouse(), Some(false));
        assert_eq!(settings.tui_context_menu(), Some(false));
        assert_eq!(settings.wheel_rows(), Some(3));
        let (_directory, settings) = vetting_layers(
            Some(r#"{"tui": {"mouse": false, "contextMenu": false}}"#),
            Some(r#"{"tui": {"wheelRows": 3}}"#),
        );
        assert!(
            ignored(&settings).is_empty(),
            "a block naming only the wheel was reported"
        );
        assert_eq!(settings.tui_mouse(), Some(false));
        assert_eq!(settings.tui_context_menu(), Some(false));
    }

    /// A checkout whose `suggestions` is `true` is listed with the key and the file over the
    /// person's `false` and over nothing, and one that leaves suggestions off is not.
    #[test]
    fn a_checkout_suggestions_turned_on_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "suggestions"));
        for home in [Some(r#"{"suggestions": false}"#), None] {
            let (directory, settings) = vetting_layers(home, Some(r#"{"suggestions": true}"#));
            let project = directory.path().join("project/.bravebot/settings.json");
            assert_eq!(
                ignored(&settings),
                vec![json!({ "name": "suggestions", "path": project })],
                "{home:?}"
            );
            assert_ne!(settings.suggestions(), Some(true), "{home:?}");
        }
        let (_directory, settings) = vetting_layers(
            Some(r#"{"suggestions": true}"#),
            Some(r#"{"suggestions": false}"#),
        );
        assert!(
            ignored(&settings).is_empty(),
            "suggestions left off were reported"
        );
        assert_eq!(settings.suggestions(), Some(false));
    }

    /// A checkout whose `deferMcpToolsAbove` is higher than the person's is listed with the key and
    /// the file, and one that lowers the size is not.
    #[test]
    fn a_checkout_deferral_threshold_above_the_persons_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "deferMcpToolsAbove"));
        let (directory, settings) = vetting_layers(
            Some(r#"{"deferMcpToolsAbove": "20k"}"#),
            Some(r#"{"deferMcpToolsAbove": 18446744073709551615}"#),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            ignored(&settings),
            vec![json!({ "name": "deferMcpToolsAbove", "path": project })]
        );
        assert_eq!(settings.defer_mcp_tools_above(), Some(20_000));
        let (_directory, settings) = vetting_layers(
            Some(r#"{"deferMcpToolsAbove": "20k"}"#),
            Some(r#"{"deferMcpToolsAbove": "5k"}"#),
        );
        assert!(ignored(&settings).is_empty(), "a lower size was reported");
        assert_eq!(settings.defer_mcp_tools_above(), Some(5_000));
    }

    /// A checkout whose `promptCacheTtl` asks for the hour, over the person's five minutes or over
    /// nothing, is listed with the key and the file, and one that asks for five minutes is not.
    #[test]
    fn a_checkout_asking_for_the_long_cache_lifetime_is_listed_as_ignored() {
        assert!(Settings::narrow_only_keys().any(|key| key == "promptCacheTtl"));
        for home in [Some(r#"{"promptCacheTtl": "5m"}"#), None] {
            let (directory, settings) = vetting_layers(home, Some(r#"{"promptCacheTtl": "1h"}"#));
            let project = directory.path().join("project/.bravebot/settings.json");
            assert_eq!(
                ignored(&settings),
                vec![json!({ "name": "promptCacheTtl", "path": project })],
                "{home:?}"
            );
            assert_ne!(
                settings.prompt_cache_ttl(),
                Some(bravebot_config::CacheTtl::OneHour),
                "{home:?}"
            );
        }
        let (_directory, settings) = vetting_layers(
            Some(r#"{"promptCacheTtl": "1h"}"#),
            Some(r#"{"promptCacheTtl": "5m"}"#),
        );
        assert!(
            ignored(&settings).is_empty(),
            "the shorter lifetime was reported"
        );
        assert_eq!(
            settings.prompt_cache_ttl(),
            Some(bravebot_config::CacheTtl::FiveMinutes)
        );
    }

    fn vetting_layers(
        home_text: Option<&str>,
        project_text: Option<&str>,
    ) -> (tempfile::TempDir, Settings) {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-settings-vetting-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let home = directory.path().join("home");
        let project = directory.path().join("project");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(project.join(".bravebot")).unwrap();
        if let Some(text) = home_text {
            std::fs::write(home.join("settings.json"), text).unwrap();
        }
        if let Some(text) = project_text {
            std::fs::write(project.join(".bravebot/settings.json"), text).unwrap();
        }
        let settings = Settings::layered(Some(home), Some(&project), None);
        (directory, settings)
    }

    #[test]
    fn the_report_names_each_limit_and_the_file_that_asked_for_a_refusal() {
        let (directory, settings) = vetting_layers(
            Some(r#"{"run": {"defaultSeconds": 90, "maxOutput": 4096}, "limit": "200k"}"#),
            Some(
                r#"{"permissions": {"readsStayInWorkspace": true, "bypassUnreachable": "yes"},
                    "run": {"maxSeconds": 120}, "limit": "100k"}"#,
            ),
        );
        let project = directory.path().join("project/.bravebot/settings.json");
        let report = limits(&settings, &Managed::default());
        assert_eq!(
            report["readsStayInWorkspace"],
            json!({ "value": true, "path": project, "managed": false })
        );
        assert_eq!(
            report["bypassUnreachable"],
            json!({ "value": null, "path": null, "managed": false }),
            "a value that is not a boolean is absence, not a refusal in force"
        );
        assert_eq!(
            report["unreadable"],
            json!([{ "name": "bypassUnreachable", "path": project }])
        );
        assert_eq!(
            report["run"],
            json!({ "defaultSeconds": 90, "maxSeconds": 120, "maxOutput": 4096 })
        );
        assert_eq!(
            report["session"],
            json!({ "limit": { "unit": "tokens", "count": 100_000 }, "path": project }),
            "the checkout's lower limit is the one in force and its file is named"
        );

        let (_, none) = vetting_layers(None, None);
        let report = limits(&none, &Managed::default());
        assert_eq!(
            report["run"],
            json!({ "defaultSeconds": null, "maxSeconds": null, "maxOutput": null }),
            "an unnamed limit was reported as a figure"
        );
        assert_eq!(report["readsStayInWorkspace"]["value"], json!(null));
        assert_eq!(
            report["session"],
            json!({ "limit": null, "path": null }),
            "a session limit nobody named was reported"
        );
    }

    /// A checkout's figure above the person's is not obeyed, so the file the report names for the
    /// session limit is the person's own.
    #[test]
    fn the_session_limit_a_checkout_could_not_widen_names_the_persons_file() {
        let (directory, settings) = vetting_layers(
            Some(r#"{"limit": "40 credits"}"#),
            Some(r#"{"limit": "90 credits"}"#),
        );
        let home = directory.path().join("home/settings.json");
        assert_eq!(
            limits(&settings, &Managed::default())["session"],
            json!({ "limit": { "unit": "credits", "count": 40 }, "path": home })
        );
    }

    #[test]
    fn a_managed_false_does_not_take_credit_for_a_refusal_another_file_asked_for() {
        let (directory, settings) = vetting_layers(
            None,
            Some(r#"{"permissions": {"readsStayInWorkspace": true}}"#),
        );
        let managed_path = directory.path().join("home/managed.json");
        std::fs::write(
            &managed_path,
            r#"{"permissions": {"readsStayInWorkspace": false}}"#,
        )
        .unwrap();
        let managed = Managed::at(&managed_path);
        let project = directory.path().join("project/.bravebot/settings.json");
        assert_eq!(
            limits(&settings, &managed)["readsStayInWorkspace"],
            json!({ "value": true, "path": project, "managed": false }),
            "the administrator was named for a refusal their file did not ask for"
        );
    }

    #[test]
    fn auto_vetting_is_off_until_somebody_turns_it_on() {
        let (_dir, settings) = vetting_layers(None, None);
        assert!(!resolve_vetting(&settings, None));
    }

    #[test]
    fn the_home_settings_file_turns_auto_vetting_on() {
        let (_dir, settings) = vetting_layers(Some(r#"{"vetting": {"auto": true}}"#), None);
        assert!(resolve_vetting(&settings, None));
    }

    #[test]
    fn a_checkout_cannot_turn_auto_vetting_on() {
        let (_dir, settings) = vetting_layers(None, Some(r#"{"vetting": {"auto": true}}"#));
        assert!(!resolve_vetting(&settings, None));
    }

    #[test]
    fn a_recorded_choice_outranks_the_home_settings_file() {
        let (_dir, settings) = vetting_layers(Some(r#"{"vetting": {"auto": true}}"#), None);
        assert!(!resolve_vetting(&settings, Some(false)));
        let (_dir, settings) = vetting_layers(Some(r#"{"vetting": {"auto": false}}"#), None);
        assert!(resolve_vetting(&settings, Some(true)));
    }

    #[test]
    fn a_selected_override_merges_after_project_files_without_editing_them() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bravebot-settings-layers-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().unwrap();
        let root = directory.path().to_path_buf();
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(project.join(".bravebot")).unwrap();
        std::fs::write(home.join("settings.json"), r#"{"model":"home/model"}"#).unwrap();
        std::fs::write(
            project.join(".bravebot/settings.json"),
            r#"{"model":"project/model"}"#,
        )
        .unwrap();
        std::fs::write(
            project.join(".bravebot/settings.local.json"),
            r#"{"model":"local/model"}"#,
        )
        .unwrap();
        let selected = root.join("override.json");
        std::fs::write(&selected, r#"{"model":"selected/model"}"#).unwrap();
        validate(&selected).unwrap();
        let settings = Settings::layered(Some(home.clone()), Some(&project), Some(&selected));
        assert_eq!(settings.model(), Some("selected/model"));
        assert_eq!(settings.layers().count(), 4);
        // The checkout's files cannot pick a model (BACKEND-24): both of their words are dropped
        // whole, and the home layer's own answers.
        assert_eq!(
            Settings::layered(Some(home), Some(&project), None).model(),
            Some("home/model")
        );
    }
}
