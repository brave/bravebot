//! The commands that change one setting of a session, or its name and place in the saved records:
//! the pickers, `/effort`, `/advisor`, `/limit`, `/style`, `/theme`, `/rename`, `/branch`, `/link`.

use super::*;
use crate::state::ProjectClear;
use bravebot_config::VariantChoice;

/// Open the theme picker and persist what the person chose.
pub(super) fn choose_theme(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
) {
    let current = crate::theme::name();
    let themes = crate::theme::listed(&current);
    let wheel = session.wheel_rows();
    let chosen = crate::theme_prompt::choose(terminal, themes, &current, wheel, |frame| {
        render::draw(frame, session);
    });
    session.end_a_pickers_press();
    if let Some(chosen) = chosen {
        theme_picked(session, &chosen.name);
    }
}

/// Persist the theme the person chose, which the picker has already put in force.
pub(super) fn theme_picked(session: &mut Session, name: &str) {
    bravebot_session::store::save_theme(name);
    session.note(t!(session_theme_set, theme = name));
}

/// Open the theme picker as a mode of the session, for a turn that is running.
pub(super) fn open_theme_picker(session: &mut Session) {
    let current = crate::theme::name();
    let themes = crate::theme::listed(&current);
    session.open_picking(crate::picking::Picking::Theme(crate::theme_prompt::opened(
        themes, &current,
    )));
}

/// Open the effort picker in `scope` and carry out the row the person takes, in the scope the picker
/// is in when they take it, since Tab switches it.
pub(super) fn choose_effort<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    session: &mut Session,
    scope: crate::model_prompt::Scope,
) {
    let wheel = session.wheel_rows();
    let chosen = crate::effort_prompt::choose(terminal, session.effort(), scope, wheel, |frame| {
        render::draw(frame, session);
    });
    session.end_a_pickers_press();
    if let Some((row, scope)) = chosen {
        effort_picked(session, row.0, scope);
    }
}

/// Put the level the person chose in force, and say so.
///
/// In the every-session scope the level is recorded for the sessions after this one. In the
/// this-session scope it is in force for this session only and nothing is written, the row that
/// asks for no level included. The level is set before anything is said, since what is said about
/// a ChatGPT account reads whether it is recorded.
pub(super) fn effort_picked(
    session: &mut Session,
    level: Option<bravebot_aichat::protocol::Effort>,
    scope: crate::model_prompt::Scope,
) {
    if let Some(refused) = super::effort_scope_blocked(session, scope) {
        session.note(refused);
        return;
    }
    match scope {
        crate::model_prompt::Scope::EverySession => session.choose_effort(level),
        crate::model_prompt::Scope::ThisProject => session.choose_effort_for_this_project(level),
        crate::model_prompt::Scope::ThisSession => session.choose_effort_for_this_session(level),
    }
    session.note(said_of(session.effort()));
    say_if_unread(session);
    say_if_kept_for_account(session);
}

/// Clear the effort override for `scope` (`ThisProject` or `ThisSession`) and report the result.
pub(super) fn clear_effort(session: &mut Session, scope: crate::model_prompt::Scope) {
    let cleared = match scope {
        crate::model_prompt::Scope::ThisSession => {
            if session.clear_effort_for_this_session() {
                ProjectClear::Cleared
            } else {
                ProjectClear::NotSet
            }
        }
        crate::model_prompt::Scope::ThisProject => session.clear_effort_for_this_project(),
        crate::model_prompt::Scope::EverySession => return,
    };
    if cleared == ProjectClear::NotSet {
        session.note(match scope {
            crate::model_prompt::Scope::ThisSession => t!(session_effort_session_not_set),
            crate::model_prompt::Scope::ThisProject => t!(session_effort_project_not_set),
            crate::model_prompt::Scope::EverySession => return,
        });
        return;
    }
    let message = match (scope, session.effort()) {
        (crate::model_prompt::Scope::ThisProject, _)
            if cleared == ProjectClear::SavedRecordKept =>
        {
            t!(session_effort_project_not_removed).to_string()
        }
        (crate::model_prompt::Scope::ThisSession, Some(level)) => {
            t!(session_effort_session_cleared, effort = level.as_str())
        }
        (crate::model_prompt::Scope::ThisSession, None) => {
            t!(session_effort_session_cleared_unset).to_string()
        }
        (crate::model_prompt::Scope::ThisProject, Some(level)) => {
            t!(session_effort_project_cleared, effort = level.as_str())
        }
        (crate::model_prompt::Scope::ThisProject, None) => {
            t!(session_effort_project_cleared_unset).to_string()
        }
        (crate::model_prompt::Scope::EverySession, _) => return,
    };
    session.note(message);
    say_if_unread(session);
    say_if_kept_for_account(session);
}

/// Open the effort picker in `scope` as a mode of the session, for a turn that is running.
pub(super) fn open_effort_picker(session: &mut Session, scope: crate::model_prompt::Scope) {
    session.open_picking(crate::picking::Picking::Effort(
        crate::effort_prompt::Picker::new(session.effort()).starting_in(scope),
    ));
}

/// Open the panel of preferences and keep what the person chose.
pub(super) fn choose_editing<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    session: &mut Session,
) {
    let wheel = session.wheel_rows();
    let usage_ping = session.usage_ping();
    let chosen =
        crate::config_prompt::choose(terminal, session.editing(), usage_ping, wheel, |frame| {
            render::draw(frame, session);
        });
    session.end_a_pickers_press();
    if let Some(row) = chosen {
        config_picked(session, row);
    }
}

/// Carry out the row picked from the panel of preferences.
pub(super) fn config_picked(session: &mut Session, row: crate::config_prompt::Row) {
    use crate::config_prompt::Row;
    match row {
        Row::Editing(editing) => editing_picked(session, editing),
        Row::UsagePing(on) => usage_ping_picked(session, on),
        Row::UsagePingLocked(why) => session.note(t!(
            session_usage_ping_locked,
            reason = crate::config_prompt::reason(why)
        )),
        Row::InForce { .. } => {}
    }
}

/// Keep whether the person wants the usage ping, and say what is now in force.
///
/// Read back after saving rather than assumed, so a switch that was overruled while the panel was
/// open says so instead of claiming the ping is on.
fn usage_ping_picked(session: &mut Session, on: bool) {
    session.choose_usage_ping(on);
    let now = session.usage_ping();
    if now.person_may_change() {
        session.note(if now.is_on() {
            t!(session_usage_ping_on)
        } else {
            t!(session_usage_ping_off)
        });
    } else {
        session.note(t!(
            session_usage_ping_locked,
            reason = crate::config_prompt::reason(now)
        ));
    }
}

/// Keep the style of editing the person chose, and say so.
pub(super) fn editing_picked(session: &mut Session, editing: crate::vim::Editing) {
    session.choose_editing(editing);
    // Said out loud, because the choice changes what the next keystroke does and the box gives no
    // other sign of it until a letter has already gone somewhere unexpected. The mode beneath the
    // box says which vi mode is in force, and this says the style was chosen at all.
    session.note(match editing {
        crate::vim::Editing::Vi => t!(session_editing_vi),
        crate::vim::Editing::Ordinary => t!(session_editing_ordinary),
    });
}

/// Open the panel of preferences as a mode of the session, for a turn that is running.
pub(super) fn open_editing_picker(session: &mut Session) {
    session.open_picking(crate::picking::Picking::Editing(
        crate::config_prompt::Picker::new(session.editing(), session.usage_ping()),
    ));
}

/// Say that the model in force reads no level, where one has just been asked for.
///
/// The choice is kept either way: a person may be about to change model, and throwing away what
/// they just picked would make the two commands depend on the order they were typed in.
pub(super) fn say_if_unread(session: &mut Session) {
    if session.effort().is_some() && !session.model_reads_effort() {
        session.note(t!(session_effort_not_read));
    }
}

/// Say that the model in force is the ChatGPT account's and is sent the level the session began
/// with, where the level chosen is another.
///
/// The choice is kept either way: it is the level of every model but the account's, and the level
/// `/clear` begins the next ChatGPT session with. A recorded level is also the level of the next
/// session, so it is said to apply from the next session. A level chosen for this session only is
/// recorded nowhere, so it is said to apply from `/clear` and not to be recorded. Said when the
/// level is chosen and when a model of the account is picked, the two moves that can leave the
/// choice and the level sent apart, so that what was asked for is not reported as what is sent
/// (CHATGPT-10). Not said where the model reads no level, since nothing is sent then and
/// [`say_if_unread`] has said so.
pub(super) fn say_if_kept_for_account(session: &mut Session) {
    let began = session.account_session().effort();
    if !session.model_is_account() || !session.model_reads_effort() || session.effort() == began {
        return;
    }
    let word = |level: Option<bravebot_aichat::protocol::Effort>| match level {
        Some(level) => level.as_str().to_string(),
        None => t!(effort_unset).to_string(),
    };
    let (began, chosen) = (word(began), word(session.effort()));
    session.note(if session.effort_is_for_this_session() {
        t!(
            session_effort_kept_for_account_this_session,
            began = began,
            chosen = chosen
        )
        .to_string()
    } else {
        t!(
            session_effort_kept_for_account,
            began = began,
            chosen = chosen
        )
        .to_string()
    });
}

/// Take a level by name without opening the picker, in `scope`.
///
/// A word this program does not know changes nothing and says so, whichever the scope. It must
/// not reach a request field, and silently ignoring it would leave somebody believing they had
/// asked for something.
pub(super) fn set_effort(session: &mut Session, word: &str, scope: crate::model_prompt::Scope) {
    match bravebot_aichat::protocol::Effort::named(word) {
        Some(level) => effort_picked(session, Some(level), scope),
        None => session.note(t!(session_no_such_effort, effort = word)),
    }
}

/// Say which language the interface is in, choose one for the next start, or give the choice back
/// to the settings file and the environment (LOCALE-8).
///
/// A tag that names no catalog changes nothing and says so, with the catalogs there are: the
/// environment's own answer for one is the reference, which is right for a shell that was set up
/// for something else and wrong for somebody who has just typed a language, who would be told they
/// were reading it while they read English. What is saved is the tag of the catalog that answered,
/// so the word on disk is one the build knows, whatever spelling was typed.
///
/// Public so the test of what an incognito session saves, which cannot share a process with another
/// test (the mode is one-way), reaches the command as the interface does.
pub fn set_language(session: &mut Session, word: &str) {
    let word = word.trim();
    let available = bravebot_i18n::tags().join(", ");
    let kept = |session: &mut Session, tag: Option<&str>| match tag {
        Some(tag) if session.choose_language(Some(tag)) => {
            t!(session_language_set, language = tag)
        }
        None if session.choose_language(None) => t!(session_language_auto).to_string(),
        _ => t!(session_language_not_saved).to_string(),
    };
    if word.is_empty() {
        session.note(t!(
            session_language_in_use,
            language = bravebot_i18n::locale().tag(),
            available = available
        ));
        if let Some(saved) = session.saved_language() {
            session.note(t!(session_language_saved, language = saved));
        }
    } else if let Ok(locale) = bravebot_i18n::pick(word) {
        let said = kept(session, locale.map(|locale| locale.tag()));
        session.note(said);
    } else {
        session.note(t!(
            session_no_such_language,
            language = word,
            available = available
        ));
    }
}

/// Name the model the planner may consult, say which it may, or drop the choice.
///
/// The name is held to what `--advisor` holds it to: resolved as every route to a model resolves,
/// then refused where the machine-level layer refuses it or nothing is configured to answer it
/// (ADVISOR-9). A name that changes nothing says why, since the next turn would otherwise offer a
/// tool whose every call fails.
/// Pick, list or drop the named option set of the model in force (BACKEND-45).
///
/// A name the model has no variant for changes nothing and says which it has, so a typo does not
/// leave somebody believing a request carries what they meant.
pub(super) fn set_variant(session: &mut Session, config: &Config, word: &str) {
    let model = session
        .model()
        .map_or_else(|| config.default_model.clone(), str::to_string);
    let note = match config.choose_variant(&model, word) {
        VariantChoice::Drop => {
            session.choose_variant(None);
            t!(session_variant_dropped).to_string()
        }
        VariantChoice::Read(offered) if offered.is_empty() => {
            t!(session_variant_none_offered, model = model)
        }
        VariantChoice::NoneOffered => t!(session_variant_none_offered, model = model),
        VariantChoice::Read(offered) => {
            let names = offered.join(", ");
            match session.variant() {
                Some(name) => t!(session_variant_in_force, variant = name, names = names),
                None => t!(session_variant_listed, names = names),
            }
        }
        VariantChoice::Pick(name) => {
            session.choose_variant(Some(name.clone()));
            t!(session_variant_set, variant = name)
        }
        VariantChoice::NotOffered(offered) => t!(
            session_no_such_variant,
            variant = word.trim(),
            names = offered.join(", ")
        ),
    };
    session.note(note);
}

pub(super) fn set_advisor(session: &mut Session, config: &Config, word: &str) {
    let word = word.trim();
    if word.is_empty() {
        let note = match session
            .advisor()
            .map(str::to_string)
            .or_else(|| config.advisor())
        {
            Some(model) => t!(session_advisor_in_force, model = model),
            None => t!(session_advisor_none).to_string(),
        };
        session.note(note);
        return;
    }
    if word == ADVISOR_OFF {
        session.choose_advisor(None);
        session.note(match config.advisor() {
            Some(model) => t!(session_advisor_dropped_setting_remains, model = model),
            None => t!(session_advisor_dropped).to_string(),
        });
        return;
    }
    let model = config.model_named(word);
    match bravebot_agent::backend::serving(config, &Egress::new(), &model) {
        bravebot_agent::backend::Serving::Refused { file, why } => {
            session.note(t!(
                managed_model_refused,
                model = model,
                reason = bravebot_agent::backend::refusal_reason(file.as_deref(), why)
            ));
        }
        bravebot_agent::backend::Serving::NothingConfigured { .. }
        | bravebot_agent::backend::Serving::BedrockWithoutAModel => {
            session.note(t!(session_advisor_nothing_serves, model = model));
        }
        bravebot_agent::backend::Serving::Unconfigured { id } => {
            session.note(t!(session_advisor_unconfigured, model = model, id = id));
        }
        bravebot_agent::backend::Serving::Configured => {
            if bravebot_agent::backend::Backend::needs_sign_in(config, &model) {
                session.note(t!(session_advisor_needs_sign_in, model = model));
            } else {
                session.note(t!(session_advisor_set, model = model.as_str()));
                session.choose_advisor(Some(model));
            }
        }
    }
}

/// Handle `/image-model <model | off>`: turn off image generation for this session or set a
/// specific OpenAI-style API-key model by name.
pub fn set_image_model(session: &mut Session, config: &mut Config, word: &str) {
    let word = word.trim();
    if word == IMAGE_MODEL_OFF {
        session.choose_image_model(Some(String::new()));
        session.note(match config.image_model() {
            Some(model) => t!(session_image_model_off_setting_remains, model = model),
            None => t!(session_image_model_off).to_string(),
        });
        return;
    }
    let model = config.model_named(word);
    if let Err(err) = config.image_provider_for(&model) {
        match err {
            bravebot_config::ImageProviderError::Refused(file, why) => {
                let reason = bravebot_agent::backend::refusal_reason(file, why);
                session.note(t!(
                    managed_model_refused,
                    model = model.as_str(),
                    reason = reason
                ));
            }
            bravebot_config::ImageProviderError::NonApiKeyRoute
            | bravebot_config::ImageProviderError::NoProvider
            | bravebot_config::ImageProviderError::UnsupportedProtocol => {
                session.note(t!(
                    session_image_model_not_supported,
                    model = model.as_str()
                ));
            }
        }
        return;
    }
    match apply_image_model(
        session,
        config,
        &model,
        crate::model_prompt::Scope::EverySession,
    ) {
        Ok(Applied::Masked { named }) => session.note(t!(
            session_image_model_set_but_masked,
            model = model.as_str(),
            named = named.as_str()
        )),
        Ok(Applied::Plain) => session.note(t!(session_image_model_set, model = model.as_str())),
        Err(problem) => session.note(t!(
            session_image_model_save_failed,
            model = model.as_str(),
            problem = problem
        )),
    }
}

/// What the session has spent, counted in `unit`.
pub(super) fn spent_in(session: &Session, unit: bravebot_config::limit::Unit) -> u64 {
    bravebot_agent::spend_limit::spent_in(unit, session.spend_limit(), session.spent_tokens())
}

/// Say what the session's spend limit is, set it from a figure, or remove it.
///
/// The figure is read as a count, of tokens unless it says credits, and never sent anywhere. A
/// limit already below what the session has spent is accepted, and the note says the next request
/// will ask about it.
pub(super) fn set_limit(session: &mut Session, figure: &str) {
    let figure = figure.trim();
    if figure.is_empty() {
        let note = match session.spend_limit().limit() {
            Some(limit) => t!(
                session_limit_in_force,
                limit = limit.figure,
                unit = bravebot_agent::spend_limit::noun(limit.unit),
                spent = spent_in(session, limit.unit)
            ),
            None => t!(session_limit_none).to_string(),
        };
        session.note(note);
    } else if figure == LIMIT_OFF {
        session.spend_limit().set(None);
        session.note(t!(session_limit_cleared));
    } else if let Some(limit) =
        bravebot_config::limit::parse(figure, bravebot_config::limit::Unit::Tokens)
    {
        session.spend_limit().set(Some(limit));
        let spent = spent_in(session, limit.unit);
        let unit = bravebot_agent::spend_limit::noun(limit.unit);
        session.note(if limit.figure > spent {
            t!(
                session_limit_set,
                limit = limit.figure,
                unit = unit,
                spent = spent
            )
        } else {
            t!(
                session_limit_set_below_spent,
                limit = limit.figure,
                unit = unit,
                spent = spent
            )
        });
    } else {
        session.note(t!(session_limit_unknown, figure = figure));
    }
}

/// Start the session in the style the settings name, if they name one (INSTR-12).
///
/// Looked up as `/style` looks a name up, so a name that is not a style is said and leaves none in
/// force. Nothing is said for one that is, and a `--system-prompt` run holds it as `/style` does.
pub(super) fn adopt_style(session: &mut Session, workspace: &Workspace, named: Option<&str>) {
    adopt_style_in(
        session,
        workspace,
        named,
        bravebot_agent::home::directory().as_deref(),
    );
}

/// [`adopt_style`] with the `~/.bravebot` directory named, so a test can give it a scratch one.
pub(super) fn adopt_style_in(
    session: &mut Session,
    workspace: &Workspace,
    named: Option<&str>,
    home: Option<&std::path::Path>,
) {
    let Some(word) = named else {
        return;
    };
    match bravebot_agent::styles::find(workspace, home, word) {
        Some(style) => session.choose_style(Some(style)),
        None => {
            let styles = bravebot_agent::styles::available(workspace, home).join(", ");
            session.note(t!(session_style_unknown, style = word, styles = styles));
        }
    }
}

/// Say which output style is in force, take one by name, or clear the pick.
///
/// A name is looked up among the styles this build ships, the person's own files under
/// `~/.bravebot/styles` and the project's the trust map vouched for, and is never read from the
/// line into the prompt. The pick lasts for the
/// session and is not recorded.
pub(super) fn set_style(session: &mut Session, workspace: &Workspace, word: &str) {
    set_style_in(
        session,
        workspace,
        word,
        bravebot_agent::home::directory().as_deref(),
    );
}

/// [`set_style`] with the `~/.bravebot` directory named, so a test can give it a scratch one.
pub(super) fn set_style_in(
    session: &mut Session,
    workspace: &Workspace,
    word: &str,
    home: Option<&std::path::Path>,
) {
    let word = word.trim();
    let mut styles = bravebot_agent::styles::available(workspace, home);
    styles.extend(session.project_styles().iter().cloned());
    let styles = styles.join(", ");
    if word.is_empty() {
        let note = match session.style() {
            Some(style) => t!(
                session_style_in_force,
                style = style.name.as_ref(),
                styles = styles
            ),
            None => t!(session_style_none, styles = styles),
        };
        session.note(note);
    } else if word == STYLE_OFF {
        session.choose_style(None);
        session.note(t!(session_style_cleared));
    } else if let Some(style) = bravebot_agent::styles::find(workspace, home, word).or_else(|| {
        // Taken on the held list, so a name nothing vouched for is no style, and picked by name
        // alone: the turn reads the words under its own trust map.
        let held = session.project_styles().iter().any(|name| name == word);
        held.then(|| bravebot_agent::styles::Style::project(word))
    }) {
        let name = style.name.to_string();
        session.choose_style(Some(style));
        // `--system-prompt` was given for this run and has the opening, so the pick is held and
        // says it does not show.
        if session.system_prompts().replacing.is_some() {
            session.note(t!(session_style_set_but_replaced, style = name));
        } else {
            session.note(t!(session_style_set, style = name));
        }
    } else {
        session.note(t!(session_style_unknown, style = word, styles = styles));
    }
}

/// What the session says about the level now in force.
pub(super) fn said_of(effort: Option<bravebot_aichat::protocol::Effort>) -> String {
    match effort {
        Some(level) => t!(session_effort_set, effort = level.as_str()),
        None => t!(session_effort_unset).to_string(),
    }
}

/// Call the session what the person typed, and say so.
pub(super) fn rename_session(
    session: &mut Session,
    stored: &mut bravebot_session::sessions::Handle,
    name: &str,
) {
    if name.is_empty() {
        session.note_refused(t!(session_rename_needs_a_name));
    } else if stored.rename(name) {
        // Every point holds the name the session had before it was renamed, the one a turn running
        // now opened among them (SESSION-19). A refused name changes nothing, so it gives up none.
        session.rewind.close();
        session.note_done(t!(session_renamed, title = stored.title()));
    } else {
        session.note_refused(t!(session_rename_needs_something));
    }
}

/// Say which skill is the session's mode, put one in force by name, or leave it (SKILL-21).
///
/// A name is compared whole against the skills a turn starting now would resolve, read the way the
/// box offers them: through the trust map and the rules, so a skill from a project nobody vouched
/// for is no mode and is not named here. Nothing typed after `/mode` reaches a path or the prompt,
/// and the choice is written to the record so a resume puts it back. The turn reads the skill again
/// when it begins, under its own map.
pub(super) fn set_mode(
    session: &mut Session,
    stored: &mut bravebot_session::sessions::Handle,
    workspace: &Workspace,
    trust: bravebot_core::trust::TrustStore,
    permissions: bravebot_core::permissions::Permissions,
    word: &str,
) {
    let skills: Vec<String> = crate::skills::resolved(workspace, trust, permissions)
        .into_iter()
        .map(|skill| skill.name)
        .collect();
    let available = skills.join(", ");
    if word.is_empty() {
        let note = match session.skill_mode() {
            Some(skill) => t!(session_mode_in_force, skill = skill, skills = available),
            None => t!(session_mode_none, skills = available),
        };
        session.note(note);
    } else if word == MODE_OFF {
        session.choose_skill_mode(None);
        stored.set_skill_mode(None);
        session.note(t!(session_mode_cleared));
    } else if let Some(name) = skills.iter().find(|name| name.as_str() == word) {
        session.choose_skill_mode(Some(name.clone()));
        stored.set_skill_mode(Some(name.clone()));
        session.note(t!(session_mode_set, skill = name.as_str()));
    } else {
        session.note(t!(session_mode_unknown, skill = word, skills = available));
    }
}

/// Write the transcript as it stands to a markdown file under the working directory, and say where
/// (SESSION-17).
///
/// Used at rest and while a turn runs, so a path is confined and a name already taken is refused the
/// same way in both.
pub(super) fn export_session(
    session: &mut Session,
    stored: &bravebot_session::sessions::Handle,
    root: &std::path::Path,
    path: Option<&str>,
) {
    let markdown = crate::render::as_markdown(session, stored.title());
    match bravebot_session::sessions::export(root, stored.id(), path, &markdown) {
        Ok(written) => {
            session.note_done(t!(session_exported, path = written.display().to_string()))
        }
        Err(e) => session.note_refused(t!(session_export_failed, problem = e.to_string())),
    }
}

/// Add a note a person typed to the session record, or list the session's notes, and say so
/// (SESSION-36).
///
/// The note goes to the record and nowhere else: it is not a prompt, is not queued, and gives up no
/// rewind point, since no point holds a note. It belongs to the turn the session is on, which is
/// the running turn when one is. The text just typed is not repeated back, as it may hold an escape.
/// With nothing typed, the notes the session holds are listed instead, and `printable` is what
/// stands between a note's bytes and the screen.
pub(super) fn note_session(
    session: &mut Session,
    stored: &mut bravebot_session::sessions::Handle,
    text: &str,
) {
    match stored.add_note(session.turns, text) {
        bravebot_session::sessions::Noted::Kept => {
            session.note(t!(session_note_added, turn = session.turns))
        }
        bravebot_session::sessions::Noted::Unwritable => {
            session.note(t!(session_note_not_recorded))
        }
        // Nothing typed asks for the notes the session holds. They are drawn, so the text goes
        // through `printable`: a note the person typed may hold an escape.
        bravebot_session::sessions::Noted::Empty if !stored.notes().is_empty() => {
            for note in stored.notes() {
                let text = crate::render::printable(&note.text);
                session.note(t!(
                    session_note_listed,
                    turn = note.turn,
                    text = text.as_str()
                ));
            }
        }
        bravebot_session::sessions::Noted::Empty => session.note(t!(session_note_needs_text)),
    }
}

/// The record `/resume` is to carry on from, or `None` after saying why there is none.
///
/// An id is read as `--resume` reads one, and a manifest run or a record a running background
/// session holds is refused as it refuses them. With no id the picker is drawn over the session,
/// without the session itself in it, and leaving it keeps the session as it was.
pub(super) fn record_to_resume(
    session: &mut Session,
    root: &Path,
    current: &str,
    typed: &str,
) -> Option<Box<bravebot_session::sessions::Record>> {
    let refusal = if typed.is_empty() {
        // The Sessions screen is the list of sessions to pick up from, with this directory's among
        // them, so `/resume` and Left open the same one.
        super::sessions_screen::open_sessions_screen(session, current, root, None, true);
        return None;
    } else {
        crate::resume::named(root, current, typed)
    };
    match refusal {
        Ok(record) => Some(record),
        Err(refused) => {
            session.note(refused.note());
            None
        }
    }
}

/// Copy the session as `--fork` does and carry on in the copy, saying where the original is.
///
/// The copy is made from the original's record, which this leaves as the last turn wrote it, and is
/// then written again from what the session holds, so anything newer than that record is in the
/// copy and not lost to a copy that was only as current as the record. The rewind points go,
/// because a fork inherits none (SESSION-18) and the ones held describe the original's turns. A
/// loop, a goal and the watches are not written down, so none of them carries over (SESSION-18).
/// A session that keeps a checkout is refused before anything is copied, because the copy's record
/// lists none (CHECKOUT-16). What no record keeps is forgotten, so the copy asks again about it as
/// `--resume` of it would; whether a copy was made is what comes back.
pub(super) fn branch_session(
    session: &mut Session,
    stored: &mut bravebot_session::sessions::Handle,
    conversation: &Conversation,
    answers: &mut Answers,
    workspace: &Workspace,
    kept: &[bravebot_agent::workspace::SessionCheckout],
    name: &str,
) -> bool {
    use bravebot_session::sessions::Unbranched;
    if let Some(worktree) = workspace.session_worktree() {
        let label = match worktree.name() {
            Some(name) => format!("{name} ({})", worktree.id()),
            None => worktree.id().to_string(),
        };
        session.note(t!(session_branch_in_worktree, worktree = label));
        return false;
    }
    if stored.to_resume().is_some() && !kept.is_empty() {
        let ids: Vec<&str> = kept.iter().map(|checkout| checkout.id.as_str()).collect();
        session.note(t!(
            session_branch_keeps_checkouts,
            count = ids.len(),
            ids = ids.join(", ")
        ));
        return false;
    }
    match stored.branch_off(name) {
        Ok(original) => {
            session.rewind.close();
            session.stop_loops();
            session.clear_goal();
            session.stop_watches();
            let title = stored.title().to_string();
            with_standing(
                session,
                conversation,
                &answers.trust,
                &answers.programs,
                workspace,
                |standing| stored.save(&title, standing),
            );
            session.note(t!(
                session_branched,
                title = stored.title(),
                id = original.id,
                directory = original.directory.display().to_string()
            ));
            answers.forget_what_no_record_keeps();
            workspace.forget_reach_and_hosts();
            session.answers.forget();
            true
        }
        Err(refused) => {
            session.note(match refused {
                Unbranched::NothingWritten => t!(session_branch_nothing_written),
                Unbranched::Unwritable => t!(session_branch_unwritable),
                Unbranched::Refused => t!(session_branch_refused),
            });
            false
        }
    }
}

/// Show, set or clear the link of this kind, as the argument to `/issue` or `/pr` asks, and say so.
///
/// A value that is not a link sets nothing and is not repeated back, since it may hold the escape
/// that made it one.
pub(super) fn link_session(
    session: &mut Session,
    stored: &mut bravebot_session::sessions::Handle,
    kind: bravebot_session::sessions::Link,
    argument: &str,
) {
    use bravebot_session::sessions::{Link, Url};
    let argument = argument.trim();
    let held = stored.link(kind).map(str::to_string);
    let said = match (argument, held) {
        ("", Some(url)) => match kind {
            Link::Issue => t!(session_issue_is, url = url),
            Link::PullRequest => t!(session_pull_request_is, url = url),
        },
        ("" | "clear", None) => match kind {
            Link::Issue => t!(session_issue_none).to_string(),
            Link::PullRequest => t!(session_pull_request_none).to_string(),
        },
        ("clear", Some(_)) => {
            stored.set_link(kind, None);
            match kind {
                Link::Issue => t!(session_issue_cleared).to_string(),
                Link::PullRequest => t!(session_pull_request_cleared).to_string(),
            }
        }
        (typed, _) => match Url::read(typed) {
            Some(url) => {
                stored.set_link(kind, Some(url));
                let url = stored.link(kind).unwrap_or_default();
                match kind {
                    Link::Issue => t!(session_issue_set, url = url),
                    Link::PullRequest => t!(session_pull_request_set, url = url),
                }
            }
            None => match kind {
                Link::Issue => t!(session_issue_refused).to_string(),
                Link::PullRequest => t!(session_pull_request_refused).to_string(),
            },
        },
    };
    show_the_links(session, stored);
    session.note(said);
}

/// Apply a theme by name without opening the picker.
pub(super) fn set_theme(session: &mut Session, name: &str) {
    match crate::theme::find(name) {
        Some(theme) => {
            crate::theme::apply(&theme);
            bravebot_session::store::save_theme(&theme.name);
            session.note(t!(session_theme_set, theme = &theme.name));
        }
        None => session.note(t!(session_no_such_theme, theme = name)),
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "tests fail by panicking")]
mod worktree_branch_tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn branch_session_refuses_in_worktree() {
        let dir = tempfile::tempdir().expect("tempdir");
        let project = dir.path().join("project");
        let state = dir.path().join("state");
        std::fs::create_dir_all(&project).expect("project");
        std::fs::create_dir_all(&state).expect("state");
        let run = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-c")
                .arg("commit.gpgsign=false")
                .args(args)
                .current_dir(&project)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@e")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@e")
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?}");
        };
        run(&["init", "-b", "main"]);
        std::fs::write(project.join("README"), "hi\n").expect("readme");
        run(&["add", "README"]);
        run(&["commit", "-m", "init"]);

        let ws = Workspace::new(&project).expect("ws");
        let mut trust = bravebot_agent::workspace::trust_store(ws.root());
        trust.trust(".");
        let permissions = bravebot_core::permissions::Permissions::default();
        let mut sink = bravebot_core::event::RecordingSink::new();
        let wt = ws
            .make_session_worktree(
                &state,
                &mut trust,
                &permissions,
                Some("feature".to_string()),
                &mut sink,
            )
            .expect("worktree");
        let mut session = Session::new("none");
        let mut stored = bravebot_session::sessions::Handle::begin(
            wt.project_root(),
            bravebot_session::sessions::Front::Terminal,
            bravebot_stamp::BUILD,
        );
        stored.set_worktree(Some("w1".to_string()));
        let conversation = Conversation::new();
        let mut answers = Answers::opening(
            trust,
            bravebot_core::programs::TrustedPrograms::new(),
            super::super::opening::Rules {
                sources: super::super::opening::RuleSources::ambient(),
                permissions: bravebot_core::permissions::Permissions::default(),
            },
        );
        let kept = wt.session_checkouts();

        assert!(!branch_session(
            &mut session,
            &mut stored,
            &conversation,
            &mut answers,
            &wt,
            &kept,
            "copy"
        ));
        let last = session
            .transcript
            .last()
            .expect("refusal note")
            .text
            .as_str();
        assert!(last.contains("feature (w1)"), "{last}");
    }
}
