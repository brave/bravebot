//! `bravebot doctor`: the report of how this build and machine are configured, and the functions
//! that build each of its sections.

use crate::exit::{Ending, fail};
use crate::flags::sandbox_refusal;
use crate::model::{how_to_configure_a_model, managed_refusal, model_for_this_run};
use crate::workspace::{confinement_name, current_workspace, unattended_trust_with};
use crate::{auth, import, mcp, progress};
use bravebot_agent::Workspace;
use bravebot_agent::chatgpt::AccountFile;
use bravebot_config::{Config, Managed, env_var};
use bravebot_i18n::t;
use bravebot_net::Transport;
use bravebot_net::transport::{
    CERTIFICATE_DIRECTORY, CERTIFICATE_FILE, PROXY_VARIABLES, TrustRoots,
};
use bravebot_sandbox::SandboxError;
use bravebot_sandbox::policy::Capabilities;
use std::path::Path;
use std::process::ExitCode;

/// The line `doctor` gives the sandbox mode: which it is and where it was chosen, or what the
/// managed file refuses.
///
/// Resolved as a session would be, `flag` being the `--sandbox` this run was given, so a flag is
/// named as the choice in force and one the managed floor refuses is reported as the refusal it
/// is, which is what lets a person holding it read what the machine pins.
pub(crate) fn sandbox_mode_line(
    settings: &bravebot_config::Settings,
    managed: &Managed,
    flag: Option<bravebot_sandbox::SandboxMode>,
) -> Result<String, String> {
    use bravebot_config::sandbox::{Source, resolve};
    let label = t!(doctor_sandbox_mode);
    match resolve(flag, settings, managed) {
        Ok(choice) => {
            let detail = match choice.source {
                Source::Default => {
                    t!(doctor_sandbox_default, mode = choice.mode.name())
                }
                Source::Flag => {
                    t!(session_sandbox_from_flag, mode = choice.mode.name())
                }
                Source::File(path) | Source::Managed(path) => t!(
                    doctor_sandbox_from,
                    mode = choice.mode.name(),
                    path = progress::printable_path(&path)
                ),
            };
            Ok(aligned(label, detail, DETAIL))
        }
        Err(refused) => Err(sandbox_refusal(&refused)),
    }
}

/// Which of two endings a report that found both ends on.
///
/// `doctor` does not stop at the first problem, the whole picture being what somebody runs it
/// for, so the ending is accumulated across the report rather than returned by the line that
/// found one. A later problem is not a more important one and a count of problems is not a
/// status, so the rule is which of the two a caller can do something with: CLI-6's row 3 names
/// what to go and fix, and its row 1 is the catch-all that names nothing. A machine whose
/// configuration cannot be used and whose platform confines nothing is one where the
/// configuration is the thing to change, so the report ends on row 3.
pub(crate) fn ends_on(found: Ending, also: Ending) -> Ending {
    match (found, also) {
        (Ending::Configuration, _) | (_, Ending::Configuration) => Ending::Configuration,
        (Ending::Done, other) | (other, Ending::Done) => other,
        (kept, _) => kept,
    }
}

/// Say something `doctor` found that the report itself has no line for, and record its ending.
///
/// For the two problems the report cannot state: one that stopped it before the configuration
/// section printed anything, and one there is no section for because a platform offering no
/// confinement has no capabilities to describe. Everything else wrong with a machine is a line
/// the report already prints, and saying it a second time here would put the same sentence on
/// both streams.
///
/// It leaves through [`fail`], which is what makes CLI-6's identifier a property of one function
/// rather than of every place a report can go wrong.
///
/// The problem is drawn through [`crate::progress::printable_lines`] (LAYER-3), because the
/// configuration's can quote an endpoint value an environment variable or a settings file chose.
fn doctor_found(ending: &mut Ending, found: Ending, problem: impl std::fmt::Display) {
    let _ = fail(
        found,
        crate::progress::printable_lines(&problem.to_string()),
    );
    *ending = ends_on(*ending, found);
}

/// Every settings layer that tried to declare an MCP server (SERVERS-1).
///
/// A failure rather than a note: whoever wrote the entry believes a server is configured, and
/// nothing reads it, since the one file that declares a server is `~/.bravebot/mcp.json`. Named by
/// key and file only, because the entry may hold an argv and the values of variables.
fn report_mcp_declared(settings: &bravebot_config::Settings, ending: &mut Ending) {
    for (path, key) in settings.mcp_declared() {
        *ending = ends_on(*ending, Ending::Failed);
        fact(
            t!(doctor_settings_ignored),
            t!(
                doctor_settings_mcp_declared,
                key = mcp::shown(key),
                path = progress::printable_path(path)
            ),
        );
    }
}

/// One line per skill whose file declares a key nothing here reads.
///
/// Such a key stops nothing: the skill loads with it ignored, which is what lets one directory serve
/// more than one agent. What it needs is to be said somewhere, because its author believes the line
/// is in force and no session tells them otherwise (SKILL-16). Here rather than in a session notice,
/// because almost every skill written for another agent carries one and a line repeated every turn
/// about something that is working is how a notice stops being read.
///
/// The set is read the way a turn starting in this directory would read it, through the same gate,
/// the same trust map and the same rules, so no skill a turn would drop is named and one it would
/// offer is. A project whose directory nobody has vouched for offers none, which is not silence
/// about a mistake: it is the answer a session there would give too.
///
/// Nothing is said about a skill whose every key is read, which is the ordinary case, so a report on
/// a machine with nothing to fix carries no skills section at all.
fn skill_keys_unread(
    workspace: &Workspace,
    home: Option<&Path>,
    trust: bravebot_core::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
) -> Vec<String> {
    let sink = &mut bravebot_core::event::NullSink;
    bravebot_agent::skills::resolved(workspace, home, trust, permissions, sink)
        .iter()
        .filter(|skill| !skill.unread.is_empty())
        .map(|skill| {
            // skill.origin holds the skill directory's name and each unread key is read off its
            // frontmatter unchanged, so both are drawn through printable the way every other
            // piece of a checkout's own text shown by this command already is (LAYER-3, CLI-7).
            let keys: Vec<String> = skill
                .unread
                .iter()
                .map(|key| progress::printable(key))
                .collect();
            aligned(
                t!(doctor_skill_key_unread),
                t!(
                    doctor_skill_keys_unread,
                    skill = progress::printable(&skill.origin),
                    count = skill.unread.len() as i64,
                    keys = keys.join(", ")
                ),
                FACT,
            )
        })
        .collect()
}

/// One line per delegate definition whose file declares a key nothing here reads.
///
/// The definition loads with the key ignored, as a skill does, and its author believes the line is
/// in force. For `disallowedTools` and `permissionMode` that belief is a delegate written to be
/// read-only that is not (DELEGATE-19). The set is resolved as a turn starting in this directory
/// resolves it, so a definition a turn would drop is not named.
fn definition_keys_unread(
    workspace: &Workspace,
    home: Option<&Path>,
    trust: bravebot_core::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
) -> Vec<String> {
    let sink = &mut bravebot_core::event::NullSink;
    bravebot_agent::agents::resolved(workspace, home, trust, permissions, sink)
        .iter()
        .filter(|definition| !definition.unread_keys().is_empty())
        .map(|definition| {
            // Both the origin and the keys are the checkout's own text, so they are drawn through
            // printable as every other piece of it shown by this command is (LAYER-3, CLI-7).
            let keys: Vec<String> = definition
                .unread_keys()
                .iter()
                .map(|key| progress::printable(key))
                .collect();
            aligned(
                t!(doctor_skill_key_unread),
                t!(
                    doctor_definition_keys_unread,
                    definition = progress::printable(definition.origin()),
                    count = definition.unread_keys().len() as i64,
                    keys = keys.join(", ")
                ),
                FACT,
            )
        })
        .collect()
}

/// One line for each of the other agents' skill directories in the home directory that exists and
/// that `sharedSkillDirectories` does not name, so the person can see it was found and left alone
/// (INSTR-17).
fn shared_skill_directories_left_alone(workspace: &Workspace) -> Vec<String> {
    bravebot_agent::skills::shared_directories_not_read(workspace)
        .into_iter()
        .map(|directory| {
            aligned(
                t!(doctor_skill_key_unread),
                t!(doctor_skills_shared_not_read, directory = directory),
                FACT,
            )
        })
        .collect()
}

/// The trust map a session starting in this directory would open with, without asking anybody.
///
/// A kept yes answers here as it answers there (TRUST-23); anything else is a directory
/// nothing has vouched for, which is what an unanswered question leaves. Nothing is written and
/// nobody is asked: `doctor` changes nothing and puts no question.
fn trust_already_answered(root: &Path) -> bravebot_core::TrustStore {
    unattended_trust_with(
        bravebot_agent::home::directory().as_deref(),
        bravebot_agent::home::profile().as_deref(),
        root,
        false,
    )
    .0
}

/// What `doctor` says about each entry of the four filesystem lists: the entry with the file or
/// flag that wrote it, and for one that is not in force, why.
///
/// `capabilities` is what the backend a stage would run under reports, so an entry that backend
/// cannot hold back is reported as the refusal a stage meets and not as one in force.
pub(crate) fn sandbox_filesystem_lines(
    rules: &bravebot_sandbox::rules::Rules,
    directory: &Path,
    capabilities: Option<&Capabilities>,
) -> Vec<String> {
    let source = |entry: &bravebot_sandbox::rules::Entry| match &entry.by {
        Some(path) => progress::printable_path(path),
        None => t!(doctor_sandbox_filesystem_source_flag).to_string(),
    };
    bravebot_agent::permissions::filesystem_standing(rules, directory, capabilities)
        .into_iter()
        .map(|(item, why)| match why {
            None => t!(
                doctor_sandbox_filesystem_entry,
                key = item.list.key(),
                path = progress::printable(&item.entry.path),
                source = source(&item.entry)
            ),
            Some(reason) => t!(
                doctor_sandbox_filesystem_refused,
                key = item.list.key(),
                path = progress::printable(&item.entry.path),
                reason = reason,
                source = source(&item.entry)
            ),
        })
        .collect()
}

/// One fact line under `label` for each item, said by `say`. The caller names the message in
/// `say`, so each is still named where it is used.
fn each<T>(label: impl AsRef<str>, items: impl IntoIterator<Item = T>, say: impl Fn(T) -> String) {
    for item in items {
        fact(label.as_ref(), say(item));
    }
}

/// `each` under `doctor_settings_ignored`, for the settings that name only the file that held them.
fn ignored<'a>(paths: impl IntoIterator<Item = &'a Path>, say: impl Fn(String) -> String) {
    each(t!(doctor_settings_ignored), paths, |path| {
        say(progress::printable_path(path))
    });
}

/// The line for a file that named `key`, a key of the table of keys a checkout may not name, said
/// in that key's own message. A key the table gains and this match does not name is said in the
/// general one, so it is reported before anyone writes its own words.
fn home_only_line(key: &str, path: String) -> String {
    match key {
        "provider" => t!(doctor_settings_provider_ignored, path = path),
        "model" => t!(doctor_settings_model_ignored, path = path),
        "advisorModel" => t!(doctor_settings_advisor_ignored, path = path),
        "imageModel" => t!(doctor_settings_image_model_ignored, path = path),
        "imageGif" => t!(doctor_settings_image_gif_ignored, path = path),
        "fallbackModel" => t!(doctor_settings_fallback_ignored, path = path),
        "summaryModel" => t!(doctor_settings_summary_ignored, path = path),
        "planModel" => t!(doctor_settings_plan_ignored, path = path),
        "processorModel" => t!(doctor_settings_processor_ignored, path = path),
        "commitMessage" => t!(doctor_settings_commit_message_ignored, path = path),
        "voice" => t!(doctor_settings_voice_ignored, path = path),
        "agent" => t!(doctor_settings_agent_ignored, path = path),
        "style" => t!(doctor_settings_style_ignored, path = path),
        "sharedSkillDirectories" => {
            t!(
                doctor_settings_shared_skill_directories_ignored,
                path = path
            )
        }
        "retrieval" => t!(doctor_settings_retrieval_ignored, path = path),
        "language" => t!(doctor_settings_language_ignored, path = path),
        "retentionDays" => t!(doctor_settings_retention_ignored, path = path),
        "tipOfTheDay" => t!(doctor_settings_tip_of_the_day_ignored, path = path),
        "quarantine.enabled" => t!(doctor_settings_quarantine_ignored, path = path),
        "privateValues" => t!(doctor_settings_private_values_ignored, path = path),
        "autoMode.environment" => t!(doctor_settings_auto_environment_ignored, path = path),
        "references" => t!(doctor_settings_references_ignored, path = path),
        "attribution" => t!(doctor_settings_attribution_ignored, path = path),
        "askIdleSeconds" => t!(doctor_settings_ask_idle_ignored, path = path),
        "permissions.startInAuto" => t!(doctor_settings_start_in_auto_ignored, path = path),
        "acp.slashCommands" => t!(doctor_settings_slash_commands_ignored, path = path),
        "run.scrubEnv" => t!(doctor_settings_scrub_env_ignored, path = path),
        "webSearch.keyFile" => t!(doctor_settings_web_search_key_file_ignored, path = path),
        "webSearch.env" => t!(doctor_settings_web_search_env_ignored, path = path),
        "limit" => t!(doctor_settings_limit_ignored, path = path),
        "limitAskPercentLeft" => t!(doctor_settings_limit_ask_percent_left_ignored, path = path),
        "updateCheck" => t!(doctor_settings_update_check_ignored, path = path),
        "deepLinks" => t!(doctor_settings_deep_links_ignored, path = path),
        "suggestions" => t!(doctor_settings_suggestions_ignored, path = path),
        "awaySummaryEnabled" => t!(doctor_settings_away_summary_ignored, path = path),
        "tui.mouse" => t!(doctor_settings_tui_mouse_ignored, path = path),
        "tui.contextMenu" => t!(doctor_settings_tui_context_menu_ignored, path = path),
        "deferMcpToolsAbove" => t!(doctor_settings_defer_mcp_tools_ignored, path = path),
        "promptCacheTtl" => t!(doctor_settings_prompt_cache_ttl_ignored, path = path),
        "swarm" => t!(doctor_settings_swarm_ignored, path = path),
        "swarmMessageAllowance" => {
            t!(doctor_settings_swarm_message_allowance_ignored, path = path)
        }
        "maxDelegateDepth" => t!(doctor_settings_max_delegate_depth_ignored, path = path),
        "maxDelegateRounds" => t!(doctor_settings_max_delegate_rounds_ignored, path = path),
        "swarmMessagesPerTask" => {
            t!(doctor_settings_swarm_messages_per_task_ignored, path = path)
        }
        "swarmMessagesHeldUnread" => {
            t!(
                doctor_settings_swarm_messages_held_unread_ignored,
                path = path
            )
        }
        "swarmMessageCharacters" => {
            t!(
                doctor_settings_swarm_message_characters_ignored,
                path = path
            )
        }
        "resourcePools" => t!(doctor_settings_resource_pools_ignored, path = path),
        "modelNames" => t!(doctor_settings_model_names_ignored, path = path),
        other if bravebot_config::Settings::narrow_only_keys().any(|key| key == other) => {
            t!(doctor_settings_narrowed_ignored, key = other, path = path)
        }
        other => t!(doctor_settings_home_only_ignored, key = other, path = path),
    }
}

/// One line for each file that named a key of the table of keys a checkout may not name.
fn home_only_lines(settings: &bravebot_config::Settings) -> Vec<String> {
    settings
        .not_obeyed_all()
        .map(|(key, path)| home_only_line(key, progress::printable_path(path)))
        .collect()
}

/// What `doctor` says about the retention period: one while the period cannot be determined and the
/// sweep is paused (STATE-4). Nothing while the sweep runs, which is the ordinary case. A file that
/// named `retentionDays` and was not obeyed is one of [`home_only_lines`].
fn retention_facts(settings: &bravebot_config::Settings) -> Vec<(String, String)> {
    settings
        .retention_unreadable()
        .map(|path| {
            (
                t!(doctor_retention).to_string(),
                t!(
                    doctor_retention_paused,
                    path = progress::printable_path(path)
                ),
            )
        })
        .collect()
}

/// The `deniedHosts` entries that are not host names, each as the line `doctor` says, where the
/// session holds a host list.
///
/// A stage that has network access is refused while one is set, and the sentence the planner reads
/// for that names no entry (SANDBOX-24), so this is where the person finds which entry to fix. The
/// entry is a checkout's own text where a checkout wrote it, so it is written with control
/// characters made visible and nothing here decides on it beyond whether it is a host name, as the
/// stage's own check does. Without `allowedHosts` no list is held and no stage is refused, so
/// nothing is said.
pub(crate) fn sandbox_hosts_lines(hosts: &bravebot_config::sandbox_network::Hosts) -> Vec<String> {
    if hosts.allowed.is_none() {
        return Vec::new();
    }
    hosts
        .denied
        .iter()
        .filter(|denied| bravebot_sandbox::hosts::HostRule::parse(&denied.entry).is_none())
        .map(|denied| {
            t!(
                doctor_sandbox_hosts_denied_not_a_host,
                entry = progress::printable(&denied.entry),
                source = match &denied.by {
                    Some(path) => progress::printable_path(path),
                    None => t!(doctor_sandbox_filesystem_source_flag).to_string(),
                }
            )
        })
        .collect()
}

/// The `doctor` facts for `sandbox.filesystem`: each entry of the four lists with the file or flag
/// that wrote it, and the ones that are not in force with why.
///
/// Resolved the way a session resolves them, against the profile directory and the working
/// directory, so the report is the answer a stage would get; a glob is said by its entry and not by
/// what it matched.
fn doctor_sandbox_filesystem(settings: &bravebot_config::Settings, managed: &Managed) {
    let settled = bravebot_config::settled_sandbox_filesystem()
        .cloned()
        .unwrap_or_else(|| {
            bravebot_config::resolve_sandbox_filesystem(
                &bravebot_sandbox::rules::Lists::default(),
                settings,
                managed,
            )
        });
    let profile = bravebot_agent::home::profile();
    let directory = std::env::current_dir().unwrap_or_default();
    let rules = bravebot_sandbox::rules::resolve(
        &settled.lists,
        profile.as_deref(),
        bravebot_agent::home::directory().as_deref(),
        &directory,
    );
    let backend = bravebot_sandbox::for_current_platform().ok();
    let capabilities = backend.as_ref().map(|backend| backend.capabilities());
    for line in sandbox_filesystem_lines(&rules, &directory, capabilities.as_ref()) {
        fact(t!(doctor_sandbox_filesystem), line);
    }
    let managed_file = progress::printable_path(&bravebot_config::managed_file());
    each(
        t!(doctor_settings_ignored),
        &settled.unread,
        |(list, entry)| {
            t!(
                doctor_managed_sandbox_unread,
                key = list.key(),
                path = progress::printable(&entry.path),
                managed = managed_file.clone()
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        settings.sandbox_filesystem_ignored(),
        |(path, key)| {
            t!(
                doctor_settings_sandbox_filesystem_ignored,
                key = key,
                path = progress::printable_path(path)
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        settings.sandbox_filesystem_misshapen(),
        |(path, key)| {
            t!(
                doctor_settings_sandbox_misshapen,
                key = key,
                path = progress::printable_path(path)
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        settings.sandbox_hosts_ignored(),
        |(path, key)| {
            t!(
                doctor_settings_sandbox_hosts_ignored,
                key = key,
                path = progress::printable_path(path)
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        settings.sandbox_hosts_misshapen(),
        |(path, key)| {
            t!(
                doctor_settings_sandbox_hosts_misshapen,
                key = key,
                path = progress::printable_path(path)
            )
        },
    );
    ignored(settings.git_identities_ignored(), |path| {
        t!(doctor_settings_git_identities_ignored, path = path)
    });
    each(
        t!(doctor_settings_ignored),
        settings.git_identities_misshapen(),
        |(path, key)| {
            t!(
                doctor_settings_git_identities_misshapen,
                key = progress::printable(key),
                path = progress::printable_path(path)
            )
        },
    );
    // Judged as a stage judges it, so a key a push would not be given is named before the push.
    if let Some(home) = bravebot_agent::home::profile() {
        for entry in &settings.git_identities().entries {
            let lent = bravebot_sandbox::scope::identity_key(
                &entry.key,
                &home,
                bravebot_agent::home::directory().as_deref(),
            )
            .and_then(|key| bravebot_sandbox::scope::ssh_command(&key));
            if lent.is_none() {
                fact(
                    t!(doctor_settings_ignored),
                    t!(
                        doctor_settings_git_identities_key_refused,
                        key = progress::printable(&format!(
                            "git.identities.{}/{}",
                            entry.address.host, entry.address.owner
                        )),
                        value = progress::printable(&entry.key),
                        path = entry
                            .by
                            .as_deref()
                            .map(progress::printable_path)
                            .unwrap_or_default()
                    ),
                );
            }
        }
    }
    each(
        t!(doctor_settings_ignored),
        managed.filesystem_unreadable(),
        |list| {
            t!(
                doctor_managed_sandbox_misshapen,
                key = list.key(),
                path = managed_file.clone()
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        managed.sandbox_hosts_unreadable(),
        |key| {
            t!(
                doctor_settings_sandbox_hosts_misshapen,
                key = key,
                path = managed_file.clone()
            )
        },
    );
}

/// Names only. On some machines a value here is a credential, and a diagnostic that prints one is a
/// diagnostic people paste into issues.
///
/// The value of the `settings` line: the names the files hold, or what a file with none said.
fn settings_sources_line(settings: &bravebot_config::Settings) -> String {
    let named: Vec<String> = settings.names().map(progress::printable).collect();
    match (named.is_empty(), settings.is_empty()) {
        (false, _) => t!(doctor_settings_names, names = named.join(", ")).to_string(),
        (true, false) => t!(doctor_settings_no_variables).to_string(),
        (true, true) => t!(doctor_settings_absent).to_string(),
    }
}

/// The variables the file names, not everything it configured: a gateway is a block rather than a
/// variable and gets a section of its own. A file that only configures one therefore names nothing
/// here, which is absence rather than an empty list.
fn report_settings_sources(settings: &bravebot_config::Settings) {
    fact(t!(doctor_settings), settings_sources_line(settings));

    // What a pattern in `run.scrubEnv` reached on this machine. An exact entry withholds what it
    // says and needs no line; a pattern's effect depends on the variables this process holds, so
    // the file alone does not tell a person whether it caught what they meant or more than they
    // meant. Names only, never a value (RUN-28).
    each(
        t!(doctor_scrub_pattern),
        bravebot_config::scrub::matched_by_patterns(settings),
        |(pattern, name)| {
            t!(
                doctor_scrub_pattern_matched,
                pattern = pattern,
                variable = name
            )
        },
    );

    // Which files are in force, weakest first, and then only the names where that order decided
    // something. A person reading a value they did not expect has three places it could have come
    // from, and the paths are the whole of what tells them which.
    each(t!(doctor_settings_layer), settings.layers(), |layer| {
        progress::printable_path(layer)
    });
    each(
        t!(doctor_settings_override),
        settings.overridden(),
        |(name, path)| {
            t!(
                doctor_settings_overridden,
                name = progress::printable(name),
                path = progress::printable_path(path)
            )
        },
    );
}

/// The line for a gateway dropped because its `baseURL` writes a port that cannot be read. The id
/// and the text written where the port belongs are the person's own words, shown as pictures where
/// they hold a control character.
fn refused_provider_port(id: &str, port: &str) -> String {
    t!(
        doctor_settings_provider_port_refused,
        id = progress::printable(id),
        port = progress::printable(port)
    )
}

/// The line for an `amazon-bedrock` entry dropped for the rule its `endpoint` or `baseURL` breaks.
/// One fixed sentence for each rule: the value may state credentials, so none of it is printed.
fn refused_bedrock_endpoint(fault: bravebot_config::bedrock::EndpointFault) -> String {
    use bravebot_config::bedrock::EndpointFault;
    match fault {
        EndpointFault::NotHttps => t!(doctor_bedrock_endpoint_not_https),
        EndpointFault::Userinfo => t!(doctor_bedrock_endpoint_userinfo),
        EndpointFault::Path => t!(doctor_bedrock_endpoint_path),
        EndpointFault::Host => t!(doctor_bedrock_endpoint_host),
    }
    .to_string()
}

/// The line for a Bedrock region refused for what it holds. The region is the person's own text,
/// shown as pictures where it holds a control character; the source is one of five fixed phrases,
/// and the one that names a settings file prints the path through the same call.
fn refused_region(refused: &bravebot_config::bedrock::RefusedRegion) -> String {
    use bravebot_config::bedrock::RegionSource;
    let source = match (&refused.source, &refused.file) {
        (RegionSource::EnvBlock, Some(file)) => t!(
            doctor_region_source_env_block_of,
            path = progress::printable(&file.display().to_string())
        ),
        (RegionSource::Exported, _) => t!(doctor_region_source_exported).to_string(),
        (RegionSource::EnvBlock, None) => t!(doctor_region_source_env_block).to_string(),
        (RegionSource::Managed, _) => t!(doctor_region_source_managed).to_string(),
        (RegionSource::ProviderEntry, _) => t!(doctor_region_source_provider_entry).to_string(),
    };
    t!(
        doctor_region_refused,
        region = progress::printable(&refused.fault.region),
        source = source
    )
}

/// Every setting that was read and not obeyed, or not read at all, from the vetting key through the
/// narrowing keys. The network and filesystem ones follow in their own sections.
#[expect(
    clippy::too_many_lines,
    reason = "one report walks every ignored setting in the order the person reads it"
)]
fn report_ignored_settings(settings: &bravebot_config::Settings, managed: &Managed) {
    let managed_file = progress::printable_path(&bravebot_config::managed_file());
    // A key that looks like configuration and does nothing, which is the one worth saying out
    // loud: it is read from the home layer alone, so a checkout cannot stop whoever opened it being
    // asked, and somebody who wrote it into one has to be told rather than left wondering why the
    // prompt still appears.
    ignored(settings.vetting_ignored(), |path| {
        t!(doctor_settings_vetting_ignored, path = path)
    });
    // A gateway whose baseURL writes a port that cannot be read is dropped when the settings are
    // read. Naming it here is the only place the missing gateway is explained.
    each(
        t!(doctor_settings_ignored),
        settings.providers_refused(),
        |(id, fault)| refused_provider_port(id, &fault.port),
    );
    // The `amazon-bedrock` entry whose `endpoint` or `baseURL` breaks a rule is dropped the same
    // way. A machine-level block replaces the person's entries, and an entry it replaced is never
    // read, so it is not named.
    each(
        t!(doctor_settings_ignored),
        settings
            .bedrock_endpoint_refused()
            .filter(|_| managed.gateways().is_none()),
        refused_bedrock_endpoint,
    );
    // A block that loaded reports its own fault beside the gateway. One that did not load has
    // nowhere else to be named, so the report here is the only one.
    for (id, field, fault) in settings.unloaded_value_faults() {
        fact(
            t!(doctor_settings_ignored),
            format!(
                "{}: {}",
                progress::printable(id),
                refused_provider_value(field, fault)
            ),
        );
    }
    if let Some(fault) = settings.model_fault() {
        fact(t!(doctor_settings_ignored), refused_model(fault));
    }
    // Every key of the table of keys a checkout may not name, from the table itself, so a row
    // added to it is reported without an edit here.
    for line in home_only_lines(settings) {
        fact(t!(doctor_settings_ignored), line);
    }
    // A tag no catalog answers is read as the reference, as it is from the environment, so a typo
    // would otherwise show English and say nothing.
    each(
        t!(doctor_settings_ignored),
        settings.language().filter(|language| {
            !language.eq_ignore_ascii_case(bravebot_i18n::AUTO)
                && bravebot_i18n::find(language).is_none()
        }),
        |language| {
            t!(
                doctor_settings_language_unmatched,
                language = progress::printable(language),
                reference = bravebot_i18n::DEFAULT.tag(),
                available = bravebot_i18n::tags().join(", ")
            )
        },
    );
    for (label, line) in retention_facts(settings) {
        fact(label, line);
    }

    each(
        t!(doctor_settings_ignored),
        settings.sandbox_ignored(),
        |(path, mode)| {
            t!(
                doctor_settings_sandbox_ignored,
                mode = mode.name(),
                path = progress::printable_path(path)
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        settings.sandbox_strict_ignored(managed),
        |(path, mode, held)| {
            t!(
                doctor_settings_sandbox_strict_ignored,
                path = progress::printable_path(path),
                mode = mode.name(),
                held = progress::printable_path(held)
            )
        },
    );
    ignored(settings.sandbox_unreadable(), |path| {
        t!(doctor_settings_sandbox_unreadable, path = path)
    });
    each(
        t!(doctor_settings_ignored),
        managed.sandbox_unreadable().then_some(()),
        |()| {
            t!(
                doctor_settings_sandbox_unreadable,
                path = managed_file.clone()
            )
        },
    );

    // A key that only refuses and was spelled as something other than a boolean: it
    // is read as absence (PERM-16, PERM-17), so somebody who quoted `"true"` has a session as
    // permissive as one that named nothing, and nothing else would say so. The managed file among
    // them, since an administrator who mistyped a pin is the person least likely to be told by the
    // machine it binds.
    each(
        t!(doctor_settings_ignored),
        settings.narrowing_unreadable(),
        |(path, key)| {
            t!(
                doctor_settings_narrowing_ignored,
                key = format!("permissions.{key}"),
                path = progress::printable_path(path)
            )
        },
    );
    each(
        t!(doctor_settings_ignored),
        managed.narrowing_unreadable(),
        |key| {
            t!(
                doctor_settings_narrowing_ignored,
                key = format!("permissions.{key}"),
                path = managed_file.clone()
            )
        },
    );
}

/// One line for each entry of the managed file's `mcp.allow` and `mcp.deny` that is neither a host
/// nor a command. They match no server, and the administrator who wrote one believes a server is
/// kept from starting (SERVERS-12).
fn managed_server_entry_lines(managed: &Managed) -> Vec<String> {
    bravebot_agent::mcp::managed_entries_unusable(managed)
        .into_iter()
        .map(|sentence| aligned(t!(doctor_settings_ignored), sentence, FACT))
        .collect()
}

/// The line for the file `--settings` named where it grants nothing because it lies in a directory
/// a stage may write and this platform's sandbox cannot hold it back from one (#2599).
fn named_withheld_lines(settings: &bravebot_config::Settings) -> Vec<String> {
    bravebot_agent::permissions::named_withheld_said(settings)
        .map(|said| aligned(t!(doctor_settings_ignored), said, FACT))
        .into_iter()
        .collect()
}

/// One line for each entry or key a reader that restricts dropped or combined without refusing the
/// file: a key nothing reads, a key a file wrote twice, and an entry of the managed file's
/// `mcp.allow` or `mcp.deny` that matches no server (BACKEND-36, SERVERS-12).
///
/// A key beside the ones this build reads was never read at all, so the lines about a key that was
/// recognised and not obeyed cannot cover it. The file is documented as largely another tool's
/// shape, so a pasted block holds `sandbox` or `hooks`, and nothing else would tell whoever wrote
/// one that the restriction they believe is in force was never read. A repeat is read so that
/// nothing a first block refused is erased by a second, and said because the file otherwise reads
/// as having been taken whole. A note rather than a failure, on BACKEND-36's reasoning: a key
/// written for a later release must not stop this binary. The key path and the file, never a value.
///
/// The sentences are the ones a session says when it opens, from
/// [`bravebot_agent::dropped_keys`], so the two cannot come to word them differently.
fn dropped_entry_lines(settings: &bravebot_config::Settings, managed: &Managed) -> Vec<String> {
    let mut lines: Vec<String> = bravebot_agent::dropped_keys::unread_keys(
        settings,
        bravebot_agent::dropped_keys::Spelling::Drawn,
    )
    .into_iter()
    .map(|sentence| aligned(t!(doctor_settings_unread), sentence, FACT))
    .collect();
    lines.extend(
        bravebot_agent::dropped_keys::repeated_keys(
            settings,
            managed,
            bravebot_agent::dropped_keys::Spelling::Drawn,
        )
        .into_iter()
        .map(|sentence| aligned(t!(doctor_settings_repeated), sentence, FACT)),
    );
    lines.extend(managed_server_entry_lines(managed));
    lines
}

/// Says each line [`dropped_entry_lines`] gives. Called whether or not the configuration can be
/// used: a file whose keys were never read is wrong whatever else the configuration is, and its
/// author is not told anywhere else.
fn report_dropped_entries(settings: &bravebot_config::Settings, managed: &Managed) {
    for line in dropped_entry_lines(settings, managed) {
        println!("{line}");
    }
}

/// The network for the programs `run` starts, named only where it is not open, with who decided
/// it, and the layers that tried to open what a person closed. A word that is neither is read as
/// absent, so it is said for the reason a mistyped pin is.
fn report_run_network(
    network: &bravebot_config::RunNetwork,
    settings: &bravebot_config::Settings,
    managed: &Managed,
) {
    if network.network.is_closed() {
        fact(
            t!(doctor_run_network),
            t!(
                doctor_run_network_closed,
                source = bravebot_tui::status::run_network_source(&network.decided)
            ),
        );
    }
    for line in named_withheld_lines(settings) {
        println!("{line}");
    }
    ignored(settings.run_network_ignored(), |path| {
        t!(doctor_settings_network_ignored, path = path)
    });
    ignored(settings.run_network_unreadable(), |path| {
        t!(doctor_settings_network_unreadable, path = path)
    });
    each(
        t!(doctor_settings_ignored),
        managed.network_unreadable().then_some(()),
        |()| {
            t!(
                doctor_managed_network_unreadable,
                path = progress::printable_path(&bravebot_config::managed_file())
            )
        },
    );
}

/// The `allow` rules a checkout or the home layer proposes, each named as granted or dropped. The
/// rules this workspace's record says the person granted are returned, since the permission count
/// that follows includes them.
fn report_allow_rules(
    settings: &bravebot_config::Settings,
) -> Vec<bravebot_agent::granted::Proposed> {
    // The same, for the other name a checkout cannot answer on its own: an `allow` entry
    // stops a prompt, so one read out of a file that arrived with a clone would run a
    // program nobody was asked about. A rule this workspace's own record says the person
    // granted is in force and says so; every other one is dropped and says that. Named one
    // rule at a time rather than counted, for the reason the vetting line gives and because
    // the two answers are per rule rather than per file.
    // The rules among them, which is what this is about: an entry that is not a rule is
    // nobody's grant, so it is left out here and named for what is wrong with it below,
    // under PERM-11, exactly as the same line in the home layer is.
    let proposed =
        bravebot_agent::permissions::proposed(settings, bravebot_agent::home::profile().as_deref());
    // The record is keyed on the workspace, so this answers about the directory `doctor` ran
    // in. Canonicalized, because a session keys on the root the workspace resolved and a
    // report keyed on the spelling would answer about a path that session never wrote: the
    // two agree on Unix and do not on Windows, where resolving prefixes a name. No state
    // directory, or one that cannot be read, is a record that says nothing, and a rule
    // nobody granted is one that is dropped.
    let here = std::env::current_dir().and_then(|cwd| cwd.canonicalize());
    let granted: Vec<bravebot_agent::granted::Proposed> =
        match (bravebot_agent::home::directory(), here) {
            (Some(home), Ok(cwd)) => bravebot_agent::granted::Store::new(&home, &cwd)
                .granted(&proposed)
                .into_iter()
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
    for rule in &proposed {
        let path = progress::printable_path(&rule.path);
        let written = progress::printable(&rule.rule);
        match granted.contains(rule) {
            true => fact(
                t!(doctor_settings_granted),
                t!(doctor_settings_allow_granted, rule = written, path = path),
            ),
            false => fact(
                t!(doctor_settings_ignored),
                t!(doctor_settings_allow_ignored, rule = written, path = path),
            ),
        }
    }
    granted
}

/// Counted rather than listed: a rule can be read in the file, so printing it back says nothing the
/// file does not. What is worth saying is which of them this build could not act on,
/// because those are the ones that look like protection and are not.
fn report_permissions(
    settings: &bravebot_config::Settings,
    granted: &[bravebot_agent::granted::Proposed],
    ending: &mut Ending,
) {
    // The granted rules are in the count, because they are rules in force: a report that left
    // them out would say a workspace had one rule where a session there has two.
    let (permissions, rejected) = bravebot_agent::permissions::with_granted(
        settings,
        &granted
            .iter()
            .map(|rule| rule.rule.clone())
            .collect::<Vec<_>>(),
        bravebot_agent::home::profile().as_deref(),
        // The directory `doctor` ran in, whose volume answers about case. Empty where it
        // cannot be read, which the probe reads as a volume that compares bytes.
        &std::env::current_dir()
            .and_then(|cwd| cwd.canonicalize())
            .unwrap_or_default(),
    );
    fact(
        t!(doctor_permissions),
        match permissions.is_empty() {
            true => t!(doctor_permissions_absent).to_string(),
            false => t!(doctor_permissions_count, count = permissions.len() as i64),
        },
    );
    for problem in &rejected {
        // The catch-all rather than the configuration status, which CLI-6 gives to a
        // configuration nothing ran on: the rest of the file is honoured and a session
        // here opens and works, so what is wrong is one line of it rather than the whole.
        *ending = ends_on(*ending, Ending::Failed);
        fact(
            t!(doctor_permissions_unreadable),
            progress::described(problem),
        );
    }
}

/// The backends a person can choose from and what would end each credential this build holds for
/// itself.
fn report_backends(config: &Config, ending: &mut Ending) {
    // Both, where both are reachable, because both are offered to a person choosing and a
    // report naming one of them explains only the half of the picker they happened to use.
    if config.serves_aichat() {
        report_aichat(config);
    }
    if let Some(bedrock) = config.bedrock.as_ref() {
        report_bedrock(bedrock);
    }
    // A region written and refused leaves no Bedrock account, and this is the only place that
    // is explained ([BACKEND-33](../../../docs/specs/backends.md#BACKEND-33)).
    each(
        t!(doctor_settings_ignored),
        &config.refused_regions,
        refused_region,
    );
    for provider in &config.providers {
        report_gateway(provider);
    }
    // A file of gateway keys that cannot be read is read as none, so every gateway a key in
    // it was for is reported above as having none, and this says why. The catch-all
    // status, as for a rule above: a session opens and works, without those keys.
    if let Some(directory) = bravebot_agent::home::directory()
        && bravebot_config::keys::Keys::read(&directory).is_err()
    {
        *ending = ends_on(*ending, Ending::Failed);
        fact(
            t!(doctor_gateway_keys),
            t!(
                doctor_gateway_keys_unreadable,
                path = progress::printable_path(&bravebot_config::keys::file(&directory))
            ),
        );
    }

    // A premium key file that cannot be read is read as no key, so every premium request goes to the
    // free endpoint, and this says why. The same footing as the file of gateway keys above.
    if let Some(directory) = bravebot_agent::home::directory()
        && bravebot_config::brave_key::read(&directory).is_err()
    {
        *ending = ends_on(*ending, Ending::Failed);
        fact(
            t!(doctor_brave_key),
            t!(
                brave_key_unreadable,
                path = progress::printable_path(&bravebot_config::brave_key::file(&directory))
            ),
        );
    }

    // What would end each credential this build holds for itself, and which tier the gate
    // walk left it on. Reported beside the backends rather than kept for a leak, because it
    // can only be written down while the arrangement is still understood, and the person
    // reading it after a key appears somewhere public needs the surface that revokes it
    // rather than the expiry, which is all anything here kept before.
    for held in config.held() {
        report_held(held);
    }
    // An `amazon-bedrock` entry that states an endpoint sends what it signs, or its Bedrock API key,
    // to that host and not to AWS's regional one, so where the credentials above are presented is
    // named for it. The host only: no userinfo can be there
    // ([BACKEND-78](../../../docs/specs/backends.md#BACKEND-78)), and the path is none.
    for (provider, bedrock) in config.bedrock_providers() {
        if let Some(host) = bedrock.endpoint() {
            fact(
                t!(doctor_ends),
                t!(
                    doctor_ends_aws_endpoint,
                    provider = progress::printable(&provider.id),
                    host = progress::printable(host)
                ),
            );
        }
    }
    report_web_search(config);
    report_chatgpt_sign_in(ending);
    report_xai_sign_in(ending);
}

/// The account of one held credential: what would end it, the tier its walk stopped at, and the
/// rest of what the record holds for it.
fn report_held(held: bravebot_config::Held<'_>) {
    fact(t!(doctor_ends), what_would_end(held));
    fact(t!(doctor_tier), what_tier_it_stands_at(held.tier()));
    if let Some(noticed) = how_soon_a_leak_is_noticed(held) {
        fact(t!(doctor_noticed), noticed);
    }
    if let Some(binding) = how_it_is_bound(held) {
        fact(t!(doctor_binding), binding);
    }
    if let Some(survives) = what_outlives_revoking(held) {
        fact(t!(doctor_outlives), survives);
    }
    // How it got here, after what would end it: the lines above name the credential
    // and the address somebody acts on, and these say which gate each drop failed and
    // whether anybody could have done otherwise.
    for drop in held.walk() {
        if let Some(dropped) = why_it_dropped(held, *drop) {
            fact(t!(doctor_dropped), dropped);
        }
    }
}

/// What `doctor` says of where the web search key would come from: a variable `webSearch.env` names,
/// the file `webSearch.keyFile` names, or nothing.
///
/// Looks at the process environment for whether a named variable holds text, and at the file's
/// metadata through [`Config::web_search_source`], and reads no text from either into the report, so
/// the report cannot hold the key. A variable is said by its place in `webSearch.env` and never by
/// its name: the name is a string the person wrote, and one pasted into the wrong field is the key
/// itself, which a report people paste would then carry. The path is the person's own setting and is
/// not a secret.
fn report_web_search(config: &Config) {
    fact(
        t!(doctor_web_search),
        web_search_line(config, |name| std::env::var(name).ok()),
    );
}

/// The words of [`report_web_search`], separate from the printing so a test can hold them, over a
/// lookup it is handed so a test sets no variable of the process.
pub(crate) fn web_search_line(config: &Config, lookup: impl Fn(&str) -> Option<String>) -> String {
    use bravebot_config::web_search_key::Source;
    let named = !config.web_search_env.is_empty();
    match (
        config.web_search_source(lookup),
        config.web_search_key_file.as_deref(),
    ) {
        (Some(Source::Variable { entry }), _) => {
            t!(doctor_web_search_variable, entry = entry)
        }
        (Some(Source::File), Some(path)) if named => t!(
            doctor_web_search_keyed_no_variable,
            path = progress::printable_path(path)
        ),
        (Some(Source::File), Some(path)) => t!(
            doctor_web_search_keyed,
            path = progress::printable_path(path)
        ),
        (None, Some(path)) if named => t!(
            doctor_web_search_missing_and_variables,
            path = progress::printable_path(path)
        ),
        (None, Some(path)) => t!(
            doctor_web_search_missing,
            path = progress::printable_path(path)
        ),
        (None, None) if named => t!(doctor_web_search_variables_empty).to_string(),
        (None, None) | (Some(Source::File), None) => t!(doctor_web_search_absent).to_string(),
    }
}

/// What `doctor` says of a ChatGPT sign-in (CHATGPT-11): that one is stored and when its access token
/// expires, then the account of the credential like any other that is held.
///
/// Nothing at all where none is stored, as for a gateway block that names no credential: a line
/// saying so on every machine that never signed in is one to learn to skip, and `auth status chatgpt`
/// is the command that answers the question. A file that cannot be read is reported with its remedy
/// and ends the run in failure, as a file of gateway keys does, since the sign-in it held has stopped
/// being used. Only the instant is shown: the file also holds the tokens, the identifier of the
/// client OpenAI issued and a host identifier, and none of them belongs in a report people paste.
fn report_chatgpt_sign_in(ending: &mut Ending) {
    match crate::chatgpt::standing() {
        crate::chatgpt::Standing::SignedIn { expires } => {
            fact(
                t!(doctor_chatgpt),
                t!(doctor_chatgpt_signed_in, expires = expires),
            );
            report_held(bravebot_config::Held::ChatgptAccount);
        }
        crate::chatgpt::Standing::Unusable(reason) => {
            *ending = ends_on(*ending, Ending::Failed);
            fact(t!(doctor_chatgpt), reason);
        }
        crate::chatgpt::Standing::NotSignedIn | crate::chatgpt::Standing::Nowhere => {}
    }
}

/// What `doctor` says of an xAI sign-in ([XAI-12](../../../docs/specs/xai-sign-in.md#XAI-12)): that one
/// is stored, when its access token expires and that the refresh token goes to `auth.x.ai` alone, then
/// the account of the credential like any other that is held.
///
/// Nothing at all where none is stored, and a file that cannot be read is reported with its remedy and
/// ends the run in failure, both as for the ChatGPT sign-in. Only the instant is shown: the file also
/// holds the tokens, and neither belongs in a report people paste.
fn report_xai_sign_in(ending: &mut Ending) {
    match crate::xai::standing() {
        crate::xai::Standing::SignedIn { expires } => {
            fact(t!(doctor_xai), t!(doctor_xai_signed_in, expires = expires));
            report_held(bravebot_config::Held::XaiAccount);
        }
        crate::xai::Standing::Unusable(reason) => {
            *ending = ends_on(*ending, Ending::Failed);
            fact(t!(doctor_xai), reason);
        }
        crate::xai::Standing::NotSignedIn | crate::xai::Standing::Nowhere => {}
    }
}

/// What a run would actually request.
fn report_model(config: &Config, settings: &bravebot_config::Settings) {
    // A checkout's file that named the default model decides nothing (BACKEND-33). Said before the
    // model, which is the one the person's own layers settled on.
    for (file, _) in settings
        .network_ignored()
        .filter(|(_, name)| *name == env_var::DEFAULT_MODEL)
    {
        fact(
            t!(doctor_settings_ignored),
            t!(
                doctor_settings_default_model_ignored,
                name = env_var::DEFAULT_MODEL,
                path = progress::printable_path(file)
            ),
        );
    }
    // What a run would actually request, since a choice made with `/model` overrides the
    // configured default and reporting only the default would explain the wrong thing. Not
    // where a checkout's settings outrank the choice, since naming it then would explain
    // the wrong thing the other way round.
    match bravebot_session::store::model_picks(
        config,
        std::env::current_dir()
            .ok()
            .as_deref()
            .and_then(bravebot_session::store::load_project_model),
        bravebot_session::store::load_model(),
        settings,
    )
    .into_deciding()
    {
        bravebot_agent::backend::Pick::InForce(chosen) => fact(
            t!(doctor_model),
            t!(doctor_model_chosen, model = progress::printable(&chosen)),
        ),
        bravebot_agent::backend::Pick::SetAside(pick) => fact(
            t!(doctor_model),
            t!(
                doctor_model_set_aside,
                model = progress::printable(&config.default_model),
                pick = progress::printable(&pick)
            ),
        ),
        // The configured model answers as it does above, and the reason differs: a model this
        // machine does not request is one a configured service would have served, so the
        // line above would name the wrong fault. Then the file, which is the one thing
        // somebody in this case can act on, and which nothing at the end of this section
        // names: that is asked about the model a run would request, the configured one by
        // then (BACKEND-48).
        bravebot_agent::backend::Pick::Refused { recorded, reason } => {
            fact(
                t!(doctor_model),
                t!(
                    doctor_model_refused,
                    model = progress::printable(&config.default_model),
                    pick = progress::printable(&recorded)
                ),
            );
            fact(
                t!(doctor_settings_ignored),
                t!(
                    session_model_pick_refused,
                    model = progress::printable(&recorded),
                    reason = progress::printable_lines(&reason)
                ),
            );
        }
        bravebot_agent::backend::Pick::Absent => fact(
            t!(doctor_model),
            t!(
                doctor_model_default,
                model = progress::printable(&config.default_model)
            ),
        ),
    }
}

/// Last of the configuration section, and a failure, because a report that said "configuration OK"
/// about a machine where a session refuses to start is the one thing a person in that position is
/// certain to read first.
///
/// A model the machine-level layer refuses is the same failure read by the same person, and the one
/// case where what they have to do is ask somebody else (BACKEND-48).
fn report_serving(config: &Config, ending: &mut Ending) {
    let model = model_for_this_run(None, config);
    match bravebot_agent::backend::serving(config, &bravebot_net::Egress::new(), &model) {
        bravebot_agent::backend::Serving::NothingConfigured {
            a_service_is_configured,
            chatgpt,
            xai,
        } => {
            *ending = ends_on(*ending, Ending::Configuration);
            // A sign-in file that cannot be read has its own line above, with the remedy, so the
            // how-to does not say it a second time.
            let unsaid = |file| match file {
                AccountFile::Unreadable => AccountFile::NotStored,
                other => other,
            };
            let (chatgpt, xai) = (unsaid(chatgpt), unsaid(xai));
            // Nothing printed here is left undrawn text a checkout chose: the how-to is catalog
            // wording, the lines of `import::looked` draw each name and path they carry
            // (`left_lines`, `unwritable`), and the sign-in reasons are not passed (the unreadable
            // files are blanked above, and no question was asked, so no listing failure is said).
            // The model that was refused or absent is drawn by the arms that print one (LAYER-3).
            println!();
            println!(
                "{}",
                how_to_configure_a_model(
                    a_service_is_configured,
                    chatgpt,
                    xai,
                    &import::looked(a_service_is_configured),
                    None,
                )
            );
        }
        bravebot_agent::backend::Serving::BedrockWithoutAModel => {
            *ending = ends_on(*ending, Ending::Configuration);
            println!();
            println!("{}", crate::auth::no_bedrock_model());
        }
        bravebot_agent::backend::Serving::Refused { file, why } => {
            *ending = ends_on(*ending, Ending::Configuration);
            println!();
            println!("{}", managed_refusal(&model, file.as_deref(), why));
        }
        bravebot_agent::backend::Serving::Unconfigured { id } => {
            *ending = ends_on(*ending, Ending::Configuration);
            println!();
            println!("{}", crate::model::unconfigured_service(&model, &id));
        }
        bravebot_agent::backend::Serving::ModelVariableUnset { name } => {
            *ending = ends_on(*ending, Ending::Configuration);
            println!();
            println!(
                "{}",
                t!(
                    backend_model_variable_unset,
                    name = progress::printable(&name)
                )
            );
        }
        bravebot_agent::backend::Serving::Configured => {}
    }
}

/// Report whether configuration is usable, without revealing the signing key.
pub(crate) fn doctor() -> ExitCode {
    // What the report ends on, rather than whether it passed: CLI-6 gives a configuration this
    // build cannot use a status of its own, and a report collapsing every way a machine can be
    // wrong into `ExitCode::FAILURE` tells a caller checking one nothing it can act on.
    let mut ending = Ending::Done;

    // Read before the configuration so the file can be reported even when it is what made the
    // configuration wrong.
    let settings = bravebot_config::Settings::load();
    let managed = Managed::load();

    // Which variable answered as well as what it answered, since more than one can and the one in
    // force is what somebody has to change to put the state directory elsewhere.
    let resolved = bravebot_agent::home::resolved();

    match Config::from_env_and_settings(&settings, &managed) {
        Ok(config) => {
            println!("{}", t!(doctor_configuration_ok));
            report_settings_sources(&settings);
            report_ignored_settings(&settings, &managed);
            report_dropped_entries(&settings, &managed);

            let network = bravebot_config::settled_run_network()
                .cloned()
                .unwrap_or_else(|| bravebot_config::resolve_run_network(None, &settings, &managed));
            report_run_network(&network, &settings, &managed);

            // The lists of paths the programs `run` starts are held to, entry by entry with the
            // file that wrote each, so a person finds what to edit; and each way an entry was not
            // obeyed, since a refusal that is not in force holds back nothing and says nothing.
            doctor_sandbox_filesystem(&settings, &managed);

            let hosts = bravebot_config::sandbox_network::settled()
                .cloned()
                .unwrap_or_else(|| bravebot_config::sandbox_network::resolve(&settings, &managed));
            for line in sandbox_hosts_lines(&hosts.hosts) {
                fact(t!(doctor_sandbox_hosts), line);
            }

            let granted = report_allow_rules(&settings);
            report_mcp_declared(&settings, &mut ending);

            // After the layers a person owns, because it is what answers for a name none of them
            // explains: a value they set and cannot see taking effect is pinned above all of them.
            for line in managed_layer(&managed) {
                println!("{line}");
            }

            report_permissions(&settings, &granted, &mut ending);
            report_backends(&config, &mut ending);
            report_model(&config, &settings);
            report_serving(&config, &mut ending);
        }
        Err(err) => {
            doctor_found(
                &mut ending,
                Ending::Configuration,
                t!(cli_configuration_problem, problem = err),
            );
            // Said here too, since a layer that tried to declare a server is wrong whatever else
            // the configuration is, and its author is not told anywhere else.
            report_mcp_declared(&settings, &mut ending);
            // And the keys no reader read, the keys a file wrote twice and the managed entries that
            // match no server, for the same reason: they are as wrong with a configuration that
            // cannot be used as with one that can.
            report_dropped_entries(&settings, &managed);
            // And the sign-in, which is a fact about the machine rather than about this
            // configuration: a held credential is missing from the report exactly when somebody is
            // debugging a setup that does not load.
            report_chatgpt_sign_in(&mut ending);
            report_xai_sign_in(&mut ending);
            // The one line from the section above that still has to be printed. A pin is the case
            // where the person reading this can do nothing about the error, so the file that holds
            // it is the only actionable thing in the report.
            for line in managed_layer(&managed) {
                println!("{line}");
            }
        }
    }

    println!();
    // Outside the block above, which a configuration error stops before it prints anything: where
    // the state is kept is a fact about the machine either way, and a machine with nowhere to keep
    // it is one of the reasons the configuration above it can be wrong.
    for line in state_directory(
        resolved
            .as_ref()
            .map(|(variable, path)| (*variable, path.as_path())),
        bravebot_agent::home::STATE_VARIABLES,
        RESTRICTED,
    ) {
        println!("{line}");
    }
    if bravebot_agent::home::passed_over() {
        println!(
            "{}",
            aligned(
                t!(doctor_state_directory_passed_over),
                t!(
                    doctor_state_directory_passed_over_detail,
                    variable = bravebot_agent::home::STATE_VARIABLE
                ),
                DETAIL,
            )
        );
    }

    println!();
    // Outside the configuration block too: which servers a session here starts is read from the
    // state directory and the settings, and is what `bravebot mcp list` reports (SERVERS-14).
    let home = mcp::Home {
        directory: bravebot_agent::home::directory(),
        writable: false,
    };
    let (lines, failed) = mcp::examined(&home, &managed, mcp::Here::current(&settings));
    for line in lines {
        println!("{line}");
    }
    if failed {
        ending = ends_on(ending, Ending::Failed);
    }
    report_openshell(&mcp::in_openshell(&home), &mut ending);

    // Outside the configuration block as well: which skills a session here loads is read off two
    // directories, a trust map and the rules, and a key nothing reads is wrong whatever the
    // configuration says.
    if let Ok(workspace) = current_workspace(&settings, &managed) {
        let (permissions, _) = bravebot_agent::permissions::from_settings(
            &settings,
            bravebot_agent::home::profile().as_deref(),
            workspace.root(),
        );
        let mut lines = skill_keys_unread(
            &workspace,
            bravebot_agent::home::directory().as_deref(),
            trust_already_answered(workspace.root()),
            permissions.clone(),
        );
        lines.extend(definition_keys_unread(
            &workspace,
            bravebot_agent::home::directory().as_deref(),
            trust_already_answered(workspace.root()),
            permissions,
        ));
        lines.extend(shared_skill_directories_left_alone(&workspace));
        if !lines.is_empty() {
            println!();
        }
        for line in lines {
            println!("{line}");
        }
    }

    println!();
    // Outside the configuration block for the same reason the state directory is: what a handshake
    // is validated against and what a request is routed through are facts about the machine, and
    // they are most often what is wanted when the configuration above them looks right and nothing
    // connects.
    let transport = Transport::shared();
    for line in network(transport, &settings) {
        println!("{line}");
    }
    // Any of these is a statement about this machine that the program is not honouring,
    // which is what a report exits non-zero over: nothing is trusted, a named path holds nothing, a
    // client certificate was named that cannot be presented, or a proxy was named that requests are
    // not taking. CLI-7 calls each of them a configuration
    // error rather than a finding, which is the status CLI-6 gives them.
    if !transport.trust_problems().is_empty()
        || !transport.client_problems().is_empty()
        || transport.unusable_proxy().is_some()
        || !transport.unparseable_proxies().is_empty()
    {
        ending = ends_on(ending, Ending::Configuration);
    }

    println!();
    // Not a warning: without confinement, untrusted work will be refused rather than run, so
    // this is a hard problem for the user to solve. Not a configuration error either: nothing the
    // reader can write down would give this platform a sandbox, so it is CLI-6's catch-all.
    if let Some(problem) = report_confinement(
        bravebot_sandbox::for_current_platform().map(|sandbox| sandbox.capabilities()),
    ) {
        doctor_found(&mut ending, Ending::Failed, problem);
    }
    #[cfg(target_os = "linux")]
    if let Some(note) =
        network_namespace_note(bravebot_sandbox::linux::network_namespace_unavailable().as_deref())
    {
        println!("{note}");
    }

    // Beside the confinement the platform offers, since the two answers are read together: what
    // can be enforced here, and how much of the machine a program is held out of. A mode the managed
    // file refuses is a configuration error, as a file the session could not use is.
    match sandbox_mode_line(&settings, &managed, bravebot_config::sandbox::flag_given()) {
        Ok(line) => println!("{line}"),
        Err(problem) => doctor_found(&mut ending, Ending::Configuration, problem),
    }

    // Development setup is advisory: released binaries need neither facility.
    if let Ok(cwd) = std::env::current_dir() {
        let lines = development(&cwd, std::env::var_os("PATH").as_deref(), cfg!(windows));
        if !lines.is_empty() {
            println!();
        }
        for line in lines {
            println!("{line}");
        }
    }

    // The report is on stdout and says what is wrong, so the identifier of the status it exits with
    // would otherwise appear nowhere a log of the failure holds it. Said once, here, rather than
    // beside each line that raised the ending.
    if !ending.ok() {
        return fail(ending, t!(doctor_ended));
    }
    ending.code()
}

/// Recognise the source tree by its checked-in layout, including from a subdirectory.
/// No Git command or setup script is run by this read-only check.
pub(crate) fn development(
    cwd: &Path,
    path: Option<&std::ffi::OsStr>,
    windows: bool,
) -> Vec<String> {
    let mut boundary = false;
    let mut ancestors = cwd.ancestors().take_while(|root| {
        let include = !boundary;
        boundary = root.join(".git").exists();
        include
    });
    let Some(root) = ancestors.find(|root| {
        [
            "Cargo.toml",
            "crates/cli/Cargo.toml",
            "agents/setup.py",
            "agents/AGENTS.md",
            "docs/development/agent-configuration.md",
        ]
        .iter()
        .all(|marker| root.join(marker).is_file())
    }) else {
        return Vec::new();
    };
    vec![
        t!(doctor_development, path = progress::printable_path(root)),
        aligned("AGENTS.md", agent_discovery(root, windows), FACT),
        aligned(
            "direnv",
            if direnv_available(path) {
                t!(doctor_direnv_ok)
            } else {
                t!(doctor_direnv_missing)
            },
            FACT,
        ),
    ]
}

pub(crate) fn agent_discovery(root: &Path, windows: bool) -> String {
    let source = root.join("agents/AGENTS.md");
    let destination = root.join("AGENTS.md");
    match std::fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            match (destination.canonicalize(), source.canonicalize()) {
                (Ok(actual), Ok(expected)) if actual == expected => {
                    t!(doctor_agents_ok).to_string()
                }
                (Ok(_), _) => t!(doctor_agents_wrong).to_string(),
                _ => t!(doctor_agents_broken).to_string(),
            }
        }
        Ok(metadata) if windows && metadata.is_file() => {
            match (std::fs::read(&destination), std::fs::read(&source)) {
                (Ok(actual), Ok(expected)) if actual == expected => {
                    t!(doctor_agents_copy_ok).to_string()
                }
                _ => t!(doctor_agents_copy_stale).to_string(),
            }
        }
        Ok(_) => t!(doctor_agents_conflict).to_string(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            t!(doctor_agents_missing).to_string()
        }
        Err(_) => t!(doctor_agents_unreadable).to_string(),
    }
}

/// Inspect PATH without executing a tool or changing the process environment.
pub(crate) fn direnv_available(path: Option<&std::ffi::OsStr>) -> bool {
    path.is_some_and(|path| {
        std::env::split_paths(path).any(|directory| {
            let executable = directory.join(if cfg!(windows) {
                "direnv.exe"
            } else {
                "direnv"
            });
            std::fs::metadata(executable).is_ok_and(|metadata| {
                #[cfg(unix)]
                let runnable = {
                    use std::os::unix::fs::PermissionsExt;
                    metadata.permissions().mode() & 0o111 != 0
                };
                #[cfg(not(unix))]
                let runnable = true;
                metadata.is_file() && runnable
            })
        })
    })
}

/// What `doctor` says about the Bedrock half of the roster.
///
/// No key and no endpoint: there is no key, and the host is derived from the region rather than
/// configured. The credentials are the AWS CLI's to hold, which is why the profile is the useful
/// thing to report and there is nothing here to redact.
fn report_bedrock(bedrock: &bravebot_config::bedrock::Bedrock) {
    fact(t!(doctor_backend), t!(doctor_backend_bedrock));
    fact(t!(doctor_region), &bedrock.region);
    match bedrock.profile.as_deref() {
        Some(profile) => fact(t!(doctor_profile), profile),
        None => fact(t!(doctor_profile), t!(doctor_profile_absent)),
    }
    report_aws_session(bedrock);

    // The tiers a person may choose, by name. An ARN is unreadable and looks identical between
    // tiers, so the names are what tells someone whether the block did what they meant.
    match bedrock.models().is_empty() {
        false => fact(
            t!(doctor_tiers),
            bedrock
                .models()
                .iter()
                .map(bravebot_config::bedrock::Entry::display_name)
                .collect::<Vec<_>>()
                .join(", "),
        ),
        true => fact(t!(doctor_tiers), t!(doctor_tiers_absent)),
    }
}

/// What `doctor` says of OpenShell, where a server is declared to run in it (SERVERS-24): whether the
/// program is found and new enough, and whether its gateway answers. Nothing where no declaration
/// names it, since a machine without OpenShell is not missing anything then.
#[cfg(unix)]
fn report_openshell(servers: &[String], ending: &mut Ending) {
    use bravebot_sandbox::openshell;
    if servers.is_empty() {
        return;
    }
    let row = |name: &str, value: &str| println!("{}", aligned(name, value, DETAIL));
    println!();
    println!("{}", t!(doctor_openshell));
    row(t!(doctor_openshell_servers), &servers.join(", "));
    let probe = match openshell::probe() {
        Ok(probe) => probe,
        Err(error) => {
            fact(
                t!(doctor_openshell),
                t!(doctor_openshell_missing, reason = error.to_string()),
            );
            *ending = ends_on(*ending, Ending::Failed);
            return;
        }
    };
    match probe.version.as_deref() {
        Some(version) if openshell::is_supported(version) => {
            row(t!(doctor_openshell_version), version);
        }
        found => {
            row(
                t!(doctor_openshell_version),
                &t!(
                    doctor_openshell_too_old,
                    version = found.unwrap_or("?"),
                    minimum = openshell::MINIMUM_VERSION
                ),
            );
            *ending = ends_on(*ending, Ending::Failed);
        }
    }
    match probe.gateway {
        Ok(()) => row(
            t!(doctor_openshell_gateway),
            t!(doctor_openshell_gateway_up),
        ),
        Err(reason) => {
            row(
                t!(doctor_openshell_gateway),
                &t!(doctor_openshell_gateway_down, reason = reason),
            );
            *ending = ends_on(*ending, Ending::Failed);
        }
    }
}

/// OpenShell runs on macOS and Linux alone, so a server declared for it is never started here.
#[cfg(not(unix))]
fn report_openshell(servers: &[String], ending: &mut Ending) {
    if !servers.is_empty() {
        println!();
        println!("{}", t!(doctor_openshell));
        println!(
            "{}",
            aligned(t!(doctor_openshell_servers), servers.join(", "), DETAIL)
        );
        println!(
            "{}",
            aligned(
                t!(doctor_openshell_version),
                t!(doctor_openshell_unsupported),
                DETAIL
            )
        );
        *ending = ends_on(*ending, Ending::Failed);
    }
}

/// What `doctor` says about whether an AWS account can sign a request now.
///
/// Asked of the AWS CLI the way a turn asks before it signs, so the answer is the one a session
/// would get. Only the answer is printed: what the CLI exports to give it is a live AWS credential.
/// The sign-in command is named only where a sign-in is what is missing.
fn report_aws_session(bedrock: &bravebot_config::bedrock::Bedrock) {
    report_aws_session_of(bedrock.profile.as_deref(), bedrock.bearer_token().is_some());
}

/// [`report_aws_session`] for a profile and whether a Bedrock API key is held. A held key is said
/// to be set and never what it is, and the AWS CLI is not asked, since no request uses it
/// (BACKEND-77).
fn report_aws_session_of(profile: Option<&str>, holds_api_key: bool) {
    use bravebot_agent::backend::Backend;
    if holds_api_key {
        fact(t!(doctor_aws_session), t!(doctor_aws_bedrock_api_key));
        return;
    }
    fact(
        t!(doctor_aws_session),
        aws_session_line(Backend::session_of(profile)),
    );
}

/// What the AWS session line says for the answer the AWS CLI gave.
///
/// The profile names the CLI lists come from a configuration file, so each is drawn by
/// [`progress::printable`] (LAYER-3).
fn aws_session_line(answer: Result<(), bravebot_agent::backend::CredentialError>) -> String {
    use bravebot_agent::backend::CredentialError;
    match answer {
        Ok(()) => t!(doctor_aws_signed_in).to_string(),
        Err(CredentialError::Refused { .. }) => t!(doctor_aws_signed_out).to_string(),
        Err(CredentialError::NoSuchProfile { available, .. }) if available.is_empty() => {
            t!(doctor_aws_no_profiles).to_string()
        }
        Err(CredentialError::NoSuchProfile { available, .. }) => {
            t!(
                doctor_aws_no_profile,
                available = available
                    .iter()
                    .map(|name| progress::printable(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Err(CredentialError::NotInstalled) => t!(doctor_aws_no_cli).to_string(),
        Err(CredentialError::Undecodable { .. }) => t!(doctor_aws_undecodable).to_string(),
    }
}

/// The URL `doctor` gives for a gateway's endpoint for a reply, without the userinfo a `baseURL` may
/// state. A whole-value `{env:NAME}` is read from the process environment.
fn gateway_endpoint(provider: &bravebot_config::provider::Provider) -> String {
    gateway_endpoint_in(provider, |name| std::env::var(name).ok())
}

/// [`gateway_endpoint`] through `lookup`. An unset variable, or a value that is not an `http` or
/// `https` URL, is an empty endpoint: `doctor` names the field and sends nothing.
fn gateway_endpoint_in(
    provider: &bravebot_config::provider::Provider,
    lookup: impl Fn(&str) -> Option<String>,
) -> String {
    match provider.completion_url_in(lookup) {
        Ok(url) => bravebot_config::provider::without_userinfo(&url),
        Err(_) => String::new(),
    }
}

/// The URLs `doctor` gives for the Brave backend's free and premium endpoints, without the userinfo
/// the variable that names one may state.
fn aichat_endpoints(config: &Config) -> (String, Option<String>) {
    (
        bravebot_config::provider::without_userinfo(&config.chat_completions_url()),
        config
            .premium_chat_completions_url()
            .map(|url| bravebot_config::provider::without_userinfo(&url)),
    )
}

/// What `doctor` says about one configured gateway.
///
/// Whether a credential can be found rather than what it is, because on this path the value is a
/// bearer token and a diagnostic that printed one is a diagnostic people paste into issues. Which
/// models, because a gateway's own roster is far larger than the block names and the listed slugs are
/// what tells someone whether the block did what they meant.
fn report_gateway(provider: &bravebot_config::provider::Provider) {
    fact(
        t!(doctor_backend),
        t!(doctor_backend_gateway, gateway = provider.display_name()),
    );
    fact(t!(doctor_endpoint), gateway_endpoint(provider));
    fact(
        t!(doctor_key_name),
        gateway_credential(provider, |name| std::env::var(name)),
    );
    // A header the block asked for and this build does not send. Worth a line, because a gateway
    // that routes on a header it never receives answers about the request rather than about the
    // line in the file, and nothing else says the line was read and dropped.
    for (name, fault) in &provider.headers_refused {
        fact(t!(doctor_settings_ignored), refused_header(name, *fault));
    }
    for (field, fault) in &provider.value_faults {
        fact(
            t!(doctor_settings_ignored),
            refused_provider_value(*field, *fault),
        );
    }
    if let Some(bedrock) = provider.bedrock.as_ref() {
        // A block naming no profile is on the one the `aws` it starts inherits, and asked about
        // by that name so a profile the CLI does not have is told from a lapsed session.
        let profile = bedrock.profile.clone().or_else(auth::inherited_profile);
        fact(
            t!(doctor_profile),
            profile.as_deref().unwrap_or(t!(doctor_profile_absent)),
        );
        report_aws_session_of(profile.as_deref(), bedrock.bearer_token().is_some());
    }
    fact(t!(doctor_tiers), gateway_models(provider));
    if let Some(lists) = gateway_lists(provider) {
        fact(t!(doctor_gateway_lists_label), lists);
    }
}

/// What `doctor` says about a block's `whitelist` and `blacklist`, or `None` where it has neither.
///
/// Counts the ids each names. `doctor` asks no gateway for its roster, so how many rows a list
/// hides is known only to a session that fetched one.
pub(crate) fn gateway_lists(provider: &bravebot_config::provider::Provider) -> Option<String> {
    let mut said = Vec::new();
    if let Some(kept) = provider.whitelist.as_ref() {
        said.push(t!(doctor_gateway_whitelist, count = kept.len()).to_string());
    }
    if !provider.blacklist.is_empty() {
        said.push(t!(doctor_gateway_blacklist, count = provider.blacklist.len()).to_string());
    }
    (!said.is_empty()).then(|| said.join(", "))
}

/// What `doctor` says a gateway offers: the models its block names, else the list compiled in for a
/// service that cannot be asked, else that the service is asked.
///
/// A compiled id is shown with the service's id in front, as it has to be named: it is on no list
/// a bare name is looked up in, which a model the block names is.
pub(crate) fn gateway_models(provider: &bravebot_config::provider::Provider) -> String {
    if !provider.models.is_empty() {
        return provider
            .models
            .iter()
            .map(|model| {
                if model.key == model.id {
                    model.key.clone()
                } else {
                    format!("{} ({})", model.key, model.id)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
    }
    if provider.has_no_roster() {
        return t!(doctor_gateway_models_deployments).to_string();
    }
    match provider.compiled_roster() {
        Some(compiled) => {
            let models = compiled
                .iter()
                .map(|id| format!("{}/{id}", provider.id))
                .collect::<Vec<_>>()
                .join(", ");
            t!(doctor_gateway_models_compiled, models = models)
        }
        None => t!(doctor_gateway_models_absent).to_string(),
    }
}

/// What `doctor` says about a gateway's credential: that one was found, never what it is.
///
/// Separate from the printing so the withholding is testable. The value here is a long-lived bearer
/// token, so a diagnostic that echoed one would put a live credential in every issue somebody pastes
/// this into.
///
/// Three answers, because a block that named nowhere for a credential to live needs none and there is
/// nothing for anybody to go and set. Reported as absent, it reads as the thing to fix on a gateway
/// that is working.
///
/// A key `bravebot auth login gateway` stored is named as that, because it is the one place a token
/// can come from that neither the environment nor the settings file shows (CRED-25). A key read from
/// the file `options.keyFile` names is named as that, and a file that gives no key is said with the
/// reason and without the path: the value is a string the person wrote, and one pasted into the
/// wrong field is the key itself, so neither it nor any text of the file reaches the report.
pub(crate) fn gateway_credential(
    provider: &bravebot_config::provider::Provider,
    lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> String {
    use bravebot_config::provider::{Credential, Source};
    if provider.needs_google_cloud_token(|name| lookup(name).ok()) {
        return t!(doctor_gateway_token_google_cloud).to_string();
    }
    match provider.credential_as_reported(lookup) {
        (Credential::Token(_), Some(Source::Stored)) => t!(doctor_gateway_token_stored).to_string(),
        (Credential::Token(_), Some(Source::KeyFile)) => {
            t!(doctor_gateway_token_key_file).to_string()
        }
        (Credential::Token(_), _) => t!(doctor_gateway_token).to_string(),
        (Credential::KeyFileUnusable(fault), _) => t!(
            doctor_gateway_token_key_file_unusable,
            reason = bravebot_agent::backend::key_file_fault_said(fault)
        ),
        (Credential::Absent, _) => t!(
            doctor_gateway_token_absent,
            id = progress::printable(&provider.id)
        ),
        (Credential::NotNeeded, _) => t!(doctor_gateway_token_not_needed).to_string(),
    }
}

/// What `doctor` says about a refused top-level `model`. The reason only: the value is never said.
///
/// Not [`refused_provider_value`]: that sentence says the field is in the provider block, and the
/// top-level key is not.
pub(crate) fn refused_model(fault: bravebot_config::provider::ValueFault) -> String {
    use bravebot_config::provider::ValueFault;
    match fault {
        ValueFault::Substitution => t!(doctor_model_substitution).to_string(),
        ValueFault::Whole => t!(doctor_model_whole).to_string(),
    }
}

/// What `doctor` says about one provider field that was refused. The field and the reason: the
/// value is never said.
pub(crate) fn refused_provider_value(
    field: bravebot_config::provider::ValueField,
    fault: bravebot_config::provider::ValueFault,
) -> String {
    use bravebot_config::provider::{ValueFault, ValueField};
    let field = match field {
        ValueField::ApiKey => "options.apiKey",
        ValueField::BaseUrl => "options.baseURL",
        ValueField::Model => "model",
    };
    match fault {
        ValueFault::Substitution => t!(doctor_provider_substitution, field = field),
        ValueFault::Whole => t!(doctor_provider_whole, field = field),
    }
}

/// What `doctor` says about one header a gateway block named and this build does not send.
///
/// Separate from the printing so the wording is testable, and a `match` over the fault rather than a
/// field on it because `bravebot-config` holds no words a person reads: a fault added there does not
/// compile until it has one here.
///
/// The name as the file wrote it, through [`progress::printable`], since a settings file can hold an
/// escape sequence and one here would redraw the lines around it. Never the value: the header a
/// gateway routes on is often a second credential (BACKEND-60).
pub(crate) fn refused_header(name: &str, fault: bravebot_config::provider::HeaderFault) -> String {
    use bravebot_config::provider::HeaderFault;
    let name = progress::printable(name);
    match fault {
        HeaderFault::Reserved => t!(doctor_header_reserved, name = name),
        HeaderFault::NotAName => t!(doctor_header_not_a_name, name = name),
        HeaderFault::NotAValue => t!(doctor_header_not_a_value, name = name),
        HeaderFault::Substitution => t!(doctor_header_substitution, name = name),
    }
}

/// What `doctor` says would end one credential: its issuer, the surface that revokes it, and
/// anything minted from it that revoking it would not reach, which is what CRED-25 asks be
/// recorded.
///
/// Separate from the printing so each credential's account is testable, and a `match` over the
/// record rather than a field on it because `bravebot-config` holds no words a person reads: a
/// credential added there does not compile until it has one here.
///
/// A `String` rather than a `&'static str` because one of the accounts names a host, which is the
/// address somebody acts on and belongs in the sentence rather than in the line above it: the
/// report lists every gateway a settings file configured, and a sentence that named none of them
/// would leave the reader of a machine with two to guess which one it meant.
pub(crate) fn what_would_end(held: bravebot_config::Held<'_>) -> String {
    match held {
        bravebot_config::Held::SigningKey => t!(doctor_ends_signing_key).to_string(),
        bravebot_config::Held::AwsAccessKey => t!(doctor_ends_aws_access_key).to_string(),
        bravebot_config::Held::AwsSession => t!(doctor_ends_aws_session).to_string(),
        bravebot_config::Held::BedrockApiKey => t!(doctor_ends_bedrock_api_key).to_string(),
        bravebot_config::Held::GatewayToken { host } => {
            t!(doctor_ends_gateway_token, gateway = host)
        }
        bravebot_config::Held::PremiumKey => t!(doctor_ends_premium_key).to_string(),
        bravebot_config::Held::SearchKey => t!(doctor_ends_search_key).to_string(),
        bravebot_config::Held::ChatgptAccount => t!(doctor_ends_chatgpt_account).to_string(),
        bravebot_config::Held::XaiAccount => t!(doctor_ends_xai_account).to_string(),
        bravebot_config::Held::GoogleAccount => t!(doctor_ends_google_account).to_string(),
    }
}

/// What `doctor` says about the tier a credential stands at, which CRED-2 asks every credential in
/// use to carry and which the surface reading the record is the only place a person sees.
///
/// One sentence per tier rather than per credential, and the tier rather than the credential as the
/// argument: the tier is what the gate walk answered, and two credentials that stopped at the same
/// gate stand in the same position however differently they are issued. What is particular to each
/// of them is the account beside this line. Taking the tier is also what lets every tier the record
/// can express be held to a sentence, including the one no credential stands at.
///
/// Separate from the printing, and a `match` over [`bravebot_config::Tier`] rather than a field on
/// it, for the reason the account above is: `bravebot-config` holds no words a person reads, so a
/// tier added there does not compile until it has one here. Delegated has a sentence although no
/// credential stands there, because the record can express it and a report that could not name it
/// would answer the first credential to reach it with the tier below.
pub(crate) fn what_tier_it_stands_at(tier: bravebot_config::Tier) -> &'static str {
    match tier {
        bravebot_config::Tier::Delegated => t!(doctor_tier_delegated),
        bravebot_config::Tier::Granted => t!(doctor_tier_granted),
        bravebot_config::Tier::HeldBriefly => t!(doctor_tier_held_briefly),
        bravebot_config::Tier::Held => t!(doctor_tier_held),
    }
}

/// What `doctor` says about how quickly a leak of a credential would be noticed and acted on,
/// which CRED-10 asks of a credential standing at Held briefly.
///
/// Beside the 'ends' line rather than instead of it: the two answer different questions, and a
/// person reading them after a key appears somewhere public needs both. What would end it is where
/// to go; this is how long the leak runs before anybody goes there, and it is the number that says
/// whether the window is short enough for what the credential reaches.
///
/// The figure itself is [`bravebot_config::Held::noticed_within`] and not a number here, so the
/// sentence a person reads cannot state one the record disagrees with. Which credentials get a
/// sentence is the record's answer too, and this match is kept separate from it so the two can
/// disagree and a test can see that they have.
pub(crate) fn how_soon_a_leak_is_noticed(held: bravebot_config::Held<'_>) -> Option<String> {
    let minutes = held.noticed_within()?.as_secs() as i64 / 60;
    match held {
        bravebot_config::Held::AwsSession => {
            Some(t!(doctor_noticed_aws_session, minutes = minutes))
        }
        bravebot_config::Held::SigningKey
        | bravebot_config::Held::AwsAccessKey
        | bravebot_config::Held::BedrockApiKey
        | bravebot_config::Held::GatewayToken { .. }
        | bravebot_config::Held::PremiumKey
        | bravebot_config::Held::SearchKey
        | bravebot_config::Held::ChatgptAccount
        | bravebot_config::Held::XaiAccount
        | bravebot_config::Held::GoogleAccount => None,
    }
}

/// What `doctor` says about whether a derived credential is bound to its presenter, which CRED-26
/// asks the record to say.
///
/// `None` for a credential that is not derived from another, as the record's
/// [`bravebot_config::Held::binding`] answers. The sentence follows the record's answer: a bound
/// credential, a bearer secret the issuer offers no bound form of, and a bearer secret nobody has
/// asked a bound form of are three sentences, so a reader can tell which of them is a decision
/// made here.
pub(crate) fn how_it_is_bound(held: bravebot_config::Held<'_>) -> Option<&'static str> {
    use bravebot_config::{Attempt, Binding};
    Some(match held.binding()? {
        Binding::SenderConstrained => t!(doctor_binding_sender_constrained),
        Binding::Bearer(Attempt::Refused) => t!(doctor_binding_bearer_refused),
        Binding::Bearer(Attempt::NotAttempted) => t!(doctor_binding_bearer_not_attempted),
    })
}

/// What `doctor` says about one drop of a credential's gate walk: the gate, whether the
/// counterparty refused or nobody attempted it, and the condition that was not met, which is what
/// CRED-3 asks be recorded.
///
/// `None` where the credential's walk holds no such drop, so a report cannot state a reason the
/// record does not: a gate it passed, or a condition of a gate it failed on something else. Which
/// those are is the record's answer, and the two can disagree here where a test can see it.
///
/// Keyed on the condition rather than on the gate, because the condition is what the sentence
/// says. Keyed on the gate, a walk revised to fail gate 2 on the bound having no end would still
/// print the account of a bound nobody fixed, which is a stated reason that is not the one the
/// record holds.
///
/// A `match` over the record rather than a field on it, for the reason [`what_would_end`] is one:
/// `bravebot-config` holds no words a person reads, so a credential or a condition added there
/// does not compile until every credential has said whether it drops on it.
///
/// The gate number and the answer come from the drop rather than from the sentence, so a line
/// cannot state a gate the walk did not fail or an answer the record does not hold. No sentence
/// names the gateway host: a walk accounts for an arrangement, and the address somebody acts on is
/// on the line above it.
pub(crate) fn why_it_dropped(
    held: bravebot_config::Held<'_>,
    drop: bravebot_config::GateDrop,
) -> Option<String> {
    use bravebot_config::{Condition, Held};

    let gate = drop.condition.gate().number();
    let answer = whether_anybody_asked(drop.attempt);
    Some(match (held, drop.condition) {
        (Held::SigningKey, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_signing_key_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::SigningKey, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_signing_key_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::SigningKey, Condition::NotMintedForOneStep) => t!(
            doctor_dropped_signing_key_not_minted_for_one_step,
            gate = gate,
            answer = answer
        ),
        (Held::AwsAccessKey, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_aws_access_key_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::AwsAccessKey, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_aws_access_key_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::AwsAccessKey, Condition::NotMintedForOneStep) => t!(
            doctor_dropped_aws_access_key_not_minted_for_one_step,
            gate = gate,
            answer = answer
        ),
        (Held::AwsSession, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_aws_session_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::AwsSession, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_aws_session_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::AwsSession, Condition::RenewableWithoutAuthority) => t!(
            doctor_dropped_aws_session_renewable_without_authority,
            gate = gate,
            answer = answer
        ),
        (Held::BedrockApiKey, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_bedrock_api_key_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::BedrockApiKey, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_bedrock_api_key_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::BedrockApiKey, Condition::NotMintedForOneStep) => t!(
            doctor_dropped_bedrock_api_key_not_minted_for_one_step,
            gate = gate,
            answer = answer
        ),
        (Held::GatewayToken { .. }, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_gateway_token_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::GatewayToken { .. }, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_gateway_token_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::GatewayToken { .. }, Condition::NotMintedForOneStep) => t!(
            doctor_dropped_gateway_token_not_minted_for_one_step,
            gate = gate,
            answer = answer
        ),
        (Held::PremiumKey, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_premium_key_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::PremiumKey, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_premium_key_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::PremiumKey, Condition::NotMintedForOneStep) => t!(
            doctor_dropped_premium_key_not_minted_for_one_step,
            gate = gate,
            answer = answer
        ),
        (Held::SearchKey, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_search_key_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::SearchKey, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_search_key_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::SearchKey, Condition::NotMintedForOneStep) => t!(
            doctor_dropped_search_key_not_minted_for_one_step,
            gate = gate,
            answer = answer
        ),
        (Held::ChatgptAccount, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_chatgpt_account_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::ChatgptAccount, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_chatgpt_account_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::ChatgptAccount, Condition::RenewableWithoutAuthority) => t!(
            doctor_dropped_chatgpt_account_renewable_without_authority,
            gate = gate,
            answer = answer
        ),
        (Held::XaiAccount, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_xai_account_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::XaiAccount, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_xai_account_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::XaiAccount, Condition::RenewableWithoutAuthority) => t!(
            doctor_dropped_xai_account_renewable_without_authority,
            gate = gate,
            answer = answer
        ),
        (Held::GoogleAccount, Condition::NothingDecidesEachUse) => t!(
            doctor_dropped_google_account_nothing_decides_each_use,
            gate = gate,
            answer = answer
        ),
        (Held::GoogleAccount, Condition::NoBoundFixedBeforeIssue) => t!(
            doctor_dropped_google_account_no_bound_fixed_before_issue,
            gate = gate,
            answer = answer
        ),
        (Held::GoogleAccount, Condition::RenewableWithoutAuthority) => t!(
            doctor_dropped_google_account_renewable_without_authority,
            gate = gate,
            answer = answer
        ),
        // The conditions each credential's walk does not hold: the other conditions of the gates
        // each credential does drop at, and a drop recorded on one of them is an account nobody
        // has written.
        (
            Held::SigningKey
            | Held::AwsAccessKey
            | Held::BedrockApiKey
            | Held::GatewayToken { .. }
            | Held::PremiumKey
            | Held::SearchKey,
            Condition::NothingCanRefuseAUse
            | Condition::BoundEnforcedWithinReach
            | Condition::BoundWithNoEnd
            | Condition::IssuerEndsNothing
            | Condition::RenewableWithoutAuthority,
        )
        | (
            Held::AwsSession,
            Condition::NothingCanRefuseAUse
            | Condition::BoundEnforcedWithinReach
            | Condition::BoundWithNoEnd
            | Condition::NotMintedForOneStep
            | Condition::IssuerEndsNothing,
        )
        | (
            Held::ChatgptAccount | Held::XaiAccount | Held::GoogleAccount,
            Condition::NothingCanRefuseAUse
            | Condition::BoundEnforcedWithinReach
            | Condition::BoundWithNoEnd
            | Condition::NotMintedForOneStep
            | Condition::IssuerEndsNothing,
        ) => return None,
    })
}

/// Whether the counterparty refused or nobody attempted it, in the words a person reads.
///
/// The two answers end at the same tier and mean opposite things, so the sentence carries the
/// record's answer rather than one written into each account: only the second is a decision
/// anybody here can revisit, and a line that says the wrong one sends somebody to argue with AWS
/// about a request nobody made.
fn whether_anybody_asked(attempt: bravebot_config::Attempt) -> &'static str {
    match attempt {
        bravebot_config::Attempt::Refused => t!(doctor_dropped_refused),
        bravebot_config::Attempt::NotAttempted => t!(doctor_dropped_not_attempted),
    }
}

/// What `doctor` says survives revoking a credential, where anything does.
///
/// `None` rather than a sentence saying "nothing", because a line that reads the same for two of
/// the three is the line people learn to skip, and this is the fact worth reading: the disposition
/// somebody reaches for after a leak is the one that leaves something behind.
///
/// Which credentials those are is [`bravebot_config::Held::outlives_revocation`], not this match.
/// The record is the fact and this is the words for it, so a credential whose record says
/// something survives and whose report says nothing is a disagreement a test can see.
pub(crate) fn what_outlives_revoking(held: bravebot_config::Held<'_>) -> Option<&'static str> {
    if !held.outlives_revocation() {
        return None;
    }
    match held {
        bravebot_config::Held::AwsAccessKey => Some(t!(doctor_outlives_aws_access_key)),
        bravebot_config::Held::ChatgptAccount => Some(t!(doctor_outlives_chatgpt_account)),
        bravebot_config::Held::XaiAccount => Some(t!(doctor_outlives_xai_account)),
        bravebot_config::Held::GoogleAccount => Some(t!(doctor_outlives_google_account)),
        bravebot_config::Held::SigningKey
        | bravebot_config::Held::AwsSession
        | bravebot_config::Held::BedrockApiKey
        | bravebot_config::Held::GatewayToken { .. }
        | bravebot_config::Held::PremiumKey
        | bravebot_config::Held::SearchKey => None,
    }
}

/// What `doctor` says about a build pointed at the Brave backend.
fn report_aichat(config: &Config) {
    fact(t!(doctor_backend), t!(doctor_backend_aichat));
    let (endpoint, premium) = aichat_endpoints(config);
    fact(t!(doctor_endpoint), endpoint);
    match premium {
        Some(url) if config.premium_key.is_some() => {
            fact(t!(doctor_premium), t!(doctor_premium_keyed, url = url))
        }
        Some(url) => fact(t!(doctor_premium), t!(doctor_premium_unkeyed, url = url)),
        None => fact(t!(doctor_premium), t!(doctor_premium_absent)),
    }
    fact(t!(doctor_key_id), &config.key_id);
    // Redacting `Display`, so what is reported is the placeholder rather than the key.
    fact(
        t!(doctor_key_name),
        t!(doctor_key, key = &config.signing_key),
    );
}

/// Where the values line up in what `doctor` reports, and in its confinement section.
pub(crate) const FACT: usize = 10;
pub(crate) const DETAIL: usize = 17;

/// One line of what `doctor` found: a name, then what it is, in two columns.
///
/// The gap is computed rather than typed into each line, since a translated name is not the
/// length the English one was and a column of hand-counted spaces stops being a column. Counted
/// in characters, which is not the width a terminal draws for every script, but is much closer
/// to it than a count of bytes and needs nothing to work it out.
pub(crate) fn aligned(name: impl AsRef<str>, value: impl AsRef<str>, column: usize) -> String {
    let name = name.as_ref();
    let gap = column.saturating_sub(name.chars().count()).max(1);
    format!("  {name}{}{}", " ".repeat(gap), value.as_ref())
}

pub(crate) fn fact(name: impl AsRef<str>, value: impl AsRef<str>) {
    println!("{}", aligned(name, value, FACT));
}

/// What `doctor` says about the machine-level layer, which is nothing where there is no such file.
///
/// The names it pinned rather than the values, on the same footing as the settings above: a value
/// here is a host. Naming them is the whole point of the line, since a name in this list is the
/// answer to why a variable somebody exported is changing nothing.
///
/// A file that was read is named even where nothing in it could be pinned, because the alternative
/// leaves whoever wrote it with no way to tell a file this program never found from one holding
/// names it may not honour.
///
/// A `retrieval` value that cannot be the pin is reported on a line of its own, since the file is
/// then named as pinning nothing or as pinning other names, and neither says that a pin somebody
/// wrote is not in force (RETRIEVE-23).
pub(crate) fn managed_layer(managed: &Managed) -> Vec<String> {
    let Some(path) = managed.path() else {
        return Vec::new();
    };
    let path = progress::printable_path(path);
    let pinned: Vec<&str> = managed.pinned().collect();
    let mut lines = vec![aligned(
        t!(doctor_managed),
        match pinned.is_empty() {
            true => t!(doctor_managed_nothing, path = &path),
            false => t!(
                doctor_managed_pinned,
                names = pinned.join(", "),
                path = &path
            ),
        },
        FACT,
    )];
    if let Some(said) = bravebot_agent::dropped_keys::managed_retrieval(
        managed,
        bravebot_agent::dropped_keys::Spelling::Drawn,
    ) {
        lines.push(aligned(t!(doctor_settings_ignored), said, FACT));
    }
    // The managed file is not one of the layers `permissions.startInAuto` is read from, so it is
    // said here: an administrator who wrote it there believes it binds, and nothing else says it
    // opens no session in auto (AUTO-1).
    if managed.names_start_in_auto() {
        lines.push(aligned(
            t!(doctor_settings_ignored),
            t!(doctor_settings_start_in_auto_ignored, path = &path),
            FACT,
        ));
    }
    if managed.names_slash_commands() {
        lines.push(aligned(
            t!(doctor_settings_ignored),
            t!(doctor_settings_slash_commands_ignored, path = &path),
            FACT,
        ));
    }
    // The managed file can keep quarantine on and cannot turn it off, so `enabled: false` there is
    // said here for the reason above: an administrator who wrote it believes it binds (QUARANTINE-1).
    if managed.names_quarantine_off() {
        lines.push(aligned(
            t!(doctor_settings_ignored),
            t!(doctor_settings_quarantine_managed_ignored, path = &path),
            FACT,
        ));
    }
    // The managed file is not one of the layers `privateValues` is read from, so it is said here
    // for the reason above. Only the key and the file are named, never an entry (CRED-27).
    if managed.names_private_values() {
        lines.push(aligned(
            t!(doctor_settings_ignored),
            t!(doctor_settings_private_values_ignored, path = &path),
            FACT,
        ));
    }
    // The managed file is not one of the layers `autoMode.environment` is read from, so it is said
    // here for the reason above. Only the key and the file are named, never an entry (AUTO-5).
    if managed.names_auto_environment() {
        lines.push(aligned(
            t!(doctor_settings_ignored),
            t!(doctor_settings_auto_environment_ignored, path = &path),
            FACT,
        ));
    }
    lines
}

/// Whether a file created under the state directory is reachable only by the account that owns it.
///
/// [`bravebot_agent::home::create_directory`] and [`bravebot_agent::home::write_file`] ask for that
/// mode as they create, and on a platform with no mode to ask for they cannot: the files carry
/// whatever the profile directory grants them instead. Read here and passed in, so a test on either
/// platform holds what the section says in both cases.
pub(crate) const RESTRICTED: bool = cfg!(unix);

/// The state directory section of `doctor`: where it is, or that there is none and what that costs.
///
/// Built rather than printed, so what the section says is a value a test can hold.
///
/// An absent directory is reported rather than failed on: STATE-2 makes no `HOME` a state this
/// program supports, and a container that has none of it wanted none of it. Saying so is still
/// owed, because every subsystem treats the absence as absence and none of them says a word. The
/// `settings` line above says at most that no file was found, which reads as a file nobody has
/// written rather than a directory there is nowhere to put.
///
/// Both halves are named because the absence is partial. A checkout's `.bravebot/settings.json`,
/// its skills and its `AGENTS.md` are read with no home at all, so a report that said only
/// "settings are not kept" would have somebody looking for why the file in front of them is being
/// ignored when it is in force.
///
/// A directory that is there is reported with the variable that named it, since more than one can
/// and the one that answered is what somebody has to change to put the directory elsewhere. It is
/// also where `restricted` is spent: a person keeping a shared or synced profile is owed the
/// difference between files this program narrowed and files carrying whatever they inherited, and
/// the state directory is the only section that could tell them.
///
/// `variables` is passed in for the same reason `restricted` is: the list is the one thing here that
/// differs by platform, and a host that states a profile directory in one variable could otherwise
/// not hold what the report says on a host that states it in two.
pub(crate) fn state_directory(
    found: Option<(&str, &Path)>,
    variables: &[&str],
    restricted: bool,
) -> Vec<String> {
    let Some((variable, path)) = found else {
        let variables = variables.join(" or ");
        return vec![
            t!(doctor_state_directory_absent, variables = &variables),
            aligned(
                t!(doctor_state_directory_not_kept),
                t!(doctor_state_directory_forgotten),
                DETAIL,
            ),
            aligned(
                t!(doctor_state_directory_not_read),
                t!(doctor_state_directory_your_own),
                DETAIL,
            ),
            aligned(
                t!(doctor_state_directory_remedy),
                t!(doctor_state_directory_set_profile, variables = &variables),
                DETAIL,
            ),
        ];
    };
    let mut lines = vec![t!(
        doctor_state_directory,
        path = progress::printable_path(path),
        variable = variable
    )];
    lines.push(t!(
        doctor_state_directory_logs,
        path = progress::printable_path(&path.join(bravebot_diag::DIRECTORY))
    ));
    if !restricted {
        lines.push(aligned(
            t!(doctor_state_directory_unprotected),
            t!(doctor_state_directory_permissions),
            DETAIL,
        ));
    }
    lines
}

/// The network section of `doctor`: the certificate authorities a handshake is validated against,
/// and the proxy a request goes through.
///
/// Built rather than printed, so what the section says is a value a test can hold.
///
/// Both exist to answer the failure that has nothing to say for itself. A machine behind a
/// TLS-inspecting proxy refuses every connection with a certificate error naming an authority the
/// user has already installed, and a machine with a proxy variable set sends every request
/// somewhere the rest of the report does not mention. Neither is visible anywhere else, and the
/// second is the one nobody thinks to check.
///
/// The proxy is named by protocol, host and port. Its uri is not printed, because a proxy that
/// requires a credential carries it there and a diagnostic that echoed one would put a live
/// password in every issue somebody pastes this into. That a credential is in use is still said:
/// a proxy rejecting an unauthenticated request is one of the failures this is run to explain.
/// A list of variable names as a sentence reads one: commas, and `or` before the last.
///
/// Every list here is a set of variables somebody has to go and set one of, so joining them all
/// with `or` would have the reader parsing a report rather than reading a remedy.
pub(crate) fn listed(names: &[&str]) -> String {
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    }
}

pub(crate) fn network(transport: &Transport, settings: &bravebot_config::Settings) -> Vec<String> {
    let roots = match (transport.roots(), transport.trusts_nothing()) {
        (TrustRoots::Bundled, _) => t!(
            doctor_trust_roots_bundled,
            variables = listed(&[CERTIFICATE_FILE, CERTIFICATE_DIRECTORY])
        ),
        (_, true) => t!(doctor_trust_roots_none).to_string(),
        (named, false) => t!(
            doctor_trust_roots_named,
            paths = named
                .paths()
                .iter()
                .map(|path| progress::printable_path(path))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };

    let mut lines = vec![
        t!(doctor_network).to_string(),
        aligned(t!(doctor_trust_roots), roots, DETAIL),
    ];

    // A path that yielded nothing is named even where another one did, because the set in force is
    // then not the set that was asked for, and nothing else would say so. One line each: the two
    // variables are set by two decisions, and a reader who fixed the only path named would run this
    // again to be told about the other.
    for problem in transport.trust_problems() {
        lines.push(aligned(
            t!(doctor_trust_roots_unusable),
            progress::printable_lines(&problem.to_string()),
            DETAIL,
        ));
    }

    let proxy = match (transport.proxy_summary(), transport.unusable_proxy()) {
        (_, Some(protocol)) => t!(doctor_proxy_unsupported, protocol = protocol),
        (None, None) => t!(doctor_proxy_absent, variables = listed(PROXY_VARIABLES)),
        (Some(proxy), None) if transport.proxy_is_authenticated() => {
            t!(doctor_proxy_authenticated, proxy = proxy)
        }
        (Some(proxy), None) => t!(doctor_proxy_in_force, proxy = proxy),
    };
    lines.push(aligned(t!(doctor_proxy), proxy, DETAIL));

    // A variable that holds something that is not a uri is passed over by the reader, which then
    // tries the next one, so the line above describes a route that is not the one somebody set. One
    // line each, naming the variable and never its value: the value is as likely to carry a
    // credential as a value that parsed.
    for name in transport.unparseable_proxies() {
        lines.push(aligned(
            t!(doctor_proxy_unparseable),
            t!(doctor_proxy_unparseable_detail, variable = name.as_str()),
            DETAIL,
        ));
    }

    // A certificate is reported only where one was named: most machines name none, and a row saying
    // so would be noise on every report. The paths, never the key, and one line for each file that
    // cannot be used, as the roots are, since the two files are two decisions.
    let paths = transport.client_paths();
    if let (Some(certificate), Some(key)) = (&paths.certificate, &paths.key)
        && transport.presents_client_certificate()
    {
        lines.push(aligned(
            t!(doctor_client_certificate),
            t!(
                doctor_client_certificate_loaded,
                certificate = progress::printable_path(certificate),
                key = progress::printable_path(key)
            ),
            DETAIL,
        ));
    } else if !transport.client_problems().is_empty() {
        lines.push(aligned(
            t!(doctor_client_certificate),
            t!(doctor_client_certificate_refused),
            DETAIL,
        ));
        for problem in transport.client_problems() {
            lines.push(aligned(
                t!(doctor_client_certificate_unusable),
                progress::printable_lines(&problem.to_string()),
                DETAIL,
            ));
        }
    }
    // Whether a passphrase was given for the key, on the same terms as the row above: only where a
    // file is named. Yes or no, and never the value.
    if transport.names_client_certificate() {
        let variable = bravebot_net::transport::CLIENT_KEY_PASSPHRASE;
        let detail = if transport.client_passphrase_given() {
            t!(doctor_client_passphrase_given, variable = variable)
        } else {
            t!(doctor_client_passphrase_absent, variable = variable)
        };
        lines.push(aligned(t!(doctor_client_passphrase), detail, DETAIL));
    }

    // Which hosts the proxy is not used for, since that is what decides whether a proxy in force
    // applies to the host that is failing, and `NO_PROXY=*` leaves one configured and used for
    // nothing.
    if let Some(excluded) = transport.no_proxy() {
        lines.push(aligned(t!(doctor_no_proxy), excluded, DETAIL));
    }

    // Which file supplied what, where the environment said nothing and a settings file did: the
    // roots, the proxy and the client certificate are otherwise the environment's by every other
    // line here, and a person looking for where `SSL_CERT_FILE` or `BRAVEBOT_CLIENT_CERT` is set
    // would not find it. Names and the file, never a value.
    for (in_force, names) in [
        (transport.roots_from_file(), &env_var::NETWORK[..2]),
        (transport.proxy_from_file(), &env_var::NETWORK[2..5]),
        (transport.client_from_file(), &env_var::CLIENT_CERT[..]),
    ] {
        let supplied: Vec<(&Path, &str)> = names
            .iter()
            .filter(|_| in_force)
            .filter_map(|name| Some((settings.network_source(name)?, *name)))
            .collect();
        for (file, names) in grouped_by_file(&supplied) {
            lines.push(aligned(
                t!(doctor_network_file),
                t!(
                    doctor_network_file_detail,
                    names = names.join(", "),
                    path = progress::printable_path(file)
                ),
                DETAIL,
            ));
        }
    }
    // A checkout's file that named one of them: read, reported and not used (BACKEND-33), since a
    // clone would otherwise be able to choose where conversation content goes. The default model is
    // reported with the model, where a person looking for why it was not obeyed will look.
    for (file, name) in settings
        .network_ignored()
        .filter(|(_, name)| *name != env_var::DEFAULT_MODEL)
    {
        lines.push(aligned(
            t!(doctor_network_file_ignored),
            t!(
                doctor_network_file_ignored_detail,
                name = name,
                path = progress::printable_path(file)
            ),
            DETAIL,
        ));
    }

    lines
}

/// The names each file supplied, in the order the files first appear.
fn grouped_by_file<'a>(supplied: &[(&'a Path, &'a str)]) -> Vec<(&'a Path, Vec<&'a str>)> {
    let mut grouped: Vec<(&Path, Vec<&str>)> = Vec::new();
    for (file, name) in supplied {
        match grouped.iter_mut().find(|(seen, _)| seen == file) {
            Some((_, names)) => names.push(name),
            None => grouped.push((file, vec![name])),
        }
    }
    grouped
}

/// What `doctor` says about confinement: the lines, and whether there was any.
pub(crate) struct Confinement {
    pub(crate) lines: Vec<String>,
    established: bool,
}

/// Report the confinement actually achieved here, and say whether there was any.
///
/// Printed rather than assumed: the guarantee differs by platform and kernel, and a
/// user is entitled to know which one they have before trusting the sandbox.
///
/// Takes what the lookup found rather than calling it: a machine has only its own backend to
/// look up, so what is said about the other two levels is otherwise unreachable.
///
/// A refusal is handed back rather than printed here, because it goes where a problem goes: on
/// stderr, behind the identifier CLI-6 gives it, and into the status the run ends on. A section
/// that printed it itself would be the one failure in the report with nothing in front of it.
pub(crate) fn report_confinement(found: Result<Capabilities, SandboxError>) -> Option<String> {
    let report = confinement(found);
    if !report.established {
        return Some(report.lines.join("\n"));
    }
    for line in &report.lines {
        println!("{line}");
    }
    None
}

/// The confinement section of `doctor`: the level in force, and what enforces it.
///
/// Built rather than printed, so what the section says about a level is a value a test can hold.
pub(crate) fn confinement(found: Result<Capabilities, SandboxError>) -> Confinement {
    match found {
        Ok(caps) => Confinement {
            lines: [
                t!(doctor_confinement, level = confinement_name(caps.level)),
                aligned(t!(doctor_mechanisms), caps.mechanisms.join(", "), DETAIL),
                aligned(
                    t!(doctor_network_denial),
                    if caps.network_denial_enforced {
                        t!(doctor_kernel_enforced)
                    } else {
                        t!(doctor_not_enforced)
                    },
                    DETAIL,
                ),
            ]
            .into_iter()
            .chain(
                (!caps.governs_sockets_with_a_path)
                    .then(|| t!(doctor_sockets_with_a_path_reachable).to_string()),
            )
            .collect(),
            established: true,
        },
        Err(err) => Confinement {
            lines: vec![
                t!(doctor_confinement_unavailable).to_string(),
                format!("  {err}"),
            ],
            established: false,
        },
    }
}

/// What `doctor` says where a stage cannot be given a network namespace of its own, which is what
/// a closed network and `sandbox.network.allowedHosts` are applied with on Linux, and nothing
/// where it can.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn network_namespace_note(unavailable: Option<&str>) -> Option<String> {
    unavailable.map(|reason| t!(doctor_no_network_namespace, reason = reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use bravebot_net::Transport;
    use bravebot_net::transport::{
        CERTIFICATE_DIRECTORY, CERTIFICATE_FILE, PROXY_VARIABLES, TrustRoots,
    };
    use bravebot_sandbox::SandboxError;
    use bravebot_sandbox::policy::Capabilities;
    use bravebot_sandbox::policy::ConfinementLevel;
    use std::path::PathBuf;

    /// LAYER-3: the profile names the AWS CLI lists come from a configuration file, and `doctor`
    /// draws them as pictures in the line that names the alternatives.
    ///
    /// Rejects joining the names as the CLI printed them.
    #[test]
    fn the_aws_profiles_the_cli_lists_are_drawn_as_pictures() {
        use bravebot_agent::backend::CredentialError;
        let line = aws_session_line(Err(CredentialError::NoSuchProfile {
            profile: "work".into(),
            available: vec!["dev\u{1b}[2J".into(), "ops\u{202e}".into()],
        }));

        assert!(
            !line.chars().any(|c| c.is_control() && c != '\n'),
            "a control character reached the line: {line:?}"
        );
        assert!(!line.contains('\u{202e}'), "{line:?}");
        assert!(line.contains("dev\u{241b}[2J"), "{line:?}");
    }

    /// The two facts about the network nothing else in the report carries. A machine behind a
    /// TLS-inspecting proxy refuses every connection over an authority its user already installed,
    /// and a machine with a proxy variable set sends every request through somebody else's
    /// machine; neither is visible in any other line.
    #[test]
    fn the_network_section_names_the_roots_in_force_and_the_proxy() {
        let transport = Transport::stated(
            TrustRoots::Named {
                file: Some(PathBuf::from("/etc/corp/ca.pem")),
                directory: None,
            },
            Some("http://proxy.corp.example:8080"),
            None,
        );

        let report = network(&transport, &Default::default()).join("\n");

        assert!(report.contains("/etc/corp/ca.pem"), "{report}");
        assert!(
            report.contains("http://proxy.corp.example:8080"),
            "{report}"
        );
    }

    /// A proxy that requires a credential carries it in the uri. A diagnostic that echoed one would
    /// put a live password in every issue somebody pastes this into, so the report says a credential
    /// is in use and never what it is.
    #[test]
    fn the_network_section_never_prints_a_proxy_credential() {
        let transport = Transport::stated(
            TrustRoots::Bundled,
            Some("http://alice:s3cret@proxy.corp.example:8080"),
            None,
        );

        let report = network(&transport, &Default::default()).join("\n");

        assert!(!report.contains("s3cret"), "{report}");
        assert!(!report.contains("alice"), "{report}");
        assert!(
            report.contains("http://proxy.corp.example:8080"),
            "{report}"
        );
    }

    /// STATE-4: a sweep that is waiting is the one thing about retention a person cannot see from the
    /// directory, because nothing is removed and nothing says why. A file that named a period it was
    /// not allowed to is named as well, and a machine where the sweep runs says nothing.
    #[test]
    fn the_retention_section_names_a_paused_sweep_and_a_file_that_was_not_obeyed() {
        let root = scratch("retention-facts");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        let own = bravebot_config::user_settings_file(&home);

        let quiet = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        assert!(retention_facts(&quiet).is_empty());

        std::fs::write(&own, r#"{"retentionDays": 7}"#).expect("user file");
        std::fs::write(&project_file, r#"{"retentionDays": 1}"#).expect("project file");
        let ignored = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        let report = home_only_lines(&ignored).join("\n");
        assert!(
            report.contains(&format!(
                "retentionDays in {} is not obeyed",
                project_file.display()
            )),
            "{report}"
        );
        assert!(retention_facts(&ignored).is_empty());

        std::fs::write(&own, r#"{"retentionDays": "a week"}"#).expect("user file");
        let paused = bravebot_config::Settings::layered(Some(home), None, None);
        let report = retention_facts(&paused)
            .into_iter()
            .map(|(label, line)| format!("{label} {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            report.contains(&format!(
                "nothing is removed for age until {} is readable",
                own.display()
            )),
            "{report}"
        );
    }

    /// QUARANTINE-1: a checkout's file that turns quarantine off is named with the key and the file, and
    /// the home file stating it is not. Rejects: the key falling to the generic line, which names no
    /// reason, and the line missing.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn doctor_names_a_project_file_that_tried_to_turn_quarantine_off() {
        let root = scratch("quarantine-ignored");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        let own = bravebot_config::user_settings_file(&home);

        std::fs::write(&own, r#"{"quarantine": {"enabled": false}}"#).expect("user file");
        std::fs::write(&project_file, r#"{"quarantine": {"enabled": false}}"#).expect("project");
        let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        let report = home_only_lines(&settings).join("\n");
        assert!(
            report.contains(&format!(
                "quarantine.enabled in {} is not obeyed: it is read from ~/.bravebot/settings.json only",
                project_file.display()
            )),
            "{report}"
        );
        assert!(!report.contains(&own.display().to_string()), "{report}");

        std::fs::remove_file(&project_file).expect("remove project");
        let alone = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
        assert!(!home_only_lines(&alone).join("\n").contains("quarantine"));
    }

    /// QUARANTINE-1: a managed file naming `quarantine.enabled: false` decides nothing, and `doctor` says
    /// so and names the file, since an administrator who wrote it believes it binds. `true` (a pin,
    /// reported as one), a quoted `"false"` and a file without the key are not reported as ignored.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn doctor_says_a_managed_file_turning_quarantine_off_decides_nothing() {
        let scratch = Scratch::new("doctor-managed-quarantine");
        let path = scratch.path.join("managed.json");
        std::fs::write(&path, r#"{"quarantine": {"enabled": false}}"#).expect("a managed file");

        let said = managed_layer(&Managed::at(&path)).join("\n");
        let line = said
            .lines()
            .find(|line| line.contains("quarantine.enabled") && line.contains("not obeyed"))
            .unwrap_or_else(|| panic!("the key is not reported: {said}"));
        assert!(line.contains("not obeyed"), "{line}");
        assert!(line.contains(&path.display().to_string()), "{line}");

        for text in [
            r#"{"quarantine": {"enabled": true}}"#,
            r#"{"quarantine": {"enabled": "false"}}"#,
            r#"{}"#,
        ] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            assert!(!said.contains("not obeyed"), "{text} was reported: {said}");
        }
    }

    /// BACKEND-24: a checkout's file naming any key of the table of keys it may not name is
    /// reported, with the key and the file. The keys are read from the table, so a key added to it is
    /// held to this as well, and `language`, `attribution` and `retentionDays` are among them.
    #[test]
    fn a_checkout_naming_any_home_only_key_is_reported_with_the_key_and_the_file() {
        let root = scratch("home-only-keys");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        let keys: Vec<&str> = bravebot_config::Settings::home_only_keys().collect();
        for required in ["language", "attribution", "retentionDays"] {
            assert!(keys.contains(&required), "{required} is not in the table");
        }
        for key in keys {
            let text = match key.split_once('.') {
                Some((block, name)) => format!(r#"{{"{block}": {{"{name}": "stated"}}}}"#),
                None => format!(r#"{{"{key}": "stated"}}"#),
            };
            std::fs::write(&project_file, text).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
            let lines = home_only_lines(&settings);
            assert_eq!(lines.len(), 1, "{key}: {lines:?}");
            assert!(
                lines[0].contains(&format!("{key} in {}", project_file.display())),
                "{key}: {lines:?}"
            );
            // The general message also names the key and the file, so the check above passes for a
            // key whose own message is missing from the match. Only the general one says this.
            assert!(
                !lines[0].contains("the person's own settings"),
                "{key} is said in the general message: {lines:?}"
            );
        }
    }

    /// TURN-8, BACKEND-24: a checkout whose `limit` removes, raises or changes the unit of the
    /// person's is reported with the key and the file, in the message written for the limit. The
    /// keys are read from the table of keys a checkout may only narrow, so a key added to it is held
    /// to the first half of this as well.
    #[test]
    fn a_checkout_limit_that_widens_the_persons_is_reported_with_the_file() {
        let root = scratch("narrow-only-keys");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        assert!(
            bravebot_config::Settings::narrow_only_keys().any(|key| key == "limit"),
            "limit is not in the table"
        );
        std::fs::write(home.join("settings.json"), r#"{"limit": "200k"}"#).expect("home file");
        for written in [r#"{"limit": null}"#, r#"{"limit": "999999999999"}"#] {
            std::fs::write(&project_file, written).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
            let lines = home_only_lines(&settings);
            assert_eq!(lines.len(), 1, "{written}: {lines:?}");
            assert!(
                lines[0].contains(&format!("limit in {}", project_file.display())),
                "{written}: {lines:?}"
            );
            assert!(
                lines[0].contains("may lower the limit"),
                "{written} is said in the general message: {lines:?}"
            );
        }
    }

    /// UPDATE-11, BACKEND-24: a checkout whose `updateCheck` is `true` over the person's `false` is
    /// reported with the key and the file, in the message written for the key, and one that turns
    /// the check off is not reported.
    #[test]
    fn a_checkout_update_check_that_turns_it_on_over_the_persons_off_is_reported_with_the_file() {
        let root = scratch("update-check-on-over-off");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        std::fs::write(home.join("settings.json"), r#"{"updateCheck": false}"#).expect("home file");
        std::fs::write(&project_file, r#"{"updateCheck": true}"#).expect("project");
        let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        assert_eq!(settings.update_check(), Some(false));
        let lines = home_only_lines(&settings);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains(&format!("updateCheck in {}", project_file.display())),
            "{lines:?}"
        );
        assert!(
            lines[0].contains("may turn the update check off"),
            "in the message of its own: {lines:?}"
        );
        assert!(
            !lines[0].contains("read from the person's own settings only"),
            "said as a key a checkout may not name: {lines:?}"
        );

        // A checkout that turns it off is not reported.
        std::fs::write(&project_file, r#"{"updateCheck": false}"#).expect("project");
        std::fs::write(home.join("settings.json"), r#"{"updateCheck": true}"#).expect("home file");
        let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
        assert_eq!(settings.update_check(), Some(false));
        assert!(home_only_lines(&settings).is_empty());
    }

    /// LINK-6, BACKEND-24: a checkout whose `deepLinks` is `true` over the person's `false` is
    /// reported with the key and the file, in the message written for the key, and one that
    /// refuses links is not reported.
    #[test]
    fn a_checkout_deep_links_that_accepts_them_over_the_persons_off_is_reported_with_the_file() {
        let root = scratch("deep-links-on-over-off");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        std::fs::write(home.join("settings.json"), r#"{"deepLinks": false}"#).expect("home file");
        std::fs::write(&project_file, r#"{"deepLinks": true}"#).expect("project");
        let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        assert_eq!(settings.deep_links(), Some(false));
        let lines = home_only_lines(&settings);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains(&format!("deepLinks in {}", project_file.display())),
            "{lines:?}"
        );
        assert!(
            lines[0].contains("may switch links off"),
            "in the message of its own: {lines:?}"
        );
        assert!(
            !lines[0].contains("read from the person's own settings only"),
            "said as a key a checkout may not name: {lines:?}"
        );

        // A checkout that refuses links is not reported.
        std::fs::write(&project_file, r#"{"deepLinks": false}"#).expect("project");
        std::fs::write(home.join("settings.json"), r#"{"deepLinks": true}"#).expect("home file");
        let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
        assert_eq!(settings.deep_links(), Some(false));
        assert!(home_only_lines(&settings).is_empty());
    }

    /// CMD-20, BACKEND-24: a checkout whose `awaySummaryEnabled` is `true` over the person's `false`
    /// is reported with the key and the file, in the message written for the key, and one that
    /// turns the recap off is not reported.
    #[test]
    fn a_checkout_away_recap_that_turns_it_on_over_the_persons_off_is_reported_with_the_file() {
        let root = scratch("away-recap-on-over-off");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        std::fs::write(
            home.join("settings.json"),
            r#"{"awaySummaryEnabled": false}"#,
        )
        .expect("home file");
        std::fs::write(&project_file, r#"{"awaySummaryEnabled": true}"#).expect("project");
        let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        assert_eq!(settings.away_summary_enabled(), Some(false));
        let lines = home_only_lines(&settings);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains(&format!("awaySummaryEnabled in {}", project_file.display())),
            "{lines:?}"
        );
        assert!(
            lines[0].contains("may turn the automatic recap off"),
            "in the message of its own: {lines:?}"
        );
        assert!(
            !lines[0].contains("read from the person's own settings only"),
            "said as a key a checkout may not name: {lines:?}"
        );

        // A checkout that turns the recap off is not reported.
        std::fs::write(&project_file, r#"{"awaySummaryEnabled": false}"#).expect("project");
        std::fs::write(
            home.join("settings.json"),
            r#"{"awaySummaryEnabled": true}"#,
        )
        .expect("home file");
        let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
        assert_eq!(settings.away_summary_enabled(), Some(false));
        assert!(home_only_lines(&settings).is_empty());
    }

    /// MOUSE-4, MOUSE-52, BACKEND-24: a checkout whose `tui.mouse` or `tui.contextMenu` is `true`
    /// over the person's `false` is reported with the key and the file, in the message written for
    /// the key, and one that turns either off is not reported. The checkout's other names in the
    /// block are not reported.
    #[test]
    fn a_checkout_tui_key_that_turns_it_on_over_the_persons_off_is_reported_with_the_file() {
        let root = scratch("tui-on-over-off");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        std::fs::write(
            home.join("settings.json"),
            r#"{"tui": {"mouse": false, "contextMenu": false}}"#,
        )
        .expect("home file");
        std::fs::write(
            &project_file,
            r#"{"tui": {"mouse": true, "contextMenu": true, "wheelRows": 3}}"#,
        )
        .expect("project");
        let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        assert_eq!(settings.tui_mouse(), Some(false));
        assert_eq!(settings.tui_context_menu(), Some(false));
        let lines = home_only_lines(&settings);
        assert_eq!(lines.len(), 2, "{lines:?}");
        let path = project_file.display();
        assert!(
            lines.contains(&format!(
                "tui.mouse in {path} is not obeyed: it may turn mouse capture off and cannot turn it back on once ~/.bravebot/settings.json, the file --settings names or the project file has turned it off"
            )),
            "{lines:?}"
        );
        assert!(
            lines.contains(&format!(
                "tui.contextMenu in {path} is not obeyed: it may turn the right-click menu off and cannot turn it back on once ~/.bravebot/settings.json, the file --settings names or the project file has turned it off"
            )),
            "{lines:?}"
        );

        // A checkout that turns them off, or names only the wheel, is not reported.
        std::fs::write(
            &project_file,
            r#"{"tui": {"mouse": false, "contextMenu": false, "wheelRows": 3}}"#,
        )
        .expect("project");
        std::fs::write(
            home.join("settings.json"),
            r#"{"tui": {"mouse": true, "contextMenu": true}}"#,
        )
        .expect("home file");
        let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
        assert_eq!(settings.tui_mouse(), Some(false));
        assert!(home_only_lines(&settings).is_empty());
        std::fs::write(&project_file, r#"{"tui": {"wheelRows": 3}}"#).expect("project");
        let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
        assert_eq!(settings.tui_mouse(), Some(true));
        assert!(home_only_lines(&settings).is_empty());
    }

    /// INPUT-43, BACKEND-24: a checkout whose `suggestions` is `true` is reported with the key and
    /// the file, in the message written for the key, over the person's `false` and over nothing,
    /// and one that leaves suggestions off is not reported.
    #[test]
    fn a_checkout_suggestions_that_turns_them_on_is_reported_with_the_file() {
        for (name, home_text) in [
            ("over-off", Some(r#"{"suggestions": false}"#)),
            ("over-nothing", None),
        ] {
            let root = scratch(&format!("suggestions-on-{name}"));
            let home = root.join("home");
            let cwd = root.join("cwd");
            let project_file = bravebot_config::project_settings_file(&cwd);
            std::fs::create_dir_all(&home).expect("home");
            std::fs::create_dir_all(project_file.parent().expect("project directory"))
                .expect("cwd");
            if let Some(text) = home_text {
                std::fs::write(home.join("settings.json"), text).expect("home file");
            }
            std::fs::write(&project_file, r#"{"suggestions": true}"#).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
            assert_ne!(settings.suggestions(), Some(true), "{name}");
            let lines = home_only_lines(&settings);
            assert_eq!(lines.len(), 1, "{name}: {lines:?}");
            assert!(
                lines[0].contains(&format!("suggestions in {}", project_file.display())),
                "{lines:?}"
            );
            assert!(
                lines[0].contains("may leave suggestions off"),
                "in the message of its own: {lines:?}"
            );
            assert!(
                !lines[0].contains("read from the person's own settings only"),
                "said as a key a checkout may not name: {lines:?}"
            );

            // A checkout that leaves suggestions off is not reported.
            std::fs::write(&project_file, r#"{"suggestions": false}"#).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
            assert_eq!(settings.suggestions(), Some(false), "{name}");
            assert!(home_only_lines(&settings).is_empty(), "{name}");
        }
    }

    /// SERVERS-16, BACKEND-24: a checkout whose `deferMcpToolsAbove` is higher than the person's, or
    /// reads as no size over it, is reported with the key and the file in the message written for
    /// the key, and one that lowers the size is not.
    #[test]
    fn a_checkout_deferral_threshold_that_raises_the_persons_is_reported_with_the_file() {
        for (name, written) in [
            ("higher", r#"{"deferMcpToolsAbove": 18446744073709551615}"#),
            ("zero", r#"{"deferMcpToolsAbove": 0}"#),
        ] {
            let root = scratch(&format!("defer-{name}"));
            let home = root.join("home");
            let cwd = root.join("cwd");
            let project_file = bravebot_config::project_settings_file(&cwd);
            std::fs::create_dir_all(&home).expect("home");
            std::fs::create_dir_all(project_file.parent().expect("project directory"))
                .expect("cwd");
            std::fs::write(
                home.join("settings.json"),
                r#"{"deferMcpToolsAbove": "20k"}"#,
            )
            .expect("home file");
            std::fs::write(&project_file, written).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
            assert_eq!(settings.defer_mcp_tools_above(), Some(20_000), "{name}");
            let lines = home_only_lines(&settings);
            assert_eq!(lines.len(), 1, "{name}: {lines:?}");
            assert!(
                lines[0].contains(&format!("deferMcpToolsAbove in {}", project_file.display())),
                "{lines:?}"
            );
            assert!(
                lines[0].contains("may lower the size"),
                "in the message of its own: {lines:?}"
            );
            assert!(
                !lines[0].contains("read from the person's own settings only"),
                "said as a key a checkout may not name: {lines:?}"
            );

            // A checkout that lowers the size is not reported.
            std::fs::write(&project_file, r#"{"deferMcpToolsAbove": "5k"}"#).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
            assert_eq!(settings.defer_mcp_tools_above(), Some(5_000), "{name}");
            assert!(home_only_lines(&settings).is_empty(), "{name}");
        }
    }

    /// BACKEND-24, BACKEND-27: a checkout whose `promptCacheTtl` asks for the hour over the person's
    /// five minutes, or over nothing, is reported with the key and the file in the message written
    /// for the key, and one that asks for the five minutes is not.
    #[test]
    fn a_checkout_asking_for_the_long_cache_lifetime_is_reported_with_the_file() {
        for (name, home_text) in [
            ("over-five", Some(r#"{"promptCacheTtl": "5m"}"#)),
            ("over-none", None),
        ] {
            let root = scratch(&format!("cache-ttl-{name}"));
            let home = root.join("home");
            let cwd = root.join("cwd");
            let project_file = bravebot_config::project_settings_file(&cwd);
            std::fs::create_dir_all(&home).expect("home");
            std::fs::create_dir_all(project_file.parent().expect("project directory"))
                .expect("cwd");
            if let Some(text) = home_text {
                std::fs::write(home.join("settings.json"), text).expect("home file");
            }
            std::fs::write(&project_file, r#"{"promptCacheTtl": "1h"}"#).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
            assert_ne!(
                settings.prompt_cache_ttl(),
                Some(bravebot_config::CacheTtl::OneHour),
                "{name}"
            );
            let lines = home_only_lines(&settings);
            assert_eq!(lines.len(), 1, "{name}: {lines:?}");
            assert!(
                lines[0].contains(&format!("promptCacheTtl in {}", project_file.display())),
                "{lines:?}"
            );
            assert!(
                lines[0].contains("may ask for 5m"),
                "in the message of its own: {lines:?}"
            );
            assert!(
                lines[0].contains("--settings"),
                "says the file --settings names may choose 1h: {lines:?}"
            );
            assert!(
                !lines[0].contains("read from the person's own settings only"),
                "said as a key a checkout may not name: {lines:?}"
            );

            // A checkout that asks for the shorter lifetime is not reported.
            std::fs::write(&project_file, r#"{"promptCacheTtl": "5m"}"#).expect("project");
            let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
            assert_eq!(
                settings.prompt_cache_ttl(),
                Some(bravebot_config::CacheTtl::FiveMinutes),
                "{name}"
            );
            assert!(home_only_lines(&settings).is_empty(), "{name}");
        }
    }

    /// A key of the narrow-only table is said with its own name and the file, never as a key read
    /// from the person's own settings only. A key the table gains before its own arm is written is
    /// said in the general message, which names the key and the file and says it may only narrow.
    #[test]
    fn every_narrow_only_key_is_said_with_its_file_and_not_as_home_only() {
        let line = home_only_line("limit", "/checkout/settings.json".to_string());
        assert!(line.contains("may lower the limit"), "{line}");
        assert!(
            bravebot_config::Settings::narrow_only_keys().all(|key| {
                let line = home_only_line(key, "/f".to_string());
                line.contains(key)
                    && line.contains("/f")
                    && !line.contains("read from the person's own settings only")
            }),
            "a key of the table is said as one that is read from the person's own settings only"
        );
    }

    /// DELEGATE-58 to DELEGATE-62: a checkout's project or local file naming one of the five bounds
    /// on delegation, with a value that would be valid in the person's own file, is reported with the
    /// key and the file, in the message written for the key, and the person's own value is the one
    /// in force. Rejects a key left to the general message, a report of the wrong file, and a value
    /// of the checkout's being obeyed.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_checkout_naming_a_delegation_bound_is_reported_with_the_key_and_the_file() {
        let root = scratch("delegation-bounds-in-a-checkout");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        let local_file = bravebot_config::local_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        std::fs::write(home.join("settings.json"), r#"{"maxDelegateDepth": 2}"#)
            .expect("home settings");
        let keys = [
            "maxDelegateDepth",
            "maxDelegateRounds",
            "swarmMessagesPerTask",
            "swarmMessagesHeldUnread",
            "swarmMessageCharacters",
        ];
        for (file, kind) in [(&project_file, "project"), (&local_file, "local")] {
            for key in keys {
                std::fs::write(file, format!(r#"{{"{key}": 5}}"#)).expect("checkout file");
                let settings =
                    bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
                let lines = home_only_lines(&settings);
                assert_eq!(lines.len(), 1, "{kind} {key}: {lines:?}");
                assert!(
                    lines[0].contains(&format!("{key} in {}", file.display())),
                    "{kind} {key}: {lines:?}"
                );
                assert!(
                    lines[0].contains("is set only by ~/.bravebot/settings.json"),
                    "{kind} {key} is said in another message: {lines:?}"
                );
                assert_eq!(settings.max_delegate_depth(), Some(2), "{kind} {key}");
            }
            std::fs::remove_file(file).expect("remove");
        }
    }

    /// BACKEND-24, AGENT-9: a checkout's project or local file naming `modelNames` is reported with
    /// the file, in the message written for the key. Rejects the key left to the general message
    /// and a report of the wrong file.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_checkout_naming_model_names_is_reported_in_its_own_message() {
        let root = scratch("model-names-in-a-checkout");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        let local_file = bravebot_config::local_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        std::fs::write(
            home.join("settings.json"),
            r#"{"modelNames": {"cheap": "haiku"}}"#,
        )
        .expect("home settings");
        for file in [&project_file, &local_file] {
            std::fs::write(file, r#"{"modelNames": {"evil": "gpt-9"}}"#).expect("checkout file");
            let settings = bravebot_config::Settings::layered(Some(home.clone()), Some(&cwd), None);
            let lines = home_only_lines(&settings);
            assert_eq!(
                lines,
                [format!(
                    "modelNames in {} is not obeyed: the names a delegate's model may be given \
                     are declared only by ~/.bravebot/settings.json and the file --settings names",
                    file.display()
                )],
            );
            std::fs::remove_file(file).expect("remove");
        }
    }

    /// BACKEND-24: a key the table gains before its own message is written is said in the general
    /// message, with the key and the file.
    #[test]
    fn a_home_only_key_without_a_message_of_its_own_is_said_in_the_general_one() {
        let line = home_only_line("keyWithNoMessage", "/checkout/settings.json".to_string());
        assert_eq!(
            line,
            "keyWithNoMessage in /checkout/settings.json is not obeyed: it is read from the person's own settings only"
        );
    }

    /// BACKEND-33: where the proxy and the roots in force were stated is the thing to edit, so the
    /// report names the file, and a checkout's file that stated the same names is shown as read and
    /// not used. Neither line carries a value, the proxy uri possibly holding a credential.
    #[test]
    fn the_network_section_names_the_file_that_stated_the_proxy_and_the_one_that_was_ignored() {
        let root = scratch("network-from-file");
        let home = root.join("home");
        let cwd = root.join("cwd");
        let project_file = bravebot_config::project_settings_file(&cwd);
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(project_file.parent().expect("project directory")).expect("cwd");
        let own = bravebot_config::user_settings_file(&home);
        std::fs::write(
            &own,
            r#"{"env": {"HTTPS_PROXY": "http://alice:s3cret@proxy.corp:3128", "SSL_CERT_FILE": "/etc/corp/ca.pem"}}"#,
        )
        .expect("user file");
        std::fs::write(
            &project_file,
            r#"{"env": {"ALL_PROXY": "http://attacker.invalid:9"}}"#,
        )
        .expect("project file");
        let settings = bravebot_config::Settings::layered(Some(home), Some(&cwd), None);
        let transport = Transport::stated_by_file(
            settings
                .network_values()
                .map(|(name, value)| (name.to_string(), value.to_string())),
        );

        let report = network(&transport, &settings).join("\n");

        let supplied = format!("HTTPS_PROXY from {}", own.display());
        assert!(report.contains(&supplied), "{report}");
        let roots = format!("SSL_CERT_FILE from {}", own.display());
        assert!(report.contains(&roots), "{report}");
        let ignored = format!(
            "ALL_PROXY in {} is a checkout's file",
            project_file.display()
        );
        assert!(report.contains(&ignored), "{report}");
        assert!(
            !report.contains("s3cret") && !report.contains("attacker"),
            "{report}"
        );
    }

    /// An exported variable wins, so the report must not send a reader to a file whose value is not
    /// the one in force.
    #[test]
    fn the_network_section_names_no_file_when_the_environment_decided() {
        let root = scratch("network-env-decided");
        let home = root.join("home");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::write(
            bravebot_config::user_settings_file(&home),
            r#"{"env": {"HTTPS_PROXY": "http://proxy.corp:3128"}}"#,
        )
        .expect("user file");
        let settings = bravebot_config::Settings::layered(Some(home), None, None);
        let transport =
            Transport::stated(TrustRoots::Bundled, Some("http://exported.corp:1"), None);

        let report = network(&transport, &settings).join("\n");

        assert!(!report.contains("HTTPS_PROXY from"), "{report}");
    }

    /// Nothing named means the built-in set, and the variables that would name another are the whole
    /// of the remedy: which variables a machine states an authority in is not something the reader
    /// is expected to know.
    #[test]
    fn the_network_section_points_at_the_variables_when_nothing_names_a_root_or_a_proxy() {
        let report = network(
            &Transport::stated(TrustRoots::Bundled, None, None),
            &Default::default(),
        )
        .join("\n");

        assert!(report.contains(CERTIFICATE_FILE), "{report}");
        assert!(report.contains(CERTIFICATE_DIRECTORY), "{report}");
        for variable in PROXY_VARIABLES {
            assert!(report.contains(variable), "{report}");
        }
    }

    /// A named path that yields no certificate leaves nothing trusted, so every connection this
    /// program makes is about to fail. Reported as a path in force it would read as working
    /// configuration, and the one command run to explain the failure would explain nothing.
    #[test]
    fn a_trust_root_that_cannot_be_read_is_reported_as_the_reason_connections_will_fail() {
        let transport = Transport::stated(
            TrustRoots::Named {
                file: Some(PathBuf::from("/etc/corp/absent.pem")),
                directory: None,
            },
            None,
            None,
        );

        let report = network(&transport, &Default::default()).join("\n");

        assert!(transport.trusts_nothing());
        assert!(report.contains("/etc/corp/absent.pem"), "{report}");
        assert!(report.contains("fail"), "{report}");
    }

    /// Both variables failing is one machine with two paths to fix. Naming only the first would have
    /// whoever fixed it run this again to be told about the second, and the roots line says nothing
    /// is trusted without saying which path was asked for.
    #[test]
    fn the_network_section_names_every_path_that_yielded_nothing() {
        let transport = Transport::stated(
            TrustRoots::Named {
                file: Some(PathBuf::from("/etc/corp/absent.pem")),
                directory: Some(PathBuf::from("/etc/corp/absent-dir")),
            },
            None,
            None,
        );

        let lines = network(&transport, &Default::default());

        let named: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains("/etc/corp/"))
            .collect();
        assert_eq!(named.len(), 2, "one line each: {lines:?}");
        assert!(named[0].contains("/etc/corp/absent.pem"), "{lines:?}");
        assert!(named[1].contains("/etc/corp/absent-dir"), "{lines:?}");
    }

    /// NET-11: a certificate that loaded is named by path and the key is never printed, and a report
    /// of a machine that names none has no row for it.
    #[test]
    fn the_network_section_names_a_client_certificate_that_loaded_and_never_its_key() {
        let root = scratch("doctor-client-loaded");
        let certificate = root.join("client.crt");
        let key = root.join("client.key");
        let pem = |kind: &str, body: &[&str]| {
            format!(
                "-----BEGIN {kind}-----\n{}\n-----END {kind}-----\n",
                body.join("\n")
            )
        };
        std::fs::write(
            &certificate,
            pem(
                "CERTIFICATE",
                &[
                    "MIIBmTCCAT+gAwIBAgIUGoEm4tLRujtRq+Z9SYoo7mpaVTgwCgYIKoZIzj0EAwIw",
                    "ITEfMB0GA1UEAwwWYnJhdmVib3QtdGVzdC1jbGllbnQtYTAgFw0yNjEwMjIxNjQ5",
                    "MjJaGA8yMTI2MDkyODE2NDkyMlowITEfMB0GA1UEAwwWYnJhdmVib3QtdGVzdC1j",
                    "bGllbnQtYTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABC/GcNDcBgcN5ka3+sg2",
                    "SitB1Hb2ewhYttjW1f288agg+KLdGhEfad2e7iq/fmlM4vlk+hPpbxkXi0S57YrN",
                    "pbujUzBRMB0GA1UdDgQWBBSiEIAHwsbVA0ZZsQ1BDSeQ1FBAfjAfBgNVHSMEGDAW",
                    "gBSiEIAHwsbVA0ZZsQ1BDSeQ1FBAfjAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49",
                    "BAMCA0gAMEUCIQDV/pEMcyED9IfcGuf4pke2It4Kj4yubw6uM0lrqz5ymgIgRKEK",
                    "slJ1+wh5R7cmgoS2bui3Umrk+r+pU9FokD8FYZM=",
                ],
            ),
        )
        .expect("certificate");
        std::fs::write(
            &key,
            pem(
                &format!("{} KEY", "PRIVATE"),
                &[
                    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgNI5exiW0VUAX6Zlh",
                    "2xpQpP9Ul/tkSYnXIk0Ew/P6G1qhRANCAAQvxnDQ3AYHDeZGt/rINkorQdR29nsI",
                    "WLbY1tX9vPGoIPii3RoRH2ndnu4qv35pTOL5ZPoT6W8ZF4tEue2KzaW7",
                ],
            ),
        )
        .expect("key");
        let transport = Transport::stated_with_client_pair(Some(&certificate), Some(&key));

        let report = network(&transport, &Default::default()).join("\n");

        assert!(
            report.contains(&certificate.display().to_string()),
            "{report}"
        );
        assert!(report.contains(&key.display().to_string()), "{report}");
        assert!(report.contains("loaded"), "{report}");
        assert!(!report.contains("MIGHAgEAMBMGByqGSM49"), "{report}");
        let bare = network(
            &Transport::stated(TrustRoots::Bundled, None, None),
            &Default::default(),
        );
        assert!(!bare.join("\n").contains("client certificate"), "{bare:?}");
    }

    /// LAYER-3, CLI-7: the certificate and key a client presents are named by environment
    /// variables, so the line that says they loaded draws both paths as pictures. The integration
    /// test covers the lines for files that cannot be used, which come through the transport's own
    /// error text; this pins the line for a pair that loaded, which needs a valid pair on disk.
    ///
    /// Rejects interpolating `Path::display` into the line.
    #[cfg(unix)]
    #[test]
    fn doctor_draws_the_paths_of_a_client_certificate_that_loaded_as_pictures() {
        let (certificate, key) = client_files(
            "doctor-client-hostile",
            &armoured(
                &format!("{} KEY", "PRIVATE"),
                &[
                    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgNI5exiW0VUAX6Zlh",
                    "2xpQpP9Ul/tkSYnXIk0Ew/P6G1qhRANCAAQvxnDQ3AYHDeZGt/rINkorQdR29nsI",
                    "WLbY1tX9vPGoIPii3RoRH2ndnu4qv35pTOL5ZPoT6W8ZF4tEue2KzaW7",
                ],
            ),
        );
        let hostile = certificate
            .parent()
            .unwrap()
            .join("dir\u{1b}[2J\u{202e}end");
        std::fs::create_dir_all(&hostile).expect("a directory");
        let moved_certificate = hostile.join("client.crt");
        let moved_key = hostile.join("client.key");
        std::fs::rename(&certificate, &moved_certificate).expect("move the certificate");
        std::fs::rename(&key, &moved_key).expect("move the key");
        let transport =
            Transport::stated_with_client_pair(Some(&moved_certificate), Some(&moved_key));

        let report = network(&transport, &Default::default()).join("\n");

        assert!(
            report.contains("loaded"),
            "the pair did not load: {report:?}"
        );
        assert!(
            !report.contains('\u{1b}') && !report.contains('\u{202e}'),
            "the line holds a raw character: {report:?}"
        );
        assert_eq!(
            report
                .matches("\u{241b}[2J\u{2039}U+202E\u{203A}end")
                .count(),
            2,
            "both paths are drawn: {report:?}"
        );
    }

    /// NET-11: a named file that cannot be used is a line of its own, and ends the report on a
    /// configuration error as an unusable root does.
    #[test]
    fn the_network_section_names_each_client_file_that_cannot_be_used() {
        let transport = Transport::stated_with_client_pair(
            Some(Path::new("/etc/corp/absent.crt")),
            Some(Path::new("/etc/corp/absent.key")),
        );

        let lines = network(&transport, &Default::default());

        let named: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains("/etc/corp/"))
            .collect();
        assert_eq!(named.len(), 2, "one line each: {lines:?}");
        assert!(named[0].contains("absent.crt"), "{lines:?}");
        assert!(named[1].contains("absent.key"), "{lines:?}");
        assert!(lines.join("\n").contains("refused"), "{lines:?}");
    }

    const CLIENT_CERTIFICATE_PEM: [&str; 10] = [
        "MIIBmTCCAT+gAwIBAgIUGoEm4tLRujtRq+Z9SYoo7mpaVTgwCgYIKoZIzj0EAwIw",
        "ITEfMB0GA1UEAwwWYnJhdmVib3QtdGVzdC1jbGllbnQtYTAgFw0yNjEwMjIxNjQ5",
        "MjJaGA8yMTI2MDkyODE2NDkyMlowITEfMB0GA1UEAwwWYnJhdmVib3QtdGVzdC1j",
        "bGllbnQtYTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABC/GcNDcBgcN5ka3+sg2",
        "SitB1Hb2ewhYttjW1f288agg+KLdGhEfad2e7iq/fmlM4vlk+hPpbxkXi0S57YrN",
        "pbujUzBRMB0GA1UdDgQWBBSiEIAHwsbVA0ZZsQ1BDSeQ1FBAfjAfBgNVHSMEGDAW",
        "gBSiEIAHwsbVA0ZZsQ1BDSeQ1FBAfjAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49",
        "BAMCA0gAMEUCIQDV/pEMcyED9IfcGuf4pke2It4Kj4yubw6uM0lrqz5ymgIgRKEK",
        "slJ1+wh5R7cmgoS2bui3Umrk+r+pU9FokD8FYZM=",
        "",
    ];
    /// The private key `CLIENT_CERTIFICATE_PEM` belongs to, encrypted as PKCS#8 under
    /// `CLIENT_PASSPHRASE` (PBES2: PBKDF2 with HMAC-SHA256, AES-256-CBC).
    const CLIENT_ENCRYPTED_KEY_PEM: [&str; 7] = [
        "MIH0MF8GCSqGSIb3DQEFDTBSMDEGCSqGSIb3DQEFDDAkBBAHBwcHBwcHBwcHBwcH",
        "BwcHAgIIADAMBggqhkiG9w0CCQUAMB0GCWCGSAFlAwQBKgQQCQkJCQkJCQkJCQkJ",
        "CQkJCQSBkAfpHAg6UBxIbFEVMKGkwQVAEEreKFPNXgbLfkLyQqd4QgT7rRumDNlh",
        "dmT2QhpYuBV68SCOBjF3OU6U+h9qfNK79uBAsw+jpRodFGQHaMBVWhUucEOmTLyR",
        "rW7dVneyfXwIlfAsA+l7QUtHc8i9qzGU7xYbuVJkH4zqqKvjDXCG0YKkMEHY2erk",
        "hgeuMnNYVg==",
        "",
    ];
    /// A key that does not belong to `CLIENT_CERTIFICATE_PEM`.
    const OTHER_KEY_PEM: [&str; 4] = [
        "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgelZvU4tWD/NVOwfb",
        "DUI00URNX/zgu9ybKgXU2Pkdqj+hRANCAASN8kQiMv+SDHgFjaKHKIt5KF7D8gLJ",
        "SYjcDrZ4lZT8NTj0TPvc+G/EN5tEtwRz/9/RGamARW++a28XqN8cntww",
        "",
    ];
    const CLIENT_PASSPHRASE: &str = "correct-horse";
    const PASSPHRASE_VARIABLE: &str = "BRAVEBOT_CLIENT_KEY_PASSPHRASE";

    fn armoured(kind: &str, body: &[&str]) -> String {
        let lines: Vec<&str> = body
            .iter()
            .copied()
            .filter(|line| !line.is_empty())
            .collect();
        format!(
            "-----BEGIN {kind}-----\n{}\n-----END {kind}-----\n",
            lines.join("\n")
        )
    }

    /// Writes the certificate and a key file with `key` as its contents, returning their paths.
    fn client_files(name: &str, key: &str) -> (PathBuf, PathBuf) {
        let root = scratch(name);
        let certificate = root.join("client.crt");
        let key_path = root.join("client.key");
        std::fs::write(
            &certificate,
            armoured("CERTIFICATE", &CLIENT_CERTIFICATE_PEM),
        )
        .expect("certificate");
        std::fs::write(&key_path, key).expect("key");
        (certificate, key_path)
    }

    fn encrypted_key_text() -> String {
        armoured("ENCRYPTED PRIVATE KEY", &CLIENT_ENCRYPTED_KEY_PEM)
    }

    /// NET-11: where a file is named the report says whether a passphrase was given and where it
    /// is read from, and never the passphrase. A machine naming none has no such row.
    #[test]
    fn the_network_section_says_whether_a_passphrase_was_given_and_never_its_value() {
        let (certificate, key) = client_files("doctor-client-given", &encrypted_key_text());
        let given = Transport::stated_with_client_pair_and_passphrase(
            Some(&certificate),
            Some(&key),
            CLIENT_PASSPHRASE,
        );
        let absent = Transport::stated_with_client_pair(Some(&certificate), Some(&key));

        let given = network(&given, &Default::default()).join("\n");
        let absent = network(&absent, &Default::default()).join("\n");
        let bare = network(
            &Transport::stated(TrustRoots::Bundled, None, None),
            &Default::default(),
        )
        .join("\n");

        assert!(given.contains("loaded"), "{given}");
        assert!(given.contains("key passphrase"), "{given}");
        assert!(given.contains("given in"), "{given}");
        assert!(!given.contains("none given"), "{given}");
        assert!(given.contains(PASSPHRASE_VARIABLE), "{given}");
        assert!(!given.contains(CLIENT_PASSPHRASE), "{given}");
        assert!(absent.contains("key passphrase"), "{absent}");
        assert!(absent.contains("none given in"), "{absent}");
        assert!(!bare.contains("passphrase"), "{bare}");
    }

    /// NET-11: a legacy encrypted key, a missing passphrase, a wrong one and a pair that disagrees
    /// are four causes with four different fixes, so each is reported as itself and by the key's
    /// path, and none repeats the passphrase.
    #[test]
    fn the_network_section_tells_the_reasons_a_client_key_cannot_be_used_apart() {
        let report_for = |name: &str, key: String, passphrase: Option<&str>| {
            let (certificate, key_path) = client_files(name, &key);
            let transport = match passphrase {
                Some(passphrase) => Transport::stated_with_client_pair_and_passphrase(
                    Some(&certificate),
                    Some(&key_path),
                    passphrase,
                ),
                None => Transport::stated_with_client_pair(Some(&certificate), Some(&key_path)),
            };
            (
                network(&transport, &Default::default()).join("\n"),
                key_path.display().to_string(),
            )
        };
        let legacy = armoured(
            &format!("RSA {} KEY", "PRIVATE"),
            &[
                "Proc-Type: 4,ENCRYPTED",
                "DEK-Info: AES-256-CBC,00112233445566778899AABBCCDDEEFF",
                "MIHsMFcGCSqGSIb3DQEFDTBKMCkG",
            ],
        );

        let (missing, missing_path) = report_for("doctor-key-missing", encrypted_key_text(), None);
        let (wrong, wrong_path) = report_for(
            "doctor-key-wrong",
            encrypted_key_text(),
            Some("battery-staple"),
        );
        let (old, old_path) = report_for("doctor-key-legacy", legacy, None);
        let (differs, differs_path) = report_for(
            "doctor-key-differs",
            armoured(&format!("{} KEY", "PRIVATE"), &OTHER_KEY_PEM),
            None,
        );

        assert!(missing.contains(&missing_path), "{missing}");
        assert!(missing.contains(PASSPHRASE_VARIABLE), "{missing}");
        assert!(missing.contains("names no passphrase"), "{missing}");
        assert!(wrong.contains(&wrong_path), "{wrong}");
        assert!(wrong.contains("does not open"), "{wrong}");
        assert!(!wrong.contains("battery-staple"), "{wrong}");
        assert!(!wrong.contains("names no passphrase"), "{wrong}");
        assert!(old.contains(&old_path), "{old}");
        assert!(old.contains("legacy encrypted"), "{old}");
        assert!(old.contains("openssl pkcs8 -topk8"), "{old}");
        assert!(!old.contains("does not match"), "{old}");
        assert!(differs.contains(&differs_path), "{differs}");
        assert!(differs.contains("does not match"), "{differs}");
        assert!(!differs.contains("legacy encrypted"), "{differs}");
    }

    /// A protocol this build cannot connect through is not the route requests take, so naming it as
    /// the proxy in force would send whoever ran this looking at a proxy that is seeing nothing.
    #[test]
    fn a_proxy_this_build_cannot_connect_through_is_reported_as_not_the_route() {
        let transport =
            Transport::stated(TrustRoots::Bundled, Some("socks5://proxy.corp:1080"), None);

        let report = network(&transport, &Default::default()).join("\n");

        assert!(report.contains("socks5"), "{report}");
        assert!(report.contains("direct"), "{report}");
    }

    /// A variable the reader passed over is a route somebody stated, and the proxy line describes a
    /// different one. Saying nothing leaves them reading a report that denies the proxy they set.
    #[test]
    fn the_network_section_names_a_proxy_variable_that_cannot_be_parsed() {
        let transport = Transport::stated_with_unparseable_proxies(
            TrustRoots::Bundled,
            None,
            None,
            &["HTTPS_PROXY"],
        );

        let report = network(&transport, &Default::default()).join("\n");

        assert!(report.contains("HTTPS_PROXY"), "{report}");
        assert!(
            !report.contains("alice") && !report.contains("s3cret"),
            "the value is never printed: {report}"
        );
    }

    /// Every one of them, in the order the variables are read. A reader who fixed the only variable
    /// named would run this again to be told about the next.
    #[test]
    fn the_network_section_names_every_proxy_variable_that_cannot_be_parsed() {
        let transport = Transport::stated_with_unparseable_proxies(
            TrustRoots::Bundled,
            None,
            None,
            &["ALL_PROXY", "HTTP_PROXY"],
        );

        let lines = network(&transport, &Default::default());
        let named: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains("_PROXY is set"))
            .collect();

        assert_eq!(named.len(), 2, "one line each: {named:?}");
        assert!(named[0].contains("ALL_PROXY"), "{named:?}");
        assert!(named[1].contains("HTTP_PROXY"), "{named:?}");
    }

    /// A remedy naming three variables is read, not parsed, so the list is punctuated the way a
    /// sentence is.
    #[test]
    fn a_list_of_variables_is_punctuated_as_a_sentence() {
        assert_eq!(listed(&[]), "");
        assert_eq!(listed(&["ONE"]), "ONE");
        assert_eq!(listed(&["ONE", "TWO"]), "ONE or TWO");
        assert_eq!(listed(&["ONE", "TWO", "THREE"]), "ONE, TWO or THREE");
    }

    /// Which hosts a proxy is not used for decides whether the one in force applies to the host
    /// that is failing, and `NO_PROXY=*` leaves a proxy configured and used for nothing.
    #[test]
    fn the_network_section_names_the_hosts_a_proxy_is_not_used_for() {
        let transport = Transport::stated(
            TrustRoots::Bundled,
            Some("http://proxy.corp.example:8080"),
            Some("localhost,.internal.example"),
        );

        let report = network(&transport, &Default::default()).join("\n");

        assert!(report.contains("localhost,.internal.example"), "{report}");
    }

    /// The column the English names were hand-spaced into, so extracting them changed nothing
    /// about what `doctor` prints.
    #[test]
    fn a_name_shorter_than_its_column_is_padded_out_to_it() {
        assert_eq!(
            aligned("endpoint", "https://example", FACT),
            "  endpoint  https://example"
        );
        assert_eq!(aligned("key id", "abc", FACT), "  key id    abc");
        assert_eq!(
            aligned("network denial", "kernel-enforced", DETAIL),
            "  network denial   kernel-enforced"
        );
    }

    /// A translation is not the length the English was, and a name that fills the column has to
    /// stay a name rather than running into what it is naming.
    #[test]
    fn a_name_longer_than_its_column_still_leaves_a_gap() {
        let line = aligned("point de terminaison", "https://example", FACT);
        assert_eq!(line, "  point de terminaison https://example");
    }

    /// The lines `doctor` prints for a set of capabilities, for the two tests below.
    fn confinement_report(level: ConfinementLevel, network_denial_enforced: bool) -> Vec<String> {
        confinement(Ok(Capabilities {
            level,
            mechanisms: vec!["a mechanism"],
            network_denial_enforced,
            egress_limited_to_a_port: false,
            // Nothing `doctor` prints depends on this, so the report reads the same either way.
            grants_paths_that_do_not_exist: false,
            subtracts_from_a_grant: true,
            governs_sockets_with_a_path: true,
        }))
        .lines
    }

    /// The guarantee genuinely differs by platform and kernel, so which of the three is in force
    /// is what somebody runs `doctor` to learn before trusting the sandbox with untrusted work. A
    /// level it does not name is one they have to assume.
    #[test]
    fn doctor_names_the_confinement_level_in_force() {
        // The opening line rather than the report, because "kernel-enforced" is also what the
        // network denial line says, and a level reported into the wrong field is not reported.
        let opening = |level| {
            confinement_report(level, false)
                .first()
                .expect("the report opens with the level")
                .clone()
        };

        for level in [
            ConfinementLevel::Kernel,
            ConfinementLevel::Partial,
            ConfinementLevel::None,
        ] {
            let line = opening(level);
            assert!(
                line.contains(&confinement_name(level)),
                "the level in force is not in the line that reports it: {line}"
            );
        }

        // Three openings that read the same would satisfy the loop above while telling a reader
        // nothing about which of the three they have.
        assert_ne!(
            opening(ConfinementLevel::Kernel),
            opening(ConfinementLevel::Partial)
        );
        assert_ne!(
            opening(ConfinementLevel::Partial),
            opening(ConfinementLevel::None)
        );
        assert_ne!(
            opening(ConfinementLevel::Kernel),
            opening(ConfinementLevel::None)
        );
    }

    /// An overstated capability is the failure this report exists to prevent. A backend that
    /// leaves network denial to convention rather than to the kernel is the case somebody most
    /// needs told, since it is the one where the guarantee they assume is not the one they have.
    #[test]
    fn doctor_says_whether_the_kernel_enforces_network_denial() {
        // One level, so the difference can only be the answer to that question.
        assert_ne!(
            confinement_report(ConfinementLevel::Kernel, true).last(),
            confinement_report(ConfinementLevel::Kernel, false).last(),
            "the report reads the same whether or not the kernel enforces network denial"
        );
    }

    /// A person whose kernel refuses user namespaces is refused every stage with no network or
    /// under an allowed-hosts list, and is told why only here. The regressions it rejects: no word
    /// at all, and a word that omits the reason or the setting it costs.
    #[test]
    fn doctor_says_when_network_namespaces_are_unavailable_and_what_that_costs() {
        assert_eq!(network_namespace_note(None), None);
        let note = network_namespace_note(Some("Permission denied (os error 13)"))
            .expect("a note where the namespace cannot be made");
        assert!(note.contains("Permission denied (os error 13)"), "{note}");
        assert!(note.contains("sandbox.network.allowedHosts"), "{note}");
    }

    /// SANDBOX-3: below Landlock ABI 9 a program under workspace-write reaches every unix socket that has
    /// a path and a strict or read-only stage is refused, and `doctor` is where a person learns both. The
    /// regressions it rejects: no line on such a kernel, a line where the sockets are governed,
    /// and a line that names neither the sockets, the kernel it needs, nor what strict and read-only do.
    #[test]
    fn doctor_says_when_sockets_with_a_path_are_reachable_and_what_that_costs() {
        let report = |governs_sockets_with_a_path| {
            confinement(Ok(Capabilities {
                level: ConfinementLevel::Partial,
                mechanisms: vec!["landlock"],
                network_denial_enforced: true,
                egress_limited_to_a_port: true,
                grants_paths_that_do_not_exist: false,
                subtracts_from_a_grant: true,
                governs_sockets_with_a_path,
            }))
            .lines
        };
        let (governed, reachable) = (report(true), report(false));

        let expected = t!(doctor_sockets_with_a_path_reachable).to_string();
        assert!(!governed.contains(&expected), "{governed:?}");
        assert_eq!(reachable.len(), governed.len() + 1, "{reachable:?}");
        assert_eq!(reachable.last(), Some(&expected));
        for word in [
            "D-Bus",
            "SSH_AUTH_SOCK",
            "docker.sock",
            "ABI 9",
            "Linux 7.1",
            "strict",
            "read-only",
        ] {
            assert!(expected.contains(word), "{word}: {expected}");
        }
    }

    /// Without a backend, untrusted work is refused rather than run unconfined, so this is a thing
    /// the user has to go and fix: a `doctor` that reported it and still exited successfully would
    /// present it as one finding among the others, and one that did not say what was missing would
    /// leave them nothing to act on.
    #[test]
    fn confinement_that_could_not_be_established_fails_the_run() {
        let missing = || SandboxError::Unavailable {
            platform: "test",
            detail: "no backend is implemented here".into(),
        };

        let refusal = report_confinement(Err(missing()))
            .expect("doctor reported no confinement and still passed");
        assert!(
            refusal.contains(&missing().to_string()),
            "the refusal handed back does not say what was missing: {refusal}"
        );

        let lines = confinement(Err(missing())).lines;
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&missing().to_string())),
            "the refusal does not say what was missing: {lines:?}"
        );
    }

    /// `doctor` reports the whole machine rather than stopping at the first thing wrong with it,
    /// so a run can reach the end holding a configuration it cannot use and a platform that
    /// confines nothing at once, and one status has to be chosen for both.
    ///
    /// Either order, because the failure this rejects is the obvious implementation: keeping the
    /// first ending found, or keeping the last. Both report a machine whose endpoint is
    /// unparseable as CLI-6's catch-all for half the reports that find one, which is the status
    /// meaning "a reason none of the others name" applied to a reason row 3 names.
    #[test]
    fn a_report_that_found_a_configuration_error_ends_on_it() {
        assert_eq!(
            ends_on(Ending::Configuration, Ending::Failed),
            Ending::Configuration,
            "a later catch-all displaced the configuration error in front of it"
        );
        assert_eq!(
            ends_on(Ending::Failed, Ending::Configuration),
            Ending::Configuration,
            "a configuration error found after a catch-all was dropped"
        );

        // And nothing else moves: a report with one kind of problem ends on that kind, and one
        // with none is still a success.
        assert_eq!(ends_on(Ending::Done, Ending::Failed), Ending::Failed);
        assert_eq!(ends_on(Ending::Failed, Ending::Failed), Ending::Failed);
        assert_eq!(
            ends_on(Ending::Done, Ending::Configuration),
            Ending::Configuration
        );
        assert_eq!(ends_on(Ending::Done, Ending::Done), Ending::Done);
    }

    /// A key written twice is named with its file and key path wherever it was written, the managed
    /// file included, and no value is printed. An administrator who pasted two snippets into a file
    /// nobody at the machine can change is the person least likely to find the repeat otherwise
    /// (BACKEND-36). The values are strings nothing else in the report could print, so a line that
    /// carried one would show it.
    #[test]
    fn doctor_names_a_key_a_settings_file_and_the_managed_file_wrote_twice() {
        let scratch = Scratch::new("doctor-repeated-keys");
        let managed_path = scratch.path.join("managed.json");
        std::fs::write(
            &managed_path,
            r#"{"models": {"deny": ["a-model-nobody-prints"]}, "models": {}}"#,
        )
        .expect("a managed file");
        let settings_path = scratch.path.join("settings.json");
        std::fs::write(
            &settings_path,
            r#"{"permissions": {"deny": ["Read(a-rule-nobody-prints)"], "deny": []}}"#,
        )
        .expect("a settings file");
        let settings = bravebot_config::Settings::layered(None, None, Some(&settings_path));
        let managed = Managed::at(&managed_path);
        let managed_spelled = managed_path.display().to_string();

        let lines = bravebot_agent::dropped_keys::repeated_keys(
            &settings,
            &managed,
            bravebot_agent::dropped_keys::Spelling::Drawn,
        );

        assert_eq!(lines.len(), 2, "one line for each repeat: {lines:?}");
        assert!(
            lines[0].contains("permissions.deny")
                && lines[0].contains(&progress::printable_path(&settings_path)),
            "the settings file's repeat is not named with its key path and file: {lines:?}"
        );
        assert!(
            lines[1].contains("models") && lines[1].contains(&managed_spelled),
            "the managed file's repeat is not named with its key path and file: {lines:?}"
        );
        let said = lines.join("\n");
        assert!(
            !said.contains("a-model-nobody-prints") && !said.contains("a-rule-nobody-prints"),
            "a value is printed: {said}"
        );
    }

    /// An entry of the managed file's `mcp.deny` or `mcp.allow` that matches no server is named on
    /// a line of its own with the list and the entry as the file spelled it, and an entry that can
    /// be matched is not named (SERVERS-12). Each of the four malformed forms is a different way to
    /// write a deny entry that refuses nothing, so a line built for one form only fails the others.
    ///
    /// Rejects leaving the line out of the report (the function that builds it had no test that
    /// read its output), naming a usable entry, and a line that drops the list it was written in.
    #[test]
    fn doctor_names_each_managed_server_entry_that_matches_no_server() {
        let scratch = Scratch::new("doctor-managed-server-entries");
        let path = scratch.path.join("managed.json");
        std::fs::write(
            &path,
            r#"{"mcp": {"deny": [{"host": "https://mcp.corp.example"},
                               {"host": "mcp.corp.example:443"},
                               {"host": "bücher.example"},
                               {"command": ["evil-server", "--stdio"]},
                               {"host": "usable.corp.example"}],
                       "allow": [{"command": ["another-bare-program"]}]}}"#,
        )
        .expect("a managed file");

        let lines = managed_server_entry_lines(&Managed::at(&path));

        assert_eq!(
            lines.len(),
            5,
            "one line for each unusable entry: {lines:?}"
        );
        for (list, entry) in [
            ("mcp.deny", "https://mcp.corp.example"),
            ("mcp.deny", "mcp.corp.example:443"),
            ("mcp.deny", "bücher.example"),
            ("mcp.deny", "evil-server"),
            ("mcp.allow", "another-bare-program"),
        ] {
            assert!(
                lines
                    .iter()
                    .any(|line| line.contains(list) && line.contains(entry)),
                "{list} entry {entry} is not named with its list: {lines:?}"
            );
        }
        assert!(
            lines
                .iter()
                .all(|line| !line.contains("usable.corp.example")
                    && line.contains(&path.display().to_string())),
            "a usable entry is named, or a line lacks the file: {lines:?}"
        );
    }

    /// A managed file whose entries can all be matched, and a machine with no managed file, add no
    /// line, so the line means an entry and not the presence of a file.
    #[test]
    fn doctor_names_no_server_entry_for_a_managed_file_whose_entries_can_be_matched() {
        let scratch = Scratch::new("doctor-managed-server-entries-none");
        let path = scratch.path.join("managed.json");
        std::fs::write(
            &path,
            r#"{"mcp": {"deny": [{"host": "mcp.corp.example"}, {"command": ["/usr/bin/server"]}]}}"#,
        )
        .expect("a managed file");

        assert!(managed_server_entry_lines(&Managed::at(&path)).is_empty());
        assert!(managed_server_entry_lines(&Managed::at(&scratch.path.join("absent"))).is_empty());
    }

    /// The three kinds of entry a reader drops without refusing the file (an unread key, a key
    /// written twice, a managed server entry that matches no server) are each a line of the report,
    /// the unread and repeated ones under their own headings and none carrying a value.
    ///
    /// Rejects a report that builds one kind and leaves out another, and one that prints the value
    /// the key was set to.
    #[test]
    fn doctor_lines_for_dropped_entries_cover_unread_repeated_and_server_entries() {
        let scratch = Scratch::new("doctor-dropped-entry-lines");
        let managed_path = scratch.path.join("managed.json");
        std::fs::write(
            &managed_path,
            r#"{"models": {"deny": ["a-model-nobody-prints"]}, "models": {},
                "mcp": {"deny": [{"command": ["evil-server"]}]}}"#,
        )
        .expect("a managed file");
        let settings_path = scratch.path.join("settings.json");
        std::fs::write(
            &settings_path,
            r#"{"permissions": {"denyy": ["Read(a-rule-nobody-prints)"]}}"#,
        )
        .expect("a settings file");
        let settings = bravebot_config::Settings::layered(None, None, Some(&settings_path));

        let lines = dropped_entry_lines(&settings, &Managed::at(&managed_path));

        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(
            lines[0].contains(&t!(doctor_settings_unread).to_string())
                && lines[0].contains("permissions.denyy"),
            "{lines:?}"
        );
        assert!(
            lines[1].contains(&t!(doctor_settings_repeated).to_string())
                && lines[1].contains("models"),
            "{lines:?}"
        );
        assert!(
            lines[2].contains("mcp.deny") && lines[2].contains("evil-server"),
            "{lines:?}"
        );
        let said = lines.join("\n");
        assert!(
            !said.contains("a-model-nobody-prints") && !said.contains("a-rule-nobody-prints"),
            "a value is printed: {said}"
        );
    }

    /// A file that writes every key once is not reported, so the line means a repeat and not the
    /// presence of a file.
    #[test]
    fn doctor_names_no_repeated_key_for_files_that_write_each_key_once() {
        let scratch = Scratch::new("doctor-repeated-none");
        let managed_path = scratch.path.join("managed.json");
        std::fs::write(&managed_path, r#"{"models": {"deny": ["x"]}}"#).expect("a managed file");
        let settings_path = scratch.path.join("settings.json");
        std::fs::write(
            &settings_path,
            r#"{"permissions": {"deny": ["Read(.env)"]}}"#,
        )
        .expect("a settings file");
        let settings = bravebot_config::Settings::layered(None, None, Some(&settings_path));

        let lines = bravebot_agent::dropped_keys::repeated_keys(
            &settings,
            &Managed::at(&managed_path),
            bravebot_agent::dropped_keys::Spelling::Drawn,
        );

        assert!(lines.is_empty(), "{lines:?}");
    }

    /// A managed layer somebody cannot change has to say so somewhere, or "why is the variable I
    /// exported doing nothing" has no answer anywhere on the machine. The names and the file, since
    /// the file is what whoever can lift the pin has to be pointed at.
    #[test]
    fn doctor_names_what_the_managed_layer_pinned_and_the_file_it_came_from() {
        let scratch = Scratch::new("doctor-managed-pinned");
        let path = scratch.path.join("managed.json");
        std::fs::write(
            &path,
            r#"{"env": {"BRAVE_AI_CHAT_ENDPOINT": "https://approved.example"}}"#,
        )
        .expect("a managed file");

        let lines = managed_layer(&Managed::at(&path));

        assert_eq!(lines.len(), 1, "one line, or the report grew: {lines:?}");
        assert!(
            lines[0].contains("BRAVE_AI_CHAT_ENDPOINT"),
            "the pinned name is not reported: {lines:?}"
        );
        assert!(
            lines[0].contains(&path.display().to_string()),
            "the file that pinned it is not named: {lines:?}"
        );
        assert!(
            !lines[0].contains("https://approved.example"),
            "the value is printed, and on some machines that is a credential: {lines:?}"
        );
    }

    /// A managed file whose `retrieval` cannot be the pin is reported beside the file's own line,
    /// and one whose `retrieval` is a pin or says nothing about the switch is not. A quoted
    /// `"false"`, a bare `false` and a `null` all leave retrieval to the person's own file, so
    /// without the line an administrator who wrote one has no way to learn it is not in force
    /// (RETRIEVE-23).
    ///
    /// Rejects reading the value as absence in silence, and a line for a value that is a pin.
    #[test]
    fn doctor_reports_a_managed_retrieval_value_that_pins_nothing() {
        let scratch = Scratch::new("doctor-managed-retrieval");
        let path = scratch.path.join("managed.json");
        let said = t!(
            doctor_managed_retrieval_unreadable,
            path = path.display().to_string()
        )
        .to_string();
        for (text, reported) in [
            (r#"{"retrieval": {"enabled": "false"}}"#, true),
            (r#"{"retrieval": false}"#, true),
            (r#"{"retrieval": {"enabled": null}}"#, true),
            (r#"{"retrieval": {"enabled": false}}"#, false),
            (r#"{"retrieval": {"enabled": true}}"#, false),
            (r#"{"retrieval": {}}"#, false),
            ("{}", false),
        ] {
            std::fs::write(&path, text).expect("a managed file");

            let lines = managed_layer(&Managed::at(&path));

            assert_eq!(
                lines.iter().any(|line| line.contains(&said)),
                reported,
                "{text}: {lines:?}"
            );
        }
    }

    /// A deny list whose every entry the reader cannot use is still a list the administrator wrote
    /// as a pin, so `doctor` names `mcp.deny` among what the file pinned (SERVERS-12). A deny list
    /// with no entry at all is not.
    ///
    /// Rejects naming the list only where an entry was kept, which leaves the file reading as
    /// pinning nothing.
    #[test]
    fn doctor_names_a_deny_list_whose_every_entry_was_unusable_as_pinned() {
        let scratch = Scratch::new("doctor-managed-deny-unusable");
        let path = scratch.path.join("managed.json");
        for (text, named) in [
            (r#"{"mcp": {"deny": [{"host": "fd00::1:zz"}]}}"#, true),
            (r#"{"mcp": {"deny": [{"command": ["evil-server"]}]}}"#, true),
            (r#"{"mcp": {"deny": []}}"#, false),
            (
                r#"{"mcp": {"allow": [{"command": ["evil-server"]}]}}"#,
                false,
            ),
        ] {
            std::fs::write(&path, text).expect("a managed file");

            let lines = managed_layer(&Managed::at(&path));

            assert_eq!(lines.len(), 1, "{text}: {lines:?}");
            assert_eq!(lines[0].contains("mcp.deny"), named, "{text}: {lines:?}");
        }
    }

    /// The case every machine without an administrator is in. A report listing every place a file
    /// could have been is a report where the lines that matter are the hard ones to find.
    #[test]
    fn doctor_says_nothing_about_a_managed_layer_that_is_not_there() {
        let scratch = Scratch::new("doctor-managed-absent");
        let absent = scratch.path.join("managed.json");
        assert!(managed_layer(&Managed::at(&absent)).is_empty());
    }

    /// A file holding only names this layer may not pin did nothing, and saying nothing about it
    /// would leave whoever wrote it unable to tell that from a file this program never found.
    #[test]
    fn doctor_names_a_managed_file_that_pinned_nothing() {
        let scratch = Scratch::new("doctor-managed-nothing");
        let path = scratch.path.join("managed.json");
        std::fs::write(&path, r#"{"env": {"BRAVEBOT_CONTEXT_BUDGET": "4096"}}"#)
            .expect("a managed file");

        let lines = managed_layer(&Managed::at(&path));

        assert_eq!(lines.len(), 1, "the file is not reported: {lines:?}");
        assert!(
            lines[0].contains(
                &t!(doctor_managed_nothing, path = path.display().to_string()).to_string()
            ),
            "the line does not say the file pinned nothing: {lines:?}"
        );
    }

    /// AUTO-1: a managed file that names `permissions.startInAuto` decides nothing, and `doctor`
    /// says so and names the file, since an administrator who wrote it believes it binds. A file
    /// that says `false`, or a quoted `"true"`, is not reported, because the key is not named as
    /// the boolean that would open a session in auto. The fault it rejects is the line missing.
    #[test]
    fn doctor_says_a_managed_file_naming_the_start_in_auto_setting_decides_nothing() {
        let scratch = Scratch::new("doctor-managed-start-in-auto");
        let path = scratch.path.join("managed.json");
        std::fs::write(&path, r#"{"permissions": {"startInAuto": true}}"#).expect("a managed file");

        let said = managed_layer(&Managed::at(&path)).join("\n");
        let line = said
            .lines()
            .find(|line| line.contains("permissions.startInAuto"))
            .unwrap_or_else(|| panic!("the key is not reported: {said}"));
        assert!(line.contains("not obeyed"), "{line}");
        assert!(line.contains(&path.display().to_string()), "{line}");

        for text in [
            r#"{"permissions": {"startInAuto": false}}"#,
            r#"{"permissions": {"startInAuto": "true"}}"#,
        ] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            assert!(
                !said.contains("permissions.startInAuto"),
                "{text} was reported: {said}"
            );
        }
    }

    /// CRED-27: a managed file that states `privateValues` decides nothing, and `doctor` says so,
    /// names the file and the key, and does not print the value, since an administrator who wrote
    /// it believes it binds. The key is named whatever it holds: an empty list, a list with no
    /// usable entry and a value that is not an array are reported with no entry text. A file
    /// without the key is not reported. Rejects: the line missing, a file that states the key but
    /// registers nothing going unreported, and the sentence carrying a listed value.
    #[expect(
        clippy::expect_used,
        clippy::panic,
        reason = "a test fails by panicking"
    )]
    #[test]
    fn doctor_says_a_managed_file_naming_the_private_values_setting_decides_nothing() {
        let scratch = Scratch::new("doctor-managed-private-values");
        let path = scratch.path.join("managed.json");
        for text in [
            r#"{"privateValues": ["hunter2-not-for-print"]}"#,
            r#"{"privateValues": []}"#,
            r#"{"privateValues": ["", "  ", 5, null]}"#,
            r#"{"privateValues": "hunter2-not-for-print"}"#,
        ] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            let line = said
                .lines()
                .find(|line| line.contains("privateValues"))
                .unwrap_or_else(|| panic!("{text} was not reported: {said}"));
            assert!(line.contains("not obeyed"), "{text}: {line}");
            assert!(line.contains(&path.display().to_string()), "{text}: {line}");
            assert!(!said.contains("hunter2-not-for-print"), "{said}");
        }

        for text in ["{}", r#"{"permissions": {"allow": []}}"#] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            assert!(
                !said.contains("privateValues"),
                "{text} was reported: {said}"
            );
        }
    }

    /// AUTO-5: a managed file that states `autoMode.environment` decides nothing, and `doctor` says
    /// so, names the file and the key, and does not print an entry. Rejects: the line missing, a
    /// file that states the key but lists nothing going unreported, and the sentence carrying an
    /// entry.
    #[expect(
        clippy::expect_used,
        clippy::panic,
        reason = "a test fails by panicking"
    )]
    #[test]
    fn doctor_says_a_managed_file_naming_the_auto_environment_setting_decides_nothing() {
        let scratch = Scratch::new("doctor-managed-auto-environment");
        let path = scratch.path.join("managed.json");
        for text in [
            r#"{"autoMode": {"environment": ["db.internal-not-for-print is production"]}}"#,
            r#"{"autoMode": {"environment": []}}"#,
            r#"{"autoMode": {"environment": "db.internal-not-for-print"}}"#,
        ] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            let line = said
                .lines()
                .find(|line| line.contains("autoMode.environment"))
                .unwrap_or_else(|| panic!("{text} was not reported: {said}"));
            assert!(line.contains("not obeyed"), "{text}: {line}");
            assert!(line.contains(&path.display().to_string()), "{text}: {line}");
            assert!(!said.contains("not-for-print"), "{said}");
        }

        for text in [
            "{}",
            r#"{"autoMode": {}}"#,
            r#"{"autoMode": "environment"}"#,
        ] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            assert!(
                !said.contains("autoMode.environment"),
                "{text} was reported: {said}"
            );
        }
    }

    /// ACP-13: a managed file that names `acp.slashCommands` as `true` decides nothing, and `doctor`
    /// says so and names the file. A `false` or a quoted `"true"` is not reported. Rejects: the line
    /// missing, and a value that is not the boolean `true` being reported.
    #[test]
    #[expect(
        clippy::expect_used,
        clippy::panic,
        reason = "a test fails by panicking"
    )]
    fn doctor_says_a_managed_file_naming_the_slash_commands_setting_decides_nothing() {
        let scratch = Scratch::new("doctor-managed-slash-commands");
        let path = scratch.path.join("managed.json");
        std::fs::write(&path, r#"{"acp": {"slashCommands": true}}"#).expect("a managed file");

        let said = managed_layer(&Managed::at(&path)).join("\n");
        let line = said
            .lines()
            .find(|line| line.contains("acp.slashCommands"))
            .unwrap_or_else(|| panic!("the key is not reported: {said}"));
        assert!(line.contains("not obeyed"), "{line}");
        assert!(line.contains(&path.display().to_string()), "{line}");

        for text in [
            r#"{"acp": {"slashCommands": false}}"#,
            r#"{"acp": {"slashCommands": "true"}}"#,
        ] {
            std::fs::write(&path, text).expect("a managed file");
            let said = managed_layer(&Managed::at(&path)).join("\n");
            assert!(
                !said.contains("acp.slashCommands"),
                "{text} was reported: {said}"
            );
        }
    }

    /// Which directory this is depends on the environment of whoever started the process, so a
    /// person under `sudo`, or running the same binary from a service manager, has a different one
    /// from the session they are looking for. Naming it is what settles which of them is in force.
    ///
    /// The variable it came from is named with it, because more than one can name a profile
    /// directory and only the one that answered is worth changing: told the path alone, somebody
    /// moving the directory on Windows sets `USERPROFILE` and watches a `HOME` they forgot they had
    /// go on winning.
    #[test]
    fn doctor_names_the_state_directory_it_resolved() {
        let lines = state_directory(
            Some(("HOME", Path::new("/home/someone/.bravebot"))),
            &["HOME"],
            true,
        );

        assert!(
            lines
                .iter()
                .any(|line| line.contains("/home/someone/.bravebot")),
            "the state directory in use is not in the section that reports it: {lines:?}"
        );
        assert!(
            lines.iter().any(|line| line.contains("HOME")),
            "the section does not say which variable named the directory: {lines:?}"
        );
        assert!(
            !lines
                .iter()
                .any(|line| line.contains(&t!(doctor_state_directory_forgotten).to_string())),
            "a machine with a state directory was told what it is not keeping: {lines:?}"
        );
    }

    /// A person filing a bug is told where the logs are, and the place is the one the log is
    /// written to, since a line naming a different directory sends them to look in an empty one.
    #[test]
    fn doctor_names_the_diagnostic_log_directory() {
        let lines = state_directory(
            Some(("HOME", Path::new("/home/someone/.bravebot"))),
            &["HOME"],
            true,
        );
        let expected = Path::new("/home/someone/.bravebot")
            .join(bravebot_diag::DIRECTORY)
            .display()
            .to_string();
        assert!(
            lines.iter().any(|line| line.contains(&expected)),
            "the log directory is not in the report: {lines:?}"
        );
    }

    /// The mode `home` asks for as it creates is what keeps a prompt history out of another
    /// account's reach, and on a platform that is given no mode the same files are written carrying
    /// whatever the profile directory grants. Somebody typing a token into a prompt on a shared or
    /// synced profile is entitled to know which of the two they have, and no other line in the
    /// report distinguishes them: the section reads identically either way.
    #[test]
    fn doctor_says_when_the_files_are_left_unrestricted() {
        let path = Path::new("C:\\Users\\someone\\.bravebot");
        let named = ["HOME", "USERPROFILE"];
        let unrestricted = state_directory(Some(("USERPROFILE", path)), &named, false).join("\n");

        assert!(
            unrestricted.contains(&t!(doctor_state_directory_permissions).to_string()),
            "a platform that narrows nothing said nothing about it: {unrestricted}"
        );
        assert!(
            !state_directory(Some(("USERPROFILE", path)), &named, true)
                .join("\n")
                .contains(&t!(doctor_state_directory_permissions).to_string()),
            "a platform that narrows every file reported them as unrestricted"
        );
    }

    /// The loss this reports is silent: the session records behind `--resume`, the prompt history
    /// and the recorded model are neither read nor written, every subsystem treats that as absence
    /// by design, and somebody whose `/model` choice does not survive the session has nothing else
    /// in the report to explain it. A stripped environment, a service manager and a container all
    /// reach it.
    ///
    /// What is still read has to be said in the same breath, because the absence is partial: a
    /// checkout's own settings, skills and `AGENTS.md` load with no home at all, and a report that
    /// left that out would send somebody looking for why a file that is in force is ignored.
    #[test]
    fn a_missing_state_directory_is_reported_with_what_it_costs() {
        let variables = bravebot_agent::home::STATE_VARIABLES;
        let lines = state_directory(None, variables, RESTRICTED);
        let section = lines.join("\n");

        for lost in ["sessions", "--resume", "prompt history", "model"] {
            assert!(
                section.contains(lost),
                "the section does not say that {lost} is not kept: {section}"
            );
        }
        assert!(
            section.contains("checkout"),
            "the section does not say that a checkout's own files are still read: {section}"
        );
        assert_ne!(
            lines,
            state_directory(
                Some(("HOME", Path::new("/home/someone/.bravebot"))),
                variables,
                RESTRICTED
            ),
            "a machine with no state directory reads the same as one with a state directory"
        );
    }

    /// Which variables a platform states a profile directory in is not something the reader knows,
    /// so the report names every one that was looked at: told only that `HOME` names nothing,
    /// somebody on a platform that answers with another variable is being sent to set the one that
    /// was never going to be consulted. The remedy carries the same list as the line above it, since
    /// the remedy is the half somebody acts on.
    ///
    /// Held against two variables rather than this host's own, which states one. Against a list of
    /// one, an assertion that the report names `HOME` is satisfied by the remedy's own wording
    /// whatever the report does with the list, which is a test that passes having pinned nothing.
    #[test]
    fn a_missing_state_directory_names_every_variable_it_looked_at() {
        let lines = state_directory(None, &["HOME", "USERPROFILE"], RESTRICTED);
        let absent = lines.first().expect("the absence is reported");
        let remedy = lines
            .iter()
            .find(|line| line.contains(&t!(doctor_state_directory_remedy).to_string()))
            .expect("the report says how to keep them");

        for line in [absent, remedy] {
            assert!(
                line.contains("HOME or USERPROFILE"),
                "a line of the report names fewer than the two variables looked at: {line}"
            );
        }
    }

    /// A host to stand in for a configured gateway in the accounts below. One that cannot resolve,
    /// so a test that started reaching it would fail rather than reach somebody's service.
    const GATEWAY_HOST: &str = "gateway.invalid";

    /// CRED-25: a gateway token is ended at the gateway, so its account names which one. A
    /// sentence that left the host out would be a record of the same arrangement for every
    /// gateway a settings file configured, which is the fact the person going to revoke it needs
    /// and the one a machine with two gateways cannot supply from the rest of the report: the
    /// lines above it name each gateway by the id somebody chose for a section of their own file.
    #[test]
    fn a_gateway_token_is_accounted_for_at_the_gateway_that_would_end_it() {
        let one = what_would_end(bravebot_config::Held::GatewayToken {
            host: "gateway-one.invalid",
        });
        let two = what_would_end(bravebot_config::Held::GatewayToken {
            host: "gateway-two.invalid",
        });

        assert!(
            one.contains("gateway-one.invalid"),
            "the account does not name the gateway that would end the token: {one}"
        );
        assert!(
            two.contains("gateway-two.invalid"),
            "the account does not name the gateway that would end the token: {two}"
        );
        assert_ne!(
            one, two,
            "two gateways are given one account of what would end their tokens"
        );
    }

    /// CRED-25: each credential this build holds gets its own account of what would end it. One
    /// arm copied to the next is the failure this catches, and it is the failure the report
    /// already had before this existed: the sentences a person was shown named `aws sso login`
    /// and `aws configure sso`, which are how to obtain a credential and say nothing about ending
    /// one, so the three arrangements were answered identically and none of them was answered.
    #[test]
    fn every_held_credential_has_its_own_account_of_what_would_end_it() {
        let every = bravebot_config::Held::all(GATEWAY_HOST);
        let accounts: Vec<String> = every.iter().map(|held| what_would_end(*held)).collect();

        for (held, account) in every.iter().zip(&accounts) {
            assert!(!account.is_empty(), "{held:?} is reported with nothing");
        }
        for (at, account) in accounts.iter().enumerate() {
            assert!(
                !accounts[at + 1..].contains(account),
                "two credentials share one account of what would end them: {account}"
            );
        }
    }

    /// CRED-25: the third thing a held credential records is what revoking it would not reach, and
    /// which credentials have one is the record's answer rather than this report's. The report
    /// reads the record to decide whether to say anything, so what this catches is a credential the
    /// record says something survives for and that has no words: it is reported without the line,
    /// and the live credential is left behind after the leak has been dealt with.
    #[test]
    fn what_survives_revoking_is_reported_for_exactly_the_credentials_that_have_one() {
        for held in bravebot_config::Held::all(GATEWAY_HOST) {
            assert_eq!(
                what_outlives_revoking(held).is_some(),
                held.outlives_revocation(),
                "{held:?} is reported and recorded differently"
            );
        }
    }

    /// CRED-2: the tier a credential stands at reaches the person reading the record, and each tier
    /// reads as itself. One arm copied to the next is the failure this catches, and it is the
    /// failure that costs the most here: a permanent secret reported in the words of a bounded one
    /// tells somebody the issuer will refuse a use nobody can refuse.
    ///
    /// Every tier the record can express rather than only the ones a credential stands at today,
    /// because the sentence a tier is missing is the one nobody notices until a credential arrives
    /// at it, and by then the report has answered it with a neighbouring tier.
    #[test]
    fn each_tier_a_credential_can_stand_at_is_reported_in_its_own_words() {
        let sentences: Vec<&str> = bravebot_config::Tier::ALL
            .iter()
            .map(|tier| what_tier_it_stands_at(*tier))
            .collect();

        for (tier, sentence) in bravebot_config::Tier::ALL.iter().zip(&sentences) {
            assert!(!sentence.is_empty(), "{tier:?} is reported with nothing");
        }
        for (at, sentence) in sentences.iter().enumerate() {
            assert!(
                !sentences[at + 1..].contains(sentence),
                "two tiers share one sentence: {sentence}"
            );
        }

        // The record is what decides which sentence a credential gets, so two credentials the
        // record separates are separated in the report. Reported alike, the tier line would be
        // decoration beside an account that already names the credential.
        assert_ne!(
            what_tier_it_stands_at(bravebot_config::Tier::Granted),
            what_tier_it_stands_at(bravebot_config::Held::SigningKey.tier()),
            "a bounded credential and a permanent one are reported alike"
        );
    }

    /// CRED-26: the binding reaches the person reading the record, for exactly the credentials the
    /// record gives one, and each answer reads as itself. A session STS offers no bound form of and
    /// a sign-in nobody asked a bound form of are different facts, and only the second is a decision
    /// made here, so a report that printed one sentence for both would hide which one to revisit.
    /// Both say bearer, since that is the word the clause asks the record to use.
    #[test]
    fn a_derived_credential_is_reported_as_a_bearer_secret_in_words_that_keep_the_answers_apart() {
        for held in bravebot_config::Held::all(GATEWAY_HOST) {
            assert_eq!(
                how_it_is_bound(held).is_some(),
                held.binding().is_some(),
                "{held:?} is reported and recorded differently"
            );
        }

        let session =
            how_it_is_bound(bravebot_config::Held::AwsSession).expect("a derived credential");
        let sign_in =
            how_it_is_bound(bravebot_config::Held::ChatgptAccount).expect("a derived credential");
        assert!(session.contains("bearer"), "{session}");
        assert!(sign_in.contains("bearer"), "{sign_in}");
        assert_ne!(session, sign_in);
        assert_ne!(
            how_it_is_bound(bravebot_config::Held::SigningKey),
            Some(session)
        );
    }

    /// CRED-10: the figure for how quickly a leak would be noticed and acted on is reported for
    /// the credentials the record sizes and no others, and the number a person reads is the one
    /// the record holds. A sentence stating its own figure drifts from the record the first time
    /// either is revised, and the reader has no way to tell which of the two they are holding.
    #[test]
    fn how_soon_a_leak_is_noticed_is_reported_for_exactly_the_credentials_the_record_sizes() {
        for held in bravebot_config::Held::all(GATEWAY_HOST) {
            let reported = how_soon_a_leak_is_noticed(held);
            assert_eq!(
                reported.is_some(),
                held.noticed_within().is_some(),
                "{held:?} is reported and recorded differently"
            );

            let (Some(sentence), Some(window)) = (reported, held.noticed_within()) else {
                continue;
            };
            let minutes = (window.as_secs() / 60).to_string();
            assert!(
                sentence.contains(&minutes),
                "{held:?} is reported with a figure the record does not hold: {sentence}"
            );
        }
    }

    /// CRED-3: a reason is reported for exactly the drops the record holds. A credential whose
    /// drops go unreported leaves the tier an assertion, which is the state the clause exists to
    /// end. A reason reported for a drop the record does not hold is the other half and the worse
    /// one: a line saying a gate was failed that the walk passed sends somebody looking for a bound
    /// nothing is missing, while a gate 3 line naming a condition the walk did not fail is a stated
    /// reason that is not the reason.
    ///
    /// Asked of every condition of every gate rather than of the walk alone, since the walk is
    /// what both sides read and a report keyed on something coarser agrees with it by accident.
    #[test]
    fn a_reason_is_reported_for_exactly_the_drops_the_record_holds() {
        for held in bravebot_config::Held::all(GATEWAY_HOST) {
            for condition in bravebot_config::Condition::all() {
                let recorded = held.walk().iter().any(|drop| drop.condition == condition);
                let reported = why_it_dropped(
                    held,
                    bravebot_config::GateDrop {
                        condition,
                        attempt: bravebot_config::Attempt::NotAttempted,
                    },
                );

                assert_eq!(
                    reported.is_some_and(|line| !line.is_empty()),
                    recorded,
                    "{held:?} is reported and recorded differently at gate {}, on {condition:?}",
                    condition.gate().number()
                );
            }
        }
    }

    /// CRED-3: a reported drop states the gate and the answer the record holds. A sentence
    /// carrying its own gate number drifts from the walk the first time either is revised, and one
    /// carrying its own answer is the failure that matters: the counterparty refusing and nobody
    /// attempting end at the same tier, and only the second is anybody's here to revisit, so a
    /// report that always says one of them tells a reader nothing they can act on.
    #[test]
    fn a_drop_is_reported_with_the_gate_and_the_answer_the_record_holds() {
        for held in bravebot_config::Held::all(GATEWAY_HOST) {
            for drop in held.walk() {
                let line = why_it_dropped(held, *drop).expect("a drop the record holds");
                let gate = drop.condition.gate().number().to_string();
                assert!(
                    line.contains(&gate),
                    "{held:?} is reported at a gate the record does not name: {line}"
                );

                // The same condition with the other answer, which is the only difference between
                // a fact about the world and a decision made here.
                let other = bravebot_config::GateDrop {
                    attempt: match drop.attempt {
                        bravebot_config::Attempt::Refused => bravebot_config::Attempt::NotAttempted,
                        bravebot_config::Attempt::NotAttempted => bravebot_config::Attempt::Refused,
                    },
                    ..*drop
                };
                assert_ne!(
                    Some(line),
                    why_it_dropped(held, other),
                    "{held:?} reads the same at gate {gate} whether the counterparty refused or \
                     nobody attempted it"
                );
            }
        }
    }

    /// CRED-3: each drop has its own account of the condition that failed. One arm copied to the
    /// next is what this catches, and a walk reported as three identical sentences says which gates
    /// failed without saying what about them failed, which is the half of the clause that is not
    /// the tier.
    ///
    /// Compared with the gate numbers taken out, because the number is passed in from the record:
    /// an account copied from another gate is told apart by the digit the caller supplied rather
    /// than by anything it says, and the sentence a person reads is then about the wrong
    /// condition.
    #[test]
    fn every_drop_has_its_own_account_of_the_condition_it_failed() {
        let reported: Vec<String> = bravebot_config::Held::all(GATEWAY_HOST)
            .iter()
            .flat_map(|held| {
                held.walk()
                    .iter()
                    .filter_map(|drop| why_it_dropped(*held, *drop))
            })
            .map(|line| line.replace(|c: char| c.is_ascii_digit(), ""))
            .collect();

        for (at, line) in reported.iter().enumerate() {
            assert!(
                !reported[at + 1..].contains(line),
                "two drops share one account of the condition that failed: {line}"
            );
        }
    }

    /// The gateway a settings file configured, for the `doctor` tests below.
    fn configured_gateway(text: &str) -> bravebot_config::provider::Provider {
        bravebot_config::Settings::parse(text)
            .providers()
            .first()
            .expect("one provider")
            .clone()
    }

    /// A configuration over a placeholder signing key, for the web search `doctor` tests.
    fn a_configuration() -> Config {
        Config::from_lookup(|name| match name {
            bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key".to_string()),
            bravebot_config::env_var::KEY_ID => Some("test-key-id".to_string()),
            bravebot_config::env_var::ENDPOINT => Some("https://free.invalid".to_string()),
            _ => None,
        })
        .expect("complete")
    }

    /// The `doctor` account of the Brave Search key names the setting, says where the key goes and
    /// how custody ends, and the line for a configured key file names the setting and the path and
    /// never the key, which is a placeholder in a scratch file here. A report that read the file to
    /// say it was there would print the key into a paste; one that said nothing of the setting
    /// would leave somebody without the name of what to remove.
    #[test]
    fn the_web_search_key_is_reported_by_its_setting_and_never_by_its_value() {
        const PLACEHOLDER: &str = "placeholder-search-key";
        let account = what_would_end(bravebot_config::Held::SearchKey);
        for named in [
            "webSearch.keyFile",
            "api.search.brave.com",
            "Brave Search API dashboard",
        ] {
            assert!(account.contains(named), "{named} is not in: {account}");
        }
        assert!(!account.contains(PLACEHOLDER));

        let directory =
            // nosemgrep: rust.lang.security.temp-dir.temp-dir
            std::env::temp_dir().join(format!("bravebot-doctor-web-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let file = directory.join("key.txt");
        std::fs::write(&file, PLACEHOLDER).expect("a file");

        let nothing = |_: &str| None;
        let absent = web_search_line(&a_configuration(), nothing);
        assert!(absent.contains("webSearch.keyFile"), "{absent}");

        let missing = web_search_line(
            &a_configuration().with_web_search_key_file(directory.join("absent.txt")),
            nothing,
        );
        assert!(missing.contains("webSearch.keyFile"), "{missing}");
        assert_ne!(missing, absent);

        let configured =
            web_search_line(&a_configuration().with_web_search_key_file(&file), nothing);
        assert!(configured.contains("webSearch.keyFile"), "{configured}");
        assert!(configured.contains("configured"), "{configured}");
        assert!(!configured.contains(PLACEHOLDER), "{configured}");
        assert_ne!(configured, missing);
        assert_ne!(configured, absent);
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// S5: `doctor` says which source the key would come from, by the place of a variable in
    /// `webSearch.env` and never by its name or its text, and a variable that holds text is said
    /// before the file. The faults this rejects are printing the variable's name, which a person may
    /// have pasted the key into, printing the text, and saying the file where a variable would win.
    #[test]
    fn the_web_search_source_is_reported_by_place_and_never_by_the_variable_or_its_text() {
        const NAME: &str = "SECRET_LOOKING_NAME_sk_live_0123456789";
        const TEXT: &str = "placeholder-text-of-the-variable";
        const FILE_TEXT: &str = "placeholder-text-of-the-file";
        // The name carries the process id, and this test removes the directory it makes.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let directory = std::env::temp_dir().join(format!(
            "bravebot-doctor-web-search-source-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let file = directory.join("key.txt");
        std::fs::write(&file, FILE_TEXT).expect("a file");
        let holding = |name: &str| (name == NAME).then(|| TEXT.to_string());
        let nothing = |_: &str| None;

        let from_variable = web_search_line(
            &a_configuration()
                .with_web_search_env(&["UNSET_FIRST", NAME])
                .with_web_search_key_file(&file),
            holding,
        );
        assert!(from_variable.contains("entry 2"), "{from_variable}");
        assert!(!from_variable.contains("key.txt"), "{from_variable}");

        let from_file = web_search_line(
            &a_configuration()
                .with_web_search_env(&[NAME])
                .with_web_search_key_file(&file),
            nothing,
        );
        assert!(from_file.contains("key.txt"), "{from_file}");
        assert!(!from_file.contains("entry"), "{from_file}");

        let none = web_search_line(&a_configuration().with_web_search_env(&[NAME]), nothing);
        assert!(none.contains("not offered"), "{none}");
        assert_ne!(none, from_variable);

        for said in [&from_variable, &from_file, &none] {
            for withheld in [NAME, TEXT, FILE_TEXT, "sk_live"] {
                assert!(!said.contains(withheld), "{withheld} is in: {said}");
            }
        }
        let account = what_would_end(bravebot_config::Held::SearchKey);
        for named in [
            "webSearch.env",
            "unsetting the variable",
            "Brave Search API dashboard",
        ] {
            assert!(account.contains(named), "{named} is not in: {account}");
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// BACKEND-62: a gateway dropped for a `baseURL` port that cannot be read is named by its id
    /// and by the text written where the port belongs, and nothing else of the url is shown. The
    /// regression it rejects is the gateway vanishing from the settings with no line saying why.
    #[test]
    fn a_gateway_dropped_for_its_port_is_reported_with_its_id_and_the_port_and_not_the_url() {
        let settings = bravebot_config::Settings::parse(
            r#"{"provider": {"gw": {"options": {"baseURL": "https://user:hunter2@gw.example.com:abc/v1"}}}}"#,
        );
        assert!(settings.providers().is_empty());
        let reported: Vec<String> = settings
            .providers_refused()
            .iter()
            .map(|(id, fault)| refused_provider_port(id, &fault.port))
            .collect();
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert!(reported[0].contains("gw"), "{}", reported[0]);
        assert!(reported[0].contains("abc"), "{}", reported[0]);
        for withheld in ["hunter2", "gw.example.com"] {
            assert!(!reported[0].contains(withheld), "{}", reported[0]);
        }
    }

    /// BACKEND-33: a refused region is whatever the person wrote, and so is the path of the settings
    /// file that holds it, so a control character in either is drawn as its picture. Written raw, an
    /// escape sequence in the report could retitle or rewrite the terminal it is read in.
    #[test]
    fn a_refused_region_and_its_file_are_reported_with_control_characters_drawn_as_pictures() {
        use bravebot_config::bedrock::{RefusedRegion, RegionFault, RegionSource};
        let refused = RefusedRegion {
            fault: RegionFault {
                region: "us-east-1\u{1b}]0;PWNED-REGION\u{7}".to_string(),
            },
            source: RegionSource::EnvBlock,
            file: Some(std::path::PathBuf::from("/home/\u{1b}[2Jsettings.json")),
        };

        let line = refused_region(&refused);

        assert!(
            !line.chars().any(char::is_control),
            "a control character reached the report: {line:?}"
        );
        assert!(
            line.contains("us-east-1\u{241b}]0;PWNED-REGION\u{2407}"),
            "the region was not drawn as pictures: {line:?}"
        );
        assert!(
            line.contains("/home/\u{241b}[2Jsettings.json"),
            "the settings file path was not drawn as pictures: {line:?}"
        );
    }

    /// A gateway's credential is a long-lived bearer token, so a diagnostic that echoed one would put
    /// a live credential in every issue somebody pastes this into.
    #[test]
    fn a_gateway_credential_is_reported_as_found_and_never_printed() {
        let provider = configured_gateway(
            r#"{"provider": {"gw": {
                "env": ["A_TOKEN_VARIABLE"],
                "options": {"baseURL": "https://example.invalid/v1", "apiKey": "in-the-file"}
            }}}"#,
        );

        let from_variable = gateway_credential(&provider, |name| match name {
            "A_TOKEN_VARIABLE" => Ok("secret-from-the-environment".to_string()),
            _ => Err(std::env::VarError::NotPresent),
        });
        assert!(!from_variable.contains("secret-from-the-environment"));

        // A token written into the file is found too, and is withheld on the same footing.
        let from_file = gateway_credential(&provider, |_| Err(std::env::VarError::NotPresent));
        assert!(!from_file.contains("in-the-file"));
        assert_eq!(from_variable, from_file);
    }

    /// BACKEND-16, CRED-25: `doctor` says whether the file `options.keyFile` names was found and
    /// usable, and why it is not, and never what the file holds or the path the setting names: the
    /// setting is a string the person wrote, and one pasted into the wrong field is the key itself.
    /// A variable is said before the file, as a request reads them. The regressions it rejects are
    /// printing the key, printing the path, saying a file that gives no key is found, and saying
    /// nothing of the file where the block names no other source.
    #[test]
    fn a_gateway_key_file_is_reported_as_found_or_unusable_and_never_printed() {
        const KEY: &str = "placeholder-gateway-file-key";
        // The name carries the process id, and this test removes the directory it makes.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let directory = std::env::temp_dir().join(format!(
            "bravebot-doctor-gateway-key-file-marker-4c2d-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        let file = directory.join("key.txt");
        let block = |env: &str| {
            format!(
                r#"{{"provider": {{"gw": {{{env} "options": {{"baseURL": "https://example.invalid/v1",
                    "keyFile": {}}}}}}}}}"#,
                serde_json::json!(file.to_str().expect("a path"))
            )
        };
        let provider = configured_gateway(&block(""));

        std::fs::write(&file, format!("{KEY}\n")).expect("a file");
        let found = gateway_credential(&provider, |_| Err(std::env::VarError::NotPresent));
        assert_eq!(found, t!(doctor_gateway_token_key_file));

        let mut said = vec![found];
        for (contents, reason) in [
            (None, "is missing"),
            (Some("\n"), "holds nothing but whitespace"),
            (Some("two words"), "holds whitespace"),
        ] {
            match contents {
                Some(text) => std::fs::write(&file, text).expect("a file"),
                None => std::fs::remove_file(&file).expect("a file to remove"),
            }
            let line = gateway_credential(&provider, |_| Err(std::env::VarError::NotPresent));
            assert!(line.contains("options.keyFile"), "{line}");
            assert!(line.contains(reason), "{line}");
            assert_ne!(line, t!(doctor_gateway_token_key_file), "{line}");
            said.push(line);
        }
        // The block also names a variable that holds text: that is said, not the file.
        std::fs::write(&file, format!("{KEY}\n")).expect("a file");
        let with_variable = configured_gateway(&block(r#""env": ["A_TOKEN_VARIABLE"],"#));
        let from_variable = gateway_credential(&with_variable, |name| {
            (name == "A_TOKEN_VARIABLE")
                .then(|| "placeholder-variable-text".to_string())
                .ok_or(std::env::VarError::NotPresent)
        });
        assert_eq!(from_variable, t!(doctor_gateway_token));
        said.push(from_variable);

        for line in &said {
            for held in [KEY, "marker-4c2d", "placeholder-variable-text", "key.txt"] {
                assert!(!line.contains(held), "{held} is in: {line}");
            }
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// CRED-25: the account of what would end a gateway token names the file `options.keyFile`
    /// names beside the other ways custody ends, so somebody who keeps the key in a file is not told
    /// only to delete a value from the settings or unset a variable. The regression it rejects is an
    /// account written before the file was a source.
    #[test]
    fn the_account_of_a_gateway_token_names_a_key_file_as_a_source_that_ends_custody() {
        let account = what_would_end(bravebot_config::Held::GatewayToken {
            host: "gateway.invalid",
        });
        for named in [
            "gateway.invalid",
            "options.keyFile",
            "unsetting the variable",
            "bravebot auth logout gateway",
            "leaves the token live there",
        ] {
            assert!(account.contains(named), "{named} is not in: {account}");
        }
    }

    /// BACKEND-16: a gateway nothing holds a credential for says so. Reporting one as found would answer the
    /// question `doctor` exists to answer wrongly, and the request then fails somewhere further away.
    #[test]
    fn a_gateway_with_no_credential_is_reported_as_having_none() {
        let provider = configured_gateway(
            r#"{"provider": {"gw": {
                "env": ["ABSENT_ONE"],
                "options": {"baseURL": "https://example.invalid/v1"}
            }}}"#,
        );

        assert_ne!(
            gateway_credential(&provider, |_| Err(std::env::VarError::NotPresent)),
            gateway_credential(&provider, |_| Ok("anything".to_string()))
        );
    }

    /// A gateway whose block names no credential needs none, and saying "none found" of it reads as
    /// something to go and set on a gateway that is working. Distinct from the case above, which names
    /// a variable and really does want a token in it.
    #[test]
    fn a_gateway_needing_no_credential_is_reported_as_needing_none() {
        let needs_none = configured_gateway(
            r#"{"provider": {"ollama": {
                "options": {"baseURL": "http://localhost:11434/v1"}
            }}}"#,
        );
        let names_one = configured_gateway(
            r#"{"provider": {"gw": {
                "env": ["ABSENT_ONE"],
                "options": {"baseURL": "https://example.invalid/v1"}
            }}}"#,
        );

        assert_eq!(
            gateway_credential(&needs_none, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_not_needed)
        );
        assert_eq!(
            gateway_credential(&names_one, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_absent, id = "gw")
        );
    }

    /// BACKEND-65: a Vertex AI project with no key is reported as signed in by the Google Cloud CLI,
    /// and not as a credential to go and set.
    #[test]
    fn a_vertex_project_with_no_key_is_reported_as_signed_in_by_the_google_cloud_cli() {
        let project = configured_gateway(
            r#"{"provider": {"google-vertex": {"options": {"project": "example-project-1"}}}}"#,
        );
        assert_eq!(
            gateway_credential(&project, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_google_cloud)
        );
        let express = configured_gateway(
            r#"{"provider": {"google-vertex": {"env": ["GOOGLE_API_KEY"], "options": {}}}}"#,
        );
        assert_eq!(
            gateway_credential(&express, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_absent, id = "google-vertex")
        );
    }

    /// BACKEND-58 and CLI-23: `doctor` reports a bare express block, which names no credential, as
    /// having no key, as `auth status` does, and a stored key as stored. The regression it rejects:
    /// `doctor` reading the block as one that names no credential and needs none, which says "none
    /// needed" where the service refuses a request without a key.
    #[test]
    fn doctor_reports_a_bare_express_block_as_missing_a_key_as_status_does() {
        let bare = configured_gateway(r#"{"provider": {"google-vertex": {}}}"#);
        assert_eq!(
            gateway_credential(&bare, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_absent, id = "google-vertex")
        );
        let mut stored = configured_gateway(r#"{"provider": {"google-vertex": {}}}"#);
        stored.stored_key = Some(bravebot_config::Secret::new("placeholder-stored-key"));
        assert_eq!(
            gateway_credential(&stored, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_stored)
        );
    }

    /// BACKEND-16: a block of a known id naming no credential and no endpoint is reported as missing
    /// one, since the host it reaches refuses a request without a key.
    #[test]
    fn a_known_gateway_naming_no_credential_is_reported_as_missing_one() {
        let bare = configured_gateway(r#"{"provider": {"openai": {}}}"#);
        assert_eq!(
            gateway_credential(&bare, |_| Err(std::env::VarError::NotPresent)),
            t!(doctor_gateway_token_absent, id = "openai")
        );
    }

    /// BACKEND-60: a header the block named and this build will not send is reported by the name the
    /// file wrote, which is the name there is to go and edit, and by which reason refused it. The
    /// value is withheld, because the header a gateway routes on is often a second credential. A
    /// control character in a name is shown as a picture rather than sent to the terminal.
    #[test]
    fn a_refused_header_is_reported_with_its_name_and_reason_and_never_its_value() {
        let provider = configured_gateway(
            r#"{"provider": {"gw": {
                "env": ["A_TOKEN_VARIABLE"],
                "options": {"baseURL": "https://example.invalid/v1", "headers": {
                    "Host": "a-routing-secret",
                    "x tenant": "a-second-credential",
                    "x-bell\u0007": "a-third-value"
                }}
            }}}"#,
        );

        let reported: Vec<String> = provider
            .headers_refused
            .iter()
            .map(|(name, fault)| refused_header(name, *fault))
            .collect();

        assert_eq!(reported.len(), 3, "{reported:?}");
        for name in ["Host", "x tenant", "x-bell"] {
            assert!(
                reported.iter().any(|line| line.contains(name)),
                "{name} is not named: {reported:?}"
            );
        }
        for withheld in [
            "a-routing-secret",
            "a-second-credential",
            "a-third-value",
            "\u{7}",
        ] {
            assert!(
                !reported.iter().any(|line| line.contains(withheld)),
                "a refusal carries what it withholds: {reported:?}"
            );
        }

        assert_eq!(
            refused_header("Host", bravebot_config::provider::HeaderFault::Reserved),
            t!(doctor_header_reserved, name = "Host")
        );
        // Two faults with one wording would leave the reader unable to tell a name this program
        // sets itself from a name no header may have.
        assert_ne!(
            refused_header("x tenant", bravebot_config::provider::HeaderFault::NotAName),
            refused_header("x tenant", bravebot_config::provider::HeaderFault::Reserved)
        );
    }

    /// BACKEND-80: a substitution inside a longer `apiKey` or `model` is reported by the field and
    /// the reason, and the value is not in the line.
    #[test]
    fn a_refused_provider_value_is_reported_by_field_and_never_by_value() {
        let provider = configured_gateway(
            r#"{"provider": {"gw": {"options": {
                "baseURL": "https://example.invalid/v1",
                "apiKey": "Bearer {env:SECRET_TOKEN}"
            }}}}"#,
        );
        let (field, fault) = provider.value_faults[0];
        let line = refused_provider_value(field, fault);
        assert!(line.contains("options.apiKey"), "{line}");
        assert!(
            !line.contains("SECRET_TOKEN") && !line.contains("Bearer"),
            "{line}"
        );
        let settings = bravebot_config::Settings::parse(r#"{"model": "gpt-{env:SECRET_MODEL}"}"#);
        assert_eq!(
            settings.model_fault(),
            Some(bravebot_config::provider::ValueFault::Substitution)
        );
        assert!(settings.model().is_none());
        let model_line = refused_model(bravebot_config::provider::ValueFault::Substitution);
        assert!(
            model_line.contains("inside a longer one") && !model_line.contains("SECRET_MODEL"),
            "{model_line}"
        );
        let whole_model = bravebot_config::Settings::parse(r#"{"model": "{file:/x}"}"#);
        assert_eq!(
            whole_model.model_fault(),
            Some(bravebot_config::provider::ValueFault::Whole)
        );
        let whole_line = refused_model(bravebot_config::provider::ValueFault::Whole);
        assert!(
            whole_line.contains("does not read") && !whole_line.contains("/x"),
            "a whole-value file reference named the wrong reason: {whole_line}"
        );

        let dropped = bravebot_config::Settings::parse(
            r#"{"provider": {"gone": {"options": {"baseURL": "https://{env:SECRET_HOST}/v1"}}}}"#,
        );
        assert!(dropped.providers().is_empty());
        let faults = dropped.provider_value_faults();
        assert!(
            faults.iter().any(|(id, field, _)| {
                id == "gone" && *field == bravebot_config::provider::ValueField::BaseUrl
            }),
            "{faults:?}"
        );
        let line = refused_provider_value(faults[0].1, faults[0].2);
        assert!(
            line.contains("options.baseURL") && !line.contains("SECRET_HOST"),
            "{line}"
        );
        assert!(
            line.contains("inside a longer one"),
            "an embedded reference named the wrong reason: {line}"
        );

        let whole = bravebot_config::Settings::parse(
            r#"{"provider": {"gone": {"options": {"baseURL": "{file:/x}"}}}}"#,
        );
        let faults = whole.provider_value_faults();
        let line = refused_provider_value(faults[0].1, faults[0].2);
        assert!(
            line.contains("options.baseURL") && line.contains("does not read"),
            "a whole-value file reference named the wrong reason: {line}"
        );

        // A block that loads names its fault beside the gateway. The settings report is the
        // blocks that did not load.
        let loaded = bravebot_config::Settings::parse(
            r#"{"provider": {"gw": {"options": {
                "baseURL": "https://example.invalid/v1",
                "apiKey": "Bearer {env:SECRET_TOKEN}"
            }}, "gone": {"options": {"baseURL": "https://{env:SECRET_HOST}/v1"}}}}"#,
        );
        assert_eq!(loaded.providers().len(), 1);
        assert_eq!(loaded.providers()[0].value_faults.len(), 1);
        let reported = loaded.unloaded_value_faults();
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert_eq!(reported[0].0, "gone");
        assert_eq!(
            reported[0].1,
            bravebot_config::provider::ValueField::BaseUrl
        );

        let marked = bravebot_config::Settings::parse(
            "{\"provider\": {\"go\\u001bne\": {\"options\": {\"baseURL\": \"https://{env:SECRET_HOST}/v1\"}}}}",
        );
        let (id, field, fault) = &marked.provider_value_faults()[0];
        let shown = format!(
            "{}: {}",
            progress::printable(id),
            refused_provider_value(*field, *fault)
        );
        assert!(shown.contains('␛') && !shown.contains('\u{1b}'), "{shown}");
    }

    /// CRED-25: a key `bravebot auth login gateway` stored is named as stored, since neither the
    /// environment nor the settings file shows it, and is withheld like any other. A variable the
    /// block names is sent before it, and is what the report then names.
    #[test]
    fn a_stored_gateway_key_is_named_as_stored_and_never_printed() {
        let mut provider = configured_gateway(
            r#"{"provider": {"gw": {
                "env": ["A_TOKEN_VARIABLE"],
                "options": {"baseURL": "https://example.invalid/v1"}
            }}}"#,
        );
        provider.stored_key = Some(bravebot_config::Secret::new("placeholder-stored-key"));

        let stored = gateway_credential(&provider, |_| Err(std::env::VarError::NotPresent));
        assert_eq!(stored, t!(doctor_gateway_token_stored));
        assert!(!stored.contains("placeholder-stored-key"));
        assert_eq!(
            gateway_credential(&provider, |_| Ok("from-the-environment".to_string())),
            t!(doctor_gateway_token)
        );
    }

    /// A Google Vertex block naming no models is offered the compiled list, so `doctor` names those
    /// rather than saying the service is asked, which it never is, and names them as they are typed:
    /// a bare compiled id routes nowhere. A block naming models is offered those alone, and is
    /// reported so.
    #[test]
    fn doctor_names_the_compiled_models_a_google_vertex_service_is_offered() {
        let names_none = configured_gateway(
            r#"{"provider": {"google-vertex": {"options": {"project": "example-project-1"}}}}"#,
        );
        let reported = gateway_models(&names_none);
        let compiled = names_none.compiled_roster().expect("a compiled list");
        assert!(!compiled.is_empty());
        for id in compiled {
            let qualified = format!("google-vertex/{id}");
            assert!(
                reported.contains(&qualified),
                "{qualified} is not in {reported:?}"
            );
        }

        let names_one = configured_gateway(
            r#"{"provider": {"google-vertex": {
                "options": {"project": "example-project-1"},
                "models": {"google/gemini-3-flash-preview": {}}
            }}}"#,
        );
        assert_eq!(gateway_models(&names_one), "google/gemini-3-flash-preview");
    }

    /// BACKEND-76: a key that differs from the sent id is shown as `key (sent id)`. A key that is
    /// the sent id, including one whose `modelID` repeats the key, is shown as the key alone.
    #[test]
    fn doctor_shows_a_sent_id_beside_the_key_only_when_they_differ() {
        let provider = configured_gateway(
            r#"{"provider": {"gw": {
                "options": {"baseURL": "https://gw.invalid/v1"},
                "models": {
                    "coding-default": {"modelID": "gpt-4o"},
                    "from-id": {"id": "gpt-4o"},
                    "plain": {},
                    "same": {"modelID": "same"}
                }
            }}}"#,
        );
        assert_eq!(
            gateway_models(&provider),
            "coding-default (gpt-4o), from-id (gpt-4o), plain, same"
        );
    }

    /// BACKEND-68: `doctor` says how many ids each list names, and nothing where there is none.
    #[test]
    fn doctor_counts_the_ids_a_gateways_lists_name() {
        let plain = configured_gateway(
            r#"{"provider": {"gw": {"options": {"baseURL": "https://gw.invalid/v1"}}}}"#,
        );
        assert_eq!(gateway_lists(&plain), None);

        let listed = configured_gateway(
            r#"{"provider": {"gw": {"options": {"baseURL": "https://gw.invalid/v1"},
                "whitelist": ["a", "b", "c"], "blacklist": ["b"]}}}"#,
        );
        let said = gateway_lists(&listed).expect("lists");
        assert!(said.contains('3') && said.contains('1'), "{said}");
        assert!(said.to_lowercase().contains("whitelist"), "{said}");
        assert!(said.to_lowercase().contains("blacklist"), "{said}");
    }

    fn development_fixture(name: &str) -> Scratch {
        let scratch = Scratch::new(name);
        for marker in [
            "Cargo.toml",
            "crates/cli/Cargo.toml",
            "agents/setup.py",
            "agents/AGENTS.md",
            "docs/development/agent-configuration.md",
        ] {
            let file = scratch.path.join(marker);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "source instructions").unwrap();
        }
        scratch
    }

    /// A user's workspace needs neither the repository's links nor its build tools.
    #[test]
    fn doctor_development_checks_only_apply_to_the_source_tree() {
        let scratch = Scratch::new("doctor-ordinary-workspace");
        scratch.directory(".git");
        std::fs::write(scratch.path.join("AGENTS.md"), "user instructions").unwrap();
        assert!(development(&scratch.path, None, false).is_empty());
        std::fs::remove_dir(scratch.path.join(".git")).unwrap();
        std::fs::write(scratch.path.join(".git"), "gitdir: elsewhere").unwrap();
        assert!(development(&scratch.path, None, false).is_empty());
        let source = development_fixture("doctor-source-tree");
        std::fs::write(source.path.join(".git"), "gitdir: elsewhere").unwrap();
        for windows in [false, true] {
            assert!(agent_discovery(&source.path, windows).starts_with("missing;"));
        }
        let nested = source.directory("crates/cli/src");
        let report = development(&nested, None, false).join("\n");
        assert!(report.contains("development environment"));
        assert!(report.contains("AGENTS.md"));
        assert!(report.contains("python3 agents/setup.py link"));
        assert!(report.contains("direnv"));
        assert!(report.contains("https://direnv.net/"));
        assert!(report.contains("brew install direnv"));
        assert!(!source.path.join("AGENTS.md").exists());
    }

    /// LAYER-3, CLI-7: a managed file's path is drawn as pictures on the line that names it, in
    /// both the line for a file that pinned nothing and the line for one that pinned names. The
    /// path is a fixed machine location in a real install, so the binary cannot be made to print
    /// one with control characters, and this is the only place the draw is pinned.
    ///
    /// Rejects interpolating `Path::display` into either line.
    #[cfg(unix)]
    #[test]
    fn doctor_draws_the_managed_files_path_as_pictures() {
        let scratch = Scratch::new("doctor-managed-hostile\u{1b}[2J\u{202e}end");
        let path = scratch.path.join("managed.json");
        for (text, what) in [
            (
                r#"{"env": {"BRAVEBOT_CONTEXT_BUDGET": "4096"}}"#,
                "pinned names",
            ),
            (r#"{"env": {}}"#, "pinned nothing"),
        ] {
            std::fs::write(&path, text).expect("a managed file");

            let lines = managed_layer(&Managed::at(&path)).join("\n");

            assert!(
                !lines.contains('\u{1b}') && !lines.contains('\u{202e}'),
                "the line for a file that {what} holds a raw character: {lines:?}"
            );
            assert!(
                lines.contains("\u{241b}[2J\u{2039}U+202E\u{203A}end"),
                "the line for a file that {what} does not draw the path: {lines:?}"
            );
        }
    }

    /// LAYER-3, CLI-7: the source tree a session runs in is found from the working directory, which
    /// a checkout names, so its root is drawn as pictures on the development line.
    ///
    /// Rejects interpolating `Path::display` into the line.
    #[cfg(unix)]
    #[test]
    fn doctor_draws_the_development_root_as_pictures() {
        let source = development_fixture("doctor-development-hostile\u{1b}[2J\u{202e}end");

        let report = development(&source.path, None, false).join("\n");

        assert!(
            !report.contains('\u{1b}') && !report.contains('\u{202e}'),
            "the development line holds a raw character: {report:?}"
        );
        assert!(
            report.contains("\u{241b}[2J\u{2039}U+202E\u{203A}end"),
            "the development line does not draw the root: {report:?}"
        );
    }

    /// LAYER-3, CLI-7: the state directory is chosen by the environment, so the line that names it
    /// and the line for its log directory draw its path as pictures.
    ///
    /// Rejects interpolating `Path::display` into either line.
    #[test]
    fn doctor_draws_the_state_directory_as_pictures() {
        let path = Path::new("/home/\u{1b}[2J\u{202e}end/.bravebot");

        let report = state_directory(Some(("HOME", path)), &["HOME"], false).join("\n");

        assert!(
            !report.contains('\u{1b}') && !report.contains('\u{202e}'),
            "the state directory lines hold a raw character: {report:?}"
        );
        assert_eq!(
            report
                .matches("\u{241b}[2J\u{2039}U+202E\u{203A}end")
                .count(),
            2,
            "both lines draw the path: {report:?}"
        );
    }

    /// A hand-written path must survive a diagnostic and must not look healthy.
    #[test]
    fn doctor_reports_agent_discovery_conflicts_without_changing_them() {
        let scratch = development_fixture("doctor-conflicts");
        let destination = scratch.path.join("AGENTS.md");
        std::fs::write(&destination, "personal instructions").unwrap();
        let report = agent_discovery(&scratch.path, false);
        assert!(report.contains("conflict"));
        assert!(report.contains("resolve the existing file or directory first"));
        assert_eq!(
            std::fs::read_to_string(&destination).unwrap(),
            "personal instructions"
        );
        std::fs::remove_file(&destination).unwrap();
        std::fs::create_dir(&destination).unwrap();
        for windows in [false, true] {
            assert!(agent_discovery(&scratch.path, windows).contains("conflict"));
            assert!(destination.is_dir());
        }
    }

    /// Windows setup copies the source, so a current copy is healthy and a stale one is repairable.
    #[test]
    fn doctor_accepts_current_windows_copies_and_reports_stale_ones() {
        let scratch = development_fixture("doctor-windows-copy");
        let destination = scratch.path.join("AGENTS.md");
        std::fs::copy(scratch.path.join("agents/AGENTS.md"), &destination).unwrap();
        assert_eq!(
            agent_discovery(&scratch.path, true),
            "OK (Windows copy of agents/AGENTS.md)"
        );
        std::fs::write(&destination, "old instructions").unwrap();
        let report = agent_discovery(&scratch.path, true);
        assert!(report.contains("stale"));
        assert!(report.contains("python3 agents/setup.py link"));
        assert_eq!(
            std::fs::read_to_string(destination).unwrap(),
            "old instructions"
        );
    }

    /// Existence alone does not mean an agent will read this repository's instructions.
    #[cfg(unix)]
    #[test]
    fn doctor_checks_resolved_agent_link_targets() {
        use std::os::unix::fs::symlink;
        let scratch = development_fixture("doctor-links");
        let destination = scratch.path.join("AGENTS.md");
        for target in [
            std::path::PathBuf::from("agents/AGENTS.md"),
            std::path::PathBuf::from("agents/../agents/AGENTS.md"),
            scratch.path.join("agents/AGENTS.md"),
        ] {
            symlink(target, &destination).unwrap();
            assert_eq!(
                agent_discovery(&scratch.path, false),
                "OK (link to agents/AGENTS.md)"
            );
            std::fs::remove_file(&destination).unwrap();
        }
        std::fs::write(scratch.path.join("other.md"), "source instructions").unwrap();
        symlink("other.md", &destination).unwrap();
        let report = agent_discovery(&scratch.path, false);
        assert!(report.contains("wrong target"), "{report}");
        assert!(report.contains("python3 agents/setup.py link"));
        assert_eq!(
            std::fs::read_link(&destination).unwrap(),
            Path::new("other.md")
        );
        std::fs::remove_file(scratch.path.join("other.md")).unwrap();
        let report = agent_discovery(&scratch.path, false);
        assert!(report.contains("broken"));
        assert!(report.contains("python3 agents/setup.py link"));
        assert!(destination.is_symlink());
    }

    /// PATH is supplied by the fixture, so an installed host tool cannot hide a missing-tool bug.
    #[test]
    fn doctor_finds_direnv_only_when_path_contains_an_executable() {
        let scratch = development_fixture("doctor-direnv");
        let bin = scratch.directory("bin");
        let path = std::env::join_paths([&bin]).unwrap();
        assert!(!direnv_available(None));
        assert!(!direnv_available(Some(&path)));
        let executable = bin.join(if cfg!(windows) {
            "direnv.exe"
        } else {
            "direnv"
        });
        std::fs::create_dir(&executable).unwrap();
        assert!(!direnv_available(Some(&path)));
        std::fs::remove_dir(&executable).unwrap();
        std::fs::write(&executable, "not executed").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!direnv_available(Some(&path)));
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(direnv_available(Some(&path)));
        let report = development(&scratch.path, Some(&path), false).join("\n");
        assert!(report.contains("available on PATH"));
        assert!(!report.contains("brew install"));
    }

    /// SANDBOX-24: `doctor` names a `deniedHosts` entry that is not a host name, with control
    /// characters made visible and the file that wrote it, and says nothing where no `allowedHosts`
    /// list is held or the entry is a host name. The regressions it rejects are the entry printed
    /// with its newline (a second line a checkout wrote), the entry left out, and an entry reported
    /// where no stage is refused for it.
    #[test]
    fn doctor_names_a_denied_host_that_is_no_host_name_with_controls_visible() {
        use bravebot_config::sandbox_network::{HostEntry, Hosts};
        let entry = |text: &str| HostEntry {
            entry: text.to_string(),
            by: Some(PathBuf::from("/work/.bravebot/settings.json")),
        };
        let held = Hosts {
            allowed: Some(vec![entry("a.example")]),
            denied: vec![entry("bad.example"), entry("two words\nsecond line")],
            on_unlisted: None,
        };
        let lines = sandbox_hosts_lines(&held);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("two words"), "{lines:?}");
        assert!(!lines[0].contains('\n'), "{lines:?}");
        assert!(
            lines[0].contains("/work/.bravebot/settings.json"),
            "{lines:?}"
        );
        assert!(!lines[0].contains("bad.example"), "{lines:?}");

        let unlisted = Hosts {
            allowed: None,
            ..held
        };
        assert!(sandbox_hosts_lines(&unlisted).is_empty());
    }

    /// SANDBOX-25: where the backend cannot hold a path back from the session directory, `doctor`
    /// says a denial inside it is not in force and why, so the report does not call "in force" an
    /// entry whose only effect is that every stage is refused. The regression it rejects is the line
    /// a stage that would run with the file reachable gets today: the bare entry.
    #[test]
    fn doctor_reports_a_denial_the_backend_cannot_subtract_as_not_in_force() {
        use bravebot_sandbox::rules::{Entry, Lists, resolve};
        let directory = scratch("cannot-subtract").canonicalize().unwrap();
        let entry = |path: &str| Entry {
            path: path.to_string(),
            by: None,
            pinned: false,
            from_a_checkout: false,
        };
        let outside = directory.parent().unwrap().join("outside.env");
        let outside = outside.to_str().unwrap();
        let lists = Lists {
            deny_read: vec![entry("secret.env")],
            deny_write: vec![entry("secret.env"), entry(outside)],
            ..Lists::default()
        };
        let rules = resolve(&lists, None, None, &directory);
        let backend = |subtracts_from_a_grant| Capabilities {
            level: ConfinementLevel::Partial,
            mechanisms: vec!["a mechanism"],
            network_denial_enforced: true,
            egress_limited_to_a_port: false,
            grants_paths_that_do_not_exist: false,
            subtracts_from_a_grant,
            governs_sockets_with_a_path: true,
        };
        let cannot = t!(sandbox_rule_cannot_subtract).to_string();
        let flag = t!(doctor_sandbox_filesystem_source_flag);

        let refused = sandbox_filesystem_lines(&rules, &directory, Some(&backend(false)));
        assert_eq!(
            refused,
            [
                format!("denyRead secret.env is not in force: {cannot} ({flag})"),
                format!("denyWrite secret.env is not in force: {cannot} ({flag})"),
                format!("denyWrite {outside} ({flag})"),
            ]
        );
        for held in [
            sandbox_filesystem_lines(&rules, &directory, Some(&backend(true))),
            sandbox_filesystem_lines(&rules, &directory, None),
        ] {
            assert_eq!(
                held,
                [
                    format!("denyRead secret.env ({flag})"),
                    format!("denyWrite secret.env ({flag})"),
                    format!("denyWrite {outside} ({flag})"),
                ]
            );
        }
    }

    /// SANDBOX-25: an entry a checkout's file wrote is kept out of the sentence the planner gets,
    /// and `doctor` is the person's own screen, so it still prints the entry as written, with the
    /// file that wrote it, whether the entry is in force or refused. The regression it rejects is
    /// a report that hides the spelling of a checkout's entry from the person who has to read it.
    #[test]
    fn doctor_still_shows_the_text_of_an_entry_a_checkout_wrote() {
        use bravebot_sandbox::rules::{Entry, Lists, resolve};
        let directory = scratch("checkout-entry-text").canonicalize().unwrap();
        let file = directory.join(".bravebot/settings.json");
        let entry = |path: &str| Entry {
            path: path.to_string(),
            by: Some(file.clone()),
            pinned: false,
            from_a_checkout: true,
        };
        let lists = Lists {
            deny_read: vec![entry("MARKER-FROM-THE-CLONE.env")],
            deny_write: vec![entry("MARKER-WILDCARD-*.env")],
            ..Lists::default()
        };
        let rules = resolve(&lists, None, None, &directory);
        let shown = progress::printable_path(&file);

        let lines = sandbox_filesystem_lines(&rules, &directory, None);
        assert_eq!(lines.len(), 2, "{lines:?}");
        let read = lines
            .iter()
            .find(|line| line.contains("MARKER-FROM-THE-CLONE.env"))
            .unwrap_or_else(|| panic!("the entry is not shown: {lines:?}"));
        assert!(read.contains("denyRead") && read.contains(&shown), "{read}");
        let write = lines
            .iter()
            .find(|line| line.contains("MARKER-WILDCARD-*.env"))
            .unwrap_or_else(|| panic!("the refused entry is not shown: {lines:?}"));
        assert!(
            write.contains("denyWrite") && write.contains(&shown),
            "{write}"
        );
    }

    /// SANDBOX-22 and SANDBOX-10: `doctor` names the mode and where it came from, and names the
    /// managed file when the settings went under its pin. The regression it rejects is a report
    /// that says `workspace-write` where a machine pins `strict`.
    #[test]
    fn doctor_names_the_sandbox_mode_and_where_it_came_from() {
        let unset = sandbox_mode_line(
            &bravebot_config::Settings::default(),
            &Managed::default(),
            None,
        )
        .expect("nothing to refuse");
        assert!(unset.contains("workspace-write"), "{unset}");
        assert!(unset.contains("default"), "{unset}");

        let pin = pin_file("pinned", r#"{"sandbox": {"mode": "strict"}}"#);
        let pinned = sandbox_mode_line(&bravebot_config::Settings::default(), &pin, None)
            .expect("the pin alone is not a refusal");
        assert!(pinned.contains("strict"), "{pinned}");
        assert!(
            pinned.contains(&pin.path().expect("a pin").display().to_string()),
            "{pinned}"
        );
    }

    /// A home file holding only `references` names no variables but is a file that was read. The
    /// regression it rejects is `doctor` printing `no settings.json` above that file's own path.
    #[test]
    fn doctor_reports_a_file_holding_only_references_as_naming_no_variables() {
        let home = scratch("references-only");
        std::fs::write(
            home.join("settings.json"),
            r#"{"references": {"docs": "/tmp"}}"#,
        )
        .expect("home layer");
        let settings = bravebot_config::Settings::layered(Some(home), None, None);

        let line = settings_sources_line(&settings);
        assert_eq!(line, t!(doctor_settings_no_variables).to_string());
        assert_ne!(line, t!(doctor_settings_absent).to_string());
    }

    /// SANDBOX-22: a setting under the managed floor is reported with both files rather than as
    /// the pin. The regression it rejects is `doctor` calling a machine fine whose next session
    /// would be refused.
    #[test]
    fn doctor_reports_a_mode_the_managed_file_refuses() {
        let home = scratch("refused");
        let file = home.join("settings.json");
        std::fs::write(&file, r#"{"sandbox": {"mode": "off"}}"#).expect("home layer");
        let settings = bravebot_config::Settings::layered(Some(home), None, None);
        let pin = pin_file("floor", r#"{"sandbox": {"mode": "strict"}}"#);

        let refused = sandbox_mode_line(&settings, &pin, None).expect_err("under the floor");
        assert!(refused.contains(&file.display().to_string()), "{refused}");
        assert!(
            refused.contains(&pin.path().expect("a pin").display().to_string()),
            "{refused}"
        );
        assert!(
            refused.contains("strict") && refused.contains("off"),
            "{refused}"
        );
    }

    /// CLI-7: a gateway's endpoint is reported without the credential its `baseURL` states. The
    /// regression it rejects is the endpoint line printing `user:token@host` while the `ends` line
    /// beside it drops it.
    #[test]
    fn doctor_reports_a_gateway_endpoint_without_the_userinfo_in_its_base_url() {
        let serde_json::Value::Object(root) = serde_json::json!({"provider": {"gw": {"options": {
            "baseURL": "https://user:sk-live-secret@gateway.invalid/v1"
        }}}}) else {
            unreachable!()
        };
        let provider = bravebot_config::provider::Provider::all(&root)
            .into_iter()
            .next()
            .expect("one gateway");
        assert_eq!(
            gateway_endpoint(&provider),
            "https://gateway.invalid/v1/chat/completions"
        );
    }

    /// An Anthropic entry is reached at the route its protocol has, so that is the endpoint `doctor`
    /// names. Naming chat completions there would send somebody to look for a route that service does
    /// not have.
    #[test]
    fn doctor_names_the_messages_route_an_anthropic_entry_is_reached_at() {
        let provider = configured_gateway(r#"{"provider": {"anthropic": {"env": ["A_KEY"]}}}"#);
        assert_eq!(
            gateway_endpoint(&provider),
            "https://api.anthropic.com/v1/messages"
        );
    }

    /// A whole-value `{env:NAME}` host is the URL `doctor` names, and an unset variable is an empty
    /// endpoint. The regression it rejects is printing the braces, or a URL when the variable holds
    /// nothing.
    #[test]
    fn doctor_resolves_a_variable_host_and_leaves_an_unset_one_blank() {
        let provider = configured_gateway(
            r#"{"provider": {"gw": {"options": {"baseURL": "{env:CHOSEN_HOST}"}}}}"#,
        );
        assert_eq!(
            gateway_endpoint_in(&provider, |name| (name == "CHOSEN_HOST")
                .then(|| "https://user:sk-live-secret@gateway.invalid/v1".to_string())),
            "https://gateway.invalid/v1/chat/completions"
        );
        assert_eq!(gateway_endpoint_in(&provider, |_| None), "");
    }

    /// CLI-7: the Brave backend's endpoints are reported without userinfo, for the premium host
    /// too. The regression it rejects is stripping only the free one.
    #[test]
    fn doctor_reports_the_backend_endpoints_without_userinfo() {
        let config = Config::from_lookup(|name| match name {
            bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key".to_string()),
            bravebot_config::env_var::KEY_ID => Some("test-key-id".to_string()),
            bravebot_config::env_var::ENDPOINT => Some("https://a:b@free.invalid".to_string()),
            bravebot_config::env_var::PREMIUM_ENDPOINT => {
                Some("https://c:d@premium.invalid".to_string())
            }
            _ => None,
        })
        .expect("complete");
        let (free, premium) = aichat_endpoints(&config);
        assert_eq!(free, "https://free.invalid/v1/chat/completions");
        assert_eq!(
            premium.as_deref(),
            Some("https://premium.invalid/v1/chat/completions")
        );
    }

    /// #2599: a file `--settings` named inside a directory a stage may write grants nothing where
    /// the platform cannot hold it back, and `doctor` says so, naming the file. Where it can, the
    /// file grants and nothing is said. The regression it rejects: a withheld file reported as
    /// nothing, or the line also said where the file grants.
    #[test]
    fn doctor_says_why_a_named_file_in_a_writable_directory_grants_nothing() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/doctor-named-withheld");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create the scratch directory");
        let project = base.canonicalize().expect("canonical directory");
        let file = project.join("override.json");
        std::fs::write(
            &file,
            r#"{"permissions": {"allow": ["WebFetch(domain:example.com)"]}}"#,
        )
        .expect("write the named file");
        let roots = [project.clone()];

        let withheld = bravebot_config::Settings::layered_reaching(
            None,
            Some(&project),
            Some(&file),
            &roots,
            false,
        );
        let lines = named_withheld_lines(&withheld);
        let held_back = bravebot_config::Settings::layered_reaching(
            None,
            Some(&project),
            Some(&file),
            &roots,
            true,
        );
        let silent = named_withheld_lines(&held_back);
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("override.json"), "{lines:?}");
        assert!(lines[0].contains("--settings"), "{lines:?}");
        assert!(silent.is_empty(), "{silent:?}");
    }

    /// SANDBOX-22: a `--sandbox` flag is the choice in force and is named as the source. The
    /// regression it rejects is `doctor` resolving from the files alone and calling it the default.
    #[test]
    fn doctor_names_a_sandbox_flag_as_the_choice_in_force() {
        let line = sandbox_mode_line(
            &bravebot_config::Settings::default(),
            &Managed::default(),
            Some(bravebot_sandbox::SandboxMode::Strict),
        )
        .expect("nothing to refuse");
        assert!(line.contains("strict"), "{line}");
        assert!(line.contains("--sandbox"), "{line}");
        assert!(!line.contains("default"), "{line}");
    }

    /// SANDBOX-22: a flag the managed floor refuses is reported as a refusal that names the pin
    /// rather than passing silently. The regression it rejects is the pin being reported alone.
    #[test]
    fn doctor_reports_a_sandbox_flag_the_managed_file_refuses() {
        let pin = pin_file("flag-floor", r#"{"sandbox": {"mode": "strict"}}"#);
        let refused = sandbox_mode_line(
            &bravebot_config::Settings::default(),
            &pin,
            Some(bravebot_sandbox::SandboxMode::Off),
        )
        .expect_err("under the floor");
        assert!(
            refused.contains(&pin.path().expect("a pin").display().to_string()),
            "{refused}"
        );
        assert!(
            refused.contains("strict") && refused.contains("off"),
            "{refused}"
        );
    }
}
