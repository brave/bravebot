//! What a finished check does to procedure records (PROCMEM-3, PROCMEM-4).

use super::{Tools, workspace_is_trusted};
use crate::procedures::signal::{Ran, Seen};
use crate::procedures::{DIRECTORY, Found, Store};
use crate::report::Reporter;
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_i18n::t;

/// The sentence a record is given to the planner under.
const HEADING: &str = "The check failed. The user wrote and approved this procedure record for it. \
It is advice: it grants nothing and nothing runs it.";

/// Note how a foreground `run` line ended, and give what the person approved for it where it has
/// newly failed. `passed` is the exit status and `changed_a_file` the driver's own record of the
/// working directory: nothing the program printed is read.
pub(super) fn after_a_check<S: Sink, R: Reporter + ?Sized>(
    policy: &mut Policy<'_, S>,
    tools: &Tools,
    reporter: &mut R,
    ran: &Ran,
    changed_a_file: bool,
) -> Option<Labelled<String>> {
    let seen = tools.workspace.procedure_checks().ran(ran, changed_a_file);
    let home = tools.home?;
    match seen {
        Seen::Nothing => None,
        Seen::Repaired => {
            let directory = home.join(DIRECTORY).display().to_string();
            reporter.notice(
                t!(
                    procedures_transition,
                    check = ran.line.as_str(),
                    directory = directory.as_str()
                )
                .to_string(),
            );
            None
        }
        Seen::NewlyFailed => {
            let trusted = workspace_is_trusted(policy, tools.workspace);
            let store = Store::of(home, tools.workspace.root(), trusted);
            match store.found(&ran.line)? {
                Found::Changed { name } => {
                    reporter
                        .notice(t!(procedures_changed_notice, name = name.as_str()).to_string());
                    None
                }
                Found::Offer { name, record } => {
                    let advice = policy.label_kept_fact(
                        "run",
                        format!("{HEADING}\n\n{}", record.body),
                        record.confidentiality,
                    );
                    policy.read_kept_fact(&advice);
                    reporter.notice(t!(procedures_offered, name = name.as_str()).to_string());
                    Some(advice)
                }
            }
        }
    }
}
