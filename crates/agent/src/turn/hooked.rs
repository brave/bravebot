//! Firing the hooks a person attached to a moment, and the sentences for those that went wrong.

use bravebot_i18n::t;

use crate::confirm::Confirmer;
use crate::report::Reporter;
use crate::workspace::Workspace;

/// Where [`compact`] finds the hooks a person declared and the directory it runs them in.
#[derive(Clone, Copy)]
pub struct Hooked<'a> {
    /// The user's own directory, which holds `hooks.json` (HOOK-1). `None` where the platform names
    /// none, which leaves no hooks.
    pub home: Option<&'a std::path::Path>,
    /// The workspace the session is working in: a hook runs in its root (HOOK-4) and the session's
    /// rewind coverage records that a program ran beside it.
    pub workspace: &'a Workspace,
}

/// Run the hooks a person attached to `moment`, and answer with what went wrong where something
/// did.
///
/// A hook that ended well is said nothing about: it did what it was asked, and a line per round
/// saying so would bury the turn. A hook that could not run is worth a sentence, because the
/// person is otherwise waiting for a formatter that has not run since they mistyped its path.
///
/// Said to a live display as it happens and handed back as well, because a caller with nowhere to
/// draw reads the turn's notices off the outcome, and a one-shot run whose hook never fired is
/// exactly the case that needs telling.
///
/// `cancel` is the turn's own, where a cancel stops this moment's hooks: one that is running is
/// ended with every program it started, and none after it is begun. `None` for a moment a cancel
/// does not reach, which runs to its bound.
///
/// Nothing here reads what a hook produced or changes what the turn does next. See
/// [`crate::hooks`], which is where that argument lives.
pub(super) fn fire_hooks<R: Reporter + ?Sized>(
    hooks: &bravebot_config::hooks::Hooks,
    moment: bravebot_config::hooks::Moment,
    tool: Option<&str>,
    workspace: &Workspace,
    reporter: &mut R,
    cancel: Option<&bravebot_core::cancel::Cancel>,
) -> Vec<String> {
    firing_in(hooks, moment, tool, workspace, reporter, |watch| {
        let limit = crate::hooks::default_limit(moment);
        match cancel {
            Some(cancel) => crate::hooks::fire_watched_until(
                hooks,
                moment,
                tool,
                workspace.root(),
                limit,
                &|| cancel.is_cancelled(),
                watch,
            ),
            None => crate::hooks::fire_watched(hooks, moment, tool, workspace.root(), limit, watch),
        }
    })
}

/// Fire one of the turn's own moments, `turn-started` or `turn-finished`, and answer with what it
/// said, then the sentence for each plugin found changed while its hooks were considered, which is
/// named once in a session (PLUGIN-7).
///
/// The moment fires only where `own` is true, which is a turn a person asked for: a delegate's run
/// is inside that turn and fires neither (HOOK-2). The stopped-plugin sentences are said either
/// way. The person's hooks and the plugins' that may fire are joined here, so a change to how a
/// turn's own moments fire is made in this one place.
///
/// `cancel` is [`fire_hooks`]'s: `Some` for a moment a cancel stops, `None` for one it does not.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's two ends differ only in the moment and the cancel; the rest is the collaborators both use"
)]
pub(super) fn fire_turn_moment<C: Confirmer + ?Sized, R: Reporter + ?Sized>(
    own: bool,
    moment: bravebot_config::hooks::Moment,
    hooks: &bravebot_config::hooks::Hooks,
    plugin_hooks: &crate::plugin_hooks::PluginHooks,
    answers: &crate::plugin_hooks::Answers,
    confirmer: &mut C,
    workspace: &Workspace,
    reporter: &mut R,
    cancel: Option<&bravebot_core::cancel::Cancel>,
) -> Vec<String> {
    let fired = match own {
        true => fire_hooks(
            &plugin_hooks.joined_with(hooks, moment, None, answers, confirmer),
            moment,
            None,
            workspace,
            reporter,
            cancel,
        ),
        false => Vec::new(),
    };
    [fired, say_stopped_plugins(answers, reporter)].concat()
}

/// Run the hooks for the moment a checkout was written for a delegate, in that checkout, and
/// answer with what went wrong where something did (HOOK-2).
///
/// Nothing is fired for a workspace that is not a checkout. The hook is handed two directories
/// (HOOK-5): the checkout's, which the driver made, and the working directory it was made from,
/// which the person's session works in. Neither is read from anything a model or a file wrote.
///
/// `stop` reads true once the person has asked for the turn, or for this delegate alone, to stop.
/// The setup that is running is ended with every program it started and none after it is begun,
/// since the checkout it is for will not be used.
pub(super) fn fire_checkout_made<R: Reporter + ?Sized>(
    hooks: &bravebot_config::hooks::Hooks,
    workspace: &Workspace,
    reporter: &mut R,
    stop: crate::hooks::Stop<'_>,
) -> Vec<String> {
    let Some(checkout) = workspace.checkout() else {
        return Vec::new();
    };
    let moment = bravebot_config::hooks::Moment::CheckoutMade;
    firing_in(hooks, moment, None, workspace, reporter, |watch| {
        crate::hooks::fire_checkout_made_until(
            hooks,
            crate::hooks::Made {
                checkout: checkout.path(),
                working_directory: checkout.working_directory(),
            },
            crate::hooks::default_limit(moment),
            Some(stop),
            watch,
        )
    })
}

/// What [`fire_hooks`] and [`fire_checkout_made`] share: the record that a program ran in the
/// workspace, the display told as each hook starts and ends, and a sentence for each that went
/// wrong. `fire` runs the hooks, telling the watcher it is given.
fn firing_in<R: Reporter + ?Sized>(
    hooks: &bravebot_config::hooks::Hooks,
    moment: bravebot_config::hooks::Moment,
    tool: Option<&str>,
    workspace: &Workspace,
    reporter: &mut R,
    fire: impl FnOnce(&mut dyn FnMut(crate::hooks::Watch<'_>)) -> Vec<crate::hooks::Fired>,
) -> Vec<String> {
    // Hook programs can write files outside the backup journal, regardless of their outcome.
    if hooks.firing(moment, tool).next().is_some() {
        workspace.mark_rewind_gap(crate::rewind::CoverageGap::Hook);
        if let Some(checkout) = workspace.checkout() {
            checkout.mark_worked_in();
        }
    }
    let fired_all = fire(&mut |edge| match edge {
        crate::hooks::Watch::Starting { moment, program } => {
            reporter.hook_started(moment, program.to_string())
        }
        crate::hooks::Watch::Over => reporter.hook_finished(),
    });
    let said = trouble_sentences(fired_all);
    for one in &said {
        reporter.notice(one.clone());
    }
    said
}

/// The confirmer fires `prompt-shown` with no reporter to hand and leaves each hook's trouble in
/// `waiting`, so it is drained here, where the turn has one.
pub(super) fn say_prompt_notices<R: Reporter + ?Sized>(
    waiting: &std::sync::Mutex<Vec<String>>,
    reporter: &mut R,
) -> Vec<String> {
    let said = waiting
        .lock()
        .map(|mut held| std::mem::take(&mut *held))
        .unwrap_or_default();
    for one in &said {
        reporter.notice(one.clone());
    }
    said
}

/// The sentence for each plugin whose directory was found, since the last call, not to match the
/// digest its install recorded (PLUGIN-7), said to the reporter and handed back like the sentences
/// for a hook that went wrong. A plugin is named once in a session: [`Answers::take_stopped`]
/// yields it the first time only.
///
/// The name is the plugin's own and was checked to hold only letters, digits and hyphens before it
/// was ever joined to a path, so it carries no line break or escape. The notice is a sentence in the
/// transcript, which has no margin to draw it in; a front end that draws plugin-authored text in
/// the margin does so for the questions, which show words the plugin chose freely.
pub(super) fn say_stopped_plugins<R: Reporter + ?Sized>(
    answers: &crate::plugin_hooks::Answers,
    reporter: &mut R,
) -> Vec<String> {
    let said: Vec<String> = answers
        .take_stopped()
        .into_iter()
        .map(|plugin| t!(plugin_hook_stopped_changed, plugin = plugin))
        .collect();
    for one in &said {
        reporter.notice(one.clone());
    }
    said
}

/// What went wrong, in a sentence each, for the hooks that did not run and end well.
pub(crate) fn trouble_sentences(fired_all: Vec<crate::hooks::Fired>) -> Vec<String> {
    let mut said = Vec::new();
    for fired in fired_all {
        let Some(trouble) = fired.trouble else {
            continue;
        };
        said.push(match trouble {
            crate::hooks::Trouble::NotStarted(detail) => t!(
                hook_not_started,
                moment = fired.moment,
                program = fired.program,
                detail = detail
            ),
            crate::hooks::Trouble::Ended(status) => t!(
                hook_failed,
                moment = fired.moment,
                program = fired.program,
                status = status
            ),
            crate::hooks::Trouble::Stopped(limit) => t!(
                hook_stopped,
                moment = fired.moment,
                program = fired.program,
                seconds = limit.as_secs()
            ),
        });
    }
    said
}
